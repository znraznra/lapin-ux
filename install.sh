#!/usr/bin/env bash
# One-step install of Lapin UX on Arch Linux (and Arch-based systems).
#
#   ./install.sh
#
# Installs the build tools, then builds and installs Lapin UX together with
# its compositor build; pacman pulls in every other dependency
# automatically. The font and icon sets ship inside this repository.
#
#   ./install.sh               use Lapin UX's sign-in screen and boot animation
#                              (asks first; Enter means yes, and unattended runs
#                              do the same)
#   ./install.sh --keep-login  keep your own sign-in screen and boot animation;
#                              Lapin UX is then one more session in your list
set -euo pipefail
cd "$(dirname "$0")"

use_lapin_login=1
for arg in "$@"; do
    case "$arg" in
    --keep-login) use_lapin_login=0 ;;
    -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown option: $arg (see --help)" >&2; exit 2 ;;
    esac
done

if ! command -v pacman >/dev/null; then
    echo "Lapin UX's installer is for Arch Linux (pacman was not found)." >&2
    exit 1
fi
if [[ $EUID -eq 0 ]]; then
    echo "Run this as your normal user; it asks for your password when it needs it." >&2
    exit 1
fi

# Asked first, so the long build below can run without anyone watching.
if [[ $use_lapin_login -eq 1 && -t 0 ]]; then
    echo "Use Lapin UX's sign-in screen and boot animation? Your current ones are kept and come"
    echo "back if you uninstall Lapin UX."
    read -r -p "Use Lapin UX's? [Y/n] " answer
    [[ $answer == [nN]* ]] && use_lapin_login=0
fi

tools=(base-devel git)
# Rust: keep rustup if it's already there, otherwise use Arch's rust package.
if ! command -v cargo >/dev/null; then
    tools+=(rust)
fi
# Ask for the password once, now, and keep it fresh for the whole build, so
# the install at the end doesn't stop and time out waiting for it.
echo "Lapin UX needs your password to install packages (asked once)."
sudo -v
( while kill -0 $$ 2>/dev/null; do sudo -n -v 2>/dev/null; sleep 50; done ) &
keepalive=$!
trap 'kill $keepalive 2>/dev/null' EXIT

echo "Installing build tools: ${tools[*]}"
sudo pacman -S --needed --noconfirm "${tools[@]}"

echo "Building Lapin UX (the first build takes a while)…"
# Icon themes Lapin UX ships that may already be on the system from a manual
# install (no package owns them, so pacman would refuse to overwrite them).
# Move those aside; lapin-ux-uninstall puts them back.
backup=/var/lib/lapin-ux/backup/icons
for theme in Win11 Win11-dark; do
    dir=/usr/share/icons/$theme
    [[ -d $dir ]] || continue
    pacman -Qqo "$dir" >/dev/null 2>&1 && continue
    echo "$dir was installed by hand (no package owns it); Lapin UX ships the same theme."
    echo "Moving it to $backup (uninstalling Lapin UX puts it back)."
    sudo mkdir -p "$backup"
    sudo rm -rf "${backup:?}/$theme"
    sudo mv "$dir" "$backup/"
done

cd packaging/arch
# makepkg writes the version it computes (pkgver() from git) back into the
# PKGBUILD's pkgver= line, which would block the next `git pull`. Put that one
# line back afterwards (even if the build fails); any other edit is left alone.
restore_pkgver() {
    local orig
    orig=$(git show HEAD:packaging/arch/PKGBUILD 2>/dev/null | grep -m1 '^pkgver=') || return 0
    [ -n "$orig" ] && sed -i "s/^pkgver=.*/$orig/" PKGBUILD
}
restore_pkgver
trap restore_pkgver EXIT
# Explorer (lapin-explorer) is built from its own repository at the commit
# pinned in packaging/arch/PKGBUILD. It is built before Lapin UX so that a
# failure here stops the install before anything is changed.
explorer_repo=https://github.com/znraznra/lapin-explorer.git
explorer_dir="${XDG_CACHE_HOME:-$HOME/.cache}/lapin-ux/lapin-explorer"
explorer_commit=$(sed -n 's/^_explorer_commit=//p' packaging/arch/PKGBUILD | head -1)
if [ -z "$explorer_commit" ]; then
    echo "packaging/arch/PKGBUILD has no _explorer_commit pin." >&2
    exit 1
fi
mkdir -p "$(dirname "$explorer_dir")"
if [ ! -d "$explorer_dir/.git" ]; then
    git clone -q "$explorer_repo" "$explorer_dir" || {
        echo "Couldn't download Lapin Explorer from $explorer_repo." >&2
        exit 1
    }
fi
git -C "$explorer_dir" fetch -q origin || {
    echo "Couldn't update Lapin Explorer from $explorer_repo." >&2
    exit 1
}
# -f drops the pkgver line makepkg rewrote last time; build output stays.
git -C "$explorer_dir" checkout -q -f --detach "$explorer_commit" || {
    echo "Lapin Explorer has no commit $explorer_commit." >&2
    exit 1
}
# makepkg exits with 13 when this commit's package is already built.
rc=0
(cd "$explorer_dir" && makepkg -s --noconfirm --needed) || rc=$?
if [ "$rc" -ne 0 ] && [ "$rc" -ne 13 ]; then
    echo "Couldn't build Lapin Explorer. Nothing was installed." >&2
    exit 1
fi
mapfile -t explorer_pkgs < <(cd "$explorer_dir" && makepkg --packagelist)
explorer_built=()
for f in "${explorer_pkgs[@]}"; do
    [ -f "$f" ] && explorer_built+=("$f")
done
if [ ${#explorer_built[@]} -eq 0 ]; then
    echo "Lapin Explorer's build didn't produce a package." >&2
    exit 1
fi

# Leapy, the media player, comes from its own repository at the commit pinned
# here. Its package is still called lapin-media-player. A copy that is already
# installed and at least as new is left as it is.
leapy_repo=https://github.com/znraznra/leapy.git
leapy_commit=0a7586a1307b3af1505f1a0bd1bfcf45aa66428b
leapy_dir="${XDG_CACHE_HOME:-$HOME/.cache}/lapin-ux/leapy"
if [ ! -d "$leapy_dir/.git" ]; then
    git clone -q "$leapy_repo" "$leapy_dir" || {
        echo "Couldn't download Leapy from $leapy_repo." >&2
        exit 1
    }
fi
git -C "$leapy_dir" fetch -q origin || {
    echo "Couldn't update Leapy from $leapy_repo." >&2
    exit 1
}
git -C "$leapy_dir" checkout -q -f --detach "$leapy_commit" || {
    echo "Leapy has no commit $leapy_commit." >&2
    exit 1
}
leapy_ver="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$leapy_dir/Cargo.toml" | head -1)"
leapy_ver+=".r$(git -C "$leapy_dir" rev-list --count HEAD).g$(git -C "$leapy_dir" rev-parse --short=7 HEAD)"
leapy_have=$(pacman -Q lapin-media-player 2>/dev/null | cut -d' ' -f2) || leapy_have=
leapy_built=()
if [ -z "$leapy_have" ] || [ "$(vercmp "$leapy_have" "$leapy_ver")" -lt 0 ]; then
    # Leapy's package makes it the default audio and video app for every
    # desktop. Lapin UX never changes other desktops, so leave that file out.
    sed -i '/^backup=.*mimeapps\.list/d; /install .*data\/mimeapps\.list/d' "$leapy_dir/packaging/arch/PKGBUILD"
    if grep -qE '^[^#]*data/mimeapps\.list' "$leapy_dir/packaging/arch/PKGBUILD"; then
        echo "Couldn't leave Leapy's default-app list out of its package." >&2
        exit 1
    fi
    rc=0
    (cd "$leapy_dir/packaging/arch" && makepkg -s --noconfirm --needed --nocheck) || rc=$?
    if [ "$rc" -ne 0 ] && [ "$rc" -ne 13 ]; then
        echo "Couldn't build Leapy. Nothing was installed." >&2
        exit 1
    fi
    mapfile -t leapy_pkgs < <(cd "$leapy_dir/packaging/arch" && makepkg --packagelist)
    for f in "${leapy_pkgs[@]}"; do
        [ -f "$f" ] && leapy_built+=("$f")
    done
    if [ ${#leapy_built[@]} -eq 0 ]; then
        echo "Leapy's build didn't produce a package." >&2
        exit 1
    fi
fi

# Whisker, the text and code editor, comes from its own repository at the
# commit pinned here. Its package makes it the default editor nowhere; Lapin UX's
# own /etc/xdg/lapinux-mimeapps.list does that inside the Lapin session only.
# A copy that is already installed and at least as new is left as it is.
whisker_repo=https://github.com/znraznra/whisker.git
whisker_commit=a175607af156729b023c66361c5c8a78119cd874
whisker_dir="${XDG_CACHE_HOME:-$HOME/.cache}/lapin-ux/whisker"
if [ ! -d "$whisker_dir/.git" ]; then
    git clone -q "$whisker_repo" "$whisker_dir" || {
        echo "Couldn't download Whisker from $whisker_repo." >&2
        exit 1
    }
fi
git -C "$whisker_dir" fetch -q origin || {
    echo "Couldn't update Whisker from $whisker_repo." >&2
    exit 1
}
git -C "$whisker_dir" checkout -q -f --detach "$whisker_commit" || {
    echo "Whisker has no commit $whisker_commit." >&2
    exit 1
}
whisker_ver="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$whisker_dir/Cargo.toml" | head -1)"
whisker_ver+=".r$(git -C "$whisker_dir" rev-list --count HEAD).g$(git -C "$whisker_dir" rev-parse --short=7 HEAD)"
whisker_have=$(pacman -Q whisker 2>/dev/null | cut -d' ' -f2) || whisker_have=
whisker_built=()
if [ -z "$whisker_have" ] || [ "$(vercmp "$whisker_have" "$whisker_ver")" -lt 0 ]; then
    rc=0
    (cd "$whisker_dir/packaging/arch" && makepkg -s --noconfirm --needed --nocheck) || rc=$?
    if [ "$rc" -ne 0 ] && [ "$rc" -ne 13 ]; then
        echo "Couldn't build Whisker. Nothing was installed." >&2
        exit 1
    fi
    mapfile -t whisker_pkgs < <(cd "$whisker_dir/packaging/arch" && makepkg --packagelist)
    for f in "${whisker_pkgs[@]}"; do
        [ -f "$f" ] && whisker_built+=("$f")
    done
    if [ ${#whisker_built[@]} -eq 0 ]; then
        echo "Whisker's build didn't produce a package." >&2
        exit 1
    fi
fi

# Glance, the photo gallery and viewer (formerly Photos), comes from its own
# repository at the commit pinned here. It makes itself the default image
# viewer nowhere. A copy that is already installed and at least as new is left
# as it is.
glance_repo=https://github.com/znraznra/glance.git
glance_commit=277814cf05a04e401bf59d4650c46310185b2000
glance_dir="${XDG_CACHE_HOME:-$HOME/.cache}/lapin-ux/glance"
if [ ! -d "$glance_dir/.git" ]; then
    git clone -q "$glance_repo" "$glance_dir" || {
        echo "Couldn't download Glance from $glance_repo." >&2
        exit 1
    }
fi
git -C "$glance_dir" fetch -q origin || {
    echo "Couldn't update Glance from $glance_repo." >&2
    exit 1
}
git -C "$glance_dir" checkout -q -f --detach "$glance_commit" || {
    echo "Glance has no commit $glance_commit." >&2
    exit 1
}
glance_ver="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$glance_dir/Cargo.toml" | head -1)"
glance_ver+=".r$(git -C "$glance_dir" rev-list --count HEAD).g$(git -C "$glance_dir" rev-parse --short=7 HEAD)"
glance_have=$(pacman -Q glance 2>/dev/null | cut -d' ' -f2) || glance_have=
glance_built=()
if [ -z "$glance_have" ] || [ "$(vercmp "$glance_have" "$glance_ver")" -lt 0 ]; then
    rc=0
    (cd "$glance_dir/packaging/arch" && makepkg -s --noconfirm --needed --nocheck) || rc=$?
    if [ "$rc" -ne 0 ] && [ "$rc" -ne 13 ]; then
        echo "Couldn't build Glance. Nothing was installed." >&2
        exit 1
    fi
    mapfile -t glance_pkgs < <(cd "$glance_dir/packaging/arch" && makepkg --packagelist)
    for f in "${glance_pkgs[@]}"; do
        [ -f "$f" ] && glance_built+=("$f")
    done
    if [ ${#glance_built[@]} -eq 0 ]; then
        echo "Glance's build didn't produce a package." >&2
        exit 1
    fi
fi

# Build (pulling in build dependencies), then install in one pacman step.
# Some of Lapin UX's packages stand in for COSMIC's own parts (its portal,
# greeter, OSD, touch keyboard, Settings). When the stock one is installed,
# pacman asks whether to replace it, and --noconfirm would answer "no" and
# stop everything (#49). Answering yes to that one question (--ask 4) swaps
# them in the same transaction, so nothing is ever left missing.
# The version this checkout builds as (same formula as pkgver() in the PKGBUILD).
ver="0.1.0.r$(git rev-list --count HEAD).g$(git rev-parse --short=7 HEAD)"
base=$(grep -m1 '^pkgver=' PKGBUILD | cut -d= -f2)
# makepkg --packagelist names the files (honouring PKGDEST); swap in that version.
mapfile -t want < <(makepkg --packagelist | sed "s/-${base//./\\.}-/-${ver}-/")
have=0
for f in "${want[@]}"; do [ -f "$f" ] && have=$((have + 1)); done
if [ ${#want[@]} -gt 0 ] && [ "$have" -eq ${#want[@]} ]; then
    # Already built from this exact commit (e.g. the install step was
    # interrupted last time): just install it.
    echo "Lapin UX $ver is already built; installing it."
else
    makepkg -s --noconfirm --needed -f
fi
restore_pkgver
built=()
for f in "${want[@]}"; do [ -f "$f" ] && built+=("$f"); done
built+=("${explorer_built[@]}" "${leapy_built[@]}" "${whisker_built[@]}" "${glance_built[@]}")
if [ ${#built[@]} -eq 0 ]; then
    echo "The build didn't produce any packages." >&2
    exit 1
fi
replaced=()
for stock in cosmic-greeter cosmic-osk cosmic-osd cosmic-settings xdg-desktop-portal-cosmic; do
    # -Q matches installed package names only, not what Lapin's provide.
    pacman -Qq "$stock" >/dev/null 2>&1 && replaced+=("$stock")
done
if [ ${#replaced[@]} -gt 0 ]; then
    echo "Replacing COSMIC's own ${replaced[*]} with Lapin UX's versions (they come back if you uninstall Lapin UX)."
fi
sudo pacman -U --noconfirm --needed --ask 4 "${built[@]}"

if [[ $use_lapin_login -eq 1 ]]; then
    echo
    echo "Setting up Lapin UX's sign-in screen and boot animation (what you have now is saved first)."
    sudo lapin-ux-login use-lapin || echo "Couldn't set them up; your own are unchanged. Try again with: sudo lapin-ux-login use-lapin"
else
    echo
    echo "Keeping your own sign-in screen and boot animation. Lapin UX is in your session list."
    echo "To switch later: sudo lapin-ux-login use-lapin"
fi

# Optional extra mouse pointers. Their author (JepriCreations) doesn't
# allow the files to be redistributed, so they're downloaded and converted
# on this computer, for this user, only if you say yes.
echo
echo "Optional: \"Cursor Concept W11 Tail HDPi\" mouse pointers, designed by JepriCreations"
echo "(https://www.deviantart.com/jepricreations). They're downloaded and converted for your"
echo "own use; Lapin UX can't ship them. You can also do this later with: lapin-ux-cursors"
if [[ -t 0 ]]; then
    read -r -p "Install them now? [y/N] " answer
    if [[ $answer == [yY]* ]]; then
        lapin-ux-cursors || echo "Couldn't install the pointers; try again later with lapin-ux-cursors."
    fi
fi

echo
echo "Done. Log out, choose \"Lapin UX\" in the session list and log in."
echo "To remove it later and get your old settings back: lapin-ux-uninstall (or ./uninstall.sh)."
