//! The methods every dataset has (`First`, `Next`, `FieldByName`...): the
//! base of each dataset class's table (made by `data_set_component!`).

use super::{MethodError, fail};
use crate::db::{
    DBNavigator, DataOp, DataSet, DataSetExporter, NavigateButton, SQLScript, SQLTransaction,
};
use crate::types::EnumValue;

fn op(app: &mut crate::app::App, ds: &mut dyn DataSet, o: DataOp) -> Result<(), MethodError> {
    crate::db::run(app, ds, o).map_err(fail)
}

crate::reflect_methods! {
    static pub DATASET = "DataSet" as dyn DataSet = |c| c.as_data_set_mut().ok_or(MethodError::NoComponent)?, base = super::COMPONENT;
    {
        fn First(s, app) { op(app, s, DataOp::First)? }
        fn Prior(s, app) { op(app, s, DataOp::Prior)? }
        fn Next(s, app) { op(app, s, DataOp::Next)? }
        fn Last(s, app) { op(app, s, DataOp::Last)? }
        /// To record `n` (0-based).
        fn MoveTo(s, app, n: Int) { op(app, s, DataOp::MoveTo(n.max(0) as usize))? }
        fn MoveBy(s, app, n: Int) { op(app, s, DataOp::MoveBy(n as isize))? }
        fn Append(s, app) { op(app, s, DataOp::Append)? }
        fn Insert(s, app) { op(app, s, DataOp::Insert)? }
        fn Edit(s, app) { op(app, s, DataOp::Edit)? }
        fn Post(s, app) { op(app, s, DataOp::Post)? }
        fn Cancel(s, app) { op(app, s, DataOp::Cancel)? }
        fn Delete(s, app) { op(app, s, DataOp::Delete)? }
        fn Refresh(s, app) { op(app, s, DataOp::Refresh)? }
        fn Eof(s, app) -> Bool { s.core().eof() }
        fn Bof(s, app) -> Bool { s.core().bof() }
        fn Active(s, app) -> Bool { s.core().active() }
        fn RecordCount(s, app) -> Int { s.core().record_count() }
        fn RecNo(s, app) -> Int { s.core().rec_no() }
        fn FieldCount(s, app) -> Int { s.core().fields().len() }
        fn FieldNames(s, app) -> List { s.core().fields().iter().map(|f| f.name.clone()).collect::<Vec<String>>() }
        /// `FieldByName(name).AsString` of the current record.
        fn FieldText(s, app, name: Str) -> Str {
            match s.core().field_by_name(&name) {
                Some(v) => v.display(),
                None if s.core().field_index(&name).is_none() => return Err(fail(format!("no field {name}"))),
                None => String::new(),
            }
        }
        /// `FieldByName(name).AsString := text` (starts an edit).
        fn SetFieldText(s, app, name: Str, text: Str) { crate::db::set_field_text(app, s, &name, &text).map_err(fail)? }
        /// `Open` now (`Active := True`); fails with the reason it did not open.
        fn Open(s, app) {
            s.core_mut().want_active = true;
            crate::db::sync_active(app, s);
            if !s.core().active() {
                if let Some(e) = s.core().last_error.clone() {
                    return Err(fail(e));
                }
            }
        }
        /// `Close` (`Active := False`).
        fn Close(s, app) {
            s.core_mut().want_active = false;
            crate::db::sync_active(app, s)
        }
        /// `State`: 0 inactive, 1 browse, 2 edit, 3 insert.
        fn State(s, app) -> Int {
            match s.core().state() {
                crate::db::DataSetState::Inactive => 0i64,
                crate::db::DataSetState::Browse => 1i64,
                crate::db::DataSetState::Edit => 2i64,
                crate::db::DataSetState::Insert => 3i64,
            }
        }
        fn Modified(s, app) -> Bool { s.core().modified() }
        /// Whether the current record's field `name` is NULL.
        fn IsNull(s, app, name: Str) -> Bool { s.core().field_by_name(&name).map_or(true, |v| v.is_null()) }
        /// `Locate(field, value, [])`: moves to the first record whose
        /// `field` (or `a;b`, one value) equals `value`; whether there is one.
        fn Locate(s, app, field: Str, value: Str) -> Bool { locate(s, app, &field, &value, false, false)? }
        /// `Locate` with `loCaseInsensitive` and `loPartialKey`.
        fn LocateEx(s, app, field: Str, value: Str, case_insensitive: Bool, partial_key: Bool) -> Bool {
            locate(s, app, &field, &value, case_insensitive, partial_key)?
        }
        fn Filter(s, app) -> Str { s.core().filter().to_string() }
        fn SetFilter(s, app, filter: Str) { s.core_mut().set_filter(filter) }
        fn Filtered(s, app) -> Bool { s.core().filtered() }
        fn SetFiltered(s, app, filtered: Bool) { s.core_mut().set_filtered(filtered) }
    }
    app {
        /// `ApplyUpdates` (cached updates).
        fn ApplyUpdates(app, id) { crate::db::apply_updates(app, id).map_err(fail)? }
        fn CancelUpdates(app, id) { crate::db::cancel_updates(app, id).map_err(fail)? }
    }
}

/// `Locate` on one key field, `value` read as the field's type.
fn locate(
    s: &mut dyn DataSet,
    app: &mut crate::app::App,
    field: &str,
    value: &str,
    case_insensitive: bool,
    partial_key: bool,
) -> Result<bool, MethodError> {
    let kind = s
        .core()
        .fields()
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case(field))
        .map(|f| f.kind)
        .ok_or_else(|| fail(format!("no field {field}")))?;
    let v = crate::db::FieldValue::parse(kind, value).map_err(fail)?;
    let mut o = crate::db::LocateOptions::default();
    if case_insensitive {
        o.include(crate::db::LocateOption::CaseInsensitive);
    }
    if partial_key {
        o.include(crate::db::LocateOption::PartialKey);
    }
    match s.core().locate_index(field, &[v], o) {
        Some(at) => {
            crate::db::run(app, s, DataOp::MoveTo(at)).map_err(fail)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

// ---------------------------------------------------------------------------
// Connections, transactions, scripts and the other non-visual components
// ---------------------------------------------------------------------------

/// The methods every connection class has (they act through the registry:
/// the connection stays in it while they run).
#[cfg(any(
    feature = "db-sqlite",
    feature = "db-odbc",
    feature = "db-mysql",
    feature = "db-postgres",
    feature = "db-classes"
))]
macro_rules! connection_methods {
    ($($ty:ty),*) => {$(
        crate::reflect_methods! {
            impl $ty : super::COMPONENT {
            }
            app {
                fn Connect(app, id) { crate::db::transaction::connect(app, id).map_err(fail)? }
                fn Disconnect(app, id) { crate::db::transaction::disconnect(app, id).map_err(fail)? }
                fn Connected(app, id) -> Bool { crate::db::transaction::connection(app, id).is_some_and(|c| c.connection().connected()) }
                /// `ExecuteDirect`: runs a statement; the rows it changed.
                fn ExecSQL(app, id, sql: Str) -> Int { crate::db::transaction::exec_sql(app, id, &sql).map_err(fail)? }
                fn StartTransaction(app, id) { crate::db::transaction::start_transaction(app, id).map_err(fail)? }
                fn Commit(app, id) { crate::db::transaction::commit(app, id, false).map_err(fail)? }
                fn CommitRetaining(app, id) { crate::db::transaction::commit(app, id, true).map_err(fail)? }
                fn Rollback(app, id) { crate::db::transaction::rollback(app, id, false).map_err(fail)? }
                fn RollbackRetaining(app, id) { crate::db::transaction::rollback(app, id, true).map_err(fail)? }
                fn InTransaction(app, id) -> Bool { crate::db::transaction::connection(app, id).is_some_and(|c| c.connection().in_transaction()) }
                fn TransactionDepth(app, id) -> Int { crate::db::transaction::transaction_depth(app, id) }
            }
        }
    )*};
}

#[cfg(any(feature = "db-mysql", feature = "db-classes"))]
use crate::db::mysql::MySQLConnection;
#[cfg(any(feature = "db-odbc", feature = "db-classes"))]
use crate::db::odbc::ODBCConnection;
#[cfg(any(feature = "db-postgres", feature = "db-classes"))]
use crate::db::postgres::PostgreSQLConnection;
#[cfg(any(feature = "db-sqlite", feature = "db-classes"))]
use crate::db::sqlite::SQLiteConnection;

#[cfg(any(feature = "db-sqlite", feature = "db-classes"))]
connection_methods!(SQLiteConnection);
#[cfg(any(feature = "db-odbc", feature = "db-classes"))]
connection_methods!(ODBCConnection);
#[cfg(any(feature = "db-mysql", feature = "db-classes"))]
connection_methods!(MySQLConnection);
#[cfg(any(feature = "db-postgres", feature = "db-classes"))]
connection_methods!(PostgreSQLConnection);

crate::reflect_methods! {
    impl SQLTransaction : super::COMPONENT {
        fn StartTransaction(s, app) { s.start_transaction(app).map_err(fail)? }
        fn Commit(s, app) { s.commit(app).map_err(fail)? }
        fn CommitRetaining(s, app) { s.commit_retaining(app).map_err(fail)? }
        fn Rollback(s, app) { s.rollback(app).map_err(fail)? }
        fn RollbackRetaining(s, app) { s.rollback_retaining(app).map_err(fail)? }
        fn Active(s, app) -> Bool { s.active(app) }
    }
}

crate::reflect_methods! {
    impl SQLScript : super::COMPONENT {
        /// Runs every statement; the rows they changed.
        fn Execute(s, app) -> Int { s.execute(app).map_err(fail)? }
        fn StatementCount(s, app) -> Int { s.statements().len() }
    }
}

#[cfg(feature = "db-batchmove")]
use crate::db::batchmove::BatchMove;

#[cfg(feature = "db-batchmove")]
crate::reflect_methods! {
    impl BatchMove : super::COMPONENT {
        /// Moves the records; the number written (inserted, updated, deleted).
        fn Execute(s, app) -> Int { s.execute(app).map_err(fail)?.written() }
        fn ReadCount(s, app) -> Int { s.counts().read }
        fn InsertCount(s, app) -> Int { s.counts().inserted }
        fn UpdateCount(s, app) -> Int { s.counts().updated }
        fn DeleteCount(s, app) -> Int { s.counts().deleted }
        fn ErrorCount(s, app) -> Int { s.counts().errors }
    }
}

crate::reflect_methods! {
    impl DataSetExporter : super::COMPONENT {
        /// The export as text.
        fn ExportToString(s, app) -> Str { s.export_to_string(app).map_err(fail)? }
        /// Writes `FileName`.
        fn Execute(s, app) { s.execute(app).map_err(fail)? }
    }
}

crate::reflect_methods! {
    impl DBNavigator : super::CONTROL {
        /// Clicks a button as the user would (`nbFirst` is 0 ... `nbRefresh` 9).
        fn Click(s, app, button: Int) {
            let b = NavigateButton::from_ord(button.max(0) as usize).ok_or_else(|| fail("button is 0 to 9"))?;
            s.click_button(app, b)
        }
        fn ButtonEnabled(s, app, button: Int) -> Bool {
            let b = NavigateButton::from_ord(button.max(0) as usize).ok_or_else(|| fail("button is 0 to 9"))?;
            s.button_enabled(b)
        }
        fn DataSource(s, app) -> Ref { s.data_source() }
        fn SetDataSource(s, app, source: Ref) { s.set_data_source(source) }
    }
}
