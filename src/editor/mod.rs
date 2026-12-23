//! The editor window: a sidebar with the tree of documents, a top bar with
//! back and forward buttons and a breadcrumb, and the open document: a
//! page's blocks, a database's views, or a whiteboard.
//!
//! - One [`Editor`] owns the [`Workspace`] and receives every keyboard and
//!   text input event for the open page. The state of the page on screen
//!   (the caret, the selections, the block list, the drags…) is in its
//!   `pane` (see `pane`, ADR 0048); the window's state is in the editor. Each change to the page goes
//!   through [`Workspace::edit_page`], which keeps the sidebar's index up to
//!   date. The cursor ([`Caret`]) lives in
//!   one block at a time, and so does a text selection; several blocks are
//!   selected as whole blocks instead (`block_selection`).
//! - The editor contains **no editing rules**: when the user presses Enter, it
//!   calls [`Page::split`] from `atelier-core` and moves the cursor where the
//!   core says. This file is only about input and drawing.
//! - Each block is drawn as wrapped text ([`StyledText`]) with a transparent
//!   [`canvas`] on top. The canvas runs right after the text has been laid
//!   out, so it knows where every character is: it draws the cursor, and
//!   saves the layout so that mouse clicks, Up/Down arrows and the IME popup
//!   can turn pixels into text offsets.
//! - The core counts text positions in UTF-8 bytes; the operating system's
//!   text input (IME) counts in UTF-16 units. The "IME" section at the bottom
//!   converts between the two.
//! - `block_selection`: selecting whole blocks, and what keys do to them;
//! - `block_drag`: dragging blocks by their ⋮⋮ handle;
//! - `block_flash`: the flash of the block a search result leads to;
//! - `navigation_gestures`: the trackpad's swipe and the mouse's back and
//!   forward buttons;
//! - `block_menu`: the menu of a ⋮⋮ click or a right-click on a block;
//! - `notice`: the bar that shows errors (a page that can't be opened…);
//! - `pane`: the state of the page on screen (ADR 0048);
//! - `side_panel`: a row opened on the right, over the page (ADR 0048);
//! - `read_only_banner`: the bar of a read-only workspace (a newer
//!   Atelier's, ADR 0039), whose edits are all refused;
//! - `notification_card`: a card in the corner that tells about something
//!   new ("Atelier was updated", with "What's new");
//! - `text_styles`: Cmd+B, Cmd+I, Cmd+U, Cmd+Shift+S and Cmd+E on text;
//! - `link_editor`: web links (Cmd+K, pasting an address, Cmd+click);
//! - `page_history`: the history window of a page (ADR 0079);
//! - `page_palette`: the search of pages (Cmd+K) and "Move to";
//! - `omnisearch`: what Cmd+K searches: titles and content, with filters;
//! - `inline_objects`: how mentions and equations are drawn in the text,
//!   and clicks on them;
//! - `mentions`: the `@` menu and the backlinks;
//! - `equation_editor`: inline equations (Cmd+Shift+E, the source field);
//! - `date_editor`: the panel a click on a date opens;
//! - `hover_trail`: hover highlights that fade, leaving a short trail;
//! - `icon_picker`: a page's icon (emoji or symbol) and its picker;
//! - `sidebar_keyboard`: the keyboard in the tree (arrows, copy, paste,
//!   duplicate);
//! - `sidebar_drag`: reorganizing the tree of pages by dragging them;
//! - `document_drop`: carrying a document between the tree and the open
//!   document (a page block or a card to the tree, a row of the tree to the
//!   open page, whiteboard or database);
//! - `page_cover`: a page's cover (an image or a pattern);
//! - `cover_picker`: the panel choosing a cover (pattern, local file);
//! - `cover_pattern`: drawing the dot grid and graph paper covers;
//! - `settings`: the Settings panel (Cmd+,), the workspace's settings;
//! - `trash`: the trash panel, the bar of a trashed page, and the
//!   confirmation before deleting for good;
//! - `sidebar`: the sidebar and the top bar;
//! - `workspace_name`: the workspace's name, renamed in place;
//! - `sidebar_motion`: how the sidebar hides, floats and pins (Cmd+S);
//! - `sidebar_folds`: the two-beat animation of unfolding a page in the tree;
//! - `material`: the app's dotted background and the sidebar's frost;
//! - `emoji_colors`: the main color of an emoji, for that frost;
//! - `table`: the table of a database page, and the properties of its rows;
//! - `cell_editing`: editing a database cell in place, and the keyboard
//!   going to fields outside the page;
//! - `property_menu`: the menu of a database property (its header);
//! - `option_drag`: reordering a property's options by dragging;
//! - `column_drag`: reordering a view's columns by dragging a header cell or
//!   a property's line in the view menu;
//! - `column_resize`: resizing a table's columns by their header's edge;
//! - `view_menu`: the menu of a database view (its settings button);
//! - `row_selection`: selecting a table's rows, and dragging them to
//!   reorder them;
//! - `text_field`: a single-line text field (cells, property names);
//! - `whiteboard_view`: a whiteboard shown in the window: its canvas, its
//!   cards, its title and its toolbar (ADR 0025).

mod atelier;
mod atelier_settings;
mod backups;
mod block_drag;
mod block_flash;
mod block_menu;
mod block_selection;
mod board;
mod card_drag;
mod card_heights;
mod card_lift;
mod caret_motion;
pub(crate) use caret_motion::{blink_opacity, until_next_fade};
mod cell_editing;
mod code_edges;
mod column_drag;
mod column_resize;
mod cover_pattern;
mod cover_picker;
mod database_lock;
mod date_editor;
mod decoded_images;
mod document_drop;
mod drag_label;
mod edge_scroll;
mod emoji_colors;
mod equation_blocks;
mod equation_editor;
mod equation_render;
mod export_screen;
mod favourites;
mod feedback;
mod file_blocks;
mod gallery;
mod growth;
mod hover_trail;
mod icon_picker;
mod image_blocks;
mod import_dialog;
mod import_screen;
pub(crate) use import_screen::{ImportSource, PendingImport};
mod inline_database;
mod inline_objects;
mod link_editor;
mod linked_images;
mod linked_pages;
mod material;
pub(crate) use material::full_background;
mod link_card;
mod media_pill;
mod mentions;
mod menu;
mod motion;
mod navigation_gestures;
mod new_tab_page;
mod notice;
mod notification_card;
mod omnisearch;
mod option_drag;
mod page_cover;
mod page_history;
mod page_menu;
mod page_palette;
mod pairing_request;
mod pane;
mod panel_motion;
mod panel_resize;
mod placed_reveal;
mod preview_resize;
mod property_menu;
mod read_only_banner;
mod reminders;
mod row_menu;
mod row_selection;
mod scroll_anchor;
mod scroll_axis;
mod settings;
mod settings_header;
mod shortcuts_screen;
mod side_panel;
mod sidebar;
mod sidebar_drag;
mod sidebar_folds;
mod sidebar_keyboard;
mod sidebar_motion;
mod sidebar_pills;
mod sync;
mod sync_panel;
mod sync_settings;
mod tab_bar;
mod table;
mod table_blocks;
#[cfg(test)]
pub(crate) mod test_support;
mod text_field;
mod text_menu;
mod text_styles;
mod toast;
mod tooltip;
mod transfer_status;
mod trash;
mod updates_settings;
mod view_cache;
mod view_filters;
mod view_menu;
mod view_sorts;
mod whiteboard_clipboard;
mod whiteboard_documents;
mod whiteboard_elements;
mod whiteboard_gestures;
mod whiteboard_ink;
mod whiteboard_marks;
mod whiteboard_menu;
mod whiteboard_opening;
mod whiteboard_options;
mod whiteboard_panning;
mod whiteboard_pens;
mod whiteboard_previews;
mod whiteboard_scenes;
mod whiteboard_siblings;
mod whiteboard_spawn;
mod whiteboard_strokes;
mod whiteboard_style_bar;
mod whiteboard_tablet;
mod whiteboard_text;
mod whiteboard_textures;
mod whiteboard_tools;
mod whiteboard_top_bar;
#[cfg(test)]
mod whiteboard_ui_tests;
mod whiteboard_view;
mod whiteboard_zoom;
mod workspace_name;
mod workspace_switcher;

pub(crate) use backups::backup_folder_of;
pub(crate) use page_cover::read_image_file;
pub(crate) use sync::computer_name;
pub(crate) use trash::seconds_since_1970;

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

use atelier_core::{
    AssetId, Block, BlockId, BlockKind, CalendarDate, Caret, CloseError, DocumentId, DocumentKind,
    EditKind, ImportDestination, LayerMove, Page, PageCaret, PageDeletion, Property, TextMark,
    TextStyle, TimeOfDay, ViewId, ViewsOwner, Workspace, blocks_from_markdown, decode_blocks,
    next_boundary, next_word_end, previous_boundary, previous_word_start,
};
use gpui::{
    Action, AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler,
    EntityInputHandler, FocusHandle, Focusable, Font, FontStyle, FontWeight, Hitbox,
    HitboxBehavior, Hsla, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, NavigationDirection, Pixels, Point, ScrollEvent, ScrollHandle, SharedString,
    StrikethroughStyle, StyledText, Task, TextLayout, TextRun, UTF16Selection, UnderlineStyle,
    Window, actions, anchored, canvas, deferred, div, fill, font, list, point, prelude::*, px,
    size, svg,
};

use crate::navigation::NavigationHistory;
use crate::perf;
use crate::theme;
use crate::window_frame;
use block_menu::BlockMenu;
use date_editor::DateEditor;
use equation_editor::EquationEditor;
use icon_picker::{DisplayedIcon, IconPicker, PAGE_HEADER_GROUP, displayed_icon};
use inline_objects::InlineObject;
use link_editor::LinkEditor;
use mentions::MentionMenu;
use page_menu::PageMenu;
use page_palette::PagePalette;
use row_menu::{CopiedRows, RowCopy, RowMenu};
use settings::SettingsPanel;
use sidebar_drag::{SidebarDrag, SidebarRowsBounds};
use sidebar_folds::SidebarFolds;
use sidebar_motion::SidebarMotion;
use text_field::{FieldKey, TextField};
use text_menu::TextMenuPopup;
use trash::Confirmation;

actions!(
    editor,
    [
        Backspace,
        Delete,
        DeleteWordBackward,
        DeleteWordForward,
        DeleteToBlockStart,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        BlockStart,
        BlockEnd,
        SelectToBlockStart,
        SelectToBlockEnd,
        SelectAll,
        Enter,
        InsertLineBreak,
        Escape,
        Copy,
        Cut,
        Paste,
        ToggleTodo,
        TurnIntoText,
        TurnIntoHeading1,
        TurnIntoHeading2,
        TurnIntoHeading3,
        TurnIntoTodo,
        TurnIntoBulleted,
        TurnIntoNumbered,
        TurnIntoToggle,
        ShowCharacterPalette,
        GoBack,
        GoForward,
        Undo,
        Redo,
        Indent,
        Outdent,
        SelectBlockUp,
        SelectBlockDown,
        DuplicateBlocks,
        OpenBlockMenu,
        MoveBlocksUp,
        MoveBlocksDown,
        ToggleBold,
        ToggleItalic,
        ToggleUnderline,
        ToggleStrikethrough,
        NewTab,
        CloseTab,
        ReopenTab,
        NextTab,
        PreviousTab,
        SelectTab1,
        SelectTab2,
        SelectTab3,
        SelectTab4,
        SelectTab5,
        SelectTab6,
        SelectTab7,
        SelectTab8,
        SelectLastTab,
        NewPage,
        NewDatabase,
        NewWhiteboard,
        ToggleInlineCode,
        EditLink,
        ToggleEquation,
        ToggleSettings,
        ToggleSidebar,
        OpenPageHistory,
        ShowKeyboardShortcuts,
        ReportBug,
        SuggestIdea,
        OpenInFullPage,
        TakePointer,
        TakeText,
        TakeRectangle,
        TakeEllipse,
        TakeArrow,
        TakeLine,
        TakeStickyNote,
        TakeSection,
        TakeTable,
        TakePen,
        TakePencil,
        TakeHighlighter,
        TakeEraser,
        AddSiblingLeft,
        AddSiblingRight,
        AddSiblingAbove,
        AddSiblingBelow,
        FrameSelection,
        ZoomInOnBoard,
        ZoomOutOnBoard,
        ZoomBoardToFullSize,
    ]
);

/// Text layout of each block from the last frame (`None` for blocks without
/// text: dividers and page blocks).
///
/// Shared between the editor and the paint step of each block: painting fills
/// it, and the mouse and arrow-key handlers read it to convert between pixel
/// positions and text offsets.
type BlockLayouts = Rc<RefCell<Vec<Option<TextLayout>>>>;

/// How far beyond the visible area blocks are measured, in pixels: enough
/// that the height of the page around the screen is known, so scrolling
/// doesn't jump. Blocks are always drawn in the frame where they appear, so
/// text never shows up late, even when scrolling fast.
const BLOCK_LIST_OVERDRAW: f32 = 800.;

/// How long quitting may spend deleting unused images and files and giving
/// their space back, once the app is hidden (about 40 ms per photo). Short,
/// so opening the app again right after finds it closed; the rest waits for
/// the next quit.
const CLOSING_TIME_LIMIT: Duration = Duration::from_secs(1);

/// How long quitting may spend comparing saved pages with their sync
/// copies, once the app is hidden. Each quit starts at another page, so
/// short checks end up covering the workspace.
const SYNC_COPY_CHECK_TIME_LIMIT: Duration = Duration::from_millis(300);

/// Space between the top of the page and its icon or title.
const PAGE_TOP_PADDING: f32 = 48.;

/// The hover group of a page row: hovering the row shows its drag handle.
const DRAG_HANDLE_GROUP: &str = "block-row";

/// Height of the empty area under the last block (a click there adds a
/// paragraph).
const PAGE_TAIL_HEIGHT: f32 = 240.;

/// Margin kept between the cursor and the top or bottom edge of the page
/// when the page scrolls to show it.
const CARET_SCROLL_MARGIN: f32 = 40.;

/// State of the `/` menu while it is open.
struct SlashMenu {
    /// Block where `/` was typed.
    block_index: usize,
    /// Byte offset of the `/` character. The text between it and the cursor
    /// is the search query (`/tod` → `"tod"`).
    slash_offset: usize,
    /// Position of the highlighted item in the filtered list.
    highlighted_item: usize,
}

/// One choice of the `/` menu: a block type, or a new sub-page (which the
/// workspace creates, so it isn't a plain block type).
#[derive(Clone, Copy, Debug, PartialEq)]
enum SlashMenuItem {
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

impl SlashMenuItem {
    /// Every item, in menu order: "Page" comes right after "Text".
    fn all() -> Vec<SlashMenuItem> {
        // A web address is pasted as a link, inside any text: the URL
        // block is only reached by "Turn into".
        let mut items: Vec<SlashMenuItem> = BlockKind::MENU
            .into_iter()
            .filter(|kind| *kind != BlockKind::Url)
            .map(SlashMenuItem::Block)
            .collect();
        items.insert(1, SlashMenuItem::NewPage);
        items.insert(2, SlashMenuItem::NewTable);
        items.insert(3, SlashMenuItem::NewInlineDatabase);
        items.insert(4, SlashMenuItem::NewDatabase);
        items.insert(5, SlashMenuItem::NewImage);
        items.insert(6, SlashMenuItem::NewLinkedImage);
        items.insert(7, SlashMenuItem::NewFile);
        items.insert(8, SlashMenuItem::NewWhiteboard);
        items.insert(9, SlashMenuItem::NewWhiteboardPreview);
        items.push(SlashMenuItem::Import);
        items
    }

    fn label(self) -> &'static str {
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

    fn keywords(self) -> &'static str {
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
            SlashMenuItem::NewPage
            | SlashMenuItem::NewTable
            | SlashMenuItem::NewDatabase
            | SlashMenuItem::NewInlineDatabase
            | SlashMenuItem::NewImage
            | SlashMenuItem::NewLinkedImage
            | SlashMenuItem::NewFile
            | SlashMenuItem::NewWhiteboard
            | SlashMenuItem::NewWhiteboardPreview
            | SlashMenuItem::Import => "",
        }
    }
}

/// What one item of the scrolling list shows. The list holds the open
/// page's blocks, then, for a database, its view tabs and its table
/// (header, rows, "+ New page"), then the empty area under everything (the "tail"). Each item is
/// known by what it shows, so the list can tell which items changed between
/// two frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListItem {
    Block(BlockId),
    /// The tabs of a database's views, with its settings and "New" buttons.
    ViewTabs(DocumentId),
    /// The header of a database's table.
    TableHeader(DocumentId),
    /// A row of a database's table, at this position among its shown rows.
    TableRow {
        database: DocumentId,
        row: DocumentId,
        index: usize,
    },
    /// "+ New page" under a database's rows.
    NewTableRow(DocumentId),
    /// A line of a database's gallery: `card_count` cards from the
    /// `first_card`-th one, in a grid of `columns` (the same for every
    /// line, worked out from the list's width when the items are made),
    /// with a fingerprint of what they show (so the list measures the line
    /// again when a card could change height).
    GalleryLine {
        database: DocumentId,
        first_card: usize,
        card_count: usize,
        columns: usize,
        content: u64,
    },
    /// "Load more" under a gallery showing only its first cards, with how
    /// many are hidden.
    GalleryLoadMore {
        database: DocumentId,
        hidden_count: usize,
    },
    /// A database's board, with a fingerprint of how many cards each
    /// column has (so the list measures it again when a card comes or
    /// goes, or changes column).
    Board {
        database: DocumentId,
        columns_fingerprint: u64,
    },
    /// The pages mentioning the open page, with how many there are (so the
    /// list measures it again when that changes).
    Backlinks(usize),
    Tail,
}

/// The editor window: owns the workspace, the navigation history, and the
/// cursor and selection in the open page.
pub struct Editor {
    /// Every page. The open page is changed through
    /// [`Workspace::edit_page`] only (see [`Editor::edit_page`]).
    workspace: Workspace,
    /// The closing steps have run (quitting, or closing the window): they
    /// never run twice.
    closing_steps_done: bool,
    /// Documents visited in this window; its current document is the one
    /// shown: a page (or a database), or a whiteboard.
    history: NavigationHistory,
    /// Follows the trackpad's two-finger swipe, to go back or forward
    /// (see `navigation_gestures`).
    swipe: navigation_gestures::SwipeTracker,
    /// Set by content that scrolls sideways (a table, a board, the
    /// whiteboard) when the scroll event being handled moved it, and by the
    /// parts that never swipe (the sidebar, the breadcrumb): the gesture is
    /// then theirs, not a swipe. Read and cleared by
    /// [`Editor::follow_swipe`], which hears the event last.
    scroll_moved_content_sideways: bool,
    /// Whether the window was in front at the last drawing: Space held over
    /// a board is forgotten when it goes to the back.
    window_was_active: bool,
    /// The swipe's arrow sliding back out after the fingers left.
    swipe_arrow_exit: Option<navigation_gestures::SwipeArrowExit>,
    /// How each board was framed when the user left it, for this session.
    whiteboard_cameras: HashMap<DocumentId, whiteboard_view::Camera>,
    /// The views of the whiteboard previews of the open page, by block: each
    /// keeps what its frame drew, so a frame redraws only what changed.
    whiteboard_previews: RefCell<HashMap<BlockId, whiteboard_view::WhiteboardView>>,
    /// A preview growing to the edges of its page, before its board opens.
    preview_growth: Option<whiteboard_previews::PreviewGrowth>,
    /// The drawing of each board a page previews, shared by its previews.
    preview_drawings: RefCell<HashMap<DocumentId, whiteboard_view::SharedDrawing>>,
    /// The preview the open board was opened from, to go back to it.
    preview_origin: Option<whiteboard_previews::PreviewOrigin>,
    /// The board shrinking back to its preview (see `whiteboard_previews`).
    preview_return: Option<whiteboard_previews::PreviewReturn>,
    /// The colours and the sizes of the whiteboards' pens, kept from one
    /// board to the next.
    board_pens: whiteboard_pens::BoardPens,
    /// The tablet's pen as it is now (see `tablet_input`).
    pen: crate::tablet_input::SharedPen,
    /// Fills `pen`, in the tablet mode only.
    tablet_input: Option<crate::tablet_input::TabletInput>,
    /// The pen while it writes, in the tablet mode.
    watched_pen: Option<whiteboard_tablet::WatchedPen>,
    /// The last shape taken that has no small tool of its own in the
    /// whiteboards' toolbar, for the session: it gets one.
    quick_shape: atelier_core::ShapeForm,
    /// How the cursor of the field that has the keyboard blinks.
    field_caret_motion: caret_motion::FieldCaretMotion,
    /// What every whiteboard does unless told otherwise.
    board_options: crate::preferences::BoardOptions,
    /// Pages whose sub-pages are shown in the sidebar.
    expanded_in_sidebar: HashSet<DocumentId>,
    /// Tells whether the editor has keyboard focus.
    focus_handle: FocusHandle,

    /// The page on screen: the document shown, the caret and selections,
    /// the block list, the drags, the tables' and cards' state (see `pane`).
    pane: pane::Pane,
    /// The pane not in place while the side panel is open: the panel's,
    /// or the page's while the panel's is in place (see `side_panel`).
    /// It stays a moment after the panel closes, while it slides out or
    /// grows into the page (see `parked_role`). `None` otherwise.
    parked_pane: Option<pane::Pane>,
    /// What the parked pane is: the open panel, a panel sliding out, or
    /// the page a panel is growing over.
    parked_role: side_panel::ParkedRole,
    /// How the side panel moves (see `panel_motion`).
    panel_motion: panel_motion::PanelMotion,
    /// Where the page's area was at the last frame: the side panel's edge
    /// snaps to the dot grid across it, and the page a panel grows over
    /// keeps its layout while it is covered.
    page_area_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The side panel's width as its edge was last dragged to, kept in
    /// this device's preferences; `None` covers half of the page.
    panel_width: Option<Pixels>,
    /// The side panel's edge being dragged (see `panel_resize`).
    panel_resize: Option<panel_resize::PanelResize>,
    /// The axis of the scroll gesture under way (see `scroll_axis`).
    scroll_axis: scroll_axis::ScrollAxisLock,
    /// The side panel's cover clearing up after a resize.
    panel_cover_unveil: Option<panel_resize::CoverUnveil>,
    /// Whether `pane` is the side panel's right now.
    panel_in_place: bool,
    /// Whether the side panel has the keyboard (it was pressed last).
    /// Whether the side panel is drawn in the centre of the page, over a
    /// veil, instead of on its right (a view's "Open pages in: Centre").
    panel_centred: bool,
    panel_has_focus: bool,
    /// The gallery and board cards lifting, lifted or settling (see
    /// `card_lift`).
    card_lifts: HashMap<card_lift::CardKey, card_lift::CardLift>,
    /// The row box under the pointer, and its table.
    hovered_row_box: Option<(ViewsOwner, DocumentId)>,
    /// The rows a Shift+click on the hovered box would select, shown
    /// lightly while Shift is held.
    row_range_preview: HashSet<DocumentId>,
    /// The block menu (⋮⋮ click or right-click), when open.
    block_menu: Option<BlockMenu>,
    /// The menu of a whiteboard preview's pill, while it is open.
    preview_menu: Option<whiteboard_previews::PreviewMenu>,
    /// The menu of an image's or a file's pill (see `media_pill`).
    /// The card of the link under the mouse (see `link_card`).
    link_card: Option<link_card::LinkCard>,
    media_menu: Option<media_pill::MediaMenu>,
    /// An image's or a file's edge being dragged (see `media_pill`).
    media_resize: Option<media_pill::MediaResize>,
    /// A preview's edge being dragged (see `preview_resize`).
    preview_resize: Option<preview_resize::PreviewResize>,
    /// The link field of Cmd+K, when open: it then receives the keyboard.
    link_editor: Option<LinkEditor>,
    /// The field to paste an image's address in (`/image from link`), when
    /// open: it then receives the keyboard.
    image_link_editor: Option<linked_images::ImageLinkEditor>,
    /// The pictures fetched from the web for linked images (ADR 0080).
    web_images: linked_images::WebImages,
    /// The device's preference: linked images are loaded from the web.
    linked_images_from_web: bool,
    /// The device's preference: linked images keep their full size.
    keep_full_size_images: bool,
    /// Sync with the workspace's other devices on this network (ADR 0083).
    sync: sync::DeviceSync,
    /// The equation field (Cmd+Shift+E, or a click on an equation), when
    /// open: it then receives the keyboard.
    equation_editor: Option<EquationEditor>,
    /// The date panel (a click on a date), when open: it then receives
    /// the keyboard.
    date_editor: Option<DateEditor>,
    /// The Settings panel (Cmd+,), when open: its field then receives the
    /// keyboard.
    settings_panel: Option<SettingsPanel>,
    /// The icon picker, when open: its search then receives the keyboard.
    icon_picker: Option<IconPicker>,
    /// A page pressed or dragged in the sidebar.
    sidebar_drag: Option<SidebarDrag>,
    /// The tree's row about to unfold under a carried document.
    pending_unfold: Option<document_drop::PendingUnfold>,
    /// In a read-only workspace, the pages whose toggles were opened or
    /// closed: the editor shows these copies instead of the saved pages,
    /// for this session only (the workspace keeps its toggles as saved).
    read_only_toggled_pages: HashMap<DocumentId, Page>,
    /// Whether the last press on a sidebar row became a drag: its click
    /// then does nothing.
    sidebar_press_dragged: bool,
    /// Where the sidebar's rows were drawn, for the drop place.
    sidebar_row_bounds: SidebarRowsBounds,
    /// The sidebar row the keyboard acts on, after a click on it.
    sidebar_keyboard_page: Option<DocumentId>,
    /// The pages selected in the sidebar with Shift+click.
    sidebar_selection: Vec<DocumentId>,
    /// The sidebar rows' hover highlights, fading after the mouse leaves.
    sidebar_hover_trail: hover_trail::HoverTrail<DocumentId>,
    /// The pills under a sidebar pinned over a whiteboard.
    sidebar_pills: sidebar_pills::SidebarPills,
    /// The hover highlights of the links to sub-pages in the page.
    page_link_hover_trail: hover_trail::HoverTrail<BlockId>,
    /// The hover highlights of menu buttons.
    menu_hover_trail: hover_trail::HoverTrail<menu::MenuButtonKey>,
    /// Cover images decoded for drawing, by asset.
    cover_images: HashMap<AssetId, page_cover::CoverImage>,
    /// Lays out and draws inline equations (see `equation_render`).
    equation_renderer: equation_render::EquationRenderer,
    /// The widths of an equation room's spaces, by font family, measured
    /// when a block in that font is drawn.
    room_spaces: RefCell<HashMap<&'static str, equation_render::RoomSpaces>>,
    /// The decoded images of image blocks (see `image_blocks`).
    decoded_images: decoded_images::DecodedImages,
    /// The rows each shown database view gives, kept until something
    /// changes (see `view_cache`).
    shown_rows_cache: view_cache::ViewCache<Vec<DocumentId>>,
    /// The columns each shown board gives, kept the same way.
    board_columns_cache: view_cache::ViewCache<Option<Vec<atelier_core::BoardColumn>>>,
    /// Counts the frames drawn: the decoded images drawn longest ago are
    /// forgotten first.
    frame_number: u64,
    /// The open cover picker, if any.
    cover_picker: Option<cover_picker::CoverPicker>,
    /// The page last copied from the sidebar (Cmd+C).
    copied_sidebar_page: Option<DocumentId>,
    /// Where this device's preferences are saved. `None` keeps them for this
    /// run only, as in tests.
    preferences_file: Option<crate::preferences::PreferencesFile>,
    /// Today, for the labels of dates (`@Tomorrow`) and what the `@` menu
    /// reads: taken again at each frame, so labels follow the days.
    today: CalendarDate,
    /// The message of the notice bar (an error), if any.
    notice: Option<SharedString>,
    /// What was just done, said for a few seconds.
    toast: Option<toast::Toast>,
    /// Fetching or writing in progress, shown in the status bar.
    transfers: Vec<transfer_status::Transfer>,
    /// The number of the last transfer begun.
    next_transfer: u64,
    /// The page whose cover is being fetched from an address: its cover
    /// frame shows a placeholder.
    cover_loading: Option<DocumentId>,
    /// The window's tabs; the shown one's state is the editor's own fields.
    tabs: tab_bar::EditorTabs,
    /// Hidden by its shortcut, though there are several tabs.
    tab_bar_hidden: bool,
    /// Out because the pointer went to the top of the window.
    tab_bar_revealed: bool,
    /// How far the tabs are scrolled sideways.
    tab_bar_scroll: ScrollHandle,
    /// The tab being dragged along the bar.
    tab_drag: Option<tab_bar::TabDrag>,
    /// Where the tabs are saved, and what was last written there.
    tabs_file: Option<crate::tabs_file::TabsFile>,
    saved_tabs: crate::tabs_file::SavedTabs,
    /// The bar sliding in or out.
    tab_bar_motion: tab_bar::TabBarMotion,
    /// The shown tab is on the "New tab" page: no document is.
    on_new_tab: bool,
    /// The last press held ⌘ (Ctrl elsewhere): what it opens goes in a new
    /// tab.
    press_wants_new_tab: bool,
    /// The property chosen with "Copy", for "Paste".
    copied_property: Option<Property>,
    /// The notification card shown in the window's corner, if any.
    notification_card: Option<notification_card::NotificationCard>,
    /// Whether the trash panel (from the bottom of the sidebar) is open.
    trash_panel_open: bool,
    /// Whether the sidebar's feedback menu is open (see `feedback`).
    feedback_menu_open: bool,
    /// The atelier the open workspace belongs to (see `atelier`).
    atelier_state: atelier::AtelierState,
    /// A deletion for good waiting for the user's yes, if any.
    confirmation: Option<Confirmation>,
    /// The import running, if any (see `import_screen`).
    import: Option<import_screen::ImportRun>,
    /// The backups of the workspace, when it is saved in a file and the
    /// app makes them (see `backups`).
    backups: Option<backups::Backups>,
    /// The window to import from another app, when open (see
    /// `import_dialog`).
    import_dialog: Option<import_dialog::ImportDialog>,
    /// The window asking how to export, when open (see `export_screen`).
    export_dialog: Option<export_screen::ExportDialog>,
    /// Whether the list of keyboard shortcuts is open (see
    /// `shortcuts_screen`).
    shortcuts_list: Option<shortcuts_screen::ShortcutsList>,
    /// The export running, if any.
    export: Option<export_screen::ExportRun>,
    /// What the last export wrote, until the user dismisses it.
    export_report: Option<atelier_core::ExportReport>,
    /// What the last import did, until the user opens its report or
    /// dismisses it.
    import_report: Option<atelier_core::ImportReport>,
    /// The `/` menu, when open.
    slash_menu: Option<SlashMenu>,
    /// A `/` menu hidden because nothing matches what is typed: deleting
    /// the typo brings it back.
    set_aside_slash_menu: Option<SlashMenu>,
    /// The `@` menu (mention a page), when open.
    mention_menu: Option<MentionMenu>,
    /// The `@` menu hidden in the same way.
    set_aside_mention_menu: Option<MentionMenu>,
    /// What rings the reminders; none in most tests.
    reminder_scheduler: Option<std::rc::Rc<dyn crate::reminders::ReminderScheduler>>,
    /// The reminders last handed over, to only do it again when they change.
    planned_reminders: Option<Vec<crate::reminders::PlannedReminder>>,
    /// The database cell being edited, if any: it then receives the
    /// keyboard (see the `cell_editing` module).
    cell_editor: Option<cell_editing::CellEditor>,
    /// The menu of a database property, when open: it then receives the
    /// keyboard (see the `property_menu` module).
    property_menu: Option<property_menu::PropertyMenu>,
    /// The press that last closed the property menu, so that a click on
    /// its own header leaves it closed (see the `property_menu` module).
    property_menu_closing_press: Option<property_menu::ClosingPress>,
    /// The menu of a database view, when open: it then receives the
    /// keyboard (see the `view_menu` module).
    view_menu: Option<view_menu::ViewMenu>,
    /// The menu of a right click on a database view's tab, when open.
    view_tab_menu: Option<view_menu::ViewTabMenu>,
    /// The view shown for each database opened since the app started. A
    /// database missing here, or whose view was removed, shows its first
    /// view (see `Editor::shown_view`).
    shown_views: HashMap<ViewsOwner, ViewId>,
    /// Whether Shift is held, as the last key or mouse event said.
    shift_held: bool,
    /// The page menu (right-click on a page in the sidebar, or its "…"
    /// button), when open.
    page_menu: Option<PageMenu>,
    /// The row menu, while open (see `row_menu`).
    row_menu: Option<RowMenu>,
    /// The cell of a page's table being typed in (see `table_blocks`).
    table_cell_editing: Option<table_blocks::TableCellEditing>,
    /// The menu of a cell of a page's table, while open.
    table_menu: Option<table_blocks::TableMenu>,
    /// The rows last copied with the row menu, to paste them back.
    copied_rows: Option<CopiedRows>,
    /// A copy of rows waiting for `Confirmation::CopyRows`'s answer.
    asked_row_copy: Option<RowCopy>,
    /// The app's text system, to measure text without drawing it (see
    /// `card_heights`).
    text_system: std::sync::Arc<gpui::TextSystem>,
    /// The page palette (search, "Move to"), while it is open.
    page_palette: Option<PagePalette>,
    /// The history window of a page (ADR 0079), while it is open.
    page_history: Option<page_history::PageHistory>,
    /// The field of the workspace's name, while it is being renamed.
    workspace_name_field: Option<TextField>,
    /// The small menu opened from the text menu (block types, "Date"), if
    /// any.
    text_menu_popup: Option<TextMenuPopup>,
    /// Where the selected text was drawn, for the text menu.
    text_menu_place: text_menu::TextMenuPlace,
    /// Whether the "Documents" section of the sidebar shows its pages.
    documents_section_open: bool,
    /// Whether the "Favourites" section of the sidebar shows its
    /// favourites.
    favourites_section_open: bool,
    /// The rows of the "Favourites" list in the last frame, top to bottom,
    /// for the documents dropped between them.
    favourite_row_bounds: SidebarRowsBounds,
    /// Where the "Favourites" list (heading and rows) was drawn in the last
    /// frame: documents dropped there become favourites.
    favourites_section_bounds: Rc<Cell<Option<gpui::Bounds<Pixels>>>>,
    /// How far the sidebar's list is scrolled.
    sidebar_scroll: ScrollHandle,
    /// The page scrolling by itself under a gesture (see `edge_scroll`).
    edge_scroll: Option<edge_scroll::EdgeScroll>,
    /// Where the mouse button was last pressed.
    press_position: Point<Pixels>,
    /// How far the top bar's breadcrumb is scrolled, when it is wider than
    /// its room.
    breadcrumb_scroll: ScrollHandle,
    /// The document the breadcrumb last scrolled to its end for: opening
    /// another one brings its own crumb into view once, then the user may
    /// scroll freely.
    breadcrumb_scrolled_for: Cell<Option<DocumentId>>,
    /// The pages unfolding or folding in the sidebar's tree.
    sidebar_folds: SidebarFolds,
    /// Whether the sidebar is hidden, floating or pinned, and its animation.
    sidebar_motion: SidebarMotion,
    /// Where the macOS window buttons were last placed.
    #[cfg(target_os = "macos")]
    window_buttons_position: Option<(f32, f32)>,
    /// A measurement waiting for the next frame (see the `perf` module):
    /// what is measured, and when it started.
    pending_timing: Option<(&'static str, Instant)>,
    /// The automatic scroll of `--scroll-test`, while it runs.
    scroll_test: Option<ScrollTest>,
    /// Time spent computing which rows and columns databases show
    /// (filters, sorts, board columns), read by `--scroll-test`.
    view_work: perf::WorkMeter,
    /// The workspace's revision when its changes were last noticed: a new
    /// revision restarts the save timer (see [`Editor::schedule_save`]).
    seen_revision: u64,
    /// The pending "save in 1 second": replacing it cancels the previous
    /// one, so the save happens 1 second after the *last* change.
    save_task: Option<Task<()>>,
    /// When the oldest unsaved change was made, `None` when everything is
    /// saved.
    unsaved_since: Option<Instant>,
    /// The measurements of `--typing-test`, while it runs.
    typing_test: Option<Rc<RefCell<TypingTest>>>,
}

/// How long after the last change the workspace is saved (ADR 0007).
const SAVE_DELAY: Duration = Duration::from_secs(1);

/// Typing without a pause never waits longer than this before a save, so a
/// crash during a long burst of typing loses at most a few seconds.
const LONGEST_UNSAVED_TIME: Duration = Duration::from_secs(5);

/// `--scroll-test`: the page scrolls by itself, a fixed distance per frame
/// (a whiteboard also zooms all the way out and back), and the regularity of the frames is printed at the end (see the `perf`
/// module).
struct ScrollTest {
    /// Frames to wait before measuring: the first ones also open the window.
    warmup_frames_left: usize,
    frames_left: usize,
    frame_intervals: perf::FrameIntervals,
    /// Time spent computing the views of databases, at each frame.
    view_work_times: Vec<Duration>,
    /// How many times views were computed, at each frame.
    view_work_runs: Vec<u32>,
}

/// `--typing-test`: the editor types by itself, like a fast typist, and
/// prints how long each key took to handle and to show, and how long each
/// save took (see [`Editor::start_typing_test`]).
#[derive(Default)]
struct TypingTest {
    /// When the last key was typed, until the next frame shows it.
    waiting_key: Option<Instant>,
    /// Time spent handling each key (the editing itself).
    handling_times: Vec<Duration>,
    /// From each key to the start of the frame that shows it.
    key_to_frame_times: Vec<Duration>,
    /// Time taken by each save during the test.
    save_times: Vec<Duration>,
}

/// Keys typed by `--typing-test`: words of five letters and a space, about
/// 16 keys per second (a fast typist).
const TYPING_TEST_KEYS: usize = 250;
const TYPING_TEST_KEY_INTERVAL: Duration = Duration::from_millis(60);

/// Distance scrolled per frame by `--scroll-test`: a fast flick (about
/// 3,600 pixels per second at 60 Hz).
pub(in crate::editor) const SCROLL_TEST_STEP: f32 = 60.;

/// Frames scrolled by `--scroll-test`.
pub(in crate::editor) const SCROLL_TEST_FRAMES: usize = 600;

/// Frames `--scroll-test` waits before measuring.
const SCROLL_TEST_WARMUP_FRAMES: usize = 30;

impl Editor {
    /// Creates an editor showing `start_page` of `workspace`, with the cursor
    /// at the end of its title, in `window`: closing that window closes the
    /// workspace.
    ///
    /// # Panics
    ///
    /// If `start_page` is not a page of `workspace`.
    pub fn new(
        mut workspace: Workspace,
        start_page: DocumentId,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Decrypted copies of opened files go when the app quits; only a
        // crash leaves some behind.
        file_blocks::forget_opened_files();
        let title_length = workspace
            .open_page(start_page)
            .expect("the start page belongs to the workspace")
            .title()
            .len();
        let caret = Caret::new(0, title_length);
        let seen_revision = workspace.revision();
        // Quitting saves, then tidies the workspace up.
        cx.on_app_quit(|editor, cx| {
            editor.run_closing_steps(cx);
            async {}
        })
        .detach();
        // Closing the window does too. The window holds the editor: it goes
        // with the window, before the app quits, so quitting would find it
        // gone. This runs while the window is still in memory.
        let editor_window = window.window_handle().window_id();
        let editor = cx.weak_entity();
        cx.on_window_closed(move |cx, closed_window| {
            if closed_window == editor_window {
                editor
                    .update(cx, |editor, cx| editor.run_closing_steps(cx))
                    .ok();
            }
        })
        .detach();
        // Settings shows what the updater does as it happens, and a card
        // says once when an update is ready.
        if let Some(updater) = crate::updates::Updater::global(cx) {
            cx.observe(&updater, |editor, updater, cx| {
                let ready = updater.update(cx, |updater, _| updater.take_ready_announcement());
                if let Some(update) = ready {
                    editor.announce_ready_update(&update, cx);
                }
                cx.notify();
            })
            .detach();
        }
        Self {
            workspace,
            closing_steps_done: false,
            history: NavigationHistory::new(start_page),
            swipe: navigation_gestures::SwipeTracker::new(
                navigation_gestures::system_allows_swipes,
            ),
            scroll_moved_content_sideways: false,
            window_was_active: false,
            swipe_arrow_exit: None,
            whiteboard_cameras: HashMap::new(),
            whiteboard_previews: RefCell::new(HashMap::new()),
            preview_growth: None,
            preview_drawings: RefCell::new(HashMap::new()),
            preview_origin: None,
            preview_return: None,
            board_pens: whiteboard_pens::BoardPens::default(),
            pen: crate::tablet_input::SharedPen::default(),
            tablet_input: None,
            watched_pen: None,
            quick_shape: whiteboard_tools::FIRST_QUICK_SHAPE,
            field_caret_motion: caret_motion::FieldCaretMotion::default(),
            board_options: crate::preferences::BoardOptions::default(),
            expanded_in_sidebar: HashSet::new(),
            focus_handle: cx.focus_handle(),
            pane: pane::Pane::new(start_page, caret),
            parked_pane: None,
            parked_role: side_panel::ParkedRole::Panel,
            panel_motion: panel_motion::PanelMotion::new(),
            page_area_bounds: Rc::default(),
            panel_width: None,
            panel_resize: None,
            panel_cover_unveil: None,
            scroll_axis: scroll_axis::ScrollAxisLock::default(),
            panel_in_place: false,
            panel_has_focus: false,
            panel_centred: false,
            card_lifts: HashMap::new(),
            hovered_row_box: None,
            row_range_preview: HashSet::new(),
            block_menu: None,
            preview_menu: None,
            link_card: None,
            media_menu: None,
            media_resize: None,
            preview_resize: None,
            link_editor: None,
            image_link_editor: None,
            web_images: linked_images::WebImages::default(),
            linked_images_from_web: true,
            sync: sync::DeviceSync::default(),
            keep_full_size_images: false,
            equation_editor: None,
            date_editor: None,
            settings_panel: None,
            icon_picker: None,
            sidebar_drag: None,
            pending_unfold: None,
            read_only_toggled_pages: HashMap::new(),
            sidebar_press_dragged: false,
            sidebar_row_bounds: Rc::default(),
            sidebar_keyboard_page: None,
            sidebar_selection: Vec::new(),
            sidebar_hover_trail: hover_trail::HoverTrail::default(),
            sidebar_pills: sidebar_pills::SidebarPills::default(),
            page_link_hover_trail: hover_trail::HoverTrail::default(),
            menu_hover_trail: hover_trail::HoverTrail::default(),
            cover_images: HashMap::new(),
            equation_renderer: equation_render::EquationRenderer::new(),
            room_spaces: RefCell::new(HashMap::new()),
            decoded_images: decoded_images::DecodedImages::default(),
            shown_rows_cache: view_cache::ViewCache::default(),
            board_columns_cache: view_cache::ViewCache::default(),
            frame_number: 0,
            cover_picker: None,
            copied_sidebar_page: None,
            preferences_file: None,
            today: CalendarDate::today(),
            notice: None,
            toast: None,
            transfers: Vec::new(),
            next_transfer: 0,
            cover_loading: None,
            tabs: crate::tabs::Tabs::new(None),
            tab_bar_hidden: false,
            tab_bar_revealed: false,
            tab_bar_scroll: ScrollHandle::new(),
            tab_drag: None,
            tabs_file: None,
            saved_tabs: Default::default(),
            tab_bar_motion: Default::default(),
            on_new_tab: false,
            press_wants_new_tab: false,
            copied_property: None,
            notification_card: None,
            trash_panel_open: false,
            feedback_menu_open: false,
            atelier_state: Default::default(),
            confirmation: None,
            import: None,
            backups: None,
            import_dialog: None,
            export_dialog: None,
            shortcuts_list: None,
            export: None,
            export_report: None,
            import_report: None,
            slash_menu: None,
            set_aside_slash_menu: None,
            mention_menu: None,
            set_aside_mention_menu: None,
            reminder_scheduler: None,
            planned_reminders: None,
            cell_editor: None,
            property_menu: None,
            property_menu_closing_press: None,
            view_menu: None,
            view_tab_menu: None,
            shown_views: HashMap::new(),
            shift_held: false,
            page_menu: None,
            row_menu: None,
            table_cell_editing: None,
            table_menu: None,
            copied_rows: None,
            asked_row_copy: None,
            text_system: cx.text_system().clone(),
            page_palette: None,
            page_history: None,
            workspace_name_field: None,
            text_menu_popup: None,
            text_menu_place: Rc::default(),
            documents_section_open: true,
            favourites_section_open: true,
            favourite_row_bounds: Rc::default(),
            favourites_section_bounds: Rc::default(),
            sidebar_scroll: ScrollHandle::new(),
            edge_scroll: None,
            press_position: Point::default(),
            breadcrumb_scroll: ScrollHandle::new(),
            breadcrumb_scrolled_for: Cell::new(None),
            sidebar_folds: SidebarFolds::default(),
            sidebar_motion: SidebarMotion::new(),
            #[cfg(target_os = "macos")]
            window_buttons_position: None,
            pending_timing: Some(("first frame since launch", perf::process_start())),
            scroll_test: std::env::args()
                .any(|arg| arg == "--scroll-test")
                .then(|| ScrollTest {
                    warmup_frames_left: SCROLL_TEST_WARMUP_FRAMES,
                    frames_left: SCROLL_TEST_FRAMES,
                    frame_intervals: perf::FrameIntervals::default(),
                    view_work_times: Vec::new(),
                    view_work_runs: Vec::new(),
                }),
            view_work: perf::WorkMeter::default(),
            seen_revision,
            save_task: None,
            unsaved_since: None,
            typing_test: None,
        }
    }

    /// `--typing-test`: types [`TYPING_TEST_KEYS`] keys at the cursor, one
    /// every [`TYPING_TEST_KEY_INTERVAL`], the way keys arrive from the
    /// keyboard (between frames), then prints the measurements.
    pub fn start_typing_test(&mut self, cx: &mut Context<Self>) {
        let test = Rc::new(RefCell::new(TypingTest::default()));
        self.typing_test = Some(test.clone());
        cx.spawn(async move |editor, cx| {
            // Let the window open and settle first.
            cx.background_executor()
                .timer(Duration::from_millis(800))
                .await;
            for key_number in 0..TYPING_TEST_KEYS {
                cx.background_executor()
                    .timer(TYPING_TEST_KEY_INTERVAL)
                    .await;
                let key = if key_number % 6 == 5 { " " } else { "a" };
                let typed = editor.update(cx, |editor, cx| {
                    let started = Instant::now();
                    editor.start_undo_step(EditKind::Typing);
                    editor.insert_text(None, key, cx);
                    let mut test = test.borrow_mut();
                    test.handling_times.push(started.elapsed());
                    test.waiting_key = Some(started);
                });
                if typed.is_err() {
                    return;
                }
            }
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            editor
                .update(cx, |editor, _| {
                    if let Some(test) = editor.typing_test.take() {
                        let test = test.borrow();
                        log::info!(
                            "timing: typing test, handling a key: {}",
                            perf::duration_summary(&test.handling_times)
                        );
                        log::info!(
                            "timing: typing test, key to screen: {}",
                            perf::duration_summary(&test.key_to_frame_times)
                        );
                        log::info!(
                            "timing: typing test, saves while typing: {}",
                            perf::duration_summary(&test.save_times)
                        );
                    }
                })
                .ok();
        })
        .detach();
    }

    // --- Saving ---------------------------------------------------------------

    /// Called at every frame: if the workspace changed since the last call,
    /// (re)starts the timer that saves it 1 second later. Every change makes
    /// the editor draw a frame, so no change is ever missed, whatever action
    /// made it.
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        let revision = self.workspace.revision();
        if revision == self.seen_revision {
            return;
        }
        self.seen_revision = revision;
        let unsaved_since = *self.unsaved_since.get_or_insert_with(Instant::now);
        let delay = if unsaved_since.elapsed() >= LONGEST_UNSAVED_TIME {
            Duration::ZERO
        } else {
            SAVE_DELAY
        };
        self.save_task = Some(cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(delay).await;
            editor
                .update(cx, |editor, cx| {
                    editor.save_now();
                    // A failed save shows a notice.
                    cx.notify();
                })
                .ok();
        }));
    }

    /// Saves the tabs, then closes the workspace (see
    /// [`Editor::close_workspace`]), once: when the app quits or when the
    /// editor's window closes, whichever comes first.
    pub(super) fn run_closing_steps(&mut self, cx: &mut Context<Self>) {
        if self.closing_steps_done {
            return;
        }
        self.closing_steps_done = true;
        // Nothing more is received while the workspace closes.
        self.stop_sync();
        self.save_tabs();
        self.close_workspace(cx);
    }

    /// Quitting: hides the app at once, so quitting feels instant, erases
    /// the decrypted copies of opened files, then closes the workspace,
    /// which saves and, for at most [`CLOSING_TIME_LIMIT`], deletes the
    /// images and files no page uses any more and gives their space back to
    /// the disk (ADR 0022).
    #[cfg_attr(test, allow(unused_variables))]
    fn close_workspace(&mut self, cx: &mut Context<Self>) {
        // GPUI's test platform can't hide an app (it panics): the tests
        // check the rest of closing.
        #[cfg(not(test))]
        cx.hide();
        file_blocks::forget_opened_files();
        self.log_page_repairs();
        self.log_sync_copy_check();
        self.finish_board_text(cx);
        self.finish_table_cell(cx);
        // A reminder set a moment before quitting is handed over too.
        self.schedule_reminders();
        // The editor goes right after: it keeps an empty workspace meanwhile.
        let workspace = std::mem::replace(&mut self.workspace, Workspace::new());
        // A save that fails gives the workspace back: tried once more (a
        // busy disk), then reported. The changes stay in memory until the
        // app is gone.
        let mut closing = workspace.close(CLOSING_TIME_LIMIT);
        if let Err(CloseError::NotSaved {
            workspace: not_closed,
            error,
        }) = closing
        {
            log::warn!("closing: saving failed ({error}), trying again");
            closing = not_closed.close(CLOSING_TIME_LIMIT);
        }
        match closing {
            Ok(tidy_up) if tidy_up.removed_assets > 0 || !tidy_up.finished => log::info!(
                "closing: {} unused files deleted{}",
                tidy_up.removed_assets,
                if tidy_up.finished {
                    ""
                } else {
                    ", the rest at the next closing"
                }
            ),
            Ok(_) => {}
            Err(CloseError::NotSaved {
                workspace: not_closed,
                error,
            }) => {
                log::error!("closing: the last changes couldn't be saved: {error}");
                self.workspace = *not_closed;
            }
            Err(error) => log::error!("closing: {error}"),
        }
        // The workspace is closed: a confirmed restore can replace it.
        self.restore_after_closing();
        self.finish_after_closing();
    }

    /// Saves every change now (after the timer, when changing page). If saving fails, the changes stay in memory and the next
    /// change tries again.
    fn save_now(&mut self) {
        self.save_task = None;
        let started = Instant::now();
        let had_changes = self.workspace.has_unsaved_changes();
        let result = self.workspace.save_changes();
        if let Some(test) = &self.typing_test {
            test.borrow_mut().save_times.push(started.elapsed());
        }
        match result {
            Ok(()) => {
                self.unsaved_since = None;
                if had_changes {
                    self.sync.changes_saved();
                }
            }
            Err(error) => self.show_notice(format!(
                "your changes couldn't be saved ({error}): Atelier tries again at the next change"
            )),
        }
        self.schedule_reminders();
        for error in self.workspace.take_load_errors() {
            self.show_notice(error.to_string());
        }
        self.log_page_repairs();
    }

    /// Logs the pages repaired as they opened (ADR 0026). Nothing was lost,
    /// so the user isn't told; each repair means an editing operation has
    /// a bug, which the log helps find.
    fn log_page_repairs(&mut self) {
        for (page_id, broken_rule) in self.workspace.take_page_repairs() {
            log::error!(
                "page {} was repaired as it opened: {broken_rule}",
                page_id.0
            );
        }
    }

    /// Compares the workspace's index (its tree, titles, favourites…)
    /// and then saved documents with their sync copies for a moment and
    /// writes what differs in the log: ids and kinds of difference only,
    /// never the text. Nothing is shown to the user: the copies aren't
    /// used yet.
    fn log_sync_copy_check(&self) {
        match self.workspace.check_sync_copies(SYNC_COPY_CHECK_TIME_LIMIT) {
            Ok(check) => {
                if let Some(difference) = &check.workspace {
                    log::error!("the sync copy of the workspace differs from it: {difference:?}");
                }
                for found in &check.differences {
                    log::error!(
                        "the sync copy of document {} differs from it: {:?}",
                        found.document.0,
                        found.difference
                    );
                }
                log::info!(
                    "sync copies: the workspace and {} documents checked, {} differ",
                    check.checked,
                    check.differences.len()
                );
            }
            Err(error) => log::warn!("sync copies: the check failed: {error}"),
        }
    }

    // --- State helpers ------------------------------------------------------

    /// The open page: in a read-only workspace, its copy with the toggles
    /// opened or closed in this session, if any.
    fn page(&self) -> &Page {
        if let Some(toggled_page) = self.read_only_toggled_pages.get(&self.pane.shown_page) {
            return toggled_page;
        }
        self.workspace
            .page(self.pane.shown_page)
            .expect("the open page is the most recently used, so it stays loaded")
    }

    /// Changes the open page through the workspace, which then updates its
    /// index (titles and sub-pages shown in the sidebar and page blocks).
    ///
    /// A read-only workspace refuses the change: `edit` then runs on a
    /// copy of the page, thrown away, so a way to edit the editor doesn't
    /// block yet changes nothing instead of stopping the app.
    fn edit_page<R>(&mut self, edit: impl FnOnce(&mut Page) -> R) -> R {
        if self.is_read_only() {
            log::warn!("an edit reached a read-only workspace: ignored");
            let mut thrown_away = self.page().clone();
            return edit(&mut thrown_away);
        }
        self.workspace
            .edit_page(self.pane.shown_page, edit)
            .expect("the open page belongs to the workspace")
    }

    /// Where the cursor is: the open page and the caret in it. On a
    /// whiteboard, the board itself (it has no cursor): undo and redo then
    /// come back to the board, not to the page shown before it.
    fn page_caret(&self) -> PageCaret {
        match &self.pane.whiteboard {
            Some(view) => PageCaret {
                page: view.id,
                caret: Caret::new(0, 0),
            },
            None => PageCaret {
                page: self.pane.shown_page,
                caret: self.pane.caret,
            },
        }
    }

    /// Starts the undo step of a user action, before it changes the page:
    /// every handler that edits calls it first (see
    /// [`Workspace::start_undo_step`]).
    fn start_undo_step(&mut self, kind: EditKind) {
        let caret = self.page_caret();
        self.workspace.start_undo_step(caret, kind);
    }

    /// Text of the block that holds the cursor.
    fn caret_block_text(&self) -> &str {
        &self.page().blocks[self.pane.caret.block].text
    }

    /// Selected byte range in the cursor's block (empty if no selection).
    fn selected_range(&self) -> Range<usize> {
        let start = self.pane.selection_anchor.min(self.pane.caret.offset);
        let end = self.pane.selection_anchor.max(self.pane.caret.offset);
        start..end
    }

    /// Layout of a block from the last frame, if it was drawn.
    fn block_layout(&self, block_index: usize) -> Option<TextLayout> {
        self.pane
            .block_layouts
            .borrow()
            .get(block_index)
            .cloned()
            .flatten()
    }

    /// Moves the cursor and clears the selection. This is the one place that
    /// resets transient state (IME composition, preferred column, `/` menu).
    fn set_caret(&mut self, caret: Caret, cx: &mut Context<Self>) {
        // An equation being written is kept, which may move `caret`.
        let caret = self.save_equation_before_moving(caret);
        // The cursor going back to the page leaves the edited cell or menu,
        // and takes the keyboard back from the sidebar's tree.
        self.close_fields(cx);
        self.sidebar_keyboard_page = None;
        self.sidebar_selection.clear();
        self.pane.caret = caret;
        self.pane.selection_anchor = caret.offset;
        self.pane.block_selection = None;
        self.pane.pending_styles.clear();
        self.pane.marked_range = None;
        self.pane.preferred_x = None;
        self.refresh_slash_menu();
        self.refresh_mention_menu();
        self.pane.reveal_caret = true;
        cx.notify();
    }

    /// Moves only the cursor end of the selection (Shift+arrow, mouse drag);
    /// the anchor stays where it was. Does nothing while whole blocks are
    /// selected: there is no text selection then.
    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.pane.block_selection.is_some() {
            return;
        }
        self.pane.caret.offset = offset;
        self.pane.preferred_x = None;
        self.refresh_slash_menu();
        self.refresh_mention_menu();
        self.pane.reveal_caret = true;
        cx.notify();
    }

    /// Nearest block above `block_index` that can hold the cursor (skips
    /// dividers, and blocks hidden in closed toggles).
    fn previous_text_block(&self, block_index: usize) -> Option<usize> {
        let page = self.page();
        (0..block_index)
            .rev()
            .find(|&index| page.blocks[index].kind.has_text() && !page.is_hidden(index))
    }

    /// Nearest block below `block_index` that can hold the cursor (skips
    /// dividers, and blocks hidden in closed toggles).
    fn next_text_block(&self, block_index: usize) -> Option<usize> {
        let page = self.page();
        (block_index + 1..page.blocks.len())
            .find(|&index| page.blocks[index].kind.has_text() && !page.is_hidden(index))
    }

    /// Deletes the selected text. Returns `true` if there was a selection.
    fn delete_selection(&mut self) -> bool {
        let selected_range = self.selected_range();
        if selected_range.is_empty() {
            return false;
        }
        let caret_block = self.pane.caret.block;
        if let Some(caret) =
            self.edit_page(|page| page.replace_text(caret_block, selected_range, ""))
        {
            self.pane.caret = caret;
        }
        self.pane.selection_anchor = self.pane.caret.offset;
        true
    }

    // --- Cursor movement ----------------------------------------------------
    //
    // Each method below runs when the matching shortcut is pressed.

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.switch_block_menu_page(false, cx)
            || self.leave_equation_field_by_arrow(false, cx)
            || self.move_in_date_calendar(-1, cx)
            || self.field_key(FieldKey::Left, cx)
            // Over the block menu, an arrow with nothing to do stays there.
            || self.block_menu.is_some()
            || self.fold_in_sidebar(cx)
        {
            return;
        }
        if self.enter_equation_by_arrow(false, cx) || self.cross_code_edge(false, cx) {
            return;
        }
        let selected_range = self.selected_range();
        if !selected_range.is_empty() {
            self.set_caret(Caret::new(self.pane.caret.block, selected_range.start), cx);
        } else if self.pane.caret.offset > 0 {
            let offset = previous_boundary(self.caret_block_text(), self.pane.caret.offset);
            self.set_caret(Caret::new(self.pane.caret.block, offset), cx);
            self.arrive_at_code_edge(false);
        } else if let Some(previous_index) = self.previous_text_block(self.pane.caret.block) {
            let end = self.page().blocks[previous_index].text.len();
            self.set_caret(Caret::new(previous_index, end), cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.switch_block_menu_page(true, cx)
            || self.leave_equation_field_by_arrow(true, cx)
            || self.move_in_date_calendar(1, cx)
            || self.field_key(FieldKey::Right, cx)
            // Over the block menu, an arrow with nothing to do stays there.
            || self.block_menu.is_some()
            || self.unfold_in_sidebar(cx)
        {
            return;
        }
        if self.enter_equation_by_arrow(true, cx) || self.cross_code_edge(true, cx) {
            return;
        }
        let selected_range = self.selected_range();
        if !selected_range.is_empty() {
            self.set_caret(Caret::new(self.pane.caret.block, selected_range.end), cx);
        } else if self.pane.caret.offset < self.caret_block_text().len() {
            let offset = next_boundary(self.caret_block_text(), self.pane.caret.offset);
            self.set_caret(Caret::new(self.pane.caret.block, offset), cx);
            self.arrive_at_code_edge(true);
        } else if let Some(next_index) = self.next_text_block(self.pane.caret.block) {
            self.set_caret(Caret::new(next_index, 0), cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::SelectLeft, cx) {
            return;
        }
        let offset = previous_boundary(self.caret_block_text(), self.pane.caret.offset);
        self.select_to(offset, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::SelectRight, cx) {
            return;
        }
        let offset = next_boundary(self.caret_block_text(), self.pane.caret.offset);
        self.select_to(offset, cx);
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::WordLeft, cx) {
            return;
        }
        if self.pane.caret.offset == 0 {
            return self.left(&Left, window, cx);
        }
        let offset = previous_word_start(self.caret_block_text(), self.pane.caret.offset);
        self.set_caret(Caret::new(self.pane.caret.block, offset), cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::WordRight, cx) {
            return;
        }
        if self.pane.caret.offset == self.caret_block_text().len() {
            return self.right(&Right, window, cx);
        }
        let offset = next_word_end(self.caret_block_text(), self.pane.caret.offset);
        self.set_caret(Caret::new(self.pane.caret.block, offset), cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::SelectWordLeft, cx) {
            return;
        }
        let offset = previous_word_start(self.caret_block_text(), self.pane.caret.offset);
        self.select_to(offset, cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::SelectWordRight, cx) {
            return;
        }
        let offset = next_word_end(self.caret_block_text(), self.pane.caret.offset);
        self.select_to(offset, cx);
    }

    fn block_start(&mut self, _: &BlockStart, _: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::Start, cx) {
            return;
        }
        self.set_caret(Caret::new(self.pane.caret.block, 0), cx);
    }

    fn block_end(&mut self, _: &BlockEnd, _: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::End, cx) {
            return;
        }
        let end = self.caret_block_text().len();
        self.set_caret(Caret::new(self.pane.caret.block, end), cx);
    }

    fn select_to_block_start(
        &mut self,
        _: &SelectToBlockStart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.field_key(FieldKey::SelectToStart, cx) {
            return;
        }
        self.select_to(0, cx);
    }

    fn select_to_block_end(
        &mut self,
        _: &SelectToBlockEnd,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.field_key(FieldKey::SelectToEnd, cx) {
            return;
        }
        self.select_to(self.caret_block_text().len(), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::SelectAll, cx) || self.select_all_blocks(cx) {
            return;
        }
        self.pane.selection_anchor = 0;
        self.select_to(self.caret_block_text().len(), cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_focused_field() {
            return self.field_move_highlight(false, cx);
        }
        if self.block_menu.is_none() && self.move_in_sidebar(false, cx) {
            return;
        }
        if let Some(slash_menu) = &mut self.slash_menu {
            slash_menu.highlighted_item = slash_menu.highlighted_item.saturating_sub(1);
            return cx.notify();
        }
        if self.move_mention_menu_highlight(false, cx) {
            return;
        }
        if self.move_block_menu_highlight(false, cx) || self.move_block_selection(false, cx) {
            return;
        }
        self.move_vertically(false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_focused_field() {
            return self.field_move_highlight(true, cx);
        }
        if self.block_menu.is_none() && self.move_in_sidebar(true, cx) {
            return;
        }
        if self.slash_menu.is_some() {
            let item_count = self.slash_menu_items().len();
            if let Some(slash_menu) = &mut self.slash_menu {
                slash_menu.highlighted_item =
                    (slash_menu.highlighted_item + 1).min(item_count.saturating_sub(1));
            }
            return cx.notify();
        }
        if self.move_mention_menu_highlight(true, cx) {
            return;
        }
        if self.move_block_menu_highlight(true, cx) || self.move_block_selection(true, cx) {
            return;
        }
        self.move_vertically(true, cx);
    }

    /// Up/Down arrows. Moves to the next visual line inside the block when
    /// the text wraps over several lines, otherwise to the neighbouring block,
    /// keeping the same horizontal position (like every text editor).
    ///
    /// It works on pixels: take the cursor's position on screen, aim half a
    /// line above or one and a half lines below, and ask the layout which
    /// character is there.
    fn move_vertically(&mut self, moving_down: bool, cx: &mut Context<Self>) {
        let block_index = self.pane.caret.block;
        let Some(layout) = self.block_layout(block_index) else {
            return;
        };
        let Some(caret_position) = self.position_of_offset(block_index, self.pane.caret.offset)
        else {
            return;
        };
        let line_height = layout.line_height();
        let target_x = self.pane.preferred_x.unwrap_or(caret_position.x);
        let block_bounds = layout.bounds();
        let target_y = if moving_down {
            caret_position.y + line_height * 1.5
        } else {
            caret_position.y - line_height * 0.5
        };

        let target_inside_block = target_y > block_bounds.top() && target_y < block_bounds.bottom();
        let new_caret = if target_inside_block {
            let offset = self.offset_at_position(block_index, point(target_x, target_y));
            Caret::new(block_index, offset)
        } else {
            let neighbour = if moving_down {
                self.next_text_block(block_index)
            } else {
                self.previous_text_block(block_index)
            };
            match neighbour {
                Some(neighbour_index) => {
                    let neighbour_line_y = self.block_layout(neighbour_index).map(|neighbour| {
                        let neighbour_bounds = neighbour.bounds();
                        if moving_down {
                            neighbour_bounds.top() + neighbour.line_height() * 0.5
                        } else {
                            neighbour_bounds.bottom() - neighbour.line_height() * 0.5
                        }
                    });
                    let offset = neighbour_line_y
                        .map(|line_y| {
                            self.offset_at_position(neighbour_index, point(target_x, line_y))
                        })
                        .unwrap_or(0);
                    Caret::new(neighbour_index, offset)
                }
                // Already on the first or last line of the page: go to the
                // start or the end of the block.
                None if moving_down => Caret::new(block_index, self.caret_block_text().len()),
                None => Caret::new(block_index, 0),
            }
        };
        self.set_caret(new_caret, cx);
        self.pane.preferred_x = Some(target_x);
    }

    // --- Editing ------------------------------------------------------------
    //
    // Typing itself arrives through the IME handler at the bottom of the file
    // (`replace_text_in_range`). The handlers below cover special keys.

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::Backspace, cx) {
            return;
        }
        if self.is_read_only() {
            return;
        }
        if self.trash_page_of_open_menu(cx)
            || self.trash_sidebar_page(cx)
            || self.delete_rows_from_keys(cx)
        {
            return;
        }
        self.close_block_menu(cx);
        if self.delete_selected_blocks(cx) {
            return;
        }
        self.delete_backward(previous_boundary, cx);
    }

    fn delete_word_backward(
        &mut self,
        _: &DeleteWordBackward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.field_key(FieldKey::DeleteWordBackward, cx) {
            return;
        }
        if self.is_read_only() {
            return;
        }
        if self.delete_selected_blocks(cx) {
            return;
        }
        self.delete_backward(previous_word_start, cx);
    }

    fn delete_to_block_start(
        &mut self,
        _: &DeleteToBlockStart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.field_key(FieldKey::DeleteToStart, cx) {
            return;
        }
        if self.is_read_only() {
            return;
        }
        if self.delete_selected_blocks(cx) {
            return;
        }
        self.delete_backward(|_, _| 0, cx);
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        if self.field_key(FieldKey::Delete, cx) {
            return;
        }
        if self.is_read_only() {
            return;
        }
        if self.trash_page_of_open_menu(cx)
            || self.trash_sidebar_page(cx)
            || self.delete_rows_from_keys(cx)
        {
            return;
        }
        self.close_block_menu(cx);
        if self.delete_selected_blocks(cx) {
            return;
        }
        self.delete_forward(next_boundary, cx);
    }

    fn delete_word_forward(
        &mut self,
        _: &DeleteWordForward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.field_key(FieldKey::DeleteWordForward, cx) {
            return;
        }
        if self.is_read_only() {
            return;
        }
        if self.delete_selected_blocks(cx) {
            return;
        }
        self.delete_forward(next_word_end, cx);
    }

    /// Backspace, Option+Backspace and Cmd+Backspace. They only differ in how
    /// far back they delete: `deletion_start` gets the block's text and the
    /// cursor offset, and returns where the deleted text starts.
    ///
    /// A selection is deleted as is, whatever the key. At the start of a
    /// block, all three follow the core's Backspace rules (remove the type,
    /// then merge with the block above).
    fn delete_backward(
        &mut self,
        deletion_start: impl Fn(&str, usize) -> usize,
        cx: &mut Context<Self>,
    ) {
        self.start_undo_step(EditKind::Deleting);
        if self.delete_selection() {
            // The selection was the thing to delete.
        } else if self.pane.caret.offset == 0 {
            let caret_block = self.pane.caret.block;
            match self.edit_page(|page| page.backspace_at_start(caret_block)) {
                Some(new_caret) => self.pane.caret = new_caret,
                None => return,
            }
        } else {
            let caret = self.pane.caret;
            let start = deletion_start(self.caret_block_text(), caret.offset);
            if let Some(new_caret) =
                self.edit_page(|page| page.replace_text(caret.block, start..caret.offset, ""))
            {
                self.pane.caret = new_caret;
            }
        }
        self.set_caret(self.pane.caret, cx);
    }

    /// Delete and Option+Delete, the mirror of
    /// [`delete_backward`](Self::delete_backward): `deletion_end` returns
    /// where the deleted text ends. At the end of a block, the block below is
    /// merged into this one.
    fn delete_forward(
        &mut self,
        deletion_end: impl Fn(&str, usize) -> usize,
        cx: &mut Context<Self>,
    ) {
        self.start_undo_step(EditKind::Deleting);
        if self.delete_selection() {
            // The selection was the thing to delete.
        } else if self.pane.caret.offset == self.caret_block_text().len() {
            let caret_block = self.pane.caret.block;
            match self.edit_page(|page| page.delete_at_end(caret_block)) {
                Some(new_caret) => self.pane.caret = new_caret,
                None => return,
            }
        } else {
            let caret = self.pane.caret;
            let end = deletion_end(self.caret_block_text(), caret.offset);
            if let Some(new_caret) =
                self.edit_page(|page| page.replace_text(caret.block, caret.offset..end, ""))
            {
                self.pane.caret = new_caret;
            }
        }
        self.set_caret(self.pane.caret, cx);
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_focused_field() {
            return self.field_enter(window, cx);
        }
        if self.confirmation.is_some() {
            return self.confirm(cx);
        }
        if self.block_menu.is_none() && self.enter_page_from_sidebar(cx) {
            return;
        }
        if self.is_read_only() {
            return;
        }
        if self.slash_menu.is_some() {
            return self.confirm_slash_menu(None, cx);
        }
        if self.confirm_mention_menu(None, cx) {
            return;
        }
        if self.pick_highlighted_block_menu_line(cx) || self.edit_after_block_selection(cx) {
            return;
        }
        self.start_undo_step(EditKind::Other);
        self.delete_selection();
        let caret = self.pane.caret;
        let new_caret = self.edit_page(|page| page.split(caret));
        self.set_caret(new_caret, cx);
    }

    /// Shift+Enter: a new line inside the block (the core's
    /// `insert_line_break`), where Enter starts a new block. In a field or
    /// a menu, it does what Enter does there; in the title, nothing.
    fn insert_line_break(
        &mut self,
        _: &InsertLineBreak,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.board_text_line_break(cx) || self.table_cell_line_break(cx) {
            return;
        }
        let enter_does_it = self.has_focused_field()
            || self.confirmation.is_some()
            || self.slash_menu.is_some()
            || self.mention_menu.is_some()
            || self.block_menu.is_some()
            || self.pane.block_selection.is_some()
            || self.sidebar_keyboard_page.is_some();
        if enter_does_it {
            return self.enter(&Enter, window, cx);
        }
        if self.is_read_only() {
            return;
        }
        let caret_block = self.pane.caret.block;
        if !self.page().blocks[caret_block].kind.holds_line_breaks() {
            return;
        }
        self.start_undo_step(EditKind::Typing);
        self.delete_selection();
        let caret = self.pane.caret;
        if let Some(new_caret) = self.edit_page(|page| page.insert_line_break(caret)) {
            self.set_caret(new_caret, cx);
        }
    }

    fn escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        // The pairing window is over everything: it closes first.
        if self.refuse_pairing(cx) {
            return;
        }
        if self.has_focused_field() {
            return self.field_escape(cx);
        }
        if self.cancel_sidebar_drag(cx)
            || self.cancel_row_drag(cx)
            || self.cancel_card_drag(cx)
            || self.cancel_column_resize(cx)
            || self.cancel_preview_resize(cx)
            || self.cancel_media_resize(cx)
            || self.cancel_column_drag(cx)
            || self.cancel_option_drag(cx)
            || self.cancel_tab_drag(cx)
            || self.close_cover_picker(cx)
            || self.close_page_history(cx)
            || self.close_import_dialog(cx)
            || self.cancel_cover_reposition(cx)
            || self.leave_sidebar_keyboard(cx)
            || self.cancel_block_drag(cx)
            || self.escape_open_block_menu(cx)
            || self.escape_board(cx)
            || self.close_text_menu_popup(cx)
            || self.finish_marquee(cx)
            || self.close_shortcuts_list(cx)
            || self.cancel_confirmation(cx)
            || self.close_trash_panel(cx)
            || self.close_feedback_menu(cx)
            || self.close_workspace_menu(cx)
            || self.clear_row_selection(cx)
        {
            return;
        }
        // The rest acts on the page, hidden under a board.
        if self.shows_whiteboard() && !self.keys_go_to_page() {
            return;
        }
        // Escape undoes one thing at a time: a menu, then the selected
        // blocks or text; with nothing left, it selects the cursor's block.
        if self.page_menu.take().is_some()
            || self.sync.panel.take().is_some()
            || self.preview_menu.take().is_some()
            || self.media_menu.take().is_some()
            || self.row_menu.take().is_some()
            || self.table_menu.take().is_some()
            || self.slash_menu.take().is_some()
            || self.mention_menu.take().is_some()
            || self.pane.block_selection.take().is_some()
        {
        } else if !self.selected_range().is_empty() {
            self.pane.selection_anchor = self.pane.caret.offset;
        } else if !self.close_panel(cx) {
            self.select_caret_block(cx);
        }
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_focused_field() {
            return self.field_copy(cx);
        }
        self.close_block_menu(cx);
        if self.copy_sidebar_page(cx)
            || self.copy_selected_rows(cx)
            || self.copy_selected_blocks(cx)
        {
            return;
        }
        let selected_range = self.selected_range();
        if !selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.selected_text_with_labels()));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_focused_field() {
            self.close_block_menu(cx);
        }
        if self.has_focused_field() {
            return self.field_cut(cx);
        }
        // A read-only workspace keeps what is cut: it is only copied.
        if self.is_read_only() {
            return self.copy(&Copy, window, cx);
        }
        if self.copy_selected_blocks(cx) {
            self.delete_selected_blocks(cx);
            return;
        }
        self.copy(&Copy, window, cx);
        self.start_undo_step(EditKind::Other);
        if self.delete_selection() {
            self.set_caret(self.pane.caret, cx);
        }
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_focused_field() {
            return self.field_paste(cx);
        }
        if self.is_read_only() {
            return;
        }
        self.paste_clipboard(cx);
    }

    /// Cmd+V, or "Paste" in the block menu: what the clipboard holds goes
    /// to the sidebar's tree, over the selected text, or after the cursor's
    /// block (after the selected blocks, when some are).
    pub(super) fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        self.close_block_menu(cx);
        if self.paste_sidebar_page(cx)
            || self.paste_rows_after_selected(cx)
            || self.paste_rows_at_end_of_open_database(cx)
        {
            return;
        }
        let Some(clipboard) = cx.read_from_clipboard() else {
            return;
        };
        // An image (copied from a browser) or files (copied in the Finder)
        // go below the cursor's block, as when dropped.
        if self.paste_media(&clipboard, cx) {
            return;
        }
        // An address pasted over selected text makes it a link.
        if clipboard.metadata().is_none()
            && let Some(pasted_text) = clipboard.text()
            && self.paste_link_over_selection(&pasted_text, cx)
        {
            return;
        }
        // The address of an image, pasted in an empty paragraph, shows it.
        if clipboard.metadata().is_none()
            && let Some(pasted_text) = clipboard.text()
            && self.paste_image_address(&pasted_text, cx)
        {
            return;
        }
        // Any other web address is pasted as a link.
        if clipboard.metadata().is_none()
            && let Some(pasted_text) = clipboard.text()
            && self.paste_address_as_link(&pasted_text, cx)
        {
            return;
        }
        // Blocks copied in Atelier come back exactly; text of several lines
        // is read as Markdown, one block per line; one line of text goes
        // inside the cursor's block.
        let copied_blocks = clipboard
            .metadata()
            .and_then(|metadata| decode_blocks(metadata));
        let pasted_text = clipboard.text().unwrap_or_default();
        let blocks = match copied_blocks {
            Some(blocks) => blocks,
            // Lines pasted in a code block stay lines of code.
            None if pasted_text.trim().contains('\n') && !self.pasting_into_code() => {
                blocks_from_markdown(&pasted_text)
            }
            None => {
                if self.pane.block_selection.is_some() || pasted_text.is_empty() {
                    return;
                }
                // A paste is undone on its own, never with the typing
                // around it.
                self.start_undo_step(EditKind::Other);
                return self.insert_text(None, &pasted_text, cx);
            }
        };
        // Over selected blocks, the paste goes after them.
        let after_block = match self.selected_group() {
            Some(group) => group.end - 1,
            None => self.pane.caret.block,
        };
        self.start_undo_step(EditKind::Other);
        if let Some((_, caret)) = self.edit_page(|page| page.paste_blocks(after_block, blocks)) {
            self.set_caret(caret, cx);
        }
    }

    /// Whether a paste would go into a code block: the cursor is in one and
    /// no block is selected.
    fn pasting_into_code(&self) -> bool {
        self.pane.block_selection.is_none()
            && self.page().blocks[self.pane.caret.block].kind == BlockKind::Code
    }

    /// Cmd+Enter: ticks or unticks a to-do, or opens or closes a toggle.
    fn toggle_todo(&mut self, _: &ToggleTodo, _: &mut Window, cx: &mut Context<Self>) {
        // The same keys take a reminder of the `@` menu as it is, and
        // confirm the date panel.
        if self.take_mention_reminder(cx) {
            return;
        }
        if self.confirm_date_panel_if_open(cx) {
            return;
        }
        // A field outside the page has the keyboard, or blocks are
        // selected: no cursor block to tick.
        if self.has_focused_field() || self.pane.block_selection.is_some() {
            return;
        }
        let caret_block = self.pane.caret.block;
        if self.page().blocks[caret_block].kind.toggle_open().is_some() {
            return self.toggle_open(caret_block, cx);
        }
        // A to-do's tick is part of the page: a read-only workspace keeps it.
        if self.is_read_only() {
            return;
        }
        self.start_undo_step(EditKind::Other);
        self.edit_page(|page| page.toggle_todo(caret_block));
        cx.notify();
    }

    /// Opens or closes a toggle (its arrow, or Cmd+Enter). The cursor leaves
    /// the children it hides.
    fn toggle_open(&mut self, block_index: usize, cx: &mut Context<Self>) {
        let caret = self.pane.caret;
        // Reading a toggle means opening it: a read-only workspace does it
        // on the editor's own copy of the page, never saved.
        if self.is_read_only() {
            let saved_page = self.page().clone();
            let toggled_page = self
                .read_only_toggled_pages
                .entry(self.pane.shown_page)
                .or_insert(saved_page);
            let new_caret = toggled_page.toggle_open(block_index, caret);
            return self.set_caret(new_caret, cx);
        }
        self.start_undo_step(EditKind::Other);
        let new_caret = self.edit_page(|page| page.toggle_open(block_index, caret));
        self.set_caret(new_caret, cx);
    }

    /// Tab: nests a list item or a toggle under the block above (the rules
    /// are in the core: `Page::tab`); other blocks stay. The cursor stays
    /// where it is.
    fn indent(&mut self, _: &Indent, _: &mut Window, cx: &mut Context<Self>) {
        if self.move_to_board_cell(true, cx)
            || self.move_to_table_cell(true, cx)
            || self.complete_mention_menu_date(cx)
            || self.date_panel_tab(true, cx)
            || self.omnisearch_tab(cx)
            || self.has_focused_field()
            || self.indent_selected_blocks(false, cx)
        {
            return;
        }
        if self.is_read_only() {
            return;
        }
        // In a code block, Tab types four spaces (the core's rule).
        if self.page().blocks[self.pane.caret.block].kind == BlockKind::Code {
            self.start_undo_step(EditKind::Typing);
            self.delete_selection();
            let caret = self.pane.caret;
            if let Some(new_caret) = self.edit_page(|page| page.tab_in_code(caret)) {
                self.set_caret(new_caret, cx);
            }
            return;
        }
        self.start_undo_step(EditKind::Other);
        let caret_block = self.pane.caret.block;
        self.edit_page(|page| page.tab(caret_block));
        cx.notify();
    }

    /// Shift+Tab: moves the block one level up.
    fn outdent(&mut self, _: &Outdent, _: &mut Window, cx: &mut Context<Self>) {
        if self.move_to_board_cell(false, cx)
            || self.move_to_table_cell(false, cx)
            || self.date_panel_tab(false, cx)
            || self.has_focused_field()
            || self.indent_selected_blocks(true, cx)
        {
            return;
        }
        self.start_undo_step(EditKind::Other);
        let caret_block = self.pane.caret.block;
        self.edit_page(|page| page.outdent(caret_block));
        cx.notify();
    }

    /// "Turn into…" shortcuts (Cmd+Option+0…7). The cursor stays in place,
    /// except for a divider, which sends it to the new paragraph below.
    fn turn_into(&mut self, new_kind: BlockKind, cx: &mut Context<Self>) {
        // A field outside the page has the keyboard: no block to turn.
        if self.has_focused_field() || self.turn_selected_blocks_into(new_kind, cx) {
            return;
        }
        self.start_undo_step(EditKind::Other);
        let caret_block = self.pane.caret.block;
        match self.edit_page(|page| page.turn_into(caret_block, new_kind)) {
            Some(new_caret) if new_kind == BlockKind::Divider => self.set_caret(new_caret, cx),
            Some(_) => cx.notify(),
            // The title can't change type: nothing happened.
            None => {}
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    /// Inserts typed or pasted text, replacing `range_utf16` (or the IME
    /// composition, or the selection), then applies Markdown shortcuts and
    /// opens the `/` menu. The caller has started the undo step.
    fn insert_text(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        cx: &mut Context<Self>,
    ) {
        self.pending_timing = Some(("keystroke shown", Instant::now()));
        let range = range_utf16
            .map(|utf16_range| self.range_from_utf16(&utf16_range))
            .or(self.pane.marked_range.clone())
            .unwrap_or(self.selected_range());
        // The core refuses text in blocks that can't hold any: nothing to do.
        let caret_block = self.pane.caret.block;
        let Some(caret_after_typing) =
            self.edit_page(|page| page.replace_text(caret_block, range.clone(), new_text))
        else {
            return;
        };
        // A style turned on with only a cursor goes on the typed text.
        self.apply_pending_styles(caret_block, range.start..caret_after_typing.offset);
        // Markdown shortcuts are checked after every insertion: the core only
        // reacts to an exact shortcut (`# `, `---`…) at the start of a paragraph.
        let after_line_shortcut = self
            .edit_page(|page| page.apply_markdown_shortcut(caret_after_typing))
            .unwrap_or(caret_after_typing);
        // `**bold**` and the other style markers, as soon as they close.
        let after_inline_shortcut = self
            .edit_page(|page| page.apply_inline_shortcut(after_line_shortcut))
            .unwrap_or(after_line_shortcut);
        // `$$x^2$$` becomes an equation.
        let new_caret = self
            .edit_page(|page| page.apply_equation_shortcut(after_inline_shortcut))
            .unwrap_or(after_inline_shortcut);
        // No `/` menu in the title, nor in code, where `/` is common.
        let typed_kind = self.page().blocks[new_caret.block].kind;
        if new_text == "/" && !matches!(typed_kind, BlockKind::Title | BlockKind::Code) {
            self.set_aside_slash_menu = None;
            self.slash_menu = Some(SlashMenu {
                block_index: new_caret.block,
                slash_offset: range.start,
                highlighted_item: 0,
            });
        }
        if new_text == "@" {
            self.open_mention_menu(new_caret.block, range.start);
        }
        // Typing goes on with the same pending styles.
        let pending_styles = std::mem::take(&mut self.pane.pending_styles);
        self.set_caret(new_caret, cx);
        self.pane.pending_styles = pending_styles;
    }

    // --- Pages and navigation ------------------------------------------------

    /// Opens a document (a page, a database or a whiteboard) from anywhere
    /// (sidebar, page block, breadcrumb, a card) and adds it to the
    /// history. Does nothing for an unknown document; one that can't be
    /// read is reported.
    fn open_document(&mut self, document_id: DocumentId, cx: &mut Context<Self>) {
        // Another page in full page: the side panel closes.
        self.close_panel(cx);
        let readable = match self.workspace.info(document_id).map(|info| info.kind) {
            Some(DocumentKind::Whiteboard) => self.workspace.open_whiteboard(document_id).is_some(),
            _ => self.workspace.open_page(document_id).is_some(),
        };
        if !readable {
            return self.report_unreadable_page(document_id, cx);
        }
        if std::mem::take(&mut self.on_new_tab) {
            // The "New tab" page is no step of the history.
            self.history = NavigationHistory::new(document_id);
        } else {
            let place_left = self.scroll_place();
            self.history.visit(document_id, place_left);
        }
        self.show_current_document(cx);
    }

    /// Before drawing: the page under the code is a loaded page, and the
    /// whiteboard shown still exists. Undo or a deletion may have taken
    /// either away: the window then shows what is left.
    fn keep_open_documents_valid(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &self.pane.whiteboard
            && self.workspace.open_whiteboard(view.id).is_none()
        {
            self.pane.whiteboard = None;
            self.forget_deleted_pages();
            let page = self.pane.shown_page;
            // The whiteboard is gone: no place to come back to.
            self.history.visit(page, None);
        }
        if self.workspace.page(self.pane.shown_page).is_some()
            || self.workspace.open_page(self.pane.shown_page).is_some()
        {
            return;
        }
        let top_level_pages: Vec<DocumentId> = self
            .workspace
            .root_documents()
            .iter()
            .copied()
            .filter(|&document| {
                self.workspace.info(document).map(|info| info.kind)
                    != Some(DocumentKind::Whiteboard)
            })
            .collect();
        let readable_page = top_level_pages
            .into_iter()
            .find(|&document| self.workspace.open_page(document).is_some());
        self.pane.shown_page = readable_page.unwrap_or_else(|| self.workspace.create_page(""));
        if !self.shows_whiteboard() {
            // The page left can't be read: no place to come back to.
            self.history.visit(self.pane.shown_page, None);
        }
        self.forget_deleted_pages();
        self.pane.block_selection = None;
        self.set_caret(Caret::new(0, 0), cx);
    }

    fn go_back(&mut self, _: &GoBack, window: &mut Window, cx: &mut Context<Self>) {
        // A board opened from a preview shrinks back into it first.
        if self.start_preview_return(window, cx) {
            return;
        }
        self.go_back_now(cx);
    }

    /// Goes back to the previous document at once.
    pub(super) fn go_back_now(&mut self, cx: &mut Context<Self>) {
        self.drop_opening_picture();
        self.close_fields(cx);
        self.close_panel(cx);
        let place_left = self.scroll_place();
        if let Some(step) = self.history.go_back(place_left) {
            self.show_current_document(cx);
            self.pane.pending_scroll_place = step.place;
            self.restore_place_of_page_kept();
        }
    }

    fn go_forward(&mut self, _: &GoForward, _: &mut Window, cx: &mut Context<Self>) {
        self.drop_opening_picture();
        self.close_fields(cx);
        self.close_panel(cx);
        let place_left = self.scroll_place();
        if let Some(step) = self.history.go_forward(place_left) {
            self.show_current_document(cx);
            self.pane.pending_scroll_place = step.place;
            self.restore_place_of_page_kept();
        }
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.close_fields(cx);
        let current_caret = self.page_caret();
        if let Some(restored_caret) = self.workspace.undo(current_caret) {
            self.show_restored_caret(restored_caret, cx);
            self.show_toast("Undone", None, cx);
        }
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.close_fields(cx);
        let current_caret = self.page_caret();
        if let Some(restored_caret) = self.workspace.redo(current_caret) {
            self.show_restored_caret(restored_caret, cx);
            self.show_toast("Redone", None, cx);
        }
    }

    /// Deletes a page and its sub-pages (Cmd+Z brings them back). If the open
    /// page was among them, opens its parent instead, or the first top-level
    /// page; if no page is left at all, a new empty one.
    fn delete_page(&mut self, page_id: DocumentId, cx: &mut Context<Self>) {
        self.page_menu = None;
        if self.refuses_for_import(page_id) {
            return cx.notify();
        }
        self.start_undo_step(EditKind::Other);
        let Some(deletion) = self.workspace.delete_page(page_id) else {
            return cx.notify();
        };
        let open_documents = [self.history.current_document(), self.pane.shown_page];
        if open_documents
            .iter()
            .any(|document| deletion.deleted_documents.contains(document))
        {
            self.go_to_a_page_outside_the_trash(deletion.parent, cx);
            self.forget_deleted_pages();
            return;
        }
        self.forget_deleted_pages();
        self.after_page_left_the_tree(&deletion, cx);
    }

    /// After a page left the tree (deleted, or moved to the trash): if its
    /// page block left the open page, the blocks below moved up, and so does
    /// the cursor. The open page itself, moved to the trash, stays open.
    fn after_page_left_the_tree(&mut self, deletion: &PageDeletion, cx: &mut Context<Self>) {
        let open_page = self.pane.shown_page;
        if deletion.deleted_documents.contains(&open_page) {
            return cx.notify();
        }
        let mut caret = self.pane.caret;
        if deletion.parent == Some(open_page)
            && deletion
                .page_block_index
                .is_some_and(|removed_index| caret.block > removed_index)
        {
            caret.block -= 1;
        }
        self.set_caret(caret, cx);
    }

    /// Removes the pages that no longer exist (deleted, or created then
    /// undone) from the back and forward history.
    fn forget_deleted_pages(&mut self) {
        let workspace = &self.workspace;
        self.history
            .retain_pages(|page_id| workspace.info(page_id).is_some());
    }

    /// After undo or redo: opens the document that changed if it isn't the
    /// open one, and puts the cursor back where it was (a whiteboard has no
    /// cursor). Documents that undo removed (an undone `/page`) leave the
    /// back and forward history.
    fn show_restored_caret(&mut self, restored_caret: PageCaret, cx: &mut Context<Self>) {
        let Some(kind) = self
            .workspace
            .info(restored_caret.page)
            .map(|info| info.kind)
        else {
            self.forget_deleted_pages();
            return cx.notify();
        };
        if self.on_new_tab && self.other_tab_showing(restored_caret.page).is_none() {
            self.open_document(restored_caret.page, cx);
        }
        // The change was in another tab's page: that tab shows it.
        if self.panel_page() != Some(restored_caret.page)
            && self.history.current_document() != restored_caret.page
            && let Some(tab) = self.other_tab_showing(restored_caret.page)
        {
            self.select_tab(tab, cx);
        }
        // The change was in the side panel's page: the panel shows it.
        if self.panel_page() == Some(restored_caret.page) {
            self.focus_pane(true, cx);
            self.forget_deleted_pages();
            return self.set_caret(restored_caret.caret, cx);
        }
        self.focus_pane(false, cx);
        if restored_caret.page != self.history.current_document() {
            let place_left = self.scroll_place();
            self.history.visit(restored_caret.page, place_left);
            self.show_current_document(cx);
        }
        self.forget_deleted_pages();
        if kind == DocumentKind::Whiteboard {
            return cx.notify();
        }
        self.set_caret(restored_caret.caret, cx);
    }

    /// Shows the history's current document. A page is loaded if the
    /// workspace released it, scrolled to the top, its cursor at the end of
    /// its title; a whiteboard is framed as it was left. Either way, its
    /// ancestors unfold in the sidebar.
    fn show_current_document(&mut self, cx: &mut Context<Self>) {
        self.pending_timing = Some(("page opened", Instant::now()));
        // A preview growing or a board shrinking back belongs to the document
        // being left. (A board opened out of its preview keeps its growth
        // until it takes over, and a preview shrinking back starts after.)
        self.preview_return = None;
        if self
            .preview_growth
            .as_ref()
            .is_some_and(|growth| growth.is_growing())
        {
            self.preview_growth = None;
        }
        // A new document leaves the messages about the previous one.
        self.notice = None;
        self.toast = None;
        // What is being typed on a board, or in a page's table, is part of
        // it.
        self.finish_board_text(cx);
        self.finish_table_cell(cx);
        self.table_menu = None;
        // Leaving a document saves it at once, rather than 1 second later.
        self.save_now();
        self.save_tabs();
        let document_id = self.history.current_document();
        self.expanded_in_sidebar
            .extend(self.workspace.ancestors(document_id));
        if self.workspace.info(document_id).map(|info| info.kind) == Some(DocumentKind::Whiteboard)
        {
            self.slash_menu = None;
            self.mention_menu = None;
            self.set_aside_slash_menu = None;
            self.set_aside_mention_menu = None;
            self.pane.is_selecting = false;
            self.pane.block_selection = None;
            self.show_whiteboard(document_id);
            return cx.notify();
        }
        self.leave_whiteboard();
        let page_id = document_id;
        self.pane.shown_page = page_id;
        self.workspace.open_page(page_id);
        self.forget_window_hover_state();
        self.slash_menu = None;
        self.mention_menu = None;
        self.set_aside_slash_menu = None;
        self.set_aside_mention_menu = None;
        self.pane.is_selecting = false;
        self.pane.table_scroll_x.clear();
        // View blocks start again from their "Rows shown", their new rows
        // in their place.
        self.pane.inline_row_loads.clear();
        self.pane.kept_new_rows.clear();
        self.pane.selected_rows.clear();
        self.pane.last_clicked_row = None;
        self.pane.row_drag = None;
        self.pane.card_drag = None;
        let title_end = self.page().title().len();
        self.set_caret(Caret::new(0, title_end), cx);
    }

    /// The pointer's marks on the page left (the row box under it, the
    /// lifted cards, a Shift range's preview): the window has one pointer,
    /// and they belonged to the page it was over.
    fn forget_window_hover_state(&mut self) {
        self.hovered_row_box = None;
        self.card_lifts.clear();
        self.row_range_preview.clear();
    }

    /// ⌘O: `page`, now the history's current document, is already in
    /// place with its caret and scroll (the side panel's pane became the
    /// page's). Does what showing a document does around it: saving, the
    /// sidebar, the notice.
    fn show_page_kept_in_place(&mut self, page: DocumentId) {
        self.pending_timing = Some(("page opened", Instant::now()));
        self.notice = None;
        self.save_now();
        self.save_tabs();
        self.expanded_in_sidebar
            .extend(self.workspace.ancestors(page));
        self.forget_window_hover_state();
    }

    /// `/page`: creates an empty sub-page at `block_index` of the open page
    /// and opens it, ready for its title.
    fn create_sub_page(&mut self, block_index: usize, cx: &mut Context<Self>) {
        let parent_id = self.pane.shown_page;
        if let Some(sub_page_id) = self.workspace.create_sub_page(parent_id, block_index, "") {
            self.open_document(sub_page_id, cx);
        }
    }

    /// The sidebar's "+" button: creates an empty top-level page and opens it.
    fn create_top_level_page(&mut self, cx: &mut Context<Self>) {
        self.start_undo_step(EditKind::Other);
        let page_id = self.workspace.create_page("");
        self.open_document(page_id, cx);
    }

    /// "New database" in the sidebar: creates an empty top-level database
    /// and opens it, ready for its title.
    fn create_top_level_database(&mut self, cx: &mut Context<Self>) {
        self.start_undo_step(EditKind::Other);
        let database_id = self.workspace.create_database("");
        self.open_new_database(database_id, cx);
    }

    /// `/database`: creates an empty database at `block_index` of the open
    /// page (as a sub-page, like `/page`) and opens it, ready for its title.
    fn create_sub_database(&mut self, block_index: usize, cx: &mut Context<Self>) {
        let parent_id = self.pane.shown_page;
        if let Some(database_id) = self
            .workspace
            .create_sub_database(parent_id, block_index, "")
        {
            self.open_new_database(database_id, cx);
        }
    }

    /// Gives a new database a "Tags" column, and opens it.
    fn open_new_database(&mut self, database_id: DocumentId, cx: &mut Context<Self>) {
        if let Err(error) = self.workspace.add_property(
            database_id,
            "Tags",
            atelier_core::PropertyType::MultiSelect {
                options: Vec::new(),
            },
        ) {
            self.show_notice(error.to_string());
        }
        self.open_document(database_id, cx);
    }

    // --- The `/` menu ---------------------------------------------------------
    //
    // Typing `/` opens a menu of block types. Typing more letters filters it
    // (`/tit` → headings), arrows move the highlight, Enter applies it.

    /// Text typed after the `/`, used to filter the menu.
    fn slash_menu_query(&self) -> Option<&str> {
        let slash_menu = self.slash_menu.as_ref()?;
        self.caret_block_text()
            .get(slash_menu.slash_offset + 1..self.pane.caret.offset)
    }

    /// Menu items matching the current query, in menu order.
    fn slash_menu_items(&self) -> Vec<SlashMenuItem> {
        let query = self.slash_menu_query().unwrap_or("").to_lowercase();
        SlashMenuItem::all()
            .into_iter()
            .filter(|item| {
                query.is_empty()
                    || item.label().to_lowercase().contains(&query)
                    || item.keywords().contains(&query)
            })
            .collect()
    }

    /// Closes the `/` menu when it no longer makes sense: the cursor left it,
    /// the `/` was deleted, or nothing matches the query any more.
    fn refresh_slash_menu(&mut self) {
        // A menu set aside is checked again like the open one.
        let Some(slash_menu) = self
            .slash_menu
            .take()
            .or_else(|| self.set_aside_slash_menu.take())
        else {
            return;
        };
        let slash_offset = slash_menu.slash_offset;
        let still_there = slash_menu.block_index == self.pane.caret.block
            && self.pane.caret.offset > slash_offset
            && self.caret_block_text().get(slash_offset..slash_offset + 1) == Some("/");
        if !still_there {
            return;
        }
        // The items are read from the open menu.
        self.slash_menu = Some(slash_menu);
        let item_count = self.slash_menu_items().len();
        if item_count == 0 {
            self.set_aside_slash_menu = self.slash_menu.take();
        } else if let Some(slash_menu) = &mut self.slash_menu {
            slash_menu.highlighted_item = slash_menu.highlighted_item.min(item_count - 1);
        }
    }

    /// Applies the chosen menu item (`clicked_item`, or the highlighted one).
    /// The `/query` text is removed; an empty block changes type, a block with
    /// text gets a new block of that type below it. "Page"
    /// creates a sub-page there and opens it.
    fn confirm_slash_menu(&mut self, clicked_item: Option<usize>, cx: &mut Context<Self>) {
        let items = self.slash_menu_items();
        let Some(slash_menu) = self.slash_menu.take() else {
            return;
        };
        let Some(&chosen_item) = items.get(clicked_item.unwrap_or(slash_menu.highlighted_item))
        else {
            return;
        };
        // One step for the whole choice: undo brings back the `/query` text.
        self.start_undo_step(EditKind::Other);
        let block_index = slash_menu.block_index;
        let query_range = slash_menu.slash_offset..self.pane.caret.offset;
        self.edit_page(|page| page.replace_text(block_index, query_range, ""));
        // The `/query` text is gone: the cursor goes back where the `/` was,
        // whatever happens next (a file dialog leaves the page open, and the
        // old offset would be past the end of the text).
        self.set_caret(Caret::new(block_index, slash_menu.slash_offset), cx);
        let chosen_kind = match chosen_item {
            SlashMenuItem::Block(kind) => kind,
            SlashMenuItem::NewPage => return self.create_sub_page(block_index, cx),
            SlashMenuItem::NewTable => return self.place_table(block_index, cx),
            SlashMenuItem::NewDatabase => return self.create_sub_database(block_index, cx),
            SlashMenuItem::NewInlineDatabase => {
                // Where its data comes from is chosen in the palette.
                let purpose = page_palette::PalettePurpose::DataSource { block_index };
                return self.open_page_palette(purpose, None, cx);
            }
            SlashMenuItem::NewImage => {
                return self.choose_block_file(block_index, "Choose an image", cx);
            }
            SlashMenuItem::NewLinkedImage => {
                return self.open_image_link_editor(block_index, cx);
            }
            SlashMenuItem::NewFile => {
                return self.choose_block_file(block_index, "Choose a file", cx);
            }
            SlashMenuItem::NewWhiteboard => return self.create_sub_whiteboard(block_index, cx),
            SlashMenuItem::NewWhiteboardPreview => {
                // Which board, and which scene of it, is chosen in the palette.
                let target = page_palette::PreviewTarget::New { block_index };
                let purpose = page_palette::PalettePurpose::PreviewBoard { target };
                return self.open_page_palette(purpose, None, cx);
            }
            SlashMenuItem::Import => {
                let destination = ImportDestination::Under(self.pane.shown_page);
                return self.open_import_dialog(destination, cx);
            }
        };
        let caret_after_change = self.edit_page(|page| {
            if page.blocks[block_index].text.is_empty() {
                match page.turn_into(block_index, chosen_kind) {
                    Some(new_caret) if chosen_kind == BlockKind::Divider => Some(new_caret),
                    Some(_) => Some(Caret::new(block_index, 0)),
                    // An empty title can't change type: add the block below it.
                    None => page.insert_block_after(block_index, chosen_kind),
                }
            } else {
                page.insert_block_after(block_index, chosen_kind)
            }
        });
        // Whatever happened, the `/query` text is gone: put the cursor where
        // the core says, or back where the `/` was.
        let fallback = Caret::new(block_index, slash_menu.slash_offset);
        self.set_caret(caret_after_change.unwrap_or(fallback), cx);
    }

    // --- Mouse -----------------------------------------------------------------

    /// Text offset of the character closest to a point on screen, inside a
    /// given block. Points above or below the block are clamped to its first
    /// or last line, which is what a drag selection needs.
    fn offset_at_position(&self, block_index: usize, position: Point<Pixels>) -> usize {
        let Some(layout) = self.block_layout(block_index) else {
            return 0;
        };
        let block_bounds = layout.bounds();
        let clamped_y = if position.y < block_bounds.top() {
            block_bounds.top()
        } else if position.y >= block_bounds.bottom() {
            block_bounds.bottom() - px(1.)
        } else {
            position.y
        };
        let displayed_offset = layout
            .index_for_position(point(position.x, clamped_y))
            .unwrap_or_else(|closest_offset| closest_offset);
        let offset = self
            .displayed_text(block_index)
            .stored_offset(displayed_offset);
        // An empty block shows placeholder text: clamp to the real text.
        offset.min(self.page().blocks[block_index].text.len())
    }

    /// Mouse press on a block: 1 click places the cursor (Shift extends the
    /// selection), 2 clicks select a word, 3 clicks select the whole block.
    fn on_block_mouse_down(
        &mut self,
        block_index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        // Back to the text: the keys no longer act on selected rows.
        self.clear_row_selection(cx);
        if !self.page().blocks[block_index].kind.has_text() {
            return;
        }
        // A click on a mention opens its page; on an equation, its
        // source.
        if event.click_count == 1
            && !event.modifiers.shift
            && let Some((object_start, object)) = self.object_at_point(block_index, event.position)
        {
            return match object {
                InlineObject::Mention(page) => {
                    let in_new_tab = std::mem::take(&mut self.press_wants_new_tab);
                    self.follow_link(page, in_new_tab, cx);
                }
                InlineObject::Scene { whiteboard, scene } => {
                    let in_new_tab = std::mem::take(&mut self.press_wants_new_tab);
                    self.follow_scene_link(whiteboard, scene, in_new_tab, cx);
                }
                InlineObject::Equation => {
                    self.open_equation_editor_on(block_index, object_start, cx)
                }
                InlineObject::Date => self.open_date_editor_on(block_index, object_start, cx),
            };
        }
        let clicked_offset = self.offset_at_position(block_index, event.position);
        // A click on a link opens it, as one on a mention does.
        if event.click_count == 1
            && !event.modifiers.shift
            && let Some(url) = self.link_at_point(block_index, event.position)
        {
            return self.open_link(&url, cx);
        }
        // So does a click on a URL block's address.
        if event.click_count == 1
            && !event.modifiers.shift
            && self.url_block_text_at_point(block_index, event.position)
            && self.open_url_block(block_index, cx)
        {
            return;
        }
        // Cmd+click (Ctrl+click) on a link opens it.
        if event.modifiers.secondary(cx) && self.open_link_at(block_index, clicked_offset, cx) {
            return;
        }
        // On a URL block it opens the address (a plain click edits it).
        if event.modifiers.secondary(cx) && self.open_url_block(block_index, cx) {
            return;
        }
        self.pane.is_selecting = true;
        let text = &self.page().blocks[block_index].text;
        match event.click_count {
            2 => {
                let word_start = previous_word_start(text, next_boundary(text, clicked_offset));
                let word_end = next_word_end(text, word_start);
                self.set_caret(Caret::new(block_index, word_end), cx);
                self.pane.selection_anchor = word_start;
            }
            click_count if click_count >= 3 => {
                let text_end = text.len();
                self.set_caret(Caret::new(block_index, text_end), cx);
                self.pane.selection_anchor = 0;
            }
            // Shift+click on another block selects the blocks in between.
            _ if event.modifiers.shift
                && (block_index != self.pane.caret.block
                    || self.pane.block_selection.is_some()) =>
            {
                let anchor = self
                    .pane
                    .block_selection
                    .map_or(self.pane.caret.block, |selection| selection.anchor);
                self.pane.is_selecting = false;
                self.select_blocks(anchor, block_index, cx);
            }
            _ if event.modifiers.shift && block_index == self.pane.caret.block => {
                self.select_to(clicked_offset, cx)
            }
            _ => self.set_caret(Caret::new(block_index, clicked_offset), cx),
        }
    }

    /// With the button held down: moves the dragged blocks' drop line, or
    /// extends the selection (text inside the block where the drag started,
    /// whole blocks beyond it).
    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.follow_pointer(event, cx);
        if event.pressed_button == Some(MouseButton::Left) {
            self.follow_edge_scroll(event.position, cx);
        }
    }

    /// Hands a mouse move to the gesture going on, if any.
    fn follow_pointer(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        self.set_shift_held(event.modifiers.shift, cx);
        if self.sidebar_motion.pointer_moved(
            f32::from(event.position.x),
            event.pressed_button.is_some(),
            self.carries_document(),
            Instant::now(),
        ) {
            cx.notify();
        }
        let button_is_held = event.pressed_button == Some(MouseButton::Left);
        if self.drag_zoom_slider(event.position, cx) {
            return;
        }
        if self.follow_pending_marquee(event.position, button_is_held, cx) {
            return;
        }
        if button_is_held && self.drag_cover(event.position.y, cx) {
            return;
        }
        if button_is_held && self.drag_panel_edge(event.position.x, cx) {
            return;
        }
        if self.has_sidebar_drag() {
            if button_is_held {
                self.update_sidebar_drag(event.position, cx);
            }
            return;
        }
        if self.follow_board_pointer(event, cx) {
            return;
        }
        if self.pane.row_drag.is_some() {
            if button_is_held {
                self.update_row_drag(event.position, cx);
            }
            return;
        }
        if self.pane.card_drag.is_some() {
            if button_is_held {
                self.update_card_drag(event.position, cx);
            }
            return;
        }
        if self.tab_drag.is_some() {
            if button_is_held {
                self.update_tab_drag(event.position, cx);
            }
            return;
        }
        if self.pane.option_drag.is_some() {
            if button_is_held {
                self.update_option_drag(event.position, cx);
            }
            return;
        }
        if self.pane.column_drag.is_some() {
            if button_is_held {
                self.update_column_drag(event.position, cx);
            }
            return;
        }
        if self.pane.column_resize.is_some() {
            if button_is_held {
                self.update_column_resize(event.position.x, cx);
            }
            return;
        }
        if self.preview_resize.is_some() {
            if button_is_held {
                self.update_preview_resize(event.position, cx);
            }
            return;
        }
        if self.media_resize.is_some() {
            if button_is_held {
                self.update_media_resize(event.position, cx);
            }
            return;
        }
        if self.pane.block_drag.is_some() {
            if event.pressed_button == Some(MouseButton::Left) {
                self.update_block_drag(event.position, cx);
            }
            return;
        }
        if self.pane.marquee.is_some() {
            if event.pressed_button == Some(MouseButton::Left) {
                self.update_marquee(event.position, cx);
            }
            return;
        }
        if self.pane.is_selecting && event.pressed_button == Some(MouseButton::Left) {
            self.extend_text_selection(event.position, cx);
        }
        if event.pressed_button.is_none() {
            self.follow_link_hover(event.position, cx);
        }
    }

    /// Extends the selection being dragged to the mouse: text inside the
    /// block where it started, whole blocks beyond it.
    fn extend_text_selection(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.drag_across_blocks(position.y, cx) {
            return;
        }
        let caret_block = self.pane.caret.block;
        // Scrolled out of view: its text can't be pointed at.
        if self.block_layout(caret_block).is_none() {
            return;
        }
        // Below the title, a drag that started there selects to its end.
        let below_the_title = caret_block == 0
            && self
                .block_layout(0)
                .is_some_and(|title| position.y > title.bounds().bottom());
        let offset = if below_the_title {
            self.page().blocks[0].text.len()
        } else {
            self.offset_at_position(caret_block, position)
        };
        if offset != self.pane.caret.offset {
            self.select_to(offset, cx);
        }
    }

    /// The button is released: ends a text selection, or drops the dragged
    /// blocks.
    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.pane.is_selecting = false;
        self.stop_edge_scroll();
        self.release_cover();
        self.finish_sidebar_drag(cx);
        self.finish_row_drag(cx);
        self.finish_card_drag(cx);
        self.finish_column_resize(cx);
        self.finish_preview_resize(cx);
        self.finish_media_resize(cx);
        self.finish_column_drag(cx);
        self.finish_option_drag(cx);
        self.finish_tab_drag(cx);
        self.finish_panel_resize(cx);
        self.finish_block_drag(cx);
        self.finish_marquee(cx);
        let released_press = self.pane.pending_marquee.take();
        if released_press.is_some_and(|press| press.is_page_tail) {
            self.put_cursor_at_page_end(cx);
        }
    }

    /// A press in the empty area below the last block: a click if released
    /// there, a selection rectangle if dragged.
    fn on_tail_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        // A database page holds only its title: nothing to add under it.
        if self.page().is_database() {
            return self.close_fields(cx);
        }
        self.press_page_tail(event.position);
    }

    /// Click under the last block: puts the cursor in an empty paragraph
    /// at the end, creating it if needed. A read-only workspace gets no new
    /// paragraph: the cursor goes to the end of the last block.
    fn put_cursor_at_page_end(&mut self, cx: &mut Context<Self>) {
        if self.is_read_only() {
            let last_index = self.page().blocks.len() - 1;
            let last_length = self.page().blocks[last_index].text.len();
            return self.set_caret(Caret::new(last_index, last_length), cx);
        }
        let last_block = self
            .page()
            .blocks
            .last()
            .expect("a page always has its title");
        let last_is_empty_paragraph =
            last_block.kind == BlockKind::Paragraph && last_block.text.is_empty();
        if !last_is_empty_paragraph {
            self.start_undo_step(EditKind::Other);
            self.edit_page(|page| page.blocks.push(Block::new(BlockKind::Paragraph, "")));
        }
        self.set_caret(Caret::new(self.page().blocks.len() - 1, 0), cx);
    }

    // --- The scrolling list of blocks -----------------------------------------

    /// Tells the block list which items changed since the last frame, so it
    /// re-measures only those and keeps its scroll position. Opening another
    /// page starts the list over, at the top.
    ///
    /// Blocks are compared by id: the blocks before and after the change are
    /// the same, the ones in between were added, removed or replaced. This
    /// covers every edit (typing, Enter, Backspace, undo) without each one
    /// having to report what it did.
    fn sync_block_list(&mut self) {
        let page_id = self.pane.shown_page;
        // A database shows its rows' values: make sure they are in memory
        // (cheap when they already are).
        if self.workspace.info(page_id).map(|info| info.kind) == Some(DocumentKind::Database) {
            self.workspace.open_database(page_id);
        }
        // So do the databases shown inside the page.
        let inline_databases: Vec<DocumentId> = self
            .page()
            .blocks
            .iter()
            .filter_map(|block| match block.kind {
                BlockKind::DatabaseView { database } => Some(database),
                _ => None,
            })
            .collect();
        // Before loading them: a page showing more databases than the
        // workspace keeps loaded pages must not push itself out of memory.
        // The other pane's page too, while the side panel is open.
        // So does what a board beside the panel shows.
        let other_pane_page = self.parked_pane.as_ref().map(|pane| pane.shown_page);
        let board_documents = self.board_documents_in_view();
        // The boards the page previews stay in memory like its databases.
        let previewed_boards = self.previewed_whiteboards();
        self.forget_removed_previews();
        self.workspace.set_pages_in_view(
            std::iter::once(page_id)
                .chain(other_pane_page)
                .chain(board_documents)
                .chain(previewed_boards.iter().copied())
                .chain(inline_databases.iter().copied()),
        );
        for board_id in previewed_boards {
            self.workspace.open_whiteboard(board_id);
        }
        for database_id in inline_databases {
            self.workspace.open_database(database_id);
        }
        let new_items = self.list_items();
        let open_header = (self.page().icon.clone(), self.page().cover);
        let icon_changed = open_header != self.pane.listed_header;
        self.pane.listed_header = open_header;

        if self.pane.listed_page != page_id || self.pane.block_list.item_count() == 0 {
            self.pane.listed_page = page_id;
            self.pane.block_list.reset(new_items.len());
            self.pane.listed_items = new_items;
            if let Some(place) = self.pane.pending_scroll_place.take() {
                self.restore_scroll_place(place);
            }
            return;
        }

        let old_items = &self.pane.listed_items;
        let same_start = old_items
            .iter()
            .zip(&new_items)
            .take_while(|(old_item, new_item)| old_item == new_item)
            .count();
        if same_start == old_items.len() && same_start == new_items.len() {
            if icon_changed {
                self.pane.block_list.splice(0..1, 1);
            }
            return;
        }
        let same_end = old_items[same_start..]
            .iter()
            .rev()
            .zip(new_items[same_start..].iter().rev())
            .take_while(|(old_item, new_item)| old_item == new_item)
            .count();
        let changed_old_items = same_start..old_items.len() - same_end;
        let changed_new_count = new_items.len() - same_end - same_start;
        self.pane
            .block_list
            .splice(changed_old_items, changed_new_count);
        // The title's row was left out of that change: measure it again.
        if icon_changed && same_start > 0 {
            self.pane.block_list.splice(0..1, 1);
        }
        self.pane.listed_items = new_items;
    }

    /// Scrolls the open database's table sideways (trackpad, or Shift with
    /// a mouse wheel), from its first column to its last.
    fn scroll_table_sideways(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Inline tables scroll on their own (see `inline_database`); a
        // gallery doesn't scroll sideways.
        let Some(database_id) = self.open_database_id() else {
            return;
        };
        let owner = ViewsOwner::Database(database_id);
        if self.shows_gallery(owner) || self.swipe_holds(event) || self.scroll_axis.holds_sideways()
        {
            return;
        }
        let sideways = event.delta.pixel_delta(px(20.)).x;
        if sideways == px(0.) {
            return;
        }
        let visible_width = window.viewport_size().width
            - px(self.sidebar_motion.layout().page_left + theme::PAGE_INSET)
            - px(2. * theme::DATABASE_SIDE_PADDING);
        let hidden_width = (self.sideways_content_width(owner) - visible_width).max(px(0.));
        let scroll_x = (self.table_scroll_x(owner) - sideways).clamp(px(0.), hidden_width);
        if scroll_x != self.table_scroll_x(owner) {
            self.scroll_moved_content_sideways = true;
        }
        self.pane.table_scroll_x.insert(owner, scroll_x);
        cx.notify();
    }

    /// The items of the scrolling list for the open page (see [`ListItem`]).
    fn list_items(&self) -> Vec<ListItem> {
        let page = self.page();
        let owner = ViewsOwner::Database(page.id);
        let mut items: Vec<ListItem> = page
            .blocks
            .iter()
            .map(|block| ListItem::Block(block.id))
            .collect();
        if page.database.is_some() && self.shows_gallery(owner) {
            items.push(ListItem::ViewTabs(page.id));
            items.extend(self.gallery_list_items(owner));
        } else if page.database.is_some() && self.shows_board(owner) {
            items.push(ListItem::ViewTabs(page.id));
            items.push(ListItem::Board {
                database: page.id,
                columns_fingerprint: self.board_fingerprint(owner),
            });
        } else if page.database.is_some() {
            items.push(ListItem::ViewTabs(page.id));
            items.push(ListItem::TableHeader(page.id));
            let rows = self.shown_rows(owner);
            items.extend(
                rows.into_iter()
                    .enumerate()
                    .map(|(index, row)| ListItem::TableRow {
                        database: page.id,
                        row,
                        index,
                    }),
            );
            if !self.is_read_only() {
                items.push(ListItem::NewTableRow(page.id));
            }
        }
        let backlink_count = self.backlink_count();
        if backlink_count > 0 {
            items.push(ListItem::Backlinks(backlink_count));
        }
        items.push(ListItem::Tail);
        items
    }

    /// If the cursor moved, makes sure its block is drawn in this frame, so
    /// that the block can then scroll the page to the cursor's exact line
    /// (see `render_block`). A block far off screen is brought into view
    /// first.
    fn prepare_caret_reveal(&mut self) {
        self.pane.reveal_caret_in_frame = std::mem::take(&mut self.pane.reveal_caret);
        if !self.pane.reveal_caret_in_frame {
            return;
        }
        let caret_block = self.pane.caret.block;
        let drawn_last_frame = self
            .pane
            .block_list
            .bounds_for_item(caret_block)
            .is_some_and(|block_bounds| {
                let visible = self.pane.block_list.viewport_bounds();
                block_bounds.bottom() > visible.top() && block_bounds.top() < visible.bottom()
            });
        if !drawn_last_frame {
            self.pane.block_list.scroll_to_reveal_item(caret_block);
        }
    }

    /// One frame of `--scroll-test`: scrolls one step and asks for the next
    /// frame, or prints the result when done.
    fn run_scroll_test(&mut self, window: &mut Window) {
        let Some(scroll_test) = &mut self.scroll_test else {
            return;
        };
        let (view_work_time, view_work_runs) = self.view_work.take();
        if scroll_test.warmup_frames_left > 0 {
            scroll_test.warmup_frames_left -= 1;
            window.request_animation_frame();
            return;
        }
        scroll_test.frame_intervals.record_frame();
        scroll_test.view_work_times.push(view_work_time);
        scroll_test.view_work_runs.push(view_work_runs);
        if scroll_test.frames_left == 0 {
            log::info!(
                "timing: scroll test: {}",
                scroll_test.frame_intervals.summary()
            );
            let runs = &scroll_test.view_work_runs;
            log::info!(
                "timing: database views computed per frame: {} (runs per frame: {} to {})",
                perf::duration_summary(&scroll_test.view_work_times),
                runs.iter().min().copied().unwrap_or(0),
                runs.iter().max().copied().unwrap_or(0),
            );
            self.scroll_test = None;
            return;
        }
        scroll_test.frames_left -= 1;
        match &mut self.pane.whiteboard {
            Some(view) => view.run_scroll_test_step(SCROLL_TEST_FRAMES - scroll_test.frames_left),
            None => self.pane.block_list.scroll_by(px(SCROLL_TEST_STEP)),
        }
        window.request_animation_frame();
    }

    /// One item of the block list, centered in the page column: a block (the
    /// first one with the page's top space and icon), or the empty area under
    /// the last block.
    fn render_list_item(
        &mut self,
        item_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let content = self.render_list_item_content(item_index, window, cx);
        if item_index > 0 {
            return content;
        }
        // The cover spans the whole width above the title's row.
        div()
            .w_full()
            .flex()
            .flex_col()
            .children(self.render_page_cover(window, cx))
            .child(content)
            .into_any_element()
    }

    /// One item of the page's list, without the cover.
    fn render_list_item_content(
        &mut self,
        item_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let block_count = self.page().blocks.len();
        // A block hidden in a closed toggle stays in the list, with no
        // height: list positions keep matching block positions.
        if self
            .pane
            .hidden_blocks
            .get(item_index)
            .copied()
            .unwrap_or(false)
        {
            return div().into_any_element();
        }
        if let Some(BlockKind::Image { image }) =
            self.page().blocks.get(item_index).map(|block| block.kind)
        {
            self.keep_image_decoded(image, decoded_images::ImageUse::Block, cx);
        }
        if item_index < block_count
            && matches!(
                self.page().blocks[item_index].kind,
                BlockKind::LinkedImage { .. }
            )
        {
            self.keep_linked_image_ready(item_index, cx);
        }
        self.keep_gallery_covers_decoded(item_index, cx);
        let item_content = if item_index < block_count {
            let editor_focused =
                self.focus_handle.is_focused(window) && !self.draws_unfocused_pane();
            let depth = self.page().blocks[item_index].depth;
            let is_selected = self.pane.selected_blocks.contains(&item_index);
            // The highlight leaves out the space above the block, so that
            // selected blocks stay visibly apart.
            let highlight_top = block_area_top(self.page().blocks[item_index].kind);
            let block_element = div()
                .pl(px(theme::INDENT_WIDTH * depth as f32))
                .child(
                    div()
                        .relative()
                        .rounded(px(4.))
                        .when(is_selected, |block| {
                            block.child(
                                div()
                                    .debug_selector(move || format!("block-highlight-{item_index}"))
                                    .absolute()
                                    .top(highlight_top)
                                    .bottom_0()
                                    // A little room left of the text, so it
                                    // doesn't touch the highlight's edge.
                                    .left(px(-theme::BLOCK_SELECTION_PADDING_LEFT))
                                    .right_0()
                                    .rounded(px(4.))
                                    .bg(theme::palette(cx).block_selection()),
                            )
                        })
                        .when_some(self.block_flash_opacity(item_index), |block, opacity| {
                            block.child(
                                div()
                                    .debug_selector(move || format!("block-flash-{item_index}"))
                                    .absolute()
                                    .top(highlight_top)
                                    .bottom_0()
                                    .left(px(-theme::BLOCK_SELECTION_PADDING_LEFT))
                                    .right_0()
                                    .rounded(px(4.))
                                    .bg(theme::palette(cx).block_flash().opacity(opacity)),
                            )
                        })
                        .when(self.is_dragged(item_index), |block| block.opacity(0.4))
                        // Dragged page blocks would go inside this one.
                        .when(self.is_page_block_drop_target(item_index), |block| {
                            block.child(
                                div()
                                    .debug_selector(move || {
                                        format!("block-drop-target-{item_index}")
                                    })
                                    .absolute()
                                    .top(highlight_top)
                                    .bottom_0()
                                    .left(px(-theme::BLOCK_SELECTION_PADDING_LEFT))
                                    .right_0()
                                    .rounded(px(4.))
                                    .bg(theme::palette(cx).drop_target()),
                            )
                        })
                        // A right-click opens the block menu.
                        .when(self.has_drag_handle(item_index), |block| {
                            block.on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                                    editor.open_block_menu_on(
                                        item_index,
                                        event.position,
                                        window,
                                        cx,
                                    );
                                }),
                            )
                        })
                        .child(self.render_block(item_index, editor_focused, cx))
                        .when(self.has_drag_handle(item_index), |block| {
                            block.child(self.render_drag_handle(item_index, cx))
                        }),
                )
                .into_any_element();
            if item_index == 0 {
                let header = div()
                    .id("page-header")
                    .pt(px(PAGE_TOP_PADDING))
                    .relative()
                    .group(PAGE_HEADER_GROUP);
                self.accept_cover_drops(header, cx)
                    .children(self.render_page_header_actions(cx))
                    .children(self.render_page_header_icon(cx))
                    .child(block_element)
                    .children(self.render_page_properties(cx))
                    .into_any_element()
            } else {
                block_element
            }
        } else {
            match self.pane.listed_items.get(item_index) {
                Some(&ListItem::ViewTabs(database)) => {
                    self.render_view_tabs(ViewsOwner::Database(database), cx)
                }
                Some(&ListItem::TableHeader(database)) => {
                    self.render_table_header(ViewsOwner::Database(database), cx)
                }
                Some(&ListItem::TableRow {
                    database,
                    row,
                    index,
                }) => self.render_table_row(ViewsOwner::Database(database), index, row, cx),
                Some(&ListItem::NewTableRow(database)) => {
                    self.render_new_table_row(ViewsOwner::Database(database), cx)
                }
                Some(&ListItem::GalleryLine {
                    database,
                    first_card,
                    card_count,
                    columns,
                    ..
                }) => self.render_gallery_line(
                    ViewsOwner::Database(database),
                    first_card..first_card + card_count,
                    columns,
                    cx,
                ),
                Some(&ListItem::GalleryLoadMore {
                    database,
                    hidden_count,
                }) => {
                    self.render_gallery_load_more(ViewsOwner::Database(database), hidden_count, cx)
                }
                Some(&ListItem::Board { database, .. }) => {
                    self.render_board(ViewsOwner::Database(database), cx)
                }
                Some(ListItem::Backlinks(_)) => div()
                    .children(self.render_linked_pages(cx))
                    .children(self.render_backlinks(cx))
                    .into_any_element(),
                _ => div()
                    .id("page-tail")
                    .h(px(PAGE_TAIL_HEIGHT))
                    .cursor(CursorStyle::IBeam)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_tail_mouse_down))
                    .into_any_element(),
            }
        };
        // A database's table is wider than a page: it takes the window's
        // width, with a margin on each side.
        if self.page().is_database() {
            // The table (everything after the title and the view tabs)
            // scrolls sideways as one, clipped at the margins. Clipping
            // cuts every side, so only what scrolls is clipped: a lifted
            // gallery card rises out of its line.
            let is_table_item = self.item_scrolls_sideways(item_index);
            return div()
                .w_full()
                .px(px(theme::DATABASE_SIDE_PADDING))
                .when(is_table_item, |item| item.overflow_hidden())
                .child(
                    div()
                        .when(is_table_item, |table_item| {
                            table_item
                                .relative()
                                .left(-self.table_scroll_x(ViewsOwner::Database(self.page().id)))
                        })
                        .child(item_content),
                )
                .into_any_element();
        }
        // The line where dragged blocks would land, above this item.
        let drop_line = self
            .drop_line_depth(item_index)
            .or_else(|| self.file_drop_line_depth(item_index, cx))
            .map(|depth| {
                div()
                    .absolute()
                    .top(px(-2.))
                    .left(px(
                        theme::PAGE_SIDE_PADDING + theme::INDENT_WIDTH * depth as f32
                    ))
                    .right(px(theme::PAGE_SIDE_PADDING))
                    .h(px(3.))
                    .rounded(px(2.))
                    .bg(theme::palette(cx).accent)
            });
        div()
            .w_full()
            .flex()
            .justify_center()
            // Room for the block handles, left of the page's column, inside
            // the list (which clips at its edges): half of the window is
            // often narrower than the column.
            .when(self.draws_the_panel(), |row| {
                row.px(px(theme::PANEL_PAGE_INSET))
            })
            // A press in the margin, beside the text column, starts a
            // selection rectangle (the column handles presses inside it).
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|editor, event: &MouseDownEvent, window, cx| {
                    editor.start_marquee(event, window, cx);
                }),
            )
            .child(
                div()
                    .relative()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                            editor.on_column_mouse_down(item_index, event, window, cx);
                        }),
                    )
                    // Hovering anywhere on the row, margin included, shows
                    // its drag handle.
                    .group(DRAG_HANDLE_GROUP)
                    .w(px(theme::PAGE_WIDTH))
                    .max_w_full()
                    .px(px(theme::PAGE_SIDE_PADDING))
                    .child(item_content)
                    .children(drop_line),
            )
            .into_any_element()
    }

    /// Whether the list's item at `item_index`, in a database's full
    /// page, belongs to the table that scrolls sideways: everything after
    /// the title and the view tabs, except a gallery's lines and "Load
    /// more", which fit the window.
    fn item_scrolls_sideways(&self, item_index: usize) -> bool {
        item_index > self.page().blocks.len()
            && !matches!(
                self.pane.listed_items.get(item_index),
                Some(ListItem::GalleryLine { .. } | ListItem::GalleryLoadMore { .. })
            )
    }

    /// The ⋮⋮ handle in the margin left of a block: shown while the mouse is
    /// over the row; pressing it selects the block and starts a drag (see
    /// `block_drag`).
    fn render_drag_handle(&self, block_index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = theme::metrics(self.page().blocks[block_index].kind);
        // Always the same size, centered on the block's first line: a long
        // block keeps a small handle at its top.
        let top = metrics.space_above + (metrics.line_height - px(theme::DRAG_HANDLE_HEIGHT)) / 2.;
        div()
            .id(("drag-handle", block_index))
            .debug_selector(move || format!("drag-handle-{block_index}"))
            .absolute()
            .top(top)
            .h(px(theme::DRAG_HANDLE_HEIGHT))
            .left(px(-theme::DRAG_HANDLE_WIDTH - theme::DRAG_HANDLE_GAP))
            .w(px(theme::DRAG_HANDLE_WIDTH))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme::DRAG_HANDLE_RADIUS))
            .bg(theme::palette(cx).page)
            .cursor(CursorStyle::OpenHand)
            .opacity(0.)
            .group_hover(DRAG_HANDLE_GROUP, |handle| handle.opacity(1.))
            // Outlined under the mouse: flat, like every part of the page.
            .when(self.pane.block_drag.is_none(), |handle| {
                handle.hover(|handle| handle.border_1().border_color(theme::palette(cx).stroke))
            })
            .child(
                // The dots keep their size whatever the block's height,
                // centered in the handle.
                svg()
                    .debug_selector(move || format!("drag-handle-dots-{block_index}"))
                    .path("icons/drag-handle.svg")
                    .w(px(theme::DRAG_HANDLE_DOTS_WIDTH))
                    .h(px(theme::DRAG_HANDLE_DOTS_HEIGHT))
                    .flex_none()
                    .text_color(theme::palette(cx).icon),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    editor.start_block_drag(block_index, event, window, cx);
                }),
            )
    }

    /// Typing must work even when the cursor's block is scrolled out of view
    /// (and so not drawn): this invisible layer receives the keyboard then,
    /// and the first key typed scrolls back to the cursor.
    fn render_input_fallback(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let block_layouts = self.pane.block_layouts.clone();
        let caret_block = self.pane.caret.block;
        let focus_handle = self.focus_handle.clone();
        let editor = cx.entity();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                // Blocks are laid out before anything is painted, so this
                // knows whether the cursor's block was drawn.
                let caret_block_drawn = block_layouts
                    .borrow()
                    .get(caret_block)
                    .is_some_and(Option::is_some);
                if !caret_block_drawn {
                    window.handle_input(
                        &focus_handle,
                        ElementInputHandler::new(bounds, editor),
                        cx,
                    );
                }
            },
        )
        .absolute()
        .size_full()
    }

    // --- Drawing -------------------------------------------------------------

    /// Builds the elements of one block: an optional marker (bullet, number,
    /// checkbox, arrow, icon), the text, the transparent canvas that draws
    /// the cursor, and the `/` menu when it is open in this block.
    fn render_block(
        &self,
        block_index: usize,
        editor_focused: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let block = &self.page().blocks[block_index];
        let kind = block.kind;

        if let BlockKind::Page { page: sub_page } = kind {
            return self.render_page_block(block_index, sub_page, cx);
        }
        if let BlockKind::DatabaseView { database } = kind {
            let owner = ViewsOwner::Block {
                page: self.page().id,
                block: block.id,
                database,
            };
            return self.render_inline_database(block_index, owner, cx);
        }
        if let BlockKind::Image { image } = kind {
            return self.render_image_block(block_index, image, cx);
        }
        if let BlockKind::LinkedImage { preview, full } = kind {
            return self.render_linked_image_block(block_index, preview, full, cx);
        }
        if let BlockKind::WhiteboardEmbed {
            whiteboard,
            scene,
            frame,
        } = kind
        {
            return self.render_whiteboard_preview_block(block_index, whiteboard, scene, frame, cx);
        }
        if let BlockKind::File { file, size } = kind {
            return self.render_file_block(block_index, file, size, cx);
        }
        if kind == BlockKind::Table {
            return self.render_table_block(block_index, cx);
        }
        if kind == BlockKind::Divider {
            return div()
                .py(px(11.))
                .child(div().h(px(1.)).w_full().bg(theme::palette(cx).stroke))
                .into_any_element();
        }

        let metrics = theme::metrics(kind);
        let has_caret = editor_focused && block_index == self.pane.caret.block;
        // An equation block without the cursor shows its formula.
        if kind == BlockKind::Equation
            && block_index != self.pane.caret.block
            && let Some(equation) = self.equation_renderer.render_display(&block.text)
        {
            return self.render_equation_formula(block_index, &equation, cx);
        }
        let is_ticked_todo = matches!(kind, BlockKind::Todo { checked: true });

        // The widths of an equation room's spaces in this block's font, and
        // where its baseline sits, for drawing equations (see
        // `equation_render`).
        let text_system = cx.text_system().clone();
        let family = theme::block_font_family(kind, block.font);
        let measured_font_id = text_system.resolve_font(&font(family));
        if let (Ok(wide), Ok(narrow)) = (
            text_system.advance(
                measured_font_id,
                metrics.font_size,
                equation_render::WIDE_SPACE,
            ),
            text_system.advance(
                measured_font_id,
                metrics.font_size,
                equation_render::NARROW_SPACE,
            ),
        ) && metrics.font_size > px(0.)
            && wide.width > px(0.)
            && narrow.width > px(0.)
        {
            self.room_spaces.borrow_mut().insert(
                family,
                equation_render::RoomSpaces {
                    wide_em: wide.width / metrics.font_size,
                    narrow_em: narrow.width / metrics.font_size,
                },
            );
        }
        let ascent = text_system.ascent(measured_font_id, metrics.font_size);
        let descent = text_system
            .descent(measured_font_id, metrics.font_size)
            .abs();

        // Mentions are drawn as their labels: offsets go through it.
        let block_text = self.displayed_text(block_index);
        // The equations drawn as formulas: their room, and their drawing.
        let drawn_equations: Vec<(Range<usize>, Rc<equation_render::RenderedEquation>)> =
            block_text
                .drawn_equations()
                .into_iter()
                .filter_map(|(room, latex)| Some((room, self.equation_renderer.render(&latex)?)))
                .collect();
        let rooms: Vec<Range<usize>> = drawn_equations
            .iter()
            .map(|(room, _)| room.clone())
            .collect();
        let (displayed_text, text_color): (SharedString, _) = if block.text.is_empty() {
            (
                placeholder(kind, has_caret).into(),
                theme::palette(cx).placeholder,
            )
        } else if is_ticked_todo {
            (
                block_text.text.clone().into(),
                theme::palette(cx).text_muted,
            )
        } else {
            (block_text.text.clone().into(), theme::palette(cx).text)
        };

        let mut block_font = font(theme::block_font_family(kind, block.font));
        block_font.weight = metrics.weight;
        let shows_real_text = has_caret && !block.text.is_empty();
        // The placeholder of an empty block has no styles.
        let marks = if block.text.is_empty() {
            Vec::new()
        } else {
            block_text.displayed_marks(&block.marks)
        };
        let runs = text_runs(
            displayed_text.len(),
            block_font,
            text_color,
            &marks,
            TextHighlights {
                selected: shows_real_text
                    .then(|| block_text.displayed_range(&self.selected_range())),
                marked: shows_real_text
                    .then_some(self.pane.marked_range.as_ref())
                    .flatten()
                    .map(|marked_range| block_text.displayed_range(marked_range)),
                equation_rooms: &rooms,
                reminder_clock: Some((
                    CalendarDate::now(),
                    self.workspace.settings().default_reminder_time,
                )),
                whole_link: kind == BlockKind::Url && !block.text.is_empty(),
            },
            is_ticked_todo,
            theme::palette(cx),
        );
        let styled_text = StyledText::new(displayed_text).with_runs(runs);
        // The symbols of mentioned pages, painted in the room their labels
        // leave after the `@`.
        let mention_icons: Vec<(usize, usize, &'static str)> = block_text
            .mentions()
            .filter_map(|(label, page)| {
                let info = self.workspace.info(page)?;
                let DisplayedIcon::Symbol(path) = displayed_icon(Some(info)) else {
                    return None;
                };
                let start = label.start + '@'.len_utf8();
                let title = self.mention_title(page);
                Some((start, label.end - title.len(), path))
            })
            .chain(block_text.scenes().map(|(label, whiteboard, scene)| {
                let title = self.scene_title(whiteboard, scene);
                (label.start, label.end - title.len(), "icons/scenes.svg")
            }))
            .collect();
        let icon_color = theme::palette(cx).icon;
        // Where the pointer shows a hand: mentions and links.
        let clickable_ranges: Vec<Range<usize>> = block_text
            .mentions()
            .map(|(label, _)| label)
            .chain(block_text.scenes().map(|(label, ..)| label))
            .chain(
                marks
                    .iter()
                    .filter(|mark| matches!(mark.style, TextStyle::Link { .. }))
                    .map(|mark| mark.range.clone()),
            )
            .collect();

        // The canvas is placed after the text, so it is processed once the
        // text has been laid out: the layout is ready to use when it paints.
        let text_layout = styled_text.layout().clone();
        let block_layouts = self.pane.block_layouts.clone();
        // Selected blocks hide the cursor: keys act on the blocks. So do a
        // typed cell of a table and its menu.
        let draws_caret = has_caret
            && self.selected_range().is_empty()
            && self.pane.block_selection.is_none()
            && self.table_cell_editing.is_none()
            && self.table_menu.is_none();
        let reveals_caret = has_caret && self.pane.reveal_caret_in_frame;
        let caret_offset = block_text.displayed_offset(self.pane.caret.offset);
        let caret_look = self.pane.caret_look;
        let painted_caret = self.pane.caret_motion.painted.clone();
        let focus_handle = self.focus_handle.clone();
        let editor = cx.entity();
        let equation_color = text_color;
        let equation_font_size = metrics.font_size;
        let caret_overlay = canvas(
            move |bounds, window, _| {
                if let Some(saved_layout) = block_layouts.borrow_mut().get_mut(block_index) {
                    *saved_layout = Some(text_layout.clone());
                }
                // The cursor just moved: ask the list to scroll so that its
                // line is visible, with a margin.
                if reveals_caret
                    && let Some(caret_position) = text_layout.position_for_index(caret_offset)
                {
                    let margin = px(CARET_SCROLL_MARGIN);
                    window.request_autoscroll(Bounds::from_corners(
                        point(caret_position.x, caret_position.y - margin),
                        point(
                            caret_position.x + px(2.),
                            caret_position.y + text_layout.line_height() + margin,
                        ),
                    ));
                }
                let hitboxes: Vec<Hitbox> = clickable_ranges
                    .iter()
                    .flat_map(|range| inline_objects::range_boxes(&text_layout, range, bounds))
                    .map(|area| window.insert_hitbox(area, HitboxBehavior::Normal))
                    .collect();
                (text_layout, hitboxes)
            },
            move |bounds, (text_layout, hitboxes), window, cx| {
                for hitbox in &hitboxes {
                    window.set_cursor_style(CursorStyle::PointingHand, hitbox);
                }
                for &(start, end, path) in &mention_icons {
                    let (Some(from), Some(to)) = (
                        text_layout.position_for_index(start),
                        text_layout.position_for_index(end),
                    ) else {
                        continue;
                    };
                    let side = equation_font_size;
                    let room_width = if to.y == from.y { to.x - from.x } else { side };
                    let origin = point(
                        from.x + (room_width - side).max(px(0.)) / 2.,
                        from.y + (text_layout.line_height() - side) / 2.,
                    );
                    let _ = window.paint_svg(
                        Bounds::new(origin, size(side, side)),
                        path.into(),
                        None,
                        gpui::TransformationMatrix::unit(),
                        icon_color,
                        cx,
                    );
                }
                if has_caret {
                    window.handle_input(
                        &focus_handle,
                        ElementInputHandler::new(bounds, editor),
                        cx,
                    );
                }
                // Each drawn equation over its room: centered in it, on the
                // text's baseline, in the text's color.
                for (room, equation) in &drawn_equations {
                    let (Some(start), Some(end)) = (
                        text_layout.position_for_index(room.start),
                        text_layout.position_for_index(room.end),
                    ) else {
                        continue;
                    };
                    let width = equation_font_size * equation.width_em;
                    let height = equation_font_size * equation.height_em;
                    let room_width = if end.y == start.y {
                        end.x - start.x
                    } else {
                        width
                    };
                    let baseline =
                        start.y + (text_layout.line_height() - (ascent + descent)) / 2. + ascent;
                    let origin = point(
                        start.x + (room_width - width).max(px(0.)) / 2.,
                        baseline - equation_font_size * equation.baseline_em,
                    );
                    let _ = window.paint_svg(
                        Bounds::new(origin, size(width, height)),
                        equation.key.clone(),
                        Some(&equation.svg),
                        gpui::TransformationMatrix::unit(),
                        equation_color,
                        cx,
                    );
                }
                if draws_caret
                    && let Some(caret_position) = text_layout.position_for_index(caret_offset)
                {
                    let caret_height = text_layout.line_height() - px(4.);
                    let resting_origin = point(caret_position.x, caret_position.y + px(2.));
                    // Gliding from another block: between there and here.
                    let caret_origin = match caret_look.glide {
                        Some((from, progress)) => from + (resting_origin - from) * progress,
                        None => resting_origin,
                    };
                    let (caret_width, caret_color) = if caret_look.is_in_code {
                        (
                            px(theme::CARET_IN_CODE_WIDTH),
                            theme::palette(cx).inline_code,
                        )
                    } else {
                        (px(theme::CARET_WIDTH), theme::palette(cx).text)
                    };
                    let caret_bounds = Bounds::new(caret_origin, size(caret_width, caret_height));
                    painted_caret.set(Some((block_index, caret_bounds)));
                    window.paint_quad(fill(caret_bounds, caret_color.opacity(caret_look.opacity)));
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let text_area = div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(styled_text)
            .child(caret_overlay);

        let row = div()
            .flex()
            .flex_row()
            .text_size(metrics.font_size)
            .line_height(metrics.line_height)
            .when_some(
                self.render_marker(block_index, kind, metrics.line_height, cx),
                |row, marker| row.child(marker),
            )
            .child(text_area)
            .when(kind == BlockKind::Quote, |row| {
                row.border_l_3()
                    .border_color(theme::palette(cx).text)
                    .pl(px(14.))
            })
            .when(kind == BlockKind::Callout, |row| {
                row.bg(theme::palette(cx).callout_background)
                    .rounded(px(4.))
                    .px(px(12.))
                    .py(px(12.))
            })
            .when(kind.holds_source(), |row| {
                row.bg(theme::palette(cx).code_background)
                    .rounded(px(4.))
                    .px(px(16.))
                    .py(px(12.))
            });
        // An equation block being edited: its formula under its source.
        let equation_preview = (kind == BlockKind::Equation && has_caret)
            .then(|| self.render_equation_preview(block_index, cx))
            .flatten();
        let row = div()
            .flex()
            .flex_col()
            .child(row)
            .children(equation_preview);

        div()
            .id(("block", block_index))
            .pt(metrics.space_above + px(1.))
            .pb(px(1.))
            // Over a link (its card shown), a click opens it.
            .cursor(if self.hovers_link_of(block_index) {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, event, window, cx| {
                    editor.on_block_mouse_down(block_index, event, window, cx)
                }),
            )
            .child(row)
            .when(has_caret && self.slash_menu.is_some(), |block_element| {
                block_element.child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(8.))
                            .child(self.render_slash_menu(cx)),
                    )
                    .with_priority(1),
                )
            })
            .when(has_caret && self.mention_menu.is_some(), |block_element| {
                block_element.child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(8.))
                            .child(self.render_mention_menu(cx)),
                    )
                    .with_priority(1),
                )
            })
            .into_any_element()
    }

    /// A sub-page, drawn as its icon and title (read from the workspace
    /// index, so renaming the sub-page updates it at once). Clicking it opens
    /// the sub-page. The cursor never stops here: arrows skip it.
    fn render_page_block(
        &self,
        block_index: usize,
        sub_page: DocumentId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sub_page_info = self.workspace.info(sub_page);
        let title =
            displayed_title(sub_page_info.map_or("", |info| info.title.as_str())).to_string();
        let metrics = theme::metrics(BlockKind::Page { page: sub_page });
        let icon = displayed_icon(sub_page_info);
        let page_link_smudges = self.pane.page_link_smudges.clone();
        let smudge_icon = icon.clone();
        // The same hover as the sidebar's rows: it fades after the mouse
        // leaves, leaving a short trail down a list of links.
        let block_id = self.page().blocks[block_index].id;
        let hover_amount = self.page_link_hover_trail.amount(block_id, Instant::now());
        div()
            .id(("block", block_index))
            .pt(metrics.space_above + px(1.))
            .pb(px(1.))
            .child(
                div()
                    .id(("page-link", block_index))
                    .flex()
                    .flex_row()
                    .items_center()
                    .rounded(px(theme::HOVER_ROW_RADIUS))
                    .text_size(metrics.font_size)
                    .line_height(metrics.line_height)
                    .cursor(CursorStyle::PointingHand)
                    .when(hover_amount > 0., |link| {
                        link.bg(theme::palette(cx).hover.opacity(hover_amount))
                    })
                    .on_hover(cx.listener(move |editor, is_hovered: &bool, _, cx| {
                        editor
                            .page_link_hover_trail
                            .hover(block_id, *is_hovered, Instant::now());
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(theme::MARKER_WIDTH))
                            .flex_none()
                            .flex()
                            .justify_center()
                            .child(icon),
                    )
                    .child(
                        div()
                            .relative()
                            .debug_selector(move || format!("page-link-title-{block_index}"))
                            .font_weight(theme::UI_MEDIUM_WEIGHT)
                            .border_b_1()
                            .border_color(theme::palette(cx).stroke)
                            .child(title)
                            .child(
                                canvas(
                                    move |title_bounds, _, _| {
                                        page_link_smudges.borrow_mut().insert(
                                            block_index,
                                            material::page_link_smudges(
                                                title_bounds,
                                                smudge_icon.emoji_text(),
                                            ),
                                        );
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            ),
                    )
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        // The end of a selection rectangle isn't a click.
                        if editor.pane.press_became_marquee {
                            return;
                        }
                        window.focus(&editor.focus_handle, cx);
                        let in_new_tab = window.modifiers().secondary(cx);
                        editor.follow_link(sub_page, in_new_tab, cx);
                    })),
            )
            .into_any_element()
    }

    /// Left gutter of a block: bullet, number, checkbox, toggle arrow or
    /// callout icon. `None` for block types without one.
    fn render_marker(
        &self,
        block_index: usize,
        kind: BlockKind,
        line_height: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let gutter = || {
            div()
                .w(px(theme::MARKER_WIDTH))
                .h(line_height)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
        };
        match kind {
            // The bullet changes shape inside another bullet.
            BlockKind::Bulleted => {
                let bullet = ["•", "◦", "▪"][self.page().bullet_level(block_index) % 3];
                Some(gutter().child(bullet).into_any_element())
            }
            BlockKind::Numbered => Some(
                gutter()
                    .child(format!("{}.", self.page().list_number(block_index)))
                    .into_any_element(),
            ),
            BlockKind::Todo { checked } => Some(
                gutter()
                    .child(self.render_checkbox(block_index, checked, cx))
                    .into_any_element(),
            ),
            // The arrow opens and closes the toggle.
            BlockKind::Toggle { open } => Some(
                gutter()
                    .child(
                        div()
                            .id(("toggle-arrow", block_index))
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .text_color(theme::palette(cx).text_muted)
                            .cursor(CursorStyle::PointingHand)
                            .hover(|style| style.bg(theme::palette(cx).hover))
                            .child(if open { "▾" } else { "▸" })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |editor, _, window, cx| {
                                    // Folding must not also move the cursor.
                                    cx.stop_propagation();
                                    window.focus(&editor.focus_handle, cx);
                                    editor.toggle_open(block_index, cx);
                                }),
                            ),
                    )
                    .into_any_element(),
            ),
            // A toggle heading's chevron: the arrow of the design reference,
            // in the text colour, the same size at every heading level.
            BlockKind::ToggleHeading1 { open }
            | BlockKind::ToggleHeading2 { open }
            | BlockKind::ToggleHeading3 { open }
            | BlockKind::ToggleHeading4 { open } => Some(
                gutter()
                    .child(
                        div()
                            .id(("toggle-heading-chevron", block_index))
                            .size(px(theme::TOGGLE_HEADING_CHEVRON_BOX))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .cursor(CursorStyle::PointingHand)
                            .hover(|style| style.bg(theme::palette(cx).hover))
                            .child(
                                svg()
                                    .path(if open {
                                        "icons/chevron-down.svg"
                                    } else {
                                        "icons/chevron-right.svg"
                                    })
                                    .size(px(theme::TOGGLE_HEADING_CHEVRON_SIZE))
                                    .text_color(theme::palette(cx).text),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |editor, _, window, cx| {
                                    // Folding must not also move the cursor.
                                    cx.stop_propagation();
                                    window.focus(&editor.focus_handle, cx);
                                    editor.toggle_open(block_index, cx);
                                }),
                            ),
                    )
                    .into_any_element(),
            ),
            BlockKind::Callout => Some(gutter().child("💡").into_any_element()),
            BlockKind::Title
            | BlockKind::Paragraph
            | BlockKind::Heading1
            | BlockKind::Heading2
            | BlockKind::Heading3
            | BlockKind::Heading4
            | BlockKind::Quote
            | BlockKind::Divider
            | BlockKind::Page { .. }
            | BlockKind::DatabaseView { .. }
            | BlockKind::Table
            | BlockKind::Image { .. }
            | BlockKind::LinkedImage { .. }
            | BlockKind::File { .. }
            | BlockKind::WhiteboardEmbed { .. }
            | BlockKind::Url
            | BlockKind::Equation
            | BlockKind::Code => None,
        }
    }

    /// The clickable checkbox of a to-do.
    fn render_checkbox(
        &self,
        block_index: usize,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(("todo", block_index))
            .size(px(16.))
            .rounded(px(3.))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.))
            .line_height(px(16.))
            // A read-only workspace keeps its ticks: no pointing hand.
            .when(!self.is_read_only(), |checkbox| {
                checkbox.cursor(CursorStyle::PointingHand)
            })
            .map(|checkbox| {
                if checked {
                    checkbox
                        .bg(theme::palette(cx).check)
                        .text_color(theme::palette(cx).white)
                        .child("✓")
                } else {
                    checkbox
                        .border_1()
                        .border_color(theme::palette(cx).stroke_strong)
                        .hover(|style| style.bg(theme::palette(cx).hover))
                }
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, _, _, cx| {
                    // Ticking the box must not also move the cursor.
                    cx.stop_propagation();
                    if editor.is_read_only() {
                        return;
                    }
                    editor.start_undo_step(EditKind::Other);
                    editor.edit_page(|page| page.toggle_todo(block_index));
                    cx.notify();
                }),
            )
    }

    /// The floating `/` menu. The caller wraps it in `deferred(anchored(…))`
    /// so it is painted above the following blocks.
    fn render_slash_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let highlighted_item = self
            .slash_menu
            .as_ref()
            .map_or(0, |slash_menu| slash_menu.highlighted_item);
        div()
            .id("slash-menu")
            .occlude()
            .mt(px(4.))
            .w(px(280.))
            .py(px(6.))
            .bg(theme::palette(cx).surface)
            .rounded(px(8.))
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(theme::palette(cx).text)
            .child(
                div()
                    .px(px(14.))
                    .pb(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::palette(cx).text_muted)
                    .child("Basic blocks"),
            )
            .children(
                self.slash_menu_items()
                    .into_iter()
                    .enumerate()
                    .map(|(item_index, item)| {
                        div()
                            .id(("slash-item", item_index))
                            .mx(px(4.))
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .flex()
                            .justify_between()
                            .cursor(CursorStyle::PointingHand)
                            .when(item_index == highlighted_item, |item| {
                                item.bg(theme::palette(cx).hover)
                            })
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
                    }),
            )
    }
}

/// Parts of a block's drawn text that change how it is drawn, besides its
/// styles.
#[derive(Default)]
struct TextHighlights<'rooms> {
    /// The selection.
    selected: Option<Range<usize>>,
    /// The text being composed by the IME.
    marked: Option<Range<usize>>,
    /// The rooms of the equations drawn as formulas: blank, the formulas
    /// are painted over them (see `equation_render`).
    equation_rooms: &'rooms [Range<usize>],
    /// Now, and the time a date without one rings: what tells a reminder
    /// still to come from one that has passed.
    reminder_clock: Option<(CalendarDate, TimeOfDay)>,
    /// The whole text is a link (a URL block).
    whole_link: bool,
}

/// The pieces of a block's text that are drawn the same way: cut wherever
/// a style starts or ends (bold, italic… from the block's marks), and where
/// the selection and the text being composed by the IME start and end.
fn text_runs(
    text_length: usize,
    font: Font,
    color: Hsla,
    marks: &[TextMark],
    highlights: TextHighlights,
    struck_through: bool,
    palette: &theme::Palette,
) -> Vec<TextRun> {
    let TextHighlights {
        selected: selected_range,
        marked: marked_range,
        equation_rooms,
        reminder_clock,
        whole_link,
    } = highlights;
    let mut style_changes = vec![0, text_length];
    for range in selected_range.iter().chain(marked_range.iter()) {
        style_changes.extend([range.start.min(text_length), range.end.min(text_length)]);
    }
    for mark in marks {
        style_changes.extend([
            mark.range.start.min(text_length),
            mark.range.end.min(text_length),
        ]);
    }
    style_changes.sort_unstable();
    style_changes.dedup();
    style_changes
        .windows(2)
        .map(|run_bounds| {
            let run_start = run_bounds[0];
            let starts_inside = |range: &Option<Range<usize>>| {
                range
                    .as_ref()
                    .is_some_and(|range| range.contains(&run_start))
            };
            let has_style = |style: TextStyle| {
                marks
                    .iter()
                    .any(|mark| mark.style == style && mark.range.contains(&run_start))
            };
            let is_code = has_style(TextStyle::Code);
            let is_link = whole_link
                || marks
                    .iter()
                    .any(|mark| mark.style.is_link() && mark.range.contains(&run_start));
            let is_mention = marks.iter().any(|mark| {
                mark.style.mentioned_page().is_some() && mark.range.contains(&run_start)
            });
            let is_equation = marks.iter().any(|mark| {
                mark.style.equation_source().is_some() && mark.range.contains(&run_start)
            });
            // The room of an equation drawn as a formula: blank, in the
            // block's font, the formula is painted over it.
            let is_equation_room = equation_rooms.iter().any(|room| room.contains(&run_start));
            let date = marks
                .iter()
                .filter(|mark| mark.range.contains(&run_start))
                .find_map(|mark| mark.style.date());
            let is_date = date.is_some();
            let mut run_font = font.clone();
            if has_style(TextStyle::Bold) {
                // Bold, or heavier if the block already is (a heading).
                run_font.weight = FontWeight(run_font.weight.0.max(FontWeight::BOLD.0));
            }
            if is_mention || is_date {
                run_font.weight = FontWeight(
                    run_font
                        .weight
                        .0
                        .max(theme::medium_weight(&run_font.family).0),
                );
            }
            if has_style(TextStyle::Italic) {
                run_font.style = FontStyle::Italic;
            }
            if is_code || (is_equation && !is_equation_room) {
                run_font.family = theme::CODE_FONT_FAMILY.into();
            }
            let run_color = if is_equation_room {
                gpui::transparent_black()
            } else if is_equation {
                palette.accent
            } else if is_code {
                palette.inline_code
            } else if is_link {
                palette.accent
            } else if is_mention {
                palette.text
            } else if let Some(date) = date {
                // A date with a reminder stands out; once it has rung, red,
                // unless its to-do is ticked (and so struck through).
                match reminder_clock
                    .and_then(|(now, default_time)| Some(date.rings_at(default_time)? <= now))
                {
                    Some(true) if !struck_through => palette.danger,
                    Some(false) => palette.accent,
                    _ => palette.text_muted,
                }
            } else {
                color
            };
            let underlined = !is_equation_room
                && (starts_inside(&marked_range) || has_style(TextStyle::Underline) || is_link);
            let struck = struck_through || has_style(TextStyle::Strikethrough);
            let background = if starts_inside(&selected_range) {
                Some(palette.selection)
            } else if is_equation && !is_equation_room {
                Some(palette.code_background)
            } else {
                is_code.then_some(palette.code_background)
            };
            TextRun {
                len: run_bounds[1] - run_start,
                font: run_font,
                color: run_color,
                background_color: background,
                underline: underlined.then(|| UnderlineStyle {
                    color: Some(run_color),
                    thickness: px(1.),
                    wavy: false,
                }),
                strikethrough: struck.then(|| StrikethroughStyle {
                    color: Some(run_color),
                    thickness: px(1.),
                }),
            }
        })
        .collect()
}

/// Where a block's area starts, under its row's top: the space above the
/// block, kept apart from the block above by a small gap. Its selection
/// highlight and its ⋮⋮ handle both cover this area, down to the row's
/// bottom.
fn block_area_top(kind: BlockKind) -> Pixels {
    theme::metrics(kind)
        .space_above
        .max(px(theme::BLOCK_SELECTION_MIN_GAP))
}

/// The title shown for a document: "Untitled" when it has none.
fn displayed_title(title: &str) -> &str {
    if title.is_empty() { "Untitled" } else { title }
}

/// Grey hint shown in an empty block. Only the title always shows one;
/// other blocks show it only when they hold the cursor.
fn placeholder(kind: BlockKind, has_caret: bool) -> &'static str {
    match kind {
        BlockKind::Title => "Untitled",
        _ if !has_caret => "",
        BlockKind::Paragraph => "Write, or type \"/\" for commands…",
        BlockKind::Heading1 => "Heading 1",
        BlockKind::Heading2 => "Heading 2",
        BlockKind::Heading3 => "Heading 3",
        BlockKind::Heading4 => "Heading 4",
        BlockKind::ToggleHeading1 { .. } => "Toggle heading 1",
        BlockKind::ToggleHeading2 { .. } => "Toggle heading 2",
        BlockKind::ToggleHeading3 { .. } => "Toggle heading 3",
        BlockKind::ToggleHeading4 { .. } => "Toggle heading 4",
        BlockKind::Bulleted | BlockKind::Numbered => "List",
        BlockKind::Todo { .. } => "To-do",
        BlockKind::Toggle { .. } => "Toggle",
        BlockKind::Quote => "Quote",
        BlockKind::Callout => "Type something…",
        BlockKind::Url => "Paste or type a web address…",
        BlockKind::Code => "Code",
        BlockKind::Divider
        | BlockKind::Page { .. }
        | BlockKind::DatabaseView { .. }
        | BlockKind::Table
        | BlockKind::Image { .. }
        | BlockKind::LinkedImage { .. }
        | BlockKind::File { .. }
        | BlockKind::WhiteboardEmbed { .. } => "",
        BlockKind::Equation => r"LaTeX, like \frac{a}{b}",
    }
}

// --- IME (system text input) -----------------------------------------------
//
// The operating system doesn't send "the user typed é". It asks the focused
// editor questions ("what text is around the cursor?", "where on screen is
// this character?") and gives orders ("replace this range", "mark this text
// as being composed"). This is how accents, emoji and Japanese input work.
// All ranges in these exchanges are in UTF-16 units.

impl Editor {
    /// Converts a UTF-8 byte offset in the cursor's block to UTF-16 units.
    fn offset_to_utf16(&self, offset: usize) -> usize {
        let text = self.caret_block_text();
        text[..offset.min(text.len())].encode_utf16().count()
    }

    /// Converts a UTF-16 offset in the cursor's block to a UTF-8 byte offset.
    fn utf16_to_offset(&self, utf16_offset: usize) -> usize {
        let mut utf16_count = 0;
        for (byte_offset, character) in self.caret_block_text().char_indices() {
            if utf16_count >= utf16_offset {
                return byte_offset;
            }
            utf16_count += character.len_utf16();
        }
        self.caret_block_text().len()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, utf16_range: &Range<usize>) -> Range<usize> {
        self.utf16_to_offset(utf16_range.start)..self.utf16_to_offset(utf16_range.end)
    }
}

impl EntityInputHandler for Editor {
    /// No text goes in while a screen covers the page, unless the screen
    /// has a field (the shortcuts' search): keys then only reach that
    /// screen.
    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.screen_covers_the_page() || self.typing_goes_to_field()
    }

    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        if self.typing_goes_to_field() {
            let range = self.field_range_from_utf16(&range_utf16);
            actual_range.replace(self.field_range_to_utf16(&range));
            return Some(self.field_text()[range].to_string());
        }
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.caret_block_text()[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        if self.typing_goes_to_field() {
            let (range, reversed) = self.field_selection_utf16();
            return Some(UTF16Selection { range, reversed });
        }
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range()),
            reversed: self.pane.caret.offset < self.pane.selection_anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        if self.typing_goes_to_field() {
            return self.field_marked_range_utf16();
        }
        self.pane
            .marked_range
            .as_ref()
            .map(|marked_range| self.range_to_utf16(marked_range))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.field_unmark();
        self.pane.marked_range = None;
    }

    /// Called for every normal keystroke and for paste: replaces a range (or
    /// the selection) with `new_text`. Also where Markdown shortcuts and the
    /// `/` menu are triggered.
    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.typing_goes_to_field() {
            let range = range_utf16.map(|utf16_range| self.field_range_from_utf16(&utf16_range));
            return self.field_replace_text(range, new_text, false, cx);
        }
        if self.screen_covers_the_page() {
            return;
        }
        // Typing does nothing while blocks are selected, while a
        // confirmation waits, on a whiteboard (outside its title), or in a
        // read-only workspace.
        if self.pane.block_selection.is_some()
            || self.confirmation.is_some()
            || self.shows_whiteboard()
            || self.on_new_tab
            || self.is_read_only()
        {
            return;
        }
        self.start_undo_step(EditKind::Typing);
        self.insert_text(range_utf16, new_text, cx);
    }

    /// Called while the IME is composing: the text is inserted but stays
    /// "marked" (underlined) until confirmed or replaced.
    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.typing_goes_to_field() {
            let range = range_utf16.map(|utf16_range| self.field_range_from_utf16(&utf16_range));
            return self.field_replace_text(range, new_text, true, cx);
        }
        if self.pane.block_selection.is_some()
            || self.shows_whiteboard()
            || self.on_new_tab
            || self.is_read_only()
        {
            return;
        }
        if !self.page().blocks[self.pane.caret.block].kind.has_text() {
            return;
        }
        self.start_undo_step(EditKind::Typing);
        let range = range_utf16
            .map(|utf16_range| self.range_from_utf16(&utf16_range))
            .or(self.pane.marked_range.clone())
            .unwrap_or(self.selected_range());
        let caret_block = self.pane.caret.block;
        self.edit_page(|page| page.replace_text(caret_block, range.clone(), new_text));
        self.pane.marked_range =
            (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());

        // The selection suggested by the IME is relative to the composed text.
        let selected_in_composition = new_selected_range_utf16
            .map(|selected_utf16| {
                let composed_utf16: Vec<u16> = new_text.encode_utf16().collect();
                let utf16_to_bytes = |utf16_units: usize| {
                    let prefix = &composed_utf16[..utf16_units.min(composed_utf16.len())];
                    String::from_utf16_lossy(prefix).len()
                };
                range.start + utf16_to_bytes(selected_utf16.start)
                    ..range.start + utf16_to_bytes(selected_utf16.end)
            })
            .unwrap_or(range.start + new_text.len()..range.start + new_text.len());
        self.pane.selection_anchor = selected_in_composition.start;
        self.pane.caret.offset = selected_in_composition.end;
        cx.notify();
    }

    /// Screen rectangle of a text range, used to place the IME candidate
    /// window right under the text being composed.
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // The IME window then appears at its default place.
        if self.typing_goes_to_field() {
            return None;
        }
        let layout = self.block_layout(self.pane.caret.block)?;
        let range = self.range_from_utf16(&range_utf16);
        let start = self.position_of_offset(self.pane.caret.block, range.start)?;
        let end = self
            .position_of_offset(self.pane.caret.block, range.end)
            .unwrap_or(start);
        Some(Bounds::from_corners(
            start,
            point(end.x.max(start.x), start.y + layout.line_height()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        if self.typing_goes_to_field() {
            return None;
        }
        let offset = self.offset_at_position(self.pane.caret.block, position);
        Some(self.offset_to_utf16(offset))
    }
}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Builds the whole window content on every frame.
impl Editor {
    /// A listener for a page's key (typing, arrows, Enter, styles…): it
    /// does nothing while a whiteboard is shown, unless a field or the
    /// sidebar's tree has the keyboard (see [`Editor::keys_go_to_page`]).
    /// Gets the pane in place ready to be drawn: forgets where its rows,
    /// cards and cover were, brings its block list up to date with its
    /// page, moves its caret and flash, and resets what its blocks record
    /// while they are drawn.
    pub(super) fn prepare_pane_for_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_last_frame_bounds();
        self.pane.page_viewport = self.pane.block_list.viewport_bounds();
        self.pane.page_scroll_top = self.pane.block_list.logical_scroll_top();
        self.sync_block_list();
        self.prepare_caret_reveal();
        self.advance_placed_block_reveal(window);
        self.advance_block_flash(window);
        self.reset_block_layouts();
        self.pane.caret_look = self.advance_caret_motion(Instant::now(), window, cx);
    }

    /// Forgets where the pane in place drew its rows, board cards and
    /// cover: drawing records them again.
    fn forget_last_frame_bounds(&mut self) {
        self.pane.table_row_bounds.borrow_mut().clear();
        self.pane.column_drag_bounds.borrow_mut().clear();
        self.pane.option_drag_bounds.borrow_mut().clear();
        self.pane.board_bounds.borrow_mut().clear();
        self.pane.cover_image_bounds.set(None);
        self.pane.cover_frame_bounds.set(None);
    }

    /// Empties what the blocks of the pane in place record while they are
    /// drawn (their text layouts, their page links' smudges), and works
    /// out which blocks are hidden and which are selected.
    fn reset_block_layouts(&mut self) {
        let block_count = self.page().blocks.len();
        *self.pane.block_layouts.borrow_mut() = vec![None; block_count];
        self.pane.page_link_smudges.borrow_mut().clear();
        self.pane.hidden_blocks = self.page().hidden_blocks();
        self.pane.selected_blocks = self.selected_group().unwrap_or(0..0);
    }

    /// A listener for a key that acts on a whiteboard's selection
    /// (`on_board`, which returns `false` when there is nothing for it to
    /// do there), and on the page otherwise.
    fn board_or_page_action<A: Action>(
        cx: &mut Context<Self>,
        on_board: impl Fn(&mut Self, &mut Context<Self>) -> bool + 'static,
        on_page: impl Fn(&mut Self, &A, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |editor, action: &A, window, cx| {
            if !on_board(editor, cx) && editor.keys_go_to_page() {
                on_page(editor, action, window, cx);
            }
        })
    }

    fn page_action<A: Action>(
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &A, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |editor, action: &A, window, cx| {
            if editor.keys_go_to_page() {
                handler(editor, action, window, cx);
            }
        })
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_tablet_mode(window, cx);
        if let Some((measured, started)) = self.pending_timing.take() {
            window.on_next_frame(move |_, _| perf::report(measured, started.elapsed()));
        }
        self.today = CalendarDate::today();
        self.frame_number += 1;
        self.follow_window_activation(window, cx);
        self.refresh_icon_picker();
        self.sidebar_row_bounds.borrow_mut().clear();
        self.favourite_row_bounds.borrow_mut().clear();
        self.favourites_section_bounds.set(None);
        // First: the side panel's pane may leave once its motion ends.
        if self.advance_panel_motion(Instant::now(), cx) {
            window.request_animation_frame();
        }
        self.keep_panel_valid(cx);
        // The page is drawn with its pane in place; the side panel then
        // draws itself with its own (see `side_panel`).
        self.put_in_place(false);
        self.keep_open_documents_valid(cx);
        self.advance_preview_growth(window, cx);
        let wanted = self.tab_bar_is_wanted();
        if self.tab_bar_motion.advance(wanted, Instant::now()) {
            window.request_animation_frame();
        }
        if cx.reduce_motion() {
            self.tab_bar_motion.settle();
        }
        self.advance_field_caret(Instant::now(), window, cx);
        let showing_whiteboard = self.shows_whiteboard();
        if showing_whiteboard {
            self.prepare_whiteboard_for_frame(cx);
            self.fit_typed_board_text(cx);
            self.advance_whiteboard_glide(window, cx);
            self.finish_preview_growth();
            self.advance_board_marks(window, cx);
            self.forget_last_frame_bounds();
            self.reset_block_layouts();
        } else if self.on_new_tab {
            self.forget_last_frame_bounds();
            self.reset_block_layouts();
        } else {
            self.prepare_pane_for_frame(window, cx);
            self.advance_card_lifts(window);
        }
        self.schedule_save(cx);
        self.run_scroll_test(window);
        self.release_forgotten_images(window);
        if let Some(test) = &self.typing_test
            && let Some(typed_at) = test.borrow_mut().waiting_key.take()
        {
            let test = test.clone();
            window.on_next_frame(move |_, _| {
                test.borrow_mut()
                    .key_to_frame_times
                    .push(typed_at.elapsed());
            });
        }
        let window_corners = window_frame::corner_radii(window);
        let frame_time = Instant::now();
        let sidebar_is_in_use = self.settings_panel.is_some()
            || self.trash_panel_open
            || self.feedback_menu_open
            || self.atelier_state.menu_open
            || self.page_menu.is_some()
            || self.sync.panel.is_some()
            || self.is_moving_a_page_with_the_palette()
            || self.sidebar_drag_is_over_sidebar();
        self.sidebar_motion.hold_open(sidebar_is_in_use, frame_time);
        self.sidebar_motion.advance(frame_time);
        self.sidebar_folds.advance(frame_time);
        self.sidebar_pills
            .follow(self.sidebar_is_in_pills(), frame_time);
        if cx.reduce_motion() {
            self.sidebar_pills.settle();
        }
        if self.sidebar_pills.is_moving(frame_time) {
            window.request_animation_frame();
        }
        let sidebar_is_fading = self.sidebar_hover_trail.advance(frame_time);
        let page_links_are_fading = self.page_link_hover_trail.advance(frame_time);
        let menu_buttons_are_fading = self.menu_hover_trail.advance(frame_time);
        if sidebar_is_fading || page_links_are_fading || menu_buttons_are_fading {
            window.request_animation_frame();
        }
        let sidebar_layout = self.sidebar_motion.layout();
        // Where the free part of a board starts, right of a pinned sidebar
        // (the window's edge otherwise): its title, path and toolbar go
        // there.
        let board_left = sidebar_layout.page_left - theme::PAGE_INSET;
        // The traffic-light buttons only exist on macOS; gpui exposes this
        // setter only there.
        // On whole points: between two, AppKit resamples the buttons' image,
        // which blurs them and makes them look squashed. The springs stop a
        // hair away from their target (12.0003), so this matters at rest too.
        #[cfg(target_os = "macos")]
        {
            let (buttons_x, buttons_y) = sidebar_layout.window_buttons;
            let whole_points = (buttons_x.round(), buttons_y.round());
            if self.window_buttons_position != Some(whole_points) {
                window.set_traffic_light_position(point(px(whole_points.0), px(whole_points.1)));
                self.window_buttons_position = Some(whole_points);
            }
        }
        if self.sidebar_motion.is_animating() || self.sidebar_folds.is_animating() {
            window.request_animation_frame();
        }
        let side_panel = self.render_side_panel(window, cx);
        let (page_panel, board_panel) = if showing_whiteboard {
            (None, side_panel)
        } else {
            (side_panel, None)
        };
        let board_has_keys = self.board_has_keys();

        let content = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .map(|root| window_frame::round_like_window(root, window_corners))
            .bg(theme::palette(cx).app_background)
            .text_color(theme::palette(cx).text)
            .font_family(theme::UI_FONT_FAMILY)
            // While a screen covers the page, the editor's shortcuts are
            // off (their context is "Editor"): only Escape, below, reaches
            // the screen, and the app-wide ones (Quit) still work.
            .key_context(if self.screen_covers_the_page() {
                "CoveredEditor"
            } else if board_has_keys {
                // A board takes its tools with a letter.
                "Editor Board"
            } else {
                "Editor"
            })
            .track_focus(&self.focus_handle)
            .child(self.render_scroll_axis_watcher(cx))
            .on_scroll(cx.listener(|editor, event, window, cx| {
                // The root hears an event last: everything inside has
                // scrolled by then.
                editor.after_scroll();
                editor.follow_swipe(event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|editor, _, window, cx| {
                    editor.on_navigation_button(NavigationDirection::Back, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|editor, _, window, cx| {
                    editor.on_navigation_button(NavigationDirection::Forward, window, cx);
                }),
            )
            // Space held over a board turns the pointer into a hand.
            .on_key_down(cx.listener(|editor, event: &gpui::KeyDownEvent, _, cx| {
                editor.board_key_down(event, cx);
            }))
            .on_key_up(cx.listener(|editor, event: &gpui::KeyUpEvent, _, cx| {
                editor.board_key_up(event, cx);
            }))
            .when(self.screen_covers_the_page(), |root| {
                root.on_key_down(cx.listener(|editor, event: &gpui::KeyDownEvent, _, cx| {
                    let is_escape = event.keystroke.key == "escape";
                    if is_escape {
                        editor.close_covering_screen(cx);
                    }
                    // The editor's own shortcuts are off under a screen, so
                    // the field's editing keys are read here.
                    if editor.typing_goes_to_field()
                        && let Some(key) = text_field::field_key_of(&event.keystroke)
                    {
                        editor.field_key(key, cx);
                        cx.stop_propagation();
                        return;
                    }
                    // A screen with a field (the shortcuts' search) lets
                    // the typing through to it.
                    if is_escape || !editor.typing_goes_to_field() {
                        cx.stop_propagation();
                    }
                }))
            })
            // Delete and Backspace also reach a whiteboard: they move its
            // selected cards to the Bin.
            .on_action(cx.listener(|editor, action: &Backspace, window, cx| {
                if !editor.trash_selected_cards(cx) && editor.keys_go_to_page() {
                    editor.backspace(action, window, cx);
                }
            }))
            .on_action(cx.listener(|editor, action: &Delete, window, cx| {
                if !editor.trash_selected_cards(cx) && editor.keys_go_to_page() {
                    editor.delete(action, window, cx);
                }
            }))
            .on_action(Self::page_action(cx, Self::delete_word_backward))
            .on_action(Self::page_action(cx, Self::delete_word_forward))
            .on_action(Self::page_action(cx, Self::delete_to_block_start))
            .on_action(Self::board_or_page_action(
                cx,
                |editor, cx| editor.nudge_on_board(-1., 0., false, cx),
                Self::left,
            ))
            .on_action(Self::board_or_page_action(
                cx,
                |editor, cx| editor.nudge_on_board(1., 0., false, cx),
                Self::right,
            ))
            // Up, Down and Enter also reach a whiteboard: they drive its
            // cards' menu when the keyboard opened it.
            .on_action(cx.listener(|editor, action: &Up, window, cx| {
                if !editor.move_card_menu_highlight(false, cx)
                    && !editor.nudge_on_board(0., -1., false, cx)
                    && editor.keys_go_to_page()
                {
                    editor.up(action, window, cx);
                }
            }))
            .on_action(cx.listener(|editor, action: &Down, window, cx| {
                if !editor.move_card_menu_highlight(true, cx)
                    && !editor.nudge_on_board(0., 1., false, cx)
                    && editor.keys_go_to_page()
                {
                    editor.down(action, window, cx);
                }
            }))
            .on_action(Self::board_or_page_action(
                cx,
                |editor, cx| editor.nudge_on_board(-1., 0., true, cx),
                Self::select_left,
            ))
            .on_action(Self::board_or_page_action(
                cx,
                |editor, cx| editor.nudge_on_board(1., 0., true, cx),
                Self::select_right,
            ))
            .on_action(Self::page_action(cx, Self::word_left))
            .on_action(Self::page_action(cx, Self::word_right))
            .on_action(Self::page_action(cx, Self::select_word_left))
            .on_action(Self::page_action(cx, Self::select_word_right))
            .on_action(Self::page_action(cx, Self::block_start))
            .on_action(Self::page_action(cx, Self::block_end))
            .on_action(Self::page_action(cx, Self::select_to_block_start))
            .on_action(Self::page_action(cx, Self::select_to_block_end))
            .on_action(Self::board_or_page_action(
                cx,
                Self::select_all_on_board,
                Self::select_all,
            ))
            .on_action(cx.listener(|editor, action: &Enter, window, cx| {
                if !editor.pick_highlighted_card_menu_line(cx)
                    && !editor.enter_on_board(cx)
                    && editor.keys_go_to_page()
                {
                    editor.enter(action, window, cx);
                }
            }))
            // Escape also reaches a whiteboard: it leaves its cards'
            // selection.
            .on_action(cx.listener(|editor, action: &Escape, window, cx| {
                if editor.keys_go_to_page() || editor.shows_whiteboard() {
                    editor.escape(action, window, cx);
                }
            }))
            .on_action(Self::page_action(cx, Self::insert_line_break))
            .on_action(Self::board_or_page_action(
                cx,
                Self::copy_from_board,
                Self::copy,
            ))
            .on_action(Self::board_or_page_action(
                cx,
                Self::cut_from_board,
                Self::cut,
            ))
            .on_action(Self::board_or_page_action(
                cx,
                Self::paste_on_board,
                Self::paste,
            ))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(Self::page_action(cx, Self::toggle_todo))
            .on_action(Self::page_action(cx, Self::indent))
            .on_action(Self::page_action(cx, Self::outdent))
            .on_action(Self::board_or_page_action(
                cx,
                |editor, cx| editor.nudge_on_board(0., -1., true, cx),
                |editor, _: &SelectBlockUp, _, cx| {
                    if !editor.has_focused_field() {
                        editor.extend_block_selection(false, cx);
                    }
                },
            ))
            .on_action(Self::board_or_page_action(
                cx,
                |editor, cx| editor.nudge_on_board(0., 1., true, cx),
                |editor, _: &SelectBlockDown, _, cx| {
                    if !editor.has_focused_field() {
                        editor.extend_block_selection(true, cx);
                    }
                },
            ))
            .on_action(Self::board_or_page_action(
                cx,
                Self::duplicate_on_board,
                |editor, _: &DuplicateBlocks, _, cx| {
                    if !editor.has_focused_field() {
                        editor.close_block_menu(cx);
                    }
                    if !editor.duplicate_sidebar_page(cx) && !editor.duplicate_selected_rows(cx) {
                        editor.duplicate_blocks(cx);
                    }
                },
            ))
            // Reaches a whiteboard too: there it opens the cards' menu.
            .on_action(cx.listener(|editor, _: &OpenBlockMenu, _, cx| {
                editor.toggle_block_menu_from_keyboard(cx);
            }))
            .on_action(Self::page_action(cx, |editor, _: &ToggleBold, _, cx| {
                editor.toggle_text_style(TextStyle::Bold, cx);
            }))
            .on_action(Self::page_action(cx, |editor, _: &ToggleItalic, _, cx| {
                editor.toggle_text_style(TextStyle::Italic, cx);
            }))
            .on_action(Self::page_action(
                cx,
                |editor, _: &ToggleUnderline, _, cx| {
                    editor.toggle_text_style(TextStyle::Underline, cx);
                },
            ))
            // With text selected, it strikes it; otherwise it hides or
            // shows the tab bar.
            .on_action(cx.listener(|editor, _: &ToggleStrikethrough, _, cx| {
                let has_selection = editor.keys_go_to_page()
                    && (!editor.selected_range().is_empty()
                        || editor.pane.block_selection.is_some());
                if has_selection {
                    editor.toggle_text_style(TextStyle::Strikethrough, cx);
                } else {
                    editor.tab_bar_hidden = !editor.tab_bar_hidden;
                    cx.notify();
                }
            }))
            .map(|root| Self::with_board_tool_actions(root, cx))
            .on_action(cx.listener(|editor, _: &NewTab, _, cx| editor.open_new_tab(cx)))
            .on_action(cx.listener(|editor, _: &NewPage, _, cx| {
                editor.create_top_level_page(cx);
            }))
            .on_action(cx.listener(|editor, _: &NewDatabase, _, cx| {
                editor.create_top_level_database(cx);
            }))
            .on_action(cx.listener(|editor, _: &NewWhiteboard, _, cx| {
                editor.create_top_level_whiteboard(cx);
            }))
            .capture_any_mouse_down(cx.listener(|editor, event: &gpui::MouseDownEvent, _, cx| {
                editor.press_wants_new_tab = event.modifiers.secondary(cx);
            }))
            .on_action(cx.listener(|editor, _: &CloseTab, _, cx| {
                editor.close_tab(editor.tabs.active_index(), cx);
            }))
            .on_action(cx.listener(|editor, _: &ReopenTab, _, cx| editor.reopen_tab(cx)))
            .on_action(cx.listener(|editor, _: &NextTab, _, cx| editor.cycle_tabs(true, cx)))
            .on_action(cx.listener(|editor, _: &PreviousTab, _, cx| editor.cycle_tabs(false, cx)))
            .on_action(cx.listener(|editor, _: &SelectTab1, _, cx| editor.select_tab(0, cx)))
            .on_action(cx.listener(|editor, _: &SelectTab2, _, cx| editor.select_tab(1, cx)))
            .on_action(cx.listener(|editor, _: &SelectTab3, _, cx| editor.select_tab(2, cx)))
            .on_action(cx.listener(|editor, _: &SelectTab4, _, cx| editor.select_tab(3, cx)))
            .on_action(cx.listener(|editor, _: &SelectTab5, _, cx| editor.select_tab(4, cx)))
            .on_action(cx.listener(|editor, _: &SelectTab6, _, cx| editor.select_tab(5, cx)))
            .on_action(cx.listener(|editor, _: &SelectTab7, _, cx| editor.select_tab(6, cx)))
            .on_action(cx.listener(|editor, _: &SelectTab8, _, cx| editor.select_tab(7, cx)))
            .on_action(cx.listener(|editor, _: &SelectLastTab, _, cx| {
                editor.select_tab(editor.tabs.count() - 1, cx);
            }))
            .on_action(Self::page_action(
                cx,
                |editor, _: &ToggleInlineCode, _, cx| {
                    editor.toggle_text_style(TextStyle::Code, cx);
                },
            ))
            .on_action(cx.listener(|editor, _: &ShowKeyboardShortcuts, _, cx| {
                editor.open_shortcuts_list(cx);
            }))
            .on_action(cx.listener(|editor, _: &ReportBug, _, cx| {
                editor.open_feedback(feedback::FeedbackKind::Bug, cx);
            }))
            .on_action(cx.listener(|editor, _: &SuggestIdea, _, cx| {
                editor.open_feedback(feedback::FeedbackKind::Idea, cx);
            }))
            .on_action(cx.listener(|editor, _: &ToggleSettings, _, cx| {
                editor.toggle_settings(cx);
            }))
            .on_action(cx.listener(|editor, _: &OpenPageHistory, _, cx| {
                editor.open_page_history(cx);
            }))
            .on_action(cx.listener(|editor, _: &ToggleSidebar, _, cx| {
                editor.sidebar_motion.toggle_pinned();
                cx.notify();
            }))
            .on_action(Self::page_action(
                cx,
                |editor, _: &ToggleEquation, _, cx| {
                    editor.toggle_equation(cx);
                },
            ))
            .on_action(cx.listener(|editor, _: &EditLink, _, cx| {
                if editor.keys_go_to_page() {
                    editor.edit_link_or_search(cx);
                } else {
                    editor.open_page_palette(page_palette::PalettePurpose::Search, None, cx);
                }
            }))
            // On a board: in front of everything, and behind.
            .on_action(Self::board_or_page_action(
                cx,
                |editor, cx| editor.reorder_on_board(LayerMove::ToFront, cx),
                |editor, _: &MoveBlocksUp, _, cx| editor.move_blocks_vertically(false, cx),
            ))
            .on_action(Self::board_or_page_action(
                cx,
                |editor, cx| editor.reorder_on_board(LayerMove::ToBack, cx),
                |editor, _: &MoveBlocksDown, _, cx| {
                    editor.move_blocks_vertically(true, cx);
                },
            ))
            .on_action(Self::page_action(cx, Self::show_character_palette))
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(|editor, _: &OpenInFullPage, _, cx| {
                // On the "New tab" page, the same keys open its search.
                if editor.on_new_tab {
                    return editor.open_page_palette(
                        page_palette::PalettePurpose::Search,
                        None,
                        cx,
                    );
                }
                editor.open_panel_in_full_page(cx);
            }))
            .on_action(cx.listener(Self::go_forward))
            .on_action(Self::page_action(cx, |editor, _: &TurnIntoText, _, cx| {
                editor.turn_into(BlockKind::Paragraph, cx)
            }))
            .on_action(Self::page_action(
                cx,
                |editor, _: &TurnIntoHeading1, _, cx| editor.turn_into(BlockKind::Heading1, cx),
            ))
            .on_action(Self::page_action(
                cx,
                |editor, _: &TurnIntoHeading2, _, cx| editor.turn_into(BlockKind::Heading2, cx),
            ))
            .on_action(Self::page_action(
                cx,
                |editor, _: &TurnIntoHeading3, _, cx| editor.turn_into(BlockKind::Heading3, cx),
            ))
            .on_action(Self::page_action(cx, |editor, _: &TurnIntoTodo, _, cx| {
                editor.turn_into(BlockKind::Todo { checked: false }, cx)
            }))
            .on_action(Self::page_action(
                cx,
                |editor, _: &TurnIntoBulleted, _, cx| editor.turn_into(BlockKind::Bulleted, cx),
            ))
            .on_action(Self::page_action(
                cx,
                |editor, _: &TurnIntoNumbered, _, cx| editor.turn_into(BlockKind::Numbered, cx),
            ))
            .on_action(Self::page_action(
                cx,
                |editor, _: &TurnIntoToggle, _, cx| {
                    editor.turn_into(BlockKind::Toggle { open: true }, cx)
                },
            ))
            // Before whatever is under the mouse handles the press.
            .capture_any_mouse_down(cx.listener(|editor, event: &MouseDownEvent, _, _| {
                editor.press_position = event.position;
            }))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_modifiers_changed(cx.listener(|editor, event: &ModifiersChangedEvent, _, cx| {
                editor.set_shift_held(event.modifiers.shift, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .child(if showing_whiteboard {
                // No dot of its own: the board draws its dots everywhere,
                // under the sidebar too, following its zoom.
                material::app_background(-theme::PAGE_CORNER_RADIUS - theme::DOT_ORIGIN, 0.)
            } else {
                material::app_background(sidebar_layout.page_left, self.page_top())
            })
            .children(showing_whiteboard.then(|| {
                // The board fills the window: a pinned sidebar lies over
                // it.
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(self.render_whiteboard(board_left, cx))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(board_left))
                            .right_0()
                            .flex()
                            .flex_col()
                            // Under the tab bar, when it has its room.
                            .pt(px(self.tab_bar_room()))
                            .children(self.render_board_top_bar(window, cx))
                            .children(self.render_read_only_banner(cx))
                            .children(self.render_notice(cx))
                            .children(self.render_trash_bar(cx)),
                    )
                    // The board's fields receive typed text.
                    .when(!self.draws_unfocused_pane(), |board| {
                        board.child(self.render_input_fallback(cx))
                    })
                    // A press on the board gives it the keyboard back from
                    // the side panel, before anything inside handles it.
                    .capture_any_mouse_down(cx.listener(|editor, _, _, cx| {
                        editor.focus_pane(false, cx);
                    }))
            }))
            // The side panel opens over a board where it would over a page.
            // It floats there, so nothing clips its shadow; a centred one
            // is centred in all the room beside the sidebar.
            .children(showing_whiteboard.then(|| {
                let page_area_bounds = self.page_area_bounds.clone();
                let margin = if self.panel_centred && self.parked_pane.is_some() {
                    0.
                } else {
                    theme::FLOATING_SIDEBAR_INSET
                };
                div()
                    .absolute()
                    .left(px(board_left))
                    .top(px(self.tab_bar_room() + margin))
                    .right(px(margin))
                    .bottom(px(margin))
                    .child(
                        canvas(
                            move |bounds, _, _| page_area_bounds.set(bounds),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .children(board_panel)
            }))
            // The strip above the page and the pinned sidebar moves the
            // window. Not over a board: the board reaches the window's top
            // edge, and its own top bar moves the window there.
            .children((!showing_whiteboard).then(|| {
                window_frame::drag_area("top-edge-drag-area", window, cx)
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(theme::PAGE_INSET))
            }))
            .children((!showing_whiteboard).then(|| {
                div()
                    .absolute()
                    .left(px(sidebar_layout.page_left))
                    .top(px(self.page_top()))
                    .right(px(theme::PAGE_INSET))
                    .bottom(px(theme::PAGE_INSET))
                    .rounded(px(theme::PAGE_CORNER_RADIUS))
                    .overflow_hidden()
                    .bg(theme::palette(cx).page)
                    .border_1()
                    .border_color(theme::palette(cx).stroke)
                    .flex()
                    .flex_col()
                    // A press on the page gives it the keyboard back from
                    // the side panel, before anything inside handles it.
                    .capture_any_mouse_down(cx.listener(|editor, _, _, cx| {
                        editor.focus_pane(false, cx);
                    }))
                    .map(|card| {
                        if self.on_new_tab {
                            return card
                                .child(self.render_new_tab_page(window, cx))
                                // The search's field receives typed text.
                                .child(self.render_input_fallback(cx));
                        }
                        card.child(self.render_top_bar(window, cx))
                            .children(self.render_read_only_banner(cx))
                            .children(self.render_notice(cx))
                            .children(self.render_trash_bar(cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .relative()
                                    // After ⌘O, the page's content appears while
                                    // the side panel grows into the page.
                                    .opacity(self.panel_motion.page_content_opacity())
                                    .on_scroll(cx.listener(Self::scroll_table_sideways))
                                    // Files dropped anywhere on the page
                                    // (margins and the room below the last
                                    // block included) go where the drop line
                                    // is; on the title's area or the cover,
                                    // an image becomes the cover instead.
                                    .when(self.takes_dropped_files(), |page_area| {
                                        page_area
                                            .on_drag_move(cx.listener(
                                                |editor,
                                                 event: &gpui::DragMoveEvent<
                                                    gpui::ExternalPaths,
                                                >,
                                                 _,
                                                 cx| {
                                                    let inside = event
                                                        .bounds
                                                        .contains(&event.event.position);
                                                    let paths = event.drag(cx).clone();
                                                    editor.follow_file_drag(
                                                        inside.then_some(event.event.position),
                                                        &paths,
                                                        cx,
                                                    );
                                                },
                                            ))
                                            .on_drop(cx.listener(
                                                |editor, paths: &gpui::ExternalPaths, _, cx| {
                                                    editor.drop_files_at_line(paths, cx);
                                                },
                                            ))
                                    })
                                    .child(
                                        list(
                                            self.pane.block_list.clone(),
                                            cx.processor(|editor, item_index, window, cx| {
                                                editor.with_pane(false, |editor| {
                                                    editor.render_list_item(item_index, window, cx)
                                                })
                                            }),
                                        )
                                        .size_full(),
                                    )
                                    .when(!self.draws_unfocused_pane(), |blocks| {
                                        blocks.child(self.render_input_fallback(cx))
                                    }),
                            )
                            .children(self.render_database_drop_outline(cx))
                            .children(page_panel)
                    })
                    .child({
                        // Measures the page's area, for the page a side
                        // panel grows over (see `side_panel`).
                        let page_area_bounds = self.page_area_bounds.clone();
                        canvas(
                            move |bounds, _, _| page_area_bounds.set(bounds),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full()
                    })
            }));
        // The floating menus belong to the pane with the keyboard.
        self.put_in_place(self.panel_has_focus);
        let content = content
            .child(self.render_tab_bar_reveal(sidebar_layout.page_left, cx))
            .children(self.render_tab_bar(sidebar_layout.page_left, window, cx))
            .child(self.render_sidebar(window, cx))
            .children(self.render_board_drag_cursor())
            .children(self.render_tab_drag_cursor())
            .children(self.render_panel_resize_cursor())
            .children(self.render_preview_resize_cursor())
            .children(self.render_media_resize_cursor())
            .children(self.render_swipe_arrow(window, cx))
            .children(self.render_marquee(cx))
            .children(self.render_block_menu(window, cx))
            .children(self.render_preview_growth(cx))
            .children(self.render_preview_menu(cx))
            .children(self.render_media_menu(cx))
            .children(self.render_link_card(cx))
            .children(self.render_page_menu(cx))
            .children(self.render_sync_panel(cx))
            .children(self.render_row_menu(cx))
            .children(self.render_table_menu(cx))
            .children(self.render_card_menu(cx))
            .children(self.render_page_palette(window, cx))
            .children(self.render_page_history(cx))
            .children(self.render_text_menu(window, cx))
            .children(self.render_link_editor(cx))
            .children(self.render_image_link_editor(cx))
            .children(self.render_equation_editor(cx))
            .children(self.render_date_editor(cx))
            .children(self.render_toast(window.viewport_size(), cx))
            .children(self.render_transfer_status(window.viewport_size(), cx))
            .children(self.render_icon_picker(cx))
            .children(self.render_cover_picker(cx))
            .children(self.render_document_drag_label(cx))
            .children(self.render_row_drag_label(cx))
            .children(self.render_card_drag_label(cx))
            .children(self.render_settings_screen(cx))
            .children(self.render_export_dialog(cx))
            .children(self.render_import_dialog(cx))
            .children(self.render_shortcuts_list(cx))
            .children(self.render_notification_card(cx))
            .children(self.render_confirmation(window_corners, cx))
            .children(self.render_pairing_request(window_corners, cx));
        window_frame::frame(content, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret};
    use gpui::{ClipboardItem, TestAppContext};

    use crate::editor::test_support::{open_editor, outline};

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "one two three", 0),
    ];

    /// The word key is Option on macOS and Ctrl elsewhere.
    const WORD_KEY: &str = if cfg!(target_os = "macos") {
        "alt"
    } else {
        "ctrl"
    };

    #[gpui::test]
    fn on_azerty_the_digit_keys_turn_blocks_into_headings(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 3));
        cx.update(|_, cx| {
            cx.clear_key_bindings();
            let layout = crate::commands::french_azerty(cx.platform_info().os);
            crate::commands::bind_keys_for(&layout, cx);
        });
        let second_block_kind = |editor: &gpui::Entity<super::Editor>,
                                 cx: &mut gpui::VisualTestContext| {
            editor.read_with(cx, |editor, _| editor.page().blocks[1].kind)
        };
        // The key labelled "1" types "&" on AZERTY.
        cx.simulate_keystrokes("secondary-alt-&");
        assert_eq!(second_block_kind(&editor, cx), BlockKind::Heading1);
        cx.simulate_keystrokes("secondary-alt-0");
        assert_eq!(second_block_kind(&editor, cx), BlockKind::Heading1);
    }

    #[gpui::test]
    fn shift_enter_starts_a_new_line_in_the_same_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 3));
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("x");
        assert_eq!(
            outline(&editor, cx),
            [("T".to_string(), 0), ("one\nx two three".to_string(), 0)]
        );
        // The typing, then the line break: two undo steps.
        cx.simulate_keystrokes("secondary-z secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "one two three", "undo");
        });
    }

    #[gpui::test]
    fn shift_enter_in_the_title_does_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 1));
        cx.simulate_keystrokes("shift-enter");
        assert_eq!(
            outline(&editor, cx),
            [("T".to_string(), 0), ("one two three".to_string(), 0)]
        );
    }

    #[gpui::test]
    fn the_word_key_with_arrows_moves_by_word(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 5));
        cx.simulate_keystrokes(&format!("{WORD_KEY}-right"));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 7), "end of \"two\"");
        });
        cx.simulate_keystrokes(&format!("{WORD_KEY}-left {WORD_KEY}-left"));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 0), "start of \"one\"");
        });
    }

    #[gpui::test]
    fn home_and_end_go_to_the_start_and_end_of_the_block(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 5));
        cx.simulate_keystrokes("end");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 13));
        });
        cx.simulate_keystrokes("shift-home");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 0));
            assert_eq!(editor.selected_range(), 0..13);
        });
    }

    #[gpui::test]
    fn the_sidebar_shortcut_hides_and_pins_the_sidebar(cx: &mut TestAppContext) {
        use super::sidebar_motion::SidebarMode;
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let mode = |editor: &gpui::Entity<super::Editor>, cx: &mut gpui::VisualTestContext| {
            editor.read_with(cx, |editor, _| editor.sidebar_motion.mode())
        };
        assert_eq!(mode(&editor, cx), SidebarMode::Pinned);
        cx.simulate_keystrokes("secondary-s");
        assert_eq!(mode(&editor, cx), SidebarMode::Hidden);
        cx.simulate_keystrokes("secondary-\\");
        assert_eq!(mode(&editor, cx), SidebarMode::Pinned);
    }

    // --- Drawing styles ---------------------------------------------------------

    #[test]
    fn a_reminded_date_stands_out_and_turns_red_once_rung() {
        use atelier_core::{CalendarDate, Reminder, TextDate, TextMark, TextStyle, TimeOfDay};

        let christmas = CalendarDate::new(2026, 12, 25).unwrap();
        let date = TextDate {
            reminder: Some(Reminder::AtTime),
            ..christmas.into()
        };
        let marks = [TextMark::new(0..3, TextStyle::Date { date })];
        let palette = crate::theme::Palette::default();
        let colour = |now: CalendarDate, ticked: bool| {
            let highlights = super::TextHighlights {
                reminder_clock: Some((now, TimeOfDay::new(8, 0).unwrap())),
                ..Default::default()
            };
            let font = gpui::font("Inter");
            super::text_runs(3, font, palette.text, &marks, highlights, ticked, &palette)[0].color
        };
        let before = christmas.add_days(-1).unwrap();
        let after = christmas.add_days(1).unwrap();
        assert_eq!(colour(before, false), palette.accent);
        assert_eq!(colour(after, false), palette.danger);
        assert_eq!(colour(after, true), palette.text_muted);
    }

    #[test]
    fn styled_text_is_cut_into_runs_drawn_with_their_style() {
        use atelier_core::{TextMark, TextStyle};
        // "bold code": bold on 0..4, code on 5..9.
        let marks = [
            TextMark::new(0..4, TextStyle::Bold),
            TextMark::new(5..9, TextStyle::Code),
        ];
        let runs = super::text_runs(
            9,
            gpui::font("Inter"),
            crate::theme::Palette::default().text,
            &marks,
            super::TextHighlights::default(),
            false,
            &crate::theme::Palette::default(),
        );
        let lengths: Vec<usize> = runs.iter().map(|run| run.len).collect();
        assert_eq!(lengths, [4, 1, 4]);
        assert_eq!(runs[0].font.weight, gpui::FontWeight::BOLD);
        assert_eq!(runs[1].font.weight, gpui::FontWeight::default());
        assert_eq!(runs[2].font.family.as_ref(), crate::theme::CODE_FONT_FAMILY);
        assert!(
            runs[2].background_color.is_some(),
            "inline code has a background"
        );
    }

    // --- Code blocks ------------------------------------------------------------

    const EMPTY: &[(BlockKind, &str, usize)] =
        &[(BlockKind::Title, "T", 0), (BlockKind::Paragraph, "", 0)];

    fn block_kinds(
        editor: &gpui::Entity<super::Editor>,
        cx: &mut gpui::VisualTestContext,
    ) -> Vec<BlockKind> {
        editor.read_with(cx, |editor, _| {
            editor
                .page()
                .blocks
                .iter()
                .map(|block| block.kind)
                .collect()
        })
    }

    #[gpui::test]
    fn backticks_start_code_where_enter_adds_lines_until_an_empty_one(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, EMPTY, Caret::new(1, 0));
        cx.simulate_input("```");
        assert_eq!(
            block_kinds(&editor, cx),
            [BlockKind::Title, BlockKind::Code]
        );
        cx.simulate_input("let a = 1;");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("run(a);");
        cx.simulate_keystrokes("enter enter");
        assert_eq!(
            outline(&editor, cx),
            [
                ("T".to_string(), 0),
                ("let a = 1;\nrun(a);".to_string(), 0),
                (String::new(), 0)
            ]
        );
        assert_eq!(
            block_kinds(&editor, cx),
            [BlockKind::Title, BlockKind::Code, BlockKind::Paragraph],
            "the second Enter left the code block"
        );
    }

    #[gpui::test]
    fn tab_in_code_types_four_spaces(cx: &mut TestAppContext) {
        let code = &[(BlockKind::Title, "T", 0), (BlockKind::Code, "if a {}", 0)];
        let (editor, cx) = open_editor(cx, code, Caret::new(1, 0));
        cx.simulate_keystrokes("tab");
        assert_eq!(outline(&editor, cx)[1], ("    if a {}".to_string(), 0));
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 4))
        });
    }

    #[test]
    fn the_slash_menu_offers_no_url_block_which_turn_into_still_does() {
        assert!(
            !super::SlashMenuItem::all().contains(&super::SlashMenuItem::Block(BlockKind::Url))
        );
        assert!(super::block_menu::turn_into_kinds().contains(&BlockKind::Url));
    }

    #[gpui::test]
    fn a_slash_in_code_opens_no_menu(cx: &mut TestAppContext) {
        let code = &[(BlockKind::Title, "T", 0), (BlockKind::Code, "", 0)];
        let (editor, cx) = open_editor(cx, code, Caret::new(1, 0));
        cx.simulate_input("/");
        editor.read_with(cx, |editor, _| {
            assert!(editor.slash_menu.is_none());
            assert_eq!(editor.page().blocks[1].text, "/");
        });
    }

    #[gpui::test]
    fn lines_pasted_in_code_stay_lines_of_code(cx: &mut TestAppContext) {
        let code = &[(BlockKind::Title, "T", 0), (BlockKind::Code, "", 0)];
        let (editor, cx) = open_editor(cx, code, Caret::new(1, 0));
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("- a\n- b".into())));
        cx.simulate_keystrokes("secondary-v");
        assert_eq!(
            outline(&editor, cx),
            [("T".to_string(), 0), ("- a\n- b".to_string(), 0)]
        );
    }

    #[gpui::test]
    fn down_goes_through_the_lines_of_code_before_the_next_block(cx: &mut TestAppContext) {
        let code = &[
            (BlockKind::Title, "T", 0),
            (BlockKind::Code, "ab\ncd", 0),
            (BlockKind::Paragraph, "after", 0),
        ];
        let (editor, cx) = open_editor(cx, code, Caret::new(1, 1));
        // Draw once, so the code block has its layout.
        cx.run_until_parked();
        cx.simulate_keystrokes("down");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret.block, 1, "still in the code block");
            assert!(
                editor.pane.caret.offset >= 3,
                "on its second line: {:?}",
                editor.pane.caret
            );
        });
        cx.simulate_keystrokes("down");
        editor.read_with(cx, |editor, _| assert_eq!(editor.pane.caret.block, 2));
    }

    #[gpui::test]
    fn closing_the_last_window_saves_the_last_changes(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("workspace.db");
        let open = || {
            atelier_core::Workspace::open(atelier_core::SqlitePageStore::open(&path).unwrap())
                .unwrap()
        };
        let mut workspace = open();
        let page = workspace.create_page("Trip");
        workspace.save_changes().unwrap();
        // Only the window holds the editor, as in the app.
        let (_, cx) =
            crate::editor::test_support::open_editor_on(cx, workspace, page, Caret::new(0, 4));
        // Typed less than a second before closing: not saved yet.
        cx.simulate_input("s");
        cx.update(|window, _| window.remove_window());
        let app: &mut TestAppContext = cx;
        app.update(|cx| cx.shutdown());
        let mut reopened = open();
        assert_eq!(reopened.open_page(page).unwrap().title(), "Trips");
    }
}
