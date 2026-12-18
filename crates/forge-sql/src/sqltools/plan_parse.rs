//! Readers of each engine's plan output, into the common [`Plan`]: SQLite's `EXPLAIN QUERY PLAN`
//! rows, PostgreSQL's `EXPLAIN (FORMAT JSON)`, MySQL's `EXPLAIN FORMAT=JSON` (both versions of
//! its layout), `FORMAT=TREE` / `EXPLAIN ANALYZE` text and the classic table, and DuckDB's boxes.
//! The tests read real output captured from the engines (`crates/final-forge/tests/fixtures/plans`).

use serde_json::Value;

use super::dialect::Dialect;
use super::plan::{Kind, Plan, PlanNode};
use crate::sqlrun::result::ResultSet;

/// Reads the result of the statement [`super::plan::explain_sql`] made.
pub fn parse_result(dialect: Dialect, rs: &ResultSet) -> Result<Plan, String> {
    let col = |name: &str| {
        rs.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
    };
    match dialect {
        Dialect::Sqlite => {
            let (Some(id), Some(parent), Some(detail)) = (col("id"), col("parent"), col("detail"))
            else {
                return Err("not an EXPLAIN QUERY PLAN result".into());
            };
            let rows: Vec<(i64, i64, String)> = rs
                .rows
                .iter()
                .map(|r| {
                    (
                        r[id].text.trim().parse().unwrap_or(0),
                        r[parent].text.trim().parse().unwrap_or(0),
                        r[detail].text.clone(),
                    )
                })
                .collect();
            parse_sqlite(&rows)
        }
        Dialect::Postgres => {
            let text = last_column(rs);
            let t = text.trim_start();
            if t.starts_with('[') || t.starts_with('{') {
                parse_pg_json(&text)
            } else {
                Err("the plan is not in JSON".into())
            }
        }
        Dialect::MySql => {
            if rs.columns.len() > 2 && col("select_type").is_some() {
                return parse_mysql_classic(rs);
            }
            let text = last_column(rs);
            let t = text.trim_start();
            if t.starts_with('{') {
                parse_mysql_json(&text)
            } else {
                parse_mysql_tree(&text)
            }
        }
        Dialect::DuckDb => parse_duckdb(&last_column(rs)),
        Dialect::Generic => Err("no plan reader for this engine".into()),
    }
}

/// The text of the last column of all rows, one row a line (the plan's text or JSON).
fn last_column(rs: &ResultSet) -> String {
    rs.rows
        .iter()
        .map(|r| r.last().map(|c| c.text.clone()).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

fn num(v: &Value, key: &str) -> Option<f64> {
    match v.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn text(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| x.to_string())
            })
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

fn finish(engine: Dialect, sql: &str, analyzed: bool, root: PlanNode) -> Plan {
    let mut p = Plan {
        engine: engine.name().into(),
        sql: sql.into(),
        analyzed,
        root,
        ..Default::default()
    };
    p.finish();
    p
}

// ---- SQLite -----------------------------------------------------------------------------------

/// `(id, parent, detail)` rows of `EXPLAIN QUERY PLAN`.
pub fn parse_sqlite(rows: &[(i64, i64, String)]) -> Result<Plan, String> {
    if rows.is_empty() {
        return Err("the plan is empty".into());
    }
    fn build(rows: &[(i64, i64, String)], parent: i64, seen: &mut Vec<i64>) -> Vec<PlanNode> {
        let mut out = Vec::new();
        for (id, p, detail) in rows {
            if *p != parent || seen.contains(id) {
                continue;
            }
            seen.push(*id);
            let mut n = sqlite_node(detail);
            n.children = build(rows, *id, seen);
            out.push(n);
        }
        out
    }
    let mut seen = Vec::new();
    let roots = build(rows, 0, &mut seen);
    if roots.is_empty() {
        return Err("the plan has no root".into());
    }
    let mut root = PlanNode::new("Query", Kind::Other);
    root.children = roots;
    Ok(finish(Dialect::Sqlite, "", false, root))
}

fn sqlite_node(detail: &str) -> PlanNode {
    let d = detail.trim();
    let up = d.to_ascii_uppercase();
    let mut n = PlanNode::new(d, Kind::Other);
    n.detail = d.to_string();
    let words: Vec<&str> = d.split_whitespace().collect();
    if up.starts_with("SCAN ") || up.starts_with("SEARCH ") {
        let search = up.starts_with("SEARCH");
        let mut i = 1;
        // `SCAN TABLE t` in older versions.
        if words
            .get(1)
            .is_some_and(|w| w.eq_ignore_ascii_case("TABLE"))
        {
            i = 2;
        }
        let table = words.get(i).copied().unwrap_or("").to_string();
        n.relation = table.clone();
        let using = up.find(" USING ");
        if let Some(u) = using {
            let tail = &d[u + 7..];
            let tail_up = tail.to_ascii_uppercase();
            let covering = tail_up.starts_with("COVERING INDEX");
            let skip = if covering {
                2
            } else if tail_up.starts_with("INDEX") {
                1
            } else {
                0
            };
            if tail_up.starts_with("INTEGER PRIMARY KEY") || tail_up.starts_with("PRIMARY KEY") {
                n.index = "rowid".into();
            } else if tail_up.starts_with("AUTOMATIC") {
                n.index = "automatic index".into();
            } else {
                n.index = tail.split_whitespace().nth(skip).unwrap_or("").to_string();
            }
            n.kind = if covering {
                Kind::IndexOnly
            } else {
                Kind::IndexScan
            };
            n.op = if search { "Index Search" } else { "Index Scan" }.into();
            if let Some(p) = tail.find('(') {
                n.detail = tail[p..].to_string();
                n.set_prop(
                    "Index Cond",
                    tail[p..].trim_matches(|c| c == '(' || c == ')'),
                );
            }
        } else if search {
            n.kind = Kind::IndexScan;
            n.op = "Search".into();
        } else if table.eq_ignore_ascii_case("CONSTANT") {
            n.op = d.to_string();
            n.relation.clear();
        } else {
            n.kind = Kind::SeqScan;
            n.op = "Scan".into();
            n.detail.clear();
        }
        if table.starts_with('(') || table.eq_ignore_ascii_case("SUBQUERY") {
            n.relation = format!("<{}>", table.trim_matches(|c| c == '(' || c == ')'));
        }
    } else if up.starts_with("USE TEMP B-TREE") {
        n.kind = if up.contains("ORDER BY") {
            Kind::Sort
        } else if up.contains("GROUP BY") {
            Kind::Aggregate
        } else {
            Kind::Other
        };
    } else if up.starts_with("COMPOUND") || up.starts_with("MERGE") {
        n.kind = Kind::Join;
    } else if up.starts_with("MATERIALIZE")
        || up.starts_with("CO-ROUTINE")
        || up.starts_with("LIST SUBQUERY")
        || up.starts_with("CORRELATED")
    {
        n.kind = Kind::Materialize;
    }
    n
}

// ---- PostgreSQL -------------------------------------------------------------------------------

pub fn parse_pg_json(text_in: &str) -> Result<Plan, String> {
    let v: Value = serde_json::from_str(text_in.trim()).map_err(|e| format!("not JSON: {e}"))?;
    let top = match &v {
        Value::Array(a) => a.first().ok_or("the plan is empty")?,
        o => o,
    };
    let plan = top.get("Plan").ok_or("no \"Plan\" in the output")?;
    let root = pg_node(plan);
    let analyzed = top.get("Execution Time").is_some() || plan.get("Actual Total Time").is_some();
    let mut p = Plan {
        engine: Dialect::Postgres.name().into(),
        analyzed,
        root,
        ..Default::default()
    };
    p.planning_ms = num(top, "Planning Time");
    p.execution_ms = num(top, "Execution Time");
    p.finish();
    Ok(p)
}

fn pg_kind(t: &str) -> Kind {
    match t {
        "Seq Scan" | "Parallel Seq Scan" | "Sample Scan" | "Tid Scan" | "Function Scan"
        | "Values Scan" | "CTE Scan" => {
            if t.ends_with("Seq Scan") || t == "Sample Scan" {
                Kind::SeqScan
            } else {
                Kind::Other
            }
        }
        "Index Scan" | "Bitmap Index Scan" | "Bitmap Heap Scan" | "Parallel Index Scan" => {
            Kind::IndexScan
        }
        "Index Only Scan" | "Parallel Index Only Scan" => Kind::IndexOnly,
        "Nested Loop" | "Hash Join" | "Merge Join" => Kind::Join,
        "Sort" | "Incremental Sort" => Kind::Sort,
        "Aggregate" | "HashAggregate" | "GroupAggregate" | "WindowAgg" | "Group" => Kind::Aggregate,
        "Limit" => Kind::Limit,
        "Materialize" | "Memoize" => Kind::Materialize,
        _ => Kind::Other,
    }
}

fn pg_node(v: &Value) -> PlanNode {
    let ty = text(v, "Node Type");
    let mut n = PlanNode::new(ty.clone(), pg_kind(&ty));
    n.relation = text(v, "Relation Name");
    n.alias = text(v, "Alias");
    n.index = text(v, "Index Name");
    n.startup_cost = num(v, "Startup Cost");
    n.cost = num(v, "Total Cost");
    n.est_rows = num(v, "Plan Rows");
    n.actual_rows = num(v, "Actual Rows");
    n.loops = num(v, "Actual Loops");
    if let Some(t) = num(v, "Actual Total Time") {
        n.time_ms = Some(t * n.loops.unwrap_or(1.0));
    }
    // Keep the engine's own facts that read well (conditions, sort and hash details, buffers).
    if let Value::Object(map) = v {
        for (k, val) in map {
            let skip = matches!(
                k.as_str(),
                "Node Type"
                    | "Plans"
                    | "Relation Name"
                    | "Alias"
                    | "Index Name"
                    | "Startup Cost"
                    | "Total Cost"
                    | "Plan Rows"
                    | "Plan Width"
                    | "Actual Rows"
                    | "Actual Loops"
                    | "Actual Total Time"
                    | "Actual Startup Time"
                    | "Parallel Aware"
                    | "Async Capable"
                    | "Parent Relationship"
                    | "Schema"
            );
            if skip {
                continue;
            }
            let t = text(v, k);
            if t.is_empty() || t == "0" && k.contains("Blocks") {
                continue;
            }
            if let Value::Object(_) = val {
                continue;
            }
            n.props.push((k.clone(), t));
        }
    }
    if let Some(Value::Array(kids)) = v.get("Plans") {
        n.children = kids.iter().map(pg_node).collect();
    }
    n
}

// ---- MySQL ------------------------------------------------------------------------------------

pub fn parse_mysql_json(text_in: &str) -> Result<Plan, String> {
    let v: Value = serde_json::from_str(text_in.trim()).map_err(|e| format!("not JSON: {e}"))?;
    if let Some(q) = v.get("query_plan") {
        let root = my2_node(q);
        let analyzed = has_actual(&root);
        let mut p = finish(Dialect::MySql, "", analyzed, root);
        p.sql = text(&v, "query");
        return Ok(p);
    }
    let block = v
        .get("query_block")
        .ok_or("neither \"query_plan\" nor \"query_block\" in the output")?;
    let mut root = PlanNode::new("Query block", Kind::Other);
    root.cost = block.get("cost_info").and_then(|c| num(c, "query_cost"));
    root.children = my1_children(block);
    Ok(finish(Dialect::MySql, "", false, root))
}

fn has_actual(n: &PlanNode) -> bool {
    n.actual_rows.is_some() || n.children.iter().any(has_actual)
}

/// MySQL 9's layout: nested `inputs` with `operation` text.
fn my2_node(v: &Value) -> PlanNode {
    let op = text(v, "operation");
    let mut n = my_op_node(&op);
    // The operation names the alias (`Table scan on o`); the real table is `table_name`.
    let table = text(v, "table_name");
    if !table.is_empty() {
        if n.relation != table && !n.relation.is_empty() {
            n.alias = std::mem::take(&mut n.relation);
        }
        n.relation = table;
    }
    let alias = text(v, "alias");
    if !alias.is_empty() {
        n.alias = alias;
    }
    if n.alias == n.relation {
        n.alias.clear();
    }
    n.cost = num(v, "estimated_total_cost");
    n.est_rows = num(v, "estimated_rows");
    n.actual_rows = num(v, "actual_rows");
    n.loops = num(v, "actual_loops");
    if let Some(t) = num(v, "actual_last_row_ms") {
        n.time_ms = Some(t * n.loops.unwrap_or(1.0));
    }
    let cond = text(v, "condition");
    if !cond.is_empty() {
        n.set_prop("Filter", cond);
    }
    n.set_prop("Access type", text(v, "access_type"));
    n.set_prop("Used columns", text(v, "used_columns"));
    n.set_prop("Index", text(v, "index_name"));
    if n.index.is_empty() {
        n.index = text(v, "index_name");
    }
    if let Some(Value::Array(kids)) = v.get("inputs") {
        n.children = kids.iter().map(my2_node).collect();
    }
    n
}

/// A node from the text of MySQL's `operation` or tree line: `Table scan on o`, `Nested loop inner join`.
fn my_op_node(op: &str) -> PlanNode {
    let low = op.to_ascii_lowercase();
    let kind = if low.starts_with("table scan") {
        Kind::SeqScan
    } else if low.contains("covering index") {
        Kind::IndexOnly
    } else if low.contains("index lookup")
        || low.contains("index range scan")
        || low.contains("index scan")
        || low.contains("index skip scan")
        || low.contains("multi-range")
    {
        Kind::IndexScan
    } else if low.contains("join") {
        Kind::Join
    } else if low.starts_with("sort") || low.starts_with("order") {
        Kind::Sort
    } else if low.starts_with("aggregate") || low.starts_with("group") {
        Kind::Aggregate
    } else if low.starts_with("filter") {
        Kind::Filter
    } else if low.starts_with("limit") {
        Kind::Limit
    } else if low.starts_with("materialize")
        || low.starts_with("temporary")
        || low.contains("<temporary>") && !low.contains(" on ")
    {
        Kind::Materialize
    } else {
        Kind::Other
    };
    let mut n = PlanNode::new(op, kind);
    // `Filter: (cond)` keeps the condition apart.
    if let Some(rest) = op.strip_prefix("Filter:") {
        n.op = "Filter".into();
        n.set_prop("Filter", rest.trim());
    } else if let Some(i) = low.find(" on ") {
        n.op = op[..i].to_string();
        let tail = &op[i + 4..];
        let end = tail
            .find(" using ")
            .or_else(|| tail.find(" over "))
            .or_else(|| tail.find(" ("))
            .unwrap_or(tail.len());
        n.relation = tail[..end].trim().to_string();
        if let Some(u) = tail.find(" using ") {
            let t = &tail[u + 7..];
            let e = t.find(" over ").or_else(|| t.find(" (")).unwrap_or(t.len());
            n.index = t[..e].trim().to_string();
            let rest = t[e..].trim();
            if !rest.is_empty() {
                n.set_prop("Index Cond", rest.trim_start_matches("over").trim());
            }
        }
    } else if let Some(i) = op.find(':') {
        n.op = op[..i].to_string();
        n.detail = op[i + 1..].trim().to_string();
    }
    n
}

/// MySQL 8's layout: `query_block` with `nested_loop`, `table`, `ordering_operation`...
fn my1_children(v: &Value) -> Vec<PlanNode> {
    let mut out = Vec::new();
    let Value::Object(map) = v else { return out };
    for (k, val) in map {
        match k.as_str() {
            "table" => out.push(my1_table(val)),
            "nested_loop" => {
                if let Value::Array(items) = val {
                    let tables: Vec<PlanNode> = items.iter().flat_map(my1_children).collect();
                    out.push(join_chain(tables));
                }
            }
            "ordering_operation" | "grouping_operation" | "duplicates_removal"
            | "buffer_result" | "windowing" => {
                let (name, kind) = match k.as_str() {
                    "ordering_operation" => ("Order by", Kind::Sort),
                    "grouping_operation" => ("Group by", Kind::Aggregate),
                    "duplicates_removal" => ("Distinct", Kind::Aggregate),
                    "buffer_result" => ("Buffer result", Kind::Materialize),
                    _ => ("Window", Kind::Aggregate),
                };
                let mut n = PlanNode::new(name, kind);
                let mut extra = Vec::new();
                if val.get("using_filesort").and_then(Value::as_bool) == Some(true) {
                    extra.push("Using filesort");
                }
                if val.get("using_temporary_table").and_then(Value::as_bool) == Some(true) {
                    extra.push("Using temporary");
                }
                n.set_prop("Extra", extra.join("; "));
                n.children = my1_children(val);
                out.push(n);
            }
            "query_specifications"
            | "union_result"
            | "materialized_from_subquery"
            | "attached_subqueries"
            | "optimized_away_subqueries" => {
                let sub = match val {
                    Value::Array(items) => items.iter().flat_map(my1_children).collect::<Vec<_>>(),
                    o => {
                        let inner = o.get("query_block").unwrap_or(o);
                        my1_children(inner)
                    }
                };
                let mut n = PlanNode::new(k.replace('_', " "), Kind::Materialize);
                n.children = sub;
                out.push(n);
            }
            "query_block" => out.extend(my1_children(val)),
            _ => {}
        }
    }
    out
}

fn join_chain(tables: Vec<PlanNode>) -> PlanNode {
    let mut it = tables.into_iter();
    let Some(mut acc) = it.next() else {
        return PlanNode::new("Nested loop", Kind::Join);
    };
    for t in it {
        let mut j = PlanNode::new("Nested loop join", Kind::Join);
        j.cost = t.cost;
        j.est_rows = t.est_rows;
        j.children = vec![acc, t];
        acc = j;
    }
    acc
}

fn my1_table(t: &Value) -> PlanNode {
    let access = text(t, "access_type");
    let kind = match access.as_str() {
        "ALL" => Kind::SeqScan,
        "index" => Kind::IndexOnly,
        _ => Kind::IndexScan,
    };
    let op = match access.as_str() {
        "ALL" => "Table scan".to_string(),
        "index" => "Index scan".into(),
        "const" | "system" => "Constant row".into(),
        "eq_ref" => "Single-row index lookup".into(),
        "ref" | "ref_or_null" => "Index lookup".into(),
        "range" => "Index range scan".into(),
        other => format!("Access {other}"),
    };
    let mut n = PlanNode::new(op, kind);
    n.relation = text(t, "table_name");
    n.index = text(t, "key");
    n.est_rows = num(t, "rows_produced_per_join").or_else(|| num(t, "rows_examined_per_scan"));
    if let Some(c) = t.get("cost_info") {
        n.cost = num(c, "prefix_cost");
    }
    n.set_prop("Filter", text(t, "attached_condition"));
    n.set_prop("Access type", access);
    n.set_prop("Possible keys", text(t, "possible_keys"));
    n.set_prop("Rows examined per scan", text(t, "rows_examined_per_scan"));
    n.set_prop("Filtered %", text(t, "filtered"));
    n.set_prop("Key length", text(t, "key_length"));
    n.set_prop("Reference", text(t, "ref"));
    n.set_prop("Used columns", text(t, "used_columns"));
    if t.get("using_index").and_then(Value::as_bool) == Some(true) {
        n.kind = Kind::IndexOnly;
        n.set_prop("Extra", "Using index");
    }
    n
}

/// The classic `EXPLAIN` table: one row a table, joined left-deep.
pub fn parse_mysql_classic(rs: &ResultSet) -> Result<Plan, String> {
    let col = |name: &str| {
        rs.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
    };
    let (Some(table), Some(kind_col)) = (col("table"), col("type")) else {
        return Err("not a MySQL EXPLAIN table".into());
    };
    let get = |r: &[crate::sqlrun::result::Cell], c: Option<usize>| {
        c.and_then(|c| r.get(c))
            .filter(|c| !c.null)
            .map(|c| c.text.clone())
            .unwrap_or_default()
    };
    let mut nodes = Vec::new();
    for r in &rs.rows {
        let access = r[kind_col].text.clone();
        let kind = match access.as_str() {
            "ALL" => Kind::SeqScan,
            "index" => Kind::IndexOnly,
            _ => Kind::IndexScan,
        };
        let mut n = PlanNode::new(
            if access == "ALL" {
                "Table scan".to_string()
            } else {
                format!("Access {access}")
            },
            kind,
        );
        n.relation = r[table].text.clone();
        n.index = get(r, col("key"));
        n.est_rows = get(r, col("rows")).parse().ok();
        n.set_prop("Possible keys", get(r, col("possible_keys")));
        n.set_prop("Filtered %", get(r, col("filtered")));
        n.set_prop("Extra", get(r, col("Extra")));
        n.set_prop("Select type", get(r, col("select_type")));
        nodes.push(n);
    }
    if nodes.is_empty() {
        return Err("the plan is empty".into());
    }
    let root = join_chain(nodes);
    Ok(finish(Dialect::MySql, "", false, root))
}

/// `FORMAT=TREE` and `EXPLAIN ANALYZE`: lines `-> operator  (cost=.. rows=..) (actual time=a..b rows=r loops=l)`
/// indented by four spaces a level.
pub fn parse_mysql_tree(text_in: &str) -> Result<Plan, String> {
    struct Line {
        depth: usize,
        node: PlanNode,
    }
    let mut lines: Vec<Line> = Vec::new();
    for raw in text_in.lines() {
        let Some(arrow) = raw.find("-> ") else {
            // A line without an arrow continues the one before (a wrapped condition).
            if let Some(l) = lines.last_mut() {
                let t = raw.trim();
                if !t.is_empty() {
                    l.node.detail.push(' ');
                    l.node.detail.push_str(t);
                }
            }
            continue;
        };
        let depth = raw[..arrow].chars().count() / 4;
        let body = raw[arrow + 3..].trim_end();
        // Split the figures off the end.
        let (head, figs) = match body.find("  (") {
            Some(i) => (&body[..i], &body[i..]),
            None => (body, ""),
        };
        let mut n = my_op_node(head.trim());
        let mut rest = figs;
        while let Some(open) = rest.find('(') {
            let Some(close) = rest[open..].find(')') else {
                break;
            };
            let inner = &rest[open + 1..open + close];
            rest = &rest[open + close + 1..];
            if let Some(a) = inner.strip_prefix("actual time=") {
                let mut parts = a.split_whitespace();
                if let Some(range) = parts.next() {
                    let last = range.rsplit("..").next().unwrap_or(range);
                    n.time_ms = last.parse().ok();
                }
                for p in parts {
                    if let Some(r) = p.strip_prefix("rows=") {
                        n.actual_rows = r.parse().ok();
                    } else if let Some(l) = p.strip_prefix("loops=") {
                        n.loops = l.parse().ok();
                    }
                }
                if let (Some(t), Some(l)) = (n.time_ms, n.loops) {
                    n.time_ms = Some(t * l);
                }
            } else if inner.starts_with("cost=") {
                for p in inner.split_whitespace() {
                    if let Some(c) = p.strip_prefix("cost=") {
                        n.cost = c.split("..").last().and_then(|v| v.parse().ok());
                    } else if let Some(r) = p.strip_prefix("rows=") {
                        n.est_rows = r.parse().ok();
                    }
                }
            } else if inner == "never executed" {
                n.actual_rows = Some(0.0);
                n.loops = Some(0.0);
                n.time_ms = Some(0.0);
            }
        }
        lines.push(Line { depth, node: n });
    }
    if lines.is_empty() {
        return Err("the plan is empty".into());
    }
    let analyzed = lines.iter().any(|l| l.node.actual_rows.is_some());
    // Fold the flat list into a tree by depth.
    fn fold(
        lines: &mut std::iter::Peekable<std::vec::IntoIter<Line>>,
        depth: usize,
    ) -> Vec<PlanNode> {
        let mut out = Vec::new();
        while let Some(l) = lines.peek() {
            if l.depth < depth {
                break;
            }
            let Line { depth: d, mut node } = lines.next().unwrap();
            node.children = fold(lines, d + 1);
            out.push(node);
        }
        out
    }
    let mut it = lines.into_iter().peekable();
    let mut roots = fold(&mut it, 0);
    let root = if roots.len() == 1 {
        roots.remove(0)
    } else {
        let mut r = PlanNode::new("Query", Kind::Other);
        r.children = roots;
        r
    };
    // A Filter node's condition is its detail.
    fn tidy(n: &mut PlanNode) {
        if n.kind == Kind::Filter && n.prop("Filter").is_none() && !n.detail.is_empty() {
            let d = n.detail.clone();
            n.set_prop("Filter", d);
        }
        n.children.iter_mut().for_each(tidy);
    }
    let mut root = root;
    tidy(&mut root);
    Ok(finish(Dialect::MySql, "", analyzed, root))
}

// ---- DuckDB -----------------------------------------------------------------------------------

struct DuckBox {
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
    title: String,
    lines: Vec<String>,
    connector: Option<usize>,
}

const BOX_CHARS: &str = "─┴┚┖┒┎┬┰┃┠├╮╭┤┌┐";

/// DuckDB's `EXPLAIN` / `EXPLAIN ANALYZE` text: boxes joined by lines.
pub fn parse_duckdb(text_in: &str) -> Result<Plan, String> {
    // `EXPLAIN ANALYZE` starts with a "Query Profiling Information" box, the query text and a nested
    // "Total Time" box: the time is kept, all of it up to the end of that box is dropped.
    let mut total_ms = None;
    let text_owned: String;
    let mut text_in = text_in;
    if let Some(at) = text_in.lines().position(|l| l.contains("Total Time:")) {
        let lines: Vec<&str> = text_in.lines().collect();
        if let Some(v) = lines[at].split("Total Time:").nth(1) {
            total_ms = parse_duck_time(v.trim().trim_end_matches('│').trim());
        }
        let end = lines
            .iter()
            .enumerate()
            .skip(at)
            .find(|(_, l)| l.starts_with('└') || l.starts_with('╰'))
            .map(|(i, _)| i + 1)
            .unwrap_or(at + 1);
        text_owned = lines[end.min(lines.len())..].join("\n");
        text_in = &text_owned;
    }
    let grid: Vec<Vec<char>> = text_in.lines().map(|l| l.chars().collect()).collect();
    let at = |r: usize, c: usize| grid.get(r).and_then(|l| l.get(c)).copied().unwrap_or(' ');
    let mut boxes: Vec<DuckBox> = Vec::new();
    for (r, line) in grid.iter().enumerate() {
        for (c, ch) in line.iter().enumerate() {
            if !matches!(*ch, '╭' | '┌') {
                continue;
            }
            let Some(rel) = line[c + 1..].iter().position(|x| matches!(*x, '╮' | '┐')) else {
                continue;
            };
            let right = c + 1 + rel;
            let mut title = String::new();
            let mut connector = None;
            for (k, &x) in line.iter().enumerate().take(right).skip(c + 1) {
                if matches!(x, '┴' | '┚' | '┖') && connector.is_none() {
                    connector = Some(k);
                }
                if !BOX_CHARS.contains(x) {
                    title.push(x);
                }
            }
            let mut lines = Vec::new();
            let mut bottom = r;
            for rr in r + 1..grid.len() {
                match at(rr, c) {
                    '│' => lines.push(
                        grid[rr][c + 1..right.min(grid[rr].len())]
                            .iter()
                            .collect::<String>()
                            .trim()
                            .to_string(),
                    ),
                    '╰' | '└' => {
                        bottom = rr;
                        break;
                    }
                    _ => break,
                }
            }
            // The engine's own text puts the operator's name on the first row, under a rule.
            let mut title = title.trim().to_string();
            if title.is_empty() {
                if let Some(at) = lines.iter().position(|l| !l.is_empty()) {
                    title = lines.remove(at);
                }
                title = duck_title(&title);
            }
            lines.retain(|l| l.is_empty() || !l.chars().all(|ch| ch == '─'));
            boxes.push(DuckBox {
                left: c,
                right,
                top: r,
                bottom,
                title,
                lines,
                connector,
            });
        }
    }
    if let Some(i) = boxes
        .iter()
        .position(|b| b.title == "Summary" || b.title == "Query Profiling Information")
    {
        let b = boxes.remove(i);
        for l in &b.lines {
            if let Some(v) = l.strip_prefix("Total Time:") {
                total_ms = parse_duck_time(v.trim());
            }
        }
    }
    // The wrappers of EXPLAIN ANALYZE are not operators.
    boxes.retain(|b| b.title != "Query" && b.title != "Explain Analyze");
    if boxes.is_empty() {
        return Err("no operator boxes in the output".into());
    }
    // Who is whose child: look up from the top border's connector.
    let mut parent: Vec<Option<usize>> = vec![None; boxes.len()];
    for (i, b) in boxes.iter().enumerate() {
        let Some(cc) = b.connector else { continue };
        if b.top == 0 {
            continue;
        }
        let above = b.top - 1;
        let direct = boxes
            .iter()
            .position(|p| p.bottom == above && p.left <= cc && cc <= p.right);
        if direct.is_some() {
            parent[i] = direct;
            continue;
        }
        // A later child: a vertical line up to a `┐` whose rule leads left to the `├` on the parent's right edge.
        let mut r = above;
        while r > 0 && at(r, cc) == '│' {
            r -= 1;
        }
        if at(r, cc) == '┐' {
            let mut x = cc;
            while x > 0 && matches!(at(r, x), '─' | '┐') {
                x -= 1;
            }
            if at(r, x) == '├' {
                parent[i] = boxes
                    .iter()
                    .position(|p| p.right == x && p.top < r && r < p.bottom);
                if parent[i].is_some() {
                    continue;
                }
            }
        }
        // Along the line above, left to the `├` the children hang from.
        let mut x = cc;
        while x > 0 && !matches!(at(above, x), '├' | '┠') && "─╮┬┰┒┎┃│".contains(at(above, x))
        {
            x -= 1;
        }
        parent[i] = boxes
            .iter()
            .enumerate()
            .filter(|(j, p)| *j != i && p.bottom < above && p.left <= x && x <= p.right)
            .max_by_key(|(_, p)| p.bottom)
            .map(|(j, _)| j);
    }
    let mut nodes: Vec<PlanNode> = boxes.iter().map(duck_node).collect();
    let root_i = (0..boxes.len()).find(|i| parent[*i].is_none()).unwrap_or(0);
    // Children in the order they stand left to right.
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by_key(|&i| (boxes[i].left, boxes[i].top));
    fn attach(
        i: usize,
        order: &[usize],
        parent: &[Option<usize>],
        nodes: &mut Vec<Option<PlanNode>>,
    ) -> PlanNode {
        let mut n = nodes[i].take().unwrap_or_default();
        for &j in order {
            if parent[j] == Some(i) {
                n.children.push(attach(j, order, parent, nodes));
            }
        }
        n
    }
    let mut slots: Vec<Option<PlanNode>> = nodes.drain(..).map(Some).collect();
    // Boxes with no parent besides the root hang under it.
    for (i, p) in parent.iter_mut().enumerate() {
        if i != root_i && p.is_none() {
            *p = Some(root_i);
        }
    }
    let root = attach(root_i, &order, &parent, &mut slots);
    let analyzed = boxes.iter().any(|b| b.lines.iter().any(|l| is_time_row(l)));
    let mut p = Plan {
        engine: Dialect::DuckDb.name().into(),
        analyzed,
        root,
        ..Default::default()
    };
    p.execution_ms = total_ms;
    p.finish();
    Ok(p)
}

fn is_time_row(l: &str) -> bool {
    parse_duck_rows(l).is_some_and(|(_, _, t)| t.is_some()) || is_time_only(l)
}

/// `0.00s` on a row of its own (the engine's text puts the time under the row count).
fn is_time_only(l: &str) -> bool {
    l.chars().next().is_some_and(|c| c.is_ascii_digit()) && parse_duck_time(l).is_some()
}

/// `HASH_GROUP_BY` as `Hash Group By`; names that already have lower case stay.
fn duck_title(t: &str) -> String {
    if t.chars().any(char::is_lowercase) {
        return t.to_string();
    }
    t.split('_')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `~2,796 rows`, `15,960 rows        0µs`: (rows, estimated?, time in ms).
fn parse_duck_rows(l: &str) -> Option<(f64, bool, Option<f64>)> {
    let mut parts = l.split_whitespace();
    let first = parts.next()?;
    let est = first.starts_with('~');
    let n: f64 = first
        .trim_start_matches('~')
        .replace(',', "")
        .parse()
        .ok()?;
    let word = parts.next()?;
    if word != "rows" && word != "row" {
        return None;
    }
    let time = parts.next().and_then(parse_duck_time);
    Some((n, est, time))
}

fn parse_duck_time(s: &str) -> Option<f64> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("µs").or_else(|| s.strip_suffix("us")) {
        return v.trim().parse::<f64>().ok().map(|x| x / 1000.0);
    }
    if let Some(v) = s.strip_suffix("ms") {
        return v.trim().parse().ok();
    }
    if let Some(v) = s.strip_suffix('s') {
        return v.trim().parse::<f64>().ok().map(|x| x * 1000.0);
    }
    None
}

fn duck_node(b: &DuckBox) -> PlanNode {
    let title = b.title.clone();
    let low = title.to_ascii_lowercase();
    let mut n = PlanNode::new(title.clone(), Kind::Other);
    // Key: value rows, wrapped values continue on the next line.
    let mut last: Option<usize> = None;
    for l in &b.lines {
        if l.is_empty() {
            continue;
        }
        if is_time_only(l) {
            n.self_ms = parse_duck_time(l);
            last = None;
            continue;
        }
        if let Some((rows, est, time)) = parse_duck_rows(l) {
            if est {
                n.est_rows = Some(rows);
            } else {
                n.actual_rows = Some(rows);
            }
            if let Some(t) = time {
                n.self_ms = Some(t);
            }
            last = None;
            continue;
        }
        if let Some(rest) = l
            .strip_prefix("EC:")
            .or_else(|| l.strip_prefix("Estimated Cardinality:"))
        {
            n.est_rows = rest
                .trim()
                .replace(',', "")
                .trim_start_matches('~')
                .parse()
                .ok();
            continue;
        }
        let key_like = l.split_once(':').filter(|(k, _)| {
            !k.is_empty()
                && k.chars().next().is_some_and(char::is_uppercase)
                && k.chars().all(|c| c.is_alphabetic() || c == ' ' || c == '_')
        });
        if let Some((k, v)) = key_like {
            n.props.push((k.to_string(), v.trim().to_string()));
            last = Some(n.props.len() - 1);
        } else if let Some(i) = last {
            let p = &mut n.props[i].1;
            if !p.is_empty() && !p.ends_with(' ') {
                p.push(' ');
            }
            p.push_str(l);
        }
    }
    if let Some(t) = n.prop("Table").map(str::to_string) {
        n.relation = t.rsplit('.').next().unwrap_or(&t).to_string();
    }
    if let Some(f) = n.prop("Filters").map(str::to_string) {
        n.set_prop("Filter", f);
    }
    let has_filter = n.prop("Filter").is_some();
    n.kind = if low.contains("index scan") {
        Kind::IndexScan
    } else if low.contains("scan") {
        Kind::SeqScan
    } else if low.contains("join") || low.contains("cross product") {
        Kind::Join
    } else if low.contains("order by") || low.contains("top n") {
        Kind::Sort
    } else if low.contains("group by") || low.contains("aggregate") || low.contains("window") {
        Kind::Aggregate
    } else if low == "filter" {
        Kind::Filter
    } else if low.contains("limit") {
        Kind::Limit
    } else {
        Kind::Other
    };
    if n.kind == Kind::Join
        && let Some(c) = n.prop("Conditions").map(str::to_string)
    {
        n.set_prop("Hash Cond", c);
    }
    if n.kind == Kind::Filter {
        let d = n
            .prop("Expressions")
            .map(str::to_string)
            .unwrap_or_default();
        n.set_prop("Filter", d);
    }
    let _ = has_filter;
    // An analyzed plan has times only on boxes that print a time.
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqltools::plan::{Kind, Severity};

    fn fx(name: &str) -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../final-forge/tests/fixtures/plans")
                .join(name),
        )
        .unwrap()
    }

    #[test]
    fn sqlite_query_plan_rows_become_a_tree_of_scans_sort_and_aggregate() {
        let rows: Vec<(i64, i64, String)> = fx("sq_join.txt")
            .lines()
            .map(|l| {
                let p: Vec<&str> = l.splitn(4, '|').collect();
                (
                    p[0].parse().unwrap(),
                    p[1].parse().unwrap(),
                    p[3].to_string(),
                )
            })
            .collect();
        let p = parse_sqlite(&rows).unwrap();
        let flat = p.flat();
        assert_eq!(flat.len(), 5, "{}", p.to_text());
        let scan = flat.iter().find(|n| n.relation == "o").unwrap();
        assert_eq!(scan.kind, Kind::SeqScan);
        let search = flat.iter().find(|n| n.relation == "c").unwrap();
        assert_eq!(search.kind, Kind::IndexScan);
        assert_eq!(search.index, "rowid");
        assert!(flat.iter().any(|n| n.kind == Kind::Sort));
        assert!(flat.iter().any(|n| n.kind == Kind::Aggregate));
    }

    #[test]
    fn sqlite_search_and_scan_details_give_kind_relation_and_index() {
        let n = sqlite_node("SEARCH ord USING COVERING INDEX ix_ord_placed (placed=?)");
        assert_eq!(
            (n.kind, n.relation.as_str(), n.index.as_str()),
            (Kind::IndexOnly, "ord", "ix_ord_placed")
        );
        let n = sqlite_node("SEARCH t USING INDEX ix_a (a>? AND a<?)");
        assert_eq!((n.kind, n.index.as_str()), (Kind::IndexScan, "ix_a"));
        let n = sqlite_node("SCAN TABLE t");
        assert_eq!((n.kind, n.relation.as_str()), (Kind::SeqScan, "t"));
        assert!(parse_sqlite(&[]).is_err());
    }

    #[test]
    fn a_plain_postgres_json_plan_suggests_an_index_for_a_filtered_seq_scan() {
        let p = parse_pg_json(&fx("pg_seq.json")).unwrap();
        assert!(!p.analyzed);
        assert_eq!(p.root.kind, Kind::SeqScan);
        assert_eq!(p.root.relation, "fx_ord");
        assert!(p.root.cost.unwrap() > 0.0);
        assert!(p.root.prop("Filter").unwrap().contains("cust_id"));
        let w = &p.root.warnings;
        assert!(
            w.iter().any(|w| w
                .suggestion
                .as_deref()
                .is_some_and(|s| s.contains("CREATE INDEX") && s.contains("cust_id"))),
            "{w:?}"
        );
    }

    #[test]
    fn an_analyzed_postgres_plan_has_times_rows_and_self_time_per_node() {
        let p = parse_pg_json(&fx("pg_join_analyze.json")).unwrap();
        assert!(p.analyzed);
        assert!(p.execution_ms.unwrap() > 0.0 && p.planning_ms.is_some());
        assert_eq!(p.root.op, "Sort");
        let flat = p.flat();
        assert_eq!(flat.len(), 6);
        assert_eq!(flat[0].id, 0);
        let join = flat.iter().find(|n| n.kind == Kind::Join).unwrap();
        assert_eq!(join.actual_rows, Some(15960.0));
        assert!(join.self_ms.unwrap() >= 0.0);
        assert!(join.time_ms.unwrap() >= join.self_ms.unwrap());
        // The seq scan with the filter that keeps most rows is only informational or a warning, never missing.
        assert!(flat.iter().any(|n| n.kind == Kind::SeqScan));
    }

    #[test]
    fn postgres_index_scan_has_no_scan_warning() {
        let p = parse_pg_json(&fx("pg_idx_analyze.json")).unwrap();
        assert!(matches!(p.root.kind, Kind::IndexScan));
        assert!(
            p.root.warnings.iter().all(|w| w.severity == Severity::Info),
            "{:?}",
            p.root.warnings
        );
        assert!(parse_pg_json("[]").is_err());
        assert!(parse_pg_json("nonsense").is_err());
    }

    #[test]
    fn mysql_explain_json_v2_gives_scans_joins_cost_and_index_suggestion() {
        let p = parse_mysql_json(&fx("my_join.json")).unwrap();
        let flat = p.flat();
        assert!(
            flat.iter()
                .any(|n| n.kind == Kind::SeqScan && n.relation == "fx_ord"),
            "{}",
            p.to_text()
        );
        assert!(
            flat.iter()
                .any(|n| n.kind == Kind::IndexScan && n.index == "PRIMARY")
        );
        assert!(flat.iter().any(|n| n.kind == Kind::Join));
        assert!(
            flat.iter().any(|n| n.cost.is_some()),
            "some operators carry a cost"
        );
        let p = parse_mysql_json(&fx("my_seq.json")).unwrap();
        assert!(
            p.flat().iter().any(|n| n.kind == Kind::SeqScan
                && n.warnings
                    .iter()
                    .any(|w| w.suggestion.as_deref().is_some_and(|s| s.contains("total")))),
            "{}",
            p.to_text()
        );
    }

    #[test]
    fn mysql_explain_json_v1_gives_scan_join_sort_and_aggregate_nodes() {
        let p = parse_mysql_json(&fx("my_join_v1.json")).unwrap();
        let flat = p.flat();
        assert!(
            flat.iter()
                .any(|n| n.kind == Kind::SeqScan && n.relation == "o"),
            "{}",
            p.to_text()
        );
        assert!(flat.iter().any(|n| n.kind == Kind::Join));
        assert!(flat.iter().any(|n| n.kind == Kind::Sort));
        assert!(flat.iter().any(|n| n.kind == Kind::Aggregate));
        assert!(p.root.cost.unwrap() > 200.0);
    }

    #[test]
    fn mysql_explain_tree_and_analyze_give_loops_rows_times_and_filter_suggestion() {
        let p = parse_mysql_tree(&fx("my_join.tree")).unwrap();
        assert!(!p.analyzed);
        assert_eq!(p.root.kind, Kind::Sort);
        assert_eq!(p.flat().len(), 7, "{}", p.to_text());
        let a = parse_mysql_tree(&fx("my_join_analyze.tree")).unwrap();
        assert!(a.analyzed);
        let lookup = a
            .flat()
            .into_iter()
            .find(|n| n.index == "PRIMARY")
            .unwrap()
            .clone();
        assert_eq!(lookup.loops, Some(798.0));
        assert_eq!(lookup.actual_rows, Some(1.0));
        assert!(lookup.time_ms.unwrap() > 1.0, "{lookup:?}");
        let scan = a
            .flat()
            .into_iter()
            .find(|n| n.kind == Kind::SeqScan && n.relation == "o")
            .unwrap()
            .clone();
        assert_eq!(scan.relation, "o");
        assert_eq!(scan.est_rows, Some(1000.0));
        // The filter above the scan gives the suggestion its columns.
        assert!(
            scan.warnings
                .iter()
                .any(|w| w.suggestion.as_deref().is_some_and(|s| s.contains("total"))),
            "{:?}",
            scan.warnings
        );
        assert!(a.execution_ms.unwrap() > 5.0);
    }

    #[test]
    fn duckdb_box_drawing_plan_gives_join_children_rows_and_filter() {
        let p = parse_duckdb(&fx("dk_join.txt")).unwrap();
        let flat = p.flat();
        assert_eq!(flat.len(), 10, "{}", p.to_text());
        assert_eq!(p.root.op, "Projection");
        let join = flat.iter().find(|n| n.kind == Kind::Join).unwrap();
        assert_eq!(join.children.len(), 2, "{}", p.to_text());
        assert_eq!(join.children[0].relation, "ord");
        assert_eq!(join.children[1].relation, "cust");
        assert_eq!(join.children[0].est_rows, Some(4000.0));
        assert!(
            join.children[0]
                .prop("Filter")
                .unwrap()
                .contains("total > 100")
        );
    }

    #[test]
    fn duckdb_analyzed_box_plan_has_execution_time_and_actual_rows() {
        let p = parse_duckdb(&fx("dk_join_analyze.txt")).unwrap();
        assert!(p.analyzed);
        assert_eq!(p.flat().len(), 10, "{}", p.to_text());
        assert!((p.execution_ms.unwrap() - 20.0).abs() < 1e-6);
        let scan = p
            .flat()
            .into_iter()
            .find(|n| n.relation == "ord")
            .unwrap()
            .clone();
        assert_eq!(scan.actual_rows, Some(15960.0));
        let join = p
            .flat()
            .into_iter()
            .find(|n| n.kind == Kind::Join)
            .unwrap()
            .clone();
        assert_eq!(join.children.len(), 2, "{}", p.to_text());
        assert!(p.has_times());
    }

    #[test]
    fn duckdb_classic_text_plan_plain_and_analyzed_is_read() {
        let p = parse_duckdb(&fx("dk_classic.txt")).unwrap();
        let flat = p.flat();
        assert_eq!(flat.len(), 6, "{}", p.to_text());
        assert_eq!(p.root.op, "Projection");
        let join = flat.iter().find(|n| n.kind == Kind::Join).unwrap();
        assert_eq!(join.children.len(), 2, "{}", p.to_text());
        assert_eq!(join.children[0].relation, "dg_ord");
        assert_eq!(join.children[1].relation, "dg_cust");
        assert_eq!(join.children[0].est_rows, Some(4000.0));
        assert!(
            join.children[0]
                .prop("Filter")
                .unwrap()
                .contains("total>100")
        );
        assert!(
            flat.iter().any(|n| n.kind == Kind::Sort)
                && flat.iter().any(|n| n.kind == Kind::Aggregate)
        );
        let a = parse_duckdb(&fx("dk_classic_analyze.txt")).unwrap();
        assert!(a.analyzed && a.has_times());
        assert!(
            (a.execution_ms.unwrap() - 4.4).abs() < 1e-6,
            "{:?}",
            a.execution_ms
        );
        assert_eq!(a.root.op, "Hash Group By", "{}", a.to_text());
        let scan = a
            .flat()
            .into_iter()
            .find(|n| n.relation == "dg_ord")
            .unwrap()
            .clone();
        assert_eq!(scan.actual_rows, Some(15960.0));
        assert_eq!(
            a.flat()
                .into_iter()
                .find(|n| n.kind == Kind::Join)
                .unwrap()
                .children
                .len(),
            2
        );
    }

    #[test]
    fn parse_result_picks_the_parser_by_dialect_and_rejects_generic() {
        use crate::sqlrun::result::{Cell, ColKind, Column, ResultSet};
        let rs = ResultSet {
            columns: vec![Column {
                name: "QUERY PLAN".into(),
                kind: ColKind::Text,
            }],
            rows: fx("pg_seq.json")
                .lines()
                .map(|l| vec![Cell::text(l)])
                .collect(),
            ..Default::default()
        };
        assert!(parse_result(Dialect::Postgres, &rs).is_ok());
        let rs = ResultSet {
            columns: vec![
                Column {
                    name: "id".into(),
                    kind: ColKind::Text,
                },
                Column {
                    name: "parent".into(),
                    kind: ColKind::Text,
                },
                Column {
                    name: "notused".into(),
                    kind: ColKind::Text,
                },
                Column {
                    name: "detail".into(),
                    kind: ColKind::Text,
                },
            ],
            rows: vec![vec![
                Cell::text("2"),
                Cell::text("0"),
                Cell::text("0"),
                Cell::text("SCAN t"),
            ]],
            ..Default::default()
        };
        let p = parse_result(Dialect::Sqlite, &rs).unwrap();
        assert_eq!(p.flat()[1].kind, Kind::SeqScan);
        assert!(parse_result(Dialect::Generic, &rs).is_err());
    }
}
