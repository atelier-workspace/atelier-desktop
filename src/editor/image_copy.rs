//! Copying an image, on a page or on a board, so that it can be pasted
//! anywhere: another app, or another workspace.
//!
//! - One image copied on its own goes in the clipboard as the picture
//!   itself. This window also remembers what was copied exactly (its width,
//!   its place, its address): pasted here, it comes back as it was, and
//!   shares the image the workspace already keeps.
//! - Images among other blocks are copied by their id, which means nothing
//!   in another workspace: pasted there, they are left out with a notice,
//!   rather than drawn as empty frames for ever.

use atelier_core::{AssetId, Block, BlockKind, DocumentId, ElementId, ElementKind, ImageKind};
use gpui::{ClipboardEntry, ClipboardItem, Context, Image, ImageFormat};

use super::Editor;

/// The last image copied on its own from this window.
pub(super) struct CopiedImage {
    /// The picture in the clipboard, to know it again.
    picture: u64,
    /// The image it shows, in this workspace.
    image: AssetId,
    /// What was copied, as `encode_blocks` or `encode_board_clip` writes it.
    content: String,
}

/// The format of a kept image, as the clipboard names it.
fn clipboard_format(kind: ImageKind) -> ImageFormat {
    match kind {
        ImageKind::Png => ImageFormat::Png,
        ImageKind::Jpeg => ImageFormat::Jpeg,
        ImageKind::Gif => ImageFormat::Gif,
        ImageKind::Webp => ImageFormat::Webp,
    }
}

impl Editor {
    /// Puts the picture `image` in the clipboard, and remembers `content`
    /// (what was copied, encoded) for a paste in this window. Returns
    /// `false`, changing nothing, when the image isn't in the workspace.
    pub(super) fn copy_image(
        &mut self,
        image: AssetId,
        content: String,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(bytes) = self.workspace.asset(image) else {
            return false;
        };
        let Some(kind) = ImageKind::of(&bytes) else {
            return false;
        };
        let picture = Image::from_bytes(clipboard_format(kind), bytes.to_vec());
        self.copied_image = Some(CopiedImage {
            picture: picture.id(),
            image,
            content,
        });
        cx.write_to_clipboard(ClipboardItem::new_image(&picture));
        true
    }

    /// What Atelier copied, encoded: written beside the clipboard's text,
    /// or remembered with the image copied from this window. `None` for
    /// what another app copied, and for a remembered image the workspace no
    /// longer has: the picture in the clipboard is then added again.
    pub(super) fn copied_content(&mut self, clipboard: &ClipboardItem) -> Option<String> {
        if let Some(metadata) = clipboard.metadata() {
            return Some(metadata.clone());
        }
        let copied = self.copied_image.as_ref()?;
        let still_there = clipboard.entries().iter().any(
            |entry| matches!(entry, ClipboardEntry::Image(image) if image.id() == copied.picture),
        );
        (still_there && self.workspace.asset(copied.image).is_some())
            .then(|| copied.content.clone())
    }

    /// Says that images or files copied among other things in another
    /// workspace were left out of a paste.
    pub(super) fn show_left_out_notice(&mut self, cx: &mut Context<Self>) {
        self.show_notice(
            "Images and files from another workspace weren't pasted: \
             copy each image on its own to bring it here",
        );
        cx.notify();
    }

    /// The images and files among `pasted`, elements of the board `board`,
    /// that this workspace doesn't have.
    pub(super) fn elements_without_asset(
        &mut self,
        board: DocumentId,
        pasted: &[ElementId],
    ) -> Vec<ElementId> {
        let shown: Vec<(ElementId, AssetId)> = self
            .workspace
            .whiteboard(board)
            .into_iter()
            .flat_map(|board| &board.elements)
            .filter(|element| pasted.contains(&element.id))
            .filter_map(|element| match element.kind {
                ElementKind::Image { image } => Some((element.id, image)),
                ElementKind::File { file, .. } => Some((element.id, file)),
                _ => None,
            })
            .collect();
        shown
            .into_iter()
            .filter(|&(_, asset)| self.workspace.asset(asset).is_none())
            .map(|(element, _)| element)
            .collect()
    }

    /// Copied blocks as this workspace can show them: without the images and
    /// files it doesn't have (they were copied in another workspace). A
    /// linked image only loses its copies: its address gives them back.
    /// Returns the blocks, and how many were left out.
    pub(super) fn blocks_with_known_assets(&mut self, blocks: Vec<Block>) -> (Vec<Block>, usize) {
        let on_the_page = self.page().block_assets();
        let copied_count = blocks.len();
        let mut is_known =
            |asset: AssetId| on_the_page.contains(&asset) || self.workspace.asset(asset).is_some();
        let kept: Vec<Block> = blocks
            .into_iter()
            .filter_map(|mut block| {
                match &mut block.kind {
                    BlockKind::Image { image: asset } | BlockKind::File { file: asset, .. } => {
                        if !is_known(*asset) {
                            return None;
                        }
                    }
                    BlockKind::LinkedImage { preview, full } => {
                        *preview = preview.filter(|&copy| is_known(copy));
                        *full = full.filter(|&copy| is_known(copy));
                    }
                    _ => {}
                }
                Some(block)
            })
            .collect();
        let left_out = copied_count - kept.len();
        (kept, left_out)
    }
}

#[cfg(test)]
mod tests {
    use atelier_core::{
        BoardClip, CanvasPoint, CanvasRect, CanvasSize, Caret, EmbedAlign, OptionColor,
        WhiteboardElement, Workspace, encode_blocks, encode_board_clip,
    };
    use gpui::{Entity, TestAppContext, VisualTestContext};

    use super::*;
    use crate::editor::image_blocks::ReadFile;
    use crate::editor::test_support::{open_editor, open_editor_on};
    use crate::editor::whiteboard_clipboard::tests::small_image;
    use crate::editor::whiteboard_view::tests::open_board;

    /// A page with a text at block 1 and an image at block 2, selected.
    fn page_with_selected_image(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext) {
        let page = &[
            (BlockKind::Title, "Trip", 0),
            (BlockKind::Paragraph, "Day one", 0),
        ];
        let (editor, cx) = open_editor(cx, page, Caret::new(1, 0));
        editor.update(cx, |editor, cx| {
            editor.place_media(1, vec![Ok(ReadFile::image(small_image()))], cx);
            editor.select_blocks(2, 2, cx);
        });
        cx.run_until_parked();
        (editor, cx)
    }

    fn images_of(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Block> {
        editor.read_with(cx, |editor, _| {
            editor
                .page()
                .blocks
                .iter()
                .filter(|block| matches!(block.kind, BlockKind::Image { .. }))
                .cloned()
                .collect()
        })
    }

    #[gpui::test]
    fn a_copied_image_is_in_the_clipboard_for_the_other_apps(cx: &mut TestAppContext) {
        let (_, cx) = page_with_selected_image(cx);
        cx.simulate_keystrokes("secondary-c");
        let clipboard = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
        let [ClipboardEntry::Image(picture)] = clipboard.entries() else {
            panic!("an image and nothing else: {clipboard:?}");
        };
        assert_eq!(picture.bytes(), small_image());
        assert_eq!(picture.format(), ImageFormat::Png);
    }

    #[gpui::test]
    fn an_image_pasted_in_its_window_keeps_its_layout_and_its_file(cx: &mut TestAppContext) {
        let (editor, cx) = page_with_selected_image(cx);
        editor.update(cx, |editor, _| {
            let block = editor.page().blocks[2].id;
            editor.edit_page(|page| page.set_media_layout(block, EmbedAlign::Right, Some(200)));
        });
        cx.simulate_keystrokes("secondary-c secondary-v");
        let images = images_of(&editor, cx);
        assert_eq!(images.len(), 2);
        assert_eq!(images[0].kind, images[1].kind, "the same image, kept once");
        assert_eq!(images[0].media, images[1].media);
    }

    #[gpui::test]
    fn an_image_copied_in_another_workspace_is_pasted_whole(cx: &mut TestAppContext) {
        // The clipboard as another window leaves it: this one remembers
        // nothing.
        let (editor, cx) = page_with_selected_image(cx);
        cx.simulate_keystrokes("secondary-c");
        let before = editor.update(cx, |editor, _| {
            editor.copied_image = None;
            editor.page().blocks.len()
        });
        cx.simulate_keystrokes("secondary-v");
        let images = images_of(&editor, cx);
        assert_eq!(images.len(), 2);
        assert_ne!(images[0].kind, images[1].kind, "added to the workspace");
        editor.update(cx, |editor, _| {
            for image in images {
                let BlockKind::Image { image } = image.kind else {
                    unreachable!()
                };
                assert_eq!(
                    editor.workspace.asset(image).as_deref(),
                    Some(&small_image()[..])
                );
            }
            assert!(editor.page().blocks.len() <= before + 2);
        });
    }

    #[gpui::test]
    fn images_of_another_workspace_among_blocks_are_left_out_with_a_notice(
        cx: &mut TestAppContext,
    ) {
        let mut elsewhere = Workspace::new();
        let image = elsewhere.add_image(small_image()).unwrap();
        let copied = [
            Block::new(BlockKind::Paragraph, "before"),
            Block::new(BlockKind::Image { image }, ""),
            Block::new(BlockKind::Paragraph, "after"),
        ];
        let mut workspace = Workspace::new();
        let page = workspace.create_page("Trip");
        let (editor, cx) = open_editor_on(cx, workspace, page, Caret::new(1, 0));
        cx.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
                "before after".to_string(),
                encode_blocks(&copied),
            ));
        });
        cx.simulate_keystrokes("secondary-v");
        assert!(images_of(&editor, cx).is_empty());
        editor.read_with(cx, |editor, _| {
            let texts: Vec<&str> = editor
                .page()
                .blocks
                .iter()
                .map(|block| block.text.as_str())
                .collect();
            assert_eq!(texts, ["Trip", "before", "after"]);
            assert!(editor.notice.is_some());
        });
    }

    #[gpui::test]
    fn a_linked_image_of_another_workspace_keeps_its_address(cx: &mut TestAppContext) {
        let mut elsewhere = Workspace::new();
        let preview = elsewhere.add_image(small_image()).ok();
        let kind = BlockKind::LinkedImage {
            preview,
            full: None,
        };
        let (editor, cx) = page_with_selected_image(cx);
        let (kept, left_out) = editor.update(cx, |editor, _| {
            editor.blocks_with_known_assets(vec![Block::new(kind, "https://example.com/a.png")])
        });
        assert_eq!(left_out, 0);
        assert_eq!(
            kept[0].kind,
            BlockKind::LinkedImage {
                preview: None,
                full: None
            }
        );
    }

    /// The kinds of what is on the board `board`.
    fn kinds_on(
        editor: &Entity<Editor>,
        board: DocumentId,
        cx: &mut VisualTestContext,
    ) -> Vec<ElementKind> {
        editor.read_with(cx, |editor, _| {
            let board = editor.workspace.whiteboard(board).unwrap();
            board
                .elements
                .iter()
                .map(|element| element.kind.clone())
                .collect()
        })
    }

    #[gpui::test]
    fn images_of_another_workspace_are_left_out_of_a_board(cx: &mut TestAppContext) {
        let mut elsewhere = Workspace::new();
        let image = elsewhere.add_image(small_image()).unwrap();
        let picture = WhiteboardElement::new(
            ElementKind::Image { image },
            CanvasRect::new(CanvasPoint::new(0., 0.), CanvasSize::new(60., 60.)),
        );
        let section = WhiteboardElement::new(
            ElementKind::Section {
                title: "Ideas".to_string(),
                color: OptionColor::Blue,
            },
            CanvasRect::new(CanvasPoint::new(120., 0.), CanvasSize::new(60., 60.)),
        );
        let clip = BoardClip {
            elements: vec![picture, section],
            strokes: Vec::new(),
        };
        let (editor, cx, [_, board, _]) = open_board(cx);
        let before = kinds_on(&editor, board, cx).len();
        cx.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(
                "Ideas".to_string(),
                encode_board_clip(&clip),
            ));
        });
        editor.update(cx, |editor, cx| assert!(editor.paste_on_board(cx)));
        let kinds = kinds_on(&editor, board, cx);
        assert_eq!(kinds.len(), before + 1, "the section alone");
        assert!(
            !kinds
                .iter()
                .any(|kind| matches!(kind, ElementKind::Image { .. }))
        );
        editor.read_with(cx, |editor, _| assert!(editor.notice.is_some()));
    }
}
