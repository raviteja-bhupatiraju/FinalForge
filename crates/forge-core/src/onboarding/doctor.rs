//! The environment check (Help > Check Environment): what is installed,
//! which version, and what to do about what is not.
//!
//! The checks are data ([`SPECS`]); finding a program is the [`Env`]'s
//! job, so the verdicts are tested with a stand-in and the IDE gives the
//! real one (it knows the paths of Tools > Options > Languages).

use std::path::PathBuf;

/// What to do about a missing or broken tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    /// Install it with the IDE's recipe (`lang::install::recipe(key)`),
    /// after showing the commands.
    Recipe(&'static str),
    /// Open its download page.
    Page(&'static str),
    /// Nothing to run: the text says what to do.
    None,
}

/// One check.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Its key (`rust-analyzer`).
    pub id: &'static str,
    pub name: &'static str,
    /// What the IDE uses it for.
    pub purpose: &'static str,
    /// The programs, the first found counts (`python3`, then `python`).
    pub programs: &'static [&'static str],
    /// The arguments that print its version.
    pub version_args: &'static [&'static str],
    /// A tool the IDE works without (Docker, ssh): missing is a note, not a problem.
    pub optional: bool,
    /// Checked only when this one is found (rust-analyzer needs rustc).
    pub needs: Option<&'static str>,
    pub fix: Fix,
    /// What to do when it is missing.
    pub hint: &'static str,
}

pub const SPECS: &[Spec] = &[
    Spec {
        id: "rustc",
        name: "Rust compiler (rustc)",
        purpose: "builds Rust programs and Final Forge's own forms",
        programs: &["rustc"],
        version_args: &["--version"],
        optional: false,
        needs: None,
        fix: Fix::Recipe("rust"),
        hint: "Install Rust with rustup (https://rustup.rs).",
    },
    Spec {
        id: "cargo",
        name: "Cargo",
        purpose: "Rust's build tool and package manager: Run, Build and Dependencies use it",
        programs: &["cargo"],
        version_args: &["--version"],
        optional: false,
        needs: None,
        fix: Fix::Recipe("rust"),
        hint: "Cargo comes with Rust: install it with rustup (https://rustup.rs).",
    },
    Spec {
        id: "rust-analyzer",
        name: "rust-analyzer",
        purpose: "Rust completion, diagnostics, go to definition and refactorings",
        programs: &["rust-analyzer"],
        version_args: &["--version"],
        optional: false,
        needs: Some("rustc"),
        fix: Fix::Recipe("rust-analyzer"),
        hint: "Run: rustup component add rust-analyzer",
    },
    Spec {
        id: "nim",
        name: "Nim",
        purpose: "builds and runs Nim programs",
        programs: &["nim"],
        version_args: &["--version"],
        optional: true,
        needs: None,
        fix: Fix::Recipe("nim"),
        hint: "Install Nim (https://nim-lang.org/install.html). Nim also needs a C compiler: Tools > Install C Compiler for Nim.",
    },
    Spec {
        id: "zig",
        name: "Zig",
        purpose: "builds and runs Zig programs (and is a C compiler)",
        programs: &["zig"],
        version_args: &["version"],
        optional: true,
        needs: None,
        fix: Fix::Recipe("zig"),
        hint: "Install Zig (https://ziglang.org/download/).",
    },
    Spec {
        id: "python",
        name: "Python",
        purpose: "runs Python programs and the Python tools",
        programs: &["python3", "python"],
        version_args: &["--version"],
        optional: true,
        needs: None,
        fix: Fix::Page("https://www.python.org/downloads/"),
        hint: "Install Python (https://www.python.org/downloads/) or uv (https://docs.astral.sh/uv/).",
    },
    Spec {
        id: "craw",
        name: "Craw",
        purpose: "builds, runs and debugs Craw programs",
        programs: &["craw"],
        version_args: &["--version"],
        optional: true,
        needs: None,
        fix: Fix::Recipe("craw"),
        hint: "Install the Craw tools: cargo install --git https://github.com/raviteja-bhupatiraju/Craw --locked",
    },
    Spec {
        id: "craw-ui",
        name: "Craw UI runtime (CCL C library)",
        purpose: "the window library Craw programs that `import ui` load; F9 and the interpreter point them at it (CRAW_CCL_LIB)",
        programs: &["ccl"],
        version_args: &[],
        optional: true,
        needs: Some("craw"),
        fix: Fix::None,
        hint: "Put CCL's C library (ccl.dll, libccl.so) in the craw folder beside the Craw tools, or set CRAW_CCL_LIB to it; the Windows installer ships it. Without it, Craw programs that import ui stop with a UIError listing the places looked at.",
    },
    Spec {
        id: "go",
        name: "Go",
        purpose: "builds, runs, tests and debugs Go programs",
        programs: &["go"],
        version_args: &["version"],
        optional: true,
        needs: None,
        fix: Fix::Recipe("go"),
        hint: "Install Go (https://go.dev/dl).",
    },
    Spec {
        id: "gopls",
        name: "gopls",
        purpose: "Go completion, diagnostics, go to definition and refactorings",
        programs: &["gopls"],
        version_args: &["version"],
        optional: true,
        needs: Some("go"),
        fix: Fix::Recipe("gopls"),
        hint: "Run: go install golang.org/x/tools/gopls@latest",
    },
    Spec {
        id: "dlv",
        name: "Delve (dlv)",
        purpose: "debugs Go programs",
        programs: &["dlv"],
        version_args: &["version"],
        optional: true,
        needs: Some("go"),
        fix: Fix::Recipe("dlv"),
        hint: "Run: go install github.com/go-delve/delve/cmd/dlv@latest",
    },
    Spec {
        id: "ghc",
        name: "GHC (Haskell compiler)",
        purpose: "builds Haskell programs",
        programs: &["ghc"],
        version_args: &["--numeric-version"],
        optional: true,
        needs: None,
        fix: Fix::Recipe("haskell"),
        hint: "Install Haskell with ghcup (https://www.haskell.org/ghcup/).",
    },
    Spec {
        id: "cabal",
        name: "cabal",
        purpose: "Haskell's build tool and package manager: Run, Build and the tests use it",
        programs: &["cabal"],
        version_args: &["--numeric-version"],
        optional: true,
        needs: Some("ghc"),
        fix: Fix::Recipe("haskell"),
        hint: "cabal comes with ghcup (https://www.haskell.org/ghcup/).",
    },
    Spec {
        id: "haskell-language-server",
        name: "haskell-language-server",
        purpose: "Haskell completion, types, diagnostics and refactorings",
        programs: &["haskell-language-server-wrapper"],
        version_args: &["--numeric-version"],
        optional: true,
        needs: Some("ghc"),
        fix: Fix::Recipe("hls"),
        hint: "Run: ghcup install hls",
    },
    Spec {
        id: "git",
        name: "Git",
        purpose: "Source Control: status, diff, commit, history and branches",
        programs: &["git"],
        version_args: &["--version"],
        optional: false,
        needs: None,
        fix: Fix::Page("https://git-scm.com/downloads"),
        hint: "Install Git (https://git-scm.com/downloads).",
    },
    Spec {
        id: "docker",
        name: "Docker",
        purpose: "development containers and database servers for the SQL tools",
        programs: &["docker"],
        version_args: &["--version"],
        optional: true,
        needs: None,
        fix: Fix::Page("https://docs.docker.com/get-docker/"),
        hint: "Install Docker only if you use containers (https://docs.docker.com/get-docker/).",
    },
    Spec {
        id: "ssh",
        name: "ssh",
        purpose: "remote development and the SSH tunnel of a database connection",
        programs: &["ssh"],
        version_args: &["-V"],
        optional: true,
        needs: None,
        fix: Fix::None,
        hint: "Windows: Settings > Apps > Optional features > OpenSSH Client. Linux/macOS: install openssh-client.",
    },
];

/// How a check came out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Found {
        path: PathBuf,
        version: String,
    },
    /// There, but it does not work (rustup's rust-analyzer proxy without the component).
    Broken {
        path: PathBuf,
        why: String,
    },
    Missing,
    /// Not checked: what it needs is missing.
    Skipped,
}

/// A check and its result.
#[derive(Clone, Debug)]
pub struct Finding {
    pub spec: &'static Spec,
    pub state: State,
}

impl Finding {
    /// A problem to fix (not a note about an optional tool).
    pub fn is_problem(&self) -> bool {
        match self.state {
            State::Found { .. } | State::Skipped => false,
            State::Broken { .. } => true,
            State::Missing => !self.spec.optional,
        }
    }

    /// What the fix button does for this result: Nim that is there but has
    /// no C compiler needs the compiler, not Nim again.
    pub fn fix(&self) -> Fix {
        match (self.spec.id, &self.state) {
            ("nim", State::Broken { .. }) => Fix::Recipe("nim-cc"),
            _ => self.spec.fix,
        }
    }

    /// Whether the fix button does something.
    pub fn fixable(&self) -> bool {
        !matches!(self.state, State::Found { .. } | State::Skipped) && self.fix() != Fix::None
    }

    /// The one line shown: the version, or what is wrong.
    pub fn line(&self) -> String {
        match &self.state {
            State::Found { version, path } => format!(
                "{}: {}",
                self.spec.name,
                if version.is_empty() {
                    path.display().to_string()
                } else {
                    version.clone()
                }
            ),
            State::Broken { why, .. } => {
                format!("{}: found but does not work ({why})", self.spec.name)
            }
            State::Missing if self.spec.optional => {
                format!("{}: not installed (optional)", self.spec.name)
            }
            State::Missing => format!("{}: not installed", self.spec.name),
            State::Skipped => format!(
                "{}: not checked ({} is missing)",
                self.spec.name,
                self.spec.needs.unwrap_or("a tool it needs")
            ),
        }
    }

    /// The second line: what it is for, or what to do.
    pub fn detail(&self) -> String {
        match &self.state {
            State::Found { path, .. } => format!("{} - {}", self.spec.purpose, path.display()),
            State::Broken { .. } | State::Missing => {
                let hint = self.spec.hint.trim_end();
                let hint = if hint.ends_with(['.', ')']) {
                    hint.to_string()
                } else {
                    format!("{hint}.")
                };
                if self.spec.optional {
                    hint
                } else {
                    format!("{hint} Needed for: {}.", self.spec.purpose)
                }
            }
            State::Skipped => String::new(),
        }
    }
}

/// How the checks find programs.
pub trait Env {
    /// The first of `spec.programs` found (the paths of Tools > Options first).
    fn locate(&self, spec: &Spec) -> Option<PathBuf>;
    /// What `spec`'s program at `path` prints for its version (a line).
    fn version(&self, spec: &Spec, path: &std::path::Path) -> Option<String>;
    /// Why the program at `path` does not work, if it does not.
    fn problem(&self, _spec: &Spec, _path: &std::path::Path) -> Option<String> {
        None
    }
}

/// Runs every check.
pub fn check(env: &dyn Env) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    for spec in SPECS {
        let needed_missing = spec.needs.is_some_and(|n| {
            out.iter()
                .any(|f| f.spec.id == n && !matches!(f.state, State::Found { .. }))
        });
        let state = if needed_missing {
            State::Skipped
        } else {
            match env.locate(spec) {
                None => State::Missing,
                Some(path) => match env.problem(spec, &path) {
                    Some(why) => State::Broken { path, why },
                    None => {
                        let version = env
                            .version(spec, &path)
                            .map(|v| clean_version(&v))
                            .unwrap_or_default();
                        State::Found { path, version }
                    }
                },
            }
        };
        out.push(Finding { spec, state });
    }
    out
}

/// A version line without the noise (`ssh -V` writes `OpenSSH_9.6p1, OpenSSL ...`).
fn clean_version(v: &str) -> String {
    v.lines()
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(100)
        .collect()
}

/// The summary: `8 of 10 checks passed` and what is left.
pub fn summary(findings: &[Finding]) -> String {
    let problems = findings.iter().filter(|f| f.is_problem()).count();
    let notes = findings
        .iter()
        .filter(|f| matches!(f.state, State::Missing) && f.spec.optional)
        .count();
    match (problems, notes) {
        (0, 0) => "Everything is installed.".to_string(),
        (0, n) => format!(
            "Everything the IDE needs is installed; {n} optional tool{} not installed.",
            if n == 1 { " is" } else { "s are" }
        ),
        (p, _) => format!("{p} tool{} to fix.", if p == 1 { "" } else { "s" }),
    }
}

/// The report as text (copied to the clipboard, pasted in an issue).
pub fn report_text(findings: &[Finding]) -> String {
    let mut s = String::from("Final Forge environment\n");
    for f in findings {
        let mark = match f.state {
            State::Found { .. } => "ok     ",
            State::Broken { .. } => "BROKEN ",
            State::Missing if f.spec.optional => "absent ",
            State::Missing => "MISSING",
            State::Skipped => "skipped",
        };
        s.push_str(&format!("[{mark}] {}\n", f.line()));
        if f.is_problem() {
            s.push_str(&format!("          -> {}\n", f.spec.hint));
        }
    }
    s.push_str(&format!("{}\n", summary(findings)));
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    struct Fake(Vec<&'static str>, Vec<&'static str>);
    impl Env for Fake {
        fn locate(&self, spec: &Spec) -> Option<PathBuf> {
            self.0
                .contains(&spec.id)
                .then(|| PathBuf::from(format!("/usr/bin/{}", spec.programs[0])))
        }
        fn version(&self, spec: &Spec, _: &Path) -> Option<String> {
            Some(format!("{} 1.0\nsecond line", spec.programs[0]))
        }
        fn problem(&self, spec: &Spec, _: &Path) -> Option<String> {
            self.1
                .contains(&spec.id)
                .then(|| "component missing".to_string())
        }
    }

    #[test]
    fn every_tool_of_the_brief_is_checked() {
        for id in [
            "rustc",
            "rust-analyzer",
            "nim",
            "zig",
            "python",
            "git",
            "docker",
            "ssh",
            "craw",
            "go",
            "gopls",
            "dlv",
        ] {
            assert!(SPECS.iter().any(|s| s.id == id), "{id}");
        }
    }

    #[test]
    fn found_missing_broken_and_skipped() {
        let all: Vec<&str> = SPECS.iter().map(|s| s.id).collect();
        let f = check(&Fake(all.clone(), vec![]));
        assert!(f.iter().all(|x| !x.is_problem()));
        assert_eq!(summary(&f), "Everything is installed.");
        assert_eq!(
            f[0].line(),
            "Rust compiler (rustc): rustc 1.0",
            "first line of the version only"
        );

        // No rustc: rust-analyzer is not checked; rustc and cargo are the problems.
        let rest: Vec<&str> = all
            .iter()
            .copied()
            .filter(|i| !["rustc", "rust-analyzer"].contains(i))
            .collect();
        let f = check(&Fake(rest, vec![]));
        let by = |id: &str| f.iter().find(|x| x.spec.id == id).unwrap();
        assert_eq!(by("rustc").state, State::Missing);
        assert_eq!(by("rust-analyzer").state, State::Skipped);
        assert!(by("rustc").is_problem() && by("rustc").fixable());
        assert!(!by("rust-analyzer").is_problem());

        // The rustup proxy without the component.
        let f = check(&Fake(all.clone(), vec!["rust-analyzer"]));
        let ra = f.iter().find(|x| x.spec.id == "rust-analyzer").unwrap();
        assert!(matches!(ra.state, State::Broken { .. }) && ra.is_problem() && ra.fixable());
        assert_eq!(ra.spec.fix, Fix::Recipe("rust-analyzer"));
        assert!(report_text(&f).contains("[BROKEN ]"));
        assert_eq!(
            ra.detail(),
            "Run: rustup component add rust-analyzer. Needed for: Rust completion, diagnostics, go to definition and refactorings.",
            "a hint without a full stop gets one"
        );

        // Optional tools missing are notes.
        let f = check(&Fake(
            vec!["rustc", "cargo", "rust-analyzer", "git"],
            vec![],
        ));
        assert!(f.iter().all(|x| !x.is_problem()));
        assert!(
            summary(&f).starts_with(
                "Everything the IDE needs is installed; 8 optional tools are not installed"
            ),
            "{}",
            summary(&f)
        );
        let none = check(&Fake(vec![], vec![]));
        assert_eq!(
            summary(&none),
            "3 tools to fix.",
            "rustc, cargo and git; the skipped rust-analyzer is not counted"
        );
    }

    #[test]
    fn nim_without_a_c_compiler_is_fixed_by_the_compiler() {
        let all: Vec<&str> = SPECS.iter().map(|s| s.id).collect();
        let f = check(&Fake(all, vec!["nim"]));
        let nim = f.iter().find(|x| x.spec.id == "nim").unwrap();
        assert_eq!(nim.fix(), Fix::Recipe("nim-cc"));
        assert!(
            nim.is_problem(),
            "found but broken is a problem even though Nim is optional"
        );
    }

    #[test]
    fn ssh_has_no_automatic_fix() {
        let f = check(&Fake(vec![], vec![]));
        let ssh = f.iter().find(|x| x.spec.id == "ssh").unwrap();
        assert!(!ssh.fixable());
    }
}
