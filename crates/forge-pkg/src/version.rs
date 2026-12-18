//! Version ordering and requirement evaluation per ecosystem: semver for
//! crates and npm (Cargo's and npm's range syntaxes), PEP 440 for PyPI, Go
//! module versions (pseudo-versions, `+incompatible`), and the looser schemes
//! of vcpkg and Conan.

use std::cmp::Ordering;
use std::sync::LazyLock;

use regex::Regex;

use super::Eco;

/// How big a step an update is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bump {
    Patch,
    Minor,
    /// Breaking by the ecosystem's convention (a new major, or a new minor of 0.x).
    Major,
}

// ---- semver ------------------------------------------------------------------------

/// A semver version from text that may be short (`1.2`), prefixed (`v1.2.3`)
/// or carry build metadata (`+incompatible`, dropped).
pub fn lenient_semver(s: &str) -> Option<semver::Version> {
    let s = s.trim().trim_start_matches(['v', 'V', '=']).trim();
    let core_pre = s.split_once('+').map_or(s, |(a, _)| a);
    let (core, pre) = match core_pre.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (core_pre, None),
    };
    let mut parts: Vec<&str> = core.split('.').collect();
    if parts.len() > 3
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    while parts.len() < 3 {
        parts.push("0");
    }
    let mut t = parts.join(".");
    if let Some(p) = pre {
        t.push('-');
        t.push_str(p);
    }
    semver::Version::parse(&t).ok()
}

// ---- PEP 440 -----------------------------------------------------------------------

#[derive(Clone, Debug, Eq)]
pub struct Pep {
    epoch: u64,
    release: Vec<u64>,
    /// (rank a=0 b=1 rc=2, number)
    pre: Option<(u8, u64)>,
    post: Option<u64>,
    dev: Option<u64>,
    local: Option<Vec<LocalSegment>>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum LocalSegment {
    Text(String),
    // Normalized digit count orders arbitrarily large integers before comparing their digits.
    Number(usize, String),
}

static PEP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^v?(?:(?P<epoch>\d+)!)?(?P<release>\d+(?:\.\d+)*)(?:[-_.]?(?P<pre>alpha|beta|preview|pre|rc|a|b|c)[-_.]?(?P<pre_num>\d+)?)?(?P<post>(?:-(?P<post_short>\d+))|(?:[-_.]?(?:post|rev|r)[-_.]?(?P<post_num>\d+)?))?(?P<dev>[-_.]?dev[-_.]?(?P<dev_num>\d+)?)?(?:\+(?P<local>[a-z0-9]+(?:[-_.][a-z0-9]+)*))?$").unwrap()
});

impl Pep {
    pub fn parse(s: &str) -> Option<Pep> {
        let lower = s.trim().to_ascii_lowercase();
        let c = PEP.captures(&lower)?;
        let num = |name: &str| c.name(name).and_then(|m| m.as_str().parse::<u64>().ok());
        let pre = c.name("pre").map(|m| {
            let rank = match m.as_str() {
                "a" | "alpha" => 0,
                "b" | "beta" => 1,
                _ => 2,
            };
            (rank, num("pre_num").unwrap_or(0))
        });
        let post = c
            .name("post")
            .map(|_| num("post_short").or(num("post_num")).unwrap_or(0));
        let dev = c.name("dev").map(|_| num("dev_num").unwrap_or(0));
        Some(Pep {
            epoch: num("epoch").unwrap_or(0),
            release: c["release"]
                .split('.')
                .map(|p| p.parse().unwrap_or(0))
                .collect(),
            pre,
            post,
            dev,
            local: c.name("local").map(|m| {
                m.as_str()
                    .split(['.', '-', '_'])
                    .map(|part| {
                        if part.bytes().all(|b| b.is_ascii_digit()) {
                            let digits = part.trim_start_matches('0');
                            LocalSegment::Number(digits.len(), digits.to_string())
                        } else {
                            LocalSegment::Text(part.to_string())
                        }
                    })
                    .collect()
            }),
        })
    }

    pub fn is_prerelease(&self) -> bool {
        self.pre.is_some() || self.dev.is_some()
    }

    fn release_trimmed(&self) -> &[u64] {
        let mut r = &self.release[..];
        while r.len() > 1 && r[r.len() - 1] == 0 {
            r = &r[..r.len() - 1];
        }
        r
    }

    fn release_starts_with(&self, prefix: &[u64]) -> bool {
        prefix
            .iter()
            .enumerate()
            .all(|(i, part)| self.release.get(i).copied().unwrap_or(0) == *part)
    }

    fn key(&self) -> PepKey {
        let pre = match (self.pre, self.post, self.dev) {
            (None, None, Some(_)) => (-1, 0, 0),
            (None, _, _) => (1, 0, 0),
            (Some((r, n)), _, _) => (0, r, n),
        };
        let dev = self.dev.map_or((1, 0), |d| (0, d));
        (
            self.epoch,
            self.release_trimmed().to_vec(),
            pre,
            self.post,
            dev,
            self.local.clone(),
        )
    }
}

/// What PEP 440 orders versions by: epoch, release, pre-release, post-release, dev release, local label.
type PepKey = (
    u64,
    Vec<u64>,
    (i8, u8, u64),
    Option<u64>,
    (i8, u64),
    Option<Vec<LocalSegment>>,
);

impl PartialEq for Pep {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl PartialOrd for Pep {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Pep {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(&other.key())
    }
}

/// One PEP 440 specifier clause (`>=1.2`, `==1.*`, `~=2.28`) against `v`.
fn pep_clause(op: &str, ver: &str, v: &Pep) -> Option<bool> {
    if let Some(prefix) = ver.strip_suffix(".*") {
        let p = Pep::parse(prefix)?;
        let starts = v.epoch == p.epoch && v.release_starts_with(&p.release);
        return match op {
            "==" => Some(starts),
            "!=" => Some(!starts),
            _ => None,
        };
    }
    let s = Pep::parse(ver)?;
    // Without a local part in the specifier, the candidate's local part is ignored.
    let strip = |x: &Pep| Pep {
        local: None,
        ..x.clone()
    };
    let vc = if s.local.is_none() {
        strip(v)
    } else {
        v.clone()
    };
    Some(match op {
        "==" | "===" => vc.cmp(&s) == Ordering::Equal,
        "!=" => vc.cmp(&s) != Ordering::Equal,
        ">=" => vc >= s,
        "<=" => vc <= s,
        ">" => vc > s,
        "<" => vc < s,
        "~=" => {
            if s.release.len() < 2 {
                return None;
            }
            let n = s.release.len() - 1;
            vc >= s && v.epoch == s.epoch && v.release_starts_with(&s.release[..n])
        }
        _ => return None,
    })
}

/// Whether `v` satisfies the PEP 440 specifier set `req` (`>=1,<2`); `None` when it cannot be read.
pub fn pep_satisfies(req: &str, v: &str) -> Option<bool> {
    let v = Pep::parse(v)?;
    let req = req.trim().trim_start_matches('(').trim_end_matches(')');
    if req.is_empty() {
        return Some(true);
    }
    static CLAUSE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(===|==|!=|~=|>=|<=|>|<)\s*(\S+)$").unwrap());
    for part in req.split(',') {
        let c = CLAUSE.captures(part.trim())?;
        if !pep_clause(&c[1], &c[2], &v)? {
            return Some(false);
        }
    }
    Some(true)
}

// ---- npm and Cargo ranges ------------------------------------------------------------

/// An npm range turned into Cargo's (`semver`) syntax, one `||` alternative at a time.
fn npm_alternatives(req: &str) -> Option<Vec<semver::VersionReq>> {
    let mut out = Vec::new();
    for alt in req.split("||") {
        let alt = alt.trim();
        if alt.is_empty() || alt == "*" || alt == "x" || alt == "latest" {
            out.push(semver::VersionReq::STAR);
            continue;
        }
        // Hyphen range: `1.2.3 - 2.3.4`.
        let alt = match alt.split_once(" - ") {
            Some((a, b)) => format!(">={}, <={}", a.trim(), b.trim()),
            None => {
                // Comparators separated by spaces, with an operator possibly apart from its version.
                static GLUE: LazyLock<Regex> =
                    LazyLock::new(|| Regex::new(r"([<>=~^]+)\s+").unwrap());
                let glued = GLUE.replace_all(alt, "$1");
                glued.split_whitespace().collect::<Vec<_>>().join(", ")
            }
        };
        let alt = alt.replace(".x", ".*").replace(".X", ".*");
        // A bare version is exact (`1.2.3`) or an x-range (`1.2` = `1.2.x`), not Cargo's caret.
        static BARE_FULL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^v?\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$").unwrap());
        static BARE_MINOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^v?\d+\.\d+$").unwrap());
        let alt = alt
            .split(", ")
            .map(|t| {
                if BARE_FULL.is_match(t) {
                    format!("={}", t.trim_start_matches('v'))
                } else if BARE_MINOR.is_match(t) {
                    format!("~{}", t.trim_start_matches('v'))
                } else {
                    t.trim_start_matches('v').to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        out.push(semver::VersionReq::parse(&alt).ok()?);
    }
    Some(out)
}

fn is_npm_non_registry(req: &str) -> bool {
    let r = req.trim();
    r.contains(':') || r.contains('/') || r.starts_with('.') || r.starts_with('~') && r.len() == 1
}

// ---- looser schemes ------------------------------------------------------------------

/// One segment of [`dotted_key`]: a word sorts before the end of the version, which sorts before
/// any number (`1.0-beta` < `1.0` < `1.0.1`).
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Seg {
    Word(String),
    End,
    Num(u64),
}

/// PKG-08: a key whose derived order is total, so sorting by it can never panic.
fn dotted_key(v: &str) -> Vec<Seg> {
    let mut parts: Vec<Seg> = v
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['.', '-', '_', '+'])
        .map(|p| match p.parse::<u64>() {
            Ok(n) => Seg::Num(n),
            Err(_) => Seg::Word(p.to_ascii_lowercase()),
        })
        .collect();
    // Zeros that only precede a word or the end do not count (`1.0.0` == `1`).
    let mut keep = vec![true; parts.len()];
    let mut i = parts.len();
    let mut trailing = true;
    while i > 0 {
        i -= 1;
        match parts[i] {
            Seg::Num(0) if trailing => keep[i] = false,
            Seg::Num(_) => trailing = false,
            _ => trailing = true,
        }
    }
    let mut it = keep.into_iter();
    parts.retain(|_| it.next().unwrap_or(true));
    parts.push(Seg::End);
    parts
}

/// A plain ordering for versions that follow no scheme: numbers compare as
/// numbers, words as words, a word after the numbers (`1.0-beta`) sorts before the release.
pub fn dotted_cmp(a: &str, b: &str) -> Ordering {
    dotted_key(a).cmp(&dotted_key(b))
}

static DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2}(\.\d+)*$").unwrap());

// ---- the API per ecosystem ---------------------------------------------------------

/// Compares two versions of `eco`. A total order: the versions a scheme can read sort above the
/// ones it cannot (those fall back to [`dotted_cmp`]), so schemes are never mixed in one comparison.
pub fn compare(eco: Eco, a: &str, b: &str) -> Ordering {
    fn pair<T: Ord>(x: Option<T>, y: Option<T>, a: &str, b: &str) -> Ordering {
        match (x, y) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => Ordering::Greater,
            (None, Some(_)) => Ordering::Less,
            (None, None) => dotted_cmp(a, b),
        }
    }
    match eco {
        Eco::PyPI => pair(Pep::parse(a), Pep::parse(b), a, b),
        Eco::Crates | Eco::Npm | Eco::Go => pair(lenient_semver(a), lenient_semver(b), a, b),
        Eco::Vcpkg | Eco::Conan => {
            // Classes: unreadable < semver < date (a dated version is the newer style); one rule inside a class.
            let class = |v: &str| {
                if DATE.is_match(v) {
                    2
                } else if lenient_semver(v).is_some() {
                    1
                } else {
                    0
                }
            };
            match class(a).cmp(&class(b)) {
                Ordering::Equal => match class(a) {
                    2 => a.cmp(b),
                    1 => pair(lenient_semver(a), lenient_semver(b), a, b),
                    _ => dotted_cmp(a, b),
                },
                other => other,
            }
        }
    }
}

pub fn is_prerelease(eco: Eco, v: &str) -> bool {
    match eco {
        Eco::PyPI => Pep::parse(v).is_some_and(|p| p.is_prerelease()),
        _ => {
            lenient_semver(v).is_some_and(|s| !s.pre.is_empty())
                || (lenient_semver(v).is_none()
                    && v.chars().any(|c| c.is_ascii_alphabetic())
                    && !DATE.is_match(v)
                    && v.contains('-'))
        }
    }
}

/// The declared version number inside a requirement (`^1.2` -> `1.2`).
pub fn req_base(eco: Eco, req: &str) -> Option<String> {
    let r = req.trim();
    if r.is_empty() || r == "*" {
        return None;
    }
    if eco == Eco::Go {
        return Some(r.to_string());
    }
    // The lowest bound: the first version number in the text.
    static NUM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d+(?:\.\d+)*(?:[-.]?(?:[A-Za-z]+[.\d]*))?").unwrap());
    if eco == Eco::PyPI {
        static PYNUM: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?:===|==|~=|>=|>)\s*([0-9][0-9A-Za-z.!+_-]*?)(?:\.\*)?\s*(?:,|$)")
                .unwrap()
        });
        return PYNUM.captures(r).map(|c| c[1].to_string());
    }
    if r.starts_with(['<', '!']) && !r.contains(">=") {
        return None;
    }
    NUM.find(r).map(|m| m.as_str().to_string())
}

/// Whether `v` satisfies requirement `req`; `None` when `req` is not a version
/// requirement this understands (a git URL, a tag, a path).
pub fn satisfies(eco: Eco, req: &str, v: &str) -> Option<bool> {
    let req = req.trim();
    match eco {
        Eco::Crates => {
            let r = semver::VersionReq::parse(req).ok()?;
            Some(r.matches(&lenient_semver(v)?))
        }
        Eco::Npm => {
            if is_npm_non_registry(req) {
                return None;
            }
            let ver = lenient_semver(v)?;
            let alts = npm_alternatives(req)?;
            Some(
                alts.iter()
                    .any(|r| r.matches(&ver) || (r == &semver::VersionReq::STAR)),
            )
        }
        Eco::PyPI => pep_satisfies(req, v),
        // Go's requirement is a minimum: newer is always allowed, so the latest is allowed when it is not above the one required.
        Eco::Go => Some(compare(eco, req, v) != Ordering::Less),
        // An exact version (vcpkg `version>=` is a minimum; a Conan reference is exact).
        Eco::Vcpkg | Eco::Conan => simple_req(eco, req, v),
    }
}

/// `>=1.2 <2`, `[~1.2]`, `1.2.3` (exact), for vcpkg and Conan.
fn simple_req(eco: Eco, req: &str, v: &str) -> Option<bool> {
    let req = req
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim();
    if req.is_empty() || req == "*" {
        return Some(true);
    }
    static CLAUSE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(>=|<=|==|=|>|<|~|\^)?\s*(\S+)$").unwrap());
    static GAP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(>=|<=|==|=|>|<|~|\^)\s+").unwrap());
    let glued = GAP.replace_all(req, "$1");
    for part in glued.split([',', ' ', '&']).filter(|s| !s.is_empty()) {
        let c = CLAUSE.captures(part)?;
        let want = &c[2];
        let ord = compare(eco, v, want);
        let ok = match c.get(1).map_or("=", |m| m.as_str()) {
            "=" | "==" => ord == Ordering::Equal,
            ">=" => ord != Ordering::Less,
            "<=" => ord != Ordering::Greater,
            ">" => ord == Ordering::Greater,
            "<" => ord == Ordering::Less,
            "~" => {
                let n = want.split('.').count().min(2);
                ord != Ordering::Less && v.split('.').take(n).eq(want.split('.').take(n))
            }
            "^" => {
                let first = want.split('.').next().unwrap_or("");
                ord != Ordering::Less && v.split('.').next() == Some(first)
            }
            _ => return None,
        };
        if !ok {
            return Some(false);
        }
    }
    Some(true)
}

/// How big the step from `from` to `to` is.
pub fn bump(eco: Eco, from: &str, to: &str) -> Bump {
    let parts = |v: &str| -> Vec<u64> {
        let core = v
            .trim()
            .trim_start_matches(['v', 'V', '=', '^', '~'])
            .split(['-', '+'])
            .next()
            .unwrap_or("");
        let core = if eco == Eco::PyPI {
            core.split_once('!').map_or(core, |(_, r)| r)
        } else {
            core
        };
        core.split('.').map(|p| p.parse().unwrap_or(0)).collect()
    };
    let (a, b) = (parts(from), parts(to));
    let at = |v: &Vec<u64>, i: usize| v.get(i).copied().unwrap_or(0);
    if at(&a, 0) != at(&b, 0) {
        return Bump::Major;
    }
    // 0.x: a new minor is breaking (Cargo's and npm's caret rules).
    if at(&a, 0) == 0 && matches!(eco, Eco::Crates | Eco::Npm | Eco::Go) && at(&a, 1) != at(&b, 1) {
        return Bump::Major;
    }
    if at(&a, 1) != at(&b, 1) {
        Bump::Minor
    } else {
        Bump::Patch
    }
}

/// `new` written in the shape of requirement `req`: the operator and the
/// number of parts are kept (`^1.2` + `1.9.3` -> `^1.9`).  A requirement with
/// several clauses becomes one clause.
pub fn rewrite_req(eco: Eco, req: &str, new: &str) -> String {
    let req = req.trim();
    if eco == Eco::Go {
        return if req.starts_with('v') && !new.starts_with('v') {
            format!("v{new}")
        } else {
            new.to_string()
        };
    }
    static ONE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^((?:===|==|~=|!=|>=|<=|[\^~=<>])?\s*v?)(\d+(?:\.\d+){0,2})((?:\.\*|\.x)?)$")
            .unwrap()
    });
    let Some(c) = ONE.captures(req) else {
        return match eco {
            Eco::Crates | Eco::Npm => format!("^{new}"),
            Eco::PyPI => format!(">={new}"),
            _ => new.to_string(),
        };
    };
    let (prefix, old, suffix) = (&c[1], &c[2], &c[3]);
    let n = old.split('.').count();
    let exact_pin = suffix.is_empty()
        && (matches!(prefix.trim(), "==" | "=" | "===")
            || (prefix.trim().is_empty() && matches!(eco, Eco::Npm | Eco::Vcpkg | Eco::Conan)));
    let new_parts: Vec<&str> = new.split('.').collect();
    // A pre-release or a longer version than before is written whole.
    let whole =
        exact_pin || !new.chars().all(|ch| ch.is_ascii_digit() || ch == '.') || new_parts.len() < n;
    let body = if whole || n >= 3 {
        new.to_string()
    } else {
        new_parts[..n].join(".")
    };
    let body = if !suffix.is_empty() && !whole {
        // `1.2.*` keeps its wildcard: the same number of numeric parts.
        format!(
            "{}{}",
            new_parts[..n.min(new_parts.len())].join("."),
            suffix
        )
    } else {
        body
    };
    format!("{prefix}{body}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering::*;

    #[test]
    fn semver_compare_and_requirements() {
        assert_eq!(compare(Eco::Crates, "1.10.0", "1.9.0"), Greater);
        assert_eq!(compare(Eco::Crates, "1.0.0-rc.1", "1.0.0"), Less);
        assert_eq!(satisfies(Eco::Crates, "1.2", "1.9.0"), Some(true));
        assert_eq!(satisfies(Eco::Crates, "1.2", "2.0.0"), Some(false));
        assert_eq!(satisfies(Eco::Crates, "~1.2", "1.3.0"), Some(false));
        assert_eq!(satisfies(Eco::Crates, "=1.2.3", "1.2.4"), Some(false));
        assert_eq!(satisfies(Eco::Crates, ">=1, <2", "1.9.0"), Some(true));
        assert_eq!(satisfies(Eco::Crates, "0.3", "0.4.1"), Some(false));
        assert_eq!(satisfies(Eco::Crates, "0.3", "0.3.9"), Some(true));
        assert_eq!(satisfies(Eco::Crates, "path-ish", "1.0.0"), None);
    }

    #[test]
    fn compare_is_a_total_order() {
        let list = [
            "1",
            "1.0.0",
            "1.beta",
            "1.0-beta",
            "1.00x",
            "1.0a1",
            "1!0.5",
            "2.0",
            "1.5-zzz",
            "2024-01-01",
            "v1.2.3+incompatible",
            "",
        ];
        for eco in [
            Eco::Crates,
            Eco::Npm,
            Eco::Go,
            Eco::PyPI,
            Eco::Vcpkg,
            Eco::Conan,
        ] {
            for a in list {
                for b in list {
                    assert_eq!(
                        compare(eco, a, b),
                        compare(eco, b, a).reverse(),
                        "{eco:?} {a:?} {b:?}"
                    );
                    for c in list {
                        if compare(eco, a, b) != Greater && compare(eco, b, c) != Greater {
                            assert_ne!(compare(eco, a, c), Greater, "{eco:?} {a:?} {b:?} {c:?}");
                        }
                    }
                }
            }
            let mut v = list.to_vec();
            v.sort_by(|a, b| compare(eco, a, b));
        }
        assert_eq!(dotted_cmp("1.0.0", "1"), Equal);
        assert_eq!(dotted_cmp("1.beta", "1"), Less);
        assert_eq!(dotted_cmp("1.beta", "1.0.0"), Less);
        assert_eq!(dotted_cmp("1.0.1", "1.0"), Greater);
    }

    #[test]
    fn npm_ranges_decide_whether_a_version_satisfies() {
        assert_eq!(satisfies(Eco::Npm, "^18.2.0", "18.3.1"), Some(true));
        assert_eq!(satisfies(Eco::Npm, "^18.2.0", "19.0.0"), Some(false));
        assert_eq!(satisfies(Eco::Npm, "~4.17.1", "4.18.0"), Some(false));
        assert_eq!(satisfies(Eco::Npm, "1.2.x", "1.2.9"), Some(true));
        assert_eq!(satisfies(Eco::Npm, "*", "9.9.9"), Some(true));
        assert_eq!(satisfies(Eco::Npm, ">=1.0.0 <2.0.0", "1.5.0"), Some(true));
        assert_eq!(
            satisfies(Eco::Npm, ">= 1.0.0 < 2.0.0", "2.0.0"),
            Some(false)
        );
        assert_eq!(satisfies(Eco::Npm, "^1.0.0 || ^2.0.0", "2.5.0"), Some(true));
        assert_eq!(satisfies(Eco::Npm, "1.0.0 - 2.0.0", "1.5.0"), Some(true));
        assert_eq!(satisfies(Eco::Npm, "4.17.21", "4.17.22"), Some(false));
        assert_eq!(satisfies(Eco::Npm, "github:user/repo", "1.0.0"), None);
        assert_eq!(satisfies(Eco::Npm, "workspace:*", "1.0.0"), None);
    }

    #[test]
    fn pep440_versions_compare_in_release_order() {
        assert_eq!(compare(Eco::PyPI, "1.0", "1.0.0"), Equal);
        assert_eq!(compare(Eco::PyPI, "1.0rc1", "1.0"), Less);
        assert_eq!(compare(Eco::PyPI, "1.0.dev1", "1.0a1"), Less);
        assert_eq!(compare(Eco::PyPI, "1.0.post1", "1.0"), Greater);
        assert_eq!(compare(Eco::PyPI, "1!0.5", "2.0"), Greater);
        assert_eq!(compare(Eco::PyPI, "2.10", "2.9"), Greater);
        assert!(is_prerelease(Eco::PyPI, "2.0.0b3"));
        assert!(is_prerelease(Eco::PyPI, "2.0.dev4"));
        assert!(!is_prerelease(Eco::PyPI, "2.0.post1"));
        assert_eq!(satisfies(Eco::PyPI, ">=2.0,<3", "2.31.0"), Some(true));
        assert_eq!(satisfies(Eco::PyPI, ">=2.0,<3", "3.0"), Some(false));
        assert_eq!(satisfies(Eco::PyPI, "~=2.28", "2.31"), Some(true));
        assert_eq!(satisfies(Eco::PyPI, "~=2.28", "3.0"), Some(false));
        assert_eq!(satisfies(Eco::PyPI, "~=2.28.1", "2.29.0"), Some(false));
        assert_eq!(satisfies(Eco::PyPI, "==2.28.*", "2.28.9"), Some(true));
        assert_eq!(satisfies(Eco::PyPI, "==2.28.0", "2.28"), Some(true));
        assert_eq!(satisfies(Eco::PyPI, "!=2.0", "2.0"), Some(false));
        assert_eq!(req_base(Eco::PyPI, ">=2.0,<3"), Some("2.0".into()));
        assert_eq!(req_base(Eco::PyPI, "==2.28.0"), Some("2.28.0".into()));
        assert_eq!(req_base(Eco::PyPI, "<3"), None);
    }

    #[test]
    fn pep440_local_labels_do_not_change_release_kind() {
        for local in ["dev", "post", "rev", "build.r", "preview.dev"] {
            let version = format!("1.0+{local}");
            assert!(!is_prerelease(Eco::PyPI, &version), "{version}");
            assert_eq!(pep_satisfies("==1.0", &version), Some(true), "{version}");
        }
        for version in ["1.0r", "1.0rev", "1.0post", "1.0-r", "1.0-0"] {
            assert_eq!(compare(Eco::PyPI, version, "1.0.post0"), Equal, "{version}");
        }
        assert!(is_prerelease(Eco::PyPI, "1.0dev+post"));
    }

    #[test]
    fn pep440_local_segment_ordering() {
        for (lower, higher) in [
            ("1.0+build.2", "1.0+build.10"),
            ("1.0+build.z", "1.0+build.1"),
            ("1.0+build", "1.0+build.1"),
            ("1.0", "1.0+build"),
            ("1.0+18446744073709551615", "1.0+18446744073709551616"),
            ("1.0.post9223372036854775807", "1.0.post9223372036854775808"),
        ] {
            assert_eq!(
                compare(Eco::PyPI, lower, higher),
                Less,
                "{lower} < {higher}"
            );
        }
    }

    #[test]
    fn pep440_normalized_equality_agrees_with_ordering() {
        for (a, b) in [
            ("1.0", "1.0.0"),
            ("1.0+BUILD_02", "1.0+build.2"),
            ("1.0+build-0", "1.0+build.00"),
        ] {
            let left = Pep::parse(a).unwrap();
            let right = Pep::parse(b).unwrap();
            assert_eq!(left.cmp(&right), Equal, "{a} == {b}");
            assert_eq!(left, right, "{a} == {b}");
            assert_eq!(pep_satisfies(&format!("=={a}"), b), Some(true));
        }
    }

    #[test]
    fn pep440_prefix_matching_zero_pads_release_segments() {
        for (req, version, expected) in [
            ("==1.0.*", "1", true),
            ("!=1.0.*", "1", false),
            ("==1.0.0.*", "1.0", true),
            ("==1.0.*", "1.0.2", true),
            ("==1.0.*", "1.1", false),
            ("==1.0.*", "1!1", false),
            ("==1!1.0.*", "1!1", true),
            ("~=1.0.0", "1", true),
        ] {
            assert_eq!(
                pep_satisfies(req, version),
                Some(expected),
                "{req}: {version}"
            );
        }
    }

    #[test]
    fn go_versions_compare_with_pseudo_versions_and_incompatible_suffix() {
        assert_eq!(compare(Eco::Go, "v1.8.1", "v1.8.0"), Greater);
        assert_eq!(compare(Eco::Go, "v2.0.0+incompatible", "v1.9.0"), Greater);
        assert_eq!(
            compare(
                Eco::Go,
                "v0.0.0-20210101000000-abcdef123456",
                "v0.0.0-20220101000000-abcdef123456"
            ),
            Less
        );
        assert_eq!(
            compare(Eco::Go, "v0.0.0-20210101000000-abcdef123456", "v0.1.0"),
            Less
        );
        assert!(is_prerelease(Eco::Go, "v0.0.0-20210101000000-abcdef123456"));
        assert!(!is_prerelease(Eco::Go, "v3.0.0+incompatible"));
        assert_eq!(satisfies(Eco::Go, "v1.8.1", "v1.8.1"), Some(true));
        assert_eq!(satisfies(Eco::Go, "v1.8.0", "v1.8.1"), Some(false));
        assert_eq!(rewrite_req(Eco::Go, "v1.8.0", "1.8.1"), "v1.8.1");
    }

    #[test]
    fn vcpkg_and_conan_versions_compare_by_their_own_scheme() {
        assert_eq!(compare(Eco::Vcpkg, "2024-01-02", "2023-12-30"), Greater);
        assert_eq!(compare(Eco::Vcpkg, "1.3.1", "1.3"), Greater);
        assert_eq!(compare(Eco::Conan, "1.2.13", "1.2.9"), Greater);
        assert_eq!(compare(Eco::Conan, "1.0-beta", "1.0"), Less);
        assert_eq!(satisfies(Eco::Conan, "1.2.13", "1.3.1"), Some(false));
        assert_eq!(satisfies(Eco::Conan, "[>=1.2 <2]", "1.9"), Some(true));
        assert_eq!(satisfies(Eco::Conan, "[~1.2]", "1.3"), Some(false));
        assert_eq!(satisfies(Eco::Conan, "[^1.2]", "1.9"), Some(true));
        assert_eq!(satisfies(Eco::Vcpkg, "9.1.0", "9.1.0"), Some(true));
    }

    #[test]
    fn bumps_and_rewrites() {
        assert_eq!(bump(Eco::Crates, "1.2.3", "1.2.9"), Bump::Patch);
        assert_eq!(bump(Eco::Crates, "1.2.3", "1.4.0"), Bump::Minor);
        assert_eq!(bump(Eco::Crates, "1.2.3", "2.0.0"), Bump::Major);
        assert_eq!(bump(Eco::Crates, "0.3.1", "0.4.0"), Bump::Major);
        assert_eq!(bump(Eco::PyPI, "2.28", "2.31"), Bump::Minor);
        assert_eq!(rewrite_req(Eco::Crates, "1.2", "1.9.3"), "1.9");
        assert_eq!(rewrite_req(Eco::Crates, "^1.2.3", "2.0.1"), "^2.0.1");
        assert_eq!(rewrite_req(Eco::Crates, "=1.2.3", "1.9.3"), "=1.9.3");
        assert_eq!(rewrite_req(Eco::Crates, "1", "2.0.1"), "2");
        assert_eq!(rewrite_req(Eco::Crates, ">=1, <2", "2.0.1"), "^2.0.1");
        assert_eq!(rewrite_req(Eco::Npm, "~4.17.1", "4.18.2"), "~4.18.2");
        assert_eq!(rewrite_req(Eco::Npm, "4.17.1", "4.18.2"), "4.18.2");
        assert_eq!(rewrite_req(Eco::Npm, "^18", "19.1.0"), "^19");
        assert_eq!(rewrite_req(Eco::Npm, "1.2.x", "1.3.4"), "1.3.x");
        assert_eq!(rewrite_req(Eco::PyPI, "==2.28.0", "2.31.0"), "==2.31.0");
        assert_eq!(rewrite_req(Eco::PyPI, "~=2.28", "2.31.0"), "~=2.31");
        assert_eq!(rewrite_req(Eco::PyPI, ">=2.0,<3", "3.1"), ">=3.1");
        assert_eq!(rewrite_req(Eco::Conan, "1.2.13", "1.3.1"), "1.3.1");
    }
}
