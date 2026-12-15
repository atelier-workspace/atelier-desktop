//! A whiteboard opening out of a preview in a page (ADR 0078), in two
//! moves:
//!
//! 1. The preview's frame grows to the edges of the page card, over the
//!    page, which stays as it is (`whiteboard_previews`).
//! 2. The board opens from the page card's edges to the window's, with
//!    the card's corners flattening, while its camera goes to the framing
//!    of what the preview showed. This module draws that second move.
//!
//! Both ends of each move match what was on screen, so nothing jumps.
//!
//! - Going back to the page plays both moves backwards (`whiteboard_previews`).
//! - While the board waits for its first frame (to know how big the window's
//!   canvas is), the first move's last picture stays over it.
//! - The floating controls (tools, zoom, scenes) stay hidden until it ends.
//! - Reduced motion skips it: the board just opens and glides.

use gpui::{Bounds, Pixels, Point, point, px, size};

use super::whiteboard_view::Camera;

/// Where an opening starts: the preview's frame, on screen, and the camera
/// it was drawn with (measured from the frame's own corner).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BoardOpening {
    /// The preview's frame, in the window.
    pub(super) frame: Bounds<Pixels>,
    /// How the preview framed the board.
    pub(super) camera: Camera,
}

/// An opening under way: its start, the size the canvas will have at the
/// end, and where the canvas is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ActiveOpening {
    /// Where it started.
    pub(super) start: BoardOpening,
    /// The canvas as it will be once opened: the window's area for the board.
    pub(super) full: Bounds<Pixels>,
    /// The canvas now, in the window.
    pub(super) container: Bounds<Pixels>,
    /// How far it has gone, from 0 to 1 (not eased): what the corners follow.
    pub(super) progress: f32,
    /// Whether it plays backwards, from the window's edges to the page
    /// card's: the board going back to its page.
    pub(super) reversed: bool,
}

impl ActiveOpening {
    /// Begins at the preview's frame, going to `full`.
    pub(super) fn new(start: BoardOpening, full: Bounds<Pixels>) -> Self {
        Self {
            start,
            full,
            container: start.frame,
            progress: 0.,
            reversed: false,
        }
    }

    /// The opening played backwards: it starts on `full`, the whole canvas,
    /// and goes to `start`.
    pub(super) fn closing(start: BoardOpening, full: Bounds<Pixels>) -> Self {
        Self {
            start,
            full,
            container: full,
            progress: 1.,
            reversed: true,
        }
    }

    /// How round the canvas's corners are now, between the preview's and a
    /// window's (square).
    pub(super) fn corner_radius(&self, preview_radius: f32) -> f32 {
        preview_radius * (1. - self.progress.clamp(0., 1.))
    }
}

/// `from` to `to`, `amount` (0 to 1) of the way.
fn lerp(from: f32, to: f32, amount: f32) -> f32 {
    from + (to - from) * amount
}

/// The rectangle `amount` (0 to 1) of the way from `from` to `to`.
pub(super) fn lerp_bounds(from: Bounds<Pixels>, to: Bounds<Pixels>, amount: f32) -> Bounds<Pixels> {
    let step = |from: Pixels, to: Pixels| px(lerp(f32::from(from), f32::from(to), amount));
    Bounds::new(
        point(
            step(from.origin.x, to.origin.x),
            step(from.origin.y, to.origin.y),
        ),
        size(
            step(from.size.width, to.size.width),
            step(from.size.height, to.size.height),
        ),
    )
}

/// The canvas and its camera `eased` (0 to 1, already eased) of the way
/// from the preview to the open board.
///
/// - The canvas goes in a straight line from the frame to `full`.
/// - The camera keeps one canvas point under one point of the canvas: the
///   frame's middle at the start, `focus` (the middle of the free part of
///   the window) at the end, and the zoom changes by the same factor at
///   each step. `to` is the framing the board ends with.
pub(super) fn opening_at(
    start: &BoardOpening,
    to: Camera,
    focus: Point<Pixels>,
    full: Bounds<Pixels>,
    eased: f32,
) -> (Bounds<Pixels>, Camera) {
    let frame = start.frame;
    let container = lerp_bounds(frame, full, eased);
    let frame_middle = point(frame.size.width / 2., frame.size.height / 2.);
    let held_from = start.camera.canvas_point_at(frame_middle);
    let held_to = to.canvas_point_at(focus);
    let held = atelier_core::CanvasPoint::new(
        lerp(held_from.x, held_to.x, eased),
        lerp(held_from.y, held_to.y, eased),
    );
    let place_in_canvas = point(
        px(lerp(f32::from(frame_middle.x), f32::from(focus.x), eased)),
        px(lerp(f32::from(frame_middle.y), f32::from(focus.y), eased)),
    );
    let zoom = start.camera.zoom * (to.zoom / start.camera.zoom).powf(eased);
    (container, Camera::centred_on(held, zoom, place_in_canvas))
}

/// The camera of the preview growing over the page: the same movement as
/// the opening that follows, `share` (0 to 1) of the way to the board's
/// final framing `to`, for a canvas of `inner` pixels. The zoom is
/// continuous from the preview to the final framing, so the content zooms
/// once.
pub(super) fn growth_camera(
    start: Camera,
    start_middle: Point<Pixels>,
    to: Camera,
    focus: Point<Pixels>,
    inner: gpui::Size<Pixels>,
    share: f32,
) -> Camera {
    let held_from = start.canvas_point_at(start_middle);
    let held_to = to.canvas_point_at(focus);
    let held = atelier_core::CanvasPoint::new(
        lerp(held_from.x, held_to.x, share),
        lerp(held_from.y, held_to.y, share),
    );
    let zoom = start.zoom * (to.zoom / start.zoom).powf(share);
    Camera::centred_on(held, zoom, point(inner.width / 2., inner.height / 2.))
}

#[cfg(test)]
mod tests {
    use atelier_core::CanvasPoint;

    use super::*;

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    /// A 560 by 320 frame in the page, and a 1400 by 900 window.
    fn example() -> (BoardOpening, Camera, Point<Pixels>, Bounds<Pixels>) {
        let frame = bounds(300., 400., 560., 320.);
        let start = BoardOpening {
            frame,
            camera: Camera {
                origin: CanvasPoint::new(-40., -20.),
                zoom: 0.5,
            },
        };
        let focus = point(px(700.), px(450.));
        let to = Camera::centred_on(CanvasPoint::new(900., 300.), 1.25, focus);
        (start, to, focus, bounds(0., 0., 1400., 900.))
    }

    fn close(first: f32, second: f32) -> bool {
        (first - second).abs() < 1e-2
    }

    #[test]
    fn it_starts_on_the_frame_with_the_previews_camera() {
        let (start, to, focus, full) = example();
        let (container, camera) = opening_at(&start, to, focus, full, 0.);
        assert_eq!(container, start.frame);
        assert!(close(camera.origin.x, start.camera.origin.x));
        assert!(close(camera.origin.y, start.camera.origin.y));
        assert!(close(camera.zoom, start.camera.zoom));
    }

    #[test]
    fn it_ends_on_the_whole_canvas_with_the_boards_framing() {
        let (start, to, focus, full) = example();
        let (container, camera) = opening_at(&start, to, focus, full, 1.);
        assert_eq!(container, full);
        assert!(close(camera.origin.x, to.origin.x));
        assert!(close(camera.origin.y, to.origin.y));
        assert!(close(camera.zoom, to.zoom));
    }

    #[test]
    fn halfway_the_canvas_is_between_and_the_zoom_is_the_geometric_middle() {
        let (start, to, focus, full) = example();
        let (container, camera) = opening_at(&start, to, focus, full, 0.5);
        assert!(close(f32::from(container.size.width), (560. + 1400.) / 2.));
        assert!(close(f32::from(container.origin.x), 150.));
        assert!(close(camera.zoom, (0.5_f32 * 1.25).sqrt()));
    }

    #[test]
    fn the_point_held_stays_in_the_same_place_of_the_canvas_all_along() {
        // At the start the frame's middle shows the point the preview shows
        // there; at the end the focus shows the target: in between, the
        // point held moves in a straight line.
        let (start, to, focus, full) = example();
        let middle_of_frame = point(px(280.), px(160.));
        let from_point = start.camera.canvas_point_at(middle_of_frame);
        let to_point = to.canvas_point_at(focus);
        let (_, camera) = opening_at(&start, to, focus, full, 0.5);
        let place = point(px((280. + 700.) / 2.), px((160. + 450.) / 2.));
        let held = camera.canvas_point_at(place);
        assert!(close(held.x, (from_point.x + to_point.x) / 2.));
        assert!(close(held.y, (from_point.y + to_point.y) / 2.));
    }

    #[test]
    fn the_growth_camera_starts_as_the_previews_and_zooms_toward_the_final_one() {
        let (start, to, focus, _) = example();
        let middle = point(start.frame.size.width / 2., start.frame.size.height / 2.);
        let at = |share| growth_camera(start.camera, middle, to, focus, start.frame.size, share);
        let first = at(0.);
        assert!(close(first.origin.x, start.camera.origin.x));
        assert!(close(first.zoom, start.camera.zoom));
        let last = at(1.);
        assert!(close(last.zoom, to.zoom));
        // In between the zoom never goes beyond the two: it is one zoom.
        let halfway = at(0.5).zoom;
        assert!(halfway > start.camera.zoom && halfway < to.zoom);
    }

    #[test]
    fn a_rectangle_goes_from_one_to_the_other() {
        let from = bounds(100., 200., 400., 300.);
        let to = bounds(0., 0., 1000., 800.);
        assert_eq!(lerp_bounds(from, to, 0.), from);
        assert_eq!(lerp_bounds(from, to, 1.), to);
        assert_eq!(lerp_bounds(from, to, 0.5), bounds(50., 100., 700., 550.));
    }

    #[test]
    fn corners_go_from_the_previews_radius_to_square() {
        let (start, _, _, full) = example();
        let mut opening = ActiveOpening::new(start, full);
        assert_eq!(opening.container, start.frame);
        assert_eq!(opening.corner_radius(10.), 10.);
        opening.progress = 0.5;
        assert_eq!(opening.corner_radius(10.), 5.);
        opening.progress = 1.;
        assert_eq!(opening.corner_radius(10.), 0.);
    }
}
