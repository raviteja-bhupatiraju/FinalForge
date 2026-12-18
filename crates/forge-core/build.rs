//! Turns `docs/src/components.toml` (a line on what each component is)
//! into the table the palette's hover tips read.

use std::path::PathBuf;

fn main() {
    class_purposes();
    build_id();
}

/// `FINAL_FORGE_BUILD_ID` for `brand::BUILD_ID` (REL-12): `$FINAL_FORGE_BUILD_ID` when set (the release drivers set
/// it, because a tree rsync'd to the build server has no `.git`); else, for a release build, `git rev-parse` of
/// HEAD (plus `-dirty` when the tree has changes); `dev` for other profiles (so a commit does not rebuild the
/// IDE); `local-YYYYMMDD` (the UTC date) without Git, so About never says the build is unknown.  Never fails the build.
fn build_id() {
    println!("cargo:rerun-if-env-changed=FINAL_FORGE_BUILD_ID");
    println!("cargo:rerun-if-env-changed=PROFILE");
    let given = std::env::var("FINAL_FORGE_BUILD_ID")
        .ok()
        .filter(|v| !v.is_empty());
    let release = std::env::var("PROFILE").is_ok_and(|p| p != "debug");
    let id = match given {
        Some(v) => v,
        None if !release => "dev".to_string(),
        None => {
            let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
            let git_dir = manifest.join("..").join("..").join(".git");
            if git_dir.join("HEAD").exists() {
                println!("cargo:rerun-if-changed={}", git_dir.join("HEAD").display());
                println!(
                    "cargo:rerun-if-changed={}",
                    git_dir.join("logs").join("HEAD").display()
                );
            }
            let git = |args: &[&str]| {
                std::process::Command::new("git")
                    .args(args)
                    .current_dir(&manifest)
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            };
            match git(&["rev-parse", "--short=12", "HEAD"]).filter(|h| !h.is_empty()) {
                Some(h) if git(&["status", "--porcelain"]).is_some_and(|s| !s.is_empty()) => {
                    format!("{h}-dirty")
                }
                Some(h) => h,
                None => local_id(std::time::SystemTime::now()),
            }
        }
    };
    println!("cargo:rustc-env=FINAL_FORGE_BUILD_ID={id}");
}

/// `local-YYYYMMDD`: the id of a release built from a tree without Git history.
fn local_id(now: std::time::SystemTime) -> String {
    let days = now
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400) as i64;
    let (y, m, d) = civil_from_days(days);
    format!("local-{y:04}{m:02}{d:02}")
}

/// The proleptic Gregorian date of a day count since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn a_tree_without_git_gets_a_dated_id() {
        let at = |secs| local_id(UNIX_EPOCH + Duration::from_secs(secs));
        assert_eq!(at(0), "local-19700101");
        assert_eq!(at(1_782_000_000), "local-20260621");
        assert_eq!(at(951_782_400), "local-20000229");
    }
}

/// `$OUT_DIR/class_purposes.rs`: `CLASS_PURPOSES`, `(class, what it is)`
/// sorted by class, from the lines `Class = "text"` of
/// `docs/src/components.toml` (the component reference's first sentences).
fn class_purposes() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let file = manifest
        .join("..")
        .join("..")
        .join("docs")
        .join("src")
        .join("components.toml");
    println!("cargo:rerun-if-changed={}", file.display());
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) => {
            // DESIGN-19: say so, but do not fail (packagers may build without docs).
            println!(
                "cargo:warning=forge-core: {} not read ({e}); the palette will have no component descriptions",
                file.display()
            );
            String::new()
        }
    };
    let mut pairs: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let (name, value) = (name.trim(), value.trim());
        let Some(value) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
            continue;
        };
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        pairs.push((
            name.to_string(),
            value.replace("\\\"", "\"").replace("\\\\", "\\"),
        ));
    }
    pairs.sort();
    pairs.dedup_by(|a, b| a.0 == b.0);
    if pairs.is_empty() && !text.is_empty() {
        println!(
            "cargo:warning=forge-core: {} has no component descriptions; the palette will show none",
            file.display()
        );
    }
    let mut code = String::from(
        "/// What each component is, one line (from docs/src/components.toml), sorted by class.\nstatic CLASS_PURPOSES: &[(&str, &str)] = &[\n",
    );
    for (n, v) in &pairs {
        code.push_str(&format!("    ({n:?}, {v:?}),\n"));
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("class_purposes.rs");
    if std::fs::read_to_string(&out).ok().as_deref() != Some(code.as_str()) {
        std::fs::write(out, code).unwrap();
    }
}
