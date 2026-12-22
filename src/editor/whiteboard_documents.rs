//! Documents on a whiteboard (ADR 0067): their card, or their content read
//! in place.
//!
//! - A whiteboard is always a card. A page and a database are a card or
//!   their content, as their style bar says.
//! - The content is for reading: a page's blocks, a database's shown view
//!   with its tabs. Nothing is typed in it. A double-click on a page opens
//!   it beside the board, on a row opens the row there; a click on a tab
//!   shows its view.
//! - The content scrolls when its element is the only one selected, so that
//!   panning over a board full of pages never stops on one of them.
//! - A page shown by its content shows its cover too, across its top.
//! - Everything follows the zoom. The interface has no transformation that
//!   scales a drawn element, so the content is drawn here at the board's
//!   zoom, apart from the pages' and the databases' own drawing. Zoomed far
//!   out, where nothing could be read, only the title is drawn.
//! - Pressing never goes through these elements: what can be clicked in
//!   them notes its place at each frame ([`ContentTarget`]), and the board's
//!   gestures look it up.

use atelier_core::{
    Block, BlockKind, CalendarDate, CanvasRect, DocumentDisplay, DocumentId, DocumentKind,
    ElementId, INLINE_OBJECT_CHARACTER, OptionColor, PageCover, PageOpening, Property,
    PropertyType, PropertyValue, SceneId, TextStyle, View, ViewId, ViewLayout, ViewsOwner,
    WhiteboardElement,
};
use gpui::{
    AnyElement, Bounds, Context, Corners, FontStyle, FontWeight, HighlightStyle, ObjectFit, Pixels,
    Point, StyledText, UnderlineStyle, canvas, div, img, point, prelude::*, px, svg,
};

use super::cover_pattern::rounded_pattern_canvas;
use super::decoded_images::ImageUse;
use super::icon_picker::displayed_icon;
use super::page_cover::cover_layout;
use super::table::{find_option, layout_icon_path};
use super::whiteboard_view::WhiteboardView;
use super::{Editor, displayed_title};
use crate::theme;

/// The most blocks of a page drawn on a board; the page itself shows the
/// rest.
const MAX_SHOWN_BLOCKS: usize = 200;

/// The most cards drawn in a column of a board or in a gallery.
const MAX_SHOWN_CARDS: usize = 60;

/// The most values a card shows under its title.
const MAX_CARD_VALUES: usize = 3;

/// Below this height in pixels, text is not worth drawing: the title alone
/// stands for the document.
const SMALLEST_READABLE_TEXT: f32 = 4.;

/// Something a click does in a document shown by its content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ContentPart {
    /// The tab of a view: a click shows it.
    Tab(ViewId),
    /// A row of a database: a double-click opens it.
    Row(DocumentId),
}

/// Where a [`ContentPart`] was drawn last.
#[derive(Clone, Copy, Debug)]
pub(super) struct ContentTarget {
    element: ElementId,
    bounds: Bounds<Pixels>,
    part: ContentPart,
}

/// How much of a document's content is seen, and where it is scrolled, in
/// canvas units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ContentScroll {
    /// How far it is scrolled, right and down.
    pub(super) offset: Point<f32>,
    /// How far it can be, as measured at the last frame.
    pub(super) furthest: Point<f32>,
}

impl WhiteboardView {
    /// What is at `position` in the content of `element`.
    pub(super) fn content_part_at(
        &self,
        element: ElementId,
        position: Point<Pixels>,
    ) -> Option<ContentPart> {
        self.content_targets
            .borrow()
            .iter()
            .rev()
            .find(|target| target.element == element && target.bounds.contains(&position))
            .map(|target| target.part)
    }

    /// Scrolls the content of `element` by `delta` canvas units. Returns
    /// `false` when it can't go that way: the board then moves.
    pub(super) fn scroll_content(&mut self, element: ElementId, delta: Point<f32>) -> bool {
        let mut scrolls = self.content_scrolls.borrow_mut();
        let Some(scroll) = scrolls.get_mut(&element) else {
            return false;
        };
        if scroll.furthest.x <= 0. && scroll.furthest.y <= 0. {
            return false;
        }
        scroll.offset = point(
            (scroll.offset.x - delta.x).clamp(0., scroll.furthest.x.max(0.)),
            (scroll.offset.y - delta.y).clamp(0., scroll.furthest.y.max(0.)),
        );
        true
    }

    /// The scroll of `element`'s content, kept within what its content
    /// allows now.
    fn content_offset(&self, element: ElementId) -> Point<f32> {
        self.content_scrolls
            .borrow()
            .get(&element)
            .map(|scroll| {
                point(
                    scroll.offset.x.min(scroll.furthest.x.max(0.)),
                    scroll.offset.y.min(scroll.furthest.y.max(0.)),
                )
            })
            .unwrap_or_default()
    }

    /// Notes how far `element`'s content can scroll.
    fn note_content_size(&self, element: ElementId, furthest: Point<f32>) {
        let mut scrolls = self.content_scrolls.borrow_mut();
        scrolls.entry(element).or_default().furthest = furthest;
    }

    /// An invisible layer over its parent that notes where `part` of
    /// `element` is, cut by what `clip` of the element shows.
    fn content_target(&self, element: ElementId, part: ContentPart) -> impl IntoElement + use<> {
        let targets = self.content_targets.clone();
        canvas(
            move |bounds, window, _| {
                let seen = bounds.intersect(&window.content_mask().bounds);
                targets.borrow_mut().push(ContentTarget {
                    element,
                    bounds: seen,
                    part,
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// A block's text as it reads: the mentions' titles, the dates and the
/// equations in their place, with the look of each part.
fn readable_text(
    block: &Block,
    title_of: impl Fn(DocumentId) -> String,
    scene_title: impl Fn(DocumentId, SceneId) -> String,
    code_background: gpui::Hsla,
    link_color: gpui::Hsla,
) -> (String, Vec<(std::ops::Range<usize>, HighlightStyle)>) {
    let mut text = String::with_capacity(block.text.len());
    // Where each place of the block's text went in the readable one.
    let mut moved_to = vec![0; block.text.len() + 1];
    for (start, character) in block.text.char_indices() {
        moved_to[start] = text.len();
        if character != INLINE_OBJECT_CHARACTER {
            text.push(character);
            continue;
        }
        let object = block
            .marks
            .iter()
            .find_map(|mark| match &mark.style {
                _ if mark.range.start != start => None,
                TextStyle::Mention { page } => Some(title_of(*page)),
                TextStyle::Scene { whiteboard, scene } => Some(scene_title(*whiteboard, *scene)),
                TextStyle::Equation { latex } => Some(latex.clone()),
                TextStyle::Date { date } => {
                    PropertyValue::from(*date).date_label(CalendarDate::today())
                }
                _ => None,
            })
            .unwrap_or_default();
        text.push_str(&object);
    }
    moved_to[block.text.len()] = text.len();
    // Marks may cover each other: each stretch of text between two ends
    // takes the looks of every mark on it.
    let mut cuts: Vec<usize> = block
        .marks
        .iter()
        .flat_map(|mark| [moved_to[mark.range.start], moved_to[mark.range.end]])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let highlights = cuts
        .windows(2)
        .filter(|cut| cut[0] < cut[1])
        .map(|cut| {
            let mut look = HighlightStyle::default();
            let covering = block.marks.iter().filter(|mark| {
                moved_to[mark.range.start] <= cut[0] && cut[1] <= moved_to[mark.range.end]
            });
            for mark in covering {
                match mark.style {
                    TextStyle::Bold => look.font_weight = Some(FontWeight::BOLD),
                    TextStyle::Italic | TextStyle::Equation { .. } => {
                        look.font_style = Some(FontStyle::Italic);
                    }
                    TextStyle::Underline | TextStyle::Mention { .. } | TextStyle::Scene { .. } => {
                        look.underline = Some(UnderlineStyle {
                            thickness: px(1.),
                            ..Default::default()
                        });
                    }
                    TextStyle::Strikethrough => {
                        look.strikethrough = Some(gpui::StrikethroughStyle {
                            thickness: px(1.),
                            ..Default::default()
                        });
                    }
                    TextStyle::Code => look.background_color = Some(code_background),
                    TextStyle::Link { .. } => look.color = Some(link_color),
                    TextStyle::Date { .. } => {}
                }
            }
            (cut[0]..cut[1], look)
        })
        .collect();
    (text, highlights)
}

/// A database's value as a line of text, or the pills of its options.
enum ShownValue {
    Text(String),
    Options(Vec<(String, OptionColor)>),
}

/// How `value` reads; `None` when there is nothing to show.
fn shown_value(property: &Property, value: Option<&PropertyValue>) -> Option<ShownValue> {
    let options = |ids: &[atelier_core::SelectOptionId]| {
        let found: Vec<(String, OptionColor)> = ids
            .iter()
            .filter_map(|&id| find_option(&property.kind, id))
            .map(|(name, color)| (name.to_string(), color))
            .collect();
        (!found.is_empty()).then_some(ShownValue::Options(found))
    };
    match value? {
        PropertyValue::Checkbox(true) => Some(ShownValue::Text("✓".to_string())),
        PropertyValue::Checkbox(false) => None,
        PropertyValue::Number(number) => Some(ShownValue::Text(match &property.kind {
            PropertyType::Number { format } => format.display(*number),
            _ => number.to_string(),
        })),
        PropertyValue::Select(id) | PropertyValue::Status(id) => options(&[*id]),
        PropertyValue::MultiSelect(ids) => options(ids),
        PropertyValue::Text(text)
        | PropertyValue::Url(text)
        | PropertyValue::Email(text)
        | PropertyValue::Phone(text) => {
            (!text.trim().is_empty()).then(|| ShownValue::Text(text.clone()))
        }
        date @ PropertyValue::Date { .. } => {
            date.date_label(CalendarDate::today()).map(ShownValue::Text)
        }
    }
}

impl Editor {
    /// The board shown, in the pane in place or in the one beside.
    pub(super) fn board_in_any_pane(&self) -> Option<&WhiteboardView> {
        self.pane.whiteboard.as_ref().or_else(|| {
            self.parked_pane
                .as_ref()
                .and_then(|pane| pane.whiteboard.as_ref())
        })
    }

    /// The documents whose content the board shows on screen: they must
    /// stay in memory while it is drawn.
    pub(super) fn board_documents_in_view(&self) -> Vec<DocumentId> {
        let Some(view) = self.board_in_any_pane() else {
            return Vec::new();
        };
        let Some(board) = self.workspace.whiteboard(view.id) else {
            return Vec::new();
        };
        let seen = view.seen_rect();
        board
            .elements
            .iter()
            .filter(|element| element.frame.touches(seen))
            .filter_map(WhiteboardElement::document_card)
            .filter(|card| card.display == DocumentDisplay::Content)
            .map(|card| card.document)
            .collect()
    }

    /// Before drawing a board: loads the pages and the databases it shows
    /// by their content, and decodes the images it shows.
    pub(super) fn prepare_whiteboard_for_frame(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.pane.whiteboard else {
            return;
        };
        let board_id = view.id;
        view.content_targets.borrow_mut().clear();
        let seen = view.seen_rect();
        let shown_documents = self.board_documents_in_view();
        let other_pane_page = self.parked_pane.as_ref().map(|pane| pane.shown_page);
        // Neither the board, nor the page under it, nor the documents it
        // shows may leave memory.
        self.workspace.set_pages_in_view(
            [board_id, self.pane.shown_page]
                .into_iter()
                .chain(other_pane_page)
                .chain(shown_documents.iter().copied()),
        );
        let mut images = Vec::new();
        for document in shown_documents {
            match self.workspace.info(document).map(|info| info.kind) {
                Some(DocumentKind::Database) => {
                    self.workspace.open_database(document);
                }
                Some(DocumentKind::Page) => {
                    if let Some(page) = self.workspace.open_page(document) {
                        images.extend(page.cover.and_then(PageCover::image));
                        images.extend(page.blocks.iter().take(MAX_SHOWN_BLOCKS).filter_map(
                            |block| match block.kind {
                                BlockKind::Image { image } => Some(image),
                                _ => None,
                            },
                        ));
                    }
                }
                _ => {}
            }
        }
        if let Some(board) = self.workspace.whiteboard(board_id) {
            images.extend(
                board
                    .elements
                    .iter()
                    .filter(|element| element.frame.touches(seen))
                    .filter_map(|element| match element.kind {
                        atelier_core::ElementKind::Image { image } => Some(image),
                        _ => None,
                    }),
            );
        }
        for image in images {
            self.keep_image_decoded(image, ImageUse::Block, cx);
        }
    }

    /// Opens `page` where the options of the whiteboards say: beside the
    /// board, over its centre, or in its place. Beside the board, the view
    /// glides until `element`, which shows the page, is in the middle of
    /// what stays visible.
    pub(super) fn open_page_of_board(
        &mut self,
        page: DocumentId,
        element: Option<ElementId>,
        cx: &mut Context<Self>,
    ) {
        match self.board_options.pages_open {
            PageOpening::FullPage => self.open_document(page, cx),
            PageOpening::Centre => self.open_row_in_panel(page, true, cx),
            PageOpening::SidePanel => {
                self.open_row_in_panel(page, false, cx);
                // Not when the page couldn't be read.
                if let Some(element) = element
                    && self.panel_page() == Some(page)
                {
                    self.glide_to_opened_page(element, cx);
                }
            }
        }
    }

    /// A double-click on `element`, which shows `document`: a page opens
    /// where the options say, as does the row clicked in a database's
    /// content. A database or a board opens in full page.
    pub(super) fn open_shown_document(
        &mut self,
        element: ElementId,
        document: DocumentId,
        display: DocumentDisplay,
        part: Option<ContentPart>,
        cx: &mut Context<Self>,
    ) {
        let kind = self.workspace.info(document).map(|info| info.kind);
        match (display, kind, part) {
            (_, None, _) | (_, _, Some(ContentPart::Tab(_))) => {}
            // The view stays on the database: its row has no element.
            (DocumentDisplay::Content, _, Some(ContentPart::Row(row))) => {
                self.open_page_of_board(row, None, cx);
            }
            (_, Some(DocumentKind::Page), _) => {
                self.open_page_of_board(document, Some(element), cx);
            }
            _ => self.open_document(document, cx),
        }
    }

    /// A click, without a drag, on `part` of `element`'s content.
    pub(super) fn click_content_part(
        &mut self,
        element: ElementId,
        part: ContentPart,
        cx: &mut Context<Self>,
    ) {
        let ContentPart::Tab(view_id) = part else {
            return;
        };
        let Some(board) = self.pane.whiteboard.as_ref().map(|view| view.id) else {
            return;
        };
        if let Some(owner) = self.element_views_owner(board, element) {
            self.show_view(owner, view_id, cx);
        }
    }

    /// Whose views the database shown by `element` uses.
    fn element_views_owner(&self, board: DocumentId, element: ElementId) -> Option<ViewsOwner> {
        let database = self
            .workspace
            .whiteboard(board)?
            .element(element)?
            .shown_document()?;
        Some(ViewsOwner::Element {
            whiteboard: board,
            element,
            database,
        })
    }

    // --- Drawing ----------------------------------------------------------------

    /// What a document's element shows inside its frame, drawn at the
    /// board's zoom.
    pub(super) fn render_document_element(
        &self,
        element: &WhiteboardElement,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let card = element.document_card()?;
        let zoom = view.camera.zoom;
        let kind = self.workspace.info(card.document).map(|info| info.kind);
        let shows_content = card.display == DocumentDisplay::Content;
        let is_readable = theme::BOARD_PAGE_TEXT_SIZE * zoom >= SMALLEST_READABLE_TEXT;
        Some(match kind {
            Some(DocumentKind::Page) if shows_content && is_readable => {
                self.render_page_content(element, card.document, view, cx)
            }
            Some(DocumentKind::Database) if shows_content && is_readable => {
                self.render_database_content(element, view, cx)
            }
            _ if shows_content => self.render_far_title(element.frame, card.document, zoom, cx),
            _ => self.render_card_content(element, card.document, view, cx),
        })
    }

    /// A card: the document's icon and title; a small arrow for a link.
    fn render_card_content(
        &self,
        element: &WhiteboardElement,
        document: DocumentId,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = view.camera.zoom;
        let info = self.workspace.info(document);
        let is_link = element.document().is_none();
        let title = self.render_shown_title(element.id, document, view, cx);
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(8. * zoom))
            .px(px(theme::WHITEBOARD_CARD_PADDING * zoom))
            .text_size(px(theme::WHITEBOARD_CARD_TEXT_SIZE * zoom))
            .line_height(px(theme::WHITEBOARD_CARD_TEXT_SIZE * 1.3 * zoom))
            .child(div().flex_none().child(displayed_icon(info)))
            .child(title)
            .when(is_link, |card| {
                card.child(
                    svg()
                        .path("icons/link.svg")
                        .flex_none()
                        .size(px(13. * zoom))
                        .text_color(theme::palette(cx).text_muted),
                )
            })
            .into_any_element()
    }

    /// A document's title, or the field it is typed in.
    fn render_shown_title(
        &self,
        element: ElementId,
        document: DocumentId,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let field = view
            .text_editing
            .as_ref()
            .filter(|editing| {
                editing.element == element
                    && editing.place
                        == super::whiteboard_text::BoardTextPlace::DocumentTitle(document)
            })
            .map(|editing| &editing.field);
        let room = div().flex_1().min_w_0();
        match field {
            Some(field) => room
                .child(field.render(div().flex().items_center(), "Untitled", cx))
                .into_any_element(),
            None => {
                let info = self.workspace.info(document);
                let title =
                    displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
                room.truncate().child(title).into_any_element()
            }
        }
    }

    /// Zoomed far out, the title alone, as big as the frame allows.
    fn render_far_title(
        &self,
        frame: CanvasRect,
        document: DocumentId,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let info = self.workspace.info(document);
        let title = displayed_title(info.map_or("", |info| info.title.as_str())).to_string();
        let text_size = (frame.size.width * zoom / 10.).clamp(1., 16.);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(text_size))
            .line_height(px(text_size * 1.3))
            .text_color(theme::palette(cx).text)
            .child(div().min_w_0().truncate().child(title))
            .into_any_element()
    }

    /// A page's title and blocks, scrolled.
    fn render_page_content(
        &self,
        element: &WhiteboardElement,
        document: DocumentId,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = view.camera.zoom;
        let id = element.id;
        let Some(page) = self.workspace.page(document) else {
            return self.render_far_title(element.frame, document, zoom, cx);
        };
        let info = self.workspace.info(document);
        let width = element.frame.size.width - 2. * theme::BOARD_PAGE_PADDING;
        let hidden = page.hidden_blocks();
        let blocks: Vec<AnyElement> = page
            .blocks
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(index, _)| !hidden.get(*index).copied().unwrap_or(false))
            .take(MAX_SHOWN_BLOCKS)
            .map(|(index, block)| self.render_read_block(page, index, block, width, zoom, cx))
            .collect();
        let offset = view.content_offset(id);
        let heights = view.content_scrolls.clone();
        let frame_height = element.frame.size.height;
        // Measures the content, to know how far it scrolls.
        let measure = canvas(
            move |bounds, _, _| {
                let height = f32::from(bounds.size.height) / zoom;
                heights.borrow_mut().entry(id).or_default().furthest =
                    point(0., height - frame_height);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let title =
            div()
                .pb(px(8. * zoom))
                .flex()
                .items_center()
                .gap(px(8. * zoom))
                .text_size(px(theme::BOARD_PAGE_TITLE_SIZE * zoom))
                .line_height(px(theme::BOARD_PAGE_TITLE_SIZE * 1.3 * zoom))
                .font_weight(FontWeight::BOLD)
                .child(div().flex_none().child(displayed_icon(info)))
                .child(div().min_w_0().child(
                    displayed_title(info.map_or("", |info| info.title.as_str())).to_string(),
                ));
        let cover = page
            .cover
            .map(|cover| self.render_read_cover(cover, element.frame.size.width, zoom, cx));
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top(px(-offset.y * zoom))
                    .left_0()
                    .w_full()
                    .child(measure)
                    .children(cover)
                    .child(
                        div()
                            .p(px(theme::BOARD_PAGE_PADDING * zoom))
                            .flex()
                            .flex_col()
                            .text_size(px(theme::BOARD_PAGE_TEXT_SIZE * zoom))
                            .line_height(px(theme::BOARD_PAGE_TEXT_SIZE * 1.55 * zoom))
                            .child(title)
                            .children(blocks),
                    ),
            )
            .into_any_element()
    }

    /// The cover of a page `width` wide, in canvas units, across its top: the
    /// part of the image chosen on the page. It scrolls with the page.
    fn render_read_cover(
        &self,
        cover: PageCover,
        width: f32,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (band_width, band_height) =
            (width * zoom, width * theme::BOARD_PAGE_COVER_SHARE * zoom);
        // Clipping only cuts square corners: the cover rounds its own, to
        // follow the frame's.
        let radius = theme::WHITEBOARD_CARD_RADIUS * zoom;
        let band = div()
            .debug_selector(|| "whiteboard-page-cover".to_string())
            .relative()
            .w_full()
            .h(px(band_height))
            .overflow_hidden();
        let (image, vertical_position) = match cover {
            PageCover::Pattern(pattern) => {
                let pitch =
                    (theme::COVER_PATTERN_PITCH * zoom).max(theme::BOARD_PAGE_COVER_CLOSEST_MARKS);
                return band
                    .child(rounded_pattern_canvas(pattern, pitch, radius))
                    .into_any_element();
            }
            PageCover::Image {
                image,
                vertical_position,
            } => (image, vertical_position),
        };
        let shown = self
            .decoded_images
            .copy(image, ImageUse::Block)
            .zip(self.decoded_images.natural_size(image));
        // Until it is decoded, its place: the text under it doesn't jump.
        let Some((copy, size)) = shown.filter(|(_, size)| size.0 > 0 && size.1 > 0) else {
            return band.bg(theme::palette(cx).hover).into_any_element();
        };
        let layout = cover_layout(size, band_width, band_height, f32::from(vertical_position));
        let picture = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let corner = bounds.origin + point(px(layout.left), px(layout.top));
                let whole_image =
                    Bounds::new(corner, gpui::size(px(layout.width), px(layout.height)));
                let corners = Corners {
                    top_left: px(radius),
                    top_right: px(radius),
                    ..Corners::default()
                };
                window
                    .paint_image(bounds, whole_image, corners, copy, 0, false)
                    .ok();
            },
        );
        band.child(picture.size_full()).into_any_element()
    }

    /// A block of a page, to read.
    fn render_read_block(
        &self,
        page: &atelier_core::Page,
        index: usize,
        block: &Block,
        width: f32,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = theme::palette(cx);
        let text_size = theme::BOARD_PAGE_TEXT_SIZE;
        let (muted, hover, stroke, text_color) = (
            palette.text_muted,
            palette.hover,
            palette.stroke,
            palette.text,
        );
        let title_of = |document: DocumentId| {
            let info = self.workspace.info(document);
            displayed_title(info.map_or("", |info| info.title.as_str())).to_string()
        };
        let text = || {
            let (text, highlights) = readable_text(
                block,
                title_of,
                |board, scene| self.scene_title(board, scene),
                hover,
                palette.accent,
            );
            div()
                .flex_1()
                .min_w_0()
                .child(StyledText::new(text).with_highlights(highlights))
        };
        let row = div()
            .flex()
            .items_start()
            .gap(px(6. * zoom))
            .pl(px(block.depth as f32 * 18. * zoom))
            .py(px(2. * zoom));
        // The sign before the text, as wide for every kind of list.
        let sign = |sign: String| {
            div()
                .flex_none()
                .min_w(px(16. * zoom))
                .text_color(muted)
                .child(sign)
        };
        let heading = |scale: f32| {
            div()
                .pt(px(8. * zoom))
                .pb(px(2. * zoom))
                .pl(px(block.depth as f32 * 18. * zoom))
                .text_size(px(text_size * scale * zoom))
                .line_height(px(text_size * scale * 1.35 * zoom))
                .font_weight(FontWeight::SEMIBOLD)
                .child(text())
        };
        let linked = |document: DocumentId| {
            row_of_document(
                displayed_icon(self.workspace.info(document)).into_any_element(),
                title_of(document),
                zoom,
            )
        };
        let toggle = |open: bool, scale: f32| {
            div()
                .flex()
                .gap(px(6. * zoom))
                .child(div().child(if open { "▾" } else { "▸" }))
                .child(heading(scale))
                .into_any_element()
        };
        match block.kind {
            BlockKind::Title | BlockKind::Paragraph if block.text.is_empty() => {
                row.child("\u{00A0}").into_any_element()
            }
            BlockKind::Title | BlockKind::Paragraph | BlockKind::Url => {
                row.child(text()).into_any_element()
            }
            BlockKind::Heading1 => heading(1.6).into_any_element(),
            BlockKind::Heading2 => heading(1.35).into_any_element(),
            BlockKind::Heading3 => heading(1.15).into_any_element(),
            BlockKind::Heading4 => heading(1.).into_any_element(),
            BlockKind::ToggleHeading1 { open } => toggle(open, 1.6),
            BlockKind::ToggleHeading2 { open } => toggle(open, 1.35),
            BlockKind::ToggleHeading3 { open } => toggle(open, 1.15),
            BlockKind::ToggleHeading4 { open } => toggle(open, 1.),
            BlockKind::Bulleted => row
                .child(sign("•".to_string()))
                .child(text())
                .into_any_element(),
            BlockKind::Numbered => row
                .child(sign(format!("{}.", page.list_number(index))))
                .child(text())
                .into_any_element(),
            BlockKind::Todo { checked } => row
                .child(sign(if checked { "☑" } else { "☐" }.to_string()))
                .child(text().when(checked, |text| text.text_color(muted).line_through()))
                .into_any_element(),
            BlockKind::Toggle { open } => row
                .child(sign(if open { "▾" } else { "▸" }.to_string()))
                .child(text())
                .into_any_element(),
            BlockKind::Quote => row
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pl(px(10. * zoom))
                        .border_l_2()
                        .border_color(text_color)
                        .child(text()),
                )
                .into_any_element(),
            BlockKind::Callout | BlockKind::Code | BlockKind::Equation => row
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .p(px(8. * zoom))
                        .rounded(px(4. * zoom))
                        .bg(hover)
                        .when(block.kind != BlockKind::Callout, |code| {
                            code.font_family(theme::CODE_FONT_FAMILY)
                        })
                        .child(text()),
                )
                .into_any_element(),
            BlockKind::Table => {
                let Some(table) = &block.table else {
                    return div().into_any_element();
                };
                let rows = table.rows().iter().enumerate().map(|(row_index, cells)| {
                    let is_header = table.has_header && row_index == 0;
                    div()
                        .flex()
                        .border_b_1()
                        .border_color(stroke)
                        .when(row_index == 0, |line| line.border_t_1())
                        .when(is_header, |line| {
                            line.bg(hover).font_weight(FontWeight::SEMIBOLD)
                        })
                        .children(cells.iter().enumerate().map(|(column, cell)| {
                            div()
                                .flex_1()
                                .flex_basis(px(0.))
                                .min_w_0()
                                .px(px(theme::TABLE_BLOCK_CELL_PADDING_X * zoom))
                                .py(px(theme::TABLE_BLOCK_CELL_PADDING_Y * zoom))
                                .border_r_1()
                                .border_color(stroke)
                                .when(column == 0, |cell| cell.border_l_1())
                                .child(if cell.is_empty() {
                                    "\u{00A0}".to_string()
                                } else {
                                    cell.clone()
                                })
                        }))
                });
                div()
                    .py(px(theme::TABLE_BLOCK_MARGIN * zoom))
                    .pl(px(block.depth as f32 * 18. * zoom))
                    .children(rows)
                    .into_any_element()
            }
            BlockKind::Divider => div()
                .my(px(8. * zoom))
                .h(px(1.))
                .w_full()
                .bg(stroke)
                .into_any_element(),
            BlockKind::Page { page: linked_page } => linked(linked_page),
            BlockKind::DatabaseView { database } => linked(database),
            BlockKind::WhiteboardEmbed { whiteboard, .. } => linked(whiteboard),
            BlockKind::Image { image } => {
                let (image_width, image_height) = self.read_image_size(image, width);
                let frame = div()
                    .my(px(6. * zoom))
                    .w(px(image_width * zoom))
                    .h(px(image_height * zoom))
                    .rounded(px(4. * zoom))
                    .overflow_hidden();
                match self.decoded_images.copy(image, ImageUse::Block) {
                    Some(copy) => frame
                        .child(img(copy).size_full().object_fit(ObjectFit::Contain))
                        .into_any_element(),
                    None => frame.bg(hover).into_any_element(),
                }
            }
            // Until a page can load linked images (ADR 0080, step 2), a
            // linked image is shown as its address.
            BlockKind::LinkedImage { .. } => row_of_document(
                svg()
                    .path("icons/file.svg")
                    .size(px(text_size * zoom))
                    .text_color(muted)
                    .into_any_element(),
                block.text.clone(),
                zoom,
            ),
            BlockKind::File { .. } => row_of_document(
                svg()
                    .path("icons/paperclip.svg")
                    .size(px(text_size * zoom))
                    .text_color(muted)
                    .into_any_element(),
                block.text.clone(),
                zoom,
            ),
        }
    }

    /// The size of `image` in a page `width` wide, in canvas units.
    fn read_image_size(&self, image: atelier_core::AssetId, width: f32) -> (f32, f32) {
        match self.decoded_images.natural_size(image) {
            Some((natural_width, natural_height)) if natural_width > 0 => {
                let shown_width = (natural_width as f32).min(width);
                (
                    shown_width,
                    shown_width * natural_height as f32 / natural_width as f32,
                )
            }
            _ => (width, width * 9. / 16.),
        }
    }

    /// A database: its title, its tabs, then the rows of the shown view.
    fn render_database_content(
        &self,
        element: &WhiteboardElement,
        view: &WhiteboardView,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = view.camera.zoom;
        let id = element.id;
        let Some(owner) = self.element_views_owner(view.id, id) else {
            return div().into_any_element();
        };
        let document = owner.database();
        let Some(database) = self.workspace.database(document) else {
            return self.render_far_title(element.frame, document, zoom, cx);
        };
        let shown_view = self.shown_view(owner, database);
        let info = self.workspace.info(document);
        let title = div()
            .flex_none()
            .h(px(theme::BOARD_DATABASE_TITLE_HEIGHT * zoom))
            .px(px(theme::BOARD_DATABASE_PADDING * zoom))
            .flex()
            .items_center()
            .gap(px(8. * zoom))
            .text_size(px(18. * zoom))
            .line_height(px(24. * zoom))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_none().child(displayed_icon(info)))
            .child(self.render_shown_title(id, document, view, cx));
        let views = self.workspace.views(owner).unwrap_or(database.views());
        let tabs = div()
            .flex_none()
            .h(px(theme::BOARD_DATABASE_TABS_HEIGHT * zoom))
            .px(px(theme::BOARD_DATABASE_PADDING * zoom))
            .flex()
            .items_center()
            .gap(px(4. * zoom))
            .children(views.iter().map(|tab_view| {
                let is_shown = tab_view.id == shown_view.id;
                div()
                    .relative()
                    .flex_none()
                    .h(px(26. * zoom))
                    .px(px(8. * zoom))
                    .flex()
                    .items_center()
                    .gap(px(5. * zoom))
                    .rounded(px(6. * zoom))
                    .when(is_shown, |tab| tab.bg(theme::palette(cx).hover))
                    .child(
                        svg()
                            .path(layout_icon_path(tab_view.layout))
                            .size(px(14. * zoom))
                            .text_color(theme::palette(cx).text),
                    )
                    .child(
                        div()
                            .whitespace_nowrap()
                            .font_weight(FontWeight::MEDIUM)
                            .child(tab_view.name.clone()),
                    )
                    .child(view.content_target(id, ContentPart::Tab(tab_view.id)))
            }));
        let room = CanvasRect::new(
            element.frame.origin,
            atelier_core::CanvasSize::new(
                element.frame.size.width,
                (element.frame.size.height
                    - theme::BOARD_DATABASE_TITLE_HEIGHT
                    - theme::BOARD_DATABASE_TABS_HEIGHT)
                    .max(1.),
            ),
        );
        let content = DatabaseContent {
            element: id,
            owner,
            shown_view,
            view,
            room_width: room.size.width,
            room_height: room.size.height,
            zoom,
        };
        let rows = match shown_view.layout {
            ViewLayout::Board { .. } => self
                .render_read_columns(&content, cx)
                .unwrap_or_else(|| self.render_read_table(&content, cx)),
            ViewLayout::Gallery => self.render_read_gallery(&content, cx),
            _ => self.render_read_table(&content, cx),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(theme::BOARD_PAGE_TEXT_SIZE * zoom))
            .line_height(px(theme::BOARD_PAGE_TEXT_SIZE * 1.4 * zoom))
            .child(title)
            .child(tabs)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .child(rows),
            )
            .into_any_element()
    }

    /// The rows of a table view: only those on screen are drawn.
    fn render_read_table(
        &self,
        content: &DatabaseContent<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(database) = self.workspace.database(content.owner.database()) else {
            return div().into_any_element();
        };
        let zoom = content.zoom;
        let row_height = theme::BOARD_DATABASE_ROW_HEIGHT;
        let padding = theme::BOARD_DATABASE_PADDING;
        let columns: Vec<(&Property, f32)> = database
            .source()
            .shown_properties(content.shown_view)
            .map(|property| {
                let width = content
                    .shown_view
                    .column_width(property.id)
                    .unwrap_or(theme::BOARD_DATABASE_CARD_WIDTH);
                (property, width)
            })
            .collect();
        let rows = self.shown_rows(content.owner);
        let table_width: f32 = columns.iter().map(|(_, width)| width).sum();
        // One more line: the names of the columns.
        let table_height = (rows.len() + 1) as f32 * row_height + padding;
        content.view.note_content_size(
            content.element,
            point(
                table_width + 2. * padding - content.room_width,
                table_height - content.room_height,
            ),
        );
        let offset = content.view.content_offset(content.element);
        let first = (offset.y / row_height) as usize;
        let count = (content.room_height / row_height) as usize + 2;
        let (stroke, muted) = {
            let palette = theme::palette(cx);
            (palette.stroke, palette.text_muted)
        };
        let line = |top: f32| {
            div()
                .absolute()
                .top(px(top * zoom))
                .left(px((padding - offset.x) * zoom))
                .w(px(table_width * zoom))
                .h(px(row_height * zoom))
                .flex()
                .border_b_1()
                .border_color(stroke)
        };
        let cell = |width: f32| {
            div()
                .flex_none()
                .w(px(width * zoom))
                .h_full()
                .px(px(6. * zoom))
                .flex()
                .items_center()
                .gap(px(4. * zoom))
                .overflow_hidden()
                .whitespace_nowrap()
        };
        let mut lines: Vec<AnyElement> = Vec::with_capacity(count + 1);
        for (index, &row) in rows.iter().enumerate().skip(first).take(count) {
            let info = self.workspace.info(row);
            let values = self.workspace.property_values(row);
            let cells = columns.iter().map(|(property, width)| {
                if property.kind == PropertyType::Title {
                    return cell(*width)
                        .child(div().flex_none().child(displayed_icon(info)))
                        .child(
                            div().min_w_0().truncate().child(
                                displayed_title(info.map_or("", |info| info.title.as_str()))
                                    .to_string(),
                            ),
                        );
                }
                let value =
                    values.and_then(|values| database.source().visible_value(values, property.id));
                cell(*width).children(
                    shown_value(property, value).map(|value| render_shown_value(value, zoom, cx)),
                )
            });
            lines.push(
                line((index + 1) as f32 * row_height - offset.y)
                    .debug_selector(move || format!("board-database-row-{index}"))
                    .children(cells.collect::<Vec<_>>())
                    .child(
                        content
                            .view
                            .content_target(content.element, ContentPart::Row(row)),
                    )
                    .into_any_element(),
            );
        }
        // The names stay at the top, over the rows that scroll under them.
        let names = line(0.)
            .bg(theme::palette(cx).page)
            .text_color(muted)
            .children(
                columns
                    .iter()
                    .map(|(property, width)| cell(*width).child(property.name.clone())),
            );
        div()
            .size_full()
            .relative()
            .children(lines)
            .child(names)
            .into_any_element()
    }

    /// The columns of a board view; `None` when it groups by nothing.
    fn render_read_columns(
        &self,
        content: &DatabaseContent<'_>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let columns = self.shown_board_columns(content.owner)?;
        let database = self.workspace.database(content.owner.database())?;
        let zoom = content.zoom;
        let padding = theme::BOARD_DATABASE_PADDING;
        let gap = 10.;
        let width = theme::BOARD_DATABASE_CARD_WIDTH + 2. * gap;
        let ViewLayout::Board { group_by } = content.shown_view.layout else {
            return None;
        };
        let grouping = group_by.and_then(|property| database.source().property(property));
        let offset = content.view.content_offset(content.element);
        let tallest = columns
            .iter()
            .map(|column| column.rows.len().min(MAX_SHOWN_CARDS))
            .max()
            .unwrap_or(0);
        let card_height = read_card_height(MAX_CARD_VALUES);
        content.view.note_content_size(
            content.element,
            point(
                columns.len() as f32 * (width + gap) + 2. * padding - content.room_width,
                40. + tallest as f32 * (card_height + gap) + padding - content.room_height,
            ),
        );
        let drawn = columns.iter().enumerate().map(|(index, column)| {
            let option = column
                .option
                .and_then(|option| find_option(&grouping?.kind, option));
            let (name, color) = option.map_or(("No status".to_string(), None), |(name, color)| {
                (name.to_string(), Some(color))
            });
            let color = self.board_column_colour(content.owner, color);
            let cards = column
                .rows
                .iter()
                .take(MAX_SHOWN_CARDS)
                .enumerate()
                .filter_map(|(card_index, &row)| {
                    let top = 40. + card_index as f32 * (card_height + gap) - offset.y;
                    (top + card_height > 0. && top < content.room_height).then(|| {
                        self.render_read_card(content, row, cx)
                            .absolute()
                            .top(px(top * zoom))
                            .left(px(gap * zoom))
                    })
                })
                .collect::<Vec<_>>();
            div()
                .absolute()
                .top_0()
                .bottom(px(padding * zoom))
                .left(px(
                    (padding + index as f32 * (width + gap) - offset.x) * zoom
                ))
                .w(px(width * zoom))
                .rounded(px(8. * zoom))
                .overflow_hidden()
                .bg(theme::palette(cx).option_group_background(color))
                .children(cards)
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(px(36. * zoom))
                        .px(px(gap * zoom))
                        .flex()
                        .items_center()
                        .gap(px(6. * zoom))
                        .child(render_shown_value(
                            ShownValue::Options(vec![(
                                name,
                                color.unwrap_or(OptionColor::Default),
                            )]),
                            zoom,
                            cx,
                        ))
                        .child(
                            div()
                                .text_color(theme::palette(cx).text_muted)
                                .child(column.rows.len().to_string()),
                        ),
                )
        });
        Some(
            div()
                .size_full()
                .relative()
                .children(drawn.collect::<Vec<_>>())
                .into_any_element(),
        )
    }

    /// The cards of a gallery view, in lines.
    fn render_read_gallery(
        &self,
        content: &DatabaseContent<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let zoom = content.zoom;
        let padding = theme::BOARD_DATABASE_PADDING;
        let gap = 12.;
        let card_width = theme::BOARD_DATABASE_CARD_WIDTH;
        let card_height = read_card_height(MAX_CARD_VALUES);
        let per_line =
            (((content.room_width - 2. * padding + gap) / (card_width + gap)) as usize).max(1);
        let rows = self.shown_rows(content.owner);
        let shown = rows.len().min(MAX_SHOWN_CARDS);
        let line_count = shown.div_ceil(per_line);
        content.view.note_content_size(
            content.element,
            point(
                0.,
                line_count as f32 * (card_height + gap) + padding - content.room_height,
            ),
        );
        let offset = content.view.content_offset(content.element);
        let cards: Vec<_> = rows
            .iter()
            .take(shown)
            .enumerate()
            .filter_map(|(index, &row)| {
                let top = (index / per_line) as f32 * (card_height + gap) - offset.y;
                let left = padding + (index % per_line) as f32 * (card_width + gap);
                (top + card_height > 0. && top < content.room_height).then(|| {
                    self.render_read_card(content, row, cx)
                        .absolute()
                        .top(px(top * zoom))
                        .left(px(left * zoom))
                })
            })
            .collect();
        div()
            .size_full()
            .relative()
            .children(cards)
            .into_any_element()
    }

    /// A row as a card: its title and its first values.
    fn render_read_card(
        &self,
        content: &DatabaseContent<'_>,
        row: DocumentId,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let zoom = content.zoom;
        let info = self.workspace.info(row);
        let values = self.workspace.property_values(row);
        let lines: Vec<AnyElement> = self
            .workspace
            .database(content.owner.database())
            .map(|database| {
                database
                    .source()
                    .shown_properties(content.shown_view)
                    .filter(|property| property.kind != PropertyType::Title)
                    .filter_map(|property| {
                        let value = values.and_then(|values| {
                            database.source().visible_value(values, property.id)
                        });
                        shown_value(property, value)
                    })
                    .take(MAX_CARD_VALUES)
                    .map(|value| {
                        div()
                            .h(px(CARD_LINE_HEIGHT * zoom))
                            .flex()
                            .items_center()
                            .gap(px(4. * zoom))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(render_shown_value(value, zoom, cx))
                            .into_any_element()
                    })
                    .collect()
            })
            .unwrap_or_default();
        div()
            .w(px(theme::BOARD_DATABASE_CARD_WIDTH * zoom))
            .h(px(read_card_height(MAX_CARD_VALUES) * zoom))
            .p(px(CARD_PADDING * zoom))
            .rounded(px(8. * zoom))
            .bg(theme::palette(cx).surface)
            .border_1()
            .border_color(theme::palette(cx).stroke)
            .overflow_hidden()
            .child(
                div()
                    .h(px(CARD_LINE_HEIGHT * zoom))
                    .flex()
                    .items_center()
                    .gap(px(6. * zoom))
                    .font_weight(FontWeight::MEDIUM)
                    .child(div().flex_none().child(displayed_icon(info)))
                    .child(div().min_w_0().truncate().child(
                        displayed_title(info.map_or("", |info| info.title.as_str())).to_string(),
                    )),
            )
            .children(lines)
            .child(
                content
                    .view
                    .content_target(content.element, ContentPart::Row(row)),
            )
    }
}

/// Space inside a card of a database shown on a board, and the height of
/// each of its lines.
const CARD_PADDING: f32 = 10.;
const CARD_LINE_HEIGHT: f32 = 24.;

/// How tall a card is with `value_count` values.
fn read_card_height(value_count: usize) -> f32 {
    2. * CARD_PADDING + (1 + value_count) as f32 * CARD_LINE_HEIGHT
}

/// What the drawing of a database's rows needs to know.
struct DatabaseContent<'view> {
    element: ElementId,
    owner: ViewsOwner,
    shown_view: &'view View,
    view: &'view WhiteboardView,
    /// The room under the tabs, in canvas units.
    room_width: f32,
    room_height: f32,
    zoom: f32,
}

/// A line with an icon and a name: a page, a database or a file inside a
/// page.
fn row_of_document(icon: AnyElement, name: String, zoom: f32) -> AnyElement {
    div()
        .py(px(3. * zoom))
        .flex()
        .items_center()
        .gap(px(6. * zoom))
        .child(div().flex_none().child(icon))
        .child(div().min_w_0().truncate().child(name))
        .into_any_element()
}

/// A value at the board's zoom.
fn render_shown_value(value: ShownValue, zoom: f32, cx: &gpui::App) -> AnyElement {
    match value {
        ShownValue::Text(text) => div().min_w_0().truncate().child(text).into_any_element(),
        ShownValue::Options(options) => div()
            .flex()
            .gap(px(4. * zoom))
            .children(options.into_iter().map(|(name, color)| {
                let (background, text_color) = theme::palette(cx).option_colors(color);
                div()
                    .flex_none()
                    .px(px(6. * zoom))
                    .rounded(px(5. * zoom))
                    .bg(background)
                    .text_color(text_color)
                    .whitespace_nowrap()
                    .child(name)
            }))
            .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::TextMark;

    use super::*;

    #[test]
    fn a_mention_reads_as_the_title_of_its_page() {
        let mut block = Block::new(
            BlockKind::Paragraph,
            format!("See {INLINE_OBJECT_CHARACTER} now"),
        );
        let object = 4..4 + INLINE_OBJECT_CHARACTER.len_utf8();
        block.marks = vec![
            TextMark::new(
                object.clone(),
                TextStyle::Mention {
                    page: DocumentId::new(),
                },
            ),
            TextMark::new(object.end + 1..object.end + 4, TextStyle::Bold),
        ];
        let colour = gpui::black();
        let (text, highlights) = readable_text(
            &block,
            |_| "Kyoto".to_string(),
            |_, _| "Trip - Start".to_string(),
            colour,
            colour,
        );
        assert_eq!(text, "See Kyoto now");
        let bold: Vec<&str> = highlights
            .iter()
            .filter(|(_, look)| look.font_weight == Some(FontWeight::BOLD))
            .map(|(range, _)| &text[range.clone()])
            .collect();
        assert_eq!(bold, ["now"]);
    }
}
