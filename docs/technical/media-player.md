# Media Player (`lapin-ux-media-player`)

An offline player for music and video, with internet radio when you ask for it (#222). App ID `dev.lapinux.MediaPlayer`, package `lapin-ux-media-player`. Start search finds "Media Player"; About and Apps say "Lapin Media Player". Nothing leaves the computer until you ask for it: playing a station, typing a web address into Open, searching or updating from the station directory, or adding or saving a station that has a logo.

## Engine

The player runs `mpv` as its own process and drives it over mpv's JSON IPC socket (`--input-ipc-server`). Reasons:

- For this engine mpv stays a separate program that is not linked into the player. It needs no fork patches (`git diff packaging/` shows no change to any `*.patch`). The video engine is different: the player links libmpv for it.
- A codec crash ends mpv, not the window. The player shows that playback stopped.
- Music and radio use this process only. Video is the one exception, see "Video in the window" below.
- mpv runs with `--config-dir=~/.config/dev.lapinux.MediaPlayer/mpv`, so stock mpv is never changed. `~/.config/mpv/mpv.conf` is read only when you press "Copy my mpv settings" (see Settings).

When libmpv cannot start, video falls back to this process and opens in mpv's own window (`--wayland-app-id=dev.lapinux.MediaPlayer.Video`), with a notice.

## Two views

- **Music library**: a search box and a sidebar with Listen Now, Browse (Genres, Years, Composers, Folders), Radio, Library (Recently Added, Artists, Albums, Songs, Favourite Songs, Videos, Made for You), your Playlists and Settings, plus a transport bar (previous, play/pause, next, shuffle, repeat, seek, volume, output device, queue). Cards show album pictures, or a coloured tile where there is none.
- **Video mode**: Videos lists the video files found; playing one shows the picture inside the window (see below) with the playlist beside it.

## Music pages

- Listen Now has shelves for Top Picks, Recently Played and Recently Added. "See all" opens the whole list, and Back returns.
- Albums, artists, genres, years, composers and folders each open their own page with Play, Shuffle and Add to playlist. Albums are grouped by album name and album artist, so two albums with the same name stay apart, also when their files share a folder. Their songs are in disc and track order; the disc comes from the tag, or from a disc folder such as CD1.
- Playlists are listed in the sidebar. A playlist page plays, shuffles, renames and deletes it (deleting asks first), and moves or removes songs. Songs are added from a song row or a whole page. Playlists are kept in `playlists.json` in the player's folder; if that file cannot be read the player says so and does not write over it.
- Genre, year, composer, album artist, disc and track number come from the tags. Without tags, or with tag reading switched off, those lists stay empty.
- Searching shows matching songs.

The window follows the system light or dark theme and does not set a theme of its own.

## Menus

The menu bar has File, Edit, Media, View, Controls, Playlist, Window and Help (`menus.rs`). Items that can't be used right now are greyed out, items that are on have a tick, and some open a second list. Escape closes an open menu before it closes the details panel or leaves full screen.

- **File:** open a file or folder, add a folder to the library, import and export stations, quit.
- **Edit:** select all, rename or delete the open playlist, tags and cover art, add a radio station, preferences.
- **Media:** open a file, folder or web address, open a disc or device (audio CD, DVD, Blu-ray disc, camera), recent files, add to a playlist, save the queue as a playlist, properties, tags and cover art, show in Explorer.
- **View:** library, now playing, video, mini player, full screen, show or hide the sidebar and the queue, output device, statistics.
- **Controls:** play, stop, previous, next, jumps of 10 seconds and 1 minute, go to a time, chapters, speed, A-B loop, repeat, shuffle, frame steps, volume and mute, audio and subtitle tracks, add a subtitle file, audio and subtitle delay.
- **Playlist:** new playlist, add to a playlist, import a playlist file, save the queue, play next, play later, clear the queue.
- **Window:** minimise, maximise, mini player, full screen, close.
- **Help:** about.

A right click on the video picture opens a second menu at the pointer with playback, speed, chapters, audio, subtitles and picture lists, full screen, mini player, queue, statistics, properties and show in Explorer.

Show in Explorer asks the file manager (`org.freedesktop.FileManager1`) to select the file, and opens the folder with `xdg-open` when none answers.

## Properties, statistics and tags

All three are in `info.rs`. They act on the one selected item, or on what's playing when nothing is selected.

- **Properties** lists the address or path, the tags, and what `ffprobe` reports about the format and each stream. For a stream it lists what is already known, without opening the address a second time.
- **Statistics** shows format, codecs, size, frame rate, hardware decoding and bitrates from mpv, over the picture or under the transport bar.
- **Tags and cover art** edits title, artist, album, album artist, genre, composer, date, track and disc in MP3, M4A, FLAC, Ogg (`.ogg`, `.oga`) and Opus files. A cover (JPEG or PNG, up to 20 MB) can be set or removed in MP3, M4A and FLAC files.

Saving never writes into the original. `ffmpeg` copies the streams into a new file in the same folder, and it replaces the original only when the sound is identical, the tags read back as typed, the cover count is right and the original didn't change meanwhile. Read-only files, files with a second name (hard links) and Ogg files that hold a picture or video are refused. The library is scanned again after a save.

Limits: custom tag frames and extended file attributes may be dropped by a save, a picture file in the folder is still shown instead of the cover inside the file, and the names shown for the item that's playing change the next time it's played.

## How it works

- The scan walks Music and Videos in the background and builds the library from file names and folders (artist and album from the folder layout). Music tags are then read in the background and replace those names, and covers are looked up (see "Dialogs, tags, covers and Settings"). Tags mpv reports while a file plays are shown in the transport bar and the desktop's media controls.
- Open and import/export ask for a path or address in a strip above the transport bar. `.m3u` and `.pls` playlists load; the queue exports as `.m3u`.
- Open takes a path, `~/...`, a `file://` address (percent codes are decoded) or a web address. Relative paths are resolved against the current folder, and an exported playlist always holds absolute paths. Playlists keep `=` in plain `.m3u` paths, apply `.pls` rules only inside `[playlist]`, and drop entries with a web address that is not http, https, mms, rtmp or rtsp. A target with a line break is refused on export.
- Files with names that are not valid UTF-8 are skipped by the scan, and the player shows how many entries it could not read.
- A file that fails to open is skipped; when every queue item fails in a row playback stops with a notice instead of cycling. Repeat One does not replay a failed file. mpv's end-of-file event for the file being replaced is ignored, so changing tracks never skips one. A refused seek (for example in a live stream) puts the position back and shows a notice. Streams are not counted in play counts.
- If the stations file cannot be read, the player shows a notice and does not overwrite it; a missing file just means no stations yet.
- Without `XDG_RUNTIME_DIR` the mpv socket lives in a private (0700) folder under the temp directory, removed on exit. mpv is stopped if it does not start in time.
- Play counts are kept in `~/.config/dev.lapinux.MediaPlayer/plays.json` and the time each file was last played in `played.json` beside it. They drive Listen Now and Made for You, and clearing the play history removes both. If they cannot be saved, the player says so. Stations are saved in the same folder, written atomically.
- Icon-only buttons have accessible names and the surfaces are grouped with `lapin_ux_ui::a11y::group`.

## Radio

- There are no built-in stations. Add one with a name, a stream address, and an optional genre and logo (a picture address or a file, PNG or JPEG), or import `.m3u` or `.json`. Both formats can be exported. Saved stations can be edited, deleted, made favourites and reordered (the move buttons are hidden while a filter is typed).
- **Find stations** searches [radio-browser.info](https://www.radio-browser.info/) by name, genre and country. Its homepage states that the data is public domain and the software GPL. The directory is contacted only when you press Search, Show more or the update button, with a User-Agent that holds the player's name and version and nothing else. A result can be played without saving it, or added.
- Updating brings the stations that came from the directory up to date and keeps their order and favourites. A station the directory no longer lists is kept as it was. Editing the name, address, genre or logo of such a station detaches it, so updates leave it alone.
- A station that had played and then stops is tried again after 2, 5, 10, 20 and 30 seconds. One that never played is not retried, and a notice says it could not be played. A station that played for a minute gets all the tries again.
- Directory requests and logo downloads go through `curl` (a package dependency) with `.curlrc` ignored, size and time limits, and HTTPS only for the directory. Logos are fetched when you add, save or update a station and kept in `~/.config/dev.lapinux.MediaPlayer/logos/`, so opening the player contacts nothing. Search results show no logos.
- Directory addresses that are not public http or https addresses are left out. Host names are not looked up, so a public name that points at a private address is not caught.

## Media keys, MPRIS and sleep

`mpris.rs` serves `org.mpris.MediaPlayer2` and `.Player` on the session bus as `org.mpris.MediaPlayer2.dev.lapinux.MediaPlayer`. Media keys, the desktop's media controls and `playerctl` can play, pause, skip, stop, seek and raise the window. App state is published through a `watch` channel and commands return as messages, so the window stays the only owner of playback. While something plays the player holds a logind `idle:sleep` inhibitor (dropped on pause or stop), so the screen does not lock or sleep mid-song. With no session bus the player works as before and only logs a warning.

## Favourites, output device, mini player

- Favourite Songs: a star on every song row and on the transport card. The list is kept in `~/.config/dev.lapinux.MediaPlayer/favourites.json`.
- Output device: the speaker button (or View, Output device) lists the outputs mpv finds (`audio-device-list`) and switches with `audio-device`. The choice is saved in `output-device` in the player's own folder and applied when mpv starts. It never touches the desktop's sound settings.
- Mini player: View, Mini player shrinks the window to the transport bar with a "Full player" button to come back. If a typed path is needed (a file dialog cannot open), the full player comes back to show the prompt.

## Default player

The package ships `/usr/share/applications/lapinux-mimeapps.list`, the desktop-specific defaults file for `XDG_CURRENT_DESKTOP=LapinUX`. Only a Lapin session reads it, other desktops never do, and `~/.config/mimeapps.list` still wins over it. Nothing is written into the user's own `mimeapps.list`, so no `items()` entry is needed, and it is removed with the package.

## Coexistence

The player writes only its own `dev.lapinux.MediaPlayer` folder, so nothing is added to `items()` in `tools/lapin-ux-uninstall`. It replaces no COSMIC package, so nothing goes in `LAPIN_PKGS` or `STOCK`. Uninstalling never deletes the library data folder.

## Dialogs, tags and covers

- Open, Open folder, playlists and station import or export use the system file dialogs through the portal (`pick.rs`).
- Titles, artists, albums and the other tags above are read from the files with `ffprobe` (time-limited, four at a time) and cached in `tags.json` by path, size and modified time. Album pictures come from `cover`, `folder` or `front` images in the album folder, or from a picture inside the file via `ffmpeg`, scaled to 256 px and cached in `covers/`. A scan that was replaced by a newer one is ignored.

## Settings

Settings is the last item in the sidebar, and Edit > Preferences opens it too. It has a row of pages. Everything is kept in `settings.json` in the player's own folder, and nothing is shared with another app. Changes reach both engines while they run, unless noted.

- **Playback.** "Continue long videos and recordings where you stopped" covers files on this computer of ten minutes or more, never web addresses or stations. Stopping in the first 30 s changes nothing, stopping in the last 30 s forgets the place. The places are kept in `positions.json`. Also the speed new files start at (50% to 200%), volume matching with ReplayGain (off, per song, per album) and "Clear what I have played", which forgets the places too.
- **Audio.** Sound output, speakers (Automatic, Stereo, Mono, 5.1, 7.1) and "Make quiet and loud parts more even" (the `dynaudnorm` filter).
- **Video.** The graphics card switch, "Smooth interlaced video", scaling, picture shape and the five colour values new files start from, and screenshots: the folder (Pictures/Screenshots unless you choose another) and PNG or JPEG.
- **Subtitles.** Use the system font, size, height on screen, text encoding, and adding subtitle files found next to a video.
- **Library.** The folders with your music and videos (add, remove, look again), reading titles from the files and showing album pictures.
- **Network.** Read-ahead memory (Normal 150 MiB, Large 512 MiB, Small 32 MiB) and the name sent to servers (user agent). A cleared name takes full effect at the next start.
- **Keyboard and mouse.** What a double click and the mouse wheel on the picture do, and a list of the keys that work while the picture is shown inside the window, each with Change and Reset. A key does one thing, so giving it to one action takes it from another. Escape always leaves full screen.
- **Advanced.** Extra engine options as `name=value` lines. "Copy my mpv settings" reads the options in your `mpv.conf` up to the first profile and copies those the player accepts. The file is only read. Options the player depends on, or that load other code or write files, are refused. A removed option takes effect at the next start.
- **Screenshots** are taken from the View menu, the video right-click menu or the screenshot key. The file is named after the title and the time in the video, and an existing file is never replaced.

## Video in the window

- Video in the window runs through libmpv (`libmpv2-sys`, raw bindings, linked at build time). The queue and MPRIS belong to the app and send their commands to whichever engine is playing. The separate mpv process is the engine for music, radio and the video fallback. The output device choice applies to both engines. `mpv` provides `libmpv.so` on Arch and is needed both to build the package and to run it.
- A thread named `lapin-video` owns the mpv handle and the render context. It reports through the same `engine::Event` type, so the rest of the player does not care which engine plays. In the usual (software) route, frames are drawn into an RGBA buffer at the size of the picture area (at most 1920x1080) and shown as an image. At most two frames wait for the window; a newer frame replaces an older one that was not shown. A second, optional route is described under "Drawing on the graphics card" below.
- `config=no` and an own config folder: the engine never reads or changes `~/.config/mpv`. The engine touches the network only to play a station or a web address.
- **Hardware decoding** is a Settings switch, on by default: "Use the graphics card to play video". On means `hwdec=auto-safe`. Because the software render path cannot take pictures that stay on the card, there the methods that only work zero-copy (vaapi, nvdec, cuda, drm and similar) are changed to their `-copy` form, and if nothing worked `auto-copy-safe` is tried once. When mpv draws on the graphics card (below) those methods are used as they are. Off means software decoding. Changing the switch restarts the video engine and stops a playing video.
- **Drawing on the graphics card** is an experimental second route (`direct.rs`) with its own Settings switch, "Send video straight to the screen (experimental)", off by default and used only while the graphics card switch is on too. mpv's OpenGL render API draws with OpenGL ES (3, otherwise 2) into XRGB8888 GBM buffers. In full screen those buffers are handed to the compositor as they are (`linux-dmabuf`) and shown on a subsurface under a window made transparent for it, so no picture is copied through system memory, and the control bar and menus stay on top. In a window the same renderer's picture is read back and shown by the image widget. libEGL, libgbm and libGLESv2 are loaded on first use. At start the player looks for a render node with the EGL extensions it needs and a buffer layout the compositor accepts; without both, or if mpv refuses the OpenGL renderer, the software route is used and the log says why. If a full-screen buffer cannot be made later, pictures are copied instead. Limits: pictures are drawn at the picture area's logical size up to 1920x1080 (display scaling is not applied), Scaling has no effect, and screenshots have not been checked against the turn and colours on screen. mpv loads its OpenGL renderer inside the player's process, so a driver fault there would close the player; turning the switch off avoids that route.
- The Video page has the picture, an auto-hiding control bar and the playlist beside it. The bar hides after about 3 s without mouse movement, shows on movement or any key, and never hides while paused. F or a double click enters full screen, Esc leaves it. In full screen the bar leaves out the Queue and Output device buttons. Stopping, or reaching the end of the queue, leaves the Video page and full screen. Icon-only buttons are named and surfaces are grouped for screen readers.
- **Control bar.** A Chapters button (more than one chapter), a Video tracks button (more than one real video track; cover art is not counted), an Audio tracks button (more than one audio track) and a Subtitles button (any subtitle track), then an A-B loop button, a speed button, Picture and Adjust. Each list opens above the bar with the current choice highlighted; Subtitles also has Off. Tracks are read from libmpv's `track-list` and chosen with `aid`, `sid` and `vid`; chapters come from `chapter-list` and a choice sets `chapter`. Speed offers 0.5x, 0.75x, 1x, 1.25x, 1.5x, 2x and 3x (`speed`). The A-B loop button cycles with mpv's `ab-loop` command: first press sets the start (A), second the end (B) and loops, third clears; its name tells which press is next.
- **Adjust panel.** Add subtitle file (the system file dialog, or a typed path if the dialog cannot open; sent to mpv as `sub-add` and selected at once), Subtitle delay and Sound delay (`sub-delay`, `audio-delay`, steps of 0.1 s up to 60 s either way), Subtitle size (`sub-scale`, steps of 10%, 30% to 300%), Subtitle position (`sub-pos`, steps of 5, top 0 to bottom 100), Subtitle colour (`sub-color`: white, yellow, green, cyan), Subtitle text encoding (`sub-codepage`: Auto, UTF-8 and common regional encodings; changing it runs `sub-reload` so the subtitle file is read again) and Frame by frame (`frame-step`, `frame-back-step`, which pauses).
- **Picture panel.** Picture shape (`video-aspect-override`: original, 16:9, 4:3, 21:9, 1:1), Rotate (90 degree turns), Brightness, Contrast, Saturation, Gamma and Hue (steps of 10, -100 to 100), Smooth interlaced video (mpv's `deinterlace`) and Scaling (Automatic, Fast, Smooth, Sharp: `sws-allow-zimg` and `sws-scaler`). The software renderer applies neither mpv's rotation nor its colour equaliser, so both are done with the player's own filter (`vf` set to a `lavfi` graph of `transpose` or `hflip,vflip`, `eq` and `hue`). mpv runs with `video-rotate=no`, and the turn a file asks for (`video-dec-params/rotate`, otherwise the track's `demux-rotation`) is added to the chosen one. If the filter is refused, the player shows a notice and sends it again with the next picture change. With the graphics card switch on, frames are already copied to system memory, so the same filter works. When mpv draws on the graphics card, its own `video-rotate` and colour settings are used instead and there is no `vf` filter.
- **What is kept.** Speed, loop, track choices, delays, subtitle look, encoding, picture shape, rotation and colours start from the values chosen in Settings (or the usual ones) for each new file; pressing a value goes back to that. Smooth interlaced video and Scaling are saved (`settings.json`) and are also on the Settings page. The cycling buttons show the current choice and move to the next on each press.
- Picture settings apply only to video inside the window, not to the fallback window.
- A video chosen while the engine is still starting waits for it, with a notice, and then plays.
- If libmpv cannot be initialised or its render context cannot be created, the video engine stops, or the picture keeps failing to draw (30 tries in a row), the player says so and plays video in mpv's own window instead. A video that was playing opens there again from the beginning, and is not counted as another play.

## Retest on hardware

Compiled and unit-tested only. The music pages need a look on a real display with a tagged library: each sidebar entry, shelves and "See all", opening albums, artists and the Browse lists, Back, making, renaming, reordering and deleting a playlist, adding songs to it, and both light and dark.

Video needs a real display with a video file: picture appears inside the window and resizes with it; audio and seek work; the bar hides after 3 s and returns on movement or a key, and stays while paused; F, double click and Esc; the playlist panel follows the playing file; switching the graphics card setting off and on; a file whose codec only decodes on the card; opening a file named on the command line; audio and subtitle menus on a file with two audio tracks and several subtitles (choose, Off, highlighted choice follows); Adjust panel: add an .srt next to a video, subtitle delay and sound delay change the timing as you press, subtitle size grows and shrinks the text, subtitle position moves the text up and down, the colour buttons recolour it, a subtitle file in a non-UTF-8 encoding reads correctly after choosing its encoding, frame by frame steps and pauses, speed menu changes speed and the label on the bar follows, A-B loop (press three times) repeats the part between and clears, chapter menu jumps and highlights the current chapter on a file with chapters, video track menu on a file with two video tracks, reset by pressing the value, values back to normal on the next file; Picture panel: picture shape; rotate turns the picture the right way; a phone video recorded sideways or upside down opens upright; a rotated file with non-square pixels keeps its shape; a mirrored file (it may lose the mirroring while a filter is on); each colour changes the picture and resets; colours and rotate with the graphics card on and off; the picture updates while paused; interlaced video looks smooth with the switch on; each scaling choice, and both saved choices still set after reopening; the fallback window and its notice when libmpv is installed but its initialisation or render context creation fails (without the library the player does not start at all); a video opened right as the player starts plays inside the window; in full screen the bar has no Queue or Output device button; Next from another page onto a video shows its picture; with the graphics card switch on and then off, play several videos one after another and each one decodes; in the mini player, a failed file dialog brings the full player back with the typed prompt.

The filter graphs were checked for syntax with `ffmpeg` only. The rotation direction, rotated files with non-square pixels, mirrored files and the refresh of a paused frame have not been seen on screen.

Menus and tags, not yet seen on a screen: each menu bar menu opens under its name and its second lists stay inside the window, also in a narrow window. A right click on the picture opens the video menu at the pointer, near each edge too, and Escape closes it. Show in Explorer selects the file. Statistics stays readable over bright and dark video. On a copy of a song, change a tag and the cover, save, and check that the library shows the change and the song still plays.

Settings, not yet seen on a screen: the tab row wraps in a narrow window. Each choice on each page works while something plays and is still set after reopening. A long video continues where it was stopped. Volume matching, speakers and the evening filter can be heard. A screenshot is saved from the menus and the key, for video in the window and in the fallback window, in both formats and in a chosen folder. Subtitle choices change the text. Changed keys, double click and wheel work. An advanced option takes effect, a refused one says why, and copying `mpv.conf` leaves the file unchanged.

Radio, not yet seen on a screen and no stream tried with a real mpv: search by name, genre and country, play a result, add it, and press Show more. The title in the transport card follows the stream. Add your own station with a logo, edit it, move it, make it a favourite, delete it, and export and import the list. Cut the network while a station plays and restore it. A wrong address gives a clear message. Update the directory stations. With the network off, search says the directory cannot be reached.

Video sent straight to the screen (experimental, off by default), not yet run with a real mpv or seen on a screen. Three tests that are skipped unless asked for (`--ignored`: drawing into a shared buffer, reading a picture back, and the running compositor accepting the card's buffers) passed on one machine in a Lapin session. Turn on "Use the graphics card to play video" and "Send video straight to the screen (experimental)", then play a 1080p and a 4K file. Full screen: the picture appears with the right way up and the right colours, nothing shows through around it, the control bar and menus are drawn over it, and it follows pause, seek, the next file and a resolution change. Enter and leave full screen several times, also while paused. In a window the picture looks the same as with the switch off. Rotate, mirrored files and the colour sliders work in both. Subtitles show. Take a screenshot and compare it with the screen. Compare processor use with the switch off. If the log says "video cannot be sent straight to the screen", note the reason; video must still play. Turning the switch off again goes back to the usual route.

## Not yet

- Always on top: no way for an app to ask for it was found, so the View menu doesn't offer it.
- Audio equaliser: left out for now.
- Gapless playback: the player loads each song itself, and the engine closes the sound output in between. It needs the queue handed to the engine ahead of time.
