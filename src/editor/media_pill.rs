//! The pill of options over an image, a linked image or a file in a page
//! (ADR 0080): where it sits, how wide it is, saving a copy, keeping the
//! full size of a linked image, and a small card of details.
//!
//! - A pill at the frame's top-right corner (above it for a file, which is
//!   a thin row), shown while the pointer is over the block, holds:
//!   alignment (left, centre, right, full width), "Save a copy…", for a
//!   linked image the keep-full-size toggle, and a "more" menu (copy,
//!   duplicate, delete, then the details).
//! - **Resizing** is by the width only, dragging a side edge of the block:
//!   an image's height follows its proportions. The block follows the
//!   pointer between the core's smallest width and the text's width, and is
//!   saved when the button is released (one undo step). Escape puts it
//!   back; a double click on an edge gives it back its natural size.
//! - **Details** are at the end of the "more" menu: the size in bytes and
//!   in pixels, what the workspace keeps (full size, light copy), and where
//!   it comes from: the address (a click opens it) or the file's name and
//!   the computer it was added on.
//!
//! The layout and the origin are saved in `Block::media`, nothing else.

use std::path::Path;

use atelier_core::{
    AssetId, BlockId, BlockKind, BlockMedia, EditKind, EmbedAlign, ImageKind, MAX_IMAGE_BYTES,
    image_size,
};
use gpui::{
    AnyElement, Context, CursorStyle, MouseButton, MouseDownEvent, Pixels, Point, SharedString,
    Stateful, Window, canvas, div, point, prelude::*, px, svg,
};

use super::Editor;
use super::file_blocks::{readable_size, safe_file_name, write_file_copy};
use super::image_blocks::{ReadFile, computer_name, is_image_file_name, read_dropped_file};
use super::menu::{self, Shortcut};
use super::preview_resize::{EDGE_THICKNESS, Side, handle_sides};
use super::tooltip;
use super::whiteboard_previews::{ALIGNMENTS, alignment_icon};
use crate::network::NetworkClient;
use crate::theme;

/// Size of a button of the pill, in pixels.
const PILL_BUTTON_SIZE: f32 = 28.;

/// Room between the pill and the frame's corner.
const PILL_INSET: f32 = 8.;

/// How far above a file's row its pill floats.
const FILE_PILL_RISE: f32 = 34.;

/// Which menu of the pill is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MediaMenuKind {
    /// Where the block sits in the text.
    Alignment,
    /// Copy, duplicate, delete, and the details.
    More,
}

/// Where a media block comes from, as the details say it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum MediaSource {
    /// Nothing is known: added before the origin was recorded, or pasted.
    #[default]
    Unknown,
    /// An image shown from a web address.
    Address(String),
    /// A file of a computer, either of them may be empty.
    File { name: String, computer: String },
}

/// What the details of a block say, read when its menu opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct MediaDetails {
    /// The size in bytes of what the workspace keeps.
    size: Option<u64>,
    /// The size in pixels, for an image.
    dimensions: Option<(u32, u32)>,
    /// What the workspace keeps, in words.
    stored: &'static str,
    /// Where it comes from.
    source: MediaSource,
}

/// The menu of a media pill while it is open.
#[derive(Clone, Debug)]
pub(super) struct MediaMenu {
    /// The media block.
    block: BlockId,
    /// Which menu of the pill.
    kind: MediaMenuKind,
    /// Where it opens, in the window.
    position: Point<Pixels>,
    /// The details shown at the end of the "more" menu.
    details: MediaDetails,
}

/// How a media block is laid out in the text, as drawn now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MediaLayout {
    /// Where it sits.
    pub(super) align: EmbedAlign,
    /// Its width in pixels.
    pub(super) width: f32,
}

/// A side edge of a media block being dragged.
#[derive(Clone, Copy, Debug)]
pub(super) struct MediaResize {
    /// The media block.
    block: BlockId,
    /// The edge held.
    side: Side,
    /// Its alignment when the drag started.
    start_align: EmbedAlign,
    /// Where the mouse was pressed, horizontally.
    start_mouse: Pixels,
    /// Its width as drawn when the drag started.
    start_width: f32,
    /// The widest it can be: the text's width.
    room: f32,
    /// Its width now.
    width: f32,
}

impl MediaResize {
    /// The alignment to show and save now: dragging a side of a full-width
    /// block makes it a left-aligned one, unless it is back to its width.
    fn align(&self) -> EmbedAlign {
        if self.start_align == EmbedAlign::Full && self.width != self.start_width {
            EmbedAlign::Left
        } else {
            self.start_align
        }
    }

    /// The width to save now: `None` while a full-width block is untouched.
    fn saved_width(&self, saved: Option<u16>) -> Option<u16> {
        if self.start_align == EmbedAlign::Full && self.width == self.start_width {
            saved
        } else {
            Some(self.width.round() as u16)
        }
    }
}

/// A width when `side` is dragged by `moved` pixels from `start_width`,
/// within the core's smallest width and `room`. A centred block changes
/// twice as fast as the pointer, so it stays in the middle.
fn dragged_width(side: Side, align: EmbedAlign, start_width: f32, moved: f32, room: f32) -> f32 {
    let direction = if side == Side::Right { 1. } else { -1. };
    let rate = if align == EmbedAlign::Centre { 2. } else { 1. };
    let smallest = f32::from(BlockMedia::MIN_WIDTH);
    let biggest = room.min(f32::from(BlockMedia::MAX_WIDTH)).max(smallest);
    (start_width + direction * rate * moved).clamp(smallest, biggest)
}

/// The name a saved copy of an image gets: its file's, else the last part of
/// its address, else "Image". It always ends with an image's extension (the
/// one of its `kind`): without it, the system can't tell what the file is.
fn default_image_name(source_name: &str, address: &str, kind: Option<ImageKind>) -> String {
    let extension = match kind {
        Some(ImageKind::Png) => "png",
        Some(ImageKind::Jpeg) => "jpg",
        Some(ImageKind::Gif) => "gif",
        Some(ImageKind::Webp) => "webp",
        None => "img",
    };
    let from_address = address
        .split(['?', '#'])
        .next()
        .and_then(|path| path.rsplit('/').next())
        .filter(|last| last.contains('.'));
    let name = if source_name.is_empty() {
        from_address.unwrap_or("Image")
    } else {
        source_name
    };
    let path = Path::new(name);
    // A HEIC photo was turned into a JPEG when it was added.
    let was_heic = path
        .extension()
        .is_some_and(|old| old.eq_ignore_ascii_case("heic") || old.eq_ignore_ascii_case("heif"));
    if was_heic && kind.is_some() {
        return path.with_extension(extension).display().to_string();
    }
    if is_image_file_name(path) {
        name.to_string()
    } else {
        format!("{name}.{extension}")
    }
}

impl Editor {
    /// How the media block at `block_index` is laid out: its alignment and
    /// its width, the one being dragged if it is this block. `natural` is
    /// the width an image has when it was never resized (its own width), or
    /// `None` for a file, which fills the text.
    pub(super) fn media_layout(&self, block_index: usize, natural: Option<f32>) -> MediaLayout {
        let block = &self.page().blocks[block_index];
        let room = self.preview_room(block_index);
        let media = block.media.clone().unwrap_or_default();
        if let Some(resize) = self.media_resize.filter(|resize| resize.block == block.id) {
            return MediaLayout {
                align: resize.align(),
                width: resize.width,
            };
        }
        let width = match (media.align, media.width) {
            (EmbedAlign::Full, _) => room,
            (_, Some(saved)) => f32::from(saved).min(room),
            (_, None) => natural.unwrap_or(room).min(room),
        };
        MediaLayout {
            align: media.align,
            width: width.max(f32::from(BlockMedia::MIN_WIDTH).min(room)),
        }
    }

    /// The row holding a media block's `picture`, placed by its layout,
    /// with its pill and its resize edges. `picture` is already as wide as
    /// `layout` says. `over_a_row` puts the pill above the picture instead
    /// of inside it (a file's row is too thin).
    pub(super) fn media_row(
        &self,
        block_index: usize,
        picture: Stateful<gpui::Div>,
        layout: MediaLayout,
        over_a_row: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let block = &self.page().blocks[block_index];
        let row = div().w_full().py(px(6.)).flex();
        let row = match layout.align {
            EmbedAlign::Left | EmbedAlign::Full => row.justify_start(),
            EmbedAlign::Centre => row.justify_center(),
            EmbedAlign::Right => row.justify_end(),
        };
        let group = SharedString::from(format!("media-group-{block_index}"));
        let pill =
            self.render_media_pill(block_index, block.id, layout.align, &group, over_a_row, cx);
        let handles = self.render_media_handles(block.id, block_index, layout.align, cx);
        // The pill and the edges sit beside the picture, not in it: a
        // narrow picture clips what is inside its frame.
        row.child(
            div()
                .id(("media-block", block_index))
                .group(group)
                .relative()
                .flex_none()
                .w(px(layout.width))
                .max_w_full()
                .child(picture.w_full())
                .child(pill)
                .children(handles),
        )
        .into_any_element()
    }

    /// The pill of options: faded out until the pointer is over the block
    /// (or one of its menus is open). Nothing in a read-only page.
    fn render_media_pill(
        &self,
        block_index: usize,
        block: BlockId,
        align: EmbedAlign,
        group: &SharedString,
        over_a_row: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.is_read_only() {
            return div().into_any_element();
        }
        let is_menu_open = self
            .media_menu
            .as_ref()
            .is_some_and(|menu| menu.block == block);
        let button = |id: &'static str,
                      icon: &'static str,
                      caption: &'static str,
                      is_on: bool,
                      cx: &mut Context<Self>| {
            div()
                .id((id, block_index))
                .debug_selector(move || format!("{id}-{block_index}"))
                .size(px(PILL_BUTTON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme::HOVER_ROW_RADIUS))
                .cursor(CursorStyle::PointingHand)
                .when(is_on, |button| button.bg(theme::palette(cx).selected_row))
                .hover(|button| button.bg(theme::palette(cx).selected_row))
                .tooltip(tooltip::plain(caption))
                .child(
                    svg()
                        .path(icon)
                        .size(px(16.))
                        .text_color(theme::palette(cx).text),
                )
        };
        let alignment = button("media-align", alignment_icon(align), "Alignment", false, cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    editor.open_media_menu(block, MediaMenuKind::Alignment, event.position, cx);
                }),
            );
        let save = button(
            "media-save",
            "icons/download.svg",
            "Save a copy…",
            false,
            cx,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |editor, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                editor.save_media_copy(block, cx);
            }),
        );
        let keeps_full_size = matches!(
            self.page().blocks[block_index].kind,
            BlockKind::LinkedImage { full: Some(_), .. }
        );
        let full_size = matches!(
            self.page().blocks[block_index].kind,
            BlockKind::LinkedImage { .. }
        )
        .then(|| {
            let caption = if keeps_full_size {
                "Use light copy only"
            } else {
                "Keep full-size copy"
            };
            button(
                "media-full-size",
                "icons/scaling.svg",
                caption,
                keeps_full_size,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    editor.toggle_full_size_copy(block, cx);
                }),
            )
        });
        let more = button("media-more", "icons/ellipsis.svg", "More", false, cx).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                editor.open_media_menu(block, MediaMenuKind::More, event.position, cx);
            }),
        );
        let palette = theme::palette(cx);
        div()
            .absolute()
            .when(over_a_row, |pill| pill.top(px(-FILE_PILL_RISE)))
            .when(!over_a_row, |pill| pill.top(px(PILL_INSET)))
            .right(px(if over_a_row { 0. } else { PILL_INSET }))
            .p(px(2.))
            .flex()
            .gap(px(2.))
            .rounded(px(theme::HOVER_ROW_RADIUS + 2.))
            .bg(palette.surface)
            .border_1()
            .border_color(palette.stroke)
            .shadow(vec![palette.overlay_shadow(0.5)])
            .opacity(if is_menu_open { 1. } else { 0. })
            .group_hover(group.clone(), |pill| pill.opacity(1.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(alignment)
            .child(save)
            .children(full_size)
            .child(more)
            .into_any_element()
    }

    // --- Menus ------------------------------------------------------------------

    /// Opens a menu of the pill below the click, closing the others.
    fn open_media_menu(
        &mut self,
        block: BlockId,
        kind: MediaMenuKind,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        let details = self.media_details(block);
        self.media_menu = Some(MediaMenu {
            block,
            kind,
            position: position + point(px(-PILL_BUTTON_SIZE), px(PILL_BUTTON_SIZE / 2.)),
            details,
        });
        cx.notify();
    }

    /// Closes the pill's menu. Returns `false` when none was open.
    pub(super) fn close_media_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if self.media_menu.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// The index in the open page of the media block `block`.
    fn media_block_index(&self, block: BlockId) -> Option<usize> {
        self.page().blocks.iter().position(|candidate| {
            candidate.id == block
                && matches!(
                    candidate.kind,
                    BlockKind::Image { .. }
                        | BlockKind::LinkedImage { .. }
                        | BlockKind::File { .. }
                )
        })
    }

    /// What the details of the media block `block` say. Reads the image
    /// to know its size, once, when the menu opens.
    fn media_details(&mut self, block: BlockId) -> MediaDetails {
        let Some(block_index) = self.media_block_index(block) else {
            return MediaDetails::default();
        };
        let block = self.page().blocks[block_index].clone();
        let media = block.media.clone().unwrap_or_default();
        let file_origin = || {
            if media.source_file.is_empty() && media.computer.is_empty() {
                MediaSource::Unknown
            } else {
                MediaSource::File {
                    name: media.source_file.clone(),
                    computer: media.computer.clone(),
                }
            }
        };
        match block.kind {
            BlockKind::Image { image } => {
                let (size, dimensions) = self.image_measures(image);
                MediaDetails {
                    size,
                    dimensions,
                    stored: "Full size",
                    source: file_origin(),
                }
            }
            BlockKind::LinkedImage { preview, full } => {
                let (size, dimensions) = full
                    .or(preview)
                    .map_or((None, None), |copy| self.image_measures(copy));
                MediaDetails {
                    size,
                    dimensions,
                    stored: match (full, preview) {
                        (Some(_), _) => "Full size",
                        (None, Some(_)) => "Light copy",
                        (None, None) => "Not saved yet",
                    },
                    source: MediaSource::Address(block.text),
                }
            }
            BlockKind::File { size, .. } => MediaDetails {
                size: Some(size),
                dimensions: None,
                stored: "Full file",
                source: match file_origin() {
                    MediaSource::File { computer, .. } => MediaSource::File {
                        name: block.text,
                        computer,
                    },
                    _ => MediaSource::File {
                        name: block.text,
                        computer: String::new(),
                    },
                },
            },
            _ => MediaDetails::default(),
        }
    }

    /// The size in bytes and in pixels of the image `asset`.
    fn image_measures(&mut self, asset: AssetId) -> (Option<u64>, Option<(u32, u32)>) {
        match self.workspace.asset(asset) {
            Some(bytes) => (Some(bytes.len() as u64), image_size(&bytes)),
            None => (None, None),
        }
    }

    /// Where the media block `block` sits from now on, as one undo step.
    fn align_media(&mut self, block: BlockId, align: EmbedAlign, cx: &mut Context<Self>) {
        self.close_media_menu(cx);
        let Some(index) = self.media_block_index(block) else {
            return;
        };
        let width = self.page().blocks[index]
            .media
            .as_ref()
            .and_then(|media| media.width);
        self.save_media_layout(block, align, width, cx);
    }

    /// Saves the layout of `block` as one undo step, unless it is the one
    /// it already has.
    fn save_media_layout(
        &mut self,
        block: BlockId,
        align: EmbedAlign,
        width: Option<u16>,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.media_block_index(block) else {
            return;
        };
        let saved = self.page().blocks[index].media.clone().unwrap_or_default();
        if saved.align == align && saved.width == width {
            return;
        }
        self.start_undo_step(EditKind::Other);
        let page = self.pane.shown_page;
        self.workspace
            .edit_page(page, |page| page.set_media_layout(block, align, width));
        cx.notify();
    }

    /// The keep-full-size button of the pill.
    fn toggle_full_size_copy(&mut self, block: BlockId, cx: &mut Context<Self>) {
        let Some(index) = self.media_block_index(block) else {
            return;
        };
        match self.page().blocks[index].kind {
            BlockKind::LinkedImage { full: Some(_), .. } => self.release_full_size_copy(index, cx),
            BlockKind::LinkedImage { full: None, .. } => self.keep_full_size_copy(index, cx),
            _ => {}
        }
    }

    /// "Replace image": an image asks for a file, a linked image for an
    /// address. The block keeps where it sits and how wide it is.
    fn replace_image(&mut self, block: BlockId, cx: &mut Context<Self>) {
        let Some(index) = self.media_block_index(block) else {
            return;
        };
        if matches!(
            self.page().blocks[index].kind,
            BlockKind::LinkedImage { .. }
        ) {
            return self.open_image_link_editor_to_replace(index, cx);
        }
        let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Replace".into()),
        });
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = cx
                .background_executor()
                .spawn(async move { read_dropped_file(&path) })
                .await;
            editor
                .update(cx, |editor, cx| editor.replace_image_with(block, read, cx))
                .ok();
        })
        .detach();
    }

    /// The file chosen for "Replace image" was read: the block shows it.
    pub(super) fn replace_image_with(
        &mut self,
        block: BlockId,
        read: Result<ReadFile, String>,
        cx: &mut Context<Self>,
    ) {
        let (bytes, name) = match read {
            Ok(ReadFile::Image { bytes, name, .. }) => (bytes, name),
            Ok(ReadFile::Other { name, .. }) => {
                self.show_notice(format!("{name} isn't an image"));
                return cx.notify();
            }
            Err(message) => {
                self.show_notice(format!("The image wasn't replaced: {message}"));
                return cx.notify();
            }
        };
        match self.workspace.add_image(bytes) {
            Ok(image) => {
                self.start_undo_step(EditKind::Other);
                let page = self.pane.shown_page;
                let computer = computer_name();
                self.workspace.edit_page(page, |page| {
                    if page.replace_with_image(block, image) {
                        page.set_media_origin(block, &name, &computer);
                    }
                });
            }
            Err(error) => self.show_notice(format!("The image wasn't replaced: {error}")),
        }
        cx.notify();
    }

    /// The pill's open menu, below the button that opened it.
    pub(super) fn render_media_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.media_menu.as_ref()?;
        let block = open.block;
        let block_index = self.media_block_index(block)?;
        let current = self.page().blocks[block_index]
            .media
            .as_ref()
            .map_or(EmbedAlign::Left, |media| media.align);
        let hover = theme::palette(cx).hover;
        let lines: Vec<AnyElement> = match open.kind {
            MediaMenuKind::Alignment => ALIGNMENTS
                .iter()
                .map(|&(align, name, icon)| {
                    let hint = if align == current {
                        Shortcut::Hint("✓")
                    } else {
                        Shortcut::None
                    };
                    menu::button(("media-align-choice", align as usize), icon, name, hint, cx)
                        .debug_selector(move || format!("media-align-{name}"))
                        .hover(move |style| style.bg(hover))
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.align_media(block, align, cx);
                        }))
                        .into_any_element()
                })
                .collect(),
            MediaMenuKind::More => self.media_more_lines(block, block_index, cx),
        };
        let panel = menu::panel("media-menu", cx)
            .debug_selector(|| "media-menu".to_string())
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_media_menu(cx);
            }))
            .child(menu::group().children(lines));
        let panel = if open.kind == MediaMenuKind::More {
            panel
                .child(menu::separator(cx))
                .child(self.render_media_details(&open.details, cx))
        } else {
            panel
        };
        Some(
            menu::at_position(open.position, menu::fade_in("media-menu-fade", panel))
                .into_any_element(),
        )
    }

    /// The lines of the "more" menu, then the details.
    fn media_more_lines(
        &self,
        block: BlockId,
        block_index: usize,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let hover = theme::palette(cx).hover;
        let line =
            move |id: &'static str, icon: &'static str, name: &'static str, cx: &Context<Self>| {
                menu::button(id, icon, name, Shortcut::None, cx)
                    .debug_selector(move || id.to_string())
                    .hover(move |style| style.bg(hover))
            };
        let mut lines: Vec<AnyElement> = Vec::new();
        match self.page().blocks[block_index].kind {
            BlockKind::Image { .. } | BlockKind::LinkedImage { .. } => {
                lines.push(
                    line(
                        "media-replace",
                        "icons/arrow-left-right.svg",
                        "Replace image",
                        cx,
                    )
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.close_media_menu(cx);
                        editor.replace_image(block, cx);
                    }))
                    .into_any_element(),
                );
            }
            BlockKind::File { file, .. } => {
                let name = self.page().blocks[block_index].text.clone();
                lines.push(
                    line("media-open", "icons/arrow-right.svg", "Open", cx)
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.close_media_menu(cx);
                            editor.open_block_file(file, name.clone(), cx);
                        }))
                        .into_any_element(),
                );
            }
            _ => {}
        }
        lines.push(
            line("media-copy", "icons/copy.svg", "Copy", cx)
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.close_media_menu(cx);
                    editor.select_blocks(block_index, block_index, cx);
                    editor.copy_selected_blocks(cx);
                }))
                .into_any_element(),
        );
        lines.push(
            line("media-duplicate", "icons/copy-plus.svg", "Duplicate", cx)
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.close_media_menu(cx);
                    editor.select_blocks(block_index, block_index, cx);
                    editor.duplicate_blocks(cx);
                }))
                .into_any_element(),
        );
        lines.push(
            menu::destructive_button(
                "media-delete",
                "icons/trash-2.svg",
                "Delete",
                Shortcut::Delete,
                false,
                cx,
            )
            .debug_selector(|| "media-delete".to_string())
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.close_media_menu(cx);
                editor.select_blocks(block_index, block_index, cx);
                editor.delete_selected_blocks(cx);
            }))
            .into_any_element(),
        );
        lines
    }

    /// The small card of details: size, what is kept, where it comes from.
    fn render_media_details(&self, details: &MediaDetails, cx: &mut Context<Self>) -> AnyElement {
        let palette = theme::palette(cx);
        let row = |label: &'static str, value: AnyElement| {
            div()
                .flex()
                .gap(px(10.))
                .text_size(px(12.))
                .text_color(palette.text_muted)
                .child(div().w(px(48.)).flex_none().child(label))
                .child(div().min_w_0().flex_1().child(value))
        };
        let text = |value: String| {
            div()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(value)
                .into_any_element()
        };
        let size = match (details.size, details.dimensions) {
            (Some(bytes), Some((width, height))) => {
                Some(format!("{} · {width} × {height}", readable_size(bytes)))
            }
            (Some(bytes), None) => Some(readable_size(bytes)),
            (None, Some((width, height))) => Some(format!("{width} × {height}")),
            (None, None) => None,
        };
        let source = match &details.source {
            MediaSource::Unknown => text("Unknown".to_string()),
            MediaSource::File { name, computer } => {
                let described = match (name.is_empty(), computer.is_empty()) {
                    (false, false) => format!("{name} · from {computer}"),
                    (false, true) => name.clone(),
                    (true, false) => format!("From {computer}"),
                    (true, true) => "Unknown".to_string(),
                };
                div()
                    .id("media-source-name")
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .tooltip(tooltip::text(described.clone()))
                    .child(described)
                    .into_any_element()
            }
            MediaSource::Address(address) => {
                let opened = address.clone();
                div()
                    .id("media-source-link")
                    .debug_selector(|| "media-source-link".to_string())
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .cursor(CursorStyle::PointingHand)
                    .tooltip(tooltip::text(address.clone()))
                    .hover(|link| link.text_color(theme::palette(cx).text))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.close_media_menu(cx);
                        cx.open_url(&opened);
                    }))
                    .child(address.clone())
                    .into_any_element()
            }
        };
        div()
            .debug_selector(|| "media-details".to_string())
            .w(px(theme::MENU_WIDTH - 2. * theme::MENU_PADDING_X))
            .px(px(theme::MENU_BUTTON_PADDING_X))
            .py(px(6.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(size.map(|size| row("Size", text(size))))
            .child(row("Kept", text(details.stored.to_string())))
            .child(row("Source", source))
            .into_any_element()
    }

    // --- Saving a copy ----------------------------------------------------------

    /// "Save a copy…": asks where, then writes the file or the image. A
    /// linked image whose full size is not kept is fetched again from its
    /// address; offline, its light copy is saved and the notice says so.
    fn save_media_copy(&mut self, block: BlockId, cx: &mut Context<Self>) {
        let Some(index) = self.media_block_index(block) else {
            return;
        };
        let block = self.page().blocks[index].clone();
        let media = block.media.clone().unwrap_or_default();
        match block.kind {
            BlockKind::File { file, .. } => self.save_block_file_copy(file, block.text, cx),
            BlockKind::Image { image } => {
                let kind = self
                    .workspace
                    .asset(image)
                    .and_then(|bytes| ImageKind::of(&bytes));
                let name = default_image_name(&media.source_file, "", kind);
                let pending = self.workspace.pending_asset(image);
                self.save_image_copy(pending, None, name, cx);
            }
            BlockKind::LinkedImage { preview, full } => {
                let copy = full.or(preview);
                let kind = copy
                    .and_then(|copy| self.workspace.asset(copy))
                    .and_then(|bytes| ImageKind::of(&bytes));
                let name = default_image_name("", &block.text, kind);
                let web =
                    (full.is_none() && self.linked_images_from_web).then(|| block.text.clone());
                match copy {
                    Some(copy) => {
                        let pending = self.workspace.pending_asset(copy);
                        self.save_image_copy(pending, web, name, cx);
                    }
                    None => match web {
                        Some(address) => self.save_image_from_web(address, name, cx),
                        None => self.show_notice("There is no copy of this image to save yet"),
                    },
                }
            }
            _ => {}
        }
    }

    /// Asks where, then writes `pending`. With a `web` address, the
    /// original is fetched first, and `pending` (the light copy) is the
    /// fallback.
    fn save_image_copy(
        &mut self,
        pending: atelier_core::PendingAsset,
        web: Option<String>,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let chosen = cx.prompt_for_new_path(&downloads_folder(), Some(&safe_file_name(&name)));
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let transfer = begin_saving(&editor, &name, cx);
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    if let Some(address) = web {
                        match NetworkClient::new().fetch_image(&address, MAX_IMAGE_BYTES as u64) {
                            Ok(bytes) => {
                                return write_bytes(&bytes, &path).map(|()| None);
                            }
                            Err(error) => {
                                write_file_copy(pending, &path)?;
                                return Ok(Some(format!(
                                    "The full-size image couldn't be fetched ({error}): \
                                     its light copy was saved"
                                )));
                            }
                        }
                    }
                    write_file_copy(pending, &path).map(|()| None)
                })
                .await;
            editor
                .update(cx, |editor, cx| {
                    editor.end_transfer(transfer);
                    match outcome {
                        Ok(Some(notice)) => editor.show_notice(notice),
                        Ok(None) => editor.show_toast(format!("Saved {name}"), None, cx),
                        Err(error) => editor.show_notice(format!("The copy wasn't saved: {error}")),
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    /// Asks where, then fetches `address` and writes the image there.
    fn save_image_from_web(&mut self, address: String, name: String, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_new_path(&downloads_folder(), Some(&safe_file_name(&name)));
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let transfer = begin_saving(&editor, &name, cx);
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let bytes = NetworkClient::new()
                        .fetch_image(&address, MAX_IMAGE_BYTES as u64)
                        .map_err(|error| error.to_string())?;
                    write_bytes(&bytes, &path)
                })
                .await;
            editor
                .update(cx, |editor, cx| {
                    editor.end_transfer(transfer);
                    match outcome {
                        Ok(()) => editor.show_toast(format!("Saved {name}"), None, cx),
                        Err(error) => editor.show_notice(format!("The copy wasn't saved: {error}")),
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    // --- Resizing ---------------------------------------------------------------

    /// The strips along the block's side edges, to press and drag. Nothing
    /// in a read-only page.
    fn render_media_handles(
        &self,
        block: BlockId,
        block_index: usize,
        align: EmbedAlign,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.is_read_only() {
            return Vec::new();
        }
        let hover = theme::palette(cx).hover;
        handle_sides(align)
            .iter()
            .map(|&side| {
                let name = if side == Side::Left { "left" } else { "right" };
                let strip = div()
                    .id((name, block_index))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(EDGE_THICKNESS))
                    .cursor(CursorStyle::ResizeLeftRight)
                    .hover(move |strip| strip.bg(hover))
                    .debug_selector(move || format!("media-resize-{name}-{block_index}"));
                let strip = if side == Side::Left {
                    strip.left_0()
                } else {
                    strip.right_0()
                };
                strip
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            editor.press_media_edge(block, side, event, cx);
                        }),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// A press on an edge: a double click gives the block its natural size,
    /// a single one starts a drag.
    fn press_media_edge(
        &mut self,
        block: BlockId,
        side: Side,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.media_block_index(block) else {
            return;
        };
        let saved = self.page().blocks[index].media.clone().unwrap_or_default();
        if event.click_count >= 2 {
            self.save_media_layout(block, saved.align, None, cx);
            return;
        }
        let natural = self.media_natural_width(index);
        let layout = self.media_layout(index, natural);
        self.close_fields(cx);
        self.media_resize = Some(MediaResize {
            block,
            side,
            start_align: saved.align,
            start_mouse: event.position.x,
            start_width: layout.width,
            room: self.preview_room(index),
            width: layout.width,
        });
        cx.notify();
    }

    /// The width the media block at `index` has when it was never
    /// resized: its image's own width, `None` for a file.
    pub(super) fn media_natural_width(&self, index: usize) -> Option<f32> {
        match self.page().blocks[index].kind {
            BlockKind::Image { image } => self
                .decoded_images
                .natural_size(image)
                .map(|(width, _)| width as f32),
            BlockKind::LinkedImage { preview, full } => full
                .or(preview)
                .and_then(|copy| self.decoded_images.natural_size(copy))
                .map(|(width, _)| width as f32),
            _ => None,
        }
    }

    /// The mouse moved with the button held: the block follows it.
    pub(super) fn update_media_resize(&mut self, mouse: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(resize) = &mut self.media_resize else {
            return;
        };
        let moved = f32::from(mouse.x - resize.start_mouse);
        resize.width = dragged_width(
            resize.side,
            resize.start_align,
            resize.start_width,
            moved,
            resize.room,
        );
        cx.notify();
    }

    /// The button was released: saves the layout as one undo step. Returns
    /// `false` when no edge was being dragged.
    pub(super) fn finish_media_resize(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(resize) = self.media_resize.take() else {
            return false;
        };
        cx.notify();
        let Some(index) = self.media_block_index(resize.block) else {
            return true;
        };
        let saved = self.page().blocks[index].media.clone().unwrap_or_default();
        let width = resize.saved_width(saved.width);
        self.save_media_layout(resize.block, resize.align(), width, cx);
        true
    }

    /// Escape: the block goes back to its saved width.
    pub(super) fn cancel_media_resize(&mut self, cx: &mut Context<Self>) -> bool {
        if self.media_resize.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// While an edge is held: the resize cursor over the whole window, so
    /// it stays when the pointer leaves the strip.
    pub(super) fn render_media_resize_cursor(&self) -> Option<impl IntoElement> {
        self.media_resize?;
        Some(
            div()
                .debug_selector(|| "media-resize-cursor".to_string())
                .absolute()
                .size_full()
                .child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window: &mut Window, _| {
                            window.set_window_cursor_style(CursorStyle::ResizeLeftRight);
                        },
                    )
                    .size_full(),
                ),
        )
    }
}

/// Shows "Saving `name`…" in the status bar, and gives the number to end it
/// with (`0`, which no transfer has, if the editor is gone).
pub(super) fn begin_saving(
    editor: &gpui::WeakEntity<Editor>,
    name: &str,
    cx: &mut gpui::AsyncApp,
) -> u64 {
    editor
        .update(cx, |editor, cx| {
            editor.begin_transfer(format!("Saving {name}…"), cx)
        })
        .unwrap_or(0)
}

/// The folder a save dialog opens in.
fn downloads_folder() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(|home| Path::new(&home).join("Downloads"))
        .unwrap_or_else(std::env::temp_dir)
}

/// Writes `bytes` at `path`, creating its folder.
fn write_bytes(bytes: &[u8], path: &Path) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, bytes).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_right_edge_follows_the_pointer_and_a_left_edge_goes_the_other_way() {
        assert_eq!(
            dragged_width(Side::Right, EmbedAlign::Left, 400., -100., 660.),
            300.
        );
        assert_eq!(
            dragged_width(Side::Left, EmbedAlign::Right, 400., -80., 660.),
            480.
        );
    }

    #[test]
    fn a_centred_block_changes_twice_as_fast() {
        assert_eq!(
            dragged_width(Side::Right, EmbedAlign::Centre, 400., -50., 660.),
            300.
        );
    }

    #[test]
    fn the_width_stays_between_the_cores_smallest_and_the_texts_width() {
        assert_eq!(
            dragged_width(Side::Right, EmbedAlign::Left, 400., -900., 660.),
            f32::from(BlockMedia::MIN_WIDTH)
        );
        assert_eq!(
            dragged_width(Side::Right, EmbedAlign::Left, 400., 900., 660.),
            660.
        );
        // A text narrower than the smallest width does not break the limits.
        assert_eq!(
            dragged_width(Side::Right, EmbedAlign::Left, 50., 50., 40.),
            f32::from(BlockMedia::MIN_WIDTH)
        );
    }

    #[test]
    fn a_full_width_block_becomes_a_left_one_once_its_width_changes() {
        let mut resize = MediaResize {
            block: BlockId::new(),
            side: Side::Right,
            start_align: EmbedAlign::Full,
            start_mouse: px(0.),
            start_width: 660.,
            room: 660.,
            width: 660.,
        };
        assert_eq!(resize.align(), EmbedAlign::Full);
        assert_eq!(resize.saved_width(None), None);
        resize.width = 400.;
        assert_eq!(resize.align(), EmbedAlign::Left);
        assert_eq!(resize.saved_width(None), Some(400));
    }

    // --- With an editor ---------------------------------------------------------

    use atelier_core::Caret;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use crate::editor::image_blocks::ReadFile;
    use crate::editor::test_support::open_editor;
    use crate::editor::whiteboard_clipboard::tests::small_image;

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "Trip", 0),
        (BlockKind::Paragraph, "Day one", 0),
    ];

    /// A page with an image at block 2 (a file at block 3 when `with_file`),
    /// the picture added from "cat.png".
    fn page_with_media(
        cx: &mut TestAppContext,
        with_file: bool,
    ) -> (gpui::Entity<Editor>, &mut VisualTestContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.linked_images_from_web = false;
            let mut read = vec![Ok(ReadFile::Image {
                bytes: small_image(),
                name: "cat.png".to_string(),
                source_address: None,
            })];
            if with_file {
                read.push(Ok(ReadFile::Other {
                    name: "plan.pdf".to_string(),
                    bytes: b"%PDF-1.4".to_vec(),
                }));
            }
            editor.place_media(1, read, cx);
        });
        cx.run_until_parked();
        (editor, cx)
    }

    use crate::editor::test_support::click;

    fn media_of(
        editor: &gpui::Entity<Editor>,
        index: usize,
        cx: &mut VisualTestContext,
    ) -> Option<BlockMedia> {
        editor.read_with(cx, |editor, _| editor.page().blocks[index].media.clone())
    }

    fn drag(selector: &'static str, dx: f32, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let start = cx.debug_bounds(selector).unwrap().center();
        let end = point(start.x + px(dx), start.y);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn an_image_added_from_a_file_remembers_its_name_and_computer(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, true);
        let image = media_of(&editor, 2, cx).unwrap();
        assert_eq!(image.source_file, "cat.png");
        assert_eq!(image.computer, "Test computer");
        let file = media_of(&editor, 3, cx).unwrap();
        assert_eq!(file.source_file, "");
        assert_eq!(file.computer, "Test computer");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn replacing_an_image_keeps_its_place_and_width_and_changes_its_origin(
        cx: &mut TestAppContext,
    ) {
        let (editor, cx) = page_with_media(cx, false);
        editor.update(cx, |editor, cx| {
            let block = editor.page().blocks[2].id;
            editor.edit_page(|page| {
                page.set_media_layout(block, EmbedAlign::Centre, Some(300));
            });
            editor.replace_image_with(
                block,
                Ok(ReadFile::Image {
                    bytes: small_image(),
                    name: "dog.png".to_string(),
                    source_address: None,
                }),
                cx,
            );
        });
        let media = media_of(&editor, 2, cx).unwrap();
        assert_eq!(media.source_file, "dog.png");
        assert_eq!((media.align, media.width), (EmbedAlign::Centre, Some(300)));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn an_image_dragged_from_the_web_is_placed_as_a_linked_image(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        editor.update(cx, |editor, cx| {
            editor.linked_images_from_web = true;
            editor.place_media(
                1,
                vec![Ok(ReadFile::Image {
                    bytes: small_image(),
                    name: "photo.png".to_string(),
                    source_address: Some("https://example.com/photo.png".to_string()),
                })],
                cx,
            );
        });
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[2];
            assert!(matches!(
                block.kind,
                BlockKind::LinkedImage {
                    preview: Some(_),
                    ..
                }
            ));
            assert_eq!(block.text, "https://example.com/photo.png");
            assert_eq!(editor.page().validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn turn_into_text_works_on_a_linked_image_and_gives_its_address(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        editor.update(cx, |editor, cx| {
            editor.linked_images_from_web = false;
            editor.place_linked_image(1, "https://images.example.com/cat.png", cx);
            let index = editor
                .page()
                .blocks
                .iter()
                .position(|block| matches!(block.kind, BlockKind::LinkedImage { .. }))
                .unwrap();
            editor.select_blocks(index, index, cx);
            assert!(editor.turn_selected_blocks_into(BlockKind::Paragraph, cx));
            let block = &editor.page().blocks[index];
            assert_eq!(block.kind, BlockKind::Paragraph);
            assert_eq!(block.text, "https://images.example.com/cat.png");
        });
    }

    #[gpui::test]
    fn a_linked_image_turns_into_a_url_block_that_the_menu_can_open(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        editor.update(cx, |editor, cx| {
            editor.linked_images_from_web = false;
            editor.place_linked_image(1, "https://images.example.com/cat.png", cx);
            let index = editor
                .page()
                .blocks
                .iter()
                .position(|block| matches!(block.kind, BlockKind::LinkedImage { .. }))
                .unwrap();
            editor.select_blocks(index, index, cx);
            assert!(editor.turn_selected_blocks_into(BlockKind::Url, cx));
            assert_eq!(editor.page().blocks[index].kind, BlockKind::Url);
            assert_eq!(editor.selected_url_block(), Some(index));
            assert!(
                editor
                    .main_block_menu_entries()
                    .contains(&super::super::block_menu::BlockMenuEntry::OpenLink)
            );
            assert!(editor.page().blocks[index].media.is_none());
        });
    }

    #[gpui::test]
    fn a_url_block_that_is_not_an_address_is_not_opened(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        editor.update(cx, |editor, cx| {
            let index = editor.page().blocks.len() - 1;
            editor.edit_page(|page| {
                page.turn_blocks_into(index..index + 1, BlockKind::Url);
            });
            assert!(!editor.open_url_block(index, cx));
        });
    }

    #[gpui::test]
    fn an_image_copied_from_a_browser_is_pasted_as_an_image_block(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        let before = editor.read_with(cx, |editor, _| editor.page().blocks.len());
        cx.update(|_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem {
                entries: vec![gpui::ClipboardEntry::Image(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    small_image(),
                ))],
            });
        });
        cx.simulate_keystrokes("secondary-v");
        editor.read_with(cx, |editor, _| {
            let images = editor
                .page()
                .blocks
                .iter()
                .filter(|block| matches!(block.kind, BlockKind::Image { .. }))
                .count();
            assert_eq!(images, 2, "the pasted one, beside the page's own");
            assert!(editor.page().blocks.len() > before);
            assert_eq!(editor.page().validate(), Ok(()));
        });
    }

    #[gpui::test]
    fn an_image_in_a_format_not_kept_is_refused_with_a_notice(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        cx.update(|_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem {
                entries: vec![gpui::ClipboardEntry::Image(gpui::Image::from_bytes(
                    gpui::ImageFormat::Tiff,
                    b"II*\0 not really".to_vec(),
                ))],
            });
        });
        cx.simulate_keystrokes("secondary-v");
        editor.read_with(cx, |editor, _| assert!(editor.notice.is_some()));
    }

    #[gpui::test]
    fn files_dropped_go_where_the_drop_line_was(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("dropped.png");
        std::fs::write(&file, small_image()).unwrap();
        editor.update(cx, |editor, cx| {
            editor.pane.file_drop_before = Some(1);
            let last = editor.page().blocks.len() - 1;
            editor.drop_files(last, &gpui::ExternalPaths(vec![file].into()), cx);
            assert_eq!(editor.pane.file_drop_before, None, "the line is gone");
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let first = &editor.page().blocks[1];
            assert!(matches!(first.kind, BlockKind::Image { .. }), "{first:?}");
            assert_eq!(first.media.as_ref().unwrap().source_file, "dropped.png");
        });
    }

    #[gpui::test]
    fn the_alignment_menu_moves_an_image_and_undo_gives_it_back(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        click("media-align-2", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.media_menu.is_some(), "the menu is open");
        });
        assert!(cx.debug_bounds("media-menu").is_some());
        click("media-align-Centre", cx);
        assert_eq!(media_of(&editor, 2, cx).unwrap().align, EmbedAlign::Centre);
        editor.read_with(cx, |editor, _| assert!(editor.media_menu.is_none()));
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(media_of(&editor, 2, cx).unwrap().align, EmbedAlign::Left);
    }

    #[gpui::test]
    fn dragging_a_side_edge_changes_the_width_and_undo_gives_it_back(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        let before = cx.debug_bounds("image-block-2").unwrap().size.width;
        drag("media-resize-right-2", 120., cx);
        let saved = media_of(&editor, 2, cx).unwrap();
        assert_eq!(saved.width, Some(f32::from(before) as u16 + 120));
        let after = cx.debug_bounds("image-block-2").unwrap().size.width;
        assert_eq!(after, px(f32::from(saved.width.unwrap())));
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(media_of(&editor, 2, cx).unwrap().width, None);
    }

    #[gpui::test]
    fn a_width_stays_between_the_smallest_width_and_the_text(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        drag("media-resize-right-2", -700., cx);
        assert_eq!(
            media_of(&editor, 2, cx).unwrap().width,
            Some(BlockMedia::MIN_WIDTH)
        );
    }

    #[gpui::test]
    fn a_double_click_on_an_edge_gives_the_natural_size_back(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        drag("media-resize-right-2", 100., cx);
        assert!(media_of(&editor, 2, cx).unwrap().width.is_some());
        let at = cx.debug_bounds("media-resize-right-2").unwrap().center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.simulate_event(gpui::MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 2,
        });
        cx.run_until_parked();
        let media = media_of(&editor, 2, cx).unwrap();
        assert_eq!(media.width, None);
        assert_eq!(media.source_file, "cat.png", "the origin is kept");
    }

    #[gpui::test]
    fn escape_puts_a_dragged_width_back(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        cx.run_until_parked();
        let start = cx.debug_bounds("media-resize-right-2").unwrap().center();
        let end = point(start.x + px(90.), start.y);
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_keystrokes("escape");
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(media_of(&editor, 2, cx).unwrap().width, None);
    }

    #[gpui::test]
    fn a_file_can_be_aligned_and_resized_like_an_image(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, true);
        assert!(cx.debug_bounds("file-block-3").is_some());
        click("media-align-3", cx);
        click("media-align-Right", cx);
        assert_eq!(media_of(&editor, 3, cx).unwrap().align, EmbedAlign::Right);
        let before = cx.debug_bounds("file-block-3").unwrap().size.width;
        // A right-aligned block is resized by its left edge.
        drag("media-resize-left-3", 150., cx);
        let after = cx.debug_bounds("file-block-3").unwrap().size.width;
        assert_eq!(after, before - px(150.));
        let media = media_of(&editor, 3, cx).unwrap();
        assert_eq!(media.computer, "Test computer", "the origin is kept");
    }

    #[gpui::test]
    fn the_details_of_an_image_say_its_size_and_where_it_comes_from(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, true);
        click("media-more-2", cx);
        assert!(cx.debug_bounds("media-details").is_some());
        editor.read_with(cx, |editor, _| {
            let details = &editor.media_menu.as_ref().unwrap().details;
            assert_eq!(details.size, Some(small_image().len() as u64));
            assert_eq!(details.dimensions, Some((2, 2)));
            assert_eq!(details.stored, "Full size");
            assert_eq!(
                details.source,
                MediaSource::File {
                    name: "cat.png".to_string(),
                    computer: "Test computer".to_string()
                }
            );
        });
        cx.simulate_keystrokes("escape");
        click("media-more-3", cx);
        editor.read_with(cx, |editor, _| {
            let details = &editor.media_menu.as_ref().unwrap().details;
            assert_eq!(details.size, Some(8));
            assert_eq!(details.stored, "Full file");
            assert_eq!(
                details.source,
                MediaSource::File {
                    name: "plan.pdf".to_string(),
                    computer: "Test computer".to_string()
                }
            );
        });
    }

    #[gpui::test]
    fn the_details_of_a_linked_image_give_its_address_and_a_click_closes_the_menu(
        cx: &mut TestAppContext,
    ) {
        let (editor, cx) = open_editor(
            cx,
            &[(BlockKind::Title, "Trip", 0), (BlockKind::Paragraph, "", 0)],
            Caret::new(1, 0),
        );
        editor.update(cx, |editor, cx| {
            editor.linked_images_from_web = false;
            editor.place_linked_image(1, "https://images.example.com/cat.png", cx);
        });
        click("media-more-1", cx);
        editor.read_with(cx, |editor, _| {
            let details = &editor.media_menu.as_ref().unwrap().details;
            assert_eq!(
                details.source,
                MediaSource::Address("https://images.example.com/cat.png".to_string())
            );
            assert_eq!(details.stored, "Not saved yet");
        });
        assert!(cx.debug_bounds("media-source-link").is_some());
        // The keep-full-size button is only on linked images.
        assert!(cx.debug_bounds("media-full-size-1").is_some());
        assert!(cx.debug_bounds("media-full-size-1").is_some());
    }

    #[gpui::test]
    fn an_image_from_a_file_has_no_keep_full_size_button(cx: &mut TestAppContext) {
        let (_editor, cx) = page_with_media(cx, false);
        assert!(cx.debug_bounds("media-more-2").is_some());
        assert!(cx.debug_bounds("media-full-size-2").is_none());
    }

    #[gpui::test]
    fn the_more_menu_duplicates_and_deletes_the_image(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_media(cx, false);
        click("media-more-2", cx);
        click("media-duplicate", cx);
        editor.read_with(cx, |editor, _| {
            let images = editor
                .page()
                .blocks
                .iter()
                .filter(|block| matches!(block.kind, BlockKind::Image { .. }))
                .count();
            assert_eq!(images, 2);
        });
        click("media-more-2", cx);
        click("media-delete", cx);
        editor.read_with(cx, |editor, _| {
            let images = editor
                .page()
                .blocks
                .iter()
                .filter(|block| matches!(block.kind, BlockKind::Image { .. }))
                .count();
            assert_eq!(images, 1);
        });
    }

    #[test]
    fn a_saved_copy_is_named_after_its_file_then_its_address_then_its_kind() {
        assert_eq!(default_image_name("cat.png", "", None), "cat.png");
        assert_eq!(
            default_image_name("", "https://example.com/pics/dog.jpg?size=big", None),
            "dog.jpg"
        );
        assert_eq!(
            default_image_name("", "https://example.com/", Some(ImageKind::Webp)),
            "Image.webp"
        );
    }

    #[test]
    fn a_saved_copy_always_has_the_extension_of_an_image() {
        let png = Some(ImageKind::Png);
        for (source_name, address, kind, expected) in [
            ("Pasted image", "", png, "Pasted image.png"),
            ("Trip v1.2", "", png, "Trip v1.2.png"),
            ("Cat.PNG", "", png, "Cat.PNG"),
            ("IMG_1.HEIC", "", Some(ImageKind::Jpeg), "IMG_1.jpg"),
            ("", "https://example.com/show.php", png, "show.php.png"),
        ] {
            assert_eq!(default_image_name(source_name, address, kind), expected);
        }
    }
}
