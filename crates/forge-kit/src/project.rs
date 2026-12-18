//! The marker-delimited unit list of a project's `main.rs` (the units a program declares and creates): the format and its
//! edits belong to the language that writes the projects (Rust's), offered through [`super::codegen::CodegenProvider`]; this
//! module keeps the names the designer calls.

/// A unit of the project: its module (`unit2`) and the struct its
/// `ccl::form!` declares (`Form2`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    pub module: String,
    pub form: String,
    /// Created when the program starts (Delphi's auto-create forms).
    pub auto_create: bool,
}

impl Unit {
    pub fn new(module: &str, form: &str, auto_create: bool) -> Unit {
        Unit {
            module: module.to_string(),
            form: form.to_string(),
            auto_create,
        }
    }
}

use std::path::Path;

pub fn main_rs(units: &[Unit]) -> String {
    match super::codegen::provider() {
        Some(p) => p.project_main_rs(units),
        None => String::new(),
    }
}

pub fn is_managed(text: &str) -> bool {
    match super::codegen::provider() {
        Some(p) => p.project_is_managed(text),
        None => false,
    }
}

pub fn modules(text: &str) -> Vec<String> {
    match super::codegen::provider() {
        Some(p) => p.project_modules(text),
        None => Vec::new(),
    }
}

pub fn auto_created(text: &str) -> Vec<(String, String)> {
    match super::codegen::provider() {
        Some(p) => p.project_auto_created(text),
        None => Vec::new(),
    }
}

pub fn add_unit(text: &str, unit: &Unit) -> Option<String> {
    match super::codegen::provider() {
        Some(p) => p.project_add_unit(text, unit),
        None => None,
    }
}

pub fn add_unit_first(text: &str, unit: &Unit) -> Option<String> {
    match super::codegen::provider() {
        Some(p) => p.project_add_unit_first(text, unit),
        None => None,
    }
}

pub fn remove_unit(text: &str, module: &str) -> Option<String> {
    match super::codegen::provider() {
        Some(p) => p.project_remove_unit(text, module),
        None => None,
    }
}

pub fn upgrade_legacy(text: &str, form_struct: &str) -> Option<String> {
    match super::codegen::provider() {
        Some(p) => p.project_upgrade_legacy(text, form_struct),
        None => None,
    }
}

pub fn unit_for(rfm: &Path, rfm_text: &str) -> Option<Unit> {
    match super::codegen::provider() {
        Some(p) => p.project_unit_for(rfm, rfm_text),
        None => None,
    }
}
