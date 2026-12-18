//! The "Connect to Database..." wizard's dialog: three steps (the
//! database, the connection, the tables) with a rail of steps at the
//! left, Back / Next / Create at the bottom.  What it makes is
//! [`super::dbmodule::generate`]'s; the dialog only asks.
//!
//! [`WizardDialog`] builds the form and moves between its steps, so tests
//! drive it without a modal loop; [`run_wizard`] shows it modally.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::app::App;
use ccl::checklst::CheckListBox;
use ccl::component::ComponentId;
use ccl::controls::*;
use ccl::db::schema::{Schema, TableKind};
use ccl::extctrls::Panel;
use ccl::forms::Form;
use ccl::stdctrls::{Button, CheckBox, ComboBox, ComboBoxStyle, Edit, Label, RadioButton};
use ccl::types::*;

use super::dbmodule::{ConnectionSpec, DbEngine, GenOptions};

/// What the wizard was finished with.
#[derive(Clone, Debug, PartialEq)]
pub struct WizardResult {
    pub spec: ConnectionSpec,
    pub schema: Schema,
    /// The tables ticked, and the options.
    pub options: GenOptions,
    /// The tables not ticked (a refresh does not add them).
    pub excluded: Vec<String>,
}

/// The steps.
pub const STEPS: [&str; 3] = ["Database", "Connection", "Tables"];

/// What the dialog keeps between its controls' events.
#[derive(Default)]
struct Model {
    step: usize,
    engine: DbEngine,
    schema: Option<Schema>,
    /// Every table and view: name (`schema.name`), caption, ticked.
    tables: Vec<(String, String, bool)>,
    /// The rows the list shows now (indexes into `tables`).
    shown: Vec<usize>,
}

/// The wizard's form and controls.
#[derive(Clone)]
pub struct WizardDialog {
    pub form: ComponentId,
    model: Rc<RefCell<Model>>,
    rail: Vec<ComponentId>,
    title: ComponentId,
    subtitle: ComponentId,
    pages: [ComponentId; 3],
    radios: Vec<(DbEngine, ComponentId)>,
    /// Connection fields: (property, label, input).
    fields: Vec<(&'static str, ComponentId, ComponentId)>,
    browse: ComponentId,
    list_dbs: ComponentId,
    pub test: ComponentId,
    pub result: ComponentId,
    pub filter: ComponentId,
    pub list: ComponentId,
    pub count: ComponentId,
    pub opt_fields: ComponentId,
    pub opt_lookups: ComponentId,
    pub opt_links: ComponentId,
    pub back: ComponentId,
    pub next: ComponentId,
    pub finish: ComponentId,
}

const W: i32 = 720;
const H: i32 = 520;
const RAIL: i32 = 176;
const HEADER: i32 = 64;
const BOTTOM: i32 = 52;

fn accent() -> Color {
    ccl::styles::adapt(Color::Rgb(0, 112, 210))
}
fn dim() -> Color {
    ccl::styles::adapt(Color::Rgb(108, 116, 130))
}

fn label(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let l = app.create_control::<Label>(Some(form), parent);
    app[l].set_caption(text);
    app[l].ctl_mut().set_bounds(x, y, w, 18);
    l.id()
}

fn edit(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let e = app.create_control::<Edit>(Some(form), parent);
    app[e].set_text(text);
    app[e].ctl.set_bounds(x, y, w, 24);
    e.id()
}

fn button(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    caption: &str,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let b = app.create_control::<Button>(Some(form), parent);
    app[b].ctl.set_caption(caption);
    app[b].ctl.set_bounds(x, y, w, 28);
    b.id()
}

fn check(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    caption: &str,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let c = app.create_control::<CheckBox>(Some(form), parent);
    app[c].set_caption(caption);
    app[c].set_checked(true);
    app[c].ctl.set_bounds(x, y, w, 20);
    app[c].ctl.set_auto_size(false);
    c.id()
}

fn panel(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    align: Align,
    size: i32,
    color: Option<Color>,
) -> ComponentId {
    let p = app.create_control::<Panel>(Some(form), parent);
    let pn = &mut app[p];
    pn.bevel_outer = BevelKind::None;
    pn.ctl.set_align(align);
    match align {
        Align::Left | Align::Right => pn.ctl.set_width(size),
        Align::Top | Align::Bottom => pn.ctl.set_height(size),
        _ => {}
    }
    if let Some(c) = color {
        pn.ctl.set_color(c);
        pn.ctl.parent_color = false;
    }
    p.id()
}

fn text_of(app: &App, id: ComponentId) -> String {
    if let Some(s) = app.get::<ccl::searchbox::SearchBox>(id) {
        return s.text();
    }
    if let Some(e) = app.get::<Edit>(id) {
        return e.text().to_string();
    }
    app.get::<ComboBox>(id)
        .map(|c| c.text().to_string())
        .unwrap_or_default()
}

fn set_text(app: &mut App, id: ComponentId, text: &str) {
    if let Some(e) = app.get_mut::<Edit>(id) {
        e.set_text(text);
    } else if let Some(c) = app.get_mut::<ComboBox>(id) {
        c.set_text(text);
    }
}

fn say(app: &mut App, id: ComponentId, text: &str, ok: Option<bool>) {
    if let Some(l) = app.get_mut::<Label>(id) {
        l.set_caption(text);
        l.ctl_mut().font_mut().color = match ok {
            Some(true) => ccl::styles::adapt(Color::Rgb(22, 128, 60)),
            Some(false) => ccl::styles::adapt(Color::Rgb(196, 43, 28)),
            None => dim(),
        };
    }
}

/// The connection fields of `engine`: property and caption.
fn fields_of(engine: DbEngine) -> &'static [(&'static str, &'static str)] {
    match engine {
        DbEngine::Sqlite => &[("DatabaseName", "&Database file:")],
        DbEngine::Postgres | DbEngine::MySql => &[
            ("HostName", "&Host:"),
            ("Port", "P&ort:"),
            ("DatabaseName", "&Database:"),
            ("UserName", "&User:"),
            ("Password", "Pass&word:"),
            ("PasswordEnv", "Password &variable:"),
            ("SslMode", "&TLS:"),
        ],
        DbEngine::Odbc => &[
            ("DataSourceName", "&Data source:"),
            ("ConnectionString", "Connection &string:"),
            ("UserName", "&User:"),
            ("Password", "Pass&word:"),
            ("PasswordEnv", "Password &variable:"),
        ],
    }
}

/// Every field any engine has, in one list (each engine shows its own).
const ALL_FIELDS: &[(&str, &str)] = &[
    ("HostName", "&Host:"),
    ("Port", "P&ort:"),
    ("DataSourceName", "&Data source:"),
    ("ConnectionString", "Connection &string:"),
    ("DatabaseName", "&Database:"),
    ("UserName", "&User:"),
    ("Password", "Pass&word:"),
    ("PasswordEnv", "Password &variable:"),
    ("SslMode", "&TLS:"),
];

impl WizardDialog {
    /// Builds the wizard (not shown), starting from `initial` when given.
    pub fn new(app: &mut App, initial: Option<&ConnectionSpec>) -> WizardDialog {
        let f = app.create_form::<Form>();
        let me = f.id();
        {
            let form = app.get_mut::<Form>(f).unwrap();
            form.form.set_caption("Connect to Database");
            form.form.ctl.set_size(W, H);
            form.form.set_position(Position::MainFormCenter);
            form.form.set_border_style(FormBorderStyle::Dialog);
        }
        let card = ccl::styles::adapt(Color::Rgb(255, 255, 255));
        let rail_back = ccl::styles::adapt(Color::Rgb(243, 245, 249));
        // The bottom bar, the rail, the header, the pages.
        let bottom = panel(app, me, me, Align::Bottom, BOTTOM, Some(rail_back));
        let rail_p = panel(app, me, me, Align::Left, RAIL, Some(rail_back));
        let body = panel(app, me, me, Align::Client, 0, Some(card));
        let header = panel(app, me, body, Align::Top, HEADER, Some(card));
        let title = label(app, me, header, "", 24, 10, 480);
        app.control_mut(title).unwrap().ctl_mut().set_height(28);
        app.control_mut(title).unwrap().ctl_mut().set_font(
            Font {
                size: 13,
                ..Font::default()
            }
            .with_style(FontStyle::Bold),
        );
        let subtitle = label(app, me, header, "", 24, 40, 510);
        app.control_mut(subtitle)
            .unwrap()
            .ctl_mut()
            .font_mut()
            .color = dim();
        let rule = panel(
            app,
            me,
            body,
            Align::Top,
            1,
            Some(ccl::styles::adapt(Color::Rgb(226, 230, 237))),
        );
        let _ = rule;
        let pages = [0; 3].map(|_| panel(app, me, body, Align::Client, 0, Some(card)));
        // The rail: the steps, numbered.
        let brand = label(app, me, rail_p, "New data module", 20, 18, 150);
        app.control_mut(brand).unwrap().ctl_mut().font_mut().color = dim();
        let mut rail = Vec::new();
        for (i, s) in STEPS.iter().enumerate() {
            let l = label(
                app,
                me,
                rail_p,
                &format!("{}   {s}", i + 1),
                20,
                52 + i as i32 * 34,
                150,
            );
            rail.push(l);
        }
        // Step 1: the engine.
        let p1 = pages[0];
        let mut radios = Vec::new();
        let intro = label(app, me, p1, "Where are the tables?", 24, 18, 460);
        let _ = intro;
        for (i, e) in DbEngine::ALL.into_iter().enumerate() {
            let r = app.create_control::<RadioButton>(Some(me), p1);
            let there = ccl::db::engine::available(e.engine());
            let note = if there {
                ""
            } else {
                "   (no engine: install the data package)"
            };
            app[r].set_caption(format!("{}{note}", e.caption()));
            app[r].ctl_mut().set_bounds(28, 50 + i as i32 * 34, 470, 22);
            app[r].ctl_mut().set_auto_size(false);
            app[r].set_checked(initial.map_or(e == DbEngine::Sqlite, |s| s.engine == e));
            if !there {
                app[r].ctl_mut().set_enabled(false);
            }
            radios.push((e, r.id()));
        }
        let hint1 = label(
            app,
            me,
            p1,
            "SQLite keeps a database in one file; the servers are reached by host and port; ODBC uses a data source of the system.",
            28,
            232,
            480,
        );
        if let Some(l) = app.get_mut::<Label>(hint1) {
            l.set_word_wrap(true);
            l.ctl_mut().set_height(40);
            l.ctl_mut().font_mut().color = dim();
        }
        // Step 2: the connection.
        let p2 = pages[1];
        let mut fields = Vec::new();
        for (i, (prop, caption)) in ALL_FIELDS.iter().enumerate() {
            let y = 18 + i as i32 * 32;
            let l = label(app, me, p2, caption, 24, y + 4, 140);
            let input = match *prop {
                "SslMode" => {
                    let c = app.create_control::<ComboBox>(Some(me), p2);
                    app[c].set_style(ComboBoxStyle::DropDownList);
                    app[c].items_mut().set_from_vec(vec![
                        "smDisable".into(),
                        "smPrefer".into(),
                        "smRequire".into(),
                        "smVerifyCa".into(),
                        "smVerifyFull".into(),
                    ]);
                    app[c].set_item_index(1);
                    app[c].ctl.set_bounds(168, y, 150, 24);
                    c.id()
                }
                "DataSourceName" | "DatabaseName" => {
                    let c = app.create_control::<ComboBox>(Some(me), p2);
                    app[c].set_style(ComboBoxStyle::DropDown);
                    app[c].ctl.set_bounds(168, y, 260, 24);
                    c.id()
                }
                _ => edit(app, me, p2, "", 168, y, 260),
            };
            if *prop == "Password"
                && let Some(e) = app.get_mut::<Edit>(input)
            {
                e.set_password_char(Some('\u{2022}'));
            }
            fields.push((*prop, l, input));
        }
        let browse = button(app, me, p2, "&Browse...", 436, 0, 84);
        let list_dbs = button(app, me, p2, "&List", 436, 0, 84);
        let test = button(app, me, p2, "&Test Connection", 168, 0, 140);
        let result = label(app, me, p2, "", 318, 0, 220);
        // Step 3: the tables.
        let p3 = pages[2];
        label(app, me, p3, "&Filter:", 24, 20, 50);
        let filter = super::filterbox::filter_box(app, me, p3, "type to filter");
        app[filter].ctl.set_bounds(76, 16, 220, 24);
        let filter = filter.id();
        let count = label(app, me, p3, "", 310, 20, 220);
        app.control_mut(count).unwrap().ctl_mut().font_mut().color = dim();
        let list = app.create_control::<CheckListBox>(Some(me), p3);
        app[list].ctl.set_bounds(24, 50, 340, 226);
        let list = list.id();
        use super::iconbar::{self, tool};
        let sel = iconbar::icon_bar(
            app,
            me,
            p3,
            "DbWiz",
            vec![
                tool(
                    "all",
                    "check-check",
                    "Select All",
                    "",
                    "tick every table shown",
                ),
                tool(
                    "none",
                    "list-x",
                    "Select None",
                    "",
                    "untick every table shown",
                ),
                tool(
                    "related",
                    "network",
                    "Select Related",
                    "",
                    "also tick the tables the ticked ones refer to or are referred to by",
                ),
            ],
        );
        sel.place(app, Rect::bounds(372, 48, sel.width, 30));
        let (all, none, related) = (
            sel.button(app, "all").unwrap(),
            sel.button(app, "none").unwrap(),
            sel.button(app, "related").unwrap(),
        );
        let opt_fields = check(
            app,
            me,
            p3,
            "Persistent fields with labels, formats and keys",
            24,
            288,
            480,
        );
        let opt_lookups = check(
            app,
            me,
            p3,
            "Lookup fields for foreign keys (a name column shown)",
            24,
            312,
            480,
        );
        let opt_links = check(
            app,
            me,
            p3,
            "Master-detail links for rows a table owns",
            24,
            336,
            480,
        );
        // The buttons.
        let cw = app.control(me).map_or(W, |c| c.client_width());
        let cancel_x = cw - 16 - 90;
        let finish_x = cancel_x - 90 - 14;
        let back = button(app, me, bottom, "< &Back", finish_x - 2 * 96, 12, 90);
        let next = button(app, me, bottom, "&Next >", finish_x - 96, 12, 90);
        let finish = button(app, me, bottom, "&Create", finish_x, 12, 90);
        let cancel = button(app, me, bottom, "Cancel", cancel_x, 12, 90);
        let _ = cancel;
        if let Some(b) = app.get_mut::<Button>(cancel) {
            b.modal_result = ModalResult::Cancel;
            b.cancel = true;
        }
        let model = Rc::new(RefCell::new(Model {
            engine: initial.map_or(DbEngine::Sqlite, |s| s.engine),
            ..Default::default()
        }));
        let d = WizardDialog {
            form: me,
            model,
            rail,
            title,
            subtitle,
            pages,
            radios,
            fields,
            browse,
            list_dbs,
            test,
            result,
            filter,
            list,
            count,
            opt_fields,
            opt_lookups,
            opt_links,
            back,
            next,
            finish,
        };
        if let Some(s) = initial {
            d.put_spec(app, s);
        } else {
            set_text(app, d.field("HostName"), "localhost");
        }
        d.hook(app, all, none, related);
        d.show_step(app);
        d
    }

    fn field(&self, prop: &str) -> ComponentId {
        self.fields
            .iter()
            .find(|(p, _, _)| *p == prop)
            .map(|f| f.2)
            .unwrap_or(self.form)
    }

    /// Sets a connection field (tests).
    pub fn set_field(&self, app: &mut App, prop: &str, text: &str) {
        set_text(app, self.field(prop), text);
    }

    fn put_spec(&self, app: &mut App, s: &ConnectionSpec) {
        for (prop, v) in [
            ("DatabaseName", s.database.clone()),
            ("HostName", s.host.clone()),
            (
                "Port",
                if s.port == 0 {
                    String::new()
                } else {
                    s.port.to_string()
                },
            ),
            ("UserName", s.user.clone()),
            ("Password", s.password.clone()),
            ("PasswordEnv", s.password_env.clone()),
            ("DataSourceName", s.dsn.clone()),
            ("ConnectionString", s.connection_string.clone()),
        ] {
            set_text(app, self.field(prop), &v);
        }
        if !s.ssl_mode.is_empty()
            && let Some(c) = app.get_mut::<ComboBox>(self.field("SslMode"))
        {
            let i = [
                "smDisable",
                "smPrefer",
                "smRequire",
                "smVerifyCa",
                "smVerifyFull",
            ]
            .iter()
            .position(|m| *m == s.ssl_mode)
            .unwrap_or(1);
            c.set_item_index(i as i32);
        }
    }

    /// The engine picked.
    pub fn engine(&self, app: &App) -> DbEngine {
        self.radios
            .iter()
            .find(|(_, r)| app.get::<RadioButton>(*r).is_some_and(RadioButton::checked))
            .map_or(DbEngine::Sqlite, |(e, _)| *e)
    }

    /// Picks `engine` (tests).
    pub fn set_engine(&self, app: &mut App, engine: DbEngine) {
        for (e, r) in &self.radios {
            if let Some(rb) = app.get_mut::<RadioButton>(*r) {
                rb.set_checked(*e == engine);
            }
        }
    }

    /// What the connection page says.
    pub fn spec(&self, app: &App) -> ConnectionSpec {
        let t = |p: &str| text_of(app, self.field(p));
        ConnectionSpec {
            engine: self.engine(app),
            database: t("DatabaseName"),
            host: t("HostName"),
            port: t("Port").trim().parse().unwrap_or(0),
            user: t("UserName"),
            password: t("Password"),
            password_env: t("PasswordEnv"),
            ssl_mode: t("SslMode"),
            dsn: t("DataSourceName"),
            connection_string: t("ConnectionString"),
        }
    }

    pub fn step(&self) -> usize {
        self.model.borrow().step
    }

    fn hook(&self, app: &mut App, all: ComponentId, none: ComponentId, related: ComponentId) {
        let me = self.form;
        let on =
            |app: &mut App, id: ComponentId, d: WizardDialog, f: fn(&WizardDialog, &mut App)| {
                if let Some(b) = app.control_mut(id) {
                    b.ctl_mut().on_click.set(move |app, sender, _| {
                        let d = d.clone();
                        app.defer_until_back(sender.base().id(), move |app| f(&d, app));
                    });
                }
            };
        on(app, self.back, self.clone(), |d, app| d.go_back(app));
        on(app, self.next, self.clone(), |d, app| {
            d.go_next(app);
        });
        on(app, self.finish, self.clone(), |d, app| {
            if d.finish_ok(app)
                && let Some(f) = app.get_mut::<Form>(d.form)
            {
                f.form.set_modal_result(ModalResult::Ok);
            }
        });
        on(app, self.test, self.clone(), |d, app| {
            d.test_connection(app)
        });
        on(app, self.list_dbs, self.clone(), |d, app| {
            d.list_databases(app)
        });
        on(app, self.browse, self.clone(), |d, app| {
            let filter = "SQLite databases (*.db;*.sqlite;*.sqlite3)|*.db;*.sqlite;*.sqlite3|All files (*.*)|*.*";
            let now = text_of(app, d.field("DatabaseName"));
            if let Some(file) = super::data_editors::pick_file(app, "Database file", filter, &now) {
                set_text(app, d.field("DatabaseName"), &file);
            }
        });
        on(app, all, self.clone(), |d, app| {
            d.tick_shown(app, Some(true))
        });
        on(app, none, self.clone(), |d, app| {
            d.tick_shown(app, Some(false))
        });
        on(app, related, self.clone(), |d, app| d.select_related(app));
        for (_, r) in &self.radios {
            let d = self.clone();
            app.get_mut::<RadioButton>(*r)
                .unwrap()
                .on_change
                .set(move |app, _, _| {
                    let e = d.engine(app);
                    if d.model.borrow().engine != e {
                        d.model.borrow_mut().engine = e;
                        d.model.borrow_mut().schema = None;
                    }
                });
        }
        let d = self.clone();
        app.get_mut::<ccl::searchbox::SearchBox>(self.filter)
            .unwrap()
            .on_change
            .set(move |app, _, _| d.fill_list(app));
        let d = self.clone();
        app.get_mut::<CheckListBox>(self.list)
            .unwrap()
            .on_click_check
            .set(move |app, _, a| {
                let k = a.index;
                let checked = app
                    .get::<CheckListBox>(d.list)
                    .is_some_and(|l| l.checked(k));
                let i = d.model.borrow().shown.get(k).copied();
                if let Some(i) = i {
                    d.model.borrow_mut().tables[i].2 = checked;
                }
                d.update_count(app);
            });
        let _ = me;
    }

    /// Shows the current step's page, the rail and the buttons.
    pub fn show_step(&self, app: &mut App) {
        let step = self.model.borrow().step;
        let engine = self.engine(app);
        for (i, p) in self.pages.iter().enumerate() {
            if let Some(c) = app.control_mut(*p) {
                c.ctl_mut().set_visible(i == step);
            }
        }
        for (i, l) in self.rail.iter().enumerate() {
            if let Some(c) = app.get_mut::<Label>(*l) {
                let mark = if i < step {
                    "\u{2713}".to_string()
                } else {
                    (i + 1).to_string()
                };
                c.set_caption(format!("{mark}   {}", STEPS[i]));
                let f = c.ctl_mut().font_mut();
                f.style = if i == step {
                    EnumSet::of(&[FontStyle::Bold])
                } else {
                    EnumSet::empty()
                };
                f.color = if i == step {
                    accent()
                } else if i < step {
                    ccl::styles::adapt(Color::Rgb(40, 48, 60))
                } else {
                    dim()
                };
            }
        }
        let (t, sub) = match step {
            0 => ("Choose the database".to_string(), "The data module gets a connection, a dataset and a data source per table.".to_string()),
            1 => (format!("Connect to the {}", match engine { DbEngine::Sqlite => "SQLite database", DbEngine::Postgres => "PostgreSQL server", DbEngine::MySql => "MySQL / MariaDB server", DbEngine::Odbc => "ODBC data source" }), if engine.is_file() { "A new file is created when it does not exist yet.".to_string() } else { "Test the connection, then go on to pick the tables.".to_string() }),
            _ => ("Pick the tables".to_string(), "Each one becomes a dataset with its fields; foreign keys become lookups and master-detail links.".to_string()),
        };
        if let Some(l) = app.get_mut::<Label>(self.title) {
            l.set_caption(t);
        }
        if let Some(l) = app.get_mut::<Label>(self.subtitle) {
            l.set_caption(sub);
        }
        // The connection page: this engine's fields, one under the other.
        if step == 1 {
            let wanted = fields_of(engine);
            let mut y = 18;
            for (prop, l, input) in &self.fields {
                let at = wanted.iter().find(|(p, _)| p == prop);
                for id in [*l, *input] {
                    if let Some(c) = app.control_mut(id) {
                        c.ctl_mut().set_visible(at.is_some());
                    }
                }
                if let Some((_, caption)) = at {
                    let caption = if *prop == "DatabaseName" && engine.is_file() {
                        "&Database file:"
                    } else {
                        caption
                    };
                    if let Some(lb) = app.get_mut::<Label>(*l) {
                        lb.set_caption(caption);
                        lb.ctl_mut().set_top(y + 4);
                    }
                    if let Some(c) = app.control_mut(*input) {
                        c.ctl_mut().set_top(y);
                        c.ctl_mut()
                            .set_width(if *prop == "DatabaseName" && engine.is_file() {
                                260
                            } else if *prop == "ConnectionString" {
                                340
                            } else if *prop == "Port" {
                                80
                            } else if *prop == "SslMode" {
                                150
                            } else {
                                260
                            });
                    }
                    if *prop == "DatabaseName" {
                        for (b, show) in [
                            (self.browse, engine.is_file()),
                            (self.list_dbs, engine.lists_databases()),
                        ] {
                            if let Some(c) = app.control_mut(b) {
                                c.ctl_mut().set_visible(show);
                                c.ctl_mut().set_top(y - 2);
                            }
                        }
                    }
                    y += 32;
                }
            }
            if !wanted.iter().any(|(p, _)| *p == "DatabaseName") {
                for b in [self.browse, self.list_dbs] {
                    if let Some(c) = app.control_mut(b) {
                        c.ctl_mut().set_visible(false);
                    }
                }
            }
            if engine == DbEngine::Odbc
                && let Some(c) = app.get_mut::<ComboBox>(self.field("DataSourceName"))
                && c.items().is_empty()
            {
                let dsns = ccl::db::engine::list("odbc", &[], "dsns").unwrap_or_default();
                c.items_mut().set_from_vec(dsns);
            }
            for id in [self.test, self.result] {
                if let Some(c) = app.control_mut(id) {
                    c.ctl_mut()
                        .set_top(y + 10 + if id == self.result { 5 } else { 0 });
                }
            }
        }
        for (b, on) in [
            (self.back, step > 0),
            (self.next, step < 2),
            (self.finish, step == 2),
        ] {
            if let Some(c) = app.control_mut(b) {
                c.ctl_mut().set_enabled(on);
            }
        }
        if let Some(b) = app.get_mut::<Button>(self.next) {
            b.default = step < 2;
        }
        if let Some(b) = app.get_mut::<Button>(self.finish) {
            b.default = step == 2;
        }
        app.sync();
    }

    pub fn go_back(&self, app: &mut App) {
        let s = self.model.borrow().step;
        if s > 0 {
            self.model.borrow_mut().step = s - 1;
            self.show_step(app);
        }
    }

    /// Next: from the connection page it reads the database's tables
    /// first (and stays, saying why, when it cannot).
    pub fn go_next(&self, app: &mut App) -> bool {
        let s = self.model.borrow().step;
        match s {
            0 => {
                let e = self.engine(app);
                self.model.borrow_mut().engine = e;
                self.model.borrow_mut().step = 1;
            }
            1 => {
                let spec = self.spec(app);
                if let Err(e) = check_spec(&spec) {
                    say(app, self.result, &e, Some(false));
                    return false;
                }
                say(app, self.result, "Reading the tables...", None);
                app.sync();
                match spec.schema(app) {
                    Ok(schema) => {
                        let keep: Vec<(String, bool)> = self
                            .model
                            .borrow()
                            .tables
                            .iter()
                            .map(|(n, _, c)| (n.clone(), *c))
                            .collect();
                        let tables = schema
                            .tables
                            .iter()
                            .map(|t| {
                                let n = t.qualified_name();
                                let caption = if t.kind == TableKind::View {
                                    format!("{n}   (view)")
                                } else {
                                    format!("{n}   ({} columns)", t.columns.len())
                                };
                                let ticked = keep.iter().find(|(k, _)| *k == n).is_none_or(|k| k.1);
                                (n, caption, ticked)
                            })
                            .collect();
                        let empty = schema.tables.is_empty();
                        {
                            let mut m = self.model.borrow_mut();
                            m.tables = tables;
                            m.schema = Some(schema);
                            m.step = 2;
                        }
                        say(
                            app,
                            self.result,
                            if empty {
                                "Connected; the database has no tables yet."
                            } else {
                                "Connected."
                            },
                            Some(true),
                        );
                        self.fill_list(app);
                    }
                    Err(e) => {
                        say(
                            app,
                            self.result,
                            &format!("Could not read the database: {e}"),
                            Some(false),
                        );
                        return false;
                    }
                }
            }
            _ => return false,
        }
        self.show_step(app);
        true
    }

    /// Test Connection.
    pub fn test_connection(&self, app: &mut App) {
        let spec = self.spec(app);
        if let Err(e) = check_spec(&spec) {
            say(app, self.result, &e, Some(false));
            return;
        }
        say(app, self.result, "Connecting...", None);
        app.sync();
        match spec.test(app) {
            Ok(()) => say(app, self.result, "\u{2713} Connected.", Some(true)),
            Err(e) => say(app, self.result, &format!("Failed: {e}"), Some(false)),
        }
    }

    fn list_databases(&self, app: &mut App) {
        let spec = self.spec(app);
        match spec.databases(app) {
            Ok(names) => {
                let now = spec.database.clone();
                if let Some(c) = app.get_mut::<ComboBox>(self.field("DatabaseName")) {
                    c.items_mut().set_from_vec(names.clone());
                    if let Some(i) = names.iter().position(|n| *n == now) {
                        c.set_item_index(i as i32);
                    }
                }
                say(
                    app,
                    self.result,
                    &format!("{} database(s) on the server.", names.len()),
                    Some(true),
                );
            }
            Err(e) => say(app, self.result, &format!("Failed: {e}"), Some(false)),
        }
    }

    /// The table list as the filter has it.
    pub fn fill_list(&self, app: &mut App) {
        let filter = text_of(app, self.filter).trim().to_lowercase();
        let (shown, items, checks): (Vec<usize>, Vec<String>, Vec<bool>) = {
            let m = self.model.borrow();
            let shown: Vec<usize> = (0..m.tables.len())
                .filter(|&i| filter.is_empty() || m.tables[i].0.to_lowercase().contains(&filter))
                .collect();
            let items = shown.iter().map(|&i| m.tables[i].1.clone()).collect();
            let checks = shown.iter().map(|&i| m.tables[i].2).collect();
            (shown, items, checks)
        };
        self.model.borrow_mut().shown = shown;
        if let Some(l) = app.get_mut::<CheckListBox>(self.list) {
            l.set_items(items);
            for (k, c) in checks.into_iter().enumerate() {
                l.set_checked(k, c);
            }
        }
        self.update_count(app);
    }

    fn update_count(&self, app: &mut App) {
        let (n, total) = {
            let m = self.model.borrow();
            (m.tables.iter().filter(|t| t.2).count(), m.tables.len())
        };
        say(app, self.count, &format!("{n} of {total} selected"), None);
        if let Some(c) = app.control_mut(self.finish) {
            c.ctl_mut()
                .set_enabled(self.model.borrow().step == 2 && n > 0);
        }
    }

    /// All / None of the tables shown.
    pub fn tick_shown(&self, app: &mut App, on: Option<bool>) {
        {
            let mut m = self.model.borrow_mut();
            let shown = m.shown.clone();
            for i in shown {
                m.tables[i].2 = on.unwrap_or(!m.tables[i].2);
            }
        }
        self.fill_list(app);
    }

    /// Ticks the tables related to the ticked ones.
    pub fn select_related(&self, app: &mut App) {
        {
            let mut m = self.model.borrow_mut();
            let Some(schema) = m.schema.clone() else {
                return;
            };
            let chosen: Vec<String> = m
                .tables
                .iter()
                .filter(|t| t.2)
                .map(|t| t.0.clone())
                .collect();
            let all = super::dbmodule::related_tables(&schema, &chosen);
            for t in m.tables.iter_mut() {
                if all.iter().any(|a| a.eq_ignore_ascii_case(&t.0)) {
                    t.2 = true;
                }
            }
        }
        self.fill_list(app);
    }

    /// Ticks exactly `names` (tests).
    pub fn tick_only(&self, app: &mut App, names: &[&str]) {
        {
            let mut m = self.model.borrow_mut();
            for t in m.tables.iter_mut() {
                t.2 = names.iter().any(|n| n.eq_ignore_ascii_case(&t.0));
            }
        }
        self.fill_list(app);
    }

    /// The tables as the list shows them: name and ticked (tests).
    pub fn tables(&self) -> Vec<(String, bool)> {
        self.model
            .borrow()
            .tables
            .iter()
            .map(|t| (t.0.clone(), t.2))
            .collect()
    }

    fn finish_ok(&self, app: &mut App) -> bool {
        let n = self.model.borrow().tables.iter().filter(|t| t.2).count();
        if n == 0 {
            say(app, self.count, "Tick at least one table.", Some(false));
        }
        n > 0 && self.model.borrow().schema.is_some()
    }

    /// What the wizard says now (`None` before the tables were read).
    pub fn result(&self, app: &App) -> Option<WizardResult> {
        let m = self.model.borrow();
        let schema = m.schema.clone()?;
        let checked = |id: ComponentId| app.get::<CheckBox>(id).is_none_or(|c| c.checked());
        let options = GenOptions {
            tables: m
                .tables
                .iter()
                .filter(|t| t.2)
                .map(|t| t.0.clone())
                .collect(),
            fields: checked(self.opt_fields),
            lookups: checked(self.opt_lookups),
            master_detail: checked(self.opt_links),
        };
        let excluded = m
            .tables
            .iter()
            .filter(|t| !t.2)
            .map(|t| t.0.clone())
            .collect();
        Some(WizardResult {
            spec: self.spec(app),
            schema,
            options,
            excluded,
        })
    }
}

/// Whether the connection page says enough to connect.
pub fn check_spec(s: &ConnectionSpec) -> Result<(), String> {
    match s.engine {
        DbEngine::Sqlite if s.database.trim().is_empty() => {
            Err("Enter the database file (or Browse... for one).".into())
        }
        DbEngine::Postgres | DbEngine::MySql if s.database.trim().is_empty() => {
            Err("Enter the database (List shows the server's).".into())
        }
        DbEngine::Odbc if s.dsn.trim().is_empty() && s.connection_string.trim().is_empty() => {
            Err("Pick a data source or enter a connection string.".into())
        }
        _ if !ccl::db::engine::available(s.engine.engine()) => Err(format!(
            "There is no {} engine: install the data package (Component > Packages).",
            s.engine.engine()
        )),
        _ => Ok(()),
    }
}

/// Shows the wizard modally: what it was finished with, or `None`.
pub fn run_wizard(app: &mut App, initial: Option<&ConnectionSpec>) -> Option<WizardResult> {
    let d = WizardDialog::new(app, initial);
    if initial.is_some() {
        // Straight to the connection (Refresh with another database...).
        d.go_next(app);
    }
    app.sync();
    let r = app.show_modal(d.form);
    let out = if r == ModalResult::Ok {
        d.result(app)
    } else {
        None
    };
    app.destroy(d.form);
    out
}
