// SPDX-License-Identifier: GPL-3.0-only
//! Where long files were stopped, so they continue from there. Only files on this
//! computer are remembered; addresses and stations never are.

use std::collections::BTreeMap;
use std::path::Path;

/// Shorter files always start from the beginning.
const MIN_LENGTH: f64 = 600.0;
/// This close to the start nothing changes; this close to the end a file counts as finished.
const EDGE: f64 = 30.0;

#[derive(Default)]
pub struct Positions(BTreeMap<String, u32>);

impl Positions {
    /// The stored positions. A missing or damaged file means there are none.
    pub fn load(path: &Path) -> Self {
        Self(std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default())
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string(&self.0)?;
        std::fs::write(path, text)
    }

    /// Takes note of where `target` is. True when something changed.
    pub fn note(&mut self, target: &str, pos: f64, length: f64) -> bool {
        if !Path::new(target).is_absolute() || !pos.is_finite() || !length.is_finite() || length < MIN_LENGTH {
            return false;
        }
        if pos > length - EDGE {
            return self.0.remove(target).is_some();
        }
        // a file only just opened has not been moved to its old place yet
        if pos < EDGE {
            return false;
        }
        self.0.insert(target.to_string(), pos as u32) != Some(pos as u32)
    }

    /// Where to continue `target`, if it was stopped part way.
    pub fn get(&self, target: &str) -> Option<f64> {
        self.0.get(target).map(|s| f64::from(*s))
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_files_are_remembered() {
        let mut p = Positions::default();
        assert!(p.note("/v/film.mkv", 120.4, 5000.0));
        assert_eq!(p.get("/v/film.mkv"), Some(120.0));
        assert!(!p.note("/v/film.mkv", 120.9, 5000.0));
        // the first seconds of a new play do not lose the stored place
        assert!(!p.note("/v/film.mkv", 2.0, 5000.0));
        assert_eq!(p.get("/v/film.mkv"), Some(120.0));
        // finishing forgets it
        assert!(p.note("/v/film.mkv", 4990.0, 5000.0));
        assert_eq!(p.get("/v/film.mkv"), None);
    }

    #[test]
    fn short_files_and_addresses_are_not() {
        let mut p = Positions::default();
        assert!(!p.note("/m/song.mp3", 100.0, 240.0));
        assert!(!p.note("https://example.org/film.mkv", 120.0, 5000.0));
        assert!(!p.note("/v/film.mkv", f64::NAN, 5000.0));
        assert!(!p.note("/v/film.mkv", 120.0, 0.0));
    }

    #[test]
    fn they_survive_a_save() {
        let dir = std::env::temp_dir().join(format!("lapin-mp-positions-{}", std::process::id()));
        let path = dir.join("positions.json");
        let mut p = Positions::default();
        p.note("/v/film.mkv", 90.0, 700.0);
        p.save(&path).unwrap();
        assert_eq!(Positions::load(&path).get("/v/film.mkv"), Some(90.0));
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Positions::load(&path).get("/v/film.mkv"), None);
        p.clear();
        assert_eq!(p.get("/v/film.mkv"), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
