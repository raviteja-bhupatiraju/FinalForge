//! The HTML Help Workshop project of a help set (`FinalForge.hhp`, `CCL.hhp`) with its contents
//! (`.hhc`) and index (`.hhk`), and the compiled `.chm` when `hhc.exe` is found.
//!
//! The pages are the set's HTML without scripts; links to the other set's pages become
//! `ms-its:Other.chm::/page` links (they work when both files are installed side by side).

use std::path::{Path, PathBuf};

use crate::markdown::escape;
use crate::site::{Page, TocNode};

pub struct ChmSpec<'a> {
    /// `FinalForge`, `CCL`.
    pub name: &'a str,
    pub title: &'a str,
    /// The other set's CHM name and how its pages are reached from this set's root.
    pub other_chm: &'a str,
    /// The folder of the HTML (a set's root), and a sub folder of it that belongs to the other set.
    pub html: &'a Path,
    pub skip_dir: Option<&'a str>,
    /// The folder the project is written to.
    pub dir: &'a Path,
    /// True for the CCL set (its links to the Final Forge help leave its root with `../`).
    pub is_ccl: bool,
}

fn copy_tree(
    from: &Path,
    to: &Path,
    skip: Option<&str>,
    files: &mut Vec<String>,
    prefix: &str,
) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let p = e.path();
        if p.is_dir() {
            if skip == Some(name.as_str()) && prefix.is_empty() {
                continue;
            }
            copy_tree(
                &p,
                &to.join(&name),
                skip,
                files,
                &format!("{prefix}{name}/"),
            )?;
        } else {
            // The viewer has no scripts: the search index, contents and page script stay out.
            if matches!(
                name.as_str(),
                "search-index.js" | "toc.js" | "app.js" | "help-topics.json" | "search.html"
            ) {
                continue;
            }
            std::fs::copy(&p, to.join(&name))?;
            files.push(format!("{prefix}{name}"));
        }
    }
    Ok(())
}

fn strip_scripts(html: &str) -> String {
    // The sidebar's no-script fallback points at an id the CHM pages do not have.
    let mut html = html.to_string();
    while let Some(i) = html.find("<noscript>") {
        let Some(j) = html[i..].find("</noscript>") else {
            break;
        };
        html.replace_range(i..i + j + 11, "");
    }
    let html = html.as_str();
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find("<script") {
        out.push_str(&rest[..i]);
        match rest[i..].find("</script>") {
            Some(j) => rest = &rest[i + j + 9..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Links that leave the set become `ms-its:` links into the other CHM.
fn retarget(html: &str, rel: &str, spec: &ChmSpec) -> String {
    let depth = rel.matches('/').count();
    let root = "../".repeat(depth);
    let leave = if spec.is_ccl {
        format!("{root}../")
    } else {
        format!("{root}ccl/")
    };
    let pat = " href=\"";
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find(pat) {
        out.push_str(&rest[..i + pat.len()]);
        let after = &rest[i + pat.len()..];
        let Some(end) = after.find('"') else {
            rest = after;
            break;
        };
        let link = &after[..end];
        match link.strip_prefix(leave.as_str()) {
            Some(r) => out.push_str(&format!("ms-its:{}.chm::/{r}", spec.other_chm)),
            None => out.push_str(link),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn sitemap(out: &mut String, nodes: &[TocNode], indent: usize) {
    let pad = " ".repeat(indent);
    out.push_str(&format!("{pad}<UL>\n"));
    for n in nodes {
        out.push_str(&format!(
            "{pad} <LI><OBJECT type=\"text/sitemap\"><param name=\"Name\" value=\"{}\">",
            escape(&n.title)
        ));
        if let Some(r) = &n.rel {
            out.push_str(&format!("<param name=\"Local\" value=\"{r}\">"));
        }
        out.push_str("</OBJECT>\n");
        if !n.children.is_empty() {
            sitemap(out, &n.children, indent + 2);
        }
    }
    out.push_str(&format!("{pad}</UL>\n"));
}

fn hhc_exe() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("HHC") {
        let p = PathBuf::from(p);
        if p.exists() {
            return Some(p);
        }
    }
    [
        "C:\\Program Files (x86)\\HTML Help Workshop\\hhc.exe",
        "C:\\Program Files\\HTML Help Workshop\\hhc.exe",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.exists())
}

/// Writes the project; returns the compiled file when it was compiled.
pub fn write(spec: &ChmSpec, toc: &[TocNode], pages: &[Page]) -> Result<Option<PathBuf>, String> {
    let io = |e: std::io::Error| e.to_string();
    let _ = std::fs::remove_dir_all(spec.dir);
    let mut files = Vec::new();
    copy_tree(spec.html, spec.dir, spec.skip_dir, &mut files, "").map_err(io)?;
    for f in files.iter().filter(|f| f.ends_with(".html")) {
        let path = spec.dir.join(f);
        let text = std::fs::read_to_string(&path).map_err(io)?;
        std::fs::write(&path, retarget(&strip_scripts(&text), f, spec)).map_err(io)?;
    }
    let name = spec.name;
    let hhp = format!(
        "[OPTIONS]\nCompatibility=1.1 or later\nCompiled file={name}.chm\nContents file={name}.hhc\nDefault topic=index.html\nDisplay compile progress=No\nFull-text search=Yes\nIndex file={name}.hhk\nLanguage=0x409 English (United States)\nTitle={}\n\n[FILES]\n{}\n",
        spec.title,
        files.join("\n")
    );
    std::fs::write(spec.dir.join(format!("{name}.hhp")), hhp).map_err(io)?;
    let mut hhc = String::from(
        "<!DOCTYPE HTML PUBLIC \"-//IETF//DTD HTML//EN\">\n<HTML><HEAD><meta name=\"GENERATOR\" content=\"ccl-docs-gen\"></HEAD><BODY>\n",
    );
    sitemap(&mut hhc, toc, 0);
    hhc.push_str("</BODY></HTML>\n");
    std::fs::write(spec.dir.join(format!("{name}.hhc")), hhc).map_err(io)?;
    let mut keys: Vec<(&str, &str)> = pages
        .iter()
        .map(|p| (p.title.as_str(), p.rel.as_str()))
        .collect();
    keys.sort();
    let mut hhk = String::from(
        "<!DOCTYPE HTML PUBLIC \"-//IETF//DTD HTML//EN\">\n<HTML><HEAD></HEAD><BODY>\n<UL>\n",
    );
    for (t, r) in keys {
        hhk.push_str(&format!(" <LI><OBJECT type=\"text/sitemap\"><param name=\"Name\" value=\"{}\"><param name=\"Local\" value=\"{r}\"></OBJECT>\n", escape(t)));
    }
    hhk.push_str("</UL>\n</BODY></HTML>\n");
    std::fs::write(spec.dir.join(format!("{name}.hhk")), hhk).map_err(io)?;
    // hhc.exe (Windows) returns 1 on success; chmcmd (Free Pascal, Linux) is the other compiler.
    let compiler = hhc_exe().or_else(|| {
        std::process::Command::new("chmcmd")
            .arg("--help")
            .output()
            .ok()
            .map(|_| PathBuf::from("chmcmd"))
    });
    if let Some(exe) = compiler {
        let _ = std::process::Command::new(exe)
            .arg(format!("{name}.hhp"))
            .current_dir(spec.dir)
            .output();
        let built = spec.dir.join(format!("{name}.chm"));
        if built.exists() {
            let dest = spec
                .dir
                .parent()
                .unwrap_or(spec.dir)
                .join(format!("{name}.chm"));
            std::fs::copy(&built, &dest).map_err(io)?;
            return Ok(Some(dest));
        }
    }
    Ok(None)
}
