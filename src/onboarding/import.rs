//! The import screen: starting with the sample pages, or bringing notes over
//! from another app. Nothing is written here: the choice is checked on the
//! spot, then the editor imports it once the workspace is created.

use std::path::PathBuf;

use atelier_core::ImportDestination;
use gpui::{
    Context, CursorStyle, ExternalPaths, FontWeight, SharedString, div, img, prelude::*, px, svg,
};

use super::Onboarding;
use crate::editor::{ImportSource, PendingImport};
use crate::key_screens::{button, sentence, title};
use crate::theme;

/// What was chosen on the import screen.
#[derive(Default)]
pub(super) struct ImportChoice {
    /// The app the notes come from; `None` starts fresh.
    source: Option<ImportSource>,
    /// The files or folder chosen, already checked.
    paths: Vec<PathBuf>,
    /// Why the last files chosen were refused.
    error: Option<SharedString>,
}

impl ImportChoice {
    /// Whether the screen can be left: starting fresh, or with files.
    pub(super) fn is_complete(&self) -> bool {
        self.source.is_none() || !self.paths.is_empty()
    }

    /// The import to run once the editor is open, if one was chosen.
    pub(super) fn pending(&self) -> Option<PendingImport> {
        let source = self.source?;
        (!self.paths.is_empty()).then(|| PendingImport {
            source,
            paths: self.paths.clone(),
        })
    }
}

impl Onboarding {
    /// A card was clicked. Another app forgets the files of the previous one.
    pub(super) fn select_import_source(
        &mut self,
        source: Option<ImportSource>,
        cx: &mut Context<Self>,
    ) {
        if self.import.source != source {
            self.import = ImportChoice {
                source,
                ..Default::default()
            };
            cx.notify();
        }
    }

    /// Asks for the files or the folder with the system's file dialog.
    fn choose_import(&mut self, source: ImportSource, cx: &mut Context<Self>) {
        let chosen_paths = cx.prompt_for_paths(source.path_prompt());
        cx.spawn(async move |onboarding, cx| {
            let Ok(Ok(Some(paths))) = chosen_paths.await else {
                return;
            };
            onboarding
                .update(cx, |onboarding, cx| {
                    onboarding.accept_import(source, paths, cx)
                })
                .ok();
        })
        .detach();
    }

    /// Keeps `paths` if they are an export of `source`, or says why not.
    pub(super) fn accept_import(
        &mut self,
        source: ImportSource,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        // Another card may have been clicked while the dialog was open.
        if self.import.source != Some(source) {
            return;
        }
        let chosen = PendingImport { source, paths };
        match chosen.job(ImportDestination::TopLevel) {
            Ok(_) => {
                self.import.paths = chosen.paths;
                self.import.error = None;
            }
            Err(error) => {
                self.import.paths.clear();
                self.import.error = Some(sentence(&error).into());
            }
        }
        cx.notify();
    }
}

/// The chosen files in a few words: the name of one, or how many.
fn chosen_label(paths: &[PathBuf]) -> String {
    match paths {
        [path] => {
            let name = path.file_name().unwrap_or(path.as_os_str());
            format!("Ready to import {}", name.to_string_lossy())
        }
        _ => format!("Ready to import {} files", paths.len()),
    }
}

/// The choices (starting fresh, or one per import source), and what the
/// chosen one needs.
pub(super) fn screen(choice: &ImportChoice, cx: &mut Context<Onboarding>) -> impl IntoElement {
    let palette = *theme::palette(cx);
    let choices = std::iter::once(None).chain(ImportSource::ALL.map(Some));
    let cards =
        choices.map(|source| {
            let (id, name) = match source {
                None => ("onboarding-source-fresh", "Start fresh"),
                Some(source) => (source.onboarding_card_id(), source.app_name()),
            };
            let logo = match source {
                None => svg()
                    .path("icons/plus.svg")
                    .size(px(32.))
                    .text_color(palette.text_muted)
                    .into_any_element(),
                Some(source) => img(source.large_logo()).size(px(32.)).into_any_element(),
            };
            let selected = source == choice.source;
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .w(px(130.))
                .h(px(100.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .rounded(px(12.))
                .border_2()
                .border_color(if selected {
                    palette.accent
                } else {
                    palette.stroke
                })
                .bg(palette.page)
                .cursor(CursorStyle::PointingHand)
                .child(logo)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                .on_click(cx.listener(move |onboarding, _, _, cx| {
                    onboarding.select_import_source(source, cx)
                }))
        });
    let detail = div()
        .id("onboarding-import-detail")
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.))
        .w(px(560.))
        .h(px(150.))
        .text_center();
    let detail = match choice.source {
        None => detail.child(
            div()
                .text_color(palette.text_muted)
                .child("A few pages to try things out. You can import later, from Settings."),
        ),
        Some(source) => {
            let label = match source {
                ImportSource::AtelierFile => "Choose a .atelier file…",
                _ if source.takes_a_folder() => "Choose a folder or .zip…",
                _ => "Choose .zip files…",
            };
            detail
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(source.instructions()),
                )
                .child(
                    button("onboarding-choose-import", label, false, cx).on_click(cx.listener(
                        move |onboarding, _, _, cx| onboarding.choose_import(source, cx),
                    )),
                )
                .when(!choice.paths.is_empty(), |detail| {
                    detail.child(chosen_label(&choice.paths))
                })
                .when_some(choice.error.clone(), |detail, error| {
                    detail.child(div().text_color(palette.danger).child(error))
                })
                .on_drop(
                    cx.listener(move |onboarding, paths: &ExternalPaths, _, cx| {
                        onboarding.accept_import(source, paths.paths().to_vec(), cx)
                    }),
                )
        }
    };
    div()
        .debug_selector(|| "onboarding-import".to_string())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(18.))
        .child(title("Bring your notes"))
        .child(div().flex().gap(px(10.)).children(cards))
        .child(detail)
}
