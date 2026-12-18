//! User components made from frames: the inside comes from the frame, the
//! outside is the exposed properties and events, streamed with the form
//! that holds them; the frame's own handlers see its components.

use std::cell::RefCell;

use ccl::frames::UserComponent;
use ccl::prelude::*;

const SEARCH_BOX: &str = "object SearchBox: Frame
  Width = 260
  Height = 30
  Exposed.Strings = (
    'Text=Edit1.Text'
    'ButtonCaption=Button1.Caption'
    'OnSearch=Button1.OnClick'
    'OnKey=Edit1.OnKeyPress')
  object Edit1: Edit
    Left = 4
    Top = 4
    Width = 180
    OnChange = SearchBoxEdit1Change
  end
  object Button1: Button
    Left = 190
    Top = 2
    Caption = 'Search'
  end
end
";

// The frame's unit, as Final Forge writes it.
ccl::form! {
    pub SearchBox in "frames_searchbox.rfm" as component {
        Edit1: Edit,
        Button1: Button,
    }
}

thread_local! {
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

#[ccl::handlers]
impl SearchBox {
    /// The frame's own logic: its components are its own, whichever form
    /// holds it.
    fn search_box_edit1_change(&mut self, sender: &mut Edit) {
        let n = sender.text().len();
        self.Button1().set_caption(if n == 0 {
            "Search".to_string()
        } else {
            format!("Search ({n})")
        });
    }
}

fn form_handlers(app: &mut App) {
    app.methods
        .register::<()>("SearchBox1Search", |_, sender, _| {
            LOG.with(|l| {
                l.borrow_mut()
                    .push(format!("search from {}", sender.name()))
            });
        });
}

#[test]
fn a_user_component_holds_its_frame_and_shows_what_it_exposes() {
    let mut app = App::headless();
    register_classes(&mut app.classes);
    register(&mut app.methods);
    form_handlers(&mut app);
    assert!(
        app.classes.construct("SearchBox").is_some(),
        "the class is the frame's name"
    );
    let form = app.create_form::<Form>();
    let text = "object Form1: Form
  object SearchBox1: SearchBox
    Left = 10
    Top = 20
    Text = 'rust'
    ButtonCaption = 'Find'
    OnSearch = SearchBox1Search
  end
end
";
    let report = ccl::rfm::load_into(&mut app, form, text).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let sb = app
        .find::<UserComponent>(form.id(), "SearchBox1")
        .expect("on the form");
    // The frame's size, the form's place.
    assert_eq!(app[sb].ctl.bounds(), Rect::bounds(10, 20, 260, 30));
    let edit = app
        .find_component(sb.id(), "Edit1")
        .expect("inside, owned by the component");
    let button = app.find_component(sb.id(), "Button1").unwrap();
    assert!(
        app.find_component(form.id(), "Edit1").is_none(),
        "not one of the form's"
    );
    assert_eq!(app.get::<Edit>(edit).unwrap().text(), "rust");
    // ButtonCaption came in first, then Text, whose change the frame's own
    // logic answered.
    assert_eq!(app.get::<Button>(button).unwrap().caption(), "Search (4)");
    app.with_taken_as::<UserComponent, _>(sb, |app, u| {
        u.set_exposed(app, "ButtonCaption", Value::Str("Go".into()))
    })
    .unwrap()
    .unwrap();
    assert_eq!(app.get::<Button>(button).unwrap().caption(), "Go");
    // The exposed event fires with the inner component as the sender.
    app.click(button);
    assert_eq!(
        LOG.with(|l| l.borrow_mut().drain(..).collect::<Vec<_>>()),
        ["search from Button1"]
    );
    // What changes inside shows outside (at idle).
    app.get_mut::<Edit>(edit).unwrap().set_text("crab");
    app.idle();
    assert_eq!(app[sb].get_prop("Text"), Some(Value::Str("crab".into())));
    // The frame's own handler ran on the change, with its own components.
    assert_eq!(app.get::<Button>(button).unwrap().caption(), "Search (4)");
    // The form streams the component, not its inside.
    let out = ccl::rfm::write(&app, form);
    assert!(
        out.contains("object SearchBox1: SearchBox")
            && out.contains("Text = 'crab'")
            && out.contains("OnSearch = SearchBox1Search"),
        "{out}"
    );
    assert!(
        !out.contains("Edit1") && !out.contains("object Button1"),
        "{out}"
    );
    // Its properties as the inspector lists them: a control's and the
    // exposed ones, with the inner kinds.
    let props = app[sb].prop_list();
    let kind = |n: &str| props.iter().find(|p| p.name == n).map(|p| p.kind);
    assert_eq!(
        (kind("Text"), kind("OnSearch"), kind("Left")),
        (
            Some(ccl::reflect::PropKind::Str),
            Some(ccl::reflect::PropKind::Event),
            Some(ccl::reflect::PropKind::Int)
        )
    );
    // Two of them on one form keep their insides apart.
    let mut app2 = App::headless();
    register_classes(&mut app2.classes);
    register(&mut app2.methods);
    let f2 = app2.create_form::<Form>();
    ccl::rfm::load_into(&mut app2, f2, "object F: Form\n  object A: SearchBox\n    Text = 'a'\n  end\n  object B: SearchBox\n    Text = 'b'\n  end\nend\n").unwrap();
    let (a, b) = (
        app2.find_component(f2.id(), "A").unwrap(),
        app2.find_component(f2.id(), "B").unwrap(),
    );
    let inner = |app: &App, c: ComponentId| {
        app.get::<Edit>(app.find_component(c, "Edit1").unwrap())
            .unwrap()
            .text()
            .to_string()
    };
    assert_eq!(
        (inner(&app2, a), inner(&app2, b)),
        ("a".to_string(), "b".to_string())
    );
}

#[test]
fn the_exposed_event_gives_its_argument_type() {
    let mut app = App::headless();
    ccl::frames::register_user_component(&mut app.classes, "SearchBox", SEARCH_BOX);
    assert_eq!(
        ccl::frames::exposed_event("SearchBox", "OnKey"),
        Some(("Edit".to_string(), "OnKeyPress".to_string()))
    );
    assert_eq!(
        ccl::frames::exposed_event("SearchBox", "Text"),
        Some(("Edit".to_string(), "Text".to_string()))
    );
    assert_eq!(ccl::frames::exposed_event("Button", "OnClick"), None);
}
