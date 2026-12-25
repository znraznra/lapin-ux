# Glance (photos)

Glance, formerly Photos (`lapin-ux-photos`), lives in its own repository, [znraznra/glance](https://github.com/znraznra/glance), under the GPL-3.0 licence, with its own README, PKGBUILD and technical notes. The Photos issues (#74, #200 to #203, #248) and the open Photos pull requests moved there too. Their review threads stay on the pull requests here.

`install.sh` installs it with Lapin UX: it clones the repository at the commit pinned in `install.sh` (`glance_commit`), builds it and installs it in the same pacman step. A copy you already have that is at least as new is left alone. `lapin-ux-uninstall` removes the `glance` package along with Lapin UX's other packages, and never touches its folders: `~/.local/share/dev.lapinux.Glance` holds the Hidden vault, which is the person's own pictures.

Glance's app ID is `dev.lapinux.Glance`. The first time it starts it moves Photos' folders (`~/.config/dev.lapinux.Photos`, `~/.local/share/dev.lapinux.Photos`) to its own names, so favorites, albums, settings and hidden pictures carry over. It writes no shared COSMIC or GTK setting and no `mimeapps.list`, so nothing goes into `items()`.

Its earlier development history is in this repository's pull requests for #74 and #203.
