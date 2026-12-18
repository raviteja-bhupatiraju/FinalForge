//! The code side of a designed form, edited in an external editor (VS Code
//! by default).
//!
//! Delphi keeps a unit (`Unit1.pas`) next to the form (`Unit1.dfm`) and
//! writes an empty method when an event is double clicked.  CCL does the
//! same with a Rust file next to the `.rfm`: `unit1.rfm` → `unit1.rs`.  The
//! file holds one function per handler and a `register` function that adds
//! them to the application's method table under the names the `.rfm` uses,
//! so loading the form binds them:
//!
//! ```ignore
//! mod unit1;
//! unit1::register(&mut app.methods);
//! let form = ccl::rfm::load(&mut app, include_str!("unit1.rfm"))?;
//! ```
//!
//! The IDE only ever adds to the file (a stub and its registration line);
//! everything else in it is the programmer's.

use crate::designer::codegen::{
    ccl_crate_dir, ccl_path, features_for_form, icon_registration_line, package_name,
    project_icons, seed_cargo_lock, unit_module,
};
use crate::designer::project::Unit;
use std::path::{Path, PathBuf};

use crate::lang::forms::{self, Receiver, Word};
use crate::lang::same_file;

/// The line in `register` before which new registrations are inserted.
pub const MARKER: &str = "// rust-studio: new handlers are registered above this line";
/// The marker in units written before the IDE was named Final Forge.
const OLD_MARKER: &str = "// ccl-ide: new handlers are registered above this line";

/// `unit1.rfm` → `unit1.rs`.
pub fn companion_path(rfm: &Path) -> PathBuf {
    rfm.with_extension("rs")
}

/// `Button1Click` → `button1_click`.
pub fn handler_fn_name(method: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = method.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        if ch.is_ascii_uppercase() {
            let prev_lower =
                i > 0 && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit());
            let next_lower = chars.get(i + 1).is_some_and(|c| c.is_ascii_lowercase());
            if i > 0 && (prev_lower || (next_lower && chars[i - 1].is_ascii_uppercase())) {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else if ch.is_ascii_alphanumeric() || *ch == '_' {
            out.push(*ch);
        }
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    if out.is_empty() || RUST_KEYWORDS.contains(&out.as_str()) {
        out.push('_');
    }
    out
}

const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use",
    "where", "while", "abstract", "become", "box", "do", "final", "macro", "override", "priv",
    "try", "typeof", "unsized", "virtual", "yield", "gen",
];

/// The argument type of event `event` of class `class`: the type a trial
/// handler binds with on a fresh instance (the check the `.rfm` loader
/// makes), else a guess from the event's name.
pub fn event_args_type_for(app: &ccl::App, class: &str, event: &str) -> &'static str {
    // A user component's exposed event is its inner component's.
    if let Some((inner_class, inner_event)) = ccl::frames::exposed_event(class, event) {
        return event_args_type_for(app, &inner_class, &inner_event);
    }
    if !event.contains('.')
        && let Some(mut c) = app.classes.construct(class)
        && let Some(t) = ccl::event::args_type_of(c.as_mut(), event)
    {
        return t;
    }
    if let Some(t) = crate::designer::packages::event_args(class, event) {
        return t;
    }
    event_args_type(event)
}

/// The argument type of a handler for event `event` (`OnClick`, ...),
/// guessed from its name; [`event_args_type_for`] knows the class.
pub fn event_args_type(event: &str) -> &'static str {
    match event.rsplit('.').next().unwrap_or(event) {
        "OnMouseDown" | "OnMouseUp" => "MouseArgs",
        "OnMouseMove" => "MouseMoveArgs",
        "OnMouseWheel" => "MouseWheelArgs",
        "OnKeyDown" | "OnKeyUp" => "KeyArgs",
        "OnKeyPress" => "KeyPressArgs",
        "OnCloseQuery" => "CloseQueryArgs",
        "OnClose" => "CloseArgs",
        "OnSelectCell" => "ccl::grids::SelectCellArgs",
        "OnSetEditText" => "ccl::grids::SetEditTextArgs",
        "OnChanging" => "ccl::comctrls::TabChangingArgs",
        "OnCloseTab" => "ccl::comctrls::TabCloseArgs",
        "OnExpanding" | "OnCollapsing" => "ccl::comctrls::TreeExpandArgs",
        // Paint-time events (`ccl::ownerdraw`).
        "OnPaint" => "PaintArgs",
        "OnDrawItem" => "DrawItemArgs",
        "OnMeasureItem" => "MeasureItemArgs",
        "OnDrawCell" => "DrawCellArgs",
        _ => "()",
    }
}

/// The text of a new, empty code file for `form` saved as `rfm`.
pub fn new_file(form: &str, rfm: &str) -> String {
    let name = Path::new(rfm)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    template(form, &name)
}

fn template(form: &str, rfm_name: &str) -> String {
    let name = form_struct_for(form);
    format!(
        "//! Event handlers of {form} ({rfm_name}).\n\
         //!\n\
         //! Final Forge adds a method here when you double-click an event;\n\
         //! the rest of the file is yours.  `#[ccl::handlers]` registers the\n\
         //! methods under the names the `.rfm` uses (`register(&mut\n\
         //! app.methods)`, before loading the form).\n\
         \n\
         #![allow(unused_variables, unused_imports)]\n\
         \n\
         use ccl::prelude::*;\n\
         \n\
         ccl::form! {{\n\
         \x20   pub {name} in \"{rfm_name}\" {{}}\n\
         }}\n\
         \n\
         #[ccl::handlers]\n\
         impl {name} {{\n\
         }}\n"
    )
}

/// `button1_click` as the name `#[ccl::handlers]` registers it under
/// (`Button1Click`).
pub fn method_name_of(function: &str) -> String {
    function
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect()
}

/// The braces of the unit's `#[ccl::handlers] impl ... { }` block.
fn handlers_block(text: &str) -> Option<(usize, usize)> {
    let code = code_mask(text);
    let at = text
        .match_indices("#[ccl::handlers]")
        .map(|(i, _)| i)
        .find(|&i| code[i])?;
    let open = (at..text.len()).find(|&i| code[i] && text.as_bytes()[i] == b'{')?;
    let mut depth = 0;
    for (i, b) in text.bytes().enumerate().skip(open) {
        if !code[i] {
            continue;
        }
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open, i));
                }
            }
            _ => {}
        }
    }
    None
}

/// The handler methods of the `#[ccl::handlers]` block: each `fn
/// name(&mut self ...)` at its top level, and each paint-time `fn
/// name(&self ...)` taking the canvas, under the name it registers (its
/// `#[handler("...")]`, else its name in PascalCase).
fn method_registrations(text: &str) -> Vec<Registration> {
    let Some((open, close)) = handlers_block(text) else {
        return Vec::new();
    };
    let code = code_mask(text);
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0;
    let mut i = open + 1;
    while i < close {
        if code[i] {
            match b[i] {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                b'f' if depth == 0
                    && text[i..].starts_with("fn ")
                    && (i == 0 || !is_ident_byte(b[i - 1])) =>
                {
                    let name: String = text[i + 3..]
                        .trim_start()
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    let after = text[i + 3..].trim_start()[name.len()..].trim_start();
                    if after.starts_with('(')
                        && (after[1..].trim_start().starts_with("&mut self")
                            || is_paint_method(after))
                    {
                        // A `#[handler("...")]` on the lines above it.
                        let line_start = text[..i].rfind('\n').map_or(0, |n| n + 1);
                        let mut attr = None;
                        let mut prev_end = line_start;
                        while let Some(prev_start) = text[..prev_end.saturating_sub(1)]
                            .rfind('\n')
                            .map(|n| n + 1)
                            .filter(|_| prev_end > 0)
                        {
                            let line = text[prev_start..prev_end.saturating_sub(1)].trim();
                            if let Some(rest) = line.strip_prefix("#[handler(\"") {
                                attr = Some((
                                    rest.split('"').next().unwrap_or_default().to_string(),
                                    (prev_start, prev_end),
                                ));
                            } else if !(line.starts_with("///") || line.starts_with("#[")) {
                                break;
                            }
                            prev_end = prev_start;
                        }
                        let method = attr
                            .as_ref()
                            .map_or_else(|| method_name_of(&name), |(m, _)| m.clone());
                        out.push(Registration {
                            method,
                            function: name,
                            span: attr.map_or((line_start, line_start), |(_, s)| s),
                            method_style: true,
                        });
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    out
}

/// Whether the parameter list starting `after` (`(&self, ...`) is a
/// paint-time handler's: `&self` and a `&mut dyn Canvas`.
fn is_paint_method(after: &str) -> bool {
    let Some(rest) = after[1..].trim_start().strip_prefix("&self") else {
        return false;
    };
    let params = rest.split(')').next().unwrap_or("");
    rest.trim_start().starts_with([',', ')'])
        && params.replace(' ', "").contains("&mutdyn")
        && params.contains("Canvas")
}

/// Types the prelude exports: a handler's sender of one of these is named
/// without its path.
const PRELUDE_TYPES: &[&str] = &[
    "Action",
    "ActionList",
    "PageControl",
    "StatusBar",
    "TabSheet",
    "ToolBar",
    "ToolButton",
    "TreeView",
    "GroupBox",
    "Panel",
    "ProgressBar",
    "Splitter",
    "Timer",
    "ImageList",
    "MainMenu",
    "MenuItem",
    "PopupMenu",
    "Form",
    "ScrollBox",
    "Button",
    "CheckBox",
    "ComboBox",
    "Edit",
    "Label",
    "ListBox",
    "Memo",
    "RadioButton",
    "StringGrid",
    "ColorDialog",
    "OpenDialog",
    "SaveDialog",
    "DataModule",
    "UserComponent",
    "TrayIcon",
];

/// The type a handler's `sender` has for a component of `class`: `Button`
/// for a `Button`, the full path for a type outside the prelude
/// (`ccl::spin::SpinEdit`), `dyn Component` when the class is unknown.
pub fn sender_type_for(app: &ccl::App, class: &str) -> String {
    match app.classes.type_path(class) {
        Some(path) => {
            let short = path.rsplit("::").next().unwrap_or(path);
            if path.starts_with("ccl::") && PRELUDE_TYPES.contains(&short) {
                short.to_string()
            } else {
                path.to_string()
            }
        }
        None => "dyn Component".to_string(),
    }
}

/// Makes sure `path` contains a handler for `method` (an event of type
/// `event` taking `args`, see [`event_args_type_for`]) and its
/// registration; creates the file if needed.  Returns the 1-based line of
/// the handler's body.  The handler's sender is `&mut dyn Component`; see
/// [`ensure_typed_handler`].
pub fn ensure_handler(
    path: &Path,
    form: &str,
    method: &str,
    event: &str,
    args: &str,
) -> std::io::Result<usize> {
    ensure_typed_handler(path, form, method, event, args, "dyn Component")
}

/// [`ensure_handler`] with the sender typed: `sender: &mut Button`, so the
/// handler can write `sender.set_caption("Clicked!")`.
pub fn ensure_typed_handler(
    path: &Path,
    form: &str,
    method: &str,
    event: &str,
    args: &str,
    sender: &str,
) -> std::io::Result<usize> {
    let rfm_name = path
        .with_extension("rfm")
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut text = forms::read_if_exists(path)?.unwrap_or_else(|| template(form, &rfm_name));
    let original = text.clone();
    let eol = forms::eol_of(&original);
    if handlers_block(&text).is_some() {
        return ensure_handler_method(path, &original, text, method, event, args, sender);
    }
    let paint = ccl::event::is_paint_args(args);
    let fname = match registered_fn(&text, method) {
        Some(f) => f,
        None => {
            // A function name no other handler uses yet (`Button1_Click`
            // and `button1Click` both give `button1_click`).
            let base = handler_fn_name(method);
            let mut name = base.clone();
            let mut n = 2;
            while fn_line(&text, &name).is_some()
                && registrations(&text).iter().any(|r| r.function == name)
            {
                name = format!("{base}_{n}");
                n += 1;
            }
            let registration = match (
                form_struct_name(&text).is_some(),
                sender == "dyn Component",
                paint,
            ) {
                (true, _, false) => format!("methods.register_form(\"{method}\", {name});"),
                (false, true, false) => {
                    format!("methods.register::<{args}>(\"{method}\", {name});")
                }
                (false, false, false) => format!("methods.register_for(\"{method}\", {name});"),
                (true, _, true) => format!("methods.register_paint_form(\"{method}\", {name});"),
                (false, true, true) => {
                    format!("methods.register_paint::<{args}>(\"{method}\", {name});")
                }
                (false, false, true) => {
                    format!("methods.register_paint_for(\"{method}\", {name});")
                }
            };
            match text.find(MARKER).or_else(|| text.find(OLD_MARKER)) {
                Some(at) => {
                    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
                    let indent: String = text[line_start..at]
                        .chars()
                        .take_while(|c| c.is_whitespace())
                        .collect();
                    text.insert_str(line_start, &format!("{indent}{registration}{eol}"));
                }
                None => {
                    text.push_str(&format!(
                        "{eol}// Add to your registration: {registration}{eol}"
                    ));
                }
            }
            name
        }
    };
    if fn_line(&text, &fname).is_none() {
        if !text.ends_with('\n') {
            text.push_str(eol);
        }
        let app_type = form_struct_name(&text).unwrap_or_else(|| "App".to_string());
        // A paint-time handler gets the application and the sender shared,
        // and the canvas.
        let params = if paint {
            format!(
                "app: &{app_type}, sender: &{sender}, canvas: &mut dyn Canvas, args: &mut {args}"
            )
        } else {
            format!("app: &mut {app_type}, sender: &mut {sender}, args: &mut {args}")
        };
        text.push_str(&format!(
            "{eol}/// Handles `{event}`{note}.{eol}pub fn {fname}({params}) {{{eol}    {eol}}}{eol}",
            note = in_the_form(&fname, method)
        ));
    }
    if text != original {
        forms::save_unit(path, &text)?;
    }
    Ok(fn_line(&text, &fname).map_or(1, |i| i + 2))
}

/// [`ensure_typed_handler`] for a unit with a `#[ccl::handlers]` block: a
/// method `fn button1_click(&mut self, sender: &mut Button)` at its end
/// (the event's arguments too when it has some).  A paint-time event's
/// is `fn paint_box1_paint(&self, sender: &PaintBox, canvas: &mut dyn
/// Canvas, args: &mut PaintArgs)`.
fn ensure_handler_method(
    path: &Path,
    original: &str,
    mut text: String,
    method: &str,
    event: &str,
    args: &str,
    sender: &str,
) -> std::io::Result<usize> {
    let fname = match registered_fn(&text, method) {
        Some(f) => f,
        None => {
            let base = handler_fn_name(method);
            let mut name = base.clone();
            let mut n = 2;
            while fn_line(&text, &name).is_some() {
                name = format!("{base}_{n}");
                n += 1;
            }
            let (_, close) = handlers_block(&text).expect("the unit has a handlers block");
            let eol = forms::eol_of(original);
            let attr = if ccl::event::same_method(&name, method) {
                String::new()
            } else {
                format!("    #[handler(\"{method}\")]{eol}")
            };
            let params = if ccl::event::is_paint_args(args) {
                format!("&self, sender: &{sender}, canvas: &mut dyn Canvas, args: &mut {args}")
            } else if args == "()" {
                format!("&mut self, sender: &mut {sender}")
            } else {
                format!("&mut self, sender: &mut {sender}, args: &mut {args}")
            };
            let line_start = text[..close].rfind('\n').map_or(0, |i| i + 1);
            let blank = if text[..line_start].trim_end().ends_with('{') {
                ""
            } else {
                eol
            };
            let note = in_the_form(&name, method);
            text.insert_str(line_start, &format!("{blank}    /// Handles `{event}`{note}.{eol}{attr}    fn {name}({params}) {{{eol}        {eol}    }}{eol}"));
            name
        }
    };
    if text != original {
        forms::save_unit(path, &text)?;
    }
    Ok(fn_line(&text, &fname).map(|i| i + 2).unwrap_or(1))
}

/// What a handler's doc comment says about its name in the form: nothing
/// when it is the function's own (`button1_click`), else `` (`Button1Click`
/// in the form)``.
fn in_the_form(function: &str, method: &str) -> String {
    if function == method {
        String::new()
    } else {
        format!(" (`{method}` in the form)")
    }
}

/// The name of the struct a unit's `ccl::form!` declares (`Form1`).
pub fn form_struct_name(text: &str) -> Option<String> {
    let code = code_mask(text);
    let at = text
        .match_indices("ccl::form!")
        .map(|(i, _)| i)
        .find(|&i| code[i])?;
    let open = at + text[at..].find('{')?;
    let body = text[open + 1..].trim_start();
    // Skip doc comments and attributes on the struct.
    let body = body
        .lines()
        .map(str::trim)
        .find(|l| !l.starts_with("//") && !l.starts_with("#["))?;
    let decl = body.strip_prefix("pub").map_or(body, str::trim_start);
    let name: String = decl
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// The struct name for form `form`: the form's own name, unless that is a
/// type the prelude already has (a form called `Form`).
pub fn form_struct_for(form: &str) -> String {
    if PRELUDE_TYPES.contains(&form) || form == "App" {
        format!("{form}Controls")
    } else {
        form.to_string()
    }
}

/// Writes (or brings up to date) the `ccl::form!` declaration in `path`:
/// the form's components as `name: Type` fields, as Delphi keeps a form
/// class's field list in step with the designer.  Creates the file when
/// it is missing.  Returns whether the file changed.
pub fn sync_form_struct(
    path: &Path,
    form: &str,
    fields: &[(String, String)],
) -> std::io::Result<bool> {
    // The form file beside the unit (a Lazarus `.lfm` keeps its name).
    let form_file = if !path.with_extension("rfm").exists() && path.with_extension("lfm").exists() {
        path.with_extension("lfm")
    } else {
        path.with_extension("rfm")
    };
    let rfm_name = form_file
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    // A frame's unit makes a user component.
    let is_frame = forms::read_if_exists(&form_file)?
        .and_then(|t| {
            t.lines().next().and_then(|l| {
                l.trim()
                    .rsplit_once(':')
                    .map(|(_, c)| ccl::component::same_class(c.trim(), "Frame"))
            })
        })
        .unwrap_or(false);
    // An inherited form names its ancestor's struct: an ancestor that cannot be read is an error.
    forms::ancestors(&form_file)?;
    let inherits = if is_frame {
        None
    } else {
        crate::designer::inherit::inherits_clause(&form_file).map(|c| format!(" inherits {c}"))
    };
    let kind = if is_frame {
        " as component"
    } else {
        inherits.as_deref().unwrap_or("")
    };
    let original = forms::read_if_exists(path)?.unwrap_or_else(|| template(form, &rfm_name));
    let name = form_struct_name(&original).unwrap_or_else(|| form_struct_for(form));
    let text = migrate_form_handlers(&original, &name);
    // The doc comment goes inside the call: rustc ignores one on a call.
    let mut block = format!(
        "ccl::form! {{\n    /// The form's components by their designer names (Final Forge keeps\n    /// this list up to date): `self.Edit1()` is the control.\n    pub {name} in \"{rfm_name}\"{kind} {{\n"
    );
    for (field, ty) in fields {
        block.push_str(&format!("        {field}: {ty},\n"));
    }
    block.push_str("    }\n}");
    let eol = forms::eol_of(&original);
    let block = block.replace('\n', eol);
    let code = code_mask(&text);
    let mut out = text.clone();
    match text
        .match_indices("ccl::form!")
        .map(|(i, _)| i)
        .find(|&i| code[i])
    {
        Some(at) => {
            // The invocation runs to the brace that closes its first one.
            let open = at + text[at..].find('{').unwrap_or(0);
            let mut depth = 0;
            let mut end = None;
            for (i, b) in text.bytes().enumerate().skip(open) {
                if !code[i] {
                    continue;
                }
                match b {
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(i + 1);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(end) = end else { return Ok(false) };
            out.replace_range(at..end, &block);
        }
        None => {
            let at = text
                .find("#[ccl::handlers]")
                .or_else(|| text.find("/// Registers the handlers"))
                .or_else(|| text.find("pub fn register("))
                .unwrap_or(text.len());
            out.insert_str(at, &format!("{block}{eol}{eol}"));
        }
    }
    if out != original || !path.exists() {
        forms::save_unit(path, &out)?;
        return Ok(true);
    }
    Ok(false)
}

/// Brings handlers written for the older `ccl::form!` (`app: &mut App,
/// form: Form1` and `app[form.Edit1]`) to the form view (`app: &mut
/// Form1` and `app.Edit1()`).
pub fn migrate_form_handlers(text: &str, name: &str) -> String {
    let old_param = format!("app: &mut App, form: {name}, ");
    if !text.contains(&old_param) {
        return text.to_string();
    }
    let text = text.replace(&old_param, &format!("app: &mut {name}, "));
    let index = regex::Regex::new(r"app\[form\.([A-Za-z_][A-Za-z0-9_]*)\]").unwrap();
    let text = index.replace_all(&text, "app.$1()");
    let field = regex::Regex::new(r"(^|[^.\w])form\.([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    field
        .replace_all(&text, "${1}app.controls().$2")
        .into_owned()
}

/// Renames handler `old` to `new` in `path`: the registration's method
/// name, and the function (when it still has the name the IDE gave it),
/// as Delphi renames the method when an event's handler name is edited.
/// Returns whether anything changed.
pub fn rename_handler(path: &Path, old: &str, new: &str) -> std::io::Result<bool> {
    let Some(text) = forms::read_if_exists(path)? else {
        return Ok(false);
    };
    if registered_fn(&text, new).is_some() {
        return Ok(false);
    }
    let all = registrations(&text);
    let Some(reg) = all.iter().find(|r| ccl::event::same_method(&r.method, old)) else {
        return Ok(false);
    };
    // The function follows when it has the derived name and the new one is free.
    let new_fn = handler_fn_name(new);
    let rename_fn = reg.function == handler_fn_name(old)
        && fn_line(&text, &new_fn).is_none()
        && new_fn != reg.function;
    let function = if rename_fn { &new_fn } else { &reg.function };
    let mut edits = Vec::new();
    if reg.method_style {
        // `#[handler(...)]` says the name when the function's does not.
        let attr = if ccl::event::same_method(function, new) {
            String::new()
        } else {
            format!("    #[handler(\"{new}\")]{}", forms::eol_of(&text))
        };
        edits.push((reg.span.0..reg.span.1, attr));
    } else {
        edits.extend(
            all.iter()
                .filter(|r| !r.method_style && ccl::event::same_method(&r.method, old))
                .filter_map(|r| {
                    let key = format!("\"{}\"", r.method);
                    let at = r.span.0 + text[r.span.0..r.span.1].find(&key)?;
                    Some((at..at + key.len(), format!("\"{new}\"")))
                }),
        );
    }
    if rename_fn {
        let words = if reg.method_style {
            method_words(&text, &reg.function)
        } else {
            function_words(&text, &reg.function)
        };
        edits.extend(words.into_iter().map(|w| (w, new_fn.clone())));
    }
    let out = forms::edit(&text, edits).replace(
        &format!(" (`{old}` in the form)"),
        &in_the_form(function, new),
    );
    forms::save_unit(path, &out)?;
    Ok(true)
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The type and the braces of each `impl` block.
fn impl_blocks(text: &str, code: &[bool]) -> Vec<(String, std::ops::Range<usize>)> {
    forms::whole_words(text, code, "impl", is_ident_char)
        .into_iter()
        .filter_map(|w| {
            // An item, not `-> impl Fn()`.
            let before = text[..w.start].trim_end();
            if !(before.is_empty()
                || before.ends_with(['}', ']', '{', ';', '/'])
                || before.ends_with("unsafe")
                || !code[before.len() - 1])
            {
                return None;
            }
            let open = (w.end..text.len()).find(|&i| code[i] && text.as_bytes()[i] == b'{')?;
            let close = forms::closing(text, code, open)?;
            let head = text[w.end..open].split(" where ").next()?;
            let ty = head.rsplit(" for ").next()?.trim();
            let ty = ty.rsplit("::").next()?;
            Some((ty.to_string(), open..close))
        })
        .collect()
}

/// The words of `text` that are the handler method `name` of the form: its
/// definition, and its calls on `self`, on a parameter of the form's type and by path
/// (`Self::name`, `Form1::name`).
fn method_words(text: &str, name: &str) -> Vec<std::ops::Range<usize>> {
    let code = code_mask(text);
    let impls = impl_blocks(text, &code);
    let block = handlers_block(text).map_or(0, |(open, _)| open);
    let Some((form, _)) = impls.iter().find(|(_, r)| r.start == block) else {
        return Vec::new();
    };
    let in_form = |at: usize| {
        impls
            .iter()
            .filter(|(_, r)| r.contains(&at))
            .min_by_key(|(_, r)| r.len())
            .is_some_and(|(ty, _)| ty == form)
    };
    let mut receivers = forms::typed_params(text, &code, form, &["&mut", "&"], is_ident_char);
    receivers.retain(|r| !rebinds(text, &code, r));
    let this = [Receiver {
        name: "self".into(),
        scope: 0..text.len(),
    }];
    let definition = fn_at(text, name);
    let mut words = forms::whole_words(text, &code, name, is_ident_char);
    words.retain(|w| {
        if Some(w.start) == definition {
            return true;
        }
        if let Some(path) = text[..w.start].strip_suffix("::") {
            let ty = &path[path.trim_end_matches(is_ident_char).len()..];
            return ty == form || ty == "Self" && in_form(w.start);
        }
        // A field may have the name of a method.
        text[w.end..].starts_with('(')
            && (forms::on_receiver(text, w.start, &receivers, is_ident_char)
                || in_form(w.start) && forms::on_receiver(text, w.start, &this, is_ident_char))
    });
    words
}

/// Whether the function has another `r.name` of its own.
fn rebinds(text: &str, code: &[bool], r: &Receiver) -> bool {
    forms::whole_words(text, code, &r.name, is_ident_char)
        .into_iter()
        .filter(|w| r.scope.contains(&w.start))
        .any(|w| !text[..w.start].ends_with('.') && is_pattern(text, code, &w))
}

/// Whether the word at `w` is in a `let`, `for`, closure or `match` pattern.
fn is_pattern(text: &str, code: &[bool], w: &std::ops::Range<usize>) -> bool {
    let start = (0..w.start)
        .rev()
        .find(|&i| code[i] && matches!(text.as_bytes()[i], b';' | b'}' | b'\n'))
        .map_or(0, |i| i + 1);
    let before = forms::tokens(text, code, start..w.start, is_ident_char);
    let open = |keyword: &str, until: &str| {
        before
            .iter()
            .rposition(|t| *t == keyword)
            .is_some_and(|at| !before[at..].contains(&until))
    };
    let typed = before.iter().rposition(|t| *t == ":");
    // Between the bars of a closure (`||` has nothing between them).
    let bars = before
        .iter()
        .filter(|t| t.contains('|') && !t.contains("||"))
        .count();
    let arm = forms::followed_by(text, code, w, |rest| {
        rest.starts_with("=>") || rest.starts_with("if ") && rest.contains("=>")
    });
    open("let", "=") && typed.is_none_or(|c| before[c..].contains(&"let"))
        || open("for", "in") && !before.contains(&"impl")
        || before.last() == Some(&"ref")
        || bars % 2 == 1
        || arm
}

/// The words of `text` that are the top-level handler function `name`.
fn function_words(text: &str, name: &str) -> Vec<std::ops::Range<usize>> {
    let code = code_mask(text);
    let impls = impl_blocks(text, &code);
    let starts = forms::block_starts(text, &code);
    let definition = fn_at(text, name);
    let words = forms::whole_words(text, &code, name, is_ident_char);
    forms::bare_uses(&starts, words, |w| {
        if Some(w.start) == definition {
            return Word::Definition;
        }
        let before = text[..w.start].trim_end();
        let after = text[w.end..].trim_start();
        let brace = forms::enclosing(text, &code, w.start);
        if before.ends_with("fn") {
            // A method is called through its object or type, a nested function is not.
            let method = impls.iter().any(|(_, r)| Some(r.start) == brace);
            return if method { Word::Other } else { Word::Binding };
        }
        // A module in the unit sees the function through `super`.
        let item = starts[..forms::block_of(&starts, w.start)]
            .last()
            .map_or("", |&s| &text[s..w.start]);
        let head = item.trim_start_matches("pub ");
        let nested = head.starts_with("mod ");
        if before.ends_with("::") {
            let own = if nested { "super::" } else { "self::" };
            let ours = before
                .strip_suffix(own)
                .is_some_and(|b| !b.ends_with("::") && !b.ends_with(is_ident_char));
            return if ours { Word::Use } else { Word::Other };
        }
        if before.ends_with('.') && !before.ends_with("..")
            || before.ends_with('\'')
            || after.starts_with('!') && !after.starts_with("!=")
            || after.starts_with("::") && !after.starts_with("::<")
            || nested && !item.contains("super::*")
        {
            return Word::Other;
        }
        let in_braces = brace.is_some_and(|i| text.as_bytes()[i] == b'{');
        if after.starts_with(':') && !after.starts_with("::") && in_braces {
            let local = is_pattern(text, &code, w);
            return if local { Word::Binding } else { Word::Other };
        }
        // `Doc { save, .. }`
        let shorthand = in_braces
            && before.ends_with(['{', ','])
            && after.starts_with([',', '}'])
            && !head.starts_with("use ");
        let declared = ["struct", "enum", "type", "const", "static", "mod", "as"]
            .iter()
            .any(|k| {
                before
                    .strip_suffix(k)
                    .is_some_and(|b| !b.ends_with(is_ident_char))
            });
        let typed = after.starts_with(':') && !after.starts_with("::");
        if shorthand || declared || typed || is_pattern(text, &code, w) {
            Word::Binding
        } else {
            Word::Use
        }
    })
}

/// One `methods.register::<A>("Method", function);` statement.
struct Registration {
    method: String,
    function: String,
    /// Byte range of the statement, `;` included; for a method, of its
    /// `#[handler(...)]` line (empty, before its `fn`, without one).
    span: (usize, usize),
    /// A method of the `#[ccl::handlers]` block.
    method_style: bool,
}

/// The registrations in `text` (also when rustfmt wrapped them over
/// several lines), outside comments.
fn registrations(text: &str) -> Vec<Registration> {
    let code = code_mask(text);
    let mut out = Vec::new();
    let mut from = 0;
    let b = text.as_bytes();
    let next = |from: usize| {
        [
            ".register::<",
            ".register_for(",
            ".register_form(",
            ".register_paint::<",
            ".register_paint_for(",
            ".register_paint_form(",
        ]
        .iter()
        .filter_map(|p| text[from..].find(p).map(|i| i + from))
        .min()
    };
    while let Some(at) = next(from) {
        from = at + 1;
        if !code[at] {
            continue;
        }
        let Some(end) = (at..text.len()).find(|&i| code[i] && b[i] == b';') else {
            break;
        };
        // The statement starts after the previous `;`, `{` or `}`.
        let mut start = (0..at)
            .rev()
            .find(|&i| code[i] && matches!(b[i], b';' | b'{' | b'}'))
            .map_or(0, |i| i + 1);
        while start < at && (b[start].is_ascii_whitespace() || !code[start]) {
            start += 1;
        }
        let at = start;
        let stmt = &text[at..end];
        let Some(q1) = stmt.find('"') else { continue };
        let Some(q2) = stmt[q1 + 1..].find('"').map(|i| i + q1 + 1) else {
            continue;
        };
        let rest = stmt[q2 + 1..]
            .trim_start()
            .strip_prefix(',')
            .unwrap_or("")
            .trim_start();
        let function: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '#')
            .collect();
        out.push(Registration {
            method: stmt[q1 + 1..q2].to_string(),
            function,
            span: (at, end + 1),
            method_style: false,
        });
    }
    out.extend(method_registrations(text));
    out
}

pub use crate::lang::UnitHandler;

/// The handlers of a unit (assigned to an event or not): the methods of
/// its `#[ccl::handlers]` block and the registered functions.
pub fn unit_handlers(text: &str) -> Vec<UnitHandler> {
    let mut out: Vec<UnitHandler> = Vec::new();
    for r in registrations(text) {
        if r.function.is_empty()
            || out
                .iter()
                .any(|h| ccl::event::same_method(&h.method, &r.method))
        {
            continue;
        }
        let Some((sender, args)) = handler_signature(text, &r.function) else {
            continue;
        };
        // A method named after its function is offered under that name.
        let method = if ccl::event::same_method(&r.method, &r.function) {
            r.function.clone()
        } else {
            r.method.clone()
        };
        out.push(UnitHandler {
            method,
            sender,
            args,
        });
    }
    out
}

/// The `sender` and `args` types of function `fname` in `text`.
fn handler_signature(text: &str, fname: &str) -> Option<(String, String)> {
    let line = fn_line(text, fname)?;
    let from: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
    let open = from + text[from..].find('(')?;
    let mut depth = 0;
    let close = text[open..].char_indices().find_map(|(i, c)| {
        match c {
            '(' | '<' => depth += 1,
            ')' | '>' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(open + i)
    })?;
    let params = &text[open + 1..close];
    let ty = |name: &str| {
        let at = params.find(&format!("{name}:"))?;
        let rest = params[at + name.len() + 1..].trim_start();
        // `&mut T`, or `&T` (a paint-time handler's sender).
        let rest = rest
            .strip_prefix("&mut")
            .or_else(|| rest.strip_prefix('&'))
            .unwrap_or(rest)
            .trim_start();
        // Up to the next top-level comma.
        let mut depth = 0;
        let end = rest.char_indices().find_map(|(i, c)| {
            match c {
                '<' | '(' => depth += 1,
                '>' | ')' => depth -= 1,
                ',' if depth == 0 => return Some(i),
                _ => {}
            }
            None
        });
        Some(rest[..end.unwrap_or(rest.len())].trim().to_string())
    };
    Some((
        ty("sender").unwrap_or_else(|| "dyn Component".into()),
        ty("args").unwrap_or_else(|| "()".into()),
    ))
}

/// Whether two type names written in code name the same type: equal
/// once paths are dropped (`TreeNodeArgs` and
/// `ccl::comctrls::TreeNodeArgs`).
pub fn same_type(a: &str, b: &str) -> bool {
    let last = |t: &str| t.trim().rsplit("::").next().unwrap_or("").replace(' ', "");
    last(a) == last(b)
}

/// The function registered for `method`, if any.
fn registered_fn(text: &str, method: &str) -> Option<String> {
    registrations(text)
        .into_iter()
        .find(|r| ccl::event::same_method(&r.method, method) && !r.function.is_empty())
        .map(|r| r.function)
}

/// The 0-based line where function `fname` is defined (`fn fname(`, with
/// any visibility), outside comments and strings.
fn fn_line(text: &str, fname: &str) -> Option<usize> {
    fn_at(text, fname).map(|at| text[..at].matches('\n').count())
}

/// Where the name of function `fname` is at its definition: the handlers block's
/// method, else the top-level function, else any (another type of the unit may have
/// a method of that name).
fn fn_at(text: &str, fname: &str) -> Option<usize> {
    let code = code_mask(text);
    let needle = format!("fn {fname}");
    let found: Vec<usize> = text
        .match_indices(&needle)
        .map(|(at, _)| at)
        .filter(|&at| {
            let before_ok = at == 0 || !is_ident_byte(text.as_bytes()[at - 1]);
            let after = text[at + needle.len()..].trim_start();
            code[at] && before_ok && (after.starts_with('(') || after.starts_with('<'))
        })
        .collect();
    let at = match found[..] {
        [] | [_] => found.first(),
        _ => {
            let block = handlers_block(text).map(|(open, _)| open);
            let inside = |of: Option<usize>| {
                found
                    .iter()
                    .find(|at| forms::enclosing(text, &code, **at) == of)
            };
            block
                .and_then(|open| inside(Some(open)))
                .or_else(|| inside(None))
                .or(found.first())
        }
    };
    at.map(|at| at + "fn ".len())
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// For every byte of `text`: whether it is code (not inside a comment, a
/// string or a character literal), so that braces and names are not
/// fooled by `"{"` or `// }`.
fn code_mask(text: &str) -> Vec<bool> {
    let b = text.as_bytes();
    let mut mask = vec![true; b.len()];
    let mark = |from: usize, to: usize, mask: &mut Vec<bool>| {
        for m in &mut mask[from..to.min(b.len())] {
            *m = false;
        }
    };
    let mut i = 0;
    while i < b.len() {
        let start = i;
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                mark(start, i, &mut mask);
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let mut depth = 0;
                while i < b.len() {
                    if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                        depth += 1;
                        i += 2;
                    } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                mark(start, i, &mut mask);
            }
            b'r' if (i == 0 || !is_ident_byte(b[i - 1]))
                && matches!(b.get(i + 1), Some(b'"' | b'#')) =>
            {
                // r"..." and r#"..."#
                let mut j = i + 1;
                let mut hashes = 0;
                while b.get(j) == Some(&b'#') {
                    hashes += 1;
                    j += 1;
                }
                if b.get(j) != Some(&b'"') {
                    i += 1;
                    continue;
                }
                j += 1;
                let close: Vec<u8> = std::iter::once(b'"')
                    .chain(std::iter::repeat_n(b'#', hashes))
                    .collect();
                while j < b.len() && !b[j..].starts_with(&close) {
                    j += 1;
                }
                i = (j + close.len()).min(b.len());
                mark(start, i, &mut mask);
            }
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                mark(start, i, &mut mask);
            }
            b'\'' => {
                // A character literal ('x', '\n', '\u{e9}'), not a lifetime.
                let rest = &text[i + 1..];
                let len = if let Some(escaped) = rest.strip_prefix('\\') {
                    // The quote closing it comes after the escaped character (`'\''` is one literal).
                    escaped.get(1..).and_then(|e| e.find('\'')).map(|k| k + 2)
                } else {
                    rest.chars()
                        .next()
                        .filter(|c| rest[c.len_utf8()..].starts_with('\''))
                        .map(|c| c.len_utf8())
                };
                match len {
                    Some(l) => {
                        i += l + 2;
                        mark(start, i, &mut mask);
                    }
                    None => i += 1,
                }
            }
            _ => i += 1,
        }
    }
    mask
}

// ---- projects ---------------------------------------------------------------

/// A Cargo project for designed forms:
///
/// ```text
/// myapp/
///   Cargo.toml        ccl as a path dependency
///   src/main.rs       creates the app, registers the handlers, loads the form
///   src/unit1.rfm     the form (the designer saves it)
///   src/unit1.rs      its event handlers (yours, the IDE only adds stubs)
/// ```
///
/// The directory that holds `Cargo.toml` above `rfm`, if any.
pub fn find_project(rfm: &Path) -> Option<PathBuf> {
    let mut dir = rfm.parent()?;
    loop {
        if dir.join("Cargo.toml").is_file() {
            return Some(dir.to_path_buf());
        }
        dir = dir.parent()?;
    }
}

const CARGO_TOML: &str = r#"[package]
name = "$NAME"
version = "0.1.0"
edition = "2024"

[dependencies]
# CCL's folder: Final Forge sets this path to CCL_PATH when it saves or builds.
ccl = { path = "$CCL", default-features = false }
$PROFILE"#;

/// The release build of an application: optimized for speed across all
/// crates (LTO, one codegen unit), without symbols, so it is also small.
/// Panics still unwind: a worker thread's panic becomes an exception.
const RELEASE_PROFILE: &str = r#"
[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
strip = true
"#;

/// The debug build of an application: the program's own code keeps full
/// debug information (the debugger's Locals and breakpoints), CCL and the
/// other crates carry none.  Linking then moves a fraction of the data (the
/// executable and its .pdb are a third of the size or less), which is most
/// of what a rebuild after a one-line edit costs.
const DEV_PROFILE: &str = r#"
# Debug builds: your code keeps full debug info; CCL and the other crates
# carry none, so linking (most of a rebuild) is fast.
[profile.dev.package."*"]
debug = false
"#;

/// A release build for testing optimized code: no link-time optimization
/// (which makes every rebuild of a release build take its whole length),
/// so a rebuild after an edit takes seconds, not a minute.  Choose it in
/// Project > Build Configurations; ship with `release`.
const FAST_RELEASE_PROFILE: &str = r#"
# Optimized, but quick to rebuild (no link-time optimization): for testing
# release behavior while you edit.  Ship with the release configuration.
[profile.release-fast]
inherits = "release"
lto = false
codegen-units = 16
incremental = true
"#;

/// `Cargo.toml` of a new project.  The app takes CCL without its default
/// features (the IDE: rust-analyzer client, build runner), so building a
/// form with an Edit on it compiles the GUI core only.
pub fn cargo_toml(name: &str) -> String {
    CARGO_TOML
        .replace("$NAME", name)
        .replace("$CCL", &ccl_crate_dir(&ccl_path()))
        .replace(
            "$PROFILE",
            &format!("{DEV_PROFILE}{RELEASE_PROFILE}{FAST_RELEASE_PROFILE}"),
        )
}

/// `manifest` parsed, a leading byte order mark skipped (KIT-02).
fn parse_toml(manifest: &str) -> Option<toml_edit::DocumentMut> {
    manifest
        .strip_prefix('\u{FEFF}')
        .unwrap_or(manifest)
        .parse::<toml_edit::DocumentMut>()
        .ok()
}

/// `text` (made by toml_edit, which ends lines with `\n`) in the line ends and byte order mark
/// of `original` (KIT-02).
fn like_original(original: &str, text: String) -> String {
    let mut text = text;
    if original.contains("\r\n") {
        text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    if original.starts_with('\u{FEFF}') && !text.starts_with('\u{FEFF}') {
        text.insert(0, '\u{FEFF}');
    }
    text
}

/// `manifest` with `block` (LF text) appended in the manifest's own line ends.
fn with_block(manifest: &str, block: &str) -> String {
    let mut text = manifest.trim_end().to_string();
    text.push('\n');
    text.push_str(block);
    like_original(manifest, text)
}

/// `manifest` with [`FAST_RELEASE_PROFILE`] added, or `None` when it has a
/// `release-fast` profile already (which is then the project's own).
pub fn with_fast_release_profile(manifest: &str) -> Option<String> {
    let doc = parse_toml(manifest)?;
    if doc
        .get("profile")
        .is_some_and(|p| p.get("release-fast").is_some())
    {
        return None;
    }
    Some(with_block(manifest, FAST_RELEASE_PROFILE))
}

/// `manifest` with [`DEV_PROFILE`] added, or `None` when it already sets
/// the debug information of the dependencies (`[profile.dev.package."*"]`,
/// which is then the project's own).
pub fn with_dev_profile(manifest: &str) -> Option<String> {
    let doc = parse_toml(manifest)?;
    let own = doc
        .get("profile")
        .and_then(|p| p.get("dev"))
        .and_then(|d| d.get("package"))
        .is_some_and(|p| p.get("*").is_some());
    if own {
        return None;
    }
    Some(with_block(manifest, DEV_PROFILE))
}

/// `manifest` with [`RELEASE_PROFILE`] added, or `None` when it already
/// has a `[profile.release]` (which is then the project's own).
pub fn with_release_profile(manifest: &str) -> Option<String> {
    if manifest.lines().any(|l| l.trim() == "[profile.release]") {
        return None;
    }
    Some(with_block(manifest, RELEASE_PROFILE))
}

/// The grammar features of the languages a project's code names
/// (`CodeLanguage::Python` in a handler that sets a `CodeEdit`'s language).
fn code_language_features(code: &str) -> Vec<&'static str> {
    use ccl::types::EnumValue;
    let mut out = Vec::new();
    for (i, _) in code.match_indices("CodeLanguage::") {
        let ident: String = code[i + "CodeLanguage::".len()..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if let Some(f) = ccl::extra::CodeLanguage::ALL
            .iter()
            .find(|l| format!("{l:?}") == ident)
            .and_then(|l| l.cargo_feature())
        {
            out.push(f);
        }
    }
    out
}

/// `main.rs` with the icon registration of `names` (replaced when the
/// forms' icons changed, removed when they name none); `None` when nothing
/// changes or the file is not one Final Forge manages.
pub fn with_icon_registrations(main: &str, names: &[&str]) -> Option<String> {
    if !super::project::is_managed(main) {
        return None;
    }
    let eol = if main.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = main.lines().map(str::to_string).collect();
    let at = lines
        .iter()
        .position(|l| l.trim_start().starts_with("ccl::icons::use_icons("));
    let want = (!names.is_empty()).then(|| icon_registration_line(names));
    match (at, want) {
        (Some(i), Some(w)) if lines[i].trim() == w => return None,
        (Some(i), Some(w)) => {
            let indent: String = lines[i].chars().take_while(|c| c.is_whitespace()).collect();
            lines[i] = format!("{indent}{w}");
        }
        (Some(i), None) => {
            lines.remove(i);
        }
        (None, Some(w)) => {
            let at = lines
                .iter()
                .position(|l| l.trim_start().starts_with("// rust-studio: units"))?;
            let indent: String = lines[at]
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect();
            lines.insert(at + 1, format!("{indent}{w}"));
        }
        (None, None) => return None,
    }
    let mut out = lines.join(eol);
    if main.ends_with('\n') {
        out.push_str(eol);
    }
    Some(out)
}

/// `main.rs` (one Final Forge keeps) with the registrations the CCL
/// `features` need beyond the units' own classes: the standard actions
/// (`ccl::stdactns::register_classes`; their classes are all `Action`s)
/// and object binding (`ccl::binding::register_classes`: its event
/// argument types and `ObjectDataSet`), each added when a form uses them
/// and removed when none does (the feature goes with them).  `None` when
/// nothing changes.
pub fn with_feature_registrations(main: &str, features: &[&str]) -> Option<String> {
    if !super::project::is_managed(main) {
        return None;
    }
    const LINES: &[(&str, &str)] = &[
        (
            "std-actions",
            "ccl::stdactns::register_classes(&mut app.classes);",
        ),
        (
            "binding",
            "ccl::binding::register_classes(&mut app.classes);",
        ),
        (
            "commands",
            "ccl::commands::register_classes(&mut app.classes);",
        ),
        // Catalogs and culture deltas of `locale/` and `src/`, the OS's UI
        // culture.
        ("i18n", "ccl::i18n_setup!(app);"),
    ];
    let eol = if main.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = main.lines().map(str::to_string).collect();
    let mut changed = false;
    for (feature, line) in LINES {
        let want = features.contains(feature);
        let has = lines.iter().any(|l| l.trim() == *line);
        if want == has {
            continue;
        }
        if want {
            let at = lines
                .iter()
                .position(|l| l.trim_start().starts_with("// rust-studio: units"))?;
            let indent: String = lines[at]
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect();
            lines.insert(at + 1, format!("{indent}{line}"));
        } else {
            lines.retain(|l| l.trim() != *line);
        }
        changed = true;
    }
    if !changed {
        return None;
    }
    let mut out = lines.join(eol);
    if main.ends_with('\n') {
        out.push_str(eol);
    }
    Some(out)
}

/// The CCL features the project in `dir` needs: those of every form in
/// its `src` (and `rfm`, wherever it is), and `prefer-gtk` when it asked
/// for GTK.
pub fn project_features(dir: &Path, rfm: &Path, manifest: &str) -> Vec<&'static str> {
    let mut forms: Vec<PathBuf> = std::fs::read_dir(dir.join("src"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("rfm") || e.eq_ignore_ascii_case("lfm"))
        })
        .collect();
    if !forms.iter().any(|f| same_file(f, rfm)) {
        forms.push(rfm.to_path_buf());
    }
    // Culture deltas (`unit1.de.rfm`) are translations, not forms; a form
    // with one needs localization.
    let deltas = forms
        .iter()
        .any(|f| ccl::i18n::delta::culture_of_file(f).is_some());
    forms.retain(|f| ccl::i18n::delta::culture_of_file(f).is_none());
    let mut features: Vec<&'static str> = forms
        .iter()
        .flat_map(|f| features_for_form(&std::fs::read_to_string(f).unwrap_or_default()))
        .collect();
    if deltas {
        features.push("i18n");
    }
    // Languages set in code need their grammars too.
    let code: Vec<&'static str> = std::fs::read_dir(dir.join("src"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .flat_map(|p| code_language_features(&std::fs::read_to_string(p).unwrap_or_default()))
        .collect();
    if !code.is_empty() {
        features.push("code-editor-core");
        features.extend(code);
    }
    if project_widgetset(manifest) == "gtk" {
        features.push("prefer-gtk");
    }
    // Project > Application Style: the bundled styles.
    if std::fs::read_to_string(dir.join("src").join("main.rs"))
        .is_ok_and(|m| super::style::has_style(&m))
    {
        features.push(super::style::FEATURE);
    }
    features.sort();
    features.dedup();
    // `db` alone is implied by any storage.
    if features.iter().any(|f| f.starts_with("db-")) {
        features.retain(|f| *f != "db");
    }
    features
}

/// The project's table under `[package.metadata]`: a name stored in users' projects (the installer
/// settings share it), so it keeps its spelling until a read-old-write-new path renames it. // legacy-name-ok
const METADATA_TABLE: &str = "rust-studio"; // legacy-name-ok

/// The widgetset a project asked for: `"gtk"` (`widgetset = "gtk"` in
/// [`METADATA_TABLE`]: GTK on Windows too), else `"native"`.
pub fn project_widgetset(manifest: &str) -> &'static str {
    let doc = manifest.parse::<toml_edit::DocumentMut>().ok();
    let gtk = doc
        .as_ref()
        .and_then(|d| {
            d.get("package")?
                .get("metadata")?
                .get(METADATA_TABLE)?
                .get("widgetset")?
                .as_str()
                .map(|s| s.eq_ignore_ascii_case("gtk"))
        })
        .unwrap_or(false);
    if gtk { "gtk" } else { "native" }
}

/// `manifest` with the project's widgetset set (`None`: no change).
pub fn with_project_widgetset(manifest: &str, gtk: bool) -> Option<String> {
    if (project_widgetset(manifest) == "gtk") == gtk {
        return None;
    }
    let mut doc = parse_toml(manifest)?;
    let package = doc.get_mut("package")?.as_table_like_mut()?;
    let metadata = package.entry("metadata").or_insert(toml_edit::table());
    if let Some(t) = metadata.as_table_mut() {
        t.set_implicit(true);
    }
    let rs = metadata
        .as_table_like_mut()?
        .entry(METADATA_TABLE)
        .or_insert(toml_edit::table());
    rs.as_table_like_mut()?.insert(
        "widgetset",
        toml_edit::value(if gtk { "gtk" } else { "native" }),
    );
    Some(like_original(manifest, doc.to_string()))
}

/// `manifest` with its CCL using GTK on Linux and the other Unix systems
/// (a `[target.'cfg(not(windows))'.dependencies]` entry, the same path as
/// the project's `ccl`), or `None` when it has one or no `ccl` path.
pub fn with_unix_gtk(manifest: &str) -> Option<String> {
    let mut doc = parse_toml(manifest)?;
    let path = doc
        .get("dependencies")?
        .get("ccl")?
        .get("path")?
        .as_str()?
        .to_string();
    let target = doc.entry("target").or_insert(toml_edit::table());
    if let Some(t) = target.as_table_mut() {
        t.set_implicit(true);
    }
    let unix = target
        .as_table_like_mut()?
        .entry("cfg(not(windows))")
        .or_insert(toml_edit::table());
    if let Some(t) = unix.as_table_mut() {
        t.set_implicit(true);
    }
    let deps = unix
        .as_table_like_mut()?
        .entry("dependencies")
        .or_insert(toml_edit::table());
    if deps.get("ccl").is_some() {
        return None;
    }
    let mut ccl = toml_edit::InlineTable::new();
    ccl.insert("path", path.into());
    ccl.insert("default-features", false.into());
    let mut features = toml_edit::Array::new();
    features.push("gtk");
    ccl.insert("features", toml_edit::Value::Array(features));
    deps.as_table_like_mut()?.insert(
        "ccl",
        toml_edit::Item::Value(toml_edit::Value::InlineTable(ccl)),
    );
    Some(like_original(manifest, doc.to_string()))
}

/// Rewrites the `ccl` dependency line of `manifest` (a Cargo.toml) to
/// `default-features = false` with exactly `features`, keeping its path.
/// Returns the new text, or `None` when nothing changes (or the line is
/// not the simple inline-table form the IDE writes).
pub fn lean_ccl_dependency(manifest: &str, features: &[&str]) -> Option<String> {
    let mut out = Vec::new();
    let mut changed = false;
    // Only `[dependencies]` (the GTK entry for Unix systems is its own).
    let mut in_deps = false;
    for line in manifest.lines() {
        let t = line.trim_start();
        if t.starts_with('[') {
            in_deps = t.trim_end() == "[dependencies]";
        }
        let is_ccl = in_deps
            && t.starts_with("ccl")
            && t[3..].trim_start().starts_with('=')
            && t.contains("path")
            && t.trim_end().ends_with('}');
        if !is_ccl {
            out.push(line.to_string());
            continue;
        }
        // The path is the first quoted string after `path`.
        let after = &t[t.find("path")?..];
        let q1 = after.find('"')?;
        let rest = &after[q1 + 1..];
        let path = &rest[..rest.find('"')?];
        let feats = if features.is_empty() {
            String::new()
        } else {
            format!(
                ", features = [{}]",
                features
                    .iter()
                    .map(|f| format!("\"{f}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let new = format!("ccl = {{ path = \"{path}\", default-features = false{feats} }}");
        if new != t.trim_end() {
            changed = true;
        }
        out.push(new);
    }
    if !changed {
        return None;
    }
    let eol = if manifest.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut text = out.join(eol);
    if manifest.ends_with('\n') {
        text.push_str(eol);
    }
    Some(text)
}

/// The single-form `main.rs` of earlier versions (recognized, so it can be
/// brought up to date: [`super::project::upgrade_legacy`]).
const LEGACY_MAIN_RS: &str = r#"//! Created by Final Forge: the application and its main form.

// A windowed program: no console window opens with it.  (Run from Final
// Forge, its printed output still shows in the Output pane.)
#![windows_subsystem = "windows"]

mod $MODULE;

use ccl::prelude::*;

fn main() {
    // Only the classes the form uses are registered, and so linked in.
    let mut app = App::lean(ccl::widgetsets::default_widgetset(Vec::new()));
    $MODULE::register_classes(&mut app.classes);
    // Bind the event handlers by the names the .rfm uses.
    $MODULE::register(&mut app.methods);
    let form = app.create_form::<Form>();
    match ccl::rfm::load_into(&mut app, form, include_str!("$RFM")) {
        Ok(report) => {
            for w in report.warnings {
                eprintln!("$RFM: {w}");
            }
        }
        Err(e) => {
            // A GUI program has no stderr: say it where the user can see it.
            app.handle_exception(format!("$RFM: {e}"));
            return;
        }
    }
    app.show_form(form);
    app.run();
}
"#;

/// The `src/main.rs` earlier versions wrote for the form of unit `module`.
pub fn legacy_main_rs(module: &str, rfm_file: &str) -> String {
    LEGACY_MAIN_RS
        .replace("$MODULE", module)
        .replace("$RFM", rfm_file)
}

/// `src/main.rs` of a project whose one form is `form` in unit `module`.
pub fn main_rs(module: &str, form: &str) -> String {
    super::project::main_rs(&[super::project::Unit::new(
        module,
        &form_struct_for(form),
        true,
    )])
}

/// Creates the project files in `dir` (keeps files that exist) and returns
/// where the form goes (`src/unit1.rfm`).
pub fn create_project(dir: &Path, form: &str) -> std::io::Result<PathBuf> {
    let src = dir.join("src");
    std::fs::create_dir_all(&src)?;
    let cargo = dir.join("Cargo.toml");
    if !cargo.exists() {
        std::fs::write(&cargo, cargo_toml(&package_name(dir)))?;
        seed_cargo_lock(dir);
    }
    let rfm = src.join("unit1.rfm");
    let main = src.join("main.rs");
    if !main.exists() {
        std::fs::write(&main, main_rs(&unit_module(&rfm), form))?;
    }
    let unit = companion_path(&rfm);
    if !unit.exists() {
        std::fs::write(&unit, new_file(form, &rfm.to_string_lossy()))?;
    }
    Ok(rfm)
}

/// A `main.rs` Final Forge wrote before programs linked only the classes
/// their form uses: `App::lean` and the unit's `register_classes`.
/// `None` for a file that has them, or that Final Forge did not write.
pub fn lean_main(text: &str, module: &str) -> Option<String> {
    let old = "let mut app = App::new(ccl::widgetsets::default_widgetset(Vec::new()));";
    let ours = text.starts_with("//! Created by Final Forge")
        || text.starts_with("//! Created by the CCL IDE");
    let at = text
        .find(old)
        .filter(|_| ours && !text.contains("register_classes"))?;
    let indent: String = text[..at].chars().rev().take_while(|c| *c == ' ').collect();
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let new = format!(
        "let mut app = App::lean(ccl::widgetsets::default_widgetset(Vec::new()));{eol}{indent}{module}::register_classes(&mut app.classes);"
    );
    Some(text.replacen(old, &new, 1))
}

/// A `main.rs` Final Forge wrote before programs were windowed, made
/// windowed (`#![windows_subsystem = "windows"]` after its doc comment,
/// so no console window opens with the program).  `None` for a file that
/// has the attribute, or that Final Forge did not write.
pub fn windowed_main(text: &str) -> Option<String> {
    let ours = text.starts_with("//! Created by Final Forge")
        || text.starts_with("//! Created by the CCL IDE");
    if !ours || text.contains("windows_subsystem") {
        return None;
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    // After the leading `//!` lines.
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if !line.starts_with("//!") {
            break;
        }
        at += line.len();
    }
    let mut out = text.to_string();
    out.insert_str(at, &format!("{eol}// A windowed program: no console window opens with it.{eol}#![windows_subsystem = \"windows\"]{eol}"));
    Some(out)
}

/// Brings the project in `dir` up to date for the form `rfm` (Delphi's
/// Save All saving the .dpr): writes `Cargo.toml` and `src/main.rs` when
/// they are missing, keeps the `ccl` dependency lean (no IDE features,
/// plus `code-editor-core` and the grammars its `CodeEdit`s' languages
/// need when the form has one) and gives the
/// manifest an optimized release profile when it has none.
/// Returns the files written.
pub fn ensure_project_files(dir: &Path, rfm: &Path, form: &str) -> std::io::Result<Vec<PathBuf>> {
    let mut written = Vec::new();
    let rfm_text = forms::read_if_exists(rfm)?.unwrap_or_default();
    let cargo = dir.join("Cargo.toml");
    if !cargo.exists() {
        std::fs::write(&cargo, cargo_toml(&package_name(dir)))?;
        seed_cargo_lock(dir);
        written.push(cargo.clone());
    }
    let manifest = forms::read_if_exists(&cargo)?.unwrap_or_default();
    let features = project_features(dir, rfm, &manifest);
    let text = lean_ccl_dependency(&manifest, &features).unwrap_or_else(|| manifest.clone());
    let text = with_release_profile(&text).unwrap_or(text);
    let text = with_dev_profile(&text).unwrap_or(text);
    let text = with_fast_release_profile(&text).unwrap_or(text);
    let text = with_unix_gtk(&text).unwrap_or(text);
    let text = crate::designer::codegen::with_ccl_path_checked(
        &text,
        &ccl_path(),
        crate::designer::codegen::ccl_path_is_explicit(),
    )
    .map_or(text, |(t, _)| t);
    if text != manifest {
        forms::save_unit(&cargo, &text)?;
        if !written.contains(&cargo) {
            written.push(cargo.clone());
        }
    }
    let unit = companion_path(rfm);
    if !unit.exists() {
        std::fs::write(&unit, new_file(form, &rfm.to_string_lossy()))?;
        written.push(unit);
    }
    // `main.rs` lists the forms that live in `src` (their units are its
    // modules).
    let main = dir.join("src").join("main.rs");
    let in_src = rfm.parent().is_some_and(|p| same_file(p, &dir.join("src")));
    let unit_info = super::project::unit_for(rfm, &rfm_text);
    let icons = project_icons(dir, rfm);
    if !main.exists() && in_src {
        let text = super::project::main_rs(unit_info.as_slice());
        let text = with_feature_registrations(&text, &features).unwrap_or(text);
        let text = with_icon_registrations(&text, &icons).unwrap_or(text);
        std::fs::write(&main, text)?;
        written.push(main);
    } else if let Ok(old) = std::fs::read_to_string(&main) {
        let text = windowed_main(&old).unwrap_or_else(|| old.clone());
        let text = lean_main(&text, &unit_module(rfm)).unwrap_or(text);
        let text = unit_info
            .as_ref()
            .and_then(|u| super::project::upgrade_legacy(&text, &u.form))
            .unwrap_or(text);
        let text = match &unit_info {
            Some(u) if in_src => super::project::add_unit(&text, u).unwrap_or(text),
            _ => text,
        };
        let text = with_feature_registrations(&text, &features).unwrap_or(text);
        let text = with_icon_registrations(&text, &icons).unwrap_or(text);
        if text != old {
            forms::save_unit(&main, &text)?;
            written.push(main);
        }
    }
    Ok(written)
}

/// Adds a stub for every `(method, event, args type)` the form uses that
/// the unit lacks, so the project compiles and every event is bound.
pub fn sync_handlers(
    unit: &Path,
    form: &str,
    handlers: &[(String, String, &str, String)],
) -> std::io::Result<()> {
    forms::unit_or_new(unit, || {
        new_file(form, &unit.with_extension("rfm").to_string_lossy())
    })?;
    for (method, event, args, sender) in handlers {
        ensure_typed_handler(unit, form, method, event, args, sender)?;
    }
    Ok(())
}

/// The line range (0-based, end exclusive) of function `fname` in `text`:
/// its doc comment, signature and body, plus one blank line before it.
/// Braces in strings, characters and comments are not counted; `None` if
/// the body does not close.
fn handler_span(text: &str, fname: &str) -> Option<(usize, usize)> {
    let sig = fn_line(text, fname)?;
    let lines: Vec<&str> = text.lines().collect();
    let code = code_mask(text);
    let sig_at = if sig == 0 {
        0
    } else {
        text.match_indices('\n').nth(sig - 1)?.0 + 1
    };
    let mut depth = 0i32;
    let mut close = None;
    for (i, ch) in text.bytes().enumerate().skip(sig_at) {
        if !code[i] {
            continue;
        }
        match ch {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let end = text[..close?].matches('\n').count() + 1;
    let mut start = sig;
    while start > 0
        && (lines[start - 1].trim_start().starts_with("///")
            || lines[start - 1].trim_start().starts_with("#[handler("))
    {
        start -= 1;
    }
    if start > 0 && lines[start - 1].trim().is_empty() {
        start -= 1;
    }
    Some((start, end))
}

/// The function `method` is registered with in `text`, else the name the
/// IDE would give it.
fn handler_fn(text: &str, method: &str) -> String {
    registered_fn(text, method).unwrap_or_else(|| handler_fn_name(method))
}

/// The 0-based line where handler `method` is defined in `text` (its
/// registered function, else the one the IDE would name).
pub fn handler_line(text: &str, method: &str) -> Option<usize> {
    fn_line(text, &handler_fn(text, method))
}

/// Whether the handler `method` in `path` has code in its body (anything
/// but blank lines and comments).
pub fn handler_has_code(path: &Path, method: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Some((start, end)) = handler_span(&text, &handler_fn(&text, method)) else {
        return false;
    };
    let block: Vec<&str> = text.lines().skip(start).take(end - start).collect();
    let joined = block.join("\n");
    let code = code_mask(&joined);
    let (Some(a), Some(b)) = (joined.find('{'), joined.rfind('}')) else {
        return false;
    };
    joined[a + 1..b]
        .char_indices()
        .any(|(i, c)| code[a + 1 + i] && !c.is_whitespace())
}

/// Removes handler `method` and its registration from `path`, but only
/// when its body is empty: code the programmer wrote is never deleted
/// (Delphi also only drops empty handlers).  Returns whether anything was
/// removed.
pub fn remove_handler(path: &Path, method: &str) -> std::io::Result<bool> {
    let Some(text) = forms::read_if_exists(path)? else {
        return Ok(false);
    };
    if handler_has_code(path, method) {
        return Ok(false);
    }
    let fname = handler_fn(&text, method);
    // Another method sharing the function keeps it.
    let shared = registrations(&text)
        .iter()
        .any(|r| r.function == fname && !ccl::event::same_method(&r.method, method));
    let span = if shared {
        None
    } else {
        handler_span(&text, &fname)
    };
    // The registration statement's lines (it may be wrapped over several).
    let reg_lines = registrations(&text)
        .into_iter()
        .find(|r| ccl::event::same_method(&r.method, method) && !r.method_style)
        .map(|r| {
            (
                text[..r.span.0].matches('\n').count(),
                text[..r.span.1].matches('\n').count() + 1,
            )
        });
    let mut out = Vec::new();
    let mut removed = false;
    for (i, l) in text.lines().enumerate() {
        if span.is_some_and(|(a, b)| i >= a && i < b)
            || reg_lines.is_some_and(|(a, b)| i >= a && i < b)
        {
            removed = true;
            continue;
        }
        out.push(l);
    }
    if removed {
        // A CRLF file stays CRLF (`lines` dropped the `\r`s).
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        forms::save_unit(path, &(out.join(eol) + eol))?;
    }
    Ok(removed)
}

/// The Rust code generation, offered to the designer through [`crate::designer::codegen::CodegenProvider`].
pub struct RustCodegen;

impl crate::designer::codegen::CodegenProvider for RustCodegen {
    fn project_main_rs(&self, units: &[Unit]) -> String {
        super::project::main_rs(units)
    }
    fn project_is_managed(&self, text: &str) -> bool {
        super::project::is_managed(text)
    }
    fn project_modules(&self, text: &str) -> Vec<String> {
        super::project::modules(text)
    }
    fn project_auto_created(&self, text: &str) -> Vec<(String, String)> {
        super::project::auto_created(text)
    }
    fn project_add_unit(&self, text: &str, unit: &Unit) -> Option<String> {
        super::project::add_unit(text, unit)
    }
    fn project_add_unit_first(&self, text: &str, unit: &Unit) -> Option<String> {
        super::project::add_unit_first(text, unit)
    }
    fn project_remove_unit(&self, text: &str, module: &str) -> Option<String> {
        super::project::remove_unit(text, module)
    }
    fn project_upgrade_legacy(&self, text: &str, form_struct: &str) -> Option<String> {
        super::project::upgrade_legacy(text, form_struct)
    }
    fn project_unit_for(&self, rfm: &Path, rfm_text: &str) -> Option<Unit> {
        super::project::unit_for(rfm, rfm_text)
    }
    fn style_style_of(&self, main: &str) -> Option<String> {
        super::style::style_of(main)
    }
    fn style_style_file_of(&self, main: &str) -> Option<String> {
        super::style::style_file_of(main)
    }
    fn style_has_style(&self, main: &str) -> bool {
        super::style::has_style(main)
    }
    fn style_with_style(&self, main: &str, style: Option<&str>) -> Option<String> {
        super::style::with_style(main, style)
    }
    fn style_with_style_file(&self, main: &str, style: &str, file: &str) -> Option<String> {
        super::style::with_style_file(main, style, file)
    }
    fn companion_path(&self, rfm: &Path) -> PathBuf {
        companion_path(rfm)
    }
    fn handler_fn_name(&self, method: &str) -> String {
        handler_fn_name(method)
    }
    fn event_args_type_for(&self, app: &ccl::App, class: &str, event: &str) -> &'static str {
        event_args_type_for(app, class, event)
    }
    fn event_args_type(&self, event: &str) -> &'static str {
        event_args_type(event)
    }
    fn new_file(&self, form: &str, rfm: &str) -> String {
        new_file(form, rfm)
    }
    fn sender_type_for(&self, app: &ccl::App, class: &str) -> String {
        sender_type_for(app, class)
    }
    fn ensure_typed_handler(
        &self,
        path: &Path,
        form: &str,
        method: &str,
        event: &str,
        args: &str,
        sender: &str,
    ) -> std::io::Result<usize> {
        ensure_typed_handler(path, form, method, event, args, sender)
    }
    fn form_struct_name(&self, text: &str) -> Option<String> {
        form_struct_name(text)
    }
    fn form_struct_for(&self, form: &str) -> String {
        form_struct_for(form)
    }
    fn sync_form_struct(
        &self,
        path: &Path,
        form: &str,
        fields: &[(String, String)],
    ) -> std::io::Result<bool> {
        sync_form_struct(path, form, fields)
    }
    fn unit_handlers(&self, text: &str) -> Vec<UnitHandler> {
        unit_handlers(text)
    }
    fn same_type(&self, a: &str, b: &str) -> bool {
        same_type(a, b)
    }
    fn find_project(&self, rfm: &Path) -> Option<PathBuf> {
        find_project(rfm)
    }
    fn cargo_toml(&self, name: &str) -> String {
        cargo_toml(name)
    }
    fn with_icon_registrations(&self, main: &str, names: &[&str]) -> Option<String> {
        with_icon_registrations(main, names)
    }
    fn with_feature_registrations(&self, main: &str, features: &[&str]) -> Option<String> {
        with_feature_registrations(main, features)
    }
    fn project_features(&self, dir: &Path, rfm: &Path, manifest: &str) -> Vec<&'static str> {
        project_features(dir, rfm, manifest)
    }
    fn project_widgetset(&self, manifest: &str) -> &'static str {
        project_widgetset(manifest)
    }
    fn with_project_widgetset(&self, manifest: &str, gtk: bool) -> Option<String> {
        with_project_widgetset(manifest, gtk)
    }
    fn with_unix_gtk(&self, manifest: &str) -> Option<String> {
        with_unix_gtk(manifest)
    }
    fn lean_ccl_dependency(&self, manifest: &str, features: &[&str]) -> Option<String> {
        lean_ccl_dependency(manifest, features)
    }
    fn create_project(&self, dir: &Path, form: &str) -> std::io::Result<PathBuf> {
        create_project(dir, form)
    }
    fn ensure_project_files(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
    ) -> std::io::Result<Vec<PathBuf>> {
        ensure_project_files(dir, rfm, form)
    }
    fn sync_handlers(
        &self,
        unit: &Path,
        form: &str,
        handlers: &[(String, String, &str, String)],
    ) -> std::io::Result<()> {
        sync_handlers(unit, form, handlers)
    }
    fn with_fast_release_profile(&self, manifest: &str) -> Option<String> {
        with_fast_release_profile(manifest)
    }
    fn with_dev_profile(&self, manifest: &str) -> Option<String> {
        with_dev_profile(manifest)
    }
    fn with_release_profile(&self, manifest: &str) -> Option<String> {
        with_release_profile(manifest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designer::codegen::with_ccl_path;
    use crate::designer::codegen::{
        bundled_ccl_dir_in, ccl_missing_in, install_root_in, install_root_with, is_ccl_dir,
        seed_cargo_lock_from,
    };

    #[test]
    fn handler_and_type_names_follow_the_event_and_class() {
        crate::register();
        assert_eq!(handler_fn_name("Button1Click"), "button1_click");
        assert_eq!(handler_fn_name("FormCloseQuery"), "form_close_query");
        assert_eq!(handler_fn_name("OKButtonClick"), "ok_button_click");
        assert_eq!(event_args_type("OnClick"), "()");
        assert_eq!(event_args_type("OnKeyDown"), "KeyArgs");
        assert_eq!(
            companion_path(Path::new("a/unit1.rfm")),
            PathBuf::from("a/unit1.rs")
        );
    }

    /// A unit as Final Forge wrote them before `#[ccl::handlers]`: free
    /// functions and registration lines (still supported).
    fn old_unit(path: &Path) {
        let text = format!(
            "//! Event handlers of Form1 (unit1.rfm).\n\n#![allow(unused_variables)]\n\nuse ccl::prelude::*;\nuse ccl::MethodTable;\n\n/// Registers the handlers under the names the `.rfm` file uses.\npub fn register(methods: &mut MethodTable) {{\n    {MARKER}\n}}\n"
        );
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_new_project_compiles_its_parts_together() {
        crate::register();
        let dir = std::env::temp_dir()
            .join(format!("ccl-project-{}", std::process::id()))
            .join("My App");
        let _ = std::fs::remove_dir_all(&dir);
        let rfm = create_project(&dir, "Form1").unwrap();
        assert_eq!(rfm, dir.join("src").join("unit1.rfm"));
        let toml = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(
            toml.contains("name = \"my-app\"") && toml.contains("ccl = { path = "),
            "{toml}"
        );
        let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
        assert!(
            main.contains("mod unit1;")
                && main.contains("unit1::register(&mut app.methods);")
                && main.contains("unit1::Form1::create(&mut app)"),
            "{main}"
        );
        assert_eq!(find_project(&rfm), Some(dir.clone()));
        sync_handlers(
            &companion_path(&rfm),
            "Form1",
            &[(
                "Button1Click".into(),
                "OnClick".into(),
                "()",
                "dyn Component".into(),
            )],
        )
        .unwrap();
        assert!(
            std::fs::read_to_string(dir.join("src/unit1.rs"))
                .unwrap()
                .contains("    fn button1_click(&mut self, sender: &mut dyn Component) {")
        );
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn only_empty_handlers_are_removed_with_their_registration() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("ccl-codegen-rm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("unit1.rs");
        old_unit(&path);
        ensure_handler(&path, "Form1", "Button1Click", "OnClick", "()").unwrap();
        ensure_handler(&path, "Form1", "Button2Click", "OnClick", "()").unwrap();
        ensure_handler(&path, "Form1", "Button3Click", "OnClick", "()").unwrap();
        assert!(!handler_has_code(&path, "Button1Click"));
        // Code in a body is noticed, braces in strings and comments are not
        // counted, and code is never removed.
        let text = std::fs::read_to_string(&path).unwrap().replacen(
            "args: &mut ()) {
    
}",
            "args: &mut ()) {
    println!(\"{{ brace\"); let c = '{'; // }
}",
            1,
        );
        std::fs::write(&path, text).unwrap();
        assert!(handler_has_code(&path, "Button1Click"));
        assert!(!remove_handler(&path, "Button1Click").unwrap());
        // Comments alone are not code; rustfmt-wrapped registrations go too.
        let text = std::fs::read_to_string(&path).unwrap().replacen(
            "methods.register::<()>(\"Button2Click\", button2_click);",
            "methods
        .register::<()>(\"Button2Click\", button2_click);",
            1,
        );
        std::fs::write(&path, text).unwrap();
        assert!(remove_handler(&path, "Button2Click").unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("button2_click") && !text.contains("Button2Click"),
            "{text}"
        );
        assert!(
            text.contains("pub fn button1_click(")
                && text.contains("let c = '{'; // }")
                && text.contains("pub fn button3_click("),
            "{text}"
        );
        assert!(text.contains("\"Button3Click\", button3_click"), "{text}");
        assert!(!remove_handler(&path, "Button2Click").unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn handler_names_never_clash() {
        crate::register();
        assert_eq!(handler_fn_name("Type"), "type_");
        assert_eq!(handler_fn_name("Self"), "self_");
        // A keyword of edition 2024 (the projects' edition).
        assert_eq!(handler_fn_name("Gen"), "gen_");
        let dir = std::env::temp_dir().join(format!("ccl-codegen-clash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("unit1.rs");
        old_unit(&path);
        ensure_handler(&path, "Form1", "Button1_Click", "OnClick", "()").unwrap();
        // The same handler however it is spelled (case and underscores).
        ensure_handler(&path, "Form1", "button1Click", "OnClick", "()").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("(\"Button1_Click\", button1_click)") && !text.contains("button1Click"),
            "{text}"
        );
        assert_eq!(text.matches("pub fn button1_click").count(), 1, "{text}");
        // A function the programmer made private is still found.
        std::fs::write(
            &path,
            text.replace("pub fn button1_click(", "fn button1_click("),
        )
        .unwrap();
        ensure_handler(&path, "Form1", "Button1_Click", "OnClick", "()").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path)
                .unwrap()
                .matches("fn button1_click(")
                .count(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn renaming_a_handler_renames_its_code() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("ccl-codegen-ren-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("unit1.rs");
        old_unit(&path);
        ensure_handler(&path, "Form1", "Button1Click", "OnClick", "()").unwrap();
        assert!(rename_handler(&path, "Button1Click", "OkClick").unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("(\"OkClick\", ok_click)")
                && text.contains("pub fn ok_click(")
                && !text.contains("button1"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn units_written_before_the_rename_still_get_handlers() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("ccl-old-marker-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let unit = dir.join("unit1.rs");
        old_unit(&unit);
        let old = std::fs::read_to_string(&unit)
            .unwrap()
            .replace(MARKER, OLD_MARKER);
        std::fs::write(&unit, &old).unwrap();
        ensure_handler(&unit, "Form1", "Button1Click", "OnClick", "()").unwrap();
        let text = std::fs::read_to_string(&unit).unwrap();
        let reg = text
            .find("(\"Button1Click\", button1_click)")
            .expect("registered");
        assert!(reg < text.find(OLD_MARKER).unwrap(), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn programs_open_no_console_window() {
        crate::register();
        assert!(main_rs("unit1", "Form1").contains("#![windows_subsystem = \"windows\"]"));
        let old = "//! Created by Final Forge: the application and its main form.\n\nmod unit1;\n";
        let new = windowed_main(old).unwrap();
        assert!(new.starts_with("//! Created by Final Forge: the application and its main form.\n\n// A windowed program"), "{new}");
        assert!(
            new.contains("#![windows_subsystem = \"windows\"]\n\nmod unit1;"),
            "{new}"
        );
        assert_eq!(windowed_main(&new), None, "once");
        assert_eq!(windowed_main("fn main() {}\n"), None, "not ours");
    }

    #[test]
    fn programs_link_only_the_classes_their_form_uses() {
        crate::register();
        assert!(
            main_rs("unit1", "Form1").contains("App::lean(")
                && main_rs("unit1", "Form1").contains("unit1::register_classes(&mut app.classes);")
        );
        let old = "//! Created by Final Forge: the application and its main form.\n\nfn main() {\n    let mut app = App::new(ccl::widgetsets::default_widgetset(Vec::new()));\n    unit1::register(&mut app.methods);\n}\n";
        let lean = lean_main(old, "unit1").unwrap();
        assert!(lean.contains("    let mut app = App::lean(ccl::widgetsets::default_widgetset(Vec::new()));\n    unit1::register_classes(&mut app.classes);\n    unit1::register("), "{lean}");
        assert_eq!(lean_main(&lean, "unit1"), None, "once");
        assert_eq!(
            lean_main(
                "fn main() { App::new(ccl::widgetsets::default_widgetset(Vec::new())); }",
                "unit1"
            ),
            None,
            "not ours"
        );
    }

    #[test]
    fn apps_take_ccl_without_the_ide() {
        crate::register();
        assert!(cargo_toml("app").contains("default-features = false"));
        let old = "[package]\nname = \"app\"\n\n[dependencies]\nccl = { path = \"C:/code/CCL\" }\n";
        let new = lean_ccl_dependency(old, &[]).unwrap();
        assert!(
            new.contains("ccl = { path = \"C:/code/CCL\", default-features = false }\n"),
            "{new}"
        );
        assert_eq!(lean_ccl_dependency(&new, &[]), None, "already lean");
        let with = lean_ccl_dependency(&new, &["code-editor-core", "code-editor-rust"]).unwrap();
        assert!(with.contains("default-features = false, features = [\"code-editor-core\", \"code-editor-rust\"] }"), "{with}");
        // Other shapes are left alone.
        assert_eq!(
            lean_ccl_dependency("[dependencies.ccl]\npath = \"x\"\n", &[]),
            None
        );
        // A CodeEdit: the editor and its language's grammar (Rust when the
        // form sets none; plain text needs none).
        assert_eq!(
            features_for_form("object Form1: Form\n  object CodeEdit1: CodeEdit\n  end\nend\n"),
            vec!["code-editor-core", "code-editor-rust"]
        );
        assert_eq!(
            features_for_form(
                "object Form1: Form\n  object A: CodeEdit\n    Language = clPython\n  end\n  object P: Panel\n    object B: CodeEdit\n      Language = clTsx\n    end\n  end\n  object C: CodeEdit\n    Language = clNone\n  end\nend\n"
            ),
            vec![
                "code-editor-core",
                "code-editor-python",
                "code-editor-typescript"
            ]
        );
        assert_eq!(
            code_language_features(
                "e.set_language(CodeLanguage::Nim); CodeLanguage::None; ccl::extra::CodeLanguage::Sql"
            ),
            vec!["code-editor-nim", "code-editor-sql"]
        );
        assert!(
            features_for_form("object Form1: Form\n  object Edit1: Edit\n  end\nend\n").is_empty()
        );
        // FireDAC-style components bring their own features.
        assert_eq!(
            features_for_form(
                "object D: DataModule\n  object BatchMove1: BatchMove\n  end\n  object LocalSQL1: LocalSQL\n  end\n  object Q: LocalSQLQuery\n  end\nend\n"
            ),
            vec!["db-batchmove", "db-localsql"]
        );
        assert_eq!(
            features_for_form(
                "object D: DataModule\n  object Db: PostgreSQLConnection\n  end\n  object P: StoredProc\n  end\n  object M: MetaInfoQuery\n  end\n  object A: EventAlerter\n  end\n  object Q: PostgreSQLQuery\n    SQL.Strings = (\n      'select {fn UCASE(name)} from &tab')\n  end\nend\n"
            ),
            vec![
                "db-postgres",
                "db-storedproc",
                "db-metainfo",
                "db-events",
                "db-macros"
            ]
        );
        assert_eq!(
            features_for_form(
                "object D: DataModule\n  object Db: MySQLConnection\n    LoginPrompt = True\n    AutoReconnect = True\n    OnLost = db_lost\n  end\n  object T: TraceFile\n  end\nend\n"
            ),
            vec!["db-mysql", "db-trace", "db-reconnect", "db-login"]
        );
        assert_eq!(
            features_for_form(
                "object D: DataModule\n  object Db: SQLiteConnection\n    CmdExecMode = amAsync\n    AfterExecute = db_after\n  end\nend\n"
            ),
            vec!["db-sqlite", "db-async"]
        );
        assert_eq!(
            features_for_form(
                "object D: DataModule\n  object Db: PostgreSQLConnection\n    Pooled = True\n    PoolMaximumItems = 8\n  end\nend\n"
            ),
            vec!["db-postgres", "db-pool"]
        );
        assert_eq!(
            features_for_form(
                "object D: DataModule\n  object Db: SQLiteConnection\n    CmdExecTimeout = 500\n  end\nend\n"
            ),
            vec!["db-sqlite"],
            "the default mode needs nothing"
        );
        assert_eq!(
            features_for_form(
                "object D: DataModule\n  object T: SQLiteTable\n    FetchOptions.Mode = fmOnDemand\n    FetchOptions.RowsetSize = 100\n  end\nend\n"
            ),
            vec!["db-sqlite", "db-fetch"]
        );
        // Exact decimals, GUIDs and time zones: the types only they have.
        let typed = |t: &str| {
            format!(
                "object D: DataModule\n  object T: SQLiteTable\n    Fields = <\n      item\n        FieldName = 'x'\n        DataType = {t}\n      end>\n  end\nend\n"
            )
        };
        assert_eq!(
            features_for_form(&typed("ftFMTBcd")),
            vec!["db-sqlite", "db-decimal"]
        );
        assert_eq!(
            features_for_form(&typed("ftBCD")),
            vec!["db-sqlite", "db-decimal"]
        );
        assert_eq!(
            features_for_form(&typed("ftGuid")),
            vec!["db-sqlite", "db-datetime"]
        );
        assert_eq!(
            features_for_form(&typed("ftTimeStampOffset")),
            vec!["db-sqlite", "db-datetime"]
        );
        // ... but `ftDate` and `ftCurrency` named text and floats before: they stay so.
        assert_eq!(features_for_form(&typed("ftDate")), vec!["db-sqlite"]);
        assert_eq!(features_for_form(&typed("ftCurrency")), vec!["db-sqlite"]);
        assert_eq!(
            features_for_form(
                "object Form1: Form\n  object T: SQLiteTable\n  end\n  object Q: CSVDataSet\n  end\n  object G: DBGrid\n  end\nend\n"
            ),
            vec!["db-sqlite", "db-csv"]
        );
        assert_eq!(
            features_for_form("object Form1: Form\n  object N: DBNavigator\n  end\nend\n"),
            vec!["db"]
        );
        assert_eq!(
            features_for_form(
                "object Data: DataModule\n  object Pg: PostgreSQLConnection\n  end\n  object My: MySQLQuery\n  end\n  object O: ODBCTable\n  end\nend\n"
            ),
            vec!["db-postgres", "db-mysql", "db-odbc"]
        );
        // The .NET gap components, and a grid's extras by what it sets.
        assert_eq!(
            features_for_form(
                "object Form1: Form\n  object L: ActionList\n    object C: CommandAction\n    end\n  end\n  object U: UndoStack\n  end\nend\n"
            ),
            vec!["commands", "undo"]
        );
        assert_eq!(
            features_for_form(
                "object Form1: Form\n  object G: StringGrid\n    Columns = <\n      item\n        Style = csLink\n      end>\n  end\nend\n"
            ),
            vec!["grid-extras"]
        );
        assert_eq!(
            features_for_form(
                "object Form1: Form\n  object G: StringGrid\n    OnGetCellText = GGetCellText\n  end\nend\n"
            ),
            vec!["grid-extras"]
        );
        assert!(features_for_form("object Form1: Form\n  object G: StringGrid\n    Columns = <\n      item\n        Style = csText\n      end>\n  end\nend\n").is_empty());
    }

    #[test]
    fn a_project_follows_ccl_path() {
        crate::register();
        let old = r#"[package]
name = "app"

[dependencies]
ccl = { path = "C:/old/CCL/crates/ccl", default-features = false }
python4rust = { path = "C:/old/CCL/packages/python" }
other = { path = "C:/old/CCL-x" }

[target.'cfg(not(windows))'.dependencies]
ccl = { path = "C:\\old\\CCL\\", default-features = false, features = ["gtk"] }
"#;
        let new = with_ccl_path(old, "D:\\tools\\ccl\\").unwrap();
        let want = r#"[package]
name = "app"

[dependencies]
ccl = { path = "D:/tools/ccl/crates/ccl", default-features = false }
python4rust = { path = "D:/tools/ccl/packages/python" }
other = { path = "C:/old/CCL-x" }

[target.'cfg(not(windows))'.dependencies]
ccl = { path = "D:/tools/ccl/crates/ccl", default-features = false, features = ["gtk"] }
"#;
        assert_eq!(new, want);
        assert_eq!(with_ccl_path(&new, "D:/tools/ccl"), None, "already there");
        assert_eq!(
            with_ccl_path(
                "[dependencies]\nccl = { path = \"../..\" }\n",
                "D:/tools/ccl"
            ),
            None,
            "a relative path stays"
        );
        assert_eq!(
            with_ccl_path("[dependencies]\nserde = \"1\"\n", "D:/tools/ccl"),
            None,
            "no CCL"
        );
        assert_eq!(
            with_ccl_path(
                "[dependencies]\nccl = { path = \"/home/me/ccl\" }\n",
                "/opt/ccl"
            )
            .unwrap(),
            "[dependencies]\nccl = { path = \"/opt/ccl/crates/ccl\" }\n"
        );
        assert!(cargo_toml("app").contains(&format!(
            "ccl = {{ path = \"{}\"",
            ccl_crate_dir(&ccl_path())
        )));
        assert!(
            is_ccl_dir(Path::new(ccl::SOURCE_DIR))
                && !is_ccl_dir(&Path::new(ccl::SOURCE_DIR).join("ide"))
        );
    }

    /// An installed Final Forge finds the CCL bundled beside its executable
    /// (not the folder it was compiled in); a build without one keeps the
    /// CCL it was built from.
    #[test]
    fn the_ccl_bundled_beside_the_executable_is_the_one_in_use() {
        crate::register();
        let exe_dir = std::env::temp_dir().join(format!("ccl-install-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&exe_dir);
        std::fs::create_dir_all(&exe_dir).unwrap();
        // No bundle (a development build in `target`): the compiled-in CCL.
        assert_eq!(install_root_in(Some(&exe_dir)), ccl::SOURCE_DIR);
        assert_eq!(install_root_in(None), ccl::SOURCE_DIR);
        assert_eq!(bundled_ccl_dir_in(&exe_dir), None);
        // REL-22: a new project gets the bundle's lock file, and never overwrites its own.
        {
            let ccl_dir = exe_dir.join("lock-ccl");
            let project = exe_dir.join("lock-project");
            std::fs::create_dir_all(&ccl_dir).unwrap();
            std::fs::create_dir_all(&project).unwrap();
            std::fs::write(ccl_dir.join("Cargo.lock"), "# bundled\n").unwrap();
            assert!(seed_cargo_lock_from(&project, &ccl_dir));
            assert_eq!(
                std::fs::read_to_string(project.join("Cargo.lock")).unwrap(),
                "# bundled\n"
            );
            std::fs::write(project.join("Cargo.lock"), "# mine\n").unwrap();
            assert!(!seed_cargo_lock_from(&project, &ccl_dir));
            assert_eq!(
                std::fs::read_to_string(project.join("Cargo.lock")).unwrap(),
                "# mine\n"
            );
        }
        // REL-13: no bundle and a compiled-in folder that does not exist: CCL is missing; a real one is not.
        assert!(ccl_missing_in(Some(&exe_dir), "<not-bundled>"));
        // A folder named `ccl` that is not CCL's is not a bundle either.
        std::fs::create_dir_all(exe_dir.join("ccl").join("crates").join("ccl")).unwrap();
        std::fs::write(
            exe_dir
                .join("ccl")
                .join("crates")
                .join("ccl")
                .join("Cargo.toml"),
            "[package]\nname = \"other\"\n",
        )
        .unwrap();
        assert_eq!(bundled_ccl_dir_in(&exe_dir), None);
        // CCL's own Cargo.toml makes it the bundle.
        std::fs::write(
            exe_dir
                .join("ccl")
                .join("crates")
                .join("ccl")
                .join("Cargo.toml"),
            "[package]\nname = \"ccl\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        assert_eq!(bundled_ccl_dir_in(&exe_dir), Some(exe_dir.join("ccl")));
        assert_eq!(
            install_root_in(Some(&exe_dir)),
            exe_dir.join("ccl").to_string_lossy()
        );
        let _ = std::fs::remove_dir_all(&exe_dir);
    }

    /// A build made on another machine (its compiled-in folder is not here) and run from inside a CCL checkout,
    /// such as `dist/<server>/windows-release`, uses that checkout instead of the other machine's path.
    #[test]
    fn a_build_without_a_bundle_finds_the_ccl_checkout_above_it() {
        let root = std::env::temp_dir().join(format!("ccl-checkout-above-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let exe_dir = root.join("dist").join("server").join("windows-release");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let elsewhere = "/home/someone/code/FinalForge";
        assert_eq!(
            install_root_with(Some(&exe_dir), elsewhere),
            elsewhere,
            "no checkout: the compiled-in path"
        );
        assert!(ccl_missing_in(Some(&exe_dir), elsewhere));
        std::fs::create_dir_all(root.join("crates").join("ccl")).unwrap();
        std::fs::write(
            root.join("crates").join("ccl").join("Cargo.toml"),
            "[package]\nname = \"ccl\"\n",
        )
        .unwrap();
        assert_eq!(
            install_root_with(Some(&exe_dir), elsewhere),
            root.to_string_lossy()
        );
        assert!(!ccl_missing_in(Some(&exe_dir), elsewhere));
        assert_eq!(
            install_root_with(Some(&exe_dir), ccl::SOURCE_DIR),
            ccl::SOURCE_DIR,
            "a real compiled-in CCL comes first"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn apps_get_an_optimized_release_profile_once() {
        crate::register();
        assert!(cargo_toml("app").contains(
            "[profile.release]\nopt-level = 3\nlto = \"fat\"\ncodegen-units = 1\nstrip = true\n"
        ));
        let old = "[package]\nname = \"app\"\n\n[dependencies]\nccl = { path = \"x\" }\n";
        let new = with_release_profile(old).unwrap();
        assert!(
            new.starts_with(old) && new.ends_with("strip = true\n"),
            "{new}"
        );
        assert_eq!(with_release_profile(&new), None, "once");
        assert_eq!(
            with_release_profile("[profile.release]\nopt-level = 1\n"),
            None,
            "the project's own wins"
        );
    }

    #[test]
    fn apps_get_a_lean_debug_profile_for_their_dependencies_once() {
        crate::register();
        let new = cargo_toml("app");
        assert!(
            new.contains("[profile.dev.package.\"*\"]\ndebug = false\n"),
            "{new}"
        );
        assert!(
            new.parse::<toml_edit::DocumentMut>().is_ok(),
            "valid TOML: {new}"
        );
        assert_eq!(with_dev_profile(&new), None, "a new project has it");
        let old = "[package]\nname = \"app\"\n\n[dependencies]\nccl = { path = \"x\" }\n\n[profile.dev]\nopt-level = 1\n";
        let added = with_dev_profile(old).unwrap();
        assert!(
            added.starts_with(old.trim_end())
                && added.contains("[profile.dev.package.\"*\"]\ndebug = false"),
            "{added}"
        );
        assert!(added.parse::<toml_edit::DocumentMut>().is_ok(), "{added}");
        assert_eq!(with_dev_profile(&added), None, "once");
        assert_eq!(
            with_dev_profile("[profile.dev.package.\"*\"]\ndebug = 1\n"),
            None,
            "the project's own wins"
        );
    }

    #[test]
    fn apps_get_a_release_configuration_without_lto_once() {
        crate::register();
        let new = cargo_toml("app");
        assert!(new.contains("[profile.release-fast]\ninherits = \"release\"\nlto = false\ncodegen-units = 16\nincremental = true\n"), "{new}");
        assert_eq!(
            with_fast_release_profile(&new),
            None,
            "a new project has it"
        );
        let old = "[package]\nname = \"app\"\n\n[profile.release]\nlto = \"fat\"\n";
        let added = with_fast_release_profile(old).unwrap();
        assert!(
            added.starts_with(old.trim_end()) && added.parse::<toml_edit::DocumentMut>().is_ok(),
            "{added}"
        );
        assert_eq!(with_fast_release_profile(&added), None, "once");
        assert_eq!(
            with_fast_release_profile("[profile.release-fast]\nopt-level = 1\n"),
            None,
            "the project's own wins"
        );
        // The build configurations dialog lists it, inheriting from release.
        let c = crate::designer::configs::read_configs(&new);
        assert!(
            c.iter()
                .any(|x| x.display_name() == "release-fast"
                    && x.inherits.as_deref() == Some("release")),
            "{:?}",
            c.iter().map(|x| x.display_name()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_form_struct_follows_the_designer() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("ccl-codegen-form-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("unit1.rs");
        let _ = std::fs::remove_file(&path);
        let f = |v: &[(&str, &str)]| {
            v.iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect::<Vec<_>>()
        };
        sync_form_struct(
            &path,
            "Form1",
            &f(&[("Edit1", "Edit"), ("Button1", "Button")]),
        )
        .unwrap();
        ensure_typed_handler(&path, "Form1", "Button1Click", "OnClick", "()", "Button").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(form_struct_name(&text).as_deref(), Some("Form1"));
        assert!(text.contains("    pub Form1 in \"unit1.rfm\" {\n        Edit1: Edit,\n        Button1: Button,\n    }\n}"), "{text}");
        assert!(text.contains("#[ccl::handlers]\nimpl Form1 {\n    /// Handles `OnClick` (`Button1Click` in the form).\n    fn button1_click(&mut self, sender: &mut Button) {\n"), "{text}");
        assert!(
            text.find("\nccl::form!").unwrap() < text.find("\n#[ccl::handlers]").unwrap(),
            "the form's components first: {text}"
        );
        // A renamed control: the list follows, the code around it stays.
        assert!(
            sync_form_struct(
                &path,
                "Form1",
                &f(&[("NameEdit", "Edit"), ("Button1", "Button")])
            )
            .unwrap()
        );
        let text2 = std::fs::read_to_string(&path).unwrap();
        assert!(
            text2.contains("        NameEdit: Edit,\n") && !text2.contains("Edit1: Edit"),
            "{text2}"
        );
        assert_eq!(text2.matches("ccl::form!").count(), 1);
        assert!(
            !sync_form_struct(
                &path,
                "Form1",
                &f(&[("NameEdit", "Edit"), ("Button1", "Button")])
            )
            .unwrap(),
            "unchanged"
        );
        assert_eq!(form_struct_for("Form"), "FormControls");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_form_handlers_move_to_the_form_view() {
        crate::register();
        let old = "pub fn button1_click(app: &mut App, form: Form1, sender: &mut Button, args: &mut ()) {\n    app[form.Edit1].set_text(\"x\");\n    let f = form.form;\n    self.form.x();\n}\n";
        let new = migrate_form_handlers(old, "Form1");
        assert_eq!(
            new,
            "pub fn button1_click(app: &mut Form1, sender: &mut Button, args: &mut ()) {\n    app.Edit1().set_text(\"x\");\n    let f = app.controls().form;\n    self.form.x();\n}\n"
        );
        assert_eq!(
            migrate_form_handlers("fn f(form: X) { form.a }", "Form1"),
            "fn f(form: X) { form.a }",
            "only units with the old handlers"
        );
    }

    #[test]
    fn typed_handlers_take_their_sender_as_its_class() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("ccl-codegen-typed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("unit1.rs");
        old_unit(&path);
        ensure_typed_handler(&path, "Form1", "Button1Click", "OnClick", "()", "Button").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("methods.register_for(\"Button1Click\", button1_click);"),
            "{text}"
        );
        assert!(
            text.contains(
                "pub fn button1_click(app: &mut App, sender: &mut Button, args: &mut ()) {"
            ),
            "{text}"
        );
        assert_eq!(
            registered_fn(&text, "Button1Click").as_deref(),
            Some("button1_click")
        );
        // Renaming and removing find the typed registration too.
        assert!(rename_handler(&path, "Button1Click", "OkClick").unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("methods.register_for(\"OkClick\", ok_click);")
                && text.contains("pub fn ok_click("),
            "{text}"
        );
        assert!(remove_handler(&path, "OkClick").unwrap());
        assert!(!std::fs::read_to_string(&path).unwrap().contains("ok_click"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn handlers_are_added_once() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("ccl-codegen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("unit1.rs");
        old_unit(&path);
        let line = ensure_handler(&path, "Form1", "Button1Click", "OnClick", "()").unwrap();
        let again = ensure_handler(&path, "Form1", "Button1Click", "OnClick", "()").unwrap();
        assert_eq!(line, again);
        ensure_handler(&path, "Form1", "Edit1KeyDown", "OnKeyDown", "KeyArgs").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("pub fn button1_click(").count(), 1);
        assert!(text.contains("    methods.register::<()>(\"Button1Click\", button1_click);\n    methods.register::<KeyArgs>(\"Edit1KeyDown\", edit1_key_down);\n    // rust-studio:"), "{text}");
        // The stub moved down by the second registration line.
        let line = ensure_handler(&path, "Form1", "Button1Click", "OnClick", "()").unwrap();
        assert!(
            text.lines()
                .nth(line - 2)
                .unwrap()
                .starts_with("pub fn button1_click(")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paint_handlers_take_the_canvas() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("ccl-codegen-paint-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A method of the form view.
        let path = dir.join("unit1.rs");
        let _ = std::fs::remove_file(&path);
        let line = ensure_typed_handler(
            &path,
            "Form1",
            "PaintBox1Paint",
            "OnPaint",
            "PaintArgs",
            "ccl::extctrls::PaintBox",
        )
        .unwrap();
        assert_eq!(
            line,
            ensure_typed_handler(
                &path,
                "Form1",
                "PaintBox1Paint",
                "OnPaint",
                "PaintArgs",
                "ccl::extctrls::PaintBox"
            )
            .unwrap(),
            "once"
        );
        let text = std::fs::read_to_string(&path).unwrap();
        let sig = "fn paint_box1_paint(&self, sender: &ccl::extctrls::PaintBox, canvas: &mut dyn Canvas, args: &mut PaintArgs) {";
        assert_eq!(
            text.lines().nth(line - 2).map(str::trim),
            Some(sig),
            "{text}"
        );
        assert_eq!(
            registered_fn(&text, "PaintBox1Paint").as_deref(),
            Some("paint_box1_paint")
        );
        let h = unit_handlers(&text);
        assert!(
            h.iter().any(|h| h.method == "paint_box1_paint"
                && h.sender == "ccl::extctrls::PaintBox"
                && h.args == "PaintArgs"),
            "{h:?}"
        );
        assert!(rename_handler(&path, "PaintBox1Paint", "BoardPaint").unwrap());
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("fn board_paint(&self, sender: &ccl::extctrls::PaintBox, canvas")
        );
        assert!(remove_handler(&path, "BoardPaint").unwrap());
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("board_paint")
        );
        // A free function with its registration (older units).
        let old = dir.join("unit2.rs");
        old_unit(&old);
        ensure_typed_handler(
            &old,
            "Form1",
            "PaintBox1Paint",
            "OnPaint",
            "PaintArgs",
            "PaintBox",
        )
        .unwrap();
        let text = std::fs::read_to_string(&old).unwrap();
        assert!(
            text.contains("methods.register_paint_for(\"PaintBox1Paint\", paint_box1_paint);"),
            "{text}"
        );
        assert!(text.contains("pub fn paint_box1_paint(app: &App, sender: &PaintBox, canvas: &mut dyn Canvas, args: &mut PaintArgs) {"), "{text}");
        assert_eq!(
            unit_handlers(&text),
            vec![UnitHandler {
                method: "paint_box1_paint".into(),
                sender: "PaintBox".into(),
                args: "PaintArgs".into()
            }]
        );
        assert_eq!(event_args_type("OnDrawItem"), "DrawItemArgs");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn handlers_are_methods_of_the_form() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("ccl-codegen-methods-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("unit1.rs");
        let _ = std::fs::remove_file(&path);
        let line = ensure_typed_handler(&path, "Form1", "Button1Click", "OnClick", "()", "Button")
            .unwrap();
        assert_eq!(
            line,
            ensure_typed_handler(&path, "Form1", "Button1Click", "OnClick", "()", "Button")
                .unwrap(),
            "once"
        );
        ensure_typed_handler(
            &path,
            "Form1",
            "Edit1KeyPress",
            "OnKeyPress",
            "KeyPressArgs",
            "Edit",
        )
        .unwrap();
        // A name that matches the function's but for case needs no attribute.
        ensure_typed_handler(&path, "Form1", "OKButtonClick", "OnClick", "()", "Button").unwrap();
        // New names are the function's own: nothing to say.
        ensure_typed_handler(&path, "Form1", "button2_click", "OnClick", "()", "Button").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(
                "    fn edit1_key_press(&mut self, sender: &mut Edit, args: &mut KeyPressArgs) {\n"
            ),
            "{text}"
        );
        assert!(text.contains("    /// Handles `OnClick` (`OKButtonClick` in the form).\n    fn ok_button_click(&mut self, sender: &mut Button) {\n"), "{text}");
        assert!(text.contains("    /// Handles `OnClick`.\n    fn button2_click(&mut self, sender: &mut Button) {\n"), "{text}");
        assert!(
            !text.contains("register_form") && !text.contains("pub fn register("),
            "the macro registers: {text}"
        );
        assert_eq!(
            text.lines().nth(line - 2).map(str::trim),
            Some("fn button1_click(&mut self, sender: &mut Button) {")
        );
        assert_eq!(
            registered_fn(&text, "OKButtonClick").as_deref(),
            Some("ok_button_click")
        );
        assert_eq!(method_name_of("button1_click"), "Button1Click");
        // Renaming follows (the attribute goes once the name derives).
        assert!(rename_handler(&path, "OKButtonClick", "SaveClick").unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("    /// Handles `OnClick` (`SaveClick` in the form).\n    fn save_click(&mut self, sender: &mut Button) {\n") && !text.contains("OKButton"), "{text}");
        // Another spelling of the same name is no rename.
        assert!(!rename_handler(&path, "SaveClick", "Save_Click").unwrap());
        assert!(rename_handler(&path, "SaveClick", "save_all_click").unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("    /// Handles `OnClick`.\n    fn save_all_click("),
            "{text}"
        );
        // An empty one goes; one with code stays.
        assert!(remove_handler(&path, "save_all_click").unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("save_all_click"), "{text}");
        std::fs::write(&path, text.replace("    fn button1_click(&mut self, sender: &mut Button) {\n        \n", "    fn button1_click(&mut self, sender: &mut Button) {\n        sender.set_caption(\"x\");\n")).unwrap();
        assert!(
            handler_has_code(&path, "Button1Click")
                && !remove_handler(&path, "Button1Click").unwrap()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_escaped_quote_character_is_one_literal() {
        // `'\''` then `'{'`: that brace is not code, the last one is.
        let text = "let q = ['\\'','{']; }";
        let mask = code_mask(text);
        let braces: Vec<usize> = text.match_indices(['{', '}']).map(|(i, _)| i).collect();
        assert_eq!(
            braces.iter().map(|&i| mask[i]).collect::<Vec<_>>(),
            [false, true]
        );
    }

    #[test]
    fn manifest_rewriters_keep_crlf_and_bom() {
        let base = "[package]\nname = \"a\"\nversion = \"0.1.0\"\n\n[dependencies]\nccl = { path = \"../ccl\" }\n";
        let crlf = base.replace('\n', "\r\n");
        let bom = format!("\u{FEFF}{crlf}");
        let lf_only = |t: &str| !t.replace("\r\n", "").contains('\n');
        for m in [&crlf, &bom] {
            for out in [
                with_release_profile(m),
                with_dev_profile(m),
                with_fast_release_profile(m),
                with_project_widgetset(m, true),
                with_unix_gtk(m),
            ] {
                let out = out.expect("changes the manifest");
                assert!(lf_only(&out), "{out:?}");
                assert_eq!(out.starts_with('\u{FEFF}'), m.starts_with('\u{FEFF}'));
            }
        }
        // LF files are written as before.
        assert!(!with_release_profile(base).unwrap().contains('\r'));
    }

    #[test]
    fn rust_names_a_handler_after_its_component_and_event() {
        use crate::lang::FormUnits;
        crate::register();
        assert_eq!(
            crate::lang::rust::RustUnits.handler_name("Button1Click"),
            "button1_click"
        );
        assert_eq!(
            crate::lang::rust::RustUnits.handler_name("button1Click"),
            "button1_click"
        );
    }

    #[test]
    fn rust_names_new_components_in_lower_case() {
        use crate::lang::FormUnits;
        assert!(crate::lang::rust::RustUnits.lowercase_names());
    }
}
