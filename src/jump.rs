//! Brings an agent's window to the front. On Wayland only the compositor can do that, so KWin gets a small script over
//! D-Bus. The script answers through the notch's `jumped` action.
use std::error::Error;
use std::path::Path;

use gtk::{gio, prelude::*};
use serde_json::json;

use crate::daemon::APP_ID;
use crate::presence;
use crate::state::AgentSession;

const SCRIPT: &str = "ai-notch-jump";

/// `pid` and the processes it runs in (shell, terminal, app), nearest first: one of them has the window.
/// shortcut: tmux's server runs outside any terminal, so no window is found for sessions in it; ask tmux for its
/// clients once someone needs that.
fn lineage(pid: u32) -> Vec<u32> {
    std::iter::successors(Some(pid), |pid| presence::process(*pid).map(|p| p.parent).filter(|p| *p > 1)).collect()
}

fn processes() -> impl Iterator<Item = u32> {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|p| p.file_name().to_str()?.parse().ok())
}

/// The process that has a file open whose path ends like this.
fn holder(ending: &str) -> Option<u32> {
    processes().find(|pid| {
        let mut files = std::fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten();
        files.any(|f| std::fs::read_link(f.path()).is_ok_and(|to| to.to_string_lossy().ends_with(ending)))
    })
}

/// Where this program runs in a terminal, in this folder.
fn terminals(program: &str, folder: &str) -> Vec<u32> {
    let shows = |pid: &u32| {
        presence::process(*pid).is_some_and(|p| p.in_terminal && p.name == program)
            && std::fs::read_link(format!("/proc/{pid}/cwd")).is_ok_and(|cwd| cwd == Path::new(folder))
    };
    processes().filter(shows).collect()
}

/// Shows the window of the first of `pids` that has one; of several, the one with `folder` in its title, else the last used.
fn script(pids: &[u32], folder: &str) -> String {
    let (pids, folder, path) = (json!(pids), json!(folder), APP_ID.replace('.', "/")); // JSON: quoted and escaped
    format!(
        r#"const windows = workspace.stackingOrder.filter(w => w.normalWindow).reverse(), folder = {folder};
const own = {pids}.map(pid => windows.filter(w => w.pid === pid)).find(found => found.length) || [];
const target = own.find(w => w.caption.includes(folder)) || own[0];
if (target) workspace.activeWindow = target;
callDBus("{APP_ID}", "/{path}", "org.gtk.Actions", "Activate", "jumped", [!!target], {{}});
callDBus("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting", "unloadScript", "{SCRIPT}");
"#
    )
}

/// Asks KWin to show the window `s` runs in.
pub async fn to(s: &AgentSession) -> Result<(), Box<dyn Error>> {
    // a session found through its log file (Codex) has no pid: its process is the one writing that log
    let mut pids = s.pid.or_else(|| holder(&format!("{}.jsonl", s.session_id))).map(lineage).unwrap_or_default();
    if s.pid.is_none() {
        // that can be a program in the background: then a terminal shows the session, or else the agent's app
        pids.extend(terminals(s.agent.command(), s.cwd.as_deref().unwrap_or_default()).into_iter().flat_map(lineage));
        pids.extend(presence::app_pid(s.agent));
    }
    let path = crate::socket_path().with_file_name(format!("{SCRIPT}.js"));
    std::fs::write(&path, script(&pids, s.folder().unwrap_or_default()))?;
    let bus = gio::bus_get_future(gio::BusType::Session).await?;
    let ask = |method, args: Option<_>| {
        let flags = gio::DBusCallFlags::NONE;
        bus.call_future(Some("org.kde.KWin"), "/Scripting", "org.kde.kwin.Scripting", method, args.as_ref(), None, flags, 2000)
    };
    ask("loadScript", Some((path.to_string_lossy().as_ref(), SCRIPT).to_variant())).await?;
    // not `run` on the script's own object: that is found by a number, and KWin can give two scripts the same one
    ask("start", None).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lineage_walks_up_to_the_parents() {
        let me = std::process::id();
        let pids = lineage(me);
        assert_eq!(pids.get(..2), Some(&[me, std::os::unix::process::parent_id()][..]));
        assert!(!pids.contains(&1) && !pids.contains(&0), "init has no windows: {pids:?}");
        assert_eq!(lineage(0x3fff_fff0), [0x3fff_fff0]); // above pid_max: gone, so nothing but itself
    }

    /// `sleep` plays an agent: once in a terminal (from `script`) and once in the background, both in the same folder.
    #[test]
    fn finds_the_terminal_that_shows_a_folder() {
        let folder = std::env::temp_dir().join(format!("ai-notch-terminal-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let start = |argv: &[&str]| std::process::Command::new(argv[0]).args(&argv[1..]).current_dir(&folder).spawn().unwrap();
        let mut both = [start(&["script", "-qec", "exec sleep 20", "/dev/null"]), start(&["setsid", "sleep", "20"])];
        let find = || terminals("sleep", folder.to_str().unwrap());
        for _ in 0..100 {
            if !find().is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let found: Vec<_> = find().into_iter().map(lineage).collect();
        let elsewhere = terminals("sleep", "/nowhere");
        for child in &mut both {
            child.kill().unwrap();
            child.wait().unwrap();
        }
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found.len(), 1, "only the one in a terminal: {found:?}");
        assert_eq!(found[0][1], both[0].id());
        assert!(elsewhere.is_empty());
    }

    #[test]
    fn finds_who_has_a_log_open() {
        let name = format!("ai-notch-holder-{}.jsonl", std::process::id());
        let path = std::env::temp_dir().join(&name);
        assert_eq!(holder(&name), None);
        let log = std::fs::File::create(&path).unwrap();
        assert_eq!(holder(&name), Some(std::process::id()));
        drop(log);
        std::fs::remove_file(&path).unwrap();
    }

    /// Folder names come from the agents: they must never run as code inside KWin.
    #[test]
    fn a_folder_name_stays_text_in_the_script() {
        let s = script(&[7, 3], "a\"]; evil(); [\"\\b\n");
        assert!(s.contains("[7,3]"), "{s}");
        assert!(s.contains(r#""a\"]; evil(); [\"\\b\n""#), "{s}");
    }
}
