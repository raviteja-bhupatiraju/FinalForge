//! Token kinds for coloring SQL.  [`lexical`] needs only the text; [`semantic`] also knows the
//! schema, so it can color tables, columns and aliases differently and mark names that do not
//! resolve.  The code editor's tree-sitter highlighter does the base coloring; these kinds are
//! for the layer on top of it (and for places with no tree-sitter grammar).

use std::collections::HashMap;

use super::ast::Span;
use super::dialect::{Dialect, is_keyword, is_reserved, is_type_word};
use super::lexer::{TokenKind, tokenize};
use super::parser::parse_script;
use super::resolve::{Catalog, ColumnRes, TableRes, analyze_script};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HighlightKind {
    Keyword,
    Function,
    Type,
    Number,
    String,
    Comment,
    Operator,
    Punctuation,
    Parameter,
    /// A name the lexer cannot classify further.
    Identifier,
    QuotedIdentifier,
    Table,
    Column,
    Alias,
    Cte,
    /// A table, column or qualifier that does not resolve.
    UnknownName,
}

/// The kinds of the tokens of `text`, from the text alone.
pub fn lexical(text: &str, dialect: Dialect) -> Vec<(Span, HighlightKind)> {
    let toks = tokenize(text, dialect);
    let code: Vec<usize> = (0..toks.len()).filter(|i| !toks[*i].is_comment()).collect();
    let mut kinds: HashMap<usize, HighlightKind> = HashMap::new();
    let mut first_word = String::new();
    for (k, &i) in code.iter().enumerate() {
        let t = &toks[i];
        let s = t.text(text);
        if k == 0 || toks[code[k - 1]].is(text, ";") {
            first_word = s.to_ascii_uppercase();
        }
        let next_is_paren = code.get(k + 1).is_some_and(|n| toks[*n].is(text, "("));
        let prev = k.checked_sub(1).map(|p| &toks[code[p]]);
        let kind = match t.kind {
            TokenKind::Word => {
                let up = s.to_ascii_uppercase();
                let after_cast =
                    prev.is_some_and(|p| p.kind == TokenKind::Operator && p.text(text) == "::");
                let ddl_type = matches!(first_word.as_str(), "CREATE" | "ALTER")
                    && is_type_word(&up)
                    && prev.is_some_and(|p| {
                        matches!(p.kind, TokenKind::Word | TokenKind::QuotedIdent)
                            && !is_reserved(p.text(text))
                    });
                let cast_as = is_type_word(&up)
                    && prev.is_some_and(|p| p.is_word(text, "as"))
                    && k >= 3
                    && code[..k]
                        .iter()
                        .rev()
                        .take(6)
                        .any(|c| toks[*c].is_word(text, "cast"));
                if after_cast || ddl_type || cast_as {
                    HighlightKind::Type
                } else if next_is_paren
                    && !is_reserved(&up)
                    && !matches!(
                        up.as_str(),
                        "VALUES"
                            | "EXISTS"
                            | "IN"
                            | "USING"
                            | "ON"
                            | "SET"
                            | "AS"
                            | "OVER"
                            | "FILTER"
                    )
                {
                    HighlightKind::Function
                } else if is_keyword(&up) {
                    HighlightKind::Keyword
                } else {
                    HighlightKind::Identifier
                }
            }
            TokenKind::QuotedIdent => HighlightKind::QuotedIdentifier,
            TokenKind::Number => HighlightKind::Number,
            TokenKind::String => HighlightKind::String,
            TokenKind::Param => HighlightKind::Parameter,
            TokenKind::Operator => HighlightKind::Operator,
            TokenKind::Punct | TokenKind::Unknown => HighlightKind::Punctuation,
            _ => continue,
        };
        kinds.insert(i, kind);
    }
    toks.iter()
        .enumerate()
        .map(|(i, t)| {
            let kind = if t.is_comment() {
                HighlightKind::Comment
            } else {
                kinds.get(&i).copied().unwrap_or(HighlightKind::Punctuation)
            };
            (Span::new(t.start, t.end), kind)
        })
        .collect()
}

/// [`lexical`] with the names resolved against the schema.
pub fn semantic(text: &str, cat: &Catalog<'_>) -> Vec<(Span, HighlightKind)> {
    let mut base = lexical(text, cat.dialect());
    let script = parse_script(text, cat.dialect());
    let analyses = analyze_script(cat, &script);
    let mut over: HashMap<usize, HighlightKind> = HashMap::new();
    let names_known = !cat.schema().tables.is_empty();
    for a in &analyses {
        for t in &a.tables {
            let k = match t.res {
                TableRes::Table(_) => HighlightKind::Table,
                TableRes::Cte(_) => HighlightKind::Cte,
                TableRes::Unknown if names_known && !t.is_ddl => HighlightKind::UnknownName,
                TableRes::Unknown => HighlightKind::Table,
            };
            over.insert(t.name_span.start, k);
        }
        for c in &a.ctes {
            over.insert(c.name_span.start, HighlightKind::Cte);
        }
        for sc in &a.scopes {
            for s in &sc.sources {
                if let Some(sp) = s.alias_span {
                    over.insert(sp.start, HighlightKind::Alias);
                }
            }
        }
        for c in &a.columns {
            if let Some(q) = c.qualifier_span {
                let k = match c.res {
                    ColumnRes::UnknownQualifier if names_known => HighlightKind::UnknownName,
                    ColumnRes::Source { scope, source, .. }
                    | ColumnRes::Wildcard { scope, source } => {
                        if a.scopes[scope].sources[source].alias_span.is_some() {
                            HighlightKind::Alias
                        } else {
                            HighlightKind::Table
                        }
                    }
                    _ => HighlightKind::Alias,
                };
                over.insert(q.start, k);
            }
            if c.name.is_empty() || c.name == "*" {
                continue;
            }
            let k = match c.res {
                ColumnRes::Unknown if names_known => HighlightKind::UnknownName,
                ColumnRes::Alias => HighlightKind::Alias,
                _ => HighlightKind::Column,
            };
            over.insert(c.name_span.start, k);
        }
    }
    for (sp, k) in &mut base {
        if matches!(
            k,
            HighlightKind::Identifier
                | HighlightKind::QuotedIdentifier
                | HighlightKind::Keyword
                | HighlightKind::Function
        ) && let Some(o) = over.get(&sp.start)
        {
            *k = *o;
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::super::resolve::testing::shop;
    use super::*;

    fn kinds_of(text: &str, v: &[(Span, HighlightKind)]) -> Vec<(String, HighlightKind)> {
        v.iter()
            .map(|(s, k)| (s.text(text).to_string(), *k))
            .collect()
    }

    #[test]
    fn lexical_kinds() {
        use HighlightKind::*;
        let sql = "SELECT count(*), x::int, 'a' -- c\nFROM t WHERE a = $1";
        let k = kinds_of(sql, &lexical(sql, Dialect::Postgres));
        assert!(
            k.contains(&("SELECT".into(), Keyword))
                && k.contains(&("count".into(), Function))
                && k.contains(&("int".into(), Type))
        );
        assert!(
            k.contains(&("'a'".into(), String))
                && k.contains(&("-- c".into(), Comment))
                && k.contains(&("$1".into(), Parameter))
        );
        assert!(k.contains(&("t".into(), Identifier)) && k.contains(&("=".into(), Operator)));
        let sql = "CREATE TABLE t (id integer, name varchar(10))";
        let k = kinds_of(sql, &lexical(sql, Dialect::Generic));
        assert!(
            k.contains(&("integer".into(), Type))
                && k.contains(&("varchar".into(), Type))
                && k.contains(&("id".into(), Identifier))
        );
        let sql = "SELECT CAST(x AS integer) FROM t WHERE a IN (1)";
        let k = kinds_of(sql, &lexical(sql, Dialect::Generic));
        assert!(k.contains(&("integer".into(), Type)) && k.contains(&("IN".into(), Keyword)));
    }

    #[test]
    fn semantic_kinds_follow_the_schema() {
        use HighlightKind::*;
        let schema = shop();
        let cat = Catalog::new(&schema, Dialect::Generic);
        let sql = "WITH w AS (SELECT 1) SELECT c.name, c.nope, x.id, o.total FROM customers c JOIN orders o ON o.customer_id = c.id JOIN w ON true; SELECT 1 FROM missing";
        let k = kinds_of(sql, &semantic(sql, &cat));
        let of = |s: &str, nth: usize| k.iter().filter(|(t, _)| t == s).nth(nth).unwrap().1;
        assert_eq!(of("customers", 0), Table);
        assert_eq!(of("c", 0), Alias); // c.name's qualifier
        assert_eq!(of("name", 0), Column);
        assert_eq!(of("nope", 0), UnknownName);
        assert_eq!(of("x", 0), UnknownName);
        assert_eq!(of("w", 0), Cte);
        assert_eq!(of("missing", 0), UnknownName);
        assert_eq!(of("SELECT", 0), Keyword);
    }
}
