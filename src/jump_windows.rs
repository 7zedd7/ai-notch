//! Brings an agent's window to the front.
use std::collections::HashMap;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

use crate::presence;
use crate::state::AgentSession;

/// `pid` and the processes it runs in (shell, terminal, app), nearest first: one of them has the window. Not Explorer, which
/// starts most programs but shows none of them.
/// shortcut: Windows gives the number of a parent that has ended to others, and then it is a stranger's window; compare the
/// times they started once that bites.
fn lineage(pid: u32, all: &HashMap<u32, (String, u32)>) -> Vec<u32> {
    let mut pids: Vec<u32> = Vec::new();
    let mut at = pid;
    while let Some((name, parent)) = all.get(&at).filter(|(name, _)| name != "explorer.exe") {
        if name.is_empty() || pids.contains(&at) {
            break;
        }
        pids.push(at);
        at = *parent;
    }
    pids
}

/// Shows the window of the first of these processes that has one; of several, the one with the session's folder in its
/// title, else the last used. False if there is none.
pub fn to(s: &AgentSession) -> bool {
    let all = presence::processes();
    let pids = match s.pid {
        Some(pid) => lineage(pid, &all),
        // inside of WSL: no process here is its own, but a terminal or VS Code shows it
        None if s.cwd.as_deref().is_some_and(|dir| dir.starts_with('/')) => {
            let shows = ["windowsterminal.exe", "code.exe", "wsl.exe", "conhost.exe"];
            shows.iter().flat_map(|name| all.iter().filter(move |(_, (n, _))| n == name).map(|(pid, _)| *pid)).collect()
        }
        // it runs in the background: then the agent's app shows it
        None => all.iter().filter(|(_, (name, _))| presence::programs(s.agent).contains(&name.as_str())).map(|(pid, _)| *pid).collect(),
    };
    let windows = windows();
    let own = pids.iter().map(|pid| windows.iter().filter(|w| w.1 == *pid).collect::<Vec<_>>()).find(|own| !own.is_empty()).unwrap_or_default();
    let folder = s.folder().unwrap_or_default();
    let Some((window, ..)) = own.iter().find(|w| w.2.contains(folder)).or(own.first()) else { return false };
    // SAFETY: plain calls; a window that is gone by now makes them fail.
    unsafe {
        if IsIconic(*window) != 0 {
            ShowWindowAsync(*window, SW_RESTORE);
        }
        SetForegroundWindow(*window) != 0
    }
}

/// The windows a user can switch to, the last used first, each with a process it belongs to and its title.
fn windows() -> Vec<(HWND, u32, String)> {
    unsafe extern "system" fn found(window: HWND, all: LPARAM) -> BOOL {
        // SAFETY: from the call below, which waits for this.
        unsafe { (*(all as *mut Vec<HWND>)).push(window) };
        1
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: `all` outlives the call; the others are plain queries.
    unsafe {
        EnumWindows(Some(found), (&raw mut all) as LPARAM);
        all.into_iter()
            .filter_map(|window| {
                let mut pid = 0;
                GetWindowThreadProcessId(window, &mut pid);
                // a shell in Windows Terminal has a hidden window of its own, that belongs to the terminal's
                let shown = GetAncestor(window, GA_ROOTOWNER);
                let mut title = [0; 512];
                let len = GetWindowTextW(shown, title.as_mut_ptr(), title.len() as i32);
                let listed = IsWindowVisible(shown) != 0 && GetWindowLongW(shown, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0;
                (listed && len > 0).then(|| (shown, pid, String::from_utf16_lossy(&title[..len as usize])))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lineage_ends_at_explorer_and_in_circles() {
        let table = [(1, "explorer.exe", 9), (2, "windowsterminal.exe", 1), (3, "cmd.exe", 2), (4, "claude.exe", 3), (6, "a.exe", 7), (7, "b.exe", 6)];
        let all = table.map(|(pid, name, parent)| (pid, (name.to_string(), parent))).into();
        assert_eq!(lineage(4, &all), [4, 3, 2]);
        assert_eq!(lineage(6, &all), [6, 7]);
        assert!(lineage(99, &all).is_empty());
    }
}
