//! The SQL parser: a tolerant recursive-descent parser for scripts.  It reads the common
//! superset of SQLite, PostgreSQL, MySQL and DuckDB, and it never gives up: where the text is
//! incomplete (the state while typing) it records a [`ParseError`], leaves an empty node and goes
//! on, so completion and the inspections still see the FROM clause of `SELECT u.| FROM users u`.

use super::ast::*;
use super::dialect::{Dialect, is_reserved};
use super::lexer::{Token, TokenKind, tokenize};

/// Parses a whole script (statements separated by `;`, or by a `DELIMITER` the script sets).
pub fn parse_script(src: &str, dialect: Dialect) -> Script {
    let all = tokenize(src, dialect);
    let mut statements = Vec::new();
    for range in split_statements(src, &all, dialect) {
        let toks: Vec<Token> = all[range.first..range.end]
            .iter()
            .copied()
            .filter(|t| !t.is_comment())
            .collect();
        if toks.is_empty() {
            continue;
        }
        let mut p = Parser {
            src,
            dialect,
            toks,
            pos: 0,
            errors: Vec::new(),
            depth: 0,
            end: 0,
        };
        let span = Span::new(p.toks[0].start, p.toks[p.toks.len() - 1].end);
        p.end = span.end;
        let stmt = if range.directive {
            Statement::Other {
                keyword: "DELIMITER".into(),
                target: None,
            }
        } else {
            p.statement()
        };
        if !range.directive && p.pos < p.toks.len() {
            let t = p.toks[p.pos];
            p.error(
                Span::new(t.start, t.end),
                format!("Unexpected {}", p.describe(Some(t))),
                vec![],
            );
        }
        statements.push(ParsedStatement {
            stmt,
            span,
            terminator: range.terminator,
            errors: p.errors,
        });
    }
    Script { statements }
}

/// The byte ranges of the statements of `src` (each from its first token to its `;`, inclusive),
/// found without parsing them: for a caret in a very large script.
pub fn statement_bounds(src: &str, dialect: Dialect) -> Vec<(usize, usize)> {
    let all = tokenize(src, dialect);
    split_statements(src, &all, dialect)
        .into_iter()
        .filter_map(|r| {
            let first = all[r.first..r.end].iter().find(|t| !t.is_comment())?;
            let last = all[r.first..r.end].iter().rev().find(|t| !t.is_comment())?;
            Some((first.start, r.terminator.map_or(last.end, |t| t.end)))
        })
        .collect()
}

/// Parses one statement's text.
pub fn parse_statement(src: &str, dialect: Dialect) -> ParsedStatement {
    parse_script(src, dialect)
        .statements
        .into_iter()
        .next()
        .unwrap_or(ParsedStatement {
            stmt: Statement::Empty,
            span: Span::default(),
            terminator: None,
            errors: Vec::new(),
        })
}

/// The most operators of one flat expression the parser nests (see `expr_bp`).
const MAX_FLAT_CHAIN: usize = 1000;

/// A statement as a run of tokens.
#[derive(Clone, Debug)]
pub struct StmtRange {
    /// The first token (index into all tokens, comments before the statement included) and one
    /// past the last.
    pub first: usize,
    pub end: usize,
    pub terminator: Option<Span>,
    /// A `DELIMITER x` command line (not SQL).
    pub directive: bool,
}

/// Cuts the tokens into statements at `;` (outside parentheses and `BEGIN ... END` blocks of
/// triggers and routines) or at the delimiter a `DELIMITER` command set.
pub fn split_statements(src: &str, toks: &[Token], dialect: Dialect) -> Vec<StmtRange> {
    let mut out = Vec::new();
    let mut first = 0;
    let mut has_code = false;
    let mut first_word = String::new();
    let (mut paren, mut block) = (0usize, 0usize);
    let mut routine = false;
    // Whether the words so far could still name the object being created (SQL-33): the search
    // for `TRIGGER` / `PROCEDURE` ... stops at the first `(`, `AS` or `BEGIN`.
    let mut naming = true;
    // The next word is the `CASE` of an `END CASE`, not a new one.
    let mut after_end = false;
    let mut delim: Option<String> = None;
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i];
        if t.is_comment() {
            i += 1;
            continue;
        }
        let text = t.text(src);
        if !has_code {
            has_code = true;
            first_word = text.to_ascii_uppercase();
            if first_word == "DELIMITER" && t.kind == TokenKind::Word {
                // The rest of the line is the new delimiter.
                let line_end = src[t.end..].find('\n').map_or(src.len(), |k| t.end + k);
                let d = src[t.end..line_end].trim();
                delim = if d.is_empty() || d == ";" {
                    None
                } else {
                    Some(d.to_string())
                };
                let mut j = i + 1;
                while j < toks.len() && toks[j].start < line_end {
                    j += 1;
                }
                out.push(StmtRange {
                    first,
                    end: j,
                    terminator: None,
                    directive: true,
                });
                i = j;
                first = j;
                has_code = false;
                continue;
            }
        } else if naming && t.kind == TokenKind::Word {
            let up = text.to_ascii_uppercase();
            if matches!(first_word.as_str(), "CREATE" | "ALTER")
                && matches!(up.as_str(), "TRIGGER" | "FUNCTION" | "PROCEDURE" | "EVENT")
            {
                routine = true;
            }
            if matches!(up.as_str(), "AS" | "BEGIN") {
                naming = false;
            }
        }
        if t.is(src, "(") {
            naming = false;
        }
        let mut ends = false;
        let mut skip_to = i + 1;
        if let Some(d) = &delim {
            if paren == 0 && block == 0 && src[t.start..].starts_with(d.as_str()) {
                ends = true;
                while skip_to < toks.len() && toks[skip_to].start < t.start + d.len() {
                    skip_to += 1;
                }
            }
        } else if t.is(src, ";") && paren == 0 && block == 0 {
            ends = true;
        }
        if !ends {
            if t.is(src, "(") {
                paren += 1;
            } else if t.is(src, ")") {
                paren = paren.saturating_sub(1);
            } else if t.kind == TokenKind::Word {
                let up = text.to_ascii_uppercase();
                let next = toks[i + 1..]
                    .iter()
                    .find(|n| !n.is_comment())
                    .map(|n| n.text(src).to_ascii_uppercase());
                let was_end = std::mem::take(&mut after_end);
                match up.as_str() {
                    // `BEGIN TRANSACTION` and the like start a transaction, not a block;
                    // `BEGIN TRY` / `BEGIN CATCH` are blocks closed by `END TRY` / `END CATCH`.
                    "BEGIN"
                        if (routine || block > 0)
                            && !matches!(
                                next.as_deref(),
                                Some("TRANSACTION" | "TRAN" | "WORK" | "DISTRIBUTED")
                            ) =>
                    {
                        block += 1
                    }
                    "CASE" if block > 0 && !was_end => block += 1,
                    "END"
                        if block > 0
                            && !matches!(
                                next.as_deref(),
                                Some("IF" | "LOOP" | "WHILE" | "REPEAT" | "FOR")
                            ) =>
                    {
                        block -= 1;
                        after_end = next.as_deref() == Some("CASE");
                    }
                    _ => {}
                }
            }
            i += 1;
            continue;
        }
        let terminator = Some(Span::new(
            t.start,
            t.start + delim.as_ref().map_or(t.end - t.start, String::len),
        ));
        out.push(StmtRange {
            first,
            end: i,
            terminator,
            directive: false,
        });
        i = skip_to;
        first = i;
        has_code = false;
        routine = false;
        naming = true;
        after_end = false;
        first_word.clear();
    }
    if first < toks.len() {
        out.push(StmtRange {
            first,
            end: toks.len(),
            terminator: None,
            directive: false,
        });
    }
    let _ = dialect;
    out
}

struct Parser<'a> {
    src: &'a str,
    dialect: Dialect,
    toks: Vec<Token>,
    pos: usize,
    errors: Vec<ParseError>,
    depth: usize,
    /// The end of the statement's text.
    end: usize,
}

// Operator binding powers, low to high.
const BP_OR: u8 = 1;
const BP_AND: u8 = 2;
const BP_NOT: u8 = 3;
const BP_CMP: u8 = 4;
const BP_OTHER: u8 = 5;
const BP_ADD: u8 = 6;
const BP_MUL: u8 = 7;
const BP_POW: u8 = 8;
const BP_UNARY: u8 = 9;

impl<'a> Parser<'a> {
    // ---- token access -------------------------------------------------------------------

    fn peek(&self) -> Option<Token> {
        self.toks.get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<Token> {
        self.toks.get(self.pos + n).copied()
    }

    fn text(&self, t: Token) -> &'a str {
        t.text(self.src)
    }

    fn at_end(&self) -> bool {
        self.pos >= self.toks.len()
    }

    fn at_kw(&self, kw: &str) -> bool {
        self.peek().is_some_and(|t| t.is_word(self.src, kw))
    }

    fn at_kw_n(&self, n: usize, kw: &str) -> bool {
        self.peek_at(n).is_some_and(|t| t.is_word(self.src, kw))
    }

    fn at_punct(&self, s: &str) -> bool {
        self.peek().is_some_and(|t| t.is(self.src, s))
    }

    fn at_punct_n(&self, n: usize, s: &str) -> bool {
        self.peek_at(n).is_some_and(|t| t.is(self.src, s))
    }

    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.at_kw(kw) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn eat_punct(&mut self, s: &str) -> bool {
        if self.at_punct(s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    /// The start of the next token, else the end of the statement.
    fn here(&self) -> usize {
        self.peek().map_or(self.end, |t| t.start)
    }

    /// The end of the last token read.
    fn prev_end(&self) -> usize {
        let p = self.pos.min(self.toks.len());
        if p == 0 {
            self.here()
        } else {
            self.toks[p - 1].end
        }
    }

    fn tok_span(t: Token) -> Span {
        Span::new(t.start, t.end)
    }

    fn describe(&self, t: Option<Token>) -> String {
        match t {
            None => "the end of the statement".to_string(),
            Some(t) => format!("'{}'", self.text(t)),
        }
    }

    fn error(&mut self, span: Span, message: String, expected: Vec<String>) {
        if self
            .errors
            .last()
            .is_some_and(|e| e.span.start == span.start)
        {
            return;
        }
        self.errors.push(ParseError {
            span,
            message,
            expected,
        });
    }

    /// Records "Expected `what`, found X" at the next token.
    fn expected(&mut self, what: &str) {
        let t = self.peek();
        let span = t.map_or(Span::new(self.end, self.end), Self::tok_span);
        let msg = format!("Expected {what}, found {}", self.describe(t));
        self.error(span, msg, vec![what.to_string()]);
    }

    fn expect_punct(&mut self, s: &str) -> bool {
        if self.eat_punct(s) {
            true
        } else {
            self.expected(&format!("'{s}'"));
            false
        }
    }

    fn expect_kw(&mut self, kw: &str) -> bool {
        if self.eat_kw(kw) {
            true
        } else {
            self.expected(kw);
            false
        }
    }

    fn enter(&mut self) -> bool {
        self.depth += 1;
        if self.depth > 100 {
            let span = Span::new(self.here(), self.here());
            self.error(span, "The statement is nested too deeply".into(), vec![]);
            self.pos = self.toks.len();
            return false;
        }
        true
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    // ---- names --------------------------------------------------------------------------

    fn unquote(&self, t: Token) -> Ident {
        let raw = self.text(t);
        let (name, quoted) = match raw.chars().next() {
            Some(q @ ('"' | '`')) => {
                let inner = &raw[1..];
                let inner = if t.ok {
                    &inner[..inner.len() - 1]
                } else {
                    inner
                };
                (inner.replace(&format!("{q}{q}"), &q.to_string()), true)
            }
            Some('[') => (
                raw.trim_start_matches('[')
                    .trim_end_matches(']')
                    .to_string(),
                true,
            ),
            _ => (raw.to_string(), false),
        };
        Ident {
            name,
            quoted,
            span: Self::tok_span(t),
        }
    }

    /// An identifier: a quoted name or an unquoted word (reserved words only when `any`).
    fn ident(&mut self, any: bool) -> Option<Ident> {
        let t = self.peek()?;
        let ok = match t.kind {
            TokenKind::QuotedIdent => true,
            TokenKind::Word => any || !is_reserved(self.text(t)),
            _ => false,
        };
        if !ok {
            return None;
        }
        self.pos += 1;
        Some(self.unquote(t))
    }

    fn idents_in_parens(&mut self) -> Vec<Ident> {
        let mut out = Vec::new();
        if !self.eat_punct("(") {
            return out;
        }
        loop {
            if let Some(i) = self.ident(true) {
                out.push(i);
            }
            // Skip what a column list may carry after the name (ASC, DESC, COLLATE x, a length).
            while !self.at_end() && !self.at_punct(",") && !self.at_punct(")") {
                if self.at_punct("(") {
                    self.skip_balanced();
                } else {
                    self.pos += 1;
                }
            }
            if !self.eat_punct(",") {
                break;
            }
        }
        self.expect_punct(")");
        out
    }

    /// `a`, `a.b`, `a.b.c`, with a trailing dot kept as `dangling`.
    fn object_name(&mut self) -> ObjectName {
        let start = self.here();
        let mut parts = Vec::new();
        let mut dangling = false;
        match self.ident(false) {
            Some(i) => parts.push(i),
            None => {
                return ObjectName {
                    parts,
                    dangling,
                    span: Span::new(start, start),
                };
            }
        }
        while self.at_punct(".") && !self.at_end() {
            // `t.*` is the caller's business.
            if self.peek_at(1).is_some_and(|t| t.is(self.src, "*")) {
                break;
            }
            self.pos += 1;
            match self.ident(false) {
                Some(i) => parts.push(i),
                None => {
                    dangling = true;
                    break;
                }
            }
        }
        ObjectName {
            span: Span::new(start, self.prev_end()),
            parts,
            dangling,
        }
    }

    // ---- statements ---------------------------------------------------------------------

    fn statement(&mut self) -> Statement {
        let Some(t) = self.peek() else {
            return Statement::Empty;
        };
        if t.is(self.src, "(") {
            return Statement::Query(Box::new(self.query()));
        }
        let first = if t.kind == TokenKind::Word {
            self.text(t).to_ascii_uppercase()
        } else {
            String::new()
        };
        match first.as_str() {
            "WITH" => {
                let with = self.with_clause();
                match self
                    .peek()
                    .map(|t| self.text(t).to_ascii_uppercase())
                    .as_deref()
                {
                    Some("INSERT" | "REPLACE") => self.insert(Some(with)),
                    Some("UPDATE") => self.update(Some(with)),
                    Some("DELETE") => self.delete(Some(with)),
                    Some("MERGE") => self.merge(),
                    _ => {
                        let mut q = self.query_rest(Some(with));
                        q.span = Span::new(t.start, self.prev_end());
                        Statement::Query(Box::new(q))
                    }
                }
            }
            "SELECT" | "VALUES" => Statement::Query(Box::new(self.query())),
            "INSERT" | "REPLACE" => self.insert(None),
            "UPDATE" => self.update(None),
            "DELETE" => self.delete(None),
            "CREATE" => self.create(),
            "MERGE" => self.merge(),
            "ALTER" if self.at_kw_n(1, "table") => self.alter_table(),
            "EXPLAIN" => {
                self.pos += 1;
                if self.at_punct("(") {
                    self.skip_balanced();
                }
                while self.at_kw("query")
                    || self.at_kw("plan")
                    || self.at_kw("analyze")
                    || self.at_kw("verbose")
                {
                    self.pos += 1;
                }
                if self.at_end() {
                    self.expected("a statement");
                    return Statement::Empty;
                }
                Statement::Explain(Box::new(self.statement()))
            }
            _ if t.kind == TokenKind::Word => self.other(),
            _ => {
                self.expected("a statement");
                self.pos = self.toks.len();
                Statement::Empty
            }
        }
    }

    /// Any statement the tools only name: `DROP TABLE x`, `PRAGMA ...`, `BEGIN`.
    fn other(&mut self) -> Statement {
        let first = self.text(self.toks[self.pos]).to_ascii_uppercase();
        self.pos += 1;
        let mut keyword = first.clone();
        let two = matches!(
            first.as_str(),
            "DROP"
                | "ALTER"
                | "CREATE"
                | "ANALYZE"
                | "VACUUM"
                | "COMMENT"
                | "GRANT"
                | "REVOKE"
                | "ATTACH"
                | "DETACH"
                | "LOCK"
                | "REINDEX"
        );
        let mut second = String::new();
        if two && let Some(t) = self.peek().filter(|t| t.kind == TokenKind::Word) {
            second = self.text(t).to_ascii_uppercase();
            keyword = format!("{first} {second}");
            self.pos += 1;
        }
        let mut target = None;
        let names_object = matches!(first.as_str(), "DROP" | "ALTER")
            && matches!(second.as_str(), "TABLE" | "VIEW" | "INDEX");
        if names_object || first == "TRUNCATE" {
            if first == "TRUNCATE" {
                self.eat_kw("table");
            }
            self.eat_kw("only");
            if self.at_kw("if") && self.at_kw_n(1, "exists") {
                self.pos += 2;
            }
            let n = self.object_name();
            if !n.is_empty() {
                target = Some(n);
            }
        }
        self.pos = self.toks.len();
        Statement::Other { keyword, target }
    }

    fn with_clause(&mut self) -> With {
        let start = self.here();
        self.pos += 1; // WITH
        let recursive = self.eat_kw("recursive");
        let mut ctes = Vec::new();
        loop {
            let Some(name) = self.ident(false) else {
                self.expected("a name for the common table expression");
                break;
            };
            let cstart = name.span.start;
            let columns = if self.at_punct("(") {
                self.idents_in_parens()
            } else {
                Vec::new()
            };
            self.expect_kw("as");
            self.eat_kw("not");
            self.eat_kw("materialized");
            let mut dml = None;
            let query = if self.eat_punct("(") {
                let q = if self.at_kw("insert")
                    || self.at_kw("update")
                    || self.at_kw("delete")
                    || self.at_kw("merge")
                {
                    // PostgreSQL: a data-modifying statement as a CTE.
                    let st = self.statement();
                    dml = Some(Box::new(st));
                    empty_query(self.here())
                } else {
                    self.query()
                };
                self.expect_punct(")");
                q
            } else {
                self.expected("'('");
                empty_query(self.here())
            };
            ctes.push(Cte {
                name,
                columns,
                query: Box::new(query),
                dml,
                span: Span::new(cstart, self.prev_end()),
            });
            if !self.eat_punct(",") {
                break;
            }
        }
        With {
            recursive,
            ctes,
            span: Span::new(start, self.prev_end()),
        }
    }

    // ---- queries ------------------------------------------------------------------------

    fn query(&mut self) -> Query {
        if !self.enter() {
            self.leave();
            return empty_query(self.here());
        }
        let with = if self.at_kw("with") {
            Some(self.with_clause())
        } else {
            None
        };
        let q = self.query_rest(with);
        self.leave();
        q
    }

    fn query_rest(&mut self, with: Option<With>) -> Query {
        let start = with.as_ref().map_or(self.here(), |w| w.span.start);
        let body = self.set_expr();
        let mut order_by = Vec::new();
        if self.at_kw("order") {
            self.pos += 1;
            self.expect_kw("by");
            order_by = self.order_items();
        }
        let (mut limit, mut offset) = (None, None);
        loop {
            if self.eat_kw("limit") {
                let first = self.expr();
                if self.eat_punct(",") {
                    // MySQL: LIMIT offset, count
                    let count = self.expr();
                    offset = Some(first);
                    limit = Some(count);
                } else {
                    limit = Some(first);
                }
            } else if self.eat_kw("offset") {
                offset = Some(self.expr());
                self.eat_kw("rows");
                self.eat_kw("row");
            } else if self.at_kw("fetch") {
                // FETCH FIRST n ROWS ONLY
                self.pos += 1;
                while self.at_kw("first") || self.at_kw("next") {
                    self.pos += 1;
                }
                if !self.at_kw("row") && !self.at_kw("rows") {
                    limit = Some(self.expr());
                }
                while self.at_kw("row")
                    || self.at_kw("rows")
                    || self.at_kw("only")
                    || self.at_kw("with")
                    || self.at_kw("ties")
                {
                    self.pos += 1;
                }
            } else if self.at_kw("for")
                && (self.at_kw_n(1, "update") || self.at_kw_n(1, "share") || self.at_kw_n(1, "no"))
            {
                self.pos += 2;
                while self
                    .peek()
                    .is_some_and(|t| t.kind == TokenKind::Word && !self.at_kw("limit"))
                {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
        Query {
            with,
            body,
            order_by,
            limit,
            offset,
            span: Span::new(start, self.prev_end()),
        }
    }

    fn order_items(&mut self) -> Vec<OrderItem> {
        let mut out = Vec::new();
        loop {
            let start = self.here();
            let expr = self.expr();
            let mut desc = false;
            if self.eat_kw("desc") {
                desc = true;
            } else {
                self.eat_kw("asc");
            }
            if self.at_kw("nulls") && (self.at_kw_n(1, "first") || self.at_kw_n(1, "last")) {
                self.pos += 2;
            }
            out.push(OrderItem {
                expr,
                desc,
                span: Span::new(start, self.prev_end()),
            });
            if !self.eat_punct(",") {
                break;
            }
        }
        out
    }

    fn set_expr(&mut self) -> SetExpr {
        let mut left = self.set_primary();
        loop {
            let op = if self.at_kw("union") {
                SetOp::Union
            } else if self.at_kw("intersect") {
                SetOp::Intersect
            } else if self.at_kw("except") || self.at_kw("minus") {
                SetOp::Except
            } else {
                break;
            };
            self.pos += 1;
            let all = self.eat_kw("all");
            if !all {
                self.eat_kw("distinct");
            }
            let right = self.set_primary();
            left = SetExpr::SetOp {
                op,
                all,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    fn set_primary(&mut self) -> SetExpr {
        if self.at_punct("(") {
            self.pos += 1;
            let q = self.query();
            self.expect_punct(")");
            return SetExpr::Nested(Box::new(q));
        }
        if self.at_kw("values") {
            let start = self.here();
            self.pos += 1;
            let rows = self.value_rows();
            return SetExpr::Values(rows, Span::new(start, self.prev_end()));
        }
        if self.at_kw("select") {
            return SetExpr::Select(Box::new(self.select()));
        }
        self.expected("SELECT");
        SetExpr::Select(Box::new(empty_select(self.here())))
    }

    fn value_rows(&mut self) -> Vec<Vec<Expr>> {
        let mut rows = Vec::new();
        loop {
            if !self.eat_punct("(") {
                self.expected("'('");
                break;
            }
            let mut row = Vec::new();
            if !self.at_punct(")") {
                loop {
                    row.push(self.expr());
                    if !self.eat_punct(",") {
                        break;
                    }
                }
            }
            self.expect_punct(")");
            rows.push(row);
            if !self.eat_punct(",") {
                break;
            }
        }
        rows
    }

    fn select(&mut self) -> Select {
        let kw = self.toks[self.pos];
        self.pos += 1;
        let start = kw.start;
        let mut sel = empty_select(start);
        sel.select_kw = Self::tok_span(kw);
        if self.eat_kw("all") {
        } else if self.eat_kw("distinct") {
            sel.distinct = true;
            if self.eat_kw("on") {
                self.skip_balanced();
            }
        }
        if self.at_kw("top") && matches!(self.dialect, Dialect::Generic) {
            self.pos += 1;
            if self.at_punct("(") {
                self.skip_balanced();
            } else {
                self.pos += 1;
            }
            self.eat_kw("percent");
        }
        sel.items = self.select_items();
        sel.items_end = if sel.items.is_empty() {
            kw.end
        } else {
            self.prev_end()
        };
        if self.at_kw("from") {
            sel.from_kw = Some(Self::tok_span(self.toks[self.pos]));
            self.pos += 1;
            sel.from = self.table_refs();
        }
        if self.eat_kw("where") {
            sel.where_ = Some(self.expr());
        }
        if self.at_kw("group") && self.at_kw_n(1, "by") {
            self.pos += 2;
            self.eat_kw("all");
            loop {
                if self.at_kw("grouping") && self.at_kw_n(1, "sets") {
                    let t = self.toks[self.pos];
                    self.pos += 2;
                    let args = self.grouping_sets();
                    let span = Span::new(t.start, self.prev_end());
                    sel.group_by.push(Expr::Function {
                        name: ObjectName {
                            parts: vec![Ident {
                                name: "GROUPING SETS".into(),
                                quoted: false,
                                span,
                            }],
                            dangling: false,
                            span,
                        },
                        args,
                        distinct: false,
                        star: false,
                        over: false,
                        extra: vec![],
                        span,
                    });
                } else {
                    sel.group_by.push(self.expr());
                }
                if !self.eat_punct(",") {
                    break;
                }
            }
            // MySQL: GROUP BY a WITH ROLLUP.
            if self.at_kw("with") && self.at_kw_n(1, "rollup") {
                self.pos += 2;
            }
        }
        if self.eat_kw("having") {
            sel.having = Some(self.expr());
        }
        if self.at_kw("window") {
            // WINDOW w AS (...), ...: named windows; the expressions inside are skipped.
            self.pos += 1;
            loop {
                self.ident(true);
                self.expect_kw("as");
                if self.at_punct("(") {
                    self.skip_balanced();
                }
                if !self.eat_punct(",") {
                    break;
                }
            }
        }
        if self.eat_kw("qualify") {
            sel.qualify = Some(self.expr());
        }
        // DuckDB: USING SAMPLE 10% (a sampling clause, not modeled).
        if self.at_kw("using") && self.at_kw_n(1, "sample") {
            self.pos += 2;
            while let Some(t) = self.peek() {
                if t.is(self.src, ")")
                    || t.is(self.src, ";")
                    || (t.kind == TokenKind::Word
                        && matches!(
                            self.text(t).to_ascii_uppercase().as_str(),
                            "ORDER"
                                | "LIMIT"
                                | "OFFSET"
                                | "UNION"
                                | "INTERSECT"
                                | "EXCEPT"
                                | "FETCH"
                        ))
                {
                    break;
                }
                if t.is(self.src, "(") {
                    self.skip_balanced();
                } else {
                    self.pos += 1;
                }
            }
        }
        sel.span = Span::new(start, self.prev_end());
        sel
    }

    /// `(a, (b, c), ())` of GROUPING SETS: the expressions, flattened.
    fn grouping_sets(&mut self) -> Vec<Expr> {
        let mut out = Vec::new();
        if !self.eat_punct("(") {
            self.expected("'('");
            return out;
        }
        loop {
            if self.at_punct(")") {
                break;
            }
            if self.at_punct("(") {
                match self.paren_expr() {
                    Expr::Tuple(items, _) => out.extend(items),
                    Expr::Nested(e, _) => out.push(*e),
                    other => out.push(other),
                }
            } else {
                out.push(self.expr());
            }
            if !self.eat_punct(",") {
                break;
            }
        }
        self.expect_punct(")");
        out
    }

    /// `col = expr, (a, b) = (...)`: the assignments of UPDATE SET, ON CONFLICT DO UPDATE SET and
    /// MERGE ... UPDATE SET.
    fn assignments(&mut self) -> Vec<(ObjectName, Expr)> {
        let mut set = Vec::new();
        loop {
            if self.at_punct("(") {
                let names = self.idents_in_parens();
                let target = ObjectName {
                    span: names.first().map_or(Span::default(), |n| n.span),
                    parts: names,
                    dangling: false,
                };
                if self.peek().is_some_and(|t| t.is(self.src, "=")) {
                    self.pos += 1;
                }
                let e = self.expr();
                set.push((target, e));
            } else {
                let target = self.object_name();
                if target.is_empty() {
                    self.expected("a column name");
                    break;
                }
                if self.peek().is_some_and(|t| t.is(self.src, "=")) {
                    self.pos += 1;
                } else {
                    self.expected("'='");
                }
                let e = self.expr();
                set.push((target, e));
            }
            if !self.eat_punct(",") {
                break;
            }
        }
        set
    }

    fn select_items(&mut self) -> Vec<SelectItem> {
        let mut items = Vec::new();
        let mut after_comma = false;
        loop {
            if self.at_end() || self.at_kw("from") {
                if items.is_empty() || after_comma {
                    self.expected("an expression");
                }
                break;
            }
            let start = self.here();
            if self.peek().is_some_and(|t| t.is(self.src, "*")) {
                let t = self.toks[self.pos];
                self.pos += 1;
                items.push(SelectItem::Wildcard(Self::tok_span(t)));
                self.skip_wildcard_modifiers();
            } else if let Some(item) = self.qualified_wildcard() {
                items.push(item);
            } else {
                let before = self.pos;
                let expr = self.expr();
                let alias = self.alias(true);
                if self.pos == before && matches!(expr, Expr::Error(_)) {
                    // Nothing could be read here: stop, the caller reports what follows.
                    break;
                }
                items.push(SelectItem::Expr {
                    expr,
                    alias,
                    span: Span::new(start, self.prev_end()),
                });
            }
            after_comma = self.eat_punct(",");
            if !after_comma {
                break;
            }
        }
        items
    }

    /// DuckDB / BigQuery: `* EXCLUDE (a, b)`, `* REPLACE (expr AS a)`, `* RENAME (a AS b)`.
    fn skip_wildcard_modifiers(&mut self) {
        while (self.at_kw("exclude")
            || self.at_kw("replace")
            || self.at_kw("rename")
            || self.at_kw("except"))
            && (self.at_punct_n(1, "(") || self.at_kw("exclude"))
        {
            self.pos += 1;
            if self.at_punct("(") {
                self.skip_balanced();
            } else {
                self.ident(true);
            }
        }
    }

    /// `t.*` and `schema.t.*`.
    fn qualified_wildcard(&mut self) -> Option<SelectItem> {
        let mut i = 0;
        loop {
            let t = self.peek_at(i)?;
            if !matches!(t.kind, TokenKind::Word | TokenKind::QuotedIdent) {
                return None;
            }
            if !self.at_punct_n(i + 1, ".") {
                return None;
            }
            if self.peek_at(i + 2).is_some_and(|t| t.is(self.src, "*")) {
                break;
            }
            i += 2;
        }
        let start = self.here();
        let mut parts = Vec::new();
        for _ in 0..=(i / 2) {
            let t = self.toks[self.pos];
            parts.push(self.unquote(t));
            self.pos += 2; // name and '.'
        }
        let star = self.toks[self.pos];
        self.pos += 1;
        let name = ObjectName {
            span: Span::new(start, star.start.saturating_sub(1)),
            parts,
            dangling: false,
        };
        let item = SelectItem::QualifiedWildcard(name, Span::new(start, star.end));
        self.skip_wildcard_modifiers();
        Some(item)
    }

    /// `[AS] alias`.
    fn alias(&mut self, allow_string: bool) -> Option<Ident> {
        let t = self.peek()?;
        if t.is_word(self.src, "as") {
            self.pos += 1;
            if let Some(i) = self.ident(true) {
                return Some(i);
            }
            if allow_string && self.peek().is_some_and(|t| t.kind == TokenKind::String) {
                let t = self.toks[self.pos];
                self.pos += 1;
                return Some(Ident {
                    name: self.text(t).trim_matches('\'').to_string(),
                    quoted: true,
                    span: Self::tok_span(t),
                });
            }
            self.expected("an alias");
            return None;
        }
        match t.kind {
            TokenKind::QuotedIdent => self.ident(false),
            TokenKind::Word if !is_reserved(self.text(t)) && !self.is_clause_word(t) => {
                self.ident(false)
            }
            TokenKind::String if allow_string => {
                self.pos += 1;
                Some(Ident {
                    name: self.text(t).trim_matches('\'').to_string(),
                    quoted: true,
                    span: Self::tok_span(t),
                })
            }
            _ => None,
        }
    }

    /// Words that can follow a table or select item and are not an alias although not reserved.
    fn is_clause_word(&self, t: Token) -> bool {
        let upper = self.text(t).to_ascii_uppercase();
        if matches!(upper.as_str(), "USE" | "FORCE" | "IGNORE")
            && (self.at_kw_n(1, "index") || self.at_kw_n(1, "key"))
        {
            return true;
        }
        matches!(
            self.text(t).to_ascii_uppercase().as_str(),
            "INDEXED"
                | "WINDOW"
                | "LATERAL"
                | "TABLESAMPLE"
                | "ASOF"
                | "SEMI"
                | "ANTI"
                | "POSITIONAL"
                | "STRAIGHT_JOIN"
                | "PIVOT"
                | "UNPIVOT"
                | "MINUS"
                | "ESCAPE"
                | "COLLATE"
                | "AT"
                | "FILTER"
                | "WITHIN"
                | "NULLS"
                | "DO"
                | "ONLY"
        )
    }

    // ---- FROM ---------------------------------------------------------------------------

    fn table_refs(&mut self) -> Vec<TableRef> {
        let mut out = Vec::new();
        loop {
            out.push(self.table_with_joins());
            if !self.eat_punct(",") {
                break;
            }
        }
        out
    }

    fn table_with_joins(&mut self) -> TableRef {
        if !self.enter() {
            self.leave();
            return TableRef::Missing(Span::new(self.here(), self.here()));
        }
        let mut left = self.table_primary();
        loop {
            let save = self.pos;
            let natural = self.eat_kw("natural");
            let mut kind = if natural {
                JoinKind::Natural
            } else {
                JoinKind::Inner
            };
            let mut explicit = false;
            for w in ["asof", "positional", "semi", "anti"] {
                if self.at_kw(w) && !natural {
                    self.pos += 1;
                    explicit = true;
                }
            }
            if self.eat_kw("inner") {
                explicit = true;
            } else if self.eat_kw("cross") {
                kind = JoinKind::Cross;
                explicit = true;
            } else if self.eat_kw("left") {
                if !natural {
                    kind = JoinKind::Left;
                }
                self.eat_kw("outer");
                explicit = true;
            } else if self.eat_kw("right") {
                if !natural {
                    kind = JoinKind::Right;
                }
                self.eat_kw("outer");
                explicit = true;
            } else if self.eat_kw("full") {
                if !natural {
                    kind = JoinKind::Full;
                }
                self.eat_kw("outer");
                explicit = true;
            }
            if !self.eat_kw("join") && !self.eat_kw("straight_join") {
                if explicit || natural {
                    // JOIN missing after INNER/LEFT...: the keyword was an alias-like word: back off.
                    self.pos = save;
                }
                break;
            }
            let right = self.table_primary();
            let constraint = if self.eat_kw("on") {
                JoinConstraint::On(self.expr())
            } else if self.eat_kw("using") {
                JoinConstraint::Using(self.idents_in_parens())
            } else {
                JoinConstraint::None
            };
            let span = Span::new(left.span().start, self.prev_end());
            left = TableRef::Join {
                left: Box::new(left),
                kind,
                right: Box::new(right),
                constraint,
                span,
            };
        }
        self.leave();
        left
    }

    fn table_primary(&mut self) -> TableRef {
        let start = self.here();
        let lateral = self.eat_kw("lateral");
        if self.at_punct("(") {
            let next_is_query = self.peek_at(1).is_some_and(|t| {
                t.kind == TokenKind::Word
                    && matches!(
                        self.text(t).to_ascii_uppercase().as_str(),
                        "SELECT" | "WITH" | "VALUES"
                    )
            });
            self.pos += 1;
            if next_is_query
                || self.at_punct("(")
                    && self
                        .peek_at(1)
                        .is_some_and(|t| t.is_word(self.src, "select"))
            {
                let q = self.query();
                self.expect_punct(")");
                let alias = self.alias(false);
                self.skip_alias_columns();
                return TableRef::Subquery {
                    query: Box::new(q),
                    alias,
                    lateral,
                    span: Span::new(start, self.prev_end()),
                };
            }
            let inner = self.table_with_joins();
            self.expect_punct(")");
            return TableRef::Nested(Box::new(inner), Span::new(start, self.prev_end()));
        }
        if self.at_kw("values") {
            self.pos += 1;
            let rows = self.value_rows();
            let q = Query {
                with: None,
                body: SetExpr::Values(rows, Span::new(start, self.prev_end())),
                order_by: vec![],
                limit: None,
                offset: None,
                span: Span::new(start, self.prev_end()),
            };
            let alias = self.alias(false);
            self.skip_alias_columns();
            return TableRef::Subquery {
                query: Box::new(q),
                alias,
                lateral,
                span: Span::new(start, self.prev_end()),
            };
        }
        if let Some(t) = self.peek().filter(|t| t.kind == TokenKind::String) {
            // DuckDB: FROM 'data.parquet' reads a file.
            self.pos += 1;
            let sp = Self::tok_span(t);
            let name = ObjectName {
                parts: vec![Ident {
                    name: self.text(t).trim_matches('\'').to_string(),
                    quoted: true,
                    span: sp,
                }],
                dangling: false,
                span: sp,
            };
            let alias = self.alias(false);
            self.skip_alias_columns();
            return TableRef::Function {
                name,
                args: Vec::new(),
                alias,
                span: Span::new(start, self.prev_end()),
            };
        }
        let name = self.object_name();
        if name.is_empty() {
            self.expected("a table name");
            return TableRef::Missing(Span::new(start, start));
        }
        if self.at_punct("(") && !name.dangling {
            let args = self.call_args(false).0;
            let alias = self.alias(false);
            self.skip_alias_columns();
            return TableRef::Function {
                name,
                args,
                alias,
                span: Span::new(start, self.prev_end()),
            };
        }
        let alias = if name.dangling {
            None
        } else {
            self.alias(false)
        };
        self.skip_alias_columns();
        // TABLESAMPLE method (percent) [REPEATABLE (seed)].
        if self.at_kw("tablesample") {
            self.pos += 1;
            self.ident(true);
            if self.at_punct("(") {
                self.skip_balanced();
            }
            if self.at_kw("repeatable") {
                self.pos += 1;
                if self.at_punct("(") {
                    self.skip_balanced();
                }
            }
        }
        // SQLite: INDEXED BY x / NOT INDEXED; MySQL: USE/FORCE/IGNORE INDEX (...).
        if self.at_kw("indexed") && self.at_kw_n(1, "by") {
            self.pos += 3;
        } else if self.at_kw("not") && self.at_kw_n(1, "indexed") {
            self.pos += 2;
        } else if (self.at_kw("use") || self.at_kw("force") || self.at_kw("ignore"))
            && (self.at_kw_n(1, "index") || self.at_kw_n(1, "key"))
        {
            self.pos += 2;
            if self.at_punct("(") {
                self.skip_balanced();
            }
        }
        TableRef::Table {
            span: Span::new(start, self.prev_end()),
            name,
            alias,
        }
    }

    /// `AS t(a, b)`: the column renames after an alias (not tracked).
    fn skip_alias_columns(&mut self) {
        if self.at_punct("(")
            && self.pos > 0
            && matches!(
                self.toks[self.pos - 1].kind,
                TokenKind::Word | TokenKind::QuotedIdent
            )
            && !self.toks[self.pos - 1].is_word(self.src, "using")
        {
            // Only after an alias: the previous token is the alias name, 2 back is AS or the table.
            let prev = self.toks[self.pos - 1];
            if !is_reserved(self.text(prev)) {
                self.skip_balanced();
            }
        }
    }

    /// Skips a parenthesised group (the caret is at the `(`).
    fn skip_balanced(&mut self) {
        let mut depth = 0usize;
        while let Some(t) = self.peek() {
            self.pos += 1;
            if t.is(self.src, "(") {
                depth += 1;
            } else if t.is(self.src, ")") {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
        }
    }

    // ---- DML ----------------------------------------------------------------------------

    fn returning(&mut self) -> Vec<SelectItem> {
        if self.eat_kw("returning") {
            self.select_items()
        } else {
            Vec::new()
        }
    }

    fn insert(&mut self, with: Option<With>) -> Statement {
        let start = self.here();
        self.pos += 1; // INSERT / REPLACE
        if self.eat_kw("or") {
            self.pos += 1; // REPLACE, IGNORE, ABORT, FAIL, ROLLBACK
        }
        self.eat_kw("ignore");
        if !self.eat_kw("into") {
            self.expected("INTO");
        }
        let table = self.object_name();
        if table.is_empty() {
            self.expected("a table name");
        }
        if self.at_kw("as") && !self.at_kw_n(1, "select") {
            self.pos += 1;
            self.ident(true);
        }
        // DuckDB: INSERT INTO t BY NAME SELECT ...
        if self.at_kw("by") && (self.at_kw_n(1, "name") || self.at_kw_n(1, "position")) {
            self.pos += 2;
        }
        let mut columns = Vec::new();
        let mut columns_span = None;
        if self.at_punct("(")
            && !self
                .peek_at(1)
                .is_some_and(|t| t.is_word(self.src, "select"))
        {
            let s = self.here();
            columns = self.idents_in_parens();
            columns_span = Some(Span::new(s, self.prev_end()));
        }
        let source = if self.at_kw("values") {
            self.pos += 1;
            InsertSource::Values(self.value_rows())
        } else if self.at_kw("set") {
            // MySQL: INSERT INTO t SET a = 1, b = 2.
            self.pos += 1;
            let set = self.assignments();
            columns = set.iter().filter_map(|(n, _)| n.last().cloned()).collect();
            InsertSource::Values(vec![set.into_iter().map(|(_, e)| e).collect()])
        } else if self.at_kw("default") && self.at_kw_n(1, "values") {
            self.pos += 2;
            InsertSource::DefaultValues
        } else if self.at_kw("select") || self.at_kw("with") || self.at_punct("(") {
            InsertSource::Query(Box::new(self.query()))
        } else {
            self.expected("VALUES or SELECT");
            InsertSource::None
        };
        let on_conflict = if self.at_kw("on") {
            self.on_conflict()
        } else {
            None
        };
        let returning = self.returning();
        Statement::Insert(Box::new(Insert {
            with,
            table,
            columns,
            columns_span,
            source,
            on_conflict,
            returning,
            span: Span::new(start, self.prev_end()),
        }))
    }

    fn update(&mut self, with: Option<With>) -> Statement {
        let start = self.here();
        self.pos += 1;
        if self.eat_kw("or") {
            self.pos += 1;
        }
        let table = self.table_with_joins();
        let mut set = Vec::new();
        let set_kw = self
            .peek()
            .filter(|t| t.is_word(self.src, "set"))
            .map(Self::tok_span);
        if self.eat_kw("set") {
            set = self.assignments();
        } else {
            self.expected("SET");
        }
        let from = if self.eat_kw("from") {
            self.table_refs()
        } else {
            Vec::new()
        };
        let where_ = if self.eat_kw("where") {
            Some(self.expr())
        } else {
            None
        };
        self.skip_order_limit();
        let returning = self.returning();
        Statement::Update(Box::new(Update {
            with,
            table,
            set,
            from,
            where_,
            returning,
            set_kw,
            span: Span::new(start, self.prev_end()),
        }))
    }

    /// MySQL `UPDATE ... ORDER BY ... LIMIT n` / `DELETE ... ORDER BY ... LIMIT n`: read, not kept.
    fn skip_order_limit(&mut self) {
        if self.at_kw("order") && self.at_kw_n(1, "by") {
            self.pos += 2;
            self.order_items();
        }
        if self.eat_kw("limit") {
            self.expr();
        }
    }

    /// `ON CONFLICT [(cols) [WHERE p] | ON CONSTRAINT n] DO NOTHING | DO UPDATE SET ... [WHERE p]`
    /// and `ON DUPLICATE KEY UPDATE ...`.
    fn on_conflict(&mut self) -> Option<OnConflict> {
        let start = self.here();
        if self.at_kw_n(1, "conflict") {
            self.pos += 2;
            let mut target = Vec::new();
            let mut target_where = None;
            if self.at_punct("(") {
                self.pos += 1;
                loop {
                    let e = self.expr();
                    if let Expr::Column(n) = &e
                        && let Some(l) = n.last()
                    {
                        target.push(l.clone());
                    }
                    // Operator class, COLLATE, ASC/DESC: skipped.
                    while self.peek().is_some_and(|t| t.kind == TokenKind::Word)
                        && !self.at_punct(",")
                    {
                        self.pos += 1;
                    }
                    if !self.eat_punct(",") {
                        break;
                    }
                }
                self.expect_punct(")");
                if self.eat_kw("where") {
                    target_where = Some(self.expr());
                }
            } else if self.at_kw("on") && self.at_kw_n(1, "constraint") {
                self.pos += 2;
                self.ident(true);
            }
            if !self.eat_kw("do") {
                self.expected("DO");
                return Some(OnConflict {
                    kind: ConflictKind::DoNothing,
                    target,
                    target_where,
                    set: vec![],
                    where_: None,
                    span: Span::new(start, self.prev_end()),
                });
            }
            if self.eat_kw("nothing") {
                return Some(OnConflict {
                    kind: ConflictKind::DoNothing,
                    target,
                    target_where,
                    set: vec![],
                    where_: None,
                    span: Span::new(start, self.prev_end()),
                });
            }
            self.expect_kw("update");
            self.expect_kw("set");
            let set = self.assignments();
            let where_ = if self.eat_kw("where") {
                Some(self.expr())
            } else {
                None
            };
            return Some(OnConflict {
                kind: ConflictKind::DoUpdate,
                target,
                target_where,
                set,
                where_,
                span: Span::new(start, self.prev_end()),
            });
        }
        if self.at_kw_n(1, "duplicate") && self.at_kw_n(2, "key") && self.at_kw_n(3, "update") {
            self.pos += 4;
            let set = self.assignments();
            return Some(OnConflict {
                kind: ConflictKind::DuplicateKeyUpdate,
                target: vec![],
                target_where: None,
                set,
                where_: None,
                span: Span::new(start, self.prev_end()),
            });
        }
        // Something else after ON: skipped up to RETURNING.
        while !self.at_end() && !self.at_kw("returning") {
            if self.at_punct("(") {
                self.skip_balanced();
            } else {
                self.pos += 1;
            }
        }
        None
    }

    /// `MERGE [INTO] target [alias] USING source ON cond WHEN ... THEN ...`.
    fn merge(&mut self) -> Statement {
        let start = self.here();
        self.pos += 1;
        self.eat_kw("into");
        let target = self.table_primary();
        if !self.eat_kw("using") {
            self.expected("USING");
        }
        let source = self.table_primary();
        let on = if self.eat_kw("on") {
            self.expr()
        } else {
            self.expected("ON");
            Expr::Error(Span::new(self.here(), self.here()))
        };
        let mut clauses = Vec::new();
        while self.at_kw("when") {
            let cstart = self.here();
            self.pos += 1;
            let negated = self.eat_kw("not");
            self.expect_kw("matched");
            let mut by_source = false;
            if self.at_kw("by") && (self.at_kw_n(1, "source") || self.at_kw_n(1, "target")) {
                by_source = self.at_kw_n(1, "source");
                self.pos += 2;
            }
            let condition = if self.eat_kw("and") {
                Some(self.expr())
            } else {
                None
            };
            self.expect_kw("then");
            let action = if self.eat_kw("update") {
                self.expect_kw("set");
                MergeAction::Update(self.assignments())
            } else if self.eat_kw("delete") {
                MergeAction::Delete
            } else if self.eat_kw("insert") {
                let columns = if self.at_punct("(") {
                    self.idents_in_parens()
                } else {
                    Vec::new()
                };
                let mut values = Vec::new();
                if self.eat_kw("values") {
                    if self.eat_punct("(") {
                        if !self.at_punct(")") {
                            loop {
                                values.push(self.expr());
                                if !self.eat_punct(",") {
                                    break;
                                }
                            }
                        }
                        self.expect_punct(")");
                    }
                } else if self.at_kw("default") && self.at_kw_n(1, "values") {
                    self.pos += 2;
                }
                MergeAction::Insert { columns, values }
            } else if self.eat_kw("do") {
                self.expect_kw("nothing");
                MergeAction::DoNothing
            } else {
                self.expected("UPDATE, DELETE or INSERT");
                MergeAction::DoNothing
            };
            clauses.push(MergeClause {
                matched: !negated,
                by_source,
                condition,
                action,
                span: Span::new(cstart, self.prev_end()),
            });
        }
        let returning = self.returning();
        Statement::Merge(Box::new(Merge {
            target,
            source,
            on,
            clauses,
            returning,
            span: Span::new(start, self.prev_end()),
        }))
    }

    /// `ALTER TABLE [IF EXISTS] [ONLY] name action[, action]...`.
    fn alter_table(&mut self) -> Statement {
        let start = self.here();
        self.pos += 2;
        if self.at_kw("if") && self.at_kw_n(1, "exists") {
            self.pos += 2;
        }
        self.eat_kw("only");
        let name = self.object_name();
        if name.is_empty() {
            self.expected("a table name");
        }
        let mut actions = Vec::new();
        loop {
            if self.at_end() {
                break;
            }
            let before = self.pos;
            let action = if self.eat_kw("add") {
                if self.at_kw("constraint")
                    || self.at_kw("primary")
                    || self.at_kw("unique")
                    || self.at_kw("foreign")
                    || self.at_kw("check")
                    || self.at_kw("key")
                    || self.at_kw("index")
                    || self.at_kw("fulltext")
                    || self.at_kw("exclude")
                {
                    self.skip_alter_item();
                    AlterAction::Other
                } else {
                    self.eat_kw("column");
                    if self.at_kw("if") && self.at_kw_n(1, "not") && self.at_kw_n(2, "exists") {
                        self.pos += 3;
                    }
                    match self.column_def() {
                        Some(def) => AlterAction::AddColumn(def),
                        None => {
                            self.expected("a column definition");
                            AlterAction::Other
                        }
                    }
                }
            } else if self.at_kw("drop")
                && !self.at_kw_n(1, "constraint")
                && !self.at_kw_n(1, "primary")
                && !self.at_kw_n(1, "foreign")
                && !self.at_kw_n(1, "index")
                && !self.at_kw_n(1, "key")
                && !self.at_kw_n(1, "check")
            {
                self.pos += 1;
                self.eat_kw("column");
                if self.at_kw("if") && self.at_kw_n(1, "exists") {
                    self.pos += 2;
                }
                let col = self.ident(true);
                self.eat_kw("cascade");
                self.eat_kw("restrict");
                match col {
                    Some(c) => AlterAction::DropColumn(c),
                    None => {
                        self.expected("a column name");
                        AlterAction::Other
                    }
                }
            } else if self.eat_kw("rename") {
                if self.eat_kw("column") {
                    let from = self.ident(true);
                    self.expect_kw("to");
                    let to = self.ident(true);
                    match (from, to) {
                        (Some(from), Some(to)) => AlterAction::RenameColumn { from, to },
                        _ => AlterAction::Other,
                    }
                } else if self.eat_kw("to") || self.eat_kw("as") {
                    match self.ident(true) {
                        Some(n) => AlterAction::RenameTable(n),
                        None => AlterAction::Other,
                    }
                } else if self.at_kw("constraint") || self.at_kw("index") || self.at_kw("key") {
                    self.skip_alter_item();
                    AlterAction::Other
                } else {
                    // RENAME a TO b (a column, without COLUMN) or RENAME newname.
                    let first = self.ident(true);
                    if self.eat_kw("to") {
                        match (first, self.ident(true)) {
                            (Some(from), Some(to)) => AlterAction::RenameColumn { from, to },
                            _ => AlterAction::Other,
                        }
                    } else {
                        first.map_or(AlterAction::Other, AlterAction::RenameTable)
                    }
                }
            } else if self.at_kw("alter") {
                self.pos += 1;
                self.eat_kw("column");
                let column = self.ident(true);
                let mut ty = None;
                let mut not_null = None;
                if self.at_kw("set") && self.at_kw_n(1, "not") && self.at_kw_n(2, "null") {
                    self.pos += 3;
                    not_null = Some(true);
                } else if self.at_kw("drop") && self.at_kw_n(1, "not") && self.at_kw_n(2, "null") {
                    self.pos += 3;
                    not_null = Some(false);
                } else if self.at_kw("set") && self.at_kw_n(1, "data") && self.at_kw_n(2, "type") {
                    self.pos += 3;
                    ty = Some(self.type_name());
                } else if self.at_kw("type") || self.at_kw("set") && self.at_kw_n(1, "type") {
                    self.eat_kw("set");
                    self.pos += 1;
                    ty = Some(self.type_name());
                } else if self.at_kw("set") && self.at_kw_n(1, "default")
                    || self.at_kw("drop") && self.at_kw_n(1, "default")
                {
                    self.pos += 2;
                    if self.at_end() || self.at_punct(",") {
                    } else {
                        self.expr();
                    }
                } else {
                    self.skip_alter_item();
                }
                match column {
                    Some(column) => AlterAction::AlterColumn {
                        column,
                        ty,
                        not_null,
                    },
                    None => AlterAction::Other,
                }
            } else if self.eat_kw("modify") {
                self.eat_kw("column");
                match self.column_def() {
                    Some(def) => AlterAction::AlterColumn {
                        column: def.name.clone(),
                        ty: Some(def.ty.clone()),
                        not_null: Some(def.not_null),
                    },
                    None => AlterAction::Other,
                }
            } else if self.eat_kw("change") {
                self.eat_kw("column");
                let from = self.ident(true);
                match (from, self.column_def()) {
                    (Some(from), Some(def)) => AlterAction::ChangeColumn { from, def },
                    _ => AlterAction::Other,
                }
            } else {
                self.skip_alter_item();
                AlterAction::Other
            };
            actions.push(action);
            if !self.eat_punct(",") {
                break;
            }
            if self.pos == before {
                self.pos += 1;
            }
        }
        // Whatever is left (table options, a trailing clause) is not modeled.
        while !self.at_end() {
            if self.at_punct("(") {
                self.skip_balanced();
            } else {
                self.pos += 1;
            }
        }
        Statement::AlterTable(Box::new(AlterTable {
            name,
            actions,
            span: Span::new(start, self.prev_end()),
        }))
    }

    /// Skips one item of an ALTER TABLE list: up to the next comma outside parentheses.
    fn skip_alter_item(&mut self) {
        while !self.at_end() && !self.at_punct(",") {
            if self.at_punct("(") {
                self.skip_balanced();
            } else {
                self.pos += 1;
            }
        }
    }

    fn delete(&mut self, with: Option<With>) -> Statement {
        let start = self.here();
        self.pos += 1;
        if !self.at_kw("from")
            && matches!(self.dialect, Dialect::MySql | Dialect::Generic)
            && self
                .peek()
                .is_some_and(|t| matches!(t.kind, TokenKind::Word | TokenKind::QuotedIdent))
        {
            // MySQL: DELETE t1, t2 FROM t1 JOIN t2 ...: the targets are named again in FROM.
            while !self.at_end() && !self.at_kw("from") {
                self.pos += 1;
            }
        }
        if !self.eat_kw("from") {
            self.expected("FROM");
        }
        let table = self.table_with_joins();
        let using = if self.eat_kw("using") {
            self.table_refs()
        } else {
            Vec::new()
        };
        let where_ = if self.eat_kw("where") {
            Some(self.expr())
        } else {
            None
        };
        self.skip_order_limit();
        let returning = self.returning();
        Statement::Delete(Box::new(Delete {
            with,
            table,
            using,
            where_,
            returning,
            span: Span::new(start, self.prev_end()),
        }))
    }

    // ---- DDL ----------------------------------------------------------------------------

    fn create(&mut self) -> Statement {
        let start = self.here();
        self.pos += 1;
        let mut unique = false;
        loop {
            if self.at_kw("or") && self.at_kw_n(1, "replace") {
                self.pos += 2;
            } else if self.at_kw("temp")
                || self.at_kw("temporary")
                || self.at_kw("virtual")
                || self.at_kw("materialized")
                || self.at_kw("global")
                || self.at_kw("local")
                || self.at_kw("unlogged")
            {
                self.pos += 1;
            } else if self.at_kw("unique") {
                unique = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        let if_not_exists = |p: &mut Self| {
            if p.at_kw("if") && p.at_kw_n(1, "not") && p.at_kw_n(2, "exists") {
                p.pos += 3;
                true
            } else {
                false
            }
        };
        if self.eat_kw("table") {
            let ine = if_not_exists(self);
            let name = self.object_name();
            if name.is_empty() {
                self.expected("a table name");
            }
            let mut ct = CreateTable {
                name,
                if_not_exists: ine,
                columns: vec![],
                constraints: vec![],
                as_query: None,
                span: Span::new(start, start),
            };
            if self.at_punct("(") {
                self.pos += 1;
                self.table_items(&mut ct);
                self.expect_punct(")");
            }
            if self.eat_kw("as") {
                ct.as_query = Some(Box::new(self.query()));
            }
            // WITHOUT ROWID, STRICT, ENGINE=..., PARTITION BY ...: skipped.
            while !self.at_end() {
                if self.at_punct("(") {
                    self.skip_balanced();
                } else {
                    self.pos += 1;
                }
            }
            ct.span = Span::new(start, self.prev_end());
            Statement::CreateTable(Box::new(ct))
        } else if self.eat_kw("index") {
            self.eat_kw("concurrently");
            if_not_exists(self);
            let name = if self.at_kw("on") {
                None
            } else {
                self.ident(false)
            };
            if !self.eat_kw("on") {
                self.expected("ON");
            }
            self.eat_kw("only");
            let table = self.object_name();
            if table.is_empty() {
                self.expected("a table name");
            }
            if self.eat_kw("using") {
                self.ident(true);
            }
            let columns = self.idents_in_parens();
            self.pos = self.toks.len();
            Statement::CreateIndex(Box::new(CreateIndex {
                name,
                table,
                columns,
                unique,
                span: Span::new(start, self.end),
            }))
        } else if self.eat_kw("view") {
            if_not_exists(self);
            let name = self.object_name();
            if name.is_empty() {
                self.expected("a view name");
            }
            let columns = if self.at_punct("(") {
                self.idents_in_parens()
            } else {
                Vec::new()
            };
            let query = if self.eat_kw("as") {
                Some(Box::new(self.query()))
            } else {
                self.expected("AS");
                None
            };
            Statement::CreateView(Box::new(CreateView {
                name,
                columns,
                query,
                span: Span::new(start, self.prev_end()),
            }))
        } else {
            let mut words = vec!["CREATE".to_string()];
            if let Some(t) = self.peek().filter(|t| t.kind == TokenKind::Word) {
                words.push(self.text(t).to_ascii_uppercase());
            }
            self.pos = self.toks.len();
            Statement::Other {
                keyword: words.join(" "),
                target: None,
            }
        }
    }

    fn table_items(&mut self, ct: &mut CreateTable) {
        loop {
            if self.at_punct(")") || self.at_end() {
                break;
            }
            let before = self.pos;
            if self.at_kw("constraint") {
                self.pos += 1;
                self.ident(true);
            }
            if self.at_kw("primary") && self.at_kw_n(1, "key") {
                self.pos += 2;
                ct.constraints
                    .push(TableConstraint::PrimaryKey(self.idents_in_parens()));
            } else if self.at_kw("unique")
                && (self.at_punct_n(1, "(") || self.at_kw_n(1, "key") || self.at_kw_n(1, "index"))
            {
                self.pos += 1;
                self.eat_kw("key");
                self.eat_kw("index");
                if !self.at_punct("(") {
                    self.ident(true);
                }
                ct.constraints
                    .push(TableConstraint::Unique(self.idents_in_parens()));
            } else if self.at_kw("foreign") && self.at_kw_n(1, "key") {
                self.pos += 2;
                let columns = self.idents_in_parens();
                self.expect_kw("references");
                let table = self.object_name();
                let ref_columns = if self.at_punct("(") {
                    self.idents_in_parens()
                } else {
                    Vec::new()
                };
                self.skip_reference_actions();
                ct.constraints.push(TableConstraint::ForeignKey {
                    columns,
                    table,
                    ref_columns,
                });
            } else if self.at_kw("check") && self.at_punct_n(1, "(") {
                self.pos += 1;
                self.pos += 1;
                let e = self.expr();
                self.expect_punct(")");
                ct.constraints.push(TableConstraint::Check(e));
            } else if self.at_kw("key")
                || self.at_kw("index")
                || self.at_kw("fulltext")
                || self.at_kw("exclude")
            {
                // MySQL KEY name (cols), PostgreSQL EXCLUDE: skipped.
                self.pos += 1;
                while !self.at_end() && !self.at_punct(",") && !self.at_punct(")") {
                    if self.at_punct("(") {
                        self.skip_balanced();
                    } else {
                        self.pos += 1;
                    }
                }
            } else if let Some(def) = self.column_def() {
                ct.columns.push(def);
            } else {
                self.expected("a column definition");
                // Skip to the next item.
                while !self.at_end() && !self.at_punct(",") && !self.at_punct(")") {
                    if self.at_punct("(") {
                        self.skip_balanced();
                    } else {
                        self.pos += 1;
                    }
                }
            }
            if !self.eat_punct(",") {
                break;
            }
            if self.pos == before {
                self.pos += 1;
            }
        }
    }

    fn skip_reference_actions(&mut self) {
        loop {
            if self.at_kw("on") && (self.at_kw_n(1, "delete") || self.at_kw_n(1, "update")) {
                self.pos += 2;
                // CASCADE | RESTRICT | NO ACTION | SET NULL | SET DEFAULT
                // CASCADE | RESTRICT | NO ACTION | SET NULL | SET DEFAULT: the first word may be SET or NO.
                if !self.eat_kw("set") {
                    self.eat_kw("no");
                }
                self.pos += 1;
            } else if self.at_kw("match") {
                self.pos += 2;
            } else if self.at_kw("deferrable")
                || self.at_kw("initially")
                || (self.at_kw("not") && self.at_kw_n(1, "deferrable"))
            {
                self.pos += 1;
                if self.at_kw("deferrable") || self.at_kw("deferred") || self.at_kw("immediate") {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn column_def(&mut self) -> Option<ColumnDef> {
        let name = self.ident(false)?;
        let start = name.span.start;
        let ty = self.type_name();
        let mut def = ColumnDef {
            name,
            ty,
            not_null: false,
            primary_key: false,
            unique: false,
            default: None,
            references: None,
            span: Span::new(start, start),
        };
        loop {
            if self.at_kw("constraint") {
                self.pos += 1;
                self.ident(true);
            } else if self.at_kw("not") && self.at_kw_n(1, "null") {
                self.pos += 2;
                def.not_null = true;
            } else if self.at_kw("null") {
                self.pos += 1;
            } else if self.at_kw("primary") && self.at_kw_n(1, "key") {
                self.pos += 2;
                def.primary_key = true;
                def.not_null = true;
                self.eat_kw("asc");
                self.eat_kw("desc");
                if self.at_kw("on") && self.at_kw_n(1, "conflict") {
                    self.pos += 3;
                }
                self.eat_kw("autoincrement");
            } else if self.at_kw("unique") {
                self.pos += 1;
                def.unique = true;
            } else if self.at_kw("default") {
                self.pos += 1;
                def.default = Some(self.expr_bp(BP_OTHER));
            } else if self.at_kw("references") {
                self.pos += 1;
                let table = self.object_name();
                let cols = if self.at_punct("(") {
                    self.idents_in_parens()
                } else {
                    Vec::new()
                };
                self.skip_reference_actions();
                def.references = Some((table, cols));
            } else if self.at_kw("check") && self.at_punct_n(1, "(") {
                self.pos += 2;
                self.expr();
                self.expect_punct(")");
            } else if self.at_kw("collate") {
                self.pos += 2;
            } else if self.at_kw("generated")
                || self.at_kw("auto_increment")
                || self.at_kw("identity")
                || self.at_kw("comment")
                || self.at_kw("on")
                || self.at_kw("unsigned")
                || self.at_kw("stored")
                || self.at_kw("virtual")
            {
                // GENERATED ALWAYS AS (expr) STORED, AUTO_INCREMENT, COMMENT 'x', ON UPDATE ...
                self.pos += 1;
                while self.peek().is_some_and(|t| {
                    (t.kind == TokenKind::Word || t.kind == TokenKind::String)
                        && !matches!(
                            self.text(t).to_ascii_uppercase().as_str(),
                            "NOT"
                                | "NULL"
                                | "PRIMARY"
                                | "UNIQUE"
                                | "DEFAULT"
                                | "REFERENCES"
                                | "CHECK"
                                | "CONSTRAINT"
                                | "COLLATE"
                        )
                }) || self.at_punct("(")
                {
                    if self.at_punct("(") {
                        self.skip_balanced();
                    } else {
                        self.pos += 1;
                    }
                }
            } else if self.at_kw("as") && self.at_punct_n(1, "(") {
                self.pos += 1;
                self.skip_balanced();
            } else {
                break;
            }
        }
        def.span = Span::new(start, self.prev_end());
        Some(def)
    }

    /// A type as written: words, parenthesised sizes, `[]`.
    fn type_name(&mut self) -> String {
        let start = self.here();
        let mut any = false;
        while let Some(t) = self.peek() {
            if t.kind == TokenKind::Word {
                let up = self.text(t).to_ascii_uppercase();
                if matches!(
                    up.as_str(),
                    "NOT"
                        | "NULL"
                        | "PRIMARY"
                        | "UNIQUE"
                        | "DEFAULT"
                        | "REFERENCES"
                        | "CHECK"
                        | "COLLATE"
                        | "CONSTRAINT"
                        | "GENERATED"
                        | "AUTOINCREMENT"
                        | "AUTO_INCREMENT"
                        | "COMMENT"
                        | "ON"
                        | "AS"
                        | "IDENTITY"
                        | "STORED"
                        | "VIRTUAL"
                ) {
                    break;
                }
                any = true;
                self.pos += 1;
            } else if t.is(self.src, "(") && any {
                self.skip_balanced();
            } else if t.is(self.src, "[") || t.is(self.src, "]") {
                self.pos += 1;
            } else {
                break;
            }
        }
        if any {
            self.src[start..self.prev_end()].trim().to_string()
        } else {
            String::new()
        }
    }

    // ---- expressions --------------------------------------------------------------------

    fn expr(&mut self) -> Expr {
        self.expr_bp(0)
    }

    fn expr_bp(&mut self, min: u8) -> Expr {
        if !self.enter() {
            self.leave();
            return Expr::Error(Span::new(self.here(), self.here()));
        }
        let mut left = self.prefix();
        let mut wraps = 0usize;
        while let Some(t) = self.peek() {
            // A flat chain (`a OR b OR c ...`) nests to the left one level per term: a very long
            // one is kept as raw text, so that the walkers and `Drop` stay shallow (SQL-31).
            wraps += 1;
            if wraps > MAX_FLAT_CHAIN {
                let start = left.span().start;
                self.skip_rest_of_expression();
                self.leave();
                return Expr::Raw(Span::new(start, self.prev_end()));
            }
            let text = self.text(t);
            let up = text.to_ascii_uppercase();
            let start = left.span().start;
            // Postfix forms.
            if t.kind == TokenKind::Operator && text == "::" {
                self.pos += 1;
                let ty = self.type_name();
                left = Expr::Cast {
                    expr: Box::new(left),
                    ty,
                    span: Span::new(start, self.prev_end()),
                };
                continue;
            }
            if t.is(self.src, "[") && min <= BP_UNARY {
                self.skip_bracket();
                left = Expr::Raw(Span::new(start, self.prev_end()));
                continue;
            }
            if t.kind == TokenKind::Word && up == "COLLATE" {
                self.pos += 1;
                self.ident(true);
                left = Expr::Raw(Span::new(start, self.prev_end()));
                continue;
            }
            if t.kind == TokenKind::Word
                && up == "AT"
                && self.at_kw_n(1, "time")
                && self.at_kw_n(2, "zone")
            {
                self.pos += 3;
                let z = self.expr_bp(BP_ADD);
                left = Expr::Binary {
                    left: Box::new(left),
                    op: "AT TIME ZONE".into(),
                    right: Box::new(z),
                    span: Span::new(start, self.prev_end()),
                };
                continue;
            }
            // Word operators.
            if t.kind == TokenKind::Word {
                match up.as_str() {
                    "OR" if BP_OR >= min => {
                        left = self.binary(left, "OR", BP_OR + 1);
                        continue;
                    }
                    "AND" if BP_AND >= min => {
                        left = self.binary(left, "AND", BP_AND + 1);
                        continue;
                    }
                    "ISNULL" | "NOTNULL" if BP_CMP >= min => {
                        self.pos += 1;
                        left = Expr::IsNull {
                            expr: Box::new(left),
                            negated: up == "NOTNULL",
                            span: Span::new(start, self.prev_end()),
                        };
                        continue;
                    }
                    "IS" if BP_CMP >= min => {
                        self.pos += 1;
                        let negated = self.eat_kw("not");
                        if self.eat_kw("null") {
                            left = Expr::IsNull {
                                expr: Box::new(left),
                                negated,
                                span: Span::new(start, self.prev_end()),
                            };
                        } else if self.at_kw("distinct") && self.at_kw_n(1, "from") {
                            self.pos += 2;
                            let r = self.expr_bp(BP_CMP + 1);
                            left = Expr::Binary {
                                left: Box::new(left),
                                op: if negated {
                                    "IS NOT DISTINCT FROM"
                                } else {
                                    "IS DISTINCT FROM"
                                }
                                .into(),
                                right: Box::new(r),
                                span: Span::new(start, self.prev_end()),
                            };
                        } else {
                            // TRUE, FALSE, UNKNOWN, or an expression (SQLite).
                            let r = self.expr_bp(BP_CMP + 1);
                            left = Expr::Binary {
                                left: Box::new(left),
                                op: if negated { "IS NOT" } else { "IS" }.into(),
                                right: Box::new(r),
                                span: Span::new(start, self.prev_end()),
                            };
                        }
                        continue;
                    }
                    "NOT" | "IN" | "BETWEEN" | "LIKE" | "ILIKE" | "GLOB" | "REGEXP" | "RLIKE"
                    | "SIMILAR" | "MATCH"
                        if BP_CMP >= min =>
                    {
                        let save = self.pos;
                        let negated = up == "NOT" && {
                            self.pos += 1;
                            true
                        };
                        let kw = self
                            .peek()
                            .map(|t| self.text(t).to_ascii_uppercase())
                            .unwrap_or_default();
                        match kw.as_str() {
                            "IN" => {
                                self.pos += 1;
                                left = self.in_rhs(left, negated, start);
                                continue;
                            }
                            "BETWEEN" => {
                                self.pos += 1;
                                self.eat_kw("symmetric");
                                let low = self.expr_bp(BP_CMP + 1);
                                self.expect_kw("and");
                                let high = self.expr_bp(BP_CMP + 1);
                                left = Expr::Between {
                                    expr: Box::new(left),
                                    low: Box::new(low),
                                    high: Box::new(high),
                                    negated,
                                    span: Span::new(start, self.prev_end()),
                                };
                                continue;
                            }
                            "LIKE" | "ILIKE" | "GLOB" | "REGEXP" | "RLIKE" | "SIMILAR"
                            | "MATCH" => {
                                self.pos += 1;
                                if kw == "SIMILAR" {
                                    self.expect_kw("to");
                                }
                                let r = self.expr_bp(BP_CMP + 1);
                                if self.eat_kw("escape") {
                                    self.expr_bp(BP_CMP + 1);
                                }
                                let op = if negated { format!("NOT {kw}") } else { kw };
                                left = Expr::Binary {
                                    left: Box::new(left),
                                    op,
                                    right: Box::new(r),
                                    span: Span::new(start, self.prev_end()),
                                };
                                continue;
                            }
                            _ => {
                                self.pos = save;
                                break;
                            }
                        }
                    }
                    "OVERLAPS" if BP_CMP >= min => {
                        left = self.binary(left, "OVERLAPS", BP_CMP + 1);
                        continue;
                    }
                    _ => break,
                }
            }
            // PostgreSQL's jsonb `?` (key exists) after an operand; elsewhere `?` is a parameter.
            if t.kind == TokenKind::Param
                && text == "?"
                && matches!(self.dialect, Dialect::Postgres | Dialect::DuckDb)
                && BP_CMP >= min
            {
                left = self.binary(left, "?", BP_CMP + 1);
                continue;
            }
            // Symbol operators.
            if t.kind == TokenKind::Operator {
                let (bp, ok) = match text {
                    "=" | "==" | "<>" | "!=" | "<" | ">" | "<=" | ">=" | "<=>" | "~" | "!~"
                    | "~*" | "!~*" | "&&" | "@>" | "<@" | "@@" | "<->" => (BP_CMP, true),
                    "||" | "|" | "&" | "<<" | ">>" | "->" | "->>" | "#>" | "#>>" | "=>" | ":="
                    | "?|" | "?&" | "#" => (BP_OTHER, true),
                    "+" | "-" => (BP_ADD, true),
                    "*" | "/" | "%" | "//" => (BP_MUL, true),
                    "^" | "**" => (BP_POW, true),
                    // PostgreSQL's other operators (`?`, `@?`, `~~`, `^@`, `<<=`, `-|-` ...) are
                    // lexed whole (SQL-15): all take the comparison's place.
                    _ if matches!(self.dialect, Dialect::Postgres | Dialect::DuckDb)
                        && !matches!(text, "::" | "...") =>
                    {
                        (BP_CMP, true)
                    }
                    _ => (0, false),
                };
                if ok && bp >= min {
                    left = self.binary(left, text, bp + 1);
                    continue;
                }
            }
            break;
        }
        self.leave();
        left
    }

    /// Moves past the rest of the expression: to the `,`, `;` or closing bracket that ends it,
    /// or the clause word that follows it, outside brackets.
    fn skip_rest_of_expression(&mut self) {
        const STOP: &[&str] = &[
            "FROM",
            "WHERE",
            "GROUP",
            "ORDER",
            "HAVING",
            "LIMIT",
            "OFFSET",
            "FETCH",
            "UNION",
            "INTERSECT",
            "EXCEPT",
            "THEN",
            "ELSE",
            "END",
            "WHEN",
            "ON",
            "USING",
            "WINDOW",
            "RETURNING",
            "SET",
            "FOR",
            "INTO",
            "AS",
        ];
        let mut depth = 0usize;
        while let Some(t) = self.peek() {
            if t.is(self.src, "(") || t.is(self.src, "[") {
                depth += 1;
            } else if t.is(self.src, ")") || t.is(self.src, "]") {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            } else if depth == 0
                && (t.is(self.src, ",")
                    || t.is(self.src, ";")
                    || (t.kind == TokenKind::Word
                        && STOP.contains(&self.text(t).to_ascii_uppercase().as_str())))
            {
                break;
            }
            self.pos += 1;
        }
    }

    fn skip_bracket(&mut self) {
        let mut depth = 0usize;
        while let Some(t) = self.peek() {
            self.pos += 1;
            if t.is(self.src, "[") {
                depth += 1;
            } else if t.is(self.src, "]") {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
        }
    }

    fn binary(&mut self, left: Expr, op: &str, rbp: u8) -> Expr {
        let start = left.span().start;
        self.pos += 1;
        let right = self.expr_bp(rbp);
        Expr::Binary {
            left: Box::new(left),
            op: op.to_ascii_uppercase(),
            right: Box::new(right),
            span: Span::new(start, self.prev_end()),
        }
    }

    fn in_rhs(&mut self, left: Expr, negated: bool, start: usize) -> Expr {
        if self.at_punct("(") {
            let is_query = self.peek_at(1).is_some_and(|t| {
                t.kind == TokenKind::Word
                    && matches!(
                        self.text(t).to_ascii_uppercase().as_str(),
                        "SELECT" | "WITH" | "VALUES"
                    )
            });
            self.pos += 1;
            if is_query {
                let q = self.query();
                self.expect_punct(")");
                return Expr::InSubquery {
                    expr: Box::new(left),
                    query: Box::new(q),
                    negated,
                    span: Span::new(start, self.prev_end()),
                };
            }
            let mut list = Vec::new();
            if !self.at_punct(")") {
                loop {
                    list.push(self.expr());
                    if !self.eat_punct(",") {
                        break;
                    }
                }
            }
            self.expect_punct(")");
            return Expr::InList {
                expr: Box::new(left),
                list,
                negated,
                span: Span::new(start, self.prev_end()),
            };
        }
        // IN table (SQLite), IN ?param, IN $1 (arrays).
        let r = self.expr_bp(BP_CMP + 1);
        Expr::InList {
            expr: Box::new(left),
            list: vec![r],
            negated,
            span: Span::new(start, self.prev_end()),
        }
    }

    fn prefix(&mut self) -> Expr {
        let Some(t) = self.peek() else {
            self.expected("an expression");
            return Expr::Error(Span::new(self.end, self.end));
        };
        let text = self.text(t);
        let span = Self::tok_span(t);
        match t.kind {
            TokenKind::Number => {
                self.pos += 1;
                Expr::Literal(Literal::Number(text.to_string()), span)
            }
            TokenKind::String => {
                self.pos += 1;
                let inner = text.trim_matches(|c| c == '\'' || c == '$').to_string();
                Expr::Literal(Literal::String(inner), span)
            }
            TokenKind::Param => {
                self.pos += 1;
                Expr::Param(text.to_string(), span)
            }
            TokenKind::Operator if matches!(text, "-" | "+" | "~" | "!") => {
                self.pos += 1;
                let e = self.expr_bp(BP_UNARY);
                Expr::Unary {
                    op: text.to_string(),
                    span: Span::new(t.start, self.prev_end()),
                    expr: Box::new(e),
                }
            }
            TokenKind::Operator if text == "*" => {
                self.pos += 1;
                Expr::Star(span)
            }
            TokenKind::Punct if text == "(" => self.paren_expr(),
            TokenKind::Punct if text == "[" => {
                // A list literal (DuckDB).
                self.pos += 1;
                let mut items = Vec::new();
                if !self.at_punct("]") {
                    loop {
                        items.push(self.expr());
                        if self.at_kw("for") {
                            // [x * 2 FOR x IN l IF x > 1]: the comprehension is skipped.
                            let mut depth = 0usize;
                            while let Some(n) = self.peek() {
                                if n.is(self.src, "[") {
                                    depth += 1;
                                } else if n.is(self.src, "]") {
                                    if depth == 0 {
                                        break;
                                    }
                                    depth -= 1;
                                }
                                self.pos += 1;
                            }
                        }
                        if !self.eat_punct(",") {
                            break;
                        }
                    }
                }
                self.expect_punct("]");
                Expr::Tuple(items, Span::new(t.start, self.prev_end()))
            }
            TokenKind::Punct if text == "{" => {
                let mut depth = 0usize;
                while let Some(t) = self.peek() {
                    self.pos += 1;
                    if t.is(self.src, "{") {
                        depth += 1;
                    } else if t.is(self.src, "}") {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                }
                Expr::Raw(Span::new(t.start, self.prev_end()))
            }
            TokenKind::QuotedIdent => self.name_or_call(),
            TokenKind::Word => {
                let up = text.to_ascii_uppercase();
                match up.as_str() {
                    "NULL" => {
                        self.pos += 1;
                        Expr::Literal(Literal::Null, span)
                    }
                    "TRUE" | "FALSE" => {
                        self.pos += 1;
                        Expr::Literal(Literal::Bool(up == "TRUE"), span)
                    }
                    "DEFAULT" => {
                        self.pos += 1;
                        Expr::Raw(span)
                    }
                    "NOT" => {
                        self.pos += 1;
                        let e = self.expr_bp(BP_NOT);
                        Expr::Unary {
                            op: "NOT".into(),
                            span: Span::new(t.start, self.prev_end()),
                            expr: Box::new(e),
                        }
                    }
                    "EXISTS" if self.at_punct_n(1, "(") => {
                        self.pos += 2;
                        let q = self.query();
                        self.expect_punct(")");
                        Expr::Exists(Box::new(q), Span::new(t.start, self.prev_end()))
                    }
                    "CASE" => self.case_expr(),
                    "CAST" | "TRY_CAST" if self.at_punct_n(1, "(") => {
                        self.pos += 2;
                        let e = self.expr();
                        self.expect_kw("as");
                        let ty = self.type_name();
                        self.expect_punct(")");
                        Expr::Cast {
                            expr: Box::new(e),
                            ty,
                            span: Span::new(t.start, self.prev_end()),
                        }
                    }
                    "EXTRACT" if self.at_punct_n(1, "(") => {
                        self.pos += 2;
                        self.pos += 1; // the field
                        self.expect_kw("from");
                        let e = self.expr();
                        self.expect_punct(")");
                        Expr::Function {
                            name: ObjectName {
                                parts: vec![Ident {
                                    name: "extract".into(),
                                    quoted: false,
                                    span,
                                }],
                                dangling: false,
                                span,
                            },
                            args: vec![e],
                            distinct: false,
                            star: false,
                            over: false,
                            extra: vec![],
                            span: Span::new(t.start, self.prev_end()),
                        }
                    }
                    "INTERVAL" if !self.at_punct_n(1, "(") => {
                        self.pos += 1;
                        if self.peek().is_some_and(|t| {
                            t.kind == TokenKind::String || t.kind == TokenKind::Number
                        }) {
                            self.pos += 1;
                            if self.peek().is_some_and(|t| {
                                t.kind == TokenKind::Word
                                    && matches!(
                                        self.text(t).to_ascii_uppercase().as_str(),
                                        "YEAR"
                                            | "MONTH"
                                            | "DAY"
                                            | "HOUR"
                                            | "MINUTE"
                                            | "SECOND"
                                            | "WEEK"
                                            | "MICROSECOND"
                                            | "YEARS"
                                            | "MONTHS"
                                            | "DAYS"
                                            | "HOURS"
                                            | "MINUTES"
                                            | "SECONDS"
                                    )
                            }) {
                                self.pos += 1;
                            }
                        } else {
                            self.expr_bp(BP_ADD);
                            if self.peek().is_some_and(|t| {
                                t.kind == TokenKind::Word && !is_reserved(self.text(t))
                            }) {
                                self.pos += 1;
                            }
                        }
                        Expr::Raw(Span::new(t.start, self.prev_end()))
                    }
                    "DATE" | "TIME" | "TIMESTAMP" | "TIMESTAMPTZ" | "DATETIME"
                        if self.peek_at(1).is_some_and(|n| n.kind == TokenKind::String) =>
                    {
                        self.pos += 2;
                        Expr::Raw(Span::new(t.start, self.prev_end()))
                    }
                    "ARRAY" | "ANY" | "ALL" | "SOME"
                        if self.at_punct_n(1, "(")
                            && self.peek_at(2).is_some_and(|n| {
                                n.kind == TokenKind::Word
                                    && matches!(
                                        self.text(n).to_ascii_uppercase().as_str(),
                                        "SELECT" | "WITH" | "VALUES"
                                    )
                            }) =>
                    {
                        self.pos += 2;
                        let q = self.query();
                        self.expect_punct(")");
                        Expr::Subquery(Box::new(q), Span::new(t.start, self.prev_end()))
                    }
                    "ARRAY" if self.at_punct_n(1, "[") => {
                        self.pos += 1;
                        self.prefix()
                    }
                    "CURRENT_DATE" | "CURRENT_TIME" | "CURRENT_TIMESTAMP" | "LOCALTIME"
                    | "LOCALTIMESTAMP" | "CURRENT_USER" | "SESSION_USER"
                        if !self.at_punct_n(1, "(") =>
                    {
                        self.pos += 1;
                        Expr::Function {
                            name: ObjectName {
                                parts: vec![Ident {
                                    name: text.to_string(),
                                    quoted: false,
                                    span,
                                }],
                                dangling: false,
                                span,
                            },
                            args: vec![],
                            distinct: false,
                            star: false,
                            over: false,
                            extra: vec![],
                            span,
                        }
                    }
                    _ if is_reserved(text) && !self.at_punct_n(1, "(") => {
                        self.expected("an expression");
                        Expr::Error(Span::new(t.start, t.start))
                    }
                    _ => self.name_or_call(),
                }
            }
            _ => {
                self.expected("an expression");
                Expr::Error(Span::new(t.start, t.start))
            }
        }
    }

    fn paren_expr(&mut self) -> Expr {
        let start = self.here();
        self.pos += 1;
        let is_query = self.peek().is_some_and(|t| {
            t.kind == TokenKind::Word
                && matches!(
                    self.text(t).to_ascii_uppercase().as_str(),
                    "SELECT" | "WITH" | "VALUES"
                )
        });
        if is_query {
            let q = self.query();
            self.expect_punct(")");
            return Expr::Subquery(Box::new(q), Span::new(start, self.prev_end()));
        }
        if self.at_punct(")") {
            self.pos += 1;
            return Expr::Tuple(vec![], Span::new(start, self.prev_end()));
        }
        let first = self.expr();
        if self.at_punct(",") {
            let mut items = vec![first];
            while self.eat_punct(",") {
                items.push(self.expr());
            }
            self.expect_punct(")");
            return Expr::Tuple(items, Span::new(start, self.prev_end()));
        }
        self.expect_punct(")");
        Expr::Nested(Box::new(first), Span::new(start, self.prev_end()))
    }

    fn case_expr(&mut self) -> Expr {
        let start = self.here();
        self.pos += 1;
        let operand = if self.at_kw("when") {
            None
        } else {
            Some(Box::new(self.expr()))
        };
        let mut whens = Vec::new();
        while self.eat_kw("when") {
            let c = self.expr();
            self.expect_kw("then");
            let r = self.expr();
            whens.push((c, r));
        }
        let else_ = if self.eat_kw("else") {
            Some(Box::new(self.expr()))
        } else {
            None
        };
        self.expect_kw("end");
        Expr::Case {
            operand,
            whens,
            else_,
            span: Span::new(start, self.prev_end()),
        }
    }

    /// `name`, `a.b`, `f(...)`, `a.f(...)`.
    fn name_or_call(&mut self) -> Expr {
        let start = self.here();
        let mut name = self.object_name();
        if name.is_empty()
            && self.at_punct_n(1, "(")
            && self.peek().is_some_and(|t| t.kind == TokenKind::Word)
        {
            // A function named like a reserved word: LEFT(s, 2), RIGHT(s, 2).
            if let Some(i) = self.ident(true) {
                name = ObjectName {
                    span: i.span,
                    parts: vec![i],
                    dangling: false,
                };
            }
        }
        if name.is_empty() {
            self.expected("an expression");
            return Expr::Error(Span::new(start, start));
        }
        if self.at_punct("(") && !name.dangling {
            let allow_from = matches!(
                name.last().map(|n| n.name.to_ascii_lowercase()).as_deref(),
                Some("substring" | "trim" | "overlay" | "position" | "substr")
            );
            let (args, distinct, star, mut extra) = self.call_args(allow_from);
            let mut over = false;
            // FILTER (WHERE ...), WITHIN GROUP (ORDER BY ...), OVER (...) | OVER name.
            loop {
                if self.at_kw("filter") && self.at_punct_n(1, "(") {
                    self.pos += 2;
                    if self.eat_kw("where") {
                        extra.push(self.expr());
                    }
                    self.expect_punct(")");
                } else if self.at_kw("within") && self.at_kw_n(1, "group") {
                    self.pos += 2;
                    if self.eat_punct("(") {
                        if self.eat_kw("order") {
                            self.expect_kw("by");
                            extra.extend(self.order_items().into_iter().map(|o| o.expr));
                        }
                        self.expect_punct(")");
                    }
                } else if self.at_kw("over") {
                    self.pos += 1;
                    over = true;
                    if self.at_punct("(") {
                        self.window_spec(&mut extra);
                    } else {
                        self.ident(true);
                    }
                } else if (self.at_kw("ignore") || self.at_kw("respect"))
                    && self.at_kw_n(1, "nulls")
                {
                    self.pos += 2;
                } else {
                    break;
                }
            }
            return Expr::Function {
                name,
                args,
                distinct,
                star,
                over,
                extra,
                span: Span::new(start, self.prev_end()),
            };
        }
        Expr::Column(name)
    }

    fn window_spec(&mut self, extra: &mut Vec<Expr>) {
        self.pos += 1; // (
        if self.peek().is_some_and(|t| {
            t.kind == TokenKind::Word
                && !matches!(
                    self.text(t).to_ascii_uppercase().as_str(),
                    "PARTITION" | "ORDER" | "ROWS" | "RANGE" | "GROUPS"
                )
        }) {
            self.pos += 1;
        }
        if self.at_kw("partition") && self.at_kw_n(1, "by") {
            self.pos += 2;
            loop {
                extra.push(self.expr());
                if !self.eat_punct(",") {
                    break;
                }
            }
        }
        if self.at_kw("order") && self.at_kw_n(1, "by") {
            self.pos += 2;
            extra.extend(self.order_items().into_iter().map(|o| o.expr));
        }
        // The frame: ROWS BETWEEN 1 PRECEDING AND CURRENT ROW.
        let mut depth = 0usize;
        while let Some(t) = self.peek() {
            if t.is(self.src, "(") {
                depth += 1;
            } else if t.is(self.src, ")") {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            self.pos += 1;
        }
        self.expect_punct(")");
    }

    /// `(args)` of a call: the arguments, DISTINCT, whether `*` was the argument, and the
    /// expressions of an `ORDER BY` inside.
    fn call_args(&mut self, allow_from: bool) -> (Vec<Expr>, bool, bool, Vec<Expr>) {
        self.pos += 1; // (
        let mut args = Vec::new();
        let mut extra = Vec::new();
        let mut star = false;
        let distinct = self.eat_kw("distinct");
        if !distinct {
            self.eat_kw("all");
        }
        if self.at_punct(")") {
            self.pos += 1;
            return (args, distinct, star, extra);
        }
        loop {
            if self.peek().is_some_and(|t| t.is(self.src, "*"))
                && (self.at_punct_n(1, ")") || self.at_punct_n(1, ","))
            {
                self.pos += 1;
                star = true;
            } else if self.at_kw("order") && self.at_kw_n(1, "by") {
                self.pos += 2;
                extra.extend(self.order_items().into_iter().map(|o| o.expr));
                break;
            } else {
                let before = self.pos;
                args.push(self.expr());
                // MySQL GROUP_CONCAT(x ORDER BY y SEPARATOR ','), json_object(k VALUE v).
                if self.at_kw("order") && self.at_kw_n(1, "by") {
                    continue;
                }
                if self.at_kw("separator") {
                    self.pos += 1;
                    self.expr();
                }
                if self.pos == before {
                    break;
                }
            }
            if !self.eat_punct(",") {
                break;
            }
        }
        // Leftovers of the call (FROM in substring(s FROM 2), SEPARATOR, VALUE): skipped up to the
        // closing parenthesis, but not into the clauses of the statement around it.
        let mut depth = 0usize;
        while let Some(t) = self.peek() {
            if t.is(self.src, "(") {
                depth += 1;
            } else if t.is(self.src, ")") {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            } else if depth == 0 && t.kind == TokenKind::Word {
                let up = self.text(t).to_ascii_uppercase();
                if matches!(
                    up.as_str(),
                    "WHERE"
                        | "GROUP"
                        | "HAVING"
                        | "LIMIT"
                        | "UNION"
                        | "INTERSECT"
                        | "EXCEPT"
                        | "SELECT"
                        | "JOIN"
                        | "ON"
                        | "RETURNING"
                        | "ORDER"
                ) || (up == "FROM" && !allow_from)
                {
                    break;
                }
            }
            self.pos += 1;
        }
        self.expect_punct(")");
        (args, distinct, star, extra)
    }
}

fn empty_select(at: usize) -> Select {
    Select {
        distinct: false,
        items: vec![],
        from: vec![],
        where_: None,
        group_by: vec![],
        having: None,
        qualify: None,
        select_kw: Span::new(at, at),
        items_end: at,
        from_kw: None,
        span: Span::new(at, at),
    }
}

fn empty_query(at: usize) -> Query {
    Query {
        with: None,
        body: SetExpr::Select(Box::new(empty_select(at))),
        order_by: vec![],
        limit: None,
        offset: None,
        span: Span::new(at, at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(src: &str) -> ParsedStatement {
        parse_statement(src, Dialect::Generic)
    }

    fn select_of(s: &ParsedStatement) -> &Select {
        match &s.stmt {
            Statement::Query(q) => match &q.body {
                SetExpr::Select(s) => s,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_select_with_everything() {
        let s = first(
            "SELECT DISTINCT c.name, count(*) AS n, o.total * 1.1 total FROM customers c LEFT JOIN orders o ON o.customer_id = c.id AND o.total > 0 WHERE c.name LIKE 'A%' GROUP BY c.name HAVING count(*) > 1 ORDER BY n DESC, 1 LIMIT 10 OFFSET 5",
        );
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let sel = select_of(&s);
        assert!(sel.distinct && sel.items.len() == 3);
        match &sel.items[1] {
            SelectItem::Expr {
                alias: Some(a),
                expr: Expr::Function { star, .. },
                ..
            } => assert!(a.name == "n" && *star),
            other => panic!("{other:?}"),
        }
        match &sel.items[2] {
            SelectItem::Expr { alias: Some(a), .. } => assert_eq!(a.name, "total"),
            other => panic!("{other:?}"),
        }
        match &sel.from[0] {
            TableRef::Join {
                kind: JoinKind::Left,
                left,
                right,
                constraint: JoinConstraint::On(_),
                ..
            } => {
                assert!(matches!(&**left, TableRef::Table { alias: Some(a), .. } if a.name == "c"));
                assert!(
                    matches!(&**right, TableRef::Table { alias: Some(a), .. } if a.name == "o")
                );
            }
            other => panic!("{other:?}"),
        }
        assert!(sel.where_.is_some() && sel.group_by.len() == 1 && sel.having.is_some());
        let Statement::Query(q) = &s.stmt else {
            unreachable!()
        };
        assert!(
            q.order_by.len() == 2 && q.order_by[0].desc && q.limit.is_some() && q.offset.is_some()
        );
    }

    #[test]
    fn ctes_subqueries_and_set_operations() {
        let s = first(
            "WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM t WHERE n < 5), u AS (SELECT * FROM x) SELECT * FROM t JOIN (SELECT id FROM u) s ON s.id = t.n WHERE EXISTS (SELECT 1 FROM y WHERE y.a = t.n) AND t.n IN (SELECT n FROM t) UNION SELECT 0, 0",
        );
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let Statement::Query(q) = &s.stmt else {
            panic!()
        };
        let with = q.with.as_ref().unwrap();
        assert!(with.recursive && with.ctes.len() == 2 && with.ctes[0].columns.len() == 1);
        assert!(matches!(
            q.body,
            SetExpr::SetOp {
                op: SetOp::Union,
                all: false,
                ..
            }
        ));
    }

    #[test]
    fn expressions_of_every_kind() {
        for sql in [
            "SELECT CASE WHEN a > 1 THEN 'x' WHEN a IS NULL THEN 'n' ELSE 'y' END, CASE a WHEN 1 THEN 2 END",
            "SELECT CAST(a AS varchar(10)), a::int, b::timestamp with time zone, a[1], x -> 'k' ->> 'j'",
            "SELECT a BETWEEN 1 AND 2 AND b NOT BETWEEN 3 AND 4, c NOT IN (1, 2, 3), d NOT LIKE 'x%' ESCAPE '!', e IS NOT NULL, f IS DISTINCT FROM g",
            "SELECT sum(x) OVER (PARTITION BY a ORDER BY b ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) AS s, rank() OVER w FROM t WINDOW w AS (ORDER BY z)",
            "SELECT count(DISTINCT a), string_agg(b, ',' ORDER BY c), count(*) FILTER (WHERE d > 1) FROM t",
            "SELECT -a + +b * (c - d) / 2 % 3 ^ 2, NOT a OR b AND c, a || b || 'x', INTERVAL '1 day', DATE '2020-01-01', EXTRACT(year FROM d)",
            "SELECT ?, ?2, :name, @p, $1 FROM t WHERE a = $2 AND b = :b",
            "SELECT (SELECT max(a) FROM t2), (1, 2), ROW(1, 2), ARRAY[1, 2], current_date, a.b.c, \"Odd Name\".x FROM t",
        ] {
            let s = parse_statement(sql, Dialect::Postgres);
            assert!(s.errors.is_empty(), "{sql}: {:?}", s.errors);
        }
    }

    #[test]
    fn and_binds_tighter_than_or() {
        let s = first("SELECT 1 WHERE a = 1 OR b = 2 AND c = 3");
        let sel = select_of(&s);
        match sel.where_.as_ref().unwrap() {
            Expr::Binary { op, right, .. } => {
                assert_eq!(op, "OR");
                assert!(matches!(&**right, Expr::Binary { op, .. } if op == "AND"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn insert_update_delete_parse_into_their_statement_nodes() {
        let s = first("INSERT INTO t (a, b) VALUES (1, 'x'), (2, 'y') RETURNING id");
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let Statement::Insert(i) = &s.stmt else {
            panic!()
        };
        assert!(
            i.columns.len() == 2
                && matches!(&i.source, InsertSource::Values(r) if r.len() == 2)
                && i.returning.len() == 1
        );
        let s = first("INSERT INTO t SELECT * FROM u ON CONFLICT (a) DO UPDATE SET b = excluded.b");
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let s = first("UPDATE t SET a = 1, b = b + 1 FROM u WHERE t.id = u.id");
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let Statement::Update(u) = &s.stmt else {
            panic!()
        };
        assert!(u.set.len() == 2 && u.from.len() == 1 && u.where_.is_some());
        let s = first("DELETE FROM t USING u WHERE t.id = u.id RETURNING *");
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let Statement::Delete(d) = &s.stmt else {
            panic!()
        };
        assert!(d.using.len() == 1 && d.where_.is_some());
        let s = first("INSERT OR REPLACE INTO t DEFAULT VALUES");
        assert!(s.errors.is_empty(), "{:?}", s.errors);
    }

    #[test]
    fn create_table_index_view_drop_and_explain_parse_into_their_nodes() {
        let s = first(
            "CREATE TABLE IF NOT EXISTS orders (id INTEGER PRIMARY KEY AUTOINCREMENT, customer_id integer NOT NULL REFERENCES customers (id) ON DELETE CASCADE, total numeric(10, 2) DEFAULT 0, created timestamp with time zone, note text, CONSTRAINT pk UNIQUE (customer_id, created), FOREIGN KEY (customer_id) REFERENCES customers (id), CHECK (total >= 0))",
        );
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        let Statement::CreateTable(t) = &s.stmt else {
            panic!()
        };
        assert_eq!(t.columns.len(), 5);
        assert!(
            t.columns[0].primary_key && t.columns[1].not_null && t.columns[1].references.is_some()
        );
        assert_eq!(t.columns[2].ty, "numeric(10, 2)");
        assert_eq!(t.columns[3].ty, "timestamp with time zone");
        assert_eq!(t.constraints.len(), 3);
        let s = first("CREATE UNIQUE INDEX IF NOT EXISTS ix ON orders (customer_id, created DESC)");
        let Statement::CreateIndex(i) = &s.stmt else {
            panic!()
        };
        assert!(i.unique && i.columns.len() == 2 && i.table.text() == "orders");
        let s = first("CREATE OR REPLACE VIEW v (a) AS SELECT x FROM t");
        let Statement::CreateView(v) = &s.stmt else {
            panic!()
        };
        assert!(v.query.is_some() && v.columns.len() == 1);
        let s = first("DROP TABLE IF EXISTS main.x");
        assert!(
            matches!(&s.stmt, Statement::Other { keyword, target: Some(t) } if keyword == "DROP TABLE" && t.text() == "main.x")
        );
        let s = first("EXPLAIN QUERY PLAN SELECT 1");
        assert!(matches!(s.stmt, Statement::Explain(_)));
    }

    #[test]
    fn incomplete_statements_keep_what_they_have() {
        // The caret sits after `u.`: the FROM clause is still read.
        let s = first("SELECT u. FROM users u");
        let sel = select_of(&s);
        assert!(
            matches!(&sel.items[0], SelectItem::Expr { expr: Expr::Column(n), .. } if n.dangling && n.parts.len() == 1)
        );
        assert!(
            matches!(&sel.from[0], TableRef::Table { name, alias: Some(a), .. } if name.text() == "users" && a.name == "u")
        );
        // Nothing after SELECT.
        let s = first("SELECT FROM users");
        assert!(!s.errors.is_empty());
        assert!(matches!(&select_of(&s).from[0], TableRef::Table { .. }));
        // A join with no table.
        let s = first("SELECT * FROM a JOIN ");
        assert!(
            matches!(&select_of(&s).from[0], TableRef::Join { right, .. } if matches!(**right, TableRef::Missing(_)))
        );
        // A WHERE with no expression.
        let s = first("SELECT * FROM a WHERE");
        assert!(!s.errors.is_empty() && select_of(&s).where_.is_some());
        // Open parentheses.
        let s = first("SELECT * FROM (SELECT a FROM b");
        assert!(!s.errors.is_empty());
    }

    #[test]
    fn syntax_errors_say_what_was_expected() {
        let s = first("SELECT * FROM t WHERE a = ");
        assert!(
            s.errors[0].message.starts_with("Expected an expression"),
            "{:?}",
            s.errors
        );
        let s = first("SELECT 1 2");
        assert!(
            s.errors[0].message.contains("Unexpected '2'"),
            "{:?}",
            s.errors
        );
        let s = first("UPDATE t a = 1");
        assert!(
            s.errors.iter().any(|e| e.message.contains("SET")),
            "{:?}",
            s.errors
        );
    }

    #[test]
    fn scripts_split_at_semicolons_not_inside_strings_or_blocks() {
        let src = "SELECT 'a;b'; -- c; d\nSELECT 2;\nCREATE TRIGGER tr AFTER INSERT ON t BEGIN UPDATE u SET a = CASE WHEN 1 THEN 2 END; DELETE FROM v; END;\nSELECT 3";
        let sc = parse_script(src, Dialect::Sqlite);
        assert_eq!(
            sc.statements.len(),
            4,
            "{:?}",
            sc.statements
                .iter()
                .map(|s| s.span.text(src))
                .collect::<Vec<_>>()
        );
        assert!(sc.statements[2].span.text(src).ends_with("END"));
        assert!(sc.statements[0].terminator.is_some() && sc.statements[3].terminator.is_none());
        let sc = parse_script("BEGIN; SELECT 1; COMMIT;", Dialect::Sqlite);
        assert_eq!(sc.statements.len(), 3);
        let sc = parse_script(
            "DELIMITER //\nCREATE PROCEDURE p() BEGIN SELECT 1; SELECT 2; END//\nDELIMITER ;\nSELECT 3;",
            Dialect::MySql,
        );
        let texts: Vec<_> = sc.statements.iter().map(|s| s.span.text("DELIMITER //\nCREATE PROCEDURE p() BEGIN SELECT 1; SELECT 2; END//\nDELIMITER ;\nSELECT 3;")).collect();
        assert_eq!(texts.len(), 4, "{texts:?}");
        assert!(texts[1].starts_with("CREATE PROCEDURE") && texts[1].ends_with("END"));
    }

    #[test]
    fn deep_nesting_does_not_overflow_the_stack() {
        let sql = format!("SELECT {}1{}", "(".repeat(5000), ")".repeat(5000));
        let s = parse_statement(&sql, Dialect::Generic);
        assert!(!s.errors.is_empty());
    }

    #[test]
    fn a_large_script_parses_fast() {
        // SQL-40: the time for 4N statements stays near 4x the time for N (no machine speed).
        let run = |n: usize| {
            let mut sql = String::new();
            for i in 0..n {
                sql.push_str(&format!("SELECT a{i}, b FROM t{i} WHERE c = {i};\n"));
            }
            let t = std::time::Instant::now();
            let sc = parse_script(&sql, Dialect::Generic);
            assert_eq!(sc.statements.len(), n);
            t.elapsed()
        };
        crate::sqltools::support_sql::assert_scales_linearly(run);
    }
}
