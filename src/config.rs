use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const DEFAULT_CONFIG: &str = r#"# Cade configuration. Press R in Cade (or use the menu) to reload after editing.

fullscreen = false
ui_scale = 1.25
# Minimize Cade while a game is running, restore it when the emulator exits.
minimize_on_launch = true
# Hide the mouse cursor after this many idle seconds in fullscreen (0 = never).
hide_cursor_secs = 3

# ---- What to list ----
# Hide MAME clones (alternate versions of a parent game).
hide_clones = false
# Hide games MAME marks as not working (driver status "preliminary").
hide_non_working = true
# Needs a catver.ini (set `catver` on the emulator below):
hide_mature = false
# Category prefixes to hide. Also needs catver.ini.
exclude_categories = ["Casino", "Slot Machine", "Mahjong", "Electromechanical",
                      "Medal Game", "Tabletop", "Utilities", "System"]

# ---- Cabinet ----
# Offer Restart and Shut down in the menu (Back / Esc with nothing to cancel).
power_menu = true
# Offer "Exit to desktop" in the menu. Turn off on a locked-down cabinet.
allow_exit = true
# Hold the gamepad `kill_combo` buttons this long to force-quit a running game.
kill_hold_secs = 2.0
kill_combo = ["Start", "Select"]

# ---- Controls ----
# Each action takes a list of keys. Uncomment to override a default.
# Key names: ArrowUp, Enter, Escape, Space, Tab, A-Z, 0-9, F1-F12, ...
# plus "Ctrl", "Alt", "Shift" on their own (arcade encoders like the I-PAC
# send LCtrl/LAlt/Space for buttons 1-3, "1" for Start, "5" for Coin).
[keys]
# up          = ["ArrowUp"]
# down        = ["ArrowDown"]
# page_up     = ["ArrowLeft", "PageUp"]
# page_down   = ["ArrowRight", "PageDown"]
# home        = ["Home"]
# end         = ["End"]
# launch      = ["Enter", "1", "Ctrl"]
# back        = ["Escape", "Backspace", "Alt"]
# menu        = ["M"]
# favorite    = ["F", "Space"]
# next_filter = ["Tab", "2"]
# prev_filter = []
# search      = ["Slash"]
# rescan      = ["R"]
# toggle_clones = ["C"]
# fullscreen  = ["F11"]

# Gamepad button names: South East North West (A B Y X on Xbox pads),
# DPadUp DPadDown DPadLeft DPadRight, LeftTrigger RightTrigger (bumpers),
# LeftTrigger2 RightTrigger2, Select Start Mode LeftThumb RightThumb C Z.
# The left stick always moves up/down.
[gamepad]
# launch      = ["South", "Start"]
# back        = ["East"]
# favorite    = ["North"]
# toggle_clones = ["West"]
# next_filter = ["RightTrigger", "Select"]
# prev_filter = ["LeftTrigger"]
# menu        = ["Mode"]

# ---- Emulators ----
# One [[emulator]] block per emulator. Relative paths are resolved against
# this file's folder. Placeholders usable in `args`:
#   {path}     full path to the ROM file
#   {name}     ROM file name without extension (the MAME short name)
#   {file}     ROM file name with extension
#   {rom_dir}  folder containing the ROM
#
# metadata = "mame" reads titles/years/manufacturers/working status from
# `mame -listxml` (cached after the first run). Use "none" for other emulators.
# catver = path to a catver.ini for genres and the mature flag.

[[emulator]]
name = "MAME"
executable = "C:/mame/mame.exe"
working_dir = "C:/mame"
args = ["{name}", "-rompath", "{rom_dir}"]
rom_dirs = ["C:/mame/roms"]
extensions = ["zip", "7z"]
snap_dirs = ["C:/mame/snap"]
metadata = "mame"
# catver = "C:/mame/catver.ini"
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub fullscreen: bool,
    pub ui_scale: f32,
    pub minimize_on_launch: bool,
    pub hide_cursor_secs: f32,

    pub hide_clones: bool,
    pub hide_non_working: bool,
    pub hide_mature: bool,
    pub exclude_categories: Vec<String>,

    pub power_menu: bool,
    pub allow_exit: bool,
    pub kill_hold_secs: f32,
    pub kill_combo: Vec<String>,

    /// Action name -> key names. Actions left out keep their defaults.
    pub keys: BTreeMap<String, Vec<String>>,
    /// Action name -> gamepad button names. Actions left out keep their defaults.
    pub gamepad: BTreeMap<String, Vec<String>>,

    #[serde(rename = "emulator")]
    pub emulators: Vec<EmulatorConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            fullscreen: false,
            ui_scale: 1.25,
            minimize_on_launch: true,
            hide_cursor_secs: 3.0,
            hide_clones: false,
            hide_non_working: true,
            hide_mature: false,
            exclude_categories: Vec::new(),
            power_menu: true,
            allow_exit: true,
            kill_hold_secs: 2.0,
            kill_combo: vec!["Start".into(), "Select".into()],
            keys: BTreeMap::new(),
            gamepad: BTreeMap::new(),
            emulators: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorConfig {
    pub name: String,
    pub executable: PathBuf,
    #[serde(default = "default_args")]
    pub args: Vec<String>,
    #[serde(default)]
    pub working_dir: Option<PathBuf>,
    #[serde(default)]
    pub rom_dirs: Vec<PathBuf>,
    #[serde(default = "default_extensions")]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub snap_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub metadata: MetadataSource,
    #[serde(default)]
    pub catver: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MetadataSource {
    #[default]
    None,
    Mame,
}

fn default_args() -> Vec<String> {
    vec!["{path}".into()]
}

fn default_extensions() -> Vec<String> {
    vec!["zip".into(), "7z".into()]
}

pub fn default_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("cade")
        .join("config.toml")
}

pub fn data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("cade")
}

/// Loads the config, writing the default template first if the file doesn't exist.
/// Returns the config and whether it was newly created.
pub fn load_or_create(path: &Path) -> Result<(Config, bool)> {
    let created = if path.exists() {
        false
    } else {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        std::fs::write(path, DEFAULT_CONFIG)
            .with_context(|| format!("writing {}", path.display()))?;
        true
    };
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut config = parse(&text).with_context(|| format!("parsing {}", path.display()))?;
    if let Some(base) = path.parent() {
        config.resolve_paths(base);
    }
    Ok((config, created))
}

pub fn parse(text: &str) -> Result<Config> {
    Ok(toml::from_str(text)?)
}

impl Config {
    fn resolve_paths(&mut self, base: &Path) {
        let abs = |p: &Path| {
            if p.is_relative() {
                base.join(p)
            } else {
                p.to_path_buf()
            }
        };
        for emu in &mut self.emulators {
            // A bare executable name ("mame") is left alone so it can be found on PATH.
            if emu.executable.is_relative()
                && (emu.executable.components().count() > 1 || base.join(&emu.executable).exists())
            {
                emu.executable = base.join(&emu.executable);
            }
            emu.working_dir = emu.working_dir.as_deref().map(abs);
            emu.catver = emu.catver.as_deref().map(abs);
            emu.rom_dirs = emu.rom_dirs.iter().map(|p| abs(p)).collect();
            emu.snap_dirs = emu.snap_dirs.iter().map(|p| abs(p)).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_template_parses() {
        let c = parse(DEFAULT_CONFIG).unwrap();
        assert_eq!(c.emulators.len(), 1);
        assert_eq!(c.emulators[0].metadata, MetadataSource::Mame);
        assert_eq!(c.emulators[0].args[0], "{name}");
        assert!(c.hide_non_working);
        assert!(c.exclude_categories.iter().any(|x| x == "Casino"));
        assert!(
            c.keys.is_empty(),
            "template overrides should all be commented out"
        );
    }

    #[test]
    fn minimal_emulator_gets_defaults() {
        let c = parse("[[emulator]]\nname = \"X\"\nexecutable = \"x.exe\"\n").unwrap();
        let e = &c.emulators[0];
        assert_eq!(e.args, vec!["{path}"]);
        assert_eq!(e.metadata, MetadataSource::None);
        assert!(c.minimize_on_launch);
        assert_eq!(c.kill_combo, vec!["Start", "Select"]);
    }

    #[test]
    fn key_overrides_parse() {
        let c = parse("[keys]\nlaunch = [\"Ctrl\", \"1\"]\n").unwrap();
        assert_eq!(c.keys["launch"], vec!["Ctrl", "1"]);
    }

    #[test]
    fn relative_paths_resolve_against_config_dir() {
        let mut c =
            parse("[[emulator]]\nname = \"X\"\nexecutable = \"bin/x.exe\"\nrom_dirs = [\"roms\"]\ncatver = \"catver.ini\"\n")
                .unwrap();
        c.resolve_paths(Path::new("/base"));
        assert_eq!(
            c.emulators[0].executable,
            Path::new("/base").join("bin/x.exe")
        );
        assert_eq!(c.emulators[0].rom_dirs[0], Path::new("/base").join("roms"));
        assert_eq!(
            c.emulators[0].catver.as_deref(),
            Some(Path::new("/base").join("catver.ini").as_path())
        );
    }
}
