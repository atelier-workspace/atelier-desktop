//! The page on screen (ADR 0048): what the editor shows of one document,
//! and where the user is in it. The caret and the selections, the block
//! list and its layouts, the drags, the cover being moved, the tables'
//! sideways scroll, the selected rows, the cards' lifts…
//!
//! The editor keeps the window's state itself (the workspace, the history,
//! the sidebar, the settings, the saving), and the floating menus, one at
//! a time for the whole window. Moving the page's state here is the first
//! step toward two panes, the page and a side panel, each with its own
//! `Pane`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use atelier_core::{
    BlockId, Caret, DocumentId, PageCover, PageIcon, SelectOptionId, TextStyle, ViewsOwner,
};
use gpui::{Bounds, ListAlignment, ListOffset, ListState, Pixels, px};

use super::block_drag::BlockDrag;
use super::block_selection::{BlockSelection, Marquee, PendingMarquee};
use super::{
    BLOCK_LIST_OVERDRAW, BlockLayouts, ListItem, block_flash, card_drag, caret_motion, column_drag,
    column_resize, material, option_drag, page_cover, row_selection, whiteboard_view,
};
use crate::navigation::ScrollPlace;

/// The state of the page on screen. See the module's doc.
pub(super) struct Pane {
    /// The page the page's code works on (cursor, blocks, menus): the
    /// current document when it is a page, the last page shown while a
    /// whiteboard is shown. Always a loaded page of the workspace (see
    /// [`Editor::keep_open_documents_valid`]).
    pub(super) shown_page: DocumentId,
    /// The whiteboard shown instead of a page, if any.
    pub(super) whiteboard: Option<whiteboard_view::WhiteboardView>,
    /// Where the cursor is (block + byte offset).
    pub(super) caret: Caret,
    /// Other end of the selection, in the cursor's block. When it equals
    /// `caret.offset`, nothing is selected.
    pub(super) selection_anchor: usize,
    /// Text being composed by the IME (dead keys for accents, Japanese
    /// input…). It is shown underlined until the user confirms it.
    pub(super) marked_range: Option<Range<usize>>,
    /// Horizontal position kept during a series of Up/Down presses, so the
    /// cursor doesn't drift left when crossing short lines.
    pub(super) preferred_x: Option<Pixels>,
    /// True while the mouse button is held down for a drag selection.
    pub(super) is_selecting: bool,
    /// Whole blocks selected (Escape, Shift+arrows, a drag across blocks):
    /// the cursor is hidden and keys act on them. Cleared whenever the
    /// cursor moves (see [`Editor::set_caret`]).
    pub(super) block_selection: Option<BlockSelection>,
    /// The blocks being dragged by their handle, and where they would land.
    pub(super) block_drag: Option<BlockDrag>,
    /// While files from another app are dragged over the page: the block
    /// they would go above, where the drop line is drawn.
    pub(super) file_drop_before: Option<usize>,
    /// A block just placed (dropped, pasted) that the page scrolls to.
    pub(super) placed_reveal: Option<super::placed_reveal::PlacedReveal>,
    /// Whether the files dragged over the page hold an image the workspace
    /// keeps: "Add cover" then lights up.
    pub(super) dragged_files_hold_an_image: bool,
    /// The selection rectangle being drawn from the page margin, if any.
    pub(super) marquee: Option<Marquee>,
    /// A press on an empty part of the page, until it is a click or a
    /// selection rectangle.
    pub(super) pending_marquee: Option<PendingMarquee>,
    /// The last press became a rectangle: its release is not a click.
    pub(super) press_became_marquee: bool,
    /// Styles turned on (`true`) or off for the next typed text, by a style
    /// shortcut with only a cursor; forgotten when the cursor moves.
    pub(super) pending_styles: Vec<(TextStyle, bool)>,
    /// The icon and cover of the open page at the last frame: the title's
    /// row changes height when one appears or goes.
    pub(super) listed_header: (Option<PageIcon>, Option<PageCover>),
    /// How many cards each board column shows (see `board`), once "Load
    /// more" was clicked; by database and column option.
    pub(super) board_card_limits: HashMap<(ViewsOwner, Option<SelectOptionId>), usize>,
    /// How many cards each gallery shows (see `gallery`), once "Load more"
    /// was clicked.
    pub(super) gallery_card_limits: HashMap<ViewsOwner, usize>,
    /// The open page's cover being repositioned, if any.
    pub(super) cover_reposition: Option<page_cover::CoverReposition>,
    /// The width of the cover's frame at the last frame.
    pub(super) cover_frame_width: Rc<Cell<Pixels>>,
    /// The cover drawn at the last frame, and for which page: the cover a
    /// new page's cover fades in over.
    pub(super) last_cover: Option<page_cover::LastCover>,
    /// A new page's cover fading in, if any.
    pub(super) cover_fade: Option<page_cover::CoverFade>,
    /// Where the open page's cover image is on screen in this frame, for
    /// the paper over it.
    pub(super) cover_image_bounds: material::ScreenBounds,
    /// Where the open page's cover frame is on screen in this frame.
    pub(super) cover_frame_bounds: material::ScreenBounds,
    /// Where the block list was on screen at the last frame, read at the
    /// start of each frame: the menus' paper reads it while the list lays
    /// out its blocks, when the list itself can't be read.
    pub(super) page_viewport: Bounds<Pixels>,
    /// Where the block list is scrolled to, read at the start of each
    /// frame, for the same reason.
    pub(super) page_scroll_top: ListOffset,
    /// How many times "Load more" was clicked under each view block of
    /// the page (see `inline_database`): each click shows its view's
    /// "Rows shown" again.
    pub(super) inline_row_loads: HashMap<ViewsOwner, usize>,
    /// The rows added with "+ New page" under each view block since the
    /// page opened: the block keeps showing them after its rows, even
    /// past its "Rows shown" (see `inline_database`).
    pub(super) kept_new_rows: HashMap<ViewsOwner, Vec<DocumentId>>,
    /// Where each view block and its table's rows started on screen at
    /// the last frame: a block draws only its rows near the screen (see
    /// `inline_database`).
    pub(super) view_block_tops: Rc<RefCell<HashMap<ViewsOwner, ViewBlockTops>>>,
    /// Where to show the page from once its list holds its items: the
    /// place a step of the history was left at (ADR 0049).
    pub(super) pending_scroll_place: Option<ScrollPlace>,
    /// The selected blocks with their children, computed once per frame and
    /// read while drawing the list (empty when no block is selected).
    pub(super) selected_blocks: Range<usize>,
    /// How far the open database's table is scrolled sideways (the page
    /// itself scrolls up and down).
    pub(super) table_scroll_x: HashMap<ViewsOwner, Pixels>,
    /// How far each table of the page is scrolled sideways, when it is
    /// wider than the page (see `table_blocks`).
    pub(super) table_block_scroll: HashMap<BlockId, Pixels>,
    /// How much width the page gave each of its tables in the last frame.
    pub(super) table_block_widths: super::table_blocks::TableWidths,
    /// The rows selected with their box, in the order they were picked
    /// (see the `row_selection` module). Cleared when another page opens.
    pub(super) selected_rows: Vec<DocumentId>,
    /// The last row whose box or checkbox was clicked, and its table:
    /// where a Shift+click's range starts (see `row_selection`).
    pub(super) last_clicked_row: Option<(ViewsOwner, DocumentId)>,
    /// Rows being dragged by their handle.
    pub(super) row_drag: Option<row_selection::RowDrag>,
    /// A board's card being dragged.
    pub(super) card_drag: Option<card_drag::CardDrag>,
    /// Where the boards' columns and cards were drawn in the last frame.
    pub(super) board_bounds: card_drag::SharedBoardBounds,
    /// A table column whose edge is being dragged.
    pub(super) column_resize: Option<column_resize::ColumnResize>,
    /// A table column (or its line in the view menu) being dragged to
    /// another place.
    pub(super) column_drag: Option<column_drag::ColumnDrag>,
    /// Where the header cells and the view menu's property lines were
    /// drawn in the last frame, for that drag.
    pub(super) column_drag_bounds: column_drag::ColumnDragBounds,
    /// The option of a property being dragged to another place.
    pub(super) option_drag: Option<option_drag::OptionDrag>,
    /// The lines of options drawn, which a dragged one can land between.
    pub(super) option_drag_bounds: option_drag::OptionDragBounds,
    /// Where the table's rows were drawn in the last frame, for the drag.
    pub(super) table_row_bounds: row_selection::TableRowsBounds,
    /// How wide a full-page gallery was drawn in the last frame: its
    /// lines have as many columns as fit in it (see `gallery`).
    pub(super) gallery_width: Rc<Cell<Option<Pixels>>>,
    /// The height of each gallery's cards, kept while nothing it depends
    /// on changes (see `card_heights`).
    pub(super) gallery_card_heights:
        std::cell::RefCell<HashMap<ViewsOwner, super::card_heights::KeptCardHeight>>,
    /// For each block of the open page, whether it is hidden in a closed
    /// toggle: computed once per frame, read while drawing the list.
    pub(super) hidden_blocks: Vec<bool>,
    /// How the cursor blinks and glides (see `caret_motion`).
    pub(super) caret_motion: caret_motion::CaretMotion,
    /// The block flashing after a search result was opened (see
    /// `block_flash`).
    pub(super) block_flash: Option<block_flash::BlockFlash>,
    /// How the cursor is drawn in this frame, set before the blocks are.
    pub(super) caret_look: caret_motion::CaretLook,
    /// Layout of each block drawn in the last frame (`None` for blocks off
    /// screen, which are not laid out at all).
    pub(super) block_layouts: BlockLayouts,
    /// What the floating sidebar shows of the links to sub-pages drawn in
    /// the last frame.
    pub(super) page_link_smudges: material::PageLinkSmudges,
    /// The scrolling list of the open page's blocks: only the visible ones
    /// are built and laid out, so a page of 50,000 blocks costs about the
    /// same as a short one. Its items are the blocks, then the empty area
    /// under them (the "tail").
    pub(super) block_list: ListState,
    /// The page and the items the list was last told about, to tell it
    /// exactly which items changed (see [`Editor::sync_block_list`]).
    pub(super) listed_page: DocumentId,
    pub(super) listed_items: Vec<ListItem>,
    /// Whether the next frame must scroll to show the cursor (set when the
    /// cursor moves, cleared once handled).
    pub(super) reveal_caret: bool,
    /// Same, for the frame being built: read while drawing the blocks.
    pub(super) reveal_caret_in_frame: bool,
}

/// Where a view block and its table's rows started on screen, drawn at
/// the last frame. Their difference is where the rows start in the block.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct ViewBlockTops {
    pub(super) block_top: Option<Pixels>,
    pub(super) rows_top: Option<Pixels>,
}

impl Pane {
    /// A pane showing `shown_page`, the caret at `caret`, nothing selected
    /// or moving.
    pub(super) fn new(start_page: DocumentId, caret: Caret) -> Self {
        Self {
            shown_page: start_page,
            whiteboard: None,
            caret,
            selection_anchor: caret.offset,
            marked_range: None,
            preferred_x: None,
            is_selecting: false,
            block_selection: None,
            block_drag: None,
            file_drop_before: None,
            placed_reveal: None,
            dragged_files_hold_an_image: false,
            marquee: None,
            pending_marquee: None,
            press_became_marquee: false,
            pending_styles: Vec::new(),
            listed_header: (None, None),
            board_card_limits: HashMap::new(),
            gallery_card_limits: HashMap::new(),
            cover_reposition: None,
            cover_frame_width: Rc::default(),
            last_cover: None,
            cover_fade: None,
            cover_image_bounds: Rc::default(),
            cover_frame_bounds: Rc::default(),
            page_viewport: Bounds::default(),
            page_scroll_top: ListOffset::default(),
            inline_row_loads: HashMap::new(),
            kept_new_rows: HashMap::new(),
            view_block_tops: Rc::default(),
            pending_scroll_place: None,
            selected_blocks: 0..0,
            table_scroll_x: HashMap::new(),
            table_block_scroll: HashMap::new(),
            table_block_widths: Rc::default(),
            selected_rows: Vec::new(),
            last_clicked_row: None,
            row_drag: None,
            card_drag: None,
            board_bounds: Rc::default(),
            column_resize: None,
            column_drag: None,
            column_drag_bounds: Rc::default(),
            option_drag: None,
            option_drag_bounds: Rc::default(),
            table_row_bounds: Rc::default(),
            gallery_width: Rc::default(),
            gallery_card_heights: std::cell::RefCell::default(),
            hidden_blocks: Vec::new(),
            caret_motion: caret_motion::CaretMotion::default(),
            block_flash: None,
            caret_look: caret_motion::CaretLook {
                opacity: 1.,
                glide: None,
                is_in_code: false,
            },
            block_layouts: Rc::default(),
            page_link_smudges: Rc::default(),
            block_list: ListState::new(0, ListAlignment::Top, px(BLOCK_LIST_OVERDRAW)),
            listed_page: start_page,
            listed_items: Vec::new(),
            reveal_caret: false,
            reveal_caret_in_frame: false,
        }
    }
}
