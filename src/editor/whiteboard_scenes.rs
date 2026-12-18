//! The scenes of a whiteboard (ADR 0067): named groups of elements one can
//! go back to.
//!
//! - "Create a scene" in the selection's menu names what is selected. A
//!   scene shows nowhere on the board: it only appears in the list.
//! - The list shows while the pointer is on the button above the zoom menu,
//!   or on the list itself; a click on the button keeps it open. Pointing
//!   at a scene outlines it on the board (see `whiteboard_marks`), a click
//!   glides the view to its elements, wherever they were moved since. The
//!   pencil renames it, the cross removes it (never its elements).
//! - A page links to a scene from its `@` menu (ADR 0069): the link opens the
//!   board and glides to it.
//! - The core keeps the scenes up to date when elements go (see
//!   `Whiteboard::remove`).

use atelier_core::{DocumentId, SceneId, Whiteboard};
use gpui::{AnyElement, Context, CursorStyle, MouseButton, div, prelude::*, px, svg};

use super::Editor;
use super::text_field::TextField;
use super::tooltip;
use super::whiteboard_tools::BoardPopover;
use super::whiteboard_view::WhiteboardView;
use crate::theme;

impl Editor {
    /// "Create a scene": the selection becomes the last scene of the list,
    /// which opens with its name ready to type.
    pub(super) fn create_board_scene(&mut self, cx: &mut Context<Self>) {
        let Some((board, selected)) = self.editable_board_selection() else {
            return;
        };
        self.start_whiteboard_undo_step(board);
        let scene = self
            .workspace
            .edit_whiteboard(board, |board| board.create_scene(&selected))
            .flatten();
        if let Some(view) = &mut self.pane.whiteboard {
            view.popover = Some(BoardPopover::Scenes);
        }
        if let Some(scene) = scene {
            self.start_renaming_scene(scene, cx);
        }
        cx.notify();
    }

    /// Turns a scene's name into a field.
    fn start_renaming_scene(&mut self, scene: SceneId, cx: &mut Context<Self>) {
        self.finish_renaming_scene(cx);
        if self.is_read_only() {
            return;
        }
        let Some(view) = &mut self.pane.whiteboard else {
            return;
        };
        let name = self
            .workspace
            .whiteboard(view.id)
            .and_then(|board| board.scene(scene))
            .map(|scene| scene.name.clone());
        view.scene_name = name.map(|name| (scene, TextField::all_selected(name)));
        cx.notify();
    }

    /// Saves the typed name. Returns `false` when no scene was renamed.
    pub(super) fn finish_renaming_scene(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(view) = &mut self.pane.whiteboard else {
            return false;
        };
        let Some((scene, field)) = view.scene_name.take() else {
            return false;
        };
        let board = view.id;
        let name = field.text().trim().to_string();
        cx.notify();
        let is_unchanged = self
            .workspace
            .whiteboard(board)
            .and_then(|board| board.scene(scene))
            .is_none_or(|scene| scene.name == name);
        if !is_unchanged && !name.is_empty() {
            self.start_whiteboard_undo_step(board);
            self.workspace
                .edit_whiteboard(board, |board| board.rename_scene(scene, &name));
        }
        true
    }

    /// Glides the view to a scene's elements.
    fn focus_scene(&mut self, scene: SceneId, cx: &mut Context<Self>) {
        self.finish_renaming_scene(cx);
        let bounds = self.pane.whiteboard.as_ref().and_then(|view| {
            let board = self.workspace.whiteboard(view.id)?;
            board.bounds_of_all(&board.scene(scene)?.elements)
        });
        if let Some(bounds) = bounds {
            self.glide_to_frame(bounds, cx);
        }
    }

    /// A click on a link to a scene, in a page: opens its board and glides
    /// to it.
    pub(super) fn follow_scene_link(
        &mut self,
        whiteboard: DocumentId,
        scene: SceneId,
        in_new_tab: bool,
        cx: &mut Context<Self>,
    ) {
        self.follow_link(whiteboard, in_new_tab, cx);
        // A tab opened behind leaves this page shown.
        if self.pane.whiteboard.as_ref().map(|view| view.id) != Some(whiteboard) {
            return;
        }
        let still_exists = self
            .workspace
            .whiteboard(whiteboard)
            .is_some_and(|board| board.scene(scene).is_some());
        if still_exists {
            self.focus_scene(scene, cx);
        } else {
            self.show_notice("This scene was removed from its whiteboard.");
        }
    }

    /// Removes a scene from the list; its elements stay.
    fn remove_board_scene(&mut self, scene: SceneId, cx: &mut Context<Self>) {
        self.finish_renaming_scene(cx);
        let Some(board) = self.pane.whiteboard.as_ref().map(|view| view.id) else {
            return;
        };
        self.start_whiteboard_undo_step(board);
        self.workspace
            .edit_whiteboard(board, |board| board.remove_scene(scene));
        cx.notify();
    }

    // --- Drawing --------------------------------------------------------------------

    /// The scenes' button, above the zoom menu in the bottom-right corner,
    /// and its list when open.
    pub(super) fn render_scenes_button(
        &self,
        board: &Whiteboard,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // A name being typed keeps the list where it is.
        let is_open = view.popover == Some(BoardPopover::Scenes)
            || view.scenes_are_hovered
            || view.scene_name.is_some();
        let button = div()
            .id("whiteboard-scenes")
            .debug_selector(|| "whiteboard-scenes".to_string())
            .size(px(38.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.))
            .bg(theme::palette(cx).surface)
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            .cursor(CursorStyle::PointingHand)
            .tooltip(tooltip::plain("Scenes"))
            .child(
                svg()
                    .path("icons/scenes.svg")
                    .size(px(theme::BOARD_TOOL_ICON_SIZE))
                    .text_color(if is_open {
                        theme::palette(cx).accent
                    } else {
                        theme::palette(cx).text
                    }),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.finish_renaming_scene(cx);
                editor.toggle_board_popover(BoardPopover::Scenes, cx);
            }));
        Some(
            div()
                .id("whiteboard-scenes-corner")
                .occlude()
                .absolute()
                .bottom(px(66.))
                .right(px(20.))
                .flex()
                .flex_col()
                .items_end()
                .on_hover(cx.listener(|editor, hovered: &bool, _, cx| {
                    if let Some(view) = &mut editor.pane.whiteboard {
                        view.scenes_are_hovered = *hovered;
                        cx.notify();
                    }
                }))
                // The gap is part of the list's box, so that the pointer
                // goes from the button to the list without closing it.
                .children(is_open.then(|| {
                    div()
                        .pb(px(8.))
                        .child(self.render_scene_list(board, view, cx))
                }))
                .child(button)
                .into_any_element(),
        )
    }

    /// The list of scenes.
    fn render_scene_list(
        &self,
        board: &Whiteboard,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let read_only = self.is_read_only();
        let lines =
            board.scenes.iter().enumerate().map(|(index, scene)| {
                let scene_id = scene.id;
                let line = div()
                    .id(("whiteboard-scene", index))
                    .debug_selector(move || format!("whiteboard-scene-{index}"))
                    .h(px(32.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .rounded(px(6.));
                let field = view
                    .scene_name
                    .as_ref()
                    .filter(|(renamed, _)| *renamed == scene_id)
                    .map(|(_, field)| field);
                if let Some(field) = field {
                    let room = div().flex().items_center().flex_1();
                    return line
                        .child(field.render(room, "Scene", cx))
                        .into_any_element();
                }
                let small_button = |name: &'static str, icon: &'static str, hint: &'static str| {
                    div()
                        .id((name, index))
                        .debug_selector(move || format!("{name}-{index}"))
                        .flex_none()
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .hover(|style| style.bg(theme::palette(cx).stroke))
                        .tooltip(tooltip::plain(hint))
                        .child(
                            svg()
                                .path(icon)
                                .size(px(13.))
                                .text_color(theme::palette(cx).text_muted),
                        )
                };
                line.cursor(CursorStyle::PointingHand)
                    .on_hover(cx.listener(move |editor, hovered: &bool, _, cx| {
                        editor.hover_scene(scene_id, *hovered, cx);
                    }))
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(scene.name.clone()),
                    )
                    .when(!read_only, |line| {
                        line.child(
                            small_button("scene-rename", "icons/pencil-line.svg", "Rename")
                                .on_click(cx.listener(move |editor, _, _, cx| {
                                    cx.stop_propagation();
                                    editor.start_renaming_scene(scene_id, cx);
                                })),
                        )
                        .child(
                            small_button("scene-remove", "icons/x.svg", "Remove the scene")
                                .on_click(cx.listener(move |editor, _, _, cx| {
                                    cx.stop_propagation();
                                    editor.remove_board_scene(scene_id, cx);
                                })),
                        )
                    })
                    .on_click(cx.listener(move |editor, _, _, cx| editor.focus_scene(scene_id, cx)))
                    .into_any_element()
            });
        let lines: Vec<AnyElement> = lines.collect();
        let is_empty = lines.is_empty();
        div()
            .id("whiteboard-scene-list")
            .debug_selector(|| "whiteboard-scene-list".to_string())
            .w(px(240.))
            .max_h(px(360.))
            .overflow_y_scroll()
            .p(px(6.))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .bg(theme::palette(cx).surface)
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            .text_size(px(14.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::palette(cx).text_muted)
                    .child("Scenes"),
            )
            .when(is_empty, |list| {
                list.child(
                    div()
                        .px(px(8.))
                        .pb(px(6.))
                        .text_color(theme::palette(cx).text_muted)
                        .child("Select elements, right-click, then “Create a scene”."),
                )
            })
            .children(lines)
            .into_any_element()
    }
}
