//! The setup phase: each side's first move places all 16 pieces on its
//! two home ranks.

use std::fmt;

use crate::error::SetupError;
use crate::position::Position;
use crate::types::{Color, Piece, PieceKind, Square, data_type};

data_type! {
    /// A piece placed during setup.
    pub struct Placement {
        pub piece: Piece,
        pub square: Square,
    }
}

/// Formats as standard notation, e.g. `Ra1`.
impl fmt::Display for Placement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.piece, self.square)
    }
}

/// Checks that `placements` is a complete, legal setup for `color`.
pub fn validate_setup(color: Color, placements: &[Placement]) -> Result<(), SetupError> {
    let mut used = 0u64;
    let mut counts = [0u32; 6];
    for p in placements {
        if p.piece.color != color {
            return Err(SetupError::WrongColor(p.piece));
        }
        if !color.home_ranks().contains(&p.square.rank()) {
            return Err(SetupError::NotHomeRank(p.square));
        }
        if used & p.square.bit() != 0 {
            return Err(SetupError::DuplicateSquare(p.square));
        }
        used |= p.square.bit();
        counts[p.piece.kind.index()] += 1;
    }
    for kind in PieceKind::ALL.into_iter().rev() {
        let (expected, found) = (kind.initial_count(), counts[kind.index()]);
        if found != expected {
            return Err(SetupError::WrongCount { kind, expected, found });
        }
    }
    Ok(())
}

/// Places a validated setup for the side to move and hands the move to the
/// other side.
pub fn apply_setup(pos: &Position, placements: &[Placement]) -> Result<Position, SetupError> {
    let color = pos.side_to_move();
    validate_setup(color, placements)?;
    let mut next = pos.clone();
    for p in placements {
        if next.piece_at(p.square).is_some() {
            return Err(SetupError::DuplicateSquare(p.square));
        }
        next.set(p.square, Some(p.piece));
    }
    next.set_side_to_move(color.opponent());
    Ok(next)
}

/// The default setups' keys ([`parse_setup_key`]), gold's then
/// silver's: arimaa.com's, all rabbits back with `DHC` `EM` `CHD` in
/// front, gold's elephant on d2 and silver's on e7, the same setup turned
/// round (its client writes `rrrrrrrrdhcemchd`, in upper case for gold and
/// reversed for silver).
pub const DEFAULT_SETUP_KEYS: [&str; 2] = ["RRRRRRRRDHCEMCHD", "RRRRRRRRDHCMECHD"];

/// arimaa.com's default setup for `color` ([`DEFAULT_SETUP_KEYS`]): where
/// a setup being entered starts, and the position editor's start.
pub fn starting_setup(color: Color) -> Vec<Placement> {
    let key = match color {
        Color::Gold => DEFAULT_SETUP_KEYS[0],
        Color::Silver => DEFAULT_SETUP_KEYS[1],
    };
    parse_setup_key(color, key).expect("a valid key")
}

/// A fixed arrangement, rabbits back and `HDCMECDH` in front with the
/// elephant on e2 and e7 (arimaa.com's default around 2008, its "standard
/// setup"): the tests' and the test engine's setup.
pub fn standard_setup(color: Color) -> Vec<Placement> {
    let [back, front] = match color {
        Color::Gold => [0, 1],
        Color::Silver => [7, 6],
    };
    let front_row = "HDCMECDH";
    let mut out = Vec::with_capacity(16);
    for (file, c) in front_row.chars().enumerate() {
        let kind = Piece::from_letter(c).unwrap().kind;
        let square = Square::from_coords(file as u8, front).unwrap();
        out.push(Placement { piece: Piece::new(color, kind), square });
    }
    for file in 0..8 {
        let square = Square::from_coords(file, back).unwrap();
        out.push(Placement { piece: Piece::new(color, PieceKind::Rabbit), square });
    }
    out
}

/// Reads one side's setup written as 16 piece letters seen from gold's
/// side, the way the setup explorer writes it: a1 … h1 then a2 … h2, and
/// for silver rank 8 for the first row and rank 7 for the second, so the
/// same letters set up the same arrangement for either color. Case and a
/// `/` between the rows are ignored. Gives `None` unless every letter
/// names a piece; [`validate_setup`] checks the counts.
pub fn parse_setup_key(color: Color, key: &str) -> Option<Vec<Placement>> {
    let letters: Vec<char> = key.chars().filter(|&c| c != '/').collect();
    if letters.len() != 16 {
        return None;
    }
    let [first, second] = match color {
        Color::Gold => [0, 1],
        Color::Silver => [7, 6],
    };
    letters
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let kind = Piece::from_letter(c)?.kind;
            let rank = if i < 8 { first } else { second };
            let square = Square::from_coords((i % 8) as u8, rank)?;
            Some(Placement { piece: Piece::new(color, kind), square })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_setups_are_valid() {
        for c in Color::ALL {
            validate_setup(c, &standard_setup(c)).unwrap();
        }
    }

    #[test]
    fn starting_setups_are_arimaa_coms() {
        let at = |c: Color, sq: &str| {
            starting_setup(c).into_iter().find(|p| p.square == sq.parse().unwrap()).map(|p| p.piece.kind)
        };
        assert_eq!(at(Color::Gold, "d2"), Some(PieceKind::Elephant));
        assert_eq!(at(Color::Gold, "e2"), Some(PieceKind::Camel));
        assert_eq!(at(Color::Gold, "a2"), Some(PieceKind::Dog));
        assert_eq!(at(Color::Silver, "e7"), Some(PieceKind::Elephant));
        assert_eq!(at(Color::Silver, "d7"), Some(PieceKind::Camel));
        assert_eq!(at(Color::Silver, "h8"), Some(PieceKind::Rabbit));
        for c in Color::ALL {
            validate_setup(c, &starting_setup(c)).unwrap();
        }
    }

    #[test]
    fn apply_both_setups() {
        let p = apply_setup(&Position::empty(Color::Gold), &standard_setup(Color::Gold)).unwrap();
        assert_eq!(p.side_to_move(), Color::Silver);
        let p = apply_setup(&p, &standard_setup(Color::Silver)).unwrap();
        assert_eq!(p.side_to_move(), Color::Gold);
        assert_eq!(p.pieces().count(), 32);
    }

    #[test]
    fn wrong_side_setup() {
        let err = apply_setup(&Position::empty(Color::Gold), &standard_setup(Color::Silver));
        assert!(matches!(err, Err(SetupError::WrongColor(_))));
    }

    #[test]
    fn setup_keys() {
        let gold = parse_setup_key(Color::Gold, "RRRRRRRRHDCMECDH").unwrap();
        let mut want = standard_setup(Color::Gold);
        let order = |s: &mut Vec<Placement>| s.sort_by_key(|p| p.square.index());
        order(&mut want);
        let mut got = gold.clone();
        order(&mut got);
        assert_eq!(got, want);
        let silver = parse_setup_key(Color::Silver, "rrrrrrrr/hdcmecdh").unwrap();
        validate_setup(Color::Silver, &silver).unwrap();
        let at =
            |s: &[Placement], sq: &str| s.iter().find(|p| p.square == sq.parse().unwrap()).unwrap().piece;
        assert_eq!(at(&silver, "a8").kind, PieceKind::Rabbit);
        assert_eq!(at(&silver, "d7").kind, PieceKind::Camel);
        assert!(parse_setup_key(Color::Gold, "RRRRRRRRHDCMECD").is_none());
        assert!(parse_setup_key(Color::Gold, "RRRRRRRRHDCMECDX").is_none());
        let wrong = parse_setup_key(Color::Gold, "RRRRRRRRHDCMEEDH").unwrap();
        assert!(validate_setup(Color::Gold, &wrong).is_err());
    }

    #[test]
    fn setup_errors() {
        let mut s = standard_setup(Color::Gold);
        s[0].square = "a3".parse().unwrap();
        assert!(matches!(validate_setup(Color::Gold, &s), Err(SetupError::NotHomeRank(_))));

        let mut s = standard_setup(Color::Gold);
        s[1].square = s[0].square;
        assert!(matches!(validate_setup(Color::Gold, &s), Err(SetupError::DuplicateSquare(_))));

        let mut s = standard_setup(Color::Gold);
        s[4].piece.kind = PieceKind::Rabbit; // elephant -> rabbit
        assert!(matches!(
            validate_setup(Color::Gold, &s),
            Err(SetupError::WrongCount { kind: PieceKind::Elephant, .. })
        ));

        let s = &standard_setup(Color::Gold)[..15];
        assert!(validate_setup(Color::Gold, s).is_err());
    }
}
