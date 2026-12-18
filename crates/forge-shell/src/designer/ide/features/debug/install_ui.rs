//! Debug > Download Debug Adapter (and the offer when none is found):
//! CodeLLDB's latest release is looked up, the user sees its address, size
//! and checksum and says yes, then it is downloaded, checked and unpacked
//! into Final Forge's folder (`crate::debug::install`), on a worker
//! thread; the idle tick reports.

use super::*;
use crate::debug::install::{self, Release};

/// Where a fetch is.
pub enum Fetch {
    Querying,
    Found(Result<Release, String>),
    /// Downloading: the last progress line.
    Working(String),
    Done(Result<PathBuf, String>),
}

impl DebugFeature {
    /// Looks up CodeLLDB's latest release (then asks); `then_start`:
    /// start debugging once it is installed.
    pub(super) fn offer_download(&mut self, ide: &mut Ide, app: &mut App, then_start: bool) {
        if self.fetch.is_some() {
            ide.set_status(
                app,
                "CodeLLDB is being fetched already (see the status bar).",
            );
            return;
        }
        if install::platform_assets().is_empty() {
            ide.set_status(app, "CodeLLDB publishes no package for this platform: install lldb-dap or GDB (Debug > Debugger Setup says how).");
            return;
        }
        if let Some(found) = install::installed_codelldb() {
            let r = app.message_dlg("Download Debug Adapter", &format!("CodeLLDB is installed already:\n{}\n\nLook for a newer release and replace it?", found.display()), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
            if r != ModalResult::Yes {
                return;
            }
        }
        self.start_after_fetch = then_start;
        let state = Arc::new(Mutex::new(Fetch::Querying));
        let s2 = state.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(install::query_latest)
                .unwrap_or_else(|_| Err("the lookup failed unexpectedly".into()));
            *s2.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Fetch::Found(r);
        });
        self.fetch = Some(state);
        ide.set_status(
            app,
            format!(
                "Looking up the latest CodeLLDB release ({})...",
                install::LATEST_URL
            ),
        );
        ide.set_status_item(app, "debug", "Debug: looking up CodeLLDB");
    }

    /// Whether CodeLLDB is being looked up or fetched.
    pub fn fetching(&self) -> bool {
        self.fetch.is_some()
    }

    /// The idle tick: what the fetch did.
    pub fn poll_fetch(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(state) = self.fetch.clone() else {
            return;
        };
        let step = {
            let mut g = state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match &mut *g {
                Fetch::Querying => None,
                // A new progress line, once (the worker replaces it).
                Fetch::Working(line) if line.is_empty() => None,
                Fetch::Working(line) => Some(Err(std::mem::take(line))),
                Fetch::Found(_) | Fetch::Done(_) => {
                    Some(Ok(std::mem::replace(&mut *g, Fetch::Querying)))
                }
            }
        };
        match step {
            None => {}
            Some(Err(progress)) => {
                ide.set_status_item(app, "debug", "Debug: fetching CodeLLDB");
                ide.set_status(app, progress);
            }
            Some(Ok(Fetch::Found(Err(e)))) => {
                self.fetch = None;
                ide.set_status_item(app, "debug", "");
                self.console_line(
                    ide,
                    app,
                    &format!("CodeLLDB's release could not be looked up: {e}"),
                );
                ide.set_status(
                    app,
                    format!("CodeLLDB's release could not be looked up: {e}"),
                );
            }
            Some(Ok(Fetch::Found(Ok(release)))) => {
                ide.set_status_item(app, "debug", "");
                let Some(dest) = install::codelldb_dir() else {
                    self.fetch = None;
                    return;
                };
                let Some(h) = &release.sha256 else {
                    self.fetch = None;
                    let e = format!(
                        "GitHub publishes no SHA-256 for {} {}: it cannot be checked, so it is not downloaded. Install lldb-dap or GDB instead (Debug > Debugger Setup says how).",
                        release.name, release.version
                    );
                    self.console_line(ide, app, &e);
                    ide.set_status(app, e);
                    return;
                };
                let check =
                    format!("SHA-256 (published by GitHub, checked after the download):\n{h}");
                let text = format!(
                    "Download CodeLLDB {} (the debug adapter of the CodeLLDB extension for VS Code, MIT license)?\n\nFrom: {}\nSize: {:.1} MB\n{check}\n\nIt is unpacked into\n{}\nand used from there; nothing is installed system-wide, and Tools > Options > Debugger can point elsewhere.",
                    release.version,
                    release.url,
                    release.size as f64 / 1_048_576.0,
                    dest.display()
                );
                let r = app.message_dlg(
                    "Download Debug Adapter",
                    &text,
                    MsgDlgType::Confirmation,
                    MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                );
                if r != ModalResult::Yes {
                    self.fetch = None;
                    ide.set_status(app, "CodeLLDB was not downloaded.");
                    return;
                }
                self.console_line(
                    ide,
                    app,
                    &format!(
                        "Downloading CodeLLDB {} from {}",
                        release.version, release.url
                    ),
                );
                *state
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                    Fetch::Working(String::new());
                let s2 = state.clone();
                std::thread::spawn(move || {
                    let s3 = s2.clone();
                    let report = move |line: String| {
                        *s3.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                            Fetch::Working(line);
                    };
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        install::download_and_install(&release, &dest, &report)
                    }))
                    .unwrap_or_else(|_| Err("the download failed unexpectedly".into()));
                    *s2.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Fetch::Done(r);
                });
            }
            Some(Ok(Fetch::Done(r))) => {
                self.fetch = None;
                ide.set_status_item(app, "debug", "");
                match r {
                    Ok(exe) => {
                        self.console_line(
                            ide,
                            app,
                            &format!("CodeLLDB is installed: {}", exe.display()),
                        );
                        ide.set_status(
                            app,
                            format!(
                                "CodeLLDB is installed ({}). Debug > Start Debugging uses it.",
                                exe.display()
                            ),
                        );
                        if std::mem::take(&mut self.start_after_fetch) {
                            self.start(ide, app, None);
                        }
                    }
                    Err(e) => {
                        self.console_line(ide, app, &format!("CodeLLDB was not installed: {e}"));
                        ide.set_status(app, format!("CodeLLDB was not installed: {e}"));
                    }
                }
            }
            Some(Ok(_)) => {}
        }
    }
}
