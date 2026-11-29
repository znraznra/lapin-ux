#!/usr/bin/env bash
# Tests lapin-ux-uninstall / lapin-ux-desktop-settings in throwaway homes.
# Needs dconf and dbus-run-session. Run as a normal user:
#   bash tools/test-uninstall/run.sh "$PWD/tools/lapin-ux-uninstall"
# Test lapin-ux-uninstall in fake homes. Usage: uninst-test.sh /path/to/lapin-ux-uninstall
set -u
U=$1
FAKEBIN=$(dirname "$0")/fakebin
fail=0
check() { if eval "$2"; then echo "  ok   $1"; else echo "  FAIL $1"; fail=1; fi; }
lapin_writes() {   # what Lapin UX's first sign-in does
  C=$HOME/.config/cosmic
  mkdir -p $C/com.system76.CosmicTk/v1 $C/com.system76.CosmicBackground/v1 $C/com.system76.CosmicSettings.Shortcuts/v1 \
           $C/com.system76.CosmicComp/v1 $C/com.system76.CosmicTheme.Dark.Builder/v1 $C/dev.lapinux.Shell/v1 $C/com.system76.CosmicTheme.Dark/v1
  echo '(family: "Selawik", weight: Normal)' > $C/com.system76.CosmicTk/v1/interface_font
  echo '"Lapin-UX-dark"' > $C/com.system76.CosmicTk/v1/icon_theme
  echo '(output: "all", source: Path("/usr/share/backgrounds/lapin-ux/lapin-ux-dark.jpg"))' > $C/com.system76.CosmicBackground/v1/all
  echo true > $C/com.system76.CosmicBackground/v1/same-on-all
  printf '%s\n{\n}\n' "// Managed by Lapin UX. Delete this line to keep your own edits from being replaced." > $C/com.system76.CosmicSettings.Shortcuts/v1/custom
  echo '{Launcher: "lapin-ux-shell start"}' > $C/com.system76.CosmicSettings.Shortcuts/v1/system_actions
  echo FocusIfActiveWorkspace > $C/com.system76.CosmicComp/v1/activation_policy
  echo 'Some(lapin)' > $C/com.system76.CosmicTheme.Dark.Builder/v1/accent
  echo '(0, 4)' > $C/com.system76.CosmicTheme.Dark.Builder/v1/gaps
  echo 0 > $C/com.system76.CosmicTheme.Dark.Builder/v1/active_hint
  echo 'lapin' > $C/com.system76.CosmicTheme.Dark/v1/accent
  echo 14 > $C/dev.lapinux.Shell/v1/defaults_version
  dconf write /org/gnome/desktop/interface/font-name "'Selawik 10'"
  dconf write /org/gnome/desktop/interface/icon-theme "'Lapin-UX-dark'"
  dconf write /org/gnome/desktop/interface/cursor-theme "'Cursor-Concept-W11-Tail-HDPi-by-JepriCreations'"
  mkdir -p $HOME/.local/share/icons/default $HOME/.local/share/icons/Cursor-Concept-W11-Tail-HDPi-by-JepriCreations $HOME/.cache/lapin-ux $HOME/.local/state/cosmic/dev.lapinux.Shell
  printf '[Icon Theme]\nName=Default\nInherits=Cursor-Concept-W11-Tail-HDPi-by-JepriCreations\n' > $HOME/.local/share/icons/default/index.theme
}
newhome() { :; }   # each scenario runs in its own home and D-Bus session (see the bottom)
rd() { dconf read /org/gnome/desktop/interface/$1; }

scenA() {
echo "A: restore point taken before Lapin UX (fresh tester with their own setup)"
newhome
C=$HOME/.config/cosmic
mkdir -p $C/com.system76.CosmicTk/v1 $C/com.system76.CosmicTheme.Dark.Builder/v1
echo '(family: "Inter", weight: Normal)' > $C/com.system76.CosmicTk/v1/interface_font
echo 'Some(mine)' > $C/com.system76.CosmicTheme.Dark.Builder/v1/accent
dconf write /org/gnome/desktop/interface/font-name "'Cantarell 11'"
dconf write /org/gnome/desktop/interface/icon-theme "'Papirus'"
bash $U --snapshot
lapin_writes
# the tester changes the GTK icon theme themselves later, in another desktop
dconf write /org/gnome/desktop/interface/icon-theme "'Breeze'"
bash $U --settings-only --yes >$HOME/out.txt 2>&1; rc=$?
check "exit 0" "[ $rc = 0 ]"
check "GTK font back to Cantarell" "[ \"\$(rd font-name)\" = \"'Cantarell 11'\" ]"
check "GTK icons: tester's later choice kept" "[ \"\$(rd icon-theme)\" = \"'Breeze'\" ]"
check "GTK cursor reset (was unset)" "[ -z \"\$(rd cursor-theme)\" ]"
check "COSMIC font back to Inter" "grep -q Inter $C/com.system76.CosmicTk/v1/interface_font"
check "COSMIC icon theme back to default" "[ ! -e $C/com.system76.CosmicTk/v1/icon_theme ]"
check "wallpaper settings removed" "[ ! -e $C/com.system76.CosmicBackground/v1/all ] && [ ! -e $C/com.system76.CosmicBackground/v1/same-on-all ]"
check "shortcuts removed" "[ ! -e $C/com.system76.CosmicSettings.Shortcuts/v1/custom ] && [ ! -e $C/com.system76.CosmicSettings.Shortcuts/v1/system_actions ]"
check "focus policy removed" "[ ! -e $C/com.system76.CosmicComp/v1/activation_policy ]"
check "theme builder back to tester's" "grep -q mine $C/com.system76.CosmicTheme.Dark.Builder/v1/accent"
check "theme folder Lapin created removed" "[ ! -e $C/com.system76.CosmicTheme.Dark ]"
check "Lapin config removed" "[ ! -e $C/dev.lapinux.Shell ] && [ ! -e $HOME/.local/state/cosmic/dev.lapinux.Shell ]"
check "pointer files removed" "[ ! -e $HOME/.local/share/icons/default/index.theme ] && [ ! -e $HOME/.local/share/icons/Cursor-Concept-W11-Tail-HDPi-by-JepriCreations ]"
check "state + cache removed" "[ ! -e $HOME/.local/state/lapin-ux ] && [ ! -e $HOME/.cache/lapin-ux ]"
[ $fail = 1 ] && cat $HOME/out.txt
}

scenB() {
echo "B: installed before restore points existed (no originals)"
newhome; C=$HOME/.config/cosmic
lapin_writes
bash $U --snapshot
check "snapshot marked late" "[ -f $HOME/.local/state/lapin-ux/restore/late ]"
mkdir -p $C/com.system76.CosmicFiles/v1; echo x > $C/com.system76.CosmicFiles/v1/pref   # not Lapin's
bash $U --settings-only --yes >$HOME/out.txt 2>&1
check "GTK font reset" "[ -z \"\$(rd font-name)\" ]"
check "GTK icons reset" "[ -z \"\$(rd icon-theme)\" ]"
check "COSMIC font reset" "[ ! -e $C/com.system76.CosmicTk/v1/interface_font ]"
check "other COSMIC app prefs kept" "[ -f $C/com.system76.CosmicFiles/v1/pref ] || ! command -v pacman >/dev/null"
cat $HOME/out.txt | sed 's/^/    | /'
}

scenC() {
echo "C: refuses to run inside Lapin UX"
XDG_CURRENT_DESKTOP=LapinUX:COSMIC bash $U --settings-only --yes >/dev/null 2>&1; rc=$?
check "refused" "[ $rc = 1 ]"

}
scenD() {
echo "D: second run finds nothing"
lapin_writes; bash $U --settings-only --yes >/dev/null 2>&1
mkdir -p $HOME/.config/cosmic
bash $U --settings-only --yes > $HOME/out2.txt 2>&1
check "idempotent" "grep -q 'Nothing of Lapin UX' $HOME/out2.txt"
}
scenE() {
echo "E: Lapin's look only while Lapin runs (sign in, sign out, back to GNOME)"
C=$HOME/.config/cosmic; DS=$(dirname $U)/lapin-ux-desktop-settings
mkdir -p $C/com.system76.CosmicTk/v1
echo '(family: "Inter", weight: Normal)' > $C/com.system76.CosmicTk/v1/interface_font
dconf write /org/gnome/desktop/interface/font-name "'Cantarell 11'"
dconf write /org/gnome/desktop/interface/icon-theme "'Papirus'"
bash $U --snapshot; bash $DS enter
lapin_writes
bash $DS leave
check "GTK font back to Cantarell" "[ \"\$(rd font-name)\" = \"'Cantarell 11'\" ]"
check "GTK icons back to Papirus" "[ \"\$(rd icon-theme)\" = \"'Papirus'\" ]"
check "GTK pointer back to default" "[ -z \"\$(rd cursor-theme)\" ]"
check "COSMIC font back to Inter" "grep -q Inter $C/com.system76.CosmicTk/v1/interface_font"
check "COSMIC icons back to default" "[ ! -e $C/com.system76.CosmicTk/v1/icon_theme ]"
check "default pointer file removed" "[ ! -e $HOME/.local/share/icons/default/index.theme ]"
check "Lapin's own config untouched" "[ -e $C/dev.lapinux.Shell ]"
echo "   later, in GNOME the tester picks Adwaita icons, then signs into Lapin again"
dconf write /org/gnome/desktop/interface/icon-theme "'Adwaita'"
bash $DS enter
check "Lapin's icons back on entering Lapin" "[ \"\$(rd icon-theme)\" = \"'Lapin-UX-dark'\" ] && grep -q Lapin-UX $C/com.system76.CosmicTk/v1/icon_theme"
check "Lapin's pointer back on entering Lapin" "grep -q Inherits=Cursor $HOME/.local/share/icons/default/index.theme"
lapin_writes
echo "   Lapin session crashes (no leave); GNOME autostart runs leave"
bash $DS leave
check "GTK icons: the newer GNOME choice comes back" "[ \"\$(rd icon-theme)\" = \"'Adwaita'\" ]"
check "GTK font back to Cantarell" "[ \"\$(rd font-name)\" = \"'Cantarell 11'\" ]"
echo "   leave is skipped while Lapin's shell runs"
bash $DS enter
# a script, not a copied sleep: its process name is the file's (what pgrep -x matches) and no multicall coreutils is involved
d=$(mktemp -d); printf '#!/bin/sh\nsleep 30 &\ntrap "kill \$!" TERM\nwait\n' > "$d/lapin-ux-shell"; chmod +x "$d/lapin-ux-shell"
"$d/lapin-ux-shell" & sp=$!
sleep 0.3; bash $DS leave
check "nothing changed under a running Lapin" "[ \"\$(rd font-name)\" = \"'Selawik 10'\" ]"
kill $sp 2>/dev/null; wait $sp 2>/dev/null; rm -rf "$d"
echo "   tester picks Papirus inside Lapin; GNOME keeps Adwaita"
dconf write /org/gnome/desktop/interface/icon-theme "'Papirus'"
bash $DS leave
check "GNOME: Adwaita" "[ \"\$(rd icon-theme)\" = \"'Adwaita'\" ]"
bash $DS enter
check "Lapin: Papirus" "[ \"\$(rd icon-theme)\" = \"'Papirus'\" ]"
}
scenG() {
echo "G: real COSMIC keeps its own colours, wallpaper, shortcuts and dark mode"
C=$HOME/.config/cosmic; DS=$(dirname $U)/lapin-ux-desktop-settings
B=$C/com.system76.CosmicTheme.Dark.Builder/v1
mkdir -p $B $C/com.system76.CosmicBackground/v1 $C/com.system76.CosmicSettings.Shortcuts/v1 $C/com.system76.CosmicTheme.Mode/v1
echo 'Some(cosmic-purple)' > $B/accent; echo '(0, 8)' > $B/gaps; echo 3 > $B/active_hint
echo '(output: "all", source: Path("/home/me/Pictures/mountains.jpg"))' > $C/com.system76.CosmicBackground/v1/all
echo '{ (modifiers: [Super], key: "t"): Spawn("cosmic-term") }' > $C/com.system76.CosmicSettings.Shortcuts/v1/custom
echo false > $C/com.system76.CosmicTheme.Mode/v1/is_dark
bash $U --snapshot; bash $DS enter
# Lapin's first run (keeps a styled theme; here we pretend COSMIC was default) + Lapin choices
echo 'Some(lapin-blue)' > $B/accent; echo '(0, 4)' > $B/gaps; echo 0 > $B/active_hint
echo '(output: "all", source: Path("/usr/share/backgrounds/lapin-ux/lapin-ux-dark.jpg"))' > $C/com.system76.CosmicBackground/v1/all
printf '%s\n{}\n' "// Managed by Lapin UX. Delete this line to keep your own edits from being replaced." > $C/com.system76.CosmicSettings.Shortcuts/v1/custom
echo true > $C/com.system76.CosmicTheme.Mode/v1/is_dark
bash $DS leave
check "COSMIC accent back" "grep -q cosmic-purple $B/accent && grep -q '(0, 8)' $B/gaps"
check "COSMIC wallpaper back" "grep -q mountains $C/com.system76.CosmicBackground/v1/all"
check "COSMIC shortcuts back" "grep -q cosmic-term $C/com.system76.CosmicSettings.Shortcuts/v1/custom"
check "COSMIC light mode back" "grep -q false $C/com.system76.CosmicTheme.Mode/v1/is_dark"
echo "   in COSMIC the tester changes the accent; Lapin keeps its own"
echo 'Some(cosmic-green)' > $B/accent
bash $DS enter
check "Lapin's accent in Lapin" "grep -q lapin-blue $B/accent"
check "Lapin's wallpaper in Lapin" "grep -q lapin-ux $C/com.system76.CosmicBackground/v1/all"
check "Lapin dark in Lapin" "grep -q true $C/com.system76.CosmicTheme.Mode/v1/is_dark"
bash $DS leave
check "COSMIC's new green accent kept" "grep -q cosmic-green $B/accent"
echo "   uninstall"
bash $U --settings-only --yes > $HOME/out.txt 2>&1
check "after uninstall: COSMIC's own look" "grep -q cosmic-green $B/accent && grep -q mountains $C/com.system76.CosmicBackground/v1/all && grep -q cosmic-term $C/com.system76.CosmicSettings.Shortcuts/v1/custom"
}
scenH() {
echo "H: already installed before all this (no restore point, no copies)"
C=$HOME/.config/cosmic; DS=$(dirname $U)/lapin-ux-desktop-settings
lapin_writes
bash $U --snapshot; bash $DS enter
check "Lapin keeps its look on first entry" "grep -q Selawik $C/com.system76.CosmicTk/v1/interface_font && [ \"\$(rd font-name)\" = \"'Selawik 10'\" ]"
bash $DS leave
check "COSMIC font back to default" "[ ! -e $C/com.system76.CosmicTk/v1/interface_font ]"
check "COSMIC shortcuts back to default" "[ ! -e $C/com.system76.CosmicSettings.Shortcuts/v1/custom ] && [ ! -e $C/com.system76.CosmicSettings.Shortcuts/v1/system_actions ]"
check "COSMIC theme back to default" "[ ! -e $C/com.system76.CosmicTheme.Dark.Builder ]"
check "GTK font back to default" "[ -z \"\$(rd font-name)\" ]"
bash $DS enter
check "Lapin's look back in Lapin" "grep -q Selawik $C/com.system76.CosmicTk/v1/interface_font && grep -q '(0, 4)' $C/com.system76.CosmicTheme.Dark.Builder/v1/gaps && [ \"\$(rd font-name)\" = \"'Selawik 10'\" ]"
}
scenF() {
echo "F: login service vs. a Lapin session that's starting"
DS=$(dirname $U)/lapin-ux-desktop-settings
export XDG_RUNTIME_DIR=$HOME/run; mkdir -p $XDG_RUNTIME_DIR
bash $U --snapshot; bash $DS enter; lapin_writes
sleep 30 & sp=$!; echo $sp > $XDG_RUNTIME_DIR/lapin-ux-session.pid
bash $DS leave
check "skipped while start-lapin-ux is alive" "[ \"\$(rd font-name)\" = \"'Selawik 10'\" ]"
kill $sp; wait $sp 2>/dev/null
bash $DS leave
check "runs once that session is gone (stale mark)" "[ -z \"\$(rd font-name)\" ]"
}
scenR() {
echo "R: login service while logind says the starting session is Lapin UX's (#115)"
DS=$(dirname "$U")/lapin-ux-desktop-settings
export XDG_RUNTIME_DIR=$HOME/run; mkdir -p $XDG_RUNTIME_DIR $HOME/bin
printf '#!/bin/sh\ncase "$*" in\n"show-user"*) echo c1 ;;\n"show-session"*) cat %s/desktop ;;\nesac\n' "$HOME" > $HOME/bin/loginctl; chmod +x $HOME/bin/loginctl
export PATH=$HOME/bin:$PATH
bash "$U" --snapshot; bash "$DS" enter; lapin_writes
echo "LapinUX;COSMIC" > $HOME/desktop
bash "$DS" leave
check "skipped: logind's session is Lapin UX (no pid file yet)" "[ \"\$(rd font-name)\" = \"'Selawik 10'\" ]"
echo "gnome" > $HOME/desktop
bash "$DS" leave
check "runs when the session is another desktop's" "[ -z \"\$(rd font-name)\" ]"
bash "$U" --snapshot; bash "$DS" enter; lapin_writes
echo "LapinUX" > $HOME/desktop
LAPIN_UX_SESSION_END=1 bash "$DS" leave
check "session end: handed back although logind still lists the Lapin session" "[ -z \"\$(rd font-name)\" ]"
}
scenI() {
echo "I: other desktops' startup parts a crashed Lapin session skipped come back"
DS=$(dirname $U)/lapin-ux-desktop-settings
export XDG_RUNTIME_DIR=$HOME/run; mkdir -p $XDG_RUNTIME_DIR
# Stand-in systemctl records what it's asked to do.
mkdir -p $HOME/bin
printf '#!/bin/sh\necho "$*" >> %s/systemctl.log\n' "$HOME" > $HOME/bin/systemctl; chmod +x $HOME/bin/systemctl
export PATH=$HOME/bin:$PATH
printf 'app-io.elementary.settings\\x2ddaemon@autostart.service\napp-xfsettingsd@autostart.service\n' > $XDG_RUNTIME_DIR/lapin-ux-autostart-masked
bash $DS leave
check "unmasked them (runtime)" "grep -q 'unmask --runtime app-io.elementary.settings.*app-xfsettingsd@autostart.service' $HOME/systemctl.log"
check "list removed" "[ ! -e $XDG_RUNTIME_DIR/lapin-ux-autostart-masked ]"
: > $HOME/systemctl.log
bash $DS leave
check "nothing to unmask the next time" "! grep -q unmask $HOME/systemctl.log"
}
scenJ() {
echo "J: Narrator turned on in Lapin UX stays in Lapin UX (#18)"
DS=$(dirname $U)/lapin-ux-desktop-settings
SR=/org/gnome/desktop/a11y/applications/screen-reader-enabled
TA=/org/gnome/desktop/interface/toolkit-accessibility
bash $U --snapshot; bash $DS enter
dconf write $SR true; dconf write $TA true
bash $DS leave
check "screen reader off again in the other desktop" "[ -z \"\$(dconf read $SR)\" ]"
check "app accessibility back to the other desktop's value" "[ -z \"\$(dconf read $TA)\" ]"
bash $DS enter
check "Narrator still on in Lapin UX" "[ \"\$(dconf read $SR)\" = true ] && [ \"\$(dconf read $TA)\" = true ]"
bash $DS leave
bash $U --settings-only --yes > $HOME/out.txt 2>&1
check "after uninstall: screen reader off" "[ -z \"\$(dconf read $SR)\" ]"
}
scenK() {
echo "K: a pointer size chosen in Lapin UX stays in Lapin UX (#24)"
DS=$(dirname $U)/lapin-ux-desktop-settings
CS=/org/gnome/desktop/interface/cursor-size
dconf write $CS 32
bash $U --snapshot; bash $DS enter
dconf write $CS 48
bash $DS leave
check "other desktop: its own size back" "[ \"\$(dconf read $CS)\" = 32 ]"
bash $DS enter
check "Lapin UX: the size chosen there" "[ \"\$(dconf read $CS)\" = 48 ]"
bash $DS leave
bash $U --settings-only --yes > $HOME/out.txt 2>&1
check "after uninstall: the other desktop's size" "[ \"\$(dconf read $CS)\" = 32 ]"
}
scenL() {
echo "L: your own icon pack, pointer and font survive install, Lapin UX, other desktops and uninstall (#23)"
DS=$(dirname $U)/lapin-ux-desktop-settings
C=$HOME/.config/cosmic
mkdir -p $C/com.system76.CosmicTk/v1
dconf write /org/gnome/desktop/interface/icon-theme "'Tela-circle'"
dconf write /org/gnome/desktop/interface/cursor-theme "'Bibata-Modern-Ice'"
dconf write /org/gnome/desktop/interface/font-name "'Inter 11'"
echo '"Tela-circle"' > $C/com.system76.CosmicTk/v1/icon_theme
bash $U --snapshot; bash $DS enter
lapin_writes
bash $DS leave
check "other desktop: icon pack kept" "[ \"\$(rd icon-theme)\" = \"'Tela-circle'\" ] && grep -q Tela-circle $C/com.system76.CosmicTk/v1/icon_theme"
check "other desktop: pointer and font kept" "[ \"\$(rd cursor-theme)\" = \"'Bibata-Modern-Ice'\" ] && [ \"\$(rd font-name)\" = \"'Inter 11'\" ]"
bash $DS enter
check "Lapin UX: its own icons" "[ \"\$(rd icon-theme)\" = \"'Lapin-UX-dark'\" ]"
bash $DS leave
bash $U --settings-only --yes > $HOME/out.txt 2>&1
check "after uninstall: icon pack, pointer, font still yours" "[ \"\$(rd icon-theme)\" = \"'Tela-circle'\" ] && [ \"\$(rd cursor-theme)\" = \"'Bibata-Modern-Ice'\" ] && [ \"\$(rd font-name)\" = \"'Inter 11'\" ]"
}
scenM() {
echo "M: no restore point (Lapin UX set up before they existed): your own values found elsewhere, not reset (#23)"
DS=$(dirname $U)/lapin-ux-desktop-settings
lapin_writes
mkdir -p $HOME/.config/gtk-3.0 $HOME/.icons/default
printf '[Settings]\ngtk-icon-theme-name=Papirus-Dark\ngtk-font-name=Noto Sans 10\n' > $HOME/.config/gtk-3.0/settings.ini
printf '[Icon Theme]\nInherits=Bibata-Modern-Classic\n' > $HOME/.icons/default/index.theme
bash $U --snapshot
check "restore point marked late" "[ -e $HOME/.local/state/lapin-ux/restore/late ]"
bash $DS enter; bash $DS leave
check "other desktop: GTK icons from settings.ini, not Adwaita" "[ \"\$(rd icon-theme)\" = \"'Papirus-Dark'\" ]"
check "other desktop: COSMIC icons the same pack" "grep -q Papirus-Dark $HOME/.config/cosmic/com.system76.CosmicTk/v1/icon_theme"
check "other desktop: pointer from ~/.icons/default, font from settings.ini" "[ \"\$(rd cursor-theme)\" = \"'Bibata-Modern-Classic'\" ] && [ \"\$(rd font-name)\" = \"'Noto Sans 10'\" ]"
bash $DS enter
check "Lapin UX: still Lapin's" "[ \"\$(rd icon-theme)\" = \"'Lapin-UX-dark'\" ]"
bash $DS leave
rm -rf $HOME/.local/state/lapin-ux; lapin_writes
bash $U --settings-only --yes > $HOME/out.txt 2>&1
check "uninstall with no copies: icons from settings.ini" "[ \"\$(rd icon-theme)\" = \"'Papirus-Dark'\" ]"
}
scenN() {
echo "N: the pointer installed from another desktop goes to Lapin UX only (#23)"
DS=$(dirname $U)/lapin-ux-desktop-settings
dconf write /org/gnome/desktop/interface/cursor-theme "'Bibata-Modern-Ice'"
bash $U --snapshot
# what lapin-ux-cursors does outside Lapin UX: Lapin's own copy only
I=$HOME/.local/state/lapin-ux/lapin-desktop; mkdir -p $I/dconf $I/pointer
echo "'Cursor-Concept-W11-Tail-HDPi-by-JepriCreations'" > $I/dconf/cursor-theme
printf '[Icon Theme]\nName=Default\nInherits=Cursor-Concept-W11-Tail-HDPi-by-JepriCreations\n' > $I/pointer/default
check "this desktop's pointer untouched" "[ \"\$(rd cursor-theme)\" = \"'Bibata-Modern-Ice'\" ]"
bash $DS enter
check "Lapin UX gets the new pointer" "[ \"\$(rd cursor-theme)\" = \"'Cursor-Concept-W11-Tail-HDPi-by-JepriCreations'\" ] && grep -q Cursor-Concept $HOME/.local/share/icons/default/index.theme"
bash $DS leave
check "other desktop: its pointer back" "[ \"\$(rd cursor-theme)\" = \"'Bibata-Modern-Ice'\" ] && [ ! -e $HOME/.local/share/icons/default/index.theme ]"
# an older install wrote Lapin's pointer live from another desktop
dconf write /org/gnome/desktop/interface/cursor-theme "'Cursor-Concept-W11-Tail-HDPi-by-JepriCreations'"
bash $DS enter; bash $DS leave
check "Lapin's value written outside isn't taken as the other desktop's" "[ \"\$(rd cursor-theme)\" = \"'Bibata-Modern-Ice'\" ]"
}
scenO() {
echo "O: text smoothing Lapin UX turns on stays in Lapin UX (#40)"
DS=$(dirname $U)/lapin-ux-desktop-settings
AA=/org/gnome/desktop/interface/font-antialiasing; RO=/org/gnome/desktop/interface/font-rgba-order
dconf write $AA "'grayscale'"
bash $U --snapshot; bash $DS enter
dconf write $AA "'rgba'"; dconf write $RO "'rgb'"
bash $DS leave
check "other desktop: its own smoothing (grayscale, no order set)" "[ \"\$(dconf read $AA)\" = \"'grayscale'\" ] && [ -z \"\$(dconf read $RO)\" ]"
bash $DS enter
check "Lapin UX: subpixel RGB" "[ \"\$(dconf read $AA)\" = \"'rgba'\" ] && [ \"\$(dconf read $RO)\" = \"'rgb'\" ]"
bash $DS leave
mkdir -p $HOME/.config/lapin-ux; echo '<fontconfig/>' > $HOME/.config/lapin-ux/fonts.conf
bash $U --settings-only --yes > $HOME/out.txt 2>&1
check "after uninstall: grayscale again" "[ \"\$(dconf read $AA)\" = \"'grayscale'\" ]"
check "Lapin's own font file removed" "[ ! -e $HOME/.config/lapin-ux ]"
}
scenP() {
echo "P: Lapin's own copy holds empty files (#46): Lapin gets its look back, other desktops keep theirs"
DS=$(dirname $U)/lapin-ux-desktop-settings
C=$HOME/.config/cosmic; I=$HOME/.local/state/lapin-ux/lapin-desktop/cosmic
mkdir -p $C/com.system76.CosmicTk/v1
echo '"Papirus"' > $C/com.system76.CosmicTk/v1/icon_theme
bash $U --snapshot; bash $DS enter
lapin_writes
bash $DS leave
check "other desktop: its own icons" "grep -q Papirus $C/com.system76.CosmicTk/v1/icon_theme"
# What Tako's laptop had: Lapin's copy of these settings empty since set-up.
for k in com.system76.CosmicTk__icon_theme com.system76.CosmicSettings.Shortcuts__system_actions com.system76.CosmicBackground__all; do : > $I/$k; done
bash $DS enter
check "empty copies aren't applied: icon theme, Super key, wallpaper unset (the shell puts Lapin's back)" "[ ! -e $C/com.system76.CosmicTk/v1/icon_theme ] && [ ! -e $C/com.system76.CosmicSettings.Shortcuts/v1/system_actions ] && [ ! -e $C/com.system76.CosmicBackground/v1/all ]"
check "the empty copies are gone from Lapin's copy" "[ ! -e $I/com.system76.CosmicTk__icon_theme ] && [ ! -e $I/com.system76.CosmicBackground__all ]"
check "the rest of Lapin's look still applied" "grep -q Selawik $C/com.system76.CosmicTk/v1/interface_font"
# The shell repairs them (stand-in), then a session ends with one of them
# half-written (empty): Lapin's good copy is kept.
echo '"Lapin-UX-dark"' > $C/com.system76.CosmicTk/v1/icon_theme
bash $DS leave; bash $DS enter
: > $C/com.system76.CosmicTk/v1/icon_theme
bash $DS leave
check "an empty live value isn't saved as Lapin's" "grep -q Lapin-UX-dark $I/com.system76.CosmicTk__icon_theme"
check "other desktop: still its own icons" "grep -q Papirus $C/com.system76.CosmicTk/v1/icon_theme"
bash $DS enter
check "next Lapin session: Lapin's icons" "grep -q Lapin-UX-dark $C/com.system76.CosmicTk/v1/icon_theme"
bash $DS leave
}
scenQ() {
echo "Q: fonts picked on Lapin's Fonts page stay in Lapin UX (#40)"
DS=$(dirname $U)/lapin-ux-desktop-settings
C=$HOME/.config/cosmic; M=$C/com.system76.CosmicTk/v1/monospace_font; GM=/org/gnome/desktop/interface/monospace-font-name
mkdir -p $C/com.system76.CosmicTk/v1
echo '(family: "Fira Mono", weight: Normal)' > $M
dconf write $GM "'Fira Mono 10'"
bash $U --snapshot; bash $DS enter
echo '(family: "Cascadia Mono", weight: Normal)' > $M
dconf write $GM "'Cascadia Mono 10'"
bash $DS leave
check "other desktop: its own monospace fonts (COSMIC and GTK)" "grep -q 'Fira Mono' $M && [ \"\$(dconf read $GM)\" = \"'Fira Mono 10'\" ]"
bash $DS enter
check "Lapin UX: the one picked there" "grep -q 'Cascadia Mono' $M && [ \"\$(dconf read $GM)\" = \"'Cascadia Mono 10'\" ]"
bash $DS leave
}
scenS() {
echo "S: a pointer you added, picked in Lapin UX, stays out of other desktops (#134)"
DS="$(dirname "$U")/lapin-ux-desktop-settings"
CUR="$(dirname "$U")/lapin-ux-cursors"
P="$HOME/.local/share/icons/default/index.theme"
L="$HOME/.local/state/lapin-ux/lapin-pointer"
dconf write /org/gnome/desktop/interface/cursor-theme "'Adwaita'"
bash "$U" --snapshot; bash "$DS" enter
# what lapin-ux-cursors --theme does inside Lapin UX
pick() { mkdir -p "$(dirname "$L")" "$(dirname "$P")"; echo "$1" > "$L"
  dconf write /org/gnome/desktop/interface/cursor-theme "'$1'"; printf '[Icon Theme]\nName=Default\nInherits=%s\n' "$1" > "$P"; }
pick Bibata-Modern-Amber
bash "$DS" leave
check "other desktop: its own pointer after a clean sign-out" "[ \"\$(rd cursor-theme)\" = \"'Adwaita'\" ] && [ ! -e \"$P\" ]"
bash "$DS" enter
check "Lapin UX: the added pointer" "[ \"\$(rd cursor-theme)\" = \"'Bibata-Modern-Amber'\" ] && grep -q Inherits=Bibata-Modern-Amber \"$P\""
# the copies were handed back too early (#115), then a pointer was picked
bash "$DS" leave
pick "My Cursor"
bash "$DS" leave
check "other desktop: a pointer left behind (name with a space) goes back to its own" "[ \"\$(rd cursor-theme)\" = \"'Adwaita'\" ] && [ ! -e \"$P\" ]"
bash "$DS" enter
check "Lapin UX keeps the one picked" "[ \"\$(rd cursor-theme)\" = \"'My Cursor'\" ] && grep -q 'Inherits=My Cursor' \"$P\""
bash "$DS" leave
dconf write /org/gnome/desktop/interface/cursor-theme "'Breeze_Snow'"
bash "$DS" leave
check "a different pointer picked in the other desktop is left alone" "[ \"\$(rd cursor-theme)\" = \"'Breeze_Snow'\" ]"
# another desktop's pointer whose name starts with Lapin's isn't taken for Lapin's
O="$HOME/.local/state/lapin-ux/other-desktops"
printf '[Icon Theme]\nName=Default\nInherits=Breeze_Snow\n' > "$P"; bash "$DS" enter; bash "$DS" leave
pick Breeze; bash "$DS" leave
check "a saved Breeze_Snow isn't mistaken for Lapin's Breeze" "grep -qx Inherits=Breeze_Snow \"$P\""
# an empty saved copy is never put in place
pick Breeze; : > "$O/pointer/default"; rm -f "$O/pointer/default.absent"; bash "$DS" leave
check "an empty saved pointer file isn't applied" "grep -qx Inherits=Breeze \"$P\""
# the same pointer in both desktops: the other desktop's saved copy stays its own
dconf write /org/gnome/desktop/interface/cursor-theme "'Breeze'"; rm -f "$P"
bash "$DS" enter; pick Breeze; bash "$DS" leave; bash "$DS" enter; bash "$DS" leave
check "both use Breeze: the other desktop keeps Breeze" "[ \"\$(rd cursor-theme)\" = \"'Breeze'\" ]"
# Lapin picks, after an early hand-back, the pointer the other desktop uses too:
# Lapin UX keeps it (its saved copy must not go back to the older pick)
bash "$DS" enter; pick "My Cursor"; bash "$DS" leave
pick Breeze; bash "$DS" leave
bash "$DS" enter
check "Lapin UX keeps a pick that matches the other desktop's pointer" "[ \"\$(rd cursor-theme)\" = \"'Breeze'\" ]"
bash "$DS" leave
check "the other desktop still has Breeze" "[ \"\$(rd cursor-theme)\" = \"'Breeze'\" ]"
# the other desktop had no pointer set: a left-behind one is cleared again
dconf reset /org/gnome/desktop/interface/cursor-theme; rm -f "$P"
bash "$DS" enter; bash "$DS" leave; pick "My Cursor"; bash "$DS" leave
check "other desktop with no pointer set: unset again" "[ -z \"\$(rd cursor-theme)\" ] && [ ! -e \"$P\" ]"
# an install from before the note: Lapin's bundled pointer left behind
dconf write /org/gnome/desktop/interface/cursor-theme "'Adwaita'"
bash "$DS" enter; bash "$DS" leave; pick Cursor-Concept-W11-Tail-HDPi-by-JepriCreations; rm -f "$L"; bash "$DS" leave
check "no note: Lapin's bundled pointer still goes back" "[ \"\$(rd cursor-theme)\" = \"'Adwaita'\" ] && [ ! -e \"$P\" ]"
# a pointer whose name only starts with Lapin's bundled one isn't Lapin's (dconf and file)
B=Cursor-Concept-W11-Tail-HDPi-by-JepriCreations
dconf write /org/gnome/desktop/interface/cursor-theme "'${B}-Alt'"; printf '[Icon Theme]\nName=Default\nInherits=%s-Alt\n' "$B" > "$P"
bash "$DS" enter; pick "$B"; rm -f "$L"; bash "$DS" leave
check "a pointer named like Lapin's bundled one plus a suffix goes back" "[ \"\$(rd cursor-theme)\" = \"'${B}-Alt'\" ] && grep -qx \"Inherits=${B}-Alt\" \"$P\""
# a failed dconf read saves no copy (an unset key still saves an empty one)
O="$HOME/.local/state/lapin-ux/other-desktops"
FD=$(mktemp -d); printf '#!/bin/sh\n[ "$1" = read ] && exit 1\nexec /usr/bin/dconf "$@"\n' > "$FD/dconf"; chmod +x "$FD/dconf"
dconf write /org/gnome/desktop/interface/cursor-theme "'Adwaita'"; rm -rf "$O"
SD="$HOME/.local/state/lapin-ux"
PATH="$FD:$PATH" bash "$DS" enter
check "a failed dconf read leaves no saved copy" "[ ! -e \"$O/dconf/cursor-theme\" ]"
check "a failed dconf read: the other desktop's value is kept" "[ \"\$(rd cursor-theme)\" = \"'Adwaita'\" ]"
bash "$DS" leave; rm -rf "$SD/lapin-skipped" "$SD/lapin-active"
# a stale copy that can't be removed and a skip record that can't be written:
# enter stops with no marker and the live value stays
SD="$HOME/.local/state/lapin-ux"
mkdir -p "$O/dconf"; echo "'Stale'" > "$O/dconf/cursor-theme"; chmod 500 "$O/dconf"; mkdir -p "$SD/lapin-skipped"
PATH="$FD:$PATH" bash "$DS" enter
check "a stale copy that can't go: the live value stays" "[ \"\$(rd cursor-theme)\" = \"'Adwaita'\" ]"
check "a stale copy that can't go: nothing is marked as swapped" "[ ! -f \"$SD/lapin-active\" ]"
chmod 700 "$O/dconf"; rm -rf "$SD/lapin-skipped" "$O/dconf"
# a copy missing (never saved) and no skip record: leave must not overwrite Lapin's own copy
I="$SD/lapin-desktop/dconf"; mkdir -p "$I" "$O/dconf"; echo "'LapinCursor'" > "$I/cursor-theme"; rm -f "$O/dconf/cursor-theme"
date -Iseconds > "$SD/lapin-active"
bash "$DS" leave
check "leave with no copy of the other desktop's value keeps Lapin's copy" "[ \"\$(cat \"$I/cursor-theme\")\" = \"'LapinCursor'\" ]"
rm -rf "$SD/lapin-skipped" "$SD/lapin-active"
# Back to the system's pointer inside Lapin UX resets the added one too
pick "My Cursor"
XDG_CURRENT_DESKTOP=LapinUX python3 "$CUR" --system > /dev/null 2>&1
check "--system resets an added pointer and forgets it" "[ \"\$(rd cursor-theme)\" != \"'My Cursor'\" ] && [ ! -e \"$P\" ] && [ ! -e \"$L\" ]"
}
scenT() {
echo "T: sound schemes added in Lapin UX's Settings stay yours after uninstall (#134)"
D="$HOME/.local/share"
mkdir -p "$D/lapin-ux/sounds/ocean/stereo" "$D/lapin-ux/sounds/lapin-ux-custom/stereo" "$HOME/.local/state/lapin-ux"
echo x > "$D/lapin-ux/sounds/ocean/stereo/bell.oga"
echo x > "$D/lapin-ux/sounds/lapin-ux-custom/stereo/bell.oga"
printf 'ocean\n' > "$HOME/.local/state/lapin-ux/sounds-added"
bash "$U" --snapshot
bash "$U" --settings-only --yes > "$HOME/out.txt" 2>&1
check "the added scheme moved to the usual place" "[ -f \"$D/sounds/ocean/stereo/bell.oga\" ]"
check "Lapin's own folder and per-event sounds removed" "[ ! -e \"$D/lapin-ux\" ] && [ ! -e \"$D/sounds/lapin-ux-custom\" ]"
# a scheme of the same name already in the usual place: both are kept
mkdir -p "$D/lapin-ux/sounds/ocean/stereo" "$D/sounds/ocean/stereo" "$HOME/.local/state/lapin-ux"
echo mine > "$D/lapin-ux/sounds/ocean/stereo/bell.oga"; echo theirs > "$D/sounds/ocean/stereo/bell.oga"
printf 'ocean\n' > "$HOME/.local/state/lapin-ux/sounds-added"
bash "$U" --settings-only --yes > "$HOME/out2.txt" 2>&1
check "name conflict: the existing scheme untouched, Lapin's kept beside it" "grep -q theirs \"$D/sounds/ocean/stereo/bell.oga\" && grep -q mine \"$D/sounds/ocean-2/stereo/bell.oga\""
# the usual place can't be written: the scheme stays in Lapin's folder
mkdir -p "$D/lapin-ux/sounds/reef/stereo" "$D/lapin-ux/sounds/lapin-ux-custom" "$D/lapin-ux/other" "$HOME/.local/state/lapin-ux"
echo x > "$D/lapin-ux/sounds/reef/stereo/bell.oga"
printf 'reef\n' > "$HOME/.local/state/lapin-ux/sounds-added"
chmod a-w "$D/sounds"
bash "$U" --settings-only --yes > "$HOME/out3.txt" 2>&1
chmod u+w "$D/sounds"
check "a scheme that can't move is kept, the rest of Lapin's folder goes" "[ -f \"$D/lapin-ux/sounds/reef/stereo/bell.oga\" ] && [ ! -e \"$D/lapin-ux/other\" ] && [ ! -e \"$D/lapin-ux/sounds/lapin-ux-custom\" ]"
# the same with a hidden scheme (.ocean): the keep check sees dot-folders too
rm -rf "$D/lapin-ux"
mkdir -p "$D/lapin-ux/sounds/.tide/stereo" "$D/lapin-ux/sounds/lapin-ux-custom" "$D/lapin-ux/other" "$HOME/.local/state/lapin-ux"
echo x > "$D/lapin-ux/sounds/.tide/stereo/bell.oga"
printf '.tide\n' > "$HOME/.local/state/lapin-ux/sounds-added"
chmod a-w "$D/sounds"
# record every mv the uninstaller runs, then do it for real
mkdir -p "$HOME/mvlog-bin"
printf '#!/bin/sh\nprintf "%%s\\n" "$*" >> "%s/mv.log"\nexec %s "$@"\n' "$HOME" "$(command -v mv)" > "$HOME/mvlog-bin/mv"
chmod +x "$HOME/mvlog-bin/mv"
PATH="$HOME/mvlog-bin:$PATH" bash "$U" --settings-only --yes > "$HOME/out4.txt" 2>&1
chmod u+w "$D/sounds"
check "the move of the hidden scheme was tried" "grep -q 'lapin-ux/sounds/.tide' \"$HOME/mv.log\""
check "a hidden scheme that can't move is kept too" "[ -f \"$D/lapin-ux/sounds/.tide/stereo/bell.oga\" ] && [ ! -e \"$D/lapin-ux/other\" ] && grep -q \"couldn't move the sound scheme .tide\" \"$HOME/out4.txt\""
# odd names that can't move: a "..x" folder and a link whose target is gone
rm -rf "$D/lapin-ux" "$D/sounds"; mkdir -p "$D/sounds" "$D/lapin-ux/sounds/..odd/stereo" "$D/lapin-ux/other" "$HOME/.local/state/lapin-ux"
echo x > "$D/lapin-ux/sounds/..odd/stereo/bell.oga"
printf '..odd\n' > "$HOME/.local/state/lapin-ux/sounds-added"
chmod a-w "$D/sounds"
bash "$U" --settings-only --yes > "$HOME/out4.txt" 2>&1
chmod u+w "$D/sounds"
check "a '..x' scheme that can't move is kept" "[ -f \"$D/lapin-ux/sounds/..odd/stereo/bell.oga\" ] && [ ! -e \"$D/lapin-ux/other\" ]"
rm -rf "$D/lapin-ux" "$D/sounds"; mkdir -p "$D/sounds" "$D/lapin-ux/sounds" "$D/lapin-ux/other" "$HOME/.local/state/lapin-ux"
ln -s "$HOME/gone-drive/lake" "$D/lapin-ux/sounds/lake"
printf 'lake\n' > "$HOME/.local/state/lapin-ux/sounds-added"
bash "$U" --settings-only --yes > "$HOME/out5.txt" 2>&1
check "a dangling scheme link is kept, not deleted" "[ -L \"$D/lapin-ux/sounds/lake\" ] && [ ! -e \"$D/lapin-ux/other\" ]"
# a '.x' scheme that can't move, and a dangling link outside sounds that goes
rm -rf "$D/lapin-ux" "$D/sounds"; mkdir -p "$D/sounds" "$D/lapin-ux/sounds/.ocean/stereo" "$HOME/.local/state/lapin-ux"
echo x > "$D/lapin-ux/sounds/.ocean/stereo/bell.oga"
ln -s "$HOME/gone-drive/x" "$D/lapin-ux/stale"
printf '.ocean\n' > "$HOME/.local/state/lapin-ux/sounds-added"
chmod a-w "$D/sounds"
bash "$U" --settings-only --yes > "$HOME/out6.txt" 2>&1
chmod u+w "$D/sounds"
check "a '.x' scheme that can't move is kept" "[ -f \"$D/lapin-ux/sounds/.ocean/stereo/bell.oga\" ]"
check "a dangling link outside sounds is removed" "[ ! -L \"$D/lapin-ux/stale\" ]"
}
scenV() {
echo "V: default apps chosen in Lapin UX stay in Lapin UX (#223)"
DS="$(dirname "$U")/lapin-ux-desktop-settings"
M="$HOME/.config/mimeapps.list"
mkdir -p "$HOME/.config"
printf '[Default Applications]\ninode/directory=nautilus.desktop\nx-scheme-handler/https=firefox.desktop\n' > "$M"
bash "$U" --snapshot; bash "$DS" enter
check "Lapin UX starts with the user's own defaults" "grep -q nautilus.desktop \"$M\""
printf '[Default Applications]\ninode/directory=cosmic-files.desktop\nx-scheme-handler/https=chromium.desktop\n' > "$M"
bash "$DS" leave
check "other desktop: its own defaults back" "grep -q nautilus.desktop \"$M\" && grep -q firefox.desktop \"$M\" && ! grep -q cosmic-files \"$M\""
bash "$DS" enter
check "Lapin UX: the defaults chosen there" "grep -q cosmic-files.desktop \"$M\" && grep -q chromium.desktop \"$M\""
bash "$DS" leave
rm -f "$M"; bash "$DS" enter
check "a user with no mimeapps.list: Lapin UX gets its own" "grep -q cosmic-files.desktop \"$M\""
bash "$DS" leave
check "other desktop: still no mimeapps.list" "[ ! -e \"$M\" ]"
# A mimeapps.list that is a relative symlink: the user's copy must survive.
mkdir -p "$HOME/.config/defaults"
printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$HOME/.config/defaults/mimeapps.list"
ln -s defaults/mimeapps.list "$M"
bash "$DS" enter
printf '[Default Applications]\ninode/directory=cosmic-files.desktop\n' > "$M"
bash "$DS" leave
check "a symlinked mimeapps.list: the user's defaults back" "grep -q nautilus.desktop \"$M\" && ! grep -q cosmic-files \"$M\""
# The symlink itself must survive the swap, and the edit land in its target.
bash "$DS" leave
check "the mimeapps.list symlink is kept" "[ -L \"$M\" ]"
# A save that fails: the live file is left alone and leave never restores a stale copy,
# even when the skip record can't be written either.
rm -f "$M"; printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$M"
bash "$DS" enter; bash "$DS" leave
STATEDIR="${XDG_STATE_HOME:-$HOME/.local/state}/lapin-ux"; OUT="$STATEDIR/other-desktops"
mkdir "$STATEDIR/lapin-skipped"      # a directory: appending to it fails
chmod 500 "$OUT/mimeapps"   # an old copy stays, and no new one can be written
bash "$DS" enter
check "a failed save: nothing is marked as swapped" "[ ! -f \"$STATEDIR/lapin-active\" ]"
printf '[Default Applications]\ninode/directory=changed-outside.desktop\n' > "$M"
bash "$DS" leave
chmod 700 "$OUT/mimeapps"; rmdir "$STATEDIR/lapin-skipped" 2>/dev/null
check "a failed save: the live defaults are kept as they were" "grep -q changed-outside.desktop \"$M\""
# Uninstall while the Lapin session is still active must leave the user's own file.
rm -rf "$OUT/mimeapps"; rm -f "$M"; printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$M"
bash "$DS" enter
bash "$U" --settings-only --yes > "$HOME/out.txt" 2>&1
check "uninstall from a Lapin session: the user's own defaults intact" "grep -q nautilus.desktop \"$M\" && ! grep -q cosmic-files \"$M\""
}
scenW() {
echo "W: a swap that fails or stops half way never loses a copy (#223)"
DS="$(dirname "$U")/lapin-ux-desktop-settings"
M="$HOME/.config/mimeapps.list"
STATEDIR="${XDG_STATE_HOME:-$HOME/.local/state}/lapin-ux"
OUT="$STATEDIR/other-desktops/mimeapps/default"; IN="$STATEDIR/lapin-desktop/mimeapps/default"
mkdir -p "$HOME/.config"
printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$M"
bash "$U" --snapshot; bash "$DS" enter
printf '[Default Applications]\ninode/directory=cosmic-files.desktop\n' > "$M"
bash "$DS" leave
# 1. The apply on enter fails (the config folder can't be written).
chmod 500 "$HOME/.config"
bash "$DS" enter > "$HOME/out1.txt" 2>&1
chmod 700 "$HOME/.config"
check "a failed apply: the live defaults are untouched" "grep -q nautilus.desktop \"$M\" && ! grep -q cosmic-files \"$M\""
printf '[Default Applications]\ninode/directory=changed-outside.desktop\n' > "$M"
bash "$DS" leave
check "a failed apply: Lapin UX's copy is kept, not overwritten" "grep -q cosmic-files.desktop \"$IN\" && ! grep -q changed-outside \"$IN\""
check "a failed apply: the other desktop's file is kept" "grep -q changed-outside.desktop \"$M\""
bash "$DS" enter
check "after a failed apply: the next enter gives Lapin UX its copy" "grep -q cosmic-files.desktop \"$M\""
bash "$DS" leave
# 2. An entry that stopped half way, after the swap (a crash before the marker).
printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$M"
bash "$DS" enter; bash "$DS" leave
cp "$IN" "$M"                                  # the swap happened...
rm -f "$STATEDIR/lapin-active"
echo "A mimeapps default" > "$STATEDIR/lapin-entering"   # ...but the entry never finished
bash "$DS" leave
check "a half-finished entry: the other desktop's own file is back" "grep -q nautilus.desktop \"$M\" && ! grep -q cosmic-files \"$M\""
check "a half-finished entry: nothing left marked" "[ ! -e \"$STATEDIR/lapin-entering\" ] && [ ! -e \"$STATEDIR/lapin-active\" ]"
# 3. An entry that stopped before the swap: Lapin UX's copy must stay.
echo "A mimeapps default" > "$STATEDIR/lapin-entering"
bash "$DS" leave
check "an entry that never swapped: Lapin UX's copy is kept" "grep -q cosmic-files.desktop \"$IN\""
check "an entry that never swapped: the live file is untouched" "grep -q nautilus.desktop \"$M\""
rm -f "$STATEDIR/lapin-entering"
# 3b. A journal for an item another desktop has changed since: left as it is,
# and the other desktop's saved copy is kept in a second place.
printf '[Default Applications]\ninode/directory=edited-later.desktop\n' > "$M"
echo "A mimeapps default" > "$STATEDIR/lapin-entering"
bash "$DS" leave > "$HOME/out3b.txt" 2>&1
check "a changed-since entry: the live file is untouched" "grep -q edited-later.desktop \"$M\""
check "a changed-since entry: the other desktop's copy is kept" "grep -rqs nautilus.desktop \"$STATEDIR/kept-copies\" && grep -q nautilus.desktop \"$OUT\""
printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$M"
# 3c. A hand-back that fails during recovery keeps the other desktop's copy,
# and the next enter doesn't overwrite it with the live Lapin value.
printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$M"
bash "$DS" enter; bash "$DS" leave
cp "$IN" "$M"; rm -f "$STATEDIR/lapin-active"
echo "A mimeapps default" > "$STATEDIR/lapin-entering"
chmod 500 "$HOME/.config"
bash "$DS" leave > "$HOME/out3c.txt" 2>&1
chmod 700 "$HOME/.config"
check "a failed recovery: the other desktop's copy is kept" "grep -q nautilus.desktop \"$OUT\""
check "a failed recovery: it is remembered for next time" "[ -f \"$STATEDIR/lapin-unresolved\" ]"
bash "$DS" enter > "$HOME/out3c2.txt" 2>&1
check "the next enter does not overwrite the unresolved copy" "grep -q nautilus.desktop \"$OUT\" && ! grep -q cosmic-files \"$OUT\""
bash "$DS" leave
check "a later leave hands it back and clears the note" "grep -q nautilus.desktop \"$M\" && [ ! -e \"$STATEDIR/lapin-unresolved\" ]"
# 3d. Kept copies sit in their own folder per item, so two never collide.
check "kept copies are filed per item" "ls -d \"$STATEDIR\"/kept-copies/*/mimeapps-default >/dev/null 2>&1"
if [ "$(id -u)" != 0 ]; then
# 3e. Lapin UX's choice can't be kept at leave: nothing is handed back, and
# the item is retried (not lost) next time.
printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$M"
bash "$DS" enter
printf '[Default Applications]\ninode/directory=lapin-pick.desktop\n' > "$M"
chmod 500 "$(dirname "$IN")"
bash "$DS" leave > "$HOME/out3e.txt" 2>&1
chmod 700 "$(dirname "$IN")"
check "a failed save at leave: the live file is untouched" "grep -q lapin-pick.desktop \"$M\""
check "a failed save at leave: the other desktop's copy is kept" "grep -q nautilus.desktop \"$OUT\""
check "a failed save at leave: it is remembered for next time" "[ -f \"$STATEDIR/lapin-unresolved\" ] || [ -f \"$STATEDIR/lapin-active\" ]"
bash "$DS" leave > "$HOME/out3e2.txt" 2>&1
check "a later leave hands it back" "grep -q nautilus.desktop \"$M\" && [ ! -e \"$STATEDIR/lapin-unresolved\" ] && [ ! -e \"$STATEDIR/lapin-active\" ]"
check "a later leave keeps Lapin UX's choice" "grep -q lapin-pick.desktop \"$IN\""
# 3f. A failed hand-back that can't be written down keeps the journal.
printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$M"
bash "$DS" enter; bash "$DS" leave
cp "$IN" "$M"; rm -f "$STATEDIR/lapin-active"
echo "A mimeapps default" > "$STATEDIR/lapin-entering"
mkdir "$STATEDIR/lapin-unresolved.new"
chmod 500 "$HOME/.config"
bash "$DS" leave > "$HOME/out3f.txt" 2>&1
chmod 700 "$HOME/.config"
rmdir "$STATEDIR/lapin-unresolved.new"
check "an unrecorded failure: the journal stays for the retry" "[ -f \"$STATEDIR/lapin-entering\" ]"
check "an unrecorded failure: the other desktop's copy is kept" "grep -q nautilus.desktop \"$OUT\""
bash "$DS" leave > /dev/null 2>&1
check "the retry hands it back and clears the markers" "grep -q nautilus.desktop \"$M\" && [ ! -e \"$STATEDIR/lapin-entering\" ] && [ ! -e \"$STATEDIR/lapin-unresolved\" ] && [ ! -e \"$STATEDIR/lapin-active\" ]"
printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$M"
rm -f "$STATEDIR/lapin-entering" "$STATEDIR/lapin-unresolved"
fi
# 4. The journal can't be written: nothing changes at all.
mkdir "$STATEDIR/lapin-entering"
bash "$DS" enter > "$HOME/out4.txt" 2>&1
rmdir "$STATEDIR/lapin-entering"
check "no journal: nothing is swapped, nothing marked" "grep -q nautilus.desktop \"$M\" && [ ! -e \"$STATEDIR/lapin-active\" ]"
# 5. A symlinked mimeapps.list with no copy of the other desktop's file.
rm -rf "$STATEDIR/other-desktops/mimeapps"
mkdir -p "$HOME/.config/defaults"
printf '[Default Applications]\ninode/directory=nautilus.desktop\n' > "$HOME/.config/defaults/mimeapps.list"
rm -f "$M"; ln -s defaults/mimeapps.list "$M"
bash "$DS" enter; bash "$DS" leave
check "a symlinked mimeapps.list: the link is kept through a round trip" "[ -L \"$M\" ] && grep -q nautilus.desktop \"$HOME/.config/defaults/mimeapps.list\""
}
scenX() {
echo "X: failures during a swap or a retry never cost either desktop its values (#223)"
DS="$(dirname "$U")/lapin-ux-desktop-settings"
M="$HOME/.config/mimeapps.list"
STATEDIR="${XDG_STATE_HOME:-$HOME/.local/state}/lapin-ux"
LEDGER="$STATEDIR/lapin-unresolved"
OUT="$STATEDIR/other-desktops/mimeapps/default"; IN="$STATEDIR/lapin-desktop/mimeapps/default"
TNAME=com.system76.CosmicTheme.Dark.Builder
THEME="$HOME/.config/cosmic/$TNAME"
TOUT="$STATEDIR/other-desktops/cosmicdir/$TNAME"; TIN="$STATEDIR/lapin-desktop/cosmicdir/$TNAME"
P="$HOME/.local/share/icons/default/index.theme"; POUT="$STATEDIR/other-desktops/pointer/default"
fresh() {   # no state and no settings from the case before
  rm -rf "$STATEDIR" "$STATEDIR"-kept-* "$HOME/.config/cosmic" "$HOME/.config/defaults" "$HOME/.local/share" "$M"
  mkdir -p "$HOME/.config"
}
defaults() { printf '[Default Applications]\ninode/directory=%s.desktop\n' "$1" > "${2:-$M}"; }
theme() { mkdir -p "$THEME/v1"; printf '%s' "$1" > "$THEME/v1/gaps"; printf '%s' "$2" > "$THEME/v1/active_hint"; }
entered() {   # a Lapin session with its own theme and defaults, over another desktop's
  fresh; theme '(0, 8)' 3; defaults nautilus
  bash "$U" --snapshot; bash "$DS" enter
  theme '(0, 4)' 0; defaults cosmic-files
  bash "$DS" leave; bash "$DS" enter
}
# Stand-ins that fail on one target only, as a full or failing disk would.
REALMV=$(command -v mv)
mkdir -p "$HOME/no-theme" "$HOME/no-both" "$HOME/no-record"
printf '#!/bin/sh\nfor a; do last=$a; done\n[ "$last" = "%s" ] && exit 1\nexec %s "$@"\n' \
  "$THEME" "$REALMV" > "$HOME/no-theme/mv"
printf '#!/bin/sh\nfor a; do last=$a; done\n[ "$last" = "%s" ] && exit 1\n[ "$last" = "%s" ] && exit 1\nexec %s "$@"\n' \
  "$THEME" "$M" "$REALMV" > "$HOME/no-both/mv"
# Puts the theme in place, then stops the hand-back list from being rewritten.
printf '#!/bin/sh\nfor a; do last=$a; done\n%s "$@" || exit 1\n[ "$last" != "%s" ] || mkdir -p "%s"\nexit 0\n' \
  "$REALMV" "$THEME" "$LEDGER.new" > "$HOME/no-record/mv"
chmod +x "$HOME/no-theme/mv" "$HOME/no-both/mv" "$HOME/no-record/mv"
REALRM=$(command -v rm)
mkdir -p "$HOME/no-defaults" "$HOME/no-unmark"
printf '#!/bin/sh\nfor a; do last=$a; done\n[ "$last" = "%s" ] && exit 1\nexec %s "$@"\n' \
  "$M" "$REALMV" > "$HOME/no-defaults/mv"
printf '#!/bin/sh\nfor a; do [ "$a" != "%s" ] || exit 1; done\nexec %s "$@"\n' \
  "$STATEDIR/lapin-active" "$REALRM" > "$HOME/no-unmark/rm"
chmod +x "$HOME/no-defaults/mv" "$HOME/no-unmark/rm"

# 1. mimeapps.list links into a folder that isn't there.
fresh
mkdir -p "$(dirname "$IN")"; defaults cosmic-files "$IN"   # a choice waiting to be put in place
ln -s defaults/mimeapps.list "$M"
bash "$U" --snapshot; bash "$DS" enter > "$HOME/x1.txt" 2>&1
check "a link into a missing folder: kept through enter" "[ -L \"$M\" ] && [ \"\$(readlink \"$M\")\" = defaults/mimeapps.list ]"
check "a link into a missing folder: skipped for the session" "grep -qx 'mimeapps default' \"$STATEDIR/lapin-skipped\""
bash "$DS" leave >> "$HOME/x1.txt" 2>&1
check "a link into a missing folder: kept through leave" "[ -L \"$M\" ] && [ \"\$(readlink \"$M\")\" = defaults/mimeapps.list ] && [ ! -e \"$HOME/.config/defaults\" ]"
check "a link into a missing folder: Lapin UX's choice stays stored" "grep -q cosmic-files \"$IN\""

# 2. A stopped entry, the live file matches neither copy, and no backup can be made.
fresh
mkdir -p "$(dirname "$OUT")" "$(dirname "$IN")"
defaults nautilus "$OUT"; defaults cosmic-files "$IN"; defaults changed
echo "A mimeapps default" > "$STATEDIR/lapin-entering"
: > "$STATEDIR/kept-copies"
bash "$DS" enter > "$HOME/x2.txt" 2>&1
check "no backup possible: both saved copies are kept" "grep -q nautilus \"$OUT\" && grep -q cosmic-files \"$IN\""
check "no backup possible: the live file is left, the item stays listed" "grep -q changed \"$M\" && grep -qx 'R mimeapps default' \"$LEDGER\""
rm -f "$STATEDIR/kept-copies"
bash "$DS" leave >> "$HOME/x2.txt" 2>&1
check "once a backup can be made: the previous value is kept in it" "grep -q nautilus \"$STATEDIR\"/kept-copies/*/mimeapps-default/default && [ ! -e \"$LEDGER\" ]"
check "once a backup can be made: the later change stays, Lapin UX's copy too" "grep -q changed \"$M\" && grep -q cosmic-files \"$IN\""

# 3. Two settings kept as backups in one run.
fresh
mkdir -p "$(dirname "$OUT")" "$(dirname "$POUT")" "$(dirname "$P")"
defaults nautilus "$OUT"; defaults changed
printf '[Icon Theme]\nInherits=Adwaita\n' > "$POUT"
printf '[Icon Theme]\nInherits=Breeze\n' > "$P"
printf 'A pointer default\nA mimeapps default\n' > "$STATEDIR/lapin-entering"
bash "$DS" leave > "$HOME/x3.txt" 2>&1
check "two backups at once: each holds its own copy" "grep -q Adwaita \"$STATEDIR\"/kept-copies/*/pointer-default/default && grep -q nautilus \"$STATEDIR\"/kept-copies/*/mimeapps-default/default"
check "two backups at once: neither holds the other's" "! grep -q nautilus \"$STATEDIR\"/kept-copies/*/pointer-default/default && ! grep -q Adwaita \"$STATEDIR\"/kept-copies/*/mimeapps-default/default"
check "two backups at once: the live files are left" "grep -q Breeze \"$P\" && grep -q changed \"$M\""

# 4. A theme folder can be neither switched nor put back on enter.
broken_enter() {
  entered; bash "$DS" leave
  PATH="$HOME/no-theme:$PATH" bash "$DS" enter > "$HOME/x4.txt" 2>&1
}
broken_enter
check "a theme folder stuck on enter: listed for hand-back" "[ ! -e \"$THEME\" ] && grep -qx 'C cosmicdir $TNAME' \"$LEDGER\""
check "a theme folder stuck on enter: both copies are whole" "grep -q '(0, 8)' \"$TOUT/v1/gaps\" && grep -qx 3 \"$TOUT/v1/active_hint\" && grep -q '(0, 4)' \"$TIN/v1/gaps\" && grep -qx 0 \"$TIN/v1/active_hint\""
bash "$DS" leave >> "$HOME/x4.txt" 2>&1
check "a theme folder stuck on enter: leave brings it back" "grep -q '(0, 8)' \"$THEME/v1/gaps\" && grep -q '(0, 4)' \"$TIN/v1/gaps\" && [ ! -e \"$LEDGER\" ]"
broken_enter
PATH="$HOME/no-theme:$PATH" bash "$U" --settings-only --yes > "$HOME/x4u.txt" 2>&1
check "uninstall that can't hand it back: the saved copies are kept" "grep -q '(0, 8)' \"$STATEDIR\"-kept-*/other-desktops/cosmicdir/$TNAME/v1/gaps && grep -qx 3 \"$STATEDIR\"-kept-*/other-desktops/cosmicdir/$TNAME/v1/active_hint && grep -q '(0, 4)' \"$STATEDIR\"-kept-*/lapin-desktop/cosmicdir/$TNAME/v1/gaps && grep -qx 0 \"$STATEDIR\"-kept-*/lapin-desktop/cosmicdir/$TNAME/v1/active_hint"

# 5. The hand-back fails at leave: the retry must not save the live folder again.
entered
theme '(0, 6)' 1   # changed during this session
PATH="$HOME/no-theme:$PATH" bash "$DS" leave > "$HOME/x5.txt" 2>&1
check "a failed hand-back: Lapin UX's theme is stored, the item listed" "grep -q '(0, 6)' \"$TIN/v1/gaps\" && grep -qx 'R cosmicdir $TNAME' \"$LEDGER\" && [ ! -e \"$THEME\" ]"
bash "$DS" leave >> "$HOME/x5.txt" 2>&1
check "the retry: hands the other desktop's theme back" "grep -q '(0, 8)' \"$THEME/v1/gaps\" && [ ! -e \"$LEDGER\" ]"
check "the retry: Lapin UX's theme is not saved over" "grep -q '(0, 6)' \"$TIN/v1/gaps\" && [ ! -e \"$TIN.absent\" ]"

# 6. Two settings fail to hand back, then the next enter can't finish them either.
entered
PATH="$HOME/no-both:$PATH" bash "$DS" leave > "$HOME/x6.txt" 2>&1
check "two failed hand-backs: both are listed" "grep -qx 'R cosmicdir $TNAME' \"$LEDGER\" && grep -qx 'R mimeapps default' \"$LEDGER\""
PATH="$HOME/no-both:$PATH" bash "$DS" enter >> "$HOME/x6.txt" 2>&1
check "an enter over them: neither saved copy is overwritten" "grep -q nautilus \"$OUT\" && grep -q '(0, 8)' \"$TOUT/v1/gaps\""
check "an enter over them: both stay listed" "grep -q ' cosmicdir $TNAME\$' \"$LEDGER\" && grep -q ' mimeapps default\$' \"$LEDGER\""
bash "$DS" leave >> "$HOME/x6.txt" 2>&1
check "the leave after: both are handed back" "grep -q nautilus \"$M\" && grep -q '(0, 8)' \"$THEME/v1/gaps\" && [ ! -e \"$LEDGER\" ]"
check "the leave after: Lapin UX's choices survive" "grep -q cosmic-files \"$IN\" && grep -q '(0, 4)' \"$TIN/v1/gaps\""

# 7. The hand-back list stops being writable part way through a leave.
entered
PATH="$HOME/no-record:$PATH" bash "$DS" leave > "$HOME/x7.txt" 2>&1
check "an unwritable list: the settings are still handed back" "grep -q '(0, 8)' \"$THEME/v1/gaps\" && grep -q nautilus \"$M\" && [ -d \"$LEDGER.new\" ]"
check "an unwritable list: still listed, Lapin UX's choice stored" "grep -q ' mimeapps default\$' \"$LEDGER\" && grep -q cosmic-files \"$IN\""
rmdir "$LEDGER.new"
bash "$DS" leave >> "$HOME/x7.txt" 2>&1
check "the next leave: finishes what was left" "grep -q nautilus \"$M\" && grep -q '(0, 8)' \"$THEME/v1/gaps\" && [ ! -e \"$LEDGER\" ]"
check "the next leave: done settings are not saved again" "grep -q '(0, 4)' \"$TIN/v1/gaps\" && grep -q cosmic-files \"$IN\""

# 8. A power cut in the middle of swapping a folder: nothing live, the old one aside.
fresh
mkdir -p "$TOUT/v1" "$TIN/v1" "$THEME.lapin-old.1.2"
printf '(0, 8)' > "$TOUT/v1/gaps"; printf '(0, 4)' > "$TIN/v1/gaps"
echo "A cosmicdir $TNAME" > "$STATEDIR/lapin-entering"
bash "$DS" leave > "$HOME/x8.txt" 2>&1
check "a half-swapped folder: handed back, not taken for a change" "grep -q '(0, 8)' \"$THEME/v1/gaps\" && [ ! -e \"$STATEDIR/kept-copies\" ] && [ ! -e \"$LEDGER\" ]"
# 9. A power cut while a saved copy was being replaced.
fresh
mkdir -p "$(dirname "$OUT")" "$(dirname "$IN")"
defaults nautilus "$OUT.lapin-old"; defaults cosmic-files "$IN"; defaults cosmic-files
echo "A mimeapps default" > "$STATEDIR/lapin-entering"
bash "$DS" leave > "$HOME/x9.txt" 2>&1
check "a copy left aside: it is used again" "grep -q nautilus \"$OUT\" && grep -q nautilus \"$M\""
# 10. A setting that is a relative link can't be copied as a link.
fresh
K="$HOME/.config/cosmic/com.system76.CosmicTk/v1"
mkdir -p "$K"; echo '"Adwaita"' > "$K/real_icons"; ln -s real_icons "$K/icon_theme"
bash "$DS" enter > "$HOME/x10.txt" 2>&1
check "a relative linked setting: skipped for the session" "grep -qx 'cosmic com.system76.CosmicTk/icon_theme' \"$STATEDIR/lapin-skipped\""
bash "$DS" leave >> "$HOME/x10.txt" 2>&1
check "a relative linked setting: left as it is" "[ -L \"$K/icon_theme\" ] && grep -q Adwaita \"$K/icon_theme\""

# 11. The session marker can't be removed at leave.
entered
PATH="$HOME/no-unmark:$PATH" bash "$DS" leave > "$HOME/x11.txt" 2>&1
check "a stuck session marker: nothing is handed back yet" "grep -q cosmic-files \"$M\" && grep -q '(0, 4)' \"$THEME/v1/gaps\" && [ -e \"$STATEDIR/lapin-active\" ]"
bash "$DS" leave >> "$HOME/x11.txt" 2>&1
check "the next leave: hands the other desktop's settings back" "grep -q nautilus \"$M\" && grep -q '(0, 8)' \"$THEME/v1/gaps\" && [ ! -e \"$LEDGER\" ] && [ ! -e \"$STATEDIR/lapin-active\" ]"
check "the next leave: Lapin UX's choices are not saved over" "grep -q cosmic-files \"$IN\" && grep -q '(0, 4)' \"$TIN/v1/gaps\""

# 12. One setting stays unfinished through an enter, then another fails at leave.
entered
PATH="$HOME/no-defaults:$PATH" bash "$DS" leave > "$HOME/x12.txt" 2>&1
PATH="$HOME/no-defaults:$PATH" bash "$DS" enter >> "$HOME/x12.txt" 2>&1
check "unfinished through an enter: only the default apps stay listed" "grep -q ' mimeapps default\$' \"$LEDGER\" && ! grep -q ' cosmicdir $TNAME\$' \"$LEDGER\" && grep -q '(0, 4)' \"$THEME/v1/gaps\""
defaults cosmic-files-edited   # changed while it was still listed
PATH="$HOME/no-both:$PATH" bash "$DS" leave >> "$HOME/x12.txt" 2>&1
check "unfinished through an enter: a new Lapin UX choice is saved at leave" "grep -q cosmic-files-edited \"$IN\" && grep -q ' mimeapps default\$' \"$LEDGER\""
check "then another failure: both are listed" "grep -q ' cosmicdir $TNAME\$' \"$LEDGER\" && grep -q ' mimeapps default\$' \"$LEDGER\""
bash "$DS" enter >> "$HOME/x12.txt" 2>&1
check "the next enter: the other desktop's copies are intact" "grep -q nautilus \"$OUT\" && grep -q '(0, 8)' \"$TOUT/v1/gaps\""
check "the next enter: Lapin UX's choices are in place" "grep -q cosmic-files-edited \"$M\" && grep -q cosmic-files-edited \"$IN\" && grep -q '(0, 4)' \"$THEME/v1/gaps\" && grep -q '(0, 4)' \"$TIN/v1/gaps\" && [ ! -e \"$LEDGER\" ]"
bash "$DS" leave >> "$HOME/x12.txt" 2>&1
check "the leave after that: the other desktop's settings are back" "grep -q nautilus \"$M\" && grep -q '(0, 8)' \"$THEME/v1/gaps\" && [ ! -e \"$LEDGER\" ]"

# 13. The default-apps link is pointed somewhere else, or replaced, during a session.
linked() {   # a session over a linked default-apps list, with Lapin UX's own choice stored
  fresh; rm -rf "$HOME/dots"; mkdir -p "$HOME/dots"
  defaults nautilus "$HOME/dots/a.list"; ln -s "$HOME/dots/a.list" "$M"
  bash "$U" --snapshot; bash "$DS" enter
  defaults cosmic-files   # written through the link
  bash "$DS" leave; bash "$DS" enter
}
linked > "$HOME/x13.txt" 2>&1
defaults chosen "$HOME/dots/b.list"; ln -sfn "$HOME/dots/b.list" "$M"
bash "$DS" leave >> "$HOME/x13.txt" 2>&1
check "a moved link: the file it led to is handed back" "grep -q nautilus \"$HOME/dots/a.list\" && grep -q cosmic-files \"$IN\" && [ ! -e \"$LEDGER\" ]"
check "a moved link: the new link and its file are left" "[ \"\$(readlink \"$M\")\" = \"$HOME/dots/b.list\" ] && grep -q chosen \"$HOME/dots/b.list\""
linked > "$HOME/x13.txt" 2>&1
rm "$M"; defaults chosen
bash "$DS" leave >> "$HOME/x13.txt" 2>&1
check "a replaced link: both places are handed back" "grep -q nautilus \"$HOME/dots/a.list\" && grep -q nautilus \"$M\" && [ ! -e \"$LEDGER\" ]"
check "a replaced link: the new choice is Lapin UX's" "grep -q chosen \"$IN\""

# 14. A theme folder that can't be read at leave.
entered
chmod 000 "$THEME"
bash "$DS" leave > "$HOME/x14.txt" 2>&1
chmod 700 "$THEME"
check "an unreadable folder: left live and listed" "grep -q '(0, 4)' \"$THEME/v1/gaps\" && grep -qx 'T cosmicdir $TNAME' \"$LEDGER\" && grep -q '(0, 4)' \"$TIN/v1/gaps\""
bash "$DS" leave >> "$HOME/x14.txt" 2>&1
check "an unreadable folder: handed back once it can be read" "grep -q '(0, 8)' \"$THEME/v1/gaps\" && grep -q '(0, 4)' \"$TIN/v1/gaps\" && [ ! -e \"$LEDGER\" ]"

# 15. What an earlier save left half written can't be cleared.
mkdir -p "$HOME/no-stale"
printf '#!/bin/sh\nfor a; do [ "$a" != "%s" ] || exit 1; done\nexec %s "$@"\n' \
  "$TIN.lapin-new" "$REALRM" > "$HOME/no-stale/rm"
chmod +x "$HOME/no-stale/rm"
entered
mkdir -p "$TIN.lapin-new"; theme '(0, 6)' 1
PATH="$HOME/no-stale:$PATH" bash "$DS" leave > "$HOME/x15.txt" 2>&1
check "a stuck half-written copy: nothing is replaced" "grep -q '(0, 4)' \"$TIN/v1/gaps\" && grep -q '(0, 6)' \"$THEME/v1/gaps\" && grep -qx 'T cosmicdir $TNAME' \"$LEDGER\""
bash "$DS" leave >> "$HOME/x15.txt" 2>&1
check "a stuck half-written copy: saved once it can be cleared" "grep -q '(0, 6)' \"$TIN/v1/gaps\" && grep -q '(0, 8)' \"$THEME/v1/gaps\" && [ ! -e \"$LEDGER\" ]"

# 16. A list removed after a failed hand-back stays removed.
entered
PATH="$HOME/no-defaults:$PATH" bash "$DS" leave > "$HOME/x16.txt" 2>&1
rm "$M"
bash "$DS" leave >> "$HOME/x16.txt" 2>&1
check "a removed list: not made again" "[ ! -e \"$M\" ] && [ ! -e \"$LEDGER\" ]"
check "a removed list: the previous one is kept as a backup" "grep -rq nautilus \"$STATEDIR/kept-copies\""

# 17. No dconf tool when a session starts.
mkdir -p "$HOME/nodconf"; cp -s /usr/bin/* "$HOME/nodconf/" 2>/dev/null; rm -f "$HOME/nodconf/dconf"
entered; bash "$DS" leave
dconf write /org/gnome/desktop/interface/cursor-theme "'Mine'"
PATH="$FAKEBIN:$HOME/nodconf" bash "$DS" enter > "$HOME/x17.txt" 2>&1
check "no dconf at the start: its settings are skipped" "grep -qx 'dconf cursor-theme' \"$STATEDIR/lapin-skipped\""
bash "$DS" leave >> "$HOME/x17.txt" 2>&1
check "no dconf at the start: nothing of the other desktop's is taken" "[ \"\$(rd cursor-theme)\" = \"'Mine'\" ] && ! grep -q Mine \"$STATEDIR/lapin-desktop/dconf/cursor-theme\""
dconf reset /org/gnome/desktop/interface/cursor-theme

# 18. A leave stopped right after the session marker is gone.
mkdir -p "$HOME/stop-unmark"
printf '#!/bin/sh\n%s "$@"\nfor a; do [ "$a" != "%s" ] || kill -9 $PPID; done\n' \
  "$REALRM" "$STATEDIR/lapin-active" > "$HOME/stop-unmark/rm"
chmod +x "$HOME/stop-unmark/rm"
entered
{ PATH="$HOME/stop-unmark:$PATH" bash "$DS" leave > "$HOME/x18.txt" 2>&1; } 2>/dev/null
check "a stop after the marker: every choice is already stored" "[ ! -e \"$STATEDIR/lapin-active\" ] && [ -e \"$LEDGER\" ] && ! grep -q '^T ' \"$LEDGER\""
defaults other-edit
bash "$DS" leave >> "$HOME/x18.txt" 2>&1
check "a stop after the marker: a later change is not taken for Lapin UX's" "grep -q cosmic-files \"$IN\" && grep -q other-edit \"$M\""

# 19. Uninstall while the pointer can't be handed back.
fresh
mkdir -p "$(dirname "$P")" "$(dirname "$POUT")" "$HOME/no-pointer"
printf '[Icon Theme]\nInherits=Cursor-Concept-W11-Tail-HDPi-by-JepriCreations\n' > "$P"
printf '[Icon Theme]\nInherits=Adwaita\n' > "$POUT"
printf '#!/bin/sh\nfor a; do last=$a; done\n[ "$last" = "%s" ] && exit 1\nexec %s "$@"\n' \
  "$P" "$REALMV" > "$HOME/no-pointer/mv"
chmod +x "$HOME/no-pointer/mv"
PATH="$HOME/no-pointer:$PATH" bash "$U" --settings-only --yes > "$HOME/x19.txt" 2>&1
check "a stuck pointer at uninstall: the saved copy is kept" "grep -q Adwaita \"$STATEDIR\"-kept-*/other-desktops/pointer/default"
}
# fakebin/pgrep only sees processes this run started, never the surrounding session
if [ -n "${SCEN:-}" ]; then export LAPIN_TEST_ROOT=$$; "scen$SCEN"; exit $fail; fi
for x in A B C D E F G H I J K L M N O P Q R S T V W X; do
  h=$(mktemp -d); mkdir -p "$h/run"
  # GIO_USE_VFS=local: otherwise dconf starts gvfs on the private bus, which
  # complains "A connection to the bus can't be made" when that bus closes.
  env -i HOME="$h" USER="$USER" XDG_RUNTIME_DIR="$h/run" PATH="$FAKEBIN:/usr/bin:/bin" XDG_DATA_DIRS=/usr/share GIO_USE_VFS=local SCEN="$x" dbus-run-session -- bash "$0" "$U" > "$h.log" 2>&1 || fail=1
  grep -v -e dbus-daemon -e '^$' "$h.log"
done
exit $fail
