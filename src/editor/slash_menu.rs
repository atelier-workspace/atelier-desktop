//! The `/` menu: what it offers, how it is searched, where it goes and how
//! it is drawn. The editor opens it, filters it and applies the choice (see
//! "The `/` menu" in the parent module).
//!
//! - It opens on a `/` typed at the start of a block or after a space, never
//!   inside a word: "and/or" and "24/12" are only text.
//! - Its items are in groups ([`SlashMenuGroup`]), each under its title,
//!   while everything is listed as while it is searched.
//! - It goes below its block, or above it when there is more room there, and
//!   scrolls when it is taller than that room: it never covers the text
//!   being typed ([`place_beside`]).
//! - Its search ([`answers_to`]) is also the one of the block menu, so that
//!   "Turn into" finds a type by the same words.

use atelier_core::BlockKind;
use gpui::{
    Anchor, AnyElement, Context, CursorStyle, MouseButton, Pixels, Point, ScrollHandle, anchored,
    deferred, div, point, prelude::*, px,
};

use super::Editor;
use crate::theme;

/// State of the `/` menu while it is open.
pub(super) struct SlashMenu {
    /// Block where `/` was typed.
    pub(super) block_index: usize,
    /// Byte offset of the `/` character. The text between it and the cursor
    /// is the search query (`/tod` → `"tod"`).
    pub(super) slash_offset: usize,
    /// Position of the highlighted item in the filtered list.
    pub(super) highlighted_item: usize,
    /// How far the list is scrolled.
    pub(super) scroll: ScrollHandle,
    /// Where the menu goes, worked out again before each drawing.
    pub(super) place: SlashMenuPlace,
}

/// The side of its block a menu is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum MenuSide {
    Above,
    #[default]
    Below,
}

/// Where the `/` menu goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SlashMenuPlace {
    /// Above or below its block.
    pub(super) side: MenuSide,
    /// The height it scrolls past.
    max_height: Pixels,
    /// Set for a block with no room around it (a text as tall as the
    /// window): the point of the window the menu starts from, beside the
    /// line of the `/` instead of the whole block.
    beside_line: Option<Point<Pixels>>,
}

impl Default for SlashMenuPlace {
    fn default() -> Self {
        Self {
            side: MenuSide::Below,
            max_height: px(theme::SLASH_MENU_MAX_HEIGHT),
            beside_line: None,
        }
    }
}

/// One choice of the `/` menu: a block type, or something the workspace
/// creates or asks for first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SlashMenuItem {
    /// Turn the block into this type, or add one below.
    Block(BlockKind),
    /// Create a sub-page here and open it.
    NewPage,
    /// Put a simple table here, and type in its first cell.
    NewTable,
    /// Create a database here, shown as a link, and open it.
    NewDatabase,
    /// Create a database here, shown in the page itself.
    NewInlineDatabase,
    /// Ask for an image file and show it here.
    NewImage,
    /// Ask for the address of an image and show it here (ADR 0080).
    NewLinkedImage,
    /// Ask for any file and attach it here.
    NewFile,
    /// Create a whiteboard here, shown as a link, and open it.
    NewWhiteboard,
    /// Show a whiteboard, or one of its scenes, here, in a frame.
    NewWhiteboardPreview,
    /// Open the import window, to bring another app's notes under this page.
    Import,
}

/// The groups of the `/` menu, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SlashMenuGroup {
    Text,
    Lists,
    PagesAndDatabases,
    Whiteboards,
    Media,
    Import,
}

impl SlashMenuGroup {
    const ALL: [SlashMenuGroup; 6] = [
        SlashMenuGroup::Text,
        SlashMenuGroup::Lists,
        SlashMenuGroup::PagesAndDatabases,
        SlashMenuGroup::Whiteboards,
        SlashMenuGroup::Media,
        SlashMenuGroup::Import,
    ];

    /// The title over the group.
    fn title(self) -> &'static str {
        match self {
            SlashMenuGroup::Text => "Text",
            SlashMenuGroup::Lists => "Lists and toggles",
            SlashMenuGroup::PagesAndDatabases => "Pages and databases",
            SlashMenuGroup::Whiteboards => "Whiteboards",
            SlashMenuGroup::Media => "Media",
            SlashMenuGroup::Import => "Import",
        }
    }
}

impl SlashMenuItem {
    /// The items that aren't a plain block type.
    const CREATED: [SlashMenuItem; 10] = [
        SlashMenuItem::NewPage,
        SlashMenuItem::NewTable,
        SlashMenuItem::NewInlineDatabase,
        SlashMenuItem::NewDatabase,
        SlashMenuItem::NewWhiteboard,
        SlashMenuItem::NewWhiteboardPreview,
        SlashMenuItem::NewImage,
        SlashMenuItem::NewLinkedImage,
        SlashMenuItem::NewFile,
        SlashMenuItem::Import,
    ];

    /// Every item, in menu order: group after group.
    pub(super) fn all() -> Vec<SlashMenuItem> {
        // A web address is pasted as a link, inside any text: the URL
        // block is only reached by "Turn into", from a linked image.
        let items: Vec<SlashMenuItem> = BlockKind::MENU
            .into_iter()
            .filter(|kind| *kind != BlockKind::Url)
            .map(SlashMenuItem::Block)
            .chain(Self::CREATED)
            .collect();
        SlashMenuGroup::ALL
            .into_iter()
            .flat_map(|group| items.iter().filter(move |item| item.group() == group))
            .copied()
            .collect()
    }

    /// The group the item is listed in.
    pub(super) fn group(self) -> SlashMenuGroup {
        match self {
            SlashMenuItem::Block(
                BlockKind::Bulleted
                | BlockKind::Numbered
                | BlockKind::Todo { .. }
                | BlockKind::Toggle { .. }
                | BlockKind::ToggleHeading1 { .. }
                | BlockKind::ToggleHeading2 { .. }
                | BlockKind::ToggleHeading3 { .. }
                | BlockKind::ToggleHeading4 { .. },
            ) => SlashMenuGroup::Lists,
            SlashMenuItem::Block(_) => SlashMenuGroup::Text,
            SlashMenuItem::NewPage
            | SlashMenuItem::NewTable
            | SlashMenuItem::NewDatabase
            | SlashMenuItem::NewInlineDatabase => SlashMenuGroup::PagesAndDatabases,
            SlashMenuItem::NewWhiteboard | SlashMenuItem::NewWhiteboardPreview => {
                SlashMenuGroup::Whiteboards
            }
            SlashMenuItem::NewImage | SlashMenuItem::NewLinkedImage | SlashMenuItem::NewFile => {
                SlashMenuGroup::Media
            }
            SlashMenuItem::Import => SlashMenuGroup::Import,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            SlashMenuItem::Block(kind) => kind.label(),
            SlashMenuItem::NewPage => "Page",
            SlashMenuItem::NewTable => BlockKind::Table.label(),
            SlashMenuItem::NewDatabase => "Database – Full page",
            SlashMenuItem::NewInlineDatabase => "Database – Inline",
            SlashMenuItem::NewImage => "Image",
            SlashMenuItem::NewLinkedImage => "Image from link",
            SlashMenuItem::NewFile => "File",
            SlashMenuItem::NewWhiteboard => "Whiteboard",
            SlashMenuItem::NewWhiteboardPreview => "Whiteboard preview",
            SlashMenuItem::Import => "Import",
        }
    }

    pub(super) fn keywords(self) -> &'static str {
        match self {
            SlashMenuItem::Block(kind) => kind.keywords(),
            SlashMenuItem::NewPage => "page subpage document",
            SlashMenuItem::NewTable => BlockKind::Table.keywords(),
            SlashMenuItem::NewDatabase => "database table collection page",
            SlashMenuItem::NewInlineDatabase => "database table collection inline",
            SlashMenuItem::NewImage => "image picture photo",
            SlashMenuItem::NewLinkedImage => "image picture photo link url web address paste",
            SlashMenuItem::NewFile => "file attachment document pdf upload",
            SlashMenuItem::NewWhiteboard => "whiteboard canvas board sketch mind map",
            SlashMenuItem::NewWhiteboardPreview => "whiteboard preview embed scene frame canvas",
            SlashMenuItem::Import => "import zip notion obsidian vault",
        }
    }

    /// The Markdown shortcut shown on the right of the item, if any.
    fn shortcut_hint(self) -> &'static str {
        match self {
            SlashMenuItem::Block(kind) => kind.markdown_shortcut().unwrap_or_default(),
            _ => "",
        }
    }
}

/// Whether a `/` typed after `text_before` (in its block) opens the menu:
/// at the start of the block, or after a space.
pub(super) fn opens_after(text_before: &str) -> bool {
    text_before
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace)
}

/// Whether what is named `label`, and known by `keywords` (in lower case),
/// answers to `query` (in lower case). Everything answers to an empty query.
/// Hyphens and spaces don't count in a label: "todo" and "to do" both find
/// "To-do".
pub(super) fn answers_to(label: &str, keywords: &str, query: &str) -> bool {
    let without_separators = |text: &str| text.replace(['-', ' '], "");
    let label = label.to_lowercase();
    label.contains(query)
        || keywords.contains(query)
        || without_separators(&label).contains(&without_separators(query))
}

/// The side a menu goes on, beside what spans from `top` to `bottom` in a
/// window of `window_height`, and the height it can take there: below as
/// long as the whole menu fits or there is more room than above.
fn place_beside(top: Pixels, bottom: Pixels, window_height: Pixels) -> (MenuSide, Pixels) {
    let around = px(theme::SLASH_MENU_GAP + theme::MENU_WINDOW_MARGIN);
    let tallest = px(theme::SLASH_MENU_MAX_HEIGHT);
    let room_above = top - around;
    let room_below = window_height - bottom - around;
    if room_below >= tallest || room_below >= room_above {
        (MenuSide::Below, room_below.min(tallest))
    } else {
        (MenuSide::Above, room_above.min(tallest))
    }
}

/// The place, among the menu's lines, of the item at `item_index`: the
/// titles of the groups are lines too. The first item gives the first line,
/// its group's title.
fn line_of_item(items: &[SlashMenuItem], item_index: usize) -> usize {
    if item_index == 0 {
        return 0;
    }
    let titles = (0..=item_index)
        .filter(|&index| starts_a_group(items, index))
        .count();
    item_index + titles
}

/// Whether the item at `item_index` is the first of its group.
fn starts_a_group(items: &[SlashMenuItem], item_index: usize) -> bool {
    items
        .get(item_index)
        .is_some_and(|item| item_index == 0 || items[item_index - 1].group() != item.group())
}

impl Editor {
    /// Scrolls the `/` menu so that its highlighted item shows.
    pub(super) fn scroll_slash_menu_to_highlight(&self) {
        if let Some(slash_menu) = &self.slash_menu {
            let line = line_of_item(&self.slash_menu_items(), slash_menu.highlighted_item);
            slash_menu.scroll.scroll_to_item(line);
        }
    }

    /// Works out where the `/` menu goes, from where its block was last
    /// drawn. Called before each drawing.
    pub(super) fn place_slash_menu(&mut self, window_height: Pixels) {
        if self.draws_unfocused_pane() {
            return;
        }
        let Some(slash_menu) = &self.slash_menu else {
            return;
        };
        let block_index = slash_menu.block_index;
        let Some(block) = self.pane.block_list.bounds_for_item(block_index) else {
            return;
        };
        let (side, max_height) = place_beside(block.top(), block.bottom(), window_height);
        let mut place = SlashMenuPlace {
            side,
            max_height,
            beside_line: None,
        };
        if max_height < px(theme::SLASH_MENU_MIN_HEIGHT)
            && let Some(layout) = self.block_layout(block_index)
            && let Some(line_start) = layout.position_for_index(slash_menu.slash_offset)
        {
            let line_bottom = line_start.y + layout.line_height();
            let (side, max_height) = place_beside(line_start.y, line_bottom, window_height);
            let start = match side {
                MenuSide::Above => line_start.y,
                MenuSide::Below => line_bottom,
            };
            place = SlashMenuPlace {
                side,
                max_height,
                beside_line: Some(point(layout.bounds().left(), start)),
            };
        }
        if let Some(slash_menu) = &mut self.slash_menu {
            slash_menu.place = place;
        }
    }

    /// The floating `/` menu, painted over the other blocks. The caller puts
    /// it before the content of its block or after it, as its side says.
    pub(super) fn render_slash_menu(
        &self,
        slash_menu: &SlashMenu,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let items = self.slash_menu_items();
        let mut lines: Vec<AnyElement> = Vec::new();
        for (item_index, &item) in items.iter().enumerate() {
            if starts_a_group(&items, item_index) {
                lines.push(
                    div()
                        .px(px(14.))
                        .pt(px(if item_index == 0 { 0. } else { 8. }))
                        .pb(px(4.))
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(item.group().title())
                        .into_any_element(),
                );
            }
            let is_highlighted = item_index == slash_menu.highlighted_item;
            lines.push(
                div()
                    .id(("slash-item", item_index))
                    .debug_selector(move || format!("slash-item-{item_index}"))
                    .mx(px(4.))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(4.))
                    .flex()
                    .justify_between()
                    .cursor(CursorStyle::PointingHand)
                    .when(is_highlighted, |item| item.bg(theme::palette(cx).hover))
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .child(item.label())
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme::palette(cx).text_muted)
                            .child(item.shortcut_hint()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |editor, _, _, cx| {
                            cx.stop_propagation();
                            editor.confirm_slash_menu(Some(item_index), cx);
                        }),
                    )
                    .into_any_element(),
            );
        }
        let panel = div()
            .id("slash-menu")
            .debug_selector(|| "slash-menu".to_string())
            .occlude()
            .w(px(280.))
            .max_h(slash_menu.place.max_height)
            .overflow_y_scroll()
            .track_scroll(&slash_menu.scroll)
            .py(px(6.))
            .bg(theme::palette(cx).surface)
            .rounded(px(8.))
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(theme::palette(cx).text)
            .children(lines);
        let (corner, gap) = match slash_menu.place.side {
            MenuSide::Above => (Anchor::BottomLeft, -theme::SLASH_MENU_GAP),
            MenuSide::Below => (Anchor::TopLeft, theme::SLASH_MENU_GAP),
        };
        deferred(
            anchored()
                .anchor(corner)
                .offset(point(px(0.), px(gap)))
                .when_some(slash_menu.place.beside_line, |menu, start| {
                    menu.position(start)
                })
                .snap_to_window_with_margin(px(theme::MENU_WINDOW_MARGIN))
                .child(panel),
        )
        .with_priority(1)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::Caret;
    use gpui::{Bounds, TestAppContext, VisualTestContext, size};

    use super::*;
    use crate::editor::test_support::open_editor;

    const TEXT: BlockKind = BlockKind::Paragraph;

    /// The drawn menu and its block, once `keys` are typed in the paragraph
    /// `typed_in` of a page of `count` paragraphs, in a window of `height`.
    fn menu_and_block(
        count: usize,
        typed_in: usize,
        height: f32,
        cx: &mut TestAppContext,
    ) -> (Bounds<Pixels>, Bounds<Pixels>) {
        let mut page = vec![(BlockKind::Title, "T", 0)];
        page.extend(vec![(TEXT, "", 0); count]);
        let (editor, cx) = open_editor(cx, &page, Caret::new(typed_in, 0));
        cx.simulate_resize(size(px(900.), px(height)));
        cx.run_until_parked();
        cx.simulate_input("/");
        cx.run_until_parked();
        let block = editor.read_with(cx, |editor, _| {
            editor.block_layout(typed_in).unwrap().bounds()
        });
        (cx.debug_bounds("slash-menu").unwrap(), block)
    }

    fn is_open(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> bool {
        editor.read_with(cx, |editor, _| editor.slash_menu.is_some())
    }

    #[gpui::test]
    fn a_slash_inside_a_word_opens_no_menu(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(
            cx,
            &[(BlockKind::Title, "T", 0), (TEXT, "and", 0)],
            Caret::new(1, 3),
        );
        cx.simulate_input("/");
        assert!(!is_open(&editor, cx), "and/");
        cx.simulate_input("or");
        cx.simulate_input(" ");
        cx.simulate_input("/");
        assert!(is_open(&editor, cx), "after a space");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "and/or /")
        });
    }

    #[test]
    fn the_menu_opens_at_the_start_or_after_a_space() {
        for before in ["", "word ", "line\n", "é\u{a0}"] {
            assert!(opens_after(before), "{before:?}");
        }
        for before in ["and", "24", "é", "https:", "/"] {
            assert!(!opens_after(before), "{before:?}");
        }
    }

    #[test]
    fn items_are_in_groups_and_each_group_comes_once() {
        let items = SlashMenuItem::all();
        let titles: Vec<&str> = (0..items.len())
            .filter(|&index| starts_a_group(&items, index))
            .map(|index| items[index].group().title())
            .collect();
        assert_eq!(
            titles,
            [
                "Text",
                "Lists and toggles",
                "Pages and databases",
                "Whiteboards",
                "Media",
                "Import"
            ]
        );
        assert_eq!(items[0], SlashMenuItem::Block(TEXT));
        assert!(!items.contains(&SlashMenuItem::Block(BlockKind::Url)));
        let block_types = BlockKind::MENU.len() - 1;
        assert_eq!(items.len(), block_types + SlashMenuItem::CREATED.len());
    }

    #[test]
    fn the_lines_of_the_menu_count_the_titles() {
        let items = SlashMenuItem::all();
        assert_eq!(line_of_item(&items, 0), 0, "the first title shows too");
        assert_eq!(line_of_item(&items, 1), 2);
        let page = items
            .iter()
            .position(|&item| item == SlashMenuItem::NewPage)
            .unwrap();
        assert_eq!(line_of_item(&items, page), page + 3);
    }

    #[test]
    fn a_label_answers_with_or_without_its_hyphen() {
        for query in ["", "todo", "to-do", "to do", "checkbox"] {
            assert!(answers_to("To-do", "todo checkbox task", query), "{query}");
        }
        assert!(!answers_to("To-do", "todo checkbox task", "toggle"));
    }

    #[test]
    fn the_menu_goes_where_there_is_room() {
        let tallest = px(theme::SLASH_MENU_MAX_HEIGHT);
        let place = |top: f32, bottom: f32| place_beside(px(top), px(bottom), px(800.));
        assert_eq!(place(100., 130.), (MenuSide::Below, tallest));
        assert_eq!(place(700., 730.), (MenuSide::Above, tallest));
        let (side, height) = place_beside(px(200.), px(230.), px(400.));
        assert_eq!(side, MenuSide::Above, "more room above");
        assert!(height < px(200.), "and it fits there");
    }

    #[gpui::test]
    fn the_menu_goes_below_its_block_when_it_fits(cx: &mut TestAppContext) {
        let (menu, block) = menu_and_block(3, 1, 900., cx);
        assert!(menu.top() >= block.bottom(), "{menu:?} {block:?}");
        assert!(menu.bottom() <= px(900.));
    }

    #[gpui::test]
    fn the_menu_goes_above_a_block_at_the_bottom_of_the_window(cx: &mut TestAppContext) {
        let (menu, block) = menu_and_block(14, 13, 640., cx);
        assert!(menu.bottom() <= block.top(), "{menu:?} {block:?}");
        assert!(menu.top() >= px(0.));
    }

    #[gpui::test]
    fn the_menu_never_covers_its_block_in_a_small_window(cx: &mut TestAppContext) {
        let (menu, block) = menu_and_block(3, 2, 420., cx);
        assert!(
            menu.top() >= block.bottom() || menu.bottom() <= block.top(),
            "{menu:?} {block:?}"
        );
        assert!(menu.top() >= px(0.) && menu.bottom() <= px(420.));
    }

    #[gpui::test]
    fn the_highlighted_item_scrolls_into_view(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(
            cx,
            &[(BlockKind::Title, "T", 0), (TEXT, "", 0)],
            Caret::new(1, 0),
        );
        cx.simulate_input("/");
        let last = SlashMenuItem::all().len() - 1;
        for _ in 0..last {
            cx.simulate_keystrokes("down");
        }
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.slash_menu.as_ref().unwrap().highlighted_item, last)
        });
        let menu = cx.debug_bounds("slash-menu").unwrap();
        let selector: &'static str = format!("slash-item-{last}").leak();
        let item = cx.debug_bounds(selector).unwrap();
        assert!(
            item.top() >= menu.top() && item.bottom() <= menu.bottom(),
            "{item:?} in {menu:?}"
        );
    }
}
