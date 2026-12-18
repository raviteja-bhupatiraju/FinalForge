//! C++'s form units: the designer edits the `.rfm`; the C++ side is written by hand (no stubs are generated),
//! so this implementation never creates, rewrites or removes anything in a `.cpp` (LANG-03).  It only lets
//! the designer find the handlers the templates define (`static void on_<method>(CclApp*, ...)`).

use std::path::{Path, PathBuf};

use super::{FormUnits, UnitHandler};

/// C++'s form units (see the module docs).
pub struct CppUnits;

/// The `on_<Name>` functions defined at column 0 (`static void on_button1Click(`), with their 0-based line.
fn handler_functions(text: &str) -> Vec<(String, usize)> {
    text.lines()
        .enumerate()
        .filter_map(|(n, l)| {
            let rest = l.strip_prefix("static void on_")?;
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            (!name.is_empty() && rest[name.len()..].trim_start().starts_with('('))
                .then_some((name, n))
        })
        .collect()
}

impl FormUnits for CppUnits {
    fn unit_path(&self, rfm: &Path) -> PathBuf {
        rfm.with_extension("cpp")
    }
    fn handler_name(&self, method: &str) -> String {
        format!("on_{method}")
    }
    /// The C++ templates name components as values (`button1`, `label1`), like Rust.
    fn lowercase_names(&self) -> bool {
        true
    }
    fn new_unit(&self, _form: &str, _rfm: &str) -> String {
        String::new()
    }
    fn sync_components(
        &self,
        _unit: &Path,
        _form: &str,
        _fields: &[(String, String)],
    ) -> std::io::Result<bool> {
        Ok(false)
    }
    fn add_handler(
        &self,
        unit: &Path,
        _form: &str,
        method: &str,
        _event: &str,
        _args: &str,
        _sender: &str,
    ) -> std::io::Result<usize> {
        let text = super::forms::read_if_exists(unit)?.unwrap_or_default();
        if let Some(line) = self.handler_line(&text, method) {
            return Ok(line + 1);
        }
        let file = unit
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        Err(std::io::Error::other(format!(
            "C++ handlers are written by hand: add `static void on_{method}(CclApp*, CclId sender, CclArgs*, void* user)` to {file} and register it with ccl_register_method(app, \"{method}\", on_{method}, self)"
        )))
    }
    fn rename_handler(&self, _unit: &Path, _old: &str, _new: &str) -> std::io::Result<bool> {
        Ok(false)
    }
    fn handler_has_code(&self, unit: &Path, method: &str) -> bool {
        std::fs::read_to_string(unit)
            .ok()
            .is_some_and(|t| self.handler_line(&t, method).is_some())
    }
    fn remove_handler(&self, _unit: &Path, _method: &str) -> std::io::Result<bool> {
        Ok(false)
    }
    fn handlers(&self, text: &str) -> Vec<UnitHandler> {
        handler_functions(text)
            .into_iter()
            .map(|(method, _)| UnitHandler {
                method,
                sender: "Component".into(),
                args: "()".into(),
            })
            .collect()
    }
    fn handler_line(&self, text: &str, method: &str) -> Option<usize> {
        handler_functions(text)
            .into_iter()
            .find(|(name, _)| name == method || ccl::event::same_method(name, method))
            .map(|(_, line)| line)
    }
    fn create_project(&self, dir: &Path, _form: &str) -> std::io::Result<PathBuf> {
        super::cpp::create_project("cpp_application", dir).map(|_| dir.join("src"))
    }
    fn ensure_project_files(
        &self,
        _dir: &Path,
        _rfm: &Path,
        _form: &str,
    ) -> std::io::Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }
    fn main_file(&self, dir: &Path) -> Option<PathBuf> {
        Some(dir.join("src").join("main.cpp")).filter(|p| p.is_file())
    }
    fn project_units(&self, _main_text: &str) -> Vec<String> {
        Vec::new()
    }
    fn add_project_unit(
        &self,
        _dir: &Path,
        _rfm: &Path,
        _form: &str,
        _first: bool,
    ) -> std::io::Result<bool> {
        Ok(false)
    }
    fn remove_project_unit(&self, _main_text: &str, _module: &str) -> Option<String> {
        None
    }
    fn sync_handlers(
        &self,
        _unit: &Path,
        _form: &str,
        _handlers: &[(String, String, &str, String)],
    ) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cpp_form_gets_no_rust_unit_and_its_cpp_unit_survives_handler_sync() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("ff-lang03-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        super::super::cpp::create_project("cpp_button_demo", &dir).unwrap();
        let rfm = dir.join("src/unit1.rfm");
        let unit = crate::lang::form_units_for(&rfm).unit_path(&rfm);
        assert!(unit.ends_with("unit1.cpp"), "{unit:?}");
        let before = std::fs::read(&unit).unwrap();
        let units = crate::lang::form_units_for(&rfm);
        units
            .sync_handlers(
                &unit,
                "Form1",
                &[(
                    "button1Click".into(),
                    "OnClick".into(),
                    "()",
                    "Button".into(),
                )],
            )
            .unwrap();
        assert!(
            units
                .add_handler(&unit, "Form1", "button1Click", "OnClick", "()", "Button")
                .unwrap()
                > 1
        );
        assert!(
            units
                .add_handler(&unit, "Form1", "nothingHere", "OnClick", "()", "Button")
                .is_err()
        );
        assert!(!dir.join("src/unit1.rs").exists());
        assert_eq!(std::fs::read(&unit).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
