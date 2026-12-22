//! The sizes of whiteboards (ADR 0025): the dots that follow the zoom,
//! the zoom slider, document cards and the board's title.

// A whiteboard lies on the app's own background: the same colour, grain
// and dots ([`DOT_PITCH`], the palette's `dot`), the dots following the
// board's zoom.

/// The board's dots stay between this spacing on screen, in pixels, and
/// twice it, whatever the zoom: zooming out, every other dot fades away;
/// zooming in, new dots fade in between. The screen keeps about the same
/// number of dots.
pub const WHITEBOARD_MIN_DOT_SPACING: f32 = 12.;
/// Over how many pixels of spacing above [`WHITEBOARD_MIN_DOT_SPACING`]
/// the dots in between fade in: at 100 % (18 pixels) they are all there.
pub const WHITEBOARD_DOT_FADE_SPAN: f32 = 6.;

/// Width of the zoom menu's slider, in the bottom-right corner of a board.
pub const WHITEBOARD_ZOOM_SLIDER_WIDTH: f32 = 120.;
/// Thickness of the slider's track.
pub const WHITEBOARD_ZOOM_TRACK_HEIGHT: f32 = 2.;
/// Diameter of the slider's knob.
pub const WHITEBOARD_ZOOM_KNOB_SIZE: f32 = 12.;
/// The slider snaps to 100 % when this close to it, as a share of its
/// track.
pub const WHITEBOARD_ZOOM_SNAP: f32 = 0.03;
/// How long the view takes to glide back to the board centre.
pub const WHITEBOARD_CENTRE_GLIDE_MILLIS: u64 = 280;
/// How long a preview takes to grow to the edges of its page.
pub const WHITEBOARD_PREVIEW_GROWTH_MILLIS: u64 = 320;
/// How long the board then takes to open from the page's edges to the
/// window's: the page flattens away.
pub const WHITEBOARD_OPENING_MILLIS: u64 = 300;
/// Size of the cross marking the board centre, on screen whatever the zoom.
pub const WHITEBOARD_CENTRE_CROSS_SIZE: f32 = 9.;

/// Closest and farthest zoom of a whiteboard.
pub const WHITEBOARD_ZOOM_RANGE: (f32, f32) = (0.1, 4.);
/// The zooms the + and - keys go through, one step a press, from the
/// closest to the farthest: round numbers, with 100 % among them.
pub const WHITEBOARD_ZOOM_STEPS: [f32; 9] = [0.1, 0.25, 0.5, 0.75, 1., 1.5, 2., 3., 4.];
/// Size of a document's card on a whiteboard, in canvas units: the core's,
/// so a card sits on the dots.
pub const WHITEBOARD_CARD_WIDTH: f32 = atelier_core::DOCUMENT_CARD_SIZE.width;
pub const WHITEBOARD_CARD_HEIGHT: f32 = atelier_core::DOCUMENT_CARD_SIZE.height;
/// Corner radius, padding and text size of a card at 100 %.
pub const WHITEBOARD_CARD_RADIUS: f32 = 10.;
pub const WHITEBOARD_CARD_PADDING: f32 = 14.;
pub const WHITEBOARD_CARD_TEXT_SIZE: f32 = 15.;
/// Where the canvas's origin sits on screen when a board opens for the
/// first time, from the canvas's top-left corner, in pixels: under the
/// capsule.
pub const WHITEBOARD_FIRST_VIEW_MARGIN: f32 = 120.;
/// Height of the capsule over a board: its path, its title and its star.
pub const BOARD_CAPSULE_HEIGHT: f32 = 36.;
/// Rounding of its corners, and of the sidebar over a board.
pub const BOARD_CAPSULE_RADIUS: f32 = 12.;
/// The longest title it shows whole.
pub const BOARD_CAPSULE_TITLE_WIDTH: f32 = 320.;

// --- Elements, in canvas units unless said otherwise ---

/// Thickness of a shape's outline, of an arrow and of a table's lines.
pub const BOARD_OUTLINE_WIDTH: f32 = 1.5;
pub const BOARD_ARROW_WIDTH: f32 = 2.;
/// Corner radius of a square shape, a section, a table and an image.
pub const BOARD_SHAPE_RADIUS: f32 = 6.;
/// Corner radius of a sticky note: paper, almost square.
pub const BOARD_NOTE_RADIUS: f32 = 2.;
pub const BOARD_SECTION_RADIUS: f32 = 10.;
/// Height of a pill placed with a click: wide and low.
pub const BOARD_PILL_HEIGHT: f32 = 54.;
/// Text inside a shape, a table's cell, a section's title and an arrow's
/// label.
/// How wide a free text gets before it wraps by itself, in canvas units.
pub const BOARD_TEXT_WRAP_WIDTH: f32 = 720.;
pub const BOARD_SHAPE_TEXT_SIZE: f32 = 16.;
pub const BOARD_CELL_TEXT_SIZE: f32 = 14.;
pub const BOARD_SECTION_TITLE_SIZE: f32 = 18.;
pub const BOARD_LABEL_TEXT_SIZE: f32 = 14.;
/// Line height of every text on a board, as a share of its size.
pub const BOARD_LINE_HEIGHT: f32 = 1.35;
/// Space between a cell's edge and its text.
pub const BOARD_CELL_PADDING: f32 = 8.;
/// The widest label of an arrow before it wraps.
pub const BOARD_LABEL_MAX_WIDTH: f32 = 216.;
/// The longest side of an image just placed.
pub const BOARD_IMAGE_MAX_SIDE: f32 = 486.;
/// The title and the text of a page shown by its content.
pub const BOARD_PAGE_PADDING: f32 = 24.;
/// The share of a page's width its cover is high, when the page is read on a
/// board: as on the page itself, a wide band.
pub const BOARD_PAGE_COVER_SHARE: f32 = 0.3;
/// The closest marks of a pattern cover seen from afar, in pixels: closer,
/// they would be a grey block, and thousands of them.
pub const BOARD_PAGE_COVER_CLOSEST_MARKS: f32 = 6.;
pub const BOARD_PAGE_TITLE_SIZE: f32 = 26.;
pub const BOARD_PAGE_TEXT_SIZE: f32 = 14.;
/// The rows of a database shown by its content, and its other parts.
pub const BOARD_DATABASE_ROW_HEIGHT: f32 = 32.;
pub const BOARD_DATABASE_TITLE_HEIGHT: f32 = 44.;
pub const BOARD_DATABASE_TABS_HEIGHT: f32 = 36.;
pub const BOARD_DATABASE_PADDING: f32 = 14.;
pub const BOARD_DATABASE_CARD_WIDTH: f32 = 180.;

// --- Handles and tools, in pixels whatever the zoom ---

/// Side of the square handles that resize an element, and diameter of the
/// dots that start an arrow or move its ends.
pub const BOARD_HANDLE_SIZE: f32 = 9.;
pub const BOARD_KNOB_SIZE: f32 = 11.;
/// How far outside the element the dots starting an arrow sit.
pub const BOARD_ARROW_DOT_DISTANCE: f32 = 18.;
/// An element smaller than this on screen shows no dots under the pointer.
pub const BOARD_ARROW_DOTS_MIN_SIDE: f32 = 36.;
/// Thickness of the outline of a selected element.
pub const BOARD_SELECTION_WIDTH: f32 = 1.5;
/// How near a line must be pressed to be taken.
pub const BOARD_PRESS_MARGIN: f32 = 6.;
/// Height of the buttons of the toolbar and of the style bar, and the size
/// of their icons.
pub const BOARD_TOOL_SIZE: f32 = 34.;
pub const BOARD_STYLE_BUTTON_SIZE: f32 = 28.;
pub const BOARD_TOOL_ICON_SIZE: f32 = 18.;
/// The small tools of the shapes used most: two of them, one above the
/// other, are about as high as the others.
pub const BOARD_SMALL_TOOL_WIDTH: f32 = 26.;
pub const BOARD_SMALL_TOOL_HEIGHT: f32 = 19.;
pub const BOARD_SMALL_TOOL_ICON_SIZE: f32 = 13.;
/// Width of the narrow button that lists all the tools of a group.
pub const BOARD_LIST_BUTTON_WIDTH: f32 = 16.;
/// The space between a button of the toolbar and the list of the documents
/// above it, and how far this list starts to its left.
pub const BOARD_TOOL_LIST_GAP: f32 = 13.;
pub const BOARD_DOCUMENT_LIST_SHIFT: f32 = 50.;
/// The sticky note tool: its button, as wide as this, the side of each note
/// drawn on it, and how far the one behind sticks out.
pub const BOARD_NOTE_TOOL_WIDTH: f32 = 42.;
pub const BOARD_NOTE_TOOL_SIDE: f32 = 23.;
pub const BOARD_NOTE_TOOL_SHIFT: f32 = 4.;
/// The buttons of the tablet mode's bar, big enough for a finger, and their
/// icons.
pub const BOARD_INK_TOOL_SIZE: f32 = 44.;
pub const BOARD_INK_ICON_SIZE: f32 = 22.;
/// The dots standing for the five sizes of a pen, from the thinnest.
pub const BOARD_SIZE_DOTS: [f32; 5] = [3., 5., 8., 12., 17.];
/// Space between the selection and its style bar.
pub const BOARD_STYLE_BAR_GAP: f32 = 34.;
/// Diameter of a colour in the style bar.
pub const BOARD_SWATCH_SIZE: f32 = 20.;
/// Space kept around what F frames.
pub const BOARD_FRAME_MARGIN: f32 = 90.;

/// How far an arrow key moves the selection, in canvas units; with Shift, a
/// whole step of the grid.
pub const BOARD_NUDGE: f32 = 4.;

/// Width of the pen's and the highlighter's lines, in canvas units.
pub const BOARD_PEN_WIDTH: f32 = 3.;
pub const BOARD_HIGHLIGHTER_WIDTH: f32 = 18.;
/// The thinnest and the widest line of each pen in the tablet mode, in
/// canvas units.
pub const BOARD_PEN_WIDTHS: (f32, f32) = (1., 14.);
pub const BOARD_HIGHLIGHTER_WIDTHS: (f32, f32) = (6., 40.);
pub const BOARD_FINE_LINER_WIDTHS: (f32, f32) = (1., 8.);
/// The same for the eraser, in pixels.
pub const BOARD_ERASER_WIDTHS: (f32, f32) = (6., 60.);
/// How opaque a see-through ink is.
pub const BOARD_SEE_THROUGH_INK: f32 = 0.35;
/// How opaque the bright inks of the highlighter are.
pub const BOARD_HIGHLIGHTER_INK: f32 = 0.5;
/// How opaque one layer of a pencil's ink is: its grain is several, one over
/// another.
pub const BOARD_PENCIL_INK: f32 = 0.5;
/// How near the eraser erases, in pixels.
pub const BOARD_ERASER_RADIUS: f32 = 8.;

/// How near a line drawn by hand must be pressed to be taken: more than the
/// other lines, as it is thin and never straight.
pub const BOARD_STROKE_PRESS_MARGIN: f32 = 12.;
/// How far around the end of an arrow the dots it can hold on show, and
/// take it when it is released.
pub const BOARD_SNAP_REACH: f32 = 48.;
/// The radius of those dots, and what the one aimed at gains.
pub const BOARD_SNAP_DOT_RADIUS: f32 = 4.;
pub const BOARD_AIMED_DOT_GROWTH: f32 = 3.;
/// How far from what they go around the passing outlines are, and how
/// round.
pub const BOARD_OUTLINE_DISTANCE: f32 = 5.;
pub const BOARD_OUTLINE_RADIUS: f32 = 6.;

/// How long a dot or an outline takes to pop up, and to go.
pub const GROWTH_MILLIS: u64 = 220;
pub const SHRINK_MILLIS: u64 = 120;
