//! The pages of Tools > Options: rows that lay themselves out.
//!
//! A page is a scroll box of rows made with [`OptionsPageBuilder`]:
//! group boxes of related settings, fields with their label in a column as
//! wide as the page's longest label (labels wrap past two fifths of the
//! page), check boxes (in columns where a group asks for them), wrapped
//! notes, and under a path a status line that says what was found.  The
//! rows are placed again whenever the page changes size, so fields stretch
//! with the dialog and text wraps instead of running off the edge (the
//! page only ever scrolls vertically).  Every label, check box and button
//! gets an access key (Alt+letter) unless its caption names one.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use ccl::extctrls::GroupBox;
use ccl::stdctrls::{CheckBox, Label};

/// Room around a page's rows.
const MARGIN: i32 = 12;
const ROW_GAP: i32 = 6;
/// Between a field's label and the field.
const LABEL_GAP: i32 = 10;
/// Between two groups.
const GROUP_GAP: i32 = 10;
/// Inside a group box: left and right, under the caption, at the bottom.
const GROUP_PAD: i32 = 10;
const GROUP_TOP: i32 = 4;
const GROUP_BOTTOM: i32 = 8;
/// Between a row and the note or status line that explains it.
const NOTE_GAP: i32 = 2;
/// Between the controls of one row.
const BESIDE_GAP: i32 = 6;
/// Where a check box's caption starts (its notes line up there).
const CHECK_TEXT: i32 = 16;

/// Layout pixels at the UI size (see `crate::a11y::scale`).
pub fn px(n: i32) -> i32 {
    crate::a11y::scale::px(n)
}

thread_local! {
    /// The character cell of a grid widgetset (the terminal): gaps and fixed heights snap to whole cells there.
    static GRID: std::cell::Cell<Option<Size>> = const { std::cell::Cell::new(None) };
}

/// A horizontal gap of `n` layout pixels: whole cells on a cell grid.
fn gx(n: i32) -> i32 {
    let n = px(n);
    GRID.get().map_or(n, |g| (n + g.cx / 2) / g.cx * g.cx)
}

/// A vertical gap of `n` layout pixels: whole cells on a cell grid (under half a cell and a half is none).
fn gy(n: i32) -> i32 {
    let n = px(n);
    GRID.get().map_or(n, |g| (n + g.cy / 2 - 1) / g.cy * g.cy)
}

/// A width of at most (`up`: at least) `n`: whole cells on a cell grid.
fn wx(n: i32, up: bool) -> i32 {
    GRID.get()
        .map_or(n, |g| (n + if up { g.cx - 1 } else { 0 }) / g.cx * g.cx)
}

/// A height of at least `n`: whole cells on a cell grid.
fn hy(n: i32) -> i32 {
    GRID.get().map_or(n, |g| (n + g.cy - 1) / g.cy * g.cy)
}

thread_local! {
    /// Control -> (the height it was made with, the height placed): a height the
    /// code gives later is a new base, so scaling never compounds.
    static HEIGHTS: RefCell<std::collections::HashMap<ComponentId, (i32, i32)>> = RefCell::new(std::collections::HashMap::new());
}

/// The height a control of fixed height has at the UI size: what it was made
/// with scaled, never less than its text needs.
pub fn scaled_height(app: &App, id: ComponentId, fallback: i32) -> i32 {
    let Some(c) = app.control(id) else {
        return px(fallback);
    };
    let now = c.ctl().height();
    let base = HEIGHTS.with(|h| match h.borrow().get(&id) {
        Some((base, placed)) if *placed == now => *base,
        _ => now,
    });
    let want = hy(px(base.max(1)).max(pref(app, id).cy));
    HEIGHTS.with(|h| h.borrow_mut().insert(id, (base, want)));
    want
}

/// How wide a field is: to the page's right edge, or a fixed width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Fill,
    Fixed(i32),
}

/// What a status line says under a path: what was found, or what is
/// missing (a link when the text has a web address).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub text: String,
    pub ok: bool,
}

impl Status {
    pub fn found(text: impl Into<String>) -> Self {
        Status {
            text: text.into(),
            ok: true,
        }
    }
    pub fn missing(text: impl Into<String>) -> Self {
        Status {
            text: text.into(),
            ok: false,
        }
    }
    /// While the check runs.
    pub fn checking() -> Self {
        Status::found("Checking...")
    }
    /// "Found: <path>", or "Not found. <hint>".
    pub fn of(path: Option<&std::path::Path>, hint: &str) -> Self {
        match path {
            Some(p) => Status::found(format!("Found: {}", p.display())),
            None => Status::missing(format!("Not found. {hint}")),
        }
    }
}

/// The first web address in `text`.
pub fn web_address(text: &str) -> Option<&str> {
    let at = text.find("https://").or_else(|| text.find("http://"))?;
    let rest = &text[at..];
    let end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
    Some(rest[..end].trim_end_matches(['.', ',', ')', ';']))
}

/// What an Install button beside a path does: asks, starts installing,
/// and reports on the path's status line ([`InstallUi`]).
pub type InstallHook = Rc<dyn Fn(&mut App, InstallUi)>;

/// The status line of a path being installed.
#[derive(Clone)]
pub struct InstallUi {
    line: Handle<Label>,
    page: ComponentId,
    recheck: Rc<dyn Fn(&mut App)>,
}

impl InstallUi {
    /// Shows `text` on the line (the status check leaves it alone until
    /// [`done`](Self::done)).
    pub fn report(&self, app: &mut App, text: &str) {
        BUSY.with(|busy| {
            let mut busy = busy.borrow_mut();
            if !busy.contains(&self.line.id()) {
                busy.push(self.line.id());
            }
        });
        if let Some(l) = app.get_mut::<Label>(self.line.id()) {
            l.set_caption(text);
            relayout_page(app, self.page);
        }
    }
    /// The installation failed: `text` stays on the line (until the
    /// path is changed).
    pub fn failed(&self, app: &mut App, text: &str) {
        BUSY.with(|busy| busy.borrow_mut().retain(|x| *x != self.line.id()));
        if let Some(l) = app.get_mut::<Label>(self.line.id()) {
            l.set_caption(text);
            relayout_page(app, self.page);
        }
    }
    /// The installation ended: the program is looked for again.
    pub fn done(&self, app: &mut App) {
        BUSY.with(|busy| busy.borrow_mut().retain(|x| *x != self.line.id()));
        if app.exists(self.line.id()) {
            (self.recheck)(app);
        }
    }
}

thread_local! {
    /// What each path's status line said for a text (by the path's label),
    /// this session: shown at once when the dialog opens again, while the
    /// check runs anew.
    static STATUS_CACHE: RefCell<Vec<(String, String, Status)>> = const { RefCell::new(Vec::new()) };
    /// Status lines reporting an installation.
    static BUSY: RefCell<Vec<ComponentId>> = const { RefCell::new(Vec::new()) };
}

pub fn cached_status(key: &str, text: &str) -> Option<Status> {
    STATUS_CACHE.with(|c| {
        c.borrow()
            .iter()
            .find(|(k, t, _)| k == key && t == text)
            .map(|(_, _, s)| s.clone())
    })
}

pub fn remember_status(key: &str, text: &str, s: &Status) {
    STATUS_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(k, t, _)| !(k == key && t == text));
        c.push((key.to_string(), text.to_string(), s.clone()));
    });
}

/// Shows status `s` on `line` (a link when it names a web address), and
/// the Install button while the program is missing.
pub fn apply_status(
    app: &mut App,
    line: Handle<Label>,
    install: Option<Handle<Button>>,
    s: Status,
) {
    if !app.exists(line.id()) || BUSY.with(|b| b.borrow().contains(&line.id())) {
        return;
    }
    let link = if s.ok {
        None
    } else {
        web_address(&s.text).map(str::to_string)
    };
    if let Some(b) = install.and_then(|b| app.get_mut::<Button>(b.id())) {
        b.ctl.set_visible(!s.ok);
    }
    let l = &mut app[line];
    l.set_caption(s.text);
    let color = if link.is_some() {
        Color::System(SystemColor::HotLight)
    } else {
        Color::GRAY_TEXT
    };
    let font = Font {
        color,
        ..l.ctl.font().clone()
    };
    l.ctl.set_font(font);
    l.set_hot_track(link.is_some());
    l.ctl.set_cursor(if link.is_some() {
        Cursor::HandPoint
    } else {
        Cursor::Default
    });
    l.ctl.set_hint(
        link.as_deref()
            .map_or(String::new(), |u| format!("Open {u}")),
    );
    l.ctl.set_show_hint(link.is_some());
    l.ctl.on_click.set(move |_, _, _| {
        if let Some(u) = &link {
            ccl::utils::open_url(u);
        }
    });
}

pub enum Row {
    /// A group box around `rows`; `columns` > 1 puts runs of check boxes
    /// side by side.
    Group {
        group: ComponentId,
        rows: Vec<Row>,
        columns: usize,
    },
    Field {
        label: Option<ComponentId>,
        control: ComponentId,
        width: Width,
        beside: Vec<ComponentId>,
    },
    Check {
        check: ComponentId,
    },
    /// Wrapped text from the margin (plus `indent`), or under the fields
    /// (`under_field`); `tight` keeps it close to the row above.
    Text {
        label: ComponentId,
        indent: i32,
        under_field: bool,
        tight: bool,
    },
    Buttons {
        buttons: Vec<ComponentId>,
    },
    /// An icon tool bar across the page.
    Bar {
        bar: ComponentId,
    },
    /// Takes the height the other rows leave (at least `min`).
    Grow {
        control: ComponentId,
        min: i32,
    },
    Gap(i32),
}

type Rows = Rc<RefCell<Vec<Row>>>;

thread_local! {
    /// The pages built, to place one again from its id alone (a worker's
    /// answer changed a caption on it).
    static LAYOUTS: RefCell<Vec<PageLayout>> = const { RefCell::new(Vec::new()) };
}

/// Places the rows of page `page` again (see [`PageLayout::relayout`]).
pub fn relayout_page(app: &mut App, page: ComponentId) {
    let layout = LAYOUTS.with(|ls| {
        let mut ls = ls.borrow_mut();
        ls.retain(|l| app.exists(l.page));
        ls.iter().find(|l| l.page == page).cloned()
    });
    if let Some(l) = layout {
        l.relayout(app);
    }
}

/// A built page, to place again after a caption changed.
#[derive(Clone)]
pub struct PageLayout {
    page: ComponentId,
    rows: Rows,
}

impl PageLayout {
    /// Places the rows again for the page's size.
    pub fn relayout(&self, app: &mut App) {
        let Some(sb) = app.get::<ScrollBox>(self.page) else {
            return;
        };
        let (w, h, bar) = (sb.ctl.width(), sb.ctl.height(), sb.scroll_bar_size());
        place(app, &self.rows.borrow(), w, h, bar);
    }
    /// The page (its scroll box).
    pub fn page(&self) -> ComponentId {
        self.page
    }
}

/// Makes the rows of one page (see the module documentation).
pub struct OptionsPageBuilder {
    form: ComponentId,
    page: ComponentId,
    rows: Rows,
    /// The rows go into the last group.
    in_group: bool,
    /// The Install buttons the IDE can offer, by language and part (none in tests).
    install_hooks: Vec<(String, crate::lang::install::Part, InstallHook)>,
}

impl OptionsPageBuilder {
    /// Makes the Install buttons of `hooks` available to [`install_hook`](Self::install_hook).
    pub fn set_install_hooks(
        &mut self,
        hooks: Vec<(String, crate::lang::install::Part, InstallHook)>,
    ) {
        self.install_hooks = hooks;
    }

    /// The Install button hook for a language's `part` (its toolchain or server), when the IDE offers one.
    pub fn install_hook(
        &self,
        lang: &str,
        part: crate::lang::install::Part,
    ) -> Option<InstallHook> {
        self.install_hooks
            .iter()
            .find(|(l, p, _)| l == lang && *p == part)
            .map(|(_, _, h)| h.clone())
    }

    /// Rows on scroll box `page` of dialog `form`.
    pub fn new(form: ComponentId, page: ComponentId) -> Self {
        OptionsPageBuilder {
            form,
            page,
            rows: Rc::default(),
            in_group: false,
            install_hooks: Vec::new(),
        }
    }
    /// The dialog (owner of the controls).
    pub fn form(&self) -> ComponentId {
        self.form
    }
    /// The page (its scroll box).
    pub fn page(&self) -> ComponentId {
        self.page
    }
    /// The page's layout, to place the rows again after a caption changed.
    pub fn layout(&self) -> PageLayout {
        PageLayout {
            page: self.page,
            rows: self.rows.clone(),
        }
    }

    /// The rows being added to: the open group's, else the page's.
    fn with_rows<R>(&self, f: impl FnOnce(&mut Vec<Row>) -> R) -> R {
        let mut rows = self.rows.borrow_mut();
        if self.in_group
            && let Some(Row::Group { rows: inner, .. }) = rows.last_mut()
        {
            return f(inner);
        }
        f(&mut rows)
    }
    fn push(&mut self, row: Row) {
        self.with_rows(|rows| rows.push(row));
    }
    /// Where new controls go: the open group, else the page.
    pub fn parent(&self) -> ComponentId {
        let rows = self.rows.borrow();
        match rows.last() {
            Some(Row::Group { group, .. }) if self.in_group => *group,
            _ => self.page,
        }
    }
    fn label(&self, app: &mut App, text: &str) -> Handle<Label> {
        let l = self.create::<Label>(app);
        app[l].set_caption(text);
        l
    }
    /// A control of class `T` in the open group (or on the page).
    pub fn create<T: Control + Default>(&self, app: &mut App) -> Handle<T> {
        app.create_control::<T>(Some(self.form), self.parent())
    }

    /// A group box titled `title`: the rows that follow go into it, up to
    /// the next group or [`end_group`](Self::end_group).
    pub fn group(&mut self, app: &mut App, title: &str) -> Handle<GroupBox> {
        self.in_group = false;
        let g = app.create_control::<GroupBox>(Some(self.form), self.page);
        app[g].set_caption(title);
        self.rows.borrow_mut().push(Row::Group {
            group: g.id(),
            rows: Vec::new(),
            columns: 1,
        });
        self.in_group = true;
        g
    }
    /// The rows that follow go on the page again.
    pub fn end_group(&mut self) {
        self.in_group = false;
    }
    /// The open group puts runs of check boxes `n` side by side (when
    /// their captions fit).
    pub fn columns(&mut self, n: usize) {
        if self.in_group
            && let Some(Row::Group { columns, .. }) = self.rows.borrow_mut().last_mut()
        {
            *columns = n.max(1);
        }
    }

    /// `control` with `label` (its access key focuses the control) in the
    /// label column; `None`: the control starts at the margin.
    pub fn field(
        &mut self,
        app: &mut App,
        label: Option<&str>,
        control: ComponentId,
        width: Width,
    ) {
        let label = label.map(|text| {
            let l = self.label(app, text);
            app[l].set_focus_control(Some(control));
            l.id()
        });
        self.push(Row::Field {
            label,
            control,
            width,
            beside: Vec::new(),
        });
    }
    /// Puts `control` beside the last field (a button, a short label).
    pub fn beside(&mut self, control: ComponentId) {
        self.with_rows(|rows| {
            if let Some(Row::Field { beside, .. }) = rows
                .iter_mut()
                .rev()
                .find(|r| matches!(r, Row::Field { .. }))
            {
                beside.push(control);
            }
        });
    }
    /// A button beside the last field.
    pub fn button_beside(&mut self, app: &mut App, caption: &str) -> Handle<Button> {
        let b = self.create::<Button>(app);
        app[b].ctl.set_caption(caption);
        self.beside(b.id());
        b
    }
    /// A labeled text box `width` wide beside the last field (two short
    /// fields on one row).
    pub fn edit_beside(
        &mut self,
        app: &mut App,
        label: &str,
        text: &str,
        width: i32,
    ) -> Handle<Edit> {
        let l = self.label(app, label);
        let e = self.create::<Edit>(app);
        app[e].set_text(text);
        app[e].ctl.set_width(width);
        app[l].set_focus_control(Some(e.id()));
        self.beside(l.id());
        self.beside(e.id());
        e
    }
    /// A text box.
    pub fn edit(&mut self, app: &mut App, label: &str, text: &str, width: Width) -> Handle<Edit> {
        let e = self.create::<Edit>(app);
        app[e].set_text(text);
        self.field(app, Some(label), e.id(), width);
        e
    }
    /// A labeled search box with a clear cross (see [`crate::designer::filterbox`]).
    pub fn search(
        &mut self,
        app: &mut App,
        label: &str,
        hint: &str,
        width: Width,
    ) -> Handle<ccl::searchbox::SearchBox> {
        let e = self.create::<ccl::searchbox::SearchBox>(app);
        app[e].set_show_search_button(false);
        app[e].set_text_hint(hint);
        self.field(app, Some(label), e.id(), width);
        e
    }
    /// A drop-down list of `items` with `index` chosen.
    pub fn combo(
        &mut self,
        app: &mut App,
        label: &str,
        items: Vec<String>,
        index: i32,
        width: Width,
    ) -> Handle<ComboBox> {
        let c = self.create::<ComboBox>(app);
        app[c].set_style(ComboBoxStyle::DropDownList);
        app[c].items_mut().set_from_vec(items);
        app[c].set_item_index(index);
        self.field(app, Some(label), c.id(), width);
        c
    }
    /// A read-only value in the label column's row (it wraps).
    pub fn info(&mut self, app: &mut App, label: &str, value: &str) -> Handle<Label> {
        let v = self.label(app, value);
        app[v].set_show_accel_char(false);
        self.field(app, Some(label), v.id(), Width::Fill);
        v
    }
    /// A read-only text box (a command line to copy).
    pub fn read_only(&mut self, app: &mut App, label: &str, text: &str) -> Handle<Edit> {
        let e = self.edit(app, label, text, Width::Fill);
        app[e].set_read_only(true);
        e
    }
    /// A program's path: a text box (empty: `placeholder`, found by
    /// itself), a Browse button, and a status line under it that `status`
    /// fills from the text as it is typed.  `status` runs on a worker
    /// (finding a program can mean starting it): the line says what it
    /// said for the same text before, else "Checking...", until it answers.
    pub fn path(
        &mut self,
        app: &mut App,
        label: &str,
        text: &str,
        placeholder: &str,
        status: impl Fn(&str) -> Status + Send + Sync + 'static,
    ) -> Handle<Edit> {
        self.path_with_install(app, label, text, placeholder, status, None)
    }
    /// [`path`](Self::path) with an Install button beside it while the
    /// status says the program is missing: `install` starts installing it
    /// (after asking) and reports on the status line.
    pub fn path_with_install(
        &mut self,
        app: &mut App,
        label: &str,
        text: &str,
        placeholder: &str,
        status: impl Fn(&str) -> Status + Send + Sync + 'static,
        install: Option<InstallHook>,
    ) -> Handle<Edit> {
        let e = self.edit(app, label, text, Width::Fill);
        app[e].set_text_hint(placeholder);
        let browse = self.button_beside(app, "...");
        app[browse].ctl.set_hint("Browse for the program");
        app[browse].ctl.set_show_hint(true);
        let title = label.replace('&', "").trim_end_matches(':').to_string();
        let install_button = install.as_ref().map(|_| {
            let b = self.button_beside(app, "Install...");
            app[b].ctl.set_hint(format!("Install {title}"));
            app[b].ctl.set_show_hint(true);
            app[b].ctl.set_visible(false);
            b
        });
        {
            let title = title.clone();
            app[browse].ctl.on_click.set(move |app, _, _| {
                let dlg = app.create::<ccl::dialogs::OpenDialog>(None);
                let current = std::path::PathBuf::from(app[e].text().trim());
                {
                    let d = &mut app[dlg].dlg;
                    d.title = title.clone();
                    d.filter = if cfg!(windows) {
                        "Programs (*.exe;*.cmd;*.bat)|*.exe;*.cmd;*.bat|All files (*.*)|*.*".into()
                    } else {
                        "All files|*".into()
                    };
                    if let Some(dir) = current.parent().filter(|d| d.is_dir()) {
                        d.initial_dir = dir.display().to_string();
                    }
                }
                let chosen = app
                    .with_taken_as::<ccl::dialogs::OpenDialog, _>(dlg, |app, d| {
                        d.execute(app).then(|| d.dlg.file_name.clone())
                    })
                    .flatten();
                app.destroy(dlg);
                if let Some(p) = chosen {
                    app[e].set_text(p);
                }
                app.set_focus(e.id());
            });
        }
        let line = self.note(app, "");
        let page = self.page;
        let status = std::sync::Arc::new(status);
        let key = title.clone();
        let show = Rc::new(move |app: &mut App| {
            let text = app[e].text().trim().to_string();
            let known = cached_status(&key, &text);
            apply_status(
                app,
                line,
                install_button,
                known.unwrap_or_else(Status::checking),
            );
            relayout_page(app, page);
            let (status, sender, key) = (status.clone(), app.sender(), key.clone());
            std::thread::spawn(move || {
                let s = status(&text);
                sender.queue(move |app| {
                    remember_status(&key, &text, &s);
                    // The answer for the text in the box (not one typed
                    // over since).
                    if app
                        .get::<Edit>(e.id())
                        .is_some_and(|ed| ed.text().trim() == text)
                    {
                        apply_status(app, line, install_button, s);
                        relayout_page(app, page);
                    }
                });
            });
        });
        show(app);
        if let (Some(b), Some(install)) = (install_button, install) {
            let show = show.clone();
            app[b].ctl.on_click.set(move |app, _, _| {
                let show = show.clone();
                let recheck: Rc<dyn Fn(&mut App)> = Rc::new(move |app: &mut App| {
                    BUSY.with(|busy| busy.borrow_mut().retain(|x| *x != line.id()));
                    show(app);
                });
                install(
                    app,
                    InstallUi {
                        line,
                        page,
                        recheck,
                    },
                );
            });
        }
        app[e].on_change.set(move |app, sender, _| {
            let show = show.clone();
            app.defer_until_back(sender.base().id(), move |app| show(app));
        });
        e
    }
    /// A value in the label column's row that `value` finds on a worker
    /// (it may start a program): what it said before, else "Checking...",
    /// until it answers.
    pub fn info_later(
        &mut self,
        app: &mut App,
        label: &str,
        value: impl FnOnce() -> String + Send + 'static,
    ) -> Handle<Label> {
        let key = format!("info:{}", label.replace('&', ""));
        let known = cached_status(&key, "").map_or_else(|| "Checking...".to_string(), |s| s.text);
        let v = self.info(app, label, &known);
        let (sender, page) = (app.sender(), self.page);
        std::thread::spawn(move || {
            let text = value();
            sender.queue(move |app| {
                remember_status(&key, "", &Status::found(text.clone()));
                if let Some(l) = app.get_mut::<Label>(v.id()) {
                    l.set_caption(text);
                    relayout_page(app, page);
                }
            });
        });
        v
    }
    /// A check box.
    pub fn check(&mut self, app: &mut App, caption: &str, on: bool) -> Handle<CheckBox> {
        let c = self.create::<CheckBox>(app);
        app[c].set_caption(caption);
        app[c].set_checked(on);
        self.push(Row::Check { check: c.id() });
        c
    }
    /// Gray wrapped text that explains the row above: under a field's
    /// box, under a check box's caption, or from the margin.
    pub fn note(&mut self, app: &mut App, text: &str) -> Handle<Label> {
        let (indent, under_field, tight) = self.with_rows(|rows| match rows.last() {
            Some(
                Row::Field { .. }
                | Row::Text {
                    under_field: true, ..
                },
            ) => (0, true, true),
            Some(Row::Check { .. }) => (px(CHECK_TEXT), false, true),
            Some(Row::Text { indent, .. }) => (*indent, false, true),
            _ => (0, false, false),
        });
        let l = self.label(app, text);
        app[l].set_show_accel_char(false);
        let font = Font {
            color: Color::GRAY_TEXT,
            ..app[l].ctl.font().clone()
        };
        app[l].ctl.set_font(font);
        self.push(Row::Text {
            label: l.id(),
            indent,
            under_field,
            tight,
        });
        l
    }
    /// A wrapped paragraph from the margin.
    pub fn text(&mut self, app: &mut App, text: &str) -> Handle<Label> {
        let l = self.label(app, text);
        app[l].set_show_accel_char(false);
        self.push(Row::Text {
            label: l.id(),
            indent: 0,
            under_field: false,
            tight: false,
        });
        l
    }
    /// A row of buttons from the margin.
    pub fn buttons(&mut self, app: &mut App, captions: &[&str]) -> Vec<Handle<Button>> {
        let buttons: Vec<Handle<Button>> = captions
            .iter()
            .map(|c| {
                let b = self.create::<Button>(app);
                app[b].ctl.set_caption(*c);
                b
            })
            .collect();
        self.push(Row::Buttons {
            buttons: buttons.iter().map(|b| b.id()).collect(),
        });
        buttons
    }
    /// A row of icon buttons across the page (see [`super::iconbar`]).
    pub fn icon_bar(
        &mut self,
        app: &mut App,
        prefix: &str,
        items: Vec<super::iconbar::Item>,
    ) -> super::iconbar::IconBar {
        let bar = super::iconbar::icon_bar(app, self.form, self.parent(), prefix, items);
        bar.place(app, Rect::bounds(0, 0, bar.width, super::iconbar::height()));
        self.push(Row::Bar { bar: bar.bar });
        bar
    }
    /// `control` across the page, taking the height the other rows leave.
    pub fn grow(&mut self, control: ComponentId, min: i32) {
        self.push(Row::Grow { control, min });
    }
    /// Extra room before the next row.
    pub fn gap(&mut self, px: i32) {
        self.push(Row::Gap(px));
    }

    /// Done: access keys for the captions without one, and the rows
    /// placed now and whenever the page changes size.
    pub fn finish(self, app: &mut App) -> PageLayout {
        let mut keyed: Vec<ComponentId> = Vec::new();
        keyed_controls(app, &self.rows.borrow(), &mut keyed);
        let captions: Vec<String> = keyed
            .iter()
            .map(|id| {
                app.control(*id)
                    .map(|c| c.ctl().caption().to_string())
                    .unwrap_or_default()
            })
            .collect();
        for (id, caption) in keyed.iter().zip(access_keys(&captions)) {
            if let Some(c) = app.control_mut(*id) {
                c.ctl_mut().set_caption(caption);
            }
        }
        // The rows measure their text: the UI size is applied here, not by scaling the page's geometry.
        crate::a11y::scale::exempt(self.page);
        let layout = self.layout();
        let rows = self.rows.clone();
        app[Handle::<ScrollBox>::from_id(self.page)]
            .ctl
            .on_resize
            .set(move |app, sender, _| {
                let Some(sb) = sender.downcast_ref::<ScrollBox>() else {
                    return;
                };
                let (w, h, bar) = (sb.ctl.width(), sb.ctl.height(), sb.scroll_bar_size());
                place(app, &rows.borrow(), w, h, bar);
            });
        layout.relayout(app);
        LAYOUTS.with(|ls| ls.borrow_mut().push(layout.clone()));
        layout
    }
}

/// The controls of `rows` whose captions take an access key, in order:
/// labels of focusable fields, check boxes and buttons.
pub fn keyed_controls(app: &App, rows: &[Row], out: &mut Vec<ComponentId>) {
    let focuses = |l: &ComponentId| {
        app.get::<Label>(*l)
            .and_then(|l| l.focus_control())
            .is_some_and(|f| app.control(f).is_some_and(|c| c.can_focus()))
    };
    for row in rows {
        match row {
            Row::Group { rows, .. } => keyed_controls(app, rows, out),
            Row::Field { label, beside, .. } => {
                out.extend(label.iter().copied().filter(focuses));
                out.extend(
                    beside
                        .iter()
                        .copied()
                        .filter(|b| app.get::<Button>(*b).is_some() || focuses(b)),
                );
            }
            Row::Check { check } => out.push(*check),
            Row::Buttons { buttons } => out.extend(buttons.iter().copied()),
            _ => {}
        }
    }
}

/// `captions` with an access key (`&`) each where one is free: the first
/// letter of a word, else any letter or digit, never one taken already.
pub fn access_keys(captions: &[String]) -> Vec<String> {
    let mut used: Vec<char> = captions
        .iter()
        .filter_map(|c| ccl::menus::accel_char(c))
        .collect();
    captions
        .iter()
        .map(|c| {
            if ccl::menus::accel_char(c).is_some() || c.contains('&') {
                return c.clone();
            }
            let free =
                |ch: char| ch.is_ascii_alphanumeric() && !used.contains(&ch.to_ascii_lowercase());
            let word_start = |i: usize| i == 0 || !c[..i].ends_with(char::is_alphanumeric);
            let pick = c
                .char_indices()
                .find(|(i, ch)| word_start(*i) && free(*ch))
                .or_else(|| c.char_indices().find(|(_, ch)| free(*ch)));
            match pick {
                Some((i, ch)) => {
                    used.push(ch.to_ascii_lowercase());
                    format!("{}&{}", &c[..i], &c[i..])
                }
                None => c.clone(),
            }
        })
        .collect()
}

pub fn pref(app: &App, id: ComponentId) -> Size {
    app.control(id).map_or_else(Size::default, |c| {
        c.preferred_size(app.metrics())
            .unwrap_or_else(|| c.ctl().size())
    })
}

/// A caption's width on one line (accelerator marks left out).
pub fn text_width(app: &App, id: ComponentId) -> i32 {
    let Some(c) = app.control(id) else { return 0 };
    let (text, _) = ccl::menus::split_accel(c.ctl().caption());
    // The control's own font: mirrored from its parents' (`mirror_row`) while they can be reached.
    text.split('\n')
        .map(|l| app.metrics().text_width(l, c.ctl().font()))
        .max()
        .unwrap_or(0)
}

pub fn line_height(app: &App, id: ComponentId) -> i32 {
    app.control(id)
        .map_or(15, |c| app.metrics().text_height(c.ctl().font()))
}

pub fn set_bounds(app: &mut App, id: ComponentId, x: i32, y: i32, w: i32, h: i32) {
    if let Some(c) = app.control_mut(id) {
        c.ctl_mut().set_bounds(x, y, w.max(0), h.max(0));
    }
}

/// A wrapped label `w` wide at (x, y): its height.
pub fn place_label(app: &mut App, id: ComponentId, x: i32, y: i32, w: i32) -> i32 {
    if let Some(l) = app.get_mut::<Label>(id) {
        l.set_word_wrap(true);
    }
    set_bounds(app, id, x, y, w, 1);
    let h = if app
        .control(id)
        .is_some_and(|c| c.ctl().caption().is_empty())
    {
        0
    } else {
        pref(app, id).cy
    };
    set_bounds(app, id, x, y, w, h);
    h
}

pub fn shown(app: &App, id: ComponentId) -> bool {
    app.control(id).is_some_and(|c| c.ctl().visible())
}

/// The widest label of the fields shown in `rows` (groups included).
pub fn widest_label(app: &App, rows: &[Row]) -> i32 {
    rows.iter()
        .map(|r| match r {
            Row::Group { rows, .. } => widest_label(app, rows),
            Row::Field {
                label: Some(l),
                control,
                ..
            } if shown(app, *control) => text_width(app, *l),
            _ => 0,
        })
        .max()
        .unwrap_or(0)
}

/// Places `rows` on a page `w` x `h`: with the vertical scroll bar's room
/// taken when they do not fit, and a growing row filling what is left.
pub fn place(app: &mut App, rows: &[Row], w: i32, h: i32, bar: i32) {
    if w <= 0 || h <= 0 {
        return;
    }
    GRID.set(app.widgetset().cell_size());
    // Labels and buttons size themselves by their own font: it is the one they show.
    if crate::a11y::scale::current() != 100 {
        for r in rows {
            mirror_row(app, r);
        }
    }
    let bottom = place_page(app, rows, w, 0);
    if bottom > h {
        place_page(app, rows, w - bar, 0);
    } else if bottom < h && rows.iter().any(|r| matches!(r, Row::Grow { .. })) {
        place_page(app, rows, w, h - bottom);
    }
}

pub fn mirror_row(app: &mut App, row: &Row) {
    use crate::a11y::scale::mirror_fonts_under;
    let one = |app: &mut App, id: ComponentId| {
        mirror_fonts_under(app, id);
        if app.control(id).is_some_and(|c| c.ctl().parent_font()) {
            crate::a11y::scale::mirror_font_of(app, id);
        }
    };
    match row {
        Row::Group { group, .. } => one(app, *group),
        Row::Field {
            label,
            control,
            beside,
            ..
        } => {
            for id in label
                .iter()
                .chain(std::iter::once(control))
                .chain(beside.iter())
            {
                one(app, *id);
            }
        }
        Row::Check { check } => one(app, *check),
        Row::Text { label, .. } => one(app, *label),
        Row::Buttons { buttons } => buttons.iter().for_each(|b| one(app, *b)),
        Row::Bar { bar } => one(app, *bar),
        Row::Grow { control, .. } => one(app, *control),
        Row::Gap(_) => {}
    }
}

/// Places the page's rows `width` wide (a growing row `extra` taller than
/// its least); the bottom of the page.
pub fn place_page(app: &mut App, rows: &[Row], width: i32, extra: i32) -> i32 {
    let inner = wx((width - 2 * gx(MARGIN)).max(px(120)), false);
    let label_w = wx(
        widest_label(app, rows).min((inner * 2 / 5).max(px(60))),
        true,
    );
    place_rows(
        app,
        rows,
        gx(MARGIN),
        gx(MARGIN) + inner,
        label_w,
        1,
        extra,
        if GRID.get().is_some() {
            0
        } else {
            px(MARGIN) - 2
        },
    ) + gy(MARGIN)
}

/// A control beside a field: buttons at least a standard width, a Browse
/// button narrow.
pub fn beside_width(app: &App, id: ComponentId) -> i32 {
    let w = pref(app, id).cx;
    match app.get::<Button>(id) {
        Some(b) if b.ctl.caption() == "..." => w.max(px(30)),
        Some(_) => w.max(px(80)),
        None => w,
    }
}

/// A check box at (x, y), at most `avail` wide (wrapping past it): its
/// height.
pub fn place_check(app: &mut App, check: ComponentId, x: i32, y: i32, avail: i32) -> i32 {
    app[Handle::<CheckBox>::from_id(check)].set_word_wrap(false);
    let natural = pref(app, check);
    let s = if natural.cx > avail {
        app[Handle::<CheckBox>::from_id(check)].set_word_wrap(true);
        set_bounds(app, check, x, y, avail, natural.cy);
        Size::new(avail - 4, pref(app, check).cy)
    } else {
        natural
    };
    set_bounds(app, check, x, y, s.cx + 4, s.cy);
    s.cy
}

/// Places `rows` from `left` to `right` (in their parent's client
/// coordinates) from `y`, fields after a label column `label_w` wide and
/// runs of check boxes `columns` side by side; the bottom of the last row.
#[allow(clippy::too_many_arguments)]
pub fn place_rows(
    app: &mut App,
    rows: &[Row],
    left: i32,
    right: i32,
    label_w: i32,
    columns: usize,
    extra: i32,
    top: i32,
) -> i32 {
    let column = left + label_w + gx(LABEL_GAP);
    let mut y = top;
    let mut i = 0;
    while i < rows.len() {
        let first = i == 0;
        match &rows[i] {
            Row::Group {
                group,
                rows: inner,
                columns,
            } => {
                if !first {
                    y += gy(GROUP_GAP) - gy(ROW_GAP);
                }
                // A cell grid frames a group a cell thick (its box only knows once painted).
                let insets = match GRID.get() {
                    Some(g) => Rect::new(g.cx, g.cy, g.cx, g.cy),
                    None => app
                        .control(*group)
                        .map_or(Rect::new(2, 18, 2, 2), |c| c.client_insets()),
                };
                let w = right - left;
                set_bounds(app, *group, left, y, w, insets.top + insets.bottom + 1);
                let client_w = w - insets.left - insets.right;
                let bottom = place_rows(
                    app,
                    inner,
                    gx(GROUP_PAD),
                    client_w - gx(GROUP_PAD),
                    label_w,
                    *columns,
                    extra,
                    gy(GROUP_TOP),
                );
                let h = insets.top + bottom + gy(GROUP_BOTTOM) + insets.bottom;
                set_bounds(app, *group, left, y, w, h);
                y += h + gy(ROW_GAP);
            }
            Row::Field {
                label,
                control,
                width,
                beside,
            } => {
                if !shown(app, *control) {
                    i += 1;
                    continue;
                }
                let x = if label.is_some() { column } else { left };
                let beside: Vec<ComponentId> =
                    beside.iter().copied().filter(|b| shown(app, *b)).collect();
                let widths: Vec<i32> = beside.iter().map(|b| beside_width(app, *b)).collect();
                let beside_w: i32 = widths.iter().map(|w| w + gx(BESIDE_GAP)).sum();
                let room = (right - x - beside_w).max(px(40));
                let w = match width {
                    Width::Fill => room,
                    Width::Fixed(f) => wx(px(*f), true).min(room),
                };
                let is_label = app.get::<Label>(*control).is_some();
                let ch = if is_label {
                    place_label(app, *control, x, y, w).max(line_height(app, *control))
                } else {
                    scaled_height(app, *control, 23)
                };
                if !is_label {
                    set_bounds(app, *control, x, y, w, ch);
                }
                // The label's first line level with the text in the box.
                let text_top = if is_label {
                    0
                } else {
                    (ch - line_height(app, *control)) / 2
                };
                let mut bottom = y + ch;
                if let Some(l) = label {
                    let lh = place_label(app, *l, left, y + text_top, label_w);
                    bottom = bottom.max(y + text_top + lh);
                }
                let mut bx = x + w + gx(BESIDE_GAP);
                for (b, bw) in beside.iter().zip(widths) {
                    if app.get::<Label>(*b).is_some() {
                        let lh = pref(app, *b).cy;
                        // A label before a box: a little more room before it.
                        bx += gx(BESIDE_GAP);
                        set_bounds(app, *b, bx, y + text_top, bw, lh);
                    } else if app.get::<Button>(*b).is_some() {
                        set_bounds(app, *b, bx, y, bw, ch.max(hy(px(23))));
                    } else {
                        let h = if app.control(*b).is_some() {
                            scaled_height(app, *b, ch)
                        } else {
                            ch
                        };
                        set_bounds(app, *b, bx, y, bw, h);
                    }
                    bx += bw + gx(BESIDE_GAP);
                }
                y = bottom + gy(ROW_GAP);
            }
            Row::Check { .. } => {
                // A run of check boxes without notes: side by side when the
                // group asks for columns and the captions fit.
                let mut run = Vec::new();
                let mut j = i;
                while let Some(Row::Check { check }) = rows.get(j) {
                    let noted = matches!(rows.get(j + 1), Some(Row::Text { tight: true, .. }));
                    if noted && !run.is_empty() {
                        break;
                    }
                    run.push(*check);
                    j += 1;
                    if noted {
                        break;
                    }
                }
                let run: Vec<ComponentId> = run.into_iter().filter(|c| shown(app, *c)).collect();
                // Columns as wide as the widest caption needs (not spread
                // across a wide page), when they fit.
                let widest = run
                    .iter()
                    .map(|c| {
                        app[Handle::<CheckBox>::from_id(*c)].set_word_wrap(false);
                        pref(app, *c).cx
                    })
                    .max()
                    .unwrap_or(0);
                let col_w = ((right - left) / columns.max(1) as i32).min(widest + 40);
                let fits = columns > 1 && run.len() > 1 && widest + 12 <= col_w;
                if fits {
                    let per_col = run.len().div_ceil(columns);
                    let mut bottom = y;
                    for (k, c) in run.iter().enumerate() {
                        let (col, row) = (k / per_col, k % per_col);
                        let cy = y + row as i32
                            * (hy(px(19).max(line_height(app, run[0]) + 4)) + gy(ROW_GAP));
                        let h = place_check(app, *c, left + col as i32 * col_w, cy, col_w - 8);
                        bottom = bottom.max(cy + h);
                    }
                    y = bottom + gy(ROW_GAP);
                } else {
                    for c in run {
                        let h = place_check(app, c, left, y, right - left);
                        y += h + gy(ROW_GAP);
                    }
                }
                i = j;
                continue;
            }
            Row::Text {
                label,
                indent,
                under_field,
                tight,
            } => {
                let empty = app
                    .control(*label)
                    .is_none_or(|c| c.ctl().caption().is_empty() || !c.ctl().visible());
                if empty {
                    set_bounds(app, *label, left, y, 0, 0);
                    i += 1;
                    continue;
                }
                if *tight {
                    y -= gy(ROW_GAP) - gy(NOTE_GAP);
                }
                let x = if *under_field { column } else { left + indent };
                let h = place_label(app, *label, x, y, right - x);
                y += h + gy(ROW_GAP);
            }
            Row::Buttons { buttons } => {
                let mut x = left;
                let mut row_h = hy(px(26));
                for b in buttons {
                    let bw = pref(app, *b).cx.max(px(88));
                    let bh = hy(px(26)).max(pref(app, *b).cy);
                    set_bounds(app, *b, x, y, bw, bh);
                    x += bw + gx(BESIDE_GAP);
                    row_h = row_h.max(bh);
                }
                y += row_h + gy(ROW_GAP);
            }
            Row::Bar { bar } => {
                set_bounds(app, *bar, left, y, right - left, super::iconbar::height());
                y += super::iconbar::height() + gy(ROW_GAP);
            }
            Row::Grow { control, min } => {
                set_bounds(app, *control, left, y, right - left, px(*min) + extra);
                y += px(*min) + extra + gy(ROW_GAP);
            }
            Row::Gap(px) => y += px,
        }
        i += 1;
    }
    y - gy(ROW_GAP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_get_free_access_keys_and_web_addresses_are_found() {
        let caps: Vec<String> = ["&Font:", "Font size:", "Tab width:", "Show the grid", "..."]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            access_keys(&caps),
            [
                "&Font:",
                "Font &size:",
                "&Tab width:",
                "Show the &grid",
                "..."
            ]
        );
        assert_eq!(
            web_address("Not found. Install Nim: https://nim-lang.org/install.html (choosenim)."),
            Some("https://nim-lang.org/install.html")
        );
        assert_eq!(
            web_address("Not found: https://pixi.sh"),
            Some("https://pixi.sh")
        );
        assert_eq!(web_address("Found: C:\\x"), None);
    }
}
