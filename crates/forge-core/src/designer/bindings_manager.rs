//! The Bindings Manager (Delphi's BindingsList editor): every binding of
//! the form in one list, grouped by source, by target or by kind, with
//! aligned columns (what flows where, the mode, the format or converter,
//! the status of each, a red mark on one that does not work) and the
//! commands New, Edit, Delete (several at once), Duplicate, Go to Target
//! and Show in Designer.  A filter box narrows the list.  Each edit is one
//! undo step of the designer.
//!
//! The list is [`BindingsList`], drawn by itself; the model behind it is
//! [`items`] and [`rows`], tested without a screen.  Design-time only.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::app::App;
use ccl::component::{ComponentId, Handle};
use ccl::controls::*;
use ccl::event::Event;
use ccl::forms::Form;
use ccl::graphics::{Canvas, FillRule, PenStyle, round_rect_path};
use ccl::messages::*;
use ccl::stdctrls::{Button, ComboBox, ComboBoxStyle, Edit, Label};
use ccl::types::*;

use super::DesignSurface;
use super::bindings as b;
use super::iconbar::{self, IconBar, tool};
use super::uml::links;
use super::uml::view::colors;

/// How the list is grouped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupBy {
    #[default]
    Source,
    Target,
    Kind,
}

impl GroupBy {
    pub const ALL: [GroupBy; 3] = [GroupBy::Source, GroupBy::Target, GroupBy::Kind];
    pub fn caption(self) -> &'static str {
        match self {
            GroupBy::Source => "Source",
            GroupBy::Target => "Target",
            GroupBy::Kind => "Kind",
        }
    }
}

/// What kind of binding an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BindingKind {
    /// A property bound to a field or a property.
    Property,
    /// A list control filled from a list.
    List,
    /// A property shown from a template of several values.
    Template,
}

impl BindingKind {
    pub fn caption(self) -> &'static str {
        match self {
            BindingKind::Property => "Property bindings",
            BindingKind::List => "List bindings",
            BindingKind::Template => "Templates",
        }
    }
}

/// One binding as the manager shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ManagerItem {
    pub binding: ComponentId,
    pub name: String,
    pub kind: BindingKind,
    pub source: String,
    /// `Source.Path` (`Source[DisplayPath]` for a list).
    pub from: String,
    pub target: String,
    /// `Target.Property` (`Target` for a list).
    pub to: String,
    pub mode: String,
    /// The format string, the converter, or both.
    pub format: String,
    /// What is wrong (`None`: it looks right).
    pub status: Option<String>,
}

impl ManagerItem {
    /// The text the filter looks in.
    fn haystack(&self) -> String {
        format!(
            "{} {} {} {} {} {}",
            self.name,
            self.from,
            self.to,
            self.mode,
            self.format,
            self.status.as_deref().unwrap_or("")
        )
        .to_lowercase()
    }
}

fn text_of(app: &App, id: ComponentId, prop: &str) -> String {
    app.get_dyn(id)
        .and_then(|c| c.get_prop(prop))
        .map(|v| v.to_text())
        .unwrap_or_default()
}

fn ref_name(app: &App, id: ComponentId, prop: &str) -> String {
    app.get_dyn(id)
        .and_then(|c| c.get_prop(prop))
        .and_then(|v| v.as_ref().flatten())
        .and_then(|r| app.get_dyn(r))
        .map(|c| c.name().to_string())
        .unwrap_or_default()
}

/// Every binding of form `root`, in creation order.
pub fn items(app: &App, root: ComponentId) -> Vec<ManagerItem> {
    b::form_bindings(app, root)
        .into_iter()
        .map(|id| {
            let list = app
                .get_dyn(id)
                .is_some_and(|c| c.class_name() == "ListBinding");
            let source = ref_name(app, id, "Source");
            let target = ref_name(app, id, "Target");
            let or = |s: &str, none: &str| {
                if s.is_empty() {
                    none.to_string()
                } else {
                    s.to_string()
                }
            };
            let (kind, from, to, mode) = if list {
                let path = text_of(app, id, "DisplayPath");
                (
                    BindingKind::List,
                    format!("{}[{path}]", or(&source, "(no source)")),
                    or(&target, "(no target)"),
                    "List".to_string(),
                )
            } else {
                let path = text_of(app, id, "SourcePath");
                let mode = text_of(app, id, "Mode");
                let kind = if path.contains('{') {
                    BindingKind::Template
                } else {
                    BindingKind::Property
                };
                let from = if path.is_empty() {
                    or(&source, "(no source)")
                } else {
                    format!("{}.{path}", or(&source, "(no source)"))
                };
                (
                    kind,
                    from,
                    format!(
                        "{}.{}",
                        or(&target, "(no target)"),
                        text_of(app, id, "TargetProperty")
                    ),
                    mode.strip_prefix("bm").unwrap_or(&mode).to_string(),
                )
            };
            let fmt = if list {
                String::new()
            } else {
                text_of(app, id, "FormatString")
            };
            let conv = if list {
                String::new()
            } else {
                text_of(app, id, "Converter")
            };
            let format = match (fmt.is_empty(), conv.is_empty()) {
                (false, false) => format!("{fmt} \u{00B7} {conv}"),
                (false, true) => fmt,
                (true, false) => conv,
                (true, true) => String::new(),
            };
            ManagerItem {
                binding: id,
                name: app
                    .get_dyn(id)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default(),
                kind,
                source,
                from,
                target,
                to,
                mode,
                format,
                status: b::binding_status(app, id),
            }
        })
        .collect()
}

/// A line of the manager's list.
#[derive(Clone, Debug, PartialEq)]
pub enum ManagerRow {
    /// A group's heading and how many it holds.
    Group(String, usize),
    Item(ManagerItem),
}

/// The list's lines: `items` that match `filter` (every word, anywhere,
/// ignoring case), grouped by `group` (groups sorted by name, kinds in
/// their order, items in creation order); `collapsed` groups show their
/// heading only.
pub fn rows(
    items: &[ManagerItem],
    group: GroupBy,
    filter: &str,
    collapsed: &[String],
) -> Vec<ManagerRow> {
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    let shown: Vec<&ManagerItem> = items
        .iter()
        .filter(|i| {
            let h = i.haystack();
            words.iter().all(|w| h.contains(w))
        })
        .collect();
    let key = |i: &ManagerItem| -> (u8, String) {
        match group {
            GroupBy::Source => (
                0,
                if i.source.is_empty() {
                    "(no source)".into()
                } else {
                    i.source.clone()
                },
            ),
            GroupBy::Target => (
                0,
                if i.target.is_empty() {
                    "(no target)".into()
                } else {
                    i.target.clone()
                },
            ),
            GroupBy::Kind => (i.kind as u8, i.kind.caption().to_string()),
        }
    };
    let mut groups: Vec<((u8, String), Vec<&ManagerItem>)> = Vec::new();
    for i in shown {
        let k = key(i);
        match groups.iter_mut().find(|g| g.0.1.eq_ignore_ascii_case(&k.1)) {
            Some(g) => g.1.push(i),
            None => groups.push((k, vec![i])),
        }
    }
    groups.sort_by(|a, b| {
        a.0.0
            .cmp(&b.0.0)
            .then_with(|| a.0.1.to_lowercase().cmp(&b.0.1.to_lowercase()))
    });
    let mut out = Vec::new();
    for ((_, title), members) in groups {
        let shut = collapsed.iter().any(|c| c.eq_ignore_ascii_case(&title));
        out.push(ManagerRow::Group(title, members.len()));
        if !shut {
            out.extend(members.into_iter().map(|i| ManagerRow::Item(i.clone())));
        }
    }
    out
}

// ---- the list control -----------------------------------------------------

/// The manager's list: group headings and bindings in aligned columns,
/// several selected at once (Ctrl+click, Shift+click, Shift+arrows,
/// Ctrl+A), headings folded by a click or Left/Right.  Enter (or a double
/// click) asks to edit, Delete to delete.
pub struct BindingsList {
    pub ctl: ControlBase,
    rows: Vec<ManagerRow>,
    /// Selected bindings.
    selected: Vec<ComponentId>,
    /// The row with the keyboard focus.
    cursor: usize,
    /// Where a Shift selection started.
    anchor: usize,
    top: usize,
    hover: Option<usize>,
    pub collapsed: Vec<String>,
    /// The user asks to edit the cursor's binding (Enter, double click).
    pub on_activate: Event<()>,
    /// Delete was pressed.
    pub on_delete: Event<()>,
    /// The selection changed, or a group was folded (the dialog refills).
    pub on_changed: Event<()>,
    /// A heading was folded or unfolded.
    pub on_fold: Event<()>,
    last_mouse: Point,
}

impl std::fmt::Debug for BindingsList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BindingsList({} rows)", self.rows.len())
    }
}

impl Default for BindingsList {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(500, 300);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        BindingsList {
            ctl,
            rows: Vec::new(),
            selected: Vec::new(),
            cursor: 0,
            anchor: 0,
            top: 0,
            hover: None,
            collapsed: Vec::new(),
            on_activate: Event::new(),
            on_delete: Event::new(),
            on_changed: Event::new(),
            on_fold: Event::new(),
            last_mouse: Point::new(0, 0),
        }
    }
}

/// Heights and column layout of the list (logical pixels).
pub const ROW_H: i32 = 26;
pub const HEAD_H: i32 = 28;

impl BindingsList {
    pub fn rows(&self) -> &[ManagerRow] {
        &self.rows
    }

    /// New lines, keeping the selection (by binding) and the cursor.
    pub fn set_rows(&mut self, rows: Vec<ManagerRow>) {
        let at = self.cursor_binding();
        self.selected.retain(|s| {
            rows.iter()
                .any(|r| matches!(r, ManagerRow::Item(i) if i.binding == *s))
        });
        self.rows = rows;
        self.cursor = at
            .and_then(|b| self.index_of(b))
            .or_else(|| self.first_item())
            .unwrap_or(0)
            .min(self.rows.len().saturating_sub(1));
        if self.selected.is_empty()
            && let Some(ManagerRow::Item(i)) = self.rows.get(self.cursor)
        {
            self.selected = vec![i.binding];
        }
        self.anchor = self.cursor;
        self.ensure_visible();
        self.ctl.invalidate();
    }

    fn first_item(&self) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| matches!(r, ManagerRow::Item(_)))
    }

    fn index_of(&self, b: ComponentId) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| matches!(r, ManagerRow::Item(i) if i.binding == b))
    }

    /// The binding of the row with the keyboard focus.
    pub fn cursor_binding(&self) -> Option<ComponentId> {
        match self.rows.get(self.cursor) {
            Some(ManagerRow::Item(i)) => Some(i.binding),
            _ => None,
        }
    }

    /// The selected bindings, in list order.
    pub fn selected(&self) -> Vec<ComponentId> {
        self.rows
            .iter()
            .filter_map(|r| match r {
                ManagerRow::Item(i) if self.selected.contains(&i.binding) => Some(i.binding),
                _ => None,
            })
            .collect()
    }

    pub fn select(&mut self, ids: &[ComponentId]) {
        self.selected = ids.to_vec();
        if let Some(i) = ids.first().and_then(|b| self.index_of(*b)) {
            self.cursor = i;
            self.anchor = i;
        }
        self.ensure_visible();
        self.ctl.invalidate();
    }

    fn visible_rows(&self) -> usize {
        (((self.ctl.height() - HEAD_H).max(ROW_H)) / ROW_H) as usize
    }

    fn ensure_visible(&mut self) {
        let n = self.visible_rows().max(1);
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + n {
            self.top = self.cursor + 1 - n;
        }
        self.top = self.top.min(self.rows.len().saturating_sub(n));
    }

    fn row_at(&self, y: i32) -> Option<usize> {
        if y < HEAD_H {
            return None;
        }
        let i = self.top + ((y - HEAD_H) / ROW_H) as usize;
        (i < self.rows.len()).then_some(i)
    }

    /// The columns' left edges and the right edge.
    fn columns(&self) -> [i32; 5] {
        let w = self.ctl.width().max(300);
        let flow = 34 + (w - 34) * 42 / 100;
        let mode = flow + (w - 34) * 11 / 100;
        let fmt = mode + (w - 34) * 15 / 100;
        [0, flow, mode, fmt, w]
    }

    /// Folds or unfolds heading `title`.
    pub fn toggle_group(&mut self, app: &mut App, title: &str) {
        if self.collapsed.iter().any(|c| c.eq_ignore_ascii_case(title)) {
            self.collapsed.retain(|c| !c.eq_ignore_ascii_case(title));
        } else {
            self.collapsed.push(title.to_string());
        }
        ccl::fire!(self.on_fold, app, self, &mut ());
    }

    fn move_cursor(&mut self, app: &mut App, to: usize, extend: bool, toggle: bool) {
        if self.rows.is_empty() {
            return;
        }
        let to = to.min(self.rows.len() - 1);
        self.cursor = to;
        if extend {
            let (a, z) = (self.anchor.min(to), self.anchor.max(to));
            self.selected = self.rows[a..=z]
                .iter()
                .filter_map(|r| {
                    if let ManagerRow::Item(i) = r {
                        Some(i.binding)
                    } else {
                        None
                    }
                })
                .collect();
        } else if toggle {
            if let ManagerRow::Item(i) = &self.rows[to] {
                if let Some(k) = self.selected.iter().position(|s| *s == i.binding) {
                    self.selected.remove(k);
                } else {
                    self.selected.push(i.binding);
                }
            }
            self.anchor = to;
        } else {
            self.selected = match &self.rows[to] {
                ManagerRow::Item(i) => vec![i.binding],
                ManagerRow::Group(..) => Vec::new(),
            };
            self.anchor = to;
        }
        self.ensure_visible();
        self.ctl.invalidate();
        ccl::fire!(self.on_changed, app, self, &mut ());
    }
}

ccl::impl_component!(BindingsList, class = "BindingsList", control = ctl);

impl ccl::component::Component for BindingsList {}

/// A small picture of a binding's kind, `s` pixels square at `(x, y)`.
fn kind_icon(
    c: &mut dyn Canvas,
    kind: BindingKind,
    x: i32,
    y: i32,
    s: i32,
    color: Color,
    back: Color,
) {
    let (x, y, s) = (x as f64, y as f64, s as f64);
    let fill = |c: &mut dyn Canvas, p: Vec<(f64, f64)>, col: Color| {
        let was = c.set_antialias(true);
        c.fill_path(&[p], col, FillRule::NonZero);
        c.set_antialias(was);
    };
    fill(
        c,
        round_rect_path(x, y, x + s, y + s, s * 0.25, s * 0.25),
        color,
    );
    let w = (s / 9.0).max(1.0);
    match kind {
        BindingKind::Property => {
            // An arrow from left to right.
            links::stroke(
                c,
                &[(x + s * 0.22, y + s * 0.5), (x + s * 0.70, y + s * 0.5)],
                w * 1.4,
                back,
            );
            fill(
                c,
                vec![
                    (x + s * 0.80, y + s * 0.5),
                    (x + s * 0.56, y + s * 0.30),
                    (x + s * 0.56, y + s * 0.70),
                ],
                back,
            );
        }
        BindingKind::List => {
            for k in 0..3 {
                let yy = y + s * (0.30 + k as f64 * 0.2);
                fill(
                    c,
                    round_rect_path(
                        x + s * 0.22,
                        yy - w * 0.7,
                        x + s * 0.30,
                        yy + w * 0.7,
                        w * 0.5,
                        w * 0.5,
                    ),
                    back,
                );
                links::stroke(c, &[(x + s * 0.38, yy), (x + s * 0.78, yy)], w * 1.3, back);
            }
        }
        BindingKind::Template => {
            for (l, r) in [(0.42, 0.24), (0.58, 0.76)] {
                let (a, m) = (x + s * l, x + s * r);
                links::stroke(
                    c,
                    &[
                        (a, y + s * 0.24),
                        (m, y + s * 0.38),
                        (m, y + s * 0.62),
                        (a, y + s * 0.76),
                    ],
                    w * 1.3,
                    back,
                );
            }
        }
    }
}

impl Control for BindingsList {
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::SPACE
                | VirtualKey::DELETE
                | VirtualKey::RETURN
        )
    }

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
        self.last_mouse = Point::new(args.x, args.y);
        let Some(i) = self.row_at(args.y) else { return };
        if args.button != MouseButton::Left {
            if !matches!(&self.rows[i], ManagerRow::Item(it) if self.selected.contains(&it.binding))
            {
                self.move_cursor(app, i, false, false);
            }
            return;
        }
        if let ManagerRow::Group(title, _) = &self.rows[i] {
            let title = title.clone();
            self.cursor = i;
            self.toggle_group(app, &title);
            return;
        }
        let shift = args.shift.contains(ShiftKey::Shift);
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        self.move_cursor(app, i, shift, ctrl);
    }

    fn mouse_move(&mut self, _app: &mut App, args: &mut MouseMoveArgs) {
        self.last_mouse = Point::new(args.x, args.y);
        let h = self.row_at(args.y);
        if h != self.hover {
            self.hover = h;
            self.ctl.invalidate();
        }
    }

    fn mouse_leave(&mut self, _app: &mut App) {
        if self.hover.take().is_some() {
            self.ctl.invalidate();
        }
    }

    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        args.handled = true;
        let n = self.visible_rows();
        let max = self.rows.len().saturating_sub(n);
        self.top = if args.delta > 0 {
            self.top.saturating_sub(3)
        } else {
            (self.top + 3).min(max)
        };
        self.ctl.invalidate();
    }

    fn dbl_click(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        if self
            .row_at(self.last_mouse.y)
            .is_some_and(|i| matches!(self.rows[i], ManagerRow::Item(_)))
        {
            ccl::fire!(self.on_activate, app, self, &mut ());
        }
    }

    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let shift = args.shift.contains(ShiftKey::Shift);
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let page = self.visible_rows().max(1);
        let last = self.rows.len().saturating_sub(1);
        match key {
            VirtualKey::UP => self.move_cursor(app, self.cursor.saturating_sub(1), shift, false),
            VirtualKey::DOWN => self.move_cursor(app, (self.cursor + 1).min(last), shift, false),
            VirtualKey::PRIOR => {
                self.move_cursor(app, self.cursor.saturating_sub(page), shift, false)
            }
            VirtualKey::NEXT => self.move_cursor(app, (self.cursor + page).min(last), shift, false),
            VirtualKey::HOME => self.move_cursor(app, 0, shift, false),
            VirtualKey::END => self.move_cursor(app, last, shift, false),
            VirtualKey::SPACE => self.move_cursor(app, self.cursor, false, true),
            VirtualKey::LEFT | VirtualKey::RIGHT => {
                // Folds the heading of the cursor's group.
                let head = (0..=self.cursor.min(last))
                    .rev()
                    .find(|&i| matches!(self.rows.get(i), Some(ManagerRow::Group(..))));
                if let Some(h) = head
                    && let ManagerRow::Group(title, _) = self.rows[h].clone()
                {
                    let shut = self
                        .collapsed
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(&title));
                    if (key == VirtualKey::LEFT) != shut {
                        self.cursor = h;
                        self.toggle_group(app, &title);
                    }
                }
            }
            VirtualKey::RETURN => ccl::fire!(self.on_activate, app, self, &mut ()),
            VirtualKey::DELETE => ccl::fire!(self.on_delete, app, self, &mut ()),
            VirtualKey(0x41) if ctrl => {
                self.selected = self
                    .rows
                    .iter()
                    .filter_map(|r| {
                        if let ManagerRow::Item(i) = r {
                            Some(i.binding)
                        } else {
                            None
                        }
                    })
                    .collect();
                self.ctl.invalidate();
                ccl::fire!(self.on_changed, app, self, &mut ());
            }
            _ => return,
        }
        args.key = None;
    }

    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let a = ccl::styles::adapt;
        let back = a(Color::Rgb(255, 255, 255));
        let text = a(colors::TEXT);
        let dim = a(colors::DIM);
        let accent = a(colors::ACCENT);
        let line = a(Color::Rgb(226, 230, 236));
        let hair = 96.0 / c.pixels_per_inch().max(96) as f64;
        c.fill_rect(Rect::new(0, 0, w, h), back);
        let f = Font {
            size: 9,
            ..info.font.clone()
        };
        let fb = f.clone().with_style(FontStyle::Bold);
        let fs = Font {
            size: 8,
            ..info.font.clone()
        };
        let cols = self.columns();
        // The column headings.
        c.fill_rect(Rect::new(0, 0, w, HEAD_H), a(Color::Rgb(246, 247, 250)));
        links::stroke(
            c,
            &[
                (0.0, HEAD_H as f64 - hair / 2.0),
                (w as f64, HEAD_H as f64 - hair / 2.0),
            ],
            hair,
            line,
        );
        for (k, title) in [
            "Binding  (source \u{2192} target)",
            "Mode",
            "Format / Converter",
            "Status",
        ]
        .iter()
        .enumerate()
        {
            let x = if k == 0 { 34 } else { cols[k] + 10 };
            c.text_rect(
                Rect::new(x, 0, cols[k + 1] - 6, HEAD_H),
                title,
                &fs,
                dim,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            if k > 0 {
                links::stroke(
                    c,
                    &[
                        (cols[k] as f64 + 0.5, 7.0),
                        (cols[k] as f64 + 0.5, HEAD_H as f64 - 7.0),
                    ],
                    hair,
                    line,
                );
            }
        }
        if self.rows.is_empty() {
            c.text_rect(
                Rect::new(0, HEAD_H, w, h),
                "No bindings (or none match the filter).",
                &f,
                dim,
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        let n = self.visible_rows() + 1;
        for (k, row) in self.rows.iter().enumerate().skip(self.top).take(n) {
            let y = HEAD_H + (k - self.top) as i32 * ROW_H;
            let r = Rect::new(0, y, w, y + ROW_H);
            let cursor = k == self.cursor && info.focused;
            match row {
                ManagerRow::Group(title, count) => {
                    c.fill_rect(r, a(Color::Rgb(241, 244, 249)));
                    let shut = self.collapsed.iter().any(|t| t.eq_ignore_ascii_case(title));
                    // A chevron: right when folded, down when open.
                    let (cx, cy) = (16.0, y as f64 + ROW_H as f64 / 2.0);
                    let pts = if shut {
                        vec![(cx - 2.0, cy - 4.0), (cx + 2.5, cy), (cx - 2.0, cy + 4.0)]
                    } else {
                        vec![(cx - 4.0, cy - 2.0), (cx, cy + 2.5), (cx + 4.0, cy - 2.0)]
                    };
                    links::stroke(c, &pts, 1.5, dim);
                    let tw = c.text_width(title, &fb);
                    c.text_rect(
                        Rect::new(34, y, w - 8, y + ROW_H),
                        title,
                        &fb,
                        text,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                    // The count in a pill.
                    let cnt = count.to_string();
                    let cw = c.text_width(&cnt, &fs) as f64 + 12.0;
                    let (px, py) = (34.0 + tw as f64 + 8.0, y as f64 + 6.0);
                    let was = c.set_antialias(true);
                    c.fill_path(
                        &[round_rect_path(
                            px,
                            py,
                            px + cw,
                            py + ROW_H as f64 - 12.0,
                            7.0,
                            7.0,
                        )],
                        a(Color::Rgb(222, 228, 238)),
                        FillRule::NonZero,
                    );
                    c.set_antialias(was);
                    c.text_rect(
                        Rect::new(px as i32, y, (px + cw) as i32, y + ROW_H),
                        &cnt,
                        &fs,
                        dim,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                    links::stroke(
                        c,
                        &[
                            (0.0, (y + ROW_H) as f64 - hair / 2.0),
                            (w as f64, (y + ROW_H) as f64 - hair / 2.0),
                        ],
                        hair,
                        line,
                    );
                }
                ManagerRow::Item(it) => {
                    let sel = self.selected.contains(&it.binding);
                    if sel {
                        c.fill_rect(
                            r,
                            if info.focused {
                                a(Color::Rgb(214, 232, 252))
                            } else {
                                a(Color::Rgb(229, 235, 243))
                            },
                        );
                    } else if self.hover == Some(k) {
                        c.fill_rect(r, a(Color::Rgb(244, 248, 254)));
                    }
                    let kc = match it.kind {
                        BindingKind::Property => a(Color::Rgb(84, 116, 196)),
                        BindingKind::List => a(Color::Rgb(140, 84, 200)),
                        BindingKind::Template => a(Color::Rgb(18, 140, 150)),
                    };
                    kind_icon(c, it.kind, 12, y + (ROW_H - 16) / 2, 16, kc, back);
                    // Source -> target, the arrow dim.
                    let x0 = 34;
                    let avail = cols[1] - x0 - 8;
                    let arrow = "  \u{2192}  ";
                    let fw = c.text_width(&it.from, &f);
                    let aw = c.text_width(arrow, &f);
                    let from = links::ellipsize(
                        c,
                        &it.from,
                        (avail / 2).max(avail - aw - c.text_width(&it.to, &f)),
                        &f,
                    );
                    let fw2 = c.text_width(&from, &f).min(fw);
                    c.text_rect(
                        Rect::new(x0, y, x0 + fw2 + 1, y + ROW_H),
                        &from,
                        &f,
                        text,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                    c.text_rect(
                        Rect::new(x0 + fw2, y, x0 + fw2 + aw, y + ROW_H),
                        arrow,
                        &f,
                        dim,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                    let to = links::ellipsize(c, &it.to, cols[1] - 8 - (x0 + fw2 + aw), &f);
                    c.text_rect(
                        Rect::new(x0 + fw2 + aw, y, cols[1] - 6, y + ROW_H),
                        &to,
                        &f,
                        text,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                    let cell = |c: &mut dyn Canvas, k: usize, s: &str, color: Color| {
                        let s = links::ellipsize(c, s, cols[k + 1] - cols[k] - 18, &f);
                        c.text_rect(
                            Rect::new(cols[k] + 10, y, cols[k + 1] - 6, y + ROW_H),
                            &s,
                            &f,
                            color,
                            Alignment::LeftJustify,
                            TextLayout::Center,
                        );
                    };
                    cell(c, 1, &it.mode, text);
                    cell(
                        c,
                        2,
                        if it.format.is_empty() {
                            "\u{2014}"
                        } else {
                            &it.format
                        },
                        if it.format.is_empty() { dim } else { text },
                    );
                    // Status: a colored mark, then what it says.
                    let (mark, says) = match &it.status {
                        Some(e) => (a(colors::ALERT), e.as_str()),
                        None => (a(Color::Rgb(36, 160, 90)), "OK"),
                    };
                    let (mx, my) = (cols[3] as f64 + 15.0, y as f64 + ROW_H as f64 / 2.0);
                    let circle: Vec<(f64, f64)> = (0..16)
                        .map(|i| {
                            let t = i as f64 / 16.0 * std::f64::consts::TAU;
                            (mx + 4.0 * t.cos(), my + 4.0 * t.sin())
                        })
                        .collect();
                    let was = c.set_antialias(true);
                    c.fill_path(&[circle], mark, FillRule::NonZero);
                    c.set_antialias(was);
                    let s = links::ellipsize(c, says, cols[4] - cols[3] - 34, &f);
                    c.text_rect(
                        Rect::new(cols[3] + 26, y, cols[4] - 6, y + ROW_H),
                        &s,
                        &f,
                        if it.status.is_some() {
                            a(colors::ALERT)
                        } else {
                            dim
                        },
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                    links::stroke(
                        c,
                        &[
                            (34.0, (y + ROW_H) as f64 - hair / 2.0),
                            (w as f64, (y + ROW_H) as f64 - hair / 2.0),
                        ],
                        hair,
                        a(Color::Rgb(238, 240, 244)),
                    );
                }
            }
            if cursor {
                let was = c.set_antialias(true);
                let p = round_rect_path(
                    1.5,
                    y as f64 + 1.5,
                    w as f64 - 1.5,
                    (y + ROW_H) as f64 - 1.5,
                    3.0,
                    3.0,
                );
                let mut ring = p.clone();
                ring.push(p[0]);
                links::stroke(c, &ring, 1.0, accent);
                c.set_antialias(was);
            }
        }
        // Where the view is in a long list: a thin bar at the right.
        let total = self.rows.len();
        let shown = self.visible_rows();
        if total > shown {
            let track = (h - HEAD_H - 8) as f64;
            let len = (track * shown as f64 / total as f64).max(24.0);
            let top =
                HEAD_H as f64 + 4.0 + (track - len) * self.top as f64 / (total - shown) as f64;
            let was = c.set_antialias(true);
            c.fill_path(
                &[round_rect_path(
                    w as f64 - 7.0,
                    top,
                    w as f64 - 3.0,
                    top + len,
                    2.0,
                    2.0,
                )],
                a(Color::Rgb(196, 202, 212)),
                FillRule::NonZero,
            );
            c.set_antialias(was);
        }
        let _ = PenStyle::Solid;
    }
}

ccl::published! { impl BindingsList { @base ctl; } }

// ---- the dialog -----------------------------------------------------------

/// What the manager was closed to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagerResult {
    /// Select this control on the form.
    GoToTarget(ComponentId),
    /// Show this binding's line in the Bindings Designer.
    ShowInDesigner(ComponentId),
    /// Select this binding (the Object Inspector edits it).
    Inspect(ComponentId),
}

/// The combo boxes under the list that edit the selected binding in place
/// (each change is one undo step of the designer).
#[derive(Clone)]
pub struct Detail {
    pub source: ComponentId,
    pub path: ComponentId,
    pub target: ComponentId,
    pub property: ComponentId,
    pub mode: ComponentId,
    pub converter: ComponentId,
    pub format: ComponentId,
}

impl Detail {
    /// Each editor with the binding property it sets.
    fn fields(&self) -> [(ComponentId, &'static str); 7] {
        [
            (self.source, "Source"),
            (self.path, "SourcePath"),
            (self.target, "Target"),
            (self.property, "TargetProperty"),
            (self.mode, "Mode"),
            (self.converter, "Converter"),
            (self.format, "FormatString"),
        ]
    }
}

/// The manager's controls (built by [`manager_dialog`]).
#[derive(Clone)]
pub struct ManagerDialog {
    pub form: ComponentId,
    pub surface: ComponentId,
    pub root: ComponentId,
    pub list: Handle<BindingsList>,
    pub group: ComponentId,
    pub filter: ComponentId,
    pub new: ComponentId,
    pub edit: ComponentId,
    pub delete: ComponentId,
    pub duplicate: ComponentId,
    pub goto: ComponentId,
    pub show: ComponentId,
    /// The icon toolbar holding the buttons above.
    pub bar: IconBar,
    /// The inline editors of the selected binding.
    pub detail: Detail,
    pub status: ComponentId,
    /// Why it was closed (`None`: Close).
    pub result: Rc<RefCell<Option<ManagerResult>>>,
    /// The Bind dialog a command wants run (Edit or New on a property),
    /// with the IDE back: `(target, property)`.
    pub pending_bind: Rc<RefCell<Option<(ComponentId, String)>>>,
}

impl ManagerDialog {
    pub fn group_by(&self, app: &App) -> GroupBy {
        let i = app
            .get::<ComboBox>(self.group)
            .map_or(0, |c| c.item_index().max(0) as usize);
        GroupBy::ALL.get(i).copied().unwrap_or_default()
    }

    pub fn set_group_by(&self, app: &mut App, g: GroupBy) {
        if let Some(c) = app.get_mut::<ComboBox>(self.group) {
            c.set_item_index(GroupBy::ALL.iter().position(|x| *x == g).unwrap_or(0) as i32);
        }
        self.refill(app);
    }

    pub fn set_filter(&self, app: &mut App, text: &str) {
        if let Some(e) = app.get_mut::<ccl::searchbox::SearchBox>(self.filter) {
            e.set_text(text);
        }
        self.refill(app);
    }

    /// The list again from the form (after an edit, a new grouping or
    /// filter); the buttons follow the selection.
    pub fn refill(&self, app: &mut App) {
        let all = items(app, self.root);
        let filter = app
            .get::<ccl::searchbox::SearchBox>(self.filter)
            .map(|e| e.text())
            .unwrap_or_default();
        let group = self.group_by(app);
        let collapsed = app
            .get::<BindingsList>(self.list)
            .map(|l| l.collapsed.clone())
            .unwrap_or_default();
        let rows = rows(&all, group, &filter, &collapsed);
        let shown = rows
            .iter()
            .filter(|r| matches!(r, ManagerRow::Item(_)))
            .count();
        let broken = all.iter().filter(|i| i.status.is_some()).count();
        if let Some(l) = app.get_mut::<BindingsList>(self.list) {
            l.set_rows(rows);
        }
        let text = if filter.trim().is_empty() {
            format!("{} binding(s)", all.len())
        } else {
            format!("{shown} of {} binding(s) match", all.len())
        };
        let text = if broken > 0 {
            format!("{text} \u{00B7} {broken} with a problem")
        } else {
            text
        };
        if let Some(l) = app.get_mut::<Label>(self.status) {
            l.set_caption(&text);
        }
        self.update_buttons(app);
    }

    pub fn update_buttons(&self, app: &mut App) {
        let sel = self.selected(app);
        let one = sel.len() == 1;
        for (name, on) in [
            ("edit", one),
            ("delete", !sel.is_empty()),
            ("duplicate", !sel.is_empty()),
            ("goto", one),
            ("show", one),
        ] {
            self.bar.set_enabled(app, name, on);
        }
        self.load_detail(app);
    }

    /// The editors under the list, filled from the one selected binding
    /// (grayed when none or several are selected).
    pub fn load_detail(&self, app: &mut App) {
        let sel = self.selected(app);
        let bid = if sel.len() == 1 { Some(sel[0]) } else { None };
        let list = bid.is_some_and(|b| {
            app.get_dyn(b)
                .is_some_and(|c| c.class_name() == "ListBinding")
        });
        let target = bid.and_then(|b| {
            app.get_dyn(b)
                .and_then(|c| c.get_prop("Target"))
                .and_then(|v| v.as_ref().flatten())
        });
        let source = bid.and_then(|b| {
            app.get_dyn(b)
                .and_then(|c| c.get_prop("Source"))
                .and_then(|v| v.as_ref().flatten())
        });
        let names_of = |app: &App| -> Vec<String> {
            let mut ids = vec![self.root];
            ids.extend(app.registry.owned_by(self.root));
            ids.into_iter()
                .filter(|id| !b::is_binding(app, *id))
                .filter_map(|id| app.get_dyn(id).map(|c| c.name().to_string()))
                .filter(|n| !n.is_empty())
                .collect()
        };
        let all = names_of(app);
        let (path_prop, path_items) = if list {
            (
                "DisplayPath",
                source
                    .map(|s| b::path_candidates(app, s))
                    .unwrap_or_default(),
            )
        } else {
            (
                "SourcePath",
                source
                    .map(|s| b::path_candidates(app, s))
                    .unwrap_or_default(),
            )
        };
        let props = target
            .and_then(|t| app.get_dyn(t))
            .map(|c| {
                super::editors2::binding::property_paths(
                    c.as_component() as &dyn ccl::reflect::Reflect
                )
            })
            .unwrap_or_default();
        let mut convs = vec![String::new()];
        convs.extend(ccl::binding::converter_names());
        for (id, prop) in self.detail.fields() {
            let prop = if prop == "SourcePath" {
                path_prop
            } else {
                prop
            };
            let value = bid
                .and_then(|b| app.get_dyn(b))
                .and_then(|c| c.get_prop(prop))
                .map(|v| {
                    if v.as_ref().is_some() {
                        v.as_ref()
                            .flatten()
                            .and_then(|r| app.get_dyn(r))
                            .map(|c| c.name().to_string())
                            .unwrap_or_default()
                    } else {
                        v.to_text()
                    }
                })
                .unwrap_or_default();
            let items = match prop {
                "Source" | "Target" => all.clone(),
                "DisplayPath" | "SourcePath" => path_items.clone(),
                "TargetProperty" => props.clone(),
                "Mode" => b::modes(app),
                "Converter" => convs.clone(),
                _ => Vec::new(),
            };
            let on = bid.is_some()
                && !(list
                    && matches!(
                        prop,
                        "TargetProperty" | "Mode" | "Converter" | "FormatString"
                    ));
            if let Some(c) = app.get_mut::<ComboBox>(id) {
                if c.items().as_slice() != items.as_slice() {
                    c.items_mut().set_from_vec(items.clone());
                }
                let at = items
                    .iter()
                    .position(|i| i.eq_ignore_ascii_case(&value))
                    .map_or(-1, |i| i as i32);
                if c.style == ComboBoxStyle::DropDownList {
                    c.set_item_index(at);
                } else if c.text() != value {
                    c.set_text(value.clone());
                }
                c.ctl.set_enabled(on);
            } else if let Some(e) = app.get_mut::<Edit>(id) {
                if e.text() != value {
                    e.set_text(value.clone());
                }
                e.ctl.set_enabled(on);
            }
        }
    }

    /// An editor under the list was used: its text goes to the selected
    /// binding (one undo step) when it differs.
    pub fn apply_detail(&self, app: &mut App, editor: ComponentId) {
        let sel = self.selected(app);
        let [bid] = sel.as_slice() else { return };
        let Some((_, prop)) = self
            .detail
            .fields()
            .into_iter()
            .find(|(id, _)| *id == editor)
        else {
            return;
        };
        let list = app
            .get_dyn(*bid)
            .is_some_and(|c| c.class_name() == "ListBinding");
        let prop = if prop == "SourcePath" && list {
            "DisplayPath"
        } else {
            prop
        };
        let text = app
            .get::<ComboBox>(editor)
            .map(|c| c.text().to_string())
            .or_else(|| app.get::<Edit>(editor).map(|e| e.text().to_string()))
            .unwrap_or_default();
        let text = text.trim().to_string();
        let now = app
            .get_dyn(*bid)
            .and_then(|c| c.get_prop(prop))
            .map(
                |v| match v.as_ref().flatten().and_then(|r| app.get_dyn(r)) {
                    Some(c) => c.name().to_string(),
                    None => v.to_text(),
                },
            )
            .unwrap_or_default();
        if now.eq_ignore_ascii_case(&text) || (prop == "Mode" && text.is_empty()) {
            return;
        }
        let bid = *bid;
        let r = self.with_surface(app, |app, s| s.set_property(app, bid, prop, &text));
        self.refill(app);
        match r {
            Some(Ok(())) => self.say(
                app,
                &format!(
                    "{prop} set to {}. Edit > Undo takes it back.",
                    if text.is_empty() { "(none)" } else { &text }
                ),
            ),
            Some(Err(e)) => self.say(app, &e),
            None => {}
        }
    }

    /// The lines as text (headings `== Title (n)`, items `from -> to |
    /// mode | format | status`).
    pub fn lines(&self, app: &App) -> Vec<String> {
        app.get::<BindingsList>(self.list)
            .map(|l| {
                l.rows()
                    .iter()
                    .map(|r| match r {
                        ManagerRow::Group(t, n) => format!("== {t} ({n})"),
                        ManagerRow::Item(i) => format!(
                            "{} -> {} | {} | {} | {}",
                            i.from,
                            i.to,
                            i.mode,
                            i.format,
                            i.status.as_deref().unwrap_or("OK")
                        ),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn selected(&self, app: &App) -> Vec<ComponentId> {
        app.get::<BindingsList>(self.list)
            .map(|l| l.selected())
            .unwrap_or_default()
    }

    pub fn select(&self, app: &mut App, ids: &[ComponentId]) {
        if let Some(l) = app.get_mut::<BindingsList>(self.list) {
            l.select(ids);
        }
        self.update_buttons(app);
    }

    fn with_surface<R>(
        &self,
        app: &mut App,
        f: impl FnOnce(&mut App, &mut DesignSurface) -> R,
    ) -> Option<R> {
        app.with_taken_as::<DesignSurface, _>(self.surface, f)
    }

    fn say(&self, app: &mut App, text: &str) {
        if let Some(l) = app.get_mut::<Label>(self.status) {
            l.set_caption(text);
        }
    }

    /// Delete: the selected bindings go (one undo step).
    pub fn delete_selected(&self, app: &mut App) {
        let sel = self.selected(app);
        if sel.is_empty() {
            return;
        }
        let r = self.with_surface(app, |app, s| s.remove_bindings(app, &sel));
        self.refill(app);
        match r {
            Some(Ok(n)) => self.say(
                app,
                &format!("Deleted {n} binding(s). Edit > Undo brings them back."),
            ),
            Some(Err(e)) => self.say(app, &e),
            None => {}
        }
    }

    /// Duplicate: a copy of each selected binding, selected.
    pub fn duplicate_selected(&self, app: &mut App) {
        let sel = self.selected(app);
        let mut made = Vec::new();
        for b in sel {
            if let Some(Ok(id)) = self.with_surface(app, |app, s| s.duplicate_binding(app, b)) {
                made.push(id);
            }
        }
        self.refill(app);
        self.select(app, &made);
    }

    fn close_with(&self, app: &mut App, r: ManagerResult) {
        *self.result.borrow_mut() = Some(r);
        if let Some(f) = app.get_mut::<Form>(self.form) {
            f.form.set_modal_result(ModalResult::Ok);
        }
    }

    /// Go to Target: closes, for the IDE to select the binding's control.
    pub fn go_to_target(&self, app: &mut App) {
        let Some(b) = self.selected(app).first().copied() else {
            return;
        };
        let target = app
            .get_dyn(b)
            .and_then(|c| c.get_prop("Target"))
            .and_then(|v| v.as_ref().flatten());
        match target {
            Some(t) => self.close_with(app, ManagerResult::GoToTarget(t)),
            None => self.say(app, "The binding has no target."),
        }
    }

    pub fn show_in_designer(&self, app: &mut App) {
        if let Some(b) = self.selected(app).first().copied() {
            self.close_with(app, ManagerResult::ShowInDesigner(b));
        }
    }

    /// Edit: the Bind dialog of the binding's property (a list binding is
    /// edited in the Object Inspector).
    pub fn edit_selected(&self, app: &mut App) {
        let Some(bid) = self.selected(app).first().copied() else {
            return;
        };
        let list = app
            .get_dyn(bid)
            .is_some_and(|c| c.class_name() == "ListBinding");
        let target = app
            .get_dyn(bid)
            .and_then(|c| c.get_prop("Target"))
            .and_then(|v| v.as_ref().flatten());
        let prop = app
            .get_dyn(bid)
            .and_then(|c| c.get_prop("TargetProperty"))
            .map(|v| v.to_text())
            .unwrap_or_default();
        match target {
            Some(t) if !list && !prop.is_empty() => {
                let r = b::run_bind_dialog(app, self.surface, self.root, t, &prop);
                self.refill(app);
                if let Some(Err(e)) = r {
                    self.say(app, &e);
                }
            }
            _ => self.close_with(app, ManagerResult::Inspect(bid)),
        }
    }

    /// New: picks a control and a property, then the Bind dialog.
    pub fn new_binding(&self, app: &mut App) {
        let default = self.selected(app).first().and_then(|b| {
            app.get_dyn(*b)
                .and_then(|c| c.get_prop("Target"))
                .and_then(|v| v.as_ref().flatten())
        });
        let Some((target, prop)) = pick_property(app, self.root, default) else {
            return;
        };
        let r = b::run_bind_dialog(app, self.surface, self.root, target, &prop);
        self.refill(app);
        match r {
            Some(Ok(id)) => self.select(app, &[id]),
            Some(Err(e)) => self.say(app, &e),
            None => {}
        }
    }
}

/// Builds (does not show) the manager of `root`'s bindings, designed on
/// `surface`.
pub fn manager_dialog(app: &mut App, surface: ComponentId, root: ComponentId) -> ManagerDialog {
    let name = app
        .get_dyn(root)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let f = app.create_form::<Form>();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(format!("Bindings Manager - {name}"));
        form.form.ctl.set_size(900, 600);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Sizeable);
        form.form.set_key_preview(true);
    }
    let me = f.id();
    let cw = app.control(me).map_or(840, |c| c.client_width());
    let ch = app.control(me).map_or(440, |c| c.client_height());
    let label = |app: &mut App, caption: &str, x: i32, y: i32, w: i32| {
        let l = app.create_control::<Label>(Some(me), me);
        app[l].set_caption(caption);
        app[l].ctl.set_bounds(x, y, w, 20);
        l
    };
    label(app, "&Group by:", 12, 15, 64);
    let group = app.create_control::<ComboBox>(Some(me), me);
    {
        let cb = &mut app[group];
        cb.style = ComboBoxStyle::DropDownList;
        cb.ctl.set_bounds(80, 11, 120, 23);
        cb.items_mut().set_from_vec(
            GroupBy::ALL
                .iter()
                .map(|g| g.caption().to_string())
                .collect(),
        );
        cb.set_item_index(0);
    }
    label(app, "&Filter:", 220, 15, 44);
    let filter =
        super::filterbox::filter_box(app, me, me, "Name, source, target, mode... (Ctrl+F)");
    app[filter].ctl.set_bounds(266, 11, cw - 266 - 152, 23);
    app[filter].ctl.set_anchors(Anchors::of(&[
        AnchorKind::Left,
        AnchorKind::Top,
        AnchorKind::Right,
    ]));
    // The commands: one icon toolbar at the top right.
    let bar = iconbar::icon_bar(
        app,
        me,
        me,
        "BindingsMgr",
        vec![
            tool("new", "plus", "New", "Ins", "Bind a property of a control"),
            tool(
                "edit",
                "square-pen",
                "Edit",
                "Enter",
                "Edit the binding in the Bind dialog",
            ),
            tool(
                "duplicate",
                "copy-plus",
                "Duplicate",
                "Ctrl+D",
                "A copy of each selected binding",
            ),
            tool(
                "delete",
                "trash",
                "Delete",
                "Del",
                "Delete the selected bindings",
            ),
            iconbar::SEP,
            tool(
                "goto",
                "crosshair",
                "Go to Target",
                "",
                "Select the bound control on the form",
            ),
            tool(
                "show",
                "workflow",
                "Show in Designer",
                "",
                "Show the binding's line in the Bindings Designer",
            ),
        ],
    );
    bar.place(app, Rect::bounds(cw - bar.width - 8, 8, bar.width, 30));
    app.control_mut(bar.bar)
        .unwrap()
        .ctl_mut()
        .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
    app[filter]
        .ctl
        .set_bounds(266, 11, cw - 266 - bar.width - 20, 23);
    let list = app.create_control::<BindingsList>(Some(me), me);
    app[list].ctl.set_bounds(12, 44, cw - 24, ch - 44 - 40 - 96);
    app[list].ctl.set_anchors(Anchors::of(&[
        AnchorKind::Left,
        AnchorKind::Top,
        AnchorKind::Right,
        AnchorKind::Bottom,
    ]));
    // The selected binding, editable in place.
    let dy = ch - 40 - 90;
    let anchors_l = Anchors::of(&[AnchorKind::Left, AnchorKind::Bottom]);
    let anchors_lr = Anchors::of(&[AnchorKind::Left, AnchorKind::Bottom, AnchorKind::Right]);
    let combo = |app: &mut App,
                 caption: &str,
                 x: i32,
                 row: i32,
                 w: i32,
                 style: ComboBoxStyle,
                 hint: &str,
                 lw: i32,
                 grow: bool|
     -> ComponentId {
        let l = label(app, caption, x, dy + row * 29 + 4, lw);
        app[l].ctl.set_anchors(anchors_l);
        let c = app.create_control::<ComboBox>(Some(me), me);
        app[c].style = style;
        app[c].drop_down_count = 14;
        app[c].ctl.set_bounds(x + lw + 2, dy + row * 29, w, 23);
        app[c]
            .ctl
            .set_anchors(if grow { anchors_lr } else { anchors_l });
        app[c].ctl.set_hint(hint);
        app[c].ctl.set_show_hint(true);
        c.id()
    };
    let rest = cw - 24 - 310 - 60 - 4;
    let d_source = combo(
        app,
        "Source",
        12,
        0,
        170,
        ComboBoxStyle::DropDownList,
        "The component the value comes from",
        56,
        false,
    );
    let d_path = combo(
        app,
        "Path",
        252,
        0,
        rest,
        ComboBoxStyle::DropDown,
        "The field or property it reads (Enter applies; a template like {name} ({age}) works)",
        56,
        true,
    );
    let d_target = combo(
        app,
        "Target",
        12,
        1,
        170,
        ComboBoxStyle::DropDownList,
        "The component that shows the value",
        56,
        false,
    );
    let d_prop = combo(
        app,
        "Property",
        252,
        1,
        rest,
        ComboBoxStyle::DropDown,
        "The property of the target it sets (Enter applies)",
        56,
        true,
    );
    let d_mode = combo(
        app,
        "Direction",
        12,
        2,
        170,
        ComboBoxStyle::DropDownList,
        "bmTwoWay both ways, bmOneWay source to target, bmOneWayToSource target to source, bmOneTime once",
        56,
        false,
    );
    let d_conv = combo(
        app,
        "Converter",
        252,
        2,
        150,
        ComboBoxStyle::DropDownList,
        "A converter between the two types",
        56,
        false,
    );
    let d_format = {
        let x = 252 + 56 + 2 + 150 + 12;
        let l = label(app, "Format", x, dy + 2 * 29 + 4, 46);
        app[l].ctl.set_anchors(anchors_l);
        let e = app.create_control::<Edit>(Some(me), me);
        app[e]
            .ctl
            .set_bounds(x + 48, dy + 2 * 29, cw - 24 - x - 48, 23);
        app[e].ctl.set_anchors(anchors_lr);
        app[e]
            .ctl
            .set_hint("A format string such as {0:N2} or Hello %s (Enter applies)");
        app[e].ctl.set_show_hint(true);
        e.id()
    };
    let status = label(app, "", 12, ch - 30, cw - 180);
    app[status].ctl.set_anchors(Anchors::of(&[
        AnchorKind::Left,
        AnchorKind::Bottom,
        AnchorKind::Right,
    ]));
    let close = app.create_control::<Button>(Some(me), me);
    app[close].ctl.set_caption("Close");
    app[close].ctl.set_bounds(cw - 140, ch - 40, 128, 28);
    app[close]
        .ctl
        .set_anchors(Anchors::of(&[AnchorKind::Bottom, AnchorKind::Right]));
    app[close].modal_result = ModalResult::Cancel;
    app[close].cancel = true;
    let id = |name: &str| bar.button(app, name).unwrap();
    let (new, edit, delete, duplicate, goto, show) = (
        id("new"),
        id("edit"),
        id("delete"),
        id("duplicate"),
        id("goto"),
        id("show"),
    );
    let detail = Detail {
        source: d_source,
        path: d_path,
        target: d_target,
        property: d_prop,
        mode: d_mode,
        converter: d_conv,
        format: d_format,
    };
    let d = ManagerDialog {
        form: me,
        surface,
        root,
        list,
        group: group.id(),
        filter: filter.id(),
        new,
        edit,
        delete,
        duplicate,
        goto,
        show,
        bar: bar.clone(),
        detail,
        status: status.id(),
        result: Rc::default(),
        pending_bind: Rc::default(),
    };
    // Wiring: each command runs once the control that asked is back.
    for (name, btn, f) in [
        (
            "new",
            new,
            ManagerDialog::new_binding as fn(&ManagerDialog, &mut App),
        ),
        ("edit", edit, ManagerDialog::edit_selected),
        ("delete", delete, ManagerDialog::delete_selected),
        ("duplicate", duplicate, ManagerDialog::duplicate_selected),
        ("goto", goto, ManagerDialog::go_to_target),
        ("show", show, ManagerDialog::show_in_designer),
    ] {
        let d = d.clone();
        bar.on(app, name, move |app| {
            let d = d.clone();
            app.defer_until_back(btn, move |app| f(&d, app));
        });
    }
    // The inline editors: a pick (or Enter, or leaving the box) applies.
    for (editor, _) in d.detail.fields() {
        let (d1, d2, d3) = (d.clone(), d.clone(), d.clone());
        if let Some(c) = app.get_mut::<ComboBox>(editor) {
            c.on_select.set(move |app, sender, _| {
                let d = d1.clone();
                app.defer_until_back(sender.base().id(), move |app| d.apply_detail(app, editor));
            });
            c.ctl.on_exit.set(move |app, sender, _| {
                let d = d2.clone();
                app.defer_until_back(sender.base().id(), move |app| d.apply_detail(app, editor));
            });
            c.ctl.on_key_down.set(move |app, sender, a: &mut KeyArgs| {
                if a.key == Some(VirtualKey::RETURN) {
                    let d = d3.clone();
                    app.defer_until_back(sender.base().id(), move |app| {
                        d.apply_detail(app, editor)
                    });
                }
            });
        } else if let Some(e) = app.get_mut::<Edit>(editor) {
            e.ctl.on_exit.set(move |app, sender, _| {
                let d = d1.clone();
                app.defer_until_back(sender.base().id(), move |app| d.apply_detail(app, editor));
            });
            e.ctl.on_key_down.set(move |app, sender, a: &mut KeyArgs| {
                if a.key == Some(VirtualKey::RETURN) {
                    let d = d3.clone();
                    app.defer_until_back(sender.base().id(), move |app| {
                        d.apply_detail(app, editor)
                    });
                }
            });
        }
    }
    {
        let d2 = d.clone();
        app[group].on_select.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| d.refill(app));
        });
        let d2 = d.clone();
        app[filter].on_change.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| d.refill(app));
        });
        let l = &mut app[list];
        let d2 = d.clone();
        l.on_activate.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| d.edit_selected(app));
        });
        let d2 = d.clone();
        l.on_delete.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| d.delete_selected(app));
        });
        let d2 = d.clone();
        l.on_changed.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| d.update_buttons(app));
        });
        let d2 = d.clone();
        l.on_fold.set(move |app, sender, _| {
            let d = d2.clone();
            app.defer_until_back(sender.base().id(), move |app| d.refill(app));
        });
    }
    // Keys of the whole dialog: Ctrl+F the filter, Ins New, Ctrl+D
    // Duplicate.
    {
        let d2 = d.clone();
        app.get_mut::<Form>(f).unwrap().form.ctl.on_key_down.set(
            move |app, sender, a: &mut KeyArgs| {
                let ctrl = a.shift.contains(ShiftKey::Ctrl);
                let what: Option<fn(&ManagerDialog, &mut App)> = match a.key {
                    Some(VirtualKey(0x46)) if ctrl => {
                        app.set_focus(d2.filter);
                        a.key = None;
                        None
                    }
                    Some(VirtualKey(0x44)) if ctrl => Some(ManagerDialog::duplicate_selected),
                    Some(VirtualKey::INSERT) => Some(ManagerDialog::new_binding),
                    _ => None,
                };
                if let Some(f) = what {
                    a.key = None;
                    let d = d2.clone();
                    app.defer_until_back(sender.base().id(), move |app| f(&d, app));
                }
            },
        );
    }
    d.refill(app);
    app.sync();
    d
}

/// Shows the manager of `root`'s bindings; what it was closed to do.
pub fn run_manager(
    app: &mut App,
    surface: ComponentId,
    root: ComponentId,
) -> Option<ManagerResult> {
    let d = manager_dialog(app, surface, root);
    app.set_focus(d.list.id());
    app.show_modal(d.form);
    let r = *d.result.borrow();
    app.destroy(d.form);
    r
}

/// New binding: a control of `root` and one of its bindable properties,
/// picked in a small dialog.
pub fn pick_property(
    app: &mut App,
    root: ComponentId,
    default: Option<ComponentId>,
) -> Option<(ComponentId, String)> {
    let f = app.create_form::<Form>();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption("New Binding");
        form.form.ctl.set_size(380, 170);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let me = f.id();
    let mut ids = vec![root];
    ids.extend(app.registry.owned_by(root).into_iter().filter(|id| {
        !b::is_binding(app, *id) && app.get_dyn(*id).is_some_and(|c| !c.name().is_empty())
    }));
    let names: Vec<String> = ids
        .iter()
        .map(|id| {
            app.get_dyn(*id)
                .map(|c| c.name().to_string())
                .unwrap_or_default()
        })
        .collect();
    for (caption, y) in [("&Control:", 18), ("&Property:", 52)] {
        let l = app.create_control::<Label>(Some(me), me);
        app[l].set_caption(caption);
        app[l].ctl.set_bounds(12, y + 4, 70, 20);
    }
    let target = app.create_control::<ComboBox>(Some(me), me);
    app[target].style = ComboBoxStyle::DropDownList;
    app[target].drop_down_count = 16;
    app[target].ctl.set_bounds(90, 18, 268, 23);
    app[target].items_mut().set_from_vec(names);
    let prop = app.create_control::<ComboBox>(Some(me), me);
    app[prop].style = ComboBoxStyle::DropDownList;
    app[prop].drop_down_count = 16;
    app[prop].ctl.set_bounds(90, 52, 268, 23);
    let fill = move |app: &mut App, i: i32| {
        let id = usize::try_from(i).ok().and_then(|i| ids.get(i).copied());
        let props = id
            .and_then(|id| app.get_dyn(id))
            .map(|c| {
                super::editors2::binding::property_paths(
                    c.as_component() as &dyn ccl::reflect::Reflect
                )
            })
            .unwrap_or_default();
        if let Some(c) = app.get_mut::<ComboBox>(prop) {
            let first = props
                .iter()
                .position(|p| {
                    ["Text", "Caption", "Checked", "Value", "Items"].contains(&p.as_str())
                })
                .unwrap_or(0) as i32;
            c.items_mut().set_from_vec(props);
            c.set_item_index(first);
        }
        id
    };
    let ids2: Vec<ComponentId> = std::iter::once(root)
        .chain(app.registry.owned_by(root).into_iter().filter(|id| {
            !b::is_binding(app, *id) && app.get_dyn(*id).is_some_and(|c| !c.name().is_empty())
        }))
        .collect();
    let start = default
        .and_then(|d| ids2.iter().position(|x| *x == d))
        .unwrap_or(if ids2.len() > 1 { 1 } else { 0 }) as i32;
    app[target].set_item_index(start);
    let fill = Rc::new(fill);
    fill(app, start);
    {
        let fill = fill.clone();
        app[target].on_select.set(move |app, sender, _| {
            let i = sender
                .downcast_ref::<ComboBox>()
                .map_or(-1, |c| c.item_index());
            fill(app, i);
        });
    }
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, 190),
        ("Cancel", ModalResult::Cancel, 276),
    ] {
        let bt = app.create_control::<Button>(Some(me), me);
        app[bt].ctl.set_caption(caption);
        app[bt].modal_result = result;
        app[bt].default = result == ModalResult::Ok;
        app[bt].cancel = result == ModalResult::Cancel;
        app[bt].ctl.set_bounds(x, 96, 82, 26);
    }
    app.set_focus(target.id());
    let r = app.show_modal(me);
    let out = (r == ModalResult::Ok)
        .then(|| {
            let ti = app[target].item_index();
            let t = usize::try_from(ti)
                .ok()
                .and_then(|i| ids2.get(i).copied())?;
            let c = &app[prop];
            let p = usize::try_from(c.item_index())
                .ok()
                .and_then(|i| c.items().as_slice().get(i).cloned())?;
            Some((t, p))
        })
        .flatten();
    app.destroy(me);
    out
}
