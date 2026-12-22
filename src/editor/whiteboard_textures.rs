//! The two inks of a whiteboard that are more than a line (ADR 0104): the
//! grain of a pencil, and the chisel tip of a highlighter.
//!
//! - The interface draws triangles of one colour, and nothing under them can
//!   change how they blend. Both looks are therefore made of triangles.
//! - **Pencil** ([`pencil`]): a see-through core, narrower than the line, and
//!   specks of the same ink scattered over its whole width. Where they
//!   overlap the ink is darker; where they miss, the paper shows. The harder
//!   the pencil presses, the wider the core and the denser the specks.
//! - The specks come from the place along the line, never from chance: a line
//!   keeps its grain from one frame to the next, and while it is drawn.
//! - **Highlighter** ([`marker`]): the area swept by a slanted, flat nib, as
//!   one surface. A line crossing itself is no darker there, like the ink of
//!   a real one still wet.
//! - Specks are many: past [`MOST_SPECKS`] in sight, pencils are drawn
//!   without them (see `whiteboard_strokes`).

use gpui::{
    FillOptions, FillRule, Path, PathBuilder, PathStyle, PathVertex, Pixels, Point, point, px,
};

use super::whiteboard_ink::{
    InkSample, add_disc, add_triangle, direction, finely_smoothed, ribbon, simplified,
};

/// The most specks drawn at once: each is a triangle sent to the screen's
/// renderer at every frame (about 20 MB for all of them).
pub(super) const MOST_SPECKS: usize = 40_000;

/// The space between two specks, as a share of the width of the line, and its
/// limits in canvas units: a fine grain in a thin line, a coarser one in the
/// broad line of a pencil lying flat.
const SPECKS_ACROSS: f32 = 4.;
const SPECK_SPACING: (f32, f32) = (0.8, 2.);

/// The width of the core of a pencil's line, as a share of the line, for the
/// lightest and the hardest press.
const CORE_WIDTH: (f32, f32) = (0.15, 0.75);

/// How flat the nib of the highlighter is, and how much it leans, in
/// radians.
const NIB_FLATNESS: f32 = 0.38;
const NIB_LEAN: f32 = 0.22;

/// How far from the real line the middle of a highlighter's may pass, in
/// canvas units. Fewer points make fewer surfaces to join.
const MARKER_TOLERANCE: f32 = 0.3;

/// The most points a highlighter's line is swept through. The surface is
/// worked out again at each move while the line is drawn: a longer line is
/// followed less closely, up to [`LOOSEST_MARKER`] away from it.
const MOST_NIBS: usize = 300;
const LOOSEST_MARKER: f32 = 2.5;

/// The space between two specks of a line `width` wide.
fn speck_spacing(width: f32) -> f32 {
    (width / SPECKS_ACROSS).clamp(SPECK_SPACING.0, SPECK_SPACING.1)
}

/// About how many specks the line through `samples` has: at least as many as
/// it is drawn with.
pub(super) fn speck_count(samples: &[InkSample]) -> usize {
    let specks: f32 = samples
        .windows(2)
        .map(|pair| {
            let length = (pair[1].place - pair[0].place).magnitude() as f32;
            let width = pair[0].width.max(pair[1].width);
            let spacing = speck_spacing(width);
            length / spacing * (width / spacing).ceil()
        })
        .sum();
    specks as usize
}

/// A number from 0 to 1 that looks random and is always the same for the
/// same place in the grain.
fn grain_at(row: u32, column: u32, salt: u32) -> f32 {
    let mut mixed = row
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add(column.wrapping_mul(0x85EB_CA77))
        .wrapping_add(salt.wrapping_mul(0xC2B2_AE3D));
    mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x2C1B_3C6D);
    mixed = (mixed ^ (mixed >> 12)).wrapping_mul(0x297A_2D39);
    mixed ^= mixed >> 15;
    (mixed >> 8) as f32 / (1 << 24) as f32
}

/// The triangles of a pencil's line through `samples`, to draw with a
/// see-through ink. Without its grain when `has_grain` is false.
pub(super) fn pencil(samples: &[InkSample], has_grain: bool) -> Vec<PathVertex<Pixels>> {
    let line = finely_smoothed(samples);
    if !has_grain {
        return ribbon(&line, false);
    }
    let core: Vec<InkSample> = line
        .iter()
        .map(|sample| InkSample {
            width: sample.width * (CORE_WIDTH.0 + (CORE_WIDTH.1 - CORE_WIDTH.0) * sample.darkness),
            ..*sample
        })
        .collect();
    let mut path = Path::new(Point::default());
    path.vertices = ribbon(&core, false);
    add_specks(&mut path, &line);
    path.vertices
}

/// Scatters the specks of the grain over `line`: rows of them across it, one
/// after the other.
fn add_specks(path: &mut Path<Pixels>, line: &[InkSample]) {
    let mut row = 0;
    // How far the next row is from the start of the piece.
    let mut to_next_row = 0.;
    for pair in line.windows(2) {
        let length = (pair[1].place - pair[0].place).magnitude() as f32;
        if length < 1e-3 {
            continue;
        }
        let along = direction(pair[0].place, pair[1].place);
        while to_next_row < length {
            let sample = pair[0].towards(pair[1], to_next_row / length);
            add_row_of_specks(path, sample, along, row);
            row += 1;
            to_next_row += speck_spacing(sample.width);
        }
        to_next_row -= length;
    }
    if row == 0
        && let Some(only) = line.first()
    {
        add_disc(path, *only);
    }
}

/// The specks across the line at `sample`, going `along`.
fn add_row_of_specks(path: &mut Path<Pixels>, sample: InkSample, along: Point<f32>, row: u32) {
    let spacing = speck_spacing(sample.width);
    let columns = (sample.width / spacing).ceil().max(1.) as u32;
    for column in 0..columns {
        let grain = |salt| grain_at(row, column, salt);
        // From one edge of the line (-1) to the other (1).
        let across = ((column as f32 + grain(0)) / columns as f32) * 2. - 1.;
        // The hollows of the paper are wider than a speck.
        let hollow = grain_at(row / 3, column / 2, 7);
        let edge = 1. - 0.65 * across * across;
        let density = (0.35 + 0.9 * sample.darkness) * edge * (0.55 + 0.7 * hollow);
        if grain(1) > density {
            continue;
        }
        let side = across * sample.width / 2.;
        let ahead = (grain(2) - 0.5) * spacing;
        let centre = sample.place
            + point(
                px(along.x * ahead - along.y * side),
                px(along.y * ahead + along.x * side),
            );
        let radius = spacing * (0.5 + 0.45 * grain(3));
        let turn = grain(4) * std::f32::consts::TAU;
        let corner = |index: f32| {
            let angle = turn + index * std::f32::consts::TAU / 3.;
            centre + point(px(angle.cos() * radius), px(angle.sin() * radius))
        };
        add_triangle(path, corner(0.), corner(1.), corner(2.));
    }
}

/// The nib of a highlighter `width` wide, around its middle: a flat
/// rectangle with cut corners, leaning. It fits in a disc `width` wide.
fn nib(width: f32) -> [Point<f32>; 8] {
    let (half_flat, half_long) = (width * NIB_FLATNESS / 2., width * 0.46);
    let cut = half_flat * 0.5;
    let (sin, cos) = NIB_LEAN.sin_cos();
    [
        (half_flat, -half_long + cut),
        (half_flat, half_long - cut),
        (half_flat - cut, half_long),
        (cut - half_flat, half_long),
        (-half_flat, half_long - cut),
        (-half_flat, cut - half_long),
        (cut - half_flat, -half_long),
        (half_flat - cut, -half_long),
    ]
    .map(|(x, y)| point(x * cos - y * sin, x * sin + y * cos))
}

/// The smallest convex outline around `corners`, all outlines turning the
/// same way (Andrew's monotone chain).
fn outline_around(mut corners: Vec<Point<f32>>) -> Vec<Point<f32>> {
    corners.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let turns_left = |a: Point<f32>, b: Point<f32>, c: Point<f32>| {
        (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) > 0.
    };
    let half = |corners: &mut dyn Iterator<Item = Point<f32>>| {
        let mut chain: Vec<Point<f32>> = Vec::new();
        for corner in corners {
            while let [.., before, last] = chain[..]
                && !turns_left(before, last, corner)
            {
                chain.pop();
            }
            chain.push(corner);
        }
        // The other half starts there.
        chain.pop();
        chain
    };
    let mut outline = half(&mut corners.iter().copied());
    outline.extend(half(&mut corners.iter().rev().copied()));
    outline
}

/// The triangles of a highlighter's line through `samples`, as wide as the
/// first says and passing at most `tolerance` away: what its nib sweeps, no
/// triangle over another. `None` when the surface can't be worked out, or not
/// soon enough to follow the hand.
pub(super) fn marker(samples: &[InkSample], tolerance: f32) -> Option<Vec<PathVertex<Pixels>>> {
    let smooth_line = finely_smoothed(samples);
    let mut tolerance = tolerance.max(MARKER_TOLERANCE);
    let mut line = simplified(&smooth_line, tolerance);
    while line.len() > MOST_NIBS {
        tolerance *= 1.6;
        if tolerance > LOOSEST_MARKER {
            return None;
        }
        line = simplified(&smooth_line, tolerance);
    }
    let nib = nib(line.first()?.width);
    let at = |sample: &InkSample| {
        let (x, y) = (f32::from(sample.place.x), f32::from(sample.place.y));
        nib.map(|corner| point(corner.x + x, corner.y + y))
    };
    let options = FillOptions::default().with_fill_rule(FillRule::NonZero);
    let mut builder = PathBuilder::fill().with_style(PathStyle::Fill(options));
    let mut add_surface = |corners: Vec<Point<f32>>| {
        let outline: Vec<Point<Pixels>> = outline_around(corners)
            .into_iter()
            .map(|corner| corner.map(px))
            .collect();
        builder.add_polygon(&outline, true);
    };
    if let [only] = &line[..] {
        add_surface(at(only).to_vec());
    }
    for pair in line.windows(2) {
        add_surface([at(&pair[0]), at(&pair[1])].concat());
    }
    let vertices = builder.build().ok()?.vertices;
    (!vertices.is_empty()).then_some(vertices)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(x: f32, y: f32, width: f32, darkness: f32) -> InkSample {
        InkSample {
            place: point(px(x), px(y)),
            width,
            darkness,
        }
    }

    fn straight(length: usize, width: f32, darkness: f32) -> Vec<InkSample> {
        (0..=length / 5)
            .map(|step| sample(step as f32 * 5., 0., width, darkness))
            .collect()
    }

    /// How many triangles cover `place`, at least `margin` inside them.
    fn cover_count_within(
        triangles: &[PathVertex<Pixels>],
        (x, y): (f32, f32),
        margin: f32,
    ) -> usize {
        triangles
            .chunks(3)
            .filter(|corners| {
                let side = |from: usize, to: usize| {
                    let (a, b) = (corners[from].xy_position, corners[to].xy_position);
                    let (ax, ay) = (f32::from(a.x), f32::from(a.y));
                    let (bx, by) = (f32::from(b.x), f32::from(b.y));
                    let length = (bx - ax).hypot(by - ay).max(1e-6);
                    ((bx - ax) * (y - ay) - (by - ay) * (x - ax)) / length
                };
                let sides = [side(0, 1), side(1, 2), side(2, 0)];
                sides.iter().all(|side| *side > margin) || sides.iter().all(|side| *side < -margin)
            })
            .count()
    }

    /// The same, well inside them: the edge two triangles share counts for
    /// neither.
    fn cover_count(triangles: &[PathVertex<Pixels>], place: (f32, f32)) -> usize {
        cover_count_within(triangles, place, 0.02)
    }

    #[test]
    fn a_line_keeps_its_grain_while_it_goes_on() {
        let short = pencil(&straight(100, 4., 0.6), true);
        let long = pencil(&straight(200, 4., 0.6), true);
        // Its specks far from the end, in both.
        let specks = |triangles: &[PathVertex<Pixels>]| -> Vec<(f32, f32)> {
            triangles
                .iter()
                .rev()
                .map(|corner| corner.xy_position.map(f32::from))
                .map(|place| (place.x, place.y))
                .filter(|(x, y)| *x < 80. && *x > 5. && y.abs() > 0.)
                .collect()
        };
        let long = specks(&long);
        let kept = specks(&short)
            .iter()
            .filter(|place| long.contains(place))
            .count();
        assert!(kept * 10 > long.len() * 9, "{kept} of {}", long.len());
    }

    #[test]
    fn pressing_harder_leaves_more_ink() {
        let light = pencil(&straight(200, 4., 0.1), true).len();
        let hard = pencil(&straight(200, 4., 1.), true).len();
        assert!(hard as f32 > 1.5 * light as f32, "{light} then {hard}");
    }

    #[test]
    fn the_specks_are_never_more_than_said() {
        for width in [1., 4., 14., 40.] {
            let line = straight(300, width, 1.);
            let bare = pencil(&line, false).len() / 3;
            let drawn = pencil(&line, true).len() / 3 - bare;
            assert!(drawn <= speck_count(&line) + 20, "{width}");
        }
    }

    #[test]
    fn a_dot_shows_with_both_inks() {
        let dot = [sample(0., 0., 6., 0.5)];
        assert!(!pencil(&dot, true).is_empty());
        assert!(!pencil(&dot, false).is_empty());
        assert_eq!(cover_count(&marker(&dot, 0.).unwrap(), (0.1, 0.1)), 1);
    }

    #[test]
    fn a_highlighter_crossing_itself_is_one_surface() {
        let loop_line: Vec<InkSample> = (0..60)
            .map(|step| {
                let turn = step as f32 / 8.;
                sample(turn.sin() * 40., turn.cos() * 40., 18., 1.)
            })
            .collect();
        let surface = marker(&loop_line, 0.).unwrap();
        for step in 0..40 {
            let turn = step as f32 / 8. + 0.03;
            let place = (turn.sin() * 40., turn.cos() * 40.);
            assert!(cover_count(&surface, place) <= 1, "at {place:?}");
        }
    }

    #[test]
    fn the_nib_stays_within_the_width_of_the_line() {
        for corner in nib(20.) {
            assert!(corner.x.hypot(corner.y) <= 10., "{corner:?}");
        }
    }

    /// Whatever is drawn, the surface can be worked out, covers the middle of
    /// the line, and only once.
    #[test]
    fn a_highlighter_covers_any_line_once() {
        for scribble in 0..40 {
            let mut place = (0f32, 0f32);
            let length = 3 + (grain_at(scribble, 0, 0) * 37.) as u32;
            let line: Vec<InkSample> = (0..length)
                .map(|step| {
                    place.0 += grain_at(scribble, step, 1) * 60. - 30.;
                    place.1 += grain_at(scribble, step, 2) * 60. - 30.;
                    sample(place.0, place.1, 18., 1.)
                })
                .collect();
            let surface = marker(&line, 0.).expect("a surface");
            for sample in finely_smoothed(&line) {
                let middle = sample.place.map(f32::from);
                let place = (middle.x, middle.y);
                assert!(cover_count(&surface, place) <= 1, "{scribble}: {place:?}");
                let reached = cover_count_within(&surface, place, -0.02);
                assert!(reached >= 1, "{scribble}: {place:?} is bare");
            }
        }
    }

    #[test]
    fn a_very_long_highlighter_line_stays_cheap_to_draw() {
        let scribble = |count: usize| -> Vec<InkSample> {
            (0..count)
                .map(|step| {
                    let turn = step as f32 / 12.;
                    let place = (turn * 6. + 60. * turn.cos(), 40. * (turn * 1.3).sin());
                    sample(place.0, place.1, 18., 1.)
                })
                .collect()
        };
        let long = marker(&scribble(1_000), 0.).expect("followed less closely");
        assert!(long.len() / 3 < 12_000, "{}", long.len() / 3);
        // Beyond, the plain line of `whiteboard_ink` is drawn instead.
        assert!(marker(&scribble(6_000), 0.).is_none());
    }
}
