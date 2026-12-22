//! The page palette: a menu with a search field that lists pages by title.
//! It serves these purposes:
//!
//! - **Search** (Cmd+K, or a click on "Search" in the sidebar): the
//!   omnisearch (see `omnisearch`, ADR 0027) finds documents by title and
//!   content; choosing one opens it. Cmd+K opens the link field instead when text is
//!   selected or the cursor is on a link (see `link_editor`).
//! - **Move to** (the page menu): choosing a page moves the menu's page
//!   inside it, as its last sub-page; "Documents" moves it to the top level.
//!   Only the places the core allows are listed (`Workspace::can_move_page`).
//!   "Move to" in a whiteboard's cards' menu moves every selected card's
//!   document there, side by side (`Workspace::move_pages`).
//! - **Data source** (`/` "Database – Inline", ADR 0023): "New data source"
//!   makes a new database; choosing an existing database goes on to its
//!   views.
//! - **View** (after an existing database was chosen): the block starts
//!   from a copy of the chosen view, or from "New view", a new table.
//! - **Change source** (a view block's menus): choosing a database goes
//!   on to its views; the block then shows that database through a copy
//!   of the chosen view, or a new table, alone
//!   (`Workspace::change_view_block_source`).
//! - **Whiteboard preview** (`/` "Whiteboard preview", ADR 0078): choosing a
//!   whiteboard goes on to its scenes ("Whole whiteboard", or one scene),
//!   unless it has none; the block then shows what was chosen.
//!
//! - **At the end of an arrow** (drawn from an element of a whiteboard and
//!   released over nothing): choosing a kind of element, or a document,
//!   places it there, held by the arrow (see `whiteboard_spawn`).
//!
//! It takes the keyboard like the other fields: typing filters, Up and Down
//! move the highlight, Enter chooses, Escape or a click outside closes. The
//! other purposes look at titles only, through
//! `Workspace::documents_matching`.

use atelier_core::{
    BlockId, BlockKind, DocumentId, DocumentKind, EditKind, ElementId, PagePlace, SceneId, ViewId,
    ViewSource, ViewStart,
};
use gpui::{
    AnyElement, Context, CursorStyle, Div, MouseButton, Pixels, Point, SharedString, Window, div,
    point, prelude::*, px,
};

use super::icon_picker::DisplayedIcon;
use super::menu;
use super::omnisearch::{self, Omnisearch};
use super::text_field::TextField;
use super::whiteboard_spawn::{SHAPES_GROUP, group_of};
use super::whiteboard_tools::BoardTool;
use super::{Editor, displayed_icon, displayed_title};
use crate::commands::{self, COMMANDS};
use crate::theme;

/// Most pages listed at once: typing narrows the list.
pub(super) const PALETTE_LENGTH: usize = 12;

/// The name of the top level in "Move to", as in the sidebar.
const TOP_LEVEL_NAME: &str = "Documents";

/// What choosing a page does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PalettePurpose {
    /// Opens the chosen page.
    Search,
    /// Moves this page into the chosen one.
    MovePage(DocumentId),
    /// Moves the documents of the cards selected on the shown whiteboard
    /// into the chosen one (read from the board, not kept here).
    MoveSelectedCards,
    /// Places a card showing the chosen document on the shown whiteboard,
    /// where the "Link" tool was clicked.
    PlaceBoardLink,
    /// Places the chosen element at the free end of this arrow.
    SpawnAtArrow(ElementId),
    /// Places a card showing the chosen document at the free end of this
    /// arrow: "Link" in the menu above.
    LinkAtArrow(ElementId),
    /// Chooses where a new view block at `block_index` of the open page
    /// takes its data from: a new database, or an existing one.
    DataSource {
        /// Where the block goes in the open page.
        block_index: usize,
    },
    /// Chooses another database for a view block to show.
    ChangeSource {
        /// The page holding the block.
        page: DocumentId,
        /// The view block.
        block: BlockId,
        /// The database it shows now, left out of the list.
        database: DocumentId,
    },
    /// Chooses the view a view block keeps once it shows `database`
    /// instead (after "Change source").
    SourceView {
        /// The page holding the block.
        page: DocumentId,
        /// The view block.
        block: BlockId,
        /// The database it will show.
        database: DocumentId,
    },
    /// Chooses the view a new view block showing `database` starts with.
    View {
        /// Where the block goes in the open page.
        block_index: usize,
        /// The database the block shows.
        database: DocumentId,
    },
    /// Chooses the whiteboard a preview shows (ADR 0078). A board with
    /// scenes goes on to [`PalettePurpose::PreviewScene`].
    PreviewBoard {
        /// The preview this is for.
        target: PreviewTarget,
    },
    /// Chooses what of `whiteboard` a preview frames: all of it, or one of
    /// its scenes.
    PreviewScene {
        /// The preview this is for.
        target: PreviewTarget,
        /// The board chosen.
        whiteboard: DocumentId,
    },
}

/// The whiteboard preview a choice of source is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PreviewTarget {
    /// A new block at this place of the open page.
    New {
        /// Where the block goes.
        block_index: usize,
    },
    /// A block of a page, which changes its source and keeps its frame.
    Existing {
        /// The page holding the block.
        page: DocumentId,
        /// The preview block.
        block: BlockId,
    },
}

/// One line of the palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PaletteChoice {
    /// A page or a database.
    Page(DocumentId),
    /// A new element of a whiteboard, at the end of an arrow.
    Element(BoardTool),
    /// The top level of the sidebar ("Documents"), for "Move to" only.
    TopLevel,
    /// "New data source": a new database, for a view block.
    NewDataSource,
    /// One of the chosen database's views, copied into the view block.
    View(ViewId),
    /// "New view": a new table, for a view block.
    NewView,
    /// Everything on the chosen whiteboard, for a preview.
    WholeBoard,
    /// One scene of the chosen whiteboard, for a preview.
    Scene(SceneId),
    /// A command of the registry, at this index of `commands::COMMANDS`
    /// (the omnisearch's "Commands" filter).
    Command(usize),
}

/// The name of the first line when choosing a data source.
const NEW_DATA_SOURCE_NAME: &str = "New data source";

/// The name of the last line when choosing a view.
const NEW_VIEW_NAME: &str = "New view";

/// The name of the first line when choosing what a preview frames.
const WHOLE_BOARD_NAME: &str = "Whole whiteboard";

/// Whether a fixed line of the palette ("New data source", "New view")
/// matches what is typed: always when nothing is.
fn name_matches(name: &str, query: &str) -> bool {
    name.to_lowercase().contains(&query.to_lowercase())
}

/// The page palette while it is open.
pub(super) struct PagePalette {
    /// What choosing a page does.
    pub(super) purpose: PalettePurpose,
    /// What is typed: the titles are filtered by it.
    pub(super) search_field: TextField,
    /// The highlighted line, chosen by Enter.
    pub(super) highlighted_choice: usize,
    /// Where it opens in the window; `None` centers it near the top.
    position: Option<Point<Pixels>>,
    /// The filter and results of the search (purpose `Search` only).
    pub(super) omnisearch: Omnisearch,
}

/// The search field of the Cmd+K palette, larger than a menu's and
/// outlined, as in the mock-up: the caller draws its text in it.
fn search_in_workspace_box(cx: &gpui::App) -> Div {
    let mut search_box = div()
        .w_full()
        .h(px(theme::PAGE_PALETTE_SEARCH_HEIGHT))
        .flex_none()
        .px(px(theme::PAGE_PALETTE_SEARCH_PADDING_X))
        .flex()
        .items_center()
        .rounded(px(theme::PAGE_PALETTE_SEARCH_RADIUS))
        .bg(theme::palette(cx).field)
        .border_color(theme::palette(cx).stroke)
        .overflow_hidden()
        .font_weight(gpui::FontWeight::NORMAL)
        .text_size(px(theme::PAGE_PALETTE_SEARCH_TEXT_SIZE))
        .line_height(px(theme::PAGE_PALETTE_SEARCH_LINE_HEIGHT));
    // A border between GPUI's 1 and 2 px steps.
    let border = Some(px(theme::PAGE_PALETTE_SEARCH_BORDER).into());
    let widths = &mut search_box.style().border_widths;
    widths.top = border;
    widths.right = border;
    widths.bottom = border;
    widths.left = border;
    search_box
}

impl Editor {
    /// Opens the palette for `purpose`, at `position` (centered near the
    /// top when `None`), closing every other field and menu.
    pub(super) fn open_page_palette(
        &mut self,
        purpose: PalettePurpose,
        position: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        self.page_menu = None;
        self.slash_menu = None;
        self.mention_menu = None;
        self.page_palette = Some(PagePalette {
            purpose,
            search_field: TextField::new(""),
            highlighted_choice: 0,
            position,
            omnisearch: Omnisearch::default(),
        });
        self.refresh_omnisearch();
        cx.notify();
    }

    /// Closes the palette. Returns `false` when it wasn't open.
    pub(super) fn close_page_palette(&mut self, cx: &mut Context<Self>) -> bool {
        if self.page_palette.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Whether "Move to" is open: the floating sidebar stays out while it
    /// is, since the palette opens over it.
    pub(super) fn is_moving_a_page_with_the_palette(&self) -> bool {
        self.page_palette.as_ref().is_some_and(|palette| {
            matches!(
                palette.purpose,
                PalettePurpose::MovePage(_) | PalettePurpose::MoveSelectedCards
            )
        })
    }

    /// Cmd+K: the link field when there is text to link (see
    /// `open_link_editor`), the search otherwise. A second Cmd+K closes the
    /// search.
    pub(super) fn edit_link_or_search(&mut self, cx: &mut Context<Self>) {
        if self.close_page_palette(cx) || self.has_focused_field() {
            return;
        }
        if !self.open_link_editor(cx) {
            self.open_page_palette(PalettePurpose::Search, None, cx);
        }
    }

    /// The lines of the palette for what is typed, best first.
    pub(super) fn page_palette_choices(&self) -> Vec<PaletteChoice> {
        let Some(palette) = &self.page_palette else {
            return Vec::new();
        };
        let query = palette.search_field.text().trim();
        let matching_pages = || self.workspace.documents_matching(query).into_iter();
        let mut choices: Vec<PaletteChoice> = match palette.purpose {
            PalettePurpose::Search if palette.omnisearch.lists_commands => COMMANDS
                .iter()
                .enumerate()
                .filter(|(_, command)| {
                    command.in_palette
                        && command.matches(query)
                        && !(command.changes_workspace && self.workspace.is_read_only())
                })
                .map(|(index, _)| PaletteChoice::Command(index))
                .collect(),
            PalettePurpose::Search => {
                // The commands found by their name come first: there are
                // few, and a long list of pages would push them out.
                let commands = COMMANDS
                    .iter()
                    .enumerate()
                    .filter(|(_, command)| {
                        command.found_by_search
                            && !query.is_empty()
                            && command.matches(query)
                            && !(command.changes_workspace && self.workspace.is_read_only())
                    })
                    .map(|(index, _)| PaletteChoice::Command(index));
                let pages = palette
                    .omnisearch
                    .results
                    .iter()
                    .map(|result| PaletteChoice::Page(result.document));
                commands.chain(pages).collect()
            }
            PalettePurpose::MovePage(moved_page) => {
                let top_level_matches = TOP_LEVEL_NAME
                    .to_lowercase()
                    .starts_with(&query.to_lowercase());
                let top_level = (top_level_matches && self.top_level_place(moved_page).is_some())
                    .then_some(PaletteChoice::TopLevel);
                let destinations = matching_pages()
                    .filter(|&page| {
                        self.workspace
                            .can_move_page(moved_page, PagePlace::Inside(page))
                    })
                    .map(PaletteChoice::Page);
                top_level.into_iter().chain(destinations).collect()
            }
            PalettePurpose::MoveSelectedCards => {
                let moved = self.selected_cards_in_card_order();
                let top_level_matches = TOP_LEVEL_NAME
                    .to_lowercase()
                    .starts_with(&query.to_lowercase());
                let top_level = (top_level_matches
                    && self.top_level_place_for_all(&moved).is_some())
                .then_some(PaletteChoice::TopLevel);
                let destinations = matching_pages()
                    .filter(|&page| {
                        self.workspace
                            .can_move_pages(&moved, PagePlace::Inside(page))
                    })
                    .map(PaletteChoice::Page);
                top_level.into_iter().chain(destinations).collect()
            }
            PalettePurpose::PlaceBoardLink | PalettePurpose::LinkAtArrow(_) => {
                let board = self.pane.whiteboard.as_ref().map(|view| view.id);
                matching_pages()
                    .filter(|&document| Some(document) != board)
                    .map(PaletteChoice::Page)
                    .collect()
            }
            PalettePurpose::SpawnAtArrow(_) => self.spawn_choices(query),
            PalettePurpose::DataSource { .. } => {
                let new_source = name_matches(NEW_DATA_SOURCE_NAME, query)
                    .then_some(PaletteChoice::NewDataSource);
                let databases = matching_pages()
                    .filter(|&document| {
                        self.workspace
                            .info(document)
                            .is_some_and(|info| info.kind == DocumentKind::Database)
                    })
                    .map(PaletteChoice::Page);
                new_source.into_iter().chain(databases).collect()
            }
            PalettePurpose::ChangeSource { database, .. } => matching_pages()
                .filter(|&document| {
                    document != database
                        && self
                            .workspace
                            .info(document)
                            .is_some_and(|info| info.kind == DocumentKind::Database)
                })
                .map(PaletteChoice::Page)
                .collect(),
            PalettePurpose::PreviewBoard { .. } => matching_pages()
                .filter(|&document| {
                    self.workspace
                        .info(document)
                        .is_some_and(|info| info.kind == DocumentKind::Whiteboard)
                })
                .map(PaletteChoice::Page)
                .collect(),
            PalettePurpose::PreviewScene { whiteboard, .. } => {
                let whole_board =
                    name_matches(WHOLE_BOARD_NAME, query).then_some(PaletteChoice::WholeBoard);
                let scenes = self
                    .workspace
                    .info(whiteboard)
                    .map(|info| info.scenes.as_slice())
                    .unwrap_or_default()
                    .iter()
                    .filter(|scene| name_matches(&scene.name, query))
                    .map(|scene| PaletteChoice::Scene(scene.id));
                whole_board.into_iter().chain(scenes).collect()
            }
            PalettePurpose::View { database, .. } | PalettePurpose::SourceView { database, .. } => {
                let views = self
                    .workspace
                    .database(database)
                    .map(|found| found.views())
                    .unwrap_or_default()
                    .iter()
                    .filter(|view| name_matches(&view.name, query))
                    .map(|view| PaletteChoice::View(view.id));
                let new_view = name_matches(NEW_VIEW_NAME, query).then_some(PaletteChoice::NewView);
                views.chain(new_view).collect()
            }
        };
        // The menu of an arrow has its own length: every element is in it.
        if !matches!(palette.purpose, PalettePurpose::SpawnAtArrow(_)) {
            choices.truncate(PALETTE_LENGTH);
        }
        choices
    }

    /// The step before the open one: from the views of a database, back to
    /// the list of databases. `None` on a first step.
    fn previous_palette_step(&self) -> Option<PalettePurpose> {
        match self.page_palette.as_ref()?.purpose {
            PalettePurpose::LinkAtArrow(arrow) => Some(PalettePurpose::SpawnAtArrow(arrow)),
            PalettePurpose::View { block_index, .. } => {
                Some(PalettePurpose::DataSource { block_index })
            }
            PalettePurpose::SourceView { page, block, .. } => {
                let shown = self
                    .workspace
                    .page(page)?
                    .blocks
                    .iter()
                    .find(|candidate| candidate.id == block)?;
                let BlockKind::DatabaseView { database } = shown.kind else {
                    return None;
                };
                Some(PalettePurpose::ChangeSource {
                    page,
                    block,
                    database,
                })
            }
            PalettePurpose::PreviewScene { target, .. } => {
                Some(PalettePurpose::PreviewBoard { target })
            }
            _ => None,
        }
    }

    /// The whiteboard whose scenes the palette lists, when choosing one.
    fn palette_whiteboard(&self) -> Option<DocumentId> {
        match self.page_palette.as_ref()?.purpose {
            PalettePurpose::PreviewScene { whiteboard, .. } => Some(whiteboard),
            _ => None,
        }
    }

    /// The database whose views the palette lists, when choosing a view.
    fn palette_database(&self) -> Option<DocumentId> {
        match self.page_palette.as_ref()?.purpose {
            PalettePurpose::View { database, .. } | PalettePurpose::SourceView { database, .. } => {
                Some(database)
            }
            _ => None,
        }
    }

    /// Where a page goes to reach the top level: after the last top-level
    /// page. `None` when the core refuses it (the page is already the last
    /// one there, or it is a database row).
    fn top_level_place(&self, page: DocumentId) -> Option<PagePlace> {
        let last_top_level = *self.workspace.root_documents().last()?;
        let place = PagePlace::After(last_top_level);
        self.workspace.can_move_page(page, place).then_some(place)
    }

    /// The top level's place for `pages` together: after the last top-level
    /// document, when they can all go there.
    fn top_level_place_for_all(&self, pages: &[DocumentId]) -> Option<PagePlace> {
        let last_top_level = *self.workspace.root_documents().last()?;
        let place = PagePlace::After(last_top_level);
        self.workspace.can_move_pages(pages, place).then_some(place)
    }

    /// Up and Down in the palette. Returns `false` when it isn't open.
    pub(super) fn move_page_palette_highlight(
        &mut self,
        moving_down: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let choice_count = self.page_palette_choices().len();
        let Some(palette) = &mut self.page_palette else {
            return false;
        };
        palette.highlighted_choice = if moving_down {
            (palette.highlighted_choice + 1).min(choice_count.saturating_sub(1))
        } else {
            palette.highlighted_choice.saturating_sub(1)
        };
        cx.notify();
        true
    }

    /// Typing changed the list: the search runs again, and the highlight
    /// goes back to the best match.
    pub(super) fn restart_page_palette_highlight(&mut self) {
        if let Some(palette) = &mut self.page_palette {
            palette.highlighted_choice = 0;
        }
        self.refresh_omnisearch();
    }

    /// Chooses `clicked_choice`, or the highlighted line (Enter), and
    /// closes the palette. Nothing happens when the list is empty.
    pub(super) fn choose_in_page_palette(
        &mut self,
        clicked_choice: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choices = self.page_palette_choices();
        let Some(palette) = &self.page_palette else {
            return;
        };
        let Some(&choice) = choices.get(clicked_choice.unwrap_or(palette.highlighted_choice))
        else {
            return;
        };
        let purpose = palette.purpose;
        // A result found by its content leads to the block where it matched.
        let content_query = match choice {
            PaletteChoice::Page(page) => palette
                .omnisearch
                .excerpt_of(page)
                .map(|_| palette.search_field.text().to_string()),
            _ => None,
        };
        let in_new_tab = window.modifiers().secondary(cx);
        self.close_page_palette(cx);
        match (purpose, choice) {
            (PalettePurpose::Search, PaletteChoice::Command(index)) => {
                // Run from the window once the palette is gone, as the
                // command's shortcut would: the focused editor handles it.
                window.dispatch_action((COMMANDS[index].action)(), cx);
            }
            (PalettePurpose::Search, PaletteChoice::Page(page)) => {
                self.follow_link(page, in_new_tab, cx);
                if let Some(query) = content_query {
                    self.go_to_search_match(page, &query, cx);
                }
            }
            (PalettePurpose::MovePage(moved_page), PaletteChoice::Page(new_parent)) => {
                self.move_page_in_tree(moved_page, PagePlace::Inside(new_parent), cx);
            }
            (PalettePurpose::MovePage(moved_page), PaletteChoice::TopLevel) => {
                if let Some(place) = self.top_level_place(moved_page) {
                    self.move_page_in_tree(moved_page, place, cx);
                }
            }
            (PalettePurpose::MoveSelectedCards, PaletteChoice::Page(new_parent)) => {
                self.move_selected_cards_to(PagePlace::Inside(new_parent), cx);
            }
            (PalettePurpose::MoveSelectedCards, PaletteChoice::TopLevel) => {
                let moved = self.selected_cards_in_card_order();
                if let Some(place) = self.top_level_place_for_all(&moved) {
                    self.move_selected_cards_to(place, cx);
                }
            }
            (PalettePurpose::PlaceBoardLink, PaletteChoice::Page(document)) => {
                self.place_board_link(document, cx);
            }
            (PalettePurpose::SpawnAtArrow(arrow) | PalettePurpose::LinkAtArrow(arrow), choice) => {
                self.spawn_at_arrow(arrow, choice, cx);
            }
            (PalettePurpose::DataSource { block_index }, PaletteChoice::NewDataSource) => {
                self.create_inline_database(
                    block_index,
                    ViewSource::New {
                        title: String::new(),
                    },
                    cx,
                );
            }
            (PalettePurpose::DataSource { block_index }, PaletteChoice::Page(database)) => {
                // Its views are listed from the database itself.
                self.workspace.open_database(database);
                self.open_page_palette(
                    PalettePurpose::View {
                        block_index,
                        database,
                    },
                    None,
                    cx,
                );
            }
            (
                PalettePurpose::View {
                    block_index,
                    database,
                },
                PaletteChoice::View(view),
            ) => {
                let start = ViewStart::CopyOf(view);
                let source = ViewSource::Existing { database, start };
                self.create_inline_database(block_index, source, cx);
            }
            (
                PalettePurpose::View {
                    block_index,
                    database,
                },
                PaletteChoice::NewView,
            ) => {
                let start = ViewStart::NewView;
                let source = ViewSource::Existing { database, start };
                self.create_inline_database(block_index, source, cx);
            }
            (PalettePurpose::ChangeSource { page, block, .. }, PaletteChoice::Page(database)) => {
                // Its views are listed from the database itself.
                self.workspace.open_database(database);
                self.open_page_palette(
                    PalettePurpose::SourceView {
                        page,
                        block,
                        database,
                    },
                    None,
                    cx,
                );
            }
            (
                PalettePurpose::SourceView {
                    page,
                    block,
                    database,
                },
                PaletteChoice::View(view),
            ) => self.change_view_block_source(page, block, database, ViewStart::CopyOf(view), cx),
            (
                PalettePurpose::SourceView {
                    page,
                    block,
                    database,
                },
                PaletteChoice::NewView,
            ) => self.change_view_block_source(page, block, database, ViewStart::NewView, cx),
            (PalettePurpose::PreviewBoard { target }, PaletteChoice::Page(whiteboard)) => {
                let has_scenes = self
                    .workspace
                    .info(whiteboard)
                    .is_some_and(|info| !info.scenes.is_empty());
                if has_scenes {
                    let purpose = PalettePurpose::PreviewScene { target, whiteboard };
                    self.open_page_palette(purpose, None, cx);
                } else {
                    self.show_whiteboard_preview(target, whiteboard, None, cx);
                }
            }
            (PalettePurpose::PreviewScene { target, whiteboard }, PaletteChoice::WholeBoard) => {
                self.show_whiteboard_preview(target, whiteboard, None, cx);
            }
            (PalettePurpose::PreviewScene { target, whiteboard }, PaletteChoice::Scene(scene)) => {
                self.show_whiteboard_preview(target, whiteboard, Some(scene), cx)
            }
            // Lines that a purpose never lists.
            _ => {}
        }
    }

    /// "Change source", once the view is chosen: the block shows
    /// `database` through that view alone, as one undo step.
    fn change_view_block_source(
        &mut self,
        page: DocumentId,
        block: BlockId,
        database: DocumentId,
        start: ViewStart,
        cx: &mut Context<Self>,
    ) {
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self
            .workspace
            .change_view_block_source(page, block, database, start)
        {
            self.show_notice(error.to_string());
        }
        cx.notify();
    }

    /// A preview's source is chosen: a new block shows it, or the block
    /// being changed does and keeps its frame, as one undo step. The cursor
    /// then waits below a new preview.
    fn show_whiteboard_preview(
        &mut self,
        target: PreviewTarget,
        whiteboard: DocumentId,
        scene: Option<SceneId>,
        cx: &mut Context<Self>,
    ) {
        self.start_undo_step(EditKind::Other);
        match target {
            PreviewTarget::New { block_index } => {
                let page_id = self.pane.shown_page;
                let Some(preview_index) =
                    self.workspace
                        .place_whiteboard_embed(page_id, block_index, whiteboard, scene)
                else {
                    self.show_notice("This whiteboard can't be shown here.");
                    return;
                };
                let caret = self.edit_page(|page| match page.blocks.get(preview_index + 1) {
                    Some(next) if next.kind.has_text() => {
                        Some(atelier_core::Caret::new(preview_index + 1, 0))
                    }
                    _ => page.insert_block_after(preview_index, BlockKind::Paragraph),
                });
                if let Some(caret) = caret {
                    self.set_caret(caret, cx);
                }
            }
            PreviewTarget::Existing { page, block } => {
                if !self
                    .workspace
                    .change_embed_source(page, block, whiteboard, scene)
                {
                    self.show_notice("This whiteboard can't be shown here.");
                }
            }
        }
        cx.notify();
    }

    // --- Drawing ------------------------------------------------------------

    /// The palette, when open, above everything else.
    pub(super) fn render_page_palette(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let palette = self.page_palette.as_ref()?;
        let (title, placeholder, width) = match palette.purpose {
            PalettePurpose::Search => (
                None,
                omnisearch::placeholder(&palette.omnisearch),
                theme::PAGE_PALETTE_WIDTH,
            ),
            PalettePurpose::DataSource { .. } | PalettePurpose::ChangeSource { .. } => (
                Some("Show data from".to_string()),
                "Search a database",
                theme::MOVE_PALETTE_WIDTH,
            ),
            PalettePurpose::View { database, .. } | PalettePurpose::SourceView { database, .. } => {
                let database_title = self
                    .workspace
                    .info(database)
                    .map_or("", |info| info.title.as_str());
                (
                    Some(format!(
                        "Start from a view of “{}”",
                        displayed_title(database_title)
                    )),
                    "Search a view",
                    theme::MOVE_PALETTE_WIDTH,
                )
            }
            PalettePurpose::PreviewBoard { .. } => (
                Some("Show a whiteboard".to_string()),
                "Search a whiteboard",
                theme::MOVE_PALETTE_WIDTH,
            ),
            PalettePurpose::PreviewScene { whiteboard, .. } => {
                let board_title = self
                    .workspace
                    .info(whiteboard)
                    .map_or("", |info| info.title.as_str());
                (
                    Some(format!("Show of “{}”", displayed_title(board_title))),
                    "Search a scene",
                    theme::MOVE_PALETTE_WIDTH,
                )
            }
            PalettePurpose::MovePage(page) => {
                let page_title = self
                    .workspace
                    .info(page)
                    .map_or("", |info| info.title.as_str());
                (
                    Some(format!("Move “{}” to", displayed_title(page_title))),
                    "Search a page",
                    theme::MOVE_PALETTE_WIDTH,
                )
            }
            PalettePurpose::MoveSelectedCards => {
                let title = match self.selected_cards_in_card_order().len() {
                    1 => "Move 1 card to".to_string(),
                    count => format!("Move {count} cards to"),
                };
                (Some(title), "Search a page", theme::MOVE_PALETTE_WIDTH)
            }
            PalettePurpose::SpawnAtArrow(_) => (
                Some("Add at the end of the arrow".to_string()),
                "Search an element or a document",
                theme::MOVE_PALETTE_WIDTH,
            ),
            PalettePurpose::PlaceBoardLink | PalettePurpose::LinkAtArrow(_) => (
                Some("Link to a document".to_string()),
                "Search a page, a database or a whiteboard",
                theme::MOVE_PALETTE_WIDTH,
            ),
        };
        let position = palette.position.unwrap_or_else(|| {
            let window_width = window.viewport_size().width;
            point((window_width - px(width)) / 2., px(theme::PAGE_PALETTE_TOP))
        });
        let choices = self.page_palette_choices();
        let is_search = palette.purpose == PalettePurpose::Search;
        let search_box = if is_search {
            search_in_workspace_box(cx).children(self.render_omnisearch_chip(cx))
        } else {
            menu::search_box(cx)
        };
        let search = palette.search_field.render(search_box, placeholder, cx);

        let list = if choices.is_empty() {
            div()
                .w_full()
                .px(px(theme::MENU_BUTTON_PADDING_X))
                .py(px(theme::MENU_TITLE_PADDING_Y))
                .text_color(theme::palette(cx).text_muted)
                .child(match palette.purpose {
                    PalettePurpose::DataSource { .. } => "No databases found",
                    PalettePurpose::ChangeSource { .. } => "No other databases found",
                    PalettePurpose::PreviewBoard { .. } => "No whiteboards found",
                    PalettePurpose::PreviewScene { .. } => "No scenes found",
                    PalettePurpose::View { .. } | PalettePurpose::SourceView { .. } => {
                        "No views found"
                    }
                    PalettePurpose::Search if palette.omnisearch.lists_commands => {
                        "No commands found"
                    }
                    PalettePurpose::Search
                    | PalettePurpose::PlaceBoardLink
                    | PalettePurpose::LinkAtArrow(_)
                    | PalettePurpose::SpawnAtArrow(_) => "No results",
                    PalettePurpose::MovePage(_) | PalettePurpose::MoveSelectedCards => {
                        "No pages found"
                    }
                })
                .into_any_element()
        } else {
            let has_titles = matches!(palette.purpose, PalettePurpose::SpawnAtArrow(_));
            let mut list = menu::group();
            let mut group = None;
            // The shapes go two by two, so that the whole menu fits in a
            // small window.
            let mut shapes = div().w_full().flex().flex_wrap();
            for (choice_index, &choice) in choices.iter().enumerate() {
                if has_titles && group != Some(group_of(choice)) {
                    let title = group_of(choice);
                    group = Some(title);
                    list = list.child(
                        menu::title(title, cx)
                            .debug_selector(move || format!("palette-group-{title}"))
                            .when(choice_index > 0, |title| {
                                title.mt(px(theme::MENU_SECTION_GAP))
                            }),
                    );
                }
                let is_highlighted = choice_index == palette.highlighted_choice;
                let line = self.render_palette_line(choice_index, choice, is_highlighted, cx);
                if has_titles && group_of(choice) == SHAPES_GROUP {
                    shapes = shapes.child(div().w_1_2().child(line));
                    let next = choices.get(choice_index + 1).copied();
                    if next.map(group_of) != Some(SHAPES_GROUP) {
                        list = list.child(std::mem::replace(&mut shapes, div()));
                    }
                } else {
                    list = list.child(line);
                }
            }
            list.into_any_element()
        };

        let panel = menu::panel("page-palette", cx)
            .debug_selector(|| "page-palette".to_string())
            .w(px(width))
            .when(is_search, |panel| {
                panel
                    .p(px(theme::PAGE_PALETTE_PADDING))
                    .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            })
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_page_palette(cx);
            }))
            // A step reached from another one leads back to it.
            .children(self.previous_palette_step().map(|previous| {
                menu::button(
                    "page-palette-back",
                    "icons/chevron-left.svg",
                    "Back",
                    menu::Shortcut::None,
                    cx,
                )
                .debug_selector(|| "page-palette-back".to_string())
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.open_page_palette(previous, None, cx);
                }))
            }))
            .children(title.map(|title| menu::title(title, cx)))
            .child(search)
            .child(div().h(px(theme::MENU_SEARCH_GAP)))
            .children(self.render_omnisearch_hint(cx))
            .child(list);
        Some(
            menu::at_position(position, menu::fade_in("page-palette-fade", panel))
                .into_any_element(),
        )
    }

    /// One line: the page's icon, its title, and where it is (its parents,
    /// greyed). In the search, a document found by its content shows the
    /// excerpt where it matched below.
    fn render_palette_line(
        &self,
        choice_index: usize,
        choice: PaletteChoice,
        is_highlighted: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut shortcut = None;
        let (icon, title, path) = match choice {
            PaletteChoice::Page(page) => {
                let info = self.workspace.info(page);
                let title = displayed_title(info.map_or("", |info| info.title.as_str()));
                let path: Vec<&str> = self
                    .workspace
                    .ancestors(page)
                    .into_iter()
                    .filter_map(|ancestor| self.workspace.info(ancestor))
                    .map(|ancestor| displayed_title(&ancestor.title))
                    .collect();
                (displayed_icon(info), title.to_string(), path.join(" / "))
            }
            PaletteChoice::Element(tool) => {
                let (icon, name) = tool.look();
                (DisplayedIcon::Symbol(icon), name.to_string(), String::new())
            }
            PaletteChoice::TopLevel => (
                DisplayedIcon::Symbol("icons/folder-input.svg"),
                TOP_LEVEL_NAME.to_string(),
                "Top level".to_string(),
            ),
            PaletteChoice::NewDataSource => (
                DisplayedIcon::Symbol("icons/plus.svg"),
                NEW_DATA_SOURCE_NAME.to_string(),
                "An empty database".to_string(),
            ),
            PaletteChoice::View(view_id) => {
                let view = self
                    .palette_database()
                    .and_then(|database| self.workspace.database(database)?.view(view_id));
                (
                    DisplayedIcon::Symbol(view.map_or("icons/table.svg", |view| {
                        super::table::layout_icon_path(view.layout)
                    })),
                    view.map_or(String::new(), |view| view.name.clone()),
                    view.map_or("", |view| view.layout.label()).to_string(),
                )
            }
            PaletteChoice::NewView => (
                DisplayedIcon::Symbol("icons/plus.svg"),
                NEW_VIEW_NAME.to_string(),
                "A new table".to_string(),
            ),
            PaletteChoice::WholeBoard => (
                DisplayedIcon::Symbol("icons/layout-grid.svg"),
                WHOLE_BOARD_NAME.to_string(),
                "Everything on it".to_string(),
            ),
            PaletteChoice::Scene(scene_id) => {
                let name = self
                    .palette_whiteboard()
                    .and_then(|board| self.workspace.info(board))
                    .and_then(|info| info.scenes.iter().find(|scene| scene.id == scene_id))
                    .map_or(String::new(), |scene| scene.name.clone());
                (
                    DisplayedIcon::Symbol("icons/locate-fixed.svg"),
                    name,
                    "Scene".to_string(),
                )
            }
            PaletteChoice::Command(index) => {
                let command = &COMMANDS[index];
                shortcut = commands::shortcut_label((command.action)().as_ref(), cx);
                (
                    DisplayedIcon::Symbol("icons/chevron-right.svg"),
                    command.name.to_string(),
                    command.group.name().to_string(),
                )
            }
        };
        let excerpt = match choice {
            PaletteChoice::Page(page) => self
                .omnisearch()
                .and_then(|search| search.excerpt_of(page))
                .map(|excerpt| omnisearch::render_excerpt(excerpt, cx)),
            _ => None,
        };
        let title_row = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(theme::MENU_ICON_GAP))
            .child(div().flex_none().child(icon))
            .map(|row| {
                // Without a path, the title has the whole line.
                if path.is_empty() {
                    return row.child(div().flex_1().min_w_0().truncate().child(title));
                }
                row.child(div().flex_none().max_w_2_3().truncate().child(title))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(theme::MENU_TEXT_SIZE))
                            .text_color(theme::palette(cx).text_muted)
                            .child(SharedString::from(path)),
                    )
            })
            .children(shortcut.map(|keys| {
                div()
                    .flex_none()
                    .text_size(px(theme::MENU_TEXT_SIZE))
                    .text_color(theme::palette(cx).text_muted)
                    .child(keys)
            }));
        div()
            .id(("page-palette-line", choice_index))
            .debug_selector(move || format!("page-palette-line-{choice_index}"))
            .w_full()
            .flex_none()
            .px(px(theme::MENU_BUTTON_PADDING_X))
            .flex()
            .flex_col()
            .justify_center()
            .map(|line| match &excerpt {
                None => line.h(px(theme::MENU_BUTTON_HEIGHT)),
                Some(_) => line
                    .py(px(theme::OMNISEARCH_RESULT_PADDING_Y))
                    .gap(px(theme::OMNISEARCH_EXCERPT_GAP)),
            })
            .rounded(px(theme::MENU_BUTTON_RADIUS))
            .cursor(CursorStyle::PointingHand)
            .when(is_highlighted, |line| line.bg(theme::palette(cx).hover))
            .hover(|style| style.bg(theme::palette(cx).hover))
            .text_size(px(theme::MENU_SEARCH_TEXT_SIZE))
            .line_height(px(theme::MENU_SEARCH_LINE_HEIGHT))
            .child(title_row)
            .children(excerpt.map(|excerpt| {
                div()
                    .debug_selector(move || format!("omnisearch-excerpt-{choice_index}"))
                    .w_full()
                    .pl(px(theme::OMNISEARCH_EXCERPT_INDENT))
                    .child(excerpt)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, _, window, cx| {
                    cx.stop_propagation();
                    editor.choose_in_page_palette(Some(choice_index), window, cx);
                }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Block, BlockKind, Caret, Workspace};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::SlashMenuItem;
    use crate::editor::test_support::open_editor_on;

    /// "Today" and "Trip" at the top level, "Tokyo" inside "Trip".
    fn three_pages() -> (Workspace, DocumentId, DocumentId, DocumentId) {
        let mut workspace = Workspace::new();
        let today = workspace.create_page("Today");
        let trip = workspace.create_page("Trip");
        let tokyo = workspace.create_sub_page(trip, 0, "Tokyo").unwrap();
        workspace.edit_page(today, |page| {
            // A new page has a title, then an empty paragraph.
            page.blocks[1] = Block::new(BlockKind::Paragraph, "see the website");
        });
        (workspace, today, trip, tokyo)
    }

    fn choices(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> Vec<PaletteChoice> {
        editor.read_with(cx, |editor, _| editor.page_palette_choices())
    }

    #[gpui::test]
    fn cmd_k_without_selected_text_opens_the_search(cx: &mut TestAppContext) {
        let (workspace, today, _, _) = three_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(1, 3));
        cx.simulate_keystrokes("secondary-k");
        editor.read_with(cx, |editor, _| {
            assert!(editor.page_palette.is_some());
            assert!(editor.link_editor.is_none());
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("page-palette").is_some(), "it is drawn");
    }

    #[gpui::test]
    fn cmd_k_on_selected_text_still_edits_the_link(cx: &mut TestAppContext) {
        let (workspace, today, _, _) = three_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(1, 0));
        cx.simulate_keystrokes("shift-right shift-right shift-right secondary-k");
        editor.read_with(cx, |editor, _| {
            assert!(editor.link_editor.is_some());
            assert!(editor.page_palette.is_none());
        });
    }

    #[gpui::test]
    fn a_second_cmd_k_closes_the_search(cx: &mut TestAppContext) {
        let (workspace, today, _, _) = three_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(1, 3));
        cx.simulate_keystrokes("secondary-k secondary-k");
        editor.read_with(cx, |editor, _| assert!(editor.page_palette.is_none()));
    }

    #[gpui::test]
    fn typing_filters_the_titles_and_enter_opens_the_page(cx: &mut TestAppContext) {
        let (workspace, today, _, tokyo) = three_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(1, 3));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("tok");
        assert_eq!(choices(&editor, cx), [PaletteChoice::Page(tokyo)]);
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), tokyo);
            assert!(editor.page_palette.is_none());
            assert_eq!(
                editor.workspace.page(today).unwrap().blocks[1].text,
                "see the website",
                "the typing never reached the page"
            );
        });
    }

    #[gpui::test]
    fn arrows_move_the_highlight_and_escape_closes(cx: &mut TestAppContext) {
        let (workspace, today, trip, _) = three_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(1, 3));
        cx.simulate_keystrokes("secondary-k");
        cx.simulate_input("t");
        // Titles starting with "t", by title: Today, Tokyo, Trip.
        cx.simulate_keystrokes("down down down");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.history.current_document(),
                trip,
                "stops at the last line"
            );
        });
        cx.simulate_keystrokes("secondary-k escape");
        editor.read_with(cx, |editor, _| assert!(editor.page_palette.is_none()));
    }

    #[gpui::test]
    fn a_click_on_the_sidebar_search_opens_the_palette(cx: &mut TestAppContext) {
        let (workspace, today, _, _) = three_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(1, 3));
        cx.run_until_parked();
        let search = cx.debug_bounds("sidebar-search").expect("drawn");
        cx.simulate_click(search.center(), Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.page_palette.as_ref().map(|palette| palette.purpose),
                Some(PalettePurpose::Search)
            );
        });
    }

    #[gpui::test]
    fn move_to_lists_only_the_places_the_page_can_go(cx: &mut TestAppContext) {
        let (workspace, today, trip, tokyo) = three_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(1, 3));
        editor.update(cx, |editor, cx| {
            editor.open_page_palette(PalettePurpose::MovePage(trip), None, cx);
        });
        // Not "Trip" itself nor "Tokyo" inside it, and not the top level,
        // where "Trip" already is, last.
        assert_eq!(choices(&editor, cx), [PaletteChoice::Page(today)]);

        editor.update(cx, |editor, cx| {
            editor.open_page_palette(PalettePurpose::MovePage(tokyo), None, cx);
        });
        assert_eq!(
            choices(&editor, cx),
            [PaletteChoice::TopLevel, PaletteChoice::Page(today)],
            "Trip is already its parent"
        );
    }

    #[gpui::test]
    fn choosing_a_destination_moves_the_page_inside_it(cx: &mut TestAppContext) {
        let (workspace, today, trip, tokyo) = three_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(1, 3));
        editor.update(cx, |editor, cx| {
            editor.open_page_palette(PalettePurpose::MovePage(trip), None, cx);
        });
        cx.simulate_input("tod");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.info(today).unwrap().children, [trip]);
            assert_eq!(editor.workspace.info(trip).unwrap().children, [tokyo]);
        });
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.workspace.root_documents(),
                [today, trip],
                "one undo step"
            );
        });
    }

    #[gpui::test]
    fn private_moves_a_sub_page_to_the_top_level(cx: &mut TestAppContext) {
        let (workspace, today, trip, tokyo) = three_pages();
        let (editor, cx) = open_editor_on(cx, workspace, today, Caret::new(1, 3));
        editor.update(cx, |editor, cx| {
            editor.open_page_palette(PalettePurpose::MovePage(tokyo), None, cx);
        });
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.root_documents(), [today, trip, tokyo]);
        });
    }
    /// A page "Notes" with an empty paragraph, a whiteboard "Sketch" with a
    /// card and one scene, and a whiteboard "Plain" with no scene.
    fn notes_and_two_boards() -> (Workspace, DocumentId, DocumentId, SceneId, DocumentId) {
        let mut workspace = Workspace::new();
        let notes = workspace.create_page("Notes");
        let sketch = workspace.create_whiteboard("Sketch");
        workspace
            .create_on_whiteboard(
                sketch,
                DocumentKind::Page,
                "Kyoto",
                atelier_core::CanvasPoint::default(),
            )
            .unwrap();
        let scene = workspace
            .edit_whiteboard(sketch, |board| {
                let card = board.elements[0].id;
                board.create_scene(&[card])
            })
            .flatten()
            .unwrap();
        let plain = workspace.create_whiteboard("Plain");
        (workspace, notes, sketch, scene, plain)
    }

    fn the_preview_of(editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext) -> BlockKind {
        editor.read_with(cx, |editor, _| {
            editor
                .page()
                .blocks
                .iter()
                .map(|block| block.kind)
                .find(|kind| matches!(kind, BlockKind::WhiteboardEmbed { .. }))
                .expect("the page has a preview")
        })
    }

    #[gpui::test]
    fn the_slash_menu_offers_a_whiteboard_preview(cx: &mut TestAppContext) {
        let (workspace, notes, ..) = notes_and_two_boards();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 0));
        cx.simulate_input("/whiteboard prev");
        editor.read_with(cx, |editor, _| {
            let labels: Vec<&str> = editor
                .slash_menu_items()
                .into_iter()
                .map(SlashMenuItem::label)
                .collect();
            assert_eq!(labels, ["Whiteboard preview"]);
        });
    }

    #[gpui::test]
    fn a_board_with_scenes_goes_on_to_its_scenes_and_a_scene_is_shown(cx: &mut TestAppContext) {
        let (workspace, notes, sketch, scene, plain) = notes_and_two_boards();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 0));
        cx.simulate_input("/whiteboard prev");
        cx.simulate_keystrokes("enter");
        // Both boards are listed, by title.
        assert_eq!(
            choices(&editor, cx),
            [PaletteChoice::Page(plain), PaletteChoice::Page(sketch)]
        );
        cx.simulate_input("sket");
        cx.simulate_keystrokes("enter");
        assert_eq!(
            choices(&editor, cx),
            [PaletteChoice::WholeBoard, PaletteChoice::Scene(scene)]
        );
        editor.read_with(cx, |editor, _| {
            assert!(editor.previous_palette_step().is_some(), "Back is offered");
        });
        cx.simulate_keystrokes("down enter");
        let BlockKind::WhiteboardEmbed {
            whiteboard,
            scene: framed,
            ..
        } = the_preview_of(&editor, cx)
        else {
            unreachable!()
        };
        assert_eq!((whiteboard, framed), (sketch, Some(scene)));
        editor.read_with(cx, |editor, _| {
            assert!(editor.page_palette.is_none());
            // The cursor waits in a new paragraph below the preview.
            assert_eq!(editor.pane.caret, Caret::new(2, 0));
            assert_eq!(editor.page().blocks[2].kind, BlockKind::Paragraph);
        });
    }

    #[gpui::test]
    fn a_board_without_scenes_is_shown_at_once_and_undo_takes_it_back(cx: &mut TestAppContext) {
        let (workspace, notes, _, _, plain) = notes_and_two_boards();
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 0));
        cx.simulate_input("/whiteboard prev");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("plai");
        cx.simulate_keystrokes("enter");
        let BlockKind::WhiteboardEmbed {
            whiteboard, scene, ..
        } = the_preview_of(&editor, cx)
        else {
            unreachable!()
        };
        assert_eq!((whiteboard, scene), (plain, None));
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert!(
                editor
                    .page()
                    .blocks
                    .iter()
                    .all(|block| !matches!(block.kind, BlockKind::WhiteboardEmbed { .. })),
                "one undo step"
            );
        });
    }

    #[gpui::test]
    fn only_whiteboards_are_listed(cx: &mut TestAppContext) {
        let (mut workspace, notes, sketch, _, plain) = notes_and_two_boards();
        workspace.create_page("Sketchbook");
        let (editor, cx) = open_editor_on(cx, workspace, notes, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.open_page_palette(
                PalettePurpose::PreviewBoard {
                    target: PreviewTarget::New { block_index: 1 },
                },
                None,
                cx,
            );
        });
        assert_eq!(
            choices(&editor, cx),
            [PaletteChoice::Page(plain), PaletteChoice::Page(sketch)]
        );
    }
}
