//! The colours of select, multi-select and status options. Each option
//! keeps its own hue whatever the tint; the mode only sets how light its
//! chip and its text are.

use atelier_core::OptionColor;
use gpui::Hsla;

use super::Palette;
use crate::theme;
use crate::theme::appearance::Mode;
use crate::theme::colour::Oklch;

/// How much of the field colour the group of the rows without a value
/// (and of grey options) shows: a faint grey.
const GREY_GROUP_OPACITY: f32 = 0.35;

impl Palette {
    /// The background and text colours of an option's chip.
    pub fn option_colors(&self, color: OptionColor) -> (Hsla, Hsla) {
        let Some((hue, strength)) = option_hue(color) else {
            return self.grey_option_colors(color);
        };
        let (background, text) = match self.mode {
            Mode::Light => (
                Oklch::new(0.93, 0.035 * strength, hue),
                Oklch::new(0.36, 0.07 * strength, hue),
            ),
            Mode::Dark => (
                Oklch::new(0.33, 0.05 * strength, hue),
                Oklch::new(0.88, 0.05 * strength, hue),
            ),
        };
        (background.to_hsla(), text.to_hsla())
    }

    /// The background of a board's group (column) for an option: the
    /// option's hue, much lighter than its chip, so the chips and cards on
    /// it stay distinct. `None` (the rows without a value) gets a grey.
    pub fn option_group_background(&self, color: Option<OptionColor>) -> Hsla {
        let Some((hue, strength)) = color.and_then(option_hue) else {
            return self.field.opacity(GREY_GROUP_OPACITY);
        };
        match self.mode {
            Mode::Light => Oklch::new(0.97, 0.018 * strength, hue),
            Mode::Dark => Oklch::new(0.24, 0.03 * strength, hue),
        }
        .to_hsla()
    }

    /// The colour of a line drawn on a whiteboard: the pen, an arrow, the
    /// outline of a shape, a free text. Strong enough to be read on the
    /// board; "Default" is the text's own colour.
    pub fn board_ink(&self, color: OptionColor) -> Hsla {
        match option_hue(color) {
            None if color == OptionColor::Default => self.text,
            None => self.text_muted,
            Some((hue, strength)) => match self.mode {
                Mode::Light => Oklch::new(0.58, 0.16 * strength, hue),
                Mode::Dark => Oklch::new(0.74, 0.13 * strength, hue),
            }
            .to_hsla(),
        }
    }

    /// The inside of a filled shape on a whiteboard.
    pub fn board_fill(&self, color: OptionColor) -> Hsla {
        if color == OptionColor::Default {
            self.surface
        } else {
            self.option_colors(color).0
        }
    }

    /// A sticky note's paper on a whiteboard: richer than a filled shape, as
    /// a real note stands out from the sheet it is stuck on.
    pub fn board_note(&self, color: OptionColor) -> Hsla {
        let Some((hue, strength)) = option_hue(color) else {
            return self.board_fill(color);
        };
        match self.mode {
            Mode::Light => Oklch::new(0.92, 0.075 * strength, hue),
            Mode::Dark => Oklch::new(0.38, 0.07 * strength, hue),
        }
        .to_hsla()
    }

    /// The highlighter's colour: a bright ink, brighter than the pen's, and
    /// see-through, so what is under it stays readable.
    pub fn board_highlighter(&self, color: OptionColor) -> Hsla {
        let ink = match (option_hue(color), self.mode) {
            (None, _) => return self.board_ink(color).opacity(theme::BOARD_SEE_THROUGH_INK),
            (Some((hue, strength)), Mode::Light) => Oklch::new(0.86, 0.2 * strength, hue).to_hsla(),
            (Some((hue, strength)), Mode::Dark) => Oklch::new(0.72, 0.18 * strength, hue).to_hsla(),
        };
        ink.opacity(theme::BOARD_HIGHLIGHTER_INK)
    }

    /// One layer of a pencil's ink.
    pub fn board_pencil(&self, color: OptionColor) -> Hsla {
        self.board_ink(color).opacity(theme::BOARD_PENCIL_INK)
    }

    /// The background of a whiteboard's section: its colour, light enough
    /// for the dots and the elements to stand out.
    pub fn board_section(&self, color: OptionColor) -> Hsla {
        let group = (color != OptionColor::Default).then_some(color);
        self.option_group_background(group).opacity(0.75)
    }

    /// The two greys: "Default", lighter, and "Gray".
    fn grey_option_colors(&self, color: OptionColor) -> (Hsla, Hsla) {
        let strength = if color == OptionColor::Default {
            0.5
        } else {
            1.
        };
        (self.field.opacity(strength), self.text)
    }
}

/// The hue of a coloured option and how colourful it is (brown is a dull
/// orange), `None` for the greys.
fn option_hue(color: OptionColor) -> Option<(f32, f32)> {
    match color {
        OptionColor::Default | OptionColor::Gray => None,
        OptionColor::Brown => Some((50., 0.6)),
        OptionColor::Orange => Some((60., 1.)),
        OptionColor::Yellow => Some((90., 1.)),
        OptionColor::Green => Some((150., 1.)),
        OptionColor::Blue => Some((240., 1.)),
        OptionColor::Purple => Some((310., 1.)),
        OptionColor::Pink => Some((350., 1.)),
        OptionColor::Red => Some((25., 1.)),
    }
}
