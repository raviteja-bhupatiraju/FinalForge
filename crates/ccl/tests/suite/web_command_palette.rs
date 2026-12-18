//! `CommandPalette`: fuzzy ranking, the entries a form offers (actions,
//! main menu items, custom items), running them, recent entries, the
//! popup's keyboard, the shortcut, streaming and accessibility.
//!
//! `command_palette_render` (ignored) paints the popup at 192 DPI in
//! light, dark and high contrast:
//! `cargo test -p ccl --test suite --features command-palette command_palette_render -- --ignored`.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::cmdpalette::{CommandPalette, EntrySource, PaletteExecuteArgs, PaletteList, rank};
use ccl::prelude::*;
use ccl::widgetset::NoGui;

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn ctrl_shift() -> ShiftState {
    ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift])
}

/// A form with an action list (Save, Open, a disabled Print), a main menu
/// (File > New, File > Exit, Help > About, Edit > Copy linked to an
/// action-less item) and a palette with two custom items.  Returns the
/// form, the palette and a log of what ran.
fn setup(app: &mut App) -> (Handle<Form>, ComponentId, Rc<RefCell<Vec<String>>>) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let f = app.create_form::<Form>();
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(100, 100, 800, 600);
    let list = app.create::<ActionList>(Some(f.id()));
    for (name, caption, cat, sc, enabled) in [
        ("SaveAction", "&Save", "File", "Ctrl+S", true),
        ("OpenAction", "&Open...", "File", "Ctrl+O", true),
        ("PrintAction", "&Print", "File", "", false),
    ] {
        let a = app.create::<Action>(Some(f.id()));
        {
            let act = &mut app[a];
            act.set_caption(caption);
            act.set_shortcut(ShortCut::parse(sc).unwrap());
            act.set_enabled(enabled);
            let _ = act.set_prop("Category", Value::Str(cat.into()));
            let log = log.clone();
            act.on_execute
                .set(move |_, _, _| log.borrow_mut().push(name.to_string()));
        }
        app.get_dyn_mut(a.id()).unwrap().base_mut().set_name(name);
        app.with_taken(a.id(), |app, c| {
            c.set_parent_component(app, Some(list.id()))
        });
    }
    let menu = app.create::<MainMenu>(Some(f.id()));
    let file = app.create_menu_item(Some(f.id()), menu.id(), "&File");
    for (cap, tag) in [("&New", "New"), ("E&xit", "Exit")] {
        let i = app.create_menu_item(Some(f.id()), file.id(), cap);
        let log = log.clone();
        app[i]
            .on_click
            .set(move |_, _, _| log.borrow_mut().push(format!("menu:{tag}")));
    }
    let help = app.create_menu_item(Some(f.id()), menu.id(), "&Help");
    let about = app.create_menu_item(Some(f.id()), help.id(), "&About");
    {
        let log = log.clone();
        app[about]
            .on_click
            .set(move |_, _, _| log.borrow_mut().push("menu:About".into()));
    }
    let _ = app
        .get_dyn_mut(f.id())
        .unwrap()
        .set_prop("Menu", Value::Ref(Some(menu.id())));
    let p = app.create::<CommandPalette>(Some(f.id()));
    {
        let pal = &mut app[p];
        pal.add_item("Toggle Dark Theme", "View", 7);
        pal.add_item("Zoom In", "View", 8);
        let log = log.clone();
        pal.on_execute.set(move |_, _, a: &mut PaletteExecuteArgs| {
            log.borrow_mut()
                .push(format!("item:{}:{}", a.caption, a.tag))
        });
    }
    app.get_dyn_mut(p.id())
        .unwrap()
        .base_mut()
        .set_name("CommandPalette1");
    app.show_form(f);
    (f, p.id(), log)
}

fn palette(app: &App, p: ComponentId) -> &CommandPalette {
    app.get::<CommandPalette>(p).unwrap()
}

fn open(app: &mut App, p: ComponentId) {
    app.with_taken_as::<CommandPalette, _>(p, |app, x| x.show(app));
    app.sync();
}

fn query(app: &mut App, p: ComponentId, q: &str) {
    app.with_taken_as::<CommandPalette, _>(p, |app, x| x.set_query(app, q));
}

#[test]
fn ranking_prefers_prefixes_and_word_starts() {
    let hay = [
        "Format Document",
        "File: Open Folder",
        "Open File",
        "Go to Line",
        "Toggle Output Panel",
    ];
    let r = rank("of", &hay);
    let labels: Vec<&str> = r.iter().map(|x| hay[x.index]).collect();
    assert_eq!(labels.first(), Some(&"Open File"), "{labels:?}");
    assert!(!labels.contains(&"Go to Line"));
    // Case does not matter; positions are the matched characters.
    let r = rank("OPEN", &hay);
    assert_eq!(hay[r[0].index], "Open File");
    assert_eq!(r[0].positions, vec![0, 1, 2, 3]);
    let r = rank("ff", &hay);
    let ff = r
        .iter()
        .find(|x| hay[x.index] == "File: Open Folder")
        .unwrap();
    assert_eq!(ff.positions.len(), 2);
    assert!(ff.positions.windows(2).all(|w| w[0] < w[1]));
    // Scattered matches rank below a contiguous one.
    let r = rank("tog", &["Format Output Group", "Toggle Output"]);
    assert_eq!(r[0].index, 1);
    // An empty query keeps everything in order.
    assert_eq!(
        rank("  ", &hay).iter().map(|x| x.index).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4]
    );
    assert!(rank("zzz", &hay).is_empty());
}

#[test]
fn entries_come_from_actions_menu_and_items() {
    let mut app = pixel_app();
    let (_f, p, _log) = setup(&mut app);
    app.with_taken_as::<CommandPalette, _>(p, |app, x| x.collect(app));
    let pal = palette(&app, p);
    let labels: Vec<&str> = pal.entries().iter().map(|e| e.label.as_str()).collect();
    for l in [
        "File: Save",
        "File: Open...",
        "File: Print",
        "File > New",
        "File > Exit",
        "Help > About",
        "View: Toggle Dark Theme",
        "View: Zoom In",
    ] {
        assert!(labels.contains(&l), "{l} in {labels:?}");
    }
    let save = pal
        .entries()
        .iter()
        .find(|e| e.label == "File: Save")
        .unwrap();
    assert_eq!(
        (
            save.short_cut.as_str(),
            save.prefix_chars,
            save.key.as_str()
        ),
        ("Ctrl+S", 6, "action:SaveAction")
    );
    assert!(matches!(save.source, EntrySource::Action(_)));
    assert!(
        !pal.entries()
            .iter()
            .find(|e| e.label == "File: Print")
            .unwrap()
            .enabled
    );
    let new = pal
        .entries()
        .iter()
        .find(|e| e.label == "File > New")
        .unwrap();
    assert_eq!(new.prefix_chars, "File > ".len());
    // Switched off: neither actions nor the menu.
    app.get_mut::<CommandPalette>(p)
        .unwrap()
        .set_include_actions(false);
    app.get_mut::<CommandPalette>(p)
        .unwrap()
        .set_include_menu(false);
    app.with_taken_as::<CommandPalette, _>(p, |app, x| x.collect(app));
    assert_eq!(palette(&app, p).entries().len(), 2);
}

#[test]
fn running_actions_menu_items_and_custom_items() {
    let mut app = pixel_app();
    let (_f, p, log) = setup(&mut app);
    for (q, want) in [
        ("save", "SaveAction"),
        ("about", "menu:About"),
        ("zoom in", "item:Zoom In:8"),
    ] {
        open(&mut app, p);
        query(&mut app, p, q);
        assert_eq!(palette(&app, p).selected(&app), Some(0));
        let ran = app
            .with_taken_as::<CommandPalette, _>(p, |app, x| x.execute(app, 0))
            .unwrap();
        assert!(ran, "{q}");
        assert!(!palette(&app, p).is_open(), "closes before running");
        assert_eq!(log.borrow().last().map(String::as_str), Some(want));
    }
    // A disabled action shows but does not run, and the palette stays open.
    open(&mut app, p);
    query(&mut app, p, "print");
    assert_eq!(palette(&app, p).result_labels(), ["File: Print"]);
    let n = log.borrow().len();
    assert!(
        !app.with_taken_as::<CommandPalette, _>(p, |app, x| x.execute(app, 0))
            .unwrap()
    );
    assert_eq!(log.borrow().len(), n);
    assert!(palette(&app, p).is_open());
}

#[test]
fn recent_entries_lead_an_empty_query() {
    let mut app = pixel_app();
    let (_f, p, _log) = setup(&mut app);
    app.get_mut::<CommandPalette>(p)
        .unwrap()
        .set_recent_count(2);
    for q in ["zoom in", "about", "save"] {
        open(&mut app, p);
        query(&mut app, p, q);
        app.with_taken_as::<CommandPalette, _>(p, |app, x| x.execute(app, 0));
    }
    assert_eq!(
        palette(&app, p).recent(),
        ["action:SaveAction", "menu:Help > About"]
    );
    open(&mut app, p);
    let labels = palette(&app, p).result_labels();
    assert_eq!(&labels[..2], ["File: Save", "Help > About"]);
    let list = palette(&app, p).list().unwrap();
    assert!(
        app.get::<PaletteList>(list).unwrap().rows[1].recent_end,
        "a line after the recent rows"
    );
    // Restored from a program's settings; a query ignores them.
    app.get_mut::<CommandPalette>(p)
        .unwrap()
        .set_recent(vec!["item:View: Zoom In".into()]);
    query(&mut app, p, "");
    assert_eq!(palette(&app, p).result_labels()[0], "View: Zoom In");
    query(&mut app, p, "file");
    assert_ne!(palette(&app, p).result_labels()[0], "View: Zoom In");
    assert!(
        app.with_taken_as::<CommandPalette, _>(p, |app, x| x
            .execute_key(app, "item:View: Zoom In"))
            .unwrap()
    );
}

#[test]
fn keyboard_opens_navigates_runs_and_closes_the_command_palette() {
    let mut app = pixel_app();
    let (f, p, log) = setup(&mut app);
    // The shortcut opens it over the active form.
    assert!(app.key_down(VirtualKey::from_char('P'), ctrl_shift()));
    let pal = palette(&app, p);
    assert!(pal.is_open());
    let (popup, edit, list) = (
        pal.popup().unwrap(),
        pal.edit().unwrap(),
        pal.list().unwrap(),
    );
    assert_eq!(
        app.screen.focused,
        Some(edit),
        "typing goes to the search box"
    );
    assert_eq!(app.screen.active_form(), Some(popup));
    let pb = app.control(popup).unwrap().ctl().bounds();
    let fb = app.control(f.id()).unwrap().ctl().bounds();
    assert_eq!(
        pb.left + pb.width() / 2,
        fb.left + fb.width() / 2,
        "centered over the form"
    );
    assert!(pb.top > fb.top && pb.top < fb.top + 100, "near its top");
    // Typing filters.
    app.type_text("vw");
    assert_eq!(palette(&app, p).query(), "vw");
    assert!(
        palette(&app, p)
            .result_labels()
            .iter()
            .all(|l| l.starts_with("View")),
        "{:?}",
        palette(&app, p).result_labels()
    );
    // The arrows move the selection, wrapping.
    let sel = |app: &App| app.get::<PaletteList>(list).unwrap().selected;
    assert_eq!(sel(&app), Some(0));
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    assert_eq!(sel(&app), Some(1));
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    assert_eq!(sel(&app), Some(0));
    app.key_down(VirtualKey::UP, ShiftState::empty());
    assert_eq!(sel(&app), Some(1));
    app.key_down(VirtualKey::HOME, ShiftState::of(&[ShiftKey::Ctrl]));
    assert_eq!(sel(&app), Some(0));
    // Enter runs the selection.
    app.key_down(VirtualKey::DOWN, ShiftState::empty());
    let want = palette(&app, p).result_labels()[1].clone();
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    app.pump(1);
    assert!(!palette(&app, p).is_open());
    assert!(
        want.ends_with(log.borrow().last().unwrap().split(':').nth(1).unwrap()),
        "{want} ran: {:?}",
        log.borrow()
    );
    assert!(!app.exists(popup), "the popup is gone");
    // Paging over the whole list; End and Home while the query is empty.
    app.key_down(VirtualKey::from_char('P'), ctrl_shift());
    let list = palette(&app, p).list().unwrap();
    let n = palette(&app, p).results().len();
    app.key_down(VirtualKey::END, ShiftState::empty());
    assert_eq!(app.get::<PaletteList>(list).unwrap().selected, Some(n - 1));
    app.key_down(VirtualKey::PRIOR, ShiftState::empty());
    assert!(app.get::<PaletteList>(list).unwrap().selected.unwrap() < n - 1);
    app.key_down(VirtualKey::HOME, ShiftState::empty());
    assert_eq!(app.get::<PaletteList>(list).unwrap().selected, Some(0));
    app.key_down(VirtualKey::NEXT, ShiftState::empty());
    assert!(app.get::<PaletteList>(list).unwrap().selected.unwrap() > 0);
    // Esc closes, running nothing.
    let ran = log.borrow().len();
    app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    app.pump(1);
    assert!(!palette(&app, p).is_open());
    assert_eq!(log.borrow().len(), ran);
}

#[test]
fn clicking_away_closes_and_a_click_runs() {
    let mut app = pixel_app();
    let (_f, p, log) = setup(&mut app);
    let shown = Rc::new(RefCell::new((0, 0)));
    {
        let (a, b) = (shown.clone(), shown.clone());
        let pal = app.get_mut::<CommandPalette>(p).unwrap();
        pal.on_show.set(move |_, _, _| a.borrow_mut().0 += 1);
        pal.on_close.set(move |_, _, _| b.borrow_mut().1 += 1);
    }
    open(&mut app, p);
    let popup = palette(&app, p).popup().unwrap();
    app.dispatch(popup, Message::Deactivate);
    app.pump(1);
    assert!(!palette(&app, p).is_open());
    assert_eq!(*shown.borrow(), (1, 1));
    // A click on a row runs it.
    open(&mut app, p);
    query(&mut app, p, "open");
    let list = palette(&app, p).list().unwrap();
    let r = app.get::<PaletteList>(list).unwrap().row_rect(0);
    app.dispatch(
        list,
        Message::MouseUp(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x: r.left + 20,
            y: r.top + 5,
        }),
    );
    app.pump(1);
    assert_eq!(log.borrow().last().map(String::as_str), Some("OpenAction"));
    assert!(!palette(&app, p).is_open());
    // The shortcut again over the open palette closes it.
    app.key_down(VirtualKey::from_char('P'), ctrl_shift());
    assert!(palette(&app, p).is_open());
    app.key_down(VirtualKey::from_char('P'), ctrl_shift());
    app.pump(1);
    assert!(!palette(&app, p).is_open());
}

#[test]
fn no_match_and_result_limits() {
    let mut app = pixel_app();
    let (_f, p, _log) = setup(&mut app);
    open(&mut app, p);
    query(&mut app, p, "qqqq");
    let pal = palette(&app, p);
    assert!(pal.results().is_empty());
    assert_eq!(pal.selected(&app), None);
    // Enter on nothing does nothing.
    assert!(
        app.with_taken_as::<CommandPalette, _>(p, |app, x| x.key(
            app,
            VirtualKey::RETURN,
            ShiftState::empty()
        ))
        .unwrap()
    );
    app.get_mut::<CommandPalette>(p).unwrap().set_max_results(3);
    query(&mut app, p, "");
    assert_eq!(palette(&app, p).results().len(), 3);
    // The popup is as tall as its rows.
    let popup = palette(&app, p).popup().unwrap();
    let h3 = app.control(popup).unwrap().ctl().height();
    query(&mut app, p, "save");
    assert!(app.control(popup).unwrap().ctl().height() < h3);
}

#[test]
fn the_palette_streams() {
    let mut app = pixel_app();
    let (f, p, _log) = setup(&mut app);
    {
        let pal = app.get_mut::<CommandPalette>(p).unwrap();
        pal.set_short_cut(ShortCut::parse("Ctrl+K Ctrl+P").unwrap());
        pal.set_placeholder("Search commands");
        pal.set_max_results(20);
        pal.set_include_menu(false);
        pal.items_mut().get_mut(0).unwrap().icon_name = "star".into();
    }
    let text = ccl::rfm::write(&app, f.id());
    for want in [
        "object CommandPalette1: CommandPalette",
        "ShortCut = 'Ctrl+K Ctrl+P'",
        "Placeholder = 'Search commands'",
        "MaxResults = 20",
        "IncludeMenu = False",
        "Caption = 'Toggle Dark Theme'",
        "IconName = 'star'",
        "Tag = 8",
    ] {
        assert!(text.contains(want), "{want} in:\n{text}");
    }
    let mut app2 = pixel_app();
    let r = ccl::rfm::load(&mut app2, &text).unwrap();
    let root = r.root.unwrap();
    assert_eq!(ccl::rfm::write(&app2, root), text);
    let p2 = app2
        .find::<CommandPalette>(root, "CommandPalette1")
        .unwrap();
    assert_eq!(app2[p2].items().count(), 2);
    assert_eq!(app2[p2].short_cut().to_string(), "Ctrl+K Ctrl+P");
}

#[test]
fn the_results_are_a_list_for_screen_readers() {
    use ccl::access::AccessibleRole as R;
    use ccl::access::tree::{AccessAction, build_control_tree, perform_action};
    let mut app = pixel_app();
    let (_f, p, log) = setup(&mut app);
    open(&mut app, p);
    query(&mut app, p, "file");
    let list = palette(&app, p).list().unwrap();
    let tree = build_control_tree(&app, list).unwrap();
    assert_eq!(tree.get(tree.root).unwrap().info.role, R::List);
    let items = tree.children_of(tree.root);
    assert_eq!(items.len(), palette(&app, p).results().len());
    assert!(items.iter().all(|i| i.info.role == R::ListItem));
    assert!(items[0].info.states.selected && !items[1].info.states.selected);
    let save = items
        .iter()
        .find(|i| i.info.name == "File: Save, Ctrl+S")
        .unwrap();
    let print = items
        .iter()
        .find(|i| i.info.name.starts_with("File: Print"))
        .unwrap();
    assert!(print.info.states.unavailable);
    let item = save.item;
    assert!(perform_action(&mut app, list, item, &AccessAction::Click));
    assert_eq!(log.borrow().last().map(String::as_str), Some("SaveAction"));
    // The search box is named by its prompt.
    open(&mut app, p);
    let edit = palette(&app, p).edit().unwrap();
    assert_eq!(
        ccl::access::accessible_info(&app, edit).unwrap().name,
        "Type a command"
    );
}

// ---------------------------------------------------------------------------
// Rendering at 192 DPI (Windows, GDI)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod render {
    use super::*;
    use ccl::controls::PaintInfo;
    use ccl::graphics::{Canvas, Image};
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;

    pub fn render(lw: i32, lh: i32, dpi: i32, paint: impl FnOnce(&mut dyn Canvas)) -> Image {
        let metrics = GdiMetrics::with_dpi(dpi);
        let (w, h) = (metrics.dev(lw), metrics.dev(lh));
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            let info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let old = SelectObject(dc, bmp);
            {
                let mut c = GdiCanvas::new(dc, &metrics);
                paint(&mut c);
            }
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let mut img = Image::new(w, h);
            for (i, p) in px.iter().enumerate() {
                img.pixels[i] = 0xFF00_0000 | (p & 0x00FF_FFFF);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            img
        }
    }

    /// The search box as the native edit shows it (the offscreen render
    /// has no native window): a rounded field with its text or prompt.
    fn paint_edit_stand_in(
        app: &App,
        edit: ComponentId,
        c: &mut dyn Canvas,
        at: Point,
        text: &str,
        hint: &str,
    ) {
        let e = app.control(edit).unwrap().ctl();
        let r = Rect::bounds(at.x, at.y, e.width(), e.height());
        let hc = ccl::visuals::hc();
        let back = Color::WINDOW;
        let border = ccl::visuals::border_color(ccl::visuals::mix(back, Color::WINDOW_TEXT, 0.3));
        let old = c.set_antialias(true);
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        c.fill_path(
            &[ccl::graphics::round_rect_path(l, t, rr, b, 4.0, 4.0)],
            border,
            ccl::graphics::FillRule::NonZero,
        );
        c.fill_path(
            &[ccl::graphics::round_rect_path(
                l + 1.0,
                t + 1.0,
                rr - 1.0,
                b - 1.0,
                3.0,
                3.0,
            )],
            back,
            ccl::graphics::FillRule::NonZero,
        );
        // The focused edit's accent underline.
        let accent = if hc {
            Color::WINDOW_TEXT
        } else {
            ccl::visuals::focus_ring_color()
        };
        c.fill_rect(
            Rect::new(r.left + 2, r.bottom - 2, r.right - 2, r.bottom),
            accent,
        );
        c.set_antialias(old);
        let font = Font::default();
        let (s, col) = if text.is_empty() {
            (hint, Color::GRAY_TEXT)
        } else {
            (text, Color::WINDOW_TEXT)
        };
        c.text_rect(
            Rect::new(r.left + 8, r.top, r.right - 8, r.bottom),
            s,
            &font,
            col,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        if !text.is_empty() {
            let x = r.left + 8 + c.text_width(text, &font);
            c.fill_rect(
                Rect::new(x + 1, r.top + 6, x + 2, r.bottom - 6),
                Color::WINDOW_TEXT,
            );
        }
    }

    pub fn paint_popup(app: &App, p: ComponentId, c: &mut dyn Canvas, at: Point, text: &str) {
        let pal = app.get::<CommandPalette>(p).unwrap();
        let (popup, edit, list) = (
            pal.popup().unwrap(),
            pal.edit().unwrap(),
            pal.list().unwrap(),
        );
        let pb = app.control(popup).unwrap().ctl().bounds();
        let r = Rect::bounds(at.x, at.y, pb.width(), pb.height());
        // The popup: a window color face with a thin border (Windows 11
        // rounds and frames the real one).
        let hc = ccl::visuals::hc();
        let face = Color::WINDOW;
        let frame = if hc {
            Color::WINDOW_TEXT
        } else {
            ccl::visuals::mix(face, Color::WINDOW_TEXT, 0.22)
        };
        let old = c.set_antialias(true);
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        c.fill_path(
            &[ccl::graphics::round_rect_path(l, t, rr, b, 8.0, 8.0)],
            frame,
            ccl::graphics::FillRule::NonZero,
        );
        c.fill_path(
            &[ccl::graphics::round_rect_path(
                l + 1.0,
                t + 1.0,
                rr - 1.0,
                b - 1.0,
                7.0,
                7.0,
            )],
            face,
            ccl::graphics::FillRule::NonZero,
        );
        c.set_antialias(old);
        let eb = app.control(edit).unwrap().ctl().bounds();
        paint_edit_stand_in(
            app,
            edit,
            c,
            Point::new(at.x + eb.left, at.y + eb.top),
            text,
            pal.placeholder(),
        );
        let lc = app.control(list).unwrap();
        let lb = lc.ctl().bounds();
        let h = (pb.height() - lb.top - 4).min(lb.height());
        let info = PaintInfo {
            color: face,
            font: Font::default(),
            enabled: true,
            focused: false,
            client: Rect::new(0, 0, lb.width(), h),
        };
        let o = c.set_origin(Point::default());
        let clip = c.set_clip(Some(Rect::bounds(
            at.x + lb.left + 1,
            at.y + lb.top,
            lb.width() - 2,
            h,
        )));
        c.set_origin(Point::new(at.x + lb.left, at.y + lb.top));
        lc.paint_with_app(app, c, &info);
        c.set_origin(Point::default());
        c.set_clip(clip);
        c.set_origin(o);
    }
}

#[cfg(windows)]
fn hc_black_style() -> ccl::styles::Style {
    use ccl::types::SystemColor as S;
    let mut st = ccl::styles::Style::new("HC Test Black", true);
    for s in S::ALL {
        let v: u32 = match s {
            S::Highlight | S::MenuHighlight | S::Accent => 0x1AEBFF,
            S::HighlightText => 0x000000,
            S::GrayText => 0x3FF23F,
            S::HotLight => 0xFFFF00,
            S::BtnText
            | S::WindowText
            | S::MenuText
            | S::InfoText
            | S::CaptionText
            | S::InactiveCaptionText => 0xFFFFFF,
            S::BtnShadow
            | S::BtnHighlight
            | S::WindowFrame
            | S::ActiveBorder
            | S::InactiveBorder
            | S::DkShadow3D
            | S::Light3D => 0xFFFFFF,
            _ => 0x000000,
        };
        st.set_color(
            *s,
            Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
        );
    }
    st
}

#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG screenshots (CCL_SHOTS or a temp folder)"]
fn command_palette_render() {
    let dir = std::env::var("CCL_PALETTE_PNG").unwrap_or_else(|_| {
        std::env::temp_dir()
            .join("ccl-shots")
            .to_string_lossy()
            .into_owned()
    });
    std::fs::create_dir_all(&dir).unwrap();
    ccl::visuals::set_motion_override(Some(false));
    for theme in ["light", "dark", "hc"] {
        let mut app = pixel_app();
        ccl::styles::bundled::register_all();
        match theme {
            "dark" => {
                ccl::visuals::set_high_contrast_override(Some(false));
                assert!(app.set_style("Windows11 Dark"));
            }
            "hc" => {
                app.register_style(hc_black_style());
                assert!(app.set_style("HC Test Black"));
                ccl::visuals::set_high_contrast_override(Some(true));
            }
            _ => {
                ccl::visuals::set_high_contrast_override(Some(false));
                app.set_style("Native");
            }
        }
        let (_f, p, _log) = setup(&mut app);
        {
            let pal = app.get_mut::<CommandPalette>(p).unwrap();
            pal.items_mut().get_mut(0).unwrap().icon_name = "star".into();
            pal.items_mut().get_mut(1).unwrap().short_cut_text = "Ctrl+=".into();
        }
        // Two states side by side: an empty query (recent first) and "fi".
        let mut shots = Vec::new();
        for (q, sel, hot) in [("", 0usize, Some(2usize)), ("fi", 1, None)] {
            open(&mut app, p);
            if q.is_empty() {
                app.get_mut::<CommandPalette>(p)
                    .unwrap()
                    .set_recent(vec!["item:View: Toggle Dark Theme".into()]);
            }
            query(&mut app, p, q);
            let list = app.get::<CommandPalette>(p).unwrap().list().unwrap();
            {
                let l = app.get_mut::<PaletteList>(list).unwrap();
                l.select(sel);
                l.hot = hot;
            }
            let ph = app
                .control(app.get::<CommandPalette>(p).unwrap().popup().unwrap())
                .unwrap()
                .ctl()
                .height();
            shots.push((q, ph));
            let w = 520 + 48;
            let img = render::render(w, ph + 48, 192, |c| {
                c.fill_rect(Rect::new(0, 0, w, ph + 48), Color::FORM);
                render::paint_popup(&app, p, c, Point::new(24, 24), q);
            });
            let name = if q.is_empty() { "recent" } else { "query" };
            std::fs::write(format!("{dir}/palette-{theme}-{name}.png"), img.save_png()).unwrap();
            app.with_taken_as::<CommandPalette, _>(p, |app, x| x.close(app));
            app.pump(1);
        }
    }
    ccl::visuals::set_high_contrast_override(None);
    ccl::visuals::set_motion_override(None);
}
