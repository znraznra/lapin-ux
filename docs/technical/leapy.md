# Leapy (media player)

Leapy, formerly Lapin Media Player, lives in its own repository, [znraznra/leapy](https://github.com/znraznra/leapy), under the GPL-3.0 licence, with its own README and PKGBUILD.

`install.sh` installs it with Lapin UX: it clones the repository at the commit pinned in `install.sh` (`leapy_commit`), builds it and installs it in the same pacman step. The package is still called `lapin-media-player`. A copy you already have that is at least as new is left alone. `lapin-ux-uninstall` removes it along with Lapin UX's other packages. If your own copy came with a list of default apps that you changed, it is kept as `/usr/share/applications/mimeapps.list.pacsave`.

Leapy's own package ships `/usr/share/applications/mimeapps.list`, which makes it the default audio and video app on every desktop. Lapin UX never changes other desktops, so `install.sh` builds the package without that file. You can still pick defaults yourself in Leapy under Settings > File types.

Its earlier development history is in this repository's pull requests for #222.
