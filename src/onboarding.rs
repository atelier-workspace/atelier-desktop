//! The first launch of a new workspace: a small window that stays above the
//! others and takes the user through a few screens before the editor opens.
//!
//! - [`OnboardingStep`]: the screens, in the order they are shown;
//! - [`Onboarding`]: the window's content, the current screen and the bar
//!   that moves between screens;
//! - `appearance`: light or dark, and the tint;
//! - `import`: the sample pages, or notes brought from another app;
//! - `phrase`: the recovery phrase, explained, shown and checked;
//! - `print`: its words sent to the printer (macOS).
//!
//! The last screens are those of the recovery phrase (`phrase`). Nothing of
//! the workspace is written before its words were checked: only then is it
//! created and opened in the editor.

mod appearance;
mod import;
mod phrase;
#[cfg(any(target_os = "macos", test))]
mod print;

use std::path::PathBuf;

use atelier_core::{KeyVault, NewWorkspace};
use gpui::{Context, FocusHandle, Window, div, img, prelude::*, px};

use crate::editor::full_background;
use crate::key_screens::{button, screen_frame, title};
use crate::pairing_join::PairingPurpose;
use crate::preferences::{DevicePreferences, PreferencesFile};
use crate::theme::{self, Appearance, TintChoice};
use crate::window_frame;
use crate::workspaces::Workspaces;
use import::ImportChoice;
use phrase::Phrase;

/// What Atelier is, on the first screen.
const WELCOME_TEXT: &str = "Your pages, databases and whiteboards, kept on this computer and \
    encrypted. No account, and nothing to sign up to.";

/// The link of the first screen for a workspace that already exists on
/// another device (ADR 0086).
const JOIN_LABEL: &str = "Already use Atelier on another computer? Join its workspace";

/// The first screen's texts when another workspace is added to those of
/// this computer (ADR 0104).
const ADD_TEXT: &str = "A new workspace, kept apart from the others, with its own recovery \
    phrase.";
const ADD_JOIN_LABEL: &str = "Or join a workspace that another computer has";

/// Puts the onboarding window above the others, so that it is seen at
/// launch. Call it once the window is open, while it is the only one.
///
/// It stays an ordinary window, not a floating panel: macOS can't bring a
/// panel back from the app's Dock icon once minimised there.
#[cfg(target_os = "macos")]
pub fn float_until_used() {
    use objc2_app_kit::{NSFloatingWindowLevel, NSNormalWindowLevel};
    move_windows(NSNormalWindowLevel, NSFloatingWindowLevel);
}

/// Lets other windows come in front of the onboarding window, from the first
/// time the user uses it.
#[cfg(target_os = "macos")]
fn stop_floating() {
    use objc2_app_kit::{NSFloatingWindowLevel, NSNormalWindowLevel};
    move_windows(NSFloatingWindowLevel, NSNormalWindowLevel);
}

/// Moves the app's windows stacked at `from` to `to`, leaving those the
/// system stacks elsewhere where they are.
#[cfg(target_os = "macos")]
fn move_windows(from: objc2_app_kit::NSWindowLevel, to: objc2_app_kit::NSWindowLevel) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    // Windows belong to the main thread; GPUI opens them there.
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    for window in NSApplication::sharedApplication(main_thread).windows() {
        if window.level() == from {
            window.setLevel(to);
        }
    }
}

/// Elsewhere, the window system decides how windows stack.
#[cfg(not(target_os = "macos"))]
pub fn float_until_used() {}

/// Elsewhere, the window system decides how windows stack.
#[cfg(not(target_os = "macos"))]
fn stop_floating() {}

/// One screen of the onboarding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OnboardingStep {
    /// What Atelier is.
    Welcome,
    /// Light or dark, and the tint.
    Appearance,
    /// Start fresh, or bring notes from another app.
    Import,
    /// What the recovery phrase is for.
    PhraseExplanation,
    /// The 24 words to keep.
    PhraseWords,
    /// Three of them typed back.
    PhraseCheck,
}

impl OnboardingStep {
    /// Every screen, first to last.
    const ALL: [Self; 6] = [
        Self::Welcome,
        Self::Appearance,
        Self::Import,
        Self::PhraseExplanation,
        Self::PhraseWords,
        Self::PhraseCheck,
    ];

    /// The screens of an added workspace: the look of this computer is
    /// chosen already.
    const ADDED: [Self; 5] = [
        Self::Welcome,
        Self::Import,
        Self::PhraseExplanation,
        Self::PhraseWords,
        Self::PhraseCheck,
    ];

    /// The button that leaves this screen forward.
    fn next_label(self) -> &'static str {
        match self {
            Self::Welcome => "Get started",
            Self::Appearance | Self::Import => "Continue",
            Self::PhraseExplanation => "Show my 24 words",
            Self::PhraseWords => "I've saved them",
            Self::PhraseCheck => "Open Atelier",
        }
    }

    /// The place of this screen among `steps`.
    fn index_in(self, steps: &[Self]) -> usize {
        steps.iter().position(|step| *step == self).unwrap_or(0)
    }

    /// The screen after this one among `steps`, if any.
    fn next_in(self, steps: &[Self]) -> Option<Self> {
        steps.get(self.index_in(steps) + 1).copied()
    }

    /// The screen before this one among `steps`, if any.
    fn previous_in(self, steps: &[Self]) -> Option<Self> {
        let previous_index = self.index_in(steps).checked_sub(1)?;
        steps.get(previous_index).copied()
    }
}

/// The content of the onboarding window.
pub struct Onboarding {
    step: OnboardingStep,
    /// Kept from one screen to another, so that going back forgets nothing.
    phrase: Phrase,
    /// The import to run once the workspace is created.
    import: ImportChoice,
    /// Takes the keyboard, for the words typed back.
    focus_handle: FocusHandle,
    /// Whether the user has used the window: it no longer stays on top.
    used: bool,
    /// Where the chosen look is kept; without one it only lasts until the
    /// app closes.
    preferences_file: Option<PreferencesFile>,
    /// When a workspace is added: those of this computer, and the folder of
    /// the one to go back to.
    added: Option<(Workspaces, PathBuf)>,
    /// Whether the devices around were already offered, after the welcome.
    nearby_offered: bool,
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
            phrase: Phrase::new(new_workspace, vault),
            import: ImportChoice::default(),
            focus_handle: cx.focus_handle(),
            preferences_file: None,
            used: false,
            added: None,
            nearby_offered: false,
        }
    }

    /// Makes this the onboarding of a workspace added to `workspaces`:
    /// "Cancel" goes back to the one in `previous`.
    pub fn add_to(&mut self, workspaces: Workspaces, previous: PathBuf) {
        self.added = Some((workspaces, previous));
    }

    /// Starts at the screen after the welcome: the user looked for their
    /// devices and chose a new workspace.
    pub fn skip_nearby(&mut self) {
        self.nearby_offered = true;
        self.step = self.steps()[1];
    }

    /// "Get started" first looks for a device that has a workspace to join
    /// (`pairing_join`), in its own window.
    fn offer_nearby(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(new_workspace) = self.phrase.new_workspace.take() else {
            return;
        };
        let vault = std::mem::replace(&mut self.phrase.vault, crate::startup::this_device_vault());
        crate::open_pairing_window(PairingPurpose::Join(Some(new_workspace)), vault, cx);
        window.remove_window();
    }

    /// The screens of this onboarding, in order.
    fn steps(&self) -> &'static [OnboardingStep] {
        if self.added.is_some() {
            &OnboardingStep::ADDED
        } else {
            &OnboardingStep::ALL
        }
    }

    /// "Cancel": restarts on the workspace that was open.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        let Some((workspaces, previous)) = &self.added else {
            return;
        };
        if let Err(error) = workspaces.open_next(previous) {
            log::error!("the previous workspace couldn't be chosen: {error}");
            return;
        }
        #[cfg(not(test))]
        cx.restart();
        #[cfg(test)]
        cx.notify();
    }

    /// The first click or key: from then on the window stacks like any other.
    fn note_use(&mut self) {
        if !self.used {
            self.used = true;
            stop_floating();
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

    fn show(&mut self, step: Option<OnboardingStep>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(step) = step {
            self.step = step;
            self.phrase.wake_caret();
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    /// The footer's main button: the next screen, or the end.
    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.step == OnboardingStep::Import && !self.import.is_complete() {
            return;
        }
        if self.step == OnboardingStep::Welcome && !self.nearby_offered {
            return self.offer_nearby(window, cx);
        }
        match self.step.next_in(self.steps()) {
            Some(step) => self.show(Some(step), window, cx),
            None => self.create_workspace(window, cx),
        }
    }

    /// The first screen.
    fn welcome(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .debug_selector(|| "onboarding-welcome".to_string())
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.))
            .max_w(px(460.))
            .text_center()
            .child(img("app-icon/atelier.svg").size(px(theme::ONBOARDING_ICON_SIZE)))
            .child(title(if self.added.is_some() {
                "Add a workspace"
            } else {
                "Welcome to Atelier"
            }))
            .child(
                div()
                    .text_color(theme::palette(cx).text_muted)
                    .child(if self.added.is_some() {
                        ADD_TEXT
                    } else {
                        WELCOME_TEXT
                    }),
            )
            .child(
                div()
                    .id("onboarding-join")
                    .debug_selector(|| "onboarding-join".to_string())
                    .mt(px(10.))
                    .text_size(px(13.))
                    .text_color(theme::palette(cx).accent)
                    .cursor_pointer()
                    .hover(|style| style.underline())
                    .child(if self.added.is_some() {
                        ADD_JOIN_LABEL
                    } else {
                        JOIN_LABEL
                    })
                    .on_click(cx.listener(|onboarding, _, window, cx| {
                        onboarding.join_instead(window, cx);
                    })),
            )
    }

    /// "Back", one dot per screen, and the button to the next screen.
    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let previous = self.step.previous_in(self.steps());
        let current = self.step;
        let dots: Vec<_> = self
            .steps()
            .iter()
            .map(|step| {
                div().size(px(7.)).rounded_full().bg(if *step == current {
                    theme::palette(cx).accent
                } else {
                    theme::palette(cx).stroke_strong
                })
            })
            .collect();
        // Import waits for its files, the last button for the checked words.
        let next_is_ready = match self.step {
            OnboardingStep::Import => self.import.is_complete(),
            OnboardingStep::PhraseCheck => self.phrase.is_verified(),
            _ => true,
        };
        // Both sides have the same width, to keep the dots in the middle.
        let side = || div().flex().w(px(140.));

        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                side()
                    .when(previous.is_some(), |side| {
                        side.child(button("onboarding-back", "Back", false, cx).on_click(
                            cx.listener(move |onboarding, _, window, cx| {
                                onboarding.show(previous, window, cx)
                            }),
                        ))
                    })
                    .when(previous.is_none() && self.added.is_some(), |side| {
                        side.child(
                            button("onboarding-cancel", "Cancel", false, cx).on_click(
                                cx.listener(|onboarding, _, _, cx| onboarding.cancel(cx)),
                            ),
                        )
                    }),
            )
            .child(div().flex().gap(px(6.)).children(dots))
            .child(
                side().justify_end().child(
                    button("onboarding-next", self.step.next_label(), true, cx)
                        .when(!next_is_ready, |next| next.opacity(0.4))
                        .on_click(
                            cx.listener(|onboarding, _, window, cx| onboarding.go_on(window, cx)),
                        ),
                ),
            )
    }
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.step {
            OnboardingStep::Welcome => self.welcome(cx).into_any_element(),
            OnboardingStep::Appearance => appearance::screen(cx).into_any_element(),
            OnboardingStep::Import => import::screen(&self.import, cx).into_any_element(),
            OnboardingStep::PhraseExplanation => phrase::explanation_screen(cx).into_any_element(),
            OnboardingStep::PhraseWords => {
                phrase::words_screen(&self.phrase, cx).into_any_element()
            }
            OnboardingStep::PhraseCheck => {
                let caret_opacity = self.blink_caret(window, cx);
                phrase::check_screen(&self.phrase, caret_opacity, cx).into_any_element()
            }
        };
        let screen = screen_frame(window, cx)
            .track_focus(&self.focus_handle)
            .capture_any_mouse_down(cx.listener(|onboarding, _, _, _| onboarding.note_use()))
            .on_key_down(cx.listener(|onboarding, event, window, cx| {
                onboarding.note_use();
                if onboarding.step == OnboardingStep::PhraseCheck {
                    onboarding.type_word(event, window, cx);
                }
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(content),
            )
            .child(self.footer(cx))
            // The strip that moves the window: on macOS the app declares it
            // (on Linux, `screen_frame` already has one).
            .when(cfg!(target_os = "macos"), |screen| {
                screen.child(
                    window_frame::drag_area("onboarding-drag-area", window, cx)
                        .debug_selector(|| "onboarding-drag-area".to_string())
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(px(theme::TOP_BAR_HEIGHT)),
                )
            });
        // The app's dotted sheet, under the screen.
        let corners = window_frame::corner_radii(window);
        let sheet = window_frame::round_like_window(div(), corners)
            .relative()
            .size_full()
            .bg(theme::palette(cx).app_background)
            .child(full_background())
            .child(screen.relative().bg(gpui::transparent_black()));
        window_frame::frame(sheet, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{MemoryKeyVault, OpenedFolder, open_workspace_folder};
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::ImportSource;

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
        // The offer of nearby devices has its own test.
        view.update(cx, |onboarding, _| onboarding.nearby_offered = true);
        cx.run_until_parked();
        (root, view, cx)
    }

    #[gpui::test]
    fn get_started_first_looks_for_devices_to_join(cx: &mut TestAppContext) {
        let (root, view, cx) = new_onboarding(cx);
        view.update(cx, |onboarding, _| onboarding.nearby_offered = false);

        click("onboarding-next", cx);

        let pairing_windows = cx
            .windows()
            .into_iter()
            .filter(|window| {
                window
                    .downcast::<crate::pairing_join::PairingScreen>()
                    .is_some()
            })
            .count();
        assert_eq!(pairing_windows, 1);
        assert!(!root.path().join(atelier_core::KEYS_FILE_NAME).exists());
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
    fn the_first_step_has_no_previous_and_the_last_no_next() {
        let steps = &OnboardingStep::ALL;
        assert_eq!(OnboardingStep::Welcome.previous_in(steps), None);
        assert_eq!(OnboardingStep::PhraseCheck.next_in(steps), None);
    }

    #[gpui::test]
    fn an_added_workspace_can_be_cancelled_and_keeps_the_look(cx: &mut TestAppContext) {
        let data = tempfile::tempdir().expect("a temporary folder");
        let workspaces = Workspaces::in_data_folder(data.path());
        let previous = workspaces.new_folder();
        let (root, onboarding, cx) = new_onboarding(cx);
        onboarding.update(cx, |onboarding, cx| {
            onboarding.add_to(workspaces.clone(), previous.clone());
            cx.notify();
        });
        cx.run_until_parked();

        click("onboarding-next", cx);
        assert!(cx.debug_bounds("onboarding-import").is_some());
        click("onboarding-back", cx);
        click("onboarding-cancel", cx);

        assert_eq!(workspaces.folder_to_open(), previous);
        assert!(!root.path().join(atelier_core::KEYS_FILE_NAME).exists());
    }

    #[gpui::test]
    fn it_starts_with_the_welcome_screen_without_a_way_back(cx: &mut TestAppContext) {
        let cx = onboarding(cx);
        assert!(cx.debug_bounds("onboarding-welcome").is_some());
        assert!(cx.debug_bounds("onboarding-back").is_none());
        assert!(cx.debug_bounds("onboarding-words").is_none());
    }

    #[gpui::test]
    fn the_welcome_screen_offers_to_join_a_workspace_instead(cx: &mut TestAppContext) {
        let (root, onboarding, cx) = new_onboarding(cx);
        click("onboarding-join", cx);

        // The empty folder goes to the phrase window, which joins.
        assert!(onboarding.read_with(cx, |onboarding, _| {
            onboarding.phrase.new_workspace.is_none()
        }));
        let phrase_windows = cx
            .windows()
            .into_iter()
            .filter(|window| {
                window
                    .downcast::<crate::key_screens::UnlockScreen>()
                    .is_some()
            })
            .count();
        assert_eq!(phrase_windows, 1);
        // Nothing was written: the folder still waits for a workspace.
        assert!(!root.path().join(atelier_core::KEYS_FILE_NAME).exists());
    }

    /// Every screen after the welcome, by the name of its content.
    const LATER_SCREENS: [&str; 5] = [
        "onboarding-appearance",
        "onboarding-import",
        "onboarding-explanation",
        "onboarding-words",
        "onboarding-check",
    ];

    #[gpui::test]
    fn the_screens_come_in_order_and_back_returns(cx: &mut TestAppContext) {
        let cx = onboarding(cx);
        for screen in LATER_SCREENS {
            click("onboarding-next", cx);
            assert!(cx.debug_bounds(screen).is_some(), "{screen}");
        }
        for screen in LATER_SCREENS.iter().rev().skip(1) {
            click("onboarding-back", cx);
            assert!(cx.debug_bounds(screen).is_some(), "{screen}");
        }
        click("onboarding-back", cx);
        assert!(cx.debug_bounds("onboarding-welcome").is_some());
    }

    /// Types `word` on the check screen.
    fn type_text(word: &str, cx: &mut VisualTestContext) {
        for letter in word.chars() {
            cx.simulate_keystrokes(&letter.to_string());
        }
        cx.run_until_parked();
    }

    #[gpui::test]
    fn only_the_right_words_pass_the_check(cx: &mut TestAppContext) {
        let (root, view, cx) = new_onboarding(cx);
        for _ in LATER_SCREENS {
            click("onboarding-next", cx);
        }
        let asked = view.read_with(cx, |onboarding, _| {
            onboarding
                .phrase
                .asked
                .map(|place| onboarding.phrase.words[place])
        });

        type_text("wrong", cx);
        // The last button does nothing: no workspace is written.
        click("onboarding-next", cx);
        assert!(cx.debug_bounds("onboarding-check").is_some());
        assert!(!root.path().join(atelier_core::KEYS_FILE_NAME).exists());
        for _ in 0.."wrong".len() {
            cx.simulate_keystrokes("backspace");
        }

        for (field, word) in asked.into_iter().enumerate() {
            if field > 0 {
                cx.simulate_keystrokes("tab");
            }
            type_text(word, cx);
        }
        assert!(view.read_with(cx, |onboarding, _| onboarding.phrase.is_verified()));
    }

    #[gpui::test]
    fn the_caret_is_in_the_field_the_keyboard_writes_in(cx: &mut TestAppContext) {
        let (_root, _, cx) = new_onboarding(cx);
        for _ in LATER_SCREENS {
            click("onboarding-next", cx);
        }
        let field = cx.debug_bounds("onboarding-word-0").expect("drawn");
        let empty_caret = cx.debug_bounds("onboarding-caret-0").expect("drawn");
        // At the start of an empty field.
        assert!(empty_caret.left() - field.left() < px(12.));
        type_text("abc", cx);
        let typed_caret = cx.debug_bounds("onboarding-caret-0").expect("drawn");
        assert!(typed_caret.left() > empty_caret.left(), "after the letters");
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        assert!(cx.debug_bounds("onboarding-caret-0").is_none());
        assert!(cx.debug_bounds("onboarding-caret-1").is_some());
    }

    /// A test export of the core repository, cloned next to this one.
    fn exported_zip() -> std::path::PathBuf {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../atelier-core/tests/fixtures/notion");
        std::fs::read_dir(folder)
            .expect("the core's fixtures")
            .filter_map(|entry| Some(entry.ok()?.path()))
            .find(|path| path.extension().is_some_and(|extension| extension == "zip"))
            .expect("an exported .zip")
    }

    #[gpui::test]
    fn another_app_needs_its_export_before_going_on(cx: &mut TestAppContext) {
        let (root, view, cx) = new_onboarding(cx);
        click("onboarding-next", cx);
        click("onboarding-next", cx);
        click("onboarding-source-notion", cx);
        // No file yet: the button does nothing.
        click("onboarding-next", cx);
        assert!(cx.debug_bounds("onboarding-import").is_some());

        let not_an_export = root.path().join("notes.zip");
        std::fs::write(&not_an_export, "not a zip").expect("written");
        view.update(cx, |onboarding, cx| {
            onboarding.accept_import(ImportSource::HtmlExport, vec![not_an_export], cx);
        });
        assert!(view.read_with(cx, |onboarding, _| !onboarding.import.is_complete()));

        view.update(cx, |onboarding, cx| {
            onboarding.accept_import(ImportSource::HtmlExport, vec![exported_zip()], cx);
        });
        let pending = view.read_with(cx, |onboarding, _| onboarding.import.pending());
        assert_eq!(pending.expect("an import").paths, [exported_zip()]);
        click("onboarding-next", cx);
        assert!(cx.debug_bounds("onboarding-explanation").is_some());

        // Starting fresh after all forgets the files.
        click("onboarding-back", cx);
        click("onboarding-source-fresh", cx);
        assert!(view.read_with(cx, |onboarding, _| onboarding.import.pending().is_none()));
    }

    #[gpui::test]
    fn copied_words_leave_the_clipboard_after_a_minute(cx: &mut TestAppContext) {
        let (_root, _, cx) = new_onboarding(cx);
        for _ in 0..4 {
            click("onboarding-next", cx);
        }
        let held = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
        };
        #[cfg(target_os = "macos")]
        assert!(cx.debug_bounds("onboarding-print").is_some());
        click("onboarding-copy", cx);
        assert_eq!(held(cx).map(|text| text.split(' ').count()), Some(24));
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(61));
        cx.run_until_parked();
        assert_eq!(held(cx).unwrap_or_default(), "");

        // Something else copied meanwhile is left alone.
        click("onboarding-copy", cx);
        cx.update(|_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("mine".to_string()))
        });
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(61));
        cx.run_until_parked();
        assert_eq!(held(cx).as_deref(), Some("mine"));
    }

    #[gpui::test]
    fn the_window_stops_floating_at_the_first_use(cx: &mut TestAppContext) {
        let (_root, view, cx) = new_onboarding(cx);
        assert!(!view.read_with(cx, |onboarding, _| onboarding.used));
        click("onboarding-next", cx);
        assert!(view.read_with(cx, |onboarding, _| onboarding.used));
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn the_top_of_the_window_moves_it(cx: &mut TestAppContext) {
        let cx = onboarding(cx);
        let area = cx.debug_bounds("onboarding-drag-area").expect("drawn");
        assert_eq!(area.top(), px(0.));
        assert!(area.size.height > px(0.));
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
    fn every_screen_fits_above_the_bar_in_the_real_window(cx: &mut TestAppContext) {
        let cx = onboarding(cx);
        let (width, height) = theme::ONBOARDING_WINDOW_SIZE;
        cx.simulate_resize(gpui::size(px(width), px(height)));
        for screen in LATER_SCREENS {
            click("onboarding-next", cx);
            let content = cx.debug_bounds(screen).expect("drawn");
            let bar = cx.debug_bounds("onboarding-back").expect("drawn");
            assert!(
                content.left() >= px(0.) && content.right() <= px(width),
                "{screen}: {content:?}"
            );
            assert!(content.top() >= px(0.), "{screen}: {content:?}");
            assert!(content.bottom() <= bar.top(), "{screen}: {content:?}");
            assert!(bar.bottom() <= px(height), "{screen}: {bar:?}");
        }
    }
}
