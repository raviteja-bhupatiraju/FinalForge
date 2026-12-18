//! Code coverage: which lines the tests ran.
//!
//! * Rust: `cargo llvm-cov` when it is installed; otherwise the IDE does
//!   what it does by itself: the tests built with `-C
//!   instrument-coverage` (into their own target folder, so the normal
//!   build is not rebuilt), run with `LLVM_PROFILE_FILE`, the raw
//!   profiles merged with `llvm-profdata`, and `llvm-cov export` writes
//!   LCOV (lines) and a JSON summary (per-file percentages).  The LLVM
//!   tools come from rustup's `llvm-tools` component ([`llvm_tool`]).
//! * Zig and Nim: kcov (Linux and WSL), whose Cobertura XML is read.
//!
//! The result is a [`Coverage`]: per file, each instrumented line and its
//! hit count.

pub mod run;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One file's lines: 1-based line → hits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileCoverage {
    pub path: PathBuf,
    pub lines: BTreeMap<u32, u64>,
    /// Functions found and hit (LCOV's FNF/FNH, llvm-cov's summary).
    pub functions: Option<(u64, u64)>,
}

impl FileCoverage {
    pub fn covered(&self) -> usize {
        self.lines.values().filter(|n| **n > 0).count()
    }
    pub fn total(&self) -> usize {
        self.lines.len()
    }
    pub fn percent(&self) -> f64 {
        if self.lines.is_empty() {
            100.0
        } else {
            self.covered() as f64 * 100.0 / self.total() as f64
        }
    }
    /// The first line no test ran.
    pub fn first_uncovered(&self) -> Option<u32> {
        self.lines.iter().find(|(_, n)| **n == 0).map(|(l, _)| *l)
    }
}

/// Coverage of a test run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Coverage {
    pub files: Vec<FileCoverage>,
    /// What measured it (`cargo llvm-cov`, `llvm-cov`, `kcov`).
    pub tool: String,
}

impl Coverage {
    pub fn covered(&self) -> usize {
        self.files.iter().map(FileCoverage::covered).sum()
    }
    pub fn total(&self) -> usize {
        self.files.iter().map(FileCoverage::total).sum()
    }
    pub fn percent(&self) -> f64 {
        let t = self.total();
        if t == 0 {
            0.0
        } else {
            self.covered() as f64 * 100.0 / t as f64
        }
    }
    pub fn file(&self, path: &Path) -> Option<&FileCoverage> {
        self.files
            .iter()
            .find(|f| crate::workspace::same_path(&f.path, path))
    }
    /// Only the files inside `root` (not std's, not dependencies'), their
    /// paths spelled as `root` is ([`rebase`]).
    pub fn retain_inside(&mut self, root: &Path) {
        let files = std::mem::take(&mut self.files);
        for mut f in files {
            if let Some(p) = rebase(&f.path, root).filter(|p| {
                !p.strip_prefix(root)
                    .is_ok_and(|r| r.components().any(|c| c.as_os_str() == "target"))
            }) {
                f.path = p;
                merge_file(self, f);
            }
        }
    }
    /// Files by coverage, the least covered first.
    pub fn sorted(&self) -> Vec<&FileCoverage> {
        let mut v: Vec<&FileCoverage> = self.files.iter().collect();
        v.sort_by(|a, b| {
            a.percent()
                .partial_cmp(&b.percent())
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.path.cmp(&b.path))
        });
        v
    }
}

/// `p` as a path under `root` spelled the way `root` is (a tool may
/// print the long form of a folder the IDE knows by its 8.3 short name,
/// or another case): `None` when it is not inside `root`.
pub fn rebase(p: &Path, root: &Path) -> Option<PathBuf> {
    if crate::debug::adapters::is_inside(p, root) {
        return Some(p.to_path_buf());
    }
    let canon = |x: &Path| -> Option<PathBuf> { crate::workspace::plain_canonical(x).ok() };
    let (cp, cr) = (canon(p)?, canon(root)?);
    let rel = cp.strip_prefix(&cr).ok()?;
    Some(root.join(rel))
}

/// Reads LCOV (`SF:`, `DA:line,hits`, `FNF`/`FNH`, `end_of_record`);
/// relative paths are made absolute against `root`, and `map` turns a
/// path the tool printed into the local one (WSL's `/mnt/c/...`).
pub fn parse_lcov(text: &str, root: &Path, map: &dyn Fn(&str) -> PathBuf) -> Coverage {
    let mut cov = Coverage {
        tool: "lcov".into(),
        files: Vec::new(),
    };
    let mut cur: Option<FileCoverage> = None;
    let (mut fnf, mut fnh) = (None, None);
    for l in text.lines() {
        let l = l.trim();
        if let Some(p) = l.strip_prefix("SF:") {
            let mut path = map(p.trim());
            if path.is_relative() {
                path = root.join(path);
            }
            cur = Some(FileCoverage {
                path,
                ..Default::default()
            });
            (fnf, fnh) = (None, None);
        } else if let Some(d) = l.strip_prefix("DA:") {
            let mut it = d.split(',');
            if let (Some(line), Some(hits), Some(f)) = (
                it.next().and_then(|x| x.trim().parse::<u32>().ok()),
                it.next().and_then(|x| x.trim().parse::<f64>().ok()),
                cur.as_mut(),
            ) {
                let e = f.lines.entry(line).or_insert(0);
                *e = (*e).max(hits.max(0.0) as u64);
            }
        } else if let Some(n) = l.strip_prefix("FNF:") {
            fnf = n.trim().parse().ok();
        } else if let Some(n) = l.strip_prefix("FNH:") {
            fnh = n.trim().parse().ok();
        } else if l == "end_of_record"
            && let Some(mut f) = cur.take()
        {
            if let (Some(a), Some(b)) = (fnf, fnh) {
                f.functions = Some((a, b));
            }
            merge_file(&mut cov, f);
        }
    }
    if let Some(f) = cur.take() {
        merge_file(&mut cov, f);
    }
    cov
}

fn merge_file(cov: &mut Coverage, f: FileCoverage) {
    match cov.files.iter_mut().find(|x| x.path == f.path) {
        Some(x) => {
            for (l, n) in f.lines {
                *x.lines.entry(l).or_insert(0) += n;
            }
        }
        None => cov.files.push(f),
    }
}

/// Per-file summary of `llvm-cov export -summary-only` (JSON): `(path,
/// lines covered, lines total, functions covered, functions total)`.
pub fn parse_llvm_summary(json: &str) -> Vec<(PathBuf, u64, u64, u64, u64)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for d in v
        .get("data")
        .and_then(|d| d.as_array())
        .into_iter()
        .flatten()
    {
        for f in d
            .get("files")
            .and_then(|f| f.as_array())
            .into_iter()
            .flatten()
        {
            let Some(name) = f.get("filename").and_then(|n| n.as_str()) else {
                continue;
            };
            let s = f.get("summary");
            let num = |k: &str, w: &str| {
                s.and_then(|s| s.get(k))
                    .and_then(|x| x.get(w))
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0)
            };
            out.push((
                PathBuf::from(name),
                num("lines", "covered"),
                num("lines", "count"),
                num("functions", "covered"),
                num("functions", "count"),
            ));
        }
    }
    out
}

/// The totals of `llvm-cov export -summary-only` (lines covered, total).
pub fn llvm_totals(json: &str) -> Option<(u64, u64)> {
    let v = serde_json::from_str::<serde_json::Value>(json).ok()?;
    let lines = v.get("data")?.get(0)?.get("totals")?.get("lines")?;
    Some((
        lines.get("covered")?.as_u64()?,
        lines.get("count")?.as_u64()?,
    ))
}

/// Reads kcov's Cobertura XML (`<class filename="...">` with `<line
/// number="N" hits="H"/>`), files relative to its `<source>`.
pub fn parse_cobertura(xml: &str, map: &dyn Fn(&str) -> PathBuf) -> Coverage {
    let mut cov = Coverage {
        tool: "kcov".into(),
        files: Vec::new(),
    };
    let attr = |tag: &str, name: &str| -> Option<String> {
        let key = format!("{name}=\"");
        let i = tag.find(&key)? + key.len();
        let j = tag[i..].find('"')? + i;
        Some(
            tag[i..j]
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\""),
        )
    };
    let source = xml
        .split("<source>")
        .nth(1)
        .and_then(|s| s.split("</source>").next())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let mut cur: Option<FileCoverage> = None;
    for tag in xml.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or_default();
        if tag.starts_with("class ") {
            if let Some(f) = cur.take() {
                merge_file(&mut cov, f);
            }
            if let Some(file) = attr(tag, "filename") {
                let full = if file.starts_with('/') || source.is_empty() {
                    file
                } else {
                    format!("{}/{}", source.trim_end_matches('/'), file)
                };
                cur = Some(FileCoverage {
                    path: map(&full),
                    ..Default::default()
                });
            }
        } else if tag.starts_with("line ")
            && let Some(f) = cur.as_mut()
            && let (Some(n), Some(h)) = (
                attr(tag, "number").and_then(|x| x.parse::<u32>().ok()),
                attr(tag, "hits").and_then(|x| x.parse::<u64>().ok()),
            )
        {
            let e = f.lines.entry(n).or_insert(0);
            *e = (*e).max(h);
        }
    }
    if let Some(f) = cur.take() {
        merge_file(&mut cov, f);
    }
    cov
}

// ---- the Rust pipeline ------------------------------------------------------------------------

/// The sysroot's LLVM tool `name` (`llvm-profdata`, `llvm-cov`) from
/// rustup's `llvm-tools` component.
pub fn llvm_tool(name: &str) -> Option<PathBuf> {
    let rustc = crate::lang::find_on_path("rustc").or_else(|| {
        crate::lang::home_dir()
            .map(|h| {
                h.join(".cargo")
                    .join("bin")
                    .join(format!("rustc{}", std::env::consts::EXE_SUFFIX))
            })
            .filter(|p| p.is_file())
    })?;
    let run = |args: &[&str]| -> Option<String> {
        let mut c = std::process::Command::new(&rustc);
        c.args(args).stdin(std::process::Stdio::null());
        crate::workflow::hide_console(&mut c);
        let o = c.output().ok()?;
        o.status
            .success()
            .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let sysroot = run(&["--print", "sysroot"])?.trim().to_string();
    let host = run(&["-vV"])?
        .lines()
        .find_map(|l| l.strip_prefix("host: ").map(|h| h.trim().to_string()))?;
    let p = Path::new(&sysroot)
        .join("lib")
        .join("rustlib")
        .join(host)
        .join("bin")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    p.is_file().then_some(p)
}

/// `cargo-llvm-cov` (as `cargo llvm-cov`) when installed.
pub fn find_cargo_llvm_cov() -> Option<PathBuf> {
    crate::lang::find_on_path("cargo-llvm-cov").or_else(|| {
        crate::lang::home_dir()
            .map(|h| {
                h.join(".cargo")
                    .join("bin")
                    .join(format!("cargo-llvm-cov{}", std::env::consts::EXE_SUFFIX))
            })
            .filter(|p| p.is_file())
    })
}

/// kcov on `PATH`.
pub fn find_kcov() -> Option<PathBuf> {
    crate::lang::find_on_path("kcov")
}

/// The folder a project's coverage files go in.
pub fn work_dir(root: &Path) -> PathBuf {
    crate::workflow::project_dir(root).join("coverage")
}

/// The environment of the instrumented test run: `RUSTFLAGS`, the
/// profile files' pattern, and a target folder of its own.
pub fn instrumented_env(root: &Path) -> Vec<(String, String)> {
    let dir = work_dir(root);
    let (flag_name, flags) = coverage_rustflags(
        std::env::var("RUSTFLAGS").ok(),
        std::env::var("CARGO_ENCODED_RUSTFLAGS").ok(),
    );
    vec![
        (flag_name.into(), flags),
        (
            "LLVM_PROFILE_FILE".into(),
            dir.join("prof")
                .join("rs-%p-%m.profraw")
                .to_string_lossy()
                .into_owned(),
        ),
        (
            "CARGO_TARGET_DIR".into(),
            dir.join("target").to_string_lossy().into_owned(),
        ),
        ("CARGO_INCREMENTAL".into(), "0".into()),
    ]
}

/// The variable and value that add `-C instrument-coverage` to the user's own flags
/// (cargo reads the environment variable instead of `build.rustflags`, which is not applied).
/// `CARGO_ENCODED_RUSTFLAGS` (separator `\x1f`) is extended only when `RUSTFLAGS` is not set.
fn coverage_rustflags(
    rustflags: Option<String>,
    encoded: Option<String>,
) -> (&'static str, String) {
    match (rustflags, encoded) {
        (None, Some(e)) if !e.is_empty() => (
            "CARGO_ENCODED_RUSTFLAGS",
            format!("{e}\x1f-C\x1finstrument-coverage"),
        ),
        (r, _) => (
            "RUSTFLAGS",
            format!("{} -C instrument-coverage", r.unwrap_or_default())
                .trim()
                .to_string(),
        ),
    }
}

/// The test executables cargo built (`cargo test --no-run
/// --message-format=json` output).
pub fn test_executables(cargo_json: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for l in cargo_json.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(l.trim()) else {
            continue;
        };
        if v.get("reason").and_then(|r| r.as_str()) != Some("compiler-artifact") {
            continue;
        }
        let test = v
            .get("profile")
            .and_then(|p| p.get("test"))
            .and_then(|t| t.as_bool())
            .unwrap_or(false);
        if let (true, Some(e)) = (test, v.get("executable").and_then(|e| e.as_str())) {
            let p = PathBuf::from(e);
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// `llvm-cov export`'s arguments: the objects, the merged profile, the
/// format (`lcov` or `text` for JSON), leaving out std and dependencies.
pub fn export_args(
    profdata: &Path,
    objects: &[PathBuf],
    format: &str,
    summary_only: bool,
) -> Vec<String> {
    let mut a = vec!["export".to_string(), format!("-format={format}"), format!("-instr-profile={}", profdata.display()), r"-ignore-filename-regex=([\\/]\.cargo[\\/]|[\\/]rustc[\\/]|[\\/]\.rustup[\\/]|[\\/]target[\\/])".to_string()];
    if summary_only {
        a.push("-summary-only".into());
    }
    for (i, o) in objects.iter().enumerate() {
        if i > 0 {
            a.push("-object".into());
        }
        a.push(o.to_string_lossy().into_owned());
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_rustflags_are_kept() {
        assert_eq!(
            coverage_rustflags(Some("--cfg x".into()), None),
            ("RUSTFLAGS", "--cfg x -C instrument-coverage".into())
        );
        assert_eq!(
            coverage_rustflags(None, None),
            ("RUSTFLAGS", "-C instrument-coverage".into())
        );
        let (name, v) = coverage_rustflags(None, Some("--cfg\x1fx".into()));
        assert_eq!(name, "CARGO_ENCODED_RUSTFLAGS");
        assert_eq!(v, "--cfg\x1fx\x1f-C\x1finstrument-coverage");
    }

    const LCOV: &str = "TN:\nSF:src/lib.rs\nFN:1,add\nFNF:2\nFNH:1\nDA:1,3\nDA:2,3\nDA:5,0\nDA:6,0\nLF:4\nLH:2\nend_of_record\nSF:/mnt/c/p/src/util.rs\nDA:1,1\nend_of_record\n";

    #[test]
    fn lcov_lines_and_functions_are_read() {
        let root = Path::new("proj");
        let c = parse_lcov(LCOV, root, &|p| crate::remote::wsl::to_windows(p, "Arch"));
        assert_eq!(c.files.len(), 2);
        let lib = &c.files[0];
        assert_eq!(lib.path, root.join("src/lib.rs"));
        assert_eq!((lib.covered(), lib.total(), lib.percent()), (2, 4, 50.0));
        assert_eq!(lib.functions, Some((2, 1)));
        assert_eq!(lib.first_uncovered(), Some(5));
        assert_eq!((c.covered(), c.total()), (3, 5));
        assert_eq!(c.sorted()[0].path, root.join("src/lib.rs"));
        if cfg!(windows) {
            assert_eq!(c.files[1].path, PathBuf::from(r"C:\p\src\util.rs"));
        }
    }

    #[test]
    fn llvm_cov_json_summaries_are_read() {
        let json = r#"{"data":[{"files":[{"filename":"C:\\p\\src\\lib.rs","summary":{"lines":{"count":10,"covered":7,"percent":70.0},"functions":{"count":3,"covered":2,"percent":66.6},"regions":{"count":12,"covered":8}}}],"totals":{"lines":{"count":10,"covered":7,"percent":70.0}}}],"type":"llvm.coverage.json.export","version":"2.0.1"}"#;
        let s = parse_llvm_summary(json);
        assert_eq!(s, vec![(PathBuf::from(r"C:\p\src\lib.rs"), 7, 10, 2, 3)]);
        assert_eq!(llvm_totals(json), Some((7, 10)));
        assert!(parse_llvm_summary("not json").is_empty());
    }

    #[test]
    fn kcov_cobertura_is_read() {
        let xml = r#"<?xml version="1.0" ?><coverage line-rate="0.5"><sources><source>/mnt/c/p/</source></sources><packages><package name="t"><classes><class name="main_zig" filename="src/main.zig" line-rate="0.5"><lines><line number="3" hits="1"/><line number="4" hits="0"/></lines></class></classes></package></packages></coverage>"#;
        let c = parse_cobertura(xml, &|p| crate::remote::wsl::to_windows(p, "Arch"));
        assert_eq!(c.files.len(), 1);
        assert_eq!(c.files[0].lines.get(&3), Some(&1));
        assert_eq!(c.files[0].lines.get(&4), Some(&0));
        if cfg!(windows) {
            assert_eq!(c.files[0].path, PathBuf::from(r"C:\p\src\main.zig"));
        }
    }

    #[test]
    fn test_executables_and_export_arguments() {
        let json = "{\"reason\":\"compiler-artifact\",\"profile\":{\"test\":true},\"executable\":\"C:\\\\t\\\\debug\\\\deps\\\\p-1.exe\"}\n{\"reason\":\"compiler-artifact\",\"profile\":{\"test\":false},\"executable\":\"C:\\\\t\\\\p.exe\"}\n{\"reason\":\"build-finished\",\"success\":true}\n";
        assert_eq!(
            test_executables(json),
            vec![PathBuf::from(r"C:\t\debug\deps\p-1.exe")]
        );
        let a = export_args(
            Path::new("m.profdata"),
            &[PathBuf::from("a.exe"), PathBuf::from("b.exe")],
            "lcov",
            false,
        );
        assert_eq!(
            &a[..3],
            ["export", "-format=lcov", "-instr-profile=m.profdata"]
        );
        assert_eq!(&a[a.len() - 3..], ["a.exe", "-object", "b.exe"]);
        let env = instrumented_env(Path::new("p"));
        assert!(
            env.iter()
                .any(|(k, v)| k == "RUSTFLAGS" && v.contains("instrument-coverage"))
        );
    }
}
