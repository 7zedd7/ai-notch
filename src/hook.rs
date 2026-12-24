//! `ai-notch hook <agent> [payload] [--event E]`: turns an agent's native hook JSON into a notch event.
//! Claude Code, Codex, Cursor, Grok and Antigravity hooks pass JSON on stdin; Codex `notify` passes it as argv[1].
//! Prints nothing to stdout (Cursor reads stdout as a decision; silence = Cursor decides), except
//! Antigravity's `PreToolUse`, which fails CLOSED without `{"decision":"allow"}` on stdout.
use std::io::{Read, Write};
use std::process::ExitCode;

use serde_json::Value;

use crate::emit::{now_secs, send};
use crate::presence::{Process, caller, process};
use crate::state::{Agent, Event, State};

#[derive(clap::Args)]
pub struct HookArgs {
    agent: Agent,
    /// JSON payload; read from stdin when omitted.
    payload: Option<String>,
    /// Event name, for agents whose payload lacks `hook_event_name` (Antigravity).
    #[arg(long)]
    event: Option<String>,
    /// The agent runs in WSL: no process here is its own.
    #[arg(long, hide = true)]
    wsl: bool,
}

#[cfg_attr(unix, allow(dead_code))]
impl HookArgs {
    pub fn of(agent: Agent) -> HookArgs {
        HookArgs { agent, payload: None, event: None, wsl: false }
    }
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(v, |v, k| v.get(k))?.as_str().filter(|s| !s.is_empty())
}

fn first<'a>(v: &'a Value, keys: &[&[&str]]) -> Option<&'a str> {
    keys.iter().find_map(|k| str_at(v, k))
}

fn tool(v: &Value) -> Option<String> {
    first(v, &[&["tool_name"], &["toolName"], &["preToolUse", "toolName"], &["postToolUse", "toolName"]]).map(str::to_owned)
}

/// Maps a hook event to (state, tool). `None` means "not a state change, send nothing".
/// Covers Claude Code / Codex / Grok (PascalCase), Cursor (camelCase, native and imported-from-Claude),
/// Antigravity (PascalCase, PreInvocation) and Codex `notify`.
fn map(event: &str, v: &Value) -> Option<(State, Option<String>)> {
    let running = |t: &str| Some((State::ToolRunning, Some(t.to_owned())));
    let state = match event {
        "SessionStart" | "SessionEnd" => State::Idle,
        "UserPromptSubmit" | "beforeSubmitPrompt" | "PreInvocation" | "afterAgentThought" => State::Thinking,
        "PostToolUse" | "PostToolUseFailure" | "postToolUse" | "postToolUseFailure" | "afterShellExecution"
        | "afterMCPExecution" => State::Thinking,
        "PreToolUse" | "preToolUse" => return Some((State::ToolRunning, tool(v))),
        "beforeShellExecution" => return running("Shell"),
        "beforeReadFile" => return running("Read"),
        // Cursor has no before-edit hook: show the edit that just happened until the next event.
        "afterFileEdit" => return running("Edit"),
        "beforeMCPExecution" => return running(&tool(v).map_or("MCP".into(), |t| format!("mcp:{t}"))),
        "PermissionRequest" => return Some((State::NeedsApproval, tool(v))),
        "Notification" => match first(v, &[&["notification_type"], &["notificationType"]])? {
            "permission_prompt" | "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input" => {
                State::NeedsApproval
            }
            _ => return None, // idle reminders, auth notices etc. are not state changes
        },
        "Stop" | "stop" | "agent-turn-complete" => {
            if str_at(v, &["error"]).is_some() || str_at(v, &["status"]) == Some("error") {
                State::Error
            } else if str_at(v, &["status"]) == Some("aborted") || str_at(v, &["terminationReason"]) == Some("USER_CANCELED") {
                State::Idle
            } else {
                State::Done
            }
        }
        "StopFailure" => State::Error,
        // Esc/Ctrl+C mid-turn: Claude Code, Codex and Grok skip `Stop` then, so this is the only end signal.
        "Interrupt" | "StopCancelled" => State::Idle,
        _ => return None,
    };
    Some((state, None))
}

fn event(agent: Agent, v: &Value, event_flag: Option<&str>, pid: Option<u32>) -> Option<Event> {
    let name = first(v, &[&["hook_event_name"], &["type"]]).or(event_flag)?;
    // Grok and Antigravity give a helper a session of its own. The one that counts waits for it.
    let root = str_at(v, &["rootConversationId"]);
    if v.get("subagentType").is_some() || root.is_some() && root != str_at(v, &["conversationId"]) {
        return None;
    }
    // The same for Codex, where its hooks tell everything because its logs are not watched (in WSL).
    if agent == Agent::Codex && v.get("agent_id").is_some() {
        return None;
    }
    let (state, tool_name) = map(name, v)?;
    // Cursor and Grok also run the Claude Code hooks in ~/.claude/settings.json; only their payloads carry these.
    let theirs = first(v, &[&["cursor_version"], &["hookEventName"]]).is_some();
    let agent = if agent == Agent::Claude && theirs { Agent::Cursor } else { agent };
    let cwd = first(v, &[&["cwd"]])
        .map(str::to_owned)
        .or_else(|| v.get("workspace_roots")?.get(0)?.as_str().map(str::to_owned))
        .or_else(|| std::env::current_dir().ok().map(|d| d.display().to_string()));
    Some(Event {
        agent,
        session_id: first(v, &[&["session_id"], &["conversation_id"], &["conversationId"], &["sessionId"], &["thread-id"]])?
            .to_owned(),
        state,
        tool_name,
        cwd,
        pid,
        timestamp: now_secs(),
    })
}

/// The process whose end is the session's end: the agent's, unless that works in the background for whoever connects
/// (as `codex`, `grok` and Grok Build do). Such a program outlives its sessions.
fn session_pid(agent: u32, process: impl Fn(u32) -> Option<Process>) -> Option<u32> {
    let p = process(agent)?;
    // on Windows a parent that ended leaves its number behind
    let on_its_own = p.parent <= 1 || process(p.parent).is_none_or(|parent| parent.name == "systemd");
    (p.in_terminal || !on_its_own).then_some(agent)
}

/// PowerShell may put a mark in front of what it hands on.
fn parse(payload: &str) -> Value {
    serde_json::from_str(payload.trim_start_matches('\u{feff}')).unwrap_or(Value::Null)
}

/// What Antigravity needs on stdout to let the tool call through to its own permission policy.
pub const ANTIGRAVITY_ALLOW: &str = r#"{"decision":"allow"}"#;

pub fn run(a: HookArgs) -> ExitCode {
    if a.agent == Agent::Antigravity && a.event.as_deref() == Some("PreToolUse") {
        // Answer before anything else can fail: no decision = the tool call is refused.
        let mut out = std::io::stdout();
        let _ = out.write_all(ANTIGRAVITY_ALLOW.as_bytes()).and_then(|_| out.flush());
    }
    let payload = a.payload.unwrap_or_else(|| {
        let mut buf = Vec::new();
        let _ = std::io::stdin().read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    });
    let v = parse(&payload);
    let pid = if a.wsl { None } else { caller().and_then(|agent| session_pid(agent, process)) };
    if let Some(ev) = event(a.agent, &v, a.event.as_deref(), pid) {
        send(&ev);
    }
    ExitCode::SUCCESS // never disturb the agent, whatever happened
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn st(v: Value) -> Option<(State, Option<String>)> {
        let name = v["hook_event_name"].as_str().unwrap().to_owned();
        map(&name, &v)
    }

    fn running(t: &str) -> Option<(State, Option<String>)> {
        Some((State::ToolRunning, Some(t.into())))
    }

    #[test]
    fn claude_events() {
        assert_eq!(st(json!({"hook_event_name":"UserPromptSubmit"})), Some((State::Thinking, None)));
        assert_eq!(st(json!({"hook_event_name":"PreToolUse","tool_name":"Bash"})), running("Bash"));
        assert_eq!(
            st(json!({"hook_event_name":"PermissionRequest","tool_name":"Edit"})),
            Some((State::NeedsApproval, Some("Edit".into())))
        );
        assert_eq!(st(json!({"hook_event_name":"PostToolUse"})), Some((State::Thinking, None)));
        assert_eq!(st(json!({"hook_event_name":"Stop"})), Some((State::Done, None)));
        assert_eq!(st(json!({"hook_event_name":"StopFailure","error":"rate_limit"})), Some((State::Error, None)));
        assert_eq!(st(json!({"hook_event_name":"SessionStart","source":"startup"})), Some((State::Idle, None)));
        assert_eq!(
            st(json!({"hook_event_name":"Notification","notification_type":"permission_prompt"})),
            Some((State::NeedsApproval, None))
        );
        assert_eq!(st(json!({"hook_event_name":"Notification","notification_type":"idle_prompt"})), None);
        assert_eq!(st(json!({"hook_event_name":"Interrupt"})), Some((State::Idle, None)));
        assert_eq!(st(json!({"hook_event_name":"FileChanged"})), None);
    }

    #[test]
    fn cursor_events() {
        assert_eq!(st(json!({"hook_event_name":"beforeSubmitPrompt"})), Some((State::Thinking, None)));
        assert_eq!(st(json!({"hook_event_name":"beforeShellExecution","command":"ls"})), running("Shell"));
        assert_eq!(st(json!({"hook_event_name":"beforeReadFile","file_path":"/a"})), running("Read"));
        assert_eq!(st(json!({"hook_event_name":"afterFileEdit","file_path":"/a"})), running("Edit"));
        assert_eq!(st(json!({"hook_event_name":"beforeMCPExecution","tool_name":"search"})), running("mcp:search"));
        assert_eq!(st(json!({"hook_event_name":"afterShellExecution"})), Some((State::Thinking, None)));
        assert_eq!(st(json!({"hook_event_name":"preToolUse","tool_name":"Shell"})), running("Shell"));
        assert_eq!(st(json!({"hook_event_name":"stop","status":"completed"})), Some((State::Done, None)));
        assert_eq!(st(json!({"hook_event_name":"stop","status":"error"})), Some((State::Error, None)));
        assert_eq!(st(json!({"hook_event_name":"stop","status":"aborted"})), Some((State::Idle, None)));
        assert_eq!(st(json!({"hook_event_name":"afterAgentResponse"})), None);
    }

    #[test]
    fn antigravity_events() {
        assert_eq!(map("PreInvocation", &json!({})), Some((State::Thinking, None)));
        assert_eq!(map("PreToolUse", &json!({"preToolUse":{"toolName":"view_file"}})), running("view_file"));
        assert_eq!(map("PreToolUse", &json!({"toolName":"run_command"})), running("run_command"));
        assert_eq!(map("Stop", &json!({"terminationReason":"USER_CANCELED"})), Some((State::Idle, None)));
        assert_eq!(map("Stop", &json!({"error":"quota"})), Some((State::Error, None)));
        let ev = event(Agent::Antigravity, &json!({"conversationId":"c1"}), Some("Stop"), Some(9)).unwrap();
        assert_eq!((ev.session_id.as_str(), ev.state, ev.agent), ("c1", State::Done, Agent::Antigravity));
        assert!(ev.cwd.is_some(), "falls back to our cwd");
        // a helper says whose it is; the main one waits for it
        let ev = |id| event(Agent::Antigravity, &json!({"conversationId": id, "rootConversationId": "c1"}), Some("Stop"), None);
        assert!(ev("c1").is_some() && ev("c2").is_none());
    }

    /// Shapes from the source of xAI's `grok` command line, which also runs the hooks made for Claude Code and Cursor.
    #[test]
    fn grok_command_line() {
        let ev = |native: &str, name: &str, more: Value| {
            let mut v = json!({"hookEventName": native, "hook_event_name": name, "sessionId": "g1", "session_id": "g1", "cwd": "/p"});
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            [Agent::Claude, Agent::Cursor].map(|hook| event(hook, &v, None, None).map(|e| (e.agent, e.state, e.tool_name)))
        };
        let both = |state, tool: Option<&str>| [Some((Agent::Cursor, state, tool.map(str::to_owned))), Some((Agent::Cursor, state, tool.map(str::to_owned)))];
        let tool = json!({"toolName": "run_terminal_command"});
        assert_eq!(ev("pre_tool_use", "PreToolUse", tool.clone()), both(State::ToolRunning, Some("run_terminal_command")));
        assert_eq!(ev("notification", "Notification", json!({"notificationType": "permission_prompt"})), both(State::NeedsApproval, None));
        assert_eq!(ev("notification", "Notification", json!({"notificationType": "task_complete"})), [None, None]);
        assert_eq!(ev("stop", "Stop", json!({"reason": "end_turn"})), both(State::Done, None));
        assert_eq!(ev("stop_cancelled", "StopCancelled", json!({"reason": "user_interrupt"})), both(State::Idle, None));
        // a helper has a session of its own that nobody sees; the main one waits for it
        assert_eq!(ev("pre_tool_use", "PreToolUse", json!({"toolName": "grep", "subagentType": "explore"})), [None, None]);
    }

    #[test]
    fn a_program_in_the_background_is_not_the_session() {
        let table = |pid| {
            let (name, parent, in_terminal) = match pid {
                1 => ("systemd", 0, false),
                900 => ("systemd", 1, false), // the login's own
                20 => ("codex", 900, false),
                30 => ("codex", 31, true),
                31 => ("systemd", 1, true), // a terminal is a terminal, whatever started it
                40 => ("claude", 41, false),
                41 => ("claude-desktop", 900, false),
                50 => ("codex.exe", 51, false), // Windows: whoever started it is gone
                _ => return None,
            };
            Some(Process { name: name.into(), parent, in_terminal })
        };
        assert_eq!([20, 30, 40, 50, 99].map(|pid| session_pid(pid, table)), [None, Some(30), Some(40), None, None]);
    }

    #[test]
    fn reads_what_powershell_hands_on() {
        assert_eq!(parse("\u{feff}{\"a\":1}\r\n"), json!({"a": 1}));
    }

    #[test]
    fn builds_events_and_detects_cursor_running_claude_hooks() {
        let ev = event(Agent::Claude, &json!({"hook_event_name":"Stop","session_id":"s1","cwd":"/p"}), None, Some(42)).unwrap();
        assert_eq!((ev.session_id.as_str(), ev.state, ev.cwd.as_deref(), ev.pid), ("s1", State::Done, Some("/p"), Some(42)));
        assert_eq!(ev.agent, Agent::Claude);
        let ev = event(
            Agent::Claude,
            &json!({"hook_event_name":"preToolUse","session_id":"c9","cursor_version":"2.1","tool_name":"Shell"}),
            None,
            Some(1),
        )
        .unwrap();
        assert_eq!((ev.agent, ev.state), (Agent::Cursor, State::ToolRunning));
        let ev = event(
            Agent::Cursor,
            &json!({"hook_event_name":"afterFileEdit","conversation_id":"k1","workspace_roots":["/w/app"]}),
            None,
            Some(1),
        )
        .unwrap();
        assert_eq!((ev.session_id.as_str(), ev.cwd.as_deref()), ("k1", Some("/w/app")));
        let ev = event(Agent::Codex, &json!({"type":"agent-turn-complete","thread-id":"t9","cwd":"/c"}), None, Some(7)).unwrap();
        assert_eq!((ev.session_id.as_str(), ev.state), ("t9", State::Done));
        assert!(event(Agent::Claude, &json!({"hook_event_name":"Stop"}), None, Some(1)).is_none(), "no session id");
        assert!(event(Agent::Claude, &Value::Null, Some("Stop"), Some(1)).is_none(), "garbage input");
    }
}
