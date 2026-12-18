//! ER models: reverse engineer a live database into a diagram (filtered by schema and name, drawn in
//! clusters), save and open it as a model file, and turn a model back into SQL: the create-all script,
//! the incremental script against a database, or a versioned migration (`sqltools::migrate`).
//!
//! The diagram itself is the schema diagram of `dbdesigner` (it edits, compares and applies); this
//! feature is the way in: Reverse Engineer, Open Model, Compare with Model.

pub mod dialogs;
pub mod file;
pub mod layout;
pub mod reverse;

use super::dbdesigner::{compare, diagram};
use super::dbexplorer::DbExplorerFeature;
use super::*;
use crate::designer::{conndefs, credstore};

pub const REVERSE: &str = "DbModel.ReverseEngineer";
pub const OPEN: &str = "DbModel.OpenModel";
pub const COMPARE: &str = "DbModel.CompareWithModel";
pub const MIGRATE_PASSWORDS: &str = "DbModel.MovePasswordsToStore";
pub const CREDENTIALS: &str = "DbModel.CredentialStore";

#[derive(Default)]
pub struct DbModelFeature;

impl IdeFeature for DbModelFeature {
    fn id(&self) -> &'static str {
        "dbmodel"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(
                REVERSE,
                "Database: Reverse Engineer a Connection into an ER Model...",
            ),
            CommandSpec::new(OPEN, "Database: Open an ER Model File..."),
            CommandSpec::new(
                COMPARE,
                "Database: Compare the Selected Connection with an ER Model File (Migration)...",
            ),
            CommandSpec::new(
                MIGRATE_PASSWORDS,
                "Database: Move Plain-Text Passwords of Connection Files into the Encrypted Store...",
            ),
            CommandSpec::new(
                CREDENTIALS,
                "Database: Credential Store (Where Passwords Are Kept, Unlock)...",
            ),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        let me = ide.component_id();
        let selected = ide
            .with_feature::<DbExplorerFeature, _>(app, |f, _, app| f.selected_item(app))
            .flatten()
            .map(|i| i.connection().to_string());
        let names = ide
            .with_feature::<DbExplorerFeature, _>(app, |f, _, _| {
                f.definitions()
                    .into_iter()
                    .map(|(d, _)| d.name)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        match id {
            REVERSE => app.defer_until_back(me, move |app| dialogs::reverse(app, me, &names, selected.as_deref())),
            OPEN => app.defer_until_back(me, move |app| {
                let Some(m) = pick_model(app) else { return };
                diagram::run_subject(app, me, diagram::Subject::of_model(&m));
            }),
            COMPARE => app.defer_until_back(me, move |app| {
                let Some(m) = pick_model(app) else { return };
                compare::run_with_model(app, me, selected.as_deref(), &m);
            }),
            MIGRATE_PASSWORDS => {
                let settings = ide.settings_file.clone().or_else(super::super::settings::default_settings_file);
                let root = ide.project_root.clone();
                app.defer_until_back(me, move |app| move_passwords(app, settings.as_deref(), root.as_deref()));
            }
            CREDENTIALS => app.defer_until_back(me, move |app| {
                let unlocked = credstore::ensure_unlocked(app);
                let text = credstore::with(|s| s.describe());
                app.show_message(&if unlocked { text } else { format!("{text}\n\nIt stays locked: passwords cannot be read or saved until the master password is given.") });
                // DB-01: the designer's connections get the stored passwords (in memory) now.
                if unlocked {
                    with_feature::<super::dbexplorer::DbExplorerFeature, _>(app, me, |f, ide, app| f.refresh_tree(ide, app));
                }
            }),
            _ => {}
        }
    }
}

/// Finds the passwords that connection files hold in plain text and moves them into the encrypted
/// store: the `connections.toml` files are rewritten without them; forms and data modules (`.rfm`)
/// that hold one are only listed (their connection needs a name or `PasswordEnv`).
fn move_passwords(
    app: &mut App,
    settings: Option<&std::path::Path>,
    root: Option<&std::path::Path>,
) {
    let mut files: Vec<std::path::PathBuf> =
        settings.and_then(conndefs::user_path).into_iter().collect();
    files.extend(root.map(conndefs::project_path));
    let mut hits: Vec<(std::path::PathBuf, String, Vec<String>)> = Vec::new();
    for f in files.iter().filter(|f| f.is_file()) {
        let Ok(text) = std::fs::read_to_string(f) else {
            continue;
        };
        let (clean, found) = credstore::strip_toml_passwords(&text);
        if !found.is_empty() {
            hits.push((
                f.clone(),
                clean,
                found.into_iter().map(|(n, _)| n).collect(),
            ));
        }
    }
    let mut rfm: Vec<String> = Vec::new();
    if let Some(root) = root {
        for e in ignore::WalkBuilder::new(root)
            .max_depth(Some(6))
            .build()
            .flatten()
        {
            if e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("rfm"))
                && std::fs::read_to_string(e.path())
                    .is_ok_and(|t| !credstore::strip_rfm_passwords(&t).1.is_empty())
            {
                rfm.push(e.path().display().to_string());
            }
        }
    }
    if hits.is_empty() && rfm.is_empty() {
        app.show_message("No plain-text passwords were found in the connection files.");
        return;
    }
    let mut note = String::new();
    if !rfm.is_empty() {
        note = format!(
            "\n\nThese forms or data modules hold a password in plain text; give their connection a name in the Database Explorer (ConnectionDefName) or use PasswordEnv, then clear the Password property:\n{}",
            rfm.join("\n")
        );
    }
    if hits.is_empty() {
        app.show_message(&note);
        return;
    }
    let list: Vec<String> = hits
        .iter()
        .flat_map(|(f, _, names)| names.iter().map(move |n| format!("{n}  ({})", f.display())))
        .collect();
    let ask = format!(
        "These connections have a password in plain text in their file:\n\n{}\n\nMove the passwords into the encrypted credential store and remove them from the files?{note}",
        list.join("\n")
    );
    if app.message_dlg(
        "Credential Store",
        &ask,
        MsgDlgType::Confirmation,
        MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
    ) != ModalResult::Yes
    {
        return;
    }
    if !credstore::ensure_unlocked(app) {
        app.show_message("Nothing was moved: the credential store stayed locked.");
        return;
    }
    let mut moved = 0;
    for (path, _, _) in &hits {
        let result = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| credstore::with(|s| credstore::move_toml_passwords(&text, s)))
            .and_then(|(clean, names)| {
                std::fs::write(path, clean)
                    .map(|_| names.len())
                    .map_err(|e| format!("{}: {e}", path.display()))
            });
        match result {
            Ok(n) => moved += n,
            Err(e) => {
                app.show_message(&format!(
                    "{}: {e}\nThe file was left as it was.",
                    path.display()
                ));
                return;
            }
        }
    }
    app.show_message(&format!(
        "{moved} password(s) moved into {}",
        credstore::with(|s| s.describe()).to_lowercase()
    ));
}

/// Asks for a model file and loads it.
pub fn pick_model(app: &mut App) -> Option<file::ModelFile> {
    let mut name = String::new();
    if !ccl::dialogs::prompt_for_file_name(
        app,
        &mut name,
        "ER model (*.erm.json)|*.erm.json|All files (*.*)|*.*",
        "json",
        "Open ER Model",
        "",
        false,
    ) {
        return None;
    }
    match file::ModelFile::load(std::path::Path::new(&name)) {
        Ok(m) => Some(m),
        Err(e) => {
            app.show_message(&e);
            None
        }
    }
}
