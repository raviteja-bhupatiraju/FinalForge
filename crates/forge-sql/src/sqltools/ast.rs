//! The syntax tree of SQL statements.  It keeps byte spans everywhere (completion, inspections,
//! rename and the formatter work on text positions) and represents what an incomplete
//! statement lacks with empty or `Error` nodes, never with a failure.

/// A byte range of the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Span {
        Span {
            start,
            end: end.max(start),
        }
    }

    pub fn len(&self) -> usize {
        self.end - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// Whether `offset` is inside, or at either end (a caret touching the span).
    pub fn touches(&self, offset: usize) -> bool {
        self.start <= offset && offset <= self.end
    }

    /// Whether `offset` is inside (the end excluded).
    pub fn contains(&self, offset: usize) -> bool {
        self.start <= offset && offset < self.end
    }

    pub fn join(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    pub fn text<'a>(&self, src: &'a str) -> &'a str {
        src.get(self.start..self.end).unwrap_or("")
    }
}

/// A name: one part of a dotted path.
#[derive(Clone, Debug, PartialEq)]
pub struct Ident {
    /// Without the quotes, quotes doubled in it undone.
    pub name: String,
    pub quoted: bool,
    pub span: Span,
}

impl Ident {
    /// Whether this names `other`: quoted names compare exactly, unquoted ones ignoring case.
    pub fn is(&self, other: &str) -> bool {
        self.name.eq_ignore_ascii_case(other)
    }
}

/// `a`, `a.b` or `a.b.c`.  `dangling` is set when the text ends the path with a `.` and no
/// name after it (`orders.|`): completion's cue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectName {
    pub parts: Vec<Ident>,
    pub dangling: bool,
    pub span: Span,
}

impl ObjectName {
    pub fn last(&self) -> Option<&Ident> {
        self.parts.last()
    }

    /// The path as written, `a.b`.
    pub fn text(&self) -> String {
        self.parts
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(".")
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Statement {
    Query(Box<Query>),
    Insert(Box<Insert>),
    Update(Box<Update>),
    Delete(Box<Delete>),
    CreateTable(Box<CreateTable>),
    CreateIndex(Box<CreateIndex>),
    CreateView(Box<CreateView>),
    /// `ALTER TABLE ...`: what it does to the table, for the statements after it.
    AlterTable(Box<AlterTable>),
    Merge(Box<Merge>),
    /// `EXPLAIN [QUERY PLAN | ANALYZE] <statement>`.
    Explain(Box<Statement>),
    /// Any other statement (`DROP`, `ALTER`, `PRAGMA`, `BEGIN`...): its first words, and the
    /// object it names when that is a table or view.
    Other {
        keyword: String,
        target: Option<ObjectName>,
    },
    Empty,
}

/// A statement of a script with where it is and what was wrong with it.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedStatement {
    pub stmt: Statement,
    /// From its first token to its last (the `;` excluded).
    pub span: Span,
    /// The `;` that ended it, when there is one.
    pub terminator: Option<Span>,
    pub errors: Vec<ParseError>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParseError {
    pub span: Span,
    pub message: String,
    /// What would have been accepted here, as words for a message ("an expression").
    pub expected: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub with: Option<With>,
    pub body: SetExpr,
    pub order_by: Vec<OrderItem>,
    pub limit: Option<Expr>,
    pub offset: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct With {
    pub recursive: bool,
    pub ctes: Vec<Cte>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cte {
    pub name: Ident,
    pub columns: Vec<Ident>,
    pub query: Box<Query>,
    /// A data-modifying statement in the CTE (PostgreSQL: `WITH moved AS (DELETE ... RETURNING *)`);
    /// then `query` is empty.
    pub dml: Option<Box<Statement>>,
    /// From the name to the closing parenthesis.
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SetExpr {
    Select(Box<Select>),
    SetOp {
        op: SetOp,
        all: bool,
        left: Box<SetExpr>,
        right: Box<SetExpr>,
    },
    /// A parenthesised query.
    Nested(Box<Query>),
    Values(Vec<Vec<Expr>>, Span),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetOp {
    Union,
    Intersect,
    Except,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Select {
    pub distinct: bool,
    pub items: Vec<SelectItem>,
    pub from: Vec<TableRef>,
    pub where_: Option<Expr>,
    pub group_by: Vec<Expr>,
    pub having: Option<Expr>,
    pub qualify: Option<Expr>,
    /// The span of the SELECT keyword.
    pub select_kw: Span,
    /// Where the select list ends (the caret in `SELECT |` is before the `FROM`).
    pub items_end: usize,
    pub from_kw: Option<Span>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SelectItem {
    /// `*`
    Wildcard(Span),
    /// `t.*`
    QualifiedWildcard(ObjectName, Span),
    Expr {
        expr: Expr,
        alias: Option<Ident>,
        span: Span,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum TableRef {
    Table {
        name: ObjectName,
        alias: Option<Ident>,
        span: Span,
    },
    Subquery {
        query: Box<Query>,
        alias: Option<Ident>,
        lateral: bool,
        span: Span,
    },
    /// `generate_series(1, 10) g`, `read_csv('x')`.
    Function {
        name: ObjectName,
        args: Vec<Expr>,
        alias: Option<Ident>,
        span: Span,
    },
    Join {
        left: Box<TableRef>,
        kind: JoinKind,
        right: Box<TableRef>,
        constraint: JoinConstraint,
        span: Span,
    },
    /// A parenthesised join.
    Nested(Box<TableRef>, Span),
    /// `FROM` with nothing (or something unreadable) after it.
    Missing(Span),
}

impl TableRef {
    pub fn span(&self) -> Span {
        match self {
            TableRef::Table { span, .. }
            | TableRef::Subquery { span, .. }
            | TableRef::Function { span, .. }
            | TableRef::Join { span, .. }
            | TableRef::Nested(_, span)
            | TableRef::Missing(span) => *span,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinKind {
    Inner,
    Left,
    Right,
    Full,
    Cross,
    /// `NATURAL ...` (the base kind is `Inner` unless `Left`/`Right`/`Full` is written).
    Natural,
    /// A comma between tables.
    Comma,
}

#[derive(Clone, Debug, PartialEq)]
pub enum JoinConstraint {
    On(Expr),
    Using(Vec<Ident>),
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrderItem {
    pub expr: Expr,
    pub desc: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
    Number(String),
    String(String),
    Null,
    Bool(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Column(ObjectName),
    Literal(Literal, Span),
    Param(String, Span),
    Unary {
        op: String,
        expr: Box<Expr>,
        span: Span,
    },
    Binary {
        left: Box<Expr>,
        op: String,
        right: Box<Expr>,
        span: Span,
    },
    /// `extra` holds the other expressions of the call: `FILTER (WHERE ...)`, the `OVER (...)`
    /// partition and order lists, `ORDER BY` inside an aggregate.
    Function {
        name: ObjectName,
        args: Vec<Expr>,
        distinct: bool,
        star: bool,
        over: bool,
        extra: Vec<Expr>,
        span: Span,
    },
    Cast {
        expr: Box<Expr>,
        ty: String,
        span: Span,
    },
    Case {
        operand: Option<Box<Expr>>,
        whens: Vec<(Expr, Expr)>,
        else_: Option<Box<Expr>>,
        span: Span,
    },
    Subquery(Box<Query>, Span),
    Exists(Box<Query>, Span),
    InList {
        expr: Box<Expr>,
        list: Vec<Expr>,
        negated: bool,
        span: Span,
    },
    InSubquery {
        expr: Box<Expr>,
        query: Box<Query>,
        negated: bool,
        span: Span,
    },
    Between {
        expr: Box<Expr>,
        low: Box<Expr>,
        high: Box<Expr>,
        negated: bool,
        span: Span,
    },
    IsNull {
        expr: Box<Expr>,
        negated: bool,
        span: Span,
    },
    Nested(Box<Expr>, Span),
    Tuple(Vec<Expr>, Span),
    /// `*` as an argument (`count(*)`).
    Star(Span),
    /// Something the parser skipped (an expression it does not model: `INTERVAL '1 day'`...).
    Raw(Span),
    /// Where an expression was needed and none was written.
    Error(Span),
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Column(n) => n.span,
            Expr::Literal(_, s)
            | Expr::Param(_, s)
            | Expr::Subquery(_, s)
            | Expr::Exists(_, s)
            | Expr::Nested(_, s)
            | Expr::Tuple(_, s)
            | Expr::Star(s)
            | Expr::Raw(s)
            | Expr::Error(s) => *s,
            Expr::Unary { span, .. }
            | Expr::Binary { span, .. }
            | Expr::Function { span, .. }
            | Expr::Cast { span, .. }
            | Expr::Case { span, .. }
            | Expr::InList { span, .. }
            | Expr::InSubquery { span, .. }
            | Expr::Between { span, .. }
            | Expr::IsNull { span, .. } => *span,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Insert {
    pub with: Option<With>,
    pub table: ObjectName,
    pub columns: Vec<Ident>,
    /// The `(` of the column list, when there is one.
    pub columns_span: Option<Span>,
    pub source: InsertSource,
    pub on_conflict: Option<OnConflict>,
    pub returning: Vec<SelectItem>,
    pub span: Span,
}

/// `ON CONFLICT ... DO ...` (PostgreSQL, SQLite) and `ON DUPLICATE KEY UPDATE` (MySQL).
#[derive(Clone, Debug, PartialEq)]
pub struct OnConflict {
    pub kind: ConflictKind,
    /// The conflict target's columns (`ON CONFLICT (id)`); empty for none or a constraint name.
    pub target: Vec<Ident>,
    /// The target's `WHERE` (a partial index).
    pub target_where: Option<Expr>,
    pub set: Vec<(ObjectName, Expr)>,
    pub where_: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    DoNothing,
    DoUpdate,
    DuplicateKeyUpdate,
}

/// `MERGE INTO target USING source ON cond WHEN ...`.
#[derive(Clone, Debug, PartialEq)]
pub struct Merge {
    pub target: TableRef,
    pub source: TableRef,
    pub on: Expr,
    pub clauses: Vec<MergeClause>,
    pub returning: Vec<SelectItem>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MergeClause {
    /// `WHEN MATCHED` (true) or `WHEN NOT MATCHED` (false).
    pub matched: bool,
    /// `NOT MATCHED BY SOURCE`.
    pub by_source: bool,
    pub condition: Option<Expr>,
    pub action: MergeAction,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MergeAction {
    Update(Vec<(ObjectName, Expr)>),
    Insert {
        columns: Vec<Ident>,
        values: Vec<Expr>,
    },
    Delete,
    DoNothing,
}

/// `ALTER TABLE name action[, action...]`.
#[derive(Clone, Debug, PartialEq)]
pub struct AlterTable {
    pub name: ObjectName,
    pub actions: Vec<AlterAction>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AlterAction {
    AddColumn(ColumnDef),
    DropColumn(Ident),
    RenameColumn {
        from: Ident,
        to: Ident,
    },
    RenameTable(Ident),
    /// `ALTER COLUMN c TYPE t / SET NOT NULL / DROP NOT NULL / SET DEFAULT`; MySQL's `MODIFY`.
    AlterColumn {
        column: Ident,
        ty: Option<String>,
        not_null: Option<bool>,
    },
    /// MySQL `CHANGE old definition`.
    ChangeColumn {
        from: Ident,
        def: ColumnDef,
    },
    /// `ADD CONSTRAINT ...`, `DROP CONSTRAINT ...` and the like: no effect on the columns.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InsertSource {
    Values(Vec<Vec<Expr>>),
    Query(Box<Query>),
    DefaultValues,
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub with: Option<With>,
    pub table: TableRef,
    pub set: Vec<(ObjectName, Expr)>,
    pub from: Vec<TableRef>,
    pub where_: Option<Expr>,
    pub returning: Vec<SelectItem>,
    pub set_kw: Option<Span>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Delete {
    pub with: Option<With>,
    pub table: TableRef,
    pub using: Vec<TableRef>,
    pub where_: Option<Expr>,
    pub returning: Vec<SelectItem>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateTable {
    pub name: ObjectName,
    pub if_not_exists: bool,
    pub columns: Vec<ColumnDef>,
    pub constraints: Vec<TableConstraint>,
    pub as_query: Option<Box<Query>>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnDef {
    pub name: Ident,
    /// The declared type as written (`varchar(40)`, `timestamp with time zone`).
    pub ty: String,
    pub not_null: bool,
    pub primary_key: bool,
    pub unique: bool,
    pub default: Option<Expr>,
    /// `REFERENCES t(c)`.
    pub references: Option<(ObjectName, Vec<Ident>)>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TableConstraint {
    PrimaryKey(Vec<Ident>),
    Unique(Vec<Ident>),
    ForeignKey {
        columns: Vec<Ident>,
        table: ObjectName,
        ref_columns: Vec<Ident>,
    },
    Check(Expr),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateIndex {
    pub name: Option<Ident>,
    pub table: ObjectName,
    pub columns: Vec<Ident>,
    pub unique: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateView {
    pub name: ObjectName,
    pub columns: Vec<Ident>,
    pub query: Option<Box<Query>>,
    pub span: Span,
}

/// A parsed script.
#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    pub statements: Vec<ParsedStatement>,
}

impl Script {
    /// The statement whose text (up to its `;`) holds `offset`, or the one the caret follows.
    pub fn statement_at(&self, offset: usize) -> Option<&ParsedStatement> {
        self.statements
            .iter()
            .find(|s| s.span.touches(offset) || s.terminator.is_some_and(|t| t.start == offset))
            .or_else(|| self.statements.iter().rev().find(|s| s.span.end <= offset))
    }

    pub fn errors(&self) -> impl Iterator<Item = &ParseError> {
        self.statements.iter().flat_map(|s| s.errors.iter())
    }
}
