use std::io::Write;
use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::state::{Agent, Event, State};

const TIMEOUT: Duration = Duration::from_millis(50);

#[derive(clap::Args)]
pub struct EmitArgs {
    #[arg(long)]
    agent: Agent,
    #[arg(long)]
    session: String,
    #[arg(long)]
    state: State,
    #[arg(long)]
    tool: Option<String>,
    #[arg(long)]
    cwd: Option<String>,
    #[arg(long)]
    pid: Option<u32>,
}

pub fn run(a: EmitArgs) -> ExitCode {
    let ev = Event {
        agent: a.agent,
        session_id: a.session,
        state: a.state,
        tool_name: a.tool,
        cwd: a.cwd,
        pid: a.pid,
        timestamp: now_secs(),
    };
    send(&ev);
    ExitCode::SUCCESS
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Sends one event, giving up after 50ms. Never fails: the daemon being down is not the caller's problem.
pub fn send(ev: &Event) {
    let mut line = serde_json::to_string(ev).expect("Event always serializes");
    line.push('\n');

    // std has no connect timeout for Unix sockets, so the whole send runs on a
    // worker and we stop waiting after 50ms; exiting kills a stuck worker.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = UnixStream::connect(crate::socket_path()).and_then(|mut s| {
            s.set_write_timeout(Some(TIMEOUT))?;
            s.write_all(line.as_bytes())
        });
        let _ = tx.send(res);
    });
    let _ = rx.recv_timeout(TIMEOUT);
}
