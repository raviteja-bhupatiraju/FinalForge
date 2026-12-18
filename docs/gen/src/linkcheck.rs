//! The link checker: every `href` and `src` in the built pages must name
//! a file that exists, and a `#fragment` an `id` in that page.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The attribute values of `attr` (`href`, `src`, `id`) in `html`.
pub fn attr_values(html: &str, attr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let pat = format!(" {attr}=\"");
    let mut rest = html;
    while let Some(i) = rest.find(&pat) {
        let after = &rest[i + pat.len()..];
        let Some(end) = after.find('"') else { break };
        out.push(after[..end].replace("&amp;", "&"));
        rest = &after[end..];
    }
    out
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

fn html_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            html_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "html") {
            out.push(p);
        }
    }
}

/// Broken links under `root`: `(page, link, why)`.  `extra` are links
/// made by scripts (the table of contents), relative to `root`.
pub fn check(root: &Path, extra: &[String]) -> Vec<(String, String, String)> {
    let mut files = Vec::new();
    html_files(root, &mut files);
    let mut ids: HashMap<PathBuf, HashSet<String>> = HashMap::new();
    let mut texts = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_default();
        ids.insert(normalize(f), attr_values(&text, "id").into_iter().collect());
        texts.push((f.clone(), text));
    }
    let mut broken = Vec::new();
    let mut check_one = |from: &Path, base: &Path, link: &str| {
        if link.is_empty()
            || link.contains("://")
            || link.starts_with("mailto:")
            || link.starts_with("ms-its:")
            || link.starts_with("javascript:")
            || link.starts_with("data:")
        {
            return;
        }
        let (path, frag) = match link.split_once('#') {
            Some((p, f)) => (p, Some(f)),
            None => (link, None),
        };
        let path = path.split('?').next().unwrap_or("");
        let target = if path.is_empty() {
            from.to_path_buf()
        } else {
            normalize(&base.join(path))
        };
        let shown = from
            .strip_prefix(root)
            .unwrap_or(from)
            .display()
            .to_string();
        if !target.exists() {
            broken.push((shown, link.to_string(), "no such file".to_string()));
            return;
        }
        if let Some(frag) = frag.filter(|f| !f.is_empty())
            && let Some(set) = ids.get(&normalize(&target))
            && !set.contains(frag)
        {
            broken.push((shown, link.to_string(), format!("no id \"{frag}\"")));
        }
    };
    for (f, text) in &texts {
        let base = f.parent().unwrap_or(root).to_path_buf();
        for attr in ["href", "src"] {
            for link in attr_values(text, attr) {
                check_one(f, &base, &link);
            }
        }
    }
    let index = root.join("index.html");
    for link in extra {
        check_one(&index, root, link);
    }
    broken
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_missing_files_and_fragments() {
        let dir = std::env::temp_dir().join(format!("ccl-docs-linkcheck-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("components")).unwrap();
        std::fs::write(dir.join("index.html"), "<a href=\"components/Button.html#Caption\">ok</a> <a href=\"components/Button.html#Nope\">x</a> <img src=\"images/missing.png\"> <a href=\"https://example.org\">web</a> <a href=\"#top\">self</a><h1 id=\"top\">t</h1>").unwrap();
        std::fs::write(
            dir.join("components/Button.html"),
            "<tr id=\"Caption\"></tr><a href=\"../index.html\">up</a>",
        )
        .unwrap();
        let broken = check(
            &dir,
            &[
                "components/Button.html".to_string(),
                "guides/none.html".to_string(),
            ],
        );
        let links: Vec<&str> = broken.iter().map(|b| b.1.as_str()).collect();
        assert_eq!(
            links,
            vec![
                "components/Button.html#Nope",
                "images/missing.png",
                "guides/none.html"
            ],
            "{broken:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
