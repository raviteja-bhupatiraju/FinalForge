//! The SQL lexer: text to tokens, with byte offsets, for every dialect.  It never fails: an
//! unterminated string or comment is a token that runs to the end of the text (`ok == false`),
//! and a character it does not know is a one-character `Unknown` token.

use super::dialect::Dialect;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// An unquoted identifier or keyword.
    Word,
    /// `"name"`, `` `name` `` or `[name]`.
    QuotedIdent,
    Number,
    /// `'text'`, `E'text'`, `$$text$$`.
    String,
    /// `?`, `?1`, `:name`, `@name`, `$1`.
    Param,
    /// `( ) , ; . [ ] { }`.
    Punct,
    /// `+ - * / = <> || :: ->` ...
    Operator,
    LineComment,
    BlockComment,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub start: usize,
    pub end: usize,
    /// `false` for a string, quoted name or block comment without its end.
    pub ok: bool,
}

impl Token {
    pub fn text<'a>(&self, src: &'a str) -> &'a str {
        &src[self.start..self.end]
    }

    pub fn is_comment(&self) -> bool {
        matches!(self.kind, TokenKind::LineComment | TokenKind::BlockComment)
    }

    /// Whether this is the unquoted word `kw` (any case).
    pub fn is_word(&self, src: &str, kw: &str) -> bool {
        self.kind == TokenKind::Word && self.text(src).eq_ignore_ascii_case(kw)
    }

    /// Whether this is the punctuation or operator `s`.
    pub fn is(&self, src: &str, s: &str) -> bool {
        matches!(self.kind, TokenKind::Punct | TokenKind::Operator) && self.text(src) == s
    }
}

const OPERATORS3: &[&str] = &["->>", "#>>", "<=>", "!~*", "...", "<->"];
const OPERATORS2: &[&str] = &[
    "<=", ">=", "<>", "!=", "||", "::", "->", "#>", "@>", "<@", "&&", "=>", ":=", "<<", ">>", "!~",
    "~*", "==", "?|", "?&", "@@", "**", "//",
];

fn is_word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || (c as u32) > 0x7f
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$' || (c as u32) > 0x7f
}

/// Whether the token can end an operand: a name that is not a keyword, a quoted name, a number,
/// a string, a parameter, or a closing bracket.
fn ends_value(t: &Token, src: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "select",
        "from",
        "join",
        "where",
        "and",
        "or",
        "not",
        "on",
        "by",
        "as",
        "set",
        "into",
        "update",
        "table",
        "distinct",
        "having",
        "when",
        "then",
        "else",
        "case",
        "in",
        "union",
        "all",
        "top",
        "limit",
        "offset",
        "values",
        "using",
        "returning",
        "like",
        "between",
        "is",
    ];
    match t.kind {
        TokenKind::Word => !KEYWORDS.contains(&src[t.start..t.end].to_ascii_lowercase().as_str()),
        TokenKind::QuotedIdent | TokenKind::Number | TokenKind::String | TokenKind::Param => true,
        TokenKind::Punct => matches!(&src[t.start..t.end], ")" | "]"),
        _ => false,
    }
}

fn is_pg_operator_char(c: u8, d: Dialect) -> bool {
    matches!(
        c,
        b'+' | b'-'
            | b'*'
            | b'/'
            | b'<'
            | b'>'
            | b'='
            | b'~'
            | b'!'
            | b'@'
            | b'#'
            | b'%'
            | b'^'
            | b'&'
            | b'|'
    ) || (c == b'?' && d == Dialect::Postgres)
}

/// The length of the operator that starts at byte `i` (an operator character): the longest run
/// of operator characters that holds no comment start, not ending in `+` or `-` unless it
/// holds one of ``~ ! @ # % ^ & | ` ?`` (PostgreSQL's rule, which keeps `a=-1` two tokens).
/// `None` for a single character the plain lookup handles equally well.
fn pg_operator_len(src: &str, i: usize, d: Dialect) -> Option<usize> {
    let b = src.as_bytes();
    let mut j = i;
    while j < b.len() && is_pg_operator_char(b[j], d) {
        if j > i && (src[j..].starts_with("--") || src[j..].starts_with("/*")) {
            break;
        }
        j += 1;
    }
    let mut run = &src[i..j];
    if run.len() > 1
        && !run.bytes().any(|c| {
            matches!(
                c,
                b'~' | b'!' | b'@' | b'#' | b'%' | b'^' | b'&' | b'|' | b'?'
            )
        })
    {
        while run.len() > 1 && run.ends_with(['+', '-']) {
            run = &run[..run.len() - 1];
        }
    }
    (run.len() > 1 || run == "?").then_some(run.len())
}

/// Splits `src` into tokens (whitespace is dropped, comments are kept).
pub fn tokenize(src: &str, dialect: Dialect) -> Vec<Token> {
    let b = src.as_bytes();
    let mut out: Vec<Token> = Vec::with_capacity(src.len() / 4 + 4);
    let mut i = 0;
    let n = b.len();
    let push = |out: &mut Vec<Token>, kind, start, end, ok| {
        out.push(Token {
            kind,
            start,
            end,
            ok,
        })
    };
    while i < n {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Comments.
        if c == b'-' && b.get(i + 1) == Some(&b'-') || c == b'#' && dialect.hash_comments() {
            let s = i;
            while i < n && b[i] != b'\n' {
                i += 1;
            }
            push(&mut out, TokenKind::LineComment, s, i, true);
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let s = i;
            i += 2;
            let mut depth = 1;
            let mut ok = false;
            while i < n {
                if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                    i += 2;
                    depth -= 1;
                    if depth == 0 || !dialect.nested_block_comments() {
                        ok = true;
                        break;
                    }
                } else if dialect.nested_block_comments()
                    && b[i] == b'/'
                    && b.get(i + 1) == Some(&b'*')
                {
                    depth += 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            push(&mut out, TokenKind::BlockComment, s, i, ok);
            continue;
        }
        // Strings: 'x', and E'x' N'x' X'x' B'x' (one letter, then the quote).
        let str_prefix = matches!(c, b'e' | b'E' | b'n' | b'N' | b'x' | b'X' | b'b' | b'B')
            && b.get(i + 1) == Some(&b'\'');
        if c == b'\'' || str_prefix {
            let s = i;
            let escapes = dialect.backslash_escapes()
                || (matches!(c, b'e' | b'E') && dialect.escape_strings());
            i += if str_prefix { 2 } else { 1 };
            let mut ok = false;
            while i < n {
                if b[i] == b'\\' && escapes {
                    i += 2;
                } else if b[i] == b'\'' {
                    if b.get(i + 1) == Some(&b'\'') {
                        i += 2;
                    } else {
                        i += 1;
                        ok = true;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            i = i.min(n);
            push(&mut out, TokenKind::String, s, i, ok);
            continue;
        }
        // Quoted names.
        if c == b'"' || c == b'`' {
            let s = i;
            i += 1;
            let mut ok = false;
            // MySQL reads `"..."` as a string, where `\` escapes the next character.
            let escapes = c == b'"' && dialect.backslash_escapes();
            while i < n {
                if escapes && b[i] == b'\\' {
                    i += 2;
                } else if b[i] == c {
                    if b.get(i + 1) == Some(&c) {
                        i += 2;
                    } else {
                        i += 1;
                        ok = true;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            i = i.min(n);
            push(&mut out, TokenKind::QuotedIdent, s, i, ok);
            continue;
        }
        if c == b'[' {
            let after_value = out.last().is_some_and(|t| ends_value(t, src));
            let quotes = match dialect {
                Dialect::Sqlite => true,
                Dialect::Generic => !after_value,
                _ => false,
            };
            if quotes
                && let Some(close) = src[i + 1..]
                    .find([']', '\n'])
                    .filter(|k| b[i + 1 + k] == b']')
            {
                let end = i + 1 + close + 1;
                push(&mut out, TokenKind::QuotedIdent, i, end, true);
                i = end;
                continue;
            }
        }
        // Parameters and dollar quotes.
        if c == b'$' && (dialect.dollar_quotes() || b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            // $1
            if b.get(i + 1).is_some_and(u8::is_ascii_digit) {
                let s = i;
                i += 1;
                while i < n && b[i].is_ascii_digit() {
                    i += 1;
                }
                push(&mut out, TokenKind::Param, s, i, true);
                continue;
            }
            // $tag$ ... $tag$
            let mut j = i + 1;
            while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            if b.get(j) == Some(&b'$') {
                let tag = &src[i..=j];
                let s = i;
                let (end, ok) = match src[j + 1..].find(tag) {
                    Some(k) => (j + 1 + k + tag.len(), true),
                    None => (n, false),
                };
                push(&mut out, TokenKind::String, s, end, ok);
                i = end;
                continue;
            }
            if j > i + 1 {
                // $name (DuckDB)
                push(&mut out, TokenKind::Param, i, j, true);
                i = j;
                continue;
            }
        }
        // PostgreSQL (and DuckDB) operators are runs of operator characters, taken whole, so
        // that `?|`, `@?`, `~~`, `!~~*`, `<<=`, `#-` ... are one token each (SQL-15).
        if matches!(dialect, Dialect::Postgres | Dialect::DuckDb)
            && is_pg_operator_char(c, dialect)
            && !(c == b'@' && src[i + 1..].chars().next().is_some_and(is_word_start))
            && let Some(len) = pg_operator_len(src, i, dialect)
            // A lone `?` is an operator after a value (`data ? 'k'`), a parameter elsewhere
            // (`x = ?`, `VALUES (?, ?)`).
            && (len > 1 || c != b'?' || out.last().is_some_and(|t| ends_value(t, src)))
        {
            push(&mut out, TokenKind::Operator, i, i + len, true);
            i += len;
            continue;
        }
        if c == b'?' {
            let s = i;
            i += 1;
            while i < n && b[i].is_ascii_digit() {
                i += 1;
            }
            push(&mut out, TokenKind::Param, s, i, true);
            continue;
        }
        if c == b':'
            && b.get(i + 1) != Some(&b':')
            && b.get(i + 1) != Some(&b'=')
            && src[i + 1..].chars().next().is_some_and(is_word_start)
            && out
                .last()
                .is_none_or(|t| !(t.kind == TokenKind::Operator && &src[t.start..t.end] == "::"))
        {
            let s = i;
            i += 1;
            while i < n && src[i..].chars().next().is_some_and(is_word_char) {
                i += src[i..].chars().next().map_or(1, char::len_utf8);
            }
            push(&mut out, TokenKind::Param, s, i, true);
            continue;
        }
        if c == b'@'
            && !matches!(b.get(i + 1), Some(b'>') | Some(b'@') if matches!(dialect, Dialect::Postgres | Dialect::DuckDb))
            && src[i + 1..]
                .chars()
                .next()
                .is_some_and(|ch| is_word_start(ch) || ch == '@')
        {
            let s = i;
            i += 1;
            if b.get(i) == Some(&b'@') {
                i += 1;
            }
            while i < n && src[i..].chars().next().is_some_and(is_word_char) {
                i += src[i..].chars().next().map_or(1, char::len_utf8);
            }
            push(&mut out, TokenKind::Param, s, i, true);
            continue;
        }
        // Numbers.
        if c.is_ascii_digit() || c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit) {
            let s = i;
            if c == b'0' && matches!(b.get(i + 1), Some(b'x') | Some(b'X')) {
                i += 2;
                while i < n && b[i].is_ascii_hexdigit() {
                    i += 1;
                }
            } else {
                while i < n && (b[i].is_ascii_digit() || b[i] == b'_') {
                    i += 1;
                }
                if i < n && b[i] == b'.' && b.get(i + 1) != Some(&b'.') {
                    i += 1;
                    while i < n && b[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if i < n && matches!(b[i], b'e' | b'E') {
                    let mut j = i + 1;
                    if matches!(b.get(j), Some(b'+') | Some(b'-')) {
                        j += 1;
                    }
                    if b.get(j).is_some_and(u8::is_ascii_digit) {
                        i = j;
                        while i < n && b[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                }
            }
            push(&mut out, TokenKind::Number, s, i, true);
            continue;
        }
        // Words.
        let ch = src[i..].chars().next().unwrap_or(' ');
        if is_word_start(ch) {
            let s = i;
            while i < n && src[i..].chars().next().is_some_and(is_word_char) {
                i += src[i..].chars().next().map_or(1, char::len_utf8);
            }
            push(&mut out, TokenKind::Word, s, i, true);
            continue;
        }
        // Punctuation and operators.
        if matches!(
            c,
            b'(' | b')' | b',' | b';' | b'.' | b'[' | b']' | b'{' | b'}'
        ) {
            push(&mut out, TokenKind::Punct, i, i + 1, true);
            i += 1;
            continue;
        }
        let rest = &src[i..];
        let op = OPERATORS3
            .iter()
            .chain(OPERATORS2.iter())
            .find(|o| rest.starts_with(**o));
        if let Some(o) = op {
            push(&mut out, TokenKind::Operator, i, i + o.len(), true);
            i += o.len();
            continue;
        }
        if matches!(
            c,
            b'+' | b'-'
                | b'*'
                | b'/'
                | b'%'
                | b'='
                | b'<'
                | b'>'
                | b'!'
                | b'~'
                | b'^'
                | b'&'
                | b'|'
                | b'#'
                | b'@'
                | b':'
        ) {
            push(&mut out, TokenKind::Operator, i, i + 1, true);
            i += 1;
            continue;
        }
        let len = ch.len_utf8();
        push(&mut out, TokenKind::Unknown, i, i + len, true);
        i += len;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str, d: Dialect) -> Vec<(TokenKind, &str)> {
        tokenize(src, d)
            .into_iter()
            .map(|t| (t.kind, &src[t.start..t.end]))
            .collect()
    }

    #[test]
    fn postgres_operators_are_one_token() {
        // SQL-15
        for op in [
            "?|", "?&", "@?", "~~", "!~~", "~~*", "^@", "<<=", ">>=", "&<", "&>", "#-", "-|-",
            "|/", "||/", "<<|", "|>>", "@>", "->>",
        ] {
            let sql = format!("a {op} b");
            let ops: Vec<_> = kinds(&sql, Dialect::Postgres)
                .into_iter()
                .filter(|(k, _)| *k == TokenKind::Operator)
                .collect();
            assert_eq!(ops, [(TokenKind::Operator, op)], "{op}");
        }
        // `a=-1` is `=` and `-`; a comment start ends a run.
        let ops: Vec<_> = kinds("a=-1", Dialect::Postgres)
            .into_iter()
            .map(|(_, t)| t)
            .collect();
        assert_eq!(ops, ["a", "=", "-", "1"]);
        let c = kinds("a +-- x\nb", Dialect::Postgres);
        assert_eq!(c[1], (TokenKind::Operator, "+"));
        // A lone `?` is an operator in PostgreSQL, a parameter elsewhere.
        assert_eq!(kinds("a ? b", Dialect::Postgres)[1].0, TokenKind::Operator);
        assert_eq!(kinds("a ? b", Dialect::Sqlite)[1].0, TokenKind::Param);
        assert_eq!(kinds("a ? b", Dialect::DuckDb)[1].0, TokenKind::Param);
    }

    #[test]
    fn words_numbers_strings_and_operators() {
        use TokenKind::*;
        let k = kinds(
            "SELECT a.b, 1.5e3 FROM \"T x\" WHERE s = 'it''s' AND n >= 0x1F -- c",
            Dialect::Generic,
        );
        assert_eq!(k[0], (Word, "SELECT"));
        assert_eq!(k[1..4], [(Word, "a"), (Punct, "."), (Word, "b")]);
        assert!(
            k.contains(&(Number, "1.5e3"))
                && k.contains(&(QuotedIdent, "\"T x\""))
                && k.contains(&(String, "'it''s'"))
        );
        assert!(k.contains(&(Operator, ">=")) && k.contains(&(Number, "0x1F")));
        assert_eq!(k.last().unwrap(), &(LineComment, "-- c"));
    }

    #[test]
    fn parameters_in_each_style() {
        use TokenKind::*;
        let k = kinds(
            "x = ? AND y = ?2 AND z = :name AND w = @p AND v = $1 AND u::int",
            Dialect::Postgres,
        );
        for p in ["?", "?2", ":name", "@p", "$1"] {
            assert!(k.contains(&(Param, p)), "{p}");
        }
        // A cast is not a parameter.
        assert!(k.contains(&(Operator, "::")) && k.contains(&(Word, "int")));
    }

    #[test]
    fn dialect_quoting_and_comments() {
        use TokenKind::*;
        assert_eq!(
            kinds("SELECT `a b`, [c d] FROM t", Dialect::Sqlite)[1],
            (QuotedIdent, "`a b`")
        );
        assert!(kinds("SELECT [c d] FROM t", Dialect::Sqlite).contains(&(QuotedIdent, "[c d]")));
        // An array subscript is not a quoted name in PostgreSQL.
        assert!(kinds("SELECT a[1]", Dialect::Postgres).contains(&(Number, "1")));
        assert_eq!(
            kinds("# note\nSELECT 1", Dialect::MySql)[0],
            (LineComment, "# note")
        );
        assert_eq!(kinds("# a", Dialect::Postgres)[0], (Operator, "#"));
        // Nested block comments.
        let k = kinds("/* a /* b */ c */ SELECT", Dialect::Postgres);
        assert_eq!(k.len(), 2);
        assert_eq!(kinds("/* a /* b */ c */ SELECT", Dialect::Sqlite).len(), 5);
    }

    #[test]
    fn dollar_quotes_and_escapes() {
        use TokenKind::*;
        let k = kinds(
            "SELECT $$it's; ok$$, $f$ x $f$, E'a\\'b'",
            Dialect::Postgres,
        );
        assert!(
            k.contains(&(String, "$$it's; ok$$"))
                && k.contains(&(String, "$f$ x $f$"))
                && k.contains(&(String, "E'a\\'b'"))
        );
        assert_eq!(kinds(r"'a\'b'", Dialect::MySql).len(), 1);
        // Without backslash escapes the string ends at the second quote; `b'` then opens a bit string.
        let k = kinds(r"'a\'b'", Dialect::Generic);
        assert_eq!((k.len(), k[0].1), (2, r"'a\'"));
    }

    #[test]
    fn an_unterminated_input_ends_in_a_not_ok_token_and_non_ascii_does_not_panic() {
        let src = "SELECT 'oops \"x /* y";
        let t = tokenize(src, Dialect::Generic);
        assert!(!t.last().unwrap().ok);
        assert_eq!(t.last().unwrap().end, src.len());
        let t = tokenize("é ü § €", Dialect::Generic);
        assert!(!t.is_empty());
    }
}
