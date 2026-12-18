//! The SQL formatter: clauses on lines of their own, a select list item per line, joins and
//! conditions indented, keywords in the case you choose.  It works on tokens, so it formats
//! incomplete or invalid statements too, keeps every comment, and gives the same text when it is
//! run on its own output.

use super::dialect::Dialect;
use super::lexer::{Token, TokenKind, tokenize};
use super::parser::split_statements;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Upper,
    Lower,
    /// As written.
    Preserve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommaStyle {
    /// `a,` at the end of the line.
    Trailing,
    /// `, a` at the start of the next line.
    Leading,
}

#[derive(Clone, Debug)]
pub struct FormatOptions {
    pub keyword_case: Case,
    /// The case of function names (`count`, `COUNT`): as written by default.
    pub function_case: Case,
    /// Spaces per indent level (ignored with `use_tabs`).
    pub indent: usize,
    pub use_tabs: bool,
    pub comma: CommaStyle,
    /// Put each item of a select list (and SET list, FROM list) on a line of its own when there is more than one.
    pub one_item_per_line: bool,
    /// Blank lines between statements.
    pub blank_lines: usize,
}

impl Default for FormatOptions {
    fn default() -> Self {
        FormatOptions {
            keyword_case: Case::Upper,
            function_case: Case::Preserve,
            indent: 4,
            use_tabs: false,
            comma: CommaStyle::Trailing,
            one_item_per_line: true,
            blank_lines: 1,
        }
    }
}

/// Formats a whole script.
pub fn format(text: &str, dialect: Dialect, opts: &FormatOptions) -> String {
    let toks = tokenize(text, dialect);
    let ranges = split_statements(text, &toks, dialect);
    let mut f = Fmt {
        src: text,
        opts,
        out: String::new(),
        line_indent: 0,
        at_line_start: true,
        last_code_end: 0,
        after_line_comment: false,
        pending_break: None,
        lead_pad: false,
        carry_end: None,
        carried_blank: false,
    };
    let mut first = true;
    for r in &ranges {
        let slice = &toks[r.first..r.end];
        if r.directive {
            if !first {
                f.blank_lines();
            }
            first = false;
            let start = slice.first().map_or(0, |t| t.start);
            let end = slice.last().map_or(start, |t| t.end);
            f.out.push_str(text[start..end].trim_end());
            f.out.push('\n');
            f.at_line_start = true;
            continue;
        }
        let has_code = slice.iter().any(|t| !t.is_comment());
        if !has_code && r.terminator.is_none() {
            f.comments_only(slice, !first);
            first = false;
            continue;
        }
        if !first {
            f.gap(slice);
        }
        first = false;
        f.statement(slice, r.terminator.map(|t| &text[t.start..t.end]));
    }
    while f.out.ends_with("\n\n") {
        f.out.pop();
    }
    if !f.out.is_empty() && !f.out.ends_with('\n') {
        f.out.push('\n');
    }
    f.out
}

struct Fmt<'a> {
    src: &'a str,
    opts: &'a FormatOptions,
    out: String,
    /// The indent level of the line being written.
    line_indent: usize,
    at_line_start: bool,
    /// The end (in the source) of the last code token written.
    last_code_end: usize,
    /// A `--` comment was just written: the next thing starts a line.
    after_line_comment: bool,
    /// A line break owed before the next code (so a trailing comment can still join the line).
    pending_break: Option<usize>,
    /// The first item after a leading-comma list keyword is padded to line up with the `, `.
    lead_pad: bool,
    /// The source position the previous statement's line ended at, when a comment of this one trails it.
    carry_end: Option<usize>,
    /// A comment trailed the previous statement's `;`: a blank line follows it.
    carried_blank: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clause {
    None,
    With,
    Select,
    From,
    Join,
    On,
    Where,
    Having,
    Qualify,
    GroupBy,
    OrderBy,
    Limit,
    Values,
    Insert,
    Update,
    Set,
    Delete,
    Returning,
    CreateTable,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Top,
    Subquery,
    /// A parenthesis inside an expression: no breaks.
    Group,
    /// The column list of CREATE TABLE: one per line.
    Columns,
}

struct Frame {
    kind: Kind,
    /// The indent level of the clause keywords.
    base: usize,
    clause: Clause,
    /// The current list puts an item on each line.
    multi: bool,
    /// The indent level of the line the `(` was on.
    open_line: usize,
    between: bool,
    case_depth: usize,
    with_list: bool,
}

impl Frame {
    fn new(kind: Kind, base: usize, open_line: usize) -> Frame {
        Frame {
            kind,
            base,
            clause: Clause::None,
            multi: false,
            open_line,
            between: false,
            case_depth: 0,
            with_list: false,
        }
    }
}

/// One thing to lay out.
#[derive(Clone, Debug)]
enum Item {
    Tok(usize),
    Comment(usize),
    /// A clause keyword made of one or more words (`GROUP BY`, `LEFT OUTER JOIN`, `SELECT DISTINCT`).
    Clause(Clause, Vec<usize>),
}

#[derive(Clone, Debug)]
struct Prev {
    kind: TokenKind,
    text: String,
    up: String,
}

/// Words that are keywords wherever they stand (functions and names are left alone).
fn is_format_keyword(up: &str) -> bool {
    super::dialect::is_reserved(up)
        || matches!(
            up,
            "INSERT"
                | "UPDATE"
                | "DELETE"
                | "CREATE"
                | "TABLE"
                | "VIEW"
                | "INDEX"
                | "DROP"
                | "ALTER"
                | "VALUES"
                | "NULL"
                | "TRUE"
                | "FALSE"
                | "ASC"
                | "DESC"
                | "UNIQUE"
                | "PRIMARY"
                | "KEY"
                | "FOREIGN"
                | "REFERENCES"
                | "DEFAULT"
                | "CHECK"
                | "CONSTRAINT"
                | "IF"
                | "EXISTS"
                | "CAST"
                | "CASE"
                | "WHEN"
                | "THEN"
                | "ELSE"
                | "END"
                | "RECURSIVE"
                | "PARTITION"
                | "FILTER"
                | "WITHIN"
                | "EXPLAIN"
                | "BEGIN"
                | "COMMIT"
                | "ROLLBACK"
                | "TRANSACTION"
                | "PRAGMA"
                | "VACUUM"
                | "RETURNING"
                | "OFFSET"
                | "ROWS"
                | "ROW"
                | "LATERAL"
                | "TEMP"
                | "TEMPORARY"
                | "IGNORE"
                | "CONFLICT"
                | "DO"
                | "NOTHING"
                | "AUTOINCREMENT"
                | "TO"
                | "ESCAPE"
                | "ILIKE"
                | "GLOB"
                | "REGEXP"
                | "SIMILAR"
                | "NULLS"
                | "FIRST"
                | "LAST"
                | "UNBOUNDED"
                | "PRECEDING"
                | "FOLLOWING"
                | "CURRENT"
                | "RANGE"
                | "GROUPS"
                | "MATERIALIZED"
                | "NATURAL"
                | "OUTER"
        )
}

/// Keywords after which `(` opens a group (with a space), not a call.
fn paren_after_keyword(up: &str) -> bool {
    matches!(
        up,
        "IN" | "EXISTS"
            | "AND"
            | "OR"
            | "NOT"
            | "ON"
            | "AS"
            | "FROM"
            | "JOIN"
            | "WHERE"
            | "VALUES"
            | "USING"
            | "SELECT"
            | "WHEN"
            | "THEN"
            | "ELSE"
            | "OVER"
            | "FILTER"
            | "ALL"
            | "ANY"
            | "SOME"
            | "UNION"
            | "INTERSECT"
            | "EXCEPT"
            | "BETWEEN"
            | "LIKE"
            | "IS"
            | "HAVING"
            | "BY"
            | "SET"
            | "INTO"
            | "WITH"
            | "KEY"
            | "CHECK"
            | "REFERENCES"
            | "UNIQUE"
            | "DISTINCT"
            | "RETURNING"
            | "LATERAL"
            | "LIMIT"
            | "OFFSET"
            | "CASE"
            | "DEFAULT"
            | "CONSTRAINT"
            | "INNER"
            | "LEFT"
            | "RIGHT"
            | "FULL"
            | "CROSS"
            | "QUALIFY"
            | "WINDOW"
            | "WITHIN"
            | "ILIKE"
            | "GLOB"
            | "REGEXP"
            | "TABLE"
            | "PARTITION"
            | "ORDER"
            | "GROUP"
            | "ESCAPE"
            | "DO"
    )
}

fn is_join_word(up: &str) -> bool {
    matches!(
        up,
        "JOIN"
            | "INNER"
            | "LEFT"
            | "RIGHT"
            | "FULL"
            | "CROSS"
            | "NATURAL"
            | "OUTER"
            | "STRAIGHT_JOIN"
            | "ASOF"
            | "SEMI"
            | "ANTI"
            | "POSITIONAL"
    )
}

/// Groups the tokens of a statement into items: comments, clause keywords, other tokens.
fn build_items(src: &str, toks: &[Token]) -> Vec<Item> {
    let code: Vec<usize> = (0..toks.len()).filter(|i| !toks[*i].is_comment()).collect();
    let up = |i: usize| toks[i].text(src).to_ascii_uppercase();
    let is_word = |i: usize| toks[i].kind == TokenKind::Word;
    let mut items = Vec::with_capacity(toks.len());
    let mut consumed: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut k = 0;
    for (i, t) in toks.iter().enumerate() {
        if t.is_comment() {
            items.push(Item::Comment(i));
            continue;
        }
        if consumed.contains(&i) {
            continue;
        }
        if k < code.len() && code[k] != i {
            k = code.iter().position(|c| *c == i).unwrap_or(k);
        }
        let nxt = |n: usize| code.get(k + n).copied().filter(|c| is_word(*c));
        let prev_up = if k > 0 {
            up(code[k - 1])
        } else {
            String::new()
        };
        let mut clause: Option<(Clause, Vec<usize>)> = None;
        if is_word(i) {
            let u = up(i);
            let next_up = |n: usize| nxt(n).map(up).unwrap_or_default();
            match u.as_str() {
                "SELECT" => {
                    let mut w = vec![i];
                    if matches!(next_up(1).as_str(), "DISTINCT" | "ALL") {
                        w.push(nxt(1).unwrap());
                    }
                    clause = Some((Clause::Select, w));
                }
                "INSERT" => {
                    let mut w = vec![i];
                    let mut n = 1;
                    if next_up(1) == "OR" {
                        w.extend(nxt(1));
                        w.extend(nxt(2));
                        n = 3;
                    }
                    if next_up(n) == "INTO" {
                        w.extend(nxt(n));
                    }
                    clause = Some((Clause::Insert, w));
                }
                "REPLACE" if next_up(1) == "INTO" => {
                    clause = Some((Clause::Insert, vec![i, nxt(1).unwrap()]))
                }
                "DELETE" => {
                    let mut w = vec![i];
                    if next_up(1) == "FROM" {
                        w.extend(nxt(1));
                    }
                    clause = Some((Clause::Delete, w));
                }
                "UPDATE" if prev_up != "DO" && prev_up != "FOR" => {
                    clause = Some((Clause::Update, vec![i]))
                }
                "FROM" if prev_up != "DISTINCT" => clause = Some((Clause::From, vec![i])),
                "WHERE" => clause = Some((Clause::Where, vec![i])),
                "HAVING" => clause = Some((Clause::Having, vec![i])),
                "QUALIFY" => clause = Some((Clause::Qualify, vec![i])),
                "LIMIT" | "OFFSET" | "FETCH" => clause = Some((Clause::Limit, vec![i])),
                "VALUES" => clause = Some((Clause::Values, vec![i])),
                "SET" => clause = Some((Clause::Set, vec![i])),
                "RETURNING" => clause = Some((Clause::Returning, vec![i])),
                "WINDOW" => clause = Some((Clause::Other, vec![i])),
                "GROUP" if next_up(1) == "BY" => {
                    clause = Some((Clause::GroupBy, vec![i, nxt(1).unwrap()]))
                }
                "ORDER" if next_up(1) == "BY" => {
                    clause = Some((Clause::OrderBy, vec![i, nxt(1).unwrap()]))
                }
                "UNION" | "INTERSECT" | "EXCEPT" => {
                    let mut w = vec![i];
                    if matches!(next_up(1).as_str(), "ALL" | "DISTINCT") {
                        w.extend(nxt(1));
                    }
                    clause = Some((Clause::Other, w));
                }
                "WITH" if k == 0 || prev_up == "(" => {
                    let mut w = vec![i];
                    if next_up(1) == "RECURSIVE" {
                        w.extend(nxt(1));
                    }
                    clause = Some((Clause::With, w));
                }
                w if is_join_word(w) => {
                    // Join words up to JOIN.
                    let mut ws = vec![i];
                    let mut n = 1;
                    let mut ends = w == "JOIN" || w == "STRAIGHT_JOIN";
                    while !ends {
                        match nxt(n) {
                            Some(c) if is_join_word(&up(c)) => {
                                ws.push(c);
                                ends = matches!(up(c).as_str(), "JOIN");
                                n += 1;
                            }
                            _ => break,
                        }
                    }
                    if ends {
                        clause = Some((Clause::Join, ws));
                    }
                }
                _ => {}
            }
        }
        match clause {
            Some((c, w)) => {
                for x in &w[1..] {
                    consumed.insert(*x);
                }
                items.push(Item::Clause(c, w));
            }
            None => items.push(Item::Tok(i)),
        }
    }
    items
}

impl Fmt<'_> {
    fn indent_str(&self, level: usize) -> String {
        if self.opts.use_tabs {
            "\t".repeat(level)
        } else {
            " ".repeat(level * self.opts.indent)
        }
    }

    fn newline(&mut self, level: usize) {
        while self.out.ends_with(' ') || self.out.ends_with('\t') {
            self.out.pop();
        }
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        self.out.push_str(&self.indent_str(level));
        self.line_indent = level;
        self.at_line_start = true;
        self.after_line_comment = false;
        self.pending_break = None;
    }

    /// The line a comment ended: the next code starts a new line (after a blank one when the comment trailed a `;`).
    fn break_after_comment(&mut self) {
        if std::mem::take(&mut self.carried_blank) {
            self.blank_lines();
            self.line_indent = 0;
        } else {
            self.newline(self.line_indent);
        }
        self.after_line_comment = false;
    }

    /// Breaks the line now if a break is owed.
    fn flush_break(&mut self) {
        if let Some(level) = self.pending_break.take() {
            self.newline(level);
            if std::mem::take(&mut self.lead_pad) {
                self.out.push_str("  ");
            }
        }
    }

    fn blank_lines(&mut self) {
        self.pending_break = None;
        while self.out.ends_with(' ') {
            self.out.pop();
        }
        if !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        for _ in 0..self.opts.blank_lines {
            self.out.push('\n');
        }
        self.at_line_start = true;
    }

    /// Between two statements; none when the next one's first comment trails the previous `;`.
    fn gap(&mut self, slice: &[Token]) {
        let trailing = slice.first().is_some_and(|t| {
            t.is_comment() && !self.src[self.last_code_end..t.start].contains('\n')
        });
        if trailing {
            // The comment joins the line of the previous statement's `;`.
            if self.out.ends_with('\n') {
                self.out.pop();
            }
            self.at_line_start = false;
            self.carry_end = Some(self.last_code_end);
        } else {
            self.blank_lines();
        }
    }

    fn comments_only(&mut self, slice: &[Token], after_statement: bool) {
        for (i, t) in slice.iter().enumerate() {
            let text = t.text(self.src).trim_end();
            if i == 0 && after_statement && !self.src[self.last_code_end..t.start].contains('\n') {
                self.out.push(' ');
            } else if i == 0 && after_statement {
                self.blank_lines();
            }
            self.out.push_str(text);
            self.out.push('\n');
            self.at_line_start = true;
        }
    }

    fn put(&mut self, s: &str) {
        self.out.push_str(s);
        self.at_line_start = false;
    }

    fn case_word(&self, text: &str, case: Case) -> String {
        match case {
            Case::Upper => text.to_ascii_uppercase(),
            Case::Lower => text.to_ascii_lowercase(),
            Case::Preserve => text.to_string(),
        }
    }

    /// Top-level commas of the list that starts after `items[at]`: up to the next clause or the closing parenthesis.
    fn list_commas(&self, items: &[Item], toks: &[Token], at: usize) -> usize {
        let mut depth = 0usize;
        let mut n = 0;
        for it in &items[at + 1..] {
            match it {
                Item::Clause(..) if depth == 0 => break,
                Item::Tok(i) => {
                    let t = &toks[*i];
                    let s = t.text(self.src);
                    if t.kind == TokenKind::Punct {
                        match s {
                            "(" => depth += 1,
                            ")" => {
                                if depth == 0 {
                                    break;
                                }
                                depth -= 1;
                            }
                            "," if depth == 0 => n += 1,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        n
    }

    fn statement(&mut self, toks: &[Token], terminator: Option<&str>) {
        let src = self.src;
        let items = build_items(src, toks);
        let mut frames: Vec<Frame> = vec![Frame::new(Kind::Top, 0, 0)];
        if self.carry_end.is_none() {
            self.at_line_start = true;
        }
        self.line_indent = 0;
        self.after_line_comment = false;
        let mut prev: Option<Prev> = None;
        let mut prev_unary = false;
        let mut chain_head = String::new();
        let mut prev_src_end: Option<usize> = self.carry_end.take();
        self.carried_blank = prev_src_end.is_some();
        let first_code_up = toks
            .iter()
            .find(|t| !t.is_comment())
            .map(|t| t.text(src).to_ascii_uppercase())
            .unwrap_or_default();
        let mut words_of_stmt: Vec<String> = Vec::new();
        for t in toks.iter().filter(|t| !t.is_comment()).take(6) {
            words_of_stmt.push(t.text(src).to_ascii_uppercase());
        }
        let create_table = first_code_up == "CREATE" && words_of_stmt.iter().any(|w| w == "TABLE");
        let create_index = first_code_up == "CREATE" && words_of_stmt.iter().any(|w| w == "INDEX");

        for (n, item) in items.iter().enumerate() {
            let fi = frames.len() - 1;
            match item {
                Item::Comment(i) => {
                    let t = &toks[*i];
                    let text = t.text(src).trim_end();
                    let own = prev_src_end.is_none_or(|e| src[e..t.start].contains('\n'));
                    let level = {
                        let f = &frames[fi];
                        if f.kind == Kind::Group {
                            f.base + 1
                        } else if f.clause == Clause::None {
                            f.base
                        } else {
                            f.base + 1
                        }
                    };
                    if own {
                        if std::mem::take(&mut self.carried_blank) {
                            self.pending_break = None;
                            self.blank_lines();
                        } else if let Some(l) = self.pending_break.take() {
                            self.newline(l);
                        } else if !self.at_line_start || self.after_line_comment {
                            self.newline(level);
                        }
                    } else if !self.at_line_start {
                        self.out.push(' ');
                    }
                    self.put(text);
                    if t.kind == TokenKind::LineComment || self.carried_blank {
                        self.after_line_comment = true;
                    } else if own {
                        self.newline(level);
                    }
                    prev_src_end = Some(t.end);
                    continue;
                }
                Item::Clause(clause, words) => {
                    let first = &toks[words[0]];
                    let last = &toks[*words.last().unwrap()];
                    let stmt_level = matches!(frames[fi].kind, Kind::Top | Kind::Subquery);
                    let up0 = first.text(src).to_ascii_uppercase();
                    let breaks = stmt_level
                        && !(*clause == Clause::With && frames[fi].clause != Clause::None);
                    if self.after_line_comment {
                        self.break_after_comment();
                    }
                    self.flush_break();
                    if !breaks {
                        // Inside an expression (OVER (ORDER BY ...), SUBSTRING(x FROM 2)): the words as they are.
                        for (k, w) in words.iter().enumerate() {
                            let tw = &toks[*w];
                            if k > 0
                                || (!self.at_line_start
                                    && self.wants_space(
                                        &prev,
                                        tw,
                                        &chain_head,
                                        prev_unary,
                                        create_index,
                                    ))
                            {
                                self.out.push(' ');
                            }
                            let shown = self.case_word(tw.text(src), self.opts.keyword_case);
                            self.put(&shown);
                        }
                        prev = Some(Prev {
                            kind: TokenKind::Word,
                            text: last.text(src).to_string(),
                            up: last.text(src).to_ascii_uppercase(),
                        });
                        prev_unary = false;
                        prev_src_end = Some(last.end);
                        self.last_code_end = last.end;
                        continue;
                    }
                    let base = frames[fi].base;
                    if matches!(
                        up0.as_str(),
                        "SELECT" | "INSERT" | "REPLACE" | "UPDATE" | "DELETE" | "VALUES"
                    ) && frames[fi].with_list
                    {
                        frames[fi].with_list = false;
                    }
                    // Joins sit one level in; every other clause at the base.
                    let level = if *clause == Clause::Join {
                        base + 1
                    } else {
                        base
                    };
                    let mut start_new = !self.at_line_start;
                    if *clause == Clause::With && n == 0 {
                        start_new = false;
                    }
                    if start_new {
                        self.newline(level);
                    }
                    for (k, w) in words.iter().enumerate() {
                        let tw = &toks[*w];
                        if k > 0 {
                            self.out.push(' ');
                        }
                        let shown = self.case_word(tw.text(src), self.opts.keyword_case);
                        self.put(&shown);
                    }
                    let f = &mut frames[fi];
                    f.clause = *clause;
                    f.between = false;
                    f.case_depth = 0;
                    if *clause == Clause::With {
                        f.with_list = true;
                    }
                    if *clause != Clause::Join {
                        f.multi = matches!(
                            clause,
                            Clause::Select | Clause::From | Clause::Set | Clause::Returning
                        ) && self.list_commas(&items, toks, n) > 0;
                    }
                    if frames[fi].multi && self.opts.one_item_per_line && *clause != Clause::Join {
                        self.pending_break = Some(base + 1);
                        self.lead_pad = self.opts.comma == CommaStyle::Leading;
                        prev_unary = true;
                    } else {
                        prev_unary = false;
                    }
                    prev = Some(Prev {
                        kind: TokenKind::Word,
                        text: last.text(src).to_string(),
                        up: last.text(src).to_ascii_uppercase(),
                    });
                    prev_src_end = Some(last.end);
                    self.last_code_end = last.end;
                    continue;
                }
                Item::Tok(i) => {
                    let t = &toks[*i];
                    let text = t.text(src);
                    let up = text.to_ascii_uppercase();
                    let is_word = t.kind == TokenKind::Word;
                    let next_up = items[n + 1..]
                        .iter()
                        .find_map(|x| match x {
                            Item::Tok(j) => Some(toks[*j].text(src).to_ascii_uppercase()),
                            Item::Clause(_, w) => Some(toks[w[0]].text(src).to_ascii_uppercase()),
                            Item::Comment(_) => None,
                        })
                        .unwrap_or_default();
                    if self.after_line_comment {
                        self.break_after_comment();
                    }
                    self.flush_break();
                    let pu = prev.as_ref().map(|p| p.up.clone()).unwrap_or_default();

                    // ---- parentheses ----
                    if t.kind == TokenKind::Punct && text == "(" {
                        let sub_next = matches!(next_up.as_str(), "SELECT" | "WITH" | "VALUES");
                        let is_sub = sub_next
                            && !(frames[fi].clause == Clause::Values
                                && frames[fi].kind == Kind::Top)
                            && !matches!(pu.as_str(), "CAST" | "COUNT");
                        let sp = !self.at_line_start
                            && self.wants_space(&prev, t, &chain_head, prev_unary, create_index);
                        if sp {
                            self.out.push(' ');
                        }
                        let open_line = self.line_indent;
                        self.put("(");
                        if is_sub {
                            let base = open_line + 1;
                            frames.push(Frame::new(Kind::Subquery, base, open_line));
                            self.pending_break = Some(base);
                        } else if create_table
                            && frames[fi].kind == Kind::Top
                            && frames[fi].clause == Clause::CreateTable
                        {
                            frames.push(Frame::new(Kind::Columns, open_line, open_line));
                            self.pending_break = Some(open_line + 1);
                        } else {
                            let base = frames[fi].base;
                            frames.push(Frame::new(Kind::Group, base, open_line));
                        }
                        prev = Some(Prev {
                            kind: t.kind,
                            text: text.to_string(),
                            up,
                        });
                        prev_unary = false;
                        prev_src_end = Some(t.end);
                        self.last_code_end = t.end;
                        continue;
                    }
                    if t.kind == TokenKind::Punct && text == ")" {
                        self.pending_break = None;
                        if frames.len() > 1 {
                            let f = frames.pop().unwrap();
                            if matches!(f.kind, Kind::Subquery | Kind::Columns) {
                                self.newline(f.open_line);
                            }
                        }
                        self.put(")");
                        prev = Some(Prev {
                            kind: t.kind,
                            text: text.to_string(),
                            up,
                        });
                        prev_unary = false;
                        prev_src_end = Some(t.end);
                        self.last_code_end = t.end;
                        continue;
                    }
                    // ---- commas ----
                    if t.kind == TokenKind::Punct && text == "," {
                        let f = &frames[fi];
                        let listing = matches!(f.kind, Kind::Top | Kind::Subquery)
                            && ((f.multi && self.opts.one_item_per_line)
                                || f.with_list
                                || f.clause == Clause::Values);
                        if listing || f.kind == Kind::Columns {
                            let with_comma = f.with_list && f.clause == Clause::With;
                            let lvl = if with_comma { f.base } else { f.base + 1 };
                            let leading = self.opts.comma == CommaStyle::Leading
                                && !f.with_list
                                && f.clause != Clause::Values;
                            if leading {
                                self.newline(lvl);
                                self.put(", ");
                                prev_unary = true;
                            } else {
                                self.put(",");
                                self.pending_break = Some(lvl);
                                prev_unary = true;
                            }
                        } else {
                            self.put(",");
                            prev_unary = false;
                        }
                        prev = Some(Prev {
                            kind: t.kind,
                            text: text.to_string(),
                            up,
                        });
                        prev_src_end = Some(t.end);
                        self.last_code_end = t.end;
                        continue;
                    }

                    // ---- words inside a statement level frame ----
                    if is_word {
                        let f = &mut frames[fi];
                        match up.as_str() {
                            "CASE" => f.case_depth += 1,
                            "END" if f.case_depth > 0 => f.case_depth -= 1,
                            "BETWEEN" => f.between = true,
                            _ => {}
                        }
                        if up == "TABLE"
                            && create_table
                            && f.kind == Kind::Top
                            && f.clause == Clause::None
                        {
                            f.clause = Clause::CreateTable;
                        }
                        let stmt_level = matches!(f.kind, Kind::Top | Kind::Subquery);
                        if stmt_level && matches!(f.clause, Clause::Join) && up == "ON" {
                            f.clause = Clause::On;
                        }
                        if stmt_level
                            && matches!(up.as_str(), "AND" | "OR")
                            && matches!(
                                f.clause,
                                Clause::Where | Clause::Having | Clause::Qualify | Clause::On
                            )
                            && f.case_depth == 0
                        {
                            if up == "AND" && f.between {
                                f.between = false;
                            } else {
                                let lvl = if f.clause == Clause::On {
                                    f.base + 2
                                } else {
                                    f.base + 1
                                };
                                self.newline(lvl);
                                let shown = self.case_word(text, self.opts.keyword_case);
                                self.put(&shown);
                                prev = Some(Prev {
                                    kind: t.kind,
                                    text: text.to_string(),
                                    up,
                                });
                                prev_unary = false;
                                prev_src_end = Some(t.end);
                                self.last_code_end = t.end;
                                continue;
                            }
                        } else if up == "AND" && f.between {
                            f.between = false;
                        }
                    }

                    // ---- an ordinary token ----
                    let unary = self.is_unary(t, text, &prev, prev_unary);
                    if !self.at_line_start
                        && self.wants_space(&prev, t, &chain_head, prev_unary, create_index)
                    {
                        self.out.push(' ');
                    }
                    let shown = self.render(t, text, &up, &next_up);
                    self.put(&shown);
                    if matches!(t.kind, TokenKind::Word | TokenKind::QuotedIdent)
                        && !prev
                            .as_ref()
                            .is_some_and(|p| p.kind == TokenKind::Punct && p.text == ".")
                    {
                        chain_head = pu;
                    }
                    prev = Some(Prev {
                        kind: t.kind,
                        text: text.to_string(),
                        up,
                    });
                    prev_unary = unary;
                    prev_src_end = Some(t.end);
                    self.last_code_end = t.end;
                }
            }
        }
        self.pending_break = None;
        // The terminator goes right after the last code (before a comment that trails it).
        if let Some(term) = terminator {
            let code_end = self.out.trim_end_matches([' ', '\t', '\n']).len();
            // A trailing `--` comment on the last line: the `;` goes before it.
            let line_start = self.out[..code_end].rfind('\n').map_or(0, |p| p + 1);
            let last_line = &self.out[line_start..code_end];
            let comment_at = if self.after_line_comment
                || last_line.contains("--")
                || last_line.contains("/*")
            {
                find_trailing_comment(last_line).map(|k| line_start + k)
            } else {
                None
            };
            match comment_at {
                Some(at) if at > line_start => {
                    let head = self.out[..at].trim_end().to_string();
                    let tail = self.out[at..code_end].to_string();
                    self.out.clear();
                    self.out.push_str(&head);
                    self.out.push_str(term);
                    self.out.push(' ');
                    self.out.push_str(&tail);
                }
                _ => {
                    self.out.truncate(code_end);
                    self.out.push_str(term);
                }
            }
        }
        while self.out.ends_with(' ') || self.out.ends_with('\t') {
            self.out.pop();
        }
        if !self.out.ends_with('\n') {
            self.out.push('\n');
        }
        self.at_line_start = true;
        self.after_line_comment = false;
    }

    fn is_unary(&self, t: &Token, text: &str, prev: &Option<Prev>, prev_unary: bool) -> bool {
        if t.kind != TokenKind::Operator || !matches!(text, "-" | "+" | "~" | "!") {
            return false;
        }
        match prev {
            None => true,
            Some(p) => {
                let _ = prev_unary;
                match p.kind {
                    TokenKind::Operator => true,
                    TokenKind::Punct => matches!(p.text.as_str(), "(" | "," | "["),
                    TokenKind::Word => {
                        is_format_keyword(&p.up)
                            && !matches!(
                                p.up.as_str(),
                                "NULL" | "TRUE" | "FALSE" | "END" | "CURRENT"
                            )
                    }
                    _ => false,
                }
            }
        }
    }

    /// Whether a space goes between `prev` and `cur`.
    fn wants_space(
        &self,
        prev: &Option<Prev>,
        cur: &Token,
        chain_head: &str,
        prev_unary: bool,
        create_index: bool,
    ) -> bool {
        let Some(p) = prev else { return false };
        let ct = cur.text(self.src);
        if cur.kind == TokenKind::Punct && matches!(ct, ")" | "," | ";" | "]" | ".") {
            return false;
        }
        if cur.kind == TokenKind::Operator && ct == "::" {
            return false;
        }
        if p.kind == TokenKind::Operator && p.text == "::" {
            return false;
        }
        if p.kind == TokenKind::Punct && matches!(p.text.as_str(), "(" | "[" | ".") {
            return false;
        }
        if prev_unary
            && (p.kind == TokenKind::Operator || (p.kind == TokenKind::Punct && p.text == ","))
        {
            return false;
        }
        if cur.kind == TokenKind::Punct && ct == "(" {
            return match p.kind {
                TokenKind::Operator | TokenKind::Punct => {
                    p.text == "," || p.kind == TokenKind::Operator
                }
                TokenKind::Word => {
                    if paren_after_keyword(&p.up) {
                        true
                    } else {
                        // `INTO t (a, b)`, `CREATE TABLE t (...)`, `ON t (cols)` of CREATE INDEX: a name, not a call.
                        matches!(chain_head, "INTO" | "TABLE" | "EXISTS" | "VIEW" | "UPDATE")
                            || (create_index && chain_head == "ON")
                    }
                }
                TokenKind::QuotedIdent => {
                    matches!(chain_head, "INTO" | "TABLE" | "EXISTS" | "VIEW" | "UPDATE")
                        || (create_index && chain_head == "ON")
                }
                _ => false,
            };
        }
        if cur.kind == TokenKind::Punct && ct == "[" {
            return !matches!(p.kind, TokenKind::Word | TokenKind::QuotedIdent)
                && !(p.kind == TokenKind::Punct && matches!(p.text.as_str(), ")" | "]"));
        }
        // `t.*`, `count(*)`.
        true
    }

    /// The text of a token as written out: keywords in the chosen case, calls in the function case.
    fn render(&self, t: &Token, text: &str, up: &str, next_up: &str) -> String {
        if t.kind != TokenKind::Word {
            return text.to_string();
        }
        let is_call = next_up == "(" && !paren_after_keyword(up);
        if is_call {
            return self.case_word(text, self.opts.function_case);
        }
        if is_format_keyword(up) {
            return self.case_word(text, self.opts.keyword_case);
        }
        text.to_string()
    }
}

/// The byte index of a trailing comment in `line` (outside strings), if any.
fn find_trailing_comment(line: &str) -> Option<usize> {
    let toks = tokenize(line, Dialect::Generic);
    toks.iter()
        .rev()
        .take_while(|t| t.is_comment())
        .last()
        .map(|t| t.start)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(sql: &str) -> String {
        format(sql, Dialect::Generic, &FormatOptions::default())
    }

    fn idempotent(sql: &str, opts: &FormatOptions, d: Dialect) -> String {
        let once = format(sql, d, opts);
        let twice = format(&once, d, opts);
        assert_eq!(once, twice, "not idempotent for:\n{sql}");
        once
    }

    #[test]
    fn a_select_gets_its_clauses_on_lines() {
        let out = fmt(
            "select c.name, count(*) as n from customers c left join orders o on o.customer_id=c.id and o.total>0 where c.x=1 and c.y in (1,2) group by c.name having count(*)>1 order by n desc limit 10",
        );
        assert_eq!(
            out,
            "SELECT\n    c.name,\n    count(*) AS n\nFROM customers c\n    LEFT JOIN orders o ON o.customer_id = c.id\n        AND o.total > 0\nWHERE c.x = 1\n    AND c.y IN (1, 2)\nGROUP BY c.name\nHAVING count(*) > 1\nORDER BY n DESC\nLIMIT 10\n"
        );
    }

    #[test]
    fn single_items_stay_on_the_clause_line() {
        assert_eq!(
            fmt("select * from t where a=1"),
            "SELECT *\nFROM t\nWHERE a = 1\n"
        );
        assert_eq!(
            fmt("select distinct a from t"),
            "SELECT DISTINCT a\nFROM t\n"
        );
    }

    #[test]
    fn subqueries_and_ctes_are_indented() {
        let out = fmt(
            "with a as (select 1), b as (select x from a) select * from b where x in (select y from z) and exists (select 1)",
        );
        assert_eq!(
            out,
            "WITH a AS (\n    SELECT 1\n),\nb AS (\n    SELECT x\n    FROM a\n)\nSELECT *\nFROM b\nWHERE x IN (\n    SELECT y\n    FROM z\n)\n    AND EXISTS (\n        SELECT 1\n    )\n"
        );
    }

    #[test]
    fn insert_update_delete_create() {
        assert_eq!(
            fmt("insert into t (a,b) values (1,'x'),(2,'y') returning id"),
            "INSERT INTO t (a, b)\nVALUES (1, 'x'),\n    (2, 'y')\nRETURNING id\n"
        );
        assert_eq!(
            fmt("update t set a=1,b=b+1 where id=3"),
            "UPDATE t\nSET\n    a = 1,\n    b = b + 1\nWHERE id = 3\n"
        );
        assert_eq!(
            fmt("delete from t where id=3"),
            "DELETE FROM t\nWHERE id = 3\n"
        );
        assert_eq!(
            fmt("create table t (id integer primary key, name varchar(40) not null)"),
            "CREATE TABLE t (\n    id integer PRIMARY KEY,\n    name varchar(40) NOT NULL\n)\n"
        );
    }

    #[test]
    fn set_operations_and_between() {
        assert_eq!(
            fmt("select 1 union all select 2"),
            "SELECT 1\nUNION ALL\nSELECT 2\n"
        );
        assert_eq!(
            fmt("select * from t where a between 1 and 2 and b=3"),
            "SELECT *\nFROM t\nWHERE a BETWEEN 1 AND 2\n    AND b = 3\n"
        );
    }

    #[test]
    fn spacing_of_operators_calls_and_casts() {
        assert_eq!(
            fmt("select -a+ +b*(c-d), x::int, f( a , b ), t.*, count( * ), a[1], 'x'||y from t"),
            "SELECT\n    -a + +b * (c - d),\n    x::int,\n    f(a, b),\n    t.*,\n    count(*),\n    a[1],\n    'x' || y\nFROM t\n"
        );
        assert_eq!(
            fmt("select a from t where b is not null and c not like 'x%'"),
            "SELECT a\nFROM t\nWHERE b IS NOT NULL\n    AND c NOT LIKE 'x%'\n"
        );
    }

    #[test]
    fn options_change_the_style() {
        let sql = "select a, b from t where x = 1 and y = 2";
        let lower = FormatOptions {
            keyword_case: Case::Lower,
            ..Default::default()
        };
        assert_eq!(
            format(sql, Dialect::Generic, &lower),
            "select\n    a,\n    b\nfrom t\nwhere x = 1\n    and y = 2\n"
        );
        let leading = FormatOptions {
            comma: CommaStyle::Leading,
            indent: 2,
            ..Default::default()
        };
        assert_eq!(
            format(sql, Dialect::Generic, &leading),
            "SELECT\n    a\n  , b\nFROM t\nWHERE x = 1\n  AND y = 2\n"
        );
        let compact = FormatOptions {
            one_item_per_line: false,
            ..Default::default()
        };
        assert_eq!(
            format(sql, Dialect::Generic, &compact),
            "SELECT a, b\nFROM t\nWHERE x = 1\n    AND y = 2\n"
        );
        let tabs = FormatOptions {
            use_tabs: true,
            ..Default::default()
        };
        assert_eq!(
            format(
                "select a from t where x = 1 and y = 2",
                Dialect::Generic,
                &tabs
            ),
            "SELECT a\nFROM t\nWHERE x = 1\n\tAND y = 2\n"
        );
        let fns = FormatOptions {
            function_case: Case::Upper,
            ..Default::default()
        };
        assert_eq!(
            format("select count(a) from t", Dialect::Generic, &fns),
            "SELECT COUNT(a)\nFROM t\n"
        );
    }

    #[test]
    fn names_that_look_like_keywords_are_left_alone() {
        assert_eq!(
            fmt("select first, last, key, plan from t"),
            "SELECT\n    FIRST,\n    LAST,\n    KEY,\n    plan\nFROM t\n"
        );
        assert_eq!(
            fmt("select replace(a, 'x', 'y') from t"),
            "SELECT replace(a, 'x', 'y')\nFROM t\n"
        );
        assert_eq!(
            fmt("select \"select\", t.from_date from t"),
            "SELECT\n    \"select\",\n    t.from_date\nFROM t\n"
        );
    }

    #[test]
    fn comments_are_kept_where_they_were() {
        let out = idempotent(
            "-- the report\nselect a, -- first\n b /* second */ from t -- end\nwhere a = 1;\n-- next\nselect 2",
            &FormatOptions::default(),
            Dialect::Generic,
        );
        assert!(out.starts_with("-- the report\nSELECT\n    a, -- first\n    b /* second */\nFROM t -- end\nWHERE a = 1;\n\n-- next\nSELECT 2\n"), "{out}");
        let out = idempotent(
            "select 1; -- done\nselect 2",
            &FormatOptions::default(),
            Dialect::Generic,
        );
        assert_eq!(out, "SELECT 1; -- done\n\nSELECT 2\n");
    }

    #[test]
    fn scripts_have_blank_lines_between_statements() {
        assert_eq!(
            fmt("select 1;select 2;\n\n\nselect 3"),
            "SELECT 1;\n\nSELECT 2;\n\nSELECT 3\n"
        );
        let none = FormatOptions {
            blank_lines: 0,
            ..Default::default()
        };
        assert_eq!(
            format("select 1;select 2", Dialect::Generic, &none),
            "SELECT 1;\nSELECT 2\n"
        );
    }

    #[test]
    fn odd_and_incomplete_statements_format_idempotently() {
        for sql in [
            "select",
            "select a from",
            "select a from t where",
            "select (",
            "select ) from",
            "insert into",
            "with",
            "select 'unterminated",
            "select a from t /* open",
            ")))",
            "",
            "   ;  ;",
        ] {
            let _ = idempotent(sql, &FormatOptions::default(), Dialect::Generic);
        }
    }

    #[test]
    fn it_is_idempotent_on_a_corpus() {
        let corpus = [
            "select a,b,c from t1 join t2 on t1.id=t2.id join t3 using (x) where a=1 or b=2 and c=3 order by 1,2 desc nulls last",
            "with recursive r(n) as (select 1 union all select n+1 from r where n<5) select * from r",
            "select case when a>1 then 'x' when a is null then 'n' else 'y' end as c, sum(x) over (partition by a order by b rows between 1 preceding and current row) from t",
            "insert into t select * from u on conflict (a) do update set b = excluded.b returning *",
            "update t set a = (select max(b) from u where u.id = t.id) where exists (select 1 from v)",
            "create table if not exists orders (id integer primary key autoincrement, customer_id integer not null references customers(id) on delete cascade, total numeric(10,2) default 0 check (total >= 0), unique (customer_id, id))",
            "create unique index ix on orders (customer_id, created desc) where total > 0",
            "create view v as select a, b from t where c = 1",
            "select a from t where b in (1,2,3) and c between 1 and 2 and d like 'x%' escape '!'",
            "select extract(year from d), substring(s from 2 for 3), trim(both ' ' from x), cast(x as varchar(10)) from t",
            "select * from (select a from t) s, lateral (select 1) l, generate_series(1,3) g",
            "explain query plan select 1",
            "begin; update a set b=1; commit;",
            "select a::int, b[1], c->'k'->>'j', $1, :name, ?, @p from t",
            "select * from a natural join b cross join c left outer join d on true",
            "delete from t using u where t.id = u.id returning t.id",
            "select 1 union select 2 intersect select 3 except select 4 order by 1 limit 5 offset 2",
        ];
        for d in [
            Dialect::Generic,
            Dialect::Postgres,
            Dialect::MySql,
            Dialect::Sqlite,
            Dialect::DuckDb,
        ] {
            for opts in [
                FormatOptions::default(),
                FormatOptions {
                    comma: CommaStyle::Leading,
                    keyword_case: Case::Lower,
                    indent: 2,
                    ..Default::default()
                },
                FormatOptions {
                    one_item_per_line: false,
                    use_tabs: true,
                    ..Default::default()
                },
            ] {
                for sql in corpus {
                    let _ = idempotent(sql, &opts, d);
                }
            }
        }
    }

    #[test]
    fn formatting_a_big_script_is_fast() {
        // SQL-40: the time for 4N statements stays near 4x the time for N (no machine speed).
        let run = |n: usize| {
            let mut sql = String::new();
            for i in 0..n {
                sql.push_str(&format!("select a{i}, b from t{i} where c = {i};\n"));
            }
            let t = std::time::Instant::now();
            let out = fmt(&sql);
            assert!(out.lines().count() > 3 * n);
            t.elapsed()
        };
        crate::sqltools::support_sql::assert_scales_linearly(run);
    }
}
