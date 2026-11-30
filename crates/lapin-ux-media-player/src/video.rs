//! Video inside the player window (#222): libmpv with hardware decoding.
//!
//! iced draws with wgpu and cannot share an OpenGL context with libmpv, so there
//! are two ways to the screen. In the usual one mpv decodes (on the graphics card
//! when that is on) and its software render API hands every frame back as plain
//! pixels, which the window shows with an image widget. In the experimental one
//! (`direct.rs`, off unless asked for) mpv draws on the graphics card: in full
//! screen the picture goes to the screen as a buffer on a surface of its own, and
//! in a window it is read back for the same image widget. If that cannot start,
//! the usual way is used. Music and radio never come here; they stay on the mpv
//! process in `engine.rs`.
//!
//! One thread owns the libmpv handle and the render context. Everything the
//! window needs to know goes out as the same `engine::Event`s the music engine
//! sends, so the rest of the app does not care which engine plays.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};
use std::time::Duration;

use cosmic::iced::platform_specific::shell::subsurface_widget::SubsurfaceBuffer;
use cosmic::iced::{Subscription, stream};
use libmpv2_sys as ffi;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::direct::Direct;
use crate::engine::{self, Engine, Event};

/// One picture for the window.
#[derive(Debug, Clone)]
pub enum Picture {
    /// Plain pixels, already scaled to the size the window asked for.
    Image(cosmic::widget::image::Handle),
    /// A graphics-card buffer, shown on a surface of its own in full screen.
    Surface(SubsurfaceBuffer),
}

/// What the video engine sends to the window.
#[derive(Debug, Clone)]
pub enum Out {
    Event(Event),
    /// The newest picture.
    Frame(Picture, Arc<Ticket>),
    /// Sent as an engine starts: true when mpv draws on the graphics card.
    Direct(bool),
    /// libmpv could not start; the window falls back to mpv's own window.
    Unavailable(String),
}

// ---- pure parts (tested without libmpv) ------------------------------------

/// How long the control bar stays after the last movement or key press.
pub const BAR_HIDE_AFTER: Duration = Duration::from_secs(3);

/// The bar shows while paused, and for `BAR_HIDE_AFTER` after any activity.
pub fn bar_visible(paused: bool, since_activity: Duration) -> bool {
    paused || since_activity < BAR_HIDE_AFTER
}

/// Methods that give mpv a graphics-card surface it can only hand on without
/// copying. The software render API has no such surface, so there these are
/// switched to their `-copy` form, which decodes on the card and copies the
/// picture back. Drawing on the card takes the surface as it is.
const ZERO_COPY_ONLY: &[&str] = &["vaapi", "nvdec", "cuda", "vdpau", "d3d11va", "dxva2", "videotoolbox", "mediacodec"];

/// The `hwdec` value to start with.
pub fn hwdec_start(gpu: bool) -> &'static str {
    if gpu { "auto-safe" } else { "no" }
}

/// `-copy` form of a zero-copy-only method, or None when nothing needs changing.
pub fn copy_variant(current: &str) -> Option<String> {
    ZERO_COPY_ONLY.contains(&current).then(|| format!("{current}-copy"))
}

/// What to do after mpv reports the decoder it picked (`hwdec-current`).
/// `gpu` is the Settings switch; `retried` is true once the generic copy
/// choice was already tried for this file; `on_card` is true when mpv draws on
/// the graphics card. Returns the new `hwdec` value.
pub fn hwdec_next(gpu: bool, current: &str, retried: bool, on_card: bool) -> Option<String> {
    if !gpu {
        return None;
    }
    if let Some(copy) = copy_variant(current) {
        return (!on_card).then_some(copy);
    }
    // Nothing on the card could be used directly: try the copy methods once.
    // An empty value only means libmpv has not decided yet.
    if current == "no" && !retried {
        return Some("auto-copy-safe".into());
    }
    None
}

/// Largest picture drawn: more pixels only cost time, the widget scales it.
const MAX_W: u32 = 1920;
const MAX_H: u32 = 1080;

/// The size mpv draws at for a box of `w` x `h` pixels: never empty, never
/// bigger than the cap, same shape as the box.
pub fn render_size(w: u32, h: u32) -> (u32, u32) {
    let (w, h) = (w.max(2), h.max(2));
    let scale = (MAX_W as f64 / w as f64).min(MAX_H as f64 / h as f64).min(1.0);
    let w = ((w as f64 * scale).round() as u32).max(2);
    let h = ((h as f64 * scale).round() as u32).max(2);
    // even sizes keep the picture from shifting by a pixel
    (w & !1, h & !1)
}

pub fn pack_size(w: u32, h: u32) -> u64 {
    ((w as u64) << 32) | h as u64
}

pub fn unpack_size(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, (v & 0xffff_ffff) as u32)
}

/// A rotation property as 0 to 359; 0 when mpv has none to give.
fn degrees(value: &Value) -> u16 {
    value.as_f64().map_or(0, |d| (d as i64).rem_euclid(360) as u16)
}

/// The turn a file asks for: what its pictures carry, else what the file says.
pub fn file_turn(frame: u16, track: u16) -> u16 {
    if frame != 0 { frame } else { track }
}

/// mpv's "rgb0" has no alpha, so the unused byte is whatever was in memory.
/// The picture is opaque.
pub fn make_opaque(pixels: &mut [u8]) {
    for px in pixels.chunks_exact_mut(4) {
        px[3] = 255;
    }
}

/// A property as the music engine's mapping expects it. `vid` is a string in
/// libmpv ("no", "auto" or a number), the music engine reads a number or false.
pub fn map_property(name: &str, value: &Value) -> Vec<Event> {
    match name {
        "vid" => {
            let on = match value {
                Value::String(s) => s != "no" && !s.is_empty(),
                Value::Number(_) => true,
                _ => false,
            };
            vec![Event::HasVideo(on)]
        }
        "track-list" => vec![Event::Tracks(parse_tracks(value.as_str().unwrap_or("")))],
        "chapter-list" => vec![Event::Chapters(parse_chapters(value.as_str().unwrap_or("")))],
        "chapter" => vec![Event::Chapter(value.as_f64().map_or(-1, |c| c as i64))],
        "video-dec-params/rotate" => vec![Event::FrameRotation(degrees(value))],
        "current-tracks/video/demux-rotation" => vec![Event::TrackRotation(degrees(value))],
        "ab-loop-a" | "ab-loop-b" => vec![Event::LoopPoint(name.ends_with('b'), loop_is_set(value))],
        "metadata/by-key/Artist" => vec![Event::Artist(value.as_str().unwrap_or("").into())],
        "metadata/by-key/Album" => vec![Event::Album(value.as_str().unwrap_or("").into())],
        _ => engine::property(name, value),
    }
}

/// `ab-loop-a` and `ab-loop-b` read as text: "no" while unset, else the time.
pub fn loop_is_set(value: &Value) -> bool {
    match value {
        Value::String(s) => !s.is_empty() && s != "no",
        Value::Number(_) => true,
        _ => false,
    }
}

/// The chapters in libmpv's `chapter-list` (JSON text): title and start time.
pub fn parse_chapters(json_text: &str) -> Vec<(String, f64)> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json_text) else { return Vec::new() };
    items
        .iter()
        .map(|c| (c.get("title").and_then(Value::as_str).unwrap_or("").to_string(), c.get("time").and_then(Value::as_f64).unwrap_or(0.0)))
        .collect()
}

/// What a chapter is called in the menu: its title (or "Chapter N") and where it starts.
pub fn chapter_label(title: &str, time: f64, number: usize) -> String {
    let secs = time.max(0.0) as u64;
    let at = if secs >= 3600 { format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60) } else { format!("{}:{:02}", secs / 60, secs % 60) };
    if title.trim().is_empty() { format!("Chapter {number}  {at}") } else { format!("{}  {at}", title.trim()) }
}

/// The A-B loop button: what pressing it does next (mpv's `ab-loop` cycles
/// start, end, clear).
pub fn loop_label(a: bool, b: bool) -> &'static str {
    match (a, b) {
        (false, false) => "Repeat a part: set the start",
        (true, false) => "Repeat a part: set the end",
        _ => "Repeat a part: stop",
    }
}

/// Speeds offered in the speed menu.
pub const SPEEDS: [f64; 7] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0];

/// A speed as text: "1x", "0.75x", "1.25x".
pub fn speed_label(speed: f64) -> String {
    let s = format!("{:.2}", (speed * 100.0).round() / 100.0);
    format!("{}x", s.trim_end_matches('0').trim_end_matches('.'))
}

/// Subtitle colours offered in the Adjust panel: name and `sub-color` value.
pub const SUB_COLORS: [(&str, &str); 4] = [("White", "#FFFFFF"), ("Yellow", "#FFFF00"), ("Cyan", "#00FFFF"), ("Green", "#00FF00")];

/// Picture shapes offered in the Adjust panel: name and `video-aspect-override` value (-1 keeps the file's own).
pub const ASPECTS: [(&str, &str); 5] = [("Original", "-1"), ("16:9", "16:9"), ("4:3", "4:3"), ("21:9", "21:9"), ("1:1", "1:1")];

/// Text encodings for subtitle files: name and `sub-codepage` value. Auto lets mpv detect it.
pub const ENCODINGS: [(&str, &str); 9] = [
    ("Auto", "auto"),
    ("Unicode (UTF-8)", "utf-8"),
    ("Western European", "cp1252"),
    ("Central European", "cp1250"),
    ("Cyrillic", "cp1251"),
    ("Greek", "cp1253"),
    ("Turkish", "cp1254"),
    ("Japanese", "shift_jis"),
    ("Chinese", "gbk"),
];

/// The next entry in a list of choices, wrapping around.
pub fn next_index(current: usize, len: usize) -> usize {
    if len == 0 { 0 } else { (current + 1) % len }
}

/// Picture rotation after one more turn of 90 degrees clockwise.
pub fn rotate_next(degrees: u16) -> u16 {
    (degrees % 360 + 90) % 360
}

/// The turn the window has to give the picture: what the file asks for plus the
/// Rotate button. libmpv's software renderer draws frames as they come, so both
/// are done by the video filter. A file turn that is not a quarter turn is not
/// applied, so only the button counts for those.
pub fn picture_turn(file: u16, user: u16) -> u16 {
    let file = if file % 90 == 0 { file % 360 } else { 0 };
    (file + user % 360) % 360
}

/// A colour control, from -100 to 100 with 0 as the file's own picture.
/// The software renderer ignores mpv's colour settings, so these are a video
/// filter too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colour {
    Brightness,
    Contrast,
    Saturation,
    Gamma,
    Hue,
}

/// The order of the controls, and of the values given to `picture_filter`.
pub const COLOURS: [Colour; 5] = [Colour::Brightness, Colour::Contrast, Colour::Saturation, Colour::Gamma, Colour::Hue];

impl Colour {
    pub fn name(self) -> &'static str {
        match self {
            Colour::Brightness => "Brightness",
            Colour::Contrast => "Contrast",
            Colour::Saturation => "Saturation",
            Colour::Gamma => "Gamma",
            Colour::Hue => "Hue",
        }
    }

    /// mpv's own setting for this control, used when it draws on the graphics card.
    pub fn property(self) -> &'static str {
        match self {
            Colour::Brightness => "brightness",
            Colour::Contrast => "contrast",
            Colour::Saturation => "saturation",
            Colour::Gamma => "gamma",
            Colour::Hue => "hue",
        }
    }
}

/// One press of the minus (`dir` < 0) or plus (`dir` > 0) button; 0 resets.
pub fn colour_step(value: i16, dir: i8) -> i16 {
    if dir == 0 {
        0
    } else {
        value.saturating_add(10 * i16::from(dir.signum())).clamp(-100, 100)
    }
}

pub fn colour_label(value: i16) -> String {
    if value == 0 { "0".to_string() } else { format!("{value:+}") }
}

/// mpv's `vf` setting for a picture turned `turn` degrees clockwise with these
/// colour changes (in `COLOURS` order). Empty when the picture needs neither.
pub fn picture_filter(turn: u16, colours: &[i16; 5]) -> String {
    let mut steps = Vec::new();
    match turn % 360 {
        90 => steps.push("transpose=clock".to_string()),
        180 => steps.push("hflip,vflip".to_string()),
        270 => steps.push("transpose=cclock".to_string()),
        _ => {}
    }
    let [brightness, contrast, saturation, gamma, hue] = colours.map(|v| f64::from(v.clamp(-100, 100)) / 100.0);
    if colours[..4].iter().any(|&v| v != 0) {
        steps.push(format!(
            "eq=contrast={:.2}:brightness={:.3}:saturation={:.2}:gamma={:.3}",
            1.0 + contrast,
            brightness / 2.0,
            1.0 + saturation,
            gamma.exp2()
        ));
    }
    if colours[4] != 0 {
        steps.push(format!("hue=h={:.0}", hue * 180.0));
    }
    if steps.is_empty() { String::new() } else { format!("lavfi=[{}]", steps.join(",")) }
}

/// How the picture is resized to the window: name, then mpv's `sws-allow-zimg`
/// and `sws-scaler`. A chosen scaler only counts with zimg off.
pub const SCALINGS: [(&str, &str, &str); 4] =
    [("Automatic", "yes", "lanczos"), ("Fast", "no", "fast-bilinear"), ("Smooth", "no", "bicubic"), ("Sharp", "no", "lanczos")];

/// The saved scaling choice's place in `SCALINGS`; anything unknown is Automatic.
pub fn scaling_index(name: &str) -> usize {
    SCALINGS.iter().position(|s| s.0 == name).unwrap_or(0)
}

/// The audio, subtitle and video tracks in libmpv's `track-list` (JSON text).
/// Cover pictures in a music file are not video tracks. Anything unreadable is left out.
pub fn parse_tracks(json_text: &str) -> Vec<engine::Track> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json_text) else { return Vec::new() };
    items
        .iter()
        .filter_map(|t| {
            let kind = match t.get("type")?.as_str()? {
                "audio" => engine::TrackKind::Audio,
                "sub" => engine::TrackKind::Subtitle,
                "video" if !t.get("albumart").and_then(Value::as_bool).unwrap_or(false) => engine::TrackKind::Video,
                _ => return None,
            };
            let text = |k: &str| t.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            Some(engine::Track { id: t.get("id")?.as_i64()?, kind, title: text("title"), lang: text("lang"), selected: t.get("selected").and_then(Value::as_bool).unwrap_or(false) })
        })
        .collect()
}

/// What a track is called in the menu: its title and language when the file
/// has them, else "Track N".
pub fn track_label(t: &engine::Track, number: usize) -> String {
    match (t.title.is_empty(), t.lang.is_empty()) {
        (false, false) => format!("{} ({})", t.title, t.lang),
        (false, true) => t.title.clone(),
        (true, false) => t.lang.clone(),
        (true, true) => format!("Track {number}"),
    }
}

/// Why a file ended, as the music engine tells it: a finished file is `None`,
/// a failure carries libmpv's words, a stop or quit that we asked for is not an event.
pub fn end_event(reason: u32, error_text: impl FnOnce() -> String) -> Option<Event> {
    match reason {
        0 => Some(Event::Ended { error: None }),
        4 => Some(Event::Ended { error: Some(error_text()) }),
        _ => None,
    }
}

/// Which mpv setting the "Adjust" panel changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tune {
    SubDelay,
    AudioDelay,
    SubScale,
    /// 0 is the top of the picture, 100 the bottom.
    SubPos,
}

impl Tune {
    pub fn property(self) -> &'static str {
        match self {
            Tune::SubDelay => "sub-delay",
            Tune::AudioDelay => "audio-delay",
            Tune::SubScale => "sub-scale",
            Tune::SubPos => "sub-pos",
        }
    }
    pub fn default_value(self) -> f64 {
        match self {
            Tune::SubScale => 1.0,
            Tune::SubPos => 100.0,
            _ => 0.0,
        }
    }
    /// One press of the minus (`dir` < 0) or plus (`dir` > 0) button; 0 resets.
    pub fn step(self, value: f64, dir: i8) -> f64 {
        if dir == 0 {
            return self.default_value();
        }
        let d = f64::from(dir.signum());
        if self == Tune::SubPos {
            return ((value / 5.0).round() * 5.0 + d * 5.0).clamp(0.0, 100.0);
        }
        let (lo, hi) = if self == Tune::SubScale { (0.3, 3.0) } else { (-60.0, 60.0) };
        // tenths, rounded, so repeated presses never drift (0.1 + 0.2 style sums)
        (((value * 10.0).round() / 10.0 + d / 10.0).clamp(lo, hi) * 10.0).round() / 10.0
    }
    pub fn label(self, value: f64) -> String {
        if self == Tune::SubPos {
            format!("{}%", value.round() as i64)
        } else if self == Tune::SubScale {
            format!("{}%", (value * 100.0).round() as i64)
        } else {
            let v = (value * 10.0).round() / 10.0;
            if v == 0.0 { "0 s".to_string() } else { format!("{v:+.1} s") }
        }
    }
}


/// Command arguments as libmpv wants them: text. `true` becomes "yes".
pub fn arg_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "yes".into(),
        Value::Bool(false) => "no".into(),
        other => other.to_string(),
    }
}

/// Property observed from libmpv: name and the format it is read in.
#[derive(Clone, Copy)]
enum Kind {
    Flag,
    Double,
    Text,
}

const OBSERVED: &[(&str, Kind)] = &[
    ("pause", Kind::Flag),
    ("time-pos", Kind::Double),
    ("duration", Kind::Double),
    ("volume", Kind::Double),
    ("mute", Kind::Flag),
    ("speed", Kind::Double),
    ("media-title", Kind::Text),
    ("vid", Kind::Text),
    ("track-list", Kind::Text),
    ("chapter-list", Kind::Text),
    ("chapter", Kind::Double),
    ("ab-loop-a", Kind::Text),
    ("ab-loop-b", Kind::Text),
    ("hwdec-current", Kind::Text),
    ("video-dec-params/rotate", Kind::Double),
    ("current-tracks/video/demux-rotation", Kind::Double),
    ("metadata/by-key/Artist", Kind::Text),
    ("metadata/by-key/Album", Kind::Text),
    // the statistics (info::STATS)
    ("file-format", Kind::Text),
    ("video-codec", Kind::Text),
    ("video-params/w", Kind::Text),
    ("video-params/h", Kind::Text),
    ("container-fps", Kind::Text),
    ("video-bitrate", Kind::Text),
    ("frame-drop-count", Kind::Text),
    ("decoder-frame-drop-count", Kind::Text),
    ("audio-codec-name", Kind::Text),
    ("audio-params/samplerate", Kind::Text),
    ("audio-params/channel-count", Kind::Text),
    ("audio-bitrate", Kind::Text),
];

/// Whether the window follows this property.
#[cfg(test)]
pub(crate) fn observes(name: &str) -> bool {
    OBSERVED.iter().any(|(n, _)| *n == name)
}

// ---- libmpv thread ----------------------------------------------------------

enum Msg {
    Cmd(Vec<Value>, Option<u64>),
    /// libmpv has events or a new frame; look.
    Wake,
    Quit,
}

/// Frames waiting between the thread and the window; more are not drawn.
const MAX_PENDING_FRAMES: usize = 2;
/// Failed pictures in a row before the engine is given up (about three seconds
/// when only the timeout retries, less while a video plays).
const MAX_FAILED_DRAWS: u32 = 30;

/// One picture on its way to the window. Dropping it frees its place in line,
/// so pictures still waiting in the window's own queue stay counted.
#[derive(Debug)]
pub struct Ticket(Arc<AtomicUsize>);

impl Ticket {
    pub(crate) fn take(pending: &Arc<AtomicUsize>) -> Arc<Ticket> {
        pending.fetch_add(1, Ordering::Relaxed);
        Arc::new(Ticket(pending.clone()))
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// What to do with libmpv's picture on this turn.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Draw {
    Nothing,
    Skip,
    Picture,
}

/// libmpv waits for every new picture to be taken, so one the window has no
/// room for is still taken, without drawing it, and drawn later.
fn draw_plan(fresh: bool, owed: bool, resized: bool, hidden: bool, full: bool) -> Draw {
    if hidden || full {
        if fresh { Draw::Skip } else { Draw::Nothing }
    } else if fresh || owed || resized {
        Draw::Picture
    } else {
        Draw::Nothing
    }
}

/// Keeps events in order and only the newest picture of a batch. The picture
/// goes out before any event that followed it.
fn coalesce(batch: Vec<Out>) -> Vec<Out> {
    let mut out = Vec::with_capacity(batch.len());
    let mut newest = None;
    for item in batch {
        if matches!(item, Out::Frame(..)) {
            newest = Some(item);
        } else {
            out.extend(newest.take());
            out.push(item);
        }
    }
    out.extend(newest);
    out
}

struct Shared {
    out: mpsc::UnboundedSender<Out>,
    pending: Arc<AtomicUsize>,
    size: Arc<AtomicU64>,
    /// Set by the window while it is in full screen.
    full: Arc<AtomicBool>,
}

unsafe extern "C" fn wake_cb(d: *mut c_void) {
    // SAFETY: `d` is the boxed Sender the thread owns; it is dropped after libmpv.
    let tx = unsafe { &*(d as *const std_mpsc::Sender<Msg>) };
    let _ = tx.send(Msg::Wake);
}

fn error_text(code: c_int) -> String {
    // SAFETY: mpv_error_string returns a static C string.
    unsafe { CStr::from_ptr(ffi::mpv_error_string(code)) }.to_string_lossy().into_owned()
}

struct Player {
    h: *mut ffi::mpv_handle,
    rc: *mut ffi::mpv_render_context,
    gpu: bool,
    retried: bool,
    /// A file is between its start and end events.
    file_open: bool,
    /// A picture was taken without being drawn and still has to be shown.
    owed: bool,
    /// Pictures in a row that mpv could not draw.
    failed_draws: u32,
    /// The picture mpv draws into: `u32` so that it starts on the 4-byte
    /// boundary the `rgb0` format needs.
    buf: Vec<u32>,
    last: (u32, u32),
    /// The renderer on the graphics card, when pictures are drawn there. It
    /// outlives `rc`, which `drop` frees first.
    card: Option<Direct>,
    /// The last turn sent pictures to the screen as they are.
    on_screen: bool,
}

impl Player {
    fn start(gpu: bool, wake: *mut c_void, mut card: Option<Direct>) -> Result<Player, String> {
        // SAFETY: plain libmpv calls on a handle we own; every failure path frees it.
        unsafe {
            let h = ffi::mpv_create();
            if h.is_null() {
                return Err("The video engine (libmpv) could not start.".into());
            }
            let conf = engine::config_dir().join("mpv");
            let _ = std::fs::create_dir_all(&conf);
            let opts: [(&str, String); 15] = [
                // Our own folder: the user's ~/.config/mpv is neither read nor changed.
                ("config", "no".into()),
                ("config-dir", conf.display().to_string()),
                ("vo", "libmpv".into()),
                ("hwdec", hwdec_start(gpu).into()),
                // A fallback picked for one file is undone before the next one loads.
                ("reset-on-next-file", "hwdec,speed,ab-loop-a,ab-loop-b".into()),
                ("idle", "yes".into()),
                ("keep-open", "no".into()),
                ("osc", "no".into()),
                ("input-default-bindings", "no".into()),
                ("input-vo-keyboard", "no".into()),
                ("load-scripts", "no".into()),
                ("terminal", "no".into()),
                ("audio-display", "no".into()),
                ("audio-client-name", "Lapin Media Player".into()),
                ("sub-auto", "fuzzy".into()),
            ];
            // The software renderer cannot turn a picture, so mpv is told to leave
            // the turn alone and the app's own picture filter does it. The card
            // renderer turns pictures itself.
            let turn = card.is_none().then(|| ("video-rotate", "no".to_string()));
            for (k, v) in opts.iter().chain(turn.as_ref()) {
                let (k, v) = (CString::new(*k).unwrap(), CString::new(v.as_str()).unwrap_or_default());
                // An option an older libmpv does not know is not a reason to give up.
                ffi::mpv_set_option_string(h, k.as_ptr(), v.as_ptr());
            }
            let rc = ffi::mpv_initialize(h);
            if rc < 0 {
                ffi::mpv_terminate_destroy(h);
                return Err(format!("The video engine (libmpv) could not start ({}).", error_text(rc)));
            }
            let created = match &mut card {
                Some(card) => card.render_context(h),
                None => software_context(h),
            };
            let ctx = match created {
                Ok(ctx) if !ctx.is_null() => ctx,
                failed => {
                    ffi::mpv_terminate_destroy(h);
                    let code = failed.err().unwrap_or_default();
                    return Err(format!("The video engine could not draw pictures ({}).", error_text(code)));
                }
            };
            ffi::mpv_set_wakeup_callback(h, Some(wake_cb), wake);
            ffi::mpv_render_context_set_update_callback(ctx, Some(wake_cb), wake);
            for (i, (name, kind)) in OBSERVED.iter().enumerate() {
                let n = CString::new(*name).unwrap();
                let f = match kind {
                    Kind::Flag => ffi::mpv_format_MPV_FORMAT_FLAG,
                    Kind::Double => ffi::mpv_format_MPV_FORMAT_DOUBLE,
                    Kind::Text => ffi::mpv_format_MPV_FORMAT_STRING,
                };
                ffi::mpv_observe_property(h, i as u64 + 1, n.as_ptr(), f);
            }
            Ok(Player { h, rc: ctx, gpu, retried: false, file_open: false, owed: false, failed_draws: 0, buf: Vec::new(), last: (0, 0), card, on_screen: false })
        }
    }

    fn command(&self, args: &[Value], id: Option<u64>, out: &Shared) {
        let Some(first) = args.first().and_then(Value::as_str) else { return };
        let text: Vec<CString> = args.iter().map(|a| CString::new(arg_text(a).replace('\0', "")).unwrap_or_default()).collect();
        // SAFETY: the pointers live in `text` for the whole call; the list ends with null.
        let rc = unsafe {
            if first == "set_property" && text.len() == 3 {
                ffi::mpv_set_property_string(self.h, text[1].as_ptr(), text[2].as_ptr())
            } else if first == "observe_property" {
                0 // this engine observes its own list
            } else {
                let mut argv: Vec<*const c_char> = text.iter().map(|c| c.as_ptr()).collect();
                argv.push(std::ptr::null());
                ffi::mpv_command(self.h, argv.as_mut_ptr())
            }
        };
        let reply = match id {
            Some(id) if rc < 0 => Event::Rejected { id, why: error_text(rc) },
            Some(crate::engine::SHOT_ID) => Event::ShotSaved,
            _ => return,
        };
        let _ = out.out.send(Out::Event(reply));
    }

    fn set_hwdec(&self, value: &str) {
        let (k, v) = (CString::new("hwdec").unwrap(), CString::new(value).unwrap_or_default());
        // SAFETY: valid C strings, handle alive.
        unsafe { ffi::mpv_set_property_string(self.h, k.as_ptr(), v.as_ptr()) };
    }

    /// Passes on what happened. `false` once libmpv has shut down.
    fn events(&mut self, out: &Shared) -> bool {
        loop {
            // SAFETY: the event is valid until the next wait_event call.
            let ev = unsafe { &*ffi::mpv_wait_event(self.h, 0.0) };
            match ev.event_id {
                ffi::mpv_event_id_MPV_EVENT_NONE => break,
                ffi::mpv_event_id_MPV_EVENT_SHUTDOWN => return false,
                ffi::mpv_event_id_MPV_EVENT_START_FILE => {
                    self.retried = false;
                    self.file_open = true;
                    let _ = out.out.send(Out::Event(Event::Started));
                }
                ffi::mpv_event_id_MPV_EVENT_FILE_LOADED => {
                    let _ = out.out.send(Out::Event(Event::Loaded));
                }
                ffi::mpv_event_id_MPV_EVENT_END_FILE => {
                    self.file_open = false;
                    // SAFETY: END_FILE events carry an mpv_event_end_file.
                    let end = unsafe { &*(ev.data as *const ffi::mpv_event_end_file) };
                    if let Some(e) = end_event(end.reason, || error_text(end.error)) {
                        let _ = out.out.send(Out::Event(e));
                    }
                }
                ffi::mpv_event_id_MPV_EVENT_PROPERTY_CHANGE => {
                    // SAFETY: PROPERTY_CHANGE events carry an mpv_event_property.
                    let p = unsafe { &*(ev.data as *const ffi::mpv_event_property) };
                    let name = unsafe { CStr::from_ptr(p.name) }.to_string_lossy().into_owned();
                    let value = unsafe { read_value(p) };
                    for e in map_property(&name, &value) {
                        let _ = out.out.send(Out::Event(e));
                    }
                    if name == "hwdec-current" {
                        let now = value.as_str().unwrap_or("");
                        // Only while a file is open does "no" mean the card was refused.
                        if let Some(next) = hwdec_next(self.gpu && self.file_open, now, self.retried, self.card.is_some()) {
                            if next == "auto-copy-safe" {
                                self.retried = true;
                            }
                            self.set_hwdec(&next);
                        }
                    }
                }
                _ => {}
            }
        }
        true
    }

    /// Draws the newest frame when libmpv has one, or the old one again when
    /// the box changed size. `false` once drawing keeps failing.
    fn draw(&mut self, out: &Shared) -> bool {
        // SAFETY: render context alive.
        let flags = unsafe { ffi::mpv_render_context_update(self.rc) };
        let fresh = flags & ffi::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as u64 != 0;
        let (bw, bh) = unpack_size(out.size.load(Ordering::Relaxed));
        let hidden = bw == 0 || bh == 0;
        let size = if hidden { self.last } else { render_size(bw, bh) };
        let on_screen = out.full.load(Ordering::Relaxed) && self.card.as_ref().is_some_and(Direct::surfaces);
        if on_screen != self.on_screen {
            // The other kind of picture is wanted, even of a paused video.
            self.on_screen = on_screen;
            self.owed = true;
            if let Some(card) = self.card.as_mut().filter(|_| !on_screen) {
                card.rest();
            }
        }
        let mut full = out.pending.load(Ordering::Relaxed) >= MAX_PENDING_FRAMES;
        if on_screen && !hidden && !full {
            // Every buffer may still be on its way to the screen.
            full = self.card.as_mut().is_some_and(|card| !card.ready(size));
        }
        match draw_plan(fresh, self.owed, size != self.last, hidden, full) {
            Draw::Nothing => {}
            Draw::Skip => self.skip(),
            Draw::Picture => self.picture(size, out),
        }
        self.failed_draws < MAX_FAILED_DRAWS
    }

    fn skip(&mut self) {
        let mut yes: c_int = 1;
        let mut params = [
            ffi::mpv_render_param { type_: ffi::mpv_render_param_type_MPV_RENDER_PARAM_SKIP_RENDERING, data: &mut yes as *mut c_int as *mut c_void },
            ffi::mpv_render_param { type_: ffi::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
        ];
        // SAFETY: with skipping set libmpv reads no target; `yes` outlives the call.
        unsafe { ffi::mpv_render_context_render(self.rc, params.as_mut_ptr()) };
        self.owed = true;
    }

    fn picture(&mut self, size: (u32, u32), out: &Shared) {
        // Nothing has been shown yet, so there is no size to draw an owed picture at.
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        let picture = match &mut self.card {
            Some(card) if self.on_screen => card.screen(self.rc, size).map(Picture::Surface),
            Some(card) => card.copy(self.rc, size, &mut self.buf).then(|| image(size, &mut self.buf)),
            None => software_picture(self.rc, size, &mut self.buf).then(|| image(size, &mut self.buf)),
        };
        let Some(picture) = picture else {
            // still due, so the next message or timeout tries again, paused or not
            self.owed = true;
            self.failed_draws += 1;
            return;
        };
        self.failed_draws = 0;
        self.last = size;
        self.owed = false;
        let _ = out.out.send(Out::Frame(picture, Ticket::take(&out.pending)));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: the render context goes first, then the handle (libmpv's rule).
        unsafe {
            ffi::mpv_render_context_free(self.rc);
            ffi::mpv_terminate_destroy(self.h);
        }
    }
}

/// libmpv's renderer that hands pictures back as plain pixels.
///
/// # Safety
/// `h` must be a live, initialised libmpv handle. The context must be freed
/// before the handle is destroyed.
unsafe fn software_context(h: *mut ffi::mpv_handle) -> Result<*mut ffi::mpv_render_context, c_int> {
    let mut ctx: *mut ffi::mpv_render_context = std::ptr::null_mut();
    let mut params = [
        ffi::mpv_render_param { type_: ffi::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE, data: ffi::MPV_RENDER_API_TYPE_SW.as_ptr() as *mut c_void },
        ffi::mpv_render_param { type_: ffi::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
    ];
    // SAFETY: the parameters outlive the call.
    let rc = unsafe { ffi::mpv_render_context_create(&mut ctx, h, params.as_mut_ptr()) };
    if rc < 0 { Err(rc) } else { Ok(ctx) }
}

/// Draws the current picture as plain pixels into `pixels`; false on failure.
fn software_picture(rc: *mut ffi::mpv_render_context, size: (u32, u32), pixels: &mut Vec<u32>) -> bool {
    let (w, h) = size;
    pixels.resize(w as usize * h as usize, 0);
    let mut dims = [w as c_int, h as c_int];
    let mut stride: usize = w as usize * 4;
    let format = b"rgb0\0";
    let mut params = [
        ffi::mpv_render_param { type_: ffi::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE, data: dims.as_mut_ptr() as *mut c_void },
        ffi::mpv_render_param { type_: ffi::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT, data: format.as_ptr() as *mut c_void },
        ffi::mpv_render_param { type_: ffi::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE, data: &mut stride as *mut usize as *mut c_void },
        ffi::mpv_render_param { type_: ffi::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER, data: pixels.as_mut_ptr() as *mut c_void },
        ffi::mpv_render_param { type_: ffi::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
    ];
    // SAFETY: the render context is alive, and the buffer holds w*h*4 aligned
    // bytes and stays put for the call.
    unsafe { ffi::mpv_render_context_render(rc, params.as_mut_ptr()) >= 0 }
}

/// The pixels in `pixels` (RGBA bytes, `size` of them) as a picture for the window.
fn image(size: (u32, u32), pixels: &mut [u32]) -> Picture {
    // SAFETY: the same memory as bytes, four to each element, all initialised.
    let bytes = unsafe { std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast::<u8>(), pixels.len() * 4) };
    make_opaque(bytes);
    Picture::Image(cosmic::widget::image::Handle::from_rgba(size.0, size.1, bytes.to_vec()))
}

/// Value of an observed property as JSON.
///
/// # Safety
/// `p` must come from a PROPERTY_CHANGE event that is still current.
unsafe fn read_value(p: &ffi::mpv_event_property) -> Value {
    if p.data.is_null() {
        return Value::Null;
    }
    match p.format {
        f if f == ffi::mpv_format_MPV_FORMAT_FLAG => json!(unsafe { *(p.data as *const c_int) } != 0),
        f if f == ffi::mpv_format_MPV_FORMAT_DOUBLE => json!(unsafe { *(p.data as *const f64) }),
        f if f == ffi::mpv_format_MPV_FORMAT_STRING => {
            let s = unsafe { *(p.data as *const *const c_char) };
            if s.is_null() { Value::Null } else { json!(unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()) }
        }
        _ => Value::Null,
    }
}

/// libmpv drawing on the graphics card when `nudge` asks for that and it can
/// start, drawing plain pixels otherwise. `nudge` is how the card says a buffer
/// came free.
fn start_player(gpu: bool, wake: *mut c_void, nudge: Option<std_mpsc::Sender<Msg>>) -> Result<Player, String> {
    if let Some(nudge) = nudge {
        let started = Direct::open(move || {
            let _ = nudge.send(Msg::Wake);
        })
        .and_then(|card| Player::start(gpu, wake, Some(card)));
        match started {
            Ok(player) => return Ok(player),
            Err(why) => tracing::warn!("video cannot be sent straight to the screen: {why}"),
        }
    }
    Player::start(gpu, wake, None)
}

/// The engine thread: starts libmpv, says it is ready, then serves it until
/// told to quit or libmpv shuts down by itself.
fn run(rx: std_mpsc::Receiver<Msg>, wake: *mut c_void, gpu: bool, nudge: Option<std_mpsc::Sender<Msg>>, engine: Engine, out: Shared) {
    let mut player = match start_player(gpu, wake, nudge) {
        Ok(p) => p,
        Err(why) => {
            let _ = out.out.send(Out::Unavailable(why));
            return;
        }
    };
    let _ = out.out.send(Out::Direct(player.card.is_some()));
    let _ = out.out.send(Out::Event(Event::Ready(engine)));
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Msg::Quit) | Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Msg::Cmd(args, id)) => player.command(&args, id, &out),
            Ok(Msg::Wake) => {
                if !player.events(&out) {
                    let _ = out.out.send(Out::Unavailable("The video engine stopped.".into()));
                    break;
                }
            }
            // A timeout is the moment to notice the box changed size.
            Err(std_mpsc::RecvTimeoutError::Timeout) => {}
        }
        // A new frame, or the same one again when the box changed size.
        if !player.draw(&out) {
            let _ = out.out.send(Out::Unavailable("The video picture could not be drawn.".into()));
            break;
        }
    }
}

/// A command from the app. `quit` ends the thread on purpose, so it must not
/// reach libmpv and come back as an engine that stopped by itself.
fn message(args: Vec<Value>, id: Option<u64>) -> Msg {
    if args.first().and_then(Value::as_str) == Some("quit") { Msg::Quit } else { Msg::Cmd(args, id) }
}

/// Tells the engine thread to stop when the subscription is dropped. libmpv's
/// callbacks hold a sender of their own, so the channel never closes by itself.
struct QuitOnDrop(std_mpsc::Sender<Msg>);

impl Drop for QuitOnDrop {
    fn drop(&mut self) {
        let _ = self.0.send(Msg::Quit);
    }
}

/// The video engine as an iced subscription. `gpu` is the Settings switch for
/// hardware decoding and `card` the one for sending pictures straight to the
/// screen. `size` is the box the picture is drawn for (see `pack_size`), written
/// by the view, and `full` is set while the window is in full screen.
pub fn subscription(gpu: bool, card: bool, size: Arc<AtomicU64>, full: Arc<AtomicBool>) -> Subscription<Out> {
    struct Key {
        gpu: bool,
        card: bool,
        size: Arc<AtomicU64>,
        full: Arc<AtomicBool>,
    }
    impl std::hash::Hash for Key {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            // a changed switch restarts the engine
            self.gpu.hash(state);
            self.card.hash(state);
        }
    }
    Subscription::run_with(Key { gpu, card, size, full }, |key| {
        let size = key.size.clone();
        let full = key.full.clone();
        let gpu = key.gpu;
        // drawing on the card is only for video the card also decodes
        let card = gpu && key.card;
        stream::channel(16, move |mut sink: futures::channel::mpsc::Sender<Out>| async move {
            use futures::SinkExt;
            let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Out>();
            let (tx, rx) = std_mpsc::channel::<Msg>();
            let (engine, mut cmds) = Engine::channel();
            let shared = Shared { out: out_tx, pending: Arc::new(AtomicUsize::new(0)), size, full };
            let nudge = card.then(|| tx.clone());
            let wake = Box::new(tx.clone());
            let thread = std::thread::Builder::new().name("lapin-video".into()).spawn(move || {
                // libmpv's callbacks point into `wake`; `run` destroys libmpv before returning.
                let pointer = &*wake as *const std_mpsc::Sender<Msg> as *mut c_void;
                run(rx, pointer, gpu, nudge, engine, shared);
                drop(wake);
            });
            if let Err(e) = thread {
                let _ = sink.send(Out::Unavailable(format!("The video engine could not start ({e})."))).await;
                std::future::pending::<()>().await;
                return;
            }
            let quit = QuitOnDrop(tx);
            let mut commands_open = true;
            loop {
                tokio::select! {
                    cmd = cmds.recv(), if commands_open => match cmd {
                        Some((args, id)) => { let _ = quit.0.send(message(args, id)); }
                        // Nobody can command it any more; keep reading what it still says.
                        None => {
                            commands_open = false;
                            let _ = quit.0.send(Msg::Quit);
                        }
                    },
                    item = out_rx.recv() => {
                        let Some(item) = item else { break };
                        let mut batch = vec![item];
                        while let Ok(more) = out_rx.try_recv() { batch.push(more); }
                        for it in coalesce(batch) {
                            let _ = sink.send(it).await;
                        }
                    }
                }
            }
            // The thread has ended: retire the command route.
            drop(cmds);
            std::future::pending::<()>().await;
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hwdec_follows_the_setting() {
        assert_eq!(hwdec_start(true), "auto-safe");
        assert_eq!(hwdec_start(false), "no");
    }

    #[test]
    fn a_requested_quit_ends_the_thread_without_asking_libmpv() {
        assert!(matches!(message(vec![serde_json::json!("quit")], None), Msg::Quit));
        assert!(matches!(message(vec![serde_json::json!("stop")], Some(3)), Msg::Cmd(_, Some(3))));
    }

    #[test]
    fn zero_copy_methods_get_a_copy_form() {
        assert_eq!(copy_variant("vaapi").as_deref(), Some("vaapi-copy"));
        assert_eq!(copy_variant("nvdec").as_deref(), Some("nvdec-copy"));
        assert_eq!(copy_variant("vaapi-copy"), None);
        assert_eq!(copy_variant("no"), None);
    }

    #[test]
    fn hwdec_next_changes_only_when_needed() {
        assert_eq!(hwdec_next(false, "vaapi", false, false), None);
        assert_eq!(hwdec_next(true, "vaapi", false, false).as_deref(), Some("vaapi-copy"));
        assert_eq!(hwdec_next(true, "vaapi-copy", false, false), None);
        assert_eq!(hwdec_next(true, "no", false, false).as_deref(), Some("auto-copy-safe"));
        assert_eq!(hwdec_next(true, "no", true, false), None);
        // Empty means nothing is decided yet, so it is not a refusal.
        assert_eq!(hwdec_next(true, "", false, false), None);
        // Drawing on the card takes the card's own surface, and still retries.
        assert_eq!(hwdec_next(true, "vaapi", false, true), None);
        assert_eq!(hwdec_next(true, "no", false, true).as_deref(), Some("auto-copy-safe"));
    }

    #[test]
    fn a_picture_is_taken_even_when_it_cannot_be_shown() {
        assert_eq!(draw_plan(true, false, false, true, false), Draw::Skip);
        assert_eq!(draw_plan(true, false, false, false, true), Draw::Skip);
        assert_eq!(draw_plan(false, true, true, false, true), Draw::Nothing);
        assert_eq!(draw_plan(false, true, false, false, false), Draw::Picture);
        assert_eq!(draw_plan(false, false, true, false, false), Draw::Picture);
        assert_eq!(draw_plan(false, false, false, false, false), Draw::Nothing);
    }

    #[test]
    fn a_batch_keeps_the_newest_picture_before_what_followed_it() {
        let pending = Arc::new(AtomicUsize::new(0));
        let frame = |n: u32| Out::Frame(Picture::Image(cosmic::widget::image::Handle::from_rgba(n, 1, vec![0; n as usize * 4])), Ticket::take(&pending));
        let batch = vec![frame(1), frame(2), Out::Event(Event::Loaded), frame(3)];
        assert_eq!(pending.load(Ordering::Relaxed), 3);
        let kept = coalesce(batch);
        assert!(matches!(kept.as_slice(), [Out::Frame(..), Out::Event(Event::Loaded), Out::Frame(..)]));
        // The replaced picture gave its place back; the kept ones hold theirs until dropped.
        assert_eq!(pending.load(Ordering::Relaxed), 2);
        drop(kept);
        assert_eq!(pending.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn bar_hides_after_three_seconds_unless_paused() {
        assert!(bar_visible(false, Duration::from_millis(2900)));
        assert!(!bar_visible(false, Duration::from_secs(3)));
        assert!(bar_visible(true, Duration::from_secs(60)));
    }

    #[test]
    fn render_size_is_capped_even_and_never_empty() {
        assert_eq!(render_size(0, 0), (2, 2));
        assert_eq!(render_size(800, 600), (800, 600));
        let (w, h) = render_size(3840, 2160);
        assert_eq!((w, h), (1920, 1080));
        let (w, h) = render_size(1001, 601);
        assert!(w % 2 == 0 && h % 2 == 0);
    }

    #[test]
    fn size_packs_and_unpacks() {
        assert_eq!(unpack_size(pack_size(1280, 720)), (1280, 720));
        assert_eq!(unpack_size(pack_size(0, 0)), (0, 0));
    }

    #[test]
    fn pixels_become_opaque() {
        let mut px = [1u8, 2, 3, 0, 4, 5, 6, 7];
        make_opaque(&mut px);
        assert_eq!(px, [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn properties_map_to_events() {
        assert!(matches!(map_property("vid", &json!("no"))[..], [Event::HasVideo(false)]));
        assert!(matches!(map_property("vid", &json!("auto"))[..], [Event::HasVideo(true)]));
        assert!(matches!(map_property("vid", &json!(1))[..], [Event::HasVideo(true)]));
        assert!(matches!(&map_property("metadata/by-key/Artist", &json!("A"))[..], [Event::Artist(a)] if a == "A"));
    }

    #[test]
    fn end_events() {
        assert!(matches!(end_event(0, String::new), Some(Event::Ended { error: None })));
        assert!(matches!(end_event(4, || "bad".into()), Some(Event::Ended { error: Some(e) }) if e == "bad"));
        assert!(end_event(2, String::new).is_none());
    }

    #[test]
    fn tracks_are_read_from_the_list() {
        let json = r#"[{"id":1,"type":"video","selected":true},
            {"id":1,"type":"audio","lang":"eng","title":"Stereo","selected":true},
            {"id":2,"type":"audio","lang":"fra"},
            {"id":1,"type":"sub","external":true},
            {"id":2,"type":"video","albumart":true},
            {"type":"sub"}]"#;
        let t = parse_tracks(json);
        assert_eq!(t.len(), 4);
        assert!(t[0].kind == engine::TrackKind::Video && t[0].selected && t[0].id == 1);
        assert!(t[1].kind == engine::TrackKind::Audio && t[1].selected);
        assert!(!t[2].selected && t[2].lang == "fra");
        assert!(t[3].kind == engine::TrackKind::Subtitle);
        assert!(parse_tracks("").is_empty());
        assert!(parse_tracks("{}").is_empty());
        assert!(matches!(&map_property("track-list", &json!("[]"))[..], [Event::Tracks(v)] if v.is_empty()));
    }

    #[test]
    fn chapters_loop_and_speed() {
        let c = parse_chapters(r#"[{"title":"Intro","time":0.0},{"title":"","time":65.4},{"time":3725}]"#);
        assert_eq!(c.len(), 3);
        assert_eq!(chapter_label(&c[0].0, c[0].1, 1), "Intro  0:00");
        assert_eq!(chapter_label(&c[1].0, c[1].1, 2), "Chapter 2  1:05");
        assert_eq!(chapter_label(&c[2].0, c[2].1, 3), "Chapter 3  1:02:05");
        assert!(parse_chapters("").is_empty());
        assert!(matches!(&map_property("chapter-list", &json!("[]"))[..], [Event::Chapters(v)] if v.is_empty()));
        assert!(matches!(map_property("chapter", &json!(2.0))[..], [Event::Chapter(2)]));
        assert!(matches!(map_property("chapter", &Value::Null)[..], [Event::Chapter(-1)]));
        assert!(matches!(map_property("video-dec-params/rotate", &json!(90.0))[..], [Event::FrameRotation(90)]));
        assert!(matches!(map_property("current-tracks/video/demux-rotation", &json!(-90.0))[..], [Event::TrackRotation(270)]));
        assert!(matches!(map_property("current-tracks/video/demux-rotation", &Value::Null)[..], [Event::TrackRotation(0)]));
        assert_eq!(file_turn(90, 180), 90);
        assert_eq!(file_turn(0, 180), 180);
        assert!(matches!(map_property("ab-loop-a", &json!("12.5"))[..], [Event::LoopPoint(false, true)]));
        assert!(matches!(map_property("ab-loop-b", &json!("no"))[..], [Event::LoopPoint(true, false)]));
        // one label for each of the three presses
        assert_eq!(loop_label(false, false), "Repeat a part: set the start");
        assert_eq!(loop_label(true, false), "Repeat a part: set the end");
        assert_eq!(loop_label(true, true), "Repeat a part: stop");
        assert_eq!(speed_label(1.0), "1x");
        assert_eq!(speed_label(0.75), "0.75x");
        assert_eq!(speed_label(1.5), "1.5x");
        assert_eq!(speed_label(2.0), "2x");
        assert!(SPEEDS.contains(&1.0));
    }

    #[test]
    fn subtitle_position() {
        assert_eq!(Tune::SubPos.default_value(), 100.0);
        assert_eq!(Tune::SubPos.step(100.0, 1), 100.0);
        assert_eq!(Tune::SubPos.step(100.0, -1), 95.0);
        assert_eq!(Tune::SubPos.step(2.0, -1), 0.0);
        assert_eq!(Tune::SubPos.step(40.0, 0), 100.0);
        assert_eq!(Tune::SubPos.label(95.0), "95%");
        assert_eq!(Tune::SubPos.property(), "sub-pos");
    }

    #[test]
    fn track_labels() {
        let t = |title: &str, lang: &str| engine::Track { id: 1, kind: engine::TrackKind::Audio, title: title.into(), lang: lang.into(), selected: false };
        assert_eq!(track_label(&t("Stereo", "eng"), 1), "Stereo (eng)");
        assert_eq!(track_label(&t("Stereo", ""), 1), "Stereo");
        assert_eq!(track_label(&t("", "eng"), 1), "eng");
        assert_eq!(track_label(&t("", ""), 2), "Track 2");
    }

    #[test]
    fn arguments_are_text() {
        assert_eq!(arg_text(&json!("a")), "a");
        assert_eq!(arg_text(&json!(true)), "yes");
        assert_eq!(arg_text(&json!(false)), "no");
        assert_eq!(arg_text(&json!(5)), "5");
    }

    #[test]
    fn tune_steps_and_labels() {
        assert_eq!(Tune::SubDelay.step(0.0, 1), 0.1);
        assert_eq!(Tune::SubDelay.step(0.3, -1), 0.2);
        assert_eq!(Tune::AudioDelay.step(60.0, 1), 60.0);
        assert_eq!(Tune::SubScale.step(1.0, 1), 1.1);
        assert_eq!(Tune::SubScale.step(0.3, -1), 0.3);
        assert_eq!(Tune::SubScale.step(1.4, 0), 1.0);
        assert_eq!(Tune::SubDelay.step(2.5, 0), 0.0);
        let mut v = 0.0;
        for _ in 0..30 {
            v = Tune::SubDelay.step(v, 1);
        }
        assert_eq!(Tune::SubDelay.label(v), "+3.0 s");
        assert_eq!(Tune::AudioDelay.label(-0.25), "-0.3 s");
        assert_eq!(Tune::AudioDelay.label(0.0), "0 s");
        assert_eq!(Tune::SubScale.label(1.1), "110%");
        assert_eq!(Tune::SubScale.property(), "sub-scale");
    }

    #[test]
    fn cycling_helpers_wrap() {
        assert_eq!(next_index(ENCODINGS.len() - 1, ENCODINGS.len()), 0);
        assert_eq!(next_index(0, 0), 0);
        assert_eq!(rotate_next(270), 0);
        assert_eq!(rotate_next(0), 90);
        // the file's own turn and the button add up
        assert_eq!(picture_turn(90, 0), 90);
        assert_eq!(picture_turn(90, 270), 0);
        assert_eq!(picture_turn(180, 270), 90);
        // only quarter turns from the file are applied
        assert_eq!(picture_turn(45, 90), 90);
        assert_eq!(colour_step(0, 1), 10);
        assert_eq!(colour_step(95, 1), 100);
        assert_eq!(colour_step(-100, -1), -100);
        assert_eq!(colour_step(40, 0), 0);
        assert_eq!([colour_label(10), colour_label(0), colour_label(-20)], ["+10", "0", "-20"]);
        assert_eq!(picture_filter(0, &[0; 5]), "");
        assert_eq!(picture_filter(90, &[0; 5]), "lavfi=[transpose=clock]");
        assert_eq!(picture_filter(180, &[0; 5]), "lavfi=[hflip,vflip]");
        assert_eq!(picture_filter(0, &[0, 0, 0, 0, -50]), "lavfi=[hue=h=-90]");
        assert_eq!(
            picture_filter(270, &[20, -30, 100, 100, 100]),
            "lavfi=[transpose=cclock,eq=contrast=0.70:brightness=0.100:saturation=2.00:gamma=2.000,hue=h=180]"
        );
        assert_eq!(scaling_index("Sharp"), 3);
        assert_eq!(scaling_index("from a newer version"), 0);
        assert_eq!(ASPECTS[0].1, "-1");
        assert_eq!(ENCODINGS[0].1, "auto");
    }
}
