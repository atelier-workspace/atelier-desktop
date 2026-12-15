//! Resizing the side panel (ADR 0048, step 3): its left edge is dragged
//! in steps of the background's dot grid, with a haptic tick at each step.
//! Its width is kept in this device's preferences, for the whole app: no
//! workspace holds it.
//!
//! Until the edge is dragged, the panel covers half of the page. It never
//! gets narrower than [`theme::PANEL_MIN_WIDTH`], and always leaves
//! [`theme::PANEL_MIN_PAGE_SHOWN`] of the page to its left.
//!
//! While the edge is held, the panel's cover image keeps its width and
//! fades under a strong blur: placing it again at each step would make it
//! jump. Once the edge is let go, the sharp image, placed at the new
//! width, fades back in. The resize cursor stays over the whole window
//! until then.

use std::time::{Duration, Instant};

use gpui::{
    Context, CursorStyle, Div, MouseButton, Pixels, Stateful, Window, canvas, div, prelude::*, px,
};

use super::Editor;
use super::motion::{ease_in_out, ease_out};
use crate::haptics::{self, HapticFeedback};
use crate::preferences::DevicePreferences;
use crate::theme;

/// The side panel's edge being dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PanelResize {
    /// The width at the last step, to tick when the next one is reached.
    width: Pixels,
    /// The width of the panel's cover frame when the edge was pressed:
    /// the cover image keeps it until the edge is let go.
    cover_frame_width: Pixels,
    /// When the edge was pressed, for the veil's fade.
    start: Instant,
    /// The veil's opacity when the edge was pressed (a veil still clearing
    /// from the last resize starts from there).
    veil_from: f32,
}

/// The side panel's cover clearing up after a resize: the veil fades out
/// from `from_opacity`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CoverUnveil {
    start: Instant,
    from_opacity: f32,
}

/// How long the veil takes to cover the panel's cover once its edge is
/// pressed.
const COVER_VEIL_IN: Duration = Duration::from_millis(180);
/// How long the sharp cover takes to come back once the edge is let go.
const COVER_VEIL_OUT: Duration = Duration::from_millis(280);

/// How far along `duration` a fade started at `start` is, from 0 to 1.
fn fade_progress(start: Instant, duration: Duration) -> f32 {
    (start.elapsed().as_secs_f32() / duration.as_secs_f32()).min(1.)
}

/// The side panel's width when its left edge is at `edge_x` (window
/// pixels) over a page from `page_left` to `page_right`: the edge snaps to
/// the nearest line of the dot grid, then the width stays within its
/// limits.
pub(super) fn panel_width_for_edge(edge_x: f32, page_left: f32, page_right: f32) -> f32 {
    let grid_line = theme::PAGE_INSET
        + ((edge_x - theme::PAGE_INSET) / theme::DOT_PITCH).round() * theme::DOT_PITCH;
    clamp_panel_width(page_right - grid_line, page_right - page_left)
}

/// `width` within the panel's limits on a page `page_width` wide. The
/// page left in view wins over the panel's own minimum on a narrow window.
fn clamp_panel_width(width: f32, page_width: f32) -> f32 {
    let widest = (page_width - theme::PANEL_MIN_PAGE_SHOWN).max(0.);
    width.max(theme::PANEL_MIN_WIDTH).min(widest)
}

impl Editor {
    /// The side panel's width in this frame: as dragged, or half of the
    /// page, within its limits.
    pub(super) fn panel_width_now(&self) -> Pixels {
        self.panel_width_in(self.page_area_bounds.get().size.width)
    }

    /// The side panel's width over a page `page_width` wide.
    pub(super) fn panel_width_in(&self, page_width: Pixels) -> Pixels {
        let page_width = f32::from(page_width);
        let chosen = self
            .panel_width
            .map_or(page_width * theme::PANEL_WIDTH_SHARE, f32::from);
        px(clamp_panel_width(chosen, page_width))
    }

    /// Takes the width this device's preferences keep for the side panel.
    pub(super) fn use_saved_panel_width(&mut self, preferences: &DevicePreferences) {
        self.panel_width = preferences.side_panel_width.map(|width| px(width as f32));
    }

    /// The width of the side panel's cover frame at the last frame.
    fn panel_cover_frame_width(&self) -> Pixels {
        if self.panel_in_place {
            self.pane.cover_frame_width.get()
        } else {
            self.parked_pane
                .as_ref()
                .map_or(Pixels::ZERO, |panel| panel.cover_frame_width.get())
        }
    }

    /// The width the side panel's cover image keeps while the panel is
    /// resized; `None` when it follows its frame (no resize, or another
    /// pane drawn).
    pub(super) fn frozen_panel_cover_width(&self) -> Option<Pixels> {
        let resize = self.panel_resize.as_ref()?;
        (self.draws_the_panel() && resize.cover_frame_width > Pixels::ZERO)
            .then_some(resize.cover_frame_width)
    }

    /// The opacity of the veil over the side panel's cover in this frame:
    /// rising while the edge is held, falling once it is let go, 0 when
    /// another pane is drawn. Asks for the next frame while it moves.
    pub(super) fn panel_cover_veil_opacity(
        &mut self,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> f32 {
        if !self.draws_the_panel() {
            return 0.;
        }
        let reduce_motion = cx.reduce_motion();
        if let Some(resize) = &self.panel_resize {
            if reduce_motion {
                return 1.;
            }
            let progress = fade_progress(resize.start, COVER_VEIL_IN);
            if progress < 1. {
                window.request_animation_frame();
            }
            return resize.veil_from + (1. - resize.veil_from) * ease_out(progress);
        }
        let Some(unveil) = self.panel_cover_unveil else {
            return 0.;
        };
        let progress = fade_progress(unveil.start, COVER_VEIL_OUT);
        if progress >= 1. {
            self.panel_cover_unveil = None;
            return 0.;
        }
        window.request_animation_frame();
        unveil.from_opacity * (1. - ease_in_out(progress))
    }

    /// The veil's opacity right now, without moving anything: where a new
    /// fade starts from.
    fn current_veil_opacity(&self, reduce_motion: bool) -> f32 {
        if let Some(resize) = &self.panel_resize {
            if reduce_motion {
                return 1.;
            }
            let progress = fade_progress(resize.start, COVER_VEIL_IN);
            return resize.veil_from + (1. - resize.veil_from) * ease_out(progress);
        }
        self.panel_cover_unveil.map_or(0., |unveil| {
            let progress = fade_progress(unveil.start, COVER_VEIL_OUT);
            unveil.from_opacity * (1. - ease_in_out(progress))
        })
    }

    /// While the edge is held: the resize cursor over the whole window, so
    /// it stays when the pointer leaves the thin strip it was pressed on.
    pub(super) fn render_panel_resize_cursor(&self) -> Option<impl IntoElement> {
        self.panel_resize.is_some().then(|| {
            div()
                .debug_selector(|| "panel-resize-cursor".to_string())
                .absolute()
                .size_full()
                .child(
                    canvas(
                        |_, _, _| {},
                        |_, _, window, _| {
                            window.set_window_cursor_style(CursorStyle::ResizeLeftRight);
                        },
                    )
                    .size_full(),
                )
        })
    }

    /// The strip along the panel's left edge: pressing it starts a resize.
    /// On a floating panel, the line it lights stops before the round
    /// corners.
    pub(super) fn render_panel_edge(&self, floats: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let is_dragged = self.panel_resize.is_some();
        let accent = theme::palette(cx).accent;
        let corner = px(if floats {
            theme::BOARD_CAPSULE_RADIUS
        } else {
            0.
        });
        div()
            .id("side-panel-edge")
            .debug_selector(|| "side-panel-edge".to_string())
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-theme::PANEL_EDGE_GRAB_WIDTH / 2.))
            .w(px(theme::PANEL_EDGE_GRAB_WIDTH))
            .cursor(CursorStyle::ResizeLeftRight)
            .group("side-panel-edge")
            // The edge lights up under the pointer, and while dragged.
            .child(
                div()
                    .absolute()
                    .top(corner)
                    .bottom(corner)
                    .left(px(theme::PANEL_EDGE_GRAB_WIDTH / 2. - 1.))
                    .w(px(2.))
                    .when(is_dragged, |line| line.bg(accent))
                    .group_hover("side-panel-edge", |line| line.bg(accent)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|editor, _, _, cx| {
                    cx.stop_propagation();
                    let veil_from = editor.current_veil_opacity(cx.reduce_motion());
                    editor.panel_cover_unveil = None;
                    editor.panel_resize = Some(PanelResize {
                        width: editor.panel_width_now(),
                        cover_frame_width: editor.panel_cover_frame_width(),
                        start: Instant::now(),
                        veil_from,
                    });
                    cx.notify();
                }),
            )
    }

    /// The pointer moved while the edge is held: the panel takes the width
    /// of the nearest grid line, with a tick at each new step. Returns
    /// whether the edge is being dragged.
    pub(super) fn drag_panel_edge(&mut self, mouse_x: Pixels, cx: &mut Context<Self>) -> bool {
        let Some(resize) = self.panel_resize else {
            return false;
        };
        let page = self.page_area_bounds.get();
        let width = px(panel_width_for_edge(
            f32::from(mouse_x),
            f32::from(page.left()),
            f32::from(page.right()),
        ));
        if width != resize.width {
            haptics::perform(HapticFeedback::Alignment, cx);
            self.panel_resize = Some(PanelResize { width, ..resize });
            self.panel_width = Some(width);
            cx.notify();
        }
        true
    }

    /// The edge is let go: the width is kept for the next panels, and
    /// saved in this device's preferences.
    pub(super) fn finish_panel_resize(&mut self, cx: &mut Context<Self>) {
        let reduce_motion = cx.reduce_motion();
        let veil_opacity = self.current_veil_opacity(reduce_motion);
        if self.panel_resize.take().is_none() {
            return;
        }
        // The sharp cover, placed at the new width, comes back.
        self.panel_cover_unveil = (!reduce_motion && veil_opacity > 0.).then(|| CoverUnveil {
            start: Instant::now(),
            from_opacity: veil_opacity,
        });
        cx.notify();
        let (Some(preferences_file), Some(width)) = (&self.preferences_file, self.panel_width)
        else {
            return;
        };
        let preferences = DevicePreferences {
            side_panel_width: Some(f32::from(width).round() as u32),
            ..preferences_file.load()
        };
        if let Err(error) = preferences_file.save(preferences) {
            log::warn!("the side panel's width wasn't saved: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, point};

    use super::*;
    use crate::editor::test_support::{click, open_editor_on};
    use crate::haptics::HapticRecorder;
    use crate::preferences::PreferencesFile;

    #[test]
    fn the_edge_snaps_to_the_dot_grid() {
        // A page from 224 to 1392: grid lines at 8 + 18 × n.
        let width = panel_width_for_edge(700., 224., 1392.);
        let edge = 1392. - width;
        assert_eq!((edge - theme::PAGE_INSET) % theme::DOT_PITCH, 0.);
        assert!((edge - 700.).abs() <= theme::DOT_PITCH / 2.);
    }

    #[test]
    fn the_panel_keeps_its_limits() {
        assert_eq!(
            panel_width_for_edge(1380., 224., 1392.),
            theme::PANEL_MIN_WIDTH
        );
        assert_eq!(
            panel_width_for_edge(0., 224., 1392.),
            1392. - 224. - theme::PANEL_MIN_PAGE_SHOWN
        );
    }

    /// Books, open as a table in a 1400 × 900 window, Dune in the side
    /// panel, without motion.
    fn dune_in_the_panel(
        cx: &mut TestAppContext,
    ) -> (gpui::Entity<Editor>, &mut gpui::VisualTestContext) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        workspace.add_database_row(books, "Dune").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        click("cell-0", cx);
        (editor, cx)
    }

    /// Drags the panel's edge `distance` pixels sideways, then lets go.
    fn drag_edge(distance: f32, cx: &mut gpui::VisualTestContext) {
        let edge = cx.debug_bounds("side-panel-edge").unwrap().center();
        cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
        let to = point(edge.x + px(distance), edge.y);
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn dragging_the_edge_widens_the_panel_in_grid_steps(cx: &mut TestAppContext) {
        let haptics = HapticRecorder::install(cx);
        let (_, cx) = dune_in_the_panel(cx);
        let before = cx.debug_bounds("side-panel").unwrap();
        drag_edge(-100., cx);
        let after = cx.debug_bounds("side-panel").unwrap();
        assert!(after.size.width > before.size.width + px(80.), "{after:?}");
        let edge = f32::from(after.left());
        assert_eq!(
            (edge - theme::PAGE_INSET) % theme::DOT_PITCH,
            0.,
            "on the grid"
        );
        assert_eq!(haptics.played(), vec![HapticFeedback::Alignment]);
    }

    /// Like [`dune_in_the_panel`], with an image cover on Dune, placed in
    /// its frame, and its veil copy made.
    fn dune_with_a_cover_in_the_panel(
        cx: &mut TestAppContext,
    ) -> (gpui::Entity<Editor>, &mut gpui::VisualTestContext) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let dune = workspace.add_database_row(books, "Dune").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(px(1400.), px(900.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        // The header of a 1000 × 1000 PNG: the core reads its size, the
        // tests never decode it.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1000u32.to_be_bytes());
        png.extend_from_slice(&1000u32.to_be_bytes());
        editor.update(cx, |editor, cx| editor.set_cover_image(dune, png, cx));
        click("cell-0", cx);
        editor.update(cx, |editor, cx| {
            editor.stand_in_for_tiny_copies();
            cx.notify();
        });
        cx.run_until_parked();
        (editor, cx)
    }

    /// The width of the side panel's cover image on screen.
    fn panel_cover_image_width(
        editor: &gpui::Entity<Editor>,
        cx: &mut gpui::VisualTestContext,
    ) -> Pixels {
        editor.read_with(cx, |editor, _| {
            let panel = if editor.panel_in_place {
                &editor.pane
            } else {
                editor.parked_pane.as_ref().expect("the panel is open")
            };
            panel
                .cover_image_bounds
                .get()
                .expect("the cover is drawn")
                .size
                .width
        })
    }

    #[gpui::test]
    fn the_panel_cover_waits_under_a_veil_until_the_edge_is_let_go(cx: &mut TestAppContext) {
        let (editor, cx) = dune_with_a_cover_in_the_panel(cx);
        let width_before = panel_cover_image_width(&editor, cx);
        let edge = cx.debug_bounds("side-panel-edge").unwrap().center();
        cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
        // Far from the thin edge, the pointer keeps the resize cursor.
        let to = point(edge.x - px(200.), edge.y);
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("panel-resize-cursor").is_some());
        assert!(cx.debug_bounds("panel-cover-veil").is_some());
        assert_eq!(panel_cover_image_width(&editor, cx), width_before);

        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("panel-resize-cursor").is_none());
        assert!(cx.debug_bounds("panel-cover-veil").is_none());
        assert!(panel_cover_image_width(&editor, cx) > width_before + px(150.));
    }

    #[gpui::test]
    fn the_cover_buttons_stay_hidden_while_the_edge_is_held(cx: &mut TestAppContext) {
        let (_, cx) = dune_with_a_cover_in_the_panel(cx);
        assert!(cx.debug_bounds("change-cover").is_some());
        let edge = cx.debug_bounds("side-panel-edge").unwrap().center();
        cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        // The pointer passing over a cover finds no button to show.
        assert!(cx.debug_bounds("change-cover").is_none());
        cx.simulate_mouse_up(edge, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("change-cover").is_some());
    }

    #[gpui::test]
    fn the_sharp_cover_fades_back_in_after_a_resize(cx: &mut TestAppContext) {
        let (editor, cx) = dune_with_a_cover_in_the_panel(cx);
        cx.update(|_, cx| cx.set_reduce_motion(false));
        let edge = cx.debug_bounds("side-panel-edge").unwrap().center();
        cx.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
        let to = point(edge.x - px(100.), edge.y);
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        // The veil has fully risen.
        editor.update(cx, |editor, _| {
            let resize = editor.panel_resize.as_mut().expect("resizing");
            resize.start -= COVER_VEIL_IN;
        });
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("panel-cover-veil").is_some(),
            "still clearing"
        );

        editor.update(cx, |editor, cx| {
            let unveil = editor.panel_cover_unveil.as_mut().expect("clearing");
            assert_eq!(unveil.from_opacity, 1.);
            unveil.start -= COVER_VEIL_OUT;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("panel-cover-veil").is_none());
        editor.read_with(cx, |editor, _| assert!(editor.panel_cover_unveil.is_none()));
    }

    #[gpui::test]
    fn the_width_is_saved_and_used_by_the_next_panels(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let preferences_path = folder.path().join("preferences.txt");
        let (editor, cx) = dune_in_the_panel(cx);
        editor.update(cx, |editor, _| {
            editor.use_preferences_file(PreferencesFile::at(&preferences_path));
        });
        drag_edge(-100., cx);
        let width = cx.debug_bounds("side-panel").unwrap().size.width;
        let saved = PreferencesFile::at(&preferences_path).load();
        assert_eq!(
            saved.side_panel_width,
            Some(f32::from(width).round() as u32)
        );
        // Closed and opened again: the same width.
        cx.simulate_keystrokes("escape");
        click("cell-0", cx);
        assert_eq!(cx.debug_bounds("side-panel").unwrap().size.width, width);
    }
}
