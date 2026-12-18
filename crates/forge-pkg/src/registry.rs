//! The registries: crates.io, npm, PyPI, Go modules, vcpkg and Conan Center,
//! plus OSV.dev.  Each has pure `parse_*` functions (tested on recorded
//! answers) and a [`Registry`] implementation that fetches through [`Http`].

use serde_json::Value;

use super::version::{compare, is_prerelease};
use super::*;

fn parse_json(body: &str) -> Result<Value, PkgError> {
    serde_json::from_str(body).map_err(|e| PkgError::Parse(e.to_string()))
}

fn s(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn opt(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|x| !x.trim().is_empty())
        .map(str::to_string)
}

pub fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Whether `name` can be a package of `eco`; invalid names make no request (PKG-16).
pub fn valid_name(eco: Eco, name: &str) -> bool {
    let ok = |c: char, extra: &str| c.is_ascii_alphanumeric() || extra.contains(c);
    match eco {
        Eco::Crates => (1..=64).contains(&name.len()) && name.chars().all(|c| ok(c, "_-")),
        Eco::Npm => {
            let (scope, rest) = match name.strip_prefix('@') {
                Some(r) => match r.split_once('/') {
                    Some((sc, n)) => (Some(sc), n),
                    None => return false,
                },
                None => (None, name),
            };
            let part = |p: &str| {
                p.chars().next().is_some_and(|c| ok(c, "~")) && p.chars().all(|c| ok(c, "._~-"))
            };
            name.len() <= 214 && scope.is_none_or(part) && part(rest)
        }
        Eco::PyPI => {
            let b: Vec<char> = name.chars().collect();
            !b.is_empty()
                && b.iter().all(|&c| ok(c, "._-"))
                && b[0].is_ascii_alphanumeric()
                && b[b.len() - 1].is_ascii_alphanumeric()
        }
        Eco::Go => {
            !name.is_empty()
                && name.is_ascii()
                && !name
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control() || "?#%\\".contains(c))
                && !name.split('/').any(|seg| seg == ".." || seg == ".")
        }
        Eco::Vcpkg => {
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        }
        Eco::Conan => !name.is_empty() && name.chars().all(|c| ok(c, "_.+-")),
    }
}

fn sort_desc(eco: Eco, v: &mut [VersionInfo]) {
    v.sort_by(|a, b| compare(eco, &b.version, &a.version));
}

// ---- crates.io ---------------------------------------------------------------------

pub struct Crates;

/// Where a crate's file is in the sparse index.
pub fn crates_index_path(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    match n.len() {
        0 | 1 => format!("1/{n}"),
        2 => format!("2/{n}"),
        _ if !n.is_ascii() => format!("1/{n}"),
        3 => format!("3/{}/{n}", &n[..1]),
        _ => format!("{}/{}/{n}", &n[..2], &n[2..4]),
    }
}

pub fn parse_crates_search(body: &str) -> Result<Vec<PackageHit>, PkgError> {
    let v = parse_json(body)?;
    let list = v
        .get("crates")
        .and_then(Value::as_array)
        .ok_or_else(|| PkgError::Parse("no crates".into()))?;
    Ok(list
        .iter()
        .map(|c| {
            let stable = s(c, "max_stable_version");
            PackageHit {
                name: s(c, "name"),
                version: if stable.is_empty() {
                    s(c, "max_version")
                } else {
                    stable
                },
                description: s(c, "description").trim().to_string(),
                downloads: c.get("downloads").and_then(Value::as_u64),
                ..Default::default()
            }
        })
        .collect())
}

/// The sparse index file: one JSON line per version.
pub fn parse_crates_index(body: &str) -> Vec<(VersionInfo, Vec<String>)> {
    let mut out: Vec<(VersionInfo, Vec<String>)> = body
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| {
            let mut features: Vec<String> = ["features", "features2"]
                .iter()
                .filter_map(|k| v.get(*k).and_then(Value::as_object))
                .flat_map(|m| m.keys().cloned())
                .collect();
            features.sort();
            features.dedup();
            (
                VersionInfo {
                    version: s(&v, "vers"),
                    yanked: v.get("yanked").and_then(Value::as_bool).unwrap_or(false),
                    ..Default::default()
                },
                features,
            )
        })
        .filter(|(v, _)| !v.version.is_empty())
        .collect();
    out.sort_by(|a, b| compare(Eco::Crates, &b.0.version, &a.0.version));
    out
}

pub fn parse_crates_info(body: &str, version: Option<&str>) -> Result<Details, PkgError> {
    let v = parse_json(body)?;
    let c = v
        .get("crate")
        .ok_or_else(|| PkgError::Parse("no crate".into()))?;
    let ver = version
        .map(str::to_string)
        .unwrap_or_else(|| s(c, "max_stable_version").to_string())
        .to_string();
    let ver = if ver.is_empty() {
        s(c, "max_version")
    } else {
        ver
    };
    let entry = v
        .get("versions")
        .and_then(Value::as_array)
        .and_then(|a| a.iter().find(|x| s(x, "num") == ver));
    let name = s(c, "name");
    Ok(Details {
        description: s(c, "description").trim().to_string(),
        license: entry.and_then(|e| opt(e, "license")),
        repository: opt(c, "repository"),
        homepage: opt(c, "homepage"),
        documentation: opt(c, "documentation")
            .or_else(|| Some(format!("https://docs.rs/{name}/{ver}"))),
        changelog: opt(c, "repository").map(|r| {
            format!(
                "{}/releases",
                r.trim_end_matches('/').trim_end_matches(".git")
            )
        }),
        downloads: c.get("downloads").and_then(Value::as_u64),
        yanked: entry
            .and_then(|e| e.get("yanked"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        name,
        version: ver,
        ..Default::default()
    })
}

impl Registry for Crates {
    fn eco(&self) -> Eco {
        Eco::Crates
    }
    fn search_kind(&self) -> SearchKind {
        SearchKind::Full
    }
    fn search(&self, http: &Http, query: &str, page: usize) -> Result<Vec<PackageHit>, PkgError> {
        parse_crates_search(
            &http
                .get(&format!(
                    "https://crates.io/api/v1/crates?per_page=20&page={}&q={}",
                    page + 1,
                    url_encode(query)
                ))?
                .body,
        )
    }
    fn versions(&self, http: &Http, name: &str) -> Result<Vec<VersionInfo>, PkgError> {
        if !valid_name(Eco::Crates, name) {
            return Err(PkgError::Status(404));
        }
        Ok(parse_crates_index(
            &http
                .get(&format!(
                    "https://index.crates.io/{}",
                    crates_index_path(name)
                ))?
                .body,
        )
        .into_iter()
        .map(|(v, _)| v)
        .collect())
    }
    fn details(&self, http: &Http, name: &str, version: Option<&str>) -> Result<Details, PkgError> {
        if !valid_name(Eco::Crates, name) {
            return Err(PkgError::Status(404));
        }
        let mut d = parse_crates_info(
            &http
                .get(&format!(
                    "https://crates.io/api/v1/crates/{}",
                    url_encode(name)
                ))?
                .body,
            version,
        )?;
        if let Ok(idx) = http.get(&format!(
            "https://index.crates.io/{}",
            crates_index_path(name)
        )) && let Some((_, f)) = parse_crates_index(&idx.body)
            .into_iter()
            .find(|(v, _)| v.version == d.version)
        {
            d.features = f;
        }
        Ok(d)
    }
    fn web_url(&self, name: &str) -> String {
        format!("https://crates.io/crates/{name}")
    }
}

// ---- npm ---------------------------------------------------------------------------

pub struct Npm;

fn npm_path(name: &str) -> String {
    name.replacen('/', "%2f", 1)
}

pub fn parse_npm_search(body: &str) -> Result<Vec<PackageHit>, PkgError> {
    let v = parse_json(body)?;
    let list = v
        .get("objects")
        .and_then(Value::as_array)
        .ok_or_else(|| PkgError::Parse("no objects".into()))?;
    Ok(list
        .iter()
        .filter_map(|o| {
            let p = o.get("package")?;
            Some(PackageHit {
                name: s(p, "name"),
                version: s(p, "version"),
                description: s(p, "description"),
                downloads: o
                    .get("downloads")
                    .and_then(|d| d.get("monthly"))
                    .and_then(Value::as_u64),
                license: opt(p, "license"),
                // npm's search answers either form, depending on the API version (PKG-26).
                deprecated: opt(p, "deprecated").is_some()
                    || o.get("flags")
                        .and_then(|f| f.get("deprecated"))
                        .is_some_and(|d| d.as_bool() == Some(true)),
                ..Default::default()
            })
        })
        .collect())
}

/// The abbreviated packument: `versions` with their deprecation notes.
pub fn parse_npm_versions(body: &str) -> Result<Vec<VersionInfo>, PkgError> {
    let v = parse_json(body)?;
    let versions = v
        .get("versions")
        .and_then(Value::as_object)
        .ok_or_else(|| PkgError::Parse("no versions".into()))?;
    let times = v.get("time").and_then(Value::as_object);
    let mut out: Vec<VersionInfo> = versions
        .iter()
        .map(|(ver, info)| VersionInfo {
            version: ver.clone(),
            yanked: false,
            deprecated: info
                .get("deprecated")
                .and_then(Value::as_str)
                .filter(|d| !d.is_empty())
                .map(str::to_string),
            published: times
                .and_then(|t| t.get(ver))
                .and_then(Value::as_str)
                .map(str::to_string),
        })
        .collect();
    sort_desc(Eco::Npm, &mut out);
    Ok(out)
}

pub fn parse_npm_details(body: &str) -> Result<Details, PkgError> {
    let v = parse_json(body)?;
    let repo = v
        .get("repository")
        .map(|r| {
            r.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| s(r, "url"))
        })
        .unwrap_or_default();
    let repo = repo
        .trim_start_matches("git+")
        .trim_end_matches(".git")
        .replace("git://", "https://")
        .replace("ssh://git@", "https://");
    let license = v.get("license").map(|l| {
        l.as_str()
            .map(str::to_string)
            .unwrap_or_else(|| s(l, "type"))
    });
    let mut peers: Vec<String> = v
        .get("peerDependencies")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, r)| format!("{k} {}", r.as_str().unwrap_or("")))
                .collect()
        })
        .unwrap_or_default();
    peers.sort();
    let name = s(&v, "name");
    Ok(Details {
        version: s(&v, "version"),
        description: s(&v, "description"),
        license: license.filter(|l| !l.is_empty()),
        repository: (!repo.is_empty()).then(|| repo.clone()),
        homepage: opt(&v, "homepage"),
        documentation: None,
        changelog: (!repo.is_empty() && repo.contains("github.com"))
            .then(|| format!("{repo}/releases")),
        deprecated: v
            .get("deprecated")
            .and_then(Value::as_str)
            .map(str::to_string),
        peer_deps: peers,
        name,
        ..Default::default()
    })
}

impl Registry for Npm {
    fn eco(&self) -> Eco {
        Eco::Npm
    }
    fn search_kind(&self) -> SearchKind {
        SearchKind::Full
    }
    fn search(&self, http: &Http, query: &str, page: usize) -> Result<Vec<PackageHit>, PkgError> {
        parse_npm_search(
            &http
                .get(&format!(
                    "https://registry.npmjs.org/-/v1/search?size=20&from={}&text={}",
                    page * 20,
                    url_encode(query)
                ))?
                .body,
        )
    }
    fn versions(&self, http: &Http, name: &str) -> Result<Vec<VersionInfo>, PkgError> {
        if !valid_name(Eco::Npm, name) {
            return Err(PkgError::Status(404));
        }
        parse_npm_versions(
            &http
                .get_accept(
                    &format!("https://registry.npmjs.org/{}", npm_path(name)),
                    "application/vnd.npm.install-v1+json",
                )?
                .body,
        )
    }
    fn details(&self, http: &Http, name: &str, version: Option<&str>) -> Result<Details, PkgError> {
        if !valid_name(Eco::Npm, name) {
            return Err(PkgError::Status(404));
        }
        let ver = match version {
            Some(v) => v.to_string(),
            None => self
                .latest(http, name, None, false)?
                .map(|v| v.version)
                .unwrap_or_else(|| "latest".into()),
        };
        parse_npm_details(
            &http
                .get(&format!(
                    "https://registry.npmjs.org/{}/{}",
                    npm_path(name),
                    ver
                ))?
                .body,
        )
    }
    fn web_url(&self, name: &str) -> String {
        format!("https://www.npmjs.com/package/{name}")
    }
}

// ---- PyPI --------------------------------------------------------------------------

pub struct PyPI;

/// PEP 503 normalization.
pub fn pypi_normalize(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in name.trim().chars() {
        if matches!(c, '-' | '_' | '.') {
            dash = true;
        } else {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

/// `https://pypi.org/pypi/<name>/json`: the releases, with their yanked flags.
pub fn parse_pypi_versions(body: &str) -> Result<Vec<VersionInfo>, PkgError> {
    let v = parse_json(body)?;
    let rel = v
        .get("releases")
        .and_then(Value::as_object)
        .ok_or_else(|| PkgError::Parse("no releases".into()))?;
    let mut out: Vec<VersionInfo> = rel
        .iter()
        // A release without files was deleted.
        .filter(|(_, files)| files.as_array().is_some_and(|f| !f.is_empty()))
        .map(|(ver, files)| {
            let files = files.as_array().cloned().unwrap_or_default();
            VersionInfo {
                version: ver.clone(),
                yanked: files
                    .iter()
                    .all(|f| f.get("yanked").and_then(Value::as_bool).unwrap_or(false)),
                deprecated: None,
                published: files
                    .iter()
                    .filter_map(|f| f.get("upload_time_iso_8601").and_then(Value::as_str))
                    .min()
                    .map(str::to_string),
            }
        })
        .collect();
    sort_desc(Eco::PyPI, &mut out);
    Ok(out)
}

pub fn parse_pypi_details(body: &str) -> Result<Details, PkgError> {
    let v = parse_json(body)?;
    let info = v
        .get("info")
        .ok_or_else(|| PkgError::Parse("no info".into()))?;
    let urls = info.get("project_urls").and_then(Value::as_object);
    let url = |keys: &[&str]| {
        urls.and_then(|u| {
            u.iter()
                .find(|(k, _)| keys.iter().any(|w| k.to_ascii_lowercase().contains(w)))
                .and_then(|(_, v)| v.as_str().map(str::to_string))
        })
    };
    let mut extras: Vec<String> = info
        .get("provides_extra")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|e| e.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if extras.is_empty() {
        // Older metadata: the extras are named in the markers of Requires-Dist.
        let re = regex::Regex::new(r#"extra\s*==\s*['"]([^'"]+)['"]"#).unwrap();
        for r in info
            .get("requires_dist")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            for c in re.captures_iter(r) {
                extras.push(c[1].to_string());
            }
        }
    }
    extras.sort();
    extras.dedup();
    let license = opt(info, "license_expression")
        .or_else(|| opt(info, "license").filter(|l| l.len() < 60))
        .or_else(|| {
            info.get("classifiers")
                .and_then(Value::as_array)
                .and_then(|c| {
                    c.iter()
                        .filter_map(Value::as_str)
                        .find(|c| c.starts_with("License ::"))
                })
                .map(|c| c.rsplit(" :: ").next().unwrap_or(c).to_string())
        });
    let yanked = v.get("urls").and_then(Value::as_array).is_some_and(|u| {
        !u.is_empty()
            && u.iter()
                .all(|f| f.get("yanked").and_then(Value::as_bool).unwrap_or(false))
    });
    Ok(Details {
        name: s(info, "name"),
        version: s(info, "version"),
        description: s(info, "summary"),
        license,
        repository: url(&["source", "repository", "github", "code"]),
        homepage: opt(info, "home_page").or_else(|| url(&["home"])),
        documentation: url(&["doc"]),
        changelog: url(&["changelog", "changes", "history", "release"]),
        yanked,
        features: extras,
        ..Default::default()
    })
}

/// The most downloaded projects (hugovk's list of PyPI's top packages).
pub fn parse_pypi_top(body: &str) -> Result<Vec<(String, u64)>, PkgError> {
    let v = parse_json(body)?;
    let rows = v
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(|| PkgError::Parse("no rows".into()))?;
    Ok(rows
        .iter()
        .map(|r| {
            (
                s(r, "project"),
                r.get("download_count").and_then(Value::as_u64).unwrap_or(0),
            )
        })
        .filter(|(n, _)| !n.is_empty())
        .collect())
}

/// Ranks `top` for `query`: exact, prefix, then substring; by downloads within a class.
pub fn search_names(top: &[(String, u64)], query: &str, limit: usize) -> Vec<(String, u64)> {
    let q = pypi_normalize(query);
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, &(String, u64))> = top
        .iter()
        .filter_map(|e| {
            let n = pypi_normalize(&e.0);
            if n == q {
                Some((0, e))
            } else if n.starts_with(&q) {
                Some((1, e))
            } else if n.contains(&q) {
                Some((2, e))
            } else {
                None
            }
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.1.cmp(&a.1.1)));
    hits.into_iter()
        .take(limit)
        .map(|(_, e)| e.clone())
        .collect()
}

const PYPI_TOP: &str = "https://hugovk.github.io/top-pypi-packages/top-pypi-packages.min.json";

impl Registry for PyPI {
    fn eco(&self) -> Eco {
        Eco::PyPI
    }
    /// PyPI has no search API (the warehouse's search page is HTML behind a bot check, XML-RPC search is switched off).
    fn search_kind(&self) -> SearchKind {
        SearchKind::Names
    }
    fn search(&self, http: &Http, query: &str, page: usize) -> Result<Vec<PackageHit>, PkgError> {
        if page > 0 {
            return Ok(Vec::new());
        }
        let mut http = http.clone();
        // The list changes slowly: a day is plenty.
        http.cfg.ttl = http.cfg.ttl.max(std::time::Duration::from_secs(24 * 3600));
        let top = http
            .get(PYPI_TOP)
            .and_then(|a| parse_pypi_top(&a.body))
            .unwrap_or_default();
        let mut hits: Vec<PackageHit> = search_names(&top, query, 20)
            .into_iter()
            .map(|(name, d)| PackageHit {
                name,
                downloads: Some(d),
                ..Default::default()
            })
            .collect();
        // The exact name, when it is not in the list (or the list could not be had).
        let q = pypi_normalize(query);
        if !q.is_empty()
            && !hits.iter().any(|h| pypi_normalize(&h.name) == q)
            && let Ok(d) = self.details(&http, &q, None)
        {
            hits.insert(
                0,
                PackageHit {
                    name: d.name,
                    version: d.version,
                    description: d.description,
                    license: d.license,
                    ..Default::default()
                },
            );
        }
        Ok(hits)
    }
    fn versions(&self, http: &Http, name: &str) -> Result<Vec<VersionInfo>, PkgError> {
        if !valid_name(Eco::PyPI, name) {
            return Err(PkgError::Status(404));
        }
        parse_pypi_versions(
            &http
                .get(&format!(
                    "https://pypi.org/pypi/{}/json",
                    pypi_normalize(name)
                ))?
                .body,
        )
    }
    fn details(&self, http: &Http, name: &str, version: Option<&str>) -> Result<Details, PkgError> {
        if !valid_name(Eco::PyPI, name) {
            return Err(PkgError::Status(404));
        }
        let url = match version {
            Some(v) => format!("https://pypi.org/pypi/{}/{}/json", pypi_normalize(name), v),
            None => format!("https://pypi.org/pypi/{}/json", pypi_normalize(name)),
        };
        parse_pypi_details(&http.get(&url)?.body)
    }
    fn web_url(&self, name: &str) -> String {
        format!("https://pypi.org/project/{}/", pypi_normalize(name))
    }
}

// ---- Go modules --------------------------------------------------------------------

pub struct GoProxy;

/// The module proxy's case encoding: capitals become `!` and the lower case letter.
pub fn go_escape(path: &str) -> String {
    path.chars()
        .flat_map(|c| {
            if c.is_ascii_uppercase() {
                vec!['!', c.to_ascii_lowercase()]
            } else {
                vec![c]
            }
        })
        .collect()
}

pub fn parse_go_list(body: &str) -> Vec<VersionInfo> {
    let mut out: Vec<VersionInfo> = body
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('v'))
        .map(|l| VersionInfo {
            version: l.to_string(),
            ..Default::default()
        })
        .collect();
    sort_desc(Eco::Go, &mut out);
    out
}

impl Registry for GoProxy {
    fn eco(&self) -> Eco {
        Eco::Go
    }
    /// pkg.go.dev has no search API (its search page is HTML only): a module path is looked up exactly.
    fn search_kind(&self) -> SearchKind {
        SearchKind::Exact
    }
    fn search(&self, http: &Http, query: &str, page: usize) -> Result<Vec<PackageHit>, PkgError> {
        let q = query.trim().trim_start_matches("https://");
        if page > 0 || !q.contains('.') || !q.contains('/') {
            return Ok(Vec::new());
        }
        Ok(match self.latest(http, q, None, false) {
            Ok(Some(v)) => vec![PackageHit {
                name: q.to_string(),
                version: v.version,
                description: "Go module (looked up by its exact path)".into(),
                ..Default::default()
            }],
            _ => Vec::new(),
        })
    }
    fn versions(&self, http: &Http, name: &str) -> Result<Vec<VersionInfo>, PkgError> {
        if !valid_name(Eco::Go, name) {
            return Err(PkgError::Status(404));
        }
        let mut v = parse_go_list(
            &http
                .get(&format!(
                    "https://proxy.golang.org/{}/@v/list",
                    go_escape(name)
                ))?
                .body,
        );
        // A module with only pseudo-versions has an empty list: `@latest` knows its newest.
        if v.is_empty() {
            let l = parse_json(
                &http
                    .get(&format!(
                        "https://proxy.golang.org/{}/@latest",
                        go_escape(name)
                    ))?
                    .body,
            )?;
            v.push(VersionInfo {
                version: s(&l, "Version"),
                published: opt(&l, "Time"),
                ..Default::default()
            });
        }
        Ok(v)
    }
    fn details(&self, http: &Http, name: &str, version: Option<&str>) -> Result<Details, PkgError> {
        if !valid_name(Eco::Go, name) {
            return Err(PkgError::Status(404));
        }
        let ver = match version {
            Some(v) => v.to_string(),
            None => self
                .latest(http, name, None, false)?
                .map(|v| v.version)
                .ok_or(PkgError::Status(404))?,
        };
        let info = http
            .get(&format!(
                "https://proxy.golang.org/{}/@v/{}.info",
                go_escape(name),
                go_escape(&ver)
            ))
            .ok()
            .and_then(|a| parse_json(&a.body).ok());
        Ok(Details {
            name: name.to_string(),
            version: ver.clone(),
            description: info
                .as_ref()
                .and_then(|i| opt(i, "Time"))
                .map(|t| format!("Published {}", t.split('T').next().unwrap_or(&t)))
                .unwrap_or_default(),
            documentation: Some(format!("https://pkg.go.dev/{name}@{ver}")),
            repository: name.starts_with("github.com/").then(|| {
                format!(
                    "https://{}",
                    name.splitn(4, '/').take(3).collect::<Vec<_>>().join("/")
                )
            }),
            changelog: name.starts_with("github.com/").then(|| {
                format!(
                    "https://{}/releases",
                    name.splitn(4, '/').take(3).collect::<Vec<_>>().join("/")
                )
            }),
            ..Default::default()
        })
    }
    fn web_url(&self, name: &str) -> String {
        format!("https://pkg.go.dev/{name}")
    }
}

// ---- vcpkg -------------------------------------------------------------------------

pub struct Vcpkg;

const VCPKG_RAW: &str = "https://raw.githubusercontent.com/microsoft/vcpkg/master";

/// `versions/baseline.json`: every port with its current version.
pub fn parse_vcpkg_baseline(body: &str) -> Result<Vec<(String, String)>, PkgError> {
    let v = parse_json(body)?;
    let m = v
        .get("default")
        .and_then(Value::as_object)
        .ok_or_else(|| PkgError::Parse("no default".into()))?;
    let mut out: Vec<(String, String)> = m
        .iter()
        .map(|(n, e)| {
            let ver = s(e, "baseline");
            let pv = e.get("port-version").and_then(Value::as_u64).unwrap_or(0);
            (n.clone(), if pv > 0 { format!("{ver}#{pv}") } else { ver })
        })
        .collect();
    out.sort();
    Ok(out)
}

/// `versions/<c>-/<port>.json`.
pub fn parse_vcpkg_versions(body: &str) -> Result<Vec<VersionInfo>, PkgError> {
    let v = parse_json(body)?;
    let list = v
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(|| PkgError::Parse("no versions".into()))?;
    let mut out: Vec<VersionInfo> = Vec::new();
    for e in list {
        let ver = [
            "version",
            "version-semver",
            "version-date",
            "version-string",
        ]
        .iter()
        .find_map(|k| opt(e, k));
        if let Some(ver) = ver {
            // Port revisions of one version are one version here.
            if !out.iter().any(|x| x.version == ver) {
                out.push(VersionInfo {
                    version: ver,
                    ..Default::default()
                });
            }
        }
    }
    sort_desc(Eco::Vcpkg, &mut out);
    Ok(out)
}

pub fn parse_vcpkg_port(body: &str) -> Result<Details, PkgError> {
    let v = parse_json(body)?;
    let desc = match v.get("description") {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    let mut features: Vec<String> = v
        .get("features")
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    features.sort();
    let ver = [
        "version",
        "version-semver",
        "version-date",
        "version-string",
    ]
    .iter()
    .find_map(|k| opt(&v, k))
    .unwrap_or_default();
    Ok(Details {
        name: s(&v, "name"),
        version: ver,
        description: desc,
        license: opt(&v, "license"),
        homepage: opt(&v, "homepage"),
        features,
        ..Default::default()
    })
}

fn vcpkg_dir(name: &str) -> String {
    format!(
        "{}-",
        name.chars().next().unwrap_or('_').to_ascii_lowercase()
    )
}

impl Registry for Vcpkg {
    fn eco(&self) -> Eco {
        Eco::Vcpkg
    }
    fn search_kind(&self) -> SearchKind {
        SearchKind::Names
    }
    fn search(&self, http: &Http, query: &str, page: usize) -> Result<Vec<PackageHit>, PkgError> {
        if page > 0 {
            return Ok(Vec::new());
        }
        let mut http = http.clone();
        http.cfg.ttl = http.cfg.ttl.max(std::time::Duration::from_secs(24 * 3600));
        let ports = parse_vcpkg_baseline(
            &http
                .get(&format!("{VCPKG_RAW}/versions/baseline.json"))?
                .body,
        )?;
        let q = query.trim().to_ascii_lowercase();
        let mut hits: Vec<(u8, &(String, String))> = ports
            .iter()
            .filter_map(|p| {
                if p.0 == q {
                    Some((0, p))
                } else if p.0.starts_with(&q) {
                    Some((1, p))
                } else if p.0.contains(&q) {
                    Some((2, p))
                } else {
                    None
                }
            })
            .collect();
        hits.sort_by_key(|h| (h.0, h.1.0.len()));
        Ok(hits
            .into_iter()
            .take(20)
            .map(|(_, p)| PackageHit {
                name: p.0.clone(),
                version: p.1.clone(),
                ..Default::default()
            })
            .collect())
    }
    fn versions(&self, http: &Http, name: &str) -> Result<Vec<VersionInfo>, PkgError> {
        if !valid_name(Eco::Vcpkg, name) {
            return Err(PkgError::Status(404));
        }
        parse_vcpkg_versions(
            &http
                .get(&format!(
                    "{VCPKG_RAW}/versions/{}/{}.json",
                    vcpkg_dir(name),
                    name
                ))?
                .body,
        )
    }
    fn details(
        &self,
        http: &Http,
        name: &str,
        _version: Option<&str>,
    ) -> Result<Details, PkgError> {
        if !valid_name(Eco::Vcpkg, name) {
            return Err(PkgError::Status(404));
        }
        let mut d = parse_vcpkg_port(
            &http
                .get(&format!("{VCPKG_RAW}/ports/{name}/vcpkg.json"))?
                .body,
        )?;
        d.documentation = Some(format!("https://vcpkg.io/en/package/{name}"));
        Ok(d)
    }
    fn web_url(&self, name: &str) -> String {
        format!("https://vcpkg.io/en/package/{name}")
    }
}

// ---- Conan Center ------------------------------------------------------------------

pub struct Conan;

/// `{"results": ["zlib/1.3.1@_/_", ...]}` grouped by recipe name: `(name, versions newest first)`.
pub fn parse_conan_search(body: &str) -> Result<Vec<(String, Vec<String>)>, PkgError> {
    let v = parse_json(body)?;
    let list = v
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| PkgError::Parse("no results".into()))?;
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for r in list.iter().filter_map(Value::as_str) {
        let r = r.split('@').next().unwrap_or(r);
        let Some((name, ver)) = r.split_once('/') else {
            continue;
        };
        match out.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => v.push(ver.to_string()),
            None => out.push((name.to_string(), vec![ver.to_string()])),
        }
    }
    for (_, v) in out.iter_mut() {
        v.sort_by(|a, b| compare(Eco::Conan, b, a));
    }
    Ok(out)
}

impl Registry for Conan {
    fn eco(&self) -> Eco {
        Eco::Conan
    }
    fn search_kind(&self) -> SearchKind {
        SearchKind::Full
    }
    fn search(&self, http: &Http, query: &str, page: usize) -> Result<Vec<PackageHit>, PkgError> {
        if page > 0 {
            return Ok(Vec::new());
        }
        let q = query.trim().to_ascii_lowercase();
        let found = parse_conan_search(
            &http
                .get(&format!(
                    "https://center2.conan.io/v2/conans/search?q={}*",
                    url_encode(&q)
                ))?
                .body,
        )?;
        let mut hits: Vec<PackageHit> = found
            .into_iter()
            .map(|(name, vers)| {
                let latest = vers
                    .iter()
                    .find(|v| !is_prerelease(Eco::Conan, v))
                    .or(vers.first())
                    .cloned()
                    .unwrap_or_default();
                PackageHit {
                    name,
                    version: latest,
                    ..Default::default()
                }
            })
            .collect();
        hits.sort_by_key(|h| (h.name != q, !h.name.starts_with(&q), h.name.len()));
        hits.truncate(20);
        Ok(hits)
    }
    fn versions(&self, http: &Http, name: &str) -> Result<Vec<VersionInfo>, PkgError> {
        if !valid_name(Eco::Conan, name) {
            return Err(PkgError::Status(404));
        }
        let found = parse_conan_search(
            &http
                .get(&format!(
                    "https://center2.conan.io/v2/conans/search?q={}",
                    url_encode(name)
                ))?
                .body,
        )?;
        let vers = found
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
            .ok_or(PkgError::Status(404))?;
        Ok(vers
            .into_iter()
            .map(|version| VersionInfo {
                version,
                ..Default::default()
            })
            .collect())
    }
    fn details(&self, http: &Http, name: &str, version: Option<&str>) -> Result<Details, PkgError> {
        if !valid_name(Eco::Conan, name) {
            return Err(PkgError::Status(404));
        }
        let ver = match version {
            Some(v) => v.to_string(),
            None => self
                .latest(http, name, None, false)?
                .map(|v| v.version)
                .ok_or(PkgError::Status(404))?,
        };
        // Conan Center's server has no description endpoint: the recipe lives in conan-center-index.
        Ok(Details {
            name: name.to_string(),
            version: ver,
            documentation: Some(self.web_url(name)),
            repository: Some(format!(
                "https://github.com/conan-io/conan-center-index/tree/master/recipes/{name}"
            )),
            ..Default::default()
        })
    }
    fn web_url(&self, name: &str) -> String {
        format!("https://conan.io/center/recipes/{name}")
    }
}

// ---- OSV.dev -----------------------------------------------------------------------

/// The advisories (ids) for each `(name, version)` of `eco`, in order; `None` for
/// an ecosystem OSV does not cover.
pub fn osv_query(
    http: &Http,
    eco: Eco,
    pkgs: &[(String, String)],
) -> Result<Vec<Vec<String>>, PkgError> {
    let Some(osv) = eco.osv_name() else {
        return Ok(vec![Vec::new(); pkgs.len()]);
    };
    let queries: Vec<Value> = pkgs.iter().map(|(n, v)| serde_json::json!({"package": {"name": n, "ecosystem": osv}, "version": v.trim_start_matches('v')})).collect();
    let body = serde_json::json!({ "queries": queries }).to_string();
    parse_osv(
        &http
            .post_json("https://api.osv.dev/v1/querybatch", &body)?
            .body,
        pkgs.len(),
    )
}

pub fn parse_osv(body: &str, n: usize) -> Result<Vec<Vec<String>>, PkgError> {
    let v = parse_json(body)?;
    let results = v
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| PkgError::Parse("no results".into()))?;
    let mut out: Vec<Vec<String>> = results
        .iter()
        .map(|r| {
            r.get("vulns")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(|x| s(x, "id")).collect())
                .unwrap_or_default()
        })
        .collect();
    out.resize(n, Vec::new());
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    // PKG-26
    fn npm_search_marks_deprecated_packages() {
        let a = parse_npm_search(r#"{"objects":[{"package":{"name":"a","version":"1","deprecated":"use x"}},{"package":{"name":"b","version":"1"},"flags":{"deprecated":true}},{"package":{"name":"c","version":"1"}}]}"#).unwrap();
        assert_eq!(
            a.iter().map(|h| h.deprecated).collect::<Vec<_>>(),
            vec![true, true, false]
        );
    }

    #[test]
    fn invalid_names_make_no_request() {
        let t = FakeTransport::new(&[]);
        let h = t.http();
        assert!(matches!(
            Crates.versions(&h, "a b"),
            Err(PkgError::Status(404))
        ));
        assert!(matches!(
            Vcpkg.versions(&h, "../x"),
            Err(PkgError::Status(404))
        ));
        assert!(matches!(
            PyPI.versions(&h, "x/../../y"),
            Err(PkgError::Status(404))
        ));
        assert!(matches!(
            Npm.versions(&h, "a?b"),
            Err(PkgError::Status(404))
        ));
        assert!(matches!(
            GoProxy.versions(&h, "a/../b"),
            Err(PkgError::Status(404))
        ));
        assert!(t.calls.lock().unwrap().is_empty());
        assert!(valid_name(Eco::Npm, "@scope/pkg.js"));
        assert!(valid_name(Eco::Go, "github.com/Foo/bar"));
    }

    use super::*;
    use crate::http::FakeTransport;

    const CRATES_SEARCH: &str = r#"{"crates":[{"name":"serde","max_version":"1.0.228","max_stable_version":"1.0.228","description":"A serialization framework\n","downloads":9876543},{"name":"serde-x","max_version":"0.2.0-beta","max_stable_version":null,"description":null,"downloads":5}],"meta":{"total":2}}"#;
    const CRATES_INDEX: &str = "{\"name\":\"x\",\"vers\":\"0.9.0\",\"yanked\":false,\"features\":{\"a\":[]}}\n{\"name\":\"x\",\"vers\":\"1.10.0\",\"yanked\":false,\"features\":{\"derive\":[\"dep:y\"],\"std\":[]},\"features2\":{\"alloc\":[]}}\n{\"name\":\"x\",\"vers\":\"1.2.0\",\"yanked\":false}\n{\"name\":\"x\",\"vers\":\"1.11.0\",\"yanked\":true}\n{\"name\":\"x\",\"vers\":\"2.0.0-rc.1\",\"yanked\":false}\n";
    const CRATES_INFO: &str = r#"{"crate":{"name":"x","max_version":"2.0.0-rc.1","max_stable_version":"1.10.0","description":"The x crate","downloads":1234567,"repository":"https://github.com/o/x.git","documentation":null,"homepage":null},"versions":[{"num":"1.10.0","license":"MIT OR Apache-2.0","yanked":false},{"num":"1.11.0","license":"MIT","yanked":true}]}"#;

    #[test]
    fn crates_search_and_details_responses_are_parsed() {
        let s = parse_crates_search(CRATES_SEARCH).unwrap();
        assert_eq!(
            (
                s[0].name.as_str(),
                s[0].version.as_str(),
                s[0].description.as_str(),
                s[0].downloads
            ),
            (
                "serde",
                "1.0.228",
                "A serialization framework",
                Some(9876543)
            )
        );
        assert_eq!(s[1].version, "0.2.0-beta");
        let i = parse_crates_index(CRATES_INDEX);
        let order: Vec<&str> = i.iter().map(|(v, _)| v.version.as_str()).collect();
        assert_eq!(
            order,
            vec!["2.0.0-rc.1", "1.11.0", "1.10.0", "1.2.0", "0.9.0"]
        );
        assert!(i[1].0.yanked);
        assert_eq!(i[2].1, vec!["alloc", "derive", "std"]);
        let d = parse_crates_info(CRATES_INFO, None).unwrap();
        assert_eq!(
            (d.version.as_str(), d.license.as_deref(), d.downloads),
            ("1.10.0", Some("MIT OR Apache-2.0"), Some(1234567))
        );
        assert_eq!(d.documentation.as_deref(), Some("https://docs.rs/x/1.10.0"));
        assert_eq!(
            d.changelog.as_deref(),
            Some("https://github.com/o/x/releases")
        );
        assert!(
            parse_crates_info(CRATES_INFO, Some("1.11.0"))
                .unwrap()
                .yanked
        );
        assert_eq!(crates_index_path("syn"), "3/s/syn");
        assert_eq!(crates_index_path("Serde"), "se/rd/serde");
    }

    #[test]
    fn crates_registry_latest_skips_yanked_and_pre() {
        let t = FakeTransport::new(&[("https://index.crates.io/1/x", CRATES_INDEX)]);
        let http = t.http();
        let latest = Crates.latest(&http, "x", None, false).unwrap().unwrap();
        assert_eq!(latest.version, "1.10.0");
        assert_eq!(
            Crates
                .latest(&http, "x", None, true)
                .unwrap()
                .unwrap()
                .version,
            "2.0.0-rc.1"
        );
        assert_eq!(
            Crates
                .latest(&http, "x", Some("0.9"), false)
                .unwrap()
                .unwrap()
                .version,
            "0.9.0"
        );
    }

    const NPM_SEARCH: &str = r#"{"objects":[{"downloads":{"monthly":624896410,"weekly":1},"package":{"name":"react","version":"19.3.1","description":"React is a JavaScript library.","license":"MIT"}}],"total":1}"#;
    const NPM_PACKUMENT: &str = r#"{"name":"left","dist-tags":{"latest":"2.0.0"},"versions":{"1.0.0":{"name":"left"},"1.10.0":{"deprecated":"use right"},"2.0.0":{},"3.0.0-beta.1":{}},"time":{"1.0.0":"2020-01-01T00:00:00Z"}}"#;
    const NPM_VERSION: &str = r#"{"name":"react-dom","version":"19.0.0","description":"DOM renderer","license":"MIT","repository":{"type":"git","url":"git+https://github.com/facebook/react.git"},"homepage":"https://react.dev/","peerDependencies":{"react":"^19.0.0"}}"#;

    #[test]
    fn npm_parsers() {
        let s = parse_npm_search(NPM_SEARCH).unwrap();
        assert_eq!(
            (s[0].name.as_str(), s[0].downloads, s[0].license.as_deref()),
            ("react", Some(624896410), Some("MIT"))
        );
        let v = parse_npm_versions(NPM_PACKUMENT).unwrap();
        assert_eq!(
            v.iter().map(|x| x.version.as_str()).collect::<Vec<_>>(),
            vec!["3.0.0-beta.1", "2.0.0", "1.10.0", "1.0.0"]
        );
        assert_eq!(v[2].deprecated.as_deref(), Some("use right"));
        assert_eq!(v[3].published.as_deref(), Some("2020-01-01T00:00:00Z"));
        let d = parse_npm_details(NPM_VERSION).unwrap();
        assert_eq!(
            d.repository.as_deref(),
            Some("https://github.com/facebook/react")
        );
        assert_eq!(d.peer_deps, vec!["react ^19.0.0"]);
        assert_eq!(npm_path("@types/node"), "@types%2fnode");
    }

    const PYPI_JSON: &str = r#"{"info":{"name":"requests","version":"2.32.3","summary":"Python HTTP for Humans.","license_expression":"Apache-2.0","home_page":null,"project_urls":{"Source":"https://github.com/psf/requests","Documentation":"https://requests.readthedocs.io","Changelog":"https://github.com/psf/requests/blob/main/HISTORY.md"},"provides_extra":["socks","use-chardet-on-py3"]},"releases":{"2.31.0":[{"yanked":false,"upload_time_iso_8601":"2023-05-22T15:12:42Z"}],"2.32.0":[{"yanked":true,"upload_time_iso_8601":"2024-05-20T00:00:00Z"}],"2.32.3":[{"yanked":false,"upload_time_iso_8601":"2024-05-29T00:00:00Z"}],"2.9":[{"yanked":false}],"3.0.0rc1":[{"yanked":false}],"0.1":[]},"urls":[{"yanked":false}]}"#;
    const PYPI_TOP_JSON: &str = r#"{"last_update":"x","rows":[{"download_count":100,"project":"requests"},{"download_count":900,"project":"requests-toolbelt"},{"download_count":50,"project":"grequests"},{"download_count":5000,"project":"boto3"},{"download_count":70,"project":"Typing_Extensions"}]}"#;

    #[test]
    fn pypi_versions_are_parsed_and_search_matches_names() {
        let v = parse_pypi_versions(PYPI_JSON).unwrap();
        assert_eq!(
            v.iter().map(|x| x.version.as_str()).collect::<Vec<_>>(),
            vec!["3.0.0rc1", "2.32.3", "2.32.0", "2.31.0", "2.9"]
        );
        assert!(v[2].yanked && !v[1].yanked);
        let d = parse_pypi_details(PYPI_JSON).unwrap();
        assert_eq!(
            (d.license.as_deref(), d.features.clone()),
            (
                Some("Apache-2.0"),
                vec!["socks".to_string(), "use-chardet-on-py3".to_string()]
            )
        );
        assert_eq!(
            d.repository.as_deref(),
            Some("https://github.com/psf/requests")
        );
        assert_eq!(
            d.documentation.as_deref(),
            Some("https://requests.readthedocs.io")
        );
        let top = parse_pypi_top(PYPI_TOP_JSON).unwrap();
        let names: Vec<String> = search_names(&top, "requests", 10)
            .into_iter()
            .map(|x| x.0)
            .collect();
        assert_eq!(names, vec!["requests", "requests-toolbelt", "grequests"]);
        assert_eq!(
            search_names(&top, "typing-extensions", 10)[0].0,
            "Typing_Extensions"
        );
        assert_eq!(pypi_normalize("Foo__Bar.baz"), "foo-bar-baz");
        let latest = PyPI
            .latest(
                &FakeTransport::new(&[("https://pypi.org/pypi/requests/json", PYPI_JSON)]).http(),
                "Requests",
                None,
                false,
            )
            .unwrap()
            .unwrap();
        assert_eq!(latest.version, "2.32.3");
    }

    #[test]
    fn pypi_search_falls_back_to_exact_lookup() {
        let t = FakeTransport::new(&[
            (PYPI_TOP, PYPI_TOP_JSON),
            (
                "https://pypi.org/pypi/obscure-pkg/json",
                &PYPI_JSON.replace("requests", "obscure-pkg"),
            ),
        ]);
        let hits = PyPI.search(&t.http(), "Obscure_Pkg", 0).unwrap();
        assert_eq!(hits[0].name, "obscure-pkg");
        assert_eq!(hits[0].version, "2.32.3");
        // The list being unreachable leaves exact lookup working.
        let t2 = FakeTransport::new(&[("https://pypi.org/pypi/requests/json", PYPI_JSON)]);
        assert_eq!(
            PyPI.search(&t2.http(), "requests", 0).unwrap()[0].name,
            "requests"
        );
    }

    #[test]
    fn go_proxy_lists_sort_newest_first_and_module_paths_are_escaped() {
        let v = parse_go_list(
            "v1.3.0\nv1.8.1\nv1.10.0\nv2.0.0-rc1\nv0.0.0-20210101000000-abcdef123456\n",
        );
        assert_eq!(v[0].version, "v2.0.0-rc1");
        assert_eq!(v[1].version, "v1.10.0");
        assert_eq!(go_escape("github.com/Azure/go-x"), "github.com/!azure/go-x");
        let t = FakeTransport::new(&[(
            "https://proxy.golang.org/github.com/gorilla/mux/@v/list",
            "v1.8.0\nv1.8.1\nv1.9.0-rc.1\n",
        )]);
        let l = GoProxy
            .latest(&t.http(), "github.com/gorilla/mux", None, false)
            .unwrap()
            .unwrap();
        assert_eq!(l.version, "v1.8.1");
        let t = FakeTransport::new(&[
            ("https://proxy.golang.org/example.com/p/@v/list", ""),
            (
                "https://proxy.golang.org/example.com/p/@latest",
                r#"{"Version":"v0.0.0-20240101000000-abcdef123456","Time":"2024-01-01T00:00:00Z"}"#,
            ),
        ]);
        assert_eq!(
            GoProxy.versions(&t.http(), "example.com/p").unwrap()[0].version,
            "v0.0.0-20240101000000-abcdef123456"
        );
        // Search is exact lookup only.
        assert!(GoProxy.search(&t.http(), "router", 0).unwrap().is_empty());
    }

    #[test]
    fn vcpkg_baseline_and_version_files_are_parsed() {
        let base = r#"{"default":{"zlib":{"baseline":"1.3.2","port-version":2},"zstd":{"baseline":"1.5.7","port-version":0},"fmt":{"baseline":"11.0.2","port-version":0}}}"#;
        let p = parse_vcpkg_baseline(base).unwrap();
        assert_eq!(p[2], ("zstd".to_string(), "1.5.7".to_string()));
        assert_eq!(p[1].1, "1.3.2#2");
        let vers = r#"{"versions":[{"git-tree":"a","version":"1.3.2","port-version":2},{"git-tree":"b","version":"1.3.2","port-version":1},{"git-tree":"c","version-date":"2024-01-02"},{"git-tree":"d","version":"1.3.1"},{"git-tree":"e","version-semver":"1.10.0"}]}"#;
        let v = parse_vcpkg_versions(vers).unwrap();
        assert_eq!(
            v.iter().map(|x| x.version.as_str()).collect::<Vec<_>>(),
            vec!["2024-01-02", "1.10.0", "1.3.2", "1.3.1"]
        );
        let port = r#"{"name":"fmt","version":"11.0.2","description":["Formatting library","for C++"],"license":"MIT","homepage":"https://fmt.dev","features":{"ranges":{"description":"x"},"header-only":{"description":"y"}}}"#;
        let d = parse_vcpkg_port(port).unwrap();
        assert_eq!(
            (d.description.as_str(), d.features.clone()),
            (
                "Formatting library for C++",
                vec!["header-only".to_string(), "ranges".to_string()]
            )
        );
        let t = FakeTransport::new(&[(
            "https://raw.githubusercontent.com/microsoft/vcpkg/master/versions/baseline.json",
            base,
        )]);
        let hits = Vcpkg.search(&t.http(), "z", 0).unwrap();
        assert_eq!(
            hits.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
            vec!["zlib", "zstd"]
        );
        assert_eq!(vcpkg_dir("Zlib"), "z-");
    }

    #[test]
    fn conan_search_results_are_grouped_by_package() {
        let body = r#"{"results":["zlib/1.2.11@_/_","zlib/1.3.1@_/_","zlib/1.3@_/_","zlib/1.2.13@_/_","zstd/1.5.5@_/_"]}"#;
        let r = parse_conan_search(body).unwrap();
        assert_eq!(
            r[0],
            (
                "zlib".to_string(),
                vec![
                    "1.3.1".to_string(),
                    "1.3".to_string(),
                    "1.2.13".to_string(),
                    "1.2.11".to_string()
                ]
            )
        );
        let t = FakeTransport::new(&[
            ("https://center2.conan.io/v2/conans/search?q=zlib", body),
            ("https://center2.conan.io/v2/conans/search?q=z*", body),
        ]);
        let http = t.http();
        assert_eq!(Conan.versions(&http, "zlib").unwrap()[0].version, "1.3.1");
        assert_eq!(Conan.search(&http, "z", 0).unwrap().len(), 2);
        assert_eq!(
            Conan.versions(&http, "nope").unwrap_err(),
            PkgError::Status(404)
        );
    }

    #[test]
    fn osv_batch_answers_map_back_to_the_queried_packages() {
        let body =
            r#"{"results":[{"vulns":[{"id":"GHSA-1","modified":"x"},{"id":"RUSTSEC-2"}]},{}]}"#;
        assert_eq!(
            parse_osv(body, 3).unwrap(),
            vec![
                vec!["GHSA-1".to_string(), "RUSTSEC-2".to_string()],
                vec![],
                vec![]
            ]
        );
        let t = FakeTransport::new(&[("https://api.osv.dev/v1/querybatch", body)]);
        let r = osv_query(
            &t.http(),
            Eco::Crates,
            &[("a".into(), "1.0.0".into()), ("b".into(), "2.0.0".into())],
        )
        .unwrap();
        assert_eq!(r[0].len(), 2);
        // vcpkg and Conan are not covered: nothing is asked.
        assert_eq!(
            osv_query(&t.http(), Eco::Conan, &[("a".into(), "1".into())]).unwrap(),
            vec![Vec::<String>::new()]
        );
    }

    #[test]
    fn package_details_render_as_markdown() {
        let d = Details {
            name: "x".into(),
            version: "1.0.0".into(),
            description: "Does x".into(),
            license: Some("MIT".into()),
            downloads: Some(1_500_000),
            repository: Some("https://r".into()),
            deprecated: Some("use y".into()),
            ..Default::default()
        };
        let m = d.markdown();
        assert!(
            m.contains("**x** 1.0.0")
                && m.contains("Deprecated: use y")
                && m.contains("1.5M")
                && m.contains("[Repository](https://r)")
        );
    }
}
