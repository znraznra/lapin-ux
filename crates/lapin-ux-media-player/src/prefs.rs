// SPDX-License-Identifier: GPL-3.0-only
//! The Settings pages, and what changing a setting does to what is playing.

use super::*;
use crate::{advanced, keys, settings};

/// A resume place is written again once playback has moved this far.
const SAVE_EVERY: f64 = 10.0;
/// Touchpads report the wheel in points; this many make one step.
const WHEEL_POINTS: f32 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsPage {
    #[default]
    Playback,
    Audio,
    Video,
    Subtitles,
    Library,
    Network,
    Keys,
    Advanced,
}

const PAGES: [(SettingsPage, &str); 8] = [
    (SettingsPage::Playback, "Playback"),
    (SettingsPage::Audio, "Audio"),
    (SettingsPage::Video, "Video"),
    (SettingsPage::Subtitles, "Subtitles"),
    (SettingsPage::Library, "Library"),
    (SettingsPage::Network, "Network"),
    (SettingsPage::Keys, "Keyboard and mouse"),
    (SettingsPage::Advanced, "Advanced"),
];

/// A setting that steps through a fixed list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    ReplayGain,
    Speed,
    Channels,
    Aspect,
    Encoding,
    Cache,
    ShotFormat,
    DoubleClick,
    Wheel,
}

/// An on or off setting that does not need the library read again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Flag {
    Resume,
    Normalise,
    SystemFont,
    SubAutoload,
}

#[derive(Debug, Clone)]
pub(super) enum Msg {
    Page(SettingsPage),
    Cycle(Choice),
    Flip(Flag),
    /// A picture colour, and down (-1), up (1) or the usual value (0).
    Colour(usize, i8),
    SubSize(i8),
    SubPos(i8),
    UserAgent(String),
    Line(String),
    AddLine,
    RemoveLine(usize),
    ImportConf,
    UsualShotFolder,
    ChangeKey(&'static str),
    ResetKey(&'static str),
    /// A key without modifiers, by its stored name.
    Key(String),
    Wheel(f32),
    DoubleClick,
}

/// What the Settings pages and the resume positions need to remember.
#[derive(Default)]
pub(super) struct State {
    pub page: SettingsPage,
    pub adv_line: String,
    /// The shortcut waiting for its new key.
    pub capturing: Option<&'static str>,
    /// The screenshot the engine is writing.
    pub shot_path: Option<PathBuf>,
    pub positions: positions::Positions,
    pub position_saved: f64,
    pub wheel: f32,
}

impl State {
    pub fn load() -> Self {
        Self { positions: positions::Positions::load(&positions_path()), ..Self::default() }
    }
}

fn positions_path() -> PathBuf {
    engine::config_dir().join("positions.json")
}

/// The value after `name`, going round.
fn next_of(list: &[(&str, &str)], name: &str) -> String {
    list[(settings::index_of(list, name) + 1) % list.len()].0.to_string()
}

fn heading<'a>(label: &'static str) -> Element<'a, Message> {
    text::heading(label).into()
}

fn note<'a>(label: impl Into<std::borrow::Cow<'a, str>> + 'a) -> Element<'a, Message> {
    text::caption(label).into()
}

fn toggle<'a>(label: &'static str, on: bool, msg: Message) -> Element<'a, Message> {
    widget::toggler(on).label(label.to_string()).on_toggle(move |_| msg.clone()).into()
}

fn choice<'a>(label: &'static str, value: &str, which: Choice) -> Element<'a, Message> {
    cycle_row(label, value.to_string(), Message::Pref(Msg::Cycle(which)))
}

/// A value with buttons to lower it, raise it and put it back.
fn step_row<'a>(label: &'static str, value: String, msg: impl Fn(i8) -> Msg) -> Element<'a, Message> {
    let lower = label.to_lowercase();
    row::with_capacity(5)
        .spacing(8)
        .align_y(Alignment::Center)
        .push(text::body(label).width(Length::Fill))
        .push(text::body(value))
        .push(button::standard("−").name(format!("Lower {lower}")).on_press(Message::Pref(msg(-1))))
        .push(button::standard("+").name(format!("Raise {lower}")).on_press(Message::Pref(msg(1))))
        .push(button::standard("Reset").name(format!("Reset {lower}")).on_press(Message::Pref(msg(0))))
        .into()
}

impl App {
    /// Changes a setting, saves it and gives the engines what is different.
    fn change_settings(&mut self, change: impl FnOnce(&mut settings::Settings)) {
        let font = cosmic::config::interface_font().family;
        let before = self.settings.engine_options(&font);
        change(&mut self.settings);
        self.save_settings();
        let changed: Vec<(&str, String)> = self.settings.engine_options(&font).into_iter().filter(|pair| !before.contains(pair)).collect();
        for eng in [&self.engine, &self.video].into_iter().flatten() {
            for (name, value) in &changed {
                eng.set(name, json!(value));
            }
        }
        // what the video menus show follows the setting
        for (name, _) in &changed {
            match *name {
                "video-aspect-override" => self.aspect = settings::index_of(&video::ASPECTS, &self.settings.aspect),
                "sub-codepage" => {
                    self.encoding = settings::index_of(&video::ENCODINGS, &self.settings.encoding);
                    if let Some(e) = &self.video {
                        e.command(vec![json!("sub-reload")]);
                    }
                }
                "sub-scale" => self.tune[2] = self.settings.subtitle_scale(),
                "sub-pos" => self.tune[3] = self.settings.subtitle_position(),
                _ => {}
            }
        }
    }

    /// Gives a new engine everything from the settings.
    pub(super) fn prepare_engine(&self, eng: &engine::Engine) {
        let font = cosmic::config::interface_font().family;
        for (name, value) in self.settings.engine_options(&font) {
            eng.set(name, json!(value));
        }
        for (i, (name, value)) in advanced::options(&self.settings.advanced).into_iter().take(1000).enumerate() {
            eng.set_option(&name, &value, engine::OPTION_ID + i as u64);
        }
        eng.set("speed", json!(self.settings.speed()));
    }

    /// The speed a new file starts at. A station is always heard as sent.
    pub(super) fn start_speed(&self) {
        let stream = self.playing.as_ref().is_some_and(|i| i.stream);
        if let Some(e) = self.active() {
            e.set("speed", json!(if stream { 1.0 } else { self.settings.speed() }));
        }
    }

    /// The value a subtitle or sound adjustment starts from.
    pub(super) fn tune_default(&self, tune: video::Tune) -> f64 {
        match tune {
            video::Tune::SubScale => self.settings.subtitle_scale(),
            video::Tune::SubPos => self.settings.subtitle_position(),
            t => t.default_value(),
        }
    }

    pub(super) fn engine_refused(&mut self, id: u64, why: &str) {
        if id == engine::SHOT_ID {
            self.prefs.shot_path = None;
            self.notice = Some(format!("The screenshot could not be saved ({why})."));
            return;
        }
        let options = advanced::options(&self.settings.advanced);
        if let Some((name, _)) = id.checked_sub(engine::OPTION_ID).and_then(|i| options.get(i as usize)) {
            self.notice = Some(format!("The engine did not take the option \"{name}\" ({why})."));
        }
    }

    pub(super) fn shot_saved(&mut self) {
        if let Some(path) = self.prefs.shot_path.take() {
            self.notice = Some(format!("Screenshot saved as {}", path.display()));
        }
    }

    pub(super) fn take_screenshot(&mut self) {
        // also when the picture is in the engine's own window
        if !(self.video_on || self.now.has_video) {
            return;
        }
        let Some(eng) = self.active() else { return };
        let Some(dir) = self.settings.screenshot_dir() else {
            self.notice = Some("There is no folder for screenshots. Choose one in Settings.".into());
            return;
        };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.notice = Some(format!("The screenshot folder could not be made ({e})."));
            return;
        }
        let title = self.playing.as_ref().map_or("Screenshot", |i| i.title.as_str());
        let path = self.settings.screenshot_file(&dir, title, self.now.pos);
        eng.screenshot(&path.to_string_lossy());
        self.prefs.shot_path = Some(path);
    }

    /// Takes note of where the playing file is, so it can continue from there.
    pub(super) fn note_position(&mut self) {
        if !self.settings.resume || self.awaiting_start || self.waiting.is_some() {
            return;
        }
        let Some(item) = self.playing.as_ref().filter(|i| !i.stream) else { return };
        self.prefs.position_saved = self.now.pos;
        if self.prefs.positions.note(&item.target, self.now.pos, self.now.dur)
            && let Err(e) = self.prefs.positions.save(&positions_path())
        {
            tracing::warn!("the resume positions were not saved: {e}");
        }
    }

    /// Called as the time moves on.
    pub(super) fn note_progress(&mut self) {
        if (self.now.pos - self.prefs.position_saved).abs() >= SAVE_EVERY {
            self.note_position();
        }
    }

    /// Moves a file that was just opened to where it was stopped.
    pub(super) fn continue_where_left(&mut self) {
        if !self.settings.resume {
            return;
        }
        let Some(item) = self.playing.as_ref().filter(|i| !i.stream) else { return };
        if let Some(at) = self.prefs.positions.get(&item.target)
            && let Some(e) = self.active()
        {
            e.seek_to(at);
            self.now.pos = at;
            self.prefs.position_saved = at;
        }
    }

    /// False when the positions file is still there.
    pub(super) fn forget_positions(&mut self) -> bool {
        self.prefs.positions.clear();
        match std::fs::remove_file(positions_path()) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        }
    }

    pub(super) fn picked_shot_folder(&mut self, folder: String) {
        self.change_settings(|s| s.shot_folder = folder);
    }

    /// True when a shortcut was waiting for a key and no longer is.
    pub(super) fn cancel_capture(&mut self) -> bool {
        self.prefs.capturing.take().is_some()
    }

    /// True while the video picture is what the window shows.
    fn picture_shown(&self) -> bool {
        self.video_on && (self.fullscreen || (self.pages.is_empty() && self.section == Section::Videos))
    }

    fn shortcut(&mut self, name: &str) -> Task<Message> {
        let action = match keys::action_for(&self.settings.keys, name) {
            Some("play_pause") => Action::PlayPause,
            Some("back") => Action::Back10,
            Some("forward") => Action::Fwd10,
            Some("volume_up") => Action::VolUp,
            Some("volume_down") => Action::VolDown,
            Some("mute") => Action::Mute,
            Some("fullscreen") => Action::Fullscreen,
            Some("next") => Action::Next,
            Some("previous") => Action::Prev,
            Some("screenshot") => Action::Screenshot,
            Some("faster") => Action::Faster,
            Some("slower") => Action::Slower,
            Some("normal_speed") => Action::NormalSpeed,
            Some("subtitles") => Action::NextSubtitles,
            _ => return Task::none(),
        };
        self.do_action(action)
    }

    fn cycle(&mut self, which: Choice) {
        match which {
            Choice::ReplayGain => self.change_settings(|s| s.replaygain = next_of(&settings::REPLAYGAIN, &s.replaygain)),
            Choice::Speed => {
                self.change_settings(|s| {
                    let at = settings::SPEEDS.iter().position(|v| *v == s.speed_percent);
                    s.speed_percent = settings::SPEEDS[at.map_or(0, |i| (i + 1) % settings::SPEEDS.len())];
                });
                self.start_speed();
            }
            Choice::Channels => self.change_settings(|s| s.channels = next_of(&settings::CHANNELS, &s.channels)),
            Choice::Aspect => self.change_settings(|s| s.aspect = next_of(&video::ASPECTS, &s.aspect)),
            Choice::Encoding => self.change_settings(|s| s.encoding = next_of(&video::ENCODINGS, &s.encoding)),
            Choice::Cache => self.change_settings(|s| s.cache = next_of(&settings::CACHES, &s.cache)),
            Choice::ShotFormat => self.change_settings(|s| s.shot_format = next_of(&settings::SHOT_FORMATS, &s.shot_format)),
            Choice::DoubleClick => self.change_settings(|s| s.double_click = settings::next_name(&settings::DOUBLE_CLICKS, &s.double_click).to_string()),
            Choice::Wheel => self.change_settings(|s| s.wheel = settings::next_name(&settings::WHEELS, &s.wheel).to_string()),
        }
    }

    /// Saves the Advanced page's lines and sends the engines the new ones.
    fn set_advanced(&mut self, list: Vec<String>) {
        let before = advanced::options(&self.settings.advanced);
        self.settings.advanced = list;
        self.save_settings();
        for (i, pair) in advanced::options(&self.settings.advanced).into_iter().take(1000).enumerate() {
            if before.contains(&pair) {
                continue;
            }
            for eng in [&self.engine, &self.video].into_iter().flatten() {
                eng.set_option(&pair.0, &pair.1, engine::OPTION_ID + i as u64);
            }
        }
    }

    /// Copies the options of the person's `mpv.conf`. The file is only read.
    fn import_conf(&mut self) {
        let Some(path) = advanced::user_conf_path() else {
            self.notice = Some("No mpv settings file was found.".into());
            return;
        };
        match std::fs::read_to_string(&path) {
            Ok(content) => {
                let mut list = self.settings.advanced.clone();
                let mut copied = 0;
                for line in advanced::from_mpv_conf(&content) {
                    if advanced::add(&mut list, &line).is_ok() {
                        copied += 1;
                    }
                }
                // set first, so a failure to save is what stays on screen
                self.notice = Some(format!("{copied} options were copied from {}. The file itself is not changed.", path.display()));
                self.set_advanced(list);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.notice = Some(format!("There is no mpv settings file at {}.", path.display()));
            }
            Err(e) => self.notice = Some(format!("{} could not be read ({e}).", path.display())),
        }
    }

    pub(super) fn pref(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Page(page) => {
                self.prefs.page = page;
                self.prefs.capturing = None;
            }
            Msg::Cycle(which) => self.cycle(which),
            Msg::Flip(flag) => self.change_settings(|s| {
                let value = match flag {
                    Flag::Resume => &mut s.resume,
                    Flag::Normalise => &mut s.normalise,
                    Flag::SystemFont => &mut s.sub_system_font,
                    Flag::SubAutoload => &mut s.sub_autoload,
                };
                *value = !*value;
            }),
            Msg::Colour(i, dir) => {
                self.change_settings(|s| {
                    if let Some(value) = s.colours.get_mut(i) {
                        *value = video::colour_step(*value, dir);
                    }
                });
                self.colours = self.settings.picture_colours();
                self.apply_filter();
            }
            Msg::SubSize(dir) => self.change_settings(|s| {
                s.sub_scale = if dir == 0 { 100 } else { (i32::from(s.sub_scale) + 10 * i32::from(dir)).clamp(30, 300) as u16 };
            }),
            Msg::SubPos(dir) => self.change_settings(|s| {
                s.sub_pos = if dir == 0 { 100 } else { (i32::from(s.sub_pos) + 5 * i32::from(dir)).clamp(0, 100) as u16 };
            }),
            Msg::UserAgent(value) => self.change_settings(|s| s.user_agent = value),
            Msg::Line(line) => self.prefs.adv_line = line,
            Msg::AddLine => {
                let mut list = self.settings.advanced.clone();
                match advanced::add(&mut list, &self.prefs.adv_line) {
                    Ok(()) => {
                        self.prefs.adv_line.clear();
                        self.notice = None;
                        self.set_advanced(list);
                    }
                    Err(why) => self.notice = Some(why),
                }
            }
            Msg::RemoveLine(i) => {
                let mut list = self.settings.advanced.clone();
                if i < list.len() {
                    list.remove(i);
                    self.set_advanced(list);
                }
            }
            Msg::ImportConf => self.import_conf(),
            Msg::UsualShotFolder => self.change_settings(|s| s.shot_folder.clear()),
            Msg::ChangeKey(id) => self.prefs.capturing = Some(id),
            Msg::ResetKey(id) => {
                self.prefs.capturing = None;
                self.change_settings(|s| keys::reset(&mut s.keys, id));
            }
            Msg::Key(name) => {
                if let Some(id) = self.prefs.capturing.take()
                    && self.section == Section::Settings
                {
                    self.change_settings(|s| keys::assign(&mut s.keys, id, &name));
                } else if self.picture_shown() {
                    self.last_activity = std::time::Instant::now();
                    return self.shortcut(&name);
                }
            }
            Msg::Wheel(delta) => {
                if !delta.is_finite() {
                    return Task::none();
                }
                self.last_activity = std::time::Instant::now();
                self.prefs.wheel += delta;
                if self.prefs.wheel.abs() < 1.0 {
                    return Task::none();
                }
                let up = self.prefs.wheel > 0.0;
                self.prefs.wheel = 0.0;
                if self.settings.wheel == settings::WHEELS[0] {
                    return self.do_action(if up { Action::VolUp } else { Action::VolDown });
                }
                if self.settings.wheel == settings::WHEELS[1] {
                    return self.do_action(if up { Action::Fwd10 } else { Action::Back10 });
                }
            }
            Msg::DoubleClick => {
                if self.settings.double_click == settings::DOUBLE_CLICKS[1] {
                    return self.do_action(Action::PlayPause);
                }
                if self.settings.double_click != settings::DOUBLE_CLICKS[2] {
                    return self.do_action(Action::Fullscreen);
                }
            }
        }
        Task::none()
    }

    /// One wheel movement over the picture, in steps.
    pub(super) fn wheel_message(delta: cosmic::iced::mouse::ScrollDelta) -> Message {
        use cosmic::iced::mouse::ScrollDelta;
        Message::Pref(Msg::Wheel(match delta {
            ScrollDelta::Lines { y, .. } => y,
            ScrollDelta::Pixels { y, .. } => y / WHEEL_POINTS,
        }))
    }

    pub(super) fn settings_page(&self) -> Element<'_, Message> {
        let page = self.prefs.page;
        let mut tabs = row::with_capacity(PAGES.len()).spacing(4);
        for (p, name) in PAGES {
            tabs = tabs.push(
                button::custom(text::body(name))
                    .padding([6, 12])
                    .class(lapin_ux_ui::nav_item(p == page))
                    .on_press(Message::Pref(Msg::Page(p))),
            );
        }
        let mut col = column::with_capacity(24).spacing(10).padding(16).push(text::title3("Settings")).push(tabs.wrap());
        for part in match page {
            SettingsPage::Playback => self.playback_settings(),
            SettingsPage::Audio => self.audio_settings(),
            SettingsPage::Video => self.video_settings(),
            SettingsPage::Subtitles => self.subtitle_settings(),
            SettingsPage::Library => self.library_settings(),
            SettingsPage::Network => self.network_settings(),
            SettingsPage::Keys => self.key_settings(),
            SettingsPage::Advanced => self.advanced_settings(),
        } {
            col = col.push(part);
        }
        scrollable(container(lapin_ux_ui::a11y::group("Settings", col)).max_width(640)).height(Length::Fill).into()
    }

    fn playback_settings(&self) -> Vec<Element<'_, Message>> {
        let s = &self.settings;
        vec![
            toggle("Continue long videos and recordings where you stopped", s.resume, Message::Pref(Msg::Flip(Flag::Resume))),
            note("Videos and recordings of ten minutes or more continue where you stopped."),
            choice("Speed new files start at", &video::speed_label(s.speed()), Choice::Speed),
            choice("Volume matching (ReplayGain)", settings::REPLAYGAIN[settings::index_of(&settings::REPLAYGAIN, &s.replaygain)].0, Choice::ReplayGain),
            heading("History"),
            button::standard("Clear what I have played").on_press(Message::ResetPlays).into(),
            note("This also forgets where videos were stopped."),
        ]
    }

    fn audio_settings(&self) -> Vec<Element<'_, Message>> {
        let s = &self.settings;
        let mut out = vec![heading("Sound output")];
        if self.devices.is_empty() {
            out.push(note("No sound outputs found"));
        }
        for (name, desc) in &self.devices {
            out.push(
                button::custom(text::body(desc.as_str()))
                    .width(Length::Fill)
                    .padding([6, 12])
                    .class(lapin_ux_ui::nav_item(*name == self.device))
                    .on_press(Message::SetDevice(name.clone()))
                    .into(),
            );
        }
        out.push(choice("Speakers", settings::CHANNELS[settings::index_of(&settings::CHANNELS, &s.channels)].0, Choice::Channels));
        out.push(toggle("Make quiet and loud parts more even", s.normalise, Message::Pref(Msg::Flip(Flag::Normalise))));
        out
    }

    fn video_settings(&self) -> Vec<Element<'_, Message>> {
        let s = &self.settings;
        let mut out = vec![
            toggle("Use the graphics card to play video", s.gpu_video, Message::Toggle(Switch::GpuVideo)),
            toggle("Send video straight to the screen (experimental)", s.direct_video, Message::Toggle(Switch::DirectVideo)),
            note("Needs the graphics card switch above. Turn it off if video looks wrong. While it works, Video scaling has no effect."),
            toggle("Smooth interlaced video", s.deinterlace, Message::Toggle(Switch::Deinterlace)),
            cycle_row("Video scaling", video::SCALINGS[video::scaling_index(&s.scaling)].0.to_string(), Message::CycleScaling),
            choice("Picture shape", video::ASPECTS[settings::index_of(&video::ASPECTS, &s.aspect)].0, Choice::Aspect),
            heading("Colour"),
        ];
        let colours = s.picture_colours();
        for (i, colour) in video::COLOURS.iter().enumerate() {
            out.push(step_row(colour.name(), video::colour_label(colours[i]), move |dir| Msg::Colour(i, dir)));
        }
        out.push(heading("Screenshots"));
        out.push(match s.screenshot_dir() {
            Some(dir) => note(dir.to_string_lossy().into_owned()),
            None => note("No folder chosen"),
        });
        let mut folder = row::with_capacity(2)
            .spacing(8)
            .push(button::standard("Choose folder").name("Choose the screenshot folder").on_press(Message::Do(Action::Pick(pick::Job::ShotFolder))));
        if !s.shot_folder.is_empty() {
            folder = folder.push(button::standard("Use Pictures/Screenshots").on_press(Message::Pref(Msg::UsualShotFolder)));
        }
        out.push(folder.into());
        out.push(choice("Picture type", settings::SHOT_FORMATS[settings::index_of(&settings::SHOT_FORMATS, &s.shot_format)].0, Choice::ShotFormat));
        out
    }

    fn subtitle_settings(&self) -> Vec<Element<'_, Message>> {
        let s = &self.settings;
        vec![
            toggle("Use the system font", s.sub_system_font, Message::Pref(Msg::Flip(Flag::SystemFont))),
            step_row("Size", format!("{:.0}%", s.subtitle_scale() * 100.0), Msg::SubSize),
            step_row("Height on screen", format!("{:.0}%", s.subtitle_position()), Msg::SubPos),
            choice("Text encoding", video::ENCODINGS[settings::index_of(&video::ENCODINGS, &s.encoding)].0, Choice::Encoding),
            toggle("Add subtitle files found next to a video", s.sub_autoload, Message::Pref(Msg::Flip(Flag::SubAutoload))),
        ]
    }

    fn library_settings(&self) -> Vec<Element<'_, Message>> {
        let s = &self.settings;
        let mut out = vec![heading("Where your music and videos are")];
        let roots: Vec<String> = if s.folders.is_empty() {
            s.roots().iter().map(|p| p.to_string_lossy().into_owned()).collect()
        } else {
            s.folders.clone()
        };
        for (i, folder) in roots.into_iter().enumerate() {
            let mut line = row::with_capacity(2).spacing(8).align_y(Alignment::Center).push(text::body(folder).width(Length::Fill));
            if !s.folders.is_empty() {
                line = line.push(button::standard("Remove").name(format!("Remove folder {}", i + 1)).on_press(Message::RemoveFolder(i)));
            }
            out.push(line.into());
        }
        out.push(
            row::with_capacity(2)
                .spacing(8)
                .push(button::standard("Add a folder").on_press(Message::Do(Action::Pick(pick::Job::LibraryFolder))))
                .push(button::standard("Look again").on_press(Message::Rescan))
                .into(),
        );
        out.push(heading("Titles and pictures"));
        out.push(toggle("Read titles, artists and albums from the files", s.use_tags, Message::Toggle(Switch::UseTags)));
        out.push(toggle("Show album pictures", s.show_covers, Message::Toggle(Switch::ShowCovers)));
        out
    }

    fn network_settings(&self) -> Vec<Element<'_, Message>> {
        let s = &self.settings;
        vec![
            choice("Read-ahead memory", settings::CACHES[settings::index_of(&settings::CACHES, &s.cache)].0, Choice::Cache),
            text_input::text_input("Name sent to servers (user agent)", s.user_agent.as_str())
                .on_input(|v| Message::Pref(Msg::UserAgent(v)))
                .width(Length::Fill)
                .into(),
            note("A cleared name takes full effect the next time Media Player starts."),
        ]
    }

    fn key_settings(&self) -> Vec<Element<'_, Message>> {
        let s = &self.settings;
        // show what is chosen, falling back to the first entry for anything unknown
        let shown = |list: &[&'static str], name: &str| list.iter().copied().find(|v| *v == name).unwrap_or(list[0]);
        let mut out = vec![
            choice("Double-click on the picture", shown(&settings::DOUBLE_CLICKS, &s.double_click), Choice::DoubleClick),
            choice("Mouse wheel on the picture", shown(&settings::WHEELS, &s.wheel), Choice::Wheel),
            heading("Keys while a video is shown"),
        ];
        for shortcut in &keys::SHORTCUTS {
            let key = if self.prefs.capturing == Some(shortcut.id) {
                "Press a key...".to_string()
            } else {
                keys::show(keys::key_for(&s.keys, shortcut.id))
            };
            out.push(
                row::with_capacity(4)
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .push(text::body(shortcut.label).width(Length::Fill))
                    .push(text::body(key))
                    .push(
                        button::standard("Change")
                            .name(format!("Change the key for {}", shortcut.label))
                            .on_press(Message::Pref(Msg::ChangeKey(shortcut.id))),
                    )
                    .push(
                        button::standard("Reset")
                            .name(format!("Reset the key for {}", shortcut.label))
                            .on_press(Message::Pref(Msg::ResetKey(shortcut.id))),
                    )
                    .into(),
            );
        }
        out.push(note("Escape always leaves full screen."));
        out
    }

    fn advanced_settings(&self) -> Vec<Element<'_, Message>> {
        let mut out = vec![note("Options for the playback engine, one per line as name=value. A wrong option can stop things from playing.")];
        for (i, line) in self.settings.advanced.iter().enumerate() {
            out.push(
                row::with_capacity(2)
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .push(text::body(line.as_str()).width(Length::Fill))
                    .push(button::standard("Remove").name(format!("Remove option {}", i + 1)).on_press(Message::Pref(Msg::RemoveLine(i))))
                    .into(),
            );
        }
        out.push(
            row::with_capacity(2)
                .spacing(8)
                .push(
                    text_input::text_input("name=value", self.prefs.adv_line.as_str())
                        .on_input(|v| Message::Pref(Msg::Line(v)))
                        .on_submit(|_| Message::Pref(Msg::AddLine))
                        .width(Length::Fill),
                )
                .push(button::standard("Add").name("Add the option").on_press(Message::Pref(Msg::AddLine)))
                .into(),
        );
        out.push(button::standard("Copy my mpv settings").on_press(Message::Pref(Msg::ImportConf)).into());
        out.push(note("Reads your mpv.conf and adds its options here. The file is not changed."));
        out.push(note("A removed option takes full effect the next time Media Player starts."));
        out
    }
}
