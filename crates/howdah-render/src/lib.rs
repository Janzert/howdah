//! Draws Arimaa positions as images with the app's image board themes and
//! piece sets (the classic arimaa.com marble and stone boards and pieces,
//! embedded from `packages/board/src/themes/classic/`), placed as the app's
//! board does it: pieces centred in the board's grid, scaled by the piece
//! set's `pieces.scale`.

use std::collections::HashMap;

use howdah_arimaa::{Position, Square};
use image::imageops::{FilterType, overlay, resize};
use image::{DynamicImage, RgbaImage};
use serde::Deserialize;

macro_rules! classic {
    ($($file:literal),* $(,)?) => {
        &[$(($file, include_bytes!(concat!("../../../packages/board/src/themes/classic/", $file)) as &[u8])),*]
    };
}

/// Embedded files by their path relative to the theme manifest.
type Files = &'static [(&'static str, &'static [u8])];

/// Board theme manifests with every file they name.
const BOARDS: &[(&str, Files)] = &[
    (include_str!("../../../packages/board/src/themes/classic/marble.board.json"), CLASSIC_FILES),
    (include_str!("../../../packages/board/src/themes/classic/stone.board.json"), CLASSIC_FILES),
];

/// Piece set manifests with every file they name.
const PIECE_SETS: &[(&str, Files)] =
    &[(include_str!("../../../packages/board/src/themes/classic/classic.pieces.json"), CLASSIC_FILES)];

const CLASSIC_FILES: Files = classic!(
    "BoardMarbleBig.jpg",
    "BoardStoneBig.jpg",
    "pieces/GoldElephant.png",
    "pieces/GoldCamel.png",
    "pieces/GoldHorse.png",
    "pieces/GoldDog.png",
    "pieces/GoldCat.png",
    "pieces/GoldRabbit.png",
    "pieces/SilverElephant.png",
    "pieces/SilverCamel.png",
    "pieces/SilverHorse.png",
    "pieces/SilverDog.png",
    "pieces/SilverCat.png",
    "pieces/SilverRabbit.png",
);

#[derive(Deserialize)]
struct BoardManifest {
    board: BoardSpec,
}

#[derive(Deserialize)]
struct PiecesManifest {
    pieces: PieceSpec,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct BoardSpec {
    src: String,
    grid: Grid,
}

#[derive(Deserialize)]
struct Grid {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Deserialize)]
struct PieceSpec {
    scale: Option<f64>,
    srcs: HashMap<String, String>,
}

/// An image board theme and piece set, decoded.
pub struct Theme {
    board: RgbaImage,
    grid: Grid,
    scale: f64,
    pieces: HashMap<char, RgbaImage>,
}

/// The ids of the board themes [`Theme::load`] knows, such as `marble`.
pub fn board_ids() -> Vec<String> {
    ids(BOARDS)
}

/// The ids of the piece sets [`Theme::load`] knows, such as `classic`.
pub fn piece_set_ids() -> Vec<String> {
    ids(PIECE_SETS)
}

fn ids(manifests: &[(&str, Files)]) -> Vec<String> {
    manifests.iter().map(|(json, _)| parse::<Id>(json).id).collect()
}

fn parse<'a, T: Deserialize<'a>>(json: &'a str) -> T {
    serde_json::from_str(json).expect("embedded theme manifest is valid")
}

fn find(manifests: &'static [(&'static str, Files)], id: &str) -> Option<(&'static str, Files)> {
    manifests.iter().copied().find(|(json, _)| parse::<Id>(json).id == id)
}

fn decode(files: Files, name: &str) -> RgbaImage {
    let (_, bytes) = files.iter().find(|(f, _)| *f == name).expect("theme file is embedded");
    image::load_from_memory(bytes).expect("embedded theme image decodes").to_rgba8()
}

impl Theme {
    /// The board theme and piece set with these ids, or `None` if either
    /// isn't known.
    pub fn load(board: &str, pieces: &str) -> Option<Theme> {
        let (board_json, board_files) = find(BOARDS, board)?;
        let (pieces_json, piece_files) = find(PIECE_SETS, pieces)?;
        let b: BoardManifest = parse(board_json);
        let p: PiecesManifest = parse(pieces_json);
        let pieces = p
            .pieces
            .srcs
            .iter()
            .filter_map(|(letter, src)| Some((letter.chars().next()?, decode(piece_files, src))))
            .collect();
        Some(Theme {
            board: decode(board_files, &b.board.src),
            grid: b.board.grid,
            scale: p.pieces.scale.unwrap_or(1.0),
            pieces,
        })
    }
}

/// Draws `position` with gold at the bottom (or silver, if `flip`),
/// `size` pixels square.
pub fn render(position: &Position, theme: &Theme, size: u32, flip: bool) -> RgbaImage {
    let mut img = theme.board.clone();
    let (cw, ch) = (theme.grid.width / 8.0, theme.grid.height / 8.0);
    let (pw, ph) = ((cw * theme.scale).round() as u32, (ch * theme.scale).round() as u32);
    for (sq, piece) in position.pieces() {
        let Some(src) = theme.pieces.get(&piece.letter()) else { continue };
        let p = resize(src, pw, ph, FilterType::Lanczos3);
        let (file, row) = screen_cell(sq, flip);
        let x = theme.grid.x + file as f64 * cw + (cw - pw as f64) / 2.0;
        let y = theme.grid.y + row as f64 * ch + (ch - ph as f64) / 2.0;
        overlay(&mut img, &p, x.round() as i64, y.round() as i64);
    }
    resize(&img, size, size, FilterType::Lanczos3)
}

/// Column and row from the top left of the square as drawn.
fn screen_cell(sq: Square, flip: bool) -> (u8, u8) {
    if flip { (7 - sq.file(), sq.rank()) } else { (sq.file(), 7 - sq.rank()) }
}

/// Saves `img`, as JPEG for a `.jpg`/`.jpeg` path (which has no alpha
/// channel) and otherwise by the extension.
pub fn save(img: RgbaImage, path: &str) -> image::ImageResult<()> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        DynamicImage::ImageRgba8(img).to_rgb8().save(path)
    } else {
        img.save(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_board_loads_with_every_piece_set() {
        for board in board_ids() {
            for pieces in piece_set_ids() {
                let t = Theme::load(&board, &pieces).unwrap();
                assert_eq!(t.pieces.len(), 12, "{board}/{pieces}");
            }
        }
        assert!(Theme::load("marble", "gone").is_none());
    }

    #[test]
    fn draws_at_the_size_asked() {
        let pos = howdah_arimaa::default_start();
        let img = render(&pos, &Theme::load("marble", "classic").unwrap(), 200, false);
        assert_eq!(img.dimensions(), (200, 200));
    }

    #[test]
    fn gold_is_at_the_bottom_unless_flipped() {
        let a1 = Square::from_coords(0, 0).unwrap();
        assert_eq!(screen_cell(a1, false), (0, 7));
        assert_eq!(screen_cell(a1, true), (7, 0));
    }
}
