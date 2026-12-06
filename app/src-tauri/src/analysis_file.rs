//! Analysis files (`docs/ANALYSIS.md`, "Import and export"): one game's
//! analysis by one source, as JSON. The game is a record, so any reader
//! can replay it; each line is for a main line position, by its `ply`
//! (turns from the record's start; 0 is its first position), and holds
//! what the game database keeps of a line, PV included. Producers outside
//! Howdah write the same file, keeping anything of their own under other
//! keys, which a reader ignores.

use serde::{Deserialize, Serialize};

use crate::library::{StoredEval, StoredScore};

/// The file's `format`.
pub const FORMAT: &str = "howdah-analysis";
/// The format's version this Howdah writes and reads.
pub const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnalysisFile {
    pub format: String,
    pub version: u32,
    pub source: FileSource,
    /// The game as a record, tags included.
    pub game: String,
    /// A run's details (its budget, the time spent), when there was one.
    /// Kept as written; Howdah reads only what [`AnalysisFile::progress`]
    /// takes from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<serde_json::Value>,
    pub lines: Vec<FileLine>,
}

/// Who found the lines: the author the game database keeps them under
/// (an engine's `id name` and `id version`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileSource {
    pub author: String,
}

/// A line at a main line position: [`StoredEval`]'s fields, with `ply`
/// in place of the format version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileLine {
    pub ply: usize,
    #[serde(default)]
    pub depth: Option<String>,
    #[serde(default)]
    pub eval: Option<StoredScore>,
    #[serde(default)]
    pub nodes: Option<u64>,
    #[serde(default)]
    pub pv: Vec<String>,
    #[serde(rename = "timeMs", default)]
    pub time_ms: Option<u64>,
    #[serde(rename = "runnerUpLead", default, skip_serializing_if = "Option::is_none")]
    pub runner_up_lead: Option<u64>,
}

impl FileLine {
    pub fn from_stored(ply: usize, e: StoredEval) -> FileLine {
        FileLine {
            ply,
            depth: e.depth,
            eval: e.eval,
            nodes: e.nodes,
            pv: e.pv,
            time_ms: e.time_ms,
            runner_up_lead: e.runner_up_lead,
        }
    }

    pub fn to_stored(&self) -> StoredEval {
        StoredEval {
            v: 1,
            depth: self.depth.clone(),
            eval: self.eval.clone(),
            nodes: self.nodes,
            pv: self.pv.clone(),
            time_ms: self.time_ms,
            runner_up_lead: self.runner_up_lead,
        }
    }
}

impl AnalysisFile {
    pub fn new(author: String, game: String, lines: Vec<FileLine>) -> AnalysisFile {
        AnalysisFile {
            format: FORMAT.into(),
            version: VERSION,
            source: FileSource { author },
            game,
            run: None,
            lines,
        }
    }

    /// Reads a file's text; an error says why it isn't one Howdah reads.
    pub fn parse(text: &str) -> Result<AnalysisFile, String> {
        let file: AnalysisFile =
            serde_json::from_str(text).map_err(|e| format!("not an analysis file: {e}"))?;
        if file.format != FORMAT {
            return Err(format!("not an analysis file (its format is {:?})", file.format));
        }
        if file.version > VERSION {
            return Err(format!("an analysis file of version {}, from a newer Howdah", file.version));
        }
        if file.source.author.trim().is_empty() {
            return Err("an analysis file without its source's author".into());
        }
        Ok(file)
    }

    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("plain data");
        text.push('\n');
        text
    }

    /// Whether the run that wrote the file goes on, so a later copy of it
    /// will have more: its `run.status` is `running`, `quick` (the first
    /// look at every position, more to come) or `preliminary` (a stage on
    /// the way). With `run.nextAt`, when the next copy is expected (unix
    /// seconds). Any other status, or none, is a finished run.
    pub fn progress(&self) -> RunProgress {
        let run = self.run.as_ref();
        let status = run.and_then(|r| r.get("status")).and_then(|s| s.as_str());
        let more = matches!(status, Some("running" | "quick" | "preliminary"));
        let next_at = run
            .and_then(|r| r.get("nextAt"))
            .and_then(|t| t.as_f64())
            .filter(|t| more && t.is_finite() && *t > 0.0)
            .map(|t| t as i64);
        RunProgress { more, next_at }
    }
}

/// What an analysis file says about its run's progress
/// ([`AnalysisFile::progress`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunProgress {
    /// The run goes on: a later copy of the file will have more.
    pub more: bool,
    /// When the next copy is expected, unix seconds.
    pub next_at: Option<i64>,
}

/// Whether `head`, a file's first bytes, looks like JSON (an analysis
/// file) rather than a record or a database.
pub fn looks_like_json(head: &[u8]) -> bool {
    head.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_reads_back_and_takes_other_producers_keys() {
        let line = FileLine {
            ply: 12,
            depth: Some("65536".into()),
            eval: Some(StoredScore::CentiRabbits { cr: 58, chance: Some(571) }),
            nodes: Some(65536),
            pv: vec!["Ed4n Ed5n Hb3n Hb4n".into()],
            time_ms: Some(30000),
            runner_up_lead: None,
        };
        let file = AnalysisFile::new("Clew 1.0 r009".into(), "1g Ra1\n".into(), vec![line]);
        assert_eq!(AnalysisFile::parse(&file.to_json()).unwrap(), file);
        // Another producer's keys are ignored, and a line needs only its ply.
        let text = r#"{"format": "howdah-analysis", "version": 1,
            "source": {"author": "Clew 1.0", "name": "Clew", "version": "1.0"},
            "game": "", "boards": [1, 2], "run": {"budgetS": 60},
            "lines": [{"ply": 3, "eval": {"win": "g", "turns": 2}, "marks": []}]}"#;
        let f = AnalysisFile::parse(text).unwrap();
        assert_eq!(f.lines[0].eval, Some(StoredScore::Decided { win: 'g', turns: Some(2) }));
        assert!(f.lines[0].pv.is_empty() && f.run.is_some());
        assert!(AnalysisFile::parse(r#"{"format": "x"}"#).is_err());
        assert!(AnalysisFile::parse(&text.replace("\"version\": 1", "\"version\": 2")).is_err());
        assert!(looks_like_json(b"  \n{\"format\"") && !looks_like_json(b"1g Ra1"));
    }

    #[test]
    fn a_runs_progress() {
        let mut f = AnalysisFile::new("Clew".into(), String::new(), Vec::new());
        assert_eq!(f.progress(), RunProgress { more: false, next_at: None });
        let mut with = |run: serde_json::Value| {
            f.run = Some(run);
            f.progress()
        };
        assert_eq!(
            with(serde_json::json!({"status": "preliminary", "nextAt": 1765000000.5})),
            RunProgress { more: true, next_at: Some(1765000000) }
        );
        assert_eq!(with(serde_json::json!({"status": "quick"})), RunProgress { more: true, next_at: None });
        for done in ["final", "settled", "stopped", "done"] {
            assert_eq!(
                with(serde_json::json!({"status": done, "nextAt": 1765000000})),
                RunProgress { more: false, next_at: None }
            );
        }
    }
}
