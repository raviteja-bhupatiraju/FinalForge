//! A local mirror of a remote folder, kept in step both ways with nothing
//! installed on the remote side but `find` and `tar`.  The IDE works on the
//! mirror (its tree, editors, search and file watcher need no changes);
//! this module copies what changed on either side to the other.
//!
//! The rule is the one a three-way merge uses: a record of what both sides
//! looked like at the last agreement (the *base*).  A file whose local
//! signature differs from the base changed locally; one whose remote
//! signature differs changed remotely; both is a conflict, which is
//! reported and left alone.  Signatures are only ever compared with
//! signatures of the same side, so clock differences between the machines
//! do not matter.
//!
//! Watching is polling: the remote side is listed with `find` each time
//! (a few hundred milliseconds over a shared SSH connection).  A change
//! notifier (`inotifywait`) would be faster but is not installed on most
//! hosts, and the polling path is the one that always works.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::transport::{Failure, Transport};
use super::wsl::sh_quote;

/// Folders that are not mirrored wherever they are (caches and VCS data:
/// large, and rebuilt where they are used).
pub const EXCLUDED_ANYWHERE: &[&str] = &[
    ".git",
    "node_modules",
    ".venv",
    "__pycache__",
    ".zig-cache",
    "zig-cache",
    "nimcache",
    ".rust-studio-sync",
];

/// Build output folders: only the ones at the top of the project are
/// excluded (`src/target/` can be a source folder).  A nested `target`
/// holding cargo's `CACHEDIR.TAG` is build output too.
pub const EXCLUDED_AT_ROOT: &[&str] = &["target", "dist", "zig-out"];

/// Larger files stay on the remote side.
pub const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

/// The file the mirror keeps its base in.
pub const BASE_FILE: &str = ".rust-studio-sync.json";
/// The base is written here first, then renamed over [`BASE_FILE`].
pub const BASE_TMP_FILE: &str = ".rust-studio-sync.json.tmp";
/// The list of names a push hands to `tar`.
pub const LIST_FILE: &str = ".rust-studio-sync.list";

/// The folder (inside the mirror, and inside the remote project folder)
/// that incoming files are staged in.
const STAGE: &str = ".rust-studio-sync/incoming";
const EXPECTED_FILE: &str = ".rust-studio-sync/expected.list";

type LocalVersion = Option<(Sig, [u8; 32])>;
type LocalVersions = BTreeMap<String, LocalVersion>;

#[derive(Default)]
struct Transfer {
    copied: Manifest,
    conflicts: Vec<String>,
}

fn local_version(root: &Path, path: &str) -> Result<LocalVersion, Failure> {
    check_local_path(root, path)?;
    let file = match std::fs::File::open(root.join(path)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Failure::Other(format!("could not read {path}: {e}"))),
    };
    let metadata = file.metadata().map_err(|e| Failure::Other(e.to_string()))?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(file, MAX_FILE_BYTES + 1),
        &mut bytes,
    )
    .map_err(|e| Failure::Other(e.to_string()))?;
    Ok(Some((
        Sig {
            size: metadata.len(),
            mtime: metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64),
        },
        Sha256::digest(&bytes).into(),
    )))
}

fn version_text(sig: Option<&Sig>) -> String {
    sig.map_or_else(
        || "-".into(),
        |s| {
            format!(
                "{}:{}{}:{:03}",
                s.size,
                if s.mtime < 0 { "-" } else { "" },
                s.mtime.unsigned_abs() / 1000,
                s.mtime.unsigned_abs() % 1000
            )
        },
    )
}

fn mtime_millis(text: &str) -> Option<i64> {
    let text = text.trim();
    let negative = text.starts_with('-');
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let (seconds, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if seconds.is_empty()
        || !seconds
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let mut fraction_ms = 0i128;
    for digit in fraction
        .bytes()
        .take(3)
        .chain(std::iter::repeat(b'0'))
        .take(3)
    {
        fraction_ms = fraction_ms * 10 + i128::from(digit - b'0');
    }
    let millis = seconds
        .parse::<i128>()
        .ok()?
        .checked_mul(1000)?
        .checked_add(fraction_ms)?;
    i64::try_from(if negative {
        millis.checked_neg()?
    } else {
        millis
    })
    .ok()
}

const CHECK_VERSION: &str = r#"file_version() {
    if find "$1" -maxdepth 0 -printf '' >/dev/null 2>&1; then
        value=$(find "$1" -maxdepth 0 -type f -printf '%s:%T@' 2>/dev/null) || return 1
    else
        value=$(stat -f '%z:%m' "$1" 2>/dev/null) || return 1
    fi
    [ -n "$value" ] || return 1
    size=${value%%:*}; stamp=${value#*:}; seconds=${stamp%%.*}; fraction=000
    case "$stamp" in *.*) fraction=${stamp#*.}000;; esac
    fraction=${fraction%"${fraction#???}"}
    if [ "$seconds:$fraction" = '-0:000' ]; then seconds=0; fi
    printf '%s:%s:%s' "$size" "$seconds" "$fraction"
}
unchanged() {
    [ "$2" = '*' ] && return 0
    if [ "$2" = '-' ]; then [ ! -e "$1" ] && [ ! -L "$1" ]; return; fi
    [ -f "$1" ] && [ "$(file_version "$1")" = "$2" ]
}"#;

fn expected_list(files: &[String], expected: Option<&Manifest>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for path in files {
        bytes.extend_from_slice(format!("./{path}\0").as_bytes());
        let version = expected.map_or_else(|| "*".into(), |m| version_text(m.get(path)));
        bytes.extend_from_slice(version.as_bytes());
        bytes.push(0);
    }
    bytes
}

fn transfer_result(bytes: &[u8], files: &[String]) -> Result<Transfer, Failure> {
    let mut result = Transfer::default();
    let mut fields: Vec<&[u8]> = bytes.split(|b| *b == 0).collect();
    if fields.last() == Some(&b"".as_slice()) {
        fields.pop();
    }
    if !fields.len().is_multiple_of(3) {
        return Err(Failure::Other("invalid sync transfer receipt".into()));
    }
    for entry in fields.as_chunks::<3>().0 {
        let path = std::str::from_utf8(entry[1]).map_err(|e| Failure::Other(e.to_string()))?;
        let path = path.strip_prefix("./").unwrap_or(path);
        if !files.iter().any(|f| f == path) {
            return Err(Failure::Other(
                "unexpected file in sync transfer receipt".into(),
            ));
        }
        match entry[0] {
            b"X" => result.conflicts.push(path.to_string()),
            b"C" => {
                let version =
                    std::str::from_utf8(entry[2]).map_err(|e| Failure::Other(e.to_string()))?;
                let parts: Vec<&str> = version.split(':').collect();
                let signature = (|| {
                    if parts.len() != 3 {
                        return None;
                    }
                    Some(Sig {
                        size: parts[0].parse().ok()?,
                        mtime: mtime_millis(&format!("{}.{}", parts[1], parts[2]))?,
                    })
                })()
                .ok_or_else(|| Failure::Other("invalid sync file signature".into()))?;
                result.copied.insert(path.to_string(), signature);
            }
            _ => return Err(Failure::Other("invalid sync transfer receipt".into())),
        }
    }
    Ok(result)
}

/// Whether `name` is one of the sync bookkeeping files.
fn is_internal(name: &str) -> bool {
    name == BASE_FILE || name == BASE_TMP_FILE || name == LIST_FILE
}

/// What a file looked like: its size and modification time (milliseconds).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sig {
    pub size: u64,
    pub mtime: i64,
}

pub type Manifest = BTreeMap<String, Sig>;

/// A listing of one side.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub files: Manifest,
    /// Files over [`MAX_FILE_BYTES`]: they exist but are never transferred,
    /// and must not be read as "deleted".
    pub skipped: BTreeSet<String>,
    /// Names the local file system cannot hold (Windows): not mirrored.
    pub unsupported: BTreeSet<String>,
    /// False when part of the folder could not be read.
    pub complete: bool,
}

/// The files listed by [`remote_manifest_script`].  `windows` is whether
/// the mirror is on a Windows host.  A listing without its closing
/// `@done` record was cut short: an error.
pub fn parse_remote(text: &str, windows: bool) -> Result<Listing, Failure> {
    let mut l = Listing::default();
    let mut done = None;
    // GNU `find` writes `size<TAB>mtime<TAB>path<NUL>`: any file name is exact. The BSD
    // fallback cannot write NUL and keeps `path<TAB>size<TAB>mtime` lines, so names with
    // a newline are not representable there (REMOTE-14).
    let nul = text.contains('\0');
    let records: Vec<&str> = if nul {
        text.split('\0').collect()
    } else {
        text.lines().collect()
    };
    for line in records {
        if let Some(code) = line.strip_prefix("@done\t") {
            done = Some(code.trim() == "0");
            continue;
        }
        let mut it = line.splitn(3, '\t');
        let (a, b, c) = (it.next(), it.next(), it.next());
        let (Some(a), Some(b), Some(c)) = (a, b, c) else {
            continue;
        };
        let (path, size, mtime) = if nul { (c, a, b) } else { (a, b, c) };
        let path = path.strip_prefix("./").unwrap_or(path);
        let (Ok(size), Some(mtime)) = (size.trim().parse::<u64>(), mtime_millis(mtime)) else {
            continue;
        };
        if path.is_empty()
            || (!nul && path.contains(['\r', '\n']))
            || is_internal(path)
            || !is_safe_relative(path)
        {
            continue;
        }
        if size > MAX_FILE_BYTES {
            l.skipped.insert(path.to_string());
            continue;
        }
        if windows && super::windows_unsafe(path) {
            l.unsupported.insert(path.to_string());
            continue;
        }
        l.files.insert(path.to_string(), Sig { size, mtime });
    }
    let Some(complete) = done else {
        return Err(Failure::Other("the remote listing was cut short".into()));
    };
    l.complete = complete;
    if windows {
        // Names that differ only in case would land on one NTFS file.
        let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for k in l.files.keys() {
            groups.entry(k.to_lowercase()).or_default().push(k.clone());
        }
        for group in groups.into_values().filter(|g| g.len() > 1) {
            for k in group {
                l.files.remove(&k);
                l.unsupported.insert(k);
            }
        }
    }
    Ok(l)
}

/// Whether `path` stays inside the folder it is relative to: the listing
/// comes from the remote host, and a name like `../../.bashrc` or
/// `/etc/x` must never be pulled or deleted in the mirror.
fn is_safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\0')
        && !path.starts_with(['/', '\\'])
        && !(cfg!(windows) && path.contains(':'))
        && path.split(['/', '\\']).all(|seg| seg != ".." && seg != ".")
}

/// A shell script that lists the files under `root`: `path<TAB>size<TAB>mtime`,
/// then a closing `@done<TAB>status` record (status 0: every folder was read).
pub fn remote_manifest_script(root: &str) -> String {
    let anywhere = EXCLUDED_ANYWHERE
        .iter()
        .map(|d| format!("-name {}", sh_quote(d)))
        .collect::<Vec<_>>();
    let at_root = EXCLUDED_AT_ROOT
        .iter()
        .map(|d| format!("-path {}", sh_quote(&format!("./{d}"))))
        .collect::<Vec<_>>();
    let dirs = anywhere
        .into_iter()
        .chain(at_root)
        .chain([r"\( -name target -exec test -e {}/CACHEDIR.TAG \; \)".to_string()])
        .collect::<Vec<_>>()
        .join(" -o ");
    let prune = format!(r"\( -type d \( {dirs} \) -prune \) -o -type f");
    // The method is chosen by what `find` can do, not by whether it failed: a
    // folder that cannot be read makes GNU find fail too.
    format!(
        "cd {r} 2>/dev/null || {{ echo 'remote folder not found: '{r} >&2; exit 3; }}; if find . -maxdepth 0 -printf '' 2>/dev/null; then find . {prune} -printf '%s\\t%T@\\t%P\\0' 2>/dev/null; else find . {prune} -exec stat -f '%N%t%z%t%m' {{}} + 2>/dev/null; fi; printf '@done\\t%s\\n' \"$?\"; exit 0",
        r = sh_quote(root)
    )
}

/// The files under the mirror `root`.
pub fn local_manifest(root: &Path) -> Listing {
    fn walk(dir: &Path, prefix: &str, out: &mut Listing) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            out.complete = false;
            return;
        };
        for entry in rd {
            let Ok(e) = entry else {
                out.complete = false;
                continue;
            };
            let Some(name) = e.file_name().to_str().map(str::to_owned) else {
                out.complete = false;
                continue;
            };
            let Ok(ft) = e.file_type() else {
                out.complete = false;
                continue;
            };
            if ft.is_symlink() {
                out.complete = false;
                continue;
            }
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if ft.is_dir() {
                let excluded = EXCLUDED_ANYWHERE.contains(&name.as_str())
                    || (prefix.is_empty() && EXCLUDED_AT_ROOT.contains(&name.as_str()))
                    || (name == "target" && e.path().join("CACHEDIR.TAG").is_file());
                if !excluded {
                    walk(&e.path(), &rel, out);
                }
            } else if ft.is_file() && !is_internal(&name) {
                let Ok(md) = e.metadata() else {
                    out.complete = false;
                    continue;
                };
                if md.len() > MAX_FILE_BYTES {
                    out.skipped.insert(rel);
                    continue;
                }
                let mtime = md
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as i64);
                out.files.insert(
                    rel,
                    Sig {
                        size: md.len(),
                        mtime,
                    },
                );
            }
        }
    }
    let mut l = Listing {
        complete: true,
        ..Listing::default()
    };
    walk(root, "", &mut l);
    l
}

/// What both sides looked like when they last agreed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Base {
    pub files: BTreeMap<String, (Sig, Sig)>,
}

impl Base {
    pub fn to_json(&self) -> String {
        let files: serde_json::Map<String, Value> = self
            .files
            .iter()
            .map(|(k, (l, r))| (k.clone(), json!([l.size, l.mtime, r.size, r.mtime])))
            .collect();
        json!({"v": 1, "files": files}).to_string()
    }

    /// Reads a saved base; `None` when the text is not a version 1 base file.
    pub fn parse(text: &str) -> Option<Base> {
        let v = serde_json::from_str::<Value>(text).ok()?;
        if v.get("v").and_then(Value::as_u64) != Some(1) {
            return None;
        }
        let files = v.get("files")?.as_object()?;
        let mut b = Base::default();
        for (k, a) in files {
            if !is_safe_relative(k) || is_internal(k) {
                continue;
            }
            let Some(a) = a.as_array() else { continue };
            if let (Some(ls), Some(lm), Some(rs), Some(rm)) = (
                a.first().and_then(Value::as_u64),
                a.get(1).and_then(Value::as_i64),
                a.get(2).and_then(Value::as_u64),
                a.get(3).and_then(Value::as_i64),
            ) {
                b.files.insert(
                    k.clone(),
                    (
                        Sig {
                            size: ls,
                            mtime: lm,
                        },
                        Sig {
                            size: rs,
                            mtime: rm,
                        },
                    ),
                );
            }
        }
        Some(b)
    }

    /// Like [`Base::parse`], an unreadable text gives an empty base.
    pub fn from_json(text: &str) -> Base {
        Base::parse(text).unwrap_or_default()
    }

    /// A missing file is an empty base; a file that exists but cannot be
    /// read as a base is an error (the caller keeps an empty base and says so).
    pub fn load(mirror: &Path) -> Result<Base, String> {
        let path = mirror.join(BASE_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Base::default()),
            Err(e) => return Err(format!("could not read {}: {e}", path.display())),
        };
        Base::parse(&text).ok_or_else(|| format!("{} is not a valid sync state", path.display()))
    }

    /// Written through a temporary file and a rename (`ccl::fsutil`): a crash
    /// never leaves half a file.
    pub fn save(&self, mirror: &Path) -> std::io::Result<()> {
        ccl::fsutil::write_atomic(mirror.join(BASE_FILE), self.to_json())
    }
}

/// What to do to bring the two sides together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Remote to local.
    pub pull: Vec<String>,
    /// Local to remote.
    pub push: Vec<String>,
    pub delete_local: Vec<String>,
    pub delete_remote: Vec<String>,
    /// Changed on both sides: left alone.
    pub conflicts: Vec<String>,
    /// Already the same on both sides (recorded in the base).
    pub agree: Vec<String>,
    /// Gone from both sides.
    pub forget: Vec<String>,
    /// Over the size limit on one side or both: never transferred or deleted.
    pub too_large: Vec<String>,
    /// Names the local file system cannot hold: not mirrored.
    pub unsupported: Vec<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.pull.is_empty()
            && self.push.is_empty()
            && self.delete_local.is_empty()
            && self.delete_remote.is_empty()
    }
}

/// The three-way comparison.
pub fn plan(base: &Base, local: &Manifest, remote: &Manifest) -> Plan {
    let mut p = Plan::default();
    let mut paths: Vec<&String> = local
        .keys()
        .chain(remote.keys())
        .chain(base.files.keys())
        .collect();
    paths.sort();
    paths.dedup();
    for path in paths {
        let (l, r, b) = (local.get(path), remote.get(path), base.files.get(path));
        let name = path.clone();
        match b {
            None => match (l, r) {
                // Both sides have it, it differs and nothing says which side is
                // newer (clocks of two machines are not comparable): left alone.
                (Some(_), Some(_)) => p.conflicts.push(name),
                (Some(_), None) => p.push.push(name),
                (None, Some(_)) => p.pull.push(name),
                (None, None) => {}
            },
            Some((bl, br)) => {
                let lc = l != Some(bl);
                let rc = r != Some(br);
                match (lc, rc) {
                    (false, false) => {}
                    (true, false) => {
                        if l.is_some() {
                            p.push.push(name)
                        } else {
                            p.delete_remote.push(name)
                        }
                    }
                    (false, true) => {
                        if r.is_some() {
                            p.pull.push(name)
                        } else {
                            p.delete_local.push(name)
                        }
                    }
                    (true, true) => match (l, r) {
                        (None, None) => p.forget.push(name),
                        // Deleted on one side, edited on the other: the edit wins.
                        (None, Some(_)) => p.pull.push(name),
                        (Some(_), None) => p.push.push(name),
                        (Some(_), Some(_)) => p.conflicts.push(name),
                    },
                }
            }
        }
    }
    p
}

/// [`plan`] over listings: a path that is too large (or cannot be held)
/// on either side is never transferred or deleted, and its base entry is
/// left alone.
pub fn plan_listings(base: &Base, local: &Listing, remote: &Listing) -> Plan {
    let mut p = plan(base, &local.files, &remote.files);
    let skip: BTreeSet<&String> = local.skipped.iter().chain(&remote.skipped).collect();
    let unsupported: BTreeSet<&String> = local
        .unsupported
        .iter()
        .chain(&remote.unsupported)
        .collect();
    for list in [
        &mut p.pull,
        &mut p.push,
        &mut p.delete_local,
        &mut p.delete_remote,
        &mut p.conflicts,
        &mut p.agree,
        &mut p.forget,
    ] {
        list.retain(|n| !skip.contains(n) && !unsupported.contains(n));
    }
    if !local.complete {
        p.delete_remote.clear();
        p.forget.clear();
    }
    if !remote.complete {
        p.delete_local.clear();
        p.forget.clear();
    }
    p.too_large = skip.into_iter().cloned().collect();
    p.unsupported = unsupported.into_iter().cloned().collect();
    p
}

/// The two sides as they were when the plan was made (`before`) and after
/// the transfers ran (`after`), as (local, remote).
pub type Sides<'a> = (&'a Manifest, &'a Manifest);

/// Records the outcome of a plan.  What is recorded for a path is what
/// both sides looked like *when the content was copied*: the side that
/// was written has its post-transfer signature, the side that was read
/// has the plan-time one.  A file saved while the round ran then differs
/// from its record and travels again next round.
pub fn settle(base: &mut Base, plan: &Plan, before: Sides, after: Sides) {
    let ((local0, remote0), (local1, remote1)) = (before, after);
    let mut record = |path: &String, l: Option<&Sig>, r: Option<&Sig>| match (l, r) {
        (Some(l), Some(r)) => {
            base.files.insert(path.clone(), (*l, *r));
        }
        _ => {
            base.files.remove(path);
        }
    };
    for path in &plan.push {
        record(path, local0.get(path), remote1.get(path));
    }
    for path in &plan.pull {
        record(path, local1.get(path), remote0.get(path));
    }
    for path in &plan.agree {
        record(path, local0.get(path), remote0.get(path));
    }
    for path in plan
        .delete_local
        .iter()
        .chain(&plan.delete_remote)
        .chain(&plan.forget)
    {
        if !local1.contains_key(path) && !remote1.contains_key(path) {
            base.files.remove(path);
        }
    }
}

// ---- running a plan ---------------------------------------------------------------------

const QUICK: Duration = Duration::from_secs(30);
const BULK: Duration = Duration::from_secs(600);

/// A flag that is never set (for callers that cannot be canceled).
pub static NEVER: AtomicBool = AtomicBool::new(false);

fn cancelled() -> Failure {
    Failure::Other("canceled".into())
}

fn is_cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Acquire)
}

fn fail_text(t: &Transport, out: &super::transport::Output) -> Failure {
    let e = out.err_text();
    if e.contains("remote folder not found") {
        Failure::Other(e.trim().to_string())
    } else {
        super::transport::classify_output(t, out)
    }
}

/// The remote folder's files.
pub fn remote_manifest(t: &Transport, root: &str, cancel: &AtomicBool) -> Result<Listing, Failure> {
    let out = t.run_cancellable(None, &remote_manifest_script(root), None, QUICK, cancel)?;
    if !out.ok {
        return Err(fail_text(t, &out));
    }
    parse_remote(&out.text(), cfg!(windows))
}

fn local_tar() -> &'static str {
    "tar"
}

fn check_paths(files: &[String]) -> Result<(), Failure> {
    if let Some(path) = files
        .iter()
        .find(|f| !is_safe_relative(f) || is_internal(f))
    {
        return Err(Failure::Other(format!("unsafe sync path: {path:?}")));
    }
    Ok(())
}

/// Reject existing symlinks in every component, including the leaf and staging paths.
fn check_local_path(root: &Path, relative: &str) -> Result<(), Failure> {
    let mut path = root.to_path_buf();
    for component in Path::new(relative).components() {
        path.push(component);
        match std::fs::symlink_metadata(&path) {
            Ok(md) if md.file_type().is_symlink() => {
                return Err(Failure::Other(format!(
                    "symlink in sync path: {}",
                    path.display()
                )));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(Failure::Other(format!(
                    "could not inspect {}: {e}",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

const CHECK_SHELL_PATH: &str = r#"check_path() { checked_path=$1; while [ "$checked_path" != . ]; do if [ -L "$checked_path" ]; then printf "symlink in sync path: %s\n" "$checked_path" >&2; return 1; fi; case "$checked_path" in */*) checked_path=${checked_path%/*};; *) break;; esac; done; }"#;

fn check_remote_paths(
    t: &Transport,
    root: &str,
    files: &[String],
    cancel: &AtomicBool,
) -> Result<(), Failure> {
    let script = format!(
        "xargs -0 sh -c {} sh",
        sh_quote(&format!(
            r#"{CHECK_SHELL_PATH}; for f do check_path "$f" || exit 1; done"#
        ))
    );
    let list = tar_file_list(files)?;
    let out = t.run_cancellable(Some(root), &script, Some(list.as_bytes()), QUICK, cancel)?;
    if !out.ok {
        return Err(fail_text(t, &out));
    }
    Ok(())
}

/// NUL-delimited names are literal to tar, including leading dashes and backslashes.
fn tar_file_list(files: &[String]) -> Result<String, Failure> {
    check_paths(files)?;
    Ok(files.iter().map(|f| format!("./{f}\0")).collect())
}

/// Copies `files` from the remote folder `root` into `mirror`.  The files
/// are unpacked into a staging folder first and moved into place only when
/// the whole transfer succeeded, so an interrupted pull leaves no
/// truncated file (whose fresh modification time would look like an edit).
pub fn pull(
    t: &Transport,
    root: &str,
    mirror: &Path,
    files: &[String],
    cancel: &AtomicBool,
) -> Result<(), Failure> {
    let versions = files
        .iter()
        .map(|f| local_version(mirror, f).map(|v| (f.clone(), v)))
        .collect::<Result<LocalVersions, _>>()?;
    let result = pull_checked(t, root, mirror, files, cancel, &versions)?;
    if result.conflicts.is_empty() {
        Ok(())
    } else {
        Err(Failure::Other(format!(
            "files changed during pull: {}",
            result.conflicts.join(", ")
        )))
    }
}

fn pull_checked(
    t: &Transport,
    root: &str,
    mirror: &Path,
    files: &[String],
    cancel: &AtomicBool,
    versions: &LocalVersions,
) -> Result<Transfer, Failure> {
    if files.is_empty() {
        return Ok(Transfer::default());
    }
    let list = tar_file_list(files)?;
    for f in files {
        check_local_path(mirror, f)?;
    }
    check_local_path(mirror, STAGE)?;
    check_remote_paths(t, root, files, cancel)?;
    let stage = mirror.join(".rust-studio-sync").join("incoming");
    let remove_stage = || match std::fs::remove_dir_all(&stage) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Failure::Other(format!(
            "could not clear {}: {e}",
            stage.display()
        ))),
        _ => Ok(()),
    };
    remove_stage()?;
    std::fs::create_dir_all(&stage)
        .map_err(|e| Failure::Other(format!("could not make {}: {e}", stage.display())))?;
    let r = pull_into(t, root, &stage, &list, cancel)
        .and_then(|()| move_staged(&stage, mirror, files, versions));
    let _ = std::fs::remove_dir_all(&stage);
    r
}

fn pull_into(
    t: &Transport,
    root: &str,
    stage: &Path,
    list: &str,
    cancel: &AtomicBool,
) -> Result<(), Failure> {
    let (prog, args) = t.script_command(Some(root), "tar -cf - --null -T -", false);
    let mut remote = Command::new(&prog);
    remote
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::workflow::hide_console(&mut remote);
    let mut remote = remote
        .spawn()
        .map_err(|e| super::transport::spawn_failure(&e, &t.local_program()))?;
    let mut local_command = Command::new(local_tar());
    local_command
        .args(["-xf", "-", "-C"])
        .arg(stage)
        .stdin(
            remote
                .stdout
                .take()
                .map(Stdio::from)
                .unwrap_or_else(Stdio::null),
        )
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    crate::workflow::hide_console(&mut local_command);
    let local = local_command
        .spawn()
        .map_err(|e| super::transport::spawn_failure(&e, "tar"));
    drop(local_command);
    let local = match local {
        Ok(l) => l,
        Err(f) => {
            let _ = remote.kill();
            let _ = remote.wait();
            return Err(f);
        }
    };
    if let Some(mut stdin) = remote.stdin.take() {
        let _ = stdin.write_all(list.as_bytes());
    }
    finish(remote, local, t, BULK, cancel).map(|_| ())
}

/// Moves the unpacked files from the staging folder to their places.
fn move_staged(
    stage: &Path,
    mirror: &Path,
    files: &[String],
    versions: &LocalVersions,
) -> Result<Transfer, Failure> {
    let mut result = Transfer::default();
    for f in files {
        check_local_path(stage, f)?;
        check_local_path(mirror, f)?;
        let incoming = local_version(stage, f)?
            .ok_or_else(|| Failure::Other(format!("missing staged file {f}")))?;
        if versions.get(f) != Some(&local_version(mirror, f)?) {
            result.conflicts.push(f.clone());
            continue;
        }
        let (src, dst) = (stage.join(f), mirror.join(f));
        let err =
            |e: std::io::Error| Failure::Other(format!("could not write {}: {e}", dst.display()));
        if let Some(dir) = dst.parent() {
            std::fs::create_dir_all(dir).map_err(err)?;
        }
        if std::fs::rename(&src, &dst).is_err() {
            std::fs::copy(&src, &dst).map_err(err)?;
            let _ = std::fs::remove_file(&src);
        }
        match local_version(mirror, f)? {
            Some((sig, hash)) if hash == incoming.1 => {
                result.copied.insert(f.clone(), sig);
            }
            _ => result.conflicts.push(f.clone()),
        }
    }
    Ok(result)
}

/// The remote side of a push: the archive is unpacked into a staging
/// folder, then each file is written *in place* when it exists (it keeps
/// its inode, mode and owner: a tar made on Windows has no executable
/// bits) and moved into place when it is new.  Plain POSIX `sh`.
fn push_script(root: &str) -> String {
    const TEMPLATE: &str = r#"R=@R@; s=@S@; mkdir -p "$R" && cd "$R" || exit 1; @CHECK@; check_path "$s" || exit 1; rm -rf "$s"; mkdir -p "$s" && tar -xf - -C "$s" && xargs -0 -n 2 sh -c '@CHECK@; @VERSION@; s=$1; shift; while [ "$#" -ge 2 ]; do f=$1; expected=$2; shift 2; p=$s/$f; check_path "$f" && check_path "$p" || exit 1; if ! unchanged "$f" "$expected"; then printf "X\000%s\000-\000" "$f"; continue; fi; version=$(file_version "$p") || exit 1; if [ -f "$f" ]; then cat "$p" > "$f" && touch -r "$p" "$f"; else mkdir -p "$(dirname "$f")" && mv "$p" "$f"; fi || exit 1; printf "C\000%s\000%s\000" "$f" "$version"; done' sh "$s" < "$s/@EXPECTED@"; rc=$?; rm -rf "$s"; exit $rc"#;
    TEMPLATE
        .replace("@CHECK@", CHECK_SHELL_PATH)
        .replace("@VERSION@", &CHECK_VERSION.replace('\'', "'\"'\"'"))
        .replace("@R@", &sh_quote(root))
        .replace("@S@", STAGE)
        .replace("@EXPECTED@", EXPECTED_FILE)
}

/// Copies `files` from `mirror` to the remote folder `root`.
pub fn push(
    t: &Transport,
    root: &str,
    mirror: &Path,
    files: &[String],
    cancel: &AtomicBool,
) -> Result<(), Failure> {
    push_checked(t, root, mirror, files, cancel, None).map(|_| ())
}

fn push_checked(
    t: &Transport,
    root: &str,
    mirror: &Path,
    files: &[String],
    cancel: &AtomicBool,
    expected: Option<&Manifest>,
) -> Result<Transfer, Failure> {
    if files.is_empty() {
        return Ok(Transfer::default());
    }
    let list_path = mirror.join(LIST_FILE);
    let mut archived = files.to_vec();
    archived.push(EXPECTED_FILE.into());
    let list = tar_file_list(&archived)?;
    for f in files {
        check_local_path(mirror, f)?;
    }
    check_local_path(mirror, LIST_FILE)?;
    check_local_path(mirror, EXPECTED_FILE)?;
    let expected_path = mirror.join(EXPECTED_FILE);
    ccl::fsutil::write_atomic(&expected_path, expected_list(files, expected))
        .map_err(|e| Failure::Other(format!("could not write {}: {e}", expected_path.display())))?;
    std::fs::write(&list_path, list)
        .map_err(|e| Failure::Other(format!("could not write {}: {e}", list_path.display())))?;
    let mut local = Command::new(local_tar());
    local
        .args(["-cf", "-", "-C"])
        .arg(mirror)
        .args(["--null", "-T"])
        .arg(&list_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::workflow::hide_console(&mut local);
    let mut local = match local.spawn() {
        Ok(l) => l,
        Err(e) => {
            let _ = std::fs::remove_file(&list_path);
            let _ = std::fs::remove_file(&expected_path);
            return Err(super::transport::spawn_failure(&e, "tar"));
        }
    };
    let (prog, args) = t.script_command(None, &push_script(root), false);
    let mut remote_command = Command::new(&prog);
    remote_command
        .args(&args)
        .stdin(
            local
                .stdout
                .take()
                .map(Stdio::from)
                .unwrap_or_else(Stdio::null),
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::workflow::hide_console(&mut remote_command);
    let remote = match remote_command.spawn() {
        Ok(r) => r,
        Err(e) => {
            let _ = local.kill();
            let _ = local.wait();
            let _ = std::fs::remove_file(&list_path);
            let _ = std::fs::remove_file(&expected_path);
            return Err(super::transport::spawn_failure(&e, &t.local_program()));
        }
    };
    drop(remote_command);
    let r = finish(remote, local, t, BULK, cancel);
    let _ = std::fs::remove_file(&list_path);
    let _ = std::fs::remove_file(&expected_path);
    transfer_result(&r?, files)
}

/// Waits for both ends of a pipe (`a` is the process on the target, `b`
/// the local `tar`); the first failure is the answer.
fn finish(
    mut a: std::process::Child,
    mut b: std::process::Child,
    t: &Transport,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, Failure> {
    // Drained while the pipe runs: a process whose error output fills the
    // pipe buffer would otherwise block until the timeout.
    let drain = |c: &mut std::process::Child| {
        c.stderr.take().map(|mut e| {
            std::thread::spawn(move || {
                // Bytes, read to the end: text that is not UTF-8 (a localized
                // message) must not stop the draining.
                let mut b = Vec::new();
                let _ = std::io::Read::read_to_end(&mut e, &mut b);
                b
            })
        })
    };
    let (ea, eb) = (drain(&mut a), drain(&mut b));
    let output = a.stdout.take().map(|mut stream| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut stream, &mut bytes).map(|_| bytes)
        })
    });
    let started = std::time::Instant::now();
    let mut results: [Option<std::process::ExitStatus>; 2] = [None, None];
    while results.iter().any(Option::is_none) {
        for (i, c) in [&mut a, &mut b].into_iter().enumerate() {
            if results[i].is_none()
                && let Ok(Some(s)) = c.try_wait()
            {
                results[i] = Some(s);
            }
        }
        let stop = is_cancelled(cancel);
        if stop || started.elapsed() > timeout {
            let _ = a.kill();
            let _ = b.kill();
            let _ = a.wait();
            let _ = b.wait();
            return Err(if stop { cancelled() } else { Failure::Timeout });
        }
        if results.iter().any(Option::is_none) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let bytes = |t: Option<std::thread::JoinHandle<Vec<u8>>>| {
        t.and_then(|t| t.join().ok()).unwrap_or_default()
    };
    let (ea, eb) = (bytes(ea), bytes(eb));
    let output = match output {
        Some(output) => output
            .join()
            .map_err(|_| Failure::Other("sync output reader panicked".into()))?
            .map_err(|e| Failure::Other(e.to_string()))?,
        None => Vec::new(),
    };
    let (Some(sa), Some(sb)) = (results[0], results[1]) else {
        return Err(Failure::Other("the transfer did not finish".into()));
    };
    if sa.success() && sb.success() {
        return Ok(output);
    }
    let remote_out = super::transport::Output {
        ok: sa.success(),
        code: sa.code(),
        stdout: Vec::new(),
        stderr: ea,
    };
    let local_text = String::from_utf8_lossy(&eb).into_owned();
    let local_failure = || {
        Failure::Other(format!(
            "tar: {}",
            local_text
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("the local tar failed")
                .trim()
        ))
    };
    if sa.success() {
        return Err(local_failure());
    }
    let rf = super::transport::classify_output(t, &remote_out);
    let connection_lost = matches!(t, Transport::Ssh(_)) && remote_out.code == Some(255);
    if sb.success() || connection_lost || !matches!(rf, Failure::Other(_)) {
        Err(rf)
    } else {
        // The local tar failed too (a full disk, say) and the remote side only saw
        // its pipe close: the local message says why.
        Err(local_failure())
    }
}

/// Deletes `files` in the remote folder `root`.
pub fn delete_remote(
    t: &Transport,
    root: &str,
    files: &[String],
    cancel: &AtomicBool,
) -> Result<(), Failure> {
    let conflicts = delete_remote_checked(t, root, files, cancel, None)?;
    if conflicts.is_empty() {
        Ok(())
    } else {
        Err(Failure::Other(format!(
            "files changed during deletion: {}",
            conflicts.join(", ")
        )))
    }
}

fn delete_remote_checked(
    t: &Transport,
    root: &str,
    files: &[String],
    cancel: &AtomicBool,
    expected: Option<&Manifest>,
) -> Result<Vec<String>, Failure> {
    check_paths(files)?;
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let names = expected_list(files, expected);
    check_remote_paths(t, root, files, cancel)?;
    let script = format!(
        r#"{CHECK_SHELL_PATH}; {CHECK_VERSION}; while [ "$#" -ge 2 ]; do f=$1; expected=$2; shift 2; check_path "$f" || exit 1; if ! unchanged "$f" "$expected"; then printf 'X\000%s\000-\000' "$f"; continue; fi; rm -f -- "$f" || exit 1; rmdir -p -- "$(dirname -- "$f")" 2>/dev/null; done; true"#
    );
    let script = format!("xargs -0 -n 2 sh -c {} sh", sh_quote(&script));
    let out = t.run_cancellable(Some(root), &script, Some(&names), QUICK, cancel)?;
    if !out.ok {
        return Err(fail_text(t, &out));
    }
    Ok(transfer_result(&out.stdout, files)?.conflicts)
}

/// What one round of syncing did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub pulled: usize,
    pub pushed: usize,
    pub deleted: usize,
    pub conflicts: Vec<String>,
    /// Files over the size limit (not mirrored).
    pub too_large: Vec<String>,
    /// Remote names this computer cannot hold (not mirrored).
    pub unsupported: Vec<String>,
    /// Things the user should know that did not stop the round.
    pub warnings: Vec<String>,
    /// A file changed while the round ran: the next round should start at once.
    pub again: bool,
}

impl Report {
    pub fn changed(&self) -> bool {
        self.pulled + self.pushed + self.deleted > 0
    }
}

fn save_base(base: &Base, mirror: &Path) -> Result<(), Failure> {
    base.save(mirror).map_err(|e| {
        Failure::Other(format!(
            "could not save the sync state {}: {e}",
            mirror.join(BASE_FILE).display()
        ))
    })
}

/// Settles a conflict on `path` by copying one side over the other, then
/// records what both sides look like now.
pub fn resolve_conflict(
    t: &Transport,
    root: &str,
    mirror: &Path,
    base: &mut Base,
    path: &str,
    keep_local: bool,
) -> Result<(), Failure> {
    let files = vec![path.to_string()];
    if keep_local {
        push(t, root, mirror, &files, &NEVER)?;
    } else {
        pull(t, root, mirror, &files, &NEVER)?;
    }
    let (local, remote) = (local_manifest(mirror), remote_manifest(t, root, &NEVER)?);
    match (local.files.get(path), remote.files.get(path)) {
        (Some(l), Some(r)) => {
            base.files.insert(path.to_string(), (*l, *r));
        }
        _ => {
            base.files.remove(path);
        }
    }
    save_base(base, mirror)
}

/// One round: list both sides, plan, copy, list again, record.
pub fn sync_once(
    t: &Transport,
    root: &str,
    mirror: &Path,
    base: &mut Base,
) -> Result<Report, Failure> {
    sync_once_cancellable(t, root, mirror, base, &NEVER)
}

/// [`sync_once`] that stops (killing its child processes) when `cancel` is set.
pub fn sync_once_cancellable(
    t: &Transport,
    root: &str,
    mirror: &Path,
    base: &mut Base,
    cancel: &AtomicBool,
) -> Result<Report, Failure> {
    std::fs::create_dir_all(mirror)
        .map_err(|e| Failure::Other(format!("could not make {}: {e}", mirror.display())))?;
    let remote0 = remote_manifest(t, root, cancel)?;
    let local0 = local_manifest(mirror);
    let mut p = plan_listings(base, &local0, &remote0);
    // Metadata can identify candidates, but cannot establish initial agreement.
    for path in p.conflicts.clone() {
        if base.files.contains_key(&path) {
            continue;
        }
        let (Some(local_sig), Some(remote_sig)) =
            (local0.files.get(&path), remote0.files.get(&path))
        else {
            continue;
        };
        if local_sig.size != remote_sig.size {
            continue;
        }
        check_local_path(mirror, &path)?;
        let file = std::fs::File::open(mirror.join(&path))
            .map_err(|e| Failure::Other(format!("could not compare {path}: {e}")))?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(
            &mut std::io::Read::take(file, MAX_FILE_BYTES + 1),
            &mut bytes,
        )
        .map_err(|e| Failure::Other(format!("could not compare {path}: {e}")))?;
        let remote_path = sh_quote(&format!("./{path}"));
        let script = format!(
            "{CHECK_SHELL_PATH}; check_path {remote_path} && head -c {} -- {remote_path}",
            MAX_FILE_BYTES + 1
        );
        let out = t.run_cancellable(Some(root), &script, None, QUICK, cancel)?;
        if !out.ok {
            return Err(fail_text(t, &out));
        }
        if u64::try_from(bytes.len()).ok() == Some(local_sig.size) && bytes == out.stdout {
            p.conflicts.retain(|f| f != &path);
            p.agree.push(path);
        }
    }
    let mut local_versions = LocalVersions::new();
    let mut local_conflicts = BTreeSet::new();
    for path in p.pull.iter().chain(&p.delete_local) {
        let version = local_version(mirror, path)?;
        if version.as_ref().map(|v| &v.0) != local0.files.get(path) {
            local_conflicts.insert(path.clone());
        } else {
            local_versions.insert(path.clone(), version);
        }
    }
    p.pull.retain(|f| !local_conflicts.contains(f));
    p.delete_local.retain(|f| !local_conflicts.contains(f));
    p.conflicts.extend(local_conflicts);
    let mut report = Report {
        conflicts: p.conflicts.clone(),
        too_large: p.too_large.clone(),
        unsupported: p.unsupported.clone(),
        ..Report::default()
    };
    if !local0.complete {
        report
            .warnings
            .push("Some local folders could not be read; deletions were not applied.".into());
    }
    if !remote0.complete {
        // A file may only be missing because its folder could not be read this time.
        p.delete_local.clear();
        p.forget.clear();
        report
            .warnings
            .push("Some remote folders could not be read; deletions were not applied.".into());
    }
    if p.is_empty() && p.agree.is_empty() && p.forget.is_empty() {
        return Ok(report);
    }
    let before = (&local0.files, &remote0.files);
    let pulled = pull_checked(t, root, mirror, &p.pull, cancel, &local_versions)?;
    p.pull.retain(|f| pulled.copied.contains_key(f));
    report.conflicts.extend(pulled.conflicts);
    if !p.pull.is_empty() {
        // Recorded now: a later phase that fails must not lose what was copied.
        let part = Plan {
            pull: p.pull.clone(),
            ..Plan::default()
        };
        settle(base, &part, before, (&pulled.copied, &remote0.files));
        save_base(base, mirror)?;
    }
    if is_cancelled(cancel) {
        return Err(cancelled());
    }
    let pushed = push_checked(t, root, mirror, &p.push, cancel, Some(&remote0.files))?;
    p.push.retain(|f| pushed.copied.contains_key(f));
    report.conflicts.extend(pushed.conflicts);
    if !p.push.is_empty() {
        let part = Plan {
            push: p.push.clone(),
            ..Plan::default()
        };
        settle(base, &part, before, (&local0.files, &pushed.copied));
        save_base(base, mirror)?;
    }
    let remote_conflicts =
        delete_remote_checked(t, root, &p.delete_remote, cancel, Some(&remote0.files))?;
    p.delete_remote.retain(|f| !remote_conflicts.contains(f));
    report.conflicts.extend(remote_conflicts);
    let mut kept = 0;
    for f in p.delete_local.iter().filter(|f| is_safe_relative(f)) {
        check_local_path(mirror, f)?;
        if local_versions.get(f) != Some(&local_version(mirror, f)?) {
            report.conflicts.push(f.clone());
            kept += 1;
            continue;
        }
        // A file that could not be removed is still there: the rebuilt manifest sees it, so it is not forgotten.
        if let Err(e) = std::fs::remove_file(mirror.join(f))
            && e.kind() != std::io::ErrorKind::NotFound
        {
            report.warnings.push(format!("Could not delete {f}: {e}"));
            kept += 1;
        } else {
            // The folders it leaves empty go too; `remove_dir` refuses a folder with content.
            let mut dir = mirror.join(f);
            while dir.pop() && dir != mirror && dir.starts_with(mirror) {
                if std::fs::remove_dir(&dir).is_err() {
                    break;
                }
            }
        }
    }
    report.pulled = p.pull.len();
    report.pushed = p.push.len();
    report.deleted = p.delete_local.len() - kept + p.delete_remote.len();
    let (local1, remote1) = (local_manifest(mirror), remote_manifest(t, root, cancel)?);
    let remaining = Plan {
        agree: p.agree.clone(),
        forget: p.forget.clone(),
        delete_local: p.delete_local.clone(),
        delete_remote: p.delete_remote.clone(),
        ..Plan::default()
    };
    settle(base, &remaining, before, (&local1.files, &remote1.files));
    report.again = p
        .push
        .iter()
        .any(|f| local1.files.get(f) != local0.files.get(f))
        || p.pull
            .iter()
            .any(|f| remote1.files.get(f) != remote0.files.get(f));
    save_base(base, mirror)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig(size: u64, mtime: i64) -> Sig {
        Sig { size, mtime }
    }

    fn m(items: &[(&str, Sig)]) -> Manifest {
        items.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    // Ticket: remote14.
    fn names_with_newlines_and_tabs_are_listed_exactly() {
        let text = "5\t1.0\tline\nbreak\x007\t2.0\ta\tb.rs\x00@done\t0\n";
        let l = parse_remote(text, false).unwrap();
        assert!(l.complete);
        assert_eq!(l.files["line\nbreak"], sig(5, 1000));
        assert_eq!(l.files["a\tb.rs"], sig(7, 2000));
        assert_eq!(l.files.len(), 2);
    }

    #[test]
    fn the_remote_listing_is_read() {
        let text = "src/main.rs\t120\t1700000000.5000000000\n./Cargo.toml\t30\t1700000001.0\nbad line\nweird\tx\ty\n.rust-studio-sync.json\t1\t1.0\n@done\t0\n";
        let l = parse_remote(text, false).unwrap();
        let r = l.files;
        assert!(l.complete);
        assert_eq!(r.len(), 2);
        assert_eq!(r["src/main.rs"], sig(120, 1_700_000_000_500));
        assert_eq!(r["Cargo.toml"], sig(30, 1_700_000_001_000));
    }

    #[test]
    fn names_that_leave_the_folder_are_not_listed() {
        let m = parse_remote(
            "./ok.rs\t1\t1.0\n../../.bashrc\t1\t1.0\n/etc/passwd\t1\t1.0\nsrc/../../x\t1\t1.0\n@done\t0\n",
            false,
        )
        .unwrap();
        assert_eq!(m.files.keys().collect::<Vec<_>>(), ["ok.rs"]);
    }

    #[test]
    fn the_listing_script_prunes_build_output_and_big_files() {
        let s = remote_manifest_script("/srv/my proj");
        assert!(s.starts_with("cd '/srv/my proj'"));
        assert!(s.contains("-name .git") && s.contains("-prune"));
        assert!(s.contains("-path ./target") && s.contains("CACHEDIR.TAG"));
        assert!(!s.contains("-size"), "big files are listed, then skipped");
        assert!(s.contains("stat -f"), "a BSD fallback");
        assert!(s.contains("@done"));
    }

    #[test]
    fn new_files_move_to_the_other_side() {
        let p = plan(
            &Base::default(),
            &m(&[("a", sig(1, 1000))]),
            &m(&[("b", sig(2, 2000))]),
        );
        assert_eq!(p.push, ["a"]);
        assert_eq!(p.pull, ["b"]);
    }

    #[test]
    fn identical_metadata_without_a_base_needs_content_comparison() {
        let p = plan(
            &Base::default(),
            &m(&[("a", sig(1, 5000))]),
            &m(&[("a", sig(1, 5400))]),
        );
        assert_eq!(p.conflicts, ["a"]);
        assert!(p.agree.is_empty());
        assert!(p.is_empty());
    }

    #[test]
    fn edits_travel_and_conflicts_stay_put() {
        let mut base = Base::default();
        for f in ["l", "r", "both", "same"] {
            base.files.insert(f.into(), (sig(1, 1000), sig(1, 1000)));
        }
        let local = m(&[
            ("l", sig(2, 2000)),
            ("r", sig(1, 1000)),
            ("both", sig(2, 2000)),
            ("same", sig(1, 1000)),
        ]);
        let remote = m(&[
            ("l", sig(1, 1000)),
            ("r", sig(3, 3000)),
            ("both", sig(4, 4000)),
            ("same", sig(1, 1000)),
        ]);
        let p = plan(&base, &local, &remote);
        assert_eq!(p.push, ["l"]);
        assert_eq!(p.pull, ["r"]);
        assert_eq!(p.conflicts, ["both"]);
        assert!(!p.pull.contains(&"same".into()) && !p.push.contains(&"same".into()));
    }

    #[test]
    fn deletions_follow_the_untouched_side_but_an_edit_beats_a_delete() {
        let mut base = Base::default();
        for f in [
            "gone_local",
            "gone_remote",
            "edited_remote",
            "edited_local",
            "gone_both",
        ] {
            base.files.insert(f.into(), (sig(1, 1000), sig(1, 1000)));
        }
        let local = m(&[
            ("gone_remote", sig(1, 1000)),
            ("edited_local", sig(9, 9000)),
        ]);
        let remote = m(&[
            ("gone_local", sig(1, 1000)),
            ("edited_remote", sig(9, 9000)),
        ]);
        let p = plan(&base, &local, &remote);
        assert_eq!(p.delete_remote, ["gone_local"]);
        assert_eq!(p.delete_local, ["gone_remote"]);
        assert_eq!(p.pull, ["edited_remote"]);
        assert_eq!(p.push, ["edited_local"]);
        assert_eq!(p.forget, ["gone_both"]);
    }

    #[test]
    fn settling_records_what_both_sides_now_look_like() {
        let mut base = Base::default();
        base.files.insert("old".into(), (sig(1, 1), sig(1, 1)));
        let p = Plan {
            pull: vec!["a".into()],
            delete_local: vec!["old".into()],
            ..Plan::default()
        };
        let (l, r) = (m(&[("a", sig(5, 50))]), m(&[("a", sig(5, 40))]));
        settle(&mut base, &p, (&l, &r), (&l, &r));
        assert_eq!(base.files["a"], (sig(5, 50), sig(5, 40)));
        assert!(!base.files.contains_key("old"));
        // After settling, nothing is left to do.
        assert!(plan(&base, &m(&[("a", sig(5, 50))]), &m(&[("a", sig(5, 40))])).is_empty());
    }

    #[test]
    fn the_base_round_trips_through_json() {
        let mut b = Base::default();
        b.files
            .insert("src/a.rs".into(), (sig(10, 123), sig(11, 456)));
        assert_eq!(Base::from_json(&b.to_json()), b);
        assert_eq!(Base::from_json("garbage"), Base::default());
        assert!(Base::parse("garbage").is_none());
    }

    #[test]
    fn unsafe_paths_and_negative_sizes_are_not_loaded_from_the_base() {
        let text = json!({"v": 1, "files": {
            "../outside": [1, 1, 1, 1],
            "/absolute": [1, 1, 1, 1],
            "": [1, 1, 1, 1],
            (BASE_FILE): [1, 1, 1, 1],
            "negative": [-1, 1, 1, 1],
            "src/ok.rs": [1, 1, 1, 1]
        }});
        let base = Base::from_json(&text.to_string());
        assert_eq!(base.files.keys().collect::<Vec<_>>(), ["src/ok.rs"]);
    }

    #[test]
    fn transfers_and_remote_deletes_reject_paths_outside_the_root() {
        for path in ["../outside", "/absolute", "", "bad\0name", BASE_FILE] {
            let files = vec![path.to_string()];
            let mirror = Path::new("unused");
            assert!(pull(&Transport::Local, "unused", mirror, &files, &NEVER).is_err());
            assert!(push(&Transport::Local, "unused", mirror, &files, &NEVER).is_err());
            assert!(delete_remote(&Transport::Local, "unused", &files, &NEVER).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn transfers_preserve_literal_file_names() {
        let dir = std::env::temp_dir().join(format!("forge-sync-literal-{}", std::process::id()));
        let remote = dir.join("remote");
        let mirror = dir.join("mirror");
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::create_dir_all(&mirror).unwrap();
        let files: Vec<String> = ["--help", " leading space ", "back\\slash", "line\nbreak"]
            .into_iter()
            .map(str::to_string)
            .collect();
        for name in &files {
            std::fs::write(remote.join(name), "remote content").unwrap();
        }
        let root = remote.to_str().unwrap();
        pull(&Transport::Local, root, &mirror, &files, &NEVER).unwrap();
        for name in &files {
            assert_eq!(
                std::fs::read_to_string(mirror.join(name)).unwrap(),
                "remote content"
            );
            std::fs::write(mirror.join(name), "local content").unwrap();
        }
        push(&Transport::Local, root, &mirror, &files, &NEVER).unwrap();
        for name in &files {
            assert_eq!(
                std::fs::read_to_string(remote.join(name)).unwrap(),
                "local content"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_local_listing_skips_build_output() {
        let dir = std::env::temp_dir().join(format!("rs-sync-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("target/debug")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.join("target/debug/x"), "bin").unwrap();
        std::fs::write(dir.join(BASE_FILE), "{}").unwrap();
        let l = local_manifest(&dir);
        assert_eq!(l.files.keys().collect::<Vec<_>>(), ["src/main.rs"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The whole mirror against a real `find` and `tar` (the `Local`
    /// transport runs the remote scripts through `sh` here).
    #[cfg(unix)]
    #[test]
    fn a_mirror_follows_the_remote_folder_both_ways() {
        let base_dir = std::env::temp_dir().join(format!("rs-sync-it-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base_dir);
        let (remote, mirror) = (base_dir.join("remote proj"), base_dir.join("mirror"));
        std::fs::create_dir_all(remote.join("src")).unwrap();
        std::fs::create_dir_all(remote.join("target")).unwrap();
        std::fs::write(remote.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(remote.join("Cargo.toml"), "[package]\n").unwrap();
        std::fs::write(remote.join("target/junk"), "x").unwrap();
        let root = remote.to_string_lossy().into_owned();
        let t = Transport::Local;
        let mut base = Base::default();

        // First sync: everything but build output comes over.
        let r = sync_once(&t, &root, &mirror, &mut base).unwrap();
        assert_eq!((r.pulled, r.pushed), (2, 0), "{r:?}");
        assert_eq!(
            std::fs::read_to_string(mirror.join("src/main.rs")).unwrap(),
            "fn main() {}\n"
        );
        assert!(!mirror.join("target").exists());
        // Nothing changed: nothing happens.
        assert!(!sync_once(&t, &root, &mirror, &mut base).unwrap().changed());

        // A local save travels to the remote side.
        std::fs::write(
            mirror.join("src/main.rs"),
            "fn main() { println!(\"hi\"); }\n",
        )
        .unwrap();
        std::fs::write(mirror.join("src/new.rs"), "// new\n").unwrap();
        let r = sync_once(&t, &root, &mirror, &mut base).unwrap();
        assert_eq!(r.pushed, 2, "{r:?}");
        assert_eq!(
            std::fs::read_to_string(remote.join("src/main.rs")).unwrap(),
            "fn main() { println!(\"hi\"); }\n"
        );
        assert!(remote.join("src/new.rs").is_file());
        assert!(!sync_once(&t, &root, &mirror, &mut base).unwrap().changed());

        // A remote edit comes back (and a conflict is reported, not resolved).
        std::fs::write(remote.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        let r = sync_once(&t, &root, &mirror, &mut base).unwrap();
        assert_eq!(r.pulled, 1, "{r:?}");
        assert!(
            std::fs::read_to_string(mirror.join("Cargo.toml"))
                .unwrap()
                .contains("name")
        );
        std::fs::write(remote.join("src/new.rs"), "// remote edit\n").unwrap();
        std::fs::write(mirror.join("src/new.rs"), "// local edit!\n").unwrap();
        let r = sync_once(&t, &root, &mirror, &mut base).unwrap();
        assert_eq!(r.conflicts, ["src/new.rs"]);
        assert_eq!(
            std::fs::read_to_string(mirror.join("src/new.rs")).unwrap(),
            "// local edit!\n"
        );
        assert_eq!(
            std::fs::read_to_string(remote.join("src/new.rs")).unwrap(),
            "// remote edit\n"
        );

        // A deleted file is deleted on the other side.
        std::fs::remove_file(mirror.join("Cargo.toml")).unwrap();
        let r = sync_once(&t, &root, &mirror, &mut base).unwrap();
        assert_eq!(r.deleted, 1, "{r:?}");
        assert!(!remote.join("Cargo.toml").exists());

        // The base survives a restart: a new Base loaded from the mirror finds nothing to do.
        let mut again = Base::load(&mirror).unwrap();
        assert!(!sync_once(&t, &root, &mirror, &mut again).unwrap().changed());
        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn a_missing_remote_folder_is_a_clear_error() {
        let r = remote_manifest(&Transport::Local, "/definitely/not/here", &NEVER);
        assert!(
            matches!(r, Err(Failure::Other(ref m)) if m.contains("remote folder not found")),
            "{r:?}"
        );
    }

    // ---- the review fixes -------------------------------------------------------------

    #[test]
    fn differing_files_without_a_base_are_conflicts() {
        // REMOTE-01: two clocks are never compared.
        let p = plan(
            &Base::default(),
            &m(&[("a", sig(10, 9000))]),
            &m(&[("a", sig(20, 1000))]),
        );
        assert_eq!(p.conflicts, ["a"]);
        assert!(p.pull.is_empty() && p.push.is_empty());
    }

    #[test]
    fn a_file_that_grew_past_the_limit_is_not_deleted_on_the_other_side() {
        // REMOTE-03
        let mut base = Base::default();
        base.files
            .insert("big".into(), (sig(4, 1000), sig(4, 1000)));
        let mut local = Listing {
            complete: true,
            ..Listing::default()
        };
        local.skipped.insert("big".into());
        let remote = Listing {
            files: m(&[("big", sig(4, 1000))]),
            complete: true,
            ..Listing::default()
        };
        let p = plan_listings(&base, &local, &remote);
        assert!(p.delete_remote.is_empty() && p.delete_local.is_empty());
        assert!(p.push.is_empty() && p.pull.is_empty());
        assert_eq!(p.too_large, ["big"]);
    }

    #[test]
    fn the_size_limit_is_the_same_on_both_sides() {
        // REMOTE-03: exactly the limit is listed, one more byte is skipped.
        let text = format!(
            "a\t{MAX_FILE_BYTES}\t1.0\nb\t{}\t1.0\n@done\t0\n",
            MAX_FILE_BYTES + 1
        );
        let l = parse_remote(&text, false).unwrap();
        assert!(l.files.contains_key("a"));
        assert!(l.skipped.contains("b") && !l.files.contains_key("b"));
        let dir = std::env::temp_dir().join(format!("rs-sync-limit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = std::fs::File::create(dir.join("a")).unwrap();
        f.set_len(MAX_FILE_BYTES).unwrap();
        let f = std::fs::File::create(dir.join("b")).unwrap();
        f.set_len(MAX_FILE_BYTES + 1).unwrap();
        let l = local_manifest(&dir);
        assert!(l.files.contains_key("a"));
        assert!(l.skipped.contains("b"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_listing_without_its_end_marker_is_an_error() {
        // REMOTE-02
        assert!(parse_remote("a\t1\t1.0\n", false).is_err());
        let l = parse_remote("a\t1\t1.0\n@done\t1\n", false).unwrap();
        assert!(!l.complete && l.files.len() == 1);
    }

    #[test]
    fn a_save_during_the_round_is_sent_by_the_next_one() {
        // REMOTE-04
        let mut base = Base::default();
        let p = Plan {
            push: vec!["a".into()],
            ..Plan::default()
        };
        let (local0, remote0) = (m(&[("a", sig(1, 1000))]), m(&[("a", sig(0, 500))]));
        let (local1, remote1) = (m(&[("a", sig(2, 2000))]), m(&[("a", sig(1, 1500))]));
        settle(&mut base, &p, (&local0, &remote0), (&local1, &remote1));
        assert_eq!(base.files["a"], (sig(1, 1000), sig(1, 1500)));
        assert_eq!(plan(&base, &local1, &remote1).push, ["a"]);
    }

    #[test]
    fn a_truncated_base_file_is_reported_not_treated_as_empty() {
        // REMOTE-05
        let dir = std::env::temp_dir().join(format!("rs-sync-base-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            Base::load(&dir).unwrap(),
            Base::default(),
            "missing is empty"
        );
        std::fs::write(dir.join(BASE_FILE), "{\"v\": 1, \"fil").unwrap();
        assert!(Base::load(&dir).is_err());
        std::fs::write(dir.join(BASE_FILE), "{\"files\": {}}").unwrap();
        assert!(Base::load(&dir).is_err(), "no version");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_base_is_replaced_atomically() {
        // REMOTE-05
        let dir = std::env::temp_dir().join(format!("rs-sync-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut b = Base::default();
        b.files.insert("x".into(), (sig(1, 2), sig(3, 4)));
        b.save(&dir).unwrap();
        b.files.insert("y".into(), (sig(5, 6), sig(7, 8)));
        b.save(&dir).unwrap();
        assert!(!dir.join(BASE_TMP_FILE).exists());
        assert_eq!(Base::load(&dir).unwrap(), b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn leftover_sync_files_are_not_listed() {
        // REMOTE-05
        let l = parse_remote(
            ".rust-studio-sync.json.tmp\t1\t1.0\n.rust-studio-sync.list\t1\t1.0\nok\t1\t1.0\n@done\t0\n",
            false,
        )
        .unwrap();
        assert_eq!(l.files.keys().collect::<Vec<_>>(), ["ok"]);
        let dir = std::env::temp_dir().join(format!("rs-sync-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in [BASE_TMP_FILE, LIST_FILE, "ok"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        assert_eq!(
            local_manifest(&dir).files.keys().collect::<Vec<_>>(),
            ["ok"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_windows_cannot_hold_are_skipped_on_windows() {
        // REMOTE-06
        let text = "aux.c\t1\t1.0\na?.txt\t1\t1.0\ndir./x\t1\t1.0\nok.rs\t1\t1.0\n@done\t0\n";
        let l = parse_remote(text, true).unwrap();
        assert_eq!(l.files.keys().collect::<Vec<_>>(), ["ok.rs"]);
        assert_eq!(l.unsupported.len(), 3);
        let l = parse_remote(text, false).unwrap();
        assert_eq!(l.files.len(), 4, "nothing is skipped on a Unix host");
    }

    #[test]
    fn names_differing_only_in_case_are_skipped_on_windows() {
        // REMOTE-06
        let text = "Makefile\t1\t1.0\nmakefile\t1\t1.0\nREADME.md\t1\t1.0\n@done\t0\n";
        let l = parse_remote(text, true).unwrap();
        assert_eq!(l.files.keys().collect::<Vec<_>>(), ["README.md"]);
        assert!(l.unsupported.contains("Makefile") && l.unsupported.contains("makefile"));
        assert_eq!(parse_remote(text, false).unwrap().files.len(), 3);
    }

    #[cfg(unix)]
    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rs-sync-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(unix)]
    #[test]
    fn a_truncated_local_copy_is_not_pushed_over_the_remote_file() {
        // REMOTE-01
        let dir = temp("trunc");
        let (remote, mirror) = (dir.join("remote"), dir.join("mirror"));
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::create_dir_all(&mirror).unwrap();
        std::fs::write(remote.join("big.txt"), "the complete content of the file\n").unwrap();
        std::fs::write(mirror.join("big.txt"), "the compl").unwrap();
        let root = remote.to_str().unwrap();
        let r = sync_once(&Transport::Local, root, &mirror, &mut Base::default()).unwrap();
        assert_eq!(r.conflicts, ["big.txt"]);
        assert_eq!(
            std::fs::read_to_string(remote.join("big.txt")).unwrap(),
            "the complete content of the file\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_pull_leaves_no_partial_files() {
        // REMOTE-01
        let dir = temp("failpull");
        let (remote, mirror) = (dir.join("remote"), dir.join("mirror"));
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::create_dir_all(&mirror).unwrap();
        std::fs::write(remote.join("here.txt"), "x").unwrap();
        let files = vec!["here.txt".to_string(), "missing.txt".to_string()];
        let r = pull(
            &Transport::Local,
            remote.to_str().unwrap(),
            &mirror,
            &files,
            &NEVER,
        );
        assert!(r.is_err());
        assert!(!mirror.join("here.txt").exists());
        assert!(!mirror.join(".rust-studio-sync/incoming").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_folder_does_not_fail_the_listing() {
        // REMOTE-02
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("unreadable");
        std::fs::create_dir_all(dir.join("secret")).unwrap();
        std::fs::write(dir.join("ok.txt"), "x").unwrap();
        std::fs::set_permissions(dir.join("secret"), std::fs::Permissions::from_mode(0o000))
            .unwrap();
        let readable = std::fs::read_dir(dir.join("secret")).is_ok();
        let r = remote_manifest(&Transport::Local, dir.to_str().unwrap(), &NEVER);
        std::fs::set_permissions(dir.join("secret"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        if !readable {
            let l = r.expect("the listing works");
            assert!(!l.complete);
            assert!(l.files.contains_key("ok.txt"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_push_keeps_the_mode_of_an_existing_remote_file() {
        // REMOTE-07
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("pushmode");
        let (remote, mirror) = (dir.join("remote"), dir.join("mirror"));
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::create_dir_all(mirror.join("sub dir")).unwrap();
        std::fs::write(remote.join("run.sh"), "old\n").unwrap();
        std::fs::set_permissions(
            remote.join("run.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::fs::write(mirror.join("run.sh"), "new\n").unwrap();
        std::fs::set_permissions(
            mirror.join("run.sh"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        std::fs::write(mirror.join("sub dir/new.txt"), "fresh\n").unwrap();
        let files = vec!["run.sh".to_string(), "sub dir/new.txt".to_string()];
        push(
            &Transport::Local,
            remote.to_str().unwrap(),
            &mirror,
            &files,
            &NEVER,
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(remote.join("run.sh")).unwrap(),
            "new\n"
        );
        let mode = std::fs::metadata(remote.join("run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
        // REMOTE-07: and a pushed new file arrives, in a new folder.
        assert_eq!(
            std::fs::read_to_string(remote.join("sub dir/new.txt")).unwrap(),
            "fresh\n"
        );
        assert!(
            !remote.join(".rust-studio-sync/incoming").exists(),
            "the staging folder is removed"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_source_folder_named_target_is_mirrored() {
        // REMOTE-16
        let dir = temp("targetdir");
        let (remote, mirror) = (dir.join("remote"), dir.join("mirror"));
        std::fs::create_dir_all(remote.join("src/target")).unwrap();
        std::fs::create_dir_all(remote.join("target")).unwrap();
        std::fs::create_dir_all(remote.join("sub/target")).unwrap();
        std::fs::write(remote.join("src/target/mod.rs"), "// m\n").unwrap();
        std::fs::write(remote.join("target/junk"), "x").unwrap();
        std::fs::write(
            remote.join("sub/target/CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55",
        )
        .unwrap();
        std::fs::write(remote.join("sub/target/junk"), "x").unwrap();
        std::fs::write(remote.join("sub/lib.rs"), "// l\n").unwrap();
        let root = remote.to_str().unwrap();
        let l = remote_manifest(&Transport::Local, root, &NEVER).unwrap();
        let mut names: Vec<_> = l.files.keys().cloned().collect();
        names.sort();
        assert_eq!(names, ["src/target/mod.rs", "sub/lib.rs"]);
        // The local walk agrees.
        std::fs::create_dir_all(&mirror).unwrap();
        pull(
            &Transport::Local,
            root,
            &mirror,
            &["src/target/mod.rs".to_string()],
            &NEVER,
        )
        .unwrap();
        std::fs::create_dir_all(mirror.join("target")).unwrap();
        std::fs::write(mirror.join("target/junk"), "x").unwrap();
        let local = local_manifest(&mirror);
        assert_eq!(
            local.files.keys().collect::<Vec<_>>(),
            ["src/target/mod.rs"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_remote_command_is_stopped_quickly() {
        // REMOTE-15: the cancel flag set from another thread ends a running round.
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            c.store(true, Ordering::Release);
        });
        let started = std::time::Instant::now();
        // `sleep` ends only when killed; the listing is replaced by a long command.
        let r = Transport::Local.run_cancellable(
            None,
            "sleep 30",
            None,
            Duration::from_secs(60),
            &cancel,
        );
        assert!(
            matches!(r, Err(Failure::Other(ref m)) if m == "canceled"),
            "{r:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}

#[cfg(all(test, unix))]
mod delete_tests {
    use super::*;

    #[test]
    // Ticket: remote18.
    fn deleting_many_long_names_in_one_round_works() {
        let dir = std::env::temp_dir().join(format!("rs-del-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let names: Vec<String> = (0..300)
            .map(|i| format!("{}{i}", "n".repeat(150)))
            .collect();
        for n in &names {
            std::fs::write(dir.join(n), "x").unwrap();
        }
        std::fs::write(dir.join("-dash"), "x").unwrap();
        let mut all = names.clone();
        all.push("-dash".into());
        delete_remote(
            &Transport::Local,
            &dir.to_string_lossy(),
            &all,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(all(test, unix))]
#[path = "sync_transfer_guards.rs"]
mod transfer_guard_tests;
