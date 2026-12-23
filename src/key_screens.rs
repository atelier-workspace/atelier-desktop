//! The screens that open a workspace which can't open by itself (ADR 0007
//! in the docs repository):
//!
//! - [`UnlockScreen`]: when the phrase is needed (the key isn't on this
//!   computer, or the keys file is missing): the user types or pastes it;
//! - [`MissingDatabaseScreen`]: when the pages (`workspace.db`) are missing:
//!   put them back, or start over with the same phrase.
//!
//! [`UnlockScreen`] also opens the atelier whose key isn't on this computer,
//! takes the phrase of an atelier to join ([`PhraseTarget::Join`], then
//! `join_screen` looks for it), and checks one ([`PhraseTarget::Check`]).
//!
//! The phrase of a new atelier is shown by `onboarding`.
//!
//! Each screen is its own small window. Once done, a screen opens the
//! editor window and closes its own. Simple and functional for now: their final
//! design comes from the Figma prototype.

use std::path::PathBuf;

use atelier_core::{
    BackupError, KEYS_FILE_NAME, KeyError, KeyVault, LockReason, LockedAtelier, LockedFolder,
    MissingDatabase, OpenedWorkspace, RecoveryPhrase, StoreError, Workspace,
};
use gpui::{
    App, Context, FocusHandle, Focusable, FontWeight, KeyDownEvent, PathPromptOptions, Render,
    SharedString, WeakEntity, Window, div, prelude::*, px,
};
use zeroize::Zeroizing;

use crate::editor::Editor;
use crate::joining::JoinInto;
use crate::startup::ready_to_show;
use crate::{startup, theme, window_frame};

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
    /// Opening the atelier, whose key isn't on this computer.
    UnlockAtelier(Box<LockedAtelier>),
    /// Joining the atelier another device has (ADR 0110).
    Join(JoinInto),
    /// Checking a phrase against the atelier open in this editor.
    Check(WeakEntity<Editor>),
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
    /// Whether the phrase checked is the atelier's.
    is_right: bool,
    focus_handle: FocusHandle,
}

/// What the screen says first when the keychain refused to give the key.
fn keychain_failure(reason: &LockReason) -> Option<SharedString> {
    match reason {
        LockReason::KeychainFailed(error) => {
            Some(format!("The keychain couldn't give the key: {error}.").into())
        }
        _ => None,
    }
}

impl UnlockScreen {
    /// A screen asking for the phrase for `target`; the key goes into
    /// `vault` afterwards.
    pub fn new(target: PhraseTarget, vault: Box<dyn KeyVault>, cx: &mut Context<Self>) -> Self {
        let error = match &target {
            PhraseTarget::Unlock(locked) => keychain_failure(locked.reason()),
            PhraseTarget::UnlockAtelier(locked) => keychain_failure(&locked.reason()),
            PhraseTarget::StartOver(_)
            | PhraseTarget::RestoreBackup(..)
            | PhraseTarget::Join(_)
            | PhraseTarget::Check(_) => None,
        };
        Self {
            target,
            vault,
            typed: Zeroizing::new(String::new()),
            error,
            is_right: false,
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
            PhraseTarget::UnlockAtelier(_) => (
                "Enter your recovery phrase",
                "This computer doesn't have the key of your atelier (a copy, or a reset keychain). \
                 Its 24 words open it; this computer then keeps the key.",
                "Unlock",
            ),
            PhraseTarget::Join(_) => (
                "Join your atelier",
                "Enter your 24-word recovery phrase. Atelier then looks for one of your devices, \
                 on this network, and brings your workspaces from it.",
                "Join",
            ),
            PhraseTarget::Check(_) => (
                "Check a recovery phrase",
                "Enter the 24 words you kept, to know whether they are the ones of this atelier.",
                "Check",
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
                self.is_right = false;
            }
            "enter" => return self.submit(window, cx),
            _ => {
                if let Some(character) = &keystroke.key_char {
                    self.typed.push_str(character);
                    self.is_right = false;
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
        self.error = None;
        match &mut self.target {
            PhraseTarget::Join(into) => {
                let into = into.take();
                return self.join(into, &phrase, window, cx);
            }
            PhraseTarget::Check(editor) => {
                let checked = editor.update(cx, |editor, _| editor.is_recovery_phrase(&phrase));
                match checked.unwrap_or_else(|_| Err("Atelier's window was closed".to_string())) {
                    Ok(is_right) => {
                        self.is_right = is_right;
                        if !is_right {
                            self.error = Some("These words aren't this atelier's.".into());
                        }
                    }
                    Err(error) => self.error = Some(sentence(&error).into()),
                }
                return cx.notify();
            }
            PhraseTarget::UnlockAtelier(locked) => {
                return match locked.unlock(&phrase, self.vault.as_mut()) {
                    Ok(atelier) => {
                        let (startup, atelier) =
                            startup::open_last_workspace(atelier, startup::this_device_vault());
                        crate::show_startup(startup, atelier, cx);
                        window.remove_window();
                    }
                    Err(StoreError::Key(KeyError::WrongPhrase)) => {
                        self.error = Some("This phrase doesn't open this atelier.".into());
                        cx.notify();
                    }
                    Err(error) => {
                        self.error = Some(sentence(&error.to_string()).into());
                        cx.notify();
                    }
                };
            }
            PhraseTarget::Unlock(_)
            | PhraseTarget::StartOver(_)
            | PhraseTarget::RestoreBackup(..) => {}
        }
        let opened = match &mut self.target {
            PhraseTarget::Unlock(locked) => locked.unlock(&phrase, self.vault.as_mut()),
            PhraseTarget::StartOver(missing) => missing
                .start_over(Some(&phrase), self.vault.as_mut())
                .map(|workspace| OpenedWorkspace::Ready(Box::new(workspace))),
            PhraseTarget::RestoreBackup(missing, backup) => missing
                .restore_backup(backup, Some(&phrase), self.vault.as_mut())
                .map_err(store_error_of),
            PhraseTarget::UnlockAtelier(_) | PhraseTarget::Join(_) | PhraseTarget::Check(_) => {
                return;
            }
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
    /// "Back": from joining, the onboarding again.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let can_close = match &mut self.target {
            PhraseTarget::Join(into) => into.back_to_onboarding(false, cx),
            _ => true,
        };
        if can_close {
            window.remove_window();
        }
    }

    /// Looks for the atelier whose phrase is `phrase` (`join_screen`).
    fn join(
        &mut self,
        into: JoinInto,
        phrase: &RecoveryPhrase,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match phrase.workspace_key() {
            Ok(key) => {
                let vault = std::mem::replace(&mut self.vault, startup::this_device_vault());
                crate::open_join_window(into, key, vault, cx);
                window.remove_window();
            }
            Err(error) => {
                self.target = PhraseTarget::Join(into);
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
                .when(self.is_right, |screen| {
                    screen.child(
                        div()
                            .debug_selector(|| "phrase-is-right".to_string())
                            .child("These are the words of this atelier."),
                    )
                })
                .child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .when(
                            matches!(self.target, PhraseTarget::Join(_) | PhraseTarget::Check(_)),
                            |buttons| {
                                buttons.child(button("phrase-back", "Back", false, cx).on_click(
                                    cx.listener(|screen, _, window, cx| screen.leave(window, cx)),
                                ))
                            },
                        )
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

pub(crate) fn explanation(text: &'static str, cx: &gpui::App) -> impl IntoElement {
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
