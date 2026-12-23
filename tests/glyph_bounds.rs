//! Checks that GPUI draws the letters of the macOS system font whole, with
//! our copy of `font-kit` (ADR 0106): GPUI draws each letter in a small
//! picture of its own, and a picture too small cuts the letter's edges off.
#![cfg(target_os = "macos")]

use gpui::{DevicePixels, FontWeight, PlatformTextSystem, RenderGlyphParams, font, point, px};
use gpui_apple::AppleTextSystem;

/// All the ink of a drawn letter.
fn ink(pixels: &[u8]) -> u64 {
    pixels.iter().map(|&pixel| u64::from(pixel)).sum()
}

#[test]
fn letters_of_the_system_font_are_not_cut_off() {
    let text_system = AppleTextSystem::new();
    let mut cut_off = Vec::new();
    for weight in [FontWeight::NORMAL, FontWeight::SEMIBOLD, FontWeight::BOLD] {
        let mut system_font = font(".SystemUIFont");
        system_font.weight = weight;
        let font_id = text_system.font_id(&system_font).unwrap();
        for size in [12., 16., 20., 24., 30., 40., 96.] {
            for letter in ":0é9gWf".chars() {
                let letter_params = RenderGlyphParams {
                    font_id,
                    glyph_id: text_system.glyph_for_char(font_id, letter).unwrap(),
                    font_size: px(size),
                    subpixel_variant: point(0, 0),
                    scale_factor: 2.,
                    is_emoji: false,
                    subpixel_rendering: false,
                    dilation: 0,
                };
                let bounds = text_system.glyph_raster_bounds(&letter_params).unwrap();
                let (_, drawn) = text_system.rasterize_glyph(&letter_params, bounds).unwrap();
                // The same letter with plenty of room around it.
                let roomy = bounds.dilate(DevicePixels(20));
                let (_, whole) = text_system.rasterize_glyph(&letter_params, roomy).unwrap();
                if ink(&drawn) != ink(&whole) {
                    cut_off.push(format!("{letter} at {size}, weight {}", weight.0));
                }
            }
        }
    }
    assert!(cut_off.is_empty(), "cut off: {cut_off:#?}");
}
