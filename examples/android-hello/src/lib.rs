//! CCL on Android, spike: builds a form with the text widgetset, renders it
//! to a string and logs it (tag "ccl-hello"); the Activity just idles.
use android_activity::{AndroidApp, MainEvent, PollEvent};
use ccl::prelude::*;
use ccl::widgetsets::text::{TextWidgetset, render_form};

#[derive(Default)]
struct HelloForm {
    form: FormBase,
}
impl_component!(HelloForm, class = "HelloForm", form = form);
published! { impl HelloForm { @base form; } }
impl Control for HelloForm {}
impl FormControl for HelloForm {}
impl Component for HelloForm {
    fn after_construction(&mut self, app: &mut App) {
        let me = self.id();
        self.set_caption("Hello from CCL on Android");
        self.set_size(40 * 8, 6 * 16);
        let label = app.create_named::<Label>(Some(me), "Prompt");
        app.set_parent(label.id(), Some(me));
        app[label].set_caption("CCL core runs on aarch64-linux-android");
        app[label].set_position(16, 32);
        let b = app.create_named::<Button>(Some(me), "Ok");
        app.set_parent(b.id(), Some(me));
        app[b].set_caption("OK");
        app[b].set_bounds(16, 56, 80, 32);
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("ccl-hello"),
    );
    let mut ccl_app = App::new(Box::new(TextWidgetset::scripted(["quit"]).silent()));
    let form = ccl_app.create_form::<HelloForm>();
    for line in render_form(&ccl_app, form.id(), Size::new(8, 16)).lines() {
        log::info!("{line}");
    }
    log::info!("ccl text widgetset rendered on Android");
    let mut quit = false;
    while !quit {
        app.poll_events(Some(std::time::Duration::from_millis(500)), |ev| {
            if let PollEvent::Main(MainEvent::Destroy) = ev {
                quit = true;
            }
        });
    }
}
