//! The Craw form designer in the IDE: a `.crawform` on the Rust designer's own surface.
//!
//! See [`crate::lang::craw_forms`] for the idea.  Here:
//!
//! * [`CrawComponent`] / [`CrawRoot`], the stand-in controls: a CCL control (position, size, name:
//!   the surface's own) that also carries the Craw class's published properties and events as
//!   reflected properties, and draws the look of the runtime widget it stands for;
//! * the glue in `impl Ide`: opening a `.crawform` (classes and form from craw lsp, the projection
//!   loaded onto the surface), syncing every change of the surface back as `craw/formEdit` ops, the
//!   server's returned text as the single source of truth, saving, "View as Text", the palette.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::designer::palette;
use ccl::app::App;
use ccl::component::{Component, ComponentAccess, ComponentBase, ComponentId};
use ccl::controls::{Control, ControlAccess, ControlBase, PaintInfo};
use ccl::forms::{FormAccess, FormBase, FormControl};
use ccl::graphics::{Canvas, PenStyle};
use ccl::reflect::{ErasedHandler, PropError, PropInfo, PropKind, Reflect, Value};
use ccl::stdctrls::Label;
use serde_json::{Value as Json, json};

use super::*;
use crate::lang::craw_forms::{self as model, ClassInfo, Classes, Diag, Obj, PropDef};

/// Whether `path` is a `.crawform`.
pub fn is_crawform(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("crawform"))
}

// ---- the classes the stand-ins are made from ------------------------------------------------------

/// What the stand-ins read their class from.
#[derive(Default)]
pub struct Registered {
    pub classes: Classes,
}

/// Where craw lsp is, for opening a form.
pub enum CrawServer {
    Ready,
    /// Not up yet: starting, or its start is still to come (queued, held, the session just made).
    Starting,
    /// The start was really tried and there is no live server, with the reason.
    Failed(String),
}

thread_local! {
    /// A `.crawform` waiting for craw lsp to be ready, and since when.
    static PENDING_OPEN: RefCell<Option<(PathBuf, Instant)>> = const { RefCell::new(None) };
    /// Why the designer could not show the last form.
    static LAST_FAILURE: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The "Craw is not found" dialog, waiting for the IDE's window to show (a form opened with the
    /// project at startup: a dialog before the window held the window back).
    static MISSING_NOTICE: RefCell<Option<String>> = const { RefCell::new(None) };
    /// That dialog was queued once already: a form opened again only gets the status line and Messages.
    static MISSING_TOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The server's start was tried again for the form being waited for (once).
    static START_RETRIED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The last `craw/form*` request got no answer in time (a busy server, not a failed one).
    static LAST_TIMED_OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The queued open is being completed on idle: a request that times out is tried again
    /// (until the grace period ends) instead of giving the form up for the text tab.
    static RETRY_ON_TIMEOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The form opens as text whatever the server is (the designer gave it up).
    static FORCE_TEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The components with a diagnostic: name -> (error?, messages), for the badges on the surface.
    static BADGES: RefCell<HashMap<String, (bool, String)>> = RefCell::new(HashMap::new());
    /// The label across the Design page that says what is going on.
    static BANNER: std::cell::Cell<Option<ComponentId>> = const { std::cell::Cell::new(None) };
    static REGISTERED: RefCell<Registered> = RefCell::new(Registered::default());
    static DOC: RefCell<Option<CrawDoc>> = const { RefCell::new(None) };
    /// The classes before a Craw form replaced some of them (a Craw `Button` is not CCL's).
    static STANDARD: RefCell<Option<ccl::component::ClassRegistry>> = const { RefCell::new(None) };
    /// The palette's pages before a Craw form replaced them: the package pages (Gauges, Charts, Net, ...) are in
    /// them, and they come back as they were.
    static SAVED_PALETTE: RefCell<Option<Vec<palette::PaletteCategory>>> = const { RefCell::new(None) };
}

/// The state of the form being designed.
pub struct CrawDoc {
    pub path: PathBuf,
    /// The form's text: the server's last answer (or what was loaded).
    pub text: String,
    pub classes: Classes,
    /// What the file says (the server's parse).
    pub file: Obj,
    /// What the surface showed when the text was last in step with it.
    pub base: Obj,
    /// The surface's `.rfm` snapshot at that time (to tell a change cheaply).
    pub snapshot: String,
    pub diags: Vec<Diag>,
    pub error: Option<String>,
    /// The palette before this form (restored when another form opens).
    pub swapped_palette: bool,
}

/// The text of the form being designed (`None`: no Craw form is open).
pub fn current_text() -> Option<String> {
    DOC.with(|d| d.borrow().as_ref().map(|d| d.text.clone()))
}

/// The diagnostics of the form being designed.
pub fn current_diagnostics() -> Vec<Diag> {
    DOC.with(|d| {
        d.borrow()
            .as_ref()
            .map(|d| d.diags.clone())
            .unwrap_or_default()
    })
}

/// The error banner of the form being designed.
pub fn current_error() -> Option<String> {
    DOC.with(|d| d.borrow().as_ref().and_then(|d| d.error.clone()))
}

/// Why the designer last gave a form up for the text tab (`None`: it did not).
pub fn last_failure() -> Option<String> {
    LAST_FAILURE.with(|f| f.borrow().clone())
}

/// Forgets the last failure (tests).
pub fn clear_failure() {
    LAST_FAILURE.with(|f| *f.borrow_mut() = None);
}

/// The path of the Craw form being designed.
pub fn current_path() -> Option<PathBuf> {
    DOC.with(|d| d.borrow().as_ref().map(|d| d.path.clone()))
}

/// Registers every class of `classes` (and the form's own, `names`) with the application's class
/// registry as stand-ins; `root_class` is made as a form.
pub fn register_classes(app: &mut App, classes: &Classes, extra: &[String], root_class: &str) {
    REGISTERED.with(|r| r.borrow_mut().classes = classes.clone());
    let mut all: Vec<Rc<ClassInfo>> = classes.by_name.values().cloned().collect();
    for e in extra {
        if !classes.by_name.contains_key(e) {
            all.push(Rc::new(ClassInfo::unknown(e)));
        }
    }
    // The CCL classes, before the form's own (a Craw `Button` is not CCL's).
    let standard = STANDARD.with(|s| {
        s.borrow_mut()
            .get_or_insert_with(|| app.classes.clone())
            .clone()
    });
    app.classes = standard.clone();
    let reg = Rc::new(standard);
    for info in all {
        let i = info.clone();
        let reg = reg.clone();
        if info.name == root_class {
            app.classes.register_with(
                &info.name,
                None,
                Rc::new(move || Box::new(CrawRoot::new(i.clone())) as Box<dyn Component>),
            );
        } else {
            app.classes.register_with(
                &info.name,
                None,
                Rc::new(move || {
                    Box::new(CrawComponent::new(i.clone(), Some(&reg))) as Box<dyn Component>
                }),
            );
        }
    }
}

// ---- the published properties of a Craw class, shared by the stand-ins ----------------------------

struct CrawCore {
    info: Rc<ClassInfo>,
    /// The CCL control the runtime window uses for this class, drawn for the surface.
    inner: Option<RefCell<Box<dyn Component>>>,
    /// By surface name (the `PropDef::ccl`).
    values: HashMap<&'static str, Value>,
    handlers: HashMap<&'static str, Option<String>>,
}

impl CrawCore {
    fn new(info: Rc<ClassInfo>, reg: Option<&ccl::component::ClassRegistry>) -> CrawCore {
        // Those whose own painting stays inside the control on the surface.
        const CCL: &[&str] = &[
            "Button",
            "Label",
            "Edit",
            "CheckBox",
            "RadioButton",
            "ComboBox",
            "Panel",
            "GroupBox",
            "ProgressBar",
            "TrackBar",
            "MdButton",
            "MdFab",
            "MdSwitch",
            "MdCheck",
            "MdRadio",
            "MdSlider",
            "MdProgress",
            "MdText",
            "MdDivider",
            "MdCard",
            "MdTextField",
            "MdListTile",
            "MdAppBar",
            "MdNavBar",
            "MdSegmented",
        ];
        let inner = reg.and_then(|r| {
            let name = info
                .chain
                .iter()
                .find_map(|c| CCL.iter().find(|n| **n == c.as_str()))?;
            let name = if *name == "Grid" { "StringGrid" } else { name };
            let comp = r.construct(name).filter(|c| c.as_control().is_some())?;
            Some(RefCell::new(comp))
        });
        let values = info
            .props
            .iter()
            .map(|p| {
                (
                    p.ccl,
                    model::to_surface(p, &model::normalize(&p.default, p.kind)),
                )
            })
            .collect();
        CrawCore {
            info,
            inner,
            values,
            handlers: HashMap::new(),
        }
    }

    fn props(&self, out: &mut Vec<PropInfo>) {
        for p in &self.info.props {
            out.push(PropInfo {
                name: p.ccl,
                kind: p.kind,
                stored: true,
            });
        }
        for e in &self.info.events {
            out.push(PropInfo {
                name: e.ccl,
                kind: PropKind::Event,
                stored: true,
            });
        }
    }

    fn get(&self, name: &str) -> Option<Value> {
        if let Some(p) = self.info.prop_by_ccl(name) {
            return self.values.get(p.ccl).cloned();
        }
        let e = self.info.event_by_ccl(name)?;
        Some(Value::Method(self.handlers.get(e.ccl).cloned().flatten()))
    }

    /// `Ok(true)`: the property is the class's and was set; `Ok(false)`: not the class's.
    fn set(&mut self, name: &str, value: Value) -> Result<bool, PropError> {
        if let Some(p) = self.info.prop_by_ccl(name) {
            let v = match (p.kind, value) {
                (PropKind::Int, v) => Value::Int(
                    v.as_int()
                        .ok_or_else(|| PropError::Invalid("not a whole number".into()))?,
                ),
                (PropKind::Float, v) => Value::Float(
                    v.as_float()
                        .ok_or_else(|| PropError::Invalid("not a number".into()))?,
                ),
                (PropKind::Bool, v) => Value::Bool(
                    v.as_bool()
                        .ok_or_else(|| PropError::Invalid("not True or False".into()))?,
                ),
                (_, v) => v,
            };
            self.forward(p, &v);
            self.values.insert(p.ccl, v);
            return Ok(true);
        }
        if let Some(e) = self.info.event_by_ccl(name) {
            let handler = match value {
                Value::Method(m) => m,
                Value::Ident(s) | Value::Str(s) if !s.is_empty() => Some(s),
                _ => None,
            };
            if let Some(h) = &handler {
                model::remember_handler_params(h, e.params.clone());
            }
            self.handlers.insert(e.ccl, handler);
            return Ok(true);
        }
        Ok(false)
    }

    /// Gives the CCL control standing for the class the value, when it has such a property.
    fn forward(&self, p: &PropDef, v: &Value) {
        let Some(inner) = &self.inner else { return };
        let mut inner = inner.borrow_mut();
        let memo_text = p.name == "text" && self.info.chain.iter().any(|c| c == "Memo");
        let (name, v) = if memo_text {
            (
                "Lines",
                Value::List(v.as_str().unwrap_or("").lines().map(String::from).collect()),
            )
        } else {
            (p.ccl, v.clone())
        };
        if inner.has_prop(name) {
            // A Craw enumeration is written short (`"tonal"`); CCL's literal carries a prefix (`mbkTonal`).
            let v = match (&v, inner.enum_values(name)) {
                (Value::Str(t) | Value::Ident(t), Some(lits)) if !t.is_empty() => lits
                    .iter()
                    .find(|l| {
                        l.eq_ignore_ascii_case(t)
                            || l.to_ascii_lowercase()
                                .ends_with(&t.replace('_', "").to_ascii_lowercase())
                    })
                    .map_or(v.clone(), |l| Value::Ident((*l).to_string())),
                _ => v.clone(),
            };
            let _ = inner.set_prop(name, v);
        }
    }

    /// Where the class's children start inside it, as in the runtime window: the CCL control's own client insets (a
    /// group box's frame and caption, a panel's bevel) or, for a container drawn generically, those of its CCL class.
    fn client_insets(&self) -> Rect {
        if let Some(inner) = &self.inner
            && let Some(ctl) = inner.borrow().as_control()
        {
            return ctl.client_insets();
        }
        let has = |class: &str| self.info.chain.iter().any(|c| c == class);
        if has("CategoryPanel") {
            Rect::new(1, 25, 1, 1)
        } else if has("CaptionPanel") {
            Rect::new(1, 22, 1, 1)
        } else if has("TabControl") {
            Rect::new(2, 26, 2, 2)
        } else if has("ScrollBox") || has("ControlList") {
            Rect::new(1, 1, 1, 1)
        } else {
            Rect::new(0, 0, 0, 0)
        }
    }

    fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        self.info
            .prop_by_ccl(name)
            .filter(|p| !p.choices.is_empty())
            .map(|p| p.choices.clone())
    }

    /// The text of the first of these properties that holds a string.
    fn text_of(&self, names: &[&str]) -> Option<String> {
        for n in names {
            if let Some(p) = self
                .info
                .props
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(n))
                && let Some(Value::Str(s) | Value::Ident(s)) = self.values.get(p.ccl)
                && !s.is_empty()
            {
                return Some(s.clone());
            }
        }
        None
    }

    fn lines_of(&self, names: &[&str]) -> Vec<String> {
        for n in names {
            if let Some(p) = self
                .info
                .props
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(n))
                && let Some(Value::List(l)) = self.values.get(p.ccl)
            {
                return l.clone();
            }
        }
        Vec::new()
    }

    fn flag(&self, names: &[&str]) -> bool {
        names.iter().any(|n| {
            self.info
                .props
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(n))
                .is_some_and(|p| matches!(self.values.get(p.ccl), Some(Value::Bool(true))))
        })
    }
}

/// The surface properties a stand-in keeps of its CCL control: the name and the place.
const LOCAL: &[&str] = &["Name", "Left", "Top", "Width", "Height"];

fn local_props(base: &dyn Reflect, out: &mut Vec<PropInfo>) {
    out.extend(
        base.prop_list()
            .into_iter()
            .filter(|p| LOCAL.contains(&p.name)),
    );
}

// ---- painting --------------------------------------------------------------------------------------

fn paint_look(
    core: &CrawCore,
    class: &str,
    name: &str,
    w: i32,
    h: i32,
    c: &mut dyn Canvas,
    info: &PaintInfo,
) {
    // The runtime window's own control, when the class has one.
    if let Some(inner) = &core.inner {
        let mut inner = inner.borrow_mut();
        if let Some(ctl) = inner.as_control_mut() {
            ctl.ctl_mut().set_size(w, h);
        }
        if let Some(ctl) = inner.as_control() {
            ctl.paint(c, info);
            return;
        }
    }
    let full = Rect::new(0, 0, w, h);
    let font = &info.font;
    let text = core.text_of(&["caption", "text", "title", "label", "value", "placeholder"]);
    let dim = !core.flag(&["enabled"])
        && core
            .info
            .props
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case("enabled"));
    let ink = if dim {
        Color::GRAY_TEXT
    } else {
        Color::WINDOW_TEXT
    };
    let left = |r: Rect, s: &str, color: Color, c: &mut dyn Canvas| {
        c.text_rect(
            Rect::new(r.left + 6, r.top, r.right - 4, r.bottom),
            s,
            font,
            color,
            Alignment::LeftJustify,
            TextLayout::Center,
        )
    };
    match core.info.look {
        Look::Button => {
            c.fill_rect(full, Color::BTN_FACE);
            c.frame_3d(full, true, 1);
            c.text_rect(
                full,
                &text.unwrap_or_else(|| name.to_string()),
                font,
                if dim {
                    Color::GRAY_TEXT
                } else {
                    Color::BTN_TEXT
                },
                Alignment::Center,
                TextLayout::Center,
            );
            if core.flag(&["default", "primary"]) {
                c.frame_rect(Rect::new(1, 1, w - 1, h - 1), Color::ACCENT);
            }
        }
        Look::Check | Look::Radio => {
            let side = 14.min(h - 2).max(8);
            let top = (h - side) / 2;
            let b = Rect::bounds(2, top, side, side);
            c.fill_rect(b, Color::WINDOW);
            c.frame_rect(b, Color::GRAY);
            if core.flag(&["checked", "value", "selected"]) {
                if core.info.look == Look::Radio {
                    c.fill_rect(b.inflate(-4, -4), Color::ACCENT);
                } else {
                    c.line(
                        Point::new(b.left + 3, b.top + side / 2),
                        Point::new(b.left + side / 2 - 1, b.bottom - 4),
                        Color::ACCENT,
                        PenStyle::Solid,
                    );
                    c.line(
                        Point::new(b.left + side / 2 - 1, b.bottom - 4),
                        Point::new(b.right - 3, b.top + 3),
                        Color::ACCENT,
                        PenStyle::Solid,
                    );
                }
            }
            c.text_rect(
                Rect::new(side + 8, 0, w, h),
                &text.unwrap_or_else(|| name.to_string()),
                font,
                ink,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        Look::Label => {
            c.text_rect(
                Rect::new(0, 0, w, h),
                &text.unwrap_or_else(|| name.to_string()),
                font,
                ink,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        Look::Edit | Look::Combo => {
            c.fill_rect(full, Color::WINDOW);
            c.frame_rect(full, Color::GRAY);
            let shown = text.clone().unwrap_or_default();
            let (s, color) = if shown.is_empty() {
                (
                    core.text_of(&["placeholder"]).unwrap_or_default(),
                    Color::GRAY_TEXT,
                )
            } else {
                (shown, ink)
            };
            left(full, &s, color, c);
            if core.info.look == Look::Combo {
                let a = Rect::new(w - 20, 1, w - 1, h - 1);
                c.fill_rect(a, Color::BTN_FACE);
                let (cx, cy) = (a.left + 10, h / 2);
                c.line(
                    Point::new(cx - 4, cy - 2),
                    Point::new(cx, cy + 2),
                    Color::BTN_TEXT,
                    PenStyle::Solid,
                );
                c.line(
                    Point::new(cx, cy + 2),
                    Point::new(cx + 4, cy - 2),
                    Color::BTN_TEXT,
                    PenStyle::Solid,
                );
            }
        }
        Look::Memo | Look::List => {
            c.fill_rect(full, Color::WINDOW);
            c.frame_rect(full, Color::GRAY);
            let mut lines = core.lines_of(&["items", "lines", "rows"]);
            if lines.is_empty() {
                lines = text
                    .map(|t| t.lines().map(String::from).collect())
                    .unwrap_or_default();
            }
            let lh = 16;
            // A list view's item is its cells separated by tabs: they read as columns, as in the runtime window.
            let columns = if core.info.look == Look::List {
                column_starts(&lines, |s| c.text_width(s, font))
            } else {
                vec![0]
            };
            for (i, l) in lines.iter().enumerate() {
                let y = 3 + i as i32 * lh;
                if y + lh > h {
                    break;
                }
                for (cell, x) in l.split('\t').zip(&columns) {
                    c.text_rect(
                        Rect::new(6 + x, y, w - 4, y + lh),
                        cell,
                        font,
                        ink,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                }
            }
        }
        Look::Panel => {
            c.fill_rect(full, Color::BTN_FACE);
            c.frame_rect(full, Color::SILVER);
            if let Some(t) = text {
                c.fill_rect(
                    Rect::new(8, 0, (14 + t.chars().count() as i32 * 7).min(w - 8), 14),
                    Color::BTN_FACE,
                );
                c.text_rect(
                    Rect::new(10, 0, w - 8, 14),
                    &t,
                    font,
                    ink,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
        }
        Look::Image => {
            c.fill_rect(full, Color::WINDOW);
            c.frame_rect(full, Color::GRAY);
            c.line(
                Point::new(0, 0),
                Point::new(w - 1, h - 1),
                Color::SILVER,
                PenStyle::Solid,
            );
            c.line(
                Point::new(w - 1, 0),
                Point::new(0, h - 1),
                Color::SILVER,
                PenStyle::Solid,
            );
        }
        Look::Grid => {
            c.fill_rect(full, Color::WINDOW);
            c.frame_rect(full, Color::GRAY);
            c.fill_rect(Rect::new(1, 1, w - 1, 20.min(h - 1)), Color::BTN_FACE);
            let mut y = 20;
            while y < h {
                c.line(
                    Point::new(1, y),
                    Point::new(w - 1, y),
                    Color::SILVER,
                    PenStyle::Solid,
                );
                y += 18;
            }
            let mut x = 60;
            while x < w {
                c.line(
                    Point::new(x, 1),
                    Point::new(x, h - 1),
                    Color::SILVER,
                    PenStyle::Solid,
                );
                x += 60;
            }
        }
        Look::Bar => {
            let track = Rect::new(0, h / 2 - 3, w, h / 2 + 3);
            c.fill_rect(track, Color::SILVER);
            c.fill_rect(Rect::new(0, track.top, w / 3, track.bottom), Color::ACCENT);
        }
        Look::Generic => {
            c.fill_rect(full, Color::BTN_FACE);
            c.frame_rect(full, Color::GRAY);
            let glyph = class
                .chars()
                .next()
                .map(|ch| ch.to_uppercase().collect::<String>())
                .unwrap_or_default();
            let g = Rect::bounds(4, 4, 20.min(h - 8).max(8), 20.min(h - 8).max(8));
            c.fill_rect(g, Color::ACCENT);
            c.text_rect(
                g,
                &glyph,
                font,
                Color::WHITE,
                Alignment::Center,
                TextLayout::Center,
            );
            let caption = text.unwrap_or_default();
            c.text_rect(
                Rect::new(g.right + 6, 2, w - 4, h / 2 + 2),
                name,
                font,
                Color::WINDOW_TEXT,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            if h >= 34 {
                c.text_rect(
                    Rect::new(g.right + 6, h / 2, w - 4, h - 2),
                    &if caption.is_empty() {
                        class.to_string()
                    } else {
                        format!("{class}: {caption}")
                    },
                    font,
                    Color::GRAY_TEXT,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
        }
    }
}

use model::Look;

/// Where each column of tab-separated rows starts: the widest cell of the column and a gap (one column: `[0]`).
fn column_starts(rows: &[String], width: impl Fn(&str) -> i32) -> Vec<i32> {
    let mut widest: Vec<i32> = Vec::new();
    for row in rows {
        for (i, cell) in row.split('\t').enumerate() {
            if i == widest.len() {
                widest.push(0);
            }
            widest[i] = widest[i].max(width(cell));
        }
    }
    widest
        .iter()
        .scan(0, |x, w| {
            let start = *x;
            *x += w + 24;
            Some(start)
        })
        .collect()
}

// ---- the stand-ins --------------------------------------------------------------------------------

/// A component of a Craw form on the surface.
pub struct CrawComponent {
    ctl: ControlBase,
    class: &'static str,
    core: CrawCore,
}

impl std::fmt::Debug for CrawComponent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrawComponent")
            .field("class", &self.class)
            .finish()
    }
}

impl CrawComponent {
    fn new(info: Rc<ClassInfo>, reg: Option<&ccl::component::ClassRegistry>) -> CrawComponent {
        let (w, h) = info.look.default_size();
        CrawComponent {
            ctl: ControlBase::with_size(w, h),
            class: info.ccl_class,
            core: CrawCore::new(info, reg),
        }
    }
}

impl ComponentAccess for CrawComponent {
    fn base(&self) -> &ComponentBase {
        &self.ctl.base
    }
    fn base_mut(&mut self) -> &mut ComponentBase {
        &mut self.ctl.base
    }
    fn class_name(&self) -> &'static str {
        self.class
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn as_component_mut(&mut self) -> &mut dyn Component {
        self
    }
    fn as_component(&self) -> &dyn Component {
        self
    }
    fn as_control(&self) -> Option<&dyn Control> {
        Some(self)
    }
    fn as_control_mut(&mut self) -> Option<&mut dyn Control> {
        Some(self)
    }
}

impl ControlAccess for CrawComponent {
    fn ctl(&self) -> &ControlBase {
        &self.ctl
    }
    fn ctl_mut(&mut self) -> &mut ControlBase {
        &mut self.ctl
    }
}

impl Component for CrawComponent {}

impl Reflect for CrawComponent {
    fn props(&self, out: &mut Vec<PropInfo>) {
        local_props(&self.ctl, out);
        self.core.props(out);
    }
    fn get_prop(&self, name: &str) -> Option<Value> {
        self.core.get(name).or_else(|| self.ctl.get_prop(name))
    }
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        if self.core.set(name, value.clone())? {
            self.ctl.mark_dirty(ccl::controls::Dirty::PAINT);
            return Ok(());
        }
        self.ctl.mark_dirty(ccl::controls::Dirty::PAINT);
        self.ctl.set_prop(name, value)
    }
    fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        self.core.enum_values(name)
    }
    fn bind_event(&mut self, name: &str, _handler: ErasedHandler) -> Result<(), PropError> {
        if self.core.info.event_by_ccl(name).is_some() {
            Ok(())
        } else {
            Err(PropError::NoSuchProperty(name.to_string()))
        }
    }
}

impl Control for CrawComponent {
    fn accepts_children(&self) -> bool {
        self.core.info.container
    }
    fn client_insets(&self) -> Rect {
        self.core.client_insets()
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        paint_look(
            &self.core,
            self.class,
            self.ctl.base.name(),
            self.ctl.width(),
            self.ctl.height(),
            c,
            info,
        );
        paint_badge(c, self.ctl.base.name(), self.ctl.width(), info);
    }
}

/// The root of a Craw form: a form-like surface carrying the root class's properties.
pub struct CrawRoot {
    form: FormBase,
    class: &'static str,
    core: CrawCore,
}

impl std::fmt::Debug for CrawRoot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrawRoot")
            .field("class", &self.class)
            .finish()
    }
}

impl CrawRoot {
    fn new(info: Rc<ClassInfo>) -> CrawRoot {
        let mut form = FormBase::default();
        form.ctl.set_size(480, 360);
        form.ctl.set_color(Color::WINDOW);
        CrawRoot {
            form,
            class: info.ccl_class,
            core: CrawCore::new(info, None),
        }
    }
}

impl ComponentAccess for CrawRoot {
    fn base(&self) -> &ComponentBase {
        &self.form.ctl.base
    }
    fn base_mut(&mut self) -> &mut ComponentBase {
        &mut self.form.ctl.base
    }
    fn class_name(&self) -> &'static str {
        self.class
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn as_component_mut(&mut self) -> &mut dyn Component {
        self
    }
    fn as_component(&self) -> &dyn Component {
        self
    }
    fn as_control(&self) -> Option<&dyn Control> {
        Some(self)
    }
    fn as_control_mut(&mut self) -> Option<&mut dyn Control> {
        Some(self)
    }
    fn as_form(&self) -> Option<&dyn FormControl> {
        Some(self)
    }
    fn as_form_mut(&mut self) -> Option<&mut dyn FormControl> {
        Some(self)
    }
}

impl ControlAccess for CrawRoot {
    fn ctl(&self) -> &ControlBase {
        &self.form.ctl
    }
    fn ctl_mut(&mut self) -> &mut ControlBase {
        &mut self.form.ctl
    }
}

impl FormAccess for CrawRoot {
    fn form(&self) -> &FormBase {
        &self.form
    }
    fn form_mut(&mut self) -> &mut FormBase {
        &mut self.form
    }
}

impl Component for CrawRoot {}
impl FormControl for CrawRoot {}

impl Reflect for CrawRoot {
    fn props(&self, out: &mut Vec<PropInfo>) {
        // The root's place is the designer's, not the form's.
        local_props(&self.form.ctl, out);
        out.retain(|p| !matches!(p.name, "Left" | "Top"));
        self.core.props(out);
    }
    fn get_prop(&self, name: &str) -> Option<Value> {
        self.core.get(name).or_else(|| self.form.ctl.get_prop(name))
    }
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        if self.core.set(name, value.clone())? {
            return Ok(());
        }
        self.form.ctl.set_prop(name, value)
    }
    fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        self.core.enum_values(name)
    }
    fn bind_event(&mut self, name: &str, _handler: ErasedHandler) -> Result<(), PropError> {
        if self.core.info.event_by_ccl(name).is_some() {
            Ok(())
        } else {
            Err(PropError::NoSuchProperty(name.to_string()))
        }
    }
}

impl Control for CrawRoot {
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint(c, info);
        let r = Rect::new(0, 0, self.form.ctl.width(), self.form.ctl.height());
        if app.registry.owned_by(self.form.ctl.base.id()).is_empty() {
            c.text_rect(
                r,
                "Drop components from the palette here",
                &info.font,
                Color::GRAY_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
        }
        if self.form.ctl.base.is_designing() {
            super::super::paint_form_designing(app, self.form.ctl.base.id(), c, info);
        }
        paint_badge(c, self.form.ctl.base.name(), self.form.ctl.width(), info);
    }
}

/// The warning (amber triangle) or error (red disc) glyph at the top right of a component the
/// server has a diagnostic for.
fn paint_badge(c: &mut dyn Canvas, name: &str, width: i32, info: &PaintInfo) {
    let Some((error, _)) = BADGES.with(|b| b.borrow().get(name).cloned()) else {
        return;
    };
    let x = (width - 15).max(0);
    if error {
        c.fill_ellipse(Rect::bounds(x, 2, 13, 13), Color::Rgb(207, 34, 46));
        c.text_rect(
            Rect::bounds(x, 2, 13, 13),
            "x",
            &info.font,
            Color::Rgb(255, 255, 255),
            Alignment::Center,
            TextLayout::Center,
        );
    } else {
        c.fill_polygon(
            &[
                Point::new(x + 6, 2),
                Point::new(x + 13, 14),
                Point::new(x - 1, 14),
            ],
            Color::Rgb(232, 168, 0),
        );
        c.text_rect(
            Rect::bounds(x, 5, 13, 10),
            "!",
            &info.font,
            Color::Rgb(40, 30, 0),
            Alignment::Center,
            TextLayout::Center,
        );
    }
}

// ---- the surface as a model ----------------------------------------------------------------------

/// What the surface shows now, as the model the diff works on.
pub fn tree_to_model(app: &App, root: ComponentId, classes: &Classes) -> Obj {
    fn walk(
        app: &App,
        root: ComponentId,
        id: ComponentId,
        classes: &Classes,
        is_root: bool,
    ) -> Option<Obj> {
        let c = app.get_dyn(id)?;
        let class = c.class_name();
        if app.get::<CrawComponent>(id).is_none() && app.get::<CrawRoot>(id).is_none() {
            return None;
        }
        let info = classes.get(class);
        let mut props = std::collections::BTreeMap::new();
        for p in &info.props {
            if let Some(v) = c.get_prop(p.ccl) {
                props.insert(
                    p.name.clone(),
                    model::from_surface(p, &v, &|r| {
                        forge_shell::designer::inspector::ref_name(app, root, r)
                    }),
                );
            }
        }
        if let Some(b) = app.control(id).map(|x| x.ctl().bounds()) {
            let g = &info.geom;
            let mut put = |n: &Option<String>, v: i32| {
                if let Some(n) = n {
                    props.insert(n.clone(), json!(v));
                }
            };
            if !is_root {
                put(&g.left, b.left);
                put(&g.top, b.top);
            }
            put(&g.width, b.width());
            put(&g.height, b.height());
        }
        let events = info
            .events
            .iter()
            .map(|e| {
                (
                    e.name.clone(),
                    match c.get_prop(e.ccl) {
                        Some(Value::Method(m)) => m,
                        _ => None,
                    },
                )
            })
            .collect();
        let children = app
            .control(id)
            .map(|x| x.ctl().children().to_vec())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|ch| walk(app, root, ch, classes, false))
            .collect();
        Some(Obj {
            name: c.name().to_string(),
            class: class.to_string(),
            props,
            events,
            children,
        })
    }
    walk(app, root, root, classes, true).unwrap_or_default()
}

// ---- the IDE glue -----------------------------------------------------------------------------------

use model::{GENERATED_END, GENERATED_START};

/// `code` with the generated block replaced by `generated` (`None`: no block to replace).
pub fn with_generated_block(code: &str, stem: &str, generated: &str) -> Option<String> {
    let lines: Vec<&str> = code.lines().collect();
    let start = lines.iter().position(|l| l.starts_with(GENERATED_START))?;
    let end = lines
        .iter()
        .skip(start)
        .position(|l| l.starts_with(GENERATED_END))?
        + start;
    let mut out: Vec<String> = lines[..start].iter().map(|s| s.to_string()).collect();
    out.push(format!(
        "{GENERATED_START} {stem}.crawform on save; do not edit between these lines ---"
    ));
    out.extend(generated.trim_end().lines().map(String::from));
    out.extend(lines[end..].iter().map(|s| s.to_string()));
    Some(out.join("\n") + "\n")
}

pub trait CrawIde {
    /// Whether the designer shows a Craw form.
    fn craw_active(&self) -> bool;
    /// Whether a Craw form is on the designer or waiting for craw lsp to open on it.
    fn craw_form_open(&self) -> bool;
    fn craw_uri(path: &Path) -> String;
    /// A `craw/form*` request for the form at `path` with `text` (the server runs it against the
    /// classes of the files beside the form).
    fn craw_request(
        &mut self,
        app: &mut App,
        path: &Path,
        method: &str,
        text: &str,
        extra: Json,
    ) -> Result<Json, String>;
    /// Reads the classes and the form of `text`.
    fn craw_fetch(
        &mut self,
        app: &mut App,
        path: &Path,
        text: &str,
    ) -> Result<(Classes, Json, Vec<Diag>), String>;
    fn craw_surface_text(doc: &CrawDoc) -> String;
    /// Opens `.crawform` `path` in the designer.  `false`: it could not (the server cannot start, the
    /// text does not parse): the caller opens it as text.  While craw lsp is still starting the open is
    /// queued (the Design page says so) and done as soon as the server is ready.
    fn craw_load(&mut self, app: &mut App, path: &str) -> bool;
    /// The form is read and drawn (the server is ready).
    fn craw_load_ready(&mut self, app: &mut App, path: &str) -> bool;
    /// Where craw lsp is: the session is started when it was never.  `Failed` only when a start was
    /// really tried (or the process ran and exited); a session not started yet, or whose start is held
    /// or queued, is `Starting`.
    fn craw_server_state(&mut self, app: &mut App, path: &Path) -> CrawServer;
    fn craw_server_look(&mut self, app: &mut App, path: &Path) -> CrawServer;
    fn craw_server_described(&self, path: &Path) -> String;
    fn craw_not_started_reason(&self, path: &Path) -> String;
    /// Why craw lsp cannot be started at all (Craw is not installed, or the configured path is
    /// wrong): where it was looked for and how to fix it.  `None`: a craw lsp is there.
    fn craw_lsp_missing(&self, path: &Path) -> Option<String>;
    /// Craw is not there: the form opens in a code tab, with the reason in a dialog, the status line
    /// and the Messages pane; an untouched blank form is not put up in its place.
    fn craw_tools_missing(&mut self, app: &mut App, path: &Path, why: &str);
    /// Shows the waiting "Craw is not found" dialog once the IDE's window is up.
    fn craw_missing_notice(&mut self, app: &mut App);

    /// The form opens when craw lsp is ready: the Design page is up meanwhile.
    fn craw_queue_open(&mut self, app: &mut App, path: &Path);
    /// Called when idle: completes a queued open, or gives it up for the text tab.
    fn craw_open_idle(&mut self, app: &mut App);
    /// The designer cannot show the form: the reason goes to the Design page's banner, the status
    /// line and the Messages pane (the form then opens as text).
    fn craw_report_failure(&mut self, app: &mut App, path: &Path, why: &str);
    /// The designer cannot have the form: it opens in a code tab, with a banner on the Design page
    /// and in the status line saying why.
    fn craw_open_as_text(&mut self, app: &mut App, path: &Path, why: &str);
    /// A line across the top of the Design page (`None`: gone).
    fn craw_banner(&mut self, app: &mut App, text: Option<&str>);
    /// Puts `file` on a new surface.
    #[allow(clippy::too_many_arguments)]
    fn craw_show(
        &mut self,
        app: &mut App,
        path: PathBuf,
        text: String,
        classes: Classes,
        file: Obj,
        diags: Vec<Diag>,
        fresh: bool,
    ) -> bool;
    /// The palette lists the form's component classes.
    fn craw_palette(&mut self, app: &mut App);
    /// Another kind of form opens (or the Craw form closes): the standard palette is back.
    fn craw_leave(&mut self, app: &mut App);
    /// The components the diagnostics are about get a badge on the surface (and the messages as
    /// their hint); the ones that had one and have none lose it.
    fn craw_badges(&mut self, app: &mut App);
    /// The paired code file or the form changed under the surface (a handler stub was written):
    /// the server checks the form again, so warnings that are no longer true go.
    fn craw_refresh_diagnostics(&mut self, app: &mut App);
    /// Diagnostics of the server for the form: status line and the Messages pane.
    fn craw_report(&mut self, app: &mut App);
    /// Brings the text up to date with the surface: the changes since the text last matched become
    /// `craw/formEdit` ops; the server's text replaces the form's text.  `force`: also while a drag
    /// is on.
    fn craw_sync(&mut self, app: &mut App, force: bool);
    /// Moves every control just dropped or moved (its place is not what the text says) that sticks
    /// out of its parent back inside (a control wider or taller than its parent keeps the parent's
    /// top left).  Shrinking the form leaves the others where they are.
    fn craw_clamp_into_form(&mut self, app: &mut App, root: ComponentId) -> bool;
    /// Saves the form's text to `path` (and the form code in the paired `.craw`, if it has the block).
    fn craw_save(&mut self, app: &mut App, path: &str) -> bool;
    /// The text tab applies the text it was edited to: the surface is rebuilt from it.  Text that does
    /// not parse leaves the surface as it was (the error is shown, the text kept).
    fn craw_apply_text(&mut self, app: &mut App) -> bool;
}

impl CrawIde for Ide {
    /// Whether the designer shows a Craw form.
    fn craw_active(&self) -> bool {
        DOC.with(|d| d.borrow().is_some())
    }

    /// Whether a Craw form is on the designer or waiting for craw lsp to open on it.
    fn craw_form_open(&self) -> bool {
        self.craw_active() || PENDING_OPEN.with(|q| q.borrow().is_some())
    }

    fn craw_uri(path: &Path) -> String {
        crate::lsp::path_to_uri(path).as_str().to_string()
    }

    /// A `craw/form*` request for the form at `path` with `text` (the server runs it against the
    /// classes of the files beside the form).
    fn craw_request(
        &mut self,
        app: &mut App,
        path: &Path,
        method: &str,
        text: &str,
        mut extra: Json,
    ) -> Result<Json, String> {
        let mut params = json!({ "text": text, "textDocument": { "uri": Self::craw_uri(path) } });
        if let (Some(o), Some(e)) = (params.as_object_mut(), extra.as_object_mut()) {
            o.append(e);
        }
        // XCUT-10: these waits freeze the window; give up after seconds, not a minute.
        let deadline = Instant::now() + Duration::from_secs(2);
        let id = loop {
            if let Some(id) = self.lsp_request(app, path, method, params.clone()) {
                break id;
            }
            if Instant::now() >= deadline {
                return Err("craw lsp is not running (install the Craw tools or set their path in Tools > Options > Languages)".into());
            }
            self.poll_session(app, "craw");
            std::thread::sleep(Duration::from_millis(20));
        };
        let ans = self.lsp_wait_answer(app, path, &id, Duration::from_secs(5));
        LAST_TIMED_OUT.with(|t| t.set(ans.is_none()));
        match ans {
            Some(Ok(v)) => Ok(v),
            Some(Err(e)) if e.contains("Method not found") || e.contains("-32601") => {
                let used = crate::lang::craw::find_mode(crate::lang::craw_tools::Mode::Lsp, "")
                    .map(|(p, _)| crate::lang::craw::describe_tool(&p))
                    .unwrap_or_else(|| "the configured server".into());
                Err(format!(
                    "this craw lsp is too old: it does not know {method} (it is {used}; install the current Craw tools: the installer's craw folder, cargo install, or the path in Tools > Options > Languages; CRAW_BIN_DIR overrides the search)"
                ))
            }
            Some(Err(e)) => Err(format!("craw lsp answered {method} with an error: {e}")),
            None => Err(format!("craw lsp did not answer {method}")),
        }
    }

    /// Reads the classes and the form of `text`.
    fn craw_fetch(
        &mut self,
        app: &mut App,
        path: &Path,
        text: &str,
    ) -> Result<(Classes, Json, Vec<Diag>), String> {
        let cls = self.craw_request(app, path, "craw/formClasses", text, json!({}))?;
        let mut classes =
            Classes::from_json(cls["classes"].as_array().map(Vec::as_slice).unwrap_or(&[]));
        classes.handlers = cls["handlers"].as_array().map(|h| {
            h.iter()
                .filter_map(|s| s.as_str().map(String::from))
                .collect()
        });
        let parsed = self.craw_request(app, path, "craw/formParse", text, json!({}))?;
        Ok((
            classes,
            parsed["form"].clone(),
            model::diags_from_json(&parsed["diagnostics"]),
        ))
    }

    fn craw_surface_text(doc: &CrawDoc) -> String {
        model::to_rfm(&doc.file, &doc.classes)
    }

    /// Opens `.crawform` `path` in the designer.  `false`: it could not (the server cannot start, the
    /// text does not parse): the caller opens it as text.  While craw lsp is still starting the open is
    /// queued (the Design page says so) and done as soon as the server is ready.
    fn craw_load(&mut self, app: &mut App, path: &str) -> bool {
        if FORCE_TEXT.with(|f| f.get()) {
            return false;
        }
        let p = PathBuf::from(path);
        // No craw at all: nothing to wait for (the blank form stood in for the form until the wait ran out).
        if let Some(why) = self.craw_lsp_missing(&p) {
            self.craw_tools_missing(app, &p, &why);
            return true;
        }
        match self.craw_server_state(app, &p) {
            CrawServer::Ready => {}
            CrawServer::Starting => {
                self.craw_queue_open(app, &p);
                return true;
            }
            CrawServer::Failed(why) => {
                // Not given up at once: the server may be a moment away (a session that was just
                // remade, a slow process start); `craw_open_idle` gives up after a grace period.
                LAST_FAILURE.with(|f| *f.borrow_mut() = Some(why));
                self.craw_queue_open(app, &p);
                return true;
            }
        }
        START_RETRIED.with(|r| r.set(false));
        PENDING_OPEN.with(|q| *q.borrow_mut() = None);
        self.craw_banner(app, None);
        self.craw_load_ready(app, path)
    }

    /// The form is read and drawn (the server is ready).
    fn craw_load_ready(&mut self, app: &mut App, path: &str) -> bool {
        let p = PathBuf::from(path);
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) => {
                self.craw_report_failure(app, &p, &format!("could not read the file: {e}"));
                return false;
            }
        };
        let (classes, form, diags) = match self.craw_fetch(app, &p, &text) {
            Ok(v) => v,
            Err(e) => {
                // A server that is still busy (its first answer after the start, a loaded
                // machine) is asked again on the next idle, not given up (XCUT-10 kept the
                // blocking wait short, so the retry is what makes the first open reliable).
                if LAST_TIMED_OUT.with(|t| t.get()) && RETRY_ON_TIMEOUT.with(|r| r.get()) {
                    return false;
                }
                // A form rewritten on disk while the server is slow: not a failure to put in a dialog;
                // the open is queued and asked again as the first one is.
                if LAST_TIMED_OUT.with(|t| t.get()) {
                    PENDING_OPEN.with(|q| *q.borrow_mut() = Some((p.clone(), Instant::now())));
                    self.craw_banner(
                        app,
                        Some("craw lsp is busy... the form opens as soon as it answers."),
                    );
                    self.set_status(app, "craw lsp is busy; the form is read again in a moment.");
                    return false;
                }
                self.craw_report_failure(app, &p, &e);
                return false;
            }
        };
        let file = model::explicit_from_json(&form);
        self.craw_show(app, p, text, classes, file, diags, true)
    }

    /// Where craw lsp is: the session is started when it was never.  `Failed` only when a start was
    /// really tried (or the process ran and exited); a session not started yet, or whose start is held
    /// or queued, is `Starting`.
    fn craw_server_state(&mut self, app: &mut App, path: &Path) -> CrawServer {
        let state = self.craw_server_look(app, path);
        let CrawServer::Failed(_) = state else {
            return state;
        };
        // One more start before giving up: the first one may have met a locked or still-scanned
        // executable (a fresh install), or a server that died while starting.
        if START_RETRIED.with(|r| r.replace(true)) {
            return state;
        }
        for s in std::iter::once(&mut self.lsp)
            .chain(self.lsp_parked.iter_mut())
            .filter(|s| s.lang == "craw")
        {
            s.shutdown();
            s.tried = false;
        }
        self.craw_server_look(app, path)
    }

    fn craw_server_look(&mut self, app: &mut App, path: &Path) -> CrawServer {
        if let Some(l) = self.other_session(path) {
            self.with_session(app, l, path, |_, _| {});
        } else if self.lsp.lang == "craw" && self.lsp.client.is_none() && !self.lsp.tried {
            self.start_session_for(app, path);
        }
        let clients = |ide: &Self| {
            std::iter::once(&ide.lsp)
                .chain(ide.lsp_parked.iter())
                .filter(|s| s.lang == "craw")
                .filter_map(|s| s.client.as_ref())
                .map(|c| {
                    (
                        if c.is_ready() {
                            3
                        } else if c.is_running() {
                            2
                        } else {
                            1
                        },
                        c.stderr_tail(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let found = clients(self);
        match found.iter().map(|c| c.0).max() {
            Some(3) => return CrawServer::Ready,
            Some(2) => return CrawServer::Starting,
            Some(_) => {
                let used = self.craw_server_described(path);
                let mut why = format!("craw lsp ({used}) started but exited");
                if let Some(t) = found.iter().map(|c| c.1.trim()).find(|t| !t.is_empty()) {
                    why.push_str(&format!("; it wrote: {}", t.lines().last().unwrap_or("")));
                }
                return CrawServer::Failed(why);
            }
            None => {}
        }
        // No client at all: was a start ever tried?
        let tried = std::iter::once(&self.lsp)
            .chain(self.lsp_parked.iter())
            .any(|s| s.lang == "craw" && s.tried);
        if !tried {
            return CrawServer::Starting;
        }
        CrawServer::Failed(self.craw_not_started_reason(path))
    }

    fn craw_server_described(&self, path: &Path) -> String {
        let paths = self.tool_paths_for("craw", path);
        crate::lang::craw::find_mode(crate::lang::craw_tools::Mode::Lsp, &paths.toolchain)
            .map(|(p, _)| crate::lang::craw::describe_tool(&p))
            .unwrap_or_else(|| "not found".into())
    }

    /// Why no craw lsp process runs although a start was tried: it was not found (with where it was
    /// looked for), or it was found and could not be run.
    fn craw_not_started_reason(&self, path: &Path) -> String {
        let paths = self.tool_paths_for("craw", path);
        let configured = paths.server.trim();
        if !configured.is_empty() {
            return match crate::lang::find_on_path(configured) {
                Some(p) => format!(
                    "the configured craw lsp {} could not be started",
                    p.display()
                ),
                None => format!(
                    "the craw lsp set in Tools > Options > Languages ({configured}) does not exist"
                ),
            };
        }
        match crate::lang::craw::find_mode(crate::lang::craw_tools::Mode::Lsp, &paths.toolchain) {
            Some((p, args)) => format!(
                "{} could not be started",
                crate::workflow::command_line(&p.to_string_lossy(), &args)
            ),
            None => self
                .craw_lsp_missing(path)
                .unwrap_or_else(|| "craw lsp was not found".into()),
        }
    }

    fn craw_lsp_missing(&self, path: &Path) -> Option<String> {
        use crate::lang::LanguageServer;
        let paths = self.tool_paths_for("craw", path);
        if crate::lang::craw::CrawLsp.command(&paths).is_some() {
            return None;
        }
        let (server, craw) = (paths.server.trim(), paths.toolchain.trim());
        let looked = if !server.is_empty() {
            format!(
                "the craw lsp set in Tools > Options > Languages (Craw), {server}, does not exist"
            )
        } else if craw.is_empty() {
            let dirs: Vec<String> = crate::lang::craw::tool_dirs()
                .iter()
                .map(|d| d.display().to_string())
                .collect();
            format!(
                "there is no craw (nor craw-lsp) in {} or on the PATH",
                dirs.join(", ")
            )
        } else if crate::lang::find_on_path(craw).is_some() {
            format!(
                "the craw set in Tools > Options > Languages (Craw), {craw}, has no language server (craw lsp)"
            )
        } else {
            format!("the craw set in Tools > Options > Languages (Craw), {craw}, does not exist")
        };
        Some(format!(
            "Craw is not installed or not found: {looked}. Install the Craw tools, or set the path of craw in \
             Tools > Options > Languages (Craw); Help > Check Environment shows what is found"
        ))
    }

    fn craw_tools_missing(&mut self, app: &mut App, path: &Path, why: &str) {
        PENDING_OPEN.with(|q| *q.borrow_mut() = None);
        LAST_FAILURE.with(|f| *f.borrow_mut() = Some(why.to_string()));
        // The blank Form1 is no stand-in for the form (a form being designed stays).
        let blank = !self.form_closed
            && self
                .with_surface(app, |_, s| {
                    s.designer.file_name.is_none() && !s.designer.modified
                })
                .unwrap_or(false);
        if blank {
            self.set_form_shown(app, false);
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        self.add_message(
            app,
            format!("{}: not shown in the designer: {why}", path.display()),
            None,
        );
        let hint = crate::lang::by_id("craw")
            .and_then(|l| l.toolchain())
            .map_or("", |t| crate::lang::Toolchain::install_hint(t));
        if !MISSING_TOLD.with(|t| t.replace(true)) {
            MISSING_NOTICE.with(|n| {
                *n.borrow_mut() = Some(format!(
                    "Craw is not installed, or Final Forge cannot find it, so {name} cannot be shown in the form \
                     designer. It opens as text.\n\n{why}.\n\n{hint}"
                ))
            });
        }
        FORCE_TEXT.with(|f| f.set(true));
        self.open_file(app, path, None);
        FORCE_TEXT.with(|f| f.set(false));
        // After the tab: opening it puts the file's path on the status line.
        self.set_status(
            app,
            format!(
                "Craw is not installed or not found: {name} opened as text, not in the designer \
                 (Help > Check Environment; Tools > Options > Languages sets where craw is)."
            ),
        );
        self.craw_missing_notice(app);
    }

    fn craw_missing_notice(&mut self, app: &mut App) {
        if !self.form.ctl.visible() {
            return;
        }
        if let Some(text) = MISSING_NOTICE.with(|n| n.borrow_mut().take()) {
            app.message_dlg(
                "Final Forge",
                &text,
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
        }
    }

    /// The form opens when craw lsp is ready: the Design page is up meanwhile.
    fn craw_queue_open(&mut self, app: &mut App, path: &Path) {
        PENDING_OPEN.with(|q| *q.borrow_mut() = Some((path.to_path_buf(), Instant::now())));
        START_RETRIED.with(|r| r.set(false));
        self.set_form_shown(app, true);
        self.show_design_page(app);
        self.craw_banner(
            app,
            Some("Starting craw lsp... the form opens as soon as it is ready."),
        );
        self.set_status(app, "Starting craw lsp...");
    }

    /// Called when idle: completes a queued open, or gives it up for the text tab.
    fn craw_open_idle(&mut self, app: &mut App) {
        self.craw_missing_notice(app);
        let Some((path, since)) = PENDING_OPEN.with(|q| q.borrow().clone()) else {
            return;
        };
        self.poll_session(app, "craw");
        let waited = since.elapsed();
        match self.craw_server_state(app, &path) {
            CrawServer::Ready => {
                PENDING_OPEN.with(|q| *q.borrow_mut() = None);
                self.craw_banner(app, None);
                LAST_TIMED_OUT.with(|t| t.set(false));
                RETRY_ON_TIMEOUT.with(|r| r.set(waited < Duration::from_secs(90)));
                let opened = self.craw_load_ready(app, &path.to_string_lossy());
                RETRY_ON_TIMEOUT.with(|r| r.set(false));
                if opened {
                    self.set_status(app, format!("Opened {}.", path.display()));
                } else if LAST_TIMED_OUT.with(|t| t.get()) && waited < Duration::from_secs(90) {
                    // Busy, not failed: keep waiting (the original start time bounds it).
                    PENDING_OPEN.with(|q| *q.borrow_mut() = Some((path.clone(), since)));
                    self.craw_banner(
                        app,
                        Some("craw lsp is busy... the form opens as soon as it answers."),
                    );
                } else {
                    let why = LAST_FAILURE
                        .with(|f| f.borrow().clone())
                        .unwrap_or_else(|| "craw lsp could not read the form".into());
                    self.craw_open_as_text(app, &path, &why);
                }
            }
            CrawServer::Failed(why) if waited > Duration::from_secs(8) => {
                self.craw_open_as_text(app, &path, &why)
            }
            _ if waited > Duration::from_secs(90) => {
                self.craw_open_as_text(app, &path, "craw lsp did not become ready in 90 seconds")
            }
            _ => {}
        }
    }

    /// The designer cannot show the form: the reason goes to the Design page's banner, the status
    /// line and the Messages pane (the form then opens as text).
    fn craw_report_failure(&mut self, app: &mut App, path: &Path, why: &str) {
        LAST_FAILURE.with(|f| *f.borrow_mut() = Some(why.to_string()));
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        self.craw_banner(
            app,
            Some(&format!(
                "{name} opens as text, not in the designer: {why}."
            )),
        );
        self.set_status(app, format!("{name} is not shown in the designer: {why}."));
        self.add_message(
            app,
            format!("{}: not shown in the designer: {why}", path.display()),
            None,
        );
        app.message_dlg(
            "Final Forge",
            &format!("{name} cannot be shown in the form designer, so it opens as text.\n\nReason: {why}.\n\nThe Craw tools are looked for in the craw folder beside Final Forge, then Tools > Options > Languages (Craw), CRAW_BIN_DIR, ~/.cargo/bin and the PATH."),
            MsgDlgType::Warning,
            MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
        );
    }

    /// The designer cannot have the form: it opens in a code tab, with a banner on the Design page
    /// and in the status line saying why.
    fn craw_open_as_text(&mut self, app: &mut App, path: &Path, why: &str) {
        PENDING_OPEN.with(|q| *q.borrow_mut() = None);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if LAST_FAILURE.with(|f| f.borrow().as_deref() != Some(why)) {
            self.craw_report_failure(app, path, why);
        }
        FORCE_TEXT.with(|f| f.set(true));
        self.open_file(app, path, None);
        FORCE_TEXT.with(|f| f.set(false));
        self.set_status(
            app,
            format!("{name} opened as text, not in the designer: {why}."),
        );
    }

    /// A line across the top of the Design page (`None`: gone).
    fn craw_banner(&mut self, app: &mut App, text: Option<&str>) {
        let Some(page) = self.design_page else { return };
        let mut id = BANNER.with(|b| b.get()).filter(|id| app.exists(*id));
        if id.is_none() && text.is_some() {
            let l = app.create_control::<Label>(Some(self.me()), page.id());
            app[l].ctl.set_align(Align::Top);
            app[l].ctl.set_bounds(0, 0, 400, 22);
            id = Some(l.id());
            BANNER.with(|b| b.set(id));
        }
        let Some(id) = id else { return };
        if let Some(l) = app.get_mut::<Label>(id) {
            l.set_caption(format!("  {}", text.unwrap_or_default()));
            l.ctl.set_visible(text.is_some());
        }
    }

    /// Puts `file` on a new surface.
    #[allow(clippy::too_many_arguments)]
    fn craw_show(
        &mut self,
        app: &mut App,
        path: PathBuf,
        text: String,
        classes: Classes,
        file: Obj,
        diags: Vec<Diag>,
        fresh: bool,
    ) -> bool {
        let extra: Vec<String> = file.walk().iter().map(|o| o.class.clone()).collect();
        register_classes(app, &classes, &extra, &file.class);
        LAST_FAILURE.with(|f| *f.borrow_mut() = None);
        let doc = CrawDoc {
            path: path.clone(),
            text,
            classes,
            file,
            base: Obj::default(),
            snapshot: String::new(),
            diags,
            error: None,
            swapped_palette: false,
        };
        let rfm = Self::craw_surface_text(&doc);
        if fresh {
            self.reset_design_root(app, &doc.file.class.clone(), &doc.file.name.clone());
        }
        let r = self.with_surface(app, |app, s| {
            let r = s.restore(app, &rfm);
            if r.is_ok() {
                s.designer.undo.clear();
                s.designer.redo.clear();
                s.designer.saved = Some(s.snapshot(app));
                s.designer.file_name = Some(path.to_string_lossy().to_string());
                s.designer.modified = false;
            }
            r
        });
        match r {
            Some(Ok(_)) => {}
            Some(Err(e)) => {
                self.set_status(app, format!("The form could not be drawn: {e}"));
                return false;
            }
            None => return false,
        }
        let mut doc = doc;
        if let Some(root) = self.design_root {
            doc.base = tree_to_model(app, root, &doc.classes);
        }
        doc.snapshot = self
            .with_surface(app, |app, s| s.snapshot(app))
            .unwrap_or_default();
        DOC.with(|d| *d.borrow_mut() = Some(doc));
        self.craw_palette(app);
        self.set_form_shown(app, true);
        self.file_stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        self.sync_project_root(app);
        self.place_root(app);
        let name = self
            .design_root
            .and_then(|r| app.get_dyn(r))
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        self.form.set_caption(format!("Final Forge - {name}"));
        let file_name = path
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        if let Some(p) = self.rfm_page.and_then(|p| app.get_mut::<TabSheet>(p)) {
            p.set_caption(file_name);
        }
        self.rfm_shown = None;
        self.refresh_rfm_page(app);
        self.craw_report(app);
        self.refresh(app);
        true
    }

    /// The palette lists the form's component classes. A class of the standard CCL palette sits on its
    /// standard page (pages and class order as `standard_categories()`); the others keep the page of the
    /// file that defines them, after the standard pages.
    fn craw_palette(&mut self, app: &mut App) {
        let Some(pages) = DOC.with(|d| {
            d.borrow()
                .as_ref()
                .map(|d| d.classes.palette(Some(&d.file.class)))
        }) else {
            return;
        };
        let known: std::collections::HashSet<&str> = pages
            .iter()
            .flat_map(|(_, cs)| cs.iter().map(|c| c.as_str()))
            .collect();
        let mut cats: Vec<palette::PaletteCategory> = Vec::new();
        for std_cat in palette::standard_categories() {
            let classes: Vec<String> = std_cat
                .classes
                .iter()
                .filter(|c| known.contains(c.as_str()))
                .cloned()
                .collect();
            if !classes.is_empty() {
                cats.push(palette::PaletteCategory {
                    name: std_cat.name,
                    classes,
                    expanded: true,
                });
            }
        }
        let standard: std::collections::HashSet<String> = palette::standard_categories()
            .into_iter()
            .flat_map(|c| c.classes)
            .collect();
        for (page, classes) in &pages {
            let extra: Vec<String> = classes
                .iter()
                .filter(|c| !standard.contains(c.as_str()))
                .cloned()
                .collect();
            // What the built-in library has besides the standard palette's classes (aliases such as `Grid`, the
            // `*Base` classes, a menu's or a wizard's children) is not placed on a form: not on the palette.
            if extra.is_empty() || page == "Standard" {
                continue;
            }
            match cats.iter_mut().find(|c| &c.name == page) {
                Some(c) => c.classes.extend(extra),
                None => cats.push(palette::PaletteCategory {
                    name: page.clone(),
                    classes: extra,
                    expanded: true,
                }),
            }
        }
        if let Some(p) = self
            .palette
            .and_then(|p| app.get_mut::<palette::ComponentPalette>(p))
        {
            // The pages the standard palette does not have (the installed packages') stay, as they were, after
            // the Craw pages: every CCL component is on the palette, whichever language the form is in.
            let saved = SAVED_PALETTE.with(|s| {
                s.borrow_mut()
                    .get_or_insert_with(|| p.categories().to_vec())
                    .clone()
            });
            let std_pages: std::collections::HashSet<String> = palette::standard_categories()
                .into_iter()
                .map(|c| c.name)
                .collect();
            for page in saved
                .into_iter()
                .filter(|c| !std_pages.contains(&c.name) && c.name != "Project")
            {
                match cats.iter_mut().find(|c| c.name == page.name) {
                    Some(c) => {
                        let new: Vec<String> = page
                            .classes
                            .into_iter()
                            .filter(|k| !c.classes.contains(k))
                            .collect();
                        c.classes.extend(new);
                    }
                    None => cats.push(page),
                }
            }
            p.set_categories(cats);
        }
        DOC.with(|d| {
            if let Some(d) = d.borrow_mut().as_mut() {
                d.swapped_palette = true;
            }
        });
    }

    /// Another kind of form opens (or the Craw form closes): the standard palette is back.
    fn craw_leave(&mut self, app: &mut App) {
        let was = DOC.with(|d| d.borrow_mut().take());
        if let Some(std) = STANDARD.with(|s| s.borrow_mut().take()) {
            app.classes = std;
        }
        if was.is_some_and(|d| d.swapped_palette)
            && let Some(p) = self
                .palette
                .and_then(|p| app.get_mut::<palette::ComponentPalette>(p))
        {
            // Back as they were: the standard_categories() alone would lose the installed packages' pages.
            let saved = SAVED_PALETTE.with(|s| s.borrow_mut().take());
            p.set_categories(saved.unwrap_or_else(palette::standard_categories));
        } else {
            SAVED_PALETTE.with(|s| *s.borrow_mut() = None);
        }
    }

    /// The components the diagnostics are about get a badge on the surface (and the messages as
    /// their hint); the ones that had one and have none lose it.
    fn craw_badges(&mut self, app: &mut App) {
        let badges: HashMap<String, (bool, String)> = DOC.with(|d| {
            let d = d.borrow();
            let mut out: HashMap<String, (bool, String)> = HashMap::new();
            if let Some(d) = d.as_ref() {
                for diag in &d.diags {
                    if let Some(comp) = model::component_at_line(&d.text, diag.line) {
                        let e = out.entry(comp).or_insert((false, String::new()));
                        e.0 |= diag.error;
                        if !e.1.is_empty() {
                            e.1.push('\n');
                        }
                        e.1.push_str(&format!(
                            "{}: {}",
                            if diag.error { "Error" } else { "Warning" },
                            diag.message
                        ));
                    }
                }
            }
            out
        });
        BADGES.with(|b| *b.borrow_mut() = badges.clone());
        let Some(root) = self.design_root else { return };
        let mut todo = vec![root];
        while let Some(id) = todo.pop() {
            todo.extend(app.registry.owned_by(id));
            let name = app
                .get_dyn(id)
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            let hint = badges.get(&name).map(|b| b.1.clone()).unwrap_or_default();
            if let Some(c) = app.get_mut::<CrawComponent>(id) {
                c.ctl.set_hint(hint.clone());
                c.ctl.set_show_hint(!hint.is_empty());
            }
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().invalidate();
            }
        }
    }

    /// The paired code file or the form changed under the surface (a handler stub was written):
    /// the server checks the form again, so warnings that are no longer true go.
    fn craw_refresh_diagnostics(&mut self, app: &mut App) {
        let Some((path, text)) = DOC.with(|d| {
            d.borrow()
                .as_ref()
                .map(|d| (d.path.clone(), d.text.clone()))
        }) else {
            return;
        };
        if !matches!(self.craw_server_state(app, &path), CrawServer::Ready) {
            return;
        }
        if let Ok(v) = self.craw_request(app, &path, "craw/formParse", &text, json!({})) {
            let diags = model::diags_from_json(&v["diagnostics"]);
            DOC.with(|d| {
                if let Some(d) = d.borrow_mut().as_mut() {
                    d.diags = diags;
                }
            });
            self.craw_report(app);
        }
    }

    /// Diagnostics of the server for the form: status line and the Messages pane.
    fn craw_report(&mut self, app: &mut App) {
        let (path, diags, error) = DOC
            .with(|d| {
                d.borrow()
                    .as_ref()
                    .map(|d| (d.path.clone(), d.diags.clone(), d.error.clone()))
            })
            .unwrap_or_default();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        self.craw_badges(app);
        self.clear_messages(app);
        for d in &diags {
            let line = d.line + 1;
            let level = if d.error { "error" } else { "warning" };
            let m = crate::lang::BuildMessage {
                level: level.into(),
                text: d.message.clone(),
                file: Some(path.clone()),
                line,
                column: 1,
                detail: String::new(),
            };
            self.add_message(
                app,
                format!("{name}({line}): {level}: {}", d.message),
                Some(m),
            );
        }
        if let Some(e) = error {
            self.set_status(app, format!("The form has an error: {e}"));
        } else if !diags.is_empty() {
            let errors = diags.iter().filter(|d| d.error).count();
            self.set_status(
                app,
                format!(
                    "{name}: {errors} error(s), {} warning(s) (see Messages).",
                    diags.len() - errors
                ),
            );
        }
    }

    /// Brings the text up to date with the surface: the changes since the text last matched become
    /// `craw/formEdit` ops; the server's text replaces the form's text.  `force`: also while a drag
    /// is on.
    fn craw_sync(&mut self, app: &mut App, force: bool) {
        if !self.craw_active() {
            return;
        }
        let Some(root) = self.design_root else { return };
        let Some(dragging) = self.with_surface(app, |_, s| s.designer.is_dragging()) else {
            return;
        };
        if dragging && !force {
            return;
        }
        // A control dropped (or moved) past the form's edge is pulled back inside.
        self.craw_clamp_into_form(app, root);
        let Some(snap) = self.with_surface(app, |app, s| s.snapshot(app)) else {
            return;
        };
        let Some((path, text, classes, base, file, last)) = DOC.with(|d| {
            d.borrow().as_ref().map(|d| {
                (
                    d.path.clone(),
                    d.text.clone(),
                    d.classes.clone(),
                    d.base.clone(),
                    d.file.clone(),
                    d.snapshot.clone(),
                )
            })
        }) else {
            return;
        };
        if snap == last {
            return;
        }
        let cur = tree_to_model(app, root, &classes);
        let ops = model::diff(&base, &cur, &file, &classes);
        if ops.is_empty() {
            DOC.with(|d| {
                if let Some(d) = d.borrow_mut().as_mut() {
                    d.snapshot = snap;
                    d.base = cur;
                }
            });
            return;
        }
        match self.craw_request(app, &path, "craw/formEdit", &text, json!({ "edits": ops })) {
            Ok(v) => {
                let new_text = v["text"].as_str().unwrap_or(&text).to_string();
                let file = model::explicit_from_json(&v["form"]);
                let diags = model::diags_from_json(&v["diagnostics"]);
                DOC.with(|d| {
                    if let Some(d) = d.borrow_mut().as_mut() {
                        d.text = new_text;
                        d.file = file;
                        d.diags = diags;
                        d.base = cur;
                        d.snapshot = snap;
                        d.error = None;
                    }
                });
                self.craw_report(app);
            }
            Err(e) => {
                // All or nothing: the surface goes back to the last good form.
                let rfm = DOC
                    .with(|d| d.borrow().as_ref().map(Self::craw_surface_text))
                    .unwrap_or_default();
                let after = self.with_surface(app, |app, s| {
                    s.drop_checkpoint();
                    let _ = s.restore(app, &rfm);
                    s.snapshot(app)
                });
                DOC.with(|d| {
                    if let Some(d) = d.borrow_mut().as_mut() {
                        d.error = Some(e.clone());
                        d.snapshot = after.unwrap_or_default();
                        if let Some(root) = self.design_root {
                            d.base = tree_to_model(app, root, &d.classes);
                        }
                    }
                });
                self.set_status(app, format!("That change was not made: {e}"));
            }
        }
    }

    /// Moves every control just dropped or moved (its place is not what the text says) that sticks
    /// out of its parent back inside (a control wider or taller than its parent keeps the parent's
    /// top left).  Shrinking the form leaves the others where they are.
    fn craw_clamp_into_form(&mut self, app: &mut App, root: ComponentId) -> bool {
        let known: HashMap<String, (Option<i64>, Option<i64>)> = DOC.with(|d| {
            d.borrow()
                .as_ref()
                .map(|d| {
                    d.base
                        .walk()
                        .iter()
                        .map(|o| {
                            (
                                o.name.clone(),
                                (
                                    o.props.get("left").and_then(Json::as_i64),
                                    o.props.get("top").and_then(Json::as_i64),
                                ),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default()
        });
        let mut changed = false;
        let mut todo = vec![root];
        while let Some(parent) = todo.pop() {
            let Some((pw, ph)) = app
                .control(parent)
                .map(|c| (c.ctl().width(), c.ctl().height()))
            else {
                continue;
            };
            for kid in app.registry.owned_by(parent) {
                if app.get::<CrawComponent>(kid).is_none() {
                    continue;
                }
                todo.push(kid);
                let name = app
                    .get_dyn(kid)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default();
                let Some(c) = app.control_mut(kid) else {
                    continue;
                };
                let ctl = c.ctl_mut();
                let (l, t, w, h) = (ctl.left(), ctl.top(), ctl.width(), ctl.height());
                if known.get(&name) == Some(&(Some(l as i64), Some(t as i64))) {
                    continue;
                }
                let (nl, nt) = (l.min(pw - w).max(0), t.min(ph - h).max(0));
                if (nl, nt) != (l, t) {
                    ctl.set_bounds(nl, nt, w, h);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Saves the form's text to `path` (and the form code in the paired `.craw`, if it has the block).
    fn craw_save(&mut self, app: &mut App, path: &str) -> bool {
        let paired = Path::new(path).with_extension("craw");
        if !self.flush_doc(app, &paired) {
            return false;
        }
        self.craw_sync(app, true);
        let Some(text) = current_text() else {
            return false;
        };
        if let Err(e) = std::fs::write(path, &text) {
            self.set_status(app, format!("Could not save {path}: {e}"));
            return false;
        }
        self.with_surface(app, |app, s| {
            s.designer.saved = Some(s.snapshot(app));
            s.designer.file_name = Some(path.to_string());
            s.designer.modified = false;
        });
        self.file_stamp = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        // The form code of the paired file.
        let mut note = String::new();
        if let Ok(code) = std::fs::read_to_string(&paired)
            && code.lines().any(|l| l.starts_with(GENERATED_START))
            && let Ok(g) =
                self.craw_request(app, Path::new(path), "craw/formGenerate", &text, json!({}))
            && let Some(gen_code) = g["craw"].as_str()
        {
            let stem = Path::new(path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if let Some(new) = with_generated_block(&code, &stem, gen_code)
                && new != code
            {
                if let Err(e) = ccl::fsutil::write_atomic(&paired, new) {
                    self.set_status(app, format!("Could not write {}: {e}", paired.display()));
                    return false;
                } else {
                    if self.doc_index(&paired).is_some() {
                        self.reload_doc(app, &paired);
                    }
                    note = format!(
                        " and the form code in {}",
                        paired
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    );
                }
            }
        }
        self.sync_project_root(app);
        self.set_status(app, format!("Saved {path}{note}."));
        true
    }

    /// The text tab applies the text it was edited to: the surface is rebuilt from it.  Text that does
    /// not parse leaves the surface as it was (the error is shown, the text kept).
    fn craw_apply_text(&mut self, app: &mut App) -> bool {
        let Some(shown) = self.rfm_shown.take() else {
            return true;
        };
        let text = self
            .rfm_memo
            .and_then(|m| app.get::<ccl::extra::CodeEdit>(m))
            .map(|m| m.text())
            .unwrap_or_default();
        if text.trim() == shown.trim() {
            return true;
        }
        let Some((path, classes)) = DOC.with(|d| {
            d.borrow()
                .as_ref()
                .map(|d| (d.path.clone(), d.classes.clone()))
        }) else {
            self.rfm_shown = Some(shown);
            return false;
        };
        match self.craw_request(app, &path, "craw/formParse", &text, json!({})) {
            Ok(v) => {
                let file = model::explicit_from_json(&v["form"]);
                let diags = model::diags_from_json(&v["diagnostics"]);
                let extra: Vec<String> = file.walk().iter().map(|o| o.class.clone()).collect();
                register_classes(app, &classes, &extra, &file.class);
                let rfm = model::to_rfm(&file, &classes);
                let r = self.with_surface(app, |app, s| {
                    s.checkpoint(app);
                    let r = s.restore(app, &rfm).map(|_| ());
                    if r.is_err() {
                        s.drop_checkpoint();
                    } else {
                        s.designer.modified = true;
                    }
                    r
                });
                if let Some(Ok(())) = r {
                    let base = self
                        .design_root
                        .map(|root| tree_to_model(app, root, &classes))
                        .unwrap_or_default();
                    let snap = self
                        .with_surface(app, |app, s| s.snapshot(app))
                        .unwrap_or_default();
                    DOC.with(|d| {
                        if let Some(d) = d.borrow_mut().as_mut() {
                            d.text = text;
                            d.file = file;
                            d.diags = diags;
                            d.base = base;
                            d.snapshot = snap;
                            d.error = None;
                        }
                    });
                    self.craw_report(app);
                    self.set_status(app, "Applied the edited form text.");
                    self.refresh(app);
                    true
                } else {
                    self.rfm_shown = Some(shown);
                    self.set_status(app, "Could not apply the edited form to the designer.");
                    false
                }
            }
            Err(e) => {
                // Keep the text, and go back to it so it can be fixed; the surface shows the last good form.
                self.rfm_shown = Some(shown);
                DOC.with(|d| {
                    if let Some(d) = d.borrow_mut().as_mut() {
                        d.error = Some(e.clone());
                    }
                });
                if let (Some(pages), Some(page)) = (self.rfm_group(app), self.rfm_page)
                    && let Some(pc) = app.get_mut::<PageControl>(pages)
                {
                    pc.set_active_page(Some(page.id()));
                }
                self.set_status(
                    app,
                    format!(
                        "The form text has an error (the designer keeps the last good form): {e}"
                    ),
                );
                false
            }
        }
    }
}

#[cfg(test)]
mod generated_block_tests {
    use super::with_generated_block;
    use crate::lang::craw_forms::{GENERATED_END, GENERATED_START};

    #[test]
    fn a_crawform_save_replaces_only_the_generated_block() {
        crate::register();
        let code = format!(
            "import ui\n{GENERATED_START} a.crawform on save; do not edit between these lines ---\nold\n{GENERATED_END}\nprint(1)\n"
        );
        let new = with_generated_block(&code, "a", "def create_A():\n    return None\n").unwrap();
        assert!(
            new.contains("def create_A") && !new.contains("old") && new.ends_with("print(1)\n")
        );
        assert!(with_generated_block("x = 1\n", "a", "g").is_none());
    }
}

#[cfg(test)]
mod list_look_tests {
    use super::column_starts;

    #[test]
    fn tab_separated_cells_start_each_column_after_the_widest_cell_of_the_one_before() {
        let rows = ["Rest\tNet\tCalls".to_string(), "Scheduler\tNet".to_string()];
        let starts = column_starts(&rows, |s| s.len() as i32 * 7);
        assert_eq!(starts, vec![0, 9 * 7 + 24, 9 * 7 + 24 + 3 * 7 + 24]);
        assert_eq!(
            column_starts(&["one cell".to_string()], |s| s.len() as i32),
            vec![0]
        );
    }
}
