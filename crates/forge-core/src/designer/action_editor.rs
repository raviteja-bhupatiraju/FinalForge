//! Delphi's ActionList editor: an action list's categories on the left,
//! the actions of the chosen category in the middle (picture, caption,
//! shortcut), the selected action in an object inspector grid on the
//! right, and buttons for new actions, standard actions (File Open, Edit
//! Copy, ...), deleting and moving them.
//!
//! Every change goes through the designer, one undo step each; Ctrl+Z and
//! Ctrl+Y undo and redo them in the editor too.  An action's place in its
//! list is its place among the form's components, which moving changes.
//! Design-time only.

use ccl::actnlist::{Action, ActionList};
use ccl::app::App;
use ccl::component::{Component, ComponentId, ComponentStateFlag};
use ccl::controls::*;
use ccl::event::Event;
use ccl::extctrls::{Panel, Splitter};
use ccl::forms::Form;
use ccl::graphics::{Canvas, Image, PenStyle, fit_text};
use ccl::imglist::ImageList;
use ccl::messages::*;
use ccl::stdctrls::{Button, ListBox};
use ccl::types::*;
use std::cell::RefCell;
use std::rc::Rc;

use super::DesignSurface;
use super::inspector;
use super::menu_tree::{ChangeJob, ShowItem};
use super::propgrid::{PropPathArgs, PropertyGrid};

// ---- the list's actions --------------------------------------------------

/// The actions of `list`, in their streamed order (the order of the list's
/// `Actions`).
pub fn actions_of(app: &App, root: ComponentId, list: ComponentId) -> Vec<ComponentId> {
    ccl::rfm::children_of(app, root, list)
        .into_iter()
        .filter(|id| app.get::<Action>(*id).is_some())
        .collect()
}

/// The categories of `list`'s actions, in the order they first appear
/// (an action without a category has none).
pub fn categories_of(app: &App, root: ComponentId, list: ComponentId) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in actions_of(app, root, list) {
        let c = category(app, id);
        if !c.is_empty() && !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

fn category(app: &App, id: ComponentId) -> String {
    app.get::<Action>(id)
        .map(|a| a.category().to_string())
        .unwrap_or_default()
}

/// Which actions the editor lists: the left column's choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filter {
    /// "(All Actions)".
    All,
    /// One category.
    Category(String),
    /// "(No Category)".
    NoCategory,
}

impl Filter {
    pub fn matches(&self, category: &str) -> bool {
        match self {
            Filter::All => true,
            Filter::Category(c) => c == category,
            Filter::NoCategory => category.is_empty(),
        }
    }
    pub fn label(&self) -> String {
        match self {
            Filter::All => "(All Actions)".into(),
            Filter::Category(c) => c.clone(),
            Filter::NoCategory => "(No Category)".into(),
        }
    }
    /// The category a new action listed under this filter gets.
    pub fn new_category(&self) -> String {
        match self {
            Filter::Category(c) => c.clone(),
            _ => String::new(),
        }
    }
}

/// The left column: "(All Actions)", each category, "(No Category)" when
/// an action has none.
pub fn filters_of(app: &App, root: ComponentId, list: ComponentId) -> Vec<Filter> {
    let mut out = vec![Filter::All];
    out.extend(
        categories_of(app, root, list)
            .into_iter()
            .map(Filter::Category),
    );
    if actions_of(app, root, list)
        .iter()
        .any(|a| category(app, *a).is_empty())
    {
        out.push(Filter::NoCategory);
    }
    out
}

/// The actions `filter` lists, grouped by category (in the order the
/// categories first appear, those without one last) and in list order
/// within a category.
pub fn listed(
    app: &App,
    root: ComponentId,
    list: ComponentId,
    filter: &Filter,
) -> Vec<ComponentId> {
    let all = actions_of(app, root, list);
    let mut order = categories_of(app, root, list);
    order.push(String::new());
    let mut out = Vec::new();
    for c in order.iter().filter(|c| filter.matches(c)) {
        out.extend(all.iter().copied().filter(|a| category(app, *a) == *c));
    }
    out
}

/// A name for a new component: `base1`, `base2`, ... (`FileOpen1`).
fn unique_name(app: &App, root: ComponentId, base: &str) -> String {
    let root_name = app
        .get_dyn(root)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    (1..)
        .map(|n| format!("{base}{n}"))
        .find(|c| app.find_component(root, c).is_none() && !root_name.eq_ignore_ascii_case(c))
        .unwrap()
}

/// Puts a new action named `name` into `list` with `props` (property,
/// text) set, as one undo step.  `image` (a glyph) is appended to the
/// list's image list first, in the same step, unless it holds it already.
fn insert_action(
    app: &mut App,
    s: &mut DesignSurface,
    list: ComponentId,
    name: String,
    props: &[(&str, String)],
    image: Option<Image>,
) -> Option<ComponentId> {
    insert_action_of(app, s, list, "Action", name, props, image)
}

/// [`insert_action`] of class `class` (`Action` or a standard action class).
fn insert_action_of(
    app: &mut App,
    s: &mut DesignSurface,
    list: ComponentId,
    class: &str,
    name: String,
    props: &[(&str, String)],
    image: Option<Image>,
) -> Option<ComponentId> {
    let root = s.root();
    let mut comp = app.classes.construct(class)?;
    comp.base_mut().name = name;
    comp.base_mut().state.include(ComponentStateFlag::Designing);
    s.checkpoint(app);
    let mut index = None;
    if let Some(img) = image
        && let Some(il) = app.get::<ActionList>(list).and_then(|l| l.images())
        && let Some(l) = app.get_mut::<ImageList>(il)
    {
        let img = if img.width != l.width || img.height != l.height {
            img.scaled(l.width, l.height)
        } else {
            img
        };
        let found = (0..l.count() as i32).find(|i| l.get(*i) == Some(&img));
        index = Some(found.unwrap_or_else(|| l.add(img)));
    }
    let id = app.insert_boxed(comp, Some(root));
    app.with_taken(id, |app, c| c.set_parent_component(app, Some(list)));
    for (path, text) in props {
        let _ = inspector::apply(app, root, id, path, text);
    }
    if let Some(i) = index {
        let _ = inspector::apply(app, root, id, "ImageIndex", &i.to_string());
    }
    s.after_change(app);
    Some(id)
}

/// `New Action`: an `ActionN` in `list` under `category`, captioned with
/// its name, as one undo step.
pub fn new_action(
    app: &mut App,
    s: &mut DesignSurface,
    list: ComponentId,
    category: &str,
) -> Option<ComponentId> {
    let name = s.unique_name(app, "Action");
    let mut props = vec![("Caption", name.clone())];
    if !category.is_empty() {
        props.push(("Category", category.to_string()));
    }
    insert_action(app, s, list, name, &props, None)
}

/// A standard action class "New Standard Action..." offers: one of
/// `ccl::stdactns` (or a package's), created as that class
/// (`object EditCopy1: EditCopy`).
#[derive(Clone, Copy)]
pub struct StandardAction {
    /// The class (`FileOpen` makes `FileOpen1`).
    pub name: &'static str,
    /// The class's category (`File`).
    pub category: &'static str,
    /// The built-in glyph (`ccl::glyphs::command_glyph`) it shows, if any.
    pub glyph: Option<&'static str>,
    class: &'static dyn ccl::actnlist::StandardAction,
}

impl std::fmt::Debug for StandardAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StandardAction")
            .field("name", &self.name)
            .field("category", &self.category)
            .field("glyph", &self.glyph)
            .finish()
    }
}

impl PartialEq for StandardAction {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl StandardAction {
    /// A new action of the class, with its defaults (`Caption`, `Hint`,
    /// `ShortCut`...).
    pub fn action(&self) -> Action {
        Action::standard(self.class)
    }
}

/// The picture a standard action class shows (the IDE's own command glyph
/// for the same command).
fn standard_glyph(class: &str) -> Option<&'static str> {
    Some(match class {
        "EditCut" => "cut",
        "EditCopy" => "copy",
        "EditPaste" => "paste",
        "EditUndo" => "undo",
        "EditRedo" => "redo",
        "EditDelete" => "delete",
        "FileOpen" => "open",
        "FileSaveAs" => "save_all",
        "SearchFind" => "search",
        _ => return None,
    })
}

/// The standard action classes "New Standard Action..." offers:
/// `ccl::stdactns::classes()`, then any other registered class (a
/// package's), grouped by category in first-seen order.
pub fn standard_actions() -> Vec<StandardAction> {
    let mut classes: Vec<&'static dyn ccl::actnlist::StandardAction> =
        ccl::stdactns::classes().to_vec();
    for c in ccl::actnlist::standard_actions() {
        if !classes
            .iter()
            .any(|k| k.class_name().eq_ignore_ascii_case(c.class_name()))
        {
            classes.push(c);
        }
    }
    let mut cats: Vec<&'static str> = Vec::new();
    for c in &classes {
        if !cats.contains(&c.category()) {
            cats.push(c.category());
        }
    }
    let mut out = Vec::new();
    for cat in cats {
        for c in classes.iter().filter(|c| c.category() == cat) {
            out.push(StandardAction {
                name: c.class_name(),
                category: c.category(),
                glyph: standard_glyph(c.class_name()),
                class: *c,
            });
        }
    }
    out
}

/// `New Standard Action`: an action of class `std` in `list`
/// (`object FileOpen1: FileOpen`, with the class's caption, category,
/// shortcut and hint, and its picture when the list has `Images`), as one
/// undo step.
pub fn new_standard_action(
    app: &mut App,
    s: &mut DesignSurface,
    list: ComponentId,
    std: &StandardAction,
) -> Option<ComponentId> {
    if !app.classes.contains(std.name) {
        ccl::actnlist::register_standard_action(&mut app.classes, std.class);
    }
    let name = unique_name(app, s.root(), std.name);
    let mut props = Vec::new();
    // (The class sets its category; one that does not still lists under it.)
    if std.action().category().is_empty() && !std.category.is_empty() {
        props.push(("Category", std.category.to_string()));
    }
    let image = std.glyph.and_then(ccl::glyphs::command_glyph);
    insert_action_of(app, s, list, std.name, name, &props, image)
}

/// `Move Up` (`delta` -1) / `Move Down` (1): puts `action` in the place of
/// the previous or next action of its category, as one undo step.  An
/// action's place in its list is its place among the form's components
/// (the order the `.rfm` is written in), so only that changes: ids stay.
/// `action` if it moved.
pub fn move_action(
    app: &mut App,
    s: &mut DesignSurface,
    action: ComponentId,
    delta: i32,
) -> Option<ComponentId> {
    let root = s.root();
    let list = app.get::<Action>(action)?.action_list()?;
    let cat = category(app, action);
    let same: Vec<ComponentId> = actions_of(app, root, list)
        .into_iter()
        .filter(|a| category(app, *a) == cat)
        .collect();
    let i = same.iter().position(|a| *a == action)? as i32;
    let other = *same.get(usize::try_from(i + delta).ok()?)?;
    // Up: `other` keeps its index while `action` (after it) is taken out;
    // down: it drops one, and `action` goes after it.  Either way, `other`'s
    // index now.
    let at = app
        .registry
        .owned_by(root)
        .iter()
        .position(|c| *c == other)?;
    s.checkpoint(app);
    if !app.registry.set_component_index(action, at) {
        s.drop_checkpoint();
        return None;
    }
    s.after_change(app);
    Some(action)
}

/// `Delete`: removes `action` (one undo step).
pub fn delete_action(app: &mut App, s: &mut DesignSurface, action: ComponentId) {
    s.delete_component(app, action);
}

// ---- the action column -------------------------------------------------

/// One line of an [`ActionView`]: an action, or a category heading.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionRow {
    /// The action shown (`None` for a heading or a standard action).
    pub action: Option<ComponentId>,
    /// What the row stands for to its owner (a standard action's index).
    pub tag: usize,
    pub heading: bool,
    /// The caption, `&` marking the accelerator.
    pub caption: String,
    /// Dim text after the caption (the action's name).
    pub detail: String,
    pub shortcut: String,
    pub picture: Option<Image>,
}

/// What the view asks its owner to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewCommand {
    Select,
    /// Double click or Enter.
    Open,
    New,
    Delete,
    MoveUp,
    MoveDown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewArgs {
    pub row: Option<usize>,
    pub command: ViewCommand,
}

/// A list of actions drawn as menus show them: picture, caption with its
/// accelerator underlined, dim name, shortcut; category headings between
/// groups.  It only presents and asks (`on_command`).
pub struct ActionView {
    pub(crate) ctl: ControlBase,
    rows: Vec<ActionRow>,
    selected: Option<usize>,
    hover: Option<usize>,
    top: usize,
    pub row_height: i32,
    /// Shown when there are no rows.
    pub empty_text: String,
    pub on_command: Event<ViewArgs>,
}

impl std::fmt::Debug for ActionView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ActionView({} rows)", self.rows.len())
    }
}

impl Default for ActionView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 300);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        ActionView {
            ctl,
            rows: Vec::new(),
            selected: None,
            hover: None,
            top: 0,
            row_height: 26,
            empty_text: String::new(),
            on_command: Event::new(),
        }
    }
}

impl ActionView {
    pub fn rows(&self) -> &[ActionRow] {
        &self.rows
    }

    /// Shows `rows`, selecting row `select` (or the first that is not a
    /// heading).
    pub fn set_rows(&mut self, rows: Vec<ActionRow>, select: Option<usize>) {
        self.rows = rows;
        self.selected = select
            .filter(|i| self.rows.get(*i).is_some_and(|r| !r.heading))
            .or_else(|| self.rows.iter().position(|r| !r.heading));
        self.top = self.top.min(self.rows.len().saturating_sub(1));
        self.scroll_to_selected();
        self.ctl.invalidate();
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_row(&self) -> Option<&ActionRow> {
        self.selected.and_then(|i| self.rows.get(i))
    }

    fn visible_rows(&self) -> usize {
        ((self.ctl.height() - 4) / self.row_height).max(1) as usize
    }

    fn scroll_to_selected(&mut self) {
        let Some(s) = self.selected else { return };
        let n = self.visible_rows();
        // A group's heading scrolls in with its first action.
        let s0 = if s > 0 && self.rows[s - 1].heading {
            s - 1
        } else {
            s
        };
        if s0 < self.top {
            self.top = s0;
        } else if s >= self.top + n {
            self.top = s + 1 - n;
        }
    }

    fn row_at(&self, y: i32) -> Option<usize> {
        let i = self.top + (y.max(0) / self.row_height) as usize;
        (y >= 0 && i < self.rows.len()).then_some(i)
    }

    fn fire(&mut self, app: &mut App, command: ViewCommand) {
        let mut a = ViewArgs {
            row: self.selected,
            command,
        };
        ccl::fire!(self.on_command, app, self, &mut a);
    }

    /// Selects row `i`, or the nearest action row in direction `dir`.
    fn select(&mut self, app: &mut App, i: usize, dir: i32) {
        if self.rows.is_empty() {
            return;
        }
        let mut i = i.min(self.rows.len() - 1) as i32;
        while self.rows[i as usize].heading {
            i += if dir < 0 { -1 } else { 1 };
            if i < 0 || i >= self.rows.len() as i32 {
                return;
            }
        }
        let i = i as usize;
        if self.selected == Some(i) {
            return;
        }
        self.selected = Some(i);
        self.scroll_to_selected();
        self.ctl.invalidate();
        self.fire(app, ViewCommand::Select);
    }
}

ccl::impl_component!(ActionView, class = "ActionView", control = ctl);

impl Component for ActionView {}

impl Control for ActionView {
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::RETURN
                | VirtualKey::DELETE
                | VirtualKey::INSERT
        )
    }

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
        if let Some(i) = self.row_at(args.y).filter(|i| !self.rows[*i].heading) {
            self.select(app, i, 1);
        }
    }

    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let hover = self.row_at(args.y).filter(|i| !self.rows[*i].heading);
        if hover != self.hover {
            self.hover = hover;
            self.ctl.invalidate();
        }
    }

    fn mouse_leave(&mut self, _app: &mut App) {
        self.hover = None;
        self.ctl.invalidate();
    }

    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let max = self.rows.len().saturating_sub(self.visible_rows());
            self.top = if args.delta > 0 {
                self.top.saturating_sub(3)
            } else {
                (self.top + 3).min(max)
            };
            self.ctl.invalidate();
            args.handled = true;
        }
    }

    fn dbl_click(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        if self.selected_row().is_some_and(|r| !r.heading) {
            self.fire(app, ViewCommand::Open);
        }
    }

    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let cur = self.selected.unwrap_or(0);
        let last = self.rows.len().saturating_sub(1);
        match key {
            VirtualKey::UP if ctrl => self.fire(app, ViewCommand::MoveUp),
            VirtualKey::DOWN if ctrl => self.fire(app, ViewCommand::MoveDown),
            VirtualKey::UP => {
                if cur > 0 {
                    self.select(app, cur - 1, -1);
                }
            }
            VirtualKey::DOWN => self.select(app, (cur + 1).min(last), 1),
            VirtualKey::HOME => self.select(app, 0, 1),
            VirtualKey::END => self.select(app, last, -1),
            VirtualKey::RETURN => {
                if self.selected.is_some() {
                    self.fire(app, ViewCommand::Open);
                }
            }
            VirtualKey::INSERT => self.fire(app, ViewCommand::New),
            VirtualKey::DELETE => {
                if self.selected.is_some() {
                    self.fire(app, ViewCommand::Delete);
                }
            }
            _ => return,
        }
        args.key = None;
    }

    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), Color::WINDOW);
        let rh = self.row_height;
        let font = &info.font;
        let bold = font.clone().with_style(FontStyle::Bold);
        let dim = ccl::styles::adapt(Color::Rgb(128, 128, 128));
        if self.rows.is_empty() && !self.empty_text.is_empty() {
            c.text_rect(
                Rect::new(8, 8, w - 8, 8 + rh),
                &self.empty_text,
                font,
                dim,
                Alignment::Center,
                TextLayout::Center,
            );
        }
        for (k, r) in self.rows.iter().enumerate().skip(self.top) {
            let y = (k - self.top) as i32 * rh;
            if y > h {
                break;
            }
            if r.heading {
                // The category: a quiet band with a rule under it.
                c.fill_rect(
                    Rect::new(1, y + 1, w - 1, y + rh),
                    ccl::styles::adapt(Color::Rgb(245, 246, 248)),
                );
                c.text_rect(
                    Rect::new(10, y, w - 8, y + rh),
                    &r.caption,
                    &bold,
                    ccl::styles::adapt(Color::Rgb(70, 80, 95)),
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                c.line(
                    Point::new(1, y + rh - 1),
                    Point::new(w - 1, y + rh - 1),
                    ccl::styles::adapt(Color::Rgb(225, 228, 232)),
                    PenStyle::Solid,
                );
                continue;
            }
            let band = Rect::new(3, y + 1, w - 3, y + rh - 1);
            if self.selected == Some(k) {
                c.fill_rect(
                    band,
                    if self.ctl.focused() {
                        ccl::styles::adapt(Color::Rgb(204, 228, 247))
                    } else {
                        ccl::styles::adapt(Color::Rgb(229, 229, 229))
                    },
                );
                c.frame_rect(band, ccl::styles::adapt(Color::Rgb(153, 209, 255)));
            } else if self.hover == Some(k) {
                c.fill_rect(band, ccl::styles::adapt(Color::Rgb(229, 243, 255)));
            }
            // The picture, in a 20 pixel column.
            if let Some(img) = &r.picture {
                let side = (rh - 6).max(1);
                let img = if img.width > side || img.height > side {
                    img.scaled(side, side)
                } else {
                    img.clone()
                };
                c.draw_image(
                    Point::new(8 + (20 - img.width) / 2, y + (rh - img.height) / 2),
                    &img,
                );
            }
            let text_x = 34;
            let (shown, accel) = ccl::menus::split_accel(&r.caption);
            let sc_w = if r.shortcut.is_empty() {
                0
            } else {
                c.text_width(&r.shortcut, font) + 16
            };
            let right = w - 10 - sc_w;
            let text = fit_text(
                c,
                if shown.is_empty() {
                    "(no caption)"
                } else {
                    &shown
                },
                (right - text_x).max(0),
                font,
            );
            let fg = if shown.is_empty() {
                dim
            } else {
                Color::WINDOW_TEXT
            };
            c.text_rect(
                Rect::new(text_x, y, right, y + rh),
                &text,
                font,
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            if let Some(at) = accel.filter(|a| *a < text.len() && text.is_char_boundary(*a)) {
                let end = at + text[at..].chars().next().map_or(0, char::len_utf8);
                let x = text_x + c.text_width(&text[..at], font);
                let ly = y + (rh + c.text_height(font)) / 2 - 1;
                c.line(
                    Point::new(x, ly),
                    Point::new(x + c.text_width(&text[at..end], font), ly),
                    fg,
                    PenStyle::Solid,
                );
            }
            // The name, dim, where there is room.
            let after = text_x + c.text_width(&text, font) + 10;
            if !r.detail.is_empty() && right - after > 30 {
                let d = fit_text(c, &r.detail, right - after, font);
                c.text_rect(
                    Rect::new(after, y, right, y + rh),
                    &d,
                    font,
                    ccl::styles::adapt(Color::Rgb(160, 160, 160)),
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
            if sc_w > 0 {
                c.text_rect(
                    Rect::new(right, y, w - 10, y + rh),
                    &r.shortcut,
                    font,
                    dim,
                    Alignment::RightJustify,
                    TextLayout::Center,
                );
            }
        }
        c.frame_rect(
            Rect::new(0, 0, w, h),
            ccl::styles::adapt(Color::Rgb(160, 160, 160)),
        );
    }
}

ccl::published! { impl ActionView { @base ctl; } }

/// The rows `listed` gives, with category headings in "(All Actions)".
pub fn action_rows(
    app: &App,
    root: ComponentId,
    list: ComponentId,
    filter: &Filter,
) -> Vec<ActionRow> {
    let images = app
        .get::<ActionList>(list)
        .and_then(|l| l.images())
        .and_then(|il| app.get::<ImageList>(il));
    let ids = listed(app, root, list, filter);
    let headed = *filter == Filter::All && ids.iter().any(|a| !category(app, *a).is_empty());
    let mut out = Vec::new();
    let mut last: Option<String> = None;
    for id in ids {
        let Some(a) = app.get::<Action>(id) else {
            continue;
        };
        if headed && last.as_deref() != Some(a.category()) {
            let c = a.category().to_string();
            out.push(ActionRow {
                action: None,
                tag: 0,
                heading: true,
                caption: if c.is_empty() {
                    "(No Category)".into()
                } else {
                    c.clone()
                },
                detail: String::new(),
                shortcut: String::new(),
                picture: None,
            });
            last = Some(c);
        }
        out.push(ActionRow {
            action: Some(id),
            tag: 0,
            heading: false,
            caption: a.caption().to_string(),
            detail: a.name().to_string(),
            shortcut: a.shortcut().to_string(),
            picture: images.and_then(|l| l.get(a.image_index())).cloned(),
        });
    }
    out
}

// ---- the dialogs -------------------------------------------------------

/// Selects `id` on the designed form (when it is not the selection
/// already), so the IDE's Object Inspector and Structure follow an editor.
pub fn select_on_form(app: &mut App, surface: ComponentId, id: Option<ComponentId>) {
    let Some(id) = id else { return };
    if app
        .get::<DesignSurface>(surface)
        .is_some_and(|s| s.designer.selection() != [id])
    {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, id));
    }
}

/// Undoes (or with `redo`, redoes) the designer's last change.  Whether
/// there was one.
pub fn undo_step(app: &mut App, surface: ComponentId, redo: bool) -> bool {
    app.with_taken_as::<DesignSurface, _>(
        surface,
        |app, s| if redo { s.redo(app) } else { s.undo(app) },
    ) == Some(true)
}

/// Ctrl+Z undoes and Ctrl+Y (or Ctrl+Shift+Z) redoes the designer's
/// changes while the design-time editor `form` is up; `refresh` then shows
/// them.  Undo reloads the designed form, so `refresh` finds what it shows
/// again by name.  A text box with the focus keeps its own Ctrl+Z.
pub fn undo_keys(
    app: &mut App,
    form: ComponentId,
    surface: ComponentId,
    refresh: Rc<dyn Fn(&mut App)>,
) {
    let Some(f) = app.get_mut::<Form>(form) else {
        return;
    };
    f.form.set_key_preview(true);
    f.form
        .ctl
        .on_key_down
        .add(move |app, sender, a: &mut KeyArgs| {
            let (ctrl, shift) = (
                a.shift.contains(ShiftKey::Ctrl),
                a.shift.contains(ShiftKey::Shift),
            );
            let redo = match a.key {
                Some(VirtualKey(0x5A)) if ctrl => shift,
                Some(VirtualKey(0x59)) if ctrl && !shift => true,
                _ => return,
            };
            if app.focused().and_then(|c| app.get_dyn(c)).is_some_and(|c| {
                matches!(c.class_name(), "Edit" | "SearchBox" | "Memo" | "ComboBox")
            }) {
                return;
            }
            a.key = None;
            let refresh = refresh.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                if undo_step(app, surface, redo) {
                    refresh(app);
                }
            });
        });
}

/// The standard action picker: Delphi's standard actions by category, each
/// with its picture.  The class picked (of [`standard_actions`]), or `None`.
pub fn standard_action_dialog(app: &mut App) -> Option<StandardAction> {
    let classes = standard_actions();
    let f = app.create_form::<Form>();
    let fid = f.id();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption("Standard Action Classes");
        form.form.ctl.set_size(400, 580);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let bottom = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = app.get_mut::<Panel>(bottom).unwrap();
        p.ctl.set_height(46);
        p.ctl.set_align(Align::Bottom);
        p.bevel_outer = BevelKind::None;
    }
    let head = header(app, fid, "Available action classes:");
    let _ = head;
    let view = app.create_control::<ActionView>(Some(fid), fid);
    let mut rows = Vec::new();
    let mut last = "";
    for (i, s) in classes.iter().enumerate() {
        if s.category != last {
            rows.push(ActionRow {
                action: None,
                tag: 0,
                heading: true,
                caption: if s.category.is_empty() {
                    "(No Category)".to_string()
                } else {
                    s.category.to_string()
                },
                detail: String::new(),
                shortcut: String::new(),
                picture: None,
            });
            last = s.category;
        }
        let a = s.action();
        let shortcut = a.shortcut().to_string();
        rows.push(ActionRow {
            action: None,
            tag: i,
            heading: false,
            caption: a.caption().to_string(),
            detail: s.name.to_string(),
            shortcut,
            picture: s.glyph.and_then(ccl::glyphs::command_glyph),
        });
    }
    {
        let v = app.get_mut::<ActionView>(view).unwrap();
        v.ctl.set_align(Align::Client);
        v.set_rows(rows, None);
        v.on_command.set(move |app, _, a: &mut ViewArgs| {
            if a.command == ViewCommand::Open
                && let Some(form) = app.get_mut::<Form>(fid)
            {
                form.form.set_modal_result(ModalResult::Ok);
            }
        });
    }
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, 206),
        ("Cancel", ModalResult::Cancel, 296),
    ] {
        let b = app.create_control::<Button>(Some(fid), bottom.id());
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, 10, 82, 26);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
    }
    focus_on_show(app, fid, view.id());
    app.sync();
    app.set_focus(view.id());
    let r = app.show_modal(fid);
    let picked = app
        .get::<ActionView>(view)
        .and_then(|v| v.selected_row())
        .filter(|r| !r.heading)
        .map(|r| r.tag);
    app.destroy(f);
    picked
        .filter(|_| r == ModalResult::Ok)
        .and_then(|i| classes.get(i).copied())
}

/// Focuses `control` when `form` first becomes active (before, it cannot
/// take it, and activation would focus the first control again).
fn focus_on_show(app: &mut App, form: ComponentId, control: ComponentId) {
    let done = Rc::new(std::cell::Cell::new(false));
    if let Some(f) = app.get_mut::<Form>(form) {
        f.form.on_activate.set(move |app, sender, _| {
            if !done.replace(true) {
                app.defer_until_back(sender.base().id(), move |app| {
                    app.set_focus(control);
                });
            }
        });
    }
}

/// A caption strip over a column.
fn header(app: &mut App, owner: ComponentId, text: &str) -> ComponentId {
    let p = app.create_control::<Panel>(Some(owner), owner);
    let panel = app.get_mut::<Panel>(p).unwrap();
    panel.ctl.set_height(24);
    panel.ctl.set_align(Align::Top);
    panel.bevel_outer = BevelKind::None;
    panel.alignment = Alignment::LeftJustify;
    panel.border_width = 4;
    panel.set_caption(text);
    p.id()
}

/// A column: a panel aligned `align` (`width` wide) with a caption strip.
fn column(app: &mut App, form: ComponentId, align: Align, width: i32, text: &str) -> ComponentId {
    let p = app.create_control::<Panel>(Some(form), form);
    {
        let panel = app.get_mut::<Panel>(p).unwrap();
        panel.ctl.set_width(width);
        panel.ctl.set_align(align);
        panel.bevel_outer = BevelKind::None;
        panel.border_width = 4;
    }
    header(app, p.id(), text);
    p.id()
}

struct EditorState {
    list: ComponentId,
    list_name: String,
    filter: Filter,
    filters: Vec<Filter>,
    /// Set by the list's on-change while the editor itself fills it.
    filling: bool,
    /// An event handler to create once the dialog closes: (action name,
    /// event).
    handler: Option<(String, String)>,
}

/// Delphi's ActionList editor for `list`.  Changes go through the designer
/// (`surface`), one undo step each.  Double clicking an action (or an event
/// in the grid) closes the editor and returns the action and event whose
/// handler the IDE should create or show.
pub fn action_list_editor_dialog(
    app: &mut App,
    title: &str,
    surface: ComponentId,
    root: ComponentId,
    list: ComponentId,
) -> Option<(ComponentId, String)> {
    let f = app.create_form::<Form>();
    let fid = f.id();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(900, 520);
        form.form.set_position(Position::MainFormCenter);
    }
    let bar = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = app.get_mut::<Panel>(bar).unwrap();
        p.ctl.set_height(36);
        p.ctl.set_align(Align::Top);
        p.bevel_outer = BevelKind::None;
    }
    let status = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = app.get_mut::<Panel>(status).unwrap();
        p.ctl.set_height(24);
        p.ctl.set_align(Align::Bottom);
        p.bevel_outer = BevelKind::None;
        p.alignment = Alignment::LeftJustify;
        p.border_width = 6;
        p.set_caption("Double-click an action for its OnExecute handler.  Ins adds, Del deletes, Ctrl+Up/Down move, Ctrl+Z undoes.");
    }
    let left = column(app, fid, Align::Left, 170, "Categories:");
    let split1 = app.create_control::<Splitter>(Some(fid), fid);
    app[split1].ctl_mut().set_align(Align::Left);
    app[split1].ctl_mut().set_left(170);
    let middle = column(app, fid, Align::Left, 340, "Actions:");
    let split2 = app.create_control::<Splitter>(Some(fid), fid);
    app[split2].ctl_mut().set_align(Align::Left);
    app[split2].ctl_mut().set_left(520);
    let right = column(app, fid, Align::Client, 0, "Properties:");
    let cats = app.create_control::<ListBox>(Some(fid), left);
    app.get_mut::<ListBox>(cats)
        .unwrap()
        .ctl
        .set_align(Align::Client);
    let view = app.create_control::<ActionView>(Some(fid), middle);
    {
        let v = app.get_mut::<ActionView>(view).unwrap();
        v.ctl.set_align(Align::Client);
        v.empty_text = "No actions: New Action adds one.".into();
    }
    let grid = super::propgrid::create(app, fid, right);
    app.get_mut::<PropertyGrid>(grid)
        .unwrap()
        .ctl
        .set_align(Align::Client);
    let (cid, vid, gid) = (cats.id(), view.id(), grid.id());

    let list_name = app
        .get_dyn(list)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let st = Rc::new(RefCell::new(EditorState {
        list,
        list_name,
        filter: Filter::All,
        filters: Vec::new(),
        filling: false,
        handler: None,
    }));

    // The categories and actions from the list, `sel` selected, in the
    // grid and on the form.  Undo reloads the form, so the list is found
    // again by name; when it is gone, so is the editor.
    let show: ShowItem = {
        let st = st.clone();
        Rc::new(move |app: &mut App, sel: Option<ComponentId>| {
            let name = st.borrow().list_name.clone();
            let Some(list) = app
                .find_component(root, &name)
                .filter(|l| app.get::<ActionList>(*l).is_some())
            else {
                if let Some(form) = app.get_mut::<Form>(fid) {
                    form.form.set_modal_result(ModalResult::Cancel);
                }
                return;
            };
            let filters = filters_of(app, root, list);
            let mut filter = st.borrow().filter.clone();
            // The selected action stays in sight: its category if it left
            // the one shown.
            if let Some(a) = sel
                && !filter.matches(&category(app, a))
            {
                let c = category(app, a);
                filter = if c.is_empty() {
                    Filter::NoCategory
                } else {
                    Filter::Category(c)
                };
            }
            if !filters.contains(&filter) {
                filter = Filter::All;
            }
            let labels: Vec<String> = filters.iter().map(Filter::label).collect();
            let index = filters
                .iter()
                .position(|f| *f == filter)
                .map_or(0, |i| i as i32);
            {
                let mut s = st.borrow_mut();
                s.list = list;
                s.filter = filter.clone();
                s.filters = filters;
                s.filling = true;
            }
            if let Some(l) = app.get_mut::<ListBox>(cid) {
                if l.items().as_slice() != labels.as_slice() {
                    l.items_mut().set_from_vec(labels);
                }
                l.set_item_index(index);
            }
            st.borrow_mut().filling = false;
            let rows = action_rows(app, root, list, &filter);
            let at = sel.and_then(|a| rows.iter().position(|r| r.action == Some(a)));
            let picked = app.get_mut::<ActionView>(vid).and_then(|v| {
                v.set_rows(rows, at);
                v.selected_row().and_then(|r| r.action)
            });
            app.with_taken_as::<PropertyGrid, _>(gid, |app, g| {
                g.set_targets(app, Some(root), picked.into_iter().collect())
            });
            select_on_form(app, surface, picked);
        })
    };
    let selected_action = move |app: &App| {
        app.get::<ActionView>(vid)
            .and_then(|v| v.selected_row())
            .and_then(|r| r.action)
    };
    // Ctrl+Z / Ctrl+Y: the selected action is found again by its name (the
    // row's dim text).
    {
        let show = show.clone();
        undo_keys(
            app,
            fid,
            surface,
            Rc::new(move |app: &mut App| {
                let name = app
                    .get::<ActionView>(vid)
                    .and_then(|v| v.selected_row())
                    .map(|r| r.detail.clone())
                    .unwrap_or_default();
                let sel = (!name.is_empty())
                    .then(|| app.find_component(root, &name))
                    .flatten();
                show(app, sel);
            }),
        );
    }
    // Runs a designer change; then shows the action it returns.
    let change = {
        let show = show.clone();
        Rc::new(move |app: &mut App, job: ChangeJob| {
            let sel = app
                .with_taken_as::<DesignSurface, _>(surface, |app, s| job(app, s))
                .flatten();
            show(app, sel);
        })
    };
    let close = move |app: &mut App| {
        if let Some(form) = app.get_mut::<Form>(fid) {
            form.form.set_modal_result(ModalResult::Ok);
        }
    };
    // The editor's commands, from the buttons and the action column's keys.
    type RunCommand = Rc<dyn Fn(&mut App, ViewCommand)>;
    let run: RunCommand = {
        let (st, change) = (st.clone(), change.clone());
        Rc::new(move |app: &mut App, cmd: ViewCommand| {
            let list = st.borrow().list;
            let sel = selected_action(app);
            match cmd {
                ViewCommand::Select => {
                    app.with_taken_as::<PropertyGrid, _>(gid, |app, g| {
                        g.set_targets(app, Some(root), sel.into_iter().collect())
                    });
                    select_on_form(app, surface, sel);
                }
                ViewCommand::New => {
                    let cat = st.borrow().filter.new_category();
                    change(app, Box::new(move |app, s| new_action(app, s, list, &cat)));
                }
                ViewCommand::Delete => {
                    let Some(a) = sel else { return };
                    // The next action keeps the selection.
                    let rows = app
                        .get::<ActionView>(vid)
                        .map(|v| v.rows().to_vec())
                        .unwrap_or_default();
                    let i = rows.iter().position(|r| r.action == Some(a)).unwrap_or(0);
                    let next = rows[i + 1..]
                        .iter()
                        .chain(rows[..i].iter().rev())
                        .find_map(|r| r.action);
                    change(
                        app,
                        Box::new(move |app, s| {
                            delete_action(app, s, a);
                            next
                        }),
                    );
                }
                ViewCommand::MoveUp | ViewCommand::MoveDown => {
                    let Some(a) = sel else { return };
                    let delta = if cmd == ViewCommand::MoveUp { -1 } else { 1 };
                    change(
                        app,
                        Box::new(move |app, s| move_action(app, s, a, delta).or(Some(a))),
                    );
                }
                ViewCommand::Open => {
                    let Some(name) = sel
                        .and_then(|a| app.get_dyn(a))
                        .map(|c| c.name().to_string())
                    else {
                        return;
                    };
                    st.borrow_mut().handler = Some((name, "OnExecute".into()));
                    close(app);
                }
            }
        })
    };
    {
        let run = run.clone();
        app.get_mut::<ActionView>(view).unwrap().on_command.set(
            move |app, sender, a: &mut ViewArgs| {
                let cmd = a.command;
                let run = run.clone();
                app.defer_until_back(sender.base().id(), move |app| run(app, cmd));
            },
        );
    }
    {
        let (st, show) = (st.clone(), show.clone());
        app.get_mut::<ListBox>(cats)
            .unwrap()
            .on_selection_change
            .set(move |app, sender, _| {
                if st.borrow().filling {
                    return;
                }
                let i = sender
                    .downcast_ref::<ListBox>()
                    .map_or(-1, |l| l.item_index());
                let Some(f) = usize::try_from(i)
                    .ok()
                    .and_then(|i| st.borrow().filters.get(i).cloned())
                else {
                    return;
                };
                st.borrow_mut().filter = f;
                let (sid, show) = (sender.base().id(), show.clone());
                app.defer_until_back(sid, move |app| show(app, None));
            });
    }
    // Property edits, the picture picker, and event handlers.
    {
        let show = show.clone();
        app.get_mut::<PropertyGrid>(grid)
            .unwrap()
            .on_edit
            .set(move |app, sender, a| {
                a.handled = true;
                let (p, t) = (a.path.clone(), a.text.clone());
                let (sid, show) = (sender.base().id(), show.clone());
                app.defer_until_back(sid, move |app| {
                    let Some(action) = selected_action(app) else {
                        return;
                    };
                    if let Some(Err(e)) = app
                        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
                            s.set_property(app, action, &p, &t)
                        })
                    {
                        app.show_message(&e);
                    }
                    show(app, Some(action));
                });
            });
    }
    {
        let show = show.clone();
        app.get_mut::<PropertyGrid>(grid).unwrap().on_ellipsis.set(move |app, sender, a: &mut PropPathArgs| {
            if !a.path.eq_ignore_ascii_case("ImageIndex") {
                return;
            }
            a.handled = true;
            let (sid, show) = (sender.base().id(), show.clone());
            app.defer_until_back(sid, move |app| {
                let Some(action) = selected_action(app) else { return };
                let Some(il) = super::image_list_for(app, action) else {
                    app.show_message("Set the action list's Images to an image list first: its pictures are what ImageIndex picks from.");
                    return;
                };
                let images: Vec<Image> = app.get::<ImageList>(il).map(|l| (0..l.count() as i32).filter_map(|i| l.get(i).cloned()).collect()).unwrap_or_default();
                let now = app.get::<Action>(action).map_or(-1, |a| a.image_index());
                let caption = app.get::<Action>(action).map(|a| ccl::menus::strip_accel(a.caption())).unwrap_or_default();
                if let Some(i) = super::picture::image_index_dialog(app, &format!("Picture of {caption}"), images, now) {
                    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_property(app, action, "ImageIndex", &i.to_string()));
                    show(app, Some(action));
                }
            });
        });
    }
    {
        let st = st.clone();
        app.get_mut::<PropertyGrid>(grid)
            .unwrap()
            .on_event_dbl_click
            .set(move |app, _, a: &mut PropPathArgs| {
                let Some(name) = selected_action(app)
                    .and_then(|x| app.get_dyn(x))
                    .map(|c| c.name().to_string())
                else {
                    return;
                };
                st.borrow_mut().handler = Some((name, a.path.clone()));
                close(app);
            });
    }

    // The button bar: icons with tooltips; Close stays text.
    {
        use super::iconbar::{self, SEP, tool};
        let ibar = iconbar::icon_bar(
            app,
            fid,
            bar.id(),
            "ActionEd",
            vec![
                tool(
                    "new",
                    "square-plus",
                    "New Action",
                    "Ins",
                    "a new action in the category shown",
                ),
                tool(
                    "standard",
                    "wand-sparkles",
                    "New Standard Action...",
                    "",
                    "File Open, Edit Copy, ... with their captions, shortcuts and pictures",
                ),
                SEP,
                tool("delete", "trash", "Delete", "Del", "delete the action"),
                SEP,
                tool(
                    "up",
                    "arrow-up",
                    "Move Up",
                    "Ctrl+Up",
                    "move the action up in its category",
                ),
                tool(
                    "down",
                    "arrow-down",
                    "Move Down",
                    "Ctrl+Down",
                    "move the action down in its category",
                ),
            ],
        );
        ibar.place(app, Rect::bounds(4, 3, 900 - 16 - 6 - 76 - 12 - 4, 30));
        ibar.set_anchors(
            app,
            Anchors::of(&[AnchorKind::Left, AnchorKind::Top, AnchorKind::Right]),
        );
        let b = app.create_control::<Button>(Some(fid), bar.id());
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption("Close");
        btn.ctl.set_bounds(900 - 16 - 76 - 6, 5, 76, 26);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
        btn.modal_result = ModalResult::Ok;
        btn.cancel = true;
        for (name, cmd) in [
            ("new", ViewCommand::New),
            ("delete", ViewCommand::Delete),
            ("up", ViewCommand::MoveUp),
            ("down", ViewCommand::MoveDown),
        ] {
            let run = run.clone();
            ibar.on(app, name, move |app| run(app, cmd));
        }
        let (st, change) = (st.clone(), change.clone());
        ibar.on(app, "standard", move |app| {
            let Some(std) = standard_action_dialog(app) else {
                return;
            };
            let list = st.borrow().list;
            change(
                app,
                Box::new(move |app, s| new_standard_action(app, s, list, &std)),
            );
        });
    }

    let first = actions_of(app, root, list).first().copied();
    show(app, first);
    focus_on_show(app, fid, vid);
    app.sync();
    app.set_focus(vid);
    app.show_modal(fid);
    app.destroy(f);
    let handler = st.borrow_mut().handler.take();
    handler.and_then(|(name, event)| app.find_component(root, &name).map(|id| (id, event)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORM: &str = "object F: Form\n  object L: ActionList\n    object A: Action\n      Caption = 'A'\n      Category = 'File'\n    end\n    object B: Action\n      Caption = 'B'\n    end\n    object C: Action\n      Caption = 'C'\n      Category = 'File'\n    end\n  end\nend\n";

    #[test]
    fn a_components_index_among_its_owners_is_the_order_actions_stream_in() {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        ccl::rfm::load_into(&mut app, f.id(), FORM).unwrap();
        let l = app.find_component(f.id(), "L").unwrap();
        let id = |app: &App, n: &str| app.find_component(f.id(), n).unwrap();
        let (a, b, c) = (id(&app, "A"), id(&app, "B"), id(&app, "C"));
        // C to A's place: first; the same ids, written in the new order.
        let at = app
            .registry
            .owned_by(f.id())
            .iter()
            .position(|x| *x == a)
            .unwrap();
        assert!(app.registry.set_component_index(c, at));
        assert_eq!(actions_of(&app, f.id(), l), vec![c, a, b]);
        let t = ccl::rfm::write(&app, f.id());
        let order: Vec<&str> = t
            .lines()
            .filter(|l| l.trim_start().starts_with("object "))
            .collect();
        assert_eq!(
            order,
            vec![
                "object F: Form",
                "  object L: ActionList",
                "    object C: Action",
                "    object A: Action",
                "    object B: Action"
            ]
        );
        // Past the end: last.
        assert!(app.registry.set_component_index(c, usize::MAX));
        assert_eq!(actions_of(&app, f.id(), l), vec![a, b, c]);
    }

    #[test]
    fn categories_filters_and_listed_order() {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        ccl::rfm::load_into(&mut app, f.id(), FORM).unwrap();
        let l = app.find_component(f.id(), "L").unwrap();
        let id = |app: &App, n: &str| app.find_component(f.id(), n).unwrap();
        let (a, b, c) = (id(&app, "A"), id(&app, "B"), id(&app, "C"));
        assert_eq!(actions_of(&app, f.id(), l), vec![a, b, c]);
        assert_eq!(
            filters_of(&app, f.id(), l),
            vec![
                Filter::All,
                Filter::Category("File".into()),
                Filter::NoCategory
            ]
        );
        // Grouped by category, those without one last.
        assert_eq!(listed(&app, f.id(), l, &Filter::All), vec![a, c, b]);
        assert_eq!(listed(&app, f.id(), l, &Filter::NoCategory), vec![b]);
        let rows = action_rows(&app, f.id(), l, &Filter::All);
        let shape: Vec<(bool, &str)> = rows
            .iter()
            .map(|r| (r.heading, r.caption.as_str()))
            .collect();
        assert_eq!(
            shape,
            vec![
                (true, "File"),
                (false, "A"),
                (false, "C"),
                (true, "(No Category)"),
                (false, "B")
            ]
        );
    }

    #[test]
    fn the_view_skips_headings_and_asks_for_commands() {
        let mut app = App::headless();
        let host = app.create_form::<Form>();
        let v = app.create_control::<ActionView>(Some(host.id()), host.id());
        let row = |heading: bool, caption: &str| ActionRow {
            action: None,
            tag: 0,
            heading,
            caption: caption.into(),
            detail: String::new(),
            shortcut: String::new(),
            picture: None,
        };
        let asked = Rc::new(RefCell::new(Vec::new()));
        {
            let asked = asked.clone();
            let view = app.get_mut::<ActionView>(v).unwrap();
            view.ctl.set_bounds(0, 0, 300, 300);
            view.set_rows(
                vec![
                    row(true, "File"),
                    row(false, "Open"),
                    row(true, "Edit"),
                    row(false, "Copy"),
                ],
                None,
            );
            assert_eq!(view.selected(), Some(1));
            view.on_command
                .set(move |_, _, a: &mut ViewArgs| asked.borrow_mut().push((a.row, a.command)));
        }
        app.with_taken_as::<ActionView, _>(v, |app, view| {
            view.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::DOWN),
                    shift: ShiftState::default(),
                },
            );
            view.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::UP),
                    shift: ShiftState::of(&[ShiftKey::Ctrl]),
                },
            );
            view.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::DELETE),
                    shift: ShiftState::default(),
                },
            );
        });
        assert_eq!(
            *asked.borrow(),
            vec![
                (Some(3), ViewCommand::Select),
                (Some(3), ViewCommand::MoveUp),
                (Some(3), ViewCommand::Delete)
            ]
        );
    }
}
