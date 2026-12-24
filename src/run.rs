//! `ai-notch run --agent X -- cmd...`: reports `thinking` while cmd runs, then `done` or `error`.
use std::process::{Command, ExitCode, ExitStatus};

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

#[cfg(unix)]
extern "C" fn ignore(_: libc::c_int) {}

#[cfg(windows)]
unsafe extern "system" fn ignore(_: u32) -> windows_sys::core::BOOL {
    1
}

#[cfg(unix)]
fn code(status: ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

#[cfg(windows)]
fn code(status: ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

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
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGINT, ignore as *const () as libc::sighandler_t)
    };
    // SAFETY: `ignore` lives as long as the process. Only "ignore all" would reach the child, a handler does not.
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(ignore), 1)
    };
    let code = match Command::new(program).args(&a.command[1..]).status() {
        Ok(status) => code(status),
        Err(e) => {
            eprintln!("ai-notch run: cannot start {}: {e}", program.display());
            127
        }
    };
    ev.state = if code == 0 { State::Done } else { State::Error };
    ev.timestamp = now_secs();
    send(&ev);
    ExitCode::from(if (0..=255).contains(&code) { code as u8 } else { 255 })
}
