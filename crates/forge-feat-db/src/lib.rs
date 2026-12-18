//! The db features of Final Forge's IDE, a crate above the shell: the program calls [`register`] once at start.
//!
//! The paths inside are the ones the code had when it lived in the shell (`crate::designer::ide::features::...`): the
//! modules below re-export the shell's beside what is added here.

pub use forge_shell::*;

pub mod designer {
    pub use forge_shell::designer::*;
    pub mod ide {
        pub use forge_shell::designer::ide::*;
        pub mod features {
            pub use forge_shell::designer::ide::features::*;
            // What `use super::*` found in the shell's `features` module (its own imports) for the files below.
            #[allow(unused_imports)]
            use super::*;
            #[allow(unused_imports)]
            use ccl::actnlist::Action;
            #[allow(unused_imports)]
            use ccl::app::App;
            #[allow(unused_imports)]
            use ccl::comctrls::{
                NodeId, PageControl, StatusBar, TabSheet, ToolBar, ToolButton, ToolButtonStyle,
                TreeView,
            };
            #[allow(unused_imports)]
            use ccl::component::{Component, ComponentId, Handle};
            #[allow(unused_imports)]
            use ccl::controls::Control;
            #[allow(unused_imports)]
            use ccl::dialogs::{ColorDialog, OpenDialog, SaveDialog};
            #[allow(unused_imports)]
            use ccl::extctrls::{Panel, Splitter};
            #[allow(unused_imports)]
            use ccl::extra::CodeEdit;
            #[allow(unused_imports)]
            use ccl::forms::{Form, FormBase, FormControl, ScrollBox};
            #[allow(unused_imports)]
            use ccl::imglist::ImageList;
            #[allow(unused_imports)]
            use ccl::menus::{MainMenu, MenuItem, PopupMenu};
            #[allow(unused_imports)]
            use ccl::reflect::{PropKind, Value};
            #[allow(unused_imports)]
            use ccl::searchbox::SearchBox;
            #[allow(unused_imports)]
            use ccl::stdctrls::{Button, ComboBox, ComboBoxStyle, Edit, ListBox, Memo};
            #[allow(unused_imports)]
            use ccl::types::*;
            #[allow(unused_imports)]
            use std::any::Any;
            #[allow(unused_imports)]
            use std::cell::RefCell;
            #[allow(unused_imports)]
            use std::collections::HashMap;
            #[allow(unused_imports)]
            use std::path::{Path, PathBuf};
            pub mod datagen;
            pub mod datatools;
            pub mod dbdesigner;
            pub mod dbexplorer;
            pub mod dbmodel;
            pub mod dbplan;
            pub mod demodb;
            pub mod qbe;
            pub mod sqleditor;
        }
    }
}

/// Registers the IDE features of this crate.  Idempotent.
pub fn register() {
    use designer::ide::features::{dbexplorer, qbe, register_feature_call, sqleditor};
    // What the IDE core asks of these features (it names them by string: `Ide::call_feature`).
    register_feature_call("qbe.open_pending_dataset", |ide, app, _| {
        ide.with_feature::<qbe::QbeFeature, _>(app, |f, ide, app| {
            f.open_pending_dataset(ide, app);
        })
        .is_some()
    });
    register_feature_call("sqleditor.open_text", |ide, app, a| {
        let [conn, text] = a else { return false };
        ide.with_feature::<sqleditor::SqlEditorFeature, _>(app, |f, ide, app| {
            f.open_text(ide, app, conn, text, false).is_some()
        })
        .unwrap_or(false)
    });
    register_feature_call("dbexplorer.select", |ide, app, a| {
        let [conn, table] = a else { return false };
        let item = if table.is_empty() {
            dbexplorer::DbItem::Connection(conn.to_string())
        } else {
            dbexplorer::DbItem::Table(conn.to_string(), table.to_string())
        };
        ide.with_feature::<dbexplorer::DbExplorerFeature, _>(app, |f, ide, app| {
            f.load_schema(ide, app, conn);
            f.select_item(app, &item)
        }) == Some(true)
    });
    forge_shell::designer::ide::features::register_feature_provider(|| {
        vec![
            Box::new(designer::ide::features::dbexplorer::DbExplorerFeature::default()),
            Box::new(designer::ide::features::dbdesigner::DbDesignerFeature),
            Box::new(designer::ide::features::dbmodel::DbModelFeature),
            Box::new(designer::ide::features::demodb::DemoDbFeature),
            Box::new(designer::ide::features::qbe::QbeFeature::default()),
            Box::new(designer::ide::features::datatools::DataToolsFeature::default()),
            Box::new(designer::ide::features::datagen::DataGenFeature),
            Box::new(designer::ide::features::dbplan::DbPlanFeature::default()),
            Box::new(designer::ide::features::sqleditor::SqlEditorFeature::default()),
        ]
    });
}
