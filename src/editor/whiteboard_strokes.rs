//! Lines drawn by hand on a whiteboard (ADR 0068): the pen, the
//! highlighter and the eraser, with the mouse or the trackpad.
//!
//! - A line is drawn while the button is held. Each point keeps when it was
//!   drawn.
//! - Lines drawn with a tablet's pen, received from another device, are
//!   drawn too, with the widths it gave them (see `whiteboard_ink`).
//! - Turning a line into triangles is the costly part of drawing it. It is
//!   done when the line is first seen, in canvas units around its first
//!   point ([`StrokeMesh`]); each frame then only moves and scales them.
//!   Moving a line, changing its colour or its layer keeps its triangles.
//! - Seen from afar, lines are drawn with fewer points
//!   ([`DETAIL_LEVELS`]): a whole board on screen stays light.
//! - The grain of the pencils is many small triangles: it is drawn from near,
//!   while there is not too much of it in sight ([`MOST_SPECKS`]).
//! - What the board draws, in its order, is kept until the board changes
//!   ([`DrawnBoard`]): panning and zooming over thousands of lines sort
//!   nothing.
//! - In the tablet mode, a line follows the hand (see `whiteboard_pens`),
//!   and holding the pen still at its end cleans it up.
//! - The eraser takes whole lines, and only lines drawn by hand: what is
//!   under the pointer fades at once, and goes when the button is released,
//!   in one undo step.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use atelier_core::{
    BrushPoint, CanvasPoint, CanvasRect, Drawn, ElementId, ElementKind, FULL_PRESSURE_FORCE,
    INKING_ENGINE_EDGE, OptionColor, Shape, Stroke, StrokeColor, StrokePoint, StrokeTool,
    UNITS_PER_CANVAS_UNIT, Whiteboard, WhiteboardElement, recognise_shape, refine_stroke,
};
use gpui::{
    AnyElement, App, Bounds, Hsla, Path, PathVertex, Pixels, Point, Rgba, canvas, prelude::*,
};

use super::whiteboard_ink::{first_place, is_grainy, is_see_through, line_triangles, samples_of};
use super::whiteboard_pens::{HandTool, HandWidth};
use super::whiteboard_textures::{MOST_SPECKS, speck_count};
use super::whiteboard_view::Camera;
use crate::tablet_input::PenTip;
use crate::theme;

/// The fewest pixels between two points of a line being drawn: closer ones
/// add nothing the eye sees.
const MIN_POINT_DISTANCE: f32 = 0.5;

/// How finely lines are drawn, from the closest view to the farthest: up to
/// which zoom, and how far from the real line the drawn one may pass, in
/// canvas units. On screen, that is never more than half a pixel.
///
/// Seen from afar, a board shows thousands of lines a few pixels wide: with
/// all their points, they need more memory than the screen's renderer
/// takes, and the frame isn't drawn at all.
const DETAIL_LEVELS: [(f32, f32); 5] = [
    (0.125, 4.),
    (0.25, 2.),
    (0.5, 1.),
    (1., 0.25),
    (f32::INFINITY, 0.),
];

/// How far from the real line a preview's lines may pass when the whole
/// board is seen in a small frame, in canvas units: about a pixel on screen
/// at the zooms it applies to. Handwriting then shows as short strokes, which
/// is all a miniature shows of it.
const PREVIEW_TOLERANCE: f32 = 10.;

/// The farthest zoom the preview's coarse level applies up to (the same as
/// the first of [`DETAIL_LEVELS`]); closer than that, previews use the
/// ordinary levels.
const PREVIEW_COARSE_UP_TO: f32 = DETAIL_LEVELS[0].0;

/// The index of the preview's coarse level in a line's levels: after those
/// of [`DETAIL_LEVELS`].
const PREVIEW_LEVEL: usize = DETAIL_LEVELS.len();

/// The first of [`DETAIL_LEVELS`] near enough for the grain to show.
const NEAR_LEVEL: usize = 3;

/// The index of the level of a pencil seen from near without its grain.
const BARE_LEVEL: usize = PREVIEW_LEVEL + 1;

/// The level of [`DETAIL_LEVELS`] lines are drawn with at `zoom`.
fn detail_level(zoom: f32) -> usize {
    DETAIL_LEVELS
        .iter()
        .position(|(furthest_zoom, _)| zoom <= *furthest_zoom)
        .unwrap_or(DETAIL_LEVELS.len() - 1)
}

/// A hand-drawn line as triangles, in canvas units from its first point.
/// They are made the first time the line is seen, at each level of detail.
pub(super) struct StrokeMesh {
    /// The triangles of each of the [`DETAIL_LEVELS`]; empty for a line that
    /// can't be drawn.
    levels: [OnceCell<Vec<PathVertex<Pixels>>>; BARE_LEVEL + 1],
    /// What the line covers, from its first point too.
    covered: CanvasRect,
    /// About how many specks its grain has; none for the other inks.
    speck_count: usize,
}

impl StrokeMesh {
    /// The place of `stroke`'s triangles, made later. `None` without a point.
    fn new(stroke: &Stroke) -> Option<Self> {
        let first = first_place(stroke)?;
        let bounds = stroke.bounds();
        Some(Self {
            levels: Default::default(),
            covered: CanvasRect::new(
                CanvasPoint::new(bounds.origin.x - first.x, bounds.origin.y - first.y),
                bounds.size,
            ),
            speck_count: if is_grainy(&stroke.tool) {
                speck_count(&samples_of(stroke))
            } else {
                0
            },
        })
    }

    /// The triangles of `stroke`, the line this was made for, as seen at
    /// `zoom`.
    fn triangles(
        &self,
        stroke: &Stroke,
        zoom: f32,
        is_preview: bool,
        has_grain: bool,
    ) -> &[PathVertex<Pixels>] {
        if is_preview && zoom <= PREVIEW_COARSE_UP_TO {
            return self.levels[PREVIEW_LEVEL]
                .get_or_init(|| line_triangles(stroke, PREVIEW_TOLERANCE, false));
        }
        let level = detail_level(zoom);
        if !has_grain && self.speck_count > 0 && level >= NEAR_LEVEL {
            return self.levels[BARE_LEVEL].get_or_init(|| line_triangles(stroke, 0., false));
        }
        self.levels[level].get_or_init(|| line_triangles(stroke, DETAIL_LEVELS[level].1, true))
    }
}

/// One hand-drawn line, ready to be drawn.
#[derive(Clone)]
struct DrawnStroke {
    stroke: Arc<Stroke>,
    mesh: Rc<StrokeMesh>,
    first: CanvasPoint,
    covered: CanvasRect,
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
pub(super) struct StrokeRun {
    strokes: Vec<DrawnStroke>,
    /// Whether they are drawn for a preview's small frame.
    is_preview: bool,
    /// Whether the pencils have their grain: not when too many are in sight.
    has_grain: bool,
}

impl StrokeRun {
    /// What to draw on screen, back to front, the canvas's corner at
    /// `origin`. Opaque lines of one colour that follow each other are one
    /// path: drawing thousands of paths costs much more than one of the same
    /// triangles. See-through lines stay apart: where they cross, each adds
    /// its ink. Those of the pencils do so within one path too, being made of
    /// triangles that overlap.
    fn paths(
        &self,
        camera: Camera,
        origin: Point<Pixels>,
        color_of: impl Fn(&Stroke) -> Hsla,
    ) -> Vec<(Path<Pixels>, Hsla)> {
        let mut paths: Vec<(Path<Pixels>, Hsla)> = Vec::new();
        for drawn in &self.strokes {
            let triangles =
                drawn
                    .mesh
                    .triangles(&drawn.stroke, camera.zoom, self.is_preview, self.has_grain);
            if triangles.is_empty() {
                continue;
            }
            let color = color_of(&drawn.stroke);
            match paths.last_mut() {
                Some((path, path_color))
                    if *path_color == color
                        && (color.is_opaque() || is_grainy(&drawn.stroke.tool)) =>
                {
                    add_triangles(path, triangles, drawn.first, camera, origin);
                }
                _ => {
                    let mut path = Path::new(origin + camera.to_view(drawn.first));
                    add_triangles(&mut path, triangles, drawn.first, camera, origin);
                    paths.push((path, color));
                }
            }
        }
        paths
    }
}

/// Adds `triangles`, in canvas units from `first`, to `path`, on screen.
fn add_triangles(
    path: &mut Path<Pixels>,
    triangles: &[PathVertex<Pixels>],
    first: CanvasPoint,
    camera: Camera,
    origin: Point<Pixels>,
) {
    let corner = origin + camera.to_view(first);
    let mut top_left = path.bounds.origin;
    let mut bottom_right = path.bounds.bottom_right();
    path.vertices.extend(triangles.iter().map(|vertex| {
        let place = corner + vertex.xy_position * camera.zoom;
        top_left = top_left.min(&place);
        bottom_right = bottom_right.max(&place);
        PathVertex {
            xy_position: place,
            ..vertex.clone()
        }
    }));
    path.bounds = Bounds::from_corners(top_left, bottom_right);
}

/// A line's triangles, and the line they were made from.
struct KeptMesh {
    stroke: Arc<Stroke>,
    mesh: Rc<StrokeMesh>,
}

impl KeptMesh {
    /// Whether these are still `stroke`'s triangles. Moving a line keeps
    /// them. A line put again (refined, drawn again on another device) has
    /// the same id and may have as many points, elsewhere.
    fn is_of(&self, stroke: &Arc<Stroke>) -> bool {
        Arc::ptr_eq(&self.stroke, stroke) || has_same_shape(&self.stroke, stroke)
    }
}

/// How far two places may be to be the same one, in canvas units: moving a
/// line rounds its coordinates.
const SAME_PLACE: f32 = 0.01;

/// Whether two lines have the same triangles, from their first points.
fn has_same_shape(first: &Stroke, second: &Stroke) -> bool {
    if first.points.len() != second.points.len() || first.tool != second.tool {
        return false;
    }
    samples_of(first)
        .into_iter()
        .zip(samples_of(second))
        .all(|(before, after)| {
            (before.width - after.width).abs() < SAME_PLACE
                && (before.darkness - after.darkness).abs() < SAME_PLACE
                && (before.place - after.place).magnitude() < f64::from(SAME_PLACE)
        })
}

/// What a board draws, in its order, kept while the board doesn't change.
#[derive(Default)]
pub(super) struct DrawnBoard {
    /// The version of the board it was made from.
    version: Option<(u64, u64)>,
    parts: Vec<DrawnPart>,
    meshes: HashMap<ElementId, KeptMesh>,
    /// Whether it is drawn for previews, which show a whole board in a small
    /// frame and use a coarser level of detail.
    is_for_previews: bool,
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
    /// A drawing for the previews of a board in a page.
    pub(super) fn for_previews() -> Self {
        Self {
            is_for_previews: true,
            ..Self::default()
        }
    }

    /// How many parts it draws (to test what is shared).
    #[cfg(test)]
    pub(super) fn part_count(&self) -> usize {
        self.parts.len()
    }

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
                        .filter(|kept| kept.is_of(stroke))
                        .map(|kept| kept.mesh)
                        .or_else(|| StrokeMesh::new(stroke).map(Rc::new))?;
                    kept_meshes.insert(
                        stroke.id,
                        KeptMesh {
                            stroke: stroke.clone(),
                            mesh: mesh.clone(),
                        },
                    );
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
        let specks_in_sight: usize = self
            .parts
            .iter()
            .map(|part| match part {
                DrawnPart::Stroke(stroke) if stroke.covered.touches(seen) => {
                    stroke.mesh.speck_count
                }
                _ => 0,
            })
            .sum();
        let mut parts: Vec<BoardPart> = Vec::new();
        for part in &self.parts {
            match part {
                DrawnPart::Element(index) => parts.push(BoardPart::Element(*index)),
                DrawnPart::Stroke(stroke) if stroke.covered.touches(seen) => {
                    if let Some(BoardPart::Strokes(run)) = parts.last_mut() {
                        run.strokes.push(stroke.clone());
                    } else {
                        parts.push(BoardPart::Strokes(StrokeRun {
                            strokes: vec![stroke.clone()],
                            is_preview: self.is_for_previews,
                            has_grain: specks_in_sight <= MOST_SPECKS,
                        }));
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
    let first = first_place(stroke)?;
    let covered = CanvasRect::new(
        CanvasPoint::new(
            first.x + mesh.covered.origin.x,
            first.y + mesh.covered.origin.y,
        ),
        mesh.covered.size,
    );
    Some(DrawnStroke {
        stroke: stroke.clone(),
        mesh,
        first,
        covered,
    })
}

/// The colour a line shows. A free colour is the same in the light and in
/// the dark mode.
fn stroke_color(stroke: &Stroke, cx: &App) -> Hsla {
    let is_see_through = is_see_through(&stroke.tool);
    match stroke.color {
        StrokeColor::Named(color) if is_see_through => theme::palette(cx).board_highlighter(color),
        StrokeColor::Named(color) if is_grainy(&stroke.tool) => {
            theme::palette(cx).board_pencil(color)
        }
        StrokeColor::Named(color) => theme::palette(cx).board_ink(color),
        StrokeColor::Rgba {
            red,
            green,
            blue,
            alpha,
        } => {
            let part = |value: f64| value.clamp(0., 1.) as f32;
            let color = Hsla::from(Rgba {
                r: part(red),
                g: part(green),
                b: part(blue),
                a: part(alpha),
            });
            if is_see_through {
                color.opacity(theme::BOARD_SEE_THROUGH_INK)
            } else if is_grainy(&stroke.tool) {
                color.opacity(theme::BOARD_PENCIL_INK)
            } else {
                color
            }
        }
    }
}

/// Draws a run of lines over the whole board: those `erased` fade.
pub(super) fn render_strokes(run: StrokeRun, camera: Camera, erased: Vec<ElementId>) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let paths = run.paths(camera, bounds.origin, |stroke| {
                let color = stroke_color(stroke, cx);
                if erased.contains(&stroke.id) {
                    color.opacity(0.2)
                } else {
                    color
                }
            });
            for (path, color) in paths {
                window.paint_path(path, color);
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
/// Nothing once it became a shape: the board's preview shows it.
pub(super) fn render_stroke_in_hand(line: &DrawnLine, camera: Camera) -> Option<AnyElement> {
    if line.shape.is_some() {
        return None;
    }
    let stroke = line.stroke.clone();
    let drawing = canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let triangles = line_triangles(&stroke, 0., true);
            if let Some(first) = first_place(&stroke)
                && !triangles.is_empty()
            {
                let mut path = Path::new(bounds.origin + camera.to_view(first));
                add_triangles(&mut path, &triangles, first, camera, bounds.origin);
                window.paint_path(path, stroke_color(&stroke, cx));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    Some(drawing.into_any_element())
}

/// When the core counts the start of a line from (2001-01-01 00:00 UTC), in
/// seconds since 1970.
const STROKE_TIMES_START: f64 = 978_307_200.;

/// A pen ready to write: its tool, its colour, the width of its lines, and
/// whether they follow the hand (in the tablet mode).
#[derive(Clone, Copy, Debug)]
pub(super) struct ReadyPen {
    pub(super) tool: HandTool,
    pub(super) color: OptionColor,
    /// In canvas units.
    pub(super) width: f32,
    pub(super) follows_the_hand: bool,
}

/// A line being drawn, until the button is released.
#[derive(Clone, Debug)]
pub(super) struct DrawnLine {
    stroke: Stroke,
    /// When it was started, to give each point its time.
    started: std::time::Instant,
    /// Its width from point to point; `None` when it has only one.
    hand_width: Option<HandWidth>,
    /// The real shape it became, the pen held still (see
    /// [`clean_up`](Self::clean_up)).
    shape: Option<WhiteboardElement>,
    /// Whether it was cleaned up: it no longer follows the pen.
    is_clean: bool,
}

/// What a finished line puts on the board.
#[derive(Debug)]
pub(super) enum FinishedLine {
    Stroke(Stroke),
    Shape(WhiteboardElement),
}

impl DrawnLine {
    /// A line of `pen` starting at `place`, held as `tip`.
    pub(super) fn start(pen: ReadyPen, place: CanvasPoint, tip: PenTip) -> Self {
        let since_1970 = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(STROKE_TIMES_START, |since| since.as_secs_f64());
        let mut line = Self {
            stroke: Stroke {
                id: ElementId::new(),
                // The board gives it its place in front when it is added.
                layer: 0,
                tool: pen.tool.into(),
                color: StrokeColor::Named(pen.color),
                width: (pen.width * UNITS_PER_CANVAS_UNIT) as u16,
                started_at: since_1970 - STROKE_TIMES_START,
                points: Vec::new(),
                transform: None,
                mask: None,
                random_seed: 0,
                engine: None,
            },
            started: std::time::Instant::now(),
            hand_width: pen
                .follows_the_hand
                .then(|| HandWidth::new(pen.tool, pen.width))
                .flatten(),
            shape: None,
            is_clean: false,
        };
        line.add_point(place, tip, 0, 0.);
        line
    }

    /// The line goes on to `place`, seen at `zoom`.
    pub(super) fn go_to(&mut self, place: CanvasPoint, zoom: f32, tip: PenTip) {
        let time = self.started.elapsed().as_millis() as u32;
        self.go_to_at(place, zoom, tip, time);
    }

    /// The same, `time` milliseconds after its start.
    fn go_to_at(&mut self, place: CanvasPoint, zoom: f32, tip: PenTip, time: u32) {
        let Some(last) = self.stroke.points.last() else {
            return;
        };
        let distance = last.place().distance_to(place) * zoom;
        if self.is_clean || distance <= MIN_POINT_DISTANCE {
            return;
        }
        let elapsed = (time as f32 - last.time * 1000.).max(1.);
        self.add_point(place, tip, time, distance / elapsed);
    }

    /// Adds a point, reached at `speed` pixels per millisecond.
    fn add_point(&mut self, place: CanvasPoint, tip: PenTip, time: u32, speed: f32) {
        let brush = self
            .hand_width
            .as_mut()
            .map(|hand_width| brush_of(hand_width.next(tip, speed)));
        self.stroke.points.push(StrokePoint {
            force: tip
                .pressure
                .map(|pressure| (pressure.clamp(0., 1.) * FULL_PRESSURE_FORCE as f32) as u32),
            tilt: tip.tilt,
            brush,
            ..StrokePoint::new(place, time)
        });
    }

    /// The pen was held still at the end of the line: a drawn shape becomes
    /// a real one, a line, a wave or an arrow a clean one, as wide all along
    /// as it was on average. Returns whether something was recognised; the
    /// line then stays as it is until the pen is lifted.
    pub(super) fn clean_up(&mut self) -> bool {
        if self.is_clean {
            return false;
        }
        let places: Vec<CanvasPoint> = self
            .stroke
            .points
            .iter()
            .map(|point| point.place())
            .collect();
        let is_highlighter = self.stroke.tool == StrokeTool::Highlighter;
        // A highlighter marks what is under it: it draws no shape.
        if !is_highlighter && let Some((form, frame)) = recognise_shape(&places) {
            let color = match self.stroke.color {
                StrokeColor::Named(color) => color,
                StrokeColor::Rgba { .. } => OptionColor::Default,
            };
            let shape = Shape {
                color,
                filled: false,
                ..Shape::new(form)
            };
            self.shape = Some(WhiteboardElement::new(ElementKind::Shape(shape), frame));
            self.is_clean = true;
            return true;
        }
        let Some(refined) = refine_stroke(&places) else {
            return false;
        };
        let widths: Vec<f32> = self
            .stroke
            .points
            .iter()
            .filter_map(|point| Some(point.brush?.drawn_width()))
            .collect();
        let brush = (!widths.is_empty())
            .then(|| brush_of(widths.iter().sum::<f32>() / widths.len() as f32));
        let duration = self
            .stroke
            .points
            .last()
            .map_or(0., |last| last.time * 1000.);
        let last_index = refined.path.len().saturating_sub(1).max(1) as f32;
        self.stroke.points = refined
            .path
            .into_iter()
            .enumerate()
            .map(|(index, place)| StrokePoint {
                brush,
                ..StrokePoint::new(place, (duration * index as f32 / last_index) as u32)
            })
            .collect();
        self.is_clean = true;
        true
    }

    /// The shape it became, to draw instead of the line.
    pub(super) fn shape(&self) -> Option<&WhiteboardElement> {
        self.shape.as_ref()
    }

    /// What it puts on the board.
    pub(super) fn finish(self) -> FinishedLine {
        match self.shape {
            Some(shape) => FinishedLine::Shape(shape),
            None => FinishedLine::Stroke(self.stroke),
        }
    }
}

/// The tip that draws a line `width` wide, round and opaque, for the core
/// and the other devices.
fn brush_of(width: f32) -> BrushPoint {
    BrushPoint {
        width: width + INKING_ENGINE_EDGE,
        aspect: 1000,
        opacity: 32_767,
        secondary_scale: 1.,
        threshold: 0,
        lateral_jitter: 0,
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{CanvasOffset, CanvasSize, ShapeForm, StrokeTransform};
    use gpui::px;

    use super::super::whiteboard_ink::{distance_to_piece, simplified, smoothed};

    use super::*;

    const MOUSE_PEN: ReadyPen = ReadyPen {
        tool: HandTool::Pen,
        color: OptionColor::Default,
        width: theme::BOARD_PEN_WIDTH,
        follows_the_hand: false,
    };

    /// A line of `pen` through `places`, a point every 10 ms.
    fn drawn_through(pen: ReadyPen, places: &[(f32, f32)], tip: PenTip) -> DrawnLine {
        let at = |place: (f32, f32)| CanvasPoint::new(place.0, place.1);
        let mut drawn = DrawnLine::start(pen, at(places[0]), tip);
        for (index, place) in places.iter().enumerate().skip(1) {
            drawn.go_to_at(at(*place), 1., tip, index as u32 * 10);
        }
        drawn
    }

    fn line(places: &[(f32, f32)]) -> Stroke {
        match drawn_through(MOUSE_PEN, places, PenTip::default()).finish() {
            FinishedLine::Stroke(stroke) => stroke,
            FinishedLine::Shape(shape) => panic!("a line, not {shape:?}"),
        }
    }

    /// A shaky square drawn by hand, closed.
    fn drawn_square() -> Vec<(f32, f32)> {
        let corners = [(0., 0.), (200., 0.), (200., 200.), (0., 200.), (0., 0.)];
        corners
            .windows(2)
            .flat_map(|side| {
                (0..20).map(move |step| {
                    let share = step as f32 / 20.;
                    (
                        side[0].0 + (side[1].0 - side[0].0) * share,
                        side[0].1 + (side[1].1 - side[0].1) * share,
                    )
                })
            })
            .collect()
    }

    #[test]
    fn a_mouse_line_keeps_one_width_and_no_pressure() {
        let stroke = line(&[(0., 0.), (50., 20.), (90., 0.)]);
        assert!(
            stroke
                .points
                .iter()
                .all(|point| point.brush.is_none() && point.force.is_none())
        );
    }

    #[test]
    fn a_tablet_line_keeps_the_pressure_and_the_width_of_each_point() {
        let pen = ReadyPen {
            follows_the_hand: true,
            width: 4.,
            ..MOUSE_PEN
        };
        let tip = PenTip {
            pressure: Some(1.),
            tilt: None,
        };
        let drawn = drawn_through(pen, &[(0., 0.), (50., 20.), (90., 0.)], tip);
        let FinishedLine::Stroke(stroke) = drawn.finish() else {
            panic!("a line");
        };
        for point in &stroke.points {
            assert_eq!(point.force, Some(FULL_PRESSURE_FORCE));
            assert!(point.brush.expect("a width").drawn_width() > 4.);
        }
    }

    #[test]
    fn a_square_held_still_becomes_a_real_one_in_the_pens_colour() {
        let pen = ReadyPen {
            color: OptionColor::Red,
            ..MOUSE_PEN
        };
        let mut drawn = drawn_through(pen, &drawn_square(), PenTip::default());
        assert!(drawn.clean_up());
        // The pen no longer draws until it is lifted.
        drawn.go_to_at(CanvasPoint::new(400., 400.), 1., PenTip::default(), 2_000);
        let FinishedLine::Shape(element) = drawn.finish() else {
            panic!("a shape");
        };
        assert!(element.frame.size.width < 210.);
        assert!(matches!(
            element.kind,
            ElementKind::Shape(Shape {
                form: ShapeForm::Rectangle,
                color: OptionColor::Red,
                filled: false,
                ..
            })
        ));
    }

    #[test]
    fn a_shaky_line_held_still_becomes_straight() {
        let shaky: Vec<(f32, f32)> = (0..40)
            .map(|step| (step as f32 * 8., (step % 2) as f32 * 2.))
            .collect();
        let mut drawn = drawn_through(MOUSE_PEN, &shaky, PenTip::default());
        assert!(drawn.clean_up());
        let FinishedLine::Stroke(stroke) = drawn.finish() else {
            panic!("a line");
        };
        let highest = stroke.points.iter().map(|point| point.y).fold(0., f32::max);
        let lowest = stroke
            .points
            .iter()
            .map(|point| point.y)
            .fold(f32::INFINITY, f32::min);
        assert!(highest - lowest < 2.1, "{lowest} to {highest}");
        assert!(
            stroke
                .points
                .windows(2)
                .all(|pair| pair[0].time <= pair[1].time)
        );
    }

    #[test]
    fn a_highlighter_never_becomes_a_shape_and_a_word_stays_as_written() {
        let marker = ReadyPen {
            tool: HandTool::Highlighter,
            ..MOUSE_PEN
        };
        let mut drawn = drawn_through(marker, &drawn_square(), PenTip::default());
        drawn.clean_up();
        assert!(matches!(drawn.finish(), FinishedLine::Stroke(_)));

        let scribble: Vec<(f32, f32)> = (0..60)
            .map(|step| {
                let turn = step as f32 / 4.;
                (turn * 3. + (turn * 2.).sin() * 24., (turn * 2.).cos() * 20.)
            })
            .collect();
        let mut drawn = drawn_through(MOUSE_PEN, &scribble, PenTip::default());
        assert!(!drawn.clean_up());
    }

    #[test]
    fn points_too_close_to_be_seen_are_left_out() {
        let stroke = line(&[(0., 0.), (0.1, 0.), (0.2, 0.1), (10., 0.)]);
        assert_eq!(stroke.points.len(), 2);
    }

    /// A line of waves, as handwriting is: many points a few units apart.
    fn handwriting() -> Stroke {
        let places: Vec<(f32, f32)> = (0..24)
            .map(|step| (step as f32 * 1.5, (step as f32 * 0.4).sin() * 5.))
            .collect();
        line(&places)
    }

    #[test]
    fn a_preview_far_away_draws_a_line_with_fewer_triangles() {
        let stroke = handwriting();
        let mesh = StrokeMesh::new(&stroke).unwrap();
        let ordinary = mesh.triangles(&stroke, 0.1, false, true).len();
        let coarse = mesh.triangles(&stroke, 0.1, true, true).len();
        assert!(coarse > 0);
        assert!(coarse < ordinary, "{coarse} against {ordinary}");
    }

    #[test]
    fn a_preview_close_enough_uses_the_ordinary_levels() {
        let stroke = handwriting();
        let mesh = StrokeMesh::new(&stroke).unwrap();
        for zoom in [0.2, 0.5, 1.5] {
            let ordinary = mesh.triangles(&stroke, zoom, false, true).as_ptr();
            let in_preview = mesh.triangles(&stroke, zoom, true, true).as_ptr();
            assert_eq!(ordinary, in_preview, "at zoom {zoom}");
        }
    }

    #[test]
    fn only_the_drawing_of_previews_makes_runs_for_previews() {
        let mut board = Whiteboard::new("Sketch");
        board.add_stroke(handwriting());
        let everywhere = CanvasRect::new(
            CanvasPoint::new(-1e4, -1e4),
            atelier_core::CanvasSize::new(2e4, 2e4),
        );
        let is_for_preview = |mut drawing: DrawnBoard| {
            drawing.refresh(&board, (1, 0));
            match drawing.parts_in(everywhere).first() {
                Some(BoardPart::Strokes(run)) => run.is_preview,
                _ => panic!("no run of lines"),
            }
        };
        assert!(is_for_preview(DrawnBoard::for_previews()));
        assert!(!is_for_preview(DrawnBoard::default()));
    }

    #[test]
    fn a_moved_line_keeps_its_triangles() {
        let mut board = Whiteboard::new("Sketch");
        let id = board.add_stroke(line(&[(0., 0.), (50., 20.), (90., 0.)]));
        let mut drawn = DrawnBoard::default();
        drawn.refresh(&board, (1, 0));
        let before = drawn.meshes[&id].mesh.clone();
        board.move_by(&[id], CanvasOffset::new(500., 0.));
        drawn.refresh(&board, (2, 0));
        assert!(Rc::ptr_eq(&before, &drawn.meshes[&id].mesh));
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
        assert!(matches!(&parts[0], BoardPart::Strokes(run) if run.strokes.len() == 2));
        assert!(matches!(parts[1], BoardPart::Element(0)));
    }

    /// A wave the size of a handwritten word, at `left`.
    fn wave(left: f32) -> Stroke {
        let places: Vec<(f32, f32)> = (0..48)
            .map(|step| {
                let along = step as f32;
                (left + along, (along / 3.).sin() * 8.)
            })
            .collect();
        line(&places)
    }

    fn run_of(strokes: Vec<Stroke>) -> StrokeRun {
        StrokeRun {
            strokes: strokes
                .into_iter()
                .map(|stroke| {
                    let mesh = Rc::new(StrokeMesh::new(&stroke).unwrap());
                    drawn_stroke(&Arc::new(stroke), mesh).unwrap()
                })
                .collect(),
            is_preview: false,
            has_grain: true,
        }
    }

    fn at_zoom(zoom: f32) -> Camera {
        Camera {
            zoom,
            ..Camera::default()
        }
    }

    #[test]
    fn a_whole_board_seen_from_afar_fits_in_the_renderer() {
        // What the renderer keeps for each vertex, and the most it takes for
        // a frame.
        const BYTES_PER_VERTEX: usize = 112;
        const RENDERER_LIMIT: usize = 256 * 1024 * 1024;
        let run = run_of(vec![wave(0.)]);
        let vertices: usize = run
            .paths(at_zoom(0.1), Point::default(), |_| gpui::black())
            .iter()
            .map(|(path, _)| path.vertices.len())
            .sum();
        assert!(vertices > 0, "still drawn");
        let whole_board = 20_000 * vertices * BYTES_PER_VERTEX;
        assert!(
            whole_board < RENDERER_LIMIT / 2,
            "{vertices} vertices for each line"
        );
    }

    #[test]
    fn a_line_seen_from_afar_stays_within_half_a_pixel() {
        let round_line = smoothed(&samples_of(&wave(0.)));
        for (furthest_zoom, tolerance) in &DETAIL_LEVELS[..4] {
            assert!(tolerance * furthest_zoom <= 0.5);
            let kept = simplified(&round_line, *tolerance);
            assert!(kept.len() < round_line.len());
            for sample in &round_line {
                let distance = kept
                    .windows(2)
                    .map(|pair| distance_to_piece(*sample, pair[0], pair[1]))
                    .fold(f32::INFINITY, f32::min);
                assert!(distance <= *tolerance + 1e-3, "{distance} > {tolerance}");
            }
        }
    }

    #[test]
    fn a_dot_shows_at_every_zoom() {
        let dot = run_of(vec![line(&[(5., 5.)])]);
        let tiny_loop = run_of(vec![line(&[(0., 0.), (1., 0.), (1., 1.), (0., 0.1)])]);
        for zoom in [0.1, 0.2, 0.4, 0.9, 3.] {
            for run in [&dot, &tiny_loop] {
                let paths = run.paths(at_zoom(zoom), Point::default(), |_| gpui::black());
                let size = paths[0].0.bounds.size;
                assert!(size.width > px(0.) && size.height > px(0.), "at {zoom}");
            }
        }
    }

    #[test]
    fn opaque_lines_of_one_colour_are_one_path_and_see_through_ones_stay_apart() {
        let run = run_of(vec![wave(0.), wave(100.), wave(200.)]);
        let camera = at_zoom(1.);
        let opaque = run.paths(camera, Point::default(), |_| gpui::black());
        assert_eq!(opaque.len(), 1);
        assert!(opaque[0].0.bounds.right() > px(240.), "it covers them all");
        let see_through = run.paths(camera, Point::default(), |_| gpui::black().opacity(0.3));
        assert_eq!(see_through.len(), 3);
    }

    /// A line as a tablet's pen draws it: `tip_widths` wide at each of its
    /// points, 10 units apart from `(left, 0)`.
    fn pen_line(left: f32, tip_widths: &[f32]) -> Stroke {
        let mut stroke = line(&[(0., 0.)]);
        stroke.points = tip_widths
            .iter()
            .enumerate()
            .map(|(step, &width)| StrokePoint {
                brush: Some(BrushPoint {
                    width,
                    aspect: 1000,
                    opacity: 32_767,
                    secondary_scale: 1.,
                    threshold: 0,
                    lateral_jitter: 0,
                }),
                ..StrokePoint::new(CanvasPoint::new(left + step as f32 * 10., 0.), step as u32)
            })
            .collect();
        stroke.width = 16 * 12;
        stroke
    }

    /// How high the drawing of `stroke` is between `from` and `to` across,
    /// from its first point.
    fn height_between(stroke: &Stroke, from: f32, to: f32) -> f32 {
        let heights: Vec<f32> = line_triangles(stroke, 0., true)
            .iter()
            .filter(|vertex| (px(from)..=px(to)).contains(&vertex.xy_position.x))
            .map(|vertex| f32::from(vertex.xy_position.y))
            .collect();
        let lowest = heights.iter().copied().fold(f32::INFINITY, f32::min);
        heights.iter().copied().fold(f32::NEG_INFINITY, f32::max) - lowest
    }

    #[test]
    fn a_line_pressed_harder_at_its_end_is_wider_there() {
        let stroke = pen_line(0., &[4., 4., 4., 4., 12., 12., 12., 12.]);
        // The tip's width less the edge the inking engine leaves out.
        assert!((height_between(&stroke, 5., 20.) - 2.).abs() < 0.1);
        assert!((height_between(&stroke, 50., 65.) - 10.).abs() < 0.1);
    }

    #[test]
    fn a_see_through_line_has_one_width_so_nothing_overlaps() {
        let mut stroke = pen_line(0., &[4., 4., 4., 4., 12., 12., 12., 12.]);
        stroke.tool = StrokeTool::Watercolor;
        assert!((height_between(&stroke, 0., 20.) - 10.).abs() < 0.1);
    }

    #[test]
    fn a_line_enlarged_by_its_transform_is_drawn_larger_where_it_says() {
        let mut stroke = pen_line(0., &[6.; 6]);
        stroke.transform = Some(StrokeTransform {
            matrix: [2., 0., 0., 2., 300., 40.],
        });
        let mesh = Rc::new(StrokeMesh::new(&stroke).unwrap());
        assert!((height_between(&stroke, 0., 100.) - 8.).abs() < 0.1);
        let drawn = drawn_stroke(&Arc::new(stroke), mesh).unwrap();
        assert_eq!(drawn.first, CanvasPoint::new(300., 40.));
    }

    #[test]
    fn a_line_put_again_with_other_points_gets_new_triangles() {
        let mut board = Whiteboard::new("Sketch");
        let id = board.add_stroke(line(&[(0., 0.), (50., 20.), (90., 0.)]));
        let mut drawn = DrawnBoard::default();
        drawn.refresh(&board, (1, 0));
        let before = drawn.meshes[&id].mesh.clone();
        let mut again = line(&[(0., 0.), (50., 60.), (90., 0.)]);
        again.id = id;
        assert!(board.put_stroke(again));
        drawn.refresh(&board, (2, 0));
        assert!(!Rc::ptr_eq(&before, &drawn.meshes[&id].mesh));
    }

    #[test]
    fn a_line_drawn_with_a_pen_shows_at_every_zoom() {
        let run = run_of(vec![
            pen_line(0., &[2., 6., 9., 5., 2.]),
            pen_line(0., &[4.]),
        ]);
        for zoom in [0.1, 0.2, 0.4, 0.9, 3.] {
            let path = &run.paths(at_zoom(zoom), Point::default(), |_| gpui::black())[0].0;
            assert!(path.bounds.size.width > px(39. * zoom), "at {zoom}");
            assert!(path.bounds.size.height > px(0.), "at {zoom}");
        }
    }
}
