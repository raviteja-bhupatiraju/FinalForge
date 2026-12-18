//! Package registries, language neutral: what the Add Package dialog, the
//! manifest completion and the "newer version available" hints share.
//!
//! * [`version`]: version ordering and requirement evaluation per ecosystem.
//! * [`http`]: the cached, polite, offline-aware HTTP client.
//! * [`registry`]: one [`Registry`] per ecosystem (crates.io, npm, PyPI, Go
//!   modules, vcpkg, Conan Center) and the OSV.dev vulnerability query.
//! * [`manifest`]: reading dependencies out of manifests, completion spots,
//!   and format-preserving edits (add, update).
//! * [`hints`]: which lines of a manifest get a hint, and what it says.
//! * [`lint`]: errors and warnings inside `Cargo.toml` and `craw.toml`, from the
//!   tables and keys in [`schema`].
//!
//! Nothing here touches the UI; every call may block on the network, so the
//! IDE runs them on worker threads (`crate::par`).

pub mod hints;
pub mod http;
pub mod lint;
#[cfg(test)]
mod live;
pub mod manifest;
pub mod registry;
pub mod schema;
pub mod tool_error;
pub mod version;

pub use http::{Http, HttpConfig, PkgError};

/// A package ecosystem the IDE has a registry and a manifest for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Eco {
    Crates,
    Npm,
    PyPI,
    Go,
    Vcpkg,
    Conan,
}

impl Eco {
    pub const ALL: [Eco; 6] = [
        Eco::Crates,
        Eco::Npm,
        Eco::PyPI,
        Eco::Go,
        Eco::Vcpkg,
        Eco::Conan,
    ];

    /// The language shown in menus.
    pub fn label(self) -> &'static str {
        match self {
            Eco::Crates => "Rust (crates.io)",
            Eco::Npm => "JavaScript / TypeScript (npm)",
            Eco::PyPI => "Python (PyPI)",
            Eco::Go => "Go (modules)",
            Eco::Vcpkg => "C / C++ (vcpkg)",
            Eco::Conan => "C / C++ (Conan Center)",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Eco::Crates => "crates",
            Eco::Npm => "npm",
            Eco::PyPI => "pypi",
            Eco::Go => "go",
            Eco::Vcpkg => "vcpkg",
            Eco::Conan => "conan",
        }
    }

    /// The registry's name for the OSV.dev vulnerability database (`None`: not covered).
    pub fn osv_name(self) -> Option<&'static str> {
        match self {
            Eco::Crates => Some("crates.io"),
            Eco::Npm => Some("npm"),
            Eco::PyPI => Some("PyPI"),
            Eco::Go => Some("Go"),
            Eco::Vcpkg | Eco::Conan => None,
        }
    }
}

/// How well a registry searches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchKind {
    /// The registry has a search API.
    Full,
    /// Names are searched in a downloaded list (PyPI's most downloaded
    /// projects, vcpkg's ports); a name outside the list is found by exact lookup.
    Names,
    /// No search exists: the exact name is looked up (Go modules).
    Exact,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PackageHit {
    pub name: String,
    pub version: String,
    pub description: String,
    pub downloads: Option<u64>,
    pub license: Option<String>,
    pub deprecated: bool,
    pub yanked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionInfo {
    pub version: String,
    pub yanked: bool,
    pub deprecated: Option<String>,
    /// ISO date when the registry says.
    pub published: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub name: String,
    pub version: String,
    pub description: String,
    pub license: Option<String>,
    pub repository: Option<String>,
    pub homepage: Option<String>,
    pub documentation: Option<String>,
    pub changelog: Option<String>,
    pub downloads: Option<u64>,
    pub yanked: bool,
    pub deprecated: Option<String>,
    /// Cargo features, Python extras, vcpkg features.
    pub features: Vec<String>,
    /// npm peer dependencies.
    pub peer_deps: Vec<String>,
}

impl Details {
    /// Markdown for a hover or a completion popup.
    pub fn markdown(&self) -> String {
        let mut s = format!("**{}** {}\n\n", self.name, self.version);
        if let Some(d) = &self.deprecated {
            s.push_str(&format!("_Deprecated: {d}_\n\n"));
        }
        if self.yanked {
            s.push_str("_This version was yanked._\n\n");
        }
        if !self.description.is_empty() {
            s.push_str(&self.description);
            s.push_str("\n\n");
        }
        let mut facts = Vec::new();
        if let Some(l) = &self.license {
            facts.push(format!("License: {l}"));
        }
        if let Some(d) = self.downloads {
            facts.push(format!("Downloads: {}", format_count(d)));
        }
        if !facts.is_empty() {
            s.push_str(&facts.join(" · "));
            s.push_str("\n\n");
        }
        let links: Vec<String> = [
            ("Repository", &self.repository),
            ("Documentation", &self.documentation),
            ("Homepage", &self.homepage),
            ("Changelog", &self.changelog),
        ]
        .into_iter()
        .filter_map(|(n, u)| {
            u.as_ref()
                .filter(|u| !u.is_empty())
                .map(|u| format!("[{n}]({u})"))
        })
        .collect();
        if !links.is_empty() {
            s.push_str(&links.join(" · "));
        }
        s.trim_end().to_string()
    }
}

/// `1.2M`, `34k`.
pub fn format_count(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.0}k", n as f64 / 1e3),
        1_000_000..=999_999_999 => format!("{:.1}M", n as f64 / 1e6),
        _ => format!("{:.1}B", n as f64 / 1e9),
    }
}

/// One package registry.
pub trait Registry: Send + Sync {
    fn eco(&self) -> Eco;
    fn search_kind(&self) -> SearchKind;
    /// Packages matching `query` (`page` from 0).
    fn search(&self, http: &Http, query: &str, page: usize) -> Result<Vec<PackageHit>, PkgError>;
    /// Every version, newest first.
    fn versions(&self, http: &Http, name: &str) -> Result<Vec<VersionInfo>, PkgError>;
    /// The newest version that is not yanked and (unless `prerelease`) not a
    /// pre-release, and that satisfies `constraint` when given.
    fn latest(
        &self,
        http: &Http,
        name: &str,
        constraint: Option<&str>,
        prerelease: bool,
    ) -> Result<Option<VersionInfo>, PkgError> {
        let all = self.versions(http, name)?;
        Ok(newest(self.eco(), &all, prerelease, |v| {
            constraint.is_none_or(|c| version::satisfies(self.eco(), c, v).unwrap_or(true))
        })
        .cloned())
    }
    /// What the registry says about `name` at `version` (`None`: the newest).
    fn details(&self, http: &Http, name: &str, version: Option<&str>) -> Result<Details, PkgError>;
    /// The page of the package at the registry (for "open in browser").
    fn web_url(&self, name: &str) -> String;
}

/// The newest of `versions` that is usable: not yanked, not a pre-release
/// unless asked, and passing `filter`.
pub fn newest(
    eco: Eco,
    versions: &[VersionInfo],
    prerelease: bool,
    filter: impl Fn(&str) -> bool,
) -> Option<&VersionInfo> {
    versions
        .iter()
        .filter(|v| {
            !v.yanked
                && (prerelease || !version::is_prerelease(eco, &v.version))
                && filter(&v.version)
        })
        .max_by(|a, b| version::compare(eco, &a.version, &b.version))
}

pub fn registry(eco: Eco) -> Box<dyn Registry> {
    match eco {
        Eco::Crates => Box::new(registry::Crates),
        Eco::Npm => Box::new(registry::Npm),
        Eco::PyPI => Box::new(registry::PyPI),
        Eco::Go => Box::new(registry::GoProxy),
        Eco::Vcpkg => Box::new(registry::Vcpkg),
        Eco::Conan => Box::new(registry::Conan),
    }
}
