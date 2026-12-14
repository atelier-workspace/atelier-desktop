//! The "Make it yours" screen: light or dark, and the tint, applied to the
//! whole app at once and shown on a small picture of a page.

use gpui::{Context, CursorStyle, FontWeight, Hsla, SharedString, div, prelude::*, px};

use super::Onboarding;
use crate::key_screens::title;
use crate::theme::{self, Appearance, Tint, TintChoice};

/// The appearance screen: the choices on the left, their effect on the right.
pub(super) fn screen(cx: &mut Context<Onboarding>) -> impl IntoElement {
    let palette = *theme::palette(cx);
    let choices = div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .w(px(360.))
        .child(title("Make it yours"))
        .child(
            div()
                .text_color(palette.text_muted)
                .child("You can change all of this later in Settings."),
        )
        .child(heading("Appearance"))
        .child(appearance_choices(cx))
        .child(heading(tint_heading(cx)))
        .child(tint_swatches(cx));

    div()
        .debug_selector(|| "onboarding-appearance".to_string())
        .flex()
        .items_center()
        .gap(px(48.))
        .child(choices)
        .child(preview(cx))
}

fn heading(text: impl Into<SharedString>) -> impl IntoElement {
    div().font_weight(FontWeight::SEMIBOLD).child(text.into())
}

/// "Tint: Sage", or "Tint: System · Blue" when the system decides.
fn tint_heading(cx: &gpui::App) -> String {
    let tint_name = theme::palette(cx).tint.name();
    match theme::tint_choice(cx) {
        TintChoice::System => format!("Tint: System · {tint_name}"),
        TintChoice::Chosen(_) => format!("Tint: {tint_name}"),
    }
}

/// "System", "Light" and "Dark", side by side.
fn appearance_choices(cx: &mut Context<Onboarding>) -> impl IntoElement {
    let chosen = theme::appearance(cx);
    let palette = *theme::palette(cx);
    let choices = Appearance::ALL.map(|appearance| {
        let selector = format!("onboarding-appearance-{}", appearance.storage_key());
        div()
            .id(("onboarding-appearance", appearance as usize))
            .debug_selector(move || selector)
            .px(px(16.))
            .py(px(4.))
            .rounded(px(6.))
            .cursor(CursorStyle::PointingHand)
            .map(|choice| {
                if appearance == chosen {
                    choice.bg(palette.selected_row)
                } else {
                    choice.hover(|style| style.bg(palette.hover))
                }
            })
            .child(appearance.name())
            .on_click(cx.listener(move |onboarding, _, _, cx| {
                onboarding.select_appearance(appearance, cx);
            }))
    });
    div().flex().gap(px(4.)).children(choices)
}

/// One round swatch for "System" (ringed dot), then one per tint.
fn tint_swatches(cx: &mut Context<Onboarding>) -> impl IntoElement {
    let chosen = theme::tint_choice(cx);
    let palette = *theme::palette(cx);
    let tints = std::iter::once(TintChoice::System).chain(Tint::ALL.map(TintChoice::Chosen));
    let swatches = tints.enumerate().map(|(index, tint_choice)| {
        let tint = match tint_choice {
            TintChoice::System => theme::system_tint(cx),
            TintChoice::Chosen(tint) => tint,
        };
        let colour: Hsla = theme::Palette::new(tint, palette.mode).accent;
        let selector = format!("onboarding-tint-{}", tint_choice.storage_key());
        div()
            .id(("onboarding-tint", index))
            .debug_selector(move || selector)
            .p(px(3.))
            .rounded_full()
            .border_2()
            .border_color(if tint_choice == chosen {
                palette.accent
            } else {
                gpui::transparent_black()
            })
            .cursor(CursorStyle::PointingHand)
            .child(
                div()
                    .size(px(theme::TINT_SWATCH_SIZE))
                    .rounded_full()
                    .map(|swatch| {
                        // "System" is a ring, to tell it from the tint it gives.
                        if tint_choice == TintChoice::System {
                            swatch.border_4().border_color(colour)
                        } else {
                            swatch.bg(colour)
                        }
                    }),
            )
            .on_click(cx.listener(move |onboarding, _, _, cx| {
                onboarding.select_tint(tint_choice, cx);
            }))
    });
    div().flex().flex_wrap().gap(px(4.)).children(swatches)
}

/// A small picture of a page, drawn with the colours of the app.
fn preview(cx: &gpui::App) -> impl IntoElement {
    let palette = *theme::palette(cx);
    let sidebar_row = |name: &'static str, is_open: bool| {
        div()
            .px(px(8.))
            .py(px(2.))
            .rounded(px(5.))
            .when(is_open, |row| row.bg(palette.selected_row))
            .child(name)
    };
    let to_do = |text: &'static str, is_done: bool| {
        let checkbox = div()
            .size(px(12.))
            .rounded(px(3.))
            .border_1()
            .border_color(palette.stroke_strong)
            .when(is_done, |checkbox| {
                checkbox.bg(palette.check).border_color(palette.check)
            });
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(checkbox)
            .child(text)
    };
    div()
        .flex()
        .w(px(400.))
        .h(px(280.))
        .overflow_hidden()
        .rounded(px(10.))
        .border_1()
        .border_color(palette.stroke)
        .bg(palette.page)
        .text_size(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .w(px(120.))
                .p(px(10.))
                .border_r_1()
                .border_color(palette.stroke)
                .bg(palette.app_background)
                .child(sidebar_row("Reading list", true))
                .child(sidebar_row("Garden plan", false))
                .child(sidebar_row("Recipes", false)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(12.))
                .p(px(20.))
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Reading list"),
                )
                .child(to_do("Finish the chapter on joinery", true))
                .child(to_do("Borrow the field guide", false))
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .child("Notes are in")
                        .child(div().text_color(palette.accent).child("Garden plan")),
                )
                .child(
                    div()
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(6.))
                        .bg(palette.cta)
                        .text_color(palette.cta_text)
                        .child("New page"),
                ),
        )
}
