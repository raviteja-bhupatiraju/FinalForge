use super::*;
use ccl::comctrls::ToolButton;
use ccl::graphview::GraphView;
use ccl::grids::StringGrid;
use ccl::stdctrls::{Button, ComboBox, Edit, Label};

fn visual_message(app: &App, ide: Handle<Ide>) -> String {
    app[app.find::<Label>(ide.id(), "DebugVisualStatus").unwrap()]
        .caption()
        .to_string()
}

fn visual_ready(app: &App, ide: Handle<Ide>) -> bool {
    visual_message(app, ide).contains(" | rows ")
}

fn descendant_button(app: &App, parent: ComponentId, caption: &str) -> Option<ComponentId> {
    if app
        .get::<ToolButton>(parent)
        .is_some_and(|b| b.caption() == caption)
    {
        return Some(parent);
    }
    app.control(parent)?
        .ctl()
        .children()
        .iter()
        .find_map(|id| descendant_button(app, *id, caption))
}

#[test]
fn visualizer_loads_record_cells_and_clears_on_resume_and_errors() {
    let (mut app, ide, dir) = paused_visualizer("visualizers");
    let expression = app.find::<Edit>(ide.id(), "DebugVisualExpression").unwrap();
    exec(&mut app, ide, dbg::SHOW_VISUAL);
    assert_eq!(app.focused(), Some(expression.id()));
    let load = app.find::<Button>(ide.id(), "DebugVisualLoad").unwrap();
    let grid = app
        .find::<StringGrid>(ide.id(), "DebugVisualTable")
        .unwrap();
    app[expression].set_text("records");
    app.click(load);
    wait_for(&mut app, ide, 5, "record cells", |_, app| {
        visual_ready(app, ide)
    });
    assert_eq!(app[grid].row_count(), 3);
    assert_eq!(app[grid].cell(2, 0), "name");
    assert_eq!(app[grid].cell(3, 0), "score");
    assert_eq!(app[grid].cell(2, 1), "record-0");
    assert_eq!(app[grid].cell(3, 2), "11");
    let mode = app.find::<ComboBox>(ide.id(), "DebugVisualMode").unwrap();
    let graph = app.find::<GraphView>(ide.id(), "DebugVisualGraph").unwrap();
    let column = app.find::<ComboBox>(ide.id(), "DebugVisualColumn").unwrap();
    app.dispatch(mode.id(), Message::NativeSelectionChanged(1));
    assert_eq!(app[column].text(), "score");
    app.dispatch(column.id(), Message::NativeSelectionChanged(2));
    app.dispatch(mode.id(), Message::NativeSelectionChanged(2));
    app.pump(2);
    assert_eq!(app[column].text(), "name");
    assert_eq!(app[graph].nodes().count(), 3);
    assert_eq!(app[graph].nodes().get(1).unwrap().rows.len(), 2);
    app.dispatch(mode.id(), Message::NativeSelectionChanged(0));
    app[expression].set_text("large");
    app.click(load);
    wait_for(&mut app, ide, 5, "bounded large table", |_, app| {
        visual_ready(app, ide)
    });
    assert_eq!(app[grid].row_count(), 129);
    assert_eq!(app[grid].cell(0, 1), "[0]");
    assert_eq!(app[grid].cell(0, 128), "[127]");
    let sheet = app[ide].page(dbg::PAGE_VISUAL).unwrap();
    let next = descendant_button(&app, sheet.id(), "Next").unwrap();
    app.click(next);
    wait_for(&mut app, ide, 5, "next page", |_, app| {
        visual_ready(app, ide)
    });
    assert_eq!(app[grid].cell(0, 1), "[128]");
    assert_eq!(app[grid].cell(0, 128), "[255]");
    app[expression].set_text("pixels");
    app.click(load);
    wait_for(&mut app, ide, 5, "pixel bytes", |_, app| {
        visual_ready(app, ide)
    });
    app.dispatch(mode.id(), Message::NativeSelectionChanged(3));
    let render = app.find::<Button>(ide.id(), "DebugVisualRender").unwrap();
    let width = app.find::<Edit>(ide.id(), "DebugVisualWidth").unwrap();
    app[width].set_text("0");
    app.click(render);
    assert!(!visual_ready(&app, ide));
    assert!(visual_message(&app, ide).contains("dimensions"));
    app[width].set_text("16");
    app.click(render);
    wait_for(&mut app, ide, 5, "rendered pixels", |_, app| {
        visual_ready(app, ide) && visual_message(app, ide).contains("256 loaded")
    });
    app.dispatch(mode.id(), Message::NativeSelectionChanged(0));
    wait_for(&mut app, ide, 5, "table after image", |_, app| {
        visual_ready(app, ide)
    });
    assert_eq!(app[grid].row_count(), 129);
    app[expression].set_text("nope");
    app.click(load);
    wait_for(&mut app, ide, 5, "expression error", |_, app| {
        visual_message(app, ide).contains("nope")
    });
    assert_eq!(app[grid].row_count(), 1);
    assert!(!visual_ready(&app, ide));
    app[expression].set_text("records");
    app.click(load);
    wait_for(&mut app, ide, 5, "records reloaded", |_, app| {
        visual_ready(app, ide)
    });
    app[expression].set_text("large");
    app.click(load);
    exec(&mut app, ide, dbg::CONTINUE);
    assert_eq!(app[grid].row_count(), 1);
    assert!(!visual_ready(&app, ide));
    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 5, "session ended", |f, _| {
        f.phase == Phase::Idle
    });
    assert_eq!(app[grid].row_count(), 1);
    debug::set_client_factory(None);
    std::fs::remove_dir_all(dir).unwrap();
}

fn paused_visualizer(name: &str) -> (App, Handle<Ide>, PathBuf) {
    final_forge::register_languages();
    debug::set_client_factory(Some(|_, notify| fake::client(notify)));
    let (mut app, ide) = ide();
    let dir = project(name);
    let main = dir.join("src/main.rs");
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        assert!(i.open_project_dir(app, &dir));
        assert!(i.open_file(app, &main, Some(TextPos::new(1, 4))));
    });
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &main, 1);
        f.launch_program(
            ide,
            app,
            Path::new("fake-program"),
            &dir,
            final_forge::lang::rust(),
            None,
        );
    });
    wait_for(&mut app, ide, 5, "paused frame", |f, _| {
        f.phase == Phase::Paused && !f.frames.is_empty()
    });
    (app, ide, dir)
}

fn finish_visualizer(mut app: App, ide: Handle<Ide>, dir: PathBuf) {
    exec(&mut app, ide, dbg::STOP);
    wait_for(&mut app, ide, 5, "session ended", |f, _| {
        f.phase == Phase::Idle
    });
    debug::set_client_factory(None);
    std::fs::remove_dir_all(dir).unwrap();
}

fn descendant<T: Component>(app: &App, parent: ComponentId) -> Option<Handle<T>> {
    if app.get::<T>(parent).is_some() {
        return Some(Handle::from_id(parent));
    }
    app.control(parent)?
        .ctl()
        .children()
        .iter()
        .find_map(|id| descendant::<T>(app, *id))
}

#[test]
fn visualizer_image_zoom_scrolls_to_last_pixel_and_fit_resets_range() {
    use ccl::extctrls::PaintBox;
    use ccl::forms::ScrollBox;

    let (mut app, ide, dir) = paused_visualizer("visualimagescroll");
    app[ide].form.ctl.set_size(1400, 920);
    let pane = app[ide].messages_pane.unwrap();
    app[pane].ctl.set_height(260);
    with(&mut app, ide, |f, ide, app| {
        f.visualize_expression(ide, app, "pixels")
    });
    wait_for(&mut app, ide, 5, "pixel values", |_, app| {
        visual_ready(app, ide)
    });
    let mode = app.find::<ComboBox>(ide.id(), "DebugVisualMode").unwrap();
    app.dispatch(mode.id(), Message::NativeSelectionChanged(3));
    let render = app.find::<Button>(ide.id(), "DebugVisualRender").unwrap();
    app.click(render);
    wait_for(&mut app, ide, 5, "rendered pixels", |_, app| {
        visual_ready(app, ide)
    });
    let sheet = app[ide].page(dbg::PAGE_VISUAL).unwrap();
    let scroll = descendant::<ScrollBox>(&app, sheet.id()).unwrap();
    let image = descendant::<PaintBox>(&app, scroll.id()).unwrap();
    let zoom = app.find::<ComboBox>(ide.id(), "DebugVisualZoom").unwrap();
    app.dispatch(zoom.id(), Message::NativeSelectionChanged(5));
    app.sync();
    assert_eq!(
        app[scroll].range().cy,
        256,
        "zoom must immediately expose the full image height"
    );
    assert!(app[scroll].bars().1);
    for _ in 0..12 {
        app.dispatch(
            image.id(),
            Message::MouseWheel(MouseWheelArgs {
                delta: -120,
                shift: ShiftState::empty(),
                pos: Point::new(5, 5),
                handled: false,
            }),
        );
    }
    app.sync();
    assert_eq!(app[scroll].position().y + app[scroll].viewport().cy, 256);
    let bottom_pixel = app.client_to_form(image.id(), Point::new(0, 255));
    let viewport_top = app.client_to_form(scroll.id(), app[scroll].position());
    assert!(
        bottom_pixel.y >= viewport_top.y
            && bottom_pixel.y <= viewport_top.y + app[scroll].viewport().cy
    );
    app.dispatch(zoom.id(), Message::NativeSelectionChanged(0));
    app.sync();
    assert_eq!(app[scroll].position().y, 0);
    assert!(!app[scroll].bars().1);
    finish_visualizer(app, ide, dir);
}

mod lifecycle;
mod snapshots;
