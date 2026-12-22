//! Editing a database cell in place, in the table or in the properties at
//! the top of a row's page, and the routing of the keyboard to text fields
//! outside the page (a cell, or the property menu's name).
//!
//! Clicking a text, number, URL, email or phone cell turns it into a text
//! field; clicking a select, multi-select or status cell opens a menu of
//! its options, with a filter to type in and "Create" for a new option.
//! Only one cell is edited at a time ([`CellEditor`]).
//!
//! While a field has the focus ([`Editor::has_focused_field`]), the
//! editor's actions and its text input (IME included) come here first. A
//! text cell is saved with Enter, Escape or a click elsewhere; an option is
//! saved as soon as it is chosen. Each save is one undo step.
//!
//! The rules (how typed text becomes a value) are in the core
//! (`Property::value_from_text`); this file only handles keys and drawing.

use std::ops::Range;

use atelier_core::{
    CalendarDate, DocumentId, EditKind, OptionColor, Property, PropertyId, PropertyType,
    PropertyValue, SelectOptionId, ViewsOwner,
};
use gpui::{
    AnyElement, ClipboardItem, Context, CursorStyle, Div, MouseButton, MouseMoveEvent, Window, div,
    prelude::*, px,
};

use super::Editor;
use super::option_drag::{OptionLine, listed_options, option_lines, status_group_name};
use super::page_history;
use super::settings::SettingsFocus;
use super::table::option_pill;
use super::text_field::{FieldKey, TextField};
use super::whiteboard_view::WhiteboardView;
use crate::theme;

/// The cell being edited, and what has been typed in it.
pub(super) struct CellEditor {
    /// The page (row) whose value is edited.
    pub(super) row: DocumentId,
    /// The property (column) edited.
    pub(super) property: PropertyId,
    /// Whether the cell is in the side panel: a row open in the panel can
    /// also be shown by the page beside it, and only the cell clicked is
    /// edited.
    in_panel: bool,
    /// For a text cell, its text; for an options cell, the menu's filter.
    field: TextField,
    /// The highlighted choice of an options menu.
    highlighted_choice: usize,
}

/// One line of an options menu.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum OptionChoice {
    /// An existing option: choosing it sets (or, if chosen, removes) it.
    Existing {
        id: SelectOptionId,
        name: String,
        color: OptionColor,
        is_chosen: bool,
    },
    /// "Create …": adds an option with the typed name, then chooses it.
    Create(String),
}

/// Colors given in turn to new options.
pub(super) const OPTION_COLORS: [OptionColor; 10] = [
    OptionColor::Default,
    OptionColor::Gray,
    OptionColor::Brown,
    OptionColor::Orange,
    OptionColor::Yellow,
    OptionColor::Green,
    OptionColor::Blue,
    OptionColor::Purple,
    OptionColor::Pink,
    OptionColor::Red,
];

/// The options of a property with their names and colors, in the order
/// they are listed (see [`listed_options`]).
pub(super) fn options_of(kind: &PropertyType) -> Vec<(SelectOptionId, &str, OptionColor)> {
    listed_options(kind)
        .into_iter()
        .map(|option| (option.id, option.name, option.color))
        .collect()
}

/// Whether a property's cells are chosen from a list of options.
pub(super) fn has_options(kind: &PropertyType) -> bool {
    matches!(
        kind,
        PropertyType::Select { .. }
            | PropertyType::MultiSelect { .. }
            | PropertyType::Status { .. }
    )
}

/// The options a value points to.
fn chosen_options(value: Option<&PropertyValue>) -> Vec<SelectOptionId> {
    match value {
        Some(PropertyValue::Select(option) | PropertyValue::Status(option)) => vec![*option],
        Some(PropertyValue::MultiSelect(options)) => options.clone(),
        _ => Vec::new(),
    }
}

impl Editor {
    // --- The focused field ----------------------------------------------------

    /// Whether the keyboard goes to a field outside the page: the page
    /// palette, an edited cell, the property menu…
    pub(super) fn has_focused_field(&self) -> bool {
        self.page_palette.is_some()
            || self.workspace_name_field.is_some()
            || self.page_history_name_field().is_some()
            || self.whiteboard_field().is_some()
            || self.cell_editor.is_some()
            || self.table_cell_editing.is_some()
            || self.block_menu_search_is_typed()
            || self.property_menu.is_some()
            || self.view_menu.is_some()
            || self.link_editor.is_some()
            || self.image_link_editor.is_some()
            || self.cover_link_is_open()
            || self.equation_editor.is_some()
            || self.date_editor.is_some()
            || self.settings_panel.is_some()
            || self.shortcuts_list.is_some()
            || self.icon_picker.is_some()
    }

    /// Whether something is typed in the block menu's "Search actions".
    /// While it is empty, the keyboard's shortcuts (Delete, Cmd+C, Cmd+D…)
    /// still act on the selected blocks; only typing goes to the field.
    fn block_menu_search_is_typed(&self) -> bool {
        self.block_menu
            .as_ref()
            .is_some_and(|menu| !menu.search_field.text().is_empty())
    }

    /// Whether typed text goes to a field: a focused field, or the block
    /// menu's search, even empty.
    pub(super) fn typing_goes_to_field(&self) -> bool {
        self.has_focused_field() || self.block_menu.is_some()
    }

    /// The text field that receives typing, if any. The property menu's name
    /// only takes typing on its first page (its other pages are lists).
    fn focused_field(&self) -> Option<&TextField> {
        if let Some(page_palette) = &self.page_palette {
            return Some(&page_palette.search_field);
        }
        if let Some(workspace_name_field) = &self.workspace_name_field {
            return Some(workspace_name_field);
        }
        if let Some(version_name_field) = self.page_history_name_field() {
            return Some(version_name_field);
        }
        if let Some(whiteboard_field) = self.whiteboard_field() {
            return Some(whiteboard_field);
        }
        if let Some(block_menu) = &self.block_menu {
            return Some(&block_menu.search_field);
        }
        if let Some(link_editor) = &self.link_editor {
            return Some(&link_editor.field);
        }
        if let Some(image_link_editor) = &self.image_link_editor {
            return Some(&image_link_editor.field);
        }
        if let Some(picker) = self
            .cover_picker
            .as_ref()
            .filter(|picker| picker.tab == super::cover_picker::CoverPickerTab::Link)
        {
            return Some(&picker.link_field);
        }
        if let Some(equation_editor) = &self.equation_editor {
            return Some(&equation_editor.field);
        }
        if let Some(date_editor) = &self.date_editor {
            return Some(date_editor.field());
        }
        if let Some(settings_panel) = &self.settings_panel {
            return Some(match settings_panel.focus {
                SettingsFocus::Search => &settings_panel.search_field,
                SettingsFocus::ReminderTime => &settings_panel.reminder_time_field,
                SettingsFocus::DeviceName => &settings_panel.device_name_field,
            });
        }
        if let Some(shortcuts_list) = &self.shortcuts_list {
            return Some(&shortcuts_list.search_field);
        }
        if let Some(icon_picker) = &self.icon_picker {
            return Some(&icon_picker.search_field);
        }
        if let Some(view_menu) = &self.view_menu {
            return view_menu.name_field();
        }
        match &self.property_menu {
            Some(menu) => menu.name_field(),
            None => self
                .cell_editor
                .as_ref()
                .map(|cell_editor| &cell_editor.field)
                .or_else(|| Some(self.table_cell_editing.as_ref()?.field())),
        }
    }

    /// The same field, to change it.
    pub(super) fn focused_field_mut(&mut self) -> Option<&mut TextField> {
        if let Some(page_palette) = &mut self.page_palette {
            return Some(&mut page_palette.search_field);
        }
        if let Some(workspace_name_field) = &mut self.workspace_name_field {
            return Some(workspace_name_field);
        }
        if let Some(version_name_field) = self
            .page_history
            .as_mut()
            .and_then(page_history::PageHistory::name_field_mut)
        {
            return Some(version_name_field);
        }
        if let Some(whiteboard_field) = self
            .pane
            .whiteboard
            .as_mut()
            .and_then(WhiteboardView::field_mut)
        {
            return Some(whiteboard_field);
        }
        if let Some(block_menu) = &mut self.block_menu {
            return Some(&mut block_menu.search_field);
        }
        if let Some(link_editor) = &mut self.link_editor {
            return Some(&mut link_editor.field);
        }
        if let Some(image_link_editor) = &mut self.image_link_editor {
            return Some(&mut image_link_editor.field);
        }
        if let Some(picker) = self
            .cover_picker
            .as_mut()
            .filter(|picker| picker.tab == super::cover_picker::CoverPickerTab::Link)
        {
            return Some(&mut picker.link_field);
        }
        if let Some(equation_editor) = &mut self.equation_editor {
            return Some(&mut equation_editor.field);
        }
        if let Some(date_editor) = &mut self.date_editor {
            return Some(date_editor.field_mut());
        }
        if let Some(settings_panel) = &mut self.settings_panel {
            return Some(match settings_panel.focus {
                SettingsFocus::Search => &mut settings_panel.search_field,
                SettingsFocus::ReminderTime => &mut settings_panel.reminder_time_field,
                SettingsFocus::DeviceName => &mut settings_panel.device_name_field,
            });
        }
        if let Some(shortcuts_list) = &mut self.shortcuts_list {
            return Some(&mut shortcuts_list.search_field);
        }
        if let Some(icon_picker) = &mut self.icon_picker {
            return Some(&mut icon_picker.search_field);
        }
        if let Some(view_menu) = &mut self.view_menu {
            return view_menu.name_field_mut();
        }
        match &mut self.property_menu {
            Some(menu) => menu.name_field_mut(),
            None => self
                .cell_editor
                .as_mut()
                .map(|cell_editor| &mut cell_editor.field)
                .or_else(|| Some(self.table_cell_editing.as_mut()?.field_mut())),
        }
    }

    /// Sends an editing key to the focused field. Returns `false` (and does
    /// nothing) when no field has the focus: the key is then for the page.
    pub(super) fn field_key(&mut self, key: FieldKey, cx: &mut Context<Self>) -> bool {
        if !self.has_focused_field() {
            return false;
        }
        // Backspace in an empty options filter removes the last option
        // chosen.
        if key == FieldKey::Backspace && self.property_menu.is_none() && self.remove_last_option(cx)
        {
            return true;
        }
        // Backspace in the search's empty field removes its filter.
        if key == FieldKey::Backspace && self.remove_omnisearch_filter(cx) {
            return true;
        }
        self.date_panel_before_typing();
        if let Some(field) = self.focused_field_mut() {
            field.apply(key);
        }
        self.date_panel_after_typing();
        if let Some(cell_editor) = &mut self.cell_editor {
            cell_editor.highlighted_choice = 0;
        }
        self.restart_block_menu_highlight();
        self.restart_page_palette_highlight();
        cx.notify();
        true
    }

    /// Enter in a field.
    pub(super) fn field_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page_palette.is_some() {
            return self.choose_in_page_palette(None, window, cx);
        }
        if self.finish_renaming_workspace(cx) || self.finish_naming_page_version(cx) {
            return;
        }
        if self.finish_renaming_whiteboard() {
            return cx.notify();
        }
        if self.confirm_image_address(cx)
            || self.finish_renaming_scene(cx)
            || self.board_text_enter(cx)
        {
            return;
        }
        if self.pick_highlighted_block_menu_line(cx) {
            return;
        }
        if self.link_editor.is_some() {
            return self.apply_link(cx);
        }
        if self.image_link_editor.is_some() {
            return self.apply_image_link(cx);
        }
        if self.cover_link_is_open() {
            return self.apply_cover_link(cx);
        }
        if self.equation_editor.is_some() {
            return self.apply_equation(cx);
        }
        if self.date_editor.is_some() {
            return self.date_panel_enter(cx);
        }
        if self.settings_panel.is_some() {
            return self.apply_settings(cx);
        }
        if self.icon_picker.is_some() {
            return self.pick_highlighted_icon(cx);
        }
        if self.property_menu.is_some() {
            return self.close_property_menu(cx);
        }
        if let Some(menu) = &self.view_menu {
            // Enter in the menu that adds a view adds the highlighted layout.
            if menu.page == super::view_menu::ViewMenuPage::NewView {
                return self.add_highlighted_view(cx);
            }
            return self.close_view_menu(cx);
        }
        if self.table_cell_enter(cx) {
            return;
        }
        let highlighted = self
            .cell_editor
            .as_ref()
            .map_or(0, |cell_editor| cell_editor.highlighted_choice);
        let choices = self.option_choices();
        match choices.get(highlighted).or(choices.first()) {
            Some(choice) => self.pick_choice(choice.clone(), cx),
            None => {
                let next_row_owner = self.owner_adding_after_edited_title();
                self.finish_cell_edit(cx);
                // Typing rows one after another under a view block.
                if let Some(owner) = next_row_owner {
                    self.add_table_row_in_place(owner, cx);
                }
            }
        }
    }

    /// The view block whose new row's title is being typed: Enter there
    /// adds another row. `None` for any other cell.
    fn owner_adding_after_edited_title(&self) -> Option<ViewsOwner> {
        let cell_editor = self.cell_editor.as_ref()?;
        let (_, definition) = self.row_property(cell_editor.row, cell_editor.property)?;
        if definition.kind != PropertyType::Title {
            return None;
        }
        self.pane
            .kept_new_rows
            .iter()
            .find(|(_, rows)| rows.contains(&cell_editor.row))
            .map(|(&owner, _)| owner)
    }

    /// Escape in a field: saves it and closes it.
    pub(super) fn field_escape(&mut self, cx: &mut Context<Self>) {
        // A name being typed for a version is given up; the history window
        // stays.
        if self.cancel_naming_page_version(cx) {
            return;
        }
        if self.block_menu.is_some() {
            return self.escape_block_menu(cx);
        }
        // Escape is the one way to leave an equation without keeping it.
        if self.close_equation_editor(cx) {
            return;
        }
        self.close_fields(cx);
    }

    /// Up and Down while a field has the focus: move the highlight of an
    /// options menu.
    pub(super) fn field_move_highlight(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.move_board_caret(down, cx) {
            return;
        }
        if self.move_in_date_calendar(if down { 7 } else { -7 }, cx)
            || self.move_page_palette_highlight(down, cx)
            || self.move_icon_highlight(down, cx)
            || self.move_block_menu_highlight(down, cx)
            || self.move_new_view_highlight(down, cx)
            || self.move_table_caret(down, cx)
        {
            return;
        }
        let choice_count = self.option_choices().len();
        let Some(cell_editor) = &mut self.cell_editor else {
            return;
        };
        if choice_count == 0 {
            return;
        }
        cell_editor.highlighted_choice = if down {
            (cell_editor.highlighted_choice + 1) % choice_count
        } else {
            (cell_editor.highlighted_choice + choice_count - 1) % choice_count
        };
        cx.notify();
    }

    /// Cmd+C in a field.
    pub(super) fn field_copy(&mut self, cx: &mut Context<Self>) {
        if let Some(field) = self.focused_field() {
            let selected_text = field.text()[field.selected_range()].to_string();
            if !selected_text.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(selected_text));
            }
        }
    }

    /// Cmd+X in a field.
    pub(super) fn field_cut(&mut self, cx: &mut Context<Self>) {
        self.field_copy(cx);
        self.field_replace_text(None, "", false, cx);
    }

    /// Cmd+V in a field.
    pub(super) fn field_paste(&mut self, cx: &mut Context<Self>) {
        if let Some(pasted_text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.field_replace_text(None, &pasted_text, false, cx);
        }
    }

    /// Types `new_text` in the focused field, over `range` (the selection or
    /// composed text when `None`).
    pub(super) fn field_replace_text(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        marked: bool,
        cx: &mut Context<Self>,
    ) {
        self.date_panel_before_typing();
        if let Some(field) = self.focused_field_mut() {
            field.replace(range, new_text, marked);
        }
        self.date_panel_after_typing();
        if let Some(cell_editor) = &mut self.cell_editor {
            cell_editor.highlighted_choice = 0;
        }
        self.restart_block_menu_highlight();
        self.restart_page_palette_highlight();
        cx.notify();
    }

    /// Saves and closes every field: the edited cell and the property menu.
    /// Called before anything that leaves them (another page, undo, a click
    /// in the page).
    pub(super) fn close_fields(&mut self, cx: &mut Context<Self>) {
        self.close_page_palette(cx);
        self.finish_renaming_workspace(cx);
        if self.finish_renaming_whiteboard() {
            cx.notify();
        }
        self.finish_renaming_scene(cx);
        self.finish_board_text(cx);
        if let Some(view) = &mut self.pane.whiteboard {
            view.image_address = None;
        }
        self.close_block_menu(cx);
        self.close_preview_menu(cx);
        self.close_media_menu(cx);
        self.close_link_editor(cx);
        self.close_image_link_editor(cx);
        self.save_equation_field();
        self.close_date_editor(cx);
        self.close_settings(cx);
        self.close_shortcuts_list(cx);
        self.close_icon_picker(cx);
        self.close_cover_picker(cx);
        self.close_property_menu(cx);
        self.close_view_menu(cx);
        self.close_view_tab_menu(cx);
        self.finish_cell_edit(cx);
        self.finish_table_cell(cx);
    }

    // --- Text input (IME) -------------------------------------------------------

    /// The focused field's text, for the operating system's text input.
    pub(super) fn field_text(&self) -> &str {
        self.focused_field().map_or("", TextField::text)
    }

    /// The focused field's selection, in UTF-16 units, and whether it runs
    /// backwards.
    pub(super) fn field_selection_utf16(&self) -> (Range<usize>, bool) {
        match self.focused_field() {
            Some(field) => (
                field.range_to_utf16(&field.selected_range()),
                field.is_selection_reversed(),
            ),
            None => (0..0, false),
        }
    }

    /// The text being composed in the focused field, in UTF-16 units.
    pub(super) fn field_marked_range_utf16(&self) -> Option<Range<usize>> {
        let field = self.focused_field()?;
        Some(field.range_to_utf16(&field.marked_range()?))
    }

    /// The IME confirmed its text.
    pub(super) fn field_unmark(&mut self) {
        if let Some(field) = self.focused_field_mut() {
            field.unmark();
        }
    }

    /// A UTF-16 range of the focused field, in bytes.
    pub(super) fn field_range_from_utf16(&self, utf16_range: &Range<usize>) -> Range<usize> {
        self.focused_field()
            .map_or(0..0, |field| field.range_from_utf16(utf16_range))
    }

    /// A byte range of the focused field, in UTF-16 units.
    pub(super) fn field_range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.focused_field()
            .map_or(0..0, |field| field.range_to_utf16(range))
    }

    // --- Editing a cell -----------------------------------------------------------

    /// Whether this cell, in the pane in place, is the one being edited.
    pub(super) fn is_editing(&self, row: DocumentId, property: PropertyId) -> bool {
        self.is_editing_date_cell(row, property)
            || self.cell_editor.as_ref().is_some_and(|editor| {
                editor.row == row
                    && editor.property == property
                    && editor.in_panel == self.panel_in_place
            })
    }

    /// The database of a row and the definition of one of its properties.
    fn row_property(
        &self,
        row: DocumentId,
        property: PropertyId,
    ) -> Option<(DocumentId, Property)> {
        let database_id = self.workspace.info(row)?.parent?;
        let definition = self
            .workspace
            .database(database_id)?
            .source()
            .property(property)?
            .clone();
        Some((database_id, definition))
    }

    /// The value a row shows for a property, if its cell isn't empty.
    pub(super) fn shown_value(
        &self,
        row: DocumentId,
        property: PropertyId,
    ) -> Option<PropertyValue> {
        let database_id = self.workspace.info(row)?.parent?;
        let database = self.workspace.database(database_id)?;
        let values = self.workspace.property_values(row)?;
        database.source().visible_value(values, property).cloned()
    }

    /// Starts editing a cell (saving the field open before, if any). Cells
    /// that are not typed in or chosen from a menu (title, checkbox, times)
    /// are left alone.
    pub(super) fn start_cell_edit(
        &mut self,
        row: DocumentId,
        property: PropertyId,
        cx: &mut Context<Self>,
    ) {
        if self.is_editing(row, property) || self.is_read_only() {
            return;
        }
        self.close_fields(cx);
        let Some((_, definition)) = self.row_property(row, property) else {
            return;
        };
        // A date is chosen in the date panel, not typed in the cell.
        if definition.kind == PropertyType::Date {
            return self.open_cell_date_editor(row, property, cx);
        }
        let field = if has_options(&definition.kind) {
            TextField::default()
        } else if definition.kind == PropertyType::Title {
            let title = self
                .workspace
                .info(row)
                .map_or(String::new(), |info| info.title.clone());
            TextField::new(title)
        } else if definition.is_edited_as_text() {
            TextField::new(definition.text_for_editing(self.shown_value(row, property).as_ref()))
        } else {
            return;
        };
        self.slash_menu = None;
        self.cell_editor = Some(CellEditor {
            row,
            property,
            in_panel: self.panel_in_place,
            field,
            highlighted_choice: 0,
        });
        cx.notify();
    }

    /// Stops editing the cell, saving what was typed in a text cell (one
    /// undo step). A number that can't be read leaves the cell as it was.
    pub(super) fn finish_cell_edit(&mut self, cx: &mut Context<Self>) {
        let Some(cell_editor) = self.cell_editor.take() else {
            return;
        };
        cx.notify();
        let Some((_, definition)) = self.row_property(cell_editor.row, cell_editor.property) else {
            return;
        };
        if definition.kind == PropertyType::Title {
            return self.rename_row(cell_editor.row, cell_editor.field.text(), cx);
        }
        if !definition.is_edited_as_text() {
            return;
        }
        let new_value =
            match definition.value_from_text(cell_editor.field.text(), CalendarDate::today()) {
                Ok(new_value) => new_value,
                Err(error) => return self.show_notice(error.to_string()),
            };
        if new_value == self.shown_value(cell_editor.row, cell_editor.property) {
            return;
        }
        self.start_undo_step(EditKind::Other);
        let result = match new_value {
            Some(value) => {
                self.workspace
                    .set_property_value(cell_editor.row, cell_editor.property, value)
            }
            None => self
                .workspace
                .clear_property_value(cell_editor.row, cell_editor.property),
        };
        if let Err(error) = result {
            self.show_notice(error.to_string());
        }
    }

    /// A title typed in the table: becomes the row page's title, as one
    /// undo step. Nothing changes if it is the same.
    fn rename_row(&mut self, row: DocumentId, new_title: &str, cx: &mut Context<Self>) {
        let new_title = new_title.trim().to_string();
        let current_title = self.workspace.info(row).map(|info| info.title.clone());
        if current_title.as_deref() == Some(new_title.as_str()) {
            return;
        }
        self.start_undo_step(EditKind::Other);
        self.workspace.edit_page(row, |page| {
            let title_end = page.blocks[0].text.len();
            page.replace_text(0, 0..title_end, &new_title);
        });
        cx.notify();
    }

    // --- Options menus --------------------------------------------------------

    /// The lines of the open options menu: the options whose name contains
    /// the filter, then "Create …" if no option has exactly that name.
    /// Empty when no options cell is edited.
    pub(super) fn option_choices(&self) -> Vec<OptionChoice> {
        let Some(cell_editor) = &self.cell_editor else {
            return Vec::new();
        };
        let Some((_, definition)) = self.row_property(cell_editor.row, cell_editor.property) else {
            return Vec::new();
        };
        if !has_options(&definition.kind) {
            return Vec::new();
        }
        let chosen = chosen_options(
            self.shown_value(cell_editor.row, cell_editor.property)
                .as_ref(),
        );
        let typed = cell_editor.field.text().trim();
        let filter = typed.to_lowercase();
        let mut choices: Vec<OptionChoice> = options_of(&definition.kind)
            .into_iter()
            .filter(|(_, name, _)| name.to_lowercase().contains(&filter))
            .map(|(id, name, color)| OptionChoice::Existing {
                id,
                name: name.to_string(),
                color,
                is_chosen: chosen.contains(&id),
            })
            .collect();
        let exact_match = choices.iter().any(|choice| {
            matches!(choice, OptionChoice::Existing { name, .. } if name.to_lowercase() == filter)
        });
        if !filter.is_empty() && !exact_match {
            choices.push(OptionChoice::Create(typed.to_string()));
        }
        choices
    }

    /// Applies a line of the options menu.
    fn pick_choice(&mut self, choice: OptionChoice, cx: &mut Context<Self>) {
        let Some(cell_editor) = &self.cell_editor else {
            return;
        };
        let (row, property) = (cell_editor.row, cell_editor.property);
        let option = match choice {
            OptionChoice::Existing { id, .. } => id,
            OptionChoice::Create(name) => {
                let Some((database_id, definition)) = self.row_property(row, property) else {
                    return;
                };
                // Default grey is skipped: new options get a real color.
                let color_count = OPTION_COLORS.len() - 1;
                let color = OPTION_COLORS[1 + options_of(&definition.kind).len() % color_count];
                self.start_undo_step(EditKind::Other);
                match self
                    .workspace
                    .add_option(database_id, property, name, color)
                {
                    Ok(new_option) => new_option,
                    Err(error) => return self.show_notice(error.to_string()),
                }
            }
        };
        self.toggle_option(row, property, option, cx);
        if let Some(cell_editor) = &mut self.cell_editor {
            cell_editor.field.clear();
            cell_editor.highlighted_choice = 0;
        }
        self.restart_block_menu_highlight();
    }

    /// Backspace in an empty options filter: removes the last chosen
    /// option. Returns `false` if there was nothing to do this way.
    fn remove_last_option(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(cell_editor) = &self.cell_editor else {
            return false;
        };
        let (row, property) = (cell_editor.row, cell_editor.property);
        if !cell_editor.field.text().is_empty() || self.option_choices().is_empty() {
            return false;
        }
        let chosen = chosen_options(self.shown_value(row, property).as_ref());
        if let Some(&last_chosen) = chosen.last() {
            self.toggle_option(row, property, last_chosen, cx);
        }
        true
    }

    /// Chooses an option for a cell, or removes it if it was chosen. A
    /// select or status holds one option, so its menu closes; a
    /// multi-select stays open to choose more.
    fn toggle_option(
        &mut self,
        row: DocumentId,
        property: PropertyId,
        option: SelectOptionId,
        cx: &mut Context<Self>,
    ) {
        let Some((_, definition)) = self.row_property(row, property) else {
            return;
        };
        let chosen = chosen_options(self.shown_value(row, property).as_ref());
        let new_value = match definition.kind {
            PropertyType::MultiSelect { .. } => {
                let mut new_options = chosen.clone();
                if chosen.contains(&option) {
                    new_options.retain(|&chosen_option| chosen_option != option);
                } else {
                    new_options.push(option);
                }
                (!new_options.is_empty()).then_some(PropertyValue::MultiSelect(new_options))
            }
            PropertyType::Status { .. } => {
                (!chosen.contains(&option)).then_some(PropertyValue::Status(option))
            }
            _ => (!chosen.contains(&option)).then_some(PropertyValue::Select(option)),
        };
        self.start_undo_step(EditKind::Other);
        let result = match new_value {
            Some(value) => self.workspace.set_property_value(row, property, value),
            None => self.workspace.clear_property_value(row, property),
        };
        if let Err(error) = result {
            self.show_notice(error.to_string());
        }
        if !matches!(definition.kind, PropertyType::MultiSelect { .. }) {
            self.cell_editor = None;
        }
        cx.notify();
    }

    // --- Drawing ----------------------------------------------------------------

    /// The text field of the edited cell.
    pub(super) fn render_cell_text_field(&self, cell: Div, cx: &mut Context<Self>) -> AnyElement {
        let Some(cell_editor) = &self.cell_editor else {
            return cell.into_any_element();
        };
        let container = cell
            .bg(theme::palette(cx).surface)
            .border_1()
            .border_color(theme::palette(cx).accent)
            .cursor(CursorStyle::IBeam)
            // Clicking anywhere else saves the cell.
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| editor.finish_cell_edit(cx)));
        cell_editor.field.render(container, "", cx)
    }

    /// What opens under the edited cell: the date panel, or the menu of its
    /// options.
    pub(super) fn render_cell_popover(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.cell_editor.is_none()
            && let Some(date_panel) = self.render_date_panel(cx)
        {
            return date_panel;
        }
        self.render_options_menu(cx)
    }

    /// The menu of an options cell, under it: the filter being typed, then
    /// the options and "Create …". Clicking outside closes it.
    pub(super) fn render_options_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(cell_editor) = &self.cell_editor else {
            return div().into_any_element();
        };
        let highlighted = cell_editor.highlighted_choice;
        let filter_line = cell_editor.field.render(
            div()
                .flex()
                .flex_row()
                .items_center()
                .px(px(10.))
                .h(px(32.))
                .border_b_1()
                .border_color(theme::palette(cx).stroke),
            "Search or create an option",
            cx,
        );

        // The options can be reordered while the whole list is shown.
        let reorderable = self
            .row_property(cell_editor.row, cell_editor.property)
            .filter(|_| cell_editor.field.text().is_empty())
            .and_then(|(database_id, definition)| {
                let owner = ViewsOwner::Database(database_id);
                (!self.is_view_frozen(database_id)).then_some((owner, definition))
            });
        let lines = reorderable
            .as_ref()
            .map_or_else(Vec::new, |(_, definition)| option_lines(&definition.kind));

        let mut choices: Vec<AnyElement> = self
            .option_choices()
            .into_iter()
            .enumerate()
            .map(|(choice_index, choice)| {
                let line = menu_line(("option-choice", choice_index), cx)
                    .when(choice_index == highlighted, |line| {
                        line.bg(theme::palette(cx).hover)
                    });
                let line = match (&reorderable, &choice) {
                    (Some((owner, definition)), OptionChoice::Existing { id, .. }) => {
                        let (owner, property, id) = (*owner, definition.id, *id);
                        let position = lines.iter().position(
                            |line| matches!(line, OptionLine::Option(option, _) if *option == id),
                        );
                        let line = line
                            .when(self.is_option_dragged(id), |line| line.opacity(0.4))
                            .child(self.option_handle(choice_index, owner, property, id, cx));
                        match position {
                            Some(position) => self.option_drop_target(
                                line,
                                lines[position],
                                lines.get(position + 1).copied(),
                                cx,
                            ),
                            None => line,
                        }
                    }
                    _ => line,
                };
                let line = match &choice {
                    OptionChoice::Existing {
                        name,
                        color,
                        is_chosen,
                        ..
                    } => line
                        .child(option_pill(name, *color, false, cx))
                        .child(div().flex_1())
                        .when(*is_chosen, |line| {
                            line.child(div().text_color(theme::palette(cx).text_muted).child("✓"))
                        }),
                    OptionChoice::Create(name) => line
                        .child(
                            div()
                                .text_color(theme::palette(cx).text_muted)
                                .child("Create"),
                        )
                        .child(option_pill(name, OptionColor::Default, false, cx)),
                };
                line.on_click(cx.listener(move |editor, _, _, cx| {
                    if editor.press_became_option_drag() {
                        return;
                    }
                    editor.pick_choice(choice.clone(), cx);
                }))
                .into_any_element()
            })
            .collect();

        // A status's groups are named above their options.
        for (position, &line) in lines.iter().enumerate() {
            match line {
                OptionLine::Heading(group) => {
                    let heading = div()
                        .px(px(10.))
                        .pt(px(6.))
                        .pb(px(2.))
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(status_group_name(group));
                    let next = lines.get(position + 1).copied();
                    let heading = self.option_drop_target(heading, line, next, cx);
                    // After the options and headings listed so far.
                    choices.insert(position.min(choices.len()), heading.into_any_element());
                }
                OptionLine::Option(..) => {}
            }
        }

        self.menu_panel("options-menu", cx)
            .debug_selector(|| "options-menu".to_string())
            .on_mouse_move(cx.listener(|editor, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    editor.update_option_drag(event.position, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|editor, _, _, cx| editor.finish_option_drag(cx)),
            )
            .child(filter_line)
            .child(div().pt(px(4.)).children(choices))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.finish_cell_edit(cx);
            }))
            .into_any_element()
    }

    /// A small floating menu (the options of a cell, the icon and cover
    /// pickers, the link, date and equation editors), over everything, in
    /// the material of every menu: tracing paper in light mode, the Paper
    /// in dark mode (see `popover_layers`).
    pub(super) fn menu_panel(&self, id: &'static str, cx: &gpui::App) -> gpui::Stateful<Div> {
        div()
            .id(id)
            .occlude()
            .w(px(260.))
            .max_h(px(420.))
            .overflow_y_scroll()
            .mt(px(4.))
            .pb(px(4.))
            .rounded(px(theme::MENU_RADIUS))
            .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
            .text_size(px(14.))
            .text_color(theme::palette(cx).text)
            .child(self.popover_layers(cx))
    }
}

/// One clickable line of a menu.
pub(super) fn menu_line(id: impl Into<gpui::ElementId>, cx: &gpui::App) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .mx(px(4.))
        .px(px(6.))
        .h(px(30.))
        .rounded(px(4.))
        .cursor(CursorStyle::PointingHand)
        .hover(|style| style.bg(theme::palette(cx).hover))
}
