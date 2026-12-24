use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Hash, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum Agent {
    Claude,
    Codex,
    Cursor,
    Antigravity,
    /// Generic fallback kept for the CLAUDE.md schema (`emit`/`run` from scripts).
    Custom,
}

impl Agent {
    pub fn label(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
            Agent::Codex => "ChatGPT", // the desktop app most people run Codex through
            Agent::Cursor => "Grok Build",
            Agent::Antigravity => "Antigravity",
            Agent::Custom => "Agent",
        }
    }

    /// The name of its command-line program.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn command(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Cursor => "grok",
            Agent::Antigravity => "agy",
            Agent::Custom => "",
        }
    }
}

/// What the agent is doing, derived from state + tool name; drives the indicator animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Idle,
    Thinking,
    Command,
    Change,
    Read,
    Search,
    Web,
    Delegate,
    Tool,
    Approval,
    Done,
    Error,
}

/// Tool-name buckets, after CodeIsland's categories (covers Claude, Codex, Cursor and Antigravity names).
pub fn classify_tool(tool: &str) -> Op {
    let n = tool.to_ascii_lowercase().replace('-', "_");
    let has = |pats: &[&str]| pats.iter().any(|p| n.contains(p));
    if n.starts_with("mcp") || n.starts_with("web") || has(&["webfetch", "websearch", "web_fetch", "web_search", "fetch_url", "read_url", "browser"]) {
        Op::Web
    } else if n == "task" || n == "agent" || has(&["subagent", "spawn_agent"]) {
        Op::Delegate
    } else if n == "bash" || n == "command" || has(&["shell", "exec_command", "run_command", "execute_command", "terminal", "write_stdin"]) {
        Op::Command
    } else if has(&["edit", "write", "apply_patch", "replace", "create_file", "delete_file", "move_file"]) {
        Op::Change
    } else if n == "read" || has(&["read_file", "view_file", "list_dir", "notebookread"]) {
        Op::Read
    } else if n == "grep" || n == "glob" || n == "find" || n == "ls" || has(&["search"]) {
        Op::Search
    } else {
        Op::Tool
    }
}

/// How long the icon of a fresh `done` / `error` keeps moving.
pub const DONE_FLASH: Duration = Duration::from_millis(1200);

/// An active session with no pid to check and no event for this long is presumed dead.
pub const STALE_AFTER: Duration = Duration::from_secs(30 * 60);

/// Declared in ascending urgency so `Ord` gives the priority directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum State {
    Idle,
    Done,
    Thinking,
    ToolRunning,
    Error,
    NeedsApproval,
}

impl State {
    pub fn op(self, tool: Option<&str>) -> Op {
        match self {
            State::Idle => Op::Idle,
            State::Thinking => Op::Thinking,
            State::ToolRunning => tool.map_or(Op::Tool, classify_tool),
            State::NeedsApproval => Op::Approval,
            State::Done => Op::Done,
            State::Error => Op::Error,
        }
    }

    /// The agent is mid-turn (elapsed time is counting).
    pub fn is_working(self) -> bool {
        matches!(self, State::Thinking | State::ToolRunning | State::NeedsApproval)
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub fn css(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Done => "done",
            State::Thinking => "thinking",
            State::ToolRunning => "tool_running",
            State::Error => "error",
            State::NeedsApproval => "needs_approval",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Done => "done",
            State::Thinking => "thinking",
            State::ToolRunning => "running",
            State::Error => "error",
            State::NeedsApproval => "needs approval",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripIcon {
    pub agent: Agent,
    /// working right now: the mark animates
    pub live: bool,
    /// needs the user's eye: approval / error / done (shown as a coloured dot)
    pub status: Option<State>,
    /// when the session behind `status` entered that state
    pub since: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub agent: Agent,
    pub session_id: String,
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default)]
    pub timestamp: u64,
}

#[derive(Clone, Debug)]
pub struct AgentSession {
    pub agent: Agent,
    pub session_id: String,
    pub state: State,
    pub tool_name: Option<String>,
    pub cwd: Option<String>,
    pub pid: Option<u32>,
    /// Bumped on every update: ties in urgency go to the most recent session.
    pub seq: u64,
    /// When the current state was entered.
    pub since: Instant,
    pub turn_start: Instant,
    /// Set once the turn stops working (done/error/idle); elapsed freezes there.
    pub turn_end: Option<Instant>,
    /// When the last event for this session arrived.
    pub updated: Instant,
}

impl AgentSession {
    /// The name of the project folder it works in.
    pub fn folder(&self) -> Option<&str> {
        self.cwd.as_deref()?.rsplit(|c| c == '/' || cfg!(windows) && c == '\\').find(|p| !p.is_empty())
    }

    pub fn elapsed(&self, now: Instant) -> Duration {
        self.turn_end.unwrap_or(now).saturating_duration_since(self.turn_start)
    }

    /// Needs per-frame redraws: working / approval, or a `done` / `error` still flashing.
    pub fn animating(&self, now: Instant) -> bool {
        match self.state {
            State::Idle => false,
            // brief flash, then a still frame: both stay on screen until dealt with
            State::Done | State::Error => now.saturating_duration_since(self.since) < DONE_FLASH,
            _ => true,
        }
    }
}

pub fn fmt_elapsed(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        _ => format!("{}h{:02}m", s / 3600, s / 60 % 60),
    }
}

#[derive(Default)]
pub struct Store {
    pub sessions: HashMap<String, AgentSession>,
    seq: u64,
}

impl Store {
    /// Returns true if the session needs the user now and did not before.
    pub fn apply(&mut self, ev: Event, now: Instant) -> bool {
        self.seq += 1;
        let prev = self.sessions.remove(&ev.session_id);
        let asks = ev.state == State::NeedsApproval && prev.as_ref().is_none_or(|p| p.state != ev.state);
        let working = ev.state.is_working();
        let (turn_start, turn_end) = match &prev {
            Some(p) if p.state.is_working() => (p.turn_start, (!working).then_some(now)),
            Some(p) if !working => (p.turn_start, p.turn_end),
            _ => (now, (!working).then_some(now)),
        };
        let s = AgentSession {
            since: prev.as_ref().filter(|p| p.state == ev.state).map_or(now, |p| p.since),
            turn_start,
            turn_end,
            updated: now,
            agent: ev.agent,
            state: ev.state,
            tool_name: ev.tool_name,
            // Hooks may omit these on some events; keep what we already know.
            cwd: ev.cwd.or_else(|| prev.as_ref().and_then(|p| p.cwd.clone())),
            pid: ev.pid.or_else(|| prev.as_ref().and_then(|p| p.pid)),
            seq: self.seq,
            session_id: ev.session_id,
        };
        self.sessions.insert(s.session_id.clone(), s);
        asks
    }

    /// The user has seen the results: every sticky `done` -> `idle`. Returns true if any changed.
    pub fn acknowledge(&mut self) -> bool {
        let mut changed = false;
        for s in self.sessions.values_mut().filter(|s| s.state == State::Done) {
            s.state = State::Idle;
            s.tool_name = None;
            changed = true;
        }
        changed
    }

    /// Safety net for missed end events: idles active sessions that have no pid (so no exit
    /// watch covers them) and have been silent for `STALE_AFTER`. Returns true if any changed.
    pub fn expire_stale(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for s in self.sessions.values_mut() {
            if s.pid.is_none() && !matches!(s.state, State::Idle | State::Done) && now.saturating_duration_since(s.updated) >= STALE_AFTER {
                s.state = State::Idle;
                s.tool_name = None;
                s.turn_end.get_or_insert(now);
                changed = true;
            }
        }
        changed
    }

    pub fn animating(&self, now: Instant) -> bool {
        self.sessions.values().any(|s| s.animating(now))
    }

    /// Removes every session of a process that exited. Returns true if any was removed.
    pub fn remove_pid(&mut self, pid: u32) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(|_, s| s.pid != Some(pid));
        self.sessions.len() != before
    }

    /// One compact-pill icon per present agent, in a fixed order so icons never jump around.
    /// Present = its app is open (`open`), it has a non-idle session, or a session whose
    /// process is still running (exited processes are removed via `remove_pid`).
    pub fn strip(&self, open: impl Fn(Agent) -> bool) -> Vec<StripIcon> {
        [Agent::Claude, Agent::Codex, Agent::Cursor, Agent::Antigravity, Agent::Custom]
            .into_iter()
            .filter_map(|agent| {
                let mine = || self.sessions.values().filter(move |s| s.agent == agent);
                let present = open(agent) || mine().any(|s| s.state != State::Idle || s.pid.is_some());
                // most urgent thing waiting for the user (Ord: approval > error > done)
                let urgent = mine()
                    .filter(|s| matches!(s.state, State::NeedsApproval | State::Error | State::Done))
                    .max_by_key(|s| s.state);
                present.then(|| StripIcon {
                    agent,
                    live: mine().any(|s| matches!(s.state, State::Thinking | State::ToolRunning)),
                    status: urgent.map(|s| s.state),
                    since: urgent.map(|s| s.since),
                })
            })
            .collect()
    }

    /// Mid-turn or errored: the only states that need liveness checks (done waits for the user).
    pub fn any_running(&self) -> bool {
        self.sessions.values().any(|s| s.state.is_working() || s.state == State::Error)
    }

    /// Most urgent first; ties broken by most recent update.
    pub fn ranked(&self) -> Vec<&AgentSession> {
        let mut v: Vec<_> = self.sessions.values().collect();
        v.sort_by(|a, b| b.state.cmp(&a.state).then(b.seq.cmp(&a.seq)));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(id: &str, state: State) -> Event {
        Event { agent: Agent::Claude, session_id: id.into(), state, tool_name: None, cwd: None, pid: None, timestamp: 0 }
    }

    impl Store {
        fn apply_now(&mut self, e: Event) {
            self.apply(e, Instant::now());
        }
    }

    #[test]
    fn turn_timing_counts_while_working_and_freezes_after() {
        let mut s = Store::default();
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        s.apply(ev("a", State::Thinking), at(0));
        s.apply(ev("a", State::ToolRunning), at(1000));
        assert_eq!(s.sessions["a"].elapsed(at(3000)), Duration::from_secs(3));
        assert!(s.animating(at(3000)));
        s.apply(ev("a", State::Done), at(4000));
        assert_eq!(s.sessions["a"].elapsed(at(9000)), Duration::from_secs(4));
        assert!(s.animating(at(4100)) && !s.animating(at(5500)));
        s.apply(ev("a", State::Thinking), at(10_000)); // new turn
        assert_eq!(s.sessions["a"].elapsed(at(11_000)), Duration::from_secs(1));
    }

    #[test]
    fn tells_when_a_session_starts_to_need_you() {
        use State::*;
        let (mut s, now) = (Store::default(), Instant::now());
        let asks = [Thinking, NeedsApproval, NeedsApproval, Thinking, NeedsApproval, Done].map(|state| s.apply(ev("a", state), now));
        assert_eq!(asks, [false, true, false, false, true, false]);
        assert!(s.apply(ev("b", NeedsApproval), now), "another session has a question of its own");
    }

    #[test]
    fn tool_classification() {
        for (t, op) in [
            ("Bash", Op::Command), ("exec_command", Op::Command), ("run_terminal_cmd", Op::Command), ("Shell", Op::Command),
            ("Edit", Op::Change), ("Write", Op::Change), ("apply_patch", Op::Change), ("replace_file_content", Op::Change),
            ("Read", Op::Read), ("view_file", Op::Read), ("read_file", Op::Read),
            ("Grep", Op::Search), ("Glob", Op::Search), ("grep_search", Op::Search),
            ("WebFetch", Op::Web), ("mcp__github__search", Op::Web), ("mcp:docs", Op::Web), ("read_url_content", Op::Web), ("web__run", Op::Web),
            ("Task", Op::Delegate), ("TodoWrite", Op::Change), ("Mystery", Op::Tool),
        ] {
            assert_eq!(classify_tool(t), op, "{t}");
        }
        assert_eq!(State::ToolRunning.op(None), Op::Tool);
        assert_eq!(State::NeedsApproval.op(Some("Bash")), Op::Approval);
    }

    #[test]
    fn stale_sessions_without_pid_go_idle() {
        let mut s = Store::default();
        let t0 = Instant::now();
        s.apply(ev("nopid", State::Thinking), t0);
        s.apply(Event { pid: Some(7), ..ev("haspid", State::ToolRunning) }, t0);
        assert!(!s.expire_stale(t0 + STALE_AFTER - Duration::from_secs(1)));
        assert!(s.expire_stale(t0 + STALE_AFTER));
        assert_eq!(s.sessions["nopid"].state, State::Idle);
        assert_eq!(s.sessions["haspid"].state, State::ToolRunning, "pid sessions end via their exit watch");
        assert!(!s.expire_stale(t0 + STALE_AFTER * 2), "idempotent");
    }

    #[test]
    fn elapsed_format() {
        assert_eq!(fmt_elapsed(Duration::from_secs(42)), "42s");
        assert_eq!(fmt_elapsed(Duration::from_secs(185)), "3m05s");
        assert_eq!(fmt_elapsed(Duration::from_secs(3720)), "1h02m");
    }

    #[test]
    fn priority_order() {
        use State::*;
        let mut v = vec![Idle, NeedsApproval, Thinking, Done, Error, ToolRunning];
        v.sort();
        v.reverse();
        assert_eq!(v, [NeedsApproval, Error, ToolRunning, Thinking, Done, Idle]);
    }

    #[test]
    fn ranked_puts_most_urgent_first() {
        let mut s = Store::default();
        s.apply_now(ev("a", State::Thinking));
        s.apply_now(ev("b", State::NeedsApproval));
        s.apply_now(ev("c", State::Done));
        let ids: Vec<_> = s.ranked().iter().map(|x| x.session_id.as_str()).collect();
        assert_eq!(ids, ["b", "a", "c"]);
    }

    #[test]
    fn parses_full_and_minimal_json() {
        let full: Event = serde_json::from_str(
            r#"{"agent":"codex","session_id":"s1","state":"needs_approval","tool_name":"Bash","cwd":"/x","pid":42,"timestamp":1734600000}"#,
        )
        .unwrap();
        assert_eq!(full.agent, Agent::Codex);
        assert_eq!(full.state, State::NeedsApproval);
        assert_eq!(full.pid, Some(42));
        let min: Event = serde_json::from_str(r#"{"agent":"claude","session_id":"s","state":"tool_running"}"#).unwrap();
        assert_eq!(min.state, State::ToolRunning);
        assert!(serde_json::from_str::<Event>(r#"{"agent":"claude","session_id":"s","state":"bogus"}"#).is_err());
        // round-trip what `emit` sends
        assert_eq!(serde_json::from_str::<Event>(&serde_json::to_string(&full).unwrap()).unwrap(), full);
    }

    #[test]
    fn strip_shows_present_agents_in_fixed_order() {
        let mut s = Store::default();
        let mut e = ev("cur", State::Idle);
        e.agent = Agent::Cursor;
        e.pid = Some(42);
        s.apply_now(e); // idle but its process runs: present, static
        let mut e = ev("gpt-old", State::Idle);
        e.agent = Agent::Codex;
        s.apply_now(e); // idle, no pid (log-watched): present only while the app is open
        s.apply_now(ev("cl", State::ToolRunning));
        s.apply_now(ev("cl2", State::Done));
        let icons = s.strip(|_| false);
        let agents: Vec<_> = icons.iter().map(|i| i.agent).collect();
        assert_eq!(agents, [Agent::Claude, Agent::Cursor]);
        assert!(icons[0].live && icons[0].status == Some(State::Done));
        assert!(!icons[1].live && icons[1].status.is_none());
        assert_eq!(s.strip(|a| a == Agent::Codex)[1].agent, Agent::Codex);
        assert!(s.remove_pid(42));
        assert_eq!(s.strip(|_| false).len(), 1);
        s.apply_now(ev("cl3", State::NeedsApproval));
        assert_eq!(s.strip(|_| false)[0].status, Some(State::NeedsApproval));
    }

    #[test]
    fn done_sticks_until_acknowledged() {
        let mut s = Store::default();
        s.apply_now(ev("a", State::Done));
        s.apply_now(ev("b", State::Thinking));
        s.expire_stale(Instant::now() + STALE_AFTER * 2); // idles the silent "b", never a done
        assert_eq!(s.sessions["a"].state, State::Done);
        assert!(s.acknowledge());
        assert_eq!(s.sessions["a"].state, State::Idle);
        assert!(!s.acknowledge());
        // a new prompt replaces done without any acknowledgement
        s.apply_now(ev("a", State::Done));
        s.apply_now(ev("a", State::Thinking));
        assert_eq!(s.sessions["a"].state, State::Thinking);
        // done alone needs no liveness timer
        let mut d = Store::default();
        d.apply_now(ev("a", State::Done));
        assert!(!d.any_running());
    }

    #[test]
    fn keeps_pid_and_removes_exited() {
        let mut s = Store::default();
        s.apply_now(Event { pid: Some(7), ..ev("a", State::Thinking) });
        s.apply_now(ev("a", State::ToolRunning));
        s.apply_now(ev("b", State::Thinking));
        assert_eq!(s.sessions["a"].pid, Some(7));
        assert!(s.remove_pid(7));
        assert!(!s.sessions.contains_key("a") && s.sessions.contains_key("b"));
    }
}
