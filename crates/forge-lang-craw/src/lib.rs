//! craw in Final Forge, a language crate above the shell: the program calls [`register`] once at start.
//!
//! The paths inside are the ones the code had when it lived in the core and the shell (`crate::lang::...`,
//! `crate::designer::ide::features::...`): the modules below re-export the originals beside what is added here.

pub use forge_shell::*;

pub mod lang {
    pub use forge_shell::lang::*;
    pub mod craw;
    pub mod craw_android;
    pub mod craw_capabilities;
    pub mod craw_control_gallery;
    pub mod craw_debug;
    pub mod craw_forms;
    pub mod craw_highlight;
    pub mod craw_modes;
    pub mod craw_python_extension_pyo3;
    pub mod craw_shared_library;
    pub mod craw_tests;
}

pub mod designer {
    pub use forge_shell::designer::*;
    pub mod ide {
        pub use forge_shell::designer::ide::*;
        // What `use super::*` found in ide.rs (its own imports) for the ide-level modules below.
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
        use ccl::forms::{Form, FormBase, FormControl, ScrollBox};
        #[allow(unused_imports)]
        use ccl::imglist::ImageList;
        #[allow(unused_imports)]
        use ccl::menus::{MainMenu, MenuItem, PopupMenu};
        #[allow(unused_imports)]
        use ccl::reflect::{PropKind, Value};
        #[allow(unused_imports)]
        use ccl::stdctrls::{Button, ComboBox, ComboBoxStyle, Edit, ListBox, Memo};
        #[allow(unused_imports)]
        use ccl::types::*;
        #[allow(unused_imports)]
        use std::collections::HashMap;
        pub mod craw_forms;
        pub mod features {
            pub use forge_shell::designer::ide::features::*;
            // What `use super::*` found in the shell's `features` module (its own imports) for the files below.
            #[allow(unused_imports)]
            use super::{Ide, IdeCommand};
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
            pub mod craw;
        }
    }
}

pub mod lsp {
    pub use forge_shell::lsp::*;
    #[cfg(test)]
    pub mod craw_real;
}

/// Registers the language(s) and the IDE features of this crate. Idempotent.
pub fn register() {
    forge_shell::lang::register(&lang::craw::Craw);
    forge_shell::designer::ide::features::register_feature_provider(|| {
        vec![Box::new(
            designer::ide::features::craw::CrawFeature::default(),
        )]
    });
}
