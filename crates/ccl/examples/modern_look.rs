//! Modern window chrome on a real window: a Mica (or Acrylic) backdrop
//! behind the form, a dark or light title bar, rounded corners and an
//! accent-colored frame (Windows 11).
//!
//!     cargo run --example modern_look                    (Mica, the desktop's light/dark)
//!     cargo run --example modern_look -- acrylic dark    (Acrylic, dark)
//!     cargo run --example modern_look -- none            (no backdrop, for comparison)
//!
//! `shot <file>` writes the client area's pixels as the program hands
//! them to the DWM, alpha included (`<file>`: width, height, then BGRA
//! rows), and quits; the window stays cloaked (never on the screen).

use ccl::forms::{Backdrop, TitleBarTheme, WindowCorners};
use ccl::prelude::*;

#[derive(Default)]
struct LookForm {
    form: FormBase,
}

impl_component!(LookForm, class = "LookForm", form = form);
published! { impl LookForm { @base form; } }
impl Control for LookForm {}
impl FormControl for LookForm {}
impl Component for LookForm {}

fn add<T: Control + Default>(
    app: &mut App,
    parent: ComponentId,
    name: &str,
    r: (i32, i32, i32, i32),
) -> Handle<T> {
    let h = app.create_named::<T>(Some(parent), name);
    app.set_parent(h.id(), Some(parent));
    app.control_mut(h.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(r.0, r.1, r.2, r.3);
    h
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |s: &str| args.iter().any(|a| a == s);
    let shot = args
        .iter()
        .position(|a| a == "shot")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let backdrop = if has("none") {
        Backdrop::None
    } else if has("acrylic") {
        Backdrop::Acrylic
    } else if has("micaalt") {
        Backdrop::MicaAlt
    } else {
        Backdrop::Mica
    };
    let mut app = App::new(ccl::widgetsets::default_widgetset(Vec::new()));
    app.title = "modern_look".into();
    if has("dark") {
        app.register_style(ccl::styles::builtin_dark());
        app.set_style("System Dark");
    } else if !has("light") {
        app.set_style(ccl::styles::SYSTEM);
    }
    let f = app.create_form::<LookForm>();
    let me = f.id();
    {
        let fb = app.get_mut::<LookForm>(me).unwrap().form_mut();
        fb.set_caption("Modern look");
        fb.set_bounds(200, 200, 560, 360);
        fb.set_backdrop(backdrop);
        fb.set_title_bar_theme(if has("dark") {
            TitleBarTheme::Dark
        } else if has("light") {
            TitleBarTheme::Light
        } else {
            TitleBarTheme::System
        });
        fb.set_corners(WindowCorners::Round);
        fb.set_border_color(Color::ACCENT);
    }
    let title = add::<Label>(&mut app, me, "Title", (24, 16, 400, 32));
    app[title].set_caption("Backdrops, title bars, accent");
    let mut font = app[title].font().clone();
    font.size = 14;
    app[title].set_font(font);
    let note = add::<Label>(&mut app, me, "Note", (24, 52, 500, 20));
    app[note]
        .set_caption("The form and panels with ParentColor show the material; edits stay solid.");

    let group = add::<Panel>(&mut app, me, "Options", (24, 84, 240, 150));
    app[group].set_bevel_outer(BevelKind::None);
    let c1 = add::<CheckBox>(&mut app, group.id(), "Animations", (12, 8, 200, 24));
    app[c1].set_caption("Show animations");
    app[c1].set_checked(true);
    let c2 = add::<CheckBox>(&mut app, group.id(), "Sounds", (12, 36, 200, 24));
    app[c2].set_caption("Play sounds");
    let r1 = add::<RadioButton>(&mut app, group.id(), "Light", (12, 68, 200, 24));
    app[r1].set_caption("Light");
    let r2 = add::<RadioButton>(&mut app, group.id(), "Dark", (12, 96, 200, 24));
    app[r2].set_caption("Dark");
    app[r2].set_checked(true);

    let edit = add::<Edit>(&mut app, me, "Name", (288, 88, 240, 28));
    app[edit].set_text("An edit keeps its background");
    let memo = add::<Memo>(&mut app, me, "Notes", (288, 128, 240, 106));
    app[memo]
        .lines_mut()
        .set_text("A memo, solid too.\nSecond line.");

    let card = add::<Panel>(&mut app, me, "Card", (24, 250, 240, 60));
    app[card].set_color(Color::WINDOW);
    app[card].set_caption("A panel with a color of its own");

    let ok = add::<Button>(&mut app, me, "OK", (348, 270, 84, 32));
    app[ok].set_caption("OK");
    app[ok].set_default(true);
    let cancel = add::<Button>(&mut app, me, "Cancel", (444, 270, 84, 32));
    app[cancel].set_caption("Cancel");
    app[cancel].on_click.set(|app, _, _| app.terminate());

    if let Some(path) = shot {
        // Made hidden and cloaked first: the DWM keeps the window off the
        // screen, but it sits on a monitor and so has that monitor's DPI.
        app.process_messages();
        if let Some(h) = app.native_window(me) {
            cloak(h);
        } else {
            eprintln!("no window before showing");
            return;
        }
        let t = app.create_named::<Timer>(Some(me), "Shot");
        app[t].set_interval(600);
        app[t].on_timer.set(move |app, _, _| {
            write_snapshot(app, me, &path);
            app.terminate();
        });
        app[t].set_enabled(true);
    }
    app.show_form(me);
    app.run();
}

#[cfg(windows)]
fn cloak(hwnd: usize) {
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut std::ffi::c_void,
            attr: u32,
            value: *const std::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    let on: i32 = 1;
    // DWMWA_CLOAK
    unsafe { DwmSetWindowAttribute(hwnd as *mut _, 13, (&on as *const i32).cast(), 4) };
}

/// The client area as the paint code hands it to the DWM (premultiplied
/// BGRA, alpha included): width, height, then the rows.
#[cfg(windows)]
fn write_snapshot(app: &App, form: ComponentId, path: &str) {
    let Some((w, h, px)) = ccl::widgetsets::win32::chrome::snapshot(app, form) else {
        eprintln!("no backdrop to take a picture of");
        return;
    };
    let mut out = Vec::with_capacity(px.len() * 4 + 8);
    out.extend_from_slice(&(w as u32).to_le_bytes());
    out.extend_from_slice(&(h as u32).to_le_bytes());
    for p in px {
        out.extend_from_slice(&p.to_le_bytes());
    }
    let _ = std::fs::write(path, out);
}

#[cfg(not(windows))]
fn cloak(_hwnd: usize) {}
#[cfg(not(windows))]
fn write_snapshot(_app: &App, _form: ComponentId, _path: &str) {}
