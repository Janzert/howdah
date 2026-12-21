//! The app's game database (`howdah-db`; plan in `docs/DATABASE.md`).
//!
//! Every session's game is saved as it changes (a session's
//! [`Session::saveable`] record, checked every [`SAVE_EVERY`] and when the
//! session closes), into the game it was loaded from or a new one. A
//! finished arimaa.com game is looked for here before it's fetched, and
//! kept once fetched, so the database is also a cache of arimaa.com.
//!
//! The database is a convenience: when it can't be opened or written,
//! the app goes on without it and says so on stderr.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use std::collections::HashMap;

use howdah_arimaa::{Color, GameRecord, NodeId, Position};
use howdah_db::{
    ARIMAA_COM, Allowed, Database, EarlierLines, Filter, GameData, GroupBy, Origin, Outcome, PositionDatum,
    PositionQuery, SaveMode, SetupGrouping, SetupLevel, SetupPattern, Tally,
};
use serde::{Deserialize, Serialize};

use crate::analysis_file::{AnalysisFile, looks_like_json};
use crate::dto::{
    AnalysisLine, ApiError, EarlierLinesView, Eval, ExplorerMoveView, ExplorerView, LibraryEngineView,
    LibraryExportSpec, LibraryExportView, LibraryFilter, LibraryGameView, LibraryImportView, LibraryPageView,
    LibraryRemoveView, LibrarySourceView, PositionSpec, PvTurn, ResultsView, SetupStatView, SetupStatsView,
};
use crate::session::Session;

/// How often a session's game is checked for changes to save.
pub const SAVE_EVERY: Duration = Duration::from_secs(2);

/// The file's name in the app's data directory.
pub const FILE_NAME: &str = "games.db";

/// How the setup explorer groups setups: `by` `setup` (the default),
/// `rabbits` or `majors` (rabbits, elephant, camel and horses), among
/// those matching `within`, a group it gave before.
#[derive(Clone, Debug, Default)]
pub struct SetupGroupSpec {
    pub by: Option<String>,
    pub within: Option<String>,
}

pub struct Library {
    db: Mutex<Option<Database>>,
    path: Option<PathBuf>,
    /// The app's engines (their ids in the engine list) and the authors
    /// their evals are kept under.
    authors: Mutex<HashMap<String, String>>,
}

/// The kind of position data engine lines are kept as.
const EVAL: &str = "eval";

impl Library {
    /// The database at `path` (`None`: none, as in tests).
    pub fn open(path: Option<PathBuf>) -> Library {
        let db = path.as_deref().and_then(|p| match open_at(p) {
            Ok(db) => Some(db),
            Err(e) => {
                eprintln!("game database {}: {e}", p.display());
                None
            }
        });
        Library::with_db(db, path)
    }

    fn with_db(db: Option<Database>, path: Option<PathBuf>) -> Library {
        let authors = db.as_ref().and_then(|db| db.local_engines().ok()).unwrap_or_default();
        Library { db: Mutex::new(db), path, authors: Mutex::new(authors.into_iter().collect()) }
    }

    /// A fact about the game database (`meta`).
    pub fn meta(&self, key: &str) -> Option<String> {
        self.with("reading a fact", |db| db.meta(key)).flatten()
    }

    /// Runs `f` on the database, for callers that report its errors.
    pub fn with_db_result<T>(
        &self,
        f: impl FnOnce(&mut Database) -> howdah_db::Result<T>,
    ) -> howdah_db::Result<T> {
        let mut db = self.db();
        let db = db.as_mut().ok_or(howdah_db::Error::Archive("there's no game database".into()))?;
        f(db)
    }

    pub fn is_open(&self) -> bool {
        self.db().is_some()
    }

    fn authors(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.authors.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Records the authors engines write as, as sessions learn them.
    pub fn learn_authors(&self, learned: &HashMap<String, String>) {
        let new: Vec<(String, String)> = {
            let known = self.authors();
            learned
                .iter()
                .filter(|(e, a)| known.get(*e) != Some(a))
                .map(|(e, a)| (e.clone(), a.clone()))
                .collect()
        };
        for (engine, author) in new {
            if self.with("recording an engine", |db| db.set_local_engine(&engine, &author)).is_some() {
                self.authors().insert(engine, author);
            }
        }
    }

    /// Writes engine lines.
    pub fn put_evals(&self, data: &[PositionDatum]) {
        if !data.is_empty() {
            self.with("writing evals", |db| db.put_position_data(EVAL, data));
        }
    }

    /// The lines kept for positions `hashes` by every author, installed
    /// here or not: each with its author.
    pub fn get_evals(&self, hashes: &[u64]) -> Vec<(String, u64, StoredEval)> {
        let found =
            self.with("reading evals", |db| db.position_data_by_all(EVAL, hashes)).unwrap_or_default();
        found.into_iter().filter_map(|d| Some((d.author, d.hash, StoredEval::decode(&d.payload)?))).collect()
    }

    /// The app's engines (their ids in the engine list) and their authors.
    pub fn engine_authors(&self) -> HashMap<String, String> {
        self.authors().clone()
    }

    /// A library in memory, for tests.
    #[cfg(test)]
    pub fn in_memory() -> Library {
        Library::with_db(Some(Database::open_in_memory().expect("an in-memory database")), None)
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn db(&self) -> MutexGuard<'_, Option<Database>> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn with<T>(&self, what: &str, f: impl FnOnce(&mut Database) -> howdah_db::Result<T>) -> Option<T> {
        let mut db = self.db();
        let db = db.as_mut()?;
        match f(db) {
            Ok(v) => Some(v),
            Err(e) => {
                eprintln!("game database, {what}: {e}");
                None
            }
        }
    }

    /// [`Library::with`] for the game list's commands, whose errors go to
    /// the user.
    fn try_with<T>(&self, f: impl FnOnce(&mut Database) -> howdah_db::Result<T>) -> Result<T, ApiError> {
        let mut db = self.db();
        let db = db.as_mut().ok_or_else(|| ApiError::state("there's no game database"))?;
        f(db).map_err(|e| ApiError::state(format!("game database: {e}")))
    }

    /// Writes what `spec` chooses to a new database file at `path`.
    pub fn export(&self, spec: &LibraryExportSpec, path: &Path) -> Result<LibraryExportView, ApiError> {
        let games = match (&spec.filter, &spec.games) {
            (_, Some(ids)) => howdah_db::Selection::Games(ids.clone()),
            (Some(f), None) => howdah_db::Selection::Filter(Box::new(to_filter(f)?)),
            (None, None) => howdah_db::Selection::None,
        };
        let options = howdah_db::ExportOptions {
            games,
            variations: spec.variations,
            annotations: spec.comments,
            annotation_authors: None,
            times: spec.times,
            chat: spec.chat,
            positions: match spec.evals.as_str() {
                "none" => howdah_db::PositionScope::None,
                "games" => howdah_db::PositionScope::Games,
                "all" => howdah_db::PositionScope::All,
                e => return Err(ApiError::state(format!("no eval choice {e:?}"))),
            },
            position_authors: spec.engines.clone(),
            author: spec.author.trim().to_string(),
        };
        let report = self.try_with(|db| db.export(path, &options))?;
        Ok(LibraryExportView {
            path: path.display().to_string(),
            games: report.games,
            annotations: report.annotations,
            evals: report.position_data,
        })
    }

    /// Imports a file: a Howdah game database (one exported or shared),
    /// or a record file of one or more games. The file is left as it is.
    /// Also returns the games here the import joined into, as they are
    /// right after it, for the boards showing them ([`Session::join_stored`]).
    /// `earlier` says what to do with lines a game here already has from
    /// the file's source (an earlier analysis by the same engine); with
    /// [`EarlierLines::Ask`] nothing is imported if there are any, and
    /// the view lists them (`undecided`).
    pub fn import(
        &self,
        path: &Path,
        earlier: EarlierLines,
    ) -> Result<(LibraryImportView, Vec<(i64, GameRecord)>), ApiError> {
        let name =
            path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let mut head = [0u8; 16];
        let read = std::fs::File::open(path)
            .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
            .map_err(|e| ApiError::state(format!("{name}: {e}")))?;
        let (kind, records, (report, joined)) = if read == 16 && &head == b"SQLite format 3\0" {
            (
                "database",
                None,
                self.try_with(|db| {
                    let report = db.import_file_with(path, &name, earlier)?;
                    joined(db, report)
                })?,
            )
        } else if looks_like_json(&head[..read]) {
            let (record, author, data) = read_analysis_file(path, &name)?;
            (
                "analysis",
                Some(1),
                self.try_with(|db| {
                    let report = put_analysis(db, &record, &author, &data)?;
                    joined(db, report)
                })?,
            )
        } else {
            let size = std::fs::metadata(path).map_err(|e| ApiError::state(format!("{name}: {e}")))?.len();
            if size > MAX_RECORD_FILE {
                return Err(ApiError::state(format!("{name} is too large for a record file")));
            }
            let text = std::fs::read(path).map_err(|e| ApiError::state(format!("{name}: {e}")))?;
            let text = String::from_utf8_lossy(&text);
            let games =
                GameRecord::parse_all(&text).map_err(|e| ApiError::illegal(format!("{name}: {e}")))?;
            if games.is_empty() {
                return Err(ApiError::illegal(format!("{name} holds no games")));
            }
            let n = games.len() as u32;
            (
                "records",
                Some(n),
                self.try_with(|db| {
                    let report = db.import_records_with(&games, &name, earlier)?;
                    joined(db, report)
                })?,
            )
        };
        Ok((self.import_view(kind, name, records, &report)?, joined))
    }

    /// Imports an analysis file's text (one fetched from a link, `name`),
    /// keeping lines the game here has from the file's source. Says what
    /// it did, the games joined (as [`Library::import`] does), the game
    /// here the file's game is, its source, and whether its run goes on.
    pub fn import_analysis_text(&self, text: &str, name: &str) -> Result<AnalysisImport, ApiError> {
        let (record, author, data, progress) = read_analysis_text(text, name)?;
        let (report, joined) = self.try_with(|db| {
            let report = put_analysis(db, &record, &author, &data)?;
            joined(db, report)
        })?;
        let game =
            report.first_game.ok_or_else(|| ApiError::state(format!("{name}: its game wasn't kept")))?;
        Ok(AnalysisImport {
            view: self.import_view("analysis", name.into(), Some(1), &report)?,
            joined,
            game,
            source: author,
            progress,
        })
    }

    /// What an import did, for the app.
    fn import_view(
        &self,
        kind: &str,
        name: String,
        records: Option<u32>,
        report: &howdah_db::MergeReport,
    ) -> Result<LibraryImportView, ApiError> {
        let earlier_view = self.try_with(|db| {
            report
                .earlier
                .iter()
                .map(|e| {
                    let g = db.load_header(e.game)?;
                    let name = |i: usize| g.players[i].name.clone().unwrap_or_else(|| "?".into());
                    Ok(EarlierLinesView {
                        game: e.game,
                        title: format!("{} v {}", name(0), name(1)),
                        source: e.source.clone(),
                        moves: e.moves,
                    })
                })
                .collect::<howdah_db::Result<Vec<_>>>()
        })?;
        Ok(LibraryImportView {
            kind: kind.into(),
            name,
            records,
            games_added: report.games_added,
            games_filled: report.games_filled,
            games_kept: report.games_kept,
            moves_added: report.nodes_added,
            annotations_added: report.annotations_added,
            annotation_conflicts: report.annotation_conflicts,
            evals_added: report.position_data_added,
            evals_replaced: report.position_data_replaced,
            undecided: report.undecided,
            earlier: earlier_view,
            lines_removed: report.lines_removed,
        })
    }

    /// Where the database's contents came from: this computer first, then
    /// every source something is left from.
    pub fn sources(&self) -> Result<Vec<LibrarySourceView>, ApiError> {
        let origins = self.try_with(|db| db.origins())?;
        Ok(origins
            .into_iter()
            .filter(|o| o.own || o.games + o.annotations + o.position_data > 0)
            .map(|o| LibrarySourceView {
                id: o.id,
                name: o.name,
                own: o.own,
                added_at: o.added_at,
                games: o.games,
                annotations: o.annotations,
                evals: o.position_data,
            })
            .collect())
    }

    /// Takes out what came from source `id`.
    pub fn remove_source(&self, id: i64) -> Result<LibraryRemoveView, ApiError> {
        if id == 1 {
            return Err(ApiError::state("this computer's own games can't be removed as a source"));
        }
        // Without the archive, nothing is installed: the Game database panel offers
        // it again, and updates by themselves stop.
        let r = self.try_with(|db| {
            let archive = db.is_archive_origin(id)?;
            let r = db.remove_origin(id)?;
            if archive {
                crate::base::forget(db)?;
            }
            Ok(r)
        })?;
        Ok(LibraryRemoveView {
            games: r.games,
            games_kept: r.games_kept,
            annotations: r.annotations,
            moves: r.moves,
            evals: r.position_data,
        })
    }

    /// The engines with evals here, most evals first.
    pub fn eval_engines(&self) -> Result<Vec<LibraryEngineView>, ApiError> {
        let authors = self.try_with(|db| db.position_authors(EVAL))?;
        Ok(authors.into_iter().map(|(author, evals)| LibraryEngineView { author, evals }).collect())
    }

    /// A page of the game list.
    pub fn page(&self, filter: &LibraryFilter, offset: u32, limit: u32) -> Result<LibraryPageView, ApiError> {
        if self.db().is_none() {
            return Ok(LibraryPageView { games: Vec::new(), total: 0, available: false });
        }
        let filter = to_filter(filter)?;
        let page = self.try_with(|db| db.search(&filter, offset.into(), limit.into()))?;
        let letter = |c: Option<char>| c.map(String::from);
        Ok(LibraryPageView {
            games: page
                .games
                .into_iter()
                .map(|g| LibraryGameView {
                    id: g.id,
                    arimaa_id: g.arimaa_id,
                    gold: g.gold,
                    silver: g.silver,
                    gold_rating: g.gold_rating,
                    silver_rating: g.silver_rating,
                    date: g.date,
                    event: g.event,
                    time_control: g.time_control,
                    rated: g.rated,
                    postal: g.postal,
                    winner: letter(g.winner),
                    termination: letter(g.termination),
                    plies: g.plies,
                    header_only: g.header_only,
                    set_position: g.set_position,
                    variations: g.variations,
                    position_ply: g.position_ply,
                })
                .collect(),
            total: page.total,
            available: true,
        })
    }

    /// The setup explorer: the games `filter` lets through grouped by
    /// gold's setup, silver's (`level` `silver`), or silver's replies to
    /// gold setup `gold` (`replies`), the `limit` most played; gold's and
    /// silver's also rabbits first (`group`).
    pub fn setups(
        &self,
        filter: &LibraryFilter,
        level: &str,
        gold: Option<&str>,
        group: &SetupGroupSpec,
        limit: usize,
    ) -> Result<SetupStatsView, ApiError> {
        if self.db().is_none() {
            return Ok(SetupStatsView { rows: Vec::new(), games: 0, setups: 0, available: false });
        }
        let level = match (level, gold) {
            ("gold", _) => SetupLevel::Gold,
            ("silver", _) => SetupLevel::Silver,
            ("replies", Some(g)) => SetupLevel::Replies(g.to_string()),
            _ => return Err(ApiError::state(format!("no setup level {level:?}"))),
        };
        let grouping = SetupGrouping {
            by: match group.by.as_deref() {
                None | Some("setup") => GroupBy::Setup,
                Some("rabbits") => GroupBy::Rabbits,
                Some("majors") => GroupBy::Majors,
                Some(other) => return Err(ApiError::state(format!("no setup grouping {other:?}"))),
            },
            within: match group.within.as_deref().filter(|w| !w.is_empty()) {
                None => None,
                Some(w) => Some(
                    SetupPattern::parse(w)
                        .ok_or_else(|| ApiError::state(format!("{w:?} isn't a setup pattern")))?,
                ),
            },
        };
        let filter = to_filter(filter)?;
        let stats = self.try_with(|db| db.setup_groups(&filter, &level, &grouping, limit))?;
        Ok(SetupStatsView {
            rows: stats
                .rows
                .into_iter()
                .map(|r| SetupStatView {
                    setup: r.setup,
                    games: r.games,
                    gold_wins: r.gold_wins,
                    silver_wins: r.silver_wins,
                    rated_games: r.rated_games,
                    rated_gold_wins: r.rated_gold_wins,
                    expected_gold_wins: r.expected_gold_wins,
                    rating: r.rating,
                    last_date: r.last_date,
                })
                .collect(),
            games: stats.games,
            setups: stats.setups,
            available: true,
        })
    }

    /// The setup explorer's move tree: the games `filter` lets through
    /// after gold setup `gold`, silver's reply `reply` (keys as
    /// `setups` gives them) and `moves`, each game or its mirror image
    /// (moves seen as the keys have it), and the `limit` most played
    /// moves next.
    pub fn line(
        &self,
        filter: &LibraryFilter,
        gold: &str,
        reply: &str,
        moves: &[String],
        limit: usize,
    ) -> Result<ExplorerView, ApiError> {
        let position = howdah_db::line_position(gold, reply, moves).map_err(ApiError::illegal)?;
        let mut view = self.explore_query(filter, NodeId(0), position, 2 + moves.len(), None, true, limit)?;
        view.position_match = "mirrored".into();
        Ok(view)
    }

    /// The move tree at `position` (a board's node `node`, at absolute
    /// ply `ply`) over the games `filter` lets through (its own position
    /// is replaced): the `limit` most played moves next.
    pub fn explore(
        &self,
        filter: &LibraryFilter,
        node: NodeId,
        position: Position,
        ply: usize,
        exclude: Option<i64>,
        limit: usize,
    ) -> Result<ExplorerView, ApiError> {
        self.explore_query(filter, node, position, ply, exclude, false, limit)
    }

    #[allow(clippy::too_many_arguments)]
    fn explore_query(
        &self,
        filter: &LibraryFilter,
        node: NodeId,
        position: Position,
        ply: usize,
        exclude: Option<i64>,
        mirrored: bool,
        limit: usize,
    ) -> Result<ExplorerView, ApiError> {
        let spec = PositionSpec {
            short: position.to_short_string(),
            side_to_move: position.side_to_move(),
            move_number: (ply / 2 + 1) as u32,
        };
        let mut view = ExplorerView {
            node,
            position: spec,
            position_match: "exact".into(),
            exclude,
            games: ResultsView::default(),
            moves: Vec::new(),
            distinct: 0,
            available: false,
        };
        if self.db().is_none() {
            return Ok(view);
        }
        let mut filter = to_filter(&LibraryFilter { position: None, exclude, ..filter.clone() })?;
        filter.position =
            Some(if mirrored { PositionQuery::mirrored(position) } else { PositionQuery::exact(position) });
        let tree = self.try_with(|db| db.explore(&filter, limit))?;
        view.games = results_view(tree.games);
        view.moves = tree
            .moves
            .into_iter()
            .map(|m| ExplorerMoveView { notation: m.notation, tally: results_view(m.tally) })
            .collect();
        view.distinct = tree.distinct;
        view.available = true;
        Ok(view)
    }

    /// Game `id` as a record, or its arimaa.com id when only its header
    /// is here.
    pub fn record(&self, id: i64) -> Result<Result<GameRecord, String>, ApiError> {
        self.try_with(|db| {
            let game = db.load(id)?;
            Ok(match (&game.tree, &game.source) {
                (None, Some(s)) if s.source == ARIMAA_COM => Err(s.id.clone()),
                _ => Ok(game.to_record()),
            })
        })
    }

    pub fn delete(&self, id: i64) -> Result<(), ApiError> {
        self.try_with(|db| db.delete(id))
    }

    /// The arimaa.com players' ratings before their newest game here,
    /// with its time, by player id; `None` unless the database has the
    /// whole archive (the base, or archive files imported), since a few
    /// games fetched one by one would give ratings of any age.
    pub fn arimaa_player_ratings(&self, ids: &[&str]) -> Option<HashMap<String, (i64, Option<i64>)>> {
        self.with("reading ratings", |db| {
            if db.meta(crate::base::BASE_AT)?.is_none() && !db.has_imported_archive()? {
                return Ok(None);
            }
            db.latest_ratings(ARIMAA_COM, ids).map(Some)
        })
        .flatten()
    }

    /// The arimaa.com player who goes by `name` here, as their player id
    /// and their name as last seen (`Database::site_player_named`).
    pub fn arimaa_player_named(&self, name: &str) -> Option<(String, String)> {
        self.with("finding a player", |db| db.site_player_named(ARIMAA_COM, name)).flatten()
    }

    /// Gold's and silver's ratings before the arimaa.com games with these
    /// permanent ids, for those here with a rating.
    pub fn arimaa_ratings(&self, gids: &[&str]) -> HashMap<String, [Option<i64>; 2]> {
        self.with("reading ratings", |db| db.source_ratings(ARIMAA_COM, gids)).unwrap_or_default()
    }

    /// Finished arimaa.com game `gid` (its permanent id) as a record, if
    /// it's here with its moves, and its id here.
    pub fn arimaa_game(&self, gid: &str) -> Option<(i64, GameRecord)> {
        self.with("reading a game", |db| {
            let Some(id) = db.find_source(ARIMAA_COM, gid)? else { return Ok(None) };
            if !db.has_moves(id)? {
                return Ok(None);
            }
            Ok(Some((id, db.load(id)?.to_record())))
        })
        .flatten()
    }

    /// Keeps a game fetched from arimaa.com (a record with its `GameId`)
    /// and returns its id here. The user's analysis of it, if it's here
    /// already with the same moves, stays.
    pub fn keep_fetched(&self, record: &GameRecord) -> Option<i64> {
        self.with("keeping a fetched game", |db| {
            let mut game = GameData::from_record(record);
            if let Some(id) =
                game.source.as_ref().map(|s| db.find_source(&s.source, &s.id)).transpose()?.flatten()
            {
                let mut stored = db.load_header(id)?;
                stored.merge_record(record);
                game = stored;
            }
            game.fetched_at = Some(howdah_now());
            db.save_as(&game, SaveMode::Source)
        })
    }

    /// Saves a session's game over game `id` (or as a new game), returning
    /// its id.
    pub fn save(&self, id: Option<i64>, record: &GameRecord) -> Option<i64> {
        self.with("saving a game", |db| db.save_record(id, record))
    }
}

fn results_view(t: Tally) -> ResultsView {
    ResultsView {
        games: t.games,
        gold_wins: t.gold_wins,
        silver_wins: t.silver_wins,
        rated_games: t.rated_games,
        rated_gold_wins: t.rated_gold_wins,
        expected_gold_wins: t.expected_gold_wins,
        rating: t.rating,
        last_date: t.last_date,
        ended: t.ended,
    }
}

fn to_filter(f: &LibraryFilter) -> Result<Filter, ApiError> {
    let text = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let position = match &f.position {
        Some(p) => {
            let position = Position::from_short_string(p.side_to_move, &p.short)
                .map_err(|e| ApiError::illegal(format!("the position: {e}")))?;
            Some(match f.position_match.as_deref() {
                None | Some("exact") => PositionQuery::exact(position),
                Some("pieces") => {
                    let choices =
                        f.position_choices.iter().flatten().map(|c| match Allowed::from_letters(&c.pieces) {
                            Some(a) => Ok((c.square, a)),
                            None => Err(ApiError::illegal(format!("no pieces {:?}", c.pieces))),
                        });
                    PositionQuery::pieces_or(position, choices.collect::<Result<_, _>>()?)
                }
                Some("mirrored") => PositionQuery::mirrored(position),
                Some(m) => return Err(ApiError::state(format!("no position match {m:?}"))),
            })
        }
        None => None,
    };
    Ok(Filter {
        player: text(&f.player),
        opponent: text(&f.opponent),
        side: f.side.map(Color::letter),
        from: f.from,
        to: f.to,
        origin: match f.origin.as_deref() {
            Some("arimaa") => Some(Origin::ArimaaCom),
            Some("local") => Some(Origin::Local),
            _ => None,
        },
        rated: f.rated,
        outcome: match f.outcome.as_deref() {
            Some("won") => Some(Outcome::Won),
            Some("lost") => Some(Outcome::Lost),
            _ => None,
        },
        termination: f.termination.as_deref().and_then(|t| t.chars().next()),
        gold_setup: text(&f.gold_setup),
        silver_setup: text(&f.silver_setup),
        setups_as_placed: f.setups_as_placed.unwrap_or(false),
        setups_either_color: f.setups_either_color.unwrap_or(false),
        position,
        exclude: f.exclude,
        from_db: f.from_db,
    })
}

/// The largest record file imported (a text file of games).
const MAX_RECORD_FILE: u64 = 256 << 20;

/// An analysis file's game, its source's author, and its lines as
/// position data on the game's main line (a line past its end is
/// refused).
/// The games here an import joined into, by id, as they are after it.
pub type JoinedGames = Vec<(i64, GameRecord)>;

/// An analysis file's text, imported ([`Library::import_analysis_text`]).
pub struct AnalysisImport {
    pub view: LibraryImportView,
    pub joined: JoinedGames,
    /// The game here the file's game is.
    pub game: i64,
    /// The file's source.
    pub source: String,
    pub progress: crate::analysis_file::RunProgress,
}

/// A merge's report with the games here it joined into, as they are
/// right after it: read under the same lock as the import, before any
/// board's save can write its older copy over a joined game.
fn joined(
    db: &mut Database,
    report: howdah_db::MergeReport,
) -> howdah_db::Result<(howdah_db::MergeReport, Vec<(i64, GameRecord)>)> {
    let games = report
        .games_joined
        .iter()
        .map(|&id| Ok((id, db.load(id)?.to_record())))
        .collect::<howdah_db::Result<_>>()?;
    Ok((report, games))
}

/// Puts an analysis file's game and lines in the database, under one
/// origin for its source.
fn put_analysis(
    db: &mut Database,
    record: &GameRecord,
    author: &str,
    data: &[PositionDatum],
) -> howdah_db::Result<howdah_db::MergeReport> {
    db.import_analysis(record, author, &format!("{author} analysis"), EVAL, data)
}

fn read_analysis_file(path: &Path, name: &str) -> Result<(GameRecord, String, Vec<PositionDatum>), ApiError> {
    let size = std::fs::metadata(path).map_err(|e| ApiError::state(format!("{name}: {e}")))?.len();
    if size > MAX_RECORD_FILE {
        return Err(ApiError::state(format!("{name} is too large for an analysis file")));
    }
    let text = std::fs::read_to_string(path).map_err(|e| ApiError::state(format!("{name}: {e}")))?;
    read_analysis_text(&text, name).map(|(record, author, data, _)| (record, author, data))
}

type AnalysisText = (GameRecord, String, Vec<PositionDatum>, crate::analysis_file::RunProgress);

fn read_analysis_text(text: &str, name: &str) -> Result<AnalysisText, ApiError> {
    let file = AnalysisFile::parse(text).map_err(|e| ApiError::illegal(format!("{name}: {e}")))?;
    let record =
        GameRecord::parse(&file.game).map_err(|e| ApiError::illegal(format!("{name}: its game: {e}")))?;
    let main = record.tree.main_line();
    let mut data = Vec::new();
    for line in &file.lines {
        let Some(&node) = main.get(line.ply) else {
            return Err(ApiError::illegal(format!(
                "{name}: a line at ply {}, past the game's end ({})",
                line.ply,
                main.len() - 1
            )));
        };
        data.push(PositionDatum {
            hash: record.tree[node].position().hash(),
            author: file.source.author.clone(),
            payload: line.to_stored().encode(),
        });
    }
    if data.is_empty() {
        return Err(ApiError::illegal(format!("{name} holds no lines")));
    }
    let progress = file.progress();
    Ok((record, file.source.author, data, progress))
}

fn open_at(path: &Path) -> howdah_db::Result<Database> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut db = Database::open(path)?;
    // Archive updates installed before they shared one origin each made
    // their own source.
    if let Err(e) = db.collapse_archive() {
        eprintln!("game database {}: joining the archive's sources: {e}", path.display());
    }
    Ok(db)
}

fn howdah_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// What a session last saved: the session's generation and the record.
pub type Saved = Option<(u64, GameRecord)>;

fn lock(m: &Mutex<Session>) -> MutexGuard<'_, Session> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Saves `session`'s game if it changed since `saved` and links the
/// session to the saved game, writes the analysis found since last time,
/// and brings in what the database has on positions not looked up yet.
/// Returns whether that changed what the session shows.
pub fn save_session(library: &Library, session: &Mutex<Session>, saved: &Mutex<Saved>) -> bool {
    save_game(library, session, saved);
    sync_evals(library, session)
}

fn save_game(library: &Library, session: &Mutex<Session>, saved: &Mutex<Saved>) {
    let (record, generation, id) = {
        let s = lock(session);
        match s.saveable() {
            Some(r) => (r, s.generation(), s.db_id()),
            None => return,
        }
    };
    let mut saved = saved.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((g, r)) = saved.as_ref()
        && *g == generation
        && *r == record
        && id.is_some()
    {
        return;
    }
    let Some(new_id) = library.save(id, &record) else { return };
    {
        let mut s = lock(session);
        if s.generation() == generation {
            s.set_db_id(Some(new_id));
        }
    }
    *saved = Some((generation, record));
}

/// Writes new analysis and reads stored analysis for new positions.
fn sync_evals(library: &Library, session: &Mutex<Session>) -> bool {
    if !library.is_open() {
        return false;
    }
    let known = library.engine_authors();
    let (authors, unsaved, lookups, generation, learned) = {
        let mut s = lock(session);
        let learned = s.know_engine_authors(&known);
        (s.engine_authors().clone(), s.take_unsaved_evals(), s.take_eval_lookups(), s.generation(), learned)
    };
    library.learn_authors(&authors);
    let writes: Vec<PositionDatum> = unsaved
        .into_iter()
        .map(|(author, hash, line)| PositionDatum {
            hash,
            author,
            payload: StoredEval::from_line(&line).encode(),
        })
        .collect();
    library.put_evals(&writes);
    if lookups.is_empty() {
        return learned;
    }
    let hashes: Vec<u64> = lookups.iter().map(|&(_, h)| h).collect();
    let found = library.get_evals(&hashes);
    if found.is_empty() {
        return learned;
    }
    let mut s = lock(session);
    if s.generation() != generation {
        return learned;
    }
    let mut changed = learned;
    for (author, hash, stored) in found {
        for &(node, _) in lookups.iter().filter(|&&(_, h)| h == hash) {
            changed |= s.merge_stored_eval(&author, node, &stored);
        }
    }
    changed
}

/// The author an engine's evals are kept under: its `id name` (else the
/// name it has in the engine list) and its version (`id version`, else
/// the release it was installed from), so each version's evals are its
/// own.
pub fn engine_author(id_name: Option<&str>, id_version: Option<&str>, listed: &str) -> String {
    let name = id_name.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(listed.trim());
    match id_version.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) if !name.contains(v) => format!("{name} {v}"),
        _ => name.to_string(),
    }
}

/// An engine's line as kept in the database (kind `eval`), as compact JSON
/// with its fields in a fixed order, so the same line is always the same
/// bytes. The PV is the turns in notation, checked again when read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredEval {
    /// The format's version.
    pub v: u32,
    pub depth: Option<String>,
    pub eval: Option<StoredScore>,
    pub nodes: Option<u64>,
    pub pv: Vec<String>,
    #[serde(rename = "timeMs")]
    pub time_ms: Option<u64>,
    /// Left out when unknown, so lines without it keep their bytes.
    #[serde(rename = "runnerUpLead", default, skip_serializing_if = "Option::is_none")]
    pub runner_up_lead: Option<u64>,
}

/// A score from gold's side: centi-rabbits (`cr`, with gold's chance of
/// winning in tenths of a percent when the engine gave one), or a proven
/// win (`win`: `g` or `s`, with the winner's turns to it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StoredScore {
    CentiRabbits { cr: i32, chance: Option<u16> },
    Decided { win: char, turns: Option<u32> },
}

impl StoredEval {
    pub fn from_line(line: &AnalysisLine) -> StoredEval {
        StoredEval {
            v: 1,
            depth: line.depth.clone(),
            eval: line.eval.map(|e| match e {
                Eval::CentiRabbits { value, chance } => StoredScore::CentiRabbits { cr: value, chance },
                Eval::Decided { winner, turns } => StoredScore::Decided { win: winner.letter(), turns },
            }),
            nodes: line.nodes,
            pv: line.pv.iter().map(|t| t.notation.clone()).collect(),
            time_ms: line.time_ms,
            runner_up_lead: line.runner_up_lead,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("plain data")
    }

    pub fn decode(bytes: &[u8]) -> Option<StoredEval> {
        serde_json::from_slice::<StoredEval>(bytes).ok().filter(|e| e.v == 1)
    }

    /// The line at `node`, with `pv` as checked from there.
    pub fn line(&self, node: NodeId, pv: Vec<PvTurn>) -> AnalysisLine {
        AnalysisLine {
            node,
            depth: self.depth.clone(),
            eval: self.eval.as_ref().and_then(|e| match *e {
                StoredScore::CentiRabbits { cr, chance } => Some(Eval::CentiRabbits { value: cr, chance }),
                StoredScore::Decided { win, turns } => {
                    Color::from_letter(win).map(|winner| Eval::Decided { winner, turns })
                }
            }),
            pv,
            nodes: self.nodes,
            time_ms: self.time_ms,
            runner_up_lead: self.runner_up_lead,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_the_archive_forgets_it_was_installed() {
        let dir = std::env::temp_dir().join(format!("howdah-forget-archive-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pack = dir.join("pack.db");
        let _ = std::fs::remove_file(&pack);
        let mut other = howdah_db::Database::open_in_memory().unwrap();
        let mut game = GameData::new();
        game.source = Some(howdah_db::SourceKey::arimaa_com("5"));
        game.gid = howdah_db::gid_for(game.source.as_ref().unwrap());
        other.save(&game).unwrap();
        other.connection().execute("VACUUM INTO ?1", [pack.to_string_lossy()]).unwrap();

        let library = Library::in_memory();
        library.with("merge", |db| db.merge_archive(&pack)).unwrap();
        library.with("mark", |db| db.set_meta(crate::base::BASE_AT, "1")).unwrap();
        let sources = library.sources().unwrap();
        let archive = sources.iter().find(|s| !s.own).unwrap();
        library.remove_source(archive.id).unwrap();
        assert_eq!(library.meta(crate::base::BASE_AT), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn player_ratings_only_with_the_archive() {
        let library = Library::in_memory();
        let mut game = GameData::new();
        game.source = Some(howdah_db::SourceKey::arimaa_com("5"));
        game.gid = howdah_db::gid_for(game.source.as_ref().unwrap());
        game.tree = None;
        game.players[0] = howdah_db::PlayerInfo {
            name: Some("alice".into()),
            site_id: Some("7".into()),
            rating: Some(1500),
            ..Default::default()
        };
        library.with("save", |db| db.save(&game)).unwrap();
        // A game viewed on its own says little about alice's rating now.
        assert_eq!(library.arimaa_player_ratings(&["7"]), None);
        library.with("mark", |db| db.set_meta(crate::base::BASE_AT, "1")).unwrap();
        let found = library.arimaa_player_ratings(&["7", "8"]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found["7"], (1500, None));
    }

    #[test]
    fn saves_a_session_once_per_change() {
        let library = Library::in_memory();
        let session = Mutex::new(Session::new());
        let saved = Mutex::new(None);
        save_session(&library, &session, &saved);
        assert_eq!(session.lock().unwrap().db_id(), None, "an empty board isn't saved");

        let record = GameRecord::parse(
            "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
             1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n2g Ed2n\n",
        )
        .unwrap();
        session.lock().unwrap().load_record(record);
        save_session(&library, &session, &saved);
        let id = session.lock().unwrap().db_id().expect("saved");
        save_session(&library, &session, &saved);
        assert_eq!(library.with("count", |db| db.game_count()), Some(1));

        // Another game loaded is another game saved.
        let mut other = session.lock().unwrap().saveable().unwrap();
        let end = *other.tree.main_line().last().unwrap();
        other.tree.add_notation(end, "ed7s").unwrap();
        session.lock().unwrap().load_record(other);
        assert_eq!(session.lock().unwrap().db_id(), None);
        save_session(&library, &session, &saved);
        assert_ne!(session.lock().unwrap().db_id(), Some(id));
        assert_eq!(library.with("count", |db| db.game_count()), Some(2));
    }

    #[test]
    fn the_explorer_leaves_out_the_boards_own_game() {
        let library = Library::in_memory();
        let record = |moves: &str| {
            GameRecord::parse(&format!(
                "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
                 1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n{moves}"
            ))
            .unwrap()
        };
        library.save(None, &record("2g Ed2n\n"));
        library.save(None, &record("2g Me2n\n"));
        let mine = library.save(None, &record("2g Ed2n\n2s ed7s\n")).unwrap();
        let session = Mutex::new(Session::new());
        session.lock().unwrap().load_record(record(""));
        let (node, position, ply) = session.lock().unwrap().explorer_position().unwrap();
        assert_eq!(ply, 2);
        let all = library.explore(&LibraryFilter::default(), node, position.clone(), ply, None, 10).unwrap();
        assert_eq!((all.games.games, all.distinct), (3, 2));
        assert_eq!((all.moves[0].notation.as_str(), all.moves[0].tally.games), ("Ed2n", 2));
        let others = library.explore(&LibraryFilter::default(), node, position, ply, Some(mine), 10).unwrap();
        assert_eq!(others.games.games, 2);
        // The game list over the same position.
        let filter =
            LibraryFilter { position: Some(others.position), exclude: Some(mine), ..Default::default() };
        let page = library.page(&filter, 0, 10).unwrap();
        assert_eq!(page.total, 2);
        assert!(page.games.iter().all(|g| g.position_ply == Some(2)));
    }

    #[test]
    fn authors_name_the_version() {
        assert_eq!(engine_author(Some("OpFor"), Some("2026.10.6"), "OpFor (mine)"), "OpFor 2026.10.6");
        assert_eq!(engine_author(Some("bot_Sharp 2026"), Some("2026"), "Sharp"), "bot_Sharp 2026");
        assert_eq!(engine_author(None, None, "My engine"), "My engine");
    }

    #[test]
    fn an_analysis_file_carries_a_sources_lines_to_another_database() {
        let record = "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
                      1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n2g Ed2n\n";
        let session_on = |library: &Library| {
            let session = Mutex::new(Session::new());
            session.lock().unwrap().load_record(GameRecord::parse(record).unwrap());
            assert!(save_session(library, &session, &Mutex::new(None)));
            session
        };
        let line = |cr, nodes| StoredEval {
            v: 1,
            depth: Some("10".into()),
            eval: Some(StoredScore::CentiRabbits { cr, chance: Some(600) }),
            nodes: Some(nodes),
            pv: vec!["ed7s".into(), "Ed3n".into()],
            time_ms: Some(1000),
            runner_up_lead: None,
        };
        let author = "Clew 1.0 r009";
        let hashes = {
            let tree = GameRecord::parse(record).unwrap().tree;
            tree.main_line().iter().map(|&n| tree[n].position().hash()).collect::<Vec<_>>()
        };
        let a = Library::in_memory();
        a.put_evals(&[
            PositionDatum { hash: hashes[2], author: author.into(), payload: line(30, 5000).encode() },
            PositionDatum { hash: hashes[3], author: author.into(), payload: line(40, 5000).encode() },
        ]);
        let session = session_on(&a);
        let file = {
            let mut s = session.lock().unwrap();
            s.set_preferred_source(Some(author.into()), None);
            s.export_analysis().unwrap()
        };
        assert_eq!(file.source.author, author);
        assert_eq!(file.lines.iter().map(|l| l.ply).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(file.lines[1].pv, ["ed7s", "Ed3n"]);
        assert!(file.game.contains("2g Ed2n"));

        let dir = std::env::temp_dir().join(format!("howdah-analysis-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game.json");
        std::fs::write(&path, file.to_json()).unwrap();
        let b = Library::in_memory();
        let (view, _) = b.import(&path, EarlierLines::Keep).unwrap();
        assert_eq!((view.kind.as_str(), view.games_added, view.evals_added), ("analysis", 1, 2));
        // The same file's text (from a chat link) says which game it became,
        // the one already here, and its source.
        let imported = b.import_analysis_text(&file.to_json(), "link").unwrap();
        let (view, game, source) = (imported.view, imported.game, imported.source);
        assert_eq!((view.games_added, view.games_kept), (0, 1));
        assert!(!imported.progress.more);
        assert_eq!(source, author);
        assert!(b.try_with(|db| db.load(game)).unwrap().to_record().to_record().contains("2g Ed2n"));
        let c = Library::in_memory();
        c.try_with(|db| db.save(&GameData::from_record(&GameRecord::parse(record).unwrap()))).unwrap();
        let imported = c.import_analysis_text(&file.to_json(), "link").unwrap();
        let (view, game_c) = (imported.view, imported.game);
        assert_eq!(view.evals_added, 2);
        assert!(c.try_with(|db| db.load(game_c)).unwrap().to_record().to_record().contains("2g Ed2n"));
        let session = session_on(&b);
        {
            let mut s = session.lock().unwrap();
            s.set_preferred_source(Some(author.into()), None);
            let shown = s.view().stored_analysis.unwrap();
            assert_eq!(shown.eval, Some(crate::dto::Eval::CentiRabbits { value: 40, chance: Some(600) }));
            assert_eq!(shown.pv.len(), 2);
        }
        // A line replaces one only when it's from more search: more nodes.
        let mut again = file.clone();
        again.lines[0] = crate::analysis_file::FileLine::from_stored(2, line(-5, 500));
        again.lines[1] = crate::analysis_file::FileLine::from_stored(3, line(-9, 9000));
        std::fs::write(&path, again.to_json()).unwrap();
        let (view, _) = b.import(&path, EarlierLines::Keep).unwrap();
        assert_eq!((view.games_added, view.games_kept, view.evals_replaced), (0, 1, 1));
        // A line past the game's end is refused.
        again.lines[0].ply = 9;
        std::fs::write(&path, again.to_json()).unwrap();
        assert!(b.import(&path, EarlierLines::Keep).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_open_board_takes_in_lines_imported_after_it_looked() {
        let library = Library::in_memory();
        let session = Mutex::new(Session::new());
        session.lock().unwrap().load_record(
            GameRecord::parse(
                "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
                 1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n2g Ed2n\n",
            )
            .unwrap(),
        );
        let saved = Mutex::new(None);
        save_session(&library, &session, &saved);
        let hash = {
            let s = session.lock().unwrap();
            let tree = s.saveable().unwrap().tree;
            tree[*tree.main_line().last().unwrap()].position().hash()
        };
        let stored = StoredEval {
            v: 1,
            depth: Some("10".into()),
            eval: Some(StoredScore::CentiRabbits { cr: 40, chance: None }),
            nodes: Some(5000),
            pv: Vec::new(),
            time_ms: Some(1000),
            runner_up_lead: None,
        };
        // An import adds a line for a position the board looked up already.
        library.put_evals(&[PositionDatum { hash, author: "Clew 1.0".into(), payload: stored.encode() }]);
        save_session(&library, &session, &saved);
        let sources = |s: &Mutex<Session>| s.lock().unwrap().view().analysis_sources.len();
        assert_eq!(sources(&session), 0, "looked up once only");
        session.lock().unwrap().look_up_evals_again();
        assert!(save_session(&library, &session, &saved));
        assert_eq!(sources(&session), 1, "the import's line shows");
    }

    #[test]
    fn evals_of_engines_not_installed_show() {
        let library = Library::in_memory();
        let session = Mutex::new(Session::new());
        session.lock().unwrap().load_record(
            GameRecord::parse(
                "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
                 1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n2g Ed2n\n",
            )
            .unwrap(),
        );
        let (node, hash) = {
            let s = session.lock().unwrap();
            let tree = s.saveable().unwrap().tree;
            let n = *tree.main_line().last().unwrap();
            (n, tree[n].position().hash())
        };
        let stored = |cr| StoredEval {
            v: 1,
            depth: Some("10".into()),
            eval: Some(StoredScore::CentiRabbits { cr, chance: None }),
            nodes: None,
            pv: Vec::new(),
            time_ms: Some(1000),
            runner_up_lead: None,
        };
        // Lines from another computer: no engine here has either author.
        library.put_evals(&[
            PositionDatum { hash, author: "Clew 1.0 r009".into(), payload: stored(40).encode() },
            PositionDatum { hash, author: "bot_Sharp 2026".into(), payload: stored(-20).encode() },
        ]);
        assert!(save_session(&library, &session, &Mutex::new(None)));
        let mut s = session.lock().unwrap();
        assert!(s.view().shown_source.is_none(), "neither is chosen");
        assert_eq!(s.view().analysis_sources.len(), 2, "both can be");
        s.set_preferred_source(Some("bot_Sharp 2026".into()), None);
        assert_eq!(s.view().shown_source.as_deref(), Some("bot_Sharp 2026"));
        let shown = s.view().stored_analysis;
        assert_eq!(
            shown.map(|l| (l.node, l.eval)),
            Some((node, Some(crate::dto::Eval::CentiRabbits { value: -20, chance: None })))
        );
        s.set_preferred_source(Some("Clew 1.0 r009".into()), None);
        assert_eq!(
            s.view().stored_analysis.and_then(|l| l.eval),
            Some(crate::dto::Eval::CentiRabbits { value: 40, chance: None })
        );
    }

    #[test]
    fn a_line_for_the_empty_board_alone_is_no_source_of_the_game() {
        let library = Library::in_memory();
        let session = Mutex::new(Session::new());
        session.lock().unwrap().load_record(
            GameRecord::parse(
                "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
                 1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n2g Ed2n\n",
            )
            .unwrap(),
        );
        let (root, last) = {
            let s = session.lock().unwrap();
            let tree = s.saveable().unwrap().tree;
            (
                tree[howdah_arimaa::GameTree::ROOT].position().hash(),
                tree[*tree.main_line().last().unwrap()].position().hash(),
            )
        };
        let stored = StoredEval {
            v: 1,
            depth: Some("10".into()),
            eval: None,
            nodes: None,
            pv: Vec::new(),
            time_ms: Some(1000),
            runner_up_lead: None,
        };
        // Every game starts from the empty board, so a game another engine
        // analysed gives it a line there.
        library.put_evals(&[
            PositionDatum { hash: root, author: "Clew r009".into(), payload: stored.encode() },
            PositionDatum { hash: root, author: "Clew r025".into(), payload: stored.encode() },
            PositionDatum { hash: last, author: "Clew r025".into(), payload: stored.encode() },
        ]);
        assert!(save_session(&library, &session, &Mutex::new(None)));
        let mut s = session.lock().unwrap();
        let sources: Vec<_> = s.view().analysis_sources.into_iter().map(|v| (v.source, v.lines)).collect();
        assert_eq!(sources, vec![("Clew r025".to_string(), 1)]);
        s.set_preferred_source(Some("Clew r009".into()), None);
        assert!(s.view().shown_source.is_none(), "not chosen for the empty board alone");
    }

    #[test]
    fn evals_are_kept_by_position_and_found_from_another_game() {
        use crate::dto::Eval;
        let library = Library::in_memory();
        let game = |extra: &str| {
            GameRecord::parse(&format!(
                "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
                 1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n2g Ed2n\n{extra}"
            ))
            .unwrap()
        };
        let session = Mutex::new(Session::new());
        let saved = Mutex::new(None);
        session.lock().unwrap().load_record(game(""));
        let (node, generation) = {
            let s = session.lock().unwrap();
            (*s.saveable().unwrap().tree.main_line().last().unwrap(), s.generation())
        };
        let line = AnalysisLine {
            node,
            depth: Some("12+".into()),
            eval: Some(Eval::CentiRabbits { value: -35, chance: None }),
            pv: Vec::new(),
            nodes: Some(1000),
            time_ms: Some(5000),
            runner_up_lead: None,
        };
        {
            let mut s = session.lock().unwrap();
            s.store_analysis(generation, "sharp", &line);
            // Nothing is written until the engine's author is known.
            assert!(s.take_unsaved_evals().is_empty());
            s.set_engine_author("sharp", "bot_Sharp 2026".into());
        }
        save_session(&library, &session, &saved);
        assert_eq!(library.authors().get("sharp").map(String::as_str), Some("bot_Sharp 2026"));

        // Another board, another game through the same position: the line
        // comes back, without the engine having run there.
        let other = Mutex::new(Session::new());
        other.lock().unwrap().load_record(game("2s ed7s\n"));
        assert!(save_session(&library, &other, &Mutex::new(None)));
        let s = other.lock().unwrap();
        let tree = s.saveable().unwrap().tree;
        let at = tree.main_line()[3];
        let found = s.stored_analysis(s.generation(), "sharp", at).expect("found by position");
        assert_eq!((found.depth.as_deref(), found.eval, found.time_ms), (Some("12+"), line.eval, Some(5000)));
    }

    #[test]
    fn fetched_games_are_found_again() {
        let library = Library::in_memory();
        let mut record = GameRecord::parse(
            "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Da2 Hb2 Cc2 Ed2 Me2 Hf2 Cg2 Dh2\n\
             1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 da7 hb7 cc7 ed7 me7 hf7 cg7 dh7\n2g Ed2n\n",
        )
        .unwrap();
        record.set_tag("GameId", "93252");
        assert!(library.arimaa_game("93252").is_none());
        let id = library.keep_fetched(&record).unwrap();
        let (found, back) = library.arimaa_game("93252").unwrap();
        assert_eq!(found, id);
        assert_eq!(back.tag("GameId"), Some("93252"));

        // A watched game saved without its id first, then given it,
        // merges into the kept game.
        let mut live = record.clone();
        live.tags.retain(|(n, _)| n != "GameId");
        let own = library.save(None, &live).unwrap();
        assert_ne!(own, id);
        assert_eq!(library.save(Some(own), &record), Some(id));
        assert_eq!(library.with("count", |db| db.game_count()), Some(1));
    }
}
