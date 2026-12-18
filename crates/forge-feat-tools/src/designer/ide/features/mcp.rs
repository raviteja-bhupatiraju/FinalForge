//! Agent access as a feature: the status bar's Agent panel (who is
//! connected, paused or read-only; a click pauses and resumes), palette
//! commands for the same, and the audit lines of every MCP call in the
//! Messages pane.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::*;

/// The status bar item.
pub const STATUS: &str = "mcp";
pub const PAUSE: &str = "MCP.TogglePause";
pub const READ_ONLY: &str = "MCP.ToggleReadOnly";
pub const LOG: &str = "MCP.ShowAuditLog";

#[derive(Default)]
pub struct McpFeature {
    last: Option<Instant>,
}

impl McpFeature {
    /// The panel's text.
    pub fn status_text(ide: &Ide) -> String {
        let g = &ide.assistant.gate;
        // Off: no panel (an empty one takes no room).
        let Some(port) = ide.assistant.mcp_port else {
            return String::new();
        };
        let ro = if g.read_only.load(Ordering::Relaxed) {
            " (read-only)"
        } else {
            ""
        };
        if g.paused.load(Ordering::Relaxed) {
            return format!("Agent: PAUSED{ro}");
        }
        if g.seen_within(120) {
            let client = g.client.lock().map(|c| c.clone()).unwrap_or_default();
            let client = if client.is_empty() {
                "connected".to_string()
            } else {
                client
            };
            return format!("Agent: {client}{ro}");
        }
        format!("MCP :{port}{ro}")
    }

    fn refresh(ide: &mut Ide, app: &mut App) {
        let text = Self::status_text(ide);
        ide.set_status_item(app, STATUS, text);
        let g = ide.assistant.gate.clone();
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(PAUSE)),
            g.paused.load(Ordering::Relaxed),
        );
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(READ_ONLY)),
            g.read_only.load(Ordering::Relaxed),
        );
    }

    fn toggle_pause(ide: &mut Ide, app: &mut App) {
        let g = ide.assistant.gate.clone();
        let now = !g.paused.load(Ordering::Relaxed);
        g.paused.store(now, Ordering::Relaxed);
        g.audit(if now {
            "agent access paused by the user"
        } else {
            "agent access resumed by the user"
        });
        ide.set_status(app, if now { "Agent access paused: MCP calls are refused until you resume (click the Agent panel)." } else { "Agent access resumed." });
        Self::refresh(ide, app);
    }
}

impl IdeFeature for McpFeature {
    fn id(&self) -> &'static str {
        "mcp"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(PAUSE, "MCP: Pause Agent Access").check(),
            CommandSpec::new(READ_ONLY, "MCP: Read-Only Mode for Agents").check(),
            CommandSpec::new(LOG, "MCP: Show Agent Audit Log"),
        ]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 100,
        }]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        Self::refresh(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            PAUSE => Self::toggle_pause(ide, app),
            READ_ONLY => {
                let g = ide.assistant.gate.clone();
                let now = !g.read_only.load(Ordering::Relaxed);
                g.read_only.store(now, Ordering::Relaxed);
                ide.assistant.config.mcp.read_only = now;
                ide.save_assistant_config(app);
                g.audit(if now {
                    "read-only mode on"
                } else {
                    "read-only mode off"
                });
                ide.set_status(
                    app,
                    if now {
                        "Agents can only read now."
                    } else {
                        "Agents may change things again (destructive tools still ask)."
                    },
                );
                Self::refresh(ide, app);
            }
            LOG => {
                let file = ide
                    .assistant
                    .gate
                    .audit_file
                    .read()
                    .ok()
                    .and_then(|f| f.clone());
                match file.filter(|f| f.exists()) {
                    Some(f) => {
                        ide.open_file(app, &f, None);
                    }
                    None => ide.set_status(app, "No agent call has been logged yet (Tools > Options > AI Assistant > MCP server turns the log on)."),
                }
            }
            _ => {}
        }
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        Self::toggle_pause(ide, app);
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self
            .last
            .is_some_and(|t| t.elapsed() < Duration::from_millis(500))
        {
            return;
        }
        self.last = Some(Instant::now());
        let lines: Vec<String> = ide
            .assistant
            .gate
            .pending_log
            .lock()
            .map(|mut l| std::mem::take(&mut *l))
            .unwrap_or_default();
        for l in lines {
            ide.add_message(app, l, None);
        }
        let text = Self::status_text(ide);
        ide.set_status_item(app, STATUS, text);
    }
}
