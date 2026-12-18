//! Tracing what the program asks its databases (`db-trace`, FireDAC's
//! monitor): every open, statement, schema read and record written, with
//! its SQL, parameters (passwords left out), how long it took, the rows,
//! and the error.  [`add_trace_hook`] gets each one in code; a
//! `TraceFile` component writes them to a file.
//!
//! The hook sits where every engine is called ([`super::engine`]), so it
//! sees the built-in engines and the data package's alike.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::{Backend, Field, FieldValue, Row};
use crate::app::App;
use crate::component::{Component, ComponentBase};

crate::ccl_enum! {
    /// What was traced.
    pub enum TraceKind {
        /// A dataset's storage opened (a table or a query).
        Open => "tkOpen",
        /// A dataset's records read.
        Load => "tkLoad",
        /// Statements run (`ExecSQL`, transactions; an empty one connects).
        Execute => "tkExecute",
        /// One statement for many rows (array DML).
        ExecuteMany => "tkExecuteMany",
        /// A record written back.
        Update => "tkUpdate",
        Insert => "tkInsert",
        Delete => "tkDelete",
        /// A whole file written (CSV, Parquet).
        WriteAll => "tkWriteAll",
        /// The schema or a list (databases, schemas, DSNs) read.
        Metadata => "tkMetadata",
    }
}

/// One traced call.
#[derive(Clone, Debug)]
pub struct TraceEvent {
    pub kind: TraceKind,
    pub engine: String,
    /// The SQL (a table's name for a table; empty when there is none).
    pub sql: String,
    /// The parameters (`param:NAME` values, `database`, `host`, ...;
    /// passwords and connection strings' passwords left out).
    pub params: Vec<(String, String)>,
    pub duration: Duration,
    /// The rows read or changed, when known.
    pub rows: Option<usize>,
    pub error: Option<String>,
}

impl TraceEvent {
    /// One line: `[execute] sqlite 1.25 ms, 3 rows: UPDATE ...`.
    pub fn line(&self) -> String {
        let kind = crate::types::EnumValue::ident(self.kind)
            .trim_start_matches("tk")
            .to_ascii_lowercase();
        let ms = self.duration.as_secs_f64() * 1000.0;
        let rows = self
            .rows
            .map(|n| format!(", {n} row{}", if n == 1 { "" } else { "s" }))
            .unwrap_or_default();
        let args: Vec<String> = self
            .params
            .iter()
            .filter(|(k, _)| k.starts_with("param:"))
            .map(|(k, v)| format!("{}={v}", &k[6..]))
            .collect();
        let args = if args.is_empty() {
            String::new()
        } else {
            format!(" ({})", args.join(", "))
        };
        let err = self
            .error
            .as_ref()
            .map(|e| format!(" FAILED: {e}"))
            .unwrap_or_default();
        format!(
            "[{kind}] {} {ms:.2} ms{rows}: {}{args}{err}",
            self.engine,
            self.sql.replace('\n', " ")
        )
    }
}

type Hook = Rc<dyn Fn(&TraceEvent)>;

thread_local! {
    static HOOKS: RefCell<Vec<(u64, Hook)>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

/// Calls `f` with every traced call from now on; the id that
/// [`remove_trace_hook`] takes.
pub fn add_trace_hook(f: impl Fn(&TraceEvent) + 'static) -> u64 {
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    HOOKS.with(|h| h.borrow_mut().push((id, Rc::new(f))));
    id
}

/// Stops hook `id`.
pub fn remove_trace_hook(id: u64) {
    HOOKS.with(|h| h.borrow_mut().retain(|(i, _)| *i != id));
}

/// Whether anything traces (when not, nothing is measured).
pub fn tracing() -> bool {
    HOOKS.with(|h| !h.borrow().is_empty())
}

fn emit(e: &TraceEvent) {
    let hooks: Vec<Hook> = HOOKS.with(|h| h.borrow().iter().map(|(_, f)| f.clone()).collect());
    for f in hooks {
        f(e);
    }
}

/// An ODBC connection string with the values of password-like keys hidden (`PWD=***`): `key=value`
/// pairs split by `;`, a value in braces running to the first `}` that is not doubled.
fn redact_connstr(cs: &str) -> String {
    let c: Vec<char> = cs.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < c.len() {
        // One pair: the key up to `=` (or `;`).
        let start = i;
        while i < c.len() && c[i] != '=' && c[i] != ';' {
            i += 1;
        }
        if i >= c.len() || c[i] == ';' {
            out.extend(&c[start..i.min(c.len())]);
            if i < c.len() {
                out.push(';');
                i += 1;
            }
            continue;
        }
        let key: String = c[start..i].iter().collect();
        i += 1; // `=`
        let vstart = i;
        let mut j = i;
        while j < c.len() && c[j].is_whitespace() {
            j += 1;
        }
        if j < c.len() && c[j] == '{' {
            j += 1;
            while j < c.len() {
                if c[j] == '}' {
                    if c.get(j + 1) == Some(&'}') {
                        j += 2;
                        continue;
                    }
                    j += 1;
                    break;
                }
                j += 1;
            }
            i = j;
            // Anything up to the next `;` belongs to the value.
            while i < c.len() && c[i] != ';' {
                i += 1;
            }
        } else {
            i = j;
            while i < c.len() && c[i] != ';' {
                i += 1;
            }
        }
        let secret = matches!(
            key.trim().to_ascii_uppercase().as_str(),
            "PWD" | "PASSWORD" | "PASSWD" | "PASS" | "ACCESSTOKEN" | "SECRET"
        );
        out.push_str(&key);
        out.push('=');
        if secret {
            out.push_str("***");
        } else {
            out.extend(&c[vstart..i]);
        }
        if i < c.len() {
            out.push(';');
            i += 1;
        }
    }
    out
}

/// Whether the connection `Params` line `name` (after `opt:`) holds a secret.
fn secret_option(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["password", "passwd", "pwd", "secret", "token"]
        .iter()
        .any(|w| n.contains(w))
        || n == "sslkey"
}

/// The parameters as traced: no passwords, no internal keys.
fn shown(params: &[(String, String)]) -> Vec<(String, String)> {
    params
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "password" | "connection" | "kind" | "sql"))
        .map(|(k, v)| {
            if k == "connstr" {
                (k.clone(), redact_connstr(v))
            } else if let Some(name) = k.strip_prefix("opt:") {
                let hide = secret_option(name)
                    || (name.eq_ignore_ascii_case("init") && {
                        let u = v.to_ascii_uppercase();
                        u.contains("PASSWORD") || u.contains("IDENTIFIED")
                    });
                (k.clone(), if hide { "***".to_string() } else { v.clone() })
            } else {
                (k.clone(), v.clone())
            }
        })
        .collect()
}

/// What a call's SQL is for the trace: the SQL, else the table.
fn statement(params: &[(String, String)], sql: &str) -> String {
    if !sql.is_empty() {
        return sql.to_string();
    }
    let p = |k: &str| super::engine::param(params, k).to_string();
    match (p("sql"), p("table")) {
        (s, _) if !s.is_empty() => s,
        (_, t) if !t.is_empty() => format!("table {t}"),
        _ => String::new(),
    }
}

/// Runs `f` (a call of `kind` to `engine`), traced when something traces.
pub(crate) fn traced<T>(
    kind: TraceKind,
    engine: &str,
    params: &[(String, String)],
    sql: &str,
    rows: impl Fn(&T) -> Option<usize>,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if !tracing() {
        return f();
    }
    let t = Instant::now();
    let r = f();
    emit(&TraceEvent {
        kind,
        engine: engine.to_string(),
        sql: statement(params, sql),
        params: shown(params),
        duration: t.elapsed(),
        rows: r.as_ref().ok().and_then(&rows),
        error: r.as_ref().err().cloned(),
    });
    r
}

/// A dataset's storage that traces its reads and writes.
pub(crate) struct TracingBackend {
    pub inner: Box<dyn Backend>,
    pub engine: String,
    pub params: Vec<(String, String)>,
}

impl TracingBackend {
    pub fn wrap(
        inner: Box<dyn Backend>,
        engine: &str,
        params: &[(String, String)],
    ) -> Box<dyn Backend> {
        Box::new(TracingBackend {
            inner,
            engine: engine.to_string(),
            params: params.to_vec(),
        })
    }
    fn t<T>(
        &mut self,
        kind: TraceKind,
        rows: impl Fn(&T) -> Option<usize>,
        f: impl FnOnce(&mut dyn Backend) -> Result<T, String>,
    ) -> Result<T, String> {
        let (engine, params) = (self.engine.clone(), std::mem::take(&mut self.params));
        let inner = &mut self.inner;
        let r = traced(kind, &engine, &params, "", rows, || f(inner.as_mut()));
        self.params = params;
        r
    }
}

impl Backend for TracingBackend {
    fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
        self.t(
            TraceKind::Load,
            |(_, rows): &(Vec<Field>, Vec<Row>)| Some(rows.len()),
            |b| b.load(),
        )
    }
    fn writable(&self) -> bool {
        self.inner.writable()
    }
    fn whole_table(&self) -> bool {
        self.inner.whole_table()
    }
    fn reloads(&self) -> bool {
        self.inner.reloads()
    }
    #[cfg(feature = "db-fetch")]
    fn open_cursor(
        &mut self,
        spec: &super::fetch::FetchSpec,
    ) -> Result<Option<super::fetch::OpenedCursor>, String> {
        self.inner.open_cursor(spec)
    }
    #[cfg(feature = "db-fetch")]
    fn fetch_blob(
        &mut self,
        fields: &[Field],
        row: &Row,
        field: usize,
    ) -> Result<FieldValue, String> {
        self.inner.fetch_blob(fields, row, field)
    }
    fn write_all(&mut self, fields: &[Field], rows: &[Row]) -> Result<(), String> {
        let n = rows.len();
        self.t(
            TraceKind::WriteAll,
            |_| Some(n),
            |b| b.write_all(fields, rows),
        )
    }
    fn update(&mut self, fields: &[Field], old: &Row, new: &[FieldValue]) -> Result<(), String> {
        self.t(
            TraceKind::Update,
            |_| Some(1),
            |b| b.update(fields, old, new),
        )
    }
    fn insert(&mut self, fields: &[Field], new: &[FieldValue]) -> Result<Option<i64>, String> {
        self.t(TraceKind::Insert, |_| Some(1), |b| b.insert(fields, new))
    }
    fn insert_returning(
        &mut self,
        fields: &[Field],
        new: &[FieldValue],
    ) -> Result<(Option<i64>, Option<Vec<FieldValue>>), String> {
        self.t(
            TraceKind::Insert,
            |_| Some(1),
            |b| b.insert_returning(fields, new),
        )
    }
    fn delete(&mut self, fields: &[Field], row: &Row) -> Result<(), String> {
        self.t(TraceKind::Delete, |_| Some(1), |b| b.delete(fields, row))
    }
}

// ---------------------------------------------------------------------------
// TraceFile
// ---------------------------------------------------------------------------

/// `TraceFile` (FireDAC's `TFDMoniFlatFileClientLink`): while `Active`,
/// each traced call is a line of `FileName` (`Append`: added to what it
/// has), with the time.  Not at design time.
#[derive(Debug, Default)]
pub struct TraceFile {
    pub(crate) base: ComponentBase,
    /// `FileName`.
    pub file_name: String,
    /// `Append`: lines are added to the file (else it starts empty).
    pub append: bool,
    want_active: bool,
    hook: Option<u64>,
}

impl TraceFile {
    /// `Active`.
    pub fn active(&self) -> bool {
        self.want_active
    }
    /// `Active := v`: tracing to the file starts (or stops).
    pub fn set_active(&mut self, v: bool) -> Result<(), String> {
        self.want_active = v;
        self.sync()
    }
    fn sync(&mut self) -> Result<(), String> {
        let on = self.want_active && !self.base.is_designing() && !self.base.is_loading();
        match (on, self.hook) {
            (true, None) => {
                let file = self.file_name.trim().to_string();
                if file.is_empty() {
                    return Err("TraceFile: FileName is empty".into());
                }
                if !self.append {
                    std::fs::write(&file, "").map_err(|e| format!("{file}: {e}"))?;
                }
                self.hook = Some(add_trace_hook(move |e| {
                    use std::io::Write;
                    let now = crate::datetime::format(
                        "yyyy-mm-dd hh:nn:ss.zzz",
                        crate::datetime::DateTime::now(),
                    );
                    if let Ok(mut f) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&file)
                    {
                        let _ = writeln!(f, "{now} {}", e.line());
                    }
                }));
            }
            (false, Some(id)) => {
                remove_trace_hook(id);
                self.hook = None;
            }
            _ => {}
        }
        Ok(())
    }
}

impl Drop for TraceFile {
    fn drop(&mut self) {
        if let Some(id) = self.hook.take() {
            remove_trace_hook(id);
        }
    }
}

crate::impl_component!(TraceFile, class = "TraceFile", base = base);

impl Component for TraceFile {
    fn loaded(&mut self, app: &mut App) {
        if let Err(e) = self.sync() {
            app.handle_exception(e.to_string());
        }
    }
}

crate::published! {
    impl TraceFile {
        @base base;
        #[meta(editor = "file", filter = "Log files (*.log;*.txt)|*.log;*.txt|All files (*.*)|*.*")] FileName: Str (file_name);
        Append: Bool (append);
        Active: Bool { get(s) s.want_active; set(s, v) { let _ = s.set_active(v); }; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traced_calls_reach_the_hooks_without_passwords() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let s = seen.clone();
        let id = add_trace_hook(move |e| s.borrow_mut().push(e.clone()));
        let params = vec![
            ("password".to_string(), "secret".to_string()),
            ("param:id".to_string(), "7".to_string()),
            ("connstr".to_string(), "DSN=x;PWD=hush;UID=u".to_string()),
            (
                "connstr".to_string(),
                "Driver={X};Uid=u;Password=hush2;PWD={p;w}}};Server=h".to_string(),
            ),
            ("opt:password".to_string(), "hush3".to_string()),
        ];
        let r: Result<usize, String> = traced(
            TraceKind::Execute,
            "sqlite",
            &params,
            "DELETE FROM t WHERE id = :id",
            |n| Some(*n),
            || Ok(2),
        );
        assert_eq!(r, Ok(2));
        let _ = traced::<usize>(
            TraceKind::Execute,
            "sqlite",
            &[],
            "nope",
            |_| None,
            || Err("no such table: nope".into()),
        );
        remove_trace_hook(id);
        let _ = traced::<usize>(
            TraceKind::Execute,
            "sqlite",
            &[],
            "unseen",
            |_| None,
            || Ok(0),
        );
        let seen = seen.borrow();
        assert_eq!(seen.len(), 2);
        let line = seen[0].line();
        assert!(
            line.starts_with("[execute] sqlite ")
                && line.contains(", 2 rows: DELETE FROM t WHERE id = :id (id=7)"),
            "{line}"
        );
        assert!(
            !format!("{:?}", seen[0].params).contains("secret")
                && !format!("{:?}", seen[0].params).contains("hush")
        );
        let all = format!("{:?}", seen[0].params);
        for leak in ["hush2", "p;w", "w}", "hush3"] {
            assert!(!all.contains(leak), "DB-16: {leak} leaked: {all}");
        }
        assert!(all.contains("PWD=***") && all.contains("Server=h"), "{all}");
        assert!(
            seen[1].line().ends_with("FAILED: no such table: nope"),
            "{}",
            seen[1].line()
        );
        assert!(!tracing());
    }
}
