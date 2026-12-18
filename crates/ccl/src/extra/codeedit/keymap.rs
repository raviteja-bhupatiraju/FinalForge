//! The editor's key map: which key (or chord) runs which editing action.
//! [`EditorKeyMap::standard`] is VS Code's layout (the control's
//! default); an application sets its own with [`CodeEdit::set_key_map`]
//! (an IDE: its key profile's).  The map comes first; caret movement and
//! the basic keys (arrows, Home/End, PgUp/PgDn, Backspace, Delete, Enter,
//! Tab, Esc, with Shift and Ctrl) are built in and serve when the map
//! does not take the key.

use super::*;

/// What a key does in the editor.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EditorAction {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    /// The caret's line (again: one more).
    SelectLine,
    AddNextOccurrence,
    SelectAllOccurrences,
    AddCursorAbove,
    AddCursorBelow,
    AddCursorsToLineEnds,
    DeleteLines,
    MoveLinesUp,
    MoveLinesDown,
    /// Duplicates the lines above (the caret stays on the upper copy).
    CopyLinesUp,
    CopyLinesDown,
    DuplicateSelection,
    InsertLineBelow,
    InsertLineAbove,
    ToggleComment,
    ToggleBlockComment,
    Indent,
    Outdent,
    Fold,
    Unfold,
    FoldAll,
    UnfoldAll,
    GoToBracket,
    TriggerCompletion,
    TriggerParameterHints,
    UpperCase,
    LowerCase,
    /// Sorts the selected lines (a lone caret: every line).
    SortLinesAscending,
    SortLinesDescending,
    /// Removes the later duplicates among the selected lines (a lone
    /// caret: every line).
    DeleteDuplicateLines,
    ReverseLines,
    /// The selected lines (or the caret's and the next) as one.
    JoinLines,
    /// Swaps the characters either side of the caret.
    TransposeCharacters,
    TrimTrailingWhitespace,
    TitleCase,
    SnakeCase,
    KebabCase,
    CamelCase,
    PascalCase,
    /// Deletes from the caret to the line's start (Ctrl+K Backspace).
    DeleteAllLeft,
    /// Deletes from the caret to the line's end (Ctrl+K Ctrl+K).
    DeleteAllRight,
    /// Back to where the cursors were before their last move (Ctrl+U).
    CursorUndo,
    CursorRedo,
    SelectToBracket,
    /// The last selection moves to the next match of its text.
    MoveLastSelectionToNextMatch,
    ToggleFold,
    FoldRecursively,
    UnfoldRecursively,
    /// Folds the ranges this deep (1 to 7), except around the cursors.
    FoldLevel(u8),
    FoldAllRegions,
    FoldAllComments,
    /// Folds everything but the ranges around the cursors.
    FoldOther,
    /// Upper case, or lower case when there is no lower-case letter.
    ToggleCase,
    /// Completes the word before the caret from the file (Alt+/), again: the next.
    CycleExpandWord,
    CycleExpandWordBack,
    /// Re-indents the selected lines by their brackets.
    AutoIndentLines,
    /// Insert / overwrite typing.
    ToggleOverwrite,
    /// Not the editor's: fires [`CodeEdit::on_key_command`] with the name
    /// (an IDE command bound in the editor).
    Command(String),
}

impl EditorAction {
    /// The actions the editor runs itself.
    pub const ALL: [EditorAction; 69] = [
        EditorAction::Undo,
        EditorAction::Redo,
        EditorAction::Cut,
        EditorAction::Copy,
        EditorAction::Paste,
        EditorAction::SelectAll,
        EditorAction::SelectLine,
        EditorAction::AddNextOccurrence,
        EditorAction::SelectAllOccurrences,
        EditorAction::AddCursorAbove,
        EditorAction::AddCursorBelow,
        EditorAction::AddCursorsToLineEnds,
        EditorAction::DeleteLines,
        EditorAction::MoveLinesUp,
        EditorAction::MoveLinesDown,
        EditorAction::CopyLinesUp,
        EditorAction::CopyLinesDown,
        EditorAction::DuplicateSelection,
        EditorAction::InsertLineBelow,
        EditorAction::InsertLineAbove,
        EditorAction::ToggleComment,
        EditorAction::ToggleBlockComment,
        EditorAction::Indent,
        EditorAction::Outdent,
        EditorAction::Fold,
        EditorAction::Unfold,
        EditorAction::FoldAll,
        EditorAction::UnfoldAll,
        EditorAction::GoToBracket,
        EditorAction::TriggerCompletion,
        EditorAction::TriggerParameterHints,
        EditorAction::UpperCase,
        EditorAction::LowerCase,
        EditorAction::SortLinesAscending,
        EditorAction::SortLinesDescending,
        EditorAction::DeleteDuplicateLines,
        EditorAction::ReverseLines,
        EditorAction::JoinLines,
        EditorAction::TransposeCharacters,
        EditorAction::TrimTrailingWhitespace,
        EditorAction::TitleCase,
        EditorAction::SnakeCase,
        EditorAction::KebabCase,
        EditorAction::CamelCase,
        EditorAction::PascalCase,
        EditorAction::DeleteAllLeft,
        EditorAction::DeleteAllRight,
        EditorAction::CursorUndo,
        EditorAction::CursorRedo,
        EditorAction::SelectToBracket,
        EditorAction::MoveLastSelectionToNextMatch,
        EditorAction::ToggleFold,
        EditorAction::FoldRecursively,
        EditorAction::UnfoldRecursively,
        EditorAction::FoldLevel(1),
        EditorAction::FoldLevel(2),
        EditorAction::FoldLevel(3),
        EditorAction::FoldLevel(4),
        EditorAction::FoldLevel(5),
        EditorAction::FoldLevel(6),
        EditorAction::FoldLevel(7),
        EditorAction::FoldAllRegions,
        EditorAction::FoldAllComments,
        EditorAction::FoldOther,
        EditorAction::ToggleCase,
        EditorAction::CycleExpandWord,
        EditorAction::CycleExpandWordBack,
        EditorAction::AutoIndentLines,
        EditorAction::ToggleOverwrite,
    ];

    /// `DeleteLines`; a command's own name.
    pub fn name(&self) -> String {
        match self {
            EditorAction::Command(c) => c.clone(),
            EditorAction::FoldLevel(n) => format!("FoldLevel{n}"),
            a => format!("{a:?}"),
        }
    }

    /// The action named `name` ([`EditorAction::name`]); another name is
    /// a [`EditorAction::Command`].
    pub fn from_name(name: &str) -> EditorAction {
        EditorAction::ALL
            .iter()
            .find(|a| a.name() == name)
            .cloned()
            .unwrap_or_else(|| EditorAction::Command(name.to_string()))
    }

    /// Whether the action changes the text (a read-only editor leaves
    /// its key to others).
    pub fn edits(&self) -> bool {
        use EditorAction::*;
        matches!(
            self,
            Undo | Redo
                | Cut
                | Paste
                | DeleteLines
                | MoveLinesUp
                | MoveLinesDown
                | CopyLinesUp
                | CopyLinesDown
                | DuplicateSelection
                | InsertLineBelow
                | InsertLineAbove
                | ToggleComment
                | ToggleBlockComment
                | Indent
                | Outdent
                | UpperCase
                | LowerCase
                | SortLinesAscending
                | SortLinesDescending
                | DeleteDuplicateLines
                | ReverseLines
                | JoinLines
                | TransposeCharacters
                | TrimTrailingWhitespace
                | TitleCase
                | SnakeCase
                | KebabCase
                | CamelCase
                | PascalCase
                | DeleteAllLeft
                | DeleteAllRight
                | ToggleCase
                | CycleExpandWord
                | CycleExpandWordBack
                | AutoIndentLines
        )
    }
}

/// Keys (chords too) and their actions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditorKeyMap {
    bindings: Vec<(ShortCut, EditorAction)>,
}

impl EditorKeyMap {
    /// The map of `(key, action)` pairs (keys without a key are left
    /// out; the first of a key wins).
    pub fn new(bindings: Vec<(ShortCut, EditorAction)>) -> Self {
        let mut out: Vec<(ShortCut, EditorAction)> = Vec::new();
        for (k, a) in bindings {
            if k.key.is_some() && !out.iter().any(|(x, _)| *x == k) {
                out.push((k, a));
            }
        }
        EditorKeyMap { bindings: out }
    }

    /// No keys: only the built-in ones.
    pub fn empty() -> Self {
        EditorKeyMap::default()
    }

    /// VS Code's keys (and Delphi's block indent, Ctrl+Shift+I / U),
    /// without chords: every other key stays the application's.
    pub fn standard() -> Self {
        use EditorAction::*;
        let table: [(&str, EditorAction); 35] = [
            ("Ctrl+A", SelectAll),
            ("Ctrl+C", Copy),
            ("Ctrl+X", Cut),
            ("Ctrl+V", Paste),
            ("Ctrl+Z", Undo),
            ("Ctrl+Shift+Z", Redo),
            ("Ctrl+Y", Redo),
            ("Ctrl+Ins", Copy),
            ("Shift+Ins", Paste),
            ("Shift+Del", Cut),
            ("Ctrl+D", AddNextOccurrence),
            ("Ctrl+Shift+L", SelectAllOccurrences),
            ("Ctrl+L", SelectLine),
            ("Ctrl+Shift+K", DeleteLines),
            ("Alt+Up", MoveLinesUp),
            ("Alt+Down", MoveLinesDown),
            ("Shift+Alt+Up", CopyLinesUp),
            ("Shift+Alt+Down", CopyLinesDown),
            ("Ctrl+Alt+Up", AddCursorAbove),
            ("Ctrl+Alt+Down", AddCursorBelow),
            ("Shift+Alt+I", AddCursorsToLineEnds),
            ("Ctrl+Enter", InsertLineBelow),
            ("Ctrl+Shift+Enter", InsertLineAbove),
            ("Ctrl+/", ToggleComment),
            ("Shift+Alt+A", ToggleBlockComment),
            ("Ctrl+]", Indent),
            ("Ctrl+[", Outdent),
            ("Ctrl+Shift+I", Indent),
            ("Ctrl+Shift+U", Outdent),
            ("Ctrl+Shift+[", Fold),
            ("Ctrl+Shift+]", Unfold),
            ("Ctrl+Shift+\\", GoToBracket),
            ("Ctrl+Space", TriggerCompletion),
            ("Ctrl+Shift+Space", TriggerParameterHints),
            ("Ctrl+U", CursorUndo),
        ];
        EditorKeyMap::new(
            table
                .into_iter()
                .map(|(k, a)| (ShortCut::parse(k).expect(k), a))
                .collect(),
        )
    }

    pub fn bindings(&self) -> &[(ShortCut, EditorAction)] {
        &self.bindings
    }

    /// The action of one stroke.
    pub fn find(&self, key: VirtualKey, shift: ShiftState) -> Option<&EditorAction> {
        self.bindings
            .iter()
            .find(|(k, _)| k.matches(key, shift))
            .map(|(_, a)| a)
    }

    /// The action of the chord `first` then the stroke.
    pub fn find_chord(
        &self,
        first: ShortCut,
        key: VirtualKey,
        shift: ShiftState,
    ) -> Option<&EditorAction> {
        self.bindings
            .iter()
            .find(|(k, _)| k.matches_chord(first, key, shift))
            .map(|(_, a)| a)
    }

    /// Whether a chord begins with the stroke.
    pub fn starts_chord(&self, key: VirtualKey, shift: ShiftState) -> bool {
        self.bindings
            .iter()
            .any(|(k, _)| k.starts_chord(key, shift))
    }

    /// The first key of `action`.
    pub fn key_of(&self, action: &EditorAction) -> Option<ShortCut> {
        self.bindings
            .iter()
            .find(|(_, a)| a == action)
            .map(|(k, _)| *k)
    }
}

/// `on_key_command` arguments: the command a key in the editor is bound
/// to; `handled` keeps the key from going further.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyCommandArgs {
    pub command: String,
    pub handled: bool,
}

impl CodeEdit {
    /// The key map ([`EditorKeyMap::standard`] unless set).
    pub fn key_map(&self) -> &EditorKeyMap {
        &self.keymap
    }

    pub fn set_key_map(&mut self, map: EditorKeyMap) {
        self.keymap = map;
    }

    /// Runs `action` as its key does; `false` when it does nothing here
    /// (an edit in a read-only editor, a command nobody handled).
    pub fn run_action(&mut self, app: &mut App, action: &EditorAction) -> bool {
        use EditorAction::*;
        if self.read_only && action.edits() {
            return false;
        }
        macros::record_action(self, action);
        match action {
            Undo => self.undo(app),
            Redo => self.redo(app),
            Cut => self.cut(app),
            Copy => self.copy(app),
            Paste => self.paste(app),
            SelectAll => self.select_all(),
            SelectLine => self.select_line(),
            AddNextOccurrence => self.add_next_occurrence(),
            SelectAllOccurrences => self.select_all_occurrences(),
            AddCursorAbove => self.add_cursor_vertically(true),
            AddCursorBelow => self.add_cursor_vertically(false),
            AddCursorsToLineEnds => self.add_cursors_to_line_ends(),
            DeleteLines => self.delete_lines(app),
            MoveLinesUp => self.move_lines(app, true),
            MoveLinesDown => self.move_lines(app, false),
            CopyLinesUp => self.copy_lines(app, true),
            CopyLinesDown => self.copy_lines(app, false),
            DuplicateSelection => self.duplicate_selection(app),
            InsertLineBelow => self.insert_line(app, false),
            InsertLineAbove => self.insert_line(app, true),
            ToggleComment => self.toggle_comment(app),
            ToggleBlockComment => self.toggle_block_comment(app),
            Indent => self.indent_lines(app, false),
            Outdent => self.indent_lines(app, true),
            Fold => {
                let l = self.caret().line;
                self.fold(l);
            }
            Unfold => {
                let l = self.caret().line;
                self.unfold(l);
            }
            FoldAll => self.fold_all(),
            UnfoldAll => self.unfold_all(),
            GoToBracket => self.jump_to_bracket(),
            TriggerCompletion => {
                let caret = self.caret();
                // The user's snippets show at once (a language server's
                // list replaces them, with them, when it comes).
                if self.completion.is_none() {
                    self.show_user_snippets();
                }
                let mut args = CompletionRequestArgs {
                    pos: caret,
                    trigger: None,
                    manual: true,
                };
                crate::fire!(self.on_completion_request, app, self, &mut args);
            }
            TriggerParameterHints => {
                let caret = self.caret();
                let mut args = SignatureRequestArgs {
                    pos: caret,
                    trigger: None,
                    retrigger: self.signature.is_some(),
                };
                crate::fire!(self.on_signature_request, app, self, &mut args);
            }
            UpperCase => self.change_case(app, true),
            LowerCase => self.change_case(app, false),
            SortLinesAscending => {
                self.sort_lines(app, false);
            }
            SortLinesDescending => {
                self.sort_lines(app, true);
            }
            DeleteDuplicateLines => {
                self.delete_duplicate_lines(app);
            }
            ReverseLines => {
                self.reverse_lines(app);
            }
            JoinLines => {
                self.join_lines(app);
            }
            TransposeCharacters => {
                self.transpose_characters(app);
            }
            TrimTrailingWhitespace => {
                self.trim_trailing_whitespace(app);
            }
            TitleCase => {
                self.change_case_to(app, CaseStyle::Title);
            }
            SnakeCase => {
                self.change_case_to(app, CaseStyle::Snake);
            }
            KebabCase => {
                self.change_case_to(app, CaseStyle::Kebab);
            }
            CamelCase => {
                self.change_case_to(app, CaseStyle::Camel);
            }
            PascalCase => {
                self.change_case_to(app, CaseStyle::Pascal);
            }
            DeleteAllLeft => {
                self.delete_all_left(app);
            }
            DeleteAllRight => {
                self.delete_all_right(app);
            }
            CursorUndo => {
                self.cursor_undo();
            }
            CursorRedo => {
                self.cursor_redo();
            }
            SelectToBracket => {
                self.select_to_bracket();
            }
            MoveLastSelectionToNextMatch => {
                self.move_last_selection_to_next_match();
            }
            ToggleFold => {
                let l = self.caret().line;
                self.toggle_fold_at(l);
            }
            FoldRecursively => {
                let l = self.caret().line;
                self.fold_recursively(l);
            }
            UnfoldRecursively => {
                let l = self.caret().line;
                self.unfold_recursively(l);
            }
            FoldLevel(n) => {
                self.fold_level(*n as usize);
            }
            FoldAllRegions => {
                self.fold_all_regions();
            }
            FoldAllComments => {
                self.fold_all_comments();
            }
            FoldOther => {
                self.fold_other();
            }
            ToggleCase => {
                self.toggle_case(app);
            }
            CycleExpandWord => {
                self.cycle_expand_word(app, false);
            }
            CycleExpandWordBack => {
                self.cycle_expand_word(app, true);
            }
            AutoIndentLines => {
                self.auto_indent_lines(app);
            }
            ToggleOverwrite => self.toggle_overwrite(),
            Command(c) => {
                let mut args = KeyCommandArgs {
                    command: c.clone(),
                    handled: false,
                };
                crate::fire!(self.on_key_command, app, self, &mut args);
                return args.handled;
            }
        }
        true
    }

    /// A key through the map: its action (chords too); `None` when the
    /// map does not have it.
    pub(crate) fn map_key(
        &mut self,
        app: &mut App,
        key: VirtualKey,
        shift: ShiftState,
    ) -> Option<bool> {
        if let Some(first) = app.key_chord_prefix() {
            let a = self.keymap.find_chord(first, key, shift).cloned()?;
            return Some(self.run_action(app, &a));
        }
        if let Some(a) = self.keymap.find(key, shift).cloned() {
            let ran = self.run_action(app, &a);
            // Ctrl+Space types a space on Win32 after the key.
            self.eat_space = ran && key == VirtualKey::SPACE;
            return Some(ran);
        }
        if self.keymap.starts_chord(key, shift) {
            app.begin_key_chord(Some(self.ctl.base.id()), key, shift);
            return Some(true);
        }
        None
    }
}
