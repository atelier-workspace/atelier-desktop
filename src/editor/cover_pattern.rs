//! The pattern covers (ADR 0017): a dot grid or graph paper, drawn by the
//! app instead of an image.
//!
//! The pattern is painted at each frame as small rectangles, at the
//! screen's own resolution: it stays sharp at any window size and on any
//! display, and costs no image to decode or keep. Its pitch is fixed in
//! pixels, so a wider window shows more of it, never a stretched one. The
//! same drawing, with a smaller pitch, is the preview of the cover picker's
//! cards.

use atelier_core::CoverPattern;
use gpui::{Bounds, Corners, IntoElement, Styled, canvas, fill, point, px, size};

use crate::theme;

/// Where the dots, or lines, of a pattern fall along one side of `length`
/// pixels, from its start: every `pitch` pixels, the first half a pitch in.
/// Whole pixels, so that a 1-pixel line is never blurred over two.
fn mark_offsets(length: f32, pitch: f32) -> impl Iterator<Item = f32> {
    let first = (pitch / 2.).round();
    (0..)
        .map(move |index| first + index as f32 * pitch)
        .take_while(move |offset| *offset < length)
}

/// An element filling its parent with `pattern`, every `pitch` pixels.
pub(super) fn pattern_canvas(pattern: CoverPattern, pitch: f32) -> impl IntoElement {
    rounded_pattern_canvas(pattern, pitch, 0.)
}

/// The same, its two top corners as round as `top_radius`.
pub(super) fn rounded_pattern_canvas(
    pattern: CoverPattern,
    pitch: f32,
    top_radius: f32,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let palette = theme::palette(cx);
            window.paint_quad(fill(bounds, palette.app_background).corner_radii(Corners {
                top_left: px(top_radius),
                top_right: px(top_radius),
                ..Corners::default()
            }));
            // Whole pixels for the origin too: the frame can start between two.
            let origin = point(bounds.origin.x.round(), bounds.origin.y.round());
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            match pattern {
                CoverPattern::DotGrid => {
                    let diameter = theme::COVER_PATTERN_DOT_DIAMETER;
                    let dot_size = size(px(diameter), px(diameter));
                    for dot_y in mark_offsets(height, pitch) {
                        for dot_x in mark_offsets(width, pitch) {
                            let dot_origin = origin
                                + point(px(dot_x - diameter / 2.), px(dot_y - diameter / 2.));
                            window.paint_quad(
                                fill(Bounds::new(dot_origin, dot_size), palette.dot)
                                    .corner_radii(px(diameter / 2.)),
                            );
                        }
                    }
                }
                CoverPattern::GraphPaper => {
                    let thickness = theme::COVER_PATTERN_LINE_WIDTH;
                    for line_x in mark_offsets(width, pitch) {
                        let line = Bounds::new(
                            origin + point(px(line_x), px(0.)),
                            size(px(thickness), bounds.size.height),
                        );
                        window.paint_quad(fill(line, palette.stroke_soft));
                    }
                    for line_y in mark_offsets(height, pitch) {
                        let line = Bounds::new(
                            origin + point(px(0.), px(line_y)),
                            size(bounds.size.width, px(thickness)),
                        );
                        window.paint_quad(fill(line, palette.stroke_soft));
                    }
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The name of a pattern, as the cover picker shows it.
pub(super) fn pattern_label(pattern: CoverPattern) -> &'static str {
    match pattern {
        CoverPattern::DotGrid => "Dot grid",
        CoverPattern::GraphPaper => "Graph Paper",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_fall_every_pitch_on_whole_pixels() {
        let offsets: Vec<f32> = mark_offsets(60., 18.).collect();
        assert_eq!(offsets, [9., 27., 45.]);
        let preview: Vec<f32> = mark_offsets(20., 7.).collect();
        assert_eq!(preview, [4., 11., 18.], "half a pitch, rounded");
    }

    #[test]
    fn a_wider_cover_shows_more_marks_at_the_same_pitch() {
        let narrow = mark_offsets(800., 18.).count();
        let wide = mark_offsets(1600., 18.).count();
        assert!(wide >= narrow * 2 - 1, "{narrow} then {wide}");
        assert_eq!(mark_offsets(0., 18.).count(), 0);
    }
}
