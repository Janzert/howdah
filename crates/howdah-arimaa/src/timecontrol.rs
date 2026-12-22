//! Arimaa time controls: the `M/R/P/L/G/T` format and clock arithmetic.
//!
//! - `M`: time per move
//! - `R`: starting reserve
//! - `P`: percent of unused move time added to the reserve (default 100)
//! - `L`: reserve limit (0 = none)
//! - `G`: game time limit, or a turn limit with a `t` suffix (0 = none)
//! - `T`: maximum time for a single turn (0 = none)
//!
//! Only `M` and `R` are required. Times are written with units (`30s`,
//! `5m`, `1h`, `1d`, combinable as `1m30s`), or as bare or colon-separated
//! numbers whose first unit is minutes (hours for `G`), so `1:30` is 90 s
//! but `G` = `1:30` is 90 minutes. This follows AEI's `pyrimaa/util.py`,
//! which takes whole numbers only; here a number may have a decimal
//! fraction (`0.5s`, `1.5m`, `0:02.25`) as long as the time comes to whole
//! milliseconds. A bare number after a unit takes the next smaller unit,
//! so `2m30` is 2m30s and `1h5` is 1h5m, as the arimaa.com gameroom reads
//! them (pyrimaa reads `2m30` as 32 minutes).
//!
//! The default of 100 is the published match rules'. arimaa.com's game
//! server doesn't follow it: a time control of only `M` and `R` (`2/2`)
//! adds nothing there, as its game logs and live clocks show. Its games
//! are read with [`TimeControl::parse_arimaa_com`], and what's sent to it
//! goes through [`explicit_percent`]. The text written always has the
//! percent, so it means the same to every reader.
//!
//! The setup follows arimaa.com's match rules (`matchRules.html`): with
//! under a minute per move it gets a minute, past which the reserve is
//! used, and unused setup time is never added to the reserve. The rules
//! say that last part only for under a minute a move, but the server's
//! event logs in the game archive show it at every time control: a setup
//! shorter than its move time left the reserve as it was, and overtime
//! past the move time (or the minute) came out of it. AEI's `tcsetup`
//! option tells engines the minimum. The minute
//! is there for humans; `with_setup_minimum` changes or drops it (engine
//! games), and records say so with a `SetupMinimum` tag
//! ([`SETUP_MINIMUM_TAG`]). It isn't part of the `M/R/P/L/G/T` text, which
//! always means the minute. (pyrimaa's local games give the setup the
//! plain move time, with the same reserve rule.)

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use crate::error::ParseError;
use crate::types::data_type;

data_type! {
    /// All times in milliseconds; 0 means "no limit" for `max_reserve_ms`,
    /// `time_limit_ms` and `max_turn_ms`.
    #[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
    pub struct TimeControl {
        pub move_ms: u64,
        pub reserve_ms: u64,
        pub percent: u32,
        pub max_reserve_ms: u64,
        /// Maximum number of turns per side (0 = none). Mutually exclusive with `time_limit_ms`.
        pub turn_limit: u32,
        /// Game time limit (0 = none).
        pub time_limit_ms: u64,
        pub max_turn_ms: u64,
        /// The least move time a setup gets (arimaa.com's minute unless
        /// changed; 0 for none).
        pub setup_minimum_ms: u64,
    }
}

/// How a clock adds unused move time to the reserve
/// ([`TimeControl::reserve_after`]). It depends on how the time used was
/// measured, not on the time control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    /// Time charged in whole seconds, as arimaa.com (and Maqha) charge a
    /// turn: the addition is rounded up to a whole second, as the game
    /// logs show (75%: 99.94% of turns; 110%: all). With whole seconds
    /// used, that only changes anything when the percent isn't 0 or 100.
    Gameroom,
    /// Time measured to the millisecond (games played here): the addition
    /// to the nearest millisecond. Rounding up to a second would add up to
    /// a second a move, and fractional time controls need the precision.
    Exact,
}

/// The least move time a setup gets by arimaa.com's rules.
pub const DEFAULT_SETUP_MINIMUM: Duration = Duration::from_secs(60);

/// The record tag naming a game's setup minimum when it isn't
/// [`DEFAULT_SETUP_MINIMUM`], in the time control's syntax (`0`, `10s`).
pub const SETUP_MINIMUM_TAG: &str = "SetupMinimum";

const UNITS: [(char, u64); 4] = [('d', 86_400_000), ('h', 3_600_000), ('m', 60_000), ('s', 1_000)];

fn unit_ms(c: char) -> Option<u64> {
    UNITS.iter().find(|(u, _)| *u == c).map(|&(_, ms)| ms)
}

/// Parses one time field into milliseconds. Bare numbers and
/// `:`-separated parts start at `start_unit` and step down one unit per
/// colon; after a unit, a bare number takes the next smaller unit
/// (`2m30` is 150 s). Each number may have a decimal fraction.
fn parse_time_field(field: &str, start_unit: char) -> Result<u64, ParseError> {
    let err = || ParseError::new(format!("invalid time {field:?}"));
    let order = ['d', 'h', 'm', 's'];
    let mut implicit = order.iter().position(|&u| u == start_unit).ok_or_else(err)?;
    let mut total: u64 = 0;
    // ":30" means "0:30".
    let padded = if field.starts_with(':') { format!("0{field}") } else { field.to_string() };
    let mut rest = padded.as_str();
    while !rest.is_empty() {
        let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        let whole = digits(rest);
        if whole == 0 {
            return Err(err());
        }
        let mut len = whole;
        if rest[len..].starts_with('.') {
            let fraction = digits(&rest[len + 1..]);
            if fraction == 0 {
                return Err(err());
            }
            len += 1 + fraction;
        }
        let number = &rest[..len];
        rest = &rest[len..];
        let unit = match rest.chars().next() {
            None | Some(':') => {
                let u = *order.get(implicit).ok_or_else(err)?;
                implicit += 1;
                u
            }
            Some(c) => {
                // A bare number after a unit takes the next smaller one
                // (`2m30` is 2m30s).
                implicit = order.iter().position(|&u| u == c).map_or(order.len(), |i| i + 1);
                c
            }
        };
        let ms = scale(number, unit_ms(unit).ok_or_else(err)?)
            .ok_or_else(|| ParseError::new(format!("invalid time {field:?}: times go to the millisecond")))?;
        total = total.checked_add(ms).ok_or_else(err)?;
        if !rest.is_empty() {
            rest = &rest[1..];
        }
    }
    Ok(total)
}

/// `number` (digits, maybe with a decimal fraction) times `unit` ms, if
/// that's a whole number of milliseconds that fits.
fn scale(number: &str, unit: u64) -> Option<u64> {
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    let denominator = 10u128.checked_pow(fraction.len() as u32)?;
    let numerator: u128 = format!("{whole}{fraction}").parse().ok()?;
    let ms = numerator.checked_mul(unit.into())?;
    if ms % denominator != 0 {
        return None;
    }
    u64::try_from(ms / denominator).ok()
}

/// Formats milliseconds compactly with units, e.g. 90 000 -> `1m30s`,
/// 1 500 -> `1.5s`, 0 -> `0`.
fn format_time(mut ms: u64) -> String {
    if ms == 0 {
        return "0".to_string();
    }
    let mut out = String::new();
    for (unit, len) in &UNITS[..3] {
        if ms >= *len {
            out.push_str(&format!("{}{unit}", ms / len));
            ms %= len;
        }
    }
    if ms > 0 {
        out.push_str(&format!("{}s", format_seconds(Duration::from_millis(ms))));
    }
    out
}

/// A time as seconds, with as many decimals as its milliseconds need
/// (`12`, `0.5`, `1.25`).
pub fn format_seconds(time: Duration) -> String {
    let ms = time.as_millis();
    let (secs, frac) = (ms / 1000, ms % 1000);
    if frac == 0 {
        secs.to_string()
    } else {
        format!("{secs}.{}", format!("{frac:03}").trim_end_matches('0'))
    }
}

impl FromStr for TimeControl {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<TimeControl, ParseError> {
        let fields: Vec<&str> = s.trim().split('/').collect();
        if fields.len() < 2 || fields.len() > 6 {
            return Err(ParseError::new(format!("time control {s:?} needs 2 to 6 fields")));
        }
        let field = |i: usize| fields.get(i).copied().filter(|f| !f.is_empty());
        let time = |i: usize, unit| field(i).map_or(Ok(0), |f| parse_time_field(f, unit));
        let move_ms = time(0, 'm')?;
        if field(1).is_none() {
            return Err(ParseError::new("time control needs a starting reserve"));
        }
        let reserve_ms = time(1, 'm')?;
        let percent = match field(2) {
            None => 100,
            Some(p) => p.parse().map_err(|_| ParseError::new(format!("invalid percent {p:?}")))?,
        };
        let max_reserve_ms = time(3, 'm')?;
        let (turn_limit, time_limit_ms) = match field(4) {
            Some(g) if g.ends_with('t') => {
                let turns = g[..g.len() - 1]
                    .parse()
                    .map_err(|_| ParseError::new(format!("invalid turn limit {g:?}")))?;
                (turns, 0)
            }
            _ => (0, time(4, 'h')?),
        };
        let max_turn_ms = time(5, 'm')?;
        Ok(TimeControl {
            move_ms,
            reserve_ms,
            percent,
            max_reserve_ms,
            turn_limit,
            time_limit_ms,
            max_turn_ms,
            setup_minimum_ms: DEFAULT_SETUP_MINIMUM.as_millis() as u64,
        })
    }
}

/// `text` with the percent of 100 that it leaves out written in (`2m/5m`
/// as `2m/5m/100`), for a server that may read a missing one another way.
/// Anything else, a time control or not, comes back as it is, trimmed.
pub fn explicit_percent(text: &str) -> String {
    let mut fields: Vec<&str> = text.trim().split('/').collect();
    match fields.get(2) {
        None if fields.len() == 2 => fields.push("100"),
        Some(&"") => fields[2] = "100",
        _ => {}
    }
    fields.join("/")
}

/// Canonical form, dropping trailing default fields after the percent
/// (`1m30s/5m/100`).
impl fmt::Display for TimeControl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let game = if self.turn_limit > 0 {
            format!("{}t", self.turn_limit)
        } else {
            format_time(self.time_limit_ms)
        };
        let mut out = vec![
            format_time(self.move_ms),
            format_time(self.reserve_ms),
            self.percent.to_string(),
            format_time(self.max_reserve_ms),
            game,
            format_time(self.max_turn_ms),
        ];
        let defaults = ["", "", "100", "0", "0", "0"];
        // The percent stays even at 100: arimaa.com reads a missing one as 0.
        while out.len() > 3 && out.last().map(String::as_str) == Some(defaults[out.len() - 1]) {
            out.pop();
        }
        if out == ["0", "0", "0"] {
            // pyrimaa writes an all-zero control with an explicit reserve limit.
            out.push("0".into());
        }
        write!(f, "{}", out.join("/"))
    }
}

impl TimeControl {
    /// Reads the time control of a game on arimaa.com, whose game server
    /// adds nothing to the reserve when there are only two fields.
    pub fn parse_arimaa_com(text: &str) -> Result<TimeControl, ParseError> {
        let mut tc: TimeControl = text.parse()?;
        if text.matches('/').count() == 1 {
            tc.percent = 0;
        }
        Ok(tc)
    }

    pub fn move_time(&self) -> Duration {
        Duration::from_millis(self.move_ms)
    }

    pub fn starting_reserve(&self) -> Duration {
        Duration::from_millis(self.reserve_ms)
    }

    /// The reserve limit; zero for none.
    pub fn max_reserve(&self) -> Duration {
        Duration::from_millis(self.max_reserve_ms)
    }

    /// The game time limit; zero for none.
    pub fn time_limit(&self) -> Duration {
        Duration::from_millis(self.time_limit_ms)
    }

    /// The longest a single turn may take; zero for no limit.
    pub fn max_turn_time(&self) -> Duration {
        Duration::from_millis(self.max_turn_ms)
    }

    /// Whether every time is whole seconds, as arimaa.com and pyrimaa need.
    pub fn is_whole_seconds(&self) -> bool {
        [self.move_ms, self.reserve_ms, self.max_reserve_ms, self.time_limit_ms, self.max_turn_ms]
            .iter()
            .all(|ms| ms % 1000 == 0)
    }

    /// Longest the side to move may take this turn, given its reserve.
    pub fn turn_allowance(&self, reserve: Duration) -> Duration {
        let allowance = self.move_time() + reserve;
        if self.max_turn_ms > 0 { allowance.min(self.max_turn_time()) } else { allowance }
    }

    /// The same time control with `minimum` as the least move time a
    /// setup gets (zero: the plain move time).
    pub fn with_setup_minimum(self, minimum: Duration) -> TimeControl {
        TimeControl { setup_minimum_ms: minimum.as_millis() as u64, ..self }
    }

    pub fn setup_minimum(&self) -> Duration {
        Duration::from_millis(self.setup_minimum_ms)
    }

    /// Parses a time in the time control's syntax (`0`, `10s`, `1:30`;
    /// a bare number is minutes), as the `SetupMinimum` tag holds one.
    pub fn parse_time(text: &str) -> Result<Duration, ParseError> {
        parse_time_field(text.trim(), 'm').map(Duration::from_millis)
    }

    /// Writes a time in the time control's syntax (`0`, `1m30s`, `0.5s`).
    pub fn format_time(time: Duration) -> String {
        format_time(time.as_millis() as u64)
    }

    /// Move time for the setup: the move time, but at least the setup
    /// minimum. By default, with under a minute per move each player gets
    /// a minute for the setup (arimaa.com's match rules).
    pub fn setup_move_time(&self) -> Duration {
        self.move_time().max(self.setup_minimum())
    }

    /// Longest a player may take for the setup, given its reserve. A turn
    /// time limit doesn't cut the setup's minute short.
    pub fn setup_allowance(&self, reserve: Duration) -> Duration {
        let allowance = self.setup_move_time() + reserve;
        if self.max_turn_ms > 0 {
            allowance.min(self.max_turn_time().max(self.setup_move_time()))
        } else {
            allowance
        }
    }

    /// Reserve after a setup that took `used`: time past the setup's move
    /// time comes out of the reserve, and unused time isn't added to it.
    pub fn reserve_after_setup(&self, reserve: Duration, used: Duration) -> Duration {
        reserve.saturating_sub(used.saturating_sub(self.setup_move_time()))
    }

    /// Reserve after a turn that took `used`. Unused move time is added at
    /// `percent`, as `rounding` says; overtime comes out of the reserve.
    /// Additions stop at the reserve limit, but a reserve already over it
    /// isn't cut (`matchRules.html`, and arimaa.com's game logs). Setups
    /// use `reserve_after_setup` instead.
    pub fn reserve_after(&self, reserve: Duration, used: Duration, rounding: Rounding) -> Duration {
        let move_time = self.move_time();
        let updated = if used <= move_time {
            reserve + self.added_to_reserve(move_time - used, rounding)
        } else {
            reserve.saturating_sub(used - move_time)
        };
        if self.max_reserve_ms > 0 { updated.min(self.max_reserve().max(reserve)) } else { updated }
    }

    /// `percent` of `unused` move time, as `rounding` says.
    fn added_to_reserve(&self, unused: Duration, rounding: Rounding) -> Duration {
        let scaled = unused.as_millis() * u128::from(self.percent);
        let added = match rounding {
            Rounding::Gameroom => scaled.div_ceil(100_000) * 1000,
            Rounding::Exact => (scaled + 50) / 100,
        };
        Duration::from_millis(added as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tc(s: &str) -> TimeControl {
        s.parse().unwrap()
    }

    // Cases from AEI's pyrimaa/tests/test_util.py.

    #[test]
    fn move_time() {
        assert!("none".parse::<TimeControl>().is_err());
        assert_eq!(tc("30s/1s").move_ms, 30_000);
        assert_eq!(tc("5m/1s").move_ms, 300_000);
        assert_eq!(tc("1h/1s").move_ms, 3_600_000);
        assert_eq!(tc("1d/1s").move_ms, 86_400_000);
        assert_eq!(tc("1:30/1s").move_ms, 90_000);
        assert_eq!(tc("2/2").move_ms, 120_000, "bare numbers are minutes");
    }

    #[test]
    fn bare_number_after_a_unit() {
        assert_eq!(tc("2m30/0").move_ms, 150_000);
        assert_eq!(tc("15s/2m30").reserve_ms, 150_000);
        assert_eq!(tc("1s/0/100/1h5").max_reserve_ms, 3_900_000);
        assert_eq!(tc("1s/0/100/0/1d2").time_limit_ms, 93_600_000);
        assert_eq!(tc("1s/0/100/0/0/1m0.5").max_turn_ms, 60_500);
        assert_eq!(tc("2m30/1").to_string(), "2m30s/1m/100");
        assert_eq!(tc("2m30/1/100").to_string(), "2m30s/1m/100");
        assert!("1s30/0".parse::<TimeControl>().is_err(), "nothing below seconds");
    }

    #[test]
    fn reserve() {
        assert!("30s".parse::<TimeControl>().is_err());
        assert_eq!(tc("30s/10s").reserve_ms, 10_000);
        assert_eq!(tc("30s/1:30").reserve_ms, 90_000);
    }

    #[test]
    fn percent() {
        assert_eq!(tc("30s/10s").percent, 100, "the match rules' default");
        assert_eq!(tc("30s/10s/100").percent, 100);
        assert_eq!(tc("30s/10s/").percent, 100, "an empty field is the default");
        assert_eq!(tc("0:30/3").percent, 100);
        assert_eq!(tc("30s/10s/50").percent, 50);
        assert_eq!(tc("30s/10s/0").percent, 0);
    }

    #[test]
    fn arimaa_com_adds_nothing_for_two_fields() {
        let percent = |s| TimeControl::parse_arimaa_com(s).unwrap().percent;
        assert_eq!(percent("2m/5m"), 0);
        assert_eq!(percent(" 0:30/3 "), 0);
        assert_eq!(percent("2m/5m/100"), 100);
        assert_eq!(percent("2m/5m/75/10m"), 75);
        assert_eq!(TimeControl::parse_arimaa_com("2m/5m").unwrap().to_string(), "2m/5m/0");
        assert!(TimeControl::parse_arimaa_com("2m").is_err());
    }

    #[test]
    fn a_missing_percent_is_written_in() {
        assert_eq!(explicit_percent(" 15s/30s "), "15s/30s/100");
        assert_eq!(explicit_percent("15s/30s/"), "15s/30s/100");
        assert_eq!(explicit_percent("15s/30s//2m"), "15s/30s/100/2m");
        for same in ["15s/30s/0", "15s/30s/75/2m", "0/0/0/0/0", "15s", ""] {
            assert_eq!(explicit_percent(same), same);
        }
    }

    #[test]
    fn max_reserve() {
        assert_eq!(tc("30s/10s").max_reserve_ms, 0);
        assert_eq!(tc("30s/10s/100/0").max_reserve_ms, 0);
        assert_eq!(tc("30s/10s/100/10s").max_reserve_ms, 10_000);
        assert_eq!(tc("30s/10s/100/1:30").max_reserve_ms, 90_000);
    }

    #[test]
    fn turn_and_time_limits() {
        assert_eq!(tc("30s/10s").turn_limit, 0);
        assert_eq!(tc("30s/10s/100/0/0t").turn_limit, 0);
        assert_eq!(tc("30s/10s/100/0/120t").turn_limit, 120);
        assert_eq!(tc("30s/10s").time_limit_ms, 0);
        assert_eq!(tc("30s/10s/100/0/1h").time_limit_ms, 3_600_000);
        assert_eq!(tc("30s/10s/100/0/1:30").time_limit_ms, 5_400_000, "G starts at hours");
    }

    #[test]
    fn max_turn_time() {
        assert_eq!(tc("30s/10s").max_turn_ms, 0);
        assert_eq!(tc("30s/10s/100/0/0/2m").max_turn_ms, 120_000);
        assert_eq!(tc("30s/10s/100/0/0/1:30").max_turn_ms, 90_000);
    }

    #[test]
    fn display() {
        assert_eq!(tc("0/0/0").to_string(), "0/0/0/0");
        assert_eq!(tc("1:30/5/100/0").to_string(), "1m30s/5m/100", "the percent is always written");
        assert_eq!(tc("1:30/5/0").to_string(), "1m30s/5m/0");
        assert_eq!(tc("60m/15h/50").to_string(), "1h/15h/50");
        assert_eq!(tc("1/1/100/10/5/5").to_string(), "1m/1m/100/10m/5h/5m");
        assert_eq!(tc("1/1/100/0/50t/5").to_string(), "1m/1m/100/0/50t/5m");
        for s in [
            "1m30s/5m/0",
            "1m30s/5m/100",
            "1h/15h/50",
            "1m/1m/100/10m/5h/5m",
            "1m/1m/100/0/50t/5m",
            "0/0/0/0",
        ] {
            assert_eq!(tc(s).to_string(), s, "round trip");
        }
    }

    #[test]
    fn bad_fields() {
        for bad in ["30x/1", "30s/", "30s/1s/abc", "30s/1s/100/0/xt", "1/2/3/4/5/6/7", "::/1"] {
            assert!(bad.parse::<TimeControl>().is_err(), "{bad}");
        }
    }

    #[test]
    fn fractions() {
        assert_eq!(tc("0.5s/1s").move_ms, 500);
        assert_eq!(tc("1.5m/0").move_ms, 90_000);
        assert_eq!(tc("0:02.25/0").move_ms, 2_250, "the colon form's seconds");
        assert_eq!(tc("1s/0.125s").reserve_ms, 125);
        assert_eq!(tc("1s/0/100/0/0.5h").time_limit_ms, 1_800_000);
        assert_eq!(tc("0.1s/0/100/0/0/0.3s").max_turn_ms, 300);
        assert_eq!(tc("0.5s/1m0.25s").to_string(), "0.5s/1m0.25s/100");
        assert_eq!(tc("1.5s/2s/100").to_string(), "1.5s/2s/100");
        assert!(tc("30s/1m").is_whole_seconds());
        assert!(!tc("0.5s/1m").is_whole_seconds());
        for bad in ["0.0005s/1s", "1./1s", ".5s/1s", "1.5.5s/1s"] {
            assert!(bad.parse::<TimeControl>().is_err(), "{bad}");
        }
        assert_eq!(tc("1s/0.5").reserve_ms, 30_000, "a bare number is minutes");
    }

    #[test]
    fn format_seconds_trims() {
        let ms = Duration::from_millis;
        assert_eq!(format_seconds(ms(12_000)), "12");
        assert_eq!(format_seconds(ms(500)), "0.5");
        assert_eq!(format_seconds(ms(1_250)), "1.25");
        assert_eq!(format_seconds(ms(7)), "0.007");
        assert_eq!(format_seconds(Duration::from_micros(1_999)), "0.001", "rounded down to the ms");
    }

    #[test]
    fn setup_minimum() {
        let s = Duration::from_secs;
        let blitz = tc("15s/1m");
        assert_eq!(blitz.setup_minimum(), DEFAULT_SETUP_MINIMUM, "the text always means the minute");
        let engines = blitz.with_setup_minimum(Duration::ZERO);
        assert_eq!(engines.setup_move_time(), s(15));
        assert_eq!(engines.setup_allowance(s(60)), s(75));
        assert_eq!(engines.reserve_after_setup(s(60), s(5)), s(60), "unused time still isn't added");
        assert_eq!(engines.reserve_after_setup(s(60), s(20)), s(55), "overtime still uses the reserve");
        assert_eq!(engines.to_string(), "15s/1m/100", "not part of the text");
        assert_ne!(engines, blitz);
        assert_eq!(blitz.with_setup_minimum(s(30)).setup_move_time(), s(30));
        assert_eq!(TimeControl::parse_time("0").unwrap(), Duration::ZERO);
        assert_eq!(TimeControl::parse_time(" 10s ").unwrap(), s(10));
        assert_eq!(TimeControl::parse_time("1").unwrap(), s(60), "a bare number is minutes");
        assert!(TimeControl::parse_time("soon").is_err());
        assert_eq!(TimeControl::format_time(Duration::ZERO), "0");
        assert_eq!(TimeControl::format_time(s(90)), "1m30s");
    }

    #[test]
    fn clock_arithmetic() {
        let t = tc("30s/1m/50/90s/0/45s");
        let s = Duration::from_secs;
        assert_eq!(t.turn_allowance(s(60)), s(45), "capped by max turn time");
        assert_eq!(tc("30s/1m").turn_allowance(s(60)), s(90));
        // 10 s unused, half of it added.
        assert_eq!(t.reserve_after(s(60), s(20), Rounding::Exact), s(65));
        // 5 s over the move time comes out of the reserve.
        assert_eq!(t.reserve_after(s(60), s(35), Rounding::Exact), s(55));
        // Capped at 90 s.
        assert_eq!(t.reserve_after(s(88), s(0), Rounding::Exact), s(90));
        assert_eq!(t.reserve_after(s(3), s(60), Rounding::Exact), s(0));
    }

    #[test]
    fn a_reserve_over_the_limit_is_not_cut() {
        let s = Duration::from_secs;
        let t = tc("30s/5m/100/3m");
        assert_eq!(t.reserve_after(s(300), s(10), Rounding::Exact), s(300), "nothing added, nothing cut");
        assert_eq!(t.reserve_after(s(300), s(40), Rounding::Exact), s(290), "overtime still comes off");
        assert_eq!(t.reserve_after(s(170), s(0), Rounding::Exact), s(180), "under the limit, capped at it");
    }

    #[test]
    fn additions_round_up_to_a_second_in_whole_seconds() {
        let ms = Duration::from_millis;
        let t = tc("30s/1m/75");
        let g = |used| t.reserve_after(ms(60_000), ms(used), Rounding::Gameroom);
        assert_eq!(g(20_000), ms(68_000), "7.5 s rounds up");
        assert_eq!(g(21_000), ms(67_000), "6.75 s rounds up");
        assert_eq!(g(22_000), ms(66_000), "6 s");
        assert_eq!(tc("30s/1m/110").reserve_after(ms(60_000), ms(25_000), Rounding::Gameroom), ms(66_000));
        // Whole seconds at 100%: nothing to round.
        assert_eq!(tc("30s/1m/100").reserve_after(ms(60_000), ms(20_000), Rounding::Gameroom), ms(70_000));
    }

    #[test]
    fn exact_additions_go_to_the_millisecond() {
        let ms = Duration::from_millis;
        let t = tc("30s/1m/75");
        let e = |used| t.reserve_after(ms(60_000), ms(used), Rounding::Exact);
        assert_eq!(e(20_000), ms(67_500));
        assert_eq!(e(20_800), ms(66_900));
        // No second's bonus for a turn measured in ms.
        assert_eq!(tc("2s/1m/100").reserve_after(ms(60_000), ms(1_200), Rounding::Exact), ms(60_800));
        let tenths = tc("0.5s/1m/75");
        assert_eq!(tenths.reserve_after(ms(60_000), ms(100), Rounding::Exact), ms(60_300));
    }

    #[test]
    fn setup_clock() {
        let s = Duration::from_secs;
        // Under a minute per move: the setup gets a minute.
        let blitz = tc("15s/1m");
        assert_eq!(blitz.setup_move_time(), s(60));
        assert_eq!(blitz.setup_allowance(s(60)), s(120));
        assert_eq!(blitz.reserve_after_setup(s(60), s(20)), s(60), "unused time isn't added");
        assert_eq!(blitz.reserve_after_setup(s(60), s(75)), s(45), "overtime uses the reserve");
        assert_eq!(blitz.reserve_after_setup(s(10), s(90)), s(0));
        // A minute or more per move: the setup gets the move time.
        let slow = tc("2m/5m/50");
        assert_eq!(slow.setup_move_time(), s(120));
        assert_eq!(slow.setup_allowance(s(300)), s(420));
        assert_eq!(slow.reserve_after_setup(s(300), s(30)), s(300));
        assert_eq!(slow.reserve_after_setup(s(300), s(150)), s(270));
        // A turn time limit caps the reserve's share, not the minute.
        assert_eq!(tc("15s/1m/100/0/0/30s").setup_allowance(s(60)), s(60));
        assert_eq!(tc("15s/1m/100/0/0/90s").setup_allowance(s(60)), s(90));
    }
}
