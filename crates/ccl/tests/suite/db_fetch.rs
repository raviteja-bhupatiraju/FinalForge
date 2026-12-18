//! `FetchOptions` (feature `db-fetch`): records read a rowset at a time on
//! SQLite (by `rowid`; a query by `LIMIT`/`OFFSET`): partial
//! loads, `Next`/`Last`/`MoveBy` reading more, `fmManual`, `Fetch`,
//! `FetchAll`, sorts, filters, `Locate`, cached updates, inserting,
//! `Unidirectional`, BLOBs left out and `.rfm` streaming.
#![cfg(all(feature = "db-sqlite", feature = "db-fetch"))]

use ccl::db::{self, DataOp, FieldValue};
use ccl::prelude::*;

fn db_file(name: &str, ext: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_fetch_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.{ext}"))
}

/// 1000 records: `id` 1..=1000, `name` `n<id>`, `grp` id % 10, `pic` ten
/// zero bytes.
const BIG: &str = "create table big (id integer primary key, name text, grp integer, pic blob);
with recursive n(i) as (select 1 union all select i + 1 from n where i < 1000) insert into big select i, 'n' || i, i % 10, zeroblob(10) from n;";

/// A form with `Db` (an SQLite file made with `BIG`) and `body`.
fn form(app: &mut App, name: &str, body: &str) -> ComponentId {
    let file = db_file(name, "db");
    let f = app.create_form::<Form>();
    let rfm = format!(
        "object Form1: Form\n  object Db: SQLiteConnection\n    DatabaseName = '{}'\n  end\n{body}end\n",
        file.display()
    );
    let r = ccl::rfm::load_into(app, f, &rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let conn = app
        .find::<ccl::db::sqlite::SQLiteConnection>(f.id(), "Db")
        .unwrap();
    app[conn].execute(BIG).unwrap();
    app.show_form(f);
    app.idle();
    f.id()
}

/// `T`, a table dataset on `big` with `props`.
fn table(props: &str) -> String {
    format!(
        "  object T: SQLiteTable\n    Connection = Db\n    TableName = 'big'\n{props}    Active = True\n  end\n"
    )
}

fn ds(app: &App, f: ComponentId) -> ComponentId {
    app.find_component(f, "T").unwrap()
}

fn core(app: &App, id: ComponentId) -> &db::DataSetCore {
    db::data_set(app, id).unwrap()
}

/// The current record's `id`.
fn id(app: &App, t: ComponentId) -> i64 {
    match core(app, t).get("id") {
        FieldValue::Integer(i) => i,
        v => panic!("id is {v:?}"),
    }
}

#[test]
fn without_fetch_options_everything_is_read_on_open() {
    let mut app = App::headless();
    let f = form(&mut app, "default", &table(""));
    let t = ds(&app, f);
    let c = core(&app, t);
    assert_eq!(
        (c.record_count(), c.rows().len(), c.more_to_fetch()),
        (1000, 1000, false)
    );
}

#[test]
fn on_demand_reads_a_rowset_when_the_cursor_reaches_the_end() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "ondemand",
        &table("    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 20\n"),
    );
    let t = ds(&app, f);
    let c = core(&app, t);
    assert_eq!(
        (c.record_count(), c.more_to_fetch(), id(&app, t)),
        (20, true, 1),
        "only the first rowset"
    );
    // Inside what is read: nothing more is read.
    db::apply(&mut app, t, DataOp::MoveTo(19)).unwrap();
    assert_eq!((core(&app, t).record_count(), id(&app, t)), (20, 20));
    assert!(
        !core(&app, t).eof(),
        "more may follow, so this is not the end"
    );
    // Next at the end reads the next rowset.
    db::apply(&mut app, t, DataOp::Next).unwrap();
    assert_eq!((core(&app, t).record_count(), id(&app, t)), (40, 21));
    // A long move reads what it needs (a rowset at a time).
    db::apply(&mut app, t, DataOp::MoveBy(100)).unwrap();
    assert_eq!((id(&app, t), core(&app, t).record_count()), (121, 140));
    // Last reads the rest.
    db::apply(&mut app, t, DataOp::Last).unwrap();
    let c = core(&app, t);
    assert_eq!(
        (c.record_count(), id(&app, t), c.more_to_fetch(), c.eof()),
        (1000, 1000, false, true)
    );
    // Going on at the end changes nothing.
    db::apply(&mut app, t, DataOp::Next).unwrap();
    assert_eq!(id(&app, t), 1000);
}

#[test]
fn eof_is_true_only_after_the_last_record_was_read() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "eof",
        &table("    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 250\n"),
    );
    let t = ds(&app, f);
    // The classic loop visits every record once.
    let mut seen = 0;
    while !core(&app, t).eof() {
        seen += 1;
        db::apply(&mut app, t, DataOp::Next).unwrap();
    }
    seen += 1;
    assert_eq!((seen, id(&app, t)), (1000, 1000));
}

#[test]
fn manual_mode_reads_more_only_when_asked() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "manual",
        &table("    FetchOptions.Mode = fmManual\n    FetchOptions.RowsetSize = 25\n"),
    );
    let t = ds(&app, f);
    assert_eq!(core(&app, t).record_count(), 25);
    // Moving to the end does not read.
    db::apply(&mut app, t, DataOp::Last).unwrap();
    assert_eq!((id(&app, t), core(&app, t).record_count()), (25, 25));
    db::apply(&mut app, t, DataOp::Next).unwrap();
    assert_eq!(core(&app, t).record_count(), 25);
    // Fetch reads a rowset; FetchAll the rest.
    let got = db::with_data_set(&mut app, t, |_, d| d.core_mut().fetch()).unwrap();
    assert_eq!((got, core(&app, t).record_count()), (25, 50));
    db::apply(&mut app, t, DataOp::Next).unwrap();
    assert_eq!(id(&app, t), 26);
    let rest = db::with_data_set(&mut app, t, |_, d| d.core_mut().fetch_all()).unwrap();
    assert_eq!(
        (
            rest,
            core(&app, t).record_count(),
            core(&app, t).more_to_fetch()
        ),
        (950, 1000, false)
    );
    assert_eq!(
        db::with_data_set(&mut app, t, |_, d| d.core_mut().fetch()).unwrap(),
        0
    );
}

#[test]
fn the_fetch_progress_callback_is_told_after_each_fetch() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "progress",
        &table("    FetchOptions.Mode = fmManual\n    FetchOptions.RowsetSize = 400\n"),
    );
    let t = ds(&app, f);
    let told = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let t2 = told.clone();
    db::with_data_set(&mut app, t, |_, d| {
        d.core_mut()
            .set_on_fetch_progress(Some(Box::new(move |n, all| t2.borrow_mut().push((n, all)))));
        d.core_mut().fetch_all().map(drop)
    })
    .unwrap();
    assert_eq!(*told.borrow(), vec![(800, false), (1000, true)]);
}

#[test]
fn a_sort_reads_every_record_first() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "sort",
        &table(
            "    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 20\n    IndexFieldNames = 'name'\n",
        ),
    );
    let t = ds(&app, f);
    let c = core(&app, t);
    assert_eq!((c.record_count(), c.more_to_fetch()), (1000, false));
    // Sorted by the text: n1, n10, n100, n1000, n101...
    assert_eq!(c.get("name"), FieldValue::Text("n1".into()));
    db::apply(&mut app, t, DataOp::Next).unwrap();
    assert_eq!(core(&app, t).get("name"), FieldValue::Text("n10".into()));
}

#[test]
fn a_filter_reads_until_a_record_passes() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "filter",
        &table(
            "    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 20\n    Filter = 'grp = 7'\n    Filtered = True\n",
        ),
    );
    let t = ds(&app, f);
    // Ids 7 and 17 are in the first rowset.
    let c = core(&app, t);
    assert_eq!((c.record_count(), c.rows().len(), id(&app, t)), (2, 20, 7));
    db::apply(&mut app, t, DataOp::Next).unwrap();
    assert_eq!(id(&app, t), 17);
    // 27 is in the second rowset: read on demand.
    db::apply(&mut app, t, DataOp::Next).unwrap();
    assert_eq!((id(&app, t), core(&app, t).rows().len()), (27, 40));
}

#[test]
fn locate_reads_until_the_record_is_found() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "locate",
        &table("    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 20\n"),
    );
    let t = ds(&app, f);
    assert!(db::locate(
        &mut app,
        t,
        "id",
        &[FieldValue::Integer(555)],
        db::LocateOptions::empty()
    ));
    let c = core(&app, t);
    assert_eq!(
        (id(&app, t), c.rows().len(), c.more_to_fetch()),
        (555, 560, true)
    );
    // Not there: everything was read looking for it.
    assert!(!db::locate(
        &mut app,
        t,
        "id",
        &[FieldValue::Integer(5000)],
        db::LocateOptions::empty()
    ));
    assert_eq!(
        (core(&app, t).rows().len(), core(&app, t).more_to_fetch()),
        (1000, false)
    );
}

#[test]
fn cached_updates_read_the_rest_before_the_first_change() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "cached",
        &table(
            "    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 20\n    CachedUpdates = True\n",
        ),
    );
    let t = ds(&app, f);
    assert_eq!(core(&app, t).rows().len(), 20);
    db::apply(&mut app, t, DataOp::Edit).unwrap();
    db::set_fields(
        &mut app,
        t,
        &[None, Some(FieldValue::Text("changed".into()))],
    )
    .unwrap();
    db::apply(&mut app, t, DataOp::Post).unwrap();
    let c = core(&app, t);
    assert_eq!((c.rows().len(), c.more_to_fetch()), (1000, false));
    // Only the one change is pending (the records read later are not new).
    assert_eq!(core(&app, t).change_count(), 1);
    // `ApplyUpdates` says how many records failed: none.
    assert_eq!(db::apply_updates_max(&mut app, t, 0).unwrap(), 0);
    assert!(!core(&app, t).updates_pending());
}

#[test]
fn inserting_and_deleting_read_the_rest_first() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "insdel",
        &table("    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 20\n"),
    );
    let t = ds(&app, f);
    db::apply(&mut app, t, DataOp::Append).unwrap();
    assert_eq!(
        (core(&app, t).rows().len(), core(&app, t).more_to_fetch()),
        (1000, false)
    );
    db::apply(&mut app, t, DataOp::Cancel).unwrap();
    // A fresh open: the same for Delete (the rows after it must not shift
    // under a cursor that has not read them).
    let f = form(
        &mut app,
        "insdel2",
        &table("    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 20\n"),
    );
    let t = ds(&app, f);
    db::apply(&mut app, t, DataOp::Delete).unwrap();
    assert_eq!(core(&app, t).record_count(), 999);
    assert_eq!(id(&app, t), 2);
}

#[test]
fn unidirectional_streams_forward_in_bounded_memory() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "uni",
        &table(
            "    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 10\n    FetchOptions.Unidirectional = True\n",
        ),
    );
    let t = ds(&app, f);
    assert!(
        !core(&app, t).can_modify(),
        "forward-only datasets are read-only"
    );
    let mut most = 0;
    for expected in 2..=300 {
        db::apply(&mut app, t, DataOp::Next).unwrap();
        assert_eq!(id(&app, t), expected);
        most = most.max(core(&app, t).rows().len());
    }
    assert!(most <= 11, "the records passed are dropped: {most} kept");
    // No way back.
    assert!(
        db::apply(&mut app, t, DataOp::Prior)
            .unwrap_err()
            .contains("unidirectional")
    );
    assert!(
        db::apply(&mut app, t, DataOp::First)
            .unwrap_err()
            .contains("unidirectional")
    );
    assert!(db::apply(&mut app, t, DataOp::MoveBy(-1)).is_err());
    // Last streams to the end.
    db::apply(&mut app, t, DataOp::Last).unwrap();
    assert_eq!((id(&app, t), core(&app, t).more_to_fetch()), (1000, false));
    assert!(core(&app, t).rows().len() <= 11);
}

#[test]
fn blobs_stay_out_of_the_records_until_fetched() {
    let mut app = App::headless();
    // Without `fiBlobs`.
    let f = form(
        &mut app,
        "blobs",
        &table("    FetchOptions.Mode = fmOnDemand\n    FetchOptions.Items = [fiDetails]\n"),
    );
    let t = ds(&app, f);
    assert_eq!(core(&app, t).get("pic"), FieldValue::Null);
    let v = db::with_data_set(&mut app, t, |_, d| d.core_mut().fetch_blob("pic")).unwrap();
    assert_eq!(v, FieldValue::Blob(vec![0; 10]));
    assert_eq!(
        core(&app, t).get("pic"),
        FieldValue::Blob(vec![0; 10]),
        "kept in the record"
    );
    // Records further on are read without theirs too.
    db::apply(&mut app, t, DataOp::MoveTo(100)).unwrap();
    assert_eq!(core(&app, t).get("pic"), FieldValue::Null);
    // With `fiBlobs` (the default) they come with the record.
    let f = form(
        &mut app,
        "blobs2",
        &table("    FetchOptions.Mode = fmOnDemand\n"),
    );
    let t = ds(&app, f);
    assert_eq!(core(&app, t).get("pic"), FieldValue::Blob(vec![0; 10]));
}

#[test]
fn a_query_is_read_in_limit_offset_windows() {
    let mut app = App::headless();
    let body = "  object Q: SQLiteQuery\n    Connection = Db\n    SQL.Strings = (\n      'select id, name from big where grp < 5 order by id')\n    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 100\n    Active = True\n  end\n";
    let f = form(&mut app, "query", body);
    let q = app.find_component(f, "Q").unwrap();
    assert_eq!(
        (core(&app, q).record_count(), core(&app, q).more_to_fetch()),
        (100, true)
    );
    db::apply(&mut app, q, DataOp::Last).unwrap();
    let c = core(&app, q);
    // Ids whose last digit is below 5: five in every ten; 1000 is the last.
    assert_eq!(
        (c.record_count(), c.more_to_fetch(), id(&app, q)),
        (500, false, 1000)
    );
}

#[test]
fn options_are_streamed_and_defaults_are_not() {
    let mut app = App::headless();
    let f = form(
        &mut app,
        "stream",
        &table("    FetchOptions.Mode = fmManual\n    FetchOptions.RowsetSize = 33\n"),
    );
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("FetchOptions.Mode = fmManual")
            && text.contains("FetchOptions.RowsetSize = 33"),
        "{text}"
    );
    let f2 = form(&mut app, "stream2", &table(""));
    let text = ccl::rfm::write(&app, f2);
    assert!(
        !text.contains("FetchOptions"),
        "defaults are not written: {text}"
    );
}
