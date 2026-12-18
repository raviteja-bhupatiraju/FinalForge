//! Editor ergonomics as a feature: the View menu's display toggles (word
//! wrap, whitespace, minimap, sticky scroll, bracket pair colors, code
//! lens, zoom), the Edit menu's multi-cursor and folding commands, format
//! on save (per language, through the language server's formatting), the
//! user's snippets (`snippets/<language>.json` beside the settings and in
//! the project's `.forge/snippets`, VS Code's format) and rust-analyzer's
//! code lens (Run, references, implementations) above items.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::*;
use ccl::extra::{CompletionEntry, CompletionEntryKind, TextPos};
use ccl::stdctrls::{CheckBox, ComboBox};

const SET_WRAP: &str = "editor.word_wrap";
const SET_WHITESPACE: &str = "editor.whitespace";
const SET_STICKY: &str = "editor.sticky_scroll";
/// Bracket pair colors (3 colors from the theme), off by default.
const SET_BRACKETS: &str = "editor.bracket_colors";
/// `"boundary"`: whitespace marks only in the indentation and at the line ends (the View toggle means all).
const SET_WS_MODE: &str = "editor.whitespace_mode";
/// The first diagnostic's message dimmed after its line, off by default.
const SET_ERROR_LENS: &str = "editor.error_lens";
/// What Tools > Options > Editor > Reset editor appearance clears (the defaults apply again).
pub const APPEARANCE_KEYS: &[&str] = &[
    SET_WHITESPACE,
    SET_WS_MODE,
    SET_BRACKETS,
    SET_ERROR_LENS,
    SET_LIGATURES,
    SET_LINE_HEIGHT,
    SET_ZOOM,
];
const SET_LENS: &str = "editor.code_lens";
/// `true`: pasted text is formatted by the language server.
const SET_FORMAT_PASTE: &str = "editor.format_on_paste";
/// On by default; the language server must list trigger characters for it to do anything.
const SET_FORMAT_TYPE: &str = "editor.format_on_type";
/// A faint tint of the caret's line while the language server still computes the completions.
const SET_PENDING_TINT: &str = "editor.completion_pending_tint";
/// Inlay hints by kind and semantic colors (all on by default; the master switch is Tools > Inlay Type Hints).
const SET_INLAY_TYPES: &str = "editor.inlay_types";
const SET_INLAY_PARAMS: &str = "editor.inlay_params";
const SET_SEMANTIC: &str = "editor.semantic";
/// `false` turns the quick-fix light bulb off.
const SET_BULB: &str = "editor.light_bulb";
const SET_ZOOM: &str = "editor.zoom";
/// Programming ligatures (`->`, `!=`) of the editor font, off by default (shaped on GTK/Pango only).
const SET_LIGATURES: &str = "editor.ligatures";
/// A row's height in percent of the font's; empty: from the density (Compact 120 (the old 20 px rows at 10 pt, so no density is lost), Comfortable 145).
const SET_LINE_HEIGHT: &str = "editor.line_height";
const LINE_HEIGHTS: [i32; 7] = [115, 120, 125, 135, 145, 155, 170];
/// `editor.rulers`: the columns of the ruler lines, comma separated.
const SET_RULERS: &str = "editor.rulers";
/// `editor.format_on_save.<language id>`.
const SET_FORMAT: &str = "editor.format_on_save";

/// The decorations layer of code lens.
const LENS_LAYER: &str = "lens";

// The editor's view switches have a submenu: View has more items than
// letters for their access keys.
const VIEW: &str = "&View/&Editor";
const EDIT: &str = "&Edit";
// The Edit menu has more items than letters for their access keys: the
// selection commands share a submenu.
const SELECTION: &str = "&Edit/Text Selection";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("Editor.WordWrap", "&Word Wrap")
        .menu(VIEW)
        .group(110)
        .key("Alt+Z")
        .check(),
    CommandSpec::new("Editor.Whitespace", "Render &Whitespace")
        .menu(VIEW)
        .group(110)
        .check(),
    CommandSpec::new("Editor.Minimap", "&Minimap")
        .menu(VIEW)
        .group(110)
        .check(),
    CommandSpec::new("Editor.StickyScroll", "Stic&ky Scroll")
        .menu(VIEW)
        .group(110)
        .check(),
    CommandSpec::new("Editor.BracketColors", "&Bracket Pair Colors")
        .menu(VIEW)
        .group(110)
        .check(),
    CommandSpec::new("Editor.CodeLens", "Code &Lens")
        .menu(VIEW)
        .group(110)
        .check(),
    CommandSpec::new("Editor.Rulers", "&Rulers...")
        .menu(VIEW)
        .group(112),
    CommandSpec::new("Editor.ZoomIn", "Zoom &In")
        .menu(VIEW)
        .group(111)
        .key("Ctrl+=")
        .extra_keys(&["Shift+Ctrl+="]),
    CommandSpec::new("Editor.ZoomOut", "Zoom &Out")
        .menu(VIEW)
        .group(111)
        .key("Ctrl+-"),
    CommandSpec::new("Editor.ZoomReset", "&Reset Zoom")
        .menu(VIEW)
        .group(111)
        .key("Ctrl+0"),
    CommandSpec::new("Editor.FormatOnSave", "Format on Sa&ve")
        .menu(EDIT)
        .group(110)
        .check(),
    CommandSpec::new("Editor.FormatOnPaste", "Format on Pa&ste")
        .menu(VIEW)
        .group(120)
        .check(),
    CommandSpec::new("Editor.FormatOnType", "Format on T&ype")
        .menu(VIEW)
        .group(120)
        .check(),
    CommandSpec::new("Editor.InlayTypes", "Inlay &Hints: Types")
        .menu(VIEW)
        .group(121)
        .check(),
    CommandSpec::new("Editor.InlayParams", "Inlay Hints: &Parameters")
        .menu(VIEW)
        .group(121)
        .check(),
    CommandSpec::new("Editor.SemanticColors", "S&emantic Colors")
        .menu(VIEW)
        .group(121)
        .check(),
    CommandSpec::new("Editor.LightBulb", "Quick Fix Light &Bulb")
        .menu(VIEW)
        .group(120)
        .check(),
    CommandSpec::new("Editor.FormatSelection", "Format Se&lection")
        .menu(SELECTION)
        .group(110)
        .key("Ctrl+K Ctrl+F"),
    CommandSpec::new("Editor.ExpandSelection", "E&xpand Selection")
        .menu(SELECTION)
        .group(111)
        .key("Shift+Alt+Right"),
    CommandSpec::new("Editor.ShrinkSelection", "Shrin&k Selection")
        .menu(SELECTION)
        .group(111)
        .key("Shift+Alt+Left"),
    CommandSpec::new("Editor.NextOccurrence", "Add Next &Occurrence")
        .menu("&Edit/&Multiple Cursors")
        .group(10)
        .key("Ctrl+D"),
    CommandSpec::new("Editor.AllOccurrences", "Select All Occu&rrences")
        .menu("&Edit/&Multiple Cursors")
        .group(10)
        .key("Shift+Ctrl+L"),
    CommandSpec::new("Editor.CursorAbove", "Add Cursor &Above")
        .menu("&Edit/&Multiple Cursors")
        .group(20)
        .key("Ctrl+Alt+Up"),
    CommandSpec::new("Editor.CursorBelow", "Add Cursor &Below")
        .menu("&Edit/&Multiple Cursors")
        .group(20)
        .key("Ctrl+Alt+Down"),
    CommandSpec::new("Editor.CursorsLineEnds", "Add Cursors to &Line Ends")
        .menu("&Edit/&Multiple Cursors")
        .group(20)
        .key("Shift+Alt+I"),
    CommandSpec::new("Editor.ColumnHelp", "&Column Selection: Shift+Alt+Drag")
        .menu("&Edit/&Multiple Cursors")
        .group(30),
    CommandSpec::new("Editor.Fold", "&Fold")
        .menu("&Edit/F&olding")
        .group(10)
        .key("Shift+Ctrl+["),
    CommandSpec::new("Editor.Unfold", "&Unfold")
        .menu("&Edit/F&olding")
        .group(10)
        .key("Shift+Ctrl+]"),
    CommandSpec::new("Editor.FoldAll", "Fold &All")
        .menu("&Edit/F&olding")
        .group(20),
    CommandSpec::new("Editor.UnfoldAll", "Unfold A&ll")
        .menu("&Edit/F&olding")
        .group(20),
    CommandSpec::new("Editor.GoToBracket", "Go to &Bracket")
        .menu("&Edit/F&olding")
        .group(30)
        .key("Shift+Ctrl+\\"),
    CommandSpec::new("Editor.InsertSnippet", "Insert Sn&ippet...")
        .menu(EDIT)
        .group(111)
        .key("Ctrl+J")
        .context("Insert Sn&ippet..."),
    CommandSpec::new("Editor.EditSnippets", "User &Snippets...")
        .menu("&Tools")
        .group(FEATURE_GROUP),
    // The editor's own actions, for the palette and the key profiles (the
    // keys are VS Code's; the editor runs them itself, see keymap.rs).
    CommandSpec::new("Editor.DeleteLine", "Editor: Delete Line").key("Shift+Ctrl+K"),
    CommandSpec::new("Editor.DuplicateLineDown", "Editor: Duplicate Line Down")
        .key("Shift+Alt+Down"),
    CommandSpec::new("Editor.DuplicateSelection", "Duplicate Selection or Line")
        .menu(SELECTION)
        .group(111),
    CommandSpec::new("Editor.DuplicateLineUp", "Editor: Duplicate Line Up").key("Shift+Alt+Up"),
    CommandSpec::new("Editor.MoveLineUp", "Editor: Move Line Up").key("Alt+Up"),
    CommandSpec::new("Editor.MoveLineDown", "Editor: Move Line Down").key("Alt+Down"),
    CommandSpec::new("Editor.ToggleComment", "Editor: Toggle Line Comment").key("Ctrl+/"),
    CommandSpec::new("Editor.ToggleBlockComment", "Editor: Toggle Block Comment")
        .key("Shift+Alt+A"),
    CommandSpec::new("Editor.Indent", "Editor: Indent Lines").key("Ctrl+]"),
    CommandSpec::new("Editor.Outdent", "Editor: Outdent Lines").key("Ctrl+["),
    CommandSpec::new("Editor.InsertLineBelow", "Editor: Insert Line Below").key("Ctrl+Enter"),
    CommandSpec::new("Editor.InsertLineAbove", "Editor: Insert Line Above").key("Shift+Ctrl+Enter"),
    CommandSpec::new("Editor.SelectLine", "Editor: Select Line").key("Ctrl+L"),
    CommandSpec::new("Editor.UpperCase", "Editor: To Upper Case"),
    CommandSpec::new("Editor.LowerCase", "Editor: To Lower Case"),
    CommandSpec::new("Editor.SurroundWith", "Surround &With...")
        .menu(SELECTION)
        .group(112),
    CommandSpec::new("Editor.SortLinesAscending", "&Sort Lines Ascending")
        .menu("&Edit/Sort and &Join")
        .group(10),
    CommandSpec::new("Editor.SortLinesDescending", "Sort Lines &Descending")
        .menu("&Edit/Sort and &Join")
        .group(10),
    CommandSpec::new("Editor.DeleteDuplicateLines", "Delete D&uplicate Lines")
        .menu("&Edit/Sort and &Join")
        .group(10),
    CommandSpec::new("Editor.ReverseLines", "&Reverse Lines")
        .menu("&Edit/Sort and &Join")
        .group(10),
    CommandSpec::new("Editor.JoinLines", "&Join Lines")
        .menu("&Edit/Sort and &Join")
        .group(20),
    CommandSpec::new("Editor.TransposeCharacters", "&Transpose Characters")
        .menu("&Edit/Sort and &Join")
        .group(20),
    CommandSpec::new("Editor.TrimTrailingWhitespace", "Trim Trailing &Whitespace")
        .menu("&Edit/Sort and &Join")
        .group(30),
    CommandSpec::new("Editor.DeleteAllLeft", "Delete All &Left")
        .menu("&Edit/Sort and &Join")
        .group(40),
    CommandSpec::new("Editor.DeleteAllRight", "Delete All Ri&ght")
        .menu("&Edit/Sort and &Join")
        .group(40),
    CommandSpec::new("Editor.TitleCase", "&Title Case")
        .menu("&Edit/Transform Ca&se")
        .group(10),
    CommandSpec::new("Editor.SnakeCase", "&Snake Case")
        .menu("&Edit/Transform Ca&se")
        .group(10),
    CommandSpec::new("Editor.KebabCase", "&Kebab Case")
        .menu("&Edit/Transform Ca&se")
        .group(10),
    CommandSpec::new("Editor.CamelCase", "&Camel Case")
        .menu("&Edit/Transform Ca&se")
        .group(10),
    CommandSpec::new("Editor.PascalCase", "&Pascal Case")
        .menu("&Edit/Transform Ca&se")
        .group(10),
    CommandSpec::new("Editor.CursorUndo", "Cursor U&ndo")
        .menu("&Edit/&Multiple Cursors")
        .group(40),
    CommandSpec::new("Editor.CursorRedo", "Cursor Re&do")
        .menu("&Edit/&Multiple Cursors")
        .group(40),
    CommandSpec::new(
        "Editor.MoveLastSelection",
        "Mo&ve Last Selection to Next Match",
    )
    .menu("&Edit/&Multiple Cursors")
    .group(40),
    CommandSpec::new("Editor.SelectToBracket", "Select to Bracke&t")
        .menu("&Edit/F&olding")
        .group(30),
    CommandSpec::new("Editor.ToggleFold", "Editor: Toggle Fold"),
    CommandSpec::new("Editor.FoldRecursively", "Editor: Fold Recursively"),
    CommandSpec::new("Editor.UnfoldRecursively", "Editor: Unfold Recursively"),
    CommandSpec::new("Editor.FoldLevel1", "Editor: Fold Level 1"),
    CommandSpec::new("Editor.FoldLevel2", "Editor: Fold Level 2"),
    CommandSpec::new("Editor.FoldLevel3", "Editor: Fold Level 3"),
    CommandSpec::new("Editor.FoldLevel4", "Editor: Fold Level 4"),
    CommandSpec::new("Editor.FoldLevel5", "Editor: Fold Level 5"),
    CommandSpec::new("Editor.FoldLevel6", "Editor: Fold Level 6"),
    CommandSpec::new("Editor.FoldLevel7", "Editor: Fold Level 7"),
    CommandSpec::new("Editor.FoldAllRegions", "Editor: Fold All Regions"),
    CommandSpec::new("Editor.FoldAllComments", "Editor: Fold All Comments"),
    CommandSpec::new("Editor.FoldOther", "Editor: Fold All Other Regions"),
    CommandSpec::new("Editor.TriggerCompletion", "Editor: Trigger Completion").key("Ctrl+Space"),
    CommandSpec::new("Editor.ParameterHints", "Editor: Parameter Hints").key("Shift+Ctrl+Space"),
];

/// What a code lens part does.
#[derive(Clone, Debug, PartialEq)]
pub enum LensAction {
    /// `cargo <args> -- <exe args>` in a terminal.
    Run {
        label: String,
        cargo_args: Vec<String>,
        exe_args: Vec<String>,
        dir: Option<PathBuf>,
    },
    /// The references (or implementations) of the item at `pos`.
    References {
        path: PathBuf,
        pos: TextPos,
        implementations: bool,
    },
    /// OCaml's type lens above a top-level value: clicking adds `val name : type` to the `.mli`.
    Custom {
        path: PathBuf,
        line: usize,
        title: String,
    },
}

/// A code lens request in flight.
struct LensRequest {
    path: PathBuf,
    version: u64,
    id: crate::designer::ide::FeatureRequest,
    /// Lenses resolved so far (line, title, action) and resolves waiting.
    done: Vec<(usize, String, Option<LensAction>)>,
    resolving: Vec<(crate::designer::ide::FeatureRequest, usize)>,
    since: Instant,
}

#[derive(Default)]
pub struct EditorFeature {
    /// Each file's lenses: the text version they are for, when they came
    /// and how many there were.
    lens_versions: HashMap<PathBuf, (u64, Instant, usize)>,
    lens_request: Option<LensRequest>,
    /// The actions behind each file's lens tags (tag `i + 1`).
    lens_actions: HashMap<PathBuf, Vec<LensAction>>,
    last_lens_check: Option<Instant>,
}

impl EditorFeature {
    fn flag(ide: &Ide, key: &str, default: bool) -> bool {
        ide.feature_setting(key).map_or(default, |v| v == "true")
    }

    fn set_flag(ide: &mut Ide, app: &mut App, key: &str, on: bool) {
        ide.set_feature_setting(app, key, if on { "true" } else { "false" });
    }

    /// The row height in percent: the user's, else the density's (Compact 1.20, Comfortable 1.45; see `SET_LINE_HEIGHT`).
    fn line_height_pct(ide: &Ide) -> i32 {
        ide.feature_setting(SET_LINE_HEIGHT)
            .and_then(|v| v.parse().ok())
            .filter(|p| (100..=300).contains(p))
            .unwrap_or_else(|| {
                match ide
                    .feature_setting("appearance.density")
                    .and_then(ccl::styles::tokens::Density::parse)
                {
                    Some(ccl::styles::tokens::Density::Comfortable) => 145,
                    _ => 120,
                }
            })
    }

    fn zoom(ide: &Ide) -> i32 {
        ide.feature_setting(SET_ZOOM)
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    /// The display options on one editor.
    fn apply_to(ide: &Ide, app: &mut App, e: Handle<CodeEdit>) {
        let ed = &mut app[e];
        ed.set_word_wrap(Self::flag(ide, SET_WRAP, false));
        let all = Self::flag(ide, SET_WHITESPACE, false);
        let boundary = !all
            && ide
                .feature_setting(SET_WS_MODE)
                .is_some_and(|m| m == "boundary");
        ed.set_show_whitespace(all || boundary);
        ed.set_whitespace_boundary(boundary);
        ed.set_error_lens(Self::flag(ide, SET_ERROR_LENS, false));
        ed.set_sticky_scroll(Self::flag(ide, SET_STICKY, true));
        ed.set_bracket_pair_colors(Self::flag(ide, SET_BRACKETS, false));
        ed.set_zoom(Self::zoom(ide));
        ed.set_ligatures(Self::flag(ide, SET_LIGATURES, false));
        ed.set_completion_pending_tint(Self::flag(ide, SET_PENDING_TINT, true));
        ed.set_line_height_pct(Self::line_height_pct(ide));
        ed.set_rulers(
            ide.feature_setting(SET_RULERS)
                .unwrap_or_default()
                .split([',', ' '])
                .filter_map(|c| c.trim().parse().ok())
                .collect(),
        );
        // A file whose .editorconfig sets max_line_length keeps its ruler.
        ide.ec_reapply_ruler(app, e.id());
    }

    fn apply_all(&mut self, ide: &mut Ide, app: &mut App) {
        let editors: Vec<Handle<CodeEdit>> = ide.docs.iter().map(|d| d.editor).collect();
        for e in editors {
            Self::apply_to(ide, app, e);
        }
        self.update_checks(ide, app);
    }

    fn update_checks(&mut self, ide: &mut Ide, app: &mut App) {
        for (id, on) in [
            ("Editor.WordWrap", Self::flag(ide, SET_WRAP, false)),
            ("Editor.Whitespace", Self::flag(ide, SET_WHITESPACE, false)),
            ("Editor.Minimap", ide.settings.editor.minimap),
            ("Editor.StickyScroll", Self::flag(ide, SET_STICKY, true)),
            ("Editor.BracketColors", Self::flag(ide, SET_BRACKETS, false)),
            ("Editor.CodeLens", Self::flag(ide, SET_LENS, true)),
            (
                "Editor.FormatOnPaste",
                Self::flag(ide, SET_FORMAT_PASTE, false),
            ),
            (
                "Editor.FormatOnType",
                Self::flag(ide, SET_FORMAT_TYPE, true),
            ),
            ("Editor.InlayTypes", Self::flag(ide, SET_INLAY_TYPES, true)),
            (
                "Editor.InlayParams",
                Self::flag(ide, SET_INLAY_PARAMS, true),
            ),
            ("Editor.SemanticColors", Self::flag(ide, SET_SEMANTIC, true)),
            ("Editor.LightBulb", Self::flag(ide, SET_BULB, true)),
        ] {
            ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(id)), on);
        }
        let fmt = ide
            .active_path(app)
            .is_some_and(|p| format_on_save_enabled(ide, &p));
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand("Editor.FormatOnSave")), fmt);
    }

    fn toggle(&mut self, ide: &mut Ide, app: &mut App, key: &str, default: bool, what: &str) {
        let on = !Self::flag(ide, key, default);
        Self::set_flag(ide, app, key, on);
        self.apply_all(ide, app);
        ide.set_status(app, format!("{what} {}.", if on { "on" } else { "off" }));
    }

    fn set_zoom(&mut self, ide: &mut Ide, app: &mut App, z: i32) {
        let z = z.clamp(-8, 32);
        ide.set_feature_setting(
            app,
            SET_ZOOM,
            if z == 0 { String::new() } else { z.to_string() },
        );
        self.apply_all(ide, app);
        let size = ide.settings.editor.font_size + z;
        ide.set_status(
            app,
            format!("Editor zoom: {size} pt (Ctrl+0 resets; Ctrl+wheel zooms too)."),
        );
    }

    /// A newly opened editor: the options, Ctrl+wheel zoom for all, the
    /// user's snippets.
    fn editor_opened(&mut self, ide: &mut Ide, app: &mut App, path: &Path, e: Handle<CodeEdit>) {
        Self::apply_to(ide, app, e);
        let me = ide.component_id();
        app[e].on_zoom.set(move |app, sender, z: &mut i32| {
            let (sid, z) = (sender.base().id(), *z);
            app.defer_until_back(sid, move |app| {
                features::with_feature::<EditorFeature, _>(app, me, |f, ide, app| {
                    f.set_zoom(ide, app, z)
                });
            });
        });
        let snippets = load_snippets(ide, path);
        app[e].set_user_snippets(snippets);
    }

    fn with_active(ide: &Ide, app: &mut App, f: impl FnOnce(&mut CodeEdit)) -> bool {
        match ide.active_editor(app) {
            Some(e) => {
                f(&mut app[e]);
                app.set_focus(e.id());
                true
            }
            None => false,
        }
    }

    // ---- snippets ----------------------------------------------------------------------

    fn edit_snippets(&mut self, ide: &mut Ide, app: &mut App) {
        let lang = ide
            .active_path(app)
            .map_or_else(|| "rust".to_string(), |p| snippet_language(&p));
        let Some(dir) = user_snippet_dir(ide) else {
            ide.set_status(app, "There is no settings folder for snippets.");
            return;
        };
        let file = dir.join(format!("{lang}.json"));
        if !file.exists() {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(&file, example_snippets(&lang));
        }
        ide.open_file(app, &file, None);
        ide.set_status(app, format!("Your {lang} snippets: the prefix is what you type, then Ctrl+Space or Ctrl+J; $1, $2 are tab stops, $0 the end. Saved snippets apply to files opened afterwards."));
    }

    fn snippets_saved(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        if path.extension().is_none_or(|e| e != "json")
            || !path.parent().is_some_and(|d| d.ends_with("snippets"))
        {
            return;
        }
        let docs: Vec<(PathBuf, Handle<CodeEdit>)> = ide
            .docs
            .iter()
            .map(|d| (d.path.clone(), d.editor))
            .collect();
        for (p, e) in docs {
            let s = load_snippets(ide, &p);
            app[e].set_user_snippets(s);
        }
        ide.set_status(app, "Snippets reloaded.");
    }

    // ---- code lens ---------------------------------------------------------------------

    fn lens_idle(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(r) = &mut self.lens_request {
            // The list of lenses.
            if r.resolving.is_empty()
                && r.done.is_empty()
                && r.since.elapsed() < Duration::from_secs(30)
            {
                if let Some(a) = ide.take_lsp_answer(&r.id) {
                    let path = r.path.clone();
                    let lenses: Vec<serde_json::Value> = a
                        .ok()
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default();
                    let mut resolving = Vec::new();
                    let mut done = Vec::new();
                    for (i, l) in lenses.into_iter().take(300).enumerate() {
                        if l.get("command").is_some_and(|c| !c.is_null()) {
                            let (line, title, act) = lens_part(ide, &path, &l);
                            done.push((line, title, act));
                        } else if let Some(id) = ide.lsp_request(app, &path, "codeLens/resolve", l)
                        {
                            resolving.push((id, i));
                        }
                    }
                    let r = self.lens_request.as_mut().unwrap();
                    r.done = done;
                    r.resolving = resolving;
                    if r.resolving.is_empty() {
                        self.finish_lens(ide, app);
                    }
                } else if !ide.lsp_request_pending(&r.id) {
                    self.lens_request = None;
                }
                return;
            }
            // The resolved ones.
            let path = r.path.clone();
            let mut k = 0;
            while k < self.lens_request.as_ref().unwrap().resolving.len() {
                let id = self.lens_request.as_ref().unwrap().resolving[k].0;
                match ide.take_lsp_answer(&id) {
                    Some(a) => {
                        let r = self.lens_request.as_mut().unwrap();
                        r.resolving.remove(k);
                        if let Ok(v) = a {
                            let part = lens_part(ide, &path, &v);
                            self.lens_request.as_mut().unwrap().done.push(part);
                        }
                    }
                    None if !ide.lsp_request_pending(&id) => {
                        self.lens_request.as_mut().unwrap().resolving.remove(k);
                    }
                    None => k += 1,
                }
            }
            let r = self.lens_request.as_ref().unwrap();
            if r.resolving.is_empty() || r.since.elapsed() > Duration::from_secs(20) {
                self.finish_lens(ide, app);
            }
            return;
        }
        // Ask for the active file's lenses when its text rested a moment.
        if self
            .last_lens_check
            .is_some_and(|t| t.elapsed() < Duration::from_millis(700))
        {
            return;
        }
        self.last_lens_check = Some(Instant::now());
        if !Self::flag(ide, SET_LENS, true) {
            return;
        }
        let Some(path) = ide.active_path(app) else {
            return;
        };
        let Some(e) = ide.editor_of(&path) else {
            return;
        };
        let version = app[e].version();
        // Again when the text changed, after a moment when there were none
        // (the server was still loading), and now and then (references
        // from other files change the counts).
        if let Some(&(v, at, n)) = self.lens_versions.get(&path) {
            let age = at.elapsed();
            if v == version
                && (n > 0 || age < Duration::from_secs(4))
                && age < Duration::from_secs(60)
            {
                return;
            }
        }
        if !ide
            .lsp_capabilities(&path)
            .is_some_and(|c| c.code_lens_provider.is_some())
        {
            return;
        }
        if let Some(id) = ide.lsp_request(
            app,
            &path,
            "textDocument/codeLens",
            serde_json::json!({ "textDocument": "$doc" }),
        ) {
            self.lens_versions
                .insert(path.clone(), (version, Instant::now(), 0));
            self.lens_request = Some(LensRequest {
                path,
                version,
                id,
                done: Vec::new(),
                resolving: Vec::new(),
                since: Instant::now(),
            });
        }
    }

    /// Puts the lenses gathered above their lines.
    fn finish_lens(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(r) = self.lens_request.take() else {
            return;
        };
        let Some(e) = ide.editor_of(&r.path) else {
            return;
        };
        if app[e].version() != r.version {
            // Typed meanwhile: ask again later.
            self.lens_versions.remove(&r.path);
            return;
        }
        // The file's old lenses (and their tags) are replaced.
        let actions = self.lens_actions.entry(r.path.clone()).or_default();
        actions.clear();
        let mut parts: Vec<(usize, String, u64)> = Vec::new();
        for (line, title, act) in r.done {
            if title.is_empty() {
                continue;
            }
            let tag = match act {
                Some(a) => {
                    actions.push(a);
                    actions.len() as u64
                }
                None => 0,
            };
            parts.push((line, title, tag));
        }
        if let Some(v) = self.lens_versions.get_mut(&r.path) {
            *v = (r.version, Instant::now(), parts.len());
        }
        parts.sort_by_key(|p| p.0);
        let mut d = Decorations::default();
        let mut i = 0;
        while i < parts.len() {
            let line = parts[i].0;
            let mut row: Vec<(String, u64)> = Vec::new();
            while i < parts.len() && parts[i].0 == line {
                row.push((parts[i].1.clone(), parts[i].2));
                i += 1;
            }
            d.virtual_lines.push(VirtualLine::from_parts(line, &row));
        }
        // Lens rows appearing above the view do not move the text shown.
        let top = app[e].top_line();
        ide.set_decorations(app, &r.path, LENS_LAYER, d);
        if top > 0 {
            app[e].scroll_to_line(top);
        }
    }

    fn lens_clicked(&mut self, ide: &mut Ide, app: &mut App, path: &Path, tag: u64) {
        let Some(act) = tag
            .checked_sub(1)
            .and_then(|i| self.lens_actions.get(path)?.get(i as usize))
            .cloned()
        else {
            return;
        };
        match act {
            LensAction::Run {
                label,
                cargo_args,
                exe_args,
                dir,
            } => {
                let mut args = cargo_args;
                if !exe_args.is_empty() {
                    args.push("--".into());
                    args.extend(exe_args);
                }
                let dir = dir.or_else(|| ide.project_root.clone());
                let ran = ide
                    .with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
                        t.run_cargo(ide, app, &label, args, dir)
                    });
                if ran.is_none() {
                    ide.set_status(app, "The terminal is busy; try again.");
                }
            }
            LensAction::References {
                path,
                pos,
                implementations,
            } => {
                ide.open_file(app, &path, Some(pos));
                ide.execute(
                    app,
                    if implementations {
                        IdeCommand::GotoImplementation
                    } else {
                        IdeCommand::FindReferences
                    },
                );
            }
            LensAction::Custom { path, line, title } => {
                ide.feature_event(
                    app,
                    &IdeEvent::LensClicked {
                        path: &path,
                        line,
                        title: &title,
                    },
                );
            }
        }
    }

    fn clear_lens(&mut self, ide: &mut Ide, app: &mut App) {
        ide.clear_decoration_layer(app, LENS_LAYER);
        self.lens_versions.clear();
        self.lens_actions.clear();
        self.lens_request = None;
    }
}

/// One lens: its line, its title and what clicking it does.
pub fn lens_part(
    ide: &mut Ide,
    path: &Path,
    v: &serde_json::Value,
) -> (usize, String, Option<LensAction>) {
    let line = v
        .pointer("/range/start/line")
        .and_then(|l| l.as_u64())
        .unwrap_or(0) as usize;
    let Some(cmd) = v.get("command").filter(|c| !c.is_null()) else {
        return (line, String::new(), None);
    };
    let title = cmd
        .get("title")
        .and_then(|t| t.as_str())
        .unwrap_or_default()
        .trim()
        .to_string();
    let name = cmd
        .get("command")
        .and_then(|t| t.as_str())
        .unwrap_or_default();
    let args = cmd
        .get("arguments")
        .and_then(|a| a.as_array())
        .cloned()
        .unwrap_or_default();
    match name {
        "rust-analyzer.runSingle" | "rust-analyzer.debugSingle" => {
            let Some(r) = args.first() else {
                return (line, String::new(), None);
            };
            let cargo: Vec<String> = r
                .pointer("/args/cargoArgs")
                .and_then(|a| a.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            // Tests have the Test Explorer's lens.
            if name == "rust-analyzer.debugSingle" || cargo.first().is_some_and(|c| c == "test") {
                return (line, String::new(), None);
            }
            let exe: Vec<String> = r
                .pointer("/args/executableArgs")
                .and_then(|a| a.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let dir = r
                .pointer("/args/cwd")
                .or_else(|| r.pointer("/args/workspaceRoot"))
                .and_then(|d| d.as_str())
                .map(PathBuf::from);
            let label = r
                .get("label")
                .and_then(|l| l.as_str())
                .unwrap_or("run")
                .to_string();
            (
                line,
                "\u{25B6} Run".into(),
                Some(LensAction::Run {
                    label,
                    cargo_args: cargo,
                    exe_args: exe,
                    dir,
                }),
            )
        }
        "rust-analyzer.showReferences" | "craw.showReferences" => {
            let pos = args
                .get(1)
                .and_then(|p| serde_json::from_value::<lsp_types::Position>(p.clone()).ok());
            let at = pos
                .and_then(|p| ide.lsp_text_range(path, &lsp_types::Range::new(p, p)))
                .map_or(TextPos::new(line, 0), |r| r.start);
            let implementations = title.contains("implementation");
            (
                line,
                title,
                Some(LensAction::References {
                    path: path.to_path_buf(),
                    pos: at,
                    implementations,
                }),
            )
        }
        // ocamllsp's lenses carry the type as their title and no command: clicking writes it into the interface.
        "" if !title.is_empty()
            && crate::lang::for_path(path).is_some_and(|l| l.lens_is_action(path, &title)) =>
        {
            (
                line,
                title.clone(),
                Some(LensAction::Custom {
                    path: path.to_path_buf(),
                    line,
                    title,
                }),
            )
        }
        _ => (line, title, None),
    }
}

/// Whether files like `path` are formatted when saved.
pub fn format_on_save_enabled(ide: &Ide, path: &Path) -> bool {
    let lang = snippet_language(path);
    // A workspace may decide for a root (`editor.formatOnSave`).
    if let Some(on) = ide
        .root_setting(path, "editor.formatOnSave")
        .and_then(|v| v.as_bool())
    {
        return on;
    }
    // Go is formatted on save unless turned off (gofmt is part of the language's culture).
    match ide.feature_setting(&format!("{SET_FORMAT}.{lang}")) {
        Some(v) => v == "true",
        None => lang == "go",
    }
}

/// The snippet (and format-on-save) key of `path`'s language: the IDE's
/// language id (`rust`, `zig`, `nim`, `python`) or the highlighter's name.
pub fn snippet_language(path: &Path) -> String {
    if let Some(l) = crate::lang::for_path(path) {
        return l.id().to_string();
    }
    ccl::extra::CodeLanguage::from_path(path)
        .name()
        .to_ascii_lowercase()
        .replace(' ', "")
}

/// `snippets/` beside the settings file.
pub fn user_snippet_dir(ide: &Ide) -> Option<PathBuf> {
    ide.settings_file
        .clone()
        .or_else(default_settings_file)
        .and_then(|f| f.parent().map(|d| d.join("snippets")))
}

/// The snippets for `path`: the user's (`<language>.json`, `global.json`)
/// and the project's (`.forge/snippets`).
pub fn load_snippets(ide: &Ide, path: &Path) -> Vec<CompletionEntry> {
    let lang = snippet_language(path);
    let mut dirs: Vec<PathBuf> = user_snippet_dir(ide).into_iter().collect();
    if let Some(root) = &ide.project_root {
        dirs.push(root.join(".forge").join("snippets"));
    }
    let mut out = Vec::new();
    for d in dirs {
        for name in [format!("{lang}.json"), "global.json".to_string()] {
            if let Ok(text) = std::fs::read_to_string(d.join(&name)) {
                out.extend(parse_snippets(&text));
            }
        }
    }
    if let Some(l) = crate::lang::by_id(&lang).filter(|l| !l.snippets().is_empty()) {
        out.extend(parse_snippets(l.snippets()));
    }
    for (i, e) in out.iter_mut().enumerate() {
        // Far from the language server's item indexes.
        e.tag = usize::MAX - i;
        e.insert_text = resolve_snippet_variables(&e.insert_text, path, &|f| {
            ccl::datetime::format(f, ccl::datetime::DateTime::now())
        });
    }
    out
}

/// VS Code's snippet variables that name the file or the time (`$TM_FILENAME`, `${CURRENT_YEAR}`,
/// `${TM_FILENAME_BASE:fallback}`) replaced by their values; tab stops, escaped dollars and the
/// variables that need the editor's state stay as they are. `now` formats the current time
/// (`yyyy`, `mm`...).
pub fn resolve_snippet_variables(body: &str, path: &Path, now: &dyn Fn(&str) -> String) -> String {
    let value = |name: &str| -> Option<String> {
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        Some(match name {
            "TM_FILENAME" => file,
            "TM_FILENAME_BASE" => path
                .file_stem()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            "TM_DIRECTORY" => path
                .parent()
                .map(|d| d.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default(),
            "TM_FILEPATH" => path.to_string_lossy().replace('\\', "/"),
            "CURRENT_YEAR" => now("yyyy"),
            "CURRENT_YEAR_SHORT" => now("yy"),
            "CURRENT_MONTH" => now("mm"),
            "CURRENT_DATE" => now("dd"),
            "CURRENT_HOUR" => now("hh"),
            "CURRENT_MINUTE" => now("nn"),
            "CURRENT_SECOND" => now("ss"),
            _ => return None,
        })
    };
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && chars.get(i + 1) == Some(&'$') {
            out.push_str("\\$");
            i += 2;
            continue;
        }
        if c != '$' {
            out.push(c);
            i += 1;
            continue;
        }
        let braced = chars.get(i + 1) == Some(&'{');
        let start = i + 1 + usize::from(braced);
        let mut end = start;
        while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
            end += 1;
        }
        let name: String = chars[start..end].iter().collect();
        // `${NAME}` ends here; `${NAME:fallback}` has a fallback up to the matching brace.
        let mut after = end;
        if braced {
            if chars.get(after) == Some(&':') {
                let mut depth = 1;
                after += 1;
                while after < chars.len() {
                    match chars[after] {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    after += 1;
                }
            }
            after += usize::from(chars.get(after) == Some(&'}'));
        }
        match value(&name).filter(|_| !name.is_empty() && !name.chars().all(|c| c.is_ascii_digit()))
        {
            Some(v) => {
                out.push_str(&v);
                i = after;
            }
            None => {
                out.push('$');
                i += 1;
            }
        }
    }
    out
}

/// VS Code snippet JSON (`{"Name": {"prefix": .., "body": .., "description": ..}}`,
/// `//` comment lines allowed) as completion entries.
pub fn parse_snippets(text: &str) -> Vec<CompletionEntry> {
    let clean: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(&clean)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, v) in map {
        let body = match v.get("body") {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => continue,
        };
        let prefixes: Vec<String> = match v.get("prefix") {
            Some(serde_json::Value::String(s)) => vec![s.clone()],
            Some(serde_json::Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect(),
            _ => vec![name.clone()],
        };
        let description = v
            .get("description")
            .and_then(|d| d.as_str())
            .map(str::to_string);
        for p in prefixes {
            let mut e = CompletionEntry::new(p, CompletionEntryKind::Snippet);
            e.insert_text = body.replace('\t', "    ");
            e.is_snippet = true;
            e.detail = Some(description.clone().unwrap_or_else(|| name.clone()));
            e.documentation = Some(format!(
                "```\n{}\n```",
                ccl::extra::parse_snippet(&body).text
            ));
            e.sort_text = Some(format!("~{}", e.label));
            out.push(e);
        }
    }
    out
}

/// A first snippets file for `lang`, with an example.
pub fn example_snippets(lang: &str) -> String {
    let example = match lang {
        "rust" => r##"  "Test function": {
    "prefix": "tfn",
    "body": ["#[test]", "fn ${1:name}() {", "    $0", "}"],
    "description": "A #[test] function"
  },
  "Print debug": {
    "prefix": "pd",
    "body": "println!(\"{:?}\", ${1:value});$0",
    "description": "println! with {:?}"
  }"##
        .to_string(),
        "zig" => r#"  "Test": {
    "prefix": "ztest",
    "body": ["test \"${1:name}\" {", "    $0", "}"],
    "description": "A Zig test block"
  }"#
        .to_string(),
        "go" => r#"  "Error check": {
    "prefix": "iferr",
    "body": ["if err != nil {", "\treturn ${1:nil, }fmt.Errorf(\"${2:doing it}: %w\", err)", "}"],
    "description": "Return the error wrapped"
  },
  "Table test": {
    "prefix": "ttest",
    "body": ["func Test${1:Name}(t *testing.T) {", "\ttests := []struct {", "\t\tname string", "\t\tin   ${2:int}", "\t\twant ${3:int}", "\t}{", "\t\t{\"${4:case}\", ${5:0}, ${6:0}},", "\t}", "\tfor _, tt := range tests {", "\t\tt.Run(tt.name, func(t *testing.T) {", "\t\t\t$0", "\t\t})", "\t}", "}"],
    "description": "A table-driven test with subtests"
  },
  "Goroutine with WaitGroup": {
    "prefix": "gowg",
    "body": ["var wg sync.WaitGroup", "for i := 0; i < ${1:n}; i++ {", "\twg.Add(1)", "\tgo func() {", "\t\tdefer wg.Done()", "\t\t$0", "\t}()", "}", "wg.Wait()"],
    "description": "Start goroutines and wait for them"
  }"#
        .to_string(),
        "nim" => r#"  "Proc": {
    "prefix": "nproc",
    "body": ["proc ${1:name}(${2}): ${3:void} =", "  $0"],
    "description": "A Nim proc"
  }"#
        .to_string(),
        _ => r#"  "Example": {
    "prefix": "todo",
    "body": "TODO(${1:who}): $0",
    "description": "A to-do note"
  }"#
        .to_string(),
    };
    format!(
        "// Your {lang} snippets (VS Code's format). The prefix is what you type before Ctrl+Space\n// or Ctrl+J; $1, $2... are the tab stops, ${{1:text}} has a default, $0 is where the caret ends.\n{{\n{example}\n}}\n"
    )
}

/// How long format on save waits for a server that is still loading its project.
const FORMAT_LOAD_WAIT: Duration = Duration::from_millis(300);

/// After a wait that failed, saves go on unformatted without waiting for this long.
const FORMAT_LOAD_PAUSE: Duration = Duration::from_secs(5);

impl Ide {
    /// Format on save: the file's language server formats it before it is
    /// written (waiting up to 1.5 s for its answer), when the option is on for its
    /// language.  Called by `save_doc` (through `before_save`).
    pub fn format_before_save(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        if !format_on_save_enabled(self, &path) {
            return;
        }
        if !self
            .lsp_capabilities(&path)
            .is_some_and(|c| c.document_formatting_provider.is_some())
        {
            return;
        }
        // A server still loading the project (rust-analyzer) serves a request from a state
        // that lacks the latest `didChange`: its edits would be for older text.  Format only
        // once it has loaded; not within the wait: save as it is.
        let skip_wait = self
            .format_wait_failed_until
            .is_some_and(|t| Instant::now() < t);
        if skip_wait || !self.lsp_wait_loaded(app, &path, FORMAT_LOAD_WAIT) {
            if !skip_wait {
                self.format_wait_failed_until = Some(Instant::now() + FORMAT_LOAD_PAUSE);
            }
            self.set_status(
                app,
                "Format on save: the language server is still loading; saved unformatted.",
            );
            return;
        }
        let editor = self.docs[i].editor;
        let tab = app[editor].tab_width();
        let params = serde_json::json!({
            "textDocument": "$doc",
            "options": { "tabSize": tab, "insertSpaces": true, "trimTrailingWhitespace": true, "insertFinalNewline": true },
        });
        // The text the server will format: it is sent first (also an edit not yet reported to the
        // IDE), and the answer is applied only while the buffer still holds exactly this text.
        let before = app[editor].text();
        let version = app[editor].version();
        let Some(id) = self.lsp_request(app, &path, "textDocument/formatting", params) else {
            return;
        };
        match self.lsp_wait_answer(app, &path, &id, Duration::from_millis(1500)) {
            Some(Ok(v)) => {
                if app[editor].version() != version || app[editor].text() != before {
                    self.set_status(
                        app,
                        "Format on save: the text changed while the server formatted it; saved unformatted.",
                    );
                    return;
                }
                let edits: Vec<lsp_types::TextEdit> =
                    serde_json::from_value::<Option<Vec<lsp_types::TextEdit>>>(v)
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                if !edits.is_empty() && !self.apply_lsp_edits(app, &path, &edits) {
                    self.set_status(
                        app,
                        "Format on save: the edits did not apply; saved as it was.",
                    );
                }
            }
            Some(Err(e)) => self.set_status(app, format!("Format on save: {e}")),
            None => self.set_status(
                app,
                "Format on save: the language server did not answer in time; saved unformatted.",
            ),
        }
    }
}

impl IdeFeature for EditorFeature {
    fn id(&self) -> &'static str {
        "editor"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(EditorOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.update_checks(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        let none = |ide: &mut Ide, app: &mut App| ide.set_status(app, "Open a code file first.");
        match cmd {
            "Editor.WordWrap" => self.toggle(ide, app, SET_WRAP, false, "Word wrap"),
            "Editor.Whitespace" => self.toggle(ide, app, SET_WHITESPACE, false, "Whitespace rendering"),
            "Editor.StickyScroll" => self.toggle(ide, app, SET_STICKY, true, "Sticky scroll"),
            "Editor.BracketColors" => self.toggle(ide, app, SET_BRACKETS, false, "Bracket pair colors"),
            "Editor.FormatOnPaste" => self.toggle(ide, app, SET_FORMAT_PASTE, false, "Format on paste"),
            "Editor.SurroundWith" => {
                const PAIRS: [(&str, &str, &str); 9] = [
                    ("( )  parentheses", "(", ")"),
                    ("[ ]  brackets", "[", "]"),
                    ("{ }  braces", "{", "}"),
                    ("< >  angle brackets", "<", ">"),
                    ("\" \"  double quotes", "\"", "\""),
                    ("' '  single quotes", "'", "'"),
                    ("` `  backticks", "`", "`"),
                    ("/* */  block comment", "/* ", " */"),
                    ("<tag> </tag>  an element...", "", ""),
                ];
                let Some(e) = ide.active_editor(app) else { return none(ide, app) };
                if app[e].selected_text().is_empty() {
                    return ide.set_status(app, "Select the text to surround first.");
                }
                let items: Vec<String> = PAIRS.iter().map(|p| p.0.to_string()).collect();
                let Some(k) = crate::designer::ide::quick_pick_dialog(app, "Surround With", "Type to filter", items, false) else { return };
                let (open, close) = if PAIRS[k].1.is_empty() {
                    let Some(tag) = crate::designer::ide::input_dialog(app, "Surround With", "Element name (with attributes if you like, e.g. div class=\"box\"):", "div") else { return };
                    let tag = tag.trim().to_string();
                    let name = tag.split_whitespace().next().unwrap_or("").to_string();
                    if name.is_empty() {
                        return;
                    }
                    (format!("<{tag}>"), format!("</{name}>"))
                } else {
                    (PAIRS[k].1.to_string(), PAIRS[k].2.to_string())
                };
                app.with_taken_as::<CodeEdit, _>(e, |app, ed| {
                    ed.surround_selections(app, &open, &close);
                });
                app.set_focus(e.id());
            }
            "Editor.FormatOnType" => self.toggle(ide, app, SET_FORMAT_TYPE, true, "Format on type"),
            "Editor.InlayTypes" | "Editor.InlayParams" | "Editor.SemanticColors" => {
                let (key, what) = match cmd {
                    "Editor.InlayTypes" => (SET_INLAY_TYPES, "Inlay type hints"),
                    "Editor.InlayParams" => (SET_INLAY_PARAMS, "Inlay parameter hints"),
                    _ => (SET_SEMANTIC, "Semantic colors"),
                };
                self.toggle(ide, app, key, true, what);
                // The server is asked again for what is shown on the screen.
                ide.refresh_all_decorations();
            }
            "Editor.LightBulb" => {
                self.toggle(ide, app, SET_BULB, true, "The quick-fix light bulb");
                if !Self::flag(ide, SET_BULB, true) {
                    ide.hide_light_bulb(app);
                }
            }
            "Editor.CodeLens" => {
                self.toggle(ide, app, SET_LENS, true, "Code lens");
                if !Self::flag(ide, SET_LENS, true) {
                    self.clear_lens(ide, app);
                }
            }
            "Editor.Minimap" => {
                ide.settings.editor.minimap = !ide.settings.editor.minimap;
                ide.save_settings(app);
                ide.apply_editor_options(app);
                self.update_checks(ide, app);
            }
            "Editor.ZoomIn" => self.set_zoom(ide, app, Self::zoom(ide) + 1),
            "Editor.ZoomOut" => self.set_zoom(ide, app, Self::zoom(ide) - 1),
            "Editor.ZoomReset" => self.set_zoom(ide, app, 0),
            "Editor.Rulers" => {
                let now = ide.feature_setting(SET_RULERS).unwrap_or_default().to_string();
                if let Some(v) = crate::designer::ide::input_dialog(app, "Rulers", "Columns of the vertical ruler lines (for example 80, 100, 120; empty for none):", &now) {
                    let cleaned: Vec<String> = v.split([',', ' ']).filter_map(|c| c.trim().parse::<usize>().ok()).filter(|c| *c > 0).map(|c| c.to_string()).collect();
                    ide.set_feature_setting(app, SET_RULERS, cleaned.join(","));
                    self.apply_all(ide, app);
                    ide.set_status(app, if cleaned.is_empty() { "No rulers.".to_string() } else { format!("Rulers at column {}.", cleaned.join(", ")) });
                }
            }
            "Editor.FormatSelection" => ide.format_selection(app),
            "Editor.ExpandSelection" => ide.expand_selection(app, false),
            "Editor.ShrinkSelection" => ide.expand_selection(app, true),
            "Editor.FormatOnSave" => {
                let Some(path) = ide.active_path(app) else { return none(ide, app) };
                let lang = snippet_language(&path);
                let on = !format_on_save_enabled(ide, &path);
                ide.set_feature_setting(app, &format!("{SET_FORMAT}.{lang}"), if on { "true" } else { "" });
                self.update_checks(ide, app);
                let server = ide.lsp_capabilities(&path).is_some_and(|c| c.document_formatting_provider.is_some());
                let note = if on && !server { " (no running language server formats these files yet)" } else { "" };
                ide.set_status(app, format!("Format on save for {lang} files {}{note}.", if on { "on" } else { "off" }));
            }
            "Editor.NextOccurrence" => {
                if !Self::with_active(ide, app, |e| e.add_next_occurrence()) {
                    none(ide, app);
                }
            }
            "Editor.AllOccurrences" => {
                if !Self::with_active(ide, app, |e| e.select_all_occurrences()) {
                    none(ide, app);
                }
            }
            "Editor.CursorAbove" | "Editor.CursorBelow" => {
                let up = cmd == "Editor.CursorAbove";
                if !Self::with_active(ide, app, |e| e.add_cursor_vertically(up)) {
                    none(ide, app);
                }
            }
            "Editor.CursorsLineEnds" => {
                if !Self::with_active(ide, app, |e| e.add_cursors_to_line_ends()) {
                    none(ide, app);
                }
            }
            "Editor.ColumnHelp" => ide.set_status(app, "Column selection: hold Shift+Alt and drag with the mouse; Alt+Click adds a cursor, Ctrl+Alt+Up/Down add cursors above and below."),
            "Editor.Fold" | "Editor.Unfold" => {
                let fold = cmd == "Editor.Fold";
                if !Self::with_active(ide, app, |e| {
                    let l = e.caret().line;
                    if fold {
                        e.fold(l);
                    } else {
                        e.unfold(l);
                    }
                }) {
                    none(ide, app);
                }
            }
            "Editor.FoldAll" => {
                if !Self::with_active(ide, app, |e| e.fold_all()) {
                    none(ide, app);
                }
            }
            "Editor.UnfoldAll" => {
                if !Self::with_active(ide, app, |e| e.unfold_all()) {
                    none(ide, app);
                }
            }
            "Editor.GoToBracket" => {
                if !Self::with_active(ide, app, |e| e.jump_to_bracket()) {
                    none(ide, app);
                }
            }
            "Editor.InsertSnippet" => {
                let Some(e) = ide.active_editor(app) else { return none(ide, app) };
                if !app[e].show_user_snippets() {
                    let lang = ide.active_path(app).map_or_else(|| "this language".into(), |p| snippet_language(&p));
                    ide.set_status(app, format!("No snippets for {lang} yet: Tools > User Snippets adds some."));
                }
                app.set_focus(e.id());
            }
            "Editor.EditSnippets" => self.edit_snippets(ide, app),
            // The editor's own actions (their keys reach the editor
            // directly; the palette comes here).
            other => {
                let Some(action) = crate::keys::editor_action(other) else { return };
                let action = ccl::extra::EditorAction::from_name(action);
                if !Self::with_active(ide, app, |_| ()) {
                    return none(ide, app);
                }
                let e = ide.active_editor(app).unwrap();
                app.with_taken_as::<CodeEdit, _>(e.id(), |app, ed| ed.run_action(app, &action));
            }
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if Self::flag(ide, SET_LENS, true) || self.lens_request.is_some() {
            self.lens_idle(ide, app);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::FileOpened { path, editor } => self.editor_opened(ide, app, path, *editor),
            IdeEvent::ActiveFileChanged(_) => {
                self.update_checks(ide, app);
                self.last_lens_check = None;
            }
            IdeEvent::FileSaved(path) => self.snippets_saved(ide, app, path),
            IdeEvent::FileClosed(path) => {
                self.lens_versions.remove(*path);
            }
            IdeEvent::VirtualLineClicked {
                path, layer, tag, ..
            } if *layer == LENS_LAYER => self.lens_clicked(ide, app, path, *tag),
            IdeEvent::GutterClicked {
                area: GutterArea::Glyph,
                button: MouseButton::Left,
                marks,
                ..
            } if marks
                .iter()
                .any(|(l, _)| l.as_str() == super::super::lsp::BULB_LAYER) =>
            {
                ide.quick_fix(app)
            }
            IdeEvent::SettingsChanged => self.apply_all(ide, app),
            IdeEvent::ProjectOpened(_)
            | IdeEvent::ActiveRootChanged(_)
            | IdeEvent::ProjectClosed(_) => self.clear_lens(ide, app),
            _ => {}
        }
    }
}

/// Tools > Options > Editor Display: the toggles, and format on save per
/// language.
#[derive(Default)]
struct EditorOptions {
    checks: Vec<(String, Handle<CheckBox>)>,
    line_height: Option<Handle<ComboBox>>,
    whitespace: Option<Handle<ComboBox>>,
}

impl OptionsPage for EditorOptions {
    fn caption(&self) -> &str {
        "Editor Display"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        let get = |k: &str, d: bool| values.get(k).map_or(d, |v| v == "true");
        page.group(app, "Display");
        page.columns(2);
        for (key, caption, d) in [
            (SET_WRAP, "Word wrap (Alt+Z)", false),
            (SET_STICKY, "Sticky scroll", true),
            (SET_BRACKETS, "Bracket pair colors", false),
            (
                SET_ERROR_LENS,
                "Error lens (dimmed message after the line)",
                false,
            ),
            (SET_LENS, "Code lens (rust-analyzer)", true),
            (
                SET_FORMAT_TYPE,
                "Format on type (the language server's trigger characters)",
                true,
            ),
            (SET_FORMAT_PASTE, "Format pasted text", false),
            (
                SET_PENDING_TINT,
                "Tint the caret's line while completions load",
                true,
            ),
        ] {
            let c = page.check(app, caption, get(key, d));
            self.checks.push((key.to_string(), c));
        }
        let mut items = vec!["From the density".to_string()];
        items.extend(
            LINE_HEIGHTS
                .iter()
                .map(|p| format!("{:.2}", f64::from(*p) / 100.0)),
        );
        let at = values
            .get(SET_LINE_HEIGHT)
            .and_then(|v| v.parse::<i32>().ok())
            .and_then(|p| LINE_HEIGHTS.iter().position(|l| *l == p))
            .map_or(0, |i| i + 1);
        page.gap(2);
        page.note(app, "Sticky scroll keeps the enclosing functions and blocks at the top; code lens shows Run, references and implementations above items.");
        page.group(app, "Text rendering");
        page.columns(1);
        let lig = page.check(
            app,
            "Font ligatures (Linux only; needs a ligature font)",
            values.get(SET_LIGATURES) == Some("true"),
        );
        self.checks.push((SET_LIGATURES.to_string(), lig));
        let ws = if values.get(SET_WHITESPACE) == Some("true") {
            2
        } else if values.get(SET_WS_MODE) == Some("boundary") {
            1
        } else {
            0
        };
        self.whitespace = Some(page.combo(
            app,
            "Render whitespace:",
            vec![
                "None".into(),
                "Boundary (indentation and line ends)".into(),
                "All".into(),
            ],
            ws,
            Width::Fixed(200),
        ));
        self.line_height =
            Some(page.combo(app, "Line height:", items, at as i32, Width::Fixed(200)));
        page.columns(2);
        page.group(app, "Format on save");
        page.text(
            app,
            "With the language server's formatter (rustfmt, zig fmt, nimpretty...):",
        );
        page.columns(4);
        for lang in crate::lang::all() {
            let key = format!("{SET_FORMAT}.{}", lang.id());
            let on = values.get(&key) == Some("true");
            let c = page.check(app, lang.name(), on);
            self.checks.push((key, c));
        }
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.line_height {
            let v = usize::try_from(app[c].item_index())
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| LINE_HEIGHTS.get(i))
                .map_or(String::new(), |p| p.to_string());
            values.set(SET_LINE_HEIGHT, v);
        }
        if let Some(c) = self.whitespace {
            let m = app[c].item_index();
            values.set(SET_WHITESPACE, if m == 2 { "true" } else { "false" });
            values.set(SET_WS_MODE, if m == 1 { "boundary" } else { "" });
        }
        for (key, c) in &self.checks {
            let on = app[*c].checked();
            if key.starts_with(SET_FORMAT) {
                values.set(key, if on { "true" } else { "" });
            } else {
                values.set(key, if on { "true" } else { "false" });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vs_code_snippets_parse() {
        let text = r##"// comment
        {
          "Test": { "prefix": ["tfn", "test"], "body": ["#[test]", "fn ${1:name}() {", "\t$0", "}"], "description": "A test" },
          "One": { "prefix": "pd", "body": "println!(\"{:?}\", $1);" }
        }"##;
        let s = parse_snippets(text);
        assert_eq!(s.len(), 3);
        let t = s.iter().find(|e| e.label == "tfn").unwrap();
        assert!(t.is_snippet && t.insert_text.contains("fn ${1:name}() {\n    $0\n}"));
        assert_eq!(t.detail.as_deref(), Some("A test"));
        assert!(
            s.iter()
                .any(|e| e.label == "pd" && e.detail.as_deref() == Some("One"))
        );
        assert!(parse_snippets("not json").is_empty());
    }

    #[test]
    fn file_and_time_variables_in_snippets_are_replaced() {
        let now = |f: &str| match f {
            "yyyy" => "2026".to_string(),
            "mm" => "10".to_string(),
            other => other.to_string(),
        };
        let path = Path::new("/work/app/src/main.rs");
        let r = |b: &str| resolve_snippet_variables(b, path, &now);
        assert_eq!(
            r("// $TM_FILENAME ($TM_FILENAME_BASE) ${CURRENT_YEAR}-${CURRENT_MONTH}"),
            "// main.rs (main) 2026-10"
        );
        assert_eq!(r("${TM_DIRECTORY}"), "/work/app/src");
        // Tab stops, placeholders, escaped dollars and variables that need the editor stay.
        assert_eq!(
            r("fn ${1:name}() { $0 } \\$TM_FILENAME $UNKNOWN ${2|a,b|}"),
            "fn ${1:name}() { $0 } \\$TM_FILENAME $UNKNOWN ${2|a,b|}"
        );
        assert_eq!(r("${TM_FILENAME:fallback}"), "main.rs");
    }

    #[test]
    fn example_snippets_are_valid() {
        for l in ["rust", "zig", "nim", "go", "toml"] {
            assert!(!parse_snippets(&example_snippets(l)).is_empty(), "{l}");
        }
    }
}
