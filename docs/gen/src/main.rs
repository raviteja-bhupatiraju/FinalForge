//! ccl-docs-gen: builds Final Forge's help.
//!
//!   ccl-docs-gen build     docs/src + CCL's reflection -> docs/out/html
//!   ccl-docs-gen check     checks the links of docs/out/html
//!
//! The help is plain static HTML: it opens from disk (`file://`) with no
//! server, searches with an index built here, and its pages have stable
//! names the IDE opens for F1 (`components/Button.html#Caption`).

mod build;
mod chm;
mod classpages;
mod components;
mod crosslinks;
mod highlight;
mod inherit;
mod linkcheck;
mod markdown;
mod refpages;
mod search;
mod site;
mod srcdocs;

use std::path::{Path, PathBuf};

struct Paths {
    repo: PathBuf,
    src: PathBuf,
    out: PathBuf,
}

fn paths() -> Paths {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let repo = docs.parent().unwrap().to_path_buf();
    Paths {
        src: docs.join("src"),
        out: docs.join("out"),
        repo,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let p = paths();
    let code = match args.first().map(String::as_str).unwrap_or("build") {
        "build" => match build::build(&p) {
            Ok(broken) => broken,
            Err(e) => {
                eprintln!("error: {e}");
                2
            }
        },
        "check" => build::check(&p),
        other => {
            eprintln!("unknown command {other}: use build or check");
            2
        }
    };
    std::process::exit(code);
}

/// One entry of SUMMARY.md: a group heading or a page.
enum Entry {
    Group(String),
    Page(String, String),
}

fn read_summary(text: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(g) = t.strip_prefix("## ") {
            out.push(Entry::Group(g.trim().to_string()));
        } else if let Some(rest) = t.strip_prefix("- [")
            && let Some((title, rest)) = rest.split_once("](")
            && let Some(path) = rest.strip_suffix(')')
        {
            out.push(Entry::Page(title.to_string(), path.to_string()));
        }
    }
    out
}

/// The IDE's menus, from `docs/gen/menus.tsv`, which the `docs_menus` test of the final-forge
/// suite writes from the IDE's real menu bar: `(menu, caption, default key, command id)` in menu
/// order, `menu` with its submenus (`File > Workspace`), a caption `-` for a separator.
fn read_menus(tsv: &str) -> Vec<(String, String, String, String)> {
    tsv.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut f = l.split('\t').map(str::to_string);
            Some((
                f.next()?,
                f.next()?,
                f.next().unwrap_or_default(),
                f.next().unwrap_or_default(),
            ))
        })
        .collect()
}

fn shortcuts_md(menus: &[(String, String, String, String)]) -> String {
    let mut s = String::new();
    let mut order: Vec<&str> = Vec::new();
    for m in menus {
        if !order.contains(&m.0.as_str()) {
            order.push(&m.0);
        }
    }
    for menu in order {
        let with: Vec<_> = menus
            .iter()
            .filter(|m| m.0 == menu && !m.2.is_empty() && m.1 != "-")
            .collect();
        if with.is_empty() {
            continue;
        }
        s.push_str(&format!(
            "### {menu} menu\n\n| Command | Key |\n|---|---|\n"
        ));
        for m in with {
            s.push_str(&format!(
                "| {menu} > {} | <kbd>{}</kbd> |\n",
                m.1,
                m.2.replace('+', "</kbd>+<kbd>")
            ));
        }
        s.push('\n');
    }
    s
}

fn menus_md(menus: &[(String, String, String, String)]) -> String {
    let mut s = String::new();
    let mut order: Vec<&str> = Vec::new();
    for m in menus {
        if !order.contains(&m.0.as_str()) {
            order.push(&m.0);
        }
    }
    for menu in order {
        let level = if menu.contains(" > ") { "####" } else { "###" };
        s.push_str(&format!("{level} {menu}\n\n"));
        let mut first = true;
        for m in menus.iter().filter(|m| m.0 == menu) {
            if m.1 == "-" {
                if !first {
                    s.push_str("\n");
                    first = true;
                }
                continue;
            }
            if first {
                first = false;
            }
            let key = if m.2.is_empty() {
                String::new()
            } else {
                format!(" &nbsp; <kbd>{}</kbd>", m.2.replace('+', "</kbd>+<kbd>"))
            };
            s.push_str(&format!("- **{}**{key}\n", m.1));
        }
        s.push('\n');
    }
    s
}

fn copy_dir(from: &Path, to: &Path, list: &mut Vec<String>, prefix: &str) -> std::io::Result<()> {
    if !from.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            copy_dir(&p, &to.join(&name), list, &format!("{prefix}{name}/"))?;
        } else {
            std::fs::copy(&p, to.join(&name))?;
            list.push(format!("{prefix}{name}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_menu_file() {
        let m = read_menus(
            "# a comment\nFile\tNew Items...\tCtrl+Shift+N\tNewItems\nFile\t-\t\t\nFile > Workspace\tAdd Folder to Workspace...\t\tWorkspace.AddFolder\nRun\tRun\tF9\tRunApp\n",
        );
        assert_eq!(m.len(), 4);
        assert_eq!(
            m[0],
            (
                "File".into(),
                "New Items...".into(),
                "Ctrl+Shift+N".into(),
                "NewItems".into()
            )
        );
        assert_eq!(m[1].1, "-");
        let md = shortcuts_md(&m);
        assert!(md.contains("| Run > Run | <kbd>F9</kbd> |"), "{md}");
        let md = menus_md(&m);
        assert!(md.contains("### File\n"), "{md}");
        assert!(
            md.contains("#### File > Workspace\n\n- **Add Folder to Workspace...**"),
            "{md}"
        );
    }

    #[test]
    fn the_menu_file_lists_every_menu_of_the_ide() {
        let tsv = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("menus.tsv"))
            .unwrap();
        let m = read_menus(&tsv);
        for menu in [
            "File", "Edit", "View", "Search", "Run", "Debug", "Project", "Tools", "Help",
        ] {
            assert!(
                m.iter().any(|i| i.0 == menu && i.1 != "-"),
                "no {menu} menu"
            );
        }
        assert!(m.len() > 300, "{} rows", m.len());
    }

    #[test]
    fn reads_the_summary() {
        let s = read_summary(
            "# Summary\n\n- [Welcome](index.md)\n\n## Guides\n\n- [Getting started](guides/getting-started.md)\n",
        );
        assert!(matches!(&s[0], Entry::Page(t, p) if t == "Welcome" && p == "index.md"));
        assert!(matches!(&s[1], Entry::Group(g) if g == "Guides"));
    }
}
