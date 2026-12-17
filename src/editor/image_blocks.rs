//! Images inside a page (`BlockKind::Image`, ADR 0017).
//!
//! - `/image` asks for an image file; files dropped on a block of the page
//!   (from the Finder or Nautilus) go below that block: images as image
//!   blocks, other files as file blocks (see `file_blocks`). The core
//!   checks the image and keeps it, encrypted, in the workspace
//!   (`Workspace::add_image`); a HEIC photo is first turned into a JPEG, as
//!   for covers. The cursor then waits in the text block below the image.
//! - An image is drawn at its own width, at most the text's, never
//!   cropped: its height follows its proportions.
//! - An image is read and decoded when its block is drawn (the page's list
//!   only draws what is on screen), off the interface's thread, into a copy
//!   no wider than the page (see `decoded_images`). Until its image is read
//!   once, a block keeps a 16:9 place.

use std::path::{Path, PathBuf};

use atelier_core::{AssetId, BlockKind, EditKind, ImageKind, MAX_FILE_BYTES, check_image_address};
use gpui::{
    AnyElement, App, ClipboardEntry, ClipboardItem, Context, ExternalPaths, ObjectFit,
    PathPromptOptions, Pixels, Point, div, img, prelude::*, px,
};

use super::Editor;
use super::decoded_images::ImageUse;
use super::linked_images::light_copy;
use super::page_cover::{convert_heic_to_jpeg, is_heic};
use crate::theme;

/// The name of this computer, kept in the images and files added from it
/// so the block can say where they come from. Empty when it can't be told.
/// Asked once: the system is only asked the first time.
pub(super) fn computer_name() -> String {
    #[cfg(test)]
    return "Test computer".to_string();
    #[cfg(not(test))]
    {
        static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        NAME.get_or_init(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .and_then(|output| String::from_utf8(output.stdout).ok())
                .map(|name| name.trim().trim_end_matches(".local").to_string())
                .unwrap_or_default()
        })
        .clone()
    }
}

/// A file read from disk, before the workspace keeps it.
pub(super) enum ReadFile {
    /// An image (a HEIC photo already turned into a JPEG), with the name
    /// of the file it was read from, empty when it comes from elsewhere
    /// (the clipboard, an address).
    Image {
        bytes: Vec<u8>,
        name: String,
        /// The web address the image was dragged from, when a dropped
        /// file says so (ADR 0079): the image is then a linked image, and
        /// `bytes` are its light copy.
        source_address: Option<String>,
    },
    /// Any other file, with its name.
    Other { name: String, bytes: Vec<u8> },
}

impl ReadFile {
    /// An image that comes from no named file.
    pub(super) fn image(bytes: Vec<u8>) -> Self {
        Self::Image {
            bytes,
            name: String::new(),
            source_address: None,
        }
    }
}

/// A file the workspace kept, to place in the page.
enum KeptMedia {
    Image(AssetId, String),
    /// An image dragged from the web: its address, and its light copy.
    Linked(String, AssetId, String),
    File {
        file: AssetId,
        size: u64,
        name: String,
    },
}

/// Reads a file chosen or dropped by the user: an image (a HEIC photo is
/// turned into a JPEG), or any other file with its name. A file larger than
/// the workspace accepts is refused before being read.
pub(super) fn read_dropped_file(path: &Path) -> Result<ReadFile, String> {
    let name = path.file_name().map_or_else(
        || "File".to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let size = std::fs::metadata(path)
        .map_err(|error| format!("{name} can't be read: {error}"))?
        .len();
    if size > MAX_FILE_BYTES as u64 {
        return Err(format!(
            "{name} is {} MB, more than the {} MB allowed",
            size.div_ceil(1024 * 1024),
            MAX_FILE_BYTES / (1024 * 1024)
        ));
    }
    let bytes = std::fs::read(path).map_err(|error| format!("{name} can't be read: {error}"))?;
    if ImageKind::of(&bytes).is_some() {
        let source_address = web_address_of(path);
        Ok(ReadFile::Image {
            bytes,
            name,
            source_address,
        })
    } else if is_heic(&bytes) {
        convert_heic_to_jpeg(path).map(|bytes| ReadFile::Image {
            bytes,
            name,
            source_address: None,
        })
    } else {
        Ok(ReadFile::Other { name, bytes })
    }
}

/// Whether a file's name says it is an image the workspace keeps (a HEIC
/// photo is turned into one).
pub(super) fn is_image_file_name(path: &Path) -> bool {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    ["png", "jpg", "jpeg", "gif", "webp", "heic", "heif"].contains(&extension.as_str())
}

/// An image read from the clipboard, as a file to place: its bytes when
/// the workspace keeps its format, otherwise refused with the reason.
fn pasted_image(image: &gpui::Image) -> Result<ReadFile, String> {
    let bytes = image.bytes();
    if ImageKind::of(bytes).is_none() {
        return Err(format!(
            "this image can't be pasted ({:?} isn't kept: PNG, JPEG, GIF and WebP are)",
            image.format
        ));
    }
    Ok(ReadFile::Image {
        bytes: bytes.to_vec(),
        name: "Pasted image".to_string(),
        source_address: None,
    })
}

/// The web address a browser noted on a file it saved for a drag (the
/// "where from" tag macOS keeps), if it is one an image can be linked
/// from. Anything else, or any failure, gives `None`: the file is then
/// simply a copy.
fn web_address_of(path: &Path) -> Option<String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let tag = Command::new("xattr")
        .args(["-px", "com.apple.metadata:kMDItemWhereFroms"])
        .arg(path)
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let hex: String = String::from_utf8(tag.stdout)
        .ok()?
        .split_whitespace()
        .collect();
    let property_list: Vec<u8> = (0..hex.len() / 2)
        .map(|index| u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16))
        .collect::<Result<_, _>>()
        .ok()?;
    let mut converter = Command::new("plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    converter.stdin.take()?.write_all(&property_list).ok()?;
    let output = converter.wait_with_output().ok()?;
    let addresses: Vec<String> = serde_json::from_slice(&output.stdout).ok()?;
    addresses
        .into_iter()
        .find_map(|address| check_image_address(&address).ok())
}

impl Editor {
    /// `/image` and `/file`: asks for a file, then puts it at
    /// `block_index` (an image becomes an image block, anything else a file
    /// block).
    pub(super) fn choose_block_file(
        &mut self,
        block_index: usize,
        prompt: &'static str,
        cx: &mut Context<Self>,
    ) {
        let chosen_paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(paths))) = chosen_paths.await else {
                return;
            };
            editor
                .update(cx, |editor, cx| editor.add_files(block_index, paths, cx))
                .ok();
        })
        .detach();
    }

    /// Pasting an image or files into the page: an image copied from a
    /// browser (or any app) becomes an image block, files copied in the
    /// Finder are added as when dropped. Returns `false` (changing nothing)
    /// when the clipboard holds neither. An image in a format the
    /// workspace doesn't keep is refused with a notice.
    pub(super) fn paste_media(
        &mut self,
        clipboard: &ClipboardItem,
        cx: &mut Context<Self>,
    ) -> bool {
        let after = match self.selected_group() {
            Some(group) => group.end - 1,
            None => self.pane.caret.block,
        };
        let images: Vec<Result<ReadFile, String>> = clipboard
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(pasted_image(image)),
                _ => None,
            })
            .collect();
        let paths: Vec<PathBuf> = clipboard
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
                _ => None,
            })
            .flatten()
            .collect();
        if images.is_empty() && paths.is_empty() {
            return false;
        }
        if self.is_read_only() {
            return true;
        }
        if !images.is_empty() {
            self.place_media(after, images, cx);
        } else {
            self.add_files(after, paths, cx);
        }
        true
    }

    /// Whether files from another app can be dropped into the page's
    /// blocks: an ordinary page that can be written.
    pub(super) fn takes_dropped_files(&self) -> bool {
        !self.is_read_only() && !self.page().is_database() && !self.shows_whiteboard()
    }

    /// Files from another app dragged over the page, the mouse at
    /// `position` (`None` outside the page's area): the drop line follows,
    /// as for a dragged block, wherever the mouse is across the page.
    /// Over the title's area or the cover, there is no line: an image
    /// dropped there becomes the cover.
    pub(super) fn follow_file_drag(
        &mut self,
        position: Option<Point<Pixels>>,
        paths: &ExternalPaths,
        cx: &mut Context<Self>,
    ) {
        let holds_an_image = paths.paths().iter().any(|path| is_image_file_name(path));
        let before = position.and_then(|position| {
            let over_the_header = self
                .pane
                .block_list
                .bounds_for_item(0)
                .is_some_and(|title| position.y < title.bottom());
            if over_the_header {
                return None;
            }
            // Below the last row, or with no row under the mouse: at the end.
            Some(
                self.drop_index_at(position)
                    .unwrap_or(self.page().blocks.len()),
            )
        });
        if self.pane.file_drop_before != before
            || self.pane.dragged_files_hold_an_image != holds_an_image
        {
            self.pane.file_drop_before = before;
            self.pane.dragged_files_hold_an_image = holds_an_image;
            cx.notify();
        }
    }

    /// Files dropped on the page outside the title's area: they go where
    /// the drop line was, or after the last block.
    pub(super) fn drop_files_at_line(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let last = self.page().blocks.len() - 1;
        self.drop_files(last, paths, cx);
    }

    /// The drop line of files dragged from another app, above the list
    /// item `item_index`: its depth (that of the block above), `None` when
    /// it isn't there or nothing is being dragged any more.
    pub(super) fn file_drop_line_depth(&self, item_index: usize, cx: &App) -> Option<usize> {
        if !cx.has_active_drag() || self.pane.file_drop_before != Some(item_index) {
            return None;
        }
        let above = self.page().blocks.get(item_index.checked_sub(1)?)?;
        Some(if above.kind == BlockKind::Title {
            0
        } else {
            above.depth
        })
    }

    /// Files dropped on the page: they go where the drop line was (below
    /// the block above it), or below the block they were dropped on.
    pub(super) fn drop_files(
        &mut self,
        block_index: usize,
        paths: &ExternalPaths,
        cx: &mut Context<Self>,
    ) {
        let after = self
            .pane
            .file_drop_before
            .take()
            .map_or(block_index, |before| before.saturating_sub(1));
        self.add_files(after, paths.paths().to_vec(), cx);
    }

    /// Reads files off the interface's thread (converting HEIC photos),
    /// then puts them at `block_index`, one under the other, as one undo
    /// step. A file that can't be read is reported and skipped.
    fn add_files(&mut self, block_index: usize, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let page = self.pane.shown_page;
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
                    // The user may have opened another page meanwhile.
                    if editor.history.current_document() != page {
                        return;
                    }
                    editor.place_media(block_index, read, cx);
                })
                .ok();
        })
        .detach();
    }

    /// Puts images and files read from disk at `block_index`, one under
    /// the other, as one undo step, and the cursor in the text block below
    /// the last.
    pub(super) fn place_media(
        &mut self,
        block_index: usize,
        read: Vec<Result<ReadFile, String>>,
        cx: &mut Context<Self>,
    ) {
        let mut kept: Vec<KeptMedia> = Vec::new();
        for result in read {
            let added = result.and_then(|file| match file {
                ReadFile::Image {
                    bytes,
                    name,
                    source_address,
                } => {
                    // Dragged from a web page, an image is linked by
                    // default (ADR 0079); "Turn into" text gives the address.
                    let linked = source_address.filter(|_| self.linked_images_from_web);
                    let copy = if linked.is_some() {
                        light_copy(&bytes).unwrap_or_else(|| bytes.clone())
                    } else {
                        bytes
                    };
                    self.workspace
                        .add_image(copy)
                        .map(|image| match linked {
                            Some(address) => KeptMedia::Linked(address, image, name),
                            None => KeptMedia::Image(image, name),
                        })
                        .map_err(|error| error.to_string())
                }
                ReadFile::Other { name, bytes } => {
                    let size = bytes.len() as u64;
                    self.workspace
                        .add_file(bytes)
                        .map(|file| KeptMedia::File { file, size, name })
                        .map_err(|error| error.to_string())
                }
            });
            match added {
                Ok(media) => kept.push(media),
                Err(message) => self.show_notice(format!("A file wasn't added: {message}")),
            }
        }
        if kept.is_empty() {
            return cx.notify();
        }
        self.close_fields(cx);
        self.start_undo_step(EditKind::Other);
        let block_count = self.page().blocks.len();
        let mut after = block_index.min(block_count - 1);
        let (caret, first_placed) = self.edit_page(|page| {
            let computer = computer_name();
            let mut first_placed = None;
            for media in kept {
                let (placed, source_file) = match media {
                    KeptMedia::Image(image, name) => (page.place_image_block(after, image), name),
                    KeptMedia::Linked(address, image, name) => {
                        match page.place_linked_image_block(after, &address) {
                            Ok(index) => {
                                page.set_linked_image_preview(index, image);
                                (index, name)
                            }
                            Err(_) => (page.place_image_block(after, image), name),
                        }
                    }
                    KeptMedia::File { file, size, name } => (
                        page.place_file_block(after, file, size, &name),
                        String::new(),
                    ),
                };
                after = placed;
                let block = page.blocks[placed].id;
                first_placed.get_or_insert(block);
                page.set_media_origin(block, &source_file, &computer);
            }
            let caret = match page.blocks.get(after + 1) {
                Some(next) if next.kind.has_text() => Some(atelier_core::Caret::new(after + 1, 0)),
                _ => page.insert_block_after(after, BlockKind::Paragraph),
            };
            (caret, first_placed)
        });
        if let Some(caret) = caret {
            self.set_caret(caret, cx);
        }
        // The page shows what was just added, not the cursor below it.
        if let Some(block) = first_placed {
            self.reveal_placed_block(block);
        }
        cx.notify();
    }

    /// An image block: its image at its own width, at most the text's,
    /// never cropped. Before the image is decoded (or when it can't be), a
    /// grey frame keeps its place.
    pub(super) fn render_image_block(
        &self,
        block_index: usize,
        image: AssetId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.render_image_frame(
            block_index,
            self.decoded_images.copy(image, ImageUse::Block),
            self.decoded_images.natural_size(image),
            None,
            cx,
        )
    }

    /// The frame of an image block: `copy` at its own width, at most the
    /// text's, never cropped, its height following the proportions of
    /// `natural_size` (the image's size in pixels). Without a copy, a grey
    /// frame keeps the place (16:9 while the size isn't known), holding
    /// `placeholder` if there is one. Linked images (see `linked_images`)
    /// draw through it too.
    pub(super) fn render_image_frame(
        &self,
        block_index: usize,
        copy: Option<std::sync::Arc<gpui::RenderImage>>,
        natural_size: Option<(u32, u32)>,
        placeholder: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let natural_width = natural_size
            .filter(|(width, _)| *width > 0)
            .map(|(width, _)| width as f32);
        let layout = self.media_layout(block_index, natural_width);
        let height = match natural_size {
            Some((natural_width, natural_height)) if natural_width > 0 => {
                layout.width * natural_height as f32 / natural_width as f32
            }
            _ => layout.width * 9. / 16.,
        };
        let frame = div()
            .id(("image-block", block_index))
            .debug_selector(move || format!("image-block-{block_index}"))
            .h(px(height))
            .rounded(px(4.))
            .overflow_hidden();
        let picture = match copy {
            Some(copy) => frame.child(img(copy).size_full().object_fit(ObjectFit::Contain)),
            None => frame.bg(theme::palette(cx).hover).children(placeholder),
        };
        self.media_row(block_index, picture, layout, false, cx)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::open_editor_on;

    /// A tiny PNG: 2 pixels wide, 1 high.
    fn png() -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend_from_slice(&[0, 0, 0, 2, 0, 0, 0, 1]);
        bytes
    }

    #[gpui::test]
    fn an_image_goes_below_the_block_and_the_cursor_below_it(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        workspace.edit_page(page, |page| {
            page.blocks[1].text = "Day one".to_string();
        });
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.place_media(
                1,
                vec![Ok(ReadFile::image(png())), Ok(ReadFile::image(png()))],
                cx,
            );
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let kinds: Vec<bool> = editor
                .page()
                .blocks
                .iter()
                .map(|block| matches!(block.kind, BlockKind::Image { .. }))
                .collect();
            assert_eq!(kinds, [false, false, true, true, false]);
            assert_eq!(editor.pane.caret, Caret::new(4, 0));
        });
        assert!(cx.debug_bounds("image-block-2").is_some());
        // One undo step for both.
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks.len(), 2);
        });
    }

    #[gpui::test]
    fn quitting_deletes_a_file_whose_block_was_deleted(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("workspace.db");
        let open = || Workspace::open(atelier_core::SqlitePageStore::open(&path).unwrap()).unwrap();
        let mut workspace = open();
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            let archive = ReadFile::Other {
                name: "Photos.zip".to_string(),
                bytes: b"PK archive".to_vec(),
            };
            editor.place_media(1, vec![Ok(archive)], cx);
        });
        let archive = editor.read_with(cx, |editor, _| editor.page().block_assets()[0]);
        // Deleted, and undo could still bring it back while the app runs.
        editor.update(cx, |editor, cx| {
            editor.start_undo_step(EditKind::Other);
            editor.edit_page(|page| {
                page.blocks
                    .retain(|block| !matches!(block.kind, BlockKind::File { .. }));
            });
            editor.set_caret(Caret::new(1, 0), cx);
            cx.notify();
        });
        // Quitting closes the window: done from the app, not the window.
        let app: &mut TestAppContext = cx;
        app.update(|cx| cx.shutdown());
        assert!(
            open().asset(archive).is_none(),
            "gone from the database once the app quit"
        );
    }

    #[gpui::test]
    fn a_file_that_is_not_an_image_is_reported(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.place_media(1, vec![Ok(ReadFile::image(b"plain text".to_vec()))], cx);
        });
        editor.read_with(cx, |editor, _| {
            assert!(editor.notice.is_some());
            assert!(editor.page().images().is_empty());
        });
    }

    #[gpui::test]
    fn the_image_keeps_its_proportions_and_the_text_width(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        // 2000 by 1000 pixels: wider than the text.
        let mut wide = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        wide.extend_from_slice(&[0, 0, 7, 208, 0, 0, 3, 232]);
        editor.update(cx, |editor, cx| {
            editor.place_media(1, vec![Ok(ReadFile::image(wide))], cx);
        });
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        cx.run_until_parked();
        let bounds = cx.debug_bounds("image-block-1").unwrap();
        let text_width = theme::PAGE_WIDTH - 2. * theme::PAGE_SIDE_PADDING;
        assert!((bounds.size.width - px(text_width)).abs() < px(1.));
        assert!((bounds.size.height - px(text_width / 2.)).abs() < px(1.));
    }
}
