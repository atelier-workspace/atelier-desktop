//! The menu of a database view, opened by the settings button right of the
//! view tabs: the view's name, then its settings and the database's.
//!
//! - **View settings**: "Layout type" (table, gallery or board; a board
//!   also chooses the property its columns follow), "Property visibility"
//!   (which columns this view shows), "Filter" (see `view_filters`),
//!   "Sort" (see `view_sorts`), then "Conditional Colour", which doesn't
//!   work yet. Every view has "Open pages in" (the side panel, the centre
//!   or full page, ADR 0051). A gallery also has "Card size" (small, medium or large,
//!   ADR 0051), a board "Colour columns" (ticked: each column on its
//!   option's colour), and a view block's view "Rows shown" (10, 25, 50
//!   or 100 at a time) and "Show database name" (ticked: its name above
//!   the tabs).
//! - **Data source**: "Edit properties" (the list of properties; one
//!   opens its property menu), then "Lock database" / "Unlock database"
//!   (ADR 0052).
//!
//! The "+" right of the view tabs opens the same menu on another page,
//! [`ViewMenuPage::NewView`]: a name field (blank, the view takes its
//! layout's name) then the layouts. Typing goes to the name; Up and Down
//! highlight a layout (the first at opening); a click on one, or Enter
//! for the highlighted one, adds the view and shows it. Closing it any
//! other way adds nothing.
//!
//! At the bottom, "Delete view" removes the view, unless it is the
//! database's last one. A right click on a view's tab opens a small menu
//! with "Rename" and the same "Delete view" ([`ViewTabMenu`]); on a view
//! block's tab it also has "Push to data source" (ADR 0023) and "Change
//! source", the database the block shows. A click on the icon left
//! of the name opens the icon picker for the view.
//!
//! Every change goes through `Workspace::edit_database` and is one undo
//! step. The name is saved when the menu closes (Enter, Escape, a click
//! outside), like the property menu's.

use atelier_core::{
    CardSize, EditKind, PageOpening, Property, PropertyId, PropertyType, RowLimit, ViewId,
    ViewLayout, ViewsOwner,
};
use gpui::{
    AnyElement, Context, CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point,
    canvas, div, prelude::*, px, svg,
};

use super::Editor;
use super::column_drag::{ColumnDragSurface, DropPlace};
use super::icon_picker::IconTarget;
use super::menu::{self, Shortcut};
use super::page_palette::PalettePurpose;
use super::table::{property_icon_of, view_icon};
use super::text_field::TextField;
use crate::theme;

/// The open view menu.
pub(super) struct ViewMenu {
    /// Whose view this is: a database's, or a view block's.
    pub(super) owner: ViewsOwner,
    /// The view the menu changes: the one shown when it opened.
    pub(super) view: ViewId,
    /// The name being typed.
    name: TextField,
    /// What the menu shows.
    pub(super) page: ViewMenuPage,
    /// On a filter's page, the text or number being typed for it, when its
    /// condition takes one. Saved when the page is left.
    pub(super) filter_field: Option<TextField>,
    /// On the page that adds a view, the layout Enter adds: Up and Down
    /// move it, the pointer moves it too.
    highlighted_layout: usize,
    /// Set when the property menu's "Filter" opened this menu on its new
    /// filter: "back" then returns to that property's menu.
    pub(super) back_to_property: Option<PropertyReturn>,
}

/// A property menu to return to.
#[derive(Clone, Copy)]
pub(super) struct PropertyReturn {
    pub(super) property: PropertyId,
    /// Whether it was drawn under the view settings button.
    pub(super) opened_from_view_menu: bool,
}

/// The menu of a right click on a view's tab.
pub(super) struct ViewTabMenu {
    owner: ViewsOwner,
    view: ViewId,
    /// Where it opens, in the window.
    position: Point<Pixels>,
}

/// The pages of the view menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ViewMenuPage {
    /// The name and the settings.
    Main,
    /// The layouts to choose from.
    LayoutType,
    /// Every property, with whether this view shows it.
    PropertyVisibility,
    /// Every property, each opening its property menu.
    EditProperties,
    /// The view's sorts, and the properties it could also sort by.
    Sort,
    /// The view's filters, and the properties it could also filter.
    Filters,
    /// One filter, by its position: its condition and what it looks for.
    FilterEdit(usize),
    /// A board's select and status properties, one of which makes its
    /// columns.
    GroupBy,
    /// How many rows a view block shows at a time (ADR 0051).
    RowLimit,
    /// How big a gallery's cards are (ADR 0051).
    CardSize,
    /// Where the view opens its rows' pages (ADR 0051).
    PageOpening,
    /// A view to add: its name, then the layouts, one of which adds it.
    /// Opened by "+", right of the tabs, under which it is drawn.
    NewView,
}

impl ViewMenu {
    /// The field that takes typing: the name on the menu's first page, the
    /// filter's text or number on a filter's page.
    pub(super) fn name_field(&self) -> Option<&TextField> {
        match self.page {
            ViewMenuPage::Main | ViewMenuPage::NewView => Some(&self.name),
            ViewMenuPage::FilterEdit(_) => self.filter_field.as_ref(),
            _ => None,
        }
    }

    pub(super) fn name_field_mut(&mut self) -> Option<&mut TextField> {
        match self.page {
            ViewMenuPage::Main | ViewMenuPage::NewView => Some(&mut self.name),
            ViewMenuPage::FilterEdit(_) => self.filter_field.as_mut(),
            _ => None,
        }
    }
}

/// The layouts offered by "Layout type", and whether each works yet.
const LAYOUTS: [(&str, &str, Option<ViewLayout>); 3] = [
    ("Table", "icons/table.svg", Some(ViewLayout::Table)),
    (
        "Gallery",
        "icons/layout-grid.svg",
        Some(ViewLayout::Gallery),
    ),
    (
        "Board",
        "icons/square-kanban.svg",
        Some(ViewLayout::Board { group_by: None }),
    ),
];

/// The layouts a new view can take, in the order of the menu that adds
/// one: every layout of [`LAYOUTS`] that works.
const OFFERED_LAYOUTS: [(&str, &str, ViewLayout); 3] = [
    ("Table", "icons/table.svg", ViewLayout::Table),
    ("Gallery", "icons/layout-grid.svg", ViewLayout::Gallery),
    (
        "Board",
        "icons/square-kanban.svg",
        ViewLayout::Board { group_by: None },
    ),
];

/// The name of `layout` in the menus, which a new view takes when none is
/// typed.
fn layout_label(layout: ViewLayout) -> &'static str {
    LAYOUTS
        .iter()
        .find(|(_, _, offered)| {
            offered.is_some_and(|offered| {
                std::mem::discriminant(&offered) == std::mem::discriminant(&layout)
            })
        })
        .map_or("Table", |(label, _, _)| label)
}

impl Editor {
    // --- Opening and closing ----------------------------------------------------

    /// The settings button: opens the menu of the shown view, or closes it
    /// if it is open.
    pub(super) fn toggle_view_menu(&mut self, owner: ViewsOwner, cx: &mut Context<Self>) {
        let database_id = owner.database();
        if self.view_menu.is_some() {
            return self.close_view_menu(cx);
        }
        // Every page of the view menu changes the view.
        if self.is_read_only() {
            return;
        }
        self.close_fields(cx);
        let Some(database) = self.workspace.database(database_id) else {
            return;
        };
        let view = self.shown_view(owner, database);
        self.view_menu = Some(ViewMenu {
            owner,
            view: view.id,
            name: TextField::new(view.name.clone()),
            page: ViewMenuPage::Main,
            filter_field: None,
            highlighted_layout: 0,
            back_to_property: None,
        });
        cx.notify();
    }

    /// "+" right of the view tabs: opens the menu that adds a view, or
    /// closes it if it is open.
    pub(super) fn toggle_new_view_menu(&mut self, owner: ViewsOwner, cx: &mut Context<Self>) {
        if self.view_menu.is_some() {
            return self.close_view_menu(cx);
        }
        if self.is_view_frozen(owner.database()) {
            return;
        }
        self.close_fields(cx);
        let Some(database) = self.workspace.database(owner.database()) else {
            return;
        };
        let shown_view = self.shown_view(owner, database).id;
        self.view_menu = Some(ViewMenu {
            owner,
            view: shown_view,
            name: TextField::new(""),
            page: ViewMenuPage::NewView,
            filter_field: None,
            highlighted_layout: 0,
            back_to_property: None,
        });
        cx.notify();
    }

    /// Whether the menu that adds a view is open for `owner`.
    pub(super) fn is_new_view_menu_open(&self, owner: ViewsOwner) -> bool {
        self.view_menu
            .as_ref()
            .is_some_and(|menu| menu.owner == owner && menu.page == ViewMenuPage::NewView)
    }

    /// Up and Down in the menu that adds a view: highlight the next or
    /// previous layout, round the list. Returns `false` when that menu
    /// isn't open.
    pub(super) fn move_new_view_highlight(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let Some(menu) = &mut self.view_menu else {
            return false;
        };
        if menu.page != ViewMenuPage::NewView {
            return false;
        }
        let count = OFFERED_LAYOUTS.len();
        menu.highlighted_layout = if down {
            (menu.highlighted_layout + 1) % count
        } else {
            (menu.highlighted_layout + count - 1) % count
        };
        cx.notify();
        true
    }

    /// Enter in the menu that adds a view: adds the highlighted layout.
    pub(super) fn add_highlighted_view(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = &self.view_menu else {
            return;
        };
        let layout = OFFERED_LAYOUTS
            .get(menu.highlighted_layout)
            .map_or(ViewLayout::Table, |&(_, _, layout)| layout);
        self.add_view_from_menu(layout, cx);
    }

    /// The pointer on a layout of the menu that adds a view: Enter would
    /// now add that one.
    fn hover_new_view_layout(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.view_menu
            && menu.highlighted_layout != index
        {
            menu.highlighted_layout = index;
            cx.notify();
        }
    }

    /// A layout chosen in the menu that adds a view (Enter chooses the
    /// highlighted one): adds the view, named as typed or after its layout, as one
    /// undo step, and shows it.
    pub(super) fn add_view_from_menu(&mut self, layout: ViewLayout, cx: &mut Context<Self>) {
        let Some(menu) = self.view_menu.take() else {
            return;
        };
        cx.notify();
        let typed_name = menu.name.text().trim().to_string();
        let name = if typed_name.is_empty() {
            layout_label(layout).to_string()
        } else {
            typed_name
        };
        self.start_undo_step(EditKind::Other);
        match self
            .workspace
            .edit_views(menu.owner, |views| Ok(views.add_view(name, layout)))
        {
            Ok(view_id) => self.show_view(menu.owner, view_id, cx),
            Err(error) => self.show_notice(error.to_string()),
        }
    }

    /// A click on a sort chip: opens the menu of the shown view on its
    /// "Sort" page (or keeps it open there).
    pub(super) fn open_view_sort_menu(&mut self, owner: ViewsOwner, cx: &mut Context<Self>) {
        let _database_id = owner.database();
        if self.view_menu.is_none() {
            self.toggle_view_menu(owner, cx);
        }
        self.show_view_menu_page(ViewMenuPage::Sort, cx);
    }

    /// The button of a board grouping by nothing: opens the shown view's
    /// menu on its "Group by" page.
    pub(super) fn open_view_group_by_menu(&mut self, owner: ViewsOwner, cx: &mut Context<Self>) {
        let _database_id = owner.database();
        if self.view_menu.is_none() {
            self.toggle_view_menu(owner, cx);
        }
        self.show_view_menu_page(ViewMenuPage::GroupBy, cx);
    }

    /// "Group by": makes a board's columns from another property, as one
    /// undo step, then shows the menu's first page.
    fn set_board_group_by(
        &mut self,
        owner: ViewsOwner,
        view_id: ViewId,
        property: PropertyId,
        cx: &mut Context<Self>,
    ) {
        let _database_id = owner.database();
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.edit_views(owner, |views| {
            views.set_board_group_by(view_id, Some(property))
        }) {
            self.show_notice(error.to_string());
        }
        self.pane.table_scroll_x.remove(&owner);
        self.show_view_menu_page(ViewMenuPage::Main, cx);
    }

    /// A right click on a view's tab: opens its small menu there.
    pub(super) fn open_view_tab_menu(
        &mut self,
        owner: ViewsOwner,
        view: ViewId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.is_view_frozen(owner.database()) {
            return;
        }
        self.close_fields(cx);
        self.view_tab_menu = Some(ViewTabMenu {
            owner,
            view,
            position,
        });
        cx.notify();
    }

    /// "Rename" in a tab's menu: shows that view and opens the view menu,
    /// its name all selected.
    fn rename_view_from_tab(&mut self, cx: &mut Context<Self>) {
        let Some((owner, view_id)) = self
            .view_tab_menu
            .as_ref()
            .map(|menu| (menu.owner, menu.view))
        else {
            return;
        };
        self.close_view_tab_menu(cx);
        self.show_view(owner, view_id, cx);
        self.toggle_view_menu(owner, cx);
        if let Some(menu) = &mut self.view_menu {
            menu.name = TextField::all_selected(menu.name.text().to_string());
        }
    }

    /// Closes the menu of a view's tab. Returns `false` when it wasn't
    /// open.
    pub(super) fn close_view_tab_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if self.view_tab_menu.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Gives a view a typed name, as one undo step. A blank name or the
    /// same one changes nothing.
    fn rename_view(&mut self, owner: ViewsOwner, view_id: ViewId, typed_name: &str) {
        let new_name = typed_name.trim().to_string();
        let current_name = self
            .owner_view(owner, view_id)
            .map(|view| view.name.clone());
        if new_name.is_empty() || current_name.as_deref() == Some(new_name.as_str()) {
            return;
        }
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self
            .workspace
            .edit_views(owner, |views| views.rename_view(view_id, new_name))
        {
            self.show_notice(error.to_string());
        }
    }

    /// Closes the view menu, saving its name if it changed (and isn't
    /// blank), and the filter being typed.
    pub(super) fn close_view_menu(&mut self, cx: &mut Context<Self>) {
        self.commit_filter_value();
        let Some(menu) = self.view_menu.take() else {
            return;
        };
        cx.notify();
        // The menu that adds a view adds nothing unless a layout is chosen.
        if menu.page == ViewMenuPage::NewView {
            return;
        }
        self.rename_view(menu.owner, menu.view, menu.name.text());
    }

    /// Shows another page of the view menu, saving the filter being typed
    /// on the page it leaves.
    pub(super) fn show_view_menu_page(&mut self, page: ViewMenuPage, cx: &mut Context<Self>) {
        self.commit_filter_value();
        if let Some(menu) = &mut self.view_menu {
            menu.page = page;
            menu.filter_field = None;
        }
        cx.notify();
    }

    // --- Actions ----------------------------------------------------------------

    /// "Delete view": removes a view of a database, as one undo step. The
    /// core refuses to remove the last one; the menus show the button
    /// faded then. If it was shown, the first view is shown instead.
    pub(super) fn delete_view(
        &mut self,
        owner: ViewsOwner,
        view_id: ViewId,
        cx: &mut Context<Self>,
    ) {
        let _database_id = owner.database();
        self.close_view_tab_menu(cx);
        self.close_view_menu(cx);
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self
            .workspace
            .edit_views(owner, |views| views.remove_view(view_id))
        {
            self.show_notice(error.to_string());
        }
        self.pane.table_scroll_x.remove(&owner);
        cx.notify();
    }

    /// The icon square of the view menu: the icon picker for the view.
    fn change_view_icon(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(menu) = &self.view_menu else {
            return;
        };
        let target = IconTarget::View(menu.owner, menu.view);
        self.open_icon_picker_for(target, position, cx);
    }

    /// Hides a property in a view, or shows it again: one undo step. Used by
    /// "Property visibility" and by the property menu's "Hide".
    pub(super) fn set_property_hidden(
        &mut self,
        owner: ViewsOwner,
        view: ViewId,
        property: PropertyId,
        hidden: bool,
        cx: &mut Context<Self>,
    ) {
        let _database_id = owner.database();
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.edit_views(owner, |views| {
            views.set_property_hidden(view, property, hidden)
        }) {
            self.show_notice(error.to_string());
        }
        cx.notify();
    }

    /// "Property visibility": shows a hidden property, hides a shown one.
    fn toggle_property_visibility(&mut self, property: PropertyId, cx: &mut Context<Self>) {
        let Some(menu) = &self.view_menu else {
            return;
        };
        let (owner, view_id) = (menu.owner, menu.view);
        let is_shown = self
            .owner_view(owner, view_id)
            .is_some_and(|view| view.shows(property));
        self.set_property_hidden(owner, view_id, property, is_shown, cx);
    }

    /// "Layout type": lays the view out another way.
    fn set_view_layout(&mut self, layout: ViewLayout, cx: &mut Context<Self>) {
        let Some(menu) = &self.view_menu else {
            return;
        };
        let (owner, view_id) = (menu.owner, menu.view);
        let current_layout = self.owner_view(owner, view_id).map(|view| view.layout);
        // The same layout keeps its settings (a board keeps its grouping).
        let is_same_layout = current_layout.is_some_and(|current| {
            std::mem::discriminant(&current) == std::mem::discriminant(&layout)
        });
        if !is_same_layout {
            self.start_undo_step(EditKind::Other);
            if let Err(error) = self
                .workspace
                .edit_views(owner, |views| views.set_view_layout(view_id, layout))
            {
                self.show_notice(error.to_string());
            }
        }
        self.show_view_menu_page(ViewMenuPage::Main, cx);
    }

    /// Chooses how many rows the view shows at a time in a view block, as
    /// one undo step, then goes back to the menu's first page.
    fn set_view_row_limit(&mut self, row_limit: RowLimit, cx: &mut Context<Self>) {
        let Some(menu) = &self.view_menu else {
            return;
        };
        let (owner, view_id) = (menu.owner, menu.view);
        let current = self.owner_view(owner, view_id).map(|view| view.row_limit);
        if current != Some(row_limit) {
            self.start_undo_step(EditKind::Other);
            if let Err(error) = self
                .workspace
                .edit_views(owner, |views| views.set_row_limit(view_id, row_limit))
            {
                self.show_notice(error.to_string());
            }
        }
        // Choosing a number shows that many rows, even the one already set.
        self.forget_loaded_rows(owner);
        self.show_view_menu_page(ViewMenuPage::Main, cx);
    }

    /// Chooses where the view opens its rows' pages, as one undo step,
    /// then goes back to the menu's first page.
    fn set_view_page_opening(&mut self, page_opening: PageOpening, cx: &mut Context<Self>) {
        let Some(menu) = &self.view_menu else {
            return;
        };
        let (owner, view_id) = (menu.owner, menu.view);
        let current = self
            .owner_view(owner, view_id)
            .map(|view| view.page_opening);
        if current != Some(page_opening) {
            self.start_undo_step(EditKind::Other);
            if let Err(error) = self
                .workspace
                .edit_views(owner, |views| views.set_page_opening(view_id, page_opening))
            {
                self.show_notice(error.to_string());
            }
        }
        self.show_view_menu_page(ViewMenuPage::Main, cx);
    }

    /// Chooses how big the gallery's cards are, as one undo step, then
    /// goes back to the menu's first page.
    fn set_view_card_size(&mut self, card_size: CardSize, cx: &mut Context<Self>) {
        let Some(menu) = &self.view_menu else {
            return;
        };
        let (owner, view_id) = (menu.owner, menu.view);
        let current = self.owner_view(owner, view_id).map(|view| view.card_size);
        if current != Some(card_size) {
            self.start_undo_step(EditKind::Other);
            if let Err(error) = self
                .workspace
                .edit_views(owner, |views| views.set_card_size(view_id, card_size))
            {
                self.show_notice(error.to_string());
            }
        }
        self.show_view_menu_page(ViewMenuPage::Main, cx);
    }

    /// "Show database name" and "Colour columns": turns the view's
    /// setting on or off, as one undo step. The menu stays open.
    fn toggle_view_setting(&mut self, setting: ViewToggle, cx: &mut Context<Self>) {
        let Some(menu) = &self.view_menu else {
            return;
        };
        let (owner, view_id) = (menu.owner, menu.view);
        let Some((shows_database_name, colours_board_columns)) = self
            .owner_view(owner, view_id)
            .map(|view| (view.shows_database_name, view.colours_board_columns))
        else {
            return;
        };
        self.start_undo_step(EditKind::Other);
        let result = match setting {
            ViewToggle::DatabaseName => {
                let shows = !shows_database_name;
                self.workspace
                    .edit_views(owner, |views| views.set_shows_database_name(view_id, shows))
            }
            ViewToggle::ColourColumns => {
                let colours = !colours_board_columns;
                self.workspace.edit_views(owner, |views| {
                    views.set_colours_board_columns(view_id, colours)
                })
            }
        };
        if let Err(error) = result {
            self.show_notice(error.to_string());
        }
        cx.notify();
    }

    /// "Edit properties": closes the view menu and opens the property's
    /// menu in its place.
    fn edit_property_from_view_menu(&mut self, property: PropertyId, cx: &mut Context<Self>) {
        let Some(database_id) = self.view_menu.as_ref().map(|menu| menu.owner) else {
            return;
        };
        self.close_view_menu(cx);
        self.open_property_menu(database_id, property, cx);
        if let Some(property_menu) = &mut self.property_menu {
            property_menu.opened_from_view_menu = true;
        }
    }

    // --- Drawing ------------------------------------------------------------------

    /// The open view menu, `None` when it is closed or its view was removed
    /// meanwhile (undo).
    pub(super) fn render_view_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.view_menu.as_ref()?;
        let owner = menu.owner;
        let database = self.workspace.database(owner.database())?;
        let view = self.owner_view(owner, menu.view)?;
        let panel = menu::panel("view-menu", cx)
            .debug_selector(|| "view-menu".to_string())
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| editor.close_view_menu(cx)))
            // The menu hides the page from the mouse, so the page's own
            // handlers don't see a property being dragged over it.
            .on_mouse_move(cx.listener(|editor, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    editor.update_column_drag(event.position, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|editor, _, _, cx| {
                    editor.finish_column_drag(cx);
                }),
            );
        let hover_key = |line: usize| ("view-menu", line);

        let panel = match menu.page {
            ViewMenuPage::Main => {
                let layout_type = menu::button(
                    "view-layout-type",
                    "icons/table.svg",
                    "Layout type",
                    Shortcut::Submenu,
                    cx,
                )
                .debug_selector(|| "view-layout-type".to_string())
                .on_click(cx.listener(|editor, _, _, cx| {
                    editor.show_view_menu_page(ViewMenuPage::LayoutType, cx)
                }));
                // A board's grouping, right under its layout.
                let group_by_name = match view.layout {
                    ViewLayout::Board { group_by } => Some(
                        group_by
                            .and_then(|property| database.source().property(property))
                            .map_or("None".to_string(), |property| property.name.clone()),
                    ),
                    _ => None,
                };
                let group_by_line = group_by_name.map(|name| {
                    let line = menu::button(
                        "view-group-by",
                        "icons/square-kanban.svg",
                        format!("Group by: {name}"),
                        Shortcut::Submenu,
                        cx,
                    )
                    .debug_selector(|| "view-group-by".to_string())
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.show_view_menu_page(ViewMenuPage::GroupBy, cx)
                    }));
                    self.with_menu_hover(line, hover_key(6), cx)
                });
                // Where a row's page opens, in every layout.
                let page_opening_line = {
                    let line = menu::button(
                        "view-page-opening",
                        "icons/app-window.svg",
                        format!("Open pages in: {}", page_opening_name(view.page_opening)),
                        Shortcut::Submenu,
                        cx,
                    )
                    .debug_selector(|| "view-page-opening".to_string())
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.show_view_menu_page(ViewMenuPage::PageOpening, cx)
                    }));
                    self.with_menu_hover(line, hover_key(42), cx)
                };
                // A gallery's cards come in three sizes.
                let card_size_line = matches!(view.layout, ViewLayout::Gallery).then(|| {
                    let line = menu::button(
                        "view-card-size",
                        "icons/layout-grid.svg",
                        format!("Card size: {}", card_size_name(view.card_size)),
                        Shortcut::Submenu,
                        cx,
                    )
                    .debug_selector(|| "view-card-size".to_string())
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.show_view_menu_page(ViewMenuPage::CardSize, cx)
                    }));
                    self.with_menu_hover(line, hover_key(9), cx)
                });
                let tick = |is_on: bool| {
                    if is_on {
                        Shortcut::Hint("✓")
                    } else {
                        Shortcut::None
                    }
                };
                // A board's columns take their option's colour, or not.
                let colour_columns_line =
                    matches!(view.layout, ViewLayout::Board { .. }).then(|| {
                        let line = menu::button(
                            "view-colour-columns",
                            "icons/palette.svg",
                            "Colour columns",
                            tick(view.colours_board_columns),
                            cx,
                        )
                        .debug_selector(|| "view-colour-columns".to_string())
                        .on_click(cx.listener(|editor, _, _, cx| {
                            editor.toggle_view_setting(ViewToggle::ColourColumns, cx)
                        }));
                        self.with_menu_hover(line, hover_key(40), cx)
                    });
                // A view block may hide its database's name.
                let database_name_line = matches!(owner, ViewsOwner::Block { .. }).then(|| {
                    let line = menu::button(
                        "view-database-name",
                        "icons/type.svg",
                        "Show database name",
                        tick(view.shows_database_name),
                        cx,
                    )
                    .debug_selector(|| "view-database-name".to_string())
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.toggle_view_setting(ViewToggle::DatabaseName, cx)
                    }));
                    self.with_menu_hover(line, hover_key(41), cx)
                });
                // In a page, a view shows its rows a few at a time.
                let row_limit_line = matches!(owner, ViewsOwner::Block { .. }).then(|| {
                    let line = menu::button(
                        "view-row-limit",
                        "icons/list.svg",
                        format!("Rows shown: {}", view.row_limit.rows()),
                        Shortcut::Submenu,
                        cx,
                    )
                    .debug_selector(|| "view-row-limit".to_string())
                    .on_click(cx.listener(|editor, _, _, cx| {
                        editor.show_view_menu_page(ViewMenuPage::RowLimit, cx)
                    }));
                    self.with_menu_hover(line, hover_key(8), cx)
                });
                let property_visibility = menu::button(
                    "view-property-visibility",
                    "icons/eye.svg",
                    "Property visibility",
                    Shortcut::Submenu,
                    cx,
                )
                .debug_selector(|| "view-property-visibility".to_string())
                .on_click(cx.listener(|editor, _, _, cx| {
                    editor.show_view_menu_page(ViewMenuPage::PropertyVisibility, cx)
                }));
                let edit_properties = menu::button(
                    "view-edit-properties",
                    "icons/square-pen.svg",
                    "Edit properties",
                    Shortcut::Submenu,
                    cx,
                )
                .debug_selector(|| "view-edit-properties".to_string())
                .on_click(cx.listener(|editor, _, _, cx| {
                    editor.show_view_menu_page(ViewMenuPage::EditProperties, cx)
                }));
                let filter = menu::button(
                    "view-filters-page",
                    "icons/filter.svg",
                    "Filter",
                    Shortcut::Submenu,
                    cx,
                )
                .debug_selector(|| "view-filters-page".to_string())
                .on_click(cx.listener(|editor, _, _, cx| {
                    editor.show_view_menu_page(ViewMenuPage::Filters, cx)
                }));
                let sort = menu::button(
                    "view-sort-page",
                    "icons/arrow-up-down.svg",
                    "Sort",
                    Shortcut::Submenu,
                    cx,
                )
                .debug_selector(|| "view-sort-page".to_string())
                .on_click(cx.listener(|editor, _, _, cx| {
                    editor.show_view_menu_page(ViewMenuPage::Sort, cx)
                }));
                let name_field = menu.name.render(menu::name_box(cx), "View name", cx);
                let icon_square =
                    menu::icon_square("view-icon", view_icon(view, theme::MENU_ICON_SIZE, cx), cx)
                        .debug_selector(|| "view-icon".to_string())
                        .on_click(cx.listener(|editor, _, window, cx| {
                            editor.change_view_icon(window.mouse_position(), cx)
                        }));
                let can_delete = self
                    .workspace
                    .views(owner)
                    .is_some_and(|views| views.len() > 1);
                let view_id = view.id;
                // The same lock as the button of the database's page; it
                // works from a view block too, as the lock is the
                // database's.
                let database_id = owner.database();
                let is_locked = self.is_database_locked(database_id);
                let lock_database = menu::button(
                    "lock-database",
                    if is_locked {
                        "icons/lock-open.svg"
                    } else {
                        "icons/lock.svg"
                    },
                    if is_locked {
                        "Unlock database"
                    } else {
                        "Lock database"
                    },
                    Shortcut::None,
                    cx,
                )
                .debug_selector(|| "lock-database".to_string())
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.close_view_menu(cx);
                    editor.toggle_database_lock(database_id, cx);
                }));
                let delete_view = if can_delete {
                    let button = menu::destructive_button(
                        "delete-view",
                        "icons/trash-2.svg",
                        "Delete view",
                        Shortcut::None,
                        self.menu_hover_amount(hover_key(3)) >= 1.,
                        cx,
                    )
                    .debug_selector(|| "delete-view".to_string())
                    .on_click(
                        cx.listener(move |editor, _, _, cx| editor.delete_view(owner, view_id, cx)),
                    );
                    self.with_menu_hover(button, hover_key(3), cx)
                        .into_any_element()
                } else {
                    // The last view of a database can't be removed.
                    menu::disabled_button("icons/trash-2.svg", "Delete view", Shortcut::None, cx)
                        .debug_selector(|| "delete-view-disabled".to_string())
                        .into_any_element()
                };
                panel
                    .when(!is_locked, |panel| {
                        panel.child(menu::name_header(icon_square, name_field))
                    })
                    .when(!is_locked, |panel| {
                        panel
                            .child(menu::title("View settings", cx))
                            .child(
                                menu::group()
                                    .child(self.with_menu_hover(layout_type, hover_key(0), cx))
                                    .children(group_by_line)
                                    .child(page_opening_line)
                                    .children(card_size_line)
                                    .children(colour_columns_line)
                                    .children(row_limit_line)
                                    .children(database_name_line)
                                    .child(self.with_menu_hover(
                                        property_visibility,
                                        hover_key(1),
                                        cx,
                                    ))
                                    .child(self.with_menu_hover(filter, hover_key(5), cx))
                                    .child(self.with_menu_hover(sort, hover_key(4), cx))
                                    .child(menu::disabled_button(
                                        "icons/palette.svg",
                                        "Conditional Colour",
                                        Shortcut::Submenu,
                                        cx,
                                    )),
                            )
                            .child(menu::separator(cx))
                            .child(menu::title("Data source", cx))
                            .child(menu::group().child(self.with_menu_hover(
                                edit_properties,
                                hover_key(2),
                                cx,
                            )))
                            .child(menu::separator(cx))
                    })
                    .child(
                        menu::group()
                            .child(self.with_menu_hover(lock_database, hover_key(10), cx))
                            .when(!is_locked, |group| group.child(delete_view)),
                    )
            }
            ViewMenuPage::NewView => {
                let name_field = menu.name.render(menu::name_box(cx), "View name", cx);
                let highlighted = menu.highlighted_layout;
                let layouts = OFFERED_LAYOUTS
                    .iter()
                    .enumerate()
                    .map(|(index, &(label, icon, layout))| {
                        menu::button(("new-view", index), icon, label, Shortcut::None, cx)
                            .debug_selector(move || format!("new-view-{}", label.to_lowercase()))
                            .when(index == highlighted, |line| {
                                line.bg(theme::palette(cx).hover)
                            })
                            .on_hover(cx.listener(move |editor, is_hovered: &bool, _, cx| {
                                if *is_hovered {
                                    editor.hover_new_view_layout(index, cx);
                                }
                            }))
                            .on_click(cx.listener(move |editor, _, _, cx| {
                                editor.add_view_from_menu(layout, cx)
                            }))
                    })
                    .collect::<Vec<_>>();
                panel
                    .child(menu::group().p(px(4.)).child(name_field))
                    .child(menu::separator(cx))
                    .child(menu::group().children(layouts))
            }
            ViewMenuPage::RowLimit => {
                let back_line = self.view_menu_back_line("Rows shown", cx);
                let lines = RowLimit::ALL.iter().enumerate().map(|(index, &row_limit)| {
                    let tick = if row_limit == view.row_limit {
                        Shortcut::Hint("✓")
                    } else {
                        Shortcut::None
                    };
                    let rows = row_limit.rows();
                    let line =
                        menu::button(
                            ("view-row-limit-choice", index),
                            "icons/list.svg",
                            format!("{rows} rows"),
                            tick,
                            cx,
                        )
                        .debug_selector(move || format!("view-row-limit-{rows}"))
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.set_view_row_limit(row_limit, cx)
                        }));
                    self.with_menu_hover(line, hover_key(20 + index), cx)
                        .into_any_element()
                });
                panel.child(back_line).child(menu::group().children(lines))
            }
            ViewMenuPage::PageOpening => {
                let back_line = self.view_menu_back_line("Open pages in", cx);
                let lines = PAGE_OPENINGS
                    .iter()
                    .enumerate()
                    .map(|(index, &page_opening)| {
                        let tick = if page_opening == view.page_opening {
                            Shortcut::Hint("✓")
                        } else {
                            Shortcut::None
                        };
                        let name = page_opening_name(page_opening);
                        let line = menu::button(
                            ("view-page-opening-choice", index),
                            "icons/app-window.svg",
                            name,
                            tick,
                            cx,
                        )
                        .debug_selector(move || {
                            format!(
                                "view-page-opening-{}",
                                name.to_lowercase().replace(' ', "-")
                            )
                        })
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.set_view_page_opening(page_opening, cx)
                        }));
                        self.with_menu_hover(line, hover_key(50 + index), cx)
                            .into_any_element()
                    });
                panel.child(back_line).child(menu::group().children(lines))
            }
            ViewMenuPage::CardSize => {
                let back_line = self.view_menu_back_line("Card size", cx);
                let lines = CARD_SIZES.iter().enumerate().map(|(index, &card_size)| {
                    let tick = if card_size == view.card_size {
                        Shortcut::Hint("✓")
                    } else {
                        Shortcut::None
                    };
                    let name = card_size_name(card_size);
                    let line =
                        menu::button(
                            ("view-card-size-choice", index),
                            "icons/layout-grid.svg",
                            name,
                            tick,
                            cx,
                        )
                        .debug_selector(move || format!("view-card-size-{}", name.to_lowercase()))
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.set_view_card_size(card_size, cx)
                        }));
                    self.with_menu_hover(line, hover_key(30 + index), cx)
                        .into_any_element()
                });
                panel.child(back_line).child(menu::group().children(lines))
            }
            ViewMenuPage::LayoutType => {
                let back_line = self.view_menu_back_line("Layout type", cx);
                let layouts = LAYOUTS
                    .iter()
                    .enumerate()
                    .map(|(index, &(label, icon, layout))| match layout {
                        Some(layout) => {
                            let is_shown_layout = std::mem::discriminant(&layout)
                                == std::mem::discriminant(&view.layout);
                            let tick = if is_shown_layout {
                                Shortcut::Hint("✓")
                            } else {
                                Shortcut::None
                            };
                            let line = menu::button(("view-layout", index), icon, label, tick, cx)
                                .debug_selector(move || {
                                    format!("view-layout-{}", label.to_lowercase())
                                })
                                .on_click(cx.listener(move |editor, _, _, cx| {
                                    editor.set_view_layout(layout, cx)
                                }));
                            self.with_menu_hover(line, hover_key(10 + index), cx)
                                .into_any_element()
                        }
                        None => menu::disabled_button(icon, label, Shortcut::Hint("Soon"), cx)
                            .into_any_element(),
                    });
                panel
                    .child(back_line)
                    .child(menu::group().children(layouts))
            }
            ViewMenuPage::PropertyVisibility => {
                let back_line = self.view_menu_back_line("Property visibility", cx);
                let drop_place = self.column_drop_place(ColumnDragSurface::Menu, owner);
                let view_id = view.id;
                let line_bounds = self.pane.column_drag_bounds.clone();
                let ordered: Vec<&Property> = database.source().ordered_properties(view).collect();
                let last_line = ordered.len().saturating_sub(1);
                let lines = ordered.into_iter().enumerate().map(|(index, property)| {
                    let property_id = property.id;
                    let is_shown = view.shows(property_id);
                    let eye = svg()
                        .path(if is_shown {
                            "icons/eye.svg"
                        } else {
                            "icons/eye-off.svg"
                        })
                        .size(px(theme::MENU_ICON_SIZE))
                        .flex_none()
                        .text_color(theme::palette(cx).text_muted);
                    if property.kind == PropertyType::Title {
                        // Every view shows the title, and it stays first.
                        return menu::button_with_icon(
                            ("view-visibility", index),
                            property_icon_of(property, theme::MENU_ICON_SIZE, cx),
                            property.name.clone(),
                            Shortcut::None,
                            cx,
                        )
                        .opacity(theme::MENU_DISABLED_OPACITY)
                        .child(eye)
                        .into_any_element();
                    }
                    // The handle left of the name: a press on it can become
                    // a drag of the property's place.
                    let handle = div()
                        .id(("view-property-handle", index))
                        .debug_selector(move || format!("view-property-handle-{index}"))
                        .flex_none()
                        .cursor(CursorStyle::OpenHand)
                        .child(
                            svg()
                                .path("icons/drag-handle.svg")
                                .w(px(theme::DRAG_HANDLE_DOTS_WIDTH))
                                .h(px(theme::DRAG_HANDLE_DOTS_HEIGHT))
                                .text_color(theme::palette(cx).icon),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |editor, event: &MouseDownEvent, _, _| {
                                editor.start_column_drag(
                                    ColumnDragSurface::Menu,
                                    owner,
                                    view_id,
                                    property_id,
                                    event,
                                );
                            }),
                        );
                    let icon = div()
                        .flex()
                        .items_center()
                        .gap(px(theme::MENU_HANDLE_GAP))
                        .child(handle)
                        .child(property_icon_of(property, theme::MENU_ICON_SIZE, cx));
                    // The line showing where a dragged property would land:
                    // above this line, or under the last one.
                    let drop_above = drop_place == Some(DropPlace::Before(property_id));
                    let drop_below = drop_place == Some(DropPlace::Last) && index == last_line;
                    let drop_line = |at_top: bool| {
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .when(at_top, |line| line.top(px(-1.5)))
                            .when(!at_top, |line| line.bottom(px(-1.5)))
                            .h(px(theme::COLUMN_DROP_LINE_WIDTH))
                            .rounded(px(2.))
                            .bg(theme::palette(cx).accent)
                    };
                    let bounds_of_lines = line_bounds.clone();
                    let line = menu::button_with_icon(
                        ("view-visibility", index),
                        icon,
                        property.name.clone(),
                        Shortcut::None,
                        cx,
                    )
                    .relative()
                    .debug_selector(move || format!("view-visibility-{index}"))
                    .when(self.is_column_dragged(owner, property_id), |line| {
                        line.opacity(0.4)
                    })
                    .when(drop_above, |line| line.child(drop_line(true)))
                    .when(drop_below, |line| line.child(drop_line(false)))
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                bounds_of_lines.borrow_mut().push((
                                    ColumnDragSurface::Menu,
                                    owner,
                                    property_id,
                                    bounds,
                                ))
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(eye)
                    .on_click(cx.listener(move |editor, _, _, cx| {
                        if editor.press_became_column_drag() {
                            return;
                        }
                        editor.toggle_property_visibility(property_id, cx)
                    }));
                    self.with_menu_hover(line, hover_key(100 + index), cx)
                        .into_any_element()
                });
                panel.child(back_line).child(menu::group().children(lines))
            }
            ViewMenuPage::EditProperties => {
                let back_line = self.view_menu_back_line("Edit properties", cx);
                let lines =
                    database
                        .source()
                        .properties()
                        .iter()
                        .enumerate()
                        .map(|(index, property)| {
                            let property_id = property.id;
                            let line = menu::button_with_icon(
                                ("view-edit-property", index),
                                property_icon_of(property, theme::MENU_ICON_SIZE, cx),
                                property.name.clone(),
                                Shortcut::Submenu,
                                cx,
                            )
                            .debug_selector(move || format!("view-edit-property-{index}"))
                            .on_click(cx.listener(
                                move |editor, _, _, cx| {
                                    editor.edit_property_from_view_menu(property_id, cx)
                                },
                            ));
                            self.with_menu_hover(line, hover_key(100 + index), cx)
                                .into_any_element()
                        });
                panel.child(back_line).child(menu::group().children(lines))
            }
            ViewMenuPage::Sort => {
                let back_line = self.view_menu_back_line("Sort", cx);
                let sections = self.render_sort_page(menu.owner, database, view, cx);
                panel.child(back_line).children(sections)
            }
            ViewMenuPage::GroupBy => {
                let back_line = self.view_menu_back_line("Group by", cx);
                let current = match view.layout {
                    ViewLayout::Board { group_by } => group_by,
                    _ => None,
                };
                let _database_id = menu.owner;
                let view_id = view.id;
                let lines = database
                    .source()
                    .properties()
                    .iter()
                    .enumerate()
                    .filter(|(_, property)| atelier_core::can_group_by(&property.kind))
                    .map(|(index, property)| {
                        let property_id = property.id;
                        let tick = if current == Some(property_id) {
                            Shortcut::Hint("✓")
                        } else {
                            Shortcut::None
                        };
                        let line = menu::button_with_icon(
                            ("view-group-by-property", index),
                            property_icon_of(property, theme::MENU_ICON_SIZE, cx),
                            property.name.clone(),
                            tick,
                            cx,
                        )
                        .debug_selector(move || format!("view-group-by-{index}"))
                        .on_click(cx.listener(move |editor, _, _, cx| {
                            editor.set_board_group_by(owner, view_id, property_id, cx)
                        }));
                        self.with_menu_hover(line, hover_key(100 + index), cx)
                            .into_any_element()
                    });
                panel.child(back_line).child(menu::group().children(lines))
            }
            ViewMenuPage::Filters => {
                let back_line = self.view_menu_back_line("Filter", cx);
                let sections = self.render_filters_page(menu.owner, database, view, cx);
                panel.child(back_line).children(sections)
            }
            ViewMenuPage::FilterEdit(position) => {
                let sections = self.render_filter_edit_page(menu, database, view, position, cx);
                panel.children(sections)
            }
        };
        Some(menu::fade_in("view-menu-fade", panel).into_any_element())
    }

    /// The menu of a right click on a view's tab: for a view block, "Push
    /// to data source" and "Change source"; then "Delete view", faded for
    /// the last view.
    pub(super) fn render_view_tab_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.view_tab_menu.as_ref()?;
        let (owner, view_id, position) = (menu.owner, menu.view, menu.position);
        self.owner_view(owner, view_id)?;
        let panel = menu::panel("view-tab-menu", cx)
            .debug_selector(|| "view-tab-menu".to_string())
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.close_view_tab_menu(cx);
            }));
        let wrap = |panel: gpui::Stateful<gpui::Div>| {
            Some(
                menu::at_position(position, menu::fade_in("view-tab-menu-fade", panel))
                    .into_any_element(),
            )
        };
        let rename = menu::button(
            "view-tab-rename",
            "icons/pencil-line.svg",
            "Rename",
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "view-tab-rename".to_string())
        .on_click(cx.listener(|editor, _, _, cx| editor.rename_view_from_tab(cx)));
        let rename = self.with_menu_hover(rename, ("view-tab-menu", 3), cx);
        let delete_view = if self.workspace.views(owner)?.len() > 1 {
            let button = menu::destructive_button(
                "view-tab-delete",
                "icons/trash-2.svg",
                "Delete view",
                Shortcut::None,
                self.menu_hover_amount(("view-tab-menu", 0)) >= 1.,
                cx,
            )
            .debug_selector(|| "view-tab-delete".to_string())
            .on_click(cx.listener(move |editor, _, _, cx| editor.delete_view(owner, view_id, cx)));
            self.with_menu_hover(button, ("view-tab-menu", 0), cx)
                .into_any_element()
        } else {
            menu::disabled_button("icons/trash-2.svg", "Delete view", Shortcut::None, cx)
                .debug_selector(|| "view-tab-delete-disabled".to_string())
                .into_any_element()
        };
        // A view block's view can be added to its database (ADR 0023).
        let push_view = matches!(owner, ViewsOwner::Block { .. }).then(|| {
            let button = menu::button(
                "view-tab-push",
                "icons/arrow-up.svg",
                "Push to data source",
                Shortcut::None,
                cx,
            )
            .debug_selector(|| "view-tab-push".to_string())
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.push_view_to_data_source(owner, view_id, cx);
            }));
            self.with_menu_hover(button, ("view-tab-menu", 1), cx)
                .into_any_element()
        });
        // A view block can show another database.
        let change_source = match owner {
            ViewsOwner::Block {
                page,
                block,
                database,
            } => {
                let button = menu::button(
                    "view-tab-change-source",
                    "icons/database.svg",
                    "Change source",
                    Shortcut::None,
                    cx,
                )
                .debug_selector(|| "view-tab-change-source".to_string())
                .on_click(cx.listener(move |editor, _, _, cx| {
                    editor.close_view_tab_menu(cx);
                    editor.open_page_palette(
                        PalettePurpose::ChangeSource {
                            page,
                            block,
                            database,
                        },
                        Some(position),
                        cx,
                    );
                }));
                Some(
                    self.with_menu_hover(button, ("view-tab-menu", 2), cx)
                        .into_any_element(),
                )
            }
            ViewsOwner::Database(_) | ViewsOwner::Element { .. } => None,
        };
        wrap(
            panel
                .child(menu::title("View", cx))
                .child(
                    menu::group()
                        .child(rename)
                        .children(push_view)
                        .children(change_source),
                )
                .child(menu::separator(cx))
                .child(menu::group().child(delete_view)),
        )
    }

    /// "Push to data source" (a right click on a view block's tab): adds a
    /// copy of the view to the database's own views, as one undo step.
    /// The block keeps its view.
    fn push_view_to_data_source(
        &mut self,
        owner: ViewsOwner,
        view_id: ViewId,
        cx: &mut Context<Self>,
    ) {
        self.close_view_tab_menu(cx);
        self.start_undo_step(EditKind::Other);
        if let Err(error) = self.workspace.push_view_to_data_source(owner, view_id) {
            self.show_notice(error.to_string());
        }
        cx.notify();
    }

    /// The first line of a sub-page: back to the menu's first page.
    fn view_menu_back_line(&self, title: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let line = menu::button(
            "view-menu-back",
            "icons/chevron-left.svg",
            title,
            Shortcut::None,
            cx,
        )
        .debug_selector(|| "view-menu-back".to_string())
        .on_click(
            cx.listener(|editor, _, _, cx| editor.show_view_menu_page(ViewMenuPage::Main, cx)),
        );
        div()
            .w_full()
            .child(self.with_menu_hover(line, ("view-menu", 99), cx))
            .into_any_element()
    }
}

/// A view setting the menu turns on or off with a click.
#[derive(Clone, Copy)]
enum ViewToggle {
    /// "Show database name", in a view block.
    DatabaseName,
    /// "Colour columns", in a board.
    ColourColumns,
}

/// Where the menu offers to open a view's pages.
pub(super) const PAGE_OPENINGS: [PageOpening; 3] = [
    PageOpening::SidePanel,
    PageOpening::Centre,
    PageOpening::FullPage,
];

/// A page opening's name in the menu.
pub(super) fn page_opening_name(page_opening: PageOpening) -> &'static str {
    match page_opening {
        PageOpening::SidePanel => "Side panel",
        PageOpening::Centre => "Centre",
        PageOpening::FullPage => "Full page",
    }
}

/// The card sizes the menu offers, smallest first.
const CARD_SIZES: [CardSize; 3] = [CardSize::Small, CardSize::Medium, CardSize::Large];

/// A card size's name in the menu.
fn card_size_name(card_size: CardSize) -> &'static str {
    match card_size {
        CardSize::Small => "Small",
        CardSize::Medium => "Medium",
        CardSize::Large => "Large",
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{Caret, PropertyType, ViewLayout, Workspace};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};
    use atelier_core::DocumentId;

    /// A "Books" database with an "Author" column and one row.
    fn books() -> (Workspace, DocumentId, PropertyId) {
        let mut workspace = Workspace::new();
        let books = workspace.create_database("Books");
        let author = workspace
            .add_property(books, "Author", PropertyType::Text)
            .unwrap();
        workspace.add_database_row(books, "Dune").unwrap();
        (workspace, books, author)
    }

    fn first_view_shows(
        editor: &gpui::Entity<Editor>,
        books: DocumentId,
        property: PropertyId,
        cx: &mut VisualTestContext,
    ) -> bool {
        editor.read_with(cx, |editor, _| {
            editor.workspace.database(books).unwrap().views()[0].shows(property)
        })
    }

    #[gpui::test]
    fn the_settings_button_opens_the_view_menu_and_renames_the_view(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-settings", cx);
        assert!(is_drawn("view-menu", cx));
        cx.simulate_keystrokes("secondary-a backspace");
        cx.simulate_input("My view");
        cx.simulate_keystrokes("enter");
        assert!(!is_drawn("view-menu", cx), "Enter closes the menu");
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(database.views()[0].name, "My view");
        });
    }

    #[gpui::test]
    fn rename_in_a_tab_menu_opens_the_view_menu_on_the_name(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let first_name = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor.workspace.database(books).unwrap().views()[0]
                    .name
                    .clone()
            })
        };
        let old_name = first_name(&editor, cx);
        right_click("view-tab-0", cx);
        click("view-tab-rename", cx);
        assert!(!is_drawn("view-tab-menu", cx));
        assert!(is_drawn("view-layout-type", cx), "the view menu is open");
        cx.simulate_input("Reading list");
        cx.simulate_keystrokes("enter");
        assert_eq!(first_name(&editor, cx), "Reading list");
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(first_name(&editor, cx), old_name);
        assert!(is_drawn("toast", cx), "the undo is said");
    }

    #[gpui::test]
    fn property_visibility_hides_and_shows_a_column(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-settings", cx);
        click("view-property-visibility", cx);
        click("view-visibility-1", cx);
        assert!(!first_view_shows(&editor, books, author, cx));
        assert!(!is_drawn("header-cell-1", cx), "the author column is gone");
        click("view-visibility-1", cx);
        assert!(first_view_shows(&editor, books, author, cx));
    }

    #[gpui::test]
    fn hide_in_the_property_menu_hides_the_column_and_undo_brings_it_back(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-1", cx);
        click("hide-property", cx);
        assert!(!first_view_shows(&editor, books, author, cx));
        assert!(is_drawn("property-menu", cx), "the menu stays open");
        click("hide-property", cx);
        assert!(first_view_shows(&editor, books, author, cx), "\"Show\"");
        click("hide-property", cx);
        cx.simulate_keystrokes("secondary-z");
        assert!(first_view_shows(&editor, books, author, cx));
    }

    #[gpui::test]
    fn duplicating_keeps_the_menu_open_and_the_toast_opens_the_copy(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let names = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor
                    .workspace
                    .database(books)
                    .unwrap()
                    .source()
                    .properties()
                    .iter()
                    .map(|property| property.name.clone())
                    .collect::<Vec<_>>()
            })
        };
        click("header-cell-1", cx);
        click("duplicate-property", cx);
        assert!(is_drawn("duplicate-property", cx), "the menu stays open");
        let names_after = names(&editor, cx);
        assert_eq!(names_after[2], format!("{} 1", names_after[1]));
        click("toast-action", cx);
        let edited = editor.read_with(cx, |editor, _| {
            let (owner, property) = editor.menu_target().expect("a property menu is open");
            editor
                .workspace
                .database(owner.database())
                .and_then(|database| database.source().property(property))
                .map(|property| property.name.clone())
        });
        assert_eq!(edited.as_ref(), Some(&names_after[2]));
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(6));
        cx.run_until_parked();
        assert!(!is_drawn("toast", cx), "a toast leaves by itself");
    }

    #[gpui::test]
    fn a_copied_property_is_pasted_after_the_menu_s_one(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let names = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor
                    .workspace
                    .database(books)
                    .unwrap()
                    .source()
                    .properties()
                    .iter()
                    .map(|property| property.name.clone())
                    .collect::<Vec<_>>()
            })
        };
        let before = names(&editor, cx);
        click("header-cell-1", cx);
        assert!(!is_drawn("paste-property", cx), "nothing is copied");
        click("copy-property", cx);
        assert!(!is_drawn("toast-action", cx), "only a duplicate has it");
        click("paste-property", cx);
        assert!(is_drawn("paste-property", cx), "the menu stays open");
        assert_eq!(names(&editor, cx)[2], format!("{} 1", before[1]));
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(names(&editor, cx), before);
    }

    #[gpui::test]
    fn deleting_from_a_header_opens_no_other_menu(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-1", cx);
        click("delete-property", cx);
        assert!(!is_drawn("property-menu", cx));
        assert!(!is_drawn("view-menu", cx));
    }

    #[gpui::test]
    fn the_new_property_menu_pastes_the_copied_property_last(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        let names = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                editor
                    .workspace
                    .database(books)
                    .unwrap()
                    .source()
                    .properties()
                    .iter()
                    .map(|property| property.name.clone())
                    .collect::<Vec<_>>()
            })
        };
        let before = names(&editor, cx);
        click("add-property", cx);
        assert!(!is_drawn("paste-new-property", cx), "nothing is copied");
        cx.simulate_keystrokes("escape");
        click("header-cell-1", cx);
        click("copy-property", cx);
        cx.simulate_keystrokes("escape");
        click("add-property", cx);
        click("paste-new-property", cx);
        assert_eq!(names(&editor, cx).last(), Some(&format!("{} 1", before[1])));
        assert!(is_drawn("copy-property", cx), "its menu is open");
    }

    #[gpui::test]
    fn the_title_menu_offers_neither_hide_nor_delete(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-0", cx);
        assert!(is_drawn("copy-property", cx));
        assert!(!is_drawn("hide-property", cx));
        assert!(!is_drawn("delete-property", cx));
    }

    #[gpui::test]
    fn the_property_menu_opens_centred_under_its_header_cell(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
        click("header-cell-1", cx);
        cx.run_until_parked();
        let cell = cx.debug_bounds("header-cell-1").unwrap();
        let menu = cx.debug_bounds("property-menu").unwrap();
        assert_eq!(
            menu.top() - cell.bottom(),
            gpui::px(crate::theme::HEADER_MENU_GAP),
            "a small gap between {cell:?} and {menu:?}"
        );
        assert!(
            (menu.center().x - cell.center().x).abs() < gpui::px(1.),
            "{menu:?} is centred under {cell:?}"
        );
    }

    #[gpui::test]
    fn copy_puts_the_property_name_in_the_clipboard(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (_, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-1", cx);
        click("copy-property", cx);
        let clipboard = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
        assert_eq!(clipboard.text().as_deref(), Some("Author"));
    }

    #[gpui::test]
    fn edit_properties_opens_the_property_menu_under_the_settings_button(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-settings", cx);
        click("view-edit-properties", cx);
        click("view-edit-property-1", cx);
        assert!(!is_drawn("view-menu", cx));
        assert!(is_drawn("property-menu", cx));
        editor.read_with(cx, |editor, _| {
            let menu = editor.property_menu.as_ref().unwrap();
            assert_eq!(menu.property, Some(author));
            assert!(menu.opened_from_view_menu);
        });
        click("property-menu-back", cx);
        assert!(!is_drawn("property-menu", cx));
        assert!(is_drawn("view-edit-property-1", cx), "back to the list");
        click("view-menu-back", cx);
        assert!(is_drawn("view-layout-type", cx), "then to the first page");
    }

    #[gpui::test]
    fn layout_type_keeps_the_table(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-settings", cx);
        click("view-layout-type", cx);
        assert!(is_drawn("view-menu-back", cx));
        click("view-menu-back", cx);
        assert!(is_drawn("view-layout-type", cx));
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert_eq!(database.views()[0].layout, ViewLayout::Table);
        });
    }

    fn right_click(selector: &'static str, cx: &mut VisualTestContext) {
        cx.run_until_parked();
        let center = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        cx.simulate_mouse_down(center, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(center, MouseButton::Right, Modifiers::none());
    }

    fn view_count(
        editor: &gpui::Entity<Editor>,
        books: DocumentId,
        cx: &mut VisualTestContext,
    ) -> usize {
        editor.read_with(cx, |editor, _| {
            editor.workspace.database(books).unwrap().views().len()
        })
    }

    #[gpui::test]
    fn a_right_click_on_a_tab_deletes_its_view_and_undo_brings_it_back(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("add-view", cx);
        click("new-view-table", cx);
        assert_eq!(view_count(&editor, books, cx), 2);
        right_click("view-tab-1", cx);
        click("view-tab-delete", cx);
        assert_eq!(view_count(&editor, books, cx), 1);
        assert!(!is_drawn("view-tab-1", cx));
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(view_count(&editor, books, cx), 2);
    }

    #[gpui::test]
    fn the_last_view_cannot_be_deleted_from_its_tab(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        right_click("view-tab-0", cx);
        assert!(is_drawn("view-tab-delete-disabled", cx));
        assert!(!is_drawn("view-tab-delete", cx));
        click("view-tab-delete-disabled", cx);
        assert_eq!(view_count(&editor, books, cx), 1);
    }

    #[gpui::test]
    fn delete_view_in_the_view_menu_removes_the_shown_view(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-settings", cx);
        assert!(is_drawn("delete-view-disabled", cx), "only one view");
        cx.simulate_keystrokes("escape");
        click("add-view", cx);
        click("new-view-table", cx);
        click("view-settings", cx);
        click("delete-view", cx);
        assert_eq!(view_count(&editor, books, cx), 1);
        assert!(!is_drawn("view-menu", cx));
    }

    #[gpui::test]
    fn the_icon_square_gives_the_property_an_icon(cx: &mut TestAppContext) {
        let (workspace, books, author) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("header-cell-1", cx);
        click("property-icon", cx);
        cx.run_until_parked();
        assert!(editor.read_with(cx, |editor, _| editor.icon_picker.is_some()));
        cx.simulate_keystrokes("enter");
        let author_icon = |editor: &gpui::Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                let database = editor.workspace.database(books).unwrap();
                database.source().property(author).unwrap().icon.clone()
            })
        };
        assert!(author_icon(&editor, cx).is_some());
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(author_icon(&editor, cx), None);
    }

    #[gpui::test]
    fn the_icon_square_gives_the_view_an_icon(cx: &mut TestAppContext) {
        let (workspace, books, _) = books();
        let (editor, cx) = open_editor_on(cx, workspace, books, Caret::new(0, 0));
        click("view-settings", cx);
        click("view-icon", cx);
        cx.run_until_parked();
        assert!(editor.read_with(cx, |editor, _| editor.icon_picker.is_some()));
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let database = editor.workspace.database(books).unwrap();
            assert!(database.views()[0].icon.is_some());
        });
    }
}
