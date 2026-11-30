// SPDX-License-Identifier: GPL-3.0-only
//! The keys that work while a video is shown, and changing them.

use std::collections::BTreeMap;

use cosmic::iced::keyboard::{Key, key::Named};

/// Something a key can do: its stored name, what the list calls it, and the usual key.
pub struct Shortcut {
    pub id: &'static str,
    pub label: &'static str,
    pub key: &'static str,
}

const fn shortcut(id: &'static str, label: &'static str, key: &'static str) -> Shortcut {
    Shortcut { id, label, key }
}

pub const SHORTCUTS: [Shortcut; 14] = [
    shortcut("play_pause", "Play or pause", "Space"),
    shortcut("back", "Back 10 seconds", "Left"),
    shortcut("forward", "Forward 10 seconds", "Right"),
    shortcut("volume_up", "Volume up", "Up"),
    shortcut("volume_down", "Volume down", "Down"),
    shortcut("mute", "Mute", "m"),
    shortcut("fullscreen", "Full screen", "f"),
    shortcut("next", "Next", "n"),
    shortcut("previous", "Previous", "p"),
    shortcut("screenshot", "Take a screenshot", "s"),
    shortcut("faster", "Faster", "]"),
    shortcut("slower", "Slower", "["),
    shortcut("normal_speed", "Normal speed", "Backspace"),
    shortcut("subtitles", "Next subtitle track", "v"),
];

const NAMED: [(Named, &str); 22] = [
    (Named::ArrowLeft, "Left"),
    (Named::ArrowRight, "Right"),
    (Named::ArrowUp, "Up"),
    (Named::ArrowDown, "Down"),
    (Named::Backspace, "Backspace"),
    (Named::Enter, "Enter"),
    (Named::PageUp, "Page up"),
    (Named::PageDown, "Page down"),
    (Named::Home, "Home"),
    (Named::End, "End"),
    (Named::F1, "F1"),
    (Named::F2, "F2"),
    (Named::F3, "F3"),
    (Named::F4, "F4"),
    (Named::F5, "F5"),
    (Named::F6, "F6"),
    (Named::F7, "F7"),
    (Named::F8, "F8"),
    (Named::F9, "F9"),
    (Named::F10, "F10"),
    (Named::F11, "F11"),
    (Named::F12, "F12"),
];

/// The stored name of a key, if it is one that can be used. Escape never is: it
/// always leaves full screen.
pub fn name(key: &Key) -> Option<String> {
    match key {
        Key::Named(n) => NAMED.iter().find(|(k, _)| k == n).map(|(_, name)| name.to_string()),
        Key::Character(c) if c.as_str() == " " => Some("Space".to_string()),
        Key::Character(c) if !c.is_empty() && !c.chars().any(char::is_control) => Some(c.to_lowercase()),
        _ => None,
    }
}

/// The key that does `id` now. Empty means none.
pub fn key_for<'a>(changed: &'a BTreeMap<String, String>, id: &str) -> &'a str {
    match changed.get(id) {
        Some(key) => key,
        None => SHORTCUTS.iter().find(|s| s.id == id).map_or("", |s| s.key),
    }
}

/// What the key called `name` does.
pub fn action_for(changed: &BTreeMap<String, String>, name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return None;
    }
    SHORTCUTS.iter().map(|s| s.id).find(|id| key_for(changed, id) == name)
}

/// Gives `id` the key called `name`, taking it from whatever had it.
pub fn assign(changed: &mut BTreeMap<String, String>, id: &str, name: &str) {
    for s in &SHORTCUTS {
        if s.id != id && key_for(changed, s.id) == name {
            changed.insert(s.id.to_string(), String::new());
        }
    }
    changed.insert(id.to_string(), name.to_string());
    // only differences from the usual keys are kept
    changed.retain(|id, key| SHORTCUTS.iter().any(|s| s.id == id && s.key != key));
}

/// Gives `id` its usual key back.
pub fn reset(changed: &mut BTreeMap<String, String>, id: &str) {
    if let Some(s) = SHORTCUTS.iter().find(|s| s.id == id) {
        assign(changed, s.id, s.key);
    }
}

/// How a key is written in the list.
pub fn show(name: &str) -> String {
    match name {
        "" => "None".to_string(),
        n if n.chars().count() == 1 => n.to_uppercase(),
        n => n.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_names() {
        assert_eq!(name(&Key::Character("F".into())).as_deref(), Some("f"));
        assert_eq!(name(&Key::Character(" ".into())).as_deref(), Some("Space"));
        assert_eq!(name(&Key::Named(Named::ArrowLeft)).as_deref(), Some("Left"));
        assert_eq!(name(&Key::Named(Named::Escape)), None);
        assert_eq!(name(&Key::Named(Named::Shift)), None);
    }

    #[test]
    fn the_usual_keys_are_all_different() {
        let none = BTreeMap::new();
        for s in &SHORTCUTS {
            assert_eq!(action_for(&none, s.key), Some(s.id));
        }
        assert_eq!(action_for(&none, ""), None);
    }

    #[test]
    fn a_key_does_one_thing() {
        let mut changed = BTreeMap::new();
        assign(&mut changed, "mute", "f");
        assert_eq!(action_for(&changed, "f"), Some("mute"));
        assert_eq!(key_for(&changed, "fullscreen"), "");
        assert_eq!(action_for(&changed, "m"), None);
        reset(&mut changed, "fullscreen");
        assert_eq!(action_for(&changed, "f"), Some("fullscreen"));
        assert_eq!(key_for(&changed, "mute"), "");
        reset(&mut changed, "mute");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(show("f"), "F");
        assert_eq!(show(""), "None");
    }
}
