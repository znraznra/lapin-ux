# Work log

[Back to the README](../README.md) · [Roadmap](ROADMAP.md)

The days Lapin UX was actually worked on, taken from the commit history of `main`. Eighteen working days between 15 October and 13 November 2026, about 166 commits. Days with no commits are left out.

| Day | What moved | Phase |
|---|---|---|
| Thu 15 Oct | First commit. Taskbar, Start menu, notifications and session. Project named Lapin UX. Ready for real machines. | 1 |
| Sun 18 Oct | Tray overflow, Run, notification centre, quick settings, Start search, desktop icons, clipboard history and emoji, Alt+Tab, auto-hide. | 1, 2 |
| Mon 19 Oct | The biggest day. Jump lists, Start folders, Recycle Bin, Task view, snapping, snap layouts and groups, night light, Task Manager, Control Panel, Update, lock and sign-in screens, first-run setup, snipping, touch keyboard, Open/Save dialogs, sounds. Selawik, Fluent icons and Fluent Emoji. | 1, 2, 3, 4 |
| Tue 20 Oct | Review fixes. Volume and brightness pop-ups, admin prompt, Task Manager Users and Services, search preview, firmware updates, COSMIC app title bars. Settings stages 0 to 2. README rewritten for everyone. | 2, 3, 4 |
| Wed 21 Oct | Settings stages 3 to 5: the Settings app is finished and Phase 2 closes. Moved to COSMIC 1.11. Clean uninstaller, and the rules that keep other desktops untouched. | 2 |
| Thu 22 Oct | Installer asks for the password once. First real-hardware test on CachyOS: issues #1 to #22 filed. | Retest |
| Mon 26 Oct | Fixes for all 22 hardware issues. Round 19 review. | Retest |
| Tue 27 Oct | Crash reports and the start-up crash fix (#29). Lock screen blur. Screen reader install prompt (#18). | Retest |
| Wed 28 Oct | Wiki and white paper written, with the sync to GitHub. | Docs |
| Sat 31 Oct | Closing a window from its preview no longer kills the shell (#45). Narrator ownership. | Retest |
| Sun 1 Nov | Fixes for issues #23 to #45: X11 and Wine tray icons, mouse pointer page, 2-line desktop icon names, Task Manager runs once, menus close on outside click, window work area. README repositioned. | Retest |
| Mon 2 Nov | Main display choice (#31), sharper text (#40). Code of Conduct. Narrator paused. | Retest, 4 |
| Sat 7 Nov | Fixes for the lost-look bug (#46), Fonts page, install over stock COSMIC parts, windows open at their own size. | Retest |
| Sun 8 Nov | Print Screen, a faster shell, tray icon tints, opaque taskbar, rabbit Start icon. Security Policy, contributing guide and templates. README restructured, logo added. Slogan changed. | Retest, Docs |
| Mon 9 Nov | The official logo is the one Lapin UX icon. Lock screen follows the chosen font and its blur fades. About Lapin UX card in Settings. | Retest |
| Tue 10 Nov | Milestones, tracking issues and sub-issues created on GitHub. | Docs |
| Thu 12 Nov | Work now goes through pull requests. CodeRabbit reviews them using `.coderabbit.yaml`, and `main` is protected against deletion, force pushes and direct pushes. | Docs |
| Fri 13 Nov | The taskbar dead zone (#34): a hover preview closed too early was left behind as an invisible pop-up that swallowed clicks. The shell now notices pop-ups it no longer owns and destroys them. | Retest |
| Sun 22 Nov | The sign-in screen says plainly when the disk is full (#174), so a failed sign-in is no longer a silent mystery. | Retest |
| Sun 22 Nov | Warning before the disk is full (#174): a notice when a drive is almost full, shown once and not repeated while it stays low, with a switch in the notification settings. | Retest |
| Sun 22 Nov | Explorer: Home and This PC are per tab, right-click menus on Home and This PC, a tidier Recent list, and a details pane that follows the page (#168, #169, #170, #175). | Retest |
| Mon 23 Nov | Explorer: Up and the address bar now work on network shares and mapped drives (#210, #211). | Retest |
| Sun 22 Nov | Safely Remove Hardware tray icon with eject and a busy-drive message (#102). | Retest |
| Sun 22 Nov | Signing in on a nearly full disk (#174): a log line that could not be written ended the session script, and the crash reporter aborted the program. The session log is now optional, and a full disk no longer stops the session, the shell or the other programs. | Retest |
| Mon 23 Nov | Choose a Start layout (#198): Current, Classic, Classic with two columns, or a Programs list, in Settings and in the welcome app. | Retest |
| Sun 22 Nov | The taskbar can sit on the left or right edge as well as the bottom and top (#41): a narrow icon-only bar, Start, panels, pop-ups, auto-hide and the work area all follow the edge. Chosen in Settings or from the taskbar menu. | Retest |
| Sun 22 Nov | Photos (#74), stage 1: an offline picture app with a dark gallery (by date, Favorites, your folders) and a light viewer with a filmstrip. | Retest |
| Mon 23 Nov | Snip editor (#78): a small app to mark up a snip with a pen and a highlighter, crop it, undo and redo, then copy or save. Opens from the snip notification's Edit button and from Photos. | Retest |
| Sun 22 Nov | Explorer in a narrow window (#151): the details pane gives way first, then the navigation pane, and both return when the window has room. | Retest |
| Sun 22 Nov | Explorer pop-ups (new item, rename, delete, replace, errors) in Lapin's design, stage 1 (#163). | Retest |
| Sun 22 Nov | Sign-in screen matches the lock screen (#120): the same clock-to-panel fade and corner spacing. | Retest |
| Sun 22 Nov | Explorer: moving a folder into one that already exists no longer acts like a copy or ends in a "Directory not empty" error, and move errors are in plain words (#172). The folder-level question is still to come. | Retest |
| Sun 22 Nov | Explorer Properties window (#171): one fixed size, a tab bar like Explorer's, and only the page scrolls while OK, Cancel and Apply stay put. | Retest |
| Sun 22 Nov | Light mode by default (#159): a new install, a first Lapin session and the welcome app start light instead of dark. A choice made in Settings is never overwritten. | Retest |
| Sun 22 Nov | The file explorer is called Explorer everywhere in the Lapin session, and its About page says Lapin Explorer with credit to COSMIC Files (#173). | Retest |
| Sun 22 Nov | Code scanning (#190, part 2): CodeQL and Semgrep results now show in the Security tab. | Docs |
| Sun 22 Nov | Automated checks on every pull request (#190): the uninstall tests, shellcheck and a dependency and secret scan run in GitHub Actions. | Docs |
| Mon 23 Nov | Explorer Home (#168): the Recent and Favorites lists are real columns you can drag to resize and click to sort, long text ends in "…" with the full path as a tooltip, and Quick access, Favorites and Recent fold and unfold from their chevron. | Retest |
| Mon 23 Nov | Explorer (#216): your own folder is named after your account (your full name, or your user name if none is set) in the sidebar, address bar, tab titles, Open and Save dialogs and This PC. "Home" always means the start page. | Retest |
| Mon 23 Nov | Desktop on every display (#165): right-click the empty desktop on any display opens the desktop menu there, and files can be dropped on it. Icons stay on the main display, and displays plugged in or out are picked up on the fly. | Retest |
| Mon 23 Nov | Explorer right-click (#169): the menu on Home now opens at the pointer, right-click on empty space works (Refresh, Map network drive), drives can be pinned to Home, and This PC's details pane shows a summary when nothing is picked. | Retest |
| Mon 23 Nov | Explorer Networks finds file servers and shows mapped and connected shares on its own, without mapping a drive first (#153). | Retest |
| Mon 23 Nov | Code scanning (#190): the first Semgrep findings are triaged. Every workflow action is pinned to a commit, and the cursor-pack download can only use https, is checked against a known hash and has size limits, so it can never read a local file or install a changed pack. The uninstall tests now give the same result when run from inside a Lapin session. | Docs |
| Mon 23 Nov | Explorer details view (#212): column headings and the Date modified, Type and Size cells stay on one line, end in "…" when the column is narrow, and never overlap the rows. | Retest |
| Mon 23 Nov | Lapin Media Player (#222), first stage: music library (Listen Now, Artists, Albums, Songs, Made for You), radio with your own stations, a video list, a transport bar and queue, on an mpv engine run as its own program. Follows the light or dark system theme. | Retest |
| Mon 23 Nov | Media Player (#222), second stage: media keys and the desktop's media controls (MPRIS), no sleep or lock while playing, favourite songs, a choice of sound output, a mini player, and Media Player as the default for music and video in a Lapin session only. | Retest |
| Mon 23 Nov | Media Player (#222), third stage: system file dialogs, titles and album pictures read from the files, a Settings page (library folders, tags, pictures, sound output, play history), and the video playlist beside the Videos list. The picture still plays in mpv's own window. | Retest |
| Mon 23 Nov | Media Player (#222), fourth stage: video plays inside the window through libmpv, with an auto-hiding control bar, full screen, a graphics card switch, audio, subtitle, chapter and video track menus, subtitle files, delays and look, playback speed, A-B repeat and frame by frame. | Retest |
| Mon 30 Nov | Media Player (#222): picture controls for video (shape, rotation including the turn a file asks for, brightness, contrast, saturation, gamma, hue, smooth interlaced video and scaling), and fixes from review. | Retest |
| Mon 30 Nov | Media Player (#222): music pages. Browse by genre, year, composer and folder, album and artist pages, Listen Now shelves with "See all", and your own playlists in the sidebar. | Retest |
| Mon 30 Nov | Media Player (#222): complete menus and a right-click menu on video, Show in Explorer, file properties, a statistics overlay, and tag and cover art editing that replaces a file only after the new copy has been checked. | Retest |
| Mon 30 Nov | Media Player (#222): settings pages for playback, sound, video, subtitles, library, network, keys and mouse, and advanced options, screenshots, long videos that continue where you stopped, and an opt-in copy of your own mpv settings. | Retest |
| Mon 30 Nov | Media Player (#222): internet radio. Find stations in the Radio Browser directory, add your own with a logo, edit, reorder and update them, and a station that drops is tried again. | Retest |
| Mon 30 Nov | Media Player (#222): an experimental switch, off by default, that draws video on the graphics card and sends it straight to the screen in full screen, with the usual route as fallback. The title bar now leaves the screen in full screen. | Retest |
| Tue 1 Dec | Installing from `main` works again. Two Explorer patches changed the same code and the second no longer applied, so the details pane patch (#170) is rebuilt on top of Networks discovery (#153) and moved to 0043. | Retest |
| Mon 7 Dec | Lapin Media Player (#222) moved out of this repository into its own, [znraznra/lapin-media-player](https://github.com/znraznra/lapin-media-player). Lapin UX only offers it as an optional download and no longer builds or installs it. | None |
| Mon 7 Dec | Lapin Terminal (#225) lives in its own repository, [znraznra/lapin-terminal](https://github.com/znraznra/lapin-terminal), and was never built into Lapin UX. Lapin UX only points to it as an optional download. | None |
| Mon 7 Dec | Lapin Task Manager (`lapin-ux-taskmgr`) moved out of this repository into its own, [znraznra/lapin-task-manager](https://github.com/znraznra/lapin-task-manager). `install.sh` clones it at a pinned commit, builds it and installs it as the `lapin-task-manager` package with Lapin UX, and the binary name stays `lapin-ux-taskmgr`, so Ctrl+Shift+Esc and Control Panel work unchanged. A plain `makepkg -si` in `packaging/arch` builds only the Lapin packages and leaves it out. | Retest |
| Tue 8 Dec | Lapin Explorer (#71) moved into its own repository, [znraznra/lapin-explorer](https://github.com/znraznra/lapin-explorer), with its patches. `install.sh` clones it at the pinned commit, builds it and installs it with Lapin UX in one step. The repository has to be public before this lands (Refs #71). | None |
| Fri 11 Dec | Lapin Media Player is now called [Leapy](https://github.com/znraznra/leapy). `install.sh` now installs it with Lapin UX, without its list of default apps, and the uninstaller removes it. Running `install.sh` again no longer stops on an already built Explorer. | Retest |
| Sun 13 Dec | Notes (#224), the text and code editor that was waiting in PR #233, moved into its own repository with its history and is now called [Whisker](https://github.com/znraznra/whisker). `install.sh` installs it with Lapin UX, the uninstaller removes it, and inside the Lapin session only it is the default editor for text files. | Retest |

## Phase dates

| Phase | Started | Finished |
|---|---|---|
| 1: Core desktop | 15 Oct | 20 Oct (reviewed) |
| 2: Settings and multitasking | 18 Oct | 21 Oct (Settings stage 5 approved) |
| 3: System apps | 19 Oct | In progress: File Explorer and the navigation pane remain |
| 4: Zero learning curve | 19 Oct | In progress: Store, snip markup editor and accessibility remain |
| Hardware retest | 22 Oct | In progress: 54 of 58 issues closed on 10 Nov |

Busiest stretch: 18 to 21 October, 92 commits in four days. After the first real-hardware test on 22 October, the work is mostly fixes and retests.
