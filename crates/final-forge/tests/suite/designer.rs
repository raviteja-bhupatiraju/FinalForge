//! The form designer and the single-window IDE.

use crate::support_designer::design_in;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::{AlignCommand, DesignSurface, bounds_in_root};

/// A host form with an embedded design root and an attached surface.
pub(crate) fn setup() -> (App, ComponentId, ComponentId, Handle<DesignSurface>) {
    let mut app = App::headless();
    app.classes.register::<chart_stub::Chart>();
    design_in(app, (600, 500), (20, 30, 400, 300))
}

/// Converts root-client coordinates to host-client coordinates.
pub(crate) fn host_point(
    app: &App,
    host: ComponentId,
    surface: Handle<DesignSurface>,
    p: Point,
) -> Point {
    let r = bounds_in_root(app, host, surface.id());
    Point::new(r.left + p.x, r.top + p.y)
}

#[test]
fn embedded_form_is_a_child_and_surface_sits_on_top() {
    final_forge::register_languages();
    let (app, host, root, surface) = setup();
    assert_eq!(app.control(root).unwrap().ctl().parent(), Some(host));
    assert!(app.top_level_forms() == vec![host]);
    assert_eq!(
        app.parent_form(root),
        Some(host),
        "GetParentForm skips embedded forms"
    );
    assert_eq!(app.nearest_form(root), Some(root));
    let kids = app.control(host).unwrap().ctl().children().to_vec();
    assert_eq!(
        kids,
        vec![root, surface.id()],
        "the overlay is above the root"
    );
    // Drawn at the top left of the host; its own Left and Top are kept
    // (and saved) for the program's window.
    let o = final_forge::designer::design_origin(app.metrics());
    assert_eq!(
        app.control(surface).unwrap().ctl().bounds(),
        Rect::bounds(o.x, o.y, 400, 300)
    );
    assert_eq!(
        final_forge::designer::form_position(root),
        Some(Point::new(20, 30))
    );
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("  Left = 20\n") && text.contains("  Top = 30\n"),
        "{text}"
    );
    assert!(app.get_dyn(root).unwrap().base().is_designing());
    assert_eq!(
        app.control_at_pos(host, Point::new(o.x + 5, o.y + 5))
            .map(|(id, _)| id),
        Some(surface.id())
    );
}

#[test]
fn create_select_move_resize_undo() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = setup();
    // Palette click: a pending class is placed on the next click.
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .pending_class = Some("Button".into());
    app.click_at(host, host_point(&app, host, surface, Point::new(43, 45)));
    let button = app
        .find::<Button>(root, "Button1")
        .expect("Button1 created");
    assert_eq!(
        app.control(button).unwrap().ctl().bounds(),
        Rect::bounds(40, 48, 75, 25),
        "snapped to the 8px grid"
    );
    assert_eq!(app.get::<Button>(button).unwrap().caption(), "Button1");
    assert!(app.get_dyn(button.id()).unwrap().base().is_designing());
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selection(),
        &[button.id()]
    );
    assert!(app.get::<DesignSurface>(surface).unwrap().designer.modified);

    // Clicking the form background selects the root.
    app.click_at(host, host_point(&app, host, surface, Point::new(300, 250)));
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected(),
        Some(root)
    );

    // Drag the button by 24,16 (mouse down inside it, move, up).
    let from = host_point(&app, host, surface, Point::new(60, 60));
    let to = host_point(&app, host, surface, Point::new(84, 76));
    app.mouse_down(host, MouseButton::Left, ShiftState::empty(), from);
    app.mouse_move(host, ShiftState::empty(), to);
    assert!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .is_dragging()
    );
    app.mouse_up(host, MouseButton::Left, ShiftState::empty(), to);
    assert_eq!(
        app.control(button).unwrap().ctl().bounds(),
        Rect::bounds(64, 64, 75, 25)
    );
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected(),
        Some(button.id())
    );

    // Resize with the bottom-right handle.
    let br = host_point(&app, host, surface, Point::new(64 + 75, 64 + 25));
    let br2 = host_point(&app, host, surface, Point::new(64 + 75 + 40, 64 + 25 + 8));
    app.mouse_down(host, MouseButton::Left, ShiftState::empty(), br);
    app.mouse_move(host, ShiftState::empty(), br2);
    app.mouse_up(host, MouseButton::Left, ShiftState::empty(), br2);
    assert_eq!(
        app.control(button).unwrap().ctl().bounds(),
        Rect::bounds(64, 64, 115, 33)
    );

    // Keyboard nudges and undo/redo.
    app.set_focus(surface.id());
    app.key_down(
        VirtualKey::RIGHT,
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
    );
    assert_eq!(app.control(button).unwrap().ctl().left(), 72);
    app.key_down(
        VirtualKey::from_char('z'),
        ShiftState::of(&[ShiftKey::Ctrl]),
    );
    let button = app.find::<Button>(root, "Button1").unwrap();
    assert_eq!(
        app.control(button).unwrap().ctl().bounds(),
        Rect::bounds(64, 64, 115, 33),
        "undo restores the nudge"
    );
    app.key_down(
        VirtualKey::from_char('z'),
        ShiftState::of(&[ShiftKey::Ctrl]),
    );
    let button = app.find::<Button>(root, "Button1").unwrap();
    assert_eq!(
        app.control(button).unwrap().ctl().bounds(),
        Rect::bounds(64, 64, 75, 25),
        "undo restores the resize"
    );
    app.key_down(
        VirtualKey::from_char('y'),
        ShiftState::of(&[ShiftKey::Ctrl]),
    );
    let button = app.find::<Button>(root, "Button1").unwrap();
    assert_eq!(
        app.control(button).unwrap().ctl().bounds(),
        Rect::bounds(64, 64, 115, 33),
        "redo"
    );
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected(),
        Some(button.id()),
        "selection survives by name"
    );

    // Delete and undo the delete.
    app.key_down(VirtualKey::DELETE, ShiftState::empty());
    assert!(app.find::<Button>(root, "Button1").is_none());
    app.key_down(
        VirtualKey::from_char('z'),
        ShiftState::of(&[ShiftKey::Ctrl]),
    );
    assert!(app.find::<Button>(root, "Button1").is_some());
}

#[test]
fn rubber_band_selects_and_align_and_z_order_commands_work_in_containers() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = setup();
    let panel = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Panel", Point::new(16, 16))
        })
        .flatten()
        .unwrap();
    app.control_mut(panel).unwrap().ctl_mut().set_size(240, 160);
    // A button dropped inside the panel becomes its child, at local coordinates.
    let b1 = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Button", Point::new(40, 40))
        })
        .flatten()
        .unwrap();
    assert_eq!(app.control(b1).unwrap().ctl().parent(), Some(panel));
    assert_eq!(
        app.control(b1).unwrap().ctl().bounds().top_left(),
        Point::new(40 - 16 - 1, 40 - 16 - 1)
    );
    let b2 = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Button", Point::new(120, 96))
        })
        .flatten()
        .unwrap();
    let e1 = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Edit", Point::new(300, 200))
        })
        .flatten()
        .unwrap();
    assert_eq!(app.control(e1).unwrap().ctl().parent(), Some(root));
    assert_eq!(app.get_dyn(b2).unwrap().name(), "Button2");

    // A rubber band on the form selects the form's own controls it touches
    // (as in Delphi), not the controls inside them.
    let a = host_point(&app, host, surface, Point::new(10, 10));
    let b = host_point(&app, host, surface, Point::new(270, 190));
    app.mouse_down(host, MouseButton::Left, ShiftState::empty(), a);
    app.mouse_move(host, ShiftState::empty(), b);
    app.mouse_up(host, MouseButton::Left, ShiftState::empty(), b);
    let sel = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .selection()
        .to_vec();
    assert_eq!(sel, vec![panel], "{sel:?}");
    // Ctrl+drag inside a container selects its children.
    let a = host_point(&app, host, surface, Point::new(30, 30));
    let b = host_point(&app, host, surface, Point::new(250, 170));
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    app.mouse_down(host, MouseButton::Left, ctrl, a);
    app.mouse_move(host, ctrl, b);
    app.mouse_up(host, MouseButton::Left, ctrl, b);
    let sel = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .selection()
        .to_vec();
    assert!(
        sel.contains(&b1) && sel.contains(&b2) && !sel.contains(&panel) && !sel.contains(&e1),
        "{sel:?}"
    );

    // Align tops of b1 and b2 to b1 (the primary).
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.select(app, vec![b1, b2]);
        s.align(app, AlignCommand::Tops);
    });
    assert_eq!(
        app.control(b2).unwrap().ctl().top(),
        app.control(b1).unwrap().ctl().top()
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.align(app, AlignCommand::SameWidth));
    app.control_mut(b1).unwrap().ctl_mut().set_width(100);
    app.sync();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.align(app, AlignCommand::SameWidth));
    assert_eq!(app.control(b2).unwrap().ctl().width(), 100);

    // Z-order.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.select_one(app, b1);
        s.bring_to_front(app);
    });
    assert_eq!(
        app.control(panel).unwrap().ctl().children().last(),
        Some(&b1)
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.send_to_back(app));
    assert_eq!(
        app.control(panel).unwrap().ctl().children().first(),
        Some(&b1)
    );
    // The overlay is still the topmost child of the host.
    assert_eq!(
        app.control(host).unwrap().ctl().children().last(),
        Some(&surface.id())
    );

    // Shift-click toggles membership; Escape selects the parent.
    let on_b2 = host_point(
        &app,
        host,
        surface,
        bounds_in_root(&app, root, b2).top_left().offset(5, 5),
    );
    app.mouse_down(
        host,
        MouseButton::Left,
        ShiftState::of(&[ShiftKey::Shift]),
        on_b2,
    );
    app.mouse_up(
        host,
        MouseButton::Left,
        ShiftState::of(&[ShiftKey::Shift]),
        on_b2,
    );
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selection(),
        &[b1, b2]
    );
    app.set_focus(surface.id());
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected(),
        Some(panel)
    );

    // Non-visual components get a design position and show in the tree.
    let timer = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Timer", Point::new(200, 240))
        })
        .flatten()
        .unwrap();
    assert_eq!(
        app.get_dyn(timer).unwrap().base().design_position(),
        Point::new(200, 240)
    );
    let tree = final_forge::designer::inspector::tree(&app, root);
    let names: Vec<String> = tree
        .iter()
        .map(|r| format!("{}{}", "  ".repeat(r.depth), r.name))
        .collect();
    assert_eq!(
        names,
        vec![
            "Form1",
            "  Panel1",
            "    Button1",
            "    Button2",
            "  Edit1",
            "  Timer1"
        ]
    );
    // Clicking on the design box selects it.
    app.click_at(host, host_point(&app, host, surface, Point::new(210, 250)));
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected(),
        Some(timer)
    );
}

#[test]
fn the_inspector_lists_rows_and_edits_a_property_with_undo() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let button = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Button", Point::new(8, 8))
        })
        .flatten()
        .unwrap();
    let action = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Action", Point::new(100, 100))
        })
        .flatten()
        .unwrap();
    let rows = final_forge::designer::inspector::rows(&app, button, false);
    assert_eq!(rows[0].name, "Name");
    assert_eq!(rows[0].value, "Button1");
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert!(
        names.contains(&"Caption")
            && names.contains(&"Font.Size")
            && names.contains(&"Anchors")
            && names.contains(&"BorderSpacing.Around")
    );
    assert!(!names.contains(&"OnClick"));
    let events = final_forge::designer::inspector::rows(&app, button, true);
    assert!(
        events
            .iter()
            .any(|r| r.name == "OnClick" && r.value.is_empty())
    );

    let set = |app: &mut App, prop: &str, text: &str| {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.set_property(app, button, prop, text)
        })
        .unwrap()
    };
    set(&mut app, "Caption", "Press me").unwrap();
    set(&mut app, "Left", "48").unwrap();
    set(&mut app, "Font.Size", "14").unwrap();
    set(&mut app, "Anchors", "[akRight, akBottom]").unwrap();
    set(&mut app, "Color", "clRed").unwrap();
    set(&mut app, "ModalResult", "mrOk").unwrap();
    set(&mut app, "Action", "Action1").unwrap();
    app.methods.register::<()>("Button1Click", |_, _, _| {});
    set(&mut app, "OnClick", "Button1Click").unwrap();
    assert!(set(&mut app, "Left", "abc").is_err());
    assert!(set(&mut app, "Nope", "1").is_err());
    assert!(set(&mut app, "Name", "9bad").is_err());
    assert!(
        set(&mut app, "Name", "Action1").is_err(),
        "names must be unique"
    );
    set(&mut app, "Name", "OkButton").unwrap();
    let b = app.get::<Button>(button).unwrap();
    assert_eq!(b.left(), 48);
    assert_eq!(b.font().size, 14);
    assert!(b.anchors().contains(AnchorKind::Bottom));
    assert_eq!(b.color(), Color::RED);
    assert_eq!(b.modal_result(), ModalResult::Ok);
    assert_eq!(b.action(), Some(action));
    assert_eq!(b.on_click.handler_name().as_deref(), Some("Button1Click"));
    assert!(b.on_click.is_assigned());
    assert_eq!(app.get_dyn(button).unwrap().name(), "OkButton");
    // The action caption flowed into the button through the action link.
    app.pump(1);
    assert_eq!(app.get::<Button>(button).unwrap().caption(), "");
    let rows = final_forge::designer::inspector::rows(&app, button, false);
    assert_eq!(
        rows.iter().find(|r| r.name == "Action").unwrap().value,
        "Action1"
    );
    assert_eq!(
        rows.iter().find(|r| r.name == "Anchors").unwrap().value,
        "[akRight, akBottom]"
    );

    // Undo walks back through the edits.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    let button = app.find::<Button>(root, "Button1").expect("rename undone");
    assert_eq!(app.get::<Button>(button).unwrap().left(), 48);
    let rfm = ccl::rfm::write(&app, root);
    assert!(rfm.contains("    Action = Action1\n"), "{rfm}");
    assert!(rfm.contains("    OnClick = Button1Click\n"), "{rfm}");
}

#[test]
fn ide_scripted_session_builds_saves_and_previews_a_form() {
    final_forge::register_languages();
    let dir = std::env::temp_dir().join(format!("final-forge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("unit1.rfm");
    let script = vec![
        "new Button 40 40".to_string(),
        "set Caption OK".to_string(),
        "set Default True".to_string(),
        "new Edit 40 100".to_string(),
        "set Text hello".to_string(),
        "new Timer 200 200".to_string(),
        "set Interval 250".to_string(),
        "select Button1,Edit1".to_string(),
        "align lefts".to_string(),
        "select Edit1".to_string(),
        "move 80 0".to_string(),
        "undo".to_string(),
        "select form".to_string(),
        "set Caption Designed".to_string(),
        format!("save {}", path.display()),
        "run".to_string(),
        "quit".to_string(),
    ];
    let ws = TextWidgetset::scripted(script).silent();
    let mut app = App::new(Box::new(ws));
    let ide = final_forge::open_ide(&mut app, None);
    // run_loop: the teardown of app.run() (CCLCORE-04) would destroy what is inspected below.
    app.run_loop();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("object Form1: Form\n"), "{text}");
    assert!(text.contains("  Caption = 'Designed'\n"), "{text}");
    assert!(
        text.contains("  object Button1: Button\n    Left = 40\n    Top = 40\n"),
        "{text}"
    );
    assert!(
        text.contains("    Caption = 'OK'\n    Default = True\n"),
        "{text}"
    );
    assert!(
        text.contains("  object Edit1: Edit\n    Left = 40\n    Top = 104\n"),
        "{text}"
    );
    assert!(
        text.contains("  object Timer1: Timer\n    Interval = 250\n"),
        "{text}"
    );
    // The preview is a real top-level form with its own copies of the controls.
    let preview = app
        .top_level_forms()
        .into_iter()
        .find(|f| *f != ide.id())
        .expect("preview form");
    assert_eq!(app.form(preview).unwrap().caption(), "Designed");
    assert!(app.find::<Button>(preview, "Button1").is_some());
    assert!(!app.get_dyn(preview).unwrap().base().is_designing());
    // The IDE rendered as one window with the docked panes.
    let render = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(ide.id())
        .unwrap()
        .to_string();
    assert!(
        render
            .lines()
            .next()
            .unwrap()
            .starts_with("==[ Final Forge - Form1 ]"),
        "{render}"
    );
    // The built-in menus in their order (feature menus such as Debug, Git
    // and Terminal go between them).
    let menu = app.get::<Ide>(ide).unwrap().form.menu().unwrap();
    let tops: Vec<String> = app
        .menu_items(menu)
        .into_iter()
        .filter_map(|i| {
            app.get::<ccl::menus::MenuItem>(i)
                .map(|m| m.plain_caption())
        })
        .collect();
    let at: Vec<Option<usize>> = [
        "File",
        "Edit",
        "View",
        "Search",
        "Run",
        "Project",
        "Component",
        "Tools",
        "Help",
    ]
    .iter()
    .map(|m| tops.iter().position(|t| t == m))
    .collect();
    assert!(
        at.iter().all(Option::is_some) && at.windows(2).all(|w| w[0] < w[1]),
        "built-in menus in order: {tops:?}"
    );
    assert_eq!(tops.first().map(String::as_str), Some("File"));
    assert_eq!(tops.last().map(String::as_str), Some("Help"));
    // The features' menus are there too (between the built-in ones).
    assert!(
        ["Debug", "Test", "Git", "Terminal"]
            .iter()
            .all(|m| tops.iter().any(|t| t == m)),
        "{tops:?}"
    );
    // The render's menu bar shows them all.
    let bar = render.lines().nth(1).unwrap();
    assert!(tops.iter().all(|t| bar.contains(t.as_str())), "{bar}");
    // ("Structu": in the 35-column left dock of this text render the three tabs shrink, eliding the caption.)
    assert!(
        render.contains("Tool Palette")
            && render.contains("Projects")
            && render.contains("Structu")
            && render.contains("Object Inspector")
            && render.contains("Properties"),
        "{render}"
    );
    assert!(
        render.contains("Form1: Form") && render.contains("Button1: Button"),
        "{render}"
    );
    let ide_ref = app.get::<Ide>(ide).unwrap();
    assert!(
        ide_ref
            .inspector_rows()
            .iter()
            .any(|r| r.name == "Caption" && r.value == "Designed")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_palette_counts_its_components_and_the_filter() {
    use ccl::access::accessible_info;
    use final_forge::designer::palette::ComponentPalette;
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let palette = app.get::<Ide>(ide).unwrap().palette.unwrap();
    let total: usize = final_forge::designer::palette::standard_categories()
        .iter()
        .map(|c| c.classes.len())
        .sum();
    let caption = |app: &App| {
        app.get::<ComponentPalette>(palette)
            .unwrap()
            .count_caption()
    };
    assert_eq!(caption(&app), format!("{total} components"));
    let name = accessible_info(&app, palette.id()).unwrap().name;
    assert_eq!(name, format!("Tool Palette, {total} components"));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.filter_palette(app, "button"));
    let (shown, all) = app
        .get::<ComponentPalette>(palette)
        .unwrap()
        .component_counts();
    assert!(shown >= 1 && shown < all && all == total);
    assert_eq!(caption(&app), format!("{shown} of {total} components"));
    assert!(
        accessible_info(&app, palette.id())
            .unwrap()
            .name
            .ends_with(&format!("{shown} of {total} components"))
    );
    app.with_taken_as::<Ide, _>(ide, |app, i| i.filter_palette(app, "zzzqq"));
    assert_eq!(caption(&app), "No components match");
    // A package's page counts too.
    app.get_mut::<ComponentPalette>(palette)
        .unwrap()
        .categories_mut()
        .push(final_forge::designer::palette::PaletteCategory {
            name: "Extras".into(),
            classes: vec!["ExtraOne".into(), "ExtraTwo".into()],
            expanded: true,
        });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.filter_palette(app, ""));
    assert_eq!(caption(&app), format!("{} components", total + 2));
}

#[test]
fn a_palette_item_says_what_the_component_is() {
    final_forge::register_languages();
    use ccl::comctrls::StatusBar;
    use final_forge::designer::palette::ComponentPalette;
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let (palette, status) = {
        let i = app.get::<Ide>(ide).unwrap();
        (i.palette.unwrap(), i.status.unwrap())
    };
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_status(app, "Ready."));
    let row_h = app
        .get::<ComponentPalette>(palette)
        .unwrap()
        .row_height(app.metrics());
    let button_row = 1 + final_forge::designer::palette::standard_categories()[0]
        .classes
        .iter()
        .position(|c| c == "Button")
        .unwrap() as i32;
    let at = app.client_to_form(palette.id(), Point::new(40, button_row * row_h + row_h / 2));
    app.mouse_move(ide.id(), ShiftState::empty(), at);
    app.idle();
    let panel = app
        .get::<StatusBar>(status)
        .unwrap()
        .panel_text(3)
        .to_string();
    assert_eq!(panel, "Button: A push button that runs code when clicked.");
    assert_eq!(
        app.get_dyn(palette.id()).unwrap().get_path("Hint"),
        Some(Value::Str(panel.clone())),
        "the tooltip says the same"
    );
    // The pointer leaves: the last message comes back.
    app.mouse_move(ide.id(), ShiftState::empty(), Point::new(1, 1));
    app.idle();
    assert_eq!(
        app.get::<StatusBar>(status).unwrap().panel_text(3),
        "Ready."
    );
}

#[test]
fn ide_mouse_workflow_palette_to_inspector() {
    final_forge::register_languages();
    use ccl::comctrls::TreeView;
    use final_forge::designer::palette::ComponentPalette;
    use final_forge::designer::propgrid::PropertyGrid;
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    let (palette, structure, surface, inspector, root) = {
        let i = app.get::<Ide>(ide).unwrap();
        (
            i.palette.unwrap(),
            i.structure.unwrap(),
            i.surface.unwrap(),
            i.inspector.unwrap(),
            i.design_root.unwrap(),
        )
    };
    // Pick Label on the palette by clicking its row.
    let row_h = app
        .get::<ComponentPalette>(palette)
        .unwrap()
        .row_height(app.metrics());
    // The row of Label under the "Standard" header.
    let label_row = 1 + final_forge::designer::palette::standard_categories()[0]
        .classes
        .iter()
        .position(|c| c == "Label")
        .unwrap() as i32;
    let at = app.client_to_form(palette.id(), Point::new(40, label_row * row_h + row_h / 2));
    app.click_at(ide.id(), at);
    assert_eq!(
        app.get::<ComponentPalette>(palette).unwrap().selected(),
        Some("Label")
    );
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .pending_class
            .as_deref(),
        Some("Label")
    );
    assert!(app.get::<Ide>(ide).unwrap().last_message.contains("Label"));
    // Click on the design surface: the label appears, is selected and shows in the tree.
    let at = app.client_to_form(surface.id(), Point::new(64, 32));
    app.click_at(ide.id(), at);
    let label = app.find::<Label>(root, "Label1").expect("Label1");
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected(),
        Some(label.id())
    );
    assert_eq!(
        app.get::<ComponentPalette>(palette).unwrap().selected(),
        None,
        "the pick is used up"
    );
    let tree = app.get::<TreeView>(structure).unwrap();
    let texts: Vec<String> = tree
        .items()
        .iter_depth_first()
        .map(|(n, _)| tree.items().get(n).unwrap().text.clone())
        .collect();
    assert!(texts.iter().any(|t| t == "Label1: Label"), "{texts:?}");
    let sel = tree.selected().unwrap();
    assert_eq!(tree.items().get(sel).unwrap().text, "Label1: Label");
    // Edit the caption through the inspector grid.
    let g = app.get::<PropertyGrid>(inspector).unwrap();
    assert_eq!(g.target(), Some(label.id()));
    assert!(
        g.rows()
            .iter()
            .any(|r| r.path == "Caption" && r.value == "Label1")
    );
    app.with_taken_as::<PropertyGrid, _>(inspector, |app, g| g.edit_value(app, "Caption", "Name:"));
    assert_eq!(app.get::<Label>(label).unwrap().caption(), "Name:");
    assert!(
        app.get::<PropertyGrid>(inspector)
            .unwrap()
            .rows()
            .iter()
            .any(|r| r.path == "Caption" && r.value == "Name:" && !r.is_default)
    );
    // A set opens into check rows; toggling one edits the set.
    app.with_taken_as::<PropertyGrid, _>(inspector, |app, g| g.set_expanded(app, "Anchors", true));
    assert!(
        app.get::<PropertyGrid>(inspector)
            .unwrap()
            .row("Anchors#akRight")
            .is_some_and(|r| r.value == "False")
    );
    app.with_taken_as::<PropertyGrid, _>(inspector, |app, g| {
        g.edit_value(app, "Anchors", "[akTop, akLeft, akRight]")
    });
    assert!(
        app.control(label)
            .unwrap()
            .ctl()
            .anchors()
            .contains(AnchorKind::Right)
    );
    assert!(
        app.get::<PropertyGrid>(inspector)
            .unwrap()
            .row("Anchors#akRight")
            .is_some_and(|r| r.value == "True")
    );
    // Enumerations know their values.
    assert!(
        app.get::<PropertyGrid>(inspector)
            .unwrap()
            .row("Align")
            .is_some_and(|r| r.values.contains(&"alClient".to_string()))
    );
    // Selecting the form in the structure tree switches the inspector.
    app.with_taken_as::<TreeView, _>(structure, |app, t| {
        let first = t.items().roots()[0];
        t.select(app, Some(first));
    });
    app.sync();
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected(),
        Some(root)
    );
    assert!(
        app.get::<Ide>(ide)
            .unwrap()
            .inspector_rows()
            .iter()
            .any(|r| r.name == "Name" && r.value == "Form1")
    );
    // The IDE caption shows the modified marker.
    assert!(app.form(ide).unwrap().caption().ends_with('*'));
}

#[test]
fn anchors_are_kept_and_paste_lands_inside_the_selected_container() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = setup();
    let b1 = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Button", Point::new(16, 16))
        })
        .flatten()
        .unwrap();
    let b2 = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Button", Point::new(160, 16))
        })
        .flatten()
        .unwrap();
    // Clicking the right pin of the selected button anchors it to the right.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, b2));
    let r = bounds_in_root(&app, root, b2);
    let pin = Point::new(r.right + 12, i32::midpoint(r.top, r.bottom));
    app.click_at(host, host_point(&app, host, surface, pin));
    assert!(
        app.control(b2)
            .unwrap()
            .ctl()
            .anchors()
            .contains(AnchorKind::Right)
    );
    // Gluing b2's left side to b1's right edge keeps b2 in place.
    let before = app.control(b2).unwrap().ctl().bounds();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.glue_anchor(app, b2, AnchorKind::Left, b1, AnchorSideReference::Bottom)
    })
    .unwrap()
    .unwrap();
    app.sync();
    let b1 = app.find_component(root, "Button1").unwrap();
    let b2 = app.find_component(root, "Button2").unwrap();
    let c = app.control(b2).unwrap().ctl();
    assert_eq!(c.anchor_side(AnchorKind::Left).control, Some(b1));
    assert_eq!(c.bounds().left, before.left);
    // Moving b1 now drags b2 along.
    app.control_mut(b1).unwrap().ctl_mut().set_position(40, 16);
    app.sync();
    assert_eq!(
        app.control(b2).unwrap().ctl().bounds().left,
        before.left + 24
    );
    // Copy and paste duplicates with fresh names.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, b1));
    let text = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| s.copy_selection(app))
        .flatten()
        .unwrap();
    let pasted = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| s.paste(app, &text))
        .unwrap()
        .unwrap();
    assert_eq!(pasted.len(), 1);
    assert_eq!(app.get_dyn(pasted[0]).unwrap().name(), "Button3");
    // A tab sheet goes on a page control; a new page control has a page.
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.add_component(
            app,
            "TabSheet",
            Point::new(300, 200)
        ))
        .flatten()
        .is_none()
    );
    let pc = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "PageControl", Point::new(16, 100))
        })
        .flatten()
        .unwrap();
    assert_eq!(app.get::<PageControl>(pc).unwrap().page_count(&app), 1);
    let sheet2 = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "TabSheet", Point::new(40, 160))
        })
        .flatten()
        .unwrap();
    assert_eq!(app.control(sheet2).unwrap().ctl().parent(), Some(pc));
    assert_eq!(
        app.get::<PageControl>(pc).unwrap().active_page(),
        Some(sheet2)
    );
    // Overlay marks: handles of the selection.
    let marks = app.control(surface).unwrap().overlay_marks(&app);
    assert!(marks.len() >= 8, "{}", marks.len());
}

#[test]
fn a_click_on_a_tab_turns_the_page_with_tabs_on_any_side() {
    final_forge::register_languages();
    use ccl::comctrls::TabControl;
    let (mut app, host, root, surface) = setup();
    let pc = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "PageControl", Point::new(16, 16))
        })
        .flatten()
        .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.add_component(app, "TabSheet", Point::new(40, 60))
    })
    .flatten()
    .unwrap();
    let pc_name = app.get_dyn(pc).unwrap().name().to_string();
    for side in ["tpBottom", "tpLeft"] {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.set_property(app, pc, "TabPosition", side)
        })
        .unwrap()
        .unwrap();
        app.sync();
        let pc = app.find_component(root, &pc_name).unwrap();
        let tabs = app
            .get::<PageControl>(pc)
            .unwrap()
            .tab_rects(&app, app.metrics());
        assert_eq!(tabs.len(), 2);
        let (first, tr) = tabs[0];
        assert_ne!(
            app.get::<PageControl>(pc).unwrap().active_page(),
            Some(first)
        );
        let at = bounds_in_root(&app, root, pc);
        let p = Point::new(
            at.left + (tr.left + tr.right) / 2,
            at.top + (tr.top + tr.bottom) / 2,
        );
        app.click_at(host, host_point(&app, host, surface, p));
        assert_eq!(
            app.get::<PageControl>(pc).unwrap().active_page(),
            Some(first),
            "{side}"
        );
        // Back to the second page for the next side.
        let second = tabs[1].0;
        app.with_taken_as::<PageControl, _>(pc, |app, p| p.select_page(app, Some(second)));
    }
    // A tab control: the click selects the tab (TabIndex), tabs at the bottom.
    let pc = app.find_component(root, &pc_name).unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.delete_component(app, pc));
    let tc = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "TabControl", Point::new(16, 180))
        })
        .flatten()
        .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property_value(
            app,
            tc,
            "Tabs",
            Value::List(vec!["One".into(), "Two".into()]),
        )
    })
    .unwrap()
    .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, tc, "TabPosition", "tpBottom")
    })
    .unwrap()
    .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, tc, "TabIndex", "0")
    })
    .unwrap()
    .unwrap();
    // (Inside the form: a new one would reach past its bottom.)
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, tc, "Height", "100")
    })
    .unwrap()
    .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_property(app, tc, "Top", "16"))
        .unwrap()
        .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_property(app, tc, "Left", "8"))
        .unwrap()
        .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, tc, "Width", "200")
    })
    .unwrap()
    .unwrap();
    app.sync();
    let tc = app.find_component(root, "TabControl1").unwrap();
    let font = app.effective_font(tc);
    let rects = app
        .get::<TabControl>(tc)
        .unwrap()
        .tab_rects(app.metrics(), &font);
    let at = bounds_in_root(&app, root, tc);
    let tr = rects[1];
    assert!(tr.top > at.height() / 2, "tabs at the bottom: {tr:?}");
    let p = Point::new(
        at.left + (tr.left + tr.right) / 2,
        at.top + (tr.top + tr.bottom) / 2,
    );
    app.click_at(host, host_point(&app, host, surface, p));
    let tc = app.find_component(root, "TabControl1").unwrap();
    assert_eq!(app.get::<TabControl>(tc).unwrap().tab_index(), 1);
}

#[test]
fn circular_anchor_glue_is_refused() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let a = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Button", Point::new(16, 16))
        })
        .flatten()
        .unwrap();
    let b = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Button", Point::new(160, 16))
        })
        .flatten()
        .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.glue_anchor(app, b, AnchorKind::Left, a, AnchorSideReference::Bottom)
    })
    .unwrap()
    .unwrap();
    let a = app.find_component(root, "Button1").unwrap();
    let b = app.find_component(root, "Button2").unwrap();
    let r = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.glue_anchor(app, a, AnchorKind::Right, b, AnchorSideReference::Top)
        })
        .unwrap();
    assert!(r.is_err());
}

#[test]
fn verbs_align_modes_nudging_tab_order_and_multi_edit() {
    final_forge::register_languages();
    use final_forge::designer::propgrid::PropertyGrid;
    use final_forge::designer::{Verb, component_verbs};
    let (mut app, _host, root, surface) = setup();
    let add = |app: &mut App, class: &str, x: i32, y: i32| {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, class, Point::new(x, y))
        })
        .flatten()
        .unwrap()
    };
    let a = add(&mut app, "Button", 16, 16);
    let b = add(&mut app, "Button", 200, 24);
    add(&mut app, "Button", 104, 200);
    // A bare arrow selects the neighbor in that direction.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, a));
    app.set_focus(surface.id());
    app.key_down(VirtualKey::RIGHT, ShiftState::empty());
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selected(),
        Some(b)
    );
    // Ctrl+arrow moves one pixel, Shift+arrow resizes.
    app.key_down(VirtualKey::DOWN, ShiftState::of(&[ShiftKey::Ctrl]));
    assert_eq!(app.control(b).unwrap().ctl().top(), 25);
    app.key_down(VirtualKey::RIGHT, ShiftState::of(&[ShiftKey::Shift]));
    assert_eq!(app.control(b).unwrap().ctl().width(), 76);
    // Space equally: the middle control moves so the gaps match.
    let (a, b, c) = (
        app.find_component(root, "Button1").unwrap(),
        app.find_component(root, "Button2").unwrap(),
        app.find_component(root, "Button3").unwrap(),
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.select(app, vec![a, b, c]);
        s.align(app, AlignCommand::SpaceEquallyHorizontally);
    });
    // Sorted left to right: a, c, b; both gaps are the same.
    let bounds: Vec<Rect> = [a, c, b]
        .iter()
        .map(|id| app.control(*id).unwrap().ctl().bounds())
        .collect();
    let gap1 = bounds[1].left - bounds[0].right;
    let gap2 = bounds[2].left - bounds[1].right;
    assert!((gap1 - gap2).abs() <= 1, "{bounds:?}");
    assert_eq!(
        (bounds[0].left, bounds[2].left),
        (16, 200),
        "the outer controls stay"
    );
    // Center in window, one control.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.select_one(app, a);
        s.align(app, AlignCommand::CenterHorizontallyInWindow);
    });
    let ab = app.control(a).unwrap().ctl().bounds();
    assert_eq!(ab.left, (400 - ab.width()) / 2);
    // Page control verbs.
    let pc = add(&mut app, "PageControl", 16, 100);
    let verbs = component_verbs(&app, pc);
    assert!(
        verbs.iter().any(|(_, v)| *v == Verb::AddPage)
            && verbs.iter().any(|(_, v)| *v == Verb::DeletePage)
    );
    // The form itself is not on a page control (the IDE's own tab strip is above it).
    assert!(
        !component_verbs(&app, root)
            .iter()
            .any(|(_, v)| *v == Verb::AddPage)
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.execute_verb(app, pc, &Verb::AddPage)
    })
    .unwrap()
    .unwrap();
    let pc = app.find_component(root, "PageControl1").unwrap();
    assert_eq!(app.get::<PageControl>(pc).unwrap().page_count(&app), 2);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.execute_verb(app, pc, &Verb::DeletePage)
    })
    .unwrap()
    .unwrap();
    let pc = app.find_component(root, "PageControl1").unwrap();
    assert_eq!(app.get::<PageControl>(pc).unwrap().page_count(&app), 1);
    // Tab order: sort by position puts the controls top-to-bottom.
    let mut order = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .tab_order(&app, root);
    DesignSurface::sort_by_position(&app, &mut order);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_tab_order(app, &order));
    let first = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .tab_order(&app, root)[0];
    assert_eq!(app.get_dyn(first).unwrap().name(), "Button1");
    // Multi-selection: shared rows, blank where values differ, edits to all.
    let (a, b) = (
        app.find_component(root, "Button1").unwrap(),
        app.find_component(root, "Button2").unwrap(),
    );
    let mut g = PropertyGrid::default();
    g.set_targets(&app, Some(root), vec![a, b]);
    assert!(g.row("Name").is_none());
    assert_eq!(g.row("Left").unwrap().value, "");
    assert_eq!(g.row("Height").unwrap().value, "25");
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property_all(app, &[a, b], "Caption", "Same")
    })
    .unwrap()
    .unwrap();
    let (a, b) = (
        app.find_component(root, "Button1").unwrap(),
        app.find_component(root, "Button2").unwrap(),
    );
    assert_eq!(app.get::<Button>(a).unwrap().caption(), "Same");
    assert_eq!(app.get::<Button>(b).unwrap().caption(), "Same");
    // Reset to default reads the class default.
    g.set_targets(&app, Some(root), vec![a]);
    assert_eq!(g.default_text(&app, "Width").as_deref(), Some("75"));
}

#[test]
fn collection_items_are_addressed_by_index() {
    final_forge::register_languages();
    use final_forge::designer::propgrid::PropertyGrid;
    let (mut app, _host, root, surface) = setup();
    let sb = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "StatusBar", Point::new(0, 0))
        })
        .flatten()
        .unwrap();
    app.get_mut::<StatusBar>(sb).unwrap().add_panel(80);
    app.get_mut::<StatusBar>(sb).unwrap().add_panel(120);
    // Paths reach into the items, for the inspector and for undo.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, sb, "Panels[1].Text", "Ready")
    })
    .unwrap()
    .unwrap();
    let sb = app.find_component(root, "StatusBar1").unwrap();
    assert_eq!(app.get::<StatusBar>(sb).unwrap().panel_text(1), "Ready");
    assert_eq!(
        app.get_dyn(sb).unwrap().get_path("Panels[1].Width"),
        Some(Value::Int(120))
    );
    // The grid shows one item with prefixed paths.
    let mut g = PropertyGrid::default();
    g.set_item(&app, Some(root), sb, "Panels[1]");
    assert!(
        g.rows()
            .iter()
            .any(|r| r.path == "Panels[1].Text" && r.value == "Ready")
    );
    assert!(
        g.row("Panels[1].Alignment")
            .is_some_and(|r| r.values.contains(&"taCenter".to_string()))
    );
}

#[test]
fn menu_designer_operations_build_a_streamed_menu() {
    final_forge::register_languages();
    use final_forge::designer::{Verb, component_verbs};
    let (mut app, _host, root, surface) = setup();
    let menu = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "MainMenu", Point::new(300, 240))
        })
        .flatten()
        .unwrap();
    assert!(
        component_verbs(&app, menu)
            .iter()
            .any(|(_, v)| *v == Verb::MenuDesigner)
    );
    let file = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_menu_item(app, menu, None, false)
        })
        .unwrap();
    let edit = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_menu_item(app, menu, Some(file), false)
        })
        .unwrap();
    let open = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_menu_item(app, file, None, false)
        })
        .unwrap();
    let _sep = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_menu_item(app, file, Some(open), true)
        })
        .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, file, "Caption", "&File").unwrap();
        s.set_property(app, edit, "Caption", "&Edit").unwrap();
        s.set_property(app, open, "Caption", "&Open...").unwrap();
        s.set_property(app, open, "ShortCut", "Ctrl+O").unwrap();
        // Edit before File.
        s.move_menu_item(app, edit, -1);
    });
    let captions: Vec<String> = app
        .menu_items(menu)
        .iter()
        .map(|i| app.get::<MenuItem>(*i).unwrap().caption().to_string())
        .collect();
    assert_eq!(captions, vec!["&Edit", "&File"]);
    let text = ccl::rfm::write(&app, root);
    assert!(text.contains("  object MainMenu1: MainMenu\n"), "{text}");
    assert!(
        text.contains("    object MenuItem1: MenuItem\n      Caption = '&File'\n"),
        "{text}"
    );
    assert!(text.contains("      object MenuItem3: MenuItem\n        Caption = '&Open...'\n        ShortCut = 'Ctrl+O'\n"), "{text}");
    assert!(text.contains("        Caption = '-'\n"), "{text}");
    // Deleting an item takes its sub-items with it; undo brings them back.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.delete_component(app, file));
    assert!(app.find_component(root, "MenuItem3").is_none());
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert!(app.find_component(root, "MenuItem3").is_some());
}

#[test]
fn an_image_index_finds_the_image_list_it_picks_from() {
    final_forge::register_languages();
    use final_forge::designer::{image_list_for, propgrid::build_rows};
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let src = "object F: Form\n  object ImageList1: ImageList\n  end\n  object MainMenu1: MainMenu\n    Images = ImageList1\n    object FileMenu: MenuItem\n      object OpenItem: MenuItem\n        ImageIndex = 0\n      end\n    end\n  end\n  object ToolBar1: ToolBar\n    Images = ImageList1\n    object ToolButton1: ToolButton\n    end\n  end\n  object ActionList1: ActionList\n    Images = ImageList1\n    object Action1: Action\n    end\n  end\n  object Button1: Button\n  end\nend\n";
    ccl::rfm::load_into(&mut app, f, src).unwrap();
    let il = app.find_component(f.id(), "ImageList1").unwrap();
    app.get_mut::<ImageList>(il)
        .unwrap()
        .add_command_glyph("open");
    for name in ["OpenItem", "ToolButton1", "Action1"] {
        let c = app.find_component(f.id(), name).unwrap();
        assert_eq!(image_list_for(&app, c), Some(il), "{name}");
    }
    assert_eq!(
        image_list_for(&app, app.find_component(f.id(), "Button1").unwrap()),
        None
    );
    // The inspector shows the picture of the menu item's ImageIndex.
    let open = app.find_component(f.id(), "OpenItem").unwrap();
    let rows = build_rows(&app, open, false, &Default::default());
    let row = rows.iter().find(|r| r.path == "ImageIndex").unwrap();
    assert!(final_forge::designer::propgrid::is_image_index(row) && row.picture.is_some());
}

#[test]
fn menu_items_move_between_levels_and_deletes_take_every_level() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let menu = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "MainMenu", Point::new(300, 240))
        })
        .flatten()
        .unwrap();
    let s = |app: &mut App, f: &dyn Fn(&mut App, &mut DesignSurface) -> ComponentId| {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| f(app, s))
            .unwrap()
    };
    let file = s(&mut app, &|app, s| s.insert_menu_item(app, menu, 0, false));
    let edit = s(&mut app, &|app, s| s.insert_menu_item(app, menu, 1, false));
    let open = s(&mut app, &|app, s| s.insert_menu_item(app, file, 0, false));
    let recent = s(&mut app, &|app, s| s.insert_menu_item(app, open, 0, false));
    // Inserted at a place.
    let first = s(&mut app, &|app, s| s.insert_menu_item(app, menu, 0, false));
    assert_eq!(app.menu_items(menu), vec![first, file, edit]);
    let name = |app: &App, id: ComponentId| app.get_dyn(id).unwrap().name().to_string();
    let (file_name, open_name, recent_name) =
        (name(&app, file), name(&app, open), name(&app, recent));
    // Edit (with nothing under it) into File, after Open.
    s(&mut app, &|app, s| {
        s.place_menu_item(app, edit, file, 1);
        edit
    });
    assert_eq!(app.menu_items(menu), vec![first, file]);
    assert_eq!(app.menu_items(file), vec![open, edit]);
    // Undone: back at the top level (the form is read back: new ids).
    s(&mut app, &|app, s| {
        s.undo(app);
        edit
    });
    let find = |app: &App, n: &str| app.find_component(root, n).unwrap();
    let (menu, file) = (find(&app, "MainMenu1"), find(&app, &file_name));
    assert_eq!(app.menu_items(menu).len(), 3);
    assert_eq!(app.menu_items(file), vec![find(&app, &open_name)]);
    // Deleting File takes Open and Recent (two levels down) too.
    s(&mut app, &|app, s| {
        s.delete_component(app, file);
        file
    });
    assert!(
        app.find_component(root, &open_name).is_none()
            && app.find_component(root, &recent_name).is_none()
    );
    assert_eq!(app.menu_items(menu).len(), 2);
}

#[test]
fn the_designed_forms_menu_bar_opens_its_menus_and_adds_new_ones() {
    final_forge::register_languages();
    use final_forge::designer::{DesignHost, menu_tree::MenuTree};
    let mut app = App::headless();
    let outer = app.create_form::<Form>();
    app.control_mut(outer).unwrap().ctl_mut().set_size(800, 600);
    let host = app
        .create_control::<DesignHost>(Some(outer.id()), outer.id())
        .id();
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 780, 580);
    let root = app.create::<Form>(None);
    app.get_mut::<Form>(root)
        .unwrap()
        .form
        .ctl
        .set_bounds(20, 60, 400, 300);
    app.embed_form(root.id(), host);
    let src = "object Form1: Form\n  Menu = MainMenu1\n  object MainMenu1: MainMenu\n    object FileMenu: MenuItem\n      Caption = '&File'\n      object OpenItem: MenuItem\n        Caption = '&Open'\n      end\n    end\n    object EditMenu: MenuItem\n      Caption = '&Edit'\n    end\n  end\nend\n";
    ccl::rfm::load_into(&mut app, root.id(), src).unwrap();
    let surface = app.create::<DesignSurface>(Some(host));
    app.set_parent(surface.id(), Some(host));
    DesignSurface::attach(&mut app, surface, root.id());
    app.get_mut::<DesignHost>(host).unwrap().surface = Some(surface.id());
    app.show_form(outer);
    app.sync();
    let find = |app: &App, n: &str| app.find_component(root.id(), n).unwrap();
    let (file, open) = (find(&app, "FileMenu"), find(&app, "OpenItem"));
    let font = app.effective_font(host);
    let slots = app
        .get::<DesignHost>(host)
        .unwrap()
        .bar_slots(&app, app.metrics(), &font);
    assert_eq!(
        slots.iter().map(|s| s.item).collect::<Vec<_>>(),
        vec![Some(file), Some(find(&app, "EditMenu")), None]
    );
    let click = |app: &mut App, p: Point| {
        app.with_taken_as::<DesignHost, _>(host, |app, h| {
            h.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: p.x,
                    y: p.y,
                },
            )
        });
        app.sync();
    };
    // File opens below its caption, showing Open; File is selected.
    click(
        &mut app,
        Point::new(slots[0].rect.left + 5, slots[0].rect.top + 5),
    );
    let (item, tree) = app
        .get::<DesignHost>(host)
        .unwrap()
        .open_menu_tree()
        .unwrap();
    assert_eq!(item, file);
    assert_eq!(
        app.get::<MenuTree>(tree).unwrap().rows()[0].item,
        Some(open)
    );
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selection(),
        [open]
    );
    // A second click closes it.
    click(
        &mut app,
        Point::new(slots[0].rect.left + 5, slots[0].rect.top + 5),
    );
    assert!(
        app.get::<DesignHost>(host)
            .unwrap()
            .open_menu_tree()
            .is_none()
    );
    // "Type here" makes a menu and names it on the bar.
    click(
        &mut app,
        Point::new(slots[2].rect.left + 5, slots[2].rect.top + 5),
    );
    let (editor, new) = app.get::<DesignHost>(host).unwrap().bar_editor().unwrap();
    let menu = find(&app, "MainMenu1");
    assert_eq!(app.menu_items(menu).len(), 3);
    app.get_mut::<Edit>(editor).unwrap().set_text("&Help");
    app.with_taken_as::<Edit, _>(editor, |app, e| {
        let mut k = KeyArgs {
            key: Some(VirtualKey::RETURN),
            shift: ShiftState::default(),
        };
        ccl::fire!(e.ctl.on_key_down, app, e, &mut k);
    });
    app.pump(2);
    assert_eq!(app.get::<MenuItem>(new).unwrap().caption(), "&Help");
    assert!(app.get::<DesignHost>(host).unwrap().bar_editor().is_none());
}

#[test]
fn a_forms_left_and_top_are_kept_while_it_is_drawn_top_left() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let o = final_forge::designer::design_origin(app.metrics());
    let sid = surface.id();
    // A new Left in the inspector: the form stays put, the value is saved.
    app.with_taken_as::<DesignSurface, _>(sid, |app, s| {
        s.set_property(app, root, "Left", "300").unwrap()
    });
    assert_eq!(app.control(root).unwrap().ctl().bounds().left, o.x);
    assert_eq!(
        final_forge::designer::form_position(root),
        Some(Point::new(300, 30))
    );
    let rows = final_forge::designer::propgrid::build_rows(&app, root, false, &Default::default());
    assert_eq!(rows.iter().find(|r| r.path == "Left").unwrap().value, "300");
    // Undo brings the old one back.
    app.with_taken_as::<DesignSurface, _>(sid, |app, s| s.undo(app));
    let root = app.get::<DesignSurface>(sid).unwrap().designer.root;
    assert_eq!(
        final_forge::designer::form_position(root),
        Some(Point::new(20, 30))
    );
    assert_eq!(app.control(root).unwrap().ctl().bounds().left, o.x);
}

#[test]
fn a_tool_button_dragged_along_its_bar_changes_places_in_one_undo_step() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = setup();
    let src = "object Form1: Form\n  Width = 400\n  Height = 300\n  object ToolBar1: ToolBar\n    object A: ToolButton\n      Caption = 'A'\n    end\n    object B: ToolButton\n      Caption = 'B'\n    end\n    object C: ToolButton\n      Caption = 'C'\n    end\n  end\nend\n";
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, src).unwrap());
    app.sync();
    let find = |app: &App, n: &str| app.find_component(root, n).unwrap();
    let order = |app: &App| -> Vec<String> {
        let bar = app.find_component(root, "ToolBar1").unwrap();
        app.control(bar)
            .unwrap()
            .ctl()
            .children()
            .iter()
            .map(|k| app.get_dyn(*k).unwrap().name().to_string())
            .collect()
    };
    assert_eq!(order(&app), ["A", "B", "C"]);
    let bar = find(&app, "ToolBar1");
    let at = |app: &App, n: &str| {
        let r = final_forge::designer::bounds_in_root(app, root, find(app, n));
        Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2)
    };
    let (from, to) = (at(&app, "A"), at(&app, "C"));
    let _ = bar;
    app.mouse_down(
        host,
        MouseButton::Left,
        ShiftState::empty(),
        host_point(&app, host, surface, from),
    );
    app.mouse_move(
        host,
        ShiftState::empty(),
        host_point(&app, host, surface, Point::new(to.x + 4, to.y)),
    );
    // The others made room while dragging.
    assert_eq!(order(&app), ["B", "C", "A"]);
    app.mouse_up(
        host,
        MouseButton::Left,
        ShiftState::empty(),
        host_point(&app, host, surface, Point::new(to.x + 4, to.y)),
    );
    assert_eq!(order(&app), ["B", "C", "A"]);
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.find("object B").unwrap() < text.find("object A").unwrap(),
        "{text}"
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert_eq!(order(&app), ["A", "B", "C"]);
}

/// An ActionList with an ImageList as its Images, on a designed form.
fn action_list_setup() -> (
    App,
    ComponentId,
    Handle<DesignSurface>,
    ComponentId,
    ComponentId,
) {
    let (mut app, _host, root, surface) = setup();
    let il = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "ImageList", Point::new(260, 200))
        })
        .flatten()
        .unwrap();
    let list = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "ActionList", Point::new(300, 240))
        })
        .flatten()
        .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, list, "Images", "ImageList1")
    })
    .unwrap()
    .unwrap();
    (app, root, surface, list, il)
}

#[test]
fn action_editor_new_action_goes_in_the_list_and_category() {
    final_forge::register_languages();
    use final_forge::designer::action_editor::{actions_of, categories_of, new_action};
    use final_forge::designer::{Verb, component_verbs};
    let (mut app, root, surface, list, _il) = action_list_setup();
    assert!(
        component_verbs(&app, list)
            .iter()
            .any(|(c, v)| *v == Verb::ActionListEditor && c == "Action List Editor...")
    );
    let a = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| new_action(app, s, list, ""))
        .flatten()
        .unwrap();
    let b = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| new_action(app, s, list, "Tools"))
        .flatten()
        .unwrap();
    assert_eq!(actions_of(&app, root, list), vec![a, b]);
    assert_eq!(
        app.get::<ccl::actnlist::Action>(a).unwrap().action_list(),
        Some(list)
    );
    assert_eq!(
        app.get::<ccl::actnlist::Action>(b).unwrap().category(),
        "Tools"
    );
    assert_eq!(
        app.get::<ccl::actnlist::Action>(a).unwrap().caption(),
        "Action1"
    );
    assert_eq!(categories_of(&app, root, list), vec!["Tools".to_string()]);
    // (The designer's text also carries each non-visual component's place on the form, `DesignInfo`: not what this is about.)
    let text: String = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .snapshot(&app)
        .lines()
        .filter(|l| !l.trim_start().starts_with("DesignInfo"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert!(text.contains("  object ActionList1: ActionList\n    Images = ImageList1\n    object Action1: Action\n      Caption = 'Action1'\n    end\n    object Action2: Action\n"), "{text}");
    // One undo step each.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert!(
        app.find_component(root, "Action2").is_none()
            && app.find_component(root, "Action1").is_some()
    );
}

#[test]
fn action_editor_standard_action_gets_caption_shortcut_category_and_picture() {
    final_forge::register_languages();
    use final_forge::designer::action_editor::{new_standard_action, standard_actions};
    let (mut app, root, surface, list, il) = action_list_setup();
    let classes = standard_actions();
    let open = &classes
        .iter()
        .find(|s| s.name == "FileOpen")
        .unwrap()
        .clone();
    let exit = &classes
        .iter()
        .find(|s| s.name == "FileExit")
        .unwrap()
        .clone();
    assert!(
        classes
            .iter()
            .any(|s| s.name == "EditCopy" && s.category == "Edit")
    );
    let a = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            new_standard_action(app, s, list, open)
        })
        .flatten()
        .unwrap();
    let x = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            new_standard_action(app, s, list, exit)
        })
        .flatten()
        .unwrap();
    let a2 = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            new_standard_action(app, s, list, open)
        })
        .flatten()
        .unwrap();
    let act = |id| app.get::<ccl::actnlist::Action>(id).unwrap();
    assert_eq!(app.get_dyn(a).unwrap().name(), "FileOpen1");
    assert_eq!(app.get_dyn(a2).unwrap().name(), "FileOpen2");
    assert_eq!(
        (
            act(a).caption(),
            act(a).category(),
            act(a).shortcut().to_string().as_str()
        ),
        ("&Open...", "File", "Ctrl+O")
    );
    assert!(!act(a).hint().is_empty());
    // Real standard action classes, streamed as such.
    assert_eq!(app.get_dyn(a).unwrap().class_name(), "FileOpen");
    assert!(act(a).standard_class().is_some());
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("object FileOpen1: FileOpen") && text.contains("object FileExit1: FileExit"),
        "{text}"
    );
    // Its glyph went into the list's images once; Exit has none.
    assert_eq!(act(a).image_index(), 0);
    assert_eq!(act(a2).image_index(), 0);
    assert_eq!(act(x).image_index(), -1);
    assert_eq!(app.get::<ImageList>(il).unwrap().count(), 1);
    // Undo takes the action and its picture away in one step.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.undo(app);
        s.undo(app);
        s.undo(app);
    });
    assert!(app.find_component(root, "FileOpen1").is_none());
    let il = app.find_component(root, "ImageList1").unwrap();
    assert_eq!(app.get::<ImageList>(il).unwrap().count(), 0);
}

#[test]
fn action_editor_delete_and_move_are_undoable() {
    final_forge::register_languages();
    use final_forge::designer::action_editor::{
        actions_of, delete_action, move_action, new_action,
    };
    let (mut app, root, surface, list, _il) = action_list_setup();
    for cat in ["", "Edit", ""] {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| new_action(app, s, list, cat));
    }
    let names = |app: &App| {
        let list = app.find_component(root, "ActionList1").unwrap();
        actions_of(app, root, list)
            .iter()
            .map(|a| app.get_dyn(*a).unwrap().name().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&app), ["Action1", "Action2", "Action3"]);
    // Action3 up within "no category": past Action2 (Edit), before Action1.
    // Only its place changes: the same component, no reload.
    let (a1, a3) = (
        app.find_component(root, "Action1").unwrap(),
        app.find_component(root, "Action3").unwrap(),
    );
    let moved = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| move_action(app, s, a3, -1))
        .flatten()
        .unwrap();
    assert_eq!(moved, a3);
    assert_eq!(app.find_component(root, "Action1"), Some(a1));
    assert_eq!(names(&app), ["Action3", "Action1", "Action2"]);
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.find("object Action3").unwrap() < text.find("object Action1").unwrap(),
        "{text}"
    );
    // Already first of its category: nothing, and no undo step.
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| move_action(app, s, moved, -1))
            .flatten()
            .is_none()
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert_eq!(names(&app), ["Action1", "Action2", "Action3"]);
    // Action1 down: after Action3.
    let a1 = app.find_component(root, "Action1").unwrap();
    assert_eq!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| move_action(app, s, a1, 1))
            .flatten(),
        Some(a1)
    );
    assert_eq!(names(&app), ["Action2", "Action3", "Action1"]);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert_eq!(names(&app), ["Action1", "Action2", "Action3"]);
    let a2 = app.find_component(root, "Action2").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| delete_action(app, s, a2));
    assert_eq!(names(&app), ["Action1", "Action3"]);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert_eq!(names(&app), ["Action1", "Action2", "Action3"]);
    let a2 = app.find_component(root, "Action2").unwrap();
    assert_eq!(
        app.get::<ccl::actnlist::Action>(a2).unwrap().category(),
        "Edit"
    );
}

/// The bounds of the named controls of the designed form.
fn bounds_of(app: &App, root: ComponentId, names: &[&str]) -> Vec<Rect> {
    names
        .iter()
        .map(|n| {
            app.control(app.find_component(root, n).unwrap())
                .unwrap()
                .ctl()
                .bounds()
        })
        .collect()
}

#[test]
fn size_shrinks_grows_or_sets_the_selections_sizes_in_one_undo_step() {
    final_forge::register_languages();
    use final_forge::designer::size_dialogs::SizeMode;
    let (mut app, _host, root, surface) = setup();
    let src = "object Form1: Form\n  Width = 400\n  Height = 300\n  object A: Button\n    Left = 8\n    Top = 8\n    Width = 50\n    Height = 20\n  end\n  object B: Button\n    Left = 8\n    Top = 40\n    Width = 90\n    Height = 30\n  end\n  object C: Button\n    Left = 8\n    Top = 80\n    Width = 70\n    Height = 25\n  end\nend\n";
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, src).unwrap());
    let before = bounds_of(&app, root, &["A", "B", "C"]);
    let size = |app: &mut App, w: SizeMode, h: SizeMode| {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            let ids = ["A", "B", "C"]
                .iter()
                .map(|n| app.find_component(root, n).unwrap())
                .collect();
            s.select(app, ids);
            s.size_selection(app, w, h)
        })
        .unwrap()
    };
    let wh = |app: &App| {
        bounds_of(app, root, &["A", "B", "C"])
            .iter()
            .map(|r| (r.width(), r.height()))
            .collect::<Vec<_>>()
    };
    assert!(size(&mut app, SizeMode::Shrink, SizeMode::NoChange));
    assert_eq!(wh(&app), [(50, 20), (50, 30), (50, 25)]);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert_eq!(bounds_of(&app, root, &["A", "B", "C"]), before);
    assert!(size(&mut app, SizeMode::NoChange, SizeMode::Grow));
    assert_eq!(wh(&app), [(50, 30), (90, 30), (70, 30)]);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert!(size(
        &mut app,
        SizeMode::Exactly(100),
        SizeMode::Exactly(28)
    ));
    assert_eq!(wh(&app), [(100, 28); 3]);
    // Positions stay; one undo brings every size back.
    assert_eq!(
        bounds_of(&app, root, &["A", "B", "C"])
            .iter()
            .map(|r| (r.left, r.top))
            .collect::<Vec<_>>(),
        [(8, 8), (8, 40), (8, 80)]
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert_eq!(bounds_of(&app, root, &["A", "B", "C"]), before);
    // Nothing to change: no undo step.
    assert!(!size(&mut app, SizeMode::NoChange, SizeMode::NoChange));
}

#[test]
fn scale_scales_the_selection_or_with_only_the_form_selected_all_its_controls() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let src = "object Form1: Form\n  Width = 400\n  Height = 300\n  Font.Size = 10\n  object P: Panel\n    Left = 10\n    Top = 20\n    Width = 200\n    Height = 100\n    object Inner: Button\n      Left = 10\n      Top = 10\n      Width = 80\n      Height = 24\n    end\n  end\n  object Other: Button\n    Left = 220\n    Top = 20\n    Width = 60\n    Height = 30\n  end\nend\n";
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, src).unwrap());
    let names = ["P", "Inner", "Other"];
    let before = bounds_of(&app, root, &names);
    let root_now = |app: &App| app.get::<DesignSurface>(surface).unwrap().designer.root;
    // Only the form selected: every control, 200%, fonts too.
    let scaled = app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        let r = s.designer.root;
        s.select(app, vec![r]);
        s.scale_selection(app, 200, true)
    });
    assert_eq!(scaled, Some(true));
    let root = root_now(&app);
    assert_eq!(
        bounds_of(&app, root, &names),
        [
            Rect::bounds(20, 40, 400, 200),
            Rect::bounds(20, 20, 160, 48),
            Rect::bounds(440, 40, 120, 60)
        ]
    );
    assert_eq!(
        app.effective_font(app.find_component(root, "Inner").unwrap())
            .size,
        20
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    let root = root_now(&app);
    assert_eq!(bounds_of(&app, root, &names), before);
    // One control at 50%, without fonts: the others stay.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        let p = app.find_component(root, "P").unwrap();
        s.select(app, vec![p]);
        assert!(s.scale_selection(app, 50, false));
    });
    assert_eq!(
        bounds_of(&app, root, &names),
        [
            Rect::bounds(5, 10, 100, 50),
            Rect::bounds(5, 5, 40, 12),
            before[2]
        ]
    );
    assert_eq!(
        app.effective_font(app.find_component(root, "Inner").unwrap())
            .size,
        10
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    let root = root_now(&app);
    assert_eq!(bounds_of(&app, root, &names), before);
}

#[test]
fn the_toolbar_editors_changes_are_each_one_undo_step() {
    final_forge::register_languages();
    use ccl::comctrls::{ToolBar, ToolButton, ToolButtonStyle};
    let (mut app, _host, root, surface) = setup();
    let src = "object Form1: Form\n  Width = 400\n  Height = 300\n  object ToolBar1: ToolBar\n    object A: ToolButton\n      Caption = 'A'\n    end\n    object B: ToolButton\n      Caption = 'B'\n    end\n  end\nend\n";
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, src).unwrap());
    let bar = |app: &App| app.find_component(root, "ToolBar1").unwrap();
    let order = |app: &App| -> Vec<String> {
        app.control(bar(app))
            .unwrap()
            .ctl()
            .children()
            .iter()
            .map(|k| app.get_dyn(*k).unwrap().name().to_string())
            .collect()
    };
    let find = |app: &App, n: &str| app.find_component(root, n).unwrap();
    let undo = |app: &mut App| {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    };
    // New check button between A and B.
    let id = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            let b = bar(app);
            s.insert_tool_button(app, b, 1, ToolButtonStyle::Check)
        })
        .unwrap();
    assert_eq!(
        app.get::<ToolButton>(id).unwrap().style(),
        ToolButtonStyle::Check
    );
    let name = app.get_dyn(id).unwrap().name().to_string();
    assert_eq!(order(&app), ["A", name.as_str(), "B"]);
    // Laid out in that order on the bar.
    assert!(
        app.control(find(&app, "A")).unwrap().ctl().left() < app.control(id).unwrap().ctl().left()
    );
    assert!(
        app.control(id).unwrap().ctl().left() < app.control(find(&app, "B")).unwrap().ctl().left()
    );
    undo(&mut app);
    assert_eq!(order(&app), ["A", "B"]);
    // A separator at the end; B moved first.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        let b = bar(app);
        s.insert_tool_button(app, b, usize::MAX, ToolButtonStyle::Separator)
    });
    assert_eq!(order(&app).len(), 3);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        let b = find(app, "B");
        s.move_tool_button(app, b, 0)
    });
    assert_eq!(&order(&app)[..2], ["B", "A"]);
    undo(&mut app);
    assert_eq!(&order(&app)[..2], ["A", "B"]);
    undo(&mut app);
    assert_eq!(order(&app), ["A", "B"]);
    // Delete.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        let a = find(app, "A");
        s.delete_component(app, a)
    });
    assert_eq!(order(&app), ["B"]);
    undo(&mut app);
    assert_eq!(order(&app), ["A", "B"]);
    // The standard buttons: an image list made and assigned, a picture each,
    // separators between the groups and from the buttons before.
    let added = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            let b = bar(app);
            s.add_standard_buttons(
                app,
                b,
                usize::MAX,
                &["New", "Open", "Save", "Cut", "Copy", "Paste", "Undo"],
            )
        })
        .unwrap();
    assert_eq!(added.len(), 10);
    let il = app
        .get::<ToolBar>(bar(&app))
        .unwrap()
        .images
        .expect("an image list");
    assert_eq!(app.get::<ImageList>(il).unwrap().count(), 7);
    assert_eq!(&order(&app)[..4], ["A", "B", "ToolButton1", "NewButton"]);
    let save = app.get::<ToolButton>(find(&app, "SaveButton")).unwrap();
    assert_eq!((save.image_index, save.caption()), (2, "Save"));
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("Images = ImageList1") && text.contains("object ImageList1"),
        "{text}"
    );
    undo(&mut app);
    assert_eq!(order(&app), ["A", "B"]);
    assert!(app.find_component(root, "ImageList1").is_none());
    // The verb is offered on the bar and on its buttons.
    let verbs = final_forge::designer::component_verbs(&app, find(&app, "B"));
    assert!(
        verbs
            .iter()
            .any(|(c, v)| c == "Toolbar Editor..."
                && *v == final_forge::designer::Verb::ToolbarEditor)
    );
}

#[test]
fn the_treeview_items_editor_applies_nodes_and_pictures_in_one_undo_step() {
    final_forge::register_languages();
    use final_forge::designer::items_editor::{TreeModel, apply_items};
    let (mut app, _host, _root, surface) = setup();
    let src = "object Form1: Form\n  Width = 400\n  Height = 300\n  object TreeView1: TreeView\n    Items.Strings = (\n      'A'\n      #9'A1'\n      'B')\n  end\nend\n";
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, src).unwrap());
    let root = app.get::<DesignSurface>(surface).unwrap().designer.root;
    let tv = app.find_component(root, "TreeView1").unwrap();
    let verbs = final_forge::designer::component_verbs(&app, tv);
    assert!(
        verbs.iter().any(|(c, _)| c == "Items Editor..."),
        "{verbs:?}"
    );
    let lines = app
        .get_dyn(tv)
        .unwrap()
        .get_prop("Items")
        .unwrap()
        .as_list()
        .unwrap();
    let mut m = TreeModel::from_lines(&lines);
    // B into A (after A1), with a picture; A expanded.
    m.indent(2).unwrap();
    m.items[2].image_index = 1;
    m.items[2].selected_index = 2;
    m.items[0].expanded = true;
    assert!(
        !app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .can_undo()
    );
    assert_eq!(
        apply_items(&mut app, surface.id(), tv, m.to_lines()),
        Ok(true)
    );
    assert!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .can_undo()
    );
    {
        let nodes = &app.get::<ccl::comctrls::TreeView>(tv).unwrap().items;
        let shape: Vec<(String, usize, i32, i32, bool)> = nodes
            .iter_depth_first()
            .map(|(id, d)| {
                let n = nodes.get(id).unwrap();
                (
                    n.text.clone(),
                    d,
                    n.image_index,
                    n.selected_index,
                    n.expanded,
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                ("A".to_string(), 0, -1, -1, true),
                ("A1".to_string(), 1, -1, -1, false),
                ("B".to_string(), 1, 1, 2, false)
            ]
        );
    }
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("#9'B'#1'ImageIndex=1 SelectedIndex=2'"),
        "{text}"
    );
    // The same lines again change nothing.
    assert_eq!(
        apply_items(&mut app, surface.id(), tv, m.to_lines()),
        Ok(false)
    );
    // One undo brings the old tree back.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert!(
        !app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .can_undo(),
        "one undo step"
    );
    let root = app.get::<DesignSurface>(surface).unwrap().designer.root;
    let tv = app.find_component(root, "TreeView1").unwrap();
    assert_eq!(
        app.get_dyn(tv)
            .unwrap()
            .get_prop("Items")
            .unwrap()
            .as_list()
            .unwrap(),
        ["A", "\tA1", "B"]
    );
}

#[test]
fn the_listview_items_editor_applies_sub_items_pictures_and_checks_in_one_undo_step() {
    final_forge::register_languages();
    use final_forge::designer::items_editor::{
        apply_items, list_items_from_lines, list_items_to_lines, set_cell,
    };
    let (mut app, _host, _root, surface) = setup();
    let src = "object Form1: Form\n  Width = 400\n  Height = 300\n  object ListView1: ListView\n    Columns = <\n      item\n        Caption = 'Name'\n        Width = 100\n      end\n      item\n        Caption = 'Size'\n        Width = 60\n      end>\n    Items.Strings = (\n      'One'#9'1'\n      'Two')\n  end\nend\n";
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, src).unwrap());
    let root = app.get::<DesignSurface>(surface).unwrap().designer.root;
    let lv = app.find_component(root, "ListView1").unwrap();
    assert!(
        final_forge::designer::component_verbs(&app, lv)
            .iter()
            .any(|(c, _)| c == "Items Editor...")
    );
    let lines = app
        .get_dyn(lv)
        .unwrap()
        .get_prop("Items")
        .unwrap()
        .as_list()
        .unwrap();
    let mut items = list_items_from_lines(&lines);
    assert_eq!(items.len(), 2);
    set_cell(&mut items[1], 1, "2");
    items[1].image_index = 3;
    items[1].checked = true;
    items.swap(0, 1);
    assert!(
        !app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .can_undo()
    );
    assert_eq!(
        apply_items(&mut app, surface.id(), lv, list_items_to_lines(&items)),
        Ok(true)
    );
    assert!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .can_undo()
    );
    {
        let l = app.get::<ccl::comctrls::ListView>(lv).unwrap();
        let got: Vec<(String, Vec<String>, i32, bool)> = l
            .items()
            .iter()
            .map(|i| {
                (
                    i.caption.clone(),
                    i.sub_items.clone(),
                    i.image_index,
                    i.checked,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("Two".to_string(), vec!["2".to_string()], 3, true),
                ("One".to_string(), vec!["1".to_string()], -1, false)
            ]
        );
    }
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("'Two'#9'2'#1'ImageIndex=3 Checked'"),
        "{text}"
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    assert!(
        !app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .can_undo(),
        "one undo step"
    );
    let root = app.get::<DesignSurface>(surface).unwrap().designer.root;
    let lv = app.find_component(root, "ListView1").unwrap();
    assert_eq!(
        app.get_dyn(lv)
            .unwrap()
            .get_prop("Items")
            .unwrap()
            .as_list()
            .unwrap(),
        ["One\t1", "Two"]
    );
}

#[test]
fn ctrl_z_and_ctrl_y_in_a_design_time_editor_undo_and_redo_the_designers_changes() {
    final_forge::register_languages();
    use final_forge::designer::action_editor::{new_action, undo_keys};
    use std::{cell::Cell, rc::Rc};
    let (mut app, root, surface, list, _il) = action_list_setup();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| new_action(app, s, list, ""));
    let editor = app.create_form::<Form>().id();
    let refreshed = Rc::new(Cell::new(0));
    {
        let r = refreshed.clone();
        undo_keys(
            &mut app,
            editor,
            surface.id(),
            Rc::new(move |_: &mut App| r.set(r.get() + 1)),
        );
    }
    let key = |app: &mut App, k: u16, shift: &[ShiftKey]| {
        let m = app.dispatch(
            editor,
            ccl::messages::Message::KeyDown(KeyArgs {
                key: Some(VirtualKey(k)),
                shift: ShiftState::of(shift),
            }),
        );
        matches!(m, Some(ccl::messages::Message::KeyDown(a)) if a.key.is_none())
    };
    // Ctrl+Z: the action is gone, the editor told; Ctrl+Y and Ctrl+Shift+Z
    // bring it back after another undo.
    assert!(key(&mut app, 0x5A, &[ShiftKey::Ctrl]));
    assert!(app.find_component(root, "Action1").is_none());
    assert_eq!(refreshed.get(), 1);
    assert!(key(&mut app, 0x59, &[ShiftKey::Ctrl]));
    assert!(app.find_component(root, "Action1").is_some());
    assert!(key(&mut app, 0x5A, &[ShiftKey::Ctrl]));
    assert!(key(&mut app, 0x5A, &[ShiftKey::Ctrl, ShiftKey::Shift]));
    assert!(app.find_component(root, "Action1").is_some());
    assert_eq!(refreshed.get(), 4);
    // Nothing more to redo: no refresh.  Other keys pass.
    assert!(key(&mut app, 0x59, &[ShiftKey::Ctrl]));
    assert_eq!(refreshed.get(), 4);
    assert!(!key(&mut app, 0x5A, &[]));
}

#[test]
fn picking_in_an_editor_selects_on_the_form_and_survives_an_undo_by_name() {
    final_forge::register_languages();
    use final_forge::designer::action_editor::{select_on_form, undo_step};
    let (mut app, _host, root, surface) = setup();
    let src = "object Form1: Form\n  Width = 400\n  Height = 300\n  object ToolBar1: ToolBar\n    object A: ToolButton\n      Caption = 'A'\n    end\n    object B: ToolButton\n      Caption = 'B'\n    end\n  end\nend\n";
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, src).unwrap());
    let sel = |app: &App| {
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .selection()
            .to_vec()
    };
    let b = app.find_component(root, "B").unwrap();
    select_on_form(&mut app, surface.id(), Some(b));
    assert_eq!(sel(&app), [b]);
    // A change, then undo (the form reloads: new ids, found by name).
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, b, "Caption", "Bee")
    })
    .unwrap()
    .unwrap();
    assert!(undo_step(&mut app, surface.id(), false));
    let b2 = app.find_component(root, "B").unwrap();
    assert_eq!(
        app.get::<ccl::comctrls::ToolButton>(b2).unwrap().caption(),
        "B"
    );
    assert_eq!(sel(&app), [b2], "the selection is kept by name");
    assert!(undo_step(&mut app, surface.id(), true));
    assert!(!undo_step(&mut app, surface.id(), true));
    let a = app.find_component(root, "A").unwrap();
    select_on_form(&mut app, surface.id(), Some(a));
    assert_eq!(sel(&app), [a]);
}

/// A `csv` engine for the Fields Editor tests (the IDE has none of its
/// own; the data package gives it one): a header line, then whole
/// numbers or text.
struct TestCsv;
struct TestCsvFile(String);

impl ccl::db::Backend for TestCsvFile {
    fn load(&mut self) -> Result<(Vec<ccl::db::Field>, Vec<ccl::db::Row>), String> {
        use ccl::db::{Field, FieldKind, FieldValue, Row};
        let text = std::fs::read_to_string(&self.0).map_err(|e| e.to_string())?;
        let mut lines = text.lines();
        let head: Vec<&str> = lines.next().unwrap_or_default().split(',').collect();
        let rows: Vec<Vec<&str>> = lines.map(|l| l.split(',').collect()).collect();
        let kind = |i: usize| {
            if rows.iter().all(|r| r[i].parse::<i64>().is_ok()) {
                FieldKind::Integer
            } else {
                FieldKind::Text
            }
        };
        let fields: Vec<Field> = head
            .iter()
            .enumerate()
            .map(|(i, n)| Field::new(*n, kind(i)))
            .collect();
        let rows = rows
            .iter()
            .map(|r| Row {
                key: None,
                values: r
                    .iter()
                    .zip(&fields)
                    .map(|(v, f)| FieldValue::parse(f.kind, v).unwrap())
                    .collect(),
            })
            .collect();
        Ok((fields, rows))
    }
}

impl ccl::db::engine::Engines for TestCsv {
    fn names(&self) -> Vec<String> {
        vec!["csv".into()]
    }
    fn open(
        &self,
        _: &str,
        params: &[(String, String)],
    ) -> Result<Box<dyn ccl::db::Backend>, String> {
        Ok(Box::new(TestCsvFile(
            ccl::db::engine::param(params, "file").to_string(),
        )))
    }
    fn execute(&self, _: &str, _: &[(String, String)], _: &str) -> Result<usize, String> {
        Err("no statements".into())
    }
}

/// A designed form with a CSVDataSet on a small file, a DataSource and a
/// DBGrid; the file goes when the test ends.
fn data_form_setup(name: &str) -> (App, ComponentId, Handle<DesignSurface>, std::path::PathBuf) {
    if !ccl::db::engine::available("csv") {
        ccl::db::engine::install("test-csv", std::rc::Rc::new(TestCsv));
    }
    let dir = std::env::temp_dir().join(format!("rs_fields_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("stock.csv");
    std::fs::write(&file, "id,item,qty\n1,Pen,10\n2,Ink,3\n").unwrap();
    let (mut app, _host, root, surface) = setup();
    let src = format!(
        "object Form1: Form\n  Width = 400\n  Height = 300\n  object Stock: CSVDataSet\n    FileName = '{}'\n  end\n  object StockSource: DataSource\n    DataSet = Stock\n  end\n  object Grid: DBGrid\n    DataSource = StockSource\n  end\nend\n",
        file.display()
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, &src).unwrap());
    (app, root, surface, dir)
}

#[test]
fn fields_editor_verbs_and_each_change_is_one_undo_step() {
    final_forge::register_languages();
    use final_forge::designer::fields_editor::{
        Kind, add_all_fields, add_fields, field_names, move_item, remove_item,
    };
    use final_forge::designer::{Verb, component_verbs};
    let (mut app, root, surface, dir) = data_form_setup("undo");
    let ds = |app: &App| app.find_component(root, "Stock").unwrap();
    let grid = app.find_component(root, "Grid").unwrap();
    assert!(
        component_verbs(&app, ds(&app))
            .iter()
            .any(|(c, v)| *v == Verb::FieldsEditor && c == "Fields Editor...")
    );
    assert!(
        component_verbs(&app, grid)
            .iter()
            .any(|(c, v)| *v == Verb::ColumnsEditor && c == "Columns Editor...")
    );
    assert!(
        !component_verbs(&app, grid)
            .iter()
            .any(|(_, v)| *v == Verb::FieldsEditor)
    );
    let step = |app: &mut App, job: &dyn Fn(&mut App, &mut DesignSurface, ComponentId)| {
        let id = app.find_component(root, "Stock").unwrap();
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| job(app, s, id));
    };
    step(&mut app, &|app, s, id| {
        assert_eq!(add_fields(app, s, id, &["qty".into()]).unwrap(), 1)
    });
    step(&mut app, &|app, s, id| {
        assert_eq!(add_all_fields(app, s, id).unwrap(), 2)
    });
    assert_eq!(
        field_names(&app, ds(&app), Kind::Fields),
        ["qty", "id", "item"]
    );
    step(&mut app, &|app, s, id| {
        assert_eq!(move_item(app, s, id, Kind::Fields, 0, 2), Some(2))
    });
    assert_eq!(
        field_names(&app, ds(&app), Kind::Fields),
        ["id", "item", "qty"]
    );
    step(&mut app, &|app, s, id| {
        s.set_property(app, id, "Fields[1].DisplayLabel", "Item")
            .unwrap()
    });
    step(&mut app, &|app, s, id| {
        s.set_property(app, id, "Fields[0].Visible", "False")
            .unwrap()
    });
    step(&mut app, &|app, s, id| {
        remove_item(app, s, id, Kind::Fields, 2).unwrap()
    });
    assert_eq!(field_names(&app, ds(&app), Kind::Fields), ["id", "item"]);
    // Streamed with the form; the designed dataset stays closed.
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("    Fields = <\n      item\n        FieldName = 'id'\n"),
        "{text}"
    );
    assert!(
        text.contains("DisplayLabel = 'Item'") && !text.contains("Active = True"),
        "{text}"
    );
    // Each change is one undo step.
    let undo = |app: &mut App| {
        assert!(
            app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
                .unwrap()
        )
    };
    undo(&mut app);
    assert_eq!(
        field_names(&app, ds(&app), Kind::Fields),
        ["id", "item", "qty"]
    );
    undo(&mut app);
    assert_eq!(
        app.get_dyn(ds(&app)).unwrap().get_path("Fields[0].Visible"),
        Some(ccl::reflect::Value::Bool(true))
    );
    undo(&mut app);
    assert_eq!(
        app.get_dyn(ds(&app))
            .unwrap()
            .get_path("Fields[1].DisplayLabel"),
        Some(ccl::reflect::Value::Str(String::new()))
    );
    undo(&mut app);
    assert_eq!(
        field_names(&app, ds(&app), Kind::Fields),
        ["qty", "id", "item"]
    );
    undo(&mut app);
    undo(&mut app);
    assert!(field_names(&app, ds(&app), Kind::Fields).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn columns_editor_adds_all_fields_new_columns_and_picks_field_names() {
    final_forge::register_languages();
    use final_forge::designer::fields_editor::{
        Kind, add_all_columns, add_column, field_names, items, move_item,
    };
    let (mut app, root, surface, dir) = data_form_setup("columns");
    let grid = |app: &App| app.find_component(root, "Grid").unwrap();
    let g = grid(&app);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        assert_eq!(add_all_columns(app, s, g).unwrap(), 3)
    });
    assert_eq!(field_names(&app, g, Kind::Columns), ["id", "item", "qty"]);
    // Numbers right-aligned, as their fields.
    assert_eq!(
        app.get_dyn(g).unwrap().get_path("Columns[2].Alignment"),
        Some(ccl::reflect::Value::Ident("taRightJustify".into()))
    );
    let i = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| add_column(app, s, g).unwrap())
        .unwrap();
    assert_eq!(i, 3);
    // FieldName is picked from the data source's fields in the inspector grid.
    let rows = final_forge::designer::propgrid::build_rows_at(
        &app,
        g,
        "Columns[3]",
        false,
        &Default::default(),
    );
    let field = rows
        .iter()
        .find(|r| r.path == "Columns[3].FieldName")
        .unwrap();
    assert!(field.has_drop_down());
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, g, "Columns[3].FieldName", "item")
            .unwrap();
        s.set_property(app, g, "Columns[3].Title", "Article")
            .unwrap();
    });
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        assert_eq!(move_item(app, s, g, Kind::Columns, 3, -3), Some(0))
    });
    assert_eq!(
        field_names(&app, g, Kind::Columns),
        ["item", "id", "item", "qty"]
    );
    assert_eq!(
        items(&app, g, Kind::Columns)[0]
            .iter()
            .find(|(n, _)| n == "Title")
            .map(|(_, v)| v.to_text()),
        Some("Article".into())
    );
    // Add All Fields again replaces the columns: one undo step back.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| add_all_columns(app, s, g).unwrap());
    assert_eq!(field_names(&app, g, Kind::Columns), ["id", "item", "qty"]);
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    assert_eq!(
        field_names(&app, grid(&app), Kind::Columns),
        ["item", "id", "item", "qty"]
    );
    let _ = std::fs::remove_dir_all(dir);
}

// ---- visual form inheritance -------------------------------------------

/// A project with `Form1` (a panel holding a label, and a button with a
/// handler) and `Form2` inheriting it, made by the New Items code: the
/// folder and the two form files.
fn inherited_project(name: &str) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    use final_forge::designer::{codegen, inherit};
    let dir = std::env::temp_dir().join(format!("rs-inherit-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let form1 = codegen::create_project(&dir, "Form1").unwrap();
    std::fs::write(
        &form1,
        "object Form1: Form\n  Left = 200\n  Top = 120\n  Width = 400\n  Height = 300\n  Caption = 'Base'\n  object Panel1: Panel\n    Left = 8\n    Top = 8\n    Width = 200\n    Height = 60\n    object Label1: Label\n      Left = 8\n      Top = 8\n      Caption = 'Hello'\n    end\n  end\n  object Button1: Button\n    Left = 8\n    Top = 100\n    Caption = 'OK'\n    OnClick = button1_click\n  end\nend\n",
    )
    .unwrap();
    let unit1 = codegen::companion_path(&form1);
    codegen::sync_form_struct(
        &unit1,
        "Form1",
        &[
            ("Panel1".into(), "Panel".into()),
            ("Label1".into(), "Label".into()),
            ("Button1".into(), "Button".into()),
        ],
    )
    .unwrap();
    codegen::ensure_typed_handler(&unit1, "Form1", "button1_click", "OnClick", "()", "Button")
        .unwrap();
    let form2 = inherit::add_inherited_form(&dir, &form1).unwrap();
    (dir, form1, form2)
}

fn inherited_designer(form2: &std::path::Path) -> (App, ComponentId, Handle<DesignSurface>) {
    let (mut app, _host, root, surface) = setup();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.load_from_file(app, &form2.to_string_lossy())
    })
    .unwrap()
    .unwrap();
    (app, root, surface)
}

#[test]
fn new_items_makes_an_inherited_form_with_its_unit() {
    final_forge::register_languages();
    let (dir, _form1, form2) = inherited_project("wizard");
    assert_eq!(form2, dir.join("src/unit2.rfm"));
    assert_eq!(
        std::fs::read_to_string(&form2).unwrap(),
        "inherited Form2: Form1\nend\n"
    );
    let code = std::fs::read_to_string(dir.join("src/unit2.rs")).unwrap();
    assert!(
        code.contains("pub Form2 in \"unit2.rfm\" inherits crate::unit1::Form1 {"),
        "{code}"
    );
    assert!(
        code.contains("        Button1: Button,") && code.contains("        Label1: Label,"),
        "the inherited components are fields: {code}"
    );
    assert!(
        !code.contains("fn button1_click"),
        "the ancestor's unit has the inherited handler: {code}"
    );
    let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
    assert!(
        main.contains("mod unit2;") && main.contains("unit2::Form2::create(&mut app);"),
        "{main}"
    );
    assert!(
        final_forge::designer::wizards::Wizard::all()
            .contains(&final_forge::designer::wizards::Wizard::InheritedForm)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_inherited_form_is_designed_whole_and_saved_as_its_differences() {
    final_forge::register_languages();
    use final_forge::designer::inherit;
    let (dir, _form1, form2) = inherited_project("design");
    let (mut app, root, surface) = inherited_designer(&form2);
    assert_eq!(app.get_dyn(root).unwrap().name(), "Form2");
    assert_eq!(inherit::ancestor_of(root).as_deref(), Some("Form1"));
    let button = app.find::<Button>(root, "Button1").unwrap();
    let label = app.find::<Label>(root, "Label1").unwrap();
    assert_eq!(app[button].caption(), "OK");
    assert!(
        inherit::is_inherited(&app, button.id())
            && inherit::is_inherited(&app, label.id())
            && !inherit::is_inherited(&app, root)
    );
    // Saved untouched, it is still only its header.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.save_to_file(app, &form2.to_string_lossy())
    })
    .unwrap()
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(&form2).unwrap(),
        "inherited Form2: Form1\nend\n"
    );

    // Override a property: bold in the inspector, the others are not.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, button.id(), "Caption", "Next")
    })
    .unwrap()
    .unwrap();
    let rows =
        final_forge::designer::propgrid::build_rows(&app, button.id(), false, &Default::default());
    let row = |p: &str| rows.iter().find(|r| r.path == p).unwrap().clone();
    assert!(!row("Caption").is_default, "overridden");
    assert!(
        row("Left").is_default,
        "inherited, though not the class default"
    );
    // Add a component.
    let edit = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Edit", Point::new(16, 180))
        })
        .unwrap()
        .unwrap();
    assert!(!inherit::is_inherited(&app, edit));
    // Inherited components can be neither deleted nor renamed.
    let refused = app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.select(app, vec![button.id()]);
        s.delete_selection(app);
        s.designer.last_error.clone()
    });
    assert!(app.exists(button.id()), "still there");
    assert!(
        refused
            .flatten()
            .is_some_and(|e| e.contains("Cannot delete Button1") && e.contains("Form1"))
    );
    let panel = app.find_component(root, "Panel1").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.delete_component(app, panel));
    assert!(
        app.find::<Label>(root, "Label1").is_some(),
        "nor a container of inherited ones"
    );
    let renamed = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.rename(app, button.id(), "SaveButton")
        })
        .unwrap();
    assert!(renamed.is_err_and(|e| e.contains("Cannot rename")));
    let by_inspector = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.set_property(app, button.id(), "Name", "SaveButton")
        })
        .unwrap();
    assert!(by_inspector.is_err());
    // What the form adds can be renamed.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.rename(app, edit, "NameEdit"))
        .unwrap()
        .unwrap();

    // Saved: only the differences.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.save_to_file(app, &form2.to_string_lossy())
    })
    .unwrap()
    .unwrap();
    let saved = std::fs::read_to_string(&form2).unwrap();
    assert!(saved.starts_with("inherited Form2: Form1\n"), "{saved}");
    assert!(
        saved.contains("  inherited Button1: Button\n    Caption = 'Next'\n  end\n"),
        "{saved}"
    );
    assert!(saved.contains("  object NameEdit: Edit\n"), "{saved}");
    assert!(
        !saved.contains("Label1")
            && !saved.contains("Panel1")
            && !saved.contains("Hello")
            && !saved.contains("Width = 400"),
        "{saved}"
    );
    // Reopened, it is the same form.
    let (app2, root2, _) = inherited_designer(&form2);
    assert_eq!(
        app2[app2.find::<Button>(root2, "Button1").unwrap()].caption(),
        "Next"
    );
    assert!(
        app2.find::<Edit>(root2, "NameEdit").is_some()
            && app2.find::<Label>(root2, "Label1").is_some()
    );

    // Revert to Inherited.
    let reverted = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.revert_to_inherited(app, button.id(), Some("Caption"))
        })
        .unwrap();
    assert_eq!(reverted, Ok(true));
    let button = app.find::<Button>(root, "Button1").unwrap();
    assert_eq!(app[button].caption(), "OK");
    let rows =
        final_forge::designer::propgrid::build_rows(&app, button.id(), false, &Default::default());
    assert!(
        rows.iter()
            .find(|r| r.path == "Caption")
            .unwrap()
            .is_default
    );
    assert!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .can_undo(),
        "one undo step"
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.save_to_file(app, &form2.to_string_lossy())
    })
    .unwrap()
    .unwrap();
    let saved = std::fs::read_to_string(&form2).unwrap();
    assert!(
        !saved.contains("Button1") && saved.contains("object NameEdit: Edit"),
        "{saved}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_inherited_form_resets_moves_and_keeps_the_ancestor_s_handlers() {
    final_forge::register_languages();
    use final_forge::designer::inherit;
    let (dir, _form1, form2) = inherited_project("reset");
    let (mut app, root, surface) = inherited_designer(&form2);
    let label = app.find::<Label>(root, "Label1").unwrap();
    let button = app.find::<Button>(root, "Button1").unwrap();
    // The inherited event keeps the ancestor's handler: no stub in Form2's unit.
    assert!(inherit::handler_is_inherited(
        &app,
        button.id(),
        "OnClick",
        "button1_click"
    ));
    assert!(final_forge::designer::form_handlers(&app, root).is_empty());
    assert!(
        inherit::ancestor_handler(root, "button1_click")
            .is_some_and(|(unit, _)| unit.ends_with("unit1.rs"))
    );
    // A reset to the class default is a difference too; so is a move.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, label.id(), "Caption", "").unwrap();
        s.set_property(app, button.id(), "OnClick", "").unwrap();
        app.set_parent(button.id(), app.find_component(root, "Panel1"));
    });
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.save_to_file(app, &form2.to_string_lossy())
    })
    .unwrap()
    .unwrap();
    let saved = std::fs::read_to_string(&form2).unwrap();
    assert!(
        saved.contains("    inherited Label1: Label\n") && saved.contains("      Caption = ''\n"),
        "{saved}"
    );
    assert!(
        saved.contains("    inherited Button1: Button\n      OnClick = nil\n"),
        "{saved}"
    );
    let (app2, root2, _) = inherited_designer(&form2);
    let b2 = app2.find::<Button>(root2, "Button1").unwrap();
    assert_eq!(
        app2.control(b2).unwrap().ctl().parent(),
        app2.find_component(root2, "Panel1"),
        "moved into the panel"
    );
    assert_eq!(
        app2.get_dyn(b2.id()).unwrap().get_prop("OnClick"),
        Some(ccl::reflect::Value::Method(None))
    );
    assert_eq!(
        app2[app2.find::<Label>(root2, "Label1").unwrap()].caption(),
        ""
    );
    // Revert everything of the label: the ancestor's caption again.
    let label = app.find::<Label>(root, "Label1").unwrap();
    assert_eq!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.revert_to_inherited(
            app,
            label.id(),
            None
        ))
        .unwrap(),
        Ok(true)
    );
    assert_eq!(
        app[app.find::<Label>(root, "Label1").unwrap()].caption(),
        "Hello"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_change_to_the_ancestor_flows_into_its_descendant() {
    final_forge::register_languages();
    let (dir, form1, form2) = inherited_project("flow");
    {
        let (mut app, root, surface) = inherited_designer(&form2);
        let b = app.find::<Button>(root, "Button1").unwrap();
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.set_property(app, b.id(), "Caption", "Mine").unwrap();
            s.save_to_file(app, &form2.to_string_lossy()).unwrap();
        });
    }
    // The ancestor is designed: a new caption, a moved button, a new control.
    {
        let (mut app, _host, root, surface) = setup();
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.load_from_file(app, &form1.to_string_lossy())
        })
        .unwrap()
        .unwrap();
        let b = app.find::<Button>(root, "Button1").unwrap();
        let l = app.find::<Label>(root, "Label1").unwrap();
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.set_property(app, l.id(), "Caption", "Changed").unwrap();
            s.set_property(app, b.id(), "Top", "150").unwrap();
            s.set_property(app, b.id(), "Caption", "Base caption")
                .unwrap();
            s.add_component(app, "CheckBox", Point::new(16, 200))
                .unwrap();
            s.save_to_file(app, &form1.to_string_lossy()).unwrap();
        });
    }
    let (app, root, _surface) = inherited_designer(&form2);
    assert_eq!(
        app[app.find::<Label>(root, "Label1").unwrap()].caption(),
        "Changed"
    );
    let b = app.find::<Button>(root, "Button1").unwrap();
    assert_eq!(app.control(b).unwrap().ctl().bounds().top, 150);
    assert_eq!(app[b].caption(), "Mine", "its override stays");
    let check = app
        .find_component(root, "CheckBox1")
        .expect("the ancestor's new control");
    assert!(final_forge::designer::inherit::is_inherited(&app, check));
    let _ = std::fs::remove_dir_all(dir);
}

/// Builds a project with a form and an inherited form whose own handler
/// uses an inherited component (slow: `cargo build`).  `cargo test -p
/// final-forge --test suite inherited_project_builds -- --ignored`.
#[test]
#[ignore = "slow build"]
fn inherited_project_builds() {
    final_forge::register_languages();
    use final_forge::designer::codegen;
    let (dir, _form1, form2) = inherited_project("build");
    let (mut app, root, surface) = inherited_designer(&form2);
    let b = app.find::<Button>(root, "Button1").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, root, "Caption", "Second").unwrap();
        s.set_property(app, b.id(), "Caption", "Next").unwrap();
        let e = s.add_component(app, "Edit", Point::new(16, 180)).unwrap();
        s.set_property(app, e, "OnChange", "form2_edit1_change")
            .unwrap();
        s.save_to_file(app, &form2.to_string_lossy()).unwrap();
    });
    // What the IDE does on save: the unit's fields and handler stubs.
    let unit2 = codegen::companion_path(&form2);
    codegen::sync_form_struct(
        &unit2,
        "Form2",
        &final_forge::designer::form_fields(&app, root),
    )
    .unwrap();
    let handlers = final_forge::designer::form_handlers(&app, root);
    assert_eq!(
        handlers.iter().map(|h| h.0.as_str()).collect::<Vec<_>>(),
        ["form2_edit1_change"]
    );
    codegen::sync_handlers(&unit2, "Form2", &handlers).unwrap();
    let code = std::fs::read_to_string(&unit2).unwrap();
    let code = code.replacen("fn form2_edit1_change(&mut self, sender: &mut Edit) {\n", "fn form2_edit1_change(&mut self, sender: &mut Edit) {\n        let text = sender.text().to_string();\n        self.Button1().set_caption(text);\n", 1);
    assert!(code.contains("self.Button1().set_caption(text);"), "{code}");
    std::fs::write(&unit2, code).unwrap();
    let target = std::env::temp_dir().join("rs-inherit-target");
    let out = std::process::Command::new("cargo")
        .args(["build", "--quiet"])
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(dir);
}

// ---- data editors: FieldDefs, New Field, Params, SQL, connections ----------

/// A `sqlite` engine for the data editor tests (the IDE has none of its
/// own): every query gives two records (`id`, `name`) unless it names
/// `nosuch`; the engine parameters it was last opened with are kept; a
/// database whose name has `missing` does not connect.
struct TestSql;
struct TestSqlRows;

thread_local! {
    static SQL_SEEN: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl ccl::db::Backend for TestSqlRows {
    fn load(&mut self) -> Result<(Vec<ccl::db::Field>, Vec<ccl::db::Row>), String> {
        use ccl::db::{Field, FieldKind, FieldValue, Row};
        let fields = vec![
            Field::new("id", FieldKind::Integer),
            Field::new("name", FieldKind::Text),
        ];
        let rows = [(1, "Ada"), (2, "Bo")]
            .iter()
            .map(|(i, n)| Row {
                key: None,
                values: vec![FieldValue::Integer(*i), FieldValue::Text((*n).into())],
            })
            .collect();
        Ok((fields, rows))
    }
}

impl ccl::db::engine::Engines for TestSql {
    fn names(&self) -> Vec<String> {
        vec!["sqlite".into()]
    }
    fn open(
        &self,
        _: &str,
        params: &[(String, String)],
    ) -> Result<Box<dyn ccl::db::Backend>, String> {
        if ccl::db::engine::param(params, "sql").contains("nosuch") {
            return Err("no such table: nosuch".into());
        }
        SQL_SEEN.with(|s| *s.borrow_mut() = params.to_vec());
        Ok(Box::new(TestSqlRows))
    }
    fn execute(&self, _: &str, params: &[(String, String)], _: &str) -> Result<usize, String> {
        if ccl::db::engine::param(params, "database").contains("missing") {
            Err("unable to open database file".into())
        } else {
            Ok(0)
        }
    }
}

fn data_value(app: &App, id: ComponentId, path: &str) -> ccl::reflect::Value {
    app.get_dyn(id)
        .unwrap()
        .get_path(path)
        .unwrap_or(ccl::reflect::Value::Nil)
}

#[test]
fn field_defs_editor_loads_defs_creates_the_data_set_and_new_data_fields_get_a_def() {
    final_forge::register_languages();
    use final_forge::designer::data_editors::{self as de, DataVerb, NewField};
    use final_forge::designer::fields_editor::{Kind, field_names, labels};
    use final_forge::designer::{Verb, component_verbs};
    let (mut app, _host, root, surface) = setup();
    let src = "object Form1: Form\n  object Mem: MemDataSet\n  end\n  object MemSource: DataSource\n    DataSet = Mem\n  end\nend\n";
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, src).unwrap());
    let mem = |app: &App| app.find_component(root, "Mem").unwrap();
    let verbs = component_verbs(&app, mem(&app));
    assert!(verbs.iter().any(|(c, v)| c == "FieldDefs Editor..." && *v == Verb::Data(DataVerb::FieldDefsEditor)));
    assert!(
        verbs
            .iter()
            .any(|(c, v)| c == "Create DataSet" && *v == Verb::Data(DataVerb::CreateDataSet))
    );
    assert!(de::handles_property(
        &app,
        mem(&app),
        "FieldDefs",
        ccl::reflect::PropKind::Collection
    ));
    let step = |app: &mut App, job: &dyn Fn(&mut App, &mut DesignSurface, ComponentId)| {
        let id = app.find_component(root, "Mem").unwrap();
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| job(app, s, id));
    };
    // Create DataSet wants definitions.
    step(&mut app, &|app, s, id| {
        assert!(
            de::create_data_set(app, s, id)
                .unwrap_err()
                .contains("FieldDefs is empty")
        )
    });
    step(&mut app, &|app, s, id| {
        assert_eq!(de::add_field_def(app, s, id).unwrap(), 0)
    });
    step(&mut app, &|app, s, id| {
        assert_eq!(de::add_field_def(app, s, id).unwrap(), 1)
    });
    assert_eq!(
        field_names(&app, mem(&app), Kind::FieldDefs),
        ["Field1", "Field2"]
    );
    assert_eq!(
        labels(&app, mem(&app), Kind::FieldDefs, &[]),
        ["Field1: ftString(20)", "Field2: ftString(20)"]
    );
    // Load from File: the CSV's header and value types.
    let dir = std::env::temp_dir().join(format!("rs_defs_suite_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("stock.csv");
    std::fs::write(&file, "id,item,price\n1,Pen,1.5\n2,Ink,2\n").unwrap();
    let path = file.display().to_string();
    step(&mut app, &|app, s, id| {
        assert_eq!(de::load_field_defs(app, s, id, &path).unwrap(), 3)
    });
    assert_eq!(
        labels(&app, mem(&app), Kind::FieldDefs, &[]),
        ["id: ftInteger", "item: ftString(20)", "price: ftFloat"]
    );
    // Create DataSet: active with those fields, one undo step.
    step(&mut app, &|app, s, id| {
        assert_eq!(de::create_data_set(app, s, id).unwrap(), 3)
    });
    let names: Vec<String> = ccl::db::data_set(&app, mem(&app))
        .unwrap()
        .fields()
        .iter()
        .map(|f| f.name.clone())
        .collect();
    assert_eq!(names, ["id", "item", "price"]);
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("FieldDefs = <")
            && text.contains("DataType = ftFloat")
            && text.contains("Active = True"),
        "{text}"
    );
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    assert_eq!(
        data_value(&app, mem(&app), "Active"),
        ccl::reflect::Value::Bool(false)
    );
    // New Field (data) on a MemDataSet: a persistent field (after the
    // others) and its definition, one undo step.
    let nf = NewField {
        name: "qty".into(),
        data_type: ccl::db::FieldType::Integer,
        ..Default::default()
    };
    step(&mut app, &|app, s, id| {
        assert_eq!(de::add_new_field(app, s, id, &nf).unwrap(), 3)
    });
    assert_eq!(
        field_names(&app, mem(&app), Kind::Fields),
        ["id", "item", "price", "qty"]
    );
    assert_eq!(
        field_names(&app, mem(&app), Kind::FieldDefs),
        ["id", "item", "price", "qty"]
    );
    step(&mut app, &|app, s, id| {
        assert!(
            de::add_new_field(app, s, id, &nf)
                .unwrap_err()
                .contains("already has")
        )
    });
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    assert!(field_names(&app, mem(&app), Kind::Fields).is_empty());
    assert_eq!(
        field_names(&app, mem(&app), Kind::FieldDefs),
        ["id", "item", "price"]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn new_calculated_and_lookup_fields_with_pickers_and_a_live_lookup() {
    final_forge::register_languages();
    use final_forge::designer::data_editors::{self as de, NewField};
    use final_forge::designer::fields_editor::{Kind, field_names, labels};
    use final_forge::designer::propgrid::{build_rows_at, ref_candidates};
    let (mut app, root, surface, dir) = data_form_setup("lookup");
    let units = dir.join("units.csv");
    std::fs::write(&units, "id,name\n10,Box\n3,Pack\n").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        let u = s
            .add_component(app, "CSVDataSet", Point::new(300, 10))
            .unwrap();
        s.set_property(app, u, "Name", "Units").unwrap();
        s.set_property(app, u, "FileName", &units.display().to_string())
            .unwrap();
        let us = s
            .add_component(app, "DataSource", Point::new(340, 10))
            .unwrap();
        s.set_property(app, us, "Name", "UnitSource").unwrap();
        s.set_property(app, us, "DataSet", "Units").unwrap();
    });
    let stock = |app: &App| app.find_component(root, "Stock").unwrap();
    let step = |app: &mut App, job: &dyn Fn(&mut App, &mut DesignSurface, ComponentId)| {
        let id = app.find_component(root, "Stock").unwrap();
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| job(app, s, id));
    };
    // A calculated field on a dataset without persistent fields: its
    // fields first, then the new one; one undo step.
    let calc = NewField {
        name: "Total".into(),
        data_type: ccl::db::FieldType::Float,
        origin: ccl::db::FieldOrigin::Calculated,
        ..Default::default()
    };
    step(&mut app, &|app, s, id| {
        assert_eq!(de::add_new_field(app, s, id, &calc).unwrap(), 3)
    });
    assert_eq!(
        field_names(&app, stock(&app), Kind::Fields),
        ["id", "item", "qty", "Total"]
    );
    assert_eq!(
        labels(
            &app,
            stock(&app),
            Kind::Fields,
            &["id".into(), "item".into(), "qty".into()]
        )[3],
        "Total  (calculated)"
    );
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    assert!(field_names(&app, stock(&app), Kind::Fields).is_empty());
    step(&mut app, &|app, s, id| {
        de::add_new_field(app, s, id, &calc).unwrap();
    });
    // The lookup's pickers: the form's other datasets, this dataset's
    // fields, the lookup dataset's.
    assert_eq!(
        de::field_candidates(&app, root, stock(&app), "Fields[3].LookupDataSet"),
        Some(vec!["Units".to_string()])
    );
    assert_eq!(
        de::field_candidates(&app, root, stock(&app), "Fields[3].KeyFields"),
        Some(vec!["id".to_string(), "item".into(), "qty".into()])
    );
    let lookup = NewField {
        name: "UnitName".into(),
        origin: ccl::db::FieldOrigin::Lookup,
        key_fields: "qty".into(),
        lookup_data_set: "Units".into(),
        lookup_key_fields: "id".into(),
        lookup_result_field: "name".into(),
        ..Default::default()
    };
    step(&mut app, &|app, s, id| {
        assert_eq!(de::add_new_field(app, s, id, &lookup).unwrap(), 4)
    });
    assert_eq!(
        de::field_candidates(&app, root, stock(&app), "Fields[4].LookupKeyFields"),
        Some(vec!["id".to_string(), "name".into()])
    );
    let rows = build_rows_at(&app, stock(&app), "Fields[4]", false, &Default::default());
    for p in [
        "Fields[4].LookupDataSet",
        "Fields[4].LookupResultField",
        "Fields[4].KeyFields",
    ] {
        assert!(
            rows.iter()
                .find(|r| r.path == p)
                .unwrap_or_else(|| panic!("{p}"))
                .has_drop_down(),
            "{p}"
        );
    }
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("FieldKind = fkLookup")
            && text.contains("LookupDataSet = 'Units'")
            && text.contains("FieldKind = fkCalculated"),
        "{text}"
    );
    // The lookup works when the datasets open (as the preview opens them).
    let (s_id, u_id) = (stock(&app), app.find_component(root, "Units").unwrap());
    app.open_data_set(u_id).unwrap();
    app.open_data_set(s_id).unwrap();
    let _ = ccl::db::with_data_set(&mut app, s_id, |app, ds| {
        ccl::db::idle_data_set(app, ds);
        Ok(())
    });
    assert_eq!(ccl::db::display_text(&mut app, s_id, "UnitName"), "Box");
    // MasterSource offers other datasets' sources; MasterFields links.
    let refs = ref_candidates(&app, root, u_id, "MasterSource");
    assert!(
        refs.contains(&"StockSource".to_string()) && !refs.contains(&"UnitSource".to_string()),
        "{refs:?}"
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, u_id, "MasterSource", "StockSource")
            .unwrap()
    });
    let u_id = app.find_component(root, "Units").unwrap();
    assert_eq!(de::master_data_set(&app, u_id), Some(stock(&app)));
    assert!(de::handles_property(
        &app,
        u_id,
        "MasterFields",
        ccl::reflect::PropKind::Str
    ));
    let rows = final_forge::designer::propgrid::build_rows(&app, u_id, false, &Default::default());
    assert_eq!(
        rows.iter()
            .find(|r| r.path == "MasterFields")
            .map(|r| r.kind),
        Some(Some(ccl::reflect::PropKind::Str))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn query_params_sql_test_and_connection_editor_with_a_test_engine() {
    final_forge::register_languages();
    use final_forge::designer::data_editors::{self as de, DataVerb};
    use final_forge::designer::fields_editor::{Kind, field_names, labels};
    use final_forge::designer::{Verb, component_verbs};
    // Built-in engines come before installed ones: a workspace-wide test
    // run unifies CCL's `db-sqlite` in, and the real SQLite would answer.
    if ccl::db::engine::available("sqlite") {
        return;
    }
    ccl::db::engine::install("test-sql", std::rc::Rc::new(TestSql));
    let (mut app, _host, root, surface) = setup();
    let src = "object Form1: Form\n  object Conn: SQLiteConnection\n    DatabaseName = 'shop.db'\n  end\n  object Q: SQLiteQuery\n    Connection = Conn\n    SQL.Strings = (\n      'select * from people'\n      'where id = :id and name = :name')\n  end\nend\n";
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, src).unwrap());
    let q = |app: &App| app.find_component(root, "Q").unwrap();
    let conn = |app: &App| app.find_component(root, "Conn").unwrap();
    let verbs = component_verbs(&app, q(&app));
    assert!(
        verbs
            .iter()
            .any(|(c, v)| c == "SQL Editor..." && *v == Verb::Data(DataVerb::SqlEditor))
    );
    assert!(
        verbs
            .iter()
            .any(|(c, v)| c == "Params Editor..." && *v == Verb::Data(DataVerb::ParamsEditor))
    );
    assert!(verbs.iter().any(|(_, v)| *v == Verb::FieldsEditor));
    assert!(
        component_verbs(&app, conn(&app))
            .iter()
            .any(|(c, v)| c == "Connection Editor..."
                && *v == Verb::Data(DataVerb::ConnectionEditor))
    );
    assert_eq!(
        de::default_verb(&app, conn(&app)),
        Some(DataVerb::ConnectionEditor)
    );
    assert_eq!(de::default_verb(&app, q(&app)), None);
    assert!(
        de::handles_property(&app, q(&app), "SQL", ccl::reflect::PropKind::Strings)
            && de::handles_property(&app, q(&app), "Params", ccl::reflect::PropKind::Collection)
    );
    // Params from the SQL; Refresh from SQL keeps values; one undo step each.
    assert_eq!(de::sql_param_names(&app, q(&app)), ["id", "name"]);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        let id = app.find_component(root, "Q").unwrap();
        s.set_property_value(app, id, "Params", ccl::reflect::Value::Items(Vec::new()))
            .unwrap();
        assert_eq!(de::add_param(app, s, id).unwrap(), 0);
        assert_eq!(de::refresh_params(app, s, id).unwrap(), 2);
        s.set_property(app, id, "Params[0].DataType", "ftInteger")
            .unwrap();
        s.set_property(app, id, "Params[0].Value", "2").unwrap();
        assert_eq!(de::refresh_params(app, s, id).unwrap(), 2);
    });
    assert_eq!(field_names(&app, q(&app), Kind::Params), ["id", "name"]);
    assert_eq!(
        labels(
            &app,
            q(&app),
            Kind::Params,
            &de::sql_param_names(&app, q(&app))
        ),
        ["id = 2  (ftInteger)", "name = (null)  (ftUnknown)"]
    );
    // Execute in the SQL editor: a copy opens with the text and the values.
    let qid = q(&app);
    let copy = de::test_query(
        &mut app,
        root,
        qid,
        &["select * from people where id = :id".to_string()],
    )
    .unwrap();
    assert_eq!(ccl::db::data_set(&app, copy).unwrap().record_count(), 2);
    assert!(
        SQL_SEEN.with(|s| s
            .borrow()
            .iter()
            .any(|(k, v)| k == "param:id" && v.contains('2'))),
        "{:?}",
        SQL_SEEN.with(|s| s.borrow().clone())
    );
    assert!(
        !ccl::db::data_set(&app, q(&app)).unwrap().active(),
        "the designed query stays closed"
    );
    app.destroy(copy);
    assert_eq!(
        de::test_query(&mut app, root, qid, &["select * from nosuch".to_string()]).unwrap_err(),
        "no such table: nosuch"
    );
    // The Connection Editor's Test Connection and New Transaction.
    assert!(de::test_connection(&mut app, "SQLiteConnection", "shop.db", &[]).is_ok());
    assert!(
        de::test_connection(&mut app, "SQLiteConnection", "missing.db", &[])
            .unwrap_err()
            .contains("unable to open")
    );
    let t = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            let c = app.find_component(root, "Conn").unwrap();
            de::new_transaction(app, s, c).unwrap()
        })
        .unwrap();
    assert_eq!(t, "SQLTransaction1");
    assert_eq!(
        de::users_of(&app, root, conn(&app)),
        (vec!["SQLTransaction1".to_string()], vec!["Q".to_string()])
    );
    let tx = app.find_component(root, "SQLTransaction1").unwrap();
    assert_eq!(
        final_forge::designer::propgrid::ref_candidates(&app, root, tx, "DataBase"),
        ["", "Conn"]
    );
    // Added and wired: one undo step.
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    assert!(app.find_component(root, "SQLTransaction1").is_none());
    assert_eq!(field_names(&app, q(&app), Kind::Params), ["id", "name"]);
    ccl::db::engine::uninstall("test-sql");
}

#[test]
fn dbgrid_options_set_editing_column_pick_list_and_lookup_control_pickers() {
    final_forge::register_languages();
    use final_forge::designer::fields_editor::add_column;
    use final_forge::designer::propgrid::{build_rows, build_rows_at};
    let (mut app, root, surface, dir) = data_form_setup("options");
    let g = app.find_component(root, "Grid").unwrap();
    // Options opens into one check row per member.
    let open: std::collections::HashSet<String> = ["Options".to_string()].into_iter().collect();
    let rows = build_rows(&app, g, false, &open);
    let members: Vec<&str> = rows
        .iter()
        .filter(|r| r.path == "Options" && r.member.is_some())
        .map(|r| r.name.as_str())
        .collect();
    assert!(
        members.contains(&"dgRowSelect") && members.contains(&"dgTitles") && members.len() == 13,
        "{members:?}"
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, g, "Options", "[dgTitles, dgIndicator, dgRowSelect]")
            .unwrap()
    });
    assert!(
        app.get::<ccl::db::DBGrid>(g)
            .unwrap()
            .options()
            .contains(ccl::db::grid::DBGridOption::RowSelect)
    );
    assert!(
        !app.get::<ccl::db::DBGrid>(g)
            .unwrap()
            .options()
            .contains(ccl::db::grid::DBGridOption::Editing)
    );
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    let g = app.find_component(root, "Grid").unwrap();
    assert!(
        app.get::<ccl::db::DBGrid>(g)
            .unwrap()
            .options()
            .contains(ccl::db::grid::DBGridOption::Editing)
    );
    // A column's PickList is a string list (the editor's "..." edits it).
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        add_column(app, s, g).unwrap();
        s.set_property(app, g, "Columns[0].PickList", "Pen\nInk")
            .unwrap();
    });
    assert_eq!(
        data_value(&app, g, "Columns[0].PickList"),
        ccl::reflect::Value::List(vec!["Pen".into(), "Ink".into()])
    );
    let rows = build_rows_at(&app, g, "Columns[0]", false, &Default::default());
    assert_eq!(
        rows.iter()
            .find(|r| r.path == "Columns[0].PickList")
            .map(|r| r.kind),
        Some(Some(ccl::reflect::PropKind::Strings))
    );
    // A lookup combo box's KeyField / ListField: its ListSource's fields.
    let combo = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            let c = s
                .add_component(app, "DBLookupComboBox", Point::new(10, 200))
                .unwrap();
            s.set_property(app, c, "ListSource", "StockSource").unwrap();
            c
        })
        .unwrap();
    assert_eq!(
        final_forge::designer::data_editors::field_candidates(&app, root, combo, "ListField"),
        Some(vec!["id".to_string(), "item".into(), "qty".into()])
    );
    let rows = build_rows(&app, combo, false, &Default::default());
    assert!(
        rows.iter()
            .find(|r| r.path == "KeyField")
            .unwrap()
            .has_drop_down()
    );
    assert!(
        final_forge::designer::propgrid::ref_candidates(&app, root, combo, "ListSource")
            .contains(&"StockSource".to_string())
    );
    let _ = std::fs::remove_dir_all(dir);
}

// ---- editors2: the newer components' design-time editors -----------------------

/// Adds `class` at `(x, y)` of the designed form.
pub(crate) fn e2_add(
    app: &mut App,
    surface: Handle<DesignSurface>,
    class: &str,
    x: i32,
    y: i32,
) -> ComponentId {
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.add_component(app, class, Point::new(x, y))
    })
    .flatten()
    .unwrap_or_else(|| panic!("{class}"))
}

pub(crate) fn e2_verb(
    app: &mut App,
    surface: Handle<DesignSurface>,
    id: ComponentId,
    v: final_forge::designer::editors2::Verb2,
) {
    use final_forge::designer::Verb;
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.execute_verb(app, id, &Verb::Ext(v)))
        .unwrap()
        .unwrap();
}

pub(crate) fn e2_undo(app: &mut App, surface: Handle<DesignSurface>) {
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
}

// ---------------------------------------------------------------------------
// Layout guides while dragging, resizing, placing and nudging
// ---------------------------------------------------------------------------

use final_forge::designer::guides::{Guide, GuideKind};

/// `setup` with the grid off (positions exactly where the guides put
/// them) and two buttons: Button1 at (40, 40), Button2 at (200, 120).
fn guides_setup() -> (
    App,
    ComponentId,
    ComponentId,
    Handle<DesignSurface>,
    ComponentId,
    ComponentId,
) {
    let (mut app, host, root, surface) = setup();
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .snap_to_grid = false;
    let b1 = e2_add(&mut app, surface, "Button", 40, 40);
    let b2 = e2_add(&mut app, surface, "Button", 200, 120);
    (app, host, root, surface, b1, b2)
}

fn guides_of(app: &App, surface: Handle<DesignSurface>) -> Vec<Guide> {
    app.get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .guides()
        .to_vec()
}

fn readout_of(app: &App, surface: Handle<DesignSurface>) -> Option<String> {
    app.get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .readout()
        .map(str::to_string)
}

fn has_line(g: &[Guide], vertical: bool, pos: i32, kind: GuideKind) -> bool {
    g.iter().any(|x| matches!(x, Guide::Line { vertical: v, pos: p, kind: k, .. } if *v == vertical && *p == pos && *k == kind))
}

fn left_of(app: &App, id: ComponentId) -> i32 {
    app.control(id).unwrap().ctl().left()
}

#[test]
fn guides_show_on_every_move_of_a_drag_snap_to_a_siblings_edge_and_go_when_it_ends() {
    final_forge::register_languages();
    let (mut app, host, root, surface, b1, b2) = guides_setup();
    let none = ShiftState::empty();
    // Grab Button2 and bring its left edge 3 px right of Button1's.
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(210, 130)),
    );
    app.mouse_move(
        host,
        none,
        host_point(&app, host, surface, Point::new(53, 130)),
    );
    assert_eq!(left_of(&app, b2), 40, "snapped to Button1's left edge");
    let g = guides_of(&app, surface);
    assert!(has_line(&g, true, 40, GuideKind::Edge), "{g:?}");
    assert_eq!(readout_of(&app, surface).as_deref(), Some("40, 120"));
    // The guides are overlay marks above everything, in their color.
    let edge = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .guide_options
        .colors
        .edge;
    let marks = app.control(surface.id()).unwrap().overlay_marks(&app);
    assert!(
        marks
            .iter()
            .any(|m| m.color == edge && m.rect.left == 40 && m.rect.width() == 1),
        "{marks:?}"
    );
    // The next move replaces them (nothing stale), with the distances.
    app.mouse_move(
        host,
        none,
        host_point(&app, host, surface, Point::new(300, 250)),
    );
    let g = guides_of(&app, surface);
    assert!(!has_line(&g, true, 40, GuideKind::Edge), "{g:?}");
    assert!(
        g.iter().any(|x| matches!(
            x,
            Guide::Measure {
                kind: GuideKind::Distance,
                ..
            }
        )),
        "{g:?}"
    );
    assert!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .is_dragging()
    );
    // Released: no guides, no readout, no marks of theirs.
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(300, 250)),
    );
    assert!(guides_of(&app, surface).is_empty());
    assert_eq!(readout_of(&app, surface), None);
    let readout = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .guide_options
        .colors
        .readout;
    let marks = app.control(surface.id()).unwrap().overlay_marks(&app);
    assert!(!marks.iter().any(|m| m.color == readout), "{marks:?}");
    let _ = (root, b1);
}

#[test]
fn alt_drags_freely_and_a_cancelled_drag_takes_its_guides_with_it() {
    final_forge::register_languages();
    let (mut app, host, _root, surface, _b1, b2) = guides_setup();
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .snap_to_grid = true;
    let alt = ShiftState::of(&[ShiftKey::Alt]);
    app.mouse_down(
        host,
        MouseButton::Left,
        ShiftState::empty(),
        host_point(&app, host, surface, Point::new(210, 130)),
    );
    app.mouse_move(
        host,
        alt,
        host_point(&app, host, surface, Point::new(53, 133)),
    );
    assert_eq!(
        app.control(b2).unwrap().ctl().bounds().top_left(),
        Point::new(43, 123),
        "neither guides nor grid"
    );
    // Escape puts it back and the guides go.
    app.set_focus(surface.id());
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    assert_eq!(
        app.control(b2).unwrap().ctl().bounds().top_left(),
        Point::new(200, 120)
    );
    assert!(guides_of(&app, surface).is_empty());
    assert_eq!(readout_of(&app, surface), None);
}

#[test]
fn a_multi_selection_snaps_and_shows_guides_as_one_box() {
    final_forge::register_languages();
    let (mut app, host, _root, surface, _b1, b2) = guides_setup();
    let b3 = e2_add(&mut app, surface, "Button", 230, 170);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select(app, vec![b2, b3]));
    let none = ShiftState::empty();
    // The box (200..305) moved so its left is at 43: it snaps to 40.
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(210, 130)),
    );
    app.mouse_move(
        host,
        none,
        host_point(&app, host, surface, Point::new(53, 130)),
    );
    assert_eq!(left_of(&app, b2), 40);
    assert_eq!(left_of(&app, b3), 70, "moved with it");
    let g = guides_of(&app, surface);
    assert!(has_line(&g, true, 40, GuideKind::Edge), "{g:?}");
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(53, 130)),
    );
}

#[test]
fn resizing_matches_a_siblings_width_and_shows_the_size() {
    final_forge::register_languages();
    let (mut app, host, root, surface, b1, b2) = guides_setup();
    app.control_mut(b2)
        .unwrap()
        .ctl_mut()
        .set_bounds(200, 120, 60, 25);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, b2));
    let none = ShiftState::empty();
    // The right handle (260, 132) dragged to 273: 73 wide, 2 short of Button1's 75.
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(260, 132)),
    );
    app.mouse_move(
        host,
        none,
        host_point(&app, host, surface, Point::new(273, 132)),
    );
    assert_eq!(app.control(b2).unwrap().ctl().width(), 75);
    let g = guides_of(&app, surface);
    let r1 = bounds_in_root(&app, root, b1);
    assert!(
        g.contains(&Guide::Size {
            rect: r1,
            horizontal: true
        }),
        "{g:?}"
    );
    assert_eq!(readout_of(&app, surface).as_deref(), Some("75 x 25"));
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(273, 132)),
    );
    assert!(guides_of(&app, surface).is_empty());
    assert_eq!(
        app.control(b2).unwrap().ctl().bounds(),
        Rect::bounds(200, 120, 75, 25)
    );
}

#[test]
fn an_edit_snaps_to_a_labels_text_baseline() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = setup();
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .snap_to_grid = false;
    let label = e2_add(&mut app, surface, "Label", 16, 48);
    let edit = e2_add(&mut app, surface, "Edit", 150, 150);
    let lb = final_forge::designer::guides::baseline_of(&app, label)
        .expect("a label has a baseline")
        + bounds_in_root(&app, root, label).top;
    let eb =
        final_forge::designer::guides::baseline_of(&app, edit).expect("an edit has a baseline");
    // Its baseline one pixel below the label's.
    let top = lb - eb + 1;
    let none = ShiftState::empty();
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(160, 155)),
    );
    app.mouse_move(
        host,
        none,
        host_point(&app, host, surface, Point::new(160, 155 + top - 150)),
    );
    let et = bounds_in_root(&app, root, edit).top;
    assert_eq!(et + eb, lb, "baselines lined up");
    let g = guides_of(&app, surface);
    assert!(has_line(&g, false, lb, GuideKind::Baseline), "{g:?}");
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(160, 155 + top - 150)),
    );
}

#[test]
fn guides_in_a_nested_panel_use_its_client_area_and_padding() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = setup();
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .snap_to_grid = false;
    let panel = e2_add(&mut app, surface, "Panel", 100, 100);
    app.control_mut(panel)
        .unwrap()
        .ctl_mut()
        .set_bounds(100, 100, 220, 150);
    app.sync();
    let pr = final_forge::designer::client_in_root(&app, root, panel);
    let button = e2_add(&mut app, surface, "Button", pr.left + 60, pr.top + 60);
    assert_eq!(app.control(button).unwrap().ctl().parent(), Some(panel));
    let b = bounds_in_root(&app, root, button);
    let none = ShiftState::empty();
    // Its left 10 px inside the panel: the 8 px padding.
    let from = Point::new(b.left + 5, b.top + 5);
    let to = Point::new(from.x - (b.left - (pr.left + 10)), from.y);
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, from),
    );
    app.mouse_move(host, none, host_point(&app, host, surface, to));
    assert_eq!(bounds_in_root(&app, root, button).left, pr.left + 8);
    assert_eq!(
        app.control(button).unwrap().ctl().left(),
        8,
        "in the panel's coordinates"
    );
    let g = guides_of(&app, surface);
    assert!(g.iter().any(|x| matches!(x, Guide::Measure { horizontal: true, a, b, kind: GuideKind::Padding, .. } if *a == pr.left && *b == pr.left + 8)), "{g:?}");
    // Every guide stays inside the panel.
    for x in &g {
        if let Guide::Line {
            vertical,
            pos,
            a,
            b,
            ..
        } = *x
        {
            let (along, across) = if vertical {
                ((pr.top, pr.bottom), (pr.left, pr.right))
            } else {
                ((pr.left, pr.right), (pr.top, pr.bottom))
            };
            assert!(
                pos >= across.0 && pos < across.1 && a >= along.0 && b < along.1,
                "{x:?} outside {pr:?}"
            );
        }
    }
    // Drawn inside the panel only.
    let marks = app.control(surface.id()).unwrap().overlay_marks(&app);
    let colors = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .guide_options
        .colors;
    for m in marks.iter().filter(|m| m.color == colors.spacing) {
        assert!(m.rect.intersect(&pr) == m.rect, "{m:?} outside {pr:?}");
    }
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, to),
    );
}

#[test]
fn equal_gaps_in_a_row_snap_while_dragging() {
    final_forge::register_languages();
    let (mut app, host, _root, surface, b1, b2) = guides_setup();
    // Button1 at 40..115 and Button2 at 135..210 in one row: 20 apart.
    app.control_mut(b2)
        .unwrap()
        .ctl_mut()
        .set_bounds(135, 40, 75, 25);
    let b3 = e2_add(&mut app, surface, "Button", 300, 40);
    let none = ShiftState::empty();
    // Button3 to 233: a gap of 23, snapped to 20.
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(310, 50)),
    );
    app.mouse_move(
        host,
        none,
        host_point(&app, host, surface, Point::new(243, 50)),
    );
    assert_eq!(left_of(&app, b3), 230);
    let g = guides_of(&app, surface);
    let equal = g
        .iter()
        .filter(|x| {
            matches!(
                x,
                Guide::Measure {
                    kind: GuideKind::EqualGap,
                    ..
                }
            )
        })
        .count();
    assert!(equal >= 2, "this gap and the other one: {g:?}");
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(243, 50)),
    );
    let _ = b1;
}

#[test]
fn palette_drops_and_clicks_land_where_the_guides_show() {
    final_forge::register_languages();
    let (mut app, host, root, surface, _b1, _b2) = guides_setup();
    // Dragged from the palette over the form: the outline lines up with Button1.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_drop_preview(app, Some(("Button", Point::new(43, 200))))
    });
    let (r, ok) = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .drop_preview()
        .unwrap();
    assert!(ok);
    assert_eq!(r.left, 40);
    assert!(has_line(
        &guides_of(&app, surface),
        true,
        40,
        GuideKind::Edge
    ));
    // Dropped: it goes there; the guides go.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_drop_preview(app, None));
    assert!(guides_of(&app, surface).is_empty());
    let id = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component_guided(app, "Button", Point::new(43, 200))
        })
        .flatten()
        .unwrap();
    assert_eq!(bounds_in_root(&app, root, id).left, 40);
    // A palette click (pending class) lines up the same way.
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .pending_class = Some("Button".into());
    app.mouse_down(
        host,
        MouseButton::Left,
        ShiftState::empty(),
        host_point(&app, host, surface, Point::new(42, 250)),
    );
    assert!(
        has_line(&guides_of(&app, surface), true, 40, GuideKind::Edge),
        "shown while the button is down"
    );
    app.mouse_up(
        host,
        MouseButton::Left,
        ShiftState::empty(),
        host_point(&app, host, surface, Point::new(42, 250)),
    );
    let id = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .selected()
        .unwrap();
    assert_eq!(bounds_in_root(&app, root, id).left, 40);
    assert!(guides_of(&app, surface).is_empty());
}

#[test]
fn drawing_a_new_control_matches_a_siblings_size() {
    final_forge::register_languages();
    let (mut app, host, root, surface, _b1, _b2) = guides_setup();
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .pending_class = Some("Button".into());
    let none = ShiftState::empty();
    // Drawn from (60, 200) to 73 x 23: Button1's 75 x 25.
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(60, 200)),
    );
    app.mouse_move(
        host,
        none,
        host_point(&app, host, surface, Point::new(133, 223)),
    );
    assert_eq!(readout_of(&app, surface).as_deref(), Some("75 x 25"));
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(133, 223)),
    );
    let id = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .selected()
        .unwrap();
    assert_eq!(
        bounds_in_root(&app, root, id),
        Rect::bounds(60, 200, 75, 25)
    );
}

#[test]
fn a_keyboard_nudge_shows_the_guides_until_the_key_is_let_go() {
    final_forge::register_languages();
    let (mut app, _host, _root, surface, _b1, b2) = guides_setup();
    app.control_mut(b2)
        .unwrap()
        .ctl_mut()
        .set_bounds(41, 120, 75, 25);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, b2));
    app.set_focus(surface.id());
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    app.key_down(VirtualKey::LEFT, ctrl);
    assert_eq!(left_of(&app, b2), 40);
    assert!(has_line(
        &guides_of(&app, surface),
        true,
        40,
        GuideKind::Edge
    ));
    assert_eq!(readout_of(&app, surface).as_deref(), Some("40, 120"));
    app.key_up(VirtualKey::LEFT, ctrl);
    assert!(guides_of(&app, surface).is_empty());
    assert_eq!(readout_of(&app, surface), None);
}

#[test]
fn non_visual_boxes_line_up_with_each_other() {
    final_forge::register_languages();
    let (mut app, host, _root, surface) = setup();
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .snap_to_grid = false;
    let t1 = e2_add(&mut app, surface, "Timer", 40, 200);
    let t2 = e2_add(&mut app, surface, "Timer", 150, 100);
    let none = ShiftState::empty();
    app.mouse_down(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(155, 105)),
    );
    app.mouse_move(
        host,
        none,
        host_point(&app, host, surface, Point::new(158, 203)),
    );
    let p = app.get_dyn(t2).unwrap().base().design_position();
    assert_eq!(p.y, 200, "lined up with the other timer");
    assert!(has_line(
        &guides_of(&app, surface),
        false,
        200,
        GuideKind::Edge
    ));
    app.mouse_up(
        host,
        MouseButton::Left,
        none,
        host_point(&app, host, surface, Point::new(158, 203)),
    );
    assert!(guides_of(&app, surface).is_empty());
    let _ = t1;
}

#[test]
fn guide_options_are_saved_and_read_back() {
    final_forge::register_languages();
    use final_forge::designer::ide::Settings;
    let dir = std::env::temp_dir().join(format!("rs-guides-{}", std::process::id()));
    let file = dir.join("settings.ini");
    let mut s = Settings::default();
    s.designer.baselines = false;
    s.designer.distances = false;
    s.designer.spacing = 6;
    s.designer.padding = 12;
    s.designer.snap_distance = 4;
    s.designer.guide_colors = "Classic".into();
    s.save(&file).unwrap();
    let back = Settings::load(&file);
    assert_eq!(back.designer, s.designer);
    let o = back.designer.guide_options();
    assert_eq!(
        (
            o.spacing,
            o.padding,
            o.snap_distance,
            o.baselines,
            o.show_distances
        ),
        (6, 12, 4, false, false)
    );
    assert_eq!(
        o.colors,
        final_forge::designer::guides::GuideColors::scheme("Classic")
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A stand-in for the Charts package's `Chart` (the package is loaded as a library by the IDE, not linked):
/// the same `Series` collection of titled, typed series with `Values` lines.
mod chart_stub {
    use ccl::collection::{Collection, CollectionItem};
    use ccl::controls::{Control, ControlBase, PaintInfo};
    use ccl::graphics::Canvas;
    use ccl::prelude::*;

    ccl::ccl_enum! {
        #[derive(Default)]
        pub enum StubKind {
            #[default]
            Line => "skLine",
            Bar => "skBar",
            Pie => "skPie",
        }
    }

    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct StubSeries {
        pub title: String,
        pub kind: StubKind,
        pub values: Vec<String>,
    }
    impl CollectionItem for StubSeries {}
    ccl::published! {
        impl StubSeries {
            Title: Str (title);
            Kind: Ident (kind);
            Values: Strings { get(s) s.values.clone(); set(s, v) s.values = v; }
        }
    }

    #[derive(Debug)]
    pub struct Chart {
        ctl: ControlBase,
        series: Collection<StubSeries>,
        left_title: String,
    }
    impl Default for Chart {
        fn default() -> Self {
            Chart {
                ctl: ControlBase::with_size(300, 200),
                series: Collection::new(),
                left_title: String::new(),
            }
        }
    }
    ccl::impl_component!(Chart, class = "Chart", control = ctl);
    impl Component for Chart {}
    impl Control for Chart {
        fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
            c.fill_rect(info.client, info.color);
        }
    }
    ccl::published! {
        impl Chart {
            @base ctl;
            LeftAxisTitle: Str { get(s) s.left_title.clone(); set(s, v) s.left_title = v; }
            Series: Collection (series);
        }
    }
}

/// DESIGN-03: deleting a menu with the Delete key takes its items too.
#[test]
fn deleting_a_menu_takes_its_items() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let src = "object Form1: Form\n  Menu = MainMenu1\n  object MainMenu1: MainMenu\n    object FileMenu: MenuItem\n      object OpenItem: MenuItem\n      end\n    end\n  end\nend\n";
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, src))
        .unwrap()
        .unwrap();
    let menu = app.find_component(root, "MainMenu1").unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.select_one(app, menu);
        s.delete_selection(app);
    });
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(!text.contains("MenuItem"), "{text}");
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    let text = app.get::<DesignSurface>(surface).unwrap().snapshot(&app);
    assert!(
        text.contains("MainMenu1") && text.contains("FileMenu") && text.contains("OpenItem"),
        "{text}"
    );
}

/// DESIGN-05: a held arrow key is one undo step.
#[test]
fn held_arrow_keys_are_one_undo_step() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let b = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Button", Point::new(16, 16))
        })
        .flatten()
        .unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, b));
    app.set_focus(surface.id());
    let left = app.control(b).unwrap().ctl().left();
    let steps = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .undo
        .len();
    for _ in 0..10 {
        app.key_down(VirtualKey::RIGHT, ShiftState::of(&[ShiftKey::Ctrl]));
    }
    app.key_up(VirtualKey::RIGHT, ShiftState::of(&[ShiftKey::Ctrl]));
    assert_eq!(app.control(b).unwrap().ctl().left(), left + 10);
    assert_eq!(
        app.get::<DesignSurface>(surface)
            .unwrap()
            .designer
            .undo
            .len(),
        steps + 1
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app));
    let b = app.find_component(root, "Button1").unwrap();
    assert_eq!(app.control(b).unwrap().ctl().left(), left);
}

/// DESIGN-14: previewing twice keeps one preview form.
#[test]
fn previewing_twice_keeps_one_preview_form() {
    final_forge::register_languages();
    let (mut app, _host, _root, surface) = setup();
    for _ in 0..2 {
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.preview(app));
    }
    let n = app
        .registry
        .all_of::<Form>()
        .into_iter()
        .filter(|h| {
            app.get_dyn(h.id())
                .is_some_and(|c| c.name() == "Form1_preview")
        })
        .count();
    assert_eq!(n, 1);
}

/// DESIGN-15: Lock Controls stops the alignment commands too.
#[test]
fn locked_controls_are_not_aligned() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let mut ids = Vec::new();
    for (x, y) in [(16, 16), (120, 40)] {
        ids.push(
            app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                s.add_component(app, "Button", Point::new(x, y))
            })
            .flatten()
            .unwrap(),
        );
    }
    let before: Vec<i32> = ids
        .iter()
        .map(|i| app.control(*i).unwrap().ctl().left())
        .collect();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.designer.locked = true;
        s.select(app, ids.clone());
        s.align(app, AlignCommand::Lefts);
    });
    let after: Vec<i32> = ids
        .iter()
        .map(|i| app.control(*i).unwrap().ctl().left())
        .collect();
    assert_eq!(before, after);
    let err = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .designer
        .last_error
        .clone();
    assert!(err.is_some_and(|e| e.contains("locked")));
    let _ = root;
}

/// DESIGN-12: names equal to the form's, or reserved form-file words, are refused everywhere.
#[test]
fn a_component_cannot_take_the_forms_name_or_a_reserved_word() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let b = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Button", Point::new(16, 16))
        })
        .flatten()
        .unwrap();
    for bad in ["Form1", "end", "Item", "NIL"] {
        let r = app
            .with_taken_as::<DesignSurface, _>(surface, |app, s| {
                s.set_property(app, b, "Name", bad)
            })
            .unwrap();
        assert!(r.is_err(), "{bad}");
    }
    let c = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.add_component(app, "Button", Point::new(16, 60))
        })
        .flatten()
        .unwrap();
    let r = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.set_property_all(app, &[b, c], "Name", "Same")
        })
        .unwrap();
    assert!(r.is_err());
    assert!(app.find_component(root, "Same").is_none());
}

/// DESIGN-22: a name for a new component is found even when the root is gone.
#[test]
fn a_unique_name_is_found_for_a_destroyed_root() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    app.destroy(root);
    let name = app
        .get::<DesignSurface>(surface)
        .unwrap()
        .unique_name(&app, "Button");
    assert_eq!(name, "Button1");
}

/// DESIGN-28: a form the designer lost cannot be saved over the user's file.
#[test]
fn a_broken_form_is_not_saved() {
    final_forge::register_languages();
    let (mut app, _host, _root, surface) = setup();
    let path = std::env::temp_dir().join(format!("ff-broken-{}.rfm", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let r = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.designer.broken = true;
            s.save_to_file(app, &path.to_string_lossy())
        })
        .unwrap();
    assert!(r.is_err());
    assert!(!path.exists());
}

/// DESIGN-20: indented form text pastes like copied components.
#[test]
fn indented_form_text_pastes_like_copied_components() {
    final_forge::register_languages();
    let (mut app, _host, root, surface) = setup();
    let ids = app
        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.paste(
                app,
                "    object Button9: Button\n      Left = 8\n      Top = 8\n    end\n",
            )
        })
        .unwrap()
        .unwrap();
    assert_eq!(ids.len(), 1);
    let g = app.get::<DesignSurface>(surface).unwrap().designer.grid;
    let c = app.control(ids[0]).unwrap().ctl();
    assert_eq!((c.left(), c.top()), (8 + g.cx.max(8), 8 + g.cy.max(8)));
    let _ = root;
}
