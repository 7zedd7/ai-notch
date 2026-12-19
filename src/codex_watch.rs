//! Codex / ChatGPT desktop detection by watching Codex's session logs
//! ($CODEX_HOME/sessions/YYYY/MM/DD/rollout-*-<thread id>.jsonl) with inotify (gio::FileMonitor).
//! Works without hooks, which Codex only runs after the user trusts them in its review screen.
//! Event-driven: nothing runs unless Codex appends to a log.
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::gio;
use gtk::prelude::*;
use serde_json::Value;

use crate::emit::now_secs;
use crate::state::{Agent, Event, State};

#[derive(Default)]
struct Tail {
    offset: u64,
    partial: Vec<u8>,
    cwd: Option<String>,
}

struct Watcher {
    tails: RefCell<HashMap<PathBuf, Tail>>,
    monitors: RefCell<Vec<gio::FileMonitor>>,
    sink: Box<dyn Fn(Event)>,
}

fn sessions_dir() -> Option<PathBuf> {
    let home = std::env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".codex")))?;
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

/// What one log line means: a state change, a cwd update, or nothing.
#[derive(Debug, PartialEq)]
enum Line {
    State(State, Option<String>),
    Cwd(String),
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
        ("turn_context" | "session_meta", _) => s(p, "cwd").map(Line::Cwd),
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

/// Reads the first line (session_meta) for the cwd of a log we started tailing mid-way.
fn first_line_cwd(path: &Path) -> Option<String> {
    let mut line = String::new();
    BufReader::new(std::fs::File::open(path).ok()?).read_line(&mut line).ok()?;
    match parse_line(&line)? {
        Line::Cwd(c) => Some(c),
        Line::State(..) => None,
    }
}

impl Watcher {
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

    fn read_new(&self, path: &Path) {
        let mut lines = Vec::new();
        let cwd = {
            let mut tails = self.tails.borrow_mut();
            let tail = tails.entry(path.to_owned()).or_default(); // unseen = created after startup
            let Ok(mut f) = std::fs::File::open(path) else { return };
            let len = f.metadata().map_or(0, |m| m.len());
            if len < tail.offset {
                *tail = Tail::default(); // truncated/rewritten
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
                    Some(Line::Cwd(c)) => tail.cwd = Some(c),
                    Some(Line::State(s, t)) => lines.push((s, t)),
                    None => {}
                }
            }
            if tail.cwd.is_none() && !lines.is_empty() {
                tail.cwd = first_line_cwd(path);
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
}

/// Starts watching; the returned value must be kept alive for as long as watching should last.
pub fn start(sink: impl Fn(Event) + 'static) -> Option<Rc<impl Sized>> {
    let dir = sessions_dir()?;
    std::fs::create_dir_all(&dir).ok()?; // Codex creates it lazily; watch even before first use
    let w = Rc::new(Watcher { tails: RefCell::default(), monitors: RefCell::default(), sink: Box::new(sink) });
    w.watch_dir(&dir, true);
    Some(w)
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
        assert_eq!(st(r#"{"type":"turn_context","payload":{"cwd":"/p/app"}}"#), Some(Line::Cwd("/p/app".into())));
        assert_eq!(st(r#"{"type":"response_item","payload":{"type":"message","content":"big"}}"#), None);
        // a message that merely mentions a marker is parsed but ignored
        assert_eq!(st(r#"{"type":"response_item","payload":{"type":"message","content":"\"task_complete\""}}"#), None);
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
