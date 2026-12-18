//! The project's `src/main.rs` as Final Forge keeps it (Delphi's `.dpr`):
//! the units' modules, their registration (classes and event handlers),
//! and the forms created at start-up, the first of them the main form.
//! Final Forge edits only the lines between its `// rust-studio:`
//! markers; the rest of the file is yours.
//!
//! ```text
//! // rust-studio: modules
//! mod unit1;
//! mod unit2;
//! // rust-studio: end of modules
//! ...
//!     // rust-studio: units
//!     unit1::register_classes(&mut app.classes);
//!     unit1::register(&mut app.methods);
//!     ...
//!     // rust-studio: forms (created at start-up; the first form is the main form)
//!     if unit1::Form1::create(&mut app).is_none() {
//!         return;
//!     }
//!     unit2::Form2::create(&mut app);
//!     // rust-studio: end
//! ```

use std::path::Path;

const MODULES: &str = "// rust-studio: modules";
const MODULES_END: &str = "// rust-studio: end of modules";
const UNITS: &str = "// rust-studio: units";
const FORMS: &str = "// rust-studio: forms";
const END: &str = "// rust-studio: end";

pub use crate::designer::project::Unit;

/// `src/main.rs` of a new project with `units`.
pub fn main_rs(units: &[Unit]) -> String {
    let mut text = String::from(
        "//! Created by Final Forge: the program and its forms (the project file,\n\
         //! Delphi's .dpr).  Final Forge keeps the lists between its\n\
         //! `rust-studio:` lines; the rest is yours.\n\
         \n\
         // A windowed program: no console window opens with it.  (Run from Final\n\
         // Forge, its printed output still shows in the Output pane.)\n\
         #![windows_subsystem = \"windows\"]\n\
         \n",
    );
    text.push_str(&format!(
        "{MODULES}\n{MODULES_END}\n\nuse ccl::prelude::*;\n\nfn main() {{\n"
    ));
    text.push_str("    // Only the classes the forms use are registered, and so linked in.\n");
    text.push_str("    let mut app = App::lean(ccl::widgetsets::default_widgetset(Vec::new()));\n");
    text.push_str(&format!("    {UNITS}\n    {FORMS} (created at start-up; the first form is the main form)\n    {END}\n    app.run();\n}}\n"));
    units.iter().fold(text, |t, u| add_unit(&t, u).unwrap_or(t))
}

/// Whether `text` has Final Forge's lists.
pub fn is_managed(text: &str) -> bool {
    [MODULES, MODULES_END, UNITS, FORMS, END]
        .iter()
        .all(|m| text.contains(m))
}

/// The line index of the first line whose trimmed text starts with `marker`.
fn marker_line(lines: &[String], marker: &str, from: usize) -> Option<usize> {
    (from..lines.len()).find(|&i| {
        lines[i].trim_start().starts_with(marker)
            && !(marker == END && lines[i].trim_start().starts_with(MODULES_END))
    })
}

fn split(text: &str) -> (Vec<String>, &'static str) {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    (text.lines().map(str::to_string).collect(), eol)
}

fn join(lines: &[String], eol: &str, original: &str) -> String {
    let mut out = lines.join(eol);
    if original.ends_with('\n') {
        out.push_str(eol);
    }
    out
}

/// The indentation of the line at `i`.
fn indent_of(lines: &[String], i: usize) -> String {
    lines[i].chars().take_while(|c| c.is_whitespace()).collect()
}

/// The modules listed, in order.
pub fn modules(text: &str) -> Vec<String> {
    let (lines, _) = split(text);
    let Some(a) = marker_line(&lines, MODULES, 0) else {
        return Vec::new();
    };
    // After the start (a hand-edited file may have them the other way round).
    let Some(b) = marker_line(&lines, MODULES_END, a + 1) else {
        return Vec::new();
    };
    lines[a + 1..b]
        .iter()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("mod ")
                .and_then(|m| m.strip_suffix(';'))
                .map(|m| m.trim().to_string())
        })
        .collect()
}

/// The units created at start-up, in order: `(module, struct)`.
pub fn auto_created(text: &str) -> Vec<(String, String)> {
    let (lines, _) = split(text);
    let Some(a) = marker_line(&lines, FORMS, 0) else {
        return Vec::new();
    };
    let Some(b) = marker_line(&lines, END, a + 1) else {
        return Vec::new();
    };
    lines[a + 1..b]
        .iter()
        .filter_map(|l| {
            let at = l.find("::create(")?;
            let path = l[..at].trim().trim_start_matches("if ").trim();
            let (module, form) = path.split_once("::")?;
            Some((module.to_string(), form.to_string()))
        })
        .collect()
}

/// `text` with `unit` added (its module, its registration, and its
/// creation when it is auto-created); `None` when it has no lists or
/// already has the unit as asked.
pub fn add_unit(text: &str, unit: &Unit) -> Option<String> {
    if !is_managed(text) {
        return None;
    }
    let (mut lines, eol) = split(text);
    let mut changed = false;
    // The module, in the order units are added.
    if !modules(text).contains(&unit.module) {
        let end = marker_line(&lines, MODULES_END, 0)?;
        lines.insert(end, format!("mod {};", unit.module));
        changed = true;
    }
    // Its classes and handlers.
    let reg = format!("{}::register(&mut app.methods);", unit.module);
    if !lines.iter().any(|l| l.trim() == reg) {
        let forms = marker_line(&lines, FORMS, 0)?;
        let indent = indent_of(&lines, forms);
        lines.insert(
            forms,
            format!(
                "{indent}{}::register_classes(&mut app.classes);",
                unit.module
            ),
        );
        lines.insert(forms + 1, format!("{indent}{reg}"));
        changed = true;
    }
    // Its creation.
    let listed = auto_created(&join(&lines, eol, text))
        .iter()
        .any(|(m, _)| *m == unit.module);
    if unit.auto_create && !listed {
        let forms = marker_line(&lines, FORMS, 0)?;
        let end = marker_line(&lines, END, forms + 1)?;
        let indent = indent_of(&lines, forms);
        let first = !lines[forms + 1..end]
            .iter()
            .any(|l| l.contains("::create("));
        let call = format!("{}::{}::create(&mut app)", unit.module, unit.form);
        if first {
            // The main form: without it there is no program.
            lines.splice(
                end..end,
                [
                    format!("{indent}if {call}.is_none() {{"),
                    format!("{indent}    return;"),
                    format!("{indent}}}"),
                ],
            );
        } else {
            lines.insert(end, format!("{indent}{call};"));
        }
        changed = true;
    }
    changed.then(|| join(&lines, eol, text))
}

/// [`add_unit`] for a unit created before the forms (a data module, which
/// the forms may use): its creation goes first, and it is never the main
/// form.
pub fn add_unit_first(text: &str, unit: &Unit) -> Option<String> {
    let registered = add_unit(
        text,
        &Unit {
            auto_create: false,
            ..unit.clone()
        },
    );
    let base = registered.clone().unwrap_or_else(|| text.to_string());
    if !is_managed(&base) {
        return None;
    }
    if !unit.auto_create || auto_created(&base).iter().any(|(m, _)| *m == unit.module) {
        return registered;
    }
    let (mut lines, eol) = split(&base);
    let forms = marker_line(&lines, FORMS, 0)?;
    let indent = indent_of(&lines, forms);
    lines.insert(
        forms + 1,
        format!("{indent}{}::{}::create(&mut app);", unit.module, unit.form),
    );
    Some(join(&lines, eol, &base))
}

/// The module of the main form (the one whose creation is checked).
fn main_module(text: &str) -> Option<String> {
    let (lines, _) = split(text);
    let forms = marker_line(&lines, FORMS, 0)?;
    let end = marker_line(&lines, END, forms + 1)?;
    lines[forms + 1..end].iter().find_map(|l| {
        l.trim()
            .strip_prefix("if ")
            .and_then(|r| r.split_once("::"))
            .map(|(m, _)| m.to_string())
    })
}

/// `text` without unit `module` (Project > Remove from Project).
pub fn remove_unit(text: &str, module: &str) -> Option<String> {
    if !is_managed(text) {
        return None;
    }
    let (lines, eol) = split(text);
    let was_main = main_module(text).is_some_and(|m| m == module);
    let prefix = format!("{module}::");
    let mut out: Vec<String> = Vec::new();
    let mut skip_block = 0;
    for l in &lines {
        let t = l.trim();
        if skip_block > 0 {
            skip_block -= 1;
            continue;
        }
        if t == format!("mod {module};") || t.starts_with(&prefix) {
            continue;
        }
        if t.starts_with(&format!("if {prefix}")) && t.ends_with('{') {
            // `if unitN::FormN::create(&mut app).is_none() { return; }`
            skip_block = 2;
            continue;
        }
        out.push(l.clone());
    }
    let mut text2 = join(&out, eol, text);
    if was_main {
        // The next form created becomes the main one.
        text2 = promote_first(&text2);
    }
    (text2 != text).then_some(text2)
}

/// The first form created made the main one (with its `is_none` check).
fn promote_first(text: &str) -> String {
    let (mut lines, eol) = split(text);
    let Some(forms) = marker_line(&lines, FORMS, 0) else {
        return text.to_string();
    };
    let Some(end) = marker_line(&lines, END, forms + 1) else {
        return text.to_string();
    };
    if lines[forms + 1..end]
        .iter()
        .any(|l| l.trim_start().starts_with("if "))
    {
        return text.to_string();
    }
    if let Some(i) = (forms + 1..end).find(|&i| lines[i].contains("::create(")) {
        let indent = indent_of(&lines, i);
        let call = lines[i].trim().trim_end_matches(';').to_string();
        lines.splice(
            i..=i,
            [
                format!("{indent}if {call}.is_none() {{"),
                format!("{indent}    return;"),
                format!("{indent}}}"),
            ],
        );
    }
    join(&lines, eol, text)
}

/// The single-form `main.rs` earlier versions of Final Forge wrote, and
/// the module and form file it runs.
fn legacy_shape(text: &str) -> Option<(String, String)> {
    if !(text.starts_with("//! Created by Final Forge")
        || text.starts_with("//! Created by the CCL IDE"))
        || is_managed(text)
    {
        return None;
    }
    let module = text
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("mod ")
                .and_then(|m| m.strip_suffix(';'))
        })?
        .to_string();
    let at = text.find("include_str!(\"")? + "include_str!(\"".len();
    let file = text[at..].split('"').next()?.to_string();
    Some((module, file))
}

/// A `main.rs` written for one form by an earlier Final Forge, as the
/// project file of today with that unit; `None` when it is not one, or
/// when you changed it (then it is left alone).
pub fn upgrade_legacy(text: &str, form_struct: &str) -> Option<String> {
    let (module, file) = legacy_shape(text)?;
    let norm = |t: &str| t.replace("\r\n", "\n");
    let legacy = super::codegen::legacy_main_rs(&module, &file);
    (norm(text) == norm(&legacy)).then(|| {
        let new = main_rs(&[Unit::new(&module, form_struct, true)]);
        if text.contains("\r\n") {
            new.replace('\n', "\r\n")
        } else {
            new
        }
    })
}

/// The unit of the form `rfm` for the project file: its module, its
/// struct (from its code file), and whether it is created at start-up
/// (not an MDI child, which the program creates as it needs them).
pub fn unit_for(rfm: &Path, rfm_text: &str) -> Option<Unit> {
    let unit = super::codegen::companion_path(rfm);
    let code = std::fs::read_to_string(&unit).ok()?;
    let form = super::codegen::form_struct_name(&code)?;
    let mdi_child = rfm_text
        .lines()
        .any(|l| l.trim().eq_ignore_ascii_case("FormStyle = fsMDIChild"));
    Some(Unit {
        module: crate::designer::codegen::unit_module(rfm),
        form,
        auto_create: !mdi_child,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_are_added_listed_and_removed() {
        crate::register();
        let text = main_rs(&[Unit::new("unit1", "Form1", true)]);
        assert!(
            text.contains("mod unit1;\n// rust-studio: end of modules"),
            "{text}"
        );
        assert!(text.contains("    unit1::register_classes(&mut app.classes);\n    unit1::register(&mut app.methods);\n    // rust-studio: forms"), "{text}");
        assert!(text.contains("    if unit1::Form1::create(&mut app).is_none() {\n        return;\n    }\n    // rust-studio: end\n    app.run();"), "{text}");
        assert_eq!(modules(&text), ["unit1"]);
        let two = add_unit(&text, &Unit::new("unit2", "Form2", true)).unwrap();
        assert!(
            two.contains("    unit2::Form2::create(&mut app);\n    // rust-studio: end"),
            "{two}"
        );
        assert_eq!(
            auto_created(&two),
            [
                ("unit1".to_string(), "Form1".to_string()),
                ("unit2".into(), "Form2".into())
            ]
        );
        assert_eq!(
            add_unit(&two, &Unit::new("unit2", "Form2", true)),
            None,
            "once"
        );
        // A data module is created first, and is not the main form.
        let dm = add_unit_first(&two, &Unit::new("datamodule1", "DataModule1", true)).unwrap();
        assert!(
            dm.contains(
                "// rust-studio: forms (created at start-up; the first form is the main form)
    datamodule1::DataModule1::create(&mut app);
    if unit1::Form1::create"
            ),
            "{dm}"
        );
        assert_eq!(main_module(&dm).as_deref(), Some("unit1"));
        // An MDI child is registered but not created.
        let three = add_unit(&two, &Unit::new("child", "ChildForm", false)).unwrap();
        assert!(
            three.contains("mod child;")
                && three.contains("child::register(&mut app.methods);")
                && !three.contains("ChildForm::create"),
            "{three}"
        );
        // Removing the main form makes the next one main.
        let rest = remove_unit(&three, "unit1").unwrap();
        assert!(!rest.contains("unit1"), "{rest}");
        assert!(
            rest.contains(
                "    if unit2::Form2::create(&mut app).is_none() {\n        return;\n    }"
            ),
            "{rest}"
        );
        assert_eq!(modules(&rest), ["unit2", "child"]);
        // CRLF files stay CRLF.
        let crlf = text.replace('\n', "\r\n");
        assert!(
            add_unit(&crlf, &Unit::new("unit2", "Form2", true))
                .unwrap()
                .contains("mod unit2;\r\n")
        );
        // A main.rs without the lists is left alone.
        assert_eq!(
            add_unit("fn main() {}\n", &Unit::new("unit2", "Form2", true)),
            None
        );
    }

    #[test]
    fn the_widgetset_is_the_project_s_and_unix_systems_get_gtk() {
        crate::register();
        use super::super::codegen::*;
        let m = cargo_toml("app");
        assert_eq!(project_widgetset(&m), "native");
        let gtk = with_project_widgetset(&m, true).unwrap();
        assert!(
            gtk.contains(
                "[package.metadata.rust-studio]
widgetset = \"gtk\""
            ),
            "{gtk}"
        );
        assert_eq!(project_widgetset(&gtk), "gtk");
        assert_eq!(with_project_widgetset(&gtk, true), None);
        let unix = with_unix_gtk(&gtk).unwrap();
        assert!(
            unix.contains("[target.\"cfg(not(windows))\".dependencies]")
                && unix.contains("features = [\"gtk\"]"),
            "{unix}"
        );
        assert_eq!(with_unix_gtk(&unix), None, "once");
        // The lean rewrite of `[dependencies]` leaves the Unix entry alone.
        let lean = lean_ccl_dependency(&unix, &["prefer-gtk"]).unwrap();
        assert!(
            lean.contains("features = [\"prefer-gtk\"] }") && lean.contains("features = [\"gtk\"]"),
            "{lean}"
        );
    }

    #[test]
    fn the_single_form_main_of_earlier_versions_is_upgraded_when_untouched() {
        crate::register();
        let old = super::super::codegen::legacy_main_rs("unit1", "unit1.rfm");
        let new = upgrade_legacy(&old, "Form1").unwrap();
        assert!(
            is_managed(&new) && new.contains("unit1::Form1::create(&mut app)"),
            "{new}"
        );
        assert_eq!(
            upgrade_legacy(
                &old.replace("app.run();", "println!(\"mine\");\n    app.run();"),
                "Form1"
            ),
            None,
            "edited by hand"
        );
        assert_eq!(upgrade_legacy(&new, "Form1"), None, "already");
    }
}
