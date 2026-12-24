# Roadmap

Status words: **Done** = built, sandbox-tested, approved in review. **Partial**. **Not started**. **Left out** = deliberately excluded (don't build or propose). **Parked** = optional, later. **Out of reach** = needs Microsoft services/files.

Last updated 2026-11-08, build `41a45cf`.

## Phase 1: Core desktop (12/12 done)
- Taskbar (centred/left, pinning, grouped buttons, jump lists, End task, badges, progress, attention flash, labels, small buttons, auto-hide, one per monitor with a main display you choose, show-desktop sliver, Start picture of your choice: the Lapin UX logo by default; opaque by default, see-through with Transparency effects)
- System tray with overflow and app menus, including older X11 and Wine tray icons (XEmbed)
- Clock and calendar
- Start: search, pinned grid with folders, All apps, Recommended, account/power menus, Uninstall
- Start search: apps, Settings pages, files, document contents (needs LocalSearch), web
- Start slide-up animation (opens 4 px above the taskbar, rests 12 px above)
- Notifications: server, toasts, centre, agenda, Focus, Do not disturb schedule, per-app settings
- Wallpaper (original light/dark artwork), theme (accent, corners, Selawik, Fluent Emoji, full-colour app icons + Fluent icons), sharper text with a Fonts page
- Session supervision and sign out
- Arch packaging and one-step installer (verified on real hardware)

## Phase 2: Settings and multitasking (9/9 done)
- Quick settings (all tiles, edit tiles, Night light, rotation lock)
- Notification centre with agenda
- Alt+Tab with thumbnails, taskbar hover previews, Task view, virtual desktops
- Super+arrow snapping, snap layouts, Snap assist, snap groups
- Drag to reorder pins
- **Settings app** (fork of COSMIC Settings, 5 stages, all approved 2026-10-21)
- Volume/brightness pop-ups (cosmic-osd fork)

## Phase 3: System apps (4 done, 1 partial, 1 not started)
- Done: "Open with" picker, Update (pacman + Flatpak + fwupd firmware), Control Panel
- Partial: Open/Save dialogs (tidy footer and title done; navigation pane is still COSMIC's)
- **Not started: File Explorer** (fork of COSMIC Files; command bar, Home, Gallery, details pane)

## Phase 4: Zero learning curve (16 done, 3 partial)
- Done: Night light and desktop peek, touchpad gestures, open/minimize/restore animations, Super+X/Run/Super+P/Ctrl+Alt+Del/Alt+F4, lock and sign-in screens, first-run setup, desktop icons/properties, Task Manager (incl. Users and Services), snipping tool and snip editor, input indicator, touch keyboard, Magnifier and colour filters, sounds and pointers, admin prompt, search preview pane
- Partial: title bars (GTK, Electron, Qt apps keep theirs by choice); accessibility (Narrator paused since 2 Nov and hidden everywhere, contrast themes off)
- In progress: **Store** (fork of COSMIC Store, first stage built)

## What's left (suggested order)
1. Hardware retest of every fixed issue (see [Real-Hardware Issues](Real-Hardware-Issues)); #32/#34 and #50 also need logs or details from testers
2. File Explorer (+ dialog navigation pane), gated on the Lapin session
3. Store, gated on the Lapin session; add to `LAPIN_PKGS`/`STOCK` in the uninstaller if it replaces cosmic-store
4. Edit entry in File Explorer's right-click menu for the snip editor (the editor itself is done)
5. Requests: taskbar position (#41), lock screen blur fade (#54), your own mouse pointers (#57), customisable system sounds (#58)
6. Snap-group shared-edge resize (new grab in COSMIC's compositor; changes often upstream)

## Left out (confirmed 2026-10-20, don't build or propose)
GTK 3 / GTK 4 / KDE (Qt) app theming, newer Start layout, search highlights, widgets and Copilot, window close animation, wallpaper slideshow/daily picture.

## Parked
Live captions, Super+H voice typing, Mica/acrylic on app windows.

## Out of reach
Microsoft account, OneDrive, Phone Link (use Nextcloud, KDE Connect); Segoe UI, Segoe Fluent Icons, Microsoft's sounds and pointers (replaced by Selawik, Fluent UI System Icons, Borealis, JepriCreations); Microsoft's face sign-in (Howdy is offered instead); running Windows apps natively (Wine/Proton is a separate project).

## Cross-cutting roadblocks
The sandbox only runs the nested compositor backend, so KMS-only paths, real locking and real keyboard modifier delivery can only be verified by Tako on hardware. Touch screens are untested (no device). Every COSMIC fork is a patch to rebase when COSMIC updates.
