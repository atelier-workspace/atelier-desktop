//! What joins another device's atelier (ADR 0106): a computer that has none
//! yet, or the one open in an editor, with its workspaces. Pairing
//! (`pairing_join`) and the recovery phrase (`join_screen`) both end here,
//! with the id and the key the other device gave.

use atelier_core::{KeyVault, NewAtelier, WorkspaceId, WorkspaceKey};
use gpui::{App, WeakEntity};

use crate::editor::Editor;
use crate::startup;

/// Where the atelier given goes.
pub enum JoinInto {
    /// This computer has no atelier yet. `None` once it was used.
    New(Option<Box<NewAtelier>>),
    /// The atelier of this editor's workspace joins the other one; or, given
    /// the same one, syncs again after it was removed from it.
    Open(WeakEntity<Editor>),
}

impl JoinInto {
    /// Joins the atelier `id`, whose key is `key`, and shows what comes next.
    /// This computer's key goes into `vault`.
    pub fn join(
        &mut self,
        id: WorkspaceId,
        key: WorkspaceKey,
        mut vault: Box<dyn KeyVault>,
        cx: &mut App,
    ) -> Result<(), String> {
        match self {
            JoinInto::New(new_atelier) => {
                let new_atelier = new_atelier
                    .take()
                    .ok_or("this didn't work the first time: open Atelier again")?;
                let atelier = new_atelier
                    .join(id, key, vault.as_mut())
                    .map_err(|error| error.to_string())?;
                log::info!("this computer joined an atelier");
                let (startup, atelier) = startup::open_last_workspace(atelier, vault);
                crate::show_startup(startup, atelier, cx);
                Ok(())
            }
            JoinInto::Open(editor) => editor
                .update(cx, |editor, cx| {
                    editor.join_atelier(id, key, vault.as_mut(), cx)
                })
                .unwrap_or_else(|_| Err("Atelier's window was closed".to_string())),
        }
    }

    /// Whether this computer has no atelier yet.
    pub fn is_new(&self) -> bool {
        matches!(self, JoinInto::New(_))
    }

    /// Goes back to the onboarding, for a computer without an atelier:
    /// `past_nearby` if the devices around were offered already. Returns
    /// whether the window can close.
    pub fn back_to_onboarding(&mut self, past_nearby: bool, cx: &mut App) -> bool {
        match self {
            JoinInto::New(new_atelier) => match new_atelier.take() {
                Some(new_atelier) => {
                    let vault = startup::this_device_vault();
                    crate::open_onboarding(new_atelier, vault, past_nearby, cx);
                    true
                }
                None => false,
            },
            JoinInto::Open(_) => true,
        }
    }

    /// Takes it out, for the next window of the same joining. What stays can
    /// join nothing more.
    pub fn take(&mut self) -> Self {
        match self {
            JoinInto::New(new_atelier) => JoinInto::New(new_atelier.take()),
            JoinInto::Open(editor) => JoinInto::Open(editor.clone()),
        }
    }
}
