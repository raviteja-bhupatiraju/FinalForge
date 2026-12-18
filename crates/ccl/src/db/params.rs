//! Query parameters: a query's `Params` (`:name` in its `SQL`), and how
//! their values reach an engine.  The values travel in the engine's
//! parameters (`param:NAME`, typed text), and [`bind`] turns `:name`
//! into the positional `?` both SQLite and DuckDB take.

use super::fields::FieldType;
use super::{FieldKind, FieldValue};
use crate::collection::CollectionItem;

crate::ccl_enum! {
    /// `TParamType`.
    pub enum ParamType {
        Unknown => "ptUnknown",
        Input => "ptInput",
        Output => "ptOutput",
        InputOutput => "ptInputOutput",
        Result => "ptResult",
    }
}

/// `TParam`: a query parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    /// `DataType`: how `Value` is read from the `.rfm` (`ftUnknown`:
    /// text).
    pub data_type: FieldType,
    pub param_type: ParamType,
    pub value: FieldValue,
}

impl Default for Param {
    fn default() -> Self {
        Param {
            name: String::new(),
            data_type: FieldType::Unknown,
            param_type: ParamType::Input,
            value: FieldValue::Null,
        }
    }
}

impl Param {
    pub fn new(name: &str) -> Self {
        Param {
            name: name.into(),
            ..Default::default()
        }
    }
    /// `Value := v` (`AsInteger`, `AsString`, ... in one).
    pub fn set_value(&mut self, v: impl Into<FieldValue>) {
        self.value = v.into();
        if self.data_type == FieldType::Unknown {
            self.data_type = match self.value {
                FieldValue::Integer(_) => FieldType::Integer,
                FieldValue::Float(_) => FieldType::Float,
                FieldValue::Boolean(_) => FieldType::Boolean,
                FieldValue::Blob(_) => FieldType::Blob,
                FieldValue::Text(_) => FieldType::String,
                FieldValue::Null => FieldType::Unknown,
                #[cfg(feature = "db-decimal")]
                FieldValue::Decimal(_) => FieldType::FmtBcd,
                #[cfg(feature = "db-datetime")]
                FieldValue::Date(_) => FieldType::Date,
                #[cfg(feature = "db-datetime")]
                FieldValue::Time(_) => FieldType::Time,
                #[cfg(feature = "db-datetime")]
                FieldValue::DateTime(_) => FieldType::DateTime,
                #[cfg(feature = "db-datetime")]
                FieldValue::Timestamp(_) => FieldType::TimeStampOffset,
                #[cfg(feature = "db-datetime")]
                FieldValue::Guid(_) => FieldType::Guid,
            };
        }
    }
    /// `Clear`: `NULL`.
    pub fn clear(&mut self) {
        self.value = FieldValue::Null;
    }
    pub fn is_null(&self) -> bool {
        self.value.is_null()
    }
    /// `Value` as streamed: text, read back by `DataType`.
    fn value_text(&self) -> String {
        self.value.display()
    }
    fn set_value_text(&mut self, text: String) {
        let kind = if self.data_type == FieldType::Unknown {
            FieldKind::Text
        } else {
            self.data_type.kind()
        };
        self.value = if text.is_empty() && kind != FieldKind::Text {
            FieldValue::Null
        } else {
            FieldValue::parse(kind, &text).unwrap_or(FieldValue::Text(text))
        };
    }
}

impl CollectionItem for Param {
    fn display_name(&self) -> String {
        if self.name.is_empty() {
            "Param".into()
        } else {
            self.name.clone()
        }
    }
}

crate::published! {
    impl Param {
        Name: Str (name);
        DataType: Ident (data_type);
        ParamType: Ident (param_type);
        Value: Str { get(s) s.value_text(); set(s, v) s.set_value_text(v); }
    }
}

crate::ccl_enum! {
    /// `TFDMacroDataType`: how a `&name` macro's value goes into the SQL
    /// (`!name` always puts it in as written).
    #[derive(Default)]
    pub enum MacroDataType {
        #[default]
        Raw => "mdRaw",
        String => "mdString",
        Identifier => "mdIdentifier",
        Integer => "mdInteger",
        Float => "mdFloat",
        Boolean => "mdBoolean",
        Date => "mdDate",
        Time => "mdTime",
        DateTime => "mdDateTime",
    }
}

/// `TFDMacro`: a query's SQL macro (`&name` or `!name` in its `SQL`),
/// substituted before the statement runs (CCL's `db-macros` feature).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Macro {
    pub name: String,
    pub data_type: MacroDataType,
    /// `Value` as text; an empty macro leaves the SQL as written.
    pub value: String,
}

impl Macro {
    pub fn new(name: &str) -> Self {
        Macro {
            name: name.into(),
            ..Default::default()
        }
    }
    /// `AsRaw := v`.
    pub fn set_raw(&mut self, v: impl Into<String>) {
        (self.data_type, self.value) = (MacroDataType::Raw, v.into());
    }
    /// `AsString := v` (quoted as an SQL string).
    pub fn set_string(&mut self, v: impl Into<String>) {
        (self.data_type, self.value) = (MacroDataType::String, v.into());
    }
    /// `AsIdentifier := v` (quoted as the engine quotes names).
    pub fn set_identifier(&mut self, v: impl Into<String>) {
        (self.data_type, self.value) = (MacroDataType::Identifier, v.into());
    }
    /// `AsInteger := v`.
    pub fn set_integer(&mut self, v: i64) {
        (self.data_type, self.value) = (MacroDataType::Integer, v.to_string());
    }
}

impl CollectionItem for Macro {
    fn display_name(&self) -> String {
        if self.name.is_empty() {
            "Macro".into()
        } else {
            self.name.clone()
        }
    }
}

crate::published! {
    impl Macro {
        Name: Str (name);
        DataType: Ident (data_type);
        Value: Str (value);
    }
}

/// The names of the `&name` and `!name` macros of `sql`, in order, once
/// each (outside quotes and comments).
pub fn macro_names(sql: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for_each_macro(sql, |name| {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            names.push(name.to_string());
        }
    });
    names
}

/// Calls `f` with each `&name`/`!name` of `sql` outside quotes and
/// comments.
fn for_each_macro(sql: &str, mut f: impl FnMut(&str)) {
    let c: Vec<char> = sql.chars().collect();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            q @ ('\'' | '"' | '`') => {
                i += 1;
                while i < c.len() && c[i] != q {
                    i += 1;
                }
                i += 1;
            }
            '-' if c.get(i + 1) == Some(&'-') => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '/' if c.get(i + 1) == Some(&'*') => i = comment_end(&c, i),
            '&' | '!'
                if c.get(i + 1).is_some_and(|x| x.is_alphabetic() || *x == '_')
                    && (i == 0
                        || !(c[i - 1].is_alphanumeric()
                            || c[i - 1] == '_'
                            || c[i - 1] == c[i])) =>
            {
                let start = i + 1;
                i = start;
                while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                    i += 1;
                }
                f(&c[start..i].iter().collect::<String>());
            }
            _ => i += 1,
        }
    }
}

/// The macros of `sql` kept from `old` (by name), new ones added
/// (`MacroCheck`, as `ParamCheck` for parameters).
pub fn refresh_macros(old: &[Macro], sql: &str) -> Vec<Macro> {
    macro_names(sql)
        .into_iter()
        .map(|n| {
            old.iter()
                .find(|m| m.name.eq_ignore_ascii_case(&n))
                .cloned()
                .unwrap_or_else(|| Macro::new(&n))
        })
        .collect()
}

/// `sql` as engine `engine` runs it: its macros substituted and its
/// escape sequences (`{fn ...}`, `{d ...}`, `{IF ...}`) turned into the
/// engine's own SQL (`db-macros`).  Without that feature `sql` is
/// unchanged, and a macro with a value is an error (it would be ignored).
pub fn expand_sql(engine: &str, sql: &str, macros: &[Macro]) -> Result<String, String> {
    #[cfg(feature = "db-macros")]
    {
        super::sqlprep::preprocess(engine, sql, macros)
    }
    #[cfg(not(feature = "db-macros"))]
    {
        let _ = engine;
        match macros.iter().find(|m| !m.value.is_empty()) {
            Some(m) => Err(format!("macro {} needs CCL's db-macros feature", m.name)),
            None => Ok(sql.to_string()),
        }
    }
}

/// The words of `sql` outside quotes and comments, lower case.
fn sql_words(sql: &str) -> Vec<String> {
    let c: Vec<char> = sql.chars().collect();
    let (mut out, mut cur, mut i) = (Vec::new(), String::new(), 0);
    while i < c.len() {
        match c[i] {
            q @ ('\'' | '"' | '`') => {
                i += 1;
                while i < c.len() && c[i] != q {
                    i += 1;
                }
            }
            '-' if c.get(i + 1) == Some(&'-') => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                i += 2;
                while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                    i += 1;
                }
                i += 1;
            }
            ch if ch.is_alphanumeric() || ch == '_' => {
                cur.push(ch.to_ascii_lowercase());
                i += 1;
                continue;
            }
            _ => {}
        }
        if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        i += 1;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Whether `sql` can be a derived table (DB-17): a `SELECT`, or a `WITH` without a write.
fn pageable(sql: &str) -> bool {
    let w = sql_words(sql);
    match w.first().map(String::as_str) {
        Some("select") => true,
        Some("with") => !w.iter().any(|x| {
            matches!(
                x.as_str(),
                "insert" | "update" | "delete" | "merge" | "replace"
            )
        }),
        _ => false,
    }
}

/// `sql` limited to `max` rows (0: all) after skipping `skip`
/// (FireDAC's `RecsMax`, `RecsSkip`), for engines that take `LIMIT` and
/// `OFFSET`; `None` for ODBC, whose dialect is the driver's (the rows are
/// cut after loading, by [`Paged`]).
pub fn limit_sql(engine: &str, sql: &str, max: usize, skip: usize) -> Option<String> {
    let body = sql.trim().trim_end_matches(';').trim_end();
    if max == 0 && skip == 0 {
        return Some(sql.to_string());
    }
    // A derived table takes a `SELECT` (or a `WITH` that only reads), nothing else.
    if !pageable(body) {
        return None;
    }
    let limit = match (engine, max) {
        (_, m) if m > 0 => format!(" LIMIT {m}"),
        ("sqlite", _) => " LIMIT -1".to_string(),
        ("mysql", _) => " LIMIT 18446744073709551615".to_string(),
        ("postgres", _) => " LIMIT ALL".to_string(),
        _ => String::new(),
    };
    let offset = if skip > 0 {
        format!(" OFFSET {skip}")
    } else {
        String::new()
    };
    match engine {
        "sqlite" | "duckdb" | "postgres" | "mysql" => Some(format!(
            "SELECT * FROM (\n{body}\n) AS ccl_page{limit}{offset}"
        )),
        _ => None,
    }
}

/// The rows of `inner` after skipping `skip`, at most `max` (0: all):
/// `RecsMax`/`RecsSkip` where the SQL cannot say it.
pub struct Paged {
    pub inner: Box<dyn super::Backend>,
    pub max: usize,
    pub skip: usize,
}

impl super::Backend for Paged {
    fn load(&mut self) -> Result<(Vec<super::Field>, Vec<super::Row>), String> {
        let (fields, rows) = self.inner.load()?;
        let rows = rows.into_iter().skip(self.skip);
        Ok((
            fields,
            if self.max > 0 {
                rows.take(self.max).collect()
            } else {
                rows.collect()
            },
        ))
    }
    fn writable(&self) -> bool {
        false
    }
}

/// The names of the `:name` parameters of `sql`, in order, once each.
pub fn param_names(sql: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    scan(sql, |name| {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            names.push(name.to_string());
        }
        None
    });
    names
}

/// The index after the `/* ... */` comment starting at `c[i]` (the end of
/// the text when it is not closed).
fn comment_end(c: &[char], i: usize) -> usize {
    let mut j = i + 2;
    while j + 1 < c.len() && !(c[j] == '*' && c[j + 1] == '/') {
        j += 1;
    }
    (j + 2).min(c.len())
}

/// Walks `sql` outside quotes and comments; `f` gets each `:name` and may
/// give its replacement.
pub(crate) fn scan(sql: &str, mut f: impl FnMut(&str) -> Option<String>) -> String {
    let c: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        match ch {
            '\'' | '"' | '`' => {
                let start = i;
                i += 1;
                while i < c.len() && c[i] != ch {
                    i += 1;
                }
                i = (i + 1).min(c.len());
                out.extend(&c[start..i]);
            }
            // DB-23: a PostgreSQL `$$ ... $$` / `$tag$ ... $tag$` body (only when it is closed).
            '$' if i == 0 || !(c[i - 1].is_alphanumeric() || c[i - 1] == '_') => {
                let tag_end = c[i + 1..]
                    .iter()
                    .position(|x| !(x.is_alphanumeric() || *x == '_'))
                    .map(|n| i + 1 + n);
                let tag: Option<&[char]> = tag_end
                    .filter(|&e| c[e] == '$')
                    .map(|e| &c[i..=e])
                    .filter(|t| t.len() == 2 || !t[1].is_ascii_digit());
                let close = tag.and_then(|t| {
                    let from = i + t.len();
                    (from..c.len())
                        .find(|&k| c[k..].starts_with(t))
                        .map(|k| k + t.len())
                });
                match close {
                    Some(end) => {
                        out.extend(&c[i..end]);
                        i = end;
                    }
                    None => {
                        out.push(ch);
                        i += 1;
                    }
                }
            }
            '-' if c.get(i + 1) == Some(&'-') => {
                let start = i;
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                out.extend(&c[start..i]);
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                let start = i;
                i = comment_end(&c, i);
                out.extend(&c[start..i]);
            }
            ':' if c.get(i + 1) == Some(&':') => {
                out.push_str("::");
                i += 2;
            }
            // `arr[1:n]`, `a:b`: no parameter right after `[`, a digit or a name character.
            ':' if i > 0 && (c[i - 1] == '[' || c[i - 1].is_alphanumeric() || c[i - 1] == '_') => {
                out.push(ch);
                i += 1;
            }
            ':' if c.get(i + 1).is_some_and(|x| x.is_alphabetic() || *x == '_') => {
                let start = i + 1;
                i = start;
                while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                    i += 1;
                }
                let name: String = c[start..i].iter().collect();
                match f(&name) {
                    Some(r) => out.push_str(&r),
                    None => {
                        out.push(':');
                        out.push_str(&name);
                    }
                }
            }
            _ => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

/// `v` as text for the engine's parameters.
pub fn encode(v: &FieldValue) -> String {
    match v {
        FieldValue::Null => "n:".into(),
        FieldValue::Integer(i) => format!("i:{i}"),
        FieldValue::Float(f) => format!("f:{}", f64::to_bits(*f)),
        FieldValue::Boolean(b) => format!("b:{}", u8::from(*b)),
        FieldValue::Text(s) => format!("s:{s}"),
        FieldValue::Blob(b) => format!(
            "x:{}",
            b.iter().map(|x| format!("{x:02x}")).collect::<String>()
        ),
        // A decimal, date, time, timestamp or GUID: `z:` and its letter.
        #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
        other => format!("z:{}{}", other.typed_code().unwrap_or('s'), other.display()),
    }
}

/// What [`encode`] made.
pub fn decode(text: &str) -> FieldValue {
    let (tag, rest) = text.split_at(text.find(':').map_or(0, |i| i + 1));
    match tag {
        "i:" => rest.parse().map_or(FieldValue::Null, FieldValue::Integer),
        "f:" => rest
            .parse()
            .map_or(FieldValue::Null, |b| FieldValue::Float(f64::from_bits(b))),
        "b:" => FieldValue::Boolean(rest == "1"),
        "s:" => FieldValue::Text(rest.into()),
        // By bytes: text that is not hex must not slice inside a character.
        "x:" => FieldValue::Blob(
            rest.as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .filter_map(|p| {
                    std::str::from_utf8(p)
                        .ok()
                        .and_then(|h| u8::from_str_radix(h, 16).ok())
                })
                .collect(),
        ),
        "z:" => match rest.chars().next() {
            Some(code) => FieldValue::from_typed(code, &rest[code.len_utf8()..]),
            None => FieldValue::Null,
        },
        _ => FieldValue::Null,
    }
}

/// The engine parameters carrying `params`' values.
pub fn to_engine(params: &[Param]) -> Vec<(String, String)> {
    params
        .iter()
        .map(|p| (format!("param:{}", p.name), encode(&p.value)))
        .collect()
}

/// `sql` with its `:name` parameters as `?`, and their values in order
/// (from the engine parameters; a missing one is `NULL`).  Without
/// parameters `sql` is unchanged.
pub fn bind(sql: &str, engine_params: &[(String, String)]) -> (String, Vec<FieldValue>) {
    bind_numbered(sql, engine_params, |_| "?".into())
}

/// [`bind`] with the `n`th (1-based) placeholder `mark(n)` (PostgreSQL's
/// `$1`).
pub fn bind_numbered(
    sql: &str,
    engine_params: &[(String, String)],
    mark: impl Fn(usize) -> String,
) -> (String, Vec<FieldValue>) {
    let mut values = Vec::new();
    if !engine_params.iter().any(|(k, _)| k.starts_with("param:")) {
        return (sql.to_string(), values);
    }
    let out = scan(sql, |name| {
        // DB-23: a name without a `param:` entry stays as written: the server reports it.
        let v = engine_params
            .iter()
            .find(|(k, _)| {
                k.strip_prefix("param:")
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
            .map(|(_, v)| decode(v))?;
        values.push(v);
        Some(mark(values.len()))
    });
    (out, values)
}

/// `sql` with its `:name` parameters as `mark(n)`, and for each
/// placeholder the index in `names` of its parameter (`None`: not one of
/// them, `NULL`): a statement prepared once and run for many rows.
pub fn bind_order(
    sql: &str,
    names: &[String],
    mark: impl Fn(usize) -> String,
) -> (String, Vec<Option<usize>>) {
    let mut order = Vec::new();
    let out = scan(sql, |name| {
        order.push(names.iter().position(|n| n.eq_ignore_ascii_case(name)));
        Some(mark(order.len()))
    });
    (out, order)
}

/// A row's values in placeholder `order` ([`bind_order`]).
pub fn ordered(order: &[Option<usize>], row: &[FieldValue]) -> Vec<FieldValue> {
    order
        .iter()
        .map(|i| {
            i.and_then(|i| row.get(i).cloned())
                .unwrap_or(FieldValue::Null)
        })
        .collect()
}

/// The rows of `sql` (with `args`' values) on the connection
/// `conn_params` reach: a catalog query of a stored procedure or a
/// metadata dataset.
#[cfg(any(feature = "db-storedproc", feature = "db-metainfo"))]
pub(crate) fn select(
    engine: &str,
    conn_params: &[(String, String)],
    sql: &str,
    args: &[Param],
) -> Result<(Vec<super::Field>, Vec<super::Row>), String> {
    let mut p = conn_params.to_vec();
    p.push(("kind".into(), "query".into()));
    p.push(("sql".into(), sql.into()));
    p.extend(to_engine(args));
    super::engine::open(engine, &p)?.load()
}

/// Whether the engine parameters carry query parameters.
pub fn has_params(engine_params: &[(String, String)]) -> bool {
    engine_params.iter().any(|(k, _)| k.starts_with("param:"))
}

/// The parameters of `sql` kept from `old` (by name), new ones added
/// (`ParamCheck`).
pub fn refresh(old: &[Param], sql: &str) -> Vec<Param> {
    param_names(sql)
        .into_iter()
        .map(|n| {
            old.iter()
                .find(|p| p.name.eq_ignore_ascii_case(&n))
                .cloned()
                .unwrap_or_else(|| Param::new(&n))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_parameters_become_positional() {
        let sql = "select * from t where a = :id and b = ':no' and c = :Name -- :gone\n and d = :id and e::int = 1";
        assert_eq!(param_names(sql), ["id", "Name"]);
        let p = vec![
            ("param:ID".to_string(), encode(&FieldValue::Integer(7))),
            (
                "param:name".to_string(),
                encode(&FieldValue::Text("x:y".into())),
            ),
        ];
        let (out, values) = bind(sql, &p);
        assert_eq!(
            out,
            "select * from t where a = ? and b = ':no' and c = ? -- :gone\n and d = ? and e::int = 1"
        );
        assert_eq!(
            values,
            [
                FieldValue::Integer(7),
                FieldValue::Text("x:y".into()),
                FieldValue::Integer(7)
            ]
        );
        assert_eq!(bind("select :a", &[]), ("select :a".to_string(), vec![]));
        // DB-23: backticks, dollar quotes, array slices, unknown names.
        let one = vec![("param:x".to_string(), encode(&FieldValue::Integer(1)))];
        assert_eq!(
            bind("select `a:b`, :x, :nope", &one),
            (
                "select `a:b`, ?, :nope".to_string(),
                vec![FieldValue::Integer(1)]
            )
        );
        assert_eq!(
            bind("select $$ :no $$, $t$ :no $t$, arr[1:n], :x", &one),
            (
                "select $$ :no $$, $t$ :no $t$, arr[1:n], ?".to_string(),
                vec![FieldValue::Integer(1)]
            )
        );
        // Macros, and RecsMax/RecsSkip.
        assert_eq!(
            macro_names("select * from &tab where a != 1 and b = '&no' and c = !cond && x"),
            ["tab", "cond"]
        );
        let kept = refresh_macros(
            &[Macro {
                name: "TAB".into(),
                data_type: MacroDataType::Identifier,
                value: "t1".into(),
            }],
            "select * from &tab where !w",
        );
        assert_eq!((kept[0].value.as_str(), kept[1].name.as_str()), ("t1", "w"));
        assert_eq!(
            limit_sql("sqlite", "select * from t;", 10, 20).as_deref(),
            Some("SELECT * FROM (\nselect * from t\n) AS ccl_page LIMIT 10 OFFSET 20")
        );
        assert_eq!(
            limit_sql("mysql", "select 1", 0, 5).as_deref(),
            Some("SELECT * FROM (\nselect 1\n) AS ccl_page LIMIT 18446744073709551615 OFFSET 5")
        );
        assert_eq!(
            limit_sql("duckdb", "select 1", 0, 0).as_deref(),
            Some("select 1")
        );
        assert_eq!(limit_sql("odbc", "select 1", 3, 0), None);
        // DB-17: only a SELECT (or a reading WITH) can be a derived table.
        assert_eq!(limit_sql("mysql", "show tables", 5, 0), None);
        assert_eq!(
            limit_sql(
                "postgres",
                "with x as (delete from t returning *) select * from x",
                5,
                0
            ),
            None
        );
        assert!(limit_sql("sqlite", "-- c\nwith x as (select 1) select * from x", 5, 0).is_some());
        assert_eq!(limit_sql("sqlite", "pragma table_info(t)", 5, 0), None);
        for v in [
            FieldValue::Null,
            FieldValue::Float(-1.25),
            FieldValue::Boolean(true),
            FieldValue::Blob(vec![0, 171]),
        ] {
            assert_eq!(decode(&encode(&v)), v);
        }
        assert_eq!(decode("x:é0"), FieldValue::Blob(vec![]));
        // Block comments hide parameters and macros.
        assert_eq!(param_names("select /* :a */ :b /* unclosed :c"), ["b"]);
        assert_eq!(macro_names("select /* &a */ &b"), ["b"]);
    }
}
