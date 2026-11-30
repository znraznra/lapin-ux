//! Radio: the radio-browser.info station directory (free, public domain data),
//! station logos and trying a dropped stream again. Nothing here contacts the
//! network unless the user searches, adds or saves a station, or asks for an
//! update.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::io::AsyncReadExt;

use crate::library::Station;

/// The first one picks a mirror by itself; the others are tried if it fails.
const SERVERS: [&str; 3] = ["https://all.api.radio-browser.info", "https://de2.api.radio-browser.info", "https://de1.api.radio-browser.info"];
/// Stations asked for in one search.
pub const PAGE: usize = 60;
/// Stations asked about in one update request.
const BATCH: usize = 100;
const LIST_BYTES: u64 = 8_000_000;
const LOGO_BYTES: u64 = 1_000_000;
const LOGO_SIDE: u32 = 2048;
/// Only the player's name and version: nothing about the user or the computer.
const AGENT: &str = concat!("LapinMediaPlayer/", env!("CARGO_PKG_VERSION"));

const UNREACHABLE: &str = "The station directory could not be reached. Check the connection and try again.";
const NO_CURL: &str = "The station directory needs the curl program, which is not installed.";
const UNREADABLE: &str = "The station directory sent an answer that could not be read.";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub name: String,
    pub genre: String,
    pub country: String,
}

/// A station from the directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub uuid: String,
    pub name: String,
    pub url: String,
    pub genre: String,
    pub logo: String,
    pub country: String,
    pub codec: String,
    pub bitrate: u32,
}

impl Found {
    pub fn station(&self) -> Station {
        Station { name: self.name.clone(), url: self.url.clone(), logo: self.logo.clone(), genre: self.genre.clone(), favourite: false, uuid: self.uuid.clone() }
    }

    pub fn caption(&self) -> String {
        let mut sound = self.codec.clone();
        if self.bitrate > 0 {
            sound = format!("{sound} {} kbps", self.bitrate).trim().to_owned();
        }
        [self.genre.as_str(), self.country.as_str(), sound.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
    }
}

#[derive(Debug, Clone, Default)]
pub struct Page {
    pub stations: Vec<Found>,
    /// The directory may have further results.
    pub more: bool,
}

pub async fn search(query: Query, offset: usize) -> Result<Page, String> {
    let body = ask("/json/stations/search", &search_params(&query, offset)).await?;
    let (stations, listed) = parse(&body).ok_or(UNREADABLE)?;
    Ok(Page { stations, more: listed >= PAGE })
}

/// What the directory says now about these stations. All batches must answer,
/// so an update is never half done.
pub async fn lookup(uuids: Vec<String>) -> Result<Vec<Found>, String> {
    let uuids: Vec<String> = uuids.into_iter().filter(|u| valid_uuid(u)).collect();
    let mut found = Vec::new();
    for batch in uuids.chunks(BATCH) {
        let body = ask("/json/stations/byuuid", &[("uuids", batch.join(","))]).await?;
        found.extend(parse(&body).ok_or(UNREADABLE)?.0);
    }
    Ok(found)
}

fn search_params(query: &Query, offset: usize) -> Vec<(&'static str, String)> {
    let mut params = vec![
        ("hidebroken", "true".to_owned()),
        ("order", "clickcount".to_owned()),
        ("reverse", "true".to_owned()),
        ("limit", PAGE.to_string()),
        ("offset", offset.to_string()),
    ];
    for (key, value) in [("name", &query.name), ("tag", &query.genre), ("country", &query.country)] {
        let value = value.trim();
        if !value.is_empty() {
            params.push((key, value.to_owned()));
        }
    }
    params
}

/// `-q` comes first so a personal `.curlrc` changes nothing. No shell is involved.
fn list_args(url: &str, params: &[(&str, String)]) -> Vec<String> {
    let max = LIST_BYTES.to_string();
    let mut args: Vec<String> = [
        "-q", "--silent", "--fail", "--location", "--max-redirs", "3", "--proto", "=https", "--proto-redir", "=https",
        "--connect-timeout", "8", "--max-time", "20", "--max-filesize", &max, "--user-agent", AGENT, "--get",
    ]
    .map(String::from)
    .to_vec();
    for (key, value) in params {
        args.push("--data-urlencode".into());
        args.push(format!("{key}={value}"));
    }
    args.push("--url".into());
    args.push(url.into());
    args
}

/// No redirects: a logo address must not lead somewhere else.
fn logo_args(url: &str) -> Vec<String> {
    let max = LOGO_BYTES.to_string();
    [
        "-q", "--silent", "--fail", "--globoff", "--proto", "=https,http", "--connect-timeout", "8", "--max-time", "15",
        "--max-filesize", &max, "--user-agent", AGENT, "--url", url,
    ]
    .map(String::from)
    .to_vec()
}

enum Failure {
    NoCurl,
    Failed,
}

/// Runs curl and returns at most `limit` bytes; a longer answer is a failure.
async fn curl(args: Vec<String>, limit: u64) -> Result<Vec<u8>, Failure> {
    let mut child = tokio::process::Command::new("curl")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { Failure::NoCurl } else { Failure::Failed })?;
    let out = child.stdout.take().ok_or(Failure::Failed)?;
    let mut body = Vec::new();
    out.take(limit + 1).read_to_end(&mut body).await.map_err(|_| Failure::Failed)?;
    if body.len() as u64 > limit {
        return Err(Failure::Failed);
    }
    match child.wait().await {
        Ok(status) if status.success() => Ok(body),
        _ => Err(Failure::Failed),
    }
}

async fn ask(path: &str, params: &[(&str, String)]) -> Result<Vec<u8>, String> {
    for server in SERVERS {
        match curl(list_args(&format!("{server}{path}"), params), LIST_BYTES).await {
            Ok(body) => return Ok(body),
            Err(Failure::NoCurl) => return Err(NO_CURL.into()),
            Err(Failure::Failed) => tracing::warn!("{server} did not answer"),
        }
    }
    Err(UNREACHABLE.into())
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Listed {
    stationuuid: String,
    name: String,
    url: String,
    url_resolved: String,
    favicon: String,
    country: String,
    tags: String,
    codec: String,
    bitrate: i64,
    lastcheckok: i64,
}

/// The usable stations in an answer, and how many it listed. Usable means:
/// passed the directory's last check, a public web address, a name, and not a
/// repeat of an earlier one.
fn parse(body: &[u8]) -> Option<(Vec<Found>, usize)> {
    let list: Vec<serde_json::Value> = serde_json::from_slice(body).ok()?;
    let listed = list.len();
    let mut seen = std::collections::HashSet::new();
    let found = list
        .into_iter()
        .filter_map(|v| serde_json::from_value::<Listed>(v).ok())
        .filter(|l| l.lastcheckok == 1 && valid_uuid(&l.stationuuid))
        .filter_map(|l| {
            let link = if l.url_resolved.trim().is_empty() { &l.url } else { &l.url_resolved };
            let url = public_url(link)?;
            let name = clean(&l.name, 120);
            if name.is_empty() || !seen.insert(url.clone()) {
                return None;
            }
            let tags: Vec<String> = l.tags.split(',').map(|t| clean(t, 30)).filter(|t| !t.is_empty()).take(3).collect();
            Some(Found {
                uuid: l.stationuuid,
                name,
                url,
                genre: tags.join(", "),
                logo: public_url(&l.favicon).unwrap_or_default(),
                country: clean(&l.country, 60),
                codec: clean(&l.codec, 12),
                bitrate: u32::try_from(l.bitrate).unwrap_or(0).min(100_000),
            })
        })
        .collect();
    Some((found, listed))
}

fn valid_uuid(text: &str) -> bool {
    text.len() == 36 && text.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// One line of plain text, cut to `max` characters.
fn clean(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().filter(|c| !c.is_control()).take(max).collect()
}

/// The address, written out in one standard way, if it is an http or https
/// address on the public internet without a user name or password. Names are
/// not looked up, so a public name pointing at a private address passes.
fn public_url(text: &str) -> Option<String> {
    let url = url::Url::parse(text.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() || url.as_str().len() > 2000 {
        return None;
    }
    let public = match url.host()? {
        url::Host::Domain(name) => public_name(name),
        url::Host::Ipv4(ip) => public_v4(ip),
        url::Host::Ipv6(ip) => public_v6(ip),
    };
    public.then(|| url.into())
}

fn public_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name.contains('.')
        && !["localhost", "localdomain", "local", "internal", "lan", "home.arpa"]
            .iter()
            .any(|end| name == *end || name.strip_suffix(end).is_some_and(|rest| rest.ends_with('.')))
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_loopback() || ip.is_private() || ip.is_link_local() || a == 0 || a >= 224 || (a == 100 && (64..128).contains(&b)))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    match ip.to_ipv4_mapped() {
        Some(v4) => public_v4(v4),
        // Only global unicast addresses (2000::/3).
        None => ip.segments()[0] & 0xe000 == 0x2000,
    }
}

/// Brings stations added from the directory up to date, keeping their order and
/// favourites. Returns how many changed and how many the directory no longer
/// lists as working (those are left as they were).
pub fn refresh(list: &mut [Station], found: &[Found]) -> (usize, usize) {
    let (mut changed, mut missing) = (0, 0);
    for station in list.iter_mut().filter(|s| !s.uuid.is_empty()) {
        let Some(new) = found.iter().find(|f| f.uuid == station.uuid) else {
            missing += 1;
            continue;
        };
        let mut next = Station { favourite: station.favourite, ..new.station() };
        if next.logo.is_empty() {
            next.logo.clone_from(&station.logo);
        }
        if *station != next {
            *station = next;
            changed += 1;
        }
    }
    (changed, missing)
}

/// Where the copy of a station's logo is kept.
pub fn logo_cache(source: &str) -> PathBuf {
    logo_cache_in(&crate::engine::config_dir(), source)
}

fn logo_cache_in(dir: &Path, source: &str) -> PathBuf {
    // FNV-1a: the same name for the same address in every build.
    let hash = source.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    dir.join("logos").join(format!("{hash:016x}"))
}

fn is_web(source: &str) -> bool {
    source.starts_with("http://") || source.starts_with("https://")
}

/// The logo already on this computer, without contacting anything.
pub fn stored_logo(source: &str) -> Option<Vec<u8>> {
    if source.is_empty() {
        return None;
    }
    let path = if is_web(source) { logo_cache(source) } else { PathBuf::from(source) };
    read_logo(&path)
}

/// Reads a logo file: a PNG or JPEG of a sensible size, nothing else.
fn read_logo(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read as _;
    // A pipe or device would block or never end.
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(LOGO_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= LOGO_BYTES && usable_picture(&bytes)).then_some(bytes)
}

/// The stored logo, or one downloaded now and kept for next time.
pub async fn fetch_logo(source: String) -> Option<Vec<u8>> {
    if let Some(bytes) = stored_logo(&source) {
        return Some(bytes);
    }
    if !is_web(&source) {
        return None;
    }
    let bytes = curl(logo_args(&source), LOGO_BYTES).await.ok()?;
    if !usable_picture(&bytes) {
        return None;
    }
    let path = logo_cache(&source);
    let saved = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, &bytes));
    if let Err(e) = saved {
        tracing::warn!("a station logo could not be kept: {e}");
    }
    Some(bytes)
}

fn usable_picture(bytes: &[u8]) -> bool {
    picture_size(bytes).is_some_and(|(w, h)| (1..=LOGO_SIDE).contains(&w) && (1..=LOGO_SIDE).contains(&h))
}

/// Width and height from a PNG or JPEG header, so a small file that would
/// unpack into a huge picture is never decoded.
fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        if bytes.get(12..16)? != b"IHDR" {
            return None;
        }
        let side = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        return Some((side(16)?, side(20)?));
    }
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let pair = |at: usize| Some(u32::from(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?)));
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        match marker {
            0xff => at += 1,
            0x01 | 0xd0..=0xd8 => at += 2,
            0xc0..=0xcf if ![0xc4, 0xc8, 0xcc].contains(&marker) => return Some((pair(at + 7)?, pair(at + 5)?)),
            0xd9 | 0xda => return None,
            _ => at += 2 + pair(at + 2)? as usize,
        }
    }
}

/// How long to wait before each new try after a station drops.
const WAITS: [u64; 5] = [2, 5, 10, 20, 30];
/// A station that played this long gets the full number of tries again.
const SETTLED: Duration = Duration::from_secs(60);

/// A station that stops by itself is tried again a few times. One that never
/// played is not: its address is wrong or it is off air.
#[derive(Debug, Default)]
pub struct Retry {
    played: bool,
    since: Option<Instant>,
    tries: usize,
}

impl Retry {
    pub fn loaded(&mut self, now: Instant) {
        self.played = true;
        self.since = Some(now);
    }

    /// The wait before the next try, or `None` when there is nothing to try.
    pub fn dropped(&mut self, now: Instant) -> Option<Duration> {
        if !self.played {
            return None;
        }
        if self.since.take().is_some_and(|since| now.saturating_duration_since(since) >= SETTLED) {
            self.tries = 0;
        }
        let wait = *WAITS.get(self.tries)?;
        self.tries += 1;
        Some(Duration::from_secs(wait))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "11111111-1111-1111-1111-111111111111";
    const TWO: &str = "22222222-2222-2222-2222-222222222222";

    fn listed(uuid: &str, name: &str, url: &str, ok: i64) -> serde_json::Value {
        serde_json::json!({"stationuuid": uuid, "name": name, "url": url, "url_resolved": "", "favicon": "", "country": "Testland",
            "tags": "jazz, swing,,blues,rock", "codec": "MP3", "bitrate": 128, "lastcheckok": ok})
    }

    #[test]
    fn an_answer_keeps_only_working_public_stations_once() {
        let mut private = listed(ONE, "Private", "http://192.168.1.4/live", 1);
        let mut resolved = listed(TWO, "  Good\n Radio ", "http://example.org/list.pls", 1);
        resolved["url_resolved"] = "https://stream.example.org/live".into();
        resolved["favicon"] = "http://localhost/logo.png".into();
        private["name"] = "Private".into();
        let body = serde_json::json!([
            private,
            resolved,
            listed(ONE, "Same link", "https://stream.example.org/live", 1),
            listed(ONE, "Broken", "https://broken.example.org/", 0),
            listed("not-an-id", "Bad id", "https://id.example.org/", 1),
            listed(ONE, "   ", "https://noname.example.org/", 1),
            {"stationuuid": ONE, "name": null},
        ]);
        let (found, count) = parse(body.to_string().as_bytes()).unwrap();
        assert_eq!(count, 7);
        assert_eq!(found.len(), 1);
        let f = &found[0];
        assert_eq!((f.name.as_str(), f.url.as_str(), f.logo.as_str()), ("Good Radio", "https://stream.example.org/live", ""));
        assert_eq!(f.genre, "jazz, swing, blues");
        assert_eq!(f.caption(), "jazz, swing, blues · Testland · MP3 128 kbps");
        assert!(parse(b"<html>").is_none());
    }

    #[test]
    fn only_public_web_addresses_pass() {
        for good in ["http://radio.example.org:8000/stream", "https://93.184.216.34/a", "http://[2606:2800:220:1::1]/"] {
            assert!(public_url(good).is_some(), "{good}");
        }
        for bad in [
            "ftp://example.org/a", "file:///etc/passwd", "http://user:pw@example.org/", "http://localhost/", "http://router/",
            "http://nas.local/", "http://box.home.arpa/", "http://x.localhost./", "http://127.0.0.1/", "http://127.1/",
            "http://2130706433/", "http://10.0.0.1/", "http://172.16.0.1/", "http://192.168.0.1/", "http://169.254.1.1/",
            "http://100.64.0.1/", "http://0.0.0.0/", "http://239.1.1.1/", "http://[::1]/", "http://[fe80::1]/",
            "http://[fd00::1]/", "http://[::ffff:192.168.0.1]/", "", "not a link",
        ] {
            assert!(public_url(bad).is_none(), "{bad}");
        }
        // A backslash cannot hide the real host from the player.
        assert_eq!(public_url("http://example.org\\@127.0.0.1/").as_deref(), Some("http://example.org/@127.0.0.1/"));
    }

    #[test]
    fn typed_words_cannot_become_curl_options() {
        let query = Query { name: " @/etc/passwd ".into(), genre: "-o /tmp/x".into(), country: String::new() };
        let args = list_args("https://example.org/s", &search_params(&query, 60));
        assert_eq!(args[0], "-q");
        for expected in ["name=@/etc/passwd", "tag=-o /tmp/x", "offset=60"] {
            let at = args.iter().position(|a| a == expected).expect(expected);
            assert_eq!(args[at - 1], "--data-urlencode");
        }
        assert!(!args.iter().any(|a| a.starts_with("country=")));
        assert!(!logo_args("https://example.org/l.png").iter().any(|a| a == "--location"));
    }

    #[test]
    fn an_update_keeps_order_favourites_and_unlisted_stations() {
        let mine = |name: &str, uuid: &str| Station { name: name.into(), url: format!("https://old.example.org/{name}"), uuid: uuid.into(), ..Default::default() };
        let mut list = vec![mine("own", ""), mine("gone", ONE), mine("moved", TWO)];
        list[2].favourite = true;
        list[2].logo = "/home/me/logo.png".into();
        let new = Found { uuid: TWO.into(), name: "Moved".into(), url: "https://new.example.org/".into(), ..Default::default() };
        assert_eq!(refresh(&mut list, std::slice::from_ref(&new)), (1, 1));
        assert_eq!(list[1], mine("gone", ONE));
        assert_eq!((list[2].url.as_str(), list[2].favourite, list[2].logo.as_str()), ("https://new.example.org/", true, "/home/me/logo.png"));
        assert_eq!(refresh(&mut list, std::slice::from_ref(&new)), (0, 1));
    }

    #[test]
    fn logos_must_be_small_png_or_jpeg_pictures() {
        let png = |w: u32, h: u32| {
            let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            b.extend(w.to_be_bytes());
            b.extend(h.to_be_bytes());
            b
        };
        assert!(usable_picture(&png(64, 32)));
        assert!(!usable_picture(&png(60_000, 60_000)));
        assert!(!usable_picture(&png(0, 1)));
        // Start of image, an application segment, then the frame header.
        let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 32, 0, 64, 1, 1, 0x11, 0];
        assert_eq!(picture_size(&jpeg), Some((64, 32)));
        assert!(!usable_picture(&jpeg[..8]));
        assert!(!usable_picture(b"<svg xmlns='http://www.w3.org/2000/svg'/>"));
        assert!(!usable_picture(&[0xff, 0xd8, 0xff, 0xe0, 0xff, 0xff]));
        let dir = Path::new("/c");
        assert_eq!(logo_cache_in(dir, "a"), logo_cache_in(dir, "a"));
        assert_ne!(logo_cache_in(dir, "a"), logo_cache_in(dir, "b"));
    }

    #[test]
    fn a_dropped_station_is_tried_a_few_times() {
        let start = Instant::now();
        let mut retry = Retry::default();
        assert_eq!(retry.dropped(start), None);
        retry.loaded(start);
        let waits: Vec<_> = std::iter::from_fn(|| retry.dropped(start)).map(|d| d.as_secs()).collect();
        assert_eq!(waits, WAITS);
        // A short success does not start the count again; a long one does.
        retry.loaded(start);
        assert_eq!(retry.dropped(start + Duration::from_secs(5)), None);
        retry.loaded(start);
        assert_eq!(retry.dropped(start + SETTLED), Some(Duration::from_secs(WAITS[0])));
    }
}
