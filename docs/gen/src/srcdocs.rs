//! Documentation read from CCL's own sources: the doc comment of each
//! component struct, and the property and event descriptions CCL writes
//! as `` /// `Caption`: the text on the button. `` next to the accessor or
//! field, filed under the type (`struct` or `impl` block) they are in.

use std::collections::HashMap;
use std::path::Path;

#[derive(Default, Debug)]
pub struct SrcDocs {
    /// type name -> property name -> description.
    pub props: HashMap<String, HashMap<String, String>>,
    /// struct name -> (file, its doc comment), paragraphs joined by
    /// blank lines; several modules may have a struct of the same name.
    pub structs: HashMap<String, Vec<(String, String)>>,
    /// `#[cfg(feature = "x")] pub mod m;` in lib.rs: module -> feature.
    pub module_features: HashMap<String, String>,
}

impl SrcDocs {
    /// Adds what `other` found (a package beside CCL).
    pub fn merge(&mut self, other: SrcDocs) {
        for (k, v) in other.props {
            self.props.entry(k).or_default().extend(v);
        }
        for (k, v) in other.structs {
            self.structs.entry(k).or_default().extend(v);
        }
    }

    pub fn scan(src: &Path) -> SrcDocs {
        let mut docs = SrcDocs::default();
        let mut files = Vec::new();
        collect_rs(src, &mut files);
        files.sort();
        for f in &files {
            if let Ok(text) = std::fs::read_to_string(f) {
                let rel = f
                    .strip_prefix(src)
                    .unwrap_or(f)
                    .to_string_lossy()
                    .replace('\\', "/");
                docs.scan_file(&rel, &text);
            }
        }
        if let Ok(lib) = std::fs::read_to_string(src.join("lib.rs")) {
            let mut pending: Option<String> = None;
            for line in lib.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("#[cfg(feature = \"") {
                    pending = rest.split('"').next().map(str::to_string);
                } else if let Some(m) = t.strip_prefix("pub mod ") {
                    if let Some(feat) = pending.take() {
                        docs.module_features.insert(
                            m.trim_end_matches(';')
                                .trim_end_matches('{')
                                .trim()
                                .to_string(),
                            feat,
                        );
                    }
                } else if !t.is_empty() {
                    pending = None;
                }
            }
        }
        docs
    }

    fn scan_file(&mut self, file: &str, text: &str) {
        let mut current: Option<String> = None;
        let mut block: Vec<String> = Vec::new();
        for line in text.lines() {
            let t = line.trim_start();
            if let Some(doc) = t.strip_prefix("///") {
                block.push(doc.strip_prefix(' ').unwrap_or(doc).to_string());
                continue;
            }
            if t.starts_with("#[") {
                // Attributes between a doc comment and its item.
                continue;
            }
            let item_type = type_of_item(t);
            if !block.is_empty() {
                // A struct's own doc comment.
                if let Some((kind, name)) = &item_type
                    && *kind == "struct"
                {
                    let paragraphs = join_paragraphs(&block);
                    self.structs
                        .entry(name.clone())
                        .or_default()
                        .push((file.to_string(), paragraphs));
                }
                // Property descriptions: "`Name`: text" or "`Name`.  text".
                let owner = match &item_type {
                    Some((_, name)) => Some(name.clone()),
                    None => current.clone(),
                };
                if let Some(owner) = owner {
                    self.file_props(&owner, &block);
                }
                block.clear();
            }
            if let Some((_, name)) = item_type {
                current = Some(name);
            }
        }
    }

    fn file_props(&mut self, owner: &str, block: &[String]) {
        let first = block[0].trim();
        let Some(rest) = first.strip_prefix('`') else {
            return;
        };
        let Some(end) = rest.find('`') else { return };
        let name = &rest[..end];
        if name.is_empty()
            || !name.chars().next().unwrap().is_ascii_uppercase()
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
        {
            return;
        }
        let after = &rest[end + 1..];
        let body = if let Some(b) = after.strip_prefix(':') {
            b
        } else {
            return;
        };
        let mut text = body.trim().to_string();
        for l in &block[1..] {
            if l.trim().is_empty() {
                break;
            }
            text.push(' ');
            text.push_str(l.trim());
        }
        let text = capitalize(text.trim());
        if text.is_empty() {
            return;
        }
        self.props
            .entry(owner.to_string())
            .or_default()
            .entry(name.to_string())
            .or_insert(text);
    }

    /// The doc comment of struct `ty` whose Rust path is `type_path`
    /// (`ccl::extctrls::Panel`): the one in a file of that module when
    /// several structs share the name.
    pub fn struct_doc(&self, ty: &str, type_path: &str) -> Option<&str> {
        let list = self.structs.get(ty)?;
        let mods: Vec<&str> = type_path.split("::").skip(1).filter(|m| *m != ty).collect();
        let pick = list.iter().find(|(file, _)| {
            let stem = file.trim_end_matches(".rs");
            mods.iter().any(|m| {
                stem == *m || stem.starts_with(&format!("{m}/")) || stem.ends_with(&format!("/{m}"))
            })
        });
        match pick {
            Some((_, d)) => Some(d),
            None if list.len() == 1 => Some(&list[0].1),
            None => None,
        }
    }

    /// The description of `prop` on type `ty` (only from that type).
    pub fn prop(&self, ty: &str, prop: &str) -> Option<&str> {
        self.props.get(ty)?.get(prop).map(String::as_str)
    }
}

/// `pub struct Button {` -> ("struct", "Button"); `impl Foo for Bar<T> {`
/// -> ("impl", "Bar").  Only items at the start of the trimmed line.
fn type_of_item(t: &str) -> Option<(&'static str, String)> {
    let t = t
        .strip_prefix("pub(crate) ")
        .or_else(|| t.strip_prefix("pub "))
        .unwrap_or(t);
    if let Some(rest) = t.strip_prefix("struct ") {
        return Some(("struct", ident(rest)?));
    }
    if let Some(rest) = t.strip_prefix("enum ") {
        return Some(("enum", ident(rest)?));
    }
    let rest = t.strip_prefix("impl")?;
    if !(rest.starts_with(' ') || rest.starts_with('<')) {
        return None;
    }
    let rest = skip_generics(rest.trim_start());
    let target = match rest.find(" for ") {
        Some(i) => &rest[i + 5..],
        None => rest,
    };
    let target = target.trim_start_matches("dyn ").trim();
    // A path: the last segment.
    let seg = target
        .split(|c: char| c == '<' || c == ' ' || c == '{')
        .next()?;
    let last = seg.rsplit("::").next()?;
    ident(last).map(|n| ("impl", n))
}

fn skip_generics(s: &str) -> &str {
    if !s.starts_with('<') {
        return s;
    }
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    return s[i + 1..].trim_start();
                }
            }
            _ => {}
        }
    }
    s
}

fn ident(s: &str) -> Option<String> {
    let id: String = s
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if id.is_empty() || id.chars().next().unwrap().is_ascii_digit() {
        None
    } else {
        Some(id)
    }
}

fn join_paragraphs(block: &[String]) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for l in block {
        if l.trim_start().starts_with("```") {
            in_code = !in_code;
            out.push('\n');
            out.push_str(l);
            out.push('\n');
            continue;
        }
        if in_code {
            out.push_str(l);
            out.push('\n');
        } else if l.trim().is_empty() {
            out.push_str("\n\n");
        } else {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push(' ');
            }
            out.push_str(l.trim());
        }
    }
    out.trim().to_string()
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn collect_rs(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_rs(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_docs_under_their_type() {
        let mut d = SrcDocs::default();
        d.scan_file(
            "gauge.rs",
            "/// `Gauge`.  A bar.\n///\n/// More.\n#[derive(Debug)]\npub struct Gauge {\n    /// `OnFull`: fired when\n    /// full.\n    pub on_full: Event<()>,\n}\nimpl<T> Thing for Gauge<T> {\n    /// `Max`: the value at which the gauge is full.\n    fn max() {}\n}\n",
        );
        assert_eq!(d.prop("Gauge", "OnFull"), Some("Fired when full."));
        assert_eq!(
            d.prop("Gauge", "Max"),
            Some("The value at which the gauge is full.")
        );
        assert_eq!(
            d.struct_doc("Gauge", "ccl::gauge::Gauge"),
            Some(
                "`Gauge`.  A bar.

More."
            )
        );
    }
}
