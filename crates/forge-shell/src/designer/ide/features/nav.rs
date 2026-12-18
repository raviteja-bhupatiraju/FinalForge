//! Code navigation: the Outline window, the breadcrumbs bar over each
//! code editor, the References window (Find All References as a tree
//! grouped by file, with line previews), Go to Definition, Peek Definition
//! (the definition's code in virtual lines under the caret line) and Go to
//! Type Definition / Declaration.
//!
//! All of it comes from the language server (`documentSymbol`,
//! `references`, `definition`, `typeDefinition`, `declaration`), so it
//! works for Rust, Nim and Zig when their server offers it; without one
//! the panes say why.  The pure logic is `crate::nav`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use lsp_types as lt;

use super::*;
use crate::designer::workspace;
use crate::nav::{self as navl, SymbolNode};
use ccl::comctrls::NodeId;
use ccl::extra::TextPos;
use ccl::stdctrls::Label;

pub const OUTLINE: &str = "outline";

/// The Outline's pictures: a symbol kind (the last, `symbol`, is any other) and its Lucide icon.
const OUTLINE_ICONS: [(&str, &str); 14] = [
    ("fn", "square-function|#D6609A"),
    ("method", "square-function|#9B6BDF"),
    ("struct", "box|#4A8FE7"),
    ("enum", "list|#E8912D"),
    ("variant", "tag|#E8912D"),
    ("trait", "puzzle|#3FA66B"),
    ("impl", "hammer|#4A9FD8"),
    ("mod", "package|#E0B000"),
    ("const", "lock|#D9A21B"),
    ("field", "circle-small|#4A8FE7"),
    ("type", "type|#3FA66B"),
    ("macro", "wand-sparkles|#D6609A"),
    ("let", "variable"),
    ("symbol", "circle-small"),
];

/// The image of symbol kind `kind` in the Outline's list.
fn outline_image(kind: &str) -> i32 {
    let at = |k: &str| OUTLINE_ICONS.iter().position(|(n, _)| *n == k);
    at(kind).or_else(|| at("symbol")).map_or(-1, |i| i as i32)
}
pub const REFERENCES: &str = "references";

pub const GOTO_DEFINITION: &str = "Nav.GotoDefinition";
pub const PEEK: &str = "Nav.PeekDefinition";
pub const TYPE_DEF: &str = "Nav.GotoTypeDefinition";
pub const DECLARATION: &str = "Nav.GotoDeclaration";
pub const SHOW_OUTLINE: &str = "Nav.ShowOutline";
pub const SHOW_REFERENCES: &str = "Nav.ShowReferences";
pub const BREADCRUMBS: &str = "Nav.ToggleBreadcrumbs";
pub const RECENT_LOCATIONS: &str = "Nav.RecentLocations";

/// The decorations layer of Peek Definition.
const PEEK_LAYER: &str = "peek";
/// At most this many lines of a definition are peeked.
const PEEK_LINES: usize = 18;
const BAR_HEIGHT: i32 = 22;

/// A breadcrumbs bar over one editor.
struct Bar {
    editor: ComponentId,
    panel: Handle<Panel>,
    labels: Vec<ComponentId>,
    /// What each label is.
    segs: Vec<Seg>,
    /// The texts shown (rebuilt only when they change).
    shown: Vec<String>,
}

#[derive(Clone, Debug)]
enum Seg {
    /// A folder (or the file) of the path: its menu lists that folder.
    Dir(PathBuf),
    /// A symbol: its menu lists its siblings (`path` into the symbol tree).
    Symbol(Vec<usize>),
    Separator,
}

#[derive(Default)]
pub struct NavFeature {
    /// Each file's symbols and the editor version they are of.
    symbols: HashMap<PathBuf, (u64, Vec<SymbolNode>)>,
    /// A `documentSymbol` request in flight.
    inflight: Option<(PathBuf, Instant)>,
    last_request: Option<Instant>,
    /// Files whose server answered without symbols support.
    unsupported: Vec<PathBuf>,
    outline_tree: Option<Handle<TreeView>>,
    outline_filter: Option<Handle<ccl::searchbox::SearchBox>>,
    outline_note: Option<Handle<Label>>,
    /// What the Outline shows: the file, its symbols' version, the filter.
    outline_for: Option<(PathBuf, u64, String)>,
    /// The Outline's nodes: their path in the shown tree and position.
    outline_nodes: Vec<(Vec<usize>, NodeId, TextPos)>,
    /// The tree the Outline shows (filtered).
    outline_shown: Vec<SymbolNode>,
    last_caret: Option<(PathBuf, TextPos, u64)>,
    /// The editor the breadcrumbs and the outline last followed (a file's two tabs have two).
    last_editor: Option<ComponentId>,
    bars: Vec<Bar>,
    breadcrumbs_off: bool,
    refs_tree: Option<Handle<TreeView>>,
    refs_title: Option<Handle<Label>>,
    refs_targets: Vec<(PathBuf, TextPos)>,
    /// Peek Definition shown: the file, the caret line it hangs under,
    /// and where the peeked code starts.
    peek: Option<(PathBuf, usize, PathBuf, TextPos)>,
}

impl IdeFeature for NavFeature {
    fn id(&self) -> &'static str {
        "nav"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            // The Search menu has more items than letters for their access
            // keys: the newer commands share a submenu.
            CommandSpec::new(RECENT_LOCATIONS, "Recent &Locations...")
                .menu("&Search/More Search Tools")
                .group(2)
                .key("Ctrl+Shift+E"),
            CommandSpec::new(GOTO_DEFINITION, "Go to &Definition")
                .menu("&Search")
                .group(2),
            CommandSpec::new(PEEK, "&Peek Definition")
                .menu("&Search")
                .group(2)
                .key("Shift+Alt+F12")
                .context("&Peek Definition"),
            CommandSpec::new(TYPE_DEF, "Go to &Type Definition")
                .menu("&Search")
                .group(2)
                .context("Go to &Type Definition"),
            CommandSpec::new(DECLARATION, "Go to D&eclaration")
                .menu("&Search")
                .group(2),
            CommandSpec::new(SHOW_OUTLINE, "&Outline")
                .menu("&View/Tool &Windows")
                .group(10)
                .key("Shift+Alt+O"),
            CommandSpec::new(SHOW_REFERENCES, "&References")
                .menu("&View/Tool &Windows")
                .group(10),
            CommandSpec::new(BREADCRUMBS, "&Breadcrumbs")
                .menu("&View")
                .group(FEATURE_GROUP)
                .check(),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![
            PageSpec {
                id: OUTLINE,
                caption: "Outline",
                place: PagePlace::Left,
            },
            PageSpec {
                id: REFERENCES,
                caption: "References",
                place: PagePlace::Bottom,
            },
        ]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        if let Some(sheet) = ide.page(OUTLINE) {
            let filter =
                crate::designer::filterbox::filter_box(app, me, sheet.id(), "Filter symbols");
            app[filter].set_align(Align::Top);
            app[filter].on_change.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<NavFeature, _>(app, me, |f, ide, app| {
                        f.refresh_outline(ide, app, true)
                    });
                });
            });
            let note = app.create_control::<Label>(Some(me), sheet.id());
            app[note].set_align(Align::Bottom);
            app[note].set_caption("");
            app[note].ctl.set_visible(false);
            let tree = app.create_control::<TreeView>(Some(me), sheet.id());
            app[tree].set_align(Align::Client);
            app[tree].set_read_only(true);
            app[tree].set_border_style(BorderStyle::None);
            let images = app.create::<ccl::imglist::ImageList>(Some(me));
            for (kind, icon) in OUTLINE_ICONS {
                let i = app[images].add_icon_name(icon);
                app[images]
                    .set_cell_glyph(i, ccl::comctrls::cell_icons::glyph(kind).unwrap_or('\0'));
            }
            app[tree].images = Some(images.id());
            app[tree].on_change.set(move |app, sender, a| {
                let Some(n) = a.node else { return };
                let data = sender
                    .downcast_ref::<TreeView>()
                    .and_then(|t| t.items().get(n))
                    .map(|n| n.data);
                let sid = sender.base().id();
                if let Some(d) = data {
                    app.defer_until_back(sid, move |app| {
                        with_feature::<NavFeature, _>(app, me, |f, ide, app| {
                            f.outline_go(ide, app, d as usize)
                        });
                    });
                }
            });
            self.outline_tree = Some(tree);
            self.outline_filter = Some(filter);
            self.outline_note = Some(note);
            self.show_outline_note(app, "Open a code file to see its symbols.");
        }
        if let Some(sheet) = ide.page(REFERENCES) {
            let title = app.create_control::<Label>(Some(me), sheet.id());
            app[title].set_align(Align::Top);
            app[title].set_caption("  Find All References (Shift+F12) on a symbol lists its uses here, by file. Double-click (or Enter) opens one.");
            let tree = app.create_control::<TreeView>(Some(me), sheet.id());
            app[tree].set_align(Align::Client);
            app[tree].set_read_only(true);
            app[tree].set_border_style(BorderStyle::None);
            let open = move |app: &mut App, sid: ComponentId| {
                let data = app
                    .get::<TreeView>(sid)
                    .and_then(|t| t.selected().and_then(|n| t.items().get(n)).map(|n| n.data));
                if let Some(d) = data {
                    app.defer_until_back(sid, move |app| {
                        with_feature::<NavFeature, _>(app, me, |f, ide, app| {
                            f.open_reference(ide, app, d as usize)
                        });
                    });
                }
            };
            app[tree]
                .on_dbl_click
                .set(move |app, sender, _| open(app, sender.base().id()));
            app[tree].on_key_down.set(move |app, sender, a| {
                if a.key == Some(VirtualKey::RETURN) {
                    a.key = None;
                    open(app, sender.base().id());
                }
            });
            self.refs_tree = Some(tree);
            self.refs_title = Some(title);
        }
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(BREADCRUMBS)), true);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            RECENT_LOCATIONS => ide.show_recent_locations(app),
            GOTO_DEFINITION => match ide.active_editor(app) {
                // A code tab's F12 (Toggle Form/Unit) goes to the definition.
                Some(e) if app[e].word_range_at(app[e].caret()).is_some() => {
                    ide.execute(app, IdeCommand::OpenCode)
                }
                Some(_) => ide.set_status(app, "Go to Definition: put the caret on a name."),
                None => ide.set_status(app, "Go to Definition works in a code tab."),
            },
            PEEK => self.peek_definition(ide, app),
            TYPE_DEF | DECLARATION => self.goto_other(ide, app, cmd == TYPE_DEF),
            SHOW_OUTLINE => {
                ide.show_page(app, OUTLINE);
                self.outline_for = None;
                self.refresh_outline(ide, app, false);
                if let Some(t) = self.outline_tree {
                    app.set_focus(t.id());
                }
            }
            SHOW_REFERENCES => ide.show_page(app, REFERENCES),
            BREADCRUMBS => {
                self.breadcrumbs_off = !self.breadcrumbs_off;
                ide.set_feature_setting(
                    app,
                    "nav.breadcrumbs",
                    if self.breadcrumbs_off { "off" } else { "" },
                );
                ide.set_command_checked(
                    app,
                    IdeCommand::Ext(ExtCommand(BREADCRUMBS)),
                    !self.breadcrumbs_off,
                );
                for b in &self.bars {
                    if app.exists(b.panel.id()) {
                        app[b.panel].ctl.set_visible(!self.breadcrumbs_off);
                    }
                }
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(path) = ide.active_path(app) else {
            return;
        };
        // The tab in front: in a split editor it may be the file's second tab.
        let Some(editor) = ide.active_editor(app) else {
            return;
        };
        if self.last_editor != Some(editor.id()) {
            self.last_editor = Some(editor.id());
            self.last_caret = None;
        }
        let version = app[editor].version();
        // Symbols: asked again when the text changed and rested.
        if self
            .inflight
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(8))
        {
            self.inflight = None;
        }
        let stale = self.symbols.get(&path).is_none_or(|(v, _)| *v != version);
        let rested = self
            .last_request
            .is_none_or(|t| t.elapsed() > Duration::from_millis(600));
        if stale && rested && self.inflight.is_none() && !self.unsupported.contains(&path) {
            self.request_symbols(ide, app, &path, version);
        }
        // The caret: the Outline's selection, the breadcrumbs, the peek.
        let caret = app[editor].caret();
        let sym_version = self.symbols.get(&path).map_or(0, |(v, _)| *v);
        let now = (path.clone(), caret, sym_version);
        if self.last_caret.as_ref() != Some(&now) {
            let moved = self.peek.as_ref().is_some_and(|(pp, line, _, _)| {
                !workspace::same_path(pp, &path) || *line != caret.line
            });
            if moved {
                self.close_peek(ide, app);
            }
            self.last_caret = Some(now);
            self.refresh_outline(ide, app, false);
            self.refresh_bar(ide, app, &path, editor);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::FileOpened { editor, .. } => self.make_bar(ide, app, editor.id()),
            IdeEvent::FileClosed(p) => {
                self.symbols.remove(*p);
                self.bars.retain(|b| app.exists(b.editor));
            }
            IdeEvent::ActiveFileChanged(None) => {
                self.outline_for = None;
                if let Some(t) = self.outline_tree {
                    app[t].items_mut().clear();
                    app[t].set_top_index(0);
                }
                self.show_outline_note(app, "Open a code file to see its symbols.");
            }
            IdeEvent::VirtualLineClicked {
                path, layer, tag, ..
            } if *layer == PEEK_LAYER => {
                let target = self.peek.as_ref().map(|(_, _, p, at)| (p.clone(), *at));
                self.close_peek(ide, app);
                if let (Some((p, at)), true) = (target, *tag > 0) {
                    let pos = TextPos::new(at.line + (*tag as usize - 1), 0);
                    let from = ide.current_location(app);
                    ide.open_file(app, &p, Some(pos));
                    if let Some(f) = from {
                        ide.push_location(f);
                    }
                }
                let _ = path;
            }
            IdeEvent::ProjectClosed(_) => {
                self.symbols.clear();
                self.unsupported.clear();
            }
            IdeEvent::SettingsChanged => {
                self.breadcrumbs_off = ide.feature_setting("nav.breadcrumbs") == Some("off");
            }
            _ => {}
        }
    }
}

impl NavFeature {
    // ---- symbols ----------------------------------------------------------------------

    fn request_symbols(&mut self, ide: &mut Ide, app: &mut App, path: &Path, version: u64) {
        if !ide.lsp_offers(path, |c| {
            c.document_symbol_provider
                .as_ref()
                .is_some_and(|p| !matches!(p, lt::OneOf::Left(false)))
        }) {
            // No server (yet) for this file: asked again a little later.
            self.last_request = Some(Instant::now());
            return;
        }
        self.last_request = Some(Instant::now());
        self.inflight = Some((path.to_path_buf(), Instant::now()));
        let me = ide.component_id();
        let p = path.to_path_buf();
        let reply: lsp::LspReply = Box::new(move |ide: &mut Ide, app: &mut App, r| {
            let nodes = r
                .ok()
                .and_then(|v| {
                    crate::lsp::LspClient::parse::<lt::request::DocumentSymbolRequest>(v)
                        .ok()
                        .flatten()
                })
                .map(|resp| symbol_nodes(ide, &p, resp));
            let _ = me;
            ide.with_feature::<NavFeature, _>(app, |f, ide, app| {
                f.symbols_arrived(ide, app, p, version, nodes)
            });
        });
        if !ide.lsp_request_for(app, path, |c| c.document_symbols(path), reply) {
            self.inflight = None;
        }
    }

    fn symbols_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: PathBuf,
        version: u64,
        nodes: Option<Vec<SymbolNode>>,
    ) {
        self.inflight = None;
        let mut nodes = nodes.unwrap_or_default();
        // Rust: types macros declare (the server's file structure does not expand macros).
        if path.extension().is_some_and(|e| e == "rs")
            && let Some(editor) = ide.editor_of(&path)
        {
            navl::add_macro_types(&mut nodes, &path, &app[editor].text());
        }
        navl::sort_by_position(&mut nodes);
        self.symbols.insert(path.clone(), (version, nodes));
        self.last_caret = None;
        let _ = (ide, app);
    }

    /// The symbols known for `path`.
    pub(super) fn symbols_of(&self, path: &Path) -> Vec<SymbolNode> {
        self.symbols
            .iter()
            .find(|(p, _)| workspace::same_path(p, path))
            .map(|(_, (_, s))| s.clone())
            .unwrap_or_default()
    }

    // ---- outline ----------------------------------------------------------------------

    fn show_outline_note(&self, app: &mut App, text: &str) {
        if let Some(n) = self.outline_note {
            app[n].set_caption(format!("  {text}"));
            app[n].ctl.set_visible(!text.is_empty());
        }
    }

    /// Fills the Outline for the active file (when it changed) and selects
    /// the symbol at the caret.
    fn refresh_outline(&mut self, ide: &mut Ide, app: &mut App, filter_changed: bool) {
        let Some(tree) = self.outline_tree else {
            return;
        };
        let Some(path) = ide.active_path(app) else {
            return;
        };
        let filter = self
            .outline_filter
            .map(|f| app[f].text().to_string())
            .unwrap_or_default();
        let (version, nodes) = match self
            .symbols
            .iter()
            .find(|(p, _)| workspace::same_path(p, &path))
        {
            Some((_, (v, n))) => (*v, n.clone()),
            None => (u64::MAX, Vec::new()),
        };
        let key = (path.clone(), version, filter.clone());
        if filter_changed || self.outline_for.as_ref() != Some(&key) {
            let shown = navl::filter_tree(&nodes, &filter);
            let t = &mut app[tree];
            t.items_mut().clear();
            self.outline_nodes.clear();
            fn add(
                t: &mut TreeView,
                parent: Option<NodeId>,
                nodes: &[SymbolNode],
                prefix: &mut Vec<usize>,
                out: &mut Vec<(Vec<usize>, NodeId, TextPos)>,
                expand: bool,
            ) {
                for (i, s) in nodes.iter().enumerate() {
                    prefix.push(i);
                    let title = if s.detail == navl::MACRO_DETAIL {
                        format!("{} ({})", s.title(), s.detail)
                    } else {
                        s.title()
                    };
                    let id = t.items_mut().add(parent, title);
                    if let Some(n) = t.items_mut().get_mut(id) {
                        n.data = out.len() as u64;
                        n.image_index = outline_image(&s.kind);
                        n.selected_index = n.image_index;
                        n.expanded = expand || prefix.len() < 2;
                    }
                    out.push((prefix.clone(), id, s.at));
                    add(t, Some(id), &s.children, prefix, out, expand);
                    prefix.pop();
                }
            }
            add(
                t,
                None,
                &shown,
                &mut Vec::new(),
                &mut self.outline_nodes,
                !filter.trim().is_empty(),
            );
            t.set_top_index(0);
            self.outline_shown = shown;
            self.outline_for = Some(key);
            let lang = crate::lang::for_path(&path);
            let note = if version == u64::MAX && ide.lsp_offers(&path, |_| true) {
                "Asking the language server for the symbols...".to_string()
            } else if nodes.is_empty() {
                match lang.and_then(|l| l.server()) {
                    Some(s) if ide.lsp_offers(&path, |_| true) => {
                        format!("No symbols ({} lists none for this file).", s.name())
                    }
                    Some(s) => format!(
                        "No symbols: {} is not running for this file (Tools > Options > Languages).",
                        s.name()
                    ),
                    None => "No symbols: this language has no language server.".to_string(),
                }
            } else if self.outline_nodes.is_empty() {
                format!("No symbol matches \u{201C}{}\u{201D}.", filter.trim())
            } else {
                String::new()
            };
            self.show_outline_note(app, &note);
        }
        // Follow the caret.
        let Some(editor) = ide.editor_of(&path) else {
            return;
        };
        let caret = app[editor].caret();
        let at = navl::path_at(&self.outline_shown, caret);
        if let Some((_, id, _)) = self.outline_nodes.iter().find(|(p, _, _)| *p == at) {
            let id = *id;
            if app[tree].selected() != Some(id) {
                app[tree].set_selected(Some(id));
                app.with_taken_as::<TreeView, _>(tree, |app, t| t.make_visible(app.metrics(), id));
            }
        }
    }

    fn outline_go(&mut self, ide: &mut Ide, app: &mut App, data: usize) {
        let Some((_, _, pos)) = self.outline_nodes.get(data).cloned() else {
            return;
        };
        let Some(path) = ide.active_path(app) else {
            return;
        };
        let Some(editor) = ide.editor_of(&path) else {
            return;
        };
        // A click from following the caret selects the symbol already there.
        if navl::path_at(&self.outline_shown, app[editor].caret()) == self.outline_nodes[data].0 {
            return;
        }
        let from = ide.current_location(app);
        app[editor].goto(pos);
        if let Some(f) = from {
            ide.push_location(f);
        }
    }

    // ---- breadcrumbs ----------------------------------------------------------------------

    fn make_bar(&mut self, ide: &mut Ide, app: &mut App, editor: ComponentId) {
        let Some(sheet) = app.control(editor).and_then(|c| c.ctl().parent()) else {
            return;
        };
        if self.bars.iter().any(|b| b.editor == editor) {
            return;
        }
        self.breadcrumbs_off = ide.feature_setting("nav.breadcrumbs") == Some("off");
        let me = ide.component_id();
        let panel = app.create_control::<Panel>(Some(me), sheet);
        {
            let p = &mut app[panel];
            p.ctl.set_bounds(0, 0, 400, BAR_HEIGHT);
            p.ctl.set_align(Align::Top);
            p.bevel_outer = BevelKind::None;
            p.ctl.set_color(Color::Rgb(246, 248, 250));
            p.ctl.set_visible(!self.breadcrumbs_off);
        }
        self.bars.push(Bar {
            editor,
            panel,
            labels: Vec::new(),
            segs: Vec::new(),
            shown: Vec::new(),
        });
    }

    fn refresh_bar(&mut self, ide: &mut Ide, app: &mut App, path: &Path, editor: Handle<CodeEdit>) {
        self.bars
            .retain(|b| app.exists(b.editor) && app.exists(b.panel.id()));
        let Some(bi) = self.bars.iter().position(|b| b.editor == editor.id()) else {
            return;
        };
        // The path from the project folder, then the symbols at the caret.
        let root = ide.project_root.clone();
        let rel = root
            .as_deref()
            .filter(|r| path.starts_with(r))
            .map(|r| path.strip_prefix(r).unwrap_or(path).to_path_buf())
            .unwrap_or_else(|| PathBuf::from(path.file_name().unwrap_or_default()));
        let cells = app.metrics().character_cell().is_some();
        let sym = |g: Option<char>, t: String| {
            if cells {
                ccl::comctrls::cell_icons::captioned(g, &t)
            } else {
                t
            }
        };
        let mut texts: Vec<String> = Vec::new();
        let mut segs: Vec<Seg> = Vec::new();
        let mut dir = root
            .clone()
            .unwrap_or_else(|| path.parent().map(Path::to_path_buf).unwrap_or_default());
        let parts = rel.components().count();
        for (i, part) in rel.components().enumerate() {
            if i > 0 {
                texts.push("\u{203A}".into());
                segs.push(Seg::Separator);
            }
            let name = part.as_os_str().to_string_lossy().into_owned();
            let kind = ccl::filekind::kind_of(&name, i + 1 < parts, false);
            texts.push(sym(Some(kind.glyph()), name));
            segs.push(Seg::Dir(dir.clone()));
            dir = dir.join(part);
        }
        let syms = self.symbols_of(path);
        let at = navl::path_at(&syms, app[editor].caret());
        for (k, n) in navl::nodes_on_path(&syms, &at).into_iter().enumerate() {
            texts.push("\u{203A}".into());
            segs.push(Seg::Separator);
            // C/C++: the symbol path as clangd names it (`geo` > `Shape` > `area`), without a Rust-style `fn` label.
            let title = if crate::lang::for_path(path).is_some_and(|l| l.id() == "cpp") {
                n.name.clone()
            } else {
                n.title()
            };
            texts.push(sym(ccl::comctrls::cell_icons::glyph(&n.kind), title));
            segs.push(Seg::Symbol(at[..=k].to_vec()));
        }
        if self.bars[bi].shown == texts {
            return;
        }
        let me = ide.component_id();
        let bar = &mut self.bars[bi];
        for l in bar.labels.drain(..) {
            app.destroy(l);
        }
        let font = Font::default();
        // (8 px steps: a cell of the terminal.)
        let mut x = 8;
        for (i, t) in texts.iter().enumerate() {
            let sep = matches!(segs[i], Seg::Separator);
            let l = app.create_control::<Label>(Some(me), bar.panel.id());
            let w = app.metrics().text_width(t, &font) + 8;
            let lab = &mut app[l];
            lab.set_caption(t.clone());
            lab.ctl.set_auto_size(false);
            lab.ctl.set_bounds(x, 3, w, BAR_HEIGHT - 4);
            if sep {
                lab.ctl.set_font(Font {
                    color: Color::GRAY_TEXT,
                    ..Font::default()
                });
            } else {
                lab.ctl.set_hint(match &segs[i] {
                    Seg::Dir(_) => "Click: the files of this folder",
                    _ => "Click: the symbols beside this one",
                });
                lab.ctl.set_show_hint(true);
                let (editor, k) = (editor.id(), i);
                lab.ctl.on_click.set(move |app, sender, _| {
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| crumb_clicked(app, me, editor, k, sid));
                });
            }
            x += w;
            bar.labels.push(l.id());
        }
        bar.segs = segs;
        bar.shown = texts;
    }

    /// The menu of breadcrumb `k` of `editor`'s bar: `(captions, targets)`.
    fn crumb_menu(
        &self,
        ide: &Ide,
        app: &App,
        editor: ComponentId,
        k: usize,
    ) -> Vec<(String, CrumbTarget)> {
        let Some(bar) = self.bars.iter().find(|b| b.editor == editor) else {
            return Vec::new();
        };
        let Some(path) = ide
            .docs
            .iter()
            .find(|d| d.editor.id() == editor)
            .map(|d| d.path.clone())
        else {
            return Vec::new();
        };
        let _ = app;
        match bar.segs.get(k) {
            Some(Seg::Dir(dir)) => {
                let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
                    .map(|rd| {
                        rd.flatten()
                            .map(|e| e.path())
                            .filter(|p| p.is_file())
                            .collect()
                    })
                    .unwrap_or_default();
                entries.sort();
                entries
                    .into_iter()
                    .take(60)
                    .map(|p| {
                        (
                            p.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                            CrumbTarget::File(p),
                        )
                    })
                    .collect()
            }
            Some(Seg::Symbol(sp)) => {
                let syms = self.symbols_of(&path);
                let sib = navl::siblings(&syms, sp);
                sib.iter()
                    .take(80)
                    .map(|s| (s.title(), CrumbTarget::Pos(path.clone(), s.at)))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    // ---- references ----------------------------------------------------------------------

    pub(super) fn show_references(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        word: &str,
        locations: &[(PathBuf, TextPos)],
    ) {
        let Some(tree) = self.refs_tree else { return };
        let root = ide.project_root.clone().unwrap_or_default();
        let active = ide.active_path(app);
        let mut sorted = locations.to_vec();
        sorted.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        sorted.dedup();
        let groups = navl::group_by_file(&sorted, |l| l.0.as_path(), active.as_deref());
        let mut files: HashMap<PathBuf, Vec<String>> = HashMap::new();
        self.refs_targets.clear();
        let t = &mut app[tree];
        t.items_mut().clear();
        for g in &groups {
            let name = if root.as_os_str().is_empty() {
                g.path.display().to_string()
            } else {
                workspace::relative(&root, &g.path)
            };
            let f = t
                .items_mut()
                .add(None, format!("{name}  ({})", g.items.len()));
            if let Some(n) = t.items_mut().get_mut(f) {
                n.expanded = true;
                n.bold = true;
                n.data = self.refs_targets.len() as u64;
            }
            self.refs_targets.push((
                g.path.clone(),
                g.items.first().map(|i| i.1).unwrap_or_default(),
            ));
            for (p, pos) in &g.items {
                let line = files.entry(p.clone()).or_insert_with(|| {
                    code::read_text(p)
                        .map(|(t, _)| t.lines().map(str::to_string).collect())
                        .unwrap_or_default()
                });
                let text = line
                    .get(pos.line)
                    .map(|l| navl::preview(l, 120))
                    .unwrap_or_default();
                let c = t.items_mut().add(
                    Some(f),
                    format!("{}:{}   {text}", pos.line + 1, pos.col + 1),
                );
                if let Some(n) = t.items_mut().get_mut(c) {
                    n.data = self.refs_targets.len() as u64;
                }
                self.refs_targets.push((p.clone(), *pos));
            }
        }
        t.set_top_index(0);
        let n = locations.len();
        let title = match n {
            0 => format!("  No references to {word} found."),
            _ => format!(
                "  {n} reference(s) to {word} in {} file(s). Double-click (or Enter) opens one; Shift+F12 on another symbol replaces the list.",
                groups.len()
            ),
        };
        if let Some(l) = self.refs_title {
            app[l].set_caption(title);
        }
        ide.set_page_badge(app, REFERENCES, Some(n));
        ide.show_page(app, REFERENCES);
        ide.set_status(app, format!("{n} reference(s) to {word}."));
    }

    fn open_reference(&mut self, ide: &mut Ide, app: &mut App, data: usize) {
        let Some((p, pos)) = self.refs_targets.get(data).cloned() else {
            return;
        };
        let from = ide.current_location(app);
        ide.open_file(app, &p, Some(pos));
        if let Some(f) = from {
            ide.push_location(f);
        }
    }

    // ---- peek and other jumps ----------------------------------------------------------------

    fn peek_definition(&mut self, ide: &mut Ide, app: &mut App) {
        if self.peek.is_some() {
            self.close_peek(ide, app);
            return;
        }
        let Some((editor, path, pos)) = ide.code_target(app, "Peek Definition") else {
            return;
        };
        let line = pos.line;
        let p = path.clone();
        let reply: lsp::LspReply = Box::new(move |ide: &mut Ide, app: &mut App, r| {
            let resp = r.ok().and_then(|v| {
                crate::lsp::LspClient::parse::<lt::request::GotoDefinition>(v)
                    .ok()
                    .flatten()
            });
            // The whole item (a link's target range), not only its name.
            let target = match resp {
                Some(lt::GotoDefinitionResponse::Link(l)) => {
                    l.into_iter().next().map(|l| (l.target_uri, l.target_range))
                }
                Some(lt::GotoDefinitionResponse::Scalar(l)) => Some((l.uri, l.range)),
                Some(lt::GotoDefinitionResponse::Array(a)) => {
                    a.into_iter().next().map(|l| (l.uri, l.range))
                }
                None => None,
            };
            let Some((uri, range)) = target else {
                ide.set_status(app, "No definition found to peek.");
                return;
            };
            let Some(tpath) = crate::lsp::uri_to_path(&uri) else {
                return;
            };
            let start = ide.lsp_text_pos(&tpath, range.start);
            let end = ide.lsp_text_pos(&tpath, range.end);
            let lines: Vec<String> = match ide.editor_of(&tpath) {
                Some(e) => (start.line..=end.line.min(start.line + PEEK_LINES))
                    .map(|l| app[e].line_text(l))
                    .collect(),
                None => code::read_text(&tpath)
                    .map(|(t, _)| {
                        t.lines()
                            .skip(start.line)
                            .take((end.line - start.line + 1).min(PEEK_LINES + 1))
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
            };
            let (p, line) = (p.clone(), line);
            ide.with_feature::<NavFeature, _>(app, |f, ide, app| {
                f.show_peek(ide, app, p, line, tpath, start, end, lines)
            });
        });
        if !ide.lsp_request_for(
            app,
            &path,
            |c| c.goto_definition(&path, lsp::cp(pos)),
            reply,
        ) {
            ide.set_status(
                app,
                "Peek Definition needs the language server of this file.",
            );
        }
        let _ = editor;
    }

    #[allow(clippy::too_many_arguments)]
    fn show_peek(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: PathBuf,
        line: usize,
        target: PathBuf,
        start: TextPos,
        end: TextPos,
        lines: Vec<String>,
    ) {
        let root = ide.project_root.clone().unwrap_or_default();
        let name = if root.as_os_str().is_empty() {
            target.display().to_string()
        } else {
            workspace::relative(&root, &target)
        };
        let more = end.line.saturating_sub(start.line) + 1 > lines.len();
        let width = lines
            .iter()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0)
            .clamp(40, 100);
        let mut vl = vec![VirtualLine::new(line + 1, format!("\u{250C}\u{2500} {name}:{}  (click a line to go there, this bar or a caret move closes) {}", start.line + 1, "\u{2500}".repeat(8))).with_tag(0)];
        let indent = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.chars().take_while(|c| c.is_whitespace()).count())
            .min()
            .unwrap_or(0);
        for (i, l) in lines.iter().enumerate() {
            let text: String = l.chars().skip(indent).collect();
            vl.push(VirtualLine::new(line + 1, format!("\u{2502} {text}")).with_tag(i as u64 + 1));
        }
        vl.push(
            VirtualLine::new(
                line + 1,
                format!(
                    "\u{2514}{}{}",
                    "\u{2500}".repeat(width.min(60)),
                    if more {
                        "  \u{2026} (more: click a line)"
                    } else {
                        ""
                    }
                ),
            )
            .with_tag(0),
        );
        let d = Decorations {
            virtual_lines: vl,
            ..Default::default()
        };
        ide.set_decorations(app, &path, PEEK_LAYER, d);
        self.peek = Some((path, line, target, start));
        // The caret stays: following it closes the peek.
        self.last_caret = ide
            .active_path(app)
            .zip(ide.active_editor(app))
            .map(|(p, e)| {
                (
                    p,
                    app[e].caret(),
                    self.last_caret.as_ref().map_or(0, |c| c.2),
                )
            });
        ide.set_status(
            app,
            "Peek Definition: click a line to open it there; moving the caret closes it.",
        );
    }

    fn close_peek(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some((p, _, _, _)) = self.peek.take() {
            ide.set_decorations(app, &p, PEEK_LAYER, Decorations::default());
        }
    }

    fn goto_other(&mut self, ide: &mut Ide, app: &mut App, type_def: bool) {
        let what = if type_def {
            "Go to Type Definition"
        } else {
            "Go to Declaration"
        };
        let Some((_, path, pos)) = ide.code_target(app, what) else {
            return;
        };
        let reply: lsp::LspReply = Box::new(move |ide: &mut Ide, app: &mut App, r| {
            let resp = r.ok().and_then(|v| {
                serde_json::from_value::<Option<lt::GotoDefinitionResponse>>(v)
                    .ok()
                    .flatten()
            });
            let locs = ide.locations(resp.map(lsp::definition_locations).unwrap_or_default());
            match locs.first().cloned() {
                Some((p, at)) => {
                    let from = ide.current_location(app);
                    ide.open_file(app, &p, Some(at));
                    if let Some(f) = from {
                        ide.push_location(f);
                    }
                }
                None => ide.set_status(app, format!("{what}: nothing found here.")),
            }
        });
        let sent = ide.lsp_request_for(
            app,
            &path,
            |c| {
                if type_def {
                    c.goto_type_definition(&path, lsp::cp(pos))
                } else {
                    c.goto_declaration(&path, lsp::cp(pos))
                }
            },
            reply,
        );
        if !sent {
            ide.set_status(
                app,
                format!("{what} needs the language server of this file."),
            );
        }
    }
}

#[derive(Clone, Debug)]
enum CrumbTarget {
    File(PathBuf),
    Pos(PathBuf, TextPos),
}

/// A breadcrumb was clicked: its menu under it, then the jump.
pub fn crumb_clicked(
    app: &mut App,
    me: ComponentId,
    editor: ComponentId,
    k: usize,
    label: ComponentId,
) {
    let items = app
        .with_taken_as::<Ide, _>(me, |app, ide| {
            ide.feature::<NavFeature>()
                .map(|f| f.crumb_menu(ide, app, editor, k))
        })
        .flatten()
        .unwrap_or_default();
    if items.is_empty() {
        return;
    }
    let popup = app.create::<PopupMenu>(Some(me));
    let ids: Vec<ComponentId> = items
        .iter()
        .map(|(c, _)| {
            app.create_menu_item(Some(me), popup.id(), &c.replace('&', "&&"))
                .id()
        })
        .collect();
    let h = app.control(label).map_or(BAR_HEIGHT, |c| c.ctl().height());
    let pos = app.client_to_form(label, Point::new(0, h));
    let chosen = app.popup(popup.id(), me, pos, None);
    app.destroy(popup.id());
    let Some(i) = chosen.and_then(|c| ids.iter().position(|x| *x == c)) else {
        return;
    };
    let target = items[i].1.clone();
    app.with_taken_as::<Ide, _>(me, |app, ide| {
        let from = ide.current_location(app);
        match target {
            CrumbTarget::File(p) => {
                ide.open_file(app, &p, None);
            }
            CrumbTarget::Pos(p, at) => {
                ide.open_file(app, &p, Some(at));
            }
        }
        if let Some(f) = from {
            ide.push_location(f);
        }
    });
}

/// A `documentSymbol` answer as a tree of [`SymbolNode`]s.
pub fn symbol_nodes(ide: &Ide, path: &Path, resp: lt::DocumentSymbolResponse) -> Vec<SymbolNode> {
    match resp {
        lt::DocumentSymbolResponse::Nested(n) => {
            fn walk(ide: &Ide, path: &Path, syms: Vec<lt::DocumentSymbol>) -> Vec<SymbolNode> {
                syms.into_iter()
                    .map(|s| SymbolNode {
                        name: s.name,
                        kind: lsp::symbol_kind_name(s.kind).to_string(),
                        detail: s.detail.unwrap_or_default(),
                        start: ide.lsp_text_pos(path, s.range.start),
                        end: ide.lsp_text_pos(path, s.range.end),
                        at: ide.lsp_text_pos(path, s.selection_range.start),
                        children: walk(ide, path, s.children.unwrap_or_default()),
                    })
                    .collect()
            }
            walk(ide, path, n)
        }
        // Flat answers (older servers): nested by their ranges.
        lt::DocumentSymbolResponse::Flat(f) => {
            let mut flat: Vec<SymbolNode> = f
                .into_iter()
                .map(|s| SymbolNode {
                    name: s.name,
                    kind: lsp::symbol_kind_name(s.kind).to_string(),
                    detail: s.container_name.unwrap_or_default(),
                    start: ide.lsp_text_pos(path, s.location.range.start),
                    end: ide.lsp_text_pos(path, s.location.range.end),
                    at: ide.lsp_text_pos(path, s.location.range.start),
                    children: Vec::new(),
                })
                .collect();
            flat.sort_by_key(|s| s.start);
            nest(flat)
        }
    }
}

/// Symbols sorted by start, nested where one's range holds another's.
pub fn nest(flat: Vec<SymbolNode>) -> Vec<SymbolNode> {
    let mut out: Vec<SymbolNode> = Vec::new();
    for s in flat {
        fn place(level: &mut Vec<SymbolNode>, s: SymbolNode) {
            if let Some(last) = level.last_mut()
                && last.start <= s.start
                && s.end <= last.end
                && last.end != last.start
            {
                place(&mut last.children, s);
            } else {
                level.push(s);
            }
        }
        place(&mut out, s);
    }
    out
}

impl Ide {
    /// Find All References answered: the References tree (false when the
    /// navigation feature is not there to show it).
    pub fn show_references_tree(
        &mut self,
        app: &mut App,
        word: &str,
        locations: &[(PathBuf, TextPos)],
    ) -> bool {
        let word = word.to_string();
        self.with_feature::<NavFeature, _>(app, |f, ide, app| {
            f.show_references(ide, app, &word, locations)
        })
        .is_some()
    }

    /// The symbols of `path` the Outline knows (Search Everywhere's `@`).
    pub fn outline_symbols(&self, path: &Path) -> Vec<SymbolNode> {
        self.feature::<NavFeature>()
            .map(|f| f.symbols_of(path))
            .unwrap_or_default()
    }

    /// The References window's rows (tests).
    pub fn references_rows(&self, app: &App) -> Vec<String> {
        let Some(t) = self.feature::<NavFeature>().and_then(|f| f.refs_tree) else {
            return Vec::new();
        };
        app[t]
            .items()
            .iter_depth_first()
            .filter_map(|(n, d)| {
                app[t]
                    .items()
                    .get(n)
                    .map(|n| format!("{}{}", "  ".repeat(d), n.text))
            })
            .collect()
    }

    /// The Outline's rows (tests).
    pub fn outline_rows(&self, app: &App) -> Vec<String> {
        let Some(t) = self.feature::<NavFeature>().and_then(|f| f.outline_tree) else {
            return Vec::new();
        };
        app[t]
            .items()
            .iter_depth_first()
            .filter_map(|(n, d)| {
                app[t]
                    .items()
                    .get(n)
                    .map(|n| format!("{}{}", "  ".repeat(d), n.text))
            })
            .collect()
    }

    /// The breadcrumbs of the active editor (tests).
    pub fn breadcrumbs(&self, app: &App) -> Vec<String> {
        let Some(e) = self.active_editor(app) else {
            return Vec::new();
        };
        self.feature::<NavFeature>()
            .and_then(|f| {
                f.bars
                    .iter()
                    .find(|b| b.editor == e.id())
                    .map(|b| b.shown.clone())
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(name: &str, a: usize, b: usize) -> SymbolNode {
        SymbolNode {
            name: name.into(),
            kind: "fn".into(),
            start: TextPos::new(a, 0),
            end: TextPos::new(b, 0),
            at: TextPos::new(a, 0),
            ..Default::default()
        }
    }

    #[test]
    fn flat_symbols_nest_by_range() {
        let t = nest(vec![
            s("impl", 0, 10),
            s("a", 1, 3),
            s("b", 4, 6),
            s("main", 12, 14),
        ]);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].children.len(), 2);
        assert_eq!(t[1].name, "main");
    }
}
