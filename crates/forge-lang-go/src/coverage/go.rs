//! Go coverage: `go test -coverprofile` (`-covermode=atomic`) over the
//! module's packages, and the profile read into a [`Coverage`].
//!
//! The profile's lines are `import/path/file.go:12.5,15.2 3 1` (the block
//! from line 12 column 5 to line 15 column 2, with 3 statements, run once).
//! The import path is mapped to a file by the module paths of the
//! `go.mod` files under the project.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;
use crate::profile::sampler::StopFlag;

/// The module folders under `root` (its own, and one or two levels down for
/// a workspace) with their module paths, longest path first.
fn modules(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir()
            && !p.file_name().is_some_and(|n| {
                n.to_string_lossy().starts_with('.') || n == "vendor" || n == "node_modules"
            })
        {
            dirs.push(p.clone());
            for e2 in std::fs::read_dir(&p).into_iter().flatten().flatten() {
                if e2.path().is_dir() {
                    dirs.push(e2.path());
                }
            }
        }
    }
    for d in dirs {
        if let Some(m) = crate::lang::go::module_path(&d) {
            out.push((m, d));
        }
    }
    out.sort_by_key(|(m, _)| std::cmp::Reverse(m.len()));
    out
}

/// The coverage a profile says (`root`: the project folder).
pub fn parse_profile(text: &str, root: &Path) -> Coverage {
    let mods = modules(root);
    let mut files: Vec<FileCoverage> = Vec::new();
    for line in text.lines() {
        if line.starts_with("mode:") || line.trim().is_empty() {
            continue;
        }
        let Some((place, rest)) = line
            .rsplit_once(' ')
            .and_then(|(a, count)| a.rsplit_once(' ').map(|(p, _stmts)| (p, count)))
        else {
            continue;
        };
        let Ok(count) = rest.trim().parse::<u64>() else {
            continue;
        };
        let Some((name, range)) = place.rsplit_once(':') else {
            continue;
        };
        let Some((from, to)) = range.split_once(',') else {
            continue;
        };
        let (Some(start), Some(end)) = (
            from.split('.').next().and_then(|n| n.parse::<u32>().ok()),
            to.split('.').next().and_then(|n| n.parse::<u32>().ok()),
        ) else {
            continue;
        };
        let path = mods
            .iter()
            .find_map(|(m, dir)| {
                name.strip_prefix(m.as_str())
                    .and_then(|r| r.strip_prefix('/'))
                    .map(|rel| dir.join(rel))
            })
            .unwrap_or_else(|| {
                let p = Path::new(name);
                if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    root.join(p)
                }
            });
        let f = match files.iter().position(|f| f.path == path) {
            Some(i) => &mut files[i],
            None => {
                files.push(FileCoverage {
                    path,
                    ..Default::default()
                });
                files.last_mut().unwrap()
            }
        };
        for l in start..=end {
            let e = f.lines.entry(l).or_insert(0);
            *e = (*e).max(count);
        }
    }
    Coverage {
        files,
        tool: "go test -cover".into(),
    }
}

/// The tests of the Go project in `root`, with coverage, here.
pub fn local(
    root: &Path,
    go: &Path,
    stop: &StopFlag,
    report: &dyn Fn(String),
) -> Result<Coverage, String> {
    let dir = work_dir(root);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let profile = dir.join("go.cover.out");
    let _ = std::fs::remove_file(&profile);
    let mut args: Vec<String> = vec![
        "test".into(),
        "-count=1".into(),
        "-covermode=atomic".into(),
        format!("-coverprofile={}", profile.display()),
    ];
    if let Some(t) = crate::lang::go::tags_flag(&crate::lang::go::settings()) {
        args.push(format!("-tags={t}"));
    }
    args.extend(crate::lang::split_words(
        &crate::lang::go::settings().test_args,
    ));
    args.push("./...".into());
    report(format!("go {}", args.join(" ")));
    let mut c = Command::new(go);
    c.args(&args)
        .current_dir(root)
        .envs(crate::lang::go::go_env(go));
    super::run::run_streaming(&mut c, stop, &mut |l| report(l))?;
    if stop.stopped() {
        return Err("Coverage stopped.".into());
    }
    let text = std::fs::read_to_string(&profile).map_err(|_| {
        "go test wrote no coverage profile (did the packages build? see Messages).".to_string()
    })?;
    let mut cov = parse_profile(&text, root);
    if cov.files.is_empty() {
        return Err("The profile has no covered files (does the project have tests?).".into());
    }
    cov.retain_inside(root);
    Ok(cov)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_becomes_line_coverage() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-gocov-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("go.mod"), "module example.com/m\n\ngo 1.22\n").unwrap();
        let text = "mode: atomic\nexample.com/m/calc.go:5.20,7.2 1 3\nexample.com/m/calc.go:9.20,11.2 1 0\nexample.com/m/sub/s.go:3.2,3.10 1 1\n";
        let cov = parse_profile(text, &dir);
        assert_eq!(cov.files.len(), 2);
        let calc = cov
            .files
            .iter()
            .find(|f| f.path == dir.join("calc.go"))
            .unwrap();
        assert_eq!(calc.lines.get(&6), Some(&3));
        assert_eq!(calc.lines.get(&10), Some(&0));
        assert_eq!((calc.covered(), calc.total()), (3, 6));
        assert!(
            cov.files
                .iter()
                .any(|f| f.path == dir.join("sub").join("s.go"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
