//! Sample projects of the languages: complete projects that live in the repository under
//! `samples/<language>/<name>/` and are offered by File > New Items > the language's category on the
//! Samples page.
//!
//! ONE mechanism for every language:
//!
//! 1. A sample is a folder `samples/<language>/<name>/` with the project's files and a `sample.toml`
//!    (`title = "..."`, `pitch = "one sentence"`, `open = "bin/main.ml"`, the file the editor opens).
//! 2. A language lists it in its own table of [`Sample`]s (`ocaml_samples::SAMPLES`), with
//!    [`sample_files!`] naming the files to embed (`include_str!`, so the IDE needs no files at run time).
//! 3. The language's `templates()` appends [`templates`] of its table and `create_from_template` calls
//!    [`create`] for keys that [`find`] a sample: the template key is `<language>_sample_<name>`.
//!
//! New Items puts every template whose key [`is_sample`] on the Samples page.  The unit test of a language
//! checks that each sample's files, `sample.toml` and README exist and that nothing is listed twice.

use std::path::{Path, PathBuf};

use super::ProjectTemplate;

/// A sample project of a language.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// The language's id (`ocaml`).
    pub lang: &'static str,
    /// The folder name under `samples/<language>/` (`hello_functional`).
    pub dir: &'static str,
    /// The text of its `sample.toml`.
    pub meta: &'static str,
    /// Its files: path inside the project and text.
    pub files: &'static [(&'static str, &'static str)],
}

/// Embeds the files of sample `$dir` of language `$lang`: `sample_files!("../../../..", "ocaml", "hello", ["dune-project", "bin/main.ml"])`.
/// `$up` leads from the file that calls the macro (include paths are relative to it) to the repository's root.
#[macro_export]
macro_rules! sample_files {
    ($up:literal, $lang:literal, $dir:literal, [$($f:literal),* $(,)?]) => {
        &[$(($f, include_str!(concat!($up, "/samples/", $lang, "/", $dir, "/", $f)))),*]
    };
}

/// The value of `key = "text"` in a `sample.toml` (quotes removed).
pub fn meta_value(meta: &str, key: &str) -> Option<String> {
    meta.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').replace("\\\"", "\"").to_string())
    })
}

impl Sample {
    /// The template key: `<language>_sample_<name>`.
    pub fn key(&self) -> String {
        format!("{}_sample_{}", self.lang, self.dir)
    }

    pub fn title(&self) -> String {
        meta_value(self.meta, "title").unwrap_or_else(|| self.dir.replace('_', " "))
    }

    pub fn pitch(&self) -> String {
        meta_value(self.meta, "pitch").unwrap_or_default()
    }

    /// The file the editor opens after the project is made.
    pub fn open(&self) -> String {
        meta_value(self.meta, "open").unwrap_or_else(|| "README.md".into())
    }
}

/// Whether template `key` is a sample (New Items lists it on the Samples page).
pub fn is_sample(key: &str) -> bool {
    key.contains("_sample_")
}

/// The sample of template `key` in `table`.
pub fn find(table: &'static [Sample], key: &str) -> Option<&'static Sample> {
    table.iter().find(|s| s.key() == key)
}

/// The templates of a language's samples: titled `<Language>: Sample: <title>`.  The strings live as long as
/// the program (templates are `'static`).
pub fn templates(language_name: &str, table: &'static [Sample]) -> Vec<ProjectTemplate> {
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    table
        .iter()
        .map(|s| ProjectTemplate {
            lang: s.lang,
            key: leak(s.key()),
            title: leak(format!("{language_name}: Sample: {}", s.title())),
            description: leak(s.pitch()),
            runs: true,
            form: false,
        })
        .collect()
}

/// Writes sample `s` into `dir` (files that exist are kept) and returns the file to open.
pub fn create(s: &Sample, dir: &Path) -> std::io::Result<PathBuf> {
    for (path, text) in s.files {
        let target = dir.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if !target.exists() {
            std::fs::write(&target, text)?;
        }
    }
    let open = dir.join(s.open());
    Ok(if open.is_file() {
        open
    } else {
        dir.join("README.md")
    })
}

/// Problems in a table: a missing `sample.toml` title or pitch, no README, a repeated folder, an `open` file that is not
/// one of the files.  Empty when the table is well formed (languages assert it in a test).
pub fn problems(table: &'static [Sample]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, s) in table.iter().enumerate() {
        if meta_value(s.meta, "title").is_none()
            || meta_value(s.meta, "pitch").is_none_or(|p| p.len() < 20)
        {
            out.push(format!(
                "{}: sample.toml needs a title and a pitch of a sentence",
                s.dir
            ));
        }
        if !s.files.iter().any(|(p, _)| *p == "README.md") {
            out.push(format!("{}: README.md is missing", s.dir));
        }
        if !s.files.iter().any(|(p, _)| *p == s.open()) {
            out.push(format!(
                "{}: open = {} is not one of its files",
                s.dir,
                s.open()
            ));
        }
        if table[..i].iter().any(|o| o.dir == s.dir) {
            out.push(format!("{}: listed twice", s.dir));
        }
    }
    out
}
