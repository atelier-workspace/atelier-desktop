//! The look of the app's background and of the Paper (ADR 0015, ADR
//! 0044): a dotted, lightly textured sheet, and a frosted panel with a fine
//! grain, used by the floating sidebar and by menus. Its colours are tokens
//! of the palette; how it is drawn is in `theme::paper`.
//!
//! GPUI can't blur what is drawn under an element, so the sidebar recreates
//! it: each line of text under the panel is drawn again as a soft Gaussian
//! smudge, then covered by a tint, a light sheen and a fine grain. Once
//! blurred, text can't be read anyway, so the eye takes it for the real
//! thing. The grain is one seamless tile shipped with the app.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{Arc, LazyLock},
};

use gpui::{
    App, Bounds, BoxShadow, Corners, Hsla, Image, ImageFormat, IntoElement, Pixels, Point,
    RenderImage, Style, TextLayout, Window, canvas, div, fill, linear_color_stop, linear_gradient,
    point, prelude::*, px, size,
};

use super::BlockLayouts;
use super::emoji_colors::emoji_color;
use crate::theme;

/// How far from its smudge the shape casting it sits: only the shadow shows.
const SMUDGE_CASTER_OFFSET: f32 = 6000.;

/// The patches of the links to sub-pages drawn in this frame, by block. These
/// links have no text layout of their own to read back.
pub(super) type PageLinkSmudges = Rc<RefCell<HashMap<usize, [PageSmudge; 2]>>>;

static GRAIN_TILE: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../assets/textures/paper-grain.png").to_vec(),
    ))
});

/// The sheet behind the page: dots, then grain. The dots cover the whole
/// window, edge to edge, on the grid the panels line up on; those under the
/// page are skipped.
pub(super) fn app_background(page_left: f32, page_top: f32) -> impl IntoElement {
    let dots = canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let dot_colour = theme::palette(cx).dot;
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            let mut dot_y = theme::DOT_ORIGIN;
            while dot_y <= height {
                let mut dot_x = theme::DOT_ORIGIN;
                while dot_x <= width {
                    if is_background_dot_seen(dot_x, dot_y, page_left, page_top) {
                        paint_background_dot(
                            bounds.origin + point(px(dot_x), px(dot_y)),
                            dot_colour,
                            window,
                        );
                    }
                    dot_x += theme::DOT_PITCH;
                }
                dot_y += theme::DOT_PITCH;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(dots)
        .child(paper_grain(PaperCorners::Square, theme::BACKGROUND_GRAIN))
}

/// The sheet with no page on it: dots and grain over the whole window.
pub(crate) fn full_background() -> impl IntoElement {
    app_background(f32::INFINITY, 0.)
}

/// Whether a dot shows: left of the page, or above it when the tab bar has
/// pushed it down. The page's rounded corners show the dots under them.
fn is_background_dot_seen(x: f32, y: f32, page_left: f32, page_top: f32) -> bool {
    x <= page_left + theme::PAGE_CORNER_RADIUS
        || (page_top > theme::PAGE_INSET && y <= page_top + theme::PAGE_CORNER_RADIUS)
}

/// Paints one dot of the app's background (or of a whiteboard) centred on
/// `centre`, in `colour` (the palette's `dot`, or fainter).
pub(super) fn paint_background_dot(centre: Point<Pixels>, colour: Hsla, window: &mut Window) {
    let radius = px(theme::BACKGROUND_DOT_DIAMETER / 2.);
    window.paint_quad(fill(dot_bounds(centre, window.scale_factor()), colour).corner_radii(radius));
}

/// Where a dot centred on `centre` is drawn, on a screen with
/// `scale_factor` device pixels per pixel. GPUI rounds each edge of a shape
/// to the nearest device pixel on its own, so a dot at an uneven place would
/// come out one device pixel wider or taller than its neighbours (a whiteboard
/// puts dots anywhere). Here the size is a whole number of device pixels and
/// the corner sits on a device pixel: every dot gets the same size, at most
/// half a device pixel from its place.
fn dot_bounds(centre: Point<Pixels>, scale_factor: f32) -> Bounds<Pixels> {
    let device_diameter = (theme::BACKGROUND_DOT_DIAMETER * scale_factor)
        .round()
        .max(1.);
    let device_left = (f32::from(centre.x) * scale_factor - device_diameter / 2.).round();
    let device_top = (f32::from(centre.y) * scale_factor - device_diameter / 2.).round();
    let diameter = px(device_diameter / scale_factor);
    Bounds::new(
        point(
            px(device_left / scale_factor),
            px(device_top / scale_factor),
        ),
        size(diameter, diameter),
    )
}

/// How a scrolling area fades at its edges, so that its content seems to
/// pass under what borders it.
#[derive(Clone, Copy, Debug)]
pub(super) struct ScrollFade {
    /// The color of the surface around the area.
    pub(super) color: Hsla,
    /// How far the fade reaches past the area's left and right.
    pub(super) side_reach: f32,
    /// How far it dies out past the top and bottom edges, over what's
    /// behind the gap there.
    pub(super) outer_reach: f32,
}

/// The fades of a scrolling area, over its content. `hidden_distances` gives
/// how many pixels are hidden above and below; it is read while painting, so
/// after this frame's layout. Each edge only fades when something is hidden
/// past it.
pub(super) fn scroll_fades(
    fade: ScrollFade,
    hidden_distances: impl Fn() -> (Pixels, Pixels) + 'static,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let (hidden_above, hidden_below) = hidden_distances();
            let left = bounds.left() - px(fade.side_reach);
            let width = bounds.size.width + px(2. * fade.side_reach);
            paint_edge_fade(
                left,
                width,
                f32::from(bounds.top()),
                1.,
                fade_strength(hidden_above),
                fade,
                window,
            );
            paint_edge_fade(
                left,
                width,
                f32::from(bounds.bottom()),
                -1.,
                fade_strength(hidden_below),
                fade,
                window,
            );
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// How strong an edge's fade is: it grows over the first pixels scrolled.
fn fade_strength(hidden_distance: Pixels) -> f32 {
    (f32::from(hidden_distance) / theme::SCROLL_FADE_RAMP).clamp(0., 1.)
}

/// How opaque a fade is at `share` of the way from its edge (0) into the
/// content (1).
fn fade_opacity(share: f32) -> f32 {
    let amount = 1. - share.clamp(0., 1.);
    amount * amount * (3. - 2. * amount)
}

/// Paints the fade of one edge. `inward` is 1 when the content lies below
/// `edge_y`, -1 when it lies above. GPUI's gradients have two stops, so the
/// soft curve is drawn in thin bands.
fn paint_edge_fade(
    left: Pixels,
    width: Pixels,
    edge_y: f32,
    inward: f32,
    strength: f32,
    fade: ScrollFade,
    window: &mut Window,
) {
    if strength <= 0. {
        return;
    }
    let mut paint_band = |from_y: f32, from_opacity: f32, to_y: f32, to_opacity: f32| {
        let (top, top_opacity, bottom, bottom_opacity) = if from_y < to_y {
            (from_y, from_opacity, to_y, to_opacity)
        } else {
            (to_y, to_opacity, from_y, from_opacity)
        };
        let band = Bounds::new(point(left, px(top)), size(width, px(bottom - top)));
        window.paint_quad(fill(
            band,
            linear_gradient(
                180.,
                linear_color_stop(fade.color.opacity(top_opacity * strength), 0.),
                linear_color_stop(fade.color.opacity(bottom_opacity * strength), 1.),
            ),
        ));
    };
    let band_height = theme::SCROLL_FADE_HEIGHT / theme::SCROLL_FADE_BANDS as f32;
    for band_index in 0..theme::SCROLL_FADE_BANDS {
        let near = band_index as f32 / theme::SCROLL_FADE_BANDS as f32;
        let far = (band_index + 1) as f32 / theme::SCROLL_FADE_BANDS as f32;
        let near_y = edge_y + inward * band_index as f32 * band_height;
        paint_band(
            near_y,
            fade_opacity(near),
            near_y + inward * band_height,
            fade_opacity(far),
        );
    }
    if fade.outer_reach > 0. {
        paint_band(edge_y, 1., edge_y - inward * fade.outer_reach, 0.);
    }
}

/// One soft patch of the page, as seen through the floating sidebar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PageSmudge {
    bounds: Bounds<Pixels>,
    ink: SmudgeInk,
}

/// What a patch of the page stands for, which sets its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SmudgeInk {
    /// Some words, in the text's colour.
    Text,
    /// A page's icon that is a symbol, not an emoji, in the muted colour.
    Symbol,
    /// An emoji, in its main colour.
    Emoji(Hsla),
}

impl SmudgeInk {
    /// Whether the patch is a page's icon or an emoji, which also glow over
    /// the Paper's tint.
    fn is_icon(self) -> bool {
        matches!(self, Self::Symbol | Self::Emoji(_))
    }

    /// The patch's colour under the Paper's tint.
    fn colour(self, palette: &theme::Palette) -> Hsla {
        match self {
            Self::Text => palette.text.opacity(theme::PAPER_TEXT_GHOST),
            Self::Symbol => palette.text_muted.opacity(theme::PAPER_EMOJI_GHOST),
            Self::Emoji(colour) => colour.opacity(theme::PAPER_EMOJI_GHOST),
        }
    }
}

impl PageSmudge {
    /// Where this patch ends on the right.
    pub(super) fn right(&self) -> Pixels {
        self.bounds.right()
    }
}

/// What a glyph is, for the patches of its line.
#[derive(Clone, Copy, Debug, PartialEq)]
enum GlyphKind {
    Text,
    Space,
    Emoji(char),
}

/// A glyph of a visual line, `x` measured from the start of that line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LineGlyph {
    x: f32,
    kind: GlyphKind,
}

/// A stretch of a line drawn as one patch: words, or a single emoji.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LineStretch {
    start: f32,
    end: f32,
    emoji: Option<char>,
}

/// The shape of a paper panel. GPUI clips to rectangles, so what is drawn
/// inside a rounded panel must be rounded at its corners by hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PaperCorners {
    /// Every corner rounded by this radius (the floating sidebar): smudges
    /// also fade out near the top and bottom.
    Rounded(f32),
    /// Square corners.
    Square,
}

impl PaperCorners {
    /// The radii for a `part` of `panel`: a corner of the part is rounded
    /// when it is one of the panel's rounded corners.
    fn radii_within(self, panel: Bounds<Pixels>, part: Bounds<Pixels>) -> Corners<Pixels> {
        let radius = match self {
            PaperCorners::Rounded(radius) => radius,
            PaperCorners::Square => 0.,
        };
        let at_top = part.top() <= panel.top();
        let at_bottom = part.bottom() >= panel.bottom();
        let at_left = part.left() <= panel.left();
        let at_right = part.right() >= panel.right();
        let radius_when = |is_corner: bool| px(if is_corner { radius } else { 0. });
        Corners {
            top_left: radius_when(at_top && at_left),
            top_right: radius_when(at_top && at_right),
            bottom_right: radius_when(at_bottom && at_right),
            bottom_left: radius_when(at_bottom && at_left),
        }
    }
}

/// Where something was drawn on screen in this frame, filled while it is
/// painted, read by what is painted after it.
pub(super) type ScreenBounds = Rc<Cell<Option<Bounds<Pixels>>>>;

/// Where the open page's cover is on screen in this frame, for the paper
/// over it.
#[derive(Clone)]
pub(super) struct CoverOnScreen {
    /// A tiny copy of the image, which the paper stretches into a blur.
    pub(super) blurred_image: Arc<Image>,
    /// The whole image, most of which may be outside the cover's frame.
    pub(super) image_bounds: ScreenBounds,
    /// The cover's frame: the band of the image that shows.
    pub(super) frame_bounds: ScreenBounds,
    /// The page's scrolling area: the cover is cut where it scrolls away.
    pub(super) page_viewport: Bounds<Pixels>,
}

/// The page's cover as seen through the paper: its tiny copy stretched
/// over the whole image's place, which GPUI's smooth scaling turns into a
/// blur, but only drawn where the cover really shows (its frame, inside the
/// page) and under the panel, rounded at the panel's corners. Its top and
/// bottom edges melt into the paper over `PAPER_BLUR`, like the text's
/// smudges, instead of stopping sharply.
pub(super) fn blurred_cover(cover: CoverOnScreen, corners: PaperCorners) -> impl IntoElement {
    let CoverOnScreen {
        blurred_image,
        image_bounds,
        frame_bounds,
        page_viewport,
    } = cover;
    canvas(
        move |_, window, cx| blurred_image.use_render_image(window, cx),
        move |panel, render_image, window, cx| {
            let (Some(render_image), Some(image_bounds), Some(frame_bounds)) =
                (render_image, image_bounds.get(), frame_bounds.get())
            else {
                return;
            };
            // A blur spreads an edge on both sides: the image reaches half
            // the blur past the cover's frame, and melts into the paper
            // across the frame's edge, so the cover keeps its true size.
            let blur = px(theme::PAPER_BLUR);
            let reach = blur / 2.;
            let spread_frame = Bounds::new(
                point(frame_bounds.left(), frame_bounds.top() - reach),
                size(frame_bounds.size.width, frame_bounds.size.height + blur),
            );
            // A wide image is no taller than its frame: stretch it just
            // enough to reach past the frame too (it is a blur anyway).
            let painted_top = image_bounds.top().min(spread_frame.top());
            let painted_bottom = image_bounds.bottom().max(spread_frame.bottom());
            let painted_image = Bounds::new(
                point(image_bounds.left(), painted_top),
                size(image_bounds.size.width, painted_bottom - painted_top),
            );
            let shown = spread_frame.intersect(&page_viewport);
            let visible = panel.intersect(&painted_image).intersect(&shown);
            if visible.size.width <= px(0.) || visible.size.height <= px(0.) {
                return;
            }
            let radii = corners.radii_within(panel, visible);
            // An image that can't be uploaded only leaves the tint.
            let _ = window.paint_image(visible, painted_image, radii, render_image, 0, false);
            let paper = theme::palette(cx).page;
            let melt = |top: Pixels, top_opacity: f32, bottom_opacity: f32, window: &mut Window| {
                let band = Bounds::new(point(visible.left(), top), size(visible.size.width, blur))
                    .intersect(&visible);
                window.paint_quad(fill(
                    band,
                    linear_gradient(
                        180.,
                        linear_color_stop(paper.opacity(top_opacity), 0.),
                        linear_color_stop(paper.opacity(bottom_opacity), 1.),
                    ),
                ));
            };
            if visible.top() <= shown.top() {
                melt(shown.top(), 1., 0., window);
            }
            if visible.bottom() >= shown.bottom() {
                melt(shown.bottom() - blur, 0., 1., window);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The page's content as seen through the paper: one soft patch per stretch
/// of text and per emoji. Painted after the page, so it uses this frame's
/// layouts and follows scrolling exactly.
pub(super) fn blurred_page_content(
    block_layouts: BlockLayouts,
    page_links: PageLinkSmudges,
    corners: PaperCorners,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |panel, _, window, cx| {
            for smudge in visible_smudges(&block_layouts, &page_links, panel) {
                let colour = smudge.ink.colour(theme::palette(cx));
                paint_smudge(smudge.bounds, colour, panel, corners, window, cx);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The emoji again, faintly, over the sidebar's tint: under it alone, their
/// colors would look washed out.
pub(super) fn emoji_glow(
    block_layouts: BlockLayouts,
    page_links: PageLinkSmudges,
    corners: PaperCorners,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |panel, _, window, cx| {
            for smudge in visible_smudges(&block_layouts, &page_links, panel) {
                if smudge.ink.is_icon() {
                    let glow = smudge
                        .ink
                        .colour(theme::palette(cx))
                        .opacity(theme::PAPER_EMOJI_GLOW);
                    paint_smudge(smudge.bounds, glow, panel, corners, window, cx);
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Every patch of the page close enough to `panel` to show in it.
fn visible_smudges(
    block_layouts: &BlockLayouts,
    page_links: &PageLinkSmudges,
    panel: Bounds<Pixels>,
) -> Vec<PageSmudge> {
    let visible = panel.dilate(px(3. * theme::PAPER_BLUR));
    let mut smudges: Vec<PageSmudge> = block_layouts
        .borrow()
        .iter()
        .flatten()
        .flat_map(text_layout_smudges)
        .collect();
    smudges.extend(page_links.borrow().values().flatten().copied());
    smudges.retain(|smudge| smudge.bounds.intersects(&visible));
    smudges
}

/// The patches of a link to a sub-page: its icon and its title.
pub(super) fn page_link_smudges(title_bounds: Bounds<Pixels>, icon: &str) -> [PageSmudge; 2] {
    let line_height = f32::from(title_bounds.size.height);
    let emoji_size = line_height * theme::PAPER_EMOJI_SMUDGE_SHARE;
    let emoji_left = f32::from(title_bounds.origin.x) - theme::MARKER_WIDTH
        + (theme::MARKER_WIDTH - emoji_size) / 2.;
    let emoji_top = f32::from(title_bounds.origin.y) + (line_height - emoji_size) / 2.;
    let icon_ink = icon.chars().next().map_or(SmudgeInk::Symbol, |emoji| {
        SmudgeInk::Emoji(emoji_color(emoji))
    });
    [
        PageSmudge {
            bounds: Bounds::new(
                point(px(emoji_left), px(emoji_top)),
                size(px(emoji_size), px(emoji_size)),
            ),
            ink: icon_ink,
        },
        text_smudge(
            title_bounds.origin,
            title_bounds.size.width,
            title_bounds.size.height,
        ),
    ]
}

/// The patches of every visual line of a block, wrapped lines included.
fn text_layout_smudges(layout: &TextLayout) -> Vec<PageSmudge> {
    let origin = layout.bounds().origin;
    let line_height = layout.line_height();
    let text = layout.text();
    let mut line_top = origin.y;
    let mut smudges = Vec::new();
    for (wrapped_line, line_text) in layout.line_layouts().iter().zip(text.split('\n')) {
        let shaped_line = &wrapped_line.unwrapped_layout;
        let mut edges = vec![px(0.)];
        edges.extend(wrapped_line.wrap_boundaries.iter().map(|boundary| {
            shaped_line.runs[boundary.run_ix].glyphs[boundary.glyph_ix]
                .position
                .x
        }));
        edges.push(shaped_line.width);
        for edge_pair in edges.windows(2) {
            let (line_start, line_end) = (edge_pair[0], edge_pair[1]);
            let glyphs: Vec<LineGlyph> = shaped_line
                .runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .filter(|glyph| glyph.position.x >= line_start && glyph.position.x < line_end)
                .map(|glyph| LineGlyph {
                    x: f32::from(glyph.position.x - line_start),
                    kind: glyph_kind(line_text, glyph.index, glyph.is_emoji),
                })
                .collect();
            for stretch in line_stretches(&glyphs, f32::from(line_end - line_start)) {
                let stretch_origin = point(origin.x + px(stretch.start), line_top);
                let stretch_width = px(stretch.end - stretch.start);
                smudges.push(match stretch.emoji {
                    Some(emoji) => emoji_smudge(stretch_origin, stretch_width, line_height, emoji),
                    None => text_smudge(stretch_origin, stretch_width, line_height),
                });
            }
            line_top += line_height;
        }
    }
    smudges
}

fn glyph_kind(line_text: &str, byte_index: usize, is_emoji: bool) -> GlyphKind {
    let character = line_text
        .get(byte_index..)
        .and_then(|rest| rest.chars().next());
    match character {
        Some(emoji) if is_emoji => GlyphKind::Emoji(emoji),
        Some(space) if space.is_whitespace() => GlyphKind::Space,
        _ => GlyphKind::Text,
    }
}

/// Cuts a line into patches: words joined across their spaces, and each
/// emoji on its own. Spaces at either end of a patch aren't part of it.
fn line_stretches(glyphs: &[LineGlyph], line_width: f32) -> Vec<LineStretch> {
    let mut stretches = Vec::new();
    let mut words: Option<(f32, f32)> = None;
    for (glyph_index, glyph) in glyphs.iter().enumerate() {
        let glyph_end = glyphs
            .get(glyph_index + 1)
            .map_or(line_width, |next_glyph| next_glyph.x);
        match glyph.kind {
            GlyphKind::Text => {
                let start = words.map_or(glyph.x, |(start, _)| start);
                words = Some((start, glyph_end));
            }
            GlyphKind::Space => {}
            GlyphKind::Emoji(emoji) => {
                if let Some((start, end)) = words.take() {
                    stretches.push(LineStretch {
                        start,
                        end,
                        emoji: None,
                    });
                }
                stretches.push(LineStretch {
                    start: glyph.x,
                    end: glyph_end,
                    emoji: Some(emoji),
                });
            }
        }
    }
    if let Some((start, end)) = words {
        stretches.push(LineStretch {
            start,
            end,
            emoji: None,
        });
    }
    stretches
}

/// The patch of some words: lower than the line, since letters don't fill it.
fn text_smudge(origin: Point<Pixels>, width: Pixels, line_height: Pixels) -> PageSmudge {
    let height = line_height * theme::PAPER_SMUDGE_HEIGHT_SHARE;
    PageSmudge {
        bounds: Bounds::new(
            point(origin.x, origin.y + (line_height - height) / 2.),
            size(width, height),
        ),
        ink: SmudgeInk::Text,
    }
}

/// The patch of an emoji, in its main color.
fn emoji_smudge(
    origin: Point<Pixels>,
    width: Pixels,
    line_height: Pixels,
    emoji: char,
) -> PageSmudge {
    let emoji_size = line_height * theme::PAPER_EMOJI_SMUDGE_SHARE;
    PageSmudge {
        bounds: Bounds::new(
            point(
                origin.x + (width - emoji_size) / 2.,
                origin.y + (line_height - emoji_size) / 2.,
            ),
            size(emoji_size, emoji_size),
        ),
        ink: SmudgeInk::Emoji(emoji_color(emoji)),
    }
}

/// How visible a smudge is at `distance` from the panel's top or bottom.
fn smudge_edge_fade(distance: f32, corners: PaperCorners) -> f32 {
    let PaperCorners::Rounded(corner_radius) = corners else {
        return 1.;
    };
    let amount = ((distance - corner_radius) / theme::PAPER_SMUDGE_EDGE_FADE).clamp(0., 1.);
    amount * amount * (3. - 2. * amount)
}

/// Draws one patch as a Gaussian smudge. GPUI's only blur is the box shadow:
/// the shape casting it sits far away, so that only its shadow lands here.
fn paint_smudge(
    smudge_bounds: Bounds<Pixels>,
    colour: Hsla,
    panel: Bounds<Pixels>,
    corners: PaperCorners,
    window: &mut Window,
    cx: &mut App,
) {
    let center = f32::from(smudge_bounds.origin.y + smudge_bounds.size.height / 2.);
    let distance_to_edge = (center - f32::from(panel.origin.y))
        .min(f32::from(panel.origin.y + panel.size.height) - center);
    let edge_fade = smudge_edge_fade(distance_to_edge, corners);
    if edge_fade <= 0. {
        return;
    }
    let caster = Bounds::new(
        point(
            smudge_bounds.origin.x - px(SMUDGE_CASTER_OFFSET),
            smudge_bounds.origin.y,
        ),
        smudge_bounds.size,
    );
    let style = Style {
        box_shadow: vec![BoxShadow {
            color: colour.opacity(edge_fade),
            offset: point(px(SMUDGE_CASTER_OFFSET), px(0.)),
            blur_radius: px(theme::PAPER_BLUR),
            spread_radius: px(0.),
            inset: false,
        }],
        ..Style::default()
    };
    style.paint(caster, window, cx, |_, _| {});
}

/// The light falling on the top left of the Paper, filling its parent: a
/// diagonal from `sheen` to nothing.
pub(super) fn paper_sheen(corner_radius: f32, sheen: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .size_full()
        .rounded(px(corner_radius))
        .bg(linear_gradient(
            160.,
            linear_color_stop(sheen, 0.),
            linear_color_stop(sheen.opacity(0.), theme::PAPER_SHEEN_REACH),
        ))
}

/// The Paper's outline, filling its parent: the 1 px stroke every part
/// has, and a 1 px highlight inside the top edge.
pub(super) fn paper_edge(corner_radius: f32, palette: &theme::Palette) -> impl IntoElement {
    div()
        .absolute()
        .size_full()
        .rounded(px(corner_radius))
        .border_1()
        .border_color(palette.stroke)
        .shadow(vec![palette.paper_highlight()])
}

/// A layer of grain filling its parent, at `strength` (0 to 1), with the
/// parent's `corners`.
pub(super) fn paper_grain(corners: PaperCorners, strength: f32) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .opacity(strength)
        .child(
            canvas(
                |_, window, cx| GRAIN_TILE.clone().use_render_image(window, cx),
                move |bounds, tile, window, _| {
                    if let Some(tile) = tile {
                        paint_grain_tiles(bounds, corners, &tile, window);
                    }
                },
            )
            .size_full(),
        )
}

/// Repeats the tile over `bounds`. Only the tiles at a corner are rounded,
/// or the grain would show its grid.
fn paint_grain_tiles(
    bounds: Bounds<Pixels>,
    corners: PaperCorners,
    tile: &Arc<RenderImage>,
    window: &mut Window,
) {
    let column_count =
        (f32::from(bounds.size.width) / theme::PAPER_GRAIN_TILE_SIZE).ceil() as usize;
    let row_count = (f32::from(bounds.size.height) / theme::PAPER_GRAIN_TILE_SIZE).ceil() as usize;
    for row in 0..row_count {
        for column in 0..column_count {
            let origin = bounds.origin
                + point(
                    px(column as f32 * theme::PAPER_GRAIN_TILE_SIZE),
                    px(row as f32 * theme::PAPER_GRAIN_TILE_SIZE),
                );
            let tile_bounds = Bounds::new(
                origin,
                size(
                    px(theme::PAPER_GRAIN_TILE_SIZE),
                    px(theme::PAPER_GRAIN_TILE_SIZE),
                ),
            );
            let corners = corners.radii_within(bounds, bounds.intersect(&tile_bounds));
            // A texture that can't be uploaded only loses its grain.
            let _ = window.paint_image(
                bounds.intersect(&tile_bounds),
                tile_bounds,
                corners,
                tile.clone(),
                0,
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_show_above_a_page_the_tab_bar_pushed_down() {
        let above_the_page = |page_top| is_background_dot_seen(600., 27., 252., page_top);
        assert!(above_the_page(theme::TAB_BAR_HEIGHT));
        assert!(!above_the_page(theme::PAGE_INSET));
        assert!(is_background_dot_seen(9., 600., 252., theme::PAGE_INSET));
    }
    use atelier_core::{Block, BlockKind, Caret, Workspace};
    use gpui::TestAppContext;

    use crate::editor::test_support::{open_editor, open_editor_on};

    /// The edges of `bounds` in device pixels, as GPUI rounds them.
    fn device_edges(bounds: Bounds<Pixels>, scale_factor: f32) -> [f32; 4] {
        [
            f32::from(bounds.left()),
            f32::from(bounds.top()),
            f32::from(bounds.right()),
            f32::from(bounds.bottom()),
        ]
        .map(|edge| edge * scale_factor)
    }

    #[test]
    fn every_dot_gets_the_same_size_wherever_it_is() {
        for scale_factor in [1., 2., 3.] {
            let expected = (theme::BACKGROUND_DOT_DIAMETER * scale_factor).round();
            for step in 0..400 {
                // Uneven places, like those of a zoomed whiteboard.
                let centre = point(
                    px(17.3 + step as f32 * 1.137),
                    px(40. - step as f32 * 0.713),
                );
                let [left, top, right, bottom] =
                    device_edges(dot_bounds(centre, scale_factor), scale_factor);
                for edge in [left, top, right, bottom] {
                    assert!(
                        (edge - edge.round()).abs() < 1e-3,
                        "edge {edge} off the device pixels at {centre:?}"
                    );
                }
                assert_eq!((right - left).round(), expected);
                assert_eq!((bottom - top).round(), expected);
            }
        }
    }

    #[test]
    fn a_dot_stays_within_half_a_device_pixel_of_its_place() {
        for scale_factor in [1., 2.] {
            for step in 0..400 {
                let centre = point(px(step as f32 * 0.37), px(5. + step as f32 * 0.91));
                let bounds = dot_bounds(centre, scale_factor);
                let offset = bounds.center() - centre;
                assert!(f32::from(offset.x).abs() * scale_factor <= 0.5 + 1e-3);
                assert!(f32::from(offset.y).abs() * scale_factor <= 0.5 + 1e-3);
            }
        }
    }

    #[test]
    fn the_page_background_dots_keep_their_retina_size() {
        let bounds = dot_bounds(point(px(36.), px(18.)), 2.);
        assert_eq!(bounds.size.width, px(2.));
        assert_eq!(bounds.origin, point(px(35.), px(17.)));
    }

    #[test]
    fn an_edge_only_fades_when_something_is_hidden_past_it() {
        assert_eq!(fade_strength(px(0.)), 0.);
        assert!(fade_strength(px(6.)) > 0.);
        assert!(fade_strength(px(6.)) < 1.);
        assert_eq!(fade_strength(px(theme::SCROLL_FADE_RAMP)), 1.);
        assert_eq!(fade_strength(px(4000.)), 1.);
    }

    #[test]
    fn a_fade_is_opaque_at_its_edge_and_gone_inside() {
        assert_eq!(fade_opacity(0.), 1.);
        assert_eq!(fade_opacity(1.), 0.);
        assert!(fade_opacity(0.25) > fade_opacity(0.75));
    }

    #[test]
    fn smudges_fade_out_toward_the_panels_corners() {
        let rounded = PaperCorners::Rounded(theme::FLOATING_SIDEBAR_RADIUS);
        assert_eq!(
            smudge_edge_fade(theme::FLOATING_SIDEBAR_RADIUS, rounded),
            0.
        );
        assert_eq!(
            smudge_edge_fade(
                theme::FLOATING_SIDEBAR_RADIUS + theme::PAPER_SMUDGE_EDGE_FADE,
                rounded
            ),
            1.
        );
        assert!(smudge_edge_fade(20., rounded) < smudge_edge_fade(30., rounded));
        assert_eq!(
            smudge_edge_fade(0., PaperCorners::Square),
            1.,
            "square panels clip"
        );
    }

    #[test]
    fn only_the_panels_own_rounded_corners_are_rounded() {
        let panel = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(40.)));
        let whole = PaperCorners::Rounded(12.).radii_within(panel, panel);
        assert_eq!((whole.top_left, whole.bottom_right), (px(12.), px(12.)));
        let lower_half = Bounds::new(point(px(0.), px(20.)), size(px(100.), px(20.)));
        let lower = PaperCorners::Rounded(8.).radii_within(panel, lower_half);
        assert_eq!((lower.top_left, lower.bottom_left), (px(0.), px(8.)));
        assert_eq!(
            PaperCorners::Square.radii_within(panel, panel).top_left,
            px(0.)
        );
    }

    #[gpui::test]
    fn written_text_gets_a_patch_and_an_empty_block_none(cx: &mut TestAppContext) {
        const PAGE: &[(BlockKind, &str, usize)] = &[
            (BlockKind::Title, "T", 0),
            (BlockKind::Paragraph, "some text", 0),
            (BlockKind::Paragraph, "", 0),
        ];
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.read_with(cx, |editor, _| {
            let written = text_layout_smudges(&editor.block_layout(1).unwrap());
            assert_eq!(written.len(), 1);
            assert!(written[0].bounds.size.width > px(0.));
            assert!(text_layout_smudges(&editor.block_layout(2).unwrap()).is_empty());
        });
    }

    fn glyph(x: f32, kind: GlyphKind) -> LineGlyph {
        LineGlyph { x, kind }
    }

    #[test]
    fn an_emoji_gets_its_own_patch_between_the_words() {
        let glyphs = [
            glyph(0., GlyphKind::Text),
            glyph(10., GlyphKind::Space),
            glyph(14., GlyphKind::Emoji('🔥')),
            glyph(34., GlyphKind::Space),
            glyph(38., GlyphKind::Text),
        ];
        assert_eq!(
            line_stretches(&glyphs, 48.),
            [
                LineStretch {
                    start: 0.,
                    end: 10.,
                    emoji: None
                },
                LineStretch {
                    start: 14.,
                    end: 34.,
                    emoji: Some('🔥')
                },
                LineStretch {
                    start: 38.,
                    end: 48.,
                    emoji: None
                },
            ]
        );
    }

    #[test]
    fn words_stay_one_patch_across_their_spaces() {
        let glyphs = [
            glyph(0., GlyphKind::Text),
            glyph(10., GlyphKind::Space),
            glyph(14., GlyphKind::Text),
            glyph(24., GlyphKind::Space),
        ];
        assert_eq!(
            line_stretches(&glyphs, 28.),
            [LineStretch {
                start: 0.,
                end: 24.,
                emoji: None
            }]
        );
    }

    #[gpui::test]
    fn a_page_links_patch_sits_on_its_title(cx: &mut TestAppContext) {
        let mut workspace = Workspace::new();
        let page = workspace.create_page("T");
        workspace.edit_page(page, |edited| {
            edited.blocks = vec![
                Block::new(BlockKind::Title, "T"),
                Block::new(BlockKind::Paragraph, ""),
            ];
        });
        workspace.create_sub_page(page, 1, "Sub-page").unwrap();
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(0, 0));
        let title = cx.debug_bounds("page-link-title-1").unwrap();
        let patch = editor.read_with(cx, |editor, _| {
            editor.pane.page_link_smudges.borrow()[&1][1]
        });
        let title_center = title.origin.y + title.size.height / 2.;
        let patch_center = patch.bounds.origin.y + patch.bounds.size.height / 2.;
        assert!(
            (patch_center - title_center).abs() < px(1.),
            "patch at {patch_center:?}, title at {title_center:?}"
        );
        assert_eq!(patch.bounds.origin.x, title.origin.x);
    }

    #[test]
    fn a_page_link_has_a_colored_icon_left_of_its_title() {
        let title = Bounds::new(point(px(100.), px(40.)), size(px(80.), px(24.)));
        let [icon, title_smudge] = page_link_smudges(title, "🔥");
        assert!(icon.bounds.origin.x < title.origin.x);
        assert_eq!(icon.ink, SmudgeInk::Emoji(emoji_color('🔥')));
        assert_eq!(title_smudge.bounds.size.width, title.size.width);
    }
}
