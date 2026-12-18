//! Free functions of the visual query builder: parameters, literals, drops on the canvas.

use super::*;

/// What the Totals cell of a field shows: its aggregate, or how it takes part in the grouping.
pub(super) fn totals_label(f: &QField, grouping: bool) -> String {
    if f.aggregate != Aggregate::None {
        f.aggregate.label().to_string()
    } else if f.group_by {
        "Group By".into()
    } else if !grouping {
        String::new()
    } else if f.table.is_none() && !f.column.trim().is_empty() && f.column.trim() != "*" {
        "Expression".into()
    } else if !f.show && !f.criteria.iter().all(|c| c.trim().is_empty()) {
        "Where".into()
    } else {
        String::new()
    }
}

/// Whether the connection is SQL Server through ODBC (its SQL has `TOP`, not `FETCH FIRST`): by the
/// driver or the DSN named in the definition.
pub fn is_sql_server(def: &ConnectionDef) -> bool {
    if !def.engine.eq_ignore_ascii_case("odbc") {
        return false;
    }
    [
        def.connection_string.as_str(),
        def.dsn.as_str(),
        def.database.as_str(),
    ]
    .iter()
    .any(|t| {
        let t = t.to_ascii_lowercase();
        t.contains("sql server")
            || t.contains("sqlserver")
            || t.contains("sqlncli")
            || t.contains("msodbcsql")
            || t.contains("mssql")
    })
}

/// Whether `pos` is inside the rectangle of size `w` x `h` whose corner is `origin` (the left and top
/// edges count, the right and bottom do not): where a drop lands on a canvas.
pub fn point_in(origin: Point, w: i32, h: i32, pos: Point) -> bool {
    let (x, y) = (pos.x - origin.x, pos.y - origin.y);
    x >= 0 && y >= 0 && x < w && y < h
}

/// The names a query's columns have for whoever reads it as a table.
pub(super) fn output_names(q: &Query) -> Vec<String> {
    q.fields
        .iter()
        .filter(|f| f.show)
        .map(|f| {
            if f.alias.is_empty() {
                f.column.clone()
            } else {
                f.alias.clone()
            }
        })
        .collect()
}

/// The column names of the rows of box `id` (row 0 is `*`).
pub(super) fn app_scene_columns(b: &Builder, id: u32) -> Option<Vec<String>> {
    let t = b.query.table(id)?;
    let mut out = vec!["*".to_string()];
    match &t.source {
        Source::Table(n) => match b.cte_columns(n) {
            Some(cols) => out.extend(cols),
            None => out.extend(b.schema.table(n)?.columns.iter().map(|c| c.name.clone())),
        },
        Source::Query(q) => out.extend(output_names(q)),
    }
    Some(out)
}

/// The rows of a table's box: `*` first, then its columns with their keys and types.
pub(super) fn table_rows(t: Option<&TableInfo>) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut star = Row::plain("* (all columns)");
    star.port = Some("*".into());
    star.dim = true;
    rows.push(star);
    if let Some(t) = t {
        for c in &t.columns {
            let pk = t
                .primary_key
                .iter()
                .any(|k| k.eq_ignore_ascii_case(&c.name));
            let fk = t
                .foreign_keys
                .iter()
                .any(|f| f.columns.iter().any(|k| k.eq_ignore_ascii_case(&c.name)));
            let mut r = Row::plain(c.name.clone());
            r.port = Some(c.name.clone());
            r.detail = Some(crate::designer::erd::short_type(&c.data_type));
            r.column = Some(ColumnMarks {
                pk,
                fk,
                nullable: c.nullable && !pk,
                missing: false,
            });
            rows.push(r);
        }
    }
    rows
}

/// A field typed in the blank row: `table.column`, `alias.column`, a column of the one table or the
/// only table with it, else an expression.
pub(super) fn resolve_field(q: &Query, schema: &Schema, text: &str) -> (Option<u32>, String) {
    let text = text.trim();
    if let Some((a, c)) = text.split_once('.')
        && let Some(t) = q
            .tables
            .iter()
            .find(|t| q.alias_of(t.id).eq_ignore_ascii_case(a.trim()))
    {
        return (Some(t.id), c.trim().to_string());
    }
    let plain = text
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '*');
    if q.tables.len() == 1 && plain {
        return (Some(q.tables[0].id), text.to_string());
    }
    // A column only one of the tables has belongs to it.
    if plain && text != "*" && !text.is_empty() {
        let owners: Vec<u32> = q
            .tables
            .iter()
            .filter(|t| matches!(&t.source, Source::Table(n) if schema.table(n).is_some_and(|info| info.column(text).is_some())))
            .map(|t| t.id)
            .collect();
        if let [only] = owners.as_slice() {
            return (Some(*only), text.to_string());
        }
    }
    (None, text.to_string())
}

/// `sql` with each `:name` replaced by the SQL literal of its value (a number as it is, anything else
/// quoted), outside strings and quoted names.
pub fn bind_parameters(sql: &str, values: &[(String, String)]) -> String {
    let b = sql.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    let mut quote = 0u8;
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
            // Whole characters: a byte of a multi-byte one is no character of its own.
            let ch = sql[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        } else if c == b'\'' || c == b'"' || c == b'`' {
            quote = c;
            out.push(c as char);
            i += 1;
        } else if c == b':'
            && i + 1 < b.len()
            && (b[i + 1].is_ascii_alphabetic() || b[i + 1] == b'_')
            && (i == 0 || b[i - 1] != b':')
        {
            let start = i + 1;
            let mut e = start;
            while e < b.len() && (b[e].is_ascii_alphanumeric() || b[e] == b'_') {
                e += 1;
            }
            let name = &sql[start..e];
            match values.iter().find(|(n, _)| n == name) {
                Some((_, v)) => out.push_str(&literal(v)),
                None => out.push_str(&sql[i..e]),
            }
            i = e;
        } else {
            // Bytes of a multi-byte character pass through unchanged.
            let ch = sql[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// The `Params` of a query component for `values` (typed by what they look like: a whole number, a
/// number, `NULL`, or text), so the engine binds them and nothing is pasted into the SQL.
pub fn param_items(values: &[(String, String)]) -> Value {
    param_items_typed(values, &[])
}

/// [`param_items`] where `kinds` (name, declared type) say what a parameter is: Text stays text
/// whatever it looks like, Integer and Decimal are numbers; Auto, Date and Boolean are guessed (a
/// date or a flag goes as text).
pub fn param_items_typed(values: &[(String, String)], kinds: &[(String, String)]) -> Value {
    Value::Items(
        values
            .iter()
            .map(|(name, v)| {
                let t = v.trim();
                let declared = kinds
                    .iter()
                    .find(|(n, _)| n == name)
                    .map_or("", |(_, k)| k.as_str());
                let (kind, text) = if t.eq_ignore_ascii_case("null") {
                    ("ftInteger", String::new())
                } else if declared == "Text" {
                    ("ftString", v.clone())
                } else if declared == "Integer" && t.parse::<i64>().is_ok() {
                    ("ftLargeint", t.to_string())
                } else if declared == "Decimal" && is_number(t) {
                    ("ftFloat", t.to_string())
                } else if t.parse::<i64>().is_ok() && declared != "Date" {
                    ("ftLargeint", t.to_string())
                } else if is_number(t) {
                    ("ftFloat", t.to_string())
                } else {
                    ("ftString", v.clone())
                };
                vec![
                    ("Name".to_string(), Value::Str(name.clone())),
                    ("DataType".to_string(), Value::Ident(kind.into())),
                    ("Value".to_string(), Value::Str(text)),
                ]
            })
            .collect(),
    )
}

/// The criterion for a value: a number as it is, anything else quoted (`= 'x'` is written `x`).
pub(super) fn condition_text(v: &str) -> String {
    let t = v.trim();
    if is_number(t) {
        t.to_string()
    } else {
        format!("'{}'", t.replace('\'', "''"))
    }
}

/// Whether `t` is written as a number: digits, sign, point and exponent (`inf` and `NaN` parse
/// as floats but are no SQL numbers).
fn is_number(t: &str) -> bool {
    !t.is_empty()
        && t.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.' | b'e' | b'E'))
        && t.parse::<f64>().is_ok()
}

/// A typed value as an SQL literal.
pub fn literal(v: &str) -> String {
    let t = v.trim();
    if t.eq_ignore_ascii_case("null") {
        "NULL".into()
    } else if is_number(t) {
        t.to_string()
    } else {
        format!("'{}'", t.replace('\'', "''"))
    }
}

/// Whether `pos` (the IDE's client coordinates) is over a visual query's canvas.
pub fn over_canvas(ide: &mut Ide, app: &mut App, pos: Point) -> bool {
    ide.with_feature::<QbeFeature, _>(app, |f, ide, app| f.builder_at(ide, app, pos).is_some())
        .unwrap_or(false)
}

/// Tables dropped from the Database Explorer: onto a canvas they join its query (`true`).
pub fn drop_on_canvas(ide: &mut Ide, app: &mut App, items: &[DbItem], pos: Point) -> bool {
    ide.with_feature::<QbeFeature, _>(app, |f, ide, app| f.drop_items(ide, app, items, pos))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_bind_as_literals_and_text_keeps_its_characters() {
        assert_eq!(literal("12.5"), "12.5");
        assert_eq!(literal("NaN"), "'NaN'");
        assert_eq!(condition_text("inf"), "'inf'");
        let vals = [("n".to_string(), "Zoë".to_string())];
        assert_eq!(
            bind_parameters("select 'café', \"Ä\" where x = :n", &vals),
            "select 'café', \"Ä\" where x = 'Zoë'"
        );
    }
}
