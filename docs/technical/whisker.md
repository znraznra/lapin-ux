# Whisker (text and code editor)

Whisker, first built here as Notes (#224, PR #233), lives in its own repository, [znraznra/whisker](https://github.com/znraznra/whisker), under the GPL-3.0 licence, with its own README and PKGBUILD. It moved there with its history before it was ever merged here.

`install.sh` installs it with Lapin UX: it clones the repository at the commit pinned in `install.sh` (`whisker_commit`), builds it and installs it in the same pacman step. The package and program are called `whisker`, the app ID is `dev.lapinux.Whisker`. A copy you already have that is at least as new is left alone. `lapin-ux-uninstall` removes it along with Lapin UX's other packages. Its settings and saved session (`~/.config/dev.lapinux.Whisker`) hold your own text, so they are never deleted.

Whisker's own package makes it the default editor nowhere. Lapin UX ships `/etc/xdg/lapinux-mimeapps.list`, a desktop-specific list that is read only when `XDG_CURRENT_DESKTOP` contains `LapinUX` (the session sets `LapinUX:COSMIC`, so it is read before COSMIC's own list). It names Whisker for plain text, Markdown, logs, source code, JSON, TOML, YAML and CSV. `~/.config/mimeapps.list` always wins over it, other desktops never read it, and no setting is written, so nothing goes into `items()` in `tools/lapin-ux-uninstall`. The stock editor (`lapin-ux-cosmic-edit`) stays installed and usable.

Whisker builds against `lapin-ux-core` and `lapin-ux-ui` from this repository, pinned to one commit in its `Cargo.toml`, and its package applies this repository's library patches (screen readers, text contrast, drag and drop) from that same commit. The menu bar widget it uses lives in Whisker, not in `lapin-ux-ui`.
