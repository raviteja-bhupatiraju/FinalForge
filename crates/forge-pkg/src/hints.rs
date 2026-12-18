//! The hint model: for each dependency of a manifest, whether a newer version
//! exists that its requirement does not already allow, and what to say and
//! offer.  Pure: the registry answers come in as [`PkgInfo`].

use std::collections::HashMap;

use super::manifest::Dep;
use super::version::{self, Bump};
use super::{Eco, VersionInfo, newest};

/// What a registry said about one package.
#[derive(Clone, Debug, Default)]
pub struct PkgInfo {
    pub versions: Vec<VersionInfo>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Opts {
    pub prerelease: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HintKind {
    /// Newer, patch or minor: compatible by the ecosystem's convention.
    Update,
    /// Newer, and breaking by convention.
    Major,
    /// The lock file holds an older version than the requirement allows.
    LockCanUpdate,
    /// Only pre-releases are newer than what is declared (or exist).
    PreReleaseOnly,
    Deprecated,
    Yanked,
    Vulnerable,
}

/// A change a hint offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub title: String,
    /// The requirement text to write over the dependency's.
    pub new_req: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub dep: Dep,
    pub kind: HintKind,
    /// The newest version (what a plain update goes to).
    pub latest: Option<String>,
    /// The newest version that is not a breaking step, when that is not `latest`.
    pub compatible: Option<String>,
    /// The text at the end of the line.
    pub text: String,
    /// Markdown for the hover.
    pub tooltip: String,
    /// Update actions, the preferred first.
    pub actions: Vec<Action>,
}

impl Hint {
    /// Whether the hint offers an update.
    pub fn updates(&self) -> bool {
        !self.actions.is_empty()
    }
}

/// Packages in `Cargo.lock` / `go.sum`-like sources: name -> highest version.
pub fn parse_cargo_lock(text: &str) -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    let (mut name, mut ver) = (None::<String>, None::<String>);
    let mut flush = |name: &mut Option<String>, ver: &mut Option<String>| {
        if let (Some(n), Some(v)) = (name.take(), ver.take()) {
            let e = out.entry(n).or_insert_with(|| v.clone());
            if version::compare(Eco::Crates, &v, e) == std::cmp::Ordering::Greater {
                *e = v;
            }
        }
    };
    for l in text.lines() {
        if l.starts_with("[[package]]") {
            flush(&mut name, &mut ver);
        } else if let Some(v) = l.strip_prefix("name = ") {
            name = Some(v.trim_matches('"').to_string());
        } else if let Some(v) = l.strip_prefix("version = ") {
            ver = Some(v.trim_matches('"').to_string());
        }
    }
    flush(&mut name, &mut ver);
    out
}

fn short(s: &str, n: usize) -> String {
    let s = s.lines().next().unwrap_or("");
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(n).collect::<String>())
    }
}

/// The hints for `deps`.  `vulns` maps (name, version) to advisory ids (empty: not checked),
/// `locked` maps a name to its locked version (Cargo.lock).
pub fn compute(
    eco: Eco,
    deps: &[Dep],
    infos: &HashMap<String, PkgInfo>,
    vulns: &HashMap<(String, String), Vec<String>>,
    locked: &HashMap<String, String>,
    opts: Opts,
) -> Vec<Hint> {
    let mut out = Vec::new();
    for d in deps {
        if d.indirect || d.req.trim().is_empty() {
            continue;
        }
        let Some(info) = infos.get(&d.name) else {
            continue;
        };
        if info.versions.is_empty() {
            continue;
        }
        // A requirement this does not understand (a git URL, a tag, a path) gets nothing.
        let probe = info.versions[0].version.clone();
        if !d.floor && eco != Eco::Go && version::satisfies(eco, &d.req, &probe).is_none() {
            continue;
        }
        let base = version::req_base(eco, &d.req);
        let latest =
            newest(eco, &info.versions, opts.prerelease, |_| true).map(|v| v.version.clone());
        let cmp = |a: &str, b: &str| version::compare(eco, a, b);
        // The version in hand: the one pinned, or for a range the newest it resolves to.
        let resolved = resolved_version(eco, d, &info.versions, opts.prerelease);
        let own = resolved.as_deref().and_then(|b| {
            info.versions
                .iter()
                .find(|v| cmp(&v.version, b) == std::cmp::Ordering::Equal)
        });

        let mut kind = None;
        let mut text = String::new();
        let mut tip = String::new();
        let mut actions = Vec::new();
        let mut compatible = None;

        // The update, when the requirement does not already allow the newest.
        let outdated = match (&latest, &base) {
            (Some(l), b) => {
                let allowed = if d.floor || eco == Eco::Go {
                    b.as_deref()
                        .is_some_and(|b| cmp(b, l) != std::cmp::Ordering::Less)
                } else {
                    version::satisfies(eco, &d.req, l).unwrap_or(true)
                };
                !allowed
                    && b.as_deref()
                        .is_none_or(|b| cmp(b, l) == std::cmp::Ordering::Less)
            }
            _ => false,
        };
        if let (true, Some(l)) = (outdated, &latest) {
            let step = base
                .as_deref()
                .map(|b| version::bump(eco, b, l))
                .unwrap_or(Bump::Major);
            // The newest step that is not breaking, when it is not the newest.
            compatible = base.as_deref().and_then(|b| {
                newest(eco, &info.versions, opts.prerelease, |v| {
                    cmp(v, b) == std::cmp::Ordering::Greater
                        && version::bump(eco, b, v) < Bump::Major
                        && (d.floor
                            || eco == Eco::Go
                            || version::satisfies(eco, &d.req, v) != Some(true))
                })
                .map(|v| v.version.clone())
                .filter(|v| v != l)
            });
            // With a compatible step on offer, the hint leads with it (green); the major one is the second choice.
            kind = Some(if step == Bump::Major && compatible.is_none() {
                HintKind::Major
            } else {
                HintKind::Update
            });
            text = format!("\u{2192} {l} available");
            if let Some(c) = &compatible {
                text = format!("\u{2192} {c} available \u{00B7} {l} is a major update");
                actions.push(Action {
                    title: format!("Update {} to {c} (compatible)", d.name),
                    new_req: version::rewrite_req(eco, &d.req, c),
                });
            }
            actions.push(Action {
                title: format!(
                    "Update {} to {l}{}",
                    d.name,
                    if step == Bump::Major { " (major)" } else { "" }
                ),
                new_req: version::rewrite_req(eco, &d.req, l),
            });
            tip = format!(
                "**{}** {} \u{2192} **{l}**",
                d.name,
                base.as_deref().unwrap_or(&d.req)
            );
            if step == Bump::Major {
                tip.push_str("\n\nBreaking: a new major version (or a new minor of 0.x). Read the changelog before updating.");
            } else {
                tip.push_str(
                    "\n\nCompatible by the ecosystem's convention (a minor or patch step).",
                );
            }
        } else if latest.is_none() {
            // Everything newer is a pre-release.
            if let Some(pre) = newest(eco, &info.versions, true, |_| true).filter(|v| {
                base.as_deref()
                    .is_none_or(|b| cmp(&v.version, b) == std::cmp::Ordering::Greater)
            }) {
                kind = Some(HintKind::PreReleaseOnly);
                text = format!("pre-release only: {}", pre.version);
                tip = format!(
                    "**{}** has only pre-releases newer than what is declared ({}).",
                    d.name, pre.version
                );
            }
        } else if eco == Eco::Crates
            && let (Some(l), Some(lk)) = (&latest, locked.get(&d.name))
            && cmp(lk, l) == std::cmp::Ordering::Less
            && version::satisfies(eco, &d.req, l) == Some(true)
        {
            kind = Some(HintKind::LockCanUpdate);
            text = format!("lock {lk}, {l} allowed (cargo update -p {})", d.name);
            tip = format!(
                "Cargo.lock holds **{lk}**; the requirement `{}` allows **{l}**. `cargo update -p {}` takes it.",
                d.req, d.name
            );
        }

        // The version in hand: yanked, deprecated, vulnerable.
        let mut warn = None;
        if let Some(b) = &resolved
            && let Some(ids) = vulns
                .get(&(d.name.clone(), b.clone()))
                .filter(|v| !v.is_empty())
        {
            warn = Some((
                HintKind::Vulnerable,
                format!(
                    "\u{26A0} {} known {} ({})",
                    ids.len(),
                    if ids.len() == 1 {
                        "vulnerability"
                    } else {
                        "vulnerabilities"
                    },
                    ids.iter().take(2).cloned().collect::<Vec<_>>().join(", ")
                ),
                format!(
                    "**{}** {b} has known advisories: {}. See https://osv.dev/",
                    d.name,
                    ids.join(", ")
                ),
            ));
        }
        if warn.is_none() {
            if let Some(o) = own.filter(|o| o.yanked) {
                warn = Some((
                    HintKind::Yanked,
                    format!("\u{2298} {} was yanked", o.version),
                    format!(
                        "**{}** {} was yanked by its author; a lock file may still hold it, new resolves avoid it.",
                        d.name, o.version
                    ),
                ));
            } else if let Some(dep_note) = own.and_then(|o| o.deprecated.clone()) {
                warn = Some((
                    HintKind::Deprecated,
                    format!("\u{26A0} deprecated: {}", short(&dep_note, 50)),
                    format!("**{}** is deprecated: {dep_note}", d.name),
                ));
            }
        }
        if let Some((k, w, t)) = warn {
            text = if text.is_empty() {
                w
            } else {
                format!("{w} \u{00B7} {text}")
            };
            tip = if tip.is_empty() {
                t
            } else {
                format!("{t}\n\n{tip}")
            };
            kind = Some(k.max(kind.unwrap_or(k)));
        }
        let Some(kind) = kind else { continue };
        out.push(Hint {
            dep: d.clone(),
            kind,
            latest: latest.clone(),
            compatible,
            text,
            tooltip: tip,
            actions,
        });
    }
    out
}

/// The version a dependency resolves to: the one pinned, or for a range the newest it allows.
pub fn resolved_version(
    eco: Eco,
    d: &Dep,
    versions: &[VersionInfo],
    prerelease: bool,
) -> Option<String> {
    if d.floor || eco == Eco::Go || is_exact(eco, &d.req) {
        version::req_base(eco, &d.req)
    } else {
        newest(eco, versions, prerelease, |v| {
            version::satisfies(eco, &d.req, v) == Some(true)
        })
        .map(|v| v.version.clone())
    }
}

/// Whether `req` names one version exactly (`=1.2.3`, `==1.2.3`, npm's `1.2.3`, a Conan reference).
pub fn is_exact(eco: Eco, req: &str) -> bool {
    let r = req.trim();
    let digits = r.trim_start_matches(['=', 'v']);
    let full = digits.split('.').count() >= 3
        && digits
            .split('.')
            .all(|p| p.chars().next().is_some_and(|c| c.is_ascii_digit()));
    let op = r.starts_with('=');
    full && (op || matches!(eco, Eco::Npm | Eco::Conan | Eco::Vcpkg))
        && !r.contains(['^', '~', '<', '>', ' ', ',', '|', '*'])
}

/// The color class of a hint: `0` dim, `1` green, `2` amber, `3` red.
pub fn tone(kind: HintKind) -> u8 {
    match kind {
        HintKind::Update => 1,
        HintKind::Major | HintKind::PreReleaseOnly | HintKind::Deprecated => 2,
        HintKind::Yanked | HintKind::Vulnerable => 3,
        HintKind::LockCanUpdate => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{ManifestKind, parse};

    fn info(vers: &[&str]) -> PkgInfo {
        PkgInfo {
            versions: vers
                .iter()
                .map(|v| VersionInfo {
                    version: v.to_string(),
                    ..Default::default()
                })
                .collect(),
        }
    }

    fn hints(kind: ManifestKind, text: &str, infos: &[(&str, PkgInfo)], opts: Opts) -> Vec<Hint> {
        let deps = parse(kind, text);
        let map: HashMap<String, PkgInfo> = infos
            .iter()
            .map(|(n, i)| (n.to_string(), i.clone()))
            .collect();
        compute(
            kind.eco(),
            &deps,
            &map,
            &HashMap::new(),
            &HashMap::new(),
            opts,
        )
    }

    #[test]
    fn cargo_hints_respect_requirements() {
        let toml = "[dependencies]\nserde = \"1.0\"\nregex = \"=1.5.0\"\ntokio = \"0.2\"\nrand = \"0.8\"\nsyn = { git = \"https://x\" }\nold = \"1\"\n";
        let h = hints(
            ManifestKind::CargoToml,
            toml,
            &[
                ("serde", info(&["1.0.0", "1.0.228"])),
                ("regex", info(&["1.5.0", "1.5.4", "1.10.2"])),
                ("tokio", info(&["0.2.25", "0.3.0", "1.40.0"])),
                ("rand", info(&["0.8.0", "0.8.5"])),
                ("old", info(&["1.0.0", "2.0.0-rc.1"])),
            ],
            Opts::default(),
        );
        // serde ^1.0 allows 1.0.228, rand 0.8 allows 0.8.5, old has only a pre-release: nothing for serde and rand.
        let by: Vec<(&str, HintKind, &str)> = h
            .iter()
            .map(|h| (h.dep.name.as_str(), h.kind, h.text.as_str()))
            .collect();
        assert_eq!(by.len(), 2, "{by:?}");
        assert_eq!(by[0].0, "regex");
        assert_eq!(by[0].1, HintKind::Update);
        assert!(by[0].2.contains("1.10.2"));
        assert_eq!(
            by[1],
            ("tokio", HintKind::Major, "\u{2192} 1.40.0 available")
        );
        // The compatible step is offered first for a pin.
        let regex = &h[0];
        assert!(regex.actions.is_empty() || regex.actions.last().unwrap().new_req == "=1.10.2");
        // With pre-releases on, `old` is outdated for real.
        let h2 = hints(
            ManifestKind::CargoToml,
            toml,
            &[("old", info(&["1.0.0", "2.0.0-rc.1"]))],
            Opts { prerelease: true },
        );
        assert_eq!(h2[0].kind, HintKind::Major);
        assert_eq!(h2[0].actions[0].new_req, "2.0.0-rc.1");
    }

    #[test]
    fn compatible_vs_major_actions() {
        let toml = "[dependencies]\nregex = \"=1.5.0\"\n";
        let h = hints(
            ManifestKind::CargoToml,
            toml,
            &[("regex", info(&["1.5.0", "1.9.3", "2.0.1"]))],
            Opts::default(),
        );
        assert_eq!(h.len(), 1);
        assert_eq!(
            h[0].kind,
            HintKind::Update,
            "leads with the compatible step"
        );
        assert_eq!(h[0].compatible.as_deref(), Some("1.9.3"));
        assert_eq!(
            h[0].actions
                .iter()
                .map(|a| a.new_req.as_str())
                .collect::<Vec<_>>(),
            vec!["=1.9.3", "=2.0.1"]
        );
        assert!(h[0].text.contains("1.9.3") && h[0].text.contains("2.0.1 is a major update"));
    }

    #[test]
    fn hints_for_npm_pypi_and_go_manifests_follow_their_ranges() {
        let pj = "{\n  \"dependencies\": {\n    \"react\": \"^18.2.0\",\n    \"lodash\": \"4.17.20\",\n    \"left\": \"github:a/b\"\n  }\n}\n";
        let h = hints(
            ManifestKind::PackageJson,
            pj,
            &[
                ("react", info(&["18.2.0", "18.3.1"])),
                ("lodash", info(&["4.17.20", "4.17.21"])),
                ("left", info(&["1.0.0"])),
            ],
            Opts::default(),
        );
        assert_eq!(
            h.iter()
                .map(|h| (h.dep.name.as_str(), h.kind))
                .collect::<Vec<_>>(),
            vec![("lodash", HintKind::Update)]
        );
        // ^18.2.0 allows 18.3.1 but not 19: that is a hint (major).
        let h = hints(
            ManifestKind::PackageJson,
            pj,
            &[("react", info(&["18.2.0", "18.3.1", "19.0.0"]))],
            Opts::default(),
        );
        assert_eq!(h[0].kind, HintKind::Major);
        assert_eq!(h[0].actions.last().unwrap().new_req, "^19.0.0");

        let py = "requests==2.28.0\nflask>=2.0\nnumpy\nrich~=13.0\n";
        let h = hints(
            ManifestKind::Requirements,
            py,
            &[
                ("requests", info(&["2.28.0", "2.32.3"])),
                ("flask", info(&["2.0.0", "3.1.0"])),
                ("numpy", info(&["2.0.0"])),
                ("rich", info(&["13.0.0", "13.7.1", "14.0.0"])),
            ],
            Opts::default(),
        );
        assert_eq!(
            h.iter()
                .map(|h| (h.dep.name.as_str(), h.kind))
                .collect::<Vec<_>>(),
            vec![("requests", HintKind::Update), ("rich", HintKind::Major)]
        );
        assert_eq!(h[0].actions[0].new_req, "==2.32.3");
        assert_eq!(h[1].actions.last().unwrap().new_req, "~=14.0");

        let go = "module m\n\nrequire (\n\tgithub.com/gorilla/mux v1.8.0\n\tgolang.org/x/text v0.14.0 // indirect\n\tgithub.com/a/b v2.0.0+incompatible\n)\n";
        let h = hints(
            ManifestKind::GoMod,
            go,
            &[
                ("github.com/gorilla/mux", info(&["v1.8.0", "v1.8.1"])),
                ("golang.org/x/text", info(&["v0.14.0", "v0.20.0"])),
                ("github.com/a/b", info(&["v2.0.0+incompatible"])),
            ],
            Opts::default(),
        );
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].actions[0].new_req, "v1.8.1");
        assert_eq!(h[0].dep.line, 3);
    }

    #[test]
    fn yanked_deprecated_and_vulnerable_versions_get_their_own_hint_kinds() {
        let toml = "[dependencies]\na = \"=1.2.3\"\nb = \"=2.0.0\"\n";
        let mut a = info(&["1.2.3", "1.2.4"]);
        a.versions[0].yanked = true;
        let mut b = info(&["2.0.0"]);
        b.versions[0].deprecated = Some("use c instead".into());
        let h = hints(
            ManifestKind::CargoToml,
            toml,
            &[("a", a.clone()), ("b", b.clone())],
            Opts::default(),
        );
        assert_eq!(h[0].kind, HintKind::Yanked);
        assert!(
            h[0].text.contains("yanked") && h[0].text.contains("1.2.4 available"),
            "{}",
            h[0].text
        );
        assert_eq!(h[1].kind, HintKind::Deprecated);
        assert!(h[1].text.contains("use c instead"));
        let deps = parse(ManifestKind::CargoToml, toml);
        let infos: HashMap<String, PkgInfo> = [("a".to_string(), a), ("b".to_string(), b)]
            .into_iter()
            .collect();
        let vulns: HashMap<(String, String), Vec<String>> = [(
            ("b".to_string(), "2.0.0".to_string()),
            vec!["RUSTSEC-2024-1".to_string()],
        )]
        .into_iter()
        .collect();
        let h = compute(
            Eco::Crates,
            &deps,
            &infos,
            &vulns,
            &HashMap::new(),
            Opts::default(),
        );
        assert_eq!(h[1].kind, HintKind::Vulnerable);
        assert!(h[1].text.contains("RUSTSEC-2024-1"));
    }

    #[test]
    fn lock_can_update_is_quiet() {
        let lock = "[[package]]\nname = \"serde\"\nversion = \"1.0.200\"\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.100\"\n\n[[package]]\nname = \"other\"\nversion = \"3.0.0\"\n";
        let locked = parse_cargo_lock(lock);
        assert_eq!(locked["serde"], "1.0.200");
        let deps = parse(ManifestKind::CargoToml, "[dependencies]\nserde = \"1\"\n");
        let infos: HashMap<String, PkgInfo> =
            [("serde".to_string(), info(&["1.0.200", "1.0.228"]))]
                .into_iter()
                .collect();
        let h = compute(
            Eco::Crates,
            &deps,
            &infos,
            &HashMap::new(),
            &locked,
            Opts::default(),
        );
        assert_eq!(h[0].kind, HintKind::LockCanUpdate);
        assert!(!h[0].updates());
        assert_eq!(tone(h[0].kind), 0);
    }

    #[test]
    fn vcpkg_and_conan_manifests_hint_the_latest_version() {
        let v = "{\n  \"dependencies\": [ \"zlib\", { \"name\": \"fmt\", \"version>=\": \"9.1.0\" } ]\n}\n";
        let h = hints(
            ManifestKind::VcpkgJson,
            v,
            &[
                ("zlib", info(&["1.3.1"])),
                ("fmt", info(&["9.1.0", "11.0.2"])),
            ],
            Opts::default(),
        );
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].actions.last().unwrap().new_req, "11.0.2");
        let c = "[requires]\nzlib/1.2.13\nfmt/[>=9 <11]\n";
        let h = hints(
            ManifestKind::ConanTxt,
            c,
            &[
                ("zlib", info(&["1.2.13", "1.3.1"])),
                ("fmt", info(&["9.0.0", "10.2.1", "11.0.2"])),
            ],
            Opts::default(),
        );
        assert_eq!(
            h.iter().map(|h| h.dep.name.as_str()).collect::<Vec<_>>(),
            vec!["zlib", "fmt"]
        );
        assert_eq!(h[0].actions[0].new_req, "1.3.1");
    }
}
