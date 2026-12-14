//! The look shared by the app's menus (Figma "Menu"): a light panel with
//! an optional grey title, then groups of buttons between thin separators.
//! Each button has an icon, a label and, on the right, its shortcut.
//!
//! Only the look lives here. Each menu (the page, block, text, property
//! and view menus, the cards' menu of a whiteboard…) decides which buttons
//! it shows and what they do.
//! A menu always stays inside the window: [`at_position`] slides it back
//! in when it would overflow, keeping a small margin from the edges. It
//! fades in when it opens ([`fade_in`]), and its buttons light up under the
//! mouse like the sidebar's pages: at once, then fading out after the mouse
//! leaves ([`Editor::with_menu_hover`], the editor's `menu_hover_trail`).

use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationElement, AnimationExt, AnyElement, Context, CursorStyle, Deferred, Div,
    ElementId, MouseButton, Pixels, Point, SharedString, Stateful, Styled, anchored, deferred, div,
    ease_out_quint, prelude::*, px, svg,
};

use super::Editor;
use super::material::{self, PaperCorners};
use crate::theme;

/// A keyboard shortcut, as a menu shows it next to a button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Shortcut {
    /// No shortcut.
    None,
    /// The keys of a command, as the user types them on their keyboard
    /// (`⌘C`, `Ctrl+C`): see [`Shortcut::of`].
    Keys(SharedString),
    /// The key that deletes: `⌫` on macOS, `Delete` elsewhere.
    Delete,
    /// A click while holding the command key: `⌘` and a hand.
    CommandClick,
    /// Any other hint: the Markdown that types a block (`#`), or a tick.
    Hint(&'static str),
    /// The button opens a sub-menu: a chevron pointing right.
    Submenu,
}

impl Shortcut {
    /// The shortcut that runs `action`, adapted to the user's keyboard by
    /// the command registry; none when the action has no shortcut.
    pub(super) fn of(action: &dyn gpui::Action, cx: &gpui::App) -> Shortcut {
        crate::commands::shortcut_label(action, cx).map_or(Shortcut::None, Shortcut::Keys)
    }

    /// The text shown for the shortcut, before any hand icon.
    pub(super) fn label(&self) -> String {
        let command = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+"
        };
        match self {
            Shortcut::None => String::new(),
            Shortcut::Keys(keys) => keys.to_string(),
            Shortcut::Delete if cfg!(target_os = "macos") => "⌫".to_string(),
            Shortcut::Delete => "Delete".to_string(),
            Shortcut::CommandClick => command.to_string(),
            Shortcut::Hint(hint) => hint.to_string(),
            Shortcut::Submenu => String::new(),
        }
    }
}

/// The panel of a menu. Its first child is its material
/// ([`Editor::popover_layers`]), then a [`title`], [`group`]s and
/// [`separator`]s.
pub(super) fn panel(id: impl Into<ElementId>, cx: &gpui::App) -> Stateful<Div> {
    div()
        .id(id)
        .occlude()
        .w(px(theme::MENU_WIDTH))
        .px(px(theme::MENU_PADDING_X))
        .py(px(theme::MENU_PADDING_Y))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme::MENU_SECTION_GAP))
        .rounded(px(theme::MENU_RADIUS))
        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
        .font_family(theme::UI_FONT_FAMILY)
        .font_weight(theme::UI_MEDIUM_WEIGHT)
        .text_size(px(theme::MENU_TEXT_SIZE))
        .line_height(px(theme::MENU_LINE_HEIGHT))
        .text_color(theme::palette(cx).text)
}

/// What a menu button is known by in the hover trail: its menu, and its
/// line there.
pub(super) type MenuButtonKey = (&'static str, usize);

/// Makes a menu (or a sub-menu) fade in when it appears. `id` must stay the
/// same while it is open, and differ between menus shown together.
pub(super) fn fade_in<Panel: IntoElement + Styled + 'static>(
    id: impl Into<ElementId>,
    panel: Panel,
) -> AnimationElement<Panel> {
    let fade =
        Animation::new(Duration::from_millis(theme::MENU_FADE_IN_MS)).with_easing(ease_out_quint());
    panel.with_animation(id, fade, |panel, shown| panel.opacity(shown))
}

/// The side a menu's page slides in from: the next page comes from the
/// right, and going back brings the previous one from the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SlideFrom {
    /// Going forward: the page arrives from the right.
    Right,
    /// Going back: the page arrives from the left.
    Left,
}

/// The column holding what a menu shows: its [`title`], [`group`]s and
/// [`separator`]s, laid out the way [`panel`] lays them out.
pub(super) fn sections() -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(theme::MENU_SECTION_GAP))
}

/// Makes a page of a menu slide in from `from`, inside the same panel:
/// what sticks out of the panel is clipped. `id` must differ between the
/// pages, so that each one starts its own slide.
pub(super) fn slide_in(id: impl Into<ElementId>, from: SlideFrom, page: Div) -> impl IntoElement {
    let slide =
        Animation::new(Duration::from_millis(theme::MENU_SLIDE_MS)).with_easing(ease_out_quint());
    let side = match from {
        SlideFrom::Right => 1.,
        SlideFrom::Left => -1.,
    };
    div()
        .w_full()
        .overflow_hidden()
        .child(
            page.relative()
                .with_animation(id, slide, move |page, progress| {
                    page.left(px(side * (1. - progress) * theme::MENU_WIDTH))
                }),
        )
}

/// Opens `menu` at `position` (in the window), above everything else.
pub(super) fn at_position(position: Point<Pixels>, menu: impl IntoElement) -> Deferred {
    deferred(
        anchored()
            .position(position)
            .snap_to_window_with_margin(px(theme::MENU_WINDOW_MARGIN))
            .child(menu),
    )
    .with_priority(1)
}

/// The grey line at the top of a menu, saying what it acts on ("Page").
pub(super) fn title(text: impl Into<SharedString>, cx: &gpui::App) -> Div {
    div()
        .w_full()
        .px(px(theme::MENU_BUTTON_PADDING_X))
        .py(px(theme::MENU_TITLE_PADDING_Y))
        .text_color(theme::palette(cx).text_muted)
        .child(text.into())
}

/// The search field at the top of a menu: the caller draws its text in it
/// (`TextField::render`).
pub(super) fn search_box(cx: &gpui::App) -> Div {
    div()
        .w_full()
        .h(px(theme::MENU_SEARCH_HEIGHT))
        .flex_none()
        .px(px(theme::MENU_SEARCH_PADDING_X))
        .flex()
        .items_center()
        .rounded(px(theme::MENU_SEARCH_RADIUS))
        .bg(theme::palette(cx).paper_field)
        .overflow_hidden()
        .font_weight(gpui::FontWeight::NORMAL)
        .text_size(px(theme::MENU_SEARCH_TEXT_SIZE))
        .line_height(px(theme::MENU_SEARCH_LINE_HEIGHT))
}

/// The first line of a menu that renames what it acts on (a property, a
/// view): its icon in a small framed square (an [`icon_square`]), then the
/// name field. The caller draws the field's text in [`name_box`] with
/// `TextField::render`.
pub(super) fn name_header(icon_square: impl IntoElement, name_field: AnyElement) -> Div {
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme::MENU_SEARCH_GAP))
        .pb(px(theme::MENU_SECTION_GAP * 2.))
        .child(icon_square)
        .child(name_field)
}

/// The framed square of a [`name_header`], holding `icon`. A click on it
/// changes the icon: the caller adds what it does with `on_click`.
pub(super) fn icon_square(
    id: impl Into<ElementId>,
    icon: impl IntoElement,
    cx: &gpui::App,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(theme::MENU_FIELD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::MENU_BUTTON_RADIUS))
        .border_1()
        .border_color(theme::palette(cx).stroke)
        .text_size(px(theme::MENU_ICON_SIZE))
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::palette(cx).hover))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon)
}

/// The box of the name field of a [`name_header`].
pub(super) fn name_box(cx: &gpui::App) -> Div {
    search_box(cx)
        .h(px(theme::MENU_FIELD_HEIGHT))
        .w_auto()
        .flex_1()
        .min_w_0()
        .rounded(px(theme::MENU_BUTTON_RADIUS))
}

/// Buttons that belong together, between two [`separator`]s.
pub(super) fn group() -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(theme::MENU_BUTTON_GAP))
}

/// The thin line between two groups.
pub(super) fn separator(cx: &gpui::App) -> Div {
    let width = theme::MENU_WIDTH - 2. * (theme::MENU_PADDING_X + theme::MENU_BUTTON_PADDING_X);
    div()
        .w(px(width))
        .h(px(1.))
        .flex_none()
        .bg(theme::palette(cx).stroke)
}

/// A button the user can click: the caller adds what it does with
/// `on_click`, and its hover with [`Editor::with_menu_hover`]. A press on it
/// never reaches what is under the menu.
pub(super) fn button(
    id: impl Into<ElementId>,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    shortcut: Shortcut,
    cx: &gpui::App,
) -> Stateful<Div> {
    button_content(icon_path, label, shortcut, cx)
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// A button whose action removes something ("Delete", "Move to Bin"):
/// like [`button`], but its label and icon turn red while it is lit (under
/// the mouse, or highlighted by the keyboard), to warn before the click.
///
/// The caller says when it is lit: GPUI's own hover style only reaches the
/// icon, not text already laid out, so the color is chosen while drawing.
pub(super) fn destructive_button(
    id: impl Into<ElementId>,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    shortcut: Shortcut,
    is_lit: bool,
    cx: &gpui::App,
) -> Stateful<Div> {
    let content_color = if is_lit {
        theme::palette(cx).danger
    } else {
        theme::palette(cx).text
    };
    button_content_colored(icon_path, label, shortcut, content_color, cx)
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// A button shown faded, for an action that doesn't work yet.
pub(super) fn disabled_button(
    icon_path: &'static str,
    label: impl Into<SharedString>,
    shortcut: Shortcut,
    cx: &gpui::App,
) -> Div {
    button_content(icon_path, label, shortcut, cx).opacity(theme::MENU_DISABLED_OPACITY)
}

/// What every button shows: its icon and label on the left, its shortcut
/// on the right.
fn button_content(
    icon_path: &'static str,
    label: impl Into<SharedString>,
    shortcut: Shortcut,
    cx: &gpui::App,
) -> Div {
    button_content_colored(icon_path, label, shortcut, theme::palette(cx).text, cx)
}

/// [`button_content`], its icon and label in `content_color`.
fn button_content_colored(
    icon_path: &'static str,
    label: impl Into<SharedString>,
    shortcut: Shortcut,
    content_color: gpui::Hsla,
    cx: &gpui::App,
) -> Div {
    let icon = icon(icon_path, theme::MENU_ICON_SIZE, cx).text_color(content_color);
    button_row(icon, label, shortcut, content_color, cx)
}

/// A button like [`button`] showing any icon: an emoji or a symbol chosen
/// by the user, not only an icon of `assets/icons/`.
pub(super) fn button_with_icon(
    id: impl Into<ElementId>,
    icon: impl IntoElement,
    label: impl Into<SharedString>,
    shortcut: Shortcut,
    cx: &gpui::App,
) -> Stateful<Div> {
    button_row(icon, label, shortcut, theme::palette(cx).text, cx)
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// The small "×" at the end of a menu line that removes what the line
/// stands for (a view's sort, a filter). Its id is `(name, index)`, and
/// tests find it as `"{name}-{index}"`. A press on it doesn't reach the
/// line under it; the caller adds the click, which should stop there too
/// (`cx.stop_propagation()`) so the line's own click doesn't run.
pub(super) fn remove_button(name: &'static str, index: usize, cx: &gpui::App) -> Stateful<Div> {
    div()
        .id((name, index))
        .debug_selector(move || format!("{name}-{index}"))
        .ml(px(4.))
        .size(px(20.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .hover(|style| style.bg(theme::palette(cx).hover))
        .child(icon("icons/x.svg", 14., cx).text_color(theme::palette(cx).text_muted))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// A button showing any content on the left instead of an icon and a
/// label (an option's pill), and its shortcut or tick on the right.
pub(super) fn button_with_content(
    id: impl Into<ElementId>,
    content: impl IntoElement,
    shortcut: Shortcut,
    cx: &gpui::App,
) -> Stateful<Div> {
    div()
        .w_full()
        .h(px(theme::MENU_BUTTON_HEIGHT))
        .flex_none()
        .px(px(theme::MENU_BUTTON_PADDING_X))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme::MENU_SHORTCUT_GAP))
        .rounded(px(theme::MENU_BUTTON_RADIUS))
        .child(div().flex().items_center().min_w_0().child(content))
        .child(shortcut_element(shortcut, cx))
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// What every button is: its icon and label on the left, its shortcut on
/// the right.
fn button_row(
    icon: impl IntoElement,
    label: impl Into<SharedString>,
    shortcut: Shortcut,
    content_color: gpui::Hsla,
    cx: &gpui::App,
) -> Div {
    div()
        .w_full()
        .h(px(theme::MENU_BUTTON_HEIGHT))
        .flex_none()
        .px(px(theme::MENU_BUTTON_PADDING_X))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme::MENU_SHORTCUT_GAP))
        .rounded(px(theme::MENU_BUTTON_RADIUS))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::MENU_ICON_GAP))
                .text_color(content_color)
                .child(
                    div()
                        .size(px(theme::MENU_ICON_SIZE))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(theme::MENU_ICON_SIZE - 2.))
                        .child(icon),
                )
                .child(label.into()),
        )
        .child(shortcut_element(shortcut, cx))
}

fn shortcut_element(shortcut: Shortcut, cx: &gpui::App) -> AnyElement {
    if shortcut == Shortcut::None {
        return div().into_any_element();
    }
    div()
        .flex()
        .items_center()
        .text_color(theme::palette(cx).text_muted)
        .child(shortcut.label())
        .when(shortcut == Shortcut::Submenu, |shortcut| {
            shortcut.child(
                icon(
                    "icons/chevron-right.svg",
                    theme::MENU_SHORTCUT_ICON_SIZE,
                    cx,
                )
                .text_color(theme::palette(cx).text_muted),
            )
        })
        .when(shortcut == Shortcut::CommandClick, |shortcut| {
            shortcut.child(
                icon("icons/pointer.svg", theme::MENU_SHORTCUT_ICON_SIZE, cx)
                    .text_color(theme::palette(cx).text_muted),
            )
        })
        .into_any_element()
}

pub(super) fn icon(icon_path: &'static str, size: f32, cx: &gpui::App) -> gpui::Svg {
    svg()
        .path(icon_path)
        .size(px(size))
        .flex_none()
        .text_color(theme::palette(cx).text)
}

/// Height of `line_count` lines of a menu group.
pub(super) fn lines_height(line_count: usize) -> f32 {
    match line_count {
        0 => 0.,
        _ => {
            line_count as f32 * theme::MENU_BUTTON_HEIGHT
                + (line_count - 1) as f32 * theme::MENU_BUTTON_GAP
        }
    }
}

/// Keeps a panel `height` tall, wanted at `top`, inside the window: moved
/// up when it would pass the bottom, never above the top margin. A panel
/// taller than the window is cut to its height (the second value) and
/// scrolls. Menus that open beside or under another one are placed with
/// this rather than left to `anchored`, which would move them together:
/// the first menu then slid under the mouse, which hovered another line
/// and closed the second one.
pub(super) fn fit_in_window_height(
    top: Pixels,
    height: Pixels,
    window_height: Pixels,
) -> (Pixels, Option<Pixels>) {
    let margin = px(theme::MENU_WINDOW_MARGIN);
    let available = window_height - margin * 2.;
    if height > available {
        return (margin, Some(available));
    }
    (top.min(window_height - margin - height).max(margin), None)
}

impl Editor {
    /// How lit a menu button is by the mouse: 1 under it, then fading.
    pub(super) fn menu_hover_amount(&self, key: MenuButtonKey) -> f32 {
        self.menu_hover_trail.amount(key, Instant::now())
    }

    /// The mouse entered or left a menu button.
    pub(super) fn hover_menu_button(
        &mut self,
        key: MenuButtonKey,
        is_hovered: bool,
        cx: &mut Context<Self>,
    ) {
        self.menu_hover_trail.hover(key, is_hovered, Instant::now());
        cx.notify();
    }

    /// Gives a menu button the hover of the sidebar's pages. For a button
    /// that needs its own `on_hover`, call [`Self::hover_menu_button`] from
    /// it and draw [`Self::menu_hover_amount`] instead.
    pub(super) fn with_menu_hover(
        &self,
        button: Stateful<Div>,
        key: MenuButtonKey,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hover_amount = self.menu_hover_amount(key);
        button
            .when(hover_amount > 0., |button| {
                button.bg(theme::palette(cx).hover.opacity(hover_amount))
            })
            .on_hover(cx.listener(move |editor, is_hovered: &bool, _, cx| {
                editor.hover_menu_button(key, *is_hovered, cx);
            }))
    }

    /// The material of a menu (ADR 0044), filling its parent, under its
    /// content: what is under the menu, softened, then tracing paper in
    /// light mode (a nearly opaque surface) or the Paper in dark mode, the
    /// sheen, the grain, and the Paper's stroke and highlight. GPUI can't
    /// blur what is drawn under an element, so the page is drawn again,
    /// softened, the way the floating sidebar does it.
    pub(super) fn popover_layers(&self, cx: &gpui::App) -> Div {
        let palette = theme::palette(cx);
        let corners = PaperCorners::Rounded(theme::MENU_RADIUS);
        div()
            .debug_selector(|| "menu-material".to_string())
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .rounded(px(theme::MENU_RADIUS))
            .bg(palette.page)
            .when_some(self.cover_under_paper(), |popover, cover| {
                popover.child(material::blurred_cover(cover, corners))
            })
            .child(material::blurred_page_content(
                self.pane.block_layouts.clone(),
                self.pane.page_link_smudges.clone(),
                corners,
            ))
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded(px(theme::MENU_RADIUS))
                    .bg(palette.menu_tint()),
            )
            .child(material::paper_sheen(theme::MENU_RADIUS, palette.sheen))
            .child(material::paper_grain(corners, theme::PAPER_GRAIN))
            .child(material::paper_edge(theme::MENU_RADIUS, palette))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn shortcuts_use_the_command_symbol_on_macos() {
        assert_eq!(Shortcut::Delete.label(), "⌫");
        assert_eq!(Shortcut::CommandClick.label(), "⌘");
        assert_eq!(Shortcut::None.label(), "");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn shortcuts_spell_ctrl_outside_macos() {
        assert_eq!(Shortcut::Delete.label(), "Delete");
    }
}
