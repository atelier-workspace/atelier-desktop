//! The screens that open a workspace which can't open by itself (ADR 0007
//! in the docs repository):
//!
//! - [`UnlockScreen`]: when the phrase is needed (the key isn't on this
//!   computer, or the keys file is missing): the user types or pastes it;
//! - [`MissingDatabaseScreen`]: when the pages (`workspace.db`) are missing:
//!   put them back, or start over with the same phrase.
//!
//! [`UnlockScreen`] also takes the phrase of a workspace to join
//! ([`PhraseTarget::Join`]); `join_screen` then brings its pages.
//!
//! The phrase of a new workspace is shown by `onboarding`.
//!
//! Each screen is its own small window. Once done, a screen opens the
//! editor window and closes its own. Simple and functional for now: their final
//! design comes from the Figma prototype.

use std::path::PathBuf;

use atelier_core::{
    BackupError, KEYS_FILE_NAME, KeyError, KeyVault, LockReason, LockedFolder, MissingDatabase,
    NewWorkspace, OpenedWorkspace, RecoveryPhrase, StoreError, Workspace,
};
use gpui::{
    App, Context, FocusHandle, Focusable, FontWeight, KeyDownEvent, PathPromptOptions, Render,
    SharedString, Window, div, prelude::*, px,
};
use zeroize::Zeroizing;

use crate::join_screen::JoinStart;
use crate::startup::ready_to_show;
use crate::{theme, window_frame};

// --- The phrase to type ---------------------------------------------------------

/// What the typed recovery phrase is for.
pub enum PhraseTarget {
    /// Opening a workspace whose key isn't on this computer, or whose keys
    /// file is missing.
    Unlock(Box<LockedFolder>),
    /// Starting over a workspace whose pages are missing, when this
    /// computer doesn't keep its key.
    StartOver(Box<MissingDatabase>),
    /// Restoring a backup in place of the missing pages (ADR 0032), when
    /// this computer doesn't keep the key.
    RestoreBackup(Box<MissingDatabase>, PathBuf),
    /// Joining, in this empty folder, a workspace another device holds
    /// (ADR 0086). `None` once the phrase was taken.
    Join(Option<Box<NewWorkspace>>),
}

/// Asks for the recovery phrase, then opens the workspace (or starts it
/// over).
pub struct UnlockScreen {
    target: PhraseTarget,
    vault: Box<dyn KeyVault>,
    /// What the user typed or pasted; wiped from memory when replaced.
    typed: Zeroizing<String>,
    /// Why the last try failed, shown under the field.
    error: Option<SharedString>,
    focus_handle: FocusHandle,
}

impl UnlockScreen {
    /// A screen asking for the phrase for `target`; the key goes into
    /// `vault` afterwards.
    pub fn new(target: PhraseTarget, vault: Box<dyn KeyVault>, cx: &mut Context<Self>) -> Self {
        let error = match &target {
            PhraseTarget::Unlock(locked) => match locked.reason() {
                LockReason::KeychainFailed(error) => Some(SharedString::from(format!(
                    "The keychain couldn't give the key: {error}."
                ))),
                _ => None,
            },
            PhraseTarget::StartOver(_)
            | PhraseTarget::RestoreBackup(..)
            | PhraseTarget::Join(_) => None,
        };
        Self {
            target,
            vault,
            typed: Zeroizing::new(String::new()),
            error,
            focus_handle: cx.focus_handle(),
        }
    }

    /// The title, the explanation and the button of the screen.
    fn texts(&self) -> (&'static str, &'static str, &'static str) {
        match &self.target {
            PhraseTarget::Unlock(locked) => match locked.reason() {
                LockReason::KeysFileMissing => (
                    "This workspace's keys file is missing",
                    "The file that tells Atelier how to open this workspace (keys) was moved or deleted. \
                     Your pages are still there, encrypted. Your 24-word recovery phrase opens them, \
                     and the keys file is written again.",
                    "Unlock",
                ),
                _ => (
                    "Enter your recovery phrase",
                    "This computer doesn't have the key of this workspace (a copy, another computer, \
                     or a reset keychain). Its 24 words open it; this computer then keeps the key.",
                    "Unlock",
                ),
            },
            PhraseTarget::RestoreBackup(..) => (
                "Restore from a backup",
                "This computer doesn't keep the key of this workspace: enter your recovery phrase \
                 to open the backup.",
                "Restore",
            ),
            PhraseTarget::Join(_) => (
                "Join a workspace on this network",
                "Enter the 24-word recovery phrase of the workspace. Atelier then looks for one of \
                 your devices that has it, on this network, and brings your pages from it.",
                "Join",
            ),
            PhraseTarget::StartOver(_) => (
                "Start over with an empty workspace",
                "Your recovery phrase stays the same. This computer doesn't keep the key of this \
                 workspace: enter the phrase to confirm.",
                "Start over",
            ),
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.platform || keystroke.modifiers.control {
            if keystroke.key == "v" {
                self.paste(cx);
            }
            return;
        }
        match keystroke.key.as_str() {
            "backspace" => {
                self.typed.pop();
            }
            "enter" => return self.submit(window, cx),
            _ => {
                if let Some(character) = &keystroke.key_char {
                    self.typed.push_str(character);
                }
            }
        }
        cx.notify();
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.typed = Zeroizing::new(text.to_string());
            self.error = None;
            cx.notify();
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let phrase = match RecoveryPhrase::parse(&self.typed) {
            Ok(phrase) => phrase,
            Err(error) => {
                self.error = Some(sentence(&error.to_string()).into());
                return cx.notify();
            }
        };
        if matches!(self.target, PhraseTarget::Join(_)) {
            return self.join(&phrase, window, cx);
        }
        let opened = match &mut self.target {
            PhraseTarget::Unlock(locked) => locked.unlock(&phrase, self.vault.as_mut()),
            PhraseTarget::StartOver(missing) => missing
                .start_over(Some(&phrase), self.vault.as_mut())
                .map(|workspace| OpenedWorkspace::Ready(Box::new(workspace))),
            PhraseTarget::RestoreBackup(missing, backup) => missing
                .restore_backup(backup, Some(&phrase), self.vault.as_mut())
                .map_err(store_error_of),
            PhraseTarget::Join(_) => return,
        };
        match opened {
            Ok(opened) => return open_opened_and_close(opened, window, cx),
            Err(StoreError::Key(KeyError::WrongPhrase)) => {
                self.error = Some("This phrase doesn't open this workspace.".into());
            }
            Err(error) => self.error = Some(sentence(&error.to_string()).into()),
        }
        cx.notify();
    }
}

impl UnlockScreen {
    /// "Back" from joining: the onboarding of a new workspace again.
    fn leave_join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PhraseTarget::Join(new_workspace) = &mut self.target else {
            return;
        };
        let Some(new_workspace) = new_workspace.take() else {
            return;
        };
        let vault = std::mem::replace(&mut self.vault, crate::startup::this_device_vault());
        crate::open_onboarding_window(new_workspace, vault, cx);
        window.remove_window();
    }

    /// Takes the workspace another device holds, whose phrase is
    /// `phrase`, then looks for that device (`join_screen`).
    fn join(&mut self, phrase: &RecoveryPhrase, window: &mut Window, cx: &mut Context<Self>) {
        let PhraseTarget::Join(new_workspace) = &mut self.target else {
            return;
        };
        // Never two copies of a workspace on one computer.
        if let Some((workspaces, folder)) = crate::startup::chosen_workspace()
            && workspaces.already_holding(phrase, &folder).is_some()
        {
            self.error = Some(
                "This computer already has that workspace: switch to it from its name, at the \
                 bottom of the sidebar."
                    .into(),
            );
            return cx.notify();
        }
        let Some(new_workspace) = new_workspace.take() else {
            return;
        };
        match new_workspace.join(phrase) {
            Ok(joining) => {
                let vault = std::mem::replace(&mut self.vault, crate::startup::this_device_vault());
                crate::open_join_window(JoinStart::Search(Box::new(joining)), vault, cx);
                window.remove_window();
            }
            Err(error) => {
                // The folder isn't empty: nothing to join into.
                self.error = Some(sentence(&error.to_string()).into());
                cx.notify();
            }
        }
    }
}

impl Focusable for UnlockScreen {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for UnlockScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title_text, explanation_text, submit_label) = self.texts();
        let typed_words = self.typed.split_whitespace().count();
        let field_text: SharedString = if self.typed.is_empty() {
            "Type or paste your 24 words…".into()
        } else {
            self.typed.to_string().into()
        };
        let screen =
            screen_frame(window, cx)
                .track_focus(&self.focus_handle)
                .on_key_down(cx.listener(Self::on_key_down))
                .child(title(title_text))
                .child(explanation(explanation_text, cx))
                .child(
                    div()
                        .min_h(px(90.))
                        .p(px(12.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(theme::palette(cx).stroke)
                        .text_color(if self.typed.is_empty() {
                            theme::palette(cx).placeholder
                        } else {
                            theme::palette(cx).text
                        })
                        .child(field_text),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::palette(cx).text_muted)
                        .child(format!("{typed_words} of 24 words")),
                )
                .when_some(self.error.clone(), |screen, error| {
                    screen.child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme::palette(cx).danger)
                            .child(error),
                    )
                })
                .child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .when(matches!(self.target, PhraseTarget::Join(_)), |buttons| {
                            buttons.child(button("join-back", "Back", false, cx).on_click(
                                cx.listener(|screen, _, window, cx| screen.leave_join(window, cx)),
                            ))
                        })
                        .child(
                            button("paste", "Paste", false, cx)
                                .on_click(cx.listener(|screen, _, _, cx| screen.paste(cx))),
                        )
                        .child(button("submit", submit_label, true, cx).on_click(
                            cx.listener(|screen, _, window, cx| screen.submit(window, cx)),
                        )),
                );
        window_frame::frame(screen, window, cx)
    }
}

// --- The pages are missing ------------------------------------------------------

/// The keys file is in the folder but not the pages (`workspace.db`):
/// explains it, and offers to show the folder (to put them back) or to
/// start over with an empty workspace, keeping the same phrase.
pub struct MissingDatabaseScreen {
    missing: Option<Box<MissingDatabase>>,
    vault: Option<Box<dyn KeyVault>>,
    /// Whether "Start over" was clicked once (a second click confirms).
    confirming: bool,
    error: Option<SharedString>,
}

impl MissingDatabaseScreen {
    /// A screen for the workspace whose pages are missing.
    pub fn new(missing: Box<MissingDatabase>, vault: Box<dyn KeyVault>) -> Self {
        Self {
            missing: Some(missing),
            vault: Some(vault),
            confirming: false,
            error: None,
        }
    }

    fn start_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.confirming {
            self.confirming = true;
            return cx.notify();
        }
        let (Some(mut missing), Some(mut vault)) = (self.missing.take(), self.vault.take()) else {
            return;
        };
        if !missing.has_key() {
            // The phrase is needed: ask for it in its own screen.
            crate::open_phrase_window(PhraseTarget::StartOver(missing), vault, cx);
            window.remove_window();
            return;
        }
        match missing.start_over(None, vault.as_mut()) {
            Ok(workspace) => open_workspace_and_close(workspace, window, cx),
            Err(error) => {
                self.error = Some(sentence(&error.to_string()).into());
                self.missing = Some(missing);
                self.vault = Some(vault);
                cx.notify();
            }
        }
    }
}

impl MissingDatabaseScreen {
    /// "Restore from a backup…": asks for the backup file, then puts it in
    /// place of the missing pages (with the phrase if this computer
    /// doesn't keep the key).
    fn choose_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Restore".into()),
        });
        cx.spawn_in(window, async move |screen, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(backup) = paths.into_iter().next() else {
                return;
            };
            screen
                .update_in(cx, |screen, window, cx| screen.restore(backup, window, cx))
                .ok();
        })
        .detach();
    }

    /// Puts `backup` in place of the missing pages, then opens the
    /// workspace.
    fn restore(&mut self, backup: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(mut missing), Some(mut vault)) = (self.missing.take(), self.vault.take()) else {
            return;
        };
        if !missing.has_key() {
            crate::open_phrase_window(PhraseTarget::RestoreBackup(missing, backup), vault, cx);
            window.remove_window();
            return;
        }
        let restored = missing
            .restore_backup(&backup, None, vault.as_mut())
            .map_err(store_error_of);
        match restored {
            Ok(opened) => open_opened_and_close(opened, window, cx),
            Err(error) => {
                self.error = Some(sentence(&error.to_string()).into());
                self.missing = Some(missing);
                self.vault = Some(vault);
                cx.notify();
            }
        }
    }
}

/// Opens what was just unlocked or restored: the editor, or first the
/// screen that makes a workspace saved by an older release ready, or the
/// screen of a workspace a newer Atelier updated (the editor, read-only,
/// if this version can still read it). Closes the current window either
/// way.
pub(crate) fn open_opened_and_close(
    opened: OpenedWorkspace,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    match opened {
        OpenedWorkspace::Ready(workspace) => open_workspace_and_close(*workspace, window, cx),
        OpenedWorkspace::NeedsUpgrade(pending) => {
            crate::open_upgrade_window(Box::new(pending), cx);
            window.remove_window();
        }
        // A newer Atelier's workspace this version can still read opens
        // read-only (ADR 0039).
        OpenedWorkspace::Newer(mut newer) if newer.can_be_read() => match newer.open_read_only() {
            Ok(workspace) => open_workspace_and_close(workspace, window, cx),
            Err(error) => {
                crate::open_message_window(
                    "Atelier can't open your workspace",
                    format!("{} Nothing was changed.", sentence(&error.to_string())),
                    None,
                    cx,
                );
                window.remove_window();
            }
        },
        OpenedWorkspace::Newer(newer) => {
            crate::open_newer_workspace_window(Box::new(newer), cx);
            window.remove_window();
        }
    }
}

/// A backup error as the phrase screen shows it: a wrong phrase as such,
/// the rest as its message.
fn store_error_of(error: BackupError) -> StoreError {
    match error {
        BackupError::Store(store_error) => store_error,
        other => StoreError::Database(other.to_string()),
    }
}

impl Render for MissingDatabaseScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let folder = self
            .missing
            .as_ref()
            .map(|missing| missing.folder().to_path_buf());
        let screen = screen_frame(window, cx)
            .child(title("The pages of this workspace are missing"))
            .child(explanation("The file that holds your pages (workspace.db) isn't in the workspace folder: \
                 it was moved, renamed or deleted. Nothing was changed. If you have it, put it back \
                 in the folder and open Atelier again, or restore one of your backups. Otherwise, \
                 start over with an empty workspace: your recovery phrase stays the same.", cx))
            .when_some(self.error.clone(), |screen, error| {
                screen.child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme::palette(cx).danger)
                        .child(error),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .when_some(folder, |buttons, folder| {
                        buttons.child(button("show", show_folder_label(), false, cx).on_click(
                            move |_, _, cx| cx.reveal_path(&folder.join(KEYS_FILE_NAME)),
                        ))
                    })
                    .child(button("quit", "Quit", false, cx).on_click(|_, _, cx| cx.quit()))
                    .child(
                        button("restore-backup", "Restore from a backup…", false, cx).on_click(
                            cx.listener(|screen, _, window, cx| screen.choose_backup(window, cx)),
                        ),
                    )
                    .child(
                        button(
                            "start-over",
                            if self.confirming {
                                "Click again to start over"
                            } else {
                                "Start over with an empty workspace"
                            },
                            self.confirming,
                            cx,
                        )
                        .on_click(cx.listener(|screen, _, window, cx| {
                            screen.start_over(window, cx)
                        })),
                    ),
            );
        window_frame::frame(screen, window, cx)
    }
}

/// Opens the editor on a workspace just unlocked or started over (with the
/// welcome pages if it is empty), and closes the current window.
pub(crate) fn open_workspace_and_close(
    workspace: Workspace,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    // A joined workspace whose pages didn't come yet waits for them: the
    // welcome pages would go to every device (ADR 0086).
    if workspace.is_waiting_for_its_pages().unwrap_or(false) {
        crate::open_join_window(
            JoinStart::Receive(Box::new(workspace)),
            crate::startup::this_device_vault(),
            cx,
        );
        window.remove_window();
        return;
    }
    match ready_to_show(workspace) {
        Ok((workspace, start_page)) => {
            crate::open_editor_window(workspace, start_page, cx);
            window.remove_window();
        }
        Err(failure) => log::error!("opening: {}", failure.message),
    }
}

/// An error message as a sentence: a capital letter, a final period.
pub fn sentence(message: &str) -> String {
    let mut characters = message.chars();
    let mut sentence: String = match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    };
    if !sentence.ends_with('.') {
        sentence.push('.');
    }
    sentence
}

// --- Shared pieces --------------------------------------------------------------

/// The background and margins of every screen, with the window's title
/// strip on Linux (see `window_frame`).
pub(crate) fn screen_frame(window: &mut Window, cx: &mut App) -> gpui::Div {
    let corners = window_frame::corner_radii(window);
    window_frame::round_like_window(div(), corners)
        .relative()
        .children(window_frame::title_strip(window, cx))
        .size_full()
        .flex()
        .flex_col()
        .gap(px(14.))
        .px(px(32.))
        .pt(px(44.))
        .pb(px(24.))
        .bg(theme::palette(cx).page)
        .text_color(theme::palette(cx).text)
        .font_family(theme::UI_FONT_FAMILY)
        .text_size(px(14.))
        .line_height(px(20.))
}

pub(crate) fn title(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(20.))
        .line_height(px(26.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn explanation(text: &'static str, cx: &gpui::App) -> impl IntoElement {
    div().text_color(theme::palette(cx).text_muted).child(text)
}

/// The label of the button that shows the workspace folder in the file
/// manager, named after the one of the system.
pub fn show_folder_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show the folder in Finder"
    } else {
        "Show the folder"
    }
}

/// A button: filled with the accent color when `primary`, outlined
/// otherwise.
pub(crate) fn button(
    id: &'static str,
    label: impl Into<SharedString>,
    primary: bool,
    cx: &gpui::App,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .px(px(14.))
        .py(px(6.))
        .rounded(px(6.))
        .cursor_pointer()
        .map(|button| {
            if primary {
                button
                    .bg(theme::palette(cx).cta)
                    .text_color(theme::palette(cx).cta_text)
            } else {
                button
                    .border_1()
                    .border_color(theme::palette(cx).stroke)
                    .hover(|style| style.bg(theme::palette(cx).hover))
            }
        })
        .child(label.into())
}
