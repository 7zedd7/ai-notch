//! What the open drawer says, whatever draws it.
use std::cmp::Reverse;
use std::time::Duration;

use crate::rail::Pair;
use crate::state::{AgentSession, State};

/// Its size, at least.
pub const OPEN: Pair = (340.0, 120.0);
pub const MAX_ROWS: usize = 4;
/// How long the notch takes to open or close it, or to change its size otherwise.
pub const MORPH: Duration = Duration::from_millis(320);

/// Quick at first, then slower: `t` and the result go from 0 to 1.
pub fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// The line at its top.
#[derive(PartialEq, Debug)]
pub struct Headline {
    pub title: String,
    /// What the most urgent session waits for an OK for.
    pub badge: Option<String>,
    /// A finished session is hidden behind a busier one: it still gets a green dot.
    pub done: bool,
}

/// `ranked`: all sessions, the most urgent first.
pub fn headline(ranked: &[&AgentSession]) -> Headline {
    let Some(s) = ranked.first() else { return Headline { title: "No agents".into(), badge: None, done: false } };
    let active = ranked.iter().filter(|s| s.state != State::Idle).count();
    let done: Vec<_> = ranked.iter().filter(|d| d.state == State::Done).collect();
    let approval = s.state == State::NeedsApproval;
    let title = if s.state == State::Done && done.len() == active && done.len() > 1 {
        let mut names: Vec<_> = done.iter().map(|d| d.agent.label()).collect();
        names.dedup();
        let n = if names.len() < done.len() { format!(" ({})", done.len()) } else { String::new() };
        format!("{}{n} · done", names.join(", "))
    } else {
        let what = match (&s.tool_name, s.state) {
            _ if approval => String::new(),
            (Some(t), State::ToolRunning) => format!(" · {t}"),
            _ => format!(" · {}", s.state.label()),
        };
        let more = if active > 1 { format!(" +{}", active - 1) } else { String::new() };
        format!("{}{what}{more}", s.agent.label())
    };
    let badge = approval.then(|| s.tool_name.clone().unwrap_or_else(|| "approve".into()));
    Headline { title, badge, done: s.state != State::Done && !done.is_empty() }
}

/// What a session does, for its row.
pub fn status(s: &AgentSession) -> String {
    match &s.tool_name {
        Some(t) if s.state.is_working() => format!("{} · {t}", s.state.label()),
        _ => s.state.label().to_string(),
    }
}

/// Says so in the row of a session, when a click on it finds no window.
pub const LOST: &str = "no window found";

/// The line below the rows, if there is something to say, and whether it is in the middle.
pub fn note(active: usize, listed: usize) -> Option<(String, bool)> {
    match active - listed {
        0 if listed == 0 => Some(("No active sessions".into(), true)),
        0 => None,
        more => Some((format!("+{more} more"), false)),
    }
}

/// The sessions the drawer lists, from top to bottom. The rows of an open drawer are there to be clicked, so those it
/// `shows` already keep their places whatever they do; only a more urgent one takes another's.
pub fn pick_rows<'a>(mut active: Vec<&'a AgentSession>, shows: &[String]) -> Vec<&'a AgentSession> {
    let urgency = |s: &AgentSession| if s.state == State::ToolRunning { State::Thinking } else { s.state }; // both just work
    active.sort_by_key(|s| (Reverse(urgency(s)), !shows.contains(&s.session_id)));
    active.truncate(MAX_ROWS);
    for (i, id) in shows.iter().enumerate() {
        if let Some(at) = active.iter().position(|s| s.session_id == *id) {
            let s = active.remove(at);
            active.insert(i.min(active.len()), s);
        }
    }
    active
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::state::{Agent, Event, Store};

    #[test]
    fn it_slows_down_towards_the_end() {
        assert_eq!((ease_out(-1.0), ease_out(0.0), ease_out(1.0), ease_out(2.0)), (0.0, 0.0, 1.0, 1.0));
        assert!(ease_out(0.5) > 0.8);
    }

    /// The rows for sessions that got these states one after the other, in a drawer that `shows` some already.
    fn rows(sessions: &[(&str, State)], shows: &[&str]) -> Vec<String> {
        let mut store = Store::default();
        for (id, state) in sessions {
            let ev = Event { agent: Agent::Claude, session_id: id.to_string(), state: *state, tool_name: None, cwd: None, pid: None, timestamp: 0 };
            store.apply(ev, Instant::now());
        }
        let shows: Vec<_> = shows.iter().map(|id| id.to_string()).collect();
        pick_rows(store.ranked(), &shows).iter().map(|s| s.session_id.clone()).collect()
    }

    #[test]
    fn rows_keep_their_places() {
        let sessions = [("a", State::Thinking), ("b", State::ToolRunning), ("new", State::NeedsApproval)];
        assert_eq!(rows(&sessions, &[]), ["new", "b", "a"]); // nothing shown yet: most urgent first
        assert_eq!(rows(&sessions, &["a", "b"]), ["a", "b", "new"]);
        assert_eq!(rows(&sessions, &["a", "gone", "b"]), ["a", "new", "b"]);
    }

    #[test]
    fn a_full_drawer_makes_room_only_for_who_needs_you() {
        let mut sessions = ["a", "b", "c", "d", "e"].map(|id| (id, State::Thinking));
        sessions[4].1 = State::ToolRunning;
        assert_eq!(rows(&sessions, &["a", "b", "c", "d"]), ["a", "b", "c", "d"]);
        sessions[4].1 = State::NeedsApproval;
        assert_eq!(rows(&sessions, &["a", "b", "c", "d"]), ["e", "b", "c", "d"]);
    }

    #[test]
    fn the_headline_names_the_most_urgent() {
        let told = |sessions: &[(Agent, State, Option<&str>)]| {
            let mut store = Store::default();
            for (i, (agent, state, tool)) in sessions.iter().enumerate() {
                let tool_name = tool.map(str::to_string);
                store.apply(Event { agent: *agent, session_id: i.to_string(), state: *state, tool_name, cwd: None, pid: None, timestamp: 0 }, Instant::now());
            }
            let h = headline(&store.ranked());
            (h.title, h.badge, h.done)
        };
        let (claude, codex) = (Agent::Claude, Agent::Codex);
        let says = |title: &str, badge: Option<&str>, done| (title.to_string(), badge.map(str::to_string), done);
        assert_eq!(told(&[]), says("No agents", None, false));
        assert_eq!(told(&[(claude, State::ToolRunning, Some("Bash"))]), says("Claude · Bash", None, false));
        let asks = (claude, State::NeedsApproval, Some("Edit"));
        assert_eq!(told(&[asks, (codex, State::Done, None)]), says("Claude +1", Some("Edit"), true));
        assert_eq!(told(&[(claude, State::NeedsApproval, None)]).1.as_deref(), Some("approve"));
        assert_eq!(told(&[(claude, State::Done, None), (claude, State::Done, None)]), says("Claude (2) · done", None, false));
    }

    #[test]
    fn the_note_counts_what_is_not_listed() {
        assert_eq!((note(0, 0), note(3, 3), note(6, 4)), (Some(("No active sessions".into(), true)), None, Some(("+2 more".into(), false))));
    }
}
