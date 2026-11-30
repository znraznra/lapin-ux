// SPDX-License-Identifier: GPL-3.0-only
//! The music pages: Listen Now, the Browse lists, the library, albums, artists
//! and playlists.

use std::sync::Arc;

use super::*;
use crate::catalog::{self, Album, AlbumKey, Group};
use crate::playlists::Song;

/// The side of a cover on a card.
const CARD: f32 = 150.0;
/// The side of the cover at the top of an album page.
const COVER: f32 = 200.0;
/// Cards on one shelf.
const SHELF: usize = 12;
/// Songs listed on a long page.
const LONG: usize = 200;
/// Albums on a shelf of albums.
const ALBUM_SHELF: usize = 60;

const NO_MUSIC: &str = "No music found yet. Put music in your Music folder, in folders named Artist/Album.";
const NO_TAGS: &str = "These lists come from the details inside your music files. Turn on \"Read titles, artists and albums from the files\" in Settings.";
const GONE: &str = "This is no longer in your library.";

/// A page opened on top of a sidebar section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Album(AlbumKey),
    Artist(String),
    Genre(String),
    Year(u32),
    Composer(String),
    Folder(PathBuf),
    Playlist(u64),
    RecentlyPlayed,
    TopPicks,
}

impl From<&Track> for Song {
    fn from(t: &Track) -> Self {
        Song { title: t.title.clone(), artist: t.artist.clone(), target: t.path.to_string_lossy().into_owned(), video: t.kind == Kind::Video }
    }
}

impl From<&Item> for Song {
    fn from(i: &Item) -> Self {
        Song { title: i.title.clone(), artist: i.artist.clone(), target: i.target.clone(), video: i.kind == Kind::Video }
    }
}

impl From<&Song> for Item {
    fn from(s: &Song) -> Self {
        Item::new(s.title.clone(), s.artist.clone(), s.target.clone(), if s.video { Kind::Video } else { Kind::Audio })
    }
}

/// One line of the sidebar.
fn side_entry<'a>(icon_name: &'static str, label: String, selected: bool, message: Message) -> Element<'a, Message> {
    let content = row::with_capacity(2).spacing(12).align_y(Alignment::Center).push(icon::from_name(icon_name).size(16)).push(text::body(label));
    button::custom(content).width(Length::Fill).padding([8, 12]).class(lapin_ux_ui::nav_item(selected)).on_press(message).into()
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") }
}

/// A cover with two lines of text under it.
fn card<'a>(cover: Option<widget::image::Handle>, fallback: &'static str, title: String, sub: String, open: Message) -> Element<'a, Message> {
    let picture: Element<'a, Message> = match cover {
        Some(h) => container(widget::image(h).width(Length::Fixed(CARD)).height(Length::Fixed(CARD))).class(theme::Container::Card).into(),
        None => container(icon::from_name(fallback).size(64)).center_x(Length::Fixed(CARD)).padding([24, 0]).class(theme::Container::Card).into(),
    };
    let face = column::with_capacity(3)
        .spacing(6)
        .align_x(Alignment::Center)
        .push(picture)
        .push(text::body(title).width(Length::Fixed(CARD)))
        .push(text::caption(sub).width(Length::Fixed(CARD)));
    button::custom(face).padding(4).class(theme::Button::Text).on_press(open).into()
}

/// Cards that wrap, filling the page.
fn grid<'a>(cards: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(container(widget::flex_row(cards).row_spacing(12).column_spacing(12)).padding(16)).height(Length::Fill).into()
}

/// A titled row of cards that scrolls sideways, with "See all" at its end.
fn shelf_row<'a>(title: &'static str, cards: Vec<Element<'a, Message>>, see_all: Option<Message>) -> Element<'a, Message> {
    let mut head = row::with_capacity(2).align_y(Alignment::Center).push(text::title3(title).width(Length::Fill));
    if let Some(m) = see_all {
        head = head.push(button::text("See all").trailing_icon(icon::from_name("go-next-symbolic").handle()).on_press(m));
    }
    let mut line = row::with_capacity(cards.len()).spacing(12);
    for c in cards {
        line = line.push(c);
    }
    column::with_capacity(2).spacing(8).push(head).push(scrollable::horizontal(container(line).padding([0, 0, 12, 0]))).into()
}

/// Shelves one under the other.
fn stack<'a>(parts: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let mut col = column::with_capacity(parts.len()).spacing(16).padding([8, 16]);
    for p in parts {
        col = col.push(p);
    }
    scrollable(col).height(Length::Fill).into()
}

/// Play, Shuffle and Add to playlist for a set of songs.
fn play_actions<'a>(items: Arc<Vec<Item>>) -> Option<Element<'a, Message>> {
    if items.is_empty() {
        return None;
    }
    let songs: Vec<Song> = items.iter().map(Song::from).collect();
    Some(
        row::with_capacity(3)
            .spacing(8)
            .push(button::suggested("Play").on_press(Message::PlayList(items.clone(), 0)))
            .push(button::standard("Shuffle").on_press(Message::PlayShuffled(items)))
            .push(button::standard("Add to playlist").on_press(Message::AddToPlaylist(songs)))
            .into(),
    )
}

impl App {
    // ---- moving around ----

    pub(super) fn show_section(&mut self, section: Section) {
        self.selection = None;
        self.pages.clear();
        self.confirm_delete = None;
        self.prefs.capturing = None;
        self.section = section;
    }

    pub(super) fn open_page(&mut self, page: Page) {
        self.selection = None;
        self.confirm_delete = None;
        // A playlist is picked in the sidebar, so it starts afresh.
        if matches!(page, Page::Playlist(_)) {
            self.pages.clear();
        }
        if self.pages.last() != Some(&page) {
            self.pages.push(page);
        }
    }

    pub(super) fn go_back(&mut self) {
        self.selection = None;
        self.confirm_delete = None;
        self.pages.pop();
    }

    // ---- playlists ----

    /// Applies a change and saves it. Playlists that could not be read are left
    /// alone.
    pub(super) fn change_playlists(&mut self, change: impl FnOnce(&mut playlists::Playlists) -> bool) {
        if self.playlists_error.is_some() {
            self.notice = Some("Your playlists could not be read, so changes are not saved. Fix or move playlists.json in the player's settings folder.".into());
            return;
        }
        if !change(&mut self.playlists) {
            return;
        }
        if let Err(e) = self.playlists.save(&playlists_path()) {
            self.notice = Some(format!("Your playlists could not be saved: {e}"));
        }
    }

    pub(super) fn add_to_playlist(&mut self, id: u64) {
        let Some(songs) = self.adding.take() else { return };
        let Some(name) = self.playlists.get(id).map(|p| p.name.clone()) else { return };
        self.notice = Some(format!("Added {} to {name}.", plural(songs.len(), "song")));
        self.change_playlists(|p| p.add(id, &songs));
    }

    /// Makes a playlist. Songs waiting to be added go into it, otherwise it
    /// opens, ready to be filled.
    pub(super) fn create_playlist(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let mut made = None;
        self.change_playlists(|p| {
            made = Some(p.create(name));
            true
        });
        let Some(id) = made else {
            self.adding = None;
            return;
        };
        if self.adding.is_some() {
            self.add_to_playlist(id);
        } else {
            self.open_page(Page::Playlist(id));
        }
    }

    pub(super) fn rename_playlist(&mut self, id: u64, name: &str) {
        let name = name.trim();
        if !name.is_empty() {
            self.change_playlists(|p| p.rename(id, name));
        }
    }

    pub(super) fn delete_playlist(&mut self, id: u64) {
        self.confirm_delete = None;
        self.change_playlists(|p| p.remove(id));
        if self.playlists.get(id).is_none() {
            self.pages.retain(|p| *p != Page::Playlist(id));
        }
    }

    /// Asks which playlist the waiting songs go into.
    pub(super) fn add_bar(&self) -> Option<Element<'_, Message>> {
        let songs = self.adding.as_ref()?;
        let mut choices: Vec<Element<'_, Message>> = Vec::with_capacity(self.playlists.lists.len() + 3);
        choices.push(text::body(format!("Add {} to:", plural(songs.len(), "song"))).into());
        for p in &self.playlists.lists {
            choices.push(button::standard(p.name.clone()).on_press(Message::AddTo(p.id)).into());
        }
        choices.push(button::suggested("New playlist...").on_press(Message::AddToNew).into());
        choices.push(button::text("Cancel").on_press(Message::CancelAdd).into());
        Some(container(widget::flex_row(choices).row_spacing(8).column_spacing(8)).padding([6, 12]).into())
    }

    // ---- sidebar ----

    pub(super) fn sidebar(&self) -> Element<'_, Message> {
        let in_playlist = matches!(self.pages.first(), Some(Page::Playlist(_)));
        let entry = |s: Section| side_entry(s.icon(), s.label().to_string(), self.section == s && !in_playlist, Message::Show(s));
        let heading = |t: &'static str| container(text::caption(t)).padding([8, 12, 2, 12]);
        let mut nav = column::with_capacity(20 + self.playlists.lists.len()).spacing(2);
        nav = nav.push(text_input::search_input("Search", &self.search).on_input(Message::Search).on_clear(Message::Search(String::new())));
        nav = nav.push(entry(Section::ListenNow));
        nav = nav.push(heading("Browse"));
        for s in [Section::Genres, Section::Years, Section::Composers, Section::Folders] {
            nav = nav.push(entry(s));
        }
        nav = nav.push(container(entry(Section::Radio)).padding([8, 0, 0, 0]));
        nav = nav.push(heading("Library"));
        for s in [Section::RecentlyAdded, Section::Artists, Section::Albums, Section::Songs, Section::Favourites, Section::Videos, Section::MadeForYou] {
            nav = nav.push(entry(s));
        }
        nav = nav.push(heading("Playlists"));
        for p in &self.playlists.lists {
            let open = self.pages.first() == Some(&Page::Playlist(p.id));
            nav = nav.push(side_entry("view-list-symbolic", p.name.clone(), open, Message::Open(Page::Playlist(p.id))));
        }
        nav = nav.push(side_entry("list-add-symbolic", "New playlist".to_string(), false, Message::NewPlaylist));
        let page = column::with_capacity(2).push(scrollable(nav).height(Length::Fill)).push(entry(Section::Settings));
        container(lapin_ux_ui::a11y::group("Library", page)).width(Length::Fixed(230.0)).padding(8).into()
    }

    // ---- parts of a page ----

    /// A page title, with Back when the page was opened from another one.
    fn titled<'a>(&'a self, title: String, extra: Option<Element<'a, Message>>, content: Element<'a, Message>) -> Element<'a, Message> {
        let mut head = row::with_capacity(3).spacing(12).align_y(Alignment::Center);
        let root_playlist = self.pages.len() == 1 && matches!(self.pages[0], Page::Playlist(_));
        if !self.pages.is_empty() && !root_playlist {
            head = head.push(button::icon(icon::from_name("go-previous-symbolic")).name("Back").on_press(Message::Back));
        }
        head = head.push(text::title2(title).width(Length::Fill));
        if let Some(extra) = extra {
            head = head.push(extra);
        }
        column::with_capacity(2).push(container(head).padding([12, 16, 4, 16])).push(content).height(Length::Fill).into()
    }

    pub(super) fn empty(&self, msg: &str) -> Element<'_, Message> {
        container(text::body(msg.to_string())).center(Length::Fill).into()
    }

    fn cover_of(&self, songs: &[usize]) -> Option<widget::image::Handle> {
        if !self.settings.show_covers {
            return None;
        }
        songs.iter().filter_map(|&i| self.tracks.get(i)).find_map(|t| t.path.parent().and_then(|d| self.covers.get(d))).cloned()
    }

    fn tracks_at(&self, songs: &[usize]) -> Vec<&Track> {
        songs.iter().filter_map(|&i| self.tracks.get(i)).collect()
    }

    /// Whether any of these songs matches the search.
    fn shows(&self, songs: &[usize]) -> bool {
        songs.iter().filter_map(|&i| self.tracks.get(i)).any(|t| library::matches(t, &self.search))
    }

    fn items_of(&self, songs: &[usize]) -> Arc<Vec<Item>> {
        Arc::new(self.tracks_at(songs).into_iter().map(Item::from).collect())
    }

    fn album_card<'a>(&'a self, album: &'a Album) -> Element<'a, Message> {
        let sub = if album.artist.is_empty() { plural(album.tracks.len(), "song") } else { album.artist.clone() };
        card(self.cover_of(&album.tracks), "media-optical-symbolic", album.key.name.clone(), sub, Message::Open(Page::Album(album.key.clone())))
    }

    fn artist_card<'a>(&'a self, artist: &'a Group) -> Element<'a, Message> {
        card(self.cover_of(&artist.tracks), "avatar-default-symbolic", artist.name.clone(), plural(artist.tracks.len(), "song"), Message::Open(Page::Artist(artist.name.clone())))
    }

    /// A card per song. Each plays the list from its own place.
    fn song_cards<'a>(&'a self, songs: &[usize]) -> Vec<Element<'a, Message>> {
        let items = self.items_of(songs);
        self.tracks_at(songs)
            .into_iter()
            .enumerate()
            .map(|(i, t)| card(self.cover_of(&[songs[i]]), "audio-x-generic-symbolic", t.title.clone(), t.artist.clone(), Message::PlayList(items.clone(), i)))
            .collect()
    }

    fn is_playing(&self, target: &str) -> bool {
        self.playing.as_ref().is_some_and(|p| p.target == target)
    }

    /// Songs as lines, with their track numbers on an album page.
    fn song_column<'a>(&'a self, tracks: &[&'a Track], numbered: bool) -> Element<'a, Message> {
        let items: Arc<Vec<Item>> = Arc::new(tracks.iter().map(|&t| Item::from(t)).collect());
        let mut col = column::with_capacity(tracks.len()).spacing(2);
        for (i, &t) in tracks.iter().enumerate() {
            let lead: Element<'a, Message> = if numbered {
                let n = if t.meta.number > 0 { t.meta.number as usize } else { i + 1 };
                text::body(n.to_string()).width(Length::Fixed(28.0)).into()
            } else {
                icon::from_name(if t.kind == Kind::Video { "video-x-generic-symbolic" } else { "audio-x-generic-symbolic" }).size(16).into()
            };
            let sub = if t.artist.is_empty() { String::new() } else { format!("{} - {}", t.artist, t.album).trim_end_matches(" - ").to_string() };
            let content = row::with_capacity(3)
                .spacing(12)
                .align_y(Alignment::Center)
                .push(lead)
                .push(text::body(t.title.clone()).width(Length::FillPortion(3)))
                .push(text::caption(sub).width(Length::FillPortion(2)));
            let key = t.path.to_string_lossy().into_owned();
            let fav = self.favourites.contains(&key);
            let play = button::custom(content).width(Length::Fill).padding([6, 12]).class(lapin_ux_ui::nav_item(self.is_playing(&items[i].target))).on_press(Message::PlayList(items.clone(), i));
            let star = button::icon(icon::from_name(if fav { "starred-symbolic" } else { "non-starred-symbolic" }))
                .name(if fav { "Remove from favourites" } else { "Add to favourites" })
                .on_press(Message::ToggleFavourite(key));
            let add = button::icon(icon::from_name("list-add-symbolic")).name("Add to playlist").on_press(Message::AddToPlaylist(vec![Song::from(t)]));
            col = col.push(row::with_capacity(3).spacing(4).align_y(Alignment::Center).push(play).push(star).push(add));
        }
        col.into()
    }

    pub(super) fn track_rows<'a>(&'a self, tracks: Vec<&'a Track>) -> Element<'a, Message> {
        if tracks.is_empty() {
            return self.empty(if self.scanning { "Looking for your music and videos..." } else { "Nothing here yet. Put music in your Music folder or videos in Videos, or use File > Open." });
        }
        scrollable(container(self.song_column(&tracks, false)).padding([0, 8])).height(Length::Fill).into()
    }

    pub(super) fn visible_tracks(&self, kind: Kind) -> Vec<&Track> {
        self.tracks.iter().filter(|t| t.kind == kind && library::matches(t, &self.search)).collect()
    }

    /// The songs the page on screen lists, in its order: what Select all picks.
    /// Pages that show cards or stations list none.
    pub(super) fn shown_songs(&self) -> Vec<Song> {
        let numbers = match self.pages.last() {
            Some(Page::Album(key)) => self.catalog.album(key).map(|a| a.tracks.clone()),
            Some(Page::Artist(name)) => catalog::group(&self.catalog.artists, name).map(|g| g.tracks.clone()),
            Some(Page::Genre(name)) => catalog::group(&self.catalog.genres, name).map(|g| g.tracks.clone()),
            Some(Page::Year(year)) => catalog::group(&self.catalog.years, &year.to_string()).map(|g| g.tracks.clone()),
            Some(Page::Composer(name)) => catalog::group(&self.catalog.composers, name).map(|g| g.tracks.clone()),
            Some(Page::Folder(dir)) => Some(catalog::folder(&self.tracks, dir).1),
            Some(Page::Playlist(id)) => return self.playlists.get(*id).map(|p| p.songs.clone()).unwrap_or_default(),
            Some(Page::RecentlyPlayed) => Some(catalog::recently_played(&self.tracks, &self.played)),
            Some(Page::TopPicks) => Some(self.top_picks(LONG)),
            None => {
                let tracks = match self.section {
                    Section::Songs => self.visible_tracks(Kind::Audio),
                    Section::Favourites => self.favourite_tracks(),
                    Section::Videos if !self.video_on => self.visible_tracks(Kind::Video),
                    _ => Vec::new(),
                };
                return tracks.into_iter().map(Song::from).collect();
            }
        };
        self.tracks_at(&numbers.unwrap_or_default()).into_iter().map(Song::from).collect()
    }

    fn favourite_tracks(&self) -> Vec<&Track> {
        self.visible_tracks(Kind::Audio).into_iter().filter(|t| self.favourites.contains(t.path.to_string_lossy().as_ref())).collect()
    }

    /// The most played songs, most played first.
    fn top_picks(&self, n: usize) -> Vec<usize> {
        let count = |t: &Track| self.plays.get(t.path.to_string_lossy().as_ref()).copied().unwrap_or(0);
        let mut songs: Vec<(u32, usize)> = self.tracks.iter().enumerate().filter(|(_, t)| t.kind == Kind::Audio).map(|(i, t)| (count(t), i)).filter(|(c, _)| *c > 0).collect();
        songs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        songs.into_iter().take(n).map(|(_, i)| i).collect()
    }

    /// A list of songs on a page, cut short when it is very long.
    fn limited<'a>(&'a self, songs: &[usize], numbered: bool) -> Element<'a, Message> {
        let shown = self.tracks_at(&songs[..songs.len().min(LONG)]);
        let list = self.song_column(&shown, numbered);
        if songs.len() <= LONG {
            return list;
        }
        column::with_capacity(2)
            .spacing(8)
            .push(list)
            .push(text::caption(format!("Showing the first {LONG} of {} songs. Play includes every song.", songs.len())))
            .into()
    }

    // ---- sections ----

    /// The sidebar sections that are about music.
    pub(super) fn library_section(&self) -> Element<'_, Message> {
        let title = self.section.label().to_string();
        match self.section {
            Section::ListenNow => self.listen_now(),
            Section::Genres => self.groups(title, &self.catalog.genres, "folder-music-symbolic", |g| Page::Genre(g.name.clone())),
            Section::Years => self.groups(title, &self.catalog.years, "x-office-calendar-symbolic", |g| Page::Year(g.name.parse().unwrap_or(0))),
            Section::Composers => self.groups(title, &self.catalog.composers, "avatar-default-symbolic", |g| Page::Composer(g.name.clone())),
            Section::Folders => self.titled(title, None, self.library_folders()),
            Section::RecentlyAdded => self.titled(title, None, self.recently_added()),
            Section::Artists => {
                let cards: Vec<_> = self.catalog.artists.iter().filter(|a| self.shows(&a.tracks)).map(|a| self.artist_card(a)).collect();
                self.titled(title, None, self.cards_or_empty(cards))
            }
            Section::Albums => {
                let cards: Vec<_> = self.catalog.albums.iter().filter(|a| self.shows(&a.tracks)).map(|a| self.album_card(a)).collect();
                self.titled(title, None, self.cards_or_empty(cards))
            }
            Section::Songs => self.titled(title, None, self.track_rows(self.visible_tracks(Kind::Audio))),
            Section::Favourites => self.titled(title, None, self.track_rows(self.favourite_tracks())),
            // The others draw their own pages.
            _ => self.empty(""),
        }
    }

    fn cards_or_empty<'a>(&'a self, cards: Vec<Element<'a, Message>>) -> Element<'a, Message> {
        if cards.is_empty() {
            return self.empty(if self.scanning { "Looking for your music..." } else { NO_MUSIC });
        }
        grid(cards)
    }

    /// Genres, years and composers, which only the files themselves know.
    fn groups<'a>(&'a self, title: String, groups: &'a [Group], fallback: &'static str, page: impl Fn(&Group) -> Page) -> Element<'a, Message> {
        let content = if !self.settings.use_tags {
            self.empty(NO_TAGS)
        } else {
            let cards: Vec<_> = groups
                .iter()
                .filter(|g| self.shows(&g.tracks))
                .map(|g| card(self.cover_of(&g.tracks), fallback, g.name.clone(), plural(g.tracks.len(), "song"), Message::Open(page(g))))
                .collect();
            if cards.is_empty() {
                self.empty(if self.scanning { "Looking for your music..." } else { "None of your music says yet." })
            } else {
                grid(cards)
            }
        };
        self.titled(title, None, content)
    }

    fn folder_card<'a>(dir: &Path, name: String, songs: usize) -> Element<'a, Message> {
        card(None, "folder-symbolic", name, plural(songs, "song"), Message::Open(Page::Folder(dir.to_path_buf())))
    }

    fn library_folders(&self) -> Element<'_, Message> {
        let cards: Vec<Element<'_, Message>> = self
            .settings
            .roots()
            .iter()
            .map(|dir| (dir.clone(), catalog::under(&self.tracks, dir).len()))
            .filter(|(_, n)| *n > 0)
            .map(|(dir, n)| Self::folder_card(&dir, dir.file_name().map_or_else(|| dir.display().to_string(), |f| f.to_string_lossy().into_owned()), n))
            .collect();
        self.cards_or_empty(cards)
    }

    fn recently_added(&self) -> Element<'_, Message> {
        let albums: Vec<_> = self.catalog.recent_albums().into_iter().filter(|a| self.shows(&a.tracks)).take(ALBUM_SHELF).map(|a| self.album_card(a)).collect();
        let songs: Vec<usize> = self.catalog.recent.iter().copied().filter(|&i| self.tracks.get(i).is_some_and(|t| library::matches(t, &self.search))).take(LONG).collect();
        let mut parts = Vec::with_capacity(2);
        if !albums.is_empty() {
            parts.push(shelf_row("Albums", albums, None));
        }
        if !songs.is_empty() {
            parts.push(column::with_capacity(2).spacing(8).push(text::title3("Songs")).push(self.song_column(&self.tracks_at(&songs), false)).into());
        }
        if parts.is_empty() {
            return self.empty(if self.scanning { "Looking for your music..." } else { NO_MUSIC });
        }
        stack(parts)
    }

    fn listen_now(&self) -> Element<'_, Message> {
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        let favourites: Vec<_> = self.stations.iter().enumerate().filter(|(_, s)| s.favourite).collect();
        if !favourites.is_empty() {
            let mut col = column::with_capacity(favourites.len() + 1).spacing(2).push(text::title3("Favourite stations"));
            for (i, s) in favourites {
                col = col.push(side_entry("network-wireless-symbolic", s.name.clone(), false, Message::PlayStation(i)));
            }
            parts.push(col.into());
        }
        let top = self.top_picks(SHELF);
        if !top.is_empty() {
            parts.push(shelf_row("Top Picks", self.song_cards(&top), Some(Message::Open(Page::TopPicks))));
        }
        let mut played = catalog::recently_played(&self.tracks, &self.played);
        played.truncate(SHELF);
        if !played.is_empty() {
            parts.push(shelf_row("Recently Played", self.song_cards(&played), Some(Message::Open(Page::RecentlyPlayed))));
        }
        let albums: Vec<_> = self.catalog.recent_albums().into_iter().take(SHELF).map(|a| self.album_card(a)).collect();
        let added = if albums.is_empty() { self.song_cards(&self.catalog.recent[..self.catalog.recent.len().min(SHELF)]) } else { albums };
        if !added.is_empty() {
            parts.push(shelf_row("Recently Added", added, Some(Message::Show(Section::RecentlyAdded))));
        }
        let content = if parts.is_empty() {
            self.empty(if self.scanning { "Looking for your music..." } else { "Welcome. Put music in your Music folder, add a radio station, or use File > Open." })
        } else {
            stack(parts)
        };
        let settings = button::icon(icon::from_name("preferences-system-symbolic")).name("Settings").on_press(Message::Show(Section::Settings));
        self.titled("Listen Now".to_string(), Some(settings.into()), content)
    }

    // ---- pages ----

    pub(super) fn page_view<'a>(&'a self, page: &'a Page) -> Element<'a, Message> {
        match page {
            Page::Album(key) => match self.catalog.album(key) {
                Some(album) => self.album_page(album),
                None => self.gone(key.name.clone()),
            },
            Page::Artist(name) => match catalog::group(&self.catalog.artists, name) {
                Some(g) => self.group_page(g, true),
                None => self.gone(name.clone()),
            },
            Page::Genre(name) => match catalog::group(&self.catalog.genres, name) {
                Some(g) => self.group_page(g, true),
                None => self.gone(name.clone()),
            },
            Page::Year(year) => match catalog::group(&self.catalog.years, &year.to_string()) {
                Some(g) => self.group_page(g, true),
                None => self.gone(year.to_string()),
            },
            Page::Composer(name) => match catalog::group(&self.catalog.composers, name) {
                Some(g) => self.group_page(g, false),
                None => self.gone(name.clone()),
            },
            Page::Folder(dir) => self.folder_page(dir),
            Page::Playlist(id) => self.playlist_page(*id),
            Page::RecentlyPlayed => self.song_page("Recently Played", catalog::recently_played(&self.tracks, &self.played)),
            Page::TopPicks => self.song_page("Top Picks", self.top_picks(usize::MAX)),
        }
    }

    fn gone(&self, title: String) -> Element<'_, Message> {
        self.titled(title, None, self.empty(GONE))
    }

    fn album_page<'a>(&'a self, album: &'a Album) -> Element<'a, Message> {
        let picture: Element<'a, Message> = match self.cover_of(&album.tracks) {
            Some(h) => container(widget::image(h).width(Length::Fixed(COVER)).height(Length::Fixed(COVER))).class(theme::Container::Card).into(),
            None => container(icon::from_name("media-optical-symbolic").size(96)).center_x(Length::Fixed(COVER)).padding([48, 0]).class(theme::Container::Card).into(),
        };
        let mut about = column::with_capacity(3).spacing(8);
        if catalog::group(&self.catalog.artists, &album.artist).is_some() {
            about = about.push(button::text(album.artist.clone()).on_press(Message::Open(Page::Artist(album.artist.clone()))));
        } else if !album.artist.is_empty() {
            // "Various artists", or an album artist no song is filed under
            about = about.push(text::body(album.artist.clone()));
        }
        let count = plural(album.tracks.len(), "song");
        about = about.push(text::body(if album.year > 0 { format!("{} · {count}", album.year) } else { count }));
        if let Some(actions) = play_actions(self.items_of(&album.tracks)) {
            about = about.push(actions);
        }
        let head = row::with_capacity(2).spacing(16).push(picture).push(about);
        let parts = vec![head.into(), self.limited(&album.tracks, true)];
        self.titled(album.key.name.clone(), None, stack(parts))
    }

    /// An artist, genre, year or composer: their albums and songs.
    fn group_page<'a>(&'a self, group: &'a Group, with_albums: bool) -> Element<'a, Message> {
        let mut parts: Vec<Element<'a, Message>> = Vec::with_capacity(3);
        parts.extend(play_actions(self.items_of(&group.tracks)));
        if with_albums {
            let albums: Vec<_> = self.catalog.albums_with(&group.tracks).into_iter().take(ALBUM_SHELF).map(|a| self.album_card(a)).collect();
            if !albums.is_empty() {
                parts.push(shelf_row("Albums", albums, None));
            }
        }
        parts.push(self.limited(&group.tracks, false));
        self.titled(group.name.clone(), None, stack(parts))
    }

    fn folder_page<'a>(&'a self, dir: &'a Path) -> Element<'a, Message> {
        let (folders, songs) = catalog::folder(&self.tracks, dir);
        let name = |d: &Path| d.file_name().map_or_else(|| d.display().to_string(), |f| f.to_string_lossy().into_owned());
        if folders.is_empty() && songs.is_empty() {
            return self.gone(name(dir));
        }
        let mut parts: Vec<Element<'a, Message>> = Vec::with_capacity(3);
        parts.extend(play_actions(self.items_of(&catalog::under(&self.tracks, dir))));
        if !folders.is_empty() {
            let cards = folders.iter().map(|(d, n)| Self::folder_card(d, name(d), *n)).collect();
            parts.push(widget::flex_row(cards).row_spacing(12).column_spacing(12).into());
        }
        if !songs.is_empty() {
            parts.push(self.limited(&songs, false));
        }
        self.titled(name(dir), None, stack(parts))
    }

    fn song_page<'a>(&'a self, title: &'static str, songs: Vec<usize>) -> Element<'a, Message> {
        let content = if songs.is_empty() {
            self.empty("Nothing has been played yet.")
        } else {
            let mut parts: Vec<Element<'a, Message>> = Vec::with_capacity(2);
            parts.extend(play_actions(self.items_of(&songs)));
            parts.push(self.limited(&songs, false));
            stack(parts)
        };
        self.titled(title.to_string(), None, content)
    }

    fn playlist_page(&self, id: u64) -> Element<'_, Message> {
        let Some(list) = self.playlists.get(id) else {
            return self.titled("Playlist".to_string(), None, self.empty("This playlist is gone."));
        };
        let items: Arc<Vec<Item>> = Arc::new(list.songs.iter().map(Item::from).collect());
        let mut actions = row::with_capacity(4).spacing(8);
        if !items.is_empty() {
            actions = actions
                .push(button::suggested("Play").on_press(Message::PlayList(items.clone(), 0)))
                .push(button::standard("Shuffle").on_press(Message::PlayShuffled(items.clone())));
        }
        actions = actions
            .push(button::standard("Rename").on_press(Message::RenamePlaylist(id)))
            .push(button::standard("Delete").on_press(Message::AskDeletePlaylist(id)));
        let mut parts: Vec<Element<'_, Message>> = vec![actions.into()];
        if self.confirm_delete == Some(id) {
            parts.push(
                row::with_capacity(3)
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .push(text::body("Delete this playlist? Your files are not removed."))
                    .push(button::destructive("Delete").on_press(Message::DeletePlaylist(id)))
                    .push(button::standard("Keep").on_press(Message::KeepPlaylist))
                    .into(),
            );
        }
        if list.songs.is_empty() {
            parts.push(text::body("This playlist is empty. Use \"Add to playlist\" beside any song.").into());
        } else {
            let mut col = column::with_capacity(list.songs.len()).spacing(2);
            let last = list.songs.len() - 1;
            for (i, song) in list.songs.iter().enumerate() {
                let content = row::with_capacity(3)
                    .spacing(12)
                    .align_y(Alignment::Center)
                    .push(icon::from_name(if song.video { "video-x-generic-symbolic" } else { "audio-x-generic-symbolic" }).size(16))
                    .push(text::body(song.title.clone()).width(Length::FillPortion(3)))
                    .push(text::caption(song.artist.clone()).width(Length::FillPortion(2)));
                let play = button::custom(content).width(Length::Fill).padding([6, 12]).class(lapin_ux_ui::nav_item(self.is_playing(&song.target))).on_press(Message::PlayList(items.clone(), i));
                let up = button::icon(icon::from_name("go-up-symbolic")).name("Move up").on_press_maybe((i > 0).then_some(Message::MoveSong(id, i, true)));
                let down = button::icon(icon::from_name("go-down-symbolic")).name("Move down").on_press_maybe((i < last).then_some(Message::MoveSong(id, i, false)));
                let remove = button::icon(icon::from_name("list-remove-symbolic")).name("Remove from playlist").on_press(Message::RemoveSong(id, i));
                col = col.push(row::with_capacity(4).spacing(4).align_y(Alignment::Center).push(play).push(up).push(down).push(remove));
            }
            parts.push(col.into());
        }
        self.titled(list.name.clone(), None, stack(parts))
    }
}
