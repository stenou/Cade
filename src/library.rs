//! Scans ROM folders into a game list, in a background thread.

use crate::config::{Config, EmulatorConfig, MetadataSource};
use crate::mame::{self, MachineInfo};
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

#[derive(Debug, Clone)]
pub struct Game {
    /// Stable identity for favorites and stats: "<emulator name>/<rom name>".
    pub key: String,
    /// ROM file name without extension (the MAME short name).
    pub id: String,
    pub title: String,
    pub sort_title: String,
    pub year: Option<String>,
    pub manufacturer: Option<String>,
    pub clone_of: Option<String>,
    pub path: PathBuf,
    pub emulator: usize,
    pub snap: Option<PathBuf>,
    /// MAME emulation status: "good", "imperfect" or "preliminary".
    pub status: Option<String>,
    /// Genre from catver.ini, e.g. "Shooter / Flying Vertical".
    pub category: Option<String>,
    pub mature: bool,
}

pub enum LoadMsg {
    Status(String),
    Warning(String),
    Games(Vec<Game>),
    Finished,
}

pub fn spawn_loader(config: Config, cache_dir: PathBuf, ctx: egui::Context) -> Receiver<LoadMsg> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let send = |m: LoadMsg| {
            let _ = tx.send(m);
            ctx.request_repaint();
        };

        send(LoadMsg::Status("Scanning ROM folders…".into()));
        let mut games = Vec::new();
        for (idx, emu) in config.emulators.iter().enumerate() {
            let (found, warnings) = scan_emulator(idx, emu);
            games.extend(found);
            for w in warnings {
                send(LoadMsg::Warning(w));
            }
        }
        sort_games(&mut games);
        send(LoadMsg::Games(games.clone()));

        let mut changed = false;
        for (idx, emu) in config.emulators.iter().enumerate() {
            if !games.iter().any(|g| g.emulator == idx) {
                continue;
            }
            if emu.metadata == MetadataSource::Mame {
                send(LoadMsg::Status(format!("Loading {} metadata…", emu.name)));
                let cache = cache_dir.join(format!("mame-{}.json", sanitize(&emu.name)));
                match mame::load(&emu.executable, emu.working_dir.as_deref(), &cache, |s| {
                    send(LoadMsg::Status(s.to_string()))
                }) {
                    Ok(m) => {
                        apply_metadata(&mut games, idx, emu, &m);
                        changed = true;
                    }
                    Err(e) => send(LoadMsg::Warning(format!(
                        "{}: metadata unavailable: {e:#}",
                        emu.name
                    ))),
                }
            }
            if let Some(path) = &emu.catver {
                match std::fs::read_to_string(path) {
                    Ok(text) => {
                        apply_catver(&mut games, idx, &parse_catver(&text));
                        changed = true;
                    }
                    Err(e) => send(LoadMsg::Warning(format!(
                        "{}: cannot read catver {}: {e}",
                        emu.name,
                        path.display()
                    ))),
                }
            }
        }
        let before = games.len();
        apply_filters(&mut games, &config);
        if changed || games.len() != before {
            sort_games(&mut games);
            send(LoadMsg::Games(games));
        }
        send(LoadMsg::Finished);
    });
    rx
}

fn scan_emulator(idx: usize, emu: &EmulatorConfig) -> (Vec<Game>, Vec<String>) {
    let mut games = Vec::new();
    let mut warnings = Vec::new();

    if emu.executable.is_absolute() && !emu.executable.exists() {
        warnings.push(format!(
            "{}: executable not found: {}",
            emu.name,
            emu.executable.display()
        ));
    }

    let exts: Vec<String> = emu
        .extensions
        .iter()
        .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
        .collect();
    let mut seen = HashSet::new();

    for dir in &emu.rom_dirs {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) => {
                warnings.push(format!(
                    "{}: cannot read ROM folder {}: {e}",
                    emu.name,
                    dir.display()
                ));
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !exts.is_empty() && !exts.contains(&ext.to_ascii_lowercase()) {
                continue;
            }
            let Some(id) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
            else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            let title = id.replace('_', " ");
            games.push(Game {
                key: format!("{}/{}", emu.name, id),
                sort_title: sort_key(&title),
                title,
                snap: find_snap(&emu.snap_dirs, &id),
                id,
                year: None,
                manufacturer: None,
                clone_of: None,
                path,
                emulator: idx,
                status: None,
                category: None,
                mature: false,
            });
        }
    }
    (games, warnings)
}

fn apply_metadata(
    games: &mut Vec<Game>,
    idx: usize,
    emu: &EmulatorConfig,
    machines: &HashMap<String, MachineInfo>,
) {
    games.retain(|g| g.emulator != idx || !machines.get(&g.id).is_some_and(|m| m.not_game));
    for g in games.iter_mut().filter(|g| g.emulator == idx) {
        let Some(info) = machines.get(&g.id) else {
            continue;
        };
        g.title = info.description.clone();
        g.sort_title = sort_key(&g.title);
        g.year = info.year.clone();
        g.manufacturer = info.manufacturer.clone();
        g.clone_of = info.clone_of.clone();
        g.status = info.status.clone();
        if g.snap.is_none() {
            if let Some(parent) = &g.clone_of {
                g.snap = find_snap(&emu.snap_dirs, parent);
            }
        }
    }
}

/// Parses the `[Category]` section of a catver.ini: `romname=Genre / Subgenre[ * Mature *]`.
pub fn parse_catver(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut in_category = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_category = line.eq_ignore_ascii_case("[Category]");
        } else if in_category && !line.starts_with(';') {
            if let Some((name, cat)) = line.split_once('=') {
                out.insert(name.trim().to_string(), cat.trim().to_string());
            }
        }
    }
    out
}

fn apply_catver(games: &mut [Game], idx: usize, categories: &HashMap<String, String>) {
    const MATURE: &str = "* Mature *";
    for g in games.iter_mut().filter(|g| g.emulator == idx) {
        if let Some(cat) = categories.get(&g.id) {
            g.mature = cat.contains(MATURE);
            g.category = Some(cat.replace(MATURE, "").trim().to_string());
        }
    }
}

/// Drops games the config says not to list.
pub fn apply_filters(games: &mut Vec<Game>, config: &Config) {
    let excluded: Vec<String> = config
        .exclude_categories
        .iter()
        .map(|c| c.to_lowercase())
        .collect();
    games.retain(|g| {
        (!config.hide_non_working || g.status.as_deref() != Some("preliminary"))
            && (!config.hide_mature || !g.mature)
            && !g.category.as_ref().is_some_and(|c| {
                let c = c.to_lowercase();
                excluded.iter().any(|x| c.starts_with(x.as_str()))
            })
    });
}

/// Looks for `<id>.png`, `<id>.jpg`, or MAME's `<id>/0000.png` layout.
fn find_snap(dirs: &[PathBuf], id: &str) -> Option<PathBuf> {
    dirs.iter().find_map(|dir| {
        [
            dir.join(format!("{id}.png")),
            dir.join(format!("{id}.jpg")),
            dir.join(id).join("0000.png"),
        ]
        .into_iter()
        .find(|p| p.is_file())
    })
}

fn sort_games(games: &mut [Game]) {
    games.sort_by(|a, b| {
        a.sort_title
            .cmp(&b.sort_title)
            .then_with(|| a.key.cmp(&b.key))
    });
}

fn sort_key(title: &str) -> String {
    title.to_lowercase()
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MetadataSource;

    #[test]
    fn scans_and_applies_metadata() {
        let tmp = std::env::temp_dir().join(format!("cade-test-{}", std::process::id()));
        let roms = tmp.join("roms");
        let snaps = tmp.join("snap");
        std::fs::create_dir_all(&roms).unwrap();
        std::fs::create_dir_all(snaps.join("puckman")).unwrap();
        for f in ["pacman.zip", "neogeo.zip", "readme.txt", "galaga.ZIP"] {
            std::fs::write(roms.join(f), b"").unwrap();
        }
        std::fs::write(snaps.join("puckman").join("0000.png"), b"").unwrap();

        let emu = EmulatorConfig {
            name: "MAME".into(),
            executable: "mame".into(),
            args: vec![],
            working_dir: None,
            rom_dirs: vec![roms],
            extensions: vec!["zip".into()],
            snap_dirs: vec![snaps],
            metadata: MetadataSource::Mame,
            catver: None,
        };
        let (mut games, warnings) = scan_emulator(0, &emu);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(games.len(), 3);

        let mut m = HashMap::new();
        m.insert(
            "pacman".to_string(),
            MachineInfo {
                description: "Pac-Man".into(),
                clone_of: Some("puckman".into()),
                ..Default::default()
            },
        );
        m.insert(
            "neogeo".to_string(),
            MachineInfo {
                not_game: true,
                ..Default::default()
            },
        );
        apply_metadata(&mut games, 0, &emu, &m);
        sort_games(&mut games);

        let titles: Vec<_> = games.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(titles, ["galaga", "Pac-Man"]);
        assert!(games[1].snap.as_ref().unwrap().ends_with("0000.png"));
        assert_eq!(games[1].key, "MAME/pacman");

        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn catver_and_filters() {
        let ini = "[FOLDER_SETTINGS]\nRootFolderIcon=x\n\n[Category]\npacman=Maze / Collect\nwitchcrd=Casino / Cards\nnaughty=Puzzle * Mature *\nbroken=Shooter\n\n[VerAdded]\npacman=.36\n";
        let cats = parse_catver(ini);
        assert_eq!(cats.len(), 4);
        assert!(!cats.contains_key("RootFolderIcon"));

        let game = |id: &str| Game {
            key: format!("MAME/{id}"),
            id: id.into(),
            title: id.into(),
            sort_title: id.into(),
            year: None,
            manufacturer: None,
            clone_of: None,
            path: PathBuf::new(),
            emulator: 0,
            snap: None,
            status: None,
            category: None,
            mature: false,
        };
        let mut games: Vec<Game> = ["pacman", "witchcrd", "naughty", "broken", "nocat"]
            .map(game)
            .into();
        games[3].status = Some("preliminary".into());
        apply_catver(&mut games, 0, &cats);
        assert_eq!(games[2].category.as_deref(), Some("Puzzle"));
        assert!(games[2].mature);

        let config = Config {
            hide_mature: true,
            exclude_categories: vec!["casino".into()],
            ..Config::default()
        };
        apply_filters(&mut games, &config);
        let ids: Vec<_> = games.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["pacman", "nocat"]);
    }
}
