//! The objects of a database beyond its tables: views (with their queries), triggers, the enum
//! and domain types, and the `CREATE INDEX` text of its indexes.  The schema reader of CCL lists
//! views by name only; this module holds the catalog queries that read the rest, per dialect,
//! and turns their rows into definitions the schema compare can match.  No database here: the
//! designer runs the queries and hands the rows over.

use super::ddl::{Change, IndexDef, TableDef, TriggerDef, ViewDef};
use super::dialect::Dialect;
use super::lexer::{TokenKind, tokenize};

/// What a probe reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    Views,
    Triggers,
    Types,
    Indexes,
}

/// An enum or a domain type (PostgreSQL, DuckDB enums).
#[derive(Clone, Debug, PartialEq)]
pub struct TypeDef {
    pub schema: String,
    pub name: String,
    /// The labels of an enum; empty for a domain.
    pub labels: Vec<String>,
    /// The base type of a domain.
    pub base: String,
}

impl TypeDef {
    pub fn qualified(&self) -> String {
        if self.schema.is_empty() || self.schema == "public" {
            self.name.clone()
        } else {
            format!("{}.{}", self.schema, self.name)
        }
    }
}

/// A `CREATE INDEX` statement of the catalog and the table it belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexSql {
    pub table: String,
    pub name: String,
    pub sql: String,
}

/// Everything beyond the tables.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Objects {
    pub views: Vec<ViewDef>,
    pub triggers: Vec<TriggerDef>,
    pub types: Vec<TypeDef>,
    pub indexes: Vec<IndexSql>,
}

impl Objects {
    pub fn is_empty(&self) -> bool {
        self.views.is_empty()
            && self.triggers.is_empty()
            && self.types.is_empty()
            && self.indexes.is_empty()
    }

    /// The names of the types a column may have beside the built-in ones (enums, domains).
    pub fn type_names(&self) -> Vec<String> {
        self.types.iter().map(TypeDef::qualified).collect()
    }
}

/// The catalog queries of a dialect.  Every query returns the same columns per probe:
/// views `(schema, name, definition, kind)`, triggers `(schema, name, table, sql)`, types
/// `(schema, name, kind, labels-or-base)`, indexes `(schema, name, table, sql)`; the schema is
/// empty where the database has no schemas to show.
pub fn probes(d: Dialect) -> Vec<(Probe, &'static str)> {
    match d {
        Dialect::Sqlite => vec![
            (
                Probe::Views,
                "SELECT '', name, sql, 'view' FROM sqlite_master WHERE type = 'view' ORDER BY name",
            ),
            (
                Probe::Triggers,
                "SELECT '', name, tbl_name, sql FROM sqlite_master WHERE type = 'trigger' ORDER BY name",
            ),
            (
                Probe::Indexes,
                "SELECT '', name, tbl_name, sql FROM sqlite_master WHERE type = 'index' AND sql IS NOT NULL ORDER BY name",
            ),
        ],
        Dialect::Postgres => vec![
            (
                Probe::Views,
                "SELECT schemaname, viewname, definition, 'view' FROM pg_views WHERE schemaname NOT IN ('pg_catalog', 'information_schema') \
                 UNION ALL SELECT schemaname, matviewname, definition, 'matview' FROM pg_matviews WHERE schemaname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1, 2",
            ),
            (
                Probe::Triggers,
                "SELECT n.nspname, t.tgname, c.relname, pg_get_triggerdef(t.oid) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE NOT t.tgisinternal AND n.nspname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1, 3, 2",
            ),
            (
                Probe::Types,
                "SELECT n.nspname, t.typname, t.typtype::text, COALESCE((SELECT string_agg(e.enumlabel, ',' ORDER BY e.enumsortorder) FROM pg_enum e WHERE e.enumtypid = t.oid), pg_catalog.format_type(t.typbasetype, t.typtypmod)) \
                 FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace WHERE t.typtype IN ('e', 'd') AND n.nspname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1, 2",
            ),
            (
                Probe::Indexes,
                "SELECT schemaname, indexname, tablename, indexdef FROM pg_indexes WHERE schemaname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1, 3, 2",
            ),
        ],
        Dialect::MySql => vec![
            (
                Probe::Views,
                "SELECT '', table_name, view_definition, 'view' FROM information_schema.views WHERE table_schema = DATABASE() ORDER BY table_name",
            ),
            (
                Probe::Triggers,
                "SELECT '', trigger_name, event_object_table, CONCAT('CREATE TRIGGER ', trigger_name, ' ', action_timing, ' ', event_manipulation, ' ON ', event_object_table, ' FOR EACH ROW ', action_statement) \
                 FROM information_schema.triggers WHERE trigger_schema = DATABASE() ORDER BY trigger_name",
            ),
        ],
        Dialect::DuckDb => vec![
            (
                Probe::Views,
                "SELECT '', view_name, sql, 'view' FROM duckdb_views() WHERE NOT internal AND schema_name = 'main' ORDER BY view_name",
            ),
            (
                Probe::Types,
                "SELECT '', type_name, 'e', array_to_string(CAST(labels AS VARCHAR[]), ',') FROM duckdb_types() WHERE NOT internal AND logical_type = 'ENUM' ORDER BY type_name",
            ),
            (
                Probe::Indexes,
                "SELECT '', index_name, table_name, sql FROM duckdb_indexes() WHERE sql IS NOT NULL ORDER BY index_name",
            ),
        ],
        Dialect::Generic => vec![(
            Probe::Views,
            "SELECT table_schema, table_name, view_definition, 'view' FROM information_schema.views ORDER BY table_name",
        )],
    }
}

/// Reads the rows of `probe` into `out`.
pub fn read(d: Dialect, probe: Probe, rows: &[Vec<String>], out: &mut Objects) {
    let cell =
        |r: &Vec<String>, i: usize| r.get(i).map(|s| s.trim().to_string()).unwrap_or_default();
    for r in rows {
        let (schema, name) = (cell(r, 0), cell(r, 1));
        if name.is_empty() {
            continue;
        }
        // "public" and "main" are the default schemas: the schema compare matches by bare name anyway.
        let schema = if matches!(schema.as_str(), "public" | "main" | "dbo") {
            String::new()
        } else {
            schema
        };
        match probe {
            Probe::Views => out.views.push(ViewDef {
                schema,
                name,
                body: view_body(&cell(r, 2)),
                materialized: cell(r, 3) == "matview",
            }),
            Probe::Triggers => out.triggers.push(TriggerDef {
                schema,
                name,
                table: cell(r, 2),
                sql: cell(r, 3),
            }),
            Probe::Types => {
                let (kind, rest) = (cell(r, 2), cell(r, 3));
                let is_enum = kind == "e";
                out.types.push(TypeDef {
                    schema,
                    name,
                    labels: if is_enum {
                        rest.split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect()
                    } else {
                        Vec::new()
                    },
                    base: if is_enum { String::new() } else { rest },
                });
            }
            Probe::Indexes => out.indexes.push(IndexSql {
                table: cell(r, 2),
                name,
                sql: cell(r, 3),
            }),
        }
    }
    let _ = d;
}

/// The query of a view: what follows the `AS` of a `CREATE VIEW` statement, or the text itself
/// when it is a bare query (PostgreSQL and MySQL report the query alone).
pub fn view_body(text: &str) -> String {
    let t = text.trim().trim_end_matches(';').trim();
    let up = t.to_ascii_uppercase();
    if !up.starts_with("CREATE") {
        return t.to_string();
    }
    // The first top-level AS after VIEW.
    let toks = tokenize(t, Dialect::Generic);
    let mut seen_view = false;
    let mut depth = 0i32;
    for tok in &toks {
        let s = tok.text(t);
        match tok.kind {
            TokenKind::Punct if s == "(" => depth += 1,
            TokenKind::Punct if s == ")" => depth -= 1,
            TokenKind::Word if s.eq_ignore_ascii_case("view") => seen_view = true,
            TokenKind::Word if seen_view && depth == 0 && s.eq_ignore_ascii_case("as") => {
                return t[tok.end..].trim().to_string();
            }
            _ => {}
        }
    }
    t.to_string()
}

/// A text with comments and blanks removed and keywords in one case, for comparing definitions
/// that differ in layout only.
pub fn normalize(sql: &str) -> String {
    let toks = tokenize(sql, Dialect::Generic);
    let mut out = String::new();
    for t in toks.iter().filter(|t| !t.is_comment()) {
        let s = t.text(sql);
        if !out.is_empty() {
            out.push(' ');
        }
        match t.kind {
            TokenKind::Word => out.push_str(&s.to_ascii_lowercase()),
            TokenKind::QuotedIdent => {
                out.push_str(&s[1..s.len().saturating_sub(1)].to_ascii_lowercase())
            }
            _ => out.push_str(s),
        }
    }
    out.replace("( ", "(")
        .replace(" )", ")")
        .replace(" ,", ",")
        .replace(" ;", ";")
}

fn bare(name: &str) -> String {
    ccl::db::schema::split_table_name(name)
        .1
        .to_ascii_lowercase()
}

/// The view and trigger changes that make `from` (the target) like `to`, in the target's dialect.
/// Views and triggers are matched by name; a definition differing only in layout is the same.
pub fn diff(from: &Objects, to: &Objects) -> Vec<Change> {
    let mut out = Vec::new();
    for w in &to.views {
        match from.views.iter().find(|h| bare(&h.name) == bare(&w.name)) {
            None => out.push(Change::CreateView(w.clone())),
            Some(h) => {
                if normalize(&h.body) != normalize(&w.body) || h.materialized != w.materialized {
                    let mut target = w.clone();
                    target.schema = h.schema.clone();
                    target.name = h.name.clone();
                    out.push(Change::ReplaceView {
                        from: h.clone(),
                        to: target,
                    });
                }
            }
        }
    }
    for h in &from.views {
        if !to.views.iter().any(|w| bare(&w.name) == bare(&h.name)) {
            out.push(Change::DropView(h.clone()));
        }
    }
    for w in &to.triggers {
        match from
            .triggers
            .iter()
            .find(|h| bare(&h.name) == bare(&w.name) && bare(&h.table) == bare(&w.table))
        {
            None => out.push(Change::CreateTrigger(w.clone())),
            Some(h) => {
                if normalize(&h.sql) != normalize(&w.sql) {
                    out.push(Change::ReplaceTrigger {
                        from: h.clone(),
                        to: w.clone(),
                    });
                }
            }
        }
    }
    for h in &from.triggers {
        if !to
            .triggers
            .iter()
            .any(|w| bare(&w.name) == bare(&h.name) && bare(&w.table) == bare(&h.table))
        {
            out.push(Change::DropTrigger(h.clone()));
        }
    }
    out
}

// ---- index options -------------------------------------------------------------------------

/// Reads a `CREATE INDEX` statement into an index definition: its columns or expressions with
/// their options, the access method, the `INCLUDE` list and the `WHERE` of a partial index.
pub fn parse_index(sql: &str) -> Option<(String, IndexDef)> {
    let toks: Vec<_> = tokenize(sql, Dialect::Generic)
        .into_iter()
        .filter(|t| !t.is_comment())
        .collect();
    let word = |i: usize, w: &str| {
        toks.get(i)
            .is_some_and(|t| t.kind == TokenKind::Word && t.text(sql).eq_ignore_ascii_case(w))
    };
    let mut i = 0;
    if !word(i, "create") {
        return None;
    }
    i += 1;
    let unique = word(i, "unique");
    if unique {
        i += 1;
    }
    if !word(i, "index") {
        return None;
    }
    i += 1;
    if word(i, "concurrently") {
        i += 1;
    }
    if word(i, "if") && word(i + 1, "not") && word(i + 2, "exists") {
        i += 3;
    }
    // name ON [ONLY] table
    let mut name_end = i;
    while name_end < toks.len() && !word(name_end, "on") {
        name_end += 1;
    }
    let name_text = &sql[toks.get(i)?.start..toks.get(name_end.checked_sub(1)?)?.end];
    let name = ccl::db::schema::split_table_name(name_text).1;
    i = name_end + 1;
    if word(i, "only") {
        i += 1;
    }
    // The table: words and dots up to USING or the opening parenthesis.
    while i < toks.len() && !(word(i, "using") || toks[i].text(sql) == "(") {
        i += 1;
    }
    let mut method = String::new();
    if word(i, "using") {
        method = toks.get(i + 1)?.text(sql).to_string();
        i += 2;
    }
    if toks.get(i)?.text(sql) != "(" {
        return None;
    }
    // The key list: items split at depth-1 commas.
    let mut depth = 0;
    let mut item_start = toks.get(i + 1)?.start;
    let mut items: Vec<(usize, usize)> = Vec::new();
    let mut close = None;
    let mut k = i;
    while k < toks.len() {
        match toks[k].text(sql) {
            "(" => depth += 1,
            ")" => {
                depth -= 1;
                if depth == 0 {
                    items.push((item_start, toks[k].start));
                    close = Some(k);
                    break;
                }
            }
            "," if depth == 1 => {
                items.push((item_start, toks[k].start));
                item_start = toks.get(k + 1)?.start;
            }
            _ => {}
        }
        k += 1;
    }
    let close = close?;
    let mut columns = Vec::new();
    let mut options = Vec::new();
    for (a, b) in items {
        let (col, opt) = split_item(sql[a..b].trim());
        columns.push(col);
        options.push(opt);
    }
    while options.last().is_some_and(String::is_empty) {
        options.pop();
    }
    let mut include = Vec::new();
    let mut where_clause = None;
    let mut j = close + 1;
    if word(j, "include") && toks.get(j + 1).is_some_and(|t| t.text(sql) == "(") {
        let mut d = 0;
        j += 1;
        while j < toks.len() {
            match toks[j].text(sql) {
                "(" => d += 1,
                ")" => {
                    d -= 1;
                    if d == 0 {
                        j += 1;
                        break;
                    }
                }
                s if toks[j].kind == TokenKind::Word || toks[j].kind == TokenKind::QuotedIdent => {
                    include.push(s.trim_matches('"').to_string())
                }
                _ => {}
            }
            j += 1;
        }
    }
    if word(j, "where") {
        where_clause = Some(
            sql[toks[j].end..]
                .trim()
                .trim_end_matches(';')
                .trim()
                .to_string(),
        );
    }
    Some((
        name.clone(),
        IndexDef {
            name,
            columns,
            unique,
            where_clause,
            method: method.to_ascii_lowercase(),
            include,
            column_options: options,
        },
    ))
}

/// An index key as one line of text: `name DESC, lower(email)`.
pub fn key_list_text(columns: &[String], options: &[String]) -> String {
    columns
        .iter()
        .enumerate()
        .map(
            |(i, c)| match options.get(i).map(|o| o.trim()).filter(|o| !o.is_empty()) {
                Some(o) => format!("{c} {o}"),
                None => c.clone(),
            },
        )
        .collect::<Vec<_>>()
        .join(", ")
}

/// The other way: the columns (or expressions) and their options of a key written as a line.
pub fn parse_key_list(text: &str) -> (Vec<String>, Vec<String>) {
    let mut items = Vec::new();
    let (mut depth, mut start) = (0i32, 0usize);
    let toks = tokenize(text, Dialect::Generic);
    for t in &toks {
        match t.text(text) {
            "(" => depth += 1,
            ")" => depth -= 1,
            "," if depth == 0 => {
                items.push(&text[start..t.start]);
                start = t.end;
            }
            _ => {}
        }
    }
    items.push(&text[start..]);
    let mut columns = Vec::new();
    let mut options = Vec::new();
    for item in items.into_iter().map(str::trim).filter(|i| !i.is_empty()) {
        let (c, o) = split_item(item);
        columns.push(c);
        options.push(o);
    }
    while options.last().is_some_and(String::is_empty) {
        options.pop();
    }
    (columns, options)
}

/// One key item: a plain column (quotes removed) or an expression, and its trailing options.
fn split_item(item: &str) -> (String, String) {
    let toks = tokenize(item, Dialect::Generic);
    // Trailing option words: DESC, ASC, NULLS FIRST/LAST, COLLATE x, an operator class.
    let mut cut = item.len();
    let mut k = toks.len();
    while k > 0 {
        let t = &toks[k - 1];
        let s = t.text(item);
        let up = s.to_ascii_uppercase();
        if t.kind == TokenKind::Word && matches!(up.as_str(), "DESC" | "ASC" | "FIRST" | "LAST") {
            cut = t.start;
            k -= 1;
            if matches!(up.as_str(), "FIRST" | "LAST")
                && k > 0
                && toks[k - 1].text(item).eq_ignore_ascii_case("nulls")
            {
                cut = toks[k - 1].start;
                k -= 1;
            }
        } else if k >= 2
            && toks[k - 2].kind == TokenKind::Word
            && toks[k - 2].text(item).eq_ignore_ascii_case("collate")
        {
            cut = toks[k - 2].start;
            k -= 2;
        } else {
            break;
        }
    }
    let (head, tail) = item.split_at(cut);
    let head = head.trim();
    let col = if head.starts_with('"')
        && head.ends_with('"')
        && head.len() > 2
        && !head[1..head.len() - 1].contains('"')
    {
        head[1..head.len() - 1].to_string()
    } else {
        head.trim_matches('`').to_string()
    };
    (col, tail.trim().to_string())
}

/// Gives the indexes of `tables` the options the catalog's `CREATE INDEX` text shows (method,
/// `INCLUDE`, `WHERE`, `DESC`, expressions), and adds the expression indexes the schema reader
/// leaves out.
pub fn apply_index_options(tables: &mut [TableDef], objects: &Objects) {
    for ix in &objects.indexes {
        let Some((name, def)) = parse_index(&ix.sql) else {
            continue;
        };
        let Some(t) = tables
            .iter_mut()
            .find(|t| t.name.eq_ignore_ascii_case(&bare(&ix.table)))
        else {
            continue;
        };
        match t
            .indexes
            .iter_mut()
            .find(|i| i.name.eq_ignore_ascii_case(&name))
        {
            Some(existing) => {
                // The columns the schema reader found stay; the options come from the statement.
                if existing.columns.len() == def.columns.len() {
                    existing.column_options = def.column_options.clone();
                    existing.columns = def.columns.clone();
                }
                existing.method = def.method.clone();
                existing.include = def.include.clone();
                existing.where_clause = def.where_clause.clone();
            }
            None => {
                if !name.starts_with("sqlite_autoindex") {
                    t.indexes.push(def);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_bodies_lose_their_create_statement() {
        assert_eq!(view_body("CREATE VIEW v AS SELECT 1"), "SELECT 1");
        assert_eq!(
            view_body("CREATE VIEW v (a, b) AS\n SELECT 1, 2;"),
            "SELECT 1, 2"
        );
        assert_eq!(
            view_body("create or replace view public.v as select a from t"),
            "select a from t"
        );
        assert_eq!(view_body("SELECT a FROM t;"), "SELECT a FROM t");
    }

    #[test]
    fn layout_is_not_a_difference() {
        assert_eq!(
            normalize("SELECT  a ,\n b FROM  \"T\" -- note\nWHERE x = 1"),
            normalize("select a, b from t where x = 1")
        );
        assert_ne!(normalize("select a from t"), normalize("select b from t"));
    }

    fn objects(views: &[(&str, &str)], triggers: &[(&str, &str, &str)]) -> Objects {
        let mut o = Objects::default();
        read(
            Dialect::Sqlite,
            Probe::Views,
            &views
                .iter()
                .map(|(n, b)| vec![String::new(), n.to_string(), b.to_string(), "view".into()])
                .collect::<Vec<_>>(),
            &mut o,
        );
        read(
            Dialect::Sqlite,
            Probe::Triggers,
            &triggers
                .iter()
                .map(|(n, t, s)| vec![String::new(), n.to_string(), t.to_string(), s.to_string()])
                .collect::<Vec<_>>(),
            &mut o,
        );
        o
    }

    #[test]
    fn views_and_triggers_are_matched_by_name() {
        let target = objects(
            &[
                ("big", "CREATE VIEW big AS SELECT * FROM t WHERE x > 1"),
                ("gone", "CREATE VIEW gone AS SELECT 1"),
            ],
            &[(
                "trg",
                "t",
                "CREATE TRIGGER trg AFTER INSERT ON t BEGIN SELECT 1; END",
            )],
        );
        let source = objects(
            &[
                ("big", "CREATE VIEW big AS SELECT * FROM t WHERE x > 5"),
                ("fresh", "CREATE VIEW fresh AS SELECT 2"),
            ],
            &[
                (
                    "trg",
                    "t",
                    "CREATE TRIGGER trg AFTER INSERT ON t BEGIN SELECT 2; END",
                ),
                (
                    "t2",
                    "t",
                    "CREATE TRIGGER t2 AFTER DELETE ON t BEGIN SELECT 1; END",
                ),
            ],
        );
        let ch = diff(&target, &source);
        let text: Vec<String> = ch.iter().map(Change::describe).collect();
        assert_eq!(
            text,
            [
                "Change the query of view big",
                "Create view fresh",
                "Drop view gone",
                "Change trigger trg on t",
                "Create trigger t2 on t"
            ]
        );
        // The same objects, written with other blanks: no change.
        let same = objects(
            &[(
                "big",
                "CREATE VIEW big AS\n  SELECT *\n  FROM t\n  WHERE x > 1",
            )],
            &[],
        );
        let one = objects(
            &[("big", "CREATE VIEW big AS SELECT * FROM t WHERE x > 1")],
            &[],
        );
        assert!(diff(&one, &same).is_empty());
    }

    #[test]
    fn index_statements_are_read_into_definitions() {
        let (name, d) = parse_index("CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS public.ix_people ON ONLY public.people USING gin (name DESC, lower(email) COLLATE \"C\", \"Born\") INCLUDE (id) WHERE born > 18").unwrap();
        assert_eq!(name, "ix_people");
        assert!(d.unique);
        assert_eq!(d.method, "gin");
        assert_eq!(d.columns, ["name", "lower(email)", "Born"]);
        assert_eq!(d.column_options, ["DESC", "COLLATE \"C\""]);
        assert_eq!(d.include, ["id"]);
        assert_eq!(d.where_clause.as_deref(), Some("born > 18"));
        let (_, d) = parse_index("CREATE INDEX ix ON t (a, b)").unwrap();
        assert_eq!(
            (
                d.columns.len(),
                d.method.as_str(),
                d.include.len(),
                d.where_clause.is_none(),
                d.column_options.len()
            ),
            (2, "", 0, true, 0)
        );
        assert!(parse_index("CREATE TABLE t (a int)").is_none());
        assert!(parse_index("CREATE INDEX broken ON t").is_none());
    }

    #[test]
    fn catalog_index_text_gives_the_designer_its_options() {
        let mut t = TableDef::new("people");
        t.columns
            .push(super::super::ddl::ColumnDef::new("name", "text"));
        t.indexes.push(IndexDef {
            name: "ix_name".into(),
            columns: vec!["name".into()],
            ..Default::default()
        });
        let mut o = Objects::default();
        o.indexes.push(IndexSql {
            table: "people".into(),
            name: "ix_name".into(),
            sql: "CREATE INDEX ix_name ON people (name DESC) WHERE name <> ''".into(),
        });
        o.indexes.push(IndexSql {
            table: "people".into(),
            name: "ix_lower".into(),
            sql: "CREATE INDEX ix_lower ON people (lower(name))".into(),
        });
        let mut tables = vec![t];
        apply_index_options(&mut tables, &o);
        assert_eq!(tables[0].indexes[0].column_options, ["DESC"]);
        assert_eq!(
            tables[0].indexes[0].where_clause.as_deref(),
            Some("name <> ''")
        );
        assert_eq!(
            tables[0].indexes[1].columns,
            ["lower(name)"],
            "an expression index the schema reader skipped"
        );
    }

    #[test]
    fn key_lists_round_trip_through_text() {
        let (c, o) = parse_key_list("name DESC, lower(email), \"Born\" COLLATE nocase");
        assert_eq!(c, ["name", "lower(email)", "Born"]);
        assert_eq!(o, ["DESC", "", "COLLATE nocase"]);
        assert_eq!(
            key_list_text(&c, &o),
            "name DESC, lower(email), Born COLLATE nocase"
        );
        assert_eq!(
            parse_key_list("a, b"),
            (vec!["a".to_string(), "b".to_string()], vec![])
        );
        assert_eq!(parse_key_list("coalesce(a, b) DESC").0, ["coalesce(a, b)"]);
        assert_eq!(parse_key_list("").0.len(), 0);
    }

    #[test]
    fn probes_exist_per_dialect() {
        assert!(
            probes(Dialect::Sqlite)
                .iter()
                .any(|(p, _)| *p == Probe::Triggers)
        );
        assert!(
            probes(Dialect::Postgres)
                .iter()
                .any(|(p, q)| *p == Probe::Types && q.contains("pg_enum"))
        );
        assert!(
            probes(Dialect::MySql)
                .iter()
                .any(|(p, _)| *p == Probe::Views)
        );
        assert!(
            probes(Dialect::Generic)
                .iter()
                .all(|(p, _)| *p == Probe::Views)
        );
    }

    /// The SQLite probes run against a real database and return the view, trigger and index we made.
    #[test]
    fn the_sqlite_probes_read_the_views_triggers_and_indexes_of_a_database() {
        use crate::dbspec::{ConnectionSpec, DbEngine};
        use crate::sqlrun::run::{self, Outcome};
        let dir = std::env::temp_dir().join(format!("forge_sql_probes_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.db");
        let _ = std::fs::remove_file(&file);
        let mut app = ccl::app::App::headless();
        let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
        app[c].set_database_name(file.display().to_string());
        app[c]
            .execute(
                "CREATE TABLE t (id integer PRIMARY KEY, x integer); CREATE INDEX ix_x ON t (x); \
                 CREATE VIEW big AS SELECT * FROM t WHERE x > 1; \
                 CREATE TRIGGER trg AFTER INSERT ON t BEGIN SELECT 1; END",
            )
            .unwrap();
        app.destroy(c);
        let spec = ConnectionSpec {
            engine: DbEngine::Sqlite,
            database: file.display().to_string(),
            ..Default::default()
        };
        let conn = run::connect(&mut app, &spec, false).expect("connects");
        let names = |app: &mut ccl::app::App, probe: Probe| -> Vec<String> {
            let sql = probes(Dialect::Sqlite)
                .into_iter()
                .find(|(p, _)| *p == probe)
                .expect("a probe")
                .1;
            match run::run_statement(app, conn, DbEngine::Sqlite, sql, 100, 0).unwrap() {
                Outcome::Rows(r) => r.rows.iter().map(|row| row[1].text.clone()).collect(),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(names(&mut app, Probe::Views), ["big"]);
        assert_eq!(names(&mut app, Probe::Triggers), ["trg"]);
        assert_eq!(names(&mut app, Probe::Indexes), ["ix_x"]);
        run::disconnect(&mut app, conn);
        let _ = std::fs::remove_dir_all(dir);
    }
}
