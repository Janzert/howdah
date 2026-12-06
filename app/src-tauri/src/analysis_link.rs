//! Links to analysis files (`docs/ANALYSIS.md`, "Import and export") in
//! the chat room: a page for a game's analysis, such as a bot's, with its
//! `analysis.json` beside it, or a link to the file itself. Whether a link
//! is one is found by asking for the file's first bytes; only links that
//! could be one are asked about, over https.
//!
//! A file whose run goes on (botdesk publishes its first stage and
//! updates it) is remembered ([`LinkStore`]): the board says its
//! analysis is preliminary, and the file is fetched again when the game
//! is shown again, or when its next copy is due.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::dto::ApiError;
use crate::engine_install::{fetch, http_client};

/// The file a page's link has beside it.
const FILE_NAME: &str = "analysis.json";
/// How much of a file the check reads: enough for its `format`, which
/// producers write first.
const PROBE_BYTES: usize = 1024;
/// The largest analysis file fetched (a long game's with long lines is
/// well under 1 MB).
pub const MAX_FILE_BYTES: usize = 32 << 20;

/// Where the analysis file for `url` would be, if `url` could be a link
/// to one: a link to a `.json` file is the file; a link to a directory
/// (`…/539800/`) or its `index.html` has the file beside it. Only https,
/// with no query or fragment, and not a site's root.
pub fn file_url(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.get(..8).filter(|s| s.eq_ignore_ascii_case("https://")).map(|_| &url[8..]))?;
    if url.contains(['?', '#']) || url.chars().any(char::is_whitespace) {
        return None;
    }
    let (host, path) = rest.split_once('/')?;
    if host.is_empty() || path.is_empty() {
        return None;
    }
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".json") {
        Some(url.to_string())
    } else if path.ends_with('/') {
        Some(format!("{url}{FILE_NAME}"))
    } else if lower.ends_with("/index.html") {
        Some(format!("{}{FILE_NAME}", &url[..url.len() - "index.html".len()]))
    } else {
        None
    }
}

/// Whether `head`, a file's first bytes, is an analysis file's.
pub fn looks_like_analysis(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(head);
    text.trim_start().starts_with('{') && text.contains(&format!("\"{}\"", crate::analysis_file::FORMAT))
}

fn client() -> Result<&'static reqwest::Client, ApiError> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c);
    }
    let c = http_client()?;
    Ok(CLIENT.get_or_init(|| c))
}

/// The analysis file behind `url`, if it links to one: asks for the
/// file's first bytes (a range; a server that sends the whole file is
/// read only as far as needed). Any failure is "no".
pub async fn probe(url: &str) -> Option<String> {
    let file = file_url(url)?;
    let http = client().ok()?;
    let mut resp = http
        .get(&file)
        .header(reqwest::header::RANGE, format!("bytes=0-{}", PROBE_BYTES - 1))
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let mut head = Vec::new();
    while head.len() < PROBE_BYTES {
        match resp.chunk().await {
            Ok(Some(chunk)) => head.extend_from_slice(&chunk),
            _ => break,
        }
    }
    looks_like_analysis(&head).then_some(file)
}

/// Fetches the analysis file at `file` (from [`probe`]) as text.
pub async fn fetch_file(file: &str) -> Result<String, ApiError> {
    if file_url(file).as_deref() != Some(file) {
        return Err(ApiError::illegal(format!("not an analysis file's address: {file}")));
    }
    let body = fetch(client()?, file, MAX_FILE_BYTES).await?;
    String::from_utf8(body).map_err(|_| ApiError::illegal(format!("{file} isn't text")))
}

/// The store's file's name, beside the game database.
pub const STORE_NAME: &str = "analysis-links.json";
/// A file isn't fetched again by itself sooner than this after the last
/// fetch, however often its game is shown; a fetch that found no newer
/// copy doubles it, up to [`MAX_MISSES`] times.
pub const REFETCH_S: i64 = 60;
/// After this many fetches in a row found no newer copy, the file is
/// fetched again only when asked.
pub const MAX_MISSES: u32 = 4;
/// A copy expected at `nextAt` is looked for this long after it, for
/// its publishing.
pub const PUBLISH_SLACK_S: i64 = 60;
/// Nor sooner than this when asked to (the board's Check now).
pub const ASKED_REFETCH_S: i64 = 10;
/// A run still going on this long after its first import has stopped
/// without saying so: its file isn't fetched again by itself.
pub const GIVE_UP_S: i64 = 2 * 24 * 3600;
/// A file still unfinished is forgotten this long after its first import.
const FORGET_S: i64 = 30 * 24 * 3600;

/// An analysis file imported from a link while its run went on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkRecord {
    pub file: String,
    /// The game in the game database it went into.
    pub game: i64,
    pub source: String,
    /// When its next copy is expected (unix seconds), if it said.
    pub next_at: Option<i64>,
    /// The first import's time and the last fetch's (unix seconds).
    pub first_at: i64,
    pub fetched_at: i64,
    /// Fetches in a row that found no newer copy (the same `nextAt`,
    /// already past) or failed.
    #[serde(default)]
    pub misses: u32,
}

impl LinkRecord {
    /// The run has gone on too long to be still going.
    pub fn given_up(&self, now: i64) -> bool {
        now - self.first_at >= GIVE_UP_S
    }

    /// When the file is next due to be fetched by itself: once its next
    /// copy should be out, and not within [`REFETCH_S`] of the last fetch
    /// (doubled for each fetch that found nothing newer). `None` once it
    /// isn't fetched by itself any more.
    pub fn due_at(&self, now: i64) -> Option<i64> {
        if self.given_up(now) || self.misses >= MAX_MISSES {
            return None;
        }
        let paced = self.fetched_at + (REFETCH_S << self.misses);
        Some(match self.next_at {
            Some(t) if t + PUBLISH_SLACK_S > self.fetched_at => paced.max(t + PUBLISH_SLACK_S),
            _ => paced,
        })
    }

    /// Whether to fetch the file again now: when due by itself, or when
    /// `asked`, not within seconds of the last fetch.
    pub fn due(&self, now: i64, asked: bool) -> bool {
        if asked {
            now - self.fetched_at >= ASKED_REFETCH_S
        } else {
            self.due_at(now).is_some_and(|t| now >= t)
        }
    }
}

/// The analysis files imported from links whose runs went on, kept in a
/// file (`None`: in memory, as in tests). A file leaves once a fetch
/// finds its run finished.
pub struct LinkStore {
    path: Option<PathBuf>,
    links: Mutex<Vec<LinkRecord>>,
}

impl LinkStore {
    pub fn load(path: Option<PathBuf>) -> LinkStore {
        let links: Vec<LinkRecord> = path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        LinkStore { path, links: Mutex::new(links) }
    }

    fn links(&self) -> std::sync::MutexGuard<'_, Vec<LinkRecord>> {
        self.links.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Notes a fetch of `file` at `now`, which went into `game`, from
    /// `source`, with its run's `progress`.
    pub fn fetched(
        &self,
        file: &str,
        game: i64,
        source: &str,
        progress: crate::analysis_file::RunProgress,
        now: i64,
    ) {
        let mut links = self.links();
        let before = links.iter().find(|l| l.file == file);
        let first_at = before.map_or(now, |l| l.first_at);
        // Nothing newer: the copy it had, expected to be followed by now.
        let misses = before
            .filter(|l| l.next_at == progress.next_at && l.next_at.is_none_or(|t| t <= now))
            .map_or(0, |l| l.misses + 1);
        links.retain(|l| l.file != file && now - l.first_at < FORGET_S);
        if progress.more {
            links.push(LinkRecord {
                file: file.into(),
                game,
                source: source.into(),
                next_at: progress.next_at,
                first_at,
                fetched_at: now,
                misses,
            });
        }
        self.save(&links);
    }

    /// Notes a fetch of `file` that failed: it counts as one that found
    /// nothing newer, so failures back off too.
    pub fn failed(&self, file: &str, now: i64) {
        let mut links = self.links();
        if let Some(l) = links.iter_mut().find(|l| l.file == file) {
            l.fetched_at = now;
            l.misses += 1;
            self.save(&links);
        }
    }

    /// The unfinished file `game`'s lines from `source` came from (the
    /// latest fetched, if more than one).
    pub fn find(&self, game: i64, source: &str) -> Option<LinkRecord> {
        self.links()
            .iter()
            .filter(|l| l.game == game && l.source == source)
            .max_by_key(|l| l.fetched_at)
            .cloned()
    }

    fn save(&self, links: &[LinkRecord]) {
        let Some(path) = &self.path else { return };
        let text = serde_json::to_string_pretty(links).expect("plain data");
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path)).is_err() {
            eprintln!("couldn't save {}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_keeps_unfinished_runs_and_paces_fetches() {
        use crate::analysis_file::RunProgress;
        let dir = std::env::temp_dir().join(format!("howdah-analysis-links-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(STORE_NAME);
        let _ = std::fs::remove_file(&path);
        let file = "https://example.org/a/1/analysis.json";
        let going = RunProgress { more: true, next_at: Some(1900) };
        let store = LinkStore::load(Some(path.clone()));
        store.fetched(file, 7, "Clew", going, 1000);
        let l = store.find(7, "Clew").unwrap();
        assert_eq!((l.next_at, l.first_at, l.fetched_at), (Some(1900), 1000, 1000));
        assert!(store.find(7, "Other").is_none() && store.find(8, "Clew").is_none());
        // Due once the next copy should be out, and when asked, ten
        // seconds after the last fetch.
        assert_eq!(l.due_at(1000), Some(1900 + PUBLISH_SLACK_S));
        assert!(!l.due(1959, false) && l.due(1960, false));
        assert!(!l.due(1009, true) && l.due(1010, true));
        // Not by itself once given up, but still when asked.
        assert!(!l.due(1000 + GIVE_UP_S, false) && l.due(1000 + GIVE_UP_S, true));
        // Fetches finding the same copy back off, then stop.
        let mut at = 1960;
        for misses in 1..=MAX_MISSES {
            store.fetched(file, 7, "Clew", going, at);
            let l = store.find(7, "Clew").unwrap();
            assert_eq!((l.misses, l.first_at), (misses, 1000));
            assert_eq!(l.due_at(at), (misses < MAX_MISSES).then(|| at + (REFETCH_S << misses)));
            at += REFETCH_S << misses;
        }
        // A newer copy starts again; without a time, a minute after.
        store.fetched(file, 7, "Clew", RunProgress { more: true, next_at: None }, 3000);
        assert_eq!(store.find(7, "Clew").unwrap().due_at(3000), Some(3000 + REFETCH_S));
        store.failed(file, 3100);
        let l = LinkStore::load(Some(path.clone())).find(7, "Clew").unwrap();
        assert_eq!((l.next_at, l.first_at, l.fetched_at, l.misses), (None, 1000, 3100, 1));
        // A finished run leaves.
        store.fetched(file, 7, "Clew", RunProgress::default(), 1700);
        assert!(store.find(7, "Clew").is_none());
        assert!(LinkStore::load(Some(path)).find(7, "Clew").is_none());
    }

    #[test]
    fn links_that_could_be_analysis() {
        let f = |u: &str| file_url(u);
        assert_eq!(
            f("https://arimaa.janzert.com/analysis/539800/").as_deref(),
            Some("https://arimaa.janzert.com/analysis/539800/analysis.json")
        );
        assert_eq!(
            f("https://example.org/a/539800/index.html").as_deref(),
            Some("https://example.org/a/539800/analysis.json")
        );
        assert_eq!(f("https://example.org/a/game.JSON").as_deref(), Some("https://example.org/a/game.JSON"));
        // A file's own address is its file (fetching checks this).
        let file = "https://arimaa.janzert.com/analysis/539800/analysis.json";
        assert_eq!(f(file).as_deref(), Some(file));
        for no in [
            "http://arimaa.janzert.com/analysis/539800/",
            "https://example.org/",
            "https://example.org",
            "https://example.org/page",
            "https://example.org/a/?x=1",
            "https://example.org/a/#top",
            "ftp://example.org/a/",
        ] {
            assert_eq!(f(no), None, "{no}");
        }
    }

    #[test]
    fn tells_an_analysis_file_by_its_start() {
        assert!(looks_like_analysis(b" {\"format\":\"howdah-analysis\",\"version\":1,"));
        assert!(!looks_like_analysis(b"<!doctype html><title>howdah-analysis</title>"));
        assert!(!looks_like_analysis(b"{\"format\":\"something-else\"}"));
    }
}
