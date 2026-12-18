//! `StoredProc` (FireDAC's `TFDStoredProc`): a stored procedure or
//! function of the server, on any connection, with input, output,
//! input/output and result parameters (CCL's `db-storedproc` feature).
//!
//! `Prepare` reads the parameters from the catalog
//! (`information_schema.parameters`); `ExecProc` runs it and fills the
//! output parameters; `Open` gives the rows it returns.
//!
//! - PostgreSQL: a procedure runs as `CALL name(...)` (its `OUT` and
//!   `INOUT` values come back as a row), a function as
//!   `SELECT * FROM name(...)` (its rows, or its result).
//! - MySQL: `CALL name(..., @out)` then `SELECT @out`; a function as
//!   `SELECT name(...)`.
//! - ODBC: `{CALL name(...)}` with input parameters (output parameters
//!   need driver binding Final Forge does not do).
//! - SQLite and DuckDB have no stored procedures.

use super::fields::FieldType;
use super::{Backend, FieldValue, Param, ParamType, engine, params, transaction};
use crate::app::App;
use crate::component::ComponentId;

crate::ccl_enum! {
    /// What the stored procedure is (`pkAuto`: the catalog says).
    pub enum ProcKind {
        Auto => "pkAuto",
        Procedure => "pkProcedure",
        Function => "pkFunction",
    }
}

super::data_set_component! {
    /// `StoredProc`: see the module docs.
    StoredProc, "StoredProc" {
        connection: Option<ComponentId> = None,
        /// `StoredProcName` (`schema.name` or `name`).
        stored_proc_name: String = String::new(),
        /// `Params`: in the procedure's order (`Prepare` reads them).
        params: crate::collection::Collection<Param> = crate::collection::Collection::new(),
        /// `ProcKind`.
        proc_kind: ProcKind = ProcKind::Auto,
    }
    published {
        Connection: Ref { get(s) s.connection; set(s, v) s.connection = v; }
        StoredProcName: Str { get(s) s.stored_proc_name.clone(); set(s, v) s.stored_proc_name = v; }
        ProcKind: Ident (proc_kind);
        Params: Collection (params);
    }
}

/// The SQL of a call: the statements to run before (MySQL's `SET @x`),
/// the call, and how output values come back.
#[derive(Debug, PartialEq)]
struct Call {
    before: Vec<String>,
    call: String,
    /// MySQL: the `SELECT` of the session variables after the call.
    after: Option<String>,
}

fn is_out(t: ParamType) -> bool {
    matches!(
        t,
        ParamType::Output | ParamType::InputOutput | ParamType::Result
    )
}

fn is_in(t: ParamType) -> bool {
    matches!(
        t,
        ParamType::Input | ParamType::InputOutput | ParamType::Unknown
    )
}

/// The quoted name of `name` (`schema.name`) for `engine`.
fn quoted_name(engine: &str, name: &str) -> String {
    let (schema, proc) = super::schema::split_table_name(name);
    let q = |s: &str| {
        if engine == "mysql" {
            format!("`{}`", s.replace('`', "``"))
        } else {
            super::ident(s)
        }
    };
    if schema.is_empty() {
        q(&proc)
    } else {
        format!("{}.{}", q(&schema), q(&proc))
    }
}

/// The call of `name` with `params` on `engine`.
fn call_sql(engine: &str, name: &str, kind: ProcKind, params: &[Param]) -> Result<Call, String> {
    if name.trim().is_empty() {
        return Err("StoredProcName is empty".into());
    }
    let q = quoted_name(engine, name);
    let var = |p: &Param| format!("@ccl_{}", p.name);
    let args = |f: &dyn Fn(&Param) -> String| {
        params
            .iter()
            .filter(|p| p.param_type != ParamType::Result)
            .map(f)
            .collect::<Vec<_>>()
            .join(", ")
    };
    Ok(match (engine, kind) {
        ("postgres", ProcKind::Function) => Call {
            before: Vec::new(),
            call: format!(
                "SELECT * FROM {q}({})",
                params
                    .iter()
                    .filter(|p| is_in(p.param_type))
                    .map(|p| format!(":{}", p.name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            after: None,
        },
        ("postgres", _) => Call {
            before: Vec::new(),
            call: format!(
                "CALL {q}({})",
                args(&|p| if p.param_type == ParamType::Output {
                    "NULL".into()
                } else {
                    format!(":{}", p.name)
                })
            ),
            after: None,
        },
        ("mysql", ProcKind::Function) => Call {
            before: Vec::new(),
            call: format!(
                "SELECT {q}({}) AS result",
                args(&|p| format!(":{}", p.name))
            ),
            after: None,
        },
        ("mysql", _) => {
            let outs: Vec<&Param> = params
                .iter()
                .filter(|p| matches!(p.param_type, ParamType::Output | ParamType::InputOutput))
                .collect();
            Call {
                before: params
                    .iter()
                    .filter(|p| p.param_type == ParamType::InputOutput)
                    .map(|p| format!("SET {} = :{}", var(p), p.name))
                    .collect(),
                call: format!(
                    "CALL {q}({})",
                    args(
                        &|p| if matches!(p.param_type, ParamType::Output | ParamType::InputOutput) {
                            var(p)
                        } else {
                            format!(":{}", p.name)
                        }
                    )
                ),
                after: (!outs.is_empty()).then(|| {
                    format!(
                        "SELECT {}",
                        outs.iter()
                            .map(|p| format!("{} AS {}", var(p), quoted_name("mysql", &p.name)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }),
            }
        }
        ("odbc", _) => {
            if let Some(p) = params.iter().find(|p| is_out(p.param_type)) {
                return Err(format!(
                    "parameter {}: ODBC output parameters are not supported (return the values as a result set)",
                    p.name
                ));
            }
            Call {
                before: Vec::new(),
                call: format!(
                    "{{CALL {}({})}}",
                    name.trim(),
                    args(&|p| format!(":{}", p.name))
                ),
                after: None,
            }
        }
        (e, _) => return Err(format!("the {e} engine has no stored procedures")),
    })
}

impl StoredProc {
    /// `ParamByName`.
    pub fn param_by_name(&mut self, name: &str) -> &mut Param {
        let i = match self
            .params
            .iter()
            .position(|p| p.name.eq_ignore_ascii_case(name))
        {
            Some(i) => i,
            None => self.params.push(Param::new(name)),
        };
        self.params.get_mut(i).unwrap()
    }

    /// `FindParam`.
    pub fn find_param(&self, name: &str) -> Option<&Param> {
        self.params
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
    }

    /// The connection's engine and parameters.
    fn reach(&self, app: &App) -> Result<(&'static str, engine::Params), String> {
        let id = self.connection.ok_or("Connection is not set")?;
        let c = transaction::connection(app, id).ok_or("Connection is not a connection")?;
        Ok((c.engine(), c.engine_params()?))
    }

    /// The parameters and kind of the procedure, from the catalog.
    fn catalog(&self, app: &App) -> Result<(ProcKind, Vec<Param>), String> {
        let (eng, conn) = self.reach(app)?;
        let (schema, name) = super::schema::split_table_name(&self.stored_proc_name);
        let sql = match eng {
            "postgres" => {
                "SELECT p.parameter_name, p.parameter_mode, p.data_type, r.routine_type, r.data_type FROM information_schema.routines r LEFT JOIN information_schema.parameters p ON p.specific_schema = r.specific_schema AND p.specific_name = r.specific_name WHERE r.routine_name = :ccl_name AND (r.routine_schema = :ccl_schema OR (:ccl_schema = '' AND r.routine_schema NOT IN ('pg_catalog', 'information_schema'))) ORDER BY p.ordinal_position"
            }
            "mysql" => {
                "SELECT p.PARAMETER_NAME, p.PARAMETER_MODE, p.DTD_IDENTIFIER, r.ROUTINE_TYPE, r.DTD_IDENTIFIER FROM information_schema.ROUTINES r LEFT JOIN information_schema.PARAMETERS p ON p.SPECIFIC_SCHEMA = r.ROUTINE_SCHEMA AND p.SPECIFIC_NAME = r.SPECIFIC_NAME WHERE r.ROUTINE_NAME = :ccl_name AND r.ROUTINE_SCHEMA = IF(:ccl_schema = '', DATABASE(), :ccl_schema) ORDER BY p.ORDINAL_POSITION"
            }
            e => {
                return Err(format!(
                    "the {e} engine has no stored procedures to read (set Params and ProcKind by hand)"
                ));
            }
        };
        let mut args = vec![Param::new("ccl_name"), Param::new("ccl_schema")];
        args[0].set_value(name.clone());
        args[1].set_value(schema);
        let (_, rows) = params::select(eng, &conn, sql, &args)?;
        if rows.is_empty() {
            return Err(format!(
                "there is no stored procedure {}",
                self.stored_proc_name
            ));
        }
        let text = |v: &FieldValue| {
            if v.is_null() {
                String::new()
            } else {
                v.display()
            }
        };
        let routine = text(&rows[0].values[3]).to_ascii_uppercase();
        let kind = if routine == "FUNCTION" {
            ProcKind::Function
        } else {
            ProcKind::Procedure
        };
        let mut out = Vec::new();
        for r in &rows {
            let (pname, mode, ty) = (
                text(&r.values[0]),
                text(&r.values[1]).to_ascii_uppercase(),
                text(&r.values[2]),
            );
            if pname.is_empty() && mode.is_empty() && ty.is_empty() {
                continue;
            }
            let param_type = match mode.as_str() {
                "OUT" => ParamType::Output,
                "INOUT" => ParamType::InputOutput,
                "" => ParamType::Result,
                _ => ParamType::Input,
            };
            let mut p = Param::new(if pname.is_empty() { "Result" } else { &pname });
            p.param_type = param_type;
            p.data_type = FieldType::of_kind(super::schema::kind_of_type(&ty));
            out.push(p);
        }
        // A PostgreSQL function's own result (not a set, no OUT parameters).
        let returns = text(&rows[0].values[4]).to_ascii_lowercase();
        if eng == "postgres"
            && kind == ProcKind::Function
            && !out.iter().any(|p| is_out(p.param_type))
            && !matches!(returns.as_str(), "record" | "void" | "user-defined" | "")
        {
            let mut p = Param::new("Result");
            p.param_type = ParamType::Result;
            p.data_type = FieldType::of_kind(super::schema::kind_of_type(&returns));
            out.push(p);
        }
        Ok((kind, out))
    }

    /// `Prepare` (FireDAC's `FetchOptions` of the parameters): reads the
    /// parameters (and, for `pkAuto`, the kind) from the catalog; values
    /// already set are kept.
    pub fn prepare(&mut self, app: &App) -> Result<(), String> {
        let (kind, found) = self.catalog(app)?;
        if self.proc_kind == ProcKind::Auto {
            self.proc_kind = kind;
        }
        let old: Vec<Param> = self.params.iter().cloned().collect();
        self.params.clear();
        for mut p in found {
            if let Some(o) = old.iter().find(|o| o.name.eq_ignore_ascii_case(&p.name)) {
                p.value = o.value.clone();
            }
            self.params.push(p);
        }
        Ok(())
    }

    /// The kind to run with (`pkAuto`: the catalog's).
    fn kind(&self, app: &App) -> Result<ProcKind, String> {
        Ok(match self.proc_kind {
            ProcKind::Auto => self
                .catalog(app)
                .map(|(k, _)| k)
                .unwrap_or(ProcKind::Procedure),
            k => k,
        })
    }

    /// The input values for the engine.
    fn inputs(&self) -> Vec<(String, String)> {
        params::to_engine(
            &self
                .params
                .iter()
                .filter(|p| is_in(p.param_type))
                .cloned()
                .collect::<Vec<_>>(),
        )
    }

    /// `ExecProc`: runs it; output, input/output and result parameters get
    /// the values it returned.
    pub fn exec_proc(&mut self, app: &mut App) -> Result<(), String> {
        let id = self.connection.ok_or("Connection is not set")?;
        transaction::connect(app, id)?;
        let (eng, conn) = self.reach(app)?;
        let kind = self.kind(app)?;
        let list: Vec<Param> = self.params.iter().cloned().collect();
        let call = call_sql(eng, &self.stored_proc_name, kind, &list)?;
        let mut p = conn.clone();
        p.extend(self.inputs());
        for s in &call.before {
            engine::execute(eng, &p, s)?;
        }
        let row = match (eng, &call.after) {
            ("postgres", _) => {
                let mut q = conn.clone();
                q.extend([
                    ("kind".into(), "query".into()),
                    ("sql".into(), call.call.clone()),
                ]);
                q.extend(self.inputs());
                let (fields, rows) = engine::open(eng, &q)?.load()?;
                rows.into_iter().next().map(|r| (fields, r.values))
            }
            (_, Some(after)) => {
                engine::execute(eng, &p, &call.call)?;
                let (fields, rows) = params::select(eng, &conn, after, &[])?;
                rows.into_iter().next().map(|r| (fields, r.values))
            }
            ("mysql", None) if kind == ProcKind::Function => {
                let (fields, rows) = params::select(
                    eng,
                    &conn,
                    &call.call,
                    &list
                        .iter()
                        .filter(|p| is_in(p.param_type))
                        .cloned()
                        .collect::<Vec<_>>(),
                )?;
                rows.into_iter().next().map(|r| (fields, r.values))
            }
            _ => {
                engine::execute(eng, &p, &call.call)?;
                None
            }
        };
        if let Some((fields, values)) = row {
            let mut by_order = values.iter();
            for prm in self.params.iter_mut().filter(|p| is_out(p.param_type)) {
                let named = fields.iter().position(|f| {
                    f.name.eq_ignore_ascii_case(&prm.name)
                        || (prm.param_type == ParamType::Result
                            && f.name.eq_ignore_ascii_case("result"))
                });
                let v = match named {
                    Some(i) => values.get(i).cloned(),
                    None => by_order.next().cloned(),
                };
                if let Some(v) = v {
                    prm.value = v;
                }
            }
        }
        Ok(())
    }
}

impl super::DataSet for StoredProc {
    fn core(&self) -> &super::DataSetCore {
        &self.core
    }
    fn core_mut(&mut self) -> &mut super::DataSetCore {
        &mut self.core
    }
    /// `Open`: the rows it returns (a PostgreSQL set-returning function, a
    /// MySQL procedure's result set, ...).
    fn make_backend(&self, app: &App) -> Result<Box<dyn Backend>, String> {
        let (eng, conn) = self.reach(app)?;
        let kind = self.kind(app)?;
        let list: Vec<Param> = self.params.iter().cloned().collect();
        let call = call_sql(eng, &self.stored_proc_name, kind, &list)?;
        let mut p = conn;
        p.extend([("kind".into(), "query".into()), ("sql".into(), call.call)]);
        p.extend(self.inputs());
        engine::open(eng, &p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn param(name: &str, t: ParamType) -> Param {
        Param {
            param_type: t,
            ..Param::new(name)
        }
    }

    #[test]
    fn calls_are_written_for_each_engine() {
        let ps = [
            param("id", ParamType::Input),
            param("total", ParamType::Output),
            param("n", ParamType::InputOutput),
        ];
        assert_eq!(
            call_sql("postgres", "sales.recalc", ProcKind::Procedure, &ps)
                .unwrap()
                .call,
            "CALL \"sales\".\"recalc\"(:id, NULL, :n)"
        );
        assert_eq!(
            call_sql("postgres", "top_orders", ProcKind::Function, &ps)
                .unwrap()
                .call,
            "SELECT * FROM \"top_orders\"(:id, :n)"
        );
        let my = call_sql("mysql", "recalc", ProcKind::Procedure, &ps).unwrap();
        assert_eq!(my.before, ["SET @ccl_n = :n"]);
        assert_eq!(my.call, "CALL `recalc`(:id, @ccl_total, @ccl_n)");
        assert_eq!(
            my.after.as_deref(),
            Some("SELECT @ccl_total AS `total`, @ccl_n AS `n`")
        );
        let f = call_sql(
            "mysql",
            "tax",
            ProcKind::Function,
            &[
                param("amount", ParamType::Input),
                param("Result", ParamType::Result),
            ],
        )
        .unwrap();
        assert_eq!(f.call, "SELECT `tax`(:amount) AS result");
        assert!(
            call_sql("odbc", "p", ProcKind::Procedure, &ps)
                .unwrap_err()
                .contains("ODBC output")
        );
        assert!(
            call_sql("sqlite", "p", ProcKind::Procedure, &[])
                .unwrap_err()
                .contains("no stored procedures")
        );
        assert!(
            call_sql("postgres", " ", ProcKind::Procedure, &[])
                .unwrap_err()
                .contains("StoredProcName")
        );
    }
}
