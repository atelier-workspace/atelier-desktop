//! Lines drawn by hand on a whiteboard (ADR 0068): the pen, the
//! highlighter and the eraser, with the mouse or the trackpad.
//!
//! - A line is drawn while the button is held. Each point keeps when it was
//!   drawn; a tablet's pen will add its pressure and its tilt (the core
//!   already has their place, see `StrokePoint`).
//! - Turning a line into triangles is the costly part of drawing it. It is
//!   done once per line, in canvas units around its first point
//!   ([`StrokeMesh`]); each frame then only moves and scales them. Moving a
//!   line, changing its colour or its layer keeps its triangles.
//! - What the board draws, in its order, is kept until the board changes
//!   ([`DrawnBoard`]): panning and zooming over thousands of lines sort
//!   nothing.
//! - The eraser takes whole lines, and only lines drawn by hand: what is
//!   under the pointer fades at once, and goes when the button is released,
//!   in one undo step.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use atelier_core::{
    CanvasPoint, CanvasRect, Drawn, ElementId, OptionColor, Stroke, StrokePoint, StrokeTool,
    UNITS_PER_CANVAS_UNIT, Whiteboard,
};
use gpui::{
    AnyElement, App, Bounds, Hsla, Path, PathBuilder, Pixels, Point, Window, canvas, point,
    prelude::*, px,
};

use super::whiteboard_view::Camera;
use crate::theme;

/// The fewest pixels between two points of a line being drawn: closer ones
/// add nothing the eye sees.
const MIN_POINT_DISTANCE: f32 = 0.5;

/// A hand-drawn line as triangles, in canvas units from its first point.
pub(super) struct StrokeMesh {
    triangles: Path<Pixels>,
    /// What the line covers, from its first point too.
    covered: CanvasRect,
    /// What its triangles depend on: the number of points and the width. A
    /// line's points never change, they only move together.
    point_count: usize,
    width: u16,
}

impl StrokeMesh {
    /// Turns `stroke` into triangles: through the middle of each segment,
    /// curving around each point, so a shaky hand still draws a round line.
    /// `None` without a point.
    fn new(stroke: &Stroke) -> Option<Self> {
        let first = stroke.points.first()?.place();
        let from_first = |place: CanvasPoint| point(px(place.x - first.x), px(place.y - first.y));
        let places: Vec<Point<Pixels>> = stroke
            .points
            .iter()
            .map(|point| from_first(point.place()))
            .collect();
        let mut builder = PathBuilder::stroke(px(stroke.canvas_width()));
        builder.move_to(Point::default());
        if places.len() == 1 {
            // A dot: a tiny segment, so it shows.
            builder.line_to(point(px(0.5), px(0.)));
        }
        for pair in places.windows(2) {
            let middle = point((pair[0].x + pair[1].x) / 2., (pair[0].y + pair[1].y) / 2.);
            builder.curve_to(middle, pair[0]);
        }
        if let Some(&last) = places.last() {
            builder.line_to(last);
        }
        let bounds = stroke.bounds();
        Some(Self {
            triangles: builder.build().ok()?,
            covered: CanvasRect::new(
                CanvasPoint::new(bounds.origin.x - first.x, bounds.origin.y - first.y),
                bounds.size,
            ),
            point_count: stroke.points.len(),
            width: stroke.width,
        })
    }

    /// Whether these are still `stroke`'s triangles.
    fn is_of(&self, stroke: &Stroke) -> bool {
        self.point_count == stroke.points.len() && self.width == stroke.width
    }

    /// Draws the line, its first point at `first` on the canvas.
    fn paint(
        &self,
        first: CanvasPoint,
        color: Hsla,
        camera: Camera,
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let corner = bounds.origin + camera.to_view(first);
        let mut on_screen = self.triangles.clone();
        for vertex in &mut on_screen.vertices {
            vertex.xy_position = corner + vertex.xy_position * camera.zoom;
        }
        on_screen.bounds = Bounds::new(
            corner + self.triangles.bounds.origin * camera.zoom,
            self.triangles.bounds.size.map(|side| side * camera.zoom),
        );
        window.paint_path(on_screen, color);
    }
}

/// One hand-drawn line, ready to be drawn.
#[derive(Clone)]
struct DrawnStroke {
    id: ElementId,
    mesh: Rc<StrokeMesh>,
    first: CanvasPoint,
    covered: CanvasRect,
    tool: StrokeTool,
    color: OptionColor,
}

/// One thing the board draws, back to front.
enum DrawnPart {
    /// An element, by its index in the board's.
    Element(usize),
    Stroke(DrawnStroke),
}

/// Some of what the board draws, back to front, to turn into elements.
pub(super) enum BoardPart {
    /// An element, by its index in the board's.
    Element(usize),
    /// Hand-drawn lines with no element between them, drawn together.
    Strokes(StrokeRun),
}

/// Hand-drawn lines that follow each other in the drawing order.
pub(super) struct StrokeRun(Vec<DrawnStroke>);

/// What a board draws, in its order, kept while the board doesn't change.
#[derive(Default)]
pub(super) struct DrawnBoard {
    /// The version of the board it was made from.
    version: Option<(u64, u64)>,
    parts: Vec<DrawnPart>,
    meshes: HashMap<ElementId, Rc<StrokeMesh>>,
}

impl std::fmt::Debug for DrawnBoard {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DrawnBoard")
            .field("version", &self.version)
            .field("parts", &self.parts.len())
            .finish_non_exhaustive()
    }
}

impl DrawnBoard {
    /// Brings it up to date with `board`, whose `version` changes with it.
    pub(super) fn refresh(&mut self, board: &Whiteboard, version: (u64, u64)) {
        if self.version == Some(version) {
            return;
        }
        self.version = Some(version);
        let element_indexes: HashMap<ElementId, usize> = board
            .elements
            .iter()
            .enumerate()
            .map(|(index, element)| (element.id, index))
            .collect();
        let mut kept_meshes = HashMap::with_capacity(self.meshes.len());
        self.parts = board
            .drawing_order()
            .into_iter()
            .filter_map(|drawn| match drawn {
                Drawn::Element(element) => element_indexes
                    .get(&element.id)
                    .copied()
                    .map(DrawnPart::Element),
                Drawn::Stroke(stroke) => {
                    let mesh = self
                        .meshes
                        .remove(&stroke.id)
                        .filter(|mesh| mesh.is_of(stroke))
                        .or_else(|| StrokeMesh::new(stroke).map(Rc::new))?;
                    kept_meshes.insert(stroke.id, mesh.clone());
                    Some(DrawnPart::Stroke(drawn_stroke(stroke, mesh)?))
                }
            })
            .collect();
        self.meshes = kept_meshes;
    }

    /// What `seen` (a part of the canvas) shows, back to front, the lines
    /// that follow each other together. Elements are all given: their size
    /// on screen may go past their frame.
    pub(super) fn parts_in(&self, seen: CanvasRect) -> Vec<BoardPart> {
        let mut parts: Vec<BoardPart> = Vec::new();
        for part in &self.parts {
            match part {
                DrawnPart::Element(index) => parts.push(BoardPart::Element(*index)),
                DrawnPart::Stroke(stroke) if stroke.covered.touches(seen) => {
                    if let Some(BoardPart::Strokes(run)) = parts.last_mut() {
                        run.0.push(stroke.clone());
                    } else {
                        parts.push(BoardPart::Strokes(StrokeRun(vec![stroke.clone()])));
                    }
                }
                DrawnPart::Stroke(_) => {}
            }
        }
        parts
    }
}

/// `stroke` with its triangles, placed.
fn drawn_stroke(stroke: &Arc<Stroke>, mesh: Rc<StrokeMesh>) -> Option<DrawnStroke> {
    let first = stroke.points.first()?.place();
    let covered = CanvasRect::new(
        CanvasPoint::new(
            first.x + mesh.covered.origin.x,
            first.y + mesh.covered.origin.y,
        ),
        mesh.covered.size,
    );
    Some(DrawnStroke {
        id: stroke.id,
        mesh,
        first,
        covered,
        tool: stroke.tool,
        color: stroke.color,
    })
}

/// The colour a line shows.
fn stroke_color(tool: StrokeTool, color: OptionColor, cx: &App) -> Hsla {
    match tool {
        StrokeTool::Pen => theme::palette(cx).board_ink(color),
        StrokeTool::Highlighter => theme::palette(cx).board_highlighter(color),
    }
}

/// Draws a run of lines over the whole board: those `erased` fade.
pub(super) fn render_strokes(run: StrokeRun, camera: Camera, erased: Vec<ElementId>) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            for stroke in &run.0 {
                let color = stroke_color(stroke.tool, stroke.color, cx);
                let color = if erased.contains(&stroke.id) {
                    color.opacity(0.2)
                } else {
                    color
                };
                stroke
                    .mesh
                    .paint(stroke.first, color, camera, bounds, window);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// Draws the line being drawn, before it is on the board.
pub(super) fn render_stroke_in_hand(line: &DrawnLine, camera: Camera) -> AnyElement {
    let stroke = line.stroke.clone();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            if let (Some(mesh), Some(first)) = (StrokeMesh::new(&stroke), stroke.points.first()) {
                let color = stroke_color(stroke.tool, stroke.color, cx);
                mesh.paint(first.place(), color, camera, bounds, window);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// The colours of the pen and of the highlighter, kept for the session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BoardPens {
    pub(super) pen: OptionColor,
    pub(super) highlighter: OptionColor,
}

impl Default for BoardPens {
    fn default() -> Self {
        Self {
            pen: OptionColor::Default,
            highlighter: OptionColor::Yellow,
        }
    }
}

/// A line being drawn, until the button is released.
#[derive(Clone, Debug)]
pub(super) struct DrawnLine {
    stroke: Stroke,
    /// When it was started, to give each point its time.
    started: std::time::Instant,
}

impl DrawnLine {
    /// A line of `tool` starting at `place`.
    pub(super) fn start(tool: StrokeTool, color: OptionColor, place: CanvasPoint) -> Self {
        let width = match tool {
            StrokeTool::Pen => theme::BOARD_PEN_WIDTH,
            StrokeTool::Highlighter => theme::BOARD_HIGHLIGHTER_WIDTH,
        };
        let started_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64);
        Self {
            stroke: Stroke {
                id: ElementId::new(),
                // The board gives it its place in front when it is added.
                layer: 0,
                tool,
                color,
                width: (width * UNITS_PER_CANVAS_UNIT) as u16,
                started_at,
                points: vec![StrokePoint::new(place, 0)],
            },
            started: std::time::Instant::now(),
        }
    }

    /// The line goes on to `place`, seen at `zoom`.
    pub(super) fn go_to(&mut self, place: CanvasPoint, zoom: f32) {
        let is_far_enough = self
            .stroke
            .points
            .last()
            .is_none_or(|last| last.place().distance_to(place) * zoom > MIN_POINT_DISTANCE);
        if is_far_enough {
            let time = self.started.elapsed().as_millis() as u32;
            self.stroke.points.push(StrokePoint::new(place, time));
        }
    }

    /// The finished line.
    pub(super) fn into_stroke(self) -> Stroke {
        self.stroke
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{CanvasOffset, CanvasSize};

    use super::*;

    fn line(places: &[(f32, f32)]) -> Stroke {
        let mut drawn = DrawnLine::start(
            StrokeTool::Pen,
            OptionColor::Default,
            CanvasPoint::new(places[0].0, places[0].1),
        );
        for (x, y) in &places[1..] {
            drawn.go_to(CanvasPoint::new(*x, *y), 1.);
        }
        drawn.into_stroke()
    }

    #[test]
    fn points_too_close_to_be_seen_are_left_out() {
        let stroke = line(&[(0., 0.), (0.1, 0.), (0.2, 0.1), (10., 0.)]);
        assert_eq!(stroke.points.len(), 2);
    }

    #[test]
    fn a_moved_line_keeps_its_triangles() {
        let mut board = Whiteboard::new("Sketch");
        let id = board.add_stroke(line(&[(0., 0.), (50., 20.), (90., 0.)]));
        let mut drawn = DrawnBoard::default();
        drawn.refresh(&board, (1, 0));
        let before = drawn.meshes[&id].clone();
        board.move_by(&[id], CanvasOffset::new(500., 0.));
        drawn.refresh(&board, (2, 0));
        assert!(Rc::ptr_eq(&before, &drawn.meshes[&id]));
        let seen = CanvasRect::new(CanvasPoint::new(490., -10.), CanvasSize::new(30., 30.));
        assert_eq!(drawn.parts_in(seen).len(), 1, "drawn at its new place");
        let left_behind = CanvasRect::new(CanvasPoint::new(0., 0.), CanvasSize::new(30., 30.));
        assert!(drawn.parts_in(left_behind).is_empty());
    }

    #[test]
    fn lines_that_follow_each_other_are_drawn_together() {
        let mut board = Whiteboard::new("Sketch");
        board.add_stroke(line(&[(0., 0.), (50., 20.)]));
        board.add_stroke(line(&[(0., 30.), (50., 50.)]));
        board.place_document_card(atelier_core::DocumentId::new(), CanvasPoint::default());
        board.add_stroke(line(&[(0., 60.), (50., 80.)]));
        let mut drawn = DrawnBoard::default();
        drawn.refresh(&board, (1, 0));
        let everything = CanvasRect::new(CanvasPoint::new(-99., -99.), CanvasSize::new(999., 999.));
        let parts = drawn.parts_in(everything);
        assert_eq!(parts.len(), 3, "two lines, the card, one line");
        assert!(matches!(&parts[0], BoardPart::Strokes(run) if run.0.len() == 2));
        assert!(matches!(parts[1], BoardPart::Element(0)));
    }
}
