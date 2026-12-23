//! The sizes of what floats over the page: menus, the search palette
//! (Cmd+K), the text menu, tooltips and notification cards. Every size is
//! in pixels (macOS points).

use super::{DOT_ORIGIN, DOT_PITCH, PAGE_INSET};

/// and bottom.
pub const TOOLTIP_PADDING_X: f32 = 8.;
pub const TOOLTIP_PADDING_Y: f32 = 4.;
/// Rounding of a tooltip's corners.
pub const TOOLTIP_RADIUS: f32 = 6.;
/// Size of a tooltip's text.
pub const TOOLTIP_TEXT_SIZE: f32 = 12.;
/// Space between a tooltip's name and its shortcut.
pub const TOOLTIP_SHORTCUT_GAP: f32 = 8.;

/// Width of a menu (Figma "Menu").
pub const MENU_WIDTH: f32 = 230.;

/// The `/` menu scrolls past this height.
pub const SLASH_MENU_MAX_HEIGHT: f32 = 360.;
/// With less room than this around its block, the `/` menu goes beside the
/// line being typed instead.
pub const SLASH_MENU_MIN_HEIGHT: f32 = 120.;
/// Space between the `/` menu and its block.
pub const SLASH_MENU_GAP: f32 = 4.;

/// The width of the sync's panel: a device's name and when it was seen
/// on one line.
pub const SYNC_PANEL_WIDTH: f32 = 300.;
/// Space between a menu's edges and its buttons, left and right.
pub const MENU_PADDING_X: f32 = 6.;
/// Space between a menu's edges and its buttons, top and bottom.
pub const MENU_PADDING_Y: f32 = 8.;
/// Space between a menu's title, groups and separators.
pub const MENU_SECTION_GAP: f32 = 2.;
/// Space between two buttons of a group.
pub const MENU_BUTTON_GAP: f32 = 1.;
/// Space between a table's column header and its property menu, under it.
pub const HEADER_MENU_GAP: f32 = 4.;
/// Rounding of a menu's corners.
/// The toast: how far its top is from the bottom of the window, its
/// padding and the space before its button.
pub const TOAST_FROM_BOTTOM: f32 = 72.;
pub const TOAST_PADDING_X: f32 = 14.;
pub const TOAST_PADDING_Y: f32 = 10.;
pub const TOAST_GAP: f32 = 16.;
/// Where the page starts under the tab bar: three grid steps down, halfway
/// between two rows of dots (see [`DOT_PITCH`]), like the sidebar's search
/// field. Columns of tabs start on the grid.
pub const TAB_BAR_HEIGHT: f32 = 3. * DOT_PITCH;
/// A tab runs from the page's left edge to a column of dots, and from a row
/// of dots to the second one under it ([`TAB_BAR_TOP`], [`TAB_HEIGHT`]).
pub const TAB_WIDTH: f32 = 11. * DOT_PITCH + DOT_ORIGIN - PAGE_INSET;
pub const TAB_HEIGHT: f32 = 2. * DOT_PITCH;
/// The space above a tab: its top is on the first row of dots.
pub const TAB_BAR_TOP: f32 = DOT_ORIGIN;
pub const TAB_RADIUS: f32 = 8.;
pub const TAB_PADDING_X: f32 = 10.;
/// Half a grid step between two tabs.
pub const TAB_GAP: f32 = DOT_PITCH / 2.;
pub const TAB_ICON_SIZE: f32 = 16.;
/// How far the pointer moves before a press on a tab drags it.
pub const TAB_DRAG_THRESHOLD: f32 = 4.;
/// How near the window's top the pointer brings the hidden bar out.
pub const TAB_BAR_TRIGGER_HEIGHT: f32 = 18.;
/// The line showing where a dragged tab will land.
pub const TAB_DROP_LINE_WIDTH: f32 = 2.;
/// How the tab bar slides in and out: a spring's pull and its damping.
pub const TAB_BAR_STIFFNESS: f32 = 1600.;
pub const TAB_BAR_DAMPING: f32 = 80.;
/// The "New tab" page: a creation card's size, the width of what is under
/// the cards, and the space between the blocks.
pub const NEW_TAB_CARD_WIDTH: f32 = 200.;
pub const NEW_TAB_CARD_HEIGHT: f32 = 168.;
pub const NEW_TAB_WIDTH: f32 = 632.;
pub const NEW_TAB_GAP: f32 = 16.;
pub const MENU_RADIUS: f32 = 12.;
/// Height of a menu button.
pub const MENU_BUTTON_HEIGHT: f32 = 32.;
/// Space between a button's edges and its content, left and right; also
/// the margin of the title and of the separators.
pub const MENU_BUTTON_PADDING_X: f32 = 12.;
/// Rounding of a button's highlight.
pub const MENU_BUTTON_RADIUS: f32 = 6.;
/// Space between a button's label and its shortcut.
pub const MENU_SHORTCUT_GAP: f32 = 12.;
/// Size of a button's icon, and the space after it.
pub const MENU_ICON_SIZE: f32 = 16.;
/// Space between a property line's drag handle and its icon.
pub const MENU_HANDLE_GAP: f32 = 6.;
pub const MENU_ICON_GAP: f32 = 10.;
/// Size of the hand drawn in a "Cmd+click" shortcut.
pub const MENU_SHORTCUT_ICON_SIZE: f32 = 15.;
/// Space above and below a menu's title.
pub const MENU_TITLE_PADDING_Y: f32 = 6.;
/// Text size and line height of everything in a menu.
pub const MENU_TEXT_SIZE: f32 = 12.;
pub const MENU_LINE_HEIGHT: f32 = 15.;
/// The search field at the top of a menu, and the space under it.
pub const MENU_SEARCH_HEIGHT: f32 = 32.;
pub const MENU_SEARCH_PADDING_X: f32 = 8.;
pub const MENU_SEARCH_RADIUS: f32 = 4.;
pub const MENU_SEARCH_TEXT_SIZE: f32 = 14.;
pub const MENU_SEARCH_LINE_HEIGHT: f32 = 16.;
pub const MENU_SEARCH_GAP: f32 = 6.;
/// Height of a name field in a menu (a property's, a view's, a filter's
/// value), and of the icon square beside it: the app's standard field.
pub const MENU_FIELD_HEIGHT: f32 = 28.;
/// The block menu's padding, the same on every side (the page menu's is
/// narrower left and right), and the left and right padding of its title.
pub const BLOCK_MENU_PADDING: f32 = 8.;
pub const BLOCK_MENU_TITLE_PADDING_X: f32 = 8.;
/// Space between a menu and the sub-menu opened beside it.
pub const SUBMENU_GAP: f32 = 4.;
/// Height of a menu's title (its text and padding).
pub const MENU_TITLE_HEIGHT: f32 = MENU_LINE_HEIGHT + 2. * MENU_TITLE_PADDING_Y;
/// Width of the search of pages (Cmd+K), and how far below the window's
/// top it opens.
pub const PAGE_PALETTE_WIDTH: f32 = 480.;
pub const PAGE_PALETTE_TOP: f32 = 96.;
/// The search palette's field (Figma mock-up of 2026-11-25).
pub const PAGE_PALETTE_SEARCH_HEIGHT: f32 = 44.;
pub const PAGE_PALETTE_SEARCH_PADDING_X: f32 = 14.;
pub const PAGE_PALETTE_SEARCH_RADIUS: f32 = 12.;
pub const PAGE_PALETTE_SEARCH_BORDER: f32 = 1.5;
pub const PAGE_PALETTE_SEARCH_TEXT_SIZE: f32 = 18.;
pub const PAGE_PALETTE_SEARCH_LINE_HEIGHT: f32 = 22.;
/// Space around the search palette's content.
pub const PAGE_PALETTE_PADDING: f32 = 10.;
/// The chip of the search's filter, before the typed text.
pub const OMNISEARCH_CHIP_PADDING_X: f32 = 8.;
pub const OMNISEARCH_CHIP_PADDING_Y: f32 = 2.;
pub const OMNISEARCH_CHIP_RADIUS: f32 = 6.;
pub const OMNISEARCH_CHIP_GAP: f32 = 8.;
pub const OMNISEARCH_CHIP_TEXT_SIZE: f32 = 14.;
pub const OMNISEARCH_CHIP_LINE_HEIGHT: f32 = 18.;
pub const OMNISEARCH_CHIP_MAX_WIDTH: f32 = 200.;
/// A search result found by its content: padding above and below, space
/// between its title and its excerpt, and the excerpt's indent (under the
/// title, past the icon).
pub const OMNISEARCH_RESULT_PADDING_Y: f32 = 6.;
pub const OMNISEARCH_EXCERPT_GAP: f32 = 2.;
pub const OMNISEARCH_EXCERPT_INDENT: f32 = 24.;
/// Width of "Move to", opened from the page menu.
pub const MOVE_PALETTE_WIDTH: f32 = 300.;
/// The text menu (Figma "Text Edit Menu"), over selected text.
pub const TEXT_MENU_WIDTH: f32 = 190.;
pub const TEXT_MENU_PADDING: f32 = 12.;
/// Space between the block type button, the line under it and the grid.
pub const TEXT_MENU_GAP: f32 = 8.;
/// The grid of styles: two rows of five buttons.
pub const TEXT_MENU_GRID_COLUMNS: usize = 5;
pub const TEXT_MENU_GRID_ROW_HEIGHT: f32 = 40.;
pub const TEXT_MENU_GRID_ROW_GAP: f32 = 1.;
pub const TEXT_MENU_GRID_ICON_SIZE: f32 = 16.;
pub const TEXT_MENU_GRID_BUTTON_RADIUS: f32 = 8.;
/// The framed "A" of the color button.
pub const TEXT_MENU_COLOR_BOX_SIZE: f32 = 20.;
pub const TEXT_MENU_COLOR_BOX_RADIUS: f32 = 6.;
/// Space between the text menu and the selected text.
pub const TEXT_MENU_OFFSET: f32 = 8.;
/// Height of the whole text menu.
pub const TEXT_MENU_HEIGHT: f32 = 2. * TEXT_MENU_PADDING
    + MENU_BUTTON_HEIGHT
    + 2. * TEXT_MENU_GAP
    + 1.
    + 2. * TEXT_MENU_GRID_ROW_HEIGHT
    + TEXT_MENU_GRID_ROW_GAP;
/// How long a menu takes to fade in when it opens.
pub const MENU_FADE_IN_MS: u64 = 120;
/// How long a menu's next page takes to slide in.
pub const MENU_SLIDE_MS: u64 = 220;
/// How long a notification card stays before it goes by itself, if the
/// pointer never came on it.
pub const NOTIFICATION_CARD_SHOWN_FOR_MS: u64 = 30_000;
/// Space between a notification card and the window's bottom-right corner.
pub const NOTIFICATION_CARD_MARGIN: f32 = 20.;
/// The width of a notification card; a longer text wraps.
pub const NOTIFICATION_CARD_WIDTH: f32 = 300.;
/// Space kept between a menu and the window's edges.
pub const MENU_WINDOW_MARGIN: f32 = 8.;
/// How visible a button is when it can't be used yet. Not in the Figma
/// file: a proposal to validate.
pub const MENU_DISABLED_OPACITY: f32 = 0.4;
