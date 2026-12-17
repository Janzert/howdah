//! The setup explorer: statistics on the games' setups.
//!
//! A [`Setup`] is one side's setup seen from gold's side of the board:
//! its 16 squares in the order a1, b1, …, h1, a2, …, h2, with silver's
//! ranks 8 and 7 read as 1 and 2, so the same setup has the same key for
//! either color. The board is the same mirrored left to right, so a setup
//! and its mirror image count as one, written with the elephant on files
//! e–h (where it more often is: gold's is on d2 and e2 about equally,
//! silver's more often on e7). Silver's reply to a gold setup is mirrored
//! with gold's, so it keeps its place relative to gold's pieces.
//!
//! [`Database::setup_stats`] groups the games a [`Filter`] lets through
//! by gold's setup, by silver's reply to one gold setup, or by silver's
//! setup alone. The SQL function `howdah_setup(moves, start_ply, which)`
//! gives the same keys inside a query (`which` is `'g'`, `'s'` or `'r'`,
//! the reply), for [`Filter::gold_setup`] and [`Filter::silver_setup`].
//! It's registered on this crate's connections only and is never part of
//! the schema, so other tools can still read and write the file.
//!
//! Setups can also be grouped the way players describe them, rabbits
//! first ([`GroupBy`]): by the rabbits' squares, then by where the
//! elephant, camel and horses stand, then the whole setup. A group is a
//! [`SetupPattern`] (`?` for the squares it leaves open). For this the
//! setup is turned the way its rabbits read ([`Setup::oriented`]), so a
//! rabbit structure and its mirror image are one group even when the
//! elephant stands on different sides; `howdah_setup_like(moves,
//! start_ply, which, pattern)` and the filter's setups take patterns too.

use std::collections::HashMap;

use howdah_arimaa::PieceKind;
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, types::ValueRef};

use crate::codec::FORMAT;
use crate::search::{Filter, conditions};
use crate::{Database, Result};

/// One side's setup, seen from gold's side: a nibble per square (0 for
/// empty, else the piece kind's index plus 1), a1 … h1, a2 … h2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Setup(pub [u8; 16]);

const ELEPHANT: u8 = PieceKind::Elephant as u8 + 1;
const RABBIT: u8 = PieceKind::Rabbit as u8 + 1;

impl Setup {
    /// From a setup's 8 bytes in the move codec (the mover's home squares
    /// in square order).
    fn from_codec(bytes: &[u8], silver: bool) -> Setup {
        let mut n = [0u8; 16];
        for (i, slot) in n.iter_mut().enumerate() {
            *slot = bytes[i / 2] >> (4 * (i % 2)) & 0xF;
        }
        if silver {
            // Silver's squares run a7 … h7, a8 … h8: rank 7 is its front.
            n.rotate_left(8);
        }
        Setup(n)
    }

    /// The setup mirrored left to right.
    pub fn mirror(self) -> Setup {
        let mut n = self.0;
        n[..8].reverse();
        n[8..].reverse();
        Setup(n)
    }

    /// Whether this is the way round the explorer writes a setup: the
    /// elephant on files e–h (or, with no elephant, the smaller of the two).
    fn is_canonical(self) -> bool {
        match self.0.iter().position(|&k| k == ELEPHANT) {
            Some(i) => i % 8 >= 4,
            None => self <= self.mirror(),
        }
    }

    pub fn canonical(self) -> Setup {
        if self.is_canonical() { self } else { self.mirror() }
    }

    /// The setup turned the way its rabbits read: of the rabbits' squares
    /// and their mirror image, the one with rabbits on earlier squares
    /// (a1 first). When the rabbits look the same either way round, the
    /// elephant decides, as in [`Setup::canonical`].
    pub fn oriented(self) -> Setup {
        let rabbits = |s: Setup| s.0.map(|k| k == RABBIT);
        let (here, there) = (rabbits(self), rabbits(self.mirror()));
        if here == there {
            self.canonical()
        } else if here > there {
            self
        } else {
            self.mirror()
        }
    }

    /// The pattern keeping only the squares of the kinds in `keep` (and
    /// empty squares), the others open (`?`).
    pub fn masked(self, keep: &[PieceKind]) -> SetupPattern {
        let keep: u8 = keep.iter().fold(1, |m, k| m | 1 << (*k as u8 + 1));
        SetupPattern(self.0.map(|k| if keep & 1 << k != 0 { 1 << k } else { ANY }))
    }

    /// The setup as 16 letters (`RCDHME`, `.` for an empty square), a1 …
    /// h1 then a2 … h2.
    pub fn key(self) -> String {
        self.0
            .iter()
            .map(|&k| match k {
                0 => '.',
                k => PieceKind::ALL.get(k as usize - 1).map_or('?', |p| p.letter()),
            })
            .collect()
    }

    /// The setup's pieces for `color` (for silver, the key's first row is
    /// rank 8 and its second rank 7).
    pub fn placements(self, color: howdah_arimaa::Color) -> Vec<howdah_arimaa::Placement> {
        let silver = color == howdah_arimaa::Color::Silver;
        self.0
            .iter()
            .enumerate()
            .filter_map(|(i, &k)| {
                let kind = *PieceKind::ALL.get((k as usize).checked_sub(1)?)?;
                let rank = match (silver, i < 8) {
                    (false, true) => 0,
                    (false, false) => 1,
                    (true, true) => 7,
                    (true, false) => 6,
                };
                Some(howdah_arimaa::Placement {
                    piece: howdah_arimaa::Piece::new(color, kind),
                    square: howdah_arimaa::Square::new(rank * 8 + (i % 8) as u8)?,
                })
            })
            .collect()
    }

    /// Reads a [`Setup::key`].
    pub fn parse(key: &str) -> Option<Setup> {
        let mut n = [0u8; 16];
        let mut chars = key.trim().chars();
        for slot in n.iter_mut() {
            let c = chars.next()?.to_ascii_uppercase();
            *slot = if c == '.' { 0 } else { PieceKind::ALL.iter().position(|p| p.letter() == c)? as u8 + 1 };
        }
        chars.next().is_none().then_some(Setup(n))
    }
}

/// Squares a [`SetupPattern`] square allows: bit `k` for nibble `k`
/// (0 empty, else a piece kind's index plus 1). `?` allows any piece.
const ANY: u8 = 0b111_1110;

/// A setup with some squares open: per square, the nibbles it allows.
/// Written as 16 squares in [`Setup::key`]'s order, each a letter, `.`
/// (empty), `?` (any piece) or a set such as `[CD]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SetupPattern(pub [u8; 16]);

impl SetupPattern {
    pub fn parse(text: &str) -> Option<SetupPattern> {
        let mut n = [0u8; 16];
        let mut chars = text.trim().chars();
        let bit = |c: char| -> Option<u8> {
            let c = c.to_ascii_uppercase();
            if c == '.' {
                return Some(1);
            }
            Some(1 << (PieceKind::ALL.iter().position(|p| p.letter() == c)? as u8 + 1))
        };
        for slot in n.iter_mut() {
            *slot = match chars.next()? {
                '?' => ANY,
                '[' => {
                    let mut m = 0;
                    loop {
                        match chars.next()? {
                            ']' => break,
                            c => m |= bit(c)?,
                        }
                    }
                    if m == 0 {
                        return None;
                    }
                    m
                }
                c => bit(c)?,
            };
        }
        chars.next().is_none().then_some(SetupPattern(n))
    }

    /// Whether a text is a pattern with open squares, not a plain key.
    pub fn is_pattern(text: &str) -> bool {
        text.contains(['?', '['])
    }

    pub fn matches(&self, s: Setup) -> bool {
        self.0.iter().zip(s.0).all(|(m, k)| m & 1 << k != 0)
    }

    /// Whether the setup or its mirror image matches.
    pub fn matches_either(&self, s: Setup) -> bool {
        self.matches(s) || self.matches(s.mirror())
    }

    /// The pattern written out (see [`SetupPattern`]).
    pub fn key(&self) -> String {
        let letter = |k: usize| if k == 0 { '.' } else { PieceKind::ALL[k - 1].letter() };
        self.0
            .iter()
            .map(|&m| match m {
                ANY => "?".to_string(),
                m if m.count_ones() == 1 => letter(m.trailing_zeros() as usize).to_string(),
                m => format!("[{}]", (0..7).filter(|k| m & 1 << k != 0).map(letter).collect::<String>()),
            })
            .collect()
    }
}

/// How the explorer groups setups, rabbits first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupBy {
    /// Each setup on its own.
    #[default]
    Setup,
    /// By the rabbits' squares.
    Rabbits,
    /// By the rabbits', elephant's, camel's and horses' squares.
    Majors,
}

impl GroupBy {
    fn group(self, s: Setup) -> SetupPattern {
        match self {
            GroupBy::Setup => SetupPattern(s.0.map(|k| 1 << k)),
            GroupBy::Rabbits => s.masked(&[PieceKind::Rabbit]),
            GroupBy::Majors => {
                s.masked(&[PieceKind::Rabbit, PieceKind::Horse, PieceKind::Camel, PieceKind::Elephant])
            }
        }
    }
}

/// Grouping for [`Database::setup_groups`]: `by`, among the setups
/// matching `within` (a group of an earlier level, as it gave it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupGrouping {
    pub by: GroupBy,
    pub within: Option<SetupPattern>,
}

impl SetupGrouping {
    /// Whether setups are turned by their rabbits rather than their
    /// elephant.
    fn by_rabbits(&self) -> bool {
        self.by != GroupBy::Setup || self.within.is_some()
    }
}

/// Both setups of a game from the setups (not a set position), if it has
/// both.
fn setups(moves: &[u8], start_ply: i64) -> Option<(Setup, Setup)> {
    if start_ply != 0 || moves.len() < 17 || moves[0] != FORMAT {
        return None;
    }
    Some((Setup::from_codec(&moves[1..9], false), Setup::from_codec(&moves[9..17], true)))
}

/// The keys the explorer groups a game by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Keys {
    gold: Setup,
    silver: Setup,
    /// Silver's setup mirrored as gold's was.
    reply: Setup,
}

fn keys(moves: &[u8], start_ply: i64) -> Option<Keys> {
    let (g, s) = setups(moves, start_ply)?;
    let (gold, reply) = if g.is_canonical() { (g, s) } else { (g.mirror(), s.mirror()) };
    Some(Keys { gold, silver: s.canonical(), reply })
}

/// Registers `howdah_setup` on a connection.
pub(crate) fn register(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "howdah_setup",
        3,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let ValueRef::Blob(moves) = ctx.get_raw(0) else { return Ok(None) };
            let start_ply: i64 = ctx.get(1)?;
            let which: String = ctx.get(2)?;
            Ok(keys(moves, start_ply).and_then(|k| match which.as_str() {
                "g" => Some(k.gold.key()),
                "s" => Some(k.silver.key()),
                "r" => Some(k.reply.key()),
                _ => None,
            }))
        },
    )?;
    // Whether a setup matches a pattern: either way round for `g` and
    // `s`, as placed for `r`, and as played (not mirrored to the
    // explorer's way round) for `gx` and `sx`.
    conn.create_scalar_function(
        "howdah_setup_like",
        4,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let ValueRef::Blob(moves) = ctx.get_raw(0) else { return Ok(false) };
            let start_ply: i64 = ctx.get(1)?;
            let which: String = ctx.get(2)?;
            let pattern: String = ctx.get(3)?;
            let Some(p) = SetupPattern::parse(&pattern) else { return Ok(false) };
            if let Some(x) = which.strip_suffix('x') {
                let Some((g, s)) = setups(moves, start_ply) else { return Ok(false) };
                return Ok(match x {
                    "g" => p.matches(g),
                    "s" => p.matches(s),
                    _ => false,
                });
            }
            let Some(k) = keys(moves, start_ply) else { return Ok(false) };
            Ok(match which.as_str() {
                "g" => p.matches_either(k.gold),
                "s" => p.matches_either(k.silver),
                "r" => p.matches(k.reply),
                _ => false,
            })
        },
    )
}

/// What the explorer groups by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupLevel {
    /// Gold's setups.
    Gold,
    /// Silver's replies to one gold setup (a [`Setup::key`]).
    Replies(String),
    /// Silver's setups, whatever gold's was.
    Silver,
}

/// The games with one setup (or pair).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetupStat {
    /// The setup's [`Setup::key`], or a group's [`SetupPattern::key`].
    pub setup: String,
    pub games: i64,
    pub gold_wins: i64,
    pub silver_wins: i64,
    /// Games with both players' ratings, gold's wins among them, and the
    /// wins gold's rating predicted (the sum of each game's expected score).
    pub rated_games: i64,
    pub rated_gold_wins: i64,
    pub expected_gold_wins: f64,
    /// The average rating of the side playing the setup (gold's for gold
    /// setups, silver's for replies and silver setups), over games that
    /// have it.
    pub rating: Option<f64>,
    /// Unix seconds: the newest game.
    pub last: i64,
    /// The newest game's date, `YYYY.MM.DD` (UTC).
    pub last_date: String,
}

/// The explorer's rows, most played first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetupStats {
    pub rows: Vec<SetupStat>,
    /// Games counted in all (those with both setups), and distinct setups
    /// (or groups).
    pub games: i64,
    pub setups: i64,
}

/// Gold's expected score from the ratings (Elo).
pub(crate) fn expected(gold: i64, silver: i64) -> f64 {
    1.0 / (1.0 + 10f64.powf((silver - gold) as f64 / 400.0))
}

#[derive(Default)]
struct Acc {
    stat: SetupStat,
    rating_sum: f64,
    rating_n: i64,
}

impl Database {
    /// The games `filter` lets through, grouped at `level`, the `limit`
    /// most played setups.
    pub fn setup_stats(&self, filter: &Filter, level: &SetupLevel, limit: usize) -> Result<SetupStats> {
        self.setup_groups(filter, level, &SetupGrouping::default(), limit)
    }

    /// As [`Database::setup_stats`], grouped by `grouping` (the rows'
    /// `setup` is then a [`SetupPattern`]'s key). Replies are grouped by
    /// setup only.
    pub fn setup_groups(
        &self,
        filter: &Filter,
        level: &SetupLevel,
        grouping: &SetupGrouping,
        limit: usize,
    ) -> Result<SetupStats> {
        let grouping = match level {
            SetupLevel::Replies(_) => &SetupGrouping::default(),
            _ => grouping,
        };
        let (mut clauses, params) = conditions(filter);
        clauses.push("moves IS NOT NULL AND start_ply = 0".into());
        let sql = format!(
            "SELECT moves, winner, gold_rating, silver_rating, coalesce(start_ts, end_ts, added_at), id
             FROM games WHERE {}",
            clauses.join(" AND ")
        );
        let only_gold = match level {
            SetupLevel::Replies(g) => Some(Setup::parse(g).map(Setup::canonical)),
            _ => None,
        };
        let mut groups: HashMap<SetupPattern, Acc> = HashMap::new();
        let mut q = self.connection().prepare(&sql)?;
        let mut rows = q.query(rusqlite::params_from_iter(params.iter()))?;
        // A position in the filter: only the games reaching it.
        let reaching: Option<std::collections::HashSet<i64>> = match filter.position {
            Some(_) => Some(self.scan(filter)?.iter().map(|h| h.id).collect()),
            None => None,
        };
        let mut games = 0;
        while let Some(r) = rows.next()? {
            if let Some(ids) = &reaching
                && !ids.contains(&r.get(5)?)
            {
                continue;
            }
            let ValueRef::Blob(moves) = r.get_ref(0)? else { continue };
            let Some(k) = keys(moves, 0) else { continue };
            let setup = match (level, only_gold) {
                (SetupLevel::Gold, _) => k.gold,
                (SetupLevel::Silver, _) => k.silver,
                (SetupLevel::Replies(_), Some(Some(g))) if g == k.gold => k.reply,
                (SetupLevel::Replies(_), _) => continue,
            };
            let setup = if grouping.by_rabbits() { setup.oriented() } else { setup };
            if grouping.within.is_some_and(|w| !w.matches(setup)) {
                continue;
            }
            let setup = grouping.by.group(setup);
            games += 1;
            let winner: Option<String> = r.get(1)?;
            let ratings: [Option<i64>; 2] = [r.get(2)?, r.get(3)?];
            let when: i64 = r.get(4)?;
            let acc = groups.entry(setup).or_default();
            let s = &mut acc.stat;
            s.games += 1;
            let gold_won = winner.as_deref() == Some("g");
            s.gold_wins += i64::from(gold_won);
            s.silver_wins += i64::from(winner.as_deref() == Some("s"));
            if let [Some(g), Some(sr)] = ratings
                && g > 0
                && sr > 0
            {
                s.rated_games += 1;
                s.rated_gold_wins += i64::from(gold_won);
                s.expected_gold_wins += expected(g, sr);
            }
            let mine = if matches!(level, SetupLevel::Gold) { ratings[0] } else { ratings[1] };
            if let Some(m) = mine.filter(|&m| m > 0) {
                acc.rating_sum += m as f64;
                acc.rating_n += 1;
            }
            s.last = s.last.max(when);
        }
        let setups = groups.len() as i64;
        let mut all: Vec<(SetupPattern, Acc)> = groups.into_iter().collect();
        all.sort_by(|a, b| b.1.stat.games.cmp(&a.1.stat.games).then(a.0.cmp(&b.0)));
        let rows = all
            .into_iter()
            .take(limit)
            .map(|(setup, acc)| SetupStat {
                setup: setup.key(),
                rating: (acc.rating_n > 0).then(|| acc.rating_sum / acc.rating_n as f64),
                last_date: crate::game::utc_date(acc.stat.last),
                ..acc.stat
            })
            .collect();
        Ok(SetupStats { rows, games, setups })
    }
}

#[cfg(test)]
mod tests {
    use howdah_arimaa::GameRecord;

    use super::*;
    use crate::GameData;

    const GOLD: &str = "1g Ra1 Rb1 Rc1 Cd1 Ce1 Rf1 Rg1 Rh1 Ra2 Hb2 Dc2 Md2 Ee2 Df2 Hg2 Rh2";
    /// The same, mirrored.
    const GOLD_M: &str = "1g Ra1 Rb1 Rc1 Cd1 Ce1 Rf1 Rg1 Rh1 Ra2 Hb2 Dc2 Ed2 Me2 Df2 Hg2 Rh2";
    const SILVER: &str = "1s ra8 rb8 rc8 rd8 re8 rf8 rg8 rh8 ha7 db7 cc7 ed7 me7 cf7 dg7 hh7";

    fn game(gold: &str, silver: &str, winner: char, ratings: (i64, i64)) -> GameData {
        let record = GameRecord::parse(&format!("{gold}\n{silver}\n")).unwrap();
        let mut g = GameData::from_record(&record);
        g.players[0].rating = Some(ratings.0);
        g.players[1].rating = Some(ratings.1);
        g.result = Some(crate::StoredResult { winner, termination: Some('r') });
        g
    }

    #[test]
    fn keys_merge_mirrors_and_keep_replies_relative() {
        let s = Setup::parse("RRRCCRRRRHDMEDHR").unwrap();
        assert_eq!(s.key(), "RRRCCRRRRHDMEDHR");
        assert!(s.is_canonical(), "elephant on e2");
        assert_eq!(s.mirror().key(), "RRRCCRRRRHDEMDHR");
        assert_eq!(s.mirror().canonical(), s);
        assert_eq!(Setup::parse("RRR"), None);
        assert_eq!(Setup::parse("RRRCCRRRRHDMEDHRX"), None);
    }

    #[test]
    fn stats_by_level() {
        let mut db = Database::open_in_memory().unwrap();
        db.save(&game(GOLD, SILVER, 'g', (1600, 1400))).unwrap();
        db.save(&game(GOLD_M, SILVER, 's', (1500, 1500))).unwrap();
        db.save(&game(GOLD, SILVER, 's', (0, 1500))).unwrap();

        let gold = db.setup_stats(&Filter::default(), &SetupLevel::Gold, 10).unwrap();
        assert_eq!((gold.games, gold.setups), (3, 1), "a setup and its mirror are one");
        let row = &gold.rows[0];
        assert_eq!(row.setup, "RRRCCRRRRHDMEDHR");
        assert_eq!(
            (row.games, row.gold_wins, row.silver_wins, row.rated_games, row.rated_gold_wins),
            (3, 1, 2, 2, 1)
        );
        assert!((row.expected_gold_wins - (expected(1600, 1400) + 0.5)).abs() < 1e-9);
        assert_eq!(row.rating, Some(1550.0));

        // Silver's setup has its elephant on d7; seen from gold's side and
        // with the elephant on e–h, it's this.
        let silver = db.setup_stats(&Filter::default(), &SetupLevel::Silver, 10).unwrap();
        assert_eq!(
            silver.rows.iter().map(|r| (r.setup.as_str(), r.games)).collect::<Vec<_>>(),
            [("RRRRRRRRHDCMECDH", 3)]
        );

        // Against the mirrored gold setup the same silver setup is the
        // other reply.
        let replies =
            db.setup_stats(&Filter::default(), &SetupLevel::Replies("RRRCCRRRRHDEMDHR".into()), 10).unwrap();
        let mut got: Vec<(String, i64)> = replies.rows.iter().map(|r| (r.setup.clone(), r.games)).collect();
        got.sort();
        assert_eq!(got, [("RRRRRRRRHDCEMCDH".into(), 2), ("RRRRRRRRHDCMECDH".into(), 1)]);
        assert_eq!(replies.rows[0].rating, Some(1450.0), "silver's, in games 1 and 3");
    }

    #[test]
    fn patterns_parse_match_and_write() {
        let p = SetupPattern::parse("RRR[cd][CD]RRRRH?ME?HR").unwrap();
        assert_eq!(p.key(), "RRR[CD][CD]RRRRH?ME?HR");
        assert!(p.matches(Setup::parse("RRRCCRRRRHDMEDHR").unwrap()));
        assert!(p.matches(Setup::parse("RRRDCRRRRHCMEDHR").unwrap()));
        assert!(!p.matches(Setup::parse("RRRRRRRRDHCMECHD").unwrap()));
        assert!(p.matches_either(Setup::parse("RRRCCRRRRHDEMDHR").unwrap()), "the mirror image");
        assert!(!p.matches(Setup::parse("RRRCCRRRRHDEMDHR").unwrap()));
        assert_eq!(SetupPattern::parse("RRR"), None);
        assert_eq!(SetupPattern::parse("RRR[]RRRRRRRRRRRR"), None);
        assert_eq!(SetupPattern::parse("RRR[CD"), None);
        assert!(SetupPattern::is_pattern("RRR??RRRR??????R"));
        assert!(!SetupPattern::is_pattern("RRRCCRRRRHDMEDHR"));
    }

    #[test]
    fn oriented_by_rabbits_then_elephant() {
        // Rabbits a1-d1, f1-h1, a2: the other way round they'd be on
        // a1-c1, e1-h1, h2, which is later.
        let s = Setup::parse("RRRRCRRRRHDMEDHC").unwrap();
        assert_eq!(s.oriented(), s);
        assert_eq!(s.mirror().oriented(), s, "a mirror image turns back");
        // The rabbits win over the elephant, which stays on d2 here.
        let d = Setup::parse("RRRRCRRRRHDEMDHC").unwrap();
        assert_eq!(d.oriented(), d);
        assert_ne!(d.canonical(), d);
        // Rabbits the same either way round: the elephant decides.
        let t = Setup::parse("RRRCCRRRRHDEMDHR").unwrap();
        assert_eq!(t.oriented(), t.canonical());
        assert_eq!(t.masked(&[PieceKind::Rabbit]).key(), "RRR??RRRR??????R");
    }

    #[test]
    fn stats_grouped_rabbits_first() {
        let mut db = Database::open_in_memory().unwrap();
        // 99of9 rabbits, three ways; all rabbits back once; and one with
        // the rabbits off to one side, played both ways round.
        db.save(&game(GOLD, SILVER, 'g', (1600, 1400))).unwrap();
        db.save(&game(GOLD_M, SILVER, 's', (1500, 1500))).unwrap();
        db.save(&game(
            "1g Ra1 Rb1 Rc1 Dd1 Ce1 Rf1 Rg1 Rh1 Ra2 Hb2 Cc2 Md2 Ee2 Df2 Hg2 Rh2",
            SILVER,
            'g',
            (1500, 1500),
        ))
        .unwrap();
        db.save(&game(
            "1g Ra1 Rb1 Rc1 Dd1 Ce1 Rf1 Rg1 Rh1 Ra2 Mb2 Cc2 Hd2 Ee2 Df2 Hg2 Rh2",
            SILVER,
            'g',
            (1500, 1500),
        ))
        .unwrap();
        db.save(&game(
            "1g Ra1 Rb1 Rc1 Rd1 Re1 Rf1 Rg1 Rh1 Ha2 Db2 Cc2 Md2 Ee2 Cf2 Dg2 Hh2",
            SILVER,
            'g',
            (1500, 1500),
        ))
        .unwrap();
        let side = "1g Ra1 Rb1 Rc1 Rd1 Ce1 Rf1 Rg1 Rh1 Ra2 Hb2 Dc2 Md2 Ee2 Df2 Hg2 Cg2";
        let side = side.replace("Cg2", "Ch2");
        db.save(&game(&side, SILVER, 's', (1500, 1500))).unwrap();
        // Its mirror image, elephant on d2.
        db.save(&game(
            "1g Rh1 Rg1 Rf1 Re1 Cd1 Rc1 Rb1 Ra1 Rh2 Hg2 Df2 Me2 Ed2 Dc2 Hb2 Ca2",
            SILVER,
            's',
            (1500, 1500),
        ))
        .unwrap();

        let by = |by: GroupBy, within: Option<&str>| {
            let g = SetupGrouping { by, within: within.map(|w| SetupPattern::parse(w).unwrap()) };
            let stats = db.setup_groups(&Filter::default(), &SetupLevel::Gold, &g, 10).unwrap();
            stats.rows.into_iter().map(|r| (r.setup, r.games)).collect::<Vec<_>>()
        };
        assert_eq!(
            by(GroupBy::Rabbits, None),
            [
                ("RRR??RRRR??????R".to_string(), 4),
                ("RRRR?RRRR???????".to_string(), 2),
                ("RRRRRRRR????????".to_string(), 1)
            ]
        );
        assert_eq!(
            by(GroupBy::Majors, Some("RRR??RRRR??????R")),
            [("RRR??RRRRH?ME?HR".to_string(), 3), ("RRR??RRRRM?HE?HR".to_string(), 1)]
        );
        assert_eq!(
            by(GroupBy::Setup, Some("RRR??RRRRH?ME?HR")),
            [("RRRCCRRRRHDMEDHR".to_string(), 2), ("RRRDCRRRRHCMEDHR".to_string(), 1)]
        );
        // Turned by its rabbits, the mirrored one joins the other.
        assert_eq!(by(GroupBy::Setup, Some("RRRR?RRRR???????")), [("RRRRCRRRRHDMEDHC".to_string(), 2)]);

        // The game list takes the groups as patterns, either way round.
        let games = |gold: &str| {
            let f = Filter { gold_setup: Some(gold.into()), ..Default::default() };
            db.search(&f, 0, 10).unwrap().total
        };
        assert_eq!(games("RRR??RRRR??????R"), 4);
        assert_eq!(games("RRRR?RRRR???????"), 2);
        assert_eq!(games("RRR??RRRRM?HE?HR"), 1);
        assert_eq!(games("RRRCCRRRRHDMEDHR"), 2, "a plain key as before");

        // As placed: only the games with the elephant where the pattern
        // has it.
        let placed = |gold: &str| {
            let f = Filter { gold_setup: Some(gold.into()), setups_as_placed: true, ..Default::default() };
            db.search(&f, 0, 10).unwrap().total
        };
        assert_eq!(placed("RRRCCRRRRHDMEDHR"), 1, "GOLD, not GOLD_M");
        assert_eq!(placed("RRRCCRRRRHDEMDHR"), 1);
        assert_eq!(placed("RRR??RRRR???E??R"), 3);
        assert_eq!(placed("RRR??RRRR??E???R"), 1);
        let silver = |s: &str, as_placed: bool| {
            let f =
                Filter { silver_setup: Some(s.into()), setups_as_placed: as_placed, ..Default::default() };
            db.search(&f, 0, 10).unwrap().total
        };
        // SILVER has its elephant on d7.
        assert_eq!(silver("????????????E???", true), 0);
        assert_eq!(silver("???????????E????", true), 7);
        assert_eq!(silver("????????????E???", false), 7);

        // Either color: gold's setups or silver's (all seven silver
        // setups are all rabbits back, elephant on d7).
        let either = |p: &str, as_placed: bool| {
            let f = Filter {
                gold_setup: Some(p.into()),
                setups_as_placed: as_placed,
                setups_either_color: true,
                ..Default::default()
            };
            db.search(&f, 0, 10).unwrap().total
        };
        assert_eq!(either("RRR??RRRR??????R", false), 4, "only gold's match");
        assert_eq!(either("RRRRRRRR????????", false), 7, "silver's in every game");
        assert_eq!(either("RRRRRRRRHDCMECDH", false), 7, "a plain key");
        assert_eq!(either("RRRRRRRR??C?E???", true), 1, "gold's all-back game as placed");
        assert_eq!(either("????????????E???", true), 5, "gold's elephants on e2");
        assert_eq!(either("???????????E????", true), 7, "silver's on d7");
    }

    #[test]
    fn filter_by_setup() {
        let mut db = Database::open_in_memory().unwrap();
        db.save(&game(GOLD, SILVER, 'g', (1600, 1400))).unwrap();
        db.save(&game(GOLD_M, SILVER, 's', (1500, 1500))).unwrap();
        let by = |gold: Option<&str>, silver: Option<&str>| {
            let f = Filter {
                gold_setup: gold.map(String::from),
                silver_setup: silver.map(String::from),
                ..Default::default()
            };
            db.search(&f, 0, 10).unwrap().total
        };
        assert_eq!(by(Some("RRRCCRRRRHDMEDHR"), None), 2);
        assert_eq!(by(Some("rrrccrrrrhdemdhr"), None), 2, "either way round, any case");
        assert_eq!(by(None, Some("RRRRRRRRHDCMECDH")), 2);
        assert_eq!(by(Some("RRRCCRRRRHDMEDHR"), Some("RRRRRRRRHDCMECDH")), 1);
        assert_eq!(by(Some("RRRCCRRRRHDMEDHR"), Some("RRRRRRRRHDCEMCDH")), 1);
        assert_eq!(by(Some("nonsense"), None), 0);
    }
}
