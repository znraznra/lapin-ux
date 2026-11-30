// SPDX-License-Identifier: GPL-3.0-only
//! Properties of a file, the statistics overlay, and editing the tags and the
//! cover picture. Files are read with ffprobe. Tags are written with ffmpeg into
//! a copy that is checked before it takes the file's place.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use super::*;

const READ_SECONDS: u64 = 10;
const WRITE_SECONDS: u64 = 120;
const ROW_LIMIT: usize = 80;
const VALUE_LIMIT: usize = 200;
const PICTURE_LIMIT: u64 = 20 * 1024 * 1024;
/// File types whose tags can be written.
const EDITABLE: [&str; 6] = ["mp3", "m4a", "flac", "ogg", "oga", "opus"];
/// File types that can also take a cover picture.
const COVERS: [&str; 3] = ["mp3", "m4a", "flac"];

/// What the statistics overlay shows, as (mpv property, label).
pub const STATS: &[(&str, &str)] = &[
    ("file-format", "Format"),
    ("video-codec", "Video codec"),
    ("video-params/w", "Width"),
    ("video-params/h", "Height"),
    ("container-fps", "Frames per second"),
    ("video-bitrate", "Video bitrate"),
    ("frame-drop-count", "Dropped frames"),
    ("decoder-frame-drop-count", "Frames skipped by the decoder"),
    ("hwdec-current", "Hardware decoding"),
    ("audio-codec-name", "Audio codec"),
    ("audio-params/samplerate", "Sample rate"),
    ("audio-params/channel-count", "Channels"),
    ("audio-bitrate", "Audio bitrate"),
];

/// One line, without control characters, cut to a length that fits the panel.
fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(VALUE_LIMIT).collect::<String>().trim().to_string()
}

/// A property value as text. An empty answer removes the line.
pub fn stat_text(data: &Value) -> String {
    match data {
        Value::String(s) => clean(s),
        Value::Number(n) if n.is_i64() || n.is_u64() => n.to_string(),
        Value::Number(n) => n.as_f64().map(|f| format!("{f:.3}")).unwrap_or_default(),
        Value::Bool(b) => if *b { "yes" } else { "no" }.to_string(),
        _ => String::new(),
    }
}

fn bitrate(bits: f64) -> String {
    format!("{:.0} kb/s", bits / 1000.0)
}

/// A number without trailing zeros, such as 25 or 23.976.
fn short_number(f: f64) -> String {
    let text = format!("{f:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn stat_shown(name: &str, text: &str) -> String {
    match (name, text.parse::<f64>()) {
        ("video-bitrate" | "audio-bitrate", Ok(f)) => bitrate(f),
        ("audio-params/samplerate", Ok(f)) => format!("{f:.0} Hz"),
        ("container-fps", Ok(f)) => short_number(f),
        _ => text.to_string(),
    }
}

fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} bytes");
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

/// What ffprobe says about one local file.
fn probe_json(path: &Path) -> Result<Value, String> {
    let mut cmd = Command::new("ffprobe");
    cmd.args(["-v", "error", "-protocol_whitelist", "file", "-print_format", "json", "-show_format", "-show_streams", "-i"]).arg(path);
    match tags::run_limited(cmd, READ_SECONDS) {
        Some((tags::Ran::Done, out)) => serde_json::from_slice(&out).map_err(|_| "The file could not be read.".to_string()),
        Some((tags::Ran::TimedOut, _)) => Err("Reading the file took too long.".to_string()),
        Some((tags::Ran::Failed, _)) => Err("The file could not be read.".to_string()),
        None => Err("The file could not be read because ffprobe did not start.".to_string()),
    }
}

/// A value ffprobe gives as a number or as a string holding one.
fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

fn text_of(v: &Value) -> Option<String> {
    let text = match v {
        Value::String(s) => clean(s),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!text.is_empty() && text != "unknown").then_some(text)
}

fn is_picture(stream: &Value) -> bool {
    stream["disposition"]["attached_pic"].as_i64() == Some(1)
}

/// "30000/1001" as frames per second.
fn frame_rate(text: &str) -> Option<String> {
    let (top, bottom) = text.split_once('/')?;
    let (top, bottom) = (top.parse::<f64>().ok()?, bottom.parse::<f64>().ok()?);
    (top > 0.0 && bottom > 0.0).then(|| short_number(top / bottom))
}

/// The lines of the properties panel for a file, from ffprobe's answer.
fn properties(path: &Path, bytes: u64, json: &Value) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut push = |label: String, value: String| {
        if !value.is_empty() && rows.len() < ROW_LIMIT {
            rows.push((label, value));
        }
    };
    let name = path.file_name().map(|n| clean(&n.to_string_lossy())).unwrap_or_default();
    push("File name".into(), name);
    push("Folder".into(), path.parent().map(|p| clean(&p.to_string_lossy())).unwrap_or_default());
    push("Size".into(), size_text(bytes));
    let format = &json["format"];
    push("Format".into(), text_of(&format["format_long_name"]).unwrap_or_default());
    if let Some(d) = number(&format["duration"]).filter(|d| *d > 0.0) {
        push("Length".into(), fmt_time(d));
    }
    if let Some(b) = number(&format["bit_rate"]) {
        push("Overall bitrate".into(), bitrate(b));
    }

    let streams = json["streams"].as_array().map(Vec::as_slice).unwrap_or_default();
    let kind = |s: &Value| match s["codec_type"].as_str() {
        Some("video") if is_picture(s) => Some("Cover picture"),
        Some("video") => Some("Video"),
        Some("audio") => Some("Audio"),
        Some("subtitle") => Some("Subtitles"),
        _ => None,
    };
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for s in streams {
        let Some(group) = kind(s) else { continue };
        let n = seen.entry(group).or_insert(0);
        *n += 1;
        let several = streams.iter().filter(|other| kind(other) == Some(group)).count() > 1;
        let group = if several { format!("{group} {n}") } else { group.to_string() };
        let mut line = |what: &str, value: Option<String>| {
            if let Some(value) = value {
                push(format!("{group} {what}"), value);
            }
        };
        line("codec", text_of(&s["codec_name"]));
        line("profile", text_of(&s["profile"]));
        if let (Some(w), Some(h)) = (s["width"].as_u64(), s["height"].as_u64()) {
            line("size", Some(format!("{w} x {h}")));
        }
        if s["codec_type"] == "video" && !is_picture(s) {
            line("frame rate", s["avg_frame_rate"].as_str().and_then(frame_rate));
        }
        line("channels", s["channels"].as_u64().map(|c| c.to_string()));
        line("sample rate", number(&s["sample_rate"]).map(|r| format!("{r:.0} Hz")));
        line("bitrate", number(&s["bit_rate"]).map(bitrate));
        line("language", text_of(&s["tags"]["language"]));
    }

    const CONTAINER: [&str; 5] = ["major_brand", "minor_version", "compatible_brands", "handler_name", "vendor_id"];
    for (key, value) in all_tags(json) {
        if !CONTAINER.contains(&key.as_str()) && key != "language" {
            push(format!("Tag: {}", clean(&key)), clean(&value));
        }
    }
    rows
}

/// Every tag with its name in lower case. Ogg files keep them on the sound
/// stream, other files on the container, which wins when both have one.
fn all_tags(json: &Value) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let audio = json["streams"].as_array().and_then(|all| all.iter().find(|s| s["codec_type"] == "audio"));
    for place in [audio.map(|s| &s["tags"]), Some(&json["format"]["tags"])].into_iter().flatten() {
        let Some(map) = place.as_object() else { continue };
        for (key, value) in map {
            if let Some(value) = value.as_str() {
                found.insert(key.to_ascii_lowercase(), value.to_string());
            }
        }
    }
    found
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Title,
    Artist,
    Album,
    AlbumArtist,
    Genre,
    Composer,
    Date,
    Track,
    Disc,
}

impl Field {
    pub const ALL: [Field; 9] = [Field::Title, Field::Artist, Field::Album, Field::AlbumArtist, Field::Genre, Field::Composer, Field::Date, Field::Track, Field::Disc];

    /// The name ffmpeg knows the tag by.
    fn key(self) -> &'static str {
        match self {
            Field::Title => "title",
            Field::Artist => "artist",
            Field::Album => "album",
            Field::AlbumArtist => "album_artist",
            Field::Genre => "genre",
            Field::Composer => "composer",
            Field::Date => "date",
            Field::Track => "track",
            Field::Disc => "disc",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Field::Title => "Title",
            Field::Artist => "Artist",
            Field::Album => "Album",
            Field::AlbumArtist => "Album artist",
            Field::Genre => "Genre",
            Field::Composer => "Composer",
            Field::Date => "Year or date",
            Field::Track => "Track number",
            Field::Disc => "Disc number",
        }
    }
}

pub type Fields = [String; 9];

/// The editable tags as the file has them, with nothing filled in from the name.
fn fields_of(json: &Value) -> Fields {
    let found = all_tags(json);
    Field::ALL.map(|f| {
        let other = (f == Field::AlbumArtist).then(|| found.get("albumartist")).flatten();
        found.get(f.key()).or(other).cloned().unwrap_or_default()
    })
}

/// What to do with the cover picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cover {
    Keep,
    Remove,
    Set(PathBuf),
}

#[derive(Debug, Clone)]
pub struct Editor {
    path: PathBuf,
    /// None until the file has been read.
    original: Option<Fields>,
    fields: Fields,
    picture: String,
    remove: bool,
}

#[derive(Debug, Clone)]
pub enum Panel {
    Properties { title: String, rows: Vec<(String, String)>, loading: bool },
    Tags(Editor),
}

#[derive(Debug, Clone)]
pub enum Msg {
    Show,
    Edit,
    Loaded(u64, Result<Vec<(String, String)>, String>),
    Editing(u64, Result<Fields, String>),
    Field(Field, String),
    Picture(String),
    ChooseCover,
    CoverPicked(u64, pick::Picked),
    RemoveCover(bool),
    Save,
    Saved(u64, Result<(), String>),
    Close,
    ToggleStats,
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

fn read_properties(path: &Path) -> Result<Vec<(String, String)>, String> {
    let meta = std::fs::metadata(path).map_err(|_| "The file is no longer there.".to_string())?;
    if !meta.is_file() {
        return Err("Only files have details to show.".to_string());
    }
    let json = probe_json(path)?;
    Ok(properties(path, meta.len(), &json))
}

fn read_fields(path: &Path) -> Result<Fields, String> {
    Ok(fields_of(&probe_json(path)?))
}

/// JPEG or PNG, told by the first bytes, as the name ffmpeg has for its reader.
fn picture_format(path: &Path) -> Result<&'static str, String> {
    use std::io::Read;
    let wrong = || "The cover has to be a JPEG or PNG picture.".to_string();
    let meta = std::fs::metadata(path).map_err(|_| "The picture was not found.".to_string())?;
    if !meta.is_file() {
        return Err(wrong());
    }
    if meta.len() > PICTURE_LIMIT {
        return Err("The picture is larger than 20 MB.".to_string());
    }
    let mut start = [0u8; 8];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut start)).map_err(|_| wrong())?;
    if start.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok("jpeg_pipe")
    } else if start == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        Ok("png_pipe")
    } else {
        Err(wrong())
    }
}

/// A fingerprint of the sound, so that a rewritten file can be compared.
fn audio_hash(path: &Path) -> Option<String> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-nostdin", "-protocol_whitelist", "file,pipe", "-i"]).arg(path);
    cmd.args(["-map", "0:a", "-c", "copy", "-f", "streamhash", "-hash", "md5", "-"]);
    let Some((tags::Ran::Done, out)) = tags::run_limited(cmd, WRITE_SECONDS) else { return None };
    let lines: Vec<&str> = std::str::from_utf8(&out).ok()?.lines().filter(|l| !l.starts_with('#')).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn pictures(json: &Value) -> usize {
    json["streams"].as_array().map_or(0, |all| all.iter().filter(|s| is_picture(s)).count())
}

/// Removes the working copy unless it has taken the file's place.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Writes the changed tags and the cover. The new file is made beside the old
/// one and replaces it only after the sound, the tags and the pictures have been
/// checked, so a failure leaves the file as it was.
pub fn write_tags(path: &Path, changes: &[(Field, String)], cover: &Cover) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let unchanged = "The file was left as it was.";
    let gone = || "The file is no longer there.".to_string();
    let real = std::fs::canonicalize(path).map_err(|_| gone())?;
    let before = std::fs::metadata(&real).map_err(|_| gone())?;
    if !before.is_file() {
        return Err("Only files can have their tags edited.".to_string());
    }
    if before.permissions().readonly() {
        return Err("The file is read only.".to_string());
    }
    // replacing it would break the link between the two names
    if before.nlink() > 1 {
        return Err("The file also exists under another name (a hard link), so it was not changed.".to_string());
    }
    let ext = extension(&real);
    if !EDITABLE.contains(&ext.as_str()) {
        return Err("Tags can be edited in MP3, M4A, FLAC, Ogg and Opus files.".to_string());
    }
    let old = probe_json(&real)?;
    let ogg = matches!(ext.as_str(), "ogg" | "oga" | "opus");
    let has_video = old["streams"].as_array().is_some_and(|all| all.iter().any(|s| s["codec_type"] == "video"));
    if ogg && has_video {
        return Err("This file holds a picture or a video that would be lost, so it was not changed.".to_string());
    }
    if *cover != Cover::Keep && !COVERS.contains(&ext.as_str()) {
        return Err("A cover can be changed in MP3, M4A and FLAC files.".to_string());
    }
    let picture = match cover {
        Cover::Set(chosen) => {
            let chosen = std::fs::canonicalize(chosen).map_err(|_| "The picture was not found.".to_string())?;
            Some((picture_format(&chosen)?, chosen))
        }
        _ => None,
    };
    let sound = audio_hash(&real).ok_or_else(|| format!("The sound in the file could not be read. {unchanged}"))?;

    let parent = real.parent().ok_or_else(gone)?;
    let temp = parent.join(format!(".lapin-tags-{}.{ext}", std::process::id()));
    // claim the name first, so that nothing already there is overwritten
    std::fs::OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|_| format!("A working copy could not be made in that folder. {unchanged}"))?;
    let temp = Scratch(temp);

    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-y", "-nostdin", "-protocol_whitelist", "file", "-i"]).arg(&real);
    if let Some((format, chosen)) = &picture {
        cmd.args(["-protocol_whitelist", "file", "-f", format, "-i"]).arg(chosen);
    }
    cmd.args(["-map", "0", "-map", "-0:d?"]);
    match cover {
        Cover::Keep => {}
        Cover::Remove => {
            cmd.args(["-map", "-0:v"]);
        }
        Cover::Set(_) => {
            cmd.args(["-map", "-0:v", "-map", "1:v:0"]);
        }
    }
    cmd.args(["-c", "copy"]);
    if picture.is_some() {
        cmd.args(["-disposition:v:0", "attached_pic"]);
        if ext == "mp3" {
            cmd.args(["-metadata:s:v", "comment=Cover (front)"]);
        }
    }
    for (field, value) in changes {
        cmd.arg(if ogg { "-metadata:s:a:0" } else { "-metadata" });
        cmd.arg(format!("{}={}", field.key(), value.trim()));
    }
    cmd.arg(&temp.0);
    match tags::run_limited(cmd, WRITE_SECONDS) {
        Some((tags::Ran::Done, _)) => {}
        Some((tags::Ran::TimedOut, _)) => return Err(format!("Saving took too long. {unchanged}")),
        Some((tags::Ran::Failed, _)) => return Err(format!("The tags could not be written. {unchanged}")),
        None => return Err(format!("Saving needs ffmpeg, which did not start. {unchanged}")),
    }

    let failed = || format!("The new file did not pass the check. {unchanged}");
    if audio_hash(&temp.0).as_deref() != Some(sound.as_str()) {
        return Err(failed());
    }
    let new = probe_json(&temp.0).map_err(|_| failed())?;
    let (was, now) = (fields_of(&old), fields_of(&new));
    for (i, field) in Field::ALL.into_iter().enumerate() {
        let wanted = changes.iter().find(|(f, _)| *f == field).map_or(was[i].as_str(), |(_, v)| v.trim());
        if now[i].trim() != wanted.trim() {
            return Err(failed());
        }
    }
    let expected = match cover {
        Cover::Keep => pictures(&old),
        Cover::Remove => 0,
        Cover::Set(_) => 1,
    };
    if pictures(&new) != expected {
        return Err(failed());
    }
    let after = std::fs::metadata(&real).map_err(|_| gone())?;
    if after.len() != before.len() || after.modified().ok() != before.modified().ok() {
        return Err("The file changed while it was being saved, so it was left alone.".to_string());
    }
    std::fs::set_permissions(&temp.0, before.permissions()).map_err(|_| failed())?;
    std::fs::File::open(&temp.0).and_then(|f| f.sync_all()).map_err(|_| failed())?;
    std::fs::rename(&temp.0, &real).map_err(|_| failed())
}

fn app_task(f: impl std::future::Future<Output = Msg> + Send + 'static) -> Task<Message> {
    Task::future(async move { cosmic::Action::App(Message::Info(f.await)) })
}

/// Runs file work away from the interface.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|_| Err("Something went wrong while working on the file.".to_string()))
}

impl App {
    /// The one selected item, or what is playing when nothing is selected.
    fn info_item(&self) -> Option<Item> {
        match self.selection.as_deref() {
            Some([one]) => Some(Item::from(one)),
            Some([]) | None => self.playing.clone(),
            Some(_) => None,
        }
    }

    pub(super) fn can_show_info(&self) -> bool {
        self.info_item().is_some()
    }

    pub(super) fn can_edit_tags(&self) -> bool {
        self.info_item().is_some_and(|i| !i.stream && EDITABLE.contains(&extension(Path::new(&i.target)).as_str()))
    }

    pub(super) fn note_stat(&mut self, video: bool, name: String, text: String) {
        let stats = if video { &mut self.stats_video } else { &mut self.stats_music };
        if text.is_empty() {
            stats.remove(&name);
        } else {
            stats.insert(name, text);
        }
    }

    pub(super) fn stat_rows(&self) -> Vec<(&'static str, String)> {
        if self.playing.is_none() {
            return Vec::new();
        }
        let stats = if self.video_on { &self.stats_video } else { &self.stats_music };
        STATS.iter().filter_map(|(name, label)| stats.get(*name).map(|text| (*label, stat_shown(name, text)))).collect()
    }

    pub(super) fn info_msg(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::Show => return self.show_properties(),
            Msg::Edit => return self.edit_tags(),
            Msg::Loaded(seq, result) => {
                if seq == self.info_seq {
                    if let Some(Panel::Properties { rows, loading, .. }) = &mut self.panel {
                        *loading = false;
                        match result {
                            Ok(found) => *rows = found,
                            Err(why) => *rows = vec![("Problem".to_string(), why)],
                        }
                    }
                }
            }
            Msg::Editing(seq, result) => {
                if seq == self.info_seq {
                    match result {
                        Ok(found) => {
                            if let Some(Panel::Tags(editor)) = &mut self.panel {
                                editor.original = Some(found.clone());
                                editor.fields = found;
                            }
                        }
                        Err(why) => {
                            self.panel = None;
                            self.notice = Some(why);
                        }
                    }
                }
            }
            Msg::Field(field, value) => {
                if let Some(Panel::Tags(editor)) = &mut self.panel {
                    let at = Field::ALL.iter().position(|f| *f == field);
                    if let Some(at) = at {
                        editor.fields[at] = value;
                    }
                }
            }
            Msg::Picture(value) => {
                if let Some(Panel::Tags(editor)) = &mut self.panel {
                    editor.picture = value;
                    editor.remove = false;
                }
            }
            Msg::ChooseCover => {
                let seq = self.info_seq;
                return app_task(async move { Msg::CoverPicked(seq, pick::pick(pick::Job::Cover).await) });
            }
            Msg::CoverPicked(seq, picked) => {
                if seq == self.info_seq {
                    if let Some(Panel::Tags(editor)) = &mut self.panel {
                        match picked {
                            Ok(Some(path)) => {
                                editor.picture = path;
                                editor.remove = false;
                            }
                            Ok(None) => {}
                            Err(_) => self.notice = Some("The file dialog could not open, so type the picture's path instead.".to_string()),
                        }
                    }
                }
            }
            Msg::RemoveCover(remove) => {
                if let Some(Panel::Tags(editor)) = &mut self.panel {
                    editor.remove = remove;
                    editor.picture.clear();
                }
            }
            Msg::Save => return self.save_tags(),
            Msg::Saved(seq, result) => {
                self.saving = false;
                match result {
                    Ok(()) => {
                        if seq == self.info_seq {
                            self.panel = None;
                        }
                        self.notice = Some("The tags were saved.".to_string());
                        return self.start_scan();
                    }
                    Err(why) => self.notice = Some(why),
                }
            }
            Msg::Close => self.panel = None,
            Msg::ToggleStats => self.show_stats = !self.show_stats,
        }
        Task::none()
    }

    /// The item to work on, saying why when there is not exactly one.
    fn pick_info_item(&mut self) -> Option<Item> {
        let item = self.info_item();
        if item.is_none() {
            self.notice = Some(if self.selection.as_ref().is_some_and(|s| s.len() > 1) { "Choose one item to see its details." } else { "Play or select something first." }.to_string());
        }
        item
    }

    fn show_properties(&mut self) -> Task<Message> {
        let Some(item) = self.pick_info_item() else { return Task::none() };
        self.info_seq += 1;
        let title = item.title.clone();
        if item.stream {
            let mut rows = vec![("Address".to_string(), clean(&item.target)), ("Title".to_string(), clean(&item.title))];
            let mut add = |label: &str, value: &str| {
                if !value.is_empty() {
                    rows.push((label.to_string(), clean(value)));
                }
            };
            add("Artist", &item.artist);
            if self.playing.as_ref().is_some_and(|p| p.target == item.target) {
                add("Album", &self.now.album);
                add("Station title", &self.now.stream_title);
                if self.now.dur > 0.0 {
                    add("Length", &fmt_time(self.now.dur));
                }
                rows.extend(self.stat_rows().into_iter().map(|(label, value)| (label.to_string(), value)));
            }
            self.panel = Some(Panel::Properties { title, rows, loading: false });
            return Task::none();
        }
        self.panel = Some(Panel::Properties { title, rows: Vec::new(), loading: true });
        let (seq, path) = (self.info_seq, PathBuf::from(item.target));
        app_task(async move { Msg::Loaded(seq, blocking(move || read_properties(&path)).await) })
    }

    fn edit_tags(&mut self) -> Task<Message> {
        let Some(item) = self.pick_info_item() else { return Task::none() };
        let path = PathBuf::from(&item.target);
        if item.stream || !EDITABLE.contains(&extension(&path).as_str()) {
            self.notice = Some("Tags can be edited in MP3, M4A, FLAC, Ogg and Opus files.".to_string());
            return Task::none();
        }
        self.info_seq += 1;
        self.panel = Some(Panel::Tags(Editor { path: path.clone(), original: None, fields: Default::default(), picture: String::new(), remove: false }));
        let seq = self.info_seq;
        app_task(async move { Msg::Editing(seq, blocking(move || read_fields(&path)).await) })
    }

    fn save_tags(&mut self) -> Task<Message> {
        if self.saving {
            return Task::none();
        }
        let Some(Panel::Tags(editor)) = &self.panel else { return Task::none() };
        let Some(original) = &editor.original else { return Task::none() };
        let changes: Vec<(Field, String)> =
            Field::ALL.into_iter().enumerate().filter(|(i, _)| editor.fields[*i].trim() != original[*i].trim()).map(|(i, f)| (f, editor.fields[i].trim().to_string())).collect();
        let picture = editor.picture.trim();
        let cover = if editor.remove {
            Cover::Remove
        } else if picture.is_empty() {
            Cover::Keep
        } else {
            Cover::Set(expand_tilde(picture))
        };
        if changes.is_empty() && cover == Cover::Keep {
            self.notice = Some("Nothing was changed.".to_string());
            return Task::none();
        }
        let (seq, path) = (self.info_seq, editor.path.clone());
        self.saving = true;
        app_task(async move { Msg::Saved(seq, blocking(move || write_tags(&path, &changes, &cover)).await) })
    }

    /// The statistics lines under their heading.
    pub(super) fn stats_card(&self) -> Element<'_, Message> {
        let rows = self.stat_rows();
        let mut card = column::with_capacity(rows.len() + 2).spacing(2).push(text::heading("Statistics"));
        if rows.is_empty() {
            card = card.push(text::caption("Nothing to show until something is playing."));
        }
        for (label, value) in rows {
            card = card.push(row::with_capacity(2).spacing(8).push(text::caption(label).width(Length::Fixed(190.0))).push(text::caption(value)));
        }
        lapin_ux_ui::a11y::group("Statistics", card)
    }

    /// The statistics card laid over the picture, light on a dark backing.
    pub(super) fn stats_overlay(&self) -> Element<'_, Message> {
        let card = container(self.stats_card()).padding(10).class(theme::Container::custom(|_| cosmic::iced::widget::container::Style {
            text_color: Some(cosmic::iced::Color::WHITE),
            icon_color: Some(cosmic::iced::Color::WHITE),
            background: Some(cosmic::iced::Color::from_rgba(0.0, 0.0, 0.0, 0.72).into()),
            border: cosmic::iced::Border { radius: 8.0.into(), ..Default::default() },
            ..Default::default()
        }));
        container(card).padding(12).into()
    }

    /// Properties or the tag editor, under the transport bar.
    pub(super) fn info_panel(&self) -> Option<Element<'_, Message>> {
        let panel = self.panel.as_ref()?;
        let (name, title) = match panel {
            Panel::Properties { title, .. } => ("Properties", clean(title)),
            Panel::Tags(editor) => ("Tags and cover art", editor.path.file_name().map(|n| clean(&n.to_string_lossy())).unwrap_or_default()),
        };
        let header = row::with_capacity(3)
            .spacing(12)
            .align_y(Alignment::Center)
            .push(text::heading(format!("{name}: {title}")))
            .push(widget::space::horizontal())
            .push(button::text("Close").on_press(Message::Info(Msg::Close)));
        fn line<'a>(label: String, value: Element<'a, Message>) -> Element<'a, Message> {
            row::with_capacity(2).spacing(8).align_y(Alignment::Center).push(text::body(label).width(Length::Fixed(220.0))).push(value).into()
        }
        let mut body = column::with_capacity(16).spacing(6);
        match panel {
            Panel::Properties { rows, loading, .. } => {
                if *loading {
                    body = body.push(text::body("Reading the file..."));
                }
                for (key, value) in rows {
                    body = body.push(line(key.clone(), text::body(value.clone()).width(Length::Fill).into()));
                }
            }
            Panel::Tags(editor) if editor.original.is_none() => body = body.push(text::body("Reading the file...")),
            Panel::Tags(editor) => {
                for (i, field) in Field::ALL.into_iter().enumerate() {
                    let input = text_input::text_input(field.label(), &editor.fields[i]).on_input(move |v| Message::Info(Msg::Field(field, v))).width(Length::Fill);
                    body = body.push(line(field.label().to_string(), input.into()));
                }
                if COVERS.contains(&extension(&editor.path).as_str()) {
                    if editor.remove {
                        let keep = button::text("Keep it").on_press(Message::Info(Msg::RemoveCover(false)));
                        body = body.push(line("Cover".to_string(), row::with_capacity(2).spacing(8).align_y(Alignment::Center).push(text::body("The cover picture will be removed.")).push(keep).into()));
                    } else {
                        let input = text_input::text_input("Picture file", &editor.picture).on_input(|v| Message::Info(Msg::Picture(v))).width(Length::Fill);
                        let choose = button::standard("Choose...").on_press(Message::Info(Msg::ChooseCover));
                        let remove = button::text("Remove cover").on_press(Message::Info(Msg::RemoveCover(true)));
                        body = body.push(line("New cover picture".to_string(), row::with_capacity(3).spacing(8).align_y(Alignment::Center).push(input).push(choose).push(remove).into()));
                    }
                    body = body.push(text::caption("A picture file in the same folder is still shown instead of the one inside the file."));
                }
                let save = button::suggested(if self.saving { "Saving..." } else { "Save" }).on_press_maybe((!self.saving).then_some(Message::Info(Msg::Save)));
                body = body.push(save);
            }
        }
        let content = column::with_capacity(2)
            .spacing(8)
            .push(header)
            .push(container(scrollable(container(body).padding([0, 12, 0, 0]))).max_height(260.0));
        Some(container(lapin_ux_ui::a11y::group(name, content)).padding([8, 16]).width(Length::Fill).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_statistic_is_asked_of_both_players() {
        for (name, _) in STATS {
            assert!(engine::observes(name), "{name} is not observed by the music player");
            assert!(video::observes(name), "{name} is not observed by the video player");
            let events = engine::property(name, &json!("1"));
            assert!(matches!(events.as_slice(), [engine::Event::Stat(n, _)] if n == name), "{name}");
        }
    }

    #[test]
    fn statistics_read_well() {
        assert_eq!(stat_text(&json!(1920)), "1920");
        assert_eq!(stat_text(&json!(23.976023)), "23.976");
        assert_eq!(stat_text(&json!("h264\n")), "h264");
        assert_eq!(stat_text(&Value::Null), "");
        assert_eq!(stat_shown("video-bitrate", "2500400"), "2500 kb/s");
        assert_eq!(stat_shown("audio-params/samplerate", "48000"), "48000 Hz");
        assert_eq!(stat_shown("container-fps", "25.000"), "25");
        assert_eq!(stat_shown("video-codec", "h264"), "h264");
        assert_eq!(size_text(900), "900 bytes");
        assert_eq!(size_text(1536), "1.5 KB");
        assert_eq!(size_text(3 * 1024 * 1024), "3.0 MB");
    }

    #[test]
    fn properties_describe_each_stream_and_tag() {
        let json = json!({
            "format": {"format_long_name": "QuickTime / MOV", "duration": "65.2", "bit_rate": "1000000", "tags": {"TITLE": "Walk", "major_brand": "isom"}},
            "streams": [
                {"codec_type": "video", "codec_name": "h264", "width": 640, "height": 360, "avg_frame_rate": "30000/1001"},
                {"codec_type": "audio", "codec_name": "aac", "channels": 2, "sample_rate": "48000", "tags": {"language": "eng"}},
                {"codec_type": "audio", "codec_name": "ac3"},
                {"codec_type": "video", "codec_name": "mjpeg", "avg_frame_rate": "0/0", "disposition": {"attached_pic": 1}},
            ],
        });
        let rows = properties(Path::new("/v/a.mp4"), 2048, &json);
        let get = |k: &str| rows.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
        assert_eq!(get("File name"), Some("a.mp4"));
        assert_eq!(get("Size"), Some("2.0 KB"));
        assert_eq!(get("Length"), Some("1:05"));
        assert_eq!(get("Video size"), Some("640 x 360"));
        assert_eq!(get("Video frame rate"), Some("29.97"));
        assert_eq!(get("Audio 1 sample rate"), Some("48000 Hz"));
        assert_eq!(get("Audio 1 language"), Some("eng"));
        assert_eq!(get("Audio 2 codec"), Some("ac3"));
        assert_eq!(get("Cover picture codec"), Some("mjpeg"));
        assert_eq!(get("Cover picture frame rate"), None);
        assert_eq!(get("Tag: title"), Some("Walk"));
        assert_eq!(get("Tag: major_brand"), None);
    }

    /// A folder of its own for a test that writes files, or None without ffmpeg.
    fn media_dir(name: &str) -> Option<PathBuf> {
        let found = Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success());
        if !found {
            eprintln!("skipped: ffmpeg is not installed");
            return None;
        }
        let dir = std::env::temp_dir().join(format!("lapin-mp-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Some(dir)
    }

    fn make(args: &[&str], out: &Path) -> bool {
        Command::new("ffmpeg").args(["-v", "error", "-y", "-nostdin"]).args(args).arg(out).status().is_ok_and(|s| s.success())
    }

    const TONE: [&str; 4] = ["-f", "lavfi", "-i", "sine=duration=1"];

    fn value<'a>(fields: &'a Fields, field: Field) -> &'a str {
        &fields[Field::ALL.iter().position(|f| *f == field).unwrap()]
    }

    #[test]
    fn tags_are_written_and_the_sound_stays_the_same() {
        let Some(dir) = media_dir("tags") else { return };
        let mut tried = 0;
        for ext in EDITABLE {
            let file = dir.join(format!("a.{ext}"));
            let mut args = TONE.to_vec();
            args.extend(["-metadata", "title=Old", "-metadata", "genre=Jazz", "-metadata", "composer=Someone"]);
            if !make(&args, &file) {
                eprintln!("skipped {ext}: this ffmpeg cannot make it");
                continue;
            }
            tried += 1;
            let sound = audio_hash(&file).unwrap();
            let changes = [(Field::Title, "New = title; 'quoted'".to_string()), (Field::Artist, "Ünï".to_string()), (Field::Genre, String::new())];
            write_tags(&file, &changes, &Cover::Keep).unwrap_or_else(|why| panic!("{ext}: {why}"));
            let now = read_fields(&file).unwrap();
            assert_eq!(value(&now, Field::Title), "New = title; 'quoted'", "{ext}");
            assert_eq!(value(&now, Field::Artist), "Ünï", "{ext}");
            assert_eq!(value(&now, Field::Genre), "", "{ext}");
            assert_eq!(value(&now, Field::Composer), "Someone", "{ext}");
            assert_eq!(audio_hash(&file).unwrap(), sound, "{ext}");
        }
        assert!(tried > 0);
        let left = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".lapin-tags-")).count();
        assert_eq!(left, 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_cover_is_added_replaced_and_removed() {
        let Some(dir) = media_dir("cover") else { return };
        let (jpg, png) = (dir.join("one.jpg"), dir.join("two.png"));
        assert!(make(&["-f", "lavfi", "-i", "color=c=red:s=32x32", "-frames:v", "1"], &jpg));
        assert!(make(&["-f", "lavfi", "-i", "color=c=blue:s=48x48", "-frames:v", "1"], &png));
        let mut tried = 0;
        for ext in COVERS {
            let file = dir.join(format!("a.{ext}"));
            let mut args = TONE.to_vec();
            args.extend(["-metadata", "title=Song"]);
            if !make(&args, &file) {
                eprintln!("skipped {ext}: this ffmpeg cannot make it");
                continue;
            }
            tried += 1;
            let sound = audio_hash(&file).unwrap();
            let width = |file: &Path| probe_json(file).unwrap()["streams"].as_array().unwrap().iter().find(|s| is_picture(s)).and_then(|s| s["width"].as_u64());
            for (cover, expect) in [(Cover::Set(jpg.clone()), Some(32)), (Cover::Set(png.clone()), Some(48))] {
                write_tags(&file, &[], &cover).unwrap_or_else(|why| panic!("{ext}: {why}"));
                assert_eq!(width(&file), expect, "{ext}");
            }
            // changing a tag keeps the picture
            write_tags(&file, &[(Field::Album, "Kept".to_string())], &Cover::Keep).unwrap_or_else(|why| panic!("{ext}: {why}"));
            assert_eq!(width(&file), Some(48), "{ext}");
            write_tags(&file, &[], &Cover::Remove).unwrap_or_else(|why| panic!("{ext}: {why}"));
            assert_eq!(width(&file), None, "{ext}");
            assert_eq!(value(&read_fields(&file).unwrap(), Field::Title), "Song", "{ext}");
            assert_eq!(audio_hash(&file).unwrap(), sound, "{ext}");
        }
        assert!(tried > 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_cannot_be_saved_safely_is_left_alone() {
        let Some(dir) = media_dir("refuse") else { return };
        let file = dir.join("a.flac");
        assert!(make(&TONE, &file));
        let title = [(Field::Title, "New".to_string())];
        let before = std::fs::read(&file).unwrap();

        let fake = dir.join("fake.jpg");
        std::fs::write(&fake, "ffconcat version 1.0\n").unwrap();
        assert!(write_tags(&file, &title, &Cover::Set(fake)).unwrap_err().contains("JPEG or PNG"));

        let linked = dir.join("b.flac");
        std::fs::hard_link(&file, &linked).unwrap();
        assert!(write_tags(&file, &title, &Cover::Keep).unwrap_err().contains("hard link"));
        std::fs::remove_file(&linked).unwrap();

        let mut readonly = std::fs::metadata(&file).unwrap().permissions();
        readonly.set_readonly(true);
        std::fs::set_permissions(&file, readonly).unwrap();
        assert!(write_tags(&file, &title, &Cover::Keep).unwrap_err().contains("read only"));
        assert_eq!(std::fs::read(&file).unwrap(), before);

        let other = dir.join("a.wav");
        assert!(make(&TONE, &other));
        assert!(write_tags(&other, &title, &Cover::Keep).is_err());

        let broken = dir.join("broken.mp3");
        std::fs::write(&broken, "not sound").unwrap();
        assert!(write_tags(&broken, &title, &Cover::Keep).is_err());
        assert_eq!(std::fs::read(&broken).unwrap(), b"not sound");
        let _ = std::fs::remove_dir_all(dir);
    }
}
