use std::fmt::Display;
use std::path::PathBuf;
use std::str::FromStr;

use serde::{Deserialize, Deserializer};

pub const DEFAULT_TOML: &str = "\
# ai-notch configuration (read at daemon startup; right-clicking the notch changes most of it too)

# Screen edge the notch sits on: \"top\", \"bottom\", \"left\" or \"right\".
position = \"top\"

# Where along that edge: 0 is its middle, 300 is 300 pixels from its left (or top) end,
# -300 is 300 pixels from its right (or bottom) end. (Dragging the notch changes this.)
offset = 0

# Pixels between that edge and the notch.
margin = 0

# How round the notch's corners at that edge are, from 0 (square) to 24 (like a pill).
# The \"glass\" theme has its own.
corners = 0
glass_corners = 0

# What the notch, its drawer and its menu are made of: \"dark\", \"frosted\" (dark see-through glass)
# or \"glass\" (clear, and bends what is behind it; frosted without our KWin effect).
theme = \"dark\"

# The \"glass\" theme, each from 0 to 100: how much it bends what is behind it, how blurred that is, how
# bright its edge shines, and how much of glass_color it has: \"black\", \"blue\", \"purple\", \"pink\",
# \"orange\", \"green\" or any other, like \"#ff8800\".
glass_bend = 50
glass_blur = 20
glass_shine = 50
glass_tint = 0
glass_color = \"black\"

# Bigger agent icons.
large_icons = false

# Play a soft sound when an agent needs you.
sound = false

# Hide the notch entirely while no agent is open (it reappears with the next one).
hide_when_idle = false

# \"top\": above normal windows, hidden under full-screen apps.
# \"overlay\": above everything, also full-screen films and games.
layer = \"top\"
";

/// The screen edge the notch sits on.
#[derive(Debug, Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    Top,
    Bottom,
    Left,
    Right,
}

impl Position {
    #[cfg_attr(windows, allow(dead_code))] // only the menu on Linux goes through them
    pub const ALL: [Position; 4] = [Position::Top, Position::Bottom, Position::Left, Position::Right];

    /// As written in the config file.
    pub fn key(self) -> &'static str {
        match self {
            Position::Top => "top",
            Position::Bottom => "bottom",
            Position::Left => "left",
            Position::Right => "right",
        }
    }
}

/// What is behind the icons and the text.
#[derive(Debug, Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Frosted,
    Glass,
}

impl Theme {
    #[cfg_attr(windows, allow(dead_code))] // only the menu on Linux goes through them
    pub const ALL: [Theme; 3] = [Theme::Dark, Theme::Frosted, Theme::Glass];

    /// As written in the config file.
    pub fn key(self) -> &'static str {
        match self {
            Theme::Dark => "dark",
            Theme::Frosted => "frosted",
            Theme::Glass => "glass",
        }
    }
}

/// The colour of tinted glass, as 0xRRGGBB. In the config file it is one of these names, or like "#ff8800".
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Tint(pub u32);

impl Tint {
    pub const ALL: [(&str, Tint); 6] = [
        ("black", Tint(0x0c0d12)),
        ("blue", Tint(0x1450c8)),
        ("purple", Tint(0x6a32c8)),
        ("pink", Tint(0xb82a78)),
        ("orange", Tint(0xb4500f)),
        ("green", Tint(0x14784a)),
    ];

    pub fn name(self) -> Option<&'static str> {
        Tint::ALL.iter().find(|(_, tint)| *tint == self).map(|(name, _)| *name)
    }
}

impl Tint {
    /// Hue, how strong and how bright it is, each 0 to 1.
    pub fn to_hsv(self) -> (f32, f32, f32) {
        let [r, g, b] = [16, 8, 0].map(|at| (self.0 >> at & 255) as f32 / 255.0);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let range = most - least;
        let hue = match () {
            _ if range == 0.0 => 0.0,
            _ if most == r => (g - b) / range,
            _ if most == g => (b - r) / range + 2.0,
            _ => (r - g) / range + 4.0,
        };
        (hue.rem_euclid(6.0) / 6.0, if most > 0.0 { range / most } else { 0.0 }, most)
    }

    pub fn from_hsv(hsv: (f32, f32, f32)) -> Tint {
        let (r, g, b) = hsv_to_rgb(hsv);
        Tint([r, g, b].iter().fold(0, |all, part| all << 8 | (part * 255.0).round() as u32))
    }

    /// How bright it looks, 0 to 1.
    fn brightness(self) -> f64 {
        [(16, 0.2126), (8, 0.7152), (0, 0.0722)].iter().map(|(at, part)| (self.0 >> at & 255) as f64 / 255.0 * part).sum()
    }
}

pub fn hsv_to_rgb((h, s, v): (f32, f32, f32)) -> (f32, f32, f32) {
    let part = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    (part(5.0), part(3.0), part(1.0))
}

impl Display for Tint {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.name() {
            Some(name) => f.write_str(name),
            None => write!(f, "#{:06x}", self.0),
        }
    }
}

impl FromStr for Tint {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let digits = text.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()));
        let other = digits.and_then(|d| u32::from_str_radix(d, 16).ok()).map(Tint);
        let named = Tint::ALL.iter().find(|(name, _)| *name == text).map(|(_, tint)| *tint);
        named.or(other).ok_or_else(|| format!("unknown color {text:?}, expected a name or one like \"#ff8800\""))
    }
}

impl<'de> Deserialize<'de> for Tint {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

fn is_overlay<'de, D: Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    #[derive(Deserialize, PartialEq)]
    #[serde(rename_all = "lowercase")]
    enum Layer {
        Top,
        Overlay,
    }
    Ok(Layer::deserialize(value)? == Layer::Overlay)
}

#[derive(Debug, Deserialize, PartialEq, Clone, Copy)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub position: Position,
    pub offset: i32,
    #[serde(alias = "top_margin")] // its name before the notch could sit on other edges
    pub margin: i32,
    pub corners: i32,
    pub glass_corners: i32,
    pub theme: Theme,
    pub glass_bend: i32,
    pub glass_blur: i32,
    pub glass_shine: i32,
    pub glass_tint: i32,
    pub glass_color: Tint,
    pub large_icons: bool,
    pub sound: bool,
    pub hide_when_idle: bool,
    #[serde(rename = "layer", deserialize_with = "is_overlay")]
    pub over_fullscreen: bool,
}

impl Config {
    /// Whether glass with this tint needs dark text. How bright it is without any depends on the desktop: mostly around
    /// 0.2, as the glass dims what is behind text. It mixes in up to three quarters of the tint.
    pub fn is_light(&self) -> bool {
        let part = 0.75 * self.glass_tint.clamp(0, 100) as f64 / 100.0;
        0.2 * (1.0 - part) + self.glass_color.brightness() * part > 0.45
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            position: Position::Top,
            offset: 0,
            margin: 0,
            corners: 0,
            glass_corners: 0,
            theme: Theme::Dark,
            glass_bend: 50,
            glass_blur: 20,
            glass_shine: 50,
            glass_tint: 0,
            glass_color: Tint::ALL[0].1,
            large_icons: false,
            sound: false,
            hide_when_idle: false,
            over_fullscreen: false,
        }
    }
}

/// The menu's switches: name, key in the config file, what that says for off and on, value.
pub type Switch = (&'static str, &'static str, [&'static str; 2], fn(&mut Config) -> &mut bool);
pub const SWITCHES: [Switch; 4] = [
    ("Large Icons", "large_icons", ["false", "true"], |c| &mut c.large_icons),
    ("Sound When an Agent Needs You", "sound", ["false", "true"], |c| &mut c.sound),
    ("Hide While No Agent Is Open", "hide_when_idle", ["false", "true"], |c| &mut c.hide_when_idle),
    ("Show Over Full-Screen Apps", "layer", ["\"top\"", "\"overlay\""], |c| &mut c.over_fullscreen),
];

/// The sliders in the menu: name, key in the config file, highest value, value. The last is for the other themes, all
/// before it are for the glass.
pub type Slider = (&'static str, &'static str, f64, fn(&mut Config) -> &mut i32);
pub const SLIDERS: [Slider; 6] = [
    ("Corners", "glass_corners", 24.0, |c| &mut c.glass_corners),
    ("Bend", "glass_bend", 100.0, |c| &mut c.glass_bend),
    ("Blur", "glass_blur", 100.0, |c| &mut c.glass_blur),
    ("Shine", "glass_shine", 100.0, |c| &mut c.glass_shine),
    ("Tint", "glass_tint", 100.0, |c| &mut c.glass_tint),
    ("Corners", "corners", 24.0, |c| &mut c.corners),
];

/// Where the config file and the user's pets are.
pub fn folder() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("APPDATA")?);
    #[cfg(unix)]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("ai-notch"))
}

fn path() -> Option<PathBuf> {
    Some(folder()?.join("config.toml"))
}

/// Whether the notch has run before (starting it creates the file).
#[cfg(unix)]
pub fn exists() -> bool {
    path().is_some_and(|p| p.exists())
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

/// `text` with only the value of `key` replaced (or added), so the user's comments survive.
fn with_value(text: &str, key: &str, value: &str) -> String {
    let mut found = false;
    let mut out = String::new();
    for line in text.lines() {
        match line.split_once('=') {
            Some((name, rest)) if name.trim().trim_matches(['"', '\'']) == key => {
                found = true;
                let mut quote = None; // in quotes, a # is not a comment: "#ff8800"
                let start = rest.find(|c| {
                    match quote {
                        Some(end) if c == end => quote = None,
                        None if c == '"' || c == '\'' => quote = Some(c),
                        _ => {}
                    }
                    c == '#' && quote.is_none()
                });
                let comment = start.map_or(String::new(), |i| format!("  {}", &rest[i..]));
                out += &format!("{key} = {value}{comment}\n");
            }
            _ => out += &format!("{line}\n"),
        }
    }
    if !found {
        out += &format!("{key} = {value}\n");
    }
    out
}

/// Remembers a choice made on the notch itself for the next start. `value` as TOML has it, so text in quotes.
pub fn save(key: &str, value: impl Display) {
    let Some(path) = path() else { return };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_TOML.to_string(),
        Err(e) => return eprintln!("ai-notch: cannot read {}: {e}", path.display()),
    };
    // written in place, not renamed over: the file may be a symlink into someone's dotfiles
    if let Err(e) = std::fs::write(&path, with_value(&text, key, &value.to_string())) {
        eprintln!("ai-notch: cannot save {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_no_comment() {
        let file = "glass_color = \"#ff0080\"  # like #1\nglass_tint = 5 # x\n";
        assert_eq!(with_value(file, "glass_color", "\"blue\""), "glass_color = \"blue\"  # like #1\nglass_tint = 5 # x\n");
        assert_eq!(with_value("a = '#1'", "a", "\"#2\""), "a = \"#2\"\n");
    }

    #[test]
    fn a_tint_is_a_name_or_any_colour() {
        for (text, tint) in [("blue", 0x1450c8), ("#1450C8", 0x1450c8), ("#ff0080", 0xff0080), ("#000000", 0)] {
            assert_eq!(text.parse(), Ok(Tint(tint)), "{text}");
        }
        for text in ["", "#", "ff0080", "#ff008", "#ff00800", "#+f0080", "#gg0000", "rot", "#\u{e4}\u{e4}\u{e4}"] {
            assert!(text.parse::<Tint>().is_err(), "{text}");
        }
        assert_eq!((Tint(0x1450c8).to_string(), Tint(0xf).to_string()), ("blue".into(), "#00000f".into()));
    }

    #[test]
    fn default_file_matches_default_struct() {
        assert_eq!(toml::from_str::<Config>(DEFAULT_TOML).unwrap(), Config::default());
    }

    #[test]
    fn partial_and_invalid() {
        let c: Config = toml::from_str("layer = \"overlay\"\nmargin = 6").unwrap();
        assert_eq!((c.over_fullscreen, c.margin, c.hide_when_idle), (true, 6, false));
        assert!(toml::from_str::<Config>("layer = \"bottom\"").is_err());
        assert!(toml::from_str::<Config>("marjin = 3").is_err());
    }

    #[test]
    fn file_from_an_older_version_still_loads() {
        let c: Config = toml::from_str("top_margin = 6\nhide_when_idle = true\nlayer = \"top\"").unwrap();
        assert_eq!((c.position, c.margin, c.hide_when_idle, c.over_fullscreen), (Position::Top, 6, true, false));
    }

    #[test]
    fn saving_changes_only_that_value() {
        let file = "# mine\nposition = \"top\"  # by the panel\nmargin = 4\n# position = \"right\"\n";
        assert_eq!(
            with_value(file, "position", "\"left\""),
            "# mine\nposition = \"left\"  # by the panel\nmargin = 4\n# position = \"right\"\n"
        );
        // a file from an older version has no such line yet
        assert_eq!(with_value("top_margin = 2", "sound", "true"), "top_margin = 2\nsound = true\n");
    }

    #[test]
    fn every_choice_in_the_menu_survives_a_save() {
        let saved = |key, value: &str| toml::from_str::<Config>(&with_value(DEFAULT_TOML, key, value)).unwrap();
        for p in Position::ALL {
            assert_eq!(saved("position", &format!("{:?}", p.key())).position, p);
        }
        let off = Config::default();
        assert_eq!(saved("offset", "-300"), Config { offset: -300, ..off });
        for t in Theme::ALL {
            assert_eq!(saved("theme", &format!("{:?}", t.key())), Config { theme: t, ..off });
        }
        for t in Tint::ALL.map(|(_, t)| t).into_iter().chain([Tint(0x12ab0f), Tint(0)]) {
            assert_eq!(saved("glass_color", &format!("\"{t}\"")), Config { glass_color: t, ..off });
        }
        assert_eq!(saved("glass_bend", "80"), Config { glass_bend: 80, ..off });
        assert_eq!(saved("corners", "12"), Config { corners: 12, ..off });
        assert_eq!(saved("glass_corners", "0"), Config { glass_corners: 0, ..off });
        assert_eq!(saved("layer", "\"overlay\""), Config { over_fullscreen: true, ..off });
        assert_eq!(saved("large_icons", "true"), Config { large_icons: true, ..off });
        assert_eq!(saved("sound", "true"), Config { sound: true, ..off });
        assert_eq!(saved("hide_when_idle", "true"), Config { hide_when_idle: true, ..off });
        assert_eq!(saved("hide_when_idle", "false"), off);
    }

    #[test]
    fn colours_to_hue_and_back() {
        for c in [0x000000, 0xffffff, 0xff8800, 0x0c0d12, 0x1450c8, 0x6a32c8, 0xb82a78, 0x14784a, 0x808080, 0xff0001] {
            assert_eq!(Tint::from_hsv(Tint(c).to_hsv()), Tint(c), "{c:06x}");
        }
        assert_eq!([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0].map(|h| Tint::from_hsv((h, 1.0, 1.0)).0), [0xff0000, 0x00ff00, 0x0000ff, 0xff0000]);
    }
}
