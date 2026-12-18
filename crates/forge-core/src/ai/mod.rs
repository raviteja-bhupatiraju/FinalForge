//! The AI Assistant's logic without the UI: the streamed answers of the
//! model APIs (OpenAI-compatible Chat Completions and Anthropic's
//! Messages API, `stream`), token usage and cost, the chats kept on disk,
//! the `@file`/`#selection` mentions of the chat box, inline completion
//! prompts, the review of proposed edits hunk by hunk, the tools a
//! project always allows, and the project's instructions file.
//!
//! The UI is `designer/ide/assistant_ui.rs` and
//! `designer/ide/features/assistant.rs`; the connection (curl) is
//! `designer/assistant.rs`.

pub mod anthropic;
pub mod ccl_reference;
pub mod chats;
pub mod edits;
pub mod inline;
pub mod mentions;
pub mod palette;
pub mod permissions;
pub mod review;
pub mod stream;
pub mod transcript;
pub mod usage;

use std::path::{Path, PathBuf};

/// The project's instructions for the assistant: `.forge/assistant.md`,
/// else `AGENTS.md`, else `CLAUDE.md` in the project folder (read only;
/// the text is cut at 20 000 characters).  `(file, text)`.
pub fn project_instructions(root: &Path) -> Option<(PathBuf, String)> {
    for rel in [".forge/assistant.md", "AGENTS.md", "CLAUDE.md"] {
        let f = root.join(rel);
        if let Ok(t) = std::fs::read_to_string(&f) {
            let t = t.trim();
            if t.is_empty() {
                continue;
            }
            let cut: String = t.chars().take(20_000).collect();
            return Some((f, cut));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_prefer_the_forge_file() {
        let d = std::env::temp_dir().join(format!("rs_ai_instr_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".forge")).unwrap();
        assert!(project_instructions(&d).is_none());
        std::fs::write(d.join("CLAUDE.md"), "claude rules").unwrap();
        assert_eq!(project_instructions(&d).unwrap().1, "claude rules");
        std::fs::write(d.join("AGENTS.md"), "agent rules").unwrap();
        assert_eq!(project_instructions(&d).unwrap().1, "agent rules");
        std::fs::write(d.join(".forge/assistant.md"), "forge rules").unwrap();
        assert_eq!(project_instructions(&d).unwrap().1, "forge rules");
        let _ = std::fs::remove_dir_all(&d);
    }
}
