//! The tools features of Final Forge's IDE, a crate above the shell: the program calls [`register`] once at start.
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
            pub mod a11y;
            pub mod coverage;
            pub mod deps;
            pub mod form_preview;
            pub mod i18n;
            pub mod markdown;
            pub mod mcp;
            pub mod refactor_ui;
            pub mod remote;
            pub mod runtarget;
            pub mod structural;
            pub mod style_designer;
            pub mod timeline;
            pub mod toolgroups;
            pub mod uml;
            pub mod zen;
        }
    }
}

/// Registers the IDE features of this crate.  Idempotent.
pub fn register() {
    forge_shell::designer::ide::features::register_feature_provider(|| {
        vec![
            Box::new(designer::ide::features::a11y::A11yFeature::default()),
            Box::new(designer::ide::features::coverage::CoverageFeature::default()),
            Box::new(designer::ide::features::deps::DepsFeature::default()),
            Box::new(designer::ide::features::form_preview::FormPreviewFeature::default()),
            Box::new(designer::ide::features::i18n::I18nFeature::default()),
            Box::new(designer::ide::features::markdown::MarkdownFeature::default()),
            Box::new(designer::ide::features::mcp::McpFeature::default()),
            Box::new(designer::ide::features::refactor_ui::RefactorFeature::default()),
            Box::new(designer::ide::features::remote::RemoteFeature::default()),
            Box::new(designer::ide::features::runtarget::RunTargetFeature::default()),
            Box::new(designer::ide::features::style_designer::StyleDesignerFeature),
            Box::new(designer::ide::features::structural::StructuralFeature::default()),
            Box::new(designer::ide::features::timeline::TimelineFeature::default()),
            Box::new(designer::ide::features::toolgroups::ToolGroupsFeature),
            Box::new(designer::ide::features::uml::UmlFeature),
            Box::new(designer::ide::features::zen::ZenFeature),
        ]
    });
}
