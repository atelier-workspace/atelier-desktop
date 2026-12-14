//! The first launch of a new workspace: a small window that stays above the
//! others and takes the user through a few screens before the editor opens.
//!
//! - [`OnboardingStep`]: the screens, in the order they are shown;
//! - [`Onboarding`]: the window's content, the current screen and the bar
//!   that moves between screens;
//! - `appearance`: light or dark, and the tint.
//!
//! The last screen is the recovery phrase ([`RecoveryPhraseScreen`]). Nothing
//! of the workspace is written before the user says the phrase is stored:
//! only then is it created and opened in the editor.

mod appearance;

use atelier_core::{KeyVault, NewWorkspace};
use gpui::{Context, Entity, Window, div, img, prelude::*, px};

use crate::key_screens::{RecoveryPhraseScreen, button, screen_frame, title};
use crate::preferences::{DevicePreferences, PreferencesFile};
use crate::theme::{self, Appearance, TintChoice};
use crate::window_frame;

/// What Atelier is, on the first screen.
const WELCOME_TEXT: &str = "Your pages, databases and whiteboards, kept on this computer and \
    encrypted. No account, and nothing to sign up to.";

/// Keeps the onboarding window on screen while another app is in front: the
/// user goes to their password manager to store the phrase. macOS hides a
/// floating window of an inactive app unless told otherwise. Call it once
/// the window is open.
#[cfg(target_os = "macos")]
pub fn stay_visible_when_inactive() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSFloatingWindowLevel};

    // Windows belong to the main thread; GPUI opens them there.
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    for window in NSApplication::sharedApplication(main_thread).windows() {
        if window.level() == NSFloatingWindowLevel {
            window.setHidesOnDeactivate(false);
        }
    }
}

/// Only macOS hides the windows of an inactive app.
#[cfg(not(target_os = "macos"))]
pub fn stay_visible_when_inactive() {}

/// One screen of the onboarding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OnboardingStep {
    /// What Atelier is.
    Welcome,
    /// Light or dark, and the tint.
    Appearance,
    /// The 24 words to keep.
    RecoveryPhrase,
}

impl OnboardingStep {
    /// Every screen, first to last.
    const ALL: [Self; 3] = [Self::Welcome, Self::Appearance, Self::RecoveryPhrase];

    /// The place of this screen in [`Self::ALL`].
    fn index(self) -> usize {
        match self {
            Self::Welcome => 0,
            Self::Appearance => 1,
            Self::RecoveryPhrase => 2,
        }
    }

    /// The screen after this one, if any.
    fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    /// The screen before this one, if any.
    fn previous(self) -> Option<Self> {
        let previous_index = self.index().checked_sub(1)?;
        Self::ALL.get(previous_index).copied()
    }
}

/// The content of the onboarding window.
pub struct Onboarding {
    step: OnboardingStep,
    /// Kept from one screen to another, so that going back forgets nothing.
    recovery_phrase: Entity<RecoveryPhraseScreen>,
    /// Where the chosen look is kept; without one it only lasts until the
    /// app closes.
    preferences_file: Option<PreferencesFile>,
}

impl Onboarding {
    /// The onboarding of `new_workspace`. It ends by creating it, its key
    /// going into `vault`, and opening the editor.
    pub fn new(
        new_workspace: Box<NewWorkspace>,
        vault: Box<dyn KeyVault>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            step: OnboardingStep::Welcome,
            recovery_phrase: cx.new(|_| RecoveryPhraseScreen::new(new_workspace, vault)),
            preferences_file: None,
        }
    }

    /// Saves the look chosen here to `preferences_file`.
    pub fn use_preferences_file(&mut self, preferences_file: PreferencesFile) {
        self.preferences_file = Some(preferences_file);
    }

    fn select_tint(&mut self, tint: TintChoice, cx: &mut Context<Self>) {
        theme::set_tint(tint, cx);
        self.save_look(cx);
    }

    fn select_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        theme::set_appearance(appearance, cx);
        self.save_look(cx);
    }

    /// Saves the tint and appearance, keeping the file's other choices. A
    /// failed save is only logged: the look still applies until the app
    /// closes.
    fn save_look(&self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(preferences_file) = &self.preferences_file else {
            return;
        };
        let preferences = DevicePreferences {
            tint: theme::tint_choice(cx),
            appearance: theme::appearance(cx),
            ..preferences_file.load()
        };
        if let Err(error) = preferences_file.save(preferences) {
            log::warn!("the device's preferences weren't saved: {error}");
        }
    }

    fn show(&mut self, step: Option<OnboardingStep>, cx: &mut Context<Self>) {
        if let Some(step) = step {
            self.step = step;
            cx.notify();
        }
    }

    /// The first screen.
    fn welcome(&self, cx: &gpui::App) -> impl IntoElement {
        div()
            .debug_selector(|| "onboarding-welcome".to_string())
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.))
            .max_w(px(460.))
            .text_center()
            .child(img("app-icon/atelier.svg").size(px(theme::ONBOARDING_ICON_SIZE)))
            .child(title("Welcome to Atelier"))
            .child(
                div()
                    .text_color(theme::palette(cx).text_muted)
                    .child(WELCOME_TEXT),
            )
    }

    /// "Back", one dot per screen, and the button to the next screen.
    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let previous = self.step.previous();
        let dots = OnboardingStep::ALL.map(|step| {
            div().size(px(7.)).rounded_full().bg(if step == self.step {
                theme::palette(cx).accent
            } else {
                theme::palette(cx).stroke_strong
            })
        });
        // The recovery phrase has its own button, under the words.
        let next_label = match self.step {
            OnboardingStep::Welcome => Some("Get started"),
            OnboardingStep::Appearance => Some("Continue"),
            OnboardingStep::RecoveryPhrase => None,
        };
        // Both sides have the same width, to keep the dots in the middle.
        let side = || div().flex().w(px(140.));

        div()
            .flex()
            .items_center()
            .justify_between()
            .child(side().when(previous.is_some(), |side| {
                side.child(button("onboarding-back", "Back", false, cx).on_click(
                    cx.listener(move |onboarding, _, _, cx| onboarding.show(previous, cx)),
                ))
            }))
            .child(div().flex().gap(px(6.)).children(dots))
            .child(side().justify_end().when_some(next_label, |side, label| {
                side.child(button("onboarding-next", label, true, cx).on_click(
                    cx.listener(|onboarding, _, _, cx| onboarding.show(onboarding.step.next(), cx)),
                ))
            }))
    }
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.step {
            OnboardingStep::Welcome => self.welcome(cx).into_any_element(),
            OnboardingStep::Appearance => appearance::screen(cx).into_any_element(),
            OnboardingStep::RecoveryPhrase => self.recovery_phrase.clone().into_any_element(),
        };
        let screen = screen_frame(window, cx)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(content),
            )
            .child(self.footer(cx));
        window_frame::frame(screen, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{MemoryKeyVault, OpenedFolder, open_workspace_folder};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;

    /// The onboarding of an empty folder (kept alive with it).
    fn new_onboarding(
        cx: &mut TestAppContext,
    ) -> (
        tempfile::TempDir,
        Entity<Onboarding>,
        &mut VisualTestContext,
    ) {
        let root = tempfile::tempdir().expect("a temporary folder");
        let mut vault = MemoryKeyVault::default();
        let Ok(OpenedFolder::New(new_workspace)) = open_workspace_folder(root.path(), &mut vault)
        else {
            panic!("an empty folder is new");
        };
        let (view, cx) = cx
            .add_window_view(|_, cx| Onboarding::new(Box::new(new_workspace), Box::new(vault), cx));
        cx.run_until_parked();
        (root, view, cx)
    }

    fn onboarding(cx: &mut TestAppContext) -> &mut VisualTestContext {
        let (root, _, cx) = new_onboarding(cx);
        // Nothing is written in these tests: the folder may stay behind.
        let _ = root.keep();
        cx
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    }

    #[test]
    fn every_step_is_at_its_own_place_in_the_list() {
        for (place, step) in OnboardingStep::ALL.into_iter().enumerate() {
            assert_eq!(step.index(), place);
        }
    }

    #[test]
    fn the_first_step_has_no_previous_and_the_last_no_next() {
        assert_eq!(OnboardingStep::Welcome.previous(), None);
        assert_eq!(OnboardingStep::RecoveryPhrase.next(), None);
    }

    #[gpui::test]
    fn it_starts_with_the_welcome_screen_without_a_way_back(cx: &mut TestAppContext) {
        let cx = onboarding(cx);
        assert!(cx.debug_bounds("onboarding-welcome").is_some());
        assert!(cx.debug_bounds("onboarding-back").is_none());
        assert!(cx.debug_bounds("continue").is_none());
    }

    #[gpui::test]
    fn the_screens_come_in_order_and_back_returns(cx: &mut TestAppContext) {
        let cx = onboarding(cx);
        click("onboarding-next", cx);
        assert!(cx.debug_bounds("onboarding-appearance").is_some());
        click("onboarding-next", cx);
        assert!(cx.debug_bounds("continue").is_some(), "the phrase screen");
        click("onboarding-back", cx);
        assert!(cx.debug_bounds("onboarding-appearance").is_some());
        click("onboarding-back", cx);
        assert!(cx.debug_bounds("onboarding-welcome").is_some());
    }

    #[gpui::test]
    fn the_chosen_look_applies_at_once_and_is_saved(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let file = PreferencesFile::at(folder.path().join("preferences.txt"));
        // A choice made elsewhere, which this screen must keep.
        file.save(DevicePreferences {
            automatic_updates: false,
            ..DevicePreferences::default()
        })
        .expect("saved");
        let (_root, view, cx) = new_onboarding(cx);
        view.update(cx, |onboarding, _| {
            onboarding.use_preferences_file(file.clone())
        });
        cx.run_until_parked();

        click("onboarding-next", cx);
        click("onboarding-appearance-dark", cx);
        click("onboarding-tint-sage", cx);

        let sage = TintChoice::Chosen(theme::Tint::Sage);
        cx.update(|_, cx| {
            assert_eq!(theme::appearance(cx), Appearance::Dark);
            assert_eq!(theme::tint_choice(cx), sage);
        });
        let saved = file.load();
        assert_eq!(saved.appearance, Appearance::Dark);
        assert_eq!(saved.tint, sage);
        assert!(!saved.automatic_updates, "kept");
    }

    #[gpui::test]
    fn the_phrase_fits_above_the_bar_in_the_real_window(cx: &mut TestAppContext) {
        let cx = onboarding(cx);
        let (width, height) = theme::ONBOARDING_WINDOW_SIZE;
        cx.simulate_resize(gpui::size(px(width), px(height)));
        click("onboarding-next", cx);
        let appearance = cx.debug_bounds("onboarding-appearance").expect("drawn");
        assert!(appearance.left() >= px(0.) && appearance.right() <= px(width));
        click("onboarding-next", cx);
        let last_of_phrase = cx.debug_bounds("continue").expect("drawn");
        let bar = cx.debug_bounds("onboarding-back").expect("drawn");
        assert!(
            last_of_phrase.bottom() <= bar.top(),
            "{last_of_phrase:?} {bar:?}"
        );
        assert!(bar.bottom() <= px(height), "{bar:?}");
    }
}
