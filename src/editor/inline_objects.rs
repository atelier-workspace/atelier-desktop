//! Inline objects in the text (ADR 0013, ADR 0014): page mentions
//! (`@Page`), scenes of whiteboards (ADR 0069), equations and dates, each stored by the core as one
//! `INLINE_OBJECT_CHARACTER` with a mark saying what it is.
//!
//! The editor draws a mention as `@`, the page's icon and current title, an
//! equation as the room of its formula (see `equation_render`; its LaTeX
//! source when it can't be drawn), and a date as `@` and its label seen
//! from today (`@Tomorrow`). A scene is an icon, its board's title and its
//! name (`Trip - First day`). The drawn text is
//! then longer than the stored one: [`DisplayedText`] converts offsets
//! between the two, for the cursor, clicks, the selection and the IME. A
//! click on an object opens it: the page of a mention, a scene on its
//! board, the source field of
//! an equation (`equation_editor`), the date panel (`date_editor`).

use std::ops::Range;

use atelier_core::{Block, CalendarDate, DocumentId, SceneId, TextMark, TextStyle};
use gpui::{Bounds, Pixels, Point, TextLayout, point};

use super::Editor;
use super::equation_render::{self, NARROW_SPACE, RoomSpaces};
use super::icon_picker::{DisplayedIcon, displayed_icon};

/// The room left in the text for a mention's symbol, in ems.
const MENTION_ICON_ROOM_EM: f32 = 1.15;

/// What an inline object is, for what a click on it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InlineObject {
    /// A mention of this page: a click opens it.
    Mention(DocumentId),
    /// A scene: a click opens its board and glides to it.
    Scene {
        whiteboard: DocumentId,
        scene: SceneId,
    },
    /// An equation: a click opens its source.
    Equation,
    /// A date: a click opens the date panel.
    Date,
}

/// The text of a block as drawn: every object replaced by its label.
pub(super) struct DisplayedText {
    /// What is drawn.
    pub(super) text: String,
    /// The objects, in text order.
    objects: Vec<DisplayedObject>,
}

/// Where one object is, in the stored text and in the drawn text.
struct DisplayedObject {
    stored: Range<usize>,
    displayed: Range<usize>,
    object: InlineObject,
    /// For an equation drawn as a formula, its source: the drawn text is
    /// only its room.
    drawn_equation: Option<String>,
}

impl DisplayedText {
    /// The drawn text of `block`: each mention replaced by
    /// `mention_label` of its page, each scene by `scene_label`, each equation by `equation_room` of its
    /// source (its source when that gives `None`: it can't be drawn), each
    /// date by `@` and its label seen from `today`.
    pub(super) fn new(
        block: &Block,
        mention_label: impl Fn(DocumentId) -> String,
        scene_label: impl Fn(DocumentId, SceneId) -> String,
        equation_room: impl Fn(&str) -> Option<String>,
        today: CalendarDate,
    ) -> Self {
        let mut text = String::with_capacity(block.text.len());
        let mut objects = Vec::new();
        let mut copied_up_to = 0;
        // Marks are sorted by start, and objects never overlap.
        for mark in &block.marks {
            let mut drawn_equation = None;
            let (label, object) = match &mark.style {
                TextStyle::Mention { page } => (mention_label(*page), InlineObject::Mention(*page)),
                TextStyle::Scene { whiteboard, scene } => (
                    scene_label(*whiteboard, *scene),
                    InlineObject::Scene {
                        whiteboard: *whiteboard,
                        scene: *scene,
                    },
                ),
                TextStyle::Equation { latex } => match equation_room(latex) {
                    Some(room) => {
                        drawn_equation = Some(latex.clone());
                        (room, InlineObject::Equation)
                    }
                    None => (latex.clone(), InlineObject::Equation),
                },
                TextStyle::Date { date } => (format!("@{}", date.label(today)), InlineObject::Date),
                _ => continue,
            };
            text.push_str(&block.text[copied_up_to..mark.range.start]);
            let label_start = text.len();
            text.push_str(&label);
            objects.push(DisplayedObject {
                stored: mark.range.clone(),
                displayed: label_start..text.len(),
                object,
                drawn_equation,
            });
            copied_up_to = mark.range.end;
        }
        text.push_str(&block.text[copied_up_to..]);
        DisplayedText { text, objects }
    }

    /// The drawn offset of a stored offset.
    pub(super) fn displayed_offset(&self, stored_offset: usize) -> usize {
        let mut displayed_offset = stored_offset;
        for object in &self.objects {
            if stored_offset <= object.stored.start {
                break;
            }
            if stored_offset < object.stored.end {
                return object.displayed.start;
            }
            displayed_offset = object.displayed.end + (stored_offset - object.stored.end);
        }
        displayed_offset
    }

    /// The stored offset of a drawn offset. Inside an object's label, the
    /// nearer end of the object: the cursor never goes into one.
    pub(super) fn stored_offset(&self, displayed_offset: usize) -> usize {
        let mut stored_offset = displayed_offset;
        for object in &self.objects {
            if displayed_offset <= object.displayed.start {
                break;
            }
            if displayed_offset < object.displayed.end {
                let nearer_start = displayed_offset - object.displayed.start
                    <= object.displayed.end - displayed_offset;
                return if nearer_start {
                    object.stored.start
                } else {
                    object.stored.end
                };
            }
            stored_offset = object.stored.end + (displayed_offset - object.displayed.end);
        }
        stored_offset
    }

    /// The drawn range of a stored range.
    pub(super) fn displayed_range(&self, stored_range: &Range<usize>) -> Range<usize> {
        self.displayed_offset(stored_range.start)..self.displayed_offset(stored_range.end)
    }

    /// The block's styles, moved onto the drawn text.
    pub(super) fn displayed_marks(&self, marks: &[TextMark]) -> Vec<TextMark> {
        marks
            .iter()
            .map(|mark| TextMark::new(self.displayed_range(&mark.range), mark.style.clone()))
            .collect()
    }

    /// The equations drawn as formulas: the room of each in the drawn text,
    /// and its source.
    pub(super) fn drawn_equations(&self) -> Vec<(Range<usize>, String)> {
        self.objects
            .iter()
            .filter_map(|object| {
                let latex = object.drawn_equation.clone()?;
                Some((object.displayed.clone(), latex))
            })
            .collect()
    }

    /// The mentions: where each label is drawn, and its page.
    pub(super) fn mentions(&self) -> impl Iterator<Item = (Range<usize>, DocumentId)> + '_ {
        self.objects
            .iter()
            .filter_map(|object| match object.object {
                InlineObject::Mention(page) => Some((object.displayed.clone(), page)),
                _ => None,
            })
    }

    /// The scenes: where each label is drawn, its board and itself.
    pub(super) fn scenes(&self) -> impl Iterator<Item = (Range<usize>, DocumentId, SceneId)> + '_ {
        self.objects
            .iter()
            .filter_map(|object| match object.object {
                InlineObject::Scene { whiteboard, scene } => {
                    Some((object.displayed.clone(), whiteboard, scene))
                }
                _ => None,
            })
    }

    /// The objects: where each is drawn, where its character is stored,
    /// and what it is.
    fn objects(&self) -> impl Iterator<Item = (Range<usize>, usize, InlineObject)> + '_ {
        self.objects
            .iter()
            .map(|object| (object.displayed.clone(), object.stored.start, object.object))
    }
}

/// Whether `position` is on the drawn text of `range`.
fn range_contains(
    layout: &TextLayout,
    line_height: Pixels,
    range: &Range<usize>,
    position: Point<Pixels>,
) -> bool {
    let (Some(start), Some(end)) = (
        layout.position_for_index(range.start),
        layout.position_for_index(range.end),
    ) else {
        return false;
    };
    // On one line: between its two ends. Wrapped over two lines: on the
    // first line after its start, or on the second before its end.
    let on_line = |line_top: Pixels| position.y >= line_top && position.y < line_top + line_height;
    if start.y == end.y {
        on_line(start.y) && position.x >= start.x && position.x < end.x
    } else {
        (on_line(start.y) && position.x >= start.x) || (on_line(end.y) && position.x < end.x)
    }
}

/// The rectangles covering the drawn text of `range`, one per line, inside
/// the text's `bounds`: where the pointer shows that a click opens something.
pub(super) fn range_boxes(
    layout: &TextLayout,
    range: &Range<usize>,
    bounds: Bounds<Pixels>,
) -> Vec<Bounds<Pixels>> {
    let (Some(start), Some(end)) = (
        layout.position_for_index(range.start),
        layout.position_for_index(range.end),
    ) else {
        return Vec::new();
    };
    let line_height = layout.line_height();
    let line_box = |left: Pixels, right: Pixels, top: Pixels| {
        Bounds::from_corners(point(left, top), point(right, top + line_height))
    };
    if start.y == end.y {
        return vec![line_box(start.x, end.x, start.y)];
    }
    let mut boxes = vec![line_box(start.x, bounds.right(), start.y)];
    let mut top = start.y + line_height;
    while top < end.y {
        boxes.push(line_box(bounds.left(), bounds.right(), top));
        top += line_height;
    }
    boxes.push(line_box(bounds.left(), end.x, end.y));
    boxes
}

impl Editor {
    /// The address of the link drawn under a point of a block, if any.
    pub(super) fn link_at_point(
        &self,
        block_index: usize,
        position: Point<Pixels>,
    ) -> Option<String> {
        self.link_mark_at_point(block_index, position)
            .map(|(_, url)| url)
    }

    /// Whether a point is over the text of a URL block holding an address
    /// the app may open (not the empty room after it).
    pub(super) fn url_block_text_at_point(
        &self,
        block_index: usize,
        position: Point<Pixels>,
    ) -> bool {
        if self.url_block_address(block_index).is_none() {
            return false;
        }
        let block = &self.page().blocks[block_index];
        let Some(layout) = self.block_layout(block_index) else {
            return false;
        };
        let displayed_text = self.displayed_text(block_index);
        range_contains(
            &layout,
            layout.line_height(),
            &displayed_text.displayed_range(&(0..block.text.len())),
            position,
        )
    }

    /// The link drawn under a point of a block: its bytes in the block's
    /// text, and its address.
    pub(super) fn link_mark_at_point(
        &self,
        block_index: usize,
        position: Point<Pixels>,
    ) -> Option<(std::ops::Range<usize>, String)> {
        let layout = self.block_layout(block_index)?;
        let displayed_text = self.displayed_text(block_index);
        self.page().blocks[block_index]
            .marks
            .iter()
            .find_map(|mark| match &mark.style {
                TextStyle::Link { url }
                    if range_contains(
                        &layout,
                        layout.line_height(),
                        &displayed_text.displayed_range(&mark.range),
                        position,
                    ) =>
                {
                    Some((mark.range.clone(), url.clone()))
                }
                _ => None,
            })
    }

    /// The drawn text of a block of the open page.
    pub(super) fn displayed_text(&self, block_index: usize) -> DisplayedText {
        let spaces = self.room_spaces_of(block_index);
        self.displayed_text_with(
            block_index,
            |page| self.mention_label_with_icon(page, spaces),
            // Its symbol is painted in the room before its title.
            |whiteboard, scene| {
                let icon = equation_render::room(MENTION_ICON_ROOM_EM, spaces);
                format!("{icon}{}", self.scene_title(whiteboard, scene))
            },
        )
    }

    /// The widths of a room's spaces in the block's font.
    fn room_spaces_of(&self, block_index: usize) -> RoomSpaces {
        let block = &self.page().blocks[block_index];
        let family = crate::theme::block_font_family(block.kind, block.font);
        self.room_spaces
            .borrow()
            .get(family)
            .copied()
            .unwrap_or_default()
    }

    /// The drawn text of a block, with mentions written by `mention_label`
    /// and scenes by `scene_label`.
    fn displayed_text_with(
        &self,
        block_index: usize,
        mention_label: impl Fn(DocumentId) -> String,
        scene_label: impl Fn(DocumentId, SceneId) -> String,
    ) -> DisplayedText {
        let block = &self.page().blocks[block_index];
        let spaces = self.room_spaces_of(block_index);
        DisplayedText::new(
            block,
            mention_label,
            scene_label,
            |latex| {
                self.equation_renderer
                    .render(latex)
                    .map(|equation| super::equation_render::room(equation.width_em, spaces))
            },
            self.today,
        )
    }

    /// A mention's label as drawn: `@`, then the page's emoji or the room
    /// its symbol is painted in, then its title. A page that no longer
    /// exists has no icon.
    fn mention_label_with_icon(&self, page: DocumentId, spaces: RoomSpaces) -> String {
        let label = self.mention_label(page);
        let Some(info) = self.workspace.info(page) else {
            return label;
        };
        let icon = match displayed_icon(Some(info)) {
            DisplayedIcon::Emoji(emoji) => format!("{emoji}{NARROW_SPACE}"),
            DisplayedIcon::Symbol(_) => equation_render::room(MENTION_ICON_ROOM_EM, spaces),
        };
        format!("@{icon}{}", &label[1..])
    }

    /// Where a stored offset of a block is on screen, from the last frame's
    /// layout: the top of the cursor there.
    pub(super) fn position_of_offset(
        &self,
        block_index: usize,
        offset: usize,
    ) -> Option<Point<Pixels>> {
        let displayed_offset = self.displayed_text(block_index).displayed_offset(offset);
        self.block_layout(block_index)?
            .position_for_index(displayed_offset)
    }

    /// The selected text with each object written as its label, for the
    /// clipboard.
    pub(super) fn selected_text_with_labels(&self) -> String {
        // Without the icons: they are drawing, not text.
        let displayed_text = self.displayed_text_with(
            self.pane.caret.block,
            |page| self.mention_label(page),
            |whiteboard, scene| self.scene_title(whiteboard, scene),
        );
        let selected_range = displayed_text.displayed_range(&self.selected_range());
        displayed_text.text[selected_range].to_string()
    }

    /// The object under a point of a block, if any, with the offset of its
    /// character: what a click opens.
    pub(super) fn object_at_point(
        &self,
        block_index: usize,
        position: Point<Pixels>,
    ) -> Option<(usize, InlineObject)> {
        let layout = self.block_layout(block_index)?;
        let line_height = layout.line_height();
        self.displayed_text(block_index)
            .objects()
            .find(|(displayed, _, _)| range_contains(&layout, line_height, displayed, position))
            .map(|(_, stored_start, object)| (stored_start, object))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, INLINE_OBJECT_CHARACTER, TextStyle};

    /// A block "a" + mention + "bc" + mention, the mentions drawn as
    /// "@Kyoto" and "@Osaka".
    fn block_with_two_mentions() -> (Block, DocumentId, DocumentId) {
        let (kyoto, osaka) = (DocumentId::new(), DocumentId::new());
        let mention_length = INLINE_OBJECT_CHARACTER.len_utf8();
        let text = format!("a{INLINE_OBJECT_CHARACTER}bc{INLINE_OBJECT_CHARACTER}");
        let first = 1..1 + mention_length;
        let second = first.end + 2..first.end + 2 + mention_length;
        let block = Block::new(BlockKind::Paragraph, text).with_marks(vec![
            TextMark::new(first, TextStyle::Mention { page: kyoto }),
            TextMark::new(second, TextStyle::Mention { page: osaka }),
        ]);
        (block, kyoto, osaka)
    }

    /// A Wednesday.
    fn today() -> CalendarDate {
        CalendarDate::new(2026, 11, 18).unwrap()
    }

    fn displayed(block: &Block, kyoto: DocumentId) -> DisplayedText {
        DisplayedText::new(
            block,
            |page| if page == kyoto { "@Kyoto" } else { "@Osaka" }.to_string(),
            |_, _| unreachable!(),
            |_| None,
            today(),
        )
    }

    #[test]
    fn mentions_are_drawn_as_their_labels() {
        let (block, kyoto, _) = block_with_two_mentions();
        assert_eq!(displayed(&block, kyoto).text, "a@Kyotobc@Osaka");
    }

    #[test]
    fn offsets_after_a_mention_move_by_its_label() {
        let (block, kyoto, _) = block_with_two_mentions();
        let displayed_text = displayed(&block, kyoto);
        // Stored: "a" (0) mention (1..4) "bc" (4..6) mention (6..9).
        assert_eq!(displayed_text.displayed_offset(0), 0);
        assert_eq!(displayed_text.displayed_offset(1), 1);
        assert_eq!(displayed_text.displayed_offset(4), 7);
        assert_eq!(displayed_text.displayed_offset(6), 9);
        assert_eq!(displayed_text.displayed_offset(9), 15);
        for stored_offset in [0, 1, 4, 5, 6, 9] {
            let displayed_offset = displayed_text.displayed_offset(stored_offset);
            assert_eq!(
                displayed_text.stored_offset(displayed_offset),
                stored_offset
            );
        }
    }

    #[test]
    fn a_point_inside_a_label_goes_to_the_nearer_end_of_the_mention() {
        let (block, kyoto, _) = block_with_two_mentions();
        let displayed_text = displayed(&block, kyoto);
        // "@Kyoto" is drawn at 1..7.
        assert_eq!(displayed_text.stored_offset(2), 1);
        assert_eq!(displayed_text.stored_offset(4), 1);
        assert_eq!(displayed_text.stored_offset(5), 4);
        assert_eq!(displayed_text.stored_offset(13), 9);
    }

    #[test]
    fn styles_move_onto_the_drawn_text() {
        let (block, kyoto, osaka) = block_with_two_mentions();
        let displayed_text = displayed(&block, kyoto);
        assert_eq!(
            displayed_text.displayed_marks(&block.marks),
            [
                TextMark::new(1..7, TextStyle::Mention { page: kyoto }),
                TextMark::new(9..15, TextStyle::Mention { page: osaka }),
            ]
        );
    }

    #[test]
    fn an_equation_is_drawn_as_its_source() {
        let latex = TextStyle::Equation {
            latex: "x^2".to_string(),
        };
        let block = Block::new(BlockKind::Paragraph, format!("a{INLINE_OBJECT_CHARACTER}b"))
            .with_marks(vec![TextMark::new(1..4, latex)]);
        let displayed_text = DisplayedText::new(
            &block,
            |_| unreachable!(),
            |_, _| unreachable!(),
            |_| None,
            today(),
        );
        assert_eq!(displayed_text.text, "ax^2b");
        assert_eq!(displayed_text.displayed_offset(4), 4);
        assert_eq!(
            displayed_text.objects().collect::<Vec<_>>(),
            [(1..4, 1, InlineObject::Equation)]
        );
    }

    #[test]
    fn a_date_is_drawn_as_its_label_seen_from_today() {
        let tomorrow = CalendarDate::new(2026, 11, 19).unwrap();
        let block = Block::new(
            BlockKind::Paragraph,
            format!("on {INLINE_OBJECT_CHARACTER}"),
        )
        .with_marks(vec![TextMark::new(
            3..6,
            TextStyle::Date {
                date: tomorrow.into(),
            },
        )]);
        let displayed_text = DisplayedText::new(
            &block,
            |_| unreachable!(),
            |_, _| unreachable!(),
            |_| None,
            today(),
        );
        assert_eq!(displayed_text.text, "on @Tomorrow");
        assert_eq!(
            displayed_text.objects().collect::<Vec<_>>(),
            [(3..12, 3, InlineObject::Date)]
        );
        let a_day_later = DisplayedText::new(
            &block,
            |_| unreachable!(),
            |_, _| unreachable!(),
            |_| None,
            tomorrow,
        );
        assert_eq!(a_day_later.text, "on @Today", "the label follows the days");
    }

    #[test]
    fn a_text_without_objects_is_drawn_as_it_is() {
        let block = Block::new(BlockKind::Paragraph, "plain");
        let displayed_text = DisplayedText::new(
            &block,
            |_| unreachable!(),
            |_, _| unreachable!(),
            |_| None,
            today(),
        );
        assert_eq!(displayed_text.text, "plain");
        assert_eq!(displayed_text.stored_offset(3), 3);
    }
}
