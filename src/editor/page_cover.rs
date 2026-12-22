//! A page's cover (ADR 0017): an image or a pattern across the top of the
//! page.
//!
//! - "Add cover", next to "Add icon" while the mouse is over the title,
//!   opens the cover picker (`cover_picker`): a pattern (`cover_pattern`)
//!   or a local image file. An image file can also be dropped on the title
//!   area or on the cover. The core checks the image and keeps it
//!   as given, inside the encrypted workspace (`Workspace::add_image`). A
//!   HEIC photo (iPhone) is first turned into a JPEG by macOS's own `sips`.
//! - Over the cover: "Change cover", "Reposition" (images only) and
//!   "Remove". The image is
//!   never cropped: the cover's frame shows a band of it, and "Reposition"
//!   lets the user drag the image up or down in the frame, then "Save
//!   position" (or Escape to cancel).
//!
//! Each change is one undo step.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use atelier_core::{
    COVER_POSITION_MAX, CoverPattern, DocumentId, EditKind, ImageKind, MAX_IMAGE_BYTES, PageCover,
    WebCover,
};
use gpui::{
    AnyElement, Context, CursorStyle, Div, ExternalPaths, Image, ImageFormat, MouseButton,
    MouseDownEvent, ObjectFit, PathPromptOptions, Pixels, Window, canvas, div, img, prelude::*, px,
};

use super::Editor;
use super::cover_pattern::pattern_canvas;
use super::icon_picker::PAGE_HEADER_GROUP;
use super::linked_images::light_copy;
use super::material::CoverOnScreen;
use super::motion::ease_in_out;
use crate::network::NetworkClient;
use crate::theme;

/// The hover group of the cover: hovering it shows its buttons.
const COVER_GROUP: &str = "page-cover";

/// The GPUI format of an image kind the core accepted.
pub(super) fn image_format(kind: ImageKind) -> ImageFormat {
    match kind {
        ImageKind::Png => ImageFormat::Png,
        ImageKind::Jpeg => ImageFormat::Jpeg,
        ImageKind::Gif => ImageFormat::Gif,
        ImageKind::Webp => ImageFormat::Webp,
    }
}

/// How long a page's cover takes to appear over the cover of the page
/// left.
const COVER_FADE_DURATION: Duration = Duration::from_millis(220);

/// `cover_image` placed in a cover's frame `frame_width` wide, showing
/// the band at `position` (0 the top, [`COVER_POSITION_MAX`] the bottom).
/// `None` until the frame's width or the image's size is known.
fn placed_cover_image(cover_image: &CoverImage, frame_width: f32, position: f32) -> Option<Div> {
    let size = cover_image.size?;
    if frame_width <= 0. {
        return None;
    }
    let layout = cover_layout(size, frame_width, theme::PAGE_COVER_HEIGHT, position);
    Some(
        div()
            .absolute()
            .left(px(layout.left))
            .top(px(layout.top))
            .w(px(layout.width))
            .h(px(layout.height))
            .child(
                img(cover_image.image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            ),
    )
}

/// A cover as a pane drew it, kept to fade from when the pane shows
/// another page.
#[derive(Clone)]
pub(super) enum DrawnCover {
    Image {
        cover_image: CoverImage,
        /// Its vertical position, as a float for `cover_layout`.
        position: f32,
    },
    Pattern(CoverPattern),
}

/// The cover a pane drew last, and for which page.
#[derive(Clone)]
pub(super) struct LastCover {
    page: DocumentId,
    cover: Option<DrawnCover>,
}

/// A page's cover appearing over the cover of the page left.
#[derive(Clone)]
pub(super) struct CoverFade {
    /// The page whose cover appears.
    page: DocumentId,
    /// The cover left, drawn under; `None` when the page left had none.
    previous: Option<DrawnCover>,
    start: Instant,
}

/// A cover image ready to draw.
#[derive(Clone)]
pub(super) struct CoverImage {
    image: Arc<Image>,
    /// Its width and height in pixels, when its header could be read: the
    /// frame then shows the part chosen by the page; otherwise it is
    /// centered.
    size: Option<(u32, u32)>,
    /// A tiny copy of the image, which the paper stretches into a blur;
    /// `None` until it is made, or where the system can't make it.
    blurred: Option<Arc<Image>>,
    /// The tiny copy under a strong blur, veiling the side panel's cover
    /// while the panel is resized; `None` until it is made.
    veil: Option<Arc<Image>>,
}

/// The cover being repositioned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CoverReposition {
    page: DocumentId,
    /// Where the image is shown, from 0 (its top) to 100 (its bottom).
    position: f32,
    /// While the mouse button is held: where it was pressed, and the
    /// position then.
    drag_start: Option<(Pixels, f32)>,
}

/// How the image is laid out in the cover's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CoverLayout {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

/// Where an image of `image_size` goes in a frame of `frame_width` by
/// `frame_height`, filling it without changing its proportions: a tall
/// image overflows below and above (`position` picks the part shown), a
/// wide one overflows on the sides (centered).
pub(super) fn cover_layout(
    image_size: (u32, u32),
    frame_width: f32,
    frame_height: f32,
    position: f32,
) -> CoverLayout {
    let (image_width, image_height) = (image_size.0 as f32, image_size.1 as f32);
    let height_at_frame_width = frame_width * image_height / image_width;
    if height_at_frame_width >= frame_height {
        let overflow = height_at_frame_width - frame_height;
        CoverLayout {
            left: 0.,
            top: -overflow * position / f32::from(COVER_POSITION_MAX),
            width: frame_width,
            height: height_at_frame_width,
        }
    } else {
        let width_at_frame_height = frame_height * image_width / image_height;
        CoverLayout {
            left: -(width_at_frame_height - frame_width) / 2.,
            top: 0.,
            width: width_at_frame_height,
            height: frame_height,
        }
    }
}

/// Whether `bytes` are a HEIC or HEIF photo (an ISO media file with one of
/// their brands), which the app turns into JPEG first.
pub(super) fn is_heic(bytes: &[u8]) -> bool {
    const BRANDS: [&[u8]; 7] = [
        b"heic", b"heix", b"hevc", b"heim", b"heis", b"mif1", b"msf1",
    ];
    bytes.get(4..8) == Some(b"ftyp".as_slice())
        && bytes
            .get(8..12)
            .is_some_and(|brand| BRANDS.contains(&brand))
}

/// The bytes of an image file, a HEIC photo turned into JPEG (macOS only).
/// Runs off the interface's thread: converting takes a moment.
pub(crate) fn read_image_file(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("the image can't be read: {error}"))?;
    if !is_heic(&bytes) {
        return Ok(bytes);
    }
    convert_heic_to_jpeg(path)
}

/// The cover's tiny copy (a PNG) under a strong Gaussian blur, as PNG:
/// the veil over the side panel's cover while the panel is resized.
/// `None` if the copy can't be read.
fn veil_copy(tiny_png: &[u8]) -> Option<Vec<u8>> {
    let tiny = image::load_from_memory_with_format(tiny_png, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let (width, height) = tiny.dimensions();
    // The blur reads beyond the copy's sides as transparent, which would
    // leave the veil's edges see-through over the sharp image. The copy is
    // first widened by repeating its edge pixels, blurred, then cut back.
    let margin = (theme::COVER_VEIL_BLUR_SIGMA * 3.).ceil() as u32;
    let widened = image::RgbaImage::from_fn(width + 2 * margin, height + 2 * margin, |x, y| {
        let source_x = x.saturating_sub(margin).min(width - 1);
        let source_y = y.saturating_sub(margin).min(height - 1);
        let mut pixel = *tiny.get_pixel(source_x, source_y);
        // A veil hides what is under it.
        pixel[3] = 255;
        pixel
    });
    let blurred = image::imageops::blur(&widened, theme::COVER_VEIL_BLUR_SIGMA);
    let blurred = image::imageops::crop_imm(&blurred, margin, margin, width, height).to_image();
    let mut png = Vec::new();
    blurred
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// A copy of the image at most `COVER_BLUR_SOURCE_SIZE` pixels wide or
/// high, as PNG: stretched over the cover by the paper, it looks blurred.
/// Made by macOS's `sips`; `None` elsewhere for now.
#[cfg(target_os = "macos")]
fn tiny_copy(bytes: &[u8]) -> Option<Vec<u8>> {
    let name = atelier_core::AssetId::new().0;
    let source = std::env::temp_dir().join(format!("atelier-cover-{name}"));
    let tiny = std::env::temp_dir().join(format!("atelier-cover-{name}-tiny.png"));
    std::fs::write(&source, bytes).ok()?;
    let status = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "-Z"])
        .arg(theme::COVER_BLUR_SOURCE_SIZE.to_string())
        .arg(&source)
        .arg("--out")
        .arg(&tiny)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    let copy = std::fs::read(&tiny);
    std::fs::remove_file(&source).ok();
    std::fs::remove_file(&tiny).ok();
    match (status, copy) {
        (Ok(status), Ok(copy)) if status.success() => Some(copy),
        _ => None,
    }
}

#[cfg(not(target_os = "macos"))]
fn tiny_copy(_: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(target_os = "macos")]
pub(super) fn convert_heic_to_jpeg(path: &Path) -> Result<Vec<u8>, String> {
    let converted = std::env::temp_dir().join(format!(
        "atelier-cover-{}.jpg",
        atelier_core::AssetId::new().0
    ));
    let status = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg"])
        .arg(path)
        .arg("--out")
        .arg(&converted)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|error| format!("the HEIC photo can't be converted: {error}"))?;
    let bytes = std::fs::read(&converted);
    std::fs::remove_file(&converted).ok();
    match (status.success(), bytes) {
        (true, Ok(bytes)) => Ok(bytes),
        _ => Err("the HEIC photo can't be converted".to_string()),
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn convert_heic_to_jpeg(_: &Path) -> Result<Vec<u8>, String> {
    Err("HEIC photos can't be read on this system yet".to_string())
}

impl Editor {
    /// "Choose a file" in the cover picker: asks for an image file, then
    /// puts it on `page`.
    pub(super) fn choose_cover(&mut self, page: DocumentId, cx: &mut Context<Self>) {
        let chosen_paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a cover image".into()),
        });
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(paths))) = chosen_paths.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                editor
                    .update(cx, |editor, cx| editor.set_cover_from_file(page, path, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Image files dropped on the title area or the cover: the first one
    /// becomes the cover.
    pub(super) fn drop_cover_files(
        &mut self,
        page: DocumentId,
        paths: &ExternalPaths,
        cx: &mut Context<Self>,
    ) {
        // The page's own drop (into its blocks) must not take them too.
        cx.stop_propagation();
        self.pane.file_drop_before = None;
        if let Some(path) = paths.paths().first() {
            self.set_cover_from_file(page, path.clone(), cx);
        }
    }

    /// Reads an image file (converting a HEIC photo) off the interface's
    /// thread, then puts it on `page` as its cover.
    pub(super) fn set_cover_from_file(
        &mut self,
        page: DocumentId,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let read = cx
            .background_executor()
            .spawn(async move { read_image_file(&path) });
        cx.spawn(async move |editor, cx| {
            let read = read.await;
            editor
                .update(cx, |editor, cx| match read {
                    Ok(bytes) => editor.set_cover_image(page, bytes, cx),
                    Err(message) => {
                        editor.show_notice(format!("The cover wasn't changed: {message}"));
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    /// Fetches the image at `address` off the interface's thread and puts
    /// its light copy on `page` as its cover, keeping the address
    /// (ADR 0080).
    pub(super) fn set_cover_from_address(
        &mut self,
        page: DocumentId,
        address: String,
        cx: &mut Context<Self>,
    ) {
        self.cover_loading = Some(page);
        cx.notify();
        let fetched_address = address.clone();
        let loading = cx.background_executor().spawn(async move {
            let bytes = NetworkClient::new()
                .fetch_image(&fetched_address, MAX_IMAGE_BYTES as u64)
                .map_err(|error| error.to_string())?;
            if ImageKind::of(&bytes).is_none() {
                return Err("there is no image at this address".to_string());
            }
            light_copy(&bytes).ok_or_else(|| "this image can't be read".to_string())
        });
        cx.spawn(async move |editor, cx| {
            let loaded = loading.await;
            editor
                .update(cx, |editor, cx| match loaded {
                    Ok(light_copy) => {
                        editor.cover_loading = None;
                        editor.set_cover_image_from(page, light_copy, Some(address), cx);
                    }
                    Err(message) => {
                        editor.cover_loading = None;
                        editor.show_notice(format!("The cover wasn't changed: {message}"));
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    /// After an import: the covers the other app kept on the web are
    /// fetched off the interface's thread, [`COVER_FETCHES_AT_ONCE`] at a
    /// time, and each page gets the light copy as its cover, framed as the
    /// other app showed it, with the address (as a cover chosen by its
    /// link). They join one step of the import's own. Nothing is fetched
    /// when linked images are kept off the web (Settings); a cover that
    /// can't be fetched is left out, and the notice names its page.
    pub(super) fn fetch_imported_covers(&mut self, covers: Vec<WebCover>, cx: &mut Context<Self>) {
        if covers.is_empty() {
            return;
        }
        if !self.linked_images_from_web {
            return self.show_notice(format!(
                "{} covers on the web weren't fetched: linked images are off in Settings",
                covers.len()
            ));
        }
        let transfer = self.begin_transfer("Fetching the imported covers…".to_string(), cx);
        let fetching = cx.background_executor().spawn(async move {
            in_parallel(covers, COVER_FETCHES_AT_ONCE, |cover| {
                NetworkClient::new()
                    .fetch_image(&cover.address, MAX_IMAGE_BYTES as u64)
                    .ok()
                    .filter(|bytes| ImageKind::of(bytes).is_some())
                    .and_then(|bytes| light_copy(&bytes))
            })
        });
        cx.spawn(async move |editor, cx| {
            let fetched = fetching.await;
            editor
                .update(cx, |editor, cx| {
                    editor.end_transfer(transfer);
                    editor.apply_imported_covers(fetched, cx);
                })
                .ok();
        })
        .detach();
    }

    /// The covers fetched after an import, applied as one step of the
    /// import. A page that got a cover meanwhile keeps it.
    pub(super) fn apply_imported_covers(
        &mut self,
        fetched: Vec<(WebCover, Option<Vec<u8>>)>,
        cx: &mut Context<Self>,
    ) {
        let caret = self.page_caret();
        self.workspace
            .start_undo_step_as(atelier_core::Actor::Import, caret, EditKind::Other);
        let mut failed_titles = Vec::new();
        for (cover, copy) in fetched {
            let image = copy.and_then(|bytes| self.workspace.add_image(bytes).ok());
            let Some(image) = image else {
                if let Some(page) = self.workspace.page(cover.document) {
                    failed_titles.push(page.title().to_string());
                }
                continue;
            };
            self.workspace.edit_page(cover.document, |page| {
                if page.cover.is_none() {
                    page.cover = Some(PageCover::Image {
                        image,
                        vertical_position: cover.vertical_position.min(COVER_POSITION_MAX),
                    });
                    page.cover_address = Some(cover.address);
                }
            });
        }
        if !failed_titles.is_empty() {
            self.show_notice(failed_covers_notice(&failed_titles));
        }
        cx.notify();
    }

    /// Puts the image `bytes` on `page` as its cover, as one undo step, or
    /// says why it was refused.
    pub(super) fn set_cover_image(
        &mut self,
        page: DocumentId,
        bytes: Vec<u8>,
        cx: &mut Context<Self>,
    ) {
        self.set_cover_image_from(page, bytes, None, cx);
    }

    /// [`Self::set_cover_image`], remembering the web `address` the image
    /// comes from, if it does.
    pub(super) fn set_cover_image_from(
        &mut self,
        page: DocumentId,
        bytes: Vec<u8>,
        address: Option<String>,
        cx: &mut Context<Self>,
    ) {
        match self.workspace.add_image(bytes) {
            Ok(image) => {
                self.pane.cover_reposition = None;
                self.start_undo_step(EditKind::Other);
                self.workspace.edit_page(page, |page| {
                    page.cover = Some(PageCover::centered(image));
                    page.cover_address = address;
                });
            }
            Err(error) => self.show_notice(format!("The cover wasn't changed: {error}")),
        }
        cx.notify();
    }

    /// "Remove" on the cover, as one undo step.
    pub(super) fn remove_cover(&mut self, page: DocumentId, cx: &mut Context<Self>) {
        self.pane.cover_reposition = None;
        self.start_undo_step(EditKind::Other);
        self.workspace.edit_page(page, |page| {
            page.cover = None;
            page.cover_address = None;
        });
        cx.notify();
    }

    // --- Repositioning ------------------------------------------------------

    /// "Reposition": the image can now be dragged up or down.
    fn start_cover_reposition(&mut self, page: DocumentId, cx: &mut Context<Self>) {
        let Some(vertical_position) = self
            .workspace
            .page(page)
            .and_then(|page| page.cover)
            .and_then(PageCover::vertical_position)
        else {
            return;
        };
        self.pane.cover_reposition = Some(CoverReposition {
            page,
            position: f32::from(vertical_position),
            drag_start: None,
        });
        cx.notify();
    }

    /// The mouse pressed on the cover while repositioning.
    fn press_on_cover(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(reposition) = &mut self.pane.cover_reposition {
            reposition.drag_start = Some((event.position.y, reposition.position));
            cx.notify();
        }
    }

    /// The mouse moved with the button held: the image follows it. Returns
    /// whether the cover took the move.
    pub(super) fn drag_cover(&mut self, mouse_y: Pixels, cx: &mut Context<Self>) -> bool {
        let overflow = self.cover_overflow();
        let Some(reposition) = &mut self.pane.cover_reposition else {
            return false;
        };
        let Some((start_y, start_position)) = reposition.drag_start else {
            return false;
        };
        if overflow > 0. {
            // Dragging the image down shows more of its top.
            let moved = f32::from(mouse_y - start_y);
            let max = f32::from(COVER_POSITION_MAX);
            reposition.position = (start_position - moved / overflow * max).clamp(0., max);
            cx.notify();
        }
        true
    }

    /// The button was released: the drag of the image ends (the mode stays
    /// until "Save position").
    pub(super) fn release_cover(&mut self) {
        if let Some(reposition) = &mut self.pane.cover_reposition {
            reposition.drag_start = None;
        }
    }

    /// "Save position", as one undo step.
    fn save_cover_position(&mut self, cx: &mut Context<Self>) {
        let Some(reposition) = self.pane.cover_reposition.take() else {
            return;
        };
        let new_position = reposition.position.round() as u8;
        self.start_undo_step(EditKind::Other);
        self.workspace.edit_page(reposition.page, |page| {
            if let Some(PageCover::Image {
                vertical_position, ..
            }) = &mut page.cover
            {
                *vertical_position = new_position;
            }
        });
        cx.notify();
    }

    /// Escape or "Cancel" while repositioning: the image goes back. Returns
    /// `false` when nothing was being repositioned.
    pub(super) fn cancel_cover_reposition(&mut self, cx: &mut Context<Self>) -> bool {
        if self.pane.cover_reposition.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// How far, in pixels, the open page's image overflows its frame
    /// vertically: how far it can move.
    fn cover_overflow(&self) -> f32 {
        let frame_width = f32::from(self.pane.cover_frame_width.get());
        let size = self
            .page()
            .cover
            .and_then(PageCover::image)
            .and_then(|image_id| self.cover_images.get(&image_id))
            .and_then(|image| image.size);
        match size {
            Some(size) if frame_width > 0. => {
                let layout = cover_layout(size, frame_width, theme::PAGE_COVER_HEIGHT, 0.);
                (layout.height - theme::PAGE_COVER_HEIGHT).max(0.)
            }
            _ => 0.,
        }
    }

    // --- Drawing ------------------------------------------------------------

    /// The open page's cover image, decoded once: drawing it at each frame
    /// must not copy it.
    fn cover_image(&mut self, cx: &mut Context<Self>) -> Option<CoverImage> {
        let image_id = self.page().cover.and_then(PageCover::image);
        // Only the covers of the pages on screen stay decoded (the page's
        // and the side panel's): images are large.
        let other_image_id = self
            .parked_pane
            .as_ref()
            .and_then(|parked_pane| self.workspace.page(parked_pane.shown_page))
            .and_then(|page| page.cover)
            .and_then(PageCover::image);
        self.cover_images
            .retain(|kept_id, _| Some(*kept_id) == image_id || Some(*kept_id) == other_image_id);
        let image_id = image_id?;
        if let Some(image) = self.cover_images.get(&image_id) {
            return Some(image.clone());
        }
        let bytes = self.workspace.asset(image_id)?;
        let kind = ImageKind::of(&bytes)?;
        let cover_image = CoverImage {
            image: Arc::new(Image::from_bytes(image_format(kind), bytes.to_vec())),
            size: atelier_core::image_size(&bytes),
            blurred: None,
            veil: None,
        };
        self.cover_images.insert(image_id, cover_image.clone());
        // The tiny copy is made off the interface's thread, then kept.
        let making = cx.background_executor().spawn(async move {
            let tiny = tiny_copy(&bytes);
            let veil = tiny.as_deref().and_then(veil_copy);
            (tiny, veil)
        });
        cx.spawn(async move |editor, cx| {
            let (tiny, veil) = making.await;
            if tiny.is_none() && veil.is_none() {
                return;
            }
            let as_image = |png: Vec<u8>| Arc::new(Image::from_bytes(ImageFormat::Png, png));
            editor
                .update(cx, |editor, cx| {
                    if let Some(cover_image) = editor.cover_images.get_mut(&image_id) {
                        cover_image.blurred = tiny.map(as_image);
                        cover_image.veil = veil.map(as_image);
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
        Some(cover_image)
    }

    /// The open page's cover, for the paper over it. `None` without a
    /// cover, or before its tiny copy is made.
    pub(super) fn cover_under_paper(&self) -> Option<CoverOnScreen> {
        let image_id = self.page().cover?.image()?;
        let blurred_image = self.cover_images.get(&image_id)?.blurred.clone()?;
        Some(CoverOnScreen {
            blurred_image,
            image_bounds: self.pane.cover_image_bounds.clone(),
            frame_bounds: self.pane.cover_frame_bounds.clone(),
            page_viewport: self.pane.page_viewport,
        })
    }

    /// Notes the cover drawn for the page in place; when the pane has just
    /// gone from another page to this one, and this one has a cover, it
    /// starts fading in over the cover left (or over the page, when the
    /// page left had none).
    fn follow_cover_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.pane.shown_page;
        let drawn = self.drawn_cover(cx);
        // A cover that has just arrived on the page in place (fetched from
        // an address, or decoded) fades in over the page, as it does when
        // coming from another page.
        if let Some(last_cover) = &self.pane.last_cover
            && (last_cover.page != page || last_cover.cover.is_none())
            && drawn.is_some()
            && !cx.reduce_motion()
        {
            self.pane.cover_fade = Some(CoverFade {
                page,
                previous: last_cover.cover.clone(),
                start: Instant::now(),
            });
        }
        // A fade belongs to its page, and ends.
        if self
            .pane
            .cover_fade
            .as_ref()
            .is_some_and(|fade| fade.page != page || fade.start.elapsed() >= COVER_FADE_DURATION)
        {
            self.pane.cover_fade = None;
        }
        if self.pane.cover_fade.is_some() {
            window.request_animation_frame();
        }
        self.pane.last_cover = Some(LastCover { page, cover: drawn });
    }

    /// The cover of the page in place as it is drawn, to fade from later.
    fn drawn_cover(&mut self, cx: &mut Context<Self>) -> Option<DrawnCover> {
        match self.page().cover? {
            PageCover::Image {
                vertical_position, ..
            } => self.cover_image(cx).map(|cover_image| DrawnCover::Image {
                cover_image,
                position: f32::from(vertical_position),
            }),
            PageCover::Pattern(pattern) => Some(DrawnCover::Pattern(pattern)),
        }
    }

    /// The cover's `content`, fading in over the cover left while a fade
    /// is on.
    fn fade_cover_in(&self, content: AnyElement) -> AnyElement {
        let Some(fade) = &self.pane.cover_fade else {
            return content;
        };
        let progress = fade.start.elapsed().as_secs_f32() / COVER_FADE_DURATION.as_secs_f32();
        let frame_width = f32::from(self.pane.cover_frame_width.get());
        let previous = fade.previous.as_ref().map(|previous| {
            let drawn = match previous {
                DrawnCover::Image {
                    cover_image,
                    position,
                } => placed_cover_image(cover_image, frame_width, *position)
                    .map(IntoElement::into_any_element),
                DrawnCover::Pattern(pattern) => {
                    Some(pattern_canvas(*pattern, theme::COVER_PATTERN_PITCH).into_any_element())
                }
            };
            div()
                .debug_selector(|| "previous-cover".to_string())
                .absolute()
                .size_full()
                .children(drawn)
        });
        div()
            .absolute()
            .size_full()
            .children(previous)
            .child(
                div()
                    .absolute()
                    .size_full()
                    .opacity(ease_in_out(progress))
                    .child(content),
            )
            .into_any_element()
    }

    /// In tests, the decoded covers stand in for their tiny copies, which
    /// only the system makes, from images the tests can't decode.
    #[cfg(test)]
    pub(super) fn stand_in_for_tiny_copies(&mut self) {
        for cover_image in self.cover_images.values_mut() {
            cover_image.blurred = Some(cover_image.image.clone());
            cover_image.veil = Some(cover_image.image.clone());
        }
    }

    /// The veil over the side panel's cover while it is resized and as it
    /// clears up: the image's tiniest copy stretched over the frame, a
    /// very strong blur. `None` when there is no veil, or no copy yet.
    fn panel_cover_veil(
        &mut self,
        cover_image: &CoverImage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let opacity = self.panel_cover_veil_opacity(window, cx);
        if opacity <= 0. {
            return None;
        }
        let veil_image = cover_image.veil.clone().or(cover_image.blurred.clone())?;
        Some(
            div()
                .debug_selector(|| "panel-cover-veil".to_string())
                .absolute()
                .size_full()
                .opacity(opacity)
                .child(img(veil_image).size_full().object_fit(ObjectFit::Fill)),
        )
    }

    /// The cover's image, framed at `saved_position` or where it is being
    /// dragged; `None` while it can't be read.
    fn render_cover_image(
        &mut self,
        saved_position: u8,
        reposition: Option<CoverReposition>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let cover_image = self.cover_image(cx)?;
        let saved_position = f32::from(saved_position);
        let position = reposition.map_or(saved_position, |reposition| reposition.position);
        // While the side panel is resized, its cover keeps the width it
        // had when the edge was pressed, under a veil.
        let frame_width = self
            .frozen_panel_cover_width()
            .unwrap_or_else(|| self.pane.cover_frame_width.get());
        let frame_width = f32::from(frame_width);
        let veil = self.panel_cover_veil(&cover_image, window, cx);
        // Before the frame's width is known (a pane's first frame), the
        // image is not drawn: centred, then moved to its place at the next
        // frame, it would be seen jumping.
        let Some(placed) = placed_cover_image(&cover_image, frame_width, position) else {
            return Some(div().into_any_element());
        };
        let image_bounds = self.pane.cover_image_bounds.clone();
        let image = placed
            // Where the image is on screen, for the paper over it.
            .child(
                canvas(
                    move |bounds, _, _| image_bounds.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        Some(
            div()
                .absolute()
                .size_full()
                .child(image)
                .children(veil)
                .into_any_element(),
        )
    }

    /// The cover across the top of the open page, with its buttons. Just
    /// after the pane shows another page, it fades in over the cover of
    /// the page left.
    /// What the cover's frame shows while a picture comes from its
    /// address: a quiet block, not a banner.
    fn render_cover_placeholder(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("page-cover-loading")
            .debug_selector(|| "page-cover-loading".to_string())
            .w_full()
            .h(px(theme::PAGE_COVER_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::palette(cx).hover)
            .text_size(px(13.))
            .text_color(theme::palette(cx).text_muted)
            .child("Loading the cover…")
            .into_any_element()
    }

    pub(super) fn render_page_cover(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.follow_cover_changes(window, cx);
        let page = self.pane.shown_page;
        if self.cover_loading == Some(page) {
            return Some(self.render_cover_placeholder(cx));
        }
        let cover = self.page().cover?;
        let reposition = self
            .pane
            .cover_reposition
            .filter(|reposition| reposition.page == page);
        let content = match cover {
            PageCover::Image {
                vertical_position, ..
            } => self.render_cover_image(vertical_position, reposition, window, cx)?,
            PageCover::Pattern(pattern) => {
                pattern_canvas(pattern, theme::COVER_PATTERN_PITCH).into_any_element()
            }
        };
        let content = self.fade_cover_in(content);
        let can_reposition = cover.image().is_some();
        // While the side panel's edge is held, the buttons are left out in
        // both panes: the pointer passing over a cover isn't aiming at
        // them.
        let shows_buttons = reposition.is_some() || self.panel_resize.is_none();
        let frame_width_cell = self.pane.cover_frame_width.clone();
        let frame_bounds = self.pane.cover_frame_bounds.clone();
        let cover_button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(8.))
                .py(px(3.))
                .rounded(px(4.))
                .bg(theme::palette(cx).surface)
                .text_size(px(13.))
                .text_color(theme::palette(cx).text_muted)
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).field))
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let buttons = div()
            .absolute()
            .right(px(theme::PAGE_SIDE_PADDING))
            .bottom(px(10.))
            .flex()
            .gap(px(6.));
        let buttons = if reposition.is_some() {
            buttons
                .child(
                    cover_button("save-cover-position", "Save position")
                        .on_click(cx.listener(|editor, _, _, cx| editor.save_cover_position(cx))),
                )
                .child(
                    cover_button("cancel-cover-position", "Cancel").on_click(cx.listener(
                        |editor, _, _, cx| {
                            editor.cancel_cover_reposition(cx);
                        },
                    )),
                )
        } else {
            buttons
                .opacity(0.)
                .group_hover(COVER_GROUP, |style| style.opacity(1.))
                .child(
                    cover_button("change-cover", "Change cover").on_click(cx.listener(
                        move |editor, _, window, cx| {
                            editor.open_cover_picker(page, window.mouse_position(), cx);
                        },
                    )),
                )
                .when(can_reposition, |buttons| {
                    buttons.child(cover_button("reposition-cover", "Reposition").on_click(
                        cx.listener(move |editor, _, _, cx| {
                            editor.start_cover_reposition(page, cx);
                        }),
                    ))
                })
                .child(
                    cover_button("remove-cover", "Remove").on_click(
                        cx.listener(move |editor, _, _, cx| editor.remove_cover(page, cx)),
                    ),
                )
        };
        Some(
            div()
                .id("page-cover")
                .debug_selector(|| "page-cover".to_string())
                .relative()
                .group(COVER_GROUP)
                .w_full()
                .h(px(theme::PAGE_COVER_HEIGHT))
                .overflow_hidden()
                .when(reposition.is_some(), |cover| {
                    cover.cursor(CursorStyle::ResizeUpDown).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|editor, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            editor.press_on_cover(event, cx);
                        }),
                    )
                })
                .when(!self.is_read_only(), |cover| {
                    cover
                        .drag_over::<ExternalPaths>(|style, _, _, _| style.opacity(0.7))
                        .on_drop(cx.listener(move |editor, paths: &ExternalPaths, _, cx| {
                            editor.drop_cover_files(page, paths, cx);
                        }))
                })
                .child(content)
                // Measures the frame: the image's place depends on its width.
                .child(
                    canvas(
                        move |bounds, window, _| {
                            // A new width moves the image: one more frame
                            // places it, without waiting for another
                            // reason to draw.
                            if frame_width_cell.replace(bounds.size.width) != bounds.size.width {
                                window.request_animation_frame();
                            }
                            frame_bounds.set(Some(bounds));
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .when(reposition.is_some(), |cover| {
                    cover.child(
                        div()
                            .absolute()
                            .top(px(10.))
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .px(px(10.))
                                    .py(px(4.))
                                    .rounded(px(4.))
                                    .bg(theme::palette(cx).backdrop)
                                    .text_size(px(13.))
                                    .text_color(theme::palette(cx).white)
                                    .child("Drag the image to reposition it"),
                            ),
                    )
                })
                // "Change cover", "Reposition" and "Remove" all change it.
                .when(!self.is_read_only() && shows_buttons, |cover| {
                    cover.child(buttons)
                })
                .into_any_element(),
        )
    }

    /// The title area takes dropped image files as the page's cover.
    pub(super) fn accept_cover_drops<Element: InteractiveElement>(
        &self,
        header: Element,
        cx: &mut Context<Self>,
    ) -> Element {
        if self.is_read_only() {
            return header;
        }
        let page = self.pane.shown_page;
        header.on_drop(cx.listener(move |editor, paths: &ExternalPaths, _, cx| {
            editor.drop_cover_files(page, paths, cx);
        }))
    }

    /// "Add icon" and "Add cover" above the title, for what the page lacks,
    /// shown while the mouse is over the title. While files are dragged
    /// over the window, "Add cover" shows at once, lit in blue with a
    /// dashed outline: dropping an image there (or anywhere on the title)
    /// makes it the cover.
    pub(super) fn render_page_header_actions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.is_read_only() {
            return None;
        }
        let page = self.pane.shown_page;
        let info = self.workspace.info(page);
        let lacks_icon = info.is_some_and(|info| info.icon.is_none());
        let lacks_cover = self.page().cover.is_none();
        // While the side panel's edge is held, the pointer passing over a
        // page isn't aiming at its buttons.
        if (!lacks_icon && !lacks_cover) || self.panel_resize.is_some() {
            return None;
        }
        // The app's own drags (blocks, pages, rows) use plain mouse events,
        // so GPUI's drag is only ever files from the Finder or Nautilus.
        let files_are_dragged =
            lacks_cover && cx.has_active_drag() && self.pane.dragged_files_hold_an_image;
        let action = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .px(px(6.))
                .py(px(2.))
                .rounded(px(4.))
                // Room for the dashed outline of a drop, so nothing moves.
                .border_1()
                .border_color(gpui::transparent_black())
                .cursor(CursorStyle::PointingHand)
                .hover(|style| style.bg(theme::palette(cx).hover))
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        Some(
            div()
                .absolute()
                .top(px(theme::ADD_ICON_TOP))
                .left_0()
                .flex()
                .gap(px(4.))
                .text_size(px(14.))
                .text_color(theme::palette(cx).text_muted)
                .when(!files_are_dragged, |actions| {
                    actions
                        .opacity(0.)
                        .group_hover(PAGE_HEADER_GROUP, |style| style.opacity(1.))
                })
                .when(lacks_icon, |actions| {
                    actions.child(action("add-page-icon", "Add icon").on_click(cx.listener(
                        move |editor, _, window, cx| {
                            editor.open_icon_picker(page, window.mouse_position(), cx);
                        },
                    )))
                })
                .when(lacks_cover, |actions| {
                    actions.child(
                        action("add-page-cover", "Add cover")
                            .when(files_are_dragged, |button| {
                                button
                                    .debug_selector(|| "add-page-cover-drop-target".to_string())
                                    .border_1()
                                    .border_dashed()
                                    .border_color(theme::palette(cx).accent)
                                    .bg(theme::palette(cx).accent_wash())
                                    .text_color(theme::palette(cx).accent)
                            })
                            .drag_over::<ExternalPaths>({
                                let drop_target = theme::palette(cx).drop_target();
                                move |style, _, _, _| style.bg(drop_target)
                            })
                            .on_click(cx.listener(move |editor, _, window, cx| {
                                editor.open_cover_picker(page, window.mouse_position(), cx);
                            })),
                    )
                })
                .into_any_element(),
        )
    }
}

/// How many covers are fetched at once after an import: enough that one
/// slow server doesn't hold the others back, few enough not to flood the
/// network.
const COVER_FETCHES_AT_ONCE: usize = 4;

/// Runs `work` on every item, at most `at_once` at a time, each on a
/// thread of its own, and gives each item with its result, in the items'
/// order. Meant for slow waits (the network), not for computing.
fn in_parallel<Item: Sync, Output: Send>(
    items: Vec<Item>,
    at_once: usize,
    work: impl Fn(&Item) -> Output + Sync,
) -> Vec<(Item, Output)> {
    let next_index = AtomicUsize::new(0);
    let outputs: Vec<Mutex<Option<Output>>> = items.iter().map(|_| Mutex::new(None)).collect();
    let workers = at_once.clamp(1, items.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                // Each worker takes the next item left, until none is.
                loop {
                    let index = next_index.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(index) else {
                        break;
                    };
                    let output = work(item);
                    *outputs[index]
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = Some(output);
                }
            });
        }
    });
    items
        .into_iter()
        .zip(outputs)
        .map(|(item, output)| {
            let output = output
                .into_inner()
                .unwrap_or_else(PoisonError::into_inner)
                .expect("every item was worked on before the threads ended");
            (item, output)
        })
        .collect()
}

/// How many pages the notice of failed covers names; the others are
/// counted.
const FAILED_COVERS_NAMED: usize = 3;

/// The notice after some imported covers couldn't be fetched: it names the
/// first pages, so that they can get a cover by hand.
fn failed_covers_notice(titles: &[String]) -> String {
    let quoted: Vec<String> = titles
        .iter()
        .map(|title| {
            let title = if title.is_empty() { "Untitled" } else { title };
            format!("“{title}”")
        })
        .collect();
    let pages = match quoted.as_slice() {
        [] => return String::new(),
        [only] => return format!("The cover of {only} couldn't be fetched from the web"),
        [first, second] => format!("{first} and {second}"),
        _ if quoted.len() <= FAILED_COVERS_NAMED => {
            let (last, before) = quoted.split_last().expect("several pages");
            format!("{} and {last}", before.join(", "))
        }
        _ => {
            let others = quoted.len() - FAILED_COVERS_NAMED;
            let pages = if others == 1 { "page" } else { "pages" };
            format!(
                "{} and {others} other {pages}",
                quoted[..FAILED_COVERS_NAMED].join(", ")
            )
        }
    };
    format!("The covers of {pages} couldn't be fetched from the web")
}

#[cfg(test)]
mod tests {
    use super::*;
    use atelier_core::{BlockKind, Caret};
    use gpui::{
        Entity, ExternalPaths, FileDropEvent, Modifiers, TestAppContext, VisualTestContext, point,
    };

    use crate::editor::test_support::open_editor;

    const PAGE: &[(BlockKind, &str, usize)] = &[
        (BlockKind::Title, "T", 0),
        (BlockKind::Paragraph, "text", 0),
    ];

    /// The header of a PNG of 1000 × 1000 pixels: enough for the core to
    /// accept it and read its size (GPUI can't decode it, which the tests
    /// don't need).
    fn square_png() -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1000u32.to_be_bytes());
        png.extend_from_slice(&1000u32.to_be_bytes());
        png
    }

    fn cover(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<PageCover> {
        editor.read_with(cx, |editor, _| editor.page().cover)
    }

    fn set_cover(editor: &Entity<Editor>, bytes: &[u8], cx: &mut VisualTestContext) {
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_document();
            editor.set_cover_image(page, bytes.to_vec(), cx);
        });
        cx.run_until_parked();
    }

    #[test]
    fn a_tall_image_overflows_vertically_and_a_wide_one_on_the_sides() {
        let tall = cover_layout((1000, 1000), 800., 200., 50.);
        assert_eq!((tall.width, tall.height), (800., 800.));
        assert_eq!((tall.left, tall.top), (0., -300.), "the middle band");
        assert_eq!(
            cover_layout((1000, 1000), 800., 200., 0.).top,
            0.,
            "the top"
        );
        assert_eq!(cover_layout((1000, 1000), 800., 200., 100.).top, -600.);
        let wide = cover_layout((4000, 500), 800., 200., 50.);
        assert_eq!((wide.width, wide.height), (1600., 200.));
        assert_eq!((wide.left, wide.top), (-400., 0.), "centered on the sides");
    }

    #[test]
    fn the_veil_is_the_tiny_copy_blurred_at_the_same_size() {
        // A tiny copy, half black and half white.
        let mut tiny = image::RgbaImage::new(40, 20);
        for (x, _, pixel) in tiny.enumerate_pixels_mut() {
            let value = if x < 20 { 0 } else { 255 };
            *pixel = image::Rgba([value, value, value, 255]);
        }
        let mut tiny_png = Vec::new();
        tiny.write_to(
            &mut std::io::Cursor::new(&mut tiny_png),
            image::ImageFormat::Png,
        )
        .unwrap();
        let veil = veil_copy(&tiny_png).expect("a PNG");
        let veil = image::load_from_memory(&veil).unwrap().to_rgba8();
        assert_eq!(veil.dimensions(), (40, 20));
        // The sharp edge between the halves is gone.
        let left_of_edge = veil.get_pixel(18, 10)[0];
        let right_of_edge = veil.get_pixel(21, 10)[0];
        assert!(
            left_of_edge > 40 && right_of_edge < 215,
            "{left_of_edge} {right_of_edge}"
        );
        // Every pixel hides the image under it, up to the edges.
        assert!(veil.pixels().all(|pixel| pixel[3] == 255));
        assert!(veil_copy(b"not a png").is_none());
    }

    #[test]
    fn heic_photos_are_recognized_by_their_brand() {
        assert!(is_heic(b"\0\0\0\x18ftypheic\0\0\0\0"));
        assert!(is_heic(b"\0\0\0\x18ftypmif1\0\0\0\0"));
        assert!(!is_heic(b"\0\0\0\x18ftypisom\0\0\0\0"), "an MP4 video");
        assert!(!is_heic(&square_png()));
    }

    #[gpui::test]
    fn an_image_becomes_the_cover_and_undo_takes_it_away(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        set_cover(&editor, &square_png(), cx);
        let image = cover(&editor, cx).unwrap().image().unwrap();
        editor.update(cx, |editor, _| {
            assert_eq!(
                editor.workspace.asset(image).as_deref(),
                Some(square_png().as_slice())
            );
        });
        assert!(
            cx.debug_bounds("remove-cover").is_some(),
            "the cover is drawn"
        );
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(cover(&editor, cx), None);
    }

    #[gpui::test]
    fn a_menu_over_a_row_page_with_a_cover_draws_its_blur(cx: &mut TestAppContext) {
        let mut workspace = atelier_core::Workspace::new();
        let books = workspace.create_database("Books");
        let status = workspace
            .add_property(
                books,
                "Status",
                atelier_core::PropertyType::status_with_default_options(),
            )
            .unwrap();
        let dune = workspace.add_database_row(books, "Dune").unwrap();
        let (editor, cx) =
            crate::editor::test_support::open_editor_on(cx, workspace, dune, Caret::new(0, 0));
        set_cover(&editor, &square_png(), cx);
        editor.update(cx, |editor, cx| {
            editor.stand_in_for_tiny_copies();
            cx.notify();
        });
        cx.run_until_parked();
        // The status menu opens in the page's properties, inside the
        // block list, over the cover's blur.
        editor.update(cx, |editor, cx| editor.start_cell_edit(dune, status, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("options-menu").is_some());
    }

    #[gpui::test]
    fn the_page_and_the_side_panel_keep_their_covers_decoded(cx: &mut TestAppContext) {
        let mut workspace = atelier_core::Workspace::new();
        let books = workspace.create_database("Books");
        let dune = workspace.add_database_row(books, "Dune").unwrap();
        let (editor, cx) =
            crate::editor::test_support::open_editor_on(cx, workspace, books, Caret::new(0, 0));
        set_cover(&editor, &square_png(), cx);
        let mut other_png = square_png();
        other_png.push(0);
        editor.update(cx, |editor, cx| {
            editor.set_cover_image(dune, other_png, cx);
            editor.open_row_from(None, dune, cx);
        });
        cx.run_until_parked();
        // Drawn again, neither pane decodes its cover anew.
        editor.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| assert_eq!(editor.cover_images.len(), 2));
    }

    #[gpui::test]
    fn a_cover_opened_in_the_side_panel_is_placed_at_once(cx: &mut TestAppContext) {
        let mut workspace = atelier_core::Workspace::new();
        let books = workspace.create_database("Books");
        let dune = workspace.add_database_row(books, "Dune").unwrap();
        let (editor, cx) =
            crate::editor::test_support::open_editor_on(cx, workspace, books, Caret::new(0, 0));
        editor.update(cx, |editor, cx| {
            editor.set_cover_image(dune, square_png(), cx);
            editor.open_row_from(None, dune, cx);
        });
        cx.run_until_parked();
        // The panel's first frame measures the cover's frame and draws no
        // image: a centred image would then jump to its place.
        editor.read_with(cx, |editor, _| {
            assert!(editor.panel_has_focus);
            assert_eq!(editor.pane.cover_image_bounds.get(), None);
        });
        // The next frame places it: a square image is taller than its
        // frame.
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let image = editor.pane.cover_image_bounds.get().expect("drawn");
            assert!(
                f32::from(image.size.height) > theme::PAGE_COVER_HEIGHT,
                "{image:?}"
            );
        });
    }

    /// A page with a cover, left for another page with its own cover.
    fn cover_left_for_another(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        set_cover(&editor, &square_png(), cx);
        let other = editor.update(cx, |editor, cx| {
            let other = editor.workspace.create_page("Other");
            let mut other_png = square_png();
            other_png.push(1);
            editor.set_cover_image(other, other_png, cx);
            other
        });
        cx.run_until_parked();
        editor.update(cx, |editor, cx| editor.open_document(other, cx));
        cx.run_until_parked();
        (editor, cx)
    }

    #[gpui::test]
    fn a_new_page_fades_its_cover_in_over_the_one_left(cx: &mut TestAppContext) {
        let (_, cx) = cover_left_for_another(cx);
        assert!(
            cx.debug_bounds("previous-cover").is_some(),
            "the cover left, under the new one"
        );
    }

    #[gpui::test]
    fn the_cover_left_is_forgotten_once_the_fade_ends(cx: &mut TestAppContext) {
        let (editor, cx) = cover_left_for_another(cx);
        editor.update(cx, |editor, cx| {
            let fade = editor.pane.cover_fade.as_mut().expect("fading");
            fade.start -= COVER_FADE_DURATION;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("previous-cover").is_none());
        editor.read_with(cx, |editor, _| assert!(editor.pane.cover_fade.is_none()));
    }

    #[gpui::test]
    fn reduced_motion_shows_the_new_cover_at_once(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (editor, cx) = cover_left_for_another(cx);
        assert!(cx.debug_bounds("previous-cover").is_none());
        editor.read_with(cx, |editor, _| assert!(editor.pane.cover_fade.is_none()));
    }

    #[gpui::test]
    fn a_cover_that_arrives_fades_in_over_the_page(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        set_cover(&editor, &square_png(), cx);
        editor.read_with(cx, |editor, _| {
            let fade = editor.pane.cover_fade.as_ref().expect("fading in");
            assert!(fade.previous.is_none(), "over the page, not another cover");
        });
        assert!(cx.debug_bounds("previous-cover").is_none());
    }

    #[gpui::test]
    fn covers_fetched_after_an_import_are_set_with_their_address(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_document();
            let other = editor.workspace.create_page("Other");
            let web_cover = |document, address: &str| WebCover {
                document,
                address: address.to_string(),
                vertical_position: 22,
            };
            editor.apply_imported_covers(
                vec![
                    (
                        web_cover(page, "https://images.example.com/sky.png"),
                        Some(square_png()),
                    ),
                    (
                        web_cover(other, "https://images.example.com/gone.png"),
                        None,
                    ),
                ],
                cx,
            );
            let shown = editor.workspace.page(page).unwrap();
            assert!(matches!(
                shown.cover,
                Some(PageCover::Image {
                    vertical_position: 22,
                    ..
                })
            ));
            assert_eq!(
                shown.cover_address.as_deref(),
                Some("https://images.example.com/sky.png")
            );
            assert_eq!(editor.workspace.page(other).unwrap().cover, None);
            let notice = editor.notice.as_ref().map(ToString::to_string);
            assert!(
                notice.as_deref().unwrap_or_default().contains("“Other”"),
                "the page whose cover failed is named: {notice:?}"
            );
            assert_eq!(editor.workspace.validate(), Ok(()));
        });
    }

    #[test]
    fn imported_covers_are_fetched_a_few_at_a_time_in_their_order() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let running = AtomicUsize::new(0);
        let most_at_once = AtomicUsize::new(0);
        let results = in_parallel((0..20).collect(), 4, |number: &usize| {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            most_at_once.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
            running.fetch_sub(1, Ordering::SeqCst);
            number * 10
        });
        let expected: Vec<(usize, usize)> = (0..20).map(|number| (number, number * 10)).collect();
        assert_eq!(results, expected);
        let most_at_once = most_at_once.load(Ordering::SeqCst);
        assert!(
            (2..=4).contains(&most_at_once),
            "several at once, never more than 4: {most_at_once}"
        );
    }

    #[test]
    fn the_notice_of_failed_covers_names_their_pages() {
        let titles = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(
            failed_covers_notice(&titles(&["Abzu"])),
            "The cover of “Abzu” couldn't be fetched from the web"
        );
        assert_eq!(
            failed_covers_notice(&titles(&["Abzu", ""])),
            "The covers of “Abzu” and “Untitled” couldn't be fetched from the web"
        );
        assert_eq!(
            failed_covers_notice(&titles(&["Abzu", "Gris", "Hades", "Omno", "Journey"])),
            "The covers of “Abzu”, “Gris”, “Hades” and 2 other pages couldn't be fetched from the web"
        );
    }

    #[gpui::test]
    fn an_image_file_is_read_then_becomes_the_cover(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("cover.png");
        std::fs::write(&path, square_png()).unwrap();
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_document();
            editor.set_cover_from_file(page, path, cx);
        });
        cx.run_until_parked();
        assert!(cover(&editor, cx).is_some());
    }

    #[gpui::test]
    fn dragging_the_image_while_repositioning_moves_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        set_cover(&editor, &square_png(), cx);
        cx.run_until_parked();
        let cover_bounds = cx.debug_bounds("page-cover").unwrap();
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_document();
            editor.start_cover_reposition(page, cx);
        });
        cx.run_until_parked();
        let start = cover_bounds.center();
        // Down by 50 pixels: more of the image's top shows.
        let end = start + point(px(0.), px(50.));
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        assert_eq!(
            cover(&editor, cx).unwrap().vertical_position().unwrap(),
            50,
            "not saved yet"
        );
        editor.update(cx, |editor, cx| editor.save_cover_position(cx));
        let saved = cover(&editor, cx).unwrap().vertical_position().unwrap();
        assert!(saved < 50, "{saved}");
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(
            cover(&editor, cx).unwrap().vertical_position().unwrap(),
            50,
            "one undo step"
        );
    }

    #[gpui::test]
    fn the_paper_knows_where_the_image_and_its_frame_are(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        // A wide image: taller than the frame once it fills its width.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1920u32.to_be_bytes());
        png.extend_from_slice(&1080u32.to_be_bytes());
        set_cover(&editor, &png, cx);
        editor.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let frame = cx.debug_bounds("page-cover").unwrap();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.cover_frame_bounds.get(), Some(frame));
            let image = editor.pane.cover_image_bounds.get().unwrap();
            // Centered: as much of the image above the frame as below it.
            let above = frame.top() - image.top();
            let below = image.bottom() - frame.bottom();
            assert!(
                above > px(0.) && (above - below).abs() < px(1.),
                "{image:?}"
            );
        });
    }

    #[gpui::test]
    fn escape_cancels_a_reposition(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        set_cover(&editor, &square_png(), cx);
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_document();
            editor.start_cover_reposition(page, cx);
        });
        cx.simulate_keystrokes("escape");
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.cover_reposition.is_none())
        });
    }

    #[gpui::test]
    fn remove_takes_the_cover_away(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        set_cover(&editor, &square_png(), cx);
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_document();
            editor.remove_cover(page, cx);
        });
        assert_eq!(cover(&editor, cx), None);
    }

    #[gpui::test]
    fn a_file_that_is_not_an_image_is_refused_with_a_notice(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        set_cover(&editor, b"%PDF-1.7", cx);
        assert_eq!(cover(&editor, cx), None);
        editor.read_with(cx, |editor, _| {
            let notice = editor.notice.as_ref().unwrap().to_string();
            assert!(notice.contains("not a PNG"), "{notice}");
        });
    }

    #[gpui::test]
    fn add_cover_is_offered_only_without_one(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        cx.run_until_parked();
        assert!(cx.debug_bounds("add-page-cover").is_some());
        set_cover(&editor, &square_png(), cx);
        assert!(cx.debug_bounds("add-page-cover").is_none());
        assert!(
            cx.debug_bounds("add-page-icon").is_some(),
            "the icon is still missing"
        );
    }

    #[gpui::test]
    fn a_pattern_cover_is_drawn_without_reposition(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_document();
            editor.workspace.edit_page(page, |page| {
                page.cover = Some(PageCover::Pattern(atelier_core::CoverPattern::DotGrid));
            });
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("page-cover").is_some());
        assert!(cx.debug_bounds("change-cover").is_some());
        assert!(
            cx.debug_bounds("reposition-cover").is_none(),
            "a pattern has nothing to move"
        );
        editor.update(cx, |editor, cx| {
            let page = editor.history.current_document();
            editor.start_cover_reposition(page, cx);
        });
        editor.read_with(cx, |editor, _| {
            assert!(editor.pane.cover_reposition.is_none())
        });
    }

    #[gpui::test]
    fn add_cover_lights_up_while_files_are_dragged_over_the_window(cx: &mut TestAppContext) {
        let (_, cx) = open_editor(cx, PAGE, Caret::new(0, 0));
        cx.run_until_parked();
        assert!(cx.debug_bounds("add-page-cover-drop-target").is_none());
        let paths = ExternalPaths(vec![std::path::PathBuf::from("/tmp/cover.png")].into());
        cx.simulate_event(FileDropEvent::Entered {
            position: point(px(400.), px(300.)),
            paths,
        });
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("add-page-cover-drop-target").is_some(),
            "shown at once, lit, even without the mouse over the title"
        );
        cx.simulate_event(FileDropEvent::Exited);
        cx.run_until_parked();
        assert!(cx.debug_bounds("add-page-cover-drop-target").is_none());
    }

    #[gpui::test]
    fn add_cover_stays_quiet_while_files_that_are_not_images_are_dragged(cx: &mut TestAppContext) {
        let (_, cx) = open_editor(cx, PAGE, Caret::new(0, 0));
        cx.run_until_parked();
        let paths = ExternalPaths(vec![std::path::PathBuf::from("/tmp/notes.pdf")].into());
        cx.simulate_event(FileDropEvent::Entered {
            position: point(px(400.), px(300.)),
            paths,
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("add-page-cover-drop-target").is_none());
        cx.simulate_event(FileDropEvent::Exited);
    }

    #[gpui::test]
    fn files_dragged_over_the_title_show_no_drop_line_and_become_the_cover(
        cx: &mut TestAppContext,
    ) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 0));
        cx.run_until_parked();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("sky.png");
        std::fs::write(&file, square_png()).unwrap();
        let title = editor
            .read_with(cx, |editor, _| editor.pane.block_list.bounds_for_item(0))
            .unwrap();
        let over_title = point(title.center().x, title.bottom() - px(4.));
        cx.simulate_event(FileDropEvent::Entered {
            position: over_title,
            paths: ExternalPaths(vec![file].into()),
        });
        cx.simulate_event(FileDropEvent::Pending {
            position: over_title,
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(editor.pane.file_drop_before, None, "no line over the title");
        });
        cx.simulate_event(FileDropEvent::Submit {
            position: over_title,
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert!(matches!(editor.page().cover, Some(PageCover::Image { .. })));
            assert_eq!(editor.page().blocks.len(), 2, "no block was added");
        });
    }

    #[gpui::test]
    fn files_dropped_below_the_last_block_go_after_it(cx: &mut TestAppContext) {
        let (editor, cx) = open_editor(cx, PAGE, Caret::new(0, 0));
        cx.run_until_parked();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("photo.png");
        std::fs::write(&file, square_png()).unwrap();
        let last = editor
            .read_with(cx, |editor, _| editor.pane.block_list.bounds_for_item(1))
            .unwrap();
        // Far below the last block, in the margin on the right.
        let below = point(last.right() - px(2.), last.bottom() + px(120.));
        cx.simulate_event(FileDropEvent::Entered {
            position: below,
            paths: ExternalPaths(vec![file].into()),
        });
        cx.simulate_event(FileDropEvent::Pending { position: below });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            assert_eq!(
                editor.pane.file_drop_before,
                Some(2),
                "the line after the last block"
            );
        });
        cx.simulate_event(FileDropEvent::Submit { position: below });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            let blocks = &editor.page().blocks;
            assert_eq!(blocks[1].text, "text");
            assert!(
                matches!(blocks[2].kind, BlockKind::Image { .. }),
                "{blocks:?}"
            );
            assert_eq!(editor.page().cover, None);
        });
    }
}
