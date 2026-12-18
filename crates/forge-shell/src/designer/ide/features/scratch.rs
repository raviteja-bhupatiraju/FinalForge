//! Scratch files: throwaway files that live outside every project.
//!
//! **File: New Scratch File...** (command palette, `Shift+Ctrl+Alt+Insert`) asks for a language, makes `scratch-<n>.<ext>` in the
//! scratch folder (`scratches/` beside the settings file) and opens it as a normal code tab
//! with the language's highlighting.  No language server runs for a scratch file, project
//! search and the source control views never see it (it is in no project), and a modified
//! scratch tab is backed up by hot exit like any file.  **File: Open Scratch File...** lists
//! them (newest first, with the first line), and Rename and Delete work on the active scratch
//! tab or a pick from that list.
//!
//! The scratch *project* (the temporary folder a new application starts in) is another thing:
//! see [`Ide::scratch_dir`].

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use super::super::code::{input_dialog, quick_pick_dialog};
use super::*;

const NEW: &str = "Scratch.New";
const OPEN: &str = "Scratch.Open";
const RENAME: &str = "Scratch.Rename";
const DELETE: &str = "Scratch.Delete";

const COMMANDS: &[CommandSpec] = &[
    // Command palette and keys only: the File menu has no spare access key left for two more
    // items (the access-key test fails with 26 items), as with File: New Project....
    CommandSpec::new(NEW, "File: New Scratch File...").key("Shift+Ctrl+Alt+Ins"),
    CommandSpec::new(OPEN, "File: Open Scratch File..."),
    CommandSpec::new(RENAME, "File: Rename Scratch File..."),
    CommandSpec::new(DELETE, "File: Delete Scratch File..."),
];

/// Extra rows of the language picker (files the editor highlights without a project language).
const EXTRA: &[(&str, &str)] = &[
    ("Plain Text", "txt"),
    ("Markdown", "md"),
    ("JSON", "json"),
    ("TOML", "toml"),
    ("YAML", "yml"),
    ("XML", "xml"),
    ("SQL", "sql"),
    ("Shell Script", "sh"),
    ("HTML", "html"),
    ("CSS", "css"),
    ("JavaScript", "js"),
];

/// The scratch folders in use by IDEs of this process (and the default one): what
/// [`is_scratch`] checks.
fn known_dirs() -> &'static Mutex<Vec<PathBuf>> {
    static DIRS: std::sync::OnceLock<Mutex<Vec<PathBuf>>> = std::sync::OnceLock::new();
    DIRS.get_or_init(|| {
        Mutex::new(
            crate::designer::shared::default_settings_file()
                .and_then(|f| f.parent().map(|p| p.join("scratches")))
                .into_iter()
                .collect(),
        )
    })
}

fn register_dir(dir: &Path) {
    if let Ok(mut d) = known_dirs().lock()
        && !d.iter().any(|k| k == dir)
    {
        d.push(dir.to_path_buf());
    }
}

/// Whether `path` is a scratch file (in a scratch folder).
pub fn is_scratch(path: &Path) -> bool {
    known_dirs()
        .lock()
        .is_ok_and(|d| d.iter().any(|dir| path.starts_with(dir)))
}

/// The scratch folder: `scratches` beside the settings file (a temporary folder when the IDE
/// has none, as in tests).
pub fn scratch_dir(ide: &Ide) -> PathBuf {
    let dir = match ide.settings_file.as_ref().and_then(|f| f.parent()) {
        Some(p) => p.join("scratches"),
        None => crate::tempdirs::private_subdir("scratches"),
    };
    register_dir(&dir);
    dir
}

/// `name` in `dir`, or `name` with ` (2)`... before its extension when taken.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// The next `scratch-<n>.<ext>`: one more than the highest number among `existing` names.
pub fn next_name(existing: &[String], ext: &str) -> String {
    let top = existing
        .iter()
        .filter_map(|n| {
            let rest = n.strip_prefix("scratch-")?;
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<u32>().ok()
        })
        .max()
        .unwrap_or(0);
    format!("scratch-{}.{}", top + 1, ext.trim_start_matches('.'))
}

/// The language picker's rows: the label and the extension.  Plain text first, then the
/// languages of the registry (their first extension), then the common file types.
pub fn language_choices() -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = vec![("Plain Text".into(), "txt")];
    let mut taken: Vec<&str> = vec!["txt"];
    for l in crate::lang::all() {
        if let Some(ext) = l.extensions().first().copied()
            && !taken.contains(&ext)
        {
            taken.push(ext);
            out.push((l.name().to_string(), ext));
        }
    }
    for (name, ext) in EXTRA {
        if !taken.contains(ext) {
            taken.push(ext);
            out.push(((*name).to_string(), ext));
        }
    }
    out
}

fn pick_rows() -> Vec<String> {
    language_choices()
        .into_iter()
        .map(|(n, e)| format!("{n}  (.{e})"))
        .collect()
}

/// The scratch files in `dir`, the most recently changed first.
pub fn list_scratches(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| {
            (
                e.metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH),
                e.path(),
            )
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    v.into_iter().map(|(_, p)| p).collect()
}

/// A name that is a file name and nothing else.
pub fn valid_file_name(name: &str) -> Result<(), &'static str> {
    let n = name.trim();
    if n.is_empty() {
        return Err("The name is empty.");
    }
    if n != name || n == "." || n == ".." {
        return Err("The name cannot start or end with a space, or be . or ..");
    }
    if n.chars()
        .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
    {
        return Err("The name cannot contain / \\ : * ? \" < > | or control characters.");
    }
    Ok(())
}

#[derive(Default)]
pub struct ScratchFeature;

impl IdeFeature for ScratchFeature {
    fn id(&self) -> &'static str {
        "scratch"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn setup(&mut self, ide: &mut Ide, _app: &mut App) {
        register_dir(&scratch_dir(ide));
    }

    fn on_event(&mut self, ide: &mut Ide, _app: &mut App, ev: &IdeEvent) {
        if matches!(
            ev,
            IdeEvent::SettingsChanged | IdeEvent::ProjectOpened(_) | IdeEvent::ActiveRootChanged(_)
        ) {
            register_dir(&scratch_dir(ide));
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            NEW => {
                let rows = pick_rows();
                let Some(k) = quick_pick_dialog(
                    app,
                    "New Scratch File",
                    "Choose a language (a scratch file lives outside every project)",
                    rows,
                    false,
                ) else {
                    return;
                };
                // The picker lists only what the filter keeps: it answers with the row's own
                // number in the full list.
                let choices = language_choices();
                if let Some((_, ext)) = choices.get(k) {
                    ide.new_scratch_file(app, ext);
                }
            }
            OPEN => {
                if let Some(p) = ide.pick_scratch(app, "Open Scratch File") {
                    ide.open_file(app, &p, None);
                }
            }
            RENAME => ide.rename_scratch(app),
            DELETE => ide.delete_scratch(app),
            _ => {}
        }
    }
}

impl Ide {
    /// Makes a scratch file of extension `ext` and opens it; its path.
    pub fn new_scratch_file(&mut self, app: &mut App, ext: &str) -> Option<PathBuf> {
        let dir = scratch_dir(self);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.set_status(app, format!("Could not make the scratch folder: {e}"));
            return None;
        }
        let existing: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        // `create_new` so two windows never make the same file.
        let mut name = next_name(&existing, ext);
        let path = loop {
            let p = dir.join(&name);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&p)
            {
                Ok(_) => break p,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let n = next_name(&[name.clone()], ext);
                    name = n;
                }
                Err(e) => {
                    self.set_status(app, format!("Could not make a scratch file: {e}"));
                    return None;
                }
            }
        };
        if !self.open_file(app, &path, None) {
            return None;
        }
        self.set_status(
            app,
            format!(
                "Scratch file {}: it is outside every project and stays when the IDE closes.",
                path.display()
            ),
        );
        Some(path)
    }

    /// A pick from the scratch list (a quick pick with each file's first line).
    fn pick_scratch(&mut self, app: &mut App, title: &str) -> Option<PathBuf> {
        let dir = scratch_dir(self);
        let files = list_scratches(&dir);
        if files.is_empty() {
            self.set_status(
                app,
                "There are no scratch files yet: File > New Scratch File... makes one.",
            );
            return None;
        }
        let rows: Vec<String> = files
            .iter()
            .map(|p| {
                let first = std::fs::read(p)
                    .map(|b| {
                        String::from_utf8_lossy(&b[..b.len().min(400)])
                            .lines()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("")
                            .chars()
                            .take(80)
                            .collect::<String>()
                    })
                    .unwrap_or_default();
                let name = p
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().to_string());
                if first.is_empty() {
                    format!("{name}  (empty)")
                } else {
                    format!("{name}  {first}")
                }
            })
            .collect();
        let k = quick_pick_dialog(app, title, "Type to filter the scratch files", rows, false)?;
        files.get(k).cloned()
    }

    /// The scratch file Rename and Delete act on: the active tab when it is one, else a pick.
    fn scratch_target(&mut self, app: &mut App, title: &str) -> Option<PathBuf> {
        match self.active_path(app).filter(|p| is_scratch(p)) {
            Some(p) => Some(p),
            None => self.pick_scratch(app, title),
        }
    }

    fn rename_scratch(&mut self, app: &mut App) {
        let Some(old) = self.scratch_target(app, "Rename Scratch File") else {
            return;
        };
        let current = old
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().to_string());
        let Some(name) = input_dialog(app, "Rename Scratch File", "New name:", &current) else {
            return;
        };
        self.rename_scratch_to(app, &old, &name);
    }

    /// Renames the scratch file `old` to `name` (an open tab follows it).
    pub fn rename_scratch_to(&mut self, app: &mut App, old: &Path, name: &str) -> bool {
        if let Err(why) = valid_file_name(name) {
            self.set_status(app, why);
            return false;
        }
        let new = old.with_file_name(name);
        if new == old {
            return true;
        }
        if new.exists() {
            self.set_status(app, format!("{name} exists already."));
            return false;
        }
        if let Some(i) = self.doc_index(old)
            && app[self.docs[i].editor].modified()
            && !self.save_doc(app, i)
        {
            return false;
        }
        if let Err(e) = std::fs::rename(old, &new) {
            self.set_status(app, format!("Could not rename: {e}"));
            return false;
        }
        if let Some(i) = self.doc_index(old) {
            self.retarget_doc(app, i, &new);
        }
        self.set_status(app, format!("Renamed the scratch file to {name}."));
        true
    }

    fn delete_scratch(&mut self, app: &mut App) {
        let Some(path) = self.scratch_target(app, "Delete Scratch File") else {
            return;
        };
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().to_string());
        let ask = app.message_dlg(
            "Final Forge",
            &format!("Delete the scratch file {name}? This cannot be undone."),
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if ask == ModalResult::Yes {
            self.delete_scratch_file(app, &path);
        }
    }

    /// Closes the scratch file's tab (its unsaved changes go with it) and deletes the file.
    pub fn delete_scratch_file(&mut self, app: &mut App, path: &Path) -> bool {
        if !is_scratch(path) {
            self.set_status(app, "Only scratch files are deleted here.");
            return false;
        }
        if let Some(i) = self.doc_index(path)
            && !self.close_doc(app, i, false)
        {
            return false;
        }
        match std::fs::remove_file(path) {
            Ok(()) => {
                self.set_status(app, "Deleted the scratch file.");
                true
            }
            Err(e) => {
                self.set_status(app, format!("Could not delete: {e}"));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_count_up_across_extensions() {
        assert_eq!(next_name(&[], "rs"), "scratch-1.rs");
        let have = vec![
            "scratch-1.rs".to_string(),
            "scratch-7.py".into(),
            "other.txt".into(),
        ];
        assert_eq!(next_name(&have, ".go"), "scratch-8.go");
        assert_eq!(
            next_name(&["scratch-x.rs".to_string()], "rs"),
            "scratch-1.rs"
        );
    }

    #[test]
    fn unique_paths_do_not_overwrite() {
        let tmp = crate::designer::ide::test_dirs::TempDir::new("scratch_unique");
        let d = tmp.path().to_path_buf();
        assert_eq!(unique_path(&d, "a.txt"), d.join("a.txt"));
        std::fs::write(d.join("a.txt"), "").unwrap();
        assert_eq!(unique_path(&d, "a.txt"), d.join("a (2).txt"));
        std::fs::write(d.join("a (2).txt"), "").unwrap();
        assert_eq!(unique_path(&d, "a.txt"), d.join("a (3).txt"));
    }

    #[test]
    fn the_picker_lists_plain_text_first_and_each_extension_once() {
        let c = language_choices();
        assert_eq!(c[0], ("Plain Text".to_string(), "txt"));
        let mut exts: Vec<&str> = c.iter().map(|(_, e)| *e).collect();
        let n = exts.len();
        exts.sort_unstable();
        exts.dedup();
        assert_eq!(exts.len(), n, "{c:?}");
        assert!(c.iter().any(|(_, e)| *e == "md"));
    }

    #[test]
    fn names_are_checked_before_a_rename() {
        assert!(valid_file_name("notes.rs").is_ok());
        for bad in ["", " x", "a/b", "a\\b", "..", "a:b", "x?"] {
            assert!(valid_file_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn scratches_are_listed_newest_first() {
        let tmp = crate::designer::ide::test_dirs::TempDir::new("scratch_list");
        let d = tmp.path();
        let (older, newer) = (d.join("scratch-1.txt"), d.join("scratch-2.txt"));
        std::fs::write(&older, "a").unwrap();
        std::fs::write(&newer, "b").unwrap();
        let at = |secs| std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        for (file, secs) in [(&older, 1_000_000), (&newer, 2_000_000)] {
            std::fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_modified(at(secs))
                .unwrap();
        }
        let l = list_scratches(d);
        assert_eq!(l[0].file_name().unwrap(), "scratch-2.txt");
        assert_eq!(l.len(), 2);
        assert!(list_scratches(&d.join("missing")).is_empty());
    }
}
