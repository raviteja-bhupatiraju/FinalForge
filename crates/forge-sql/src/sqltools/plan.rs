//! The common model of a query plan, whatever engine made it: a tree of operators with the
//! optimizer's estimates (cost, rows) and, after `EXPLAIN ANALYZE`, what really happened (rows,
//! loops, time).  The parsers that fill it from each engine's output are in [`super::plan_parse`];
//! this file has the model, the statements that ask the engines for a plan, the analysis (time
//! shares for the heat colors, warnings about full scans and bad estimates with a suggested
//! index) and the comparison of two plans.

use serde::{Deserialize, Serialize};

use super::dialect::Dialect;

/// What an operator does, coarsely: enough for colors, icons and the warnings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// Reads every row of a table.
    SeqScan,
    /// Reads rows through an index (a search, a lookup, a range).
    IndexScan,
    /// Reads an index only (a covering index).
    IndexOnly,
    Join,
    Sort,
    Aggregate,
    Filter,
    Limit,
    Materialize,
    #[default]
    Other,
}

impl Kind {
    pub fn is_scan(self) -> bool {
        matches!(self, Kind::SeqScan | Kind::IndexScan | Kind::IndexOnly)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    Info,
    Warn,
    Bad,
}

/// A finding about one operator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Warning {
    pub severity: Severity,
    pub text: String,
    /// What to do about it (an index to create, a statement to rewrite).
    pub suggestion: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlanNode {
    /// Position in the pre-order of the tree (see [`Plan::renumber`]).
    pub id: usize,
    /// The operator as the engine names it (`Seq Scan`, `Hash Join`, `Table scan`).
    pub op: String,
    pub kind: Kind,
    /// The table the operator reads (for a scan).
    pub relation: String,
    /// The alias the statement gave it.
    pub alias: String,
    /// The index it uses.
    pub index: String,
    /// The condition, filter or key in short.
    pub detail: String,
    pub startup_cost: Option<f64>,
    pub cost: Option<f64>,
    /// Rows the optimizer expects (per loop).
    pub est_rows: Option<f64>,
    /// Rows found (per loop), after `EXPLAIN ANALYZE`.
    pub actual_rows: Option<f64>,
    pub loops: Option<f64>,
    /// Milliseconds this operator and everything below it took, all loops together.
    pub time_ms: Option<f64>,
    /// Milliseconds of the operator itself.
    pub self_ms: Option<f64>,
    /// The engine's other facts, as `(name, value)`.
    pub props: Vec<(String, String)>,
    pub warnings: Vec<Warning>,
    pub children: Vec<PlanNode>,
}

impl PlanNode {
    pub fn new(op: impl Into<String>, kind: Kind) -> PlanNode {
        PlanNode {
            op: op.into(),
            kind,
            ..Default::default()
        }
    }

    pub fn prop(&self, name: &str) -> Option<&str> {
        self.props
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn set_prop(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        if value.is_empty() {
            return;
        }
        match self.props.iter_mut().find(|(k, _)| k == name) {
            Some(p) => p.1 = value,
            None => self.props.push((name.to_string(), value)),
        }
    }

    /// `Seq Scan on orders o`, `Index Scan using ix on orders`.
    pub fn title(&self) -> String {
        let mut s = self.op.clone();
        if !self.index.is_empty() {
            s.push_str(&format!(" using {}", self.index));
        }
        if !self.relation.is_empty() {
            s.push_str(&format!(" on {}", self.relation));
            if !self.alias.is_empty() && self.alias != self.relation {
                s.push_str(&format!(" {}", self.alias));
            }
        }
        s
    }

    /// The condition the operator filters or joins by.
    pub fn condition(&self) -> &str {
        for k in [
            "Filter",
            "Index Cond",
            "Hash Cond",
            "Join Filter",
            "Merge Cond",
            "Recheck Cond",
        ] {
            if let Some(v) = self.prop(k) {
                return v;
            }
        }
        &self.detail
    }

    fn walk<'a>(&'a self, out: &mut Vec<&'a PlanNode>) {
        out.push(self);
        for c in &self.children {
            c.walk(out);
        }
    }
}

/// A whole plan.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The engine (`PostgreSQL`...), see [`Dialect::name`].
    pub engine: String,
    pub sql: String,
    /// It was made by `EXPLAIN ANALYZE` (the actual figures are there).
    pub analyzed: bool,
    pub planning_ms: Option<f64>,
    pub execution_ms: Option<f64>,
    pub root: PlanNode,
}

/// What the heat colors show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    /// Time of the operator itself (after ANALYZE; the cost otherwise).
    Time,
    Cost,
    /// Rows found (or expected).
    Rows,
}

impl Plan {
    pub fn dialect(&self) -> Dialect {
        Dialect::from_engine(&self.engine)
    }

    /// The nodes in pre-order (the order of their ids).
    pub fn flat(&self) -> Vec<&PlanNode> {
        let mut v = Vec::new();
        self.root.walk(&mut v);
        v
    }

    pub fn node(&self, id: usize) -> Option<&PlanNode> {
        self.flat().into_iter().find(|n| n.id == id)
    }

    /// Numbers the nodes 0.. in pre-order.
    pub fn renumber(&mut self) {
        fn go(n: &mut PlanNode, next: &mut usize) {
            n.id = *next;
            *next += 1;
            for c in &mut n.children {
                go(c, next);
            }
        }
        let mut next = 0;
        go(&mut self.root, &mut next);
    }

    /// How deep node `id` is (the root is 0).
    pub fn depth_of(&self, id: usize) -> usize {
        fn go(n: &PlanNode, id: usize, d: usize) -> Option<usize> {
            if n.id == id {
                return Some(d);
            }
            n.children.iter().find_map(|c| go(c, id, d + 1))
        }
        go(&self.root, id, 0).unwrap_or(0)
    }

    /// Whether the plan holds a real figure of time (not only the optimizer's guesses).
    pub fn has_times(&self) -> bool {
        self.flat().iter().any(|n| n.self_ms.is_some())
    }

    /// For each node (by id) the share, 0 to 1, of the plan's total that the node itself is.
    pub fn shares(&self, metric: Metric) -> Vec<f64> {
        let v = self.shares_of(metric);
        if v.iter().sum::<f64>() > 0.0 {
            return v;
        }
        // Nothing measured (all times zero, no cost): the rows tell where the work is, and with no
        // numbers at all (SQLite) the kinds of the operators do.
        if metric == Metric::Time {
            let c = self.shares_of(Metric::Cost);
            if c.iter().sum::<f64>() > 0.0 {
                return c;
            }
        }
        if metric != Metric::Rows {
            let r = self.shares_of(Metric::Rows);
            if r.iter().sum::<f64>() > 0.0 {
                return r;
            }
        }
        self.shares_by_kind()
    }

    /// Whether any operator carries a time, a cost or a row count (otherwise, as with SQLite's
    /// `EXPLAIN QUERY PLAN`, the shares are only a guess from the operators' kinds).
    pub fn has_measures(&self) -> bool {
        self.flat().iter().any(|n| {
            n.self_ms.is_some()
                || n.cost.is_some()
                || n.actual_rows.is_some()
                || n.est_rows.is_some()
        })
    }

    /// A plan with no numbers at all (SQLite): the work is guessed from what the operators do, a
    /// full scan weighing most, so that the boxes still tell where to look.
    fn shares_by_kind(&self) -> Vec<f64> {
        let own: Vec<f64> = self
            .flat()
            .iter()
            .map(|n| match n.kind {
                Kind::SeqScan => 8.0,
                Kind::IndexScan => 2.0,
                Kind::IndexOnly => 1.0,
                Kind::Join => 3.0,
                Kind::Sort => 3.0,
                Kind::Aggregate => 2.0,
                Kind::Materialize => 2.0,
                Kind::Filter | Kind::Limit => 0.5,
                Kind::Other => 1.0,
            })
            .collect();
        let total: f64 = own.iter().sum();
        if total <= 0.0 {
            return own;
        }
        own.into_iter().map(|v| v / total).collect()
    }

    fn shares_of(&self, metric: Metric) -> Vec<f64> {
        let nodes = self.flat();
        let metric = if metric == Metric::Time && !self.has_times() {
            Metric::Cost
        } else {
            metric
        };
        let own: Vec<f64> = nodes
            .iter()
            .map(|n| match metric {
                Metric::Time => n.self_ms.unwrap_or(0.0),
                Metric::Cost => self_cost(n),
                Metric::Rows => {
                    n.actual_rows.or(n.est_rows).unwrap_or(0.0) * n.loops.unwrap_or(1.0).max(1.0)
                }
            })
            .map(|v| v.max(0.0))
            .collect();
        let total: f64 = own.iter().sum();
        if total <= 0.0 {
            return vec![0.0; nodes.len()];
        }
        own.into_iter().map(|v| v / total).collect()
    }

    /// The ids of the nodes that have a warning, worst first.
    pub fn warned(&self) -> Vec<usize> {
        let mut v: Vec<(Severity, usize)> = self
            .flat()
            .iter()
            .filter(|n| !n.warnings.is_empty())
            .map(|n| {
                (
                    n.warnings
                        .iter()
                        .map(|w| w.severity)
                        .max()
                        .unwrap_or(Severity::Info),
                    n.id,
                )
            })
            .collect();
        v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        v.into_iter().map(|(_, id)| id).collect()
    }

    /// The plan's total: the execution time when known, the root's inclusive time, else the cost.
    pub fn total_text(&self) -> String {
        if let Some(t) = self.execution_ms.or(self.root.time_ms) {
            let mut s = format!("{} total", fmt_ms(t));
            if let Some(p) = self.planning_ms {
                s.push_str(&format!(", planning {}", fmt_ms(p)));
            }
            return s;
        }
        // MySQL gives no cost to some operators on top: the biggest one stands for the plan.
        let top = self
            .flat()
            .iter()
            .filter_map(|n| n.cost)
            .fold(None, |m: Option<f64>, c| Some(m.map_or(c, |m| m.max(c))));
        match top {
            Some(c) => format!("cost {}", fmt_num(c)),
            None => String::new(),
        }
    }

    /// The plan as indented text, one operator a line.
    pub fn to_text(&self) -> String {
        let shares = self.shares(Metric::Time);
        let mut out = String::new();
        fn go(n: &PlanNode, depth: usize, shares: &[f64], out: &mut String) {
            out.push_str(&"  ".repeat(depth));
            if depth > 0 {
                out.push_str("-> ");
            }
            out.push_str(&n.title());
            out.push_str(&figures(n));
            if let Some(s) = shares.get(n.id).filter(|s| **s >= 0.005) {
                out.push_str(&format!("  [{:.0}% of the time]", s * 100.0));
            }
            out.push('\n');
            let cond = n.condition();
            if !cond.is_empty() {
                out.push_str(&"  ".repeat(depth + 1));
                out.push_str(&format!("   {cond}\n"));
            }
            for w in &n.warnings {
                out.push_str(&"  ".repeat(depth + 1));
                out.push_str(&format!(
                    "   ! {}{}\n",
                    w.text,
                    w.suggestion
                        .as_ref()
                        .map(|s| format!(" -> {s}"))
                        .unwrap_or_default()
                ));
            }
            for c in &n.children {
                go(c, depth + 1, shares, out);
            }
        }
        go(&self.root, 0, &shares, &mut out);
        out
    }

    /// Runs the analysis again after the plan was changed (the parsers call it).
    pub fn finish(&mut self) {
        self.renumber();
        analyze(self);
    }
}

fn self_cost(n: &PlanNode) -> f64 {
    let kids: f64 = n.children.iter().map(|c| c.cost.unwrap_or(0.0)).sum();
    (n.cost.unwrap_or(0.0) - kids).max(0.0)
}

/// `(cost=0..10 rows=5) (actual 1.2 ms rows=5 loops=1)`.
pub fn figures(n: &PlanNode) -> String {
    let mut s = String::new();
    if let Some(c) = n.cost {
        s.push_str(&format!("  (cost {}", fmt_num(c)));
        if let Some(r) = n.est_rows {
            s.push_str(&format!(", rows {}", fmt_num(r)));
        }
        s.push(')');
    } else if let Some(r) = n.est_rows {
        s.push_str(&format!("  (rows {})", fmt_num(r)));
    }
    if n.actual_rows.is_some() || n.time_ms.is_some() {
        s.push_str("  (actual");
        if let Some(t) = n.time_ms {
            s.push_str(&format!(" {}", fmt_ms(t)));
        }
        if let Some(r) = n.actual_rows {
            s.push_str(&format!(", rows {}", fmt_num(r)));
        }
        if let Some(l) = n.loops.filter(|l| *l != 1.0) {
            s.push_str(&format!(", loops {}", fmt_num(l)));
        }
        s.push(')');
    }
    s
}

pub fn fmt_ms(ms: f64) -> String {
    if ms >= 1000.0 {
        format!("{:.2} s", ms / 1000.0)
    } else if ms >= 10.0 {
        format!("{ms:.1} ms")
    } else if ms >= 0.01 {
        format!("{ms:.2} ms")
    } else {
        format!("{:.0} us", ms * 1000.0)
    }
}

/// A figure with thousands separators and no useless decimals.
pub fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "?".into();
    }
    let (int, frac) = if v.abs() >= 100.0 || v.fract() == 0.0 {
        (format!("{:.0}", v), String::new())
    } else {
        let s = format!("{v:.2}");
        let (a, b) = s
            .split_once('.')
            .map(|(a, b)| (a.to_string(), b.trim_end_matches('0').to_string()))
            .unwrap_or((s.clone(), String::new()));
        (a, b)
    };
    let neg = int.starts_with('-');
    let digits = int.trim_start_matches('-');
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if neg {
        out.insert(0, '-');
    }
    if !frac.is_empty() {
        out.push('.');
        out.push_str(&frac);
    }
    out
}

// ---- asking the engines for a plan ------------------------------------------------------------

/// The statement that makes the plan of `sql` in a form [`super::plan_parse::parse_result`] reads:
/// PostgreSQL's and MySQL's JSON, MySQL's tree for `ANALYZE`, SQLite's rows, DuckDB's boxes.
pub fn explain_sql(dialect: Dialect, sql: &str, analyze: bool) -> Result<String, String> {
    let sql = sql.trim().trim_end_matches(';').trim_end();
    Ok(match dialect {
        Dialect::Sqlite => {
            if analyze {
                return Err(
                    "SQLite has no EXPLAIN ANALYZE: it shows the plan (EXPLAIN QUERY PLAN)".into(),
                );
            }
            format!("EXPLAIN QUERY PLAN {sql}")
        }
        Dialect::Postgres => {
            if analyze {
                format!("EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) {sql}")
            } else {
                format!("EXPLAIN (FORMAT JSON) {sql}")
            }
        }
        Dialect::MySql => {
            if analyze {
                format!("EXPLAIN ANALYZE {sql}")
            } else {
                format!("EXPLAIN FORMAT=JSON {sql}")
            }
        }
        Dialect::DuckDb => {
            if analyze {
                format!("EXPLAIN ANALYZE {sql}")
            } else {
                format!("EXPLAIN {sql}")
            }
        }
        Dialect::Generic => {
            return Err("an ODBC source has no common EXPLAIN: ask the driver's database".into());
        }
    })
}

// ---- the analysis -----------------------------------------------------------------------------

/// Fills `self_ms`, the shares' inputs, and the warnings of every node.
pub fn analyze(plan: &mut Plan) {
    let dialect = plan.dialect();
    fn times(n: &mut PlanNode) {
        for c in &mut n.children {
            times(c);
        }
        let kids: f64 = n.children.iter().map(|c| c.time_ms.unwrap_or(0.0)).sum();
        match (n.time_ms, n.self_ms) {
            // The engine gave the operator's own time (DuckDB): the inclusive one is the sum.
            (None, Some(s)) => n.time_ms = Some(s + kids),
            (Some(t), None) => n.self_ms = Some((t - kids).max(0.0)),
            _ => {}
        }
    }
    times(&mut plan.root);
    if plan.execution_ms.is_none() && plan.analyzed {
        plan.execution_ms = plan.root.time_ms;
    }
    fn warn(n: &mut PlanNode, parent_filter: Option<String>, d: Dialect, analyzed: bool) {
        n.warnings.clear();
        scan_warnings(n, parent_filter.as_deref(), d);
        general_warnings(n, d, analyzed);
        let own = if n.kind == Kind::Filter {
            Some(n.condition().to_string())
        } else {
            None
        };
        let pass = own
            .filter(|c| !c.is_empty())
            .or(if matches!(n.kind, Kind::Other) {
                parent_filter
            } else {
                None
            });
        for c in &mut n.children {
            warn(c, pass.clone(), d, analyzed);
        }
    }
    let analyzed = plan.analyzed;
    warn(&mut plan.root, None, dialect, analyzed);
}

fn push(n: &mut PlanNode, severity: Severity, text: impl Into<String>, suggestion: Option<String>) {
    n.warnings.push(Warning {
        severity,
        text: text.into(),
        suggestion,
    });
}

/// The `CREATE INDEX` that would help a scan filtered by `cond`.
pub fn index_suggestion(d: Dialect, relation: &str, alias: &str, cond: &str) -> Option<String> {
    let cols = filter_columns(cond, &[relation, alias]);
    if cols.is_empty() || relation.is_empty() || relation.starts_with('<') {
        return None;
    }
    let short: Vec<&str> = cols.iter().take(3).map(String::as_str).collect();
    let name = format!(
        "idx_{}_{}",
        relation.rsplit('.').next().unwrap_or(relation),
        short.join("_")
    )
    .to_lowercase();
    let q = |s: &str| d.quote_ident(s, false);
    Some(format!(
        "CREATE INDEX {} ON {} ({});",
        q(&name),
        relation,
        short.iter().map(|c| q(c)).collect::<Vec<_>>().join(", ")
    ))
}

fn scan_warnings(n: &mut PlanNode, parent_filter: Option<&str>, d: Dialect) {
    if n.kind != Kind::SeqScan || n.relation.starts_with('<') {
        return;
    }
    let cond = {
        let own = n.condition().to_string();
        if own.is_empty() {
            parent_filter.unwrap_or("").to_string()
        } else {
            own
        }
    };
    let scanned = n.actual_rows.or(n.est_rows).unwrap_or(0.0);
    let removed: f64 = n
        .prop("Rows Removed by Filter")
        .and_then(|v| v.replace(',', "").parse().ok())
        .unwrap_or(0.0);
    let read = scanned + removed;
    // The rows a scan outputs are few when a filter is good; its cost shows how much it reads.
    let big = read >= 1000.0
        || n.est_rows.is_some_and(|r| r >= 1000.0)
        || n.cost.is_some_and(|c| c >= 100.0)
        || (n.est_rows.is_none() && n.actual_rows.is_none());
    let target = if n.relation.is_empty() {
        n.title()
    } else {
        n.relation.clone()
    };
    if cond.is_empty() {
        if big && n.est_rows.is_some_and(|r| r >= 100_000.0) {
            let text = format!(
                "{target} is read completely ({} rows): fine if the statement needs them all",
                fmt_num(n.est_rows.unwrap_or(0.0))
            );
            push(n, Severity::Info, text, None);
        }
        return;
    }
    let suggestion = index_suggestion(d, &n.relation, &n.alias, &cond);
    if removed > 0.0 && read > 0.0 && removed / read >= 0.9 && read >= 100.0 {
        let text = format!(
            "{target} is read completely and the filter throws away {:.0}% of {} rows",
            removed * 100.0 / read,
            fmt_num(read)
        );
        push(n, Severity::Bad, text, suggestion);
    } else if big {
        push(
            n,
            Severity::Warn,
            format!(
                "{target} is read completely (sequential scan) although a filter is applied: no index is used"
            ),
            suggestion,
        );
    } else {
        push(
            n,
            Severity::Info,
            format!("{target} is read completely; the table is small, so a scan is cheap"),
            None,
        );
    }
}

fn general_warnings(n: &mut PlanNode, d: Dialect, analyzed: bool) {
    if let (Some(e), Some(a)) = (n.est_rows, n.actual_rows) {
        let (lo, hi) = (e.min(a).max(0.5), e.max(a).max(0.5));
        if hi / lo >= 10.0 && hi >= 100.0 {
            let (how, fix) = if a > e {
                (
                    "under",
                    "run ANALYZE on the tables so the statistics are current",
                )
            } else {
                (
                    "over",
                    "run ANALYZE on the tables so the statistics are current",
                )
            };
            let text = format!(
                "{} estimated {} rows but found {} ({}estimated {:.0}x)",
                n.op,
                fmt_num(e),
                fmt_num(a),
                how,
                hi / lo
            );
            push(n, Severity::Warn, text, Some(fix.into()));
        }
    }
    if n.kind == Kind::Sort {
        let method = n.prop("Sort Method").unwrap_or("").to_string();
        if method.to_ascii_lowercase().contains("external")
            || n.prop("Sort Space Type")
                .is_some_and(|t| t.eq_ignore_ascii_case("disk"))
        {
            push(
                n,
                Severity::Bad,
                format!("the sort spilled to disk ({method})"),
                Some("raise work_mem or add an index that returns the rows in this order".into()),
            );
        }
    }
    if let Some(b) = n
        .prop("Hash Batches")
        .or(n.prop("HashAgg Batches"))
        .and_then(|v| v.parse::<f64>().ok())
        && b > 1.0
    {
        push(
            n,
            Severity::Warn,
            format!("the hash table did not fit in memory ({b:.0} batches)"),
            Some("raise work_mem".into()),
        );
    }
    if n.kind == Kind::Join {
        let op = n.op.to_ascii_lowercase();
        if op.contains("cross")
            || (op.contains("nested")
                && n.condition().is_empty()
                && n.children.len() == 2
                && d != Dialect::MySql
                && d != Dialect::Sqlite)
        {
            push(
                n,
                Severity::Bad,
                "a join without a condition multiplies the rows of both sides",
                Some("check that the join has an ON condition".into()),
            );
        }
        if op.contains("nested")
            && let Some(inner) = n.children.get(1).cloned()
        {
            let loops = inner.loops.unwrap_or(0.0);
            if inner.kind == Kind::SeqScan && loops >= 100.0 && analyzed {
                let text = format!(
                    "the inner side is scanned completely {} times",
                    fmt_num(loops)
                );
                let fix = index_suggestion(d, &inner.relation, &inner.alias, inner.condition())
                    .or(Some("index the join column of the inner table".into()));
                push(n, Severity::Bad, text, fix);
            }
        }
    }
    // Engine-specific notes the parsers put in `Extra`.
    if let Some(extra) = n.prop("Extra").map(str::to_string) {
        let e = extra.to_ascii_lowercase();
        if e.contains("filesort") {
            push(
                n,
                Severity::Warn,
                "MySQL sorts the rows in a temporary file (Using filesort)",
                Some("an index in the ORDER BY order avoids the sort".into()),
            );
        }
        if e.contains("using temporary") {
            push(
                n,
                Severity::Warn,
                "MySQL builds a temporary table (Using temporary)",
                None,
            );
        }
        if e.contains("join buffer") {
            push(
                n,
                Severity::Bad,
                "the join has no usable index (Using join buffer)",
                Some("index the join columns".into()),
            );
        }
    }
    if d == Dialect::Sqlite {
        let o = n.op.to_ascii_uppercase();
        if o.contains("TEMP B-TREE") {
            let text = format!(
                "SQLite builds a temporary B-tree ({})",
                n.detail.to_lowercase()
            );
            push(
                n,
                Severity::Info,
                text,
                Some("an index in this order avoids it".into()),
            );
        }
    }
}

/// The column names a condition compares (`o.total > 100 AND c.id = o.cust_id`): the ones of the
/// table (`owners`: its name and alias), equalities first.
pub fn filter_columns(cond: &str, owners: &[&str]) -> Vec<String> {
    let chars: Vec<char> = cond.chars().collect();
    let mut eq = Vec::new();
    let mut range = Vec::new();
    let mut i = 0;
    let is_id = |c: char| c.is_alphanumeric() || c == '_';
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            // A string literal.
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                i += 1;
            }
            i += 1;
            continue;
        }
        if !(c.is_alphabetic() || c == '_' || c == '"' || c == '`') {
            i += 1;
            continue;
        }
        // A (qualified) name.
        let start = i;
        let mut parts: Vec<String> = Vec::new();
        loop {
            let mut part = String::new();
            if i < chars.len() && (chars[i] == '"' || chars[i] == '`') {
                let q = chars[i];
                i += 1;
                while i < chars.len() && chars[i] != q {
                    part.push(chars[i]);
                    i += 1;
                }
                i += 1;
            } else {
                while i < chars.len() && is_id(chars[i]) {
                    part.push(chars[i]);
                    i += 1;
                }
            }
            parts.push(part);
            if i + 1 < chars.len()
                && chars[i] == '.'
                && (chars[i + 1].is_alphabetic()
                    || chars[i + 1] == '_'
                    || chars[i + 1] == '"'
                    || chars[i + 1] == '`')
            {
                i += 1;
            } else {
                break;
            }
        }
        let after_cast = start >= 2 && chars[start - 1] == ':' && chars[start - 2] == ':';
        let word = parts.last().cloned().unwrap_or_default();
        let upper = word.to_ascii_uppercase();
        let keyword = matches!(
            upper.as_str(),
            "AND"
                | "OR"
                | "NOT"
                | "NULL"
                | "TRUE"
                | "FALSE"
                | "IS"
                | "IN"
                | "LIKE"
                | "ILIKE"
                | "BETWEEN"
                | "ANY"
                | "ALL"
                | "ARRAY"
                | "CASE"
                | "WHEN"
                | "THEN"
                | "ELSE"
                | "END"
                | "AS"
                | "DATE"
                | "TIMESTAMP"
                | "INTERVAL"
        );
        let followed_by_paren = chars.get(i) == Some(&'(');
        if followed_by_paren {
            // A function call: its arguments are not index columns.
            let mut depth = 0;
            while i < chars.len() {
                match chars[i] {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            continue;
        }
        if after_cast || keyword || word.is_empty() || word.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        // The table part must be ours (or absent).
        if parts.len() >= 2 {
            let owner = &parts[parts.len() - 2];
            if !owners
                .iter()
                .any(|o| !o.is_empty() && o.eq_ignore_ascii_case(owner))
            {
                continue;
            }
        }
        // What follows: closing parens, casts, then the operator.
        let mut j = i;
        loop {
            while j < chars.len() && (chars[j] == ' ' || chars[j] == ')') {
                j += 1;
            }
            if j + 1 < chars.len() && chars[j] == ':' && chars[j + 1] == ':' {
                j += 2;
                while j < chars.len() && (is_id(chars[j]) || chars[j] == ' ' && false) {
                    j += 1;
                }
                continue;
            }
            break;
        }
        let rest: String = chars[j..chars.len().min(j + 12)]
            .iter()
            .collect::<String>()
            .to_ascii_uppercase();
        let is_eq = rest.starts_with("= ")
            || rest.starts_with("=") && !rest.starts_with("=>")
            || rest.starts_with("IN ")
            || rest.starts_with("IN(")
            || rest.starts_with("IS ");
        let is_range = rest.starts_with("<")
            || rest.starts_with(">")
            || rest.starts_with("!=")
            || rest.starts_with("LIKE")
            || rest.starts_with("ILIKE")
            || rest.starts_with("BETWEEN")
            || rest.starts_with("~~");
        if is_eq && !rest.starts_with("IS NOT") {
            if !eq.contains(&word) {
                eq.push(word);
            }
        } else if (is_range || rest.starts_with("IS NOT")) && !range.contains(&word) {
            range.push(word);
        }
    }
    let rest: Vec<String> = range.into_iter().filter(|r| !eq.contains(r)).collect();
    eq.extend(rest);
    eq
}

// ---- comparing two plans ----------------------------------------------------------------------

/// One line of the side-by-side comparison.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffRow {
    /// The node of the first plan.
    pub a: Option<usize>,
    /// The node of the second plan.
    pub b: Option<usize>,
    pub depth: usize,
    /// What changed: `same`, `slower`, `faster`, `only in A`, `only in B`, `changed`.
    pub change: &'static str,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanDiff {
    pub rows: Vec<DiffRow>,
    /// Sentences about the totals and the operators that differ.
    pub summary: Vec<String>,
}

fn node_key(n: &PlanNode) -> String {
    format!(
        "{:?}|{}|{}",
        n.kind,
        n.op.to_ascii_lowercase(),
        n.relation.to_ascii_lowercase()
    )
}

/// Matches the operators of two plans (the longest common run of the same operators on the same
/// tables, in tree order) and says what got faster, slower or different.
pub fn compare(a: &Plan, b: &Plan) -> PlanDiff {
    let fa = a.flat();
    let fb = b.flat();
    let ka: Vec<String> = fa.iter().map(|n| node_key(n)).collect();
    let kb: Vec<String> = fb.iter().map(|n| node_key(n)).collect();
    let (n, m) = (ka.len(), kb.len());
    let mut t = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i][j] = if ka[i] == kb[j] {
                t[i + 1][j + 1] + 1
            } else {
                t[i + 1][j].max(t[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut pairs: Vec<(Option<usize>, Option<usize>)> = Vec::new();
    while i < n || j < m {
        if i < n && j < m && ka[i] == kb[j] {
            pairs.push((Some(i), Some(j)));
            i += 1;
            j += 1;
        } else if j >= m || (i < n && t[i + 1][j] >= t[i][j + 1]) {
            pairs.push((Some(i), None));
            i += 1;
        } else {
            pairs.push((None, Some(j)));
            j += 1;
        }
    }
    let timed = a.has_times() && b.has_times();
    let mut rows = Vec::new();
    let mut summary = Vec::new();
    for (x, y) in pairs {
        match (x, y) {
            (Some(x), Some(y)) => {
                let (na, nb) = (fa[x], fb[y]);
                let (change, note) = if timed {
                    ratio_change(na.self_ms, nb.self_ms, "time", fmt_ms)
                } else {
                    ratio_change(na.cost, nb.cost, "cost", fmt_num)
                };
                let (change, note) = if change == "same" && na.index != nb.index {
                    (
                        "changed",
                        format!("index {} -> {}", dash(&na.index), dash(&nb.index)),
                    )
                } else {
                    (change, note)
                };
                rows.push(DiffRow {
                    a: Some(na.id),
                    b: Some(nb.id),
                    depth: a.depth_of(na.id).max(b.depth_of(nb.id)),
                    change,
                    note,
                });
            }
            (Some(x), None) => rows.push(DiffRow {
                a: Some(fa[x].id),
                b: None,
                depth: a.depth_of(fa[x].id),
                change: "only in A",
                note: fa[x].title(),
            }),
            (None, Some(y)) => rows.push(DiffRow {
                a: None,
                b: Some(fb[y].id),
                depth: b.depth_of(fb[y].id),
                change: "only in B",
                note: fb[y].title(),
            }),
            (None, None) => {}
        }
    }
    // Totals.
    if let (Some(x), Some(y)) = (
        a.execution_ms.or(a.root.time_ms),
        b.execution_ms.or(b.root.time_ms),
    ) {
        summary.push(format!(
            "Time: A {} / B {} ({})",
            fmt_ms(x),
            fmt_ms(y),
            speed_words(x, y)
        ));
    }
    if let (Some(x), Some(y)) = (a.root.cost, b.root.cost) {
        summary.push(format!(
            "Cost: A {} / B {} ({})",
            fmt_num(x),
            fmt_num(y),
            speed_words(x, y)
        ));
    }
    let scans = |p: &Plan, k: Kind| p.flat().iter().filter(|n| n.kind == k).count();
    for (k, name) in [
        (Kind::SeqScan, "full scans"),
        (Kind::IndexScan, "index scans"),
        (Kind::Sort, "sorts"),
        (Kind::Join, "joins"),
    ] {
        let (x, y) = (scans(a, k), scans(b, k));
        if x != y {
            summary.push(format!("{name}: A has {x}, B has {y}"));
        }
    }
    for r in rows
        .iter()
        .filter(|r| r.change == "only in A" || r.change == "only in B")
    {
        summary.push(format!("{}: {}", r.change, r.note));
    }
    let (wa, wb) = (
        a.flat().iter().map(|n| n.warnings.len()).sum::<usize>(),
        b.flat().iter().map(|n| n.warnings.len()).sum::<usize>(),
    );
    if wa != wb {
        summary.push(format!("warnings: A has {wa}, B has {wb}"));
    }
    if summary.is_empty() {
        summary.push("The two plans have the same shape and figures.".into());
    }
    PlanDiff { rows, summary }
}

fn dash(s: &str) -> &str {
    if s.is_empty() { "(none)" } else { s }
}

fn speed_words(a: f64, b: f64) -> String {
    if a <= 0.0 || b <= 0.0 {
        return "no ratio".into();
    }
    let r = a / b;
    if (0.95..=1.05).contains(&r) {
        "about the same".into()
    } else if r > 1.0 {
        format!("B is {r:.1}x lower")
    } else {
        format!("B is {:.1}x higher", 1.0 / r)
    }
}

fn ratio_change(
    a: Option<f64>,
    b: Option<f64>,
    what: &str,
    f: fn(f64) -> String,
) -> (&'static str, String) {
    match (a, b) {
        (Some(x), Some(y)) => {
            let big = x.max(y);
            if big <= 0.0 || (x - y).abs() / big < 0.1 {
                ("same", format!("{what} {} / {}", f(x), f(y)))
            } else if y < x {
                (
                    "faster",
                    format!("{what} {} -> {} ({:.1}x less)", f(x), f(y), x / y.max(1e-9)),
                )
            } else {
                (
                    "slower",
                    format!("{what} {} -> {} ({:.1}x more)", f(x), f(y), y / x.max(1e-9)),
                )
            }
        }
        _ => ("same", String::new()),
    }
}

// ---- saving ---------------------------------------------------------------------------------

impl Plan {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Plan, String> {
        let mut p: Plan =
            serde_json::from_str(text).map_err(|e| format!("not a saved plan: {e}"))?;
        p.renumber();
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::super::plan_parse::*;
    use super::*;

    #[test]
    fn filter_columns_finds_the_compared_columns() {
        let c = filter_columns(
            "((o.total > 100.00) AND (o.cust_id = c.id) AND (o.status = 'x'))",
            &["fx_ord", "o"],
        );
        assert_eq!(c, vec!["cust_id", "status", "total"]);
        assert_eq!(
            filter_columns("((cust_id)::numeric > '5'::numeric)", &["t"]),
            vec!["cust_id"]
        );
        assert!(filter_columns("lower(name) = 'a'", &["t"]).is_empty());
    }

    #[test]
    fn explain_statements() {
        assert_eq!(
            explain_sql(Dialect::Postgres, "select 1;", false).unwrap(),
            "EXPLAIN (FORMAT JSON) select 1"
        );
        assert!(
            explain_sql(Dialect::Postgres, "select 1", true)
                .unwrap()
                .contains("ANALYZE, BUFFERS, FORMAT JSON")
        );
        assert_eq!(
            explain_sql(Dialect::MySql, "select 1", false).unwrap(),
            "EXPLAIN FORMAT=JSON select 1"
        );
        assert_eq!(
            explain_sql(Dialect::MySql, "select 1", true).unwrap(),
            "EXPLAIN ANALYZE select 1"
        );
        assert_eq!(
            explain_sql(Dialect::Sqlite, "select 1", false).unwrap(),
            "EXPLAIN QUERY PLAN select 1"
        );
        assert!(explain_sql(Dialect::Sqlite, "select 1", true).is_err());
        assert_eq!(
            explain_sql(Dialect::DuckDb, "select 1", true).unwrap(),
            "EXPLAIN ANALYZE select 1"
        );
    }

    #[test]
    fn pg_analyzed_plan_has_shares_and_warnings() {
        let p = parse_pg_json(include_str!(
            "../../../final-forge/tests/fixtures/plans/pg_join_analyze.json"
        ))
        .unwrap();
        assert!(p.analyzed && p.has_times());
        let shares = p.shares(Metric::Time);
        let total: f64 = shares.iter().sum();
        assert!((total - 1.0).abs() < 1e-6, "{total}");
        assert!(!p.warned().is_empty());
        let text = p.to_text();
        assert!(text.contains("Seq Scan on fx_ord o"), "{text}");
    }

    #[test]
    fn compare_a_seq_scan_with_an_index_scan() {
        let a = parse_pg_json(include_str!(
            "../../../final-forge/tests/fixtures/plans/pg_seq.json"
        ))
        .unwrap();
        let b = parse_pg_json(include_str!(
            "../../../final-forge/tests/fixtures/plans/pg_idx_analyze.json"
        ))
        .unwrap();
        let d = compare(&a, &b);
        assert!(
            d.rows.iter().any(|r| r.change == "only in A"),
            "{:?}",
            d.rows
        );
        assert!(d.rows.iter().any(|r| r.change == "only in B"));
        assert!(
            d.summary
                .iter()
                .any(|s| s.contains("full scans: A has 1, B has 0")),
            "{:?}",
            d.summary
        );
        let same = compare(&a, &a);
        assert!(same.rows.iter().all(|r| r.change == "same"));
    }

    #[test]
    fn plans_survive_a_save() {
        let p = parse_pg_json(include_str!(
            "../../../final-forge/tests/fixtures/plans/pg_join.json"
        ))
        .unwrap();
        let q = Plan::from_json(&p.to_json()).unwrap();
        assert_eq!(p, q);
        assert!(Plan::from_json("{}").is_err());
    }

    #[test]
    fn numbers_are_readable() {
        assert_eq!(fmt_num(15960.0), "15,960");
        assert_eq!(fmt_num(0.25), "0.25");
        assert_eq!(fmt_num(1234567.4), "1,234,567");
        assert_eq!(fmt_ms(0.004), "4 us");
        assert_eq!(fmt_ms(12.34), "12.3 ms");
        assert_eq!(fmt_ms(2500.0), "2.50 s");
    }
}
