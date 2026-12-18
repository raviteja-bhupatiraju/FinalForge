//! Name resolution: binds the tables, aliases, common table expressions and columns of a
//! statement to a database [`Schema`].  One walk over the tree produces an [`Analysis`] that
//! completion, the inspections, go to definition, find usages and rename all read.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ccl::db::schema::{ColumnInfo, Schema, TableInfo, TableKind};

use super::ast::*;
use super::dialect::Dialect;

/// A schema with a name index and the dialect: what the tools query.
pub struct Catalog<'a> {
    schema: &'a Schema,
    dialect: Dialect,
    by_qualified: HashMap<String, usize>,
    by_name: HashMap<String, usize>,
}

impl<'a> Catalog<'a> {
    pub fn new(schema: &'a Schema, dialect: Dialect) -> Catalog<'a> {
        let mut by_qualified = HashMap::with_capacity(schema.tables.len());
        let mut by_name = HashMap::with_capacity(schema.tables.len());
        for (i, t) in schema.tables.iter().enumerate() {
            by_qualified
                .entry(t.qualified_name().to_lowercase())
                .or_insert(i);
            by_name.entry(t.name.to_lowercase()).or_insert(i);
        }
        Catalog {
            schema,
            dialect,
            by_qualified,
            by_name,
        }
    }

    pub fn schema(&self) -> &'a Schema {
        self.schema
    }

    pub fn dialect(&self) -> Dialect {
        self.dialect
    }

    /// The index of table `name` (`schema.name` or `name`).
    pub fn find(&self, name: &str) -> Option<usize> {
        let l = name.to_lowercase();
        self.by_qualified
            .get(&l)
            .or_else(|| self.by_name.get(&l))
            .copied()
    }

    /// The schemas (PostgreSQL schemas, MySQL databases) the tables are in.
    pub fn schema_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .schema
            .tables
            .iter()
            .map(|t| t.schema.clone())
            .filter(|s| !s.is_empty())
            .collect();
        v.sort();
        v.dedup();
        v
    }
}

/// Which table a name resolved to: one of the catalog's, or one the script created.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TableKey {
    Catalog(usize),
    Script(usize),
}

/// A column of a source (a table, a CTE, a subquery).
#[derive(Clone, Debug, PartialEq)]
pub struct ColInfo {
    pub name: String,
    /// The declared type as the database says it ("" when not known).
    pub ty: String,
    /// The table column it is, when it is one.
    pub origin: Option<(TableKey, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Table(TableKey),
    Cte(usize),
    Subquery,
    /// A table function or a table the catalog does not know: its columns cannot be checked.
    Opaque,
}

/// A table-like thing a query reads from.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceInfo {
    /// The name the query uses for it: the alias, else the table name.
    pub alias: String,
    /// The underlying table or CTE name.
    pub name: String,
    pub kind: SourceKind,
    pub columns: Vec<ColInfo>,
    pub span: Span,
    pub alias_span: Option<Span>,
    pub name_span: Span,
}

impl SourceInfo {
    fn column(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
    }
    pub fn is_opaque(&self) -> bool {
        self.kind == SourceKind::Opaque
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    Select,
    Insert,
    Update,
    Delete,
    /// Where nothing can be read (a VALUES list, the ORDER BY of a set operation).
    Empty,
}

#[derive(Clone, Debug)]
pub struct ScopeInfo {
    pub span: Span,
    pub parent: Option<usize>,
    pub kind: ScopeKind,
    pub sources: Vec<SourceInfo>,
    /// The aliases and names of the select list: ORDER BY and HAVING may use them.
    pub outputs: Vec<ColInfo>,
    /// Whether columns that no source has should not be reported (the scope is not fully known).
    pub lenient: bool,
    /// The select (for the select list / FROM / WHERE positions), its keyword spans.
    pub select_kw: Option<Span>,
    pub from_kw: Option<Span>,
    pub items_end: usize,
    pub joins: Vec<JoinInfo>,
    /// A subquery whose closing parenthesis is written (the blanks after the statement are not in it).
    pub closed: bool,
    /// The sources (indexes) each top-level FROM item (a comma-separated entry) adds: `(first, last + 1)`.
    pub from_items: Vec<(usize, usize)>,
    /// First source of every FROM item that no WHERE condition connects to the items before it
    /// (`FROM a, b WHERE a.x = 1`: an unintended cross product).
    pub cartesian: Vec<usize>,
}

/// A join between sources of a scope.
#[derive(Clone, Debug)]
pub struct JoinInfo {
    pub span: Span,
    pub kind: JoinKind,
    pub has_condition: bool,
    /// The columns of a USING list (merged: not ambiguous afterwards); NATURAL merges all.
    pub using: Vec<String>,
    pub natural: bool,
    /// Indexes into the scope's sources: the right side's source, and the sources to its left.
    pub right: usize,
    pub left: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TableRes {
    Table(TableKey),
    Cte(usize),
    Unknown,
}

/// A table named in the statement.
#[derive(Clone, Debug)]
pub struct TableUse {
    /// The whole path as written.
    pub span: Span,
    /// The last part: the table's own name.
    pub name_span: Span,
    pub name: String,
    pub qualified: String,
    pub res: TableRes,
    pub scope: usize,
    /// A table that is created or dropped here, not read.
    pub is_ddl: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ColumnRes {
    /// The column of source `source` of scope `scope`.
    Source {
        scope: usize,
        source: usize,
        column: usize,
    },
    /// A name of the select list.
    Alias,
    /// Several sources have it (indexes into the scope's sources).
    Ambiguous(Vec<usize>),
    /// A source whose columns are not known: no error.
    Opaque,
    /// `t.*`.
    Wildcard { scope: usize, source: usize },
    /// A table qualifier or column no source has.
    Unknown,
    /// The qualifier names no source of the query.
    UnknownQualifier,
}

/// A column named in the statement.
#[derive(Clone, Debug)]
pub struct ColumnUse {
    pub span: Span,
    pub name_span: Span,
    pub name: String,
    pub qualifier: Option<String>,
    pub qualifier_span: Option<Span>,
    pub res: ColumnRes,
    pub scope: usize,
}

#[derive(Clone, Debug)]
pub struct CteDef {
    pub name: String,
    pub name_span: Span,
    pub span: Span,
    pub columns: Vec<ColInfo>,
    pub uses: usize,
    pub scope: usize,
    /// The spans of all the CTEs of the WITH clause (this one among them) and of the clause.
    pub siblings: Vec<Span>,
    pub with_span: Span,
    /// The columns are not known (a data-modifying CTE).
    pub opaque: bool,
}

/// What the walk found.
#[derive(Clone, Debug, Default)]
pub struct Analysis {
    pub scopes: Vec<ScopeInfo>,
    pub tables: Vec<TableUse>,
    pub columns: Vec<ColumnUse>,
    pub ctes: Vec<CteDef>,
    /// Tables created by the script before (and by) this statement.
    pub script_tables: Rc<Vec<TableInfo>>,
    /// The statement's span.
    pub span: Span,
    /// The kind of statement (a `SELECT * ...` in a view is worth a hint).
    pub in_view: bool,
    /// Wildcards: `(span, scope)` of every `*` of a select list.
    pub wildcards: Vec<(Span, usize)>,
    /// UPDATE/DELETE statements without a WHERE: `(statement keyword span, kind)`.
    pub unfiltered: Vec<(Span, &'static str)>,
}

impl Analysis {
    /// The table a key names.
    pub fn table<'a>(&'a self, cat: &'a Catalog<'_>, key: TableKey) -> &'a TableInfo {
        match key {
            TableKey::Catalog(i) => &cat.schema.tables[i],
            TableKey::Script(i) => &self.script_tables[i],
        }
    }

    /// The innermost scope holding `offset` (a caret touching its span).  When none does (the
    /// caret is in the blanks after the statement's last word) the innermost one that started
    /// before it and runs to the end of the statement.
    pub fn scope_at(&self, offset: usize) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, s) in self.scopes.iter().enumerate() {
            let inside = s.span.touches(offset)
                || (!s.closed && s.span.start <= offset && s.span.end >= self.span.end);
            if inside
                && best.is_none_or(|b| {
                    self.scopes[b].span.start <= s.span.start
                        && self.scopes[b].span.len() >= s.span.len()
                })
            {
                best = Some(i);
            }
        }
        best
    }

    /// The scope chain from `scope` outwards.
    pub fn chain(&self, scope: usize) -> Vec<usize> {
        let mut out = vec![scope];
        let mut cur = scope;
        while let Some(p) = self.scopes[cur].parent {
            out.push(p);
            cur = p;
        }
        out
    }
}

/// Resolves `stmt` (the `index`-th statement of `script`; the tables earlier statements create
/// are known to it).
pub fn analyze_statement(cat: &Catalog<'_>, script: &Script, index: usize) -> Analysis {
    let mut a = Analyzer::new(cat);
    for st in &script.statements[..index] {
        a.learn(&st.stmt);
    }
    let st = &script.statements[index];
    a.an.span = st.span;
    a.statement(&st.stmt, st.span);
    a.finish()
}

/// Resolves every statement of `script`, each knowing the tables the ones before it create.
pub fn analyze_script(cat: &Catalog<'_>, script: &Script) -> Vec<Analysis> {
    let mut a = Analyzer::new(cat);
    let mut out = Vec::with_capacity(script.statements.len());
    for st in &script.statements {
        a.an.span = st.span;
        a.statement(&st.stmt, st.span);
        let tables = Rc::clone(&a.an.script_tables);
        out.push(std::mem::replace(
            &mut a.an,
            Analysis {
                script_tables: tables,
                ..Analysis::default()
            },
        ));
        a.learn(&st.stmt);
    }
    out
}

/// Resolves a lone statement.
pub fn analyze(cat: &Catalog<'_>, stmt: &ParsedStatement) -> Analysis {
    let mut a = Analyzer::new(cat);
    a.an.span = stmt.span;
    a.statement(&stmt.stmt, stmt.span);
    a.finish()
}

struct CteBinding {
    name: String,
    def: usize,
}

struct Analyzer<'c, 'a> {
    cat: &'c Catalog<'a>,
    an: Analysis,
    /// Tables dropped by earlier statements of the script.
    dropped: HashSet<String>,
    ctes: Vec<Vec<CteBinding>>,
}

impl<'c, 'a> Analyzer<'c, 'a> {
    fn new(cat: &'c Catalog<'a>) -> Self {
        Analyzer {
            cat,
            an: Analysis::default(),
            dropped: HashSet::new(),
            ctes: Vec::new(),
        }
    }

    fn finish(self) -> Analysis {
        self.an
    }

    /// What an earlier statement of the script did to the schema.
    fn learn(&mut self, stmt: &Statement) {
        match stmt {
            Statement::CreateTable(ct) if !ct.name.is_empty() => {
                let mut t = TableInfo {
                    schema: if ct.name.parts.len() > 1 {
                        ct.name.parts[ct.name.parts.len() - 2].name.clone()
                    } else {
                        String::new()
                    },
                    name: ct.name.last().map(|n| n.name.clone()).unwrap_or_default(),
                    ..TableInfo::default()
                };
                for c in &ct.columns {
                    t.columns.push(ColumnInfo {
                        name: c.name.name.clone(),
                        data_type: c.ty.clone(),
                        kind: ccl::db::schema::kind_of_type(&c.ty),
                        nullable: !c.not_null,
                        default: None,
                        auto_increment: false,
                    });
                    if c.primary_key {
                        t.primary_key.push(c.name.name.clone());
                    }
                    if let Some((rt, rc)) = &c.references {
                        t.foreign_keys.push(ccl::db::schema::ForeignKey {
                            columns: vec![c.name.name.clone()],
                            ref_table: rt.last().map(|n| n.name.clone()).unwrap_or_default(),
                            ref_schema: if rt.parts.len() > 1 {
                                rt.parts[rt.parts.len() - 2].name.clone()
                            } else {
                                String::new()
                            },
                            ref_columns: rc.iter().map(|i| i.name.clone()).collect(),
                            ..Default::default()
                        });
                    }
                }
                for c in &ct.constraints {
                    match c {
                        TableConstraint::PrimaryKey(cols) => {
                            t.primary_key = cols.iter().map(|i| i.name.clone()).collect()
                        }
                        TableConstraint::ForeignKey {
                            columns,
                            table,
                            ref_columns,
                        } => t.foreign_keys.push(ccl::db::schema::ForeignKey {
                            columns: columns.iter().map(|i| i.name.clone()).collect(),
                            ref_table: table.last().map(|n| n.name.clone()).unwrap_or_default(),
                            ref_schema: if table.parts.len() > 1 {
                                table.parts[table.parts.len() - 2].name.clone()
                            } else {
                                String::new()
                            },
                            ref_columns: ref_columns.iter().map(|i| i.name.clone()).collect(),
                            ..Default::default()
                        }),
                        _ => {}
                    }
                }
                if let Some(q) = &ct.as_query {
                    // CREATE TABLE ... AS SELECT: its columns are the query's.
                    let cols = self.outputs_of(q);
                    for c in cols {
                        t.columns.push(ColumnInfo {
                            name: c.name,
                            data_type: c.ty.clone(),
                            kind: ccl::db::schema::kind_of_type(&c.ty),
                            nullable: true,
                            default: None,
                            auto_increment: false,
                        });
                    }
                }
                self.dropped.remove(&t.name.to_lowercase());
                Rc::make_mut(&mut self.an.script_tables).push(t);
            }
            Statement::CreateView(cv) if !cv.name.is_empty() => {
                let mut cols: Vec<ColInfo> = cv
                    .columns
                    .iter()
                    .map(|c| ColInfo {
                        name: c.name.clone(),
                        ty: String::new(),
                        origin: None,
                    })
                    .collect();
                if cols.is_empty()
                    && let Some(q) = &cv.query
                {
                    cols = self.outputs_of(q);
                }
                let t = TableInfo {
                    schema: if cv.name.parts.len() > 1 {
                        cv.name.parts[cv.name.parts.len() - 2].name.clone()
                    } else {
                        String::new()
                    },
                    name: cv.name.last().map(|n| n.name.clone()).unwrap_or_default(),
                    kind: TableKind::View,
                    columns: cols
                        .into_iter()
                        .map(|c| ColumnInfo {
                            kind: ccl::db::schema::kind_of_type(&c.ty),
                            name: c.name,
                            data_type: c.ty,
                            nullable: true,
                            default: None,
                            auto_increment: false,
                        })
                        .collect(),
                    ..TableInfo::default()
                };
                self.dropped.remove(&t.name.to_lowercase());
                Rc::make_mut(&mut self.an.script_tables).push(t);
            }
            Statement::AlterTable(at) if !at.name.is_empty() => self.learn_alter(at),
            Statement::Other {
                keyword,
                target: Some(t),
            } if keyword.starts_with("DROP") => {
                if let Some(n) = t.last() {
                    let l = n.name.to_lowercase();
                    Rc::make_mut(&mut self.an.script_tables)
                        .retain(|x| !x.name.eq_ignore_ascii_case(&l));
                    self.dropped.insert(l);
                }
            }
            _ => {}
        }
    }

    /// What an ALTER TABLE does to the table, for the statements after it.
    fn learn_alter(&mut self, at: &AlterTable) {
        let Some(key) = self.find_table(&at.name) else {
            return;
        };
        let old = self.table_info(key).clone();
        let mut t = old.clone();
        let renamed = |list: &mut Vec<String>, from: &str, to: &str| {
            for c in list.iter_mut() {
                if c.eq_ignore_ascii_case(from) {
                    *c = to.to_string();
                }
            }
        };
        for action in &at.actions {
            match action {
                AlterAction::AddColumn(def) => {
                    t.columns
                        .retain(|c| !c.name.eq_ignore_ascii_case(&def.name.name));
                    t.columns.push(ColumnInfo {
                        name: def.name.name.clone(),
                        data_type: def.ty.clone(),
                        kind: ccl::db::schema::kind_of_type(&def.ty),
                        nullable: !def.not_null,
                        default: None,
                        auto_increment: false,
                    });
                    if def.primary_key {
                        t.primary_key.push(def.name.name.clone());
                    }
                }
                AlterAction::DropColumn(c) => {
                    t.columns.retain(|x| !x.name.eq_ignore_ascii_case(&c.name));
                    t.primary_key.retain(|x| !x.eq_ignore_ascii_case(&c.name));
                    t.foreign_keys
                        .retain(|f| !f.columns.iter().any(|x| x.eq_ignore_ascii_case(&c.name)));
                }
                AlterAction::RenameColumn { from, to } => {
                    for c in t
                        .columns
                        .iter_mut()
                        .filter(|c| c.name.eq_ignore_ascii_case(&from.name))
                    {
                        c.name = to.name.clone();
                    }
                    renamed(&mut t.primary_key, &from.name, &to.name);
                    for f in &mut t.foreign_keys {
                        renamed(&mut f.columns, &from.name, &to.name);
                    }
                }
                AlterAction::RenameTable(n) => t.name = n.name.clone(),
                AlterAction::AlterColumn {
                    column,
                    ty,
                    not_null,
                } => {
                    if let Some(c) = t
                        .columns
                        .iter_mut()
                        .find(|c| c.name.eq_ignore_ascii_case(&column.name))
                    {
                        if let Some(ty) = ty.as_ref().filter(|x| !x.is_empty()) {
                            c.data_type = ty.clone();
                            c.kind = ccl::db::schema::kind_of_type(ty);
                        }
                        if let Some(nn) = not_null {
                            c.nullable = !nn;
                        }
                    }
                }
                AlterAction::ChangeColumn { from, def } => {
                    if let Some(c) = t
                        .columns
                        .iter_mut()
                        .find(|c| c.name.eq_ignore_ascii_case(&from.name))
                    {
                        c.name = def.name.name.clone();
                        c.data_type = def.ty.clone();
                        c.kind = ccl::db::schema::kind_of_type(&def.ty);
                        c.nullable = !def.not_null;
                    }
                    renamed(&mut t.primary_key, &from.name, &def.name.name);
                }
                AlterAction::Other => {}
            }
        }
        let tables = Rc::make_mut(&mut self.an.script_tables);
        match key {
            TableKey::Script(i) => tables[i] = t,
            TableKey::Catalog(_) => {
                if !old.name.eq_ignore_ascii_case(&t.name) {
                    self.dropped.insert(old.name.to_lowercase());
                }
                self.dropped.remove(&t.name.to_lowercase());
                tables.push(t);
            }
        }
    }

    /// The output columns of a query, resolved in a throwaway analysis.
    fn outputs_of(&mut self, q: &Query) -> Vec<ColInfo> {
        let saved_tables = self.an.tables.len();
        let saved_cols = self.an.columns.len();
        let saved_scopes = self.an.scopes.len();
        let saved_ctes = self.an.ctes.len();
        let out = self.query(q, None, None);
        self.an.tables.truncate(saved_tables);
        self.an.columns.truncate(saved_cols);
        self.an.scopes.truncate(saved_scopes);
        self.an.ctes.truncate(saved_ctes);
        out
    }

    // ---- lookups ------------------------------------------------------------------------

    fn find_table(&self, name: &ObjectName) -> Option<TableKey> {
        let last = name.last()?;
        let lname = last.name.to_lowercase();
        let qualified = name
            .parts
            .iter()
            .map(|p| p.name.to_lowercase())
            .collect::<Vec<_>>()
            .join(".");
        // Tables the script created win over the catalog's.
        for (i, t) in self.an.script_tables.iter().enumerate().rev() {
            if t.name.eq_ignore_ascii_case(&lname)
                && (name.parts.len() == 1
                    || t.schema.is_empty()
                    || t.qualified_name().eq_ignore_ascii_case(&qualified)
                    || t.schema
                        .eq_ignore_ascii_case(&name.parts[name.parts.len() - 2].name))
            {
                return Some(TableKey::Script(i));
            }
        }
        if self.dropped.contains(&lname) {
            return None;
        }
        self.cat
            .find(&qualified)
            .or_else(|| {
                if name.parts.len() > 1 {
                    self.cat.find(&format!(
                        "{}.{}",
                        name.parts[name.parts.len() - 2].name,
                        last.name
                    ))
                } else {
                    None
                }
            })
            .map(TableKey::Catalog)
    }

    fn table_info(&self, key: TableKey) -> &TableInfo {
        match key {
            TableKey::Catalog(i) => &self.cat.schema.tables[i],
            TableKey::Script(i) => &self.an.script_tables[i],
        }
    }

    fn columns_of_table(&self, key: TableKey) -> Vec<ColInfo> {
        self.table_info(key)
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| ColInfo {
                name: c.name.clone(),
                ty: c.data_type.clone(),
                origin: Some((key, i)),
            })
            .collect()
    }

    fn find_cte(&self, name: &str) -> Option<usize> {
        for frame in self.ctes.iter().rev() {
            for b in frame.iter().rev() {
                if b.name.eq_ignore_ascii_case(name) {
                    return Some(b.def);
                }
            }
        }
        None
    }

    fn new_scope(&mut self, span: Span, parent: Option<usize>, kind: ScopeKind) -> usize {
        self.an.scopes.push(ScopeInfo {
            span,
            parent,
            kind,
            sources: Vec::new(),
            outputs: Vec::new(),
            lenient: false,
            select_kw: None,
            from_kw: None,
            items_end: span.start,
            joins: Vec::new(),
            closed: false,
            from_items: Vec::new(),
            cartesian: Vec::new(),
        });
        self.an.scopes.len() - 1
    }

    // ---- statements ---------------------------------------------------------------------

    fn statement(&mut self, stmt: &Statement, span: Span) {
        match stmt {
            Statement::Query(q) => {
                self.query(q, None, None);
            }
            Statement::Explain(inner) => self.statement(inner, span),
            Statement::Insert(i) => self.insert(i, span),
            Statement::Merge(m) => self.merge(m, span),
            Statement::AlterTable(at) => self.alter_table(at, span),
            Statement::Update(u) => self.update(u, span),
            Statement::Delete(d) => self.delete(d, span),
            Statement::CreateView(cv) => {
                self.an.in_view = true;
                let scope = self.new_scope(span, None, ScopeKind::Empty);
                self.table_use_ddl(&cv.name, scope);
                if let Some(q) = &cv.query {
                    self.query(q, None, None);
                }
            }
            Statement::CreateTable(ct) => {
                let scope = self.new_scope(span, None, ScopeKind::Empty);
                self.table_use_ddl(&ct.name, scope);
                let me = self.find_table(&ct.name);
                for c in &ct.columns {
                    if let Some((rt, rc)) = &c.references {
                        self.table_use_named(rt, scope);
                        self.ref_columns(rt, rc, scope);
                    }
                }
                for c in &ct.constraints {
                    match c {
                        TableConstraint::ForeignKey {
                            table, ref_columns, ..
                        } => {
                            self.table_use_named(table, scope);
                            self.ref_columns(table, ref_columns, scope);
                        }
                        TableConstraint::PrimaryKey(cols) | TableConstraint::Unique(cols) => {
                            if let Some(key) = me {
                                self.cols_of_table(cols, key, scope);
                            }
                        }
                        TableConstraint::Check(_) => {}
                    }
                }
                if let Some(q) = &ct.as_query {
                    self.query(q, None, None);
                }
            }
            Statement::CreateIndex(ci) => {
                let scope = self.new_scope(span, None, ScopeKind::Empty);
                self.table_use_named(&ci.table, scope);
                if let Some(key) = self.find_table(&ci.table) {
                    self.cols_of_table(&ci.columns, key, scope);
                }
            }
            Statement::Other {
                target: Some(t),
                keyword,
            } => {
                let scope = self.new_scope(span, None, ScopeKind::Empty);
                self.table_use_ddl(t, scope);
                let _ = keyword;
            }
            _ => {
                self.new_scope(span, None, ScopeKind::Empty);
            }
        }
    }

    /// Columns of `key` named in a list (index columns, key columns).
    fn cols_of_table(&mut self, cols: &[Ident], key: TableKey, scope: usize) {
        let columns = self.columns_of_table(key);
        let src = SourceInfo {
            alias: String::new(),
            name: String::new(),
            kind: SourceKind::Table(key),
            columns,
            span: Span::default(),
            alias_span: None,
            name_span: Span::default(),
        };
        self.an.scopes[scope].sources.push(src);
        let si = self.an.scopes[scope].sources.len() - 1;
        for c in cols {
            let res = match self.an.scopes[scope].sources[si].column(&c.name) {
                Some(ci) => ColumnRes::Source {
                    scope,
                    source: si,
                    column: ci,
                },
                None => ColumnRes::Unknown,
            };
            self.an.columns.push(ColumnUse {
                span: c.span,
                name_span: c.span,
                name: c.name.clone(),
                qualifier: None,
                qualifier_span: None,
                res,
                scope,
            });
        }
    }

    fn ref_columns(&mut self, table: &ObjectName, cols: &[Ident], scope: usize) {
        if let Some(key) = self.find_table(table) {
            let columns = self.columns_of_table(key);
            for c in cols {
                let si = self.an.scopes[scope].sources.len();
                let src = SourceInfo {
                    alias: String::new(),
                    name: String::new(),
                    kind: SourceKind::Table(key),
                    columns: columns.clone(),
                    span: Span::default(),
                    alias_span: None,
                    name_span: Span::default(),
                };
                let res = match src.column(&c.name) {
                    Some(ci) => ColumnRes::Source {
                        scope,
                        source: si,
                        column: ci,
                    },
                    None => ColumnRes::Unknown,
                };
                self.an.scopes[scope].sources.push(src);
                self.an.columns.push(ColumnUse {
                    span: c.span,
                    name_span: c.span,
                    name: c.name.clone(),
                    qualifier: None,
                    qualifier_span: None,
                    res,
                    scope,
                });
            }
        }
    }

    fn table_use_ddl(&mut self, name: &ObjectName, scope: usize) {
        if let Some(last) = name.last() {
            let res = self
                .find_table(name)
                .map_or(TableRes::Unknown, TableRes::Table);
            self.an.tables.push(TableUse {
                span: name.span,
                name_span: last.span,
                name: last.name.clone(),
                qualified: name.text(),
                res,
                scope,
                is_ddl: true,
            });
        }
    }

    fn table_use_named(&mut self, name: &ObjectName, scope: usize) -> TableRes {
        let Some(last) = name.last() else {
            return TableRes::Unknown;
        };
        let res = if name.parts.len() == 1 && self.find_cte(&last.name).is_some() {
            let def = self.find_cte(&last.name).unwrap();
            self.an.ctes[def].uses += 1;
            TableRes::Cte(def)
        } else {
            self.find_table(name)
                .map_or(TableRes::Unknown, TableRes::Table)
        };
        self.an.tables.push(TableUse {
            span: name.span,
            name_span: last.span,
            name: last.name.clone(),
            qualified: name.text(),
            res: res.clone(),
            scope,
            is_ddl: false,
        });
        res
    }

    fn with(&mut self, with: &With, parent: Option<usize>) {
        self.ctes.push(Vec::new());
        for cte in &with.ctes {
            // A recursive CTE sees itself: bind its name before reading its body.
            let def = self.an.ctes.len();
            self.an.ctes.push(CteDef {
                name: cte.name.name.clone(),
                name_span: cte.name.span,
                span: cte.span,
                columns: cte
                    .columns
                    .iter()
                    .map(|c| ColInfo {
                        name: c.name.clone(),
                        ty: String::new(),
                        origin: None,
                    })
                    .collect(),
                uses: 0,
                scope: parent.unwrap_or(0),
                siblings: with.ctes.iter().map(|c| c.span).collect(),
                with_span: with.span,
                opaque: false,
            });
            if with.recursive {
                self.ctes.last_mut().unwrap().push(CteBinding {
                    name: cte.name.name.clone(),
                    def,
                });
            }
            let outs = if let Some(st) = &cte.dml {
                // A data-modifying CTE: its statement is read; the columns it returns are known
                // only for an explicit column list.
                self.statement(st, cte.span);
                if let Some(s) = self.an.scopes.last_mut() {
                    s.lenient = true;
                }
                Vec::new()
            } else {
                self.query(&cte.query, parent, Some(cte.span))
            };
            if cte.dml.is_some() && self.an.ctes[def].columns.is_empty() {
                // Opaque: no column of it is reported as unknown (see `lenient`).
                self.an.ctes[def].opaque = true;
            }
            if self.an.ctes[def].columns.is_empty() {
                self.an.ctes[def].columns = outs;
            } else {
                // Explicit column names keep the types of the query's columns.
                let types: Vec<String> = outs.iter().map(|o| o.ty.clone()).collect();
                for (i, c) in self.an.ctes[def].columns.iter_mut().enumerate() {
                    if let Some(t) = types.get(i) {
                        c.ty = t.clone();
                    }
                }
            }
            if !with.recursive {
                self.ctes.last_mut().unwrap().push(CteBinding {
                    name: cte.name.name.clone(),
                    def,
                });
            }
        }
    }

    /// Reads a query; its CTEs are visible to it only.  `outer` widens the scope's span to the
    /// parentheses around it.
    fn query(&mut self, q: &Query, parent: Option<usize>, outer: Option<Span>) -> Vec<ColInfo> {
        let pushed = if let Some(w) = &q.with {
            self.with(w, parent);
            true
        } else {
            false
        };
        let (outs, scope) = self.set_expr(&q.body, parent, outer.unwrap_or(q.span), q.span);
        // ORDER BY / LIMIT: the select's own scope (so it sees the select list's names).
        let order_scope = match (&q.body, scope) {
            (SetExpr::Select(_), Some(s)) => s,
            _ => {
                let s = self.new_scope(q.span, parent, ScopeKind::Empty);
                self.an.scopes[s].outputs = outs.clone();
                self.an.scopes[s].lenient = true;
                s
            }
        };
        for o in &q.order_by {
            self.expr(&o.expr, order_scope, true);
        }
        if let Some(l) = &q.limit {
            self.expr(l, order_scope, false);
        }
        if let Some(l) = &q.offset {
            self.expr(l, order_scope, false);
        }
        if pushed {
            self.ctes.pop();
        }
        outs
    }

    /// Reads a set expression: its output columns and, for a plain select, its scope.
    fn set_expr(
        &mut self,
        body: &SetExpr,
        parent: Option<usize>,
        outer: Span,
        own: Span,
    ) -> (Vec<ColInfo>, Option<usize>) {
        match body {
            SetExpr::Select(sel) => {
                let (scope, outs) = self.select(
                    sel,
                    parent,
                    if outer.len() >= own.len() { outer } else { own },
                    outer.end > own.end,
                );
                (outs, Some(scope))
            }
            SetExpr::SetOp { left, right, .. } => {
                let (l, _) = self.set_expr(left, parent, outer, own);
                self.set_expr(right, parent, outer, own);
                (l, None)
            }
            SetExpr::Nested(q) => (self.query(q, parent, Some(q.span)), None),
            SetExpr::Values(rows, span) => {
                let scope = self.new_scope(*span, parent, ScopeKind::Empty);
                for r in rows {
                    for e in r {
                        self.expr(e, scope, false);
                    }
                }
                let n = rows.first().map_or(0, Vec::len);
                (
                    (1..=n)
                        .map(|i| ColInfo {
                            name: format!("column{i}"),
                            ty: String::new(),
                            origin: None,
                        })
                        .collect(),
                    None,
                )
            }
        }
    }

    fn select(
        &mut self,
        sel: &Select,
        parent: Option<usize>,
        span: Span,
        closed: bool,
    ) -> (usize, Vec<ColInfo>) {
        let scope = self.new_scope(
            Span::new(span.start.min(sel.span.start), span.end.max(sel.span.end)),
            parent,
            ScopeKind::Select,
        );
        self.an.scopes[scope].closed = closed;
        self.an.scopes[scope].select_kw = Some(sel.select_kw);
        self.an.scopes[scope].from_kw = sel.from_kw;
        self.an.scopes[scope].items_end = sel.items_end;
        let mut on_exprs: Vec<&Expr> = Vec::new();
        for r in &sel.from {
            let first = self.an.scopes[scope].sources.len();
            self.table_ref(r, scope, parent, &mut on_exprs);
            let last = self.an.scopes[scope].sources.len();
            self.an.scopes[scope].from_items.push((first, last));
        }
        // The select list.
        let mut outs: Vec<ColInfo> = Vec::new();
        for item in &sel.items {
            match item {
                SelectItem::Wildcard(sp) => {
                    self.an.wildcards.push((*sp, scope));
                    for s in &self.an.scopes[scope].sources {
                        outs.extend(s.columns.iter().cloned());
                    }
                    if self.an.scopes[scope]
                        .sources
                        .iter()
                        .any(SourceInfo::is_opaque)
                    {
                        self.an.scopes[scope].lenient = true;
                    }
                }
                SelectItem::QualifiedWildcard(name, sp) => {
                    self.an.wildcards.push((*sp, scope));
                    let q = name.last().map(|n| n.name.clone()).unwrap_or_default();
                    let found = self.an.scopes[scope]
                        .sources
                        .iter()
                        .position(|s| s.alias.eq_ignore_ascii_case(&q));
                    let (res, qspan) = (
                        match found {
                            Some(si) => {
                                outs.extend(
                                    self.an.scopes[scope].sources[si].columns.iter().cloned(),
                                );
                                if self.an.scopes[scope].sources[si].is_opaque() {
                                    self.an.scopes[scope].lenient = true;
                                }
                                ColumnRes::Wildcard { scope, source: si }
                            }
                            None => ColumnRes::UnknownQualifier,
                        },
                        name.last().map_or(name.span, |n| n.span),
                    );
                    self.an.columns.push(ColumnUse {
                        span: *sp,
                        name_span: Span::new(sp.end - 1, sp.end),
                        name: "*".into(),
                        qualifier: Some(q),
                        qualifier_span: Some(qspan),
                        res,
                        scope,
                    });
                }
                SelectItem::Expr { expr, alias, .. } => {
                    self.expr(expr, scope, false);
                    let (name, ty) = match (alias, expr) {
                        (Some(a), e) => (a.name.clone(), self.type_of(e, scope)),
                        (None, Expr::Column(n)) => (
                            n.last().map(|l| l.name.clone()).unwrap_or_default(),
                            self.type_of(expr, scope),
                        ),
                        (None, Expr::Function { name, .. }) => (
                            name.last()
                                .map(|l| l.name.to_lowercase())
                                .unwrap_or_default(),
                            String::new(),
                        ),
                        _ => ("?column?".to_string(), String::new()),
                    };
                    let origin = match expr {
                        Expr::Column(n) => self.column_origin(n, scope),
                        _ => None,
                    };
                    outs.push(ColInfo { name, ty, origin });
                }
            }
        }
        self.an.scopes[scope].outputs = outs.clone();
        // The other clauses (their names see the select list's).
        if let Some(w) = &sel.where_ {
            self.expr(
                w,
                scope,
                matches!(
                    self.cat.dialect,
                    Dialect::Sqlite | Dialect::MySql | Dialect::DuckDb
                ),
            );
        }
        self.find_cartesian(sel, scope);
        for g in &sel.group_by {
            self.expr(g, scope, true);
        }
        if let Some(h) = &sel.having {
            self.expr(h, scope, true);
        }
        if let Some(q) = &sel.qualify {
            self.expr(q, scope, true);
        }
        for e in on_exprs {
            self.expr(e, scope, false);
        }
        (scope, outs)
    }

    /// FROM items (comma-separated) that no condition of the WHERE connects to the ones before them.
    fn find_cartesian(&mut self, sel: &Select, scope: usize) {
        let items = self.an.scopes[scope].from_items.clone();
        if items.len() < 2 || self.an.scopes[scope].lenient {
            return;
        }
        // Union-find over the items, joined by comparisons of columns of two items.
        let mut parent: Vec<usize> = (0..items.len()).collect();
        fn root(p: &mut [usize], mut i: usize) -> usize {
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        let item_of = |source: usize| items.iter().position(|(a, b)| source >= *a && source < *b);
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        if let Some(w) = &sel.where_ {
            self.connections(w, scope, &item_of, &mut pairs);
        }
        for (a, b) in pairs {
            let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
            if ra != rb {
                parent[ra] = rb;
            }
        }
        let first_root = root(&mut parent, 0);
        for i in 1..items.len() {
            if root(&mut parent, i) != first_root && items[i].1 > items[i].0 {
                self.an.scopes[scope].cartesian.push(items[i].0);
                // Report each disconnected group once.
                let r = root(&mut parent, i);
                for j in i + 1..items.len() {
                    if root(&mut parent, j) == r {
                        parent[j] = first_root;
                    }
                }
            }
        }
    }

    /// The pairs of FROM items a condition ties together: `a.x = b.y` (any comparison between
    /// columns of two different items), looking through AND / OR / NOT / parentheses.
    fn connections(
        &self,
        e: &Expr,
        scope: usize,
        item_of: &dyn Fn(usize) -> Option<usize>,
        out: &mut Vec<(usize, usize)>,
    ) {
        match e {
            Expr::Binary {
                left, op, right, ..
            } => {
                if matches!(op.as_str(), "AND" | "OR") {
                    self.connections(left, scope, item_of, out);
                    self.connections(right, scope, item_of, out);
                } else {
                    let (mut l, mut r) = (Vec::new(), Vec::new());
                    self.items_of(left, scope, item_of, &mut l);
                    self.items_of(right, scope, item_of, &mut r);
                    for a in &l {
                        for b in &r {
                            if a != b {
                                out.push((*a, *b));
                            }
                        }
                    }
                }
            }
            Expr::Nested(x, _) | Expr::Unary { expr: x, .. } => {
                self.connections(x, scope, item_of, out)
            }
            Expr::Between {
                expr, low, high, ..
            } => {
                for part in [low, high] {
                    let (mut l, mut r) = (Vec::new(), Vec::new());
                    self.items_of(expr, scope, item_of, &mut l);
                    self.items_of(part, scope, item_of, &mut r);
                    for a in &l {
                        for b in &r {
                            if a != b {
                                out.push((*a, *b));
                            }
                        }
                    }
                }
            }
            Expr::InSubquery { expr, .. } | Expr::InList { expr, .. } => {
                let _ = expr;
            }
            _ => {}
        }
    }

    /// The FROM items whose columns an expression uses.
    fn items_of(
        &self,
        e: &Expr,
        scope: usize,
        item_of: &dyn Fn(usize) -> Option<usize>,
        out: &mut Vec<usize>,
    ) {
        match e {
            Expr::Column(n) => {
                if let Some(u) = self
                    .an
                    .columns
                    .iter()
                    .rev()
                    .find(|c| c.span == n.span && c.scope == scope)
                    && let ColumnRes::Source {
                        scope: s, source, ..
                    } = u.res
                    && s == scope
                    && let Some(i) = item_of(source)
                    && !out.contains(&i)
                {
                    out.push(i);
                }
            }
            Expr::Binary { left, right, .. } => {
                self.items_of(left, scope, item_of, out);
                self.items_of(right, scope, item_of, out);
            }
            Expr::Unary { expr, .. }
            | Expr::Cast { expr, .. }
            | Expr::Nested(expr, _)
            | Expr::IsNull { expr, .. } => self.items_of(expr, scope, item_of, out),
            Expr::Function { args, extra, .. } => {
                for a in args.iter().chain(extra) {
                    self.items_of(a, scope, item_of, out);
                }
            }
            Expr::Case {
                operand,
                whens,
                else_,
                ..
            } => {
                for x in operand
                    .iter()
                    .map(|b| &**b)
                    .chain(whens.iter().flat_map(|(c, r)| [c, r]))
                    .chain(else_.iter().map(|b| &**b))
                {
                    self.items_of(x, scope, item_of, out);
                }
            }
            Expr::Tuple(items, _) => {
                for x in items {
                    self.items_of(x, scope, item_of, out);
                }
            }
            _ => {}
        }
    }

    fn table_ref<'e>(
        &mut self,
        r: &'e TableRef,
        scope: usize,
        outer: Option<usize>,
        on_exprs: &mut Vec<&'e Expr>,
    ) {
        match r {
            TableRef::Table { name, .. } if name.dangling => {
                // `schema.|`: a cue for completion, not a table.
                self.an.scopes[scope].lenient = true;
            }
            TableRef::Table { name, alias, span } => {
                let res = self.table_use_named(name, scope);
                let last = name.last().map(|l| l.name.clone()).unwrap_or_default();
                let (kind, columns) = match &res {
                    TableRes::Table(k) => (SourceKind::Table(*k), self.columns_of_table(*k)),
                    TableRes::Cte(d) if self.an.ctes[*d].opaque => (SourceKind::Opaque, Vec::new()),
                    TableRes::Cte(d) => (SourceKind::Cte(*d), self.an.ctes[*d].columns.clone()),
                    TableRes::Unknown => (SourceKind::Opaque, Vec::new()),
                };
                if kind == SourceKind::Opaque {
                    self.an.scopes[scope].lenient = true;
                }
                self.an.scopes[scope].sources.push(SourceInfo {
                    alias: alias
                        .as_ref()
                        .map_or_else(|| last.clone(), |a| a.name.clone()),
                    name: last,
                    kind,
                    columns,
                    span: *span,
                    alias_span: alias.as_ref().map(|a| a.span),
                    name_span: name.last().map_or(name.span, |l| l.span),
                });
            }
            TableRef::Subquery {
                query,
                alias,
                lateral,
                span,
            } => {
                let p = if *lateral { Some(scope) } else { outer };
                let outs = self.query(query, p, Some(*span));
                self.an.scopes[scope].sources.push(SourceInfo {
                    alias: alias.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
                    name: String::new(),
                    kind: SourceKind::Subquery,
                    columns: outs,
                    span: *span,
                    alias_span: alias.as_ref().map(|a| a.span),
                    name_span: *span,
                });
            }
            TableRef::Function {
                name,
                args,
                alias,
                span,
            } => {
                for a in args {
                    self.expr(a, scope, false);
                }
                self.an.scopes[scope].lenient = true;
                let n = name.last().map(|l| l.name.clone()).unwrap_or_default();
                self.an.scopes[scope].sources.push(SourceInfo {
                    alias: alias.as_ref().map_or_else(|| n.clone(), |a| a.name.clone()),
                    name: n,
                    kind: SourceKind::Opaque,
                    columns: Vec::new(),
                    span: *span,
                    alias_span: alias.as_ref().map(|a| a.span),
                    name_span: name.span,
                });
            }
            TableRef::Join {
                left,
                kind,
                right,
                constraint,
                span,
            } => {
                let before = self.an.scopes[scope].sources.len();
                self.table_ref(left, scope, outer, on_exprs);
                let mid = self.an.scopes[scope].sources.len();
                self.table_ref(right, scope, outer, on_exprs);
                let after = self.an.scopes[scope].sources.len();
                let has = match constraint {
                    JoinConstraint::On(e) => {
                        on_exprs.push(e);
                        true
                    }
                    JoinConstraint::Using(cols) => {
                        for c in cols {
                            // The column must be in a source on each side.
                            let in_left = (before..mid).any(|i| {
                                self.an.scopes[scope].sources[i].column(&c.name).is_some()
                                    || self.an.scopes[scope].sources[i].is_opaque()
                            });
                            let in_right = (mid..after).any(|i| {
                                self.an.scopes[scope].sources[i].column(&c.name).is_some()
                                    || self.an.scopes[scope].sources[i].is_opaque()
                            });
                            let res = if in_left && in_right {
                                ColumnRes::Opaque
                            } else {
                                ColumnRes::Unknown
                            };
                            self.an.columns.push(ColumnUse {
                                span: c.span,
                                name_span: c.span,
                                name: c.name.clone(),
                                qualifier: None,
                                qualifier_span: None,
                                res,
                                scope,
                            });
                        }
                        true
                    }
                    JoinConstraint::None => matches!(kind, JoinKind::Natural | JoinKind::Cross),
                };
                if after > mid {
                    let using = match constraint {
                        JoinConstraint::Using(cols) => {
                            cols.iter().map(|c| c.name.to_lowercase()).collect()
                        }
                        _ => Vec::new(),
                    };
                    self.an.scopes[scope].joins.push(JoinInfo {
                        span: *span,
                        kind: *kind,
                        has_condition: has,
                        using,
                        natural: *kind == JoinKind::Natural,
                        right: after - 1,
                        left: (before..mid).collect(),
                    });
                }
            }
            TableRef::Nested(inner, _) => self.table_ref(inner, scope, outer, on_exprs),
            TableRef::Missing(_) => {
                self.an.scopes[scope].lenient = true;
            }
        }
    }

    // ---- DML ----------------------------------------------------------------------------

    fn insert(&mut self, i: &Insert, span: Span) {
        if let Some(w) = &i.with {
            self.with(w, None);
        }
        let scope = self.new_scope(span, None, ScopeKind::Insert);
        let res = self.table_use_named(&i.table, scope);
        let last = i.table.last().map(|l| l.name.clone()).unwrap_or_default();
        let (kind, columns) = match &res {
            TableRes::Table(k) => (SourceKind::Table(*k), self.columns_of_table(*k)),
            TableRes::Cte(d) if self.an.ctes[*d].opaque => (SourceKind::Opaque, Vec::new()),
            TableRes::Cte(d) => (SourceKind::Cte(*d), self.an.ctes[*d].columns.clone()),
            TableRes::Unknown => (SourceKind::Opaque, Vec::new()),
        };
        if kind == SourceKind::Opaque {
            self.an.scopes[scope].lenient = true;
        }
        self.an.scopes[scope].sources.push(SourceInfo {
            alias: last.clone(),
            name: last,
            kind,
            columns,
            span: i.table.span,
            alias_span: None,
            name_span: i.table.last().map_or(i.table.span, |l| l.span),
        });
        for c in &i.columns {
            self.column_in_source(c, scope, 0);
        }
        match &i.source {
            InsertSource::Values(rows) => {
                let empty = self.new_scope(span, None, ScopeKind::Empty);
                self.an.scopes[empty].lenient = true;
                for r in rows {
                    for e in r {
                        self.expr(e, empty, false);
                    }
                }
            }
            InsertSource::Query(q) => {
                self.query(q, None, None);
            }
            _ => {}
        }
        if let Some(oc) = &i.on_conflict {
            for c in &oc.target {
                self.column_in_source(c, scope, 0);
            }
            if let Some(w) = &oc.target_where {
                self.expr(w, scope, false);
            }
            for (target, e) in &oc.set {
                self.column_path(target, scope, false);
                self.expr(e, scope, false);
            }
            if let Some(w) = &oc.where_ {
                self.expr(w, scope, false);
            }
        }
        self.returning(&i.returning, scope);
        if let Some(w) = &i.with {
            let _ = w;
            self.ctes.pop();
        }
    }

    /// The column an assignment targets: an unqualified name is a column of the first source (the
    /// table being changed), whatever the other sources (FROM, USING) have.
    fn set_target(&mut self, target: &ObjectName, scope: usize) {
        if target.parts.len() == 1 && !self.an.scopes[scope].sources.is_empty() {
            if let Some(c) = target.last() {
                self.column_in_source(c, scope, 0);
            }
        } else {
            self.column_path(target, scope, false);
        }
    }

    /// `MERGE INTO target USING source ON ...`: both are sources of one scope.
    fn merge(&mut self, m: &Merge, span: Span) {
        let scope = self.new_scope(span, None, ScopeKind::Update);
        let mut on_exprs = Vec::new();
        self.table_ref(&m.target, scope, None, &mut on_exprs);
        let target_sources = self.an.scopes[scope].sources.len();
        self.table_ref(&m.source, scope, None, &mut on_exprs);
        self.expr(&m.on, scope, false);
        for c in &m.clauses {
            if let Some(cond) = &c.condition {
                self.expr(cond, scope, false);
            }
            match &c.action {
                MergeAction::Update(set) => {
                    for (target, e) in set {
                        self.set_target(target, scope);
                        self.expr(e, scope, false);
                    }
                }
                MergeAction::Insert { columns, values } => {
                    if target_sources > 0 {
                        for col in columns {
                            self.column_in_source(col, scope, 0);
                        }
                    }
                    for e in values {
                        self.expr(e, scope, false);
                    }
                }
                MergeAction::Delete | MergeAction::DoNothing => {}
            }
        }
        for e in on_exprs {
            self.expr(e, scope, false);
        }
        self.returning(&m.returning, scope);
    }

    /// `ALTER TABLE t ...`: the table must exist, and so must the columns it drops or renames.
    fn alter_table(&mut self, at: &AlterTable, span: Span) {
        let scope = self.new_scope(span, None, ScopeKind::Empty);
        self.table_use_named(&at.name, scope);
        let Some(key) = self.find_table(&at.name) else {
            return;
        };
        for a in &at.actions {
            match a {
                AlterAction::DropColumn(c)
                | AlterAction::RenameColumn { from: c, .. }
                | AlterAction::AlterColumn { column: c, .. }
                | AlterAction::ChangeColumn { from: c, .. } => {
                    self.cols_of_table(std::slice::from_ref(c), key, scope);
                }
                _ => {}
            }
        }
    }

    /// A bare column of source `si` (the target of INSERT / SET).
    fn column_in_source(&mut self, c: &Ident, scope: usize, si: usize) {
        let src = &self.an.scopes[scope].sources[si];
        let res = if src.is_opaque() {
            ColumnRes::Opaque
        } else {
            match src.column(&c.name) {
                Some(ci) => ColumnRes::Source {
                    scope,
                    source: si,
                    column: ci,
                },
                None => ColumnRes::Unknown,
            }
        };
        self.an.columns.push(ColumnUse {
            span: c.span,
            name_span: c.span,
            name: c.name.clone(),
            qualifier: None,
            qualifier_span: None,
            res,
            scope,
        });
    }

    fn returning(&mut self, items: &[SelectItem], scope: usize) {
        for it in items {
            match it {
                SelectItem::Expr { expr, .. } => self.expr(expr, scope, false),
                SelectItem::Wildcard(sp) | SelectItem::QualifiedWildcard(_, sp) => {
                    self.an.wildcards.push((*sp, scope))
                }
            }
        }
    }

    fn update(&mut self, u: &Update, span: Span) {
        if let Some(w) = &u.with {
            self.with(w, None);
        }
        let scope = self.new_scope(span, None, ScopeKind::Update);
        let mut on_exprs = Vec::new();
        self.table_ref(&u.table, scope, None, &mut on_exprs);
        for r in &u.from {
            self.table_ref(r, scope, None, &mut on_exprs);
        }
        for (target, e) in &u.set {
            // `SET col = ...` / `SET t.col = ...`.
            self.set_target(target, scope);
            self.expr(e, scope, false);
        }
        if let Some(w) = &u.where_ {
            self.expr(w, scope, false);
        } else {
            self.an
                .unfiltered
                .push((Span::new(span.start, span.start + 6), "UPDATE"));
        }
        for e in on_exprs {
            self.expr(e, scope, false);
        }
        self.returning(&u.returning, scope);
        if u.with.is_some() {
            self.ctes.pop();
        }
    }

    fn delete(&mut self, d: &Delete, span: Span) {
        if let Some(w) = &d.with {
            self.with(w, None);
        }
        let scope = self.new_scope(span, None, ScopeKind::Delete);
        let mut on_exprs = Vec::new();
        self.table_ref(&d.table, scope, None, &mut on_exprs);
        for r in &d.using {
            self.table_ref(r, scope, None, &mut on_exprs);
        }
        if let Some(w) = &d.where_ {
            self.expr(w, scope, false);
        } else {
            self.an
                .unfiltered
                .push((Span::new(span.start, span.start + 6), "DELETE"));
        }
        for e in on_exprs {
            self.expr(e, scope, false);
        }
        self.returning(&d.returning, scope);
        if d.with.is_some() {
            self.ctes.pop();
        }
    }

    // ---- expressions --------------------------------------------------------------------

    fn expr(&mut self, e: &Expr, scope: usize, aliases: bool) {
        match e {
            Expr::Column(n) => self.column_path(n, scope, aliases),
            Expr::Literal(..) | Expr::Param(..) | Expr::Star(_) | Expr::Raw(_) | Expr::Error(_) => {
            }
            Expr::Unary { expr, .. }
            | Expr::Cast { expr, .. }
            | Expr::IsNull { expr, .. }
            | Expr::Nested(expr, _) => self.expr(expr, scope, aliases),
            Expr::Binary { left, right, .. } => {
                self.expr(left, scope, aliases);
                self.expr(right, scope, aliases);
            }
            Expr::Function { args, extra, .. } => {
                for a in args.iter().chain(extra) {
                    self.expr(a, scope, aliases);
                }
            }
            Expr::Case {
                operand,
                whens,
                else_,
                ..
            } => {
                if let Some(o) = operand {
                    self.expr(o, scope, aliases);
                }
                for (c, r) in whens {
                    self.expr(c, scope, aliases);
                    self.expr(r, scope, aliases);
                }
                if let Some(x) = else_ {
                    self.expr(x, scope, aliases);
                }
            }
            Expr::Subquery(q, sp) | Expr::Exists(q, sp) => {
                self.query(q, Some(scope), Some(*sp));
            }
            Expr::InList { expr, list, .. } => {
                self.expr(expr, scope, aliases);
                for x in list {
                    self.expr(x, scope, aliases);
                }
            }
            Expr::InSubquery {
                expr, query, span, ..
            } => {
                self.expr(expr, scope, aliases);
                self.query(
                    query,
                    Some(scope),
                    Some(Span::new(query.span.start, span.end)),
                );
            }
            Expr::Between {
                expr, low, high, ..
            } => {
                self.expr(expr, scope, aliases);
                self.expr(low, scope, aliases);
                self.expr(high, scope, aliases);
            }
            Expr::Tuple(items, _) => {
                for x in items {
                    self.expr(x, scope, aliases);
                }
            }
        }
    }

    /// The origin of a column reference, for the output columns of a select.
    fn column_origin(&self, n: &ObjectName, scope: usize) -> Option<(TableKey, usize)> {
        let u = self
            .an
            .columns
            .iter()
            .rev()
            .find(|c| c.span == n.span && c.scope == scope)?;
        match u.res {
            ColumnRes::Source {
                scope,
                source,
                column,
            } => self.an.scopes[scope].sources[source]
                .columns
                .get(column)
                .and_then(|c| c.origin),
            _ => None,
        }
    }

    fn type_of(&self, e: &Expr, scope: usize) -> String {
        if let Expr::Column(n) = e
            && let Some(u) = self
                .an
                .columns
                .iter()
                .rev()
                .find(|c| c.span == n.span && c.scope == scope)
            && let ColumnRes::Source {
                scope,
                source,
                column,
            } = u.res
        {
            return self.an.scopes[scope].sources[source]
                .columns
                .get(column)
                .map(|c| c.ty.clone())
                .unwrap_or_default();
        }
        String::new()
    }

    /// Resolves the column path `name` (`c`, `t.c`, `schema.t.c`) in `scope` and records it.
    fn column_path(&mut self, name: &ObjectName, scope: usize, aliases: bool) {
        let Some(last) = name.last() else { return };
        if name.dangling {
            // `t.` (a cue for completion): the qualifier alone is recorded.
            if let Some(q) = name.parts.last() {
                let res = if self.find_source(scope, &q.name).is_some() {
                    ColumnRes::Opaque
                } else {
                    ColumnRes::UnknownQualifier
                };
                self.an.columns.push(ColumnUse {
                    span: name.span,
                    name_span: q.span,
                    name: String::new(),
                    qualifier: Some(q.name.clone()),
                    qualifier_span: Some(q.span),
                    res,
                    scope,
                });
            }
            return;
        }
        let (qualifier, qspan) = if name.parts.len() >= 2 {
            let q = &name.parts[name.parts.len() - 2];
            (Some(q.name.clone()), Some(q.span))
        } else {
            (None, None)
        };
        let res = self.resolve_column(
            scope,
            qualifier.as_deref(),
            &last.name,
            aliases,
            name.parts.len(),
        );
        self.an.columns.push(ColumnUse {
            span: name.span,
            name_span: last.span,
            name: last.name.clone(),
            qualifier,
            qualifier_span: qspan,
            res,
            scope,
        });
    }

    /// The (scope, source index) a qualifier names, innermost scope first.
    fn find_source(&self, scope: usize, qualifier: &str) -> Option<(usize, usize)> {
        let mut cur = Some(scope);
        while let Some(s) = cur {
            if let Some(i) = self.an.scopes[s]
                .sources
                .iter()
                .position(|x| x.alias.eq_ignore_ascii_case(qualifier))
            {
                return Some((s, i));
            }
            cur = self.an.scopes[s].parent;
        }
        None
    }

    fn resolve_column(
        &self,
        scope: usize,
        qualifier: Option<&str>,
        name: &str,
        aliases: bool,
        parts: usize,
    ) -> ColumnRes {
        // Pseudo columns and trigger/upsert row names.
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "rowid" | "_rowid_" | "oid" | "ctid" | "xmin" | "xmax" | "sysdate" | "level" | "rownum"
        ) {
            return ColumnRes::Opaque;
        }
        if let Some(q) = qualifier {
            let lq = q.to_ascii_lowercase();
            if lq == "excluded"
                && self.an.scopes[scope].kind == ScopeKind::Insert
                && self.find_source(scope, q).is_none()
            {
                // The row proposed for insertion has the columns of the target.
                let src = &self.an.scopes[scope].sources[0];
                if src.is_opaque() {
                    return ColumnRes::Opaque;
                }
                return match src.column(name) {
                    Some(ci) => ColumnRes::Source {
                        scope,
                        source: 0,
                        column: ci,
                    },
                    None => ColumnRes::Unknown,
                };
            }
            if matches!(
                lq.as_str(),
                "excluded" | "new" | "old" | "inserted" | "deleted"
            ) {
                return ColumnRes::Opaque;
            }
            match self.find_source(scope, q) {
                Some((s, i)) => {
                    let src = &self.an.scopes[s].sources[i];
                    if src.is_opaque() {
                        return ColumnRes::Opaque;
                    }
                    return match src.column(name) {
                        Some(ci) => ColumnRes::Source {
                            scope: s,
                            source: i,
                            column: ci,
                        },
                        None => ColumnRes::Unknown,
                    };
                }
                None => {
                    // `schema.table.column` qualifies by the table; a struct field does not resolve.
                    if parts >= 3 || self.an.scopes[scope].lenient {
                        return ColumnRes::Opaque;
                    }
                    return ColumnRes::UnknownQualifier;
                }
            }
        }
        let mut cur = Some(scope);
        let mut lenient = false;
        while let Some(s) = cur {
            let sc = &self.an.scopes[s];
            let hits: Vec<usize> = sc
                .sources
                .iter()
                .enumerate()
                .filter(|(_, x)| x.column(name).is_some())
                .map(|(i, _)| i)
                .collect();
            match hits.len() {
                0 => {}
                1 => {
                    let ci = sc.sources[hits[0]].column(name).unwrap();
                    return ColumnRes::Source {
                        scope: s,
                        source: hits[0],
                        column: ci,
                    };
                }
                _ => {
                    // USING / NATURAL joins merge a column: not ambiguous.
                    let l = name.to_lowercase();
                    let merged = sc.joins.iter().any(|j| {
                        (j.natural || j.using.contains(&l))
                            && hits.iter().all(|h| *h == j.right || j.left.contains(h))
                    });
                    if merged {
                        let ci = sc.sources[hits[0]].column(name).unwrap();
                        return ColumnRes::Source {
                            scope: s,
                            source: hits[0],
                            column: ci,
                        };
                    }
                    return ColumnRes::Ambiguous(hits);
                }
            }
            lenient |= sc.lenient;
            cur = sc.parent;
        }
        if aliases
            && self.an.scopes[scope]
                .outputs
                .iter()
                .any(|o| o.name.eq_ignore_ascii_case(name))
        {
            return ColumnRes::Alias;
        }
        // The names of the select list are also fine in an ORDER BY of a set operation.
        if self.an.scopes[scope].kind == ScopeKind::Empty || lenient {
            return ColumnRes::Opaque;
        }
        ColumnRes::Unknown
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use ccl::db::FieldKind;
    use ccl::db::schema::{ColumnInfo, ForeignKey, Schema, TableInfo};

    fn col(name: &str, ty: &str) -> ColumnInfo {
        let kind = ccl::db::schema::kind_of_type(ty);
        let _ = FieldKind::Text;
        ColumnInfo {
            name: name.into(),
            data_type: ty.into(),
            kind,
            nullable: true,
            default: None,
            auto_increment: false,
        }
    }

    /// customers(id, name, email), orders(id, customer_id -> customers, total, created),
    /// order_items(order_id -> orders, product_id -> products, qty), products(id, title, price),
    /// view big_orders(id, total).
    pub fn shop() -> Schema {
        let customers = TableInfo {
            name: "customers".into(),
            columns: vec![
                col("id", "integer"),
                col("name", "text"),
                col("email", "text"),
            ],
            primary_key: vec!["id".into()],
            ..Default::default()
        };
        let orders = TableInfo {
            name: "orders".into(),
            columns: vec![
                col("id", "integer"),
                col("customer_id", "integer"),
                col("total", "numeric(10,2)"),
                col("created", "timestamp"),
            ],
            primary_key: vec!["id".into()],
            foreign_keys: vec![ForeignKey {
                columns: vec!["customer_id".into()],
                ref_table: "customers".into(),
                ref_columns: vec!["id".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let items = TableInfo {
            name: "order_items".into(),
            columns: vec![
                col("order_id", "integer"),
                col("product_id", "integer"),
                col("qty", "integer"),
            ],
            primary_key: vec!["order_id".into(), "product_id".into()],
            foreign_keys: vec![
                ForeignKey {
                    columns: vec!["order_id".into()],
                    ref_table: "orders".into(),
                    ref_columns: vec!["id".into()],
                    ..Default::default()
                },
                ForeignKey {
                    columns: vec!["product_id".into()],
                    ref_table: "products".into(),
                    ref_columns: vec!["id".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let products = TableInfo {
            name: "products".into(),
            columns: vec![
                col("id", "integer"),
                col("title", "text"),
                col("price", "numeric(10,2)"),
            ],
            primary_key: vec!["id".into()],
            ..Default::default()
        };
        let view = TableInfo {
            name: "big_orders".into(),
            kind: ccl::db::schema::TableKind::View,
            columns: vec![col("id", "integer"), col("total", "numeric(10,2)")],
            ..Default::default()
        };
        Schema {
            tables: vec![customers, orders, items, products, view],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::shop;
    use super::*;
    use crate::sqltools::parser::parse_script;

    fn run(sql: &str) -> (Analysis, Script) {
        let schema = shop();
        let cat = Catalog::new(&schema, Dialect::Generic);
        let script = parse_script(sql, Dialect::Generic);
        let n = script.statements.len() - 1;
        let a = analyze_statement(&cat, &script, n);
        (a, script)
    }

    fn unknown_columns(a: &Analysis) -> Vec<&str> {
        a.columns
            .iter()
            .filter(|c| matches!(c.res, ColumnRes::Unknown | ColumnRes::UnknownQualifier))
            .map(|c| c.name.as_str())
            .collect()
    }

    #[test]
    fn columns_resolve_through_aliases() {
        let (a, _) = run(
            "SELECT c.name, o.total, id FROM customers c JOIN orders o ON o.customer_id = c.id WHERE o.total > 5",
        );
        assert_eq!(unknown_columns(&a), Vec::<&str>::new());
        // `id` is in both tables.
        let id = a
            .columns
            .iter()
            .find(|c| c.name == "id" && c.qualifier.is_none())
            .unwrap();
        assert!(
            matches!(&id.res, ColumnRes::Ambiguous(v) if v.len() == 2),
            "{:?}",
            id.res
        );
        assert!(a.tables.iter().all(|t| matches!(t.res, TableRes::Table(_))));
    }

    #[test]
    fn unknown_names_are_found() {
        let (a, _) = run("SELECT c.nme, x.id, nothing FROM customers c");
        let u = unknown_columns(&a);
        assert_eq!(u, ["nme", "id", "nothing"]);
        let (a, _) = run("SELECT * FROM custmers");
        assert!(matches!(a.tables[0].res, TableRes::Unknown));
    }

    #[test]
    fn table_name_is_not_visible_when_aliased() {
        let (a, _) = run("SELECT customers.name FROM customers c");
        assert_eq!(unknown_columns(&a), ["name"]);
    }

    #[test]
    fn ctes_subqueries_and_correlation() {
        let (a, _) = run(
            "WITH big AS (SELECT customer_id, sum(total) AS s FROM orders GROUP BY customer_id) SELECT c.name, big.s FROM customers c JOIN big ON big.customer_id = c.id WHERE EXISTS (SELECT 1 FROM orders o WHERE o.customer_id = c.id) ORDER BY s",
        );
        assert_eq!(
            unknown_columns(&a),
            Vec::<&str>::new(),
            "{:#?}",
            a.columns
                .iter()
                .filter(|c| matches!(c.res, ColumnRes::Unknown))
                .collect::<Vec<_>>()
        );
        assert_eq!(a.ctes[0].uses, 1);
        assert_eq!(
            a.ctes[0]
                .columns
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["customer_id", "s"]
        );
        let s = a.columns.iter().rev().find(|c| c.name == "s").unwrap();
        assert!(
            matches!(s.res, ColumnRes::Source { .. }),
            "ORDER BY s is the CTE's column: {:?}",
            s.res
        );
    }

    #[test]
    fn derived_tables_expose_their_output() {
        let (a, _) = run("SELECT t.n, t.total FROM (SELECT name AS n, 1 AS one FROM customers) t");
        // `total` is not an output of the derived table.
        assert_eq!(unknown_columns(&a), ["total"]);
    }

    #[test]
    fn wildcards_expand_for_nested_selects() {
        let (a, _) = run("SELECT s.email FROM (SELECT * FROM customers) s");
        assert_eq!(unknown_columns(&a), Vec::<&str>::new());
        let (a, _) = run("SELECT s.zzz FROM (SELECT c.* FROM customers c) s");
        assert_eq!(unknown_columns(&a), ["zzz"]);
    }

    #[test]
    fn dml_targets_resolve() {
        let (a, _) = run("INSERT INTO orders (customer_id, totl) VALUES (1, 2)");
        assert_eq!(unknown_columns(&a), ["totl"]);
        let (a, _) = run("UPDATE orders SET total = total * 2, nope = 1 WHERE customer_id = 3");
        assert_eq!(unknown_columns(&a), ["nope"]);
        assert!(a.unfiltered.is_empty());
        let (a, _) = run("DELETE FROM orders");
        assert_eq!(a.unfiltered.len(), 1);
        let (a, _) = run(
            "UPDATE orders o SET total = 0 FROM customers c WHERE o.customer_id = c.id AND c.name = 'x'",
        );
        assert_eq!(unknown_columns(&a), Vec::<&str>::new());
    }

    #[test]
    fn tables_the_script_creates_are_known_to_later_statements() {
        let (a, _) = run("CREATE TABLE t (a int, b text); INSERT INTO t (a, c) VALUES (1, 2)");
        assert_eq!(unknown_columns(&a), ["c"]);
        let (a, _) = run("CREATE TABLE t (a int); DROP TABLE t; SELECT a FROM t");
        assert!(matches!(a.tables[0].res, TableRes::Unknown));
        let (a, _) =
            run("CREATE VIEW v AS SELECT id, name FROM customers; SELECT name, email FROM v");
        assert_eq!(unknown_columns(&a), ["email"]);
    }

    #[test]
    fn joins_record_whether_they_have_a_condition() {
        let (a, _) =
            run("SELECT * FROM customers c, orders o JOIN products p ON true JOIN order_items i");
        let joins = &a.scopes[0].joins;
        assert_eq!(joins.len(), 2);
        assert!(joins[0].has_condition && !joins[1].has_condition);
    }

    #[test]
    fn opaque_sources_do_not_produce_errors() {
        let (a, _) = run("SELECT x.a, b FROM read_csv('f') x");
        assert_eq!(unknown_columns(&a), Vec::<&str>::new());
        let (a, _) = run("SELECT zzz FROM unknown_table");
        assert_eq!(unknown_columns(&a), Vec::<&str>::new());
    }

    #[test]
    fn scope_at_finds_the_innermost_select() {
        let sql =
            "SELECT 1 FROM orders WHERE id IN (SELECT order_id FROM order_items WHERE qty > 1) ";
        let (a, _) = run(sql);
        let inner = sql.find("qty").unwrap();
        let s = a.scope_at(inner).unwrap();
        assert!(a.scopes[s].sources.iter().any(|x| x.name == "order_items"));
        assert!(a.scopes[s].parent.is_some());
        // The caret in the blanks after the statement: the outer select.
        let s = a.scope_at(sql.len()).unwrap();
        assert!(a.scopes[s].sources.iter().any(|x| x.name == "orders"));
    }
}
