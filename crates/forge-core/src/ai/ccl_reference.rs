//! What the assistant knows about CCL: a compact guide to writing a CCL
//! form's unit with a cheat sheet of the calls nearly every form uses (the
//! `ccl_reference` tool's `guide`), and a component class's API read from
//! CCL's own source: its properties, events and method names, with full
//! signatures only for the methods asked for, so the model does not have to
//! dig through CCL's folder and the conversation stays small.  Older
//! answers are cut to a line in later requests ([`prune_history`]): they
//! are sent again with every request otherwise.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

/// How to write a CCL GUI program in Final Forge (the tool's `guide`).
pub const GUIDE: &str = r#"# CCL GUI programs in Final Forge
Files: src/main.rs starts the app (keep its `rust-studio:` lists); src/unit1.rfm is the form (Delphi DFM syntax); src/unit1.rs is its unit.

## Workflow
1. set_form with the whole .rfm (or designer_command). Meaningful names (AddButton, AmountEdit); events name snake_case handlers: `OnClick = add_button_click`.
2. build once: Final Forge fills the unit's `ccl::form!` list and adds an empty stub per handler. Never write that list yourself.
3. read_file src/unit1.rs, fill the stubs' bodies with edit_file. Helpers go in a second plain `impl Form1 { }`; the `#[ccl::handlers] impl` holds handlers only.
4. build again and fix what fails (clippy style warnings need no fixing).

## .rfm (strings 'single quoted', 'it''s'; sets [a, b]; every object ends with `end`)
object Form1: Form
  Width = 640
  Height = 480
  Caption = 'Expenses'
  Position = poScreenCenter
  Menu = MainMenu1
  object TopPanel: Panel
    Align = alTop
    Height = 40
    BevelOuter = bvNone
    object NameEdit: Edit
      Left = 8
      Top = 8
      Width = 200
      TextHint = 'Description'
    end
    object KindCombo: ComboBox
      Left = 216
      Top = 8
      Style = csDropDownList
      Items.Strings = (
        'Food'
        'Rent'
      )
      ItemIndex = 0
    end
    object AddButton: Button
      Left = 344
      Top = 7
      Caption = '&Add'
      Default = True
      OnClick = add_button_click
    end
  end
  object Grid: StringGrid
    Align = alClient
    ColCount = 3
    FixedCols = 0
    Options = [goFixedVertLine, goFixedHorzLine, goVertLine, goHorzLine, goRowSelect]
  end
  object MainMenu1: MainMenu
    object FileMenu: MenuItem
      Caption = '&File'
      object ExitItem: MenuItem
        Caption = 'E&xit'
        ShortCut = 'Ctrl+Q'
        OnClick = exit_item_click
      end
    end
  end
  object SaveDialog1: SaveDialog
    Filter = 'CSV files (*.csv)|*.csv|All files (*.*)|*.*'
    DefaultExt = 'csv'
  end
  object Timer1: Timer
    Interval = 1000
    Enabled = False
    OnTimer = timer1_timer
  end
end

## Unit
use ccl::prelude::*;
ccl::form! { pub Form1 in "unit1.rfm" { /* kept by Final Forge */ } }
#[ccl::handlers]
impl Form1 {
    fn add_button_click(&mut self, sender: &mut Button) { ... }
    fn timer1_timer(&mut self, sender: &mut Timer) { ... }
}

## Cheat sheet (compiles as written; one accessor per statement: each borrows self)
- Text: `let s = self.NameEdit().text().trim().to_string();` `self.NameEdit().set_text("");` Label: `self.TotalLabel().set_caption(format!("Total: {:.2}", t));` Memo: append(line), text(), set_text(&str), lines().
- Any control: `self.AddButton().ctl.set_enabled(false);` and .ctl.set_visible(b), .ctl.set_caption(s), .ctl.set_hint(s), .ctl.set_bounds(x, y, w, h).
- CheckBox, RadioButton: checked(), set_checked(b).
- ComboBox, ListBox: item_index() -> i32 (-1: none), set_item_index(i), text(), items() (.count(), .get(i) -> Option<&str>), items_mut().add(s) / .delete(i) / .clear().
- StringGrid: row_count(), set_row_count(n), col_count(), set_col_count(n), cell(col, row) -> &str, set_cell(col, row, s), row() (the selected row), delete_row(r), set_col_width(col, px). Row 0 is the header when FixedRows = 1.
- Timer: `self.Timer1().set_enabled(true);` set_interval(ms); its OnTimer handler runs on each tick.
- Message: `self.show_message("Saved.");` Question: `if self.message_dlg("Title", "Delete it?", MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No])) == ModalResult::Yes { }` Input: `let mut name = String::new(); if input_query(self, "Rename", "New name:", &mut name) { }`
- File dialog (OpenDialog the same):
  let d = self.controls().SaveDialog1;
  if self.with_taken_as::<SaveDialog, _>(d, |app, x| x.execute(app)).unwrap_or(false) {
      let path = std::path::PathBuf::from(self.SaveDialog1().file_name());
      if let Err(e) = std::fs::write(&path, text) { self.show_message(&format!("Could not save {}: {e}", path.display())); }
  }
- Close the form (Exit): `let form = self.controls().form; self.close_form(form);`
- State across handlers: `thread_local! { static ITEMS: std::cell::RefCell<Vec<Item>> = const { std::cell::RefCell::new(Vec::new()) }; }` then `ITEMS.with_borrow_mut(|v| v.push(item));` `let n = ITEMS.with_borrow(|v| v.len());`
- Numbers: `s.parse::<f64>()` and check the Err (show_message, no panic); money: `format!("{:.2}", x)`.

More: ccl_reference with a class name lists its properties, events and method names; add methods="name1,name2" (or a prefix such as "set_") for their signatures. Use these rather than probe code or searching CCL's source.
"#;

/// How to write a CCL GUI program in an OCaml (dune) project (the tool's
/// `guide` there): the form is the same `.rfm`; the unit's code is not Rust.
pub const OCAML_GUIDE: &str = r#"# CCL GUI programs in Final Forge: OCaml (dune)
Files: bin/unit1.rfm is the form (same Delphi DFM syntax as for Rust: 'single quoted' strings, sets [a, b], every object ends with `end`); bin/unit1.ml holds your handlers; bin/unit1_form.ml is GENERATED by build (the record of the form's controls and register_classes: read it, never edit it); bin/main.ml keeps its managed lists.

## Workflow
1. Design the form: set_form with the whole .rfm, or designer_command. Event properties name handlers: `OnClick = add_button_click`. edit_file works on the .rfm too. Meaningful control names.
2. build once: Final Forge regenerates unit1_form.ml and adds an empty handler stub per event to unit1.ml. Read both files after it.
3. Fill the stubs in unit1.ml; the pattern is
   let add_button_click (self : Unit1_form.t) (_sender : Ccl.Button.t) = ...
   let () = Unit1_form.on "add_button_click" (fun self ev -> add_button_click self (Ccl.Button.of_component (Ccl.Event.sender ev)))
4. build and fix. dune stops at the first unbound name or missing label in a file, so every error costs a round: before writing code, ask ccl_reference topic <Class> methods="a,b" (or a prefix like set_) for each function you plan to call. Use only what it lists.

## Calls differ from Rust (the Rust guide does not apply)
- Functions take the control first and use labeled arguments: `Ccl.Memo.append m ~line:"text"`, `Ccl.PageControl.select_page_index pc ~index:2`. Typed property getters and setters are `name` / `set_name`.
- No `app` argument. A Rust method may not exist in OCaml (Memo has no set_text: use clear, then append ~line). If ccl_reference does not list it, it does not exist: use another listed function or set the property in the .rfm.
- A name that is not a function may be an event or property: the ccl_reference answer says so (OnClick, OnNav are .rfm events; Leading, Subtitle .rfm properties).
- Unused values are errors in dune's dev profile (warning 32): do not leave helpers unused.
"#;

/// Requests keep `ccl_reference`'s answers in full for this many user
/// turns; older ones are a line ([`prune_history`]).
pub const KEEP_TURNS: usize = 3;

/// Most method names a class's answer lists.
const NAMES_MAX: usize = 220;
/// Most methods `methods=` details at once.
const DETAILS_MAX: usize = 40;

/// A class's API, compact: the published properties and events (`(name,
/// default)` from the class registry, given by the caller) and the names
/// of the Rust methods found in CCL's source under `ccl_src`, a getter and
/// its setter together (`caption/set_caption`).  [`method_details`] gives
/// signatures.
pub fn class_api(
    ccl_src: &Path,
    class: &str,
    props: &[(String, String)],
    events: &[String],
) -> String {
    class_api_from(
        &methods_of(ccl_src, class),
        Lang::Rust,
        class,
        props,
        events,
    )
}

/// Which language's calls an answer lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Rust,
    OCaml,
}

/// [`class_api`] for methods already found (`methods_of` for Rust,
/// `ocaml_methods_of` for the OCaml bindings).
pub fn class_api_from(
    methods: &[(String, String)],
    lang: Lang,
    class: &str,
    props: &[(String, String)],
    events: &[String],
) -> String {
    let mut out = format!("# {class}\n");
    if !props.is_empty() {
        out.push_str("\n## Properties (.rfm, with defaults)\n");
        let line: Vec<String> = props
            .iter()
            .map(|(n, d)| {
                if d.is_empty() {
                    n.clone()
                } else {
                    format!("{n} = {d}")
                }
            })
            .collect();
        out.push_str(&line.join("; "));
        out.push('\n');
    }
    if !events.is_empty() {
        out.push_str("\n## Events (.rfm: OnClick = my_handler; build adds the stub)\n");
        out.push_str(&events.join(", "));
        out.push('\n');
    }
    if methods.is_empty() {
        match lang {
            Lang::Rust => out.push_str("\n(No Rust methods found in CCL's source for this class: its properties above are set in the .rfm.)\n"),
            Lang::OCaml => out.push_str("\n(No functions found in the OCaml bindings for this class: its properties above are set in the .rfm.)\n"),
        }
    } else {
        match lang {
            Lang::Rust => out.push_str(&format!("\n## Rust methods: self.Name().method(...); for signatures ask ccl_reference topic {class} with methods=\"a,b\" or a prefix (\"set_\")\n")),
            Lang::OCaml => out.push_str(&format!("\n## OCaml functions of Ccl.{class}: Ccl.{class}.name component ~label:value (labels are part of the call; ask ccl_reference topic {class} with methods=\"a,b\" or a prefix (\"set_\") for the exact signatures; a property has `name` and `set_name`)\n")),
        }
        let names = grouped_names(methods);
        let shown: Vec<&str> = names.iter().take(NAMES_MAX).map(String::as_str).collect();
        out.push_str(&shown.join(", "));
        if names.len() > NAMES_MAX {
            out.push_str(&format!(" ({} more)", names.len() - NAMES_MAX));
        }
        out.push('\n');
    }
    match lang {
        Lang::Rust => out.push_str("\nEvery control also has Left, Top, Width, Height, Align, Anchors, Visible, Enabled, Hint, TabOrder and the mouse, key, enter/exit events; in code they are on `.ctl` (set_enabled, set_visible, set_caption, set_bounds, set_hint).\n"),
        Lang::OCaml => out.push_str("\nEvery control also has Left, Top, Width, Height, Align, Anchors, Visible, Enabled, Hint, TabOrder and the mouse, key, enter/exit events as properties (in code: the module's typed `left`/`set_left`... functions, `on_` binders for events).\n"),
    }
    out
}

/// The full signatures and first doc lines of `class`'s methods named in
/// `wanted` (comma separated; a name, or a prefix when no method has that
/// exact name: `set_` gives every setter).
pub fn method_details(ccl_src: &Path, class: &str, wanted: &str) -> String {
    details_from(&methods_of(ccl_src, class), class, wanted)
}

/// [`method_details`] for methods already found.
pub fn details_from(methods: &[(String, String)], class: &str, wanted: &str) -> String {
    let items: Vec<&str> = wanted
        .split(',')
        .map(|w| {
            w.trim()
                .trim_end_matches('*')
                .trim_start_matches("fn ")
                .trim_start_matches("let ")
        })
        .filter(|w| !w.is_empty())
        .collect();
    let exact = |w: &str| methods.iter().any(|(s, _)| method_name(s) == w);
    let picked: Vec<&(String, String)> = methods
        .iter()
        .filter(|(s, _)| {
            items
                .iter()
                .any(|w| method_name(s) == *w || (!exact(w) && method_name(s).starts_with(w)))
        })
        .collect();
    if picked.is_empty() {
        return format!(
            "No method of {class} matches {wanted} (ccl_reference topic {class} lists its method names)."
        );
    }
    let mut out = format!("# {class}: methods\n");
    for (sig, doc) in picked.iter().take(DETAILS_MAX) {
        if doc.is_empty() {
            out.push_str(&format!("{sig}\n"));
        } else {
            out.push_str(&format!("{sig}  // {doc}\n"));
        }
    }
    if picked.len() > DETAILS_MAX {
        out.push_str(&format!(
            "({} more: ask for fewer)\n",
            picked.len() - DETAILS_MAX
        ));
    }
    out
}

/// The instance functions of an OCaml binding module (`<dir>/<Class>.ml`,
/// generated from CCL's reflection): `let append (x : t) ~(line : string) :
/// unit =` as `(signature, doc)`.  What does not take the object (`find`,
/// the `*_to_string` helpers) is left out.  These are the names and labels
/// the compiler checks, which the Rust methods do not match (no `app`
/// argument, labeled arguments, some methods missing).
pub fn ocaml_methods_of(bindings: &Path, class: &str) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(bindings.join(format!("{class}.ml"))) else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = Vec::new();
    let mut doc = String::new();
    for l in text.lines() {
        let t = l.trim_end();
        if let Some(d) = t.strip_prefix("(** ") {
            doc = d.trim_end_matches("*)").trim().to_string();
            continue;
        }
        if let Some(rest) = t.strip_prefix("let ") {
            let sig = rest
                .split(" = ")
                .next()
                .unwrap_or(rest)
                .trim_end_matches(" =")
                .trim();
            if sig.contains("(x : t)") && !out.iter().any(|(s, _)| s[4..] == *sig) {
                out.push((format!("let {sig}"), doc.chars().take(100).collect()));
            }
            doc.clear();
        }
    }
    out
}

/// The longest run of characters two lowercase strings share.
fn longest_common_run(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut best = 0;
    let mut prev = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        let mut cur = vec![0usize; b.len() + 1];
        for j in 1..=b.len() {
            if a[i - 1] == b[j - 1] {
                cur[j] = prev[j - 1] + 1;
                best = best.max(cur[j]);
            }
        }
        prev = cur;
    }
    best
}

/// Up to `n` of `candidates` that look most like `query` (they share a run
/// of letters that is long enough for their size, ignoring case), the closest first: what to
/// offer when a name does not exist.
pub fn nearest(query: &str, candidates: &[String], n: usize) -> Vec<String> {
    let q = query.to_lowercase();
    // A run of three letters must be half of the candidate's name (or five letters long): "wer" in "NavigationDrawer" is noise.
    let mut scored: Vec<(usize, &String)> = candidates
        .iter()
        .map(|c| (longest_common_run(&q, &c.to_lowercase()), c))
        .filter(|(s, c)| *s >= 3usize.min(q.len()) && (*s * 2 >= c.chars().count() || *s >= 5))
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(a.1.len().cmp(&b.1.len()))
            .then(a.1.cmp(b.1))
    });
    scored.into_iter().take(n).map(|(_, c)| c.clone()).collect()
}

/// What to say after `methods=` found nothing: a name that is an event or
/// a property (`OnNav`, `set_leading`) is said to be one and how to set it,
/// any other is matched against the class's names.
pub fn miss_hint(
    class: &str,
    wanted: &str,
    props: &[(String, String)],
    events: &[String],
    methods: &[(String, String)],
) -> String {
    let norm = |s: &str| s.to_lowercase().replace('_', "");
    let mut lines = Vec::new();
    for w in wanted.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let full = norm(w);
        let bare = full
            .strip_prefix("set")
            .or_else(|| full.strip_prefix("get"))
            .filter(|k| !k.is_empty())
            .unwrap_or(&full)
            .to_string();
        let keys = [full.clone(), bare];
        if let Some(e) = events.iter().find(|e| {
            keys.iter()
                .any(|k| norm(e) == *k || norm(e) == format!("on{k}"))
        }) {
            lines.push(format!("{w}: {e} is an event of {class}, not a method. Set `{e} = my_handler` in the .rfm (designer_command: select the control, then handler {e}); build adds the stub."));
        } else if let Some((p, _)) = props
            .iter()
            .find(|(p, _)| keys.iter().any(|k| norm(p) == *k))
        {
            lines.push(format!("{w}: {p} is a property of {class}. Set it in the .rfm (`{p} = ...`) or with designer_command `set {p} <value>`."));
        } else {
            let mut names: Vec<String> = methods
                .iter()
                .map(|(s, _)| method_name(s).to_string())
                .collect();
            names.extend(props.iter().map(|(p, _)| p.clone()));
            names.extend(events.iter().cloned());
            let near = nearest(w, &names, 8);
            if near.is_empty() {
                lines.push(format!(
                    "{w}: nothing of {class} is named like it (events: {}).",
                    events
                        .iter()
                        .take(12)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            } else {
                lines.push(format!(
                    "{w}: nearest names of {class}: {}.",
                    near.join(", ")
                ));
            }
        }
    }
    lines.join("\n")
}

/// A signature's method name (`fn set_cell(...)` is `set_cell`).
fn method_name(sig: &str) -> &str {
    let rest = sig
        .strip_prefix("fn ")
        .or_else(|| sig.strip_prefix("let "))
        .unwrap_or(sig);
    let end = rest.find(['(', '<']).unwrap_or(rest.len());
    rest[..end].trim()
}

/// The methods' names, each once, a getter and its setter together
/// (`caption/set_caption`), in the source's order.
fn grouped_names(methods: &[(String, String)]) -> Vec<String> {
    let mut names: Vec<&str> = Vec::new();
    for (s, _) in methods {
        let n = method_name(s);
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let mut out = Vec::new();
    for n in &names {
        if let Some(getter) = n.strip_prefix("set_")
            && names.contains(&getter)
        {
            continue;
        }
        let setter = format!("set_{n}");
        if names.contains(&setter.as_str()) {
            out.push(format!("{n}/{setter}"));
        } else {
            out.push(n.to_string());
        }
    }
    out
}

/// `messages` for a request: `ccl_reference` answers older than the last
/// `keep_turns` user turns cut to a line (the model asks again when it
/// needs one).  The current turn's answers are never touched.
pub fn prune_history(messages: &[Value], keep_turns: usize) -> Vec<Value> {
    let users: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.get("role").and_then(Value::as_str) == Some("user"))
        .map(|(i, _)| i)
        .collect();
    let Some(&cut) = keep_turns
        .checked_sub(1)
        .and_then(|k| users.iter().rev().nth(k))
    else {
        return messages.to_vec();
    };
    // Each call's topic, by its id.
    let mut topics: BTreeMap<String, String> = BTreeMap::new();
    for m in &messages[..cut] {
        for c in m
            .get("tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if c.pointer("/function/name").and_then(Value::as_str) != Some("ccl_reference") {
                continue;
            }
            let args = c.pointer("/function/arguments").map(|a| match a.as_str() {
                Some(s) => serde_json::from_str::<Value>(s).unwrap_or(Value::Null),
                None => a.clone(),
            });
            let topic = args
                .as_ref()
                .and_then(|a| a.get("topic"))
                .and_then(Value::as_str)
                .unwrap_or("guide")
                .to_string();
            let detail = args
                .as_ref()
                .and_then(|a| a.get("methods"))
                .and_then(Value::as_str)
                .map(|m| format!(" methods={m}"))
                .unwrap_or_default();
            if let Some(id) = c.get("id").and_then(Value::as_str) {
                topics.insert(id.to_string(), format!("{topic}{detail}"));
            }
        }
    }
    messages
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let old_answer = i < cut
                && m.get("role").and_then(Value::as_str) == Some("tool")
                && m.get("name").and_then(Value::as_str) == Some("ccl_reference");
            if !old_answer {
                return m.clone();
            }
            let topic = m
                .get("tool_call_id")
                .and_then(Value::as_str)
                .and_then(|id| topics.get(id))
                .cloned()
                .unwrap_or_else(|| "guide".into());
            let mut m = m.clone();
            m["content"] = Value::String(format!(
                "[ccl_reference {topic}: shown earlier; call again if needed]"
            ));
            m
        })
        .collect()
}

/// Source files: each path and its text.
type Sources = std::sync::Arc<Vec<(PathBuf, String)>>;

/// CCL's `.rs` files, read once per process.
fn sources(ccl_src: &Path) -> Sources {
    static CACHE: OnceLock<Mutex<BTreeMap<PathBuf, Sources>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(s) = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(ccl_src)
    {
        return s.clone();
    }
    let mut files = Vec::new();
    let mut stack = vec![ccl_src.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs")
                && let Ok(t) = std::fs::read_to_string(&p)
            {
                files.push((p, t));
            }
        }
    }
    let s = std::sync::Arc::new(files);
    cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(ccl_src.to_path_buf(), s.clone());
    s
}

/// `pub fn` signatures of the inherent impls of `class` (and of the type
/// it is an alias of): `(signature, first doc line)`, without duplicates.
pub fn methods_of(ccl_src: &Path, class: &str) -> Vec<(String, String)> {
    let files = sources(ccl_src);
    let mut names = vec![class.to_string()];
    // `pub type StringGrid = CustomGrid<StringCells>;`
    let alias = format!("pub type {class} = ");
    for (_, t) in files.iter() {
        for l in t.lines() {
            if let Some(rest) = l.trim().strip_prefix(&alias) {
                let base: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if !base.is_empty() && !names.contains(&base) {
                    names.push(base);
                }
            }
        }
    }
    let mut out: Vec<(String, String)> = Vec::new();
    for (_, t) in files.iter() {
        let lines: Vec<&str> = t.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let l = lines[i];
            if is_inherent_impl_of(l, &names) {
                // The block: until the closing brace at column 0.
                let mut j = i + 1;
                let mut doc = String::new();
                while j < lines.len() && !lines[j].starts_with('}') {
                    let s = lines[j].trim_start();
                    let indent = lines[j].len() - s.len();
                    if indent == 4 {
                        if let Some(d) = s.strip_prefix("///") {
                            if doc.is_empty() {
                                doc = d.trim().to_string();
                            }
                        } else if s.starts_with("pub fn ") {
                            let mut sig = s.to_string();
                            let mut k = j;
                            while !sig.contains('{')
                                && !sig.contains(" where")
                                && !sig.ends_with(';')
                                && k + 1 < lines.len()
                                && k < j + 8
                            {
                                k += 1;
                                sig.push(' ');
                                sig.push_str(lines[k].trim());
                            }
                            let sig = sig
                                .split(" where")
                                .next()
                                .unwrap_or_default()
                                .split('{')
                                .next()
                                .unwrap_or_default()
                                .trim()
                                .trim_end_matches(';')
                                .to_string();
                            let sig = sig.strip_prefix("pub ").unwrap_or(&sig).to_string();
                            if !sig.contains("fn __") && !out.iter().any(|(s, _)| *s == sig) {
                                out.push((sig, doc.chars().take(100).collect()));
                            }
                            doc.clear();
                        } else if !s.starts_with("#[") {
                            doc.clear();
                        }
                    }
                    j += 1;
                }
                i = j;
            }
            i += 1;
        }
    }
    out
}

fn is_inherent_impl_of(line: &str, names: &[String]) -> bool {
    let Some(rest) = line.strip_prefix("impl") else {
        return false;
    };
    // The header may go on (`impl<K: GridKind> CustomGrid<K>` with its
    // `where` and `{` below): only a one-line empty impl is not a block.
    let t = line.trim_end();
    if !(rest.starts_with(' ') || rest.starts_with('<'))
        || line.contains(" for ")
        || t.contains(';')
        || t.ends_with('}')
    {
        return false;
    }
    // Skip the impl's generics.
    let rest = if rest.starts_with('<') {
        let mut depth = 0;
        let mut at = rest.len();
        for (k, c) in rest.char_indices() {
            match c {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        at = k + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        &rest[at..]
    } else {
        rest
    };
    let ty: String = rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    names.contains(&ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn methods_come_from_inherent_impls_and_aliases() {
        let d = std::env::temp_dir().join(format!("rs_ai_cclref_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("grids")).unwrap();
        std::fs::write(
            d.join("grids/mod.rs"),
            "pub type StringGrid = CustomGrid<StringCells>;\n\nimpl<C: Cells> CustomGrid<C>\nwhere\n    CustomGrid<C>: Control,\n{\n    /// The number of rows.\n    pub fn row_count(&self) -> usize {\n        1\n    }\n    /// Sets the number of rows.\n    pub fn set_row_count(&mut self, n: usize) {\n    }\n    fn private(&self) {}\n    pub fn set_cell(\n        &mut self,\n        col: usize,\n        row: usize,\n        text: &str,\n    ) {\n    }\n}\n\nimpl Component for StringGrid {}\nimpl CustomGrid<C> {}\n",
        )
        .unwrap();
        let m = methods_of(&d, "StringGrid");
        assert_eq!(
            m[0],
            (
                "fn row_count(&self) -> usize".to_string(),
                "The number of rows.".to_string()
            )
        );
        assert!(
            m[2].0.starts_with("fn set_cell( &mut self, col: usize"),
            "{m:?}"
        );
        assert_eq!(m.len(), 3);
        // The class's answer: names only, a getter with its setter.
        let api = class_api(
            &d,
            "StringGrid",
            &[("ColCount".into(), "5".into())],
            &["OnSelectCell".into()],
        );
        assert!(
            api.contains("ColCount = 5") && api.contains("OnSelectCell"),
            "{api}"
        );
        assert!(api.contains("row_count/set_row_count, set_cell\n"), "{api}");
        assert!(
            !api.contains("&mut self") && !api.contains("The number of rows"),
            "no signatures or docs: {api}"
        );
        // methods=: full signatures, by name or prefix.
        let one = method_details(&d, "StringGrid", "set_cell");
        assert!(
            one.contains("fn set_cell( &mut self, col: usize, row: usize, text: &str, )")
                && !one.contains("row_count"),
            "{one}"
        );
        let setters = method_details(&d, "StringGrid", "set_");
        assert!(
            setters.contains("fn set_row_count(&mut self, n: usize)  // Sets the number of rows.")
                && setters.contains("fn set_cell("),
            "{setters}"
        );
        assert!(
            method_details(&d, "StringGrid", "nope")
                .starts_with("No method of StringGrid matches nope")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The guide and real classes' answers stay small (they are sent again
    /// with every request while they are recent).
    #[test]
    fn guide_stays_under_its_byte_budget() {
        assert!(GUIDE.len() < 5_200, "the guide is {} bytes", GUIDE.len());
        for (class, max) in [("Form", 4_000), ("StringGrid", 4_000), ("Edit", 2_500)] {
            let api = class_api(&ccl_src(), class, &[], &[]);
            assert!(
                api.len() < max,
                "{class}'s answer is {} bytes:\n{api}",
                api.len()
            );
            assert!(!api.contains("app: &mut App"), "{class}: names only");
        }
    }

    #[test]
    fn guide_mentions_every_required_api_phrase() {
        for must in [
            "set_form",
            "build once",
            "self.controls().form",
            "input_query(self",
            "with_taken_as::<SaveDialog",
            "thread_local!",
            "set_cell(col, row, s)",
            "methods=",
            "Timer1",
        ] {
            assert!(GUIDE.contains(must), "the guide says {must}");
        }
    }

    #[test]
    fn method_details_of_a_real_class_give_the_signature() {
        let grid = method_details(&ccl_src(), "StringGrid", "set_cell,row_count");
        assert!(
            grid.contains("fn set_cell(&mut self, col: usize, row: usize"),
            "{grid}"
        );
    }

    fn ccl_src() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("crates")
            .join("ccl")
            .join("src")
    }

    #[test]
    fn a_miss_says_when_the_name_is_an_event_or_a_property_and_offers_the_nearest() {
        let props = vec![
            ("Subtitle".to_string(), String::new()),
            ("Leading".to_string(), String::new()),
            ("NavIcon".to_string(), "menu".to_string()),
        ];
        let events = vec![
            "OnClick".to_string(),
            "OnNav".to_string(),
            "OnAction".to_string(),
        ];
        let methods = vec![
            ("fn actions(&self) -> usize".to_string(), String::new()),
            (
                "fn set_actions(&mut self, n: usize)".to_string(),
                String::new(),
            ),
        ];
        let h = miss_hint(
            "MdAppBar",
            "OnNav,set_leading,navigate,zzz",
            &props,
            &events,
            &methods,
        );
        assert!(
            h.contains("OnNav: OnNav is an event of MdAppBar, not a method")
                && h.contains("OnNav = my_handler"),
            "{h}"
        );
        assert!(
            h.contains("set_leading: Leading is a property of MdAppBar"),
            "{h}"
        );
        assert!(
            h.contains("navigate: nearest names of MdAppBar: ") && h.contains("OnNav"),
            "{h}"
        );
        assert!(
            h.contains("zzz: nothing of MdAppBar is named like it"),
            "{h}"
        );
        // Class names: a close one is offered, an unrelated one is not.
        let classes: Vec<String> = ["MdAppBar", "MdListTile", "NavigationDrawer", "Edit"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            nearest("MdDrawer", &classes, 3),
            vec!["NavigationDrawer".to_string()]
        );
        assert!(nearest("Qwerty", &classes, 3).is_empty());
    }

    #[test]
    fn ocaml_bindings_give_the_real_names_and_labels() {
        let d = std::env::temp_dir().join(format!("rs_ai_mlref_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("Memo.ml"),
            "let find (owner : App.component) name : t = { base = App.find owner name }\nlet align_to_string : align -> string = function\n  | AlNone -> \"alNone\"\n(** Adds a line. *)\nlet append (x : t) ~(line : string) : unit =\n  ()\nlet set_text_hint (x : t) (v : string) = App.set_str x.base \"TextHint\" v\n",
        )
        .unwrap();
        let m = ocaml_methods_of(&d, "Memo");
        assert_eq!(m.len(), 2, "{m:?}");
        assert_eq!(
            m[0],
            (
                "let append (x : t) ~(line : string) : unit".to_string(),
                "Adds a line.".to_string()
            )
        );
        assert!(
            m[1].0.starts_with("let set_text_hint (x : t) (v : string)"),
            "{m:?}"
        );
        let one = details_from(&m, "Memo", "append");
        assert!(
            one.contains("~(line : string)") && !one.contains("set_text_hint"),
            "{one}"
        );
        let api = class_api_from(&m, Lang::OCaml, "Memo", &[], &[]);
        assert!(
            api.contains("OCaml functions of Ccl.Memo")
                && api.contains("append")
                && !api.contains("self.Name()"),
            "{api}"
        );
        assert!(ocaml_methods_of(&d, "Nope").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The facts a session learned from four failed builds, from the real bindings.
    #[test]
    #[ignore = "needs bindings/ocaml/ccl (the OCaml bindings of the repository)"]
    fn ocaml_bindings_in_the_repository_resolve_memo_and_pagecontrol_methods() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("bindings")
            .join("ocaml")
            .join("ccl");
        assert!(dir.is_dir(), "bindings/ocaml/ccl is missing");
        let memo = ocaml_methods_of(&dir, "Memo");
        assert!(
            memo.iter()
                .any(|(s, _)| s.starts_with("let append (x : t) ~(line : string)")),
            "{memo:?}"
        );
        assert!(
            !memo.iter().any(|(s, _)| method_name(s) == "set_text"),
            "Memo has no set_text in OCaml"
        );
        let pages = ocaml_methods_of(&dir, "PageControl");
        assert!(
            pages
                .iter()
                .any(|(s, _)| s.starts_with("let select_page_index (x : t) ~(index : int)")),
            "{pages:?}"
        );
        assert!(
            details_from(&pages, "PageControl", "set_active")
                .starts_with("No method of PageControl matches set_active")
        );
    }

    #[test]
    fn ocaml_guide_stays_under_its_byte_budget_and_names_the_ocaml_specific_calls() {
        assert!(OCAML_GUIDE.len() < 3_600, "{} bytes", OCAML_GUIDE.len());
        for must in [
            "unit1_form.ml",
            "~line:",
            "~index:",
            "Unit1_form.on",
            "methods=",
            "set_form",
        ] {
            assert!(OCAML_GUIDE.contains(must), "the OCaml guide says {must}");
        }
        assert!(
            !OCAML_GUIDE.contains("self.controls()"),
            "no Rust calls in the OCaml guide"
        );
    }

    #[test]
    fn old_reference_answers_are_cut_to_a_line() {
        use serde_json::json;
        let call = |id: &str, topic: &str| json!({"role": "assistant", "content": "", "tool_calls": [{"id": id, "type": "function", "function": {"name": "ccl_reference", "arguments": format!("{{\"topic\":\"{topic}\"}}")}}]});
        let answer = |id: &str, text: &str| json!({"role": "tool", "tool_call_id": id, "name": "ccl_reference", "content": text});
        let messages = vec![
            json!({"role": "system", "content": "sys"}),
            json!({"role": "user", "content": "make an app"}),
            call("a", "guide"),
            answer("a", "THE WHOLE GUIDE"),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "r", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"src/unit1.rs\"}"}}]}),
            json!({"role": "tool", "tool_call_id": "r", "name": "read_file", "content": "fn main() {}"}),
            json!({"role": "user", "content": "add a grid"}),
            call("b", "StringGrid"),
            answer("b", "GRID API"),
            json!({"role": "user", "content": "now a menu"}),
            json!({"role": "user", "content": "and a timer"}),
            call("c", "Timer"),
            answer("c", "TIMER API"),
        ];
        let out = prune_history(&messages, 3);
        assert_eq!(out.len(), messages.len());
        assert_eq!(
            out[3]["content"],
            "[ccl_reference guide: shown earlier; call again if needed]"
        );
        assert_eq!(
            out[5]["content"], "fn main() {}",
            "other tools' answers are kept"
        );
        assert_eq!(
            out[8]["content"], "GRID API",
            "within the last three user turns"
        );
        assert_eq!(out[12]["content"], "TIMER API", "the current turn");
        assert_eq!(out[2], messages[2], "the calls themselves are kept");
        // Fewer turns than kept: nothing changes.
        assert_eq!(prune_history(&messages[..9], 3), messages[..9].to_vec());
    }
}
