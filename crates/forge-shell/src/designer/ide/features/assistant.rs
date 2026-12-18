//! The AI Assistant (`assistant_ui.rs`) as a feature: the A&I menu, the
//! assistant's tab in the bottom pane, "Explain / Fix / Generate Tests
//! with AI" in the editor's context menu, commit messages for Source
//! Control, inline completions (`assistant/inline.rs`), the tools of the
//! other features (`assistant/ext_tools.rs`), the review tabs of proposed
//! edits, and Tools > Options > AI Completions.

mod ext_tools;
pub mod inline;

use std::sync::atomic::AtomicBool;

use super::*;
use crate::ai::mentions;
use crate::designer::assistant;
use ccl::stdctrls::CheckBox;

pub use crate::designer::ide::assistant_ui::{Caller, Confirm};
pub use ext_tools::run_shell;
pub use inline::Inline;

/// The page id.
pub const PAGE: &str = "assistant";
/// The status bar item.
pub const STATUS: &str = "ai";

const M: &str = "A&I";
pub const SHOW: &str = "ShowAssistant";
pub const OPEN_CHAT: &str = "AI.OpenChat";
pub const NEW_CHAT: &str = "AI.NewChat";
pub const EXPLAIN: &str = "AI.Explain";
pub const FIX: &str = "AI.Fix";
pub const GENERATE_TESTS: &str = "AI.GenerateTests";
pub const FIX_PROBLEMS: &str = "AI.FixProblems";
pub const FIX_TESTS: &str = "AI.FixFailingTests";
pub const COMMIT_MESSAGE: &str = "AI.GenerateCommitMessage";
pub const TOGGLE_INLINE: &str = "AI.ToggleInline";
pub const TRIGGER_INLINE: &str = "AI.TriggerInline";
pub const NEXT_INLINE: &str = "AI.NextSuggestion";
pub const SETTINGS: &str = "AI.Settings";
pub const MODE_AUTO: &str = "AI.AutoAcceptEdits";
pub const TOGGLE_CARDS: &str = "AI.ToggleToolCards";
pub const MODE_YOLO: &str = "AI.Yolo";

/// A setting the Options page sets to reset the project's permissions.
const SET_RESET_PERMISSIONS: &str = "ai.reset_permissions";

#[derive(Default)]
pub struct AssistantFeature {
    pub inline: Inline,
    /// A commit message being written.
    commit_busy: bool,
    /// Commit messages written (tests).
    pub commit_messages: usize,
}

impl IdeFeature for AssistantFeature {
    fn id(&self) -> &'static str {
        "assistant"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            // The id keeps the old `IdeCommand` name (saved key mappings);
            // group 0 keeps it with View's built-in items, last.
            CommandSpec::new(SHOW, "AI Ass&istant")
                .menu("&View")
                .group(BUILTIN_GROUP)
                .key("Shift+Ctrl+I"),
            CommandSpec::new(OPEN_CHAT, "Open &Chat").menu(M).group(10),
            CommandSpec::new(NEW_CHAT, "&New Chat").menu(M).group(10),
            CommandSpec::new(TOGGLE_CARDS, "Open or Close All Tool &Cards")
                .menu(M)
                .group(10),
            CommandSpec::new(EXPLAIN, "&Explain Selection or Function")
                .menu(M)
                .group(20)
                .context("Explain with AI"),
            CommandSpec::new(FIX, "&Fix Selection or Function")
                .menu(M)
                .group(20)
                .context("Fix with AI"),
            CommandSpec::new(GENERATE_TESTS, "Generate &Tests for This Function")
                .menu(M)
                .group(20)
                .context("Generate Tests with AI"),
            CommandSpec::new(FIX_PROBLEMS, "Fix &Problems in This File")
                .menu(M)
                .group(30),
            CommandSpec::new(FIX_TESTS, "Fix Failing Te&sts")
                .menu(M)
                .group(30),
            CommandSpec::new(COMMIT_MESSAGE, "Generate Commit &Message")
                .menu(M)
                .group(30),
            CommandSpec::new(TOGGLE_INLINE, "&Inline Completions")
                .menu(M)
                .group(40)
                .check(),
            CommandSpec::new(TRIGGER_INLINE, "Suggest Completion &Now")
                .menu(M)
                .group(40)
                .key("Alt+\\"),
            CommandSpec::new(NEXT_INLINE, "Ne&xt Suggestion")
                .menu(M)
                .group(40)
                .key("Alt+]"),
            CommandSpec::new(MODE_AUTO, "&Auto-accept Edits")
                .menu(M)
                .group(45)
                .check(),
            CommandSpec::new(MODE_YOLO, "&YOLO Mode (Run Everything Without Asking)")
                .menu(M)
                .group(45)
                .check(),
            CommandSpec::new(SETTINGS, "AI Assistant &Settings...")
                .menu(M)
                .group(50),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "AI Assistant",
            place: PagePlace::Bottom,
        }]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 100,
        }]
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(CompletionOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(sheet) = ide.page(PAGE) {
            ide.build_assistant_page(app, sheet);
        }
        for doc in &ide.docs {
            self.inline.attach(doc.editor, app);
        }
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(TOGGLE_INLINE)),
            Inline::enabled(ide),
        );
        ide.set_status_item(app, STATUS, Inline::status(ide));
        Self::check_modes(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SHOW | OPEN_CHAT => ide.show_assistant(app),
            NEW_CHAT => {
                ide.assistant_new_chat(app);
                ide.show_assistant(app);
            }
            EXPLAIN | FIX | GENERATE_TESTS => self.code_action(ide, app, cmd),
            FIX_PROBLEMS => {
                let Some(path) = ide.active_path(app) else {
                    ide.set_status(app, "Open a file first: its problems go to the assistant.");
                    return;
                };
                let rel = ide.relative_to_project(&path);
                let mine: Vec<String> = ide
                    .problems_text(app)
                    .lines()
                    .filter(|l| l.replace('\\', "/").starts_with(&rel.replace('\\', "/")))
                    .map(str::to_string)
                    .collect();
                if mine.is_empty() {
                    ide.set_status(
                        app,
                        format!("{rel} has no problems in the Problems window."),
                    );
                    return;
                }
                let ctx = format!(
                    "<context what=\"problems in {rel}\">\n{}\n</context>\n",
                    mine.join("\n")
                );
                ide.assistant_ask(app, &format!("Fix the problems in {rel} (edit_file), then check with build or get_diagnostics."), &ctx);
            }
            FIX_TESTS => {
                let failing = ide
                    .feature::<super::test_explorer::TestsFeature>()
                    .map(|t| t.tree.failed().len())
                    .unwrap_or(0);
                if failing == 0 {
                    ide.set_status(app, "No test is failing (Test > Run All Tests runs them).");
                    return;
                }
                let ctx = format!(
                    "<context what=\"failing tests\">\n{}\n</context>\n",
                    ide.failed_tests_text()
                );
                ide.assistant_ask(app, &format!("Fix the {failing} failing test(s): find the cause (in the code or the test), fix it with edit_file, then run_tests to check."), &ctx);
            }
            COMMIT_MESSAGE => self.commit_message(ide, app),
            TOGGLE_INLINE => {
                let on = !Inline::enabled(ide);
                ide.set_feature_setting(app, inline::SET_ON, if on { "true" } else { "" });
                ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(TOGGLE_INLINE)), on);
                ide.set_status_item(app, STATUS, Inline::status(ide));
                ide.set_status(app, if on { "Inline completions are on: pause while typing for a suggestion (Tab accepts, Esc dismisses, Alt+] shows another)." } else { "Inline completions are off." });
            }
            TRIGGER_INLINE => self.inline.request(ide, app, false, true),
            NEXT_INLINE => self.inline.next(ide, app),
            SETTINGS => ide.show_options(app, "AI Assistant"),
            TOGGLE_CARDS => ide.assistant_toggle_cards(app),
            MODE_AUTO | MODE_YOLO => {
                use crate::ai::permissions::ApprovalMode;
                let want = if cmd == MODE_YOLO {
                    ApprovalMode::Yolo
                } else {
                    ApprovalMode::AutoEdits
                };
                // The checked mode again: back to Ask.
                let mode = if ide.assistant.config.mode == want {
                    ApprovalMode::Ask
                } else {
                    want
                };
                ide.set_assistant_mode(app, mode);
                Self::check_modes(ide, app);
            }
            _ => {}
        }
    }

    fn close_page(&mut self, ide: &mut Ide, app: &mut App, page: ComponentId) -> bool {
        ide.assistant_close_review(app, page)
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        ide.poll_tool_waits(app);
        self.inline.idle(ide, app);
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::FileOpened { editor, .. } => self.inline.attach(*editor, app),
            IdeEvent::SettingsChanged => {
                if ide.feature_setting(SET_RESET_PERMISSIONS) == Some("true") {
                    if let Some(root) = ide.project_root.clone() {
                        ide.assistant.permissions.reset(&root);
                    }
                    ide.set_feature_setting(app, SET_RESET_PERMISSIONS, "");
                }
                ide.set_command_checked(
                    app,
                    IdeCommand::Ext(ExtCommand(TOGGLE_INLINE)),
                    Inline::enabled(ide),
                );
                ide.set_status_item(app, STATUS, Inline::status(ide));
                Self::check_modes(ide, app);
            }
            IdeEvent::ProjectOpened(_) | IdeEvent::ActiveRootChanged(_) => {
                // The empty chat's help names the project's instructions.
                if ide.assistant.chat.messages.is_empty() {
                    ide.refresh_assistant_view(app);
                }
                // The `@` list of the new project, ready before it is asked
                // for when the chat is open.
                ide.mention_index_stale();
                if ide.assistant.page.is_some() {
                    ide.refresh_mention_index(app);
                }
            }
            IdeEvent::FileSaved(_) | IdeEvent::ProjectClosed(_) => ide.mention_index_stale(),
            _ => {}
        }
    }
}

impl AssistantFeature {
    /// The A&I menu's mode items checked as the mode is.
    pub fn check_modes(ide: &mut Ide, app: &mut App) {
        use crate::ai::permissions::ApprovalMode;
        let m = ide.assistant.config.mode;
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(MODE_AUTO)),
            m == ApprovalMode::AutoEdits,
        );
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(MODE_YOLO)),
            m == ApprovalMode::Yolo,
        );
    }

    /// Explain / Fix / Generate Tests: the selection, else the function
    /// around the caret, else the lines around it.
    fn code_action(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        let Some(i) = ide.active_doc(app) else {
            ide.set_status(
                app,
                "Open a file and select code (or put the caret in a function) first.",
            );
            return;
        };
        let (path, editor) = (ide.docs[i].path.clone(), ide.docs[i].editor);
        let rel = ide.relative_to_project(&path);
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let text = app[editor].text();
        let caret = app[editor].caret();
        let sel = app[editor].selected_text();
        let (what, code, first_line) = if !sel.trim().is_empty() {
            let start = app[editor].selection().start.line;
            ("the selected code".to_string(), sel, start)
        } else if let Some((line, kind, name)) =
            mentions::enclosing_definition(&text, caret.line, &ext)
        {
            (
                format!("{kind} {name}"),
                mentions::snippet(&text, line, 400),
                line,
            )
        } else {
            if cmd == GENERATE_TESTS {
                ide.set_status(
                    app,
                    "Put the caret in a function (or select it) to generate its tests.",
                );
                return;
            }
            let lines: Vec<&str> = text.lines().collect();
            let from = caret.line.saturating_sub(10);
            let to = (caret.line + 10).min(lines.len());
            (
                format!("lines {}-{}", from + 1, to),
                lines.get(from..to).unwrap_or_default().join("\n"),
                from,
            )
        };
        let lang =
            crate::lang::for_path(&path).map_or_else(|| ext.clone(), |l| l.name().to_string());
        let ctx = format!(
            "<context what=\"{what} in {rel} from line {}\">\n{code}\n</context>\n",
            first_line + 1
        );
        let shown = match cmd {
            EXPLAIN => format!("Explain {what} in {rel} (line {}).", first_line + 1),
            FIX => {
                let probs: Vec<String> = ide
                    .problems_text(app)
                    .lines()
                    .filter(|l| l.replace('\\', "/").starts_with(&rel.replace('\\', "/")))
                    .take(30)
                    .map(str::to_string)
                    .collect();
                let p = if probs.is_empty() {
                    String::new()
                } else {
                    format!(" The Problems window says:\n{}", probs.join("\n"))
                };
                format!(
                    "Fix {what} in {rel} (line {}): find what is wrong and correct it with edit_file.{p}",
                    first_line + 1
                )
            }
            _ => {
                let how = match ext.as_str() {
                    "rs" => {
                        "a #[cfg(test)] mod tests with #[test] functions (in the same file unless the project keeps tests elsewhere)"
                    }
                    "nim" => "a unittest suite in the project's tests/ folder (test_*.nim)",
                    "zig" => "test blocks beside the code",
                    "py" => "pytest functions in the project's tests/ folder",
                    _ => "the project's usual test framework",
                };
                format!(
                    "Generate {lang} tests for {what} in {rel}: cover the normal cases, edge cases and errors, as {how}; then run_tests to check they pass."
                )
            }
        };
        ide.assistant_ask(app, &shown, &ctx);
    }

    /// Source Control's Generate: a commit message from the staged
    /// changes (else all of them), into the commit box.
    fn commit_message(&mut self, ide: &mut Ide, app: &mut App) {
        if self.commit_busy {
            return;
        }
        let diff = match ide.git_diff_text(true, None) {
            Ok(d) if d != "(no changes)" => d,
            Ok(_) => match ide.git_diff_text(false, None) {
                Ok(d) if d != "(no changes)" => d,
                Ok(_) => {
                    ide.set_status(app, "There are no changes to describe.");
                    return;
                }
                Err(e) => return ide.set_status(app, e),
            },
            Err(e) => return ide.set_status(app, e),
        };
        let config = ide.assistant.config.clone();
        let messages = vec![
            serde_json::json!({"role": "system", "content": "You write git commit messages. Answer with the message only: a summary line of at most 72 characters in the imperative mood, then (only if useful) a blank line and a short body of plain lines. No Markdown fences, no quotes."}),
            serde_json::json!({"role": "user", "content": format!("Write the commit message for this diff:\n\n{}", crate::designer::ide::assistant_ui::cut(&diff, 30_000))}),
        ];
        self.commit_busy = true;
        ide.set_status(
            app,
            format!("Writing a commit message ({})...", config.describe()),
        );
        let (sender, me) = (app.sender(), ide.component_id());
        std::thread::spawn(move || {
            let r = assistant::stream_with(
                &config,
                "",
                &messages,
                &[],
                1000,
                &AtomicBool::new(false),
                &mut |_| {},
            );
            sender.queue(move |app| {
                features::with_feature::<AssistantFeature, _>(app, me, |f, ide, app| {
                    f.commit_message_done(ide, app, r)
                });
            });
        });
    }

    fn commit_message_done(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        r: Result<assistant::Reply, String>,
    ) {
        self.commit_busy = false;
        let text = match r {
            Ok(r) => r.text.trim().trim_matches('`').trim().to_string(),
            Err(e) => {
                ide.set_status(app, format!("Could not write a commit message: {e}"));
                return;
            }
        };
        if text.is_empty() {
            ide.set_status(app, "The model wrote no commit message.");
            return;
        }
        self.commit_messages += 1;
        let done = ide.with_feature::<super::scm::ScmFeature, _>(app, |s, ide, app| {
            s.set_message(app, &text, false);
            ide.show_page(app, super::scm::PAGE);
        });
        if done.is_none() {
            app.set_clipboard_text(&text);
            ide.set_status(app, "The commit message is on the clipboard.");
        } else {
            ide.set_status(
                app,
                "The commit message is in Source Control's box: check it, then Commit.",
            );
        }
    }
}

/// Tools > Options > AI Completions.
#[derive(Default)]
struct CompletionOptions {
    on: Option<Handle<CheckBox>>,
    delay: Option<Handle<Edit>>,
    tokens: Option<Handle<Edit>>,
    langs: Option<Handle<Edit>>,
    model: Option<Handle<Edit>>,
    reset: Option<Handle<CheckBox>>,
}

impl OptionsPage for CompletionOptions {
    fn caption(&self) -> &str {
        "AI Completions"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.group(app, "Inline completions");
        self.on = Some(page.check(
            app,
            "Suggest code as ghost text after a pause",
            values.get_bool(inline::SET_ON, false),
        ));
        page.note(app, "Tab accepts a suggestion, Esc dismisses it, Alt+] shows the next. Alt+\\ asks once even when this is off.");
        self.delay = Some(page.edit(
            app,
            "Pause before asking (ms):",
            values.get(inline::SET_DELAY).unwrap_or("600"),
            Width::Fixed(80),
        ));
        self.tokens = Some(page.edit(
            app,
            "Most tokens per suggestion:",
            values.get(inline::SET_TOKENS).unwrap_or("256"),
            Width::Fixed(80),
        ));
        let langs = page.edit(
            app,
            "Languages:",
            values.get(inline::SET_LANGS).unwrap_or(""),
            Width::Fill,
        );
        app[langs].set_text_hint("All languages (or: rust, nim, zig, python, c)");
        self.langs = Some(langs);
        let model = page.edit(
            app,
            "Model:",
            values.get(inline::SET_MODEL).unwrap_or(""),
            Width::Fill,
        );
        app[model].set_text_hint("The chat's model (or a fast one, e.g. gemini-flash-lite-latest)");
        self.model = Some(model);
        page.note(app, "Suggestions come from the provider of the AI Assistant page. Each one is a small paid request: keep them off for big files or slow connections.");
        page.group(app, "Tool permissions");
        self.reset = Some(page.check(
            app,
            "Forget the tools \"always allowed\" in the open project",
            false,
        ));
        page.note(app, "They ask again. Destructive tools (delete, rename, commit, terminal commands, rename symbol, new project) always ask first, with \"Always Allow in This Project\" to stop asking.");
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(k) = self.on {
            values.set(inline::SET_ON, if app[k].checked() { "true" } else { "" });
        }
        let num = |e: Option<Handle<Edit>>, default: u64| {
            e.and_then(|e| app[e].text().trim().parse::<u64>().ok())
                .filter(|n| *n != default)
                .map(|n| n.to_string())
                .unwrap_or_default()
        };
        values.set(inline::SET_DELAY, num(self.delay, 600));
        values.set(inline::SET_TOKENS, num(self.tokens, 256));
        if let Some(e) = self.langs {
            values.set(inline::SET_LANGS, app[e].text().trim().to_string());
        }
        if let Some(e) = self.model {
            values.set(inline::SET_MODEL, app[e].text().trim().to_string());
        }
        if let Some(r) = self.reset
            && app[r].checked()
        {
            values.set(SET_RESET_PERMISSIONS, "true");
        }
    }
}
