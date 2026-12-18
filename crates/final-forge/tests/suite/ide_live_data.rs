//! Live data at design time: a designed SQLite dataset with `Active =
//! True` opens in the designer and its DBGrid, data-aware edit, bindings,
//! template and list binding show the data; nothing is written back to
//! the database, the form is not marked modified and its `.rfm` gets only
//! `Active = True`; Live Data off gives the designed values back; open
//! errors are told on the status bar and in Messages (no dialog); a form
//! using a data module's data source (`ShopData.CustomersSource`) shows
//! its data too.

use ccl::db;
use ccl::prelude::*;
use ccl::stdctrls::{Edit, Label, ListBox};
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::DesignSurface;
use final_forge::designer::ide::{Ide, IdeCommand};

const SHOP: &str = "
CREATE TABLE customers (id integer PRIMARY KEY, name text NOT NULL, email text);
INSERT INTO customers (id, name, email) VALUES (1, 'Ada Lovelace', 'ada@example.com'), (2, 'Alan Turing', 'alan@example.com'), (3, 'Grace Hopper', NULL);
";

/// A folder with a fresh SQLite `shop.db`.
fn shop_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rs_livedata_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::headless();
    let c = app.create::<db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(dir.join("shop.db").display().to_string());
    app[c].execute(SHOP).unwrap();
    app.destroy(c);
    dir
}

fn quoted(p: &std::path::Path) -> String {
    p.display().to_string().replace('\'', "''")
}

/// The designed form: a grid, a data-aware edit, a two-way binding, a
/// template binding and a list binding on the customers table.
fn form_text(db: &std::path::Path, active: bool) -> String {
    format!(
        "object Form1: Form
  Left = 20
  Top = 30
  Width = 520
  Height = 380
  Caption = 'Customers'
  object NameEdit: Edit
    Left = 8
    Top = 8
    Width = 200
    Text = 'NameEdit'
    DataSource = CustomersSource
    DataField = 'name'
  end
  object EmailEdit: Edit
    Left = 8
    Top = 40
    Width = 200
    Text = 'EmailEdit'
  end
  object TitleLabel: Label
    Left = 8
    Top = 72
    Caption = 'TitleLabel'
  end
  object CustomerList: ListBox
    Left = 220
    Top = 8
    Width = 160
    Height = 90
  end
  object Grid: DBGrid
    Left = 8
    Top = 110
    Width = 480
    Height = 200
    DataSource = CustomersSource
  end
  object Conn: SQLiteConnection
    DatabaseName = '{}'
  end
  object CustomersTable: SQLiteTable
    Connection = Conn
    TableName = 'customers'{}
  end
  object CustomersSource: DataSource
    DataSet = CustomersTable
  end
  object EmailBinding: Binding
    Source = CustomersSource
    SourcePath = 'email'
    Target = EmailEdit
    TargetProperty = 'Text'
  end
  object TitleBinding: Binding
    Source = CustomersSource
    SourcePath = '{{name}} <{{email}}>'
    Target = TitleLabel
    TargetProperty = 'Caption'
  end
  object ListBinding1: ListBinding
    Source = CustomersSource
    Target = CustomerList
    DisplayPath = 'name'
  end
end
",
        quoted(db),
        if active { "\n    Active = True" } else { "" }
    )
}

/// A designed form on a host, as the IDE designs it.
fn designer(text: &str) -> (App, ComponentId, Handle<DesignSurface>) {
    let mut app = App::headless();
    let host = app.create_form::<Form>();
    app.control_mut(host).unwrap().ctl_mut().set_size(700, 560);
    let root = app.create::<Form>(None);
    app.embed_form(root.id(), host.id());
    let surface = app.create::<DesignSurface>(Some(host.id()));
    app.set_parent(surface.id(), Some(host.id()));
    DesignSurface::attach(&mut app, surface, root.id());
    app.show_form(host);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, text))
        .unwrap()
        .unwrap();
    (app, root.id(), surface)
}

fn find(app: &App, root: ComponentId, name: &str) -> ComponentId {
    app.find_component(root, name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.idle();
    }
}

fn edit_text(app: &App, root: ComponentId, name: &str) -> String {
    app.get::<Edit>(find(app, root, name))
        .unwrap()
        .text()
        .to_string()
}

fn list_items(app: &App, root: ComponentId) -> Vec<String> {
    let lb = app.get::<ListBox>(find(app, root, "CustomerList")).unwrap();
    (0..lb.items().count())
        .map(|i| lb.items().get(i).unwrap_or_default().to_string())
        .collect()
}

fn grid_cells(app: &App, root: ComponentId) -> Vec<String> {
    let g = app
        .get::<db::DBGrid>(find(app, root, "Grid"))
        .unwrap()
        .grid();
    (0..g.row_count())
        .flat_map(|r| (0..g.col_count()).map(move |c| (r, c)))
        .map(|(r, c)| g.cell(c, r).to_string())
        .collect()
}

fn snapshot(app: &mut App, s: Handle<DesignSurface>) -> String {
    app.with_taken_as::<DesignSurface, _>(s, |app, s| s.snapshot(app))
        .unwrap()
}

/// The customers as they are in the database file (read on its own).
fn customers_on_disk(db: &std::path::Path) -> Vec<String> {
    let mut app = App::headless();
    let c = app.create::<db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(db.display().to_string());
    let q = app.create::<db::sqlite::SQLiteQuery>(None);
    app.get_dyn_mut(q.id())
        .unwrap()
        .set_prop("Connection", ccl::reflect::Value::Ref(Some(c.id())))
        .unwrap();
    app.get_dyn_mut(q.id())
        .unwrap()
        .set_prop(
            "SQL",
            ccl::reflect::Value::List(vec!["SELECT name, email FROM customers ORDER BY id".into()]),
        )
        .unwrap();
    app.open_data_set(q).unwrap();
    let core = db::data_set(&app, q.id()).unwrap();
    let mut rows = Vec::new();
    let (n, e) = (
        core.field_index("name").unwrap(),
        core.field_index("email").unwrap(),
    );
    for r in core.records() {
        rows.push(format!(
            "{}|{}",
            r.values[n].display(),
            r.values[e].display()
        ));
    }
    rows
}

#[test]
fn an_active_dataset_shows_its_data_in_the_designer_without_writing_or_streaming_it() {
    let dir = shop_dir("show");
    let file = dir.join("shop.db");
    let bytes = std::fs::read(&file).unwrap();
    let on_disk = customers_on_disk(&file);
    let (mut app, root, s) = designer(&form_text(&file, false));
    ccl::livedata::set_enabled(&mut app, true);
    settle(&mut app);
    // Closed: the designed values.
    assert_eq!(edit_text(&app, root, "NameEdit"), "NameEdit");
    assert!(list_items(&app, root).is_empty());
    let before = snapshot(&mut app, s);
    let title_before = app
        .get::<Label>(find(&app, root, "TitleLabel"))
        .unwrap()
        .caption()
        .to_string();
    assert_eq!(
        (
            title_before.as_str(),
            edit_text(&app, root, "EmailEdit").as_str()
        ),
        ("TitleLabel", "EmailEdit"),
        "a binding target keeps its designed value when the form loads"
    );
    let table = find(&app, root, "CustomersTable");
    app.with_taken_as::<DesignSurface, _>(s, |app, s| s.set_property(app, table, "Active", "True"))
        .unwrap()
        .unwrap();
    settle(&mut app);
    assert!(
        db::data_set(&app, table).unwrap().active(),
        "{:?}",
        db::data_set(&app, table).unwrap().last_error
    );
    // The grid, the data-aware edit, the bindings, the template and the list show the data.
    let cells = grid_cells(&app, root);
    for want in [
        "Ada Lovelace",
        "Alan Turing",
        "Grace Hopper",
        "alan@example.com",
    ] {
        assert!(cells.iter().any(|c| c == want), "no {want} in {cells:?}");
    }
    assert_eq!(edit_text(&app, root, "NameEdit"), "Ada Lovelace");
    assert_eq!(edit_text(&app, root, "EmailEdit"), "ada@example.com");
    assert_eq!(
        app.get::<Label>(find(&app, root, "TitleLabel"))
            .unwrap()
            .caption(),
        "Ada Lovelace <ada@example.com>"
    );
    assert_eq!(
        list_items(&app, root),
        ["Ada Lovelace", "Alan Turing", "Grace Hopper"]
    );
    // The .rfm: only Active = True more, none of the data.
    let after = snapshot(&mut app, s);
    assert!(after.contains("Active = True"), "{after}");
    for shown in ["Ada", "ada@example.com", "Alan Turing"] {
        assert!(!after.contains(shown), "{shown} streamed:\n{after}");
    }
    let without_active: Vec<&str> = after
        .lines()
        .filter(|l| l.trim() != "Active = True")
        .collect();
    assert_eq!(without_active, before.lines().collect::<Vec<_>>());
    // Saved, then showing data (another record too) does not mark it modified.
    let rfm = dir.join("unit1.rfm");
    app.with_taken_as::<DesignSurface, _>(s, |app, s| s.save_to_file(app, rfm.to_str().unwrap()))
        .unwrap()
        .unwrap();
    db::apply(&mut app, table, db::DataOp::Next).unwrap();
    settle(&mut app);
    assert_eq!(edit_text(&app, root, "NameEdit"), "Alan Turing");
    assert_eq!(edit_text(&app, root, "EmailEdit"), "alan@example.com");
    assert!(!app.get::<DesignSurface>(s).unwrap().designer.modified);
    assert_eq!(
        snapshot(&mut app, s),
        std::fs::read_to_string(&rfm).unwrap()
    );
    // Edits in the designer are never written back: the two-way binding's
    // control changed by hand streams the new value, the record keeps its own.
    let email = find(&app, root, "EmailEdit");
    app.with_taken_as::<DesignSurface, _>(s, |app, s| {
        s.set_property(app, email, "Text", "changed@example.com")
    })
    .unwrap()
    .unwrap();
    settle(&mut app);
    assert_eq!(
        db::data_set(&app, table).unwrap().get("email").display(),
        "alan@example.com"
    );
    assert!(snapshot(&mut app, s).contains("Text = 'changed@example.com'"));
    assert_eq!(customers_on_disk(&file), on_disk);
    // Live Data off: the designed values, the dataset closed but still Active.
    ccl::livedata::set_enabled(&mut app, false);
    settle(&mut app);
    assert!(!db::data_set(&app, table).unwrap().active());
    assert_eq!(
        app.get_dyn(table).unwrap().get_prop("Active"),
        Some(ccl::reflect::Value::Bool(true))
    );
    assert_eq!(edit_text(&app, root, "NameEdit"), "NameEdit");
    assert_eq!(
        edit_text(&app, root, "EmailEdit"),
        "changed@example.com",
        "edited by hand: kept"
    );
    assert_eq!(
        app.get::<Label>(find(&app, root, "TitleLabel"))
            .unwrap()
            .caption(),
        title_before
    );
    assert!(list_items(&app, root).is_empty());
    assert!(!grid_cells(&app, root).iter().any(|c| c == "Ada Lovelace"));
    assert!(ccl::livedata::shadowed().is_empty());
    // And on again.
    ccl::livedata::set_enabled(&mut app, true);
    settle(&mut app);
    assert_eq!(edit_text(&app, root, "NameEdit"), "Ada Lovelace");
    assert_eq!(list_items(&app, root).len(), 3);
    assert_eq!(
        std::fs::read(&file).unwrap(),
        bytes,
        "the database file is untouched"
    );
}

#[test]
fn without_live_data_a_designed_form_keeps_its_streamed_values() {
    let dir = shop_dir("off");
    let (mut app, root, s) = designer(&form_text(&dir.join("shop.db"), true));
    ccl::livedata::set_enabled(&mut app, false);
    settle(&mut app);
    let table = find(&app, root, "CustomersTable");
    assert!(!db::data_set(&app, table).unwrap().active());
    assert_eq!(edit_text(&app, root, "NameEdit"), "NameEdit");
    assert!(snapshot(&mut app, s).contains("Active = True"));
    // A program opens it when the form loads (Delphi's Active = True).
    let mut run = App::headless();
    let r = ccl::rfm::load(&mut run, &form_text(&dir.join("shop.db"), true))
        .unwrap()
        .root
        .unwrap();
    run.show_form(r);
    settle(&mut run);
    assert_eq!(
        run.get::<Edit>(find(&run, r, "NameEdit")).unwrap().text(),
        "Ada Lovelace"
    );
}

fn ide_app() -> (App, Handle<Ide>) {
    final_forge::designer::ide::features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn messages(app: &App, ide: Handle<Ide>) -> Vec<String> {
    let lb = app[ide].messages.unwrap();
    let items = app[lb].items();
    (0..items.count())
        .map(|i| items.get(i).unwrap_or_default().to_string())
        .collect()
}

#[test]
fn open_errors_are_told_without_a_dialog_and_leave_the_dataset_closed() {
    let dir = shop_dir("errors");
    let text = form_text(&dir.join("shop.db"), false)
        .replace("TableName = 'customers'", "TableName = 'no_such_table'");
    let rfm = dir.join("unit1.rfm");
    std::fs::write(&rfm, &text).unwrap();
    let (mut app, ide) = ide_app();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.load(app, rfm.to_str().unwrap()))
            .unwrap()
    );
    assert!(app[ide].live_data(), "on by default");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "select CustomersTable"))
        .unwrap();
    let status = app
        .with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "set Active True"))
        .unwrap();
    assert!(
        status.contains("Could not open CustomersTable") && status.contains("no_such_table"),
        "{status}"
    );
    let root = app[ide].design_root.unwrap();
    let table = find(&app, root, "CustomersTable");
    assert!(!db::data_set(&app, table).unwrap().active());
    assert_eq!(
        app.get_dyn(table).unwrap().get_prop("Active"),
        Some(ccl::reflect::Value::Bool(false)),
        "left closed"
    );
    let m = messages(&app, ide);
    assert!(
        m.iter()
            .any(|l| l.starts_with("[live data] Could not open CustomersTable")),
        "{m:?}"
    );
    // Told once: idle cycles do not repeat it.
    settle(&mut app);
    assert_eq!(
        messages(&app, ide)
            .iter()
            .filter(|l| l.contains("CustomersTable"))
            .count(),
        1
    );
    // A form loaded with a dataset that does not open: told on idle.
    std::fs::write(
        &rfm,
        text.replace(
            "TableName = 'no_such_table'",
            "TableName = 'no_such_table'\n    Active = True",
        ),
    )
    .unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.load(app, rfm.to_str().unwrap()))
            .unwrap()
    );
    settle(&mut app);
    let m = messages(&app, ide);
    assert_eq!(
        m.iter()
            .filter(|l| l.contains("Could not open CustomersTable"))
            .count(),
        2,
        "{m:?}"
    );
}

#[test]
fn the_live_data_switch_turns_it_off_for_the_designer() {
    let dir = shop_dir("switch");
    let rfm = dir.join("unit1.rfm");
    std::fs::write(&rfm, form_text(&dir.join("shop.db"), true)).unwrap();
    let (mut app, ide) = ide_app();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.load(app, rfm.to_str().unwrap()))
            .unwrap()
    );
    settle(&mut app);
    let root = app[ide].design_root.unwrap();
    assert_eq!(edit_text(&app, root, "NameEdit"), "Ada Lovelace");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ToggleLiveData))
        .unwrap();
    assert!(!app[ide].live_data());
    assert!(
        app[ide].last_message.starts_with("Live data is off"),
        "{}",
        app[ide].last_message
    );
    settle(&mut app);
    assert_eq!(edit_text(&app, root, "NameEdit"), "NameEdit");
    assert!(
        !db::data_set(&app, find(&app, root, "CustomersTable"))
            .unwrap()
            .active()
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ToggleLiveData))
        .unwrap();
    settle(&mut app);
    assert_eq!(edit_text(&app, root, "NameEdit"), "Ada Lovelace");
    // Saving writes the designed form, not the data.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save))
        .unwrap();
    let saved = std::fs::read_to_string(&rfm).unwrap();
    assert!(
        saved.contains("Text = 'NameEdit'") && !saved.contains("Ada"),
        "{saved}"
    );
}

#[test]
fn a_form_using_a_data_modules_source_shows_its_data() {
    let dir = shop_dir("module");
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        src.join("shopdata.rfm"),
        format!(
            "object ShopData: DataModule
  object Conn: SQLiteConnection
    DatabaseName = '{}'
  end
  object CustomersTable: SQLiteTable
    Connection = Conn
    TableName = 'customers'
    Active = True
  end
  object CustomersSource: DataSource
    DataSet = CustomersTable
  end
end
",
            quoted(&dir.join("shop.db"))
        ),
    )
    .unwrap();
    let form = src.join("unit1.rfm");
    std::fs::write(
        &form,
        "object Form1: Form
  Width = 400
  Height = 200
  object NameEdit: Edit
    Left = 8
    Top = 8
    Text = 'NameEdit'
    DataSource = ShopData.CustomersSource
    DataField = 'name'
  end
end
",
    )
    .unwrap();
    let (mut app, ide) = ide_app();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.load(app, form.to_str().unwrap()))
            .unwrap()
    );
    assert!(
        !app[ide].last_message.contains("warning"),
        "{}",
        app[ide].last_message
    );
    settle(&mut app);
    let root = app[ide].design_root.unwrap();
    assert_eq!(edit_text(&app, root, "NameEdit"), "Ada Lovelace");
    assert_eq!(
        final_forge::designer::livedata::module_copies()
            .iter()
            .map(|m| m.0.as_str())
            .collect::<Vec<_>>(),
        ["ShopData"]
    );
    // The reference streams as it was, without the data.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Save))
        .unwrap();
    let saved = std::fs::read_to_string(&form).unwrap();
    assert!(
        saved.contains("DataSource = ShopData.CustomersSource")
            && saved.contains("Text = 'NameEdit'")
            && !saved.contains("Ada"),
        "{saved}"
    );
    // Designing the module itself drops the copy (no two ShopData).
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i
            .load(app, src.join("shopdata.rfm").to_str().unwrap()))
            .unwrap()
    );
    assert!(final_forge::designer::livedata::module_copies().is_empty());
}

#[test]
fn references_to_other_forms_are_found_in_the_text() {
    let t = "object Form1: Form\n  object E: Edit\n    DataSource = ShopData.CustomersSource\n    Font.Name = 'Segoe UI'\n    Hint = 'a.b'\n  end\n  object L: Label\n    FocusControl = E\n  end\nend\n";
    assert_eq!(
        final_forge::designer::livedata::referenced_forms(t),
        ["ShopData"]
    );
}

/// Pictures for the guide: the designed customers form showing live data,
/// at 192 DPI, light and dark, drawn off-screen with GDI (no window
/// opens): `CCL_SHOTS=<dir> cargo test -p final-forge --test suite
/// live_data_shots -- --ignored`.
#[cfg(windows)]
mod shots {
    use super::*;
    use ccl::graphics::{Canvas, Image};
    use ccl::widgetset::NoGui;
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;

    fn render(lw: i32, lh: i32, dpi: i32, paint: impl FnOnce(&mut dyn Canvas)) -> Image {
        let metrics = GdiMetrics::with_dpi(dpi);
        let (w, h) = (metrics.dev(lw), metrics.dev(lh));
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            let info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let old = SelectObject(dc, bmp);
            {
                let mut c = GdiCanvas::new(dc, &metrics);
                paint(&mut c);
            }
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let mut img = Image::new(w, h);
            for (i, p) in px.iter().enumerate() {
                img.pixels[i] = 0xFF00_0000 | (p & 0x00FF_FFFF);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            img
        }
    }

    fn paint_control(app: &App, id: ComponentId, c: &mut dyn Canvas, at: Point) {
        let Some(ctl) = app.control(id) else { return };
        let Some(info) = app.paint_info(id) else {
            return;
        };
        let b = Rect::bounds(at.x, at.y, ctl.ctl().width(), ctl.ctl().height());
        let o = c.set_origin(Point::default());
        let clip = c.set_clip(Some(b));
        c.set_origin(at);
        c.fill_rect(Rect::new(0, 0, b.width(), b.height()), info.color);
        ctl.paint_with_app(app, c, &info);
        let co = ctl.client_origin();
        for ch in ctl.ctl().children().to_vec() {
            if let Some(cc) = app.control(ch)
                && cc.ctl().visible()
            {
                let cb = cc.ctl().bounds();
                c.set_origin(Point::default());
                paint_control(
                    app,
                    ch,
                    c,
                    Point::new(at.x + co.x + cb.left, at.y + co.y + cb.top),
                );
            }
        }
        c.set_origin(Point::default());
        c.set_clip(clip);
        c.set_origin(o);
    }

    const FORM: &str = "object Form1: Form
  Width = 560
  Height = 330
  Caption = 'Customers'
  object NameLabel: Label
    Left = 16
    Top = 19
    Caption = 'Name'
  end
  object NameEdit: Edit
    Left = 72
    Top = 16
    Width = 200
    Text = 'NameEdit'
    DataSource = CustomersSource
    DataField = 'name'
  end
  object EmailLabel: Label
    Left = 16
    Top = 51
    Caption = 'Email'
  end
  object EmailEdit: Edit
    Left = 72
    Top = 48
    Width = 200
    Text = 'EmailEdit'
  end
  object CustomerList: ListBox
    Left = 296
    Top = 16
    Width = 160
    Height = 60
  end
  object Grid: DBGrid
    Left = 16
    Top = 92
    Width = 440
    Height = 120
    DataSource = CustomersSource
  end
  object Conn: SQLiteConnection
    DesignInfo = 15466536
    DatabaseName = '{DB}'
  end
  object CustomersTable: SQLiteTable
    DesignInfo = 15466666
    Connection = Conn
    TableName = 'customers'
    Active = True
  end
  object CustomersSource: DataSource
    DesignInfo = 15466816
    DataSet = CustomersTable
  end
  object EmailBinding: Binding
    Source = CustomersSource
    SourcePath = 'email'
    Target = EmailEdit
    TargetProperty = 'Text'
  end
  object ListBinding1: ListBinding
    Source = CustomersSource
    Target = CustomerList
    DisplayPath = 'name'
  end
end
";

    #[test]
    #[ignore = "tool: writes live data pictures into $CCL_SHOTS"]
    fn live_data_shots() {
        let Ok(out) = std::env::var("CCL_SHOTS") else {
            return;
        };
        std::fs::create_dir_all(&out).unwrap();
        ccl::visuals::set_motion_override(Some(false));
        let dir = shop_dir("shots");
        let text = FORM.replace("{DB}", &quoted(&dir.join("shop.db")));
        for theme in ["light", "dark"] {
            let mut app = App::new(Box::new(NoGui::pixel()));
            ccl::styles::bundled::register_all();
            ccl::visuals::set_high_contrast_override(Some(false));
            assert!(if theme == "dark" {
                app.set_style("Windows11 Dark")
            } else {
                app.set_style("Windows11 Light") || app.set_style("Native")
            });
            let host = app.create_form::<Form>();
            app.control_mut(host).unwrap().ctl_mut().set_size(700, 500);
            let root = app.create::<Form>(None);
            app.embed_form(root.id(), host.id());
            let surface = app.create::<DesignSurface>(Some(host.id()));
            app.set_parent(surface.id(), Some(host.id()));
            DesignSurface::attach(&mut app, surface, root.id());
            app.show_form(host);
            app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, &text))
                .unwrap()
                .unwrap();
            for _ in 0..4 {
                app.idle();
            }
            let r = root.id();
            assert_eq!(
                app.get::<Edit>(find(&app, r, "NameEdit")).unwrap().text(),
                "Ada Lovelace"
            );
            let b = app.control(r).unwrap().ctl().bounds();
            let img = render(b.width(), b.height(), 192, |c| {
                paint_control(&app, r, c, Point::new(0, 0))
            });
            std::fs::write(format!("{out}/live-data-{theme}.png"), img.save_png()).unwrap();
        }
        // The tool button's glyph, large, to check it.
        let g = ccl::glyphs::command_glyph("live_data").unwrap();
        std::fs::write(
            format!("{out}/live-data-glyph.png"),
            ccl::widgetsets::win32::canvas::upscale(&g, 8).save_png(),
        )
        .unwrap();
    }
}
