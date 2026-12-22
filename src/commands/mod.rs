//! The command registry: every action of the app with a keyboard shortcut,
//! in one table ([`COMMANDS`]).
//!
//! The table decides which keys run which action, and the label the app
//! shows for them, so both always agree. Shortcuts are written once, for a
//! US keyboard, and adapted to the user's operating system and keyboard
//! layout ([`keyboard::KeyboardLayout`]): `secondary-/` is Cmd+/ on a US
//! Mac, Cmd+: on a French AZERTY one, Ctrl+/ on Linux. When the layout
//! changes, [`bind_keys`] runs again (see `main.rs`).
//!
//! Each command also has a name and a group, so the same table feeds
//! every place the app shows commands: menus ([`shortcut_label`]), hover
//! tooltips, the Cmd+K palette (the "cmd" filter) and the list of shortcuts
//! opened from Settings (ADR 0033, docs repository).

mod keyboard;
mod linux_layouts;

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    Action, App, Global, KeyBinding, KeyBindingContextPredicate, OperatingSystem, SharedString,
};

pub(crate) use keyboard::KeyboardLayout;

use crate::Quit;
use crate::editor;

/// One action of the app: its name, where the app lists it, and its
/// default shortcuts.
pub(crate) struct Command {
    /// What the user reads: in tooltips, the Cmd+K palette and the list of
    /// shortcuts (British English).
    pub(crate) name: &'static str,
    /// Where the list of shortcuts shows it.
    pub(crate) group: CommandGroup,
    /// Makes the action the shortcut runs.
    pub(crate) action: fn() -> Box<dyn Action>,
    /// Its shortcuts, written for a US keyboard. The first one of the
    /// user's system is the one the app shows. Empty for a command run
    /// from the palette only.
    pub(crate) keys: &'static [DefaultKey],
    /// Where the shortcut works.
    pub(crate) scope: Scope,
    /// Whether the Cmd+K palette lists it ("cmd" then Tab). Moving the
    /// cursor or deleting a character are not listed: they only make
    /// sense from the keyboard.
    pub(crate) in_palette: bool,
    /// Whether the Cmd+K search also lists it, among the pages, when what
    /// is typed matches its name: for the few commands people look for by
    /// name without knowing about Tab ("history").
    pub(crate) found_by_search: bool,
    /// Whether it changes the workspace (typing, the clipboard's cut and
    /// paste, undo, the blocks' type and place, text styles). In a
    /// read-only workspace (ADR 0039) the palette doesn't list it, and the
    /// editor refuses what it would do to the page. Its shortcut stays
    /// bound: Backspace, Enter or Tab still work in a search field.
    pub(crate) changes_workspace: bool,
}

/// The sections of the list of shortcuts, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommandGroup {
    /// Typing: new blocks and lines, symbols.
    Writing,
    /// Moving the cursor.
    Moving,
    /// Selecting text.
    Selecting,
    /// Deleting text.
    Deleting,
    /// The clipboard and the history.
    Editing,
    /// Blocks: their type, their place, the block menu.
    Blocks,
    /// Text styles.
    TextStyle,
    /// The tools of a whiteboard.
    Whiteboards,
    /// Going from page to page.
    Navigation,
    /// The window and the app.
    App,
}

impl CommandGroup {
    /// Every group, in the order of the list of shortcuts.
    pub(crate) const ALL: [CommandGroup; 10] = [
        CommandGroup::Writing,
        CommandGroup::Moving,
        CommandGroup::Selecting,
        CommandGroup::Deleting,
        CommandGroup::Editing,
        CommandGroup::Blocks,
        CommandGroup::TextStyle,
        CommandGroup::Whiteboards,
        CommandGroup::Navigation,
        CommandGroup::App,
    ];

    /// The heading of its section.
    pub(crate) fn name(self) -> &'static str {
        match self {
            CommandGroup::Writing => "Writing",
            CommandGroup::Moving => "Moving",
            CommandGroup::Selecting => "Selecting",
            CommandGroup::Deleting => "Deleting",
            CommandGroup::Editing => "Editing",
            CommandGroup::Blocks => "Blocks",
            CommandGroup::TextStyle => "Text style",
            CommandGroup::Whiteboards => "Whiteboards",
            CommandGroup::Navigation => "Navigation",
            CommandGroup::App => "App",
        }
    }
}

/// Where a shortcut works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Everywhere in the app.
    App,
    /// In an editor window (the `"Editor"` key context).
    Editor,
    /// On a whiteboard, while nothing is typed (the `"Board"` key
    /// context): single letters.
    Board,
}

/// A default shortcut, and the systems it exists on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DefaultKey {
    /// The keys on a US keyboard, as GPUI writes them: `secondary-alt-1`,
    /// where `secondary` is Cmd on macOS and Ctrl on Linux.
    pub(crate) keys: &'static str,
    /// The systems that have it.
    pub(crate) systems: Systems,
}

/// The operating systems a shortcut exists on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Systems {
    All,
    MacOs,
    Linux,
}

impl Systems {
    fn include(self, os: OperatingSystem) -> bool {
        match self {
            Systems::All => true,
            Systems::MacOs => os == OperatingSystem::Mac,
            Systems::Linux => os != OperatingSystem::Mac,
        }
    }
}

/// A shortcut of every system.
const fn all(keys: &'static str) -> DefaultKey {
    DefaultKey {
        keys,
        systems: Systems::All,
    }
}

/// A shortcut of macOS only.
const fn mac(keys: &'static str) -> DefaultKey {
    DefaultKey {
        keys,
        systems: Systems::MacOs,
    }
}

/// A shortcut of Linux only.
const fn linux(keys: &'static str) -> DefaultKey {
    DefaultKey {
        keys,
        systems: Systems::Linux,
    }
}

/// A command of the editor windows, not listed in the palette.
const fn editor(
    group: CommandGroup,
    name: &'static str,
    action: fn() -> Box<dyn Action>,
    keys: &'static [DefaultKey],
) -> Command {
    Command {
        name,
        group,
        action,
        keys,
        scope: Scope::Editor,
        in_palette: false,
        found_by_search: false,
        changes_workspace: false,
    }
}

/// A command of the whiteboards, run by a letter.
const fn board(
    name: &'static str,
    action: fn() -> Box<dyn Action>,
    keys: &'static [DefaultKey],
) -> Command {
    Command {
        name,
        group: CommandGroup::Whiteboards,
        action,
        keys,
        scope: Scope::Board,
        in_palette: false,
        found_by_search: false,
        changes_workspace: false,
    }
}

impl Command {
    /// The same command, listed in the Cmd+K palette.
    const fn in_palette(mut self) -> Command {
        self.in_palette = true;
        self
    }

    /// The same command, also listed by the Cmd+K search.
    const fn found_by_search(mut self) -> Command {
        self.found_by_search = true;
        self
    }

    /// The same command, changing the workspace: off in a read-only one.
    const fn changes_workspace(mut self) -> Command {
        self.changes_workspace = true;
        self
    }

    /// The same command, working everywhere in the app.
    const fn app_wide(mut self) -> Command {
        self.scope = Scope::App;
        self
    }

    /// Its shortcuts on `os`, the one to show first.
    pub(crate) fn keys_on(&self, os: OperatingSystem) -> impl Iterator<Item = &'static str> {
        self.keys
            .iter()
            .filter(move |key| key.systems.include(os))
            .map(|key| key.keys)
    }

    /// The name GPUI knows the action by (`editor::Copy`): it stays the
    /// same from one version to the next.
    pub(crate) fn action_name(&self) -> &'static str {
        (self.action)().name()
    }

    /// Whether every word typed in the palette starts a word of its name
    /// or of its group's name ("turn h1" finds nothing, "turn head"
    /// finds the headings). Case is ignored.
    pub(crate) fn matches(&self, query: &str) -> bool {
        words_match(&format!("{} {}", self.name, self.group.name()), query)
    }
}

/// Whether every word of `query` starts a word of `text`. Case is
/// ignored, and an empty query matches everything. The rule of the
/// palette's commands, of the Settings search and of the shortcuts search.
pub(crate) fn words_match(text: &str, query: &str) -> bool {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|typed| words.iter().any(|word| word.starts_with(typed)))
}

use CommandGroup::{
    App as AppGroup, Blocks, Deleting, Editing, Moving, Navigation, Selecting, TextStyle, Writing,
};

/// Every command of the app.
///
/// Word-by-word movement and deletion use Option on macOS and Ctrl on
/// Linux. Since Ctrl+arrows move by word on Linux, the start and end of a
/// block are reached with Home and End there (Cmd+arrows on macOS).
pub(crate) static COMMANDS: &[Command] = &[
    // Typing and moving the cursor.
    editor(
        Deleting,
        "Delete the previous character",
        || Box::new(editor::Backspace),
        &[all("backspace")],
    )
    .changes_workspace(),
    editor(
        Deleting,
        "Delete the next character",
        || Box::new(editor::Delete),
        &[all("delete")],
    )
    .changes_workspace(),
    editor(
        Deleting,
        "Delete the previous word",
        || Box::new(editor::DeleteWordBackward),
        &[mac("alt-backspace"), linux("ctrl-backspace")],
    )
    .changes_workspace(),
    editor(
        Deleting,
        "Delete the next word",
        || Box::new(editor::DeleteWordForward),
        &[mac("alt-delete"), linux("ctrl-delete")],
    )
    .changes_workspace(),
    // As in every macOS text field.
    editor(
        Deleting,
        "Delete to the start of the block",
        || Box::new(editor::DeleteToBlockStart),
        &[mac("cmd-backspace")],
    )
    .changes_workspace(),
    editor(
        Moving,
        "Move left",
        || Box::new(editor::Left),
        &[all("left")],
    ),
    editor(
        Moving,
        "Move right",
        || Box::new(editor::Right),
        &[all("right")],
    ),
    editor(Moving, "Move up", || Box::new(editor::Up), &[all("up")]),
    editor(
        Moving,
        "Move down",
        || Box::new(editor::Down),
        &[all("down")],
    ),
    editor(
        Selecting,
        "Select left",
        || Box::new(editor::SelectLeft),
        &[all("shift-left")],
    ),
    editor(
        Selecting,
        "Select right",
        || Box::new(editor::SelectRight),
        &[all("shift-right")],
    ),
    editor(
        Moving,
        "Previous word",
        || Box::new(editor::WordLeft),
        &[mac("alt-left"), linux("ctrl-left")],
    ),
    editor(
        Moving,
        "Next word",
        || Box::new(editor::WordRight),
        &[mac("alt-right"), linux("ctrl-right")],
    ),
    editor(
        Selecting,
        "Select the previous word",
        || Box::new(editor::SelectWordLeft),
        &[mac("alt-shift-left"), linux("ctrl-shift-left")],
    ),
    editor(
        Selecting,
        "Select the next word",
        || Box::new(editor::SelectWordRight),
        &[mac("alt-shift-right"), linux("ctrl-shift-right")],
    ),
    editor(
        Moving,
        "Start of the block",
        || Box::new(editor::BlockStart),
        &[mac("cmd-left"), all("home")],
    ),
    editor(
        Moving,
        "End of the block",
        || Box::new(editor::BlockEnd),
        &[mac("cmd-right"), all("end")],
    ),
    editor(
        Selecting,
        "Select to the start of the block",
        || Box::new(editor::SelectToBlockStart),
        &[mac("cmd-shift-left"), all("shift-home")],
    ),
    editor(
        Selecting,
        "Select to the end of the block",
        || Box::new(editor::SelectToBlockEnd),
        &[mac("cmd-shift-right"), all("shift-end")],
    ),
    editor(
        Selecting,
        "Select all",
        || Box::new(editor::SelectAll),
        &[all("secondary-a")],
    ),
    editor(
        Writing,
        "New block",
        || Box::new(editor::Enter),
        &[all("enter")],
    )
    .changes_workspace(),
    editor(
        Writing,
        "New line in the block",
        || Box::new(editor::InsertLineBreak),
        &[all("shift-enter")],
    )
    .changes_workspace(),
    editor(
        Writing,
        "Select the block, or close",
        || Box::new(editor::Escape),
        &[all("escape")],
    ),
    editor(
        Writing,
        "Emoji and symbols",
        || Box::new(editor::ShowCharacterPalette),
        &[mac("ctrl-cmd-space")],
    )
    .changes_workspace()
    .in_palette(),
    // The clipboard and history.
    editor(
        Editing,
        "Copy",
        || Box::new(editor::Copy),
        &[all("secondary-c")],
    ),
    editor(
        Editing,
        "Cut",
        || Box::new(editor::Cut),
        &[all("secondary-x")],
    )
    .changes_workspace(),
    editor(
        Editing,
        "Paste",
        || Box::new(editor::Paste),
        &[all("secondary-v")],
    )
    .changes_workspace(),
    editor(
        Editing,
        "Undo",
        || Box::new(editor::Undo),
        &[all("secondary-z")],
    )
    .changes_workspace()
    .in_palette(),
    // Ctrl+Y is the usual Redo on Linux too.
    editor(
        Editing,
        "Redo",
        || Box::new(editor::Redo),
        &[all("secondary-shift-z"), linux("ctrl-y")],
    )
    .changes_workspace()
    .in_palette(),
    // Blocks: nesting, selecting whole blocks (ADR 0010), moving them with
    // their children.
    editor(
        Blocks,
        "Tick or untick a to-do",
        || Box::new(editor::ToggleTodo),
        &[all("secondary-enter")],
    )
    .changes_workspace(),
    editor(Blocks, "Indent", || Box::new(editor::Indent), &[all("tab")]),
    editor(
        Blocks,
        "Outdent",
        || Box::new(editor::Outdent),
        &[all("shift-tab")],
    )
    .changes_workspace()
    .changes_workspace(),
    editor(
        Blocks,
        "Select the block above too",
        || Box::new(editor::SelectBlockUp),
        &[all("shift-up")],
    ),
    editor(
        Blocks,
        "Select the block below too",
        || Box::new(editor::SelectBlockDown),
        &[all("shift-down")],
    ),
    editor(
        Blocks,
        "Duplicate",
        || Box::new(editor::DuplicateBlocks),
        &[all("secondary-d")],
    )
    .changes_workspace()
    .in_palette(),
    // The block menu while typing (ADR 0030): Cmd+: on a French AZERTY
    // keyboard.
    editor(
        Blocks,
        "Open the block menu",
        || Box::new(editor::OpenBlockMenu),
        &[all("secondary-/")],
    )
    .changes_workspace()
    .in_palette(),
    editor(
        Blocks,
        "Move blocks up",
        || Box::new(editor::MoveBlocksUp),
        &[all("secondary-shift-up")],
    )
    .changes_workspace()
    .in_palette(),
    editor(
        Blocks,
        "Move blocks down",
        || Box::new(editor::MoveBlocksDown),
        &[all("secondary-shift-down")],
    )
    .changes_workspace()
    .in_palette(),
    // "Turn into…": Cmd+Option and a digit.
    editor(
        Blocks,
        "Turn into Text",
        || Box::new(editor::TurnIntoText),
        &[all("secondary-alt-0")],
    )
    .changes_workspace()
    .in_palette(),
    editor(
        Blocks,
        "Turn into Heading 1",
        || Box::new(editor::TurnIntoHeading1),
        &[all("secondary-alt-1")],
    )
    .changes_workspace()
    .in_palette(),
    editor(
        Blocks,
        "Turn into Heading 2",
        || Box::new(editor::TurnIntoHeading2),
        &[all("secondary-alt-2")],
    )
    .changes_workspace()
    .in_palette(),
    editor(
        Blocks,
        "Turn into Heading 3",
        || Box::new(editor::TurnIntoHeading3),
        &[all("secondary-alt-3")],
    )
    .changes_workspace()
    .in_palette(),
    editor(
        Blocks,
        "Turn into To-do",
        || Box::new(editor::TurnIntoTodo),
        &[all("secondary-alt-4")],
    )
    .changes_workspace()
    .in_palette(),
    editor(
        Blocks,
        "Turn into Bulleted list",
        || Box::new(editor::TurnIntoBulleted),
        &[all("secondary-alt-5")],
    )
    .changes_workspace()
    .in_palette(),
    editor(
        Blocks,
        "Turn into Numbered list",
        || Box::new(editor::TurnIntoNumbered),
        &[all("secondary-alt-6")],
    )
    .changes_workspace()
    .in_palette(),
    editor(
        Blocks,
        "Turn into Toggle list",
        || Box::new(editor::TurnIntoToggle),
        &[all("secondary-alt-7")],
    )
    .changes_workspace()
    .in_palette(),
    // Text styles: they act on the selected text, so the palette (which
    // takes the keyboard) doesn't list them.
    editor(
        TextStyle,
        "Bold",
        || Box::new(editor::ToggleBold),
        &[all("secondary-b")],
    )
    .changes_workspace(),
    editor(
        TextStyle,
        "Italic",
        || Box::new(editor::ToggleItalic),
        &[all("secondary-i")],
    )
    .changes_workspace(),
    editor(
        TextStyle,
        "Underline",
        || Box::new(editor::ToggleUnderline),
        &[all("secondary-u")],
    )
    .changes_workspace(),
    editor(
        TextStyle,
        "Strikethrough",
        || Box::new(editor::ToggleStrikethrough),
        &[all("secondary-shift-s")],
    )
    .changes_workspace(),
    editor(
        TextStyle,
        "Inline code",
        || Box::new(editor::ToggleInlineCode),
        &[all("secondary-e")],
    )
    .changes_workspace(),
    editor(
        TextStyle,
        "Inline equation",
        || Box::new(editor::ToggleEquation),
        &[all("secondary-shift-e")],
    )
    .changes_workspace(),
    // The tools of a whiteboard (ADR 0067).
    board("Pointer", || Box::new(editor::TakePointer), &[all("v")]),
    board(
        "Frame the selection, or the centre",
        || Box::new(editor::FrameSelection),
        &[all("f")],
    ),
    // Typed alone, `+` and `-` are the keys that type them, wherever they
    // are (see `keyboard`); `0` keeps its place, like every digit.
    board("Zoom in", || Box::new(editor::ZoomInOnBoard), &[all("+")]),
    board("Zoom out", || Box::new(editor::ZoomOutOnBoard), &[all("-")]),
    board(
        "Zoom to 100%",
        || Box::new(editor::ZoomBoardToFullSize),
        &[all("0")],
    ),
    board("Text tool", || Box::new(editor::TakeText), &[all("t")]),
    board("Square", || Box::new(editor::TakeRectangle), &[all("r")]),
    board("Circle", || Box::new(editor::TakeEllipse), &[all("o")]),
    board(
        "Arrow",
        || Box::new(editor::TakeArrow),
        // `a` was the only one for a while.
        &[all("x"), all("a")],
    ),
    board("Line", || Box::new(editor::TakeLine), &[all("l")]),
    board(
        "Sticky note",
        || Box::new(editor::TakeStickyNote),
        &[all("s")],
    ),
    board(
        "Section",
        || Box::new(editor::TakeSection),
        &[all("shift-s")],
    ),
    board("Table", || Box::new(editor::TakeTable), &[all("shift-t")]),
    board("Pen", || Box::new(editor::TakePen), &[all("p")]),
    board("Pencil", || Box::new(editor::TakePencil), &[all("shift-p")]),
    board(
        "Highlighter",
        || Box::new(editor::TakeHighlighter),
        &[all("h")],
    ),
    board("Eraser", || Box::new(editor::TakeEraser), &[all("e")]),
    // After the commands of the same keys in a text (moving by word): a
    // later one wins, and these only exist while nothing is typed.
    board(
        "Add the same on the left, joined",
        || Box::new(editor::AddSiblingLeft),
        &[all("alt-left")],
    ),
    board(
        "Add the same on the right, joined",
        || Box::new(editor::AddSiblingRight),
        &[all("alt-right")],
    ),
    board(
        "Add the same above, joined",
        || Box::new(editor::AddSiblingAbove),
        &[all("alt-up")],
    ),
    board(
        "Add the same below, joined",
        || Box::new(editor::AddSiblingBelow),
        &[all("alt-down")],
    ),
    // The link field with text selected, the search otherwise.
    editor(
        Navigation,
        "Search, or link the selected text",
        || Box::new(editor::EditLink),
        &[all("secondary-k")],
    ),
    // Back and forward between pages, as in web browsers.
    editor(
        Navigation,
        "Go back",
        || Box::new(editor::GoBack),
        &[all("secondary-[")],
    )
    .in_palette(),
    editor(
        Navigation,
        "Go forward",
        || Box::new(editor::GoForward),
        &[all("secondary-]")],
    )
    .in_palette(),
    editor(
        Navigation,
        "New page",
        || Box::new(editor::NewPage),
        &[all("secondary-n")],
    )
    .in_palette()
    .changes_workspace(),
    editor(
        Navigation,
        "New database",
        || Box::new(editor::NewDatabase),
        &[all("secondary-shift-n")],
    )
    .in_palette()
    .changes_workspace(),
    editor(
        Navigation,
        "New whiteboard",
        || Box::new(editor::NewWhiteboard),
        &[all("secondary-shift-b")],
    )
    .in_palette()
    .changes_workspace(),
    // Tabs (ADR 0056).
    editor(
        Navigation,
        "New tab",
        || Box::new(editor::NewTab),
        &[all("secondary-t")],
    )
    .in_palette(),
    editor(
        Navigation,
        "Close tab",
        || Box::new(editor::CloseTab),
        &[all("secondary-w")],
    )
    .in_palette(),
    editor(
        Navigation,
        "Reopen closed tab",
        || Box::new(editor::ReopenTab),
        &[all("secondary-shift-t")],
    )
    .in_palette(),
    editor(
        Navigation,
        "Next tab",
        || Box::new(editor::NextTab),
        &[all("ctrl-tab")],
    ),
    editor(
        Navigation,
        "Previous tab",
        || Box::new(editor::PreviousTab),
        &[all("ctrl-shift-tab")],
    ),
    editor(
        Navigation,
        "Go to tab 1",
        || Box::new(editor::SelectTab1),
        &[all("secondary-1")],
    ),
    editor(
        Navigation,
        "Go to tab 2",
        || Box::new(editor::SelectTab2),
        &[all("secondary-2")],
    ),
    editor(
        Navigation,
        "Go to tab 3",
        || Box::new(editor::SelectTab3),
        &[all("secondary-3")],
    ),
    editor(
        Navigation,
        "Go to tab 4",
        || Box::new(editor::SelectTab4),
        &[all("secondary-4")],
    ),
    editor(
        Navigation,
        "Go to tab 5",
        || Box::new(editor::SelectTab5),
        &[all("secondary-5")],
    ),
    editor(
        Navigation,
        "Go to tab 6",
        || Box::new(editor::SelectTab6),
        &[all("secondary-6")],
    ),
    editor(
        Navigation,
        "Go to tab 7",
        || Box::new(editor::SelectTab7),
        &[all("secondary-7")],
    ),
    editor(
        Navigation,
        "Go to tab 8",
        || Box::new(editor::SelectTab8),
        &[all("secondary-8")],
    ),
    editor(
        Navigation,
        "Go to last tab",
        || Box::new(editor::SelectLastTab),
        &[all("secondary-9")],
    ),
    // A row opened in the side panel, in full page.
    editor(
        Navigation,
        "Open the side panel's page in full page",
        || Box::new(editor::OpenInFullPage),
        &[all("secondary-o")],
    ),
    // The window.
    editor(
        AppGroup,
        "Settings",
        || Box::new(editor::ToggleSettings),
        &[all("secondary-,")],
    )
    .in_palette(),
    editor(
        AppGroup,
        "Show or hide the sidebar",
        || Box::new(editor::ToggleSidebar),
        &[all("secondary-s"), all("secondary-\\")],
    )
    .in_palette(),
    editor(
        AppGroup,
        "Page history",
        || Box::new(editor::OpenPageHistory),
        &[],
    )
    .in_palette()
    .found_by_search(),
    editor(
        AppGroup,
        "Keyboard shortcuts",
        || Box::new(editor::ShowKeyboardShortcuts),
        &[],
    )
    .in_palette(),
    editor(
        AppGroup,
        "Report a bug",
        || Box::new(editor::ReportBug),
        &[],
    )
    .in_palette(),
    editor(
        AppGroup,
        "Suggest an idea",
        || Box::new(editor::SuggestIdea),
        &[],
    )
    .in_palette(),
    editor(
        AppGroup,
        "Quit Atelier",
        || Box::new(Quit),
        &[all("secondary-q")],
    )
    .in_palette()
    .app_wide(),
];

/// The command whose action is `action`, if the registry has it.
pub(crate) fn command_for(action: &dyn Action) -> Option<&'static Command> {
    COMMANDS
        .iter()
        .find(|command| command.action_name() == action.name())
}

/// What the last [`bind_keys`] bound: the labels of each action's
/// shortcuts (by action name, the one to show first), and the keyboard
/// they were adapted to.
#[derive(Default)]
struct BoundShortcuts {
    labels: HashMap<&'static str, Vec<SharedString>>,
    layout_name: String,
}

impl Global for BoundShortcuts {}

/// Registers every shortcut of [`COMMANDS`], adapted to the user's keyboard
/// layout. Runs again when the layout changes.
pub(crate) fn bind_keys(cx: &mut App) {
    let layout = KeyboardLayout::current(cx);
    log::info!("keyboard layout: {}", layout.name());
    bind_keys_for(&layout, cx);
}

/// Registers every shortcut of [`COMMANDS`], adapted to `layout`.
///
/// Panics when a shortcut of the table isn't valid: the tests check them
/// all.
pub(crate) fn bind_keys_for(layout: &KeyboardLayout, cx: &mut App) {
    let editor_context: Rc<KeyBindingContextPredicate> =
        KeyBindingContextPredicate::parse("Editor")
            .expect("the context name is valid")
            .into();
    let board_context: Rc<KeyBindingContextPredicate> = KeyBindingContextPredicate::parse("Board")
        .expect("the context name is valid")
        .into();
    let mut bindings = Vec::new();
    let mut labels: HashMap<&'static str, Vec<SharedString>> = HashMap::new();
    for command in COMMANDS {
        let context = match command.scope {
            Scope::App => None,
            Scope::Editor => Some(editor_context.clone()),
            Scope::Board => Some(board_context.clone()),
        };
        for keys in command.keys_on(layout.os()) {
            let shortcut = layout
                .adapt(keys)
                .expect("the shortcuts of the registry are valid");
            labels
                .entry(command.action_name())
                .or_default()
                .push(shortcut.label.clone().into());
            // `false`: the keys are already adapted to the layout.
            let binding = KeyBinding::load(
                &shortcut.keystroke.unparse(layout.os()),
                (command.action)(),
                context.clone(),
                false,
                None,
                cx,
            )
            .expect("an adapted shortcut is valid");
            bindings.push(binding);
        }
    }
    cx.bind_keys(bindings);
    cx.set_global(BoundShortcuts {
        labels,
        layout_name: layout.name().to_string(),
    });
}

/// The shortcut of `action` as the user types it (`⌘:`), if it has one:
/// the first of its shortcuts.
pub(crate) fn shortcut_label(action: &dyn Action, cx: &App) -> Option<SharedString> {
    shortcut_labels(action, cx).into_iter().next()
}

/// Every shortcut of `action` as the user types it, the main one first.
pub(crate) fn shortcut_labels(action: &dyn Action, cx: &App) -> Vec<SharedString> {
    cx.try_global::<BoundShortcuts>()
        .and_then(|bound| bound.labels.get(action.name()))
        .cloned()
        .unwrap_or_default()
}

/// The name of the keyboard layout the shortcuts are adapted to
/// ("French"), empty before they are bound.
pub(crate) fn layout_name(cx: &App) -> String {
    cx.try_global::<BoundShortcuts>()
        .map(|bound| bound.layout_name.clone())
        .unwrap_or_default()
}

/// A French AZERTY keyboard on `os`, for the tests: Apple's layout on
/// macOS, Linux's otherwise.
#[cfg(test)]
pub(crate) fn french_azerty(os: OperatingSystem) -> KeyboardLayout {
    if os == OperatingSystem::Mac {
        keyboard::mac_azerty()
    } else {
        KeyboardLayout::new(os, "French", linux_layouts::equivalents("French"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_typed_word_must_start_a_word_of_the_text() {
        assert!(words_match("Show or hide the sidebar", "side"));
        assert!(words_match("Show or hide the sidebar", "HIDE show"));
        assert!(words_match("Show or hide the sidebar", ""));
        assert!(!words_match("Show or hide the sidebar", "bar"));
        assert!(!words_match("Show or hide the sidebar", "side zzz"));
    }

    use std::collections::HashMap;

    use gpui::{OperatingSystem, TestAppContext};

    use super::keyboard::{self, KeyboardLayout};
    use super::*;

    /// Every layout the tests check the shortcuts on.
    fn layouts() -> Vec<KeyboardLayout> {
        let mut layouts = vec![
            KeyboardLayout::new(OperatingSystem::Mac, "U.S.", HashMap::new()),
            keyboard::mac_azerty(),
        ];
        for name in [
            "English (US)",
            "French",
            "French (no dead keys)",
            "Belgian",
            "German",
        ] {
            layouts.push(KeyboardLayout::new(
                OperatingSystem::Linux,
                name,
                super::linux_layouts::equivalents(name),
            ));
        }
        layouts
    }

    #[test]
    fn every_shortcut_is_valid_and_adapts_on_every_layout() {
        for layout in layouts() {
            for command in COMMANDS {
                for keys in command.keys_on(layout.os()) {
                    let shortcut = layout.adapt(keys).unwrap();
                    // What is bound reads back as the same keys.
                    let written = shortcut.keystroke.unparse(layout.os());
                    let read_back = gpui::Keystroke::parse_with_os(&written, layout.os())
                        .unwrap_or_else(|_| panic!("{written} on {}", layout.name()));
                    assert_eq!(read_back, shortcut.keystroke, "{keys} on {}", layout.name());
                    assert!(!shortcut.label.is_empty());
                }
            }
        }
    }

    #[test]
    fn no_two_commands_share_a_shortcut_on_any_layout() {
        for layout in layouts() {
            // Every shortcut works in the editor, the app-wide ones too.
            let mut owners: HashMap<String, &'static Command> = HashMap::new();
            for command in COMMANDS {
                for keys in command.keys_on(layout.os()) {
                    let bound = layout.adapt(keys).unwrap().keystroke.unparse(layout.os());
                    let Some(owner) = owners.insert(bound.clone(), command) else {
                        continue;
                    };
                    // On a whiteboard nothing is typed: a key that moves in a
                    // text is free there. The board's command must come after
                    // it, since the last one bound wins.
                    let is_free_on_boards = owner.group == CommandGroup::Moving
                        && owner.scope == Scope::Editor
                        && command.scope == Scope::Board;
                    assert!(
                        is_free_on_boards,
                        "{bound} runs both {} and {} on {}",
                        owner.action_name(),
                        command.action_name(),
                        layout.name()
                    );
                }
            }
        }
    }

    fn named(name: &str) -> &'static Command {
        COMMANDS
            .iter()
            .find(|command| command.name == name)
            .unwrap()
    }

    #[test]
    fn a_command_is_found_by_the_starts_of_its_words() {
        let heading = named("Turn into Heading 2");
        assert!(heading.matches("turn head 2"));
        assert!(heading.matches("HEADING"));
        assert!(heading.matches("blocks head"), "by its group too");
        assert!(heading.matches(""));
        assert!(!heading.matches("eading"));
        assert!(!heading.matches("turn h1"));
    }

    #[test]
    fn the_palette_never_lists_two_commands_with_the_same_name() {
        let mut names: Vec<&str> = COMMANDS
            .iter()
            .filter(|command| command.in_palette)
            .map(|command| command.name)
            .collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn every_group_has_commands() {
        for group in CommandGroup::ALL {
            assert!(
                COMMANDS.iter().any(|command| command.group == group),
                "{group:?}"
            );
        }
    }

    #[test]
    fn each_action_has_one_command() {
        let mut names: Vec<&str> = COMMANDS.iter().map(Command::action_name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn every_command_has_a_shortcut_or_is_in_the_palette() {
        // A few exist on macOS only: Cmd+Backspace and the character
        // palette. "Keyboard shortcuts" has none: it opens from the palette.
        for command in COMMANDS.iter().filter(|command| !command.in_palette) {
            let on_mac = command.keys_on(OperatingSystem::Mac).count();
            let on_linux = command.keys_on(OperatingSystem::Linux).count();
            assert!(on_mac + on_linux > 0, "{}", command.action_name());
        }
    }

    #[gpui::test]
    fn every_action_of_the_app_is_in_the_registry(cx: &mut TestAppContext) {
        let registered: Vec<&str> = COMMANDS.iter().map(Command::action_name).collect();
        cx.update(|cx| {
            let app_actions: Vec<&str> = cx
                .all_action_names()
                .iter()
                .copied()
                .filter(|name| name.starts_with("editor::") || name.starts_with("atelier::"))
                .collect();
            for name in &app_actions {
                assert!(registered.contains(name), "{name} has no command");
            }
            assert_eq!(app_actions.len(), registered.len());
        });
    }

    #[gpui::test]
    fn menus_read_the_label_of_the_bound_shortcut(cx: &mut TestAppContext) {
        cx.update(|cx| {
            bind_keys_for(&keyboard::mac_azerty(), cx);
            assert_eq!(
                shortcut_label(&editor::OpenBlockMenu, cx).as_deref(),
                Some("⌘:")
            );
            assert_eq!(
                shortcut_label(&editor::ToggleSidebar, cx).as_deref(),
                Some("⌘S")
            );
            assert_eq!(shortcut_label(&editor::Left, cx).as_deref(), Some("←"));
        });
    }
}
