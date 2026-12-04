//! Links to analysis files (`docs/ANALYSIS.md`, "Import and export") in
//! the chat room: a page for a game's analysis, such as a bot's, with its
//! `analysis.json` beside it, or a link to the file itself. Whether a link
//! is one is found by asking for the file's first bytes; only links that
//! could be one are asked about, over https.

use std::sync::OnceLock;
use std::time::Duration;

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

#[cfg(test)]
mod tests {
    use super::*;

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
