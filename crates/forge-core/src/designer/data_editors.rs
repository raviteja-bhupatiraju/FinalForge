//! Design-time editors of the data components, besides the Fields and
//! Columns Editors ([`super::fields_editor`], which also lists `FieldDefs`
//! and `Params`):
//!
//! - `MemDataSet`: the FieldDefs editor (Add, Delete, moves, Load from
//!   File... infers them from a JSON, CSV or MemDataSet file), Create
//!   DataSet (`Active := True` with those fields).
//! - The Fields Editor's New Field... dialog: a data, calculated or lookup
//!   field, the lookup's Key Fields, Dataset, Lookup Keys and Result Field
//!   picked from the datasets on the form and their fields.
//! - Queries: the SQL editor (highlighted, Execute opens a copy of the
//!   query and shows its rows or the error) and the Params editor.
//! - `SQLScript`: the Script editor (Execute runs the statements).
//! - `MasterFields`: Delphi's Field Link Designer.
//! - `SQLiteConnection`: the Connection Editor
//!   (database file, Params, Test Connection, the transactions on it and a
//!   New Transaction wired to it).
//! - `PostgreSQLConnection` / `MySQLConnection` / `ODBCConnection`: the
//!   server Connection Editor (host, port, database listed from the
//!   server, user, password or its environment variable, TLS; the ODBC
//!   data sources), "..." of `DatabaseName` (the server's databases), the
//!   drop-downs of `DataSourceName` and of a table's `TableName` (the
//!   connection's tables).
//! - The Object Inspector's drop-downs of `KeyField` / `ListField` (the
//!   `ListSource`'s fields) and of a lookup field's `LookupDataSet`,
//!   `KeyFields`, `LookupKeyFields` and `LookupResultField`.
//!
//! Every change goes through the designer, one undo step each.  Datasets
//! are opened at design time on copies (the designed ones keep their
//! `Active`).  Design-time only.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::controls::*;
use ccl::db::{
    Field, FieldDef, FieldOrigin, FieldType, MemDataSet, Param, PersistentField, SQLScript,
};
use ccl::dialogs::OpenDialog;
use ccl::extctrls::GroupBox;
use ccl::forms::Form;
use ccl::reflect::{PropKind, Value};
use ccl::stdctrls::{Button, ComboBox, ComboBoxStyle, Edit, Label, ListBox, Memo, RadioButton};
use ccl::types::*;

use super::DesignSurface;
use super::fields_editor::{self as fe, Kind, items};

/// A data component's command in the designer's context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataVerb {
    /// A `MemDataSet`'s FieldDefs editor.
    FieldDefsEditor,
    /// `Active := True` with the `FieldDefs`.
    CreateDataSet,
    /// A query's SQL editor.
    SqlEditor,
    /// A query's Params editor.
    ParamsEditor,
    /// A query's persistent Fields from the columns of its SQL ("Create Fields from Query").
    FieldsFromQuery,
    /// A connection's Connection Editor.
    ConnectionEditor,
    /// An `SQLScript`'s Script editor.
    ScriptEditor,
    /// Fields of a dataset (or a data source's) as labeled controls with
    /// bindings ([`super::bindings::run_add_fields_to_form`]).
    AddFieldsToForm,
}

// ---- what a component is -----------------------------------------------------

pub fn is_mem_data_set(app: &App, id: ComponentId) -> bool {
    app.get::<MemDataSet>(id).is_some()
}

/// A query dataset: `SQL` and `Params`.
pub fn is_query(app: &App, id: ComponentId) -> bool {
    app.get_dyn(id).is_some_and(|c| {
        c.as_data_set().is_some()
            && c.prop_info("SQL")
                .is_some_and(|p| p.kind == PropKind::Strings)
            && c.prop_info("Params")
                .is_some_and(|p| p.kind == PropKind::Collection)
    })
}

/// `SQLiteConnection`.
pub fn is_connection(app: &App, id: ComponentId) -> bool {
    ccl::db::transaction::connection(app, id).is_some()
}

pub fn is_script(app: &App, id: ComponentId) -> bool {
    app.get::<SQLScript>(id).is_some()
}

fn is_data_set(app: &App, id: ComponentId) -> bool {
    app.get_dyn(id).is_some_and(|c| c.as_data_set().is_some())
}

fn name_of(app: &App, id: ComponentId) -> String {
    app.get_dyn(id)
        .map(|c| c.name().to_string())
        .unwrap_or_default()
}

/// The verbs of data component `id`, with their menu captions.
pub fn verbs(app: &App, id: ComponentId) -> Vec<(String, DataVerb)> {
    let mut out = Vec::new();
    if is_mem_data_set(app, id) {
        out.push(("FieldDefs Editor...".to_string(), DataVerb::FieldDefsEditor));
        out.push(("Create DataSet".to_string(), DataVerb::CreateDataSet));
    }
    if is_query(app, id) {
        out.push(("SQL Editor...".to_string(), DataVerb::SqlEditor));
        out.push(("Params Editor...".to_string(), DataVerb::ParamsEditor));
        out.push((
            "Create Fields from Query".to_string(),
            DataVerb::FieldsFromQuery,
        ));
    }
    if is_connection(app, id) {
        out.push((
            "Connection Editor...".to_string(),
            DataVerb::ConnectionEditor,
        ));
    }
    if is_script(app, id) {
        out.push(("Script Editor...".to_string(), DataVerb::ScriptEditor));
    }
    if super::bindings::data_set_of(app, id).is_some() {
        out.push((
            "Add Fields to Form...".to_string(),
            DataVerb::AddFieldsToForm,
        ));
    }
    out
}

/// What a double click on `id` opens (datasets: the Fields Editor, not
/// one of these).
pub fn default_verb(app: &App, id: ComponentId) -> Option<DataVerb> {
    if is_connection(app, id) {
        Some(DataVerb::ConnectionEditor)
    } else if is_script(app, id) {
        Some(DataVerb::ScriptEditor)
    } else {
        None
    }
}

/// Runs `verb` on `target` (dialogs are modal); a line for the status bar.
pub fn run_verb(
    app: &mut App,
    surface: ComponentId,
    root: ComponentId,
    target: ComponentId,
    verb: DataVerb,
) -> Option<String> {
    let name = name_of(app, target);
    match verb {
        DataVerb::FieldDefsEditor => {
            fe::fields_editor_dialog(
                app,
                &format!("Editing {name}.FieldDefs"),
                surface,
                root,
                target,
                Kind::FieldDefs,
            );
            None
        }
        DataVerb::ParamsEditor => {
            fe::fields_editor_dialog(
                app,
                &format!("Editing {name}.Params"),
                surface,
                root,
                target,
                Kind::Params,
            );
            None
        }
        DataVerb::FieldsFromQuery => match app
            .with_taken_as::<DesignSurface, _>(surface, |app, s| {
                fields_from_query(app, s, target)
            })? {
            Ok(n) => Some(format!(
                "{name} has {n} persistent field(s) from the columns of its SQL."
            )),
            Err(e) => {
                app.show_message(&format!("Create Fields from Query: {e}"));
                Some(format!("{name}: {e}"))
            }
        },
        DataVerb::CreateDataSet => match app
            .with_taken_as::<DesignSurface, _>(surface, |app, s| create_data_set(app, s, target))?
        {
            Ok(n) => Some(format!("{name} is active with {n} field(s).")),
            Err(e) => {
                app.show_message(&e);
                Some(format!("{name}: {e}"))
            }
        },
        DataVerb::SqlEditor => request_sql_editor(app, surface, root, target, "SQL"),
        DataVerb::ScriptEditor => request_sql_editor(app, surface, root, target, "Script"),
        DataVerb::ConnectionEditor => connection_editor_dialog(app, surface, root, target),
        DataVerb::AddFieldsToForm => super::bindings::run_add_fields_to_form(app, surface, target),
    }
}

/// Whether "..." of property `path` (of `kind`) of `target` opens one of
/// these editors.
pub fn handles_property(app: &App, target: ComponentId, path: &str, kind: PropKind) -> bool {
    match (kind, path.to_ascii_lowercase().as_str()) {
        (PropKind::Collection, "fielddefs") => is_mem_data_set(app, target),
        (PropKind::Collection, "params") => is_query(app, target),
        (PropKind::Strings, "sql") => is_query(app, target),
        (PropKind::Strings, "script") => is_script(app, target),
        (PropKind::Str, "masterfields") => is_data_set(app, target),
        _ => false,
    }
}

/// "..." of property `path` of `target` (see [`handles_property`]); a line
/// for the status bar.
pub fn property_editor(
    app: &mut App,
    surface: ComponentId,
    root: ComponentId,
    target: ComponentId,
    path: &str,
) -> Option<String> {
    match path.to_ascii_lowercase().as_str() {
        "fielddefs" => run_verb(app, surface, root, target, DataVerb::FieldDefsEditor),
        "params" => run_verb(app, surface, root, target, DataVerb::ParamsEditor),
        "sql" => run_verb(app, surface, root, target, DataVerb::SqlEditor),
        "script" => run_verb(app, surface, root, target, DataVerb::ScriptEditor),
        "masterfields" => master_fields_editor(app, surface, root, target),
        _ => None,
    }
}

// ---- several changes, one undo step ------------------------------------------

/// Sets the properties `values` of `id` (paths) as one undo step; nothing
/// changes if one fails.
pub fn set_values(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    values: Vec<(String, Value)>,
) -> Result<(), String> {
    s.checkpoint(app);
    for (path, v) in values {
        let r = app
            .get_dyn_mut(id)
            .ok_or_else(|| "component vanished".to_string())
            .and_then(|c| c.set_path(&path, v).map_err(|e| e.to_string()));
        if let Err(e) = r {
            if let Some(before) = s.drop_checkpoint() {
                let _ = s.restore(app, &before);
            }
            return Err(e);
        }
    }
    s.after_change(app);
    Ok(())
}

/// `base1`, `base2`, ...: the first not in `taken`.
pub fn unique_name(taken: &[String], base: &str) -> String {
    (1..)
        .map(|n| format!("{base}{n}"))
        .find(|c| !taken.iter().any(|t| t.eq_ignore_ascii_case(c)))
        .unwrap_or_default()
}

// ---- FieldDefs ---------------------------------------------------------------

/// Add: a new text field definition (`Field1`, ...); its index.
pub fn add_field_def(
    app: &mut App,
    s: &mut DesignSurface,
    ds: ComponentId,
) -> Result<usize, String> {
    let taken = fe::field_names(app, ds, Kind::FieldDefs);
    let mut d = FieldDef::new(&unique_name(&taken, "Field"), FieldType::String);
    d.size = 20;
    fe::add_item(app, s, ds, Kind::FieldDefs, fe::streamed(d))
}

/// Splits a CSV line at `sep` (double quotes group, `""` is a quote).
fn split_csv(line: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).collect()
}

/// Field definitions of CSV text: the header names them, the values give
/// their types (whole numbers, numbers, `true`/`false`, else text sized
/// to the longest value).  The separator is `,`, `;` or a tab, whichever
/// the header has most of.
pub fn infer_csv_defs(text: &str) -> Result<Vec<FieldDef>, String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let head = lines.next().ok_or("the file is empty")?;
    let sep = [',', ';', '\t']
        .into_iter()
        .max_by_key(|s| head.matches(*s).count())
        .unwrap_or(',');
    let names = split_csv(head.trim_start_matches('\u{feff}'), sep);
    let rows: Vec<Vec<String>> = lines.take(1000).map(|l| split_csv(l, sep)).collect();
    Ok(names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let values: Vec<&str> = rows
                .iter()
                .filter_map(|r| r.get(i))
                .map(String::as_str)
                .filter(|v| !v.is_empty())
                .collect();
            let name = if n.is_empty() {
                format!("Field{}", i + 1)
            } else {
                n.clone()
            };
            let t = if values.is_empty() {
                FieldType::String
            } else if values.iter().all(|v| v.parse::<i64>().is_ok()) {
                FieldType::Integer
            } else if values.iter().all(|v| v.parse::<f64>().is_ok()) {
                FieldType::Float
            } else if values
                .iter()
                .all(|v| v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("false"))
            {
                FieldType::Boolean
            } else {
                FieldType::String
            };
            let mut d = FieldDef::new(&name, t);
            if t == FieldType::String {
                d.size = values
                    .iter()
                    .map(|v| v.chars().count())
                    .max()
                    .unwrap_or(0)
                    .max(20) as i32;
            }
            d
        })
        .collect())
}

/// The field definitions of a data file: CSV (`.csv`, `.tsv`, `.txt`), or
/// what `MemDataSet.LoadFromFile` reads (its JSON or binary form, or a
/// JSON array of objects).
pub fn field_defs_from_file(path: &str) -> Result<Vec<FieldDef>, String> {
    let ext = std::path::Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "csv" | "tsv" | "txt") {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        return infer_csv_defs(&text);
    }
    let mut m = MemDataSet::default();
    m.load_from_file(path)?;
    Ok(m.field_defs.iter().cloned().collect())
}

/// Load from File...: `FieldDefs` from a data file; how many.
pub fn load_field_defs(
    app: &mut App,
    s: &mut DesignSurface,
    ds: ComponentId,
    path: &str,
) -> Result<usize, String> {
    let defs = field_defs_from_file(path)?;
    if defs.is_empty() {
        return Err(format!("{path} has no fields"));
    }
    let n = defs.len();
    fe::store(
        app,
        s,
        ds,
        Kind::FieldDefs,
        defs.into_iter().map(fe::streamed).collect(),
    )?;
    Ok(n)
}

/// Create DataSet: `Active := True` (one undo step) and opened now with
/// the `FieldDefs`; how many fields.
pub fn create_data_set(
    app: &mut App,
    s: &mut DesignSurface,
    ds: ComponentId,
) -> Result<usize, String> {
    let n = fe::field_names(app, ds, Kind::FieldDefs)
        .iter()
        .filter(|n| !n.trim().is_empty())
        .count();
    if n == 0 {
        return Err("FieldDefs is empty: add field definitions first.".into());
    }
    s.set_property(app, ds, "Active", "True")?;
    fe::reopen(app, ds).map_err(|e| format!("The dataset did not open: {e}"))?;
    Ok(n)
}

// ---- Params ------------------------------------------------------------------

/// The `SQL` of query `q` as one text.
pub fn sql_text(app: &App, q: ComponentId) -> String {
    app.get_dyn(q)
        .and_then(|c| c.get_prop(sql_prop(app, q)))
        .and_then(|v| v.as_list())
        .unwrap_or_default()
        .join("\n")
}

/// The `:name` parameters of query `q`'s SQL.
pub fn sql_param_names(app: &App, q: ComponentId) -> Vec<String> {
    ccl::db::params::param_names(&sql_text(app, q))
}

/// Refresh from SQL: one parameter per `:name` of the SQL, in order, the
/// ones there were keeping their type and value; how many.
pub fn refresh_params(
    app: &mut App,
    s: &mut DesignSurface,
    q: ComponentId,
) -> Result<usize, String> {
    let old = items(app, q, Kind::Params);
    let new: Vec<Vec<(String, Value)>> = sql_param_names(app, q)
        .iter()
        .map(|n| {
            old.iter()
                .find(|it| fe::text(it, "Name").eq_ignore_ascii_case(n))
                .cloned()
                .unwrap_or_else(|| fe::streamed(Param::new(n)))
        })
        .collect();
    let n = new.len();
    fe::store(app, s, q, Kind::Params, new)?;
    Ok(n)
}

/// Add: a new parameter (`Param1`, ...); its index.
pub fn add_param(app: &mut App, s: &mut DesignSurface, q: ComponentId) -> Result<usize, String> {
    let taken = fe::field_names(app, q, Kind::Params);
    fe::add_item(
        app,
        s,
        q,
        Kind::Params,
        fe::streamed(Param::new(&unique_name(&taken, "Param"))),
    )
}

// ---- New Field ---------------------------------------------------------------

/// What the New Field dialog asks.
#[derive(Clone, Debug, PartialEq)]
pub struct NewField {
    pub name: String,
    pub data_type: FieldType,
    /// A text field's size (kept in a `MemDataSet`'s field definition).
    pub size: i32,
    pub origin: FieldOrigin,
    /// A lookup field: this dataset's `KeyFields` matched with
    /// `LookupKeyFields` of `LookupDataSet`, showing `LookupResultField`.
    pub key_fields: String,
    pub lookup_data_set: String,
    pub lookup_key_fields: String,
    pub lookup_result_field: String,
}

impl Default for NewField {
    fn default() -> Self {
        NewField {
            name: String::new(),
            data_type: FieldType::String,
            size: 0,
            origin: FieldOrigin::Data,
            key_fields: String::new(),
            lookup_data_set: String::new(),
            lookup_key_fields: String::new(),
            lookup_result_field: String::new(),
        }
    }
}

/// The persistent field `nf` describes, or why it cannot be made.
pub fn new_field_item(nf: &NewField) -> Result<PersistentField, String> {
    let name = nf.name.trim();
    if name.is_empty() {
        return Err("Enter the field's Name.".into());
    }
    let numeric = nf.data_type.kind().is_numeric();
    let mut f = match nf.origin {
        FieldOrigin::Data => PersistentField::for_field(&Field::new(name, nf.data_type.kind())),
        FieldOrigin::Calculated => {
            if nf.data_type == FieldType::Unknown {
                return Err("Pick the calculated field's Type.".into());
            }
            PersistentField::calculated(name, nf.data_type)
        }
        FieldOrigin::Lookup => {
            let parts = [
                &nf.key_fields,
                &nf.lookup_data_set,
                &nf.lookup_key_fields,
                &nf.lookup_result_field,
            ];
            if parts.iter().any(|p| p.trim().is_empty()) {
                return Err(
                    "A lookup field needs its Key Fields, Dataset, Lookup Keys and Result Field."
                        .into(),
                );
            }
            if split_names(&nf.key_fields).len() != split_names(&nf.lookup_key_fields).len() {
                return Err("Key Fields and Lookup Keys name as many fields.".into());
            }
            let mut f = PersistentField::lookup(
                name,
                nf.lookup_data_set.trim(),
                nf.key_fields.trim(),
                nf.lookup_key_fields.trim(),
                nf.lookup_result_field.trim(),
            );
            f.ext.data_type = if nf.data_type == FieldType::Unknown {
                FieldType::String
            } else {
                nf.data_type
            };
            f
        }
    };
    if numeric {
        f.alignment = Alignment::RightJustify;
    }
    Ok(f)
}

fn split_names(s: &str) -> Vec<&str> {
    s.split(';')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect()
}

/// New Field...: adds the field `nf` to dataset `ds`'s persistent fields
/// (one undo step); its index.  A dataset without persistent fields gets
/// all of its fields first (a dataset with persistent fields shows only
/// those); a data field of a `MemDataSet` also gets its field definition.
pub fn add_new_field(
    app: &mut App,
    s: &mut DesignSurface,
    ds: ComponentId,
    nf: &NewField,
) -> Result<usize, String> {
    let f = new_field_item(nf)?;
    let mut list = items(app, ds, Kind::Fields);
    let name = f.field_name.clone();
    if list
        .iter()
        .any(|it| fe::text(it, "FieldName").eq_ignore_ascii_case(&name))
    {
        return Err(format!("{} already has a field {name}.", name_of(app, ds)));
    }
    if list.is_empty()
        && let Ok(fields) = fe::storage_fields(app, ds)
    {
        list.extend(
            fields
                .iter()
                .filter(|x| !x.name.eq_ignore_ascii_case(&name))
                .map(|x| fe::streamed(PersistentField::for_field(x))),
        );
    }
    list.push(fe::streamed(f));
    let index = list.len() - 1;
    let mut values = vec![("Fields".to_string(), Value::Items(list))];
    if nf.origin == FieldOrigin::Data && is_mem_data_set(app, ds) {
        let mut defs = items(app, ds, Kind::FieldDefs);
        if !defs
            .iter()
            .any(|d| fe::text(d, "Name").eq_ignore_ascii_case(&name))
        {
            let mut d = FieldDef::new(
                &name,
                if nf.data_type == FieldType::Unknown {
                    FieldType::String
                } else {
                    nf.data_type
                },
            );
            d.size = nf.size.max(0);
            defs.push(fe::streamed(d));
            values.push(("FieldDefs".to_string(), Value::Items(defs)));
        }
    }
    set_values(app, s, ds, values)?;
    Ok(index)
}

/// The named datasets of form `root`, but `except`.
pub fn data_set_names(app: &App, root: ComponentId, except: Option<ComponentId>) -> Vec<String> {
    app.registry
        .owned_by(root)
        .into_iter()
        .filter(|id| Some(*id) != except && is_data_set(app, *id))
        .map(|id| name_of(app, id))
        .filter(|n| !n.is_empty())
        .collect()
}

/// The fields of dataset `ds`: its storage's (read when closed), then its
/// calculated and lookup fields.
pub fn fields_of(app: &App, ds: ComponentId) -> Vec<String> {
    let mut names: Vec<String> = fe::storage_fields(app, ds)
        .map(|f| f.into_iter().map(|f| f.name).collect())
        .unwrap_or_default();
    for it in items(app, ds, Kind::Fields) {
        let n = fe::text(&it, "FieldName");
        if fe::origin(&it) != "fkData" && !names.iter().any(|m| m.eq_ignore_ascii_case(&n)) {
            names.push(n);
        }
    }
    names
}

fn find_named(app: &App, root: ComponentId, name: &str) -> Option<ComponentId> {
    let name = name.trim();
    if name.is_empty() {
        None
    } else {
        app.find_component(root, name)
    }
}

// ---- Object Inspector drop-downs ---------------------------------------------------

/// Whether a text property named `leaf` is picked from a list of fields or
/// datasets (see [`field_candidates`]).
pub fn is_field_pick(leaf: &str) -> bool {
    [
        "KeyField",
        "ListField",
        "LookupDataSet",
        "KeyFields",
        "LookupKeyFields",
        "LookupResultField",
        "IndexFieldNames",
        "TableName",
        "DataSourceName",
    ]
    .iter()
    .any(|n| leaf.eq_ignore_ascii_case(n))
}

/// The drop-down of property `path` of `target` (on form `root`): the
/// fields of a lookup control's `ListSource` (`KeyField`, `ListField`),
/// the datasets of the form (`Fields[i].LookupDataSet`), the dataset's
/// own fields (`KeyFields`, `IndexFieldNames`), the lookup dataset's
/// (`LookupKeyFields`, `LookupResultField`).  `None`: not such a property.
pub fn field_candidates(
    app: &App,
    root: ComponentId,
    target: ComponentId,
    path: &str,
) -> Option<Vec<String>> {
    let (prefix, leaf) = match path.rsplit_once('.') {
        Some((p, l)) => (Some(p), l),
        None => (None, path),
    };
    if let Some(names) = server_candidates(app, target, leaf) {
        return Some(names);
    }
    let c = app.get_dyn(target)?;
    match leaf.to_ascii_lowercase().as_str() {
        "keyfield" | "listfield" => {
            let source = match c.get_prop("ListSource") {
                Some(Value::Ref(Some(s))) => s,
                Some(_) => return Some(Vec::new()),
                None => return None,
            };
            Some(ccl::db::schema(app, source))
        }
        "lookupdataset" if prefix.is_some() => Some(data_set_names(app, root, Some(target))),
        "keyfields" if prefix.is_some() => Some(
            fe::storage_fields(app, target)
                .map(|f| f.into_iter().map(|f| f.name).collect())
                .unwrap_or_default(),
        ),
        "indexfieldnames" if c.as_data_set().is_some() => Some(fields_of(app, target)),
        "lookupkeyfields" | "lookupresultfield" => {
            let name = c
                .get_path(&format!("{}.LookupDataSet", prefix?))
                .map(|v| v.to_text())
                .unwrap_or_default();
            Some(
                find_named(app, root, &name)
                    .map(|ds| fields_of(app, ds))
                    .unwrap_or_default(),
            )
        }
        _ => None,
    }
}

// ---- small dialog parts ----------------------------------------------------------

/// A dialog form `w` x `h` with OK and Cancel at the bottom right.
fn dialog_form(app: &mut App, title: &str, w: i32, h: i32) -> ComponentId {
    let f = app.create_form::<Form>();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(w, h);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let me = f.id();
    let cw = app.control(me).map_or(w, |c| c.client_width());
    let ch = app.control(me).map_or(h, |c| c.client_height());
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, cw - 184),
        ("Cancel", ModalResult::Cancel, cw - 92),
    ] {
        let b = app.create_control::<Button>(Some(me), me);
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, ch - 38, 82, 26);
    }
    me
}

fn label(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    text: &str,
    x: i32,
    y: i32,
) -> ComponentId {
    let l = app.create_control::<Label>(Some(form), parent);
    app[l].set_caption(text);
    app[l].ctl_mut().set_bounds(x, y, 120, 17);
    app[l].ctl_mut().set_auto_size(true);
    l.id()
}

fn combo(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    items: Vec<String>,
    text: &str,
    fixed: bool,
    bounds: (i32, i32, i32),
) -> ComponentId {
    let c = app.create_control::<ComboBox>(Some(form), parent);
    let cb = &mut app[c];
    cb.set_style(if fixed {
        ComboBoxStyle::DropDownList
    } else {
        ComboBoxStyle::DropDown
    });
    cb.ctl.set_bounds(bounds.0, bounds.1, bounds.2, 23);
    set_combo(cb, items, text);
    c.id()
}

fn set_combo(cb: &mut ComboBox, items: Vec<String>, text: &str) {
    let i = items.iter().position(|v| v.eq_ignore_ascii_case(text));
    cb.items_mut().set_from_vec(items);
    match i {
        Some(i) => cb.set_item_index(i as i32),
        None => cb.set_text(text),
    }
}

fn combo_text(app: &App, id: ComponentId) -> String {
    app.get::<ComboBox>(id)
        .map(|c| c.text().to_string())
        .unwrap_or_default()
}

fn edit(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    text: &str,
    bounds: (i32, i32, i32),
) -> ComponentId {
    let e = app.create_control::<Edit>(Some(form), parent);
    app[e].set_text(text);
    app[e].ctl.set_bounds(bounds.0, bounds.1, bounds.2, 23);
    e.id()
}

fn edit_text(app: &App, id: ComponentId) -> String {
    app.get::<Edit>(id)
        .map(|e| e.text().to_string())
        .unwrap_or_default()
}

fn button(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    caption: &str,
    bounds: (i32, i32, i32),
) -> ComponentId {
    let b = app.create_control::<Button>(Some(form), parent);
    app[b].ctl.set_caption(caption);
    app[b].ctl.set_bounds(bounds.0, bounds.1, bounds.2, 26);
    b.id()
}

fn group(app: &mut App, form: ComponentId, caption: &str, bounds: Rect) -> ComponentId {
    let g = app.create_control::<GroupBox>(Some(form), form);
    app[g].set_caption(caption);
    app[g].ctl_mut().set_bounds_rect(bounds);
    g.id()
}

/// An Open dialog: a file, or `None`.
pub fn pick_file(app: &mut App, title: &str, filter: &str, current: &str) -> Option<String> {
    let dlg = app.create::<OpenDialog>(None);
    {
        let d = &mut app[dlg].dlg;
        d.title = title.into();
        d.filter = filter.into();
        // A database need not exist yet.
        d.options = Default::default();
        d.file_name = current.into();
    }
    let r = app
        .with_taken_as::<OpenDialog, _>(dlg, |app, d| {
            d.execute(app).then(|| d.dlg.file_name.clone())
        })
        .flatten();
    app.destroy(dlg);
    r
}

// ---- the New Field dialog -------------------------------------------------------

/// Delphi's New Field dialog for dataset `ds` of form `root`: the field,
/// or `None` when canceled.
pub fn new_field_dialog(app: &mut App, root: ComponentId, ds: ComponentId) -> Option<NewField> {
    let me = dialog_form(app, &format!("New Field - {}", name_of(app, ds)), 460, 350);
    let types: Vec<String> = <FieldType as ccl::types::EnumValue>::ALL
        .iter()
        .filter(|t| **t != FieldType::Unknown)
        .map(|t| ccl::types::EnumValue::ident(*t).to_string())
        .collect();
    let props = group(app, me, "Field properties", Rect::bounds(8, 6, 436, 90));
    label(app, me, props, "&Name:", 12, 12);
    let name = edit(app, me, props, "", (70, 8, 140));
    label(app, me, props, "&Type:", 226, 12);
    let ty = combo(app, me, props, types, "ftString", true, (276, 8, 146));
    label(app, me, props, "&Size:", 12, 42);
    let size = edit(app, me, props, "0", (70, 38, 60));
    let kinds = group(app, me, "Field type", Rect::bounds(8, 102, 436, 54));
    let mut radios = Vec::new();
    for (i, caption) in ["&Data", "&Calculated", "&Lookup"].into_iter().enumerate() {
        let r = app.create_control::<RadioButton>(Some(me), kinds);
        app[r].set_caption(caption);
        app[r].ctl_mut().set_bounds(12 + i as i32 * 130, 8, 110, 20);
        app[r].set_checked(i == 0);
        radios.push(r.id());
    }
    let look = group(app, me, "Lookup definition", Rect::bounds(8, 162, 436, 90));
    let own = fe::storage_fields(app, ds)
        .map(|f| f.into_iter().map(|f| f.name).collect())
        .unwrap_or_default();
    label(app, me, look, "&Key Fields:", 12, 12);
    let key = combo(app, me, look, own, "", false, (90, 8, 120));
    label(app, me, look, "D&ataset:", 226, 12);
    let set = combo(
        app,
        me,
        look,
        data_set_names(app, root, Some(ds)),
        "",
        true,
        (302, 8, 120),
    );
    label(app, me, look, "Look&up Keys:", 12, 42);
    let lkey = combo(app, me, look, Vec::new(), "", false, (90, 38, 120));
    label(app, me, look, "&Result Field:", 226, 42);
    let result = combo(app, me, look, Vec::new(), "", true, (302, 38, 120));
    // The lookup part is for lookup fields; the lookup dataset's fields
    // follow the dataset picked.
    let lookup_controls = [key, set, lkey, result];
    let lookup_radio = radios[2];
    let enable = move |app: &mut App| {
        let on = app
            .get::<RadioButton>(lookup_radio)
            .is_some_and(RadioButton::checked);
        for c in lookup_controls {
            if let Some(c) = app.control_mut(c) {
                c.ctl_mut().set_enabled(on);
            }
        }
    };
    for r in radios.clone() {
        app.get_mut::<RadioButton>(r)
            .unwrap()
            .on_change
            .set(move |app, sender, _| {
                let id = sender.base().id();
                let enable = enable;
                app.defer_until_back(id, move |app| enable(app));
            });
    }
    app.get_mut::<ComboBox>(set)
        .unwrap()
        .on_change
        .set(move |app, sender, _| {
            let id = sender.base().id();
            app.defer_until_back(id, move |app| {
                let fields = find_named(app, root, &combo_text(app, set))
                    .map(|d| fields_of(app, d))
                    .unwrap_or_default();
                for c in [lkey, result] {
                    if let Some(cb) = app.get_mut::<ComboBox>(c) {
                        set_combo(cb, fields.clone(), "");
                    }
                }
            });
        });
    enable(app);
    app.sync();
    app.set_focus(name);
    loop {
        if app.show_modal(me) != ModalResult::Ok {
            app.destroy(me);
            return None;
        }
        let origin = match radios
            .iter()
            .position(|r| app.get::<RadioButton>(*r).is_some_and(RadioButton::checked))
        {
            Some(1) => FieldOrigin::Calculated,
            Some(2) => FieldOrigin::Lookup,
            _ => FieldOrigin::Data,
        };
        let nf = NewField {
            name: edit_text(app, name),
            data_type: <FieldType as ccl::types::EnumValue>::from_ident(&combo_text(app, ty))
                .unwrap_or(FieldType::String),
            size: edit_text(app, size).trim().parse().unwrap_or(0),
            origin,
            key_fields: combo_text(app, key),
            lookup_data_set: combo_text(app, set),
            lookup_key_fields: combo_text(app, lkey),
            lookup_result_field: combo_text(app, result),
        };
        match new_field_item(&nf) {
            Ok(_) => {
                app.destroy(me);
                return Some(nf);
            }
            Err(e) => app.show_message(&e),
        }
    }
}

// ---- the Field Link Designer --------------------------------------------------------

/// `MasterFields` as (detail field, master field) pairs: `id` or
/// `detail=master`, separated by `;`.
pub fn parse_links(s: &str) -> Vec<(String, String)> {
    s.split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((d, m)) => (d.trim().to_string(), m.trim().to_string()),
            None => (p.to_string(), p.to_string()),
        })
        .collect()
}

/// [`parse_links`] back: a field linked to its namesake is named once.
pub fn format_links(links: &[(String, String)]) -> String {
    links
        .iter()
        .map(|(d, m)| {
            if d.eq_ignore_ascii_case(m) {
                d.clone()
            } else {
                format!("{d}={m}")
            }
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// The dataset of `ds`'s `MasterSource`.
pub fn master_data_set(app: &App, ds: ComponentId) -> Option<ComponentId> {
    match app.get_dyn(ds)?.get_prop("MasterSource") {
        Some(Value::Ref(Some(src))) => ccl::db::source_data_set(app, src),
        _ => None,
    }
}

/// "..." of `MasterFields`: the Field Link Designer.
fn master_fields_editor(
    app: &mut App,
    surface: ComponentId,
    _root: ComponentId,
    ds: ComponentId,
) -> Option<String> {
    let Some(master) = master_data_set(app, ds) else {
        app.show_message("Set MasterSource first (to a data source whose DataSet is the master).");
        return Some("MasterFields: set MasterSource first.".into());
    };
    let current = app
        .get_dyn(ds)
        .and_then(|c| c.get_prop("MasterFields"))
        .map(|v| v.to_text())
        .unwrap_or_default();
    let detail = fields_of(app, ds);
    let masters = fields_of(app, master);
    let title = format!("Field Link Designer - {}", name_of(app, ds));
    let links = field_link_dialog(app, &title, detail, masters, &current)?;
    if links == current {
        return None;
    }
    match app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, ds, "MasterFields", &links)
    })? {
        Ok(()) => Some(format!("MasterFields = {links}")),
        Err(e) => Some(format!("MasterFields: {e}")),
    }
}

/// Delphi's Field Link Designer: detail and master fields paired into
/// joins; the new `MasterFields`, or `None` when canceled.
pub fn field_link_dialog(
    app: &mut App,
    title: &str,
    detail: Vec<String>,
    master: Vec<String>,
    current: &str,
) -> Option<String> {
    let me = dialog_form(app, title, 540, 400);
    label(app, me, me, "D&etail Fields", 12, 10);
    let dl = app.create_control::<ListBox>(Some(me), me);
    app[dl].ctl.set_bounds(12, 30, 190, 150);
    app[dl].items_mut().set_from_vec(detail);
    label(app, me, me, "&Master Fields", 322, 10);
    let ml = app.create_control::<ListBox>(Some(me), me);
    app[ml].ctl.set_bounds(322, 30, 190, 150);
    app[ml].items_mut().set_from_vec(master);
    let add = button(app, me, me, "&Add", (212, 90, 100));
    label(app, me, me, "&Joined Fields", 12, 190);
    let jl = app.create_control::<ListBox>(Some(me), me);
    app[jl].ctl.set_bounds(12, 210, 390, 104);
    use super::iconbar::{self, tool};
    let jbar = iconbar::icon_bar(
        app,
        me,
        me,
        "Joins",
        vec![
            tool(
                "delete",
                "trash",
                "Delete Join",
                "",
                "remove the selected join",
            ),
            tool("clear", "eraser", "Clear Joins", "", "remove every join"),
        ],
    );
    jbar.place(app, Rect::bounds(412, 208, jbar.width, 30));
    let del = jbar
        .button(app, "delete")
        .expect("joins tool")
        .typed::<ccl::comctrls::ToolButton>();
    let clear = jbar
        .button(app, "clear")
        .expect("joins tool")
        .typed::<ccl::comctrls::ToolButton>();
    let links = Rc::new(RefCell::new(parse_links(current)));
    let (dl, ml, jl) = (dl.id(), ml.id(), jl.id());
    let show = {
        let links = links.clone();
        Rc::new(move |app: &mut App| {
            let lines: Vec<String> = links
                .borrow()
                .iter()
                .map(|(d, m)| format!("{d} -> {m}"))
                .collect();
            if let Some(l) = app.get_mut::<ListBox>(jl) {
                l.items_mut().set_from_vec(lines);
            }
        })
    };
    show(app);
    let picked = |app: &App, l: ComponentId| {
        app.get::<ListBox>(l).and_then(|l| {
            usize::try_from(l.item_index())
                .ok()
                .and_then(|i| l.items().as_slice().get(i).cloned())
        })
    };
    {
        let (links, show) = (links.clone(), show.clone());
        app.get_mut::<Button>(add)
            .unwrap()
            .ctl
            .on_click
            .set(move |app, _, _| {
                let (Some(d), Some(m)) = (picked(app, dl), picked(app, ml)) else {
                    return app.show_message("Pick a detail field and a master field.");
                };
                links.borrow_mut().push((d, m));
                show(app);
            });
    }
    {
        let (links, show) = (links.clone(), show.clone());
        app[del].ctl.on_click.set(move |app, _, _| {
            let i = app.get::<ListBox>(jl).map_or(-1, |l| l.item_index());
            if let Ok(i) = usize::try_from(i)
                && i < links.borrow().len()
            {
                links.borrow_mut().remove(i);
                show(app);
            }
        });
    }
    {
        let (links, show) = (links.clone(), show.clone());
        app[clear].ctl.on_click.set(move |app, _, _| {
            links.borrow_mut().clear();
            show(app);
        });
    }
    app.sync();
    let r = app.show_modal(me);
    app.destroy(me);
    (r == ModalResult::Ok).then(|| format_links(&links.borrow()))
}

// ---- Fields from the query -----------------------------------------------------------

/// Makes the persistent Fields of query dataset `target` from the columns its SQL gives: the query
/// is opened on a copy for one row, new fields get labels, the ones there keep what the user set,
/// columns that are gone go (calculated and lookup fields stay).  One undo step; how many fields
/// the dataset has.
pub fn fields_from_query(
    app: &mut App,
    s: &mut DesignSurface,
    target: ComponentId,
) -> Result<usize, String> {
    let sql: Vec<String> = app
        .get_dyn(target)
        .and_then(|c| c.get_prop("SQL"))
        .and_then(|v| v.as_list())
        .unwrap_or_default();
    if sql.iter().all(|l| l.trim().is_empty()) {
        return Err("the query has no SQL yet".into());
    }
    let owner = s.ctl.base.id();
    let limited = super::dbmodule::preview_sql(&sql, 1);
    let copy = match test_query(app, owner, target, &limited) {
        Ok(c) => c,
        Err(_) if limited != sql => test_query(app, owner, target, &sql)?,
        Err(e) => return Err(e),
    };
    let cols: Vec<Field> = ccl::db::data_set(app, copy)
        .map(|c| c.fields().to_vec())
        .unwrap_or_default();
    app.destroy(copy);
    if cols.is_empty() {
        return Err("the query gives no columns".into());
    }
    let existing = items(app, target, Kind::Fields);
    let fields = super::dbmodule::fields_for_result(&existing, &cols);
    let n = fields.len();
    set_values(
        app,
        s,
        target,
        vec![("Fields".to_string(), Value::Items(fields))],
    )?;
    Ok(n)
}

// ---- the SQL editor ----------------------------------------------------------------

/// A query the SQL editor hands to the Query Editor (the IDE opens it once the dialog is gone).
pub struct VisualRequest {
    pub surface: ComponentId,
    pub target: ComponentId,
    pub name: String,
    pub sql: String,
    pub schema: ccl::db::schema::Schema,
    pub spec: Option<super::dbmodule::ConnectionSpec>,
}

thread_local! {
    static VISUAL: RefCell<Option<VisualRequest>> = const { RefCell::new(None) };
}

/// The request the SQL editor left for the Query Editor, if any.
pub fn take_visual_request() -> Option<VisualRequest> {
    VISUAL.with(|v| v.borrow_mut().take())
}

/// Opens a copy of query `q` (owned by `owner`) with `sql` as its SQL:
/// the copy, open, or why it does not open (the copy is gone then).
pub fn test_query(
    app: &mut App,
    owner: ComponentId,
    q: ComponentId,
    sql: &[String],
) -> Result<ComponentId, String> {
    let copy = fe::copy_data_set(app, owner, q)?;
    if let Some(c) = app.get_dyn_mut(copy) {
        let _ = c.set_prop("SQL", Value::List(sql.to_vec()));
    }
    match app.open_data_set(copy) {
        Ok(()) => Ok(copy),
        Err(e) => {
            app.destroy(copy);
            Err(e)
        }
    }
}

/// Runs `script`'s statements on a copy of `SQLScript` `id` (its
/// `DataBase`); how many ran.
pub fn run_script(app: &mut App, id: ComponentId, script: &[String]) -> Result<usize, String> {
    let mut copy = app
        .classes
        .construct("SQLScript")
        .ok_or("no SQLScript class")?;
    {
        let src = app.get_dyn(id).ok_or("no script")?;
        copy.assign_from(src.as_component() as &dyn ccl::reflect::Reflect);
    }
    copy.base_mut().name = String::new();
    let _ = copy.set_prop("Script", Value::List(script.to_vec()));
    let copy = app.insert_boxed(copy, None);
    let r = app
        .with_taken_as::<SQLScript, _>(copy, |app, s| s.execute(app))
        .unwrap_or_else(|| Err("the script is busy".into()));
    app.destroy(copy);
    r
}

/// A multi-statement `SQLScript` handed to the SQL script editor (the IDE opens it once the verb is done).
pub struct ScriptRequest {
    pub surface: ComponentId,
    pub target: ComponentId,
    pub name: String,
    pub text: String,
    pub spec: Option<super::dbmodule::ConnectionSpec>,
}

thread_local! {
    static SCRIPT: RefCell<Option<ScriptRequest>> = const { RefCell::new(None) };
}

/// The request the Script editor left for the SQL script editor, if any.
pub fn take_script_request() -> Option<ScriptRequest> {
    SCRIPT.with(|v| v.borrow_mut().take())
}

/// The property that holds the SQL of `target`: `SQL` of a query, `Script` of an `SQLScript`.
pub fn sql_prop(app: &App, target: ComponentId) -> &'static str {
    if app
        .get_dyn(target)
        .is_some_and(|c| c.prop_info("SQL").is_some())
    {
        "SQL"
    } else {
        "Script"
    }
}

/// The connection component of a query (`Connection`) or a script (`DataBase`).
fn connection_of(app: &App, target: ComponentId) -> Option<ComponentId> {
    let c = app.get_dyn(target)?;
    ["Connection", "DataBase", "Database"]
        .iter()
        .find_map(|p| c.get_prop(p).and_then(|v| v.as_ref().flatten()))
}

/// "SQL Editor..." of a query and "Script Editor..." of an `SQLScript`: there is no dialog.  A
/// query, and a script of one statement, open in the Query Editor tab (the visual builder with
/// its SQL pane and results), linked to the property; a script of several statements opens in the
/// SQL script editor, whose text is written back to the `Script` as it changes.  The IDE opens
/// the tab once this returns (`take_visual_request`, `take_script_request`).
pub fn request_sql_editor(
    app: &mut App,
    surface: ComponentId,
    root: ComponentId,
    target: ComponentId,
    prop: &str,
) -> Option<String> {
    let _ = root;
    let name = name_of(app, target);
    let ctx = super::sql_assist::context_of(app, connection_of(app, target));
    let sql = sql_text(app, target);
    if prop.eq_ignore_ascii_case("Script") && crate::sqlrun::split::split(&sql).len() > 1 {
        SCRIPT.with(|v| {
            *v.borrow_mut() = Some(ScriptRequest {
                surface,
                target,
                name,
                text: sql,
                spec: ctx.spec,
            })
        });
        return None;
    }
    VISUAL.with(|v| {
        *v.borrow_mut() = Some(VisualRequest {
            surface,
            target,
            name,
            sql,
            schema: ctx.schema,
            spec: ctx.spec,
        })
    });
    None
}

// ---- the Connection Editor ------------------------------------------------------------

/// Connects a new connection of `class` to `database` with `params` (and
/// disconnects): `Ok` when it can.
pub fn test_connection(
    app: &mut App,
    class: &str,
    database: &str,
    params: &[String],
) -> Result<(), String> {
    let mut c = app
        .classes
        .construct(class)
        .ok_or_else(|| format!("unknown class {class}"))?;
    let _ = c.set_prop("DatabaseName", Value::Str(database.into()));
    let _ = c.set_prop("Params", Value::List(params.to_vec()));
    let id = app.insert_boxed(c, None);
    let r = ccl::db::transaction::connect(app, id);
    let _ = ccl::db::transaction::disconnect(app, id);
    app.destroy(id);
    r
}

/// The components of form `root` on connection `conn`: those whose
/// `DataBase` is it (transactions, scripts), and those whose `Connection`
/// is it (datasets).
pub fn users_of(app: &App, root: ComponentId, conn: ComponentId) -> (Vec<String>, Vec<String>) {
    let mut by_database = Vec::new();
    let mut by_connection = Vec::new();
    for id in app.registry.owned_by(root) {
        let Some(c) = app.get_dyn(id) else { continue };
        if c.get_prop("DataBase") == Some(Value::Ref(Some(conn))) {
            by_database.push(c.name().to_string());
        }
        if c.get_prop("Connection") == Some(Value::Ref(Some(conn))) {
            by_connection.push(c.name().to_string());
        }
    }
    (by_database, by_connection)
}

/// New Transaction: an `SQLTransaction` on connection `conn`, beside it
/// (one undo step); its name.
pub fn new_transaction(
    app: &mut App,
    s: &mut DesignSurface,
    conn: ComponentId,
) -> Result<String, String> {
    let p = app
        .get_dyn(conn)
        .map(|c| c.base().design_position())
        .unwrap_or_default();
    let Some(id) = s.add_component(app, "SQLTransaction", Point::new(p.x + 40, p.y)) else {
        return Err(s
            .designer
            .last_error
            .clone()
            .unwrap_or_else(|| "SQLTransaction could not be added".into()));
    };
    let conn_name = name_of(app, conn);
    let conn = app.find_component(s.root(), &conn_name).unwrap_or(conn);
    if let Err(e) = s.set_property_value(app, id, "DataBase", Value::Ref(Some(conn))) {
        // Takes the add back without making it a redo step.
        if let Some(before) = s.drop_checkpoint() {
            let _ = s.restore(app, &before);
        }
        return Err(e);
    }
    // Added and wired: one step.
    s.drop_checkpoint();
    Ok(name_of(app, id))
}

/// The Connection Editor of `SQLiteConnection`
/// `target`: its database file, `Params`, Test Connection, and the
/// transactions on it.
pub fn connection_editor_dialog(
    app: &mut App,
    surface: ComponentId,
    root: ComponentId,
    target: ComponentId,
) -> Option<String> {
    let name = name_of(app, target);
    let class = app
        .get_dyn(target)
        .map(|c| c.class_name())
        .unwrap_or_default();
    if is_server_connection(class) {
        return server_connection_editor_dialog(app, surface, root, target);
    }
    let get = |app: &App, p: &str| app.get_dyn(target).and_then(|c| c.get_prop(p));
    let database = get(app, "DatabaseName")
        .map(|v| v.to_text())
        .unwrap_or_default();
    let params = get(app, "Params")
        .and_then(|v| v.as_list())
        .unwrap_or_default();
    let me = dialog_form(
        app,
        &format!("{name} - Connection Editor ({class})"),
        520,
        470,
    );
    label(
        app,
        me,
        me,
        "&Database file (empty: a database in memory):",
        12,
        12,
    );
    let db = edit(app, me, me, &database, (12, 32, 410));
    let browse = button(app, me, me, "...", (428, 31, 34));
    label(app, me, me, "&Params (name=value per line):", 12, 66);
    let memo = app.create_control::<Memo>(Some(me), me);
    app[memo].ctl.set_bounds(12, 86, 450, 70);
    app[memo].lines_mut().set_from_vec(params.clone());
    let test = button(app, me, me, "&Test Connection", (12, 166, 130));
    let result = label(app, me, me, "", 152, 171);
    label(app, me, me, "Transactions on it:", 12, 206);
    let tl = app.create_control::<ListBox>(Some(me), me);
    app[tl].ctl.set_bounds(12, 226, 310, 90);
    let add = button(app, me, me, "&New Transaction", (332, 226, 130));
    let used = label(app, me, me, "", 12, 326);
    let (memo, tl) = (memo.id(), tl.id());
    let refresh = {
        let name = name.clone();
        move |app: &mut App| {
            let target = app.find_component(root, &name).unwrap_or(target);
            let (txs, sets) = users_of(app, root, target);
            if let Some(l) = app.get_mut::<ListBox>(tl) {
                l.items_mut().set_from_vec(txs);
            }
            let text = if sets.is_empty() {
                "No dataset uses it yet (set their Connection).".to_string()
            } else {
                format!("Used by: {}", sets.join(", "))
            };
            if let Some(l) = app.get_mut::<Label>(used) {
                l.set_caption(text);
            }
        }
    };
    refresh(app);
    let filter =
        "SQLite databases (*.db;*.sqlite;*.sqlite3)|*.db;*.sqlite;*.sqlite3|All files (*.*)|*.*";
    app.get_mut::<Button>(browse)
        .unwrap()
        .ctl
        .on_click
        .set(move |app, _, _| {
            let now = edit_text(app, db);
            if let Some(file) = pick_file(app, "Database file", filter, &now)
                && let Some(e) = app.get_mut::<Edit>(db)
            {
                e.set_text(file);
            }
        });
    app.get_mut::<Button>(test)
        .unwrap()
        .ctl
        .on_click
        .set(move |app, _, _| {
            let file = edit_text(app, db);
            if !file.trim().is_empty()
                && !std::path::Path::new(file.trim()).exists()
                && app.message_dlg(
                    "Test Connection",
                    &format!("{file} does not exist: connecting creates it.  Connect anyway?"),
                    MsgDlgType::Confirmation,
                    MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                ) != ModalResult::Yes
            {
                return;
            }
            let params = app
                .get::<Memo>(memo)
                .map(|m| m.lines().to_vec())
                .unwrap_or_default();
            let text = match test_connection(app, class, file.trim(), &params) {
                Ok(()) => "Connected.".to_string(),
                Err(e) => format!("Failed: {e}"),
            };
            if let Some(l) = app.get_mut::<Label>(result) {
                l.set_caption(text);
            }
        });
    let status: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    {
        let status = status.clone();
        let name = name.clone();
        app.get_mut::<Button>(add)
            .unwrap()
            .ctl
            .on_click
            .set(move |app, _, _| {
                let conn = app.find_component(root, &name).unwrap_or(target);
                match app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                    new_transaction(app, s, conn)
                }) {
                    Some(Ok(t)) => *status.borrow_mut() = Some(format!("{t} added on {name}.")),
                    Some(Err(e)) => app.show_message(&e),
                    None => {}
                }
                refresh(app);
            });
    }
    app.sync();
    let r = app.show_modal(me);
    let new_db = edit_text(app, db).trim().to_string();
    let new_params = app
        .get::<Memo>(memo)
        .map(|m| m.lines().to_vec())
        .unwrap_or_default();
    app.destroy(me);
    if r == ModalResult::Ok && (new_db != database || new_params != params) {
        let target = app.find_component(root, &name).unwrap_or(target);
        let props = [
            ("DatabaseName".to_string(), new_db),
            ("Params".to_string(), new_params.join("\n")),
        ];
        return match app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.set_properties(app, target, &props)
        })? {
            Ok(()) => Some(format!("{name} edited.")),
            Err(e) => Some(format!("{name}: {e}")),
        };
    }
    status.take()
}

// ---- database server connections -------------------------------------------------

/// `PostgreSQLConnection`, `MySQLConnection`, `ODBCConnection`.
pub fn is_server_connection(class: &str) -> bool {
    matches!(
        class,
        "PostgreSQLConnection" | "MySQLConnection" | "ODBCConnection"
    )
}

/// The names a connection's database lists for its `TableName`
/// drop-downs: `schema.table` where the schema matters, `table` where
/// all tables share one (or it is PostgreSQL's `public`).
pub fn table_names(app: &App, conn: ComponentId) -> Result<Vec<String>, String> {
    let c = ccl::db::transaction::connection(app, conn).ok_or("not a connection")?;
    let schema = ccl::db::engine::schema(c.engine(), &c.engine_params()?)?;
    let one = schema.tables.windows(2).all(|w| w[0].schema == w[1].schema);
    Ok(schema
        .tables
        .iter()
        .map(|t| {
            if one || t.schema.is_empty() || t.schema == "public" || t.schema == "main" {
                t.name.clone()
            } else {
                t.qualified_name()
            }
        })
        .collect())
}

/// A drop-down of a server connection or a table on a connection:
/// `DataSourceName` (the ODBC data sources), `TableName` (the
/// connection's tables).  `None`: not such a property.
pub fn server_candidates(app: &App, target: ComponentId, leaf: &str) -> Option<Vec<String>> {
    let c = app.get_dyn(target)?;
    match leaf.to_ascii_lowercase().as_str() {
        "datasourcename" if c.class_name() == "ODBCConnection" => {
            Some(ccl::db::schema::list(app, target, "dsns").unwrap_or_default())
        }
        "tablename" => match c.get_prop("Connection") {
            Some(Value::Ref(Some(conn))) => Some(table_names(app, conn).unwrap_or_default()),
            _ => Some(Vec::new()),
        },
        _ => None,
    }
}

/// A list to pick from: the name picked, or `None`.
pub fn pick_from_list(
    app: &mut App,
    title: &str,
    items: Vec<String>,
    current: &str,
) -> Option<String> {
    let me = dialog_form(app, title, 340, 360);
    let lb = app.create_control::<ListBox>(Some(me), me);
    app[lb].ctl.set_bounds(12, 12, 300, 260);
    let at = items.iter().position(|i| i.eq_ignore_ascii_case(current));
    app[lb].items_mut().set_from_vec(items.clone());
    if let Some(i) = at {
        app[lb].set_item_index(i as i32);
    }
    let lb = lb.id();
    app.sync();
    let r = app.show_modal(me);
    let picked = app
        .get::<ListBox>(lb)
        .and_then(|l| usize::try_from(l.item_index()).ok())
        .and_then(|i| items.get(i).cloned());
    app.destroy(me);
    if r == ModalResult::Ok { picked } else { None }
}

/// "..." of `DatabaseName` of a PostgreSQL / MySQL connection: the
/// server's databases to pick from (`None`: not such a property, or
/// nothing picked; `Some(Err)`: the server could not be asked).
pub fn database_picker(
    app: &mut App,
    target: ComponentId,
    path: &str,
) -> Option<Result<String, String>> {
    let class = app.get_dyn(target)?.class_name();
    if !matches!(class, "PostgreSQLConnection" | "MySQLConnection")
        || !path.eq_ignore_ascii_case("DatabaseName")
    {
        return None;
    }
    let names = match ccl::db::schema::list(app, target, "databases") {
        Ok(n) => n,
        Err(e) => return Some(Err(e)),
    };
    let current = app
        .get_dyn(target)
        .and_then(|c| c.get_prop("DatabaseName"))
        .map(|v| v.to_text())
        .unwrap_or_default();
    pick_from_list(app, "Databases on the server", names, &current).map(Ok)
}

/// The Connection Editor of a server connection: host, port, database
/// (listed from the server), user, password or its environment variable,
/// TLS; for ODBC the data source (listed from the driver manager) or a
/// connection string.  Test Connection tries them on a copy.
pub fn server_connection_editor_dialog(
    app: &mut App,
    surface: ComponentId,
    root: ComponentId,
    target: ComponentId,
) -> Option<String> {
    let name = name_of(app, target);
    let class = app
        .get_dyn(target)
        .map(|c| c.class_name())
        .unwrap_or_default();
    let odbc = class == "ODBCConnection";
    let fields: &[(&str, &str)] = if odbc {
        &[
            ("DataSourceName", "&Data source (DSN):"),
            ("ConnectionString", "Connection &string:"),
            ("UserName", "&User:"),
            ("Password", "Pass&word:"),
            ("PasswordEnv", "Password from &environment variable:"),
        ]
    } else {
        &[
            ("HostName", "&Host:"),
            ("Port", "P&ort (0: default):"),
            ("DatabaseName", "&Database:"),
            ("UserName", "&User:"),
            ("Password", "Pass&word:"),
            ("PasswordEnv", "Password from &environment variable:"),
            ("SslMode", "&TLS:"),
        ]
    };
    let get = |app: &App, p: &str| {
        app.get_dyn(target)
            .and_then(|c| c.get_prop(p))
            .map(|v| v.to_text())
            .unwrap_or_default()
    };
    let before: Vec<String> = fields.iter().map(|(p, _)| get(app, p)).collect();
    let me = dialog_form(
        app,
        &format!("{name} - Connection Editor ({class})"),
        520,
        110 + 30 * fields.len() as i32,
    );
    let mut inputs = Vec::new();
    for (i, ((prop, caption), now)) in fields.iter().zip(&before).enumerate() {
        let y = 12 + 30 * i as i32;
        label(app, me, me, caption, 12, y + 3);
        let id = match *prop {
            "SslMode" => combo(
                app,
                me,
                me,
                vec![
                    "smDisable".into(),
                    "smPrefer".into(),
                    "smRequire".into(),
                    "smVerifyCa".into(),
                    "smVerifyFull".into(),
                ],
                now,
                true,
                (230, y, 150),
            ),
            "DataSourceName" => combo(
                app,
                me,
                me,
                ccl::db::engine::list("odbc", &[], "dsns").unwrap_or_default(),
                now,
                false,
                (230, y, 270),
            ),
            "DatabaseName" => combo(app, me, me, Vec::new(), now, false, (230, y, 200)),
            _ => edit(app, me, me, now, (230, y, 270)),
        };
        if *prop == "Password"
            && let Some(e) = app.get_mut::<Edit>(id)
        {
            e.set_password_char(Some('*'));
        }
        inputs.push(id);
    }
    let read = |app: &App, inputs: &[ComponentId]| -> Vec<String> {
        inputs
            .iter()
            .map(|&i| {
                if app.get::<ComboBox>(i).is_some() {
                    combo_text(app, i)
                } else {
                    edit_text(app, i)
                }
            })
            .collect()
    };
    // A copy of the connection with what the dialog says.
    let copy = move |app: &mut App, values: &[String]| -> Result<ComponentId, String> {
        let mut c = app
            .classes
            .construct(class)
            .ok_or_else(|| format!("unknown class {class}"))?;
        for ((prop, _), v) in fields.iter().zip(values) {
            let value = match *prop {
                "Port" => Value::Int(v.trim().parse().unwrap_or(0)),
                "SslMode" => Value::Ident(v.clone()),
                _ => Value::Str(v.clone()),
            };
            c.set_prop(prop, value)
                .map_err(|e| format!("{prop}: {e:?}"))?;
        }
        Ok(app.insert_boxed(c, None))
    };
    let bottom = 12 + 30 * fields.len() as i32;
    let test = button(app, me, me, "&Test Connection", (12, bottom, 130));
    let result = label(app, me, me, "", 152, bottom + 5);
    let inputs_t = inputs.clone();
    app.get_mut::<Button>(test)
        .unwrap()
        .ctl
        .on_click
        .set(move |app, _, _| {
            let values = read(app, &inputs_t);
            let text = match copy(app, &values) {
                Ok(id) => {
                    let r = ccl::db::transaction::connect(app, id);
                    let _ = ccl::db::transaction::disconnect(app, id);
                    app.destroy(id);
                    match r {
                        Ok(()) => "Connected.".to_string(),
                        Err(e) => format!("Failed: {e}"),
                    }
                }
                Err(e) => format!("Failed: {e}"),
            };
            if let Some(l) = app.get_mut::<Label>(result) {
                l.set_caption(text);
            }
        });
    if let Some(db_at) = fields.iter().position(|(p, _)| *p == "DatabaseName") {
        let list = button(app, me, me, "&List", (436, 12 + 30 * db_at as i32 - 1, 64));
        let inputs_l = inputs.clone();
        app.get_mut::<Button>(list)
            .unwrap()
            .ctl
            .on_click
            .set(move |app, _, _| {
                let values = read(app, &inputs_l);
                let names = copy(app, &values).and_then(|id| {
                    let r = ccl::db::schema::list(app, id, "databases");
                    app.destroy(id);
                    r
                });
                match names {
                    Ok(names) => {
                        let now = values[db_at].clone();
                        if let Some(cb) = app.get_mut::<ComboBox>(inputs_l[db_at]) {
                            set_combo(cb, names, &now);
                        }
                    }
                    Err(e) => {
                        if let Some(l) = app.get_mut::<Label>(result) {
                            l.set_caption(format!("Failed: {e}"));
                        }
                    }
                }
            });
    }
    app.sync();
    let r = app.show_modal(me);
    let after = read(app, &inputs);
    app.destroy(me);
    if r != ModalResult::Ok || after == before {
        return None;
    }
    let target = app.find_component(root, &name).unwrap_or(target);
    let props: Vec<(String, String)> = fields
        .iter()
        .zip(&after)
        .zip(&before)
        .filter(|((_, a), b)| a != b)
        .map(|(((p, _), a), _)| (p.to_string(), a.clone()))
        .collect();
    match app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_properties(app, target, &props)
    })? {
        Ok(()) => Some(format!("{name} edited.")),
        Err(e) => Some(format!("{name}: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_field_defs_are_inferred() {
        let defs = infer_csv_defs(
            "id;name;price;ok;\"a;b\"\n1;\"Pen, blue\";1.5;true;\n2;Ink;2;false;x\n",
        )
        .unwrap();
        let got: Vec<(&str, FieldType, i32)> = defs
            .iter()
            .map(|d| (d.name.as_str(), d.data_type, d.size))
            .collect();
        assert_eq!(
            got,
            [
                ("id", FieldType::Integer, 0),
                ("name", FieldType::String, 20),
                ("price", FieldType::Float, 0),
                ("ok", FieldType::Boolean, 0),
                ("a;b", FieldType::String, 20)
            ]
        );
        assert!(infer_csv_defs("\n\n").is_err());
        assert_eq!(split_csv("a,\"b \"\"q\"\"\",c", ','), ["a", "b \"q\"", "c"]);
    }

    #[test]
    fn field_defs_from_a_json_file() {
        let dir = std::env::temp_dir().join(format!("rs_defs_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("people.json");
        std::fs::write(
            &p,
            r#"[{"id": 1, "name": "Ada", "score": 2.5}, {"id": 2, "name": "Bo", "score": 3}]"#,
        )
        .unwrap();
        let defs = field_defs_from_file(&p.display().to_string()).unwrap();
        assert_eq!(
            defs.iter()
                .map(|d| (d.name.as_str(), d.data_type))
                .collect::<Vec<_>>(),
            [
                ("id", FieldType::Integer),
                ("name", FieldType::String),
                ("score", FieldType::Float)
            ]
        );
        let c = dir.join("t.csv");
        std::fs::write(&c, "a,b\n1,x\n").unwrap();
        assert_eq!(
            field_defs_from_file(&c.display().to_string())
                .unwrap()
                .len(),
            2
        );
        assert!(field_defs_from_file(&dir.join("none.json").display().to_string()).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn master_field_links_round_trip() {
        assert_eq!(
            parse_links("id; cust = customer_id;"),
            [
                ("id".to_string(), "id".to_string()),
                ("cust".to_string(), "customer_id".to_string())
            ]
        );
        assert_eq!(format_links(&parse_links("ID=id;a=b")), "ID;a=b");
        assert!(parse_links("").is_empty());
    }

    #[test]
    fn new_fields_are_checked() {
        let mut nf = NewField {
            name: "Total".into(),
            data_type: FieldType::Currency,
            origin: FieldOrigin::Calculated,
            ..Default::default()
        };
        let f = new_field_item(&nf).unwrap();
        assert_eq!(
            (f.ext.field_kind, f.ext.data_type, f.alignment),
            (
                FieldOrigin::Calculated,
                FieldType::Currency,
                Alignment::RightJustify
            )
        );
        nf.data_type = FieldType::Unknown;
        assert!(new_field_item(&nf).is_err());
        nf.name = " ".into();
        assert!(new_field_item(&nf).unwrap_err().contains("Name"));
        let mut l = NewField {
            name: "City".into(),
            origin: FieldOrigin::Lookup,
            key_fields: "city_id".into(),
            lookup_data_set: "Cities".into(),
            lookup_key_fields: "id".into(),
            ..Default::default()
        };
        assert!(new_field_item(&l).is_err(), "no result field");
        l.lookup_result_field = "name".into();
        let f = new_field_item(&l).unwrap();
        assert_eq!(
            (
                f.ext.lookup_data_set.as_str(),
                f.ext.key_fields.as_str(),
                f.ext.lookup_key_fields.as_str(),
                f.ext.lookup_result_field.as_str()
            ),
            ("Cities", "city_id", "id", "name")
        );
        l.key_fields = "a;b".into();
        assert!(new_field_item(&l).unwrap_err().contains("as many"));
        assert_eq!(
            unique_name(&["Field1".into(), "field2".into()], "Field"),
            "Field3"
        );
        assert!(
            is_field_pick("ListField")
                && is_field_pick("LookupResultField")
                && !is_field_pick("DataField")
        );
    }
}
