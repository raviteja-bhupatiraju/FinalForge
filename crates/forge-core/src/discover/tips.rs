//! Tips of the day ("Did you know?"): each names the command it is about,
//! so the start page shows the command's current key and a button that
//! runs it.

/// A tip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tip {
    /// The text; `{key}` becomes the command's current key ("Ctrl+P"),
    /// or the menu path when it has no key.
    pub text: &'static str,
    /// The command's settings key (`QuickOpen`, `Help.Context`; see
    /// `keymap::command_key`).
    pub command: &'static str,
}

pub const TIPS: &[Tip] = &[
    Tip {
        text: "The command bar ({key}) finds files, commands, symbols, lines and text in one box. Type ? in it to see the prefixes (> commands, @ symbols, : a line, % text).",
        command: "Palette.SearchEverywhere",
    },
    Tip {
        text: "The Command Palette ({key}) runs any command by name and shows its shortcut, recently used commands first.",
        command: "CommandPalette",
    },
    Tip {
        text: "Press F1 anywhere: on a property in the Object Inspector, a component on the form, a class on the palette or a word in the code editor, it opens that topic of the help.",
        command: "Help.Context",
    },
    Tip {
        text: "Go to File ({key}) opens any file of the project by a few letters of its name.",
        command: "QuickOpen",
    },
    Tip {
        text: "Go to Symbol in File ({key}) jumps to a function or type of the open file; the Outline window shows them all and follows the caret.",
        command: "GotoSymbol",
    },
    Tip {
        text: "Find All References ({key}) lists every use of the symbol at the caret in the References window, grouped by file.",
        command: "FindReferences",
    },
    Tip {
        text: "Peek Definition ({key}) shows the code of the symbol at the caret right under the line, without leaving your place.",
        command: "Nav.PeekDefinition",
    },
    Tip {
        text: "Quick Fix ({key}, also Alt+Enter) offers the language server's fixes and refactorings at the caret. In the Problems window, right-click a problem for its fixes.",
        command: "QuickFix",
    },
    Tip {
        text: "Toggle Form/Unit ({key}) switches between the form designer and its code, as in Delphi.",
        command: "OpenCode",
    },
    Tip {
        text: "Run ({key}) builds and runs the project; Compile (Ctrl+F9) only builds it.",
        command: "RunApp",
    },
    Tip {
        text: "Rename Symbol ({key}) renames a function, type or variable in every file that uses it.",
        command: "RenameSymbol",
    },
    Tip {
        text: "Help > Keyboard Shortcuts lists every key of the IDE as you have mapped them; Tools > Options > Key Mappings changes them.",
        command: "Help.KeyboardShortcuts",
    },
    Tip {
        text: "Back ({key}) and Forward (Alt+Right) return to where you were before a jump.",
        command: "NavigateBack",
    },
    Tip {
        text: "The breadcrumbs above the editor show where the caret is (module, type, function); click one to jump to a sibling.",
        command: "Nav.ToggleBreadcrumbs",
    },
    Tip {
        text: "New Items ({key}) creates Rust, Nim and Zig projects, polyglot samples, libraries and wizards.",
        command: "NewItems",
    },
];

/// The tip for day `day` (days since 1970, so it changes daily).
pub fn tip_for_day(day: u64) -> usize {
    (day % TIPS.len() as u64) as usize
}

/// `tip`'s text with its command's key (`key`; empty: `fallback`, the
/// menu path).
pub fn tip_text(tip: &Tip, key: &str, fallback: &str) -> String {
    let k = if key.is_empty() { fallback } else { key };
    tip.text.replace("{key}", k)
}

/// Days since 1970 now (for [`tip_for_day`]).
pub fn today() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tip_for_day_cycles_and_tip_text_substitutes_the_key_or_the_menu_path() {
        assert_eq!(tip_for_day(0), 0);
        assert_eq!(tip_for_day(TIPS.len() as u64 + 1), 1);
        let t = Tip {
            text: "Press {key}.",
            command: "X",
        };
        assert_eq!(tip_text(&t, "Ctrl+P", "View > X"), "Press Ctrl+P.");
        assert_eq!(tip_text(&t, "", "View > X"), "Press View > X.");
        assert!(TIPS.iter().all(|t| !t.command.is_empty()));
    }
}
