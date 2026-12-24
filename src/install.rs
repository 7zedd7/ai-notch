//! `ai-notch install-hooks`: merges notch hooks into ~/.claude/settings.json, ~/.codex/hooks.json,
//! ~/.cursor/hooks.json and Antigravity's ~/.gemini/config/hooks.json (each backed up first), and
//! gives Grok's command line a file of its own. Re-running replaces our entries instead of
//! duplicating them, and a file that is already up to date is not touched.
//!
//! `ai-notch` with no command (what the app-menu launcher runs) is `open`: connect the agents
//! that are installed and start the notch, the first time also at every login from then on.
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Value, json};

const CLAUDE_EVENTS: [&str; 9] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "Notification",
    "Stop",
    "StopFailure",
    "Interrupt",
];

/// `codex_watch` reads the rest in Codex's session logs. The user has to trust each of these in Codex.
const CODEX_EVENTS: [&str; 1] = ["PermissionRequest"];
/// Windows does not tell about the logs inside of WSL, so there the hooks tell everything.
#[cfg_attr(unix, allow(dead_code))]
const CODEX_EVENTS_WSL: [&str; 7] =
    ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PermissionRequest", "Stop", "Interrupt"];
/// Grok's command line also runs the hooks we give Claude Code and Cursor, but those files can't name `StopCancelled`
/// (what it sends when the user stops a turn), and they are not there for someone who has only Grok.
const GROK_EVENTS: [&str; 8] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "Notification",
    "Stop",
    "StopFailure",
    "StopCancelled",
];

/// Hook timeout in seconds; `Interrupt` must be quick.
fn timeout(event: &str) -> u32 {
    if event == "Interrupt" { 3 } else { 5 }
}
/// Cursor's native events (after CodeIsland's mapping). Cursor also runs our Claude hooks.
const CURSOR_EVENTS: [&str; 10] = [
    "beforeSubmitPrompt",
    "beforeShellExecution",
    "afterShellExecution",
    "beforeReadFile",
    "afterFileEdit",
    "beforeMCPExecution",
    "afterMCPExecution",
    "afterAgentThought",
    "afterAgentResponse",
    "stop",
];
/// The systemd user unit that runs the notch.
#[cfg(unix)]
pub const UNIT: &str = "app-ainotch.service";
/// Our named config inside Antigravity's hooks.json.
const ANTIGRAVITY_KEY: &str = "ai-notch";

/// Identifies our entries on re-install, whatever path/quoting the binary had.
fn is_ours(hook: &Value, agent: &str) -> bool {
    let Some(mut cmd) = hook.get("command").and_then(Value::as_str).map(str::to_owned) else { return false };
    for arg in hook.get("args").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        cmd = cmd + " " + arg;
    }
    cmd.contains("ai-notch") && cmd.contains(&format!(" hook {agent}"))
}

pub fn home() -> Result<PathBuf, String> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from).ok_or_else(|| format!("{var} is not set"))
}

/// Where the notch is once it is installed.
#[cfg(unix)]
fn installed(home: &Path) -> PathBuf {
    home.join(".local/bin/ai-notch")
}

#[cfg(windows)]
pub fn installed(home: &Path) -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").map_or_else(|| home.join(r"AppData\Local"), PathBuf::from);
    local.join(r"Programs\ai-notch\ai-notch.exe")
}

/// Prefer the installed copy so hooks keep working after `cargo clean`.
pub fn binary(home: &Path) -> Result<PathBuf, String> {
    let installed = installed(home);
    if installed.is_file() {
        return Ok(installed);
    }
    std::env::current_exe().map_err(|e| format!("cannot locate own binary: {e}"))
}

fn sh_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', r"'\''"))
}

/// The command that starts `ai-notch hook <hook>` in the shell that the agent runs hooks in. `wsl`: the agent runs on Linux
/// inside of Windows, and `bin` is where that finds the notch.
fn command(bin: &Path, hook: &str, wsl: bool) -> String {
    #[cfg(windows)]
    if !wsl {
        let long = bin.display().to_string();
        let short = Some(long.clone()).filter(|p| !needs_quotes(p)).or_else(|| short_path(bin)).unwrap_or(long);
        return windows_command(&short, hook);
    }
    // `exec` keeps the agent as our parent (pid tracking)
    format!("exec {} hook {hook}{}", sh_quote(bin), if wsl { " --wsl" } else { "" })
}

#[cfg_attr(unix, allow(dead_code))]
fn needs_quotes(path: &str) -> bool {
    !path.chars().all(|c| c.is_alphanumeric() || r"\:._-~".contains(c))
}

/// Antigravity uses cmd.exe. The others use PowerShell, or cmd.exe where the user has chosen that: without quotes the
/// same line works in both.
/// shortcut: a path that needs quotes even in its short form (like `O'Neil & Co`) may not start for Antigravity, depending
/// on how it hands the line to cmd.exe; it then works on without telling the notch.
#[cfg_attr(unix, allow(dead_code))]
fn windows_command(bin: &str, hook: &str) -> String {
    if !needs_quotes(bin) {
        format!("{bin} hook {hook}")
    } else if hook.starts_with("antigravity") {
        format!("\"{bin}\" hook {hook}")
    } else {
        format!("& '{}' hook {hook}", bin.replace('\'', "''"))
    }
}

/// The old short name of a file, like `C:\Users\JOHNDO~1\...`: no spaces. Not every disk has them.
#[cfg(windows)]
fn short_path(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    let long: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut short = [0; 1024];
    // SAFETY: `long` ends with a zero, `short` is as long as we say.
    let len = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(long.as_ptr(), short.as_mut_ptr(), short.len() as u32)
    };
    let short = String::from_utf16(short.get(..len as usize)?).ok()?;
    (len > 0 && !needs_quotes(&short)).then_some(short)
}

/// Claude Code's format, which Codex and Grok took over: removes previous ai-notch entries from every
/// event and adds fresh ones. With `args`, Claude Code starts the command itself, without a shell. Pure, for testing.
fn merge_claude(mut settings: Value, command: &str, args: Option<[&str; 2]>, agent: &str, events: &[&str]) -> Result<Value, String> {
    let root = settings.as_object_mut().ok_or("the hook file is not a JSON object")?;
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("\"hooks\" in the hook file is not an object")?;
    for groups in hooks.values_mut() {
        let Some(groups) = groups.as_array_mut() else { continue };
        for g in groups.iter_mut() {
            if let Some(list) = g.get_mut("hooks").and_then(Value::as_array_mut) {
                list.retain(|h| !is_ours(h, agent));
            }
        }
        groups.retain(|g| g.get("hooks").and_then(Value::as_array).is_none_or(|l| !l.is_empty()));
    }
    for event in events {
        let groups = hooks.entry(*event).or_insert_with(|| json!([]));
        let groups = groups.as_array_mut().ok_or(format!("hooks.{event} is not an array"))?;
        // No matcher = all tools / all sources. Sync (not async) keeps Pre/PostToolUse in order;
        // the binary gives up on the socket after 50ms and always exits 0.
        let mut hook = json!({ "type": "command", "command": command, "timeout": timeout(event) });
        if let Some(args) = args {
            hook["args"] = json!(args);
        }
        groups.push(json!({ "hooks": [hook] }));
    }
    Ok(settings)
}

/// Cursor's flat format: {"version": 1, "hooks": {event: [{"command": ...}]}}.
fn merge_cursor(mut cfg: Value, command: &str, events: &[&str]) -> Result<Value, String> {
    let root = cfg.as_object_mut().ok_or("hooks.json is not a JSON object")?;
    root.entry("version").or_insert(json!(1));
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("\"hooks\" in hooks.json is not an object")?;
    for list in hooks.values_mut().filter_map(Value::as_array_mut) {
        list.retain(|h| !is_ours(h, "cursor"));
    }
    for event in events {
        let list = hooks.entry(*event).or_insert_with(|| json!([]));
        let list = list.as_array_mut().ok_or(format!("hooks.{event} is not an array"))?;
        // Prints nothing, so Cursor's own decision stands on before* steps.
        list.push(json!({ "command": command }));
    }
    Ok(cfg)
}

/// Antigravity's named-config format; replaces only our own named entry. Tool events take
/// [{matcher, hooks: [handler]}], model events take [handler] (CodeIsland #297).
fn merge_antigravity(mut cfg: Value, bin: &Path, wsl: bool) -> Result<Value, String> {
    let root = cfg.as_object_mut().ok_or("hooks.json is not a JSON object")?;
    let cmd = |e: &str| command(bin, &format!("antigravity --event {e}"), wsl);
    // PreToolUse fails CLOSED, so if the binary is missing the shell still prints the allow-decision instead of blocking
    // every tool. (Newer versions, and all on Windows as far as we know, go on without a decision.)
    let pre = if cfg!(windows) && !wsl {
        cmd("PreToolUse")
    } else {
        format!("[ -x {} ] && {}; echo '{}'", sh_quote(bin), cmd("PreToolUse"), crate::hook::ANTIGRAVITY_ALLOW)
    };
    let handler = |c: String, timeout: u32| json!({ "type": "command", "command": c, "timeout": timeout });
    root.insert(
        ANTIGRAVITY_KEY.into(),
        json!({
            "PreInvocation": [handler(cmd("PreInvocation"), 5)],
            "PreToolUse": [{ "matcher": "*", "hooks": [handler(pre, 30)] }],
            "PostToolUse": [{ "matcher": "*", "hooks": [handler(cmd("PostToolUse"), 5)] }],
            "Stop": [handler(cmd("Stop"), 5)],
        }),
    );
    Ok(cfg)
}

fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("ai-notch-tmp");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)
}

/// Reads a JSON config; missing or empty means `{}`. Refuses (untouched) if it does not parse.
fn read_json(path: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(json!({})),
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} is not valid JSON ({e}); left untouched", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// Backs the file up (if any), then replaces it atomically. Does nothing (Ok(false)) when the
/// file already holds `value`, so running setup again leaves no new backups.
fn backup_and_write(path: &Path, current: &Value, value: &Value) -> Result<bool, String> {
    if current == value && path.exists() {
        println!("Up to date  {}", path.display());
        return Ok(false);
    }
    if path.exists() {
        let name = path.file_name().unwrap().to_string_lossy();
        let backup = path.with_file_name(format!("{name}.ai-notch-bak.{}", crate::emit::now_secs()));
        // one from this very second has what was there first: that is the one to keep
        if !backup.exists() {
            std::fs::copy(path, &backup).map_err(|e| format!("backup of {} failed, nothing changed: {e}", path.display()))?;
        }
        println!("Backed up   {}", backup.display());
    } else {
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(value).expect("Value serializes") + "\n";
    write_atomic(path, &text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(true)
}

/// Claude Code and those that took over its hooks: name, folder in the user's own, file in that, and what we call it.
/// Cursor and Grok run Claude Code's hooks too, and are told apart by what they send.
const LIKE_CLAUDE: [(&str, &str, &str, &str, &[&str]); 3] = [
    ("Claude Code", ".claude", "settings.json", "claude", &CLAUDE_EVENTS),
    ("ChatGPT / Codex", ".codex", "hooks.json", "codex", &CODEX_EVENTS),
    ("Grok's command line", ".grok", "hooks/ai-notch.json", "cursor", &GROK_EVENTS),
];

/// ~/.gemini alone may be plain Gemini CLI.
fn has_antigravity(home: &Path) -> bool {
    let dirs = ["config", "antigravity", "antigravity-ide", "antigravity-cli", "antigravity-acp"];
    dirs.iter().any(|d| home.join(".gemini").join(d).is_dir())
}

/// The agents whose folders are in `home`.
#[cfg_attr(unix, allow(dead_code))]
pub fn agents(home: &Path) -> Vec<&'static str> {
    let mut there: Vec<_> = LIKE_CLAUDE.iter().filter(|(_, dir, ..)| home.join(dir).is_dir()).map(|a| a.0).collect();
    there.extend(home.join(".cursor").is_dir().then_some("Grok Build / Cursor"));
    there.extend(has_antigravity(home).then_some("Antigravity"));
    there
}

/// Gives the agents in `home` our hooks, which run `bin`. `all`: also Claude Code when ~/.claude doesn't exist yet (the
/// explicit `install-hooks` does; the app launcher only connects agents that are installed).
pub fn connect(home: &Path, bin: &Path, all: bool, wsl: bool) -> Result<(), String> {
    for (name, dir, file, agent, events) in LIKE_CLAUDE {
        if !(home.join(dir).is_dir() || all && agent == "claude") {
            println!("Skipped     {name} (no ~/{dir})");
            continue;
        }
        let events = if wsl && agent == "codex" { &CODEX_EVENTS_WSL } else { events };
        let path = home.join(dir).join(file);
        let current = read_json(&path)?;
        let merged = if cfg!(windows) && !wsl && agent == "claude" {
            merge_claude(current.clone(), &bin.display().to_string(), Some(["hook", agent]), agent, events)?
        } else {
            merge_claude(current.clone(), &command(bin, agent, wsl), None, agent, events)?
        };
        if backup_and_write(&path, &current, &tidy(merged, &current))? {
            println!("Updated     {} ({} hooks -> {})", path.display(), events.len(), bin.display());
            if agent == "codex" {
                println!("            Codex asks you once whether to trust it: say yes to see here when it needs your OK.");
            }
        }
    }

    // Cursor native hooks, only if Cursor is installed
    if home.join(".cursor").is_dir() {
        let path = home.join(".cursor/hooks.json");
        let current = read_json(&path)?;
        let merged = merge_cursor(current.clone(), &command(bin, "cursor", wsl), &CURSOR_EVENTS)?;
        if backup_and_write(&path, &current, &merged)? {
            println!("Updated     {} ({} hooks)", path.display(), CURSOR_EVENTS.len());
        }
    } else {
        println!("Skipped     Cursor (no ~/.cursor)");
    }

    if has_antigravity(home) {
        let path = home.join(".gemini/config/hooks.json");
        let current = read_json(&path)?;
        let merged = merge_antigravity(current.clone(), bin, wsl)?;
        if backup_and_write(&path, &current, &merged)? {
            println!("Updated     {} (4 hooks; for long builds also: ai-notch run --agent antigravity -- <cmd>)", path.display());
        }
    } else {
        println!("Skipped     Antigravity (no ~/.gemini/config or ~/.gemini/antigravity*); use `ai-notch run --agent antigravity -- <cmd>`");
    }

    println!("Restart running Claude Code sessions to load the new hooks.");
    Ok(())
}

pub fn install(all: bool) -> Result<(), String> {
    let home = home()?;
    connect(&home, &binary(&home)?, all, false)
}

/// Takes our hooks out of all files in `home` again, and leaves the rest as it is. One that cannot be read does not keep
/// the others from it: what went wrong is in the result.
#[cfg_attr(unix, allow(dead_code))]
pub fn disconnect(home: &Path) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut edit = |file: &str, without: &dyn Fn(Value) -> Result<Value, String>| {
        let path = home.join(file);
        let done = read_json(&path).and_then(|current| Ok((current.clone(), without(current)?)));
        if let Err(e) = done.and_then(|(old, new)| if old == new { Ok(false) } else { backup_and_write(&path, &old, &tidy(new, &old)) }) {
            wrong.push(e);
        }
    };
    for (_, dir, file, agent, _) in LIKE_CLAUDE.iter().take(2) {
        edit(&format!("{dir}/{file}"), &|v| if v.get("hooks").is_some() { merge_claude(v, "", None, agent, &[]) } else { Ok(v) });
    }
    edit(".cursor/hooks.json", &|v| if v.get("hooks").is_some() { merge_cursor(v, "", &[]) } else { Ok(v) });
    edit(".gemini/config/hooks.json", &|mut v| {
        v.as_object_mut().map(|all| all.shift_remove(ANTIGRAVITY_KEY));
        Ok(v)
    });
    // this file is all ours
    if let Err(e) = std::fs::remove_file(home.join(".grok/hooks/ai-notch.json"))
        && e.kind() != std::io::ErrorKind::NotFound
    {
        wrong.push(format!("cannot remove Grok's hooks: {e}"));
    }
    wrong
}

/// Without the lists that are empty now, but were not in `old`.
fn tidy(mut new: Value, old: &Value) -> Value {
    if let Some(hooks) = new.get_mut("hooks").and_then(Value::as_object_mut) {
        let was_empty = |event: &str| old["hooks"][event].as_array().is_some_and(Vec::is_empty);
        hooks.retain(|event, list| list.as_array().is_none_or(|l| !l.is_empty()) || was_empty(event));
        if hooks.is_empty() {
            new.as_object_mut().map(|all| all.shift_remove("hooks"));
        }
    }
    new
}

/// What clicking "AI Notch" in the app menu does.
#[cfg(unix)]
pub fn open() -> ExitCode {
    // a hook file we can't update (e.g. invalid JSON) must not keep the notch from starting
    if let Err(e) = install(false) {
        eprintln!("ai-notch: could not connect every agent: {e}");
    }
    // The first launch also turns on start at login. After that it is the user's choice, made in
    // the notch's menu. (Starting is a no-op if it is already running.)
    let verb: &[&str] = if crate::config::exists() { &["start"] } else { &["enable", "--now"] };
    let started = std::process::Command::new("systemctl")
        .arg("--user")
        .args(verb)
        .arg(UNIT)
        .status()
        .is_ok_and(|s| s.success());
    if started {
        // one that was running already opens its drawer; it may be hidden, and its menu with it
        let show = ["launch", crate::daemon::APP_ID];
        let _ = std::process::Command::new("gapplication").args(show).stderr(std::process::Stdio::null()).status();
        return ExitCode::SUCCESS;
    }
    // no systemd unit installed (e.g. run from a build tree): run the notch in this process
    crate::daemon::run()
}

pub fn run() -> ExitCode {
    match install(true) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ai-notch install-hooks: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: &str = "exec '/x/ai-notch' hook claude";

    #[test]
    fn up_to_date_file_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("ai-notch-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let v = merge_claude(json!({}), CMD, None, "claude", &CLAUDE_EVENTS).unwrap();
        assert!(backup_and_write(&path, &json!({}), &v).unwrap()); // new file: written, nothing to back up
        assert!(!backup_and_write(&path, &v, &v).unwrap()); // same again: untouched
        let files = std::fs::read_dir(&dir).unwrap().count();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(files, 1, "no backup made for an unchanged file");
    }

    #[test]
    fn a_backup_is_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("ai-notch-backup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, "\"the user's\"").unwrap();
        for new in ["ours", "ours, changed in the same second"] {
            backup_and_write(&path, &json!("before"), &json!(new)).unwrap();
        }
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap()).collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(files.contains(&"\"the user's\"".into()), "{files:?}");
    }

    #[test]
    fn cursor_merge_keeps_user_hooks_and_is_idempotent() {
        let user = json!({ "version": 1, "hooks": { "stop": [{ "command": "say done" }] } });
        let cmd = "exec '/x/ai-notch' hook cursor";
        let once = merge_cursor(user, cmd, &CURSOR_EVENTS).unwrap();
        assert_eq!(merge_cursor(once.clone(), cmd, &CURSOR_EVENTS).unwrap(), once);
        assert_eq!(once["hooks"]["stop"], json!([{ "command": "say done" }, { "command": cmd }]));
        for e in CURSOR_EVENTS {
            assert_eq!(once["hooks"][e].as_array().unwrap().last().unwrap()["command"], cmd);
        }
        assert_eq!(merge_cursor(json!({}), cmd, &CURSOR_EVENTS).unwrap()["version"], 1);
        assert!(merge_cursor(json!({"hooks": []}), cmd, &CURSOR_EVENTS).is_err());
    }

    #[test]
    fn antigravity_shapes_and_fail_closed_guard() {
        let other = json!({ "someone-else": { "Stop": [] } });
        let cfg = merge_antigravity(other, Path::new("/x/ai-notch"), true).unwrap();
        assert_eq!(merge_antigravity(cfg.clone(), Path::new("/x/ai-notch"), true).unwrap(), cfg);
        assert!(cfg.get("someone-else").is_some(), "other named configs untouched");
        let ours = &cfg[ANTIGRAVITY_KEY];
        assert_eq!(ours["Stop"][0]["type"], "command", "model events are bare handlers");
        assert_eq!(ours["PostToolUse"][0]["matcher"], "*", "tool events are matcher groups");
        let pre = ours["PreToolUse"][0]["hooks"][0]["command"].as_str().unwrap();
        assert!(pre.starts_with("[ -x '/x/ai-notch' ] && exec") && pre.ends_with(r#"echo '{"decision":"allow"}'"#), "{pre}");
    }

    #[test]
    fn merge_keeps_user_hooks_and_is_idempotent() {
        let user = json!({
            "model": "opus",
            "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "notify-send done" }] }] }
        });
        let once = merge_claude(user, CMD, None, "claude", &CLAUDE_EVENTS).unwrap();
        let twice = merge_claude(once.clone(), CMD, None, "claude", &CLAUDE_EVENTS).unwrap();
        assert_eq!(once, twice, "re-install must not duplicate");
        assert_eq!(twice["model"], "opus");
        let stop = twice["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);
        assert_eq!(stop[0]["hooks"][0]["command"], "notify-send done");
        assert_eq!(stop[1]["hooks"][0]["command"], CMD);
        for e in CLAUDE_EVENTS {
            assert_eq!(twice["hooks"][e].as_array().unwrap().last().unwrap()["hooks"][0]["timeout"], timeout(e));
        }
        // key order preserved: "model" stays first
        assert!(serde_json::to_string(&twice).unwrap().starts_with("{\"model\""));
        assert_eq!(twice["hooks"]["Interrupt"][0]["hooks"][0]["timeout"], 3);
    }

    #[test]
    fn merge_rejects_non_objects() {
        assert!(merge_claude(json!([]), CMD, None, "claude", &CLAUDE_EVENTS).is_err());
        assert!(merge_claude(json!({"hooks": 3}), CMD, None, "claude", &CLAUDE_EVENTS).is_err());
    }

    #[test]
    fn starts_without_a_shell_and_is_found_again() {
        let args = Some(["hook", "claude"]);
        let once = merge_claude(json!({}), r"C:\A B\ai-notch.exe", args, "claude", &CLAUDE_EVENTS).unwrap();
        assert_eq!(once["hooks"]["Stop"][0]["hooks"][0]["args"], json!(["hook", "claude"]));
        assert_eq!(merge_claude(once.clone(), r"C:\A B\ai-notch.exe", args, "claude", &CLAUDE_EVENTS).unwrap(), once);
        let moved = merge_claude(once, CMD, None, "claude", &CLAUDE_EVENTS).unwrap();
        assert_eq!(moved, merge_claude(json!({}), CMD, None, "claude", &CLAUDE_EVENTS).unwrap(), "none of the old ones is left");
    }

    #[test]
    fn windows_commands() {
        let plain = r"C:\Users\José\AppData\Local\Programs\ai-notch\ai-notch.exe";
        assert_eq!(windows_command(plain, "codex"), format!("{plain} hook codex"), "the same in cmd.exe and PowerShell");
        assert_eq!(windows_command(r"C:\JOHNDO~1\ai-notch.exe", "cursor"), r"C:\JOHNDO~1\ai-notch.exe hook cursor");
        assert_eq!(windows_command(r"C:\O'Neil & Co\ai-notch.exe", "codex"), r"& 'C:\O''Neil & Co\ai-notch.exe' hook codex");
        assert_eq!(
            windows_command(r"C:\A B\ai-notch.exe", "antigravity --event Stop"),
            "\"C:\\A B\\ai-notch.exe\" hook antigravity --event Stop"
        );
    }

    #[test]
    fn events_no_longer_needed_leave_no_empty_lists() {
        let home = std::env::temp_dir().join(format!("ai-notch-fewer-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        let (file, bin) = (home.join(".codex/hooks.json"), Path::new("/x/ai-notch"));
        let old = merge_claude(json!({}), &command(bin, "codex", false), None, "codex", &CODEX_EVENTS_WSL).unwrap();
        std::fs::write(&file, old.to_string()).unwrap();
        connect(&home, bin, false, false).unwrap();
        let now = read_json(&file).unwrap();
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(now["hooks"].as_object().unwrap().keys().collect::<Vec<_>>(), ["PermissionRequest"]);
    }

    #[test]
    fn what_was_connected_can_be_undone() {
        let home = std::env::temp_dir().join(format!("ai-notch-undo-{}", std::process::id()));
        for dir in [".claude", ".codex", ".grok", ".cursor", ".gemini/config"] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
        let theirs = json!({"model": "opus", "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "say done"}]}], "Setup": []}});
        std::fs::write(home.join(".claude/settings.json"), theirs.to_string()).unwrap();
        let other = json!({"someone": {"Stop": []}});
        std::fs::write(home.join(".gemini/config/hooks.json"), other.to_string()).unwrap();
        connect(&home, Path::new("/mnt/c/A B/ai-notch.exe"), false, true).unwrap();
        let read = |file: &str| read_json(&home.join(file)).unwrap();
        assert_eq!(agents(&home).len(), 5);
        assert_eq!(read(".codex/hooks.json")["hooks"]["Stop"][0]["hooks"][0]["command"], "exec '/mnt/c/A B/ai-notch.exe' hook codex --wsl");
        assert!(home.join(".grok/hooks/ai-notch.json").exists() && read(".claude/settings.json") != theirs);
        assert_eq!(disconnect(&home), [""; 0]);
        assert_eq!((read(".claude/settings.json"), read(".codex/hooks.json"), read(".gemini/config/hooks.json")), (theirs, json!({}), other));
        assert_eq!(read(".cursor/hooks.json"), json!({"version": 1}));
        assert!(!home.join(".grok/hooks/ai-notch.json").exists());
        let files = || std::fs::read_dir(home.join(".claude")).unwrap().count();
        let before = files();
        assert_eq!(disconnect(&home), [""; 0]);
        assert_eq!(files(), before, "nothing of ours is left: nothing is written");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn quoting_survives_odd_paths() {
        assert_eq!(sh_quote(Path::new("/a b/it's")), r"'/a b/it'\''s'");
    }
}
