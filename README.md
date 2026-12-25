<p align="center">
  <img src="docs/assets/lapin-ux-logo.svg" alt="Lapin UX logo: a pixel rabbit on a four-pane tile" width="140">
</p>

<h1 align="center">Lapin UX</h1>

<p align="center"><b>Making the Linux leap easier with a desktop you already know how to use.</b></p>

<p align="center">
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-blue"></a>
  <img alt="Status: preview" src="https://img.shields.io/badge/status-preview-orange">
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-b7410e">
  <img alt="Platform: Arch Linux" src="https://img.shields.io/badge/platform-Arch%20Linux-1793d1">
  <a href="https://raw.githubusercontent.com/znraznra/lapin-ux/badges/coderabbit.json"><img alt="Reviewed by CodeRabbit. The count is in the linked coderabbit.json file" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fznraznra%2Flapin-ux%2Fbadges%2Fcoderabbit.json"></a>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="docs/SCREENSHOTS.md">Screenshots</a> ·
  <a href="docs/ROADMAP.md">Roadmap</a> ·
  <a href="https://github.com/znraznra/lapin-ux/wiki">Wiki</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

Lapin UX is built so there is nothing to learn: the taskbar, Start menu with search, quick settings, notifications, snap layouts, Task Manager, Control Panel and the keyboard shortcuts are where your hands and eyes expect them. No plugins to hunt down, no terminal needed for everyday tasks. Written in Rust on top of [COSMIC](https://github.com/pop-os/cosmic-epoch). Arch Linux first.

![The Start menu open on the Lapin UX desktop](docs/tour/start-menu.webp)

> **Preview, updated 8 November 2026.** The everyday desktop and the Settings app are built, and it installs and runs on a real Arch-based PC (CachyOS). Every bug reported so far has a fix waiting for a retest, apart from a few that need more details from testers (see the [open issues](https://github.com/znraznra/lapin-ux/issues)). Still to come: File Explorer, a Store and a snip markup editor. Paused for now: the screen reader (Narrator).

## Features

- **Where things are.** Taskbar along the bottom (or the top, left or right edge if you prefer), Start in the centre, quick settings and the clock at the right.
- **How things behave.** Click to open or minimise, right-click for recent files, drag to snap, Alt+Tab with live thumbnails.
- **Keys you already know.** Alt+Tab, Alt+F4, Ctrl+Shift+Esc, Ctrl+Alt+Del and the Super key shortcuts.
- **No setup chores.** One installer, everyday tasks in Settings instead of config files.
- **Files.** [Forage](https://github.com/znraznra/forage), the file explorer, is installed with Lapin UX in place of COSMIC Files. In COSMIC's own session it stays plain COSMIC Files.
- **Music and video.** [Leapy](https://github.com/znraznra/leapy), the media player, is installed with Lapin UX. Your default apps stay as they are.
- **Text and code.** [Whisker](https://github.com/znraznra/whisker), the text editor, is installed with Lapin UX and opens text files inside the Lapin session. Other desktops keep their own editor.
- **Terminal.** An optional Terminal is available at https://github.com/znraznra/lapin-terminal. Lapin UX does not install it.
- **Safe to try.** It lives next to your other desktops and puts everything back when you remove it.

[See it in screenshots →](docs/SCREENSHOTS.md)

## Quick start

You need Arch Linux or an Arch-based distribution (CachyOS is the first one tested) and a Wayland-capable graphics setup. `sh tools/preflight.sh` checks your machine and changes nothing.

```sh
git clone https://github.com/znraznra/lapin-ux.git
cd lapin-ux
./install.sh
```

Log out, pick **Lapin UX** on the sign-in screen, and sign in. The first build takes 10 to 20 minutes.

- **Just looking?** [Run it in a window](docs/TECHNICAL.md#try-it-without-installing), nothing installed.
- **Want it gone?** Run `lapin-ux-uninstall`. It puts everything back. [Details](docs/UNINSTALL.md).
- **Something broke?** The [test checklist](TESTING.md) says what to check, then [open an issue](https://github.com/znraznra/lapin-ux/issues).

## Keyboard shortcuts

| Keys | What happens |
|---|---|
| Super | Start |
| Super + E / D / L | Files / show the desktop / lock |
| Super + A / N | Quick settings / notifications |
| Super + R | Run: type a program, a folder, a web address or an app's name. If it can't be found, it says so and keeps what you typed |
| Super + Z | Snap layouts |
| Alt + Tab | Switch windows |
| Ctrl + Shift + Esc | Task Manager |

Full list in the [technical reference](docs/TECHNICAL.md).

## Progress

| Phase | What it covers | Progress |
|---|---|---|
| 1. Core desktop | Taskbar, Start, notifications, tray, wallpaper and theme | `██████████` 12 of 12 |
| 2. Settings and multitasking | Settings, quick settings, notification centre, Alt+Tab, Task view, snapping | `██████████` 9 of 9 |
| 3. System apps | File Explorer, Update, Control Panel | `███████░░░` 4 of 6, 1 partly |
| 4. Zero learning curve | Lock and sign-in, Task Manager, snipping, touch keyboard, accessibility, sounds… | `████████░░` 16 of 19, 2 partly |

*Last updated: 9 November 2026 (progress figures as of build `879469e`).*

[Full roadmap, phase by phase →](docs/ROADMAP.md) · [Milestones on GitHub](https://github.com/znraznra/lapin-ux/milestones)

## Documentation

| | |
|---|---|
| [Screenshots](docs/SCREENSHOTS.md) | The desktop and the Settings app |
| [Roadmap](docs/ROADMAP.md) | What's done, what's next, what's not planned |
| [How it fits together](docs/ARCHITECTURE.md) | The parts and how they connect |
| [Technical reference](docs/TECHNICAL.md) | Building, testing, settings, every part in detail |
| [Test checklist](TESTING.md) | How to try it and what to check |
| [Uninstall](docs/UNINSTALL.md) | What it removes and puts back |
| [Wiki](https://github.com/znraznra/lapin-ux/wiki) | Feature set, challenges, design decisions, white paper |

## Get involved

- **Help:** testing on your own hardware is as valuable as code. See [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md).
- **Ask:** [Discussions](https://github.com/znraznra/lapin-ux/discussions) for questions and ideas, [Issues](https://github.com/znraznra/lapin-ux/issues) for bugs and requests.
- **Security:** please don't post problems publicly. Follow the [Security Policy](SECURITY.md).

## License

Lapin UX's own code and original artwork (logo, wallpapers) are GPL-3.0-only. Window tracking, the tray watcher and menus, and the session start script are adapted from System76's GPL-3.0 COSMIC projects; see file headers.

Third-party fonts, icons, emoji and sounds, the optional mouse pointers and all trademark notices are in [CREDITS.md](CREDITS.md). Lapin UX ships no Microsoft logos, artwork or proprietary fonts, and is an independent project, not affiliated with or endorsed by Microsoft, Canonical or System76.
