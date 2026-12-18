//! Web development: F9 on a web project, and the web language servers'
//! installation (the languages themselves are `crate::lang::web`).
//!
//! * F9 (Run > Run) on an HTML file, or in a JavaScript project (a folder
//!   with `package.json`, `jsconfig.json` or `tsconfig.json`): a project
//!   whose `package.json` has a `start` script runs `npm start` in a
//!   terminal tab; otherwise the folder is served on a local address
//!   ([`StaticServer`]) and the page (the HTML file being edited, else
//!   `index.html`) opens in the browser.  A JavaScript file outside any
//!   project runs with `node` in a terminal tab.  Projects of other
//!   languages keep their own F9.
//! * Tools > Install Web Language Servers runs `npm install --global` of
//!   the HTML, CSS, JSON and TypeScript servers (Output shows it), then
//!   starts them for the open files.  Opening a web file whose server is
//!   missing offers it in a bar over the editor (the `setup` feature).
//! * Run > Stop Web Servers stops the local servers (they also stop with
//!   Final Forge).

use super::*;
use crate::designer::build::RunEvent;
use crate::lang::Toolchain;
use crate::lang::web::{self, serve::StaticServer};

pub const INSTALL: &str = "Web.InstallServers";
pub const STOP: &str = "Web.StopServers";

/// What F9 does in a web project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebRun {
    /// Serves folder `root` and opens `page` in the browser.
    Serve { root: PathBuf, page: PathBuf },
    /// `npm start` in `dir`.
    NpmStart(PathBuf),
    /// `node file`.
    Node(PathBuf),
}

/// F9's action for the project in `root` (if any) with `active` in the
/// editor (`None`: not a web project's or file's F9).
pub fn web_run(root: Option<&Path>, active: Option<&Path>) -> Option<WebRun> {
    let is = |p: &Path, id: &str| crate::lang::for_path(p).is_some_and(|l| l.id() == id);
    let project = root.and_then(|r| crate::lang::of_project(r).map(|l| (r, l.id())));
    // An HTML page is shown, whatever the project: from the project folder
    // when it is in it (its links to the project's files work), else from
    // its own.
    if let Some(page) = active.filter(|p| is(p, "html")) {
        let root = root
            .filter(|r| page.starts_with(r))
            .map(Path::to_path_buf)
            .or_else(|| page.parent().map(Path::to_path_buf))?;
        return Some(WebRun::Serve {
            root,
            page: page.to_path_buf(),
        });
    }
    match project {
        Some((root, "javascript")) => {
            if web::start_script(root).is_some() {
                return Some(WebRun::NpmStart(root.to_path_buf()));
            }
            let index = root.join("index.html");
            if index.is_file() {
                return Some(WebRun::Serve {
                    root: root.to_path_buf(),
                    page: index,
                });
            }
            match active.filter(|p| is(p, "javascript")) {
                Some(file) => Some(WebRun::Node(file.to_path_buf())),
                None => Some(WebRun::Serve {
                    root: root.to_path_buf(),
                    page: root.to_path_buf(),
                }),
            }
        }
        // Another language's project keeps its F9.
        Some(_) => None,
        None => active
            .filter(|p| is(p, "javascript"))
            .map(|f| WebRun::Node(f.to_path_buf())),
    }
}

#[derive(Default)]
pub struct WebFeature {
    /// The folders being served.
    servers: Vec<StaticServer>,
    /// The address F9 last opened.
    last_url: Option<String>,
    /// The npm installation running.
    installing: Option<crate::designer::build::Job>,
}

impl WebFeature {
    /// The address F9 last opened (or would have, without a browser).
    pub fn last_url(&self) -> Option<&str> {
        self.last_url.as_deref()
    }

    /// The local servers' folders.
    pub fn served(&self) -> Vec<PathBuf> {
        self.servers
            .iter()
            .map(|s| s.root().to_path_buf())
            .collect()
    }

    fn run(&mut self, ide: &mut Ide, app: &mut App, how: WebRun) {
        if !ide.save_modified_docs(app) {
            return;
        }
        match how {
            WebRun::Serve { root, page } => {
                let i = match self.servers.iter().position(|s| s.serves(&root)) {
                    Some(i) => i,
                    None => match StaticServer::start(&root) {
                        Ok(s) => {
                            self.servers.push(s);
                            self.servers.len() - 1
                        }
                        Err(e) => {
                            ide.set_status(app, format!("Could not serve {}: {e}", root.display()));
                            return;
                        }
                    },
                };
                let url = self.servers[i].url_of(&page);
                let opened = browser_allowed(ide) && ccl::utils::open_url(&url);
                ide.set_status(
                    app,
                    format!(
                        "Serving {} at {url}{} (Run > Stop Web Servers stops it).",
                        root.display(),
                        if opened {
                            ", opened in the browser"
                        } else {
                            ""
                        }
                    ),
                );
                self.last_url = Some(url);
            }
            WebRun::NpmStart(dir) => {
                let node = ide.settings.tool_paths("javascript").toolchain;
                let Some(npm) = web::find_npm(&node) else {
                    ide.set_status(
                        app,
                        format!("npm was not found. {}", web::Node.install_hint()),
                    );
                    return;
                };
                ide.with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
                    t.run_program(
                        ide,
                        app,
                        "npm start",
                        &npm,
                        vec!["start".into()],
                        (&dir, &[]),
                    )
                });
            }
            WebRun::Node(file) => {
                let Some(node) = web::find_node(&ide.settings.tool_paths("javascript").toolchain)
                else {
                    ide.set_status(app, web::Node.install_hint());
                    return;
                };
                let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
                let name = file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ide.with_feature::<super::terminal::TerminalFeature, _>(app, |t, ide, app| {
                    t.run_program(
                        ide,
                        app,
                        &format!("node {name}"),
                        &node,
                        vec![file.to_string_lossy().into_owned()],
                        (&dir, &[]),
                    )
                });
            }
        }
    }

    /// Tools > Install Web Language Servers.
    fn install(&mut self, ide: &mut Ide, app: &mut App) {
        if self.installing.as_ref().is_some_and(|j| j.is_running()) {
            ide.set_status(
                app,
                "The web language servers are being installed (see Output).",
            );
            return;
        }
        let Some(npm) = web::find_npm(&ide.settings.tool_paths("javascript").toolchain) else {
            app.message_dlg(
                "Install Web Language Servers",
                &format!(
                    "npm was not found: the web language servers are npm packages.\n\n{}",
                    web::Node.install_hint()
                ),
                MsgDlgType::Information,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
            return;
        };
        if let Some(lb) = ide.output {
            app[lb].items_mut().clear();
        }
        ide.add_output(
            app,
            format!("> {} {}", npm.display(), web::install_args().join(" ")),
        );
        ide.show_bottom_page(app, ide.output_page);
        ide.set_status(app, "Installing the web language servers with npm...");
        let (sender, me) = (app.sender(), ide.component_id());
        let dir = crate::lang::home_dir().unwrap_or_else(std::env::temp_dir);
        self.installing = Some(crate::designer::build::start_run(
            &npm,
            &dir,
            &web::install_args(),
            move |ev| {
                sender.queue(move |app| {
                    with_feature::<WebFeature, _>(app, me, |f, ide, app| {
                        f.install_event(ide, app, ev)
                    });
                });
            },
        ));
    }

    fn install_event(&mut self, ide: &mut Ide, app: &mut App, ev: RunEvent) {
        match ev {
            RunEvent::Stdout(l) | RunEvent::Stderr(l) => ide.add_output(app, l),
            RunEvent::Exited(code) => {
                self.installing = None;
                if code == Some(0) {
                    ide.add_output(app, "The web language servers are installed.".into());
                    ide.set_status(
                        app,
                        "Installed the web language servers; they start for the open files.",
                    );
                    restart_servers(ide, app);
                } else {
                    ide.set_status(app, format!("npm could not install the web language servers (exit code {}): see Output.", code.map_or_else(|| "none".into(), |c| c.to_string())));
                }
            }
        }
    }
}

/// Opening a browser (or a dialog) is for a real session, not tests.
fn browser_allowed(ide: &Ide) -> bool {
    ide.settings_file.is_some() && std::env::var_os("FINAL_FORGE_NO_BROWSER").is_none()
}

/// The web languages' servers start again, for the files open.
fn restart_servers(ide: &mut Ide, app: &mut App) {
    for id in web::IDS {
        ide.language_options_changed(app, id);
    }
    for i in 0..ide.docs.len() {
        let path = ide.docs[i].path.clone();
        if crate::lang::for_path(&path).is_some_and(|l| web::is_web(l.id())) {
            ide.doc_opened(app, i);
        }
    }
}

impl IdeFeature for WebFeature {
    fn id(&self) -> &'static str {
        "web"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(INSTALL, "Install &Web Language Servers")
                .menu("&Tools")
                .group(40),
            CommandSpec::new(STOP, "Stop &Web Servers")
                .menu("&Run")
                .group(60),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            INSTALL => self.install(ide, app),
            STOP => {
                let n = self.servers.len();
                self.servers.clear();
                ide.set_status(
                    app,
                    if n == 0 {
                        "No web server is running.".to_string()
                    } else {
                        format!("Stopped {n} web server(s).")
                    },
                );
            }
            _ => {}
        }
    }

    /// F9 in a web project or on a web file (see the module docs).
    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        if cmd != IdeCommand::RunApp {
            return false;
        }
        let active = ide.active_path(app);
        let Some(how) = web_run(ide.project_root.as_deref(), active.as_deref()) else {
            return false;
        };
        self.run(ide, app, how);
        true
    }

    fn on_event(&mut self, _ide: &mut Ide, _app: &mut App, ev: &IdeEvent) {
        if let IdeEvent::Shutdown = ev {
            self.servers.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f9_follows_the_web_project() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-web-f9-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (site, node, loose) = (dir.join("site"), dir.join("node"), dir.join("loose"));
        crate::lang::web::create_template("web_application", &site).unwrap();
        crate::lang::web::create_template("node_application", &node).unwrap();
        std::fs::create_dir_all(&loose).unwrap();

        assert_eq!(
            web_run(Some(&site), None),
            Some(WebRun::Serve {
                root: site.clone(),
                page: site.join("index.html")
            })
        );
        assert_eq!(
            web_run(Some(&site), Some(&site.join("app.js"))),
            Some(WebRun::Serve {
                root: site.clone(),
                page: site.join("index.html")
            })
        );
        assert_eq!(
            web_run(Some(&node), Some(&node.join("index.js"))),
            Some(WebRun::NpmStart(node.clone()))
        );
        // Outside a project: the page's folder; a script runs with node.
        assert_eq!(
            web_run(Some(&loose), Some(&dir.join("x.htm"))),
            Some(WebRun::Serve {
                root: dir.clone(),
                page: dir.join("x.htm")
            })
        );
        assert_eq!(
            web_run(None, Some(&loose.join("t.mjs"))),
            Some(WebRun::Node(loose.join("t.mjs")))
        );
        assert_eq!(web_run(Some(&loose), Some(&loose.join("main.rs"))), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
