//! Guard: no other vendor's sample-database or demo-company names (Northwind, Contoso, Fabrikam, ...)
//! appear in the project.  The sample data here is the product's own (the fictional "Harbor Foods"
//! wholesaler and invented customer names).
//!
//! Walks the repository once and reads text files; build output and VCS folders are skipped.
use std::path::Path;

const BANNED: &[&str] = &[
    "northwind",
    "contoso",
    "fabrikam",
    "adventureworks",
    "adventure works",
    "tailspin",
    "wingtip",
    "chinook",
    "sakila",
];
const TEXT: &[&str] = &[
    "rs", "md", "markdown", "toml", "txt", "sql", "craw", "crawform", "rfm", "json", "yml", "yaml",
    "iss", "ps1", "sh", "cmd", "csv", "html", "css", "js", "ts", "py", "nim", "zig", "go", "c",
    "cpp", "h", "hpp", "hs", "ml", "mli", "cabal", "po", "ftl", "ccls", "cfg", "ini",
];

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if name.starts_with("target")
                || name == ".git"
                || name == "node_modules"
                || name.starts_with("dist")
                || name == ".forge"
                || (name == "stage" && dir.ends_with("installer"))
            {
                continue;
            }
            walk(&p, out);
        } else if p
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| TEXT.contains(&x.to_ascii_lowercase().as_str()))
        {
            out.push(p);
        }
    }
}

#[test]
fn no_other_vendors_sample_names_appear() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut files = Vec::new();
    walk(root, &mut files);
    let me = root
        .join("crates")
        .join("ccl")
        .join("tests")
        .join("suite")
        .join("sample_names.rs");
    let mut hits: Vec<String> = Vec::new();
    for f in files {
        if f == me {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let lower = text.to_ascii_lowercase();
        for w in BANNED {
            if let Some(at) = lower.find(w) {
                let line = lower[..at].matches('\n').count() + 1;
                hits.push(format!(
                    "{}:{line}: {w}",
                    f.strip_prefix(root).unwrap_or(&f).display()
                ));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "other vendors' sample names found (use invented names; the sample database is Harbor Foods):\n{}",
        hits.join("\n")
    );
}
