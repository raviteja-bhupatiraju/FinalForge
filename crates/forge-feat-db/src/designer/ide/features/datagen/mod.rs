//! Test data for several tables at once (the Database Explorer's Data > Generate Test Data for
//! Several Tables): row counts per table, how each column is made (guessed from its name, type,
//! keys and `CHECK` constraints, changeable), foreign keys that pick rows of the parent tables,
//! a preview, a check, and a run in one transaction with progress and cancel.  The engine is
//! [`crate::dbdata::mockset`]; this is the window around it.

pub mod dialog;
pub mod settings;

use super::datatools::wizards::Conn;
use super::dbexplorer::{DbExplorerFeature, DbItem};
use super::*;

pub const OPEN: &str = "DataGen.Open";

#[derive(Default)]
pub struct DataGenFeature;

impl IdeFeature for DataGenFeature {
    fn id(&self) -> &'static str {
        "datagen"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![CommandSpec::new(
            OPEN,
            "Database: Generate Test Data for Several Tables...",
        )]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        if id != OPEN {
            return;
        }
        let me = ide.component_id();
        let item = ide
            .with_feature::<DbExplorerFeature, _>(app, |f, _, app| f.selected_item(app))
            .flatten();
        let Some(item) = item else {
            return ide.set_status(
                app,
                "Select a connection or a table in the Database Explorer first.",
            );
        };
        let name = item.connection().to_string();
        let Some(def) = ide
            .with_feature::<DbExplorerFeature, _>(app, |f, _, _| f.definition(&name))
            .flatten()
        else {
            return ide.set_status(
                app,
                format!("{name} is not a connection of the Database Explorer."),
            );
        };
        let conn = match Conn::of(def) {
            Ok(c) => c,
            Err(e) => return ide.set_status(app, e),
        };
        let schema = match ide
            .with_feature::<DbExplorerFeature, _>(app, |f, ide, app| f.schema(ide, app, &name))
        {
            Some(Ok(s)) => s,
            Some(Err(e)) => return ide.set_status(app, e),
            None => return ide.set_status(app, "The Database Explorer is busy."),
        };
        let pre = match &item {
            DbItem::Table(_, t) | DbItem::Column(_, t, _) | DbItem::ForeignKey(_, t, _) => {
                schema.table(t).map(|t| t.qualified_name())
            }
            DbItem::Connection(_) => None,
        };
        app.defer_until_back(me, move |app| dialog::open(app, me, conn, schema, pre));
    }
}
