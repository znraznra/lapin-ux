//! The Radio page: your stations, the radio-browser.info directory, editing and
//! ordering, logos, and trying again when a station drops. The directory and
//! logo addresses are contacted only because of something the user pressed.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use cosmic::widget::image;
use lapin_ux_ui::a11y;

use super::*;
use crate::radio::{self, Found, Query};

const ADDRESS_HELP: &str = "The address must start with http://, https://, mms://, rtmp:// or rtsp://.";
const NOTHING_YET: &str = "No stations yet. Search the station directory, or add a station with a name and its stream address.";
const DIRECTORY: &str = "Station list from radio-browser.info, a free public domain directory. It is contacted only when you search or update.";
const LOGO_SIDE: f32 = 32.0;

#[derive(Debug, Clone)]
pub(super) enum Msg {
    Name(String),
    Genre(String),
    Country(String),
    Search,
    More,
    /// The answer to search number `.0`.
    Results(u64, Result<radio::Page, String>),
    CloseResults,
    PlayFound(usize),
    AddFound(usize),
    Update,
    Updated(Result<Vec<Found>, String>),
    Edit(usize),
    FormName(String),
    FormUrl(String),
    FormGenre(String),
    FormLogo(String),
    Save,
    Cancel,
    Delete(usize),
    Favourite(usize),
    /// A station moved one place up (`true`) or down.
    Move(usize, bool),
    Logo(String, Option<Vec<u8>>),
    /// The wait is over for playback number `.0`.
    Reconnect(u64),
}

/// The add and edit form.
#[derive(Debug, Clone, Default)]
pub(super) struct Form {
    /// The station being edited; `None` adds one.
    index: Option<usize>,
    name: String,
    url: String,
    genre: String,
    logo: String,
}

impl Form {
    fn ready(&self) -> bool {
        !self.name.trim().is_empty() && library::valid_stream_url(&self.url)
    }

    /// The station this form describes. One that came from the directory stays
    /// tied to it only while nothing the directory supplies was changed, so an
    /// update never undoes the user's own words.
    fn station(&self, old: Option<&Station>) -> Station {
        let mut next = Station {
            name: self.name.trim().into(),
            url: self.url.trim().into(),
            genre: self.genre.trim().into(),
            logo: self.logo.trim().into(),
            ..Station::default()
        };
        if let Some(old) = old {
            next.favourite = old.favourite;
            if (&next.name, &next.url, &next.genre, &next.logo) == (&old.name, &old.url, &old.genre, &old.logo) {
                next.uuid.clone_from(&old.uuid);
            }
        }
        next
    }
}

#[derive(Default)]
pub(super) struct State {
    query: Query,
    /// What the shown results answer, for "Show more".
    asked: Query,
    results: Vec<Found>,
    searched: bool,
    offset: usize,
    more: bool,
    busy: bool,
    /// Only the latest search may answer.
    request: u64,
    error: Option<String>,
    updating: bool,
    note: Option<String>,
    pub form: Option<Form>,
    logos: HashMap<String, image::Handle>,
    /// The playback number of a search result being listened to without saving.
    trying: Option<u64>,
    retry: radio::Retry,
    /// A new try to be scheduled: the playback it belongs to and the wait.
    wait: Option<(u64, Duration)>,
}

impl State {
    /// Another item is playing, or none: what was known about the last one goes.
    pub(super) fn forget(&mut self) {
        self.retry = radio::Retry::default();
        self.wait = None;
        self.trying = None;
    }
}

/// Where a station is after the one at `from` swapped places with `to`.
fn swapped(at: Option<usize>, from: usize, to: usize) -> Option<usize> {
    at.map(|i| if i == from { to } else if i == to { from } else { i })
}

fn task(work: impl std::future::Future<Output = Msg> + Send + 'static) -> Task<Message> {
    Task::future(async move { cosmic::Action::App(Message::Radio(work.await)) })
}

impl App {
    /// The playing item is a station: a saved one, or a search result on trial.
    pub(super) fn on_radio(&self) -> bool {
        self.station.is_some() || (self.playing.is_some() && self.radio.trying == Some(self.playback))
    }

    /// The logos already on this computer; nothing is contacted.
    pub(super) fn load_logos(&mut self) {
        for s in &self.stations {
            if let Some(bytes) = radio::stored_logo(&s.logo) {
                self.radio.logos.insert(s.logo.clone(), image::Handle::from_bytes(bytes));
            }
        }
    }

    /// The picture of the playing station, when there is one.
    pub(super) fn station_logo(&self) -> Option<image::Handle> {
        let s = self.stations.get(self.station?)?;
        self.radio.logos.get(&s.logo).cloned()
    }

    /// Gets a logo because the user just added or saved its station.
    fn want_logo(&self, source: String) -> Task<Message> {
        if source.is_empty() {
            return Task::none();
        }
        task(async move {
            let bytes = radio::fetch_logo(source.clone()).await;
            Msg::Logo(source, bytes)
        })
    }

    /// A station played.
    pub(super) fn station_loaded(&mut self) {
        if self.on_radio() {
            self.radio.retry.loaded(Instant::now());
        }
    }

    /// A station stopped by itself. One that had played is tried again; the
    /// result says whether a new try is coming.
    pub(super) fn station_dropped(&mut self) -> bool {
        let Some(wait) = self.radio.retry.dropped(Instant::now()) else { return false };
        self.radio.wait = Some((self.playback, wait));
        self.notice = Some(format!("{} stopped. Trying again in {} seconds.", self.now.title, wait.as_secs()));
        true
    }

    /// The timer for a new try that `station_dropped` asked for.
    pub(super) fn reconnect_timer(&mut self) -> Option<Task<Message>> {
        let (playback, wait) = self.radio.wait.take()?;
        Some(task(async move {
            tokio::time::sleep(wait).await;
            Msg::Reconnect(playback)
        }))
    }

    /// Loads the dropped station again, unless something else happened since.
    fn reconnect(&mut self, playback: u64) {
        if playback != self.playback || !self.on_radio() {
            return;
        }
        let Some(target) = self.playing.as_ref().map(|i| i.target.clone()) else { return };
        let Some(engine) = &self.engine else { return };
        engine.load(&target);
        self.awaiting_start = true;
    }

    pub(super) fn play_station(&mut self, i: usize) {
        if let Some(s) = self.stations.get(i).cloned() {
            self.play_stream(s);
            self.station = Some(i);
        }
    }

    fn play_stream(&mut self, s: Station) {
        self.queue = vec![Item { title: s.name, artist: s.genre, target: s.url, stream: true, kind: Kind::Audio }];
        self.fail_streak = 0;
        self.play_index(0);
    }

    fn search_directory(&mut self, query: Query, offset: usize) -> Task<Message> {
        self.radio.request += 1;
        self.radio.busy = true;
        self.radio.error = None;
        self.radio.offset = offset;
        let request = self.radio.request;
        task(async move { Msg::Results(request, radio::search(query, offset).await) })
    }

    pub(super) fn radio_msg(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Name(s) => self.radio.query.name = s,
            Msg::Genre(s) => self.radio.query.genre = s,
            Msg::Country(s) => self.radio.query.country = s,
            Msg::Search => {
                self.radio.asked = self.radio.query.clone();
                self.radio.results.clear();
                self.radio.searched = false;
                self.radio.more = false;
                return self.search_directory(self.radio.asked.clone(), 0);
            }
            Msg::More => {
                if self.radio.more && !self.radio.busy {
                    return self.search_directory(self.radio.asked.clone(), self.radio.offset + radio::PAGE);
                }
            }
            Msg::Results(request, answer) => {
                if request != self.radio.request {
                    return Task::none();
                }
                self.radio.busy = false;
                match answer {
                    Ok(page) => {
                        self.radio.searched = true;
                        self.radio.more = page.more;
                        for found in page.stations {
                            // the order can shift between two pages
                            if !self.radio.results.iter().any(|f| f.uuid == found.uuid) {
                                self.radio.results.push(found);
                            }
                        }
                    }
                    Err(why) => {
                        // "Show more" can be pressed again for the same page
                        self.radio.offset = self.radio.offset.saturating_sub(radio::PAGE);
                        self.radio.error = Some(why);
                    }
                }
            }
            Msg::CloseResults => {
                self.radio.request += 1;
                self.radio.busy = false;
                self.radio.searched = false;
                self.radio.more = false;
                self.radio.error = None;
                self.radio.results.clear();
            }
            Msg::PlayFound(i) => {
                if let Some(found) = self.radio.results.get(i) {
                    let s = found.station();
                    match self.stations.iter().position(|x| x.url == s.url) {
                        Some(saved) => self.play_station(saved),
                        None => {
                            self.play_stream(s);
                            self.radio.trying = Some(self.playback);
                        }
                    }
                }
            }
            Msg::AddFound(i) => {
                if let Some(s) = self.radio.results.get(i).map(Found::station) {
                    if !self.stations.iter().any(|x| x.url == s.url) {
                        let logo = s.logo.clone();
                        let playing = self.on_radio() && self.playing.as_ref().is_some_and(|p| p.target == s.url);
                        self.stations.push(s);
                        if playing {
                            self.station = Some(self.stations.len() - 1);
                        }
                        self.save_stations();
                        return self.want_logo(logo);
                    }
                }
            }
            Msg::Update => {
                let uuids: Vec<String> = self.stations.iter().filter(|s| !s.uuid.is_empty()).map(|s| s.uuid.clone()).collect();
                if !uuids.is_empty() && !self.radio.updating {
                    self.radio.updating = true;
                    self.radio.note = None;
                    return task(async move { Msg::Updated(radio::lookup(uuids).await) });
                }
            }
            Msg::Updated(answer) => {
                self.radio.updating = false;
                match answer {
                    Ok(found) => {
                        let playing = self.station.and_then(|i| self.stations.get(i)).map(|s| s.uuid.clone());
                        let (changed, missing) = radio::refresh(&mut self.stations, &found);
                        let mut note = match changed {
                            0 => "Your directory stations are up to date.".to_owned(),
                            1 => "1 station was updated.".to_owned(),
                            n => format!("{n} stations were updated."),
                        };
                        if missing > 0 {
                            note.push_str(&format!(" {missing} no longer listed in the directory, kept as before."));
                        }
                        self.radio.note = Some(note);
                        if changed > 0 {
                            // an open form may describe a station that just changed
                            self.radio.form = None;
                            self.save_stations();
                            // the playing station may have a new address
                            if let (Some(i), Some(uuid)) = (self.station, playing) {
                                if self.stations.get(i).is_none_or(|s| s.uuid != uuid) {
                                    self.station = None;
                                }
                            }
                            let wanted: Vec<_> = self.stations.iter().filter(|s| !s.uuid.is_empty() && !self.radio.logos.contains_key(&s.logo)).map(|s| s.logo.clone()).collect();
                            return Task::batch(wanted.into_iter().map(|logo| self.want_logo(logo)));
                        }
                    }
                    Err(why) => self.radio.note = Some(why),
                }
            }
            Msg::Edit(i) => {
                self.radio.form = self.stations.get(i).map(|s| Form { index: Some(i), name: s.name.clone(), url: s.url.clone(), genre: s.genre.clone(), logo: s.logo.clone() });
            }
            Msg::FormName(v) => {
                if let Some(f) = &mut self.radio.form {
                    f.name = v;
                }
            }
            Msg::FormUrl(v) => {
                if let Some(f) = &mut self.radio.form {
                    f.url = v;
                }
            }
            Msg::FormGenre(v) => {
                if let Some(f) = &mut self.radio.form {
                    f.genre = v;
                }
            }
            Msg::FormLogo(v) => {
                if let Some(f) = &mut self.radio.form {
                    f.logo = v;
                }
            }
            Msg::Save => {
                if let Some(form) = self.radio.form.take_if(|f| f.ready()) {
                    let next = form.station(form.index.and_then(|i| self.stations.get(i)));
                    let logo = next.logo.clone();
                    match form.index.and_then(|i| self.stations.get_mut(i)) {
                        Some(old) => *old = next,
                        None => self.stations.push(next),
                    }
                    self.save_stations();
                    return self.want_logo(logo);
                }
            }
            Msg::Cancel => self.radio.form = None,
            Msg::Delete(i) => {
                if i < self.stations.len() {
                    self.stations.remove(i);
                    if self.station == Some(i) {
                        // it goes on playing, still as a station
                        self.radio.trying = Some(self.playback);
                    }
                    self.station = match self.station {
                        Some(s) if s == i => None,
                        Some(s) if s > i => Some(s - 1),
                        o => o,
                    };
                    self.radio.form = None;
                    self.save_stations();
                }
            }
            Msg::Favourite(i) => {
                if let Some(s) = self.stations.get_mut(i) {
                    s.favourite = !s.favourite;
                    self.save_stations();
                }
            }
            Msg::Move(i, up) => {
                let to = if up { i.checked_sub(1) } else { Some(i + 1) };
                if let Some(to) = to.filter(|to| i < self.stations.len() && *to < self.stations.len()) {
                    self.stations.swap(i, to);
                    self.station = swapped(self.station, i, to);
                    self.radio.form = None;
                    self.save_stations();
                }
            }
            Msg::Logo(source, bytes) => {
                if let Some(bytes) = bytes {
                    self.radio.logos.insert(source, image::Handle::from_bytes(bytes));
                }
            }
            Msg::Reconnect(playback) => self.reconnect(playback),
        }
        Task::none()
    }

    pub(super) fn radio_page(&self) -> Element<'_, Message> {
        let state = &self.radio;
        let on = |msg: Msg| Message::Radio(msg);
        let mut header = row::with_capacity(3).spacing(8).align_y(Alignment::Center).push(text::title3("Radio").width(Length::Fill));
        if self.stations.iter().any(|s| !s.uuid.is_empty()) {
            header = header.push(button::standard(if state.updating { "Updating..." } else { "Update stations" }).on_press_maybe((!state.updating).then_some(on(Msg::Update))));
        }
        header = header.push(button::standard("Add station").on_press(Message::Do(Action::AddStation)));
        let mut col = column::with_capacity(self.stations.len() + 6).spacing(8).padding(16).push(header);
        if let Some(note) = &state.note {
            col = col.push(text::caption(note.clone()));
        }
        if let Some(form) = &state.form {
            col = col.push(self.station_form(form));
        }
        if self.stations.is_empty() && state.form.is_none() {
            col = col.push(text::body(NOTHING_YET));
        }
        let wanted = self.search.to_lowercase();
        for (i, s) in self.stations.iter().enumerate() {
            if !wanted.is_empty() && !s.name.to_lowercase().contains(&wanted) {
                continue;
            }
            col = col.push(self.station_row(i, s, wanted.is_empty()));
        }
        col = col.push(self.directory());
        scrollable(a11y::group("Radio", col)).height(Length::Fill).into()
    }

    fn station_form<'a>(&'a self, form: &'a Form) -> Element<'a, Message> {
        let on = Message::Radio;
        let mut fields = column::with_capacity(8)
            .spacing(8)
            .push(text::body(if form.index.is_some() { "Edit station" } else { "Add station" }))
            .push(text_input::text_input("Name", &form.name).on_input(move |v| on(Msg::FormName(v))))
            .push(text_input::text_input("Stream address (https://...)", &form.url).on_input(move |v| on(Msg::FormUrl(v))))
            .push(text_input::text_input("Genre (optional)", &form.genre).on_input(move |v| on(Msg::FormGenre(v))))
            .push(text_input::text_input("Logo: picture address or file (optional)", &form.logo).on_input(move |v| on(Msg::FormLogo(v))));
        if !form.url.is_empty() && !library::valid_stream_url(&form.url) {
            fields = fields.push(text::caption(ADDRESS_HELP));
        }
        if form.index.and_then(|i| self.stations.get(i)).is_some_and(|s| !s.uuid.is_empty()) {
            fields = fields.push(text::caption("This station came from the directory. If you change it, updates leave it alone."));
        }
        fields = fields.push(
            row::with_capacity(2)
                .spacing(8)
                .push(button::suggested("Save").on_press_maybe(form.ready().then_some(on(Msg::Save))))
                .push(button::standard("Cancel").on_press(on(Msg::Cancel))),
        );
        container(a11y::group("Station", fields)).padding(12).class(theme::Container::Card).into()
    }

    fn picture<'a>(&self, logo: &str) -> Element<'a, Message> {
        match self.radio.logos.get(logo) {
            Some(h) => a11y::hidden(image(h.clone()).width(Length::Fixed(LOGO_SIDE)).height(Length::Fixed(LOGO_SIDE))),
            None => container(icon::from_name("network-wireless-symbolic").size(16)).width(Length::Fixed(LOGO_SIDE)).center_x(Length::Fixed(LOGO_SIDE)).into(),
        }
    }

    /// One saved station. It can be moved only while the whole list is shown.
    fn station_row<'a>(&'a self, i: usize, s: &'a Station, movable: bool) -> Element<'a, Message> {
        let on = Message::Radio;
        let info = column::with_capacity(2).push(text::body(s.name.clone())).push(text::caption(s.genre.clone()));
        let play = row::with_capacity(2).spacing(12).align_y(Alignment::Center).push(self.picture(&s.logo)).push(info);
        let mut line = row::with_capacity(6)
            .spacing(8)
            .align_y(Alignment::Center)
            .push(button::custom(play).width(Length::Fill).padding([6, 12]).class(lapin_ux_ui::nav_item(self.station == Some(i))).on_press(Message::PlayStation(i)));
        if movable {
            let last = self.stations.len() - 1;
            line = line
                .push(button::icon(icon::from_name("go-up-symbolic")).name("Move station up").on_press_maybe((i > 0).then_some(on(Msg::Move(i, true)))))
                .push(button::icon(icon::from_name("go-down-symbolic")).name("Move station down").on_press_maybe((i < last).then_some(on(Msg::Move(i, false)))));
        }
        line.push(button::icon(icon::from_name(if s.favourite { "starred-symbolic" } else { "non-starred-symbolic" })).name(if s.favourite { "Remove from favourites" } else { "Add to favourites" }).on_press(on(Msg::Favourite(i))))
            .push(button::icon(icon::from_name("document-edit-symbolic")).name("Edit station").on_press(on(Msg::Edit(i))))
            .push(button::icon(icon::from_name("edit-delete-symbolic")).name("Delete station").on_press(on(Msg::Delete(i))))
            .into()
    }

    /// The directory search and its results.
    fn directory(&self) -> Element<'_, Message> {
        let state = &self.radio;
        let on = Message::Radio;
        let field = |hint: &'static str, value: &str, make: fn(String) -> Msg| {
            text_input::text_input(hint, value.to_owned()).on_input(move |v| on(make(v))).on_submit(move |_| on(Msg::Search))
        };
        let mut search = row::with_capacity(5)
            .spacing(8)
            .align_y(Alignment::Center)
            .push(field("Station name", &state.query.name, Msg::Name))
            .push(field("Genre", &state.query.genre, Msg::Genre))
            .push(field("Country", &state.query.country, Msg::Country))
            .push(button::suggested("Search").on_press_maybe((!state.busy).then_some(on(Msg::Search))));
        if state.searched || state.error.is_some() || state.busy {
            search = search.push(button::standard("Close results").on_press(on(Msg::CloseResults)));
        }
        let mut col = column::with_capacity(state.results.len() + 5)
            .spacing(8)
            .push(text::title4("Find stations"))
            .push(text::caption(DIRECTORY))
            .push(search);
        for (i, f) in state.results.iter().enumerate() {
            let info = column::with_capacity(2).push(text::body(f.name.clone())).push(text::caption(f.caption()));
            let saved = self.stations.iter().any(|s| s.url == f.url);
            col = col.push(
                row::with_capacity(2)
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .push(button::custom(info).width(Length::Fill).padding([6, 12]).class(lapin_ux_ui::nav_item(false)).on_press(on(Msg::PlayFound(i))))
                    .push(button::standard(if saved { "Added" } else { "Add" }).on_press_maybe((!saved).then_some(on(Msg::AddFound(i))))),
            );
        }
        if state.busy {
            col = col.push(text::body("Searching..."));
        } else if let Some(why) = &state.error {
            col = col.push(text::body(why.clone()));
        } else if state.searched && state.results.is_empty() {
            col = col.push(text::body("No stations match."));
        }
        if state.more && !state.busy {
            col = col.push(button::standard("Show more").on_press(on(Msg::More)));
        }
        a11y::group("Find stations", col)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(index: Option<usize>, name: &str, url: &str) -> Form {
        Form { index, name: name.into(), url: url.into(), ..Form::default() }
    }

    #[test]
    fn a_form_needs_a_name_and_a_stream_address() {
        assert!(form(None, "Mine", "https://example.org/live").ready());
        assert!(!form(None, " ", "https://example.org/live").ready());
        assert!(!form(None, "Mine", "file:///etc/passwd").ready());
    }

    #[test]
    fn editing_keeps_the_star_and_drops_the_directory_tie_only_on_a_change() {
        let old = Station { name: "A".into(), url: "https://example.org/a".into(), favourite: true, uuid: "id".into(), ..Station::default() };
        let same = form(Some(0), "A", "https://example.org/a ").station(Some(&old));
        assert_eq!((same.favourite, same.uuid.as_str()), (true, "id"));
        let renamed = form(Some(0), "My A", "https://example.org/a").station(Some(&old));
        assert_eq!((renamed.favourite, renamed.uuid.as_str()), (true, ""));
        assert!(form(None, "B", "https://example.org/b").station(None).uuid.is_empty());
    }

    #[test]
    fn the_playing_station_follows_a_move() {
        assert_eq!(swapped(Some(1), 1, 0), Some(0));
        assert_eq!(swapped(Some(0), 1, 0), Some(1));
        assert_eq!(swapped(Some(2), 1, 0), Some(2));
        assert_eq!(swapped(None, 1, 0), None);
    }
}
