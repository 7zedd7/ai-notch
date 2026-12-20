mod codex_watch;
mod config;
mod claude;
mod daemon;
mod emit;
mod hook;
mod indicator;
mod mascot;
mod pet;
mod presence;
mod install;
mod run;
mod state;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "ai-notch", version, about = "Top-center AI agent status notch for KDE Wayland")]
struct Cli {
    #[command(subcommand)]
    command: Command,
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
    /// Merge hooks into Claude Code, Grok Build / Cursor and Antigravity configs (with backups)
    InstallHooks,
}

pub fn socket_path() -> PathBuf {
    // SAFETY: getuid never fails and has no preconditions.
    PathBuf::from(format!("/run/user/{}/ai-notch.sock", unsafe { libc::getuid() }))
}

fn main() -> std::process::ExitCode {
    match Cli::parse().command {
        Command::Daemon => daemon::run(),
        Command::Emit(args) => emit::run(args),
        Command::Hook(args) => hook::run(args),
        Command::Run(args) => run::run(args),
        Command::InstallHooks => install::run(),
    }
}
