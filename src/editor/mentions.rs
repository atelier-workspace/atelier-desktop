//! Mentions of pages in the text (`@Page`, ADR 0013 step 3), and the `@`
//! menu that also puts dates (`@tomorrow`, ADR 0014).
//!
//! A mention is an inline object (see `inline_objects`): drawn as `@` and
//! the page's current title, so a renamed page shows its new name
//! everywhere.
//!
//! - Typing `@` (at the start of the text or after a space) opens a menu of
//!   pages and dates, filtered by what is typed after it; Enter or a click
//!   puts the mention or the date in place of `@query`. The dates are
//!   Today, Tomorrow and Yesterday, and whatever date the query reads as
//!   (`@dec 25 at 5pm`); a query that reads as a date lists the dates
//!   first. Tab on a date writes it out, ready for a time.
//! - The scenes of the whiteboards are listed too, by their board's title
//!   and their name (`@trip last day`, or `@whiteboard` for the scenes
//!   only with the boards): the link opens the board and glides to the
//!   scene (ADR 0069).
//! - `@remind` (or `@remind me friday`) offers dates with a reminder. Enter
//!   takes one, going on to its time in the date panel when the typed words
//!   gave a day and no time; Cmd+Enter takes it as it is; Tab or "Custom…"
//!   opens the panel on it.
//! - A click on a mention opens its page. A page in the trash is drawn
//!   "@Deleted page"; one deleted for good has no mentions left (the core
//!   removes them).
//! - Under the last block, "Backlinks" lists the pages that mention the
//!   open page.

use atelier_core::{
    CalendarDate, Caret, DocumentId, DocumentKind, EditKind, Reminder, SceneId, TextDate, TimeOfDay,
};
use gpui::{AnyElement, Context, CursorStyle, div, prelude::*, px};

use super::icon_picker::DisplayedIcon;
use super::{Editor, displayed_icon, displayed_title};
use crate::theme;

/// Most pages listed in the `@` menu: enough to choose from, short enough
/// to read at a glance. Typing more narrows the list.
const MENTION_MENU_LENGTH: usize = 8;

/// Most scenes listed in the `@` menu, after the documents.
const SCENES_IN_MENU: usize = 4;

/// The icon of the scenes in the `@` menu.
const SCENE_ICON: &str = "icons/scenes.svg";

/// The icon of the dates in the `@` menu.
const DATE_ICON: &str = "icons/calendar-1.svg";

/// One choice of the `@` menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MentionMenuItem {
    /// A mention of this page.
    Page(DocumentId),
    /// A link to this scene of a whiteboard.
    Scene(DocumentId, SceneId),
    /// This date.
    Date(CalendarDate),
    /// A date with a reminder.
    Reminder {
        /// What the menu calls it ("This evening").
        name: &'static str,
        date: TextDate,
        /// The typed words gave a day and no time: the panel asks for it.
        asks_time: bool,
    },
    /// The date panel, starting from this date.
    CustomReminder(TextDate),
}

/// The time "This evening" rings.
const EVENING_HOUR: u8 = 18;

/// What follows `remind` or `remind me` in a query that asks for a
/// reminder, empty while the words themselves are being typed.
fn reminder_words(query: &str) -> Option<String> {
    let lowercase = query.trim().to_lowercase();
    if !lowercase.is_empty() && "remind me".starts_with(&lowercase) {
        return Some(String::new());
    }
    let rest = lowercase.strip_prefix("remind ")?.trim_start();
    let rest = match rest.strip_prefix("me") {
        Some(after) if after.is_empty() || after.starts_with(' ') => after.trim_start(),
        _ => rest,
    };
    Some(rest.to_string())
}

/// The reminders offered for the words after `remind`, seen from `now`; a
/// day without a time rings at `default_time`.
fn reminder_items(words: &str, now: CalendarDate, default_time: TimeOfDay) -> Vec<MentionMenuItem> {
    let today = now.with_time(None);
    let reminded = |start: CalendarDate| TextDate {
        reminder: Some(Reminder::AtTime),
        ..start.into()
    };
    let item = |name, start: CalendarDate, asks_time| MentionMenuItem::Reminder {
        name,
        date: reminded(start),
        asks_time,
    };
    let at_default = |day: CalendarDate| day.with_time(Some(default_time));
    let tomorrow = CalendarDate::parse("tomorrow", today).map(at_default);
    let custom = |start: Option<CalendarDate>| {
        start.map(|start| MentionMenuItem::CustomReminder(reminded(start)))
    };

    if words.is_empty() {
        let evening = today.with_time(TimeOfDay::new(EVENING_HOUR, 0));
        let monday = CalendarDate::parse("next monday", today).map(at_default);
        return (evening > now)
            .then(|| item("This evening", evening, false))
            .into_iter()
            .chain(tomorrow.map(|start| item("Tomorrow", start, false)))
            .chain(monday.map(|start| item("Next Monday", start, false)))
            .chain(custom(tomorrow))
            .collect();
    }
    if let Some(typed) = CalendarDate::parse(words, today) {
        let start = match typed.time() {
            Some(_) => typed,
            None => at_default(typed),
        };
        return std::iter::once(item("Remind me", start, typed.time().is_none()))
            .chain(custom(Some(start)))
            .collect();
    }
    if CalendarDate::may_become_a_date(words) {
        return custom(tomorrow).into_iter().collect();
    }
    Vec::new()
}

/// The days the `@` menu always offers, by name: typing the start of a
/// name (`@tom`) keeps it in the list.
const NAMED_DAYS: [&str; 3] = ["today", "tomorrow", "yesterday"];

/// The icon of the reminders in the `@` menu.
const REMINDER_ICON: &str = "icons/bell-plus.svg";

/// The heading of the group an item of the `@` menu is in.
fn section_of(item: MentionMenuItem) -> &'static str {
    match item {
        MentionMenuItem::Page(_) => "Mention a page",
        MentionMenuItem::Scene(..) => "Scene of a whiteboard",
        MentionMenuItem::Date(_) => "Date",
        MentionMenuItem::Reminder { .. } | MentionMenuItem::CustomReminder(_) => "Reminder",
    }
}

/// The heading of the documents found by the name of their kind (`@db`).
fn kind_heading(kind: DocumentKind) -> &'static str {
    match kind {
        DocumentKind::Page => "Pages",
        DocumentKind::Database => "Databases",
        DocumentKind::Whiteboard => "Whiteboards",
    }
}

/// Whether the date panel opens once an item of the `@` menu is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelAfter {
    /// Never.
    No,
    /// For "Custom…", and for a reminder still missing its time.
    AsTheItemAsks,
    /// For any reminder, on its date (Tab).
    DateField,
}

/// State of the `@` menu while it is open.
pub(super) struct MentionMenu {
    /// Block where `@` was typed.
    block_index: usize,
    /// Byte offset of the `@`. The text between it and the cursor is the
    /// search query (`@kyo` → `"kyo"`).
    at_offset: usize,
    /// Position of the highlighted page in the list.
    pub(super) highlighted_item: usize,
}

impl Editor {
    /// The name a mention of `page` shows after its `@`: the page's title,
    /// or "Deleted page" while the page is in the trash (restoring it
    /// brings its name back; deleting it for good removes its mentions).
    pub(super) fn mention_title(&self, page: DocumentId) -> String {
        match self.workspace.info(page) {
            Some(info) if !self.workspace.is_in_trash(page) => {
                displayed_title(&info.title).to_string()
            }
            _ => "Deleted page".to_string(),
        }
    }

    /// How a mention of `page` is drawn: `@` and its title.
    pub(super) fn mention_label(&self, page: DocumentId) -> String {
        format!("@{}", self.mention_title(page))
    }

    /// How a scene of `whiteboard` is drawn in a page: the board's title
    /// and the scene's name, each the current one. A scene removed from
    /// its board leaves the board's title; a board in the Bin is said to
    /// be deleted, as a page is.
    pub(super) fn scene_title(&self, whiteboard: DocumentId, scene: SceneId) -> String {
        let title = match self.workspace.info(whiteboard) {
            Some(info) if !self.workspace.is_in_trash(whiteboard) => {
                displayed_title(&info.title).to_string()
            }
            _ => return "Deleted whiteboard".to_string(),
        };
        let name = self.workspace.info(whiteboard).and_then(|info| {
            info.scenes
                .iter()
                .find(|named| named.id == scene)
                .map(|named| named.name.clone())
        });
        match name {
            Some(name) => format!("{title} - {name}"),
            None => title,
        }
    }

    // --- The `@` menu ---------------------------------------------------------

    /// Opens the `@` menu after `@` was typed at `at_offset`, when it starts
    /// a word (an address like `me@example.org` keeps its `@`) in a block
    /// whose text can have mentions.
    pub(super) fn open_mention_menu(&mut self, block_index: usize, at_offset: usize) {
        let block = &self.page().blocks[block_index];
        let starts_a_word = block.text[..at_offset]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        if starts_a_word && block.kind.holds_styles() {
            self.set_aside_mention_menu = None;
            self.mention_menu = Some(MentionMenu {
                block_index,
                at_offset,
                highlighted_item: 0,
            });
        }
    }

    /// Text typed after the `@`, used to filter the pages.
    fn mention_menu_query(&self) -> Option<&str> {
        let mention_menu = self.mention_menu.as_ref()?;
        self.caret_block_text()
            .get(mention_menu.at_offset + 1..self.pane.caret.offset)
    }

    /// The pages and dates matching the query, best first: the pages,
    /// then the dates, or the other way round when the query reads as a
    /// date.
    pub(super) fn mention_menu_items(&self) -> Vec<MentionMenuItem> {
        let query = self.mention_menu_query().unwrap_or("");
        let words = reminder_words(query);
        let reminders = words.as_ref().map_or_else(Vec::new, |words| {
            let default_time = self.workspace.settings().default_reminder_time;
            reminder_items(words, CalendarDate::now(), default_time)
        });
        // A date asked for after `remind` leaves no room for pages.
        if words.is_some_and(|words| !words.is_empty()) {
            return reminders;
        }
        let mut pages = self.workspace.documents_matching(query);
        pages.truncate(MENTION_MENU_LENGTH);
        let pages = pages
            .into_iter()
            .map(MentionMenuItem::Page)
            .chain(self.scenes_matching(query));
        let typed_date = CalendarDate::parse(query, self.today);
        let lowercase_query = query.trim().to_lowercase();
        let named_days = NAMED_DAYS
            .iter()
            .filter(|name| name.starts_with(&lowercase_query))
            .filter_map(|name| CalendarDate::parse(name, self.today));
        let mut dates: Vec<CalendarDate> = typed_date.into_iter().collect();
        for named_day in named_days {
            if !dates.contains(&named_day) {
                dates.push(named_day);
            }
        }
        let dates = dates.into_iter().map(MentionMenuItem::Date);
        // From three letters, `rem` means a reminder more than a page.
        if query.len() >= 3 && !reminders.is_empty() {
            reminders.into_iter().chain(pages).chain(dates).collect()
        } else if typed_date.is_some() {
            dates.chain(pages).collect()
        } else {
            pages.chain(dates).chain(reminders).collect()
        }
    }

    /// The scenes whose board's title and name hold `query` (a board's
    /// title alone finds all its scenes), the first [`SCENES_IN_MENU`].
    /// `@page` and `@db` list none; `@whiteboard` lists them with the
    /// boards.
    fn scenes_matching(&self, query: &str) -> Vec<MentionMenuItem> {
        let query = match DocumentKind::named_by(query) {
            Some((DocumentKind::Whiteboard, rest)) => rest,
            Some(_) => return Vec::new(),
            None => query,
        };
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.workspace
            .documents_matching("")
            .into_iter()
            .filter_map(|board| Some((board, self.workspace.info(board)?)))
            .flat_map(|(board, info)| info.scenes.iter().map(move |scene| (board, scene.id)))
            .filter(|&(board, scene)| {
                let title = self.scene_title(board, scene).to_lowercase();
                words.iter().all(|word| title.contains(word.as_str()))
            })
            .take(SCENES_IN_MENU)
            .map(|(board, scene)| MentionMenuItem::Scene(board, scene))
            .collect()
    }

    /// Closes the `@` menu when it no longer makes sense: the cursor left
    /// it, the `@` was deleted, or the query starts with a space (an `@` on
    /// its own). While nothing matches and the query can't become a date
    /// either (`@dec 2` is on its way to `@dec 25`), the menu is only set
    /// aside: deleting the typo brings it back.
    pub(super) fn refresh_mention_menu(&mut self) {
        let Some(mention_menu) = self
            .mention_menu
            .take()
            .or_else(|| self.set_aside_mention_menu.take())
        else {
            return;
        };
        let at_offset = mention_menu.at_offset;
        let still_there = mention_menu.block_index == self.pane.caret.block
            && self.pane.caret.offset > at_offset
            && self.caret_block_text().get(at_offset..at_offset + 1) == Some("@");
        if !still_there {
            return;
        }
        // The query and the items are read from the open menu.
        self.mention_menu = Some(mention_menu);
        if self
            .mention_menu_query()
            .is_some_and(|query| query.starts_with(char::is_whitespace))
        {
            self.mention_menu = None;
            return;
        }
        let item_count = self.mention_menu_items().len();
        let may_become_a_date = self
            .mention_menu_query()
            .is_some_and(CalendarDate::may_become_a_date);
        if item_count == 0 && !may_become_a_date {
            self.set_aside_mention_menu = self.mention_menu.take();
        } else if let Some(mention_menu) = &mut self.mention_menu {
            mention_menu.highlighted_item = mention_menu
                .highlighted_item
                .min(item_count.saturating_sub(1));
        }
    }

    /// Moves the highlight of the `@` menu. Returns whether the menu is
    /// open (and so took the arrow key).
    pub(super) fn move_mention_menu_highlight(
        &mut self,
        moving_down: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.mention_menu.is_none() {
            return false;
        }
        let item_count = self.mention_menu_items().len();
        if let Some(mention_menu) = &mut self.mention_menu {
            mention_menu.highlighted_item = if moving_down {
                (mention_menu.highlighted_item + 1).min(item_count.saturating_sub(1))
            } else {
                mention_menu.highlighted_item.saturating_sub(1)
            };
        }
        cx.notify();
        true
    }

    /// Tab on a date of the `@` menu writes it out after the `@` (`@tom` →
    /// `@tomorrow `), the menu still open: a time can be typed right away.
    /// Returns whether it did; a highlighted page leaves Tab alone.
    pub(super) fn complete_mention_menu_date(&mut self, cx: &mut Context<Self>) -> bool {
        let items = self.mention_menu_items();
        let (Some(mention_menu), Some(query)) = (&self.mention_menu, self.mention_menu_query())
        else {
            return false;
        };
        let chosen_date = match items.get(mention_menu.highlighted_item) {
            Some(&MentionMenuItem::Date(date)) => date,
            // Tab on a reminder opens the date panel on it.
            Some(MentionMenuItem::Reminder { .. } | MentionMenuItem::CustomReminder(_)) => {
                return self.choose_in_mention_menu(None, PanelAfter::DateField, cx);
            }
            _ => return false,
        };
        let typed = query.trim();
        let lowercase_typed = typed.to_lowercase();
        let named_day = NAMED_DAYS.iter().find(|name| {
            name.starts_with(&lowercase_typed)
                && CalendarDate::parse(name, self.today) == Some(chosen_date)
        });
        // A date typed in full (`@dec 25`) only gets its space.
        let completed = format!("{} ", named_day.copied().unwrap_or(typed));
        let block_index = mention_menu.block_index;
        let query_range = mention_menu.at_offset + 1..self.pane.caret.offset;
        self.start_undo_step(EditKind::Other);
        if let Some(caret) =
            self.edit_page(|page| page.replace_text(block_index, query_range, &completed))
        {
            self.set_caret(caret, cx);
        }
        true
    }

    /// Puts the chosen page mention or date (`clicked_item`, or the
    /// highlighted one) in place of the `@query` text. Returns whether it
    /// did: with nothing to choose (a date half typed), Enter does what it
    /// does in the text.
    pub(super) fn confirm_mention_menu(
        &mut self,
        clicked_item: Option<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.choose_in_mention_menu(clicked_item, PanelAfter::AsTheItemAsks, cx)
    }

    /// Cmd+Enter on a reminder of the `@` menu: takes it without opening
    /// the date panel. Returns whether it did.
    pub(super) fn take_mention_reminder(&mut self, cx: &mut Context<Self>) -> bool {
        let highlighted = self.mention_menu.as_ref().map(|menu| menu.highlighted_item);
        let is_reminder = highlighted.is_some_and(|highlighted| {
            matches!(
                self.mention_menu_items().get(highlighted),
                Some(MentionMenuItem::Reminder { .. })
            )
        });
        is_reminder && self.choose_in_mention_menu(None, PanelAfter::No, cx)
    }

    /// Puts the chosen item in the text, then opens the date panel on it
    /// when `panel_after` and the item say so.
    fn choose_in_mention_menu(
        &mut self,
        clicked_item: Option<usize>,
        panel_after: PanelAfter,
        cx: &mut Context<Self>,
    ) -> bool {
        let items = self.mention_menu_items();
        let Some(mention_menu) = self.mention_menu.take() else {
            return false;
        };
        let Some(&chosen_item) = items.get(clicked_item.unwrap_or(mention_menu.highlighted_item))
        else {
            return false;
        };
        // One step for the whole choice: undo brings back the `@query` text.
        self.start_undo_step(EditKind::Other);
        let block_index = mention_menu.block_index;
        let query_range = mention_menu.at_offset..self.pane.caret.offset;
        let at_caret = Caret::new(block_index, mention_menu.at_offset);
        let caret_after_mention = self.edit_page(|page| {
            page.replace_text(block_index, query_range, "");
            match chosen_item {
                MentionMenuItem::Page(chosen_page) => page.insert_mention(at_caret, chosen_page),
                MentionMenuItem::Scene(board, scene) => page.insert_scene(at_caret, board, scene),
                MentionMenuItem::Date(chosen_date) => page.insert_date(at_caret, chosen_date),
                MentionMenuItem::Reminder { date, .. } | MentionMenuItem::CustomReminder(date) => {
                    page.insert_date(at_caret, date)
                }
            }
        });
        self.set_caret(caret_after_mention.unwrap_or(at_caret), cx);
        let (opens_panel, on_time) = match (panel_after, chosen_item) {
            (PanelAfter::No, _) => (false, false),
            (_, MentionMenuItem::CustomReminder(_)) => (true, false),
            (PanelAfter::DateField, MentionMenuItem::Reminder { .. }) => (true, false),
            (_, MentionMenuItem::Reminder { asks_time, .. }) => (asks_time, asks_time),
            _ => (false, false),
        };
        if opens_panel {
            self.open_date_editor_on(block_index, at_caret.offset, cx);
            if on_time {
                self.focus_date_panel_time();
            }
        }
        true
    }

    /// The floating `@` menu, under the block. The caller wraps it in
    /// `deferred(anchored(…))` so it is painted above the following blocks.
    pub(super) fn render_mention_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.mention_menu_items();
        // `@db` lists the databases, and says so.
        let filtered_kind = self
            .mention_menu_query()
            .and_then(DocumentKind::named_by)
            .map(|(kind, _)| kind);
        let highlighted_item = self
            .mention_menu
            .as_ref()
            .map_or(0, |mention_menu| mention_menu.highlighted_item);
        div()
            .id("mention-menu")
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
            .when(items.is_empty(), |menu| {
                menu.child(
                    div()
                        .px(px(14.))
                        .text_color(theme::palette(cx).text_muted)
                        .child("Keep typing a date, like dec 25 or friday at 9am"),
                )
            })
            .children(items.iter().enumerate().map(|(item_index, &item)| {
                let starts_a_section =
                    item_index == 0 || section_of(items[item_index - 1]) != section_of(item);
                let (icon, label) = match item {
                    MentionMenuItem::Page(page) => {
                        let info = self.workspace.info(page);
                        let title = displayed_title(info.map_or("", |info| info.title.as_str()));
                        (displayed_icon(info), title.to_string())
                    }
                    MentionMenuItem::Scene(board, scene) => (
                        DisplayedIcon::Symbol(SCENE_ICON),
                        self.scene_title(board, scene),
                    ),
                    MentionMenuItem::Date(date) => {
                        (DisplayedIcon::Symbol(DATE_ICON), date.label(self.today))
                    }
                    MentionMenuItem::Reminder { name, date, .. } => (
                        DisplayedIcon::Symbol(REMINDER_ICON),
                        format!("{name} · {}", date.label(self.today)),
                    ),
                    MentionMenuItem::CustomReminder(_) => {
                        (DisplayedIcon::Symbol(REMINDER_ICON), "Custom…".to_string())
                    }
                };
                let section_heading = match (item, filtered_kind) {
                    (MentionMenuItem::Page(_), Some(kind)) => kind_heading(kind),
                    _ => section_of(item),
                };
                div()
                    .when(starts_a_section, |item_element| {
                        item_element.child(
                            div()
                                .px(px(14.))
                                .pt(px(if item_index == 0 { 0. } else { 6. }))
                                .pb(px(4.))
                                .text_size(px(12.))
                                .text_color(theme::palette(cx).text_muted)
                                .child(section_heading),
                        )
                    })
                    .child(
                        div()
                            .id(("mention-item", item_index))
                            .mx(px(4.))
                            .px(px(10.))
                            .py(px(4.))
                            .rounded(px(4.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor(CursorStyle::PointingHand)
                            .when(item_index == highlighted_item, |item| {
                                item.bg(theme::palette(cx).hover)
                            })
                            .hover(|style| style.bg(theme::palette(cx).hover))
                            .child(icon)
                            .child(div().truncate().child(label))
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(move |editor, _, _, cx| {
                                    cx.stop_propagation();
                                    editor.confirm_mention_menu(Some(item_index), cx);
                                }),
                            ),
                    )
            }))
    }

    // --- Backlinks --------------------------------------------------------------

    /// "Backlinks" under the last block: the pages mentioning the open page,
    /// each opening it on a click. `None` when no page mentions it.
    pub(super) fn render_backlinks(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let backlinks = self.workspace.backlinks(self.pane.shown_page);
        if backlinks.is_empty() {
            return None;
        }
        let heading = match backlinks.len() {
            1 => "1 backlink".to_string(),
            count => format!("{count} backlinks"),
        };
        Some(
            div()
                .id("backlinks")
                .mt(px(32.))
                .pt(px(12.))
                .border_t_1()
                .border_color(theme::palette(cx).stroke)
                .text_size(px(14.))
                .line_height(px(24.))
                .child(
                    div()
                        .pb(px(4.))
                        .text_color(theme::palette(cx).text_muted)
                        .font_weight(theme::UI_MEDIUM_WEIGHT)
                        .child(heading),
                )
                .children(backlinks.into_iter().enumerate().map(|(row_index, page)| {
                    let info = self.workspace.info(page);
                    let title =
                        displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
                    div()
                        .id(("backlink", row_index))
                        .debug_selector(move || format!("backlink-{row_index}"))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(4.))
                        .rounded(px(4.))
                        .cursor(CursorStyle::PointingHand)
                        .hover(|style| style.bg(theme::palette(cx).hover))
                        .child(
                            div()
                                .debug_selector(move || format!("backlink-icon-{row_index}"))
                                .flex_none()
                                .child(displayed_icon(info)),
                        )
                        .child(div().truncate().child(title))
                        .on_click(cx.listener(move |editor, _, window, cx| {
                            window.focus(&editor.focus_handle, cx);
                            editor.open_document(page, cx);
                        }))
                }))
                .into_any_element(),
        )
    }

    /// How many lines the backlinks and the linked pages of the open page
    /// take: their item of the list changes with it.
    pub(super) fn backlink_count(&self) -> usize {
        self.workspace.backlinks(self.pane.shown_page).len()
            + self.workspace.linked_pages(self.pane.shown_page).len()
    }
}

#[cfg(test)]
mod ui_tests {
    use atelier_core::{INLINE_OBJECT_CHARACTER, TextMark, TextStyle, Workspace};
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};

    use super::*;
    use crate::editor::test_support::open_editor_on;

    /// A workspace with the pages "Kyoto", "Osaka" and "Journal", opened on
    /// "Journal" with the cursor in its empty paragraph.
    fn journal(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext, DocumentId) {
        let mut workspace = Workspace::new();
        let kyoto = workspace.create_page("Kyoto");
        workspace.create_page("Osaka");
        let journal = workspace.create_page("Journal");
        let (editor, cx) = open_editor_on(cx, workspace, journal, Caret::new(1, 0));
        (editor, cx, kyoto)
    }

    /// The drawn text of the first block, without the rooms of the icons.
    fn drawn_without_icons(editor: &Editor) -> String {
        editor
            .displayed_text(1)
            .text
            .replace(['\u{00A0}', '\u{202F}'], "")
    }

    #[gpui::test]
    fn a_mention_leaves_room_for_its_pages_icon(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        mention_kyoto(&editor, cx);
        editor.read_with(cx, |editor, _| {
            let text = editor.displayed_text(1).text;
            assert!(text.starts_with("@\u{00A0}"), "{text:?}");
            assert!(text.ends_with("Kyoto"), "{text:?}");
        });
    }

    #[gpui::test]
    fn a_backlinks_icon_is_centred_on_its_row(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        editor.update(cx, |editor, cx| editor.open_document(kyoto, cx));
        cx.run_until_parked();
        let row = cx.debug_bounds("backlink-0").unwrap();
        let icon = cx.debug_bounds("backlink-icon-0").unwrap();
        assert!(icon.size.height < row.size.height);
        assert!((icon.center().y - row.center().y).abs() <= px(1.));
    }

    /// Types `@` then `query`, as the keyboard does: one insertion each.
    fn type_mention_query(query: &str, cx: &mut VisualTestContext) {
        cx.simulate_input("@");
        cx.simulate_input(query);
    }

    fn mention_kyoto(editor: &Entity<Editor>, cx: &mut VisualTestContext) {
        type_mention_query("kyo", cx);
        editor.read_with(cx, |editor, _| assert!(editor.mention_menu.is_some()));
        cx.simulate_keystrokes("enter");
    }

    #[gpui::test]
    fn typing_at_then_enter_mentions_the_chosen_page(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        type_mention_query("kyo", cx);
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.mention_menu_items(), [MentionMenuItem::Page(kyoto)]);
        });
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            assert_eq!(block.text, INLINE_OBJECT_CHARACTER.to_string());
            assert_eq!(
                block.marks,
                [TextMark::new(0..3, TextStyle::Mention { page: kyoto })]
            );
            assert_eq!(editor.pane.caret, Caret::new(1, 3));
            assert_eq!(drawn_without_icons(editor), "@Kyoto");
            assert!(editor.mention_menu.is_none());
        });
    }

    #[gpui::test]
    fn tab_writes_the_highlighted_day_out_and_a_time_can_follow(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("tomo", cx);
        cx.simulate_keystrokes("tab");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "@tomorrow ");
            assert!(editor.mention_menu.is_some());
        });
        cx.simulate_input("9am");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let (_, date) = editor.page().date_at(1, 0).unwrap();
            let expected = CalendarDate::parse("tomorrow 9am", editor.today).unwrap();
            assert_eq!(date.start, expected);
        });
    }

    #[gpui::test]
    fn deleting_a_typo_brings_the_at_menu_back(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        type_mention_query("kyqz", cx);
        editor.read_with(cx, |editor, _| assert!(editor.mention_menu.is_none()));
        cx.simulate_keystrokes("backspace backspace");
        editor.read_with(cx, |editor, _| {
            assert!(editor.mention_menu.is_some());
            assert_eq!(editor.mention_menu_items(), [MentionMenuItem::Page(kyoto)]);
        });
    }

    #[gpui::test]
    fn a_menu_closed_with_escape_stays_closed(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("kyo", cx);
        cx.simulate_keystrokes("escape backspace");
        editor.read_with(cx, |editor, _| assert!(editor.mention_menu.is_none()));
    }

    #[gpui::test]
    fn deleting_a_typo_brings_the_slash_menu_back(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        cx.simulate_input("/");
        cx.simulate_input("headqz");
        editor.read_with(cx, |editor, _| assert!(editor.slash_menu.is_none()));
        cx.simulate_keystrokes("backspace backspace");
        editor.read_with(cx, |editor, _| assert!(editor.slash_menu.is_some()));
    }

    fn journal_reminder(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<TextDate> {
        editor.read_with(cx, |editor, _| {
            editor.page().date_at(1, 0).map(|(_, date)| date)
        })
    }

    #[gpui::test]
    fn remind_with_a_day_goes_on_to_the_time(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("remind me 2027-03-02", cx);
        cx.simulate_keystrokes("enter");
        cx.simulate_input("14:30");
        cx.simulate_keystrokes("secondary-enter");
        let date = journal_reminder(&editor, cx).unwrap();
        assert_eq!(date.start.to_string(), "2027-03-02 14:30");
        assert_eq!(date.reminder, Some(Reminder::AtTime));
        editor.read_with(cx, |editor, _| assert!(editor.date_editor.is_none()));
    }

    #[gpui::test]
    fn remind_with_a_time_or_command_enter_needs_no_panel(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("remind 2027-03-02 9am", cx);
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| assert!(editor.date_editor.is_none()));
        assert!(journal_reminder(&editor, cx).unwrap().reminder.is_some());
        cx.simulate_keystrokes("secondary-z");
        cx.simulate_keystrokes("secondary-a backspace");
        type_mention_query("remind", cx);
        cx.simulate_keystrokes("secondary-enter");
        editor.read_with(cx, |editor, _| assert!(editor.date_editor.is_none()));
    }

    #[gpui::test]
    fn tab_on_a_reminder_opens_the_panel_on_it(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("remind", cx);
        cx.simulate_keystrokes("tab");
        editor.read_with(cx, |editor, _| assert!(editor.date_editor.is_some()));
        assert!(journal_reminder(&editor, cx).unwrap().reminder.is_some());
    }

    #[test]
    fn an_evening_already_gone_is_not_offered() {
        let eight = TimeOfDay::new(8, 0).unwrap();
        let day = CalendarDate::new(2026, 12, 8).unwrap();
        let names = |hour| {
            reminder_items("", day.with_time(TimeOfDay::new(hour, 0)), eight)
                .into_iter()
                .filter_map(|item| match item {
                    MentionMenuItem::Reminder { name, .. } => Some(name),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(names(9), ["This evening", "Tomorrow", "Next Monday"]);
        assert_eq!(names(19), ["Tomorrow", "Next Monday"]);
        assert_eq!(
            reminder_words("remind me friday").as_deref(),
            Some("friday")
        );
        assert_eq!(reminder_words("kyoto"), None);
    }

    #[gpui::test]
    fn an_at_inside_a_word_opens_no_menu(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        cx.simulate_input("me");
        type_mention_query("kyo", cx);
        editor.read_with(cx, |editor, _| assert!(editor.mention_menu.is_none()));
    }

    #[gpui::test]
    fn escape_closes_the_menu_and_keeps_the_typed_text(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("kyo", cx);
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| {
            assert!(editor.mention_menu.is_none());
            assert_eq!(editor.page().blocks[1].text, "@kyo");
        });
    }

    #[gpui::test]
    fn the_menu_closes_when_nothing_matches(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("zzz", cx);
        editor.read_with(cx, |editor, _| assert!(editor.mention_menu.is_none()));
    }

    #[gpui::test]
    fn the_menu_stays_open_while_a_date_is_typed(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        cx.simulate_input("@");
        for character in "dec 25".chars() {
            cx.simulate_input(&character.to_string());
            editor.read_with(cx, |editor, _| {
                assert!(editor.mention_menu.is_some(), "after {character:?}")
            });
        }
    }

    #[gpui::test]
    fn the_cursor_steps_over_a_mention_at_once(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        mention_kyoto(&editor, cx);
        cx.simulate_input("!");
        cx.simulate_keystrokes("left left");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.caret, Caret::new(1, 0))
        });
    }

    #[gpui::test]
    fn a_renamed_page_shows_its_new_name_in_its_mentions(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        editor.update(cx, |editor, _| {
            editor
                .workspace
                .edit_page(kyoto, |page| page.replace_text(0, 5..5, "-fu"));
            assert_eq!(drawn_without_icons(editor), "@Kyoto-fu");
        });
    }

    #[gpui::test]
    fn a_page_in_the_trash_is_mentioned_as_deleted_until_restored(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        editor.update(cx, |editor, _| {
            editor.workspace.move_to_trash(kyoto).unwrap();
            assert_eq!(drawn_without_icons(editor), "@Deleted page");
            editor.workspace.restore(kyoto).unwrap();
            assert_eq!(drawn_without_icons(editor), "@Kyoto");
        });
    }

    #[gpui::test]
    fn a_page_deleted_for_good_leaves_no_mention(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        editor.update(cx, |editor, _| {
            editor.workspace.move_to_trash(kyoto).unwrap();
            editor.workspace.empty_trash();
            assert_eq!(editor.displayed_text(1).text, "");
        });
    }

    #[gpui::test]
    fn a_click_on_a_mention_opens_its_page(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        cx.run_until_parked();
        let on_the_mention = editor.read_with(cx, |editor, _| {
            let layout = editor.block_layout(1).unwrap();
            // Inside "@Kyoto", whatever the font.
            let position = layout.position_for_index(2).unwrap();
            point(position.x + px(1.), position.y + layout.line_height() / 2.)
        });
        cx.simulate_click(on_the_mention, Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.history.current_document(), kyoto);
        });
    }

    #[gpui::test]
    fn a_mentioned_page_lists_its_backlinks(cx: &mut TestAppContext) {
        let (editor, cx, kyoto) = journal(cx);
        mention_kyoto(&editor, cx);
        let journal = editor.read_with(cx, |editor, _| editor.history.current_document());
        editor.update(cx, |editor, cx| editor.open_document(kyoto, cx));
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.workspace.backlinks(kyoto), [journal]);
            assert!(
                editor
                    .pane
                    .listed_items
                    .contains(&super::super::ListItem::Backlinks(1))
            );
        });
    }

    #[gpui::test]
    fn copied_text_writes_a_mention_as_its_label(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        cx.simulate_input("see ");
        mention_kyoto(&editor, cx);
        cx.simulate_keystrokes("shift-left shift-left secondary-c");
        let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(copied.as_deref(), Some(" @Kyoto"));
    }

    /// The date the paragraph of "Journal" holds, if any.
    fn journal_date(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<CalendarDate> {
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            block
                .marks
                .iter()
                .find_map(|mark| mark.style.date().map(|date| date.start))
        })
    }

    #[gpui::test]
    fn the_menu_lists_the_pages_then_the_named_days(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("", cx);
        editor.read_with(cx, |editor, _| {
            let today = editor.today;
            let items = editor.mention_menu_items();
            let dates: Vec<MentionMenuItem> = ["today", "tomorrow", "yesterday"]
                .iter()
                .map(|name| MentionMenuItem::Date(CalendarDate::parse(name, today).unwrap()))
                .collect();
            assert!(matches!(items[0], MentionMenuItem::Page(_)));
            assert_eq!(items[items.len() - 3..], dates);
        });
    }

    #[gpui::test]
    fn typing_the_start_of_a_day_name_then_enter_puts_that_date(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        type_mention_query("tom", cx);
        cx.simulate_keystrokes("enter");
        let tomorrow = editor.read_with(cx, |editor, _| {
            CalendarDate::parse("tomorrow", editor.today).unwrap()
        });
        assert_eq!(journal_date(&editor, cx), Some(tomorrow));
        editor.read_with(cx, |editor, _| {
            assert_eq!(drawn_without_icons(editor), "@Tomorrow");
            assert_eq!(
                editor.pane.caret,
                Caret::new(1, INLINE_OBJECT_CHARACTER.len_utf8())
            );
        });
    }

    #[gpui::test]
    fn a_query_that_reads_as_a_date_lists_it_first(cx: &mut TestAppContext) {
        let (editor, cx, _) = journal(cx);
        cx.simulate_input("@");
        for character in "dec 25 at 5pm".chars() {
            cx.simulate_input(&character.to_string());
        }
        let expected = editor.read_with(cx, |editor, _| {
            CalendarDate::parse("dec 25 at 5pm", editor.today).unwrap()
        });
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.mention_menu_items()[0],
                MentionMenuItem::Date(expected)
            );
        });
        cx.simulate_keystrokes("enter");
        assert_eq!(journal_date(&editor, cx), Some(expected));
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].text, "@dec 25 at 5pm", "undo");
        });
    }
}
