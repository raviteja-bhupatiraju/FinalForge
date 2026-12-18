//! The plain types of a builder: where a nested query is, the frames around it, copied boxes, the linked statement.

use super::*;

/// Where a nested query is in its parent: the query being edited is one of these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// The part after the n-th set operation (`UNION`...).
    Union(usize),
    /// The derived table of a box.
    Derived(u32),
    /// The subquery of the n-th field's condition (`IN (SELECT ...)`).
    Sub(usize),
    /// The n-th `EXISTS` condition.
    Exists(usize),
    /// The n-th `WITH` query.
    Cte(usize),
}

impl Step {
    pub fn get<'a>(&self, q: &'a Query) -> Option<&'a Query> {
        match *self {
            Step::Union(k) => q.unions.get(k).map(|u| &*u.query),
            Step::Derived(id) => match &q.table(id)?.source {
                Source::Query(s) => Some(s),
                Source::Table(_) => None,
            },
            Step::Sub(k) => q.fields.get(k)?.sub.as_ref().map(|s| &*s.query),
            Step::Exists(k) => q.exists.get(k).map(|e| &*e.query),
            Step::Cte(k) => q.ctes.get(k).map(|c| &*c.query),
        }
    }

    /// Puts `child` in its place in `q`; `false` when the place is gone.
    pub fn set(&self, q: &mut Query, child: Query) -> bool {
        let child = Box::new(child);
        match *self {
            Step::Union(k) => q.unions.get_mut(k).map(|u| u.query = child).is_some(),
            Step::Derived(id) => match q.table_mut(id).map(|t| &mut t.source) {
                Some(Source::Query(s)) => {
                    *s = child;
                    true
                }
                _ => false,
            },
            Step::Sub(k) => q
                .fields
                .get_mut(k)
                .and_then(|f| f.sub.as_mut())
                .map(|s| s.query = child)
                .is_some(),
            Step::Exists(k) => q.exists.get_mut(k).map(|e| e.query = child).is_some(),
            Step::Cte(k) => q.ctes.get_mut(k).map(|c| c.query = child).is_some(),
        }
    }

    /// How the breadcrumb names this step of `parent`.
    pub fn label(&self, parent: &Query) -> String {
        match *self {
            Step::Union(k) => parent.unions.get(k).map_or_else(
                || "part".to_string(),
                |u| format!("{} {}", u.op.sql(), k + 1),
            ),
            Step::Derived(id) => format!("derived table {}", parent.alias_of(id)),
            Step::Sub(k) => parent.fields.get(k).map_or_else(
                || "subquery".to_string(),
                |f| format!("subquery of {}", f.column),
            ),
            Step::Exists(k) => format!("EXISTS {}", k + 1),
            Step::Cte(k) => parent
                .ctes
                .get(k)
                .map_or_else(|| "WITH".to_string(), |c| format!("WITH {}", c.name)),
        }
    }
}

/// A query the builder left to edit one inside it: the outer one, where the inner goes back, and the
/// undo steps of the outer.
pub(super) struct Frame {
    pub(super) parent: Query,
    pub(super) step: Step,
    pub(super) undo: Vec<Query>,
    pub(super) redo: Vec<Query>,
}

/// A copied box: what it reads and its alias, with its place relative to the first copied box.
#[derive(Clone, Debug)]
pub struct CopiedBox {
    pub(super) source: Source,
    pub(super) alias: String,
    pub(super) dx: i32,
    pub(super) dy: i32,
}

/// The statement of an SQL script a builder is linked to (the Query Editor opened from the SQL editor).
#[derive(Clone, Debug)]
pub struct Origin {
    pub path: PathBuf,
    /// The statement's byte range in the script.
    pub start: usize,
    pub end: usize,
    /// The whole script as of the last synchronization (edits are found against it).
    pub snapshot: String,
    /// The statement's text as of the last synchronization.
    pub statement: String,
    /// Why the designer's edits are not written to the script (its SQL could not be read exactly).
    pub locked: Option<String>,
    /// The design surface and the query dataset whose `SQL` property this is (instead of a script).
    pub dataset: Option<(ComponentId, ComponentId)>,
}
