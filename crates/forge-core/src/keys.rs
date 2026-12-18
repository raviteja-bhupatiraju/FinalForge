//! Key profiles: the keyboard layouts of Delphi, Eclipse, IntelliJ IDEA,
//! VS Code and Visual Studio, and the user's own.
//!
//! The keys come in two layers, each with its profile:
//!
//! * **IDE**: the menus' commands (build, run, debug, the designer, tool
//!   windows, files).  Their keys work anywhere in the main window.
//! * **Editor**: editing and code navigation ([`EDITOR_LAYER`]).  Their
//!   keys win while a code editor has the focus; elsewhere a navigation
//!   command's key works too unless an IDE key has it (an editing
//!   action's, [`focus_only`], never does).
//!
//! The defaults are Delphi for the IDE and Eclipse for the editor.  A
//! profile names keys by command (`Debug.StepOver = F8`, `Editor.DeleteLine
//! = Ctrl+D`; an empty key is none, two strokes a chord: `Ctrl+K Ctrl+C`);
//! a command it does not name keeps Final Forge's own key.  The built-in
//! profiles are `assets/keymaps/*.keys`; the user's (Save As, Import) live
//! in `%APPDATA%\Final Forge\keymaps\*.keys`, each based on a built-in one
//! per layer (`@ide-base`, `@editor-base`) and listing only what differs.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ccl::types::ShortCut;

/// The IDE layer's default profile.
pub const DEFAULT_IDE: &str = "Delphi";
/// The editor layer's default profile.
pub const DEFAULT_EDITOR: &str = "Eclipse";

/// The built-in profiles' files, in the order they are listed.
pub const BUILTIN_FILES: [&str; 5] = [
    include_str!("../../final-forge/assets/keymaps/delphi.keys"),
    include_str!("../../final-forge/assets/keymaps/eclipse.keys"),
    include_str!("../../final-forge/assets/keymaps/intellij.keys"),
    include_str!("../../final-forge/assets/keymaps/vscode.keys"),
    include_str!("../../final-forge/assets/keymaps/visualstudio.keys"),
];

/// The editor layer: the commands (by settings key) whose keys the editor
/// profile gives.  The rest are the IDE layer's.
pub const EDITOR_LAYER: &[&str] = &[
    // Search and navigation.
    "Find",
    "Replace",
    "FindNext",
    "FindPrevious",
    "GotoLine",
    "QuickOpen",
    "FindInFiles",
    "GotoSymbol",
    "WorkspaceSymbol",
    "FindReferences",
    "GotoImplementation",
    "NavigateBack",
    "NavigateForward",
    "Nav.GotoDefinition",
    "Nav.GotoDeclaration",
    "Nav.GotoTypeDefinition",
    "Nav.PeekDefinition",
    "Nav.RecentFiles",
    "Nav.LastEditLocation",
    "Nav.NextMember",
    "Nav.PreviousMember",
    "Nav.NextUsage",
    "Nav.PreviousUsage",
    "Nav.QuickDocumentation",
    "Nav.TypeHierarchy",
    "Nav.SelectInProjects",
    "CallHierarchy",
    "Problems.Next",
    "Problems.Previous",
    "Search.NextResult",
    "Search.PreviousResult",
    "Docs.Symbol",
    "Help.KeyAssist",
    // The language server's edits.
    "RenameSymbol",
    "FormatDocument",
    "QuickFix",
    "Editor.FormatSelection",
    "Editor.ExpandSelection",
    "Editor.ShrinkSelection",
    // Quick fixes, source actions and statements.
    "Editor.CompleteStatement",
    "Editor.SurroundStatement",
    "Refactor.OrganizeImports",
    "Refactor.ExtractVariable",
    "Refactor.ExtractFunction",
    "Refactor.ExtractConstant",
    "Refactor.InlineVariable",
    "Source.FixAll",
    // The editor's own.
    "Editor.WordWrap",
    "Editor.ZoomIn",
    "Editor.ZoomOut",
    "Editor.ZoomReset",
    "Editor.InsertSnippet",
    "Editor.NextOccurrence",
    "Editor.AllOccurrences",
    "Editor.CursorAbove",
    "Editor.CursorBelow",
    "Editor.CursorsLineEnds",
    "Editor.Fold",
    "Editor.Unfold",
    "Editor.FoldAll",
    "Editor.UnfoldAll",
    "Editor.GoToBracket",
    "Editor.DeleteLine",
    "Editor.DuplicateLineDown",
    "Editor.DuplicateSelection",
    "Editor.DuplicateLineUp",
    "Editor.MoveLineUp",
    "Editor.MoveLineDown",
    "Editor.ToggleComment",
    "Editor.ToggleBlockComment",
    "Editor.Indent",
    "Editor.Outdent",
    "Editor.InsertLineBelow",
    "Editor.InsertLineAbove",
    "Editor.SelectLine",
    "Editor.UpperCase",
    "Editor.LowerCase",
    "Editor.TriggerCompletion",
    "Editor.ParameterHints",
    "Editor.SortLinesAscending",
    "Editor.SortLinesDescending",
    "Editor.DeleteDuplicateLines",
    "Editor.ReverseLines",
    "Editor.JoinLines",
    "Editor.TransposeCharacters",
    "Editor.TrimTrailingWhitespace",
    "Editor.TitleCase",
    "Editor.SnakeCase",
    "Editor.KebabCase",
    "Editor.CamelCase",
    "Editor.PascalCase",
    "Editor.DeleteAllLeft",
    "Editor.DeleteAllRight",
    "Editor.CursorUndo",
    "Editor.CursorRedo",
    "Editor.SelectToBracket",
    "Editor.MoveLastSelection",
    "Editor.ToggleFold",
    "Editor.FoldRecursively",
    "Editor.UnfoldRecursively",
    "Editor.FoldLevel1",
    "Editor.FoldLevel2",
    "Editor.FoldLevel3",
    "Editor.FoldLevel4",
    "Editor.FoldLevel5",
    "Editor.FoldLevel6",
    "Editor.FoldLevel7",
    "Editor.FoldAllRegions",
    "Editor.FoldAllComments",
    "Editor.FoldOther",
    "Editor.ToggleCase",
    "Editor.AutoIndent",
    "Editor.CycleExpandWord",
    "Editor.CycleExpandWordBack",
    "Editor.ToggleOverwrite",
];

/// Commands the code editor runs itself: `(command, editor action)`
/// ([`ccl::extra::EditorAction::name`]).  The IDE layer's clipboard and
/// undo keys go to the editor this way too.
pub const EDITOR_ACTIONS: &[(&str, &str)] = &[
    ("Undo", "Undo"),
    ("Redo", "Redo"),
    ("Cut", "Cut"),
    ("Copy", "Copy"),
    ("Paste", "Paste"),
    ("SelectAll", "SelectAll"),
    ("Editor.NextOccurrence", "AddNextOccurrence"),
    ("Editor.AllOccurrences", "SelectAllOccurrences"),
    ("Editor.CursorAbove", "AddCursorAbove"),
    ("Editor.CursorBelow", "AddCursorBelow"),
    ("Editor.CursorsLineEnds", "AddCursorsToLineEnds"),
    ("Editor.Fold", "Fold"),
    ("Editor.Unfold", "Unfold"),
    ("Editor.FoldAll", "FoldAll"),
    ("Editor.UnfoldAll", "UnfoldAll"),
    ("Editor.GoToBracket", "GoToBracket"),
    ("Editor.DeleteLine", "DeleteLines"),
    ("Editor.DuplicateLineDown", "CopyLinesDown"),
    ("Editor.DuplicateSelection", "DuplicateSelection"),
    ("Editor.DuplicateLineUp", "CopyLinesUp"),
    ("Editor.MoveLineUp", "MoveLinesUp"),
    ("Editor.MoveLineDown", "MoveLinesDown"),
    ("Editor.ToggleComment", "ToggleComment"),
    ("Editor.ToggleBlockComment", "ToggleBlockComment"),
    ("Editor.Indent", "Indent"),
    ("Editor.Outdent", "Outdent"),
    ("Editor.InsertLineBelow", "InsertLineBelow"),
    ("Editor.InsertLineAbove", "InsertLineAbove"),
    ("Editor.SelectLine", "SelectLine"),
    ("Editor.UpperCase", "UpperCase"),
    ("Editor.LowerCase", "LowerCase"),
    ("Editor.TriggerCompletion", "TriggerCompletion"),
    ("Editor.ParameterHints", "TriggerParameterHints"),
    ("Editor.SortLinesAscending", "SortLinesAscending"),
    ("Editor.SortLinesDescending", "SortLinesDescending"),
    ("Editor.DeleteDuplicateLines", "DeleteDuplicateLines"),
    ("Editor.ReverseLines", "ReverseLines"),
    ("Editor.JoinLines", "JoinLines"),
    ("Editor.TransposeCharacters", "TransposeCharacters"),
    ("Editor.TrimTrailingWhitespace", "TrimTrailingWhitespace"),
    ("Editor.TitleCase", "TitleCase"),
    ("Editor.SnakeCase", "SnakeCase"),
    ("Editor.KebabCase", "KebabCase"),
    ("Editor.CamelCase", "CamelCase"),
    ("Editor.PascalCase", "PascalCase"),
    ("Editor.DeleteAllLeft", "DeleteAllLeft"),
    ("Editor.DeleteAllRight", "DeleteAllRight"),
    ("Editor.CursorUndo", "CursorUndo"),
    ("Editor.CursorRedo", "CursorRedo"),
    ("Editor.SelectToBracket", "SelectToBracket"),
    ("Editor.MoveLastSelection", "MoveLastSelectionToNextMatch"),
    ("Editor.ToggleFold", "ToggleFold"),
    ("Editor.FoldRecursively", "FoldRecursively"),
    ("Editor.UnfoldRecursively", "UnfoldRecursively"),
    ("Editor.FoldLevel1", "FoldLevel1"),
    ("Editor.FoldLevel2", "FoldLevel2"),
    ("Editor.FoldLevel3", "FoldLevel3"),
    ("Editor.FoldLevel4", "FoldLevel4"),
    ("Editor.FoldLevel5", "FoldLevel5"),
    ("Editor.FoldLevel6", "FoldLevel6"),
    ("Editor.FoldLevel7", "FoldLevel7"),
    ("Editor.FoldAllRegions", "FoldAllRegions"),
    ("Editor.FoldAllComments", "FoldAllComments"),
    ("Editor.FoldOther", "FoldOther"),
    ("Editor.ToggleCase", "ToggleCase"),
    ("Editor.AutoIndent", "AutoIndentLines"),
    ("Editor.CycleExpandWord", "CycleExpandWord"),
    ("Editor.CycleExpandWordBack", "CycleExpandWordBack"),
    ("Editor.ToggleOverwrite", "ToggleOverwrite"),
];

/// Keys the editor keeps for its actions when no command of the profiles
/// has them (the classic clipboard keys, VS Code's second Redo).
pub const EDITOR_EXTRA_KEYS: &[(&str, &str)] = &[
    ("Ctrl+Ins", "Copy"),
    ("Shift+Ins", "Paste"),
    ("Shift+Del", "Cut"),
    ("Ctrl+Shift+Z", "Redo"),
];

/// Which profile gives a command its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    Ide,
    Editor,
}

impl Layer {
    /// The layer of the command with settings key `command`.
    pub fn of(command: &str) -> Layer {
        if EDITOR_LAYER.contains(&command) {
            Layer::Editor
        } else {
            Layer::Ide
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Layer::Ide => "IDE",
            Layer::Editor => "Editor",
        }
    }
}

/// The editor action a command runs in the editor, if it is one.
pub fn editor_action(command: &str) -> Option<&'static str> {
    EDITOR_ACTIONS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, a)| *a)
}

/// Whether the command's key works only while a code editor has the
/// focus (an editing action: its key elsewhere would edit a file the user
/// is not looking at).
pub fn focus_only(command: &str) -> bool {
    Layer::of(command) == Layer::Editor
        && (editor_action(command).is_some() || command == "Editor.InsertSnippet")
}

/// A profile: keys by command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyProfile {
    pub name: String,
    /// One of the five that come with Final Forge (read-only).
    pub builtin: bool,
    /// A user profile's built-in profile for the IDE layer: the keys it
    /// does not name come from there.
    pub ide_base: String,
    /// ... and for the editor layer.
    pub editor_base: String,
    /// `(command, key)`; an empty key is none.
    pub keys: Vec<(String, String)>,
    /// Lines that were not understood: `(line number, text)`.
    pub errors: Vec<(usize, String)>,
}

impl KeyProfile {
    /// A profile file: `@name = ...`, `@base = ...` (both layers),
    /// `@ide-base = ...`, `@editor-base = ...`, `[ide]` / `[editor]`
    /// section lines (for the reader), `#` comments and one
    /// `Command = Key` per line.
    pub fn parse(text: &str) -> KeyProfile {
        let mut p = KeyProfile::default();
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty()
                || line.starts_with('#')
                || (line.starts_with('[') && line.ends_with(']'))
            {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                p.errors.push((i + 1, line.to_string()));
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "@name" => p.name = v.to_string(),
                "@base" => {
                    p.ide_base = v.to_string();
                    p.editor_base = v.to_string();
                }
                "@ide-base" => p.ide_base = v.to_string(),
                "@editor-base" => p.editor_base = v.to_string(),
                _ if k.is_empty() || k.starts_with('@') || ShortCut::parse(v).is_none() => {
                    p.errors.push((i + 1, line.to_string()))
                }
                _ => p.set(k, v),
            }
        }
        p
    }

    /// The file text ([`KeyProfile::parse`] reads it back): the IDE
    /// layer's keys, then the editor's.
    pub fn to_text(&self) -> String {
        let mut s = format!(
            "# Final Forge key profile: one `Command = Key` per line (an empty key is none).\n# Commands not named here have the base profile's key.\n@name = {}\n",
            self.name
        );
        if self.ide_base == self.editor_base {
            s.push_str(&format!("@base = {}\n", self.ide_base));
        } else {
            s.push_str(&format!(
                "@ide-base = {}\n@editor-base = {}\n",
                self.ide_base, self.editor_base
            ));
        }
        for layer in [Layer::Ide, Layer::Editor] {
            let keys: Vec<&(String, String)> = self
                .keys
                .iter()
                .filter(|(c, _)| Layer::of(c) == layer)
                .collect();
            if keys.is_empty() {
                continue;
            }
            s.push_str(&format!("\n[{}]\n", layer.name().to_lowercase()));
            for (c, k) in keys {
                s.push_str(&if k.is_empty() {
                    format!("{c} =\n")
                } else {
                    format!("{c} = {k}\n")
                });
            }
        }
        s
    }

    /// The key the profile itself names for `command` (`Some("")`: none).
    pub fn get(&self, command: &str) -> Option<&str> {
        self.keys
            .iter()
            .find(|(c, _)| c == command)
            .map(|(_, k)| k.as_str())
    }

    /// Names `key` for `command` (`""`: none).
    pub fn set(&mut self, command: &str, key: &str) {
        let key = ShortCut::parse(key)
            .filter(|s| s.key.is_some())
            .map(|s| s.to_string())
            .unwrap_or_default();
        match self.keys.iter_mut().find(|(c, _)| c == command) {
            Some(e) => e.1 = key,
            None => self.keys.push((command.to_string(), key)),
        }
    }

    /// Forgets `command`: it gets the base profile's key.
    pub fn remove(&mut self, command: &str) {
        self.keys.retain(|(c, _)| c != command);
    }

    /// The base profile of `layer`.
    pub fn base(&self, layer: Layer) -> &str {
        match layer {
            Layer::Ide => &self.ide_base,
            Layer::Editor => &self.editor_base,
        }
    }
}

/// The five built-in profiles (Delphi, Eclipse, IntelliJ IDEA, VS Code,
/// Visual Studio).
pub fn builtin_profiles() -> &'static [KeyProfile] {
    static ALL: OnceLock<Vec<KeyProfile>> = OnceLock::new();
    ALL.get_or_init(|| {
        BUILTIN_FILES
            .iter()
            .map(|t| {
                let mut p = KeyProfile::parse(t);
                p.builtin = true;
                p
            })
            .collect()
    })
}

/// The built-in profile named `name` (case does not matter).
pub fn builtin(name: &str) -> Option<&'static KeyProfile> {
    builtin_profiles()
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
}

/// A file name for profile `name`: `My Keys.keys`, without the characters
/// Windows forbids.
pub fn file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("{}.keys", clean.trim().trim_end_matches('.'))
}

/// The built-in and the user's profiles, and which one each layer uses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyProfiles {
    /// The user's profiles.
    pub custom: Vec<KeyProfile>,
    /// The IDE layer's profile (empty: [`DEFAULT_IDE`]).
    pub ide: String,
    /// The editor layer's profile (empty: [`DEFAULT_EDITOR`]).
    pub editor: String,
}

impl KeyProfiles {
    /// Every profile's name, the built-in ones first.
    pub fn names(&self) -> Vec<String> {
        builtin_profiles()
            .iter()
            .chain(&self.custom)
            .map(|p| p.name.clone())
            .collect()
    }

    pub fn get(&self, name: &str) -> Option<&KeyProfile> {
        self.custom
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .or_else(|| builtin(name))
    }

    /// The profile `layer` uses (an unknown one: the default).
    pub fn active(&self, layer: Layer) -> String {
        let (name, default) = match layer {
            Layer::Ide => (&self.ide, DEFAULT_IDE),
            Layer::Editor => (&self.editor, DEFAULT_EDITOR),
        };
        match self.get(name) {
            Some(p) => p.name.clone(),
            None => default.to_string(),
        }
    }

    /// The built-in profile behind `name` for `layer` (itself when it is
    /// one).
    pub fn base_of(&self, name: &str, layer: Layer) -> String {
        match self.get(name) {
            Some(p) if p.builtin => p.name.clone(),
            Some(p) => builtin(p.base(layer))
                .map_or_else(|| default_of(layer).to_string(), |b| b.name.clone()),
            None => default_of(layer).to_string(),
        }
    }

    /// What profile `name` says for `command` (in the command's layer):
    /// `None` when it says nothing (the command keeps its own key).
    pub fn lookup(&self, name: &str, command: &str) -> Option<ShortCut> {
        let p = self.get(name)?;
        let text = match p.get(command) {
            Some(k) => k,
            None if p.builtin => return None,
            None => builtin(p.base(Layer::of(command)))?.get(command)?,
        };
        Some(ShortCut::parse(text).unwrap_or_default())
    }

    /// The key `command` has now: its layer's profile's, else `default`
    /// (the command's own).
    pub fn key(&self, command: &str, default: ShortCut) -> ShortCut {
        self.lookup(&self.active(Layer::of(command)), command)
            .unwrap_or(default)
    }

    /// A user profile named `name` with what the layers give now: each
    /// layer's built-in base, plus the user profile's keys of that layer.
    pub fn snapshot(&self, name: &str) -> KeyProfile {
        let mut p = KeyProfile {
            name: name.to_string(),
            ..Default::default()
        };
        for layer in [Layer::Ide, Layer::Editor] {
            let active = self.active(layer);
            let base = self.base_of(&active, layer);
            match layer {
                Layer::Ide => p.ide_base = base,
                Layer::Editor => p.editor_base = base,
            }
            if let Some(c) = self.custom.iter().find(|c| c.name == active) {
                p.keys.extend(
                    c.keys
                        .iter()
                        .filter(|(k, _)| Layer::of(k) == layer)
                        .cloned(),
                );
            }
        }
        p
    }

    /// A name no profile has: `base`, `base 2`, ...
    pub fn unique_name(&self, base: &str) -> String {
        let taken = |n: &str| self.get(n).is_some();
        if !taken(base) {
            return base.to_string();
        }
        (2..)
            .map(|i| format!("{base} {i}"))
            .find(|n| !taken(n))
            .unwrap()
    }

    /// Adds `p` (named uniquely) and makes it both layers' profile; its
    /// name.
    pub fn add_and_use(&mut self, mut p: KeyProfile) -> String {
        p.builtin = false;
        p.name = self.unique_name(if p.name.trim().is_empty() {
            "Custom"
        } else {
            p.name.trim()
        });
        let name = p.name.clone();
        self.custom.push(p);
        self.ide = name.clone();
        self.editor = name.clone();
        name
    }

    /// Gives `command` the key `key` (`default`: the command's own).  A
    /// built-in profile is not changed: the first edit makes a user
    /// profile ("Custom") of what both layers give now, used from then on.
    /// Returns the profile changed.
    pub fn set_key(&mut self, command: &str, key: ShortCut, default: ShortCut) -> String {
        let layer = Layer::of(command);
        let mut name = self.active(layer);
        if self.get(&name).is_none_or(|p| p.builtin) {
            let p = self.snapshot("Custom");
            name = self.add_and_use(p);
        }
        // What the built-in base gives is not repeated.  The profile is found as `get` finds it (a
        // settings file may name it in another case).
        let Some(i) = self
            .custom
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(&name))
        else {
            return name;
        };
        let p = &self.custom[i];
        let base = builtin(p.base(layer))
            .and_then(|b| b.get(command))
            .map(|k| ShortCut::parse(k).unwrap_or_default())
            .unwrap_or(default);
        let p = &mut self.custom[i];
        let name = p.name.clone();
        if key == base {
            p.remove(command);
        } else {
            p.set(command, &key.to_string());
        }
        name
    }

    /// Renames user profile `old` (the layers using it follow).
    pub fn rename(&mut self, old: &str, new: &str) -> Result<(), String> {
        let new = new.trim();
        if new.is_empty() {
            return Err("A profile needs a name.".into());
        }
        if self
            .get(new)
            .is_some_and(|p| !p.name.eq_ignore_ascii_case(old))
        {
            return Err(format!("There is a profile named {new} already."));
        }
        let Some(p) = self
            .custom
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(old))
        else {
            return Err(format!(
                "{old} is built in: Save As makes a copy to rename."
            ));
        };
        let was = std::mem::replace(&mut p.name, new.to_string());
        for l in [&mut self.ide, &mut self.editor] {
            if l.eq_ignore_ascii_case(&was) {
                *l = new.to_string();
            }
        }
        Ok(())
    }

    /// Deletes user profile `name` (the layers using it go back to their
    /// base profile).
    pub fn delete(&mut self, name: &str) -> Result<(), String> {
        let Some(i) = self
            .custom
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(name))
        else {
            return Err(format!("{name} is built in and cannot be deleted."));
        };
        let p = self.custom.remove(i);
        if self.ide.eq_ignore_ascii_case(&p.name) {
            self.ide = p.ide_base.clone();
        }
        if self.editor.eq_ignore_ascii_case(&p.name) {
            self.editor = p.editor_base.clone();
        }
        Ok(())
    }

    /// Adds a profile read from a file's text (renamed when the name is
    /// taken); its name.  A file without bases is based on the defaults.
    pub fn import(&mut self, text: &str, fallback_name: &str) -> Result<String, String> {
        let mut p = KeyProfile::parse(text);
        if p.keys.is_empty() && p.ide_base.is_empty() {
            return Err("No keys in that file (one `Command = Key` per line).".into());
        }
        if p.name.trim().is_empty() {
            p.name = fallback_name.to_string();
        }
        for (layer, base) in [
            (Layer::Ide, &mut p.ide_base),
            (Layer::Editor, &mut p.editor_base),
        ] {
            *base = builtin(base).map_or_else(|| default_of(layer).to_string(), |b| b.name.clone());
        }
        p.builtin = false;
        p.errors.clear();
        p.name = self.unique_name(p.name.trim());
        let name = p.name.clone();
        self.custom.push(p);
        Ok(name)
    }

    /// The user's profiles in `dir` (`*.keys`), in name order.
    pub fn load_dir(dir: &Path) -> Vec<KeyProfile> {
        let mut out: Vec<KeyProfile> = Vec::new();
        let Ok(rd) = std::fs::read_dir(dir) else {
            return out;
        };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("keys"))
            })
            .collect();
        files.sort();
        for f in files {
            let Ok(text) = std::fs::read_to_string(&f) else {
                continue;
            };
            let mut p = KeyProfile::parse(&text);
            if p.name.trim().is_empty() {
                p.name = f
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
            }
            // A built-in profile's name is the built-in one's.
            if builtin(&p.name).is_some()
                || out.iter().any(|o| o.name.eq_ignore_ascii_case(&p.name))
            {
                continue;
            }
            for (layer, base) in [
                (Layer::Ide, &mut p.ide_base),
                (Layer::Editor, &mut p.editor_base),
            ] {
                if builtin(base).is_none() {
                    *base = default_of(layer).to_string();
                }
            }
            out.push(p);
        }
        out
    }

    /// Writes the user's profiles to `dir`, one file each, and removes the
    /// files of profiles that are gone.
    pub fn save_dir(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let wanted: Vec<String> = self.custom.iter().map(|p| file_name(&p.name)).collect();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.to_ascii_lowercase().ends_with(".keys")
                    && !wanted.iter().any(|w| w.eq_ignore_ascii_case(&n))
                {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        for p in &self.custom {
            let path = dir.join(file_name(&p.name));
            let text = p.to_text();
            if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
                std::fs::write(&path, text)?;
            }
        }
        Ok(())
    }
}

fn default_of(layer: Layer) -> &'static str {
    match layer {
        Layer::Ide => DEFAULT_IDE,
        Layer::Editor => DEFAULT_EDITOR,
    }
}

/// The keys used by more than one of `keys` (`(name, key)` of one layer):
/// the same key, or a key that is also the first stroke of a chord (the
/// chord would never run).  `(key, names)`.
pub fn conflicts(keys: &[(String, ShortCut)]) -> Vec<(ShortCut, Vec<String>)> {
    let mut out: Vec<(ShortCut, Vec<String>)> = Vec::new();
    for (name, sc) in keys.iter().filter(|(_, sc)| sc.key.is_some()) {
        match out.iter_mut().find(|(k, _)| k == sc) {
            Some((_, names)) => names.push(name.clone()),
            None => out.push((*sc, vec![name.clone()])),
        }
    }
    // A single key that begins someone's chord.
    for (name, sc) in keys.iter().filter(|(_, sc)| sc.is_chord()) {
        if let Some((_, names)) = out
            .iter_mut()
            .find(|(k, _)| !k.is_chord() && *k == sc.first())
        {
            names.push(name.clone());
        }
    }
    out.retain(|(_, names)| names.len() > 1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(s: &str) -> ShortCut {
        ShortCut::parse(s).unwrap()
    }

    #[test]
    fn the_builtin_profiles_parse_cleanly() {
        let names: Vec<&str> = builtin_profiles().iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Delphi",
                "Eclipse",
                "IntelliJ IDEA",
                "VS Code",
                "Visual Studio"
            ]
        );
        for p in builtin_profiles() {
            assert!(p.errors.is_empty(), "{}: {:?}", p.name, p.errors);
            assert!(!p.keys.is_empty(), "{}", p.name);
            let mut seen = std::collections::HashSet::new();
            for (c, _) in &p.keys {
                assert!(seen.insert(c), "{} names {c} twice", p.name);
            }
        }
    }

    #[test]
    fn a_profile_file_round_trips() {
        let mut p = KeyProfile {
            name: "Mine".into(),
            ide_base: "Delphi".into(),
            editor_base: "VS Code".into(),
            ..Default::default()
        };
        p.set("RunApp", "");
        p.set("Editor.DeleteLine", "ctrl+shift+k");
        p.set("FormatDocument", "Ctrl+K Ctrl+D");
        let text = p.to_text();
        assert!(
            text.contains("[ide]\nRunApp =\n") && text.contains("Editor.DeleteLine = Ctrl+Shift+K"),
            "{text}"
        );
        let q = KeyProfile::parse(&text);
        assert_eq!(q, p);
        assert_eq!(
            KeyProfile::parse("Save = Ctrl+Nope\nnot a line")
                .errors
                .len(),
            2
        );
    }

    #[test]
    fn lookups_follow_the_layers_and_bases() {
        let mut ps = KeyProfiles::default();
        assert_eq!(ps.active(Layer::Ide), "Delphi");
        assert_eq!(ps.active(Layer::Editor), "Eclipse");
        assert_eq!(
            ps.key("Editor.DeleteLine", sc("Ctrl+Shift+K")),
            sc("Ctrl+D"),
            "Eclipse's"
        );
        assert_eq!(ps.key("Save", sc("Ctrl+S")), sc("Ctrl+S"));
        // The first edit makes a user profile of both layers.
        let name = ps.set_key("Editor.DeleteLine", sc("Ctrl+E"), sc("Ctrl+Shift+K"));
        assert_eq!(name, "Custom");
        assert_eq!((ps.ide.as_str(), ps.editor.as_str()), ("Custom", "Custom"));
        let c = ps.get("Custom").unwrap();
        assert_eq!(
            (c.ide_base.as_str(), c.editor_base.as_str()),
            ("Delphi", "Eclipse")
        );
        assert_eq!(ps.key("Editor.DeleteLine", ShortCut::none()), sc("Ctrl+E"));
        assert_eq!(
            ps.key("Editor.DuplicateLineDown", ShortCut::none()),
            sc("Ctrl+Alt+Down"),
            "the rest from the base"
        );
        // Back to the base's key: nothing is kept.
        ps.set_key("Editor.DeleteLine", sc("Ctrl+D"), ShortCut::none());
        assert!(ps.get("Custom").unwrap().keys.is_empty());
        ps.rename("Custom", "Mine").unwrap();
        assert_eq!(ps.ide, "Mine");
        assert!(ps.rename("Eclipse", "X").is_err());
        assert!(ps.rename("Mine", "Eclipse").is_err());
        ps.delete("Mine").unwrap();
        assert_eq!(
            (ps.active(Layer::Ide), ps.active(Layer::Editor)),
            ("Delphi".to_string(), "Eclipse".to_string())
        );
        assert!(ps.delete("Delphi").is_err());
    }

    #[test]
    fn imports_get_unique_names_and_known_bases() {
        let mut ps = KeyProfiles::default();
        let a = ps
            .import("@name = Eclipse\n@base = Nope\nSave = F2\n", "x")
            .unwrap();
        assert_eq!(a, "Eclipse 2");
        assert_eq!(ps.get(&a).unwrap().ide_base, "Delphi");
        assert!(ps.import("# nothing\n", "x").is_err());
        let b = ps.import("Save = F3\n", "From File").unwrap();
        assert_eq!(b, "From File");
    }

    #[test]
    fn conflicts_include_chord_prefixes() {
        let keys = vec![
            ("A".to_string(), sc("Ctrl+K")),
            ("B".to_string(), sc("Ctrl+K Ctrl+C")),
            ("C".to_string(), sc("F5")),
            ("D".to_string(), sc("F5")),
            ("E".to_string(), sc("Ctrl+M Ctrl+O")),
        ];
        let c = conflicts(&keys);
        assert_eq!(c.len(), 2);
        assert!(
            c.iter()
                .any(|(k, n)| *k == sc("Ctrl+K") && n == &["A", "B"])
        );
        assert!(c.iter().any(|(k, n)| *k == sc("F5") && n == &["C", "D"]));
    }

    #[test]
    fn profiles_save_and_load_from_a_folder() {
        let dir = std::env::temp_dir().join(format!("rs_keys_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ps = KeyProfiles::default();
        ps.set_key("Save", sc("F2"), sc("Ctrl+S"));
        ps.save_dir(&dir).unwrap();
        assert!(dir.join("Custom.keys").exists());
        let loaded = KeyProfiles::load_dir(&dir);
        assert_eq!(loaded, ps.custom);
        ps.delete("Custom").unwrap();
        ps.save_dir(&dir).unwrap();
        assert!(!dir.join("Custom.keys").exists());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(file_name("a/b: c?"), "a_b_ c_.keys");
    }
}
