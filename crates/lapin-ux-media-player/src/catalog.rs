// SPDX-License-Identifier: GPL-3.0-only
//! What the music pages show: albums, artists, genres, years, composers,
//! folders and what was played lately. Plain data over the library's tracks, which
//! are referred to by their position in the library.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::library::{Kind, Track};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AlbumKey {
    pub name: String,
    /// The album artist tag, when the files have one.
    pub artist: String,
    /// Otherwise the folder, so that two albums of one name stay apart.
    pub folder: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Album {
    pub key: AlbumKey,
    pub artist: String,
    /// 0 when no file says.
    pub year: u32,
    /// When the newest of its songs arrived.
    pub added: u64,
    pub tracks: Vec<usize>,
}

/// An artist, genre, year or composer with its songs.
#[derive(Debug, Clone)]
pub struct Group {
    pub name: String,
    pub tracks: Vec<usize>,
}

#[derive(Debug, Default)]
pub struct Catalog {
    /// By name.
    pub albums: Vec<Album>,
    pub artists: Vec<Group>,
    pub genres: Vec<Group>,
    /// Newest year first.
    pub years: Vec<Group>,
    pub composers: Vec<Group>,
    /// All music, newest first.
    pub recent: Vec<usize>,
}

/// "CD1", "Disc 2", "disk-3": a folder that is one disc of the album above it.
fn is_disc_folder(name: &str) -> bool {
    let name = name.to_lowercase();
    ["disc", "disk", "cd"].iter().find_map(|p| name.strip_prefix(p)).is_some_and(|rest| {
        let rest = rest.trim_start_matches([' ', '-', '_']);
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
    })
}

fn album_folder(path: &Path) -> PathBuf {
    let dir = path.parent().unwrap_or(path);
    match dir.file_name().and_then(|n| n.to_str()) {
        Some(n) if is_disc_folder(n) => dir.parent().unwrap_or(dir).to_path_buf(),
        _ => dir.to_path_buf(),
    }
}

/// Album by album, and each album in the order it is meant to be heard.
fn sort_songs(tracks: &[Track], songs: &mut [usize]) {
    songs.sort_by_cached_key(|&i| {
        let t = &tracks[i];
        (t.album.to_lowercase(), album_folder(&t.path), t.meta.disc, t.path.parent().map(Path::to_path_buf), t.meta.number, t.path.clone())
    });
}

/// Groups by name without regard to case; the first spelling met is shown.
/// A song with several `;` separated names is listed under each.
fn group_by<'a>(tracks: &'a [Track], music: &[usize], names: impl Fn(&'a Track) -> Vec<&'a str>) -> Vec<Group> {
    let mut map: BTreeMap<String, Group> = BTreeMap::new();
    for &i in music {
        for name in names(&tracks[i]) {
            let name = name.trim();
            if name.is_empty() {
                continue;
            }
            let group = map.entry(name.to_lowercase()).or_insert_with(|| Group { name: name.to_string(), tracks: Vec::new() });
            if group.tracks.last() != Some(&i) {
                group.tracks.push(i);
            }
        }
    }
    let mut out: Vec<Group> = map.into_values().collect();
    out.iter_mut().for_each(|g| sort_songs(tracks, &mut g.tracks));
    out
}

fn albums(tracks: &[Track], music: &[usize]) -> Vec<Album> {
    // First by name and folder, so that one file without the album artist tag
    // does not split its album in two.
    let mut folders: BTreeMap<(&str, PathBuf), Vec<usize>> = BTreeMap::new();
    for &i in music {
        let t = &tracks[i];
        if !t.album.is_empty() {
            folders.entry((t.album.as_str(), album_folder(&t.path))).or_default().push(i);
        }
    }
    let mut map: BTreeMap<AlbumKey, Vec<usize>> = BTreeMap::new();
    for ((name, folder), songs) in folders {
        let tagged = songs.iter().map(|&i| &tracks[i].meta.album_artist).find(|a| !a.is_empty());
        let key = match tagged {
            Some(artist) => AlbumKey { name: name.to_string(), artist: artist.clone(), folder: PathBuf::new() },
            None => AlbumKey { name: name.to_string(), artist: String::new(), folder },
        };
        map.entry(key).or_default().extend(songs);
    }
    let mut out: Vec<Album> = map
        .into_iter()
        .map(|(key, mut songs)| {
            sort_songs(tracks, &mut songs);
            let artist = if !key.artist.is_empty() {
                key.artist.clone()
            } else {
                let first = &tracks[songs[0]].artist;
                if songs.iter().all(|&i| tracks[i].artist.eq_ignore_ascii_case(first)) { first.clone() } else { "Various artists".to_string() }
            };
            let year = songs.iter().map(|&i| tracks[i].meta.year).find(|&y| y > 0).unwrap_or(0);
            let added = songs.iter().map(|&i| tracks[i].added).max().unwrap_or(0);
            Album { key, artist, year, added, tracks: songs }
        })
        .collect();
    out.sort_by_cached_key(|a| (a.key.name.to_lowercase(), a.artist.to_lowercase()));
    out
}

impl Catalog {
    pub fn build(tracks: &[Track]) -> Self {
        let music: Vec<usize> = (0..tracks.len()).filter(|&i| tracks[i].kind == Kind::Audio).collect();
        let mut years: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for &i in &music {
            if tracks[i].meta.year > 0 {
                years.entry(tracks[i].meta.year).or_default().push(i);
            }
        }
        let years = years
            .into_iter()
            .rev()
            .map(|(year, mut songs)| {
                sort_songs(tracks, &mut songs);
                Group { name: year.to_string(), tracks: songs }
            })
            .collect();
        let mut recent = music.clone();
        recent.sort_by_key(|&i| std::cmp::Reverse(tracks[i].added));
        Catalog {
            albums: albums(tracks, &music),
            artists: group_by(tracks, &music, |t| vec![t.artist.as_str()]),
            genres: group_by(tracks, &music, |t| t.meta.genre.split(';').collect()),
            years,
            composers: group_by(tracks, &music, |t| t.meta.composer.split(';').collect()),
            recent,
        }
    }

    pub fn album(&self, key: &AlbumKey) -> Option<&Album> {
        self.albums.iter().find(|a| a.key == *key)
    }

    /// Albums that hold at least one of these songs, in album order.
    pub fn albums_with(&self, songs: &[usize]) -> Vec<&Album> {
        let songs: HashSet<usize> = songs.iter().copied().collect();
        self.albums.iter().filter(|a| a.tracks.iter().any(|i| songs.contains(i))).collect()
    }

    /// Albums, the one with the newest song first.
    pub fn recent_albums(&self) -> Vec<&Album> {
        let mut out: Vec<&Album> = self.albums.iter().collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.added));
        out
    }
}

pub fn group<'a>(groups: &'a [Group], name: &str) -> Option<&'a Group> {
    let name = name.to_lowercase();
    groups.iter().find(|g| g.name.to_lowercase() == name)
}

// ---- folders ----

/// All music in `dir` and the folders under it, in the library's order.
pub fn under(tracks: &[Track], dir: &Path) -> Vec<usize> {
    (0..tracks.len()).filter(|&i| tracks[i].kind == Kind::Audio && tracks[i].path.starts_with(dir)).collect()
}

/// The folders directly in `dir` that hold music (with how many songs), and the
/// songs directly in it.
pub fn folder(tracks: &[Track], dir: &Path) -> (Vec<(PathBuf, usize)>, Vec<usize>) {
    let mut folders: BTreeMap<PathBuf, usize> = BTreeMap::new();
    let mut songs = Vec::new();
    for i in under(tracks, dir) {
        let Ok(rel) = tracks[i].path.strip_prefix(dir) else { continue };
        let mut parts = rel.components();
        let Some(first) = parts.next() else { continue };
        if parts.next().is_some() {
            *folders.entry(dir.join(first)).or_default() += 1;
        } else {
            songs.push(i);
        }
    }
    (folders.into_iter().collect(), songs)
}

/// Music that was played, the latest first.
pub fn recently_played(tracks: &[Track], played: &HashMap<String, u64>) -> Vec<usize> {
    let mut out: Vec<(u64, usize)> = (0..tracks.len())
        .filter(|&i| tracks[i].kind == Kind::Audio)
        .filter_map(|i| played.get(tracks[i].path.to_string_lossy().as_ref()).map(|&at| (at, i)))
        .collect();
    out.sort_by_key(|&(at, _)| std::cmp::Reverse(at));
    out.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::track_from_path;

    fn song(path: &str) -> Track {
        track_from_path(Path::new("/m"), Path::new(path)).unwrap()
    }

    fn names(tracks: &[Track], songs: &[usize]) -> Vec<String> {
        songs.iter().map(|&i| tracks[i].title.clone()).collect()
    }

    #[test]
    fn two_albums_of_one_name_stay_apart_and_discs_stay_together() {
        let tracks = vec![
            song("/m/A/Hits/CD2/01 c.mp3"),
            song("/m/A/Hits/CD1/02 b.mp3"),
            song("/m/A/Hits/CD1/01 a.mp3"),
            song("/m/B/Hits/01 z.mp3"),
            song("/m/B/Hits/film.mkv"),
        ];
        let c = Catalog::build(&tracks);
        assert_eq!(c.albums.len(), 2);
        assert_eq!(c.albums[0].artist, "A");
        assert_eq!(names(&tracks, &c.albums[0].tracks), ["a", "b", "c"]);
        assert_eq!(names(&tracks, &c.albums[1].tracks), ["z"]);
    }

    #[test]
    fn the_album_artist_tag_joins_an_album_and_track_numbers_order_it() {
        let mut tracks = vec![song("/m/x/Mix/b.mp3"), song("/m/x/Mix/a.mp3"), song("/m/y/Mix/c.mp3")];
        for t in &mut tracks {
            t.album = "Mix".into();
        }
        tracks[0].meta.album_artist = "Group".into();
        tracks[0].meta.number = 1;
        tracks[1].meta.number = 2;
        tracks[2].meta.album_artist = "Group".into();
        tracks[2].meta.number = 3;
        let c = Catalog::build(&tracks);
        assert_eq!(c.albums.len(), 1);
        assert_eq!(c.albums[0].artist, "Group");
        // one album from two folders: folders first, then the numbers
        assert_eq!(names(&tracks, &c.albums[0].tracks), ["b", "a", "c"]);
        tracks[0].meta.album_artist.clear();
        tracks[2].meta.album_artist.clear();
        tracks[1].artist = "someone else".into();
        let c = Catalog::build(&tracks);
        assert_eq!(c.albums.len(), 2);
        assert_eq!(c.albums[0].artist, "Various artists");
    }

    #[test]
    fn genres_split_on_semicolons_and_years_run_newest_first() {
        let mut tracks = vec![song("/m/A/R/a.mp3"), song("/m/A/R/b.mp3")];
        tracks[0].meta.genre = "Rock; Pop;rock".into();
        tracks[0].meta.year = 1999;
        tracks[0].meta.composer = "AC/DC".into();
        tracks[1].meta.genre = "ROCK".into();
        tracks[1].meta.year = 2004;
        let c = Catalog::build(&tracks);
        assert_eq!(c.genres.iter().map(|g| (g.name.as_str(), g.tracks.len())).collect::<Vec<_>>(), [("Pop", 1), ("Rock", 2)]);
        assert_eq!(c.years.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["2004", "1999"]);
        assert_eq!(c.composers[0].name, "AC/DC");
        assert_eq!(group(&c.genres, "rock").unwrap().tracks.len(), 2);
        assert_eq!(c.albums_with(&c.genres[0].tracks).len(), 1);
    }

    #[test]
    fn disc_folders_are_recognised() {
        assert!(is_disc_folder("CD1") && is_disc_folder("Disc 2") && is_disc_folder("disk-03"));
        assert!(!is_disc_folder("CD") && !is_disc_folder("Discovery") && !is_disc_folder("cdx 1"));
    }

    #[test]
    fn a_folder_shows_its_own_songs_and_the_folders_below() {
        let tracks = vec![song("/m/a.mp3"), song("/m/A/b.mp3"), song("/m/A/B/c.mp3"), song("/m/A/v.mkv"), song("/mm/d.mp3")];
        let (folders, songs) = folder(&tracks, Path::new("/m"));
        assert_eq!(folders, [(PathBuf::from("/m/A"), 2)]);
        assert_eq!(songs, [0]);
        assert_eq!(under(&tracks, Path::new("/m/A")), [1, 2]);
    }

    #[test]
    fn played_music_runs_latest_first_and_leaves_videos_out() {
        let tracks: Vec<Track> = ["a.mp3", "b.mp3", "c.mp3", "v.mkv"].iter().map(|n| song(&format!("/m/{n}"))).collect();
        let played: HashMap<String, u64> = [("/m/a.mp3".into(), 1), ("/m/c.mp3".into(), 9), ("/m/v.mkv".into(), 5)].into();
        assert_eq!(names(&tracks, &recently_played(&tracks, &played)), ["c", "a"]);
    }
}
