//! Printing the recovery words through macOS's print panel. Atelier writes
//! no file: what happens to the pages (paper, PDF) is the user's choice in
//! that panel.

use zeroize::Zeroizing;

/// The name of the print job, which a saved PDF takes too.
#[cfg(target_os = "macos")]
const JOB_TITLE: &str = "Atelier recovery phrase";

/// The text of the printed page: a heading, then `words` numbered in two
/// columns, read down the first and then down the second.
fn printed_page(words: &[&str]) -> Zeroizing<String> {
    let rows = words.len().div_ceil(2);
    let mut page = Zeroizing::new(String::from(
        "Atelier recovery phrase\n\nKeep this page somewhere safe: whoever has these words can \
         open your pages.\n\n",
    ));
    for row in 0..rows {
        page.push_str(&format!("{:>2}. {:<12}", row + 1, words[row]));
        if let Some(word) = words.get(row + rows) {
            page.push_str(&format!("{:>2}. {word}", row + rows + 1));
        }
        page.push('\n');
    }
    page
}

/// Opens the print panel for `words`, as a sheet on the window in use. It
/// returns at once: the panel stays open on its own.
#[cfg(target_os = "macos")]
pub(super) fn print_words(words: &[&str]) {
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSColor, NSFont, NSPrintInfo, NSPrintOperation, NSTextView,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

    // Windows belong to the main thread; clicks arrive there.
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let Some(window) = NSApplication::sharedApplication(main_thread).keyWindow() else {
        log::warn!("no window to print from");
        return;
    };
    let print_info = NSPrintInfo::sharedPrintInfo();
    let paper = print_info.paperSize();
    let size = NSSize::new(
        paper.width - print_info.leftMargin() - print_info.rightMargin(),
        paper.height - print_info.topMargin() - print_info.bottomMargin(),
    );
    let page = NSTextView::initWithFrame(
        NSTextView::alloc(main_thread),
        NSRect::new(NSPoint::new(0., 0.), size),
    );
    page.setString(&NSString::from_str(&printed_page(words)));
    // A fixed-width font keeps the two columns straight, and black stays
    // readable on paper when the system is in dark mode.
    if let Some(font) = NSFont::userFixedPitchFontOfSize(13.) {
        page.setFont(Some(&font));
    }
    page.setTextColor(Some(&NSColor::blackColor()));
    page.setDrawsBackground(false);

    let operation = NSPrintOperation::printOperationWithView(&page);
    operation.setJobTitle(Some(&NSString::from_str(JOB_TITLE)));
    // SAFETY: no delegate is given, so there is no selector to call back and
    // no context to keep alive.
    unsafe {
        operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
            &window,
            None,
            None,
            std::ptr::null_mut(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_printed_page_numbers_every_word_in_two_columns() {
        let words: Vec<String> = (1..=24).map(|number| format!("word{number}")).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let page = printed_page(&words);
        let rows: Vec<Vec<&str>> = page
            .lines()
            .skip(4)
            .map(|line| line.split_whitespace().collect())
            .collect();
        assert_eq!(rows.len(), 12);
        assert_eq!(rows[0], ["1.", "word1", "13.", "word13"]);
        assert_eq!(rows[11], ["12.", "word12", "24.", "word24"]);
    }
}
