//! First-run setup: find the emulator and ROM folder, write them into the
//! config, and optionally install the MAME exit-combo controller file.

use crate::config::{Config, DEFAULT_CONFIG};
use anyhow::{Context, Result};
use eframe::egui::{self, Color32, RichText, Vec2};
use std::path::{Path, PathBuf};

const EXIT_COMBO_CFG: &str = include_str!("../extras/mame/ctrlr/cade.cfg");
const ACCENT: Color32 = Color32::from_rgb(255, 196, 0);
const DIM: Color32 = Color32::from_rgb(140, 140, 160);
const GOOD: Color32 = Color32::from_rgb(120, 210, 120);
const WARN: Color32 = Color32::from_rgb(240, 190, 90);
const BAD: Color32 = Color32::from_rgb(255, 120, 90);
const ROM_EXTENSIONS: [&str; 2] = ["zip", "7z"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Level {
    #[default]
    Bad,
    Warn,
    Good,
}

/// A field's last check, redone only when its text changes.
#[derive(Default)]
struct Status {
    checked: Option<String>,
    level: Level,
    msg: String,
}

pub enum Outcome {
    Nothing,
    Save,
    Cancel,
}

#[derive(Clone, Copy)]
enum Pick {
    Program,
    Folder,
}

pub struct SetupForm {
    exe: String,
    roms: String,
    snaps: String,
    install_exit_combo: bool,
    exe_status: Status,
    roms_status: Status,
    snaps_status: Status,
    error: Option<String>,
}

impl SetupForm {
    /// Prefills from the current config if its emulator exists, else from common install locations.
    pub fn new(config: &Config) -> Self {
        let configured = config
            .emulators
            .first()
            .filter(|e| resolve_exe(&e.executable.to_string_lossy()).is_some());
        let (exe, roms, snaps) = match configured {
            Some(e) => (
                Some(e.executable.clone()),
                e.rom_dirs.first().cloned(),
                e.snap_dirs.first().cloned(),
            ),
            None => {
                let exe = find_mame();
                let roms = exe.as_deref().and_then(guess_rom_dir);
                let snaps = exe.as_deref().and_then(guess_snap_dir);
                (exe, roms, snaps)
            }
        };
        let show = |p: Option<PathBuf>| p.map(|p| show_path(&p)).unwrap_or_default();
        Self {
            exe: show(exe),
            roms: show(roms),
            snaps: show(snaps),
            install_exit_combo: true,
            exe_status: Status::default(),
            roms_status: Status::default(),
            snaps_status: Status::default(),
            error: None,
        }
    }

    pub fn set_error(&mut self, e: String) {
        self.error = Some(e);
    }

    fn is_mame(&self) -> bool {
        resolve_exe(&self.exe).is_some_and(|p| is_mame(&p))
    }

    fn refresh(&mut self) {
        if self.exe_status.checked.as_deref() != Some(self.exe.as_str()) {
            let (level, msg) = check_exe(&self.exe);
            self.exe_status = Status {
                checked: Some(self.exe.clone()),
                level,
                msg,
            };
            // Picking a new emulator fills in its ROM and snapshot folders if they're unset.
            if let Some(exe) = resolve_exe(&self.exe) {
                if !Path::new(self.roms.trim()).is_dir() {
                    if let Some(d) = guess_rom_dir(&exe) {
                        self.roms = show_path(&d);
                    }
                }
                if self.snaps.trim().is_empty() {
                    if let Some(d) = guess_snap_dir(&exe) {
                        self.snaps = show_path(&d);
                    }
                }
            }
        }
        if self.roms_status.checked.as_deref() != Some(self.roms.as_str()) {
            let (level, msg) = check_roms(&self.roms);
            self.roms_status = Status {
                checked: Some(self.roms.clone()),
                level,
                msg,
            };
        }
        if self.snaps_status.checked.as_deref() != Some(self.snaps.as_str()) {
            let (level, msg) = check_snaps(&self.snaps);
            self.snaps_status = Status {
                checked: Some(self.snaps.clone()),
                level,
                msg,
            };
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, config_path: &Path) -> Outcome {
        self.refresh();
        let mut outcome = Outcome::Nothing;
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                let width = ui.available_width().min(680.0);
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.add_space(28.0);
                        ui.label(RichText::new("Set up Cade").size(30.0).strong().color(ACCENT));
                        ui.label(
                            RichText::new("Tell Cade where your emulator and games are.").size(16.0),
                        );
                        ui.add_space(20.0);

                        path_row(
                            ui,
                            width,
                            "Emulator program",
                            &mut self.exe,
                            &self.exe_status,
                            Pick::Program,
                        );
                        path_row(
                            ui,
                            width,
                            "ROM folder",
                            &mut self.roms,
                            &self.roms_status,
                            Pick::Folder,
                        );
                        path_row(
                            ui,
                            width,
                            "Snapshot folder (optional)",
                            &mut self.snaps,
                            &self.snaps_status,
                            Pick::Folder,
                        );

                        if self.is_mame() {
                            ui.checkbox(
                                &mut self.install_exit_combo,
                                RichText::new(
                                    "Let players quit a game with Start + Coin (Start + Select on a gamepad)",
                                )
                                .size(15.0),
                            );
                            ui.label(
                                RichText::new(
                                    "Adds a controller file to MAME's ctrlr folder and turns it on in mame.ini.",
                                )
                                .size(13.0)
                                .color(DIM),
                            );
                            ui.add_space(8.0);
                        }

                        if let Some(e) = &self.error {
                            ui.label(RichText::new(e).color(BAD));
                        }
                        ui.add_space(12.0);

                        let can_save = self.exe_status.level != Level::Bad
                            && self.roms_status.level != Level::Bad;
                        ui.horizontal(|ui| {
                            let save = egui::Button::new(
                                RichText::new("Save and scan").size(18.0).color(if can_save {
                                    Color32::BLACK
                                } else {
                                    DIM
                                }),
                            )
                            .fill(if can_save { ACCENT } else { Color32::from_gray(50) })
                            .min_size(Vec2::new(170.0, 38.0));
                            if ui.add_enabled(can_save, save).clicked() {
                                outcome = Outcome::Save;
                            }
                            let later = egui::Button::new(RichText::new("Not now").size(16.0))
                                .min_size(Vec2::new(110.0, 38.0));
                            if ui.add(later).clicked() {
                                outcome = Outcome::Cancel;
                            }
                        });

                        ui.add_space(20.0);
                        ui.label(
                            RichText::new(format!(
                                "Settings are kept in {}. Controls, filters and more emulators can be set there.",
                                config_path.display()
                            ))
                            .size(13.0)
                            .color(DIM),
                        );
                    });
                });
            });
        });
        outcome
    }

    /// Writes the choices into the config file. Returns notes to show the user.
    pub fn apply(&self, config_path: &Path) -> Result<Vec<String>> {
        let exe = resolve_exe(&self.exe).context("Emulator program not found")?;
        let roms = PathBuf::from(self.roms.trim());
        let snaps = Some(PathBuf::from(self.snaps.trim())).filter(|p| p.is_dir());
        let mame = is_mame(&exe);

        let current =
            std::fs::read_to_string(config_path).unwrap_or_else(|_| DEFAULT_CONFIG.into());
        let updated = write_emulator(&current, &exe, &roms, snaps.as_deref(), mame)
            .with_context(|| format!("updating {}", config_path.display()))?;
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(config_path, updated)
            .with_context(|| format!("writing {}", config_path.display()))?;

        let mut notes = vec!["Setup saved".to_string()];
        if mame && self.install_exit_combo {
            match install_exit_combo(&exe) {
                Ok(()) => notes.push("Start + Coin exit installed in MAME".into()),
                Err(e) => notes.push(format!("Couldn't set up MAME's exit combo: {e:#}")),
            }
        }
        Ok(notes)
    }
}

fn path_row(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    value: &mut String,
    status: &Status,
    pick: Pick,
) {
    ui.label(RichText::new(label).strong().size(15.0));
    ui.horizontal(|ui| {
        let browse_w = 100.0;
        let gap = ui.spacing().item_spacing.x;
        ui.add(
            egui::TextEdit::singleline(value)
                .desired_width(width - browse_w - gap - 8.0)
                .font(egui::TextStyle::Monospace),
        );
        if ui
            .add_sized([browse_w, 24.0], egui::Button::new("Browse…"))
            .clicked()
        {
            let mut dialog = rfd::FileDialog::new();
            if let Some(start) = start_dir(value) {
                dialog = dialog.set_directory(start);
            }
            let picked = match pick {
                Pick::Program => {
                    if cfg!(windows) {
                        dialog = dialog.add_filter("Programs", &["exe"]);
                    }
                    dialog.pick_file()
                }
                Pick::Folder => dialog.pick_folder(),
            };
            if let Some(p) = picked {
                *value = show_path(&p);
            }
        }
    });
    let color = match status.level {
        Level::Good => GOOD,
        Level::Warn => WARN,
        Level::Bad => BAD,
    };
    ui.label(RichText::new(&status.msg).size(13.0).color(color));
    ui.add_space(12.0);
}

/// A path as the user expects to see it: backslashes on Windows.
fn show_path(p: &Path) -> String {
    let s = p.display().to_string();
    if cfg!(windows) {
        s.replace('/', "\\")
    } else {
        s
    }
}

fn start_dir(value: &str) -> Option<PathBuf> {
    let p = PathBuf::from(value.trim());
    if p.is_dir() {
        Some(p)
    } else {
        p.parent().filter(|d| d.is_dir()).map(Path::to_path_buf)
    }
}

// ---- checks ----

fn check_exe(s: &str) -> (Level, String) {
    match resolve_exe(s) {
        None if s.trim().is_empty() => (Level::Bad, "Choose your emulator's program file.".into()),
        None => (Level::Bad, "File not found.".into()),
        Some(p) if is_mame(&p) => (
            Level::Good,
            "MAME found. Titles, years and working status will be read from it.".into(),
        ),
        Some(_) => (
            Level::Good,
            "Found. Cade will start it with the ROM file's path.".into(),
        ),
    }
}

fn check_roms(s: &str) -> (Level, String) {
    let dir = Path::new(s.trim());
    if s.trim().is_empty() {
        return (
            Level::Bad,
            "Choose the folder that holds your games.".into(),
        );
    }
    if !dir.is_dir() {
        return (Level::Bad, "Folder not found.".into());
    }
    match count_roms(dir) {
        0 => (
            Level::Warn,
            "No .zip or .7z files here yet. You can add them later.".into(),
        ),
        1 => (Level::Good, "1 game file found.".into()),
        n => (Level::Good, format!("{n} game files found.")),
    }
}

fn check_snaps(s: &str) -> (Level, String) {
    if s.trim().is_empty() {
        (
            Level::Good,
            "Optional: screenshots shown next to each game.".into(),
        )
    } else if Path::new(s.trim()).is_dir() {
        (Level::Good, "Found.".into())
    } else {
        (
            Level::Warn,
            "Folder not found. Snapshots are optional, so this will be skipped.".into(),
        )
    }
}

fn count_roms(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(|x| ROM_EXTENSIONS.contains(&x.to_ascii_lowercase().as_str()))
                })
                .count()
        })
        .unwrap_or(0)
}

// ---- detection ----

/// A path to an existing program: as typed, or a bare name found on PATH.
fn resolve_exe(s: &str) -> Option<PathBuf> {
    let p = PathBuf::from(s.trim());
    if s.trim().is_empty() {
        None
    } else if p.is_file() {
        Some(p)
    } else if p.components().count() == 1 {
        which(s.trim())
    } else {
        None
    }
}

fn which(name: &str) -> Option<PathBuf> {
    let names: Vec<String> = if cfg!(windows) && Path::new(name).extension().is_none() {
        vec![format!("{name}.exe"), name.to_string()]
    } else {
        vec![name.to_string()]
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| p.is_file())
}

fn is_mame(exe: &Path) -> bool {
    exe.file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.to_ascii_lowercase().starts_with("mame"))
}

fn find_mame() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        candidates.push("C:/mame/mame.exe".into());
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(base) = std::env::var_os(var) {
                candidates.push(PathBuf::from(base).join("MAME").join("mame.exe"));
            }
        }
    } else {
        candidates
            .extend(["/usr/games/mame", "/usr/bin/mame", "/usr/local/bin/mame"].map(PathBuf::from));
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| which("mame"))
}

/// MAME's own folder on Windows, ~/.mame or ~/mame elsewhere.
fn guess_dir(exe: &Path, name: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = exe.parent() {
        candidates.push(dir.join(name));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".mame").join(name));
        candidates.push(home.join("mame").join(name));
    }
    candidates.into_iter().find(|p| p.is_dir())
}

fn guess_rom_dir(exe: &Path) -> Option<PathBuf> {
    guess_dir(exe, "roms")
}

fn guess_snap_dir(exe: &Path) -> Option<PathBuf> {
    guess_dir(exe, "snap")
}

// ---- writing ----

/// Sets the first `[[emulator]]` entry in the config text, keeping everything else
/// (comments included) as it was.
fn write_emulator(
    text: &str,
    exe: &Path,
    roms: &Path,
    snaps: Option<&Path>,
    mame: bool,
) -> Result<String> {
    use toml_edit::{value, Array, ArrayOfTables, DocumentMut, Item, Table};

    // Forward slashes work everywhere and keep the file readable on Windows.
    let s = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let list = |items: &[&str]| items.iter().copied().collect::<Array>();

    let mut doc: DocumentMut = text.parse()?;
    if !doc.contains_array_of_tables("emulator") {
        anyhow::ensure!(
            !doc.contains_key("emulator"),
            "`emulator` must be [[emulator]] tables"
        );
        doc["emulator"] = Item::ArrayOfTables(ArrayOfTables::new());
    }
    let emulators = doc["emulator"]
        .as_array_of_tables_mut()
        .context("bad [[emulator]]")?;
    if emulators.is_empty() {
        emulators.push(Table::new());
    }
    let t = emulators.get_mut(0).context("bad [[emulator]]")?;

    let name = if mame {
        "MAME".to_string()
    } else {
        exe.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Emulator".into())
    };
    t["name"] = value(name);
    t["executable"] = value(s(exe));
    t["args"] = value(if mame {
        list(&["{name}", "-rompath", "{rom_dir}"])
    } else {
        list(&["{path}"])
    });
    match exe.parent().filter(|d| mame && !d.as_os_str().is_empty()) {
        Some(dir) => t["working_dir"] = value(s(dir)),
        None => {
            t.remove("working_dir");
        }
    }
    t["rom_dirs"] = value(list(&[&s(roms)]));
    match snaps {
        Some(p) => t["snap_dirs"] = value(list(&[&s(p)])),
        None => {
            t.remove("snap_dirs");
        }
    }
    t["metadata"] = value(if mame { "mame" } else { "none" });
    Ok(doc.to_string())
}

/// Copies the exit-combo controller file into MAME's folder and enables it in mame.ini.
fn install_exit_combo(mame_exe: &Path) -> Result<()> {
    let dir = mame_exe
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .context("can't tell which folder MAME is in")?;
    let ctrlr = dir.join("ctrlr");
    std::fs::create_dir_all(&ctrlr).with_context(|| format!("creating {}", ctrlr.display()))?;
    std::fs::write(ctrlr.join("cade.cfg"), EXIT_COMBO_CFG)
        .with_context(|| format!("writing {}", ctrlr.join("cade.cfg").display()))?;

    let ini = dir.join("mame.ini");
    if !ini.exists() {
        let mut cmd = std::process::Command::new(mame_exe);
        cmd.current_dir(dir).arg("-createconfig");
        crate::launcher::hide_console(&mut cmd);
        let status = cmd.status().context("running mame -createconfig")?;
        anyhow::ensure!(
            status.success() && ini.exists(),
            "mame -createconfig didn't create mame.ini"
        );
    }
    let text =
        std::fs::read_to_string(&ini).with_context(|| format!("reading {}", ini.display()))?;
    let text = set_ini(&set_ini(&text, "ctrlr", "cade"), "skip_gameinfo", "1");
    std::fs::write(&ini, text).with_context(|| format!("writing {}", ini.display()))?;
    Ok(())
}

/// Sets `key value` in a MAME ini, replacing the existing line or appending one.
fn set_ini(text: &str, key: &str, val: &str) -> String {
    let line = format!("{key:<26}{val}");
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            if l.split_whitespace().next() == Some(key) {
                found = true;
                line.clone()
            } else {
                l.to_string()
            }
        })
        .collect();
    if !found {
        out.push(line);
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    out.join(newline) + newline
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{self, MetadataSource};

    #[test]
    fn writes_mame_into_default_template_keeping_comments() {
        let out = write_emulator(
            DEFAULT_CONFIG,
            Path::new("D:/Games/MAME/mame.exe"),
            Path::new("D:/Games/MAME/roms"),
            None,
            true,
        )
        .unwrap();
        assert!(out.contains("# Cade configuration"));
        let c = config::parse(&out).unwrap();
        assert_eq!(c.emulators.len(), 1);
        let e = &c.emulators[0];
        assert_eq!(e.executable, Path::new("D:/Games/MAME/mame.exe"));
        assert_eq!(e.working_dir.as_deref(), Some(Path::new("D:/Games/MAME")));
        assert_eq!(e.rom_dirs, vec![PathBuf::from("D:/Games/MAME/roms")]);
        assert!(e.snap_dirs.is_empty());
        assert_eq!(e.metadata, MetadataSource::Mame);
    }

    #[test]
    fn writes_other_emulator_into_empty_config() {
        let out = write_emulator(
            "fullscreen = true\n",
            Path::new("/opt/fbneo/fbneo"),
            Path::new("/home/me/roms"),
            Some(Path::new("/home/me/snaps")),
            false,
        )
        .unwrap();
        let c = config::parse(&out).unwrap();
        assert!(c.fullscreen);
        let e = &c.emulators[0];
        assert_eq!(e.name, "fbneo");
        assert_eq!(e.args, vec!["{path}"]);
        assert_eq!(e.working_dir, None);
        assert_eq!(e.metadata, MetadataSource::None);
        assert_eq!(e.snap_dirs, vec![PathBuf::from("/home/me/snaps")]);
    }

    #[test]
    fn only_first_emulator_changes() {
        let text = "[[emulator]]\nname = \"Old\"\nexecutable = \"old\"\n\n[[emulator]]\nname = \"Second\"\nexecutable = \"second\"\n";
        let out = write_emulator(text, Path::new("/x/mame"), Path::new("/r"), None, true).unwrap();
        let c = config::parse(&out).unwrap();
        assert_eq!(c.emulators.len(), 2);
        assert_eq!(c.emulators[0].name, "MAME");
        assert_eq!(c.emulators[1].name, "Second");
    }

    #[test]
    fn sets_ini_values() {
        let ini = "#\n# CORE INPUT OPTIONS\n#\nctrlr                     \njoystick                  1\r\n";
        let out = set_ini(&set_ini(ini, "ctrlr", "cade"), "skip_gameinfo", "1");
        assert!(out.contains("ctrlr                     cade"));
        assert!(out.contains("joystick                  1"));
        assert!(out.trim_end().ends_with("skip_gameinfo             1"));
        assert!(out.contains("\r\n"));
    }

    #[test]
    fn recognises_mame() {
        assert!(is_mame(Path::new("C:/mame/mame.exe")));
        assert!(is_mame(Path::new("/usr/games/mame")));
        assert!(!is_mame(Path::new("/usr/bin/fbneo")));
    }
}
