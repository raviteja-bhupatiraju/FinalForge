//! The dialogs of the model tools: choose what to reverse engineer, choose a connection, write a
//! migration as versioned files.

use std::path::PathBuf;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::stdctrls::{CheckBox, ComboBox, Edit};
use ccl::types::*;

use super::file::ModelFilter;
use crate::designer::ide::features::dbdesigner::{DbDesignerFeature, diagram, ui};
use crate::designer::ide::features::with_feature;
use crate::sqltools::dialect::Dialect;
use crate::sqltools::migrate::{self, Naming};
use crate::sqltools::schemadiff::Migration;

fn ok_cancel(app: &mut App, form: ComponentId, parent: ComponentId, y: i32, ok: &str) {
    let w = app.control(form).map_or(420, |c| c.ctl().width());
    for (caption, result, x) in [
        (ok, ModalResult::Ok, w - 220),
        ("Cancel", ModalResult::Cancel, w - 120),
    ] {
        let b = ui::button(app, form, parent, caption, x, y, 90);
        if let Some(btn) = app.get_mut::<ccl::stdctrls::Button>(b) {
            btn.modal_result = result;
            btn.default = result == ModalResult::Ok;
            btn.cancel = result == ModalResult::Cancel;
        }
    }
}

fn text_of(app: &App, id: ComponentId) -> String {
    app.get::<Edit>(id)
        .map(|e| e.text().trim().to_string())
        .unwrap_or_default()
}

/// Asks for one of `items`; `None`: canceled.
pub fn pick_one(app: &mut App, title: &str, prompt: &str, items: &[String]) -> Option<String> {
    let f = ui::form(app, title, 460, 170);
    let top = ui::panel(app, f, f, Align::Client, 0);
    ui::label(app, f, top, prompt, 14, 14, 420);
    let list: Vec<&str> = items.iter().map(String::as_str).collect();
    let c = ui::combo(
        app,
        f,
        top,
        &list,
        items.first().map_or("", String::as_str),
        14,
        40,
        420,
        true,
    );
    ok_cancel(app, f, top, 90, "&OK");
    app.sync();
    let r = app.show_modal(f);
    let v = app
        .get::<ComboBox>(c)
        .map(|c| c.text().to_string())
        .unwrap_or_default();
    app.destroy(f);
    (r == ModalResult::Ok && !v.is_empty()).then_some(v)
}

/// The folder migration files go to by default, remembered for the session.
fn default_folder() -> String {
    std::env::current_dir()
        .map(|d| d.join("migrations"))
        .unwrap_or_else(|_| PathBuf::from("migrations"))
        .display()
        .to_string()
}

/// Writes `m` as versioned migration files: the user chooses the description, the layout and the
/// folder, and reads the warnings first.
pub fn export_migration(app: &mut App, d: Dialect, description: &str, m: &Migration) {
    let f = ui::form(app, "Write Migration Files", 700, 520);
    let top = ui::panel(app, f, f, Align::Top, 128);
    ui::label(app, f, top, "&Description:", 14, 14, 110);
    let desc = ui::edit(app, f, top, description, 130, 10, 540);
    ui::label(app, f, top, "&Files as:", 14, 46, 110);
    let labels: Vec<&str> = Naming::ALL.iter().map(|n| n.label()).collect();
    let naming = ui::combo(
        app,
        f,
        top,
        &labels,
        Naming::Timestamp.label(),
        130,
        42,
        260,
        true,
    );
    ui::label(app, f, top, "&Author:", 410, 46, 60);
    let author = ui::edit(app, f, top, "", 470, 42, 200);
    ui::label(app, f, top, "&Folder:", 14, 82, 110);
    let folder = ui::edit(app, f, top, &default_folder(), 130, 78, 480);
    let browse = ui::button(app, f, top, "...", 620, 77, 50);
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    let version = migrate::now_timestamp();
    let mut text = format!(
        "Version {version}, {} statement(s) up, {} down.\n",
        m.up.statements.len(),
        m.down.statements.len()
    );
    let warns = migrate::warnings(d, m);
    if warns.is_empty() {
        text.push_str("No warnings.");
    } else {
        text.push_str(&warns.join("\n"));
    }
    if migrate::destructive(m) {
        text.push_str(
            "\n\nThis migration loses data. Take a backup before it runs anywhere that matters.",
        );
    }
    let memo = ui::memo(app, f, f, Align::Client, &text);
    if let Some(c) = app.control_mut(memo) {
        c.ctl_mut().set_color(Color::Rgb(255, 248, 225));
        c.ctl_mut().parent_color = false;
    }
    let ids = ui::dialog_buttons(
        app,
        f,
        bar,
        &[
            ("&Write Files", ModalResult::None, 110),
            ("Close", ModalResult::Cancel, 90),
        ],
    );
    let (fld, form) = (folder, f);
    ui::on_click(app, browse, move |app| {
        let mut dir = text_of(app, fld);
        if ccl::dialogs::select_directory(app, "Migration Folder", "", &mut dir)
            && let Some(e) = app.get_mut::<Edit>(fld)
        {
            e.set_text(&dir);
        }
    });
    let m = m.clone();
    ui::on_click(app, ids[0], move |app| {
        let desc = text_of(app, desc);
        let dir = text_of(app, fld);
        let author = text_of(app, author);
        let n = app
            .get::<ComboBox>(naming)
            .map(|c| Naming::from_label(c.text()))
            .unwrap_or(Naming::Timestamp);
        if desc.is_empty() || dir.is_empty() {
            app.show_message("Give the migration a description and a folder.");
            return;
        }
        let files = migrate::files(d, n, &version, &desc, &author, &m);
        match migrate::write(std::path::Path::new(&dir), &files) {
            Ok(paths) => {
                let list = paths
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                app.show_message(&format!("Written:\n{list}"));
                if let Some(frm) = app.get_mut::<ccl::forms::Form>(form) {
                    frm.form.set_modal_result(ModalResult::Ok);
                }
            }
            Err(e) => app.show_message(&e),
        }
    });
    app.sync();
    app.show_modal(f);
    app.destroy(f);
}

/// What the Reverse Engineer dialog collected.
pub struct ReverseChoice {
    pub connection: String,
    pub filter: ModelFilter,
}

/// Asks which connection to reverse engineer and what to leave out; `None`: canceled.
pub fn ask_reverse(
    app: &mut App,
    names: &[String],
    current: Option<&str>,
) -> Option<ReverseChoice> {
    let f = ui::form(app, "Reverse Engineer into an ER Model", 600, 380);
    let top = ui::panel(app, f, f, Align::Client, 0);
    ui::label(app, f, top, "&Connection:", 14, 18, 130);
    let list: Vec<&str> = names.iter().map(String::as_str).collect();
    let first = current
        .filter(|c| names.iter().any(|n| n == c))
        .or(names.first().map(String::as_str))
        .unwrap_or("");
    let conn = ui::combo(app, f, top, &list, first, 160, 14, 410, true);
    ui::label(app, f, top, "&Schemas:", 14, 56, 130);
    let schemas = ui::edit(app, f, top, "", 160, 52, 410);
    ui::label(
        app,
        f,
        top,
        "Patterns: public, sales_*   (!tmp* leaves out); empty: all",
        160,
        78,
        410,
    );
    ui::label(app, f, top, "&Table names:", 14, 108, 130);
    let names_e = ui::edit(app, f, top, "", 160, 104, 410);
    ui::label(
        app,
        f,
        top,
        "Patterns: order*, !*_bak   (? one character, * any run)",
        160,
        130,
        410,
    );
    ui::label(app, f, top, "Only around &table:", 14, 160, 140);
    let focus = ui::edit(app, f, top, "", 160, 156, 250);
    ui::label(app, f, top, "up to", 420, 160, 40);
    let depth = ui::edit(app, f, top, "2", 464, 156, 40);
    ui::label(app, f, top, "links", 510, 160, 60);
    let views = ui::check(app, f, top, "Include &views", 160, 196, 300);
    if let Some(c) = app.get_mut::<CheckBox>(views) {
        c.set_checked(true);
    }
    ui::label(
        app,
        f,
        top,
        "The tables are drawn in clusters of foreign-key-linked tables;\nthe model can be saved from the diagram (Save Model).",
        14,
        236,
        560,
    );
    ok_cancel(app, f, top, 300, "&Reverse");
    app.sync();
    let r = app.show_modal(f);
    let choice = ReverseChoice {
        connection: app
            .get::<ComboBox>(conn)
            .map(|c| c.text().to_string())
            .unwrap_or_default(),
        filter: ModelFilter {
            schemas: text_of(app, schemas),
            names: text_of(app, names_e),
            views: app.get::<CheckBox>(views).is_some_and(|c| c.checked()),
            focus: text_of(app, focus),
            depth: text_of(app, depth).parse().unwrap_or(2),
        },
    };
    app.destroy(f);
    (r == ModalResult::Ok && !choice.connection.is_empty()).then_some(choice)
}

/// Reverse engineers a connection of the Database Explorer: asks, reads the live database, and
/// shows the clustered ER diagram.
pub fn reverse(app: &mut App, ide: ComponentId, names: &[String], current: Option<&str>) {
    if names.is_empty() {
        app.show_message("There are no connections in the Database Explorer: add one first.");
        return;
    }
    let Some(choice) = ask_reverse(app, names, current) else {
        return;
    };
    let name = choice.connection.clone();
    let read = with_feature::<DbDesignerFeature, _>(app, ide, |f, ide, app| {
        ide.set_status(app, format!("Reading {name}..."));
        f.reload(ide, app, &name);
        f.target(ide, app, &name)
    })
    .unwrap_or_else(|| Err("The IDE is busy.".into()));
    let target = match read {
        Ok(t) => t,
        Err(e) => {
            app.show_message(&format!("{name}: {e}"));
            return;
        }
    };
    match diagram::Subject::filtered(&target, &choice.filter) {
        Ok((subject, filtered)) => {
            with_feature::<DbDesignerFeature, _>(app, ide, |_, ide, app| {
                ide.set_status(app, format!("{name}: {}.", filtered.summary()))
            });
            diagram::run_subject(app, ide, subject);
        }
        Err(e) => app.show_message(&e),
    }
}
