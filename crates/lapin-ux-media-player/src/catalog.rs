// SPDX-License-Identifier: GPL-3.0-only
//! What the music pages show: albums, artists, genres, years, composers,
//! folders and what was played lately. Plain data over the library's tracks, which
//! are referred to by their position in the library.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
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
fn disc_folder(name: &str) -> Option<u32> {
    let name = name.to_lowercase();
    let rest = ["disc", "disk", "cd"].iter().find_map(|p| name.strip_prefix(p))?;
    let rest = rest.trim_start_matches([' ', '-', '_']);
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(rest.parse().unwrap_or(u32::MAX))
}

fn folder_name(dir: &Path) -> Option<&str> {
    dir.file_name().and_then(|n| n.to_str())
}

fn album_folder(path: &Path) -> PathBuf {
    let dir = path.parent().unwrap_or(path);
    match folder_name(dir).and_then(disc_folder) {
        Some(_) => dir.parent().unwrap_or(dir).to_path_buf(),
        None => dir.to_path_buf(),
    }
}

/// The disc a song is on: its tag, or else the disc folder it is in.
fn disc_of(t: &Track) -> u32 {
    if t.meta.disc > 0 {
        return t.meta.disc;
    }
    t.path.parent().and_then(folder_name).and_then(disc_folder).unwrap_or(0)
}

/// The order of one album's songs: disc, then number. Folders only decide
/// between songs the numbers leave level.
fn within_album(t: &Track) -> (u32, u32, PathBuf) {
    (disc_of(t), t.meta.number, t.path.clone())
}

/// Album by album, and each album in the order it is meant to be heard.
/// Songs that are on no album come first, folder by folder.
fn sort_songs(tracks: &[Track], places: &HashMap<usize, usize>, songs: &mut [usize]) {
    songs.sort_by_cached_key(|&i| {
        let t = &tracks[i];
        let place = places.get(&i).copied();
        let folder = if place.is_none() { album_folder(&t.path) } else { PathBuf::new() };
        (place, folder, within_album(t))
    });
}

/// Groups by name without regard to case; the first spelling met is shown.
/// A song with several `;` separated names is listed under each.
fn group_by<'a>(tracks: &'a [Track], music: &[usize], places: &HashMap<usize, usize>, names: impl Fn(&'a Track) -> Vec<&'a str>) -> Vec<Group> {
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
    out.iter_mut().for_each(|g| sort_songs(tracks, places, &mut g.tracks));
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
    // Each album artist as first spelled in the library, so that one album in
    // two folders is not split by the case of its tags.
    let mut spelled: HashMap<String, &str> = HashMap::new();
    for &i in music {
        let artist = tracks[i].meta.album_artist.as_str();
        if !artist.is_empty() {
            spelled.entry(artist.to_lowercase()).or_insert(artist);
        }
    }
    let mut map: BTreeMap<AlbumKey, Vec<usize>> = BTreeMap::new();
    for ((name, folder), songs) in folders {
        // The album artists the folder names.
        let artists: BTreeSet<String> = songs.iter().map(|&i| tracks[i].meta.album_artist.to_lowercase()).filter(|a| !a.is_empty()).collect();
        for i in songs {
            // A song without the tag joins the only album artist there is.
            // With several to choose from it stays with its folder.
            let tag = tracks[i].meta.album_artist.to_lowercase();
            let artist = match artists.get(&tag) {
                Some(artist) => Some(artist),
                None if artists.len() == 1 => artists.first(),
                None => None,
            };
            let key = match artist.and_then(|a| spelled.get(a)) {
                Some(artist) => AlbumKey { name: name.to_string(), artist: artist.to_string(), folder: PathBuf::new() },
                None => AlbumKey { name: name.to_string(), artist: String::new(), folder: folder.clone() },
            };
            map.entry(key).or_default().push(i);
        }
    }
    let mut out: Vec<Album> = map
        .into_iter()
        .map(|(key, mut songs)| {
            songs.sort_by_cached_key(|&i| within_album(&tracks[i]));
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
    out.sort_by_cached_key(|a| (a.key.name.to_lowercase(), a.artist.to_lowercase(), a.key.folder.clone()));
    out
}

impl Catalog {
    pub fn build(tracks: &[Track]) -> Self {
        let music: Vec<usize> = (0..tracks.len()).filter(|&i| tracks[i].kind == Kind::Audio).collect();
        let albums = albums(tracks, &music);
        // Where each song's album comes in the list of albums.
        let places: HashMap<usize, usize> = albums.iter().enumerate().flat_map(|(at, a)| a.tracks.iter().map(move |&i| (i, at))).collect();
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
                sort_songs(tracks, &places, &mut songs);
                Group { name: year.to_string(), tracks: songs }
            })
            .collect();
        let mut recent = music.clone();
        recent.sort_by_key(|&i| std::cmp::Reverse(tracks[i].added));
        Catalog {
            artists: group_by(tracks, &music, &places, |t| vec![t.artist.as_str()]),
            genres: group_by(tracks, &music, &places, |t| t.meta.genre.split(';').collect()),
            years,
            composers: group_by(tracks, &music, &places, |t| t.meta.composer.split(';').collect()),
            albums,
            recent,
        }
    }

    pub fn album(&self, key: &AlbumKey) -> Option<&Album> {
        self.albums.iter().find(|a| a.key == *key)
    }

    /// The album holding most of these files. It follows an album through a
    /// rebuild that changed the name or artist it goes by.
    pub fn album_holding(&self, tracks: &[Track], files: &HashSet<&Path>) -> Option<&Album> {
        self.albums
            .iter()
            .map(|a| (a.tracks.iter().filter(|&&i| files.contains(tracks[i].path.as_path())).count(), a))
            .filter(|(held, _)| *held > 0)
            // the first of the albums that hold as many
            .rev()
            .max_by_key(|(held, _)| *held)
            .map(|(_, a)| a)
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
            t.artist = "x".into();
        }
        tracks[0].meta.album_artist = "Group".into();
        tracks[0].meta.number = 1;
        tracks[1].meta.number = 2;
        tracks[2].meta.album_artist = "Group".into();
        tracks[2].meta.number = 3;
        let c = Catalog::build(&tracks);
        assert_eq!(c.albums.len(), 1);
        assert_eq!(c.albums[0].artist, "Group");
        // one album from two folders: the numbers order it, not the folders
        assert_eq!(names(&tracks, &c.albums[0].tracks), ["b", "a", "c"]);
        tracks[2].meta.number = 1;
        tracks[0].meta.number = 3;
        let c = Catalog::build(&tracks);
        assert_eq!(names(&tracks, &c.albums[0].tracks), ["c", "a", "b"]);
        assert_eq!(names(&tracks, &c.artists[0].tracks), names(&tracks, &c.albums[0].tracks));
        tracks[2].meta.disc = 2;
        let c = Catalog::build(&tracks);
        assert_eq!(names(&tracks, &c.albums[0].tracks), ["a", "b", "c"]);
        tracks[2].meta.disc = 0;
        tracks[0].meta.album_artist.clear();
        tracks[2].meta.album_artist.clear();
        tracks[1].artist = "someone else".into();
        let c = Catalog::build(&tracks);
        assert_eq!(c.albums.len(), 2);
        assert_eq!(c.albums[0].artist, "Various artists");
    }

    #[test]
    fn two_album_artists_in_one_folder_are_two_albums() {
        let mut tracks = vec![song("/m/x/Hits/a.mp3"), song("/m/x/Hits/b.mp3"), song("/m/x/Hits/c.mp3")];
        tracks[0].meta.album_artist = "A".into();
        tracks[1].meta.album_artist = "B".into();
        let c = Catalog::build(&tracks);
        let albums: Vec<_> = c.albums.iter().map(|a| (a.key.artist.as_str(), names(&tracks, &a.tracks))).collect();
        // the untagged song could be either's, so it stays with the folder
        assert_eq!(albums.len(), 3);
        assert!(albums.contains(&("A", vec!["a".to_string()])));
        assert!(albums.contains(&("B", vec!["b".to_string()])));
        assert!(albums.contains(&("", vec!["c".to_string()])));
        tracks[1].meta.album_artist = "a".into();
        let c = Catalog::build(&tracks);
        assert_eq!(c.albums.len(), 1);
        assert_eq!(c.albums[0].artist, "A");
        assert_eq!(c.albums[0].tracks.len(), 3);
    }

    #[test]
    fn the_case_of_an_album_artist_tag_does_not_split_an_album_across_folders() {
        let mut tracks = vec![song("/m/x/Mix/a.mp3"), song("/m/y/Mix/b.mp3"), song("/m/y/Mix/c.mp3")];
        for t in &mut tracks {
            t.album = "Mix".into();
        }
        tracks[0].meta.album_artist = "Group".into();
        tracks[1].meta.album_artist = "group".into();
        let c = Catalog::build(&tracks);
        assert_eq!(c.albums.len(), 1);
        assert_eq!(c.albums[0].artist, "Group");
        assert_eq!(c.albums[0].tracks.len(), 3);
        tracks[1].meta.album_artist = "Other".into();
        assert_eq!(Catalog::build(&tracks).albums.len(), 2);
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
        assert_eq!([disc_folder("CD1"), disc_folder("Disc 2"), disc_folder("disk-03")], [Some(1), Some(2), Some(3)]);
        assert_eq!([disc_folder("CD"), disc_folder("Discovery"), disc_folder("cdx 1")], [None; 3]);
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
