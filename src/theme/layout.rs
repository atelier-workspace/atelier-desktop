//! The layout of the window (ADR 0042): the dot grid every panel lines up
//! on, the sidebar, the page's container, the top bar, the window's own
//! frame on Linux, and the full-window screens (Settings, shortcuts).
//! Every size is in pixels (macOS points).

/// Room left after the widest value when a table's column is fitted to
/// its content (a double click on its edge).
pub const COLUMN_FIT_ROOM: f32 = 12.;

/// Space left and right of a database's table, which is wider than a page.
pub const DATABASE_SIDE_PADDING: f32 = 96.;

/// Width of the text column in pixels (the default page width).
pub const PAGE_WIDTH: f32 = 708.;
/// The widest the centred panel gets (a view's "Open pages in: Centre").
pub const CENTRED_PANEL_MAX_WIDTH: f32 = 900.;
/// Space around the centred panel, to the page area's edges.
pub const CENTRED_PANEL_MARGIN: f32 = 48.;
/// Rounding of the centred panel's corners.
pub const CENTRED_PANEL_RADIUS: f32 = 12.;
/// How far below its place the centred panel starts as it fades in.
pub const CENTRED_PANEL_RISE: f32 = 16.;
/// The share of the page the side panel covers until its edge is dragged.
pub const PANEL_WIDTH_SHARE: f32 = 0.5;
/// The narrowest the side panel gets: twenty steps of the dot grid.
pub const PANEL_MIN_WIDTH: f32 = 20. * DOT_PITCH;
/// How much of the page the side panel always leaves to its left: twelve
/// steps of the dot grid.
pub const PANEL_MIN_PAGE_SHOWN: f32 = 12. * DOT_PITCH;
/// Width of the strip along the side panel's left edge that drags it.
pub const PANEL_EDGE_GRAB_WIDTH: f32 = 8.;
/// Height of the side panel's top bar, with its buttons.
pub const PANEL_BAR_HEIGHT: f32 = 40.;
/// Size of the side panel's buttons.
pub const PANEL_BUTTON_SIZE: f32 = 28.;
/// Size of the icons in the side panel's buttons.
pub const PANEL_BUTTON_ICON_SIZE: f32 = 16.;
/// Space left and right of the page's column in the side panel, two dots
/// of the grid: it keeps the block handles inside the panel's list, which
/// clips at its edges, when the panel is narrower than the column.
pub const PANEL_PAGE_INSET: f32 = 24.;
/// Width of the pinned sidebar. It sits [`PAGE_INSET`] from the window's
/// edges, like the page, so both start on a line of the dot grid.
pub const SIDEBAR_WIDTH: f32 = 208.;
/// Where the page's container starts when the sidebar is pinned: one gap
/// after the sidebar, on a line of the dot grid (8 + 18 × 12).
pub const PINNED_PAGE_LEFT: f32 = PAGE_INSET + SIDEBAR_WIDTH + PAGE_INSET;
/// Width of the sidebar floating over the page.
pub const FLOATING_SIDEBAR_WIDTH: f32 = 264.;
/// Space between the floating sidebar's edges and its content. The pinned
/// sidebar has none: its content lines up on the dot grid.
pub const FLOATING_SIDEBAR_PADDING: f32 = 12.;
/// Space left of an icon in a sidebar row (a page, the search field, the
/// footer): it centres an 18 px icon on a column of dots.
pub const SIDEBAR_CONTENT_INSET: f32 = 10.;
/// Height of a page row.
pub const SIDEBAR_ROW_HEIGHT: f32 = 32.;
/// Space between two page rows: with the row, two grid steps.
pub const SIDEBAR_ROW_GAP: f32 = 4.;
/// Space between the sidebar's sections (search, "Favourites",
/// "Documents"): one grid step.
pub const SIDEBAR_SECTION_GAP: f32 = DOT_PITCH;
/// Height of a section's heading ("Favourites", "Documents"), with room
/// around its name.
pub const SIDEBAR_HEADING_HEIGHT: f32 = 28.;
/// Size of the sidebar's text: page titles and search.
pub const SIDEBAR_TEXT_SIZE: f32 = 14.;
/// Line height of the sidebar's text.
pub const SIDEBAR_LINE_HEIGHT: f32 = 17.;
/// Size of a section's heading, smaller than the pages under it.
pub const SIDEBAR_HEADING_TEXT_SIZE: f32 = 13.;
/// Space between a section's heading and its first row: with the
/// heading, two grid steps, so that the pages stay between the dots.
pub const SIDEBAR_HEADING_TO_ROWS_GAP: f32 = 2. * DOT_PITCH - SIDEBAR_HEADING_HEIGHT;
/// Size of the sidebar's icons (navigation, footer).
pub const SIDEBAR_ICON_SIZE: f32 = 18.;
/// Space between two icons of the sidebar: icons sit every other column of
/// dots.
pub const SIDEBAR_ICON_GAP: f32 = DOT_PITCH;
/// Space between the controls row and the search field: the field starts
/// three grid steps down, halfway between two rows of dots, level with the
/// page under the tab bar.
pub const SIDEBAR_SEARCH_TOP_GAP: f32 = 3. * DOT_PITCH - PAGE_INSET - SIDEBAR_CONTROLS_HEIGHT;
/// Height of the search field: two grid steps, a larger target than a page
/// row.
pub const SIDEBAR_SEARCH_HEIGHT: f32 = 2. * DOT_PITCH;
/// Height of the row holding the window buttons and the navigation.
pub const SIDEBAR_CONTROLS_HEIGHT: f32 = 36.;
/// Height of the footer's row of icons.
pub const SIDEBAR_FOOTER_ICONS_HEIGHT: f32 = 36.;
/// Height of the workspace switcher.
pub const SIDEBAR_SWITCHER_HEIGHT: f32 = 36.;
/// Space between the window's edges and the floating sidebar.
pub const FLOATING_SIDEBAR_INSET: f32 = 16.;
/// Rounding of the floating sidebar's corners.
pub const FLOATING_SIDEBAR_RADIUS: f32 = 8.;
/// Space between the window's edges and the page's container.
pub const PAGE_INSET: f32 = 8.;
/// Rounding of the page container's corners.
pub const PAGE_CORNER_RADIUS: f32 = 8.;
/// The macOS window buttons, when the sidebar is pinned: the close
/// button (14 points wide) centred on the second column of dots, and the
/// three buttons centred in the controls row. macOS sets their size.
pub const WINDOW_BUTTONS_PINNED: (f32, f32) = (20., 19.);
/// The macOS window buttons, inside the floating sidebar: in its padding
/// corner, centred in the controls row.
pub const WINDOW_BUTTONS_FLOATING: (f32, f32) = (28., 39.);
/// How wide the three macOS window buttons are, together.
pub const WINDOW_BUTTONS_WIDTH: f32 = 60.;
/// Rounding of the sidebar's search field, and of its pill over a
/// whiteboard.
pub const SIDEBAR_SEARCH_RADIUS: f32 = 8.;
/// How far the rows' highlights stay from the sides of their pill over a
/// whiteboard.
pub const SIDEBAR_PILL_ROW_INSET: f32 = 4.;
/// The room above the first row of the sidebar's pill of documents: it
/// reaches up towards the search.
pub const SIDEBAR_PILL_TOP_ROOM: f32 = 10.;
/// The room under the last row of the sidebar's pill of documents.
pub const SIDEBAR_PILL_BOTTOM_ROOM: f32 = 8.;
/// How far a pill of the sidebar rises halfway through its lift, before it
/// settles.
pub const SIDEBAR_PILL_RISE: f32 = 1.5;
/// The share of a pill's lift spent cutting its outline, before it rises.
pub const SIDEBAR_PILL_CUT_SHARE: f32 = 0.4;
/// How long a pill of the sidebar takes to be cut out and lift.
pub const SIDEBAR_PILL_LIFT_MILLIS: u64 = 420;
/// How long a pill of the sidebar takes to flatten back.
pub const SIDEBAR_PILL_FLATTEN_MILLIS: u64 = 300;
/// Where the free part of a whiteboard starts, right of a pinned sidebar.
pub const BOARD_LEFT_BESIDE_SIDEBAR: f32 = PINNED_PAGE_LEFT - PAGE_INSET;
/// The macOS window buttons of the small windows (unlocking a workspace…).
pub const WINDOW_BUTTONS_SMALL_WINDOW: (f32, f32) = (14., 13.);
/// The window of a new workspace's first launch (width, height).
pub const ONBOARDING_WINDOW_SIZE: (f32, f32) = (960., 600.);
/// The app's icon on the welcome screen.
pub const ONBOARDING_ICON_SIZE: f32 = 96.;
/// Distance between the dots of the app's background: the grid every panel
/// of the window lines up on.
pub const DOT_PITCH: f32 = 18.;
/// The centre of the first dot, from the window's corner. With
/// [`PAGE_INSET`] at 8, the window's panels start on the first dot's top
/// and left edges, and every [`DOT_PITCH`] after that is a grid line.
pub const DOT_ORIGIN: f32 = 9.;
/// Diameter of a tint's swatch in the Settings panel.
pub const TINT_SWATCH_SIZE: f32 = 20.;
/// Space between two tint swatches.
pub const TINT_SWATCH_GAP: f32 = 6.;
/// Height of the top bar (back and forward, breadcrumb): two grid steps,
/// level with the sidebar's controls row. Also the title strip of the small
/// windows.
pub const TOP_BAR_HEIGHT: f32 = 36.;
/// Width of the shadow around the window, when the app draws its frame
/// (Linux). The mouse resizes the window from this margin.
pub const WINDOW_SHADOW_SIZE: f32 = 12.;
/// Rounding of the window's corners, when the app draws its frame.
pub const WINDOW_CORNER_RADIUS: f32 = 10.;

/// Diameter of the minimize, maximize and close buttons (Linux).
pub const WINDOW_BUTTON_SIZE: f32 = 24.;
/// Width and height of the symbol inside a window button (Linux): the
/// minimize dash, the maximize square, the close cross.
pub const WINDOW_BUTTON_SYMBOL_SIZE: f32 = 9.;
/// Thickness of the lines that draw the window buttons' symbols (Linux).
pub const WINDOW_BUTTON_SYMBOL_STROKE: f32 = 1.5;

/// How long a row's hover highlight takes to fade after the mouse leaves
/// it: a quick sweep leaves a trail of two or three fading rows.
pub const HOVER_TRAIL_FADE_MS: u64 = 160;
/// Rounding of a hovered row: a page in the sidebar, a link to a sub-page.
pub const HOVER_ROW_RADIUS: f32 = 6.;

/// Thickness of the line showing where a dragged page would land.
pub const SIDEBAR_DROP_LINE: f32 = 2.;
/// Widest label following the pointer while dragging a page.
pub const SIDEBAR_DRAG_LABEL_WIDTH: f32 = 240.;

/// The Settings screen: its panel's width, the space kept between the panel
/// and the window's edges, and the padding inside the panel.
pub const SETTINGS_WIDTH: f32 = 560.;
pub const SETTINGS_SCREEN_MARGIN: f32 = 40.;
pub const SETTINGS_PADDING: f32 = 20.;
/// Atelier's logo at the top of the Settings panel.
pub const SETTINGS_LOGO_SIZE: f32 = 88.;

/// The list of keyboard shortcuts: its width, its tallest height, the
/// height of a line and the space above each section.
pub const SHORTCUTS_LIST_WIDTH: f32 = 520.;
pub const SHORTCUTS_LIST_MAX_HEIGHT: f32 = 640.;
pub const SHORTCUTS_LINE_HEIGHT: f32 = 30.;
pub const SHORTCUTS_SECTION_GAP: f32 = 14.;

/// Diameter of the round arrow that slides in from the page's edge while
/// two fingers swipe back or forward.
pub const SWIPE_ARROW_SIZE: f32 = 36.;
/// How far inside the page's edge the arrow ends, once the swipe has gone
/// far enough.
pub const SWIPE_ARROW_INSET: f32 = 16.;
/// Diameter of the swipe arrow once armed: a little bigger, as it turns
/// blue.
pub const SWIPE_ARROW_ARMED_SIZE: f32 = 40.;
/// How much further, in pixels, the arrow creeps past its armed place when
/// the fingers keep going (at most, as the fingers go very far).
pub const SWIPE_ARROW_OVERSHOOT: f32 = 16.;
/// Size of the chevron inside the swipe arrow.
pub const SWIPE_ARROW_ICON_SIZE: f32 = 18.;
