//! `UpdateSQL` (feature `db-updatesql`): the statements that write a
//! dataset's records instead of the generated ones (FireDAC's
//! `TFDUpdateSQL`): a query over a join, a view, or a table that needs
//! its own `INSERT`, `UPDATE` or `DELETE` (a stored procedure call, a
//! soft delete).  `DataSet` names the dataset it writes for.
//!
//! The statements' parameters are the record's fields: `:NEW_name` its
//! new value, `:OLD_name` its value before the change, `:name` the new
//! one.  An empty statement leaves that kind of change to the generated
//! SQL.  `FetchRowSQL` reads a written record back (`RefreshMode =
//! rmAll`).

use super::writer::Statements;
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Operation};

/// `UpdateSQL`.
#[derive(Debug, Default)]
pub struct UpdateSQL {
    pub(crate) base: ComponentBase,
    /// `DataSet`: the dataset whose records it writes.
    pub data_set: Option<ComponentId>,
    /// `InsertSQL`.
    pub insert_sql: Vec<String>,
    /// `ModifySQL`.
    pub modify_sql: Vec<String>,
    /// `DeleteSQL`.
    pub delete_sql: Vec<String>,
    /// `FetchRowSQL`.
    pub fetch_row_sql: Vec<String>,
}

crate::impl_component!(UpdateSQL, class = "UpdateSQL", base = base);

impl Component for UpdateSQL {
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove && self.data_set == Some(component) {
            self.data_set = None;
        }
    }
}

crate::published! {
    impl UpdateSQL {
        @base base;
        DataSet: Ref { get(s) s.data_set; set(s, v) s.data_set = v; }
        InsertSQL: Strings { get(s) s.insert_sql.clone(); set(s, v) s.insert_sql = v; }
        ModifySQL: Strings { get(s) s.modify_sql.clone(); set(s, v) s.modify_sql = v; }
        DeleteSQL: Strings { get(s) s.delete_sql.clone(); set(s, v) s.delete_sql = v; }
        FetchRowSQL: Strings { get(s) s.fetch_row_sql.clone(); set(s, v) s.fetch_row_sql = v; }
    }
}

impl UpdateSQL {
    /// Its statements.
    pub fn statements(&self) -> Statements {
        Statements {
            insert: self.insert_sql.join("\n"),
            modify: self.modify_sql.join("\n"),
            delete: self.delete_sql.join("\n"),
            fetch_row: self.fetch_row_sql.join("\n"),
        }
    }
}

/// The statements of the `UpdateSQL` (owned with dataset `ds`) whose
/// `DataSet` is `ds`.
pub(crate) fn statements_for(
    app: &App,
    ds: ComponentId,
    owner: Option<ComponentId>,
) -> Option<Statements> {
    // The dataset is taken out of the registry while it opens: its owner comes from the dataset.
    let owner = owner.or_else(|| app.get_dyn(ds)?.base().owner())?;
    app.registry.owned_by(owner).into_iter().find_map(|id| {
        app.get::<UpdateSQL>(id)
            .filter(|u| u.data_set == Some(ds))
            .map(UpdateSQL::statements)
    })
}
