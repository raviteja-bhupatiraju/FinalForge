//! The Project menu: the project's widgetset (GTK or the platform's), the
//! GTK runtime for Windows, removing a unit from the project.

use std::path::Path;

use super::*;
use crate::designer::{codegen, gtk_runtime};

impl Ide {
    /// Project > Use GTK Widgetset: GTK on Windows too, or the platform's.
    pub fn toggle_gtk(&mut self, app: &mut App) {
        let Some(dir) = self.current_project(app) else {
            self.set_status(app, "The widgetset is a project's: open one first.");
            return;
        };
        let manifest = dir.join("Cargo.toml");
        if !manifest.exists() {
            let name = crate::lang::of_project(&dir).map_or("This", |l| l.name());
            self.set_status(app, format!("{name} programs use the platform's widgetset (Win32 on Windows, GTK on Linux); the GTK choice is a Rust project's."));
            return;
        }
        // Unsaved edits in its tab go to disk first (the reload below would drop them).
        if !self.flush_doc(app, &manifest) {
            self.set_status(
                app,
                format!(
                    "{} has unsaved changes that could not be saved; nothing was changed in it.",
                    manifest.display()
                ),
            );
            return;
        }
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            return;
        };
        let gtk = codegen::project_widgetset(&text) != "gtk";
        let text = codegen::with_project_widgetset(&text, gtk).unwrap_or(text);
        let features = codegen::project_features(&dir, &dir.join("src").join("main.rs"), &text);
        let text = codegen::lean_ccl_dependency(&text, &features).unwrap_or(text);
        let text = codegen::with_unix_gtk(&text).unwrap_or(text);
        if let Err(e) = ccl::fsutil::write_atomic(&manifest, text) {
            self.set_status(app, format!("Could not change {}: {e}", manifest.display()));
            return;
        }
        self.reload_doc(app, &manifest);
        self.show_project_options(app);
        if gtk && cfg!(windows) && gtk_runtime::installed().is_none() {
            let r = app.message_dlg(
                "Final Forge",
                "The program now uses GTK.  On Windows it needs the GTK 3 runtime, which Final Forge fetches and keeps for you (about 300 MB to download, 60 MB kept; nothing is installed).\n\nFetch it now?",
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r == ModalResult::Yes {
                self.fetch_gtk_runtime(app);
                return;
            }
        }
        self.set_status(
            app,
            if gtk {
                "The program uses GTK (on Linux it always does)."
            } else {
                "The program uses the platform's widgetset (Win32 on Windows, GTK on Linux)."
            },
        );
    }

    /// The Project menu's check marks, for the open project.
    pub fn show_project_options(&mut self, app: &mut App) {
        let gtk = self
            .project_root
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join("Cargo.toml")).ok())
            .is_some_and(|t| codegen::project_widgetset(&t) == "gtk");
        self.set_toggle(app, IdeCommand::UseGtk, gtk);
    }

    /// Project > Fetch GTK Runtime: the Windows runtime, on a worker
    /// thread, its progress in the Messages pane.
    pub fn fetch_gtk_runtime(&mut self, app: &mut App) {
        if !cfg!(windows) {
            self.set_status(app, "GTK is the system's here: install it with the system's packages (libgtk-3-0 / gtk3).");
            return;
        }
        if let Some(r) = gtk_runtime::installed() {
            self.set_status(app, format!("The GTK runtime is in {}.", r.display()));
            return;
        }
        self.show_bottom_page(app, self.messages_page);
        self.add_message(app, "Fetching the GTK 3 runtime...".into(), None);
        let (sender, me) = (app.sender(), self.me());
        std::thread::spawn(move || {
            let s = sender.clone();
            let report = move |line: String| {
                s.queue(move |app| {
                    // Wait for the IDE when a dialog has it (SHELL-14).
                    app.defer_until_back(me, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.add_message(app, line.clone(), None);
                            ide.set_status(app, line);
                        });
                    });
                });
            };
            let r = gtk_runtime::fetch(&report);
            sender.queue(move |app| {
                app.defer_until_back(me, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        let msg = match r {
                            Ok(dir) => format!(
                                "The GTK runtime is ready in {}; GTK programs run with it.",
                                dir.display()
                            ),
                            Err(e) => format!("[GTK Error] Could not fetch the GTK runtime: {e}"),
                        };
                        ide.add_message(app, msg.clone(), None);
                        ide.set_status(app, msg);
                    });
                });
            });
        });
    }

    /// Project > Remove from Project: a unit leaves the main file
    /// (`main.rs`, a Nim or Zig program's main module; its files stay).
    pub fn remove_from_project(&mut self, app: &mut App) {
        let Some(dir) = self.current_project(app) else {
            return;
        };
        let units = crate::lang::form_units_for(&dir);
        let Some(main) = units.main_file(&dir) else {
            return;
        };
        let file = main
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        if !self.flush_doc(app, &main) {
            self.set_status(
                app,
                format!(
                    "{} has unsaved changes that could not be saved; nothing was changed in it.",
                    main.display()
                ),
            );
            return;
        }
        let Ok(text) = std::fs::read_to_string(&main) else {
            return;
        };
        let modules = units.project_units(&text);
        if modules.is_empty() {
            self.set_status(
                app,
                format!("{file} lists no units (it has no rust-studio: lines)."),
            );
            return;
        }
        let Some(i) = quick_pick_dialog(
            app,
            "Remove from Project",
            "The unit to remove (its files are kept)",
            modules.clone(),
            false,
        ) else {
            return;
        };
        let rfm = dir.join("src").join(format!("{}.rfm", modules[i]));
        if let Some(w) = self.uses_delete_warning(app, &rfm) {
            let r = app.message_dlg(
                "Final Forge",
                &format!("Remove {} from the project?\n\n{w}", modules[i]),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r != ModalResult::Yes {
                return;
            }
        }
        match units
            .remove_project_unit(&text, &modules[i])
            .map(|t| ccl::fsutil::write_atomic(&main, t))
        {
            Some(Ok(())) => {
                self.reload_doc(app, &main);
                self.set_status(
                    app,
                    format!(
                        "{} is no longer in the project; its files are still in {}.",
                        modules[i],
                        Path::new("src").display()
                    ),
                );
            }
            Some(Err(e)) => self.set_status(app, format!("Could not change {file}: {e}")),
            None => {}
        }
    }
}
