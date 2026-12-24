//! Codex / ChatGPT desktop detection by watching Codex's session logs
//! ($CODEX_HOME/sessions/YYYY/MM/DD/rollout-*-<thread id>.jsonl) with inotify (gio::FileMonitor), on Windows as told in `logs`.
//! Works without hooks, which Codex only runs after the user trusts them in its review screen. Only the moment when it
//! asks for an OK is not in the logs: `ai-notch hook codex` tells about that.
//! Event-driven: nothing runs unless Codex appends to a log.
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[cfg(unix)]
use gtk::gio;
#[cfg(unix)]
use gtk::prelude::*;
use serde_json::Value;

use crate::emit::now_secs;
use crate::state::{Agent, Event, State};

#[derive(Default)]
struct Tail {
    offset: u64,
    partial: Vec<u8>,
    cwd: Option<String>,
    /// Whether `head` calls it the log of a helper; None until that was read.
    helper: Option<bool>,
    /// Codex's own reviewer gives the OKs, not the user.
    reviewed: bool,
}

pub struct Watcher {
    tails: RefCell<HashMap<PathBuf, Tail>>,
    #[cfg(unix)]
    monitors: RefCell<Vec<gio::FileMonitor>>,
    sink: Box<dyn Fn(Event)>,
}

fn sessions_dir() -> Option<PathBuf> {
    let home = std::env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(crate::install::home().ok()?.join(".codex")))?;
    Some(home.join("sessions"))
}

fn is_rollout(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "jsonl")
        && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("rollout-"))
}

/// rollout-2026-12-17T19-08-00-<uuid>.jsonl -> <uuid> (the thread id hooks also use).
fn thread_id(p: &Path) -> String {
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    stem.get(stem.len().saturating_sub(36)..).unwrap_or(&stem).to_owned()
}

/// The ChatGPT app wraps every tool call in `exec` with JS like `tools.exec_command({...})`.
fn inner_tool(input: &str) -> Option<String> {
    let rest = &input[input.find("tools.")? + 6..];
    let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    (!name.is_empty()).then_some(name)
}

/// What one log line means: a state change, the settings of a turn, or nothing.
#[derive(Debug, PartialEq)]
enum Line {
    State(State, Option<String>),
    Turn { cwd: Option<String>, reviewed: bool },
}

fn parse_line(line: &str) -> Option<Line> {
    // Cheap prefilter: most lines are big message/reasoning items we never need to parse.
    const MARKERS: [&str; 8] = [
        "\"task_started\"",
        "\"task_complete\"",
        "\"turn_aborted\"",
        "\"custom_tool_call\"",
        "\"custom_tool_call_output\"",
        "\"function_call\"",
        "\"function_call_output\"",
        "\"turn_context\"",
    ];
    if !MARKERS.iter().any(|m| line.contains(m)) {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    let p = v.get("payload")?;
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    match (v.get("type")?.as_str()?, p.get("type").and_then(Value::as_str)) {
        ("turn_context", _) => {
            Some(Line::Turn { cwd: s(p, "cwd"), reviewed: s(p, "approvals_reviewer").is_some_and(|who| who != "user") })
        }
        ("event_msg", Some("task_started")) => Some(Line::State(State::Thinking, None)),
        ("event_msg", Some("task_complete")) => Some(Line::State(State::Done, None)),
        ("event_msg", Some("turn_aborted")) => Some(Line::State(State::Idle, None)),
        ("response_item", Some("custom_tool_call" | "function_call")) => {
            let name = s(p, "name");
            let tool = match name.as_deref() {
                Some("exec") => s(p, "input").as_deref().and_then(inner_tool).or(name),
                _ => name,
            };
            Some(Line::State(State::ToolRunning, tool))
        }
        ("response_item", Some("custom_tool_call_output" | "function_call_output")) => {
            Some(Line::State(State::Thinking, None))
        }
        _ => None,
    }
}

/// What the first line of a log says: the folder, and whether it belongs to a helper (a subagent, or the reviewer that
/// gives OKs), whose work is part of another session. None while that line is still being written.
fn head(path: &Path) -> Option<(Option<String>, bool)> {
    let mut line = Vec::new();
    BufReader::new(std::fs::File::open(path).ok()?).read_until(b'\n', &mut line).ok()?;
    let v: Value = serde_json::from_slice(line.strip_suffix(b"\n")?).unwrap_or_default();
    let cwd = v.pointer("/payload/cwd").and_then(Value::as_str).map(str::to_owned);
    Some((cwd, v.pointer("/payload/source/subagent").is_some()))
}

impl Watcher {
    #[cfg(unix)]
    fn watch_dir(self: &Rc<Self>, dir: &Path, at_startup: bool) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let monitor = match gio::File::for_path(dir).monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
            Ok(m) => m,
            Err(e) => return eprintln!("ai-notch: cannot watch {}: {e}", dir.display()),
        };
        monitor.set_rate_limit(100); // ms; default 800 would lag the notch
        let me = Rc::downgrade(self);
        monitor.connect_changed(move |_, file, _, event| {
            let (Some(me), Some(path)) = (me.upgrade(), file.path()) else { return };
            match event {
                gio::FileMonitorEvent::Created if path.is_dir() => me.watch_dir(&path, false),
                gio::FileMonitorEvent::Created | gio::FileMonitorEvent::Changed if is_rollout(&path) => me.read_new(&path),
                gio::FileMonitorEvent::Deleted => drop(me.tails.borrow_mut().remove(&path)),
                _ => {}
            }
        });
        self.monitors.borrow_mut().push(monitor);
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                self.watch_dir(&path, at_startup);
            } else if at_startup && is_rollout(&path) {
                // Skip history: only what Codex appends from now on matters.
                let offset = entry.metadata().map_or(0, |m| m.len());
                self.tails.borrow_mut().insert(path, Tail { offset, ..Tail::default() });
            }
        }
    }

    pub fn read_new(&self, path: &Path) {
        let mut lines = Vec::new();
        let cwd = {
            let mut tails = self.tails.borrow_mut();
            let tail = tails.entry(path.to_owned()).or_default(); // unseen = created after startup
            let Ok(mut f) = std::fs::File::open(path) else { return };
            let len = f.metadata().map_or(0, |m| m.len());
            if len < tail.offset {
                *tail = Tail::default(); // truncated/rewritten
            }
            if tail.helper.is_none() {
                let Some((cwd, helper)) = head(path) else { return };
                (tail.cwd, tail.helper) = (cwd, Some(helper));
            }
            if tail.helper == Some(true) {
                return;
            }
            if f.seek(SeekFrom::Start(tail.offset)).is_err() {
                return;
            }
            let mut chunk = Vec::new();
            let Ok(n) = f.read_to_end(&mut chunk) else { return };
            tail.offset += n as u64;
            tail.partial.extend_from_slice(&chunk);
            while let Some(i) = tail.partial.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = tail.partial.drain(..=i).collect();
                match parse_line(&String::from_utf8_lossy(&line)) {
                    Some(Line::Turn { cwd, reviewed }) => (tail.cwd, tail.reviewed) = (cwd.or(tail.cwd.take()), reviewed),
                    Some(Line::State(s, t)) => lines.push((s, t)),
                    None => {}
                }
            }
            tail.cwd.clone()
        };
        let session_id = thread_id(path);
        for (state, tool_name) in lines {
            (self.sink)(Event {
                agent: Agent::Codex,
                session_id: session_id.clone(),
                state,
                tool_name,
                cwd: cwd.clone(),
                pid: None, // stale-session expiry covers a crashed app
                timestamp: now_secs(),
            });
        }
    }

    /// Whether an OK that this session asks for is the user's to give, and not that of Codex's own reviewer.
    /// Reads the log first: whatever it says by now happened before the question.
    pub fn asks_user(&self, session_id: &str) -> bool {
        let Some(log) = self.tails.borrow().keys().find(|log| thread_id(log) == session_id).cloned() else { return true };
        self.read_new(&log);
        !self.tails.borrow().get(&log).is_some_and(|tail| tail.reviewed)
    }
}

/// Starts watching; the returned value must be kept alive for as long as watching should last.
#[cfg(unix)]
pub fn start(sink: impl Fn(Event) + 'static) -> Option<Rc<Watcher>> {
    let dir = sessions_dir()?;
    std::fs::create_dir_all(&dir).ok()?; // Codex creates it lazily; watch even before first use
    let w = Rc::new(Watcher { tails: RefCell::default(), monitors: RefCell::default(), sink: Box::new(sink) });
    w.watch_dir(&dir, true);
    Some(w)
}

/// Starts watching: each log that has something new goes to `logged`, and `window` is told; then it is time for `read_new`.
#[cfg(windows)]
pub fn start(window: windows_sys::Win32::Foundation::HWND, logged: std::sync::mpsc::Sender<PathBuf>, sink: impl Fn(Event) + 'static) -> Option<Rc<Watcher>> {
    let dir = sessions_dir()?;
    if !dir.parent()?.is_dir() {
        return None; // no Codex: `daemon` tries again when it comes
    }
    std::fs::create_dir_all(&dir).ok()?;
    // Skip history: only what Codex appends from now on matters.
    let mut known = Vec::new();
    let mut dirs = vec![dir.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.metadata() {
                Ok(m) if m.is_dir() => dirs.push(path),
                // the folder may be late with how long a file is that is still open
                Ok(m) if is_rollout(&path) => known.push((m.modified().ok(), std::fs::metadata(&path).map_or(m.len(), |m| m.len()), path)),
                _ => {}
            }
        }
    }
    let tails = known.iter().map(|(_, offset, path)| (path.clone(), Tail { offset: *offset, ..Tail::default() })).collect();
    known.sort();
    let recent = known.into_iter().rev().map(|(.., path)| path).take(logs::MOST).collect();
    let window = window as usize; // a number may go to another thread
    std::thread::spawn(move || {
        logs::watch(&dir, recent, |log| {
            let _ = logged.send(log.to_owned());
            // SAFETY: plain call; the window lives as long as the process.
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(window as _, crate::daemon::LOGGED, 0, 0) };
        });
    });
    Some(Rc::new(Watcher { tails: RefCell::new(tails), sink: Box::new(sink) }))
}

/// How Windows tells that a log has grown. For its folder it does so at once only when the log is closed, and Codex keeps
/// it open: so each recent one gets an "oplock", a promise that Windows breaks as soon as somebody writes into the file.
#[cfg(windows)]
mod logs {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::IO::*;
    use windows_sys::Win32::System::Ioctl::*;
    use windows_sys::Win32::System::Threading::*;

    /// So many logs at once; one more, and the one that is silent for longest is only watched through its folder.
    pub const MOST: usize = 8;

    struct Log {
        path: PathBuf,
        file: HANDLE,
        /// Where Windows tells about the promise, and what it was asked with. They must not move.
        told: Box<(OVERLAPPED, REQUEST_OPLOCK_INPUT_BUFFER, REQUEST_OPLOCK_OUTPUT_BUFFER)>,
        promised: bool,
        len: u64,
        grown: Instant,
    }

    fn open(path: &Path, access: u32, flags: u32) -> Option<HANDLE> {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `name` ends with a zero and outlives the call. Nobody is kept from anything with that file.
        let file = unsafe { CreateFileW(name.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, null(), OPEN_EXISTING, flags, null_mut()) };
        (file != INVALID_HANDLE_VALUE).then_some(file)
    }

    fn event() -> OVERLAPPED {
        // SAFETY: plain call.
        OVERLAPPED { hEvent: unsafe { CreateEventW(null(), 1, 0, null()) }, ..Default::default() }
    }

    impl Log {
        fn new(path: PathBuf) -> Option<Log> {
            let file = open(&path, FILE_GENERIC_READ, FILE_FLAG_OVERLAPPED)?;
            let ask = REQUEST_OPLOCK_INPUT_BUFFER {
                StructureVersion: REQUEST_OPLOCK_CURRENT_VERSION as u16,
                StructureLength: size_of::<REQUEST_OPLOCK_INPUT_BUFFER>() as u16,
                RequestedOplockLevel: OPLOCK_LEVEL_CACHE_READ,
                Flags: REQUEST_OPLOCK_INPUT_FLAG_REQUEST,
            };
            let told = Box::new((event(), ask, REQUEST_OPLOCK_OUTPUT_BUFFER::default()));
            let mut log = Log { path, file, told, promised: false, len: 0, grown: Instant::now() };
            log.len = log.size();
            log.ask();
            Some(log)
        }

        fn ask(&mut self) {
            let (told, ask, answer) = &mut *self.told;
            // SAFETY: all of it stays where it is until the promise is broken, or `drop` has taken it back.
            unsafe {
                ResetEvent(told.hEvent);
                let (len, room) = (size_of_val(ask) as u32, size_of_val(answer) as u32);
                let done = DeviceIoControl(self.file, FSCTL_REQUEST_OPLOCK, (&raw const *ask).cast(), len, (&raw mut *answer).cast(), room, null_mut(), told);
                self.promised = done == 0 && GetLastError() == ERROR_IO_PENDING;
            }
        }

        /// Also makes Windows notice in the folder how long the file is.
        fn size(&self) -> u64 {
            let mut len = 0;
            // SAFETY: plain query on our own handle.
            unsafe { GetFileSizeEx(self.file, &mut len) };
            len as u64
        }
    }

    impl Drop for Log {
        fn drop(&mut self) {
            let mut len = 0;
            // SAFETY: both are ours. Windows has let go of the buffers when the wait for it ends.
            unsafe {
                if self.promised && CancelIoEx(self.file, &self.told.0) != 0 {
                    GetOverlappedResult(self.file, &self.told.0, &mut len, 1);
                }
                CloseHandle(self.file);
                CloseHandle(self.told.0.hEvent);
            }
        }
    }

    /// Sleeps until something is written, and tells which file it was. Only where a file system knows no such promise (a
    /// network drive), it looks how long the recent logs are: each second while they grow, then more and more seldom.
    pub fn watch(dir: &Path, recent: Vec<PathBuf>, tell: impl Fn(&Path)) {
        let Some(folder) = open(dir, FILE_LIST_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED) else {
            return eprintln!("ai-notch: cannot watch {}: {}", dir.display(), std::io::Error::last_os_error());
        };
        let mut logs: Vec<Log> = recent.into_iter().filter_map(Log::new).collect();
        println!("Codex: {} recent logs, promised: {}", logs.len(), logs.iter().filter(|l| l.promised).count());
        let (mut told, mut changes) = (event(), vec![0u32; 4096]);
        loop {
            let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
            // SAFETY: `changes` and `told` stay where they are until Windows is done with them.
            let asked = unsafe {
                ResetEvent(told.hEvent);
                ReadDirectoryChangesW(folder, changes.as_mut_ptr().cast(), changes.len() as u32 * 4, 1, what, null_mut(), &mut told, None)
            };
            if asked == 0 {
                return eprintln!("ai-notch: cannot watch {}: {}", dir.display(), std::io::Error::last_os_error());
            }
            // until the folder has something to say
            loop {
                let events: Vec<_> = [told.hEvent].into_iter().chain(logs.iter().filter(|l| l.promised).map(|l| l.told.0.hEvent)).collect();
                let silent = logs.iter().filter(|l| !l.promised).map(|l| l.grown.elapsed()).min();
                let pause = silent.map_or(INFINITE, |silent| (silent / 20).clamp(Duration::from_secs(1), Duration::from_secs(30)).as_millis() as u32);
                // SAFETY: the events are open, and so many.
                let woken = unsafe { WaitForMultipleObjects(events.len() as u32, events.as_ptr(), 0, pause) };
                if woken == WAIT_FAILED {
                    return eprintln!("ai-notch: cannot wait for Codex: {}", std::io::Error::last_os_error());
                }
                if woken == WAIT_OBJECT_0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30)); // the promise is broken before the writing
                for log in &mut logs {
                    // SAFETY: plain query.
                    if log.promised && unsafe { WaitForSingleObject(log.told.0.hEvent, 0) } == WAIT_OBJECT_0 {
                        log.ask(); // before looking: what is written after that breaks it again
                    }
                    let len = log.size();
                    if len != log.len {
                        (log.len, log.grown) = (len, Instant::now());
                        tell(&log.path);
                    }
                }
            }
            let mut len = 0;
            // SAFETY: it is done; `changes` has `len` bytes of it.
            unsafe { GetOverlappedResult(folder, &told, &mut len, 0) };
            for log in names(&changes, len as usize).into_iter().map(|name| dir.join(name)).filter(|p| super::is_rollout(p)) {
                tell(&log);
                match logs.iter_mut().find(|l| l.path == log) {
                    Some(known) => (known.len, known.grown) = (known.size(), Instant::now()),
                    None => {
                        let new = Log::new(log.clone());
                        logs.extend(new);
                        tell(&log); // written while that was set up
                        if logs.len() > MOST {
                            let oldest = (0..logs.len()).min_by_key(|i| logs[*i].grown).unwrap_or(0);
                            logs.remove(oldest);
                        }
                    }
                }
            }
        }
    }

    /// The files in a list of `FILE_NOTIFY_INFORMATION`, each once. Empty when there were too many for it.
    fn names(changes: &[u32], len: usize) -> Vec<PathBuf> {
        let (mut all, mut at) = (Vec::new(), 0);
        while at * 4 + 12 <= len {
            let (next, bytes) = (changes[at] as usize / 4, changes[at + 2] as usize);
            let text = changes[at + 3..].iter().flat_map(|c| [*c as u16, (*c >> 16) as u16]).take(bytes / 2).collect::<Vec<_>>();
            let name = PathBuf::from(String::from_utf16_lossy(&text));
            if !all.contains(&name) {
                all.push(name);
            }
            if next == 0 {
                break;
            }
            at += next;
        }
        all
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_the_list_of_changes() {
            let entry = |next: u32, name: &str| {
                let mut text: Vec<u16> = name.encode_utf16().collect();
                let bytes = text.len() as u32 * 2;
                text.resize(text.len().next_multiple_of(2), 0);
                [next, 3, bytes].into_iter().chain(text.chunks(2).map(|c| c[0] as u32 | (c[1] as u32) << 16)).collect::<Vec<_>>()
            };
            let first = entry(20, "abc");
            let list: Vec<u32> = first.iter().copied().chain(entry(20, "abc")).chain(entry(0, "d.jsonl")).collect();
            assert_eq!(first.len() * 4, 20);
            assert_eq!(names(&list, list.len() * 4), ["abc", "d.jsonl"].map(PathBuf::from));
            assert!(names(&list, 0).is_empty());
        }

        #[test]
        fn a_log_that_stays_open_is_heard() {
            let dir = std::env::temp_dir().join(format!("ai-notch-logs-{}", std::process::id()));
            std::fs::create_dir_all(dir.join("2026")).unwrap();
            let log = dir.join("2026").join("rollout-x.jsonl");
            let mut file = std::fs::File::create(&log).unwrap();
            let (heard, hears) = std::sync::mpsc::channel();
            let (at, recent) = (dir.clone(), vec![log.clone()]);
            std::thread::spawn(move || watch(&at, recent, |log| drop(heard.send(log.to_owned()))));
            std::thread::sleep(Duration::from_millis(300));
            while hears.try_recv().is_ok() {}
            for _ in 0..3 {
                std::io::Write::write_all(&mut file, b"{}\n").unwrap();
                assert_eq!(hears.recv_timeout(Duration::from_secs(3)).as_deref(), Ok(&*log));
            }
            let other = dir.join("rollout-y.jsonl"); // not one folder down: Wine does not tell about that
            std::fs::write(&other, "{}\n").unwrap();
            let end = Instant::now() + Duration::from_secs(3);
            assert!(std::iter::from_fn(|| hears.recv_timeout(end.saturating_duration_since(Instant::now())).ok()).any(|log| log == other));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_line_shapes() {
        let st = |l: &str| parse_line(l);
        assert_eq!(
            st(r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"t"}}"#),
            Some(Line::State(State::Thinking, None))
        );
        assert_eq!(
            st(r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"exec","input":"text(await tools.exec_command({cmd:\"ls\"}))"}}"#),
            Some(Line::State(State::ToolRunning, Some("exec_command".into())))
        );
        assert_eq!(
            st(r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin"}}"#),
            Some(Line::State(State::ToolRunning, Some("apply_patch".into())))
        );
        assert_eq!(
            st(r#"{"type":"response_item","payload":{"type":"custom_tool_call_output","output":"ok"}}"#),
            Some(Line::State(State::Thinking, None))
        );
        assert_eq!(st(r#"{"type":"event_msg","payload":{"type":"task_complete"}}"#), Some(Line::State(State::Done, None)));
        assert_eq!(st(r#"{"type":"event_msg","payload":{"type":"turn_aborted"}}"#), Some(Line::State(State::Idle, None)));
        assert_eq!(
            st(r#"{"type":"turn_context","payload":{"cwd":"/p/app"}}"#),
            Some(Line::Turn { cwd: Some("/p/app".into()), reviewed: false })
        );
        assert_eq!(st(r#"{"type":"response_item","payload":{"type":"message","content":"big"}}"#), None);
        // a message that merely mentions a marker is parsed but ignored
        assert_eq!(st(r#"{"type":"response_item","payload":{"type":"message","content":"\"task_complete\""}}"#), None);
    }

    type Heard = Rc<RefCell<Vec<(State, Option<String>)>>>;

    /// A watcher, what it reports, and a log to write lines to.
    fn watched(name: &str) -> (Watcher, Heard, PathBuf, impl Fn(&str)) {
        let path = std::env::temp_dir().join(format!("rollout-{}-{name}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (heard, log) = (Heard::default(), path.clone());
        let sink = heard.clone();
        let w = Watcher {
            tails: RefCell::default(),
            #[cfg(unix)]
            monitors: RefCell::default(),
            sink: Box::new(move |ev| sink.borrow_mut().push((ev.state, ev.cwd))),
        };
        let add = move |text: &str| {
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&log).unwrap();
            std::io::Write::write_all(&mut f, text.as_bytes()).unwrap();
        };
        (w, heard, path, add)
    }

    const STARTED: &str = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\"}}\n";

    #[test]
    fn a_helpers_log_is_not_a_session() {
        let (w, heard, path, add) = watched("helper");
        add(r#"{"type":"session_meta","payload":{"cwd":"/p","source":{"subagent":{"other":"guardian"}}}}"#);
        w.read_new(&path); // the first line is still being written: it could be anyone's
        add("\n");
        add(STARTED);
        w.read_new(&path);
        assert_eq!(*heard.borrow(), []);
        std::fs::remove_file(&path).unwrap();

        let (w, heard, path, add) = watched("own");
        add(r#"{"type":"session_meta","payload":{"cwd":"/p","source":"cli"}}"#);
        w.read_new(&path);
        add("\n");
        add(STARTED);
        w.read_new(&path);
        assert_eq!(*heard.borrow(), [(State::Thinking, Some("/p".into()))]);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn knows_who_gives_the_ok() {
        let (w, heard, path, add) = watched("asks-0000-0000-0000-0000-000000000000");
        let turn = |reviewer| format!("{STARTED}{{\"type\":\"turn_context\",\"payload\":{{\"cwd\":\"/p\"{reviewer}}}}}\n");
        let id = thread_id(&path);
        assert!(w.asks_user(&id), "a session without a log: better ask once too often");
        add("{\"type\":\"session_meta\",\"payload\":{\"cwd\":\"/p\"}}\n");
        w.read_new(&path);
        add(&turn(""));
        assert!(w.asks_user(&id));
        assert_eq!(heard.borrow().len(), 1, "what led to the question is read before the question counts");
        add(&turn(",\"approvals_reviewer\":\"auto_review\""));
        assert!(!w.asks_user(&id));
        add(&turn(",\"approvals_reviewer\":\"user\""));
        assert!(w.asks_user(&id));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn ids_and_tools() {
        let p = Path::new("/x/rollout-2026-12-17T19-08-00-01a28439-5949-7961-9ddd-df48f44b9c9c.jsonl");
        assert!(is_rollout(p));
        assert_eq!(thread_id(p), "01a28439-5949-7961-9ddd-df48f44b9c9c");
        assert!(!is_rollout(Path::new("/x/history.jsonl")));
        assert_eq!(inner_tool("await tools.web__run({q:1})").as_deref(), Some("web__run"));
        assert_eq!(inner_tool("no tools here"), None);
    }
}
