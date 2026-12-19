use std::path::PathBuf;

use serde::Deserialize;

pub const DEFAULT_TOML: &str = "\
# ai-notch configuration (read at daemon startup)

# Pixels between the top screen edge and the notch.
top_margin = 0

# Hide the notch entirely when no agent is active (it reappears on the next event).
hide_when_idle = false

# \"top\": above normal windows, hidden under fullscreen apps.
# \"overlay\": above everything, including fullscreen.
layer = \"top\"
";

#[derive(Debug, Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum LayerChoice {
    Top,
    Overlay,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub top_margin: i32,
    pub hide_when_idle: bool,
    pub layer: LayerChoice,
}

impl Default for Config {
    fn default() -> Self {
        Config { top_margin: 0, hide_when_idle: false, layer: LayerChoice::Top }
    }
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("ai-notch/config.toml"))
}

/// Loads the config, creating it with defaults if missing. Never fails: problems fall back to defaults.
pub fn load() -> Config {
    let Some(path) = path() else { return Config::default() };
    match std::fs::read_to_string(&path) {
        Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
            eprintln!("ai-notch: ignoring invalid {}: {e}", path.display());
            Config::default()
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let created = path.parent().map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| std::fs::write(&path, DEFAULT_TOML));
            if let Err(e) = created {
                eprintln!("ai-notch: could not create {}: {e}", path.display());
            }
            Config::default()
        }
        Err(e) => {
            eprintln!("ai-notch: cannot read {}: {e}", path.display());
            Config::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_matches_default_struct() {
        assert_eq!(toml::from_str::<Config>(DEFAULT_TOML).unwrap(), Config::default());
    }

    #[test]
    fn partial_and_invalid() {
        let c: Config = toml::from_str("layer = \"overlay\"\ntop_margin = 6").unwrap();
        assert_eq!((c.layer, c.top_margin, c.hide_when_idle), (LayerChoice::Overlay, 6, false));
        assert!(toml::from_str::<Config>("layer = \"bottom\"").is_err());
        assert!(toml::from_str::<Config>("top_marjin = 3").is_err());
    }
}
