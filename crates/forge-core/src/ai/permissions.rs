//! What the assistant (and MCP agents) may do without asking.
//!
//! * The approval mode (the chat pane's mode box, Tools > Options > AI
//!   Assistant): **Ask** shows each edit of an existing file as a diff to
//!   accept or reject; **Auto-accept edits** applies edits at once (each is
//!   one undo step in its editor); **YOLO** runs everything, the
//!   destructive tools included, without asking.
//! * Grants for this session: "Accept all edits for this session" in a
//!   review tab, and "Allow for This Session" in a tool's question, last
//!   until Final Forge closes.
//! * "Always allow in this project": the destructive tools a project lets
//!   run without asking, kept in the settings folder
//!   (`assistant-permissions.txt`, `project<TAB>tool` lines).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The tools that ask first: they delete, commit, run commands or
/// programs of the agent's choosing.
pub const DESTRUCTIVE: &[&str] = &[
    "delete_path",
    "rename_path",
    "git_commit",
    "terminal_run",
    "run_ide_command",
    "lsp_rename",
    "new_project",
    "open_project",
];

pub fn is_destructive(tool: &str) -> bool {
    DESTRUCTIVE.contains(&tool)
}

/// How much the assistant may do on its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApprovalMode {
    /// Edits of existing files wait for review; destructive tools ask.
    #[default]
    Ask,
    /// Edits are applied at once (undoable); destructive tools ask.
    AutoEdits,
    /// Nothing asks.
    Yolo,
}

impl ApprovalMode {
    pub const ALL: [ApprovalMode; 3] = [
        ApprovalMode::Ask,
        ApprovalMode::AutoEdits,
        ApprovalMode::Yolo,
    ];

    /// The settings file's word.
    pub fn id(self) -> &'static str {
        match self {
            ApprovalMode::Ask => "ask",
            ApprovalMode::AutoEdits => "auto_edits",
            ApprovalMode::Yolo => "yolo",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        ApprovalMode::ALL.into_iter().find(|m| m.id() == s.trim())
    }

    /// The mode box's item.
    pub fn label(self) -> &'static str {
        match self {
            ApprovalMode::Ask => "Ask: review each edit",
            ApprovalMode::AutoEdits => "Auto-accept edits",
            ApprovalMode::Yolo => "YOLO: run everything",
        }
    }

    /// The badge beside the box.
    pub fn badge(self) -> &'static str {
        match self {
            ApprovalMode::Ask => "ASK",
            ApprovalMode::AutoEdits => "AUTO",
            ApprovalMode::Yolo => "YOLO",
        }
    }

    /// One sentence for hints and the empty chat.
    pub fn explain(self) -> &'static str {
        match self {
            ApprovalMode::Ask => {
                "Edits of existing files wait in a diff tab for Accept / Reject; deleting, renaming, commits and commands ask first."
            }
            ApprovalMode::AutoEdits => {
                "Edits are applied at once (Ctrl+Z in the editor undoes each); deleting, renaming, commits and commands still ask first."
            }
            ApprovalMode::Yolo => {
                "Everything runs without asking: edits, deletes, commits and shell commands. Files stay inside the project; edits and deletes are undoable."
            }
        }
    }

    pub fn index(self) -> usize {
        ApprovalMode::ALL
            .iter()
            .position(|m| *m == self)
            .unwrap_or(0)
    }
}

/// What is granted until Final Forge closes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionGrants {
    /// Every edit is accepted without review.
    pub edits: bool,
    /// Tools that run without asking.
    pub tools: BTreeSet<String>,
}

/// What happens to one tool call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Run,
    /// An edit of an existing file: a diff tab to accept or reject.
    Review,
    /// A question first.
    Ask,
}

/// The facts about one call that [`decide`] needs.
#[derive(Clone, Copy, Debug, Default)]
pub struct CallFacts {
    /// It changes something (not a read).
    pub changes: bool,
    pub destructive: bool,
    /// `write_file` / `edit_file` of a file that exists.
    pub edit_of_existing: bool,
    /// The project always allows this tool.
    pub project_allows: bool,
    /// "Let the assistant build and design without asking".
    pub auto_approve: bool,
}

/// Whether a call runs, waits for review or asks first.
pub fn decide(
    mode: ApprovalMode,
    tool: &str,
    facts: CallFacts,
    session: &SessionGrants,
) -> Decision {
    if mode == ApprovalMode::Yolo {
        return Decision::Run;
    }
    if facts.destructive {
        return if facts.project_allows || session.tools.contains(tool) {
            Decision::Run
        } else {
            Decision::Ask
        };
    }
    if facts.edit_of_existing {
        return if mode == ApprovalMode::Ask && !session.edits {
            Decision::Review
        } else {
            Decision::Run
        };
    }
    if facts.changes
        && mode == ApprovalMode::Ask
        && !facts.auto_approve
        && !session.tools.contains(tool)
        && !session.edits
    {
        return Decision::Ask;
    }
    Decision::Run
}

#[derive(Clone, Debug, Default)]
pub struct Permissions {
    pub file: Option<PathBuf>,
    allowed: Vec<(String, String)>,
}

fn key(project: &Path) -> String {
    let s = project
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

impl Permissions {
    /// The permissions kept in `file` (none when it does not exist).
    pub fn load(file: PathBuf) -> Self {
        let allowed = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| {
                l.split_once('\t')
                    .map(|(p, t)| (p.to_string(), t.trim().to_string()))
            })
            .collect();
        Permissions {
            file: Some(file),
            allowed,
        }
    }

    pub fn allowed(&self, project: &Path, tool: &str) -> bool {
        let k = key(project);
        self.allowed.iter().any(|(p, t)| *p == k && t == tool)
    }

    /// Allows `tool` in `project` from now on (saved).
    pub fn allow(&mut self, project: &Path, tool: &str) {
        if self.allowed(project, tool) {
            return;
        }
        self.allowed.push((key(project), tool.to_string()));
        self.save();
    }

    /// Forgets every permission of `project`.
    pub fn reset(&mut self, project: &Path) {
        let k = key(project);
        self.allowed.retain(|(p, _)| *p != k);
        self.save();
    }

    pub fn of_project(&self, project: &Path) -> Vec<String> {
        let k = key(project);
        self.allowed
            .iter()
            .filter(|(p, _)| *p == k)
            .map(|(_, t)| t.clone())
            .collect()
    }

    fn save(&self) {
        let Some(f) = &self.file else { return };
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let mut t = String::from(
            "# Tools the AI Assistant may run without asking, per project (Tools > Options > AI Completions resets them).\n",
        );
        for (p, tool) in &self.allowed {
            t.push_str(&format!("{p}\t{tool}\n"));
        }
        if let Err(e) = ccl::fsutil::write_atomic(f, t) {
            forge_kit::workflow::report_problem(
                "Assistant permissions",
                format!(
                    "Could not save {}: {e}. \"Always allow\" answers will not be remembered.",
                    f.display()
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_persist_per_project() {
        let dir = std::env::temp_dir().join(format!("rs-ai-perm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("permissions.txt");
        let _ = std::fs::remove_file(&f);
        let mut p = Permissions::load(f.clone());
        let a = Path::new("C:/work/a");
        assert!(!p.allowed(a, "git_commit"));
        p.allow(a, "git_commit");
        let q = Permissions::load(f.clone());
        assert!(
            q.allowed(a, "git_commit")
                && !q.allowed(Path::new("C:/work/b"), "git_commit")
                && !q.allowed(a, "terminal_run")
        );
        p.reset(a);
        assert!(!Permissions::load(f.clone()).allowed(a, "git_commit"));
        assert!(is_destructive("terminal_run") && !is_destructive("read_file"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // XCUT-11.
    #[test]
    fn a_failed_permissions_save_is_reported_to_the_ide_problem_list() {
        // The file path is a directory: the write fails, and the failure is reported to the IDE
        // instead of being printed to a stderr nobody sees.
        let d = std::env::temp_dir().join(format!("rs_ai_perm_dir_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let mut p = Permissions::load(d.clone());
        p.allow(Path::new("C:/work/a"), "git_commit");
        let reported = forge_kit::workflow::take_problems();
        assert!(
            reported
                .iter()
                .any(|(src, text)| src == "Assistant permissions"
                    && text.contains(&d.display().to_string())),
            "{reported:?}"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_modes_decide_what_asks() {
        use ApprovalMode::*;
        let s = SessionGrants::default();
        let edit = CallFacts {
            changes: true,
            edit_of_existing: true,
            ..Default::default()
        };
        let shell = CallFacts {
            changes: true,
            destructive: true,
            ..Default::default()
        };
        let build = CallFacts {
            changes: true,
            auto_approve: true,
            ..Default::default()
        };
        let read = CallFacts::default();
        assert_eq!(decide(Ask, "edit_file", edit, &s), Decision::Review);
        assert_eq!(decide(AutoEdits, "edit_file", edit, &s), Decision::Run);
        assert_eq!(decide(Ask, "terminal_run", shell, &s), Decision::Ask);
        assert_eq!(decide(AutoEdits, "terminal_run", shell, &s), Decision::Ask);
        assert_eq!(decide(Yolo, "terminal_run", shell, &s), Decision::Run);
        assert_eq!(decide(Ask, "build", build, &s), Decision::Run);
        assert_eq!(
            decide(
                Ask,
                "build",
                CallFacts {
                    auto_approve: false,
                    ..build
                },
                &s
            ),
            Decision::Ask
        );
        assert_eq!(decide(Ask, "read_file", read, &s), Decision::Run);
        // Session grants.
        let mut g = SessionGrants {
            edits: true,
            ..Default::default()
        };
        assert_eq!(decide(Ask, "edit_file", edit, &g), Decision::Run);
        assert_eq!(
            decide(Ask, "terminal_run", shell, &g),
            Decision::Ask,
            "accepting edits does not allow commands"
        );
        g.tools.insert("terminal_run".into());
        assert_eq!(decide(Ask, "terminal_run", shell, &g), Decision::Run);
        assert_eq!(
            decide(
                Ask,
                "git_commit",
                CallFacts {
                    project_allows: true,
                    ..shell
                },
                &s
            ),
            Decision::Run
        );
        // The settings words round-trip.
        for m in ApprovalMode::ALL {
            assert_eq!(ApprovalMode::from_id(m.id()), Some(m));
        }
    }
}
