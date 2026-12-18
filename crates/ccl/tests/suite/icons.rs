//! The bundled icons (`ccl::icons`): lookup by name and old name, the
//! reference syntax, rendering (coverage, colors, sizes, the raster
//! cache), icon images that stay vectors (DPI re-rendering, graying, dark
//! styles), `IconName` on buttons, menu items, tool buttons and pages, an
//! image list's `Icons`, `.rfm` streaming, the picker's search, and that a
//! program links only the icons it names.

use ccl::bitmap::BitmapCanvas;
use ccl::graphics::{Canvas, Image};
use ccl::icons::{self, Icon, lucide};
use ccl::prelude::*;

fn alpha(img: &Image, x: i32, y: i32) -> u32 {
    img.pixel(x, y) >> 24
}

fn rgb(img: &Image, x: i32, y: i32) -> u32 {
    img.pixel(x, y) & 0x00FF_FFFF
}

/// The most opaque pixel's color.
fn ink(img: &Image) -> u32 {
    img.pixels
        .iter()
        .max_by_key(|p| *p >> 24)
        .map_or(0, |p| p & 0x00FF_FFFF)
}

#[test]
fn icons_are_found_by_name_set_and_old_name() {
    icons::register_all();
    assert_eq!(icons::find("save").unwrap().name(), "save");
    assert_eq!(icons::find("lucide:save").unwrap().name(), "save");
    assert_eq!(icons::find("  Save ").unwrap().name(), "save");
    assert_eq!(icons::find("folder-open"), Some(&lucide::FOLDER_OPEN));
    // An old Lucide name finds the icon it became.
    assert_eq!(icons::find("alert-circle").unwrap().name(), "circle-alert");
    assert!(icons::find("no-such-icon").is_none());
    assert!(icons::names().len() > 1800, "{}", icons::names().len());
    assert_eq!(lucide::SAVE.qualified_name(), "lucide:save");
}

#[test]
fn references_parse_with_colours() {
    let i = Icon::parse("heart|clRed").unwrap();
    assert_eq!((i.name.as_str(), i.color), ("heart", Color::RED));
    let i = Icon::parse("star|#F5A623").unwrap();
    assert_eq!(i.color, Color::Rgb(0xF5, 0xA6, 0x23));
    assert_eq!(i.spec(), "star|#F5A623");
    let i = Icon::parse("lucide:bell|clAccent").unwrap();
    assert_eq!((i.name.as_str(), i.color), ("lucide:bell", Color::ACCENT));
    assert_eq!(i.spec(), "lucide:bell|clAccent");
    assert_eq!(Icon::parse("save").unwrap().spec(), "save");
    assert!(Icon::parse("").is_none());
    assert!(Icon::parse("heart|notacolour").is_none());
}

#[test]
fn rendering_covers_the_strokes_in_the_colour() {
    let img = icons::render(&lucide::MINUS, 24, Color::Rgb(10, 20, 30), true);
    assert_eq!((img.width, img.height), (24, 24));
    // `M5 12h14`: a 2 px bar across the middle, round ends.
    assert!(alpha(&img, 12, 11) > 200 && alpha(&img, 12, 12) > 200);
    assert_eq!(alpha(&img, 12, 8), 0);
    assert_eq!(alpha(&img, 2, 12), 0);
    assert_eq!(rgb(&img, 12, 12), 0x0A141E);
    // Symmetric: the icon is.
    for x in 0..24 {
        assert_eq!(alpha(&img, x, 11), alpha(&img, 23 - x, 11), "x = {x}");
    }
    // Antialiased edges: partial coverage at the round caps.
    assert!(img.pixels.iter().any(|p| (1..200).contains(&(p >> 24))));
}

#[test]
fn every_size_is_its_own_rendering_and_cached() {
    icons::clear_cache();
    let a = icons::render(&lucide::SETTINGS, 16, Color::BLACK, true);
    let b = icons::render(&lucide::SETTINGS, 32, Color::BLACK, true);
    let c = icons::render(&lucide::SETTINGS, 16, Color::BLACK, true);
    assert_eq!((a.width, b.width), (16, 32));
    assert!(
        std::rc::Rc::ptr_eq(&a, &c),
        "the same size and color comes from the cache"
    );
    // Another color reuses the coverage mask.
    let _ = icons::render(&lucide::SETTINGS, 16, Color::RED, true);
    assert_eq!(icons::cache_counts(), (2, 3));
    // 32 px is not 16 px scaled: it has more partially covered pixels
    // than twice the edge of the small one would give by scaling alone,
    // and its strokes are thicker in pixels.
    let opaque = |i: &Image| i.pixels.iter().filter(|p| *p >> 24 > 128).count();
    assert!(
        opaque(&b) > opaque(&a) * 3,
        "{} vs {}",
        opaque(&b),
        opaque(&a)
    );
}

#[test]
fn small_icons_keep_strokes_legible() {
    // At 12 px a 2-unit stroke would be 1 px; it is drawn 1.5 px.
    let img = icons::render(&lucide::MINUS, 12, Color::BLACK, true);
    let column: u32 = (0..12).map(|y| alpha(&img, 6, y)).sum();
    assert!(column >= 255 + 120, "{column}");
}

#[test]
fn default_and_disabled_colours_follow_the_style() {
    ccl::visuals::set_high_contrast_override(Some(false));
    let normal = icons::render(&lucide::CHECK, 20, Color::DEFAULT, true);
    let (r, g, b) = Color::WINDOW_TEXT.to_rgb_default();
    assert_eq!(
        ink(&normal),
        u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
    );
    let disabled = icons::render(&lucide::CHECK, 20, Color::DEFAULT, false);
    let (r, g, b) = Color::GRAY_TEXT.to_rgb_default();
    assert_eq!(
        ink(&disabled),
        u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
    );
    // In high contrast an RGB color gives way to the text color.
    ccl::visuals::set_high_contrast_override(Some(true));
    assert_eq!(icons::resolve_color(Color::RED, true), Color::WINDOW_TEXT);
    assert_eq!(icons::resolve_color(Color::ACCENT, true), Color::ACCENT);
    ccl::visuals::set_high_contrast_override(None);
}

#[test]
fn icon_images_remember_their_vector_source() {
    icons::register(&lucide::BELL);
    let img = icons::icon_image(&lucide::BELL, 16, Color::DEFAULT);
    assert_eq!((img.width, img.height), (16, 16));
    assert_eq!(img.format(), Some(ccl::picture::ImageFormat::Svg));
    assert!(ccl::graphics::has_vector_source(&img));
    assert_eq!(icons::image_icon(&img).unwrap().name, "bell");
    // Re-rendered at twice the size: as rendered directly.
    let big = ccl::graphics::vector_image(&img, 32, 32).unwrap();
    assert_eq!(
        *big,
        *icons::render(&lucide::BELL, 32, Color::DEFAULT, true)
    );
    // Grayed, it stays an icon, in the gray text color.
    let grey = img.grayed();
    assert!(ccl::graphics::has_vector_source(&grey));
    let g32 = ccl::graphics::vector_image(&grey, 32, 32).unwrap();
    assert_eq!(
        *g32,
        *icons::render(&lucide::BELL, 32, Color::DEFAULT, false)
    );
    // Changed pixels are a plain picture again.
    let mut edited = img.clone();
    edited.set_pixel(0, 0, 0xFFFF_0000);
    assert!(!ccl::graphics::has_vector_source(&edited));
    // Plain pictures are untouched.
    assert!(ccl::graphics::vector_image(&Image::filled(4, 4, 0xFF00_FF00), 8, 8).is_none());
}

#[test]
fn canvases_draw_icon_images_in_the_colours_of_now() {
    // A light style made the image; a dark one draws it light.
    let mut app = App::headless();
    ccl::styles::bundled::register_all();
    let img = icons::icon_image(&lucide::MINUS, 16, Color::DEFAULT);
    let dark_ink = ink(&img);
    assert!(app.set_style("Windows11 Dark"));
    let mut out = Image::new(16, 16);
    BitmapCanvas::new(&mut out).draw_image(Point::new(0, 0), &img);
    let (r, g, b) = Color::WINDOW_TEXT.to_rgb_default();
    assert_eq!(
        ink(&out),
        u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
    );
    assert_ne!(ink(&out), dark_ink);
    app.set_style("Native");
}

#[test]
fn icon_images_load_from_rfm_without_registration() {
    // The SVG holds the paths: a decoder that needs no SVG library and no
    // registered icon reads it.
    let svg = lucide::ROCKET.to_svg(16, Color::RED);
    let img = ccl::picture::decode(svg.as_bytes()).unwrap();
    assert_eq!((img.width, img.height), (16, 16));
    assert!(
        img.pixels
            .iter()
            .any(|p| p >> 24 > 200 && p & 0x00FF_FFFF == 0xFF0000)
    );
}

#[cfg(windows)]
#[test]
fn icons_draw_sharp_at_192_dpi() {
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;
    // A GDI bitmap canvas at 192 DPI: a 16 px icon covers 32 device pixels
    // and matches a direct 32 px rendering (not a scaled 16 px one).
    let metrics = GdiMetrics::with_dpi(192);
    let (w, h) = (32, 32);
    let mut px = vec![0u32; (w * h) as usize];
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
            c.fill_rect(Rect::new(0, 0, 16, 16), Color::WHITE);
            let img = icons::icon_image(&lucide::X, 16, Color::BLACK);
            c.draw_image(Point::new(0, 0), &img);
        }
        GdiFlush();
        px.copy_from_slice(std::slice::from_raw_parts(
            bits as *const u32,
            (w * h) as usize,
        ));
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
    }
    let direct = icons::render(&lucide::X, 32, Color::BLACK, true);
    // Each device pixel's darkness is the direct rendering's coverage.
    let mut worst = 0i32;
    for i in 0..(w * h) as usize {
        let grey = (px[i] & 0xFF) as i32;
        let want = 255 - (direct.pixels[i] >> 24) as i32;
        worst = worst.max((grey - want).abs());
    }
    assert!(worst <= 2, "off by {worst}");
}

#[test]
fn icon_name_streams_on_speed_bit_tool_menu_and_tab_controls() {
    icons::register_all();
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let sb = app.create_named::<ccl::buttons::SpeedButton>(Some(f.id()), "SB");
    app.set_parent(sb.id(), Some(f.id()));
    app.get_mut::<ccl::buttons::SpeedButton>(sb)
        .unwrap()
        .set_icon_name("save");
    let bb = app.create_named::<ccl::buttons::BitBtn>(Some(f.id()), "BB");
    app.set_parent(bb.id(), Some(f.id()));
    app.get_mut::<ccl::buttons::BitBtn>(bb)
        .unwrap()
        .set_prop("IconName", ccl::reflect::Value::Str("trash|clRed".into()))
        .unwrap();
    let b = app.create_named::<Button>(Some(f.id()), "B");
    app.set_parent(b.id(), Some(f.id()));
    app.get_mut::<Button>(b).unwrap().set_icon_name("check");
    assert!(
        app.get::<Button>(b).unwrap().is_custom_drawn(),
        "an icon makes the button drawn by CCL"
    );
    let tb = app.create_named::<ToolBar>(Some(f.id()), "TB");
    app.set_parent(tb.id(), Some(f.id()));
    let t = app.create_named::<ToolButton>(Some(f.id()), "T");
    app.set_parent(t.id(), Some(tb.id()));
    app.get_mut::<ToolButton>(t)
        .unwrap()
        .set_icon_name("folder-open");
    let mm = app.create_named::<MainMenu>(Some(f.id()), "MM");
    let mi = app.create_menu_item(Some(f.id()), mm.id(), "&Cut");
    app.get_mut::<MenuItem>(mi)
        .unwrap()
        .set_icon_name("scissors");
    assert!(
        app.menu_item_image(mi.id())
            .is_some_and(ccl::graphics::has_vector_source)
    );
    let pc = app.create_named::<PageControl>(Some(f.id()), "PC");
    app.set_parent(pc.id(), Some(f.id()));
    let ts = app.create_named::<TabSheet>(Some(f.id()), "TS");
    app.set_parent(ts.id(), Some(pc.id()));
    app.get_mut::<TabSheet>(ts).unwrap().set_icon_name("house");

    let text = ccl::rfm::write(&app, f.id());
    for line in [
        "IconName = 'save'",
        "IconName = 'trash|clRed'",
        "IconName = 'check'",
        "IconName = 'folder-open'",
        "IconName = 'scissors'",
        "IconName = 'house'",
    ] {
        assert!(text.contains(line), "{line} missing:\n{text}");
    }
    let mut app2 = App::headless();
    let report = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let again = ccl::rfm::write(&app2, report.root.unwrap());
    for line in text.lines().filter(|l| l.contains("IconName")) {
        assert!(again.contains(line), "{line} lost:\n{again}");
    }
    let sb2 = app2.find_component(report.root.unwrap(), "SB").unwrap();
    let sb2 = app2.get::<ccl::buttons::SpeedButton>(sb2).unwrap();
    assert_eq!(sb2.icon_name(), "save");
    assert!(sb2.glyph().icon.image().is_some());
}

#[test]
fn an_unknown_or_unregistered_icon_draws_nothing_but_keeps_its_name() {
    let mut r = ccl::picture::IconRef::default();
    r.set("definitely-not-an-icon", 16);
    assert_eq!(r.spec(), "definitely-not-an-icon");
    assert!(r.image().is_none());
}

#[test]
fn image_lists_hold_icons_that_stream_by_name() {
    icons::register_all();
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let il = app.create_named::<ImageList>(Some(f.id()), "Icons1");
    {
        let l = app.get_mut::<ImageList>(il).unwrap();
        l.set_width(20);
        l.set_height(20);
        assert_eq!(l.add_icon_name("save"), 0);
        assert_eq!(l.add_icon_name("heart|clRed"), 1);
        assert_eq!(l.add_icon_name("not-an-icon"), -1);
        assert_eq!(l.count(), 2);
        assert_eq!(l.name(1), "heart");
        assert_eq!(l.icon(1), "heart|clRed");
        assert_eq!(l.get(0).unwrap().width, 20);
        assert!(ccl::graphics::has_vector_source(l.get(0).unwrap()));
    }
    let text = ccl::rfm::write(&app, f.id());
    assert!(
        text.contains("Icons.Strings = (") || text.contains("Icons = ("),
        "{text}"
    );
    let mut app2 = App::headless();
    let report = ccl::rfm::load(&mut app2, &text).unwrap();
    let id = app2.find_component(report.root.unwrap(), "Icons1").unwrap();
    let l = app2.get::<ImageList>(id).unwrap();
    assert_eq!(l.count(), 2);
    assert_eq!(l.icon(0), "save");
    assert!(
        ccl::graphics::has_vector_source(l.get(1).unwrap()),
        "the icon is a vector again after loading"
    );
    // Deleting and moving keep the icons with their images.
    let l = app2.get_mut::<ImageList>(id).unwrap();
    l.move_image(0, 1);
    assert_eq!((l.icon(0), l.icon(1)), ("heart|clRed", "save"));
    l.delete(0);
    assert_eq!(l.icon(0), "save");
}

#[test]
fn search_ranks_names_before_keywords() {
    let r = icons::search("save");
    assert_eq!(r[0].name(), "save");
    // Keywords find icons whose names do not say it.
    let r: Vec<&str> = icons::search("trash").iter().map(|i| i.name()).collect();
    assert_eq!(r[0], "trash");
    assert!(r.contains(&"eraser"), "found by keyword: {r:?}");
    let r: Vec<&str> = icons::search("delete").iter().map(|i| i.name()).collect();
    assert!(r.contains(&"trash"), "{r:?}");
    // All words must match.
    let r: Vec<&str> = icons::search("arrow left")
        .iter()
        .map(|i| i.name())
        .collect();
    assert!(
        r.iter()
            .all(|n| n.contains("arrow") || !icons::tags(n).is_empty()),
        "{r:?}"
    );
    assert!(r.contains(&"arrow-left"));
    assert!(icons::search("").len() > 1800);
    assert!(icons::search("zzzzqqq").is_empty());
}

#[test]
fn every_icon_renders() {
    // The whole set at the size a 16 px icon has at 150 %: no panic, and
    // something drawn for each.
    for icon in lucide::ALL {
        let img = icons::render(icon, 24, Color::BLACK, true);
        assert!(
            img.pixels.iter().any(|p| p >> 24 > 128),
            "{} draws nothing",
            icon.name()
        );
    }
    icons::clear_cache();
}
