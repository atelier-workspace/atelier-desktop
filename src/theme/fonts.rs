//! Typography: the interface's fonts and the size, line height, weight and
//! spacing of each block type.

use atelier_core::{BlockFont, BlockKind};
use gpui::{FontWeight, Pixels, px};

/// The font of the whole interface and of page text: San Francisco on macOS
/// (the system's font), Inter elsewhere, shipped with the app
/// (see the `fonts` module).
pub const UI_FONT_FAMILY: &str = if cfg!(target_os = "macos") {
    ".SystemUIFont"
} else {
    "Inter"
};

/// The medium weight of the interface font. San Francisco's is 530: asking
/// it for 500 would give its regular weight.
pub const UI_MEDIUM_WEIGHT: FontWeight = if cfg!(target_os = "macos") {
    FontWeight(530.)
} else {
    FontWeight::MEDIUM
};

/// The medium weight of a font family.
pub fn medium_weight(family: &str) -> FontWeight {
    if family == UI_FONT_FAMILY {
        UI_MEDIUM_WEIGHT
    } else {
        FontWeight::MEDIUM
    }
}

/// Serif font a block can be drawn in (the block menu's "Font"), shipped
/// with the app (see `fonts`).
pub const SERIF_FONT_FAMILY: &str = "Lora";

/// The font family of a block's text: fixed-width for code, whatever the
/// block's font, otherwise the block's own. "Mono" uses the code's font,
/// Lilex.
pub fn block_font_family(kind: BlockKind, font: BlockFont) -> &'static str {
    match (kind, font) {
        (BlockKind::Code | BlockKind::Equation, _) => CODE_FONT_FAMILY,
        (_, BlockFont::Serif) => SERIF_FONT_FAMILY,
        (_, BlockFont::Sans) => UI_FONT_FAMILY,
        (_, BlockFont::Mono) => CODE_FONT_FAMILY,
    }
}

/// Fixed-width font of code, shipped with the app (see the `fonts` module).
pub const CODE_FONT_FAMILY: &str = "Lilex Nerd Font Mono";

/// Typography of one block type.
pub struct BlockMetrics {
    /// Text size.
    pub font_size: Pixels,
    /// Height of one line of text, including spacing between lines.
    pub line_height: Pixels,
    /// Boldness of the font.
    pub weight: FontWeight,
    /// Space above the block: headings get more room than body text, which
    /// makes the structure of a page readable at a glance.
    pub space_above: Pixels,
}

/// Typography for each block type. Every type is listed, so a new type can't
/// silently get the wrong size.
pub fn metrics(kind: BlockKind) -> BlockMetrics {
    let (font_size, line_height, weight, space_above) = match kind {
        BlockKind::Title => (40., 48., FontWeight::BOLD, 0.),
        // A toggle heading looks like the heading of its level.
        BlockKind::Heading1 | BlockKind::ToggleHeading1 { .. } => {
            (30., 39., FontWeight::SEMIBOLD, 28.)
        }
        BlockKind::Heading2 | BlockKind::ToggleHeading2 { .. } => {
            (24., 31., FontWeight::SEMIBOLD, 20.)
        }
        BlockKind::Heading3 | BlockKind::ToggleHeading3 { .. } => {
            (20., 26., FontWeight::SEMIBOLD, 14.)
        }
        BlockKind::Heading4 | BlockKind::ToggleHeading4 { .. } => {
            (17., 24., FontWeight::SEMIBOLD, 10.)
        }
        BlockKind::Paragraph
        | BlockKind::Bulleted
        | BlockKind::Numbered
        | BlockKind::Todo { .. }
        | BlockKind::Toggle { .. }
        | BlockKind::Quote
        | BlockKind::Callout
        | BlockKind::Divider
        | BlockKind::Page { .. }
        | BlockKind::DatabaseView { .. }
        | BlockKind::Table
        | BlockKind::Image { .. }
        | BlockKind::LinkedImage { .. }
        | BlockKind::File { .. }
        | BlockKind::Url
        | BlockKind::WhiteboardEmbed { .. } => (16., 24., FontWeight::NORMAL, 3.),
        BlockKind::Code | BlockKind::Equation => (14., 22., FontWeight::NORMAL, 6.),
    };
    BlockMetrics {
        font_size: px(font_size),
        line_height: px(line_height),
        weight,
        space_above: px(space_above),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_medium_weight_follows_the_font_family() {
        assert_eq!(medium_weight(UI_FONT_FAMILY), UI_MEDIUM_WEIGHT);
        assert_eq!(medium_weight(SERIF_FONT_FAMILY), FontWeight::MEDIUM);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn san_franciscos_medium_weight_is_its_own() {
        assert_eq!(UI_FONT_FAMILY, ".SystemUIFont");
        assert_eq!(UI_MEDIUM_WEIGHT, FontWeight(530.));
    }
}
