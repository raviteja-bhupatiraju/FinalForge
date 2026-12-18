//! Experiment: which controls take the Material look.
use ccl::chip::Chip;
use ccl::comctrls::TrackBar;
use ccl::prelude::*;
use ccl::styles::{Style, StyleManager};
use ccl::toggleswitch::ToggleSwitch;
use ccl::widgetsets::skia::SkiaWidgetset;

fn add<T: Component + Control + Default + 'static>(
    app: &mut App,
    parent: ComponentId,
    name: &str,
    align: Align,
    h: i32,
) -> Handle<T> {
    let hnd = app.create_named::<T>(Some(parent), name);
    app.set_parent(hnd.id(), Some(parent));
    let c = app.control_mut(hnd).unwrap().ctl_mut();
    c.set_align(align);
    c.set_height(h);
    hnd
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let file = args.first().cloned().unwrap_or("look.png".into());
    let ws = SkiaWidgetset::scripted(
        1080,
        2400,
        2.625,
        ["wait 20".to_string(), format!("shot {file}"), "quit".into()],
    );
    let mut app = App::new(Box::new(ws));
    let st = Style::parse(include_str!(
        "../src/widgetsets/skia/material/material-light.ccls"
    ))
    .unwrap();
    StyleManager::register_style(st);
    StyleManager::set_style(&mut app, "Material Light");
    ccl::styles::tokens::set_chrome(true);
    ccl::styles::tokens::set_density(&mut app, ccl::styles::tokens::Density::Comfortable);
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().ctl_mut().set_size(360, 640);
    let b = add::<Button>(&mut app, me, "B", Align::Top, 48);
    app.get_mut::<Button>(b).unwrap().set_caption("Button");
    let e = add::<Edit>(&mut app, me, "E", Align::Top, 48);
    app.get_mut::<Edit>(e).unwrap().set_text("Edit text");
    let c = add::<CheckBox>(&mut app, me, "C", Align::Top, 36);
    app.get_mut::<CheckBox>(c).unwrap().set_caption("Check box");
    app.get_mut::<CheckBox>(c).unwrap().set_checked(true);
    let r = add::<RadioButton>(&mut app, me, "R", Align::Top, 36);
    app.get_mut::<RadioButton>(r).unwrap().set_caption("Radio");
    let t = add::<ToggleSwitch>(&mut app, me, "T", Align::Top, 36);
    app.get_mut::<ToggleSwitch>(t)
        .unwrap()
        .set_caption("Switch");
    let p = add::<ProgressBar>(&mut app, me, "P", Align::Top, 16);
    app.get_mut::<ProgressBar>(p).unwrap().set_position(60);
    let tr = add::<TrackBar>(&mut app, me, "TB", Align::Top, 40);
    let cb = add::<ComboBox>(&mut app, me, "CB", Align::Top, 48);
    app.get_mut::<ComboBox>(cb)
        .unwrap()
        .items_mut()
        .add("Combo");
    app.get_mut::<ComboBox>(cb).unwrap().set_item_index(0);
    let chip = add::<Chip>(&mut app, me, "Chip", Align::Top, 36);
    app.get_mut::<Chip>(chip).unwrap().set_caption("Chip");
    let gb = add::<GroupBox>(&mut app, me, "GB", Align::Top, 60);
    app.get_mut::<GroupBox>(gb).unwrap().set_caption("Group");
    let lb = add::<ListBox>(&mut app, me, "LB", Align::Client, 0);
    for i in 0..5 {
        app.get_mut::<ListBox>(lb)
            .unwrap()
            .items_mut()
            .add(format!("Item {i}"));
    }
    let _ = tr;
    app.set_main_form(Some(me));
    app.run();
}
