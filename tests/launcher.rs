//! Opening AI Notch from the app menu, with stand-ins that record how they were called, and connecting the agents.
#![cfg(unix)]
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

/// Opening the app again must not undo the user's choice to turn start at login off, and shows the notch that runs already.
#[test]
fn start_at_login_is_switched_on_by_the_first_launch_only() {
    let home = std::env::temp_dir().join(format!("ai-notch-launch-{}", std::process::id()));
    fs::create_dir_all(home.join(".config/ai-notch")).unwrap();
    for tool in ["systemctl", "gapplication"].map(|name| home.join(name)) {
        fs::write(&tool, "#!/bin/sh\necho \"${0##*/} $*\" >> \"$HOME/calls\"\n").unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let launch = || {
        // a bare environment: no display to open a notch on, and the user's real config stays out of it
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_ai-notch"));
        assert!(cmd.env_clear().env("HOME", &home).env("PATH", &home).output().unwrap().status.success());
    };

    launch();
    fs::write(home.join(".config/ai-notch/config.toml"), "").unwrap(); // the running notch creates this
    launch();

    let calls = fs::read_to_string(home.join("calls")).unwrap();
    fs::remove_dir_all(&home).unwrap();
    let calls: Vec<_> = calls.lines().collect();
    let show = "gapplication launch dev.ainotch.Daemon";
    assert_eq!(calls, ["systemctl --user enable --now app-ainotch.service", show, "systemctl --user start app-ainotch.service", show]);
}

#[test]
fn connects_the_agents_that_are_there() {
    let home = std::env::temp_dir().join(format!("ai-notch-connect-{}", std::process::id()));
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::create_dir_all(home.join(".grok")).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ai-notch"));
    assert!(cmd.arg("install-hooks").env_clear().env("HOME", &home).output().unwrap().status.success());

    let hooks = |file: &str| -> Vec<(String, String)> {
        let text = fs::read_to_string(home.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let all: serde_json::Value = serde_json::from_str(&text).unwrap();
        let command = |groups: &serde_json::Value| groups[0]["hooks"][0]["command"].as_str().unwrap().rsplit("ai-notch' ").next().unwrap().to_owned();
        all["hooks"].as_object().unwrap().iter().map(|(event, groups)| (event.clone(), command(groups))).collect()
    };
    let codex = hooks(".codex/hooks.json");
    let grok = hooks(".grok/hooks/ai-notch.json");
    let cursor = home.join(".cursor").exists();
    fs::remove_dir_all(&home).unwrap();

    // the user has to trust each of Codex's hooks, and its logs tell the rest
    assert_eq!(codex, [("PermissionRequest".into(), "hook codex".into())]);
    // Grok's command line counts as Grok Build, and a turn that you stop has an event of its own
    assert!(grok.contains(&("StopCancelled".into(), "hook cursor".into())), "{grok:?}");
    assert!(!cursor, "not installed: nothing to connect");
}
