//! Images shown from a web address (`BlockKind::LinkedImage`, ADR 0080).
//!
//! - **Adding one**: `/image from link` opens a small field to paste the
//!   address; pasting the address of an image (`.png`, `.jpg`, `.gif`…)
//!   in an empty paragraph shows the image at once. The address is
//!   checked by the core (`check_image_address`).
//! - **Showing one**: the light copy kept in the workspace is drawn
//!   first; when the image arrives from the web it replaces it. With a
//!   full-size copy kept, the block never goes to the web. A page that
//!   shows a linked image asks for it once per session: the pictures
//!   fetched are kept in memory, the last [`WEB_COPIES_KEPT`] of them.
//! - **The light copy** is made the first time an image loads: at most
//!   [`LIGHT_COPY_LONG_SIDE`] pixels on its longer side, a JPEG (a PNG if
//!   the picture has transparency), then kept as an image of the workspace.
//! - **Off the web**: the device's preference "linked images from the
//!   web" (Settings) turns every request off; the light copies show.
//! - **Keeping the full size**: the block menu keeps the original in the
//!   workspace ("Keep full-size copy") or lets it go ("Use light copy
//!   only"); the preference "keep full-size copies" does it for every
//!   image as it loads.
//!
//! The network is only reached through [`NetworkClient::fetch_image`], on
//! the background threads, never while drawing.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use atelier_core::{
    AssetId, BlockId, BlockKind, Caret, DocumentId, EditKind, ImageKind, MAX_IMAGE_BYTES,
    check_image_address, image_address_in_text, image_size,
};
use gpui::{
    AnyElement, Context, CursorStyle, Pixels, Point, RenderImage, anchored, deferred, div, point,
    prelude::*, px,
};
use image::{DynamicImage, ImageDecoder, ImageReader};

use super::Editor;
use super::decoded_images::{ImageUse, decode_copy};
use super::text_field::TextField;
use super::updates_settings::choice_row;
use crate::network::NetworkClient;
use crate::preferences::DevicePreferences;
use crate::theme;

/// How many pictures fetched from the web the editor keeps in memory,
/// about 6 MB each: the last drawn stay.
const WEB_COPIES_KEPT: usize = 12;
/// The longer side of a light copy, in pixels: sharp on a Retina screen
/// at the width of a page.
const LIGHT_COPY_LONG_SIDE: u32 = 1600;
/// The quality of a light copy written as a JPEG.
const LIGHT_COPY_JPEG_QUALITY: u8 = 80;

/// Where a picture fetched from the web goes once it arrives.
#[derive(Clone, Copy, Debug)]
struct LoadTarget {
    /// The page whose block asked for it.
    page: DocumentId,
    /// The block, found again by id: it may have moved meanwhile.
    block: BlockId,
    /// The transfer shown in the status bar when the user asked for this
    /// load ("Keep full-size copy"): its end says the result in a toast.
    announce: Option<u64>,
}

/// A picture fetched from the web, decoded off the interface's thread.
struct WebLoad {
    /// What is drawn.
    copy: RenderImage,
    /// The picture's size in pixels.
    natural_size: (u32, u32),
    /// The light copy to keep in the workspace, when the block has none.
    light_copy: Option<Vec<u8>>,
    /// The original, when it is to be kept in the workspace.
    original: Option<Vec<u8>>,
}

/// What the editor knows of one address.
enum WebImage {
    /// Being fetched.
    Loading,
    /// In memory, ready to draw.
    Loaded {
        copy: Arc<RenderImage>,
        natural_size: (u32, u32),
    },
    /// The last try failed, with the reason shown to the user.
    Failed(String),
}

/// The pictures fetched from the web in this session, by address.
#[derive(Default)]
pub(super) struct WebImages {
    entries: HashMap<String, WebImage>,
    /// The loaded addresses, the oldest first.
    loaded_order: Vec<String>,
}

impl WebImages {
    /// The picture of `address` and its size, once loaded.
    fn loaded(&self, address: &str) -> Option<(Arc<RenderImage>, (u32, u32))> {
        match self.entries.get(address) {
            Some(WebImage::Loaded { copy, natural_size }) => Some((copy.clone(), *natural_size)),
            _ => None,
        }
    }

    /// Why the last try at `address` failed, if it did.
    fn failure(&self, address: &str) -> Option<&str> {
        match self.entries.get(address) {
            Some(WebImage::Failed(reason)) => Some(reason),
            _ => None,
        }
    }

    /// Keeps a loaded picture, and gives back the ones pushed out.
    fn keep(
        &mut self,
        address: String,
        copy: Arc<RenderImage>,
        natural_size: (u32, u32),
    ) -> Vec<Arc<RenderImage>> {
        self.loaded_order.retain(|loaded| *loaded != address);
        self.loaded_order.push(address.clone());
        self.entries
            .insert(address, WebImage::Loaded { copy, natural_size });
        let mut pushed_out = Vec::new();
        while self.loaded_order.len() > WEB_COPIES_KEPT {
            let oldest = self.loaded_order.remove(0);
            if let Some(WebImage::Loaded { copy, .. }) = self.entries.remove(&oldest) {
                pushed_out.push(copy);
            }
        }
        pushed_out
    }
}

/// The field to paste an image's address in, while it is open.
pub(super) struct ImageLinkEditor {
    /// The empty paragraph the image takes the place of.
    block_index: usize,
    /// The image block the address replaces ("Replace image"), if it is
    /// not a new block.
    replacing: Option<BlockId>,
    /// The address being typed.
    pub(super) field: TextField,
    /// Where the field opens, in the window.
    position: Point<Pixels>,
}

/// A light copy of `bytes`, never heavier than `bytes` themselves: the picture turned the way the camera says,
/// at most [`LIGHT_COPY_LONG_SIDE`] pixels on its longer side, written as a
/// JPEG, or as a PNG when it has transparency. `None` if it can't be
/// decoded.
pub(super) fn light_copy(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        picture.apply_orientation(orientation);
    }
    if picture.width().max(picture.height()) > LIGHT_COPY_LONG_SIDE {
        picture = picture.resize(
            LIGHT_COPY_LONG_SIDE,
            LIGHT_COPY_LONG_SIDE,
            image::imageops::FilterType::Lanczos3,
        );
    }
    let mut written = Vec::new();
    if picture.color().has_alpha() {
        picture
            .write_to(&mut Cursor::new(&mut written), image::ImageFormat::Png)
            .ok()?;
    } else {
        let rgb = picture.into_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut written, LIGHT_COPY_JPEG_QUALITY)
            .encode_image(&rgb)
            .ok()?;
    }
    // Already well compressed (or tiny): the original is lighter than
    // anything made from it, so it is the light copy. Nothing is said.
    if written.len() >= bytes.len() {
        return Some(bytes.to_vec());
    }
    Some(written)
}

impl Editor {
    // --- Adding ---------------------------------------------------------------

    /// `/image from link`: opens the field for the address, under the
    /// block, which takes the image's place.
    pub(super) fn open_image_link_editor(&mut self, block_index: usize, cx: &mut Context<Self>) {
        self.close_fields(cx);
        let position = self.field_position_below(block_index, 0);
        self.image_link_editor = Some(ImageLinkEditor {
            block_index,
            replacing: None,
            field: TextField::new(""),
            position,
        });
        cx.notify();
    }

    /// "Replace image" on a linked image: the same field, under the block,
    /// for the address that takes the block's place.
    pub(super) fn open_image_link_editor_to_replace(
        &mut self,
        block_index: usize,
        cx: &mut Context<Self>,
    ) {
        let block = self.page().blocks[block_index].id;
        self.open_image_link_editor(block_index, cx);
        if let Some(editor) = &mut self.image_link_editor {
            editor.replacing = Some(block);
        }
    }

    /// Enter in the field: the image is placed, or the address is refused
    /// with the reason.
    pub(super) fn apply_image_link(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.image_link_editor.take() else {
            return;
        };
        let typed = editor.field.text().trim().to_string();
        if typed.is_empty() {
            return cx.notify();
        }
        let address = if typed.contains("://") {
            typed
        } else {
            format!("https://{typed}")
        };
        match (check_image_address(&address), editor.replacing) {
            (Ok(address), Some(block)) => {
                self.start_undo_step(EditKind::Other);
                let page = self.pane.shown_page;
                self.workspace.edit_page(page, |page| {
                    page.replace_with_linked_image(block, &address).ok();
                });
            }
            (Ok(address), None) => self.place_linked_image(editor.block_index, &address, cx),
            (Err(error), _) => self.show_notice(error.to_string()),
        }
        cx.notify();
    }

    /// Escape, or a click elsewhere. Returns `false` when it wasn't open.
    pub(super) fn close_image_link_editor(&mut self, cx: &mut Context<Self>) -> bool {
        if self.image_link_editor.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Pasting: an image's address alone in the clipboard, with the cursor
    /// in an empty paragraph, becomes a linked image block. Returns `false`
    /// (changing nothing) otherwise: over selected text it is a link, in
    /// other text it is text.
    pub(super) fn paste_image_address(
        &mut self,
        pasted_text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let block_index = self.pane.caret.block;
        let block = &self.page().blocks[block_index];
        if self.pane.block_selection.is_some()
            || block.kind != BlockKind::Paragraph
            || !block.text.is_empty()
        {
            return false;
        }
        let Some(address) = image_address_in_text(pasted_text) else {
            return false;
        };
        self.place_linked_image(block_index, &address, cx);
        true
    }

    /// Puts a linked image for `address` at `block_index` (an empty
    /// paragraph is replaced, anything else is kept and the image goes
    /// below), as one undo step, and the cursor in the text below it.
    pub(super) fn place_linked_image(
        &mut self,
        block_index: usize,
        address: &str,
        cx: &mut Context<Self>,
    ) {
        self.close_fields(cx);
        self.start_undo_step(EditKind::Other);
        let block_index = block_index.min(self.page().blocks.len() - 1);
        let placed = self.edit_page(|page| {
            let index = page.place_linked_image_block(block_index, address).ok()?;
            match page.blocks.get(index + 1) {
                Some(next) if next.kind.has_text() => Some(Caret::new(index + 1, 0)),
                _ => page.insert_block_after(index, BlockKind::Paragraph),
            }
        });
        if let Some(caret) = placed {
            self.set_caret(caret, cx);
        }
        cx.notify();
    }

    // --- Loading --------------------------------------------------------------

    /// Called for each linked image block the page's list draws: makes
    /// sure what it shows is being read, and asks the web for the image
    /// when it has to.
    pub(super) fn keep_linked_image_ready(&mut self, block_index: usize, cx: &mut Context<Self>) {
        let page = self.page().id;
        let block = &self.page().blocks[block_index];
        let BlockKind::LinkedImage { preview, full } = block.kind else {
            return;
        };
        let (address, block_id) = (block.text.clone(), block.id);
        if let Some(full) = full {
            return self.keep_image_decoded(full, ImageUse::Block, cx);
        }
        if self.web_images.loaded(&address).is_none()
            && let Some(preview) = preview
        {
            self.keep_image_decoded(preview, ImageUse::Block, cx);
        }
        if self.linked_images_from_web && !self.web_images.entries.contains_key(&address) {
            let target = LoadTarget {
                page,
                block: block_id,
                announce: None,
            };
            self.load_web_image(address, target, preview.is_none(), false, cx);
        }
    }

    /// Fetches `address` off the interface's thread, decodes it, and
    /// makes its light copy when `make_light_copy` (and keeps the original
    /// in the workspace when `keep_original`, or when the preference says
    /// so).
    fn load_web_image(
        &mut self,
        address: String,
        target: LoadTarget,
        make_light_copy: bool,
        keep_original: bool,
        cx: &mut Context<Self>,
    ) {
        self.web_images
            .entries
            .insert(address.clone(), WebImage::Loading);
        let keep_original = keep_original || self.keep_full_size_images;
        let fetched_address = address.clone();
        let loading = cx.background_executor().spawn(async move {
            let bytes = NetworkClient::new()
                .fetch_image(&fetched_address, MAX_IMAGE_BYTES as u64)
                .map_err(|error| error.to_string())?;
            if ImageKind::of(&bytes).is_none() {
                return Err("there is no image at this address".to_string());
            }
            let copy = decode_copy(&bytes, ImageUse::Block)
                .ok_or_else(|| "this image can't be read".to_string())?;
            Ok(WebLoad {
                copy,
                natural_size: image_size(&bytes).unwrap_or((0, 0)),
                light_copy: if make_light_copy {
                    light_copy(&bytes)
                } else {
                    None
                },
                original: keep_original.then_some(bytes),
            })
        });
        cx.spawn(async move |editor, cx| {
            let loaded = loading.await;
            editor
                .update(cx, |editor, cx| {
                    editor.web_image_arrived(address, target, loaded, cx);
                })
                .ok();
        })
        .detach();
    }

    /// A fetched picture came back, or failed: it is kept for drawing,
    /// and the block gets the copies made from it.
    fn web_image_arrived(
        &mut self,
        address: String,
        target: LoadTarget,
        loaded: Result<WebLoad, String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(transfer) = target.announce {
            self.end_transfer(transfer);
            match &loaded {
                Ok(_) => self.show_toast("Full-size copy kept", None, cx),
                Err(reason) => {
                    self.show_notice(format!("The full-size image wasn't kept: {reason}"));
                }
            }
        }
        match loaded {
            Err(reason) => {
                log::info!("a linked image wasn't loaded: {reason}");
                self.web_images
                    .entries
                    .insert(address, WebImage::Failed(reason));
            }
            Ok(load) => {
                let pushed_out =
                    self.web_images
                        .keep(address, Arc::new(load.copy), load.natural_size);
                self.decoded_images.forget_copies(pushed_out);
                self.keep_copies_of_linked_image(target, load.light_copy, load.original);
            }
        }
        cx.notify();
    }

    /// Keeps `light_copy` and `original` in the workspace and records them
    /// in the block `target`, if it is still there.
    fn keep_copies_of_linked_image(
        &mut self,
        target: LoadTarget,
        light_copy: Option<Vec<u8>>,
        original: Option<Vec<u8>>,
    ) {
        let [light, full] = [light_copy, original].map(|bytes| {
            bytes.and_then(|bytes| match self.workspace.add_image(bytes) {
                Ok(image) => Some(image),
                Err(error) => {
                    log::warn!("a copy of a linked image wasn't kept: {error}");
                    None
                }
            })
        });
        if light.is_none() && full.is_none() {
            return;
        }
        self.workspace.edit_page(target.page, |page| {
            let Some(index) = page
                .blocks
                .iter()
                .position(|block| block.id == target.block)
            else {
                return;
            };
            if let Some(light) = light {
                page.set_linked_image_preview(index, light);
            }
            if let Some(full) = full {
                page.set_linked_image_full(index, Some(full));
            }
        });
    }

    /// Click on the frame of an image that couldn't be loaded: tries again.
    fn retry_linked_image(&mut self, address: &str, cx: &mut Context<Self>) {
        self.web_images.entries.remove(address);
        cx.notify();
    }

    // --- Keeping the full size --------------------------------------------------

    /// The linked image block the block menu acts on: the only selected
    /// block, if it is one.
    pub(super) fn selected_linked_image(&self) -> Option<(usize, Option<AssetId>)> {
        let group = self.selected_group()?;
        if group.len() != 1 {
            return None;
        }
        match self.page().blocks[group.start].kind {
            BlockKind::LinkedImage { full, .. } => Some((group.start, full)),
            _ => None,
        }
    }

    /// "Keep full-size copy": fetches the original again and keeps it in
    /// the workspace; the block then shows it and never goes to the web.
    pub(super) fn keep_full_size_copy(&mut self, block_index: usize, cx: &mut Context<Self>) {
        let block = &self.page().blocks[block_index];
        let BlockKind::LinkedImage { preview, .. } = block.kind else {
            return;
        };
        let (page, block_id, address) = (self.page().id, block.id, block.text.clone());
        let transfer = self.begin_transfer("Keeping the full-size image…", cx);
        let target = LoadTarget {
            page,
            block: block_id,
            announce: Some(transfer),
        };
        self.load_web_image(address, target, preview.is_none(), true, cx);
    }

    /// "Use light copy only": forgets the full-size copy. The workspace
    /// frees it when the app quits (ADR 0022), unless something shows it.
    pub(super) fn release_full_size_copy(&mut self, block_index: usize, cx: &mut Context<Self>) {
        self.start_undo_step(EditKind::Other);
        self.edit_page(|page| page.set_linked_image_full(block_index, None));
        self.show_toast("Using the light copy only", None, cx);
        cx.notify();
    }

    // --- Drawing --------------------------------------------------------------

    /// A linked image block: the full-size copy if the workspace keeps
    /// one, else the picture from the web once it arrived, else the light
    /// copy. An image that can't be loaded and has no copy says so; a click
    /// tries again.
    pub(super) fn render_linked_image_block(
        &self,
        block_index: usize,
        preview: Option<AssetId>,
        full: Option<AssetId>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let address = self.page().blocks[block_index].text.clone();
        let web = if full.is_none() && self.linked_images_from_web {
            self.web_images.loaded(&address)
        } else {
            None
        };
        let (copy, natural_size) = match (full, web, preview) {
            (Some(full), _, _) => (
                self.decoded_images.copy(full, ImageUse::Block),
                self.decoded_images.natural_size(full),
            ),
            (None, Some((copy, natural_size)), _) => (Some(copy), Some(natural_size)),
            (None, None, Some(preview)) => (
                self.decoded_images.copy(preview, ImageUse::Block),
                self.decoded_images.natural_size(preview),
            ),
            (None, None, None) => (None, None),
        };
        let failure = if copy.is_none() {
            self.web_images.failure(&address).map(str::to_string)
        } else {
            None
        };
        let Some(failure) = failure else {
            return self.render_image_frame(block_index, copy, natural_size, None, cx);
        };
        let placeholder = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.))
            .text_color(theme::palette(cx).text_muted)
            .child(div().text_size(px(14.)).child("Can't load this image"))
            .child(
                div()
                    .text_size(px(12.))
                    .child(format!("{failure} · click to try again")),
            )
            .into_any_element();
        div()
            .id(("linked-image-failed", block_index))
            .debug_selector(move || format!("linked-image-failed-{block_index}"))
            .cursor(CursorStyle::PointingHand)
            .child(self.render_image_frame(block_index, None, None, Some(placeholder), cx))
            .on_click(cx.listener(move |editor, _, _, cx| {
                editor.retry_linked_image(&address, cx);
            }))
            .into_any_element()
    }

    /// The "Linked images" section of Settings: two choices of this device.
    pub(super) fn render_linked_image_rows(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (from_web, keep_full_size) = (self.linked_images_from_web, self.keep_full_size_images);
        let (editor, other_editor) = (cx.entity(), cx.entity());
        div()
            .id("settings-linked-images")
            .debug_selector(|| "settings-linked-images".to_string())
            .mt(px(12.))
            .pt(px(12.))
            .border_t_1()
            .border_color(theme::palette(cx).stroke)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().child("Linked images"))
            .child(choice_row(
                "Load from the web",
                "Off: only the saved copies show, and nothing is requested",
                [("On", true), ("Off", false)],
                from_web,
                "settings-linked-images-from-web",
                move |from_web, cx: &mut gpui::App| {
                    editor.update(cx, |editor, cx| {
                        editor.linked_images_from_web = from_web;
                        editor.save_linked_image_preferences();
                        cx.notify();
                    });
                },
                cx,
            ))
            .child(choice_row(
                "Keep full-size copies",
                "Keep the original of every linked image in the workspace",
                [("On", true), ("Off", false)],
                keep_full_size,
                "settings-linked-images-keep-full-size",
                move |keep_full_size, cx: &mut gpui::App| {
                    other_editor.update(cx, |editor, cx| {
                        editor.keep_full_size_images = keep_full_size;
                        editor.save_linked_image_preferences();
                        cx.notify();
                    });
                },
                cx,
            ))
    }

    /// Remembers the two choices about linked images on this device. A
    /// failed save is only logged: the choices apply until the app closes.
    fn save_linked_image_preferences(&self) {
        let Some(preferences_file) = &self.preferences_file else {
            return;
        };
        let preferences = DevicePreferences {
            linked_images_from_web: self.linked_images_from_web,
            keep_full_size_images: self.keep_full_size_images,
            ..preferences_file.load()
        };
        if let Err(error) = preferences_file.save(preferences) {
            log::warn!("the device's preferences weren't saved: {error}");
        }
    }

    /// The field to paste an address in, when open.
    pub(super) fn render_image_link_editor(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.image_link_editor.as_ref()?;
        let field = editor.field.render(
            div()
                .flex()
                .items_center()
                .h(px(30.))
                .px(px(8.))
                .mx(px(4.))
                .rounded(px(4.))
                .bg(theme::palette(cx).hover)
                .overflow_hidden(),
            "Paste the address of an image…",
            cx,
        );
        Some(
            deferred(
                anchored()
                    .position(point(editor.position.x, editor.position.y))
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        self.menu_panel("image-link-editor", cx)
                            .w(px(360.))
                            .pt(px(4.))
                            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                                editor.close_image_link_editor(cx);
                            }))
                            .child(field)
                            .child(
                                div()
                                    .px(px(10.))
                                    .pt(px(4.))
                                    .text_size(px(12.))
                                    .text_color(theme::palette(cx).text_muted)
                                    .child("Enter to add · Esc to cancel"),
                            ),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{ClipboardItem, Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::test_support::open_editor;
    use crate::editor::whiteboard_clipboard::tests::small_image;

    const ADDRESS: &str = "https://images.example.com/cat.png";
    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "Trip", 0),
        (BlockKind::Paragraph, "", 0),
        (BlockKind::Paragraph, "some text", 0),
    ];

    /// An editor on `PAGE` that never goes to the web: the tests run
    /// without a network.
    fn offline_editor(
        cx: &mut TestAppContext,
        caret: Caret,
    ) -> (Entity<Editor>, &mut VisualTestContext) {
        let (editor, cx) = open_editor(cx, PAGE, caret);
        editor.update(cx, |editor, _| editor.linked_images_from_web = false);
        (editor, cx)
    }

    fn photo(width: u32, height: u32, with_transparency: bool) -> Vec<u8> {
        let mut bytes = Vec::new();
        if with_transparency {
            image::RgbaImage::from_pixel(width, height, image::Rgba([200, 80, 80, 100]))
                .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
                .unwrap();
        } else {
            image::RgbImage::from_pixel(width, height, image::Rgb([200, 80, 80]))
                .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
                .unwrap();
        }
        bytes
    }

    fn render_image(width: u32, height: u32) -> RenderImage {
        RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(
            width, height,
        ))])
    }

    #[test]
    fn a_big_photo_gets_a_light_copy_of_at_most_1600_pixels_as_a_jpeg() {
        let light = light_copy(&photo(3200, 1600, false)).unwrap();
        assert_eq!(ImageKind::of(&light), Some(ImageKind::Jpeg));
        assert_eq!(image_size(&light), Some((1600, 800)));
    }

    #[test]
    fn a_small_photo_keeps_its_size_and_transparency_keeps_a_png() {
        let small = light_copy(&photo(40, 30, false)).unwrap();
        assert_eq!(image_size(&small), Some((40, 30)));
        let transparent = light_copy(&photo(40, 30, true)).unwrap();
        assert_eq!(ImageKind::of(&transparent), Some(ImageKind::Png));
    }

    #[test]
    fn a_light_copy_is_never_heavier_than_the_original() {
        // An already tiny picture: re-encoding it would only make it grow.
        let tiny = photo(2, 2, false);
        let light = light_copy(&tiny).unwrap();
        assert!(light.len() <= tiny.len());
        // A flat picture compresses to less than its 80%-quality JPEG? Either
        // way, the lighter of the two is kept.
        let flat = photo(300, 200, false);
        assert!(light_copy(&flat).unwrap().len() <= flat.len());
    }

    #[test]
    fn something_that_is_not_an_image_has_no_light_copy() {
        assert_eq!(light_copy(b"not an image"), None);
    }

    #[test]
    fn only_the_last_pictures_from_the_web_are_kept_in_memory() {
        let mut images = WebImages::default();
        let mut pushed_out = 0;
        for number in 0..WEB_COPIES_KEPT + 3 {
            let copy = Arc::new(render_image(1, 1));
            pushed_out += images
                .keep(format!("https://example.com/{number}.png"), copy, (1, 1))
                .len();
        }
        assert_eq!(pushed_out, 3);
        assert!(images.loaded("https://example.com/0.png").is_none());
        assert!(images.loaded("https://example.com/3.png").is_some());
        assert_eq!(images.loaded_order.len(), WEB_COPIES_KEPT);
    }

    #[gpui::test]
    fn the_address_of_an_image_pasted_in_an_empty_paragraph_shows_it(cx: &mut TestAppContext) {
        let (editor, cx) = offline_editor(cx, Caret::new(1, 0));
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(format!(" {ADDRESS} "))));
        cx.simulate_keystrokes("secondary-v");
        editor.read_with(cx, |editor, _| {
            let block = &editor.page().blocks[1];
            assert_eq!(
                block.kind,
                BlockKind::LinkedImage {
                    preview: None,
                    full: None
                }
            );
            assert_eq!(block.text, ADDRESS);
            assert_eq!(editor.pane.caret, Caret::new(2, 0), "the text below");
            assert!(editor.web_images.entries.is_empty(), "nothing was asked");
        });
        // One undo step.
        cx.simulate_keystrokes("secondary-z");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].kind, BlockKind::Paragraph);
        });
    }

    #[gpui::test]
    fn an_address_pasted_in_text_or_not_an_image_stays_text(cx: &mut TestAppContext) {
        let (editor, cx) = offline_editor(cx, Caret::new(2, 9));
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(ADDRESS.into())));
        cx.simulate_keystrokes("secondary-v");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[2].text, format!("some text{ADDRESS}"));
            assert_eq!(editor.page().blocks[2].kind, BlockKind::Paragraph);
        });
        editor.update(cx, |editor, cx| editor.set_caret(Caret::new(1, 0), cx));
        cx.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string("https://example.com/page".into()))
        });
        cx.simulate_keystrokes("secondary-v");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].kind, BlockKind::Paragraph);
            assert_eq!(editor.page().blocks[1].text, "https://example.com/page");
        });
    }

    #[gpui::test]
    fn the_address_of_a_private_server_pasted_in_an_empty_paragraph_stays_text(
        cx: &mut TestAppContext,
    ) {
        let (editor, cx) = offline_editor(cx, Caret::new(1, 0));
        cx.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(
                "https://192.168.0.2/a.png".into(),
            ))
        });
        cx.simulate_keystrokes("secondary-v");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].kind, BlockKind::Paragraph);
        });
    }

    #[gpui::test]
    fn image_from_link_asks_for_an_address_and_places_the_image(cx: &mut TestAppContext) {
        let (editor, cx) = offline_editor(cx, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_image_link_editor(1, cx));
        editor.read_with(cx, |editor, _| assert!(editor.image_link_editor.is_some()));
        cx.simulate_input("images.example.com/cat.png");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert!(editor.image_link_editor.is_none());
            assert_eq!(editor.page().blocks[1].text, ADDRESS, "https:// is added");
            assert!(editor.page().blocks[1].kind.holds_address());
        });
    }

    #[gpui::test]
    fn an_address_that_is_refused_says_why_and_adds_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = offline_editor(cx, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_image_link_editor(1, cx));
        cx.simulate_input("http://images.example.com/cat.png");
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.page().blocks[1].kind, BlockKind::Paragraph);
            assert!(editor.notice.is_some());
        });
    }

    #[gpui::test]
    fn escape_closes_the_address_field_and_adds_nothing(cx: &mut TestAppContext) {
        let (editor, cx) = offline_editor(cx, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.open_image_link_editor(1, cx));
        cx.simulate_input("images.exam");
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| {
            assert!(editor.image_link_editor.is_none());
            assert_eq!(editor.page().blocks[1].kind, BlockKind::Paragraph);
        });
    }

    /// An editor whose page 1 is a linked image, with the cursor in the
    /// text below.
    fn editor_with_a_linked_image(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext) {
        let (editor, cx) = offline_editor(cx, Caret::new(1, 0));
        editor.update(cx, |editor, cx| editor.place_linked_image(1, ADDRESS, cx));
        (editor, cx)
    }

    fn target_of(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> LoadTarget {
        editor.read_with(cx, |editor, _| LoadTarget {
            page: editor.page().id,
            block: editor.page().blocks[1].id,
            announce: None,
        })
    }

    #[gpui::test]
    fn a_picture_that_arrives_gives_the_block_its_light_copy(cx: &mut TestAppContext) {
        let (editor, cx) = editor_with_a_linked_image(cx);
        let target = target_of(&editor, cx);
        editor.update(cx, |editor, cx| {
            let loaded = WebLoad {
                copy: render_image(2, 2),
                natural_size: (2, 2),
                light_copy: Some(small_image()),
                original: None,
            };
            editor.web_image_arrived(ADDRESS.into(), target, Ok(loaded), cx);
        });
        editor.read_with(cx, |editor, _| {
            let BlockKind::LinkedImage { preview, full } = editor.page().blocks[1].kind else {
                panic!("a linked image");
            };
            assert!(preview.is_some(), "the light copy is kept");
            assert!(full.is_none());
            assert!(editor.web_images.loaded(ADDRESS).is_some());
            assert_eq!(editor.page().block_assets(), [preview.unwrap()]);
        });
    }

    #[gpui::test]
    fn a_picture_that_arrives_after_its_block_moved_still_finds_it(cx: &mut TestAppContext) {
        let (editor, cx) = editor_with_a_linked_image(cx);
        let target = target_of(&editor, cx);
        // A paragraph is added above: the block's index changes, not its id.
        editor.update(cx, |editor, cx| {
            editor.edit_page(|page| page.insert_block_after(0, BlockKind::Paragraph));
            let loaded = WebLoad {
                copy: render_image(2, 2),
                natural_size: (2, 2),
                light_copy: Some(small_image()),
                original: None,
            };
            editor.web_image_arrived(ADDRESS.into(), target, Ok(loaded), cx);
        });
        editor.read_with(cx, |editor, _| {
            let linked = editor
                .page()
                .blocks
                .iter()
                .find(|block| block.kind.holds_address())
                .unwrap();
            assert!(matches!(
                linked.kind,
                BlockKind::LinkedImage {
                    preview: Some(_),
                    ..
                }
            ));
        });
    }

    #[gpui::test]
    fn a_failed_image_without_copy_says_so_and_a_click_tries_again(cx: &mut TestAppContext) {
        let (editor, cx) = editor_with_a_linked_image(cx);
        let target = target_of(&editor, cx);
        editor.update(cx, |editor, cx| {
            editor.web_image_arrived(ADDRESS.into(), target, Err("no connection".into()), cx);
        });
        cx.run_until_parked();
        let frame = cx
            .debug_bounds("linked-image-failed-1")
            .expect("the failure is drawn");
        cx.simulate_click(frame.center(), gpui::Modifiers::none());
        editor.read_with(cx, |editor, _| {
            assert!(
                !editor.web_images.entries.contains_key(ADDRESS),
                "forgotten, so the next frame asks again"
            );
        });
    }

    #[gpui::test]
    fn a_failure_is_not_shown_when_a_copy_can_be_drawn(cx: &mut TestAppContext) {
        let (editor, cx) = editor_with_a_linked_image(cx);
        let target = target_of(&editor, cx);
        editor.update(cx, |editor, cx| {
            let image = editor.workspace.add_image(small_image()).unwrap();
            editor.edit_page(|page| page.set_linked_image_preview(1, image));
            editor.web_image_arrived(ADDRESS.into(), target, Err("offline".into()), cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("linked-image-failed-1").is_none());
        assert!(cx.debug_bounds("image-block-1").is_some());
    }

    #[gpui::test]
    fn the_block_menu_keeps_the_full_size_and_lets_it_go(cx: &mut TestAppContext) {
        use crate::editor::block_menu::BlockMenuEntry;
        let (editor, cx) = editor_with_a_linked_image(cx);
        editor.update_in(cx, |editor, window, cx| {
            editor.open_block_menu_on(1, gpui::point(gpui::px(40.), gpui::px(40.)), window, cx);
        });
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.main_block_menu_entries()[0],
                BlockMenuEntry::KeepFullSize
            );
        });
        // With a full-size copy, the line offers to let it go.
        editor.update(cx, |editor, _| {
            let original = editor.workspace.add_image(small_image()).unwrap();
            editor.edit_page(|page| page.set_linked_image_full(1, Some(original)));
        });
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.main_block_menu_entries()[0],
                BlockMenuEntry::UseLightCopy
            );
        });
        cx.simulate_keystrokes("enter");
        editor.read_with(cx, |editor, _| {
            assert!(matches!(
                editor.page().blocks[1].kind,
                BlockKind::LinkedImage { full: None, .. }
            ));
            assert!(editor.toast.is_some(), "the result is said in a toast");
            assert!(editor.notice.is_none(), "not in the notice bar");
        });
    }

    #[gpui::test]
    fn a_text_block_has_no_full_size_line(cx: &mut TestAppContext) {
        let (editor, cx) = offline_editor(cx, Caret::new(2, 0));
        editor.update_in(cx, |editor, window, cx| {
            editor.open_block_menu_on(2, gpui::point(gpui::px(40.), gpui::px(40.)), window, cx);
        });
        editor.read_with(cx, |editor, _| {
            assert!(editor.linked_image_entry().is_none());
        });
    }
}
