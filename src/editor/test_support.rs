//! Opening the editor in GPUI's test window, for the UI tests of the
//! editor's modules (`#[gpui::test]`).
//!
//! The window has no screen: GPUI lays the page out and runs the editor's
//! real code, and a test sends it keys (`cx.simulate_keystrokes("escape")`)
//! or mouse events, then checks the page and the editor's state. The
//! shortcuts are those of the app (`crate::commands::bind_keys`).

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use atelier_core::{
    AssetId, Atelier, Block, BlockKind, Caret, DocumentId, InsecureFileKeyVault, MemoryKeyVault,
    MemoryPageStore, OpenedAtelier, PageFormatError, PagePropertiesValues, PageStore, StoreChanges,
    StoreError, StoredDocument, Workspace, WorkspaceSettings, open_atelier,
};
use atelier_sync::AtelierSync;
use gpui::{Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, px};

use super::Editor;

/// Opens an editor on a page made of `(type, text, depth)` blocks (the first
/// one is the title), focused, with the app's shortcuts and the cursor at
/// `caret`.
pub(super) fn open_editor<'test>(
    cx: &'test mut TestAppContext,
    blocks: &[(BlockKind, &str, usize)],
    caret: Caret,
) -> (Entity<Editor>, &'test mut VisualTestContext) {
    let mut workspace = Workspace::new();
    let page_id = workspace.create_page(blocks[0].1);
    workspace.edit_page(page_id, |page| {
        page.blocks = blocks
            .iter()
            .map(|&(kind, text, depth)| Block::new(kind, text).at_depth(depth))
            .collect();
    });
    open_editor_on(cx, workspace, page_id, caret)
}

/// Opens an editor on `page_id` of `workspace`, focused, with the app's
/// shortcuts and the cursor at `caret`.
pub(super) fn open_editor_on(
    cx: &mut TestAppContext,
    workspace: Workspace,
    page_id: DocumentId,
    caret: Caret,
) -> (Entity<Editor>, &mut VisualTestContext) {
    cx.update(crate::commands::bind_keys);
    let (editor, cx) = cx.add_window_view(|window, cx| Editor::new(workspace, page_id, window, cx));
    cx.update(|window, cx| {
        let focus_handle = editor.read(cx).focus_handle.clone();
        window.focus(&focus_handle, cx);
    });
    editor.update(cx, |editor, cx| editor.set_caret(caret, cx));
    cx.run_until_parked();
    (editor, cx)
}

/// The keys of a test's data folder, in plain files there.
pub(super) fn test_vault(data_folder: &Path) -> InsecureFileKeyVault {
    InsecureFileKeyVault::new(data_folder.join("keys"))
}

/// A new atelier in `data_folder`, without a workspace.
pub(super) fn new_atelier(data_folder: &Path) -> Atelier {
    let mut vault = test_vault(data_folder);
    let Ok(OpenedAtelier::New(mut new)) = open_atelier(data_folder, &mut vault) else {
        panic!("an empty folder has no atelier");
    };
    new.create(&mut vault).unwrap()
}

/// The atelier of `data_folder`, closed since.
pub(super) fn reopen_atelier(data_folder: &Path) -> Atelier {
    match open_atelier(data_folder, &mut test_vault(data_folder)) {
        Ok(OpenedAtelier::Ready(atelier)) => atelier,
        Ok(_) => panic!("its key is in the folder"),
        Err(error) => panic!("{error}"),
    }
}

/// Makes `editor` sync `atelier`, off the network, whatever its workspace is.
pub(super) fn sync_off_network(editor: &mut Editor, mut atelier: Atelier) {
    let mut vault = MemoryKeyVault::default();
    let open = Some(&editor.workspace);
    let sync = AtelierSync::start(&mut atelier, open, "Computer", &mut vault, false, || {});
    editor.use_atelier(atelier);
    editor.sync.service = Some(sync.unwrap());
}

/// Clicks the middle of the element tagged `selector` (`debug_selector`),
/// once everything pending has run. Panics when it isn't drawn, which
/// makes the test fail with its name.
pub(super) fn click(selector: &'static str, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
}

/// Whether the element tagged `selector` (`debug_selector`) is on screen,
/// once everything pending has run.
pub(super) fn is_drawn(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(selector).is_some()
}

/// The open page as `(text, depth)` pairs, title included.
pub(super) fn outline(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<(String, usize)> {
    editor.read_with(cx, |editor, _| {
        editor
            .page()
            .blocks
            .iter()
            .map(|block| (block.text.clone(), block.depth))
            .collect()
    })
}

/// Where a block's text is drawn on screen, from the last frame: a point
/// inside its first line, `offset_x` pixels from its left edge.
pub(super) fn point_in_block(
    editor: &Entity<Editor>,
    block_index: usize,
    offset_x: f32,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    // Draw first, so that every block has its layout.
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let layout = editor
            .block_layout(block_index)
            .expect("the block is drawn in the test window");
        let bounds = layout.bounds();
        point(
            bounds.left() + px(offset_x),
            bounds.top() + layout.line_height() / 2.,
        )
    })
}

/// The middle of a block's ⋮⋮ drag handle, in the margin left of the block
/// (worked out from the page layout, so it fits every block type).
pub(super) fn handle_of_block(
    editor: &Entity<Editor>,
    block_index: usize,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        editor
            .block_handle_center(block_index)
            .expect("the row is drawn in the test window")
    })
}

/// A point at `height` (0 is the top, 1 the bottom) of a block's row in the
/// page, `offset_x` pixels right of `from` (the depth of a drop follows the
/// mouse's horizontal distance from where the drag started).
pub(super) fn point_in_row(
    editor: &Entity<Editor>,
    block_index: usize,
    height: f32,
    from: Point<Pixels>,
    offset_x: f32,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let row = editor
            .pane
            .block_list
            .bounds_for_item(block_index)
            .expect("the row is drawn in the test window");
        point(from.x + px(offset_x), row.top() + row.size.height * height)
    })
}

/// A point in the page's left margin, beside a block's row, at `height` (0
/// is the top of the row, 1 its bottom).
pub(super) fn margin_point(
    editor: &Entity<Editor>,
    block_index: usize,
    height: f32,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        let row = editor
            .pane
            .block_list
            .bounds_for_item(block_index)
            .expect("the row is drawn in the test window");
        point(row.left() + px(20.), row.top() + row.size.height * height)
    })
}

/// A store whose pages in `old_pages` can't be read, as if an older
/// prototype of Atelier had saved them (ADR 0009); the others are kept in a
/// [`MemoryPageStore`] shared with the store that wrote them.
struct StoreWithOldPages {
    pages: Rc<RefCell<MemoryPageStore>>,
    old_pages: Vec<DocumentId>,
}

impl PageStore for StoreWithOldPages {
    fn load_index(&self) -> Result<Vec<StoredDocument>, StoreError> {
        self.pages.borrow().load_index()
    }

    fn load_page(&self, page_id: DocumentId) -> Result<Option<atelier_core::Page>, StoreError> {
        if self.old_pages.contains(&page_id) {
            return Err(StoreError::DamagedPage(
                page_id,
                PageFormatError::OlderPrototype(2),
            ));
        }
        self.pages.borrow().load_page(page_id)
    }

    fn load_whiteboard(
        &self,
        whiteboard_id: DocumentId,
    ) -> Result<Option<atelier_core::Whiteboard>, StoreError> {
        self.pages.borrow().load_whiteboard(whiteboard_id)
    }

    fn load_property_values(
        &self,
        page_ids: &[DocumentId],
    ) -> Result<Vec<(DocumentId, PagePropertiesValues)>, StoreError> {
        self.pages.borrow().load_property_values(page_ids)
    }

    fn load_settings(&self) -> Result<Option<WorkspaceSettings>, StoreError> {
        self.pages.borrow().load_settings()
    }

    fn load_workspace_name(&self) -> Result<Option<String>, StoreError> {
        self.pages.borrow().load_workspace_name()
    }

    fn load_asset(&self, asset_id: AssetId) -> Result<Option<Vec<u8>>, StoreError> {
        self.pages.borrow().load_asset(asset_id)
    }

    fn remove_assets_except(&mut self, kept: &[AssetId]) -> Result<usize, StoreError> {
        self.pages.borrow_mut().remove_assets_except(kept)
    }

    fn search_content(&self, words: &[String]) -> Result<Vec<DocumentId>, StoreError> {
        self.pages.borrow().search_content(words)
    }

    fn load_searchable_text(
        &self,
        document_id: DocumentId,
    ) -> Result<Option<atelier_core::SearchableText>, StoreError> {
        self.pages.borrow().load_searchable_text(document_id)
    }

    fn save_changes(&mut self, changes: &StoreChanges<'_>) -> Result<(), StoreError> {
        self.pages.borrow_mut().save_changes(changes)
    }
}

/// A saved workspace with one top-level page per title, reopened so that
/// the pages at the `old` positions can't be read (saved by an older
/// prototype). Returns the workspace and the pages' ids, in `titles` order.
pub(crate) fn workspace_with_old_pages(
    titles: &[&str],
    old: &[usize],
) -> (Workspace, Vec<DocumentId>) {
    let pages = Rc::new(RefCell::new(MemoryPageStore::default()));
    let mut writer = Workspace::open(StoreWithOldPages {
        pages: pages.clone(),
        old_pages: Vec::new(),
    })
    .expect("an empty store opens");
    let page_ids: Vec<DocumentId> = titles
        .iter()
        .map(|title| writer.create_page(*title))
        .collect();
    writer.save_changes().expect("a memory store saves");
    drop(writer);
    let workspace = Workspace::open(StoreWithOldPages {
        pages,
        old_pages: old.iter().map(|&position| page_ids[position]).collect(),
    })
    .expect("the index is readable");
    (workspace, page_ids)
}
