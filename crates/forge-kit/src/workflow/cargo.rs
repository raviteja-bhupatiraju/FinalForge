//! A cargo command with `--message-format=json` as a build step
//! ([`crate::build::BuildStep`]): its compiler messages go to the
//! Messages pane (and Problems), the program it built is caught, and the
//! raw diagnostics are kept for whoever wants their suggestions (Clippy's
//! fixes).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cargo_metadata::Message;

use crate::build::{BuildStep, LineKind, build_message};

/// Which program of a build to catch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Wanted {
    /// The project's own program (its manifest's first binary).
    #[default]
    Main,
    /// A binary target by name.
    Bin(String),
    /// An example by name.
    Example(String),
}

/// What a cargo step found, filled in as it runs.
#[derive(Clone, Default)]
pub struct Caught {
    pub executable: Arc<Mutex<Option<PathBuf>>>,
    pub diagnostics: Arc<Mutex<Vec<(PathBuf, cargo_metadata::diagnostic::Diagnostic)>>>,
}

impl Caught {
    pub fn executable(&self) -> Option<PathBuf> {
        self.executable
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    pub fn take_diagnostics(&self) -> Vec<(PathBuf, cargo_metadata::diagnostic::Diagnostic)> {
        std::mem::take(
            &mut *self
                .diagnostics
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

/// `cargo args` in `dir` as a build step: `args` should include
/// `--message-format=json`.  Diagnostics are kept only when
/// `keep_diagnostics` (Clippy).
pub fn json_step(
    cargo: &Path,
    args: Vec<String>,
    dir: &Path,
    env: Vec<(String, String)>,
    wanted: Wanted,
    caught: &Caught,
    keep_diagnostics: bool,
) -> BuildStep {
    let manifest = dir.join("Cargo.toml");
    let (exe, diags) = (caught.executable.clone(), caught.diagnostics.clone());
    let mut env = env;
    if let Some(path) = crate::toolchain::path_with_cargo_bin()
        && !env.iter().any(|(k, _)| k.eq_ignore_ascii_case("PATH"))
    {
        env.push(("PATH".into(), path.to_string_lossy().into_owned()));
    }
    BuildStep::Run {
        program: cargo.to_path_buf(),
        args,
        dir: dir.to_path_buf(),
        env,
        read: Box::new(move |root, line| {
            let t = line.trim_start();
            if !t.starts_with('{') {
                return LineKind::Status(t.to_string());
            }
            match serde_json::from_str::<Message>(t) {
                Ok(Message::CompilerMessage(m)) => {
                    if keep_diagnostics {
                        diags
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .push((root.to_path_buf(), m.message.clone()));
                    }
                    match build_message(root, &m.message) {
                        Some(b) => LineKind::Message(b),
                        None => LineKind::Skip,
                    }
                }
                Ok(Message::CompilerArtifact(a)) => {
                    if let Some(e) = a.executable {
                        let kinds: Vec<String> =
                            a.target.kind.iter().map(|k| k.to_string()).collect();
                        let ours = crate::lang::same_file(a.manifest_path.as_std_path(), &manifest);
                        let take = match &wanted {
                            Wanted::Main => ours && kinds.iter().any(|k| k == "bin"),
                            Wanted::Bin(n) => {
                                kinds.iter().any(|k| k == "bin") && a.target.name == *n
                            }
                            Wanted::Example(n) => {
                                kinds.iter().any(|k| k == "example") && a.target.name == *n
                            }
                        };
                        let mut slot = exe
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if take && (slot.is_none() || wanted != Wanted::Main) {
                            *slot = Some(e.into_std_path_buf());
                        }
                    }
                    LineKind::Skip
                }
                Ok(_) => LineKind::Skip,
                Err(_) => LineKind::Status(t.to_string()),
            }
        }),
        on_line: None,
    }
}
