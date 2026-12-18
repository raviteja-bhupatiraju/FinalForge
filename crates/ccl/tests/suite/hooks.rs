//! The extension points later packages build on: `Control::edit_command`
//! and standard action classes.

use ccl::actnlist::{StandardAction, register_standard_action, standard_actions};
use ccl::controls::EditCommand;
use ccl::prelude::*;

/// A control that copies its text to a log.
#[derive(Debug, ccl::Component)]
#[ccl(class = "Clip", size = (80, 20), own_component)]
pub struct Clip {
    #[ccl(control)]
    ctl: ControlBase,
    #[ccl(property)]
    text: String,
    copied: Vec<String>,
}

impl Component for Clip {}
impl Control for Clip {
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        cmd == EditCommand::Copy && !self.text.is_empty()
    }
    fn edit_command(&mut self, _app: &mut App, cmd: EditCommand) -> bool {
        if cmd != EditCommand::Copy {
            return false;
        }
        self.copied.push(self.text.clone());
        true
    }
}

/// A standard action like `TEditCopy`.
struct TestCopy;

impl StandardAction for TestCopy {
    fn class_name(&self) -> &'static str {
        "TestCopy"
    }
    fn category(&self) -> &'static str {
        "Edit"
    }
    fn init(&self, action: &mut Action) {
        action.set_caption("&Copy");
        action.set_category("Edit");
    }
    fn handles_target(&self, app: &App, target: ComponentId) -> bool {
        app.control(target)
            .is_some_and(|c| c.handles_edit_commands())
    }
    fn update_target(&self, app: &mut App, action: &mut Action, target: ComponentId) {
        action.set_enabled(app.edit_command_enabled(target, EditCommand::Copy));
    }
    fn execute_target(&self, app: &mut App, _action: &mut Action, target: ComponentId) {
        app.edit_command(target, EditCommand::Copy);
    }
}

static TEST_COPY: TestCopy = TestCopy;

#[test]
fn edit_commands_default_to_nothing() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    assert!(!app.control(b).unwrap().handles_edit_commands());
    assert!(!app.edit_command_enabled(b, EditCommand::Copy));
    assert!(!app.edit_command(b, EditCommand::SelectAll));
}

#[test]
fn a_standard_action_streams_as_its_class_and_runs_against_a_target() {
    let mut app = App::headless();
    app.classes.register::<Clip>();
    register_standard_action(&mut app.classes, &TEST_COPY);
    assert!(
        standard_actions()
            .iter()
            .any(|c| c.class_name() == "TestCopy")
    );
    assert_eq!(
        app.classes.type_path("TestCopy"),
        Some("ccl::actnlist::Action")
    );
    let f = app.create_form::<Form>();
    let rfm = "object F: Form\n  object ActionList1: ActionList\n    object Copy1: TTestCopy\n      ShortCut = 'Ctrl+C'\n    end\n  end\n  object Clip1: Clip\n    Text = 'abc'\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    // An Action like any other, of its own class.
    let action = app.find::<Action>(f.id(), "Copy1").unwrap();
    assert_eq!(app[action].class_name(), "TestCopy");
    assert_eq!(app[action].caption(), "&Copy");
    assert!(app[action].action_list().is_some());
    let text = ccl::rfm::write(&app, f);
    assert!(text.contains("object Copy1: TestCopy"), "{text}");
    // What a dispatcher does with it.
    let clip = app.find::<Clip>(f.id(), "Clip1").unwrap();
    let class = app[action].standard_class().unwrap();
    assert!(class.handles_target(&app, clip.id()));
    app.with_taken_as::<Action, _>(action, |app, a| class.update_target(app, a, clip.id()));
    assert!(app[action].enabled());
    app.with_taken_as::<Action, _>(action, |app, a| class.execute_target(app, a, clip.id()));
    assert_eq!(app[clip].copied, vec!["abc".to_string()]);
    app[clip].set_text("");
    app.with_taken_as::<Action, _>(action, |app, a| class.update_target(app, a, clip.id()));
    assert!(!app[action].enabled());
}

#[test]
fn class_registry_reports_each_class_rust_type_path() {
    let app = App::headless();
    for (class, path) in [
        ("Edit", "ccl::stdctrls::Edit"),
        ("ListBox", "ccl::stdctrls::ListBox"),
        ("PaintBox", "ccl::extctrls::PaintBox"),
        ("Image", "ccl::extctrls::ImageControl"),
        ("TreeView", "ccl::comctrls::TreeView"),
        ("TabControl", "ccl::comctrls::TabControl"),
        ("DBGrid", "ccl::db::grid::DBGrid"),
    ] {
        assert_eq!(app.classes.type_path(class), Some(path), "{class}");
    }
}
