# Terminal (`lapin-ux-terminal`)

Lapin Terminal is a fork of [Alacritty](https://github.com/alacritty/alacritty) (v0.17.0, pinned
commit `94e7c88`), shown to people as **Terminal**. It is the real application, not just its
engine crate, carried as a patch set in `packaging/lapin-ux-terminal/` and built by
`packaging/arch-terminal/PKGBUILD` (optional: `cd packaging/arch-terminal && makepkg -sfi`; the
`-f` matters after a `git pull`, because the version number stays the same and `makepkg` would
otherwise reinstall the old build).

## Names
Own names everywhere, so nothing collides with a user's own `alacritty` package:

| | Lapin Terminal | Alacritty |
|---|---|---|
| Binary | `lapin-ux-terminal` | `alacritty` |
| App ID / window class | `dev.lapinux.Terminal` | `Alacritty` |
| Window title | Terminal | Alacritty |
| Config | `~/.config/dev.lapinux.Terminal/terminal.toml` | `alacritty.toml` and its fallbacks |
| IPC socket, log file | `dev.lapinux.Terminal-*` | `Alacritty-*` |
| `TERM` | `xterm-256color` | `alacritty` when its terminfo exists |

Alacritty's config locations (`~/.config/alacritty`, `~/.alacritty.toml`, `/etc/alacritty`) are
not read, so a user's own Alacritty setup is never picked up or changed. `TERM` is always
`xterm-256color`, since the package does not ship Alacritty's terminfo.

## Session gating
`alacritty/src/lapin.rs` holds the gate: `lapin::enabled()` is true when `XDG_CURRENT_DESKTOP`
contains `LapinUX`, or `LAPIN_UX_TERMINAL=1` forces it. The first patch only renames, so
the app behaves like stock Alacritty under its own names; later Lapin looks go behind that gate.

## Default terminal
Installing Terminal changes no default app. To make it the default, pick it in Settings > Apps >
Default apps > Terminal, which lists it because its desktop entry is a `TerminalEmulator`. That
is an ordinary choice of yours, so other desktops that read the same default see it too.

- Explorer's "Open in Terminal" uses that choice. With none set, it opens COSMIC Terminal when
  that is installed.
- Lapin's own Terminal entries (the Super+X menu and the desktop's "Open in Terminal") do not
  read the default. They open COSMIC Terminal when that is installed.

## Coexistence
- `lapin-ux-cosmic-term` (COSMIC Terminal with familiar title bars) stays installable: Lapin
  Terminal does not replace a COSMIC package, so it is in `LAPIN_PKGS` (removed on uninstall)
  but not in `STOCK`.
- Uninstall: `sudo pacman -R lapin-ux-terminal` removes only Terminal. `./uninstall.sh`, run
  from the repository root, removes all of Lapin UX, Terminal included. Either way your Terminal
  settings in `~/.config/dev.lapinux.Terminal` are kept. If you had picked Terminal as your
  default, pick another one in Settings afterwards.

## Rebuilding and upstream
```sh
git -C ~/src/alacritty checkout -B lapin-ux 94e7c88
git -C ~/src/alacritty am ~/lapin-ux/packaging/lapin-ux-terminal/*.patch
```
`.github/workflows/terminal-upstream.yml` tries the patches weekly on Alacritty's latest release
and opens an issue when they no longer apply.
