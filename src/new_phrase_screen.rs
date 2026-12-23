//! The window that gives the atelier a new recovery phrase (ADR 0110 §10):
//! what it changes and the 24 new words, then three of them asked back.
//! Only after that check is the phrase changed: closed before, the window
//! changes nothing.

use atelier_core::RecoveryPhrase;
use gpui::{
    Context, FocusHandle, Focusable, KeyDownEvent, Render, SharedString, WeakEntity, Window, div,
    prelude::*, px,
};
use zeroize::Zeroizing;

use crate::editor::Editor;
use crate::key_screens::{button, explanation, screen_frame, sentence, title};
use crate::onboarding::phrase::{ASKED_WORD_COUNT, copy_for_a_minute, random_places, words_grid};
use crate::{startup, theme, window_frame};

/// Where the window is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The words to keep.
    Words,
    /// Three of them, asked back.
    Check,
    /// The phrase was changed.
    Done,
}

/// The content of the window.
pub struct NewPhraseScreen {
    /// The editor whose atelier gets the phrase.
    editor: WeakEntity<Editor>,
    phrase: RecoveryPhrase,
    /// The places (from 0) of the words asked back.
    asked: [usize; ASKED_WORD_COUNT],
    /// What was typed for them, with spaces between.
    typed: Zeroizing<String>,
    step: Step,
    /// Whether the words were copied (the button says so).
    copied: bool,
    error: Option<SharedString>,
    focus_handle: FocusHandle,
}

impl NewPhraseScreen {
    /// A window that shows `phrase`, drawn for the atelier of `editor`.
    pub fn new(editor: WeakEntity<Editor>, phrase: RecoveryPhrase, cx: &mut Context<Self>) -> Self {
        Self {
            editor,
            phrase,
            asked: random_places(),
            typed: Zeroizing::new(String::new()),
            step: Step::Words,
            copied: false,
            error: None,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Whether the words typed are those asked for.
    fn is_verified(&self) -> bool {
        let words = self.phrase.words();
        let asked = self.asked.iter().map(|place| words[*place]);
        self.typed.split_whitespace().eq(asked)
    }

    /// "Words 3, 12 and 20", those asked for.
    fn asked_words(&self) -> String {
        let [first, second, third] = self.asked.map(|place| place + 1);
        format!("Words {first}, {second} and {third}")
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if self.step != Step::Check || keystroke.modifiers.platform || keystroke.modifiers.control {
            return;
        }
        match keystroke.key.as_str() {
            "enter" => return self.change(cx),
            "backspace" => {
                self.typed.pop();
            }
            _ => {
                let letters = keystroke.key_char.iter().flat_map(|text| text.chars());
                self.typed.extend(
                    letters
                        .filter(|letter| letter.is_ascii_alphabetic() || *letter == ' ')
                        .map(|letter| letter.to_ascii_lowercase()),
                );
            }
        }
        self.error = None;
        cx.notify();
    }

    fn show(&mut self, step: Step, cx: &mut Context<Self>) {
        self.step = step;
        self.typed = Zeroizing::new(String::new());
        self.error = None;
        cx.notify();
    }

    /// Changes the phrase, once the words are checked. A failure is said, and
    /// it can be tried again.
    fn change(&mut self, cx: &mut Context<Self>) {
        if !self.is_verified() {
            self.error = Some("These aren't the words asked for.".into());
            return cx.notify();
        }
        let phrase = &self.phrase;
        let changed = self.editor.update(cx, |editor, cx| {
            let mut vault = startup::this_device_vault();
            editor.change_recovery_phrase(phrase, vault.as_mut(), cx)
        });
        match changed.unwrap_or_else(|_| Err("Atelier's window was closed".to_string())) {
            Ok(()) => self.show(Step::Done, cx),
            Err(error) => {
                self.error = Some(sentence(&error).into());
                cx.notify();
            }
        }
    }

    fn words_step(&self, cx: &mut Context<Self>) -> gpui::Div {
        let copy_label = if self.copied {
            "Copied for a minute"
        } else {
            "Copy"
        };
        step()
            .child(title("Your new recovery phrase"))
            .child(explanation(
                "Keep these 24 words, in order, in place of the former ones. They will be the \
                 only ones that open your atelier.",
                cx,
            ))
            .child(words_grid(&self.phrase.words(), cx))
            .child(explanation(
                "Your other devices take the new phrase when they are next around. A device you \
                 removed doesn't get it: it keeps what it has, but can't sync any more. Backups \
                 you copied elsewhere before still open with the former phrase.",
                cx,
            ))
            .child(
                buttons()
                    .child(
                        button("new-phrase-cancel", "Cancel", false, cx)
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .child(
                        button("new-phrase-copy", copy_label, false, cx).on_click(cx.listener(
                            |screen, _, _, cx| {
                                copy_for_a_minute(&screen.phrase.words(), cx);
                                screen.copied = true;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button("new-phrase-kept", "I kept them", true, cx)
                            .on_click(cx.listener(|screen, _, _, cx| screen.show(Step::Check, cx))),
                    ),
            )
    }

    fn check_step(&self, cx: &mut Context<Self>) -> gpui::Div {
        let palette = *theme::palette(cx);
        let (typed, color) = if self.typed.is_empty() {
            (
                "Three words, with a space between them".into(),
                palette.placeholder,
            )
        } else {
            (SharedString::from(self.typed.to_string()), palette.text)
        };
        step()
            .child(title("Check your new phrase"))
            .child(format!(
                "{} of your new phrase, in this order:",
                self.asked_words()
            ))
            .child(
                div()
                    .p(px(12.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(palette.stroke)
                    .text_color(color)
                    .child(typed),
            )
            .children(self.error.clone().map(|error| {
                div()
                    .text_size(px(13.))
                    .text_color(palette.danger)
                    .child(error)
            }))
            .child(
                buttons()
                    .child(
                        button("new-phrase-back", "Show the words again", false, cx)
                            .on_click(cx.listener(|screen, _, _, cx| screen.show(Step::Words, cx))),
                    )
                    .child(
                        button("new-phrase-change", "Change the phrase", true, cx)
                            .on_click(cx.listener(|screen, _, _, cx| screen.change(cx))),
                    ),
            )
    }

    fn done_step(&self, cx: &mut Context<Self>) -> gpui::Div {
        step()
            .debug_selector(|| "new-phrase-done".to_string())
            .child(title("Your phrase was changed"))
            .child(explanation(
                "The former words don't open your atelier any more. Open Atelier on your other \
                 devices, on this network, for them to take the new phrase.",
                cx,
            ))
            .child(
                buttons().child(
                    button("new-phrase-close", "Done", true, cx)
                        .on_click(|_, window, _| window.remove_window()),
                ),
            )
    }
}

/// A step's column.
fn step() -> gpui::Div {
    div().flex().flex_col().gap(px(14.))
}

/// The buttons at a step's end.
fn buttons() -> gpui::Div {
    div().flex().gap(px(10.))
}

impl Focusable for NewPhraseScreen {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for NewPhraseScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.step {
            Step::Words => self.words_step(cx),
            Step::Check => self.check_step(cx),
            Step::Done => self.done_step(cx),
        };
        let screen = screen_frame(window, cx)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(content);
        window_frame::frame(screen, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::Caret;
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::{click, is_drawn, new_atelier, open_editor_on};

    /// The window over an editor open on an atelier's workspace.
    fn open(
        cx: &mut TestAppContext,
    ) -> (
        tempfile::TempDir,
        Entity<Editor>,
        Entity<NewPhraseScreen>,
        &mut VisualTestContext,
    ) {
        let data = tempfile::tempdir().unwrap();
        let mut atelier = new_atelier(data.path());
        let mut home = atelier.create_workspace("Home").unwrap();
        let page = home.create_page("Today");
        home.save_changes().unwrap();
        let (editor, cx) = open_editor_on(cx, home, page, Caret::new(0, 0));
        editor.update(cx, |editor, _| editor.use_atelier(atelier));
        let phrase = RecoveryPhrase::generate().unwrap();
        let target = editor.downgrade();
        let (screen, cx) = cx.add_window_view(|_, cx| NewPhraseScreen::new(target, phrase, cx));
        cx.update(|window, cx| {
            let focus_handle = screen.read(cx).focus_handle(cx);
            window.focus(&focus_handle, cx);
        });
        (data, editor, screen, cx)
    }

    /// Whether the atelier of `editor` has the phrase of `screen`.
    fn is_changed(
        editor: &Entity<Editor>,
        screen: &Entity<NewPhraseScreen>,
        cx: &mut VisualTestContext,
    ) -> bool {
        cx.read(|cx| {
            let phrase = &screen.read(cx).phrase;
            editor.read(cx).is_recovery_phrase(phrase).unwrap()
        })
    }

    #[gpui::test]
    fn the_phrase_changes_only_once_its_words_are_checked(cx: &mut TestAppContext) {
        let (_data, editor, screen, cx) = open(cx);
        click("new-phrase-kept", cx);
        cx.simulate_input("not these words");
        click("new-phrase-change", cx);
        assert!(!is_drawn("new-phrase-done", cx));
        assert!(!is_changed(&editor, &screen, cx));

        // The words are read again, then typed.
        click("new-phrase-back", cx);
        click("new-phrase-kept", cx);
        let asked = screen.read_with(cx, |screen, _| {
            let words = screen.phrase.words();
            screen.asked.map(|place| words[place]).join(" ")
        });
        cx.simulate_input(&asked);
        cx.simulate_keystrokes("enter");

        assert!(is_drawn("new-phrase-done", cx));
        assert!(is_changed(&editor, &screen, cx));
    }

    #[gpui::test]
    fn a_window_closed_before_the_check_changes_nothing(cx: &mut TestAppContext) {
        let (_data, editor, screen, cx) = open(cx);
        click("new-phrase-cancel", cx);
        assert!(!is_changed(&editor, &screen, cx));
    }
}
