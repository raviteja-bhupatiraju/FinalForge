//! A server's code actions sorted for the Refactor menu.

use lsp_types as lt;

use super::matrix::Op;

/// The Refactor menu's groups, in menu order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    Extract,
    Inline,
    Rewrite,
    Move,
    Generate,
    Source,
    QuickFix,
    Other,
}

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Group::Extract => "Extract",
            Group::Inline => "Inline",
            Group::Rewrite => "Convert",
            Group::Move => "Move",
            Group::Generate => "Generate",
            Group::Source => "Source",
            Group::QuickFix => "Quick fix",
            Group::Other => "Other",
        }
    }
}

/// One code action of the menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Its place in the server's answer.
    pub index: usize,
    pub title: String,
    pub kind: String,
    pub group: Group,
    pub preferred: bool,
    /// Why the server says it cannot run here.
    pub disabled: Option<String>,
    /// The refactoring of the matrix it is.
    pub op: Option<Op>,
}

impl Entry {
    /// The menu line: `Extract: Extract into function`.
    pub fn label(&self) -> String {
        let star = if self.preferred { " \u{2605}" } else { "" };
        match &self.disabled {
            Some(why) => format!("{}: {} (not here: {why})", self.group.name(), self.title),
            None => format!("{}: {}{star}", self.group.name(), self.title),
        }
    }
}

fn has(title: &str, words: &[&str]) -> bool {
    let t = title.to_ascii_lowercase();
    words.iter().any(|w| t.contains(w))
}

/// The group and refactoring of a code action by its kind and title.
pub fn classify_parts(kind: &str, title: &str) -> (Group, Option<Op>) {
    let t = title.to_ascii_lowercase();
    let kind = kind.to_ascii_lowercase();
    let kind = kind.as_str();
    if kind.starts_with("source.organizeimports") {
        return (Group::Source, Some(Op::OrganizeImports));
    }
    if kind.starts_with("source") {
        return (Group::Source, None);
    }
    if kind.starts_with("refactor.extract")
        || t.starts_with("extract")
        || t.starts_with("introduce")
    {
        let op = if has(title, &["parameter"]) {
            Some(Op::IntroduceParameter)
        } else if has(title, &["function", "method"]) {
            Some(Op::ExtractFunction)
        } else if has(title, &["variable", "constant", "local"]) {
            Some(Op::ExtractVariable)
        } else if has(title, &["module", "file"]) {
            return (Group::Move, Some(Op::MoveToModule));
        } else {
            None
        };
        return (Group::Extract, op);
    }
    if kind.starts_with("refactor.inline") || t.starts_with("inline") {
        let op = if has(title, &["variable", "constant", "local"]) {
            Some(Op::InlineVariable)
        } else {
            Some(Op::InlineFunction)
        };
        return (Group::Inline, op);
    }
    if kind.starts_with("refactor.move") || t.starts_with("move ") {
        return (Group::Move, Some(Op::MoveToModule));
    }
    if has(title, &["change signature"]) {
        return (Group::Rewrite, Some(Op::ChangeSignature));
    }
    if t.starts_with("generate")
        || t.starts_with("implement ")
        || t.starts_with("add constructor")
        || t.starts_with("add getter")
        || t.starts_with("add setter")
        || t.starts_with("derive ")
    {
        return (Group::Generate, Some(Op::Generate));
    }
    if t.starts_with("wrap ") || t.starts_with("surround") {
        return (Group::Rewrite, Some(Op::SurroundWith));
    }
    if kind.starts_with("refactor.rewrite") || kind == "refactor" {
        return (Group::Rewrite, Some(Op::ConvertForm));
    }
    if kind.starts_with("quickfix") {
        return (Group::QuickFix, None);
    }
    (Group::Other, None)
}

/// Sorts one action.
pub fn classify(index: usize, action: &lt::CodeActionOrCommand) -> Entry {
    match action {
        lt::CodeActionOrCommand::Command(c) => {
            let (group, op) = classify_parts("", &c.title);
            Entry {
                index,
                title: c.title.clone(),
                kind: String::new(),
                group,
                preferred: false,
                disabled: None,
                op,
            }
        }
        lt::CodeActionOrCommand::CodeAction(a) => {
            let kind = a
                .kind
                .as_ref()
                .map(|k| k.as_str().to_string())
                .unwrap_or_default();
            let (group, op) = classify_parts(&kind, &a.title);
            Entry {
                index,
                title: a.title.clone(),
                kind,
                group,
                preferred: a.is_preferred == Some(true),
                disabled: a.disabled.as_ref().map(|d| d.reason.clone()),
                op,
            }
        }
    }
}

/// The Refactor menu's entries: refactorings and generators in group
/// order, preferred ones first in a group; quick fixes only with
/// `quick_fixes`.  Actions the server disables stay, marked.
pub fn menu_entries(actions: &[lt::CodeActionOrCommand], quick_fixes: bool) -> Vec<Entry> {
    let mut v: Vec<Entry> = actions
        .iter()
        .enumerate()
        .map(|(i, a)| classify(i, a))
        .filter(|e| quick_fixes || e.group != Group::QuickFix)
        .collect();
    v.sort_by_key(|e| (e.group, e.disabled.is_some(), !e.preferred, e.index));
    v
}

/// The first usable action that is `op`.
pub fn find_op(actions: &[lt::CodeActionOrCommand], op: Op) -> Option<usize> {
    actions
        .iter()
        .enumerate()
        .map(|(i, a)| classify(i, a))
        .find(|e| e.op == Some(op) && e.disabled.is_none())
        .map(|e| e.index)
}
