//! What the form units of the languages that use CCL through its C ABI
//! (Nim, Zig) share: reading a `.rfm` (its components, classes and the
//! methods its events name), the classes the bindings know, CCL's type
//! names in the bindings' terms, and the lists Final Forge keeps in a
//! program's main file (Delphi's `.dpr`), between its `rust-studio:`
//! lines:
//!
//! ```text
//! # rust-studio: modules
//! import unit1
//! # rust-studio: end of modules
//! ...
//! # rust-studio: units
//! unit1.Form1.registerClasses(app)
//! # rust-studio: forms (created at start-up; the first form is the main form)
//! discard unit1.Form1.create(app)
//! # rust-studio: end
//! ```

use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

// ---- the files on disk --------------------------------------------------------

/// The text of `path`, `None` when there is no such file.  Any other failure (a
/// lock, no permission, a text that is not UTF-8) is an error naming the file:
/// taken for a missing one it would put a template over the user's code, or
/// generate a module without the form's components.
pub fn read_if_exists(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(cannot_read(path, e)),
    }
}

fn cannot_read(path: &Path, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("cannot read {}: {e}", path.display()))
}

/// The text of unit `unit`, and whether it was made now: `new` is written only
/// when there is no such file.
pub fn unit_or_new(unit: &Path, new: impl FnOnce() -> String) -> io::Result<(String, bool)> {
    if let Some(text) = read_if_exists(unit)? {
        return Ok((text, false));
    }
    let text = new();
    save_unit(unit, &text)?;
    Ok((text, true))
}

/// Writes a file of the user's whole or not at all.  One that may not be written
/// is refused (the rename would replace it all the same).
pub fn save_unit(path: &Path, text: &str) -> io::Result<()> {
    match std::fs::OpenOptions::new().write(true).open(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    ccl::fsutil::write_atomic(path, text)
}

/// The text of the form beside unit `unit` and what it holds; a form that was
/// not saved yet is an empty one named `form`.
pub fn unit_form(unit: &Path, form: &str) -> io::Result<(String, RfmInfo)> {
    let text = read_if_exists(&form_file_of(unit))?.unwrap_or_default();
    let mut info = parse_rfm(&text);
    if info.root_class.is_empty() {
        info.root_class = "Form".into();
    }
    if info.root.is_empty() {
        info.root = form.to_string();
    }
    Ok((text, info))
}

/// How the main file lists form `rfm`.
pub struct Listing {
    /// Created at start-up: not an MDI child, not a frame.
    pub auto_create: bool,
    /// A data module, created before the forms.
    pub data_module: bool,
}

impl Listing {
    pub fn of(rfm: &Path) -> io::Result<Listing> {
        let text = read_if_exists(rfm)?.unwrap_or_default();
        let mdi_child = text
            .lines()
            .any(|l| l.trim().eq_ignore_ascii_case("FormStyle = fsMDIChild"));
        let info = parse_rfm(&text);
        Ok(Listing {
            auto_create: !mdi_child && !is_frame(&info),
            data_module: info.root_class.eq_ignore_ascii_case("DataModule"),
        })
    }
}

// ---- the form file ------------------------------------------------------------

/// A component of a form: its name and class (`Button1`, `Button`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfmComponent {
    pub name: String,
    pub class: String,
}

/// A method a form's events name (`OnClick = button1Click`), and the
/// `(component class, event)` of each event that names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfmMethod {
    pub name: String,
    pub uses: Vec<(String, String)>,
}

/// What a `.rfm` holds that a unit needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RfmInfo {
    /// The form's name and class (`Form1`, `Form`).
    pub root: String,
    pub root_class: String,
    /// The named components, in the file's order (not the form).
    pub components: Vec<RfmComponent>,
    pub methods: Vec<RfmMethod>,
    /// The form inherits another (`inherited Form2: Form1`).
    pub inherited: bool,
}

impl RfmInfo {
    /// Every class the form uses, the form's first, each once.
    pub fn classes(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in std::iter::once(&self.root_class).chain(self.components.iter().map(|c| &c.class)) {
            if !c.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(c)) {
                out.push(c.clone());
            }
        }
        out
    }
}

/// Reads the components and methods of a form's text (`object Name:
/// Class` ... `end`, collection items included).
pub fn parse_rfm(text: &str) -> RfmInfo {
    let mut info = RfmInfo::default();
    // (name, class) of the objects open; a collection item repeats its owner.
    let mut stack: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        let lower = t.to_ascii_lowercase();
        let header = ["object ", "inherited ", "inline "].iter().find_map(|k| {
            lower
                .starts_with(k)
                .then(|| (&t[k.len()..], *k == "inherited "))
        });
        if let Some((rest, inherited)) = header {
            let (name, class) = match rest.split_once(':') {
                Some((n, c)) => (
                    n.trim().to_string(),
                    c.trim()
                        .split(|ch: char| ch.is_whitespace() || ch == '[')
                        .next()
                        .unwrap_or("")
                        .to_string(),
                ),
                None => (rest.trim().to_string(), String::new()),
            };
            let class = ccl::component::modern_class_name(&class).to_string();
            if stack.is_empty() {
                info.root = name.clone();
                info.root_class = class.clone();
                info.inherited = inherited;
            } else if !name.is_empty() {
                info.components.push(RfmComponent {
                    name: name.clone(),
                    class: class.clone(),
                });
            }
            stack.push((name, class));
        } else if lower == "item" || lower.starts_with("item ") {
            if let Some(top) = stack.last().cloned() {
                stack.push(top);
            }
        } else if lower == "end" || lower.starts_with("end>") || lower.starts_with("end ") {
            stack.pop();
        } else if let Some((k, v)) = t.split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            // `get`: a string line (`'ä=b'`) may start with a multi-byte char.
            let event = k.len() > 2
                && k.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("on"))
                && !k.contains('.');
            if event
                && ccl::component::is_valid_ident(v)
                && let Some((_, class)) = stack.last()
            {
                let use_ = (class.clone(), k.to_string());
                match info
                    .methods
                    .iter_mut()
                    .find(|m| ccl::event::same_method(&m.name, v))
                {
                    Some(m) => m.uses.push(use_),
                    None => info.methods.push(RfmMethod {
                        name: v.to_string(),
                        uses: vec![use_],
                    }),
                }
            }
        }
    }
    info
}

/// The form file beside unit `unit` (`unit1.rfm`; a Lazarus `.lfm` keeps
/// its name).
pub fn form_file_of(unit: &Path) -> PathBuf {
    let stem = unit
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let dir = unit.parent().unwrap_or(Path::new(""));
    let rfm = dir.join(format!("{stem}.rfm"));
    // Haskell's units are capitalized (`Unit1.hs` for `unit1.rfm`).
    let lower = {
        let mut c = stem.chars();
        c.next()
            .map(|f| f.to_ascii_lowercase().to_string() + c.as_str())
            .unwrap_or_default()
    };
    if !rfm.exists() && dir.join(format!("{lower}.rfm")).exists() {
        dir.join(format!("{lower}.rfm"))
    } else if !rfm.exists() && dir.join(format!("{stem}.lfm")).exists() {
        dir.join(format!("{stem}.lfm"))
    } else {
        rfm
    }
}

// ---- the bindings ---------------------------------------------------------------

/// The classes the bindings have a type and a registration function for
/// (`bindings/capi/classes.txt` of this CCL).
pub fn bound_classes() -> &'static [String] {
    static CLASSES: OnceLock<Vec<String>> = OnceLock::new();
    CLASSES.get_or_init(|| {
        let file = Path::new(&crate::codegen::ccl_path())
            .join("bindings")
            .join("capi")
            .join("classes.txt");
        std::fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_whitespace().next().map(str::to_string))
            .collect()
    })
}

/// Whether the bindings have a type for class `class`.
pub fn is_bound(class: &str) -> bool {
    bound_classes()
        .iter()
        .any(|c| c.eq_ignore_ascii_case(class))
}

/// The bindings' spelling of a bound class (`button` → `Button`).
pub fn bound_name(class: &str) -> Option<&'static str> {
    bound_classes()
        .iter()
        .find(|c| c.eq_ignore_ascii_case(class))
        .map(String::as_str)
}

/// The class of a component type as CCL names it (`Button`,
/// `ccl::spin::SpinEdit`), when the bindings have it; `None` for `dyn
/// Component` and classes they lack.
pub fn class_of_type(ccl_type: &str) -> Option<&'static str> {
    let last = ccl_type.trim().rsplit("::").next().unwrap_or("").trim();
    if ccl_type.contains("dyn ") {
        return None;
    }
    bound_name(last)
}

/// The bindings' type of class `class`: CCL's ([`bound_name`]), or a class
/// of a component package the project uses (the project's runtime
/// generates types for those too).  `None`: no type, by name only.
pub fn typed_class(class: &str) -> Option<String> {
    let class = class.trim();
    bound_name(class)
        .map(str::to_string)
        .or_else(|| crate::packages::package_of(class).map(|_| class.to_string()))
}

/// [`class_of_type`], with the classes of component packages.
pub fn typed_class_of_type(ccl_type: &str) -> Option<String> {
    if ccl_type.contains("dyn ") {
        return None;
    }
    typed_class(ccl_type.trim().rsplit("::").next().unwrap_or("").trim())
}

// ---- frames -----------------------------------------------------------------------

/// Whether the form in `info` is a frame (a user component the forms of
/// the project hold: `object Frame1: Frame`).
pub fn is_frame(info: &RfmInfo) -> bool {
    info.root_class.eq_ignore_ascii_case("Frame")
}

/// The unit module and `.rfm` of the project's frame whose class is
/// `class` (a frame designed in the folder `dir`), when `class` is one.
pub fn frame_unit(dir: &Path, class: &str) -> io::Result<Option<(String, PathBuf)>> {
    if class.is_empty() || is_bound(class) {
        return Ok(None);
    }
    let Some(file) = crate::formfiles::find_form_file(dir, class) else {
        // A class of a component package is no form of the project.
        return match typed_class(class) {
            Some(_) => Ok(None),
            None => all_forms_readable(dir).map(|()| None),
        };
    };
    let text = read_if_exists(&file)?.unwrap_or_default();
    Ok(is_frame(&parse_rfm(&text)).then(|| (crate::codegen::unit_module(&file), file)))
}

/// An error naming a form file of the folder `dir` that cannot be read: the form
/// that was not found there may be that one.
fn all_forms_readable(dir: &Path) -> io::Result<()> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("rfm")))
        .try_for_each(|p| read_if_exists(&p).map(|_| ()))
}

// ---- inherited forms --------------------------------------------------------------

/// The `.rfm` files of the forms the form in `rfm` inherits (visual form
/// inheritance: `inherited Form2: Form1`), the first ancestor first; empty
/// for a form that inherits none (or whose ancestor is missing).
pub fn ancestors(rfm: &Path) -> io::Result<Vec<PathBuf>> {
    let text = read_if_exists(rfm)?.unwrap_or_default();
    let Some(ancestor) = crate::formfiles::ancestor_name(&text) else {
        return Ok(Vec::new());
    };
    let dir = rfm.parent().unwrap_or(Path::new("."));
    match crate::formfiles::chain(dir, &ancestor) {
        Ok((files, _)) => Ok(files),
        Err(_) => all_forms_readable(dir).map(|()| Vec::new()),
    }
}

/// The form an inherited form's unit builds on: the unit of its nearest
/// ancestor, and what the whole chain holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AncestorUnit {
    /// The ancestor's unit module (`unit1`).
    pub module: String,
    /// Its form's name (`Form1`).
    pub form: String,
    /// The `.rfm` file names of the chain, the first ancestor first (not
    /// the form's own).
    pub files: Vec<String>,
    /// The components the ancestors hold (each once).
    pub components: Vec<RfmComponent>,
    /// The classes the ancestors use.
    pub classes: Vec<String>,
}

impl AncestorUnit {
    /// The ancestors of the form in `rfm` (`None`: it inherits none).
    pub fn of(rfm: &Path) -> io::Result<Option<AncestorUnit>> {
        let files = ancestors(rfm)?;
        let Some(nearest) = files.last() else {
            return Ok(None);
        };
        let mut out = AncestorUnit {
            module: crate::codegen::unit_module(nearest),
            ..Default::default()
        };
        for f in &files {
            let info = parse_rfm(&read_if_exists(f)?.unwrap_or_default());
            out.form = info.root.clone();
            for c in info.classes() {
                if !out.classes.iter().any(|x| x.eq_ignore_ascii_case(&c)) {
                    out.classes.push(c);
                }
            }
            for c in info.components {
                if !out
                    .components
                    .iter()
                    .any(|x| x.name.eq_ignore_ascii_case(&c.name))
                {
                    out.components.push(c);
                }
            }
            out.files.push(
                f.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
            );
        }
        Ok(Some(out))
    }

    /// Whether the ancestors hold a component named `name`.
    pub fn has(&self, name: &str) -> bool {
        self.components
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(name))
    }
}

/// The bindings' type for event arguments as CCL names them (`KeyArgs`,
/// `ccl::grids::SelectCellArgs` → `SelectCellArgs`; `usize` →
/// `IndexArgs`); `None` for an event without arguments (`()`).
pub fn args_name(ccl_args: &str) -> Option<String> {
    let t = ccl_args.trim();
    if t == "()" || t.is_empty() {
        return None;
    }
    if t.contains(['<', '&', ' ', '(']) {
        return Some("EventArgs".into());
    }
    let last = t.rsplit("::").next().unwrap_or(t);
    Some(match last {
        "usize" => "IndexArgs".into(),
        "String" => "StringArgs".into(),
        "ComponentId" => "ComponentArgs".into(),
        l if l.ends_with("Args") => l.to_string(),
        l => format!("{l}Args"),
    })
}

/// [`args_name`] back: the CCL type of the bindings' argument type, as
/// the designer compares them (`EventArgs`, any arguments, stays).
pub fn ccl_args_of(name: &str) -> String {
    match name {
        "IndexArgs" => "usize".into(),
        "StringArgs" => "String".into(),
        "ComponentArgs" => "ComponentId".into(),
        n => n.to_string(),
    }
}

/// A method's name as a handler's (`Button1Click`, `button1_click` →
/// `button1Click`): what Nim and Zig call the function the form's
/// method binds to.
pub fn camel(method: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for ch in method.chars() {
        if ch == '_' && !out.is_empty() {
            up = true;
        } else if !(ch.is_ascii_alphanumeric() || ch == '_') {
            continue;
        } else if out.is_empty() {
            out.push(ch.to_ascii_lowercase());
        } else if up {
            out.push(ch.to_ascii_uppercase());
            up = false;
        } else {
            out.push(ch);
        }
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, 'h');
    }
    if out.is_empty() {
        out.push_str("handler");
    }
    out
}

/// `text` written to `path` unless it already holds it; whether it wrote.
pub fn write_if_changed(path: &Path, text: &str) -> std::io::Result<bool> {
    if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
        return Ok(false);
    }
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(path, text)?;
    Ok(true)
}

/// The line ending of `text` (`\r\n` when it has one).
pub fn eol_of(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// `lines` joined with `eol`, ending as `original` does.
pub fn join_lines(lines: &[String], eol: &str, original: &str) -> String {
    let mut out = lines.join(eol);
    if original.ends_with('\n') || original.is_empty() {
        out.push_str(eol);
    }
    out
}

// ---- renaming a handler -----------------------------------------------------------
//
// Each language says which words are the handler; what reads the same in all of them
// is here.  `mask` is true for every byte of `text` that is code (not a comment, not a
// string), and a word is renamed only where the code around it says what it names.

/// The whole-word code occurrences of `name`.
pub fn whole_words(
    text: &str,
    mask: &[bool],
    name: &str,
    is_ident: impl Fn(char) -> bool,
) -> Vec<Range<usize>> {
    if name.is_empty() {
        return Vec::new();
    }
    text.match_indices(name)
        .map(|(at, _)| at..at + name.len())
        .filter(|r| {
            mask[r.start]
                && !text[..r.start].chars().next_back().is_some_and(&is_ident)
                && !text[r.end..].chars().next().is_some_and(&is_ident)
        })
        .collect()
}

/// `text` with each range replaced by its text (the ranges do not overlap).
pub fn edit(text: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(r, _)| (r.start, r.end));
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (range, new) in edits {
        out.push_str(&text[last..range.start]);
        out.push_str(&new);
        last = range.end;
    }
    out.push_str(&text[last..]);
    out
}

/// `text` with `words` spelled `to`.
pub fn respell(text: &str, words: Vec<Range<usize>>, to: &str) -> String {
    edit(
        text,
        words.into_iter().map(|w| (w, to.to_string())).collect(),
    )
}

/// The words, operators and brackets of the code in `range`, in order.
pub fn tokens<'a>(
    text: &'a str,
    mask: &[bool],
    range: Range<usize>,
    is_ident: impl Fn(char) -> bool,
) -> Vec<&'a str> {
    let operator = |c: char| "!#$%&*+./<=>?@\\^|-~:".contains(c);
    let mut out = Vec::new();
    let mut at = range.start;
    while at < range.end {
        let c = text[at..].chars().next().unwrap_or(' ');
        let run = |same: &dyn Fn(char) -> bool| {
            text[at..range.end]
                .char_indices()
                .find(|(i, c)| !mask[at + i] || !same(*c))
                .map_or(range.end, |(i, _)| at + i)
        };
        let end = match c {
            _ if !mask[at] || c.is_whitespace() => {
                at += c.len_utf8();
                continue;
            }
            c if is_ident(c) => run(&is_ident),
            c if operator(c) => run(&operator),
            c => at + c.len_utf8(),
        };
        out.push(&text[at..end]);
        at = end;
    }
    out
}

/// What a word spelled like the handler is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// The handler's name where it is defined (or exported).
    Definition,
    /// The handler, unless something around it binds the name.
    Use,
    /// Another thing that gets the name: a parameter, a local.
    Binding,
    /// Another thing's name: a field, a member, a label.
    Other,
}

/// The starts of the top-level blocks: the lines with code in their first column (a
/// bracket that closes there is still the block's).
pub fn block_starts(text: &str, mask: &[bool]) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .filter(|&s| mask.get(s) == Some(&true) && !b" \t\r\n)]}".contains(&text.as_bytes()[s]))
        .collect()
}

/// The index after the block (of `starts`) that holds `at`.
pub fn block_of(starts: &[usize], at: usize) -> usize {
    starts.partition_point(|&s| s <= at)
}

/// For languages whose handlers are top-level functions called by their bare name:
/// the words that are the handler.  Where a top-level block binds the name itself
/// nobody can tell its uses apart without the language's scopes, so that block keeps
/// them.
pub fn bare_uses(
    starts: &[usize],
    words: Vec<Range<usize>>,
    kind: impl Fn(&Range<usize>) -> Word,
) -> Vec<Range<usize>> {
    let kinds: Vec<Word> = words.iter().map(kind).collect();
    let bound: Vec<usize> = words
        .iter()
        .zip(&kinds)
        .filter(|(_, k)| **k == Word::Binding)
        .map(|(w, _)| block_of(starts, w.start))
        .collect();
    words
        .into_iter()
        .zip(kinds)
        .filter(|(w, k)| match k {
            Word::Definition => true,
            Word::Use => !bound.contains(&block_of(starts, w.start)),
            Word::Binding | Word::Other => false,
        })
        .map(|(w, _)| w)
        .collect()
}

/// A name that is the object the handlers belong to, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receiver {
    pub name: String,
    pub scope: Range<usize>,
}

/// Whether the member named at `at` is one of a receiver (`self.` before it, but not
/// `doc.self.`).
pub fn on_receiver(
    text: &str,
    at: usize,
    receivers: &[Receiver],
    is_ident: impl Fn(char) -> bool,
) -> bool {
    let Some(object) = text[..at].trim_end().strip_suffix('.').map(str::trim_end) else {
        return false;
    };
    let before = object.trim_end_matches(&is_ident);
    let name = &object[before.len()..];
    let before = before.trim_end();
    let member = before.ends_with("::") || before.ends_with('.') && !before.ends_with("..");
    !member
        && receivers
            .iter()
            .any(|r| r.name == name && r.scope.contains(&at))
}

/// The index of the bracket that closes the one at `open`.
pub fn closing(text: &str, mask: &[bool], open: usize) -> Option<usize> {
    let mut depth = 0;
    (open..text.len()).find(|&i| {
        if mask[i] {
            match text.as_bytes()[i] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth -= 1,
                _ => return false,
            }
        }
        mask[i] && depth == 0
    })
}

/// The index of the innermost bracket open at `at`.
pub fn enclosing(text: &str, mask: &[bool], at: usize) -> Option<usize> {
    let mut depth = 0;
    (0..at).rev().find(|&i| {
        if !mask[i] {
            return false;
        }
        match text.as_bytes()[i] {
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' if depth > 0 => depth -= 1,
            b'(' | b'[' | b'{' => return true,
            _ => {}
        }
        false
    })
}

/// Whether `is` holds for the rest of the line after the word at `w`, or after any of
/// the round and square brackets that hold it (`Some((a, w)) => ...`).
pub fn followed_by(text: &str, mask: &[bool], w: &Range<usize>, is: impl Fn(&str) -> bool) -> bool {
    let (mut at, mut end) = (w.start, w.end);
    loop {
        if is(text[end..].lines().next().unwrap_or("").trim_start()) {
            return true;
        }
        let open = enclosing(text, mask, at).filter(|&i| matches!(text.as_bytes()[i], b'(' | b'['));
        match open.and_then(|open| Some((open, closing(text, mask, open)?))) {
            Some((open, close)) => (at, end) = (open, close + 1),
            None => return false,
        }
    }
}

/// The parameters of type `ty` (`name: T`, `pointers` being what may stand before the
/// type), each a receiver in its function's parameters and braces.
pub fn typed_params(
    text: &str,
    mask: &[bool],
    ty: &str,
    pointers: &[&str],
    is_ident: impl Fn(char) -> bool + Copy,
) -> Vec<Receiver> {
    whole_words(text, mask, ty, is_ident)
        .into_iter()
        .filter_map(|word| {
            if !text[word.end..].trim_start().starts_with([',', ')']) {
                return None;
            }
            let before = text[..word.start].trim_end();
            let before = pointers
                .iter()
                .find_map(|p| before.strip_suffix(p))
                .unwrap_or(before);
            let before = before.trim_end().strip_suffix(':')?.trim_end();
            let name = &before[before.trim_end_matches(is_ident).len()..];
            let open = enclosing(text, mask, word.start)?;
            let close = closing(text, mask, open)?;
            let body = (close..text.len())
                .find(|&i| mask[i] && matches!(text.as_bytes()[i], b'{' | b';'))?;
            let end = closing(text, mask, body).filter(|_| text.as_bytes()[body] == b'{')?;
            (!name.is_empty()).then(|| Receiver {
                name: name.to_string(),
                scope: open..end,
            })
        })
        .collect()
}

// ---- the main file's lists --------------------------------------------------------

/// How a language writes the lines of its main file's lists.
pub struct MainSyntax {
    /// A line comment (`#`, `//`).
    pub comment: &'static str,
    /// The module line of unit `module` (`import unit1`).
    pub module_line: fn(&str) -> String,
    /// The unit a module line names.
    pub parse_module: fn(&str) -> Option<String>,
    /// The lines that register unit `module` (form type `form`) before
    /// the forms are created; `created`: it is created at start-up.
    pub register_lines: fn(&str, &str, bool) -> Vec<String>,
    /// The line that creates the form of unit `module`.
    pub create_line: fn(&str, &str) -> String,
}

/// A unit for the main file: its module, its form's type and whether the
/// program creates it at start-up (Delphi's auto-create forms).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainUnit {
    pub module: String,
    pub form: String,
    pub auto_create: bool,
}

impl MainSyntax {
    fn marker(&self, what: &str) -> String {
        format!("{} rust-studio: {what}", self.comment)
    }

    fn find(&self, lines: &[String], what: &str, from: usize) -> Option<usize> {
        let m = self.marker(what);
        let end_of_modules = self.marker("end of modules");
        (from..lines.len()).find(|&i| {
            let t = lines[i].trim_start();
            t.starts_with(&m) && !(what == "end" && t.starts_with(&end_of_modules))
        })
    }

    /// Whether `text` has the lists.
    pub fn is_managed(&self, text: &str) -> bool {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        ["modules", "end of modules", "units", "forms", "end"]
            .iter()
            .all(|w| self.find(&lines, w, 0).is_some())
    }

    /// The lists' lines, for a new main file: the module lines, and the
    /// lines from the units marker to the end marker (indented by
    /// `indent`).
    pub fn lists(&self, units: &[MainUnit], indent: &str) -> (String, String) {
        let mut modules = format!("{}\n", self.marker("modules"));
        let mut body = format!("{indent}{}\n", self.marker("units"));
        let mut created = String::new();
        for u in units {
            modules.push_str(&format!("{}\n", (self.module_line)(&u.module)));
            for l in (self.register_lines)(&u.module, &u.form, u.auto_create) {
                body.push_str(&format!("{indent}{l}\n"));
            }
            if u.auto_create {
                created.push_str(&format!(
                    "{indent}{}\n",
                    (self.create_line)(&u.module, &u.form)
                ));
            }
        }
        modules.push_str(&format!("{}\n", self.marker("end of modules")));
        body.push_str(&format!("{indent}{} (created at start-up; the first form is the main form)\n{created}{indent}{}\n", self.marker("forms"), self.marker("end")));
        (modules, body)
    }

    /// The units listed, in order.
    pub fn modules(&self, text: &str) -> Vec<String> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let Some(a) = self.find(&lines, "modules", 0) else {
            return Vec::new();
        };
        let Some(b) = self.find(&lines, "end of modules", a + 1) else {
            return Vec::new();
        };
        lines[a + 1..b]
            .iter()
            .filter_map(|l| (self.parse_module)(l.trim()))
            .collect()
    }

    /// The modules whose forms are created at start-up, in order.
    pub fn auto_created(&self, text: &str) -> Vec<String> {
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let Some(a) = self.find(&lines, "forms", 0) else {
            return Vec::new();
        };
        let Some(b) = self.find(&lines, "end", a + 1) else {
            return Vec::new();
        };
        let modules = self.modules(text);
        lines[a + 1..b]
            .iter()
            .filter_map(|l| modules.iter().find(|m| mentions(l, m)).cloned())
            .collect()
    }

    /// `text` with `unit` added (its module, registration and creation);
    /// `first`: created before the forms (a data module).  `None` when it
    /// has no lists or already has the unit.
    pub fn add_unit(&self, text: &str, unit: &MainUnit, first: bool) -> Option<String> {
        if !self.is_managed(text) {
            return None;
        }
        let eol = eol_of(text);
        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        let mut changed = false;
        if !self.modules(text).contains(&unit.module) {
            let end = self.find(&lines, "end of modules", 0)?;
            lines.insert(end, (self.module_line)(&unit.module));
            changed = true;
        }
        let units = self.find(&lines, "units", 0)?;
        let forms = self.find(&lines, "forms", units + 1)?;
        if !lines[units + 1..forms]
            .iter()
            .any(|l| mentions(l, &unit.module))
        {
            let indent: String = lines[forms]
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect();
            let reg: Vec<String> =
                (self.register_lines)(&unit.module, &unit.form, unit.auto_create)
                    .into_iter()
                    .map(|l| format!("{indent}{l}"))
                    .collect();
            lines.splice(forms..forms, reg);
            changed = true;
        }
        let forms = self.find(&lines, "forms", 0)?;
        let end = self.find(&lines, "end", forms + 1)?;
        if unit.auto_create
            && !lines[forms + 1..end]
                .iter()
                .any(|l| mentions(l, &unit.module))
        {
            let indent: String = lines[forms]
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect();
            let at = if first { forms + 1 } else { end };
            lines.insert(
                at,
                format!("{indent}{}", (self.create_line)(&unit.module, &unit.form)),
            );
            changed = true;
        }
        changed.then(|| join_lines(&lines, eol, text))
    }

    /// `text` without unit `module` (Project > Remove from Project).
    pub fn remove_unit(&self, text: &str, module: &str) -> Option<String> {
        if !self.is_managed(text) {
            return None;
        }
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let a = self.find(&lines, "modules", 0)?;
        let units = self.find(&lines, "units", 0)?;
        let end = self.find(&lines, "end", units + 1)?;
        let modules_end = self.find(&lines, "end of modules", a + 1)?;
        let out: Vec<String> = lines
            .iter()
            .enumerate()
            .filter(|(i, l)| {
                let in_modules = *i > a
                    && *i < modules_end
                    && (self.parse_module)(l.trim()).as_deref() == Some(module);
                let in_lists = *i > units && *i < end && mentions(l, module);
                !(in_modules || in_lists)
            })
            .map(|(_, l)| l.clone())
            .collect();
        (out.len() != lines.len()).then(|| join_lines(&out, eol_of(text), text))
    }
}

/// Whether a list line is about unit `module` (`unit1.Form1...`,
/// `unit1_handlers`).
fn mentions(line: &str, module: &str) -> bool {
    let b = line.as_bytes();
    // Haskell's modules are capitalized (`Unit1.create` for the unit `unit1`).
    let capitalized = {
        let mut c = module.chars();
        c.next()
            .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
            .unwrap_or_default()
    };
    line.match_indices(module)
        .chain(
            line.match_indices(capitalized.as_str())
                .filter(|_| capitalized != module),
        )
        .any(|(i, _)| {
            let before = i == 0
                || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b'.');
            let after = b.get(i + module.len()).copied();
            before
                && (after == Some(b'.')
                    || line
                        .get(i + module.len()..)
                        .is_some_and(|r| r.starts_with("_handlers")))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_file_of_survives_a_non_ascii_unit_name() {
        assert_eq!(
            form_file_of(Path::new("/x/\u{DC}bersicht.nim")),
            Path::new("/x/\u{DC}bersicht.rfm")
        );
        assert!(mentions("\u{DC}bersicht.create()", "\u{DC}bersicht"));
    }

    #[test]
    fn a_form_file_is_read() {
        let text = "object Form1: TForm\n  Caption = 'end'\n  OnCreate = FormCreate\n  object Button1: Button\n    OnClick = button1Click\n  end\n  object StatusBar1: StatusBar\n    Panels = <\n      item\n        Text = 'p'\n      end>\n    OnClick = button1Click\n  end\n  object Edit1: Edit\n    Lines.Strings = (\n      'end'\n    )\n    OnKeyDown = Edit1KeyDown\n  end\nend\n";
        let info = parse_rfm(text);
        assert_eq!(
            (info.root.as_str(), info.root_class.as_str()),
            ("Form1", "Form")
        );
        assert_eq!(
            info.components
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["Button1", "StatusBar1", "Edit1"]
        );
        assert_eq!(info.methods.len(), 3);
        assert_eq!(
            info.methods[0].uses,
            [("Form".to_string(), "OnCreate".to_string())]
        );
        assert_eq!(
            info.methods[1].uses,
            [
                ("Button".to_string(), "OnClick".to_string()),
                ("StatusBar".to_string(), "OnClick".to_string())
            ]
        );
        assert_eq!(
            info.methods[2].uses,
            [("Edit".to_string(), "OnKeyDown".to_string())]
        );
        assert_eq!(info.classes(), ["Form", "Button", "StatusBar", "Edit"]);
        assert!(parse_rfm("inherited Form2: Form1\nend\n").inherited);
        // A string line with a multi-byte char before `=` is not an event.
        assert!(
            parse_rfm("object Form1: Form\n  Lines.Strings = (\n    'ä=b'\n    'Ö=c')\nend\n")
                .methods
                .is_empty()
        );
    }

    #[test]
    fn names_are_the_bindings() {
        assert_eq!(camel("Button1Click"), "button1Click");
        assert_eq!(camel("button1_click"), "button1Click");
        assert_eq!(camel("FormCreate"), "formCreate");
        assert_eq!(camel("button1Click"), "button1Click");
        assert_eq!(args_name("()"), None);
        assert_eq!(args_name("KeyArgs").as_deref(), Some("KeyArgs"));
        assert_eq!(
            args_name("ccl::grids::SelectCellArgs").as_deref(),
            Some("SelectCellArgs")
        );
        assert_eq!(args_name("usize").as_deref(), Some("IndexArgs"));
        assert_eq!(args_name("String").as_deref(), Some("StringArgs"));
        assert_eq!(ccl_args_of("IndexArgs"), "usize");
        assert_eq!(ccl_args_of("KeyArgs"), "KeyArgs");
        if !bound_classes().is_empty() {
            assert_eq!(class_of_type("Button"), Some("Button"));
            assert_eq!(class_of_type("ccl::spin::SpinEdit"), Some("SpinEdit"));
            assert_eq!(class_of_type("dyn Component"), None);
            assert_eq!(class_of_type("NoSuchClassAtAll"), None);
        }
    }

    fn nim_like() -> MainSyntax {
        MainSyntax {
            comment: "#",
            module_line: |m| format!("import {m}"),
            parse_module: |l| l.strip_prefix("import ").map(|m| m.trim().to_string()),
            register_lines: |m, f, _| vec![format!("{m}.{f}.registerClasses(app)")],
            create_line: |m, f| format!("discard {m}.{f}.create(app)"),
        }
    }

    #[test]
    fn the_main_file_lists_its_units() {
        let s = nim_like();
        let (modules, body) = s.lists(
            &[MainUnit {
                module: "unit1".into(),
                form: "Form1".into(),
                auto_create: true,
            }],
            "",
        );
        let text = format!("{modules}\nlet app = newApp()\n{body}app.run()\n");
        assert!(s.is_managed(&text), "{text}");
        assert_eq!(s.modules(&text), ["unit1"]);
        assert_eq!(s.auto_created(&text), ["unit1"]);
        let two = s
            .add_unit(
                &text,
                &MainUnit {
                    module: "unit2".into(),
                    form: "Form2".into(),
                    auto_create: true,
                },
                false,
            )
            .unwrap();
        assert!(
            two.contains("import unit1\nimport unit2\n# rust-studio: end of modules"),
            "{two}"
        );
        assert!(two.contains("unit1.Form1.registerClasses(app)\nunit2.Form2.registerClasses(app)\n# rust-studio: forms"), "{two}");
        assert!(two.contains("discard unit1.Form1.create(app)\ndiscard unit2.Form2.create(app)\n# rust-studio: end\n"), "{two}");
        assert_eq!(
            s.add_unit(
                &two,
                &MainUnit {
                    module: "unit2".into(),
                    form: "Form2".into(),
                    auto_create: true
                },
                false
            ),
            None,
            "once"
        );
        let dm = s
            .add_unit(
                &two,
                &MainUnit {
                    module: "datamodule1".into(),
                    form: "DataModule1".into(),
                    auto_create: true,
                },
                true,
            )
            .unwrap();
        assert_eq!(s.auto_created(&dm), ["datamodule1", "unit1", "unit2"]);
        let child = s
            .add_unit(
                &two,
                &MainUnit {
                    module: "child".into(),
                    form: "Child".into(),
                    auto_create: false,
                },
                false,
            )
            .unwrap();
        assert!(
            child.contains("child.Child.registerClasses(app)") && !child.contains("Child.create"),
            "{child}"
        );
        let rest = s.remove_unit(&two, "unit1").unwrap();
        assert!(!rest.contains("unit1"), "{rest}");
        assert_eq!(s.modules(&rest), ["unit2"]);
        // A unit whose name starts another's is its own.
        assert!(!mentions("unit10.Form10.registerClasses(app)", "unit1"));
        let crlf = text.replace('\n', "\r\n");
        assert!(
            s.add_unit(
                &crlf,
                &MainUnit {
                    module: "unit2".into(),
                    form: "Form2".into(),
                    auto_create: true
                },
                false
            )
            .unwrap()
            .contains("import unit2\r\n")
        );
        assert_eq!(
            s.add_unit(
                "echo 1\n",
                &MainUnit {
                    module: "unit2".into(),
                    form: "Form2".into(),
                    auto_create: true
                },
                false
            ),
            None
        );
    }
}
