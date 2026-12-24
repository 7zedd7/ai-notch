mod codex_watch;
mod config;
mod claude;
#[cfg_attr(windows, path = "window.rs")]
mod daemon;
mod drawer;
mod emit;
mod frames;
mod hook;
mod indicator;
mod mascot;
mod paint;
mod pet;
mod pet_file;
#[cfg_attr(windows, path = "presence_windows.rs")]
mod presence;
mod install;
#[cfg_attr(windows, path = "jump_windows.rs")]
mod jump;
#[cfg(windows)]
mod menu;
mod rail;
#[cfg(any(windows, test))]
mod lens;
mod run;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod sheet;
mod state;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "ai-notch", version, about = "AI agent status notch for KDE Wayland")]
struct Cli {
    /// Without a command (as the app menu launches it): connect the installed agents and
    /// start the notch. The first time, this also turns on start at login.
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the GTK4 overlay notch and socket listener
    Daemon,
    /// Send one state event to the daemon (always exits 0 on socket errors)
    Emit(emit::EmitArgs),
    /// Translate an agent's native hook JSON (stdin, or argv for Codex `notify`) into an event
    Hook(hook::HookArgs),
    /// Run a command, reporting `thinking` then `done`/`error`
    Run(run::RunArgs),
    /// Merge hooks into the configs of Claude Code, Codex, Grok, Grok Build / Cursor and Antigravity (with backups)
    InstallHooks,
    /// Put the notch in its place for this user, with everything that belongs to it
    #[cfg(windows)]
    Install(setup::InstallArgs),
    /// Remove it again
    #[cfg(windows)]
    Uninstall(setup::UninstallArgs),
}

/// Where the notch listens.
#[cfg(unix)]
pub fn socket_path() -> PathBuf {
    // SAFETY: getuid never fails and has no preconditions.
    PathBuf::from(format!("/run/user/{}/ai-notch.sock", unsafe { libc::getuid() }))
}

/// Where the notch listens: a pipe that only this user and administrators can write to (that is what a pipe is like
/// unless told otherwise).
#[cfg(windows)]
pub fn socket_path() -> PathBuf {
    let (mut name, mut len) = ([0; 257], 257);
    // SAFETY: `name` is as long as we say. (WSL does not hand on the variable for it.)
    unsafe { windows_sys::Win32::System::WindowsProgramming::GetUserNameW(name.as_mut_ptr(), &mut len) };
    PathBuf::from(format!(r"\\.\pipe\ai-notch-{}", String::from_utf16_lossy(&name[..(len as usize).saturating_sub(1)])))
}

fn main() -> std::process::ExitCode {
    let command = Cli::parse().command;
    // Grok also runs Claude Code's hooks, but leaves out their arguments. A hook gets its JSON through a pipe, someone's
    // double click does not.
    #[cfg(windows)]
    let command = command.or_else(|| {
        use windows_sys::Win32::{Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType}, System::Console::{GetStdHandle, STD_INPUT_HANDLE}};
        // SAFETY: plain queries.
        let piped = unsafe { GetFileType(GetStdHandle(STD_INPUT_HANDLE)) } == FILE_TYPE_PIPE;
        piped.then(|| Command::Hook(hook::HookArgs::of(state::Agent::Claude)))
    });
    match command {
        #[cfg(unix)]
        None => install::open(),
        #[cfg(windows)]
        None => setup::open(),
        #[cfg(windows)]
        Some(Command::Install(args)) => setup::install(args),
        #[cfg(windows)]
        Some(Command::Uninstall(args)) => setup::uninstall(args),
        Some(Command::Daemon) => daemon::run(),
        Some(Command::Emit(args)) => emit::run(args),
        Some(Command::Hook(args)) => hook::run(args),
        Some(Command::Run(args)) => run::run(args),
        Some(Command::InstallHooks) => install::run(),
    }
}
