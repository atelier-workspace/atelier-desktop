//! What a whiteboard shows over its elements for a moment (ADR 0069):
//!
//! - the **dots** an arrow can hold on, around the pointer that draws it.
//!   They grow as the pointer comes near and shrink when it leaves; the one
//!   the arrow would snap to is larger;
//! - the outline of the **scene** whose line is hovered in the list;
//! - the outlines of what a **section** holds while it is resized: what
//!   would move with it.
//!
//! Each frame, [`Editor::advance_board_marks`] says what should show, and
//! [`render_board_marks`] draws it as grown as it is.

use std::time::Instant;

use atelier_core::{CanvasPoint, CanvasRect, ElementId, ElementSide, SceneId, Whiteboard};
use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, Pixels, Point, Window, canvas, fill, outline,
    point, prelude::*, px, size,
};

use super::Editor;
use super::growth::Growths;
use super::whiteboard_gestures::{BoardGesture, snap_reach};
use super::whiteboard_tools::BoardTool;
use super::whiteboard_view::WhiteboardView;
use crate::theme;

/// Something outlined for a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Outlined {
    Element(ElementId),
    /// A whole scene, in one frame.
    Scene(SceneId),
}

/// The marks of the board shown, part of its view.
#[derive(Debug, Default)]
pub(super) struct BoardMarks {
    /// The dots near the pointer.
    dots: Growths<(ElementId, ElementSide)>,
    /// The dot the arrow would snap to.
    aimed_dot: Growths<(ElementId, ElementSide)>,
    /// The area around the pointer where dots show.
    zone: Growths<()>,
    outlines: Growths<Outlined>,
    /// The element under the pointer, which shows where arrows can start.
    arrow_source: Growths<ElementId>,
    /// The ground under a pinned sidebar.
    sidebar_ground: Growths<()>,
    /// Whether something was under the sidebar, and for which frame of
    /// which board it was worked out.
    under_sidebar: Option<(SidebarCover, bool)>,
    /// The scene whose line is hovered.
    hovered_scene: Option<SceneId>,
}

/// What tells whether something is under the sidebar: the board's version,
/// its preview's, the view, and the sidebar's width.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SidebarCover {
    versions: (u64, u64),
    seen: CanvasRect,
    width: f32,
}

impl BoardMarks {
    /// How much the ground under a pinned sidebar shows, from 0 to 1.
    pub(super) fn sidebar_ground_amount(&self) -> f32 {
        self.sidebar_ground.amount((), Instant::now()).clamp(0., 1.)
    }

    /// The elements whose dots show under the pointer, or fade away, with
    /// how much of them shows.
    pub(super) fn arrow_sources(&self) -> Vec<(ElementId, f32)> {
        self.arrow_source
            .amounts(Instant::now())
            .map(|(element, amount)| (element, amount.clamp(0., 1.)))
            .collect()
    }

    /// How many dots are growing or there.
    #[cfg(test)]
    pub(super) fn dot_count(&self) -> usize {
        self.dots.amounts(Instant::now()).count()
    }

    /// How many outlines are growing or there.
    #[cfg(test)]
    pub(super) fn outline_count(&self) -> usize {
        self.outlines.amounts(Instant::now()).count()
    }
}

impl Editor {
    /// The closed hand, wherever the pointer goes during a drag.
    pub(super) fn render_board_drag_cursor(&self) -> Option<impl IntoElement> {
        self.drags_on_board().then(|| {
            canvas(
                |_, _, _| {},
                |_, _, window, _| window.set_window_cursor_style(CursorStyle::ClosedHand),
            )
            .absolute()
            .size_full()
        })
    }

    /// The pointer entered or left the line of `scene`.
    pub(super) fn hover_scene(&mut self, scene: SceneId, is_hovered: bool, cx: &mut Context<Self>) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        if is_hovered {
            view.marks.hovered_scene = Some(scene);
        } else if view.marks.hovered_scene == Some(scene) {
            view.marks.hovered_scene = None;
        }
        cx.notify();
    }

    /// Works out which marks show in this frame, and asks for the next one
    /// while they grow or shrink.
    pub(super) fn advance_board_marks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let snaps = self.board_options.arrows_snap;
        let read_only = self.is_read_only();
        // With its margin, none when it is hidden.
        let sidebar_width = match self.sidebar_motion.board_free_left() {
            0. => 0.,
            free_left => free_left + theme::PAGE_INSET,
        };
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(saved_board) = self.workspace.whiteboard(view.id) else {
            return;
        };
        let now = Instant::now();
        let pointer = view.pointer.and_then(|pointer| view.canvas_point(pointer));
        let reach = snap_reach(view.camera.zoom);

        // Which arrow end is in the air, and what its other end holds on.
        let (is_aiming, other_end, aimed) = match &view.gesture {
            Some(BoardGesture::Connect(arrow)) => (true, arrow.still_holder(), arrow.aimed_dot()),
            None => (matches!(view.tool, BoardTool::Arrow { .. }), None, None),
            Some(_) => (false, None, None),
        };
        let near = match pointer {
            Some(pointer) if is_aiming => saved_board.anchors_near(pointer, reach, other_end),
            _ => Vec::new(),
        };
        let aimed = match &view.gesture {
            // Before the press, the dot the arrow would start from.
            None if snaps => near.first().copied(),
            _ => aimed,
        };

        let drawn_board = view.preview().unwrap_or(saved_board);
        let mut outlined: Vec<Outlined> = match &view.gesture {
            Some(BoardGesture::Resize { element, .. }) => drawn_board.section_contents(*element),
            // The section being drawn is the last element of the copy.
            Some(BoardGesture::DrawFrame {
                tool: BoardTool::Section,
                ..
            }) => drawn_board
                .elements
                .last()
                .map(|section| drawn_board.section_contents(section.id))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
        .into_iter()
        .map(Outlined::Element)
        .collect();
        outlined.extend(view.marks.hovered_scene.map(Outlined::Scene));

        // The element selected alone shows them already.
        let arrow_source = view.hovered_element.filter(|hovered| {
            !read_only
                && view.gesture.is_none()
                && view.text_editing.is_none()
                && view.tool == BoardTool::Select
                && view.selected != [*hovered]
        });
        let cover = SidebarCover {
            versions: view.drawn_versions(saved_board, self.workspace.revision()),
            seen: view.seen_rect(),
            width: sidebar_width,
        };
        let is_covered = match view.marks.under_sidebar {
            Some((worked_out, is_covered)) if worked_out == cover => is_covered,
            _ => holds_something_under(drawn_board, view, sidebar_width),
        };

        let marks = &mut view.marks;
        marks.under_sidebar = Some((cover, is_covered));
        marks.sidebar_ground.follow(is_covered.then_some(()), now);
        marks.arrow_source.follow(arrow_source, now);
        marks
            .dots
            .follow(near.iter().map(|anchor| (anchor.element, anchor.side)), now);
        marks
            .aimed_dot
            .follow(aimed.map(|anchor| (anchor.element, anchor.side)), now);
        marks.zone.follow((!near.is_empty()).then_some(()), now);
        marks.outlines.follow(outlined, now);
        if cx.reduce_motion() {
            marks.dots.settle();
            marks.aimed_dot.settle();
            marks.zone.settle();
            marks.outlines.settle();
            marks.sidebar_ground.settle();
            marks.arrow_source.settle();
        }
        if marks.dots.is_moving(now)
            || marks.aimed_dot.is_moving(now)
            || marks.zone.is_moving(now)
            || marks.outlines.is_moving(now)
            || marks.sidebar_ground.is_moving(now)
            || marks.arrow_source.is_moving(now)
        {
            window.request_animation_frame();
        }
    }
}

/// Whether something of `board` is in the `width` pixels at the left of the
/// window, or about to be: the ground is there before it arrives. The arrows come last: their path takes longer to work out.
fn holds_something_under(board: &Whiteboard, view: &WhiteboardView, width: f32) -> bool {
    if width <= 0. {
        return false;
    }
    let mut under = view.seen_rect();
    // What is seen starts a little out of the window.
    let right = view.camera.origin.x + (width + theme::SIDEBAR_GROUND_REACH) / view.camera.zoom;
    under.size.width = right - under.origin.x;
    let arrows = || {
        board
            .elements
            .iter()
            .filter(|element| element.connector().is_some())
    };
    board
        .elements
        .iter()
        .filter(|element| element.connector().is_none())
        .any(|element| element.frame.touches(under))
        || view.drawn.borrow().has_strokes_in(under)
        || arrows().any(|arrow| {
            board
                .bounds_of(arrow.id)
                .is_some_and(|bounds| bounds.touches(under))
        })
}

/// What to paint, in pixels from the canvas's corner.
struct PaintedMarks {
    /// The middle of the zone, and how grown it is.
    zone: Option<(Point<Pixels>, f32)>,
    /// The middle of each dot, how grown it is, and how aimed at.
    dots: Vec<(Point<Pixels>, f32, f32)>,
    /// Each outline, and how grown it is.
    outlines: Vec<(Bounds<Pixels>, f32)>,
}

/// The marks over `board`, `None` when there are none.
pub(super) fn render_board_marks(
    board: &Whiteboard,
    view: &WhiteboardView,
    cx: &App,
) -> Option<AnyElement> {
    let now = Instant::now();
    let camera = view.camera;
    let marks = &view.marks;
    let seen = view.seen_rect();
    let dots: Vec<_> = marks
        .dots
        .amounts(now)
        .filter_map(|(key, amount)| {
            let (element, side) = key;
            let place = board.element(element)?.anchor(side);
            let aimed = marks.aimed_dot.amount(key, now);
            Some((camera.to_view(place), amount, aimed))
        })
        .collect();
    let outlines: Vec<_> = marks
        .outlines
        .amounts(now)
        .filter_map(|(outlined, amount)| {
            let frame = match outlined {
                Outlined::Element(element) => board.bounds_of(element)?,
                Outlined::Scene(scene) => board.bounds_of_all(&board.scene(scene)?.elements)?,
            };
            frame
                .grown_by(theme::DOT_PITCH)
                .touches(seen)
                .then(|| (on_view(frame, view), amount))
        })
        .collect();
    let zone = view
        .pointer
        .and_then(|pointer| view.canvas_point(pointer))
        .map(|pointer| (camera.to_view(pointer), marks.zone.amount((), now)))
        .filter(|(_, amount)| *amount > 0.);
    if dots.is_empty() && outlines.is_empty() && zone.is_none() {
        return None;
    }
    let painted = PaintedMarks {
        zone,
        dots,
        outlines,
    };
    let accent = theme::palette(cx).accent;
    let dot_edge = theme::palette(cx).surface;
    Some(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let corner = bounds.origin;
                for (frame, amount) in painted.outlines {
                    // It comes out of the edge of what it goes around.
                    let distance = theme::BOARD_OUTLINE_DISTANCE * amount;
                    let frame = Bounds::new(corner + frame.origin, frame.size).dilate(px(distance));
                    window.paint_quad(
                        fill(frame, accent.opacity(0.06 * amount.min(1.)))
                            .corner_radii(px(theme::BOARD_OUTLINE_RADIUS)),
                    );
                    window.paint_quad(
                        outline(
                            frame,
                            accent.opacity(amount.min(1.)),
                            gpui::BorderStyle::Solid,
                        )
                        .border_widths(px(theme::BOARD_SELECTION_WIDTH))
                        .corner_radii(px(theme::BOARD_OUTLINE_RADIUS)),
                    );
                }
                if let Some((middle, amount)) = painted.zone {
                    let radius = theme::BOARD_SNAP_REACH * amount;
                    let circle = circle(corner + middle, radius);
                    window.paint_quad(fill(circle, accent.opacity(0.07)).corner_radii(px(radius)));
                }
                for (middle, amount, aimed) in painted.dots {
                    let radius = theme::BOARD_SNAP_DOT_RADIUS * amount
                        + theme::BOARD_AIMED_DOT_GROWTH * aimed;
                    let inside = circle(corner + middle, radius);
                    let edge = inside.dilate(px(1.5 * amount));
                    window.paint_quad(fill(edge, dot_edge).corner_radii(edge.size.width / 2.));
                    window.paint_quad(fill(inside, accent).corner_radii(px(radius)));
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element(),
    )
}

/// `frame` of the canvas, in pixels from the view's corner.
fn on_view(frame: CanvasRect, view: &WhiteboardView) -> Bounds<Pixels> {
    let zoom = view.camera.zoom;
    Bounds::new(
        view.camera
            .to_view(CanvasPoint::new(frame.origin.x, frame.origin.y)),
        size(px(frame.size.width * zoom), px(frame.size.height * zoom)),
    )
}

/// The square around a circle.
fn circle(middle: Point<Pixels>, radius: f32) -> Bounds<Pixels> {
    Bounds::new(
        middle - point(px(radius), px(radius)),
        size(px(2. * radius), px(2. * radius)),
    )
}
