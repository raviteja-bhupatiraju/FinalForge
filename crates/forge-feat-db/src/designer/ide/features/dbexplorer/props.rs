//! The Properties view of a table or view (DBeaver's object editor, F4): General, Columns,
//! Constraints, Indexes, Foreign Keys, References (the tables that point at it), Triggers,
//! Statistics and DDL.  The rows are built from the schema the explorer already read
//! ([`Properties::of`]), so they are tested without a window; the dialog reads the statistics
//! and a view's definition only when it opens.

use ccl::app::App;
use ccl::comctrls::{PageControl, TabSheet};
use ccl::db::schema::{Schema, TableInfo, TableKind};
use ccl::types::*;

use super::catalog::{self, Catalog};
use super::sqlgen::{self as sg, Kind};
use super::view;
use crate::designer::conndefs::ConnectionDef;
use crate::designer::dbmodule::DbEngine;
use crate::designer::ide::features::dbdesigner::ui;

type Rows = Vec<Vec<String>>;

/// What the views' tabs show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Properties {
    pub general: Rows,
    pub columns: Rows,
    pub constraints: Rows,
    pub indexes: Rows,
    pub foreign_keys: Rows,
    pub references: Rows,
    pub triggers: Rows,
}

fn yes(b: bool) -> String {
    if b { "yes".into() } else { String::new() }
}

impl Properties {
    pub fn of(schema: &Schema, t: &TableInfo, catalog: &Catalog) -> Properties {
        let qn = t.qualified_name();
        let mut p = Properties::default();
        let is_view = t.kind == TableKind::View;
        p.general = vec![
            vec!["Name".into(), t.name.clone()],
            vec![
                "Schema".into(),
                if t.schema.is_empty() {
                    "(default)".into()
                } else {
                    t.schema.clone()
                },
            ],
            vec![
                "Type".into(),
                if is_view {
                    "View".into()
                } else {
                    "Table".into()
                },
            ],
            vec!["Columns".into(), t.columns.len().to_string()],
            vec![
                "Primary key".into(),
                if t.primary_key.is_empty() {
                    "(none)".into()
                } else {
                    t.primary_key.join(", ")
                },
            ],
            vec!["Indexes".into(), t.indexes.len().to_string()],
            vec!["Foreign keys".into(), t.foreign_keys.len().to_string()],
        ];
        for (i, c) in t.columns.iter().enumerate() {
            p.columns.push(vec![
                (i + 1).to_string(),
                c.name.clone(),
                c.data_type.clone(),
                yes(!c.nullable),
                yes(t
                    .primary_key
                    .iter()
                    .any(|k| k.eq_ignore_ascii_case(&c.name))),
                yes(c.auto_increment),
                c.default.clone().unwrap_or_default(),
            ]);
        }
        if !t.primary_key.is_empty() {
            p.constraints.push(vec![
                "PRIMARY KEY".into(),
                "primary key".into(),
                t.primary_key.join(", "),
            ]);
        }
        for i in t.indexes.iter().filter(|i| i.unique && !i.primary) {
            p.constraints
                .push(vec![i.name.clone(), "unique".into(), i.columns.join(", ")]);
        }
        for fk in &t.foreign_keys {
            p.constraints.push(vec![
                fk.name.clone(),
                "foreign key".into(),
                format!(
                    "{} \u{2192} {}({})",
                    fk.columns.join(", "),
                    fk.ref_table,
                    fk.ref_columns.join(", ")
                ),
            ]);
        }
        for i in &t.indexes {
            p.indexes.push(vec![
                i.name.clone(),
                i.columns.join(", "),
                yes(i.unique),
                yes(i.primary),
            ]);
        }
        for fk in &t.foreign_keys {
            p.foreign_keys.push(vec![
                fk.name.clone(),
                fk.columns.join(", "),
                if fk.ref_schema.is_empty() {
                    fk.ref_table.clone()
                } else {
                    format!("{}.{}", fk.ref_schema, fk.ref_table)
                },
                fk.ref_columns.join(", "),
                fk.on_update.clone(),
                fk.on_delete.clone(),
            ]);
        }
        // Who points at this table.
        for r in schema.relationships().into_iter().filter(|r| {
            r.to_table.eq_ignore_ascii_case(&qn) || r.to_table.eq_ignore_ascii_case(&t.name)
        }) {
            p.references.push(vec![
                r.from_table.clone(),
                r.from_columns.join(", "),
                r.to_columns.join(", "),
                r.name.clone(),
            ]);
        }
        for (name, table) in catalog
            .triggers
            .iter()
            .filter(|(_, tb)| tb.eq_ignore_ascii_case(&t.name) || tb.eq_ignore_ascii_case(&qn))
        {
            p.triggers.push(vec![name.clone(), table.clone()]);
        }
        p
    }
}

/// The DDL tab's text: a table from its structure, a view from the database.
pub fn ddl_text(app: &mut App, def: &ConnectionDef, e: DbEngine, t: &TableInfo) -> String {
    if t.kind == TableKind::View {
        let sql = catalog::view_definition(app, def, &t.qualified_name());
        return if sql.trim().is_empty() {
            format!(
                "-- the database did not give the definition of {}\n",
                t.qualified_name()
            )
        } else {
            format!("{};\n", sql.trim_end_matches(';'))
        };
    }
    sg::generate(Kind::Ddl, e, t)
}

/// Shows the properties of `t` (a modal dialog; the statistics read now).
pub fn show(app: &mut App, def: &ConnectionDef, schema: &Schema, t: &TableInfo, catalog: &Catalog) {
    let e = def.engine_kind().unwrap_or(DbEngine::Sqlite);
    let p = Properties::of(schema, t, catalog);
    let (count, size) = catalog::statistics(app, def, &t.qualified_name());
    let ddl = ddl_text(app, def, e, t);
    let f = ui::form(
        app,
        &format!("{} - properties", t.qualified_name()),
        860,
        560,
    );
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    ui::dialog_buttons(app, f, bar, &[("Close", ModalResult::Cancel, 90)]);
    let pages = app.create_control::<PageControl>(Some(f), f);
    app[pages].ctl.set_align(Align::Client);
    let sheet = |app: &mut App, caption: &str| -> ccl::component::ComponentId {
        let s = app.create_control::<TabSheet>(Some(f), pages.id());
        app[s].set_caption(caption);
        s.id()
    };
    let mut general = p.general.clone();
    general.push(vec![
        "Rows".into(),
        count.map_or("(unknown)".to_string(), |n| n.to_string()),
    ]);
    if !size.is_empty() {
        general.push(vec!["Size on disk".into(), size]);
    }
    general.push(vec![
        "Connection".into(),
        format!("{} ({})", def.name, def.describe()),
    ]);
    let s = sheet(app, "General");
    view::fill_grid(app, f, s, &[("Property", 180), ("Value", 560)], &general);
    let s = sheet(app, "Columns");
    view::fill_grid(
        app,
        f,
        s,
        &[
            ("#", 36),
            ("Name", 180),
            ("Type", 160),
            ("Not null", 70),
            ("Key", 50),
            ("Auto", 50),
            ("Default", 200),
        ],
        &p.columns,
    );
    let s = sheet(app, "Constraints");
    view::fill_grid(
        app,
        f,
        s,
        &[("Name", 220), ("Kind", 110), ("Definition", 460)],
        &p.constraints,
    );
    let s = sheet(app, "Indexes");
    view::fill_grid(
        app,
        f,
        s,
        &[
            ("Name", 240),
            ("Columns", 300),
            ("Unique", 70),
            ("Primary", 70),
        ],
        &p.indexes,
    );
    let s = sheet(app, "Foreign Keys");
    view::fill_grid(
        app,
        f,
        s,
        &[
            ("Name", 180),
            ("Columns", 160),
            ("References", 160),
            ("Referenced columns", 160),
            ("On update", 90),
            ("On delete", 90),
        ],
        &p.foreign_keys,
    );
    let s = sheet(app, "References");
    view::fill_grid(
        app,
        f,
        s,
        &[
            ("Table that refers to it", 260),
            ("Its columns", 200),
            ("Our columns", 200),
            ("Key", 160),
        ],
        &p.references,
    );
    let s = sheet(app, "Triggers");
    view::fill_grid(app, f, s, &[("Trigger", 320), ("Table", 320)], &p.triggers);
    let s = sheet(app, "DDL");
    ui::memo(app, f, s, Align::Client, &ddl);
    app.show_modal(f);
    app.destroy(f);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::db::FieldKind;
    use ccl::db::schema::{ColumnInfo, ForeignKey, IndexInfo};

    fn col(name: &str, ty: &str, nullable: bool) -> ColumnInfo {
        ColumnInfo {
            name: name.into(),
            data_type: ty.into(),
            kind: FieldKind::Text,
            nullable,
            default: None,
            auto_increment: name == "id",
        }
    }

    #[test]
    fn the_tabs_list_keys_references_and_triggers() {
        let customers = TableInfo {
            name: "customers".into(),
            columns: vec![col("id", "integer", false), col("email", "text", true)],
            primary_key: vec!["id".into()],
            indexes: vec![IndexInfo {
                name: "ux_email".into(),
                columns: vec!["email".into()],
                unique: true,
                primary: false,
            }],
            ..Default::default()
        };
        let orders = TableInfo {
            name: "orders".into(),
            columns: vec![
                col("id", "integer", false),
                col("customer_id", "integer", false),
            ],
            primary_key: vec!["id".into()],
            foreign_keys: vec![ForeignKey {
                name: "fk_c".into(),
                columns: vec!["customer_id".into()],
                ref_table: "customers".into(),
                ref_columns: vec!["id".into()],
                on_delete: "CASCADE".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let schema = Schema {
            tables: vec![customers.clone(), orders.clone()],
        };
        let cat = Catalog {
            triggers: vec![("trg_audit".into(), "customers".into())],
            ..Default::default()
        };
        let p = Properties::of(&schema, &customers, &cat);
        assert_eq!(
            p.columns[0],
            ["1", "id", "integer", "yes", "yes", "yes", ""]
        );
        assert_eq!(p.columns[1][3], "", "email is nullable");
        assert!(
            p.constraints
                .iter()
                .any(|c| c[1] == "primary key" && c[2] == "id")
                && p.constraints
                    .iter()
                    .any(|c| c[0] == "ux_email" && c[1] == "unique"),
            "{:?}",
            p.constraints
        );
        assert_eq!(
            p.references,
            vec![vec![
                "orders".to_string(),
                "customer_id".into(),
                "id".into(),
                "fk_c".into()
            ]],
            "orders points at customers"
        );
        assert_eq!(
            p.triggers,
            vec![vec!["trg_audit".to_string(), "customers".into()]]
        );
        let q = Properties::of(&schema, &orders, &cat);
        assert_eq!(
            q.foreign_keys[0],
            ["fk_c", "customer_id", "customers", "id", "", "CASCADE"]
        );
        assert!(q.references.is_empty() && q.triggers.is_empty());
        assert_eq!(q.general[2], ["Type", "Table"]);
    }
}
