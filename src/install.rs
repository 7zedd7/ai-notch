//! `ai-notch install-hooks`: merges notch hooks into ~/.claude/settings.json, ~/.cursor/hooks.json
//! and Antigravity's ~/.gemini/config/hooks.json (each backed up first), and writes the Codex
//! wrapper script. Re-running replaces our entries instead of duplicating them.
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Map, Value, json};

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
const CODEX_EVENTS: [&str; 7] =
    ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PermissionRequest", "Stop", "Interrupt"];

/// Hook timeout in seconds. Codex caps `Interrupt` at 3s, so keep it short there and in Claude.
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
/// Our named config inside Antigravity's hooks.json.
const ANTIGRAVITY_KEY: &str = "ai-notch";

/// Identifies our entries on re-install, whatever path/quoting the binary had.
fn is_ours(cmd: &str, agent: &str) -> bool {
    cmd.contains("ai-notch") && cmd.contains(&format!(" hook {agent}"))
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| "HOME is not set".into())
}

/// Prefer the installed copy so hooks keep working after `cargo clean`.
fn binary(home: &Path) -> Result<PathBuf, String> {
    let installed = home.join(".local/bin/ai-notch");
    if installed.is_file() {
        return Ok(installed);
    }
    std::env::current_exe().map_err(|e| format!("cannot locate own binary: {e}"))
}

fn sh_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', r"'\''"))
}

/// Removes previous ai-notch entries from every event and adds fresh ones. Pure, for testing.
fn merge_claude(mut settings: Value, command: &str) -> Result<Value, String> {
    let root = settings.as_object_mut().ok_or("settings.json is not a JSON object")?;
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("\"hooks\" in settings.json is not an object")?;
    for groups in hooks.values_mut() {
        let Some(groups) = groups.as_array_mut() else { continue };
        for g in groups.iter_mut() {
            if let Some(list) = g.get_mut("hooks").and_then(Value::as_array_mut) {
                list.retain(|h| !h.get("command").and_then(Value::as_str).is_some_and(|c| is_ours(c, "claude")));
            }
        }
        groups.retain(|g| g.get("hooks").and_then(Value::as_array).is_none_or(|l| !l.is_empty()));
    }
    for event in CLAUDE_EVENTS {
        let groups = hooks.entry(event).or_insert_with(|| json!([]));
        let groups = groups.as_array_mut().ok_or(format!("hooks.{event} is not an array"))?;
        // No matcher = all tools / all sources. Sync (not async) keeps Pre/PostToolUse in order;
        // the binary gives up on the socket after 50ms and always exits 0.
        groups.push(json!({ "hooks": [{ "type": "command", "command": command, "timeout": timeout(event) }] }));
    }
    Ok(settings)
}

/// Cursor's flat format: {"version": 1, "hooks": {event: [{"command": ...}]}}.
fn merge_cursor(mut cfg: Value, command: &str) -> Result<Value, String> {
    let root = cfg.as_object_mut().ok_or("hooks.json is not a JSON object")?;
    root.entry("version").or_insert(json!(1));
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("\"hooks\" in hooks.json is not an object")?;
    for list in hooks.values_mut().filter_map(Value::as_array_mut) {
        list.retain(|h| !h.get("command").and_then(Value::as_str).is_some_and(|c| is_ours(c, "cursor")));
    }
    for event in CURSOR_EVENTS {
        let list = hooks.entry(event).or_insert_with(|| json!([]));
        let list = list.as_array_mut().ok_or(format!("hooks.{event} is not an array"))?;
        // Prints nothing, so Cursor's own decision stands on before* steps.
        list.push(json!({ "command": command }));
    }
    Ok(cfg)
}

/// Antigravity's named-config format; replaces only our own named entry. Tool events take
/// [{matcher, hooks: [handler]}], model events take [handler] (CodeIsland #297).
fn merge_antigravity(mut cfg: Value, bin: &Path) -> Result<Value, String> {
    let root = cfg.as_object_mut().ok_or("hooks.json is not a JSON object")?;
    let q = sh_quote(bin);
    // `exec` keeps Antigravity as our parent (pid tracking). PreToolUse fails CLOSED, so if the
    // binary is missing the shell still prints the allow-decision instead of blocking every tool.
    let cmd = |e: &str| format!("exec {q} hook antigravity --event {e}");
    let pre = format!(
        "[ -x {q} ] && exec {q} hook antigravity --event PreToolUse; echo '{}'",
        crate::hook::ANTIGRAVITY_ALLOW
    );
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

fn codex_hooks_json(script: &Path) -> Value {
    let cmd = format!("exec {}", sh_quote(script));
    let hooks: Map<String, Value> = CODEX_EVENTS
        .iter()
        .map(|e| (e.to_string(), json!([{ "hooks": [{ "type": "command", "command": cmd, "timeout": timeout(e) }] }])))
        .collect();
    json!({ "hooks": hooks })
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

/// Backs the file up (if any), then replaces it atomically.
fn backup_and_write(path: &Path, value: &Value) -> Result<(), String> {
    if path.exists() {
        let name = path.file_name().unwrap().to_string_lossy();
        let backup = path.with_file_name(format!("{name}.ai-notch-bak.{}", crate::emit::now_secs()));
        std::fs::copy(path, &backup).map_err(|e| format!("backup of {} failed, nothing changed: {e}", path.display()))?;
        println!("Backed up   {}", backup.display());
    } else {
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(value).expect("Value serializes") + "\n";
    write_atomic(path, &text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn install() -> Result<(), String> {
    let home = home()?;
    let bin = binary(&home)?;

    // Claude Code (Cursor runs these too and is told apart by `cursor_version`)
    let path = home.join(".claude/settings.json");
    let merged = merge_claude(read_json(&path)?, &format!("exec {} hook claude", sh_quote(&bin)))?;
    backup_and_write(&path, &merged)?;
    println!("Updated     {} ({} hooks -> {})", path.display(), CLAUDE_EVENTS.len(), bin.display());

    // Cursor native hooks, only if Cursor is installed
    if home.join(".cursor").is_dir() {
        let path = home.join(".cursor/hooks.json");
        let merged = merge_cursor(read_json(&path)?, &format!("exec {} hook cursor", sh_quote(&bin)))?;
        backup_and_write(&path, &merged)?;
        println!("Updated     {} ({} hooks)", path.display(), CURSOR_EVENTS.len());
    } else {
        println!("Skipped     Cursor (no ~/.cursor)");
    }

    // Antigravity, only if present (~/.gemini alone may be plain Gemini CLI)
    let gemini = home.join(".gemini");
    if ["config", "antigravity", "antigravity-ide", "antigravity-cli", "antigravity-acp"].iter().any(|d| gemini.join(d).is_dir()) {
        let path = gemini.join("config/hooks.json");
        let merged = merge_antigravity(read_json(&path)?, &bin)?;
        backup_and_write(&path, &merged)?;
        println!("Updated     {} (4 hooks; for long builds also: ai-notch run --agent antigravity -- <cmd>)", path.display());
    } else {
        println!("Skipped     Antigravity (no ~/.gemini/config or ~/.gemini/antigravity*); use `ai-notch run --agent antigravity -- <cmd>`");
    }

    // Codex wrapper script
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home.join(".local/share"), PathBuf::from);
    let script = data.join("ai-notch/codex-hook.sh");
    std::fs::create_dir_all(script.parent().unwrap()).map_err(|e| e.to_string())?;
    let body = format!(
        "#!/bin/sh\n# Generated by `ai-notch install-hooks`. Codex hooks pass JSON on stdin, `notify` as $1.\n\
         exec {} hook codex \"$@\" 2>/dev/null\n",
        sh_quote(&bin)
    );
    std::fs::write(&script, body).map_err(|e| format!("cannot write {}: {e}", script.display()))?;
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).map_err(|e| e.to_string())?;
    println!("Wrote       {}", script.display());

    println!(
        "\nCodex: pick ONE of these (not both, or turns are reported twice).\n\n\
         (a) Full lifecycle hooks -> ~/.codex/hooks.json (then approve them with /hooks in Codex):\n\n{}\n\n\
         (b) Turn-complete only -> ~/.codex/config.toml (top level):\n\n    notify = [\"{}\"]\n",
        serde_json::to_string_pretty(&codex_hooks_json(&script)).unwrap(),
        script.display()
    );
    println!("Restart running Claude Code sessions to load the new hooks.");
    Ok(())
}

pub fn run() -> ExitCode {
    match install() {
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
    fn cursor_merge_keeps_user_hooks_and_is_idempotent() {
        let user = json!({ "version": 1, "hooks": { "stop": [{ "command": "say done" }] } });
        let cmd = "exec '/x/ai-notch' hook cursor";
        let once = merge_cursor(user, cmd).unwrap();
        assert_eq!(merge_cursor(once.clone(), cmd).unwrap(), once);
        assert_eq!(once["hooks"]["stop"], json!([{ "command": "say done" }, { "command": cmd }]));
        for e in CURSOR_EVENTS {
            assert_eq!(once["hooks"][e].as_array().unwrap().last().unwrap()["command"], cmd);
        }
        assert_eq!(merge_cursor(json!({}), cmd).unwrap()["version"], 1);
        assert!(merge_cursor(json!({"hooks": []}), cmd).is_err());
    }

    #[test]
    fn antigravity_shapes_and_fail_closed_guard() {
        let other = json!({ "someone-else": { "Stop": [] } });
        let cfg = merge_antigravity(other, Path::new("/x/ai-notch")).unwrap();
        assert_eq!(merge_antigravity(cfg.clone(), Path::new("/x/ai-notch")).unwrap(), cfg);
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
        let once = merge_claude(user, CMD).unwrap();
        let twice = merge_claude(once.clone(), CMD).unwrap();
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
        assert!(merge_claude(json!([]), CMD).is_err());
        assert!(merge_claude(json!({"hooks": 3}), CMD).is_err());
    }

    #[test]
    fn quoting_survives_odd_paths() {
        assert_eq!(sh_quote(Path::new("/a b/it's")), r"'/a b/it'\''s'");
    }
}
