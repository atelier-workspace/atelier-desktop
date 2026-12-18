//! The images the editor draws (image blocks, covers on gallery cards),
//! decoded into smaller copies that fit where they are shown.
//!
//! A phone photo has about 12 million pixels: decoded as is, it takes about
//! 48 MB, even on a card 240 pixels wide. So each image is decoded **once
//! for each use** ([`ImageUse`]) at the size that use needs on a Retina
//! screen, never larger than the photo itself, and turned the way the
//! camera says (EXIF orientation). Reading a photo from the encrypted
//! workspace (about 20 ms) and decoding it take a moment, so both happen
//! off the interface's thread (ADR 0021); until then, its place is drawn
//! empty. A few images are decoded at once ([`DECODES_AT_ONCE`]), so the
//! interface keeps some of the computer's cores while a gallery fills up;
//! the last asked for come first, since they are what the user now looks
//! at, and an image no longer on screen by its turn is not decoded.
//!
//! The editor keeps the copies drawn last ([`ImageUse::kept_count`] of each
//! use), never forgetting one drawn in the current frame: a screen showing
//! more images than that would otherwise decode them again at every frame.
//! A forgotten copy is also removed from the window's textures (see
//! [`Editor::release_forgotten_images`]).

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use atelier_core::{AssetId, PendingAsset, image_size};
use gpui::{Context, RenderImage, Window};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader};

use super::Editor;
use atelier_core::CardSize;

use super::gallery::{card_cover_height, max_card_width};
use crate::theme;

/// Pixels of a Retina screen per point of the interface: copies are made
/// for it, so they stay sharp there.
const SCREEN_SCALE: f32 = 2.;

/// How many images are decoded at the same time. Each one keeps a core
/// busy for a moment; scrolling a gallery of photos decoded them all at
/// once before, and the interface missed frames for lack of cores.
const DECODES_AT_ONCE: usize = 4;

/// Where an image is drawn, which sets the size of its decoded copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ImageUse {
    /// An image block: at most the page's width, the whole image.
    Block,
    /// The cover band of a gallery card of a size: the image fills the
    /// band, cropped.
    CardCover(CardSize),
}

impl ImageUse {
    /// The size of the copy, in pixels, for an image of `natural_size`:
    /// as small as the use allows, never larger than the image.
    pub(super) fn copy_size(self, natural_size: (u32, u32)) -> (u32, u32) {
        let (natural_width, natural_height) = natural_size;
        if natural_width == 0 || natural_height == 0 {
            return natural_size;
        }
        let (width, height) = (natural_width as f32, natural_height as f32);
        let scale = match self {
            ImageUse::Block => (theme::PAGE_WIDTH * SCREEN_SCALE) / width,
            // Fills the band both ways; the extra is cropped when drawn.
            ImageUse::CardCover(card_size) => f32::max(
                max_card_width(card_size) * SCREEN_SCALE / width,
                card_cover_height(card_size) * SCREEN_SCALE / height,
            ),
        }
        .min(1.);
        (
            ((width * scale).round() as u32).max(1),
            ((height * scale).round() as u32).max(1),
        )
    }

    /// How many copies of this use the editor keeps besides those drawn in
    /// the current frame: about 6 MB each for a block, 0.5 MB for a card.
    fn kept_count(self) -> usize {
        match self {
            ImageUse::Block => 24,
            ImageUse::CardCover(_) => 200,
        }
    }
}

/// An image decoded for one use.
pub(super) struct DecodedImage {
    /// The copy to draw; `None` while it is decoded, or if it can't be.
    pub(super) copy: Option<Arc<RenderImage>>,
    /// The frame it was last drawn in: the oldest go first.
    last_drawn: u64,
}

/// The decoded images, by image and use.
#[derive(Default)]
pub(super) struct DecodedImages {
    images: HashMap<(AssetId, ImageUse), DecodedImage>,
    /// Copies forgotten since the last frame, still in the window's
    /// textures.
    forgotten: Vec<Arc<RenderImage>>,
    /// Images waiting for their turn to be decoded, the last asked for at
    /// the end: it is decoded first.
    waiting: Vec<WaitingImage>,
    /// How many images are being read and decoded, at most
    /// [`DECODES_AT_ONCE`].
    decoding_count: usize,
    /// The natural width and height of the images read so far, in pixels,
    /// kept for the whole session (a few bytes each): an image block takes
    /// its real height as soon as its image was read once.
    natural_sizes: HashMap<AssetId, (u32, u32)>,
}

/// An image waiting to be read and decoded.
struct WaitingImage {
    image: AssetId,
    image_use: ImageUse,
    /// Its bytes, read off the interface's thread when its turn comes.
    pending: PendingAsset,
}

impl DecodedImages {
    /// The image decoded for `image_use`, if it was asked for.
    pub(super) fn get(&self, image: AssetId, image_use: ImageUse) -> Option<&DecodedImage> {
        self.images.get(&(image, image_use))
    }

    /// Gives copies the editor no longer keeps (a picture fetched from the
    /// web) to the window, to be removed from its textures.
    pub(super) fn forget_copies(&mut self, copies: Vec<Arc<RenderImage>>) {
        self.forgotten.extend(copies);
    }

    /// Forgets every copy of `image`, and that it was asked for: one drawn
    /// empty because it was missing (still on its way from another
    /// device) is read again when next drawn.
    pub(super) fn forget_image(&mut self, image: AssetId) {
        let uses: Vec<(AssetId, ImageUse)> = self
            .images
            .keys()
            .filter(|(kept, _)| *kept == image)
            .copied()
            .collect();
        for key in uses {
            if let Some(copy) = self.images.remove(&key).and_then(|decoded| decoded.copy) {
                self.forgotten.push(copy);
            }
        }
        self.waiting.retain(|waiting| waiting.image != image);
    }

    /// The natural width and height of `image` in pixels, once it was read.
    pub(super) fn natural_size(&self, image: AssetId) -> Option<(u32, u32)> {
        self.natural_sizes.get(&image).copied()
    }

    /// The copy of `image` for `image_use`, once decoded.
    pub(super) fn copy(&self, image: AssetId, image_use: ImageUse) -> Option<Arc<RenderImage>> {
        self.get(image, image_use)?.copy.clone()
    }

    /// Forgets the copies of `image_use` drawn longest ago while there are
    /// more than it keeps, sparing those drawn in `current_frame`.
    fn forget_old(&mut self, image_use: ImageUse, current_frame: u64) {
        let mut of_this_use: Vec<(AssetId, u64)> = self
            .images
            .iter()
            .filter(|((_, kept_use), _)| *kept_use == image_use)
            .map(|((image, _), decoded)| (*image, decoded.last_drawn))
            .collect();
        let excess = of_this_use.len().saturating_sub(image_use.kept_count());
        if excess == 0 {
            return;
        }
        of_this_use.sort_by_key(|&(_, last_drawn)| last_drawn);
        let forgotten: HashSet<AssetId> = of_this_use
            .into_iter()
            .take_while(|&(_, last_drawn)| last_drawn < current_frame)
            .take(excess)
            .map(|(image, _)| image)
            .collect();
        for image in forgotten {
            if let Some(decoded) = self.images.remove(&(image, image_use))
                && let Some(copy) = decoded.copy
            {
                self.forgotten.push(copy);
            }
        }
        let images = &self.images;
        self.waiting
            .retain(|waiting| images.contains_key(&(waiting.image, waiting.image_use)));
    }

    /// The next image to decode if one may start now: the last asked for
    /// still on screen (drawn in `current_frame`). Those waiting but no
    /// longer on screen are forgotten on the way; they are asked for again
    /// if they come back.
    fn next_to_decode(&mut self, current_frame: u64) -> Option<WaitingImage> {
        if self.decoding_count >= DECODES_AT_ONCE {
            return None;
        }
        while let Some(waiting) = self.waiting.pop() {
            let key = (waiting.image, waiting.image_use);
            match self.images.get(&key) {
                Some(decoded) if decoded.last_drawn >= current_frame => {
                    self.decoding_count += 1;
                    return Some(waiting);
                }
                Some(_) => {
                    self.images.remove(&key);
                }
                None => {}
            }
        }
        None
    }
}

/// Decodes `bytes` into a copy of the size `image_use` needs, turned the
/// way the camera says, as the window draws it (blue, green, red, alpha).
/// `None` if the image can't be decoded. Animated GIFs keep their first
/// frame.
pub(super) fn decode_copy(bytes: &[u8], image_use: ImageUse) -> Option<RenderImage> {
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
    let (width, height) = image_use.copy_size((picture.width(), picture.height()));
    let mut pixels = if (width, height) == (picture.width(), picture.height()) {
        picture.into_rgba8()
    } else {
        picture.thumbnail_exact(width, height).into_rgba8()
    };
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(RenderImage::new(vec![Frame::new(pixels)]))
}

impl Editor {
    /// Makes sure `image` is decoded for `image_use` (read and decoded off
    /// the interface's thread the first time; the window is drawn again
    /// when it is ready), and marks it as drawn in this frame.
    pub(super) fn keep_image_decoded(
        &mut self,
        image: AssetId,
        image_use: ImageUse,
        cx: &mut Context<Self>,
    ) {
        let frame = self.frame_number;
        if let Some(decoded) = self.decoded_images.images.get_mut(&(image, image_use)) {
            decoded.last_drawn = frame;
            return;
        }
        let pending = self.workspace.pending_asset(image);
        self.decoded_images.images.insert(
            (image, image_use),
            DecodedImage {
                copy: None,
                last_drawn: frame,
            },
        );
        self.decoded_images.forget_old(image_use, frame);
        self.decoded_images.waiting.push(WaitingImage {
            image,
            image_use,
            pending,
        });
        self.start_waiting_decodes(cx);
    }

    /// Starts reading and decoding waiting images, as many as may run at
    /// once, off the interface's thread. Each one's natural size is kept as
    /// soon as it is read; its copy, when decoded, is kept (unless forgotten
    /// meanwhile), lets the next start, and draws the window again.
    fn start_waiting_decodes(&mut self, cx: &mut Context<Self>) {
        while let Some(WaitingImage {
            image,
            image_use,
            pending,
        }) = self.decoded_images.next_to_decode(self.frame_number)
        {
            let background = cx.background_executor().clone();
            cx.spawn(async move |editor, cx| {
                let reading = background.spawn(async move { pending.read() });
                let bytes = match reading.await {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        log::warn!("an image can't be read: {error}");
                        None
                    }
                };
                let copy = match bytes {
                    Some(bytes) => {
                        if let Some(size) = image_size(&bytes) {
                            editor
                                .update(cx, |editor, cx| {
                                    editor.remember_natural_size(image, size, cx);
                                })
                                .ok();
                        }
                        background
                            .spawn(async move { decode_copy(&bytes, image_use) })
                            .await
                    }
                    None => None,
                };
                editor
                    .update(cx, |editor, cx| {
                        editor.decoded_images.decoding_count -= 1;
                        // Forgotten meanwhile: nothing to keep it for.
                        if let Some(copy) = copy
                            && let Some(decoded) =
                                editor.decoded_images.images.get_mut(&(image, image_use))
                        {
                            decoded.copy = Some(Arc::new(copy));
                            cx.notify();
                        }
                        editor.start_waiting_decodes(cx);
                    })
                    .ok();
            })
            .detach();
        }
    }

    /// Keeps the natural size of `image`, read from its bytes, and draws the
    /// window again if it is new: an image block takes its real height.
    fn remember_natural_size(&mut self, image: AssetId, size: (u32, u32), cx: &mut Context<Self>) {
        if self.decoded_images.natural_sizes.insert(image, size) != Some(size) {
            cx.notify();
        }
    }

    /// Removes the copies forgotten since the last frame from the window's
    /// textures, where they would stay otherwise. Called while drawing.
    pub(super) fn release_forgotten_images(&mut self, window: &mut Window) {
        for copy in self.decoded_images.forgotten.drain(..) {
            window.drop_image(copy).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_is_copied_at_the_size_its_use_needs() {
        // A 12-megapixel photo, landscape.
        let photo = (4000, 3000);
        let (block_width, block_height) = ImageUse::Block.copy_size(photo);
        assert_eq!(
            block_width,
            (theme::PAGE_WIDTH * SCREEN_SCALE).round() as u32
        );
        assert_eq!(block_height, (block_width as f32 * 0.75).round() as u32);
        // The card's band is wide and low: the copy fills its width, and
        // more than its height.
        let (card_width, card_height) = ImageUse::CardCover(CardSize::Medium).copy_size(photo);
        assert_eq!(
            card_width,
            (max_card_width(CardSize::Medium) * SCREEN_SCALE).round() as u32
        );
        assert!(card_height as f32 >= card_cover_height(CardSize::Medium) * SCREEN_SCALE);
    }

    #[test]
    fn a_small_image_is_never_enlarged() {
        assert_eq!(ImageUse::Block.copy_size((300, 200)), (300, 200));
        assert_eq!(
            ImageUse::CardCover(CardSize::Medium).copy_size((100, 50)),
            (100, 50)
        );
        assert_eq!(ImageUse::Block.copy_size((0, 0)), (0, 0));
    }

    #[test]
    fn a_png_is_decoded_into_a_smaller_copy() {
        let photo = image::RgbImage::from_pixel(1000, 750, image::Rgb([200, 30, 10]));
        let mut png = Vec::new();
        DynamicImage::ImageRgb8(photo)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let copy = decode_copy(&png, ImageUse::CardCover(CardSize::Medium)).expect("a valid PNG");
        let size = copy.size(0);
        assert_eq!(
            (u32::from(size.width), u32::from(size.height)),
            ImageUse::CardCover(CardSize::Medium).copy_size((1000, 750))
        );
        // Red comes last, as the window draws it.
        let first_pixel = &copy.as_bytes(0).unwrap()[..4];
        assert_eq!(first_pixel, [10, 30, 200, 255]);
        assert!(decode_copy(b"not an image", ImageUse::Block).is_none());
    }

    /// `decoded` asked for `image` in `frame`, as `keep_image_decoded` does.
    fn ask_for(decoded: &mut DecodedImages, image: AssetId, frame: u64) {
        decoded.images.insert(
            (image, ImageUse::CardCover(CardSize::Medium)),
            DecodedImage {
                copy: None,
                last_drawn: frame,
            },
        );
        decoded.waiting.push(WaitingImage {
            image,
            image_use: ImageUse::CardCover(CardSize::Medium),
            pending: atelier_core::Workspace::new().pending_asset(image),
        });
    }

    #[test]
    fn a_few_images_are_decoded_at_once_the_last_asked_for_first() {
        let mut decoded = DecodedImages::default();
        let images: Vec<AssetId> = (0..DECODES_AT_ONCE + 2).map(|_| AssetId::new()).collect();
        for &image in &images {
            ask_for(&mut decoded, image, 1);
        }
        let started: Vec<AssetId> = std::iter::from_fn(|| decoded.next_to_decode(1))
            .map(|waiting| waiting.image)
            .collect();
        let last_asked_for: Vec<AssetId> =
            images.iter().rev().take(DECODES_AT_ONCE).copied().collect();
        assert_eq!(started, last_asked_for);
        // One done: the next may start.
        decoded.decoding_count -= 1;
        assert_eq!(
            decoded.next_to_decode(1).map(|waiting| waiting.image),
            Some(images[1])
        );
    }

    #[test]
    fn an_image_no_longer_on_screen_is_not_decoded() {
        let mut decoded = DecodedImages::default();
        let scrolled_past = AssetId::new();
        let on_screen = AssetId::new();
        ask_for(&mut decoded, scrolled_past, 1);
        ask_for(&mut decoded, on_screen, 2);
        decoded
            .images
            .get_mut(&(on_screen, ImageUse::CardCover(CardSize::Medium)))
            .unwrap()
            .last_drawn = 3;
        assert_eq!(
            decoded.next_to_decode(3).map(|waiting| waiting.image),
            Some(on_screen)
        );
        assert!(decoded.next_to_decode(3).is_none());
        // Forgotten, so it is asked for again if it comes back.
        assert!(
            decoded
                .get(scrolled_past, ImageUse::CardCover(CardSize::Medium))
                .is_none()
        );
    }

    #[test]
    fn an_image_forgotten_is_asked_for_again() {
        let mut decoded = DecodedImages::default();
        let photo = AssetId::new();
        ask_for(&mut decoded, photo, 1);
        let card = ImageUse::CardCover(CardSize::Medium);
        assert!(decoded.get(photo, card).is_some());

        decoded.forget_image(photo);

        assert!(decoded.get(photo, card).is_none());
        assert!(decoded.waiting.is_empty(), "its old read is dropped too");
    }

    #[test]
    fn old_copies_are_forgotten_but_never_those_on_screen() {
        let mut decoded = DecodedImages::default();
        let kept = ImageUse::Block.kept_count();
        let images: Vec<AssetId> = (0..kept + 3).map(|_| AssetId::new()).collect();
        for (frame, &image) in images.iter().enumerate() {
            decoded.images.insert(
                (image, ImageUse::Block),
                DecodedImage {
                    copy: None,
                    last_drawn: frame as u64,
                },
            );
        }
        decoded.forget_old(ImageUse::Block, 100);
        assert_eq!(decoded.images.len(), kept);
        assert!(
            decoded.get(images[0], ImageUse::Block).is_none(),
            "the oldest go"
        );
        assert!(decoded.get(images[kept + 2], ImageUse::Block).is_some());

        // All drawn in the current frame: none is forgotten.
        let mut on_screen = DecodedImages::default();
        for &image in &images {
            on_screen.images.insert(
                (image, ImageUse::Block),
                DecodedImage {
                    copy: None,
                    last_drawn: 7,
                },
            );
        }
        on_screen.forget_old(ImageUse::Block, 7);
        assert_eq!(on_screen.images.len(), kept + 3);
    }
}
