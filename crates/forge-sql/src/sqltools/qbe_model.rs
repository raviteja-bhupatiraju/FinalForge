//! The visual query builder's model: tables on a canvas, joins between them and a grid of fields
//! (show, sort, criteria, totals), and the SQL it stands for, in the dialect of the connection.
//!
//! The model is pure data: [`Query::to_sql`] writes the SQL ([`Query::sql_with_warnings`] also says
//! what the dialect cannot do), [`parse_sql`] reads SQL (with the parser of `sqltools`) of the shape the designer draws back into a
//! model (anything beyond that is an error naming what was too much), [`suggest_joins`] finds the
//! joins of a table added to the canvas from the foreign keys (and, failing those, from the names),
//! and [`QueryFile`] saves a query as TOML.  Nothing here knows about windows or connections.

use ccl::db::schema::{Schema, TableInfo};
use serde::{Deserialize, Serialize};

use super::dialect::Dialect;

// ---- the model ------------------------------------------------------------------------------

/// How two tables are joined.  `Left` keeps every row of the join's `left` table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum JoinKind {
    #[default]
    Inner,
    Left,
    Right,
    Full,
}

impl JoinKind {
    pub const ALL: [JoinKind; 4] = [
        JoinKind::Inner,
        JoinKind::Left,
        JoinKind::Right,
        JoinKind::Full,
    ];

    pub fn keyword(self) -> &'static str {
        match self {
            JoinKind::Inner => "INNER JOIN",
            JoinKind::Left => "LEFT JOIN",
            JoinKind::Right => "RIGHT JOIN",
            JoinKind::Full => "FULL JOIN",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            JoinKind::Inner => "Inner join (rows with a match on both sides)",
            JoinKind::Left => "Left join (every row of the left table)",
            JoinKind::Right => "Right join (every row of the right table)",
            JoinKind::Full => "Full join (every row of both)",
        }
    }

    /// The same join seen from the other table.
    fn flipped(self) -> JoinKind {
        match self {
            JoinKind::Left => JoinKind::Right,
            JoinKind::Right => JoinKind::Left,
            k => k,
        }
    }

    /// The next kind in the order Inner, Left, Right, Full (for a click that cycles).
    pub fn next(self) -> JoinKind {
        match self {
            JoinKind::Inner => JoinKind::Left,
            JoinKind::Left => JoinKind::Right,
            JoinKind::Right => JoinKind::Full,
            JoinKind::Full => JoinKind::Inner,
        }
    }
}

/// Whether `dialect` has `kind` (MySQL has no `FULL JOIN`).
pub fn supports_join(dialect: Dialect, kind: JoinKind) -> bool {
    !(dialect == Dialect::MySql && kind == JoinKind::Full)
}

/// What a box on the canvas reads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    /// A table or view (`schema.name`).
    Table(String),
    /// A query of its own (a derived table).
    Query(Box<Query>),
}

/// A box of the canvas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QTable {
    pub id: u32,
    pub source: Source,
    /// The alias; empty: the table's own name (or one made up when two boxes read the same table).
    #[serde(default)]
    pub alias: String,
    /// Where the box is on the canvas.
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    /// The order the box lists its columns in, when the user dragged them about (empty: the table's own).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
}

impl QTable {
    /// `columns` (as the table has them) in this box's order: the columns the order names first, in
    /// its sequence, the others after, in theirs.
    pub fn ordered(&self, columns: Vec<String>) -> Vec<String> {
        if self.order.is_empty() {
            return columns;
        }
        let rank = |c: &String| {
            self.order
                .iter()
                .position(|o| o.eq_ignore_ascii_case(c))
                .unwrap_or(usize::MAX)
        };
        let mut out = columns;
        out.sort_by_key(rank); // stable: columns the order does not name keep their places, after
        out
    }
}

/// A join: `pairs` of columns (of `left` and `right`) compared with `op`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Join {
    pub left: u32,
    pub right: u32,
    pub pairs: Vec<(String, String)>,
    #[serde(default)]
    pub kind: JoinKind,
    /// `=` unless the join says another (`<>`, `<`, `>`, `<=`, `>=`).
    #[serde(default = "equals")]
    pub op: String,
}

fn equals() -> String {
    "=".into()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    None,
    Asc,
    Desc,
}

impl Sort {
    pub fn next(self) -> Sort {
        match self {
            Sort::None => Sort::Asc,
            Sort::Asc => Sort::Desc,
            Sort::Desc => Sort::None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Sort::None => "",
            Sort::Asc => "Ascending",
            Sort::Desc => "Descending",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aggregate {
    #[default]
    None,
    Count,
    CountDistinct,
    Sum,
    Avg,
    Min,
    Max,
}

impl Aggregate {
    pub const ALL: [Aggregate; 7] = [
        Aggregate::None,
        Aggregate::Count,
        Aggregate::CountDistinct,
        Aggregate::Sum,
        Aggregate::Avg,
        Aggregate::Min,
        Aggregate::Max,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Aggregate::None => "",
            Aggregate::Count => "Count",
            Aggregate::CountDistinct => "Count distinct",
            Aggregate::Sum => "Sum",
            Aggregate::Avg => "Average",
            Aggregate::Min => "Min",
            Aggregate::Max => "Max",
        }
    }

    pub fn from_label(s: &str) -> Aggregate {
        Aggregate::ALL
            .into_iter()
            .find(|a| a.label().eq_ignore_ascii_case(s.trim()))
            .unwrap_or(Aggregate::None)
    }

    /// `COUNT(x)`, `COUNT(DISTINCT x)`...
    pub fn apply(self, expr: &str) -> String {
        match self {
            Aggregate::None => expr.to_string(),
            Aggregate::Count => format!("COUNT({expr})"),
            Aggregate::CountDistinct => format!("COUNT(DISTINCT {expr})"),
            Aggregate::Sum => format!("SUM({expr})"),
            Aggregate::Avg => format!("AVG({expr})"),
            Aggregate::Min => format!("MIN({expr})"),
            Aggregate::Max => format!("MAX({expr})"),
        }
    }
}

/// A subquery as a field's condition: `column IN (SELECT ...)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubOp {
    #[default]
    In,
    NotIn,
    Eq,
    Lt,
    Gt,
}

impl SubOp {
    pub fn sql(self) -> &'static str {
        match self {
            SubOp::In => "IN",
            SubOp::NotIn => "NOT IN",
            SubOp::Eq => "=",
            SubOp::Lt => "<",
            SubOp::Gt => ">",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubCriterion {
    pub op: SubOp,
    pub query: Box<Query>,
}

/// A row of the field grid.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QField {
    /// The box the column is of; `None`: `column` is an expression.
    #[serde(default)]
    pub table: Option<u32>,
    /// A column (`*`: all of them), or an expression.
    pub column: String,
    #[serde(default)]
    pub alias: String,
    #[serde(default = "yes")]
    pub show: bool,
    #[serde(default)]
    pub sort: Sort,
    /// 1, 2...: which sort comes first (0: in the order of the grid).
    #[serde(default)]
    pub sort_order: u8,
    /// Row 1 of the criteria, then the OR rows.  Each is a condition on the column: `> 5`, `LIKE 'A%'`,
    /// `Null`, `5` (meaning `= 5`), `:name` (a parameter).
    #[serde(default)]
    pub criteria: Vec<String>,
    #[serde(default)]
    pub aggregate: Aggregate,
    /// Group by this column even though it is not shown.
    #[serde(default)]
    pub group_by: bool,
    /// A condition on the aggregate (`> 10`): `HAVING COUNT(x) > 10`.
    #[serde(default)]
    pub having: String,
    #[serde(default)]
    pub sub: Option<SubCriterion>,
}

fn yes() -> bool {
    true
}

impl QField {
    pub fn column(table: u32, column: &str) -> QField {
        QField {
            table: Some(table),
            column: column.to_string(),
            show: true,
            ..Default::default()
        }
    }

    pub fn expression(text: &str) -> QField {
        QField {
            table: None,
            column: text.to_string(),
            show: true,
            ..Default::default()
        }
    }

    /// Criteria row `row` (empty when there is none).
    pub fn criterion(&self, row: usize) -> &str {
        self.criteria.get(row).map_or("", |s| s.trim())
    }

    pub fn set_criterion(&mut self, row: usize, text: &str) {
        if self.criteria.len() <= row {
            self.criteria.resize(row + 1, String::new());
        }
        self.criteria[row] = text.to_string();
        while self.criteria.last().is_some_and(|c| c.trim().is_empty()) {
            self.criteria.pop();
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetOp {
    #[default]
    Union,
    UnionAll,
    Intersect,
    Except,
}

impl SetOp {
    pub fn sql(self) -> &'static str {
        match self {
            SetOp::Union => "UNION",
            SetOp::UnionAll => "UNION ALL",
            SetOp::Intersect => "INTERSECT",
            SetOp::Except => "EXCEPT",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Union {
    pub op: SetOp,
    pub query: Box<Query>,
}

/// A `WITH name AS (query)` of a query.  A box reading a table named like it reads the query.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CteDef {
    pub name: String,
    /// Names for the columns (`WITH name(a, b) AS ...`); empty: the query's own.
    #[serde(default)]
    pub columns: Vec<String>,
    pub query: Box<Query>,
}

/// `[NOT] EXISTS (subquery)` as a condition of the query.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExistsCriterion {
    #[serde(default)]
    pub negated: bool,
    pub query: Box<Query>,
}

/// A query being built.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Query {
    #[serde(skip)]
    pub dialect: Dialect,
    #[serde(default)]
    pub tables: Vec<QTable>,
    #[serde(default)]
    pub joins: Vec<Join>,
    #[serde(default)]
    pub fields: Vec<QField>,
    #[serde(default)]
    pub distinct: bool,
    #[serde(default)]
    pub limit: Option<u64>,
    #[serde(default)]
    pub offset: Option<u64>,
    /// Further queries combined with this one (`UNION`...). Sorting and paging belong
    /// to each branch, not to the combined result.
    #[serde(default)]
    pub unions: Vec<Union>,
    /// `WITH` queries, written before the SELECT.
    #[serde(default)]
    pub ctes: Vec<CteDef>,
    /// `WITH RECURSIVE`.
    #[serde(default)]
    pub recursive: bool,
    /// `EXISTS` conditions (of the first criteria row).
    #[serde(default)]
    pub exists: Vec<ExistsCriterion>,
    /// The connection is SQL Server (through ODBC): `TOP n` and `OFFSET ... FETCH NEXT` instead of
    /// `FETCH FIRST`.  Not saved: the connection says it.
    #[serde(skip)]
    pub sql_server: bool,
}

impl Default for Query {
    fn default() -> Self {
        Query::new(Dialect::Generic)
    }
}

impl Query {
    pub fn new(dialect: Dialect) -> Query {
        Query {
            dialect,
            tables: Vec::new(),
            joins: Vec::new(),
            fields: Vec::new(),
            distinct: false,
            limit: None,
            offset: None,
            unions: Vec::new(),
            ctes: Vec::new(),
            recursive: false,
            exists: Vec::new(),
            sql_server: false,
        }
    }

    pub fn table(&self, id: u32) -> Option<&QTable> {
        self.tables.iter().find(|t| t.id == id)
    }

    pub fn table_mut(&mut self, id: u32) -> Option<&mut QTable> {
        self.tables.iter_mut().find(|t| t.id == id)
    }

    fn next_id(&self) -> u32 {
        self.tables.iter().map(|t| t.id).max().map_or(1, |m| m + 1)
    }

    /// Adds a table box (an id for it); the fields are the caller's to add.
    pub fn add_table(&mut self, name: &str, x: i32, y: i32) -> u32 {
        let id = self.next_id();
        self.tables.push(QTable {
            id,
            source: Source::Table(name.to_string()),
            alias: String::new(),
            x,
            y,
            order: Vec::new(),
        });
        id
    }

    pub fn add_derived(&mut self, query: Query, alias: &str, x: i32, y: i32) -> u32 {
        let id = self.next_id();
        self.tables.push(QTable {
            id,
            source: Source::Query(Box::new(query)),
            alias: alias.to_string(),
            x,
            y,
            order: Vec::new(),
        });
        id
    }

    /// Moves column `from` of box `id` to where column `to` is, in the box's order (`columns`: the
    /// columns as the box shows them now, without `*`).  False when either is not among them.
    pub fn move_column(&mut self, id: u32, columns: &[String], from: &str, to: &str) -> bool {
        let Some(a) = columns.iter().position(|c| c.eq_ignore_ascii_case(from)) else {
            return false;
        };
        let Some(b) = columns.iter().position(|c| c.eq_ignore_ascii_case(to)) else {
            return false;
        };
        if a == b {
            return false;
        }
        let mut order = columns.to_vec();
        let c = order.remove(a);
        order.insert(b, c);
        match self.table_mut(id) {
            Some(t) => {
                t.order = order;
                true
            }
            None => false,
        }
    }

    /// Back to the tables' own column order (`only`: just these boxes).  True when anything changed.
    pub fn reset_column_order(&mut self, only: &[u32]) -> bool {
        let mut changed = false;
        for t in self
            .tables
            .iter_mut()
            .filter(|t| only.is_empty() || only.contains(&t.id))
        {
            changed |= !t.order.is_empty();
            t.order.clear();
        }
        changed
    }

    /// Joins that read column `port` of box `id`, as (join index, whether the box is the left side).
    pub fn joins_at(&self, id: u32, port: &str) -> Vec<(usize, bool)> {
        let mut out = Vec::new();
        for (k, j) in self.joins.iter().enumerate() {
            if j.left == id && j.pairs.iter().any(|p| p.0.eq_ignore_ascii_case(port)) {
                out.push((k, true));
            }
            if j.right == id && j.pairs.iter().any(|p| p.1.eq_ignore_ascii_case(port)) {
                out.push((k, false));
            }
        }
        out
    }

    /// Re-attaches the end of join `k` that reads column `port` of box `id` to column `to_port` of
    /// box `to_id`.  False when the join has no such end or the result would repeat a join.
    pub fn reattach_join(
        &mut self,
        k: usize,
        id: u32,
        port: &str,
        to_id: u32,
        to_port: &str,
    ) -> bool {
        let Some(j) = self.joins.get(k).cloned() else {
            return false;
        };
        let mut n = j.clone();
        if j.left == id && j.pairs.iter().any(|p| p.0.eq_ignore_ascii_case(port)) {
            n.left = to_id;
            for p in n
                .pairs
                .iter_mut()
                .filter(|p| p.0.eq_ignore_ascii_case(port))
            {
                p.0 = to_port.to_string();
            }
        } else if j.right == id && j.pairs.iter().any(|p| p.1.eq_ignore_ascii_case(port)) {
            n.right = to_id;
            for p in n
                .pairs
                .iter_mut()
                .filter(|p| p.1.eq_ignore_ascii_case(port))
            {
                p.1 = to_port.to_string();
            }
        } else {
            return false;
        }
        if n.left == n.right && n.pairs.iter().any(|(a, b)| a == b) {
            return false;
        }
        self.joins.remove(k);
        if self.add_join(n) {
            true
        } else {
            self.joins.insert(k, j);
            false
        }
    }

    /// Removes a box with its joins and fields.
    pub fn remove_table(&mut self, id: u32) {
        self.tables.retain(|t| t.id != id);
        self.joins.retain(|j| j.left != id && j.right != id);
        self.fields.retain(|f| f.table != Some(id));
    }

    /// Adds `join` unless the same columns of the same boxes are joined already.
    pub fn add_join(&mut self, join: Join) -> bool {
        let same =
            |a: &Join, b: &Join| a.left == b.left && a.right == b.right && a.pairs == b.pairs;
        let flipped = |a: &Join, b: &Join| {
            a.left == b.right
                && a.right == b.left
                && a.pairs
                    .iter()
                    .map(|(x, y)| (y.clone(), x.clone()))
                    .collect::<Vec<_>>()
                    == b.pairs
        };
        if join.left == join.right && join.pairs.iter().any(|(a, b)| a == b) {
            return false;
        }
        if self
            .joins
            .iter()
            .any(|j| same(j, &join) || flipped(j, &join))
        {
            return false;
        }
        self.joins.push(join);
        true
    }

    /// Whether any field aggregates or groups: the query is a totals query.
    pub fn has_totals(&self) -> bool {
        self.fields
            .iter()
            .any(|f| f.aggregate != Aggregate::None || f.group_by)
    }

    /// The name `id`'s columns are written with: its alias, else its own name; a second box of one
    /// table (or a derived one) gets a name made up (`orders_2`, `q3`).
    pub fn alias_of(&self, id: u32) -> String {
        let Some(t) = self.table(id) else {
            return String::new();
        };
        if !t.alias.trim().is_empty() {
            return t.alias.trim().to_string();
        }
        match &t.source {
            Source::Query(_) => format!("q{id}"),
            Source::Table(name) => {
                let bare = bare_name(name);
                let same: Vec<u32> = self.tables.iter().filter(|o| matches!(&o.source, Source::Table(n) if bare_name(n).eq_ignore_ascii_case(&bare))).map(|o| o.id).collect();
                match same.iter().position(|i| *i == id) {
                    Some(0) | None => bare,
                    Some(n) => format!("{bare}_{}", n + 1),
                }
            }
        }
    }

    /// Whether `id`'s name has to be written in `FROM` (an alias, or a name made up).
    fn needs_alias(&self, id: u32) -> bool {
        let Some(t) = self.table(id) else {
            return false;
        };
        match &t.source {
            Source::Query(_) => true,
            Source::Table(name) => {
                self.alias_of(id) != bare_name(name) || !t.alias.trim().is_empty()
            }
        }
    }

    /// The expression of `f`: `alias.column`, or the text of an expression field.
    pub fn expression_of(&self, f: &QField) -> String {
        let d = self.dialect;
        match f.table {
            Some(id) if self.table(id).is_some() => {
                let a = d.quote_ident(&self.alias_of(id), false);
                if f.column == "*" {
                    format!("{a}.*")
                } else {
                    format!("{a}.{}", d.quote_ident(&f.column, false))
                }
            }
            _ => f.column.trim().to_string(),
        }
    }

    fn select_item(&self, f: &QField) -> String {
        let e = f.aggregate.apply(&self.expression_of(f));
        if f.alias.trim().is_empty() {
            e
        } else {
            format!("{e} AS {}", self.dialect.quote_ident(f.alias.trim(), false))
        }
    }

    /// The SQL.
    pub fn to_sql(&self) -> String {
        self.sql_with_warnings().0
    }

    /// The SQL and what the dialect (or the query) cannot do as drawn.
    pub fn sql_with_warnings(&self) -> (String, Vec<String>) {
        let mut warnings = Vec::new();
        let sql = self.write(&mut warnings, 0);
        (sql, warnings)
    }

    fn write(&self, warn: &mut Vec<String>, depth: usize) -> String {
        let pad = "    ".repeat(depth);
        let d = self.dialect;
        let mut out = String::new();
        // WITH
        if !self.ctes.is_empty() {
            let parts: Vec<String> = self
                .ctes
                .iter()
                .map(|c| {
                    let mut inner = (*c.query).clone();
                    inner.dialect = d;
                    inner.sql_server = self.sql_server;
                    let cols = if c.columns.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "({})",
                            c.columns
                                .iter()
                                .map(|n| d.quote_ident(n, false))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    };
                    format!(
                        "{}{cols} AS (\n{}\n{pad})",
                        d.quote_ident(&c.name, false),
                        inner.write(warn, depth + 1)
                    )
                })
                .collect();
            out.push_str(&format!(
                "{pad}WITH {}{}\n",
                if self.recursive { "RECURSIVE " } else { "" },
                parts.join(&format!(",\n{pad}"))
            ));
        }
        if self.unions.is_empty() {
            out.push_str(&self.write_select(warn, depth));
        } else {
            let mut first = self.clone();
            first.ctes.clear();
            first.unions.clear();
            out.push_str(&first.write_set_branch(warn, depth));
            for u in &self.unions {
                let mut other = (*u.query).clone();
                other.dialect = d;
                other.sql_server = self.sql_server;
                out.push_str(&format!(
                    "\n{pad}{}\n{}",
                    u.op.sql(),
                    other.write_set_branch(warn, depth)
                ));
            }
        }
        out
    }

    fn write_set_branch(&self, warn: &mut Vec<String>, depth: usize) -> String {
        let sorted = self.fields.iter().any(|f| f.sort != Sort::None);
        if !sorted
            && self.limit.is_none()
            && self.offset.is_none()
            && self.unions.is_empty()
            && self.ctes.is_empty()
        {
            return self.write(warn, depth);
        }
        let mut branch = self.clone();
        // SQL Server permits ORDER BY in a branch only with TOP or OFFSET.
        if branch.sql_server && sorted && branch.limit.is_none() && branch.offset.is_none() {
            branch.offset = Some(0);
        }
        let pad = "    ".repeat(depth);
        let inner = branch.write(warn, depth + 1);
        if self.dialect == Dialect::Sqlite || self.sql_server {
            // SQLite requires SELECT operands; parenthesized SELECT operands are invalid.
            format!("{pad}SELECT * FROM (\n{inner}\n{pad}) AS ff_branch")
        } else {
            format!("{pad}(\n{inner}\n{pad})")
        }
    }

    fn write_select(&self, warn: &mut Vec<String>, depth: usize) -> String {
        let pad = "    ".repeat(depth);
        let ind = format!("{pad}    ");
        let d = self.dialect;
        let mut out = String::new();
        // SELECT
        let shown: Vec<&QField> = self.fields.iter().filter(|f| f.show).collect();
        let top = if self.sql_server && self.offset.is_none() {
            self.limit.map(|n| format!(" TOP {n}"))
        } else {
            None
        };
        out.push_str(&format!(
            "{pad}SELECT{}{}",
            if self.distinct { " DISTINCT" } else { "" },
            top.unwrap_or_default()
        ));
        if shown.is_empty() {
            out.push_str(" *");
        } else {
            out.push('\n');
            let items: Vec<String> = shown
                .iter()
                .map(|f| format!("{ind}{}", self.select_item(f)))
                .collect();
            out.push_str(&items.join(",\n"));
        }
        // FROM and JOIN
        if self.tables.is_empty() {
            warn.push("The query reads no table yet.".into());
        } else {
            out.push_str(&format!(
                "\n{pad}FROM {}",
                self.sql_from_item(self.tables[0].id, warn, depth)
            ));
            let mut placed = vec![self.tables[0].id];
            for t in self.tables.iter().skip(1) {
                let links: Vec<&Join> = self
                    .joins
                    .iter()
                    .filter(|j| {
                        (j.left == t.id && placed.contains(&j.right))
                            || (j.right == t.id && placed.contains(&j.left))
                    })
                    .collect();
                if links.is_empty() {
                    warn.push(format!("{} is not joined to the other tables: every row is combined with every row.", self.alias_of(t.id)));
                    out.push_str(&format!(
                        "\n{ind}CROSS JOIN {}",
                        self.sql_from_item(t.id, warn, depth)
                    ));
                } else {
                    // The first join sets the kind; the others add conditions.
                    let first = links[0];
                    let kind = if first.right == t.id {
                        first.kind
                    } else {
                        first.kind.flipped()
                    };
                    if !supports_join(d, kind) {
                        warn.push(format!("{} does not support {}.", d.name(), kind.keyword()));
                    }
                    let mut conds = Vec::new();
                    for j in &links {
                        for (l, r) in &j.pairs {
                            let le = self.col_ref(j.left, l);
                            let re = self.col_ref(j.right, r);
                            conds.push(format!("{le} {} {re}", j.op));
                        }
                    }
                    out.push_str(&format!(
                        "\n{ind}{} {} ON {}",
                        kind.keyword(),
                        self.sql_from_item(t.id, warn, depth),
                        conds.join(" AND ")
                    ));
                }
                placed.push(t.id);
            }
        }
        // WHERE
        if let Some(w) = self.where_clause(warn, depth) {
            out.push_str(&format!("\n{pad}WHERE {w}"));
        }
        // GROUP BY
        if self.has_totals() {
            let groups: Vec<String> = self
                .fields
                .iter()
                .filter(|f| f.aggregate == Aggregate::None && (f.show || f.group_by))
                .map(|f| self.expression_of(f))
                .collect();
            if !groups.is_empty() {
                out.push_str(&format!("\n{pad}GROUP BY {}", groups.join(", ")));
            }
        }
        // HAVING
        let having: Vec<String> = self
            .fields
            .iter()
            .filter(|f| !f.having.trim().is_empty())
            .map(|f| condition(&f.aggregate.apply(&self.expression_of(f)), &f.having))
            .collect();
        if !having.is_empty() {
            out.push_str(&format!("\n{pad}HAVING {}", having.join(" AND ")));
        }
        // ORDER BY
        let mut sorted: Vec<(usize, &QField)> = self
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| f.sort != Sort::None)
            .collect();
        sorted.sort_by_key(|(i, f)| {
            (
                if f.sort_order == 0 {
                    u8::MAX
                } else {
                    f.sort_order
                },
                *i,
            )
        });
        if !sorted.is_empty() {
            let items: Vec<String> = sorted
                .iter()
                .map(|(_, f)| {
                    format!(
                        "{}{}",
                        f.aggregate.apply(&self.expression_of(f)),
                        if f.sort == Sort::Desc { " DESC" } else { "" }
                    )
                })
                .collect();
            out.push_str(&format!("\n{pad}ORDER BY {}", items.join(", ")));
        }
        // LIMIT
        if self.sql_server {
            // TOP (above) covers a limit alone; an offset needs OFFSET ... FETCH NEXT, which needs an ORDER BY.
            if let Some(o) = self.offset {
                if sorted.is_empty() {
                    warn.push("SQL Server needs an ORDER BY for OFFSET: sort on a field.".into());
                }
                match self.limit {
                    Some(n) => {
                        out.push_str(&format!("\n{pad}OFFSET {o} ROWS FETCH NEXT {n} ROWS ONLY"))
                    }
                    None => out.push_str(&format!("\n{pad}OFFSET {o} ROWS")),
                }
            }
        } else {
            match (self.limit, self.offset) {
                (None, None) => {}
                (Some(n), None) => out.push_str(&format!(
                    "\n{pad}{}",
                    if d == Dialect::Generic {
                        format!("FETCH FIRST {n} ROWS ONLY")
                    } else {
                        format!("LIMIT {n}")
                    }
                )),
                (Some(n), Some(o)) => out.push_str(&format!(
                    "\n{pad}{}",
                    if d == Dialect::Generic {
                        format!("OFFSET {o} ROWS FETCH FIRST {n} ROWS ONLY")
                    } else {
                        format!("LIMIT {n} OFFSET {o}")
                    }
                )),
                (None, Some(o)) => out.push_str(&format!(
                    "\n{pad}{}",
                    match d {
                        Dialect::Generic => format!("OFFSET {o} ROWS"),
                        Dialect::Sqlite => format!("LIMIT -1 OFFSET {o}"),
                        Dialect::MySql => format!("LIMIT 18446744073709551615 OFFSET {o}"),
                        _ => format!("OFFSET {o}"),
                    }
                )),
            }
        }
        out
    }

    /// `alias.column` of box `id`.
    fn col_ref(&self, id: u32, column: &str) -> String {
        let d = self.dialect;
        format!(
            "{}.{}",
            d.quote_ident(&self.alias_of(id), false),
            d.quote_ident(column, false)
        )
    }

    fn sql_from_item(&self, id: u32, warn: &mut Vec<String>, depth: usize) -> String {
        let d = self.dialect;
        let Some(t) = self.table(id) else {
            return String::new();
        };
        match &t.source {
            Source::Table(name) => {
                let path = name
                    .split('.')
                    .map(|p| d.quote_ident(p, false))
                    .collect::<Vec<_>>()
                    .join(".");
                if self.needs_alias(id) {
                    format!("{path} AS {}", d.quote_ident(&self.alias_of(id), false))
                } else {
                    path
                }
            }
            Source::Query(q) => {
                let mut q = (**q).clone();
                q.dialect = d;
                q.sql_server = self.sql_server;
                let inner = q.write(warn, depth + 2);
                format!(
                    "(\n{inner}\n{}    ) AS {}",
                    "    ".repeat(depth + 1),
                    d.quote_ident(&self.alias_of(id), false)
                )
            }
        }
    }

    fn where_clause(&self, warn: &mut Vec<String>, depth: usize) -> Option<String> {
        let rows = self
            .fields
            .iter()
            .map(|f| f.criteria.len())
            .max()
            .unwrap_or(0)
            .max(usize::from(
                self.fields.iter().any(|f| f.sub.is_some()) || !self.exists.is_empty(),
            ));
        let mut groups: Vec<String> = Vec::new();
        for r in 0..rows {
            let mut terms: Vec<String> = Vec::new();
            for f in &self.fields {
                let expr = self.expression_of(f);
                let c = f.criterion(r);
                if !c.is_empty() {
                    terms.push(condition(&expr, c));
                }
                // A subquery condition is of the first row.
                if r == 0
                    && let Some(s) = &f.sub
                {
                    let mut q = (*s.query).clone();
                    q.dialect = self.dialect;
                    q.sql_server = self.sql_server;
                    let inner = q.write(warn, depth + 2);
                    terms.push(format!(
                        "{expr} {} (\n{inner}\n{}    )",
                        s.op.sql(),
                        "    ".repeat(depth + 1)
                    ));
                }
            }
            // EXISTS conditions are of the first row.
            if r == 0 {
                for e in &self.exists {
                    let mut q = (*e.query).clone();
                    q.dialect = self.dialect;
                    q.sql_server = self.sql_server;
                    let inner = q.write(warn, depth + 2);
                    terms.push(format!(
                        "{}EXISTS (\n{inner}\n{}    )",
                        if e.negated { "NOT " } else { "" },
                        "    ".repeat(depth + 1)
                    ));
                }
            }
            if !terms.is_empty() {
                groups.push(terms.join(" AND "));
            }
        }
        match groups.len() {
            0 => None,
            1 => Some(groups.remove(0)),
            _ => Some(
                groups
                    .iter()
                    .map(|g| {
                        if g.contains(" AND ") {
                            format!("({g})")
                        } else {
                            g.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" OR "),
            ),
        }
    }

    /// The `:name` parameters the query uses, in order, once each.
    pub fn parameters(&self) -> Vec<String> {
        parameters_in(&self.to_sql())
    }
}

/// The `:name` parameters of `sql` (outside strings and quoted names; `::` casts are not
/// parameters), in order, once each.
pub fn parameters_in(sql: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let b = sql.as_bytes();
    let mut i = 0;
    let mut quote = 0u8;
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else if c == b'\'' || c == b'"' || c == b'`' {
            quote = c;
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
            let name = sql[start..e].to_string();
            if !out.contains(&name) {
                out.push(name);
            }
            i = e;
            continue;
        }
        i += 1;
    }
    out
}

/// The last part of `schema.name`.
pub fn bare_name(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_string()
}

/// `expr` with the criterion `text`: `> 5` is `expr > 5`; `Null` is `expr IS NULL`; a value alone
/// (`5`, `'abc'`, `:name`, a word) is `expr = value`.
pub fn condition(expr: &str, text: &str) -> String {
    let t = text.trim();
    let upper = t.to_ascii_uppercase();
    if upper == "NULL" {
        return format!("{expr} IS NULL");
    }
    if upper == "NOT NULL" {
        return format!("{expr} IS NOT NULL");
    }
    let starts_operator = t.starts_with(['=', '<', '>', '!']);
    let keyword = [
        "LIKE ", "NOT ", "IN ", "IN(", "BETWEEN ", "IS ", "ILIKE ", "GLOB ", "REGEXP ", "SIMILAR ",
    ]
    .iter()
    .any(|k| upper.starts_with(k));
    if starts_operator || keyword {
        return format!("{expr} {t}");
    }
    let number = t.parse::<f64>().is_ok();
    let quoted = (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
        || (t.starts_with('"') && t.ends_with('"') && t.len() >= 2);
    let param = (t.starts_with(':')
        && t.len() > 1
        && t[1..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_'))
        || t == "?";
    let literal = matches!(
        upper.as_str(),
        "TRUE" | "FALSE" | "CURRENT_DATE" | "CURRENT_TIMESTAMP" | "CURRENT_TIME"
    );
    let call = t.ends_with(')') && t.contains('(');
    if number || quoted || param || literal || call {
        format!("{expr} = {t}")
    } else {
        format!("{expr} = '{}'", t.replace('\'', "''"))
    }
}

// ---- joins from the schema ------------------------------------------------------------------

/// A join the schema (or the names) suggests.
#[derive(Clone, Debug, PartialEq)]
pub struct SuggestedJoin {
    pub join: Join,
    /// From a declared foreign key (else from the names: `customer_id` and `customers.id`).
    pub declared: bool,
}

/// The joins between the new box `new_id` (a table named `new_name`) and the boxes already on the
/// canvas, from foreign keys in either direction; where the schema has none between a pair, a
/// column named like the other table's key (`customer_id` for `customers`) suggests one.
pub fn suggest_joins(schema: &Schema, query: &Query, new_id: u32) -> Vec<SuggestedJoin> {
    let Some(new_name) = query.table(new_id).and_then(|t| {
        if let Source::Table(n) = &t.source {
            Some(n.clone())
        } else {
            None
        }
    }) else {
        return Vec::new();
    };
    let Some(new_t) = schema.table(&new_name) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for other in query.tables.iter().filter(|t| t.id != new_id) {
        let Source::Table(oname) = &other.source else {
            continue;
        };
        let Some(other_t) = schema.table(oname) else {
            continue;
        };
        let mut found = false;
        // New table refers to the other.
        for fk in &new_t.foreign_keys {
            if same_table(other_t, &fk.ref_schema, &fk.ref_table) {
                let refs = if fk.ref_columns.is_empty() {
                    other_t.primary_key.clone()
                } else {
                    fk.ref_columns.clone()
                };
                if refs.len() == fk.columns.len() && !refs.is_empty() {
                    out.push(SuggestedJoin {
                        join: Join {
                            left: new_id,
                            right: other.id,
                            pairs: fk.columns.iter().cloned().zip(refs).collect(),
                            kind: JoinKind::Inner,
                            op: "=".into(),
                        },
                        declared: true,
                    });
                    found = true;
                }
            }
        }
        // The other refers to the new table.
        for fk in &other_t.foreign_keys {
            if same_table(new_t, &fk.ref_schema, &fk.ref_table) {
                let refs = if fk.ref_columns.is_empty() {
                    new_t.primary_key.clone()
                } else {
                    fk.ref_columns.clone()
                };
                if refs.len() == fk.columns.len() && !refs.is_empty() {
                    out.push(SuggestedJoin {
                        join: Join {
                            left: other.id,
                            right: new_id,
                            pairs: fk.columns.iter().cloned().zip(refs).collect(),
                            kind: JoinKind::Inner,
                            op: "=".into(),
                        },
                        declared: true,
                    });
                    found = true;
                }
            }
        }
        if found {
            continue;
        }
        if let Some(j) = guess_by_names(new_id, new_t, other.id, other_t)
            .or_else(|| guess_by_names(other.id, other_t, new_id, new_t))
        {
            out.push(SuggestedJoin {
                join: j,
                declared: false,
            });
        }
    }
    out
}

fn same_table(t: &TableInfo, schema: &str, name: &str) -> bool {
    t.name.eq_ignore_ascii_case(name)
        && (schema.is_empty() || t.schema.is_empty() || t.schema.eq_ignore_ascii_case(schema))
}

/// `detail.x_id` with `master` named `x`, `xs` or `xes` and a key `id` (or its single-column key).
fn guess_by_names(
    detail_id: u32,
    detail: &TableInfo,
    master_id: u32,
    master: &TableInfo,
) -> Option<Join> {
    let key = if master.primary_key.len() == 1 {
        master.primary_key[0].clone()
    } else {
        master
            .columns
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case("id"))?
            .name
            .clone()
    };
    let m = master.name.to_ascii_lowercase();
    let stems = [
        m.clone(),
        m.trim_end_matches("es").to_string(),
        m.trim_end_matches('s').to_string(),
    ];
    for c in &detail.columns {
        let n = c.name.to_ascii_lowercase();
        let Some(stem) = n
            .strip_suffix("_id")
            .or_else(|| n.strip_suffix("id").filter(|s| !s.is_empty()))
        else {
            continue;
        };
        let stem = stem.trim_end_matches('_');
        if !stem.is_empty()
            && stems.iter().any(|s| s == stem)
            && !(detail.name == master.name && c.name.eq_ignore_ascii_case(&key))
        {
            return Some(Join {
                left: detail_id,
                right: master_id,
                pairs: vec![(c.name.clone(), key)],
                kind: JoinKind::Inner,
                op: "=".into(),
            });
        }
    }
    None
}

// ---- saving ---------------------------------------------------------------------------------

/// A query on disk: the name of the connection definition it runs on (never a path or a password),
/// and the query.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QueryFile {
    #[serde(default)]
    pub connection: String,
    pub query: Query,
    /// The parameters (`:name`) the query was declared with, and the values it is tried with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<ParamDecl>,
}

/// A declared parameter of a saved query.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParamDecl {
    pub name: String,
    /// `Text`, `Integer`, `Decimal`, `Date`, `Boolean`; empty: by what the value looks like.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub value: String,
}

impl QueryFile {
    pub fn to_toml(&self) -> Result<String, String> {
        toml_edit::ser::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn from_toml(text: &str, dialect: Dialect) -> Result<QueryFile, String> {
        let mut f: QueryFile = toml_edit::de::from_str(text).map_err(|e| e.to_string())?;
        f.set_dialect(dialect);
        Ok(f)
    }

    /// The dialect is the connection's, not the file's.
    pub fn set_dialect(&mut self, dialect: Dialect) {
        fn all(q: &mut Query, d: Dialect) {
            q.dialect = d;
            for t in &mut q.tables {
                if let Source::Query(s) = &mut t.source {
                    all(s, d);
                }
            }
            for f in &mut q.fields {
                if let Some(s) = &mut f.sub {
                    all(&mut s.query, d);
                }
            }
            for u in &mut q.unions {
                all(&mut u.query, d);
            }
            for c in &mut q.ctes {
                all(&mut c.query, d);
            }
            for e in &mut q.exists {
                all(&mut e.query, d);
            }
        }
        all(&mut self.query, dialect);
    }
}

// ---- reading SQL back -------------------------------------------------------------------------

use super::ast::{self, Expr, SelectItem, SetExpr, Statement, TableRef};
use super::parser;

type Res<T> = Result<T, String>;

/// Reads the SQL of a SELECT back into a query, with the parser of [`super::parser`].  Everything
/// the designer can draw is read (tables, views, derived tables, `WITH` queries, joins, a select
/// list of columns, aggregates and expressions, WHERE as OR groups of column conditions, `IN`/`EXISTS`
/// subqueries, GROUP BY, HAVING on aggregates, ORDER BY, LIMIT/OFFSET, UNION...); anything else is
/// an error saying what was too much.  `schema` resolves unqualified columns and the spelling of
/// table names.
pub fn parse_sql(sql: &str, schema: Option<&Schema>, dialect: Dialect) -> Result<Query, String> {
    let script = parser::parse_script(sql, dialect);
    let mut statements = script
        .statements
        .into_iter()
        .filter(|s| !matches!(s.stmt, Statement::Empty));
    let Some(first) = statements.next() else {
        return Err("there is no SQL to read".into());
    };
    if statements.next().is_some() {
        return Err("more than one statement is beyond the designer".into());
    }
    if let Some(e) = first.errors.first() {
        return Err(e.message.clone());
    }
    let Statement::Query(q) = first.stmt else {
        return Err("only SELECT statements open in the designer".into());
    };
    let reader = Reader {
        sql,
        schema,
        dialect,
        ctes: std::cell::RefCell::new(Vec::new()),
    };
    reader.query(&q)
}

/// Why the designer cannot stand for some SQL exactly, and where the trouble is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    /// Byte offset of the first syntax error, when there is one.
    pub offset: Option<usize>,
}

/// What reading imperfect SQL gave: the drawable part (if any) and what was lost.  A `problem`
/// means the query is only an approximation: the SQL text must stay as written.
#[derive(Clone, Debug)]
pub struct Tolerant {
    pub query: Option<Query>,
    pub problem: Option<Problem>,
}

/// [`parse_sql`] for SQL that may be broken, cut off or beyond the designer (window functions,
/// vendor syntax, several statements): it never fails.  Without a `problem` the query is exact;
/// with one, `query` is what could be drawn (the first statement, read through its syntax errors).
pub fn parse_sql_tolerant(sql: &str, schema: Option<&Schema>, dialect: Dialect) -> Tolerant {
    let script = parser::parse_script(sql, dialect);
    let mut statements = script
        .statements
        .into_iter()
        .filter(|s| !matches!(s.stmt, Statement::Empty));
    let Some(first) = statements.next() else {
        return Tolerant {
            query: None,
            problem: Some(Problem {
                message: "there is no SQL to read".into(),
                offset: None,
            }),
        };
    };
    let more = statements.next().is_some();
    let offset = first.errors.first().map(|e| e.span.start);
    let mut message = first.errors.first().map(|e| e.message.clone());
    let query = match first.stmt {
        Statement::Query(q) => {
            let reader = Reader {
                sql,
                schema,
                dialect,
                ctes: std::cell::RefCell::new(Vec::new()),
            };
            match reader.query(&q) {
                Ok(q) => Some(q),
                Err(e) => {
                    message.get_or_insert(e);
                    None
                }
            }
        }
        _ => {
            message.get_or_insert_with(|| "only SELECT statements open in the designer".into());
            None
        }
    };
    if more {
        message.get_or_insert_with(|| {
            "more than one statement is beyond the designer (the first is drawn)".into()
        });
    }
    Tolerant {
        query,
        problem: message.map(|message| Problem { message, offset }),
    }
}

/// The common prefix and suffix lengths of two texts (on character borders, not overlapping).
fn common_ends(old: &str, new: &str) -> (usize, usize) {
    let (ob, nb) = (old.as_bytes(), new.as_bytes());
    let mut p = ob.iter().zip(nb).take_while(|(a, b)| a == b).count();
    while p > 0 && !(old.is_char_boundary(p) && new.is_char_boundary(p)) {
        p -= 1;
    }
    let max_s = ob.len().min(nb.len()) - p;
    let mut sfx = ob
        .iter()
        .rev()
        .zip(nb.iter().rev())
        .take(max_s)
        .take_while(|(a, b)| a == b)
        .count();
    while sfx > 0 && !(old.is_char_boundary(ob.len() - sfx) && new.is_char_boundary(nb.len() - sfx))
    {
        sfx -= 1;
    }
    (p, sfx)
}

/// Where the range `start..end` of `old` is in `new` after an edit (found as the common prefix
/// and suffix of the two texts): edits before it move it, edits after it leave it, edits inside
/// it (or across its borders) stretch or shrink it.
pub fn track_range(old: &str, new: &str, start: usize, end: usize) -> (usize, usize) {
    let (p, sfx) = common_ends(old, new);
    let (old_hi, new_hi) = (old.len() - sfx, new.len() - sfx);
    let delta = new_hi as isize - old_hi as isize;
    let map = |x: usize, after: bool| -> usize {
        if x <= p {
            x
        } else if x >= old_hi {
            x.saturating_add_signed(delta)
        } else if after {
            new_hi
        } else {
            p
        }
    };
    let (a, b) = (map(start, false), map(end, true));
    (a.min(new.len()), b.max(a).min(new.len()))
}

/// The smallest replacement that turns `old` into `new`: (start, end) in `old` and the text between.
pub fn minimal_replacement<'n>(old: &str, new: &'n str) -> (usize, usize, &'n str) {
    let (p, sfx) = common_ends(old, new);
    (p, old.len() - sfx, &new[p..new.len() - sfx])
}

struct Reader<'a> {
    sql: &'a str,
    schema: Option<&'a Schema>,
    dialect: Dialect,
    /// The names of the `WITH` queries in reach.
    ctes: std::cell::RefCell<Vec<String>>,
}

fn strip(mut e: &Expr) -> &Expr {
    while let Expr::Nested(inner, _) = e {
        e = inner;
    }
    e
}

/// `e` split at the top-level `word` operators (`AND`/`OR`), brackets kept whole.
fn split_top<'e>(e: &'e Expr, word: &str, out: &mut Vec<&'e Expr>) {
    match e {
        Expr::Binary {
            left, op, right, ..
        } if op.eq_ignore_ascii_case(word) => {
            split_top(left, word, out);
            split_top(right, word, out);
        }
        other => out.push(other),
    }
}

/// The expression a condition is about: the left side of a comparison, `IS NULL`, `BETWEEN`, `IN`.
fn subject(e: &Expr) -> Option<&Expr> {
    match e {
        Expr::Binary { left, .. } => Some(left),
        Expr::IsNull { expr, .. }
        | Expr::Between { expr, .. }
        | Expr::InList { expr, .. }
        | Expr::InSubquery { expr, .. } => Some(expr),
        _ => None,
    }
}

impl Reader<'_> {
    fn text(&self, e: &Expr) -> String {
        e.span().text(self.sql).trim().to_string()
    }

    fn between(&self, from: usize, to: usize) -> String {
        self.sql.get(from..to).unwrap_or("").trim().to_string()
    }

    fn query(&self, q: &ast::Query) -> Res<Query> {
        let mut out = Query::new(self.dialect);
        let before = self.ctes.borrow().len();
        if let Some(w) = &q.with {
            out.recursive = w.recursive;
            for c in &w.ctes {
                // A recursive query names itself.
                self.ctes.borrow_mut().push(c.name.name.clone());
                let inner = self.query(&c.query)?;
                out.ctes.push(CteDef {
                    name: c.name.name.clone(),
                    columns: c.columns.iter().map(|i| i.name.clone()).collect(),
                    query: Box::new(inner),
                });
            }
        }
        let mut leaves: Vec<(Option<(SetOp, bool)>, &ast::Select)> = Vec::new();
        self.flatten(&q.body, None, &mut leaves)?;
        if leaves.len() > 1 && (!q.order_by.is_empty() || q.limit.is_some() || q.offset.is_some()) {
            return Err("ORDER BY or LIMIT after a set operation is beyond the designer".into());
        }
        let (_, first) = leaves[0];
        self.select(first, &mut out)?;
        self.tail(q, &mut out)?;
        for (op, sel) in leaves.into_iter().skip(1) {
            let (op, all) = op.expect("a later part has an operator");
            let kind = match (op, all) {
                (SetOp::Union, false) => SetOp::Union,
                (SetOp::Union, true) => SetOp::UnionAll,
                (SetOp::Intersect, false) => SetOp::Intersect,
                (SetOp::Except, false) => SetOp::Except,
                _ => return Err("INTERSECT ALL and EXCEPT ALL are beyond the designer".into()),
            };
            let mut other = Query::new(self.dialect);
            self.select(sel, &mut other)?;
            out.unions.push(Union {
                op: kind,
                query: Box::new(other),
            });
        }
        self.ctes.borrow_mut().truncate(before);
        layout(&mut out);
        Ok(out)
    }

    /// The SELECTs of a set expression in order, each with the operator that joins it to the ones before.
    fn flatten<'s>(
        &self,
        e: &'s SetExpr,
        op: Option<(SetOp, bool)>,
        out: &mut Vec<(Option<(SetOp, bool)>, &'s ast::Select)>,
    ) -> Res<()> {
        match e {
            SetExpr::Select(s) => {
                out.push((op, s));
                Ok(())
            }
            SetExpr::SetOp {
                op: o,
                all,
                left,
                right,
            } => {
                self.flatten(left, op, out)?;
                let mapped = match o {
                    ast::SetOp::Union => SetOp::Union,
                    ast::SetOp::Intersect => SetOp::Intersect,
                    ast::SetOp::Except => SetOp::Except,
                };
                match &**right {
                    SetExpr::Select(s) => {
                        out.push((Some((mapped, *all)), s));
                        Ok(())
                    }
                    _ => Err("a bracketed part of a set operation is beyond the designer".into()),
                }
            }
            SetExpr::Nested(q) => {
                if out.is_empty()
                    && q.with.is_none()
                    && q.order_by.is_empty()
                    && q.limit.is_none()
                    && q.offset.is_none()
                {
                    self.flatten(&q.body, op, out)
                } else {
                    Err("a bracketed query is beyond the designer".into())
                }
            }
            SetExpr::Values(..) => Err("VALUES is beyond the designer".into()),
        }
    }

    fn select(&self, s: &ast::Select, q: &mut Query) -> Res<()> {
        if s.qualify.is_some() {
            return Err("QUALIFY is beyond the designer".into());
        }
        if s.from.is_empty() {
            return Err("the query has no FROM: a table is needed".into());
        }
        q.distinct = s.distinct;
        for tr in &s.from {
            self.table_ref(tr, q)?;
        }
        if s.items.is_empty() {
            return Err("the query selects nothing".into());
        }
        let only_star = s.items.len() == 1 && matches!(s.items[0], SelectItem::Wildcard(_));
        for item in &s.items {
            match item {
                SelectItem::Wildcard(_) => {
                    if !only_star {
                        q.fields.push(QField::expression("*"));
                    }
                }
                SelectItem::QualifiedWildcard(name, _) => match self.table_named(q, &name.text()) {
                    Some(id) => q.fields.push(QField::column(id, "*")),
                    None => return Err(format!("`{}` is not a table of the query", name.text())),
                },
                SelectItem::Expr { expr, alias, .. } => {
                    self.item(q, expr, alias.as_ref().map_or("", |a| a.name.as_str()))?
                }
            }
        }
        if let Some(w) = &s.where_ {
            self.criteria(q, w)?;
        }
        for g in &s.group_by {
            let idx = self.field_for(q, g);
            if !q.fields[idx].show {
                q.fields[idx].group_by = true;
            }
        }
        if let Some(h) = &s.having {
            self.having(q, h)?;
        }
        Ok(())
    }

    /// ORDER BY, LIMIT and OFFSET of the query.
    fn tail(&self, outer: &ast::Query, q: &mut Query) -> Res<()> {
        for (i, item) in outer.order_by.iter().enumerate() {
            if item
                .span
                .text(self.sql)
                .to_ascii_uppercase()
                .contains("NULLS")
            {
                return Err("NULLS FIRST/LAST is beyond the designer".into());
            }
            let idx = self.field_for(q, &item.expr);
            q.fields[idx].sort = if item.desc { Sort::Desc } else { Sort::Asc };
            q.fields[idx].sort_order = (i + 1).min(255) as u8;
        }
        q.limit = self.count(outer.limit.as_ref(), "LIMIT")?;
        q.offset = self.count(outer.offset.as_ref(), "OFFSET")?;
        Ok(())
    }

    fn count(&self, e: Option<&Expr>, what: &str) -> Res<Option<u64>> {
        match e.map(strip) {
            None => Ok(None),
            Some(Expr::Literal(ast::Literal::Number(n), _)) => n
                .parse::<u64>()
                .map(Some)
                .map_err(|_| format!("a {what} that is not a whole number")),
            // SQLite's `LIMIT -1`: no limit.
            Some(Expr::Unary { op, expr, .. })
                if op == "-" && matches!(**expr, Expr::Literal(ast::Literal::Number(_), _)) =>
            {
                Ok(None)
            }
            Some(_) => Err(format!("a number was expected after {what}")),
        }
    }

    /// A table, a view, a derived table or a `WITH` query: its box (the last one, for a join).
    fn table_ref(&self, tr: &TableRef, q: &mut Query) -> Res<u32> {
        match tr {
            TableRef::Table { name, alias, .. } => {
                let mut full = name.text();
                let is_cte = name.parts.len() == 1
                    && self
                        .ctes
                        .borrow()
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(&full));
                if !is_cte && let Some(t) = self.schema.and_then(|s| s.table(&full)) {
                    full = t.qualified_name();
                }
                let id = q.add_table(&full, 0, 0);
                if let Some(a) = alias
                    && !a.name.eq_ignore_ascii_case(&bare_name(&full))
                {
                    q.table_mut(id).expect("just added").alias = a.name.clone();
                }
                Ok(id)
            }
            TableRef::Subquery {
                query,
                alias,
                lateral,
                ..
            } => {
                if *lateral {
                    return Err("a LATERAL table is beyond the designer".into());
                }
                let Some(alias) = alias else {
                    return Err("a derived table needs an alias".into());
                };
                let sub = self.query(query)?;
                Ok(q.add_derived(sub, &alias.name, 0, 0))
            }
            TableRef::Function { .. } => Err("a table function is beyond the designer".into()),
            TableRef::Nested(inner, _) => self.table_ref(inner, q),
            TableRef::Missing(_) => Err("a table name was expected".into()),
            TableRef::Join {
                left,
                kind,
                right,
                constraint,
                ..
            } => {
                self.table_ref(left, q)?;
                let new = self.table_ref(right, q)?;
                let jk = match kind {
                    ast::JoinKind::Inner => JoinKind::Inner,
                    ast::JoinKind::Left => JoinKind::Left,
                    ast::JoinKind::Right => JoinKind::Right,
                    ast::JoinKind::Full => JoinKind::Full,
                    ast::JoinKind::Cross | ast::JoinKind::Comma => return Ok(new),
                    ast::JoinKind::Natural => {
                        return Err("a NATURAL join is beyond the designer".into());
                    }
                };
                match constraint {
                    ast::JoinConstraint::On(e) => self.join_condition(q, new, jk, e)?,
                    ast::JoinConstraint::Using(cols) => {
                        for c in cols {
                            let owner = q
                                .tables
                                .iter()
                                .filter(|t| t.id != new)
                                .find(|t| match &t.source {
                                    Source::Table(n) => self
                                        .schema
                                        .and_then(|s| s.table(n))
                                        .is_some_and(|ti| ti.column(&c.name).is_some()),
                                    Source::Query(_) => false,
                                })
                                .map(|t| t.id)
                                .or_else(|| q.tables.iter().find(|t| t.id != new).map(|t| t.id));
                            let Some(l) = owner else {
                                return Err("USING needs a table on the left".into());
                            };
                            q.joins.push(Join {
                                left: l,
                                right: new,
                                pairs: vec![(c.name.clone(), c.name.clone())],
                                kind: jk,
                                op: "=".into(),
                            });
                        }
                    }
                    ast::JoinConstraint::None => {
                        return Err("only joins with ON open in the designer".into());
                    }
                }
                Ok(new)
            }
        }
    }

    /// The box a qualifier names (alias or table name).
    fn table_named(&self, q: &Query, qualifier: &str) -> Option<u32> {
        q.tables
            .iter()
            .find(|t| q.alias_of(t.id).eq_ignore_ascii_case(qualifier))
            .or_else(|| q.tables.iter().find(|t| matches!(&t.source, Source::Table(n) if bare_name(n).eq_ignore_ascii_case(qualifier) || n.eq_ignore_ascii_case(qualifier))))
            .map(|t| t.id)
    }

    /// `[qualifier.]column` of `e`: the box and the column.
    fn column_ref(&self, q: &Query, e: &Expr) -> Option<(u32, String)> {
        let Expr::Column(name) = strip(e) else {
            return None;
        };
        let parts: Vec<&str> = name.parts.iter().map(|p| p.name.as_str()).collect();
        match parts.as_slice() {
            [col] => {
                if q.tables.len() == 1 {
                    return Some((q.tables[0].id, (*col).to_string()));
                }
                let owners: Vec<u32> = q
                    .tables
                    .iter()
                    .filter(|t| match &t.source {
                        Source::Table(n) => self
                            .schema
                            .and_then(|s| s.table(n))
                            .is_some_and(|ti| ti.column(col).is_some()),
                        Source::Query(_) => false,
                    })
                    .map(|t| t.id)
                    .collect();
                if owners.len() == 1 {
                    Some((owners[0], (*col).to_string()))
                } else {
                    None
                }
            }
            [qual, col] => self.table_named(q, qual).map(|id| (id, (*col).to_string())),
            [schema, qual, col] => self
                .table_named(q, &format!("{schema}.{qual}"))
                .map(|id| (id, (*col).to_string())),
            _ => None,
        }
    }

    fn join_condition(&self, q: &mut Query, right: u32, kind: JoinKind, e: &Expr) -> Res<()> {
        // `a.x = b.y [AND ...]`; every pair between the same two boxes.
        let mut terms = Vec::new();
        split_top(strip(e), "AND", &mut terms);
        let mut joins: Vec<Join> = Vec::new();
        for t in terms {
            let t = strip(t);
            let Expr::Binary {
                left, op, right: r, ..
            } = t
            else {
                return Err(format!(
                    "the join condition `{}` is beyond the designer",
                    self.text(t)
                ));
            };
            if !matches!(op.as_str(), "=" | "<>" | "!=" | "<" | ">" | "<=" | ">=") {
                return Err(format!(
                    "the join condition `{}` is beyond the designer",
                    self.text(t)
                ));
            }
            let (Some((lt, lc)), Some((rt, rc))) =
                (self.column_ref(q, left), self.column_ref(q, r))
            else {
                return Err(format!(
                    "the join condition `{}` compares more than two columns",
                    self.text(t)
                ));
            };
            if lt == rt {
                return Err(format!(
                    "the join condition `{}` is within one table",
                    self.text(t)
                ));
            }
            // The condition is kept as written (the first column's box is the join's left); the kind
            // is of the box before JOIN against the new one, so it flips when the new box is first.
            let kind = if lt == right { kind.flipped() } else { kind };
            match joins
                .iter_mut()
                .find(|j| j.left == lt && j.right == rt && j.op == *op)
            {
                Some(j) => j.pairs.push((lc, rc)),
                None => joins.push(Join {
                    left: lt,
                    right: rt,
                    pairs: vec![(lc, rc)],
                    kind,
                    op: op.clone(),
                }),
            }
        }
        q.joins.extend(joins);
        Ok(())
    }

    /// The aggregate of `e` (`COUNT(DISTINCT x)`) and the column expression inside it.
    fn aggregate_of<'e>(&self, e: &'e Expr) -> (Aggregate, &'e Expr) {
        if let Expr::Function {
            name,
            args,
            distinct,
            star: false,
            over: false,
            extra,
            ..
        } = strip(e)
            && name.parts.len() == 1
            && args.len() == 1
            && extra.is_empty()
            && matches!(strip(&args[0]), Expr::Column(_))
        {
            let agg = match (name.parts[0].name.to_ascii_uppercase().as_str(), *distinct) {
                ("COUNT", false) => Aggregate::Count,
                ("COUNT", true) => Aggregate::CountDistinct,
                ("SUM", false) => Aggregate::Sum,
                ("AVG", false) => Aggregate::Avg,
                ("MIN", false) => Aggregate::Min,
                ("MAX", false) => Aggregate::Max,
                _ => Aggregate::None,
            };
            if agg != Aggregate::None {
                return (agg, &args[0]);
            }
        }
        (Aggregate::None, e)
    }

    fn item(&self, q: &mut Query, e: &Expr, alias: &str) -> Res<()> {
        let (agg, inner) = self.aggregate_of(e);
        let mut f = QField {
            show: true,
            alias: alias.to_string(),
            ..Default::default()
        };
        match self.column_ref(q, inner) {
            Some((id, col)) => {
                f.table = Some(id);
                f.column = col;
                f.aggregate = agg;
            }
            None => f.column = self.text(e),
        }
        if f.column.is_empty() {
            return Err("an empty select item".into());
        }
        q.fields.push(f);
        Ok(())
    }

    /// The field that stands for `e` (made hidden when the select list lacks it).
    fn field_for(&self, q: &mut Query, e: &Expr) -> usize {
        let (agg, inner) = self.aggregate_of(e);
        let target = self.column_ref(q, inner);
        let text = self.text(e);
        let found = q.fields.iter().position(|f| match &target {
            Some((id, col)) => {
                f.table == Some(*id) && f.column.eq_ignore_ascii_case(col) && f.aggregate == agg
            }
            None => f.table.is_none() && f.column == text,
        });
        if let Some(i) = found {
            return i;
        }
        let mut f = match target {
            Some((id, col)) => QField::column(id, &col),
            None => QField::expression(&text),
        };
        f.show = false;
        f.aggregate = agg;
        q.fields.push(f);
        q.fields.len() - 1
    }

    /// WHERE: OR groups of AND terms, each a column and a condition; `IN`, `EXISTS` and comparisons
    /// with a subquery.
    fn criteria(&self, q: &mut Query, w: &Expr) -> Res<()> {
        let mut groups = Vec::new();
        split_top(strip(w), "OR", &mut groups);
        let mut row = 0usize;
        for g in groups {
            let mut terms = Vec::new();
            split_top(strip(g), "AND", &mut terms);
            // The columns of this row are set once each; a second term on the same column
            // goes to a field of its own (hidden, as Access does).
            let mut used: Vec<usize> = Vec::new();
            for t in terms {
                let t = strip(t);
                match t {
                    Expr::Exists(sub, _) => {
                        q.exists.push(ExistsCriterion {
                            negated: false,
                            query: Box::new(self.query(sub)?),
                        });
                        continue;
                    }
                    Expr::Unary { op, expr, .. } if op.eq_ignore_ascii_case("NOT") => {
                        if let Expr::Exists(sub, _) = strip(expr) {
                            q.exists.push(ExistsCriterion {
                                negated: true,
                                query: Box::new(self.query(sub)?),
                            });
                            continue;
                        }
                    }
                    _ => {}
                }
                let beyond = || format!("the condition `{}` is beyond the designer", self.text(t));
                let Some(subj) = subject(t).filter(|s| matches!(s, Expr::Column(_))) else {
                    return Err(beyond());
                };
                let Some(target) = self.column_ref(q, subj) else {
                    return Err(format!(
                        "`{}` is not a column of the tables above",
                        self.text(subj)
                    ));
                };
                // A subquery condition.
                let sub = match t {
                    Expr::InSubquery { query, negated, .. } => Some(SubCriterion {
                        op: if *negated { SubOp::NotIn } else { SubOp::In },
                        query: Box::new(self.query(query)?),
                    }),
                    Expr::Binary { op, right, .. } => match (op.as_str(), strip(right)) {
                        ("=", Expr::Subquery(sq, _)) => Some(SubCriterion {
                            op: SubOp::Eq,
                            query: Box::new(self.query(sq)?),
                        }),
                        ("<", Expr::Subquery(sq, _)) => Some(SubCriterion {
                            op: SubOp::Lt,
                            query: Box::new(self.query(sq)?),
                        }),
                        (">", Expr::Subquery(sq, _)) => Some(SubCriterion {
                            op: SubOp::Gt,
                            query: Box::new(self.query(sq)?),
                        }),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(sub) = sub {
                    let idx = self.field_for(q, subj);
                    q.fields[idx].sub = Some(sub);
                    continue;
                }
                let cond = self.between(subj.span().end, t.span().end);
                let candidates: Vec<usize> = q
                    .fields
                    .iter()
                    .enumerate()
                    .filter(|(i, f)| {
                        f.table == Some(target.0)
                            && f.column.eq_ignore_ascii_case(&target.1)
                            && f.aggregate == Aggregate::None
                            && !used.contains(i)
                    })
                    .map(|(i, _)| i)
                    .collect();
                let idx = match candidates.first() {
                    Some(i) => *i,
                    None => {
                        let mut f = QField::column(target.0, &target.1);
                        f.show = false;
                        q.fields.push(f);
                        q.fields.len() - 1
                    }
                };
                used.push(idx);
                q.fields[idx].set_criterion(row, &cond);
            }
            row += 1;
        }
        Ok(())
    }

    fn having(&self, q: &mut Query, h: &Expr) -> Res<()> {
        let mut terms = Vec::new();
        split_top(strip(h), "AND", &mut terms);
        for t in terms {
            let t = strip(t);
            let beyond = || {
                format!(
                    "the HAVING condition `{}` is beyond the designer",
                    self.text(t)
                )
            };
            let Some(subj) = subject(t) else {
                return Err(beyond());
            };
            if !matches!(strip(subj), Expr::Function { .. }) {
                return Err(beyond());
            }
            let idx = self.field_for(q, subj);
            if q.fields[idx].aggregate == Aggregate::None {
                return Err(format!(
                    "the HAVING condition `{}` is not on an aggregate",
                    self.text(t)
                ));
            }
            q.fields[idx].having = self.between(subj.span().end, t.span().end);
        }
        Ok(())
    }
}

/// Boxes in a row, left to right, until the canvas places them.
fn layout(q: &mut Query) {
    for (i, t) in q.tables.iter_mut().enumerate() {
        t.x = 20 + i as i32 * 220;
        t.y = 20;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tracking_follows_edits_around_a_range() {
        let old = "SELECT 1;\nSELECT a FROM t;\nSELECT 3;";
        let (s, e) = (10, 25);
        assert_eq!(&old[s..e], "SELECT a FROM t");
        // An edit before it moves it.
        let new = old.replacen("SELECT 1", "SELECT 100", 1);
        let (a, b) = track_range(old, &new, s, e);
        assert_eq!(&new[a..b], "SELECT a FROM t");
        // An edit after it leaves it.
        let new = old.replacen("SELECT 3", "SELECT 300", 1);
        let (a, b) = track_range(old, &new, s, e);
        assert_eq!(&new[a..b], "SELECT a FROM t");
        // An edit inside it stretches it.
        let new = old.replacen("a FROM", "a, b FROM", 1);
        let (a, b) = track_range(old, &new, s, e);
        assert_eq!(&new[a..b], "SELECT a, b FROM t");
    }

    #[test]
    fn minimal_replacement_keeps_what_did_not_change() {
        let (a, b, mid) =
            minimal_replacement("SELECT a FROM t WHERE x = 1", "SELECT a FROM t WHERE x = 2");
        assert_eq!((a, b, mid), (26, 27, "2"));
        let (a, b, mid) = minimal_replacement("same", "same");
        assert_eq!((a, b, mid), (4, 4, ""));
    }

    #[test]
    fn imperfect_sql_still_loads() {
        let schema = shop();
        let ok = parse_sql_tolerant("SELECT name FROM customers", Some(&schema), Dialect::Sqlite);
        assert!(ok.query.is_some() && ok.problem.is_none());
        // Cut off: the drawable part is kept and the trouble is located.
        let cut = parse_sql_tolerant(
            "SELECT customers.name FROM customers WHERE",
            Some(&schema),
            Dialect::Sqlite,
        );
        assert!(cut.problem.is_some());
        // Unknown tables load.
        let unknown = parse_sql_tolerant("SELECT x FROM nowhere", Some(&schema), Dialect::Sqlite);
        assert!(unknown.query.is_some(), "{:?}", unknown.problem);
        // Not a query, empty: no panic, a message.
        assert!(
            parse_sql_tolerant("DELETE FROM customers", Some(&schema), Dialect::Sqlite)
                .problem
                .is_some()
        );
        assert!(
            parse_sql_tolerant("", Some(&schema), Dialect::Sqlite)
                .query
                .is_none()
        );
        // Two statements: the first is drawn, the second is not lost silently.
        let two = parse_sql_tolerant(
            "SELECT name FROM customers; SELECT 1",
            Some(&schema),
            Dialect::Sqlite,
        );
        assert!(two.query.is_some() && two.problem.is_some());
    }

    use super::*;
    use ccl::db::schema::{ColumnInfo, ForeignKey, TableInfo};

    fn col(name: &str) -> ColumnInfo {
        ColumnInfo {
            name: name.into(),
            data_type: "integer".into(),
            kind: ccl::db::FieldKind::Integer,
            nullable: true,
            default: None,
            auto_increment: false,
        }
    }

    fn table(name: &str, cols: &[&str], pk: &[&str], fks: Vec<ForeignKey>) -> TableInfo {
        TableInfo {
            schema: String::new(),
            name: name.into(),
            columns: cols.iter().map(|c| col(c)).collect(),
            primary_key: pk.iter().map(|s| s.to_string()).collect(),
            foreign_keys: fks,
            ..Default::default()
        }
    }

    fn fk(cols: &[&str], table: &str, refs: &[&str]) -> ForeignKey {
        ForeignKey {
            columns: cols.iter().map(|s| s.to_string()).collect(),
            ref_table: table.into(),
            ref_columns: refs.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    fn shop() -> Schema {
        Schema {
            tables: vec![
                table("customers", &["id", "name", "city"], &["id"], vec![]),
                table(
                    "orders",
                    &["id", "customer_id", "total", "placed"],
                    &["id"],
                    vec![fk(&["customer_id"], "customers", &["id"])],
                ),
                table(
                    "items",
                    &["order_id", "line", "sku", "qty"],
                    &["order_id", "line"],
                    vec![fk(&["order_id"], "orders", &["id"])],
                ),
                table("notes", &["id", "customer_id", "text"], &["id"], vec![]),
            ],
        }
    }

    fn two() -> Query {
        let mut q = Query::new(Dialect::Sqlite);
        let c = q.add_table("customers", 0, 0);
        let o = q.add_table("orders", 200, 0);
        q.add_join(Join {
            left: o,
            right: c,
            pairs: vec![("customer_id".into(), "id".into())],
            kind: JoinKind::Inner,
            op: "=".into(),
        });
        q.fields.push(QField::column(c, "name"));
        q.fields.push(QField::column(o, "total"));
        q
    }

    #[test]
    fn a_join_and_a_select_list() {
        let q = two();
        assert_eq!(
            q.to_sql(),
            "SELECT\n    customers.name,\n    orders.total\nFROM customers\n    INNER JOIN orders ON orders.customer_id = customers.id"
        );
    }

    #[test]
    fn aliases_distinct_and_the_kinds_of_join() {
        let mut q = two();
        q.distinct = true;
        q.table_mut(1).unwrap().alias = "c".into();
        q.fields[0].alias = "customer".into();
        q.joins[0].kind = JoinKind::Left; // keep every order
        let s = q.to_sql();
        assert!(
            s.starts_with("SELECT DISTINCT\n    c.name AS customer,"),
            "{s}"
        );
        // orders keeps all its rows: seen from customers that is a RIGHT JOIN.
        assert!(
            s.contains("RIGHT JOIN orders ON orders.customer_id = c.id"),
            "{s}"
        );
        q.joins[0].kind = JoinKind::Full;
        assert!(q.to_sql().contains("FULL JOIN"));
    }

    #[test]
    fn criteria_rows_are_anded_across_and_ored_down() {
        let mut q = two();
        q.fields[0].set_criterion(0, "Ann");
        q.fields[1].set_criterion(0, "> 100");
        q.fields[0].set_criterion(1, "LIKE 'B%'");
        let s = q.to_sql();
        assert!(
            s.contains(
                "WHERE (customers.name = 'Ann' AND orders.total > 100) OR customers.name LIKE 'B%'"
            ),
            "{s}"
        );
        // Null, parameters, numbers and quoted values.
        let mut q = two();
        q.fields[0].set_criterion(0, "Null");
        q.fields[1].set_criterion(0, ":min");
        assert!(
            q.to_sql()
                .contains("WHERE customers.name IS NULL AND orders.total = :min")
        );
        assert_eq!(q.parameters(), vec!["min"]);
        assert_eq!(condition("x", "'it''s'"), "x = 'it''s'");
        assert_eq!(condition("x", "BETWEEN 1 AND 5"), "x BETWEEN 1 AND 5");
        assert_eq!(condition("x", "Not Null"), "x IS NOT NULL");
        assert_eq!(condition("x", "o'brien"), "x = 'o''brien'");
    }

    #[test]
    fn totals_group_by_having_and_the_sort_order() {
        let mut q = two();
        q.fields[1].aggregate = Aggregate::Sum;
        q.fields[1].alias = "spent".into();
        q.fields[1].having = "> 1000".into();
        q.fields[1].sort = Sort::Desc;
        q.fields[0].sort = Sort::Asc;
        q.fields[0].sort_order = 2;
        q.fields[1].sort_order = 1;
        let s = q.to_sql();
        assert!(s.contains("SUM(orders.total) AS spent"), "{s}");
        assert!(s.contains("GROUP BY customers.name"), "{s}");
        assert!(s.contains("HAVING SUM(orders.total) > 1000"), "{s}");
        assert!(
            s.contains("ORDER BY SUM(orders.total) DESC, customers.name"),
            "{s}"
        );
        // A hidden group column.
        let mut q = two();
        q.fields[0].show = false;
        q.fields[0].group_by = true;
        q.fields[1].aggregate = Aggregate::CountDistinct;
        let s = q.to_sql();
        assert!(
            s.contains("GROUP BY customers.name") && s.contains("COUNT(DISTINCT orders.total)"),
            "{s}"
        );
    }

    #[test]
    fn limits_in_each_dialect() {
        let cases = [
            (Dialect::Sqlite, Some(10), None, "LIMIT 10"),
            (Dialect::Postgres, Some(10), Some(5), "LIMIT 10 OFFSET 5"),
            (Dialect::MySql, Some(3), None, "LIMIT 3"),
            (Dialect::DuckDb, None, Some(5), "OFFSET 5"),
            (Dialect::Sqlite, None, Some(5), "LIMIT -1 OFFSET 5"),
            (Dialect::Generic, Some(10), None, "FETCH FIRST 10 ROWS ONLY"),
            (
                Dialect::Generic,
                Some(10),
                Some(5),
                "OFFSET 5 ROWS FETCH FIRST 10 ROWS ONLY",
            ),
        ];
        for (d, limit, offset, want) in cases {
            let mut q = two();
            q.dialect = d;
            q.limit = limit;
            q.offset = offset;
            assert!(q.to_sql().ends_with(want), "{d:?}: {}", q.to_sql());
        }
    }

    #[test]
    fn quoting_follows_the_dialect() {
        let mut q = Query::new(Dialect::MySql);
        let t = q.add_table("my db.Order Items", 0, 0);
        q.fields.push(QField::column(t, "unit price"));
        assert!(
            q.to_sql().contains("`my db`.`Order Items`"),
            "{}",
            q.to_sql()
        );
        assert!(q.to_sql().contains("`unit price`"));
        q.dialect = Dialect::Postgres;
        assert!(q.to_sql().contains("\"unit price\""));
    }

    #[test]
    fn two_boxes_of_one_table_get_names_and_a_derived_table_its_alias() {
        let mut q = Query::new(Dialect::Sqlite);
        let a = q.add_table("employees", 0, 0);
        let b = q.add_table("employees", 200, 0);
        q.add_join(Join {
            left: b,
            right: a,
            pairs: vec![("manager_id".into(), "id".into())],
            kind: JoinKind::Left,
            op: "=".into(),
        });
        q.fields.push(QField::column(a, "name"));
        q.fields.push(QField::column(b, "name"));
        let s = q.to_sql();
        assert!(
            s.contains("FROM employees\n") || s.contains("FROM employees "),
            "{s}"
        );
        assert!(
            s.contains("employees AS employees_2 ON employees_2.manager_id = employees.id"),
            "{s}"
        );
        // Derived.
        let mut inner = Query::new(Dialect::Sqlite);
        let o = inner.add_table("orders", 0, 0);
        inner.fields.push(QField::column(o, "customer_id"));
        inner.fields.push({
            let mut f = QField::column(o, "total");
            f.aggregate = Aggregate::Sum;
            f.alias = "spent".into();
            f
        });
        let mut q = Query::new(Dialect::Sqlite);
        let d = q.add_derived(inner, "t", 0, 0);
        q.fields.push(QField::column(d, "spent"));
        let s = q.to_sql();
        assert!(
            s.contains("FROM (\n")
                && s.contains(") AS t")
                && s.contains("SUM(orders.total) AS spent")
                && s.contains("t.spent"),
            "{s}"
        );
    }

    #[test]
    fn warnings_say_what_the_dialect_cannot_do() {
        let mut q = two();
        q.joins[0].kind = JoinKind::Full;
        q.dialect = Dialect::MySql;
        let (_, w) = q.sql_with_warnings();
        assert!(w.iter().any(|m| m.contains("FULL JOIN")), "{w:?}");
        let mut q = two();
        q.joins.clear();
        let (s, w) = q.sql_with_warnings();
        assert!(
            s.contains("CROSS JOIN orders") && w.iter().any(|m| m.contains("not joined")),
            "{s} {w:?}"
        );
    }

    #[test]
    fn a_subquery_condition_and_a_union() {
        let mut q = two();
        let mut sub = Query::new(Dialect::Sqlite);
        let n = sub.add_table("notes", 0, 0);
        sub.fields.push(QField::column(n, "customer_id"));
        q.fields[0] = {
            let mut f = QField::column(1, "id");
            f.show = false;
            f.sub = Some(SubCriterion {
                op: SubOp::In,
                query: Box::new(sub.clone()),
            });
            f
        };
        let s = q.to_sql();
        assert!(
            s.contains("WHERE customers.id IN (\n") && s.contains("notes.customer_id"),
            "{s}"
        );
        let mut u = two();
        u.unions.push(Union {
            op: SetOp::UnionAll,
            query: Box::new(two()),
        });
        let s = u.to_sql();
        assert!(s.contains("\nUNION ALL\nSELECT"), "{s}");
    }

    #[test]
    fn joins_follow_the_foreign_keys_and_the_names() {
        let schema = shop();
        let mut q = Query::new(Dialect::Sqlite);
        let c = q.add_table("customers", 0, 0);
        let o = q.add_table("orders", 0, 0);
        let s = suggest_joins(&schema, &q, o);
        assert_eq!(s.len(), 1);
        assert!(s[0].declared);
        assert_eq!((s[0].join.left, s[0].join.right), (o, c));
        assert_eq!(
            s[0].join.pairs,
            vec![("customer_id".to_string(), "id".to_string())]
        );
        // The other direction: customers added after orders.
        let mut q = Query::new(Dialect::Sqlite);
        let o = q.add_table("orders", 0, 0);
        let c = q.add_table("customers", 0, 0);
        let s = suggest_joins(&schema, &q, c);
        assert_eq!((s[0].join.left, s[0].join.right), (o, c));
        // No declared key: customer_id and customers.id.
        let mut q = Query::new(Dialect::Sqlite);
        let c = q.add_table("customers", 0, 0);
        let n = q.add_table("notes", 0, 0);
        let s = suggest_joins(&schema, &q, n);
        assert_eq!(s.len(), 1);
        assert!(!s[0].declared);
        assert_eq!((s[0].join.left, s[0].join.right), (n, c));
        // A composite key and a table with nothing to do with it.
        let mut q = Query::new(Dialect::Sqlite);
        let o = q.add_table("orders", 0, 0);
        let i = q.add_table("items", 0, 0);
        let s = suggest_joins(&schema, &q, i);
        assert_eq!((s[0].join.left, s[0].join.right), (i, o));
        let mut q = Query::new(Dialect::Sqlite);
        q.add_table("customers", 0, 0);
        let it = q.add_table("items", 0, 0);
        assert!(suggest_joins(&schema, &q, it).is_empty());
    }

    #[test]
    fn a_duplicate_join_is_not_added_twice() {
        let mut q = two();
        let j = q.joins[0].clone();
        assert!(!q.add_join(j.clone()));
        let flipped = Join {
            left: j.right,
            right: j.left,
            pairs: vec![("id".into(), "customer_id".into())],
            kind: JoinKind::Inner,
            op: "=".into(),
        };
        assert!(!q.add_join(flipped));
        assert_eq!(q.joins.len(), 1);
    }

    #[test]
    fn sql_reads_back_into_the_same_query() {
        let schema = shop();
        let mut queries = Vec::new();
        queries.push(two());
        let mut q = two();
        q.distinct = true;
        q.fields[0].alias = "customer".into();
        q.fields[0].set_criterion(0, "LIKE 'A%'");
        q.fields[1].set_criterion(0, "> 100");
        q.fields[0].set_criterion(1, "= 'Zed'");
        q.fields[1].sort = Sort::Desc;
        q.fields[1].sort_order = 1;
        q.limit = Some(20);
        q.offset = Some(40);
        queries.push(q);
        let mut q = two();
        q.fields[1].aggregate = Aggregate::Sum;
        q.fields[1].alias = "spent".into();
        q.fields[1].having = "> 1000".into();
        q.joins[0].kind = JoinKind::Left;
        queries.push(q);
        let mut q = two();
        q.table_mut(1).unwrap().alias = "c".into();
        q.fields[0].show = false;
        q.fields[0].group_by = true;
        q.fields[1].aggregate = Aggregate::CountDistinct;
        queries.push(q);
        for q in queries {
            let sql = q.to_sql();
            let back = parse_sql(&sql, Some(&schema), Dialect::Sqlite)
                .unwrap_or_else(|e| panic!("{e}\n{sql}"));
            assert_eq!(back.to_sql(), sql, "round trip of\n{sql}");
        }
        // Hand-written SQL reaches a fixed point after one read and write.
        for sql in [
            "SELECT customers.name FROM customers",
            "SELECT customers.name, orders.total FROM customers INNER JOIN orders ON customers.id = orders.customer_id WHERE orders.total > 5 ORDER BY customers.name",
        ] {
            let once = parse_sql(sql, Some(&schema), Dialect::Sqlite)
                .unwrap_or_else(|e| panic!("{e}\n{sql}"))
                .to_sql();
            let again = parse_sql(&once, Some(&schema), Dialect::Sqlite)
                .unwrap_or_else(|e| panic!("{e}\n{once}"))
                .to_sql();
            assert_eq!(once, again, "stable for {sql}");
        }
        // Set operations and subqueries.
        let sql = "SELECT customers.name FROM customers WHERE customers.id IN (SELECT notes.customer_id FROM notes) UNION SELECT customers.name FROM customers";
        let q = parse_sql(sql, Some(&schema), Dialect::Sqlite).unwrap();
        assert_eq!(q.unions.len(), 1);
        assert!(q.fields.iter().any(|f| f.sub.is_some()));
    }

    #[test]
    fn hand_written_sql_is_read_and_the_rest_is_refused_with_a_reason() {
        let schema = shop();
        let q = parse_sql(
            "select c.name, count(o.id) as n from customers c inner join orders o on o.customer_id = c.id where c.city = 'Oslo' group by c.name having count(o.id) > 2 order by n desc limit 5",
            Some(&schema),
            Dialect::Sqlite,
        );
        // ORDER BY an alias is beyond the designer's field matching, but the rest reads.
        let q = q.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(q.tables.len(), 2);
        assert_eq!(q.joins.len(), 1);
        assert_eq!(q.limit, Some(5));
        assert!(
            q.fields
                .iter()
                .any(|f| f.aggregate == Aggregate::Count && f.having == "> 2")
        );
        let sql = q.to_sql();
        assert!(
            sql.contains("WHERE c.city = 'Oslo'") && sql.contains("GROUP BY c.name"),
            "{sql}"
        );
        // Unqualified columns are resolved with the schema.
        let q = parse_sql(
            "SELECT name, total FROM customers JOIN orders ON orders.customer_id = customers.id",
            Some(&schema),
            Dialect::Sqlite,
        )
        .unwrap();
        assert!(q.fields.iter().all(|f| f.table.is_some()), "{:?}", q.fields);
        // Too much for the designer.
        for (sql, why) in [
            ("INSERT INTO customers VALUES (1)", "only SELECT"),
            ("SELECT 1", "FROM"),
            ("SELECT * FROM customers NATURAL JOIN orders", "NATURAL"),
            (
                "SELECT name FROM customers WHERE name = 'a' OR (city = 'b' AND lower(name) = 'c')",
                "beyond",
            ),
            ("SELECT name FROM customers; DROP TABLE customers", "beyond"),
        ] {
            let e = parse_sql(sql, Some(&schema), Dialect::Sqlite)
                .err()
                .unwrap_or_else(|| panic!("{sql} was read"));
            assert!(e.contains(why), "{sql}: {e}");
        }
    }

    #[test]
    fn a_query_is_saved_as_toml_without_paths_and_read_back() {
        let mut q = two();
        q.fields[0].set_criterion(0, "Ann");
        q.fields[1].aggregate = Aggregate::Max;
        let mut sub = Query::new(Dialect::Sqlite);
        let n = sub.add_table("notes", 5, 6);
        sub.fields.push(QField::column(n, "customer_id"));
        q.fields.push({
            let mut f = QField::column(1, "id");
            f.show = false;
            f.sub = Some(SubCriterion {
                op: SubOp::NotIn,
                query: Box::new(sub),
            });
            f
        });
        q.unions.push(Union {
            op: SetOp::Except,
            query: Box::new(two()),
        });
        let mut inner = Query::new(Dialect::Sqlite);
        let n = inner.add_table("notes", 0, 0);
        inner.fields.push(QField::column(n, "customer_id"));
        q.ctes.push(CteDef {
            name: "ids".into(),
            columns: vec!["cid".into()],
            query: Box::new(inner.clone()),
        });
        q.recursive = true;
        q.exists.push(ExistsCriterion {
            negated: true,
            query: Box::new(inner),
        });
        let sql = q.to_sql();
        assert!(sql.starts_with("WITH RECURSIVE ids(cid) AS ("), "{sql}");
        assert!(sql.contains("NOT EXISTS ("), "{sql}");
        let file = QueryFile {
            connection: "shop".into(),
            query: q.clone(),
            params: Vec::new(),
        };
        let text = file.to_toml().unwrap();
        assert!(text.contains("connection = \"shop\""), "{text}");
        assert!(!text.contains(":\\") && !text.contains("/home/"), "{text}");
        let back = QueryFile::from_toml(&text, Dialect::Sqlite).unwrap();
        assert_eq!(back.connection, "shop");
        assert_eq!(back.query, q);
        assert_eq!(back.query.to_sql(), q.to_sql());
        assert!(QueryFile::from_toml("not toml [", Dialect::Sqlite).is_err());
    }

    #[test]
    fn removing_a_table_removes_its_joins_and_fields() {
        let mut q = two();
        q.remove_table(2);
        assert_eq!(q.tables.len(), 1);
        assert!(q.joins.is_empty());
        assert_eq!(q.fields.len(), 1);
    }

    #[test]
    fn the_designer_reads_set_operations_ctes_exists_derived_tables_and_using() {
        let schema = shop();
        // A chain of set operations: every part is a query of its own.
        let sql = "SELECT customers.name FROM customers UNION ALL SELECT customers.name FROM customers WHERE customers.city = 'Oslo' EXCEPT SELECT customers.name FROM customers WHERE customers.id = 3";
        let q = parse_sql(sql, Some(&schema), Dialect::Sqlite).unwrap();
        assert_eq!(
            q.unions.iter().map(|u| u.op).collect::<Vec<_>>(),
            vec![SetOp::UnionAll, SetOp::Except]
        );
        assert!(
            q.unions[0]
                .query
                .fields
                .iter()
                .any(|f| f.column == "city" && f.criteria == vec!["= 'Oslo'".to_string()]),
            "{:?}",
            q.unions[0].query.fields
        );
        let back = parse_sql(&q.to_sql(), Some(&schema), Dialect::Sqlite).unwrap();
        assert_eq!(back.to_sql(), q.to_sql());
        // A WITH query, read by a box of its own name.
        let sql = "WITH big AS (SELECT orders.customer_id, orders.total FROM orders WHERE orders.total > 100) SELECT customers.name, big.total FROM customers INNER JOIN big ON big.customer_id = customers.id";
        let q = parse_sql(sql, Some(&schema), Dialect::Sqlite).unwrap();
        assert_eq!(q.ctes.len(), 1);
        assert_eq!(q.ctes[0].name, "big");
        assert!(
            q.tables
                .iter()
                .any(|t| matches!(&t.source, Source::Table(n) if n == "big")),
            "{:?}",
            q.tables
        );
        assert_eq!(q.joins.len(), 1);
        let again = parse_sql(&q.to_sql(), Some(&schema), Dialect::Sqlite).unwrap();
        assert_eq!(again.to_sql(), q.to_sql());
        assert!(q.to_sql().starts_with("WITH big AS (\n"), "{}", q.to_sql());
        // EXISTS and NOT EXISTS, and a comparison with a subquery.
        let sql = "SELECT customers.name FROM customers WHERE customers.city = 'Oslo' AND EXISTS (SELECT notes.id FROM notes WHERE notes.customer_id = customers.id) AND NOT EXISTS (SELECT orders.id FROM orders)";
        let q = parse_sql(sql, Some(&schema), Dialect::Sqlite).unwrap();
        assert_eq!(q.exists.len(), 2);
        assert!(!q.exists[0].negated && q.exists[1].negated);
        let out = q.to_sql();
        assert!(
            out.contains("EXISTS (") && out.contains("NOT EXISTS ("),
            "{out}"
        );
        let q2 = parse_sql(&out, Some(&schema), Dialect::Sqlite).unwrap();
        assert_eq!(q2.to_sql(), out);
        let q = parse_sql(
            "SELECT orders.id FROM orders WHERE orders.total > (SELECT notes.id FROM notes)",
            Some(&schema),
            Dialect::Sqlite,
        )
        .unwrap();
        assert!(
            q.fields
                .iter()
                .any(|f| matches!(&f.sub, Some(s) if s.op == SubOp::Gt))
        );
        // A derived table.
        let sql = "SELECT t.customer_id FROM (SELECT orders.customer_id FROM orders) AS t";
        let q = parse_sql(sql, Some(&schema), Dialect::Sqlite).unwrap();
        assert!(matches!(&q.tables[0].source, Source::Query(_)));
        assert_eq!(q.tables[0].alias, "t");
        // USING reads as the same join written with ON.
        let q = parse_sql(
            "SELECT customers.name FROM customers JOIN orders USING (id)",
            Some(&schema),
            Dialect::Sqlite,
        )
        .unwrap();
        assert_eq!(q.joins.len(), 1);
        assert_eq!(q.joins[0].pairs, vec![("id".to_string(), "id".to_string())]);
        // Beyond the designer, with a reason.
        for (sql, why) in [
            ("SELECT * FROM generate_series(1, 3)", "table function"),
            (
                "SELECT name FROM customers ORDER BY name NULLS LAST",
                "NULLS",
            ),
            (
                "SELECT name FROM customers UNION SELECT name FROM customers ORDER BY 1",
                "set operation",
            ),
            (
                "WITH x AS (SELECT name FROM customers) SELECT name FROM x INTERSECT ALL SELECT name FROM x",
                "INTERSECT ALL",
            ),
            ("SELECT name FROM customers LIMIT n", "number"),
            ("SELEKT 1", ""),
        ] {
            let e = parse_sql(sql, Some(&schema), Dialect::Sqlite)
                .err()
                .unwrap_or_else(|| panic!("{sql} was read"));
            assert!(e.contains(why), "{sql}: {e}");
        }
    }

    #[test]
    fn limits_in_the_forms_the_parser_reads() {
        let schema = shop();
        for (sql, limit, offset) in [
            ("SELECT name FROM customers LIMIT 5", Some(5), None),
            (
                "SELECT name FROM customers LIMIT 5 OFFSET 10",
                Some(5),
                Some(10),
            ),
            (
                "SELECT name FROM customers FETCH FIRST 7 ROWS ONLY",
                Some(7),
                None,
            ),
            (
                "SELECT name FROM customers OFFSET 3 ROWS FETCH NEXT 4 ROWS ONLY",
                Some(4),
                Some(3),
            ),
            (
                "SELECT name FROM customers LIMIT -1 OFFSET 2",
                None,
                Some(2),
            ),
        ] {
            let q = parse_sql(sql, Some(&schema), Dialect::Sqlite)
                .unwrap_or_else(|e| panic!("{sql}: {e}"));
            assert_eq!((q.limit, q.offset), (limit, offset), "{sql}");
        }
        // MySQL's `LIMIT offset, count`.
        let q = parse_sql(
            "SELECT name FROM customers LIMIT 10, 5",
            Some(&schema),
            Dialect::MySql,
        )
        .unwrap();
        assert_eq!((q.limit, q.offset), (Some(5), Some(10)));
    }

    #[test]
    fn sql_server_gets_top_and_offset_fetch() {
        let mut q = two();
        q.dialect = Dialect::Generic;
        q.sql_server = true;
        q.limit = Some(10);
        let s = q.to_sql();
        assert!(
            s.starts_with("SELECT TOP 10\n") && !s.contains("FETCH"),
            "{s}"
        );
        q.distinct = true;
        assert!(
            q.to_sql().starts_with("SELECT DISTINCT TOP 10"),
            "{}",
            q.to_sql()
        );
        q.offset = Some(20);
        let (s, warnings) = q.sql_with_warnings();
        assert!(
            s.contains("OFFSET 20 ROWS FETCH NEXT 10 ROWS ONLY") && !s.contains("TOP"),
            "{s}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("ORDER BY")),
            "{warnings:?}"
        );
        q.fields[1].sort = Sort::Asc;
        assert!(
            q.sql_with_warnings()
                .1
                .iter()
                .all(|w| !w.contains("ORDER BY"))
        );
        // Any other ODBC source keeps the standard FETCH FIRST.
        q.sql_server = false;
        q.offset = None;
        q.distinct = false;
        assert!(
            q.to_sql().ends_with("FETCH FIRST 10 ROWS ONLY"),
            "{}",
            q.to_sql()
        );
    }
}

#[cfg(test)]
mod compound_tests;
