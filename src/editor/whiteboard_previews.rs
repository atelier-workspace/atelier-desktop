//! Whiteboard previews in a page (`BlockKind::WhiteboardEmbed`, ADR 0078).
//!
//! - A preview is a frame of the page showing a whiteboard, or one of its
//!   scenes, read-only: nothing in it is selected, typed or dragged, and a
//!   click on it opens the board (framed on the scene, if any).
//! - It reuses the drawing of the open whiteboard: each preview keeps a
//!   `WhiteboardView` of its own, with a camera fitted to what it shows, so
//!   the elements, the strokes and the arrows are drawn by the same code.
//! - It is always up to date: it reads the board from the workspace on
//!   every frame, and the view's cache redraws only what changed.
//! - A small pill at the frame's top-right corner, shown while the pointer is
//!   over the frame, holds its options: alignment, source (the palette of
//!   `page_palette`), and a "more" menu (open, copy, duplicate, delete).
//!   Its buttons never reach the frame under them, so they don't open the
//!   board.
//! - What the frame shows when there is nothing to show (a board in the Bin
//!   or deleted, an empty board) is said in words, never left blank.

use std::time::{Duration, Instant};

use atelier_core::{
    BlockId, CanvasPoint, CanvasRect, DocumentId, EmbedAlign, EmbedFrame, SceneId, Whiteboard,
};
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, CursorStyle, MouseButton, MouseDownEvent, Pixels,
    Point, SharedString, Window, div, point, prelude::*, px, size, svg,
};

use super::Editor;
use super::menu::{self, Shortcut};
use super::page_palette::{PalettePurpose, PreviewTarget};
use super::whiteboard_opening::{ActiveOpening, BoardOpening, growth_camera, lerp_bounds};
use super::whiteboard_view::{Camera, SharedDrawing, WhiteboardView, dot_grid};
use super::whiteboard_zoom::ease_out;
use crate::theme;

/// Size of a button of the pill, in pixels.
const PILL_BUTTON_SIZE: f32 = 28.;

/// Room between the pill and the frame's corner.
const PILL_INSET: f32 = 8.;

/// How much of the zoom (from the preview's to the board's final framing)
/// is done when the preview reaches the page's edges; the opening does the
/// rest.
const GROWTH_SHARE_OF_THE_ZOOM: f32 = 0.4;

/// A preview growing to the edges of its page, over the page, before its
/// board opens (the first move of `whiteboard_opening`).
pub(super) struct PreviewGrowth {
    /// The preview block.
    block: BlockId,
    /// Whether it plays backwards: the board coming back to its page, the
    /// frame shrinking from the page's edges into the preview.
    reversing: bool,
    /// The board's final framing and its middle, when it plays backwards
    /// (the view that had it is gone by then).
    framing: Option<(Camera, Point<Pixels>)>,
    /// The board previewed.
    whiteboard: DocumentId,
    /// The scene previewed, if it is one.
    scene: Option<SceneId>,
    /// The preview's frame on screen, where it starts.
    start: Bounds<Pixels>,
    /// Where it is now.
    bounds: Bounds<Pixels>,
    /// The camera the preview had, the zoom the growth starts from.
    start_camera: Camera,
    /// What it draws: its own view, so the page's preview is left alone.
    view: WhiteboardView,
    /// When it started; `None` until its first frame.
    started: Option<Instant>,
    /// Whether it got to the page's edges and the board was opened under
    /// it. It stays drawn until the board can take over.
    opened: bool,
}

/// The preview a board was opened from: where Back goes, and shrinks into.
#[derive(Clone, Copy, Debug)]
pub(super) struct PreviewOrigin {
    /// The page holding the preview.
    page: DocumentId,
    /// The preview block.
    block: BlockId,
    /// The board it opened.
    whiteboard: DocumentId,
}

/// The board shrinking back to the page's edges, before the page shows
/// again.
#[derive(Clone, Copy, Debug)]
pub(super) struct PreviewReturn {
    /// The preview it goes back to.
    origin: PreviewOrigin,
    /// The board's final framing when it opened, and its middle: what the
    /// preview's own movement is measured against.
    framing: (Camera, Point<Pixels>),
    /// Whether the board is as small as the page card and the page can
    /// show.
    pub(super) is_ready: bool,
}

/// The menu of a whiteboard preview while it is open.
#[derive(Clone, Copy, Debug)]
pub(super) struct PreviewMenu {
    /// The preview block.
    block: BlockId,
    /// Which menu of the pill.
    kind: PreviewMenuKind,
    /// Where it opens, in the window.
    position: Point<Pixels>,
}

/// The menus of the pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreviewMenuKind {
    /// Where the frame sits in the text.
    Alignment,
    /// Open, copy, duplicate, delete.
    More,
}

/// The lines of the alignment menu: the value, its name and its icon.
pub(super) const ALIGNMENTS: [(EmbedAlign, &str, &str); 4] = [
    (EmbedAlign::Left, "Left", "icons/align-left.svg"),
    (EmbedAlign::Centre, "Centre", "icons/align-center.svg"),
    (EmbedAlign::Right, "Right", "icons/align-right.svg"),
    (EmbedAlign::Full, "Full width", "icons/align-justify.svg"),
];

/// The icon of an alignment.
pub(super) fn alignment_icon(align: EmbedAlign) -> &'static str {
    ALIGNMENTS
        .iter()
        .find(|(candidate, ..)| *candidate == align)
        .map_or("icons/align-left.svg", |(.., icon)| icon)
}

/// Room left around what a preview shows, in pixels of the frame.
const PREVIEW_PADDING: f32 = 24.;

/// The most a small scene is magnified: a lone shape must not fill the
/// frame.
const PREVIEW_MAX_ZOOM: f32 = 1.5;

/// The camera that fits `content` in the middle of a frame of
/// `frame_width` by `frame_height` pixels, with some room around it, never
/// zoomed beyond [`PREVIEW_MAX_ZOOM`] nor beyond the board's own zoom range.
fn fit_camera(content: CanvasRect, frame_width: f32, frame_height: f32) -> Camera {
    let (closest, _) = theme::WHITEBOARD_ZOOM_RANGE;
    let room_width = (frame_width - 2. * PREVIEW_PADDING).max(1.);
    let room_height = (frame_height - 2. * PREVIEW_PADDING).max(1.);
    // A content with no width or height (one vertical arrow) still fits.
    let zoom = (room_width / content.size.width.max(1.))
        .min(room_height / content.size.height.max(1.))
        .clamp(closest, PREVIEW_MAX_ZOOM);
    let centre_x = content.origin.x + content.size.width / 2.;
    let centre_y = content.origin.y + content.size.height / 2.;
    Camera {
        origin: CanvasPoint::new(
            centre_x - frame_width / 2. / zoom,
            centre_y - frame_height / 2. / zoom,
        ),
        zoom,
    }
}

/// What a preview of `scene` (or of the whole board) frames: the scene's
/// elements, or everything on the board when there is no scene or it is
/// gone. `None` for an empty board.
fn content_of(board: &Whiteboard, scene: Option<SceneId>) -> Option<CanvasRect> {
    scene
        .and_then(|scene| board.scene(scene))
        .and_then(|scene| board.bounds_of_all(&scene.elements))
        .or_else(|| board.content_bounds())
}

impl PreviewGrowth {
    /// Whether it is the preview growing to the page's edges, before the
    /// board is opened.
    pub(super) fn is_growing(&self) -> bool {
        !self.opened && !self.reversing
    }
}

impl Editor {
    /// The boards the open page previews, once each: they are loaded and
    /// kept in memory while the page is open (see `sync_block_list`).
    pub(super) fn previewed_whiteboards(&self) -> Vec<DocumentId> {
        let mut previewed = Vec::new();
        for block in &self.page().blocks {
            if let atelier_core::BlockKind::WhiteboardEmbed { whiteboard, .. } = block.kind
                && !previewed.contains(&whiteboard)
            {
                previewed.push(whiteboard);
            }
        }
        previewed
    }

    /// Forgets the views of the previews that are no longer in the page.
    pub(super) fn forget_removed_previews(&self) {
        let still_there: Vec<BlockId> = self
            .page()
            .blocks
            .iter()
            .filter(|block| matches!(block.kind, atelier_core::BlockKind::WhiteboardEmbed { .. }))
            .map(|block| block.id)
            .collect();
        self.whiteboard_previews
            .borrow_mut()
            .retain(|block, _| still_there.contains(block));
        let previewed = self.previewed_whiteboards();
        self.preview_drawings
            .borrow_mut()
            .retain(|board, _| previewed.contains(board));
    }

    /// What the previews of `whiteboard` draw with: one drawing for all of
    /// them, made when the first one is seen.
    fn shared_drawing(&self, whiteboard: DocumentId) -> SharedDrawing {
        self.preview_drawings
            .borrow_mut()
            .entry(whiteboard)
            .or_insert_with(SharedDrawing::for_previews)
            .clone()
    }

    /// A view of `whiteboard` for a preview, drawing with what its other
    /// previews draw with.
    fn preview_view(&self, whiteboard: DocumentId, camera: Camera) -> WhiteboardView {
        let mut view = WhiteboardView::new(whiteboard, camera);
        view.share_drawing(&self.shared_drawing(whiteboard));
        view
    }

    /// A whiteboard preview block: a frame as wide as the text, or less,
    /// placed left, centred or right.
    pub(super) fn render_whiteboard_preview_block(
        &self,
        block_index: usize,
        whiteboard: DocumentId,
        scene: Option<SceneId>,
        frame: EmbedFrame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let block = &self.page().blocks[block_index];
        let text_width = self.preview_room(block_index);
        // The frame being dragged, if it is this one.
        let frame = self.frame_being_drawn(block.id, frame);
        let width = match frame.align {
            EmbedAlign::Full => text_width,
            _ => f32::from(frame.width).min(text_width),
        };
        let height = f32::from(frame.height);
        let row = div().w_full().py(px(6.)).flex();
        let row = match frame.align {
            EmbedAlign::Left | EmbedAlign::Full => row.justify_start(),
            EmbedAlign::Centre => row.justify_center(),
            EmbedAlign::Right => row.justify_end(),
        };
        let group = SharedString::from(format!("whiteboard-preview-group-{block_index}"));
        let block_id = block.id;
        let picture = div()
            .id(("whiteboard-preview", block_index))
            .group(group.clone())
            .debug_selector(move || format!("whiteboard-preview-{block_index}"))
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .max_w_full()
            .rounded(px(theme::WHITEBOARD_CARD_RADIUS))
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .bg(theme::palette(cx).app_background)
            .overflow_hidden()
            .cursor(CursorStyle::PointingHand)
            .on_click(cx.listener(
                move |editor, _event: &ClickEvent, _window: &mut Window, cx| {
                    editor.open_whiteboard_preview(block_id, whiteboard, scene, cx);
                },
            ));
        let picture = self.fill_preview(picture, block.id, whiteboard, scene, (width, height), cx);
        let pill = self.render_preview_pill(block_index, block.id, frame.align, group, cx);
        let handles = self.render_resize_handles(block_id, block_index, frame.align, cx);
        row.child(picture.child(pill).children(handles))
            .into_any_element()
    }

    /// The width of the text where the preview at `block_index` sits: the
    /// widest its frame can be.
    pub(super) fn preview_room(&self, block_index: usize) -> f32 {
        theme::PAGE_WIDTH
            - 2. * theme::PAGE_SIDE_PADDING
            - theme::INDENT_WIDTH * self.page().blocks[block_index].depth as f32
    }

    /// The pill of options, at the frame's top-right corner: faded out
    /// until the pointer is over the frame (or one of its menus is open).
    fn render_preview_pill(
        &self,
        block_index: usize,
        block: BlockId,
        align: EmbedAlign,
        group: SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_menu_open = self.preview_menu.is_some_and(|menu| menu.block == block);
        let button = |id: &'static str, icon: &'static str, cx: &mut Context<Self>| {
            div()
                .id((id, block_index))
                .debug_selector(move || format!("{id}-{block_index}"))
                .size(px(PILL_BUTTON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(theme::HOVER_ROW_RADIUS))
                .cursor(CursorStyle::PointingHand)
                .hover(|button| button.bg(theme::palette(cx).hover))
                .child(
                    svg()
                        .path(icon)
                        .size(px(16.))
                        .text_color(theme::palette(cx).text),
                )
        };
        let alignment = button("preview-align", alignment_icon(align), cx).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                editor.open_preview_menu(block, PreviewMenuKind::Alignment, event.position, cx);
            }),
        );
        let source = button("preview-source", "icons/arrow-left-right.svg", cx).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |editor, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                editor.open_preview_source_palette(block, cx);
            }),
        );
        let more = button("preview-more", "icons/ellipsis.svg", cx).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                editor.open_preview_menu(block, PreviewMenuKind::More, event.position, cx);
            }),
        );
        let palette = theme::palette(cx);
        div()
            .absolute()
            .top(px(PILL_INSET))
            .right(px(PILL_INSET))
            .p(px(2.))
            .flex()
            .gap(px(2.))
            .rounded(px(theme::HOVER_ROW_RADIUS + 2.))
            .bg(palette.surface)
            .border_1()
            .border_color(palette.stroke)
            .shadow(vec![palette.overlay_shadow(0.5)])
            .opacity(if is_menu_open { 1. } else { 0. })
            .group_hover(group, |pill| pill.opacity(1.))
            .child(alignment)
            .child(source)
            .child(more)
            .into_any_element()
    }

    /// Opens a menu of the pill below the click, closing the others.
    fn open_preview_menu(
        &mut self,
        block: BlockId,
        kind: PreviewMenuKind,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        self.preview_menu = Some(PreviewMenu {
            block,
            kind,
            position: position + point(px(-PILL_BUTTON_SIZE), px(PILL_BUTTON_SIZE / 2.)),
        });
        cx.notify();
    }

    /// Closes the pill's menu. Returns `false` when none was open.
    pub(super) fn close_preview_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if self.preview_menu.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// The source button: the palette that chooses another board, then its
    /// scene, for the preview `block` of the open page.
    fn open_preview_source_palette(&mut self, block: BlockId, cx: &mut Context<Self>) {
        let target = PreviewTarget::Existing {
            page: self.pane.shown_page,
            block,
        };
        self.open_page_palette(PalettePurpose::PreviewBoard { target }, None, cx);
    }

    /// What the preview block `block` shows and how it is framed, with its
    /// index in the open page.
    pub(super) fn preview_block(
        &self,
        block: BlockId,
    ) -> Option<(usize, DocumentId, Option<SceneId>, EmbedFrame)> {
        self.page()
            .blocks
            .iter()
            .enumerate()
            .find_map(|(index, candidate)| match candidate.kind {
                atelier_core::BlockKind::WhiteboardEmbed {
                    whiteboard,
                    scene,
                    frame,
                } if candidate.id == block => Some((index, whiteboard, scene, frame)),
                _ => None,
            })
    }

    /// Where the preview `block` sits from now on, as one undo step.
    fn align_preview(&mut self, block: BlockId, align: EmbedAlign, cx: &mut Context<Self>) {
        self.close_preview_menu(cx);
        let Some((_, _, _, frame)) = self.preview_block(block) else {
            return;
        };
        self.start_undo_step(atelier_core::EditKind::Other);
        let page = self.pane.shown_page;
        self.workspace
            .set_embed_frame(page, block, EmbedFrame { align, ..frame });
        cx.notify();
    }

    /// The pill's open menu, below the button that opened it.
    pub(super) fn render_preview_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.preview_menu?;
        let (block_index, whiteboard, scene, frame) = self.preview_block(open.block)?;
        let block = open.block;
        let lines: Vec<AnyElement> = match open.kind {
            PreviewMenuKind::Alignment => ALIGNMENTS
                .iter()
                .map(|&(align, name, icon)| {
                    let hint = if align == frame.align {
                        Shortcut::Hint("✓")
                    } else {
                        Shortcut::None
                    };
                    menu::button(
                        ("preview-align-choice", align as usize),
                        icon,
                        name,
                        hint,
                        cx,
                    )
                    .debug_selector(move || format!("preview-align-{name}"))
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.align_preview(block, align, cx);
                    }))
                    .into_any_element()
                })
                .collect(),
            PreviewMenuKind::More => {
                let line = |id: &'static str,
                            icon: &'static str,
                            name: &'static str,
                            cx: &Context<Self>| {
                    menu::button(id, icon, name, Shortcut::None, cx)
                        .debug_selector(move || id.to_string())
                };
                vec![
                    line("preview-open", "icons/arrow-right.svg", "Open", cx)
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.close_preview_menu(cx);
                            editor.open_whiteboard_preview(block, whiteboard, scene, cx);
                        }))
                        .into_any_element(),
                    line(
                        "preview-open-in-tab",
                        "icons/square-plus.svg",
                        "Open in a new tab",
                        cx,
                    )
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.close_preview_menu(cx);
                        match scene {
                            Some(scene) => editor.follow_scene_link(whiteboard, scene, true, cx),
                            None => editor.follow_link(whiteboard, true, cx),
                        }
                    }))
                    .into_any_element(),
                    line("preview-copy", "icons/copy.svg", "Copy", cx)
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.close_preview_menu(cx);
                            editor.select_blocks(block_index, block_index, cx);
                            editor.copy_selected_blocks(cx);
                        }))
                        .into_any_element(),
                    line("preview-duplicate", "icons/copy-plus.svg", "Duplicate", cx)
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.close_preview_menu(cx);
                            editor.select_blocks(block_index, block_index, cx);
                            editor.duplicate_blocks(cx);
                        }))
                        .into_any_element(),
                    menu::destructive_button(
                        "preview-delete",
                        "icons/trash-2.svg",
                        "Delete",
                        Shortcut::Delete,
                        false,
                        cx,
                    )
                    .debug_selector(|| "preview-delete".to_string())
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        editor.close_preview_menu(cx);
                        editor.select_blocks(block_index, block_index, cx);
                        editor.delete_selected_blocks(cx);
                    }))
                    .into_any_element(),
                ]
            }
        };
        let panel = menu::panel("preview-menu", cx)
            .debug_selector(|| "preview-menu".to_string())
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_preview_menu(cx);
            }))
            .child(menu::group().children(lines));
        Some(
            menu::at_position(open.position, menu::fade_in("preview-menu-fade", panel))
                .into_any_element(),
        )
    }

    /// What a preview's frame holds: the board's dots and elements, or a
    /// sentence saying why there is nothing to show.
    fn fill_preview(
        &self,
        picture: gpui::Stateful<gpui::Div>,
        block_id: BlockId,
        whiteboard: DocumentId,
        scene: Option<SceneId>,
        (width, height): (f32, f32),
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let said = |sentence: &'static str, cx: &Context<Self>| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(theme::WHITEBOARD_CARD_TEXT_SIZE))
                .text_color(theme::palette(cx).text_muted)
                .child(sentence)
        };
        if self.workspace.is_in_trash(whiteboard) {
            return picture.child(said("This whiteboard is in the Bin.", cx));
        }
        let Some(board) = self.workspace.whiteboard(whiteboard) else {
            return picture.child(said("This whiteboard is not available.", cx));
        };
        let Some(content) = content_of(board, scene) else {
            return picture.child(said("This whiteboard is empty.", cx));
        };
        let camera = fit_camera(content, width, height);
        let mut views = self.whiteboard_previews.borrow_mut();
        let view = views
            .entry(block_id)
            .or_insert_with(|| self.preview_view(whiteboard, camera));
        if view.id != whiteboard {
            *view = self.preview_view(whiteboard, camera);
        }
        view.camera = camera;
        // What the frame shows is known now, not after it is painted: the
        // elements out of it are left out from the first frame.
        view.canvas_bounds.set(Some(Bounds::new(
            point(px(0.), px(0.)),
            size(px(width), px(height)),
        )));
        view.drawn
            .borrow_mut()
            .refresh(board, view.drawn_versions(board, self.workspace.revision()));
        let parts = self.render_board_parts(board, view, cx);
        picture
            // The dots record where the frame is on screen: what a board
            // opening out of it starts from.
            .child(dot_grid(camera, view.canvas_bounds.clone()))
            .children(parts)
    }

    /// A click on a preview: its frame grows to the edges of the page, then
    /// the board opens from there (see `whiteboard_opening`). Without room
    /// for the animation (reduced motion, nothing to show, a preview not
    /// drawn yet) the board just opens.
    fn open_whiteboard_preview(
        &mut self,
        block: BlockId,
        whiteboard: DocumentId,
        scene: Option<SceneId>,
        cx: &mut Context<Self>,
    ) {
        if self.preview_growth.is_some() {
            return;
        }
        let has_content = self
            .workspace
            .whiteboard(whiteboard)
            .and_then(|board| content_of(board, scene))
            .is_some();
        match self.preview_opening_start(block) {
            Some(start) if has_content && !cx.reduce_motion() => {
                self.preview_growth = Some(PreviewGrowth {
                    block,
                    reversing: false,
                    framing: None,
                    whiteboard,
                    scene,
                    start: start.frame,
                    bounds: start.frame,
                    start_camera: start.camera,
                    view: self.preview_view(whiteboard, start.camera),
                    started: None,
                    opened: false,
                });
                cx.notify();
            }
            _ => self.open_preview_board(block, whiteboard, scene, None, cx),
        }
    }

    /// Opens the board and ends framing what the preview showed (a scene,
    /// or the whole board). With `opening`, its canvas starts there and
    /// grows to the window's.
    fn open_preview_board(
        &mut self,
        block: BlockId,
        whiteboard: DocumentId,
        scene: Option<SceneId>,
        opening: Option<BoardOpening>,
        cx: &mut Context<Self>,
    ) {
        let framed = self
            .workspace
            .whiteboard(whiteboard)
            .and_then(|board| content_of(board, scene));
        let page = self.pane.shown_page;
        self.follow_link(whiteboard, false, cx);
        if self.pane.whiteboard.as_ref().map(|view| view.id) != Some(whiteboard) {
            return;
        }
        self.preview_origin = Some(PreviewOrigin {
            page,
            block,
            whiteboard,
        });
        let scene_is_gone = scene.is_some_and(|scene| {
            self.workspace
                .whiteboard(whiteboard)
                .is_some_and(|board| board.scene(scene).is_none())
        });
        if scene_is_gone {
            self.show_notice("This scene was removed from its whiteboard.");
        }
        let Some(framed) = framed else {
            return;
        };
        if let Some(view) = &mut self.pane.whiteboard {
            view.opening = opening;
        }
        self.glide_to_frame(framed, cx);
    }

    /// The page's card on screen: what the preview grows to.
    fn page_card_bounds(&self, window: &Window) -> Bounds<Pixels> {
        let viewport = window.viewport_size();
        let left = px(self.sidebar_motion.layout().page_left);
        let top = px(self.page_top());
        let inset = px(theme::PAGE_INSET);
        Bounds::new(
            point(left, top),
            size(viewport.width - left - inset, viewport.height - top - inset),
        )
    }

    /// Moves a growing preview on by one frame. At the page's edges it
    /// opens the board, which starts from there. Played backwards, it
    /// shrinks from the page's edges into the preview, and goes.
    pub(super) fn advance_preview_growth(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_preview_return(window, cx);
        let card = self.page_card_bounds(window);
        let Some((block, whiteboard, scene, reversing)) = self
            .preview_growth
            .as_ref()
            .filter(|growth| growth.reversing || !growth.opened)
            .map(|growth| {
                (
                    growth.block,
                    growth.whiteboard,
                    growth.scene,
                    growth.reversing,
                )
            })
        else {
            return;
        };
        let framing = if reversing {
            self.preview_growth
                .as_ref()
                .and_then(|growth| growth.framing)
        } else {
            self.workspace
                .whiteboard(whiteboard)
                .and_then(|board| content_of(board, scene))
                .map(|content| self.framing_of_frame(window.viewport_size(), content))
        };
        // Coming back, the preview is where the page draws it now: it can
        // move while the page's scroll is restored. Out of the window, there
        // is nothing to shrink into.
        let live_frame = reversing
            .then(|| {
                self.whiteboard_previews
                    .borrow()
                    .get(&block)
                    .and_then(|view| view.canvas_bounds())
                    .filter(|frame| frame.intersects(&card))
            })
            .flatten();
        let Some(growth) = &mut self.preview_growth else {
            return;
        };
        if reversing {
            let Some(frame) = live_frame else {
                self.preview_growth = None;
                return cx.notify();
            };
            growth.start = frame;
        }
        let now = Instant::now();
        let started = *growth.started.get_or_insert(now);
        let duration = Duration::from_millis(theme::WHITEBOARD_PREVIEW_GROWTH_MILLIS);
        let progress = (now.saturating_duration_since(started).as_secs_f32()
            / duration.as_secs_f32())
        .clamp(0., 1.);
        // Backwards, the same movement from its end to its start.
        let share = ease_out(if reversing { 1. - progress } else { progress });
        growth.bounds = lerp_bounds(growth.start, card, share);
        // The zoom goes on to the board's final framing from the first
        // moment, and the opening that follows takes it from where this
        // stops: one zoom, not two.
        let inner = size(
            growth.bounds.size.width - px(2.),
            growth.bounds.size.height - px(2.),
        );
        if let Some((to, focus)) = framing {
            let start_middle = point(growth.start.size.width / 2., growth.start.size.height / 2.);
            growth.view.camera = growth_camera(
                growth.start_camera,
                start_middle,
                to,
                focus,
                inner,
                GROWTH_SHARE_OF_THE_ZOOM * share,
            );
            growth
                .view
                .canvas_bounds
                .set(Some(Bounds::new(point(px(0.), px(0.)), inner)));
        }
        window.request_animation_frame();
        if progress < 1. {
            return;
        }
        if reversing {
            // The preview in the page is where it ended.
            self.preview_growth = None;
            return cx.notify();
        }
        growth.opened = true;
        let camera = growth.view.camera;
        let opening = BoardOpening {
            frame: card,
            camera,
        };
        self.open_preview_board(block, whiteboard, scene, Some(opening), cx);
        if self.pane.whiteboard.as_ref().map(|view| view.id) != Some(whiteboard) {
            // The board can't be read: the page stays.
            self.preview_growth = None;
        }
    }

    /// Back, from a board opened out of a preview: the board shrinks to
    /// the page card, then the page shows and the preview shrinks into its
    /// place. `false` when it does not apply (another way into the board,
    /// reduced motion, a glide going on, a preview gone): Back then works as
    /// usual.
    pub(super) fn start_preview_return(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(origin) = self.preview_origin else {
            return false;
        };
        if cx.reduce_motion()
            || self.preview_growth.is_some()
            || self.preview_return.is_some()
            || self.history.previous_document() != Some(origin.page)
            || self.pane.shown_page != origin.page
        {
            return false;
        }
        let Some(view) = &self.pane.whiteboard else {
            return false;
        };
        if view.id != origin.whiteboard
            || view.zoom_menu.opening().is_some()
            || view.opening.is_some()
            || view.zoom_menu.is_gliding()
        {
            return false;
        }
        let Some(full) = view.canvas_bounds() else {
            return false;
        };
        let current_camera = view.camera;
        let Some((block_index, whiteboard, scene, frame)) = self.preview_block(origin.block) else {
            return false;
        };
        let Some(content) = self
            .workspace
            .whiteboard(whiteboard)
            .and_then(|board| content_of(board, scene))
        else {
            return false;
        };
        let framing = self.framing_of_frame(full.size, content);
        // Where the board must be when it is as small as the page card:
        // what the growing preview reached at the page's edges.
        let card = self.page_card_bounds(window);
        let (width, height) = self.preview_size(block_index, frame);
        let card_camera = growth_camera(
            fit_camera(content, width, height),
            point(px((width - 2.) / 2.), px((height - 2.) / 2.)),
            framing.0,
            framing.1,
            size(card.size.width - px(2.), card.size.height - px(2.)),
            GROWTH_SHARE_OF_THE_ZOOM,
        );
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        view.zoom_menu.start_closing(
            current_camera,
            framing.1,
            ActiveOpening::closing(
                BoardOpening {
                    frame: card,
                    camera: card_camera,
                },
                full,
            ),
        );
        self.preview_return = Some(PreviewReturn {
            origin,
            framing,
            is_ready: false,
        });
        self.close_fields(cx);
        self.close_panel(cx);
        cx.notify();
        true
    }

    /// The board is as small as the page card: shows the page, with the
    /// board's picture over it shrinking into the preview.
    fn finish_preview_return(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(coming_back) = self
            .preview_return
            .filter(|coming_back| coming_back.is_ready)
        else {
            return;
        };
        self.preview_return = None;
        let origin = coming_back.origin;
        let still_wanted = self.history.previous_document() == Some(origin.page)
            && self
                .pane
                .whiteboard
                .as_ref()
                .is_some_and(|view| view.id == origin.whiteboard);
        self.go_back_now(cx);
        if !still_wanted || self.pane.shown_page != origin.page {
            return;
        }
        let Some((block_index, whiteboard, scene, frame)) = self.preview_block(origin.block) else {
            return;
        };
        let Some(content) = self
            .workspace
            .whiteboard(whiteboard)
            .and_then(|board| content_of(board, scene))
        else {
            return;
        };
        let Some(target) = self.preview_opening_start(origin.block) else {
            return;
        };
        let (width, height) = self.preview_size(block_index, frame);
        let start_camera = fit_camera(content, width, height);
        let card = self.page_card_bounds(window);
        self.preview_growth = Some(PreviewGrowth {
            block: origin.block,
            reversing: true,
            framing: Some(coming_back.framing),
            whiteboard,
            scene,
            start: target.frame,
            bounds: card,
            start_camera,
            view: self.preview_view(whiteboard, start_camera),
            started: None,
            opened: false,
        });
    }

    /// The size a preview with `frame`, at `block_index`, is drawn at.
    fn preview_size(&self, block_index: usize, frame: EmbedFrame) -> (f32, f32) {
        let room = self.preview_room(block_index);
        let width = match frame.align {
            EmbedAlign::Full => room,
            _ => f32::from(frame.width).min(room),
        };
        (width, f32::from(frame.height))
    }

    /// Lets go of the picture of a preview opening its board: the document
    /// is left before the board took over. (One shrinking back to its page
    /// is not that one.)
    pub(super) fn drop_opening_picture(&mut self) {
        if self
            .preview_growth
            .as_ref()
            .is_some_and(|growth| !growth.reversing)
        {
            self.preview_growth = None;
        }
    }

    /// Lets the growing preview go once the board has taken over: it knows
    /// how big its canvas is and its own opening has started over the same
    /// picture.
    pub(super) fn finish_preview_growth(&mut self) {
        // The board was left before it took over (Back, another document).
        if self
            .preview_growth
            .as_ref()
            .is_some_and(|growth| growth.opened && !growth.reversing)
            && self.pane.whiteboard.is_none()
        {
            self.preview_growth = None;
            return;
        }
        let board_has_taken_over = self
            .pane
            .whiteboard
            .as_ref()
            .is_some_and(|view| view.canvas_bounds().is_some() && view.opening.is_none());
        if self
            .preview_growth
            .as_ref()
            .is_some_and(|growth| growth.opened && !growth.reversing)
            && board_has_taken_over
        {
            self.preview_growth = None;
        }
    }

    /// The preview while it grows: above the page, in the window.
    pub(super) fn render_preview_growth(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let growth = self.preview_growth.as_ref()?;
        let board = self.workspace.whiteboard(growth.whiteboard)?;
        growth.view.drawn.borrow_mut().refresh(
            board,
            growth.view.drawn_versions(board, self.workspace.revision()),
        );
        let parts = self.render_board_parts(board, &growth.view, cx);
        let palette = theme::palette(cx);
        Some(
            div()
                .id("whiteboard-preview-growth")
                .debug_selector(|| "whiteboard-preview-growth".to_string())
                .absolute()
                .left(growth.bounds.origin.x)
                .top(growth.bounds.origin.y)
                .w(growth.bounds.size.width)
                .h(growth.bounds.size.height)
                .rounded(px(theme::PAGE_CORNER_RADIUS))
                .border_1()
                .border_color(palette.stroke)
                .bg(palette.app_background)
                .overflow_hidden()
                // The page under it waits.
                .occlude()
                .child(dot_grid(
                    growth.view.camera,
                    growth.view.canvas_bounds.clone(),
                ))
                .children(parts)
                .into_any_element(),
        )
    }

    /// Where the preview `block` is on screen and how it frames its board:
    /// what a board opening out of it starts from. `None` before the
    /// preview was drawn.
    fn preview_opening_start(&self, block: BlockId) -> Option<BoardOpening> {
        let views = self.whiteboard_previews.borrow();
        let view = views.get(&block)?;
        Some(BoardOpening {
            frame: view.canvas_bounds()?,
            camera: view.camera,
        })
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{CanvasSize, Caret, DocumentKind, Workspace};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use crate::editor::GoBack;
    use gpui::ListOffset;

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    /// A page "Notes" and a whiteboard "Sketch" holding one card, "Kyoto".
    fn notes_and_a_sketch() -> (Workspace, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let sketch = workspace.create_whiteboard("Sketch");
        workspace
            .create_on_whiteboard(sketch, DocumentKind::Page, "Kyoto", CanvasPoint::default())
            .unwrap();
        (workspace, notes, sketch)
    }

    /// Opens `notes` in a window big enough for the text to be 660 wide.
    fn open_notes(
        cx: &mut TestAppContext,
        workspace: Workspace,
        notes: DocumentId,
    ) -> (gpui::Entity<Editor>, &mut VisualTestContext) {
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        cx.run_until_parked();
        (editor, cx)
    }

    #[gpui::test]
    fn a_preview_draws_the_boards_elements_in_a_frame_as_wide_as_the_text(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (_editor, cx) = open_notes(cx, workspace, notes);
        assert!(is_drawn("whiteboard-card-0", cx));
        let frame = cx.debug_bounds("whiteboard-preview-1").unwrap();
        let text_width = theme::PAGE_WIDTH - 2. * theme::PAGE_SIDE_PADDING;
        assert!((frame.size.width - px(text_width)).abs() < px(1.));
        assert_eq!(frame.size.height, px(f32::from(EmbedFrame::DEFAULT_HEIGHT)));
    }

    #[gpui::test]
    fn a_centred_preview_keeps_its_own_width_in_the_middle_of_the_text(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        // The first one is as wide as the text: it tells where the text is.
        let full = workspace
            .place_whiteboard_embed(notes, 1, sketch, None)
            .unwrap();
        let centred = workspace
            .place_whiteboard_embed(notes, full, sketch, None)
            .unwrap();
        let block = workspace.page(notes).unwrap().blocks[centred].id;
        workspace.set_embed_frame(
            notes,
            block,
            EmbedFrame {
                align: EmbedAlign::Centre,
                width: 300,
                height: 200,
            },
        );
        let (_editor, cx) = open_notes(cx, workspace, notes);
        let text = cx.debug_bounds("whiteboard-preview-1").unwrap();
        let frame = cx.debug_bounds("whiteboard-preview-2").unwrap();
        assert_eq!(frame.size.width, px(300.));
        assert!((frame.center().x - text.center().x).abs() < px(1.));
    }

    #[gpui::test]
    fn a_preview_of_a_board_in_the_bin_or_an_empty_one_says_so(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        let empty = workspace.create_whiteboard("Empty");
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        workspace.place_whiteboard_embed(notes, 1, empty, None);
        workspace.move_to_trash(sketch).unwrap();
        let (_editor, cx) = open_notes(cx, workspace, notes);
        assert!(is_drawn("whiteboard-preview-1", cx));
        assert!(is_drawn("whiteboard-preview-2", cx));
        assert!(!is_drawn("whiteboard-card-0", cx));
    }

    #[gpui::test]
    fn a_click_on_a_preview_opens_its_board(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        click("whiteboard-preview-1", cx);
        finish_growth(&editor, cx);
        editor.read_with(cx, |editor, _| {
            let shown = editor.pane.whiteboard.as_ref().map(|view| view.id);
            assert_eq!(shown, Some(sketch));
        });
    }

    #[gpui::test]
    fn a_preview_follows_the_board_when_it_changes(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        assert!(!is_drawn("whiteboard-card-1", cx));
        editor.update(cx, |editor, cx| {
            editor
                .workspace
                .create_on_whiteboard(
                    sketch,
                    DocumentKind::Page,
                    "Osaka",
                    CanvasPoint::new(300., 0.),
                )
                .unwrap();
            cx.notify();
        });
        assert!(is_drawn("whiteboard-card-1", cx));
    }

    fn rect(x: f32, y: f32, width: f32, height: f32) -> CanvasRect {
        CanvasRect::new(CanvasPoint::new(x, y), CanvasSize::new(width, height))
    }

    /// Where `canvas_point` lands in a frame, from its top-left corner.
    fn on_frame(camera: Camera, canvas_point: CanvasPoint) -> (f32, f32) {
        let point = camera.to_view(canvas_point);
        (f32::from(point.x), f32::from(point.y))
    }

    #[test]
    fn a_wide_scene_fits_the_frame_width_and_is_centred() {
        let camera = fit_camera(rect(100., 50., 1000., 200.), 500., 400.);
        // 500 - 2 * 24 = 452 pixels for 1000 units.
        assert!((camera.zoom - 0.452).abs() < 1e-4, "{}", camera.zoom);
        let (centre_x, centre_y) = on_frame(camera, CanvasPoint::new(600., 150.));
        assert!((centre_x - 250.).abs() < 1e-2 && (centre_y - 200.).abs() < 1e-2);
    }

    #[test]
    fn a_tall_scene_fits_the_frame_height() {
        let camera = fit_camera(rect(0., 0., 100., 1000.), 600., 300.);
        assert!((camera.zoom - 0.252).abs() < 1e-4, "{}", camera.zoom);
    }

    #[test]
    fn a_small_scene_is_not_magnified_past_the_limit() {
        let camera = fit_camera(rect(0., 0., 10., 10.), 560., 320.);
        assert_eq!(camera.zoom, PREVIEW_MAX_ZOOM);
    }

    #[test]
    fn a_huge_scene_never_zooms_out_past_the_boards_range() {
        let camera = fit_camera(rect(0., 0., 1e6, 1e6), 560., 320.);
        assert_eq!(camera.zoom, theme::WHITEBOARD_ZOOM_RANGE.0);
    }

    #[test]
    fn a_line_with_no_height_still_fits() {
        let camera = fit_camera(rect(0., 0., 300., 0.), 560., 320.);
        assert!(camera.zoom.is_finite() && camera.zoom > 0.);
    }

    #[test]
    fn a_frame_smaller_than_its_padding_still_gives_a_camera() {
        let camera = fit_camera(rect(0., 0., 300., 300.), 10., 10.);
        assert!(camera.zoom.is_finite() && camera.zoom > 0.);
    }
    /// The previews of the open page, in order.
    fn previews(
        editor: &gpui::Entity<Editor>,
        cx: &mut VisualTestContext,
    ) -> Vec<(DocumentId, Option<SceneId>, EmbedFrame)> {
        editor.read_with(cx, |editor, _| {
            editor
                .page()
                .blocks
                .iter()
                .filter_map(|block| match block.kind {
                    atelier_core::BlockKind::WhiteboardEmbed {
                        whiteboard,
                        scene,
                        frame,
                    } => Some((whiteboard, scene, frame)),
                    _ => None,
                })
                .collect()
        })
    }

    #[gpui::test]
    fn the_alignment_menu_moves_the_frame_without_opening_the_board(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        click("preview-align-1", cx);
        assert!(is_drawn("preview-menu", cx));
        click("preview-align-Centre", cx);
        assert_eq!(previews(&editor, cx)[0].2.align, EmbedAlign::Centre);
        editor.read_with(cx, |editor, _| {
            assert!(editor.preview_menu.is_none(), "the menu closed");
            assert!(editor.pane.whiteboard.is_none(), "the board stayed closed");
        });
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(previews(&editor, cx)[0].2.align, EmbedAlign::Full);
    }

    #[gpui::test]
    fn escape_closes_the_pill_menu(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        click("preview-more-1", cx);
        assert!(is_drawn("preview-menu", cx));
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| assert!(editor.preview_menu.is_none()));
    }

    #[gpui::test]
    fn the_source_button_changes_the_board_and_keeps_the_frame(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        let plan = workspace.create_whiteboard("Plan");
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let block = workspace.page(notes).unwrap().blocks[1].id;
        let frame = EmbedFrame {
            align: EmbedAlign::Right,
            width: 320,
            height: 200,
        };
        workspace.set_embed_frame(notes, block, frame);
        let (editor, cx) = open_notes(cx, workspace, notes);
        click("preview-source-1", cx);
        cx.simulate_input("pla");
        cx.simulate_keystrokes("enter");
        assert_eq!(previews(&editor, cx), [(plan, None, frame)]);
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.whiteboard.is_none(), "the board stayed closed");
        });
    }

    #[gpui::test]
    fn the_more_menu_duplicates_and_deletes_the_preview(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        click("preview-more-1", cx);
        click("preview-duplicate", cx);
        assert_eq!(previews(&editor, cx).len(), 2);
        click("preview-more-1", cx);
        click("preview-delete", cx);
        assert_eq!(previews(&editor, cx).len(), 1);
    }

    #[gpui::test]
    fn the_more_menu_opens_the_board(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        click("preview-more-1", cx);
        click("preview-open", cx);
        finish_growth(&editor, cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.pane.whiteboard.as_ref().map(|view| view.id),
                Some(sketch)
            );
        });
    }
    /// Plays the growth of a preview to its end, and the frames after it:
    /// the board opens under it, learns how big it is, and starts to open.
    fn finish_growth(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            if let Some(growth) = &mut editor.preview_growth {
                growth.started = Some(Instant::now() - Duration::from_secs(5));
            }
            cx.notify();
        });
        cx.run_until_parked();
        for _ in 0..2 {
            editor.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn a_click_on_a_preview_grows_it_over_the_page_before_the_board_opens(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        let frame = cx.debug_bounds("whiteboard-preview-1").unwrap();
        click("whiteboard-preview-1", cx);
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let growth = editor.preview_growth.as_ref().expect("it is growing");
            // It starts on the frame the preview had: its inside, within
            // the border.
            let gap = |first: Pixels, second: Pixels| f32::from(first - second).abs();
            assert!(gap(growth.start.origin.x, frame.origin.x) <= 2.);
            assert!(gap(growth.start.size.width, frame.size.width) <= 4.);
            assert!(editor.pane.whiteboard.is_none(), "the page stays under it");
        });
        assert!(is_drawn("whiteboard-preview-growth", cx));
        // Halfway the page is still there, and it is not clickable.
        editor.update(cx, |editor, _| {
            let growth = editor.preview_growth.as_mut().unwrap();
            growth.started = Some(Instant::now() - Duration::from_millis(100));
        });
        editor.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let growth = editor.preview_growth.as_ref().unwrap();
            assert!(growth.bounds.size.width > growth.start.size.width);
            assert!(editor.pane.whiteboard.is_none());
        });
    }

    #[gpui::test]
    fn the_preview_grows_to_the_edges_of_the_page_then_the_board_opens_from_there(
        cx: &mut TestAppContext,
    ) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        click("whiteboard-preview-1", cx);
        cx.run_until_parked();
        editor.update(cx, |editor, cx| {
            if let Some(growth) = &mut editor.preview_growth {
                growth.started = Some(Instant::now() - Duration::from_secs(5));
            }
            cx.notify();
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let view = editor.pane.whiteboard.as_ref().expect("the board is open");
            assert_eq!(view.id, sketch);
            let growth = editor.preview_growth.as_ref().expect("still over it");
            assert!(growth.opened);
            // The board opens from the page's edges: right of the
            // sidebar's place, inset from the window's.
            let start = view.opening.expect("it starts from the page's edges");
            assert_eq!(start.frame, growth.bounds);
            assert!(f32::from(start.frame.size.width) < 1400.);
        });
        // The frames after: the board learns its size and opens.
        for _ in 0..2 {
            editor.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
        editor.read_with(cx, |editor, _| {
            let view = editor.pane.whiteboard.as_ref().unwrap();
            assert!(view.opening.is_none(), "the animation has started");
            assert!(view.zoom_menu.opening().is_some(), "the canvas is growing");
            assert!(editor.preview_growth.is_none(), "the board took over");
        });
        editor.update(cx, |editor, cx| {
            editor.pane.whiteboard.as_mut().unwrap().finish_glide();
            cx.notify();
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let view = editor.pane.whiteboard.as_ref().unwrap();
            assert!(view.zoom_menu.opening().is_none());
        });
        assert!(is_drawn("whiteboard-card-0", cx));
    }

    #[gpui::test]
    fn the_controls_stay_hidden_while_the_board_opens(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        click("whiteboard-preview-1", cx);
        finish_growth(&editor, cx);
        assert!(
            !is_drawn("whiteboard-zoom-menu", cx),
            "no zoom menu while it grows"
        );
        editor.update(cx, |editor, cx| {
            editor.pane.whiteboard.as_mut().unwrap().finish_glide();
            cx.notify();
        });
        cx.run_until_parked();
        assert!(is_drawn("whiteboard-zoom-menu", cx));
    }

    #[gpui::test]
    fn an_empty_board_opens_without_an_animation(cx: &mut TestAppContext) {
        let (mut workspace, notes, _) = notes_and_a_sketch();
        let empty = workspace.create_whiteboard("Empty");
        workspace.place_whiteboard_embed(notes, 1, empty, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        click("whiteboard-preview-1", cx);
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let view = editor.pane.whiteboard.as_ref().unwrap();
            assert_eq!(view.id, empty);
            assert!(editor.preview_growth.is_none());
            assert!(view.opening.is_none());
            assert!(view.zoom_menu.opening().is_none());
        });
        assert!(is_drawn("whiteboard-zoom-menu", cx));
    }

    /// The frame saved for the preview at block 1 of `notes`.
    fn saved_frame(
        editor: &gpui::Entity<Editor>,
        notes: DocumentId,
        cx: &mut VisualTestContext,
    ) -> EmbedFrame {
        editor.read_with(cx, |editor, _| {
            match editor.workspace.page(notes).unwrap().blocks[1].kind {
                atelier_core::BlockKind::WhiteboardEmbed { frame, .. } => frame,
                _ => panic!("block 1 is not a preview"),
            }
        })
    }

    /// Drags the handle `handle` of the preview at block 1 by `(dx, dy)`.
    fn drag_handle(handle: &'static str, (dx, dy): (f32, f32), cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let start = cx.debug_bounds(handle).unwrap().center();
        let end = point(start.x + px(dx), start.y + px(dy));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn dragging_the_bottom_edge_changes_the_height_and_undo_gives_it_back(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        drag_handle("preview-resize-bottom-1", (0., 80.), cx);
        let frame = saved_frame(&editor, notes, cx);
        assert_eq!(frame.height, EmbedFrame::DEFAULT_HEIGHT + 80);
        assert_eq!(frame.align, EmbedAlign::Full, "the width is untouched");
        let drawn = cx.debug_bounds("whiteboard-preview-1").unwrap();
        assert_eq!(drawn.size.height, px(f32::from(frame.height)));
        assert!(editor.read_with(cx, |editor, _| editor.pane.whiteboard.is_none()));
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(saved_frame(&editor, notes, cx), EmbedFrame::default());
    }

    #[gpui::test]
    fn dragging_a_side_of_a_full_width_frame_makes_it_a_left_one(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        let text_width = theme::PAGE_WIDTH - 2. * theme::PAGE_SIDE_PADDING;
        drag_handle("preview-resize-corner-right-1", (-100., 40.), cx);
        let frame = saved_frame(&editor, notes, cx);
        assert_eq!(frame.align, EmbedAlign::Left);
        assert_eq!(frame.width, (text_width - 100.) as u16);
        assert_eq!(frame.height, EmbedFrame::DEFAULT_HEIGHT + 40);
    }

    #[gpui::test]
    fn a_frame_is_never_wider_than_the_text_nor_smaller_than_the_limits(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        // Far enough to hit the limits, near enough to stay in the window.
        drag_handle("preview-resize-corner-right-1", (-600., -200.), cx);
        let frame = saved_frame(&editor, notes, cx);
        assert_eq!(frame.width, EmbedFrame::MIN_WIDTH);
        assert_eq!(frame.height, EmbedFrame::MIN_HEIGHT);
        drag_handle("preview-resize-corner-right-1", (700., 0.), cx);
        let text_width = theme::PAGE_WIDTH - 2. * theme::PAGE_SIDE_PADDING;
        assert_eq!(saved_frame(&editor, notes, cx).width, text_width as u16);
    }

    #[gpui::test]
    fn a_right_aligned_frame_is_resized_by_its_left_edge(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        let block = workspace
            .place_whiteboard_embed(notes, 1, sketch, None)
            .map(|index| workspace.page(notes).unwrap().blocks[index].id)
            .unwrap();
        workspace.set_embed_frame(
            notes,
            block,
            EmbedFrame {
                align: EmbedAlign::Right,
                width: 400,
                height: 300,
            },
        );
        let (editor, cx) = open_notes(cx, workspace, notes);
        assert!(!is_drawn("preview-resize-right-1", cx));
        drag_handle("preview-resize-left-1", (-60., 0.), cx);
        let frame = saved_frame(&editor, notes, cx);
        assert_eq!((frame.align, frame.width), (EmbedAlign::Right, 460));
    }

    #[gpui::test]
    fn a_centred_frame_changes_twice_as_fast_as_the_pointer(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        let block = workspace
            .place_whiteboard_embed(notes, 1, sketch, None)
            .map(|index| workspace.page(notes).unwrap().blocks[index].id)
            .unwrap();
        workspace.set_embed_frame(
            notes,
            block,
            EmbedFrame {
                align: EmbedAlign::Centre,
                width: 400,
                height: 300,
            },
        );
        let (editor, cx) = open_notes(cx, workspace, notes);
        assert!(is_drawn("preview-resize-left-1", cx));
        drag_handle("preview-resize-right-1", (50., 0.), cx);
        assert_eq!(saved_frame(&editor, notes, cx).width, 500);
    }

    #[gpui::test]
    fn escape_puts_a_dragged_frame_back(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        let start = cx.debug_bounds("preview-resize-bottom-1").unwrap().center();
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            point(start.x, start.y + px(100.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.run_until_parked();
        let during = cx.debug_bounds("whiteboard-preview-1").unwrap();
        assert_eq!(during.size.height, px(420.), "it follows the pointer");
        assert!(is_drawn("preview-resize-cursor", cx));
        cx.simulate_keystrokes("escape");
        cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(saved_frame(&editor, notes, cx), EmbedFrame::default());
        let after = cx.debug_bounds("whiteboard-preview-1").unwrap();
        assert_eq!(after.size.height, px(320.));
    }

    #[gpui::test]
    fn a_double_click_on_an_edge_gives_the_default_size_and_keeps_the_alignment(
        cx: &mut TestAppContext,
    ) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        let block = workspace
            .place_whiteboard_embed(notes, 1, sketch, None)
            .map(|index| workspace.page(notes).unwrap().blocks[index].id)
            .unwrap();
        workspace.set_embed_frame(
            notes,
            block,
            EmbedFrame {
                align: EmbedAlign::Left,
                width: 300,
                height: 200,
            },
        );
        let (editor, cx) = open_notes(cx, workspace, notes);
        let at = cx.debug_bounds("preview-resize-bottom-1").unwrap().center();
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
        let frame = saved_frame(&editor, notes, cx);
        assert_eq!(
            frame,
            EmbedFrame {
                align: EmbedAlign::Left,
                width: EmbedFrame::DEFAULT_WIDTH,
                height: EmbedFrame::DEFAULT_HEIGHT
            }
        );
    }

    /// Opens the preview at block 1 and plays its opening to the end.
    fn open_and_settle(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) {
        click("whiteboard-preview-1", cx);
        finish_growth(editor, cx);
        editor.update(cx, |editor, cx| {
            editor.pane.whiteboard.as_mut().unwrap().finish_glide();
            cx.notify();
        });
        cx.run_until_parked();
    }

    /// Makes what is moving on screen reach its end at the next frame.
    fn run_out_the_clock(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            let long_ago = Instant::now() - Duration::from_secs(5);
            if let Some(view) = &mut editor.pane.whiteboard {
                view.run_out_the_glide();
            }
            if let Some(growth) = &mut editor.preview_growth {
                growth.started = Some(long_ago);
            }
            cx.notify();
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn back_shrinks_the_board_to_the_page_then_into_its_preview(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        open_and_settle(&editor, cx);
        let board = editor.read_with(cx, |editor, _| editor.pane.whiteboard.is_some());
        assert!(board);

        cx.dispatch_action(GoBack);
        cx.run_until_parked();
        // The board is still there, shrinking from the window's edges.
        editor.read_with(cx, |editor, _| {
            let view = editor.pane.whiteboard.as_ref().expect("still the board");
            let opening = view.zoom_menu.opening().expect("it is shrinking");
            assert!(opening.reversed);
            assert_eq!(opening.container, opening.full);
            assert!(editor.preview_return.is_some());
        });
        assert!(
            !is_drawn("whiteboard-zoom-menu", cx),
            "no controls while it moves"
        );

        // At the page card's size, the page shows under the preview.
        run_out_the_clock(&editor, cx);
        editor.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.whiteboard.is_none(), "back on the page");
            let growth = editor.preview_growth.as_ref().expect("the preview shrinks");
            assert!(growth.reversing);
            assert!(editor.preview_return.is_none());
        });
        assert!(is_drawn("whiteboard-preview-growth", cx));
        assert!(is_drawn("whiteboard-preview-1", cx), "the page is under it");

        // At the preview's place, it gives way to the preview itself.
        run_out_the_clock(&editor, cx);
        editor.read_with(cx, |editor, _| assert!(editor.preview_growth.is_none()));
        assert!(!is_drawn("whiteboard-preview-growth", cx));
        let frame = cx.debug_bounds("whiteboard-preview-1").unwrap();
        assert_eq!(frame.size.height, px(320.));
    }

    #[gpui::test]
    fn back_from_a_board_opened_another_way_goes_straight_to_the_page(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        editor.update(cx, |editor, cx| editor.open_document(sketch, cx));
        cx.run_until_parked();
        cx.dispatch_action(GoBack);
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.whiteboard.is_none());
            assert!(editor.preview_return.is_none());
            assert!(editor.preview_growth.is_none());
        });
    }

    #[gpui::test]
    fn back_without_its_preview_goes_straight_to_the_page(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        open_and_settle(&editor, cx);
        // The preview is gone from the page (as an undo may do).
        editor.update(cx, |editor, _| {
            let page = editor.pane.shown_page;
            editor.workspace.edit_page(page, |page| {
                page.blocks.remove(1);
                None::<atelier_core::Caret>
            });
        });
        cx.dispatch_action(GoBack);
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.whiteboard.is_none());
            assert!(editor.preview_return.is_none());
        });
    }

    #[gpui::test]
    fn leaving_the_board_while_it_opens_leaves_no_picture_over_the_page(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        click("whiteboard-preview-1", cx);
        // The board is opened under the picture, which waits for it to take over.
        editor.update(cx, |editor, cx| {
            let long_ago = Instant::now() - Duration::from_secs(5);
            editor.preview_growth.as_mut().unwrap().started = Some(long_ago);
            cx.notify();
        });
        cx.run_until_parked();
        cx.dispatch_action(GoBack);
        cx.run_until_parked();
        editor.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.whiteboard.is_none());
            assert!(editor.preview_growth.is_none());
        });
    }

    #[gpui::test]
    fn back_shows_the_page_scrolled_to_the_preview_it_came_from(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        // A long page, with the preview at its end.
        workspace.edit_page(notes, |page| {
            for _ in 0..40 {
                let last = page.blocks.len() - 1;
                page.insert_block_after(last, atelier_core::BlockKind::Paragraph);
            }
            None::<atelier_core::Caret>
        });
        let last = workspace.page(notes).unwrap().blocks.len() - 1;
        let preview = workspace
            .place_whiteboard_embed(notes, last, sketch, None)
            .unwrap();
        let (editor, cx) = open_notes(cx, workspace, notes);
        editor.update(cx, |editor, cx| {
            let last_item = editor.pane.listed_items.len() - 1;
            editor.pane.block_list.scroll_to(ListOffset {
                item_ix: last_item,
                offset_in_item: px(0.),
            });
            cx.notify();
        });
        cx.run_until_parked();
        let selector: &'static str =
            Box::leak(format!("whiteboard-preview-{preview}").into_boxed_str());
        let before = cx.debug_bounds(selector).expect("the preview is in view");
        click(selector, cx);
        finish_growth(&editor, cx);
        editor.update(cx, |editor, cx| {
            editor.pane.whiteboard.as_mut().unwrap().finish_glide();
            cx.notify();
        });
        cx.run_until_parked();
        cx.dispatch_action(GoBack);
        cx.run_until_parked();
        run_out_the_clock(&editor, cx);
        editor.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        run_out_the_clock(&editor, cx);
        let after = cx
            .debug_bounds(selector)
            .expect("the page shows the preview again");
        assert_eq!(after, before, "the page is where it was left");
    }

    /// The drawings the previews of blocks 1 and 2 draw with.
    fn drawings_of_previews(
        editor: &gpui::Entity<Editor>,
        cx: &mut VisualTestContext,
    ) -> Vec<std::rc::Rc<std::cell::RefCell<crate::editor::whiteboard_strokes::DrawnBoard>>> {
        editor.read_with(cx, |editor, _| {
            let page = editor.page();
            let previews: Vec<BlockId> = page
                .blocks
                .iter()
                .filter(|block| {
                    matches!(block.kind, atelier_core::BlockKind::WhiteboardEmbed { .. })
                })
                .map(|block| block.id)
                .collect();
            let views = editor.whiteboard_previews.borrow();
            previews
                .iter()
                .filter_map(|block| views.get(block).map(|view| view.drawn.clone()))
                .collect()
        })
    }

    #[gpui::test]
    fn the_previews_of_one_board_draw_with_one_drawing_and_other_boards_with_theirs(
        cx: &mut TestAppContext,
    ) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        let other = workspace.create_whiteboard("Other");
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        workspace.place_whiteboard_embed(notes, 1, other, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        let drawings = drawings_of_previews(&editor, cx);
        // The preview of the empty "Other" board draws nothing, so it has no
        // view; the two of "Sketch" share one.
        assert_eq!(drawings.len(), 2);
        assert!(std::rc::Rc::ptr_eq(&drawings[0], &drawings[1]));
    }

    #[gpui::test]
    fn a_change_of_the_board_reaches_all_its_previews_at_once(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        for drawing in drawings_of_previews(&editor, cx) {
            assert_eq!(drawing.borrow().part_count(), 1);
        }
        editor.update(cx, |editor, cx| {
            editor
                .workspace
                .create_on_whiteboard(
                    sketch,
                    DocumentKind::Page,
                    "Osaka",
                    CanvasPoint::new(300., 0.),
                )
                .unwrap();
            cx.notify();
        });
        cx.run_until_parked();
        for drawing in drawings_of_previews(&editor, cx) {
            assert_eq!(drawing.borrow().part_count(), 2);
        }
    }

    #[gpui::test]
    fn the_shared_drawing_goes_when_the_page_has_no_preview_of_its_board(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch) = notes_and_a_sketch();
        workspace.place_whiteboard_embed(notes, 1, sketch, None);
        let (editor, cx) = open_notes(cx, workspace, notes);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.preview_drawings.borrow().len(), 1);
        });
        editor.update(cx, |editor, cx| {
            let page = editor.pane.shown_page;
            editor.workspace.edit_page(page, |page| {
                page.blocks.remove(1);
                None::<atelier_core::Caret>
            });
            cx.notify();
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(editor.preview_drawings.borrow().is_empty());
        });
    }
}
