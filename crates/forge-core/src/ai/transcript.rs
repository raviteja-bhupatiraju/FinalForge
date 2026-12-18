//! The chat as the pane shows it: what happened, kept as entries (the
//! questions, the answers, each tool call with its outcome, notes and
//! errors), and their rendering into the transcript's text with a kind per
//! line, which the pane turns into colors, gutter glyphs and clickable
//! rows.  Tool calls are one-line cards, collapsed until clicked; an
//! expanded edit shows its diff.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How a tool call went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    #[default]
    Running,
    /// Waiting for the user (a review tab, a question).
    Waiting,
    Ok,
    Failed,
    Denied,
}

impl ToolStatus {
    pub fn glyph(self) -> char {
        match self {
            ToolStatus::Running => '\u{25cc}',
            ToolStatus::Waiting => '\u{231b}',
            ToolStatus::Ok => '\u{2714}',
            ToolStatus::Failed => '\u{2716}',
            ToolStatus::Denied => '\u{2298}',
        }
    }
}

/// One thing the chat shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    User {
        text: String,
    },
    Assistant {
        text: String,
    },
    Tool {
        name: String,
        args: Value,
        #[serde(default)]
        status: ToolStatus,
        /// The tool's answer (cut).
        #[serde(default)]
        result: String,
        /// How long it took (ms).
        #[serde(default)]
        ms: u64,
    },
    /// A remark (stopped, the token limit, a retry).
    Note {
        text: String,
    },
    /// An error: a kind sentence, what to do, and the raw text.
    Error {
        text: String,
        #[serde(default)]
        hint: String,
        #[serde(default)]
        detail: String,
    },
}

/// What a transcript line is (its look, and what a click on it does).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Plain,
    /// An assistant message (entry index; `usize::MAX`: the answer
    /// streaming in), shown as rendered Markdown.  One entry of `kinds`
    /// for the whole message, however many lines its text has.
    Markdown(usize),
    Blank,
    UserHead,
    User,
    AssistantHead,
    /// A tool call's card (entry index).
    Card(usize, ToolStatus),
    /// An expanded card's details.
    Detail,
    Added,
    Removed,
    Note,
    ErrorHead,
    Error,
    /// Click: try the last request again.
    Retry,
    /// Click: send the empty chat's suggestion `n`.
    Suggestion(usize),
    /// The answer streaming in, or what runs now.
    Activity,
    /// The empty chat's title and text.
    Title,
    Muted,
}

impl LineKind {
    /// A click on the line does something.
    pub fn clickable(self) -> bool {
        matches!(
            self,
            LineKind::Card(..) | LineKind::Retry | LineKind::Suggestion(_)
        )
    }
}

/// The transcript's text and a kind for each of its lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rendered {
    pub text: String,
    pub kinds: Vec<LineKind>,
    /// Where each entry of `kinds` has its text (a byte range of `text`).
    pub ranges: Vec<(usize, usize)>,
}

impl Rendered {
    pub fn push(&mut self, kind: LineKind, line: &str) {
        for l in line.split('\n') {
            let from = self.text.len();
            self.text.push_str(l.trim_end_matches('\r'));
            self.ranges.push((from, self.text.len()));
            self.text.push('\n');
            self.kinds.push(kind);
        }
    }

    /// One entry for a text of several lines (a Markdown message).
    pub fn push_block(&mut self, kind: LineKind, text: &str) {
        let from = self.text.len();
        self.text.push_str(&text.replace('\r', ""));
        self.ranges.push((from, self.text.len()));
        self.text.push('\n');
        self.kinds.push(kind);
    }

    /// The text of entry `i` of `kinds`.
    pub fn line_text(&self, i: usize) -> &str {
        self.ranges
            .get(i)
            .and_then(|(a, b)| self.text.get(*a..*b))
            .unwrap_or("")
    }

    pub fn blank(&mut self) {
        if self.kinds.last().is_some_and(|k| *k != LineKind::Blank) {
            self.push(LineKind::Blank, "");
        }
    }

    /// The kind of `line`.
    pub fn kind(&self, line: usize) -> LineKind {
        self.kinds.get(line).copied().unwrap_or(LineKind::Plain)
    }
}

/// What is going on while the assistant works.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    /// The answer's text so far.
    pub text: String,
    /// `Thinking… 12 s`, `Running build… 40 s`.
    pub activity: String,
}

/// The empty chat's suggestions (a click sends one).
pub const SUGGESTIONS: &[&str] = &[
    "Explain how this project is organized",
    "Build the project and fix any errors",
    "Review the open file for bugs",
    "Write tests for the function at the caret",
];

/// The key argument of a call, for its card: the path, the command...
pub fn key_arg(name: &str, args: &Value) -> String {
    let get = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_string);
    let s = match name {
        "rename_path" => {
            get("path").map(|p| format!("{p} \u{2192} {}", get("new_path").unwrap_or_default()))
        }
        "terminal_run" => get("command"),
        "search" => get("query").map(|q| format!("\"{q}\"")),
        "new_project" => {
            get("template").map(|t| format!("{t} in {}", get("folder").unwrap_or_default()))
        }
        "open_project" => get("folder"),
        "designer_command" => get("command"),
        "run_ide_command" => get("name"),
        "git_commit" => get("message"),
        "lsp_rename" => get("new_name").map(|n| {
            format!(
                "{} \u{2192} {n}",
                get("symbol").or_else(|| get("path")).unwrap_or_default()
            )
        }),
        "build" => Some(
            if args.get("run").and_then(Value::as_bool).unwrap_or(false) {
                "and run".into()
            } else {
                String::new()
            },
        ),
        "run_tests" => get("filter"),
        "debug_evaluate" => get("expression"),
        "get_class_model" => get("type").or_else(|| get("module")),
        "set_form" => Some(format!(
            "{} lines of .rfm",
            get("rfm").map_or(0, |r| r.lines().count())
        )),
        _ => get("path").or_else(|| get("dir")),
    };
    let s = shorten_paths(&s.unwrap_or_default().replace('\n', " "));
    if s.chars().count() > 70 {
        format!("{}\u{2026}", s.chars().take(70).collect::<String>())
    } else {
        s
    }
}

/// Long absolute paths cut to their last two parts (`…/expenses/src`),
/// with `/` (a card stays one line, and Markdown sees no escapes).
pub fn shorten_paths(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let w = w.replace('\\', "/");
            let parts: Vec<&str> = w.split('/').filter(|p| !p.is_empty()).collect();
            if w.chars().count() > 32 && parts.len() > 2 {
                format!(
                    "\u{2026}/{}/{}",
                    parts[parts.len() - 2],
                    parts[parts.len() - 1]
                )
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The outcome's few words for a card: `+3 −1`, `120 lines`, the build's
/// verdict, the error's first line.
pub fn outcome(name: &str, args: &Value, status: ToolStatus, result: &str) -> String {
    let first = result
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let first = first.strip_prefix("Error: ").unwrap_or(first);
    let first = &shorten_paths(first);
    let cut = |s: &str, n: usize| {
        if s.chars().count() > n {
            format!("{}\u{2026}", s.chars().take(n).collect::<String>())
        } else {
            s.to_string()
        }
    };
    match status {
        ToolStatus::Running => return "running\u{2026}".into(),
        ToolStatus::Waiting => return "waiting for you\u{2026}".into(),
        ToolStatus::Denied => return "not allowed".into(),
        ToolStatus::Failed => {
            // A failed build: its first error, not "The build failed."
            let errors: Vec<&str> = result
                .lines()
                .map(str::trim)
                .filter(|l| l.starts_with("error[") || l.starts_with("error "))
                .collect();
            return match errors.first() {
                Some(e) if first.contains("build failed") => {
                    // Each error comes as its line and its detail's first line.
                    let n = errors.len().div_ceil(2);
                    let more = if n > 1 {
                        format!(" (+{} more)", n - 1)
                    } else {
                        String::new()
                    };
                    format!("{}{more}", cut(&shorten_paths(e), 64))
                }
                _ => cut(first, 70),
            };
        }
        ToolStatus::Ok => {}
    }
    match name {
        "edit_file" => {
            let n = |k: &str| {
                args.get(k)
                    .and_then(Value::as_str)
                    .map_or(0, |t| t.lines().count())
            };
            let diff = format!("+{} \u{2212}{}", n("new_text"), n("old_text"));
            if first.contains("rejected") && !first.contains("accepted") {
                "rejected by you".into()
            } else if first.contains("accepted") {
                format!("{diff}, accepted")
            } else {
                diff
            }
        }
        "write_file" => {
            let n = args
                .get("content")
                .and_then(Value::as_str)
                .map_or(0, |t| t.lines().count());
            if first.starts_with("Created") {
                format!("new file, {n} lines")
            } else if first.contains("rejected") && !first.contains("accepted") {
                "rejected by you".into()
            } else if first.contains("accepted") {
                format!("{n} lines, accepted")
            } else {
                format!("{n} lines")
            }
        }
        "read_file" => format!(
            "{} lines",
            result
                .lines()
                .filter(|l| l
                    .split('\t')
                    .next()
                    .is_some_and(|n| n.trim().parse::<usize>().is_ok()))
                .count()
        ),
        "list_files" => format!("{} files", result.lines().count()),
        "search" | "lsp_references" => {
            if first == "No matches." {
                "no matches".into()
            } else {
                format!("{} matches", result.lines().count())
            }
        }
        "get_form"
        | "get_ide_state"
        | "get_diagnostics"
        | "list_component_classes"
        | "list_ide_commands"
        | "get_class_model" => String::new(),
        _ => cut(first, 60),
    }
}

/// Renders `entries`; `expanded` holds the indexes of the open cards.
pub fn render(entries: &[Entry], expanded: &BTreeSet<usize>, live: Option<&Live>) -> Rendered {
    let mut r = Rendered::default();
    let mut last_head: Option<bool> = None;
    for (i, e) in entries.iter().enumerate() {
        match e {
            Entry::User { text } => {
                r.blank();
                r.push(LineKind::UserHead, "You");
                r.push(LineKind::User, text.trim());
                last_head = Some(true);
            }
            Entry::Assistant { text } => {
                if text.trim().is_empty() {
                    continue;
                }
                if last_head != Some(false) {
                    r.blank();
                    r.push(LineKind::AssistantHead, "Assistant");
                    last_head = Some(false);
                } else {
                    r.blank();
                }
                r.push_block(LineKind::Markdown(i), text.trim());
            }
            Entry::Tool {
                name,
                args,
                status,
                result,
                ms,
            } => {
                if last_head != Some(false) {
                    r.blank();
                    r.push(LineKind::AssistantHead, "Assistant");
                    last_head = Some(false);
                } else if !matches!(
                    r.kinds.last(),
                    Some(
                        LineKind::Card(..) | LineKind::Detail | LineKind::Added | LineKind::Removed
                    )
                ) {
                    r.blank();
                }
                let open = expanded.contains(&i);
                let arrow = if open { '\u{25be}' } else { '\u{25b8}' };
                // The status is the gutter's colored glyph.
                let mut line = format!("{arrow} {name}");
                let key = key_arg(name, args);
                if !key.is_empty() {
                    line.push_str("  ");
                    line.push_str(&key);
                }
                let out = outcome(name, args, *status, result);
                if !out.is_empty() {
                    line.push_str("  \u{00b7} ");
                    line.push_str(&out);
                }
                if *ms >= 2000 && !matches!(status, ToolStatus::Running | ToolStatus::Waiting) {
                    line.push_str(&format!("  \u{00b7} {:.0} s", *ms as f64 / 1000.0));
                }
                r.push(LineKind::Card(i, *status), &line);
                if open {
                    details(&mut r, name, args, result);
                }
            }
            Entry::Note { text } => {
                r.blank();
                r.push(LineKind::Note, text.trim());
            }
            Entry::Error { text, hint, detail } => {
                r.blank();
                r.push(LineKind::ErrorHead, &format!("\u{26a0} {}", text.trim()));
                if !hint.trim().is_empty() {
                    r.push(LineKind::Error, hint.trim());
                }
                if !detail.trim().is_empty() && detail.trim() != text.trim() {
                    let d: String = detail.trim().chars().take(400).collect();
                    r.push(
                        LineKind::Error,
                        &format!("Details: {}", d.replace('\n', " ")),
                    );
                }
                // Only the last error offers to try again.
                if i + 1 == entries.len() && live.is_none() {
                    r.push(LineKind::Retry, "\u{00bb} Try again  (Ctrl+R)");
                }
            }
        }
    }
    if let Some(l) = live {
        if !l.text.trim().is_empty() {
            if last_head != Some(false) {
                r.blank();
                r.push(LineKind::AssistantHead, "Assistant");
            } else {
                r.blank();
            }
            r.push_block(LineKind::Markdown(usize::MAX), l.text.trim_end());
        }
        r.blank();
        r.push(
            LineKind::Activity,
            if l.activity.is_empty() {
                "Thinking\u{2026}"
            } else {
                &l.activity
            },
        );
    }
    r.push(LineKind::Blank, "");
    r
}

/// An expanded card: the arguments that matter and the answer; an edit's
/// diff.
fn details(r: &mut Rendered, name: &str, args: &Value, result: &str) {
    const MAX: usize = 40;
    let get = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .replace("\r\n", "\n")
    };
    let lines = |r: &mut Rendered, kind: LineKind, prefix: &str, text: &str| {
        let all: Vec<&str> = text.lines().collect();
        for l in all.iter().take(MAX) {
            r.push(kind, &format!("    {prefix}{l}"));
        }
        if all.len() > MAX {
            r.push(
                LineKind::Detail,
                &format!("    \u{2026} {} more lines", all.len() - MAX),
            );
        }
    };
    match name {
        "edit_file" => {
            lines(r, LineKind::Removed, "- ", &get("old_text"));
            lines(r, LineKind::Added, "+ ", &get("new_text"));
        }
        "write_file" => lines(r, LineKind::Added, "+ ", &get("content")),
        "set_form" => lines(r, LineKind::Added, "", &get("rfm")),
        _ => {
            let shown: Vec<String> = args
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| {
                    format!(
                        "{k}: {}",
                        v.as_str()
                            .map_or_else(|| v.to_string(), str::to_string)
                            .replace('\n', " ")
                    )
                })
                .collect();
            if !shown.is_empty() {
                lines(r, LineKind::Detail, "", &shown.join("\n"));
            }
        }
    }
    if !result.trim().is_empty() {
        r.push(LineKind::Detail, "    \u{2500}\u{2500}\u{2500}");
        lines(r, LineKind::Detail, "", result.trim_end());
    }
}

/// A kind sentence and a hint for an error from the provider or curl.
pub fn friendly_error(e: &str, provider: &str, key_env: &str) -> (String, String) {
    let t = e.to_lowercase();
    let key = if key_env.is_empty() {
        "the key".to_string()
    } else {
        format!("the key in {key_env}")
    };
    if t.contains("api key not valid")
        || t.contains("api_key_invalid")
        || t.contains("invalid api key")
        || t.contains("incorrect api key")
        || t.contains("401")
        || t.contains("unauthorized")
        || t.contains("permission_denied")
        || t.contains("403")
    {
        return (format!("{provider} refused {key}."), "Check the key (A&I > AI Assistant Settings...): the variable must hold a valid key for this provider; restart Final Forge after changing it.".into());
    }
    if t.contains("perday") || t.contains("per day") || t.contains("quota") || t.contains("billing")
    {
        return (format!("{provider}'s quota for this key is used up."), "Wait for the quota to reset, pick a cheaper model (A&I > AI Assistant Settings...), or check the account's billing.".into());
    }
    if t.contains("rate limit") || t.contains("resource_exhausted") || t.contains("429") {
        return (
            format!("{provider} is rate limiting requests."),
            "The assistant tried again a few times. Wait a minute and try again.".into(),
        );
    }
    if t.contains("overloaded")
        || t.contains("unavailable")
        || t.contains("high demand")
        || t.contains("503")
        || t.contains("529")
    {
        return (
            format!("{provider}'s servers are overloaded right now."),
            "This usually passes within a minute: try again.".into(),
        );
    }
    if t.contains("could not resolve")
        || t.contains("couldn't resolve")
        || t.contains("failed to connect")
        || t.contains("connection refused")
        || t.contains("network")
        || t.contains("timed out")
        || t.contains("sent nothing")
        || t.contains("broke in the middle")
    {
        return ("The connection to the model's server failed.".into(), "Check the network (and the server address in A&I > AI Assistant Settings... for a local server), then try again.".into());
    }
    if t.contains("could not start the http client") {
        return ("The assistant's HTTP client could not start.".into(), "The IDE starts a copy of itself to talk to the provider: check that its cache folder (final-forge\\bin in LOCALAPPDATA) is writable and that no security program blocks it.".into());
    }
    if t.contains("model")
        && (t.contains("not found")
            || t.contains("does not exist")
            || t.contains("is not supported"))
    {
        return (
            format!("{provider} does not know this model."),
            "Choose another model in A&I > AI Assistant Settings... (Fetch Models lists them)."
                .into(),
        );
    }
    if t.contains("context")
        && (t.contains("length") || t.contains("too long") || t.contains("exceeds"))
        || t.contains("too many tokens")
    {
        return ("The conversation is too long for the model.".into(), "Start a new chat (A&I > New Chat); the assistant keeps tool answers short, but very long chats still overflow.".into());
    }
    if t.contains("invalid argument") || t.contains("400") {
        return (format!("{provider} refused the request."), "Try again; if it keeps happening, start a new chat (+ New): the conversation may hold something the server rejects.".into());
    }
    (
        "The assistant could not answer.".into(),
        "Try again; if it keeps failing, check A&I > AI Assistant Settings....".into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cards_collapse_and_expand_with_diffs() {
        let entries = vec![
            Entry::User {
                text: "Rename x".into(),
            },
            Entry::Assistant {
                text: "Let me look.".into(),
            },
            Entry::Tool {
                name: "read_file".into(),
                args: json!({"path": "src/a.rs"}),
                status: ToolStatus::Ok,
                result: "    1\tfn a() {}\n    2\t".into(),
                ms: 5,
            },
            Entry::Tool {
                name: "edit_file".into(),
                args: json!({"path": "src/a.rs", "old_text": "x", "new_text": "y\nz"}),
                status: ToolStatus::Ok,
                result: "Edited src/a.rs (1 replacement).".into(),
                ms: 5,
            },
            Entry::Error {
                text: "Gemini is overloaded.".into(),
                hint: "Try again.".into(),
                detail: String::new(),
            },
        ];
        let r = render(&entries, &BTreeSet::new(), None);
        assert!(
            r.text
                .contains("\u{25b8} read_file  src/a.rs  \u{00b7} 2 lines"),
            "{}",
            r.text
        );
        assert!(
            r.text
                .contains("\u{25b8} edit_file  src/a.rs  \u{00b7} +2 \u{2212}1"),
            "{}",
            r.text
        );
        assert!(!r.text.contains("+ y"), "collapsed");
        let card = r
            .kinds
            .iter()
            .position(|k| matches!(k, LineKind::Card(3, _)))
            .unwrap();
        assert!(r.kind(card).clickable());
        assert_eq!(r.text.lines().count(), r.kinds.len());
        assert!(
            r.kinds.contains(&LineKind::Retry),
            "the last error offers a retry"
        );
        let open = render(&entries, &BTreeSet::from([3]), None);
        assert!(
            open.text.contains("    - x\n    + y\n    + z\n"),
            "{}",
            open.text
        );
        assert!(open.kinds.contains(&LineKind::Added) && open.kinds.contains(&LineKind::Removed));
        // Live: the activity line, no retry while working.
        let live = render(
            &entries,
            &BTreeSet::new(),
            Some(&Live {
                text: "Work".into(),
                activity: "Thinking\u{2026} 3 s".into(),
            }),
        );
        assert!(
            live.text.contains("Thinking\u{2026} 3 s") && !live.kinds.contains(&LineKind::Retry)
        );
        // Entries round-trip through the chat file.
        let s = serde_json::to_string(&entries).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Entry>>(&s).unwrap(), entries);
    }

    #[test]
    fn errors_read_kindly() {
        assert!(
            friendly_error(
                "API key not valid. Please pass a valid API key.",
                "Google Gemini",
                "GEMINI_API_KEY"
            )
            .0
            .contains("refused the key in GEMINI_API_KEY")
        );
        assert!(
            friendly_error(
                "The model is overloaded. Please try again later.",
                "Google Gemini",
                ""
            )
            .0
            .contains("overloaded")
        );
        assert!(
            friendly_error("Could not resolve host: x", "Google Gemini", "")
                .0
                .contains("connection")
        );
        assert!(
            friendly_error(
                "Quota exceeded for metric: generate_content_free_tier_requests, limit: 50 PerDay",
                "Google Gemini",
                ""
            )
            .0
            .contains("quota")
        );
    }
}
