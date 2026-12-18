//! Form files: the header of an `.rfm`, the ancestors a form inherits, the unit clause that names them.

use std::path::{Path, PathBuf};

/// The first line of a form's text, split: `(keyword, name, class)`.
pub fn header(text: &str) -> Option<(String, String, String)> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("//"))?;
    let (keyword, rest) = line.split_once(char::is_whitespace)?;
    let (name, class) = rest.split_once(':')?;
    Some((
        keyword.to_ascii_lowercase(),
        name.trim().to_string(),
        class.trim().to_string(),
    ))
}

/// The ancestor form a descendant's text names (`inherited Form2: Form1`
/// gives `Form1`).
pub fn ancestor_name(text: &str) -> Option<String> {
    header(text)
        .filter(|(k, _, _)| k == "inherited")
        .map(|(_, _, c)| c)
}

/// The form's name in its text.
pub fn form_name(text: &str) -> Option<String> {
    header(text).map(|(_, n, _)| n)
}

/// The `.rfm` in `dir` whose form is named `form`.
pub fn find_form_file(dir: &Path, form: &str) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("rfm")))
        .collect();
    files.sort();
    files.into_iter().find(|p| {
        std::fs::read_to_string(p)
            .ok()
            .and_then(|t| form_name(&t))
            .is_some_and(|n| n.eq_ignore_ascii_case(form))
    })
}

/// The forms of the folder `dir` a new form can inherit: `(file, form)`
/// for each form (not data modules or frames).
pub fn inheritable_forms(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("rfm")));
    files.sort();
    files
        .into_iter()
        .filter_map(|p| {
            let (keyword, name, class) = header(&std::fs::read_to_string(&p).ok()?)?;
            (keyword == "inherited" || ccl::component::same_class(&class, "Form"))
                .then_some((p, name))
        })
        .collect()
}

/// The texts and files of the ancestors of the form `form` inherits (its
/// `.rfm` is in `dir`), the first ancestor first.
pub fn chain(dir: &Path, ancestor: &str) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let (mut files, mut texts): (Vec<PathBuf>, Vec<String>) = (Vec::new(), Vec::new());
    let mut want = ancestor.to_string();
    loop {
        let file = find_form_file(dir, &want)
            .ok_or_else(|| format!("the ancestor form {want} is not in {}", dir.display()))?;
        if files.contains(&file) {
            return Err(format!("{want} inherits itself"));
        }
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let next = ancestor_name(&text);
        files.insert(0, file);
        texts.insert(0, text);
        match next {
            Some(n) => want = n,
            None => return Ok((files, texts)),
        }
    }
}

/// The `inherits` clause of the unit of the form in `rfm` (`crate::unit1::Form1`)
/// when it inherits a form of its folder.
pub fn inherits_clause(rfm: &Path) -> Option<String> {
    let text = std::fs::read_to_string(rfm).ok()?;
    let ancestor = ancestor_name(&text)?;
    let file = find_form_file(rfm.parent()?, &ancestor)?;
    let module = crate::codegen::unit_module(&file);
    let code = std::fs::read_to_string(crate::codegen::companion_path(&file)).unwrap_or_default();
    let name = crate::codegen::form_struct_name(&code)
        .unwrap_or_else(|| crate::codegen::form_struct_for(&ancestor));
    Some(format!("crate::{module}::{name}"))
}
