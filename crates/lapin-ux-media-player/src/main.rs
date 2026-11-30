// SPDX-License-Identifier: GPL-3.0-only
//! Lapin Media Player (#222): music library, radio and video, on an mpv engine.
//! It follows the light or dark choice of the session like every other Lapin
//! window. Nothing is fetched from the network until the user plays an
//! address or a station they added themselves.

mod catalog;
mod engine;
mod info;
mod library;
mod menus;
mod mpris;
mod pages;
mod pick;
mod playlists;
mod settings;
mod tags;
mod video;

use std::path::{Path, PathBuf};

use cosmic::app::{Settings, Task};
use cosmic::iced::{Alignment, Length, Point, Size, Subscription};
use cosmic::widget::{self, button, column, container, icon, row, scrollable, slider, text, text_input};
use cosmic::{ApplicationExt, Core, Element, theme};
use serde_json::json;

use menus::{Menu, MenuId};

use library::{Kind, Station, Track};

const APP_ID: &str = "dev.lapinux.MediaPlayer";
const STALE_SUBTITLE: &str = "Another file started playing, so that subtitle file was not added.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    ListenNow,
    Genres,
    Years,
    Composers,
    Folders,
    RecentlyAdded,
    Artists,
    Albums,
    Songs,
    Favourites,
    Videos,
    Radio,
    MadeForYou,
    /// Not in the library list: opened from the gear at the bottom of the sidebar.
    Settings,
}

impl Section {
    fn label(self) -> &'static str {
        match self {
            Section::ListenNow => "Listen Now",
            Section::Genres => "Genres",
            Section::Years => "Years",
            Section::Composers => "Composers",
            Section::Folders => "Folders",
            Section::RecentlyAdded => "Recently Added",
            Section::Artists => "Artists",
            Section::Albums => "Albums",
            Section::Songs => "Songs",
            Section::Favourites => "Favourite Songs",
            Section::Videos => "Videos",
            Section::Radio => "Radio",
            Section::MadeForYou => "Made for You",
            Section::Settings => "Settings",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Section::ListenNow => "media-playback-start-symbolic",
            Section::Genres => "folder-music-symbolic",
            Section::Years => "x-office-calendar-symbolic",
            Section::Composers => "avatar-default-symbolic",
            Section::Folders => "folder-symbolic",
            Section::RecentlyAdded => "document-open-recent-symbolic",
            Section::Artists => "avatar-default-symbolic",
            Section::Albums => "media-optical-symbolic",
            Section::Songs => "audio-x-generic-symbolic",
            Section::Favourites => "emblem-favorite-symbolic",
            Section::Videos => "video-x-generic-symbolic",
            Section::Radio => "network-wireless-symbolic",
            Section::MadeForYou => "starred-symbolic",
            Section::Settings => "preferences-system-symbolic",
        }
    }
}

/// Right-aligns a panel above the video control bar.
fn float_right(panel: Element<'_, Message>) -> widget::Container<'_, Message, cosmic::Theme> {
    container(panel).width(Length::Fill).align_x(Alignment::End).padding([0, 8])
}

const TUNES: [video::Tune; 4] = [video::Tune::SubDelay, video::Tune::AudioDelay, video::Tune::SubScale, video::Tune::SubPos];

/// The panels that open above the video control bar, one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BarMenu {
    Audio,
    Subtitles,
    Video,
    Chapters,
    Speed,
    Adjust,
    Picture,
}

/// A panel row: what it is, and a button showing the choice that moves to the next one.
fn cycle_row<'a>(label: &'static str, value: String, msg: Message) -> Element<'a, Message> {
    row::with_capacity(2).spacing(4).align_y(Alignment::Center).push(text::body(label).width(Length::Fill)).push(button::text(value).on_press(msg)).into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Open,
    ImportPlaylist,
    ExportPlaylist,
    ImportStations,
    ExportStations,
    LibraryFolder,
    NewPlaylist,
    RenamePlaylist(u64),
    /// A subtitle file, for the playback it was asked during.
    Subtitles(u64),
    /// A time in what is playing.
    GoTo,
}

impl Ask {
    fn label(self) -> &'static str {
        match self {
            Ask::Open => "Web address or file path to play",
            Ask::ImportPlaylist => "Playlist file (.m3u, .m3u8, .pls)",
            Ask::ExportPlaylist => "Save the queue as (.m3u)",
            Ask::ImportStations => "Stations file (.m3u or .json)",
            Ask::ExportStations => "Save stations as (.json or .m3u)",
            Ask::LibraryFolder => "Folder to add to the library",
            Ask::Subtitles(_) => "Subtitle file (.srt, .ass, .vtt, .sub)",
            Ask::NewPlaylist => "Name of the new playlist",
            Ask::RenamePlaylist(_) => "New name for the playlist",
            Ask::GoTo => "Time to go to, such as 1:23 or 83",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Prompt(Ask),
    /// A file dialog from the desktop portal.
    Pick(pick::Job),
    Quit,
    AddStation,
    PlayPause,
    Stop,
    Next,
    Prev,
    ToggleQueue,
    ToggleDevices,
    ToggleMini,
    Show(Section),
    Back10,
    Fwd10,
    Faster,
    Slower,
    NormalSpeed,
    VolUp,
    VolDown,
    Mute,
    ClearQueue,
    Fullscreen,
    About,
    Back60,
    Fwd60,
    NowPlaying,
    ToggleSidebar,
    ShowInFolder,
    Minimise,
    Maximise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repeat {
    Off,
    All,
    One,
}

#[derive(Debug, Clone)]
struct Item {
    title: String,
    artist: String,
    target: String,
    /// An address on the network, not a file. Never recorded in the play counts.
    stream: bool,
    #[allow(dead_code)]
    kind: Kind,
}

impl Item {
    fn new(title: String, artist: String, target: String, kind: Kind) -> Item {
        let stream = target.contains("://");
        Item { title, artist, target, stream, kind }
    }
}

impl From<&Track> for Item {
    fn from(t: &Track) -> Self {
        Item::new(t.title.clone(), t.artist.clone(), t.path.to_string_lossy().into_owned(), t.kind)
    }
}

/// Decode `%20` style escapes in a `file://` address.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = ((b[i + 1] as char).to_digit(16), (b[i + 2] as char).to_digit(16)) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A command line argument or typed address as something mpv can open:
/// `file://` addresses become decoded paths, everything else is kept.
fn open_target(arg: &str) -> String {
    match arg.strip_prefix("file://") {
        Some(rest) => {
            // file://localhost/path and file:///path both mean /path
            let rest = rest.strip_prefix("localhost").unwrap_or(rest);
            percent_decode(rest)
        }
        None => arg.to_string(),
    }
}

/// Expand a leading `~` or `~/` only, never `~name`.
fn expand_tilde(s: &str) -> PathBuf {
    if s == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(s));
    }
    if let Some(rest) = s.strip_prefix("~/") {
        if let Some(h) = dirs::home_dir() {
            return h.join(rest);
        }
    }
    PathBuf::from(s)
}

/// A local path made absolute so an exported playlist works from anywhere.
fn absolute_target(t: &str) -> String {
    if t.contains("://") {
        return t.to_string();
    }
    let p = Path::new(t);
    if p.is_absolute() {
        return t.to_string();
    }
    match std::env::current_dir() {
        Ok(d) => d.join(p).to_string_lossy().into_owned(),
        Err(_) => t.to_string(),
    }
}

#[derive(Debug, Default, Clone)]
struct Now {
    title: String,
    artist: String,
    album: String,
    stream_title: String,
    pos: f64,
    dur: f64,
    paused: bool,
    has_video: bool,
}

#[derive(Debug, Clone)]
enum Message {
    Engine(engine::Event),
    Video(video::Out),
    /// Properties, tags, cover art and statistics.
    Info(info::Msg),
    /// Mouse moved or a key was pressed over a playing video.
    Activity,
    ToggleFullscreen,
    LeaveFullscreen,
    /// Opens or closes one of the menus above the control bar.
    Bar(BarMenu),
    Tune(video::Tune, i8),
    /// Chooses a track; `None` turns audio-less choices off (subtitles).
    PickTrack(engine::TrackKind, Option<i64>),
    PickChapter(i64),
    SetSpeed(f64),
    /// Sets the start of the A-B loop, then its end, then clears it.
    AbLoop,
    SubColor(usize),
    CycleAspect,
    CycleEncoding,
    Rotate,
    /// Lowers (-1), raises (1) or resets (0) the colour control at this place in `video::COLOURS`.
    Colour(usize, i8),
    CycleScaling,
    /// One frame forward (true) or back; pauses the video.
    FrameStep(bool),
    /// Redraws the picture page so the control bar can hide by itself.
    Tick,
    Mpris(mpris::Cmd),
    SetDevice(String),
    Menu(MenuId),
    Do(Action),
    Show(Section),
    Search(String),
    Open(pages::Page),
    Back,
    PlayShuffled(std::sync::Arc<Vec<Item>>),
    /// Songs waiting for a playlist to be picked.
    AddToPlaylist(Vec<playlists::Song>),
    AddTo(u64),
    AddToNew,
    CancelAdd,
    NewPlaylist,
    RenamePlaylist(u64),
    AskDeletePlaylist(u64),
    DeletePlaylist(u64),
    KeepPlaylist,
    MoveSong(u64, usize, bool),
    RemoveSong(u64, usize),
    /// The list is shared, so building a row does not copy the whole queue.
    PlayList(std::sync::Arc<Vec<Item>>, usize),
    PlayStation(usize),
    PlayPause,
    Next,
    Prev,
    Shuffle,
    Repeat,
    SeekDrag(f32),
    SeekRelease,
    Volume(f32),
    /// The tracks found, and how many folders or files could not be read.
    Scanned(u64, Vec<Track>, usize),
    /// The same tracks with titles, artists and albums from the files' own tags.
    Tagged(u64, Vec<Track>),
    /// A small picture for each folder that has one: (folder, picture file).
    Covers(u64, Vec<(PathBuf, PathBuf)>),
    /// A switch on the Settings page.
    Toggle(Switch),
    RemoveFolder(usize),
    Rescan,
    ResetPlays,
    /// A file dialog answered: the job, and the chosen path or why it could not open.
    Picked(pick::Job, u64, pick::Picked),
    AskInput(String),
    AskSubmit,
    AskCancel,
    StationName(String),
    StationUrl(String),
    StationGenre(String),
    StationSave,
    StationDelete(usize),
    StationFavourite(usize),
    /// Star or unstar a song, by file path.
    ToggleFavourite(String),
    StationCancel,
    Shutdown,
    /// The size of the picture area.
    AreaSize(Size),
    /// The pointer moved over the picture.
    Pointer(Point),
    /// A menu entry was chosen: the menu closes, then the message is handled.
    Choose(Box<Message>),
    CloseMenu,
    SubMenu(Option<menus::Sub>),
    OpenSource(usize),
    PlayRecent(String),
    SelectAll,
    ClearSelection,
    PlayNext,
    PlayLater,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Switch {
    UseTags,
    ShowCovers,
    GpuVideo,
    Deinterlace,
}

struct App {
    core: Core,
    engine: Option<engine::Engine>,
    problem: Option<String>,
    notice: Option<String>,
    /// The last play could not be written down. Kept apart from `notice`,
    /// which clears as soon as the file loads.
    history_problem: Option<String>,
    tracks: Vec<Track>,
    scanning: bool,
    stations: Vec<Station>,
    section: Section,
    menu: Option<Menu>,
    /// Where the right-click menu opens.
    menu_at: Point,
    /// Where the pointer last was over the picture, and the size of that area.
    pointer: Point,
    area: Size,
    selection: Option<Vec<playlists::Song>>,
    hide_sidebar: bool,
    search: String,
    queue: Vec<Item>,
    index: Option<usize>,
    /// The item on an engine or held for one. Clearing the queue leaves it playing.
    playing: Option<Item>,
    /// Station being played, so the star and the stream title can follow it.
    station: Option<usize>,
    show_queue: bool,
    /// Properties or the tag editor, under the transport bar.
    panel: Option<info::Panel>,
    /// Tells a late answer for an earlier panel apart.
    info_seq: u64,
    /// Tags are being written.
    saving: bool,
    show_stats: bool,
    /// What each engine last reported for the statistics, by mpv property.
    stats_music: std::collections::BTreeMap<String, String>,
    stats_video: std::collections::BTreeMap<String, String>,
    /// The person closed the playlist beside the video list.
    hide_video_queue: bool,
    /// A library folder was added, so the next message handler looks again.
    scan_wanted: bool,
    /// Sound outputs mpv found: (name, description). `device` is the one in use.
    devices: Vec<(String, String)>,
    device: String,
    show_devices: bool,
    /// The remembered output, waiting for mpv to list it.
    pending_device: Option<String>,
    mini: bool,
    shuffle: bool,
    /// Pages opened on top of the section, newest last.
    pages: Vec<pages::Page>,
    /// The scanned files grouped into albums, artists and the Browse lists.
    catalog: catalog::Catalog,
    playlists: playlists::Playlists,
    /// The playlists file could not be read, so it is never written over.
    playlists_error: Option<String>,
    /// When each local file was last played, in seconds since 1970.
    played: std::collections::HashMap<String, u64>,
    adding: Option<Vec<playlists::Song>>,
    confirm_delete: Option<u64>,
    repeat: Repeat,
    now: Now,
    volume: f64,
    muted: bool,
    drag: Option<f32>,
    ask: Option<(Ask, String)>,
    /// Counts what has been played, so a late subtitle choice is not given to another video.
    playback: u64,
    /// Why videos open in their own window. Kept apart from the notices about single files.
    fallback: Option<String>,
    /// Name, address, genre of the station being added.
    new_station: Option<(String, String, String)>,
    about: bool,
    start: Vec<String>,
    /// Number of times each file was played, for Made for You.
    plays: std::collections::HashMap<String, u32>,
    /// Paths of the songs the user starred.
    favourites: std::collections::HashSet<String>,
    /// A load was sent and mpv has not said it started yet, so an end-of-file
    /// that arrives now belongs to the file being replaced.
    awaiting_start: bool,
    /// Set while the item on now is held for an engine that is still starting;
    /// the value says whether starting it counts as a play.
    waiting: Option<bool>,
    /// Files in a row that failed to play, so the queue stops instead of looping.
    fail_streak: usize,
    /// Last position mpv reported, to go back to when it refuses a seek.
    confirmed_pos: f64,
    /// stations.json exists but could not be read, so it is never overwritten.
    stations_error: bool,
    settings: settings::Settings,
    /// Album pictures, by the folder they belong to.
    covers: std::collections::HashMap<PathBuf, widget::image::Handle>,
    /// Which scan the answers belong to, so a slow older scan cannot replace a newer one.
    scan_id: u64,
    /// The video engine inside this window (libmpv). `None` until it starts, or
    /// when it could not, in which case videos open in mpv's own window.
    video: Option<engine::Engine>,
    /// The video engine could not start, so the old own-window path is used.
    video_failed: bool,
    /// The item being played is shown by the video engine, not the music one.
    video_on: bool,
    /// The queue from the command line starts once both engines have answered.
    begun: bool,
    /// Newest picture from the video engine.
    frame: Option<widget::image::Handle>,
    /// Size of the picture area in pixels, read by the video engine's thread.
    video_size: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Last mouse move or key press while a video plays, for the control bar.
    last_activity: std::time::Instant,
    fullscreen: bool,
    /// Audio, subtitle and video tracks of the playing video, and which menu is open.
    media_tracks: Vec<engine::Track>,
    bar_menu: Option<BarMenu>,
    /// Chapters (title, start) and the one playing; the ends of the A-B loop that are set.
    chapters: Vec<(String, f64)>,
    chapter: i64,
    loop_a: bool,
    loop_b: bool,
    /// Playback speed, the chosen subtitle colour (index into `video::SUB_COLORS`), and the Adjust panel values.
    speed: f64,
    sub_color: usize,
    /// Picture shape, subtitle text encoding (indexes into `video::ASPECTS` and `video::ENCODINGS`) and the user's turn in degrees.
    aspect: usize,
    encoding: usize,
    rotation: u16,
    /// The turns the decoded pictures and the file ask for, as the video engine reports them.
    frame_rotation: u16,
    track_rotation: u16,
    /// Colour controls, in the order of `video::COLOURS`.
    colours: [i16; 5],
    /// The picture filter the video engine was last given; `None` once it
    /// refused that one, so the next change sends it again.
    sent_filter: Option<String>,
    /// Tells the answers to successive filters apart.
    filter_seq: u64,
    tune: [f64; 4],
}

fn fmt_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn plays_path() -> PathBuf {
    engine::config_dir().join("plays.json")
}

fn device_path() -> PathBuf {
    engine::config_dir().join("output-device")
}

fn favourites_path() -> PathBuf {
    engine::config_dir().join("favourites.json")
}

fn playlists_path() -> PathBuf {
    engine::config_dir().join("playlists.json")
}

fn played_path() -> PathBuf {
    engine::config_dir().join("played.json")
}

/// Writes one of the play history files, making the folder first.
fn write_history<T: serde::Serialize>(path: &std::path::Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string(value)?)
}

/// Where a queue item goes while the two engines may still be starting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    Video,
    Music,
    /// Held until the engine it needs has started or failed.
    Wait,
}

/// Videos belong to the video engine. They go to the music process, which opens
/// mpv's own window, only once the video engine has failed. Music never waits.
fn route(video_file: bool, video_ready: bool, video_failed: bool, music_pending: bool) -> Route {
    if !video_file {
        Route::Music
    } else if video_ready {
        Route::Video
    } else if !video_failed || music_pending {
        Route::Wait
    } else {
        Route::Music
    }
}

fn pseudo_random(n: usize) -> usize {
    use std::time::{SystemTime, UNIX_EPOCH};
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos() as usize).unwrap_or(7);
    (t ^ (t >> 7)).wrapping_mul(2654435761) % n.max(1)
}

/// The tracks found, and how many folders or files could not be read.
fn run_scan(roots: Vec<PathBuf>) -> (Vec<Track>, usize) {
    let mut out: Vec<Track> = Vec::new();
    let mut skipped = 0;
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for d in roots {
        let (t, s) = library::scan_report(&d);
        // folders may overlap (Music inside a folder that was added too)
        for x in t {
            if seen.insert(x.path.clone()) {
                out.push(x);
            }
        }
        skipped += s;
    }
    (out, skipped)
}

impl App {
    fn play_index(&mut self, i: usize) {
        self.dispatch(i, true);
    }

    /// Starts item `i` of the queue on the engine it belongs to. `count` is false
    /// when the same play is started again on the other engine.
    fn dispatch(&mut self, i: usize, count: bool) {
        let Some(item) = self.queue.get(i).cloned() else { return };
        self.start_item(Some(i), item, count);
    }

    /// As `dispatch`, for an item that may have left the queue (`at` is then `None`).
    fn start_item(&mut self, at: Option<usize>, item: Item, count: bool) {
        // a newer choice replaces a held one
        if self.waiting.is_some() {
            self.finish_playback();
        }
        let route = route(item.kind == Kind::Video, self.video.is_some(), self.video_failed, self.music_pending());
        if route == Route::Wait {
            return self.hold(at, item, count);
        }
        let use_video = route == Route::Video;
        let Some(engine) = (if use_video { self.video.clone() } else { self.engine.clone() }) else {
            self.notice = Some(self.problem.clone().unwrap_or_else(|| "The player engine is still starting.".into()));
            return;
        };
        if use_video {
            // wherever the video was started from, show where its picture is
            self.show_section(Section::Videos);
        }
        if use_video != self.video_on {
            // the other engine stops, and its last events are ignored from here on
            if let Some(other) = if use_video { &self.engine } else { &self.video } {
                other.stop();
            }
            self.video_on = use_video;
            self.clear_media();
        }
        // the last picture is not this item's, even when the engine stays the same
        self.frame = None;
        self.playback += 1;
        self.index = at;
        self.playing = Some(item.clone());
        // A station keeps its star and stream title whichever way it was reached
        // (queue, next, previous); anything else is not a station.
        self.station = if item.stream { self.stations.iter().position(|s| s.url == item.target) } else { None };
        self.notice = None;
        self.now = Now { title: item.title.clone(), artist: item.artist.clone(), ..Default::default() };
        self.confirmed_pos = 0.0;
        self.awaiting_start = true;
        engine.load(&item.target);
        // Only files on this computer are counted; an address typed in or a
        // station is never written to disk.
        if count && !item.stream {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            self.played.insert(item.target.clone(), now);
            *self.plays.entry(item.target).or_insert(0) += 1;
            // the second file is written even when the first one fails
            let saved = write_history(&plays_path(), &self.plays).and(write_history(&played_path(), &self.played));
            self.history_problem = saved.err().map(|e| format!("Your play history could not be saved: {e}"));
        }
    }

    /// Takes a newer reading of the library. An open album page follows its
    /// files, whose album may go by another name or artist now.
    fn set_tracks(&mut self, tracks: Vec<Track>) {
        let catalog = catalog::Catalog::build(&tracks);
        for page in &mut self.pages {
            let pages::Page::Album(key) = page else { continue };
            let Some(old) = self.catalog.album(key) else { continue };
            let files: std::collections::HashSet<_> = old.tracks.iter().map(|&i| self.tracks[i].path.as_path()).collect();
            // the key stays only while it still names some of the same files
            if catalog.album(key).is_some_and(|a| a.tracks.iter().any(|&i| files.contains(tracks[i].path.as_path()))) {
                continue;
            }
            if let Some(new) = catalog.album_holding(&tracks, &files) {
                *key = new.key.clone();
            }
        }
        self.catalog = catalog;
        self.tracks = tracks;
    }

    /// The music process has neither started nor failed yet.
    fn music_pending(&self) -> bool {
        self.engine.is_none() && self.problem.is_none()
    }

    /// Keeps `item` as the one on now until the engine it needs has started.
    fn hold(&mut self, at: Option<usize>, item: Item, count: bool) {
        for e in [&self.engine, &self.video].into_iter().flatten() {
            e.stop();
        }
        self.finish_playback();
        self.index = at;
        self.station = None;
        self.now = Now { title: item.title.clone(), artist: item.artist.clone(), ..Default::default() };
        self.playing = Some(item);
        self.confirmed_pos = 0.0;
        self.awaiting_start = true;
        self.waiting = Some(count);
        let starting = if self.video_failed {
            "The player engine is still starting."
        } else {
            self.show_section(Section::Videos);
            "The video engine is starting."
        };
        self.notice = Some(starting.into());
    }

    /// Starts the held item once there is an engine, or none, for it to go to.
    fn resume(&mut self) {
        let (Some(count), Some(item)) = (self.waiting, self.playing.clone()) else { return };
        if route(item.kind == Kind::Video, self.video.is_some(), self.video_failed, self.music_pending()) != Route::Wait {
            self.start_item(self.index, item, count);
        }
    }

    fn play_list(&mut self, items: Vec<Item>, at: usize) {
        self.queue = items;
        self.fail_streak = 0;
        self.play_index(at);
        if self.video_on {
            self.show_section(Section::Videos);
        }
    }

    /// Nothing is playing any more: the picture goes and Videos shows the library again.
    fn finish_playback(&mut self) {
        self.playback += 1;
        self.index = None;
        self.playing = None;
        self.now = Now::default();
        self.video_on = false;
        self.frame = None;
        self.clear_media();
        if self.waiting.take().is_some() {
            self.notice = None;
        }
    }

    /// Move to another item. `ended` means the current one finished by itself;
    /// `failed` that it could not be played, which never repeats it.
    fn step(&mut self, forward: bool, ended: bool, failed: bool) {
        let n = self.queue.len();
        let Some(i) = self.index else {
            // the queue was cleared while this was playing
            if ended {
                self.finish_playback();
            }
            return;
        };
        if n == 0 {
            return;
        }
        if failed {
            self.fail_streak += 1;
            if self.fail_streak >= n {
                // every item failed in a row: stop, and leave the notice up
                self.finish_playback();
                return;
            }
        }
        if ended && !failed && self.repeat == Repeat::One {
            return self.play_index(i);
        }
        if self.station.is_some() && ended {
            return; // a station that ended dropped; the notice says so
        }
        let next = if self.shuffle && n > 1 {
            let mut j = pseudo_random(n);
            if j == i {
                j = (j + 1) % n;
            }
            Some(j)
        } else if forward {
            if i + 1 < n { Some(i + 1) } else if self.repeat == Repeat::All || !ended { Some(0) } else { None }
        } else if i > 0 {
            Some(i - 1)
        } else {
            Some(n - 1)
        };
        match next {
            Some(j) => {
                let keep = if failed { self.notice.clone() } else { None };
                self.play_index(j);
                if keep.is_some() {
                    self.notice = keep; // play_index clears it, the error should stay readable
                }
            }
            None => self.finish_playback(),
        }
    }

    fn engine_event(&mut self, e: engine::Event) {
        use engine::Event as E;
        match e {
            E::Ready(eng) => {
                eng.set("volume", json!(self.volume));
                eng.set("mute", json!(self.muted));
                // The saved output is applied only once mpv lists it (E::Devices);
                // if it is gone, mpv keeps its automatic choice.
                self.pending_device = std::fs::read_to_string(device_path()).ok().map(|d| d.trim().to_string()).filter(|d| !d.is_empty() && d != "auto");
                self.engine = Some(eng);
                self.problem = None;
                self.resume();
                self.start_queue();
            }
            E::Pause(p) => self.now.paused = p,
            E::Time(t) => {
                self.now.pos = t;
                self.confirmed_pos = t;
            }
            E::Started => {
                self.awaiting_start = false;
                self.reset_tune();
                self.clear_media();
            }
            E::Tracks(t) => self.media_tracks = t,
            E::Chapters(c) => self.chapters = c,
            E::Chapter(c) => self.chapter = c,
            E::LoopPoint(b, set) => {
                if b {
                    self.loop_b = set;
                } else {
                    self.loop_a = set;
                }
            }
            E::Rejected { id, why } => {
                if id == engine::SEEK_ID {
                    self.now.pos = self.confirmed_pos;
                    self.notice = Some(format!("The player did not accept that jump ({why})."));
                } else if id == engine::SUB_ID {
                    self.notice = Some(format!("That subtitle file could not be loaded ({why})."));
                } else if id >= engine::FILTER_ID {
                    // a late answer about an older filter says nothing about the newest one
                    if id == engine::FILTER_ID + self.filter_seq {
                        self.notice = Some(format!("That picture setting could not be applied ({why})."));
                        self.sent_filter = None;
                    }
                }
            }
            E::FrameRotation(degrees) => {
                self.frame_rotation = degrees;
                self.apply_filter();
            }
            E::TrackRotation(degrees) => {
                self.track_rotation = degrees;
                self.apply_filter();
            }
            E::Duration(d) => self.now.dur = d,
            E::Volume(v) => self.volume = v,
            E::Mute(m) => self.muted = m,
            E::Speed(v) => self.speed = v,
            E::Devices(d) => {
                if let Some(want) = self.pending_device.take() {
                    if d.iter().any(|(n, _)| *n == want) {
                        for eng in [&self.engine, &self.video].into_iter().flatten() {
                            eng.set("audio-device", json!(want));
                        }
                        self.device = want;
                    }
                }
                self.devices = d;
            }
            E::Device(d) => self.device = d,
            // kept by `handle`, which knows which engine sent it
            E::Stat(..) => {}
            E::Title(t) => {
                if !t.is_empty() && (self.now.title.is_empty() || self.station.is_some()) {
                    self.now.title = t;
                }
            }
            E::Artist(a) => {
                if !a.is_empty() || self.station.is_none() {
                    self.now.artist = if a.is_empty() { self.now.artist.clone() } else { a };
                }
            }
            E::Album(a) => self.now.album = a,
            E::StreamTitle(t) => self.now.stream_title = t,
            E::HasVideo(v) => {
                if v && !self.now.has_video {
                    self.hide_video_queue = false;
                }
                self.now.has_video = v;
            }
            E::Loaded => {
                self.awaiting_start = false;
                self.notice = None;
                self.fail_streak = 0;
            }
            // The end of the file that was just replaced, not of the new one.
            E::Ended { .. } if self.awaiting_start => {}
            E::Ended { error: Some(why) } => {
                self.notice = Some(match self.station {
                    Some(i) => format!("{} could not be played ({why}). Check the address in Radio.", self.stations.get(i).map(|s| s.name.as_str()).unwrap_or("The station")),
                    None => format!("{} could not be played ({why}).", self.now.title),
                });
                if self.station.is_none() {
                    self.step(true, true, true);
                }
            }
            E::Ended { error: None } => self.step(true, true, false),
            E::Failed(why) => {
                self.engine = None;
                self.stats_music.clear();
                self.problem = Some(why);
                self.resume();
                self.start_queue();
            }
        }
    }

    /// The engine that plays what is on now: the video one while a video is shown.
    fn active(&self) -> Option<engine::Engine> {
        // a held item is on no engine yet
        if self.waiting.is_some() {
            return None;
        }
        if self.video_on { self.video.clone() } else { self.engine.clone() }
    }

    /// Plays what was given on the command line, once each engine has either
    /// started or given up, so a video file named at launch lands in the right
    /// one, and still plays when only the other engine could not start.
    fn start_queue(&mut self) {
        if self.begun || self.music_pending() || (self.video.is_none() && !self.video_failed) {
            return;
        }
        self.begun = true;
        for target in std::mem::take(&mut self.start) {
            let p = Path::new(&target);
            let item = Item::new(p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(target.clone()), String::new(), target.clone(), library::kind_of(p).unwrap_or(Kind::Audio));
            self.queue.push(item);
        }
        // something already on, even if it has left the queue, is not replaced
        if !self.queue.is_empty() && self.playing.is_none() {
            self.play_index(0);
        }
    }

    /// Something from the video engine.
    fn video_out(&mut self, out: video::Out) {
        use engine::Event as E;
        match out {
            video::Out::Event(E::Ready(eng)) => {
                eng.set("volume", json!(self.volume));
                eng.set("mute", json!(self.muted));
                if !self.device.is_empty() {
                    eng.set("audio-device", json!(self.device));
                }
                self.video = Some(eng);
                self.video_failed = false;
                self.fallback = None;
                // a new engine knows nothing of the turn or filter the last one had
                self.frame_rotation = 0;
                self.track_rotation = 0;
                self.sent_filter = Some(String::new());
                self.apply_picture_settings();
                self.resume();
                self.start_queue();
            }
            video::Out::Event(E::Failed(why)) => self.video_gone(&why),
            video::Out::Unavailable(why) => self.video_gone(&why),
            video::Out::Event(e) => {
                // the turn is followed even when nothing plays, so the next file cannot inherit a stale one,
                // and a refused filter is reported even when it was sent between files
                if self.video_on || matches!(e, E::FrameRotation(_) | E::TrackRotation(_)) || matches!(e, E::Rejected { id, .. } if id >= engine::FILTER_ID) {
                    self.engine_event(e);
                }
            }
            video::Out::Frame(h, _ticket) => {
                // until the new file starts, a picture on its way belongs to the one before
                if self.video_on && !self.awaiting_start {
                    self.frame = Some(h);
                }
            }
        }
    }

    /// The video engine could not start or stopped: videos open in mpv's own window.
    fn video_gone(&mut self, why: &str) {
        self.video = None;
        self.stats_video.clear();
        self.video_failed = true;
        let interrupted = if self.video_on { self.playing.take() } else { None };
        let at = self.index;
        if self.video_on {
            self.finish_playback();
        }
        self.fallback = Some(format!("Video cannot be shown inside this window ({why}). Videos open in their own window instead."));
        match interrupted {
            // the same play, started again from the beginning in mpv's own window
            Some(item) => self.start_item(at, item, false),
            None => self.resume(),
        }
        self.start_queue();
    }

    fn set_fullscreen(&mut self, on: bool) -> Task<Message> {
        let on = on && self.video_on;
        if self.fullscreen == on {
            return Task::none();
        }
        self.fullscreen = on;
        self.last_activity = std::time::Instant::now();
        match self.core.main_window_id() {
            Some(id) => cosmic::iced::window::set_mode(id, if on { cosmic::iced::window::Mode::Fullscreen } else { cosmic::iced::window::Mode::Windowed }),
            None => Task::none(),
        }
    }

    fn do_action(&mut self, a: Action) -> Task<Message> {
        let eng = self.active();
        let send = |f: &dyn Fn(&engine::Engine)| {
            if let Some(e) = &eng {
                f(e)
            }
        };
        match a {
            Action::Prompt(k) => self.ask = Some((k, String::new())),
            Action::Pick(job) => {
                let playback = self.playback;
                return Task::future(async move { cosmic::Action::App(Message::Picked(job, playback, pick::pick(job).await)) });
            }
            Action::Quit => {
                return cosmic::iced::exit();
            }
            Action::AddStation => {
                self.show_section(Section::Radio);
                self.new_station = Some(Default::default());
            }
            Action::PlayPause => {
                // Same as the button in the bar: with a queue and nothing
                // playing it starts the first item, otherwise it pauses or resumes.
                if self.playing.is_none() && !self.queue.is_empty() {
                    self.fail_streak = 0;
                    self.play_index(0);
                } else {
                    send(&|e| e.toggle("pause"));
                }
            }
            Action::Stop => {
                send(&|e| e.stop());
                self.awaiting_start = false;
                self.station = None;
                self.finish_playback();
            }
            Action::Next => {
                self.fail_streak = 0;
                self.step(true, false, false)
            }
            Action::Prev => {
                if self.now.pos > 3.0 {
                    send(&|e| e.seek_to(0.0));
                } else {
                    self.fail_streak = 0;
                    self.step(false, false, false)
                }
            }
            Action::ToggleQueue => {
                if self.show_queue {
                    self.show_queue = false;
                    self.hide_video_queue = true;
                } else if self.inline_queue() {
                    self.hide_video_queue = true;
                } else {
                    self.show_queue = true;
                    self.hide_video_queue = false;
                }
            }
            Action::ToggleDevices => self.show_devices = !self.show_devices,
            Action::ToggleMini => {
                self.mini = !self.mini;
                if let Some(id) = self.core.main_window_id() {
                    let size = if self.mini { Size::new(760.0, 150.0) } else { Size::new(1100.0, 720.0) };
                    return cosmic::iced::window::resize(id, size);
                }
            }
            Action::Show(s) => self.show_section(s),
            Action::Back10 => send(&|e| e.seek_by(-10.0)),
            Action::Back60 => send(&|e| e.seek_by(-60.0)),
            Action::Fwd60 => send(&|e| e.seek_by(60.0)),
            Action::Fwd10 => send(&|e| e.seek_by(10.0)),
            Action::Faster => send(&|e| e.command(vec![json!("multiply"), json!("speed"), json!(1.1)])),
            Action::Slower => send(&|e| e.command(vec![json!("multiply"), json!("speed"), json!(1.0 / 1.1)])),
            Action::NormalSpeed => send(&|e| e.set("speed", json!(1.0))),
            Action::VolUp => self.set_volume((self.volume + 5.0).min(130.0)),
            Action::VolDown => self.set_volume((self.volume - 5.0).max(0.0)),
            Action::Mute => {
                // both engines, so what is muted stays muted when playback moves between them
                self.muted = !self.muted;
                for e in [&self.engine, &self.video].into_iter().flatten() {
                    e.set("mute", json!(self.muted));
                }
            }
            Action::ClearQueue => {
                if self.waiting.is_some() {
                    self.finish_playback();
                }
                self.queue.clear();
                self.index = None;
            }
            Action::Fullscreen => {
                if self.video_on {
                    return self.set_fullscreen(!self.fullscreen);
                }
                send(&|e| e.toggle("fullscreen"))
            }
            Action::About => self.about = !self.about,
            Action::NowPlaying => {
                if self.video_on {
                    self.show_section(Section::Videos);
                } else {
                    self.show_queue = true;
                    self.hide_video_queue = false;
                }
            }
            Action::ToggleSidebar => self.hide_sidebar = !self.hide_sidebar,
            Action::ShowInFolder => {
                if let Some(path) = self.local_file() {
                    return cosmic::iced::Task::future(menus::show_in_folder(path)).discard();
                }
            }
            Action::Minimise => {
                if let Some(id) = self.core.main_window_id() {
                    return cosmic::iced::window::minimize(id, true);
                }
            }
            Action::Maximise => {
                if let Some(id) = self.core.main_window_id() {
                    return cosmic::iced::window::toggle_maximize(id);
                }
            }
        }
        Task::none()
    }

    /// The lines shown under the transport bar.
    fn messages(&self) -> impl Iterator<Item = &String> {
        self.problem.as_ref().or(self.notice.as_ref()).into_iter().chain(self.fallback.as_ref()).chain(self.history_problem.as_ref())
    }

    /// Whether the playlist opens beside the video list while a video plays.
    fn inline_queue(&self) -> bool {
        self.pages.is_empty() && self.section == Section::Videos && self.now.has_video && !self.show_queue && !self.hide_video_queue && !self.queue.is_empty()
    }

    fn set_volume(&mut self, v: f64) {
        self.volume = v;
        for e in [&self.engine, &self.video].into_iter().flatten() {
            e.set("volume", json!(v));
        }
    }

    fn submit_ask(&mut self) {
        let Some((kind, value)) = self.ask.take() else { return };
        self.apply_ask(kind, value.trim().to_string());
    }

    /// A file dialog answered. A dialog that could not open (no portal) falls
    /// back to typing the path, so nothing is lost.
    /// Looks through the library folders again. Titles and pictures follow once
    /// the files are listed, so the lists show up first.
    fn start_scan(&mut self) -> Task<Message> {
        self.scan_id += 1;
        self.scanning = true;
        let id = self.scan_id;
        let roots = self.settings.roots();
        Task::future(async move {
            let (found, skipped) = tokio::task::spawn_blocking(move || run_scan(roots)).await.unwrap_or_default();
            cosmic::Action::App(Message::Scanned(id, found, skipped))
        })
    }

    /// Titles and pictures for the files just listed, in the background.
    fn enrich(&self, tracks: &[Track]) -> Task<Message> {
        let id = self.scan_id;
        let mut jobs = Vec::new();
        if self.settings.use_tags {
            let t = tracks.to_vec();
            jobs.push(Task::future(async move {
                let tagged = tokio::task::spawn_blocking(move || tags::apply(t)).await;
                match tagged {
                    Ok(v) => cosmic::Action::App(Message::Tagged(id, v)),
                    Err(_) => cosmic::Action::App(Message::Tagged(id, Vec::new())),
                }
            }));
        }
        if self.settings.show_covers {
            let t = tracks.to_vec();
            jobs.push(Task::future(async move {
                let found = tokio::task::spawn_blocking(move || tags::covers(&t)).await.unwrap_or_default();
                cosmic::Action::App(Message::Covers(id, found))
            }));
        }
        Task::batch(jobs)
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            tracing::warn!("could not save settings: {e}");
            self.notice = Some("The settings could not be saved, so they will be back as they were next time.".into());
        }
    }

    fn add_library_folder(&mut self, dir: &str) {
        if !Path::new(dir).is_dir() {
            self.notice = Some(format!("{dir} is not a folder."));
            return;
        }
        if self.settings.add_folder(dir) {
            self.save_settings();
            self.scan_wanted = true;
        } else {
            self.notice = Some("That folder is already in the library.".into());
        }
    }

    fn picked(&mut self, job: pick::Job, playback: u64, r: pick::Picked) {
        use pick::Job;
        if matches!(job, Job::Subtitles) && playback != self.playback {
            if !matches!(r, Ok(None)) {
                self.notice = Some(STALE_SUBTITLE.into());
            }
            return;
        }
        let kind = match job {
            Job::LibraryFolder => {
                match r {
                    Ok(Some(dir)) => self.add_library_folder(&dir),
                    Ok(None) => {}
                    Err(why) => {
                        tracing::warn!("file dialog unavailable: {why}");
                        self.notice = Some("The file dialog could not open, so type the path instead.".into());
                        self.ask = Some((Ask::LibraryFolder, String::new()));
                    }
                }
                return;
            }
            Job::File | Job::Folder => Ask::Open,
            Job::Playlist => Ask::ImportPlaylist,
            Job::Stations => Ask::ImportStations,
            Job::SavePlaylist => Ask::ExportPlaylist,
            Job::SaveStations => Ask::ExportStations,
            Job::Subtitles => Ask::Subtitles(playback),
            // the tag editor asks for its own picture
            Job::Cover => return,
        };
        match r {
            Ok(Some(path)) => self.apply_ask(kind, path),
            Ok(None) => {}
            Err(why) => {
                tracing::warn!("file dialog unavailable: {why}");
                self.notice = Some("The file dialog could not open, so type the path instead.".into());
                self.ask = Some((kind, String::new()));
            }
        }
    }

    fn clear_media(&mut self) {
        self.media_tracks.clear();
        self.chapters.clear();
        self.chapter = -1;
        self.loop_a = false;
        self.loop_b = false;
        self.bar_menu = None;
    }

    /// Gives the video engine the turn and colour filter, when it differs from what it has.
    fn apply_filter(&mut self) {
        let Some(e) = &self.video else { return };
        let turn = video::picture_turn(video::file_turn(self.frame_rotation, self.track_rotation), self.rotation);
        let filter = video::picture_filter(turn, &self.colours);
        if self.sent_filter.as_ref() != Some(&filter) {
            self.filter_seq += 1;
            e.set_filter(&filter, self.filter_seq);
            self.sent_filter = Some(filter);
        }
    }

    /// The picture settings kept from one run to the next: deinterlacing and scaling.
    fn apply_picture_settings(&self) {
        let Some(e) = &self.video else { return };
        e.set("deinterlace", json!(if self.settings.deinterlace { "yes" } else { "no" }));
        let (_, zimg, scaler) = video::SCALINGS[video::scaling_index(&self.settings.scaling)];
        e.set("sws-allow-zimg", json!(zimg));
        e.set("sws-scaler", json!(scaler));
    }

    /// mpv keeps delays, subtitle size and filters from one file to the next; each new file starts from the defaults.
    fn reset_tune(&mut self) {
        if let Some(e) = self.video.clone() {
            if self.aspect != 0 {
                e.set("video-aspect-override", json!(video::ASPECTS[0].1));
            }
            if self.encoding != 0 {
                e.set("sub-codepage", json!(video::ENCODINGS[0].1));
            }
        }
        self.aspect = 0;
        self.encoding = 0;
        self.rotation = 0;
        self.colours = [0; 5];
        self.apply_filter();
        if self.sub_color != 0 {
            self.sub_color = 0;
            if let Some(e) = &self.video {
                e.set("sub-color", json!(video::SUB_COLORS[0].1));
            }
        }
        for (i, t) in TUNES.iter().enumerate() {
            if self.tune[i] != t.default_value() {
                self.tune[i] = t.default_value();
                if let Some(e) = &self.video {
                    e.set(t.property(), json!(t.default_value()));
                }
            }
        }
    }

    fn go_to(&mut self, typed: &str) {
        match (menus::parse_time(typed), self.active()) {
            (Some(at), Some(e)) => e.seek_to(at),
            (None, _) => self.notice = Some("That time could not be read. Type it like 1:23 or 83.".into()),
            _ => {}
        }
    }

    fn apply_ask(&mut self, kind: Ask, value: String) {
        if value.is_empty() {
            return;
        }
        // names, not paths
        match kind {
            Ask::NewPlaylist => return self.create_playlist(&value),
            Ask::RenamePlaylist(id) => return self.rename_playlist(id, &value),
            Ask::GoTo => return self.go_to(&value),
            _ => {}
        }
        let path = expand_tilde(&open_target(&value));
        match kind {
            Ask::NewPlaylist | Ask::RenamePlaylist(_) | Ask::GoTo => {}
            Ask::LibraryFolder => self.add_library_folder(&path.to_string_lossy()),
            Ask::Subtitles(playback) if playback != self.playback => self.notice = Some(STALE_SUBTITLE.into()),
            Ask::Subtitles(_) => match (&self.video, path.is_file()) {
                (Some(e), true) => e.add_subtitle(&path.to_string_lossy()),
                (_, false) => self.notice = Some("That subtitle file was not found.".into()),
                _ => {}
            },
            Ask::Open => {
                if library::valid_stream_url(&value) {
                    self.station = None;
                    self.play_list(vec![Item::new(value.clone(), String::new(), value, Kind::Audio)], 0);
                } else if path.is_dir() {
                    let found = library::scan(&path);
                    if found.is_empty() {
                        self.notice = Some("No music or videos found in that folder.".into());
                    } else {
                        self.play_list(found.iter().map(Item::from).collect(), 0);
                    }
                } else if path.is_file() && path.to_str().is_none() {
                    self.notice = Some("That file name is not plain text, so the player cannot open it from here.".into());
                } else if path.is_file() {
                    let kind = library::kind_of(&path).unwrap_or(Kind::Audio);
                    let title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    self.play_list(vec![Item::new(title, String::new(), path.to_string_lossy().into_owned(), kind)], 0);
                } else {
                    self.notice = Some(format!("{value} was not found."));
                }
            }
            Ask::ImportPlaylist => match std::fs::read_to_string(&path) {
                Ok(text) => {
                    let base = path.parent().unwrap_or(Path::new("."));
                    let items: Vec<Item> = library::parse_playlist(&text, base)
                        .into_iter()
                        .map(|t| Item::new(Path::new(&t).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(t.clone()), String::new(), t.clone(), library::kind_of(Path::new(&t)).unwrap_or(Kind::Audio)))
                        .collect();
                    if items.is_empty() {
                        self.notice = Some("That playlist has nothing in it.".into());
                    } else {
                        self.show_queue = true;
                        self.play_list(items, 0);
                    }
                }
                Err(e) => self.notice = Some(format!("The playlist could not be read: {e}")),
            },
            Ask::ExportPlaylist => {
                // the file is always M3U, so a .pls name would hold the wrong contents
                let path = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pls")) { path.with_extension("m3u") } else { path };
                let list: Vec<(String, String)> = self.queue.iter().map(|i| (i.title.clone(), absolute_target(&i.target))).collect();
                self.notice = Some(match library::write_m3u(&list) {
                    Ok(text) => match std::fs::write(&path, text) {
                        Ok(()) => format!("Saved {}.", path.display()),
                        Err(e) => format!("The playlist could not be saved: {e}"),
                    },
                    Err(why) => format!("The playlist was not saved: {why}"),
                });
            }
            Ask::ImportStations => match std::fs::read_to_string(&path) {
                Ok(text) => {
                    let mut added = 0;
                    for s in library::import_stations(&text) {
                        if !self.stations.iter().any(|x| x.url == s.url) {
                            self.stations.push(s);
                            added += 1;
                        }
                    }
                    self.save_stations();
                    if self.notice.is_none() {
                        self.notice = Some(format!("Added {added} station{}.", if added == 1 { "" } else { "s" }));
                    }
                }
                Err(e) => self.notice = Some(format!("The stations file could not be read: {e}")),
            },
            Ask::ExportStations => {
                let body = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8")) {
                    library::write_m3u(&self.stations.iter().map(|s| (s.name.clone(), s.url.clone())).collect::<Vec<_>>())
                } else {
                    Ok(serde_json::to_string_pretty(&self.stations).unwrap_or_default())
                };
                self.notice = Some(match body {
                    Ok(body) => match std::fs::write(&path, body) {
                        Ok(()) => format!("Saved {}.", path.display()),
                        Err(e) => format!("The stations could not be saved: {e}"),
                    },
                    Err(why) => format!("The stations were not saved: {why}"),
                });
            }
        }
    }

    fn toggle_favourite(&mut self, path: String) {
        if !self.favourites.remove(&path) {
            self.favourites.insert(path);
        }
        if let Some(dir) = favourites_path().parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut sorted: Vec<&String> = self.favourites.iter().collect();
        sorted.sort();
        if let Err(e) = std::fs::write(favourites_path(), serde_json::to_string(&sorted).unwrap_or_default()) {
            self.notice = Some(format!("Your favourite songs could not be saved: {e}"));
        }
    }

    fn save_stations(&mut self) {
        if self.stations_error {
            // stations.json is there but could not be read: keep it as it is
            // instead of replacing it with an empty list.
            self.notice = Some("Your saved stations could not be read, so changes are not saved. Fix or move stations.json in the player's settings folder.".into());
            return;
        }
        if let Err(e) = library::save_stations(&self.stations) {
            self.notice = Some(format!("The stations could not be saved: {e}"));
        }
    }

    // ---- views ----

    fn transport(&self) -> Element<'_, Message> {
        let icon_btn = |name: &'static str, label: &'static str, msg: Message| button::icon(icon::from_name(name)).name(label).on_press(msg);
        let play_icon = if self.now.paused || self.playing.is_none() { "media-playback-start-symbolic" } else { "media-playback-pause-symbolic" };
        let left = row::with_capacity(5)
            .spacing(4)
            .align_y(Alignment::Center)
            .push(icon_btn("media-playlist-shuffle-symbolic", if self.shuffle { "Shuffle, on" } else { "Shuffle, off" }, Message::Shuffle).selected(self.shuffle))
            .push(icon_btn("media-skip-backward-symbolic", "Previous", Message::Prev))
            .push(icon_btn(play_icon, if self.now.paused { "Play" } else { "Pause" }, Message::PlayPause))
            .push(icon_btn("media-skip-forward-symbolic", "Next", Message::Next))
            .push(icon_btn(
                if self.repeat == Repeat::One { "media-playlist-repeat-song-symbolic" } else { "media-playlist-repeat-symbolic" },
                match self.repeat {
                    Repeat::Off => "Repeat, off",
                    Repeat::All => "Repeat all",
                    Repeat::One => "Repeat one",
                },
                Message::Repeat,
            ).selected(self.repeat != Repeat::Off));

        let title = if self.playing.is_some() || self.station.is_some() { self.now.title.as_str() } else { "Nothing playing" };
        let sub = if !self.now.stream_title.is_empty() {
            self.now.stream_title.clone()
        } else {
            [self.now.artist.as_str(), self.now.album.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" - ")
        };
        let shown = self.drag.map(f64::from).unwrap_or(if self.now.dur > 0.0 { self.now.pos / self.now.dur } else { 0.0 });
        let live = self.station.is_some() && self.now.dur <= 0.0;
        let mut centre = column::with_capacity(3).spacing(2).align_x(Alignment::Center).push(text::heading(title)).push(text::caption(sub));
        if !live {
            let seek = slider(0.0..=1.0f32, shown as f32, Message::SeekDrag)
                .name("Seek")
                .class(lapin_ux_ui::slider())
                .step(0.001f32)
                .on_release(Message::SeekRelease)
                .width(Length::Fill);
            centre = centre.push(
                row::with_capacity(3)
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .push(text::caption(fmt_time(shown * self.now.dur)))
                    .push(seek)
                    .push(text::caption(format!("-{}", fmt_time(self.now.dur - shown * self.now.dur)))),
            );
        } else {
            centre = centre.push(text::caption("Live"));
        }
        let mut card = row::with_capacity(3).spacing(12).align_y(Alignment::Center);
        card = card.push(container(icon::from_name("audio-x-generic-symbolic").size(40)).padding(8).class(theme::Container::Card));
        card = card.push(centre.width(Length::Fill));
        if let Some(i) = self.station {
            let fav = self.stations.get(i).is_some_and(|s| s.favourite);
            card = card.push(icon_btn(if fav { "starred-symbolic" } else { "non-starred-symbolic" }, if fav { "Remove from favourites" } else { "Add to favourites" }, Message::StationFavourite(i)));
        }
        if self.station.is_none() {
            if let Some(item) = &self.playing {
                let fav = self.favourites.contains(&item.target);
                card = card.push(icon_btn(if fav { "starred-symbolic" } else { "non-starred-symbolic" }, if fav { "Remove from favourites" } else { "Add to favourites" }, Message::ToggleFavourite(item.target.clone())));
            }
        }
        let volume = slider(0.0..=100.0f32, self.volume.min(100.0) as f32, Message::Volume).name("Volume").class(lapin_ux_ui::slider()).width(Length::Fixed(110.0));
        let vol_icon = if self.muted || self.volume <= 0.0 { "audio-volume-muted-symbolic" } else { "audio-volume-high-symbolic" };
        let mut right = row::with_capacity(5)
            .spacing(4)
            .align_y(Alignment::Center)
            .push(icon_btn(vol_icon, "Mute", Message::Do(Action::Mute)))
            .push(volume);
        // full screen shows only the picture and these controls, so there is no panel to open
        if !self.fullscreen {
            right = right
                .push(icon_btn("audio-speakers-symbolic", "Output device", Message::Do(Action::ToggleDevices)).selected(self.show_devices))
                .push(icon_btn("view-list-symbolic", "Queue", Message::Do(Action::ToggleQueue)).selected(self.show_queue || self.inline_queue()));
        }
        let bar = row::with_capacity(3).spacing(20).align_y(Alignment::Center).push(left).push(container(card).width(Length::FillPortion(3)).padding([6, 12]).class(theme::Container::Card)).push(right);
        container(lapin_ux_ui::a11y::group("Playback controls", bar)).padding([6, 12]).width(Length::Fill).into()
    }

    /// The section picked in the sidebar, when no page is open over it.
    fn section_view(&self) -> Element<'_, Message> {
        match self.section {
            Section::Videos => {
                if self.video_on {
                    // the picture, with the playlist beside it
                    let mut r = row::with_capacity(2).push(container(self.video_page()).width(Length::Fill).height(Length::Fill));
                    if self.inline_queue() {
                        r = r.push(self.queue_panel());
                    }
                    r.into()
                } else {
                    let list = self.track_rows(self.visible_tracks(Kind::Video));
                    // without the in-window player the picture is in mpv's own window
                    if self.inline_queue() {
                        row::with_capacity(2).push(container(list).width(Length::Fill)).push(self.queue_panel()).into()
                    } else {
                        list
                    }
                }
            }
            Section::Radio => self.radio(),
            Section::MadeForYou => self.made_for_you(),
            Section::Settings => self.settings_page(),
            _ => self.library_section(),
        }
    }

    fn radio(&self) -> Element<'_, Message> {
        let mut col = column::with_capacity(self.stations.len() + 3).spacing(8).padding(16);
        col = col.push(
            row::with_capacity(2)
                .spacing(8)
                .align_y(Alignment::Center)
                .push(text::title3("Radio").width(Length::Fill))
                .push(button::standard("Add station").on_press(Message::Do(Action::AddStation))),
        );
        if let Some((name, url, genre)) = &self.new_station {
            let ok = !name.trim().is_empty() && library::valid_stream_url(url);
            let form = column::with_capacity(5)
                .spacing(8)
                .push(text_input::text_input("Name", name).on_input(Message::StationName))
                .push(text_input::text_input("Stream address (https://...)", url).on_input(Message::StationUrl))
                .push(text_input::text_input("Genre (optional)", genre).on_input(Message::StationGenre))
                .push(text::caption(if url.is_empty() || ok || name.trim().is_empty() { "" } else { "The address must start with http:// or https://." }))
                .push(row::with_capacity(2).spacing(8).push(button::suggested("Save").on_press_maybe(ok.then_some(Message::StationSave))).push(button::standard("Cancel").on_press(Message::StationCancel)));
            col = col.push(container(form).padding(12).class(theme::Container::Card));
        }
        if self.stations.is_empty() && self.new_station.is_none() {
            col = col.push(text::body("No stations yet. Add the stations you listen to: a name and a stream address. Nothing is contacted until you play one."));
        }
        for (i, s) in self.stations.iter().enumerate() {
            if !self.search.is_empty() && !s.name.to_lowercase().contains(&self.search.to_lowercase()) {
                continue;
            }
            let info = column::with_capacity(2).push(text::body(s.name.clone())).push(text::caption(s.genre.clone()));
            let line = row::with_capacity(4)
                .spacing(8)
                .align_y(Alignment::Center)
                .push(button::custom(row::with_capacity(2).spacing(12).align_y(Alignment::Center).push(icon::from_name("network-wireless-symbolic").size(16)).push(info)).width(Length::Fill).padding([6, 12]).class(lapin_ux_ui::nav_item(self.station == Some(i))).on_press(Message::PlayStation(i)))
                .push(button::icon(icon::from_name(if s.favourite { "starred-symbolic" } else { "non-starred-symbolic" })).name("Favourite").on_press(Message::StationFavourite(i)))
                .push(button::icon(icon::from_name("edit-delete-symbolic")).name("Delete station").on_press(Message::StationDelete(i)));
            col = col.push(line);
        }
        scrollable(col).height(Length::Fill).into()
    }

    /// Made for You: mixes from how often you played things, kept on this computer.
    fn made_for_you(&self) -> Element<'_, Message> {
        let count = |t: &Track| self.plays.get(&t.path.to_string_lossy().into_owned()).copied().unwrap_or(0);
        let mut played: Vec<&Track> = self.tracks.iter().filter(|t| t.kind == Kind::Audio && count(t) > 0).collect();
        if played.is_empty() {
            return self.empty("Play some music and your mixes will show up here. Everything stays on this computer.");
        }
        played.sort_by_key(|t| std::cmp::Reverse(count(t)));
        let mut col = column::with_capacity(4).spacing(12).padding(16);
        let most: Vec<Item> = played.iter().take(25).map(|t| Item::from(*t)).collect();
        col = col.push(text::title3("Most played"));
        col = col.push(button::suggested("Play the most played").on_press(Message::PlayList(std::sync::Arc::new(most), 0)));
        if let Some(top) = played.first().map(|t| t.artist.clone()).filter(|a| !a.is_empty()) {
            let mix: Vec<Item> = self.tracks.iter().filter(|t| t.kind == Kind::Audio && t.artist == top).map(Item::from).collect();
            col = col.push(text::title3(format!("More from {top}")));
            col = col.push(button::standard("Play this mix").on_press(Message::PlayList(std::sync::Arc::new(mix), 0)));
        }
        scrollable(col).height(Length::Fill).into()
    }

    fn settings_page(&self) -> Element<'_, Message> {
        let mut col = column::with_capacity(16).spacing(10).padding(16).push(text::title3("Settings"));
        col = col.push(text::heading("Where your music and videos are"));
        let roots: Vec<String> = if self.settings.folders.is_empty() {
            self.settings.roots().iter().map(|p| p.to_string_lossy().into_owned()).collect()
        } else {
            self.settings.folders.clone()
        };
        for (i, f) in roots.into_iter().enumerate() {
            let mut line = row::with_capacity(2).spacing(8).align_y(Alignment::Center).push(text::body(f).width(Length::Fill));
            if !self.settings.folders.is_empty() {
                line = line.push(button::standard("Remove").name(format!("Remove folder {}", i + 1)).on_press(Message::RemoveFolder(i)));
            }
            col = col.push(line);
        }
        col = col.push(
            row::with_capacity(2)
                .spacing(8)
                .push(button::standard("Add a folder").on_press(Message::Do(Action::Pick(pick::Job::LibraryFolder))))
                .push(button::standard("Look again").on_press(Message::Rescan)),
        );
        col = col.push(text::heading("Titles and pictures"));
        col = col.push(widget::toggler(self.settings.use_tags).label("Read titles, artists and albums from the files".to_string()).on_toggle(|_| Message::Toggle(Switch::UseTags)));
        col = col.push(widget::toggler(self.settings.show_covers).label("Show album pictures".to_string()).on_toggle(|_| Message::Toggle(Switch::ShowCovers)));
        col = col.push(widget::toggler(self.settings.gpu_video).label("Use the graphics card to play video".to_string()).on_toggle(|_| Message::Toggle(Switch::GpuVideo)));
        col = col.push(widget::toggler(self.settings.deinterlace).label("Smooth interlaced video".to_string()).on_toggle(|_| Message::Toggle(Switch::Deinterlace)));
        col = col.push(cycle_row("Video scaling", video::SCALINGS[video::scaling_index(&self.settings.scaling)].0.to_string(), Message::CycleScaling));
        col = col.push(text::heading("Sound output"));
        if self.devices.is_empty() {
            col = col.push(text::caption("No sound outputs found"));
        }
        for (name, desc) in &self.devices {
            let current = *name == self.device;
            col = col.push(button::custom(text::body(desc.clone())).width(Length::Fill).padding([6, 12]).class(lapin_ux_ui::nav_item(current)).on_press(Message::SetDevice(name.clone())));
        }
        col = col.push(text::heading("History"));
        col = col.push(button::standard("Clear what I have played").on_press(Message::ResetPlays));
        scrollable(container(lapin_ux_ui::a11y::group("Settings", col)).max_width(640)).height(Length::Fill).into()
    }

    fn device_panel(&self) -> Element<'_, Message> {
        let mut col = column::with_capacity(self.devices.len() + 2).spacing(2).push(text::heading("Output device"));
        if self.devices.is_empty() {
            col = col.push(text::caption("No sound outputs found"));
        }
        for (name, desc) in &self.devices {
            let current = *name == self.device;
            col = col.push(button::custom(text::body(desc.clone())).width(Length::Fill).padding([6, 12]).class(lapin_ux_ui::nav_item(current)).on_press(Message::SetDevice(name.clone())));
        }
        container(lapin_ux_ui::a11y::group("Output device", scrollable(col))).width(Length::Fixed(260.0)).height(Length::Fill).padding(8).into()
    }

    /// The picture, with the control bar laid over it. The bar is drawn over the
    /// picture (not beside it), so hiding it never changes the picture's size.
    fn video_page(&self) -> Element<'_, Message> {
        let size = self.video_size.clone();
        let frame = self.frame.clone();
        let show_bar = video::bar_visible(self.now.paused, self.last_activity.elapsed());
        let paused = self.now.paused;
        let bar = self.transport();
        let fullscreen = self.fullscreen;
        let of_kind = |k: engine::TrackKind| self.media_tracks.iter().filter(move |t| t.kind == k).collect::<Vec<_>>();
        let audio = of_kind(engine::TrackKind::Audio);
        let subs = of_kind(engine::TrackKind::Subtitle);
        let videos = of_kind(engine::TrackKind::Video);
        let picture = cosmic::widget::responsive(move |sz| {
            size.store(video::pack_size(sz.width as u32, sz.height as u32), std::sync::atomic::Ordering::Relaxed);
            let inner: Element<'_, Message> = match &frame {
                Some(h) => widget::image(h.clone()).width(Length::Fill).height(Length::Fill).content_fit(cosmic::iced::ContentFit::Contain).into(),
                None => container(text::body("Opening video")).center(Length::Fill).into(),
            };
            container(inner).width(Length::Fill).height(Length::Fill).class(theme::Container::custom(|_| cosmic::iced::widget::container::Style { background: Some(cosmic::iced::Color::BLACK.into()), ..Default::default() })).into()
        });
        let area = cosmic::widget::mouse_area(picture)
            .on_move(Message::Pointer)
            .on_double_click(Message::ToggleFullscreen)
            .on_right_press(Message::Menu(MenuId::Video));
        // the statistics layer is always there, so the layers above it keep their place
        let stats: Element<'_, Message> = if self.show_stats { self.stats_overlay() } else { column::with_capacity(0).into() };
        let mut layers = cosmic::iced::widget::stack![area, stats];
        // the bar stays while one of its menus, or the right-click menu, is open
        if show_bar || paused || self.bar_menu.is_some() || self.menu.is_some() {
            let exit = button::icon(icon::from_name(if fullscreen { "view-restore-symbolic" } else { "view-fullscreen-symbolic" })).name(if fullscreen { "Leave full screen" } else { "Full screen" }).on_press(Message::ToggleFullscreen);
            let mut buttons = row::with_capacity(9).align_y(Alignment::Center);
            let loop_icon = if self.loop_a || self.loop_b { "media-playlist-repeat-symbolic" } else { "media-playlist-repeat-song-symbolic" };
            if self.chapters.len() > 1 {
                buttons = buttons.push(button::icon(icon::from_name("view-list-symbolic")).name("Chapters").on_press(Message::Bar(BarMenu::Chapters)));
            }
            if videos.len() > 1 {
                buttons = buttons.push(button::icon(icon::from_name("video-x-generic-symbolic")).name("Video tracks").on_press(Message::Bar(BarMenu::Video)));
            }
            if audio.len() > 1 {
                buttons = buttons.push(button::icon(icon::from_name("audio-x-generic-symbolic")).name("Audio tracks").on_press(Message::Bar(BarMenu::Audio)));
            }
            if !subs.is_empty() {
                buttons = buttons.push(button::icon(icon::from_name("media-view-subtitles-symbolic")).name("Subtitles").on_press(Message::Bar(BarMenu::Subtitles)));
            }
            buttons = buttons
                .push(button::icon(icon::from_name(loop_icon)).name(video::loop_label(self.loop_a, self.loop_b)).on_press(Message::AbLoop))
                .push(button::text(video::speed_label(self.speed)).on_press(Message::Bar(BarMenu::Speed)))
                .push(button::icon(icon::from_name("image-x-generic-symbolic")).name("Picture").on_press(Message::Bar(BarMenu::Picture)))
                .push(button::icon(icon::from_name("preferences-system-symbolic")).name("Adjust subtitles and sound delay").on_press(Message::Bar(BarMenu::Adjust)));
            let mut overlay = column::with_capacity(3).push(widget::space::vertical());
            let item = |label: String, selected: bool, msg: Message| button::custom(text::body(label)).width(Length::Fill).padding([6, 12]).class(lapin_ux_ui::nav_item(selected)).on_press(msg);
            match self.bar_menu {
                Some(BarMenu::Adjust) => {
                    let mut menu = column::with_capacity(12).spacing(4).push(text::heading("Adjust"));
                    menu = menu.push(button::standard("Add subtitle file...").width(Length::Fill).on_press(Message::Do(Action::Pick(pick::Job::Subtitles))));
                    for (i, t) in TUNES.iter().enumerate() {
                        let (name, minus, plus) = match t {
                            video::Tune::SubDelay => ("Subtitle delay", "earlier", "later"),
                            video::Tune::AudioDelay => ("Sound delay", "earlier", "later"),
                            video::Tune::SubScale => ("Subtitle size", "smaller", "larger"),
                            video::Tune::SubPos => ("Subtitle position", "higher", "lower"),
                        };
                        // position 100 is the bottom, so "lower" is the plus button
                        let (minus_dir, plus_dir) = (-1, 1);
                        menu = menu.push(
                            row::with_capacity(5)
                                .spacing(4)
                                .align_y(Alignment::Center)
                                .push(text::body(name).width(Length::Fill))
                                .push(button::icon(icon::from_name("list-remove-symbolic")).name(format!("{name} {minus}")).on_press(Message::Tune(*t, minus_dir)))
                                .push(button::text(t.label(self.tune[i])).on_press(Message::Tune(*t, 0)))
                                .push(button::icon(icon::from_name("list-add-symbolic")).name(format!("{name} {plus}")).on_press(Message::Tune(*t, plus_dir))),
                        );
                    }
                    let mut colors = row::with_capacity(5).spacing(4).align_y(Alignment::Center).push(text::body("Subtitle colour").width(Length::Fill));
                    for (n, (name, _)) in video::SUB_COLORS.iter().enumerate() {
                        colors = colors.push(button::custom(text::body(*name)).padding([4, 8]).class(lapin_ux_ui::nav_item(self.sub_color == n)).on_press(Message::SubColor(n)));
                    }
                    menu = menu.push(colors);
                    menu = menu
                        .push(cycle_row("Subtitle text", video::ENCODINGS[self.encoding].0.to_string(), Message::CycleEncoding))
                        .push(
                            row::with_capacity(3)
                                .spacing(4)
                                .align_y(Alignment::Center)
                                .push(text::body("Frame by frame").width(Length::Fill))
                                .push(button::icon(icon::from_name("go-previous-symbolic")).name("Back one frame").on_press(Message::FrameStep(false)))
                                .push(button::icon(icon::from_name("go-next-symbolic")).name("Forward one frame").on_press(Message::FrameStep(true))),
                        );
                    menu = menu.push(text::caption("Press a delay, size or position value to reset it."));
                    overlay = overlay.push(float_right(container(menu).padding(8).width(Length::Fixed(460.0)).class(theme::Container::Background).into()));
                }
                Some(BarMenu::Picture) => {
                    let mut menu = column::with_capacity(11)
                        .spacing(4)
                        .push(text::heading("Picture"))
                        .push(cycle_row("Picture shape", video::ASPECTS[self.aspect].0.to_string(), Message::CycleAspect))
                        .push(cycle_row("Rotate", format!("{} degrees", self.rotation), Message::Rotate));
                    for (i, colour) in video::COLOURS.iter().enumerate() {
                        let name = colour.name();
                        menu = menu.push(
                            row::with_capacity(4)
                                .spacing(4)
                                .align_y(Alignment::Center)
                                .push(text::body(name).width(Length::Fill))
                                .push(button::icon(icon::from_name("list-remove-symbolic")).name(format!("{name} lower")).on_press(Message::Colour(i, -1)))
                                .push(button::text(video::colour_label(self.colours[i])).on_press(Message::Colour(i, 0)))
                                .push(button::icon(icon::from_name("list-add-symbolic")).name(format!("{name} higher")).on_press(Message::Colour(i, 1))),
                        );
                    }
                    menu = menu
                        .push(widget::toggler(self.settings.deinterlace).label("Smooth interlaced video".to_string()).on_toggle(|_| Message::Toggle(Switch::Deinterlace)))
                        .push(cycle_row("Scaling", video::SCALINGS[video::scaling_index(&self.settings.scaling)].0.to_string(), Message::CycleScaling))
                        .push(text::caption("Press a colour value to reset it."));
                    overlay = overlay.push(float_right(container(menu).padding(8).width(Length::Fixed(460.0)).class(theme::Container::Background).into()));
                }
                Some(BarMenu::Speed) => {
                    let mut menu = column::with_capacity(video::SPEEDS.len() + 1).spacing(2).push(text::heading("Speed"));
                    for s in video::SPEEDS {
                        menu = menu.push(item(video::speed_label(s), (self.speed - s).abs() < 0.001, Message::SetSpeed(s)));
                    }
                    overlay = overlay.push(float_right(container(menu).padding(8).width(Length::Fixed(200.0)).class(theme::Container::Background).into()));
                }
                Some(BarMenu::Chapters) => {
                    let mut menu = column::with_capacity(self.chapters.len() + 1).spacing(2).push(text::heading("Chapters"));
                    let mut list = column::with_capacity(self.chapters.len()).spacing(2);
                    for (n, (title, at)) in self.chapters.iter().enumerate() {
                        list = list.push(item(video::chapter_label(title, *at, n + 1), self.chapter == n as i64, Message::PickChapter(n as i64)));
                    }
                    menu = menu.push(scrollable(list).height(Length::Fixed(240.0)));
                    overlay = overlay.push(float_right(container(menu).padding(8).width(Length::Fixed(320.0)).class(theme::Container::Background).into()));
                }
                Some(kind @ (BarMenu::Audio | BarMenu::Subtitles | BarMenu::Video)) => {
                    let (tk, title, list) = match kind {
                        BarMenu::Audio => (engine::TrackKind::Audio, "Audio tracks", &audio),
                        BarMenu::Video => (engine::TrackKind::Video, "Video tracks", &videos),
                        _ => (engine::TrackKind::Subtitle, "Subtitles", &subs),
                    };
                    let mut menu = column::with_capacity(list.len() + 2).spacing(2).push(text::heading(title));
                    if tk == engine::TrackKind::Subtitle {
                        menu = menu.push(item("Off".to_string(), !subs.iter().any(|t| t.selected), Message::PickTrack(tk, None)));
                    }
                    for (n, t) in list.iter().enumerate() {
                        menu = menu.push(item(video::track_label(t, n + 1), t.selected, Message::PickTrack(tk, Some(t.id))));
                    }
                    overlay = overlay.push(float_right(container(menu).padding(8).width(Length::Fixed(280.0)).class(theme::Container::Background).into()));
                }
                None => {}
            }
            overlay = overlay.push(container(row::with_capacity(3).push(container(bar).width(Length::Fill)).push(buttons).push(exit).align_y(Alignment::Center)).class(theme::Container::Background));
            layers = layers.push(lapin_ux_ui::a11y::group("Video controls", overlay));
        }
        self.with_video_menu(layers).width(Length::Fill).height(Length::Fill).into()
    }

    fn queue_panel(&self) -> Element<'_, Message> {
        let mut col = column::with_capacity(self.queue.len() + 1).spacing(2).push(text::heading("Queue"));
        if self.queue.is_empty() {
            col = col.push(text::caption("Empty"));
        }
        let queue = std::sync::Arc::new(self.queue.clone());
        for (i, it) in self.queue.iter().enumerate() {
            col = col.push(button::custom(text::body(it.title.clone())).width(Length::Fill).padding([6, 12]).class(lapin_ux_ui::nav_item(self.index == Some(i))).on_press(Message::PlayList(queue.clone(), i)));
        }
        container(scrollable(col)).width(Length::Fixed(260.0)).height(Length::Fill).padding(8).into()
    }
}


impl App {
    /// What the desktop's media controls should show.
    fn mpris_state(&self) -> mpris::State {
        let has_media = self.active().is_some() && self.playing.is_some();
        mpris::State {
            has_media,
            playing: has_media && !self.now.paused,
            title: if self.now.stream_title.is_empty() { self.now.title.clone() } else { self.now.stream_title.clone() },
            artist: self.now.artist.clone(),
            album: self.now.album.clone(),
            dur: self.now.dur,
            pos: self.now.pos,
            volume: if self.muted { 0.0 } else { self.volume },
        }
    }

    fn mpris_cmd(&mut self, c: mpris::Cmd) -> Task<Message> {
        use mpris::Cmd;
        match c {
            Cmd::PlayPause => return self.update_cmd(Message::PlayPause),
            Cmd::Play | Cmd::Pause => {
                let want_paused = c == Cmd::Pause;
                if self.playing.is_none() {
                    if !want_paused {
                        return self.update_cmd(Message::PlayPause);
                    }
                } else if self.now.paused != want_paused {
                    return self.update_cmd(Message::PlayPause);
                }
            }
            Cmd::Next => return self.do_action(Action::Next),
            Cmd::Prev => return self.do_action(Action::Prev),
            Cmd::Stop => return self.do_action(Action::Stop),
            Cmd::SeekBy(d) => {
                if let Some(e) = self.active() {
                    e.seek_by(d);
                }
            }
            Cmd::SeekTo(t) => {
                if let Some(e) = self.active() {
                    e.seek_to(t);
                    self.now.pos = t;
                }
            }
            Cmd::Raise => return match self.core.main_window_id() { Some(id) => cosmic::iced::window::gain_focus(id), None => Task::none() },
        }
        Task::none()
    }

    fn update_cmd(&mut self, m: Message) -> Task<Message> {
        self.handle(m)
    }
}

impl App {
    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Engine(engine::Event::Stat(name, text)) => self.note_stat(false, name, text),
            Message::Video(video::Out::Event(engine::Event::Stat(name, text))) => self.note_stat(true, name, text),
            Message::Info(m) => return self.info_msg(m),
            Message::Engine(e) => {
                // while a video plays the music engine only reports itself and the outputs
                use engine::Event as E;
                if (!self.video_on && self.waiting.is_none()) || matches!(e, E::Ready(_) | E::Failed(_) | E::Devices(_) | E::Device(_)) {
                    self.engine_event(e);
                }
            }
            Message::Video(out) => self.video_out(out),
            Message::Activity => self.last_activity = std::time::Instant::now(),
            Message::Tick => {}
            Message::ToggleFullscreen => return self.set_fullscreen(!self.fullscreen),
            Message::LeaveFullscreen => {
                // Escape closes an open menu before it leaves full screen
                if !self.close_menu_step() && self.panel.take().is_none() {
                    return self.set_fullscreen(false);
                }
            }
            Message::Pointer(at) => {
                self.pointer = at;
                self.last_activity = std::time::Instant::now();
            }
            Message::AreaSize(size) => self.area = size,
            Message::SubMenu(sub) => {
                if let Some(m) = &mut self.menu {
                    m.sub = sub;
                }
            }
            Message::CloseMenu => self.menu = None,
            Message::Choose(chosen) => {
                self.menu = None;
                return self.handle(*chosen);
            }
            Message::OpenSource(at) => self.open_source(at),
            Message::PlayRecent(path) => self.play_recent(&path),
            Message::SelectAll => {
                let songs = self.shown_songs();
                self.selection = (!songs.is_empty()).then_some(songs);
            }
            Message::ClearSelection => self.selection = None,
            ref m @ (Message::PlayNext | Message::PlayLater) => {
                let next = matches!(m, Message::PlayNext);
                let songs = self.chosen_songs();
                self.queue_songs(songs, next);
                self.selection = None;
            }
            Message::Bar(m) => {
                self.bar_menu = if self.bar_menu == Some(m) { None } else { Some(m) };
                self.last_activity = std::time::Instant::now();
            }
            Message::Tune(t, dir) => {
                if let (Some(i), Some(e)) = (TUNES.iter().position(|x| *x == t), &self.video) {
                    self.tune[i] = t.step(self.tune[i], dir);
                    e.set(t.property(), json!(self.tune[i]));
                }
                self.last_activity = std::time::Instant::now();
            }
            Message::PickTrack(kind, id) => {
                self.bar_menu = None;
                if let Some(e) = &self.video {
                    let prop = match kind {
                        engine::TrackKind::Audio => "aid",
                        engine::TrackKind::Subtitle => "sid",
                        engine::TrackKind::Video => "vid",
                    };
                    e.set(prop, match id { Some(i) => json!(i), None => json!("no") });
                }
            }
            Message::PickChapter(c) => {
                self.bar_menu = None;
                if let Some(e) = &self.video {
                    e.set("chapter", json!(c));
                }
            }
            Message::SetSpeed(v) => {
                self.bar_menu = None;
                if let Some(e) = self.active() {
                    e.set("speed", json!(v));
                }
            }
            Message::AbLoop => {
                if let Some(e) = self.active() {
                    e.command(vec![json!("ab-loop")]);
                }
                self.last_activity = std::time::Instant::now();
            }
            Message::CycleAspect => {
                self.aspect = video::next_index(self.aspect, video::ASPECTS.len());
                if let Some(e) = &self.video {
                    e.set("video-aspect-override", json!(video::ASPECTS[self.aspect].1));
                }
                self.last_activity = std::time::Instant::now();
            }
            Message::CycleEncoding => {
                self.encoding = video::next_index(self.encoding, video::ENCODINGS.len());
                if let Some(e) = &self.video {
                    e.set("sub-codepage", json!(video::ENCODINGS[self.encoding].1));
                    // the new encoding only applies to files read afterwards
                    e.command(vec![json!("sub-reload")]);
                }
                self.last_activity = std::time::Instant::now();
            }
            Message::Rotate => {
                self.rotation = video::rotate_next(self.rotation);
                self.apply_filter();
                self.last_activity = std::time::Instant::now();
            }
            Message::Colour(i, dir) => {
                if let Some(value) = self.colours.get_mut(i) {
                    *value = video::colour_step(*value, dir);
                }
                self.apply_filter();
                self.last_activity = std::time::Instant::now();
            }
            Message::CycleScaling => {
                let next = (video::scaling_index(&self.settings.scaling) + 1) % video::SCALINGS.len();
                self.settings.scaling = video::SCALINGS[next].0.to_string();
                self.save_settings();
                self.apply_picture_settings();
                self.last_activity = std::time::Instant::now();
            }
            Message::FrameStep(forward) => {
                if let Some(e) = self.active() {
                    e.command(vec![json!(if forward { "frame-step" } else { "frame-back-step" })]);
                }
                self.last_activity = std::time::Instant::now();
            }
            Message::SubColor(n) => {
                if let (Some((_, value)), Some(e)) = (video::SUB_COLORS.get(n), &self.video) {
                    self.sub_color = n;
                    e.set("sub-color", json!(value));
                }
                self.last_activity = std::time::Instant::now();
            }
            Message::Mpris(c) => return self.mpris_cmd(c),
            Message::Menu(id) => {
                let open = self.menu.is_some_and(|m| m.id == id);
                if id == MenuId::Video {
                    // a second right click moves the menu rather than closing it
                    self.menu_at = self.pointer;
                    self.bar_menu = None;
                    self.last_activity = std::time::Instant::now();
                }
                self.menu = (!open || id == MenuId::Video).then_some(Menu { id, sub: None });
            }
            Message::Do(a) => {
                self.menu = None;
                return self.do_action(a);
            }
            Message::Show(s) => self.show_section(s),
            Message::Open(page) => self.open_page(page),
            Message::Back => self.go_back(),
            Message::PlayShuffled(items) => {
                self.shuffle = true;
                let first = pseudo_random(items.len().max(1));
                self.play_list(items.as_ref().clone(), first);
            }
            Message::AddToPlaylist(songs) => self.adding = Some(songs),
            Message::AddTo(id) => self.add_to_playlist(id),
            Message::AddToNew => self.ask = Some((Ask::NewPlaylist, String::new())),
            Message::CancelAdd => self.adding = None,
            Message::NewPlaylist => {
                self.adding = None;
                self.ask = Some((Ask::NewPlaylist, String::new()));
            }
            Message::RenamePlaylist(id) => {
                if let Some(name) = self.playlists.get(id).map(|p| p.name.clone()) {
                    self.ask = Some((Ask::RenamePlaylist(id), name));
                }
            }
            Message::AskDeletePlaylist(id) => self.confirm_delete = Some(id),
            Message::DeletePlaylist(id) => self.delete_playlist(id),
            Message::KeepPlaylist => self.confirm_delete = None,
            Message::MoveSong(id, at, up) => self.change_playlists(|p| p.move_song(id, at, up)),
            Message::RemoveSong(id, at) => self.change_playlists(|p| p.remove_song(id, at)),
            Message::Search(s) => {
                self.search = s;
                self.selection = None;
                if !self.search.is_empty() && (!self.pages.is_empty() || matches!(self.section, Section::ListenNow | Section::MadeForYou)) {
                    self.show_section(Section::Songs);
                }
            }
            Message::PlayList(items, i) => self.play_list(items.as_ref().clone(), i),
            Message::PlayStation(i) => {
                if let Some(s) = self.stations.get(i).cloned() {
                    self.queue = vec![Item { title: s.name.clone(), artist: s.genre.clone(), target: s.url, stream: true, kind: Kind::Audio }];
                    self.fail_streak = 0;
                    self.play_index(0);
                    self.station = Some(i);
                }
            }
            Message::PlayPause => return self.do_action(Action::PlayPause),
            Message::Next => return self.do_action(Action::Next),
            Message::Prev => return self.do_action(Action::Prev),
            Message::Shuffle => self.shuffle = !self.shuffle,
            Message::Repeat => {
                self.repeat = match self.repeat {
                    Repeat::Off => Repeat::All,
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Off,
                }
            }
            Message::SeekDrag(v) => self.drag = Some(v),
            Message::SeekRelease => {
                if let (Some(v), Some(e)) = (self.drag.take(), self.active()) {
                    e.seek_to(f64::from(v) * self.now.dur);
                    self.now.pos = f64::from(v) * self.now.dur;
                }
            }
            Message::Volume(v) => self.set_volume(f64::from(v)),
            Message::Scanned(id, t, skipped) => {
                if id != self.scan_id {
                    return Task::none();
                }
                self.scanning = false;
                if skipped > 0 {
                    self.notice = Some(format!("{skipped} folder{} or file{} in the library folders could not be read, so some items may be missing.", if skipped == 1 { "" } else { "s" }, if skipped == 1 { "" } else { "s" }));
                }
                let next = self.enrich(&t);
                self.set_tracks(t);
                return next;
            }
            Message::Tagged(id, t) => {
                // an empty answer means the reader failed: keep the names from the folders
                if id == self.scan_id && !t.is_empty() {
                    self.set_tracks(t);
                }
            }
            Message::Covers(id, found) => {
                if id == self.scan_id {
                    self.covers = found.into_iter().map(|(dir, png)| (dir, widget::image::Handle::from_path(png))).collect();
                }
            }
            Message::Toggle(Switch::GpuVideo) => {
                self.settings.gpu_video = !self.settings.gpu_video;
                self.save_settings();
                // the video engine restarts with the new choice, so stop what it was playing
                self.video = None;
                self.video_failed = false;
                self.fallback = None;
                if self.video_on {
                    self.finish_playback();
                    self.notice = Some("Video stopped to apply the graphics card setting.".to_string());
                }
            }
            Message::Toggle(Switch::Deinterlace) => {
                self.settings.deinterlace = !self.settings.deinterlace;
                self.save_settings();
                self.apply_picture_settings();
                self.last_activity = std::time::Instant::now();
            }
            Message::Toggle(sw) => {
                match sw {
                    Switch::GpuVideo | Switch::Deinterlace => {}
                    Switch::UseTags => self.settings.use_tags = !self.settings.use_tags,
                    Switch::ShowCovers => self.settings.show_covers = !self.settings.show_covers,
                }
                self.save_settings();
                // titles and pictures change with these, so look again
                if !self.settings.show_covers {
                    self.covers.clear();
                }
                return self.start_scan();
            }
            Message::RemoveFolder(i) => {
                self.settings.remove_folder(i);
                self.save_settings();
                return self.start_scan();
            }
            Message::Rescan => return self.start_scan(),
            Message::ResetPlays => {
                self.plays.clear();
                self.played.clear();
                for file in [plays_path(), played_path()] {
                    if let Err(e) = std::fs::remove_file(file) {
                        if e.kind() != std::io::ErrorKind::NotFound {
                            self.notice = Some("The play history could not be cleared.".into());
                        }
                    }
                }
            }
            Message::AskInput(s) => {
                if let Some((_, v)) = &mut self.ask {
                    *v = s;
                }
            }
            Message::Picked(job, playback, r) => {
                self.picked(job, playback, r);
                if std::mem::take(&mut self.scan_wanted) {
                    return self.start_scan();
                }
            }
            Message::AskSubmit => {
                self.submit_ask();
                if std::mem::take(&mut self.scan_wanted) {
                    return self.start_scan();
                }
            }
            Message::AskCancel => {
                if matches!(self.ask, Some((Ask::NewPlaylist, _))) {
                    self.adding = None;
                }
                self.ask = None;
            }
            Message::StationName(s) => {
                if let Some(f) = &mut self.new_station {
                    f.0 = s;
                }
            }
            Message::StationUrl(s) => {
                if let Some(f) = &mut self.new_station {
                    f.1 = s;
                }
            }
            Message::StationGenre(s) => {
                if let Some(f) = &mut self.new_station {
                    f.2 = s;
                }
            }
            Message::StationSave => {
                if let Some((name, url, genre)) = self.new_station.take() {
                    self.stations.push(Station { name: name.trim().into(), url: url.trim().into(), genre: genre.trim().into(), ..Default::default() });
                    self.save_stations();
                }
            }
            Message::StationCancel => self.new_station = None,
            Message::StationDelete(i) => {
                if i < self.stations.len() {
                    self.stations.remove(i);
                    self.station = match self.station {
                        Some(s) if s == i => None,
                        Some(s) if s > i => Some(s - 1),
                        o => o,
                    };
                    self.save_stations();
                }
            }
            Message::SetDevice(name) => {
                for e in [&self.engine, &self.video].into_iter().flatten() {
                    e.set("audio-device", json!(name));
                }
                if let Some(dir) = device_path().parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Err(e) = std::fs::write(device_path(), &name) {
                    self.notice = Some(format!("Could not remember the output device ({e})."));
                }
                self.device = name;
            }
            Message::ToggleFavourite(path) => self.toggle_favourite(path),
            Message::StationFavourite(i) => {
                if let Some(s) = self.stations.get_mut(i) {
                    s.favourite = !s.favourite;
                    self.save_stations();
                }
            }
            Message::Shutdown => {
                let mut any = false;
                for e in [&self.engine, &self.video].into_iter().flatten() {
                    e.command(vec![json!("quit")]);
                    any = true;
                }
                if any {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
            }
        }
        Task::none()
    }
}

impl cosmic::Application for App {
    type Executor = cosmic::executor::Default;
    type Flags = Vec<String>;
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, start: Vec<String>) -> (Self, Task<Message>) {
        let mut app = App {
            core,
            engine: None,
            problem: None,
            notice: None,
            history_problem: None,
            tracks: Vec::new(),
            scanning: true,
            stations: Vec::new(),
            section: Section::ListenNow,
            menu: None,
            menu_at: Point::ORIGIN,
            pointer: Point::ORIGIN,
            area: Size::ZERO,
            selection: None,
            hide_sidebar: false,
            search: String::new(),
            queue: Vec::new(),
            index: None,
            playing: None,
            station: None,
            show_queue: false,
            hide_video_queue: false,
            scan_wanted: false,
            devices: Vec::new(),
            device: String::from("auto"),
            show_devices: false,
            pending_device: None,
            mini: false,
            shuffle: false,
            repeat: Repeat::Off,
            now: Now::default(),
            volume: 80.0,
            muted: false,
            drag: None,
            ask: None,
            playback: 0,
            fallback: None,
            new_station: None,
            about: false,
            start,
            favourites: std::fs::read_to_string(favourites_path()).ok().and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok()).unwrap_or_default().into_iter().collect(),
            // Only local files are counted: an address kept by an older build is dropped here
            // and so is not written back on the next save.
            plays: std::fs::read_to_string(plays_path())
                .ok()
                .and_then(|s| serde_json::from_str::<std::collections::HashMap<String, u32>>(&s).ok())
                .map(|m| m.into_iter().filter(|(k, _)| !k.contains("://")).collect())
                .unwrap_or_default(),
            awaiting_start: false,
            waiting: None,
            fail_streak: 0,
            confirmed_pos: 0.0,
            stations_error: false,
            settings: settings::Settings::load(),
            covers: std::collections::HashMap::new(),
            scan_id: 0,
            video: None,
            video_failed: false,
            video_on: false,
            begun: false,
            frame: None,
            video_size: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(video::pack_size(0, 0))),
            last_activity: std::time::Instant::now(),
            fullscreen: false,
            media_tracks: Vec::new(),
            bar_menu: None,
            chapters: Vec::new(),
            chapter: -1,
            loop_a: false,
            loop_b: false,
            speed: 1.0,
            sub_color: 0,
            aspect: 0,
            encoding: 0,
            rotation: 0,
            frame_rotation: 0,
            track_rotation: 0,
            pages: Vec::new(),
            catalog: Default::default(),
            playlists: Default::default(),
            playlists_error: None,
            played: std::fs::read_to_string(played_path())
                .ok()
                .and_then(|t| serde_json::from_str::<std::collections::HashMap<String, u64>>(&t).ok())
                .map(|m| m.into_iter().filter(|(k, _)| !k.contains("://")).collect())
                .unwrap_or_default(),
            adding: None,
            panel: None,
            info_seq: 0,
            saving: false,
            show_stats: false,
            stats_music: Default::default(),
            stats_video: Default::default(),
            confirm_delete: None,
            colours: [0; 5],
            sent_filter: Some(String::new()),
            filter_seq: 0,
            tune: TUNES.map(video::Tune::default_value),
        };
        match playlists::Playlists::load(&playlists_path()) {
            Ok(list) => app.playlists = list,
            Err(why) => {
                app.notice = Some(format!("Your playlists could not be read ({why}). They are left as they are."));
                app.playlists_error = Some(why);
            }
        }
        match library::load_stations() {
            Ok(list) => app.stations = list,
            Err(why) => {
                app.stations_error = true;
                app.notice = Some(format!("Your saved stations could not be read ({why}). They are left as they are."));
            }
        }
        let title = match app.core.main_window_id() {
            Some(id) => app.set_window_title("Media Player".into(), id),
            None => Task::none(),
        };
        let scan = app.start_scan();
        (app, Task::batch([title, scan]))
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        vec![lapin_ux_ui::title_bar("applications-multimedia", "Media Player")]
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            engine::subscription().map(Message::Engine),
            mpris::subscription().map(Message::Mpris),
            video::subscription(self.settings.gpu_video, self.video_size.clone()).map(Message::Video),
        ];
        // Escape also closes menus and panels when no video is shown
        if (self.menu.is_some() || self.panel.is_some()) && !self.video_on {
            subs.push(cosmic::iced::event::listen_with(key_message));
        }
        if self.video_on {
            subs.push(cosmic::iced::event::listen_with(key_message));
            subs.push(cosmic::iced::time::every(std::time::Duration::from_millis(500)).map(|_| Message::Tick));
        }
        Subscription::batch(subs)
    }

    fn on_app_exit(&mut self) -> Option<Message> {
        Some(Message::Shutdown)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let mut task = self.handle(message);
        // the mini player has no menus, and the right-click menu goes with the picture
        let picture = self.video_on && (self.fullscreen || (self.pages.is_empty() && self.section == Section::Videos));
        if self.menu.is_some_and(|m| self.mini || (m.id == MenuId::Video && !picture)) {
            self.menu = None;
        }
        // full screen is only for the picture, while prompts and the playlist chooser need the window
        if self.fullscreen && (!self.video_on || self.ask.is_some() || self.adding.is_some() || self.panel.is_some()) {
            task = Task::batch([task, self.set_fullscreen(false)]);
        }
        // the mini player has no room for the prompt or a panel; resize after any full screen exit
        if self.mini && (self.ask.is_some() || self.panel.is_some()) {
            task = task.chain(self.do_action(Action::ToggleMini));
        }
        mpris::publish(self.mpris_state());
        task
    }

    fn view(&self) -> Element<'_, Message> {
        if self.fullscreen && self.video_on {
            let mut page = column::with_capacity(2);
            if let Some(msg) = &self.notice {
                page = page.push(container(text::body(msg.clone())).padding([4, 16]));
            }
            page = page.push(self.video_page());
            return container(lapin_ux_ui::a11y::group("Video", page)).width(Length::Fill).height(Length::Fill).into();
        }
        if self.mini {
            let back = button::standard("Full player").on_press(Message::Do(Action::ToggleMini));
            let mut page = column::with_capacity(4).push(self.transport());
            for msg in self.messages() {
                page = page.push(container(text::body(msg.clone())).padding([4, 16]));
            }
            return container(lapin_ux_ui::a11y::group("Mini player", page.push(container(back).padding([0, 16, 6, 16])))).width(Length::Fill).height(Length::Fill).into();
        }
        let body = match self.pages.last() {
            Some(page) => self.page_view(page),
            None => self.section_view(),
        };
        let mut main = row::with_capacity(4);
        if !self.hide_sidebar {
            main = main.push(self.sidebar());
        }
        main = main.push(container(body).width(Length::Fill).height(Length::Fill));
        if self.show_queue {
            main = main.push(self.queue_panel());
        }
        if self.show_devices {
            main = main.push(self.device_panel());
        }
        let mut page = column::with_capacity(9).push(self.transport());
        for msg in self.messages() {
            page = page.push(container(text::body(msg.clone())).padding([4, 16]));
        }
        if let Some((kind, value)) = &self.ask {
            let ask = row::with_capacity(3)
                .spacing(8)
                .align_y(Alignment::Center)
                .push(text_input::text_input(kind.label(), value).on_input(Message::AskInput).on_submit(|_| Message::AskSubmit).width(Length::Fill))
                .push(button::suggested("OK").on_press(Message::AskSubmit))
                .push(button::standard("Cancel").on_press(Message::AskCancel));
            page = page.push(container(ask).padding([4, 16]));
        }
        if self.ask.is_none() {
            if let Some(bar) = self.add_bar() {
                page = page.push(bar);
            }
        }
        if let Some(bar) = self.selection_bar() {
            page = page.push(bar);
        }
        if self.about {
            page = page.push(container(text::caption("Lapin Media Player. Plays through mpv (GPL-2.0-or-later) and FFmpeg. Everything stays on this computer.")).padding([4, 16]));
        }
        if let Some(panel) = self.info_panel() {
            page = page.push(panel);
        }
        // the statistics lie over the picture, and are listed here when it is not on screen
        let picture = self.video_on && self.pages.is_empty() && self.section == Section::Videos;
        if self.show_stats && !picture {
            page = page.push(container(self.stats_card()).padding([4, 16]));
        }
        page = page.push(widget::divider::horizontal::default()).push(main);
        // an open menu is drawn over everything under the bar
        let below = self.with_bar_menu(page.into());
        let page = column::with_capacity(2).push(self.menu_bar()).push(below);
        container(lapin_ux_ui::a11y::group("Media Player", page)).class(theme::Container::Background).width(Length::Fill).height(Length::Fill).into()
    }
}

/// What a key or the mouse means while a video is shown. Other keys count as
/// activity, so the control bar comes back.
fn key_message(event: cosmic::iced::Event, status: cosmic::iced::event::Status, _id: cosmic::iced::window::Id) -> Option<Message> {
    use cosmic::iced::{Event, keyboard, mouse};
    match event {
        Event::Mouse(mouse::Event::CursorMoved { .. }) => Some(Message::Activity),
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) if status == cosmic::iced::event::Status::Ignored => Some(key_to_message(&key, modifiers.is_empty())),
        _ => None,
    }
}

fn key_to_message(key: &cosmic::iced::keyboard::Key, plain: bool) -> Message {
    use cosmic::iced::keyboard::{Key, key::Named};
    match key {
        Key::Named(Named::Escape) => Message::LeaveFullscreen,
        Key::Character(c) if plain && c.eq_ignore_ascii_case("f") => Message::ToggleFullscreen,
        _ => Message::Activity,
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use cosmic::iced::keyboard::{Key, key::Named};

    #[test]
    fn keys_map_to_fullscreen_and_activity() {
        assert!(matches!(key_to_message(&Key::Named(Named::Escape), true), Message::LeaveFullscreen));
        assert!(matches!(key_to_message(&Key::Character("F".into()), true), Message::ToggleFullscreen));
        assert!(matches!(key_to_message(&Key::Character("f".into()), false), Message::Activity));
        assert!(matches!(key_to_message(&Key::Named(Named::Enter), true), Message::Activity));
    }
}

fn main() -> cosmic::iced::Result {
    lapin_ux_core::crash::install("lapin-ux-media-player");
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
        .log_internal_errors(false)
        .init();
    let start: Vec<String> = std::env::args().skip(1).map(|a| open_target(&a)).collect();
    cosmic::app::run::<App>(
        Settings::default().size(Size::new(1100.0, 720.0)).size_limits(cosmic::iced::Limits::NONE.min_width(720.0).min_height(420.0)),
        start,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn videos_wait_for_the_video_engine_and_fall_back_only_when_it_failed() {
        // (video file, video ready, video failed, music process still starting)
        assert_eq!(route(true, true, false, false), Route::Video);
        assert_eq!(route(true, true, false, true), Route::Video);
        assert_eq!(route(true, false, false, false), Route::Wait);
        assert_eq!(route(true, false, false, true), Route::Wait);
        assert_eq!(route(true, false, true, true), Route::Wait);
        assert_eq!(route(true, false, true, false), Route::Music);
        // music is never held back
        assert_eq!(route(false, false, false, true), Route::Music);
        assert_eq!(route(false, true, false, false), Route::Music);
    }

    #[test]
    fn a_video_still_reopens_after_the_queue_was_cleared() {
        let (mut app, _) = <App as cosmic::Application>::init(Core::default(), Vec::new());
        let item = Item::new("clip".into(), String::new(), "/videos/clip.mkv".into(), Kind::Video);
        // playing in the window
        app.queue = vec![item.clone()];
        app.index = Some(0);
        app.playing = Some(item);
        app.video_on = true;
        let _ = app.do_action(Action::ClearQueue);
        app.video_gone("test");
        // no music engine has started here, so the same play is held for it
        assert_eq!(app.waiting, Some(false));
        assert_eq!(app.playing.as_ref().map(|i| i.target.as_str()), Some("/videos/clip.mkv"));
        assert_eq!(app.index, None);
        assert!(app.queue.is_empty());
    }

    fn app(start: Vec<String>) -> App {
        <App as cosmic::Application>::init(Core::default(), start).0
    }

    #[test]
    fn every_music_page_builds_and_back_returns() {
        let mut app = app(Vec::new());
        app.playlists = Default::default();
        let id = app.playlists.create("Road");
        let track = library::Track {
            path: "/music/a/one.mp3".into(),
            title: "One".into(),
            artist: "Someone".into(),
            album: "First".into(),
            kind: Kind::Audio,
            added: 1,
            meta: library::Meta { genre: "Rock".into(), composer: "Writer".into(), year: 2001, ..Default::default() },
        };
        app.playlists.add(id, &[playlists::Song { title: "One".into(), artist: String::new(), target: "/music/a/one.mp3".into(), video: false }]);
        app.played.insert("/music/a/one.mp3".into(), 5);
        app.catalog = catalog::Catalog::build(std::slice::from_ref(&track));
        app.tracks = vec![track];
        for s in [
            Section::ListenNow,
            Section::Genres,
            Section::Years,
            Section::Composers,
            Section::Folders,
            Section::Radio,
            Section::RecentlyAdded,
            Section::Artists,
            Section::Albums,
            Section::Songs,
            Section::Favourites,
            Section::Videos,
            Section::MadeForYou,
            Section::Settings,
        ] {
            app.show_section(s);
            drop(<App as cosmic::Application>::view(&app));
        }
        app.show_section(Section::Albums);
        let album = app.catalog.albums[0].key.clone();
        let pages = [
            pages::Page::Album(album),
            pages::Page::Artist("Someone".into()),
            pages::Page::Genre("Rock".into()),
            pages::Page::Year(2001),
            pages::Page::Composer("Writer".into()),
            pages::Page::Folder("/music/a".into()),
            pages::Page::RecentlyPlayed,
            pages::Page::TopPicks,
            pages::Page::Playlist(id),
        ];
        for page in pages {
            app.open_page(page);
            drop(<App as cosmic::Application>::view(&app));
        }
        app.go_back();
        assert!(app.pages.is_empty());
        app.open_page(pages::Page::TopPicks);
        app.show_section(Section::Songs);
        assert!(app.pages.is_empty());
    }

    #[test]
    fn an_open_album_page_follows_its_files_through_a_new_reading() {
        let mut app = app(Vec::new());
        let mut track = library::Track {
            path: "/music/a/one.mp3".into(),
            title: "One".into(),
            artist: "Someone".into(),
            album: "a".into(),
            kind: Kind::Audio,
            added: 1,
            meta: Default::default(),
        };
        app.set_tracks(vec![track.clone()]);
        let key = app.catalog.albums[0].key.clone();
        app.open_page(pages::Page::Album(key));
        track.album = "First".into();
        track.meta.album_artist = "Someone".into();
        app.set_tracks(vec![track.clone()]);
        let Some(pages::Page::Album(key)) = app.pages.last() else { panic!("the album page closed") };
        assert_eq!(app.catalog.album(key).map(|a| a.key.name.as_str()), Some("First"));
        // another album takes the name the open one had
        let mut other = track.clone();
        other.path = "/music/a/two.mp3".into();
        track.album = "Renamed".into();
        app.set_tracks(vec![track, other]);
        let Some(pages::Page::Album(key)) = app.pages.last() else { panic!("the album page closed") };
        assert_eq!(app.catalog.album(key).map(|a| a.key.name.as_str()), Some("Renamed"));
    }

    #[test]
    fn a_history_file_that_cannot_be_written_is_reported() {
        // a file stands where the folder should be
        let under_a_file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml/plays.json");
        assert!(write_history(&under_a_file, &[1]).is_err());
    }

    #[test]
    fn a_new_video_does_not_show_the_last_picture() {
        let mut app = app(Vec::new());
        let (video, _commands) = engine::Engine::channel();
        app.video = Some(video);
        let pending = std::sync::Arc::default();
        let frame = || video::Out::Frame(cosmic::widget::image::Handle::from_rgba(1, 1, vec![0; 4]), video::Ticket::take(&pending));
        let item = |n: &str| Item::new(n.into(), String::new(), format!("/videos/{n}.mkv"), Kind::Video);
        app.start_item(None, item("a"), false);
        app.engine_event(engine::Event::Started);
        app.video_out(frame());
        assert!(app.frame.is_some());
        app.start_item(None, item("b"), false);
        assert!(app.video_on && app.frame.is_none());
        // one still on its way from the first video
        app.video_out(frame());
        assert!(app.frame.is_none());
        app.engine_event(engine::Event::Started);
        app.video_out(frame());
        assert!(app.frame.is_some());
    }

    #[test]
    fn a_launch_video_plays_when_the_music_engine_failed() {
        for failure_first in [true, false] {
            // an address, so the test never writes the play counts to disk
            let mut app = app(vec!["https://example.org/clip.mkv".into()]);
            let (video, _commands) = engine::Engine::channel();
            let ready = video::Out::Event(engine::Event::Ready(video));
            if failure_first {
                app.engine_event(engine::Event::Failed("no mpv".into()));
                app.video_out(ready);
            } else {
                app.video_out(ready);
                app.engine_event(engine::Event::Failed("no mpv".into()));
            }
            assert!(app.video_on);
            assert_eq!(app.playing.as_ref().map(|i| i.target.as_str()), Some("https://example.org/clip.mkv"));
        }
    }

    #[test]
    fn media_keys_still_reach_a_video_after_the_queue_was_cleared() {
        let mut app = app(Vec::new());
        let (video, mut commands) = engine::Engine::channel();
        app.video = Some(video);
        let item = Item::new("clip".into(), String::new(), "/videos/clip.mkv".into(), Kind::Video);
        app.queue = vec![item.clone()];
        app.start_item(Some(0), item, false);
        let _ = app.do_action(Action::ClearQueue);
        assert!(app.mpris_state().has_media);
        // something added afterwards does not take over from what is on
        app.queue.push(Item::new("next".into(), String::new(), "/videos/next.mkv".into(), Kind::Video));
        while commands.try_recv().is_ok() {}
        let _ = app.mpris_cmd(mpris::Cmd::Pause);
        let sent: Vec<_> = std::iter::from_fn(|| commands.try_recv().ok()).collect();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0[0], json!("cycle"));
        assert_eq!(app.playing.as_ref().map(|i| i.target.as_str()), Some("/videos/clip.mkv"));
    }

    #[test]
    fn file_addresses_are_decoded() {
        assert_eq!(open_target("file:///home/a/My%20Song.mp3"), "/home/a/My Song.mp3");
        assert_eq!(open_target("file://localhost/home/a/b.mp3"), "/home/a/b.mp3");
        assert_eq!(open_target("/home/a/100%.mp3"), "/home/a/100%.mp3");
        assert_eq!(open_target("https://example.org/a%20b"), "https://example.org/a%20b");
        // a stray or cut-off escape is left alone
        assert_eq!(percent_decode("a%2"), "a%2");
        assert_eq!(percent_decode("a%zzb"), "a%zzb");
        assert_eq!(percent_decode("%C3%A9"), "\u{e9}");
    }

    #[test]
    fn only_a_leading_tilde_is_the_home_folder() {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/root"));
        assert_eq!(expand_tilde("~/Music"), home.join("Music"));
        assert_eq!(expand_tilde("/music/~backup/a.mp3"), PathBuf::from("/music/~backup/a.mp3"));
        assert_eq!(expand_tilde("~other/a.mp3"), PathBuf::from("~other/a.mp3"));
    }

    #[test]
    fn exported_targets_are_absolute() {
        assert_eq!(absolute_target("/a/b.mp3"), "/a/b.mp3");
        assert_eq!(absolute_target("http://x.example/s"), "http://x.example/s");
        let rel = absolute_target("b.mp3");
        assert!(Path::new(&rel).is_absolute() && rel.ends_with("b.mp3"));
    }

    #[test]
    fn network_items_are_marked() {
        assert!(Item::new("a".into(), String::new(), "https://x.example/s".into(), Kind::Audio).stream);
        assert!(!Item::new("a".into(), String::new(), "/home/a/b.mp3".into(), Kind::Audio).stream);
    }
}
