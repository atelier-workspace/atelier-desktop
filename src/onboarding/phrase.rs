//! The three screens of the recovery phrase: what it is for, the 24 words to
//! keep, and a check that they were kept. Only after that check is the
//! atelier made (ADR 0065 in the docs repository).

use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, Instant};

use atelier_core::{KeyVault, NewAtelier, RECOVERY_PHRASE_WORD_COUNT};
use gpui::{
    App, AsyncApp, ClipboardItem, Context, CursorStyle, Div, FontWeight, KeyDownEvent,
    SharedString, Task, Window, div, prelude::*, px, svg,
};
use zeroize::Zeroizing;

use super::Onboarding;
use crate::arrival_screen::NEW_WORKSPACE_NAME;
use crate::editor::{blink_opacity, until_next_fade};
use crate::joining::JoinInto;
use crate::key_screens::{PhraseTarget, button, sentence, title};
use crate::startup::{self, Startup};
use crate::theme;

/// How long copied words stay in the clipboard.
const CLIPBOARD_LIFETIME: Duration = Duration::from_secs(60);

/// How many words the check asks for, each from its own part of the phrase.
pub(crate) const ASKED_WORD_COUNT: usize = 3;

/// The questions of the first screen, and their answers.
const EXPLANATIONS: [(&str, &str); 3] = [
    (
        "When will I need it?",
        "On a new computer, after the keychain is reset, or to open a backup. Day to day, \
         this computer opens your pages for you.",
    ),
    (
        "Where should I keep it?",
        "In a password manager (Apple Passwords, Bitwarden, 1Password…), or on paper in a \
         safe place. Not in Atelier, and not as a screenshot.",
    ),
    (
        "What if I lose it?",
        "While this computer has the key, everything still opens. Without the key and without \
         the phrase, your pages are lost: nobody can recover them, not even us.",
    ),
];

/// What the three screens keep, from one to another.
pub(super) struct Phrase {
    /// `None` once another window took it, to join.
    pub(super) new_atelier: Option<Box<NewAtelier>>,
    /// Where the new atelier's key goes.
    pub(super) vault: Box<dyn KeyVault>,
    pub(super) words: Vec<&'static str>,
    /// Whether the words were copied (the screen says so).
    copied: bool,
    /// The places (from 0) of the words the check asks for.
    pub(super) asked: [usize; ASKED_WORD_COUNT],
    /// What was typed for each of them.
    typed: [Zeroizing<String>; ASKED_WORD_COUNT],
    /// The field the keyboard writes in.
    active_field: usize,
    /// When the keyboard or the mouse last moved the caret: its blink starts
    /// over from solid.
    last_activity: Instant,
    /// Wakes the window when the caret's next fade starts.
    blink_timer: Option<Task<()>>,
    /// Why the atelier couldn't be made.
    error: Option<SharedString>,
}

impl Phrase {
    pub(super) fn new(new_atelier: Box<NewAtelier>, vault: Box<dyn KeyVault>) -> Self {
        Self {
            words: new_atelier.phrase().words(),
            new_atelier: Some(new_atelier),
            vault,
            copied: false,
            asked: random_places(),
            typed: Default::default(),
            active_field: 0,
            last_activity: Instant::now(),
            blink_timer: None,
            error: None,
        }
    }

    /// Shows the caret solid again, as after any move.
    pub(super) fn wake_caret(&mut self) {
        self.last_activity = Instant::now();
        self.blink_timer = None;
    }

    /// Whether what was typed in field `field` is the word asked for.
    fn is_right(&self, field: usize) -> bool {
        *self.typed[field] == self.words[self.asked[field]]
    }

    /// Whether every asked word was typed right.
    pub(super) fn is_verified(&self) -> bool {
        (0..ASKED_WORD_COUNT).all(|field| self.is_right(field))
    }
}

/// One place in each third of the phrase, different from one launch to the
/// next. Not a secret: it only chooses which words are asked for.
pub(crate) fn random_places() -> [usize; ASKED_WORD_COUNT] {
    let part = RECOVERY_PHRASE_WORD_COUNT / ASKED_WORD_COUNT;
    let random = RandomState::new();
    std::array::from_fn(|field| field * part + random.hash_one(field) as usize % part)
}

/// Copies `words`, and empties the clipboard after [`CLIPBOARD_LIFETIME`] if
/// it still holds them.
pub(crate) fn copy_for_a_minute(words: &[&'static str], cx: &mut App) {
    let words = Zeroizing::new(words.join(" "));
    cx.write_to_clipboard(ClipboardItem::new_string(words.to_string()));
    // On the app, not on a window: it may be closed by then.
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(CLIPBOARD_LIFETIME).await;
        cx.update(|cx| {
            let held = cx.read_from_clipboard().and_then(|item| item.text());
            if held.as_deref() == Some(words.as_str()) {
                cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
            }
        });
    })
    .detach();
}

impl Onboarding {
    /// How visible the caret is in this frame, asking for the next one the
    /// way the editor's caret does.
    pub(super) fn blink_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let since_activity = self.phrase.last_activity.elapsed();
        let wait = until_next_fade(since_activity);
        if wait.is_zero() {
            window.request_animation_frame();
            self.phrase.blink_timer = None;
        } else if self.phrase.blink_timer.is_none() {
            self.phrase.blink_timer = Some(cx.spawn(async move |onboarding, cx| {
                cx.background_executor().timer(wait).await;
                onboarding
                    .update(cx, |onboarding, cx| {
                        onboarding.phrase.blink_timer = None;
                        cx.notify();
                    })
                    .ok();
            }));
        }
        blink_opacity(since_activity)
    }

    fn copy_words(&mut self, cx: &mut Context<Self>) {
        copy_for_a_minute(&self.phrase.words, cx);
        self.phrase.copied = true;
        cx.notify();
    }

    /// Opens the print panel on the words.
    #[cfg(target_os = "macos")]
    fn print_words(&mut self, cx: &mut Context<Self>) {
        let words = self.phrase.words.clone();
        // In a task of its own: macOS calls back into the app while it
        // opens the panel, which mustn't happen in the middle of a click.
        cx.spawn(async move |_, _| super::print::print_words(&words))
            .detach();
    }

    /// The keyboard on the check screen: letters go to the active field, Tab
    /// changes field, Enter opens Atelier.
    pub(super) fn type_word(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.platform || keystroke.modifiers.control {
            return;
        }
        self.phrase.wake_caret();
        let phrase = &mut self.phrase;
        match keystroke.key.as_str() {
            "enter" => return self.create_atelier(window, cx),
            "tab" => {
                // Shift goes back: forward by all the fields but one.
                let step = if keystroke.modifiers.shift {
                    ASKED_WORD_COUNT - 1
                } else {
                    1
                };
                phrase.active_field = (phrase.active_field + step) % ASKED_WORD_COUNT;
            }
            "backspace" => {
                phrase.typed[phrase.active_field].pop();
            }
            _ => {
                let letters = keystroke.key_char.iter().flat_map(|text| text.chars());
                phrase.typed[phrase.active_field].extend(
                    letters
                        .filter(char::is_ascii_alphabetic)
                        .map(|letter| letter.to_ascii_lowercase()),
                );
            }
        }
        cx.notify();
    }

    /// "Already use Atelier on another device?": asks for the phrase of the
    /// atelier to join instead (ADR 0106), and closes the onboarding.
    pub(super) fn join_instead(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(new_atelier) = self.phrase.new_atelier.take() else {
            return;
        };
        let vault = std::mem::replace(&mut self.phrase.vault, startup::this_device_vault());
        let into = JoinInto::New(Some(new_atelier));
        crate::open_phrase_window(PhraseTarget::Join(into), vault, cx);
        window.remove_window();
    }

    /// Makes the atelier and opens it, once the words are checked: on a new
    /// workspace, or on one this computer already had. A failure is said on
    /// the screen, and it can be tried again with the same phrase.
    pub(super) fn create_atelier(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.phrase.is_verified() {
            return;
        }
        let Some(new_atelier) = &mut self.phrase.new_atelier else {
            return;
        };
        let mut atelier = match new_atelier.create(self.phrase.vault.as_mut()) {
            Ok(atelier) => atelier,
            Err(error) => {
                self.phrase.error = Some(sentence(&error.to_string()).into());
                return cx.notify();
            }
        };
        self.phrase.new_atelier = None;
        window.remove_window();
        if !self.adopts
            && let Err(error) = atelier.create_workspace(NEW_WORKSPACE_NAME)
        {
            // The atelier's own window then offers to make one again.
            log::error!("the first workspace couldn't be made: {error}");
        }
        let (startup, atelier) =
            startup::open_last_workspace(atelier, startup::this_device_vault());
        let chosen = self.import.pending();
        match (startup, atelier, chosen) {
            (Startup::Ready(workspace, start_page), Some(atelier), Some(chosen)) => {
                crate::held_atelier::hold(atelier, cx);
                let editor = crate::open_editor_window(*workspace, start_page, cx);
                if let Err(error) =
                    editor.update(cx, |editor, _, cx| editor.import_on_opening(chosen, cx))
                {
                    log::warn!("the chosen import couldn't start: {error}");
                }
            }
            (startup, atelier, _) => crate::show_startup(startup, atelier, cx),
        }
    }
}

/// What the phrase is for, before it is shown.
pub(super) fn explanation_screen(cx: &App) -> impl IntoElement {
    let palette = *theme::palette(cx);
    let safe = div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .w(px(360.))
        .p(px(28.))
        .rounded(px(12.))
        .border_1()
        .border_color(palette.stroke)
        .bg(palette.page)
        .child(
            svg()
                .path("icons/lock.svg")
                .size(px(48.))
                .text_color(palette.accent),
        )
        .child(title("Your pages are in a safe"))
        .child(div().text_color(palette.text_muted).child(
            "Atelier encrypts them. Your recovery phrase, 24 words, is the spare key to that safe.",
        ));
    let answers = EXPLANATIONS.map(|(question, answer)| {
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(question))
            .child(div().text_color(palette.text_muted).child(answer))
    });
    div()
        .debug_selector(|| "onboarding-explanation".to_string())
        .flex()
        .items_center()
        .gap(px(40.))
        .child(safe)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .w(px(420.))
                .children(answers),
        )
}

/// The words of a recovery phrase, numbered, as many a line as fit.
pub(crate) fn words_grid(words: &[&'static str], cx: &App) -> Div {
    let palette = *theme::palette(cx);
    let words = words.iter().enumerate().map(|(index, word)| {
        div()
            .w(px(132.))
            .flex()
            .gap(px(6.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(6.))
            .bg(palette.field)
            .font_family(theme::CODE_FONT_FAMILY)
            .text_size(px(13.))
            .child(
                div()
                    .w(px(20.))
                    .text_color(palette.text_muted)
                    .child(format!("{}", index + 1)),
            )
            .child(*word)
    });
    div().flex().flex_wrap().gap(px(6.)).children(words)
}

/// The 24 words, and the button that copies them.
pub(super) fn words_screen(phrase: &Phrase, cx: &mut Context<Onboarding>) -> impl IntoElement {
    let palette = *theme::palette(cx);
    let copy_label = if phrase.copied {
        "Copied"
    } else {
        "Copy the words"
    };
    let copy = button("onboarding-copy", copy_label, false, cx)
        .on_click(cx.listener(|onboarding, _, _, cx| onboarding.copy_words(cx)));
    div()
        .debug_selector(|| "onboarding-words".to_string())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.))
        .child(title("Save these 24 words"))
        .child(div().text_color(palette.text_muted).child(
            "In this order. They open your atelier on a new computer, or if you lose this one.",
        ))
        .child(words_grid(&phrase.words, cx).w(px(546.)))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(copy)
                .children(print_button(cx)),
        )
        .child(
            div()
                .h(px(20.))
                .text_size(px(12.))
                .text_color(palette.text_muted)
                .when(phrase.copied, |note| {
                    note.child("The clipboard is emptied in 60 seconds.")
                }),
        )
}

/// Sends the words to the printer. Only macOS has it for now.
#[cfg(target_os = "macos")]
fn print_button(cx: &mut Context<Onboarding>) -> Option<impl IntoElement> {
    let print = button("onboarding-print", "Print the words", false, cx)
        .on_click(cx.listener(|onboarding, _, _, cx| onboarding.print_words(cx)));
    Some(print)
}

#[cfg(not(target_os = "macos"))]
fn print_button(_cx: &mut Context<Onboarding>) -> Option<gpui::Empty> {
    None
}

/// Three words to type back.
pub(super) fn check_screen(
    phrase: &Phrase,
    caret_opacity: f32,
    cx: &mut Context<Onboarding>,
) -> impl IntoElement {
    let palette = *theme::palette(cx);
    let fields = std::array::from_fn::<_, ASKED_WORD_COUNT, _>(|field| {
        let typed = &phrase.typed[field];
        let expected = phrase.words[phrase.asked[field]];
        let border = if phrase.is_right(field) {
            palette.accent
        } else if typed.len() >= expected.len() {
            palette.danger
        } else if field == phrase.active_field {
            palette.stroke_strong
        } else {
            palette.stroke
        };
        // The bar right after the typed letters, where the next one goes.
        let caret = (field == phrase.active_field).then(|| {
            div()
                .debug_selector(move || format!("onboarding-caret-{field}"))
                .flex_none()
                .w(px(theme::CARET_WIDTH))
                .h(px(18.))
                .bg(palette.accent)
                .opacity(caret_opacity)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.text_muted)
                    .child(format!("Word {}", phrase.asked[field] + 1)),
            )
            .child(
                div()
                    .id(("onboarding-word", field))
                    .debug_selector(move || format!("onboarding-word-{field}"))
                    .w(px(150.))
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .px(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(border)
                    .cursor(CursorStyle::IBeam)
                    .font_family(theme::CODE_FONT_FAMILY)
                    .bg(palette.page)
                    .child(SharedString::from(typed.to_string()))
                    .children(caret)
                    .on_click(cx.listener(move |onboarding, _, _, cx| {
                        onboarding.phrase.active_field = field;
                        onboarding.phrase.wake_caret();
                        cx.notify();
                    })),
            )
    });
    div()
        .debug_selector(|| "onboarding-check".to_string())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.))
        .child(title("Check your copy"))
        .child(
            div()
                .text_color(palette.text_muted)
                .child("Type these three words from where you saved them."),
        )
        .child(div().flex().gap(px(12.)).children(fields))
        .child(div().h(px(20.)).when(phrase.is_verified(), |verdict| {
            verdict.child("All three match.")
        }))
        .when_some(phrase.error.clone(), |screen, error| {
            screen.child(div().text_color(palette.danger).child(error))
        })
}
