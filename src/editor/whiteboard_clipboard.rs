//! Copying on a whiteboard, and bringing things onto it: the clipboard,
//! files and images (ADR 0067).
//!
//! - Cmd+C, Cmd+X and Cmd+V carry the selection, inside a board and from a
//!   board to another. Other apps get the texts. Cmd+D duplicates in place;
//!   Option held while dragging moves a copy (see `whiteboard_gestures`).
//! - A copied page or database is copied with its content; a whiteboard
//!   becomes a link to it (the core decides, see
//!   `Workspace::paste_on_whiteboard`).
//! - Cmd+V also places what comes from elsewhere: an image, files, the
//!   address of an image, or a text, as a free text.
//! - What is pasted goes under the pointer, or in the middle of the view.
//! - An image on a board is always a copy kept in the workspace. An image
//!   given by its address is downloaded once: the board still shows it
//!   offline, and looking at the board tells nobody.

use std::path::PathBuf;

use atelier_core::{
    BlockFont, BoardText, BoardTextSize, CanvasOffset, CanvasPoint, CanvasRect, CanvasSize,
    DocumentId, ElementId, ElementKind, FILE_CARD_SIZE, GRID_STEP, ImageKind, MAX_IMAGE_BYTES,
    OptionColor, WhiteboardElement, decode_board_clip, encode_board_clip, image_size,
};
use gpui::{
    ClipboardEntry, ClipboardItem, Context, ExternalPaths, PathPromptOptions, Pixels, Point,
};

use super::Editor;
use super::image_blocks::{ReadFile, read_dropped_file};
use super::whiteboard_text::free_text_size;
use crate::network::NetworkClient;
use crate::theme;

/// The endings of an address that is an image's: pasted, it shows the
/// image rather than the address.
const IMAGE_ENDINGS: [&str; 5] = [".png", ".jpg", ".jpeg", ".gif", ".webp"];

/// The size an image of `natural` pixels takes on a board: at most
/// [`theme::BOARD_IMAGE_MAX_SIDE`] on its longer side, never bigger than it
/// is, its width on the grid and its proportions kept.
fn image_size_on_board(natural: Option<(u32, u32)>) -> CanvasSize {
    let largest = theme::BOARD_IMAGE_MAX_SIDE;
    let (width, height) = match natural {
        Some((width, height)) if width > 0 && height > 0 => (width as f32, height as f32),
        _ => (largest, largest * 0.75),
    };
    let scale = (largest / width.max(height)).min(1.);
    let shown_width = (width * scale / GRID_STEP).round().max(1.) * GRID_STEP;
    CanvasSize::new(shown_width, (shown_width * height / width).max(GRID_STEP))
}

/// `typed` as the address to download, when it can be one.
fn image_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains(char::is_whitespace) {
        return None;
    }
    Some(if typed.contains("://") {
        typed.to_string()
    } else {
        format!("https://{typed}")
    })
}

/// Whether a pasted text is the address of an image.
fn reads_as_image_address(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    let path = text.split(['?', '#']).next().unwrap_or_default();
    text.starts_with("https://")
        && !text.contains(char::is_whitespace)
        && IMAGE_ENDINGS.iter().any(|ending| path.ends_with(ending))
}

impl Editor {
    // --- Copying -------------------------------------------------------------------

    /// Cmd+C on a board: the clipboard gets the selection, and its texts
    /// for other apps. Returns `false` without a selection.
    pub(super) fn copy_from_board(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((board, selected)) = self.board_selection() else {
            return false;
        };
        let Some(board) = self
            .workspace
            .whiteboard(board)
            .filter(|_| !selected.is_empty())
        else {
            return false;
        };
        let clip = board.copy(&selected);
        // An image on its own is copied as the picture itself.
        if clip.strokes.is_empty()
            && let [element] = clip.elements.as_slice()
            && let ElementKind::Image { image } = element.kind
            && self.copy_image(image, encode_board_clip(&clip), cx)
        {
            return true;
        }
        let texts: Vec<String> = clip
            .elements
            .iter()
            .filter_map(|element| match element.shown_document() {
                Some(document) => Some(self.mention_title(document)),
                None => element.text().map(str::to_string),
            })
            .filter(|text| !text.is_empty())
            .collect();
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
            texts.join("\n"),
            encode_board_clip(&clip),
        ));
        true
    }

    /// Cmd+X on a board. Returns `false` without a selection.
    pub(super) fn cut_from_board(&mut self, cx: &mut Context<Self>) -> bool {
        if self.editable_board_selection().is_none() {
            return false;
        }
        self.copy_from_board(cx) && self.trash_selected_cards(cx)
    }

    /// Cmd+D on a board: copies of the selection, a little lower and to the
    /// right. Returns `false` without a selection.
    pub(super) fn duplicate_on_board(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((_, selected)) = self.editable_board_selection() else {
            return false;
        };
        let aside = CanvasOffset::new(2. * GRID_STEP, 2. * GRID_STEP);
        self.copy_on_board(&selected, aside, cx);
        true
    }

    /// Puts copies of `elements` on their own board, `offset` away, and
    /// selects them. One undo step.
    pub(super) fn copy_on_board(
        &mut self,
        elements: &[ElementId],
        offset: CanvasOffset,
        cx: &mut Context<Self>,
    ) {
        let Some(board) = self.pane.whiteboard.as_ref().map(|view| view.id) else {
            return;
        };
        let Some(clip) = self
            .workspace
            .whiteboard(board)
            .map(|board| board.copy(elements))
        else {
            return;
        };
        self.start_whiteboard_undo_step(board);
        let copies = self.workspace.paste_on_whiteboard(board, &clip, offset);
        if let Some(view) = &mut self.pane.whiteboard {
            view.selected = copies;
        }
        cx.notify();
    }

    // --- Pasting -------------------------------------------------------------------

    /// Where what is pasted goes: under the pointer when it is over the
    /// canvas, else in the middle of the view.
    fn paste_place(&self) -> Option<CanvasPoint> {
        let view = self.pane.whiteboard.as_ref()?;
        let bounds = view.canvas_bounds()?;
        let position = view
            .pointer
            .filter(|&pointer| bounds.contains(&pointer) && !self.pointer_is_on_sidebar(pointer))
            .unwrap_or(bounds.center());
        view.canvas_point(position)
    }

    /// Cmd+V on a board. Returns `false` when the keys don't go to a board.
    pub(super) fn paste_on_board(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((board, _)) = self.board_selection() else {
            return false;
        };
        if self.is_read_only() {
            return true;
        }
        let (Some(place), Some(clipboard)) = (self.paste_place(), cx.read_from_clipboard()) else {
            return true;
        };
        if let Some(clip) = self
            .copied_content(&clipboard)
            .and_then(|content| decode_board_clip(&content))
        {
            let Some(bounds) = clip.bounds() else {
                return true;
            };
            let centre = bounds.centre();
            let corner = CanvasPoint::new(
                place.x + bounds.origin.x - centre.x,
                place.y + bounds.origin.y - centre.y,
            )
            .on_grid();
            let mut offset = bounds.origin.offset_to(corner);
            // Pasted twice at the same place, the second copy is put aside:
            // exactly over the first one, it wouldn't show.
            if let (Some(board), Some(first)) =
                (self.workspace.whiteboard(board), clip.elements.first())
            {
                while board
                    .elements
                    .iter()
                    .any(|element| element.frame == first.frame.moved_by(offset))
                {
                    offset = CanvasOffset::new(offset.x + GRID_STEP, offset.y + GRID_STEP);
                }
            }
            self.start_whiteboard_undo_step(board);
            let mut pasted = self.workspace.paste_on_whiteboard(board, &clip, offset);
            let left_out = self.elements_without_asset(board, &pasted);
            if !left_out.is_empty() {
                self.workspace.remove_from_whiteboard(board, &left_out);
                pasted.retain(|element| !left_out.contains(element));
                self.show_left_out_notice(cx);
            }
            if let Some(view) = &mut self.pane.whiteboard {
                view.selected = pasted;
            }
            cx.notify();
            return true;
        }
        let images: Vec<Result<ReadFile, String>> = clipboard
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(Ok(ReadFile::image(image.bytes().to_vec()))),
                _ => None,
            })
            .collect();
        if !images.is_empty() {
            self.place_board_files(board, place, images, cx);
            return true;
        }
        let paths: Vec<PathBuf> = clipboard
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
                _ => None,
            })
            .flatten()
            .collect();
        if !paths.is_empty() {
            self.add_board_files(board, place, paths, cx);
            return true;
        }
        let text = clipboard.text().unwrap_or_default();
        if reads_as_image_address(&text) {
            self.download_board_image(board, place, &text, cx);
        } else if !text.trim().is_empty() {
            self.place_board_text(board, place, text, cx);
        }
        true
    }

    /// A pasted text becomes a free text.
    fn place_board_text(
        &mut self,
        board: DocumentId,
        place: CanvasPoint,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let size = BoardTextSize::Medium;
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let box_size = free_text_size(
            &text,
            BlockFont::Sans,
            size.in_canvas_units(),
            theme::BOARD_TEXT_WRAP_WIDTH,
            cx,
        );
        let element = WhiteboardElement::new(
            ElementKind::Text(BoardText {
                text,
                size,
                color: OptionColor::Default,
                font: BlockFont::Sans,
            }),
            CanvasRect::new(place.on_grid(), box_size),
        );
        self.add_to_board(board, vec![element], cx);
    }

    /// Adds `elements` to `board` in one undo step, and selects them when it
    /// is the one shown.
    fn add_to_board(
        &mut self,
        board: DocumentId,
        elements: Vec<WhiteboardElement>,
        cx: &mut Context<Self>,
    ) {
        self.start_whiteboard_undo_step(board);
        let added = self.workspace.edit_whiteboard(board, |board| {
            elements
                .into_iter()
                .map(|element| board.add_element(element))
                .collect::<Vec<_>>()
        });
        if let Some(view) = &mut self.pane.whiteboard
            && view.id == board
        {
            view.selected = added.unwrap_or_default();
        }
        cx.notify();
    }

    // --- Files and images -------------------------------------------------------------

    /// "Choose a file…": asks for files, then places them from `corner`.
    pub(super) fn choose_board_files(&mut self, corner: CanvasPoint, cx: &mut Context<Self>) {
        let Some(board) = self.pane.whiteboard.as_ref().map(|view| view.id) else {
            return;
        };
        let chosen_paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add to the whiteboard".into()),
        });
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(paths))) = chosen_paths.await else {
                return;
            };
            editor
                .update(cx, |editor, cx| {
                    editor.add_board_files(board, corner, paths, cx);
                })
                .ok();
        })
        .detach();
    }

    /// Files dropped on the board, where the pointer is.
    pub(super) fn drop_files_on_board(
        &mut self,
        paths: &ExternalPaths,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.is_read_only() {
            return;
        }
        self.focus_pane(false, cx);
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        if let Some(place) = view.canvas_point(position) {
            self.add_board_files(view.id, place, paths.paths().to_vec(), cx);
        }
    }

    /// Reads files off the interface's thread, then places them.
    fn add_board_files(
        &mut self,
        board: DocumentId,
        corner: CanvasPoint,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let read = cx.background_executor().spawn(async move {
            paths
                .iter()
                .map(|path| read_dropped_file(path))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |editor, cx| {
            let read = read.await;
            editor
                .update(cx, |editor, cx| {
                    editor.place_board_files(board, corner, read, cx);
                })
                .ok();
        })
        .detach();
    }

    /// Keeps files in the workspace and places them on `board`, one under
    /// the other from `corner`: an image shows itself, another file its name
    /// and size. A file that can't be kept is reported and skipped.
    pub(super) fn place_board_files(
        &mut self,
        board: DocumentId,
        corner: CanvasPoint,
        files: Vec<Result<ReadFile, String>>,
        cx: &mut Context<Self>,
    ) {
        let mut elements = Vec::new();
        let mut corner = corner.on_grid();
        for file in files {
            let kept = file.and_then(|file| match file {
                ReadFile::Image { bytes, .. } => {
                    let size = image_size_on_board(image_size(&bytes));
                    self.workspace
                        .add_image(bytes)
                        .map(|image| (ElementKind::Image { image }, size))
                        .map_err(|error| error.to_string())
                }
                ReadFile::Other { name, bytes } => {
                    let size = bytes.len() as u64;
                    self.workspace
                        .add_file(bytes)
                        .map(|file| (ElementKind::File { file, name, size }, FILE_CARD_SIZE))
                        .map_err(|error| error.to_string())
                }
            });
            match kept {
                Ok((kind, size)) => {
                    let frame = CanvasRect::new(corner, size);
                    corner = CanvasPoint::new(corner.x, frame.bottom() + GRID_STEP).on_grid();
                    elements.push(WhiteboardElement::new(kind, frame));
                }
                Err(message) => self.show_notice(format!("A file wasn't added: {message}")),
            }
        }
        if elements.is_empty() {
            return cx.notify();
        }
        self.add_to_board(board, elements, cx);
    }

    /// Enter in the field of an image's address: downloads the image and
    /// places it in the middle of the view. Returns `false` when the field
    /// isn't open.
    pub(super) fn confirm_image_address(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        let Some(field) = view.image_address.take() else {
            return false;
        };
        view.popover = None;
        let board = view.id;
        let place = view
            .canvas_bounds()
            .map(|bounds| view.camera.to_canvas(bounds.center(), bounds));
        if let Some(place) = place {
            self.download_board_image(board, place, field.text(), cx);
        }
        cx.notify();
        true
    }

    /// Downloads the image at `typed_address` off the interface's thread,
    /// then keeps it and places it on `board`.
    fn download_board_image(
        &mut self,
        board: DocumentId,
        place: CanvasPoint,
        typed_address: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(address) = image_address(typed_address) else {
            self.show_notice("This isn't the address of an image");
            return;
        };
        let download = cx.background_executor().spawn(async move {
            let bytes = NetworkClient::new()
                .fetch_image(&address, MAX_IMAGE_BYTES as u64)
                .map_err(|error| error.to_string())?;
            if ImageKind::of(&bytes).is_none() {
                return Err("there is no image at this address".to_string());
            }
            Ok(ReadFile::image(bytes))
        });
        cx.spawn(async move |editor, cx| {
            let downloaded = download.await;
            editor
                .update(cx, |editor, cx| {
                    editor.place_board_files(board, place, vec![downloaded], cx);
                })
                .ok();
        })
        .detach();
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A PNG of 2 × 2 pixels.
    pub(in crate::editor) fn small_image() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 80, 80, 255]))
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encoded in memory");
        bytes
    }

    #[test]
    fn a_big_image_is_scaled_down_and_keeps_its_proportions() {
        let size = image_size_on_board(Some((4000, 2000)));
        assert!(size.width <= theme::BOARD_IMAGE_MAX_SIDE);
        assert_eq!(size.width % GRID_STEP, 0.);
        assert!((size.width / size.height - 2.).abs() < 0.001);
    }

    #[test]
    fn a_small_image_is_not_blown_up() {
        assert_eq!(
            image_size_on_board(Some((36, 36))),
            CanvasSize::new(36., 36.)
        );
    }

    #[test]
    fn only_the_address_of_an_image_is_pasted_as_one() {
        assert!(reads_as_image_address(
            "https://example.com/garden.PNG?width=20"
        ));
        assert!(!reads_as_image_address("https://example.com/garden"));
        assert!(!reads_as_image_address("See https://example.com/a.png"));
        assert!(!reads_as_image_address("garden.png"));
    }

    #[test]
    fn an_address_typed_without_its_start_is_completed() {
        assert_eq!(
            image_address(" example.com/a.png ").as_deref(),
            Some("https://example.com/a.png")
        );
        assert_eq!(image_address("two words"), None);
    }
}
