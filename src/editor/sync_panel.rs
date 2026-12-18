//! The sync's icon in the sidebar's footer, and the panel it opens
//! (ADR 0088): where the sync stands at a glance (synced, syncing,
//! looking for devices, a problem), then in detail: this device, the
//! workspace's other devices, and what went between them lately.

use atelier_sync::{DeviceId, Direction};
use gpui::{AnyElement, ClickEvent, Context, CursorStyle, Hsla, IntoElement, div, prelude::*, px};

use super::Editor;
use super::menu;
use super::sidebar::sidebar_icon;
use super::sync::{RecentTransfer, TransferredItem};
use super::sync_settings::needs_the_user;
use super::trash::{seconds_since_1970, time_ago};
use crate::theme;

/// From the click on the icon to the panel's bottom-left corner: just
/// above the icon, its left edge on the icon's.
const PANEL_OFFSET_X: f32 = 12.;
const PANEL_OFFSET_Y: f32 = 16.;

/// How many connected devices the words name before they only count them.
const NAMED_IN_WORDS: usize = 2;

/// Where the sync stands, as its icon shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SyncState {
    /// Connected to at least one other device, nothing on its way.
    Synced,
    /// Changes or a file are on their way, or just went.
    Syncing,
    /// Running, with no other device of the workspace around: it keeps
    /// looking.
    Looking,
    /// Something the user should know: sync couldn't start, this device
    /// was removed, or a device needs a newer Atelier.
    Issue,
}

impl SyncState {
    /// The icon of the state, in `assets/icons`.
    fn icon(self) -> &'static str {
        match self {
            SyncState::Synced => "icons/cloud-check.svg",
            SyncState::Syncing => "icons/cloud-sync.svg",
            SyncState::Looking => "icons/cloud.svg",
            SyncState::Issue => "icons/cloud-exclamation-point.svg",
        }
    }
}

impl Editor {
    /// Where the sync stands, and in words; `None` when it shows nothing:
    /// sync turned off, or a workspace that doesn't sync.
    pub(super) fn sync_state(&self) -> Option<(SyncState, String)> {
        if !self.sync.on {
            return None;
        }
        if self.sync.removed_here {
            return Some((SyncState::Issue, "Removed from this workspace".to_string()));
        }
        if self.sync.problem.is_some() {
            return Some((SyncState::Issue, "Sync couldn't start".to_string()));
        }
        self.sync.service.as_ref()?;
        let busy = !self.sync.transferring.is_empty()
            || self
                .sync
                .busy_until
                .is_some_and(|until| std::time::Instant::now() < until);
        let connected = &self.sync.devices;
        if busy && !connected.is_empty() {
            return Some((SyncState::Syncing, "Syncing…".to_string()));
        }
        if let Some((device, refusal)) = &self.sync.refused
            && needs_the_user(refusal)
            && connected.is_empty()
        {
            return Some((
                SyncState::Issue,
                format!("{} can't sync", self.device_label(*device)),
            ));
        }
        if connected.is_empty() {
            return Some((
                SyncState::Looking,
                "Looking for your other devices…".to_string(),
            ));
        }
        let words = if connected.len() > NAMED_IN_WORDS {
            format!("Synced with {} devices", connected.len())
        } else {
            let names: Vec<String> = connected
                .iter()
                .map(|device| self.device_label(*device))
                .collect();
            format!("Synced with {}", names.join(" and "))
        };
        Some((SyncState::Synced, words))
    }

    /// A device's name in the list, or its short id until it named
    /// itself.
    pub(super) fn device_label(&self, device: DeviceId) -> String {
        self.sync
            .listed
            .iter()
            .find(|listed| listed.id == device.sync_id() && !listed.name.is_empty())
            .map_or_else(|| device.to_string(), |listed| listed.name.clone())
    }

    /// The sync's icon in the sidebar's footer; a click opens its panel.
    pub(super) fn render_sync_icon(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (state, words) = self.sync_state()?;
        let palette = theme::palette(cx);
        let colour: Hsla = match state {
            SyncState::Issue => palette.danger,
            SyncState::Looking => palette.placeholder,
            SyncState::Synced | SyncState::Syncing => palette.icon,
        };
        let is_open = self.sync.panel.is_some();
        Some(
            div()
                .id("sync-icon")
                .debug_selector(|| "sync-icon".to_string())
                .tooltip(super::tooltip::text(words))
                .size(px(theme::SIDEBAR_ICON_SIZE))
                .rounded(px(4.))
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(palette.hover))
                .when(is_open, |icon| icon.bg(palette.selected_row))
                .child(sidebar_icon(state.icon(), theme::SIDEBAR_ICON_SIZE, colour))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|editor, click: &ClickEvent, window, cx| {
                    window.focus(&editor.focus_handle, cx);
                    editor.toggle_sync_panel(click.position(), cx);
                }))
                .into_any_element(),
        )
    }

    /// Opens the sync's panel at `position`, or closes it.
    pub(super) fn toggle_sync_panel(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.sync.panel = match self.sync.panel {
            Some(_) => None,
            None => Some(position),
        };
        cx.notify();
    }

    /// The sync's panel: where it stands, the devices, the last transfers.
    pub(super) fn render_sync_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let position = self.sync.panel?;
        let (state, words) = self
            .sync_state()
            .unwrap_or((SyncState::Looking, "Sync is off on this device".to_string()));
        let palette = theme::palette(cx);
        let muted = palette.text_muted;
        let line = |left: AnyElement, right: AnyElement| {
            div()
                .w_full()
                .px(px(theme::MENU_BUTTON_PADDING_X))
                .py(px(3.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .min_w_0()
                        .child(left),
                )
                .child(div().flex_none().text_color(muted).child(right))
        };
        let text = |words: String| div().truncate().child(words).into_any_element();
        let muted_text =
            move |words: String| div().text_color(muted).child(words).into_any_element();

        // The state on its own line, then where it syncs: a long state
        // never runs into it.
        let header = div()
            .w_full()
            .px(px(theme::MENU_BUTTON_PADDING_X))
            .py(px(3.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(sidebar_icon(state.icon(), 18., palette.icon))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(div().truncate().child(words))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(muted)
                            .child("On this network"),
                    ),
            );

        let this_device = line(
            text(self.this_device_name()),
            muted_text("This device".to_string()),
        );
        let others = self
            .sync
            .listed
            .iter()
            .filter(|device| Some(device.id) != self.sync.this_device && !device.removed)
            .map(|device| {
                let connected = self
                    .sync
                    .devices
                    .iter()
                    .find(|connected| connected.sync_id() == device.id);
                let status = match connected {
                    Some(connected) if self.sync.transferring.contains_key(connected) => {
                        "Syncing…".to_string()
                    }
                    Some(_) => "Synced".to_string(),
                    None => match device.last_seen {
                        Some(seen_at) => {
                            format!(
                                "Seen {}",
                                time_ago(seen_at, seconds_since_1970()).to_lowercase()
                            )
                        }
                        None => "Not seen yet".to_string(),
                    },
                };
                let name = if device.name.is_empty() {
                    "Unnamed device".to_string()
                } else {
                    device.name.clone()
                };
                line(text(name), muted_text(status))
            });

        let recent: Vec<AnyElement> = self
            .sync
            .recent
            .iter()
            .map(|transfer| self.render_recent_transfer(transfer, cx))
            .collect();

        let issue = self
            .sync_status()
            .into_iter()
            .filter(|status| !status.starts_with("No other device"))
            .map(|status| {
                div()
                    .w_full()
                    .px(px(theme::MENU_BUTTON_PADDING_X))
                    .text_size(px(12.))
                    .text_color(muted)
                    .child(status)
            });

        let settings_button = div()
            .id("sync-panel-settings")
            .debug_selector(|| "sync-panel-settings".to_string())
            .w_full()
            .px(px(theme::MENU_BUTTON_PADDING_X))
            .py(px(3.))
            .rounded(px(4.))
            .cursor(CursorStyle::PointingHand)
            .hover(|style| style.bg(palette.hover))
            .child("Sync settings…")
            .on_click(cx.listener(|editor, _, _, cx| {
                editor.sync.panel = None;
                editor.open_sync_settings(cx);
            }));

        // The menus' separator is as wide as a menu: this panel is wider.
        let separator = || {
            div()
                .w_full()
                .px(px(theme::MENU_BUTTON_PADDING_X))
                .child(div().h(px(1.)).bg(palette.stroke))
        };
        let panel = menu::panel("sync-panel", cx)
            .debug_selector(|| "sync-panel".to_string())
            .w(px(theme::SYNC_PANEL_WIDTH))
            .child(self.popover_layers(cx))
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.sync.panel = None;
                cx.notify();
            }))
            .child(
                menu::sections()
                    .child(menu::group().child(header).children(issue))
                    .child(separator())
                    .child(menu::group().child(this_device).children(others))
                    .when(!recent.is_empty(), |sections| {
                        sections.child(separator()).child(
                            menu::group()
                                .child(menu::title("Recent", cx))
                                .children(recent),
                        )
                    })
                    .child(separator())
                    .child(menu::group().child(settings_button)),
            );
        // It opens upwards from the icon, at the bottom of the sidebar,
        // its left edge on the icon's.
        let corner = gpui::point(
            position.x - px(PANEL_OFFSET_X),
            position.y - px(PANEL_OFFSET_Y),
        );
        Some(
            gpui::deferred(
                gpui::anchored()
                    .anchor(gpui::Anchor::BottomLeft)
                    .position(corner)
                    .snap_to_window_with_margin(px(theme::MENU_WINDOW_MARGIN))
                    .child(menu::fade_in("sync-panel-fade", panel)),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// One transfer of the panel: what went, which way, and a tick once
    /// it went through.
    fn render_recent_transfer(&self, transfer: &RecentTransfer, cx: &gpui::App) -> AnyElement {
        let palette = theme::palette(cx);
        let (icon, name) = match transfer.item {
            TransferredItem::Document(document) => (
                "icons/file-text.svg",
                self.workspace
                    .info(document)
                    .map(|info| info.title.clone())
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| "Untitled".to_string()),
            ),
            TransferredItem::Asset { bytes, .. } => (
                "icons/file.svg",
                format!("Image or file · {}", size_in_words(bytes)),
            ),
        };
        let direction = match transfer.direction {
            Direction::Sent => "icons/arrow-up.svg",
            Direction::Received => "icons/arrow-down.svg",
        };
        let state = if transfer.done {
            sidebar_icon("icons/check.svg", 14., palette.accent).into_any_element()
        } else {
            div()
                .text_color(palette.text_muted)
                .child("…")
                .into_any_element()
        };
        div()
            .w_full()
            .px(px(theme::MENU_BUTTON_PADDING_X))
            .py(px(3.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .child(sidebar_icon(icon, 14., palette.icon))
                    .child(div().truncate().child(name)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(sidebar_icon(direction, 12., palette.text_muted))
                    .child(state),
            )
            .into_any_element()
    }
}

/// A size in bytes, in words: "820 B", "14 KB", "1.4 MB".
fn size_in_words(bytes: usize) -> String {
    const KB: f64 = 1_000.;
    const MB: f64 = 1_000_000.;
    let bytes_f = bytes as f64;
    if bytes_f < KB {
        format!("{bytes} B")
    } else if bytes_f < MB {
        format!("{:.0} KB", bytes_f / KB)
    } else {
        format!("{:.1} MB", bytes_f / MB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::*;
    use atelier_core::{BlockKind, Caret};
    use gpui::TestAppContext;

    fn open_garden(
        cx: &mut TestAppContext,
    ) -> (gpui::Entity<Editor>, &mut gpui::VisualTestContext) {
        open_editor(
            cx,
            &[
                (BlockKind::Title, "Garden", 0),
                (BlockKind::Paragraph, "", 0),
            ],
            Caret::new(1, 0),
        )
    }

    #[test]
    fn sizes_read_in_words() {
        assert_eq!(size_in_words(820), "820 B");
        assert_eq!(size_in_words(14_200), "14 KB");
        assert_eq!(size_in_words(1_400_000), "1.4 MB");
    }

    /// A sync service on this computer only, for a device id.
    fn service() -> atelier_sync::SyncService {
        let key = atelier_core::WorkspaceKey::from_bytes(&[7; atelier_core::KEY_LENGTH]).unwrap();
        atelier_sync::SyncService::start(atelier_sync::SyncConfig {
            keys: atelier_core::SyncKeys::new(&key),
            device_secret: atelier_core::DeviceSyncSecret::from_bytes(&[1; 32]).unwrap(),
            local_network: false,
            role: atelier_sync::SyncRole::Member(atelier_core::WorkspaceId::new()),
        })
        .unwrap()
    }

    #[gpui::test]
    fn a_transfer_shows_as_syncing_then_ticked(cx: &mut TestAppContext) {
        let (editor, cx) = open_garden(cx);
        editor.update(cx, |editor, _| {
            let service = service();
            // Its own id stands for another device here.
            let other = service.device();
            editor.sync.service = Some(service);
            assert_eq!(
                editor.sync_state().map(|(state, _)| state),
                Some(SyncState::Looking)
            );
            editor.sync.devices.push(other);
            assert_eq!(
                editor.sync_state().map(|(state, _)| state),
                Some(SyncState::Synced)
            );

            let garden = editor.pane.shown_page;
            let transfer = atelier_sync::Transfer {
                direction: Direction::Received,
                what: atelier_sync::Transferred::Changes {
                    documents: vec![garden],
                    bytes: 120,
                },
            };
            editor.transfer_started(other, &transfer);
            assert_eq!(
                editor.sync_state().map(|(state, _)| state),
                Some(SyncState::Syncing)
            );
            assert!(!editor.sync.recent[0].done);
            editor.transfer_ended(other, &transfer);
            assert!(editor.sync.recent[0].done);
            // Still shown as busy for a moment, then synced.
            assert_eq!(
                editor.sync_state().map(|(state, _)| state),
                Some(SyncState::Syncing)
            );
            editor.sync.busy_until = None;
            assert_eq!(
                editor.sync_state().map(|(state, _)| state),
                Some(SyncState::Synced)
            );
        });
    }

    #[gpui::test]
    fn no_icon_when_the_workspace_doesnt_sync(cx: &mut TestAppContext) {
        let (editor, cx) = open_garden(cx);
        editor.read_with(cx, |editor, _| assert_eq!(editor.sync_state(), None));
        cx.run_until_parked();
        assert!(cx.debug_bounds("sync-icon").is_none());
    }

    #[gpui::test]
    fn a_removed_device_shows_an_issue_and_its_panel_leads_to_the_settings(
        cx: &mut TestAppContext,
    ) {
        let (editor, cx) = open_garden(cx);
        editor.update(cx, |editor, cx| {
            editor.sync.removed_here = true;
            cx.notify();
        });
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.sync_state(),
                Some((SyncState::Issue, "Removed from this workspace".to_string()))
            );
        });
        cx.run_until_parked();
        let icon = cx
            .debug_bounds("sync-icon")
            .expect("the sidebar shows the icon");
        cx.simulate_click(icon.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("sync-panel").is_some());
        let settings = cx.debug_bounds("sync-panel-settings").expect("drawn");
        cx.simulate_click(settings.center(), gpui::Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert!(editor.sync.panel.is_none());
            let panel = editor.settings_panel.as_ref().expect("Settings opened");
            assert_eq!(panel.search_field.text(), "Sync");
        });
    }
}
