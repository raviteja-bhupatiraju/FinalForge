//! The sample database (Harbor Foods, a small fictional food wholesaler): something to
//! try the Database Explorer, the data diagram, data modules and the SQL
//! tools on without a database of one's own.
//!
//! * **Add Sample Database** makes the SQLite file in the user's data
//!   folder (`$(AppData)/Final Forge/Samples/harborfoods.db`: the location
//!   is a rule with a placeholder, never a path of this machine) and adds
//!   a connection definition `Harbor Foods` for it to the Database Explorer.
//! * **Reset Sample Database** makes it again (after asking).
//! * **Show Sample Database Script** writes the same database as a script
//!   for PostgreSQL or MySQL (or SQLite) and opens it.  Nothing is ever
//!   run against a server for the user.
//! * **Sample Database Tour** opens a short list of things to try.
//!
//! The scripts are assets of the IDE (`assets/demo/*.sql`): one file of
//! DDL and generated orders per engine, and one of reference data they all
//! include.  [`split_script`] cuts a script into statements the way each
//! engine's tools would (triggers, `$$` bodies, `DELIMITER`).

use std::path::{Path, PathBuf};

use super::*;
use crate::designer::conndefs::{ConnectionDef, DefScope};
use crate::designer::dbmodule::{ConnectionSpec, DbEngine};
use ccl::db::location;

pub const ADD: &str = "DemoDb.AddHarborFoods";
pub const RESET: &str = "DemoDb.ResetHarborFoods";
pub const SCRIPT: &str = "DemoDb.ShowScript";
pub const TOUR: &str = "DemoDb.Tour";

/// The sample connection's name.
pub const NAME: &str = "Harbor Foods";
/// Where its file is: a rule, expanded on the machine that uses it.
pub const LOCATION: &str = "$(AppData)/Final Forge/Samples/harborfoods.db";

/// The reference data every engine's script includes.
const DATA: &str = include_str!("../../../../../final-forge/assets/demo/harborfoods-data.sql");
const SQLITE: &str = include_str!("../../../../../final-forge/assets/demo/harborfoods-sqlite.sql");
const POSTGRES: &str =
    include_str!("../../../../../final-forge/assets/demo/harborfoods-postgres.sql");
const MYSQL: &str = include_str!("../../../../../final-forge/assets/demo/harborfoods-mysql.sql");
const INCLUDE: &str = "-- #include harborfoods-data.sql";

/// The SQL dialect of a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    Sqlite,
    Postgres,
    MySql,
}

impl Flavor {
    pub const ALL: [Flavor; 3] = [Flavor::Postgres, Flavor::MySql, Flavor::Sqlite];

    pub fn caption(self) -> &'static str {
        match self {
            Flavor::Sqlite => "SQLite",
            Flavor::Postgres => "PostgreSQL",
            Flavor::MySql => "MySQL / MariaDB",
        }
    }

    /// The file a script of this flavor is written to.
    pub fn file_name(self) -> &'static str {
        match self {
            Flavor::Sqlite => "harborfoods-sqlite.sql",
            Flavor::Postgres => "harborfoods-postgres.sql",
            Flavor::MySql => "harborfoods-mysql.sql",
        }
    }

    /// The whole script: the engine's file with the reference data in place.
    pub fn script(self) -> String {
        let text = match self {
            Flavor::Sqlite => SQLITE,
            Flavor::Postgres => POSTGRES,
            Flavor::MySql => MYSQL,
        };
        text.replace(INCLUDE, DATA.trim_end())
    }
}

thread_local! {
    /// Tests: the file the sample goes to instead of the user's data folder.
    static PLACE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Tells the user `text` (a dialog, or a note for the caller of [`quietly`]).
fn fail(ide: &mut Ide, app: &mut App, text: String) {
    if super::is_quiet() {
        ide.set_status(app, text.clone());
        super::note_failure(text);
    } else {
        app.show_message(&text);
    }
}

/// Puts the sample at `file` instead of the user's data folder (tests; `None`: the rule again).
pub fn set_sample_place(file: Option<PathBuf>) {
    PLACE.with(|p| *p.borrow_mut() = file);
}

/// The connection definition of the sample: by rule, no path of this machine.
pub fn sample_definition() -> ConnectionDef {
    let database = PLACE
        .with(|p| p.borrow().as_ref().map(|f| f.display().to_string()))
        .unwrap_or_else(|| LOCATION.to_string());
    ConnectionDef {
        name: NAME.into(),
        engine: "sqlite".into(),
        database,
        ..Default::default()
    }
}

/// The sample's file on this machine.
pub fn sample_file() -> Result<PathBuf, String> {
    if let Some(f) = PLACE.with(|p| p.borrow().clone()) {
        return Ok(f);
    }
    location::expand(LOCATION).map(PathBuf::from)
}

/// The folder the sample's files (database, scripts, tour) are kept in.
pub fn samples_dir() -> Result<PathBuf, String> {
    sample_file()?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "no folder for the sample database".to_string())
}

// ---- cutting a script into statements -----------------------------------------------------

/// `sql` cut into its statements, as the tools of `flavor` would: at `;`
/// outside quotes, comments, `$$` bodies (PostgreSQL) and `DELIMITER`
/// sections (MySQL); a SQLite trigger runs to its `END;`.  Comments and
/// empty statements are dropped.
pub fn split_script(sql: &str, flavor: Flavor) -> Vec<String> {
    let c: Vec<char> = sql.chars().collect();
    let (mut out, mut cur, mut i) = (Vec::<String>::new(), String::new(), 0);
    let mut delimiter: Vec<char> = vec![';'];
    let push = |cur: &mut String, out: &mut Vec<String>| {
        let s = cur.trim();
        if !s.is_empty() {
            out.push(s.to_string());
        }
        cur.clear();
    };
    let at_line_start = |cur: &str| cur.trim().is_empty();
    while i < c.len() {
        let ch = c[i];
        // A DELIMITER line (MySQL client): changes the terminator, is not a statement.
        if flavor == Flavor::MySql
            && at_line_start(&cur)
            && (i == 0 || c[i - 1] == '\n')
            && c[i..]
                .iter()
                .take(10)
                .collect::<String>()
                .eq_ignore_ascii_case("delimiter ")
        {
            let mut j = i + 10;
            let mut word = String::new();
            while j < c.len() && c[j] != '\n' {
                word.push(c[j]);
                j += 1;
            }
            let word = word.trim();
            if !word.is_empty() {
                delimiter = word.chars().collect();
            }
            i = j;
            continue;
        }
        match ch {
            '\'' | '"' | '`' => {
                cur.push(ch);
                i += 1;
                while i < c.len() {
                    cur.push(c[i]);
                    i += 1;
                    if c[i - 1] == ch {
                        break;
                    }
                }
            }
            '-' if c.get(i + 1) == Some(&'-') => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                i += 2;
                while i + 1 < c.len() && !(c[i] == '*' && c[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(c.len());
                cur.push(' ');
            }
            '$' if flavor == Flavor::Postgres => {
                // $tag$ ... $tag$
                let mut j = i + 1;
                while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
                    j += 1;
                }
                if c.get(j) == Some(&'$') {
                    let tag: String = c[i..=j].iter().collect();
                    cur.push_str(&tag);
                    i = j + 1;
                    let tag_chars: Vec<char> = tag.chars().collect();
                    while i < c.len() && !c[i..].starts_with(&tag_chars) {
                        cur.push(c[i]);
                        i += 1;
                    }
                    if i < c.len() {
                        cur.push_str(&tag);
                        i += tag_chars.len();
                    }
                } else {
                    cur.push(ch);
                    i += 1;
                }
            }
            _ if c[i..].starts_with(&delimiter) => {
                let in_trigger = flavor == Flavor::Sqlite && delimiter == [';'] && {
                    let t = cur.trim_start().to_ascii_lowercase();
                    t.starts_with("create trigger")
                        || t.starts_with("create temp trigger")
                        || t.starts_with("create temporary trigger")
                };
                let closed = !in_trigger || {
                    let t = cur.trim_end().to_ascii_lowercase();
                    t.ends_with("end")
                        && t[..t.len() - 3]
                            .chars()
                            .next_back()
                            .is_some_and(char::is_whitespace)
                };
                if closed {
                    push(&mut cur, &mut out);
                } else {
                    cur.push(ch);
                }
                i += delimiter.len();
            }
            _ => {
                cur.push(ch);
                i += 1;
            }
        }
    }
    push(&mut cur, &mut out);
    out
}

// ---- making the database ----------------------------------------------------------------

/// Makes the SQLite sample at `file` (an old file is replaced): how many
/// statements ran.  The engine is the application's own (the data package),
/// reached through the connection component, as for any connection.
pub fn create_database(app: &mut App, file: &Path) -> Result<usize, String> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| crate::designer::ide::io_message("create the folder", dir, &e))?;
    }
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut name = file.as_os_str().to_os_string();
        name.push(suffix);
        match std::fs::remove_file(PathBuf::from(&name)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!(
                    "The old sample database could not be replaced ({}): {e}. Is it open somewhere?",
                    PathBuf::from(&name).display()
                ));
            }
        }
    }
    let spec = ConnectionSpec {
        engine: DbEngine::Sqlite,
        database: file.display().to_string(),
        ..Default::default()
    };
    let id = spec.make(app)?;
    let statements = split_script(&Flavor::Sqlite.script(), Flavor::Sqlite);
    let r = run_statements(app, id, &statements);
    let _ = ccl::db::transaction::disconnect(app, id);
    app.destroy(id);
    if r.is_err() {
        let _ = std::fs::remove_file(file);
    }
    r
}

fn run_statements(app: &mut App, id: ComponentId, statements: &[String]) -> Result<usize, String> {
    ccl::db::transaction::connect(app, id)?;
    for s in statements {
        ccl::db::transaction::exec_sql(app, id, s)
            .map_err(|e| format!("{e}\nin: {}", s.lines().next().unwrap_or_default()))?;
    }
    Ok(statements.len())
}

// ---- the tour ---------------------------------------------------------------------------

/// The tour: things to try with the sample, in the order they build on each other.
pub fn tour_text() -> String {
    format!(
        "# Sample Database Tour\n\n\
The Harbor Foods sample is a small food wholesaler: 13 tables (customers, orders and their lines, products, categories,\n\
suppliers, shippers, employees who report to each other, regions and territories), foreign keys, composite keys,\n\
indexes, views and triggers, and 250 orders over two years.  Its connection is called **{NAME}**.  Harbor Foods is a fictional sample database written for Final Forge; all names and data are invented.\n\n\
## Look at it\n\n\
1. **Explorer.** Open the Database Explorer (View > Tool Windows), expand **{NAME}**. Tables show their columns with\n\
   primary and foreign keys marked; the views are listed with them.  The Filter box finds a table or a column.\n\
2. **Data diagram.** Right-click **{NAME}** > Show Data Diagram: every table and its relationships, drawn from the\n\
   database's own foreign keys.  `order_details` has a two-column key; `employees` points at itself (`reports_to`).\n\
3. **Preview rows.** Right-click a table > Preview Rows.\n\n\
## Bind it to a program\n\n\
4. **A data module.** Right-click **{NAME}** > Create Data Module: a connection, a table and a data source for every\n\
   table, with lookups for the foreign keys and master-detail links between orders and their lines.\n\
5. **A form.** Make a new application, drag the `customers` table onto the form: a grid bound to it.  Drag some of\n\
   its columns instead: labeled, bound controls.  The program finds its own copy of the file at run time\n\
   (`DatabaseLocation`), nothing of this machine's folders is in the form.\n\n\
## Ask it questions\n\n\
6. **A first query.** In the SQL editor, run:\n\n\
       SELECT c.country, COUNT(*) AS orders, ROUND(SUM(o.order_total), 2) AS sales\n\
       FROM orders o JOIN customers c ON c.customer_id = o.customer_id\n\
       GROUP BY c.country ORDER BY sales DESC;\n\n\
7. **The views.** `SELECT * FROM sales_by_category ORDER BY year, sales DESC;` and `SELECT * FROM employee_sales;`\n\
   (the second shows who reports to whom).\n\
8. **A query by drawing.** Build the query of step 6 in the query builder: drop `orders` and `customers` on the\n\
   canvas (the join is drawn from the foreign key), tick the columns, choose Group By and Sum.\n\n\
## Change it\n\n\
9. **Triggers.** `UPDATE products SET unit_price = unit_price + 1 WHERE product_id = 1;` writes a row to\n\
   `product_price_history`; inserting, changing or deleting a line of `order_details` keeps `orders.order_total` right.\n\
10. **Table design and schema diff.** Open a table in the table designer to see its columns, keys, indexes and\n\
    DDL; change the sample and compare it with a copy of itself to see the migration script.\n\n\
Database: Reset Sample Database puts everything back as it was.  Database: Show Sample Database Script writes the same\n\
database for PostgreSQL or MySQL, ready to run on your own server.\n"
    )
}

// ---- the feature ------------------------------------------------------------------------

#[derive(Default)]
pub struct DemoDbFeature;

impl IdeFeature for DemoDbFeature {
    fn id(&self) -> &'static str {
        "demodb"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(ADD, "Database: Add Sample Database (Harbor Foods)..."),
            CommandSpec::new(RESET, "Database: Reset Sample Database"),
            CommandSpec::new(SCRIPT, "Database: Show Sample Database Script..."),
            CommandSpec::new(TOUR, "Database: Sample Database Tour"),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        match id {
            ADD => self.add(ide, app, false),
            RESET => self.add(ide, app, true),
            SCRIPT => self.show_script(ide, app, None),
            TOUR => self.tour(ide, app),
            _ => {}
        }
    }
}

impl DemoDbFeature {
    /// Makes the sample database when it is not there (or again, for
    /// `reset`) and adds its connection to the explorer.
    fn add(&mut self, ide: &mut Ide, app: &mut App, reset: bool) {
        let file = match sample_file() {
            Ok(f) => f,
            Err(e) => {
                fail(
                    ide,
                    app,
                    format!("The sample database has no place to go: {e}"),
                );
                return;
            }
        };
        if reset {
            let text = format!(
                "Make {} again? Any change made to the sample is lost.",
                file.display()
            );
            if app.message_dlg(
                "Reset Sample Database",
                &text,
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) != ModalResult::Yes
            {
                return;
            }
        }
        let made = !file.is_file() || reset;
        if made {
            ide.set_status(app, "Making the sample database...");
            if let Err(e) = create_database(app, &file) {
                fail(
                    ide,
                    app,
                    format!("The sample database could not be made: {e}"),
                );
                return;
            }
        }
        let shown = ide.with_feature::<dbexplorer::DbExplorerFeature, _>(app, |f, ide, app| {
            f.add_definition(ide, app, sample_definition(), DefScope::User);
            ide.show_page(app, dbexplorer::PAGE);
        });
        let what = if made { "made" } else { "already there" };
        let place = file.display();
        ide.set_status(app, if shown.is_some() { format!("The sample database is {what} ({place}); connection {NAME} is in the Database Explorer: see Database: Sample Database Tour.") } else { format!("The sample database is {what}: {place}.") });
    }

    /// Writes the script of `flavor` (asked for when `None`) next to the
    /// sample and opens it.
    fn show_script(&mut self, ide: &mut Ide, app: &mut App, flavor: Option<Flavor>) {
        let flavor = match flavor {
            Some(f) => f,
            None => {
                let items: Vec<String> = Flavor::ALL
                    .iter()
                    .map(|f| f.caption().to_string())
                    .collect();
                let Some(k) = super::super::code::quick_pick_dialog(
                    app,
                    "Sample Database Script",
                    "Which database will run it?",
                    items,
                    false,
                ) else {
                    return;
                };
                Flavor::ALL[k]
            }
        };
        match self.write(flavor.file_name(), &flavor.script()) {
            Ok(path) => {
                ide.open_file(app, &path, None);
                ide.set_status(
                    app,
                    format!(
                        "{} script: run it in an empty database ({}). It is not run for you.",
                        flavor.caption(),
                        path.display()
                    ),
                );
            }
            Err(e) => app.show_message(&format!("The script could not be written: {e}")),
        }
    }

    fn tour(&mut self, ide: &mut Ide, app: &mut App) {
        match self.write("Harbor Foods Tour.md", &tour_text()) {
            Ok(path) => {
                ide.open_file(app, &path, None);
            }
            Err(e) => app.show_message(&format!("The tour could not be written: {e}")),
        }
    }

    fn write(&self, name: &str, text: &str) -> Result<PathBuf, String> {
        let dir = samples_dir()?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = dir.join(name);
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_is_cut_at_semicolons_outside_quotes_and_comments() {
        let sql = "-- a comment; with a semicolon\nCREATE TABLE a (x text DEFAULT 'a;b'); /* ; */ INSERT INTO a VALUES ('it''s;');\n;;\nSELECT 1";
        assert_eq!(
            split_script(sql, Flavor::Sqlite),
            [
                "CREATE TABLE a (x text DEFAULT 'a;b')",
                "INSERT INTO a VALUES ('it''s;')",
                "SELECT 1"
            ]
        );
    }

    #[test]
    fn a_sqlite_trigger_runs_to_its_end() {
        let sql = "CREATE TRIGGER t AFTER INSERT ON a BEGIN\n  UPDATE b SET x = 1;\n  UPDATE c SET y = 2;\nEND;\nSELECT 1;";
        let s = split_script(sql, Flavor::Sqlite);
        assert_eq!(s.len(), 2, "{s:?}");
        assert!(
            s[0].starts_with("CREATE TRIGGER") && s[0].ends_with("END"),
            "{s:?}"
        );
        // A column called "end" does not close it.
        let s = split_script(
            "CREATE TRIGGER t AFTER INSERT ON a BEGIN UPDATE b SET legend = 1; END; SELECT 2;",
            Flavor::Sqlite,
        );
        assert_eq!(s.len(), 2, "{s:?}");
    }

    #[test]
    fn dollar_quoted_bodies_and_delimiter_sections_stay_whole() {
        let pg = "CREATE FUNCTION f() RETURNS int LANGUAGE sql AS $$ SELECT 1; SELECT 2 $$;\nCREATE FUNCTION g() RETURNS trigger AS $body$ BEGIN RETURN NULL; END $body$ LANGUAGE plpgsql;\nSELECT 3;";
        let s = split_script(pg, Flavor::Postgres);
        assert_eq!(s.len(), 3, "{s:?}");
        assert!(s[0].contains("SELECT 1; SELECT 2"), "{s:?}");
        let my = "SELECT 1;\nDELIMITER $$\nCREATE TRIGGER t AFTER INSERT ON a FOR EACH ROW BEGIN\n  UPDATE b SET x = 1;\nEND$$\nDELIMITER ;\nSELECT 2;";
        let s = split_script(my, Flavor::MySql);
        assert_eq!(s.len(), 3, "{s:?}");
        assert!(
            s[1].contains("UPDATE b SET x = 1;") && s[1].ends_with("END"),
            "{s:?}"
        );
    }

    #[test]
    fn every_flavor_has_its_whole_script_with_the_reference_data_in_place() {
        for f in Flavor::ALL {
            let text = f.script();
            assert!(!text.contains(INCLUDE), "{f:?}: the data is included");
            assert!(
                text.contains("INSERT INTO customers")
                    && text.contains("CREATE TABLE order_details"),
                "{f:?}"
            );
            let statements = split_script(&text, f);
            let creates = statements
                .iter()
                .filter(|s| s.to_ascii_uppercase().starts_with("CREATE TABLE"))
                .count();
            assert_eq!(creates, 13, "{f:?}: 13 tables, {statements:#?}");
            assert!(
                statements
                    .iter()
                    .any(|s| s.to_ascii_uppercase().starts_with("CREATE VIEW")),
                "{f:?}"
            );
            assert!(
                statements
                    .iter()
                    .any(|s| s.to_ascii_uppercase().contains("TRIGGER")),
                "{f:?}"
            );
            // Nothing is left half cut: every statement starts like one.
            for s in &statements {
                let first = s
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_ascii_uppercase();
                assert!(
                    ["CREATE", "INSERT", "UPDATE", "WITH", "SELECT"].contains(&first.as_str()),
                    "{f:?}: {}",
                    s.lines().next().unwrap_or_default()
                );
            }
        }
    }

    #[test]
    fn the_definition_holds_a_rule_and_no_path_of_this_machine() {
        let d = sample_definition();
        assert!(d.database.starts_with("$(AppData)/"), "{}", d.database);
        assert_eq!(d.engine, "sqlite");
        let file = sample_file().unwrap();
        assert!(file.ends_with("harborfoods.db"), "{}", file.display());
    }
}
