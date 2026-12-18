//! SQL assistance for editors that are not `.sql` scripts (the dataset SQL editor of the data
//! diagram and the Object Inspector): the same completion, signature help, hover, error marks and
//! formatting as the script editor, from the same `sqltools` code, for a schema read from the
//! dataset's connection.

use crate::sqltools::complete::ItemKind;
use crate::sqltools::usages;
use ccl::extra::codeedit::CompletionEntryKind;
use std::cell::RefCell;
use std::rc::Rc;

use ccl::app::App;
use ccl::db::schema::Schema;
use ccl::extra::codeedit::{CompletionEntry, DiagnosticSeverity, EditorDiagnostic, TextRange};
use ccl::extra::{CodeEdit, TextPos};

use crate::designer::dbmodule::{ConnectionSpec, DbEngine};
use crate::sqlrun::split;
use crate::sqltools::complete;
use crate::sqltools::dialect::Dialect;
use crate::sqltools::format::{self, FormatOptions};
use crate::sqltools::inspect;
use crate::sqltools::resolve::Catalog;

/// What the editor knows of the database behind the SQL.
#[derive(Clone)]
pub struct SqlContext {
    pub schema: Schema,
    pub dialect: Dialect,
    pub engine: Option<DbEngine>,
    /// "SQLite: harbor.db, 12 tables", or why there is no schema.
    pub label: String,
    pub spec: Option<ConnectionSpec>,
}

impl Default for SqlContext {
    fn default() -> Self {
        SqlContext {
            schema: Schema::default(),
            dialect: Dialect::Generic,
            engine: None,
            label: String::new(),
            spec: None,
        }
    }
}

impl SqlContext {
    pub fn dialect(&self) -> Dialect {
        self.dialect
    }
}

/// The context of connection component `conn` (`None`: the dataset has no connection yet).
pub fn context_of(app: &mut App, conn: Option<ccl::component::ComponentId>) -> SqlContext {
    let Some(spec) = conn.and_then(|c| ConnectionSpec::of_component(app, c)) else {
        return SqlContext {
            label: "No connection: set the dataset's Connection for completion and Run".into(),
            ..Default::default()
        };
    };
    let title = spec.database_title();
    match spec.schema(app) {
        Ok(schema) => {
            let n = schema.tables.len();
            SqlContext {
                label: format!("{}: {title}, {n} table(s)", spec.engine.caption()),
                schema,
                dialect: Dialect::from_engine(spec.engine.engine()),
                engine: Some(spec.engine),
                spec: Some(spec),
            }
        }
        Err(e) => SqlContext {
            label: format!("{}: {title} - not read ({e})", spec.engine.caption()),
            dialect: Dialect::from_engine(spec.engine.engine()),
            engine: Some(spec.engine),
            spec: Some(spec),
            ..Default::default()
        },
    }
}

/// Whether the list opens by itself where the caret is (`off`, a byte offset of `text`) because
/// of what was just typed: a word has begun, or a blank follows a word that wants a table name.
pub fn opens_by_itself(text: &str, off: usize) -> bool {
    let off = off.min(text.len());
    let Some(before) = text.get(..off) else {
        return false;
    };
    let Some(last) = before.chars().next_back() else {
        return false;
    };
    if last.is_alphabetic() || last == '_' {
        // A word that starts with a letter (not the end of a number), outside a string.
        let word: String = before
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let in_string = before.chars().filter(|c| *c == '\'').count() % 2 == 1;
        return !in_string
            && word
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == '_');
    }
    if last == ' ' {
        let t = before.trim_end();
        let word: String = t
            .chars()
            .rev()
            .take_while(|c| c.is_alphabetic())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return matches!(
            word.to_ascii_uppercase().as_str(),
            "FROM" | "JOIN" | "INTO" | "UPDATE" | "TABLE"
        ) && !t.ends_with(&format!("'{word}"));
    }
    false
}

/// Gives `code` completion (Ctrl+Space, after a dot and as you type), signature help, hover and error marks.
pub fn attach(app: &mut App, code: ccl::Handle<CodeEdit>, ctx: Rc<RefCell<SqlContext>>) {
    let id = code.id();
    app[code].set_completion_triggers(vec!['.']);
    {
        let ctx = ctx.clone();
        app[code].on_completion_request.set(move |app, _, a| {
            let (pos, ctx) = (a.pos, ctx.clone());
            app.defer_until_back(id, move |app| complete_at(app, code, pos, &ctx.borrow()));
        });
    }
    {
        let ctx = ctx.clone();
        app[code].on_signature_request.set(move |app, _, a| {
            let (pos, ctx) = (a.pos, ctx.clone());
            app.defer_until_back(id, move |app| signature_at(app, code, pos, &ctx.borrow()));
        });
    }
    {
        let ctx = ctx.clone();
        app[code].on_hover_request.set(move |app, _, pos| {
            let (pos, ctx) = (*pos, ctx.clone());
            app.defer_until_back(id, move |app| hover_at(app, code, pos, &ctx.borrow()));
        });
    }
    // As you type: the list opens when a word begins or a table name is due (not for text the program
    // fills in: only while the pane has the focus).
    let accepted = Rc::new(std::cell::Cell::new(false));
    {
        let accepted = accepted.clone();
        app[code]
            .on_completion_accepted
            .set(move |_, _, _| accepted.set(true));
    }
    {
        let ctx = ctx.clone();
        app[code].on_change.add(move |app, _, _| {
            let (ctx, accepted) = (ctx.clone(), accepted.clone());
            app.defer_until_back(id, move |app| {
                mark(app, code, &ctx.borrow());
                if accepted.replace(false) || app.screen.focused != Some(id) {
                    return;
                }
                let text = app[code].text();
                let pos = app[code].caret();
                let off = split::offset_of(&text, pos.line, pos.col);
                if opens_by_itself(&text, off) {
                    complete_at(app, code, pos, &ctx.borrow());
                }
            });
        });
    }
    mark(app, code, &ctx.borrow());
}

fn complete_at(app: &mut App, h: ccl::Handle<CodeEdit>, pos: TextPos, ctx: &SqlContext) {
    let text = app[h].text();
    let offset = split::offset_of(&text, pos.line, pos.col);
    let cat = Catalog::new(&ctx.schema, ctx.dialect());
    let c = complete::complete(&text, offset, &cat);
    if c.items.is_empty() {
        return;
    }
    let (l, col) = split::pos_of(&text, c.replace.start);
    let entries: Vec<CompletionEntry> = c
        .items
        .iter()
        .enumerate()
        .map(|(n, it)| CompletionEntry {
            label: it.label.clone(),
            kind: entry_kind(it.kind),
            detail: (!it.detail.is_empty()).then(|| it.detail.clone()),
            documentation: (!it.doc.is_empty()).then(|| it.doc.clone()),
            insert_text: it.insert_text.clone(),
            sort_text: Some(it.sort_key.clone()),
            tag: n,
            ..Default::default()
        })
        .collect();
    app[h].show_completions(TextPos::new(l, col), entries);
}

fn signature_at(app: &mut App, h: ccl::Handle<CodeEdit>, pos: TextPos, ctx: &SqlContext) {
    let text = app[h].text();
    let offset = split::offset_of(&text, pos.line, pos.col);
    let cat = Catalog::new(&ctx.schema, ctx.dialect());
    match complete::signature_help(&text, offset, &cat) {
        Some(sig) => {
            let (label, range) = signature_label(&sig.signature, &sig.params, sig.active);
            let doc = (!sig.doc.is_empty()).then_some(sig.doc.as_str());
            app[h].show_signature(&label, doc, range, (0, 1));
        }
        None => app[h].hide_signature(),
    }
}

fn hover_at(app: &mut App, h: ccl::Handle<CodeEdit>, pos: TextPos, ctx: &SqlContext) {
    let text = app[h].text();
    let offset = split::offset_of(&text, pos.line, pos.col);
    let cat = Catalog::new(&ctx.schema, ctx.dialect());
    if let Some(md) = hover_markdown(&text, offset, &cat, &ctx.schema) {
        app[h].show_hover(pos, &md);
    }
}

/// The error marks of the text (needs the schema: without tables only the syntax is checked).
pub fn mark(app: &mut App, h: ccl::Handle<CodeEdit>, ctx: &SqlContext) {
    if !app.exists(h.id()) {
        return;
    }
    let text = app[h].text();
    let cat = Catalog::new(&ctx.schema, ctx.dialect());
    let diags: Vec<EditorDiagnostic> = inspect::inspect(&text, &cat)
        .into_iter()
        .map(|d| {
            let (a, b) = (
                split::pos_of(&text, d.span.start),
                split::pos_of(&text, d.span.end),
            );
            EditorDiagnostic {
                range: TextRange::new(TextPos::new(a.0, a.1), TextPos::new(b.0, b.1)),
                severity: match d.severity {
                    inspect::Severity::Error => DiagnosticSeverity::Error,
                    inspect::Severity::Warning => DiagnosticSeverity::Warning,
                    inspect::Severity::Info => DiagnosticSeverity::Info,
                },
                message: d.message,
                source: Some("sql".into()),
                code: Some(d.code.to_string()),
                related: Vec::new(),
            }
        })
        .collect();
    app[h].set_diagnostics(diags);
}

/// The formatted SQL of `text` for `ctx`'s dialect.
pub fn formatted(text: &str, ctx: &SqlContext) -> String {
    format::format(text, ctx.dialect(), &FormatOptions::default())
}

// ---- helpers moved down from the shell's SQL editor (the designer's data editors use them too) ----

pub fn entry_kind(k: ItemKind) -> CompletionEntryKind {
    match k {
        ItemKind::Keyword => CompletionEntryKind::Keyword,
        ItemKind::Table => CompletionEntryKind::Table,
        ItemKind::View => CompletionEntryKind::View,
        ItemKind::Cte => CompletionEntryKind::Class,
        ItemKind::Column => CompletionEntryKind::Field,
        ItemKind::Alias => CompletionEntryKind::Variable,
        ItemKind::Function => CompletionEntryKind::Function,
        ItemKind::Schema => CompletionEntryKind::Module,
        ItemKind::Join => CompletionEntryKind::Snippet,
        ItemKind::Type => CompletionEntryKind::TypeParameter,
        ItemKind::Snippet => CompletionEntryKind::Snippet,
        ItemKind::PrimaryKey => CompletionEntryKind::Key,
        ItemKind::ForeignKey => CompletionEntryKind::Reference,
        ItemKind::Param => CompletionEntryKind::Value,
    }
}

/// The signature label with the character range of parameter `active` of `params` in it.
pub fn signature_label(
    sig: &str,
    params: &[String],
    active: usize,
) -> (String, Option<(usize, usize)>) {
    let mut from = sig.find('(').map_or(0, |i| i + 1);
    let mut range = None;
    for (k, p) in params.iter().enumerate() {
        let Some(at) = sig[from..].find(p.as_str()) else {
            break;
        };
        let (a, b) = (from + at, from + at + p.len());
        if k == active {
            range = Some((sig[..a].chars().count(), sig[..b].chars().count()));
        }
        from = b;
    }
    (sig.to_string(), range)
}

/// The markdown the hover shows for the name at `offset`, when it is something the schema or the
/// dialect knows.
pub fn hover_markdown(
    text: &str,
    offset: usize,
    cat: &Catalog<'_>,
    schema: &Schema,
) -> Option<String> {
    use crate::sqltools::usages::Definition;
    if let Some(u) = usages::find_usages(text, cat, offset) {
        match u.definition {
            Some(Definition::Column { table, name }) => {
                let t = schema.table(&table)?;
                let c = t.column(&name)?;
                let mut notes: Vec<String> = Vec::new();
                if t.primary_key.iter().any(|k| k.eq_ignore_ascii_case(&name)) {
                    notes.push("primary key".into());
                }
                for fk in t
                    .foreign_keys
                    .iter()
                    .filter(|f| f.columns.iter().any(|x| x.eq_ignore_ascii_case(&name)))
                {
                    let k = fk
                        .columns
                        .iter()
                        .position(|x| x.eq_ignore_ascii_case(&name))
                        .unwrap_or(0);
                    notes.push(format!(
                        "foreign key to {}.{}",
                        fk.ref_table,
                        fk.ref_columns.get(k).cloned().unwrap_or_default()
                    ));
                }
                notes.push(if c.nullable {
                    "nullable".into()
                } else {
                    "not null".into()
                });
                if let Some(d) = &c.default {
                    notes.push(format!("default {d}"));
                }
                if c.auto_increment {
                    notes.push("auto-increment".into());
                }
                return Some(format!(
                    "**{}.{}** `{}`\n\n{}",
                    t.name,
                    c.name,
                    c.data_type,
                    notes.join(", ")
                ));
            }
            Some(Definition::Table(name)) => {
                let t = schema.table(&name)?;
                let cols: Vec<String> = t
                    .columns
                    .iter()
                    .take(12)
                    .map(|c| format!("{} {}", c.name, c.data_type))
                    .collect();
                let more = if t.columns.len() > 12 { ", ..." } else { "" };
                return Some(format!(
                    "**{}** ({})\n\n{}{more}",
                    t.qualified_name(),
                    if t.kind == ccl::db::schema::TableKind::View {
                        "view"
                    } else {
                        "table"
                    },
                    cols.join(", ")
                ));
            }
            Some(Definition::InText(_)) => {
                return Some(format!("`{}` is defined in this statement", u.name));
            }
            None => {}
        }
    }
    // A function name: its signature.
    let word: String = {
        let start = text[..offset]
            .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
            .map_or(0, |i| i + 1);
        let end = offset
            + text[offset..]
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(text.len() - offset);
        text[start..end].to_string()
    };
    if word.is_empty() {
        return None;
    }
    cat.dialect()
        .functions()
        .into_iter()
        .find(|(n, _, _)| n.eq_ignore_ascii_case(&word))
        .map(|(_, sig, doc)| format!("`{sig}`\n\n{doc}"))
}

#[cfg(test)]
mod tests {
    use super::opens_by_itself;

    #[test]
    fn the_list_opens_for_a_word_and_for_a_table_name_due() {
        for (text, yes) in [
            ("select * from ", true),
            ("select * from c", true),
            ("SELECT * FROM a JOIN ", true),
            ("insert into ", true),
            ("select ", false),
            ("select 12", false),
            ("select x, ", false),
            ("select 'ab", false),
            ("", false),
            ("select * from c.", false),
            ("select * from c where ", false),
        ] {
            assert_eq!(opens_by_itself(text, text.len()), yes, "{text:?}");
        }
    }
}
