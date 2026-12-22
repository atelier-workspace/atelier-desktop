//! A whiteboard's zoom menu and its board centre (ADR 0025).
//!
//! - In the bottom-right corner, a small button shows the zoom ("100%").
//!   The pointer on it opens the menu: a button that brings the view back
//!   to the board centre, a slider for the zoom, and the zoom itself. A
//!   click on the zoom sets it back to 100 %.
//! - The slider goes from the closest to the farthest zoom on a logarithmic
//!   scale, so zooming out takes as much room as zooming in, and it snaps
//!   to 100 %. It zooms around the middle of the free part of the window.
//! - The + and - keys zoom in and out by steps
//!   ([`theme::WHITEBOARD_ZOOM_STEPS`]), 0 back to 100 %, around the same
//!   middle.
//! - The board centre (`Whiteboard::centre`, in the core: the middle of the
//!   part holding the most cards) is marked by a small cross in the accent
//!   colour. Going back to it glides there at 100 %.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use atelier_core::{CanvasPoint, CanvasRect, CanvasSize, ElementId};
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, MouseButton, Pixels, Point, Size, Window, canvas,
    div, fill, point, prelude::*, px, size,
};

use super::Editor;
use super::tooltip;
use super::whiteboard_opening::{ActiveOpening, opening_at};
use super::whiteboard_view::Camera;
use crate::theme;

/// The zoom menu's state, part of the board's view.
#[derive(Debug, Default)]
pub(super) struct ZoomMenu {
    /// Whether the pointer is on the menu (or its button).
    is_hovered: bool,
    /// Whether the slider's knob is held: the menu stays open and the mouse
    /// sets the zoom until it is released.
    slider_is_held: bool,
    /// Where the slider was drawn last, on screen.
    slider_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The view gliding to the board centre, if it is.
    glide: Option<CameraGlide>,
}

impl ZoomMenu {
    /// Whether the menu shows its slider and buttons, not only the zoom.
    fn is_open(&self) -> bool {
        self.is_hovered || self.slider_is_held
    }

    /// Stops a glide to the board centre: the user moved the view.
    pub(super) fn stop_glide(&mut self) {
        self.glide = None;
    }

    /// Whether a glide is going on.
    pub(super) fn is_gliding(&self) -> bool {
        self.glide.is_some()
    }

    /// Starts the board going back to its page: `opening` played
    /// backwards, ending at the framing it starts from, and from
    /// `current` (the board's framing now).
    pub(super) fn start_closing(
        &mut self,
        current: Camera,
        focus: Point<Pixels>,
        opening: ActiveOpening,
    ) {
        self.glide = Some(CameraGlide {
            from: current,
            to: current,
            focus,
            started: None,
            opening: Some(opening),
        });
    }

    /// The board opening out of a preview, while the glide that does it
    /// goes on.
    pub(super) fn opening(&self) -> Option<ActiveOpening> {
        self.glide.and_then(|glide| glide.opening)
    }
}

/// The view moving to another framing, from `from` to `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CameraGlide {
    from: Camera,
    to: Camera,
    /// The view's point that the glide keeps steady, on screen from the
    /// view's corner: the middle of the free part of the window.
    focus: Point<Pixels>,
    /// When it started; `None` until its first frame.
    started: Option<Instant>,
    /// Set when the board opens out of a preview in a page: the canvas
    /// grows from the preview's frame while the camera glides.
    opening: Option<ActiveOpening>,
}

impl CameraGlide {
    /// The framing `progress` (0 to 1) of the way: the point under the focus
    /// moves in a straight line, and the zoom changes by the same factor at
    /// each step, so zooming in and out feel alike.
    fn camera_at(&self, progress: f32) -> Camera {
        let progress = ease_out(progress);
        let from_point = self.from.canvas_point_at(self.focus);
        let to_point = self.to.canvas_point_at(self.focus);
        let focus_point = CanvasPoint::new(
            from_point.x + (to_point.x - from_point.x) * progress,
            from_point.y + (to_point.y - from_point.y) * progress,
        );
        let zoom = self.from.zoom * (self.to.zoom / self.from.zoom).powf(progress);
        Camera::centred_on(focus_point, zoom, self.focus)
    }
}

/// Starts fast and settles gently.
pub(super) fn ease_out(amount: f32) -> f32 {
    1. - (1. - amount.clamp(0., 1.)).powi(3)
}

/// Where `zoom` sits on the slider, from 0 (farthest out) to 1 (closest in).
fn slider_share(zoom: f32) -> f32 {
    let (closest, farthest) = theme::WHITEBOARD_ZOOM_RANGE;
    ((zoom / closest).ln() / (farthest / closest).ln()).clamp(0., 1.)
}

/// The zoom at `share` (0 to 1) of the slider, snapped to 100 % when close
/// to it.
fn zoom_at_slider_share(share: f32) -> f32 {
    let share = share.clamp(0., 1.);
    if (share - slider_share(1.)).abs() <= theme::WHITEBOARD_ZOOM_SNAP {
        return 1.;
    }
    let (closest, farthest) = theme::WHITEBOARD_ZOOM_RANGE;
    closest * (farthest / closest).powf(share)
}

/// Which way a press of + or - zooms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ZoomStep {
    In,
    Out,
}

/// The zoom one step from `zoom` (see [`theme::WHITEBOARD_ZOOM_STEPS`]): the
/// next step closer in or farther out, or the last one when there is none.
/// A zoom between two steps (after a pinch) goes to the next one, not past
/// it.
fn stepped_zoom(zoom: f32, step: ZoomStep) -> f32 {
    let steps = theme::WHITEBOARD_ZOOM_STEPS;
    // A zoom a hair off a step counts as on it.
    let tolerance = 1e-3 * zoom;
    match step {
        ZoomStep::In => steps
            .into_iter()
            .find(|&next| next > zoom + tolerance)
            .unwrap_or(steps[steps.len() - 1]),
        ZoomStep::Out => steps
            .into_iter()
            .rev()
            .find(|&next| next < zoom - tolerance)
            .unwrap_or(steps[0]),
    }
}

/// The zoom as the menu writes it: "100%".
fn zoom_label(zoom: f32) -> String {
    format!("{}%", (zoom * 100.).round())
}

/// The zoom that shows `frame` whole in `free` pixels with some room around,
/// at most `closest`.
fn zoom_showing(frame: CanvasRect, free: CanvasSize, closest: f32) -> f32 {
    let (smallest, _) = theme::WHITEBOARD_ZOOM_RANGE;
    let margin = 2. * theme::BOARD_FRAME_MARGIN;
    let across = (free.width - margin).max(1.) / frame.size.width.max(1.);
    let down = (free.height - margin).max(1.) / frame.size.height.max(1.);
    across.min(down).clamp(smallest, closest)
}

impl Camera {
    /// The canvas point at `screen_point`, measured from the view's corner.
    pub(super) fn canvas_point_at(self, screen_point: Point<Pixels>) -> CanvasPoint {
        CanvasPoint::new(
            self.origin.x + f32::from(screen_point.x) / self.zoom,
            self.origin.y + f32::from(screen_point.y) / self.zoom,
        )
    }

    /// The framing at `zoom` that shows `canvas_point` at `screen_point`,
    /// measured from the view's corner.
    pub(super) fn centred_on(
        canvas_point: CanvasPoint,
        zoom: f32,
        screen_point: Point<Pixels>,
    ) -> Self {
        Self {
            origin: CanvasPoint::new(
                canvas_point.x - f32::from(screen_point.x) / zoom,
                canvas_point.y - f32::from(screen_point.y) / zoom,
            ),
            zoom,
        }
    }
}

#[cfg(test)]
impl super::whiteboard_view::WhiteboardView {
    /// Makes the glide going on reach its end at the next frame.
    pub(super) fn run_out_the_glide(&mut self) {
        if let Some(glide) = &mut self.zoom_menu.glide {
            glide.started = Some(Instant::now() - Duration::from_secs(5));
        }
    }

    /// Plays the glide going on to its end.
    pub(super) fn finish_glide(&mut self) {
        if let Some(glide) = self.zoom_menu.glide.take() {
            self.camera = glide.camera_at(1.);
        }
    }
}

impl Editor {
    /// The board centre of the board shown, `None` without a board. Kept
    /// until the board changes: working it out goes over every stroke,
    /// too much for each frame of a big board.
    pub(super) fn board_centre(&self) -> Option<CanvasPoint> {
        let view = self.pane.whiteboard.as_ref()?;
        let board = self.workspace.whiteboard(view.id)?;
        let version = view.board_version(board, self.workspace.revision());
        if let Some((seen_version, centre)) = view.centre.get()
            && seen_version == version
        {
            return Some(centre);
        }
        let centre = board.centre();
        view.centre.set(Some((version, centre)));
        Some(centre)
    }

    /// The part of the view nothing covers, from the view's corner: between
    /// a pinned sidebar (or the window's edge) and the side panel, if it is
    /// open on the right. Where they are going to be, when they move.
    fn whiteboard_free_area(&self, view_size: Size<Pixels>) -> Bounds<Pixels> {
        let left = px(self.sidebar_motion.board_free_left());
        let panel = if self.is_panel_open() && !self.panel_centred {
            // The sidebar may still be moving: the panel's width comes from
            // the room there will be.
            let margin = px(theme::FLOATING_SIDEBAR_INSET);
            self.panel_width_in(view_size.width - left - margin) + margin
        } else {
            px(0.)
        };
        let width = (view_size.width - left - panel).max(px(1.));
        Bounds::new(point(left, px(0.)), size(width, view_size.height))
    }

    /// Sets the board's zoom, keeping the middle of the free part of the
    /// view where it is. Stops a glide.
    pub(super) fn set_whiteboard_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let Some(view_size) = self
            .pane
            .whiteboard
            .as_ref()
            .and_then(|view| view.canvas_bounds())
            .map(|bounds| bounds.size)
        else {
            return;
        };
        let focus = self.whiteboard_free_area(view_size).center();
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let focus_point = view.camera.canvas_point_at(focus);
        view.camera = Camera::centred_on(focus_point, zoom, focus);
        view.zoom_menu.glide = None;
        cx.notify();
    }

    /// Zooms one step in or out (+ or -), around the middle of the free
    /// part of the view.
    pub(super) fn zoom_board_by_step(&mut self, step: ZoomStep, cx: &mut Context<Self>) {
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        self.set_whiteboard_zoom(stepped_zoom(view.camera.zoom, step), cx);
    }

    /// Glides the view to the board centre, at 100 %.
    pub(super) fn glide_to_board_centre(&mut self, cx: &mut Context<Self>) {
        if let Some(centre) = self.board_centre() {
            self.glide_to(centre, |_| 1., cx);
        }
    }

    /// Glides to the frame asked for before the board was drawn, as soon as
    /// the size of the view is known.
    fn show_awaited_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        if view.canvas_bounds().is_some() {
            if let Some(frame) = view.frame_to_show.take() {
                self.glide_to_frame(frame, cx);
            }
        } else if view.frame_to_show.is_some() {
            window.request_animation_frame();
        }
    }

    /// Glides the view to `frame`, whole and centred, at 100 % at most. A
    /// board just opened waits for its first frame.
    pub(super) fn glide_to_frame(&mut self, frame: CanvasRect, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.pane.whiteboard
            && view.canvas_bounds().is_none()
        {
            view.frame_to_show = Some(frame);
            return cx.notify();
        }
        self.glide_to(frame.centre(), |free| zoom_showing(frame, free, 1.), cx);
    }

    /// Glides the view to `element` when a part of it is out of the free
    /// part of the view, at the same zoom unless it doesn't fit.
    pub(super) fn glide_to_hidden_element(&mut self, element: ElementId, cx: &mut Context<Self>) {
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let zoom = view.camera.zoom;
        let frame = self
            .workspace
            .whiteboard(view.id)
            .and_then(|board| board.bounds_of(element));
        let (Some(frame), Some(bounds)) = (frame, view.canvas_bounds()) else {
            return;
        };
        let free_area = self.whiteboard_free_area(bounds.size);
        let corners = [frame.origin, frame.opposite_corner()];
        let is_shown = corners
            .into_iter()
            .all(|corner| free_area.contains(&view.camera.to_view(corner)));
        if !is_shown {
            self.glide_to(frame.centre(), |free| zoom_showing(frame, free, zoom), cx);
        }
    }

    /// Glides the view to the element of a page just opened in the side
    /// panel: in the middle of what the panel leaves free. The zoom
    /// stays as it is, unless the page is too big for that part.
    pub(super) fn glide_to_opened_page(&mut self, element: ElementId, cx: &mut Context<Self>) {
        // The panel has the keyboard, the board is in the other pane.
        self.with_pane(false, |editor| {
            let Some(view) = &editor.pane.whiteboard else {
                return;
            };
            let zoom = view.camera.zoom;
            let frame = editor
                .workspace
                .whiteboard(view.id)
                .and_then(|board| board.bounds_of(element));
            if let Some(frame) = frame {
                editor.glide_to(frame.centre(), |free| zoom_showing(frame, free, zoom), cx);
            }
        });
    }

    /// The framing that puts `target` in the middle of the free part of a
    /// view of `view_size`, at the zoom `zoom_for` gives for the size of
    /// that part, and the middle it uses (from the view's corner).
    fn framing_for(
        &self,
        view_size: Size<Pixels>,
        target: CanvasPoint,
        zoom_for: impl FnOnce(CanvasSize) -> f32,
    ) -> (Camera, Point<Pixels>) {
        let free_area = self.whiteboard_free_area(view_size);
        let focus = free_area.center();
        let free = CanvasSize::new(
            f32::from(free_area.size.width),
            f32::from(free_area.size.height),
        );
        (Camera::centred_on(target, zoom_for(free), focus), focus)
    }

    /// The framing a board ends with when it shows `frame` whole (what
    /// `glide_to_frame` goes to), for a view of `view_size`, and its middle.
    pub(super) fn framing_of_frame(
        &self,
        view_size: Size<Pixels>,
        frame: CanvasRect,
    ) -> (Camera, Point<Pixels>) {
        self.framing_for(view_size, frame.centre(), |free| {
            zoom_showing(frame, free, 1.)
        })
    }

    /// Glides the view until `target` is in the middle of its free part, at
    /// the zoom `zoom_for` gives for the size of that part, in pixels.
    fn glide_to(
        &mut self,
        target: CanvasPoint,
        zoom_for: impl FnOnce(CanvasSize) -> f32,
        cx: &mut Context<Self>,
    ) {
        let Some(view_size) = self
            .pane
            .whiteboard
            .as_ref()
            .and_then(|view| view.canvas_bounds())
            .map(|bounds| bounds.size)
        else {
            return;
        };
        let (to, focus) = self.framing_for(view_size, target, zoom_for);
        // Reduced motion opens the board without the growing frame.
        let reduce_motion = cx.reduce_motion();
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let opening = view
            .opening
            .take()
            .filter(|_| !reduce_motion)
            .zip(view.canvas_bounds())
            .map(|(start, full)| ActiveOpening::new(start, full));
        view.zoom_menu.glide = Some(CameraGlide {
            from: view.camera,
            to,
            focus,
            started: None,
            opening,
        });
        cx.notify();
    }

    /// Moves a glide on by one frame, and asks for the next one until it
    /// arrives.
    pub(super) fn advance_whiteboard_glide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_awaited_frame(window, cx);
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let Some(glide) = &mut view.zoom_menu.glide else {
            return;
        };
        let now = Instant::now();
        let started = *glide.started.get_or_insert(now);
        let millis = if glide.opening.is_some() {
            theme::WHITEBOARD_OPENING_MILLIS
        } else {
            theme::WHITEBOARD_CENTRE_GLIDE_MILLIS
        };
        let duration = Duration::from_millis(millis);
        let progress =
            now.saturating_duration_since(started).as_secs_f32() / duration.as_secs_f32();
        view.camera = glide.camera_at(progress);
        let mut is_closing = false;
        if let Some(opening) = &mut glide.opening {
            is_closing = opening.reversed;
            let share = if is_closing { 1. - progress } else { progress };
            opening.progress = share.clamp(0., 1.);
            let (container, camera) = opening_at(
                &opening.start,
                glide.to,
                glide.focus,
                opening.full,
                ease_out(share),
            );
            opening.container = container;
            view.camera = camera;
        }
        if progress < 1. {
            window.request_animation_frame();
        } else if is_closing {
            // The board stays as small as the page card for one more frame:
            // the next one shows the page under the preview that takes over.
            if let Some(coming_back) = &mut self.preview_return {
                coming_back.is_ready = true;
            }
            window.request_animation_frame();
        } else {
            view.zoom_menu.glide = None;
        }
    }

    /// Follows the mouse while the slider's knob is held; `false` when it
    /// isn't, so the move goes on to the rest of the window.
    pub(super) fn drag_zoom_slider(
        &mut self,
        mouse: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(view) = &self.pane.whiteboard else {
            return false;
        };
        if !view.zoom_menu.slider_is_held {
            return false;
        }
        self.set_zoom_from_slider(mouse, cx);
        true
    }

    /// Lets go of the slider's knob.
    pub(super) fn release_zoom_slider(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.pane.whiteboard
            && view.zoom_menu.slider_is_held
        {
            view.zoom_menu.slider_is_held = false;
            cx.notify();
        }
    }

    /// Sets the zoom to the slider's value under `mouse`.
    fn set_zoom_from_slider(&mut self, mouse: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(slider) = self
            .pane
            .whiteboard
            .as_ref()
            .and_then(|view| view.zoom_menu.slider_bounds.get())
        else {
            return;
        };
        let share = f32::from(mouse.x - slider.left()) / f32::from(slider.size.width);
        self.set_whiteboard_zoom(zoom_at_slider_share(share), cx);
    }

    // --- Drawing ----------------------------------------------------------------

    /// The zoom menu, in the board's bottom-right corner: the zoom alone,
    /// or, with the pointer on it, the button back to the centre, the
    /// slider and the zoom.
    pub(super) fn render_zoom_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.pane.whiteboard.as_ref()?;
        let zoom = view.camera.zoom;
        let is_open = view.zoom_menu.is_open();
        let menu = div()
            .id("whiteboard-zoom-menu")
            .debug_selector(|| "whiteboard-zoom-menu".to_string())
            .absolute()
            .bottom(px(20.))
            .right(px(20.))
            .flex()
            .items_center()
            .gap(px(4.))
            .p(px(4.))
            .rounded(px(12.))
            .bg(theme::palette(cx).surface)
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            .text_size(px(13.))
            .text_color(theme::palette(cx).text)
            // The canvas under it never hears these presses.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(|editor, hovered: &bool, _, cx| {
                if let Some(view) = &mut editor.pane.whiteboard {
                    view.zoom_menu.is_hovered = *hovered;
                    cx.notify();
                }
            }))
            .when(is_open, |menu| {
                menu.child(self.render_back_to_centre_button(cx))
                    .child(self.render_zoom_slider(zoom, cx))
            })
            .child(
                div()
                    .id("whiteboard-zoom-reset")
                    .debug_selector(|| "whiteboard-zoom-reset".to_string())
                    .h(px(28.))
                    .min_w(px(48.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor(CursorStyle::PointingHand)
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .tooltip(tooltip::for_command(Box::new(super::ZoomBoardToFullSize)))
                    .child(zoom_label(zoom))
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.set_whiteboard_zoom(1., cx);
                    })),
            );
        Some(menu.into_any_element())
    }

    /// The button that glides back to the board centre.
    fn render_back_to_centre_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("whiteboard-back-to-centre")
            .debug_selector(|| "whiteboard-back-to-centre".to_string())
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .tooltip(tooltip::plain("Back to the board centre"))
            .child(
                gpui::svg()
                    .path("icons/locate-fixed.svg")
                    .size(px(16.))
                    .text_color(theme::palette(cx).text),
            )
            .on_click(cx.listener(|editor, _, _, cx| editor.glide_to_board_centre(cx)))
    }

    /// The zoom's slider: a track, filled up to the knob.
    fn render_zoom_slider(&self, zoom: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let slider_bounds = self
            .pane
            .whiteboard
            .as_ref()
            .map(|view| view.zoom_menu.slider_bounds.clone())
            .unwrap_or_default();
        let share = slider_share(zoom);
        let width = theme::WHITEBOARD_ZOOM_SLIDER_WIDTH;
        let knob = theme::WHITEBOARD_ZOOM_KNOB_SIZE;
        div()
            .id("whiteboard-zoom-slider")
            .debug_selector(|| "whiteboard-zoom-slider".to_string())
            .relative()
            .w(px(width))
            .h(px(28.))
            .mx(px(4.))
            .cursor(CursorStyle::PointingHand)
            .child(
                canvas(
                    move |bounds, _, _| slider_bounds.set(Some(bounds)),
                    move |bounds, _, window, cx| {
                        let track_top =
                            bounds.center().y - px(theme::WHITEBOARD_ZOOM_TRACK_HEIGHT / 2.);
                        let track = |left: Pixels, track_width: Pixels| {
                            Bounds::new(
                                point(left, track_top),
                                size(track_width, px(theme::WHITEBOARD_ZOOM_TRACK_HEIGHT)),
                            )
                        };
                        let radius = px(theme::WHITEBOARD_ZOOM_TRACK_HEIGHT / 2.);
                        window.paint_quad(
                            fill(
                                track(bounds.left(), bounds.size.width),
                                theme::palette(cx).stroke,
                            )
                            .corner_radii(radius),
                        );
                        window.paint_quad(
                            fill(
                                track(bounds.left(), bounds.size.width * share),
                                theme::palette(cx).accent,
                            )
                            .corner_radii(radius),
                        );
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top(px((28. - knob) / 2.))
                    .left(px(width * share - knob / 2.))
                    .size(px(knob))
                    .rounded_full()
                    .bg(theme::palette(cx).surface)
                    .border_1()
                    .border_color(theme::palette(cx).stroke_strong),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|editor, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(view) = &mut editor.pane.whiteboard {
                        view.zoom_menu.slider_is_held = true;
                    }
                    editor.set_zoom_from_slider(event.position, cx);
                }),
            )
    }
}

/// The small cross marking the board centre at `centre`, the same size on
/// screen whatever the zoom.
pub(super) fn board_centre_cross(camera: Camera, centre: CanvasPoint) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let middle = bounds.origin + camera.to_view(centre);
            let half = px(theme::WHITEBOARD_CENTRE_CROSS_SIZE / 2.);
            let thickness = px(1.);
            let color = theme::palette(cx).whiteboard_centre_cross();
            window.paint_quad(fill(
                Bounds::new(
                    point(middle.x - half, middle.y - thickness / 2.),
                    size(half * 2., thickness),
                ),
                color,
            ));
            window.paint_quad(fill(
                Bounds::new(
                    point(middle.x - thickness / 2., middle.y - half),
                    size(thickness, half * 2.),
                ),
                color,
            ));
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::{click, is_drawn};

    #[test]
    fn the_slider_spans_the_zoom_range() {
        let (closest, farthest) = theme::WHITEBOARD_ZOOM_RANGE;
        assert_eq!(slider_share(closest), 0.);
        assert_eq!(slider_share(farthest), 1.);
        assert!((zoom_at_slider_share(0.) - closest).abs() < 1e-5);
        assert!((zoom_at_slider_share(1.) - farthest).abs() < 1e-4);
    }

    #[test]
    fn the_slider_gives_back_the_zoom_it_shows() {
        for zoom in [0.1, 0.25, 0.5, 2., 3.5] {
            let back = zoom_at_slider_share(slider_share(zoom));
            assert!(
                (back - zoom).abs() / zoom < 1e-4,
                "{zoom} came back as {back}"
            );
        }
    }

    #[test]
    fn the_slider_snaps_to_full_size() {
        let full_size = slider_share(1.);
        assert_eq!(zoom_at_slider_share(full_size + 0.02), 1.);
        assert_eq!(zoom_at_slider_share(full_size - 0.02), 1.);
        assert_ne!(zoom_at_slider_share(full_size + 0.1), 1.);
    }

    #[test]
    fn the_zoom_is_written_as_a_whole_percentage() {
        assert_eq!(zoom_label(1.), "100%");
        assert_eq!(zoom_label(0.123), "12%");
        assert_eq!(zoom_label(2.5), "250%");
    }

    #[test]
    fn the_keys_zoom_through_the_steps_and_stop_at_the_ends() {
        assert_eq!(stepped_zoom(1., ZoomStep::In), 1.5);
        assert_eq!(stepped_zoom(1., ZoomStep::Out), 0.75);
        // Between two steps, after a pinch: the next one, not past it.
        assert_eq!(stepped_zoom(1.2, ZoomStep::In), 1.5);
        assert_eq!(stepped_zoom(1.2, ZoomStep::Out), 1.);
        // A hair off a step counts as on it.
        assert_eq!(stepped_zoom(0.9999, ZoomStep::In), 1.5);
        let (closest, farthest) = theme::WHITEBOARD_ZOOM_RANGE;
        assert_eq!(stepped_zoom(farthest, ZoomStep::In), farthest);
        assert_eq!(stepped_zoom(closest, ZoomStep::Out), closest);
    }

    #[test]
    fn the_steps_stay_in_the_zoom_range_and_include_full_size() {
        let steps = theme::WHITEBOARD_ZOOM_STEPS;
        let (closest, farthest) = theme::WHITEBOARD_ZOOM_RANGE;
        assert_eq!((steps[0], steps[steps.len() - 1]), (closest, farthest));
        assert!(steps.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(steps.contains(&1.));
    }

    #[test]
    fn a_glide_goes_from_one_framing_to_the_other() {
        let focus = point(px(500.), px(300.));
        let glide = CameraGlide {
            from: Camera::centred_on(CanvasPoint::new(-2000., 900.), 0.25, focus),
            to: Camera::centred_on(CanvasPoint::new(120., 40.), 1., focus),
            focus,
            started: None,
            opening: None,
        };
        assert_eq!(glide.camera_at(0.), glide.from);
        let arrived = glide.camera_at(1.);
        assert!((arrived.zoom - 1.).abs() < 1e-5);
        let shown = arrived.canvas_point_at(focus);
        assert!((shown.x - 120.).abs() < 1e-2 && (shown.y - 40.).abs() < 1e-2);
        // Halfway in time, the zoom is past its geometric middle (the glide
        // settles gently), and never outside the two.
        let halfway = glide.camera_at(0.5).zoom;
        assert!(halfway > 0.5 && halfway < 1.);
    }

    /// Opens the board "Cities": two cards side by side near the origin,
    /// and one far away.
    fn open_cities(
        cx: &mut TestAppContext,
    ) -> (gpui::Entity<Editor>, &mut gpui::VisualTestContext) {
        use atelier_core::{Caret, DocumentKind, Workspace};
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let board = workspace.create_whiteboard("Cities");
        for (title, x, y) in [
            ("Kyoto", 0., 0.),
            ("Osaka", 300., 0.),
            ("Reykjavik", 40_000., 9_000.),
        ] {
            workspace
                .create_on_whiteboard(board, DocumentKind::Page, title, CanvasPoint::new(x, y))
                .unwrap();
        }
        let (editor, cx) =
            crate::editor::test_support::open_editor_on(cx, workspace, notes, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_document(board, cx));
        cx.run_until_parked();
        (editor, cx)
    }

    #[gpui::test]
    fn a_click_on_the_zoom_sets_it_back_to_full_size(cx: &mut TestAppContext) {
        let (editor, cx) = open_cities(cx);
        editor.update(cx, |editor, cx| editor.set_whiteboard_zoom(0.4, cx));
        assert!(is_drawn("whiteboard-zoom-menu", cx));
        assert!(
            !is_drawn("whiteboard-zoom-slider", cx),
            "the slider waits for the pointer"
        );
        click("whiteboard-zoom-reset", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.whiteboard.as_ref().unwrap().camera.zoom, 1.);
        });
    }

    fn zoom(editor: &gpui::Entity<Editor>, cx: &mut gpui::VisualTestContext) -> f32 {
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            editor.pane.whiteboard.as_ref().unwrap().camera.zoom
        })
    }

    #[gpui::test]
    fn plus_and_minus_zoom_by_steps_around_the_middle(cx: &mut TestAppContext) {
        let haptics = crate::haptics::HapticRecorder::install(cx);
        let (editor, cx) = open_cities(cx);
        let middle_point = |editor: &gpui::Entity<Editor>, cx: &mut gpui::VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                let view = editor.pane.whiteboard.as_ref().unwrap();
                let size = view.canvas_bounds().unwrap().size;
                let middle = editor.whiteboard_free_area(size).center();
                view.camera.canvas_point_at(middle)
            })
        };
        let before = middle_point(&editor, cx);
        // `+` as a US or French keyboard types it: Shift and the `=` key.
        cx.simulate_keystrokes("shift-=->+");
        assert_eq!(zoom(&editor, cx), 1.5);
        // As a German keyboard types it: a key of its own.
        cx.simulate_keystrokes("+");
        assert_eq!(zoom(&editor, cx), 2.);
        cx.simulate_keystrokes("- - -");
        assert_eq!(zoom(&editor, cx), 0.75);
        let after = middle_point(&editor, cx);
        assert!((after.x - before.x).abs() < 1e-2 && (after.y - before.y).abs() < 1e-2);
        cx.simulate_keystrokes("0");
        assert_eq!(zoom(&editor, cx), 1.);
        assert!(haptics.played().is_empty(), "the keys zoom without a click");
    }

    #[gpui::test]
    fn the_zoom_keys_follow_a_french_keyboard(cx: &mut TestAppContext) {
        let (editor, cx) = open_cities(cx);
        cx.update(|_, cx| {
            crate::commands::bind_keys_for(
                &crate::commands::french_azerty(gpui::OperatingSystem::Mac),
                cx,
            )
        });
        cx.simulate_keystrokes("shift-=->+");
        assert_eq!(zoom(&editor, cx), 1.5);
        cx.simulate_keystrokes("-");
        assert_eq!(zoom(&editor, cx), 1.);
        cx.simulate_keystrokes("- -");
        assert_eq!(zoom(&editor, cx), 0.5);
        // 0 is typed on the `à` key, without Shift.
        cx.simulate_keystrokes("à");
        assert_eq!(zoom(&editor, cx), 1.);
    }

    #[gpui::test]
    fn the_zoom_keys_type_in_a_field(cx: &mut TestAppContext) {
        let (editor, cx) = open_cities(cx);
        editor.update(cx, |editor, cx| editor.start_renaming_whiteboard(cx));
        cx.simulate_input("-+0");
        assert_eq!(zoom(&editor, cx), 1.);
        let title = editor.read_with(cx, |editor, _| {
            editor.whiteboard_field().unwrap().text().to_string()
        });
        assert!(title.ends_with("-+0"), "{title}");
    }

    #[gpui::test]
    fn going_back_to_the_centre_shows_the_busiest_cards_at_full_size(cx: &mut TestAppContext) {
        let (editor, cx) = open_cities(cx);
        editor.update(cx, |editor, cx| {
            editor.set_whiteboard_zoom(0.2, cx);
            editor.glide_to_board_centre(cx);
        });
        // Play the glide to its end.
        cx.run_until_parked();
        editor.update(cx, |editor, _| {
            let glide = editor
                .pane
                .whiteboard
                .as_mut()
                .unwrap()
                .zoom_menu
                .glide
                .take();
            if let Some(glide) = glide {
                editor.pane.whiteboard.as_mut().unwrap().camera = glide.camera_at(1.);
            }
        });
        editor.read_with(cx, |editor, _| {
            let view = editor.pane.whiteboard.as_ref().unwrap();
            let size = view.canvas_bounds().unwrap().size;
            let shown = view
                .camera
                .canvas_point_at(editor.whiteboard_free_area(size).center());
            // Between Kyoto and Osaka, not out towards Reykjavik.
            let centre = editor.board_centre().unwrap();
            assert!(centre.x < 1000., "{centre:?}");
            assert!((shown.x - centre.x).abs() < 0.5 && (shown.y - centre.y).abs() < 0.5);
            assert_eq!(view.camera.zoom, 1.);
        });
    }
}
