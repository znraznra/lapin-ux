// SPDX-License-Identifier: GPL-3.0-only
//! Extra engine options typed on the Advanced page, and the opt-in copy of the
//! person's own mpv settings. That file is only ever read, never written.

use std::path::PathBuf;

/// Options the player depends on, or that load other code or write files.
const BLOCKED: [&str; 29] = [
    "audio-client-name", "config", "config-dir", "dump-stats", "force-window", "gpu-context", "idle", "include",
    "input-commands", "input-conf", "input-ipc-client", "input-ipc-server", "input-vo-keyboard", "keep-open",
    "load-scripts", "log-file", "o", "osc", "profile", "script", "script-opts", "scripts", "stream-dump",
    "stream-record", "terminal", "title", "vo", "wayland-app-id", "wid",
];
/// mpv's endings for changing one entry of a list option.
const LIST_ENDINGS: [&str; 7] = ["-add", "-append", "-clr", "-pre", "-remove", "-set", "-toggle"];

fn blocked(name: &str) -> bool {
    let base = LIST_ENDINGS.iter().find_map(|e| name.strip_suffix(e)).unwrap_or(name);
    [name, base].iter().any(|n| BLOCKED.contains(&n.strip_prefix("no-").unwrap_or(n)))
}

/// Takes one `name=value` line apart, or says why it cannot be used.
pub fn parse(line: &str) -> Result<(String, String), String> {
    let line = line.trim();
    let line = line.strip_prefix("--").unwrap_or(line);
    let Some((name, value)) = line.split_once('=') else {
        return Err("Write an option as name=value.".into());
    };
    let (name, value) = (name.trim(), unquote(value.trim()));
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err("An option name has small letters, digits and dashes.".into());
    }
    if value.chars().any(char::is_control) {
        return Err("An option value is a single line of text.".into());
    }
    if blocked(name) {
        return Err(format!("The player sets \"{name}\" itself, so it cannot be changed here."));
    }
    Ok((name.to_string(), value.to_string()))
}

fn unquote(v: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = v.strip_prefix(q).and_then(|v| v.strip_suffix(q)) {
            return inner;
        }
    }
    v
}

/// Adds a line, replacing an earlier one for the same option.
pub fn add(list: &mut Vec<String>, line: &str) -> Result<(), String> {
    let (name, value) = parse(line)?;
    list.retain(|l| parse(l).map_or(true, |(n, _)| n != name));
    list.push(format!("{name}={value}"));
    Ok(())
}

/// The usable options. A line edited by hand into something unusable is skipped.
pub fn options(list: &[String]) -> Vec<(String, String)> {
    list.iter().filter_map(|l| parse(l).ok()).collect()
}

/// The top-level options of an `mpv.conf`, as `name=value` lines. Profiles are
/// left out, as are the options the player does not take.
pub fn from_mpv_conf(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.starts_with('[') {
            break; // everything from the first profile on belongs to profiles
        }
        let line = strip_comment(line);
        if line.is_empty() {
            continue;
        }
        let line = line.strip_prefix("--").unwrap_or(line);
        let full = match line.split_once('=') {
            Some(_) => line.to_string(),
            None => match line.strip_prefix("no-") {
                Some(name) => format!("{name}=no"),
                None => format!("{line}=yes"),
            },
        };
        // a later line wins, as it does in mpv
        let _ = add(&mut out, &full);
    }
    out
}

/// Drops a `#` comment, keeping a `#` that is inside quotes or part of a value.
fn strip_comment(line: &str) -> &str {
    let mut quote = None;
    let mut before = ' ';
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if (c == '"' || c == '\'') && before == '=' => quote = Some(c),
            None if c == '#' && before.is_whitespace() => return line[..i].trim_end(),
            None => {}
        }
        before = c;
    }
    line
}

/// Where stock mpv reads its settings.
pub fn user_conf_path() -> Option<PathBuf> {
    match std::env::var_os("MPV_HOME").filter(|v| !v.is_empty()) {
        Some(home) => Some(PathBuf::from(home).join("mpv.conf")),
        None => dirs::config_dir().map(|c| c.join("mpv").join("mpv.conf")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_name_and_a_value() {
        assert_eq!(parse(" --volume-max = 150 "), Ok(("volume-max".into(), "150".into())));
        assert_eq!(parse("sub-font=\"My Font\""), Ok(("sub-font".into(), "My Font".into())));
        assert!(parse("volume-max").is_err());
        assert!(parse("Volume=1").is_err());
        assert!(parse("options/vo=gpu").is_err());
        assert!(parse("a=b\nc").is_err());
    }

    #[test]
    fn options_the_player_relies_on_are_refused() {
        for line in ["vo=gpu", "config-dir=/x", "input-ipc-server=/x", "include=/x", "script=/x", "scripts-append=/x", "no-config=yes", "profile=x", "log-file=/x", "o=/x", "stream-record=/x"] {
            assert!(parse(line).is_err(), "{line}");
        }
        assert!(parse("volume=50").is_ok());
        assert!(options(&["vo=gpu".to_string(), "mute=yes".to_string()]) == vec![("mute".to_string(), "yes".to_string())]);
    }

    #[test]
    fn the_same_option_is_replaced() {
        let mut list = vec!["volume=1".to_string(), "mute=yes".to_string()];
        add(&mut list, "volume=2").unwrap();
        assert_eq!(list, ["mute=yes", "volume=2"]);
        assert!(add(&mut list, "vo=gpu").is_err());
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn an_mpv_conf_gives_its_top_level_options() {
        let text = "\u{feff}# mine\nfullscreen\nno-border # why\n--volume=40\nosd-color='#ff0000'\nsub-color=#00ff00\nvo=gpu\nscript=/x\nvolume=60\n[big]\nmute=yes\n";
        assert_eq!(from_mpv_conf(text), ["fullscreen=yes", "border=no", "osd-color=#ff0000", "sub-color=#00ff00", "volume=60"]);
    }
}
