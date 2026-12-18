//! Tool windows: the pages of the bottom pane and of the left and right
//! docks, in the spirit of Visual Studio's window layouts.
//!
//! * Every page is a *pane* with an id (`messages`, `debug.locals`,
//!   `outline`...).  A pane is shown or hidden (its tab with it); closing
//!   its tab (the close box or a middle click) hides it, and View > Tool
//!   Windows (or the strip's drop-down button) shows it again.
//! * Panes appear when they are needed: a feature's [`Ide::show_page`]
//!   shows a hidden pane (References after Find All References, the Test
//!   Explorer when tests run), and the debug panes come with a debug
//!   session: the IDE keeps two layouts, [`LayoutMode::Edit`] and
//!   [`LayoutMode::Debug`], and switches between them when a session
//!   starts and ends ([`Ide::set_layout_mode`]).  A pane shown in a mode
//!   stays in that mode's layout (so the Breakpoints pane opened while
//!   editing stays there).
//! * Each mode remembers its visible panes, its active bottom page, whether
//!   the bottom pane is open and the sizes of the panes, in the settings
//!   file (`feature.layout.<mode>.*`).
//! * The tab strips never hide tabs silently: when they do not fit they
//!   scroll, and their drop-down button lists every tab and the hidden
//!   panes of that place.
//! * A pane's tab is dragged to dock it elsewhere, as in Eclipse: over the
//!   left or right column, the bottom pane (or the bottom of the editors
//!   while it is closed), or another place in its own strip; the strip it
//!   would land in shows a frame and a bar where its tab goes.  A closed
//!   dock opens while the tab is over its column.  Escape, or a drop
//!   anywhere else, leaves it where it was.  Where the panes are and their
//!   tabs' order are kept per mode (`feature.layout.<mode>.places` and
//!   `.order`); the tab's Dock To menu does the same from the keyboard.

use super::features::{PagePlace, PaneMode};
use super::*;

mod dockgroups;
mod maxeditor;
mod maxpane;
pub use dockgroups::ToolHit;
pub use maxeditor::SET_DBLCLICK;

/// The IDE's window layout: editing, or a debug session's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutMode {
    #[default]
    Edit,
    Debug,
}

impl LayoutMode {
    fn key(self) -> &'static str {
        match self {
            LayoutMode::Edit => "edit",
            LayoutMode::Debug => "debug",
        }
    }
}

/// One tool window.
#[derive(Clone, Debug)]
pub struct Pane {
    pub id: String,
    /// The caption without a badge (`Tests`, not `Tests (3)`).
    pub caption: String,
    /// Where it is now: the user can dock it elsewhere (its tab's
    /// context menu, Dock To); remembered in `feature.layout.places`.
    pub place: PagePlace,
    /// Where it was made (View > Reset Window Layout puts it back).
    pub home: PagePlace,
    pub sheet: ComponentId,
    pub mode: PaneMode,
    /// The feature command that shows it, when it has one (its key is the
    /// pane's key).
    pub command: Option<IdeCommand>,
    /// Its item in View > Tool Windows.
    item: Option<ComponentId>,
}

/// The sizes of the panes (0: as they are).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaneSizes {
    /// The bottom pane's height.
    pub bottom: i32,
    /// The left and right columns' widths.
    pub left: i32,
    pub right: i32,
    /// The docks' heights (above the Object Inspector and the Tool Palette).
    pub left_dock: i32,
    pub right_dock: i32,
}

impl PaneSizes {
    fn parse(s: &str) -> PaneSizes {
        let v: Vec<i32> = s
            .split(',')
            .map(|x| x.trim().parse().unwrap_or(0))
            .collect();
        let at = |i: usize| v.get(i).copied().unwrap_or(0);
        PaneSizes {
            bottom: at(0),
            left: at(1),
            right: at(2),
            left_dock: at(3),
            right_dock: at(4),
        }
    }
    fn to_text(self) -> String {
        format!(
            "{},{},{},{},{}",
            self.bottom, self.left, self.right, self.left_dock, self.right_dock
        )
    }
}

/// What a mode's layout shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeLayout {
    pub visible: Vec<String>,
    pub hidden: Vec<String>,
    /// The bottom pane's active page.
    pub active: Option<String>,
    /// The bottom pane is open.
    pub bottom_shown: bool,
    pub sizes: PaneSizes,
}

/// The layout's state in the IDE.
#[derive(Default)]
pub struct Layout {
    pub panes: Vec<Pane>,
    pub mode: LayoutMode,
    left_panel: Option<ComponentId>,
    right_panel: Option<ComponentId>,
    /// The splitters under the docks.
    left_split: Option<ComponentId>,
    right_split: Option<ComponentId>,
    /// The splitters between the columns and the editors (hidden with an empty column).
    left_outer: Option<ComponentId>,
    right_outer: Option<ComponentId>,
    /// The height of the upper dock of each column while the lower one is closed and the upper
    /// one fills the column (`[left, right]`; 0: not known): it comes back with the lower dock.
    col_h: [i32; 2],
    /// A column the terminal is too narrow for (`[left, right]`): it stays hidden.
    collapsed: [bool; 2],
    tool_windows: Option<ComponentId>,
    /// The submenu of View > Tool Windows with the debugger's panes (more
    /// panes than letters for their access keys otherwise).
    debug_windows: Option<ComponentId>,
    /// The submenu with the Object Inspector and the Tool Palette.
    designer_windows: Option<ComponentId>,
    /// The submenu with the Profiler, Coverage, Timeline and Refactor Preview.
    analysis_windows: Option<ComponentId>,
    tab_list_menu: Option<ComponentId>,
    /// A tab's context menu (Dock To, Close).
    tab_menu: Option<ComponentId>,
    /// The context menu of an editor tab (Close Others, Copy Path...).
    editor_menu: Option<ComponentId>,
    /// How many times a tab's menu or a strip's tab list was shown.
    menu_popups: usize,
    /// A pane's tab being dragged to dock it elsewhere.
    drag: Option<PaneDrag>,
    /// Zen mode is on: what to bring back when it ends.
    zen: Option<ZenSaved>,
    /// The bottom pane's tab groups (`layout/dockgroups.rs`).
    tg: dockgroups::ToolGroups,
    /// A tool window is maximized (`layout/maxpane.rs`): what to put back.
    pmax: Option<maxpane::PaneMax>,
}

/// What Zen mode hid.
struct ZenSaved {
    layout: ModeLayout,
    toolbar: bool,
    status: bool,
    maximized: bool,
    /// The docks (the Object Inspector and Tool Palette columns with the pane strips) and their
    /// splitters, as `(control, was visible)`.
    docks: Vec<(ComponentId, bool)>,
    /// The places of the docks and what is directly in them (a hidden splitter that was laid out
    /// in between sorts after its neighbors, so they come back as they were).
    bounds: Vec<(ComponentId, Rect)>,
    /// The bottom pane's tool window groups (hiding every window closes them).
    tool_groups: Option<crate::dock::layout::DockLayout>,
    /// Maximize Editor (`layout/maxeditor.rs`) rather than Zen: the chrome stays, one editor
    /// group fills the editor area.
    editor_only: bool,
    /// The editor group panels, splitters and alignments Maximize Editor changed.
    groups: Vec<(ComponentId, bool, Align)>,
}

/// A pane's tab being dragged ([`Ide::pane_tab_drag`]).
#[derive(Clone, Debug)]
struct PaneDrag {
    sheet: ComponentId,
    /// Where it would land now: the place, before which page.
    target: Option<(PagePlace, Option<ComponentId>)>,
    /// Places opened only to show where it can go (closed again when it
    /// does not land there).
    opened: Vec<PagePlace>,
    /// Where it would land in the bottom pane's groups (split, merge or strip).
    tool: Option<ToolHit>,
}

/// The setting with the panes docked away from their own place
/// (`outline=bottom,terminal=right`): before the places were kept per mode
/// (`layout.<mode>.places`), the same in both; a mode that never had its
/// own starts from it.
const PLACES: &str = "layout.places";

impl PagePlace {
    fn key(self) -> &'static str {
        match self {
            PagePlace::Bottom => "bottom",
            PagePlace::Left => "left",
            PagePlace::Right => "right",
            PagePlace::LeftLow => "leftlow",
            PagePlace::RightLow => "rightlow",
        }
    }
    fn from_key(s: &str) -> Option<PagePlace> {
        ALL_PLACES.into_iter().find(|p| p.key() == s.trim())
    }
    /// Which column a place is in: `Some(false)` left, `Some(true)` right.
    fn column(self) -> Option<bool> {
        match self {
            PagePlace::Bottom => None,
            PagePlace::Left | PagePlace::LeftLow => Some(false),
            PagePlace::Right | PagePlace::RightLow => Some(true),
        }
    }
    /// What the user reads: "the left column".
    fn describe(self) -> &'static str {
        match self {
            PagePlace::Bottom => "the bottom pane",
            PagePlace::Left => "the left column",
            PagePlace::Right => "the right column",
            PagePlace::LeftLow => "the lower left dock",
            PagePlace::RightLow => "the lower right dock",
        }
    }
}

/// Every place, the bottom pane first.
const ALL_PLACES: [PagePlace; 5] = [
    PagePlace::Bottom,
    PagePlace::Left,
    PagePlace::LeftLow,
    PagePlace::Right,
    PagePlace::RightLow,
];
/// The docks of the two columns.
const SIDE_PLACES: [PagePlace; 4] = [
    PagePlace::Left,
    PagePlace::LeftLow,
    PagePlace::Right,
    PagePlace::RightLow,
];

/// The default heights of the bottom pane: room for a few lines while
/// editing, for the variables and the stack while debugging.
const EDIT_BOTTOM: i32 = 190;
const DEBUG_BOTTOM: i32 = 250;

/// The widths in cells of the left and right columns on a terminal `cols` wide (0: collapsed).
pub fn terminal_columns(cols: i32) -> (i32, i32) {
    let left = if cols < 60 {
        0
    } else {
        (cols * 22 / 100).clamp(18, 42)
    };
    let right = if cols < 96 {
        0
    } else {
        (cols * 17 / 100).clamp(16, 33)
    };
    (left, right)
}

/// The height in cells of the bottom pane (output, terminal, debugger) on a terminal `rows` high: a third of the screen,
/// so a shell or a call stack has room to show more than a few lines.
pub fn terminal_bottom_rows(rows: i32) -> i32 {
    (rows / 3).clamp(8, 24)
}

pub fn bare(s: &str) -> String {
    s.replace('&', "")
        .trim()
        .trim_end_matches("...")
        .trim()
        .to_ascii_lowercase()
}

impl Ide {
    // ---- building (ide.rs) --------------------------------------------------------------

    /// Remembers the panels and splitters the layout sizes (while the window
    /// is built).
    pub fn layout_parts(
        &mut self,
        left: ComponentId,
        right: ComponentId,
        left_split: Option<ComponentId>,
        right_split: Option<ComponentId>,
    ) {
        let l = &mut self.layout;
        l.left_panel = Some(left);
        l.right_panel = Some(right);
        l.left_split = left_split;
        l.right_split = right_split;
    }

    /// Remembers the splitters between the columns and the editors (while the window is built).
    pub fn layout_outer_splits(&mut self, left: ComponentId, right: ComponentId) {
        self.layout.left_outer = Some(left);
        self.layout.right_outer = Some(right);
    }

    /// Makes the panes of the pages built so far (the built-in ones and the
    /// features'), gives the page controls close boxes and the tab list,
    /// fills View > Tool Windows and applies the edit layout.
    pub fn register_panes(&mut self, app: &mut App, menu: ComponentId) {
        let feature_pages = self.feature_pages();
        let has_feature_problems = feature_pages.iter().any(|p| p.0.id == "problems");
        let mut builtin: Vec<(&str, &str, Option<ComponentId>)> = vec![
            ("messages", "Messages", self.messages_page),
            ("output", "Output", self.output_page),
            ("search", "Search Results", self.search_page),
        ];
        if !has_feature_problems {
            builtin.push(("problems", "Problems", self.problems_page));
        }
        // Structure and Projects are panes when they are tabs of a dock.
        let dock_first =
            |pc: Option<Handle<PageControl>>| pc.and_then(|pc| app[pc].pages(app).first().copied());
        let (structure, projects) = (
            dock_first(self.features.left_dock),
            dock_first(self.features.right_dock),
        );
        let (inspector, palette) = (
            dock_first(self.features.left_low),
            dock_first(self.features.right_low),
        );
        let mut panes: Vec<Pane> = Vec::new();
        for (place, pc) in [
            (PagePlace::Bottom, self.bottom_pages),
            (PagePlace::Left, self.features.left_dock),
            (PagePlace::LeftLow, self.features.left_low),
            (PagePlace::Right, self.features.right_dock),
            (PagePlace::RightLow, self.features.right_low),
        ] {
            let Some(pc) = pc else { continue };
            for sheet in app[pc].pages(app) {
                let pane = if let Some((spec, _, mode)) =
                    feature_pages.iter().find(|p| p.1 == sheet)
                {
                    Pane {
                        id: spec.id.to_string(),
                        caption: spec.caption.to_string(),
                        place,
                        home: place,
                        sheet,
                        mode: *mode,
                        command: None,
                        item: None,
                    }
                } else if let Some((id, caption, _)) = builtin.iter().find(|b| b.2 == Some(sheet)) {
                    let mode = if *id == "search" {
                        PaneMode::OnDemand
                    } else {
                        PaneMode::Always
                    };
                    Pane {
                        id: id.to_string(),
                        caption: caption.to_string(),
                        place,
                        home: place,
                        sheet,
                        mode,
                        command: None,
                        item: None,
                    }
                } else if Some(sheet) == structure {
                    Pane {
                        id: "structure".into(),
                        caption: "Structure".into(),
                        place,
                        home: place,
                        sheet,
                        mode: PaneMode::Always,
                        command: None,
                        item: None,
                    }
                } else if Some(sheet) == projects {
                    Pane {
                        id: "projects".into(),
                        caption: "Projects".into(),
                        place,
                        home: place,
                        sheet,
                        mode: PaneMode::Always,
                        command: None,
                        item: None,
                    }
                } else if Some(sheet) == inspector {
                    Pane {
                        id: "inspector".into(),
                        caption: "Object Inspector".into(),
                        place,
                        home: place,
                        sheet,
                        mode: PaneMode::Always,
                        command: None,
                        item: None,
                    }
                } else if Some(sheet) == palette {
                    Pane {
                        id: "palette".into(),
                        caption: "Tool Palette".into(),
                        place,
                        home: place,
                        sheet,
                        mode: PaneMode::Always,
                        command: None,
                        item: None,
                    }
                } else {
                    continue;
                };
                panes.push(pane);
            }
        }
        // A pane's key is its feature command's: the command whose caption
        // is the pane's, from a Windows menu first.
        let commands: Vec<(String, &'static str, IdeCommand)> = self
            .feature_command_specs()
            .into_iter()
            .map(|c| (bare(c.caption), c.menu, c.command()))
            .collect();
        for p in &mut panes {
            // The tab says "Database"; its command (and menu item) "Database Explorer".
            let want = if p.id == "dbexplorer" {
                "database explorer".to_string()
            } else {
                bare(&p.caption)
            };
            let mut found: Vec<&(String, &'static str, IdeCommand)> =
                commands.iter().filter(|c| c.0 == want).collect();
            found.sort_by_key(|c| !c.1.to_ascii_lowercase().contains("window"));
            p.command = found.first().map(|c| c.2);
        }
        self.layout.panes = panes;
        // Close boxes and the tab list on every strip.
        for pc in [
            self.bottom_pages,
            self.features.left_dock,
            self.features.right_dock,
            self.features.left_low,
            self.features.right_low,
        ]
        .into_iter()
        .flatten()
        {
            self.wire_pane_strip(app, pc);
        }
        self.build_tool_windows_menu(app, menu);
        self.apply_pane_places(app);
        let l = self.mode_layout(LayoutMode::Edit);
        self.apply_mode_layout(app, &l, false);
    }

    /// A tab strip of the tool windows: close boxes, the tab list, the tab menu, tab docking.
    pub fn wire_pane_strip(&mut self, app: &mut App, pc: Handle<PageControl>) {
        let me = self.me();
        let p = &mut app[pc];
        p.set_show_close_buttons(true);
        p.set_tab_list_button(true);
        p.set_hot_track(true);
        // Tabs are dragged to dock their panes elsewhere.
        p.set_allow_tab_docking(true);
        // A narrow dock (Structure, Outline, Database) shows every tab,
        // each a little narrower, before it scrolls.
        p.set_shrink_tabs(true);
        p.on_tab_drag.set(move |app, sender, a| {
            let (a, sid) = (a.clone(), sender.base().id());
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.pane_tab_drag(app, &a));
            });
        });
        p.on_close_tab.set(move |app, sender, a| {
            a.allow = false;
            let (page, sid) = (a.page, sender.base().id());
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.close_pane_of(app, page));
            });
        });
        p.ctl.on_context_popup.set(move |app, sender, a| {
            a.handled = true;
            let (pos, sid) = (a.mouse_pos, sender.base().id());
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.pane_tab_menu(app, sid, pos));
            });
        });
        // The group that has the focus is the active one.
        p.ctl.on_enter.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.note_tool_focus(app, sid));
            });
        });
        p.on_tab_list.set(move |app, sender, a| {
            a.handled = true;
            let (pos, sid) = (a.pos, sender.base().id());
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.tab_list_menu(app, sid, pos));
            });
        });
        // Double-click a tab (or the empty part of the strip) or press the button at its end:
        // maximize that tool window, or restore the layout.
        p.on_tab_dbl_click.set(move |app, sender, a| {
            let (page, sid) = (a.page, sender.base().id());
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.strip_double_clicked(app, sid, Some(page))
                });
            });
        });
        p.on_strip_dbl_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.strip_double_clicked(app, sid, None)
                });
            });
        });
        p.on_extra_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.strip_double_clicked(app, sid, None)
                });
            });
        });
        p.set_extra_button(Some(false));
        p.set_extra_hint("Maximize (double-click the tab)");
    }

    /// View > Tool Windows: every pane with its key, checked while shown;
    /// the features' items there are kept (and put in the panes' order).
    pub fn build_tool_windows_menu(&mut self, app: &mut App, menu: ComponentId) {
        let me = self.me();
        let Some(view) = app.menu_items(menu).into_iter().find(|i| {
            app.get::<MenuItem>(*i)
                .is_some_and(|m| bare(m.caption()) == "view")
        }) else {
            return;
        };
        let sub = match app.menu_items(view).into_iter().find(|i| {
            app.get::<MenuItem>(*i)
                .is_some_and(|m| bare(m.caption()) == "tool windows")
        }) {
            Some(s) => s,
            None => {
                let s = app.create_menu_item(Some(me), view, "Tool &Windows").id();
                app.set_menu_item_index(s, 0);
                s
            }
        };
        self.layout.tool_windows = Some(sub);
        let existing = app.menu_items(sub);
        let debug_sub = self
            .layout
            .panes
            .iter()
            .any(|p| p.id.starts_with("debug."))
            .then(|| {
                match existing.iter().copied().find(|i| {
                    app.get::<MenuItem>(*i)
                        .is_some_and(|m| bare(m.caption()) == "debug windows")
                }) {
                    Some(s) => s,
                    None => app.create_menu_item(Some(me), sub, "&Debug Windows").id(),
                }
            });
        self.layout.debug_windows = debug_sub;
        // Structure, the Object Inspector and the Tool Palette are in a submenu of their own (the
        // menu has no letters left for more items than it had).
        let is_designer = |id: &str| id == "structure" || id == "inspector" || id == "palette";
        let designer_sub = self
            .layout
            .panes
            .iter()
            .any(|p| is_designer(&p.id))
            .then(|| {
                match existing.iter().copied().find(|i| {
                    app.get::<MenuItem>(*i)
                        .is_some_and(|m| bare(m.caption()) == "designer windows")
                }) {
                    Some(s) => s,
                    None => app
                        .create_menu_item(Some(me), sub, "Designer Wi&ndows")
                        .id(),
                }
            });
        self.layout.designer_windows = designer_sub;
        // The measuring and review panes are a submenu too: the menu has only so many letters for its items.
        let is_analysis = |id: &str| {
            matches!(
                id,
                "profiler" | "coverage" | "timeline" | "refactor" | "bgtasks"
            )
        };
        let analysis_sub = self
            .layout
            .panes
            .iter()
            .any(|p| is_analysis(&p.id))
            .then(|| {
                match existing.iter().copied().find(|i| {
                    app.get::<MenuItem>(*i)
                        .is_some_and(|m| bare(m.caption()) == "analysis windows")
                }) {
                    Some(s) => s,
                    None => app
                        .create_menu_item(Some(me), sub, "Anal&ysis Windows")
                        .id(),
                }
            });
        self.layout.analysis_windows = analysis_sub;
        let analysis_items: Vec<ComponentId> =
            analysis_sub.map(|s| app.menu_items(s)).unwrap_or_default();
        let mut order: Vec<Option<ComponentId>> = Vec::new();
        // (A column's two docks are one group of the menu.)
        let group = |p: PagePlace| p.column().map_or(0, |right| 1 + right as u8);
        let mut last_place: Option<PagePlace> = None;
        for k in 0..self.layout.panes.len() {
            let p = self.layout.panes[k].clone();
            if last_place.is_some_and(|l| group(l) != group(p.place)) {
                order.push(None);
            }
            last_place = Some(p.place);
            // The feature's own item there, else one of ours (the debugger's panes in their submenu).
            // (a command may have items in other menus too: the one in this submenu is the pane's)
            let own = p.command.and_then(|c| {
                self.commands
                    .iter()
                    .filter(|i| i.cmd == c)
                    .filter_map(|i| i.item)
                    .find(|i| existing.contains(i) || analysis_items.contains(i))
            });
            let parent = if p.id.starts_with("debug.") {
                debug_sub.unwrap_or(sub)
            } else if is_designer(&p.id) {
                designer_sub.unwrap_or(sub)
            } else if is_analysis(&p.id) {
                analysis_sub.unwrap_or(sub)
            } else {
                sub
            };
            let item = match own {
                Some(i) => i,
                None => {
                    let i = app.create_menu_item(Some(me), parent, &p.caption).id();
                    let id = p.id.clone();
                    app[Handle::<MenuItem>::from_id(i)]
                        .on_click
                        .set(move |app, _, _| {
                            let id = id.clone();
                            app.with_taken_as::<Ide, _>(me, |app, ide| {
                                ide.open_tool_window(app, &id)
                            });
                        });
                    i
                }
            };
            self.layout.panes[k].item = Some(item);
            // The debugger's submenu stands once for its panes.
            let shown = if parent == sub { item } else { parent };
            if !order.contains(&Some(shown)) {
                order.push(Some(shown));
            }
        }
        // The other items of the submenu after the panes.
        let rest: Vec<ComponentId> = existing
            .iter()
            .copied()
            .filter(|i| {
                !order.contains(&Some(*i))
                    && !app.get::<MenuItem>(*i).is_some_and(|m| m.is_separator())
            })
            .collect();
        for i in &existing {
            if app.get::<MenuItem>(*i).is_some_and(|m| m.is_separator()) {
                app.destroy(*i);
            }
        }
        if !rest.is_empty() {
            order.push(None);
            order.extend(rest.into_iter().map(Some));
        }
        for (at, it) in order.into_iter().enumerate() {
            let item = match it {
                Some(i) => i,
                None => app.create_menu_item(Some(me), sub, "-").id(),
            };
            app.set_menu_item_index(item, at);
        }
        self.refresh_tool_window_keys(app);
    }

    /// The keys shown beside our View > Tool Windows items (the features'
    /// items show theirs).
    pub fn refresh_tool_window_keys(&mut self, app: &mut App) {
        let panes = self.layout.panes.clone();
        let is_own = |ide: &Ide, p: &Pane, item: ComponentId| {
            p.command
                .is_some_and(|c| ide.command_menu_item(c) == Some(item))
        };
        // Each menu on its own: the letters are its items'.
        for menu in [
            self.layout.tool_windows,
            self.layout.debug_windows,
            self.layout.designer_windows,
            self.layout.analysis_windows,
        ]
        .into_iter()
        .flatten()
        {
            let items = app.menu_items(menu);
            let ours: Vec<&Pane> = panes
                .iter()
                .filter(|p| {
                    p.item
                        .is_some_and(|i| items.contains(&i) && !is_own(self, p, i))
                })
                .collect();
            // The access keys the other items have (the features' own, the submenu); ours take other letters.
            let used: Vec<char> = items
                .iter()
                .filter(|i| !ours.iter().any(|p| p.item == Some(**i)))
                .filter_map(|i| {
                    app.get::<MenuItem>(*i)
                        .and_then(|m| ccl::menus::accel_char(m.caption()))
                })
                .map(|c| c.to_ascii_lowercase())
                .collect();
            // Letters chosen together: a first-come pick runs out of letters for the last ones.
            let captions: Vec<&str> = ours.iter().map(|p| p.caption.as_str()).collect();
            let keys = assign_access_keys(&captions, &used);
            for (p, key_at) in ours.into_iter().zip(keys) {
                let Some(item) = p.item else { continue };
                let key = p
                    .command
                    .map(|c| self.shortcut_of(c))
                    .filter(|k| k.key.is_some())
                    .map(|k| format!("\t{k}"))
                    .unwrap_or_default();
                let caption = caption_with_access_key(&p.caption, key_at);
                if let Some(m) = app.get_mut::<MenuItem>(item) {
                    m.set_caption(format!("{caption}{key}"));
                }
            }
        }
    }

    // ---- showing and hiding -------------------------------------------------------------

    /// How many times a tab's context menu or a strip's tab list was shown
    /// (tests).
    pub fn tab_menu_popups(&self) -> usize {
        self.layout.menu_popups
    }

    /// The captions of the tab context menu as it was last made (tests).
    pub fn tab_menu_captions(&self, app: &App) -> Vec<String> {
        self.layout
            .tab_menu
            .map(|m| {
                app.menu_items(m)
                    .into_iter()
                    .filter_map(|i| app.get::<MenuItem>(i).map(|m| m.plain_caption()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The panes (for tests and the command palette).
    pub fn panes(&self) -> &[Pane] {
        &self.layout.panes
    }

    /// The layout in use.
    pub fn layout_mode(&self) -> LayoutMode {
        self.layout.mode
    }

    pub fn pane_index(&self, id: &str) -> Option<usize> {
        self.layout.panes.iter().position(|p| p.id == id)
    }

    /// The tab strip of `place` (tests).
    pub fn pane_strip(&self, place: PagePlace) -> Option<Handle<PageControl>> {
        self.page_control_of(place)
    }

    pub fn page_control_of(&self, place: PagePlace) -> Option<Handle<PageControl>> {
        match place {
            // The group that has the focus (the only one, unless the pane was split).
            PagePlace::Bottom => self.default_bottom_strip(),
            PagePlace::Left => self.features.left_dock,
            PagePlace::Right => self.features.right_dock,
            PagePlace::LeftLow => self.features.left_low,
            PagePlace::RightLow => self.features.right_low,
        }
    }

    /// Whether pane `id` is shown (its tab is in its strip).
    pub fn pane_visible(&self, app: &App, id: &str) -> bool {
        self.pane_index(id)
            .and_then(|k| app.get::<TabSheet>(self.layout.panes[k].sheet))
            .is_some_and(|s| s.tab_visible())
    }

    /// Shows pane `id` and brings it forward (opening the bottom pane for
    /// a bottom page).  Returns false for an unknown pane.
    pub fn show_pane(&mut self, app: &mut App, id: &str) -> bool {
        let Some(k) = self.pane_index(id) else {
            return false;
        };
        // A tool window asked for while the editor is maximized: the layout comes back with it.
        self.set_editor_maximized(app, None, false);
        let p = self.layout.panes[k].clone();
        // A window of another dock (or group) than the maximized one: the layout comes back with it.
        if self.layout.pmax.is_some()
            && self.strip_of_pane(app, &p).map(|s| s.id())
                != self.layout.pmax.as_ref().map(|m| m.strip)
        {
            self.restore_pane_max(app);
        }
        let changed = !self.pane_visible(app, id);
        if changed {
            app[Handle::<TabSheet>::from_id(p.sheet)].set_tab_visible(true);
        }
        self.show_place(app, p.place, true);
        if p.place == PagePlace::Bottom {
            self.set_messages_visible(app, true);
        }
        if let Some(pc) = self.strip_of_pane(app, &p) {
            self.tg_note_shown(app, pc);
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(p.sheet)));
        }
        if changed {
            self.layout_changed(app);
        }
        true
    }

    /// View > Tool Windows > a pane: its feature's command (which may do
    /// more, as a new terminal), then the pane.
    pub fn open_tool_window(&mut self, app: &mut App, id: &str) {
        let Some(k) = self.pane_index(id) else { return };
        if let Some(cmd) = self.layout.panes[k].command {
            self.execute(app, cmd);
        }
        self.show_pane(app, id);
        self.focus_pane_content(app, id);
    }

    /// Eclipse's "Show View": the keyboard goes into pane `id` (the first control in it that takes
    /// it), when it is showing; false when it is hidden or has nothing to focus.
    pub fn focus_pane_content(&mut self, app: &mut App, id: &str) -> bool {
        let Some(k) = self.pane_index(id) else {
            return false;
        };
        let sheet = self.layout.panes[k].sheet;
        if !self.pane_visible(app, id) {
            return false;
        }
        // A control that already has the keyboard in the pane keeps it.
        let inside = app.descendants(sheet);
        if inside.iter().any(|c| app.is_focused(*c)) {
            return true;
        }
        match inside.into_iter().find(|c| app.can_focus(*c)) {
            Some(c) => {
                app.set_focus(c);
                true
            }
            None => false,
        }
    }

    /// Show View...: every view in a list (the shown ones marked); the one picked is opened and
    /// focused, as from View > Tool Windows.
    pub fn show_view_pick(&mut self, app: &mut App) {
        let panes: Vec<(String, String)> = self
            .layout
            .panes
            .iter()
            .map(|p| (p.id.clone(), p.caption.clone()))
            .collect();
        let names: Vec<String> = panes
            .iter()
            .map(|(id, c)| {
                if self.pane_visible(app, id) {
                    format!("{c}  (open)")
                } else {
                    c.clone()
                }
            })
            .collect();
        if let Some(i) =
            super::code::quick_pick_dialog(app, "Show View", "Type a view name", names, false)
        {
            let id = panes[i].0.clone();
            self.open_tool_window(app, &id);
        }
    }

    /// Hides pane `id` (its tab goes; another page of the strip comes
    /// forward, and an empty strip closes).
    pub fn hide_pane(&mut self, app: &mut App, id: &str) {
        let Some(k) = self.pane_index(id) else { return };
        let p = self.layout.panes[k].clone();
        if !self.pane_visible(app, id) {
            return;
        }
        // Closing the maximized window (or one beside it) gives the layout back.
        if self.layout.pmax.is_some()
            && self.strip_of_pane(app, &p).map(|s| s.id())
                == self.layout.pmax.as_ref().map(|m| m.strip)
        {
            self.restore_pane_max(app);
        }
        app[Handle::<TabSheet>::from_id(p.sheet)].set_tab_visible(false);
        let strip = self.strip_of_pane(app, &p);
        self.after_hide(app, strip, p.place, p.sheet);
        self.layout_changed(app);
    }

    /// After a page of `place` was hidden: another page forward, or the
    /// strip closed when it has none.
    pub fn after_hide(
        &mut self,
        app: &mut App,
        strip: Option<Handle<PageControl>>,
        place: PagePlace,
        sheet: ComponentId,
    ) {
        let Some(pc) = strip else { return };
        let tabs: Vec<ComponentId> = app[pc].tab_list(app).into_iter().map(|t| t.0).collect();
        if tabs.is_empty() {
            if place == PagePlace::Bottom {
                // A group with nothing showing goes; the pane closes with its last group.
                self.tg_prune(app);
                if !self.tg_any_tabs(app) {
                    self.show_place(app, place, false);
                }
            } else {
                self.show_place(app, place, false);
            }
            return;
        }
        if app[pc].active_page() == Some(sheet) || app[pc].active_page().is_none() {
            let all = app[pc].pages(app);
            let at = all.iter().position(|p| *p == sheet).unwrap_or(0);
            // The tab before it, else the first.
            let next = all[..at]
                .iter()
                .rev()
                .find(|p| tabs.contains(p))
                .or(tabs.first())
                .copied();
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, next));
        }
    }

    /// Opens or closes a place: the bottom pane, or a dock (with its splitter).
    pub fn show_place(&mut self, app: &mut App, place: PagePlace, on: bool) {
        match place {
            PagePlace::Bottom => {
                if !on {
                    self.set_messages_visible(app, false);
                }
            }
            PagePlace::Left | PagePlace::Right | PagePlace::LeftLow | PagePlace::RightLow => {
                let right = place.column() == Some(true);
                let has_low = if right {
                    self.features.right_low
                } else {
                    self.features.left_low
                }
                .is_some();
                // (With a lower dock the splitter between the two docks follows both: `refit_column`.)
                let split = if has_low {
                    None
                } else if right {
                    self.layout.right_split
                } else {
                    self.layout.left_split
                };
                for id in [self.page_control_of(place).map(|p| p.id()), split]
                    .into_iter()
                    .flatten()
                {
                    if let Some(c) = app.control_mut(id)
                        && c.ctl().visible() != on
                    {
                        c.ctl_mut().set_visible(on);
                    }
                }
                self.refit_column(app, right);
            }
        }
    }

    /// After a dock of a column opened or closed: the upper dock fills the column when the lower
    /// one is closed, the splitter between them shows with both, and a column with no dock showing
    /// goes (with the splitter beside it).  Only for columns with a lower dock; not while a window
    /// is maximized or Zen mode hides the columns (they bring their state back).
    pub fn refit_column(&mut self, app: &mut App, right: bool) {
        let (up, low, split, col, outer) = if right {
            (
                self.features.right_dock,
                self.features.right_low,
                self.layout.right_split,
                self.layout.right_panel,
                self.layout.right_outer,
            )
        } else {
            (
                self.features.left_dock,
                self.features.left_low,
                self.layout.left_split,
                self.layout.left_panel,
                self.layout.left_outer,
            )
        };
        let Some(low) = low else { return };
        if self.layout.zen.is_some() || self.layout.pmax.is_some() {
            return;
        }
        let on = |app: &App, id: Option<ComponentId>| {
            id.and_then(|i| app.control(i))
                .is_some_and(|c| c.ctl().visible())
        };
        let (up_on, low_on) = (on(app, up.map(|u| u.id())), on(app, Some(low.id())));
        let k = right as usize;
        if let Some(c) = up.and_then(|u| app.control_mut(u.id())) {
            let want = if low_on { Align::Top } else { Align::Client };
            if c.ctl().align() != want {
                if want == Align::Client {
                    self.layout.col_h[k] = c.ctl().height();
                    c.ctl_mut().set_align(want);
                } else {
                    c.ctl_mut().set_align(want);
                    let h = self.layout.col_h[k];
                    if h > 0 {
                        c.ctl_mut().set_height(h);
                    }
                }
            }
        }
        for (id, show) in [
            (split, up_on && low_on),
            (col, (up_on || low_on) && !self.layout.collapsed[k]),
            (outer, (up_on || low_on) && !self.layout.collapsed[k]),
        ] {
            if let Some(c) = id.and_then(|i| app.control_mut(i))
                && c.ctl().visible() != show
            {
                c.ctl_mut().set_visible(show);
            }
        }
    }

    /// A tab's close box (or a middle click): its pane is hidden.
    pub fn close_pane_of(&mut self, app: &mut App, sheet: ComponentId) {
        match self
            .layout
            .panes
            .iter()
            .find(|p| p.sheet == sheet)
            .map(|p| p.id.clone())
        {
            Some(id) => {
                self.hide_pane(app, &id);
                let caption = self
                    .layout
                    .panes
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.caption.clone())
                    .unwrap_or_default();
                self.set_status(app, format!("Closed {caption}: View > Tool Windows (or the \u{25be} button of the tab strip) opens it again."));
            }
            // A page made at run time without a pane.
            None => {
                app[Handle::<TabSheet>::from_id(sheet)].set_tab_visible(false);
                for place in ALL_PLACES {
                    let holder = if place == PagePlace::Bottom {
                        self.bottom_strips()
                    } else {
                        self.page_control_of(place).into_iter().collect()
                    };
                    if let Some(pc) = holder
                        .into_iter()
                        .find(|pc| app[*pc].pages(app).contains(&sheet))
                    {
                        self.after_hide(app, Some(pc), place, sheet);
                    }
                }
            }
        }
    }

    /// The drop-down button of a strip: its tabs (checked: the active one),
    /// then the hidden panes of that place to show.
    pub fn tab_list_menu(&mut self, app: &mut App, pc: ComponentId, pos: Point) {
        let me = self.me();
        let menu = match self.layout.tab_list_menu.filter(|m| app.exists(*m)) {
            Some(m) => {
                for i in app.menu_items(m) {
                    app.destroy(i);
                }
                m
            }
            None => {
                let m = app.create::<PopupMenu>(Some(me)).id();
                self.layout.tab_list_menu = Some(m);
                m
            }
        };
        let tabs = app[Handle::<PageControl>::from_id(pc)].tab_list(app);
        for (sheet, caption, active) in tabs {
            let item = app.create_menu_item(Some(me), menu, &caption.replace('&', "&&"));
            app[item].set_checked(active);
            app[item].on_click.set(move |app, _, _| {
                app.defer_until_back(me, move |app| {
                    app.with_taken_as::<PageControl, _>(pc, |app, pc| {
                        pc.select_page(app, Some(sheet))
                    });
                });
            });
        }
        let hidden: Vec<Pane> = self
            .layout
            .panes
            .iter()
            .filter(|p| {
                self.strip_of_pane(app, p).is_some_and(|c| c.id() == pc)
                    && !app
                        .get::<TabSheet>(p.sheet)
                        .is_some_and(|s| s.tab_visible())
            })
            .cloned()
            .collect();
        if !hidden.is_empty() {
            app.create_menu_item(Some(me), menu, "-");
            for p in hidden {
                let key = p
                    .command
                    .map(|c| self.shortcut_of(c))
                    .filter(|k| k.key.is_some())
                    .map(|k| format!("\t{k}"))
                    .unwrap_or_default();
                let item = app.create_menu_item(
                    Some(me),
                    menu,
                    &format!("Show {}{key}", p.caption.replace('&', "&&")),
                );
                let id = p.id.clone();
                app[item].on_click.set(move |app, _, _| {
                    let id = id.clone();
                    app.defer_until_back(me, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.open_tool_window(app, &id));
                    });
                });
            }
        }
        // (The IDE is the form; `parent_form` cannot see through it while it is taken.)
        let at = app.client_to_form(pc, pos);
        self.layout.menu_popups += 1;
        app.popup(menu, me, at, Some(pc));
    }

    // ---- docking ------------------------------------------------------------------------

    /// Where pane `id` is docked now.
    pub fn pane_place(&self, id: &str) -> Option<PagePlace> {
        self.pane_index(id).map(|k| self.layout.panes[k].place)
    }

    /// Docks pane `id` at `place` (a tab of the bottom pane or of the left
    /// or right dock) and shows it there; remembered in the settings.
    /// Returns false for an unknown pane, a page made at run time or a
    /// place the window does not have.
    pub fn move_pane(&mut self, app: &mut App, id: &str, place: PagePlace) -> bool {
        if !self.dock_pane(app, id, place) {
            return false;
        }
        self.show_pane(app, id);
        self.give_designer_pane_room(app, id, place);
        self.save_pane_places(app);
        self.layout_changed(app);
        true
    }

    /// The Object Inspector and the Tool Palette docked in the bottom pane get a height they can
    /// use (the pane is made for a few lines of messages).
    pub fn give_designer_pane_room(&mut self, app: &mut App, id: &str, place: PagePlace) {
        if place != PagePlace::Bottom || !(id == "inspector" || id == "palette") {
            return;
        }
        let max = (self.form.ctl.height() - 260).max(60);
        if let Some(c) = self.messages_pane.and_then(|p| app.control_mut(p.id()))
            && c.ctl().height() < 300.min(max)
        {
            c.ctl_mut().set_height(300.min(max));
        }
    }

    /// Moves pane `id`'s page to the strip of `place` (shown as it was).
    pub fn dock_pane(&mut self, app: &mut App, id: &str, place: PagePlace) -> bool {
        let Some(k) = self.pane_index(id) else {
            return false;
        };
        let p = self.layout.panes[k].clone();
        if p.id.starts_with("page.") {
            return false;
        }
        self.restore_pane_max(app);
        let Some(to) = self.page_control_of(place) else {
            return false;
        };
        if p.place == place {
            return true;
        }
        let from = self.strip_of_pane(app, &p);
        app.set_parent(p.sheet, Some(to.id()));
        self.layout.panes[k].place = place;
        // The strip it left: another page forward, or closed when empty.
        self.after_hide(app, from, p.place, p.sheet);
        if app
            .get::<TabSheet>(p.sheet)
            .is_some_and(|s| s.tab_visible())
        {
            self.show_place(app, place, true);
        }
        true
    }

    /// Writes where the panes are (those docked away from home) and the
    /// tabs' order of each place into the current mode's settings.
    pub fn save_pane_places(&mut self, app: &mut App) {
        let moved: Vec<String> = self
            .layout
            .panes
            .iter()
            .filter(|p| p.place != p.home)
            .map(|p| format!("{}={}", p.id, p.place.key()))
            .collect();
        let mut order = Vec::new();
        for place in ALL_PLACES {
            // (The bottom pane's groups, one after the other: the old flat list.)
            let strips = if place == PagePlace::Bottom {
                self.bottom_strips()
            } else {
                self.page_control_of(place).into_iter().collect()
            };
            let ids: Vec<String> = strips
                .into_iter()
                .flat_map(|pc| app[pc].pages(app))
                .filter_map(|s| {
                    self.layout
                        .panes
                        .iter()
                        .find(|p| p.sheet == s && !p.id.starts_with("page."))
                        .map(|p| p.id.clone())
                })
                .collect();
            order.push(format!("{}={}", place.key(), ids.join(",")));
        }
        let m = self.layout.mode.key();
        self.settings
            .features
            .set(&format!("layout.{m}.places"), moved.join(","));
        self.settings
            .features
            .set(&format!("layout.{m}.order"), order.join(";"));
        self.tg_save(app);
        self.save_settings(app);
    }

    /// Docks every pane where the current mode's settings say (the shared
    /// setting of older versions when the mode has none; at home when they
    /// say nothing), in the tabs' order they keep.
    pub fn apply_pane_places(&mut self, app: &mut App) {
        let m = self.layout.mode.key();
        let saved = self
            .settings
            .features
            .get(&format!("layout.{m}.places"))
            .or_else(|| self.settings.features.get(PLACES))
            .unwrap_or_default()
            .to_string();
        let wanted: Vec<(String, PagePlace)> = saved
            .split(',')
            .filter_map(|e| e.split_once('='))
            .filter_map(|(id, at)| Some((id.trim().to_string(), PagePlace::from_key(at)?)))
            .collect();
        for p in self.layout.panes.clone() {
            let place = wanted.iter().find(|w| w.0 == p.id).map_or(p.home, |w| w.1);
            if place != p.place {
                self.dock_pane(app, &p.id, place);
            }
        }
        // The order: the listed panes first, as listed.
        let order = self
            .settings
            .features
            .get(&format!("layout.{m}.order"))
            .unwrap_or_default()
            .to_string();
        for part in order.split(';') {
            let Some((place, ids)) = part.split_once('=') else {
                continue;
            };
            let Some(pc) = PagePlace::from_key(place).and_then(|p| self.page_control_of(p)) else {
                continue;
            };
            let sheets: Vec<ComponentId> = ids
                .split(',')
                .filter_map(|id| {
                    self.layout
                        .panes
                        .iter()
                        .find(|p| p.id == id.trim())
                        .map(|p| p.sheet)
                })
                .filter(|s| app[pc].pages(app).contains(s))
                .collect();
            app.with_taken_as::<PageControl, _>(pc, |app, pc| {
                for s in sheets.iter().rev() {
                    let first = pc.pages(app).first().copied();
                    pc.move_page_before(app, *s, first);
                }
            });
        }
        // The bottom pane's groups (or the one group the older flat list made).
        self.tg_restore(app);
    }

    // ---- dragging a tab to dock its pane ------------------------------------------------

    /// A pane's tab is dragged out of its strip (`OnTabDrag`): the place
    /// under the mouse shows where it would land; the drop docks it there.
    pub fn pane_tab_drag(&mut self, app: &mut App, a: &ccl::comctrls::TabDragArgs) {
        use ccl::comctrls::TabDragPhase;
        match a.phase {
            TabDragPhase::Begin => {
                self.restore_pane_max(app);
                self.end_pane_drag(app, None);
                self.layout.drag = Some(PaneDrag {
                    sheet: a.page,
                    target: None,
                    opened: Vec::new(),
                    tool: None,
                });
                let caption = self
                    .layout
                    .panes
                    .iter()
                    .find(|p| p.sheet == a.page)
                    .map_or_else(|| "the tab".to_string(), |p| p.caption.clone());
                self.set_status(app, format!("Drop {caption} on the edge of a bottom pane group to split it, on a group's middle or tab strip to join it, or on the left or right column (Esc cancels)."));
                self.pane_drag_over(app, a.pos);
            }
            TabDragPhase::Move => self.pane_drag_over(app, a.pos),
            TabDragPhase::Drop => {
                self.pane_drag_over(app, a.pos);
                let target = self.layout.drag.as_ref().and_then(|d| d.target);
                self.end_pane_drag(app, target);
            }
            TabDragPhase::Cancel => self.end_pane_drag(app, None),
        }
    }

    /// Where a pane's tab dropped at `pos` (form coordinates) lands: the
    /// place whose column (or the bottom pane, or the bottom of the editors
    /// while it is closed) is under it, and before which page of its strip.
    pub fn pane_drop_target(
        &self,
        app: &App,
        sheet: ComponentId,
        pos: Point,
    ) -> Option<(PagePlace, Option<ComponentId>)> {
        let rect_of = |id: ComponentId| -> Option<Rect> {
            let c = app.control(id).filter(|_| app.is_showing(id))?;
            let b = c.ctl().bounds();
            let at = c.ctl().parent().map_or(Point::new(b.left, b.top), |p| {
                app.client_to_form(p, Point::new(b.left, b.top))
            });
            Some(Rect::new(at.x, at.y, at.x + b.width(), at.y + b.height()))
        };
        let movable = self
            .layout
            .panes
            .iter()
            .find(|p| p.sheet == sheet)
            .is_some_and(|p| !p.id.starts_with("page."));
        let bottom_zone = || -> Option<Rect> {
            if let Some(r) = self.messages_pane.and_then(|p| rect_of(p.id())) {
                return Some(r);
            }
            // Closed: the lower quarter of the editors' area.
            let centre = self
                .messages_pane
                .and_then(|p| app.control(p.id()))
                .and_then(|c| c.ctl().parent())?;
            let r = rect_of(centre)?;
            Some(Rect::new(
                r.left,
                r.bottom - r.height() / 4,
                r.right,
                r.bottom,
            ))
        };
        // A column with a lower dock: the dock under the mouse, else the upper 60% is the upper dock's.
        let column = |right: bool| -> Option<PagePlace> {
            let (col, up, low) = if right {
                (
                    self.layout.right_panel,
                    PagePlace::Right,
                    PagePlace::RightLow,
                )
            } else {
                (self.layout.left_panel, PagePlace::Left, PagePlace::LeftLow)
            };
            let r = col.and_then(rect_of).filter(|r| r.contains(pos))?;
            if self.page_control_of(low).is_none() {
                return Some(up);
            }
            let in_dock = |p: PagePlace| {
                self.page_control_of(p)
                    .and_then(|pc| rect_of(pc.id()))
                    .is_some_and(|d| d.contains(pos))
            };
            Some(if in_dock(up) {
                up
            } else if in_dock(low) {
                low
            } else if pos.y < r.top + r.height() * 6 / 10 {
                up
            } else {
                low
            })
        };
        // A column with no dock showing is hidden: the outer edge of the editors' area stands for it.
        let edge = |right: bool| -> Option<PagePlace> {
            let (col, up, low) = if right {
                (
                    self.layout.right_panel,
                    PagePlace::Right,
                    PagePlace::RightLow,
                )
            } else {
                (self.layout.left_panel, PagePlace::Left, PagePlace::LeftLow)
            };
            let hidden = col.is_some_and(|c| app.control(c).is_some_and(|c| !c.ctl().visible()));
            let centre = self
                .messages_pane
                .and_then(|p| app.control(p.id()))
                .and_then(|c| c.ctl().parent())
                .and_then(rect_of)?;
            let w = centre.width() / 10;
            let zone = if right {
                Rect::new(centre.right - w, centre.top, centre.right, centre.bottom)
            } else {
                Rect::new(centre.left, centre.top, centre.left + w, centre.bottom)
            };
            let _ = low;
            (hidden && self.zen_docks().is_empty() && zone.contains(pos)).then_some(up)
        };
        let found = column(false)
            .or_else(|| column(true))
            .or_else(|| edge(false))
            .or_else(|| edge(true));
        let place = match found {
            Some(p) if self.page_control_of(p).is_some() => p,
            _ => {
                let r = bottom_zone()?;
                if !r.contains(pos) || self.page_control_of(PagePlace::Bottom).is_none() {
                    return None;
                }
                PagePlace::Bottom
            }
        };
        let pc = self.page_control_of(place)?;
        let home = self
            .layout
            .panes
            .iter()
            .find(|p| p.sheet == sheet)
            .map(|p| p.place);
        // A page made at run time stays in its strip.
        if !movable && home != Some(place) {
            return None;
        }
        let before = match rect_of(pc.id()).filter(|r| r.contains(pos)) {
            Some(_) => {
                let local = app.form_to_client(pc.id(), pos);
                app[pc].insert_position(app, local.x, local.y)
            }
            None => None,
        };
        Some((place, before))
    }

    /// The mouse moved during a pane drag: the hint follows it.
    pub fn pane_drag_over(&mut self, app: &mut App, pos: Point) {
        let Some(sheet) = self.layout.drag.as_ref().map(|d| d.sheet) else {
            return;
        };
        // Over the bottom pane's groups: a strip, a group's middle or edge, or the pane's outer edge.
        let tool = self.tool_drag_target(app, sheet, pos);
        self.tg_drag_feedback(app, tool);
        if tool.is_some() {
            let opened = self
                .layout
                .drag
                .as_ref()
                .map(|d| d.opened.clone())
                .unwrap_or_default();
            for place in opened {
                self.close_if_empty(app, place);
            }
            for place in SIDE_PLACES {
                if let Some(pc) = self.page_control_of(place) {
                    app[pc].set_drop_hint(None);
                }
            }
            if let Some(d) = self.layout.drag.as_mut() {
                d.opened.clear();
                d.tool = tool;
                d.target = Some((PagePlace::Bottom, None));
            }
            return;
        }
        if let Some(d) = self.layout.drag.as_mut() {
            d.tool = None;
        }
        let mut target = self.pane_drop_target(app, sheet, pos);
        // A closed dock under the mouse opens to show where the tab goes.
        if let Some((place, _)) = target
            && place != PagePlace::Bottom
            && self
                .page_control_of(place)
                .is_some_and(|pc| !app.is_showing(pc.id()))
        {
            self.show_place(app, place, true);
            if let Some(d) = self.layout.drag.as_mut() {
                d.opened.push(place);
            }
            target = self.pane_drop_target(app, sheet, pos);
        }
        // Opened for an earlier position: closed again.
        let opened = self
            .layout
            .drag
            .as_ref()
            .map(|d| d.opened.clone())
            .unwrap_or_default();
        for place in opened {
            if target.is_none_or(|(p, _)| p != place) {
                self.close_if_empty(app, place);
                if let Some(d) = self.layout.drag.as_mut() {
                    d.opened.retain(|p| *p != place);
                }
            }
        }
        for place in SIDE_PLACES {
            let hint = target
                .filter(|(p, _)| *p == place)
                .map(|(_, before)| ccl::comctrls::TabDropHint { before });
            if let Some(pc) = self.page_control_of(place) {
                app[pc].set_drop_hint(hint);
            }
        }
        // (The bottom pane's strips: the single closed-pane case keeps the old hint.)
        if let Some(pc) = self.default_bottom_strip() {
            let hint = target
                .filter(|(p, _)| *p == PagePlace::Bottom)
                .map(|(_, before)| ccl::comctrls::TabDropHint { before });
            app[pc].set_drop_hint(hint);
        }
        if let Some(d) = self.layout.drag.as_mut() {
            d.target = target;
        }
    }

    /// A dock opened for a drag closes again when it has no tabs.
    pub fn close_if_empty(&mut self, app: &mut App, place: PagePlace) {
        if self
            .page_control_of(place)
            .is_some_and(|pc| app[pc].tab_list(app).is_empty())
        {
            self.show_place(app, place, false);
        }
    }

    /// The drag ends: docked at `target` (`None`: left where it was).
    pub fn end_pane_drag(
        &mut self,
        app: &mut App,
        target: Option<(PagePlace, Option<ComponentId>)>,
    ) {
        let Some(d) = self.layout.drag.take() else {
            return;
        };
        for place in SIDE_PLACES {
            if let Some(pc) = self.page_control_of(place) {
                app[pc].set_drop_hint(None);
            }
        }
        self.tg_drag_clear(app);
        // Dropped in the bottom pane's groups: split, merge or reorder.
        if let Some(hit) = d.tool.filter(|_| target.is_some()) {
            let (id, caption) = self
                .layout
                .panes
                .iter()
                .find(|p| p.sheet == d.sheet)
                .map(|p| (p.id.clone(), p.caption.clone()))
                .unwrap_or_default();
            for place in d.opened {
                self.close_if_empty(app, place);
            }
            if self.tool_drop(app, d.sheet, hit) {
                let (n, at) = (
                    self.tool_group_count(),
                    self.tool_group_of(app, &id).unwrap_or(1),
                );
                let group = if n > 1 {
                    format!(", group {at} of {n}")
                } else {
                    String::new()
                };
                self.set_status(app, format!("{caption} is in the bottom pane{group} now (Window > Reset Layout puts every window back)."));
            } else {
                self.set_status(app, "The tab was not moved.");
            }
            return;
        }
        let pane = self
            .layout
            .panes
            .iter()
            .find(|p| p.sheet == d.sheet)
            .cloned();
        let landed = match (target, &pane) {
            (Some((place, before)), Some(p)) => {
                let moved = place == p.place || self.dock_pane(app, &p.id, place);
                if moved && let Some(pc) = self.page_control_of(place) {
                    app.with_taken_as::<PageControl, _>(pc, |app, pc| {
                        pc.move_page_before(app, d.sheet, before.filter(|b| *b != d.sheet))
                    });
                }
                moved.then_some(place)
            }
            _ => None,
        };
        for place in d.opened {
            if landed != Some(place) {
                self.close_if_empty(app, place);
            }
        }
        match (landed, pane) {
            (Some(place), Some(p)) => {
                self.show_pane(app, &p.id);
                self.give_designer_pane_room(app, &p.id, place);
                self.save_pane_places(app);
                self.layout_changed(app);
                let at = place.describe();
                self.set_status(
                    app,
                    format!(
                        "{} is in {at} now (View > Reset Window Layout puts every pane back).",
                        p.caption
                    ),
                );
            }
            _ => self.set_status(app, "The tab was not moved."),
        }
    }

    /// A tab's context menu: Dock To > Left / Bottom / Right, and Close.
    pub fn pane_tab_menu(&mut self, app: &mut App, pc: ComponentId, pos: Point) {
        let me = self.me();
        let strip = Handle::<PageControl>::from_id(pc);
        let tabs = app[strip].tab_list(app);
        // From the keyboard (-1, -1): the active tab.
        let keyboard = pos.x < 0 && pos.y < 0;
        let sheet = if keyboard {
            app[strip].active_page()
        } else {
            let o = app[strip].client_origin();
            let i = app[strip].index_of_tab_at(app, pos.x + o.x, pos.y + o.y);
            usize::try_from(i)
                .ok()
                .and_then(|i| tabs.get(i))
                .map(|t| t.0)
        };
        let Some(pane) = sheet
            .and_then(|s| self.layout.panes.iter().find(|p| p.sheet == s))
            .cloned()
        else {
            return;
        };
        let menu = match self.layout.tab_menu.filter(|m| app.exists(*m)) {
            Some(m) => {
                for i in app.menu_items(m) {
                    app.destroy(i);
                }
                m
            }
            None => {
                let m = app.create::<PopupMenu>(Some(me)).id();
                self.layout.tab_menu = Some(m);
                m
            }
        };
        // Maximize (double-click the tab does the same), or Restore on the maximized window's strip.
        {
            let restore = self.layout.pmax.is_some()
                && self.strip_of_pane(app, &pane).map(|s| s.id())
                    == self.layout.pmax.as_ref().map(|m| m.strip);
            let item = app.create_menu_item(
                Some(me),
                menu,
                if restore {
                    "Re&store Tool Window"
                } else {
                    "Maximi&ze Tool Window"
                },
            );
            let id = pane.id.clone();
            // (Deferred: the menu was opened from the IDE form, which is taken while its popup's click runs.)
            app[item].on_click.set(move |app, _, _| {
                let id = id.clone();
                app.defer_until_back(me, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        if restore {
                            ide.restore_pane_max(app);
                        } else {
                            ide.set_pane_maximized(app, &id, true);
                        }
                    });
                });
            });
            app.create_menu_item(Some(me), menu, "-");
        }
        if !pane.id.starts_with("page.") {
            let dock = app.create_menu_item(Some(me), menu, "&Dock To").id();
            for (place, caption) in [
                (PagePlace::Left, "&Left"),
                (PagePlace::Bottom, "&Bottom"),
                (PagePlace::Right, "&Right"),
                (PagePlace::LeftLow, "Lower L&eft"),
                (PagePlace::RightLow, "Lower Ri&ght"),
            ] {
                let item = app.create_menu_item(Some(me), dock, caption);
                let here = pane.place == place;
                app[item].set_checked(here);
                app[item].set_enabled(!here && self.page_control_of(place).is_some());
                let id = pane.id.clone();
                app[item].on_click.set(move |app, _, _| {
                    let id = id.clone();
                    app.defer_until_back(me, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.move_pane(app, &id, place);
                        });
                    });
                });
            }
            app.create_menu_item(Some(me), menu, "-");
        }
        self.tg_menu_items(app, menu, &pane);
        let close = app.create_menu_item(
            Some(me),
            menu,
            &format!("&Close {}", pane.caption.replace('&', "&&")),
        );
        let sheet = pane.sheet;
        app[close].on_click.set(move |app, _, _| {
            app.defer_until_back(me, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.close_pane_of(app, sheet));
            });
        });
        // The IDE is the form (and is taken out of the app while this runs:
        // `parent_form` walks up through it and finds nothing, so no menu ever showed).
        let at = app.client_to_form(pc, if keyboard { Point::new(0, 0) } else { pos });
        self.layout.menu_popups += 1;
        app.popup(menu, me, at, Some(pc));
    }

    /// An editor tab's context menu: Close and its variants, the file's
    /// path, the file manager.  The tab under the mouse becomes the active
    /// one first, and the commands (Files') act on it.
    pub fn editor_tab_menu(&mut self, app: &mut App, pc: ComponentId, pos: Point) {
        let me = self.me();
        let strip = Handle::<PageControl>::from_id(pc);
        let tabs = app[strip].tab_list(app);
        let keyboard = pos.x < 0 && pos.y < 0;
        let sheet = if keyboard {
            app[strip].active_page()
        } else {
            let o = app[strip].client_origin();
            let i = app[strip].index_of_tab_at(app, pos.x + o.x, pos.y + o.y);
            usize::try_from(i)
                .ok()
                .and_then(|i| tabs.get(i))
                .map(|t| t.0)
        };
        // Only the code tabs have the menu (the designer's pages stay).
        let Some(i) = sheet.and_then(|s| self.docs.iter().position(|d| d.page.id() == s)) else {
            return;
        };
        let page = self.docs[i].page.id();
        app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(page)));
        let menu = match self.layout.editor_menu.filter(|m| app.exists(*m)) {
            Some(m) => {
                for i in app.menu_items(m) {
                    app.destroy(i);
                }
                m
            }
            None => {
                let m = app.create::<PopupMenu>(Some(me)).id();
                self.layout.editor_menu = Some(m);
                m
            }
        };
        let last = self.docs.len() == 1;
        let (pinned, preview) = (self.docs[i].pinned, self.docs[i].preview);
        let items: [(&str, Option<&'static str>, bool); 15] = [
            ("&Close", Some("tab:close"), true),
            ("Close &Others", Some("Files.CloseOthers"), !last),
            ("Close to the &Right", Some("Files.CloseRight"), true),
            ("Close &Saved", Some("Files.CloseSaved"), true),
            ("Close A&ll", Some("tab:all"), true),
            ("-", None, true),
            (
                if pinned { "&Unpin" } else { "P&in" },
                Some(if pinned {
                    "Files.UnpinTab"
                } else {
                    "Files.PinTab"
                }),
                true,
            ),
            ("&Keep Open", Some("Files.KeepOpen"), preview),
            ("Split Editor Ri&ght", Some("Files.SplitRight"), true),
            ("Split Editor &Down", Some("Files.SplitDown"), true),
            ("Move to &Next Group", Some("Files.MoveToNextGroup"), true),
            ("-", None, true),
            ("Copy &Path", Some("Files.CopyPath"), true),
            ("Copy Relati&ve Path", Some("Files.CopyRelativePath"), true),
            ("Re&veal in File Manager", Some("Files.Reveal"), true),
        ];
        for (caption, command, enabled) in items {
            // The command's key after its caption, as the other menus show it (Ctrl+F4 closes a tab).
            let cmd = command.map(|c| match c {
                "tab:close" => IdeCommand::CloseTab,
                "tab:all" => IdeCommand::CloseAll,
                id => IdeCommand::Ext(ExtCommand(id)),
            });
            let key = cmd.map(|c| self.shortcut_of(c)).filter(|k| k.key.is_some());
            let item = app.create_menu_item(
                Some(me),
                menu,
                &key.map_or_else(|| caption.to_string(), |k| format!("{caption}\t{k}")),
            );
            let Some(command) = command else { continue };
            app[item].set_enabled(enabled);
            app[item].on_click.set(move |app, _, _| {
                app.with_taken_as::<Ide, _>(me, |app, ide| match command {
                    "tab:close" => {
                        if let Some(i) = ide.active_doc(app) {
                            ide.close_doc(app, i, true);
                        }
                    }
                    "tab:all" => ide.execute(app, IdeCommand::CloseAll),
                    id => ide.run_feature_command(app, id),
                });
            });
        }
        let at = app.client_to_form(pc, if keyboard { Point::new(0, 0) } else { pos });
        self.layout.menu_popups += 1;
        app.popup(menu, me, at, Some(pc));
    }

    // ---- modes ----------------------------------------------------------------------------

    /// Switches the window layout: a debug session's panes come with
    /// [`LayoutMode::Debug`] and go with [`LayoutMode::Edit`].  The layout
    /// left is remembered for the next time.
    pub fn set_layout_mode(&mut self, app: &mut App, mode: LayoutMode) {
        // Not while the assistant works (its panes stay as the user left them).
        if mode == self.layout.mode || self.assistant_holds_ui(app) {
            return;
        }
        self.end_pane_drag(app, None);
        self.save_layout(app);
        self.layout.mode = mode;
        // The mode's own places and tabs' order.
        self.apply_pane_places(app);
        let l = self.mode_layout(mode);
        self.apply_mode_layout(app, &l, true);
    }

    /// A mode's layout as saved, or its default.
    pub fn mode_layout(&self, mode: LayoutMode) -> ModeLayout {
        let get = |k: &str| {
            self.settings
                .features
                .get(&format!("layout.{}.{k}", mode.key()))
                .map(str::to_string)
        };
        let list = |v: Option<String>| {
            v.map(|s| {
                s.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        };
        let (visible, hidden) = (list(get("visible")), list(get("hidden")));
        let mut l = ModeLayout {
            visible: Vec::new(),
            hidden: Vec::new(),
            active: get("active").filter(|s| !s.is_empty()),
            bottom_shown: get("bottom").map_or(mode == LayoutMode::Debug, |v| v == "shown"),
            sizes: get("sizes")
                .map(|s| PaneSizes::parse(&s))
                .unwrap_or_default(),
        };
        if l.sizes.bottom <= 0 {
            l.sizes.bottom = if mode == LayoutMode::Debug {
                DEBUG_BOTTOM
            } else {
                EDIT_BOTTOM
            };
        }
        for p in &self.layout.panes {
            let shown = if visible.contains(&p.id) {
                true
            } else if hidden.contains(&p.id) {
                false
            } else {
                Self::default_visible(mode, p)
            };
            if shown {
                l.visible.push(p.id.clone())
            } else {
                l.hidden.push(p.id.clone())
            }
        }
        if l.active.is_none() {
            l.active = Some(
                if mode == LayoutMode::Debug {
                    "debug.console"
                } else {
                    "messages"
                }
                .to_string(),
            );
        }
        l
    }

    /// Whether a pane is shown in a mode's layout before it was changed.
    pub fn default_visible(mode: LayoutMode, p: &Pane) -> bool {
        match (mode, p.mode) {
            (_, PaneMode::OnDemand) => false,
            (LayoutMode::Edit, PaneMode::Always) => true,
            (LayoutMode::Edit, PaneMode::Debug) => false,
            (LayoutMode::Debug, PaneMode::Debug) => true,
            // While debugging the bottom pane is the debugger's, with the
            // program's output and the build's messages.
            (LayoutMode::Debug, PaneMode::Always) => {
                p.place != PagePlace::Bottom || p.id == "messages" || p.id == "output"
            }
        }
    }

    /// The layout as it is on screen.
    pub fn current_layout(&self, app: &App) -> ModeLayout {
        let mut l = ModeLayout::default();
        for p in &self.layout.panes {
            if app
                .get::<TabSheet>(p.sheet)
                .is_some_and(|s| s.tab_visible())
            {
                l.visible.push(p.id.clone())
            } else {
                l.hidden.push(p.id.clone())
            }
        }
        let active = self
            .default_bottom_strip()
            .and_then(|pc| app[pc].active_page());
        l.active = self
            .layout
            .panes
            .iter()
            .find(|p| Some(p.sheet) == active)
            .map(|p| p.id.clone());
        l.bottom_shown = self
            .messages_pane
            .and_then(|p| app.control(p.id()))
            .is_some_and(|c| c.ctl().visible());
        // Sizes are kept at 100%: saved in screen pixels they grew by the UI scale at every start.
        let un = |v: i32| {
            (v * 100 + crate::a11y::scale::current() / 2) / crate::a11y::scale::current().max(1)
        };
        let w = |id: Option<ComponentId>| {
            id.and_then(|i| app.control(i))
                .map_or(0, |c| un(c.ctl().width()))
        };
        let h = |id: Option<ComponentId>| {
            id.and_then(|i| app.control(i))
                .filter(|c| c.ctl().visible())
                .map_or(0, |c| un(c.ctl().height()))
        };
        l.sizes = PaneSizes {
            bottom: self
                .messages_pane
                .and_then(|p| app.control(p.id()))
                .map_or(0, |c| un(c.ctl().height())),
            left: w(self.layout.left_panel),
            right: w(self.layout.right_panel),
            left_dock: self.upper_dock_height(
                app,
                false,
                h(self.features.left_dock.map(|p| p.id())),
                &un,
            ),
            right_dock: self.upper_dock_height(
                app,
                true,
                h(self.features.right_dock.map(|p| p.id())),
                &un,
            ),
        };
        l
    }

    /// The height to keep of a column's upper dock: its own, or (while it fills the column because
    /// the lower dock is closed) the one it had.
    pub fn upper_dock_height(
        &self,
        app: &App,
        right: bool,
        own: i32,
        un: &dyn Fn(i32) -> i32,
    ) -> i32 {
        let (up, low) = if right {
            (self.features.right_dock, self.features.right_low)
        } else {
            (self.features.left_dock, self.features.left_low)
        };
        let fills = up
            .and_then(|u| app.control(u.id()))
            .is_some_and(|c| c.ctl().align() == Align::Client);
        if low.is_some() && fills {
            un(self.layout.col_h[right as usize])
        } else {
            own
        }
    }

    /// Puts layout `l` on screen; `open` opens the bottom pane as the
    /// layout had it (a mode switch), else leaves it as it is.
    pub fn apply_mode_layout(&mut self, app: &mut App, l: &ModeLayout, open: bool) {
        // A maximized tool window gives the layout back first.
        self.restore_pane_max(app);
        for p in self.layout.panes.clone() {
            let on = l.visible.contains(&p.id);
            if let Some(s) = app.get_mut::<TabSheet>(p.sheet)
                && s.tab_visible() != on
            {
                s.set_tab_visible(on);
            }
        }
        // Groups with no tab showing go.
        self.tg_prune(app);
        for place in ALL_PLACES {
            let strips = if place == PagePlace::Bottom {
                self.bottom_strips()
            } else {
                self.page_control_of(place).into_iter().collect()
            };
            for pc in strips {
                let tabs: Vec<ComponentId> =
                    app[pc].tab_list(app).into_iter().map(|t| t.0).collect();
                if place != PagePlace::Bottom {
                    self.show_place(app, place, !tabs.is_empty());
                }
                let wanted = if place == PagePlace::Bottom {
                    l.active
                        .as_deref()
                        .and_then(|a| self.layout.panes.iter().find(|p| p.id == a))
                        .map(|p| p.sheet)
                        .filter(|s| tabs.contains(s))
                } else {
                    None
                };
                let active = app[pc].active_page();
                let next = wanted
                    .or(active.filter(|a| tabs.contains(a)))
                    .or(tabs.first().copied());
                if next != active {
                    app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, next));
                }
            }
        }
        let s = l.sizes;
        let set =
            |app: &mut App, id: Option<ComponentId>, v: i32, lo: i32, hi: i32, width: bool| {
                if v <= 0 {
                    return;
                }
                let scaled = id.is_some_and(crate::a11y::scale::geometry_scaled);
                if let Some(c) = id.and_then(|i| app.control_mut(i)) {
                    // Sizes are kept at 100%: a control the scale pass has not reached yet is scaled by it.
                    let v = if scaled { crate::a11y::scale::px(v) } else { v };
                    let v = v.clamp(lo, hi.max(lo));
                    if width {
                        c.ctl_mut().set_width(v)
                    } else {
                        c.ctl_mut().set_height(v)
                    }
                }
            };
        let (fw, fh) = (self.form.ctl.width(), self.form.ctl.height());
        set(
            app,
            self.messages_pane.map(|p| p.id()),
            s.bottom,
            60,
            fh - 260,
            false,
        );
        set(app, self.layout.left_panel, s.left, 120, fw / 3, true);
        set(app, self.layout.right_panel, s.right, 120, fw / 3, true);
        set(
            app,
            self.features.left_dock.map(|p| p.id()),
            s.left_dock,
            60,
            fh - 300,
            false,
        );
        set(
            app,
            self.features.right_dock.map(|p| p.id()),
            s.right_dock,
            60,
            fh - 300,
            false,
        );
        self.fit_terminal(app);
        let bottom_tabs = self.tg_any_tabs(app);
        if open {
            self.set_messages_visible(app, l.bottom_shown && bottom_tabs);
        } else if !bottom_tabs {
            self.set_messages_visible(app, false);
        }
        self.refresh_tool_window_checks(app);
    }

    /// On the terminal: the columns' widths follow the screen's (a share of it, and a column
    /// that leaves the editor too narrow collapses).  The GUI is left as it is.
    pub fn fit_terminal(&mut self, app: &mut App) {
        let Some(cell) = app.widgetset().cell_size() else {
            return;
        };
        if self.layout.zen.is_some() || self.layout.pmax.is_some() {
            return;
        }
        let widths = terminal_columns(self.form.ctl.width() / cell.cx.max(1));
        let rows = terminal_bottom_rows(self.form.ctl.height() / cell.cy.max(1));
        if let Some(c) = self.messages_pane.and_then(|p| app.control_mut(p.id()))
            && c.ctl().height() != rows * cell.cy
        {
            c.ctl_mut().set_height(rows * cell.cy);
        }
        for (k, (col, cells)) in [self.layout.left_panel, self.layout.right_panel]
            .into_iter()
            .zip([widths.0, widths.1])
            .enumerate()
        {
            self.layout.collapsed[k] = cells == 0;
            if let Some(c) = col.and_then(|i| app.control_mut(i)) {
                if cells > 0 && c.ctl().width() != cells * cell.cx {
                    c.ctl_mut().set_width(cells * cell.cx);
                }
                if cells == 0 && c.ctl().visible() {
                    c.ctl_mut().set_visible(false);
                }
            }
            if cells == 0 {
                let outer = [self.layout.left_outer, self.layout.right_outer][k];
                if let Some(c) = outer.and_then(|i| app.control_mut(i)) {
                    c.ctl_mut().set_visible(false);
                }
            } else {
                self.refit_column(app, k == 1);
            }
        }
    }

    /// The checks of View > Tool Windows.
    pub fn refresh_tool_window_checks(&mut self, app: &mut App) {
        for p in self.layout.panes.clone() {
            let on = self.pane_visible(app, &p.id);
            let Some(item) = p.item else { continue };
            match app.get_mut::<MenuItem>(item) {
                Some(m) => {
                    if m.checked() != on {
                        m.set_checked(on);
                    }
                }
                // The item being clicked: once it is back.
                None => app.defer_until_back(item, move |app| {
                    if let Some(m) = app.get_mut::<MenuItem>(item) {
                        m.set_checked(on);
                    }
                }),
            }
        }
    }

    /// A pane was shown or hidden: the menu's checks, and the layout saved.
    pub fn layout_changed(&mut self, app: &mut App) {
        self.refresh_tool_window_checks(app);
        self.save_layout(app);
    }

    /// Writes the current mode's layout into the settings (and the file).
    pub fn save_layout(&mut self, app: &mut App) {
        // Zen mode hides everything for a while: that is not the layout to keep.
        if self.layout.panes.is_empty() || self.layout.zen.is_some() || self.layout.pmax.is_some() {
            return;
        }
        let l = self.current_layout(app);
        let m = self.layout.mode.key();
        let f = &mut self.settings.features;
        f.set(&format!("layout.{m}.visible"), l.visible.join(","));
        f.set(&format!("layout.{m}.hidden"), l.hidden.join(","));
        f.set(&format!("layout.{m}.active"), l.active.unwrap_or_default());
        f.set(
            &format!("layout.{m}.bottom"),
            if l.bottom_shown { "shown" } else { "hidden" },
        );
        // The terminal fits the columns to its width: those sizes are not the GUI's.
        if app.widgetset().cell_size().is_none() {
            f.set(&format!("layout.{m}.sizes"), l.sizes.to_text());
        }
        self.tg_save(app);
        self.save_settings(app);
    }

    /// The settings were read (the program's settings file): the layout
    /// they keep.
    pub fn apply_saved_layout(&mut self, app: &mut App) {
        if self.layout.panes.is_empty() {
            return;
        }
        self.apply_pane_places(app);
        let l = self.mode_layout(self.layout.mode);
        self.apply_mode_layout(app, &l, true);
    }

    /// The dock columns and splitters Zen mode hides (empty when it is off).
    pub fn zen_docks(&self) -> Vec<ComponentId> {
        self.layout
            .zen
            .as_ref()
            .map(|z| z.docks.iter().map(|d| d.0).collect())
            .unwrap_or_default()
    }

    /// Zen mode is on.
    pub fn zen_mode(&self) -> bool {
        self.layout.zen.as_ref().is_some_and(|z| !z.editor_only)
    }

    /// View > Zen Mode: only the editor and the menu (the docks, the bottom pane, the tool bar and
    /// the status bar are hidden, the window maximized) until it is toggled again.
    pub fn set_zen_mode(&mut self, app: &mut App, on: bool) {
        if on == self.zen_mode() {
            return;
        }
        if on {
            // Maximize Editor gives way: Zen hides more.
            self.set_editor_maximized(app, None, false);
            self.restore_pane_max(app);
        }
        self.set_hidden_layout(app, on, false);
    }

    /// Hides (`on`) or brings back everything that Zen mode (`editor_only` false) or Maximize
    /// Editor (`editor_only` true: the menu, tool bar and status bar and the window stay) hides.
    pub fn set_hidden_layout(&mut self, app: &mut App, on: bool, editor_only: bool) {
        let vis = |app: &App, c: Option<ComponentId>| {
            c.and_then(|i| app.control(i))
                .is_some_and(|c| c.ctl().visible())
        };
        if on {
            self.end_pane_drag(app, None);
            self.save_layout(app);
            let tool_groups = self.tg_snapshot(app);
            let saved = ZenSaved {
                layout: self.current_layout(app),
                tool_groups,
                toolbar: vis(app, self.toolbar.map(|t| t.id())),
                status: vis(app, self.status.map(|s| s.id())),
                maximized: self.form.window_state() == WindowState::Maximized,
                docks: self
                    .dock_controls(app)
                    .into_iter()
                    .map(|c| (c, vis(app, Some(c))))
                    .collect(),
                bounds: self
                    .dock_controls(app)
                    .into_iter()
                    .flat_map(|d| {
                        std::iter::once(d).chain(
                            app.control(d)
                                .map(|c| c.ctl().children().to_vec())
                                .unwrap_or_default(),
                        )
                    })
                    .filter_map(|c| app.control(c).map(|k| (c, k.ctl().bounds())))
                    .collect(),
                editor_only,
                groups: Vec::new(),
            };
            let hide = ModeLayout {
                hidden: self.layout.panes.iter().map(|p| p.id.clone()).collect(),
                ..ModeLayout::default()
            };
            self.layout.zen = Some(saved);
            self.apply_mode_layout(app, &hide, true);
            if !editor_only {
                if let Some(t) = self.toolbar {
                    app[t].ctl.set_visible(false);
                }
                if let Some(s) = self.status {
                    app[s].ctl.set_visible(false);
                }
            }
            let docks: Vec<ComponentId> = self
                .layout
                .zen
                .as_ref()
                .map(|z| z.docks.iter().map(|d| d.0).collect())
                .unwrap_or_default();
            for d in docks {
                if let Some(c) = app.control_mut(d) {
                    c.ctl_mut().set_visible(false);
                }
            }
            if !editor_only {
                self.form.set_window_state(WindowState::Maximized);
            }
            self.relayout_after_zen(app);
        } else if let Some(saved) = self.layout.zen.take() {
            // The docks first: sizes set on hidden docks are lost when they are laid out again.
            for (d, was) in &saved.docks {
                if let Some(c) = app.control_mut(*d) {
                    c.ctl_mut().set_visible(*was);
                }
            }
            if let Some(t) = self.toolbar {
                app[t].ctl.set_visible(saved.toolbar);
            }
            if let Some(s) = self.status {
                app[s].ctl.set_visible(saved.status);
            }
            self.apply_mode_layout(app, &saved.layout, true);
            if let Some(l) = &saved.tool_groups {
                self.tg_reapply(app, l);
            }
            for (c, r) in &saved.bounds {
                if let Some(c) = app.control_mut(*c)
                    && c.ctl().bounds() != *r
                {
                    c.ctl_mut().set_bounds_rect(*r);
                }
            }
            if !saved.maximized && !saved.editor_only {
                self.form.set_window_state(WindowState::Normal);
            }
            self.relayout_after_zen(app);
        }
    }

    /// The dock columns, their inner splitters and the splitters between the docks and the editor
    /// (the form's own `Splitter` children), which Zen mode and Maximize Editor hide.
    pub fn dock_controls(&self, app: &App) -> Vec<ComponentId> {
        let mut all: Vec<ComponentId> = [
            self.layout.left_panel,
            self.layout.right_panel,
            self.layout.left_split,
            self.layout.right_split,
        ]
        .into_iter()
        .flatten()
        .collect();
        // The form is this very object: its children are read from it.
        for &k in self.form.ctl.children() {
            if app.get_dyn(k).is_some_and(|c| c.class_name() == "Splitter") && !all.contains(&k) {
                all.push(k);
            }
        }
        all
    }

    /// Hidden controls leave their places empty until the form lays itself out again.
    /// Shows or hides the toolbar (the View > Toolbar setting); while Zen or a maximized pane has it hidden, the
    /// layout restores it as it was.
    pub fn set_toolbar_visible(&mut self, app: &mut App, on: bool) {
        let Some(t) = self.toolbar else { return };
        if self.layout.zen.is_none() && self.layout.pmax.is_none() && app[t].ctl.visible() != on {
            app[t].ctl.set_visible(on);
            self.relayout_after_zen(app);
        }
    }

    pub fn relayout_after_zen(&mut self, app: &mut App) {
        self.form
            .ctl
            .mark_dirty(ccl::controls::Dirty::LAYOUT | ccl::controls::Dirty::PAINT);
        let mut parents: Vec<ComponentId> = [
            self.toolbar.map(|t| t.id()),
            self.status.map(|s| s.id()),
            self.layout.left_panel,
            self.layout.right_panel,
        ]
        .into_iter()
        .flatten()
        .filter_map(|c| app.control(c).and_then(|c| c.ctl().parent()))
        .collect();
        // The docks' own children (the splitter between the Structure and the Object Inspector) too.
        parents.extend(
            [self.layout.left_panel, self.layout.right_panel]
                .into_iter()
                .flatten(),
        );
        for p in parents {
            if let Some(c) = app.control_mut(p) {
                c.ctl_mut()
                    .mark_dirty(ccl::controls::Dirty::LAYOUT | ccl::controls::Dirty::PAINT);
            }
        }
    }

    /// Restores the default layouts (View > Reset Window Layout).
    pub fn reset_layout(&mut self, app: &mut App) {
        for m in ["edit", "debug"] {
            for k in [
                "visible", "hidden", "active", "bottom", "sizes", "places", "order", "dock",
            ] {
                self.settings.features.set(&format!("layout.{m}.{k}"), "");
            }
        }
        self.settings.features.set(PLACES, "");
        // The editor groups too: one group again, the designer's pages home in it.
        self.code_beside = false;
        if self.group_count() > 1 {
            self.join_editor_groups(app);
        }
        self.apply_pane_places(app);
        let l = self.mode_layout(self.layout.mode);
        self.apply_mode_layout(app, &l, true);
        self.save_settings(app);
        self.set_status(app, "The window layout is back to its defaults.");
    }

    /// A page of the bottom pane is being shown (Messages, Output...): its
    /// pane is shown too.
    pub fn reveal_bottom_sheet(&mut self, app: &mut App, sheet: ComponentId) {
        if let Some(id) = self
            .layout
            .panes
            .iter()
            .find(|p| p.sheet == sheet)
            .map(|p| p.id.clone())
            && !self.pane_visible(app, &id)
        {
            app[Handle::<TabSheet>::from_id(sheet)].set_tab_visible(true);
            self.layout_changed(app);
        }
    }

    /// A page added at run time ([`Ide::add_bottom_page`]): an on-demand
    /// pane, shown.
    pub fn add_runtime_pane(&mut self, app: &mut App, sheet: ComponentId, caption: &str) {
        let id = format!("page.{}", self.layout.panes.len());
        self.layout.panes.push(Pane {
            id,
            caption: caption.to_string(),
            place: PagePlace::Bottom,
            home: PagePlace::Bottom,
            sheet,
            mode: PaneMode::OnDemand,
            command: None,
            item: None,
        });
        self.refresh_tool_window_checks(app);
    }
}

/// The access key letter of each caption, as the index of its character:
/// every caption gets a different letter that is not in `used` (lower
/// case), the first letter of a word preferred.  The letters are chosen
/// together (a maximum matching), so an item whose letters were taken by
/// others earlier does not end up without; `None` only when that is
/// impossible.
pub fn assign_access_keys(captions: &[&str], used: &[char]) -> Vec<Option<usize>> {
    let cands: Vec<Vec<(char, usize)>> = captions
        .iter()
        .map(|cap| {
            let chars: Vec<char> = cap.chars().collect();
            let starts = chars
                .iter()
                .enumerate()
                .filter(|(i, c)| {
                    c.is_alphanumeric() && (*i == 0 || !chars[i - 1].is_alphanumeric())
                })
                .map(|(i, _)| i);
            let rest = chars
                .iter()
                .enumerate()
                .filter(|(_, c)| c.is_alphanumeric())
                .map(|(i, _)| i);
            let mut out: Vec<(char, usize)> = Vec::new();
            for i in starts.chain(rest) {
                let c = chars[i].to_ascii_lowercase();
                if !used.contains(&c) && !out.iter().any(|(o, _)| *o == c) {
                    out.push((c, i));
                }
            }
            out
        })
        .collect();
    fn assign(
        i: usize,
        cands: &[Vec<(char, usize)>],
        owner: &mut Vec<(char, usize)>,
        seen: &mut Vec<char>,
    ) -> bool {
        // A free letter first.
        if let Some(&(c, _)) = cands[i]
            .iter()
            .find(|(c, _)| !owner.iter().any(|(l, _)| l == c))
        {
            owner.retain(|(_, who)| *who != i);
            owner.push((c, i));
            return true;
        }
        // Else a letter another item can give up for one of its own.
        for &(c, _) in &cands[i] {
            if seen.contains(&c) {
                continue;
            }
            seen.push(c);
            let Some(j) = owner.iter().find(|(l, _)| *l == c).map(|(_, who)| *who) else {
                continue;
            };
            if assign(j, cands, owner, seen) {
                owner.retain(|(l, who)| *l != c && *who != i);
                owner.push((c, i));
                return true;
            }
        }
        false
    }
    let mut owner: Vec<(char, usize)> = Vec::new();
    for i in 0..captions.len() {
        assign(i, &cands, &mut owner, &mut Vec::new());
    }
    (0..captions.len())
        .map(|i| {
            cands[i]
                .iter()
                .find(|(c, _)| owner.contains(&(*c, i)))
                .map(|(_, at)| *at)
        })
        .collect()
}

/// `caption` as a menu caption: `&` before the character at `key_at`, and
/// a literal `&` escaped.
pub fn caption_with_access_key(caption: &str, key_at: Option<usize>) -> String {
    let mut out = String::new();
    for (i, c) in caption.chars().enumerate() {
        if Some(i) == key_at {
            out.push('&');
        }
        if c == '&' {
            out.push('&');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod access_key_tests {
    use super::{assign_access_keys, caption_with_access_key};

    fn keyed(captions: &[&str], used: &[char]) -> Vec<String> {
        assign_access_keys(captions, used)
            .into_iter()
            .zip(captions)
            .map(|(k, c)| caption_with_access_key(c, k))
            .collect()
    }

    #[test]
    fn access_keys_prefer_word_starts_and_are_different() {
        assert_eq!(
            keyed(&["Source Control", "Form Preview", "Form Panel"], &['s']),
            ["Source &Control", "&Form Preview", "Form &Panel"]
        );
        assert_eq!(keyed(&["R&D"], &[]), ["&R&&D"]);
        // With every letter taken an item stays without a key.
        assert_eq!(keyed(&["Fo"], &['f', 'o']), ["Fo"]);
    }

    #[test]
    fn an_item_whose_letters_were_taken_gets_one_by_the_others_moving() {
        // "Ab" first takes 'a'; "A" needs 'a': "Ab" moves to 'b'.
        assert_eq!(keyed(&["Ab", "A"], &[]), ["A&b", "&A"]);
        // Letters of the same words, as the Tool Windows menu has them: all get a different one.
        let caps = [
            "Messages",
            "Output",
            "Search Results",
            "Structure",
            "Database",
            "Projects",
            "Source Control",
            "Form Preview",
            "Git",
        ];
        let keys = assign_access_keys(&caps, &['x', 'k']);
        assert!(keys.iter().all(Option::is_some), "{keys:?}");
        let letters: Vec<char> = keys
            .iter()
            .zip(&caps)
            .map(|(k, c)| c.chars().nth(k.unwrap()).unwrap().to_ascii_lowercase())
            .collect();
        let mut sorted = letters.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), letters.len(), "{letters:?}");
    }

    #[test]
    fn the_real_tool_windows_captions_all_get_a_key() {
        // View > Tool Windows (the submenu "&Debug Windows" and the feature's "Database E&xplorer" have d and x).
        let top = [
            "Messages",
            "Problems",
            "Output",
            "Search Results",
            "AI Assistant",
            "Test Explorer",
            "Git",
            "Terminal",
            "Profiler",
            "Coverage",
            "References",
            "Structure",
            "Outline",
            "Projects",
            "Source Control",
            "Form Preview",
        ];
        let debug = [
            "Debug Console",
            "Locals",
            "Watches",
            "Call Stack",
            "Breakpoints",
            "Threads",
            "Modules",
            "Memory",
        ];
        for (caps, used) in [(&top[..], vec!['d', 'x']), (&debug[..], Vec::new())] {
            let keys = assign_access_keys(caps, &used);
            let letters: Vec<Option<char>> = keys
                .iter()
                .zip(caps)
                .map(|(k, c)| k.map(|k| c.chars().nth(k).unwrap().to_ascii_lowercase()))
                .collect();
            assert!(
                letters.iter().all(Option::is_some),
                "{:?}",
                caps.iter().zip(&letters).collect::<Vec<_>>()
            );
            let mut l: Vec<char> = letters.iter().flatten().copied().collect();
            l.sort();
            l.dedup();
            assert_eq!(l.len(), caps.len(), "{letters:?}");
        }
    }
}
