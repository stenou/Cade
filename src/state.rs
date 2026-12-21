//! Persistent per-user state: favorites and play statistics.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub favorites: BTreeSet<String>,
    pub stats: HashMap<String, PlayStats>,
    pub last_selected: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayStats {
    pub play_count: u32,
    pub seconds_played: u64,
    /// Unix timestamp of the last launch.
    pub last_played: u64,
}

impl State {
    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Returns whether the game is now a favorite.
    pub fn toggle_favorite(&mut self, key: &str) -> bool {
        if self.favorites.remove(key) {
            false
        } else {
            self.favorites.insert(key.to_string());
            true
        }
    }

    pub fn record_play(&mut self, key: &str, seconds: u64) {
        let s = self.stats.entry(key.to_string()).or_default();
        s.play_count += 1;
        s.seconds_played += seconds;
        s.last_played = now_unix();
    }
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_and_plays_round_trip() {
        let mut s = State::default();
        assert!(s.toggle_favorite("MAME/pacman"));
        s.record_play("MAME/pacman", 90);
        s.record_play("MAME/pacman", 30);

        let path = std::env::temp_dir().join(format!("cade-state-{}.json", std::process::id()));
        s.save(&path).unwrap();
        let mut back = State::load(&path);
        let _ = std::fs::remove_file(&path);

        assert!(back.favorites.contains("MAME/pacman"));
        assert_eq!(back.stats["MAME/pacman"].play_count, 2);
        assert_eq!(back.stats["MAME/pacman"].seconds_played, 120);
        assert!(!back.toggle_favorite("MAME/pacman"));
    }
}
