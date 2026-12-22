//! The window shown when a device without the workspace asks for it: its
//! name, the code it must show too, "Allow" and "Refuse".
//!
//! Only a click allows: Enter does not answer, since the window may appear
//! while the user is typing. Escape refuses, and a click outside is ignored.

use gpui::{
    AnyElement, Context, Corners, CursorStyle, FontWeight, IntoElement, Pixels, div, prelude::*, px,
};

use super::Editor;
use crate::{theme, window_frame};

impl Editor {
    /// Gives the workspace to the device asking for it.
    pub(super) fn allow_pairing(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.sync.pairing.take() else {
            return;
        };
        if let Err(error) = request.allow(&self.workspace) {
            log::warn!("sync: the workspace couldn't be given: {error}");
        }
        cx.notify();
    }

    /// Says no to the device asking. Returns `false` when none was.
    pub(super) fn refuse_pairing(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(request) = self.sync.pairing.take() else {
            return false;
        };
        request.refuse();
        cx.notify();
        true
    }

    /// The window over everything else, while a device asks.
    pub(super) fn render_pairing_request(
        &self,
        window_corners: Corners<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let request = self.sync.pairing.as_ref()?;
        // Spaced in two halves, easier to compare: "123 456".
        let (first_half, second_half) = request.code.split_at(request.code.len() / 2);
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(12.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor(CursorStyle::PointingHand)
                .child(label)
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .map(|veil| window_frame::round_like_window(veil, window_corners))
                .bg(theme::palette(cx).backdrop)
                .child(
                    div()
                        .id("pairing-request")
                        .debug_selector(|| "pairing-request".to_string())
                        .w(px(380.))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .bg(theme::palette(cx).surface)
                        .rounded(px(10.))
                        .shadow(vec![theme::palette(cx).overlay_shadow(1.)])
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .child(format!(
                                    "“{}” asks to join this workspace",
                                    request.device_name
                                )),
                        )
                        .child(
                            div()
                                .py(px(8.))
                                .flex()
                                .justify_center()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(32.))
                                .child(format!("{first_half} {second_half}")),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .text_color(theme::palette(cx).text_muted)
                                .child(
                                    "Allow it only if it shows the same code. It will get every document of this workspace.",
                                ),
                        )
                        .child(
                            div()
                                .mt(px(8.))
                                .flex()
                                .justify_end()
                                .gap(px(8.))
                                .child(
                                    button("refuse-pairing", "Refuse")
                                        .hover(|style| style.bg(theme::palette(cx).hover))
                                        .on_click(cx.listener(|editor, _, _, cx| {
                                            editor.refuse_pairing(cx);
                                        })),
                                )
                                .child(
                                    button("allow-pairing", "Allow")
                                        .bg(theme::palette(cx).cta)
                                        .text_color(theme::palette(cx).cta_text)
                                        .on_click(cx.listener(|editor, _, _, cx| {
                                            editor.allow_pairing(cx);
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use atelier_core::{Caret, MemoryKeyVault, OpenedFolder, open_workspace_folder};
    use atelier_sync::{DeviceAddress, PairingEvent, PairingSearch, SyncConfig, SyncService};
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use crate::editor::Editor;
    use crate::editor::test_support::{click, is_drawn, open_editor_on};

    const PATIENCE: Duration = Duration::from_secs(20);

    /// An editor syncing a workspace on disk, and an "iPad" that just asked
    /// for it: its search, and the code it shows.
    fn asked<'cx>(
        folder: &tempfile::TempDir,
        cx: &'cx mut TestAppContext,
    ) -> (
        Entity<Editor>,
        &'cx mut VisualTestContext,
        PairingSearch,
        String,
    ) {
        let mut vault = MemoryKeyVault::default();
        let OpenedFolder::New(mut new) = open_workspace_folder(folder.path(), &mut vault).unwrap()
        else {
            panic!("a new folder creates a workspace");
        };
        let mut workspace = new.create(&mut vault).unwrap();
        let page = workspace.create_page("Garden");
        workspace.save_changes().unwrap();
        // Not announced: the test says where the computer is.
        let config = SyncConfig::for_workspace(&workspace, &mut vault, false)
            .unwrap()
            .unwrap();
        let service = SyncService::start(config).unwrap();
        service.accept_pairing(Some("Computer"));
        let announcement = service.announcement();
        let computer = DeviceAddress::announced(
            &announcement.name,
            [([127, 0, 0, 1], announcement.port).into()],
        )
        .unwrap();

        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        editor.update(cx, |editor, _| editor.sync.service = Some(service));
        let search = PairingSearch::start(false, || {}).unwrap();
        search.found(&computer);
        let Some(PairingEvent::Found { device, .. }) = search.wait_event(PATIENCE) else {
            panic!("the computer is listed");
        };
        search.ask(device, "iPad");
        let Some(PairingEvent::Code(code)) = search.wait_event(PATIENCE) else {
            panic!("a code to compare");
        };
        until(&editor, cx, |editor| editor.sync.pairing.is_some());
        (editor, cx, search, code)
    }

    /// Reads the service's events until `done` holds.
    fn until(editor: &Entity<Editor>, cx: &mut VisualTestContext, done: impl Fn(&Editor) -> bool) {
        let start = Instant::now();
        while !editor.update(cx, |editor, cx| {
            editor.read_sync_events(cx);
            done(editor)
        }) {
            assert!(start.elapsed() < PATIENCE, "it never happened");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[gpui::test]
    fn a_device_asking_is_shown_with_its_code_and_allow_gives_the_workspace(
        cx: &mut TestAppContext,
    ) {
        let folder = tempfile::tempdir().unwrap();
        let (editor, cx, search, code) = asked(&folder, cx);
        assert!(is_drawn("pairing-request", cx));
        editor.read_with(cx, |editor, _| {
            let request = editor.sync.pairing.as_ref().unwrap();
            assert_eq!(request.device_name, "iPad");
            assert_eq!(request.code, code);
        });

        click("allow-pairing", cx);

        assert!(matches!(
            search.wait_event(PATIENCE),
            Some(PairingEvent::Granted(_))
        ));
        assert!(!is_drawn("pairing-request", cx));
    }

    #[gpui::test]
    fn refuse_says_no_to_the_device(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let (_editor, cx, search, _) = asked(&folder, cx);

        click("refuse-pairing", cx);

        assert!(matches!(
            search.wait_event(PATIENCE),
            Some(PairingEvent::Refused)
        ));
        assert!(!is_drawn("pairing-request", cx));
    }

    #[gpui::test]
    fn enter_does_not_allow_and_escape_refuses(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let (_editor, cx, search, _) = asked(&folder, cx);

        cx.simulate_keystrokes("enter");
        assert!(is_drawn("pairing-request", cx));
        cx.simulate_keystrokes("escape");

        assert!(matches!(
            search.wait_event(PATIENCE),
            Some(PairingEvent::Refused)
        ));
        assert!(!is_drawn("pairing-request", cx));
    }

    #[gpui::test]
    fn the_window_closes_when_the_device_gives_up(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let (editor, cx, search, _) = asked(&folder, cx);

        drop(search);
        until(&editor, cx, |editor| editor.sync.pairing.is_none());

        assert!(!is_drawn("pairing-request", cx));
    }
}
