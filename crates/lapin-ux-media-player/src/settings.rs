// SPDX-License-Identifier: GPL-3.0-only
//! The player's own settings, kept in `dev.lapinux.MediaPlayer/settings.json`.
//! Nothing here is shared with another app or desktop.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::video;

/// Volume levelling from the files' own tags: name and `replaygain` value.
pub const REPLAYGAIN: [(&str, &str); 3] = [("Off", "no"), ("Per song", "track"), ("Per album", "album")];
/// Speaker layouts: name and `audio-channels` value.
pub const CHANNELS: [(&str, &str); 5] = [("Automatic", "auto-safe"), ("Stereo", "stereo"), ("Mono", "mono"), ("5.1", "5.1"), ("7.1", "7.1")];
/// How much is read ahead from the network: name and `demuxer-max-bytes` value.
pub const CACHES: [(&str, &str); 3] = [("Normal", "150MiB"), ("Large", "512MiB"), ("Small", "32MiB")];
/// Playback speeds offered as the default, in percent.
pub const SPEEDS: [u16; 6] = [100, 125, 150, 200, 50, 75];
/// Screenshot file types: name and file ending.
pub const SHOT_FORMATS: [(&str, &str); 2] = [("PNG", "png"), ("JPEG", "jpg")];
/// What a double click on the video does.
pub const DOUBLE_CLICKS: [&str; 3] = ["Full screen", "Play or pause", "Nothing"];
/// What the scroll wheel over the video does.
pub const WHEELS: [&str; 3] = ["Volume", "Seek", "Nothing"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folders to look in. Empty means the usual Music and Videos folders.
    pub folders: Vec<String>,
    /// Read titles, artists and albums from the files themselves.
    pub use_tags: bool,
    /// Show album pictures.
    pub show_covers: bool,
    /// Decode video on the graphics card (software decoding when off).
    pub gpu_video: bool,
    /// Draw video on the graphics card and, in full screen, hand each picture
    /// straight to the screen without copying it. Experimental, needs
    /// `gpu_video`.
    pub direct_video: bool,
    /// Smooth out interlaced video.
    pub deinterlace: bool,
    /// How video is resized: a name from `video::SCALINGS`.
    pub scaling: String,
    /// Start videos and long recordings where they were left.
    pub resume: bool,
    /// A name from `REPLAYGAIN`.
    pub replaygain: String,
    /// The speed new playback starts at, in percent.
    pub speed_percent: u16,
    /// A name from `CHANNELS`.
    pub channels: String,
    /// Even out loud and quiet parts.
    pub normalise: bool,
    /// The picture shape each video starts with: a name from `video::ASPECTS`.
    pub aspect: String,
    /// The colour adjustments each video starts with, in `video::COLOURS` order.
    pub colours: [i16; 5],
    /// Where screenshots go. Empty means Screenshots inside Pictures.
    pub shot_folder: String,
    /// A name from `SHOT_FORMATS`.
    pub shot_format: String,
    /// Draw subtitles in the system's interface font.
    pub sub_system_font: bool,
    /// Subtitle size in percent.
    pub sub_scale: u16,
    /// Subtitle height: 100 is the bottom of the picture, 0 the top.
    pub sub_pos: u16,
    /// How subtitle files are read: a name from `video::ENCODINGS`.
    pub encoding: String,
    /// Load subtitle files found next to a video.
    pub sub_autoload: bool,
    /// A name from `CACHES`.
    pub cache: String,
    /// Sent to web servers instead of the engine's own name. Empty keeps that.
    pub user_agent: String,
    /// Keys changed from their defaults: action id to key name, empty for no key.
    pub keys: BTreeMap<String, String>,
    /// One of `DOUBLE_CLICKS`.
    pub double_click: String,
    /// One of `WHEELS`.
    pub wheel: String,
    /// Extra engine options, one `name=value` each.
    pub advanced: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            use_tags: true,
            show_covers: true,
            gpu_video: true,
            direct_video: false,
            deinterlace: false,
            scaling: "Automatic".to_string(),
            resume: true,
            replaygain: REPLAYGAIN[0].0.to_string(),
            speed_percent: 100,
            channels: CHANNELS[0].0.to_string(),
            normalise: false,
            aspect: video::ASPECTS[0].0.to_string(),
            colours: [0; 5],
            shot_folder: String::new(),
            shot_format: SHOT_FORMATS[0].0.to_string(),
            sub_system_font: true,
            sub_scale: 100,
            sub_pos: 100,
            encoding: video::ENCODINGS[0].0.to_string(),
            sub_autoload: true,
            cache: CACHES[0].0.to_string(),
            user_agent: String::new(),
            keys: BTreeMap::new(),
            double_click: DOUBLE_CLICKS[0].to_string(),
            wheel: WHEELS[0].to_string(),
            advanced: Vec::new(),
        }
    }
}

fn path() -> PathBuf {
    crate::engine::config_dir().join("settings.json")
}

/// Where `name` is in a list of choices; an unknown name is the first one.
pub fn index_of(list: &[(&str, &str)], name: &str) -> usize {
    list.iter().position(|(n, _)| *n == name).unwrap_or(0)
}

/// The engine value behind a chosen name.
fn value_of(list: &[(&'static str, &'static str)], name: &str) -> &'static str {
    list[index_of(list, name)].1
}

/// The choice after `name` in a list of names, wrapping around.
pub fn next_name(list: &[&'static str], name: &str) -> &'static str {
    let at = list.iter().position(|n| *n == name).unwrap_or(0);
    list[video::next_index(at, list.len())]
}

impl Settings {
    /// A missing file means the defaults. A file that cannot be read also gives
    /// the defaults, and is only replaced when the person changes a setting.
    pub fn load() -> Self {
        std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = crate::engine::config_dir();
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join("settings.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(&tmp, path())
    }

    /// The folders to scan.
    pub fn roots(&self) -> Vec<PathBuf> {
        if self.folders.is_empty() {
            [dirs::audio_dir(), dirs::video_dir()].into_iter().flatten().collect()
        } else {
            self.folders.iter().map(PathBuf::from).collect()
        }
    }

    /// Adds a folder once. `false` when it was already there.
    pub fn add_folder(&mut self, dir: &str) -> bool {
        if self.folders.is_empty() {
            // the first added folder replaces the defaults, so keep them visible first
            self.folders = [dirs::audio_dir(), dirs::video_dir()].into_iter().flatten().map(|p| p.to_string_lossy().into_owned()).collect();
        }
        if self.folders.iter().any(|f| f == dir) {
            return false;
        }
        self.folders.push(dir.to_string());
        true
    }

    pub fn remove_folder(&mut self, i: usize) {
        if i < self.folders.len() {
            self.folders.remove(i);
        }
    }

    /// The default playback speed as the engines take it.
    pub fn speed(&self) -> f64 {
        f64::from(self.speed_percent.clamp(25, 400)) / 100.0
    }

    /// The default subtitle size as the engines take it.
    pub fn subtitle_scale(&self) -> f64 {
        f64::from(self.sub_scale.clamp(30, 300)) / 100.0
    }

    pub fn subtitle_position(&self) -> f64 {
        f64::from(self.sub_pos.min(100))
    }

    /// The colour adjustments, kept inside the range the picture filter takes.
    pub fn picture_colours(&self) -> [i16; 5] {
        self.colours.map(|c| c.clamp(-100, 100))
    }

    /// The settings that are plain engine options, for either engine. `font` is
    /// the system's interface font.
    pub fn engine_options(&self, font: &str) -> Vec<(&'static str, String)> {
        let yes_no = |on: bool| if on { "yes" } else { "no" }.to_string();
        let font = if self.sub_system_font && !font.is_empty() { font } else { "sans-serif" };
        let mut out = vec![
            ("replaygain", value_of(&REPLAYGAIN, &self.replaygain).to_string()),
            ("audio-channels", value_of(&CHANNELS, &self.channels).to_string()),
            ("af", if self.normalise { "lavfi=[dynaudnorm]".to_string() } else { String::new() }),
            ("deinterlace", yes_no(self.deinterlace)),
            ("video-aspect-override", value_of(&video::ASPECTS, &self.aspect).to_string()),
            ("sub-font", font.to_string()),
            ("sub-auto", if self.sub_autoload { "fuzzy" } else { "no" }.to_string()),
            ("sub-codepage", value_of(&video::ENCODINGS, &self.encoding).to_string()),
            ("sub-scale", format!("{:.2}", self.subtitle_scale())),
            ("sub-pos", format!("{:.0}", self.subtitle_position())),
            ("demuxer-max-bytes", value_of(&CACHES, &self.cache).to_string()),
        ];
        // Only sent when set: the engine's own name is not ours to repeat back to it.
        let agent = self.user_agent.trim();
        if !agent.is_empty() {
            out.push(("user-agent", agent.to_string()));
        }
        out
    }

    /// The folder screenshots are saved in.
    pub fn screenshot_dir(&self) -> Option<PathBuf> {
        if self.shot_folder.is_empty() {
            dirs::picture_dir().map(|p| p.join("Screenshots"))
        } else {
            Some(PathBuf::from(&self.shot_folder))
        }
    }

    /// A file for a screenshot of `title` at `seconds`, never one that is there already.
    pub fn screenshot_file(&self, dir: &Path, title: &str, seconds: f64) -> PathBuf {
        let ending = value_of(&SHOT_FORMATS, &self.shot_format);
        let clean: String = title.chars().map(|c| if c == '/' || c.is_control() { ' ' } else { c }).take(60).collect();
        // a name starting with a dot would be hidden
        let clean = clean.trim().trim_start_matches('.').trim();
        let clean = if clean.is_empty() { "Video" } else { clean };
        let s = if seconds.is_finite() { seconds.max(0.0) as u64 } else { 0 };
        let base = format!("{clean} {:02}-{:02}-{:02}", s / 3600, s / 60 % 60, s % 60);
        let mut file = dir.join(format!("{base}.{ending}"));
        let mut n = 2;
        // a link that leads nowhere counts as taken too
        while file.symlink_metadata().is_ok() {
            file = dir.join(format!("{base} ({n}).{ending}"));
            n += 1;
        }
        file
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option<'a>(list: &'a [(&str, String)], name: &str) -> Option<&'a str> {
        list.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
    }

    #[test]
    fn defaults_scan_and_read_tags() {
        let s = Settings::default();
        assert!(s.use_tags && s.show_covers && s.gpu_video && s.folders.is_empty());
        assert!(!s.deinterlace && !s.direct_video);
        assert_eq!(s.scaling, "Automatic");
        assert!(s.resume && s.sub_system_font && s.sub_autoload && !s.normalise);
        assert_eq!(s.speed(), 1.0);
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let s: Settings = serde_json::from_str(r#"{"use_tags":false}"#).unwrap();
        assert!(!s.use_tags && s.show_covers && s.gpu_video);
        assert!(!s.deinterlace && s.scaling == "Automatic");
        assert!(s.resume && s.sub_scale == 100 && s.keys.is_empty());
    }

    #[test]
    fn a_folder_is_added_once() {
        let mut s = Settings { folders: vec!["/a".into()], ..Default::default() };
        assert!(s.add_folder("/b"));
        assert!(!s.add_folder("/b"));
        s.remove_folder(0);
        assert_eq!(s.folders, vec!["/b".to_string()]);
        s.remove_folder(9);
        assert_eq!(s.folders.len(), 1);
    }

    #[test]
    fn default_engine_options_change_nothing_unusual() {
        let o = Settings::default().engine_options("Selawik");
        assert_eq!(option(&o, "replaygain"), Some("no"));
        assert_eq!(option(&o, "audio-channels"), Some("auto-safe"));
        assert_eq!(option(&o, "af"), Some(""));
        assert_eq!(option(&o, "video-aspect-override"), Some("-1"));
        assert_eq!(option(&o, "sub-font"), Some("Selawik"));
        assert_eq!(option(&o, "sub-scale"), Some("1.00"));
        assert_eq!(option(&o, "sub-pos"), Some("100"));
        assert_eq!(option(&o, "user-agent"), None);
    }

    #[test]
    fn chosen_settings_become_engine_options() {
        let s = Settings {
            replaygain: "Per album".into(),
            channels: "5.1".into(),
            normalise: true,
            deinterlace: true,
            sub_system_font: false,
            sub_autoload: false,
            sub_scale: 9000,
            encoding: "Greek".into(),
            cache: "Small".into(),
            user_agent: " Example/1 ".into(),
            ..Default::default()
        };
        let o = s.engine_options("Selawik");
        assert_eq!(option(&o, "replaygain"), Some("album"));
        assert_eq!(option(&o, "audio-channels"), Some("5.1"));
        assert_eq!(option(&o, "af"), Some("lavfi=[dynaudnorm]"));
        assert_eq!(option(&o, "deinterlace"), Some("yes"));
        assert_eq!(option(&o, "sub-font"), Some("sans-serif"));
        assert_eq!(option(&o, "sub-auto"), Some("no"));
        assert_eq!(option(&o, "sub-scale"), Some("3.00"));
        assert_eq!(option(&o, "sub-codepage"), Some("cp1253"));
        assert_eq!(option(&o, "demuxer-max-bytes"), Some("32MiB"));
        assert_eq!(option(&o, "user-agent"), Some("Example/1"));
    }

    #[test]
    fn unknown_names_fall_back_to_the_first_choice() {
        let s = Settings { replaygain: "?".into(), cache: "?".into(), speed_percent: 0, colours: [500, -500, 0, 0, 0], ..Default::default() };
        let o = s.engine_options("");
        assert_eq!(option(&o, "replaygain"), Some("no"));
        assert_eq!(option(&o, "demuxer-max-bytes"), Some("150MiB"));
        assert_eq!(option(&o, "sub-font"), Some("sans-serif"));
        assert_eq!(s.speed(), 0.25);
        assert_eq!(s.picture_colours(), [100, -100, 0, 0, 0]);
        assert_eq!(next_name(&WHEELS, "Nothing"), "Volume");
        assert_eq!(next_name(&WHEELS, "?"), "Seek");
    }

    #[test]
    fn a_screenshot_never_replaces_a_file() {
        let dir = std::env::temp_dir().join(format!("lapin-mp-shot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = Settings::default();
        let first = s.screenshot_file(&dir, "../a/b", 3725.9);
        assert_eq!(first.parent(), Some(dir.as_path()));
        assert_eq!(first.file_name().unwrap().to_str().unwrap(), "a b 01-02-05.png");
        std::fs::write(&first, b"x").unwrap();
        let second = s.screenshot_file(&dir, "../a/b", 3725.0);
        assert_eq!(second.file_name().unwrap().to_str().unwrap(), "a b 01-02-05 (2).png");
        let jpeg = Settings { shot_format: "JPEG".into(), ..Default::default() };
        assert_eq!(jpeg.screenshot_file(&dir, "", f64::NAN).file_name().unwrap().to_str().unwrap(), "Video 00-00-00.jpg");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
