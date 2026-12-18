//! Package A: canvas primitives (`Painter` on a `Bitmap`), images, codecs,
//! `.rfm` pictures, `Image`/`Shape`/`ImageList`, printing.

use ccl::bitmap::{Bitmap, control_image};
use ccl::extctrls::{ImageControl, Shape, ShapeType};
use ccl::graphics::*;
use ccl::picture::{self, ImageFormat};
use ccl::prelude::*;
use ccl::printers::{PageItem, PrinterCanvas};
use ccl::widgetsets::text::TextWidgetset;

fn px(b: &Bitmap, x: i32, y: i32) -> u32 {
    b.image.pixel(x, y)
}

const WHITE: u32 = 0xFFFF_FFFF;
const BLACK: u32 = 0xFF00_0000;
const RED: u32 = 0xFFFF_0000;

#[test]
fn wide_pens_and_line_to() {
    let mut b = Bitmap::filled(40, 40, Color::WHITE);
    {
        let mut c = b.canvas();
        let mut p = Painter::new(&mut c);
        p.pen = Pen::new(Color::BLACK, 5);
        p.move_to(5, 20);
        p.line_to(35, 20);
        assert_eq!(p.pen_pos(), Point::new(35, 20));
    }
    // 5 pixels thick, centered on row 20.
    for y in 18..=22 {
        assert_eq!(px(&b, 20, y), BLACK, "row {y}");
    }
    assert_eq!(px(&b, 20, 17), WHITE);
    assert_eq!(px(&b, 20, 23), WHITE);
    // Round caps reach past the ends.
    assert_eq!(px(&b, 3, 20), BLACK);
}

#[test]
fn rectangle_fills_with_the_brush_and_frames_inside() {
    let mut b = Bitmap::filled(30, 30, Color::WHITE);
    {
        let mut c = b.canvas();
        let mut p = Painter::new(&mut c);
        p.pen = Pen {
            join_style: PenJoinStyle::Miter,
            ..Pen::new(Color::BLACK, 3)
        };
        p.brush = Brush::new(Color::RED);
        p.rectangle(Rect::new(5, 5, 25, 25));
    }
    assert_eq!(px(&b, 5, 5), BLACK, "the outline is inside the rectangle");
    assert_eq!(px(&b, 7, 15), BLACK);
    assert_eq!(px(&b, 8, 15), RED);
    assert_eq!(px(&b, 24, 24), BLACK);
    assert_eq!(px(&b, 25, 25), WHITE);
    assert_eq!(px(&b, 4, 15), WHITE);
}

#[test]
fn round_rect_ellipse_and_clear_brush() {
    let mut b = Bitmap::filled(40, 40, Color::WHITE);
    {
        let mut c = b.canvas();
        let mut p = Painter::new(&mut c);
        p.pen.style = PenPattern::Clear;
        p.brush = Brush::new(Color::BLACK);
        p.round_rect(Rect::new(0, 0, 40, 20), 16, 16);
        p.brush.style = BrushStyle::Clear;
        p.pen = Pen::new(Color::RED, 1);
        p.ellipse(Rect::new(0, 20, 40, 40));
    }
    assert_eq!(px(&b, 0, 0), WHITE, "a rounded corner");
    assert_eq!(px(&b, 20, 10), BLACK);
    assert_eq!(px(&b, 0, 10), BLACK, "the side is straight");
    assert_eq!(px(&b, 20, 30), WHITE, "a clear brush leaves the inside");
    assert_eq!(px(&b, 20, 20), RED, "the top of the ellipse");
}

#[test]
fn arcs_pies_and_beziers() {
    let mut b = Bitmap::filled(40, 40, Color::WHITE);
    {
        let mut c = b.canvas();
        let mut p = Painter::new(&mut c);
        p.pen.style = PenPattern::Clear;
        p.brush = Brush::new(Color::BLACK);
        // The top-right quarter: from 0 to 90 degrees.
        p.radial_pie(Rect::new(0, 0, 40, 40), 0, 90 * 16);
        p.pen = Pen::new(Color::RED, 3);
        p.poly_bezier(&[
            Point::new(2, 38),
            Point::new(2, 20),
            Point::new(18, 20),
            Point::new(18, 38),
        ]);
    }
    assert_eq!(px(&b, 30, 10), BLACK, "inside the pie");
    assert_eq!(px(&b, 10, 10), WHITE, "the other quarters are left");
    assert_eq!(px(&b, 30, 30), WHITE);
    assert_eq!(px(&b, 10, 25), RED, "the curve's top");
    assert_eq!(px(&b, 10, 35), WHITE, "below the curve");
}

#[test]
fn polygons_fill_by_rule() {
    // A pentagram: even-odd leaves its center out, winding fills it.
    let star = [
        Point::new(20, 0),
        Point::new(32, 39),
        Point::new(0, 14),
        Point::new(40, 14),
        Point::new(8, 39),
    ];
    for (rule, centre) in [(FillRule::EvenOdd, WHITE), (FillRule::NonZero, BLACK)] {
        let mut b = Bitmap::filled(40, 40, Color::WHITE);
        {
            let mut c = b.canvas();
            let mut p = Painter::new(&mut c);
            p.pen.style = PenPattern::Clear;
            p.brush = Brush::new(Color::BLACK);
            p.fill_rule = rule;
            p.polygon(&star);
        }
        assert_eq!(px(&b, 20, 22), centre, "{rule:?}");
        assert_eq!(px(&b, 20, 5), BLACK);
    }
}

#[test]
fn hatch_and_gradient_fills_paint_the_expected_rows_and_ramp() {
    let mut b = Bitmap::filled(32, 32, Color::WHITE);
    {
        let mut c = b.canvas();
        let mut p = Painter::new(&mut c);
        p.pen.style = PenPattern::Clear;
        p.brush = Brush {
            color: Color::BLACK,
            style: BrushStyle::Horizontal,
        };
        p.rectangle(Rect::new(0, 0, 32, 16));
        p.gradient_fill(
            Rect::new(0, 16, 32, 32),
            Color::BLACK,
            Color::WHITE,
            GradientDirection::Horizontal,
        );
    }
    assert_eq!(px(&b, 5, 8), BLACK, "every eighth row");
    assert_eq!(px(&b, 5, 9), WHITE);
    let (left, right) = (px(&b, 0, 20) & 0xFF, px(&b, 31, 20) & 0xFF);
    assert_eq!((left, right), (0, 255));
    let mid = px(&b, 16, 20) & 0xFF;
    assert!((120..=140).contains(&mid), "{mid}");
}

#[test]
fn images_blend_and_stretch() {
    let mut b = Bitmap::filled(20, 10, Color::WHITE);
    let half_red = Image::filled(4, 4, 0x80FF_0000);
    let mut two = Image::new(2, 1);
    two.pixels = vec![BLACK, WHITE];
    {
        let mut c = b.canvas();
        let mut p = Painter::new(&mut c);
        p.draw(0, 0, &half_red);
        p.draw_opacity(5, 0, &Image::filled(4, 4, RED), 64);
        p.stretch_draw(Rect::new(10, 0, 20, 1), &two);
        p.copy_rect(Rect::new(10, 5, 11, 6), &two, Rect::new(0, 0, 1, 1));
    }
    let g = (px(&b, 1, 1) >> 8) & 0xFF;
    assert!((125..=130).contains(&g), "half of white: {g:#x}");
    assert_eq!(px(&b, 1, 1) >> 16 & 0xFF, 0xFF);
    let g = (px(&b, 6, 1) >> 8) & 0xFF;
    assert!((185..=195).contains(&g), "a quarter of red: {g}");
    // Bilinear: dark on the left, light on the right, gray between.
    assert_eq!(px(&b, 10, 0), BLACK);
    assert_eq!(px(&b, 19, 0), WHITE);
    let mid = px(&b, 15, 0) & 0xFF;
    assert!((100..=160).contains(&mid), "{mid}");
    assert_eq!(px(&b, 10, 5), BLACK, "CopyRect took the first pixel");
    // Box filtering averages when shrinking.
    let mut checker = Image::new(4, 4);
    for (i, p) in checker.pixels.iter_mut().enumerate() {
        *p = if (i % 4 + i / 4) % 2 == 0 {
            BLACK
        } else {
            WHITE
        };
    }
    let small = checker.scaled_smooth(2, 2);
    let v = small.pixel(0, 0) & 0xFF;
    assert!((126..=129).contains(&v), "{v}");
}

#[test]
fn clipping_regions_and_state() {
    let mut b = Bitmap::filled(20, 20, Color::WHITE);
    {
        let mut c = b.canvas();
        let state = save_state(&mut c);
        intersect_clip_rect(&mut c, Rect::new(0, 0, 10, 20));
        exclude_clip_rect(&mut c, Rect::new(2, 2, 5, 5), Rect::new(0, 0, 20, 20));
        c.fill_rect(Rect::new(0, 0, 20, 20), Color::BLACK);
        restore_state(&mut c, state);
        c.fill_rect(Rect::new(15, 15, 20, 20), Color::RED);
    }
    assert_eq!(px(&b, 1, 1), BLACK);
    assert_eq!(px(&b, 3, 3), WHITE, "excluded");
    assert_eq!(px(&b, 12, 1), WHITE, "outside the clip");
    assert_eq!(px(&b, 16, 16), RED, "the clip was restored");
}

#[test]
fn text_rect_lays_out_and_measures() {
    let mut c = RecordingCanvas::new();
    let style = TextStyle {
        word_break: true,
        alignment: Alignment::Center,
        ..TextStyle::default()
    };
    let used = draw_text(
        &mut c,
        Rect::new(0, 0, 80, 100),
        "one two three",
        &Font::default(),
        Color::BLACK,
        &style,
        false,
    );
    let texts: Vec<&String> = c.ops.iter().filter(|o| o.starts_with("text")).collect();
    assert_eq!(texts.len(), 2, "{:?}", c.ops);
    assert!(
        texts[0].contains("\"one two\"") && texts[1].contains("\"three\""),
        "{texts:?}"
    );
    assert_eq!(used.height(), 32);
    let calc = draw_text(
        &mut c,
        Rect::new(0, 0, 1000, 100),
        "a&bc",
        &Font::default(),
        Color::BLACK,
        &TextStyle {
            show_prefix: true,
            ..TextStyle::default()
        },
        true,
    );
    assert_eq!(calc, Rect::new(0, 0, 24, 16));
}

#[test]
fn color_helpers_parse_format_adjust_and_blend() {
    assert_eq!(string_to_color("clRed"), Some(Color::RED));
    assert_eq!(color_to_string(Color::Rgb(1, 2, 3)), "$00030201");
    assert_eq!(color_to_rgb(Color::WINDOW), (255, 255, 255));
    let lighter = color_adjust_luma(Color::Rgb(100, 0, 0), 300, false);
    let (r, _, _) = lighter.to_rgb_default();
    assert!(r > 100);
    assert_eq!(
        blend_colors(Color::BLACK, Color::WHITE, 0.5),
        Color::Rgb(128, 128, 128)
    );
}

#[test]
fn bmp_round_trips_ico_picks_best_size_and_png_is_sniffed() {
    let mut img = Image::new(5, 3);
    img.set_pixel(1, 1, RED);
    img.set_pixel(4, 2, 0x8000_FF00);
    picture::install_default_decoders();
    let bmp = picture::encode(&img, ImageFormat::Bmp).unwrap();
    let back = picture::decode(&bmp).unwrap();
    assert_eq!(back, img);
    assert_eq!(back.format(), Some(ImageFormat::Bmp));
    let ico = ccl::picture::Icon {
        images: vec![img.clone(), Image::filled(16, 16, BLACK)],
    };
    let icon = ccl::picture::Icon::from_bytes(&ico.to_bytes()).unwrap();
    assert_eq!(icon.images.len(), 2);
    assert_eq!(icon.best(10).unwrap().width, 16);
    let png = img.save_png();
    assert_eq!(picture::sniff(&png), Some(ImageFormat::Png));
}

#[cfg(windows)]
mod platform_decoders {
    use super::*;

    const JPEG: &str = "FFD8FFE000104A46494600010101006000600000FFDB004300080606070605080707070909080A0C140D0C0B0B0C1912130F141D1A1F1E1D1A1C1C20242E2720222C231C1C2837292C30313434341F27393D38323C2E333432FFDB0043010909090C0B0C180D0D1832211C213232323232323232323232323232323232323232323232323232323232323232323232323232323232323232323232323232FFC00011080008000803012200021101031101FFC4001F0000010501010101010100000000000000000102030405060708090A0BFFC400B5100002010303020403050504040000017D01020300041105122131410613516107227114328191A1082342B1C11552D1F02433627282090A161718191A25262728292A3435363738393A434445464748494A535455565758595A636465666768696A737475767778797A838485868788898A92939495969798999AA2A3A4A5A6A7A8A9AAB2B3B4B5B6B7B8B9BAC2C3C4C5C6C7C8C9CAD2D3D4D5D6D7D8D9DAE1E2E3E4E5E6E7E8E9EAF1F2F3F4F5F6F7F8F9FAFFC4001F0100030101010101010101010000000000000102030405060708090A0BFFC400B51100020102040403040705040400010277000102031104052131061241510761711322328108144291A1B1C109233352F0156272D10A162434E125F11718191A262728292A35363738393A434445464748494A535455565758595A636465666768696A737475767778797A82838485868788898A92939495969798999AA2A3A4A5A6A7A8A9AAB2B3B4B5B6B7B8B9BAC2C3C4C5C6C7C8C9CAD2D3D4D5D6D7D8D9DAE2E3E4E5E6E7E8E9EAF2F3F4F5F6F7F8F9FAFFDA000C03010002110311003F00E428A28AF14FD30FFFD9";

    /// Two 1x1 frames, red then blue, 100 ms each.
    fn gif() -> Vec<u8> {
        let mut g = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xFF\x00\x00\x00\x00\xFF".to_vec();
        for data in [[0x44u8, 0x01], [0x4C, 0x01]] {
            g.extend([0x21, 0xF9, 0x04, 0x00, 0x0A, 0x00, 0x00, 0x00]);
            g.extend([
                0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0x02, 0x02, data[0], data[1], 0x00,
            ]);
        }
        g.push(0x3B);
        g
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn png_round_trips_through_wic() {
        let mut img = Image::new(7, 5);
        img.set_pixel(3, 2, 0x8012_3456);
        img.set_pixel(0, 0, RED);
        let png = img.save_png();
        let back = picture::decode(&png).unwrap();
        assert_eq!(back, img);
        assert_eq!(
            back.encoded().unwrap().bytes(),
            &png[..],
            "the file is kept"
        );
    }

    #[test]
    fn jpeg_and_gif_fixtures_decode() {
        let jpeg = picture::decode(&hex(JPEG)).unwrap();
        assert_eq!((jpeg.width, jpeg.height), (8, 8));
        let p = jpeg.pixel(4, 4);
        assert!((p >> 16 & 0xFF) > 180 && (p >> 8 & 0xFF) < 60, "{p:#x}");
        let still = picture::decode(&gif()).unwrap();
        assert_eq!(still.pixel(0, 0), RED);
        let frames = picture::decode_frames(&gif()).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[1].image.pixel(0, 0), 0xFF00_00FF);
        assert_eq!(frames[0].delay_ms, 100);
    }

    #[test]
    fn png_pictures_stream_as_png_with_a_format_tag() {
        let mut img = Image::new(3, 3);
        img.set_pixel(1, 1, RED);
        let png = img.save_png();
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        let i = app.create_control::<ImageControl>(Some(f.id()), f.id());
        app[i].ctl.base.name = "Image1".into();
        app[i].set_picture(Some(picture::decode(&png).unwrap()));
        let out = ccl::rfm::write(&app, f);
        // `17 'TPortableNetworkGraphic'`, its size, then the PNG.
        let tag: String = std::iter::once(23u8)
            .chain(*b"TPortableNetworkGraphic")
            .map(|b| format!("{b:02X}"))
            .collect();
        assert!(out.replace(['\n', ' '], "").contains(&tag), "{out}");
        let mut app2 = App::headless();
        let f2 = app2.create_form::<Form>();
        let r = ccl::rfm::load_into(&mut app2, f2, &out).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let i2 = app2.find::<ImageControl>(f2.id(), "Image1").unwrap();
        let back = app2[i2].picture().unwrap().clone();
        assert_eq!(back, img);
        assert_eq!(back.encoded().unwrap().bytes(), &png[..]);
        assert_eq!(ccl::rfm::write(&app2, f2), out, "byte for byte");
    }

    /// An `App::lean` program registers no picture class, yet a PNG form
    /// icon or glyph in its `.rfm` decodes: loading one installs the
    /// decoders.
    #[test]
    fn lean_programs_decode_rfm_png_icons_and_glyphs() {
        let mut img = Image::new(4, 4);
        img.set_pixel(2, 1, RED);
        let png = img.save_png();
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        app[f].set_icon(Some(picture::decode(&png).unwrap()));
        let b = app.create_control::<ccl::buttons::BitBtn>(Some(f.id()), f.id());
        app[b].base_mut().set_name("BitBtn1");
        app[b]
            .set_prop(
                "Glyph",
                Value::Picture(Some(picture::decode(&png).unwrap())),
            )
            .unwrap();
        let out = ccl::rfm::write(&app, f);

        let mut lean = App::lean(Box::new(ccl::widgetset::NoGui::new()));
        lean.classes.register::<ccl::buttons::BitBtn>();
        let r = ccl::rfm::load(&mut lean, &out).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let root = r.root.unwrap();
        let form = lean.get::<Form>(root).unwrap();
        assert_eq!(form.icon(), Some(&img));
        let b2 = lean.find::<ccl::buttons::BitBtn>(root, "BitBtn1").unwrap();
        assert_eq!(
            lean[b2].get_prop("Glyph"),
            Some(Value::Picture(Some(img.clone())))
        );
    }

    #[test]
    fn animated_gifs_play() {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        // Animations move only on screen.
        app.show_form(f.id());
        let i = app.create_control::<ImageControl>(Some(f.id()), f.id());
        app[i].set_picture(Some(picture::decode(&gif()).unwrap()));
        assert_eq!(app[i].frames().len(), 2);
        app[i].set_animate(true);
        app.pump(1);
        std::thread::sleep(std::time::Duration::from_millis(120));
        app.pump(1);
        assert_eq!(app[i].frame_index(), 1);
    }

    #[test]
    fn image_lists_slice_strips_from_files() {
        let mut strip = Image::new(32, 16);
        for y in 0..16 {
            for x in 16..32 {
                strip.set_pixel(x, y, RED);
            }
        }
        let dir = std::env::temp_dir().join(format!("ccl-strip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("strip.png");
        strip.save_to_file(&path).unwrap();
        let mut il = ccl::imglist::ImageList::default();
        assert_eq!(il.add_from_file(&path).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(il.count(), 2);
        assert_eq!(il.get(0).unwrap().pixel(5, 5), 0);
        assert_eq!(il.get(1).unwrap().pixel(5, 5), RED);
        let first = il.add_sliced(&strip, 2, 1);
        assert_eq!((first, il.count()), (2, 4));
        il.set_name(3, "red");
        assert_eq!(il.index_of_name("RED"), 3);
        il.move_image(3, 0);
        assert_eq!(il.index_of_name("red"), 0);
    }

    #[test]
    fn text_draws_on_bitmaps() {
        let mut b = Bitmap::filled(60, 20, Color::WHITE);
        let font = Font {
            size: 12,
            ..Font::default()
        };
        {
            let mut c = b.canvas();
            c.text_out(Point::new(2, 2), "Hello", &font, Color::BLACK);
            assert!(c.font_metrics(&font).ascent > 8);
        }
        assert!(
            b.image.pixels.iter().any(|p| p & 0xFF < 100),
            "some dark text pixels"
        );
    }
}

#[test]
fn undecodable_pictures_keep_their_data() {
    // A WebP header no decoder of this program reads as an image.
    let mut webp = b"RIFF\x10\x00\x00\x00WEBPVP8 ".to_vec();
    webp.extend([0u8; 8]);
    let (data, _) = picture::tagged_data(ImageFormat::WebP, &webp);
    let img = Image::from_data(&data).expect("a picture");
    assert!(img.is_undecoded() || !img.is_empty());
    assert_eq!(img.to_data(), data, "written back as it was");
}

#[test]
fn resources_stream_by_name() {
    let mut img = Image::new(2, 2);
    img.set_pixel(0, 0, RED);
    let bmp: &'static [u8] = Box::leak(
        picture::encode(&img, ImageFormat::Bmp)
            .unwrap()
            .into_boxed_slice(),
    );
    picture::register_resource("dot", bmp);
    let r = picture::resource_image("dot").unwrap();
    assert_eq!(r, img);
    assert_eq!(r.to_data(), b"RCLRdot");
    assert_eq!(Image::from_data(b"RCLRdot").unwrap(), img);
}

#[test]
fn shapes_stream_pen_and_brush() {
    let rfm = "object F: Form\n  object Shape1: Shape\n    Shape = stStar\n    Brush.Color = clRed\n    Brush.Style = bsCross\n    Pen.Width = 3\n    Pen.Style = psDash\n  end\n  object Shape2: Shape\n    BrushColor = clBlue\n    PenWidth = 2\n  end\nend\n";
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let s1 = app.find::<Shape>(f.id(), "Shape1").unwrap();
    assert_eq!(
        (
            app[s1].shape(),
            app[s1].pen().width,
            app[s1].pen().style,
            app[s1].brush().style
        ),
        (ShapeType::Star, 3, PenPattern::Dash, BrushStyle::Cross)
    );
    let s2 = app.find::<Shape>(f.id(), "Shape2").unwrap();
    assert_eq!(
        (app[s2].brush_color(), app[s2].pen_width()),
        (Color::BLUE, 2)
    );
    let out = ccl::rfm::write(&app, f);
    assert!(
        out.contains("Pen.Width = 3")
            && out.contains("Brush.Style = bsCross")
            && out.contains("Brush.Color = clBlue"),
        "{out}"
    );
    assert!(
        !out.contains("BrushColor"),
        "the old names are not written: {out}"
    );
}

#[test]
fn shapes_paint_and_hit_test() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app[f].form.ctl.set_size(100, 100);
    app[f].form.ctl.set_color(Color::WHITE);
    let s = app.create_control::<Shape>(Some(f.id()), f.id());
    app[s].ctl_mut().set_bounds(10, 10, 60, 60);
    app[s].set_shape(ShapeType::Circle);
    app[s].set_brush_color(Color::RED);
    app[s].pen_mut().width = 4;
    assert!(app[s].hit_test(Point::new(30, 30)));
    assert!(!app[s].hit_test(Point::new(1, 1)), "outside the circle");
    app.sync();
    let img = control_image(&app, f.id());
    assert_eq!(img.pixel(40, 40), RED, "the center");
    assert_eq!(img.pixel(40, 11), BLACK, "the pen at the top");
    assert_eq!(img.pixel(12, 12), WHITE, "outside the circle, the form");
}

#[test]
fn images_stretch_proportionally() {
    let mut i = ImageControl::default();
    i.ctl.set_size(100, 50);
    i.set_stretch(true);
    i.set_proportional(true);
    i.set_center(true);
    assert_eq!(i.dest_rect(20, 20, 100, 50), Rect::new(25, 0, 75, 50));
    i.set_stretch(false);
    assert_eq!(
        i.dest_rect(20, 20, 100, 50),
        Rect::new(40, 15, 60, 35),
        "proportional alone only shrinks"
    );
    let mut canvas = i.canvas();
    canvas.fill_rect(Rect::new(0, 0, 10, 10), Color::RED);
    drop(canvas);
    assert_eq!(i.picture().unwrap().pixel(5, 5), RED);
}

#[test]
fn image_on_paint_binds_from_rfm() {
    use std::cell::Cell;
    thread_local! { static PAINTED: Cell<i32> = const { Cell::new(0) }; }
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    app.methods
        .register_paint::<PaintArgs>("ImagePaint", |_app, _sender, c, args| {
            c.text_out(Point::new(0, 0), "drawn", &args.font, Color::BLACK);
            PAINTED.with(|p| p.set(p.get() + 1));
        });
    let f = app.create_form::<Form>();
    let rfm = "object F: Form\n  Width = 200\n  Height = 100\n  object Image1: Image\n    Width = 120\n    Height = 40\n    OnPaint = ImagePaint\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    app.show_form(f);
    let text = app
        .widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f.id())
        .unwrap()
        .to_string();
    assert!(text.contains("drawn"), "{text}");
    assert!(PAINTED.with(|p| p.get()) > 0);
}

#[test]
fn printer_canvas_records_paths_pictures_rotated_text_and_pdf_operators() {
    let mut c = PrinterCanvas::default();
    {
        let mut p = Painter::new(&mut c);
        p.pen = Pen::new(Color::BLUE, 4);
        p.brush.style = BrushStyle::Clear;
        p.round_rect(Rect::new(10, 10, 110, 60), 20, 20);
        p.stretch_draw(Rect::new(0, 0, 50, 50), &Image::filled(2, 2, RED));
        p.font.size = 10;
        p.text_out_rotated(100, 100, "Up", 900);
    }
    let mut pr = ccl::printers::Printer::default();
    pr.begin_doc();
    *pr.canvas() = c;
    let pages = pr.pages();
    let items = &pages[0].items;
    assert!(
        items.iter().any(|i| matches!(
            i,
            PageItem::Path(_, Color::Rgb(0, 0, 255), FillRule::NonZero)
        )),
        "{items:?}"
    );
    assert!(items.iter().any(|i| matches!(i, PageItem::Picture(r, img) if *r == Rect::new(0, 0, 50, 50) && img.width == 2)));
    assert!(
        items
            .iter()
            .any(|i| matches!(i, PageItem::RotatedText(_, t, _, _, 900) if t == "Up"))
    );
    let pdf = String::from_utf8_lossy(&ccl::printers::pdf(&pages, 595, 842, "t")).to_string();
    assert!(
        pdf.contains(" Tm (Up) Tj") && pdf.contains("h f\n"),
        "{pdf}"
    );
    pr.abort();
}
