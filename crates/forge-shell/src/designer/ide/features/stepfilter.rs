//! Debugger step filters: Step Into does not stay in library code.
//!
//! With **Skip library and std frames** on (Tools > Options > Debugger, or the palette command
//! Debug: Toggle Skipping Library Frames; on by default) a Step Into that stops in a frame
//! whose source is outside the workspace roots (the standard library, crates of the registry,
//! the Rust sysroot, a frame without source) is followed by a Step Out, up to 20 times in a row;
//! the status line then says "Skipped N library frames".  The project's own frames are never
//! skipped, and Step Over, Step Out, Continue and breakpoints are not affected.
//!
//! A project can skip more by pattern in `.forge/debug.json`:
//!
//! ```json
//! { "skipFiles": ["**/generated/**", "*/vendor/*", "bindings.rs"] }
//! ```
//!
//! Patterns are globs matched against the frame's path with `/` separators; a pattern without
//! a `/` matches a file name anywhere.  The Call Stack shows skipped frames dimmed.  Skipping
//! applies to frames the debugger would enter by Step Into; the debugger's other adapters'
//! own filters are not used, so it works the same with every adapter.
//!
//! The decision is pure ([`is_filtered`]); `debug.rs` applies it when a step stops.

use std::path::{Path, PathBuf};

use super::*;

/// Skip library and std frames (a feature setting; absent: on).
pub const SET_SKIP_LIBS: &str = "debug.skip_library_frames";
/// Step Outs in a row before the filter gives up (a frame that keeps stepping into library code).
pub const LIMIT: usize = 20;
/// The project's file, relative to its root.
pub const FILE: &str = ".forge/debug.json";

pub const TOGGLE: &str = "Debug.ToggleSkipLibraries";
pub const EDIT: &str = "Debug.EditSkipFiles";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(TOGGLE, "Debug: Toggle Skipping Library Frames"),
    CommandSpec::new(EDIT, "Debug: Edit Skip Files (.forge/debug.json)..."),
];

/// The glob patterns of `skipFiles` in the text of a `debug.json` (a missing or damaged file: none).
pub fn parse_skip_files(text: &str) -> Vec<String> {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| {
            v.get("skipFiles")?.as_array().map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// The `skipFiles` of the project in `root`.
pub fn skip_files(root: &Path) -> Vec<String> {
    std::fs::read_to_string(root.join(FILE))
        .map(|t| parse_skip_files(&t))
        .unwrap_or_default()
}

fn slashed(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Whether `path` matches any of the glob `patterns`.
pub fn matches_any(patterns: &[String], path: &Path) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let mut set = globset::GlobSetBuilder::new();
    for p in patterns {
        let p = p.replace('\\', "/");
        let p = if p.contains('/') {
            p
        } else {
            format!("**/{p}")
        };
        if let Ok(g) = globset::GlobBuilder::new(&p)
            .case_insensitive(cfg!(windows))
            .literal_separator(false)
            .build()
        {
            set.add(g);
        }
    }
    set.build().is_ok_and(|s| s.is_match(slashed(path)))
}

/// What decides whether a frame is skipped.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    /// Skip frames outside the roots.
    pub skip_libraries: bool,
    /// The workspace roots.
    pub roots: Vec<PathBuf>,
    /// The `skipFiles` patterns.
    pub patterns: Vec<String>,
}

impl Filter {
    /// Whether anything can be skipped.
    pub fn active(&self) -> bool {
        self.skip_libraries || !self.patterns.is_empty()
    }
}

/// Whether the frame with source `path` is skipped: no source, or outside every root, when
/// libraries are skipped; or matching a `skipFiles` pattern.
pub fn is_filtered(filter: &Filter, path: Option<&Path>) -> bool {
    if filter.skip_libraries {
        match path {
            None => return true,
            Some(p) => {
                if !filter
                    .roots
                    .iter()
                    .any(|r| crate::debug::adapters::is_inside(p, r))
                {
                    return true;
                }
            }
        }
    }
    path.is_some_and(|p| matches_any(&filter.patterns, p))
}

/// What the debugger remembers about the step it is filtering.
#[derive(Default)]
pub struct StepState {
    /// The last action was a Step Into (only that one is filtered).
    pub into: bool,
    /// Step Outs sent for it so far.
    pub skipped: usize,
    /// The last run's count ("Skipped N library frames"; tests read it).
    pub last_skipped: usize,
    /// The limit ended the last filtering (the frame stopped in is still library code).
    pub limit_hit: bool,
}

#[derive(Default)]
pub struct StepFilterFeature;

impl IdeFeature for StepFilterFeature {
    fn id(&self) -> &'static str {
        "stepfilter"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            TOGGLE => {
                let on = !skip_libraries(ide);
                ide.set_feature_setting(app, SET_SKIP_LIBS, if on { "true" } else { "false" });
                ide.set_status(
                    app,
                    if on {
                        "Step Into now skips library and std frames."
                    } else {
                        "Step Into now enters library and std frames."
                    },
                );
            }
            EDIT => {
                let Some(root) = ide.project_root.clone() else {
                    ide.set_status(app, "Skip files belong to a project: open one first.");
                    return;
                };
                let file = root.join(FILE);
                if !file.exists() {
                    let made = file
                        .parent()
                        .map_or(Ok(()), std::fs::create_dir_all)
                        .and_then(|_| {
                            ccl::fsutil::write_atomic(
                                &file,
                                "{\n  \"skipFiles\": [\n    \"**/generated/**\"\n  ]\n}\n",
                            )
                        });
                    if let Err(e) = made {
                        ide.set_status(app, format!("Could not create {}: {e}", file.display()));
                        return;
                    }
                }
                ide.open_file(app, &file, None);
                ide.set_status(
                    app,
                    "skipFiles: globs of files that Step Into never stays in (`**/dir/**`, `name.rs`).",
                );
            }
            _ => {}
        }
    }
}

/// The setting: skip library and std frames (default on).
pub fn skip_libraries(ide: &Ide) -> bool {
    ide.feature_setting(SET_SKIP_LIBS) != Some("false")
}

impl Filter {
    /// The filter now: the setting, the workspace roots (and `root`), the project's patterns.
    pub fn current(ide: &Ide, root: Option<&Path>) -> Filter {
        let mut roots: Vec<PathBuf> = ide.roots().iter().map(|r| r.path.clone()).collect();
        if let Some(r) = root
            && !roots.iter().any(|x| x == r)
        {
            roots.push(r.to_path_buf());
        }
        let mut patterns = Vec::new();
        for r in &roots {
            patterns.extend(skip_files(r));
        }
        Filter {
            skip_libraries: skip_libraries(ide),
            roots,
            patterns,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(libs: bool, patterns: &[&str]) -> Filter {
        Filter {
            skip_libraries: libs,
            roots: vec![PathBuf::from("/work/app")],
            patterns: patterns.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn libraries_are_outside_the_roots_or_have_no_source() {
        let f = filter(true, &[]);
        assert!(is_filtered(
            &f,
            Some(Path::new("/home/u/.cargo/registry/src/x/serde/lib.rs"))
        ));
        assert!(is_filtered(&f, None));
        assert!(!is_filtered(&f, Some(Path::new("/work/app/src/main.rs"))));
        assert!(!is_filtered(
            &filter(false, &[]),
            Some(Path::new("/elsewhere/a.rs"))
        ));
        assert!(!is_filtered(&filter(false, &[]), None));
    }

    #[test]
    fn patterns_match_paths_and_bare_names() {
        let f = filter(false, &["**/generated/**", "bindings.rs", "*/vendor/*"]);
        assert!(is_filtered(
            &f,
            Some(Path::new("/work/app/src/generated/a.rs"))
        ));
        assert!(is_filtered(
            &f,
            Some(Path::new("/work/app/src/bindings.rs"))
        ));
        assert!(is_filtered(&f, Some(Path::new("work/vendor/x.rs"))));
        assert!(!is_filtered(&f, Some(Path::new("/work/app/src/main.rs"))));
    }

    #[test]
    fn the_file_is_read_leniently() {
        assert_eq!(
            parse_skip_files("{\"skipFiles\": [\"a\", 3, \" b \", \"\"]}"),
            ["a", "b"]
        );
        assert!(parse_skip_files("not json").is_empty());
        assert!(parse_skip_files("{}").is_empty());
    }
}
