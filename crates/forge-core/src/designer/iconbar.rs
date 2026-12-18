//! The IDE's one icon tool bar: a row of image buttons (bundled Lucide
//! icons, re-rendered for the style's colors and the DPI) with a
//! descriptive tooltip each, grouped by separators, grayed while their
//! command is unavailable, and an overflow chevron when the bar is too
//! narrow.  Panels use it instead of rows of text buttons.
//!
//! ```ignore
//! let bar = iconbar::icon_bar(app, me, parent, "Sql", vec![
//!     iconbar::tool("run", "play", "Run", "Ctrl+Alt+Enter", "Run the statement at the caret").cmd(RUN),
//!     iconbar::SEP,
//!     iconbar::tool("auto", "zap", "Auto-commit", "", "Commit after every statement").toggle(),
//! ]);
//! bar.on(app, "auto", move |app| { /* ... */ });
//! bar.set_enabled(app, "run", false);
//! ```
//!
//! Every button is a named `ToolButton` (`<prefix>_<name>`) owned by the IDE,
//! so tests find it with `bar.button(app, "run")` (the bar's own lookup: names repeat between tabs), and click it
//! with `app.click(id)`.  Real text buttons stay for a dialog's OK / Cancel.

use ccl::app::App;
use ccl::comctrls::{ToolBar, ToolButton, ToolButtonStyle};
use ccl::component::ComponentId;
use ccl::types::*;

use std::cell::Cell;

/// What a click on a button with a command does: the shell registers it (`set_dispatch`) with `ide.execute(Ext(cmd))`.
pub type Dispatch = fn(&mut App, ComponentId, &'static str);

thread_local! {
    static DISPATCH: Cell<Option<Dispatch>> = const { Cell::new(None) };
}

/// Sets what a click on a command button runs (the IDE shell does this when it opens).
pub fn set_dispatch(f: Dispatch) {
    DISPATCH.with(|d| d.set(Some(f)));
}

/// One entry of an icon bar: a [`tool`] button or a [`SEP`]arator.
pub enum Item {
    Tool(Spec),
    Sep,
}

/// A group separator.
pub const SEP: Item = Item::Sep;

/// What a button is (see [`tool`]).
pub struct Spec {
    name: &'static str,
    icon: String,
    label: String,
    keys: String,
    tip: String,
    toggle: bool,
    cmd: Option<&'static str>,
    reserve: String,
}

/// A button: `name` (the id tests use), a bundled `icon` (`"play"`, an
/// optional `|color` as in `IconName`), the command's short `label`
/// ("Run"), its `keys` ("Ctrl+Alt+Enter", or "") and the one-line `tip`
/// of what it does.  The tooltip reads `Run (Ctrl+Alt+Enter): Run the ...`.
pub fn tool(
    name: &'static str,
    icon: impl Into<String>,
    label: impl Into<String>,
    keys: impl Into<String>,
    tip: impl Into<String>,
) -> Item {
    Item::Tool(Spec {
        name,
        icon: icon.into(),
        label: label.into(),
        keys: keys.into(),
        tip: tip.into(),
        toggle: false,
        cmd: None,
        reserve: String::new(),
    })
}

impl Item {
    /// Clicking runs the feature command `cmd` (`ide.execute(Ext(cmd))`).
    pub fn cmd(mut self, cmd: &'static str) -> Item {
        if let Item::Tool(s) = &mut self {
            s.cmd = Some(cmd);
        }
        self
    }
    /// On a character canvas (where a button is as wide as its label) keep room for `label`: a button that is
    /// retargeted to a longer label stays where it is.
    pub fn reserve(mut self, label: &str) -> Item {
        if let Item::Tool(s) = &mut self {
            s.reserve = label.to_string();
        }
        self
    }
    /// A two-state button: it stays down while on ([`IconBar::set_down`]).
    pub fn toggle(mut self) -> Item {
        if let Item::Tool(s) = &mut self {
            s.toggle = true;
        }
        self
    }
}

/// The tooltip text: `Label (Keys): what it does`.
pub fn tooltip(label: &str, keys: &str, tip: &str) -> String {
    let label = label.replace('&', "");
    let mut s = label;
    if !keys.is_empty() {
        s.push_str(&format!(" ({keys})"));
    }
    if !tip.is_empty() {
        s.push_str(": ");
        s.push_str(tip);
    }
    s
}

/// Pixel size of a button.
pub const BUTTON: i32 = 26;
/// Height of a top-aligned bar.
pub const HEIGHT: i32 = 30;

/// The bar's height at the UI size (a bar the Options layout places itself;
/// elsewhere `a11y::scale` scales the geometry).
pub fn height() -> i32 {
    crate::a11y::scale::px(HEIGHT)
}

/// The Lucide icon of a built-in command glyph (`"run"`), which the main
/// tool bar draws in the theme's colors at the UI size; `None`: no icon of
/// that name, the bitmap glyph stays.
pub fn command_icon(glyph: &str) -> Option<&'static str> {
    Some(match glyph {
        "new" => "file-plus",
        "open" => "folder-open",
        "save" => "save",
        "save_all" => "save-all",
        "undo" => "undo-2",
        "redo" => "redo-2",
        "cut" => "scissors",
        "copy" => "copy",
        "paste" => "clipboard-paste",
        "delete" => "trash",
        "align_left" => "align-start-vertical",
        "align_top" => "align-start-horizontal",
        "same_width" => "unfold-horizontal",
        "same_height" => "unfold-vertical",
        "bring_front" => "bring-to-front",
        "send_back" => "send-to-back",
        "grid" => "grid-3x3",
        "snap" => "magnet",
        "anchor" => "anchor",
        "live_data" | "database" => "database",
        "inlay_hints" => "lightbulb",
        "borrow_explainer" => "route",
        "ownership_view" => "footprints",
        "run" | "play" => "play",
        "stop" => "square",
        "open_external" => "external-link",
        "debug" => "bug",
        "pause" => "pause",
        "restart" => "rotate-ccw",
        "step_over" => "step-forward",
        "step_into" => "arrow-down-to-line",
        "step_out" => "arrow-up-from-line",
        "breakpoint" => "circle-dot",
        "terminal" => "terminal",
        "form_preview" => "eye",
        "search" => "search",
        _ => return None,
    })
}

/// A made icon bar.
#[derive(Clone, Debug)]
pub struct IconBar {
    /// The `ToolBar` (align Top, height [`HEIGHT`]; change with `app[bar.bar].ctl`).
    pub bar: ComponentId,
    /// The width the bar needs to show every button (to fit it beside other controls).
    pub width: i32,
    buttons: Vec<(&'static str, ComponentId)>,
}

/// Makes a bar of `items` in `parent`, owned by the IDE `ide`.  `prefix`
/// starts the component names (`<prefix>_<name>`; a panel made several times repeats them).
pub fn icon_bar(
    app: &mut App,
    ide: ComponentId,
    parent: ComponentId,
    prefix: &str,
    items: Vec<Item>,
) -> IconBar {
    ccl::icons::register_all();
    let bar = app.create_control::<ToolBar>(Some(ide), parent);
    {
        let tb = &mut app[bar];
        tb.button_width = BUTTON;
        tb.button_height = BUTTON;
        tb.ctl.set_align(Align::Top);
        tb.ctl.set_height(HEIGHT);
        tb.set_wrapable(false);
        tb.set_flat(true);
    }
    app[bar].ctl.base.set_name(format!("{prefix}_bar"));
    let mut width = 4;
    let mut buttons = Vec::new();
    for item in items {
        let name = match &item {
            Item::Tool(s) => format!("{prefix}_{}", s.name),
            Item::Sep => String::new(),
        };
        let b = app.create_named::<ToolButton>(Some(ide), &name);
        app.set_parent(b.id(), Some(bar.id()));
        match item {
            Item::Sep => {
                app[b].style = ToolButtonStyle::Divider;
                width += 8;
            }
            Item::Tool(s) => {
                width += BUTTON;
                buttons.push((s.name, b.id()));
                let tip = tooltip(&s.label, &s.keys, &s.tip);
                let tb = &mut app[b];
                tb.set_icon_name(&s.icon);
                tb.set_caption(s.label.replace('&', ""));
                tb.ctl.set_hint(tip);
                tb.ctl.set_show_hint(true);
                tb.label_reserve = s.reserve.clone();
                if s.toggle {
                    tb.style = ToolButtonStyle::Check;
                }
                if let Some(cmd) = s.cmd {
                    tb.ctl.on_click.set(move |app, _, _| {
                        if let Some(d) = DISPATCH.with(Cell::get) {
                            d(app, ide, cmd);
                        }
                    });
                }
            }
        }
    }
    // A character canvas draws each button as wide as its label: the pixel sum above would not fit them.
    if app.metrics().character_cell().is_some() {
        width = width.max(4 + app[bar].width_for_buttons(app));
    }
    IconBar {
        bar: bar.id(),
        width,
        buttons,
    }
}

impl IconBar {
    /// The button `name`.
    pub fn button(&self, app: &App, name: &str) -> Option<ComponentId> {
        self.buttons
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, id)| *id)
            .filter(|id| app.exists(*id))
    }
    /// Runs `f` when the button is clicked (replaces a [`Item::cmd`]).
    pub fn on(&self, app: &mut App, name: &str, mut f: impl FnMut(&mut App) + 'static) {
        if let Some(b) = self
            .button(app, name)
            .and_then(|b| app.get_mut::<ToolButton>(b))
        {
            b.ctl.on_click.set(move |app, _, _| f(app));
        }
    }
    /// Enables or grays the button (and its entry in the overflow menu).
    pub fn set_enabled(&self, app: &mut App, name: &str, on: bool) {
        if let Some(b) = self
            .button(app, name)
            .and_then(|b| app.get_mut::<ToolButton>(b))
            && b.ctl.enabled() != on
        {
            b.ctl.set_enabled(on);
        }
    }
    /// Shows a [`Item::toggle`] button down or up.
    pub fn set_down(&self, app: &mut App, name: &str, down: bool) {
        if let Some(b) = self
            .button(app, name)
            .and_then(|b| app.get_mut::<ToolButton>(b))
        {
            b.set_down(down);
        }
    }
    /// Shows or hides the button.
    pub fn set_visible(&self, app: &mut App, name: &str, on: bool) {
        if let Some(b) = self
            .button(app, name)
            .and_then(|b| app.get_mut::<ToolButton>(b))
        {
            b.ctl.set_visible(on);
        }
    }
    /// Swaps the button's icon and tooltip (a Run button that becomes Stop).
    pub fn retarget(
        &self,
        app: &mut App,
        name: &str,
        icon: &str,
        label: &str,
        keys: &str,
        tip: &str,
    ) {
        if let Some(b) = self
            .button(app, name)
            .and_then(|b| app.get_mut::<ToolButton>(b))
        {
            b.set_icon_name(icon);
            b.set_caption(label.replace('&', ""));
            b.ctl.set_hint(tooltip(label, keys, tip));
        }
    }
    /// The tooltip of the button.
    pub fn hint(&self, app: &App, name: &str) -> String {
        self.button(app, name)
            .and_then(|b| app.get::<ToolButton>(b))
            .map(|b| b.ctl.hint().to_string())
            .unwrap_or_default()
    }
    /// Shows or hides the whole bar.
    pub fn show(&self, app: &mut App, on: bool) {
        app[self.bar_handle()].ctl.set_visible(on);
    }
    /// Puts the bar at `r` instead of along the top (beside other controls).
    pub fn place(&self, app: &mut App, r: Rect) {
        let tb = &mut app[self.bar_handle()];
        tb.ctl.set_align(Align::None);
        tb.ctl.set_bounds(r.left, r.top, r.width(), r.height());
    }
    /// Anchors the bar (a placed bar that stretches with its dialog: `Left, Top, Right`).
    pub fn set_anchors(&self, app: &mut App, a: Anchors) {
        app[self.bar_handle()].ctl.set_anchors(a);
    }
    fn bar_handle(&self) -> ccl::component::Handle<ToolBar> {
        self.bar.typed()
    }
}
