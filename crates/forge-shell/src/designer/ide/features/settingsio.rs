//! Whole-settings export, import and settings profiles.
//!
//! Command palette (no menu items, so no access keys are spent):
//!
//! * **Settings: Export...** writes one file (see [`bundle`]) with the settings that travel (no
//!   machine paths, no trusted folders, no secrets: AI keys and database passwords are never
//!   in it), the keymaps, snippets and themes.
//! * **Settings: Import...** reads such a file, shows exactly which settings change (added,
//!   removed, changed) and the files it would write, and applies after a confirmation.  A file
//!   that is damaged, cut off or edited is refused with a message and nothing changes.  This
//!   machine's own settings (recent folders, tool paths, trusted folders, the trust switch) are
//!   kept whatever the file says.
//! * **Settings: Save Profile As...**, **Switch Profile...**, **Delete Profile...** keep named
//!   bundles in the `profiles` folder beside the settings file.  Switching saves the current
//!   settings into the active profile first, then applies the chosen one.
//!
//! The operations behind the commands are methods of [`Ide`] (`sio_*`) so tests and tools can
//! run them without dialogs.

pub mod bundle;
mod transaction;

use std::io::Read;
use std::path::{Path, PathBuf};

use super::*;
use bundle::{Bundle, Change, FOLDERS, MAX_FILE, SETTINGS};

pub const EXPORT: &str = "Settings.Export";
pub const IMPORT: &str = "Settings.Import";
pub const SAVE_PROFILE: &str = "Settings.SaveProfile";
pub const SWITCH_PROFILE: &str = "Settings.SwitchProfile";
pub const DELETE_PROFILE: &str = "Settings.DeleteProfile";
/// The active profile's name (a feature setting that never travels).
pub const SET_PROFILE: &str = "settings.profile";
/// The extension of bundles.
pub const EXT: &str = "ffsettings";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(EXPORT, "Settings: Export..."),
    CommandSpec::new(IMPORT, "Settings: Import..."),
    CommandSpec::new(SAVE_PROFILE, "Settings: Save Profile As..."),
    CommandSpec::new(SWITCH_PROFILE, "Settings: Switch Profile..."),
    CommandSpec::new(DELETE_PROFILE, "Settings: Delete Profile..."),
];

/// What an import would do (see [`Ide::sio_preview`]).
#[derive(Clone, Debug)]
pub struct Preview {
    /// The settings that change, sorted by key.
    pub changes: Vec<Change>,
    /// The files the bundle holds (`keymaps/mine.txt`) and whether each is new or differs from
    /// the file now.
    pub files: Vec<(String, bool)>,
    bundle: Bundle,
}

impl Preview {
    /// Whether the import changes nothing.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.files.iter().all(|(_, differs)| !*differs)
    }

    /// The changes that make the IDE run something, and the others (TRUST-11).
    fn split_changes(&self) -> (Vec<&Change>, Vec<&Change>) {
        self.changes
            .iter()
            .partition(|c| bundle::is_sensitive(&c.key))
    }

    /// Everything the import does, for the confirmation dialog: the settings that run
    /// commands first, then all the others, then the files.
    pub fn report(&self) -> String {
        let (sensitive, others) = self.split_changes();
        let mut s = String::new();
        if !sensitive.is_empty() {
            s.push_str("These settings run commands - check them:\n");
            for c in sensitive {
                s.push_str(&format!("  {}\n", c.labeled_line()));
            }
            s.push('\n');
        }
        s.push_str(&format!("Settings that change ({}):\n", others.len()));
        for c in others {
            s.push_str(&format!("  {}\n", c.labeled_line()));
        }
        let files: Vec<&str> = self
            .files
            .iter()
            .filter(|(_, differs)| *differs)
            .map(|(n, _)| n.as_str())
            .collect();
        if !files.is_empty() {
            s.push_str(&format!("\nFiles written ({}):\n", files.len()));
            for f in files {
                s.push_str(&format!("  {f}\n"));
            }
        }
        s
    }

    /// The text of the status line: the first lines of the changes, the ones that run
    /// commands first.
    pub fn summary(&self) -> String {
        let (n, f) = (
            self.changes.len(),
            self.files.iter().filter(|(_, differs)| *differs).count(),
        );
        let plural =
            |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let mut s = format!(
            "Importing changes {} and writes {} (keymaps, snippets, themes).\n",
            plural(n, "setting", "settings"),
            plural(f, "file", "files")
        );
        let (sensitive, others) = self.split_changes();
        for c in sensitive.into_iter().chain(others).take(12) {
            s.push_str(&format!("\n{}", c.labeled_line()));
        }
        if self.changes.len() > 12 {
            s.push_str(&format!("\n... and {} more", self.changes.len() - 12));
        }
        s
    }
}

#[derive(Default)]
pub struct SettingsIoFeature;

impl IdeFeature for SettingsIoFeature {
    fn id(&self) -> &'static str {
        "settingsio"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            EXPORT => ide.sio_export_command(app),
            IMPORT => ide.sio_import_command(app),
            SAVE_PROFILE => ide.sio_save_profile_command(app),
            SWITCH_PROFILE => ide.sio_switch_profile_command(app),
            DELETE_PROFILE => ide.sio_delete_profile_command(app),
            _ => {}
        }
    }
}

/// A profile name that is a safe file name (`None`: unusable).
pub fn clean_profile_name(name: &str) -> Option<String> {
    let n: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let n = n.trim().to_string();
    (!n.is_empty() && n.chars().count() <= 40).then_some(n)
}

/// The largest settings file an import reads.
const MAX_IMPORT: u64 = bundle::MAX_BUNDLE as u64;
const MAX_FILE_READ: u64 = MAX_FILE as u64 + 1;

fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Could not read {}: {e}", dir.display())),
    };
    let mut entries: Vec<_> = rd
        .collect::<Result<_, _>>()
        .map_err(|e| format!("Could not read {}: {e}", dir.display()))?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e
            .file_name()
            .into_string()
            .map_err(|name| format!("The settings bundle cannot include the filename {name:?}."))?;
        if name.starts_with('.') {
            continue;
        }
        let p = e.path();
        let rel = format!("{prefix}/{name}");
        if !bundle::valid_name(&rel) {
            return Err(format!(
                "The settings bundle cannot include the filename {rel:?}."
            ));
        }
        if p.is_dir() {
            walk(&p, &rel, out)?;
        } else if p.is_file() {
            out.push((rel, p));
        }
    }
    Ok(())
}

impl Ide {
    /// The folder of the settings file (`None`: the IDE keeps no settings file).
    pub fn sio_dir(&self) -> Option<PathBuf> {
        self.settings_file
            .as_deref()?
            .parent()
            .map(Path::to_path_buf)
    }

    /// The folder of the profiles.
    pub fn sio_profiles_dir(&self) -> Option<PathBuf> {
        self.sio_dir().map(|d| d.join("profiles"))
    }

    /// The current settings text (saved first).
    fn sio_current_text(&mut self, app: &mut App) -> Result<String, String> {
        let file = self
            .settings_file
            .clone()
            .ok_or("The settings are not kept in a file in this session.")?;
        self.save_settings(app);
        match std::fs::read(&file) {
            Ok(b) => Ok(String::from_utf8_lossy(&b).into_owned()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(format!("Could not read {}: {e}", file.display())),
        }
    }

    /// The bundle of the current settings.
    pub fn sio_collect(&mut self, app: &mut App) -> Result<Bundle, String> {
        let text = self.sio_current_text(app)?;
        let dir = self.sio_dir().ok_or("There is no settings folder.")?;
        let mut b = Bundle::default();
        b.files
            .insert(SETTINGS.into(), bundle::filter_settings(&text));
        b.validate()?;
        for f in FOLDERS {
            let mut found = Vec::new();
            walk(&dir.join(f), f, &mut found)?;
            for (name, path) in found {
                if b.files.len() >= bundle::MAX_FILES {
                    return Err(format!(
                        "The settings bundle holds more than {} files.",
                        bundle::MAX_FILES
                    ));
                }
                let file = std::fs::File::open(&path)
                    .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
                let mut text = String::new();
                file.take(MAX_FILE_READ)
                    .read_to_string(&mut text)
                    .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
                b.files.insert(name, text);
                b.validate()?;
            }
        }
        Ok(b)
    }

    /// Writes the bundle of the current settings to `path`; how many files it holds.
    pub fn sio_export(&mut self, app: &mut App, path: &Path) -> Result<usize, String> {
        let b = self.sio_collect(app)?;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)
                .map_err(|e| format!("Could not create {}: {e}", d.display()))?;
        }
        ccl::fsutil::write_atomic(path, b.encode().as_bytes())
            .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
        Ok(b.files.len())
    }

    /// Reads the bundle at `path` and works out what importing it changes.  Nothing is changed.
    pub fn sio_preview(&mut self, app: &mut App, path: &Path) -> Result<Preview, String> {
        // TRUST-11: a settings file is small; a huge one is not read at all.
        let size = std::fs::metadata(path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?
            .len();
        if size > MAX_IMPORT {
            return Err("This is not a usable settings file: it is too large.".into());
        }
        let file = std::fs::File::open(path)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        let mut text = String::new();
        file.take(MAX_IMPORT + 1)
            .read_to_string(&mut text)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        let bundle = Bundle::decode(&text)?;
        let current = self.sio_current_text(app)?;
        let dir = self.sio_dir().ok_or("There is no settings folder.")?;
        let changes = bundle::diff(&current, &bundle.files[SETTINGS]);
        let files = bundle
            .files
            .iter()
            .filter(|(n, _)| n.as_str() != SETTINGS)
            .map(|(n, t)| {
                let existing = std::fs::read_to_string(dir.join(n)).ok();
                (n.clone(), existing.as_deref() != Some(t.as_str()))
            })
            .collect();
        Ok(Preview {
            changes,
            files,
            bundle,
        })
    }

    /// Applies a previewed import: writes the files and the settings, and loads them.
    pub fn sio_apply(&mut self, app: &mut App, preview: &Preview) -> Result<(), String> {
        let current = self.sio_current_text(app)?;
        let dir = self.sio_dir().ok_or("There is no settings folder.")?;
        let file = self.settings_file.clone().ok_or("No settings file.")?;
        let merged = bundle::merge_settings(&current, &preview.bundle.files[SETTINGS]);
        let items = preview
            .bundle
            .files
            .iter()
            .filter(|(n, _)| n.as_str() != SETTINGS)
            .map(|(name, text)| (dir.join(name), text.as_str()))
            .chain(std::iter::once((file.clone(), merged.as_str())));
        transaction::replace_files(&dir, items)?;
        let theme = self
            .feature_setting(super::theme::SETTING)
            .map(str::to_string);
        self.use_settings_file(app, file);
        // The window's theme is set at start and by the theme commands, not by reading settings.
        if self.feature_setting(super::theme::SETTING) != theme.as_deref() {
            self.with_feature::<super::theme::ThemeFeature, _>(app, |f, ide, app| {
                f.apply_settings_choice(ide, app)
            });
        }
        Ok(())
    }

    // ---- profiles ---------------------------------------------------------------------------

    /// The names of the saved profiles, sorted.
    pub fn sio_profiles(&self) -> Vec<String> {
        let Some(dir) = self.sio_profiles_dir() else {
            return Vec::new();
        };
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == EXT))
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect();
        v.sort_by_key(|n| n.to_lowercase());
        v
    }

    /// The rows of the profile pick lists: the profiles, the active one marked.
    pub fn sio_profile_rows(&self) -> Vec<String> {
        let active = self.sio_active_profile();
        self.sio_profiles()
            .into_iter()
            .map(|n| {
                if active.as_deref() == Some(n.as_str()) {
                    format!("{n}    (active)")
                } else {
                    n
                }
            })
            .collect()
    }

    /// The active profile (`None`: none was chosen).
    pub fn sio_active_profile(&self) -> Option<String> {
        self.feature_setting(SET_PROFILE)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    fn sio_profile_file(&self, name: &str) -> Result<PathBuf, String> {
        let clean = clean_profile_name(name)
            .ok_or("A profile name needs 1 to 40 letters, digits, spaces, - or _.")?;
        Ok(self
            .sio_profiles_dir()
            .ok_or("There is no settings folder.")?
            .join(format!("{clean}.{EXT}")))
    }

    /// Saves the current settings as profile `name` and makes it the active one.
    pub fn sio_save_profile(&mut self, app: &mut App, name: &str) -> Result<(), String> {
        let file = self.sio_profile_file(name)?;
        self.sio_export(app, &file)?;
        let clean = clean_profile_name(name).unwrap_or_default();
        self.set_feature_setting(app, SET_PROFILE, clean);
        Ok(())
    }

    /// Makes profile `name` current: the active profile is updated from the current settings,
    /// then `name`'s are applied.
    pub fn sio_switch_profile(&mut self, app: &mut App, name: &str) -> Result<(), String> {
        let file = self.sio_profile_file(name)?;
        if !file.is_file() {
            return Err(format!("There is no profile named {name}."));
        }
        // Read it first: a damaged profile must not cost the current settings.
        let preview = self.sio_preview(app, &file)?;
        if let Some(active) = self.sio_active_profile()
            && let Ok(active_file) = self.sio_profile_file(&active)
            && active_file != file
            && active_file.is_file()
        {
            self.sio_export(app, &active_file)?;
        }
        self.sio_apply(app, &preview)?;
        let clean = clean_profile_name(name).unwrap_or_default();
        self.set_feature_setting(app, SET_PROFILE, clean);
        Ok(())
    }

    /// Deletes profile `name` (the active one stays chosen but has no file).
    pub fn sio_delete_profile(&mut self, app: &mut App, name: &str) -> Result<(), String> {
        let file = self.sio_profile_file(name)?;
        std::fs::remove_file(&file)
            .map_err(|e| format!("Could not delete {}: {e}", file.display()))?;
        if self.sio_active_profile().as_deref() == clean_profile_name(name).as_deref() {
            self.set_feature_setting(app, SET_PROFILE, "");
        }
        Ok(())
    }

    // ---- commands ---------------------------------------------------------------------------

    fn sio_fail(&mut self, app: &mut App, what: &str, e: String) {
        self.set_status_as(
            app,
            super::super::notifications::Severity::Error,
            "Settings",
            None,
            format!("{what}: {e}"),
        );
    }

    fn sio_export_command(&mut self, app: &mut App) {
        let Some(dir) = self.sio_dir() else {
            return self.sio_fail(
                app,
                "Export",
                "The settings are not kept in a file in this session.".into(),
            );
        };
        let initial = dir.join(format!("final-forge-settings.{EXT}"));
        let Some(path) = input_dialog(
            app,
            "Export Settings",
            "File to write (settings without machine paths and secrets, keymaps, snippets, themes):",
            &initial.to_string_lossy(),
        ) else {
            return;
        };
        if Path::new(path.trim()).exists() {
            let r = app.message_dlg(
                "Export Settings",
                &format!("Replace {}?", path.trim()),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r != ModalResult::Yes {
                self.set_status(app, "Export canceled; nothing was written.");
                return;
            }
        }
        match self.sio_export(app, Path::new(path.trim())) {
            Ok(n) => self.set_status(
                app,
                format!("Exported the settings ({n} file(s)) to {}.", path.trim()),
            ),
            Err(e) => self.sio_fail(app, "Export", e),
        }
    }

    fn sio_import_command(&mut self, app: &mut App) {
        let Some(dir) = self.sio_dir() else {
            return self.sio_fail(
                app,
                "Import",
                "The settings are not kept in a file in this session.".into(),
            );
        };
        let initial = dir.join(format!("final-forge-settings.{EXT}"));
        let Some(path) = input_dialog(
            app,
            "Import Settings",
            "Settings file to read (nothing changes until you confirm the list of changes):",
            &initial.to_string_lossy(),
        ) else {
            return;
        };
        let preview = match self.sio_preview(app, Path::new(path.trim())) {
            Ok(p) => p,
            Err(e) => return self.sio_fail(app, "Import", e),
        };
        if preview.is_empty() {
            self.set_status(app, "Import: nothing would change.");
            return;
        }
        if !import_dialog(app, &preview) {
            self.set_status(app, "Import canceled; nothing changed.");
            return;
        }
        match self.sio_apply(app, &preview) {
            Ok(()) => self.set_status(
                app,
                format!("Imported {} setting change(s).", preview.changes.len()),
            ),
            Err(e) => self.sio_fail(app, "Import", e),
        }
    }

    fn sio_save_profile_command(&mut self, app: &mut App) {
        let initial = self.sio_active_profile().unwrap_or_default();
        let Some(name) = input_dialog(app, "Save Settings Profile", "Profile name:", &initial)
        else {
            return;
        };
        match self.sio_save_profile(app, &name) {
            Ok(()) => self.set_status(
                app,
                format!("Saved the profile {}; it is the active one.", name.trim()),
            ),
            Err(e) => self.sio_fail(app, "Save Profile", e),
        }
    }

    fn sio_pick_profile(&mut self, app: &mut App, title: &str) -> Option<String> {
        let names = self.sio_profiles();
        if names.is_empty() {
            self.set_status(
                app,
                "There are no settings profiles yet (Settings: Save Profile As...).",
            );
            return None;
        }
        let i = quick_pick_dialog(app, title, "Profile", self.sio_profile_rows(), false)?;
        names.get(i).cloned()
    }

    fn sio_switch_profile_command(&mut self, app: &mut App) {
        let Some(name) = self.sio_pick_profile(app, "Switch Settings Profile") else {
            return;
        };
        match self.sio_switch_profile(app, &name) {
            Ok(()) => self.set_status(app, format!("Switched to the profile {name}.")),
            Err(e) => self.sio_fail(app, "Switch Profile", e),
        }
    }

    fn sio_delete_profile_command(&mut self, app: &mut App) {
        let Some(name) = self.sio_pick_profile(app, "Delete Settings Profile") else {
            return;
        };
        match self.sio_delete_profile(app, &name) {
            Ok(()) => self.set_status(app, format!("Deleted the profile {name}.")),
            Err(e) => self.sio_fail(app, "Delete Profile", e),
        }
    }
}

/// The confirmation of an import: every change in a scrollable list (the ones that run
/// commands first), with Import and Cancel.
fn import_dialog(app: &mut App, preview: &Preview) -> bool {
    use ccl::forms::Form;
    use ccl::stdctrls::{Button, Label, Memo, ScrollStyle};
    use ccl::types::{ModalResult, Position};
    let (w, h) = (760, 540);
    let form = app.create_form::<Form>();
    {
        let f = &mut app[form];
        f.set_caption("Import Settings");
        f.set_size(w, h);
        f.set_position(Position::MainFormCenter);
    }
    let fid = form.id();
    let head = app.create_control::<Label>(Some(fid), fid);
    app[head].set_caption("Apply these changes? Nothing changes until you choose Import.");
    app[head].set_word_wrap(true);
    app[head].set_bounds(12, 8, w - 24, 22);
    let memo = app.create_control::<Memo>(Some(fid), fid);
    {
        let m = &mut app[memo];
        m.ctl.set_bounds(12, 34, w - 24, h - 120);
        m.ctl.set_accessible_name("Changes the import makes");
        m.set_read_only(true);
        m.set_scroll_bars(ScrollStyle::Vertical);
        m.set_text(&preview.report());
    }
    for (caption, result, x) in [
        ("Import", ModalResult::Ok, w - 200),
        ("Cancel", ModalResult::Cancel, w - 108),
    ] {
        let b = app.create_control::<Button>(Some(fid), fid);
        let btn = &mut app[b];
        btn.set_caption(caption);
        btn.set_modal_result(result);
        btn.set_default(result == ModalResult::Ok);
        btn.set_cancel(result == ModalResult::Cancel);
        btn.set_bounds(x, h - 74, 88, 26);
    }
    app.sync();
    let r = app.show_modal(fid);
    app.destroy(form);
    r == ModalResult::Ok
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ExportFixture {
        app: App,
        ide: Handle<Ide>,
        dir: PathBuf,
    }

    impl ExportFixture {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "forge_settings_export_{}_{name}",
                std::process::id()
            ));
            std::fs::create_dir_all(dir.join("themes")).unwrap();
            let mut app = App::new(Box::new(
                ccl::widgetsets::text::TextWidgetset::scripted(std::iter::empty::<&str>()).silent(),
            ));
            let ide = Ide::open(&mut app, None);
            app.with_taken_as::<Ide, _>(ide, |app, ide| {
                ide.use_settings_file(app, dir.join("settings.txt"))
            })
            .unwrap();
            Self { app, ide, dir }
        }

        fn export(&mut self) -> Result<usize, String> {
            let path = self.dir.join("export.ffsettings");
            self.app
                .with_taken_as::<Ide, _>(self.ide, |app, ide| ide.sio_export(app, &path))
                .unwrap()
        }
    }

    impl Drop for ExportFixture {
        /// The IDE is still alive here (fields drop after this), so a background settings write can land in the
        /// folder while it is removed ("Directory not empty"): retry briefly, and never fail a test over cleanup.
        fn drop(&mut self) {
            for _ in 0..5 {
                if std::fs::remove_dir_all(&self.dir).is_ok() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }

    #[test]
    fn export_refuses_excess_files_without_replacing_the_destination() {
        let mut f = ExportFixture::new("count");
        for i in 0..bundle::MAX_FILES {
            std::fs::write(f.dir.join(format!("themes/{i}.json")), "{}").unwrap();
        }
        std::fs::write(f.dir.join("export.ffsettings"), "existing export").unwrap();
        assert!(f.export().is_err());
        assert_eq!(
            std::fs::read_to_string(f.dir.join("export.ffsettings")).unwrap(),
            "existing export"
        );
    }

    #[test]
    fn export_refuses_what_import_would_reject_and_writes_no_file() {
        type Setup = fn(&mut ExportFixture);
        let mut cases: Vec<(&str, Setup)> = vec![
            ("an oversized file instead of omitting it", |f| {
                std::fs::write(f.dir.join("themes/large.json"), "x".repeat(MAX_FILE + 1)).unwrap();
            }),
            ("oversized portable settings", |f| {
                f.app.with_taken_as::<Ide, _>(f.ide, |app, ide| {
                    ide.set_feature_setting(app, "bundle.large", "x".repeat(MAX_FILE));
                });
            }),
            ("a bundle larger than import accepts", |f| {
                let content = "x".repeat(MAX_FILE);
                for i in 0..32 {
                    std::fs::write(f.dir.join(format!("themes/{i}.json")), &content).unwrap();
                }
            }),
        ];
        #[cfg(unix)]
        cases.push(("a file name that breaks bundle headers", |f| {
            std::fs::write(f.dir.join("themes/a\nb.json"), "{}").unwrap();
        }));
        for (what, setup) in cases {
            let mut f = ExportFixture::new("refused");
            setup(&mut f);
            assert!(f.export().is_err(), "{what}");
            assert!(!f.dir.join("export.ffsettings").exists(), "{what}");
        }
    }

    #[test]
    fn exported_bundle_at_file_limits_can_be_previewed_and_decoded() {
        let mut f = ExportFixture::new("roundtrip");
        std::fs::create_dir_all(f.dir.join("themes/dark")).unwrap();
        let content = "x".repeat(MAX_FILE);
        std::fs::write(f.dir.join("themes/dark/My Theme.json"), &content).unwrap();
        for i in 0..bundle::MAX_FILES - 2 {
            std::fs::write(f.dir.join(format!("themes/{i}.json")), "{}").unwrap();
        }
        assert_eq!(f.export().unwrap(), bundle::MAX_FILES);
        let path = f.dir.join("export.ffsettings");
        let decoded = Bundle::decode(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(decoded.files["themes/dark/My Theme.json"], content);
        assert_eq!(decoded.files.len(), bundle::MAX_FILES);
        let preview = f
            .app
            .with_taken_as::<Ide, _>(f.ide, |app, ide| ide.sio_preview(app, &path))
            .unwrap()
            .unwrap();
        assert!(preview.is_empty());
    }

    fn change(key: &str) -> Change {
        Change {
            key: key.into(),
            old: None,
            new: Some("x".into()),
        }
    }

    #[test]
    fn sensitive_changes_come_first_in_the_summary() {
        // TRUST-11
        let mut changes: Vec<Change> = (0..15)
            .map(|i| change(&format!("feature.a.pad{i:02}")))
            .collect();
        changes.push(change("feature.problems.analyzeCommand"));
        let p = Preview {
            changes,
            files: Vec::new(),
            bundle: Bundle::default(),
        };
        assert!(p.summary().contains("Analyze command"), "{}", p.summary());
        let r = p.report();
        assert!(r.starts_with("These settings run commands"), "{r}");
        assert!(r.contains("pad14"), "the full list shows every change");
    }
}
