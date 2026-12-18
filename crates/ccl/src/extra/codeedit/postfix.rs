//! Tab expansion at the caret: a user snippet's prefix (a live template:
//! `main` and Tab) and postfix templates (`items.for` and Tab becomes a
//! `for` loop over `items`, `ready.not` becomes `!ready`).  The postfix
//! operand is the member/call chain before the dot (`a.b(c)[0]`, `vec![1]`,
//! `"text"`, `x?`); the templates are per language family and are plain
//! snippets (`$EXPR` stands for the operand), so their tab stops work as
//! usual.  Only keywords and names no real member shares are used as keys,
//! so Tab after a valid expression is never taken from the user.

use super::*;

type Table = &'static [(&'static str, &'static str)];

const C_BASE: Table = &[
    ("if", "if ($EXPR) {\n\t$0\n}"),
    ("not", "!$EXPR"),
    ("while", "while ($EXPR) {\n\t$0\n}"),
    ("return", "return $EXPR;"),
    ("par", "($EXPR)"),
];
const RUST: Table = &[
    ("if", "if $EXPR {\n\t$0\n}"),
    ("not", "!$EXPR"),
    ("let", "let ${1:name} = $EXPR;$0"),
    ("var", "let ${1:name} = $EXPR;$0"),
    ("for", "for ${1:item} in $EXPR {\n\t$0\n}"),
    ("while", "while $EXPR {\n\t$0\n}"),
    ("match", "match $EXPR {\n\t${1:_} => $0,\n}"),
    ("return", "return $EXPR;"),
    ("dbg", "dbg!($EXPR)"),
    ("println", "println!(\"{}\", $EXPR);"),
    ("some", "Some($EXPR)"),
    ("ok", "Ok($EXPR)"),
    ("err", "Err($EXPR)"),
    ("ref", "&$EXPR"),
    ("refm", "&mut $EXPR"),
    ("box", "Box::new($EXPR)"),
    ("par", "($EXPR)"),
];
const PYTHON: Table = &[
    ("if", "if $EXPR:\n\t$0"),
    ("not", "not $EXPR"),
    ("var", "${1:name} = $EXPR"),
    ("for", "for ${1:item} in $EXPR:\n\t$0"),
    ("while", "while $EXPR:\n\t$0"),
    ("with", "with $EXPR as ${1:f}:\n\t$0"),
    ("return", "return $EXPR"),
    ("print", "print($EXPR)"),
    ("len", "len($EXPR)"),
    ("par", "($EXPR)"),
];
const JS: Table = &[
    ("if", "if ($EXPR) {\n\t$0\n}"),
    ("not", "!$EXPR"),
    ("const", "const ${1:name} = $EXPR;$0"),
    ("let", "let ${1:name} = $EXPR;$0"),
    ("var", "const ${1:name} = $EXPR;$0"),
    ("for", "for (const ${1:item} of $EXPR) {\n\t$0\n}"),
    ("while", "while ($EXPR) {\n\t$0\n}"),
    ("return", "return $EXPR;"),
    ("log", "console.log($EXPR);"),
    ("await", "await $EXPR"),
    ("throw", "throw $EXPR;"),
    ("par", "($EXPR)"),
];
const GO: Table = &[
    ("if", "if $EXPR {\n\t$0\n}"),
    ("not", "!$EXPR"),
    ("var", "${1:name} := $EXPR"),
    ("for", "for ${1:_}, ${2:v} := range $EXPR {\n\t$0\n}"),
    ("return", "return $EXPR"),
    ("print", "fmt.Println($EXPR)"),
    ("len", "len($EXPR)"),
    ("nil", "if $EXPR == nil {\n\t$0\n}"),
    ("nn", "if $EXPR != nil {\n\t$0\n}"),
    ("par", "($EXPR)"),
];
const JAVA: Table = &[
    ("var", "var ${1:name} = $EXPR;$0"),
    ("for", "for (var ${1:item} : $EXPR) {\n\t$0\n}"),
    ("sout", "System.out.println($EXPR);"),
];
const CSHARP: Table = &[
    ("var", "var ${1:name} = $EXPR;$0"),
    ("for", "foreach (var ${1:item} in $EXPR) {\n\t$0\n}"),
    ("print", "Console.WriteLine($EXPR);"),
];
const CPP: Table = &[
    ("var", "auto ${1:name} = $EXPR;$0"),
    ("for", "for (auto&& ${1:item} : $EXPR) {\n\t$0\n}"),
    ("print", "std::cout << $EXPR << std::endl;"),
];
const DART: Table = &[
    ("var", "final ${1:name} = $EXPR;$0"),
    ("for", "for (final ${1:item} in $EXPR) {\n\t$0\n}"),
    ("print", "print($EXPR);"),
];
const SWIFT: Table = &[
    ("if", "if $EXPR {\n\t$0\n}"),
    ("not", "!$EXPR"),
    ("var", "let ${1:name} = $EXPR"),
    ("for", "for ${1:item} in $EXPR {\n\t$0\n}"),
    ("return", "return $EXPR"),
    ("print", "print($EXPR)"),
];

/// The postfix templates of a language (`key`, snippet), most specific
/// first; none for a language they do not fit.
fn tables(lang: CodeLanguage) -> [Table; 2] {
    use CodeLanguage::*;
    match lang {
        Rust => [RUST, &[]],
        Python => [PYTHON, &[]],
        JavaScript | TypeScript | Tsx => [JS, &[]],
        Go => [GO, &[]],
        Java => [JAVA, C_BASE],
        CSharp => [CSHARP, C_BASE],
        Cpp => [CPP, C_BASE],
        C => [&[], C_BASE],
        Dart => [DART, C_BASE],
        Swift => [SWIFT, &[]],
        _ => [&[], &[]],
    }
}

/// Whether `lang` has postfix templates.
pub fn has_postfix(lang: CodeLanguage) -> bool {
    tables(lang).iter().any(|t| !t.is_empty())
}

/// The index of the opening bracket that closes at `close`.
fn matching_open(chars: &[char], close: usize) -> Option<usize> {
    let mut stack: Vec<char> = Vec::new();
    for i in (0..=close).rev() {
        match chars[i] {
            c @ (')' | ']' | '}') => stack.push(c),
            c @ ('(' | '[' | '{') => {
                let want = match c {
                    '(' => ')',
                    '[' => ']',
                    _ => '}',
                };
                if stack.pop()? != want {
                    return None;
                }
                if stack.is_empty() {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Where the operand that ends at `end` begins: a chain of names, calls,
/// indexes, `::` and `.` steps, string literals, a macro's `!` and a
/// try's `?`.  `None` when there is none.
pub fn operand_start(chars: &[char], end: usize) -> Option<usize> {
    let mut i = end;
    while i > 0 {
        let c = chars[i - 1];
        let next = chars.get(i).copied();
        i = match c {
            ')' | ']' => matching_open(chars, i - 1)?,
            '"' | '\'' | '`' => (0..i - 1)
                .rev()
                .find(|&j| chars[j] == c && (j == 0 || chars[j - 1] != '\\'))?,
            '!' if matches!(next, Some('(' | '[')) => i - 1,
            '?' if i == end || next == Some('.') => i - 1,
            ':' if i >= 2 && chars[i - 2] == ':' => i - 2,
            '.' => i - 1,
            c if is_word(c) || c == '$' => i - 1,
            _ => break,
        };
    }
    while i < end && matches!(chars[i], '.' | ':') {
        i += 1;
    }
    (i < end).then_some(i)
}

/// The expansion of the postfix template the text before the caret ends
/// with (`items.for`): where the operand starts and the snippet with it
/// in.  `None` when it ends with none.
pub fn expand_postfix(lang: CodeLanguage, before: &str) -> Option<(usize, String)> {
    let chars: Vec<char> = before.chars().collect();
    let key_start = (0..chars.len())
        .rev()
        .take_while(|&i| is_word(chars[i]))
        .last()?;
    let dot = key_start.checked_sub(1).filter(|&d| chars[d] == '.')?;
    let key: String = chars[key_start..].iter().collect();
    let template = tables(lang)
        .iter()
        .flat_map(|t| t.iter())
        .find(|(k, _)| *k == key)?
        .1;
    let start = operand_start(&chars, dot)?;
    let operand: String = chars[start..dot]
        .iter()
        .flat_map(|&c| {
            let escaped = matches!(c, '\\' | '$' | '}');
            escaped.then_some('\\').into_iter().chain([c])
        })
        .collect();
    Some((start, template.replace("$EXPR", &operand)))
}

impl CodeEdit {
    /// Tab at a caret with no selection: expands the postfix template or
    /// the user snippet the text before the caret ends with.  `false` when
    /// there is none (Tab indents as usual).
    pub(crate) fn tab_expansion(&mut self, app: &mut App) -> bool {
        if self.read_only || self.sels().len() != 1 || self.has_selection() {
            return false;
        }
        let caret = self.caret();
        let before: String = self.line_text(caret.line).chars().take(caret.col).collect();
        if self.in_string_or_comment(caret) {
            return false;
        }
        let indent: String = before.chars().take_while(|c| is_blank(*c)).collect();
        let (start, snippet) = match expand_postfix(self.language(), &before) {
            Some(found) => found,
            None => match self.snippet_prefix(&before) {
                Some(found) => found,
                None => return false,
            },
        };
        let snippet = snippet.replace('\n', &format!("\n{indent}"));
        self.select(TextPos::new(caret.line, start), caret);
        self.insert_snippet(app, &snippet)
    }

    /// The user snippet whose prefix is the word `before` ends with (not
    /// after a dot): the column where the word starts and its text.
    fn snippet_prefix(&self, before: &str) -> Option<(usize, String)> {
        let chars: Vec<char> = before.chars().collect();
        let start = (0..chars.len())
            .rev()
            .take_while(|&i| is_word(chars[i]))
            .last()?;
        if start > 0 && chars[start - 1] == '.' {
            return None;
        }
        let word: String = chars[start..].iter().collect();
        self.user_snippets
            .iter()
            .find(|s| s.label == word && s.is_snippet && !s.insert_text.is_empty())
            .map(|s| (start, s.insert_text.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expand(lang: CodeLanguage, before: &str) -> Option<String> {
        expand_postfix(lang, before).map(|(_, s)| s)
    }

    #[test]
    fn operands_are_member_and_call_chains() {
        let start = |s: &str| operand_start(&s.chars().collect::<Vec<_>>(), s.chars().count());
        assert_eq!(start("x = a.b(c)[0]"), Some(4));
        assert_eq!(start("f(vec![1, 2])"), Some(0));
        assert_eq!(start("if foo::bar()?"), Some(3));
        assert_eq!(start("say \"a b\""), Some(4));
        assert_eq!(start("x = "), None);
    }

    #[test]
    fn rust_templates_wrap_the_operand() {
        let r = CodeLanguage::Rust;
        assert_eq!(
            expand(r, "    items.iter().for").unwrap(),
            "for ${1:item} in items.iter() {\n\t$0\n}"
        );
        assert_eq!(expand(r, "if ready.not").unwrap(), "!ready");
        assert_eq!(
            expand(r, "let y = a.b(c).var").unwrap(),
            "let ${1:name} = a.b(c);$0"
        );
        assert_eq!(expand_postfix(r, "    items.if").unwrap().0, 4);
    }

    #[test]
    fn unknown_keys_and_other_languages_do_not_expand() {
        assert!(expand(CodeLanguage::Rust, "items.len").is_none());
        assert!(expand(CodeLanguage::Rust, "items for").is_none());
        assert!(expand(CodeLanguage::Haskell, "items.if").is_none());
        assert!(
            expand(CodeLanguage::Python, "xs.for")
                .unwrap()
                .starts_with("for ${1:item} in xs:")
        );
        assert!(has_postfix(CodeLanguage::Go) && !has_postfix(CodeLanguage::Lua));
    }

    #[test]
    fn dollars_in_the_operand_are_escaped() {
        assert_eq!(
            expand(CodeLanguage::JavaScript, "$el.not").unwrap(),
            "!\\$el"
        );
    }
}
