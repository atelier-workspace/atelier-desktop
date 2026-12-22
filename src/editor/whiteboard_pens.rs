//! What writes on a whiteboard, and how wide its lines are (ADR 0103).
//!
//! - Outside the tablet mode, the pen and the highlighter have one width.
//! - In the tablet mode, each of the four pens has five sizes, and the
//!   eraser too. The pen and the pencil follow the hand: the harder it
//!   presses, the wider the line; a pencil lying flat shades. Without a
//!   pressure (a mouse, a finger, a pen that doesn't say), the speed
//!   stands for it: a quick line is thinner.
//! - The highlighter and the fine liner keep one width.

use atelier_core::{OptionColor, StrokeTool};

use crate::tablet_input::PenTip;
use crate::theme;

/// What the hand writes with. Lines from another device may be drawn with
/// more kinds of ink ([`StrokeTool`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HandTool {
    Pen,
    /// In the tablet mode only.
    Pencil,
    Highlighter,
    /// A line of one width. In the tablet mode only.
    FineLiner,
}

impl From<HandTool> for StrokeTool {
    fn from(tool: HandTool) -> Self {
        match tool {
            HandTool::Pen => Self::Pen,
            HandTool::Pencil => Self::Pencil,
            HandTool::Highlighter => Self::Highlighter,
            HandTool::FineLiner => Self::Monoline,
        }
    }
}

impl HandTool {
    /// The width of its lines outside the tablet mode, in canvas units.
    pub(super) fn usual_width(self) -> f32 {
        match self {
            Self::Highlighter => theme::BOARD_HIGHLIGHTER_WIDTH,
            Self::Pen | Self::Pencil | Self::FineLiner => theme::BOARD_PEN_WIDTH,
        }
    }

    /// Whether the width of its lines follows the hand.
    fn follows_the_hand(self) -> bool {
        matches!(self, Self::Pen | Self::Pencil)
    }

    /// Whether it exists only in the tablet mode.
    pub(super) fn needs_tablet_mode(self) -> bool {
        matches!(self, Self::Pencil | Self::FineLiner)
    }
}

/// How many sizes a pen has.
pub(super) const SIZE_COUNT: usize = 5;

/// The width of the size `size` (0 to 4) between the two ends of `range`:
/// the small sizes are closer to each other than the big ones, as the eye
/// sees them.
fn width_of_size((thinnest, widest): (f32, f32), size: usize) -> f32 {
    let share = size.min(SIZE_COUNT - 1) as f32 / (SIZE_COUNT - 1) as f32;
    thinnest + share * share * (widest - thinnest)
}

/// The colour and the size chosen for a pen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PenChoice {
    pub(super) color: OptionColor,
    /// One of the [`SIZE_COUNT`] sizes.
    pub(super) size: usize,
}

/// The choices of every pen, kept for the session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BoardPens {
    pen: PenChoice,
    pencil: PenChoice,
    highlighter: PenChoice,
    fine_liner: PenChoice,
    /// The size of the eraser in the tablet mode.
    pub(super) eraser_size: usize,
}

impl Default for BoardPens {
    fn default() -> Self {
        let middle_size = SIZE_COUNT / 2;
        let choice = |color| PenChoice {
            color,
            size: middle_size,
        };
        Self {
            pen: choice(OptionColor::Default),
            pencil: choice(OptionColor::Gray),
            highlighter: choice(OptionColor::Yellow),
            fine_liner: choice(OptionColor::Blue),
            eraser_size: middle_size,
        }
    }
}

impl BoardPens {
    pub(super) fn choice(&self, tool: HandTool) -> PenChoice {
        match tool {
            HandTool::Pen => self.pen,
            HandTool::Pencil => self.pencil,
            HandTool::Highlighter => self.highlighter,
            HandTool::FineLiner => self.fine_liner,
        }
    }

    pub(super) fn choice_mut(&mut self, tool: HandTool) -> &mut PenChoice {
        match tool {
            HandTool::Pen => &mut self.pen,
            HandTool::Pencil => &mut self.pencil,
            HandTool::Highlighter => &mut self.highlighter,
            HandTool::FineLiner => &mut self.fine_liner,
        }
    }

    /// The width of the lines of `tool` in the tablet mode, in canvas units.
    pub(super) fn width(&self, tool: HandTool) -> f32 {
        let range = match tool {
            HandTool::Pen | HandTool::Pencil => theme::BOARD_PEN_WIDTHS,
            HandTool::Highlighter => theme::BOARD_HIGHLIGHTER_WIDTHS,
            HandTool::FineLiner => theme::BOARD_FINE_LINER_WIDTHS,
        };
        width_of_size(range, self.choice(tool).size)
    }

    /// How near the eraser erases in the tablet mode, in pixels.
    pub(super) fn eraser_radius(&self) -> f32 {
        width_of_size(theme::BOARD_ERASER_WIDTHS, self.eraser_size) / 2.
    }
}

/// The speed, in pixels per millisecond, from which a line without pressure
/// is the thinnest.
const FULL_SPEED: f32 = 3.;

/// How much of the way to its new width a line goes at each point: the
/// width changes along the line, never at once.
const WIDTH_FOLLOW: f32 = 0.35;

/// The altitude under which a pencil starts to shade, as a share of a
/// quarter turn, and how many times wider its line is lying flat.
const SHADING_BELOW: f32 = 0.6;
const FLAT_PENCIL_GROWTH: f32 = 4.;

/// The width of a line that follows the hand, from point to point.
#[derive(Clone, Copy, Debug)]
pub(super) struct HandWidth {
    tool: HandTool,
    /// The width of the size chosen, for an average press.
    base: f32,
    /// The width at the last point.
    current: Option<f32>,
}

impl HandWidth {
    /// `None` for a tool whose lines have one width.
    pub(super) fn new(tool: HandTool, base: f32) -> Option<Self> {
        tool.follows_the_hand().then_some(Self {
            tool,
            base,
            current: None,
        })
    }

    /// The width at the next point, for a pen held as `tip` and going at
    /// `speed` pixels per millisecond.
    pub(super) fn next(&mut self, tip: PenTip, speed: f32) -> f32 {
        let press = match tip.pressure {
            // An average press, about 0.4, gives the size chosen.
            Some(pressure) => 0.3 + 1.7 * pressure.clamp(0., 1.),
            None => 1.15 - 0.6 * (speed / FULL_SPEED).clamp(0., 1.),
        };
        let shading = match (self.tool, tip.tilt) {
            (HandTool::Pencil, Some(tilt)) => {
                let altitude = f32::from(tilt.altitude) / f32::from(u16::MAX);
                let flatness = ((SHADING_BELOW - altitude) / SHADING_BELOW).clamp(0., 1.);
                1. + flatness * (FLAT_PENCIL_GROWTH - 1.)
            }
            _ => 1.,
        };
        let wanted = self.base * press * shading;
        let width = match self.current {
            Some(current) => current + (wanted - current) * WIDTH_FOLLOW,
            None => wanted,
        };
        self.current = Some(width);
        width
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::PenTilt;

    use super::*;

    fn pressing(pressure: f32) -> PenTip {
        PenTip {
            pressure: Some(pressure),
            tilt: None,
        }
    }

    /// The width a pen of 4 units ends with after many points alike.
    fn settled_width(tool: HandTool, tip: PenTip, speed: f32) -> f32 {
        let mut width = HandWidth::new(tool, 4.).expect("follows the hand");
        (0..40).map(|_| width.next(tip, speed)).last().unwrap()
    }

    #[test]
    fn sizes_grow_from_one_end_of_the_range_to_the_other() {
        let mut pens = BoardPens::default();
        let widths: Vec<f32> = (0..SIZE_COUNT)
            .map(|size| {
                pens.choice_mut(HandTool::Pen).size = size;
                pens.width(HandTool::Pen)
            })
            .collect();
        assert_eq!(widths[0], theme::BOARD_PEN_WIDTHS.0);
        assert_eq!(widths[SIZE_COUNT - 1], theme::BOARD_PEN_WIDTHS.1);
        assert!(widths.is_sorted_by(|thin, wide| thin < wide));
    }

    #[test]
    fn pressing_harder_makes_the_line_wider() {
        let light = settled_width(HandTool::Pen, pressing(0.1), 0.);
        let average = settled_width(HandTool::Pen, pressing(0.41), 0.);
        let hard = settled_width(HandTool::Pen, pressing(1.), 0.);
        assert!(light < average && average < hard);
        assert!((average - 4.).abs() < 0.1, "the size chosen: {average}");
    }

    #[test]
    fn without_pressure_a_quick_line_is_thinner() {
        let slow = settled_width(HandTool::Pen, PenTip::default(), 0.1);
        let quick = settled_width(HandTool::Pen, PenTip::default(), 5.);
        assert!(quick < slow);
        assert!(quick > 1., "still seen");
    }

    #[test]
    fn a_pencil_lying_flat_shades_but_a_pen_does_not() {
        let flat = PenTip {
            pressure: Some(0.4),
            tilt: Some(PenTilt {
                altitude: 6_000,
                azimuth: 0,
            }),
        };
        let upright = pressing(0.4);
        let grown = |tool| settled_width(tool, flat, 0.) / settled_width(tool, upright, 0.);
        assert!(grown(HandTool::Pencil) > 2.);
        assert!((grown(HandTool::Pen) - 1.).abs() < 0.01);
    }

    #[test]
    fn the_width_never_jumps() {
        let mut width = HandWidth::new(HandTool::Pen, 4.).unwrap();
        let before = width.next(pressing(0.1), 0.);
        let after = width.next(pressing(1.), 0.);
        assert!(after - before < 4.);
    }

    #[test]
    fn the_highlighter_and_the_fine_liner_have_one_width() {
        assert!(HandWidth::new(HandTool::Highlighter, 4.).is_none());
        assert!(HandWidth::new(HandTool::FineLiner, 4.).is_none());
    }
}
