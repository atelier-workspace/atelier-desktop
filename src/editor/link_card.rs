//! The link card: hovering a link in the text shows, under it, its address
//! with buttons to edit it (the link field of `link_editor`), copy it or
//! take the link off. A click on the link still opens it; the card is how
//! a link made earlier is changed with the mouse.
//!
//! The card stays while the mouse is over the link or over the card itself,
//! and goes a moment after it left both (time to move from the link to the
//! card), when the page changes or a field opens.

use std::ops::Range;
use std::time::Duration;

use atelier_core::{BlockKind, EditKind};
use gpui::{
    AnyElement, ClipboardItem, Context, MouseButton, Pixels, Point, anchored, deferred, div,
    prelude::*, px, svg,
};

use super::Editor;
use super::tooltip;
use crate::theme;

/// How long the card stays after the mouse left the link and the card.
const HIDE_DELAY: Duration = Duration::from_millis(400);

/// The link under the mouse, and where its card opens.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct LinkCard {
    /// The block holding the link.
    pub(super) block_index: usize,
    /// The linked bytes of its text.
    pub(super) range: Range<usize>,
    /// The link's address.
    pub(super) url: String,
    /// Where the card opens, under the link, in the window.
    position: Point<Pixels>,
    /// Whether the mouse is over the card: it then stays though the mouse
    /// left the link.
    pub(super) card_hovered: bool,
    /// Whether the mouse is over the link itself.
    link_hovered: bool,
    /// Counts the times the mouse left: a hide asked earlier is dropped
    /// when the mouse came back since.
    leaves: u32,
}

impl Editor {
    /// A mouse move with no button held over the page: shows the card of
    /// the link under the mouse, or hides it once the mouse left both the
    /// link and the card.
    pub(super) fn follow_link_hover(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.is_read_only() || self.has_focused_field() {
            return self.hide_link_card(cx);
        }
        let under_mouse = self.link_under(position);
        match (under_mouse, &self.link_card) {
            (Some((block_index, range, _)), Some(card))
                if card.block_index == block_index && card.range == range =>
            {
                if let Some(card) = &mut self.link_card {
                    card.link_hovered = true;
                }
            }
            (Some((block_index, range, url)), _) => {
                let card_position = self.field_position_below(block_index, range.start);
                self.link_card = Some(LinkCard {
                    block_index,
                    range,
                    url,
                    position: card_position,
                    card_hovered: false,
                    link_hovered: true,
                    leaves: 0,
                });
                cx.notify();
            }
            (None, Some(card)) if !card.card_hovered && card.link_hovered => {
                self.hide_link_card_soon(cx);
            }
            (None, _) => {}
        }
    }

    /// The link drawn under `position` in the open page: its block, its
    /// bytes and its address.
    fn link_under(&self, position: Point<Pixels>) -> Option<(usize, Range<usize>, String)> {
        (1..self.page().blocks.len()).find_map(|block_index| {
            let bounds = self.pane.block_list.bounds_for_item(block_index)?;
            if !bounds.contains(&position) {
                return None;
            }
            if self.url_block_text_at_point(block_index, position) {
                let length = self.page().blocks[block_index].text.len();
                let address = self.url_block_address(block_index)?;
                return Some((block_index, 0..length, address));
            }
            let (range, url) = self.link_mark_at_point(block_index, position)?;
            Some((block_index, range, url))
        })
    }

    /// Whether the mouse is over a link of the block `block_index` (not over
    /// its card): a click there opens the link.
    pub(super) fn hovers_link_of(&self, block_index: usize) -> bool {
        self.link_card
            .as_ref()
            .is_some_and(|card| card.block_index == block_index && card.link_hovered)
    }

    /// Hides the link card, if shown.
    /// The mouse left the link or the card: the card goes after
    /// [`HIDE_DELAY`], unless the mouse is back on either by then.
    fn hide_link_card_soon(&mut self, cx: &mut Context<Self>) {
        let Some(card) = &mut self.link_card else {
            return;
        };
        card.link_hovered = false;
        card.leaves += 1;
        let leaves = card.leaves;
        cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(HIDE_DELAY).await;
            editor
                .update(cx, |editor, cx| {
                    let still_away = editor.link_card.as_ref().is_some_and(|card| {
                        card.leaves == leaves && !card.card_hovered && !card.link_hovered
                    });
                    if still_away {
                        editor.hide_link_card(cx);
                    }
                })
                .ok();
        })
        .detach();
    }

    pub(super) fn hide_link_card(&mut self, cx: &mut Context<Self>) {
        if self.link_card.take().is_some() {
            cx.notify();
        }
    }

    /// "Edit link" on the card: the link field opens on the link, holding
    /// its address.
    fn edit_link_from_card(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.link_card.take() else {
            return;
        };
        if self.link_still_there(&card) {
            self.edit_link(card.block_index, card.range, card.url, cx);
        }
    }

    /// "Remove link" on the card: the text stays, without the link.
    fn remove_link_from_card(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.link_card.take() else {
            return;
        };
        if self.link_still_there(&card) {
            self.start_undo_step(EditKind::Other);
            self.edit_page(|page| {
                // A URL block becomes text, its address kept.
                if page.blocks[card.block_index].kind == BlockKind::Url {
                    page.turn_blocks_into(
                        card.block_index..card.block_index + 1,
                        BlockKind::Paragraph,
                    );
                } else {
                    page.set_link(card.block_index, card.range, None);
                }
            });
        }
        cx.notify();
    }

    /// Whether the card's link is still in its block (the page may have
    /// changed under the card).
    fn link_still_there(&self, card: &LinkCard) -> bool {
        let Some(block) = self.page().blocks.get(card.block_index) else {
            return false;
        };
        if block.kind == BlockKind::Url {
            return self.url_block_address(card.block_index).as_deref() == Some(&card.url);
        }
        self.page()
            .link_at(card.block_index, card.range.start)
            .is_some_and(|(range, url)| range == card.range && url == card.url)
    }

    /// The card, when a link is hovered.
    pub(super) fn render_link_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.link_card.as_ref()?;
        let palette = theme::palette(cx);
        let button = |id: &'static str, icon: &'static str, caption: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .size(px(26.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|button| button.bg(palette.hover))
                .tooltip(tooltip::plain(caption))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    svg()
                        .path(icon)
                        .size(px(15.))
                        .text_color(palette.text_muted),
                )
        };
        let copied = card.url.clone();
        let address = div()
            .id("link-card-address")
            .min_w_0()
            .flex_1()
            .px(px(6.))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(12.))
            .text_color(palette.text_muted)
            .tooltip(tooltip::text(card.url.clone()))
            .child(card.url.clone());
        let panel = self
            .menu_panel("link-card", cx)
            .w(px(320.))
            .p(px(4.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.))
            .on_hover(cx.listener(|editor, hovered: &bool, _, cx| {
                if let Some(card) = &mut editor.link_card {
                    card.card_hovered = *hovered;
                    if !*hovered {
                        editor.hide_link_card_soon(cx);
                    }
                }
            }))
            .child(address)
            .child(
                button("link-card-edit", "icons/pencil-line.svg", "Edit link")
                    .on_click(cx.listener(|editor, _, _, cx| editor.edit_link_from_card(cx))),
            )
            .child(
                button("link-card-copy", "icons/copy.svg", "Copy link").on_click(cx.listener(
                    move |editor, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                        editor.hide_link_card(cx);
                        editor.show_toast("Link copied".to_string(), None, cx);
                    },
                )),
            )
            .child(
                button("link-card-remove", "icons/trash-2.svg", "Remove link")
                    .on_click(cx.listener(|editor, _, _, cx| editor.remove_link_from_card(cx))),
            );
        Some(
            deferred(
                anchored()
                    .position(card.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(panel),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::editor::test_support::{click, open_editor};
    use atelier_core::Caret;

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "Links", 0),
        (BlockKind::Paragraph, "read the docs here", 0),
    ];

    /// Links "docs" in the paragraph and hovers it.
    fn hovered_link(
        cx: &mut TestAppContext,
    ) -> (gpui::Entity<Editor>, &mut gpui::VisualTestContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, _| {
            editor.edit_page(|page| page.set_link(1, 9..13, Some("https://a.test/".to_string())));
        });
        cx.run_until_parked();
        let position = editor.read_with(cx, |editor, _| {
            let start = editor.position_of_offset(1, 10).unwrap();
            gpui::point(start.x, start.y + px(8.))
        });
        cx.simulate_mouse_move(position, None, gpui::Modifiers::none());
        cx.run_until_parked();
        (editor, cx)
    }

    #[gpui::test]
    fn hovering_a_link_shows_its_card_with_its_address(cx: &mut TestAppContext) {
        let (editor, cx) = hovered_link(cx);
        editor.read_with(cx, |editor, _| {
            let card = editor.link_card.as_ref().expect("the card is shown");
            assert_eq!(card.url, "https://a.test/");
            assert_eq!(card.range, 9..13);
        });
        assert!(cx.debug_bounds("link-card-edit").is_some());
    }

    #[gpui::test]
    fn edit_link_opens_the_field_with_the_address(cx: &mut TestAppContext) {
        let (editor, cx) = hovered_link(cx);
        click("link-card-edit", cx);
        editor.read_with(cx, |editor, _| {
            let field = &editor.link_editor.as_ref().expect("the field").field;
            assert_eq!(field.text(), "https://a.test/");
            assert!(editor.link_card.is_none());
        });
        cx.simulate_input("https://b.test/");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let (range, url) = editor.page().link_at(1, 10).unwrap();
            assert_eq!((range, url.as_str()), (9..13, "https://b.test/"));
        });
    }

    #[gpui::test]
    fn remove_link_keeps_the_text_without_the_link(cx: &mut TestAppContext) {
        let (editor, cx) = hovered_link(cx);
        click("link-card-remove", cx);
        editor.read_with(cx, |editor, _| {
            assert!(editor.page().link_at(1, 10).is_none());
            assert_eq!(editor.page().blocks[1].text, "read the docs here");
        });
    }

    /// A page whose paragraph is turned into a URL block, the mouse over
    /// its address.
    fn hovered_url_block(
        cx: &mut TestAppContext,
    ) -> (gpui::Entity<Editor>, &mut gpui::VisualTestContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.edit_page(|page| {
                page.blocks[1].text = "https://a.test/page".to_string();
                page.turn_blocks_into(1..2, atelier_core::BlockKind::Url);
            });
            cx.notify();
        });
        cx.run_until_parked();
        let position = editor.read_with(cx, |editor, _| {
            let start = editor.position_of_offset(1, 4).unwrap();
            gpui::point(start.x, start.y + px(8.))
        });
        cx.simulate_mouse_move(position, None, gpui::Modifiers::none());
        cx.run_until_parked();
        (editor, cx)
    }

    #[gpui::test]
    fn a_url_block_has_the_card_and_a_click_opens_it(cx: &mut TestAppContext) {
        let (editor, cx) = hovered_url_block(cx);
        let position = editor.read_with(cx, |editor, _| {
            let card = editor.link_card.as_ref().expect("the card is shown");
            assert_eq!(card.url, "https://a.test/page");
            assert!(editor.hovers_link_of(1), "the hand cursor");
            let start = editor.position_of_offset(1, 4).unwrap();
            gpui::point(start.x, start.y + px(8.))
        });
        cx.simulate_click(position, gpui::Modifiers::none());
        assert_eq!(cx.opened_url().as_deref(), Some("https://a.test/page"));
    }

    #[gpui::test]
    fn editing_a_url_block_from_its_card_replaces_its_address(cx: &mut TestAppContext) {
        let (editor, cx) = hovered_url_block(cx);
        click("link-card-edit", cx);
        cx.simulate_input("https://b.test/");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            assert_eq!(block.kind, atelier_core::BlockKind::Url);
            assert_eq!(block.text, "https://b.test/");
        });
    }

    #[gpui::test]
    fn removing_the_link_of_a_url_block_makes_it_text(cx: &mut TestAppContext) {
        let (editor, cx) = hovered_url_block(cx);
        click("link-card-remove", cx);
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            assert_eq!(block.kind, atelier_core::BlockKind::Paragraph);
            assert_eq!(block.text, "https://a.test/page");
        });
    }

    #[gpui::test]
    fn the_card_stays_a_moment_after_the_mouse_left_the_link(cx: &mut TestAppContext) {
        let (editor, cx) = hovered_link(cx);
        // Off the link, on the way to the card.
        let away = editor.read_with(cx, |editor, _| {
            let end = editor.position_of_offset(1, 1).unwrap();
            gpui::point(end.x, end.y + px(8.))
        });
        cx.simulate_mouse_move(away, None, gpui::Modifiers::none());
        cx.executor().advance_clock(HIDE_DELAY / 2);
        cx.run_until_parked();
        assert!(cx.debug_bounds("link-card-edit").is_some(), "still there");
        cx.executor().advance_clock(HIDE_DELAY);
        cx.run_until_parked();
        assert!(cx.debug_bounds("link-card-edit").is_none(), "gone");
        editor.read_with(cx, |editor, _| assert!(editor.link_card.is_none()));
    }

    #[gpui::test]
    fn the_card_stays_when_the_mouse_comes_back_to_the_link(cx: &mut TestAppContext) {
        let (editor, cx) = hovered_link(cx);
        let (away, back) = editor.read_with(cx, |editor, _| {
            let end = editor.position_of_offset(1, 1).unwrap();
            let on_link = editor.position_of_offset(1, 10).unwrap();
            (
                gpui::point(end.x, end.y + px(8.)),
                gpui::point(on_link.x, on_link.y + px(8.)),
            )
        });
        cx.simulate_mouse_move(away, None, gpui::Modifiers::none());
        cx.simulate_mouse_move(back, None, gpui::Modifiers::none());
        cx.executor().advance_clock(HIDE_DELAY * 2);
        cx.run_until_parked();
        assert!(cx.debug_bounds("link-card-edit").is_some());
    }

    #[gpui::test]
    fn a_url_block_typed_without_its_scheme_is_a_link_too(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.edit_page(|page| {
                page.blocks[1].text = "example.org/docs".to_string();
                page.turn_blocks_into(1..2, atelier_core::BlockKind::Url);
            });
            cx.notify();
        });
        cx.run_until_parked();
        let position = editor.read_with(cx, |editor, _| {
            let start = editor.position_of_offset(1, 4).unwrap();
            gpui::point(start.x, start.y + px(8.))
        });
        cx.simulate_mouse_move(position, None, gpui::Modifiers::none());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let card = editor.link_card.as_ref().expect("the card is shown");
            assert_eq!(card.url, "https://example.org/docs");
        });
        cx.simulate_click(position, gpui::Modifiers::none());
        assert_eq!(cx.opened_url().as_deref(), Some("https://example.org/docs"));
    }
}
