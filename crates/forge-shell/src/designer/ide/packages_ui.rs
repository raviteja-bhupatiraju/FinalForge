//! Component > Install Package / Uninstall Package: component packages
//! (crates of components) on the palette, built and loaded without
//! building Final Forge again; remembered between runs.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::*;
use crate::designer::packages::{self, Library, PackageInfo};

/// Why the data components have no engines after Component > Uninstall Package removed them.
pub const UNINSTALLED: &str =
    "the data package is uninstalled (Component > Reset Packages installs it again)";

/// Starts, on background threads, the copy and the opening of the libraries
/// of the packages `load_packages` is going to load (the same ones, from the
/// settings file at `settings_file`), so the work overlaps the window's
/// construction.  `load_packages` takes what is ready, or does the work itself.
pub fn prefetch_packages(settings_file: &Path) {
    let settings = Settings::load(settings_file);
    let root = settings_file.parent().map_or_else(
        || crate::tempdirs::private_subdir("packages"),
        |d| d.join("packages"),
    );
    let mut found: Vec<PackageInfo> = Vec::new();
    if !settings.no_data_package {
        found.extend(packages::data_package());
    }
    for name in packages::DEFAULT_PACKAGES {
        let dir = packages::default_package_dir(name);
        if !settings.package_off(name) && dir.join("Cargo.toml").is_file() {
            found.extend(packages::read_package(&dir));
        }
    }
    found.extend(
        settings
            .packages
            .iter()
            .filter_map(|d| packages::read_package(d).ok()),
    );
    for pkg in found {
        if pkg.engines {
            let dll = packages::engines_beside_exe(&pkg)
                .unwrap_or_else(|| packages::engines_library(&root, &pkg));
            if dll.exists() {
                packages::prefetch_engines(dll, pkg, root.join("loaded"));
            }
        } else {
            let dll = packages::design_library_beside_exe(&pkg)
                .unwrap_or_else(|| packages::design_library(&root, &pkg));
            if dll.exists() {
                packages::prefetch_design(dll);
            }
        }
    }
}

impl Ide {
    /// Where design-time libraries are built: beside the settings file,
    /// else in the temporary folder.
    pub fn packages_root(&self) -> PathBuf {
        self.settings_file
            .as_ref()
            .and_then(|f| f.parent())
            .map_or_else(
                || crate::tempdirs::private_subdir("packages"),
                |d| d.join("packages"),
            )
    }

    /// Component > Install Package: a package file (`.rpk`), or the
    /// `Cargo.toml` of a crate with `register_classes`.
    pub fn install_package_dialog(&mut self, app: &mut App) {
        let dlg = app.create::<ccl::dialogs::OpenDialog>(Some(self.me()));
        app[dlg].dlg.title = "Install Package".into();
        app[dlg].dlg.filter =
            "Final Forge packages (*.rpk)|*.rpk|Cargo manifests (Cargo.toml)|Cargo.toml".into();
        let chosen = app
            .with_taken_as::<ccl::dialogs::OpenDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        if let Some(file) = chosen {
            let file = Path::new(&file);
            // A manifest stands for its folder.
            let target = if packages::is_rpk(file) {
                file.to_path_buf()
            } else {
                file.parent().unwrap_or(file).to_path_buf()
            };
            self.install_package(app, &target);
        }
    }

    /// Builds the design-time library of the package in `dir` (on a worker
    /// thread) and puts its classes on the palette.
    pub fn install_package(&mut self, app: &mut App, dir: &Path) {
        let pkg = match packages::read_package(dir) {
            Ok(p) => p,
            Err(e) => {
                self.set_status(app, format!("Not a package: {e}"));
                return;
            }
        };
        if let Some(name) = packages::default_package_of(&pkg.dir)
            && self.settings.package_off(name)
        {
            self.settings.set_package_off(name, false);
            self.save_settings(app);
        }
        if pkg.engines {
            // Final Forge's own (by default) is not listed; another is.
            if crate::designer::workspace::same_path(&pkg.dir, &packages::data_package_dir()) {
                self.settings.no_data_package = false;
            } else if !self
                .settings
                .packages
                .iter()
                .any(|p| crate::designer::workspace::same_path(p, &pkg.dir))
            {
                self.settings.packages.push(pkg.dir.clone());
            }
            self.save_settings(app);
            self.load_data_package(app, pkg);
            return;
        }
        let design = packages::design_dir(&self.packages_root(), &pkg);
        if let Err(e) = packages::write_design_crate(&design, &pkg) {
            self.set_status(app, format!("Could not prepare {}: {e}", pkg.name));
            return;
        }
        self.add_message(
            app,
            format!("Building package {} ({})...", pkg.name, pkg.dir.display()),
            None,
        );
        self.show_bottom_page(app, self.messages_page);
        self.set_status(app, format!("Building package {}...", pkg.name));
        let (sender, me) = (app.sender(), self.me());
        let owner = self.package_builds.token();
        let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.watch_quiet_package_build(app, &pkg.name, &owner, &finished);
        std::thread::spawn(move || {
            let built = packages::build_design_crate_while(&design, || owner.strong_count() > 0);
            finished.store(true, std::sync::atomic::Ordering::SeqCst);
            if owner.strong_count() == 0 {
                return;
            }
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.package_built(app, pkg, built));
            });
        });
    }

    /// A package build that is still going after two minutes says what it may be waiting for (a hang with
    /// no output left the user guessing: another cargo holding the build folder, a download, or a wrapper
    /// such as sccache named by `RUSTC_WRAPPER` that cannot work here).
    fn watch_quiet_package_build(
        &mut self,
        app: &mut App,
        name: &str,
        owner: &std::sync::Weak<()>,
        finished: &std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        let (sender, me, name) = (app.sender(), self.me(), name.to_string());
        let (owner, finished) = (owner.clone(), finished.clone());
        std::thread::spawn(move || {
            for _ in 0..120 {
                std::thread::sleep(std::time::Duration::from_secs(1));
                if finished.load(std::sync::atomic::Ordering::SeqCst) || owner.strong_count() == 0 {
                    return;
                }
            }
            let wrapper = std::env::var("RUSTC_WRAPPER")
                .ok()
                .filter(|w| !w.is_empty());
            let text = format!(
                "[Package] Building {name} has taken two minutes and cargo has said nothing since. It may be waiting for the build folder (another cargo is using it), for a download, or for the compiler wrapper{}. Component > Rebuild Packages starts it again.",
                wrapper.map_or_else(String::new, |w| format!(
                    " RUSTC_WRAPPER={w} (clear it if it cannot run here)"
                ))
            );
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.add_message(app, text.clone(), None);
                    ide.set_status(app, text);
                });
            });
        });
    }

    /// A package could not be built because there is no Rust toolchain (a machine that only runs the
    /// IDE): on Linux the install service offers rustup (in the home folder) and the C compiler.
    pub fn offer_rust_for_packages(&mut self, app: &mut App, error: &str) {
        thread_local! { static OFFERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
        if cfg!(target_os = "linux")
            && error.contains("could not start cargo")
            && !OFFERED.with(|o| o.replace(true))
        {
            self.install_missing_tools(app, &[crate::sysdeps::Dep::Rust, crate::sysdeps::Dep::Compiler], "Component packages (the data, Python, Net and Charts packages) are built with Rust the first time; this machine has no Rust toolchain.");
        }
    }

    pub fn package_built(
        &mut self,
        app: &mut App,
        pkg: PackageInfo,
        built: Result<PathBuf, String>,
    ) {
        match built.and_then(|dll| Library::load(&dll, pkg.clone())) {
            Ok(lib) => {
                let classes = self.add_package(app, &lib);
                // The default packages (Python4Rust, Net) are there by default: not listed.
                if packages::default_package_of(&pkg.dir).is_none()
                    && !self
                        .settings
                        .packages
                        .iter()
                        .any(|p| crate::designer::workspace::same_path(p, &pkg.dir))
                {
                    self.settings.packages.push(pkg.dir.clone());
                    self.save_settings(app);
                }
                let msg = format!(
                    "Installed {}: {} on the {} page.",
                    pkg.name,
                    classes.join(", "),
                    pkg.palette
                );
                self.add_message(app, msg.clone(), None);
                self.set_status(app, msg);
                // A form drawn with stand-ins for these classes gets the real ones.
                self.missing_classes_after_install(app);
                self.refresh_package_components(app, &classes);
            }
            Err(e) => {
                self.add_message(app, format!("[Package Error] {}: {e}", pkg.name), None);
                self.set_status(app, format!("Could not install {}: {e}", pkg.name));
                self.offer_rust_for_packages(app, &e);
            }
        }
    }

    /// The package was built again: components of its classes already on the form still use the old
    /// library, so the form is loaded again from its file (when it has no unsaved changes; else the
    /// status bar says to save and reopen it).
    pub fn refresh_package_components(&mut self, app: &mut App, classes: &[String]) {
        let Some(root) = self.design_root else { return };
        let used = app.descendants(root).into_iter().any(|id| {
            app.get_dyn(id).is_some_and(|c| {
                classes
                    .iter()
                    .any(|k| ccl::component::same_class(k, c.class_name()))
            })
        });
        if !used {
            return;
        }
        let (path, modified) = self
            .with_surface(app, |_, s| {
                (s.designer.file_name.clone(), s.designer.modified)
            })
            .unwrap_or_default();
        match path {
            Some(path) if !modified && Path::new(&path).is_file() => {
                self.load(app, &path);
                self.set_status(app, "The form was loaded again with the rebuilt package components.");
            }
            _ => self.set_status(app, "Components of the rebuilt package on this form use the old build until the form is saved and reopened."),
        }
    }

    /// Registers a loaded package's classes and shows them on its page.
    pub fn add_package(&mut self, app: &mut App, lib: &Rc<Library>) -> Vec<String> {
        packages::uninstall(app, &lib.package.name);
        let classes = packages::install(app, lib);
        if let Some(p) = self
            .palette
            .and_then(|p| app.get_mut::<ComponentPalette>(p))
        {
            let cats = p.categories_mut();
            cats.retain(|c| !c.classes.iter().any(|k| classes.contains(k)));
            match cats.iter_mut().find(|c| c.name == lib.package.palette) {
                Some(c) => c.classes.extend(classes.iter().cloned()),
                None => cats.push(crate::designer::palette::PaletteCategory {
                    name: lib.package.palette.clone(),
                    classes: classes.clone(),
                    expanded: true,
                }),
            }
        }
        classes
    }

    /// The packages of the settings, at start-up: loaded when built, built
    /// (in the background) when not.  The data package is one of them
    /// unless it was uninstalled.
    pub fn load_packages(&mut self, app: &mut App) {
        if self.settings.no_data_package {
            packages::set_data_package_problem(Some(UNINSTALLED.into()));
        } else {
            self.load_default_data_package(app);
        }
        for name in packages::DEFAULT_PACKAGES {
            let dir = packages::default_package_dir(name);
            if !self.settings.package_off(name) && dir.join("Cargo.toml").is_file() {
                self.load_component_package(app, &dir);
            }
        }
        for dir in self.settings.packages.clone() {
            self.load_component_package(app, &dir);
        }
    }

    /// A package of the settings: loaded when built, built (in the
    /// background) when not.
    pub fn load_component_package(&mut self, app: &mut App, dir: &Path) {
        let Ok(pkg) = packages::read_package(dir) else {
            self.add_message(
                app,
                format!("[Package Error] {}: the package is gone", dir.display()),
                None,
            );
            return;
        };
        if pkg.engines {
            self.load_data_package(app, pkg);
            return;
        }
        // A package that ships prebuilt is loaded from beside Final Forge.
        let dll = packages::design_library_beside_exe(&pkg)
            .unwrap_or_else(|| packages::design_library(&self.packages_root(), &pkg));
        match Library::load(&dll, pkg.clone()) {
            Ok(lib) => {
                self.add_package(app, &lib);
            }
            Err(_) => self.install_package(app, dir),
        }
    }

    /// Final Forge's own data package (its source, else the library shipped beside it); when
    /// there is neither, Messages and the engines' users say so.
    fn load_default_data_package(&mut self, app: &mut App) {
        match packages::data_package() {
            Ok(pkg) => self.load_data_package(app, pkg),
            Err(e) => {
                self.add_message(app, format!("[Package Error] the data package: {e}"), None);
                packages::set_data_package_problem(Some(format!(
                    "the data package is missing: {e}"
                )));
            }
        }
    }

    /// The data package (storage engines for the data components):
    /// loaded from beside Final Forge (`final-forge.cmd` builds it there),
    /// else from where Final Forge built it, which is brought up to date
    /// in the background; the Data Access pages show once it is loaded.
    pub fn load_data_package(&mut self, app: &mut App, pkg: PackageInfo) {
        if let Some(dll) = packages::engines_beside_exe(&pkg) {
            self.data_package_built(app, pkg, Ok(dll));
            return;
        }
        let root = self.packages_root();
        let built = packages::engines_library(&root, &pkg);
        if built.exists() {
            self.data_package_built(app, pkg.clone(), Ok(built));
        } else {
            self.add_message(app, format!("Building the data package {} (the first time compiles SQLite: some minutes)...", pkg.dir.display()), None);
            self.set_status(app, "Building the data package (SQLite, Parquet, CSV, PostgreSQL, MySQL, ODBC) in the background...");
            packages::set_data_package_problem(Some(
                "the data package is still being built (progress in Messages)".into(),
            ));
        }
        let (sender, me) = (app.sender(), self.me());
        let owner = self.package_builds.token();
        std::thread::spawn(move || {
            let built = packages::build_engines_while(&root, &pkg, || owner.strong_count() > 0);
            if owner.strong_count() == 0 {
                return;
            }
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.data_package_built(app, pkg, built));
            });
        });
    }

    /// The data package's library is there: loaded, unless it is the one
    /// already loaded (or the package was uninstalled meanwhile).
    pub fn data_package_built(
        &mut self,
        app: &mut App,
        pkg: PackageInfo,
        built: Result<PathBuf, String>,
    ) {
        let default =
            crate::designer::workspace::same_path(&pkg.dir, &packages::data_package_dir());
        let wanted = if default {
            !self.settings.no_data_package
        } else {
            self.settings
                .packages
                .iter()
                .any(|p| crate::designer::workspace::same_path(p, &pkg.dir))
        };
        if !wanted {
            return;
        }
        let dll = match built {
            Ok(d) => d,
            Err(e) => {
                let first = e.lines().next().unwrap_or_default().to_string();
                self.add_message(app, format!("[Package Error] the data package: {e}"), None);
                self.set_status(app, format!("Could not build the data package: {first}"));
                if self.data_engines.is_none() {
                    packages::set_data_package_problem(Some(format!(
                        "the data package could not be built: {first}"
                    )));
                }
                self.offer_rust_for_packages(app, &e);
                return;
            }
        };
        let stamp = std::fs::metadata(&dll).and_then(|m| m.modified()).ok();
        if let (Some((p, t)), Some(s)) = (&self.data_engines, stamp)
            && p == &dll
            && *t == s
        {
            return;
        }
        match packages::load_engines(&dll, &pkg, &self.packages_root().join("loaded")) {
            Ok(engines) => {
                self.data_engines = stamp.map(|s| (dll, s));
                packages::set_data_package_problem(None);
                self.refresh_data_palette(app);
                self.add_message(
                    app,
                    format!(
                        "Loaded the data package: the {} engines.",
                        engines.join(", ")
                    ),
                    None,
                );
            }
            Err(e) => {
                self.add_message(app, format!("[Package Error] the data package: {e}"), None);
                self.set_status(app, format!("Could not load the data package: {e}"));
                if self.data_engines.is_none() {
                    packages::set_data_package_problem(Some(format!(
                        "the data package could not be loaded: {e}"
                    )));
                }
            }
        }
    }

    /// The Data Access and Data Controls pages, as the engines there are
    /// allow (after the data package is loaded or uninstalled).
    pub fn refresh_data_palette(&mut self, app: &mut App) {
        let Some(p) = self
            .palette
            .and_then(|p| app.get_mut::<ComponentPalette>(p))
        else {
            return;
        };
        let fresh = crate::designer::palette::standard_categories();
        let cats = p.categories_mut();
        for name in ["Data Access", "Data Controls"] {
            let expanded = cats
                .iter()
                .find(|c| c.name == name)
                .is_none_or(|c| c.expanded);
            cats.retain(|c| c.name != name);
            let Some(mut page) = fresh.iter().find(|c| c.name == name).cloned() else {
                continue;
            };
            page.expanded = expanded;
            // In the standard order: after the page that comes before it there.
            let at = fresh.iter().position(|c| c.name == name).and_then(|i| {
                fresh[..i]
                    .iter()
                    .rev()
                    .find_map(|b| cats.iter().position(|c| c.name == b.name))
            });
            cats.insert(at.map_or(0, |i| i + 1), page);
        }
    }

    /// Component > Uninstall Package.
    pub fn uninstall_package_dialog(&mut self, app: &mut App) {
        let mut installed = self.settings.packages.clone();
        for name in packages::DEFAULT_PACKAGES.iter().rev() {
            if !self.settings.package_off(name) && packages::default_package_dir(name).is_dir() {
                installed.insert(0, packages::default_package_dir(name));
            }
        }
        if !self.settings.no_data_package {
            installed.insert(0, packages::data_package_dir());
        }
        if installed.is_empty() {
            self.set_status(
                app,
                "No packages are installed (Component > Install Package...).",
            );
            return;
        }
        let names: Vec<String> = installed
            .iter()
            .map(|d| {
                packages::read_package(d).map_or_else(
                    |_| crate::lang::display_path(d),
                    |p| format!("{}  ({})", p.name, crate::lang::display_path(d)),
                )
            })
            .collect();
        let Some(i) = quick_pick_dialog(
            app,
            "Uninstall Package",
            "Type a package name",
            names,
            false,
        ) else {
            return;
        };
        let dir = installed[i].clone();
        let (name, engines) = self.uninstall_package_dir(app, &dir);
        self.save_settings(app);
        if engines {
            self.set_status(app, format!("Uninstalled {name}: data components no longer open their datasets in the designer (Component > Install Package... with packages/data/data.rpk brings it back)."));
        } else {
            self.set_status(
                app,
                format!(
                    "Uninstalled {name}; forms that use its classes no longer load in the designer."
                ),
            );
        }
    }

    /// Takes the package in `dir` off the palette and out of the settings
    /// (not saved yet): its name, and whether it was a data package.
    pub fn uninstall_package_dir(&mut self, app: &mut App, dir: &Path) -> (String, bool) {
        let pkg = packages::read_package(dir);
        let name = pkg
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_else(|_| dir.display().to_string());
        if pkg.is_ok_and(|p| p.engines) {
            ccl::db::engine::uninstall(&name);
            self.data_engines = None;
            self.refresh_data_palette(app);
            if crate::designer::workspace::same_path(dir, &packages::data_package_dir()) {
                self.settings.no_data_package = true;
                packages::set_data_package_problem(Some(UNINSTALLED.into()));
            }
            self.settings.packages.retain(|p| p != dir);
            return (name, true);
        }
        let gone = packages::uninstall(app, &name);
        if let Some(p) = self
            .palette
            .and_then(|p| app.get_mut::<ComponentPalette>(p))
        {
            let cats = p.categories_mut();
            for c in cats.iter_mut() {
                c.classes.retain(|k| !gone.contains(k));
            }
            cats.retain(|c| !c.classes.is_empty());
        }
        self.settings.packages.retain(|p| p != dir);
        if let Some(default) = packages::default_package_of(dir) {
            self.settings.set_package_off(default, true);
        }
        (name, false)
    }

    /// Component > Rebuild Packages: every installed package is built
    /// again (in the background) and reloaded.
    pub fn rebuild_packages(&mut self, app: &mut App) {
        let dirs = self.settings.packages.clone();
        let data = !self.settings.no_data_package;
        let default_installed = packages::DEFAULT_PACKAGES
            .iter()
            .any(|n| !self.settings.package_off(n) && packages::default_package_dir(n).is_dir());
        if dirs.is_empty() && !data && !default_installed {
            self.set_status(
                app,
                "No packages are installed (Component > Install Package...).",
            );
            return;
        }
        self.show_bottom_page(app, self.messages_page);
        if data {
            self.load_default_data_package(app);
        }
        for name in packages::DEFAULT_PACKAGES {
            if !self.settings.package_off(name) && packages::default_package_dir(name).is_dir() {
                self.install_package(app, &packages::default_package_dir(name));
            }
        }
        for dir in dirs {
            match packages::read_package(&dir) {
                Ok(pkg) if pkg.engines => self.load_data_package(app, pkg),
                Ok(_) => self.install_package(app, &dir),
                Err(e) => {
                    self.add_message(app, format!("[Package Error] {}: {e}", dir.display()), None)
                }
            }
        }
        self.set_status(
            app,
            "Rebuilding the installed packages in the background (progress in Messages)...",
        );
    }

    /// Component > Reset Packages: back to what a new installation has,
    /// Final Forge's data package and nothing else.
    pub fn reset_packages(&mut self, app: &mut App) {
        let installed = self.settings.packages.clone();
        if installed.is_empty()
            && !self.settings.no_data_package
            && self.settings.off_packages.is_empty()
        {
            self.set_status(app, "The packages are the defaults already: only Final Forge's data package, Python4Rust, the Net package and the Charts package are installed.");
            return;
        }
        let names: Vec<String> = installed
            .iter()
            .map(|d| packages::read_package(d).map_or_else(|_| d.display().to_string(), |p| p.name))
            .collect();
        let mut text = String::from("Reset the packages to the defaults?\n\n");
        if !names.is_empty() {
            text.push_str(&format!(
                "Uninstalls {}; forms that use their classes no longer load in the designer.\n",
                names.join(", ")
            ));
        }
        if self.settings.no_data_package {
            text.push_str(
                "Installs Final Forge's data package again (the data components' engines).\n",
            );
        }
        if self.settings.package_off("python") {
            text.push_str("Installs Python4Rust again (the Python components).\n");
        }
        if self.settings.package_off("net") {
            text.push_str(
                "Installs the Net package again (the REST client and other service components).\n",
            );
        }
        if self.settings.package_off("charts") {
            text.push_str("Installs the Charts package again (Chart and ChartToolset).\n");
        }
        let r = app.message_dlg(
            "Final Forge",
            &text,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if r != ModalResult::Yes {
            return;
        }
        for dir in &installed {
            self.uninstall_package_dir(app, dir);
        }
        for name in std::mem::take(&mut self.settings.off_packages) {
            if packages::default_package_dir(&name).is_dir() {
                self.install_package(app, &packages::default_package_dir(&name));
            }
        }
        let reinstate =
            std::mem::take(&mut self.settings.no_data_package) || self.data_engines.is_none();
        self.settings.packages.clear();
        self.save_settings(app);
        if reinstate {
            self.load_default_data_package(app);
        }
        self.set_status(app, "The packages are reset to the defaults.");
    }

    /// A project whose form uses package classes depends on the packages.
    pub fn add_package_dependencies(
        &mut self,
        app: &mut App,
        project: &Path,
        rfm_text: &str,
    ) -> bool {
        let used = packages::packages_used(rfm_text);
        let manifest = project.join("Cargo.toml");
        let text = match std::fs::read_to_string(&manifest) {
            Ok(text) => text,
            Err(e) => {
                self.set_status(app, format!("Could not read {}: {e}", manifest.display()));
                return false;
            }
        };
        if let Some(new) = packages::with_package_dependencies(&text, &used)
            && let Err(e) = ccl::fsutil::write_atomic(&manifest, new)
        {
            self.set_status(
                app,
                format!("Could not add the packages to {}: {e}", manifest.display()),
            );
            return false;
        }
        true
    }
}
