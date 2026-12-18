//! The debugger's views of the paused program beyond its variables: the
//! Threads and Modules panes, the Memory pane (a hex dump; View Memory
//! from Locals; Write changes bytes) and the Disassembly tab (read-only,
//! with the source lines between the instructions; while it is in front,
//! steps go by instruction, and a click left of an instruction or F5 sets
//! an instruction breakpoint on it).

use super::*;
use crate::debug::session::{Instruction, MemoryBlock};
use crate::debug::views::{
    DisasmRow, SourceCache, disassembly_rows, hex_dump, memory_edit_text, parse_memory_edit,
};
use ccl::extra::CodeEdit;
use ccl::stdctrls::Label;

/// Bytes the Memory pane shows at once.
pub const MEMORY_BYTES: usize = 256;
/// Instructions the Disassembly asks for before and after the program
/// counter.
const DISASM_BEFORE: i64 = 24;
const DISASM_COUNT: usize = 72;
/// GDB counts a negative instruction offset from the end of what it
/// decoded forward (the program counter is never in the answer): it is
/// asked from this many bytes before instead (x86 decoding falls into step
/// within a few instructions; else it is asked again from the counter).
const GDB_BYTES_BEFORE: i64 = 96;

/// The Disassembly tab.
pub struct DisasmTab {
    pub sheet: Handle<TabSheet>,
    pub editor: Handle<CodeEdit>,
    info: Handle<Label>,
    pub rows: Vec<DisasmRow>,
    /// The program counter shown (the selected frame's).
    pub ip: Option<u64>,
}

/// The Memory pane's state.
#[derive(Default)]
pub struct MemoryView {
    /// The address shown.
    pub address: Option<u64>,
    pub rows: Vec<String>,
    /// The bytes shown (read from `address`).
    pub data: Vec<u8>,
    /// What the next bytes are, for the status bar (a variable's heap
    /// buffer).
    pub note: Option<String>,
}

impl DebugFeature {
    /// Makes the Threads, Modules and Memory panes.
    pub(super) fn build_views(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.me();
        if let Some(sheet) = ide.page(PAGE_THREADS) {
            self.button_bar(
                app,
                me,
                sheet.id(),
                &[
                    ("Switch To", "Show the selected thread's call stack and variables (or double-click it)", |d, ide, app| d.switch_to_selected_thread(ide, app)),
                    ("Run This Thread Only", "Steps and Continue run only the current thread, the others stay frozen (where the adapter can)", |d, ide, app| d.toggle_single_thread(ide, app)),
                ],
            );
            let t = Self::tree(app, me, sheet.id());
            app[t].ctl.set_hint("Double-click a thread to switch to it: its call stack, locals and the editor follow.");
            app[t].ctl.set_show_hint(true);
            app[t].ctl.on_dbl_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                        d.switch_to_selected_thread(ide, app)
                    });
                });
            });
            self.ui.threads = Some(t);
        }
        if let Some(sheet) = ide.page(PAGE_MODULES) {
            let t = Self::tree(app, me, sheet.id());
            self.ui.modules = Some(t);
        }
        if let Some(sheet) = ide.page(PAGE_MEMORY) {
            let bar = app.create_control::<Panel>(Some(me), sheet.id());
            {
                let p = &mut app[bar];
                p.ctl.set_align(Align::Top);
                p.ctl.set_height(28);
                p.bevel_outer = BevelKind::None;
            }
            let label = app.create_control::<Label>(Some(me), bar.id());
            app[label].set_caption("Address:");
            app[label].ctl.set_position(6, 7);
            let addr = app.create_control::<Edit>(Some(me), bar.id());
            app[addr].ctl.set_bounds(64, 3, 260, 22);
            app[addr].set_text_hint("0x7ff6... or an expression (&x, v.as_ptr())");
            app[addr].ctl.on_key_down.set(move |app, sender, a| {
                if a.key == Some(VirtualKey::RETURN) {
                    a.key = None;
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        let text = app
                            .get::<Edit>(sid)
                            .map(|e| e.text().to_string())
                            .unwrap_or_default();
                        features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                            d.memory_go(ide, app, &text)
                        });
                    });
                }
            });
            use crate::designer::ide::iconbar::{self, SEP, tool};
            let mbar = iconbar::icon_bar(
                app,
                me,
                bar.id(),
                "Mem",
                vec![
                    tool(
                        "go",
                        "corner-down-right",
                        "Go to Address",
                        "Enter",
                        "show the memory at the address typed at the left",
                    ),
                    tool(
                        "prev",
                        "arrow-up",
                        "Previous Page",
                        "",
                        "show the memory before this page",
                    ),
                    tool(
                        "next",
                        "arrow-down",
                        "Next Page",
                        "",
                        "show the memory after this page",
                    ),
                    SEP,
                    tool(
                        "write",
                        "pencil",
                        "Write Bytes",
                        "",
                        "change the bytes of the row with the caret (or double-click a row)",
                    ),
                ],
            );
            mbar.place(app, Rect::bounds(330, 0, mbar.width, 28));
            for (name, delta) in [
                ("go", 0i64),
                ("prev", -(MEMORY_BYTES as i64)),
                ("next", MEMORY_BYTES as i64),
            ] {
                let Some(bid) = mbar.button(app, name) else {
                    continue;
                };
                let a2 = addr;
                mbar.on(app, name, move |app| {
                    let text = app
                        .get::<Edit>(a2.id())
                        .map(|e| e.text().to_string())
                        .unwrap_or_default();
                    app.defer_until_back(bid, move |app| {
                        features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                            if delta == 0 {
                                d.memory_go(ide, app, &text)
                            } else {
                                d.memory_page(ide, app, delta)
                            }
                        });
                    });
                });
            }
            if let Some(bid) = mbar.button(app, "write") {
                mbar.on(app, "write", move |app| {
                    app.defer_until_back(bid, move |app| {
                        features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                            d.memory_write_dialog(ide, app)
                        });
                    });
                });
            }
            let ed = app.create_control::<CodeEdit>(Some(me), sheet.id());
            app[ed].ctl.set_align(Align::Client);
            app[ed].set_read_only(true);
            app[ed].ctl.on_dbl_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                        d.memory_write_dialog(ide, app)
                    });
                });
            });
            self.ui.memory_text = Some(ed);
            self.ui.memory_address = Some(addr);
        }
        self.refresh_threads(ide, app);
        self.refresh_modules(ide, app);
        self.show_memory_text(app, &[]);
    }

    // ---- threads ---------------------------------------------------------------------------

    pub(super) fn refresh_threads(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.ui.threads else { return };
        app[t].items_mut().clear();
        if self.phase == Phase::Idle || self.session.is_none() {
            Self::hint(
                app,
                t,
                "The debugged program's threads appear here while it is paused.\nDouble-click one to switch to it: Call Stack, Locals and the editor show where it is.",
            );
        } else if self.threads.is_empty() {
            Self::hint(
                app,
                t,
                if self.phase == Phase::Paused {
                    "Waiting for the threads..."
                } else {
                    "The program is running: pause it (Debug > Pause) to see its threads."
                },
            );
        }
        for th in self.threads.clone() {
            let current = Some(th.id) == self.thread_id;
            let at = if current {
                self.frames
                    .first()
                    .map(|f| {
                        format!(
                            "   {}{}",
                            panes::display_name(&f.name),
                            f.path
                                .as_ref()
                                .map(|p| format!(
                                    "  {}:{}",
                                    p.file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_default(),
                                    f.line
                                ))
                                .unwrap_or_default()
                        )
                    })
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let n = app[t].items_mut().add(
                None,
                format!(
                    "{}{}  (id {}){at}",
                    if current { "> " } else { "  " },
                    th.name,
                    th.id
                ),
            );
            if let Some(node) = app[t].items_mut().get_mut(n) {
                node.data = th.id as u64;
                node.bold = current;
            }
        }
        let single = self.session.as_ref().is_some_and(|s| s.single_thread);
        if single {
            let n = app[t].items_mut().add(
                None,
                "Only the current thread runs (Run This Thread Only); the others stay frozen."
                    .to_string(),
            );
            if let Some(node) = app[t].items_mut().get_mut(n) {
                node.enabled = false;
            }
        }
        app[t].ctl.invalidate();
        ide.set_page_badge(
            app,
            PAGE_THREADS,
            (self.threads.len() > 1).then_some(self.threads.len()),
        );
    }

    fn switch_to_selected_thread(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.ui.threads else { return };
        let Some(id) = app[t]
            .selected()
            .and_then(|n| app[t].items().get(n))
            .map(|n| n.data as i64)
            .filter(|d| *d != 0)
        else {
            ide.set_status(app, "Select a thread first.");
            return;
        };
        self.switch_thread(ide, app, id);
    }

    /// Shows thread `id`: its stack, its frame's source and variables.
    pub fn switch_thread(&mut self, ide: &mut Ide, app: &mut App, id: i64) {
        if self.phase != Phase::Paused {
            return;
        }
        let name = self
            .threads
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| format!("{id}"));
        self.clear_visual(
            app,
            "Thread changed. Load data from the selected paused thread.",
        );
        self.thread_id = Some(id);
        self.frames.clear();
        self.frame_index = 0;
        self.epoch += 1;
        if let Some(s) = self.session.as_mut() {
            s.stack(id);
        }
        ide.set_status(
            app,
            format!("Thread {name}: steps and Continue now act on it."),
        );
        self.refresh_threads(ide, app);
        self.refresh_stack_pane(ide, app);
    }

    fn toggle_single_thread(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(s) = self.session.as_mut() else {
            ide.set_status(
                app,
                "Run This Thread Only applies to a program being debugged.",
            );
            return;
        };
        if !s.supports("supportsSingleThreadExecutionRequests") {
            ide.set_status(
                app,
                format!(
                    "{} runs every thread on each step (it cannot freeze threads).",
                    s.kind().name()
                ),
            );
            return;
        }
        s.single_thread = !s.single_thread;
        let on = s.single_thread;
        ide.set_status(
            app,
            if on {
                "Only the current thread runs on steps and Continue; the others stay frozen."
            } else {
                "Every thread runs again on steps and Continue."
            },
        );
        self.refresh_threads(ide, app);
    }

    // ---- modules ---------------------------------------------------------------------------

    pub(super) fn refresh_modules(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(t) = self.ui.modules else { return };
        app[t].items_mut().clear();
        let supported = self
            .session
            .as_ref()
            .is_some_and(|s| s.supports("supportsModulesRequest"));
        if self.modules.is_empty() {
            let text = match &self.session {
                None => "The executables and libraries the debugged program loaded appear here, with whether their symbols (debug information) were found.".to_string(),
                Some(s) if !supported => format!("{} does not list modules (CodeLLDB and lldb-dap do).", s.kind().name()),
                Some(_) => "Waiting for the modules...".to_string(),
            };
            Self::hint(app, t, &text);
        }
        let mut list = self.modules.clone();
        list.sort_by_key(|a| a.name.to_ascii_lowercase());
        for m in &list {
            let symbols = m.symbol_status.clone().unwrap_or_default();
            let mut text = format!("{}   {symbols}", m.name);
            if let Some(r) = &m.address_range {
                text.push_str(&format!("   {r}"));
            }
            if let Some(v) = &m.version {
                text.push_str(&format!("   version {v}"));
            }
            if let Some(p) = &m.path {
                text.push_str(&format!("   {p}"));
            }
            let n = app[t].items_mut().add(None, text);
            if let Some(node) = app[t].items_mut().get_mut(n) {
                // Ours (with debug information) in bold.
                node.bold = symbols.to_ascii_lowercase().contains("debug info")
                    || symbols.to_ascii_lowercase().contains("symbols loaded");
            }
        }
        app[t].ctl.invalidate();
        ide.set_page_badge(
            app,
            PAGE_MODULES,
            (!self.modules.is_empty()).then_some(self.modules.len()),
        );
    }

    /// The Modules pane's rows (tests).
    pub fn module_rows(&self, app: &App) -> Vec<String> {
        self.ui
            .modules
            .map(|t| {
                app[t]
                    .items()
                    .iter_depth_first()
                    .map(|(n, _)| {
                        app[t]
                            .items()
                            .get(n)
                            .map(|n| n.text.clone())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The Threads pane's rows (tests).
    pub fn thread_rows(&self, app: &App) -> Vec<String> {
        self.ui
            .threads
            .map(|t| {
                app[t]
                    .items()
                    .iter_depth_first()
                    .map(|(n, _)| {
                        app[t]
                            .items()
                            .get(n)
                            .map(|n| n.text.clone())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    // ---- memory ----------------------------------------------------------------------------

    fn show_memory_text(&mut self, app: &mut App, rows: &[String]) {
        let Some(ed) = self.ui.memory_text else {
            return;
        };
        let text = if rows.is_empty() {
            "The Memory view shows the paused program's bytes, 16 to a row, in hex and as text.\n\nIn Locals, right-click a variable > View Memory (or the View Memory button),\nor type an address (0x...) or an expression (&x) above and press Enter.\n".to_string()
        } else {
            rows.join("\n")
        };
        app[ed].set_text(&text);
    }

    /// View Memory of the selected Locals variable: where a pointer
    /// points, else where the variable is.
    pub(super) fn view_memory_of_selected(&mut self, ide: &mut Ide, app: &mut App) {
        if self.phase != Phase::Paused {
            ide.set_status(
                app,
                "View Memory shows a paused program's memory: stop at a breakpoint first.",
            );
            return;
        }
        let Some(v) = self.selected_local(app) else {
            // Nothing selected in Locals: the expression at the editor's caret.
            let expr = selection_or_word(ide, app);
            if expr.is_empty() {
                ide.set_status(app, "Select a variable in Locals (or put the caret on one in the editor), then View Memory.");
                return;
            }
            ide.show_page(app, PAGE_MEMORY);
            self.memory_go(ide, app, &format!("&{expr}"));
            return;
        };
        ide.show_page(app, PAGE_MEMORY);
        if let Some(a) = pointer_value(&v) {
            self.read_memory_at(ide, app, &format!("0x{a:X}"));
            return;
        }
        // A Vec, a String, a Box: their heap buffer (the elements), found
        // among the children.
        if v.reference != 0 {
            let tag = self.tag(Tag::MemoryProbe {
                var: v.clone(),
                queue: Vec::new(),
                asked: 1,
            });
            if let Some(s) = self.session.as_mut() {
                s.variables(v.reference, tag);
            }
            return;
        }
        // No children (GDB's String): its buffer's pointer field.
        if owns_heap_buffer(&v) {
            let name = v.evaluate_name.clone().unwrap_or(v.name.clone());
            let left = buffer_pointer_paths(&v)
                .iter()
                .map(|p| format!("{name}{p}"))
                .collect();
            self.memory_pointer_arrived(ide, app, v, left, Err(String::new()));
            return;
        }
        self.view_own_memory(ide, app, &v);
    }

    /// The memory a variable itself is in (its memory reference, else
    /// `&name`).
    fn view_own_memory(&mut self, ide: &mut Ide, app: &mut App, v: &Variable) {
        match &v.memory_reference {
            Some(r) => self.read_memory_at(ide, app, &r.clone()),
            // No address from the adapter: `&name` is asked for.
            None => self.memory_go(
                ide,
                app,
                &format!("&{}", v.evaluate_name.clone().unwrap_or(v.name.clone())),
            ),
        }
    }

    /// Children of a variable whose heap buffer View Memory looks for:
    /// the buffer's address when one of them gives it, else (for a type
    /// that owns one) the fields to look into next, a few levels deep;
    /// else the variable's own memory.
    pub(super) fn memory_probe_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        var: Variable,
        mut queue: Vec<i64>,
        asked: u8,
        children: &[Variable],
    ) {
        let owns = owns_heap_buffer(&var);
        if let Some(a) = heap_buffer(children, owns) {
            let what = if owns { "heap buffer" } else { "elements" };
            self.memory.note = Some(format!(
                ": {}'s {what} (&{} in the address box shows the variable itself)",
                var.name,
                var.evaluate_name.as_deref().unwrap_or(&var.name)
            ));
            self.read_memory_at(ide, app, &a);
            return;
        }
        if owns {
            queue.extend(
                children
                    .iter()
                    .filter(|c| c.reference != 0 && !c.name.starts_with('['))
                    .map(|c| c.reference),
            );
        }
        if asked < 8 && !queue.is_empty() {
            let next = queue.remove(0);
            let tag = self.tag(Tag::MemoryProbe {
                var,
                queue,
                asked: asked + 1,
            });
            if let Some(s) = self.session.as_mut() {
                s.variables(next, tag);
            }
            return;
        }
        if owns {
            let name = var.evaluate_name.clone().unwrap_or(var.name.clone());
            let left = buffer_pointer_paths(&var)
                .iter()
                .map(|p| format!("{name}{p}"))
                .collect();
            self.memory_pointer_arrived(ide, app, var, left, Err(String::new()));
            return;
        }
        self.view_own_memory(ide, app, &var);
    }

    /// One of the pointer field's paths evaluated: its address read, else
    /// the next path; none left, the variable's own memory.
    pub(super) fn memory_pointer_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        var: Variable,
        mut left: Vec<String>,
        result: Result<Variable, String>,
    ) {
        if let Some(a) = result
            .ok()
            .as_ref()
            .and_then(pointer_value)
            .filter(|a| *a != 0)
        {
            self.memory.note = Some(format!(
                ": {}'s heap buffer (&{} in the address box shows the variable itself)",
                var.name,
                var.evaluate_name.as_deref().unwrap_or(&var.name)
            ));
            self.read_memory_at(ide, app, &format!("0x{a:X}"));
            return;
        }
        if left.is_empty() {
            self.view_own_memory(ide, app, &var);
            return;
        }
        let expr = left.remove(0);
        let frame = self.frame_id();
        let tag = self.tag(Tag::MemoryPointer { var, left });
        if let Some(s) = self.session.as_mut() {
            s.evaluate(&expr, frame, "watch", tag);
        }
    }

    /// The Memory view's address box: an address, or an expression whose
    /// value (or memory reference) is one.
    pub fn memory_go(&mut self, ide: &mut Ide, app: &mut App, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if self
            .session
            .as_ref()
            .is_none_or(|s| !s.supports("supportsReadMemoryRequest"))
        {
            let who = self
                .session
                .as_ref()
                .map_or("Nothing is being debugged".to_string(), |s| {
                    format!("{} cannot read memory", s.kind().name())
                });
            ide.set_status(app, format!("{who}: the Memory view needs a paused program and an adapter that reads memory (CodeLLDB, lldb-dap)."));
            return;
        }
        if crate::debug::session::parse_address(text).is_some()
            && (text.starts_with("0x") || text.starts_with("0X"))
        {
            self.read_memory_at(ide, app, text);
            return;
        }
        let frame = self.frame_id();
        let tag = self.tag(Tag::MemoryAddress {
            expr: text.to_string(),
        });
        let adapted = self.adapter_expression(text);
        if let Some(s) = self.session.as_mut() {
            s.evaluate(&adapted, frame, "watch", tag);
        }
    }

    /// An evaluated address for the Memory view.
    pub(super) fn memory_expression_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        expr: &str,
        result: Result<Variable, String>,
    ) {
        match result {
            Ok(v) => match pointer_value(&v)
                .map(|a| format!("0x{a:X}"))
                .or(v.memory_reference.clone())
            {
                Some(r) => self.read_memory_at(ide, app, &r),
                None => ide.set_status(app, format!("{expr} = {}: not an address.", v.value)),
            },
            Err(e) => ide.set_status(app, format!("{expr}: {e}")),
        }
    }

    /// Reads [`MEMORY_BYTES`] at `reference`.
    pub fn read_memory_at(&mut self, ide: &mut Ide, app: &mut App, reference: &str) {
        if let Some(e) = self.ui.memory_address {
            app[e].set_text(reference);
        }
        self.memory.address = crate::debug::session::parse_address(reference);
        let tag = self.tag(Tag::Memory);
        if let Some(s) = self.session.as_mut() {
            s.read_memory(reference, 0, MEMORY_BYTES, tag);
        }
        ide.set_status(app, format!("Reading memory at {reference}..."));
    }

    fn memory_page(&mut self, ide: &mut Ide, app: &mut App, delta: i64) {
        let Some(a) = self.memory.address else {
            ide.set_status(app, "Type an address first.");
            return;
        };
        let next = (a as i64).saturating_add(delta).max(0) as u64;
        self.read_memory_at(ide, app, &format!("0x{next:X}"));
    }

    pub(super) fn memory_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        result: Result<MemoryBlock, String>,
    ) {
        match result {
            Ok(b) => {
                let address = if b.address != 0 || self.memory.address.is_none() {
                    b.address
                } else {
                    self.memory.address.unwrap_or(0)
                };
                self.memory.address = Some(address);
                self.memory.data = b.data.clone();
                self.memory.rows = if b.data.is_empty() && b.unreadable == 0 {
                    vec![format!("{address:016X}  (nothing could be read here)")]
                } else {
                    hex_dump(address, &b.data, b.unreadable)
                };
                let rows = self.memory.rows.clone();
                self.show_memory_text(app, &rows);
                let note = self.memory.note.take().unwrap_or_default();
                ide.set_status(
                    app,
                    format!(
                        "Memory at 0x{address:X}{note}: {} bytes{}.",
                        b.data.len(),
                        if b.unreadable > 0 {
                            format!(", {} unreadable", b.unreadable)
                        } else {
                            String::new()
                        }
                    ),
                );
            }
            Err(e) => {
                self.memory.note = None;
                ide.set_status(app, format!("The memory could not be read: {e}"));
            }
        }
    }

    /// The Memory view's Write: a dialog with the bytes of the caret's
    /// row (`0x...: 48 65 ...`), changed and written back.
    pub(super) fn memory_write_dialog(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(s) = self
            .session
            .as_ref()
            .filter(|_| self.phase == Phase::Paused)
        else {
            ide.set_status(
                app,
                "Memory is written while the program is paused: stop at a breakpoint first.",
            );
            return;
        };
        if !s.supports("supportsWriteMemoryRequest") {
            ide.set_status(
                app,
                format!(
                    "{} cannot write memory (no writeMemory): change values in Locals instead.",
                    s.kind().name()
                ),
            );
            return;
        }
        let Some(base) = self.memory.address.filter(|_| !self.memory.data.is_empty()) else {
            ide.set_status(
                app,
                "Show some memory first: View Memory in Locals, or an address above and Enter.",
            );
            return;
        };
        let row = self.ui.memory_text.map_or(0, |e| app[e].caret().line);
        let start = (row * 16).min(self.memory.data.len().saturating_sub(1) / 16 * 16);
        let end = (start + 16).min(self.memory.data.len());
        let initial = memory_edit_text(base + start as u64, &self.memory.data[start..end]);
        let Some(text) = input_dialog(
            app,
            "Write Memory",
            "Bytes to write at the address (hex, 48 65 6C), or a quoted text (\"Hi\\n\"). The program's memory changes at once:",
            &initial,
        ) else {
            return;
        };
        if text.trim() == initial {
            return;
        }
        match parse_memory_edit(&text, base + start as u64) {
            Ok((address, bytes)) => self.write_memory_at(ide, app, address, &bytes),
            Err(e) => ide.set_status(app, format!("Nothing was written: {e}.")),
        }
    }

    /// Writes `bytes` at `address` (then the view, Locals and the watches
    /// are read again).
    pub fn write_memory_at(&mut self, ide: &mut Ide, app: &mut App, address: u64, bytes: &[u8]) {
        let tag = self.tag(Tag::MemoryWrite {
            address,
            count: bytes.len(),
        });
        if let Some(s) = self.session.as_mut() {
            s.write_memory(&format!("0x{address:X}"), 0, bytes, tag);
        }
        ide.set_status(
            app,
            format!("Writing {} bytes at 0x{address:X}...", bytes.len()),
        );
    }

    pub(super) fn memory_written(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        address: u64,
        count: usize,
        result: Result<u64, String>,
    ) {
        match result {
            Ok(n) => {
                let short = if (n as usize) < count {
                    format!(" (of {count})")
                } else {
                    String::new()
                };
                self.console_line(
                    ide,
                    app,
                    &format!("Wrote {n} bytes{short} at 0x{address:X}."),
                );
                ide.set_status(app, format!("Wrote {n} bytes{short} at 0x{address:X}."));
                if let Some(a) = self.memory.address {
                    self.read_memory_at(ide, app, &format!("0x{a:X}"));
                }
                self.refresh_values(ide, app);
            }
            Err(e) => ide.set_status(
                app,
                format!("The memory at 0x{address:X} was not written: {e}"),
            ),
        }
    }

    /// The program's state changed under the paused frame (memory was
    /// written): Locals, the watches and the inline values are asked for
    /// again.
    pub(super) fn refresh_values(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(frame) = self.frame_id().filter(|_| self.phase == Phase::Paused) else {
            return;
        };
        self.clear_visual(app, "Values changed. Refresh to load a current snapshot.");
        // GDB keeps the values it showed for this stop (asked again, the
        // scopes say the same): each value shown is evaluated again in
        // place.
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.kind() == AdapterKind::Gdb)
        {
            let tree = self.ui.locals;
            let shown: Vec<(NodeId, String, String)> = self
                .ui
                .local_vars
                .iter()
                .filter(|(_, v)| v.reference == 0)
                .filter_map(|(n, v)| {
                    let top = tree
                        .and_then(|t| app[t].items().get(*n))
                        .is_some_and(|node| node.parent().is_none());
                    v.evaluate_name
                        .clone()
                        .or_else(|| top.then(|| v.name.clone()))
                        .map(|e| (*n, v.name.clone(), e))
                })
                .collect();
            for (node, name, expr) in shown {
                let tag = self.tag(Tag::Revalued { node, name });
                if let Some(s) = self.session.as_mut() {
                    s.evaluate(&expr, Some(frame), "watch", tag);
                }
            }
            self.evaluate_watches(ide, app);
            return;
        }
        self.epoch += 1;
        if let Some(s) = self.session.as_mut() {
            s.scopes(frame);
        }
        self.evaluate_watches(ide, app);
    }

    // ---- disassembly -----------------------------------------------------------------------

    /// Go To Disassembly: the selected frame's code as instructions, in a
    /// tab of the editor area.
    pub(super) fn show_disassembly(&mut self, ide: &mut Ide, app: &mut App) {
        let supported = self
            .session
            .as_ref()
            .is_some_and(|s| s.supports("supportsDisassembleRequest"));
        if self.phase != Phase::Paused {
            ide.set_status(app, "The Disassembly shows a paused program's instructions: stop at a breakpoint first.");
            return;
        }
        if !supported {
            ide.set_status(
                app,
                format!(
                    "{} cannot disassemble (CodeLLDB and lldb-dap can).",
                    self.session
                        .as_ref()
                        .map_or("The adapter", |s| s.kind().name())
                ),
            );
            return;
        }
        self.ensure_disasm_tab(ide, app);
        self.refresh_disassembly(ide, app);
    }

    /// A Locals value evaluated again (after a memory write, under GDB).
    pub(super) fn revalued(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        node: NodeId,
        name: &str,
        result: Result<Variable, String>,
    ) {
        let (Ok(v), Some(t)) = (result, self.ui.locals) else {
            return;
        };
        if !app[t].items().is_alive(node) {
            return;
        }
        let Some(var) = self
            .ui
            .local_vars
            .get_mut(&node)
            .filter(|var| var.name == name)
        else {
            return;
        };
        if var.value == v.value {
            return;
        }
        var.value = v.value.clone();
        // Top-level locals are shown as the language names them.
        let top = app[t]
            .items()
            .get(node)
            .is_some_and(|n| n.parent().is_none());
        let mut shown_var = var.clone();
        if top {
            shown_var.name = self.displayed_local(&shown_var.name);
        }
        let text = Self::variable_text(&shown_var);
        if let Some(n) = app[t].items_mut().get_mut(node) {
            n.text = text;
        }
        app[t].ctl.invalidate();
        let shown = self
            .session_support
            .map_or_else(|| name.to_string(), |s| s.local_name(name));
        if let Some(iv) = self.inline_vars.iter_mut().find(|(n, _)| *n == shown) {
            iv.1 = v.value;
            self.show_inline(ide, app);
        }
    }

    /// Brings the Disassembly tab to the front (when it is open); whether
    /// it is.
    pub(super) fn front_disassembly(&mut self, ide: &mut Ide, app: &mut App) -> bool {
        let (Some(pages), Some(d)) = (
            ide.editor_pages,
            self.disasm.as_ref().filter(|d| app.exists(d.sheet.id())),
        ) else {
            return false;
        };
        let sheet = d.sheet.id();
        if app[pages].active_page() != Some(sheet) {
            app.with_taken_as::<PageControl, _>(pages.id(), |app, pc| {
                pc.select_page(app, Some(sheet))
            });
            ide.editor_page_changed(app);
        }
        true
    }

    fn ensure_disasm_tab(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(pages) = ide.editor_pages else {
            return;
        };
        if self.front_disassembly(ide, app) {
            return;
        }
        let me = ide.me();
        let sheet = app.create_control::<TabSheet>(Some(me), pages.id());
        app[sheet].set_caption("Disassembly");
        let head = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[head];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(28);
            p.bevel_outer = BevelKind::None;
        }
        use crate::designer::ide::iconbar::{self, SEP, tool};
        let dbar = iconbar::icon_bar(app, me, head.id(), "Disasm", vec![
            tool("over", "step-forward", "Step Over Instruction", "", "run one instruction (Step Over steps by instruction while this tab is in front)").cmd(STEP_INSTRUCTION),
            tool("into", "arrow-down-to-line", "Step Into Instruction", "", "run one instruction, into calls").cmd(STEP_INTO_INSTRUCTION),
            SEP,
            tool("source", "file-code", "Go To Source", "", "back to the source line (the selected frame)"),
        ]);
        dbar.place(app, Rect::bounds(2, 0, dbar.width, 28));
        dbar.on(app, "source", move |app| {
            features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                d.disasm_go_to_source(ide, app)
            });
        });
        let x = 4 + dbar.width;
        let info = app.create_control::<Label>(Some(me), head.id());
        app[info].ctl.set_position(x + 6, 7);
        let editor = app.create_control::<CodeEdit>(Some(me), sheet.id());
        app[editor].ctl.set_align(Align::Client);
        app[editor].set_read_only(true);
        app[editor].ctl.on_dbl_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                    d.disasm_row_activated(ide, app)
                });
            });
        });
        // The glyph margin: instruction breakpoints.
        app[editor].set_gutter_hint(Some(
            Self::gutter_hint(ide).with_tooltip("Click to set an instruction breakpoint"),
        ));
        app[editor]
            .on_gutter_click
            .set(move |app, sender, a: &mut GutterClickArgs| {
                if a.area != GutterArea::Glyph || a.button != MouseButton::Left {
                    return;
                }
                a.handled = true;
                let (sid, row) = (sender.base().id(), a.line);
                app.defer_until_back(sid, move |app| {
                    features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                        d.toggle_instruction_breakpoint_row(ide, app, row)
                    });
                });
            });
        self.disasm = Some(DisasmTab {
            sheet,
            editor,
            info,
            rows: Vec::new(),
            ip: None,
        });
        app.with_taken_as::<PageControl, _>(pages.id(), |app, pc| {
            pc.select_page(app, Some(sheet.id()))
        });
        ide.editor_page_changed(app);
    }

    /// Asks for the selected frame's instructions (the tab is open).
    pub(super) fn refresh_disassembly(&mut self, _ide: &mut Ide, app: &mut App) {
        let Some(d) = &self.disasm else { return };
        if !app.exists(d.sheet.id()) {
            self.disasm = None;
            return;
        }
        let Some(ip) = self
            .selected_frame()
            .and_then(|f| f.instruction_pointer.clone())
        else {
            app[d.info]
                .ctl
                .set_caption("This frame has no instruction address.");
            return;
        };
        if self
            .session
            .as_ref()
            .is_none_or(|s| !s.supports("supportsDisassembleRequest"))
        {
            return;
        }
        let tag = self.tag(Tag::Disassembly { retry: true });
        if let Some(d) = self.disasm.as_mut() {
            d.ip = crate::debug::session::parse_address(&ip);
        }
        if let Some(s) = self.session.as_mut() {
            if s.kind() == AdapterKind::Gdb {
                s.disassemble(&ip, -GDB_BYTES_BEFORE, 0, DISASM_COUNT, tag);
            } else {
                s.disassemble(&ip, 0, -DISASM_BEFORE, DISASM_COUNT, tag);
            }
        }
    }

    pub(super) fn disassembly_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        result: Result<Vec<Instruction>, String>,
        retry: bool,
    ) {
        let frame_file = self.selected_frame().and_then(|f| f.path.clone());
        // Relative source paths (GDB's, as the compiler saw them): the
        // frame's file when it is that one, else in the program's folder.
        let base = self
            .last_launch
            .as_ref()
            .map(|l| l.dir.clone())
            .or_else(|| self.root.clone());
        let result = result.map(|list| {
            list.into_iter()
                .map(|mut i| {
                    i.path = i
                        .path
                        .map(|p| resolve_source(&p, frame_file.as_deref(), base.as_deref()));
                    i
                })
                .collect::<Vec<_>>()
        });
        let Some(d) = self.disasm.as_mut() else {
            return;
        };
        if !app.exists(d.sheet.id()) {
            self.disasm = None;
            return;
        }
        // The program counter is not among them (or the bytes before it
        // could not be read): asked again from it.
        if retry
            && let Some(ip) = d.ip
            && !result
                .as_ref()
                .is_ok_and(|list| list.iter().any(|i| i.address_value() == Some(ip)))
        {
            let tag = self.tag(Tag::Disassembly { retry: false });
            if let Some(s) = self.session.as_mut() {
                s.disassemble(&format!("0x{ip:X}"), 0, 0, DISASM_COUNT, tag);
            }
            return;
        }
        match result {
            Ok(list) => {
                let mut cache = SourceCache::default();
                d.rows =
                    disassembly_rows(&list, frame_file.as_deref(), &mut |p, l| cache.line(p, l));
                let text: String = d
                    .rows
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                app[d.editor].set_text(&text);
                let frame = self
                    .frames
                    .get(self.frame_index)
                    .map(|f| panes::display_name(&f.name))
                    .unwrap_or_default();
                let ip = d.ip;
                app[d.info].ctl.set_caption(format!(
                    "{frame}   {}",
                    ip.map(|a| format!("at 0x{a:X}")).unwrap_or_default()
                ));
                self.paint_disasm(ide, app, true);
            }
            Err(e) => {
                app[d.editor].set_text(&format!("The adapter could not disassemble here: {e}"));
            }
        }
    }

    /// The execution arrow on the instruction at the program counter, and
    /// the instruction breakpoints' dots.
    pub(super) fn mark_disasm_ip(&mut self, ide: &mut Ide, app: &mut App) {
        self.paint_disasm(ide, app, false);
    }

    /// [`mark_disasm_ip`](Self::mark_disasm_ip); `reveal`: scrolls to the
    /// arrow (new instructions; not when a breakpoint is toggled).
    fn paint_disasm(&mut self, ide: &mut Ide, app: &mut App, reveal: bool) {
        let Some(d) = self.disasm.as_ref().filter(|d| app.exists(d.sheet.id())) else {
            return;
        };
        let mut dec = Decorations::default();
        let row =
            d.ip.and_then(|ip| d.rows.iter().position(|r| r.address == Some(ip)));
        let dark = ide.dark_editors();
        for (i, r) in d.rows.iter().enumerate() {
            if r.source.is_some() {
                dec.backgrounds.push(LineBackground {
                    line: i,
                    color: if dark {
                        Color::Rgb(0x2A, 0x2D, 0x3A)
                    } else {
                        Color::Rgb(0xEE, 0xF1, 0xF8)
                    },
                });
            }
            if let Some(b) = r
                .address
                .and_then(|a| self.instr_bps.iter().find(|b| b.address == a))
            {
                let red = Color::Rgb(0xE0, 0x30, 0x30);
                let (glyph, color) = match () {
                    _ if !b.enabled => (GutterGlyph::Ring, red),
                    _ if b.verified == Some(false) => {
                        (GutterGlyph::Ring, Color::Rgb(0x90, 0x90, 0x90))
                    }
                    _ => (GutterGlyph::Dot, red),
                };
                let tip = format!(
                    "Instruction breakpoint at 0x{:X}{}",
                    b.address,
                    b.message
                        .as_deref()
                        .filter(|_| b.verified == Some(false))
                        .map(|m| format!(" (not set: {m})"))
                        .unwrap_or_default()
                );
                dec.gutter.push(
                    GutterMark::new(i, glyph, color)
                        .with_tooltip(tip)
                        .with_tag(b.id),
                );
                if row != Some(i) && b.enabled {
                    dec.backgrounds.push(LineBackground {
                        line: i,
                        color: if dark {
                            Color::Rgb(0x5A, 0x22, 0x22)
                        } else {
                            Color::Rgb(0xFF, 0xD8, 0xD8)
                        },
                    });
                }
            }
        }
        if let Some(i) = row.filter(|_| self.phase == Phase::Paused) {
            let (arrow, bg) = (
                Color::Rgb(0xF0, 0xC0, 0x00),
                if dark {
                    Color::Rgb(0x5A, 0x50, 0x10)
                } else {
                    Color::Rgb(0xFF, 0xF2, 0x9E)
                },
            );
            dec.gutter.push(
                GutterMark::new(i, GutterGlyph::Arrow, arrow)
                    .with_tooltip("The next instruction to run"),
            );
            dec.backgrounds.push(LineBackground { line: i, color: bg });
            dec.overview.push(OverviewMark {
                line: i,
                color: arrow,
                lane: OverviewLane::Full,
            });
            if reveal {
                app[d.editor].reveal(TextPos::new(i, 0), true);
            }
        }
        app[d.editor].set_decorations(LAYER, dec);
    }

    /// F5 in the Disassembly: an instruction breakpoint on the caret's
    /// instruction, or none.
    pub(super) fn toggle_instruction_breakpoint_at_caret(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(row) = self.disasm.as_ref().map(|d| app[d.editor].caret().line) else {
            return;
        };
        self.toggle_instruction_breakpoint_row(ide, app, row);
    }

    /// An instruction breakpoint on row `row` of the Disassembly (an
    /// instruction's; a source or symbol row: the instruction below it).
    pub fn toggle_instruction_breakpoint_row(&mut self, ide: &mut Ide, app: &mut App, row: usize) {
        let Some(d) = self.disasm.as_ref() else {
            return;
        };
        let Some((at, address)) = d
            .rows
            .iter()
            .enumerate()
            .skip(row)
            .find_map(|(i, r)| r.address.map(|a| (i, a)))
        else {
            ide.set_status(app, "Instruction breakpoints go on an instruction's row.");
            return;
        };
        // What it is in: the symbol and source rows above it.
        let above = &d.rows[..at];
        let symbol = above
            .iter()
            .rev()
            .find(|r| r.address.is_none() && r.source.is_none())
            .map(|r| r.text.trim_end_matches(':').to_string());
        let source = above
            .iter()
            .rev()
            .find_map(|r| r.source.clone())
            .map(|(p, l)| {
                format!(
                    "{}:{l}",
                    p.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                )
            });
        let label = [source, symbol]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ");
        self.toggle_instruction_breakpoint(ide, app, address, &label);
    }

    /// An instruction breakpoint at `address`, or none.
    pub fn toggle_instruction_breakpoint(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        address: u64,
        label: &str,
    ) {
        if let Some(i) = self.instr_bps.iter().position(|b| b.address == address) {
            self.instr_bps.remove(i);
            ide.set_status(
                app,
                format!("Instruction breakpoint at 0x{address:X} removed."),
            );
        } else {
            if self
                .session
                .as_ref()
                .is_none_or(|s| s.state() == SessionState::Ended)
            {
                ide.set_status(app, "Instruction breakpoints are set in a running program's Disassembly (its addresses change from run to run).");
                return;
            }
            if let Some(s) = self
                .session
                .as_ref()
                .filter(|s| !s.supports("supportsInstructionBreakpoints"))
            {
                ide.set_status(app, format!("{} has no instruction breakpoints (setInstructionBreakpoints); a source breakpoint on the line stops at its first instruction.", s.kind().name()));
                return;
            }
            let id = self
                .instr_bps
                .iter()
                .map(|b| b.id + 1)
                .max()
                .unwrap_or(INSTR_IDS);
            self.instr_bps.push(InstrBp {
                id,
                address,
                label: label.to_string(),
                enabled: true,
                verified: None,
                message: None,
            });
            ide.set_status(app, format!("Instruction breakpoint at 0x{address:X}: the program stops when it runs that instruction (for this session: addresses change from run to run)."));
        }
        self.instruction_breakpoints_changed(ide, app);
    }

    /// Sends the enabled instruction breakpoints; repaints.
    pub(super) fn instruction_breakpoints_changed(&mut self, ide: &mut Ide, app: &mut App) {
        let list: Vec<String> = self
            .instr_bps
            .iter()
            .filter(|b| b.enabled)
            .map(|b| format!("0x{:X}", b.address))
            .collect();
        if let Some(s) = self
            .session
            .as_mut()
            .filter(|s| s.supports("supportsInstructionBreakpoints"))
        {
            s.set_instruction_breakpoints(&list);
        }
        self.mark_disasm_ip(ide, app);
        self.refresh_breakpoints_pane(ide, app);
    }

    /// The program runs: the Disassembly's arrow goes.
    pub(super) fn disasm_running(&mut self, ide: &mut Ide, app: &mut App) {
        if self
            .disasm
            .as_ref()
            .is_some_and(|d| app.exists(d.sheet.id()))
        {
            self.mark_disasm_ip(ide, app);
        }
    }

    /// Whether the Disassembly tab is the editor area's page in front.
    pub(super) fn disasm_active(&self, ide: &Ide, app: &App) -> bool {
        let (Some(d), Some(pc)) = (&self.disasm, ide.editor_pages) else {
            return false;
        };
        app.exists(d.sheet.id()) && app[pc].active_page() == Some(d.sheet.id())
    }

    pub(super) fn close_disassembly(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        page: ComponentId,
    ) -> bool {
        let Some(d) = self.disasm.as_ref().filter(|d| d.sheet.id() == page) else {
            return false;
        };
        let sheet = d.sheet;
        self.disasm = None;
        let pages = ide.editor_pages;
        let next = pages.and_then(|p| {
            let all = app[p].pages(app);
            let at = all.iter().position(|id| *id == page)?;
            all.get(at.saturating_sub(1))
                .copied()
                .filter(|id| *id != page)
                .or_else(|| all.get(at + 1).copied())
        });
        app.destroy(sheet.id());
        if let Some(pc) = pages {
            app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, next));
        }
        ide.editor_page_changed(app);
        true
    }

    /// A double-clicked Disassembly row: a source row opens its line.
    fn disasm_row_activated(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(d) = &self.disasm else { return };
        let line = app[d.editor].caret().line;
        let src = d.rows.get(line).and_then(|r| r.source.clone()).or_else(|| {
            d.rows[..line.min(d.rows.len())]
                .iter()
                .rev()
                .find_map(|r| r.source.clone())
        });
        if let Some((p, l)) = src.filter(|(p, _)| p.is_file()) {
            ide.open_file(app, &p, Some(TextPos::new(l.saturating_sub(1), 0)));
        }
    }

    fn disasm_go_to_source(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some((p, l, _)) = self.exec.clone() {
            ide.open_file(app, &p, Some(TextPos::new(l, 0)));
        } else {
            ide.set_status(app, "This frame has no source line.");
        }
    }

    /// The Disassembly's text (tests).
    pub fn disassembly_text(&self, app: &App) -> Option<String> {
        self.disasm
            .as_ref()
            .filter(|d| app.exists(d.sheet.id()))
            .map(|d| app[d.editor].text())
    }

    /// The Disassembly's row with the execution arrow (tests).
    pub fn disassembly_ip_row(&self, app: &App) -> Option<usize> {
        let d = self.disasm.as_ref()?;
        (0..d.rows.len()).find(|i| {
            app[d.editor]
                .gutter_marks_at(*i)
                .iter()
                .any(|(_, m)| m.glyph == GutterGlyph::Arrow)
        })
    }

    /// The Memory view's rows (tests).
    pub fn memory_rows(&self) -> &[String] {
        &self.memory.rows
    }
}

/// A source path as the adapter names it, made absolute: a relative one
/// (`src/main.rs`) is the frame's file when that ends with it, else in
/// `base` (the program's folder).
pub fn resolve_source(p: &Path, frame_file: Option<&Path>, base: Option<&Path>) -> PathBuf {
    if p.is_absolute() {
        return p.to_path_buf();
    }
    if let Some(f) = frame_file.filter(|f| f.ends_with(p)) {
        return f.to_path_buf();
    }
    base.map(|b| b.join(p))
        .filter(|j| j.is_file())
        .unwrap_or_else(|| p.to_path_buf())
}

/// Whether `v`'s type owns a buffer on the heap (View Memory shows the
/// buffer, not the struct that points to it).
pub fn owns_heap_buffer(v: &Variable) -> bool {
    let t = v.type_name.as_deref().unwrap_or_default();
    // Without its path: `alloc::vec::Vec<i32, ...>` is `Vec<i32, ...>`.
    let (head, tail) = t.split_at(t.find('<').unwrap_or(t.len()));
    let t = format!("{}{tail}", head.rsplit("::").next().unwrap_or(head));
    [
        "Vec<",
        "VecDeque<",
        "String",
        "Box<",
        "Rc<",
        "Arc<",
        "PathBuf",
        "OsString",
        "CString",
        "BinaryHeap<",
        "seq[",
        "string",
        "ArrayList",
        "&str",
        "&[",
        "ref$<str",
        "ref$<slice",
        "&mut [",
        "[]",
    ]
    .iter()
    .any(|k| t.starts_with(k))
}

/// Where the standard library keeps a buffer's pointer (Rust 1.80 and
/// later first, then older layouts): the fields after the variable's name.
pub fn buffer_pointer_paths(v: &Variable) -> &'static [&'static str] {
    let t = v.type_name.as_deref().unwrap_or_default();
    let (head, _) = t.split_at(t.find('<').unwrap_or(t.len()));
    match head.rsplit("::").next().unwrap_or(head) {
        "Vec" => &[
            ".buf.inner.ptr.pointer.pointer",
            ".buf.ptr.pointer.pointer",
            ".buf.ptr.pointer",
        ],
        "String" | "PathBuf" | "OsString" => &[
            ".vec.buf.inner.ptr.pointer.pointer",
            ".vec.buf.ptr.pointer.pointer",
            ".inner.inner.inner.buf.inner.ptr.pointer.pointer",
        ],
        "Box" | "Rc" | "Arc" => &[".pointer.pointer", ".ptr.pointer", ".0.pointer"],
        _ => &[],
    }
}

/// Where a variable's elements are, from its children: the first
/// element's memory (`[0]`, as CodeLLDB and GDB show a Vec's elements),
/// else (`pointers`: for a type that owns a heap buffer) a field that is a
/// pointer (`ptr`, `pointer`, `data_ptr`, as the raw `Vec` struct has it).
pub fn heap_buffer(children: &[Variable], pointers: bool) -> Option<String> {
    if let Some(r) = children
        .iter()
        .find(|c| c.name == "[0]")
        .and_then(|c| c.memory_reference.clone())
    {
        return Some(r);
    }
    if !pointers {
        return None;
    }
    // Only these: a Box's children can be its value's own fields.
    let named = |c: &&Variable| {
        matches!(
            c.name.as_str(),
            "ptr" | "pointer" | "data_ptr" | "data" | "items" | "buf" | "p"
        )
    };
    children
        .iter()
        .filter(named)
        .find_map(pointer_value)
        .filter(|a| *a != 0)
        .map(|a| format!("0x{a:X}"))
}

/// A pointer's value: the address it holds (`0x...` at the start of the
/// value, for a type that is a pointer or a reference).
pub fn pointer_value(v: &Variable) -> Option<u64> {
    let t = v.type_name.as_deref().unwrap_or_default();
    let pointer = t.ends_with('*')
        || t.starts_with('&')
        || t.starts_with("NonNull<")
        || t.contains("::NonNull<")
        || t.starts_with("Unique<")
        || t.contains("::Unique<")
        || t.starts_with("ref$<")
        || t.starts_with("ref_mut$<")
        || t.starts_with("ptr_const$<")
        || t.starts_with("ptr_mut$<")
        || t.starts_with("*const")
        || t.starts_with("*mut");
    let first = v.value.split_whitespace().next()?;
    if !pointer || !(first.starts_with("0x") || first.starts_with("0X")) {
        return None;
    }
    crate::debug::session::parse_address(first.trim_end_matches(','))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(name: &str, value: &str, ty: &str, reference: i64, memory: Option<&str>) -> Variable {
        Variable {
            name: name.into(),
            value: value.into(),
            type_name: Some(ty.into()),
            reference,
            evaluate_name: None,
            memory_reference: memory.map(str::to_string),
            named_variables: None,
            indexed_variables: None,
        }
    }

    #[test]
    fn view_memory_finds_a_heap_buffer() {
        // CodeLLDB and GDB: a Vec's elements, the first with its address.
        let elems = [
            var("[0]", "1", "i32", 0, Some("0x55555b6cd0")),
            var("[1]", "2", "i32", 0, Some("0x55555b6cd4")),
        ];
        assert_eq!(heap_buffer(&elems, false).as_deref(), Some("0x55555b6cd0"));
        // The raw struct (lldb-dap without formatters): a pointer field.
        let raw = [
            var("cap", "3", "usize", 0, None),
            var(
                "ptr",
                "0x000055555b6cd0",
                "core::ptr::non_null::NonNull<u8> *",
                0,
                None,
            ),
        ];
        assert_eq!(heap_buffer(&raw, true).as_deref(), Some("0x55555B6CD0"));
        assert_eq!(
            heap_buffer(&[var("pointer", "0x10", "*const u8", 0, None)], true).as_deref(),
            Some("0x10")
        );
        // A struct that does not own a buffer: its own memory, not where
        // its pointer field points.
        assert_eq!(
            heap_buffer(&[var("pointer", "0x10", "*const u8", 0, None)], false),
            None
        );
        // Nothing that points: a field to look into next.
        assert_eq!(
            heap_buffer(
                &[
                    var("buf", "{...}", "alloc::raw_vec::RawVec<i32>", 7, None),
                    var("len", "3", "usize", 0, None)
                ],
                true
            ),
            None
        );
        assert!(owns_heap_buffer(&var(
            "v",
            "size=3",
            "alloc::vec::Vec<i32, alloc::alloc::Global>",
            9,
            None
        )));
        assert!(owns_heap_buffer(&var(
            "s",
            "\"hi\"",
            "alloc::string::String",
            9,
            None
        )));
        assert!(owns_heap_buffer(&var("b", "", "Box<Order>", 9, None)));
        assert!(!owns_heap_buffer(&var(
            "o",
            "{...}",
            "orders::Order",
            9,
            None
        )));
        assert!(!owns_heap_buffer(&var("n", "5", "i32", 0, None)));
        assert_eq!(
            buffer_pointer_paths(&var(
                "v",
                "",
                "alloc::vec::Vec<i32, alloc::alloc::Global>",
                9,
                None
            ))[0],
            ".buf.inner.ptr.pointer.pointer"
        );
        assert!(buffer_pointer_paths(&var("o", "", "orders::Order", 9, None)).is_empty());
        // GDB's relative source paths.
        let frame = Path::new("/p/proj/src/main.rs");
        assert_eq!(
            resolve_source(Path::new("src/main.rs"), Some(frame), None),
            frame
        );
        assert_eq!(
            resolve_source(Path::new("/abs/x.rs"), Some(frame), None),
            Path::new("/abs/x.rs")
        );
        assert_eq!(
            resolve_source(
                Path::new("src/lib.rs"),
                Some(frame),
                Some(Path::new("/nowhere"))
            ),
            Path::new("src/lib.rs")
        );
    }
}
