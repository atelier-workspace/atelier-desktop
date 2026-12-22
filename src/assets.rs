//! The files GPUI loads by path, read into the program when it is compiled:
//! the app's icon (`assets/app-icon/`), the interface's icons (`assets/icons/`),
//! the logos of the import sources (`assets/import-logos/`) and the symbols a page can use
//! as its icon (`assets/page-icons/`, see `page_icons`).

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

use crate::page_icons::PAGE_SYMBOLS;

/// Every icon, with the path the interface asks for.
const ICONS: &[(&str, &[u8])] = &[
    (
        "app-icon/atelier.svg",
        include_bytes!("../assets/app-icon/atelier.svg"),
    ),
    (
        "icons/mouse-pointer-2.svg",
        include_bytes!("../assets/icons/mouse-pointer-2.svg"),
    ),
    ("icons/pen.svg", include_bytes!("../assets/icons/pen.svg")),
    (
        "icons/highlighter.svg",
        include_bytes!("../assets/icons/highlighter.svg"),
    ),
    (
        "icons/eraser.svg",
        include_bytes!("../assets/icons/eraser.svg"),
    ),
    (
        "icons/shapes.svg",
        include_bytes!("../assets/icons/shapes.svg"),
    ),
    (
        "icons/shape-square.svg",
        include_bytes!("../assets/icons/shape-square.svg"),
    ),
    (
        "icons/shape-circle.svg",
        include_bytes!("../assets/icons/shape-circle.svg"),
    ),
    (
        "icons/shape-diamond.svg",
        include_bytes!("../assets/icons/shape-diamond.svg"),
    ),
    (
        "icons/shape-triangle-up.svg",
        include_bytes!("../assets/icons/shape-triangle-up.svg"),
    ),
    (
        "icons/shape-triangle-down.svg",
        include_bytes!("../assets/icons/shape-triangle-down.svg"),
    ),
    (
        "icons/shape-pill.svg",
        include_bytes!("../assets/icons/shape-pill.svg"),
    ),
    (
        "icons/shape-cylinder.svg",
        include_bytes!("../assets/icons/shape-cylinder.svg"),
    ),
    (
        "icons/arrow-elbow.svg",
        include_bytes!("../assets/icons/arrow-elbow.svg"),
    ),
    (
        "icons/arrow-curved.svg",
        include_bytes!("../assets/icons/arrow-curved.svg"),
    ),
    (
        "icons/arrow-straight.svg",
        include_bytes!("../assets/icons/arrow-straight.svg"),
    ),
    ("icons/line.svg", include_bytes!("../assets/icons/line.svg")),
    (
        "icons/section.svg",
        include_bytes!("../assets/icons/section.svg"),
    ),
    (
        "icons/image.svg",
        include_bytes!("../assets/icons/image.svg"),
    ),
    (
        "icons/globe.svg",
        include_bytes!("../assets/icons/globe.svg"),
    ),
    (
        "icons/bring-to-front.svg",
        include_bytes!("../assets/icons/bring-to-front.svg"),
    ),
    (
        "icons/send-to-back.svg",
        include_bytes!("../assets/icons/send-to-back.svg"),
    ),
    (
        "icons/magnet.svg",
        include_bytes!("../assets/icons/magnet.svg"),
    ),
    (
        "icons/scenes.svg",
        include_bytes!("../assets/icons/scenes.svg"),
    ),
    (
        "icons/paint-bucket.svg",
        include_bytes!("../assets/icons/paint-bucket.svg"),
    ),
    (
        "icons/arrow-start.svg",
        include_bytes!("../assets/icons/arrow-start.svg"),
    ),
    (
        "icons/arrow-end.svg",
        include_bytes!("../assets/icons/arrow-end.svg"),
    ),
    (
        "icons/table-header.svg",
        include_bytes!("../assets/icons/table-header.svg"),
    ),
    (
        "icons/row-add.svg",
        include_bytes!("../assets/icons/row-add.svg"),
    ),
    (
        "icons/row-remove.svg",
        include_bytes!("../assets/icons/row-remove.svg"),
    ),
    (
        "icons/column-add.svg",
        include_bytes!("../assets/icons/column-add.svg"),
    ),
    (
        "icons/column-remove.svg",
        include_bytes!("../assets/icons/column-remove.svg"),
    ),
    (
        "icons/lightbulb.svg",
        include_bytes!("../assets/icons/lightbulb.svg"),
    ),
    (
        "icons/triangle-alert.svg",
        include_bytes!("../assets/icons/triangle-alert.svg"),
    ),
    (
        "icons/align-left.svg",
        include_bytes!("../assets/icons/align-left.svg"),
    ),
    (
        "icons/align-center.svg",
        include_bytes!("../assets/icons/align-center.svg"),
    ),
    (
        "icons/align-right.svg",
        include_bytes!("../assets/icons/align-right.svg"),
    ),
    (
        "icons/align-justify.svg",
        include_bytes!("../assets/icons/align-justify.svg"),
    ),
    (
        "icons/app-window.svg",
        include_bytes!("../assets/icons/app-window.svg"),
    ),
    (
        "icons/arrow-down.svg",
        include_bytes!("../assets/icons/arrow-down.svg"),
    ),
    (
        "icons/arrow-left.svg",
        include_bytes!("../assets/icons/arrow-left.svg"),
    ),
    (
        "icons/arrow-left-right.svg",
        include_bytes!("../assets/icons/arrow-left-right.svg"),
    ),
    (
        "icons/arrow-right.svg",
        include_bytes!("../assets/icons/arrow-right.svg"),
    ),
    (
        "icons/chevron-up.svg",
        include_bytes!("../assets/icons/chevron-up.svg"),
    ),
    (
        "icons/arrow-up.svg",
        include_bytes!("../assets/icons/arrow-up.svg"),
    ),
    (
        "icons/arrow-up-down.svg",
        include_bytes!("../assets/icons/arrow-up-down.svg"),
    ),
    (
        "icons/at-sign.svg",
        include_bytes!("../assets/icons/at-sign.svg"),
    ),
    (
        "icons/baseline.svg",
        include_bytes!("../assets/icons/baseline.svg"),
    ),
    (
        "icons/bell-plus.svg",
        include_bytes!("../assets/icons/bell-plus.svg"),
    ),
    ("icons/bell.svg", include_bytes!("../assets/icons/bell.svg")),
    ("icons/bold.svg", include_bytes!("../assets/icons/bold.svg")),
    (
        "icons/calendar-1.svg",
        include_bytes!("../assets/icons/calendar-1.svg"),
    ),
    (
        "icons/calendar.svg",
        include_bytes!("../assets/icons/calendar.svg"),
    ),
    (
        "icons/download.svg",
        include_bytes!("../assets/icons/download.svg"),
    ),
    (
        "icons/scaling.svg",
        include_bytes!("../assets/icons/scaling.svg"),
    ),
    (
        "icons/import.svg",
        include_bytes!("../assets/icons/import.svg"),
    ),
    (
        "icons/toggle-heading-1.svg",
        include_bytes!("../assets/icons/toggle-heading-1.svg"),
    ),
    (
        "icons/toggle-heading-2.svg",
        include_bytes!("../assets/icons/toggle-heading-2.svg"),
    ),
    (
        "icons/toggle-heading-3.svg",
        include_bytes!("../assets/icons/toggle-heading-3.svg"),
    ),
    (
        "icons/toggle-heading-4.svg",
        include_bytes!("../assets/icons/toggle-heading-4.svg"),
    ),
    (
        "icons/chevron-down.svg",
        include_bytes!("../assets/icons/chevron-down.svg"),
    ),
    (
        "icons/chevron-left.svg",
        include_bytes!("../assets/icons/chevron-left.svg"),
    ),
    (
        "icons/chevron-right.svg",
        include_bytes!("../assets/icons/chevron-right.svg"),
    ),
    (
        "icons/check.svg",
        include_bytes!("../assets/icons/check.svg"),
    ),
    (
        "icons/circle-chevron-down.svg",
        include_bytes!("../assets/icons/circle-chevron-down.svg"),
    ),
    (
        "icons/circle-dot.svg",
        include_bytes!("../assets/icons/circle-dot.svg"),
    ),
    (
        "icons/clipboard-paste.svg",
        include_bytes!("../assets/icons/clipboard-paste.svg"),
    ),
    (
        "icons/clock.svg",
        include_bytes!("../assets/icons/clock.svg"),
    ),
    (
        "icons/cloud.svg",
        include_bytes!("../assets/icons/cloud.svg"),
    ),
    (
        "icons/cloud-check.svg",
        include_bytes!("../assets/icons/cloud-check.svg"),
    ),
    (
        "icons/cloud-exclamation-point.svg",
        include_bytes!("../assets/icons/cloud-exclamation-point.svg"),
    ),
    (
        "icons/cloud-sync.svg",
        include_bytes!("../assets/icons/cloud-sync.svg"),
    ),
    ("icons/code.svg", include_bytes!("../assets/icons/code.svg")),
    (
        "icons/copy-plus.svg",
        include_bytes!("../assets/icons/copy-plus.svg"),
    ),
    ("icons/copy.svg", include_bytes!("../assets/icons/copy.svg")),
    (
        "icons/database.svg",
        include_bytes!("../assets/icons/database.svg"),
    ),
    (
        "icons/drag-handle.svg",
        include_bytes!("../assets/icons/drag-handle.svg"),
    ),
    (
        "icons/ellipsis.svg",
        include_bytes!("../assets/icons/ellipsis.svg"),
    ),
    (
        "icons/ellipsis-vertical.svg",
        include_bytes!("../assets/icons/ellipsis-vertical.svg"),
    ),
    ("icons/eye.svg", include_bytes!("../assets/icons/eye.svg")),
    (
        "icons/eye-off.svg",
        include_bytes!("../assets/icons/eye-off.svg"),
    ),
    ("icons/file.svg", include_bytes!("../assets/icons/file.svg")),
    (
        "icons/file-text.svg",
        include_bytes!("../assets/icons/file-text.svg"),
    ),
    (
        "icons/filter.svg",
        include_bytes!("../assets/icons/filter.svg"),
    ),
    (
        "icons/folder-input.svg",
        include_bytes!("../assets/icons/folder-input.svg"),
    ),
    (
        "icons/folder-output.svg",
        include_bytes!("../assets/icons/folder-output.svg"),
    ),
    ("icons/hash.svg", include_bytes!("../assets/icons/hash.svg")),
    (
        "icons/heading-1.svg",
        include_bytes!("../assets/icons/heading-1.svg"),
    ),
    (
        "icons/heading-2.svg",
        include_bytes!("../assets/icons/heading-2.svg"),
    ),
    (
        "icons/heading-3.svg",
        include_bytes!("../assets/icons/heading-3.svg"),
    ),
    (
        "icons/heading-4.svg",
        include_bytes!("../assets/icons/heading-4.svg"),
    ),
    (
        "icons/history.svg",
        include_bytes!("../assets/icons/history.svg"),
    ),
    (
        "icons/italic.svg",
        include_bytes!("../assets/icons/italic.svg"),
    ),
    (
        "icons/layout-grid.svg",
        include_bytes!("../assets/icons/layout-grid.svg"),
    ),
    ("icons/link.svg", include_bytes!("../assets/icons/link.svg")),
    (
        "icons/list-collapse.svg",
        include_bytes!("../assets/icons/list-collapse.svg"),
    ),
    (
        "icons/list-ordered.svg",
        include_bytes!("../assets/icons/list-ordered.svg"),
    ),
    (
        "icons/list-todo.svg",
        include_bytes!("../assets/icons/list-todo.svg"),
    ),
    ("icons/list.svg", include_bytes!("../assets/icons/list.svg")),
    (
        "icons/lock-open.svg",
        include_bytes!("../assets/icons/lock-open.svg"),
    ),
    ("icons/lock.svg", include_bytes!("../assets/icons/lock.svg")),
    (
        "icons/message-square-text.svg",
        include_bytes!("../assets/icons/message-square-text.svg"),
    ),
    (
        "icons/locate-fixed.svg",
        include_bytes!("../assets/icons/locate-fixed.svg"),
    ),
    (
        "icons/minus.svg",
        include_bytes!("../assets/icons/minus.svg"),
    ),
    (
        "icons/palette.svg",
        include_bytes!("../assets/icons/palette.svg"),
    ),
    (
        "icons/panel-left-close.svg",
        include_bytes!("../assets/icons/panel-left-close.svg"),
    ),
    (
        "icons/paperclip.svg",
        include_bytes!("../assets/icons/paperclip.svg"),
    ),
    (
        "icons/pencil-line.svg",
        include_bytes!("../assets/icons/pencil-line.svg"),
    ),
    (
        "icons/phone.svg",
        include_bytes!("../assets/icons/phone.svg"),
    ),
    ("icons/plus.svg", include_bytes!("../assets/icons/plus.svg")),
    (
        "icons/square-plus.svg",
        include_bytes!("../assets/icons/square-plus.svg"),
    ),
    (
        "icons/presentation.svg",
        include_bytes!("../assets/icons/presentation.svg"),
    ),
    (
        "icons/pointer.svg",
        include_bytes!("../assets/icons/pointer.svg"),
    ),
    (
        "icons/quote.svg",
        include_bytes!("../assets/icons/quote.svg"),
    ),
    (
        "icons/radical.svg",
        include_bytes!("../assets/icons/radical.svg"),
    ),
    (
        "icons/remove-formatting.svg",
        include_bytes!("../assets/icons/remove-formatting.svg"),
    ),
    (
        "icons/repeat-2.svg",
        include_bytes!("../assets/icons/repeat-2.svg"),
    ),
    (
        "icons/sliders-horizontal.svg",
        include_bytes!("../assets/icons/sliders-horizontal.svg"),
    ),
    (
        "icons/square-arrow-out-up-right.svg",
        include_bytes!("../assets/icons/square-arrow-out-up-right.svg"),
    ),
    (
        "icons/square-check.svg",
        include_bytes!("../assets/icons/square-check.svg"),
    ),
    (
        "icons/square-kanban.svg",
        include_bytes!("../assets/icons/square-kanban.svg"),
    ),
    (
        "icons/square-pen.svg",
        include_bytes!("../assets/icons/square-pen.svg"),
    ),
    (
        "icons/sticky-note.svg",
        include_bytes!("../assets/icons/sticky-note.svg"),
    ),
    (
        "icons/tablet.svg",
        include_bytes!("../assets/icons/tablet.svg"),
    ),
    (
        "icons/lasso.svg",
        include_bytes!("../assets/icons/lasso.svg"),
    ),
    (
        "icons/undo-2.svg",
        include_bytes!("../assets/icons/undo-2.svg"),
    ),
    (
        "icons/redo-2.svg",
        include_bytes!("../assets/icons/redo-2.svg"),
    ),
    (
        "icons/fine-liner.svg",
        include_bytes!("../assets/icons/fine-liner.svg"),
    ),
    ("icons/star.svg", include_bytes!("../assets/icons/star.svg")),
    (
        "icons/star-filled.svg",
        include_bytes!("../assets/icons/star-filled.svg"),
    ),
    (
        "icons/strikethrough.svg",
        include_bytes!("../assets/icons/strikethrough.svg"),
    ),
    (
        "icons/table.svg",
        include_bytes!("../assets/icons/table.svg"),
    ),
    (
        "icons/trash-2.svg",
        include_bytes!("../assets/icons/trash-2.svg"),
    ),
    (
        "icons/trash.svg",
        include_bytes!("../assets/icons/trash.svg"),
    ),
    ("icons/type.svg", include_bytes!("../assets/icons/type.svg")),
    (
        "icons/underline.svg",
        include_bytes!("../assets/icons/underline.svg"),
    ),
    ("icons/x.svg", include_bytes!("../assets/icons/x.svg")),
];

/// The logos of the apps notes are imported from, drawn in their colours
/// (see `assets/import-logos/`).
const IMPORT_LOGOS: &[(&str, &[u8])] = &[
    (
        "import-logos/large/html-export.png",
        include_bytes!("../assets/import-logos/large/html-export.png"),
    ),
    (
        "import-logos/large/markdown-folder.png",
        include_bytes!("../assets/import-logos/large/markdown-folder.png"),
    ),
    (
        "import-logos/large/workspace-backup.png",
        include_bytes!("../assets/import-logos/large/workspace-backup.png"),
    ),
    (
        "import-logos/large/object-bundle.png",
        include_bytes!("../assets/import-logos/large/object-bundle.png"),
    ),
    (
        "import-logos/html-export.png",
        include_bytes!("../assets/import-logos/html-export.png"),
    ),
    (
        "import-logos/markdown-folder.svg",
        include_bytes!("../assets/import-logos/markdown-folder.svg"),
    ),
    (
        "import-logos/workspace-backup.svg",
        include_bytes!("../assets/import-logos/workspace-backup.svg"),
    ),
    (
        "import-logos/object-bundle.svg",
        include_bytes!("../assets/import-logos/object-bundle.svg"),
    ),
    (
        "import-logos/large/atelier-file.png",
        include_bytes!("../assets/import-logos/large/atelier-file.png"),
    ),
    (
        "import-logos/atelier-file.png",
        include_bytes!("../assets/import-logos/atelier-file.png"),
    ),
];

/// Every file shipped inside the app, with its path.
fn all_assets() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    ICONS.iter().chain(IMPORT_LOGOS).copied().chain(
        PAGE_SYMBOLS
            .iter()
            .map(|symbol| (symbol.path, symbol.bytes)),
    )
}

/// The files shipped inside the app.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(all_assets()
            .find(|(asset_path, _)| *asset_path == path)
            .map(|(_, bytes)| Cow::Borrowed(bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(all_assets()
            .filter(|(asset_path, _)| asset_path.starts_with(path))
            .map(|(asset_path, _)| SharedString::from(asset_path))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_an_svg_found_by_its_path() {
        for (icon_path, bytes) in all_assets() {
            let loaded = Assets.load(icon_path).unwrap().unwrap();
            assert_eq!(loaded.as_ref(), bytes);
            let start: &[u8] = if icon_path.ends_with(".png") {
                b"\x89PNG"
            } else {
                b"<svg"
            };
            assert!(loaded.starts_with(start), "{icon_path}");
        }
        assert!(Assets.load("icons/missing.svg").unwrap().is_none());
    }

    #[test]
    fn every_icon_file_is_shipped_with_the_app() {
        // An icon added to the folder but not to `ICONS` would draw as
        // nothing, without any error.
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        for entry in std::fs::read_dir(folder).unwrap() {
            let file_name = entry.unwrap().file_name().into_string().unwrap();
            if file_name.ends_with(".svg") {
                let icon_path = format!("icons/{file_name}");
                assert!(
                    Assets.load(&icon_path).unwrap().is_some(),
                    "{icon_path} is missing from ICONS"
                );
            }
        }
    }
}
