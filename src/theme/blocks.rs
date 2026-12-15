//! The sizes of what the page is made of: blocks and their gutter, the
//! text cursor, the ⋮⋮ handle, the icon above a title, covers and the
//! cover picker (ADR 0017). Every size is in pixels (macOS points).

/// Width of the left gutter holding bullets, numbers and checkboxes.
pub const MARKER_WIDTH: f32 = 26.;
/// Size of a toggle heading's chevron icon. The drawn chevron is half its
/// height (12 px), as in the design reference, at every heading level.
pub const TOGGLE_HEADING_CHEVRON_SIZE: f32 = 24.;
/// Clickable square around a toggle heading's chevron, shaded on hover.
pub const TOGGLE_HEADING_CHEVRON_BOX: f32 = 24.;

/// How far each level of nested blocks is shifted to the right: one
/// marker's width, so a child's text lines up after its parent's bullet.
pub const INDENT_WIDTH: f32 = MARKER_WIDTH;

/// Margin on each side of the page's text column: the drag handles of
/// top-level blocks sit in the left one.
pub const PAGE_SIDE_PADDING: f32 = 24.;

/// The least space between the highlights of two selected blocks.
pub const BLOCK_SELECTION_MIN_GAP: f32 = 2.;
/// How far a selected block's highlight reaches left of its text.
pub const BLOCK_SELECTION_PADDING_LEFT: f32 = 6.;

/// Rounding of the ⋮⋮ handle's frame.
pub const DRAG_HANDLE_RADIUS: f32 = 4.;

/// Width of the text cursor, and inside inline code (drawn in the code's
/// color there, a little wider, to show typing adds code).
pub const CARET_WIDTH: f32 = 2.;
pub const CARET_IN_CODE_WIDTH: f32 = 2.5;
/// The cursor's blink: solid this long after it moves or text is typed,
/// then on, a fade out, off, a fade in, again and again.
pub const CARET_SOLID_AFTER_ACTIVITY_MS: u64 = 500;
pub const CARET_BLINK_ON_MS: u64 = 450;
pub const CARET_BLINK_FADE_MS: u64 = 180;
pub const CARET_BLINK_OFF_MS: u64 = 300;
/// How long the cursor takes to glide to another block.
pub const CARET_GLIDE_MS: u64 = 110;
/// The flash of the block a search result leads to: how long each pulse
/// lasts, and how many there are.
pub const BLOCK_FLASH_PULSE_MS: u64 = 600;
pub const BLOCK_FLASH_PULSES: u64 = 2;

/// Size of the ⋮⋮ handle that drags a block, in the margin left of it,
/// centered on the block's first line whatever the block's length: as tall
/// as a line of text.
pub const DRAG_HANDLE_WIDTH: f32 = 20.;
pub const DRAG_HANDLE_HEIGHT: f32 = 24.;
/// Size of the handle's six dots (`icons/drag-handle.svg`, cropped to
/// them), drawn centered in it: dots 3 pixels wide, 6 apart across and
/// 7.5 down.
pub const DRAG_HANDLE_DOTS_WIDTH: f32 = 9.;
pub const DRAG_HANDLE_DOTS_HEIGHT: f32 = 18.;

/// Thickness of the line showing where a dragged column would land.
pub const COLUMN_DROP_LINE_WIDTH: f32 = 3.;
/// Space between the ⋮⋮ handle and its block's text: more than the
/// selected block's highlight reaches (`BLOCK_SELECTION_PADDING_LEFT`), so
/// the handle never covers it.
pub const DRAG_HANDLE_GAP: f32 = 12.;

/// Side of one icon in the icon picker's grid.
pub const ICON_PICKER_CELL: f32 = 34.;
/// Size of an emoji or symbol in the icon picker.
pub const ICON_PICKER_GLYPH: f32 = 20.;
/// Height of the scrolling grid of the icon picker.
pub const ICON_PICKER_LIST_HEIGHT: f32 = 272.;
/// Height of a page's cover image.
pub const PAGE_COVER_HEIGHT: f32 = 220.;

/// The narrowest a gallery's small, medium (the default) and large cards
/// get: the gallery fits as many as this allows, then stretches them.
pub const GALLERY_SMALL_CARD_MIN_WIDTH: f32 = 160.;
/// See [`GALLERY_SMALL_CARD_MIN_WIDTH`].
pub const GALLERY_MEDIUM_CARD_MIN_WIDTH: f32 = 240.;
/// See [`GALLERY_SMALL_CARD_MIN_WIDTH`]. One large card fills a page's
/// width.
pub const GALLERY_LARGE_CARD_MIN_WIDTH: f32 = 360.;

/// Height of the cover band at the top of a gallery's small, medium and
/// large cards.
pub const GALLERY_SMALL_COVER_HEIGHT: f32 = 96.;
/// See [`GALLERY_SMALL_COVER_HEIGHT`].
pub const GALLERY_MEDIUM_COVER_HEIGHT: f32 = 132.;
/// See [`GALLERY_SMALL_COVER_HEIGHT`].
pub const GALLERY_LARGE_COVER_HEIGHT: f32 = 200.;

/// Height of the "Drag files in" area.
pub const COVER_DROP_AREA_HEIGHT: f32 = 90.;
/// Size of the icon above a page's title.
pub const PAGE_ICON_SIZE: f32 = 64.;
/// Height of the line holding the icon above a page's title.
pub const PAGE_ICON_LINE_HEIGHT: f32 = 80.;
/// Width of the clickable box around the icon above a page's title.
pub const PAGE_ICON_BOX: f32 = 84.;
/// Top of "Add icon", in the space above a title without an icon.
pub const ADD_ICON_TOP: f32 = 20.;

/// Distance between two dots, or two lines, of a pattern cover. Fixed in
/// pixels: a wider window shows more of the pattern, never a stretched one.
pub const COVER_PATTERN_PITCH: f32 = 18.;
/// Diameter of a dot of the "Dot grid" cover.
pub const COVER_PATTERN_DOT_DIAMETER: f32 = 2.;
/// Thickness of a line of the "Graph Paper" cover.
pub const COVER_PATTERN_LINE_WIDTH: f32 = 1.;
/// The pitch of a pattern in the cover picker's small previews.
pub const COVER_PREVIEW_PITCH: f32 = 7.;

/// The cover picker's panel (Figma "Cover picker").
pub const COVER_PICKER_WIDTH: f32 = 322.;
/// Inner margin of the cover picker.
pub const COVER_PICKER_PADDING: f32 = 20.;
/// The tallest the cover picker grows.
pub const COVER_PICKER_MAX_HEIGHT: f32 = 400.;
/// Corner radius of the cover picker.
pub const COVER_PICKER_RADIUS: f32 = 14.;

/// A pattern card of the cover picker (Figma "Pattern Selector").
pub const COVER_CARD_WIDTH: f32 = 135.;
/// Height of a pattern card.
pub const COVER_CARD_HEIGHT: f32 = 90.;
/// Inner margin of a pattern card.
pub const COVER_CARD_PADDING: f32 = 8.;
/// Space between a card's title and its preview.
pub const COVER_CARD_GAP: f32 = 10.;
/// Corner radius of a pattern card.
pub const COVER_CARD_RADIUS: f32 = 7.2;
/// Space between two pattern cards.
pub const COVER_CARD_SPACING: f32 = 12.;

/// The narrowest a column of a page's simple table gets: with more of them
/// than fit, the table scrolls sideways.
pub const TABLE_BLOCK_MIN_COLUMN_WIDTH: f32 = 96.;
/// Space left and right of a table cell's text.
pub const TABLE_BLOCK_CELL_PADDING_X: f32 = 10.;
/// Space above and below a table cell's text.
pub const TABLE_BLOCK_CELL_PADDING_Y: f32 = 6.;
/// Space under a table's bar that adds a row.
pub const TABLE_BLOCK_MARGIN: f32 = 6.;
/// Room for a bar that adds a row or a column, along an edge of a table.
pub const TABLE_BLOCK_BAR_SIZE: f32 = 20.;
/// Space between a table's edge and such a bar, inside that room.
pub const TABLE_BLOCK_BAR_GAP: f32 = 4.;
/// Corner radius of such a bar.
pub const TABLE_BLOCK_BAR_RADIUS: f32 = 4.;
/// Size of the "+" of such a bar, and of the dots of the typed cell's tab.
pub const TABLE_BLOCK_BAR_ICON_SIZE: f32 = 12.;
/// The handles of the typed cell, on its top and left edges, which
/// select its column or its row. Long side.
pub const TABLE_BLOCK_TAB_WIDTH: f32 = 26.;
/// Short side of those handles. See [`TABLE_BLOCK_TAB_WIDTH`].
pub const TABLE_BLOCK_TAB_HEIGHT: f32 = 14.;
/// Width of the cursor in a text.
pub const TEXT_CARET_WIDTH: f32 = 1.5;
/// Room kept above and left of a table's cells for the handles of the
/// typed cell, which stick out of it: what scrolls sideways is clipped
/// around it.
pub const TABLE_BLOCK_HANDLE_ROOM: f32 = 8.;
