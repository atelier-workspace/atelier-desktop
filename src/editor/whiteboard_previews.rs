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
//! - What the frame shows when there is nothing to show (a board in the Bin
//!   or deleted, an empty board) is said in words, never left blank.

use std::rc::Rc;

use atelier_core::{
    BlockId, CanvasPoint, CanvasRect, DocumentId, EmbedAlign, EmbedFrame, SceneId, Whiteboard,
};
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, CursorStyle, Window, div, point, prelude::*, px, size,
};

use super::Editor;
use super::whiteboard_view::{Camera, WhiteboardView, dot_grid};
use crate::theme;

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
        let text_width = theme::PAGE_WIDTH
            - 2. * theme::PAGE_SIDE_PADDING
            - theme::INDENT_WIDTH * block.depth as f32;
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
        let picture = div()
            .id(("whiteboard-preview", block_index))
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
                    editor.open_whiteboard_preview(whiteboard, scene, cx);
                },
            ));
        row.child(self.fill_preview(picture, block.id, whiteboard, scene, (width, height), cx))
            .into_any_element()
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
            .or_insert_with(|| WhiteboardView::new(whiteboard, camera));
        if view.id != whiteboard {
            *view = WhiteboardView::new(whiteboard, camera);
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
            .child(dot_grid(camera, Rc::default()))
            .children(parts)
    }

    /// A click on a preview: opens the board, and glides to the scene if
    /// the preview frames one.
    fn open_whiteboard_preview(
        &mut self,
        whiteboard: DocumentId,
        scene: Option<SceneId>,
        cx: &mut Context<Self>,
    ) {
        match scene {
            Some(scene) => self.follow_scene_link(whiteboard, scene, false, cx),
            None => self.follow_link(whiteboard, false, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{CanvasSize, Caret, DocumentKind, Workspace};
    use gpui::{TestAppContext, VisualTestContext};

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
}
