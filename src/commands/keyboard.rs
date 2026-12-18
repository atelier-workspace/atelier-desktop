//! The user's keyboard layout, and what it does to the app's shortcuts.
//!
//! Every shortcut of the app is written for a US (QWERTY) keyboard
//! (`secondary-/`). [`KeyboardLayout::adapt`] turns it into the keys the
//! user really presses on their own keyboard, and into the label the app
//! shows for it, so the two always agree: on a French AZERTY Mac, `secondary-/`
//! is bound to Cmd+: and shown as `⌘:`.
//!
//! Where the layout comes from:
//!
//! - **macOS**: GPUI knows the "key equivalents" macOS uses to adapt menu
//!   shortcuts, for about sixty layouts (`/` becomes `:` on AZERTY, `[`
//!   becomes `ö` on QWERTZ). The app reads that table.
//! - **Linux**: GPUI only gives the layout's name ("French") and reports each
//!   key by the character it types. The app keeps its own tables for a few
//!   layouts ([`super::linux_layouts`]); any other layout keeps the US keys.
//!
//! The digits keep their label: on AZERTY, Cmd+Option+1 is typed on the key
//! that shows both `&` and `1`, and the app shows `⌥⌘1`, easier to read.
//!
//! A symbol pressed alone (`+`, `-` on a whiteboard) is the exception: it
//! means "the key that types this character", wherever it is and with
//! Shift or not, so it is never adapted. GPUI matches it with what the key
//! typed: `+` is Shift+= on a US or French keyboard, a key of its own on a
//! German one.

use std::collections::HashMap;

use gpui::{App, InvalidKeystrokeError, Keystroke, Modifiers, OperatingSystem};

use super::linux_layouts;

/// How one key of a US keyboard is typed on the user's layout, when it
/// differs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeyEquivalent {
    /// The key GPUI reports when it is pressed with a modifier: what the
    /// shortcut is bound to (`":"`, or `"eacute"` for `é` on Linux).
    pub(crate) typed_key: String,
    /// What the key's cap shows, for the labels (`"é"`).
    pub(crate) keycap: String,
}

impl KeyEquivalent {
    /// A key whose cap shows the character it types, as on macOS.
    pub(crate) fn same_keycap(typed_key: &str) -> Self {
        KeyEquivalent {
            typed_key: typed_key.to_string(),
            keycap: typed_key.to_string(),
        }
    }
}

/// The user's keyboard: its operating system, its layout's name, and how
/// the keys of a US keyboard are typed on it.
#[derive(Clone, Debug)]
pub(crate) struct KeyboardLayout {
    os: OperatingSystem,
    name: String,
    /// The US keys typed differently on this layout, by their US character.
    /// A key missing here is typed as on a US keyboard.
    equivalents: HashMap<char, KeyEquivalent>,
}

/// A shortcut adapted to the user's keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AdaptedShortcut {
    /// What the shortcut is bound to.
    pub(crate) keystroke: Keystroke,
    /// What the app shows for it: `⌘:` on macOS, `Ctrl+:` on Linux.
    pub(crate) label: String,
}

impl KeyboardLayout {
    /// The layout the user types with now, read from the platform.
    pub(crate) fn current(cx: &App) -> Self {
        let os = cx.platform_info().os;
        let name = cx.keyboard_layout().name().to_string();
        let equivalents = if os == OperatingSystem::Mac {
            cx.keyboard_mapper()
                .get_key_equivalents()
                .map(|table| {
                    table
                        .iter()
                        .map(|(&us_key, &typed_key)| {
                            (us_key, KeyEquivalent::same_keycap(&typed_key.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default()
        } else {
            linux_layouts::equivalents(&name)
        };
        Self::new(os, &name, equivalents)
    }

    /// A layout made of the given equivalents, for Linux's tables and for
    /// the tests.
    pub(crate) fn new(
        os: OperatingSystem,
        name: &str,
        equivalents: HashMap<char, KeyEquivalent>,
    ) -> Self {
        KeyboardLayout {
            os,
            name: name.to_string(),
            equivalents,
        }
    }

    /// The operating system the shortcuts are written for.
    pub(crate) fn os(&self) -> OperatingSystem {
        self.os
    }

    /// The layout's name, as the system gives it ("French").
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Turns a shortcut written for a US keyboard (`secondary-alt-1`) into
    /// the keys pressed on this layout, and their label.
    ///
    /// Fails when `us_shortcut` isn't a valid GPUI keystroke.
    pub(crate) fn adapt(
        &self,
        us_shortcut: &str,
    ) -> Result<AdaptedShortcut, InvalidKeystrokeError> {
        let mut keystroke = Keystroke::parse_with_os(us_shortcut, self.os)?;
        let mut keycap = keystroke.key.clone();
        let us_character = single_character(&keystroke.key);
        // Typed alone, a symbol is found by its character (see the module's
        // doc); the table only moves keys pressed with a modifier, and
        // digits.
        let is_symbol_alone = !keystroke.modifiers.modified()
            && us_character.is_some_and(|character| !character.is_ascii_alphanumeric());
        if let Some(us_character) = us_character
            && !is_symbol_alone
            && let Some(equivalent) = self.equivalents.get(&us_character)
        {
            keystroke.key = equivalent.typed_key.clone();
            keycap = if us_character.is_ascii_digit() {
                us_character.to_string()
            } else {
                equivalent.keycap.clone()
            };
        }
        let label = shortcut_label(&keystroke.modifiers, &keycap, self.os);
        Ok(AdaptedShortcut { keystroke, label })
    }
}

/// The only character of `key`, if it has exactly one (`"/"`, not `"left"`).
fn single_character(key: &str) -> Option<char> {
    let mut characters = key.chars();
    let first = characters.next()?;
    characters.next().is_none().then_some(first)
}

/// How a shortcut is written for the user: `⌃⌥⇧⌘K` on macOS (the order of
/// the system's menus), `Ctrl+Alt+Shift+K` on Linux.
pub(crate) fn shortcut_label(modifiers: &Modifiers, keycap: &str, os: OperatingSystem) -> String {
    let key = key_label(keycap, os);
    if os == OperatingSystem::Mac {
        let mut label = String::new();
        for (held, symbol) in [
            (modifiers.control, "⌃"),
            (modifiers.alt, "⌥"),
            (modifiers.shift, "⇧"),
            (modifiers.platform, "⌘"),
            (modifiers.function, "fn"),
        ] {
            if held {
                label.push_str(symbol);
            }
        }
        label.push_str(&key);
        label
    } else {
        let mut parts: Vec<&str> = [
            (modifiers.control, "Ctrl"),
            (modifiers.alt, "Alt"),
            (modifiers.shift, "Shift"),
            (modifiers.platform, "Super"),
            (modifiers.function, "Fn"),
        ]
        .into_iter()
        .filter(|&(held, _)| held)
        .map(|(_, name)| name)
        .collect();
        parts.push(&key);
        parts.join("+")
    }
}

/// How one key is written: a symbol for the keys macOS shows with one
/// (`↩`, `⌫`), a word on Linux (`Enter`), arrows on both, and letters in
/// capitals.
fn key_label(key: &str, os: OperatingSystem) -> String {
    let on_mac = os == OperatingSystem::Mac;
    let label = match key {
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        "enter" if on_mac => "↩",
        "enter" => "Enter",
        "backspace" if on_mac => "⌫",
        "backspace" => "Backspace",
        "delete" if on_mac => "⌦",
        "delete" => "Delete",
        "tab" if on_mac => "⇥",
        "tab" => "Tab",
        "escape" if on_mac => "⎋",
        "escape" => "Esc",
        "home" if on_mac => "↖",
        "home" => "Home",
        "end" if on_mac => "↘",
        "end" => "End",
        "space" => "Space",
        other => return other.to_ascii_uppercase(),
    };
    label.to_string()
}

/// The keys of Apple's French AZERTY layout that the app's shortcuts use,
/// as GPUI's table gives them, for the tests.
#[cfg(test)]
pub(crate) fn mac_azerty() -> KeyboardLayout {
    let equivalents = [
        ('1', "&"),
        ('2', "é"),
        ('3', "\""),
        ('4', "'"),
        ('5', "("),
        ('6', "§"),
        ('7', "è"),
        ('8', "!"),
        ('9', "ç"),
        ('0', "à"),
        ('/', ":"),
        ('[', "^"),
        (']', "$"),
        ('\\', "`"),
    ]
    .into_iter()
    .map(|(us_key, typed_key)| (us_key, KeyEquivalent::same_keycap(typed_key)))
    .collect();
    KeyboardLayout::new(OperatingSystem::Mac, "French", equivalents)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn us(os: OperatingSystem) -> KeyboardLayout {
        KeyboardLayout::new(os, "U.S.", HashMap::new())
    }

    fn label(layout: &KeyboardLayout, us_shortcut: &str) -> String {
        layout.adapt(us_shortcut).unwrap().label
    }

    fn bound_to(layout: &KeyboardLayout, us_shortcut: &str) -> String {
        layout
            .adapt(us_shortcut)
            .unwrap()
            .keystroke
            .unparse(layout.os())
    }

    #[test]
    fn a_us_keyboard_keeps_the_written_keys() {
        assert_eq!(bound_to(&us(OperatingSystem::Mac), "secondary-c"), "cmd-c");
        assert_eq!(
            bound_to(&us(OperatingSystem::Linux), "secondary-c"),
            "ctrl-c"
        );
    }

    #[test]
    fn macos_shows_symbols_in_the_order_of_its_menus() {
        let layout = us(OperatingSystem::Mac);
        assert_eq!(label(&layout, "secondary-c"), "⌘C");
        assert_eq!(label(&layout, "secondary-shift-z"), "⇧⌘Z");
        assert_eq!(label(&layout, "cmd-ctrl-alt-shift-k"), "⌃⌥⇧⌘K");
        assert_eq!(label(&layout, "alt-backspace"), "⌥⌫");
        assert_eq!(label(&layout, "secondary-shift-up"), "⇧⌘↑");
        assert_eq!(label(&layout, "shift-enter"), "⇧↩");
        assert_eq!(label(&layout, "ctrl-cmd-space"), "⌃⌘Space");
    }

    #[test]
    fn linux_spells_the_modifiers_with_plus_signs() {
        let layout = us(OperatingSystem::Linux);
        assert_eq!(label(&layout, "secondary-c"), "Ctrl+C");
        assert_eq!(label(&layout, "secondary-shift-z"), "Ctrl+Shift+Z");
        assert_eq!(label(&layout, "ctrl-alt-shift-k"), "Ctrl+Alt+Shift+K");
        assert_eq!(label(&layout, "ctrl-backspace"), "Ctrl+Backspace");
        assert_eq!(label(&layout, "escape"), "Esc");
        assert_eq!(label(&layout, "shift-tab"), "Shift+Tab");
    }

    #[test]
    fn azerty_on_macos_types_the_block_menu_with_the_colon_key() {
        let layout = mac_azerty();
        assert_eq!(bound_to(&layout, "secondary-/"), "cmd-:");
        assert_eq!(label(&layout, "secondary-/"), "⌘:");
        assert_eq!(label(&layout, "secondary-["), "⌘^");
    }

    #[test]
    fn digits_keep_their_label_on_azerty() {
        let layout = mac_azerty();
        assert_eq!(bound_to(&layout, "secondary-alt-1"), "alt-cmd-&");
        assert_eq!(label(&layout, "secondary-alt-1"), "⌥⌘1");
        assert_eq!(bound_to(&layout, "secondary-alt-2"), "alt-cmd-é");
        assert_eq!(label(&layout, "secondary-alt-2"), "⌥⌘2");
    }

    #[test]
    fn a_symbol_typed_alone_is_bound_to_its_character_on_every_layout() {
        // Apple's "French - PC" moves `-` with a modifier to the `)` key,
        // and the German layout `=` to the `*` key: alone, they stay
        // themselves.
        let moved = |us_key, typed_key| {
            KeyboardLayout::new(
                OperatingSystem::Mac,
                "Moved",
                HashMap::from([(us_key, KeyEquivalent::same_keycap(typed_key))]),
            )
        };
        let french_pc = moved('-', ")");
        assert_eq!(bound_to(&french_pc, "-"), "-");
        assert_eq!(label(&french_pc, "-"), "-");
        assert_eq!(bound_to(&french_pc, "secondary--"), "cmd-)", "with Cmd");
        let german = moved('=', "*");
        assert_eq!(bound_to(&german, "="), "=");
        assert_eq!(bound_to(&mac_azerty(), "+"), "+");
        assert_eq!(label(&mac_azerty(), "+"), "+");
        // A digit alone keeps its place: `à` on AZERTY, shown as 0.
        let french_linux = KeyboardLayout::new(
            OperatingSystem::Linux,
            "French",
            linux_layouts::equivalents("French"),
        );
        assert_eq!(bound_to(&french_linux, "0"), "agrave");
        assert_eq!(label(&french_linux, "0"), "0");
    }

    #[test]
    fn letters_are_never_adapted() {
        let layout = mac_azerty();
        assert_eq!(bound_to(&layout, "secondary-a"), "cmd-a");
        assert_eq!(label(&layout, "secondary-a"), "⌘A");
    }

    #[test]
    fn the_linux_french_layout_binds_what_the_keys_type() {
        let layout = KeyboardLayout::new(
            OperatingSystem::Linux,
            "French",
            linux_layouts::equivalents("French"),
        );
        assert_eq!(bound_to(&layout, "secondary-alt-1"), "ctrl-alt-&");
        assert_eq!(bound_to(&layout, "secondary-alt-2"), "ctrl-alt-eacute");
        assert_eq!(label(&layout, "secondary-alt-2"), "Ctrl+Alt+2");
        assert_eq!(bound_to(&layout, "secondary-alt-6"), "ctrl-alt--");
        assert_eq!(bound_to(&layout, "secondary-/"), "ctrl-:");
        assert_eq!(label(&layout, "secondary-["), "Ctrl+^");
    }

    #[test]
    fn an_unknown_linux_layout_keeps_the_us_keys() {
        let layout = KeyboardLayout::new(
            OperatingSystem::Linux,
            "Klingon",
            linux_layouts::equivalents("Klingon"),
        );
        assert_eq!(bound_to(&layout, "secondary-/"), "ctrl-/");
    }

    #[test]
    fn a_wrong_shortcut_is_refused() {
        assert!(us(OperatingSystem::Mac).adapt("cmd-a-b").is_err());
    }
}
