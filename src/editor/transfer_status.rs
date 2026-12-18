//! The status bar: a small bar at the bottom-left of the window saying what
//! the app is fetching or writing for the user right now ("Saving cat.png…",
//! "Keeping the full-size image…"). It stays while the work lasts and goes
//! when it ends; the result, if worth saying, is a toast (see `toast`).

use gpui::{AnyElement, Context, anchored, deferred, div, point, prelude::*, px};

use super::Editor;
use crate::theme;

/// Room between the bar and the window's edges, in pixels.
const STATUS_BAR_INSET: f32 = 12.;

/// A piece of work in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Transfer {
    /// Tells it from the others when it ends.
    id: u64,
    /// What is being done, written as a sentence ending in "…".
    label: String,
}

impl Editor {
    /// Starts showing `label` in the status bar, and gives the number to
    /// end it with.
    pub(super) fn begin_transfer(
        &mut self,
        label: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> u64 {
        self.next_transfer += 1;
        let id = self.next_transfer;
        self.transfers.push(Transfer {
            id,
            label: label.into(),
        });
        cx.notify();
        id
    }

    /// Stops showing the transfer `id`. The caller redraws.
    pub(super) fn end_transfer(&mut self, id: u64) {
        self.transfers.retain(|transfer| transfer.id != id);
    }

    /// The status bar, when something is in progress.
    pub(super) fn render_transfer_status(
        &self,
        window_size: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let transfer = self.transfers.last()?;
        let palette = theme::palette(cx);
        let more = self.transfers.len() - 1;
        let label = if more == 0 {
            transfer.label.clone()
        } else {
            format!("{} (+{more})", transfer.label)
        };
        let bar = div()
            .id("transfer-status")
            .debug_selector(|| "transfer-status".to_string())
            .px(px(10.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(palette.surface)
            .border_1()
            .border_color(palette.stroke)
            .font_family(theme::UI_FONT_FAMILY)
            .text_size(px(12.))
            .text_color(palette.text_muted)
            .child(label);
        Some(
            deferred(
                anchored()
                    .position(point(
                        px(STATUS_BAR_INSET),
                        window_size.height - px(STATUS_BAR_INSET + 26.),
                    ))
                    .child(bar),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{BlockKind, Caret};
    use gpui::TestAppContext;

    use crate::editor::test_support::open_editor;

    #[gpui::test]
    fn the_bar_shows_the_last_transfer_until_it_ends(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(
            cx,
            &[(BlockKind::Title, "T", 0), (BlockKind::Paragraph, "", 0)],
            Caret::new(1, 0),
        );
        assert!(cx.debug_bounds("transfer-status").is_none());
        let first = editor.update(cx, |editor, cx| editor.begin_transfer("Saving a.png…", cx));
        let second = editor.update(cx, |editor, cx| editor.begin_transfer("Saving b.png…", cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("transfer-status").is_some());
        editor.update(cx, |editor, cx| {
            editor.end_transfer(second);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("transfer-status").is_some(), "one is left");
        editor.update(cx, |editor, cx| {
            editor.end_transfer(first);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("transfer-status").is_none());
    }
}
