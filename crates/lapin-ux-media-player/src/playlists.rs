// SPDX-License-Identifier: GPL-3.0-only
//! The playlists shown in the sidebar, kept in `playlists.json` in the player's
//! folder. Playlist files (.m3u, .pls) are opened and written elsewhere.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Song {
    pub title: String,
    #[serde(default)]
    pub artist: String,
    /// A file path or an address.
    pub target: String,
    #[serde(default)]
    pub video: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub songs: Vec<Song>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Playlists {
    pub lists: Vec<Playlist>,
}

impl Playlists {
    /// No file yet is an empty set. Any other failure is reported, so that the
    /// caller does not save over playlists it could not read.
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).map(|lists| Playlists { lists }).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(&self.lists).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }

    pub fn get(&self, id: u64) -> Option<&Playlist> {
        self.lists.iter().find(|p| p.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Playlist> {
        self.lists.iter_mut().find(|p| p.id == id)
    }

    pub fn create(&mut self, name: &str) -> u64 {
        let id = self.lists.iter().map(|p| p.id).max().map_or(1, |n| n.saturating_add(1));
        self.lists.push(Playlist { id, name: name.to_string(), songs: Vec::new() });
        id
    }

    pub fn rename(&mut self, id: u64, name: &str) -> bool {
        match self.get_mut(id) {
            Some(p) => {
                p.name = name.to_string();
                true
            }
            None => false,
        }
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.lists.len();
        self.lists.retain(|p| p.id != id);
        self.lists.len() != before
    }

    pub fn add(&mut self, id: u64, songs: &[Song]) -> bool {
        match self.get_mut(id) {
            Some(p) => {
                p.songs.extend_from_slice(songs);
                true
            }
            None => false,
        }
    }

    /// Moves a song one place up or down.
    pub fn move_song(&mut self, id: u64, at: usize, up: bool) -> bool {
        let Some(p) = self.get_mut(id) else { return false };
        let to = if up { at.checked_sub(1) } else { at.checked_add(1) };
        match to {
            Some(to) if at < p.songs.len() && to < p.songs.len() => {
                p.songs.swap(at, to);
                true
            }
            _ => false,
        }
    }

    pub fn remove_song(&mut self, id: u64, at: usize) -> bool {
        match self.get_mut(id) {
            Some(p) if at < p.songs.len() => {
                p.songs.remove(at);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(name: &str) -> Song {
        Song { title: name.into(), artist: String::new(), target: format!("/m/{name}.mp3"), video: false }
    }

    #[test]
    fn songs_are_added_moved_and_removed() {
        let mut p = Playlists::default();
        let a = p.create("Road");
        let b = p.create("Home");
        assert_ne!(a, b);
        assert!(p.add(a, &[song("1"), song("2"), song("3")]));
        assert!(!p.add(99, &[song("1")]));
        assert!(p.move_song(a, 2, true));
        assert!(!p.move_song(a, 0, true));
        assert!(!p.move_song(a, 2, false));
        assert!(p.remove_song(a, 0));
        assert!(!p.remove_song(a, 5));
        assert_eq!(p.get(a).unwrap().songs, [song("3"), song("2")]);
        assert!(p.rename(a, "Trip"));
        assert!(p.remove(b));
        assert!(!p.remove(b));
        assert_eq!(p.lists.len(), 1);
    }

    #[test]
    fn saved_playlists_come_back_and_a_damaged_file_is_reported() {
        /// A folder this test made itself, removed however the test ends.
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let d = std::env::temp_dir().join(format!("lapin-mp-lists-{}-{nanos}", std::process::id()));
        // fails instead of using a folder that is already there
        std::fs::create_dir(&d).unwrap();
        let _scratch = Scratch(d.clone());
        let file = d.join("playlists.json");
        assert_eq!(Playlists::load(&file).unwrap(), Playlists::default());
        let mut p = Playlists::default();
        let id = p.create("Road");
        p.add(id, &[song("1")]);
        p.save(&file).unwrap();
        assert_eq!(Playlists::load(&file).unwrap(), p);
        std::fs::write(&file, "not json").unwrap();
        assert!(Playlists::load(&file).is_err());
    }
}
