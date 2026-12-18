//! `--stress-previews`: a generated page full of whiteboard previews, to
//! measure how smoothly a page scrolls past them and how fast it opens. It
//! lives in memory only, so it never mixes with real notes.
//!
//! - `n` previews (`--stress-previews <n>`, 12 by default), each followed
//!   by a stretch of text, so the page is long enough to scroll through.
//! - Each shows the whole of its board: a hundred joined shapes and 1,500
//!   strokes, seen from afar as they are in a small frame.
//! - Every fourth one shows the big board of `--stress-whiteboard` instead
//!   (20,000 strokes, shared by those previews), where the levels of
//!   detail matter most.
//!
//! ```text
//! cargo run --release -- --stress-previews 12 --scroll-test
//! ```

use std::time::Instant;

use atelier_core::{Block, BlockKind, DocumentId, Workspace};

use crate::perf;
use crate::stress_whiteboard::{DEFAULT_STROKE_COUNT, add_handwriting, add_joined_shapes};

/// Previews when `--stress-previews` has no number.
const DEFAULT_PREVIEW_COUNT: usize = 12;

/// Strokes on each ordinary board.
const MEDIUM_STROKE_COUNT: usize = 1_500;

/// Every this many previews, one shows the big board.
const BIG_BOARD_EVERY: usize = 4;

/// Paragraphs of text under each preview (about a thousand pixels).
const TEXT_BETWEEN_PREVIEWS: usize = 30;

/// The number of previews asked on the command line, `None` without
/// `--stress-previews`.
pub fn preview_count_from_args(args: &[String]) -> Option<usize> {
    let position = args.iter().position(|arg| arg == "--stress-previews")?;
    Some(
        args.get(position + 1)
            .and_then(|count| count.parse().ok())
            .unwrap_or(DEFAULT_PREVIEW_COUNT),
    )
}

/// Builds the workspace, and returns it with its page of previews.
pub fn build(preview_count: usize) -> (Workspace, DocumentId) {
    let started = Instant::now();
    let built = build_with(preview_count, DEFAULT_STROKE_COUNT, MEDIUM_STROKE_COUNT);
    perf::report("building the previews workspace", started.elapsed());
    built
}

/// [`build`] with the strokes of the big board and of the ordinary ones
/// chosen (small ones keep the tests fast).
fn build_with(
    preview_count: usize,
    big_stroke_count: usize,
    medium_stroke_count: usize,
) -> (Workspace, DocumentId) {
    let mut workspace = Workspace::new();
    let page = workspace.create_page("Previews");
    let big_board = workspace.create_whiteboard("Big board");
    workspace.edit_whiteboard(big_board, |board| {
        add_joined_shapes(board);
        add_handwriting(board, big_stroke_count);
    });
    let boards: Vec<DocumentId> = (0..preview_count)
        .map(|index| {
            if (index + 1) % BIG_BOARD_EVERY == 0 {
                return big_board;
            }
            let board = workspace.create_whiteboard(format!("Board {}", index + 1));
            workspace.edit_whiteboard(board, |board| {
                add_joined_shapes(board);
                add_handwriting(board, medium_stroke_count);
            });
            board
        })
        .collect();
    workspace.edit_page(page, |page| {
        page.blocks.truncate(1);
        page.blocks
            .extend((0..preview_count * TEXT_BETWEEN_PREVIEWS).map(|line| {
                Block::new(
                    BlockKind::Paragraph,
                    format!("Line {line}: some text between two previews of whiteboards."),
                )
            }));
    });
    // From the last to the first, so a preview placed leaves the places of
    // the ones before it where they were.
    for (index, &board) in boards.iter().enumerate().rev() {
        workspace
            .place_whiteboard_embed(page, index * TEXT_BETWEEN_PREVIEWS, board, None)
            .expect("the boards were just created");
    }
    (workspace, page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_comes_from_the_command_line() {
        let args = |list: &[&str]| list.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        assert_eq!(preview_count_from_args(&args(&["atelier"])), None);
        assert_eq!(
            preview_count_from_args(&args(&["atelier", "--stress-previews"])),
            Some(DEFAULT_PREVIEW_COUNT)
        );
        assert_eq!(
            preview_count_from_args(&args(&[
                "atelier",
                "--stress-previews",
                "40",
                "--scroll-test"
            ])),
            Some(40)
        );
    }

    #[test]
    fn the_page_holds_every_preview_spread_through_its_text() {
        let (mut workspace, page) = build_with(8, 10, 10);
        let blocks = &workspace.open_page(page).unwrap().blocks;
        let previews: Vec<usize> = blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| matches!(block.kind, BlockKind::WhiteboardEmbed { .. }))
            .map(|(index, _)| index)
            .collect();
        assert_eq!(previews.len(), 8);
        // Text between each, and the last one is followed by text too.
        assert!(previews.windows(2).all(|pair| pair[1] - pair[0] > 1));
        assert!(previews.last().is_some_and(|&last| last < blocks.len() - 1));
    }

    #[test]
    fn every_fourth_preview_shows_the_shared_big_board() {
        let (mut workspace, page) = build_with(8, 10, 10);
        let boards: Vec<DocumentId> = workspace
            .open_page(page)
            .unwrap()
            .blocks
            .iter()
            .filter_map(|block| match block.kind {
                BlockKind::WhiteboardEmbed { whiteboard, .. } => Some(whiteboard),
                _ => None,
            })
            .collect();
        assert_eq!(boards[3], boards[7]);
        let mut distinct = boards.clone();
        distinct.sort_by_key(|board| board.0);
        distinct.dedup();
        // Six boards of their own, and the big one.
        assert_eq!(distinct.len(), 7);
    }
}
