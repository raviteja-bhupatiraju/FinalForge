//! Haskell: forms designed in Final Forge, programs built with cabal over CCL's C ABI (the `ccl-ffi` package of the
//! project's [`Runtime`], see [`super::haskell_runtime`]).
//!
//! A form's unit is three modules beside its `.rfm` (all in `src/`):
//!
//! * `Unit1.hs`, the handlers (yours; Final Forge adds a function when an event is double-clicked): top-level
//!   functions named after the form's methods, `button1Click :: Form1 -> Button -> IO ()`, with the event's typed
//!   arguments when it has some (`Form1 -> Edit -> KeyArgs -> IO ()`);
//! * `Unit1Form.hs`, generated: `data Form1` (a record with the form and a typed field per component, `button1 form`),
//!   `registerClasses` (only the classes the form uses are linked), `fromForm`, and the form's text;
//! * `Unit1Wire.hs`, generated: `create`, which registers the methods the `.rfm` names that `Unit1` defines (by name,
//!   through `Ccl.Handles`), loads the form and returns the record.  (It is a module of its own because `Unit1`
//!   imports `Unit1Form` and `Unit1Wire` imports `Unit1`.)
//!
//! `src/Main.hs` lists the units between its `rust-studio:` lines ([`super::forms::MainSyntax`]); the cabal file's
//! `other-modules` between its own; `cabal.project` names the `ccl-ffi` package of the CCL runtime.

use std::path::{Path, PathBuf};

use super::capi::Runtime;
use super::forms::{self, MainSyntax, MainUnit};
use super::{FormUnits, UnitHandler};

/// Haskell's form units (see the module docs).
pub struct HaskellUnits;

const KEYWORDS: &[&str] = &[
    "case", "class", "data", "default", "deriving", "do", "else", "foreign", "if", "import", "in",
    "infix", "infixl", "infixr", "instance", "let", "module", "newtype", "of", "then", "type",
    "where", "mdo", "rec", "proc", "forall",
];

/// `name` as a Haskell variable (`Button1` -> `button1`, `Type` -> `type'`).
fn var_name(name: &str) -> String {
    let mut c = name.chars();
    let s = c
        .next()
        .map(|f| f.to_ascii_lowercase().to_string() + c.as_str())
        .unwrap_or_default();
    let s: String = s
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let s = if s.is_empty() || s.starts_with(|ch: char| ch.is_ascii_digit()) {
        format!("c{s}")
    } else {
        s
    };
    if KEYWORDS.contains(&s.as_str()) {
        format!("{s}'")
    } else {
        s
    }
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
        .unwrap_or_default()
}

/// The module of unit `rfm` (`unit1.rfm` -> `Unit1`).
pub fn unit_module(rfm: &Path) -> String {
    cap(&crate::designer::codegen::unit_module(rfm))
}

/// The generated modules of unit `unit` (`Unit1.hs` -> `Unit1Form.hs`, `Unit1Wire.hs`).
pub fn form_module_path(unit: &Path) -> PathBuf {
    let stem = unit
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    unit.with_file_name(format!("{stem}Form.hs"))
}

pub fn wire_module_path(unit: &Path) -> PathBuf {
    let stem = unit
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    unit.with_file_name(format!("{stem}Wire.hs"))
}

fn form_type_for(form: &str) -> String {
    if form.is_empty()
        || forms::is_bound(form)
        || !form.starts_with(|c: char| c.is_ascii_alphabetic())
    {
        format!("{}Controls", cap(form))
    } else {
        cap(form)
    }
}

/// A Haskell string literal.
fn literal(text: &str) -> String {
    let mut s = String::from("\"");
    let mut after_numeric = false;
    for c in text.chars() {
        let numeric = !c.is_ascii() || (c as u32) < 32 && !matches!(c, '\n' | '\t' | '\r');
        if after_numeric && c.is_ascii_digit() {
            s.push_str("\\&");
        }
        after_numeric = false;
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\t' => s.push_str("\\t"),
            '\r' => s.push_str("\\r"),
            c if numeric => {
                s.push_str(&format!("\\{}", c as u32));
                after_numeric = true;
            }
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

// ---- the unit's code -------------------------------------------------------------

/// A top-level function of the unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HsFn {
    pub name: String,
    /// The 0-based line of its first equation.
    pub line: usize,
    /// The 0-based first line of it: its doc comment, signature and equations.
    pub start: usize,
    /// The 0-based line after its last line (trailing blank lines not counted).
    pub end: usize,
    /// Its type signature, on one line.
    pub sig: Option<String>,
    /// The text after the first `=`, over all its lines (of every equation).
    pub body: String,
    /// How many equations (not signatures) it has.
    pub equations: usize,
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '\''
}

/// The top-level functions of Haskell source `text` (those with a signature or an equation at column 0).
pub fn functions(text: &str) -> Vec<HsFn> {
    let lines: Vec<&str> = text.lines().collect();
    let skip = [
        "module", "import", "data", "type", "newtype", "class", "instance", "where", "infix",
        "infixl", "infixr", "deriving", "default", "foreign", "main",
    ];
    let mut out: Vec<HsFn> = Vec::new();
    let mut in_block_comment = false;
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if in_block_comment {
            in_block_comment &= !l.contains("-}");
            i += 1;
            continue;
        }
        if l.starts_with("{-") && !l.contains("-}") {
            in_block_comment = true;
        }
        let name: String = l.chars().take_while(|c| is_name_char(*c)).collect();
        let first_ok = l.starts_with(|c: char| c.is_ascii_lowercase() || c == '_');
        if !first_ok || name.is_empty() || (skip.contains(&name.as_str()) && name != "main") {
            i += 1;
            continue;
        }
        let rest = l[name.len()..].trim_start();
        let is_sig = rest.starts_with("::");
        // The block: this line and the indented lines after it, then the following equations of the same name.
        let mut end = i + 1;
        while end < lines.len()
            && (lines[end].starts_with(' ')
                || lines[end].starts_with('\t')
                || lines[end].is_empty())
        {
            end += 1;
        }
        let mut block_end = end;
        while block_end > i + 1 && lines[block_end - 1].trim().is_empty() {
            block_end -= 1;
        }
        if let Some(f) = out.last_mut().filter(|f| f.name == name) {
            if !is_sig {
                if f.equations == 0 && f.line == usize::MAX {
                    f.line = i;
                }
                f.equations += 1;
                let b = body_of(&lines[i..block_end]);
                if f.body.is_empty() {
                    f.body = b;
                } else {
                    f.body.push('\n');
                    f.body.push_str(&b);
                }
            }
            f.end = block_end;
        } else {
            let mut start = i;
            while start > 0 && lines[start - 1].trim_start().starts_with("--") {
                start -= 1;
            }
            let sig = is_sig.then(|| {
                lines[i..block_end]
                    .iter()
                    .map(|s| s.trim())
                    .collect::<Vec<_>>()
                    .join(" ")
                    .split_once("::")
                    .map(|(_, t)| t.trim().to_string())
                    .unwrap_or_default()
            });
            out.push(HsFn {
                name,
                line: if is_sig { usize::MAX } else { i },
                start,
                end: block_end,
                sig,
                body: if is_sig {
                    String::new()
                } else {
                    body_of(&lines[i..block_end])
                },
                equations: usize::from(!is_sig),
            });
        }
        i = end;
    }
    for f in &mut out {
        if f.line == usize::MAX {
            f.line = f.start;
        }
    }
    out
}

/// The text after the first `=` of an equation's lines, without comments.
fn body_of(lines: &[&str]) -> String {
    let text = lines.join("\n");
    // Guards (`f x | x > 0 = ...`) are code, never an empty stub.
    if let Some((head, _)) = text.split_once('=')
        && head.contains('|')
    {
        return text.trim().to_string();
    }
    let after = text.split_once('=').map(|(_, b)| b).unwrap_or("");
    after
        .lines()
        .map(|l| l.split("--").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn handler_fn(text: &str, method: &str) -> Option<HsFn> {
    let name = handler_ident(method);
    functions(text).into_iter().find(|f| {
        f.name == name
            || ccl::event::same_method(&f.name, method)
            || ccl::event::same_method(f.name.trim_end_matches('\''), method)
    })
}

/// For every byte: whether it is code (not a comment, a string or a character).
fn code_mask(text: &str) -> Vec<bool> {
    let b = text.as_bytes();
    let mut mask = vec![true; b.len()];
    let symbol = |i: usize| {
        b.get(i)
            .is_some_and(|c| b"!#$%&*+./<=>?@\\^|-~:".contains(c))
    };
    let mut i = 0;
    while i < b.len() {
        let start = i;
        if b[i..].starts_with(b"{-") {
            let mut depth = 0;
            while i < b.len() {
                if b[i..].starts_with(b"{-") {
                    depth += 1;
                    i += 2;
                } else if b[i..].starts_with(b"-}") {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if symbol(i) {
            // `--` and longer runs of dashes start a comment, `-->` is an operator.
            while symbol(i) {
                i += 1;
            }
            if i - start < 2 || !b[start..i].iter().all(|c| *c == b'-') {
                continue;
            }
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
        } else if b[i] == b'\'' && !text[..i].chars().next_back().is_some_and(is_name_char) {
            // `'x'` and `'\n'`, not the quote of `foldl'` nor a quoted name.
            let close = if b.get(i + 1) == Some(&b'\\') {
                text.get(i + 3..)
                    .and_then(|r| r.find('\''))
                    .map(|n| i + 3 + n)
            } else {
                text[i + 1..]
                    .chars()
                    .next()
                    .map(|c| i + 1 + c.len_utf8())
                    .filter(|&n| b.get(n) == Some(&b'\''))
            };
            let Some(close) = close else {
                i += 1;
                continue;
            };
            i = close + 1;
        } else {
            i += 1;
            continue;
        }
        i = i.min(b.len());
        mask[start..i].fill(false);
    }
    mask
}

/// The words of `text` that are the top-level function `name` of module `module`: its
/// signature and equations, its export, and its uses by the bare (or the module's
/// own qualified) name.
fn handler_words(text: &str, name: &str, module: &str) -> Vec<std::ops::Range<usize>> {
    let mask = code_mask(text);
    let starts = forms::block_starts(text, &mask);
    // The module's header, whose outer parentheses hold the exports.
    let header = starts
        .iter()
        .find(|&&s| text[s..].starts_with("module "))
        .and_then(|&s| {
            forms::whole_words(text, &mask, "where", is_name_char)
                .into_iter()
                .find(|w| w.start > s)
                .map(|w| s..w.end)
        })
        .unwrap_or(0..0);
    let words = forms::whole_words(text, &mask, name, is_name_char);
    forms::bare_uses(&starts, words, |w| {
        if header.contains(&w.start) {
            // `Doc (save)` exports a field or a method of `Doc`.
            let outer = forms::enclosing(text, &mask, w.start)
                .is_some_and(|open| forms::enclosing(text, &mask, open).is_none());
            return if outer {
                forms::Word::Definition
            } else {
                forms::Word::Other
            };
        }
        word_kind(text, &mask, &starts, module, w)
    })
}

/// What the word at `w` is, from the code around it on its line (patterns and
/// bindings are rarely longer).
fn word_kind(
    text: &str,
    mask: &[bool],
    starts: &[usize],
    module: &str,
    w: &std::ops::Range<usize>,
) -> forms::Word {
    use forms::Word::{Binding, Definition, Other, Use};
    let line = text[..w.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[w.end..].find('\n').map_or(text.len(), |i| w.end + i);
    if line == w.start {
        return Definition;
    }
    let block = starts[..forms::block_of(starts, w.start)].last().copied();
    let head = text[block.unwrap_or(0)..]
        .split(|c: char| !is_name_char(c))
        .next()
        .unwrap_or("");
    if ["import", "data", "newtype", "type", "class", "foreign"].contains(&head) {
        return Other;
    }
    let before = forms::tokens(text, mask, line..w.start, is_name_char);
    let after = forms::tokens(text, mask, w.end..end, is_name_char);
    // `Doc.save`; `doc.save` may be a field.
    if text[..w.start].ends_with('.') {
        let own = before.len() >= 2 && before[before.len() - 2] == module;
        return if own { Use } else { Other };
    }
    let next = after.first().copied();
    if next == Some("::") || next == Some(",") && after.contains(&"::") {
        // `load, save :: ...` at the margin is a signature of both.
        return if block == Some(line) {
            Definition
        } else {
            Binding
        };
    }
    if forms::enclosing(text, mask, w.start).is_some_and(|i| text.as_bytes()[i] == b'{')
        && matches!(before.last(), Some(&"{" | &","))
    {
        // A field that is set, or one that is bound to its own name.
        return if next == Some("=") { Other } else { Binding };
    }
    let guard = before.contains(&"|");
    let (mut at, mut from) = (w.start, w.end);
    // In `(save, b) = ...` what follows the brackets says what it is.
    loop {
        let brackets = forms::enclosing(text, mask, at)
            .filter(|&i| text.as_bytes()[i] != b'{')
            .and_then(|open| Some((open, forms::closing(text, mask, open)?)))
            .filter(|(_, close)| *close < end);
        let to = brackets.map_or(end, |(_, close)| close);
        let inner = forms::tokens(text, mask, from..to, is_name_char);
        if let Some(kind) = kind_before(&inner, &before, guard) {
            return kind;
        }
        match brackets {
            Some((open, close)) => (at, from) = (open, close + 1),
            None => return Use,
        }
    }
}

/// What the word before `after` (the code up to the end of its brackets) is, where that
/// says it.
fn kind_before(after: &[&str], before: &[&str], guard: bool) -> Option<forms::Word> {
    use forms::Word::{Binding, Use};
    for t in after {
        match *t {
            "then" | "else" | "in" | "do" | "of" | "let" | "where" | "if" | "case" | "\\" | ";" => {
                return Some(Use);
            }
            "," => return None,
            // `save x | x > 0 = ...`, but `[save x | x <- xs]`.
            "|" => {
                let starts_pattern = matches!(before.last(), None | Some(&"let" | &"where" | &";"));
                return Some(if starts_pattern { Binding } else { Use });
            }
            "=" | "->" if guard && before.last() != Some(&"let") => return Some(Use),
            "=" | "->" | "<-" => return Some(Binding),
            _ => {}
        }
    }
    None
}

/// Whether the function's body is more than the stub's `return ()`.
fn body_has_code(f: &HsFn) -> bool {
    f.equations > 1
        || !matches!(
            f.body.as_str(),
            "" | "return ()" | "pure ()" | "return $ ()"
        )
}

/// The Haskell function name of a form method: `Type` -> `type'` (a keyword gets a prime).
fn handler_ident(method: &str) -> String {
    let n = forms::camel(method);
    if KEYWORDS.contains(&n.as_str()) {
        format!("{n}'")
    } else {
        n
    }
}

/// The parameter types of a signature (`Form1 -> Button -> IO ()` -> `Form1`, `Button`), without the result.
fn param_types(sig: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let (mut depth, mut cur) = (0i32, String::new());
    let chars: Vec<char> = sig.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '-' if depth == 0 && chars.get(i + 1) == Some(&'>') => {
                parts.push(cur.trim().to_string());
                cur.clear();
                i += 2;
                continue;
            }
            _ => {}
        }
        cur.push(chars[i]);
        i += 1;
    }
    parts
}

fn last_name(t: &str) -> &str {
    t.trim().rsplit('.').next().unwrap_or("").trim()
}

/// `text` with `import_line` after its last import (or its module header) unless it has it already.
fn ensure_import(text: &str, import_line: &str) -> String {
    if text.lines().any(|l| l.trim() == import_line) {
        return text.to_string();
    }
    let eol = forms::eol_of(text);
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let at = lines
        .iter()
        .rposition(|l| l.starts_with("import "))
        .map(|i| i + 1)
        .or_else(|| {
            lines
                .iter()
                .position(|l| l.starts_with("module "))
                .map(|i| i + 1)
        })
        .unwrap_or(0);
    // A header may take several lines (`module Unit1 where` ends it).
    let at = if lines.iter().any(|l| l.starts_with("import ")) {
        at
    } else {
        lines
            .iter()
            .position(|l| l.contains(" where"))
            .map(|i| i + 1)
            .unwrap_or(at)
    };
    if !lines.iter().any(|l| l.starts_with("import ")) {
        lines.insert(at, String::new());
        lines.insert(at + 1, import_line.to_string());
    } else {
        lines.insert(at, import_line.to_string());
    }
    forms::join_lines(&lines, eol, text)
}

fn unit_text(stem: &str, form: &str, rfm_name: &str) -> String {
    format!(
        "-- | Event handlers of {form} ({rfm_name}).\n\
         --\n\
         -- Final Forge adds a function here when you double-click an event; the rest of the file is yours.\n\
         -- The form's components are in {stem}Form.hs, which Final Forge keeps in step with the designer:\n\
         -- @button1 form@ is the button.  A handler takes the form, then the sender (a class such as 'Button',\n\
         -- or 'Component') and the event's arguments ('KeyArgs'..., or 'Event') when it wants them.\n\
         --\n\
         -- The designer already names components in lower case (@button1@, @label1@, @statusBar1@), because Haskell\n\
         -- values start with a lowercase letter.  An older form whose names start upper case still works: Button1 is\n\
         -- @button1 form@ here (only the first letter changes).\n\
         --\n\
         -- Properties are set with the class's module: @Class.setProperty component value@.  For example, a click\n\
         -- handler that changes the caption of button1 (add @import qualified Ccl.Button as Button@ below):\n\
         --\n\
         -- > button1Click :: Form1 -> Button -> IO ()\n\
         -- > button1Click form _sender = do\n\
         -- >   Button.setCaption (button1 form) \"111\"\n\
         module {stem} where\n\
         \n\
         import {stem}Form\n"
    )
}

// ---- the generated modules -------------------------------------------------------

struct Comp {
    name: String,
    field: String,
    /// The typed class, when the bindings have one.
    class: Option<String>,
}

fn components(info: &forms::RfmInfo) -> Vec<Comp> {
    let mut out: Vec<Comp> = Vec::new();
    for c in &info.components {
        if out.iter().any(|o| o.name.eq_ignore_ascii_case(&c.name)) {
            continue;
        }
        let mut field = var_name(&c.name);
        if field == "thisForm" || out.iter().any(|o| o.field == field) {
            field.push('_');
        }
        out.push(Comp {
            name: c.name.clone(),
            field,
            class: forms::typed_class(&c.class),
        });
    }
    out
}

fn form_module_text(unit: &Path, ty: &str, info: &forms::RfmInfo, rfm_text: &str) -> String {
    let stem = unit
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let rfm_name = forms::form_file_of(unit)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let comps = components(info);
    let root_class = forms::bound_name(&info.root_class)
        .unwrap_or("Form")
        .to_string();
    let mut classes: Vec<String> = vec![root_class.clone()];
    for c in info.classes() {
        if let Some(t) = forms::typed_class(&c)
            && !classes.contains(&t)
        {
            classes.push(t);
        }
    }
    let exports: Vec<String> = std::iter::once(format!("{ty} (..)"))
        .chain([
            "registerClasses".to_string(),
            "fromForm".to_string(),
            "formText".to_string(),
        ])
        .chain(classes.iter().cloned())
        .collect();
    let mut s = format!(
        "-- Generated by Final Forge from the designer ({rfm_name}): do not edit, it is rewritten when the form changes.\n-- The form's handlers are in {stem}.hs.\nmodule {stem}Form\n  ( {}\n  ) where\n\nimport Ccl (App, IsComponent (..), Component, find)\n",
        exports.join("\n  , ")
    );
    for c in &classes {
        s += &format!("import Ccl.{c} ({c})\nimport qualified Ccl.{c}\n");
    }
    s += &format!(
        "\n-- | The form {} and its components, typed.\ndata {ty} = {ty}\n  {{ thisForm :: {root_class}\n",
        info.root
    );
    for c in &comps {
        s += &format!(
            "  , {} :: {}\n",
            c.field,
            c.class.as_deref().unwrap_or("Component")
        );
    }
    s += "  }\n\n-- | Registers the classes the form uses (only they are linked into the program).\nregisterClasses :: App -> IO ()\nregisterClasses app = do\n";
    for c in &classes {
        s += &format!("  Ccl.{c}.register app\n");
    }
    s += &format!(
        "\n-- | The record of a loaded form (its root component).\nfromForm :: Component -> IO {ty}\nfromForm root = do\n"
    );
    for (i, c) in comps.iter().enumerate() {
        s += &format!("  c{i} <- find root {:?}\n", c.name);
    }
    s += &format!("  pure {ty}\n    {{ thisForm = fromComponent root\n");
    for (i, c) in comps.iter().enumerate() {
        s += &format!(
            "    , {} = {}\n",
            c.field,
            if c.class.is_some() {
                format!("fromComponent c{i}")
            } else {
                format!("c{i}")
            }
        );
    }
    s += &format!(
        "    }}\n\n-- | The text of {rfm_name}.\nformText :: String\nformText = {}\n",
        literal(rfm_text)
    );
    s
}

fn wire_module_text(unit: &Path, ty: &str, info: &forms::RfmInfo, unit_fns: &[String]) -> String {
    let stem = unit
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut s = format!(
        "-- Generated by Final Forge from the designer: do not edit.\n-- Wires the methods the form names to the functions of {stem}.hs of the same name.\nmodule {stem}Wire\n  ( create\n  , registerClasses\n  , {ty} (..)\n  ) where\n\nimport Ccl (App, eventSender, formOf, loadForm, registerMethod, runHandler)\nimport {stem}Form\nimport qualified {stem} as U\n\n-- | Registers the methods the form names, loads the form (hidden; the first form created is the main form that\n-- 'Ccl.run' shows) and returns its record.\ncreate :: App -> IO {ty}\ncreate app = do\n"
    );
    for m in &info.methods {
        let f = handler_ident(&m.name);
        let matches_unit = |u: &String| {
            *u == f
                || ccl::event::same_method(u, &m.name)
                || ccl::event::same_method(u.trim_end_matches('\''), &m.name)
        };
        if unit_fns.iter().any(matches_unit) {
            let f = unit_fns
                .iter()
                .find(|u| matches_unit(u))
                .cloned()
                .unwrap_or(f);
            s += &format!(
                "  registerMethod app {:?} $ \\ev -> do\n    f <- formOf (eventSender ev) >>= fromForm\n    runHandler f U.{f} ev\n",
                m.name
            );
        }
    }
    s += "  loadForm app formText >>= fromForm\n";
    s
}

impl HaskellUnits {
    fn write_modules(&self, unit: &Path, form: &str) -> std::io::Result<bool> {
        let (rfm_text, info) = forms::unit_form(unit, form)?;
        let ty = form_type_for(&info.root);
        let stem = unit
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let (text, mut changed) = forms::unit_or_new(unit, || {
            let rfm_name = forms::form_file_of(unit)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();
            unit_text(&stem, &info.root, &rfm_name)
        })?;
        let fns: Vec<String> = functions(&text).into_iter().map(|f| f.name).collect();
        changed |= forms::write_if_changed(
            &form_module_path(unit),
            &form_module_text(unit, &ty, &info, &rfm_text),
        )?;
        changed |= forms::write_if_changed(
            &wire_module_path(unit),
            &wire_module_text(unit, &ty, &info, &fns),
        )?;
        Ok(changed)
    }

    fn main_syntax() -> MainSyntax {
        MainSyntax {
            comment: "--",
            module_line: |m| format!("import qualified {c}Wire as {c}", c = cap(m)),
            parse_module: |l| {
                l.strip_prefix("import qualified ")
                    .and_then(|r| r.split_once(" as "))
                    .map(|(_, a)| a.trim().to_string())
                    .map(|a| {
                        a.chars()
                            .next()
                            .map(|f| f.to_ascii_lowercase().to_string() + &a[f.len_utf8()..])
                            .unwrap_or_default()
                    })
            },
            register_lines: |m, _, _| vec![format!("{}.registerClasses app", cap(m))],
            create_line: |m, _| format!("_ <- {}.create app", cap(m)),
        }
    }

    fn main_text(units: &[MainUnit]) -> String {
        let (modules, body) = Self::main_syntax().lists(units, "  ");
        format!(
            "-- | The program and its forms (the project file, Delphi's .dpr), made by Final Forge.  It keeps the\n\
             -- lists between its @rust-studio:@ lines; the rest is yours.\n\
             module Main (main) where\n\n\
             import Ccl (run, withApp)\n\
             {modules}\n\
             -- | Only the classes the forms use are registered, and so linked in.  'withApp' makes the app on the\n\
             -- main thread (the one that runs the message loop) and frees it at the end.\n\
             main :: IO ()\n\
             main = withApp $ \\app -> do\n\
             {body}\
             \x20 run app\n"
        )
    }

    fn main_unit(&self, rfm: &Path, form: &str) -> std::io::Result<MainUnit> {
        Ok(MainUnit {
            module: crate::designer::codegen::unit_module(rfm),
            form: form_type_for(form),
            auto_create: forms::Listing::of(rfm)?.auto_create,
        })
    }

    /// The cabal file of the project in `dir` (the one named after the folder, else the only one).
    fn cabal_file(dir: &Path) -> Option<PathBuf> {
        let named = dir.join(format!("{}.cabal", super::haskell::package_name_for(dir)));
        if named.is_file() {
            Some(named)
        } else {
            super::haskell::cabal_files(dir).into_iter().next()
        }
    }

    /// Brings the `other-modules` between the cabal file's `rust-studio:` lines up to date with the units of `Main.hs`.
    pub fn sync_cabal_modules(dir: &Path) -> std::io::Result<bool> {
        let Some(cabal) = Self::cabal_file(dir) else {
            return Ok(false);
        };
        let main = forms::read_if_exists(&dir.join("src").join("Main.hs"))?.unwrap_or_default();
        let units = Self::main_syntax().modules(&main);
        let text = std::fs::read_to_string(&cabal)?;
        let lines: Vec<&str> = text.lines().collect();
        let (Some(a), Some(b)) = (
            lines
                .iter()
                .position(|l| l.trim().starts_with("-- rust-studio: modules")),
            lines
                .iter()
                .position(|l| l.trim().starts_with("-- rust-studio: end of modules")),
        ) else {
            return Ok(false);
        };
        let indent: String = lines[a].chars().take_while(|c| c.is_whitespace()).collect();
        let mut new: Vec<String> = lines[..=a].iter().map(|l| l.to_string()).collect();
        if !units.is_empty() {
            new.push(format!("{indent}other-modules:"));
            for u in &units {
                for suffix in ["", "Form", "Wire"] {
                    new.push(format!("{indent}    {}{suffix}", cap(u)));
                }
            }
        }
        new.extend(lines[b..].iter().map(|l| l.to_string()));
        let new = forms::join_lines(&new, forms::eol_of(&text), &text);
        if new == text {
            return Ok(false);
        }
        forms::save_unit(&cabal, &new).map(|()| true)
    }

    /// `cabal.project`: the project's packages and the `ccl-ffi` package of the CCL runtime.
    pub fn write_cabal_project(dir: &Path, runtime: &Runtime) -> std::io::Result<bool> {
        super::haskell_cache::write_project(dir, runtime)
    }

    fn cabal_text(name: &str) -> String {
        format!(
            "cabal-version:      2.4\nname:               {name}\nversion:            0.1.0.0\nbuild-type:         Simple\n\n-- The program: src/Main.hs lists the forms (Unit1.hs holds the handlers of Form1).  ccl-ffi is CCL's package, found\n-- through cabal.project.  -threaded: background work can run in Haskell threads (see Ccl.post).\nexecutable {name}\n    default-language: Haskell2010\n    main-is:          Main.hs\n    hs-source-dirs:   src\n    -- rust-studio: modules (the units; kept in step with Main.hs)\n    -- rust-studio: end of modules\n    build-depends:    base >=4.14 && <5, ccl-ffi\n    ghc-options:      -Wall -threaded -rtsopts\n    -- Windows: a window program, not a console one (no console window beside the form).\n    if os(windows)\n        ghc-options:  -optl-mwindows\n"
        )
    }

    fn write_project_files(&self, dir: &Path, written: &mut Vec<PathBuf>) -> std::io::Result<()> {
        let name = super::haskell::package_name_for(dir);
        let runtime = Runtime::for_project(dir);
        let _ = runtime.seed();
        let cabal = dir.join(format!("{name}.cabal"));
        if Self::cabal_file(dir).is_none() {
            std::fs::write(&cabal, Self::cabal_text(&name))?;
            written.push(cabal);
        }
        if Self::write_cabal_project(dir, &runtime)? {
            written.push(dir.join("cabal.project"));
        }
        Ok(())
    }
}

impl FormUnits for HaskellUnits {
    fn lowercase_names(&self) -> bool {
        true
    }
    fn unit_path(&self, rfm: &Path) -> PathBuf {
        rfm.with_file_name(format!("{}.hs", unit_module(rfm)))
    }
    fn handler_name(&self, method: &str) -> String {
        handler_ident(method)
    }
    fn new_unit(&self, form: &str, rfm: &str) -> String {
        let rfm = Path::new(rfm);
        unit_text(
            &unit_module(rfm),
            form,
            &rfm.file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default(),
        )
    }
    fn sync_components(
        &self,
        unit: &Path,
        form: &str,
        _fields: &[(String, String)],
    ) -> std::io::Result<bool> {
        self.write_modules(unit, form)
    }
    fn add_handler(
        &self,
        unit: &Path,
        form: &str,
        method: &str,
        event: &str,
        args: &str,
        sender: &str,
    ) -> std::io::Result<usize> {
        if !unit.exists() {
            self.write_modules(unit, form)?;
        }
        let text = std::fs::read_to_string(unit)?;
        if let Some(f) = handler_fn(&text, method) {
            return Ok(f.line + 2);
        }
        let name = handler_ident(method);
        let (_, info) = forms::unit_form(unit, form)?;
        let ty = form_type_for(&info.root);
        let mut text = text;
        let sender_ty = match forms::typed_class_of_type(sender) {
            Some(c) => {
                // The form module exports the classes the form uses.
                if !info.classes().iter().any(|k| k.eq_ignore_ascii_case(&c)) {
                    text = ensure_import(&text, &format!("import Ccl.{c} ({c})"));
                }
                c
            }
            None => {
                text = ensure_import(&text, "import Ccl (Component)");
                "Component".to_string()
            }
        };
        let args_ty = forms::args_name(args).map(|a| {
            if a == "EventArgs" {
                "Event".to_string()
            } else {
                a
            }
        });
        let mut sig = format!("{ty} -> {sender_ty}");
        let mut pats = "_form _sender".to_string();
        if let Some(a) = &args_ty {
            if a == "Event" {
                text = ensure_import(&text, "import Ccl (Event)");
            } else {
                text = ensure_import(&text, &format!("import Ccl.Args ({a})"));
            }
            sig.push_str(&format!(" -> {a}"));
            pats.push_str(" _args");
        }
        let note = if name == method {
            String::new()
        } else {
            format!(" (@{method}@ in the form)")
        };
        let eol = forms::eol_of(&text);
        let mut out = text.trim_end().to_string();
        out.push_str(eol);
        out.push_str(eol);
        out.push_str(&format!("-- | Handles @{event}@{note}.{eol}{name} :: {sig} -> IO (){eol}{name} {pats} ={eol}  return (){eol}"));
        forms::save_unit(unit, &out)?;
        self.write_modules(unit, form)?;
        Ok(handler_fn(&out, method).map_or(1, |f| f.line + 2))
    }
    fn rename_handler(&self, unit: &Path, old: &str, new: &str) -> std::io::Result<bool> {
        let Some(text) = forms::read_if_exists(unit)? else {
            return Ok(false);
        };
        let Some(f) = handler_fn(&text, old) else {
            return Ok(false);
        };
        if handler_fn(&text, new).is_some() {
            return Ok(false);
        }
        let (_, info) = forms::unit_form(unit, "")?;
        let out = forms::respell(
            &text,
            handler_words(&text, &f.name, &unit_module(unit)),
            &handler_ident(new),
        );
        let lines: Vec<String> = out
            .lines()
            .map(|l| {
                if l.trim_start().starts_with("--") {
                    l.replace(&format!(" (@{old}@ in the form)"), "")
                } else {
                    l.to_string()
                }
            })
            .collect();
        forms::save_unit(
            unit,
            &forms::join_lines(&lines, forms::eol_of(&text), &text),
        )?;
        self.write_modules(unit, &info.root)?;
        Ok(true)
    }
    fn handler_has_code(&self, unit: &Path, method: &str) -> bool {
        std::fs::read_to_string(unit)
            .ok()
            .and_then(|t| handler_fn(&t, method))
            .is_some_and(|f| body_has_code(&f))
    }
    fn remove_handler(&self, unit: &Path, method: &str) -> std::io::Result<bool> {
        let Some(text) = forms::read_if_exists(unit)? else {
            return Ok(false);
        };
        let Some(f) = handler_fn(&text, method) else {
            return Ok(false);
        };
        if body_has_code(&f) {
            return Ok(false);
        }
        let lines: Vec<&str> = text.lines().collect();
        let (mut start, mut end) = (f.start, f.end);
        if start > 0 && lines[start - 1].trim().is_empty() {
            start -= 1;
        } else if lines.get(end).is_some_and(|l| l.trim().is_empty()) {
            end += 1;
        }
        let out: Vec<String> = lines
            .iter()
            .enumerate()
            .filter(|(i, _)| *i < start || *i >= end)
            .map(|(_, l)| l.to_string())
            .collect();
        let (_, info) = forms::unit_form(unit, "")?;
        forms::save_unit(unit, &forms::join_lines(&out, forms::eol_of(&text), &text))?;
        self.write_modules(unit, &info.root)?;
        Ok(true)
    }
    fn handlers(&self, text: &str) -> Vec<UnitHandler> {
        functions(text)
            .into_iter()
            .filter_map(|f| {
                let params = param_types(f.sig.as_deref()?);
                if params.is_empty() || !f.sig.as_deref()?.trim_end().ends_with("IO ()") {
                    return None;
                }
                let mut sender = "dyn Component".to_string();
                let mut args = "()".to_string();
                if let Some(s) = params.get(1) {
                    let n = last_name(s);
                    if n != "Component" {
                        sender = n.to_string();
                    }
                }
                if let Some(a) = params.get(2) {
                    let n = last_name(a);
                    args = if n == "Event" {
                        "EventArgs".into()
                    } else {
                        forms::ccl_args_of(n)
                    };
                }
                Some(UnitHandler {
                    method: f.name,
                    sender,
                    args,
                })
            })
            .collect()
    }
    fn handler_line(&self, text: &str, method: &str) -> Option<usize> {
        handler_fn(text, method).map(|f| f.line)
    }
    fn create_project(&self, dir: &Path, form: &str) -> std::io::Result<PathBuf> {
        let src = dir.join("src");
        std::fs::create_dir_all(&src)?;
        let mut written = Vec::new();
        self.write_project_files(dir, &mut written)?;
        let rfm = src.join("unit1.rfm");
        let main = src.join("Main.hs");
        if !main.exists() {
            std::fs::write(
                &main,
                Self::main_text(&[MainUnit {
                    module: "unit1".into(),
                    form: form_type_for(form),
                    auto_create: true,
                }]),
            )?;
        }
        let unit = self.unit_path(&rfm);
        if !unit.exists() {
            std::fs::write(&unit, self.new_unit(form, &rfm.to_string_lossy()))?;
        }
        Self::sync_cabal_modules(dir)?;
        Ok(rfm)
    }
    fn ensure_project_files(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
    ) -> std::io::Result<Vec<PathBuf>> {
        let mut written = Vec::new();
        self.write_project_files(dir, &mut written)?;
        let unit = self.unit_path(rfm);
        if !unit.exists() || !form_module_path(&unit).exists() || !wire_module_path(&unit).exists()
        {
            self.write_modules(&unit, form)?;
            written.push(unit.clone());
        }
        let main = dir.join("src").join("Main.hs");
        let in_src = rfm
            .parent()
            .is_some_and(|p| super::same_file(p, &dir.join("src")));
        let entry = self.main_unit(rfm, form)?;
        if !main.exists() && in_src {
            std::fs::write(&main, Self::main_text(&[entry]))?;
            written.push(main);
        } else if in_src && let Ok(old) = std::fs::read_to_string(&main) {
            let first = forms::Listing::of(rfm)?.data_module;
            if let Some(new) = Self::main_syntax().add_unit(&old, &entry, first) {
                forms::save_unit(&main, &new)?;
                written.push(main);
            }
        }
        if Self::sync_cabal_modules(dir)? {
            written.extend(Self::cabal_file(dir));
        }
        Ok(written)
    }
    fn main_file(&self, dir: &Path) -> Option<PathBuf> {
        Some(dir.join("src").join("Main.hs"))
    }
    fn project_units(&self, main_text: &str) -> Vec<String> {
        Self::main_syntax().modules(main_text)
    }
    fn add_project_unit(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
        first: bool,
    ) -> std::io::Result<bool> {
        let main = dir.join("src").join("Main.hs");
        let Ok(old) = std::fs::read_to_string(&main) else {
            return Ok(false);
        };
        let changed = match Self::main_syntax().add_unit(&old, &self.main_unit(rfm, form)?, first) {
            Some(new) => forms::save_unit(&main, &new).map(|_| true)?,
            None => false,
        };
        Self::sync_cabal_modules(dir)?;
        Ok(changed)
    }
    fn remove_project_unit(&self, main_text: &str, module: &str) -> Option<String> {
        Self::main_syntax().remove_unit(main_text, module)
    }
    fn generated_files(&self, unit: &Path) -> Vec<PathBuf> {
        vec![form_module_path(unit), wire_module_path(unit)]
    }
}

/// Whether the project in `dir` is a form project (its `cabal.project` names the CCL runtime).
pub fn is_ccl_project(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("cabal.project")).is_ok_and(|text| {
        text.contains("CCL runtime") || text.contains(super::haskell_cache::BEGIN)
    })
}

/// The form templates: `haskell_application` (the empty form) and `haskell_button_demo`.  Returns the form's path.
pub fn create_form_template(key: &str, dir: &Path) -> std::io::Result<PathBuf> {
    let run = "F9 builds and runs it with cabal. CCL links statically on Unix and uses a DLL on Windows. The native runtime and Cabal ccl-ffi dependency are shared across projects with compatible build settings.";
    let ignore =
        "dist-newstyle/\nbin/\n.forge/ccl-repo/\ncabal.project\ncabal.project.local\n*.o\n*.hi\n";
    if key == "haskell_skia_gallery" {
        let rfm = super::common::skia_gallery(&HaskellUnits, dir, fill_gallery)?;
        super::common::form_notes_named(
            dir,
            "Haskell",
            false,
            "src/Unit1.hs",
            "F9 builds it with cabal and runs it in a Skia window (the CCL runtime is built once with Skia); see docs/src/ccl/guides/skia-languages.markdown.",
            ignore,
            true,
        )?;
        std::fs::write(dir.join("ccl-widgetset"), "skia\n")?;
        ask_for_skia(&dir.join("src").join("Main.hs"))?;
        return Ok(rfm);
    }
    if key == "haskell_button_demo" {
        let rfm = super::common::button_demo(&HaskellUnits, dir, fill_haskell)?;
        add_on_create(&rfm, true)?;
        super::common::form_notes_named(dir, "Haskell", true, "src/Unit1.hs", run, ignore, true)?;
        return Ok(rfm);
    }
    let rfm = HaskellUnits.create_project(dir, "Form1")?;
    if !rfm.exists() {
        std::fs::write(&rfm, super::NEW_FORM_RFM)?;
    }
    let unit = HaskellUnits.unit_path(&rfm);
    HaskellUnits.sync_components(&unit, "Form1", &[])?;
    HaskellUnits.ensure_project_files(dir, &rfm, "Form1")?;
    add_on_create(&rfm, false)?;
    super::common::form_notes_named(dir, "Haskell", false, "src/Unit1.hs", run, ignore, true)?;
    Ok(rfm)
}

/// Binds the form's `OnCreate` to `Form1Create` in `rfm` and writes the handler, which shows how a property is set in Haskell:
/// the demo sets the label's caption, the empty application the form's own.
pub fn add_on_create(rfm: &Path, demo: bool) -> std::io::Result<()> {
    let text = std::fs::read_to_string(rfm)?;
    if !text.contains("OnCreate =") {
        std::fs::write(
            rfm,
            text.replacen(
                "  Caption = 'Form1'\n",
                "  Caption = 'Form1'\n  OnCreate = Form1Create\n",
                1,
            ),
        )?;
    }
    let unit = HaskellUnits.unit_path(rfm);
    HaskellUnits.add_handler(&unit, "Form1", "Form1Create", "OnCreate", "()", "Form")?;
    let (setter, import) = if demo {
        (
            "Label.setCaption (label1 form) \"Set by OnCreate\"",
            "import qualified Ccl.Label as Label",
        )
    } else {
        (
            "Form.setCaption (thisForm form) \"Form1 - set by OnCreate\"",
            "import qualified Ccl.Form as Form",
        )
    };
    let code = std::fs::read_to_string(&unit)?;
    let code = code.replacen(
        "form1Create _form _sender =\n  return ()\n",
        &format!("form1Create form _sender = do\n  -- Runs when the form is created.  Properties are set through the class module:\n  -- Class.setProperty component value (here {}).\n  {setter}\n", if demo { "Label.setCaption on the label" } else { "Form.setCaption on the form" }),
        1,
    );
    std::fs::write(&unit, ensure_import(&code, import))
}

/// The Button and Event Demo's handler: a click counter in a top-level `IORef`.
pub fn fill_haskell(text: &str) -> String {
    let t = text.replacen(
        "button1Click _form _sender =\n  return ()\n",
        "button1Click form _sender = do\n  n <- atomicModifyIORef' clicks (\\k -> (k + 1, k + 1))\n  Label.setCaption (label1 form) (\"Clicked \" ++ show n ++ \" time\" ++ (if n == 1 then \"\" else \"s\"))\n",
        1,
    );
    let t = ensure_import(
        &t,
        "import Data.IORef (IORef, atomicModifyIORef', newIORef)",
    );
    let t = ensure_import(&t, "import qualified Ccl.Label as Label");
    let t = ensure_import(&t, "import System.IO.Unsafe (unsafePerformIO)");
    // The counter goes before the handler's doc comment.
    // The signature at the start of a line: the header comment shows an example with the same text.
    let Some(at) = t.find("\nbutton1Click ::").map(|i| i + 1) else {
        return t;
    };
    let mut start = t[..at].trim_end_matches('\n').len();
    while let Some(nl) = t[..start].rfind('\n') {
        if t[nl + 1..start].trim_start().starts_with("--") {
            start = nl;
        } else {
            break;
        }
    }
    let start = if t[..start].ends_with('\n') || start == 0 {
        start
    } else {
        start + 1
    };
    format!(
        "{}\n-- | How many times button1 was clicked.  A handler is a plain function, so state lives in a top-level 'IORef'\n-- (the usual @NOINLINE@ idiom) or in the form's controls.\nclicks :: IORef Int\nclicks = unsafePerformIO (newIORef 0)\n{{-# NOINLINE clicks #-}}\n{}",
        &t[..start],
        &t[start..]
    )
}

/// The gallery's handlers: the click count in the app bar's title, the Material look from the switch, the page name from
/// the navigation bar (see `common::GALLERY_HANDLERS`).
pub fn fill_gallery(text: &str) -> String {
    let t = text.replacen(
        "filledButtonClick _form _sender =\n  return ()\n",
        "filledButtonClick form _sender = do\n  n <- atomicModifyIORef' clicks (\\k -> (k + 1, k + 1))\n  AppBar.setCaption (appBar form) (\"Filled clicked \" ++ show n ++ \"x\")\n",
        1,
    );
    let t = t.replacen(
        "darkSwitchChange _form _sender =\n  return ()\n",
        "darkSwitchChange form _sender = do\n  -- The Material look, dark or light (a runtime built for Skia).\n  on <- Switch.on (darkSwitch form)\n  R.setMaterialDark (R.App (R.compApp (R.toComponent (darkSwitch form)))) on\n",
        1,
    );
    let pages = super::common::GALLERY_PAGES
        .map(|p| format!("\"{p}\""))
        .join(", ");
    let t = t.replacen(
        "navSelect _form _sender _args =\n  return ()\n",
        &format!("navSelect form _sender args = do\n  i <- indexValue args\n  AppBar.setCaption (appBar form) ([{pages}] !! i)\n"),
        1,
    );
    let t = t.replacen(
        "import Ccl.Args (IndexArgs)",
        "import Ccl.Args (IndexArgs, indexValue)",
        1,
    );
    let t = ensure_import(
        &t,
        "import Data.IORef (IORef, atomicModifyIORef', newIORef)",
    );
    let t = ensure_import(&t, "import qualified Ccl as R");
    let t = ensure_import(&t, "import qualified Ccl.MdAppBar as AppBar");
    let t = ensure_import(&t, "import qualified Ccl.MdSwitch as Switch");
    let t = ensure_import(&t, "import System.IO.Unsafe (unsafePerformIO)");
    format!(
        "{}\n-- | How many times the filled button was clicked: a handler is a plain function, so state lives in a top-level 'IORef'\n-- (the usual @NOINLINE@ idiom).\nclicks :: IORef Int\nclicks = unsafePerformIO (newIORef 0)\n{{-# NOINLINE clicks #-}}\n",
        t.trim_end()
    )
}

/// `Main.hs` makes its app with the Skia widgetset (`newAppWith "skia"`), the way the Android library has no other.
fn ask_for_skia(main: &Path) -> std::io::Result<()> {
    let text = std::fs::read_to_string(main)?;
    let text = text
        .replacen(
            "import Ccl (run, withApp)",
            "import Control.Exception (bracket)\nimport Ccl (freeApp, newAppWith, run)",
            1,
        )
        .replacen(
            "main = withApp $ \\app -> do",
            "main = bracket (newAppWith \"skia\") freeApp $ \\app -> do",
            1,
        );
    std::fs::write(main, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_are_found_with_their_bodies() {
        crate::register();
        let text = "module Unit1 where\n\nimport Unit1Form\n\n-- | Handles @OnClick@.\nbutton1Click :: Form1 -> Button -> IO ()\nbutton1Click _form _sender =\n  return ()\n\nhelper :: Int\nhelper = 3\n";
        let fns = functions(text);
        assert_eq!(
            fns.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["button1Click", "helper"]
        );
        assert_eq!((fns[0].start, fns[0].line, fns[0].end), (4, 6, 8));
        assert!(!body_has_code(&fns[0]) && body_has_code(&fns[1]));
        let units = HaskellUnits;
        let hs = units.handlers(text);
        assert_eq!(
            hs[0],
            UnitHandler {
                method: "button1Click".into(),
                sender: "Button".into(),
                args: "()".into()
            }
        );
        assert_eq!(units.handler_line(text, "Button1Click"), Some(6));
    }

    #[test]
    fn a_handler_with_several_equations_is_never_removed() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("ff-lang04-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let unit = dir.join("Unit1.hs");
        let text = "module Unit1 where\n\nedit1KeyPress :: Form1 -> Edit -> KeyPressArgs -> IO ()\nedit1KeyPress _ _ (KeyPressArgs '\\r') = return ()\nedit1KeyPress form _ args = do\n  print 1\n";
        std::fs::write(&unit, text).unwrap();
        assert!(HaskellUnits.handler_has_code(&unit, "Edit1KeyPress"));
        assert!(!HaskellUnits.remove_handler(&unit, "Edit1KeyPress").unwrap());
        assert_eq!(std::fs::read_to_string(&unit).unwrap(), text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_guarded_handler_counts_as_code() {
        let text = "f :: Int -> IO ()\nf x\n  | x > 0 = return ()\n";
        assert!(body_has_code(&functions(text)[0]));
    }

    #[test]
    fn a_handler_named_like_a_keyword_gets_a_prime() {
        crate::register();
        assert_eq!(HaskellUnits.handler_name("Type"), "type'");
        assert_eq!(HaskellUnits.handler_name("Button1Click"), "button1Click");
        let text = "type' :: Form1 -> Button -> IO ()\ntype' _form _sender =\n  return ()\n";
        assert!(handler_fn(text, "Type").is_some());
    }

    #[test]
    fn strings_are_literals() {
        crate::register();
        assert_eq!(literal("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(literal("é1"), "\"\\233\\&1\"");
    }
}
