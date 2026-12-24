use std::io::Write;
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
        let _ = tx.send(deliver(line.as_bytes()));
    });
    let _ = rx.recv_timeout(TIMEOUT);
}

#[cfg(unix)]
fn deliver(line: &[u8]) -> std::io::Result<()> {
    let mut socket = std::os::unix::net::UnixStream::connect(crate::socket_path())?;
    socket.set_write_timeout(Some(TIMEOUT))?;
    socket.write_all(line)
}

#[cfg(windows)]
fn deliver(line: &[u8]) -> std::io::Result<()> {
    use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
    use windows_sys::Win32::{Foundation::ERROR_PIPE_BUSY, Storage::FileSystem::SECURITY_IDENTIFICATION, System::Pipes::WaitNamedPipeW};
    let path = crate::socket_path();
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    loop {
        // whoever is at the other end may ask who we are, but not act as us
        match std::fs::OpenOptions::new().write(true).security_qos_flags(SECURITY_IDENTIFICATION).open(&path) {
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                // SAFETY: `name` ends with a zero and outlives the call.
                unsafe { WaitNamedPipeW(name.as_ptr(), TIMEOUT.as_millis() as u32) };
            }
            pipe => return pipe?.write_all(line),
        }
    }
}
