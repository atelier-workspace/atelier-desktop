//! How a hand-drawn line of a whiteboard becomes triangles: its points
//! joined by a round line, as thin as its detail allows, and as wide as the
//! pen made it.
//!
//! - A line drawn here with the mouse has one width. A line drawn with a
//!   tablet's pen has the width of its tip at each point: it becomes a
//!   ribbon ([`ribbon`]).
//! - A see-through ink (the highlighter, watercolour) always has one
//!   width, its widest: a ribbon's pieces overlap, and would show darker
//!   where they do.
//! - A pencil, a crayon and a highlighter have a look of their own (see
//!   `whiteboard_textures`), seen from near enough to notice it.

use atelier_core::{CanvasPoint, FULL_PRESSURE_FORCE, Stroke, StrokeTool};
use gpui::{Bounds, Path, PathBuilder, PathVertex, Pixels, Point, point, px};

use super::whiteboard_textures::{marker, pencil};

/// The thinnest a line is drawn, in canvas units: the lightest touch of a
/// pen still leaves a hair.
const THINNEST_LINE: f32 = 0.5;

/// How much the width of a line must change along it to be drawn as a
/// ribbon, in canvas units.
const SEEN_WIDTH_CHANGE: f32 = 0.05;

/// How many pieces each segment of a ribbon is cut in at the finest level.
const RIBBON_PIECES: usize = 4;

/// How many triangles draw the round end of a ribbon.
const ROUND_END_PIECES: usize = 12;

/// The farthest the line may be from its points for its ends and its turns
/// to be drawn round: farther, they are smaller than a pixel.
const ROUND_UP_TO: f32 = 0.25;

/// The same for the nib of a highlighter to show.
const MARKER_UP_TO: f32 = 1.;

/// How hard a pencil presses when nothing says it (the mouse).
const USUAL_DARKNESS: f32 = 0.6;

/// The turn between two pieces of a ribbon past which its joint is drawn
/// round, as the cosine of the angle (about 25°).
const ROUND_TURN_COSINE: f32 = 0.9;

/// A place on a line, from the line's first point, and how wide the line is
/// there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct InkSample {
    pub(super) place: Point<Pixels>,
    pub(super) width: f32,
    /// How hard a pencil presses there, from 0 to 1.
    pub(super) darkness: f32,
}

impl InkSample {
    /// Between this one and `other`, `share` of the way.
    pub(super) fn towards(self, other: Self, share: f32) -> Self {
        Self {
            place: self.place + (other.place - self.place) * share,
            width: self.width + (other.width - self.width) * share,
            darkness: self.darkness + (other.darkness - self.darkness) * share,
        }
    }

    pub(super) fn middle(self, other: Self) -> Self {
        self.towards(other, 0.5)
    }
}

/// Whether what is under a line of `tool` shows through it.
pub(super) fn is_see_through(tool: &StrokeTool) -> bool {
    matches!(tool, StrokeTool::Highlighter | StrokeTool::Watercolor)
}

/// Whether a line of `tool` shows the grain of the paper.
pub(super) fn is_grainy(tool: &StrokeTool) -> bool {
    matches!(tool, StrokeTool::Pencil | StrokeTool::Crayon)
}

/// Where `stroke` starts on the board. `None` without a point.
pub(super) fn first_place(stroke: &Stroke) -> Option<CanvasPoint> {
    Some(stroke.drawn_place(*stroke.points.first()?))
}

/// The points of `stroke` as they are drawn: its transform applied, from its
/// first point.
pub(super) fn samples_of(stroke: &Stroke) -> Vec<InkSample> {
    let Some(first) = first_place(stroke) else {
        return Vec::new();
    };
    let scale = stroke.transform.map_or(1., |transform| {
        let [a, b, c, d, ..] = transform.matrix;
        (a * d - b * c).abs().sqrt() as f32
    });
    let mut samples: Vec<InkSample> = stroke
        .points
        .iter()
        .map(|&drawn_point| {
            let place = stroke.drawn_place(drawn_point);
            let width = drawn_point
                .brush
                .map_or(stroke.canvas_width(), |brush| brush.drawn_width());
            let darkness = drawn_point.force.map_or(USUAL_DARKNESS, |force| {
                (force as f32 / FULL_PRESSURE_FORCE as f32)
                    .clamp(0., 1.)
                    .sqrt()
            });
            // A pencil lying flat spreads its ink over a wide line.
            let spread = (2. * stroke.canvas_width() / width.max(THINNEST_LINE)).min(1.);
            InkSample {
                place: point(px(place.x - first.x), px(place.y - first.y)),
                width: (width * scale).max(THINNEST_LINE),
                darkness: darkness * spread,
            }
        })
        .collect();
    if is_see_through(&stroke.tool) {
        let widest = widest(&samples);
        for sample in &mut samples {
            sample.width = widest;
        }
    }
    samples
}

fn widest(samples: &[InkSample]) -> f32 {
    samples.iter().map(|sample| sample.width).fold(0., f32::max)
}

/// `stroke` as triangles, in canvas units from its first point, passing at
/// most `tolerance` away from it. A pencil's has its grain when it is seen
/// from near and `has_grain` says so.
pub(super) fn line_triangles(
    stroke: &Stroke,
    tolerance: f32,
    has_grain: bool,
) -> Vec<PathVertex<Pixels>> {
    let samples = samples_of(stroke);
    // The same triangles at every near zoom: the grain doesn't change under
    // the eye.
    if is_grainy(&stroke.tool) && !samples.is_empty() && tolerance <= ROUND_UP_TO {
        return pencil(&samples, has_grain);
    }
    if stroke.tool == StrokeTool::Highlighter
        && tolerance <= MARKER_UP_TO
        && let Some(surface) = marker(&samples, tolerance)
    {
        return surface;
    }
    let widest = widest(&samples);
    let has_one_width = samples
        .iter()
        .all(|sample| widest - sample.width < SEEN_WIDTH_CHANGE);
    if samples.is_empty() {
        Vec::new()
    } else if has_one_width || samples.len() == 1 {
        even_line(&samples, widest, tolerance)
    } else {
        let line = if tolerance > 0. {
            simplified(&smoothed(&samples), tolerance)
        } else {
            finely_smoothed(&samples)
        };
        ribbon(&line, tolerance <= ROUND_UP_TO)
    }
}

/// The triangles of a line as wide everywhere.
fn even_line(samples: &[InkSample], width: f32, tolerance: f32) -> Vec<PathVertex<Pixels>> {
    let mut builder = PathBuilder::stroke(px(width));
    // Where a line of one point ends, so that it shows: a dot as long as it
    // is wide.
    let dot_end = point(px(width), px(0.));
    builder.move_to(Point::default());
    if tolerance > 0. {
        let mut kept = simplified(&smoothed(samples), tolerance);
        if let [start, end] = kept[..]
            && (end.place - start.place).magnitude() < f64::from(tolerance)
        {
            // A tiny line seen from afar: a dot.
            kept.truncate(1);
        }
        for sample in kept.iter().skip(1) {
            builder.line_to(sample.place);
        }
        if kept.len() == 1 {
            builder.line_to(dot_end);
        }
    } else {
        // Through the middle of each segment, curving around each point, so
        // a shaky hand still draws a round line.
        for pair in samples.windows(2) {
            builder.curve_to(pair[0].middle(pair[1]).place, pair[0].place);
        }
        match samples {
            [_] => builder.line_to(dot_end),
            [.., last] => builder.line_to(last.place),
            [] => {}
        }
    }
    builder
        .build()
        .map(|path| path.vertices)
        .unwrap_or_default()
}

/// One path through each of `lines`, `width` pixels wide, their ends and
/// their turns round. For an opaque colour: its pieces overlap.
pub(super) fn round_line(
    lines: impl IntoIterator<Item = Vec<Point<Pixels>>>,
    width: f32,
) -> Option<Path<Pixels>> {
    let mut vertices = Vec::new();
    for line in lines {
        let samples: Vec<InkSample> = line
            .into_iter()
            .map(|place| InkSample {
                place,
                width,
                darkness: 1.,
            })
            .collect();
        vertices.extend(ribbon(&samples, true));
    }
    let first = vertices.first()?.xy_position;
    let (top_left, bottom_right) = vertices.iter().fold((first, first), |(low, high), vertex| {
        (low.min(&vertex.xy_position), high.max(&vertex.xy_position))
    });
    let mut path = Path::new(first);
    path.bounds = Bounds::from_corners(top_left, bottom_right);
    path.vertices = vertices;
    Some(path)
}

/// The triangles of a line whose width changes along `line`: one quad for
/// each piece, joined where they meet. With `is_round`, its ends and its
/// sharp turns are round.
pub(super) fn ribbon(line: &[InkSample], is_round: bool) -> Vec<PathVertex<Pixels>> {
    // Two samples at the same place have no direction between them.
    let mut line = line.to_vec();
    line.dedup_by(|next, kept| (next.place - kept.place).magnitude() < 1e-3);
    let mut path = Path::new(Point::default());
    let [first, .., last] = line[..] else {
        if let Some(only) = line.first() {
            add_disc(&mut path, *only);
        }
        return path.vertices;
    };
    let directions: Vec<Point<f32>> = line
        .windows(2)
        .map(|pair| direction(pair[0].place, pair[1].place))
        .collect();
    // Which way the line goes at each sample: between the two pieces it
    // joins, when they almost follow each other.
    let is_sharp = |index: usize| {
        let (before, after) = (directions[index - 1], directions[index]);
        before.x * after.x + before.y * after.y < ROUND_TURN_COSINE
    };
    let joint = |index: usize, own: Point<f32>| {
        if index == 0 || index == directions.len() || is_sharp(index) {
            return own;
        }
        let (before, after) = (directions[index - 1], directions[index]);
        let both = point(before.x + after.x, before.y + after.y);
        let length = both.x.hypot(both.y);
        point(both.x / length, both.y / length)
    };
    for (index, pair) in line.windows(2).enumerate() {
        let own = directions[index];
        let (start_left, start_right) = sides(pair[0], joint(index, own));
        let (end_left, end_right) = sides(pair[1], joint(index + 1, own));
        add_triangle(&mut path, start_left, start_right, end_left);
        add_triangle(&mut path, start_right, end_right, end_left);
        if is_round && index > 0 && is_sharp(index) {
            add_disc(&mut path, pair[0]);
        }
    }
    if is_round {
        add_disc(&mut path, first);
        add_disc(&mut path, last);
    }
    path.vertices
}

/// The direction from `start` to `end`, two different places, of length 1.
pub(super) fn direction(start: Point<Pixels>, end: Point<Pixels>) -> Point<f32> {
    let along = end - start;
    let (x, y) = (f32::from(along.x), f32::from(along.y));
    let length = x.hypot(y);
    point(x / length, y / length)
}

/// The two edges of the line at `sample`, across `direction`.
fn sides(sample: InkSample, direction: Point<f32>) -> (Point<Pixels>, Point<Pixels>) {
    let half = sample.width / 2.;
    let across = point(px(-direction.y * half), px(direction.x * half));
    (sample.place + across, sample.place - across)
}

/// A disc as wide as the line at `sample`.
pub(super) fn add_disc(path: &mut Path<Pixels>, sample: InkSample) {
    let on_edge = |piece: usize| {
        let angle = std::f32::consts::TAU * piece as f32 / ROUND_END_PIECES as f32;
        let half = sample.width / 2.;
        sample.place + point(px(angle.cos() * half), px(angle.sin() * half))
    };
    for piece in 0..ROUND_END_PIECES {
        add_triangle(path, sample.place, on_edge(piece), on_edge(piece + 1));
    }
}

pub(super) fn add_triangle(
    path: &mut Path<Pixels>,
    first: Point<Pixels>,
    second: Point<Pixels>,
    third: Point<Pixels>,
) {
    // The renderer curves the edge of a triangle from its second place:
    // this one is drawn whole.
    let whole = point(0., 1.);
    path.push_triangle((first, second, third), (whole, whole, whole));
}

/// The round line of [`smoothed`], each of its curves cut in
/// [`RIBBON_PIECES`].
pub(super) fn finely_smoothed(samples: &[InkSample]) -> Vec<InkSample> {
    let (Some(&first), Some(&last)) = (samples.first(), samples.last()) else {
        return Vec::new();
    };
    let mut line = vec![first];
    for turn in samples.windows(3) {
        let start = turn[0].middle(turn[1]);
        let end = turn[1].middle(turn[2]);
        line.extend((0..RIBBON_PIECES).map(|piece| {
            let share = piece as f32 / RIBBON_PIECES as f32;
            let before = start.towards(turn[1], share);
            before.towards(turn[1].towards(end, share), share)
        }));
    }
    if let [.., before, _] = samples {
        line.push(before.middle(last));
    }
    line.push(last);
    line
}

/// The points of the round line drawn through `samples`: the ends, and for
/// each segment its middle, for each turn the top of its curve.
pub(super) fn smoothed(samples: &[InkSample]) -> Vec<InkSample> {
    let mut round_line: Vec<InkSample> = samples.first().copied().into_iter().collect();
    for (index, pair) in samples.windows(2).enumerate() {
        if index > 0 {
            let before = samples[index - 1].middle(pair[0]);
            let after = pair[0].middle(pair[1]);
            round_line.push(before.middle(after).middle(pair[0]));
        }
        round_line.push(pair[0].middle(pair[1]));
    }
    if samples.len() > 1 {
        round_line.extend(samples.last());
    }
    round_line
}

/// The fewest of `samples` whose line passes at most `tolerance` from all of
/// them, the two ends included: the farthest point from a straight line
/// between the ends is kept, and each half is treated alike (the
/// Ramer–Douglas–Peucker algorithm). A width that far from the one drawn
/// counts as well.
pub(super) fn simplified(samples: &[InkSample], tolerance: f32) -> Vec<InkSample> {
    let Some(last) = samples.len().checked_sub(1) else {
        return Vec::new();
    };
    let mut is_kept = vec![false; samples.len()];
    is_kept[0] = true;
    is_kept[last] = true;
    let mut parts_left = vec![(0, last)];
    while let Some((start, end)) = parts_left.pop() {
        let farthest = (start + 1..end)
            .map(|index| {
                let distance = distance_to_piece(samples[index], samples[start], samples[end]);
                (index, distance)
            })
            .max_by(|(_, first), (_, second)| first.total_cmp(second));
        if let Some((index, distance)) = farthest
            && distance > tolerance
        {
            is_kept[index] = true;
            parts_left.extend([(start, index), (index, end)]);
        }
    }
    samples
        .iter()
        .zip(is_kept)
        .filter_map(|(&sample, is_kept)| is_kept.then_some(sample))
        .collect()
}

/// How far `sample` is from the piece of line between `start` and `end`: its
/// place, or the edge of the line there, whichever is farther.
pub(super) fn distance_to_piece(sample: InkSample, start: InkSample, end: InkSample) -> f32 {
    let along = end.place - start.place;
    let from_start = sample.place - start.place;
    let dot = |first: Point<Pixels>, second: Point<Pixels>| {
        f32::from(first.x) * f32::from(second.x) + f32::from(first.y) * f32::from(second.y)
    };
    let length_squared = dot(along, along);
    let share = if length_squared > 0. {
        (dot(from_start, along) / length_squared).clamp(0., 1.)
    } else {
        0.
    };
    let nearest = start.towards(end, share);
    let distance = (sample.place - nearest.place).magnitude() as f32;
    distance.max((sample.width - nearest.width).abs() / 2.)
}
