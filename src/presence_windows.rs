//! Which agents are "open" on Windows, without polling: those that have a window. Windows tells when one comes to the front,
//! and when a process ends. An app that starts without showing a window is still found by its folder: Chromium keeps a
//! `lockfile` there that Windows deletes with the process, VS Code (Grok Build) a `code.lock` that holds the process id.
use std::collections::HashMap;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WAIT_TIMEOUT};
use windows_sys::Win32::Storage::FileSystem::{FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FindFirstChangeNotificationW, FindNextChangeNotification};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId};
use windows_sys::core::BOOL;

use crate::state::Agent;

const APPS: [(&str, Agent); 4] = [
    ("Claude", Agent::Claude),
    ("Codex", Agent::Codex), // the ChatGPT desktop app's
    ("Cursor", Agent::Cursor), // Grok Build is a Cursor build
    ("Antigravity", Agent::Antigravity),
];

pub struct Process {
    pub name: String,
    pub parent: u32,
    /// Windows does not tell.
    pub in_terminal: bool,
}

/// From a list made at the first call: for a hook, which ends right after.
pub fn process(pid: u32) -> Option<Process> {
    static ALL: OnceLock<HashMap<u32, (String, u32)>> = OnceLock::new();
    let (name, parent) = ALL.get_or_init(processes).get(&pid)?;
    Some(Process { name: name.clone(), parent: *parent, in_terminal: false })
}

/// All that run now: name and parent.
pub fn processes() -> HashMap<u32, (String, u32)> {
    let mut all = HashMap::new();
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `entry` has the size it says, and the list is closed once.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut more = list != INVALID_HANDLE_VALUE && Process32FirstW(list, &mut entry) != 0;
        while more {
            let name = entry.szExeFile.split(|c| *c == 0).next().unwrap_or_default();
            all.insert(entry.th32ProcessID, (String::from_utf16_lossy(name).to_lowercase(), entry.th32ParentProcessID));
            more = Process32NextW(list, &mut entry) != 0;
        }
        if list != INVALID_HANDLE_VALUE {
            CloseHandle(list);
        }
    }
    all
}

/// The programs of an agent, for when we do not know which process it is.
pub fn programs(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::Claude => &["claude.exe"],
        Agent::Codex => &["codex.exe", "chatgpt.exe"],
        Agent::Cursor => &["cursor.exe"],
        Agent::Antigravity => &["antigravity.exe"],
        Agent::Custom => &[],
    }
}

/// Whose program this is.
fn agent_of(program: &str) -> Option<Agent> {
    let name = program.rsplit('\\').next()?.to_lowercase();
    match name.strip_suffix(".exe")? {
        "claude" => Some(Agent::Claude),
        "codex" => Some(Agent::Codex),
        "cursor" => Some(Agent::Cursor),
        n if n.starts_with("chatgpt") => Some(Agent::Codex),
        n if n.starts_with("grok") => Some(Agent::Cursor),
        n if n.starts_with("antigravity") => Some(Agent::Antigravity),
        _ => None,
    }
}

/// The agents that have a window, also a hidden one (an app in the notification area has that), and its process.
pub fn windows() -> Vec<(Agent, u32)> {
    unsafe extern "system" fn found(window: HWND, all: LPARAM) -> BOOL {
        let mut pid = 0;
        // SAFETY: `all` is from the call below, which waits for this.
        unsafe {
            GetWindowThreadProcessId(window, &mut pid);
            (*(all as *mut Vec<u32>)).push(pid);
        }
        1
    }
    let mut pids: Vec<u32> = Vec::new();
    // SAFETY: `pids` outlives the call.
    unsafe { EnumWindows(Some(found), (&raw mut pids) as LPARAM) };
    pids.sort();
    pids.dedup();
    pids.into_iter().filter_map(|pid| Some((agent_of(&program(pid)?)?, pid))).collect()
}

/// The file a process runs.
fn program(pid: u32) -> Option<String> {
    let (mut path, mut len) = ([0; 1024], 1024);
    // SAFETY: `path` is as long as we say, and the handle is closed once.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let known = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (known != 0).then(|| String::from_utf16_lossy(&path[..len as usize]))
    }
}

const SHELLS: [&str; 6] = ["cmd.exe", "powershell.exe", "pwsh.exe", "bash.exe", "sh.exe", "conhost.exe"];

/// Who runs this hook: the first above us that is not the shell it was started through.
pub fn caller() -> Option<u32> {
    above(std::process::id(), process)
}

fn above(pid: u32, process: impl Fn(u32) -> Option<Process>) -> Option<u32> {
    let mut at = process(pid)?.parent;
    for _ in 0..8 {
        let p = process(at)?;
        if !SHELLS.contains(&p.name.as_str()) {
            return Some(at);
        }
        at = p.parent;
    }
    None
}

/// A handle that is signaled when that process ends. None if it is gone already (or not ours to look at).
pub fn end_of(pid: u32) -> Option<HANDLE> {
    // SAFETY: plain calls; a handle that nobody gets is closed.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return None;
        }
        if WaitForSingleObject(process, 0) != WAIT_TIMEOUT {
            CloseHandle(process);
            return None;
        }
        Some(process)
    }
}

/// A folder that Windows tells about.
pub struct Folder {
    /// Signaled when a file in there comes or goes, or a folder.
    pub changed: HANDLE,
}

impl Folder {
    pub fn watch(dir: &Path, folders: bool) -> Option<Folder> {
        let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
        let what = if folders { FILE_NOTIFY_CHANGE_DIR_NAME } else { FILE_NOTIFY_CHANGE_FILE_NAME };
        // SAFETY: `path` ends with a zero and outlives the call.
        let changed = unsafe { FindFirstChangeNotificationW(path.as_ptr(), 0, what) };
        (changed != INVALID_HANDLE_VALUE).then_some(Folder { changed })
    }

    /// To be called after `changed` was signaled, before looking again.
    pub fn rearm(&self) {
        // SAFETY: `changed` stays open as long as the notch runs.
        unsafe { FindNextChangeNotification(self.changed) };
    }
}

/// The folder of an agent's desktop app.
pub struct App {
    pub agent: Agent,
    dir: PathBuf,
    pub folder: Folder,
}

pub enum Lock {
    /// Not running.
    None,
    /// Gone together with the app.
    File,
    /// May be left behind when this process crashes.
    Process(u32),
}

impl App {
    pub fn lock(&self) -> Lock {
        if self.dir.join("lockfile").exists() {
            return Lock::File;
        }
        let pid = std::fs::read_to_string(self.dir.join("code.lock")).ok().and_then(|pid| pid.trim().parse().ok());
        pid.map_or(Lock::None, Lock::Process)
    }
}

/// The apps that are installed. Those from the Microsoft Store have a "Roaming" folder of their own.
pub fn apps() -> Vec<App> {
    let folder = |var| std::env::var_os(var).map(PathBuf::from);
    let packages = folder("LOCALAPPDATA").and_then(|local| std::fs::read_dir(local.join("Packages")).ok());
    let store = packages.into_iter().flatten().flatten().map(|package| package.path().join(r"LocalCache\Roaming"));
    let homes: Vec<_> = folder("APPDATA").into_iter().chain(store).collect();
    let all = homes.iter().flat_map(|home| APPS.map(|(name, agent)| (home.join(name), agent)));
    all.filter(|(dir, _)| dir.is_dir()).filter_map(|(dir, agent)| Some(App { folder: Folder::watch(&dir, false)?, agent, dir })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_programs_of_agents() {
        let of = |name: &str| agent_of(&format!(r"C:\Program Files\x\{name}"));
        assert_eq!(["Claude.exe", "ChatGPT.exe", "codex.exe", "Cursor.exe"].map(of), [Agent::Claude, Agent::Codex, Agent::Codex, Agent::Cursor].map(Some));
        assert_eq!(["Grok Build.exe", "Antigravity IDE.exe"].map(of), [Agent::Cursor, Agent::Antigravity].map(Some));
        assert_eq!(["Claude Setup.exe", "ai-notch.exe", "explorer.exe", "claude"].map(of), [None; 4]);
    }

    #[test]
    fn finds_the_agent_above_the_shells() {
        let table = |pid| {
            let (name, parent) = match pid {
                1 => ("ai-notch.exe", 2),
                2 => ("cmd.exe", 3),
                3 => ("powershell.exe", 4),
                4 => ("codex.exe", 5),
                5 => ("windowsterminal.exe", 6),
                10 => ("ai-notch.exe", 11), // by hand, from a terminal that is gone
                11 => ("cmd.exe", 99),
                _ => return None,
            };
            Some(Process { name: name.into(), parent, in_terminal: false })
        };
        assert_eq!([1, 10].map(|pid| above(pid, table)), [Some(4), None]);
    }
}
