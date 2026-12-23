//! The window that pairs this computer with a device of an atelier (ADR
//! 0105, 0106): it lists the devices around that accept it, asks one, shows
//! the digits both must show, and takes what that device gives once its
//! user allowed it and this one said the digits match.
//!
//! What was given goes to `joining`: to a computer without an atelier, or to
//! the one open here.

use std::time::Duration;

use atelier_core::KeyVault;
use atelier_sync::{DeviceId, PairingEvent, PairingGrant, PairingSearch};
use gpui::{Context, IntoElement, Render, SharedString, Task, Window, div, prelude::*, px};

use crate::editor::computer_name;
use crate::joining::JoinInto;
use crate::key_screens::{PhraseTarget, button, screen_frame, sentence, title};
use crate::{startup, theme, window_frame};

/// How often the search's events are read.
const EVENTS_EVERY: Duration = Duration::from_millis(100);

/// Where the pairing stands.
#[derive(Debug, Default)]
enum Phase {
    /// The devices found are listed: one is to be chosen.
    #[default]
    Choosing,
    /// Asked: waiting for the digits.
    Asking,
    /// Both devices show `code`. `grant` is there once the other one
    /// allowed it.
    Code {
        code: String,
        grant: Option<PairingGrant>,
    },
    /// It said no, or the exchange broke off.
    Over(&'static str),
}

const REFUSED_TEXT: &str = "The other device didn't allow it, or is busy with another.";
const FAILED_TEXT: &str = "The other device stopped answering.";

/// The content of the pairing window.
pub struct PairingScreen {
    into: JoinInto,
    vault: Box<dyn KeyVault>,
    search: Option<PairingSearch>,
    /// The devices around, with their names, as they were found.
    found: Vec<(DeviceId, String)>,
    /// The name of the device asked.
    asked: String,
    phase: Phase,
    error: Option<SharedString>,
    _events: Task<()>,
}

impl PairingScreen {
    /// A window that starts looking at once. `vault` gets the key of
    /// the atelier joined.
    pub fn new(into: JoinInto, vault: Box<dyn KeyVault>, cx: &mut Context<Self>) -> Self {
        // The tests play the events themselves: they never touch the network.
        #[cfg(test)]
        let (search, error) = (None, None);
        #[cfg(not(test))]
        let (search, error) = match PairingSearch::start(true, || {}) {
            Ok(search) => (Some(search), None),
            Err(error) => {
                log::warn!("pairing: {error}");
                (None, Some(sentence(&error.to_string()).into()))
            }
        };
        let events = cx.spawn(async move |screen, cx| {
            loop {
                cx.background_executor().timer(EVENTS_EVERY).await;
                if screen.update(cx, |screen, cx| screen.read(cx)).is_err() {
                    return;
                }
            }
        });
        Self {
            into,
            vault,
            search,
            found: Vec::new(),
            asked: String::new(),
            phase: Phase::default(),
            error,
            _events: events,
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        while let Some(event) = self.search.as_ref().and_then(PairingSearch::try_event) {
            self.apply(event, cx);
        }
    }

    /// Takes one event of the search.
    fn apply(&mut self, event: PairingEvent, cx: &mut Context<Self>) {
        match event {
            PairingEvent::Found {
                device,
                device_name,
            } => {
                self.found.retain(|(listed, _)| *listed != device);
                self.found.push((device, device_name));
            }
            PairingEvent::Lost(device) => self.found.retain(|(listed, _)| *listed != device),
            PairingEvent::Code(code) => self.phase = Phase::Code { code, grant: None },
            PairingEvent::Granted(granted) => {
                if let Phase::Code { grant, .. } = &mut self.phase {
                    *grant = Some(granted);
                }
            }
            PairingEvent::Refused => self.phase = Phase::Over(REFUSED_TEXT),
            PairingEvent::Failed => self.phase = Phase::Over(FAILED_TEXT),
        }
        cx.notify();
    }

    /// A listed device was clicked.
    fn ask(&mut self, device: DeviceId, name: String, cx: &mut Context<Self>) {
        let Some(search) = &self.search else {
            return;
        };
        search.ask(device, &computer_name());
        self.asked = name;
        self.phase = Phase::Asking;
        self.error = None;
        cx.notify();
    }

    /// "They match": takes what the other device gave.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Code { grant, .. } = &mut self.phase else {
            return;
        };
        let Some(grant) = grant.take() else {
            return;
        };
        let vault = std::mem::replace(&mut self.vault, startup::this_device_vault());
        let done = self.into.join(grant.workspace_id, grant.key, vault, cx);
        match done {
            Ok(()) => window.remove_window(),
            Err(error) => {
                self.phase = Phase::default();
                self.error = Some(sentence(&error).into());
                cx.notify();
            }
        }
    }

    /// "Back": to the choice of a device, or out of the window.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.phase, Phase::Choosing) {
            self.phase = Phase::Choosing;
            return cx.notify();
        }
        if self.into.back_to_onboarding(false, cx) {
            window.remove_window();
        }
    }

    /// "Use the recovery phrase instead", when no device can be asked.
    fn use_phrase(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vault = std::mem::replace(&mut self.vault, startup::this_device_vault());
        crate::open_phrase_window(PhraseTarget::Join(self.into.take()), vault, cx);
        window.remove_window();
    }

    /// "Start from nothing": goes on with the onboarding.
    fn start_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.into.back_to_onboarding(true, cx) {
            window.remove_window();
        }
    }

    /// The devices found, one button each.
    fn devices(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let buttons = self
            .found
            .iter()
            .enumerate()
            .map(|(index, (device, name))| {
                let device = *device;
                let name = name.clone();
                div()
                    .id(("pairing-device", index))
                    .debug_selector(move || format!("pairing-device-{index}"))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme::palette(cx).stroke)
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::palette(cx).hover))
                    .child(name.clone())
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        screen.ask(device, name.clone(), cx);
                    }))
            });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(buttons.collect::<Vec<_>>())
    }
}

/// What the window says while looking.
const LOOKING_TEXT: &str = "On a device that already has your atelier, open Atelier, on the same \
    network, with Settings › Sync on. It will ask to allow this computer.";

impl Render for PairingScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = theme::palette(cx).text_muted;
        let (heading, text): (&'static str, SharedString) = match &self.phase {
            Phase::Choosing if self.found.is_empty() => {
                ("Looking for your devices…", LOOKING_TEXT.into())
            }
            Phase::Choosing => ("Choose a device", LOOKING_TEXT.into()),
            Phase::Asking => (
                "Asking…",
                format!("Waiting for {} to answer.", self.asked).into(),
            ),
            Phase::Code { grant: None, .. } => (
                "Allow this computer",
                format!("On {}, check these digits and choose Allow.", self.asked).into(),
            ),
            Phase::Code { grant: Some(_), .. } => (
                "Do the digits match?",
                format!("{} must show the same ones.", self.asked).into(),
            ),
            Phase::Over(reason) => ("That didn't work", (*reason).into()),
        };
        let can_confirm = matches!(self.phase, Phase::Code { grant: Some(_), .. });
        let choosing = matches!(self.phase, Phase::Choosing);
        let is_new = self.into.is_new();
        let screen = screen_frame(window, cx)
            .debug_selector(|| "pairing-screen".to_string())
            .child(title(heading))
            .child(div().text_color(muted).child(text))
            .when(choosing, |screen| screen.child(self.devices(cx)))
            .when_some(
                match &self.phase {
                    Phase::Code { code, .. } => Some(code.clone()),
                    _ => None,
                },
                |screen, code| {
                    screen.child(
                        div()
                            .debug_selector(|| "pairing-code".to_string())
                            .text_size(px(32.))
                            .line_height(px(40.))
                            .child(code),
                    )
                },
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
                    .flex_wrap()
                    .gap(px(10.))
                    .child(
                        button("pairing-back", "Back", false, cx)
                            .on_click(cx.listener(|screen, _, window, cx| screen.back(window, cx))),
                    )
                    .when(choosing, |buttons| {
                        buttons.child(
                            button("pairing-phrase", "Use the recovery phrase", false, cx)
                                .on_click(cx.listener(|screen, _, window, cx| {
                                    screen.use_phrase(window, cx)
                                })),
                        )
                    })
                    .when(choosing && is_new, |buttons| {
                        buttons.child(
                            button("pairing-new", "Start from nothing", true, cx).on_click(
                                cx.listener(|screen, _, window, cx| screen.start_new(window, cx)),
                            ),
                        )
                    })
                    .when(can_confirm, |buttons| {
                        buttons.child(button("pairing-confirm", "They match", true, cx).on_click(
                            cx.listener(|screen, _, window, cx| screen.confirm(window, cx)),
                        ))
                    }),
            );
        window_frame::frame(screen, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{MemoryKeyVault, OpenedAtelier, open_atelier};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;

    fn joining_screen(
        cx: &mut TestAppContext,
    ) -> (
        tempfile::TempDir,
        Entity<PairingScreen>,
        &mut VisualTestContext,
    ) {
        let root = tempfile::tempdir().expect("a temporary folder");
        let mut vault = MemoryKeyVault::default();
        let Ok(OpenedAtelier::New(new_atelier)) = open_atelier(root.path(), &mut vault) else {
            panic!("an empty folder has no atelier");
        };
        let into = JoinInto::New(Some(Box::new(new_atelier)));
        let (screen, cx) =
            cx.add_window_view(|_, cx| PairingScreen::new(into, Box::new(vault), cx));
        cx.run_until_parked();
        (root, screen, cx)
    }

    #[gpui::test]
    fn the_digits_show_but_nothing_is_confirmed_before_the_other_allows(cx: &mut TestAppContext) {
        let (root, screen, cx) = joining_screen(cx);
        screen.update(cx, |screen, cx| {
            screen.apply(PairingEvent::Code("123456".to_string()), cx);
        });
        cx.run_until_parked();

        assert!(cx.debug_bounds("pairing-code").is_some());
        assert!(cx.debug_bounds("pairing-confirm").is_none());
        assert!(
            !root
                .path()
                .join("atelier")
                .join(atelier_core::KEYS_FILE_NAME)
                .exists()
        );
    }

    #[gpui::test]
    fn a_refusal_says_so_and_back_returns_to_the_devices(cx: &mut TestAppContext) {
        let (_root, screen, cx) = joining_screen(cx);
        screen.update(cx, |screen, cx| screen.apply(PairingEvent::Refused, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("pairing-phrase").is_none());

        let back = cx.debug_bounds("pairing-back").expect("drawn");
        cx.simulate_click(back.center(), gpui::Modifiers::none());
        cx.run_until_parked();

        assert!(cx.debug_bounds("pairing-phrase").is_some());
    }
}
