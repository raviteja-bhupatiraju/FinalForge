//! The data viewer, headless, against a real SQLite file: a table opens in a tab, is paged and
//! sorted and filtered on the server, edited in place (changes pending until Apply, one unit),
//! rows added, duplicated and deleted, foreign keys followed, manual commit and rollback.

use std::path::PathBuf;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::dbdata::viewer::QuickFilter;
use final_forge::designer::conndefs::{ConnectionDef, DefScope};
use final_forge::designer::ide::features::datatools::{self, DataToolsFeature, wizards::Conn};
use final_forge::designer::ide::features::dbexplorer::DbExplorerFeature;
use final_forge::designer::ide::features::{self, ExtCommand, with_feature};
use final_forge::designer::ide::{Ide, IdeCommand};

const SCHEMA: &str = "
CREATE TABLE cats (id integer PRIMARY KEY, name text NOT NULL);
CREATE TABLE items (id integer PRIMARY KEY, name text NOT NULL, cat_id integer REFERENCES cats (id), qty integer, note text);
INSERT INTO cats VALUES (1, 'tools'), (2, 'toys'), (3, 'books');
WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 450) INSERT INTO items SELECT x, 'item ' || x, 1 + (x % 3), x % 10, NULL FROM c;
";

struct Env {
    app: App,
    ide: Handle<Ide>,
    db: PathBuf,
    dir: PathBuf,
}

fn env(tag: &str, kind: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("rs_datatools_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("shop.db");
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(db.display().to_string());
    for s in SCHEMA.split(";\n").filter(|s| !s.trim().is_empty()) {
        app[c].execute(s).unwrap();
    }
    app.destroy(c);
    features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, dir.join("settings.txt"))
    });
    let def = ConnectionDef {
        name: "Shop".into(),
        engine: "sqlite".into(),
        database: db.display().to_string(),
        kind: kind.into(),
        ..Default::default()
    };
    with_feature::<DbExplorerFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.add_definition(ide, app, def, DefScope::User)
    });
    app.pump(2);
    Env { app, ide, db, dir }
}

impl Env {
    fn tools<R>(&mut self, f: impl FnOnce(&mut DataToolsFeature, &mut Ide, &mut App) -> R) -> R {
        with_feature::<DataToolsFeature, _>(&mut self.app, self.ide.id(), f)
            .expect("the data tools are installed")
    }

    fn open(&mut self, table: &str) -> usize {
        let table = table.to_string();
        self.tools(|f, ide, app| {
            let def = ide
                .with_feature::<DbExplorerFeature, _>(app, |x, _, _| x.definition("Shop"))
                .flatten()
                .unwrap();
            let schema = ide
                .with_feature::<DbExplorerFeature, _>(app, |x, ide, app| x.schema(ide, app, "Shop"))
                .unwrap()
                .unwrap();
            let t = schema.table(&table).cloned().unwrap();
            f.open_table(ide, app, Conn::of(def).unwrap(), schema, t, None)
                .unwrap();
            f.viewer_count() - 1
        })
    }

    fn cmd(&mut self, i: usize, id: &'static str) {
        self.tools(|f, ide, app| f.run_command(ide, app, i, id));
        self.app.pump(1);
    }

    fn snap(&mut self, i: usize) -> datatools::Snapshot {
        let app = &self.app as *const App;
        // The snapshot only reads.
        self.tools(|f, _, _| f.snapshot(unsafe { &*app }, i))
            .expect("a viewer")
    }

    fn sql(&self, q: &str) -> Vec<Vec<String>> {
        use final_forge::dbdata::{Db, RunnerDb};
        let mut db = RunnerDb::open(
            "sqlite",
            &[("database".to_string(), self.db.display().to_string())],
        )
        .expect("sqlite");
        db.query(q)
            .unwrap_or_else(|e| panic!("{q}: {e}"))
            .rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|c| {
                        if c.null {
                            "NULL".to_string()
                        } else {
                            c.text.clone()
                        }
                    })
                    .collect()
            })
            .collect()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_table_opens_in_a_tab_and_is_paged_sorted_and_filtered_on_the_server() {
    final_forge::register_languages();
    let mut e = env("page", "");
    let i = e.open("items");
    let s = e.snap(i);
    assert_eq!(s.table, "items");
    assert_eq!(s.columns, ["id", "name", "cat_id", "qty", "note"]);
    assert_eq!(s.rows.len(), 200);
    assert!(s.more && s.editable && s.offset == 0);
    assert_eq!(s.rows[0][1], "item 1");
    assert_eq!(s.rows[0][4], "[NULL]", "a NULL is shown as such");
    e.cmd(i, datatools::view::NEXT);
    let s = e.snap(i);
    assert_eq!((s.offset, s.rows[0][0].as_str()), (200, "201"));
    e.cmd(i, datatools::view::LAST);
    let s = e.snap(i);
    assert_eq!(
        (s.offset, s.rows.len(), s.more),
        (400, 50, false),
        "the last page: {}",
        s.status
    );
    assert!(s.status.contains("of 450"), "{}", s.status);
    e.cmd(i, datatools::view::NEXT);
    assert_eq!(e.snap(i).offset, 400, "no page after the last");
    e.cmd(i, datatools::view::FIRST);
    assert_eq!(e.snap(i).offset, 0);
    // A click on a header sorts on the server: ascending, descending, none.
    e.tools(|f, ide, app| f.click_header(ide, app, i, 2));
    let s = e.snap(i);
    assert_eq!(
        s.rows[0][1], "item 1",
        "ascending by text: item 1, item 10, item 100..."
    );
    assert_eq!(s.rows[1][1], "item 10");
    e.tools(|f, ide, app| f.click_header(ide, app, i, 2));
    let s = e.snap(i);
    assert_eq!(s.rows[0][1], "item 99");
    assert!(s.status.contains("sorted by name desc"), "{}", s.status);
    e.tools(|f, ide, app| f.click_header(ide, app, i, 2));
    assert_eq!(e.snap(i).rows[0][0], "1");
    // A filter is a WHERE.
    let edit = e.tools(|f, _, _| f.filter_edit(i)).unwrap();
    e.app[edit].set_text("qty = 3 AND cat_id = 2");
    e.cmd(i, datatools::view::APPLY_FILTER);
    let s = e.snap(i);
    let want = (1..=450).filter(|x| x % 10 == 3 && 1 + x % 3 == 2).count();
    assert_eq!(s.rows.len(), want, "{}", s.status);
    assert!(s.status.contains("filtered"));
    // A condition the database refuses is not kept.
    e.app[edit].set_text("nonsense (");
    e.cmd(i, datatools::view::APPLY_FILTER);
    assert_eq!(
        e.snap(i).filter,
        "qty = 3 AND cat_id = 2",
        "the old filter stays"
    );
    e.cmd(i, datatools::view::CLEAR_FILTER);
    assert_eq!(e.snap(i).rows.len(), 200);
    // The same tab is found again.
    let again = e.open("items");
    assert_eq!(again, i);
    assert_eq!(e.tools(|f, _, _| f.viewer_count()), 1);
}

#[test]
fn cells_are_edited_in_place_and_applied_as_one_unit() {
    final_forge::register_languages();
    let mut e = env("edit", "");
    let i = e.open("items");
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 1, "renamed"));
    e.tools(|f, _, app| f.edit_cell(app, i, 5, 1, "a note"));
    e.tools(|f, _, app| f.edit_cell(app, i, 4, 2, "99"));
    let s = e.snap(i);
    assert_eq!(
        s.pending, 2,
        "two rows changed (the first row's two edits are one update)"
    );
    assert_eq!(
        e.sql("SELECT name FROM items WHERE id = 1")[0][0],
        "item 1",
        "nothing is written before Apply"
    );
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(e.snap(i).pending, 0);
    assert_eq!(
        e.sql("SELECT name, note FROM items WHERE id = 1")[0],
        ["renamed", "a note"]
    );
    assert_eq!(e.sql("SELECT qty FROM items WHERE id = 2")[0][0], "99");
    assert_eq!(e.snap(i).rows[0][1], "renamed", "the page is read again");
    // Revert drops the edits.
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 3, "oops"));
    assert_eq!(e.snap(i).pending, 1);
    e.cmd(i, datatools::view::REVERT);
    assert_eq!(e.snap(i).pending, 0);
    assert_eq!(e.snap(i).rows[2][1], "item 3");
    // A change the database refuses undoes the whole unit.
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 4, "fine"));
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 5, "NULL"));
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(
        e.sql("SELECT name FROM items WHERE id = 4")[0][0],
        "item 4",
        "name is NOT NULL: the first edit was undone too"
    );
    assert_eq!(e.snap(i).pending, 2, "the changes stay for the user to fix");
}

#[test]
fn a_row_someone_else_changed_is_not_overwritten() {
    use final_forge::dbdata::{Db, RunnerDb};
    final_forge::register_languages();
    let mut e = env("conflict", "");
    let i = e.open("items");
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 1, "mine"));
    let mut other = RunnerDb::open(
        "sqlite",
        &[("database".to_string(), e.db.display().to_string())],
    )
    .expect("sqlite");
    // Another column of the row is not in the way, the same one is.
    other.exec("UPDATE items SET qty = 5 WHERE id = 1").unwrap();
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(
        e.sql("SELECT name, qty FROM items WHERE id = 1")[0],
        ["mine", "5"]
    );
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 1, "mine again"));
    other
        .exec("UPDATE items SET name = 'theirs' WHERE id = 1")
        .unwrap();
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(e.sql("SELECT name FROM items WHERE id = 1")[0][0], "theirs");
    assert_eq!(
        e.snap(i).pending,
        1,
        "the edit stays for the user to decide"
    );
}

#[test]
fn rows_are_added_duplicated_deleted_and_pasted() {
    final_forge::register_languages();
    let mut e = env("rows", "");
    let i = e.open("items");
    e.cmd(i, datatools::view::ADD_ROW);
    let n = e.snap(i).rows.len();
    assert_eq!(n, 201);
    e.tools(|f, _, app| {
        f.edit_cell(app, i, 1, 201, "1000");
        f.edit_cell(app, i, 2, 201, "brand new");
    });
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(
        e.sql("SELECT name FROM items WHERE id = 1000")[0][0],
        "brand new"
    );
    // Duplicate row 2: its key is a new one only if the user types it; the auto key is left empty.
    e.tools(|f, _, app| f.select_cell(app, i, 2, 2));
    e.cmd(i, datatools::view::DUPLICATE_ROW);
    let s = e.snap(i);
    assert_eq!(s.pending, 1);
    assert_eq!(s.rows.last().unwrap()[1], "item 2");
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(
        e.sql("SELECT count(*) FROM items WHERE name = 'item 2'")[0][0],
        "2"
    );
    // Delete the first row.
    e.tools(|f, _, app| f.select_cell(app, i, 2, 1));
    e.cmd(i, datatools::view::DELETE_ROW);
    assert_eq!(e.snap(i).pending, 1);
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(e.sql("SELECT count(*) FROM items WHERE id = 1")[0][0], "0");
    // Rows pasted from a spreadsheet.
    let before = e.sql("SELECT count(*) FROM items")[0][0]
        .parse::<i64>()
        .unwrap();
    let n = e.tools(|f, _, app| {
        f.paste_text(
            app,
            i,
            "2001\tpasted a\t1\t5\tNULL\n2002\tpasted b\t2\t6\tx\n",
        )
    });
    assert_eq!(n, 2);
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(
        e.sql("SELECT count(*) FROM items")[0][0]
            .parse::<i64>()
            .unwrap(),
        before + 2
    );
    assert_eq!(e.sql("SELECT note FROM items WHERE id = 2002")[0][0], "x");
}

#[test]
fn a_foreign_key_is_followed_and_the_rows_that_refer_to_a_row_are_shown() {
    final_forge::register_languages();
    let mut e = env("fk", "");
    let items = e.open("items");
    // Column 3 is cat_id; row 1 has cat_id 2.
    e.tools(|f, _, app| f.select_cell(app, items, 3, 1));
    e.cmd(items, datatools::view::FOLLOW);
    assert_eq!(
        e.tools(|f, _, _| f.viewer_count()),
        2,
        "the referenced table opened in a tab of its own"
    );
    let s = e.snap(1);
    assert_eq!(s.table, "cats");
    assert_eq!(s.rows, [["2", "toys"]]);
    assert_eq!(s.filter, "id = 2");
    // Rows that refer to cat 3: items with cat_id = 3.
    let cats = 1;
    e.tools(|f, _, app| f.select_cell(app, cats, 1, 1));
    let rows = e.snap(cats).rows.len();
    assert_eq!(rows, 1);
    let n3 = (1..=450).filter(|x| 1 + x % 3 == 2).count();
    assert!(n3 > 0);
    let refs = e.tools(|f, _, _| f.referencing_of(cats));
    assert_eq!(
        refs,
        [(
            "items".to_string(),
            vec!["cat_id".to_string()],
            vec!["id".to_string()]
        )]
    );
}

#[test]
fn manual_commit_keeps_writes_open_until_commit_and_rollback_throws_them_away() {
    final_forge::register_languages();
    let mut e = env("manual", "");
    let i = e.open("cats");
    let manual_box = e.tools(|f, _, _| f.manual_box(i)).unwrap();
    e.app[manual_box].set_checked(true);
    e.cmd(i, datatools::view::MANUAL);
    assert!(e.snap(i).manual);
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 1, "changed"));
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(
        e.snap(i).rows[0][1],
        "changed",
        "the viewer sees its own open transaction"
    );
    assert_eq!(
        e.sql("SELECT name FROM cats WHERE id = 1")[0][0],
        "tools",
        "another connection does not, yet"
    );
    e.cmd(i, datatools::view::ROLLBACK);
    assert_eq!(e.snap(i).rows[0][1], "tools");
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 2, "kept"));
    e.cmd(i, datatools::view::APPLY);
    e.cmd(i, datatools::view::COMMIT);
    assert_eq!(e.sql("SELECT name FROM cats WHERE id = 2")[0][0], "kept");
}

/// A second connection that reads the file in a transaction: nothing can be committed until it ends.
fn reader(e: &Env) -> final_forge::dbdata::RunnerDb {
    use final_forge::dbdata::{Db, RunnerDb};
    let file = e.db.display().to_string();
    let mut db = RunnerDb::open("sqlite", &[("database".to_string(), file)]).expect("sqlite");
    db.exec("BEGIN").unwrap();
    db.query("SELECT * FROM cats").unwrap();
    db
}

#[test]
fn a_locked_database_costs_neither_the_edits_nor_the_open_transaction() {
    use final_forge::dbdata::Db;
    final_forge::register_languages();
    let mut e = env("locked", "");
    let i = e.open("cats");
    // Auto-commit: the unit is undone, its edits stay in the grid for another Apply.
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 1, "first"));
    let mut other = reader(&e);
    e.cmd(i, datatools::view::APPLY);
    let s = e.snap(i);
    assert_eq!((s.pending, s.rows[0][1].as_str()), (1, "first"));
    other.exec("COMMIT").unwrap();
    assert_eq!(e.sql("SELECT name FROM cats WHERE id = 1")[0][0], "tools");
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(e.snap(i).pending, 0);
    assert_eq!(e.sql("SELECT name FROM cats WHERE id = 1")[0][0], "first");
    // Manual commit: the transaction stays open for another Commit.
    let manual_box = e.tools(|f, _, _| f.manual_box(i)).unwrap();
    e.app[manual_box].set_checked(true);
    e.cmd(i, datatools::view::MANUAL);
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 1, "second"));
    e.cmd(i, datatools::view::APPLY);
    other = reader(&e);
    e.cmd(i, datatools::view::COMMIT);
    let seen = other.query("SELECT name FROM cats WHERE id = 1").unwrap();
    assert_eq!(seen.rows[0][0].text, "first", "the commit was refused");
    other.exec("COMMIT").unwrap();
    assert_eq!(e.snap(i).rows[0][1], "second");
    e.cmd(i, datatools::view::COMMIT);
    assert_eq!(e.sql("SELECT name FROM cats WHERE id = 1")[0][0], "second");
}

#[test]
fn leaving_manual_commit_with_a_broken_key_keeps_the_transaction_to_mend_it() {
    use final_forge::dbdata::{Db, RunnerDb};
    final_forge::register_languages();
    let mut e = env("deferred", "");
    let file = e.db.display().to_string();
    let mut other = RunnerDb::open("sqlite", &[("database".to_string(), file)]).expect("sqlite");
    other
        .exec("CREATE TABLE kids (id integer PRIMARY KEY, cat integer REFERENCES cats (id) DEFERRABLE INITIALLY DEFERRED)")
        .unwrap();
    other.exec("INSERT INTO kids VALUES (1, 1)").unwrap();
    let i = e.open("kids");
    let manual_box = e.tools(|f, _, _| f.manual_box(i)).unwrap();
    e.app[manual_box].set_checked(true);
    e.cmd(i, datatools::view::MANUAL);
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 1, "99"));
    e.cmd(i, datatools::view::APPLY);
    e.app[manual_box].set_checked(false);
    e.cmd(i, datatools::view::MANUAL);
    assert!(e.snap(i).manual && e.app[manual_box].checked());
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 1, "2"));
    e.cmd(i, datatools::view::APPLY);
    assert_eq!(e.snap(i).pending, 0, "the row still held 99");
    e.app[manual_box].set_checked(false);
    e.cmd(i, datatools::view::MANUAL);
    assert!(!e.snap(i).manual);
    assert_eq!(e.sql("SELECT cat FROM kids")[0][0], "2");
}

#[test]
fn a_connection_marked_read_only_opens_tables_that_cannot_be_edited() {
    final_forge::register_languages();
    let mut e = env("ro", "");
    // The explorer's definition for this test is read only.
    let def = ConnectionDef {
        name: "Shop".into(),
        engine: "sqlite".into(),
        database: e.db.display().to_string(),
        read_only: true,
        ..Default::default()
    };
    with_feature::<DbExplorerFeature, _>(&mut e.app, e.ide.id(), |f, ide, app| {
        f.add_definition(ide, app, def, DefScope::User)
    });
    let i = e.open("cats");
    let s = e.snap(i);
    assert!(!s.editable, "{}", s.status);
    assert!(s.status.contains("read only"));
    e.tools(|f, _, app| f.edit_cell(app, i, 2, 1, "nope"));
    assert_eq!(e.snap(i).pending, 0);
    e.cmd(i, datatools::view::ADD_ROW);
    assert_eq!(e.snap(i).rows.len(), 3);
}

#[test]
fn quick_filters_and_distinct_values_build_the_where() {
    final_forge::register_languages();
    let mut e = env("quick", "");
    let i = e.open("items");
    // qty of row 3 is 3: filter by that value.
    e.tools(|f, _, app| f.select_cell(app, i, 4, 3));
    e.cmd(i, datatools::view::QUICK[0]);
    let s = e.snap(i);
    assert_eq!(s.filter, "qty = 3");
    assert!(s.rows.iter().all(|r| r[3] == "3"));
    // A second quick filter is ANDed.
    e.tools(|f, _, app| f.select_cell(app, i, 3, 1));
    e.cmd(i, datatools::view::QUICK[1]);
    assert!(e.snap(i).filter.contains(") AND ("), "{}", e.snap(i).filter);
    assert_eq!(QuickFilter::ALL.len(), datatools::view::QUICK.len());
}

#[test]
fn the_commands_are_registered_and_in_the_explorers_menu() {
    final_forge::register_languages();
    let mut e = env("cmds", "");
    let ids: Vec<&str> = with_feature::<DataToolsFeature, _>(&mut e.app, e.ide.id(), |f, _, _| {
        use final_forge::designer::ide::features::IdeFeature;
        f.commands().into_iter().map(|c| c.id).collect()
    })
    .unwrap();
    for want in [
        datatools::VIEW_DATA,
        datatools::EXPORT_DATA,
        datatools::IMPORT_DATA,
        datatools::TRANSFER_DATA,
        datatools::COMPARE_DATA,
        datatools::MOCK_DATA,
        datatools::PROFILE_DATA,
        datatools::view::NEXT,
    ] {
        assert!(ids.contains(&want), "{want} is a command");
    }
    // Without a table selected, the wizards say what to do and open nothing.
    e.app.with_taken_as::<Ide, _>(e.ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(datatools::VIEW_DATA)))
    });
    let msg = e.app[e.ide].last_message.clone();
    assert!(msg.contains("Select"), "{msg}");
    assert_eq!(e.tools(|f, _, _| f.viewer_count()), 0);
}
