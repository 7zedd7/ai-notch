//! `ai-notch run --agent X -- cmd...`: reports `thinking` while cmd runs, then `done` or `error`.
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitCode};

use crate::emit::{now_secs, send};
use crate::state::{Agent, Event, State};

#[derive(clap::Args)]
pub struct RunArgs {
    #[arg(long, default_value = "custom")]
    agent: Agent,
    /// Session id shown in the notch (default: run-<pid>).
    #[arg(long)]
    session: Option<String>,
    /// The command to run, after `--`.
    #[arg(last = true, required = true)]
    command: Vec<String>,
}

extern "C" fn ignore(_: libc::c_int) {}

pub fn run(a: RunArgs) -> ExitCode {
    let pid = std::process::id();
    let program = std::path::Path::new(&a.command[0]);
    let mut ev = Event {
        agent: a.agent,
        session_id: a.session.unwrap_or_else(|| format!("run-{pid}")),
        state: State::Thinking,
        tool_name: program.file_name().map(|n| n.to_string_lossy().into_owned()),
        cwd: std::env::current_dir().ok().map(|d| d.display().to_string()),
        pid: Some(pid),
        timestamp: now_secs(),
    };
    send(&ev);

    // Ctrl+C reaches the whole foreground group: let the child decide, and stay alive to
    // report the outcome. A handler (unlike SIG_IGN) is reset to default for the child on exec.
    // SAFETY: `ignore` is async-signal-safe (does nothing).
    unsafe { libc::signal(libc::SIGINT, ignore as *const () as libc::sighandler_t) };
    let code = match Command::new(program).args(&a.command[1..]).status() {
        Ok(st) => st.code().unwrap_or_else(|| 128 + st.signal().unwrap_or(0)),
        Err(e) => {
            eprintln!("ai-notch run: cannot start {}: {e}", program.display());
            127
        }
    };
    ev.state = if code == 0 { State::Done } else { State::Error };
    ev.timestamp = now_secs();
    send(&ev);
    ExitCode::from(code.clamp(0, 255) as u8)
}
