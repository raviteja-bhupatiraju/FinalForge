//! `.rfm` text streaming (the format of Lazarus `.lfm` and Delphi `.dfm`): reading and writing component trees.
//!
//! The format is Lazarus' text form format:
//!
//! ```text
//! object Form1: Form
//!   Caption = 'Hello'
//!   ClientWidth = 300
//!   Font.Style = [fsBold]
//!   object Button1: Button
//!     Left = 8
//!     OnClick = Button1Click
//!   end
//! end
//! ```
//!
//! Delphi streams by walking RTTI and comparing against `default` values;
//! CCL walks [`crate::reflect::Reflect`] property lists and compares against a freshly
//! constructed instance of the same class, so only non-default properties
//! are written.  Event handlers are resolved through the application's
//! [`crate::event::MethodTable`]; component references (`Action = Action1`)
//! are fixed up after the whole tree has been created, just like
//! `TReader.FixupReferences`.

use std::fmt::Write as _;

use crate::app::App;
use crate::component::{Component, ComponentId, ComponentStateFlag, RejectedProp};
use crate::controls::Dirty;
use crate::reflect::{PropKind, Reflect, Value};

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum RfmError {
    Syntax { line: usize, message: String },
    UnknownClass { line: usize, class: String },
}

impl std::fmt::Display for RfmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RfmError::Syntax { line, message } => write!(f, "line {line}: {message}"),
            RfmError::UnknownClass { line, class } => {
                write!(f, "line {line}: class '{class}' is not registered")?;
                // A database class whose Cargo feature is off says which
                // feature brings it.
                #[cfg(feature = "db")]
                if let Some(feature) = crate::db::feature_of(class) {
                    write!(
                        f,
                        " (it needs the `{feature}` feature of ccl: add it to the program's Cargo.toml)"
                    )?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for RfmError {}

/// Non-fatal problems encountered while loading (unknown properties, unbound
/// methods, unresolved references).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoadReport {
    pub root: Option<ComponentId>,
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------
// Tokenizer / parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Int(i64),
    Float(f64),
    Str(String),
    Sym(char),
    /// `{ 0A1B... }` binary data (`Picture.Data`, `Glyph.Data`).
    Binary(Vec<u8>),
    Eof,
}

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: usize,
    /// Line on which the most recently lexed token started.
    tok_line: usize,
}

impl<'a> Lexer<'a> {
    fn new(s: &'a str) -> Self {
        // CCLCORE-15: a UTF-8 byte order mark is not part of the text.
        let s = s.strip_prefix('\u{feff}').unwrap_or(s);
        Lexer {
            src: s.as_bytes(),
            pos: 0,
            line: 1,
            tok_line: 1,
        }
    }
    fn err<T>(&self, m: impl Into<String>) -> Result<T, RfmError> {
        Err(RfmError::Syntax {
            line: self.line,
            message: m.into(),
        })
    }
    fn peek_byte(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }
    fn skip_ws(&mut self) {
        while let Some(b) = self.peek_byte() {
            if b == b'\n' {
                self.line += 1;
                self.pos += 1;
            } else if b.is_ascii_whitespace() {
                self.pos += 1;
            } else if b == b'/' && self.src.get(self.pos + 1) == Some(&b'/') {
                while let Some(b) = self.peek_byte() {
                    if b == b'\n' {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }
    fn next(&mut self) -> Result<Tok, RfmError> {
        self.skip_ws();
        self.tok_line = self.line;
        let Some(b) = self.peek_byte() else {
            return Ok(Tok::Eof);
        };
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = self.pos;
            while let Some(b) = self.peek_byte() {
                if b.is_ascii_alphanumeric() || b == b'_' || b == b'.' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            return Ok(Tok::Ident(
                String::from_utf8_lossy(&self.src[start..self.pos]).into_owned(),
            ));
        }
        if b.is_ascii_digit()
            || ((b == b'-' || b == b'+')
                && self
                    .src
                    .get(self.pos + 1)
                    .is_some_and(|c| c.is_ascii_digit()))
        {
            let start = self.pos;
            self.pos += 1;
            let mut is_float = false;
            while let Some(b) = self.peek_byte() {
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else if (b == b'.'
                    && self
                        .src
                        .get(self.pos + 1)
                        .is_some_and(|c| c.is_ascii_digit()))
                    || b == b'e'
                    || b == b'E'
                {
                    is_float = true;
                    self.pos += 1;
                    if self.peek_byte() == Some(b'-') || self.peek_byte() == Some(b'+') {
                        self.pos += 1;
                    }
                } else {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
            return if is_float {
                text.parse::<f64>()
                    .map(Tok::Float)
                    .or_else(|_| self.err(format!("bad number '{text}'")))
            } else {
                text.parse::<i64>()
                    .map(Tok::Int)
                    .or_else(|_| self.err(format!("bad number '{text}'")))
            };
        }
        if b == b'$' {
            let start = self.pos;
            self.pos += 1;
            while let Some(b) = self.peek_byte() {
                if b.is_ascii_hexdigit() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
            return Ok(Tok::Ident(text));
        }
        if b == b'\'' || b == b'#' {
            return self.string();
        }
        if b == b'{' {
            return self.binary();
        }
        self.pos += 1;
        Ok(Tok::Sym(b as char))
    }
    /// Raw hex digits up to the closing `}`; whitespace and line breaks
    /// between them are ignored.
    fn binary(&mut self) -> Result<Tok, RfmError> {
        self.pos += 1;
        let mut digits: Vec<u8> = Vec::new();
        loop {
            match self.peek_byte() {
                None => return self.err("unterminated binary data"),
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                Some(b'\n') => {
                    self.line += 1;
                    self.pos += 1;
                }
                Some(b) if b.is_ascii_whitespace() => self.pos += 1,
                Some(b) if b.is_ascii_hexdigit() => {
                    digits.push(b);
                    self.pos += 1;
                }
                Some(b) => {
                    return self.err(format!("bad character '{}' in binary data", b as char));
                }
            }
        }
        if !digits.len().is_multiple_of(2) {
            return self.err("odd number of hex digits in binary data");
        }
        let hex = |d: u8| (d as char).to_digit(16).unwrap_or(0) as u8;
        Ok(Tok::Binary(
            digits
                .chunks(2)
                .map(|p| hex(p[0]) << 4 | hex(p[1]))
                .collect(),
        ))
    }
    fn string(&mut self) -> Result<Tok, RfmError> {
        let mut out = String::new();
        // `#nnn` codes are UTF-16 code units (Delphi writes a character
        // outside the BMP as a surrogate pair `#55357#56832`).
        let mut units: Vec<u16> = Vec::new();
        let flush = |out: &mut String, units: &mut Vec<u16>| {
            out.push_str(&String::from_utf16_lossy(units));
            units.clear();
        };
        loop {
            match self.peek_byte() {
                Some(b'\'') => {
                    flush(&mut out, &mut units);
                    let mut bytes: Vec<u8> = Vec::new();
                    self.pos += 1;
                    loop {
                        match self.peek_byte() {
                            None | Some(b'\n') => return self.err("unterminated string"),
                            Some(b'\'') => {
                                self.pos += 1;
                                if self.peek_byte() == Some(b'\'') {
                                    bytes.push(b'\'');
                                    self.pos += 1;
                                } else {
                                    break;
                                }
                            }
                            Some(b) => {
                                bytes.push(b);
                                self.pos += 1;
                            }
                        }
                    }
                    out.push_str(&String::from_utf8_lossy(&bytes));
                }
                Some(b'#') => {
                    self.pos += 1;
                    let radix = if self.peek_byte() == Some(b'$') {
                        self.pos += 1;
                        16
                    } else {
                        10
                    };
                    let ds = self.pos;
                    while let Some(b) = self.peek_byte() {
                        if (radix == 16 && b.is_ascii_hexdigit()) || b.is_ascii_digit() {
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    let text = String::from_utf8_lossy(&self.src[ds..self.pos]).into_owned();
                    let code = u32::from_str_radix(&text, radix)
                        .or_else(|_| self.err("bad character code"))?;
                    match u16::try_from(code) {
                        Ok(unit) => units.push(unit),
                        Err(_) => {
                            flush(&mut out, &mut units);
                            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        }
                    }
                }
                Some(b'+') => {
                    self.pos += 1;
                    self.skip_ws();
                    continue;
                }
                _ => break,
            }
            // Continuation: a piece that follows immediately (`'a'#13'b'`),
            // or one after a `+`.  Pieces separated by blanks are separate
            // strings (`('a' 'b')` is a list of two items).
            if matches!(self.peek_byte(), Some(b'\'' | b'#')) {
                continue;
            }
            let save = (self.pos, self.line);
            self.skip_ws();
            if self.peek_byte() != Some(b'+') {
                self.pos = save.0;
                self.line = save.1;
                break;
            }
        }
        flush(&mut out, &mut units);
        Ok(Tok::Str(out))
    }
}

/// A parsed property value.
#[derive(Clone, Debug, PartialEq)]
enum PValue {
    Int(i64),
    Float(f64),
    Str(String),
    Ident(String),
    Set(Vec<String>),
    List(Vec<String>),
    Items(Vec<Vec<(String, PValue)>>),
    Binary(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq)]
struct PObject {
    keyword: String,
    name: String,
    class: String,
    line: usize,
    props: Vec<(String, PValue)>,
    children: Vec<PObject>,
}

struct Parser<'a> {
    lex: Lexer<'a>,
    tok: Tok,
    /// Line of `tok`.
    line: usize,
    /// Objects and collections open around `tok` (bounded: a corrupt or
    /// hostile file must not overflow the stack).
    depth: usize,
}

/// The deepest nesting of objects and collection items a form may have.
const MAX_DEPTH: usize = 256;

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Result<Self, RfmError> {
        let mut lex = Lexer::new(src);
        let tok = lex.next()?;
        let line = lex.tok_line;
        Ok(Parser {
            lex,
            tok,
            line,
            depth: 0,
        })
    }
    fn bump(&mut self) -> Result<Tok, RfmError> {
        let t = std::mem::replace(&mut self.tok, Tok::Eof);
        self.tok = self.lex.next()?;
        self.line = self.lex.tok_line;
        Ok(t)
    }
    fn err<T>(&self, m: impl Into<String>) -> Result<T, RfmError> {
        Err(RfmError::Syntax {
            line: self.line,
            message: m.into(),
        })
    }
    fn expect_sym(&mut self, c: char) -> Result<(), RfmError> {
        if self.tok == Tok::Sym(c) {
            self.bump()?;
            Ok(())
        } else {
            self.err(format!("expected '{c}', found {:?}", self.tok))
        }
    }
    fn ident(&mut self) -> Result<String, RfmError> {
        match self.bump()? {
            Tok::Ident(s) => Ok(s),
            t => self.err(format!("expected identifier, found {t:?}")),
        }
    }
    fn is_kw(&self, kw: &str) -> bool {
        matches!(&self.tok, Tok::Ident(s) if s.eq_ignore_ascii_case(kw))
    }
    /// One level deeper, or an error past [`MAX_DEPTH`].
    fn nest(&mut self) -> Result<(), RfmError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.err("objects nested too deeply");
        }
        Ok(())
    }
    fn object(&mut self) -> Result<PObject, RfmError> {
        self.nest()?;
        let line = self.line;
        let keyword = self.ident()?.to_ascii_lowercase();
        if !matches!(keyword.as_str(), "object" | "inherited" | "inline") {
            return self.err(format!("expected 'object', found '{keyword}'"));
        }
        let first = self.ident()?;
        let (name, class) = if self.tok == Tok::Sym(':') {
            self.bump()?;
            (first, self.ident()?)
        } else {
            (String::new(), first)
        };
        if self.tok == Tok::Sym('[') {
            self.bump()?;
            while self.tok != Tok::Sym(']') && self.tok != Tok::Eof {
                self.bump()?;
            }
            self.expect_sym(']')?;
        }
        let mut obj = PObject {
            keyword,
            name,
            class,
            line,
            props: Vec::new(),
            children: Vec::new(),
        };
        loop {
            if self.is_kw("end") {
                self.bump()?;
                break;
            }
            if self.is_kw("object") || self.is_kw("inherited") || self.is_kw("inline") {
                obj.children.push(self.object()?);
                continue;
            }
            if self.tok == Tok::Eof {
                return self.err("unexpected end of file");
            }
            let prop_line = self.line;
            let prop = self.ident()?;
            self.expect_sym('=')?;
            let v = self.value(prop_line)?;
            obj.props.push((prop, v));
        }
        self.depth -= 1;
        Ok(obj)
    }
    fn value(&mut self, prop_line: usize) -> Result<PValue, RfmError> {
        match self.bump()? {
            Tok::Int(i) => Ok(PValue::Int(i)),
            Tok::Float(f) => Ok(PValue::Float(f)),
            Tok::Str(s) => Ok(PValue::Str(s)),
            Tok::Ident(s) => {
                if ["end", "object", "item", "inherited", "inline"]
                    .iter()
                    .any(|k| s.eq_ignore_ascii_case(k))
                {
                    return Err(RfmError::Syntax {
                        line: prop_line,
                        message: format!("missing value before '{s}'"),
                    });
                }
                if let Some(f) = non_finite(&s) {
                    return Ok(PValue::Float(f));
                }
                Ok(PValue::Ident(s))
            }
            Tok::Sym('-') if matches!(&self.tok, Tok::Ident(s) if s.eq_ignore_ascii_case("Inf")) => {
                self.bump()?;
                Ok(PValue::Float(f64::NEG_INFINITY))
            }
            Tok::Sym('[') => {
                let mut items = Vec::new();
                while self.tok != Tok::Sym(']') {
                    // Delphi streams a set of a subrange (`set of 0..31`) as numbers.
                    match self.bump()? {
                        Tok::Ident(s) => items.push(s),
                        Tok::Int(i) => items.push(i.to_string()),
                        t => return self.err(format!("expected identifier, found {t:?}")),
                    }
                    if self.tok == Tok::Sym(',') {
                        self.bump()?;
                    }
                }
                self.bump()?;
                Ok(PValue::Set(items))
            }
            Tok::Sym('(') => {
                let mut items = Vec::new();
                while self.tok != Tok::Sym(')') {
                    match self.bump()? {
                        Tok::Str(s) => items.push(s),
                        Tok::Int(i) => items.push(i.to_string()),
                        t => return self.err(format!("expected string in list, found {t:?}")),
                    }
                }
                self.bump()?;
                Ok(PValue::List(items))
            }
            Tok::Sym('<') => {
                self.nest()?;
                let mut items = Vec::new();
                while self.tok != Tok::Sym('>') {
                    if !self.is_kw("item") {
                        return self.err("expected 'item'");
                    }
                    self.bump()?;
                    let mut props = Vec::new();
                    while !self.is_kw("end") {
                        let prop_line = self.line;
                        let p = self.ident()?;
                        self.expect_sym('=')?;
                        let v = self.value(prop_line)?;
                        props.push((p, v));
                    }
                    self.bump()?;
                    items.push(props);
                }
                self.bump()?;
                self.depth -= 1;
                Ok(PValue::Items(items))
            }
            Tok::Binary(data) => Ok(PValue::Binary(data)),
            t => self.err(format!("unexpected {t:?}")),
        }
    }
}

/// `Nan` / `Inf` as written by [`format_value`] for non-finite floats.
fn non_finite(s: &str) -> Option<f64> {
    if s.eq_ignore_ascii_case("Nan") {
        Some(f64::NAN)
    } else if s.eq_ignore_ascii_case("Inf") {
        Some(f64::INFINITY)
    } else {
        None
    }
}

fn to_value(v: &PValue) -> Value {
    match v {
        PValue::Int(i) => Value::Int(*i),
        PValue::Float(f) => Value::Float(*f),
        PValue::Str(s) => Value::Str(s.clone()),
        PValue::Ident(s) => Value::Ident(s.clone()),
        PValue::Set(s) => Value::Set(s.clone()),
        PValue::List(l) => Value::List(l.clone()),
        PValue::Items(items) => Value::Items(
            items
                .iter()
                .map(|i| i.iter().map(|(n, v)| (n.clone(), to_value(v))).collect())
                .collect(),
        ),
        // Binary data is an image when it is one CCL wrote.
        PValue::Binary(data) => {
            crate::graphics::Image::from_data(data).map_or(Value::Nil, |i| Value::Picture(Some(i)))
        }
    }
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// A property value as `.rfm` text (`True`, `'it''s'`, `[akLeft, akTop]`,
/// `clBtnFace`, ...): how component packages pass values to the IDE.
pub fn value_text(v: &Value) -> String {
    format_value(v)
}

/// One value written by [`value_text`].
pub fn parse_value(text: &str) -> Result<Value, RfmError> {
    let mut p = Parser::new(text)?;
    let v = p.value(1)?;
    // Blanks and `//` comments after the value are skipped by the lexer;
    // anything else is junk, not silently dropped.
    if p.tok != Tok::Eof {
        return p.err(format!("unexpected {:?} after the value", p.tok));
    }
    Ok(to_value(&v))
}

/// One property assignment of a culture delta: component, class, property, value.
#[cfg(feature = "i18n")]
type Assignment = (String, String, String, Value);

/// N9: the property assignments of a culture delta (`Form1.de.rfm`):
/// the root's name and class, then `(component, class, property, value)`
/// for every property in the text, the root's with an empty component.
/// Nesting does not matter (components are found by name).
#[cfg(feature = "i18n")]
pub(crate) fn delta_assignments(text: &str) -> Result<(String, String, Vec<Assignment>), RfmError> {
    fn walk(o: &PObject, root: bool, out: &mut Vec<Assignment>) {
        let comp = if root { String::new() } else { o.name.clone() };
        for (k, v) in &o.props {
            out.push((comp.clone(), o.class.clone(), k.clone(), to_value(v)));
        }
        for c in &o.children {
            walk(c, false, out);
        }
    }
    let obj = Parser::new(text)?.object()?;
    let mut out = Vec::new();
    walk(&obj, true, &mut out);
    Ok((obj.name.clone(), obj.class.clone(), out))
}

/// Parses `text` without creating anything: `Err` with the line of the
/// first syntax error (the linter's check).
pub fn check_syntax(text: &str) -> Result<(), RfmError> {
    Parser::new(text)?.object().map(drop)
}

/// Parses `text` and creates the whole tree.  The root is constructed from
/// the class named in the file.
pub fn load(app: &mut App, text: &str) -> Result<LoadReport, RfmError> {
    let obj = Parser::new(text)?.object()?;
    if obj.keyword == "inherited" {
        return Err(RfmError::Syntax {
            line: obj.line,
            message: format!(
                "{} inherits {}: load it with load_inherited, after its ancestor's text",
                obj.name, obj.class
            ),
        });
    }
    load_tree(app, obj)
}

/// Loads an inherited form (Delphi's visual form inheritance): `texts` are
/// the ancestor's `.rfm` first, then each descendant's.  A descendant's
/// text holds only what differs from its ancestor:
///
/// ```text
/// inherited Form2: Form1          // Form2 inherits the form Form1
///   Caption = 'Form2'             // an overridden property
///   inherited Button1: Button     // a component of Form1 ...
///     Caption = 'Next'            // ... with what Form2 changes
///   end
///   object Edit1: Edit            // a component Form2 adds
///     Left = 8
///   end
/// end
/// ```
///
/// Inherited components keep their ancestor's place; an `inherited` block
/// under another parent moves the component there.  A property a
/// descendant resets is written with its value (`Caption = ''`,
/// `OnClick = nil`).  The form is created as [`load`] creates one.
pub fn load_inherited(app: &mut App, texts: &[&str]) -> Result<LoadReport, RfmError> {
    let Some((first, rest)) = texts.split_first() else {
        return Err(RfmError::Syntax {
            line: 1,
            message: "no form text".into(),
        });
    };
    let mut obj = Parser::new(first)?.object()?;
    for text in rest {
        let delta = Parser::new(text)?.object()?;
        obj.name = delta.name.clone();
        // Inherited components the descendant put under another parent.
        let mut moved = Vec::new();
        detach_moved(&mut obj, &delta, "", &mut moved);
        merge_object(&mut obj, &delta, &mut moved);
    }
    load_tree(app, obj)
}

/// The name of the parent of component `name` in the tree `node` (labeled
/// `label`; the root is `""`).
fn parent_in(node: &PObject, label: &str, name: &str) -> Option<String> {
    node.children.iter().find_map(|c| {
        if c.name.eq_ignore_ascii_case(name) {
            Some(label.to_string())
        } else {
            parent_in(c, &c.name, name)
        }
    })
}

fn take_named(node: &mut PObject, name: &str) -> Option<PObject> {
    match node
        .children
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(name))
    {
        Some(i) => Some(node.children.remove(i)),
        None => node.children.iter_mut().find_map(|c| take_named(c, name)),
    }
}

/// Takes out of `base` the components `delta` (under `label`) names as
/// `inherited` under another parent than they have in `base`.
fn detach_moved(base: &mut PObject, delta: &PObject, label: &str, moved: &mut Vec<PObject>) {
    for d in &delta.children {
        if d.keyword == "inherited"
            && parent_in(base, "", &d.name).is_some_and(|p| !p.eq_ignore_ascii_case(label))
        {
            moved.extend(take_named(base, &d.name));
        }
        detach_moved(base, d, &d.name, moved);
    }
}

/// Applies `delta` (a descendant's block) to `base` (the ancestor's).
fn merge_object(base: &mut PObject, delta: &PObject, moved: &mut Vec<PObject>) {
    for (k, v) in &delta.props {
        match base
            .props
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(k))
        {
            Some(p) => p.1 = v.clone(),
            None => base.props.push((k.clone(), v.clone())),
        }
    }
    for d in &delta.children {
        let inherited = d.keyword == "inherited";
        match base
            .children
            .iter()
            .position(|c| inherited && c.name.eq_ignore_ascii_case(&d.name))
        {
            Some(i) => merge_object(&mut base.children[i], d, moved),
            None => {
                // Moved here, or new (an `inherited` one the ancestor no
                // longer has is made from what the descendant says).
                let mut node = match moved
                    .iter()
                    .position(|m| inherited && m.name.eq_ignore_ascii_case(&d.name))
                {
                    Some(i) => moved.remove(i),
                    None => PObject {
                        keyword: if inherited {
                            "object".into()
                        } else {
                            d.keyword.clone()
                        },
                        name: d.name.clone(),
                        class: d.class.clone(),
                        line: d.line,
                        props: Vec::new(),
                        children: Vec::new(),
                    },
                };
                merge_object(&mut node, d, moved);
                base.children.push(node);
            }
        }
    }
}

fn load_tree(app: &mut App, obj: PObject) -> Result<LoadReport, RfmError> {
    let Some(mut root) = app.classes.construct(&obj.class) else {
        return Err(RfmError::UnknownClass {
            line: obj.line,
            class: obj.class.clone(),
        });
    };
    root.base_mut().name = obj.name.clone();
    // A form loaded as the root is created like `Application.CreateForm`.
    app.next_form_is_main = true;
    let had_main = app.main_form();
    let root_id = app.insert_boxed(root, None);
    let mut report = LoadReport {
        root: Some(root_id),
        warnings: Vec::new(),
    };
    if let Err(e) = fill(app, root_id, &obj, &mut report) {
        // CCLCORE-08: nothing of the failed load stays behind.  The main
        // form is cleared first: its destruction would end the program.
        if had_main.is_none() && app.main_form() == Some(root_id) {
            app.set_main_form(None);
        }
        app.destroy(root_id);
        return Err(e);
    }
    fire_on_create(app, root_id, &obj);
    Ok(report)
}

/// Delphi fires a form's OnCreate once it is streamed; the handler the
/// text names was not bound yet when the form object was made.
fn fire_on_create(app: &mut App, root: ComponentId, obj: &PObject) {
    let binds_create = obj
        .props
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case("OnCreate"));
    if binds_create && app.form(root).is_some() {
        app.with_taken(root, |app, c| {
            if let Some(f) = c.as_form_mut() {
                f.do_create(app);
            }
        });
    }
}

/// Fills an existing component (usually a form you created with
/// `app.create_form`) from `text`: the Delphi `InitInheritedComponent`
/// case.  Children are created owned by `root`.
pub fn load_into(
    app: &mut App,
    root: impl Into<ComponentId>,
    text: &str,
) -> Result<LoadReport, RfmError> {
    let root = root.into();
    let obj = Parser::new(text)?.object()?;
    if let Some(c) = app.get_dyn_mut(root)
        && c.base().name().is_empty()
    {
        c.base_mut().name = obj.name.clone();
    }
    let mut report = LoadReport {
        root: Some(root),
        warnings: Vec::new(),
    };
    fill(app, root, &obj, &mut report)?;
    fire_on_create(app, root, &obj);
    Ok(report)
}

/// The form (or data module) that owns `id`, through its owners.
fn top_owner(app: &App, id: ComponentId) -> ComponentId {
    std::iter::successors(Some(id), |&c| app.get_dyn(c).and_then(|x| x.base().owner()))
        .take(crate::app::MAX_PARENT_DEPTH)
        .last()
        .unwrap_or(id)
}

/// `DataModule1.Source`: a component of another loaded form, by the
/// form's name (Delphi's references into data modules).
fn other_form_component(app: &App, reference: &str) -> Option<ComponentId> {
    let (form, name) = reference.split_once('.')?;
    let (owner, _) = app
        .registry
        .iter()
        .find(|(_, c)| c.base().owner().is_none() && c.name().eq_ignore_ascii_case(form))?;
    app.find_component(owner, name)
}

struct Fixup {
    target: ComponentId,
    path: String,
    reference: String,
}

/// What a load has left to do at its end.
#[derive(Default)]
struct Pending {
    fixups: Vec<Fixup>,
    /// The values that could not be applied, as `(component, path, text)`.
    rejected: Vec<(ComponentId, String, String)>,
}

fn fill(
    app: &mut App,
    root: ComponentId,
    obj: &PObject,
    report: &mut LoadReport,
) -> Result<(), RfmError> {
    let mut created = vec![root];
    let mut pending = Pending::default();
    if let Some(c) = app.get_dyn_mut(root) {
        c.base_mut().state.include(ComponentStateFlag::Loading);
    }
    apply_props(app, root, obj, &mut pending, report);
    for child in &obj.children {
        if let Err(e) = create_child(app, root, root, child, &mut created, &mut pending, report) {
            discard_created(app, root, &created);
            return Err(e);
        }
    }
    // N9: the UI culture's delta and catalog strings, and `BiDiMode`.
    #[cfg(feature = "i18n")]
    crate::i18n::form_loaded(app, root);
    // Delphi's `PixelsPerInch` / `Scaled`: a design made at another PPI
    // is scaled to CCL's 96 (`crate::dpi`), and saved at 96.  An
    // `App::lean` program without design scaling keeps it as it is (and
    // its `PixelsPerInch`), with a warning.
    let prop = |n: &str| {
        obj.props
            .iter()
            .find(|(p, _)| p.eq_ignore_ascii_case(n))
            .map(|(_, v)| v)
    };
    if let Some(PValue::Int(ppi)) = prop("PixelsPerInch")
        && *ppi > 0
        && *ppi != crate::dpi::DEFAULT_PPI as i64
        && !matches!(prop("Scaled"), Some(PValue::Ident(s)) if s.eq_ignore_ascii_case("False"))
    {
        if !crate::dpi::scale_design(app, root, crate::dpi::DEFAULT_PPI, *ppi as i32) {
            report.warnings.push(format!(
                "PixelsPerInch = {ppi}: not scaled to 96 (call ccl::dpi::scale_loaded_designs)"
            ));
        } else if let Some(c) = app.get_dyn_mut(root) {
            let kept = &mut c.base_mut().unstreamed;
            if let Some(i) = kept
                .iter()
                .position(|(p, _)| p.eq_ignore_ascii_case("PixelsPerInch"))
            {
                kept.remove(i);
            }
        }
    }
    finish_load(app, root, created, pending, report);
    Ok(())
}

/// Creates the components of `text` (a frame's `.rfm`) inside `host`,
/// owned by it: what a user component holds.  Returns the frame's own
/// properties too (the host's defaults: its size, its `Exposed` list).
pub(crate) fn load_inner(
    app: &mut App,
    host: ComponentId,
    text: &str,
) -> Result<(LoadReport, Vec<(String, Value)>), RfmError> {
    let obj = Parser::new(text)?.object()?;
    let (mut created, mut pending) = (Vec::new(), Pending::default());
    let mut report = LoadReport {
        root: Some(host),
        warnings: Vec::new(),
    };
    for child in &obj.children {
        if let Err(e) = create_child(
            app,
            host,
            host,
            child,
            &mut created,
            &mut pending,
            &mut report,
        ) {
            discard_created(app, host, &created);
            return Err(e);
        }
    }
    finish_load(app, host, created, pending, &mut report);
    let props = obj
        .props
        .iter()
        .filter(|(_, v)| !matches!(v, PValue::Binary(_)))
        .map(|(n, v)| (n.clone(), to_value(v)))
        .collect();
    Ok((report, props))
}

/// A failed load (CCLCORE-08): destroys what it created (not `root`, which
/// may belong to the caller) and lets `root` leave the loading state.
fn discard_created(app: &mut App, root: ComponentId, created: &[ComponentId]) {
    for id in created.iter().rev() {
        if *id != root {
            app.destroy(*id);
        }
    }
    if let Some(c) = app.get_dyn_mut(root) {
        c.base_mut().state.exclude(ComponentStateFlag::Loading);
    }
}

/// The end of a load: references resolved, everything pushed to the
/// widgetset while still `csLoading`, then `Loaded`.
fn finish_load(
    app: &mut App,
    root: ComponentId,
    created: Vec<ComponentId>,
    pending: Pending,
    report: &mut LoadReport,
) {
    let mut rejected = pending.rejected;
    // Fix-ups.
    for f in pending.fixups {
        let target = if f.reference.eq_ignore_ascii_case("Owner") {
            Some(root)
        } else if f.reference.eq_ignore_ascii_case("nil") {
            None
        } else {
            app.find_component(root, &f.reference)
                .or_else(|| {
                    // The root itself may be referenced by name.
                    app.get_dyn(root)
                        .filter(|c| c.name().eq_ignore_ascii_case(&f.reference))
                        .map(|_| root)
                })
                .or_else(|| other_form_component(app, &f.reference))
        };
        match target {
            None if !f.reference.eq_ignore_ascii_case("nil") => {
                report.warnings.push(format!(
                    "{}: unresolved reference '{}' for {} (kept as it is)",
                    app.debug_name(f.target),
                    f.reference,
                    f.path
                ));
                rejected.push((f.target, f.path, f.reference));
            }
            _ => {
                let is_action = f.path.eq_ignore_ascii_case("Action");
                if is_action {
                    app.set_action(f.target, target);
                } else if let Some(c) = app.get_dyn_mut(f.target)
                    && let Err(e) = c.set_path(&f.path, Value::Ref(target))
                {
                    report
                        .warnings
                        .push(format!("{}.{}: {e} (kept as it is)", c.name(), f.path));
                    rejected.push((f.target, f.path, f.reference));
                }
            }
        }
    }
    // Push everything to the widgetset while csLoading is still set, so that
    // OnChange/OnResize-style events stay quiet (as in Delphi).
    for id in &created {
        if let Some(c) = app.control_mut(*id) {
            c.ctl_mut().mark_dirty(Dirty::ALL);
        }
    }
    app.sync();
    // Loaded.
    for id in created {
        if let Some(c) = app.get_dyn_mut(id) {
            c.base_mut().state.exclude(ComponentStateFlag::Loading);
        }
        app.with_taken(id, |app, c| c.loaded(app));
    }
    app.sync();
    for (id, path, text) in rejected {
        if let Some(c) = app.get_dyn_mut(id) {
            let written_as = written_as(&*c, &path).to_string();
            let left_at = c.get_path(&written_as);
            c.base_mut().rejected.push(RejectedProp {
                path,
                text,
                written_as,
                left_at,
            });
        }
    }
}

/// The property the writer streams `path` under: `Items.Strings` is the
/// value of `Items`, `Picture.Data` that of `Picture`.
fn written_as<'a>(c: &dyn Component, path: &'a str) -> &'a str {
    path.rsplit_once('.')
        .filter(|(prop, _)| {
            c.prop_info(prop)
                .is_some_and(|i| matches!(i.kind, PropKind::Strings | PropKind::Picture))
        })
        .map_or(path, |(prop, _)| prop)
}

fn create_child(
    app: &mut App,
    root: ComponentId,
    parent: ComponentId,
    obj: &PObject,
    created: &mut Vec<ComponentId>,
    pending: &mut Pending,
    report: &mut LoadReport,
) -> Result<(), RfmError> {
    // `inherited` children may already exist (created by after_construction).
    // A plain `object` may only reuse a component that existed before this
    // load and has the same class; a name met twice in the text is an error
    // (Delphi: "A component named X already exists").
    let existing = if !obj.name.is_empty() {
        app.find_component(root, &obj.name)
    } else {
        None
    };
    if let Some(e) = existing {
        let inherited = matches!(obj.keyword.as_str(), "inherited" | "inline");
        let same_class = app
            .get_dyn(e)
            .is_some_and(|c| c.class_name().eq_ignore_ascii_case(&obj.class));
        if !inherited && (created.contains(&e) || !same_class) {
            return Err(RfmError::Syntax {
                line: obj.line,
                message: format!("a component named '{}' already exists", obj.name),
            });
        }
    }
    let id = match existing {
        Some(id) => id,
        None => {
            let Some(mut comp) = app.classes.construct(&obj.class) else {
                return Err(RfmError::UnknownClass {
                    line: obj.line,
                    class: obj.class.clone(),
                });
            };
            comp.base_mut().name = obj.name.clone();
            comp.base_mut().state.include(ComponentStateFlag::Loading);
            let id = app.insert_boxed(comp, Some(root));
            created.push(id);
            id
        }
    };
    let child_is_control = app.control(id).is_some();
    let parent_is_control = app.control(parent).is_some();
    if child_is_control && parent_is_control {
        app.set_parent(id, Some(parent));
    } else if !child_is_control {
        app.with_taken(id, |app, c| c.set_parent_component(app, Some(parent)));
    }
    apply_props(app, id, obj, pending, report);
    for ch in &obj.children {
        create_child(app, root, id, ch, created, pending, report)?;
    }
    Ok(())
}

fn apply_props(
    app: &mut App,
    id: ComponentId,
    obj: &PObject,
    pending: &mut Pending,
    report: &mut LoadReport,
) {
    if let Some(c) = app.get_dyn_mut(id) {
        c.base_mut().unstreamed.clear();
        c.base_mut().rejected.clear();
    }
    for (path, pv) in &obj.props {
        let head = path.split('.').next().unwrap_or(path);
        // `Picture.Data = {...}`: the image of a picture property.
        if let PValue::Binary(data) = pv
            && let Some((prop, "Data")) = path.rsplit_once('.')
            && let Some(img) = crate::graphics::Image::from_data(data)
            && let Some(c) = app.get_dyn_mut(id)
            && c.prop_info(prop).map(|i| i.kind) == Some(PropKind::Picture)
        {
            if let Err(e) = c.set_path(prop, Value::Picture(Some(img))) {
                report
                    .warnings
                    .push(format!("{}: {e} (kept as it is)", app.debug_name(id)));
                pending.rejected.push((id, path.clone(), pvalue_text(pv)));
            }
            continue;
        }
        // Other binary data (Delphi's bitmaps) is not modeled; it is kept
        // as it was.
        if matches!(pv, PValue::Binary(_)) {
            if let Some(c) = app.get_dyn_mut(id) {
                c.base_mut()
                    .unstreamed
                    .push((path.clone(), pvalue_text(pv)));
            }
            continue;
        }
        let (kind, dotted) = {
            let Some(c) = app.get_dyn(id) else { return };
            let info = c.prop_info(head);
            let kind = match (&info, path.contains('.')) {
                (Some(i), false) => Some(i.kind),
                (Some(i), true) if i.kind == PropKind::Strings => Some(PropKind::Strings),
                (Some(i), true) if i.kind == PropKind::Object => {
                    // Look up the leaf kind inside the sub-object chain.
                    let leaf = path.rsplit('.').next().unwrap_or("");
                    let mut cur: Option<&dyn Reflect> = Some(c.as_component() as &dyn Reflect);
                    let segs: Vec<&str> = path.split('.').collect();
                    for s in &segs[..segs.len() - 1] {
                        cur = cur.and_then(|r| r.sub_object(s));
                    }
                    cur.and_then(|r| r.prop_info(leaf)).map(|i| i.kind)
                }
                (Some(_), true) => None,
                (None, _) => None,
            };
            (kind, path.contains('.'))
        };
        let Some(kind) = kind else {
            if head.eq_ignore_ascii_case("Name") {
                continue;
            }
            report.warnings.push(format!(
                "{}: unknown property '{}' (kept as it is)",
                app.debug_name(id),
                path
            ));
            if let Some(c) = app.get_dyn_mut(id) {
                c.base_mut()
                    .unstreamed
                    .push((path.clone(), pvalue_text(pv)));
            }
            continue;
        };
        let value = to_value(pv);
        let result = match kind {
            PropKind::Ref => match &value {
                Value::Ident(name) => {
                    pending.fixups.push(Fixup {
                        target: id,
                        path: path.clone(),
                        reference: name.clone(),
                    });
                    Ok(())
                }
                _ => Err(crate::reflect::PropError::Invalid(format!(
                    "'{path}' expects a component name"
                ))),
            },
            PropKind::Event => match &value {
                // An inherited form's reset of its ancestor's handler.
                Value::Ident(name) if name.eq_ignore_ascii_case("nil") => app
                    .get_dyn_mut(id)
                    .unwrap()
                    .set_path(path, Value::Method(None)),
                Value::Ident(name) => {
                    let c = app.get_dyn_mut(id).unwrap();
                    let _ = c.set_path(path, Value::Method(Some(name.clone())));
                    // One handler for each argument type the method has:
                    // the event takes the one of its own.
                    let handlers: Vec<_> = app.methods.handlers(name).collect();
                    let c = app.get_dyn_mut(id).unwrap();
                    let bound = handlers
                        .into_iter()
                        .map(|h| c.bind_event(path, h))
                        .reduce(Result::or);
                    match bound {
                        Some(_) if dotted => Err(crate::reflect::PropError::Invalid(
                            "nested events are not supported".into(),
                        )),
                        Some(bound) => bound,
                        None => {
                            report.warnings.push(format!(
                                "{}.{}: method '{}' is not registered",
                                app.debug_name(id),
                                path,
                                name
                            ));
                            Ok(())
                        }
                    }
                }
                _ => Err(crate::reflect::PropError::Invalid(format!(
                    "'{path}' expects a method name"
                ))),
            },
            PropKind::Strings => {
                let target = if dotted {
                    head.to_string()
                } else {
                    path.clone()
                };
                app.get_dyn_mut(id).unwrap().set_path(&target, value)
            }
            PropKind::Picture if matches!(&value, Value::Ident(n) if n.eq_ignore_ascii_case("nil")) => {
                app.get_dyn_mut(id)
                    .unwrap()
                    .set_path(path, Value::Picture(None))
            }
            _ => app.get_dyn_mut(id).unwrap().set_path(path, value),
        };
        if let Err(e) = result {
            report
                .warnings
                .push(format!("{}: {e} (kept as it is)", app.debug_name(id)));
            pending.rejected.push((id, path.clone(), pvalue_text(pv)));
        }
    }
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// Serializes `root` and the components it owns.
pub fn write(app: &App, root: impl Into<ComponentId>) -> String {
    let root = root.into();
    let mut out = String::new();
    write_object(&mut WriteCx::new(app, root), root, 0, false, &mut out);
    out
}

/// [`write`] for the designer: a non-visual component's place on the form
/// (`DesignInfo`: a program's form file does not need it) is streamed too,
/// as Delphi's DFM streams a non-visual component's `Left` and `Top`, so
/// undo, save and load keep the boxes where the user put them.
pub fn write_designed(app: &App, root: impl Into<ComponentId>) -> String {
    let root = root.into();
    let mut out = String::new();
    write_object(&mut WriteCx::new(app, root), root, 0, true, &mut out);
    out
}

/// Streams one component of the form `root` (with what it contains), as it
/// appears inside the form's text: for copy and paste in the designer.
pub fn write_component(app: &App, root: ComponentId, id: ComponentId) -> String {
    let mut out = String::new();
    write_object(&mut WriteCx::new(app, root), id, 0, false, &mut out);
    out
}

/// What one streaming pass shares between its components, so that a form of
/// hundreds of them is not quadratic: a default instance per class (what
/// each property is compared with) and the non-visual components by the
/// component they hang under (one pass over the owned components, not one
/// per streamed component).
struct WriteCx<'a> {
    app: &'a App,
    root: ComponentId,
    defaults: std::collections::HashMap<&'static str, Option<std::rc::Rc<dyn Component>>>,
    non_visual: std::collections::HashMap<ComponentId, Vec<ComponentId>>,
    /// The default instances' property values already read, by class.
    default_values: std::collections::HashMap<&'static str, DefaultValues>,
}

impl<'a> WriteCx<'a> {
    fn new(app: &'a App, root: ComponentId) -> Self {
        let mut non_visual: std::collections::HashMap<ComponentId, Vec<ComponentId>> =
            std::collections::HashMap::new();
        for owned in app.registry.owned_by(root) {
            let Some(c) = app.get_dyn(owned) else {
                continue;
            };
            if c.as_control().is_some() {
                continue;
            }
            non_visual
                .entry(c.parent_component().unwrap_or(root))
                .or_default()
                .push(owned);
        }
        WriteCx {
            app,
            root,
            defaults: std::collections::HashMap::new(),
            non_visual,
            default_values: std::collections::HashMap::new(),
        }
    }

    /// A pristine instance of `class`, made once.
    fn default_of(&mut self, class: &'static str) -> Option<std::rc::Rc<dyn Component>> {
        let app = self.app;
        self.defaults
            .entry(class)
            .or_insert_with(|| app.classes.construct(class).map(std::rc::Rc::from))
            .clone()
    }

    /// [`children_of`] from the shared pass.
    fn children(&self, id: ComponentId) -> Vec<ComponentId> {
        let mut out = Vec::new();
        if let Some(c) = self.app.control(id) {
            for ch in c.ctl().children() {
                if self
                    .app
                    .get_dyn(*ch)
                    .is_some_and(|x| x.owner() == Some(self.root))
                {
                    out.push(*ch);
                }
            }
        }
        if let Some(v) = self.non_visual.get(&id) {
            out.extend_from_slice(v);
        }
        out
    }
}

/// A component name as an identifier (CCLCORE-16): other characters become `_`.
fn writable_name(name: &str) -> String {
    if name.is_empty() || crate::component::is_valid_ident(name) {
        return name.to_string();
    }
    let mut out: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

fn write_object(cx: &mut WriteCx, id: ComponentId, depth: usize, designed: bool, out: &mut String) {
    let (app, root) = (cx.app, cx.root);
    let Some(c) = app.get_dyn(id) else { return };
    let indent = "  ".repeat(depth);
    // CCLCORE-16: a name the reader could not parse is written as an identifier.
    let name = writable_name(c.name());
    if name.is_empty() {
        let _ = writeln!(out, "{indent}object {}", c.class_name());
    } else {
        let _ = writeln!(out, "{indent}object {}: {}", name, c.class_name());
    }
    let class = c.class_name();
    let default = cx.default_of(class);
    let default_ref: Option<&dyn Reflect> = default.as_deref().map(|d| d as &dyn Reflect);
    // Rejected values stand for properties nothing has set since the load.
    let rejected: Vec<&RejectedProp> = c
        .base()
        .rejected
        .iter()
        .filter(|r| c.get_path(&r.written_as) == r.left_at)
        .collect();
    write_props(
        app,
        root,
        Some(id),
        c.as_component() as &dyn Reflect,
        default_ref,
        cx.default_values.entry(class).or_default(),
        &rejected,
        "",
        depth + 1,
        out,
    );
    if designed && c.as_control().is_none() && c.base().design_info != 0 {
        let _ = writeln!(out, "{indent}  DesignInfo = {}", c.base().design_info);
    }
    // What the class does not model or did not take, as it was read.
    let unstreamed = c.base().unstreamed.iter().map(|(path, text)| (path, text));
    for (path, text) in unstreamed.chain(rejected.iter().map(|r| (&r.path, &r.text))) {
        let inner = "  ".repeat(depth + 1);
        let text = text.replace('\n', &format!("\n{inner}"));
        let _ = writeln!(out, "{inner}{path} = {text}");
    }
    for child in cx.children(id) {
        write_object(cx, child, depth + 1, designed, out);
    }
    let _ = writeln!(out, "{indent}end");
}

/// The components streamed under `id`: child controls owned by `root`, then
/// non-visual components owned by `root` whose parent component is `id`.
pub fn children_of(app: &App, root: ComponentId, id: ComponentId) -> Vec<ComponentId> {
    let mut out = Vec::new();
    if let Some(c) = app.control(id) {
        for ch in c.ctl().children() {
            if app.get_dyn(*ch).is_some_and(|x| x.owner() == Some(root)) {
                out.push(*ch);
            }
        }
    }
    for owned in app.registry.owned_by(root) {
        let Some(c) = app.get_dyn(owned) else {
            continue;
        };
        if c.as_control().is_some() {
            continue;
        }
        let parent = c.parent_component();
        if parent == Some(id) || (parent.is_none() && id == root) {
            out.push(owned);
        }
    }
    out
}

/// `shadowed`: the component whose own properties these are (not a
/// sub-object's), for the values it shows only as live data
/// ([`crate::livedata`]).
/// The values of a default instance read so far, and those of its sub-objects.
#[derive(Default)]
struct DefaultValues {
    values: std::collections::HashMap<&'static str, Option<Value>>,
    subs: std::collections::HashMap<&'static str, DefaultValues>,
}

#[allow(clippy::too_many_arguments)]
fn write_props(
    app: &App,
    root: ComponentId,
    shadowed: Option<ComponentId>,
    obj: &dyn Reflect,
    default: Option<&dyn Reflect>,
    memo: &mut DefaultValues,
    rejected: &[&RejectedProp],
    prefix: &str,
    depth: usize,
    out: &mut String,
) {
    let indent = "  ".repeat(depth);
    for p in obj.prop_list() {
        // The component's own name is in its `object` line; a sub-object's
        // (`Font.Name`) is a property like any other.
        if !p.stored || (prefix.is_empty() && p.name.eq_ignore_ascii_case("Name")) {
            continue;
        }
        let full = || {
            if prefix.is_empty() {
                p.name.to_string()
            } else {
                format!("{prefix}.{}", p.name)
            }
        };
        if !rejected.is_empty() {
            let full = full();
            if rejected
                .iter()
                .any(|r| r.written_as.eq_ignore_ascii_case(&full))
            {
                continue;
            }
        }
        match p.kind {
            PropKind::Object => {
                if let Some(sub) = obj.sub_object(p.name) {
                    let dsub = default.and_then(|d| d.sub_object(p.name));
                    write_props(
                        app,
                        root,
                        None,
                        sub,
                        dsub,
                        memo.subs.entry(p.name).or_default(),
                        rejected,
                        &full(),
                        depth,
                        out,
                    );
                }
            }
            _ => {
                let Some(mut v) = obj.get_prop(p.name) else {
                    continue;
                };
                // A designed control showing live data streams its designed value.
                if let Some(id) = shadowed
                    && let Some(designed) = crate::livedata::streamed(id, p.name, &v)
                {
                    v = designed;
                }
                // (What the class leaves it at is read once per class.)
                if let Some(d) = default
                    && memo
                        .values
                        .entry(p.name)
                        .or_insert_with(|| d.get_prop(p.name))
                        .as_ref()
                        == Some(&v)
                {
                    continue;
                }
                let full = full();
                match (&p.kind, &v) {
                    // CCLCORE-16: cleared against a non-nil default is written as `nil`.
                    (PropKind::Ref, Value::Ref(None))
                    | (PropKind::Picture, Value::Picture(None))
                        if default.is_some() =>
                    {
                        let _ = writeln!(out, "{indent}{full} = nil");
                    }
                    (PropKind::Ref, Value::Ref(None))
                    | (PropKind::Event, Value::Method(None))
                    | (PropKind::Picture, Value::Picture(None)) => continue,
                    (PropKind::Picture, Value::Picture(Some(img))) => {
                        let _ = writeln!(
                            out,
                            "{indent}{full}.Data = {}",
                            binary_text(&img.to_data()).replace('\n', &format!("\n{indent}"))
                        );
                    }
                    (PropKind::Ref, Value::Ref(Some(target))) => {
                        if let Some(t) = app.get_dyn(*target)
                            && !t.name().is_empty()
                        {
                            // A component of another form (a data module's) by its form's name.
                            let owner = top_owner(app, *target);
                            match app.get_dyn(owner).map(|o| o.name()).filter(|_| {
                                owner != root && owner != *target && top_owner(app, root) != owner
                            }) {
                                Some(form) => {
                                    let _ = writeln!(out, "{indent}{full} = {form}.{}", t.name());
                                }
                                None => {
                                    let _ = writeln!(out, "{indent}{full} = {}", t.name());
                                }
                            }
                        }
                    }
                    (PropKind::Strings, Value::List(lines)) => {
                        if lines.is_empty() && default.is_none() {
                            continue;
                        }
                        let _ = writeln!(out, "{indent}{full}.Strings = (");
                        for l in lines {
                            let _ = writeln!(out, "{indent}  {}", quote(l));
                        }
                        let _ = writeln!(out, "{indent})");
                    }
                    (PropKind::Collection, Value::Items(items)) => {
                        if items.is_empty() && default.is_none() {
                            continue;
                        }
                        let _ = writeln!(out, "{indent}{full} = <");
                        for item in items {
                            let _ = writeln!(out, "{indent}  item");
                            for (n, v) in item {
                                let _ = writeln!(out, "{indent}    {n} = {}", format_value(v));
                            }
                            let _ = writeln!(out, "{indent}  end");
                        }
                        let _ = writeln!(out, "{indent}>");
                    }
                    (_, v) => {
                        let _ = writeln!(out, "{indent}{full} = {}", format_value(v));
                    }
                }
            }
        }
    }
}

/// Quotes a string the Delphi way: `'it''s'`, control characters as `#n`.
pub fn quote(s: &str) -> String {
    if s.is_empty() {
        return "''".into();
    }
    let mut out = String::new();
    let mut in_quote = false;
    for ch in s.chars() {
        if ch.is_control() {
            if in_quote {
                out.push('\'');
                in_quote = false;
            }
            let _ = write!(out, "#{}", ch as u32);
        } else {
            if !in_quote {
                out.push('\'');
                in_quote = true;
            }
            if ch == '\'' {
                out.push('\'');
            }
            out.push(ch);
        }
    }
    if in_quote {
        out.push('\'');
    }
    out
}

/// A parsed value as `.rfm` text again (continuation lines unindented).
fn pvalue_text(v: &PValue) -> String {
    match v {
        PValue::Int(i) => i.to_string(),
        PValue::Float(f) => format_value(&Value::Float(*f)),
        PValue::Str(s) => quote(s),
        PValue::Ident(s) => s.clone(),
        PValue::Set(items) => format!("[{}]", items.join(", ")),
        PValue::List(l) => {
            let mut t = String::from("(");
            for s in l {
                t.push_str(&format!("\n  {}", quote(s)));
            }
            t + ")"
        }
        PValue::Items(items) => {
            let mut t = String::from("<");
            for item in items {
                t.push_str("\n  item");
                for (n, v) in item {
                    t.push_str(&format!(
                        "\n    {n} = {}",
                        pvalue_text(v).replace('\n', "\n    ")
                    ));
                }
                t.push_str("\n  end");
            }
            t + ">"
        }
        PValue::Binary(data) => binary_text(data),
    }
}

/// Binary data as `.rfm` text: `{`, lines of 32 hex bytes, `}`.
fn binary_text(data: &[u8]) -> String {
    let mut t = String::from("{");
    for chunk in data.chunks(32) {
        t.push_str("\n  ");
        for b in chunk {
            t.push_str(&format!("{b:02X}"));
        }
    }
    t + "\n}"
}

fn format_value(v: &Value) -> String {
    match v {
        Value::Nil => "nil".into(),
        Value::Bool(b) => {
            if *b {
                "True".into()
            } else {
                "False".into()
            }
        }
        Value::Int(i) => i.to_string(),
        Value::Float(f) => {
            if f.is_nan() {
                "Nan".into()
            } else if f.is_infinite() {
                if *f > 0.0 {
                    "Inf".into()
                } else {
                    "-Inf".into()
                }
            } else if *f != 0.0 && (f.abs() >= 1e15 || f.abs() < 1e-4) {
                // Exponent form instead of hundreds of digits.
                format!("{f:E}")
            } else if f.fract() == 0.0 {
                format!("{f:.1}")
            } else {
                f.to_string()
            }
        }
        Value::Str(s) => quote(s),
        Value::Ident(s) | Value::RefName(s) => s.clone(),
        Value::Set(items) => format!("[{}]", items.join(", ")),
        Value::Color(c) => c.to_rfm(),
        Value::Ref(_) => "nil".into(),
        Value::List(l) => format!(
            "({})",
            l.iter().map(|s| quote(s)).collect::<Vec<_>>().join(" ")
        ),
        // `<item Name = value ... end ...>`, so a collection can travel as one text (a package's library).
        Value::Items(items) => {
            let mut s = String::from("<");
            for it in items {
                s.push_str("\nitem");
                for (n, v) in it {
                    s.push_str(&format!("\n{n} = {}", format_value(v)));
                }
                s.push_str("\nend");
            }
            s.push_str("\n>");
            s
        }
        Value::Method(m) => m.clone().unwrap_or_else(|| "nil".into()),
        Value::Picture(None) => "nil".into(),
        Value::Picture(Some(img)) => binary_text(&img.to_data()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmodelled_properties_survive_a_round_trip() {
        let mut app = App::headless();
        let text = "object F: Form\n  object I: Image\n    Picture.Data = {\n      0A0B0C0E\n    }\n    FutureProp = <\n      item\n        A = 'x'\n      end>\n  end\nend\n";
        let root = load(&mut app, text).unwrap().root.unwrap();
        let out = write(&app, root);
        assert!(
            out.contains("Picture.Data = {\n      0A0B0C0E\n    }"),
            "{out}"
        );
        assert!(
            out.contains("FutureProp = <\n      item\n        A = 'x'\n      end>"),
            "{out}"
        );
        // And again: stable.
        let mut app2 = App::headless();
        let root2 = load(&mut app2, &out).unwrap().root.unwrap();
        assert_eq!(write(&app2, root2), out);
    }

    #[test]
    fn the_lexer_reads_strings_numbers_symbols_and_names() {
        let mut l = Lexer::new("'it''s'#13#10'x' 42 -7 3.5 [a, b] Owner");
        assert_eq!(l.next().unwrap(), Tok::Str("it's\r\nx".into()));
        assert_eq!(l.next().unwrap(), Tok::Int(42));
        assert_eq!(l.next().unwrap(), Tok::Int(-7));
        assert_eq!(l.next().unwrap(), Tok::Float(3.5));
        assert_eq!(l.next().unwrap(), Tok::Sym('['));
    }

    #[test]
    fn parser_tree() {
        let src = "object Form1: Form\n  Caption = 'Hi'\n  Font.Style = [fsBold]\n  object B: Button\n    Left = 8\n  end\n  object L: ListBox\n    Items.Strings = (\n      'a'\n      'b'\n    )\n  end\nend\n";
        let o = Parser::new(src).unwrap().object().unwrap();
        assert_eq!(o.name, "Form1");
        assert_eq!(o.props.len(), 2);
        assert_eq!(o.children.len(), 2);
        assert_eq!(
            o.children[1].props[0].1,
            PValue::List(vec!["a".into(), "b".into()])
        );
    }

    #[test]
    fn nesting_is_bounded() {
        let nest = |n: usize| format!("{}{}", "object A: Panel\n".repeat(n), "end\n".repeat(n));
        assert!(Parser::new(&nest(MAX_DEPTH)).unwrap().object().is_ok());
        let deep = nest(100_000);
        assert!(
            matches!(
                Parser::new(&deep).unwrap().object(),
                Err(RfmError::Syntax { .. })
            ),
            "an error, not a stack overflow"
        );
        let items = format!(
            "object F: Form\n  X = {}{}\nend\n",
            "<\n item\n Y = ".repeat(100_000),
            "0 end>".repeat(100_000)
        );
        assert!(Parser::new(&items).unwrap().object().is_err());
    }

    #[test]
    fn sets_of_numbers() {
        let o = Parser::new("object F: Form\n  Days = [1, 3]\n  Opts = []\nend\n")
            .unwrap()
            .object()
            .unwrap();
        assert_eq!(o.props[0].1, PValue::Set(vec!["1".into(), "3".into()]));
        assert_eq!(o.props[1].1, PValue::Set(Vec::new()));
        assert!(
            Parser::new("object F: Form\n  Days = [1, 'x']\nend\n")
                .unwrap()
                .object()
                .is_err()
        );
    }

    #[test]
    fn strings_are_quoted_pascal_style() {
        assert_eq!(quote("it's"), "'it''s'");
        assert_eq!(quote("a\nb"), "'a'#10'b'");
        assert_eq!(quote(""), "''");
    }

    #[test]
    fn parse_value_rejects_trailing_junk() {
        assert_eq!(
            parse_value("[akLeft, akTop]  // anchors\n").unwrap(),
            Value::Set(vec!["akLeft".into(), "akTop".into()])
        );
        assert_eq!(parse_value(" 12 \n").unwrap(), Value::Int(12));
        assert!(matches!(
            parse_value("clRed junk"),
            Err(RfmError::Syntax { line: 1, .. })
        ));
        assert!(matches!(
            parse_value("12\n)"),
            Err(RfmError::Syntax { line: 2, .. })
        ));
    }

    /// CCLCORE-15: a UTF-8 byte order mark is skipped.
    #[test]
    fn a_byte_order_mark_is_skipped() {
        assert!(check_syntax("\u{feff}object F: Form\nend\n").is_ok());
    }

    /// CCLCORE-16: a name that is no identifier is still written as one.
    #[test]
    fn odd_names_still_parse() {
        let mut app = App::headless();
        let text = "object F: Form\n  object B: Button\n  end\nend\n";
        let root = load(&mut app, text).unwrap().root.unwrap();
        let b = app.find_component(root, "B").unwrap();
        app.get_dyn_mut(b).unwrap().base_mut().name = "My Bütton 1".into();
        let out = write(&app, root);
        assert!(check_syntax(&out).is_ok(), "{out}");
    }

    /// CCLCORE-08: a failed load leaves nothing behind.
    #[test]
    fn failed_load_leaves_nothing_behind() {
        let mut app = App::headless();
        let n = app.registry.len();
        let t = "object F: Form\n  object B: Button\n  end\n  object X: NoSuchClass\n  end\nend\n";
        assert!(load(&mut app, t).is_err());
        assert_eq!(app.registry.len(), n);
        assert!(app.main_form().is_none());
    }

    /// CCLCORE-26: malformed text is an error with a line, never a panic.
    #[test]
    fn malformed_inputs_error_with_a_line() {
        for t in [
            "object",
            "object F: Form\n  X = (\n",
            "object F: Form\n  X = <item\n",
            "object F: Form\n  X = {0G}\nend",
            "object F: Form\n  X = 'abc\nend",
            "object F: Form\n  X = #99999999999\nend",
            "object F: Form\n  X = 99999999999999999999\nend",
        ] {
            assert!(
                matches!(check_syntax(t), Err(RfmError::Syntax { line, .. }) if line >= 1),
                "{t:?}: {:?}",
                check_syntax(t)
            );
        }
    }
}
