//! The Picture Editor: a picture property (`Picture`, `Icon`, `Glyph`) from
//! an image file.  Files are read with `ccl::picture::decode`, so the
//! picture keeps the file it came from and the `.rfm` stores that file
//! (a PNG stays compressed, a JPEG stays a JPEG) with its format tag.

use std::path::Path;

use ccl::app::App;
use ccl::dialogs::OpenDialog;
use ccl::extctrls::{ImageControl, Panel};
use ccl::forms::Form;
use ccl::graphics::Image;
use ccl::stdctrls::{Button, Label};
use ccl::types::*;

/// Reads an image file with the picture decoders (keeping the file, for
/// the `.rfm`); PNG, BMP and ICO are read here too when no decoder can.
pub fn load_image_file(path: &Path) -> Result<Image, String> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    ccl::picture::decode(&data)
        .or_else(|e| decode_image(&data).map_err(|_| e))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// What the Picture Editor says of a picture: its format (the file it
/// keeps), its size and how many bytes the `.rfm` stores.
pub fn describe(img: Option<&Image>) -> String {
    let Some(img) = img else {
        return "(None)".into();
    };
    let size = format!("{} x {}", img.width, img.height);
    match img.encoded() {
        Some(e) => format!(
            "{:?} file, {size}, {} bytes stored as is",
            e.format,
            e.payload.len()
        ),
        None => format!("{size} pixels (stored as PNG)"),
    }
}

/// Decodes PNG, BMP or ICO data.
pub fn decode_image(data: &[u8]) -> Result<Image, String> {
    if data.starts_with(b"\x89PNG") {
        decode_png(data)
    } else if data.starts_with(b"BM") {
        decode_dib(data.get(14..).ok_or("truncated bitmap")?, false)
    } else if data.starts_with(&[0, 0, 1, 0]) {
        decode_ico(data)
    } else {
        Err("not a PNG, BMP or ICO image".into())
    }
}

fn decode_png(data: &[u8]) -> Result<Image, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    // Palettes, 16-bit channels and transparency as plain 8-bit RGB(A).
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("image too big")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width as i32, info.height as i32);
    let bytes = &buf[..info.buffer_size()];
    let channels = info.color_type.samples();
    let mut img = Image::new(w, h);
    for (i, px) in bytes.chunks(channels).enumerate().take((w * h) as usize) {
        let (r, g, b, a) = match px {
            [l] => (*l, *l, *l, 255),
            [l, a] => (*l, *l, *l, *a),
            [r, g, b] => (*r, *g, *b, 255),
            [r, g, b, a] => (*r, *g, *b, *a),
            _ => (0, 0, 0, 0),
        };
        img.pixels[i] = u32::from(a) << 24 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
    }
    Ok(img)
}

fn le16(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*d.get(at)?, *d.get(at + 1)?]))
}
fn le32(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *d.get(at)?,
        *d.get(at + 1)?,
        *d.get(at + 2)?,
        *d.get(at + 3)?,
    ]))
}

/// A device-independent bitmap (`BITMAPINFOHEADER` and on): 1, 4, 8, 24
/// and 32 bits per pixel, uncompressed.  In an icon the height counts
/// the AND mask too, which then gives the transparency of images
/// without alpha.
fn decode_dib(d: &[u8], icon: bool) -> Result<Image, String> {
    let bad = || "unsupported bitmap".to_string();
    let header = le32(d, 0).ok_or_else(bad)? as usize;
    let w = le32(d, 4).ok_or_else(bad)? as i32;
    let raw_h = le32(d, 8).ok_or_else(bad)? as i32;
    let bpp = le16(d, 14).ok_or_else(bad)?;
    let compression = le32(d, 16).ok_or_else(bad)?;
    // BI_RGB, or BI_BITFIELDS with the usual masks of a 32-bit image.
    if compression != 0 && !(compression == 3 && bpp == 32) {
        return Err("compressed bitmaps are not supported".into());
    }
    // Sizes from the file are not trusted: no negative width, no
    // `i32::MIN` height, nothing too big to allocate.
    if w <= 0
        || raw_h == 0
        || raw_h == i32::MIN
        || i64::from(w) * i64::from(raw_h.unsigned_abs()) > 1 << 26
    {
        return Err(bad());
    }
    let top_down = raw_h < 0;
    let h = if icon { raw_h.abs() / 2 } else { raw_h.abs() };
    let colors = match le32(d, 32).ok_or_else(bad)? {
        0 if bpp <= 8 => 1usize << bpp,
        n if bpp <= 8 && n > 256 => return Err(bad()),
        n => n as usize,
    };
    let palette_at = header
        + if compression == 3 && header == 40 {
            12
        } else {
            0
        };
    let palette: Vec<u32> = (0..if bpp <= 8 { colors } else { 0 })
        .map(|i| le32(d, palette_at + i * 4).unwrap_or(0) | 0xFF00_0000)
        .collect();
    let pixels_at = palette_at + palette.len() * 4;
    let stride = (w as usize * bpp as usize).div_ceil(32) * 4;
    let mut img = Image::new(w, h);
    let mut any_alpha = false;
    for y in 0..h {
        let row = pixels_at + stride * (if top_down { y } else { h - 1 - y }) as usize;
        for x in 0..w {
            let px = match bpp {
                32 => {
                    let v = le32(d, row + x as usize * 4).ok_or_else(bad)?;
                    any_alpha |= v >> 24 != 0;
                    v
                }
                24 => {
                    let at = row + x as usize * 3;
                    let (b, g, r) = (
                        *d.get(at).ok_or_else(bad)?,
                        *d.get(at + 1).ok_or_else(bad)?,
                        *d.get(at + 2).ok_or_else(bad)?,
                    );
                    0xFF00_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
                }
                1 | 4 | 8 => {
                    let bit = x as usize * bpp as usize;
                    let byte = *d.get(row + bit / 8).ok_or_else(bad)?;
                    let index = (byte >> (8 - bpp as usize - bit % 8)) & ((1u16 << bpp) - 1) as u8;
                    *palette.get(index as usize).ok_or_else(bad)?
                }
                _ => return Err(format!("{bpp}-bit bitmaps are not supported")),
            };
            img.set_pixel(x, y, px);
        }
    }
    if bpp == 32 && !any_alpha {
        // An old 32-bit bitmap: the fourth byte is not alpha.
        for p in &mut img.pixels {
            *p |= 0xFF00_0000;
        }
    }
    if icon && !(bpp == 32 && any_alpha) {
        // The AND mask: 1 is transparent.
        let mask_at = pixels_at + stride * h as usize;
        let mask_stride = (w as usize).div_ceil(32) * 4;
        for y in 0..h {
            let row = mask_at + mask_stride * (if top_down { y } else { h - 1 - y }) as usize;
            for x in 0..w {
                if let Some(byte) = d.get(row + x as usize / 8)
                    && byte & (0x80 >> (x % 8)) != 0
                {
                    img.set_pixel(x, y, 0);
                }
            }
        }
    }
    Ok(img)
}

fn decode_ico(d: &[u8]) -> Result<Image, String> {
    let count = le16(d, 4).ok_or("truncated icon")? as usize;
    // The biggest image (0 in the directory means 256).
    let best = (0..count)
        .filter_map(|i| {
            let e = 6 + i * 16;
            let w = match *d.get(e)? {
                0 => 256,
                n => n as u32,
            };
            let bpp = le16(d, e + 6)?;
            Some((
                w * 1000 + u32::from(bpp),
                le32(d, e + 8)? as usize,
                le32(d, e + 12)? as usize,
            ))
        })
        .max_by_key(|(score, ..)| *score)
        .ok_or("an icon without images")?;
    let (_, size, offset) = best;
    let image = d.get(offset..offset + size).ok_or("truncated icon")?;
    if image.starts_with(b"\x89PNG") {
        decode_png(image)
    } else {
        decode_dib(image, true)
    }
}

/// The Picture Editor: `Some(new picture)` when the user pressed OK
/// (`Some(None)`: cleared), `None` when canceled.
pub fn picture_editor_dialog(
    app: &mut App,
    title: &str,
    current: Option<Image>,
) -> Option<Option<Image>> {
    let f = app.create_form::<Form>();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(460, 340);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let me = f.id();
    let buttons = app.create_control::<Panel>(Some(me), me);
    {
        let p = app.get_mut::<Panel>(buttons).unwrap();
        p.ctl.set_width(110);
        p.ctl.set_align(Align::Right);
        p.bevel_outer = BevelKind::None;
    }
    let frame = app.create_control::<Panel>(Some(me), me);
    {
        let p = app.get_mut::<Panel>(frame).unwrap();
        p.ctl.set_align(Align::Client);
        p.bevel_outer = BevelKind::Lowered;
        p.border_width = 8;
        p.ctl.set_color(Color::WINDOW);
    }
    let info = app.create_control::<Label>(Some(me), frame.id());
    app[info].ctl.set_align(Align::Bottom);
    let preview = app.create_control::<ImageControl>(Some(me), frame.id());
    {
        let p = app.get_mut::<ImageControl>(preview).unwrap();
        p.ctl.set_align(Align::Client);
        p.center = true;
    }
    let show = move |app: &mut App, img: Option<Image>| {
        app[info].set_caption(describe(img.as_ref()));
        if let Some(p) = app.get_mut::<ImageControl>(preview) {
            p.set_picture(img);
        }
    };
    show(app, current.clone());
    let picture = std::rc::Rc::new(std::cell::RefCell::new(current));
    let mut y = 46;
    let mut button = |app: &mut App, caption: &str, result: ModalResult| {
        let b = app.create_control::<Button>(Some(me), buttons.id());
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(12, y, 86, 26);
        y += 34;
        b
    };
    use super::iconbar::{self, tool};
    let pbar = iconbar::icon_bar(
        app,
        me,
        buttons.id(),
        "Pic",
        vec![
            tool(
                "load",
                "folder-open",
                "Load",
                "",
                "choose a picture file (PNG, BMP, ICO, ...) to use",
            ),
            tool("clear", "eraser", "Clear", "", "remove the picture"),
        ],
    );
    pbar.place(app, Rect::bounds(10, 8, pbar.width, 30));
    let tbn = |app: &App, n: &str| {
        pbar.button(app, n)
            .expect("picture tool")
            .typed::<ccl::comctrls::ToolButton>()
    };
    let load = tbn(app, "load");
    let clear = tbn(app, "clear");
    button(app, "OK", ModalResult::Ok);
    button(app, "Cancel", ModalResult::Cancel);
    {
        let picture = picture.clone();
        app[load].ctl.on_click.set(move |app, _, _| {
            let dlg = app.create::<OpenDialog>(Some(me));
            app[dlg].dlg.title = "Load Picture".into();
            app[dlg].dlg.filter = ccl::picture::ImageFormat::dialog_filter().into();
            let chosen = app
                .with_taken_as::<OpenDialog, _>(dlg, |app, d| {
                    d.execute(app).then(|| d.dlg.file_name.clone())
                })
                .flatten();
            app.destroy(dlg);
            let Some(file) = chosen else { return };
            match load_image_file(Path::new(&file)) {
                Ok(img) => {
                    *picture.borrow_mut() = Some(img.clone());
                    show(app, Some(img));
                }
                Err(e) => app.show_message(&e),
            }
        });
    }
    {
        let picture = picture.clone();
        app[clear].ctl.on_click.set(move |app, _, _| {
            *picture.borrow_mut() = None;
            show(app, None);
        });
    }
    app.sync();
    let r = app.show_modal(me);
    app.destroy(f);
    (r == ModalResult::Ok).then(|| picture.borrow().clone())
}

/// The ImageList Editor: the images of a list of `size`, to add (from
/// files, scaled to the size), remove, reorder and clear.  Returns the new
/// images when the user pressed OK.
pub fn image_list_dialog(
    app: &mut App,
    title: &str,
    images: Vec<Image>,
    size: (i32, i32),
) -> Option<Vec<Image>> {
    use ccl::stdctrls::ListBox;
    let f = app.create_form::<Form>();
    let me = f.id();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(500, 360);
        form.form.set_position(Position::MainFormCenter);
    }
    let images = std::rc::Rc::new(std::cell::RefCell::new(images));
    let list = app.create_control::<ListBox>(Some(me), me);
    {
        let l = app.get_mut::<ListBox>(list).unwrap();
        l.ctl.set_bounds(12, 12, 200, 300);
        l.ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Bottom,
        ]));
    }
    let frame = app.create_control::<Panel>(Some(me), me);
    {
        let p = app.get_mut::<Panel>(frame).unwrap();
        p.ctl.set_bounds(224, 12, 160, 160);
        p.bevel_outer = BevelKind::Lowered;
        p.ctl.set_color(Color::WINDOW);
    }
    let preview = app.create_control::<ImageControl>(Some(me), frame.id());
    {
        let p = app.get_mut::<ImageControl>(preview).unwrap();
        p.ctl.set_align(Align::Client);
        p.center = true;
    }
    let info = app.create_control::<Label>(Some(me), me);
    app[info].ctl.set_bounds(224, 180, 160, 20);
    app[info].set_caption(format!("Images are {} x {}.", size.0, size.1));
    // The list and the preview from `images` (`select`: the item to show).
    let show = {
        let images = images.clone();
        move |app: &mut App, select: i32| {
            let imgs = images.borrow();
            let n = imgs.len() as i32;
            if let Some(l) = app.get_mut::<ListBox>(list) {
                {
                    let mut items = l.items_mut();
                    items.clear();
                    for (i, img) in imgs.iter().enumerate() {
                        items.add(format!("{i}   ({} x {})", img.width, img.height));
                    }
                }
                l.set_item_index(if n == 0 { -1 } else { select.clamp(0, n - 1) });
            }
            let shown = usize::try_from(select.clamp(0, (n - 1).max(0)))
                .ok()
                .and_then(|i| imgs.get(i))
                .map(|img| img.scaled(img.width * 4, img.height * 4));
            if let Some(p) = app.get_mut::<ImageControl>(preview) {
                p.set_picture(shown);
            }
        }
    };
    let show = std::rc::Rc::new(show);
    show(app, 0);
    {
        // Choosing an item shows it (the list stays as it is).
        let images = images.clone();
        app[list].on_selection_change.set(move |app, sender, _| {
            let i = sender
                .downcast_mut::<ListBox>()
                .map_or(-1, |l| l.item_index());
            let shown = usize::try_from(i)
                .ok()
                .and_then(|i| images.borrow().get(i).cloned())
                .map(|img| img.scaled(img.width * 4, img.height * 4));
            if let Some(p) = app.get_mut::<ImageControl>(preview) {
                p.set_picture(shown);
            }
        });
    }
    let button = |app: &mut App, caption: &str, x: i32, y: i32, result: ModalResult| {
        let b = app.create_control::<Button>(Some(me), me);
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, y, 86, 26);
        b
    };
    use super::iconbar::{self, SEP, tool};
    let lbar = iconbar::icon_bar(
        app,
        me,
        me,
        "ImgList",
        vec![
            tool(
                "add",
                "image-plus",
                "Add Images",
                "",
                "add one or more picture files to the list",
            ),
            tool(
                "replace",
                "image-up",
                "Replace Image",
                "",
                "replace the selected image with a picture file",
            ),
            tool(
                "delete",
                "trash",
                "Delete Image",
                "",
                "remove the selected image from the list",
            ),
            tool(
                "clear",
                "eraser",
                "Clear List",
                "",
                "remove every image from the list",
            ),
            SEP,
            tool(
                "up",
                "arrow-up",
                "Move Up",
                "",
                "move the selected image one place up",
            ),
            tool(
                "down",
                "arrow-down",
                "Move Down",
                "",
                "move the selected image one place down",
            ),
        ],
    );
    lbar.place(app, Rect::bounds(224, 206, lbar.width, 30));
    let tbn = |app: &App, n: &str| {
        lbar.button(app, n)
            .expect("image list tool")
            .typed::<ccl::comctrls::ToolButton>()
    };
    let (add, replace, delete, clear, up, down) = (
        tbn(app, "add"),
        tbn(app, "replace"),
        tbn(app, "delete"),
        tbn(app, "clear"),
        tbn(app, "up"),
        tbn(app, "down"),
    );
    button(app, "OK", 300, 316, ModalResult::Ok);
    button(app, "Cancel", 392, 316, ModalResult::Cancel);
    let selected = move |app: &App| app.get::<ListBox>(list).map_or(-1, |l| l.item_index());
    // Image files picked in an Open dialog (`many`: several).
    let pick_files = move |app: &mut App, title: &str, many: bool| -> Vec<String> {
        let dlg = app.create::<OpenDialog>(Some(me));
        app[dlg].dlg.title = title.into();
        app[dlg].dlg.filter =
            "Images (*.png;*.bmp;*.ico)|*.png;*.bmp;*.ico|All files (*.*)|*.*".into();
        if many {
            app[dlg]
                .dlg
                .options
                .include(ccl::dialogs::OpenOption::AllowMultiSelect);
        }
        let chosen = app
            .with_taken_as::<OpenDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.files.to_vec())
            })
            .flatten()
            .unwrap_or_default();
        app.destroy(dlg);
        chosen
    };
    {
        let (images, show) = (images.clone(), show.clone());
        app[add].ctl.on_click.set(move |app, _, _| {
            let chosen = pick_files(app, "Add Images", true);
            let mut errors = Vec::new();
            for file in chosen {
                match load_image_file(Path::new(&file)) {
                    Ok(img) => {
                        // A strip of several images (width a multiple of
                        // the list's) adds each of them.
                        let (w, h) = size;
                        if w > 0 && img.height == h && img.width > w && img.width % w == 0 {
                            let mut tmp = ccl::imglist::ImageList::default();
                            tmp.width = w;
                            tmp.height = h;
                            tmp.set_strip(Some(img));
                            images.borrow_mut().extend(
                                (0..tmp.count() as i32).filter_map(|i| tmp.get(i).cloned()),
                            );
                        } else {
                            images
                                .borrow_mut()
                                .push(if img.width == w && img.height == h {
                                    img
                                } else {
                                    img.scaled(w, h)
                                });
                        }
                    }
                    Err(e) => errors.push(e),
                }
            }
            let n = images.borrow().len() as i32;
            show(app, n - 1);
            if !errors.is_empty() {
                app.show_message(&errors.join("\n"));
            }
        });
    }
    {
        let (images, show) = (images.clone(), show.clone());
        app[delete].ctl.on_click.set(move |app, _, _| {
            let i = selected(app);
            if let Ok(k) = usize::try_from(i) {
                let mut imgs = images.borrow_mut();
                if k < imgs.len() {
                    imgs.remove(k);
                }
            }
            show(app, i);
        });
    }
    {
        let (images, show) = (images.clone(), show.clone());
        app[up].ctl.on_click.set(move |app, _, _| {
            let i = selected(app);
            if i > 0 {
                images.borrow_mut().swap(i as usize, i as usize - 1);
                show(app, i - 1);
            }
        });
    }
    {
        let (images, show) = (images.clone(), show.clone());
        app[replace].ctl.on_click.set(move |app, _, _| {
            let i = selected(app);
            let Ok(k) = usize::try_from(i) else { return };
            let Some(file) = pick_files(app, "Replace the Image", false)
                .into_iter()
                .next()
            else {
                return;
            };
            match load_image_file(Path::new(&file)) {
                Ok(img) => {
                    let (w, h) = size;
                    if let Some(slot) = images.borrow_mut().get_mut(k) {
                        *slot = if img.width == w && img.height == h {
                            img
                        } else {
                            img.scaled(w, h)
                        };
                    }
                    show(app, i);
                }
                Err(e) => app.show_message(&e),
            }
        });
    }
    {
        let (images, show) = (images.clone(), show.clone());
        app[down].ctl.on_click.set(move |app, _, _| {
            let i = selected(app);
            let n = images.borrow().len() as i32;
            if i >= 0 && i + 1 < n {
                images.borrow_mut().swap(i as usize, i as usize + 1);
                show(app, i + 1);
            }
        });
    }
    {
        let (images, show) = (images.clone(), show.clone());
        app[clear].ctl.on_click.set(move |app, _, _| {
            images.borrow_mut().clear();
            show(app, -1);
        });
    }
    app.sync();
    let r = app.show_modal(me);
    app.destroy(f);
    (r == ModalResult::Ok).then(|| images.borrow().clone())
}

/// The ImageIndex picker: the images of a list as a grid of tiles to click
/// (double click or OK picks), and None for -1.  The index chosen, or
/// `None` when canceled.
pub fn image_index_dialog(
    app: &mut App,
    title: &str,
    images: Vec<Image>,
    current: i32,
) -> Option<i32> {
    use ccl::controls::ControlAccess;
    use ccl::extctrls::PaintBox;
    use std::cell::Cell;
    use std::rc::Rc;
    const TILE: i32 = 52;
    const COLS: i32 = 8;
    let f = app.create_form::<Form>();
    let me = f.id();
    let rows = (images.len() as i32 + COLS - 1) / COLS;
    let grid_h = (rows.max(1) * TILE).clamp(TILE, TILE * 6);
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(COLS * TILE + 40, grid_h + 110);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let chosen = Rc::new(Cell::new(current.clamp(-1, images.len() as i32 - 1)));
    let note = app.create_control::<Label>(Some(me), me);
    app[note].ctl.set_bounds(12, grid_h + 30, 200, 20);
    let describe = {
        let n = images.len();
        move |i: i32| {
            if i < 0 {
                "None (-1)".to_string()
            } else {
                format!("Image {i} of {n}")
            }
        }
    };
    app[note].set_caption(describe(chosen.get()));
    let frame = app.create_control::<Panel>(Some(me), me);
    {
        let p = app.get_mut::<Panel>(frame).unwrap();
        p.ctl.set_bounds(12, 12, COLS * TILE + 4, grid_h + 4);
        p.bevel_outer = BevelKind::Lowered;
        p.ctl.set_color(Color::WINDOW);
    }
    let grid = app.create_control::<PaintBox>(Some(me), frame.id());
    {
        let (chosen, images) = (chosen.clone(), Rc::new(images.clone()));
        let pb = app.get_mut::<PaintBox>(grid).unwrap();
        pb.ctl_mut().set_align(Align::Client);
        pb.ctl_mut().set_color(Color::WINDOW);
        pb.on_paint = Some(Rc::new(move |c, info| {
            for (i, img) in images.iter().enumerate() {
                let (col, row) = (i as i32 % COLS, i as i32 / COLS);
                let r = Rect::bounds(col * TILE, row * TILE, TILE, TILE);
                if i as i32 == chosen.get() {
                    c.fill_rect(r.inflate(-1, -1), Color::Rgb(204, 228, 247));
                    c.frame_rect(r.inflate(-1, -1), Color::Rgb(0, 120, 215));
                }
                // Small images twice as big, so they can be told apart.
                let shown = if img.width <= 24 && img.height <= 24 {
                    img.scaled(img.width * 2, img.height * 2)
                } else {
                    img.clone()
                };
                c.draw_image(
                    Point::new(r.left + (TILE - shown.width) / 2, r.top + 3),
                    &shown,
                );
                c.text_rect(
                    Rect::new(r.left, r.bottom - 15, r.right, r.bottom - 1),
                    &i.to_string(),
                    &info.font,
                    Color::GRAY_TEXT,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
        }));
    }
    let tile_at = {
        let n = images.len() as i32;
        move |x: i32, y: i32| -> Option<i32> {
            let i = (y / TILE) * COLS + x / TILE;
            (x >= 0 && y >= 0 && x < COLS * TILE && i < n).then_some(i)
        }
    };
    {
        let chosen = chosen.clone();
        app[grid].ctl_mut().on_mouse_down.set(
            move |app, sender, args: &mut ccl::messages::MouseArgs| {
                if let Some(i) = tile_at(args.x, args.y) {
                    chosen.set(i);
                    if let Some(p) = sender.downcast_mut::<PaintBox>() {
                        p.ctl_mut().invalidate()
                    }
                    app[note].set_caption(describe(i));
                }
            },
        );
    }
    app[grid].ctl_mut().on_dbl_click.set(move |app, _, _| {
        if let Some(form) = app.get_mut::<Form>(me) {
            form.form.set_modal_result(ModalResult::Ok);
        }
    });
    let button = |app: &mut App, caption: &str, x: i32, result: ModalResult| {
        let b = app.create_control::<Button>(Some(me), me);
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, grid_h + 26, 86, 26);
        b
    };
    let right = COLS * TILE + 16;
    let none = button(app, "&None", right - 276, ModalResult::None);
    button(app, "OK", right - 184, ModalResult::Ok);
    button(app, "Cancel", right - 92, ModalResult::Cancel);
    {
        let chosen = chosen.clone();
        app[none].on_click.set(move |app, _, _| {
            chosen.set(-1);
            if let Some(form) = app.get_mut::<Form>(me) {
                form.form.set_modal_result(ModalResult::Ok);
            }
        });
    }
    app.sync();
    let r = app.show_modal(me);
    app.destroy(f);
    (r == ModalResult::Ok).then(|| chosen.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_bmp_and_ico_decode_to_the_same_pixels() {
        // A 2x2 PNG: red, green / blue, transparent.
        let mut png_data = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_data, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0])
                .unwrap();
        }
        let want = [0xFFFF_0000, 0xFF00_FF00, 0xFF00_00FF, 0];
        assert_eq!(decode_image(&png_data).unwrap().pixels, want);
        // The same as a 24-bit BMP (bottom-up rows, padded to 4 bytes);
        // no transparency there.
        let mut bmp = b"BM".to_vec();
        bmp.extend([0u8; 12]);
        let mut dib = Vec::new();
        dib.extend(40u32.to_le_bytes());
        dib.extend(2i32.to_le_bytes());
        dib.extend(2i32.to_le_bytes());
        dib.extend(1u16.to_le_bytes());
        dib.extend(24u16.to_le_bytes());
        dib.extend([0u8; 24]);
        dib.extend([255, 0, 0, 0, 0, 0, 0, 0]); // blue, black
        dib.extend([0, 0, 255, 0, 255, 0, 0, 0]); // red, green
        bmp.extend(&dib);
        assert_eq!(
            decode_image(&bmp).unwrap().pixels,
            [0xFFFF_0000, 0xFF00_FF00, 0xFF00_00FF, 0xFF00_0000]
        );
        // An icon holding the PNG.
        let mut ico = vec![0, 0, 1, 0, 1, 0, 2, 2, 0, 0, 1, 0, 32, 0];
        ico.extend((png_data.len() as u32).to_le_bytes());
        ico.extend(22u32.to_le_bytes());
        ico.extend(&png_data);
        assert_eq!(decode_image(&ico).unwrap().pixels, want);
        // Pictures survive the .rfm data round trip.
        let img = decode_image(&png_data).unwrap();
        assert_eq!(Image::from_data(&img.to_data()), Some(img));
        // A loaded file keeps its bytes: the .rfm stores the PNG itself.
        let dir = std::env::temp_dir().join(format!("rs_picture_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("p.png");
        std::fs::write(&f, &png_data).unwrap();
        let loaded = load_image_file(&f).unwrap();
        assert_eq!(loaded.pixels, want);
        let e = loaded.encoded().expect("the file is kept");
        assert_eq!(
            (e.format, &e.data[e.payload.clone()]),
            (ccl::picture::ImageFormat::Png, png_data.as_slice())
        );
        assert!(
            describe(Some(&loaded)).starts_with("Png file, 2 x 2"),
            "{}",
            describe(Some(&loaded))
        );
        assert_eq!(describe(None), "(None)");
        let _ = std::fs::remove_dir_all(dir);
    }
}
