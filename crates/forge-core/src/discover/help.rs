//! The offline help (`docs/`, built by `docs/gen`): where it is, and the
//! page each context opens.
//!
//! The help is a static HTML site.  A release ships it in a `help` folder
//! next to the executable; a development build finds the repository's
//! `docs/out/html` above the executable (and can build it with the
//! generator when it is missing).  Its `help-topics.json` maps class names
//! to their reference pages and guide names to their pages; URLs are
//! stable: `components/<Class>.html#<Property|Event>`,
//! `guides/<name>.html`, `search.html?q=<words>`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The topics of a help build (`help-topics.json`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HelpIndex {
    /// Class name: its reference page (`components/Button.html`).
    pub classes: BTreeMap<String, String>,
    /// Guide name (`getting-started`): its page.
    pub pages: BTreeMap<String, String>,
}

impl HelpIndex {
    /// Reads `help-topics.json`'s text.
    pub fn parse(json: &str) -> Option<HelpIndex> {
        let v: serde_json::Value = serde_json::from_str(json).ok()?;
        let map = |key: &str| -> BTreeMap<String, String> {
            v.get(key)
                .and_then(|m| m.as_object())
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default()
        };
        Some(HelpIndex {
            classes: map("classes"),
            pages: map("pages"),
        })
    }

    /// The index of the help in `dir` (empty when it has none).
    pub fn load(dir: &Path) -> HelpIndex {
        std::fs::read_to_string(dir.join("help-topics.json"))
            .ok()
            .and_then(|t| HelpIndex::parse(&t))
            .unwrap_or_default()
    }

    /// The class `name` as the reference names it (any case), if any.
    pub fn class(&self, name: &str) -> Option<&str> {
        self.classes
            .get_key_value(name)
            .or_else(|| {
                self.classes
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(name))
            })
            .map(|(k, _)| k.as_str())
    }
}

/// What to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Topic {
    /// The start page (with the contents).
    Contents,
    /// A guide by name (`getting-started`, `keyboard-shortcuts`).
    Page(String),
    /// A component's reference page, at a property or event.
    Class {
        class: String,
        member: Option<String>,
    },
    /// The search page with these words.
    Search(String),
    /// A page of the help by its path (`guides/debugging.html`), from the full-text search.
    Path(String),
}

/// `s` for a URL's query or fragment (UTF-8, percent-encoded).
pub fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The page of `topic`, relative to the help folder
/// (`components/Button.html#Caption`).  A class the reference does not
/// have, or a page it does not list, becomes a search.
pub fn topic_url(index: &HelpIndex, topic: &Topic) -> String {
    match topic {
        Topic::Contents => "index.html".into(),
        Topic::Page(name) => match index.pages.get(name.as_str()) {
            Some(p) => p.clone(),
            // The component reference's own index.
            None if name == "components" => "components/index.html".into(),
            None if index.pages.is_empty() => format!("guides/{name}.html"),
            None => topic_url(index, &Topic::Search(name.replace('-', " "))),
        },
        Topic::Class { class, member } => {
            match index.class(class).and_then(|c| index.classes.get(c)) {
                Some(page) => match member.as_deref().filter(|m| !m.is_empty()) {
                    // Sub-properties (`Font.Size`) have anchors of their own.
                    Some(m) => format!("{page}#{m}"),
                    None => page.clone(),
                },
                None if index.classes.is_empty() => format!("components/{class}.html"),
                None => topic_url(index, &Topic::Search(class.clone())),
            }
        }
        Topic::Search(q) => format!("search.html?q={}", percent_encode(q.trim())),
        Topic::Path(p) => p.clone(),
    }
}

/// `path` as a `file://` URL (`file:///C:/code/docs/index.html`).
pub fn file_url(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s).to_string();
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    // Every byte but letters, digits and `-._~/:` as %XX of its UTF-8 (FEATB-22).
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A page that sends the browser on to `url`.  Opening a local file with
/// the system's browser drops a `#fragment` and a `?query`, so F1 opens
/// this page, which then goes to the exact place.
pub fn redirect_page(url: &str) -> String {
    // A JavaScript string that cannot end the script element or the line (FEATB-22).
    let mut js = String::new();
    for c in url.chars() {
        match c {
            '\\' => js.push_str("\\\\"),
            '\'' => js.push_str("\\'"),
            c if (c as u32) < 0x20 || matches!(c, '<' | '>' | '&' | '\u{2028}' | '\u{2029}') => {
                js.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => js.push(c),
        }
    }
    let attr = url
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Final Forge Help</title>\
         <meta http-equiv=\"refresh\" content=\"0;url={attr}\">\
         <script>location.replace('{js}');</script></head>\
         <body><p><a href=\"{attr}\">Open the help</a></p></body></html>"
    )
}

/// Whether `dir` holds a built help.
pub fn is_help_dir(dir: &Path) -> bool {
    dir.join("index.html").is_file()
}

/// Where the help is: `configured` (a setting) when it holds one, the
/// `help` folder next to the executable (a release), else the
/// repository's `docs/out/html` above the executable or `cwd` (a
/// development build).
pub fn find_help_dir(
    configured: Option<&Path>,
    exe: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(c) = configured.filter(|c| is_help_dir(c)) {
        return Some(c.to_path_buf());
    }
    // FEATB-04: an AppImage launcher (or any wrapper) can name the folder.
    if let Some(e) = std::env::var_os("FINAL_FORGE_HELP_DIR") {
        let e = PathBuf::from(e);
        if is_help_dir(&e) {
            return Some(e);
        }
    }
    if let Some(dir) = exe.and_then(Path::parent) {
        let shipped = dir.join("help");
        if is_help_dir(&shipped) {
            return Some(shipped);
        }
        if let Some(found) = linux_layout_help(dir) {
            return Some(found);
        }
    }
    docs_root(exe, cwd)
        .map(|r| r.join("docs").join("out").join("html"))
        .filter(|d| is_help_dir(d))
}

/// FEATB-04: the Linux packages keep the executable in `bin/` and the
/// help in `share/doc/final-forge/html` (or a `final-forge*` folder there).
fn linux_layout_help(bin_dir: &Path) -> Option<PathBuf> {
    let doc = bin_dir.join("..").join("share").join("doc");
    let first = doc.join(crate::brand::UNIX_DIR).join("html");
    let mut candidates = vec![first];
    if let Ok(rd) = std::fs::read_dir(&doc) {
        let mut subs: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(crate::brand::UNIX_DIR)
            })
            .map(|e| e.path().join("html"))
            .collect();
        subs.sort();
        candidates.extend(subs);
    }
    candidates
        .into_iter()
        .find(|c| is_help_dir(c))
        .map(|c| std::fs::canonicalize(&c).unwrap_or(c))
}

/// The repository holding the help's sources (`docs/gen/Cargo.toml`)
/// above the executable (and, in a development build, `cwd`): the help can
/// be built there.
pub fn docs_root(exe: Option<&Path>, cwd: Option<&Path>) -> Option<PathBuf> {
    docs_root_with(exe, cwd, cfg!(debug_assertions))
}

/// FEATB-05: `cwd` is only trusted when `allow_cwd` (a development build);
/// a release build started inside some cloned repository must not offer to
/// run that repository's `docs/gen`.  The root must also look like this
/// product's repository.
pub fn docs_root_with(exe: Option<&Path>, cwd: Option<&Path>, allow_cwd: bool) -> Option<PathBuf> {
    let starts = exe
        .and_then(Path::parent)
        .into_iter()
        .chain(if allow_cwd { cwd } else { None });
    for start in starts {
        for dir in start.ancestors().take(6) {
            if dir.join("docs").join("gen").join("Cargo.toml").is_file()
                && dir
                    .join("crates")
                    .join("final-forge")
                    .join("Cargo.toml")
                    .is_file()
            {
                return Some(dir.to_path_buf());
            }
        }
    }
    None
}

/// The command that builds the help in repository `root`
/// (`cargo run --manifest-path docs/gen/Cargo.toml -- build`).
pub fn build_command(root: &Path) -> (String, Vec<String>) {
    let manifest = root.join("docs").join("gen").join("Cargo.toml");
    (
        "cargo".into(),
        vec![
            "run".into(),
            "--quiet".into(),
            "--manifest-path".into(),
            manifest.to_string_lossy().into_owned(),
            "--".into(),
            "build".into(),
        ],
    )
}

/// The guide for a part of the IDE (F1 where nothing more precise is
/// selected).
pub fn guide_for_area(area: &str) -> &'static str {
    match area {
        "designer" | "structure" => "form-designer",
        "inspector" | "events" => "object-inspector",
        "palette" => "form-designer",
        "editor" => "code-editor",
        "messages" | "output" => "building-running",
        "projects" => "ide-tour",
        "assistant" => "ai-assistant",
        "model" => "model-views",
        _ => "index",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index() -> HelpIndex {
        HelpIndex::parse(r#"{"classes":{"Button":"components/Button.html","Edit":"components/Edit.html"},"pages":{"index":"index.html","getting-started":"guides/getting-started.html"}}"#).unwrap()
    }

    #[test]
    fn topics_become_stable_urls() {
        let ix = index();
        assert_eq!(topic_url(&ix, &Topic::Contents), "index.html");
        assert_eq!(
            topic_url(
                &ix,
                &Topic::Class {
                    class: "Button".into(),
                    member: Some("Caption".into())
                }
            ),
            "components/Button.html#Caption"
        );
        assert_eq!(
            topic_url(
                &ix,
                &Topic::Class {
                    class: "button".into(),
                    member: None
                }
            ),
            "components/Button.html"
        );
        assert_eq!(
            topic_url(
                &ix,
                &Topic::Class {
                    class: "Vec".into(),
                    member: None
                }
            ),
            "search.html?q=Vec"
        );
        assert_eq!(
            topic_url(&ix, &Topic::Page("getting-started".into())),
            "guides/getting-started.html"
        );
        assert_eq!(
            topic_url(&ix, &Topic::Page("no-such".into())),
            "search.html?q=no%20such"
        );
        assert_eq!(
            topic_url(&ix, &Topic::Search("a&b c".into())),
            "search.html?q=a%26b%20c"
        );
        // No index: the conventional names.
        assert_eq!(
            topic_url(&HelpIndex::default(), &Topic::Page("x".into())),
            "guides/x.html"
        );
    }

    #[test]
    fn file_urls_and_the_redirect_keep_the_fragment() {
        assert_eq!(
            file_url(Path::new(r"C:\a b\index.html")),
            "file:///C:/a%20b/index.html"
        );
        assert_eq!(
            file_url(Path::new("/usr/share/x.html")),
            "file:///usr/share/x.html"
        );
        let r = redirect_page("file:///C:/h/components/Button.html#Caption");
        assert!(r.contains("location.replace('file:///C:/h/components/Button.html#Caption')"));
    }

    /// FEATB-22: nothing in a path can end the script or the attribute.
    #[test]
    fn a_hostile_path_stays_inside_the_page() {
        let r = redirect_page("file:///a/</script><b>\n'x\"");
        assert!(!r.contains("</script><b>") && !r.contains("<b>"), "{r}");
        assert_eq!(r.matches("</script>").count(), 1);
        assert_eq!(
            file_url(Path::new("/a/b c/\u{fc}.html")),
            "file:///a/b%20c/%C3%BC.html"
        );
    }

    #[test]
    fn the_help_is_found_next_to_the_exe_or_in_the_repository() {
        let base = std::env::temp_dir().join(format!("rs_help_find_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let exe_dir = base.join("target").join("debug");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let exe = exe_dir.join("final-forge.exe");
        assert_eq!(find_help_dir(None, Some(&exe), None), None);
        std::fs::create_dir_all(base.join("docs/gen")).unwrap();
        std::fs::write(base.join("docs/gen/Cargo.toml"), "").unwrap();
        assert_eq!(
            docs_root(Some(&exe), None),
            None,
            "FEATB-05: not this product's repository"
        );
        std::fs::create_dir_all(base.join("crates/final-forge")).unwrap();
        std::fs::write(base.join("crates/final-forge/Cargo.toml"), "").unwrap();
        assert_eq!(docs_root(Some(&exe), None).as_deref(), Some(base.as_path()));
        assert_eq!(find_help_dir(None, Some(&exe), None), None, "not built yet");
        std::fs::create_dir_all(base.join("docs/out/html")).unwrap();
        std::fs::write(base.join("docs/out/html/index.html"), "").unwrap();
        assert_eq!(
            find_help_dir(None, Some(&exe), None),
            Some(base.join("docs/out/html"))
        );
        std::fs::create_dir_all(exe_dir.join("help")).unwrap();
        std::fs::write(exe_dir.join("help/index.html"), "").unwrap();
        assert_eq!(
            find_help_dir(None, Some(&exe), None),
            Some(exe_dir.join("help")),
            "a shipped help comes first"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_linux_layout_is_found() {
        let base = std::env::temp_dir().join(format!("ff_help_linux_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("bin")).unwrap();
        let exe = base.join("bin").join("final-forge");
        std::fs::write(&exe, "").unwrap();
        assert_eq!(find_help_dir(None, Some(&exe), None), None);
        let html = base.join("share/doc/final-forge/html");
        std::fs::create_dir_all(&html).unwrap();
        std::fs::write(html.join("index.html"), "").unwrap();
        let found = find_help_dir(None, Some(&exe), None).expect("FEATB-04");
        assert!(found.ends_with("share/doc/final-forge/html"), "{found:?}");
        assert!(!found.to_string_lossy().contains(".."));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_release_build_ignores_the_current_folder() {
        let base = std::env::temp_dir().join(format!("ff_help_cwd_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("docs/gen")).unwrap();
        std::fs::write(base.join("docs/gen/Cargo.toml"), "").unwrap();
        std::fs::create_dir_all(base.join("crates/final-forge")).unwrap();
        std::fs::write(base.join("crates/final-forge/Cargo.toml"), "").unwrap();
        assert_eq!(docs_root_with(None, Some(&base), false), None);
        assert_eq!(
            docs_root_with(None, Some(&base), true).as_deref(),
            Some(base.as_path())
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
