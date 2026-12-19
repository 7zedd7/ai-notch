//! `ai-notch hook <agent> [payload] [--event E]`: turns an agent's native hook JSON into a notch event.
//! Claude Code, Codex, Cursor and Antigravity hooks pass JSON on stdin; Codex `notify` passes it as argv[1].
//! Prints nothing to stdout (Cursor reads stdout as a decision; silence = Cursor decides), except
//! Antigravity's `PreToolUse`, which fails CLOSED without `{"decision":"allow"}` on stdout.
use std::io::{Read, Write};
use std::process::ExitCode;

use serde_json::Value;

use crate::emit::{now_secs, send};
use crate::state::{Agent, Event, State};

#[derive(clap::Args)]
pub struct HookArgs {
    agent: Agent,
    /// JSON payload; read from stdin when omitted.
    payload: Option<String>,
    /// Event name, for agents whose payload lacks `hook_event_name` (Antigravity).
    #[arg(long)]
    event: Option<String>,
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
/// Covers Claude Code / Codex (PascalCase), Cursor (camelCase, native and imported-from-Claude),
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
        "Notification" => match str_at(v, &["notification_type"])? {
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
        // Esc/Ctrl+C mid-turn: Claude Code and Codex skip `Stop` then, so this is the only end signal.
        "Interrupt" => State::Idle,
        _ => return None,
    };
    Some((state, None))
}

fn event(agent: Agent, v: &Value, event_flag: Option<&str>, ppid: u32) -> Option<Event> {
    let name = first(v, &[&["hook_event_name"], &["type"]]).or(event_flag)?;
    let (state, tool_name) = map(name, v)?;
    // Cursor also runs the Claude Code hooks in ~/.claude/settings.json; only its payloads carry cursor_version.
    let agent = if agent == Agent::Claude && str_at(v, &["cursor_version"]).is_some() { Agent::Cursor } else { agent };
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
        pid: Some(ppid),
        timestamp: now_secs(),
    })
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
        let mut buf = String::new();
        let _ = std::io::stdin().read_to_string(&mut buf);
        buf
    });
    // Hooks are installed as `exec ai-notch hook ...`, so our parent is the agent process itself.
    // SAFETY: getppid has no preconditions.
    let ppid = unsafe { libc::getppid() } as u32;
    let v: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
    if let Some(ev) = event(a.agent, &v, a.event.as_deref(), ppid) {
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
        let ev = event(Agent::Antigravity, &json!({"conversationId":"c1"}), Some("Stop"), 9).unwrap();
        assert_eq!((ev.session_id.as_str(), ev.state, ev.agent), ("c1", State::Done, Agent::Antigravity));
        assert!(ev.cwd.is_some(), "falls back to our cwd");
    }

    #[test]
    fn builds_events_and_detects_cursor_running_claude_hooks() {
        let ev = event(Agent::Claude, &json!({"hook_event_name":"Stop","session_id":"s1","cwd":"/p"}), None, 42).unwrap();
        assert_eq!((ev.session_id.as_str(), ev.state, ev.cwd.as_deref(), ev.pid), ("s1", State::Done, Some("/p"), Some(42)));
        assert_eq!(ev.agent, Agent::Claude);
        let ev = event(
            Agent::Claude,
            &json!({"hook_event_name":"preToolUse","session_id":"c9","cursor_version":"2.1","tool_name":"Shell"}),
            None,
            1,
        )
        .unwrap();
        assert_eq!((ev.agent, ev.state), (Agent::Cursor, State::ToolRunning));
        let ev = event(
            Agent::Cursor,
            &json!({"hook_event_name":"afterFileEdit","conversation_id":"k1","workspace_roots":["/w/app"]}),
            None,
            1,
        )
        .unwrap();
        assert_eq!((ev.session_id.as_str(), ev.cwd.as_deref()), ("k1", Some("/w/app")));
        let ev = event(Agent::Codex, &json!({"type":"agent-turn-complete","thread-id":"t9","cwd":"/c"}), None, 7).unwrap();
        assert_eq!((ev.session_id.as_str(), ev.state), ("t9", State::Done));
        assert!(event(Agent::Claude, &json!({"hook_event_name":"Stop"}), None, 1).is_none(), "no session id");
        assert!(event(Agent::Claude, &Value::Null, Some("Stop"), 1).is_none(), "garbage input");
    }
}
