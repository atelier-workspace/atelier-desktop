//! Back and forward between documents (pages, databases and whiteboards),
//! like a web browser, and the places in a page each step comes back to
//! (ADR 0049).
//!
//! The history belongs to a window, not to the documents: it is never saved
//! or synced (ADR 0004 in the docs repository).

use atelier_core::{BlockId, DocumentId, ViewsOwner};
use gpui::Pixels;

/// What a [`ScrollAnchor`] points at: something in the page that keeps its
/// identity while the page changes around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorTarget {
    /// A block of the page, a heading for a table of contents.
    Block(BlockId),
    /// A row of the database shown in full page, by its page: its line in
    /// a table, or the gallery line holding its card.
    Row(DocumentId),
}

/// A place in a page: an item of the page's list, and how far into it the
/// view starts. Named by its target, so the place follows it when blocks
/// are added above or a sort moves a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollAnchor {
    /// What is at the place, when it can be named (the view tabs, a board
    /// or the pages linking here can't).
    pub target: Option<AnchorTarget>,
    /// The item's index when the anchor was made: the place used when the
    /// target is gone or has none.
    pub item_index: usize,
    /// How far into the item the view starts.
    pub offset_in_item: Pixels,
}

/// Where a page was left: what a step of the history comes back to.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollPlace {
    /// The item at the top of the page.
    pub anchor: ScrollAnchor,
    /// How far each of the page's tables was scrolled sideways.
    pub tables_scroll_x: Vec<(ViewsOwner, Pixels)>,
}

/// A document of the history, with the place it was left at (`None` for
/// a whiteboard, which keeps its own framing, or for a page never left).
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryStep {
    /// The document to show.
    pub document: DocumentId,
    /// Where to show it from.
    pub place: Option<ScrollPlace>,
}

/// The pages visited in one window: the current one, the ones before it
/// (Back, ⌘[) and the ones after it (Forward, ⌘]).
///
/// Opening a page from anywhere (sidebar, page block, breadcrumb) is a
/// [`visit`](Self::visit): it clears the forward pages, as in a browser.
/// Every move takes the place where the current page is left, so going
/// back or forward to it returns there.
#[derive(Debug)]
pub struct NavigationHistory {
    /// Pages before the current one, the most recent last.
    back_steps: Vec<HistoryStep>,
    /// The page shown in the window.
    current_page: DocumentId,
    /// Pages left by going back, the next one last.
    forward_steps: Vec<HistoryStep>,
}

impl NavigationHistory {
    /// A history that starts on `start_page`, with nothing to go back to.
    pub fn new(start_page: DocumentId) -> Self {
        Self {
            back_steps: Vec::new(),
            current_page: start_page,
            forward_steps: Vec::new(),
        }
    }

    /// The document shown in the window: a page, a database or a
    /// whiteboard.
    pub fn current_document(&self) -> DocumentId {
        self.current_page
    }

    /// Opens `page`, leaving the current one at `place_left`. Does nothing
    /// if it is already the current page, so clicking the same page twice
    /// doesn't fill the history.
    pub fn visit(&mut self, page: DocumentId, place_left: Option<ScrollPlace>) {
        if page == self.current_page {
            return;
        }
        self.back_steps.push(self.left_step(place_left));
        self.current_page = page;
        self.forward_steps.clear();
    }

    /// Goes back one page, leaving the current one at `place_left`, and
    /// returns the step to show, or `None` at the start.
    pub fn go_back(&mut self, place_left: Option<ScrollPlace>) -> Option<HistoryStep> {
        let previous_step = self.back_steps.pop()?;
        self.forward_steps.push(self.left_step(place_left));
        self.current_page = previous_step.document;
        Some(previous_step)
    }

    /// Goes forward one page, leaving the current one at `place_left`, and
    /// returns the step to show, or `None` at the end.
    pub fn go_forward(&mut self, place_left: Option<ScrollPlace>) -> Option<HistoryStep> {
        let next_step = self.forward_steps.pop()?;
        self.back_steps.push(self.left_step(place_left));
        self.current_page = next_step.document;
        Some(next_step)
    }

    /// The current page as a step, left at `place`.
    fn left_step(&self, place: Option<ScrollPlace>) -> HistoryStep {
        HistoryStep {
            document: self.current_page,
            place,
        }
    }

    /// Forgets the back and forward pages for which `keep` returns `false`
    /// (pages that no longer exist, after an undone `/page`). The current
    /// page always stays. The same page never appears twice in a row
    /// afterwards, so Back always changes page.
    pub fn retain_pages(&mut self, mut keep: impl FnMut(DocumentId) -> bool) {
        let current_page = self.current_page;
        for steps in [&mut self.back_steps, &mut self.forward_steps] {
            steps.retain(|step| keep(step.document));
            steps.dedup_by(|later, earlier| later.document == earlier.document);
            if steps.last().map(|step| step.document) == Some(current_page) {
                steps.pop();
            }
        }
    }

    /// The page Back would show, if there is one.
    pub fn previous_document(&self) -> Option<DocumentId> {
        self.back_steps.last().map(|step| step.document)
    }

    /// Whether Back would do something (to grey out the button).
    pub fn can_go_back(&self) -> bool {
        !self.back_steps.is_empty()
    }

    /// Whether Forward would do something (to grey out the button).
    pub fn can_go_forward(&self) -> bool {
        !self.forward_steps.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Goes back without a place, giving the document shown.
    fn back(history: &mut NavigationHistory) -> Option<DocumentId> {
        history.go_back(None).map(|step| step.document)
    }

    /// Goes forward without a place, giving the document shown.
    fn forward(history: &mut NavigationHistory) -> Option<DocumentId> {
        history.go_forward(None).map(|step| step.document)
    }

    #[test]
    fn back_and_forward_retrace_the_visits() {
        let [home, travel, japan] = [DocumentId::new(), DocumentId::new(), DocumentId::new()];
        let mut history = NavigationHistory::new(home);
        history.visit(travel, None);
        history.visit(japan, None);

        assert_eq!(back(&mut history), Some(travel));
        assert_eq!(back(&mut history), Some(home));
        assert_eq!(back(&mut history), None);
        assert_eq!(history.current_document(), home);

        assert_eq!(forward(&mut history), Some(travel));
        assert_eq!(forward(&mut history), Some(japan));
        assert_eq!(forward(&mut history), None);
    }

    #[test]
    fn visiting_after_going_back_clears_forward() {
        let [home, travel, ideas] = [DocumentId::new(), DocumentId::new(), DocumentId::new()];
        let mut history = NavigationHistory::new(home);
        history.visit(travel, None);
        back(&mut history);
        history.visit(ideas, None);

        assert!(!history.can_go_forward());
        assert_eq!(back(&mut history), Some(home));
    }

    #[test]
    fn forgotten_pages_leave_the_history() {
        let [home, removed, notes] = [DocumentId::new(), DocumentId::new(), DocumentId::new()];
        let mut history = NavigationHistory::new(home);
        history.visit(removed, None);
        history.visit(home, None);
        history.visit(notes, None);
        history.retain_pages(|page| page != removed);

        assert_eq!(back(&mut history), Some(home));
        assert_eq!(back(&mut history), None, "home was twice in a row");
    }

    #[test]
    fn visiting_the_current_page_changes_nothing() {
        let home = DocumentId::new();
        let mut history = NavigationHistory::new(home);
        history.visit(home, None);
        assert!(!history.can_go_back());
        assert_eq!(history.previous_document(), None);
    }

    #[test]
    fn going_back_and_forward_returns_to_the_place_left() {
        let [table, row] = [DocumentId::new(), DocumentId::new()];
        let place = |offset: f32| ScrollPlace {
            anchor: ScrollAnchor {
                target: Some(AnchorTarget::Row(row)),
                item_index: 40,
                offset_in_item: gpui::px(offset),
            },
            tables_scroll_x: Vec::new(),
        };
        let mut history = NavigationHistory::new(table);
        history.visit(row, Some(place(10.)));
        let back_step = history.go_back(Some(place(3.))).unwrap();
        assert_eq!(back_step.document, table);
        assert_eq!(back_step.place, Some(place(10.)));
        let forward_step = history.go_forward(None).unwrap();
        assert_eq!(forward_step.place, Some(place(3.)));
    }
}
