//! Finding TODO comments in one text.
//!
//! The comments come from the language's tree-sitter grammar when the build has it
//! (`CodeLanguage::comment_spans`: accurate, a tag in a string is not found), else from
//! a small lexer that knows the comment and string syntax of the language ([`Syntax`]).
//! Inside a comment the tag is found per line; the message is the rest of the line plus the
//! continuation lines of the same comment (the following comment-only lines, or the following
//! lines of the same block comment, up to a blank one or the next tag).

use std::path::Path;

use ccl::extra::CodeLanguage;
use regex::Regex;

use super::{Config, Item};

/// How many continuation lines a message takes at most.
const MAX_CONTINUATION: usize = 8;

// ---- the lexer ---------------------------------------------------------------------------

/// A string literal's syntax.
#[derive(Clone, Copy, Debug)]
pub struct Str {
    pub open: &'static str,
    /// May run over several lines.
    pub multiline: bool,
    /// A backslash escapes the next character.
    pub escape: bool,
    /// A character literal (`'a'`, `'\n'`) that is not a string: Rust's lifetimes and C's chars.
    pub char_like: bool,
}

/// The comment and string syntax of a language.
#[derive(Clone, Copy, Debug)]
pub struct Syntax {
    pub line: &'static [&'static str],
    /// `(open, close, nests)`.
    pub block: &'static [(&'static str, &'static str, bool)],
    pub strings: &'static [Str],
}

const fn s(open: &'static str, multiline: bool, escape: bool) -> Str {
    Str {
        open,
        multiline,
        escape,
        char_like: false,
    }
}
const fn ch(open: &'static str) -> Str {
    Str {
        open,
        multiline: false,
        escape: true,
        char_like: true,
    }
}

const RUST: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/", true)],
    strings: &[s("\"", true, true), ch("'")],
};
const C_LIKE: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/", false)],
    strings: &[s("\"", false, true), ch("'")],
};
const GO: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/", false)],
    strings: &[s("`", true, false), s("\"", false, true), ch("'")],
};
const JS: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/", false)],
    strings: &[
        s("`", true, true),
        s("\"", false, true),
        s("'", false, true),
    ],
};
const CSS: Syntax = Syntax {
    line: &[],
    block: &[("/*", "*/", false)],
    strings: &[s("\"", false, true), s("'", false, true)],
};
const PYTHON: Syntax = Syntax {
    line: &["#"],
    block: &[],
    strings: &[
        s("\"\"\"", true, true),
        s("'''", true, true),
        s("\"", false, true),
        s("'", false, true),
    ],
};
const HASH: Syntax = Syntax {
    line: &["#"],
    block: &[],
    strings: &[s("\"", false, true), s("'", false, false)],
};
const SQL: Syntax = Syntax {
    line: &["--"],
    block: &[("/*", "*/", false)],
    strings: &[s("'", true, false), s("\"", false, false)],
};
const HASKELL: Syntax = Syntax {
    line: &["--"],
    block: &[("{-", "-}", true)],
    strings: &[s("\"", false, true)],
};
const OCAML: Syntax = Syntax {
    line: &[],
    block: &[("(*", "*)", true)],
    strings: &[s("\"", true, true)],
};
const LUA: Syntax = Syntax {
    line: &["--"],
    block: &[("--[[", "]]", false)],
    strings: &[s("\"", false, true), s("'", false, true)],
};
const NIM: Syntax = Syntax {
    line: &["#"],
    block: &[("#[", "]#", true)],
    strings: &[s("\"\"\"", true, false), s("\"", false, true)],
};
const MARKUP: Syntax = Syntax {
    line: &[],
    block: &[("<!--", "-->", false)],
    strings: &[],
};
const INI: Syntax = Syntax {
    line: &[";", "#"],
    block: &[],
    strings: &[],
};
const BATCH: Syntax = Syntax {
    line: &["::", "REM ", "rem "],
    block: &[],
    strings: &[],
};
const PASCAL: Syntax = Syntax {
    line: &["//"],
    block: &[("{", "}", false), ("(*", "*)", false)],
    strings: &[s("'", false, false)],
};
const LISP: Syntax = Syntax {
    line: &[";"],
    block: &[],
    strings: &[s("\"", true, true)],
};

/// The syntax of the file `path` by its name or extension (`None`: not a source file we know).
pub fn syntax_of(path: &Path) -> Option<&'static Syntax> {
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    match name.as_str() {
        "makefile" | "gnumakefile" | "cmakelists.txt" | "dockerfile" | "justfile" | "gemfile"
        | "rakefile" | "pkgbuild" | ".gitignore" | ".dockerignore" | ".editorconfig" => {
            return Some(&HASH);
        }
        _ => {}
    }
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    Some(match ext.as_str() {
        "rs" => &RUST,
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "ino" | "java" | "cs"
        | "swift" | "dart" | "scala" | "kt" | "kts" | "proto" | "zig" | "v" | "sv" | "groovy"
        | "gradle" | "m" | "mm" | "php" | "glsl" | "wgsl" => &C_LIKE,
        "go" => &GO,
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "vue" | "svelte" | "scss"
        | "less" => &JS,
        "css" => &CSS,
        "py" | "pyw" | "pyi" | "craw" => &PYTHON,
        "sh" | "bash" | "zsh" | "ksh" | "fish" | "toml" | "yaml" | "yml" | "rb" | "r" | "mk"
        | "mak" | "cmake" | "ps1" | "psm1" | "tf" | "nix" | "pl" | "pm" | "ex" | "exs" | "jl" => {
            &HASH
        }
        "sql" => &SQL,
        "hs" | "lhs" | "elm" => &HASKELL,
        "ml" | "mli" | "mll" | "mly" | "fs" | "fsx" | "sml" => &OCAML,
        "lua" => &LUA,
        "nim" | "nims" | "nimble" => &NIM,
        "html" | "htm" | "xhtml" | "xml" | "xsd" | "xsl" | "xslt" | "xaml" | "md" | "markdown"
        | "mdx" | "vsixmanifest" | "csproj" | "fsproj" | "vcxproj" | "resx" | "plist" => &MARKUP,
        "ini" | "cfg" | "conf" | "properties" | "desktop" => &INI,
        "bat" | "cmd" => &BATCH,
        "pas" | "pp" | "dpr" | "lpr" => &PASCAL,
        "lisp" | "cl" | "el" | "clj" | "scm" | "asm" | "s" => &LISP,
        _ => return None,
    })
}

/// The byte ranges of the comments of `src`.
pub fn lex_comments(src: &str, syn: &Syntax) -> Vec<(usize, usize)> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let at_boundary = |i: usize| i == 0 || b[i - 1].is_ascii_whitespace();
    'outer: while i < b.len() {
        let rest = &b[i..];
        for (open, close, nests) in syn.block {
            if rest.starts_with(open.as_bytes()) {
                let (start, mut depth, mut j) = (i, 1, i + open.len());
                while j < b.len() {
                    if *nests && b[j..].starts_with(open.as_bytes()) {
                        depth += 1;
                        j += open.len();
                    } else if b[j..].starts_with(close.as_bytes()) {
                        depth -= 1;
                        j += close.len();
                        if depth == 0 {
                            break;
                        }
                    } else {
                        j += 1;
                    }
                }
                out.push((start, j.min(b.len())));
                i = j.min(b.len());
                continue 'outer;
            }
        }
        for l in syn.line {
            if rest.starts_with(l.as_bytes()) && (*l != "#" || at_boundary(i)) {
                let end = rest
                    .iter()
                    .position(|c| *c == b'\n')
                    .map_or(b.len(), |p| i + p);
                out.push((i, end));
                i = end;
                continue 'outer;
            }
        }
        for st in syn.strings {
            if !rest.starts_with(st.open.as_bytes()) {
                continue;
            }
            if st.char_like {
                // 'a', '\n', '\u{1F600}': a character; otherwise it is a lifetime or a tick.
                let mut j = i + 1;
                if b.get(j) == Some(&b'\\') {
                    j += 2;
                    while j < b.len() && j < i + 12 && b[j] != b'\'' && b[j] != b'\n' {
                        j += 1;
                    }
                } else if let Some(c) = src[j..].chars().next().filter(|c| *c != '\n' && *c != '\'')
                {
                    j += c.len_utf8();
                }
                if b.get(j) == Some(&b'\'') {
                    i = j + 1;
                    continue 'outer;
                }
                i += 1;
                continue 'outer;
            }
            let mut j = i + st.open.len();
            while j < b.len() {
                if st.escape && b[j] == b'\\' {
                    j += 2;
                } else if b[j..].starts_with(st.open.as_bytes()) {
                    j += st.open.len();
                    break;
                } else if !st.multiline && b[j] == b'\n' {
                    break;
                } else {
                    j += 1;
                }
            }
            i = j.min(b.len());
            continue 'outer;
        }
        i += 1;
    }
    out
}

/// The comments of `text` in the file `path`: by the grammar when the build has one for it, else
/// by the lexer.  `None`: not a source file we know.
pub fn comment_spans(path: &Path, text: &str) -> Option<Vec<(usize, usize)>> {
    let lang = language_of(path);
    if let Some(spans) = lang.comment_spans(text) {
        return Some(spans);
    }
    syntax_of(path).map(|syn| lex_comments(text, syn))
}

/// The highlighting language of `path` (the IDE's languages know their own: Craw is Python's grammar).
fn language_of(path: &Path) -> CodeLanguage {
    match crate::lang::for_path(path).map(|l| l.highlighting_of(path)) {
        Some(l) if l != CodeLanguage::None => l,
        _ => CodeLanguage::from_path(path),
    }
}

/// Whether `path` is a file the scanner reads.
pub fn is_scannable(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name.ends_with(".min.js")
        || name.ends_with(".min.css")
        || name.ends_with(".lock")
        || name.ends_with(".svg")
        || name.ends_with(".map")
    {
        return false;
    }
    syntax_of(path).is_some() || language_of(path).has_comment_grammar()
}

// ---- the tags ------------------------------------------------------------------------------

/// The compiled search for a [`Config`].
pub struct Matcher {
    cfg: Config,
    /// Finds a line's tag (with its groups).
    line: Regex,
    /// Cheap test of a whole text before any parsing.
    quick: Regex,
    /// The tag words alone: a continuation line with one starts a TODO of its own.
    words: Regex,
    custom: bool,
}

impl Matcher {
    /// Compiles `cfg`; the error is the regular expression's.
    pub fn new(cfg: &Config) -> Result<Matcher, String> {
        let case = if cfg.case_sensitive { "" } else { "(?i)" };
        let words: Vec<String> = {
            let mut w: Vec<&str> = cfg.tags.iter().map(|t| t.name.as_str()).collect();
            w.sort_by_key(|x| std::cmp::Reverse(x.len()));
            w.iter().map(|x| regex::escape(x)).collect()
        };
        let alt = if words.is_empty() {
            "(?:\\b\\B)".to_string()
        } else {
            format!("(?:{})", words.join("|"))
        };
        let custom = !cfg.regex.trim().is_empty();
        let words = Regex::new(&format!("{case}\\b{alt}\\b")).map_err(|e| e.to_string())?;
        let (line, quick) = if custom {
            let r = Regex::new(&format!("{case}{}", cfg.regex.trim()))
                .map_err(|e| format!("The regular expression is not valid: {e}"))?;
            (r.clone(), r)
        } else {
            let pattern = String::from(case)
                + r"\b(?P<tag>"
                + &alt
                + r")\b(?:\((?P<author>[^)\r\n]{0,60})\))?(?P<prio>!{1,3})?[ \t]*(?P<sep>[:\-\x{2013}\x{2014}][ \t]*)?(?P<msg>[^\r\n]*)";
            let line = Regex::new(&pattern).map_err(|e| e.to_string())?;
            let quick = Regex::new(&format!("{case}{alt}")).map_err(|e| e.to_string())?;
            (line, quick)
        };
        Ok(Matcher {
            cfg: cfg.clone(),
            line,
            quick,
            words,
            custom,
        })
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// The tag as configured (`todo` -> `TODO`); unknown words are uppercased.
    fn canonical(&self, word: &str) -> String {
        self.cfg
            .tag_index(word)
            .map_or_else(|| word.to_uppercase(), |i| self.cfg.tags[i].name.clone())
    }

    /// The tag in `seg` (a comment's line text), with its offsets: `(item without position, byte start of the tag)`.
    fn find(&self, seg: &str) -> Option<(Item, usize)> {
        if self.custom {
            let c = self.line.captures(seg)?;
            let m = c.get(0)?;
            let word = c.name("tag").map(|g| g.as_str().to_string()).or_else(|| {
                let t = m.as_str();
                let w: String = t
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                (!w.is_empty()).then_some(w)
            })?;
            let author = c
                .name("author")
                .or_else(|| c.get(1))
                .map(|g| g.as_str().trim().to_string())
                .filter(|a| !a.is_empty());
            let msg = clean_message(&seg[m.end()..]);
            let prio = c.name("prio").map_or(0, |g| g.as_str().len().min(3) as u8);
            return Some((
                Item {
                    tag: self.canonical(&word),
                    message: msg,
                    author,
                    priority: prio,
                    line: 0,
                    col: 0,
                    end_line: 0,
                },
                m.start(),
            ));
        }
        // The first tag that reads as one: at the start of the comment text (`// TODO fix`), or with an
        // author, `!`s or a colon after it (`// see below: TODO: fix`).  Prose that merely mentions
        // the word (`// the TODO list`) is not a TODO.
        for c in self.line.captures_iter(seg) {
            let Some(tag) = c.name("tag") else { continue };
            let starts = strip_markers(&seg[..tag.start()]).is_empty();
            let marked = c.name("author").is_some()
                || c.name("prio").is_some()
                || c.name("sep").is_some_and(|s| s.as_str().starts_with(':'));
            if !starts && !marked {
                continue;
            }
            return Some((
                Item {
                    tag: self.canonical(tag.as_str()),
                    message: clean_message(c.name("msg").map_or("", |m| m.as_str())),
                    author: c
                        .name("author")
                        .map(|a| a.as_str().trim().to_string())
                        .filter(|a| !a.is_empty()),
                    priority: c.name("prio").map_or(0, |p| p.as_str().len().min(3) as u8),
                    line: 0,
                    col: 0,
                    end_line: 0,
                },
                tag.start(),
            ));
        }
        None
    }

    fn quick_has(&self, text: &str) -> bool {
        self.quick.is_match(text)
    }
}

/// A message without the closer of a block comment and the blanks around it.
fn clean_message(s: &str) -> String {
    let mut t = s.trim();
    // One closer: a block comment's own end (an inner `{- -}` pair stays).
    for closer in ["*/", "-->", "-}", "*)", "#}", "]]"] {
        if let Some(x) = t.strip_suffix(closer) {
            // Only an unmatched closer: the message's own `(* x *)` pairs stay.
            let opener = match closer {
                "*/" => "/*",
                "-->" => "<!--",
                "-}" => "{-",
                "*)" => "(*",
                "#}" => "{#",
                _ => "[[",
            };
            if t.matches(closer).count() > t.matches(opener).count() {
                t = x.trim_end();
            }
            break;
        }
    }
    t.to_string()
}

/// A continuation line's text without its comment marker (`//`, `///`, `#`, ` *`, `<!--`...).
fn strip_markers(s: &str) -> &str {
    let mut t = s.trim();
    loop {
        let before = t;
        for open in [
            "<!--", "(*", "{-", "{#", "/**", "/*", "//!", "///", "//", "#!", "##", "#", "--", ";;",
            ";", "%", "*", "::",
        ] {
            if let Some(x) = t.strip_prefix(open) {
                t = x.trim_start();
                break;
            }
        }
        if t == before {
            break;
        }
    }
    let t = t.trim_end();
    let mut t2 = t;
    for closer in ["*/", "-->", "-}", "*)", "#}"] {
        if let Some(x) = t2.strip_suffix(closer) {
            t2 = x.trim_end();
        }
    }
    t2
}

/// Line starts of a text.
struct Lines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Lines<'a> {
        let mut starts = vec![0];
        starts.extend(
            text.bytes()
                .enumerate()
                .filter(|(_, b)| *b == b'\n')
                .map(|(i, _)| i + 1),
        );
        Lines { text, starts }
    }
    fn line_of(&self, byte: usize) -> usize {
        self.starts
            .partition_point(|s| *s <= byte)
            .saturating_sub(1)
    }
    /// The line without its break.
    fn range(&self, l: usize) -> (usize, usize) {
        let a = self.starts[l];
        let mut e = self.starts.get(l + 1).map_or(self.text.len(), |n| n - 1);
        if e > a && self.text.as_bytes()[e - 1] == b'\r' {
            e -= 1;
        }
        (a, e)
    }
    fn len(&self) -> usize {
        // A final empty "line" after a closing break is not one.
        if self.text.ends_with('\n') {
            self.starts.len() - 1
        } else {
            self.starts.len()
        }
    }
}

/// The index of the comment containing `byte`.
fn span_at(spans: &[(usize, usize)], byte: usize) -> Option<usize> {
    let i = spans.partition_point(|s| s.1 <= byte);
    spans.get(i).filter(|s| s.0 <= byte).map(|_| i)
}

/// Every TODO comment of `text`, the text of the file `path`.
pub fn scan_text(path: &Path, text: &str, m: &Matcher) -> Vec<Item> {
    let mut out = Vec::new();
    let is_md = matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("md" | "markdown" | "mdx")
    );
    if is_md && m.cfg.markdown_tasks {
        markdown_tasks(text, &m.cfg, &mut out);
    }
    if !m.quick_has(text) {
        out.sort_by_key(|i| i.line);
        return out;
    }
    let Some(spans) = comment_spans(path, text) else {
        return out;
    };
    scan_spans(text, &spans, m, &mut out);
    out.sort_by_key(|i| (i.line, i.col));
    out
}

/// [`scan_text`]'s core: the tags inside `spans` (sorted byte ranges of `text`).
pub fn scan_spans(text: &str, spans: &[(usize, usize)], m: &Matcher, out: &mut Vec<Item>) {
    let lines = Lines::new(text);
    for (si, &(a, b)) in spans.iter().enumerate() {
        let b = b.min(text.len());
        if a >= b
            || !text.is_char_boundary(a)
            || !text.is_char_boundary(b)
            || !m.quick_has(&text[a..b])
        {
            continue;
        }
        let (l0, l1) = (lines.line_of(a), lines.line_of(b.saturating_sub(1)));
        let mut l = l0;
        // The line just after a tag's message is a continuation only up to here.
        while l <= l1 && l < lines.len() {
            let (ls, le) = lines.range(l);
            let (from, to) = (ls.max(a), le.min(b));
            if from >= to {
                l += 1;
                continue;
            }
            let seg = &text[from..to];
            let Some((mut item, at)) = m.find(seg) else {
                l += 1;
                continue;
            };
            let tag_byte = from + at;
            item.line = l as u32 + 1;
            item.col = text[ls..tag_byte].chars().count() as u32 + 1;
            item.end_line = item.line;
            // The comment of the tag starts a line (nothing but blanks before it)?
            let standalone = text[ls..a.max(ls)].trim().is_empty();
            let col_of_span = text[ls..a.max(ls)].chars().count();
            let mut next = l + 1;
            let mut taken = 0;
            while taken < MAX_CONTINUATION && next < lines.len() {
                let (ns, ne) = lines.range(next);
                let line = &text[ns..ne];
                let lead = line.len() - line.trim_start().len();
                if lead >= line.len() {
                    break;
                }
                let at_byte = ns + lead;
                let Some(sj) = span_at(spans, at_byte) else {
                    break;
                };
                let (sa, sb) = spans[sj];
                let content = &text[at_byte..sb.min(ne)];
                let ok = if sa >= ns {
                    // A comment starting on this line, with nothing before it: a line of a comment block.
                    sj != si
                        && sa == at_byte
                        && (standalone || text[ns..sa].chars().count() == col_of_span)
                } else {
                    // The inside of the block comment the tag is in.
                    sj == si
                };
                let more = strip_markers(content);
                if !ok || more.is_empty() || m.quick_has_tag(more) {
                    break;
                }
                if !item.message.is_empty() {
                    item.message.push(' ');
                }
                item.message.push_str(more);
                item.end_line = next as u32 + 1;
                taken += 1;
                next += 1;
            }
            out.push(item);
            l += 1;
        }
    }
}

impl Matcher {
    /// Whether the continuation text `s` starts a tag of its own.
    fn quick_has_tag(&self, s: &str) -> bool {
        self.words.is_match(s) || self.find(s).is_some()
    }
}

/// `- [ ] text` items of a Markdown text.
fn markdown_tasks(text: &str, cfg: &Config, out: &mut Vec<Item>) {
    let tag = cfg
        .tags
        .iter()
        .find(|t| t.name == "TODO")
        .or(cfg.tags.first())
        .map_or("TODO".to_string(), |t| t.name.clone());
    let mut fence = false;
    for (i, line) in text.lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        let Some(rest) = ["- [ ]", "* [ ]", "+ [ ]"]
            .iter()
            .find_map(|p| t.strip_prefix(p))
        else {
            continue;
        };
        let msg = rest.trim();
        if msg.is_empty() {
            continue;
        }
        let col = line.len() - t.len();
        out.push(Item {
            tag: tag.clone(),
            message: msg.to_string(),
            author: None,
            priority: 0,
            line: i as u32 + 1,
            col: line[..col].chars().count() as u32 + 1,
            end_line: i as u32 + 1,
        });
    }
}

/// `TODO(name): ` in the comment syntax of the file `path`, to insert at the caret: the text and how
/// many characters the caret goes back from its end (a block comment's closer stays after it).
pub fn comment_template(path: &Path, tag: &str, author: &str) -> (String, usize) {
    let who = if author.is_empty() {
        String::new()
    } else {
        format!("({author})")
    };
    let body = format!("{tag}{who}: ");
    match syntax_of(path) {
        Some(syn) if !syn.line.is_empty() => (format!("{} {body}", syn.line[0].trim_end()), 0),
        Some(syn) if !syn.block.is_empty() => {
            let (open, close, _) = syn.block[0];
            (format!("{open} {body} {close}"), close.chars().count() + 1)
        }
        _ => (format!("// {body}"), 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scan(name: &str, text: &str) -> Vec<Item> {
        let m = Matcher::new(&Config::default()).unwrap();
        scan_text(&PathBuf::from(name), text, &m)
    }

    fn scan_with(cfg: &Config, name: &str, text: &str) -> Vec<Item> {
        scan_text(&PathBuf::from(name), text, &Matcher::new(cfg).unwrap())
    }

    /// (tag, message, line) of each.
    fn brief(v: &[Item]) -> Vec<(String, String, u32)> {
        v.iter()
            .map(|i| (i.tag.clone(), i.message.clone(), i.line))
            .collect()
    }

    fn b(tag: &str, msg: &str, line: u32) -> (String, String, u32) {
        (tag.to_string(), msg.to_string(), line)
    }

    #[test]
    fn rust_line_and_block_comments_but_not_strings() {
        let src = "fn main() {\n    let s = \"// TODO in a string\";\n    // TODO: real one\n    /* FIXME block */\n    let c = 'x'; // HACK trailing\n}\n";
        assert_eq!(
            brief(&scan("a.rs", src)),
            [
                b("TODO", "real one", 3),
                b("FIXME", "block", 4),
                b("HACK", "trailing", 5)
            ]
        );
    }

    #[test]
    fn nested_block_comments_and_raw_strings_in_rust() {
        let src = "/* outer /* TODO: inner */ still comment\n FIXME: after inner */\nlet r = r#\"/* TODO fake */\"#;\nlet x = 1; /* NOTE ok */\n";
        let got = brief(&scan("a.rs", src));
        assert_eq!(
            got.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(),
            ["TODO", "FIXME", "NOTE"],
            "{got:?}"
        );
        assert!(
            got.iter().all(|g| g.2 != 3),
            "nothing in the raw string: {got:?}"
        );
    }

    #[test]
    fn the_lexer_agrees_for_languages_without_a_grammar() {
        let cfg = Config::default();
        let m = Matcher::new(&cfg).unwrap();
        let run = |name: &str, src: &str| -> Vec<(String, String, u32)> {
            let syn = syntax_of(&PathBuf::from(name)).unwrap();
            let spans = lex_comments(src, syn);
            let mut out = Vec::new();
            scan_spans(src, &spans, &m, &mut out);
            brief(&out)
        };
        // OCaml: nested (* *), strings.
        assert_eq!(
            run(
                "a.ml",
                "let s = \"(* TODO no *)\" (* TODO: (* nested *) yes *)\n"
            ),
            [b("TODO", "(* nested *) yes", 1)]
        );
        // Haskell.
        assert_eq!(
            run(
                "a.hs",
                "x = \"-- TODO no\" -- TODO: yes\n{- FIXME: block {- nested -} -}\n"
            ),
            [b("TODO", "yes", 1), b("FIXME", "block {- nested -}", 2)]
        );
        // Markdown HTML comments.
        assert_eq!(
            run("a.md", "text TODO not a comment\n<!-- TODO: hidden -->\n"),
            [b("TODO", "hidden", 2)]
        );
        // Shell: a # inside a word or string is not a comment.
        assert_eq!(
            run("a.sh", "echo \"# TODO no\" $# # TODO: yes\n"),
            [b("TODO", "yes", 1)]
        );
        // SQL.
        assert_eq!(
            run(
                "a.sql",
                "select '-- TODO no'; -- TODO: yes\n/* FIXME multi\n line */\n"
            ),
            [b("TODO", "yes", 1), b("FIXME", "multi line", 2)]
        );
        // Rust-like with lifetimes and chars.
        assert_eq!(
            run("a.zig", "const a = \"// TODO no\"; // TODO yes\n"),
            [b("TODO", "yes", 1)]
        );
    }

    #[test]
    fn every_listed_language_finds_its_comments() {
        // (file, a source line with a tag in a comment and one in a string).
        let cases = [
            ("a.rs", "let s = \"TODO s\"; // TODO c\n"),
            ("a.go", "s := \"TODO s\" // TODO c\n"),
            ("a.nim", "let s = \"TODO s\" # TODO c\n"),
            ("a.zig", "const s = \"TODO s\"; // TODO c\n"),
            ("a.c", "char *s = \"TODO s\"; // TODO c\n"),
            ("a.cpp", "const char *s = \"TODO s\"; /* TODO c */\n"),
            ("a.py", "s = 'TODO s'  # TODO c\n"),
            ("a.craw", "s = \"TODO s\"  # TODO c\n"),
            ("a.js", "const s = 'TODO s'; // TODO c\n"),
            ("a.ts", "const s: string = `TODO s`; /* TODO c */\n"),
            ("a.html", "<p title=\"TODO s\">x</p><!-- TODO c -->\n"),
            ("a.css", ".a { content: \"TODO s\"; } /* TODO c */\n"),
            ("a.sql", "select 'TODO s'; -- TODO c\n"),
            ("a.sh", "echo 'TODO s' # TODO c\n"),
            ("a.md", "TODO s\n<!-- TODO c -->\n"),
            ("a.toml", "k = \"TODO s\" # TODO c\n"),
            ("a.yaml", "k: \"TODO s\" # TODO c\n"),
            ("a.hs", "s = \"TODO s\" -- TODO c\n"),
            ("a.ml", "let s = \"TODO s\" (* TODO c *)\n"),
        ];
        for (file, src) in cases {
            let got = scan(file, src);
            assert_eq!(got.len(), 1, "{file}: {got:?}");
            assert_eq!(got[0].message, "c", "{file}: {got:?}");
        }
    }

    #[test]
    fn author_priority_and_separators_are_parsed() {
        let got = scan(
            "a.rs",
            "// TODO(alice): fix the thing\n// FIXME(bob)!!: urgent\n// TODO!: shout\n// HACK - dash\n// NOTE no separator\n// XXX(): empty author\n",
        );
        assert_eq!(
            (
                got[0].author.as_deref(),
                got[0].priority,
                got[0].message.as_str()
            ),
            (Some("alice"), 0, "fix the thing")
        );
        assert_eq!(
            (
                got[1].author.as_deref(),
                got[1].priority,
                got[1].message.as_str()
            ),
            (Some("bob"), 2, "urgent")
        );
        assert_eq!(
            (
                got[2].author.as_deref(),
                got[2].priority,
                got[2].message.as_str()
            ),
            (None, 1, "shout")
        );
        assert_eq!(got[3].message, "dash");
        assert_eq!(got[4].message, "no separator");
        assert_eq!(got[5].author, None);
    }

    #[test]
    fn continuation_lines_join_until_a_blank_line_or_the_next_tag() {
        let src = "// TODO: first line\n// second line\n//   third\n//\n// not part\n// FIXME: other\n// goes on\nfn x() {}\n";
        let got = scan("a.rs", src);
        assert_eq!(got.len(), 2);
        assert_eq!(
            (got[0].message.as_str(), got[0].line, got[0].end_line),
            ("first line second line third", 1, 3)
        );
        assert_eq!(
            (got[1].message.as_str(), got[1].line, got[1].end_line),
            ("other goes on", 6, 7)
        );
        // Code between breaks the block; a trailing comment's next line needs the same column.
        let src = "let a = 1; // TODO: trailing\n// separate\n";
        assert_eq!(scan("a.rs", src)[0].message, "trailing");
        let src = "/*\n * TODO: in a block\n *   continues here\n *\n * more text\n */\n";
        let got = scan("a.c", src);
        assert_eq!(
            (got[0].message.as_str(), got[0].end_line),
            ("in a block continues here", 3)
        );
    }

    #[test]
    fn columns_count_characters_and_unicode_survives() {
        let got = scan(
            "a.rs",
            "let s = \"\u{4fee}\u{6b63}\"; // TODO: \u{4fee}\u{6b63}\u{3059}\u{308b} \u{1F600}\n",
        );
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].message, "\u{4fee}\u{6b63}\u{3059}\u{308b} \u{1F600}");
        assert_eq!(got[0].col, 18, "{got:?}");
    }

    #[test]
    fn case_words_and_custom_tags() {
        assert!(
            scan(
                "a.rs",
                "// todo: lowercase\n// TODOS: plural\n// MYTODO: no\n// TODO_X\n"
            )
            .is_empty()
        );
        let cfg = Config {
            case_sensitive: false,
            ..Default::default()
        };
        assert_eq!(
            scan_with(&cfg, "a.rs", "// todo: lowercase\n")[0].tag,
            "TODO"
        );
        let mut cfg = Config::default();
        cfg.tags
            .push(crate::todo::TagDef::new("PERF", "hint", "gauge"));
        assert_eq!(
            scan_with(&cfg, "a.rs", "// PERF: slow loop\n")[0].tag,
            "PERF"
        );
    }

    #[test]
    fn prose_that_mentions_a_tag_word_is_not_a_todo() {
        let got = scan(
            "a.rs",
            "// A demo for the TODO window.\n// the FIXME list is long\n// see below: TODO: but this one is\n// NOTE that this starts the comment\n/// HACK(x) with an author\nlet a = 1; // and a NOTE! with a mark\n",
        );
        assert_eq!(
            brief(&got),
            [
                b("TODO", "but this one is", 3),
                b("NOTE", "that this starts the comment", 4),
                b("HACK", "with an author", 5),
                b("NOTE", "with a mark", 6)
            ]
        );
    }

    #[test]
    fn a_regular_expression_replaces_the_tag_search() {
        let mut cfg = Config {
            regex: r"TODO\(([^)]*)\):".into(),
            ..Default::default()
        };
        let got = scan_with(
            &cfg,
            "a.rs",
            "// TODO(carol): with author\n// TODO: without\n",
        );
        assert_eq!(got.len(), 1);
        assert_eq!(
            (
                got[0].tag.as_str(),
                got[0].author.as_deref(),
                got[0].message.as_str()
            ),
            ("TODO", Some("carol"), "with author")
        );
        cfg.regex = "(".into();
        assert!(Matcher::new(&cfg).is_err());
    }

    #[test]
    fn markdown_task_items_are_optional_and_skip_code_fences() {
        let src = "- [ ] write docs\n- [x] done\n```\n- [ ] in a fence\n```\n  * [ ] nested\n";
        assert!(scan("a.md", src).is_empty());
        let cfg = Config {
            markdown_tasks: true,
            ..Default::default()
        };
        let got = scan_with(&cfg, "a.md", src);
        assert_eq!(
            brief(&got),
            [b("TODO", "write docs", 1), b("TODO", "nested", 6)]
        );
    }

    #[test]
    fn unknown_files_are_not_scanned_and_crlf_is_handled() {
        assert!(!is_scannable(Path::new("a.bin")));
        assert!(!is_scannable(Path::new("x.min.js")));
        assert!(is_scannable(Path::new("Makefile")));
        let got = scan("a.rs", "// TODO: crlf\r\n// more\r\nfn a() {}\r\n");
        assert_eq!((got[0].message.as_str(), got[0].end_line), ("crlf more", 2));
    }

    #[test]
    fn the_inserted_comment_uses_the_language_syntax() {
        assert_eq!(
            comment_template(Path::new("a.rs"), "TODO", "ann"),
            ("// TODO(ann): ".to_string(), 0)
        );
        assert_eq!(
            comment_template(Path::new("a.py"), "TODO", ""),
            ("# TODO: ".to_string(), 0)
        );
        assert_eq!(
            comment_template(Path::new("a.html"), "TODO", ""),
            ("<!-- TODO:  -->".to_string(), 4)
        );
        assert_eq!(
            comment_template(Path::new("a.css"), "TODO", ""),
            ("/* TODO:  */".to_string(), 3)
        );
    }
}
