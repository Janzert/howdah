//! Draws a position as an image.
//!
//! Usage: howdah-render [--board ID] [--pieces ID] [--size PX] [--flip] POSITION OUT
//!
//! POSITION is a file (or `-` for stdin) in any format `StartPosition`
//! reads: the long format's board diagram, the short format, or setup
//! moves. Lines starting with `#` are ignored. OUT's extension picks the
//! format (`.png`, `.jpg`). The default is the
//! marble board with the classic pieces, 360 px.

use std::io::Read;

use howdah_arimaa::StartPosition;
use howdah_render::{Theme, board_ids, piece_set_ids, render, save};

fn usage() -> ! {
    eprintln!("usage: howdah-render [--board ID] [--pieces ID] [--size PX] [--flip] POSITION OUT");
    eprintln!("boards: {}", board_ids().join(", "));
    eprintln!("pieces: {}", piece_set_ids().join(", "));
    std::process::exit(2);
}

fn main() {
    let mut board = "marble".to_string();
    let mut pieces = "classic".to_string();
    let mut size = 360;
    let mut flip = false;
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--board" => board = args.next().unwrap_or_else(|| usage()),
            "--pieces" => pieces = args.next().unwrap_or_else(|| usage()),
            "--size" => size = args.next().and_then(|s| s.parse().ok()).unwrap_or_else(|| usage()),
            "--flip" => flip = true,
            "-h" | "--help" => usage(),
            _ => files.push(a),
        }
    }
    let [input, out] = &files[..] else { usage() };
    let mut text = String::new();
    let read = if input == "-" {
        std::io::stdin().read_to_string(&mut text).map(|_| ())
    } else {
        std::fs::read_to_string(input).map(|t| text = t)
    };
    if let Err(e) = read {
        eprintln!("can't read {input}: {e}");
        std::process::exit(1);
    }
    let text: String =
        text.lines().filter(|l| !l.trim_start().starts_with('#')).collect::<Vec<_>>().join("\n");
    let start = StartPosition::parse(&text).unwrap_or_else(|e| {
        eprintln!("{input}: {e}");
        std::process::exit(1);
    });
    let Some(theme) = Theme::load(&board, &pieces) else { usage() };
    if let Err(e) = save(render(&start.position, &theme, size, flip), out) {
        eprintln!("can't write {out}: {e}");
        std::process::exit(1);
    }
}
