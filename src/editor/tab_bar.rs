//! Tabs in the window (ADR 0056): changing tab, and the bar drawn above the
//! page.
//!
//! The editor's own fields (its history, its panes) are the shown tab's.
//! Each other tab is a [`ParkedTab`]: just enough to come back to it. The
//! list itself, and what stays true of it, is [`crate::tabs::Tabs`].
//!
//! With a single tab the bar is hidden; it comes out, pushing the page
//! down, while the pointer is at the top of the window.

use std::time::Instant;

use atelier_core::{Caret, DocumentId};
use gpui::{
    AnyElement, Context, CursorStyle, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, SharedString, Window, canvas, div, prelude::*, px,
};

use super::icon_picker::displayed_icon;
use super::motion::Spring;
use super::sidebar_motion::SidebarMode;
use super::table::ui_icon;
use super::{Editor, displayed_title};
use crate::haptics::{self, HapticFeedback};
use crate::navigation::{NavigationHistory, ScrollPlace};
use crate::tabs::Tabs;
use crate::tabs_file::{SavedTabs, TabsFile};
use crate::theme;
use crate::window_frame;

/// A tab that isn't on screen.
pub(super) struct ParkedTab {
    history: NavigationHistory,
    /// Where its page was scrolled, and the cursor in it. `None` for a tab
    /// never shown.
    place: Option<(Option<ScrollPlace>, Caret)>,
    /// Its side panel's page, and whether it was in the centre.
    panel: Option<(DocumentId, bool)>,
    /// Showing the "New tab" page: its history is then a placeholder.
    is_new_tab: bool,
}

/// How far the bar is out, from 0 (hidden) to 1.
pub(super) struct TabBarMotion {
    shown: Spring,
    last_step: Option<Instant>,
}

impl Default for TabBarMotion {
    fn default() -> Self {
        Self {
            shown: Spring::at(0.),
            last_step: None,
        }
    }
}

impl TabBarMotion {
    pub(super) fn amount(&self) -> f32 {
        self.shown.value.clamp(0., 1.)
    }

    /// Moves toward `visible` up to `now`; `true` while another frame is
    /// needed.
    pub(super) fn advance(&mut self, visible: bool, now: Instant) -> bool {
        self.shown.target = if visible { 1. } else { 0. };
        if self.shown.is_at_rest() {
            self.settle();
            return false;
        }
        // A long pause between two frames doesn't become one big jump.
        let elapsed = self
            .last_step
            .map_or(0., |last| (now - last).as_secs_f32().min(1. / 30.));
        self.last_step = Some(now);
        for _ in 0..4 {
            self.shown.step(
                elapsed / 4.,
                theme::TAB_BAR_STIFFNESS,
                theme::TAB_BAR_DAMPING,
            );
        }
        true
    }

    /// Jumps to where it is going.
    pub(super) fn settle(&mut self) {
        self.shown.settle();
        self.last_step = None;
    }
}

/// A tab being dragged to another position.
pub(super) struct TabDrag {
    /// The pressed tab's position.
    origin: usize,
    /// The position it takes if released now.
    target: usize,
    press: Point<Pixels>,
    /// Whether the pointer has moved far enough to be a drag.
    moved: bool,
}

/// The window's tabs. The shown tab's slot is empty: its state is the
/// editor's.
pub(super) type EditorTabs = Tabs<Option<ParkedTab>>;

impl Editor {
    /// Parks the shown tab, lets `change` rearrange the list, then shows
    /// the tab now active.
    fn change_tabs(&mut self, change: impl FnOnce(&mut EditorTabs), cx: &mut Context<Self>) {
        self.close_fields(cx);
        self.close_page_palette(cx);
        self.save_now();
        let panel = self.panel_page().map(|page| (page, self.panel_centred));
        self.drop_parked_pane();
        let place = (!self.on_new_tab).then(|| (self.scroll_place(), self.pane.caret));
        // The history is replaced as soon as the next tab is shown.
        let unused = NavigationHistory::new(self.pane.shown_page);
        *self.tabs.active_mut() = Some(ParkedTab {
            history: std::mem::replace(&mut self.history, unused),
            place,
            panel,
            is_new_tab: std::mem::take(&mut self.on_new_tab),
        });
        change(&mut self.tabs);
        if let Some(tab) = self.tabs.active_mut().take() {
            self.show_tab(tab, cx);
        }
        self.tab_bar_scroll.scroll_to_item(self.tabs.active_index());
        self.save_tabs();
        cx.notify();
    }

    // --- Saved from one start to the next -----------------------------------------

    /// Brings back the tabs saved in `file`, and saves them there from now
    /// on. Documents that are gone lose their tab.
    pub fn use_tabs_file(&mut self, file: TabsFile, cx: &mut Context<Self>) {
        let saved = file.load();
        let mut active = 0;
        let mut restored = Vec::new();
        for (index, document) in saved.tabs.into_iter().enumerate() {
            if document.is_some_and(|document| self.workspace.info(document).is_none()) {
                continue;
            }
            if index <= saved.active {
                active = restored.len();
            }
            let history = NavigationHistory::new(document.unwrap_or(self.pane.shown_page));
            restored.push(ParkedTab {
                history,
                place: None,
                panel: None,
                is_new_tab: document.is_none(),
            });
        }
        self.tabs_file = Some(file);
        let mut restored = restored.into_iter();
        let Some(first) = restored.next() else {
            return;
        };
        self.tabs = Tabs::new(Some(first));
        for tab in restored {
            self.tabs.open(Some(tab));
        }
        self.tabs.activate(active);
        if let Some(tab) = self.tabs.active_mut().take() {
            self.show_tab(tab, cx);
        }
        // Tabs found at the start are there, without sliding in.
        let visible = self.tab_bar_is_wanted();
        self.tab_bar_motion.advance(visible, Instant::now());
        self.tab_bar_motion.settle();
        cx.notify();
    }

    /// Writes the tabs down, if a file was given and they changed.
    pub(super) fn save_tabs(&mut self) {
        let Some(file) = &self.tabs_file else {
            return;
        };
        let tabs = self
            .tabs
            .iter()
            .map(|parked| {
                let is_new_tab = parked
                    .as_ref()
                    .map_or(self.on_new_tab, |tab| tab.is_new_tab);
                let history = parked.as_ref().map_or(&self.history, |tab| &tab.history);
                (!is_new_tab).then(|| history.current_document())
            })
            .collect();
        let saved = SavedTabs {
            active: self.tabs.active_index(),
            tabs,
        };
        if saved == self.saved_tabs {
            return;
        }
        match file.save(&saved) {
            Ok(()) => self.saved_tabs = saved,
            Err(error) => log::warn!("the tabs weren't saved: {error}"),
        }
    }

    // --- Reordering ---------------------------------------------------------------

    fn start_tab_drag(&mut self, index: usize, press: Point<Pixels>) {
        self.tab_drag = Some(TabDrag {
            origin: index,
            target: index,
            press,
            moved: false,
        });
    }

    /// Follows the pointer: the tabs stay put until it is released.
    pub(super) fn update_tab_drag(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let first_left = self.tab_bar_scroll.bounds().left() + self.tab_bar_scroll.offset().x;
        let last = self.tabs.count() - 1;
        let Some(drag) = &mut self.tab_drag else {
            return;
        };
        drag.moved |= (pointer.x - drag.press.x).abs() > px(theme::TAB_DRAG_THRESHOLD);
        if !drag.moved {
            return;
        }
        let slot = (pointer.x - first_left) / px(theme::TAB_WIDTH + theme::TAB_GAP);
        // A pointer left of the first tab gives 0.
        let target = (slot.max(0.) as usize).min(last);
        if drag.target != target {
            drag.target = target;
            haptics::perform(HapticFeedback::Alignment, cx);
            cx.notify();
        }
    }

    pub(super) fn finish_tab_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.tab_drag.take() else {
            return;
        };
        if drag.moved && self.tabs.move_tab(drag.origin, drag.target) {
            self.save_tabs();
        }
        cx.notify();
    }

    /// Escape: the drag is dropped, the tabs unchanged.
    pub(super) fn cancel_tab_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let cancelled = self.tab_drag.take().is_some();
        if cancelled {
            cx.notify();
        }
        cancelled
    }

    /// The tab the pointer is dragging. A press that hasn't moved is a
    /// click, not a drag.
    fn dragged_tab(&self) -> Option<usize> {
        self.tab_drag
            .as_ref()
            .filter(|drag| drag.moved)
            .map(|drag| drag.origin)
    }

    /// While a tab is dragged elsewhere: a line in the gap it will land in.
    fn render_drop_line(&self, page_left: f32, cx: &gpui::App) -> Option<AnyElement> {
        let drag = self.tab_drag.as_ref()?;
        if !drag.moved || drag.target == drag.origin {
            return None;
        }
        // Before the target when moving left, after it when moving right.
        let gap = drag.target + usize::from(drag.target > drag.origin);
        let tabs_left = self.tab_bar_scroll.bounds().left() - px(page_left);
        let left = tabs_left
            + self.tab_bar_scroll.offset().x
            + px(gap as f32 * (theme::TAB_WIDTH + theme::TAB_GAP)
                - (theme::TAB_GAP + theme::TAB_DROP_LINE_WIDTH) / 2.);
        Some(
            div()
                .debug_selector(move || format!("tab-drop-{gap}"))
                .absolute()
                .left(left)
                .top(px(theme::TAB_BAR_TOP))
                .w(px(theme::TAB_DROP_LINE_WIDTH))
                .h(px(theme::TAB_HEIGHT))
                .rounded_full()
                .bg(theme::palette(cx).accent)
                .into_any_element(),
        )
    }

    /// While a tab is held, the closed hand stays wherever the pointer goes.
    pub(super) fn render_tab_drag_cursor(&self) -> Option<AnyElement> {
        self.tab_drag.as_ref().map(|_| {
            div()
                .absolute()
                .inset_0()
                .cursor(CursorStyle::ClosedHand)
                .into_any_element()
        })
    }

    /// Puts a parked tab on screen, where it was left.
    fn show_tab(&mut self, tab: ParkedTab, cx: &mut Context<Self>) {
        self.history = tab.history;
        if tab.is_new_tab {
            self.leave_whiteboard();
            self.on_new_tab = true;
            return;
        }
        // Its document may have been deleted from another tab.
        if self
            .workspace
            .info(self.history.current_document())
            .is_none()
        {
            let fallback = self.workspace.root_documents().first().copied();
            let fallback = fallback.unwrap_or_else(|| self.workspace.create_page(""));
            self.history = NavigationHistory::new(fallback);
        }
        self.forget_deleted_pages();
        self.show_current_document(cx);
        if let Some((scroll_place, caret)) = tab.place {
            if !self.shows_whiteboard() && self.is_valid_caret(caret) {
                self.set_caret(caret, cx);
            }
            self.pane.pending_scroll_place = scroll_place;
        }
        if let Some((page, centred)) = tab.panel
            && self.workspace.info(page).is_some()
            && !self.shows_whiteboard()
        {
            self.open_row_in_panel(page, centred, cx);
            // Back as it was, without sliding in.
            self.panel_motion.finish();
        }
    }

    /// Whether `caret` still points into the page: another tab may have
    /// changed it.
    fn is_valid_caret(&self, caret: Caret) -> bool {
        self.page()
            .blocks
            .get(caret.block)
            .is_some_and(|block| block.text.is_char_boundary(caret.offset))
    }

    /// Shows the tab at `index`.
    pub(super) fn select_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index != self.tabs.active_index() && index < self.tabs.count() {
            self.change_tabs(
                |tabs| {
                    tabs.activate(index);
                },
                cx,
            );
        }
    }

    /// Ctrl+Tab and Ctrl+Shift+Tab.
    pub(super) fn cycle_tabs(&mut self, forwards: bool, cx: &mut Context<Self>) {
        if self.tabs.count() > 1 {
            self.change_tabs(
                |tabs| {
                    if forwards {
                        tabs.activate_next();
                    } else {
                        tabs.activate_previous();
                    }
                },
                cx,
            );
        }
    }

    /// Opens `document` in a new tab at the right end, and shows it.
    pub(super) fn open_in_new_tab(&mut self, document: DocumentId, cx: &mut Context<Self>) {
        if self.workspace.info(document).is_none() {
            return;
        }
        self.add_tab(NavigationHistory::new(document), false, cx);
    }

    /// ⌘T and "+": a tab showing the "New tab" page.
    pub(super) fn open_new_tab(&mut self, cx: &mut Context<Self>) {
        let placeholder = NavigationHistory::new(self.pane.shown_page);
        self.add_tab(placeholder, true, cx);
    }

    /// A tab just opened is seen: the bar comes back if it was hidden.
    fn add_tab(&mut self, history: NavigationHistory, is_new_tab: bool, cx: &mut Context<Self>) {
        let tab = ParkedTab {
            history,
            place: None,
            panel: None,
            is_new_tab,
        };
        self.tab_bar_hidden = false;
        self.change_tabs(|tabs| tabs.open(Some(tab)), cx);
    }

    /// A click on a link to a document: here, or in a new tab with ⌘
    /// (Ctrl elsewhere).
    pub(super) fn follow_link(
        &mut self,
        document: DocumentId,
        in_new_tab: bool,
        cx: &mut Context<Self>,
    ) {
        if in_new_tab {
            self.open_in_new_tab(document, cx);
        } else {
            self.open_document(document, cx);
        }
    }

    /// Closes a tab. The last one stays.
    pub(super) fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.tabs.count() == 1 || index >= self.tabs.count() {
            return;
        }
        // The positions a drag remembers are about to shift.
        self.tab_drag = None;
        if index == self.tabs.active_index() {
            self.change_tabs(
                |tabs| {
                    tabs.close(index);
                },
                cx,
            );
        } else {
            self.tabs.close(index);
            self.save_tabs();
            cx.notify();
        }
    }

    /// ⌘⇧T: the last closed tab comes back.
    pub(super) fn reopen_tab(&mut self, cx: &mut Context<Self>) {
        if self.tabs.has_closed() {
            self.change_tabs(
                |tabs| {
                    tabs.reopen();
                },
                cx,
            );
        }
    }

    /// The tab showing `document`, in full page or in its side panel, if it
    /// isn't the shown one.
    pub(super) fn other_tab_showing(&self, document: DocumentId) -> Option<usize> {
        self.tabs.iter().position(|tab| {
            tab.as_ref().is_some_and(|tab| {
                !tab.is_new_tab && tab.history.current_document() == document
                    || tab.panel.is_some_and(|(page, _)| page == document)
            })
        })
    }

    // --- Drawing ------------------------------------------------------------------

    /// Whether the bar is out, or on its way.
    pub(super) fn tab_bar_is_wanted(&self) -> bool {
        self.tab_bar_revealed || (self.tabs.count() > 1 && !self.tab_bar_hidden)
    }

    /// The room the bar takes above the page at this frame.
    pub(super) fn tab_bar_room(&self) -> f32 {
        theme::TAB_BAR_HEIGHT * self.tab_bar_motion.amount()
    }

    /// The space above the page: the window's margin, or the bar's room.
    pub(super) fn page_top(&self) -> f32 {
        theme::PAGE_INSET
            + (theme::TAB_BAR_HEIGHT - theme::PAGE_INSET) * self.tab_bar_motion.amount()
    }

    /// Follows the pointer over the whole window, whatever is under it: at
    /// the very top, right of the sidebar, it brings the bar out; below the
    /// bar, it puts it away.
    pub(super) fn render_tab_bar_reveal(
        &self,
        page_left: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editor = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    editor.update(cx, |editor, cx| {
                        editor.follow_pointer_for_tab_bar(event.position, page_left, cx);
                    });
                });
            },
        )
        .absolute()
        .into_any_element()
    }

    fn follow_pointer_for_tab_bar(
        &mut self,
        pointer: Point<Pixels>,
        page_left: f32,
        cx: &mut Context<Self>,
    ) {
        let revealed =
            if pointer.y < px(theme::TAB_BAR_TRIGGER_HEIGHT) && pointer.x >= px(page_left) {
                true
            } else {
                self.tab_bar_revealed && pointer.y <= px(theme::TAB_BAR_HEIGHT)
            };
        if revealed != self.tab_bar_revealed {
            self.tab_bar_revealed = revealed;
            cx.notify();
        }
    }

    /// The bar, aligned with the page's left edge: the tabs, scrolling
    /// sideways when they don't fit, then "+", and the window buttons of
    /// Linux at the right end.
    pub(super) fn render_tab_bar(
        &self,
        page_left: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The tabs are in place, and clickable, from the first frame: only
        // the page below moves. A bar on its way out is gone at once, so
        // that the page's own buttons are there to click.
        if !self.tab_bar_is_wanted() {
            return None;
        }
        let tabs: Vec<AnyElement> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| self.render_tab(index, tab.as_ref(), cx))
            .collect();
        let add = div()
            .id("new-tab")
            .debug_selector(|| "new-tab".to_string())
            .size(px(theme::TAB_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme::TAB_RADIUS))
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .bg(theme::palette(cx).page)
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(theme::palette(cx).hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                ui_icon("icons/square-plus.svg", theme::TAB_ICON_SIZE)
                    .text_color(theme::palette(cx).text_muted),
            )
            .on_click(cx.listener(|editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.open_new_tab(cx);
            }));
        Some(
            window_frame::drag_area("tab-bar", window, cx)
                .debug_selector(|| "tab-bar".to_string())
                .absolute()
                .top_0()
                .left(px(page_left))
                .right_0()
                .h(px(theme::TAB_BAR_HEIGHT))
                .opacity(self.tab_bar_motion.amount())
                // Scrolling over the tabs scrolls them, and nothing behind:
                // not the whiteboard under the bar. The tabs have scrolled
                // by the time it reaches the bar.
                .on_scroll(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                .flex()
                .items_start()
                .pt(px(theme::TAB_BAR_TOP))
                .gap(px(theme::TAB_GAP))
                .pr(px(theme::PAGE_INSET))
                .font_weight(theme::UI_MEDIUM_WEIGHT)
                .text_size(px(theme::MENU_TEXT_SIZE))
                // Linux's window buttons keep their room at both ends: the
                // tabs scroll between them. Pinned, the sidebar holds the
                // left ones.
                .children(
                    (self.sidebar_motion.mode() != SidebarMode::Pinned)
                        .then(|| {
                            window_frame::window_buttons(
                                window_frame::TitleBarEnd::Left,
                                window,
                                cx,
                            )
                        })
                        .flatten(),
                )
                .child(
                    div()
                        .id("tabs")
                        .min_w_0()
                        .overflow_x_scroll()
                        .track_scroll(&self.tab_bar_scroll)
                        .on_scroll(cx.listener(|editor, _, _, _| {
                            editor.keep_gesture_from_the_swipe();
                        }))
                        .flex()
                        .items_center()
                        .gap(px(theme::TAB_GAP))
                        .children(tabs),
                )
                .child(add)
                .child(div().flex_1().h_full())
                .children(self.render_drop_line(page_left, cx))
                .children(window_frame::window_buttons(
                    window_frame::TitleBarEnd::Right,
                    window,
                    cx,
                ))
                .into_any_element(),
        )
    }

    /// One tab: its document's icon and title, and "×" under the pointer.
    fn render_tab(
        &self,
        index: usize,
        parked: Option<&ParkedTab>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The shown tab has no parked state: its history is the editor's.
        let is_active = parked.is_none();
        let is_new_tab = parked.map_or(self.on_new_tab, |tab| tab.is_new_tab);
        let document = parked
            .map_or(&self.history, |tab| &tab.history)
            .current_document();
        let info = self.workspace.info(document).filter(|_| !is_new_tab);
        let title: SharedString = if is_new_tab {
            "New tab".into()
        } else {
            displayed_title(info.map_or("", |info| info.title.as_str()))
                .to_string()
                .into()
        };
        // Being dragged: filled with the accent.
        let is_held = self.dragged_tab() == Some(index);
        let close = div()
            .id(("close-tab", index))
            .debug_selector(move || format!("close-tab-{index}"))
            .size(px(20.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .invisible()
            .group_hover("tab", |style| style.visible())
            .hover(|style| style.bg(theme::palette(cx).hover))
            .child(
                ui_icon("icons/x.svg", theme::TAB_ICON_SIZE)
                    .text_color(theme::palette(cx).text_muted),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, _, _, cx| {
                cx.stop_propagation();
                editor.close_tab(index, cx);
            }));
        div()
            .id(("tab", index))
            .debug_selector(move || format!("tab-{index}"))
            .group("tab")
            .w(px(theme::TAB_WIDTH))
            .h(px(theme::TAB_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(theme::TAB_PADDING_X))
            .rounded(px(theme::TAB_RADIUS))
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .cursor(CursorStyle::PointingHand)
            .map(|tab| {
                if is_active {
                    tab.bg(theme::palette(cx).page)
                } else {
                    tab.bg(theme::palette(cx).hover)
                        .text_color(theme::palette(cx).text_muted)
                }
            })
            .when(is_held, |tab| {
                tab.bg(theme::palette(cx).cta)
                    .border_color(theme::palette(cx).cta)
                    .text_color(theme::palette(cx).cta_text)
                    .cursor(CursorStyle::ClosedHand)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    editor.start_tab_drag(index, event.position);
                    cx.notify();
                }),
            )
            .children((!is_new_tab).then(|| displayed_icon(info)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(title),
            )
            .children((!is_held).then_some(close))
            .on_click(cx.listener(move |editor, _, window, cx| {
                window.focus(&editor.focus_handle, cx);
                editor.select_tab(index, cx);
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, DocumentId, Workspace};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    fn two_pages() -> (Workspace, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let first = workspace.create_page("First");
        let second = workspace.create_page("Second");
        (workspace, first, second)
    }

    /// Ends the bar's slide, as the frames after it would.
    fn settle_bar(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            let visible = editor.tab_bar_is_wanted();
            editor.tab_bar_motion.advance(visible, Instant::now());
            editor.tab_bar_motion.settle();
            cx.notify();
        });
        cx.run_until_parked();
    }

    fn shown(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> DocumentId {
        editor.read_with(cx, |editor, _| editor.history.current_document())
    }

    #[gpui::test]
    fn the_bar_appears_with_a_second_tab(cx: &mut TestAppContext) {
        let (workspace, first, second) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        settle_bar(&editor, cx);
        assert!(!is_drawn("tab-bar", cx));
        editor.update(cx, |editor, cx| editor.open_in_new_tab(second, cx));
        settle_bar(&editor, cx);
        assert!(is_drawn("tab-bar", cx));
        assert_eq!(shown(&editor, cx), second);
        settle_bar(&editor, cx);
        click("tab-0", cx);
        assert_eq!(shown(&editor, cx), first);
    }

    #[gpui::test]
    fn the_top_of_the_window_brings_the_bar_out(cx: &mut TestAppContext) {
        let (workspace, first, _) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        let move_to = |y: f32, cx: &mut VisualTestContext| {
            cx.simulate_mouse_move(gpui::point(px(600.), px(y)), None, gpui::Modifiers::none());
            cx.run_until_parked();
        };
        move_to(2., cx);
        settle_bar(&editor, cx);
        assert!(is_drawn("tab-bar", cx), "even with a single tab");
        move_to(20., cx);
        settle_bar(&editor, cx);
        assert!(is_drawn("tab-bar", cx), "it stays while pointed at");
        move_to(200., cx);
        settle_bar(&editor, cx);
        assert!(!is_drawn("tab-bar", cx));
    }

    #[gpui::test]
    fn each_tab_keeps_its_history_and_cursor(cx: &mut TestAppContext) {
        let (mut workspace, first, second) = two_pages();
        let third = workspace.create_page("Third");
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 2));
        editor.update(cx, |editor, cx| {
            editor.open_in_new_tab(second, cx);
            editor.open_document(third, cx);
        });
        cx.simulate_keystrokes("ctrl-tab");
        assert_eq!(shown(&editor, cx), first);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(0, 2));
            assert!(!editor.history.can_go_back(), "its own history");
        });
        cx.simulate_keystrokes("ctrl-shift-tab");
        assert_eq!(shown(&editor, cx), third);
        editor.read_with(cx, |editor, _| assert!(editor.history.can_go_back()));
    }

    #[gpui::test]
    fn closing_and_reopening_a_tab(cx: &mut TestAppContext) {
        let (workspace, first, second) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.open_in_new_tab(second, cx));
        cx.simulate_keystrokes("secondary-w");
        assert_eq!(shown(&editor, cx), first);
        settle_bar(&editor, cx);
        assert!(!is_drawn("tab-bar", cx), "one tab left");
        cx.simulate_keystrokes("secondary-w");
        assert_eq!(shown(&editor, cx), first, "the last tab stays");
        cx.simulate_keystrokes("secondary-shift-t");
        assert_eq!(shown(&editor, cx), second);
        cx.simulate_keystrokes("secondary-1");
        assert_eq!(shown(&editor, cx), first);
    }

    #[gpui::test]
    fn a_new_tab_shows_its_page_and_takes_what_is_chosen(cx: &mut TestAppContext) {
        let (workspace, first, second) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        cx.simulate_keystrokes("secondary-t");
        assert!(is_drawn("new-tab-page", cx));
        cx.simulate_input("ignored");
        cx.simulate_keystrokes("secondary-o");
        cx.simulate_input("Second");
        cx.simulate_keystrokes("enter");
        assert_eq!(shown(&editor, cx), second);
        assert!(!is_drawn("new-tab-page", cx));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.tabs.count(), 2);
            assert!(!editor.history.can_go_back(), "no placeholder behind");
            assert_eq!(editor.page().title(), "Second");
        });
        cx.simulate_keystrokes("secondary-1");
        assert_eq!(shown(&editor, cx), first);
        editor.read_with(cx, |editor, _| assert_eq!(editor.page().title(), "First"));
    }

    #[gpui::test]
    fn the_new_tab_page_creates_documents(cx: &mut TestAppContext) {
        let (workspace, first, _) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        cx.simulate_keystrokes("secondary-t");
        click("new-tab-card-1", cx);
        editor.read_with(cx, |editor, _| {
            let document = editor.history.current_document();
            let info = editor.workspace.info(document).unwrap();
            assert_eq!(info.kind, atelier_core::DocumentKind::Database);
            assert!(!editor.on_new_tab);
        });
    }

    #[gpui::test]
    fn secondary_click_on_a_row_opens_it_in_a_new_tab(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let database = workspace.create_database("Books");
        let row = workspace.add_database_row(database, "Dune").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, database, Caret::new(0, 0));
        let title = cx.debug_bounds("row-icon-0").expect("the row is drawn");
        let secondary = cx.update(|_, cx| gpui::Modifiers::secondary_key(cx));
        // Right of the icon: the title itself.
        cx.simulate_click(
            gpui::point(title.right() + px(20.), title.center().y),
            secondary,
        );
        assert_eq!(shown(&editor, cx), row);
        editor.read_with(cx, |editor, _| assert_eq!(editor.tabs.count(), 2));
    }

    #[gpui::test]
    fn a_dragged_tab_changes_place_and_escape_puts_it_back(cx: &mut TestAppContext) {
        let (workspace, first, second) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.open_in_new_tab(second, cx));
        settle_bar(&editor, cx);
        let order = |editor: &Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor
                    .tabs
                    .iter()
                    .map(|tab| tab.is_none())
                    .collect::<Vec<_>>()
            })
        };
        let haptics = haptics::HapticRecorder::install(cx);
        let left = cx.debug_bounds("tab-0").unwrap().center();
        let right = cx.debug_bounds("tab-1").unwrap().center();
        let none = gpui::Modifiers::none();
        cx.simulate_mouse_down(right, MouseButton::Left, none);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.dragged_tab(), None, "a click doesn't light up");
        });
        cx.simulate_mouse_move(left, MouseButton::Left, none);
        editor.read_with(cx, |editor, _| assert_eq!(editor.dragged_tab(), Some(1)));
        assert_eq!(order(&editor, cx), [false, true], "nothing moves yet");
        assert!(is_drawn("tab-drop-0", cx));
        assert_eq!(haptics.played(), [HapticFeedback::Alignment]);
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn("tab-drop-0", cx));
        cx.simulate_mouse_up(left, MouseButton::Left, none);
        cx.simulate_mouse_down(right, MouseButton::Left, none);
        cx.simulate_mouse_move(left, MouseButton::Left, none);
        cx.simulate_mouse_up(left, MouseButton::Left, none);
        assert_eq!(order(&editor, cx), [true, false]);
        assert_eq!(shown(&editor, cx), second);
    }

    #[gpui::test]
    fn the_tabs_and_the_page_sit_on_the_dot_grid(cx: &mut TestAppContext) {
        let (workspace, first, second) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.open_in_new_tab(second, cx));
        settle_bar(&editor, cx);
        // A tab's top, bottom and right edge are on the dots, and the next
        // one starts half a step further.
        let on_a_dot = |at: Pixels| (f32::from(at) - theme::DOT_ORIGIN) % theme::DOT_PITCH == 0.;
        let first = cx.debug_bounds("tab-0").unwrap();
        let second = cx.debug_bounds("tab-1").unwrap();
        assert!(on_a_dot(first.top()) && on_a_dot(first.bottom()));
        assert!(on_a_dot(first.right()));
        assert_eq!(second.left() - first.right(), px(theme::DOT_PITCH / 2.));
        let between_rows = |at: Pixels| f32::from(at) % theme::DOT_PITCH == 0.;
        let search = cx.debug_bounds("sidebar-search").unwrap();
        let page_top = editor.read_with(cx, |editor, _| editor.page_top());
        assert!(between_rows(search.top()) && between_rows(search.bottom()));
        assert_eq!(search.top(), px(page_top));
    }

    #[gpui::test]
    fn the_bar_is_clickable_before_it_has_finished_showing(cx: &mut TestAppContext) {
        let (workspace, first, _) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        let pointer = gpui::point(px(600.), px(theme::TAB_BAR_TRIGGER_HEIGHT - 1.));
        cx.simulate_mouse_move(pointer, None, gpui::Modifiers::none());
        // No frame of the slide has passed.
        click("new-tab", cx);
        editor.read_with(cx, |editor, _| assert_eq!(editor.tabs.count(), 2));
    }

    #[gpui::test]
    fn the_tabs_come_back_from_their_file(cx: &mut TestAppContext) {
        let (workspace, first, second) = two_pages();
        let folder = tempfile::tempdir().unwrap();
        let file = TabsFile::at(folder.path().join("tabs.txt"));
        file.save(&SavedTabs {
            active: 2,
            tabs: vec![Some(first), Some(DocumentId::new()), Some(second), None],
        })
        .unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.use_tabs_file(file.clone(), cx));
        assert_eq!(shown(&editor, cx), second);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.tabs.count(), 3, "the missing document's is gone");
            assert_eq!(editor.tabs.active_index(), 1);
        });
        cx.simulate_keystrokes("secondary-w");
        assert_eq!(file.load().tabs, [Some(first), None]);
    }

    #[gpui::test]
    fn a_tab_opened_while_the_bar_is_hidden_shows_it(cx: &mut TestAppContext) {
        let (workspace, first, second) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        cx.simulate_keystrokes("secondary-shift-s");
        editor.update(cx, |editor, cx| editor.open_in_new_tab(second, cx));
        editor.read_with(cx, |editor, _| assert!(editor.tab_bar_is_wanted()));
    }

    #[gpui::test]
    fn undoing_a_change_of_another_tab_shows_that_tab(cx: &mut TestAppContext) {
        let (workspace, first, second) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 5));
        cx.simulate_input("!");
        editor.update(cx, |editor, cx| editor.open_in_new_tab(second, cx));
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(shown(&editor, cx), first);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.tabs.active_index(), 0);
            assert_eq!(editor.tabs.count(), 2);
        });
    }

    #[gpui::test]
    fn the_strikethrough_shortcut_hides_the_bar_without_a_selection(cx: &mut TestAppContext) {
        let (workspace, first, second) = two_pages();
        let (editor, cx) = open_editor_on(cx, workspace, first, Caret::new(0, 0));
        editor.update(cx, |editor, cx| editor.open_in_new_tab(second, cx));
        settle_bar(&editor, cx);
        click("tab-0", cx);
        cx.simulate_keystrokes("secondary-shift-s");
        settle_bar(&editor, cx);
        assert!(!is_drawn("tab-bar", cx));
        cx.simulate_keystrokes("secondary-shift-s");
        settle_bar(&editor, cx);
        assert!(is_drawn("tab-bar", cx));
        cx.simulate_keystrokes("home shift-end secondary-shift-s");
        settle_bar(&editor, cx);
        assert!(is_drawn("tab-bar", cx), "with text selected, it strikes it");
    }
}
