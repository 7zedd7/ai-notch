//! Which agents are "open", without polling:
//! - desktop apps (Claude, ChatGPT/Codex, Grok Build/Cursor, Antigravity) are Electron apps that
//!   hold a `SingletonLock` symlink (`<host>-<pid>`) in their config dir while running, or for
//!   VS Code forks (Grok Build) a `code.lock` file holding the pid; inotify sees it change and a
//!   pidfd catches the app exiting with the lock left behind;
//! - hook sessions carry the agent's pid; a pidfd tells us the moment that process exits.
use std::cell::Cell;
use std::ffi::{c_int, c_uint, c_void};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::gio;
use gtk::prelude::*;

use crate::state::Agent;

const APPS: [(&str, Agent); 4] = [
    ("Claude", Agent::Claude),
    ("Codex", Agent::Codex), // the ChatGPT desktop app's user-data dir
    ("Cursor", Agent::Cursor), // Cursor, and Grok Build (a Cursor build) on Linux
    ("Antigravity", Agent::Antigravity),
];

unsafe extern "C" {
    // glib-unix; libglib is already linked through gtk, the Rust bindings just don't expose it.
    fn g_unix_fd_add(fd: c_int, condition: c_uint, func: FdFunc, data: *mut c_void) -> c_uint;
}
type FdFunc = unsafe extern "C" fn(c_int, c_uint, *mut c_void) -> c_int;
const G_IO_IN: c_uint = 1;

unsafe extern "C" fn on_exit(fd: c_int, _: c_uint, data: *mut c_void) -> c_int {
    // SAFETY: `data` is the Box leaked in `watch_exit`, handed back exactly once (we return
    // G_SOURCE_REMOVE), and the fd is ours to close.
    let f = unsafe { Box::from_raw(data.cast::<Box<dyn FnOnce()>>()) };
    unsafe { libc::close(fd) };
    f();
    0
}

/// Calls `f` on the main loop once `pid` exits. False if the process is already gone.
pub fn watch_exit(pid: u32, f: impl FnOnce() + 'static) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return false };
    // SAFETY: plain syscall; returns a new fd or -1.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as c_int;
    if fd < 0 {
        return false;
    }
    let data = Box::into_raw(Box::new(Box::new(f) as Box<dyn FnOnce()>));
    // SAFETY: on_exit matches GUnixFDSourceFunc and takes ownership of `data`.
    unsafe { g_unix_fd_add(fd, G_IO_IN, on_exit, data.cast()) };
    true
}

/// A process as /proc tells about it.
pub struct Process {
    pub name: String,
    pub parent: u32,
    pub in_terminal: bool,
}

pub fn process(pid: u32) -> Option<Process> {
    parse_stat(&String::from_utf8_lossy(&std::fs::read(format!("/proc/{pid}/stat")).ok()?))
}

/// `pid (name) state parent group session terminal …`, where the name can hold anything, brackets too.
fn parse_stat(stat: &str) -> Option<Process> {
    let (name, rest) = stat.split_once('(')?.1.rsplit_once(')')?;
    let fields: Vec<_> = rest.split_whitespace().collect();
    Some(Process { name: name.into(), parent: fields.get(1)?.parse().ok()?, in_terminal: *fields.get(4)? != "0" })
}

/// Who runs this hook. Hooks are installed as `exec ai-notch hook ...`, so that is the agent itself.
pub fn caller() -> Option<u32> {
    Some(std::os::unix::process::parent_id())
}

const LOCKS: [&str; 2] = ["SingletonLock", "code.lock"];

/// The app's pid: `SingletonLock` -> `arch-17338`, or `code.lock` containing `17338`.
/// shortcut: a stale code.lock whose pid was reused by another process reads as open; fine until it bites.
fn lock_pid(dir: &Path) -> Option<u32> {
    if let Ok(target) = std::fs::read_link(dir.join(LOCKS[0])) {
        return target.to_string_lossy().rsplit('-').next()?.parse().ok();
    }
    std::fs::read_to_string(dir.join(LOCKS[1])).ok()?.trim().parse().ok()
}

fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// The pid of `agent`'s desktop app, if it is running.
pub fn app_pid(agent: Agent) -> Option<u32> {
    let home = config_home()?;
    APPS.iter().filter(|(_, a)| *a == agent).find_map(|(dir, _)| lock_pid(&home.join(dir)))
}

/// Watches the installed apps and reports `(agent, open)` on every change (and once at start).
/// shortcut: an app installed after the daemon started is noticed only after a daemon restart.
pub fn start(on_change: impl Fn(Agent, bool) + 'static) -> Vec<gio::FileMonitor> {
    let on_change: Rc<dyn Fn(Agent, bool)> = Rc::new(on_change);
    let Some(home) = config_home() else { return Vec::new() };
    let mut monitors = Vec::new();
    for (name, agent) in APPS {
        let dir = home.join(name);
        if !dir.is_dir() {
            continue;
        }
        let watched = Rc::new(Cell::new(0u32)); // pid with a live exit watch
        let check = {
            let (dir, on_change) = (dir.clone(), on_change.clone());
            Rc::new(move || {
                let pid = lock_pid(&dir);
                let open = pid.is_some_and(|p| {
                    if watched.get() == p {
                        return true;
                    }
                    let (on_change, watched2, dir2) = (on_change.clone(), watched.clone(), dir.clone());
                    let alive = watch_exit(p, move || {
                        watched2.set(0);
                        // crashed with the lock left behind, unless a new instance already took it
                        on_change(agent, lock_pid(&dir2).is_some_and(|q| q != p));
                    });
                    if alive {
                        watched.set(p);
                    }
                    alive
                });
                on_change(agent, open);
            })
        };
        check();
        match gio::File::for_path(&dir).monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
            Ok(m) => {
                m.connect_changed(move |_, file, _, _| {
                    if file.basename().is_some_and(|n| LOCKS.iter().any(|l| n == Path::new(l))) {
                        check();
                    }
                });
                monitors.push(m);
            }
            Err(e) => eprintln!("ai-notch: cannot watch {}: {e}", dir.display()),
        }
    }
    monitors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_watch_rejects_dead_pid() {
        assert!(!watch_exit(u32::MAX, || {}));
        assert!(!watch_exit(0x3fff_fff0, || {})); // above pid_max
    }

    #[test]
    fn reads_what_proc_says_about_a_process() {
        let look = |stat| parse_stat(stat).map(|p| (p.name, p.parent, p.in_terminal));
        assert_eq!(look("7 (codex) S 900 7 7 0 -1 4194560"), Some(("codex".into(), 900, false)));
        assert_eq!(look("8 (a) S 1 (b) R 31 8 8 34819 8 4194304"), Some(("a) S 1 (b".into(), 31, true)));
        assert_eq!(look("9 (cut off"), None);
        assert_eq!(process(std::process::id()).unwrap().parent, std::os::unix::process::parent_id());
    }

    #[test]
    fn reads_both_lock_kinds() {
        let d = std::env::temp_dir().join(format!("ai-notch-lock-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(lock_pid(&d), None);
        std::fs::write(d.join("code.lock"), "66751").unwrap();
        assert_eq!(lock_pid(&d), Some(66751));
        std::os::unix::fs::symlink("arch-17338", d.join("SingletonLock")).unwrap();
        assert_eq!(lock_pid(&d), Some(17338));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
