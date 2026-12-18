//! The ImageList editor (Delphi's): the images of a list with their
//! names, added from files (any format the picture decoders read; a strip
//! as wide as several images adds each of them), replaced, renamed,
//! reordered, deleted and exported.  OK or Apply sets the list through the
//! designer, one undo step.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::dialogs::{OpenDialog, OpenOption, SaveDialog};
use ccl::extctrls::{ImageControl, Panel};
use ccl::graphics::Image;
use ccl::imglist::ImageList;
use ccl::stdctrls::{Button, Edit, Label, ListBox};
use ccl::types::*;

use super::super::DesignSurface;
use super::ui;

/// An image of the list and its name.
pub type Entry = (Image, String);

/// The images and names of image list `id`.
pub fn entries(app: &App, id: ComponentId) -> Vec<Entry> {
    app.get::<ImageList>(id)
        .map(|l| {
            (0..l.count() as i32)
                .filter_map(|i| l.get(i).map(|img| (img.clone(), l.name(i).to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// The images a file adds to a list of `size`, named after the file (a
/// strip's images `name_1`, `name_2`, ...).
pub fn load_file(path: &Path, size: (i32, i32)) -> Result<Vec<Entry>, String> {
    let mut tmp = ImageList::default();
    tmp.width = size.0;
    tmp.height = size.1;
    tmp.add_from_file(path)?;
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let n = tmp.count();
    Ok((0..n as i32)
        .filter_map(|i| tmp.get(i).cloned())
        .enumerate()
        .map(|(i, img)| {
            (
                img,
                if n == 1 {
                    stem.clone()
                } else {
                    format!("{stem}_{}", i + 1)
                },
            )
        })
        .collect())
}

/// Sets image list `id` to `list` through the designer: one undo step,
/// nothing when it is the same.  Whether it changed.
pub fn apply(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    list: &[Entry],
) -> Result<bool, String> {
    let (w, h) = app
        .get::<ImageList>(id)
        .map(|l| (l.width, l.height))
        .ok_or("not an image list")?;
    let fitted: Vec<Entry> = list
        .iter()
        .map(|(img, n)| {
            (
                if (img.width == w && img.height == h) || ccl::icons::image_icon(img).is_some() {
                    img.clone()
                } else {
                    img.scaled_smooth(w, h)
                },
                n.clone(),
            )
        })
        .collect();
    if entries(app, id) == fitted {
        return Ok(false);
    }
    s.checkpoint(app);
    if let Some(l) = app.get_mut::<ImageList>(id) {
        l.clear();
        for (img, name) in fitted {
            // A bundled icon stays one (re-rendered at every DPI, streamed
            // by name).
            let i = match ccl::icons::image_icon(&img) {
                Some(icon) => l.add_icon_name(&icon.spec()),
                None => -1,
            };
            if i < 0 {
                l.add_named(&name, img);
            } else {
                l.set_name(i, &name);
            }
        }
    }
    s.after_change(app);
    Ok(true)
}

/// A file picked in an Open dialog (`many`: several) of `owner`.
fn pick_files(app: &mut App, owner: ComponentId, title: &str, many: bool) -> Vec<String> {
    let dlg = app.create::<OpenDialog>(Some(owner));
    app[dlg].dlg.title = title.into();
    app[dlg].dlg.filter = ccl::picture::ImageFormat::dialog_filter().into();
    if many {
        app[dlg].dlg.options.include(OpenOption::AllowMultiSelect);
    }
    let chosen = app
        .with_taken_as::<OpenDialog, _>(dlg, |app, d| d.execute(app).then(|| d.dlg.files.to_vec()))
        .flatten()
        .unwrap_or_default();
    app.destroy(dlg);
    chosen
}

/// The ImageList editor of `target`.
pub fn editor_dialog(app: &mut App, surface: ComponentId, root: ComponentId, target: ComponentId) {
    const W: i32 = 640;
    let Some(size) = app.get::<ImageList>(target).map(|l| (l.width, l.height)) else {
        return;
    };
    let name = app
        .get_dyn(target)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let cur = super::collection::finder(app, root, target);
    let fid = ui::form(app, &format!("{name} - ImageList Editor"), W, 470);
    let bottom = ui::panel(app, fid, fid, Align::Bottom, 44);
    let side = ui::panel(app, fid, fid, Align::Right, 300);
    let (left, _) = ui::area(
        app,
        fid,
        fid,
        Align::Client,
        0,
        &format!("Images ({} x {}):", size.0, size.1),
    );
    let list = app.create_control::<ListBox>(Some(fid), left).id();
    app.get_mut::<ListBox>(list)
        .unwrap()
        .ctl
        .set_align(Align::Client);
    let frame = app.create_control::<Panel>(Some(fid), side).id();
    {
        let p = app.get_mut::<Panel>(frame).unwrap();
        p.ctl.set_bounds(10, 8, 136, 136);
        p.bevel_outer = BevelKind::Lowered;
        p.ctl.set_color(Color::WINDOW);
    }
    let preview = app.create_control::<ImageControl>(Some(fid), frame).id();
    {
        let p = app.get_mut::<ImageControl>(preview).unwrap();
        p.ctl.set_align(Align::Client);
        p.center = true;
    }
    let info = ui::label(app, fid, side, "", 154, 10, 140);
    if let Some(l) = app.get_mut::<Label>(info) {
        l.ctl.set_height(60);
        l.set_word_wrap(true);
    }
    ui::label(app, fid, side, "Name", 10, 152, 100);
    let name_e = app.create_control::<Edit>(Some(fid), side).id();
    app.get_mut::<Edit>(name_e)
        .unwrap()
        .ctl
        .set_bounds(10, 171, 280, 23);

    let state: Rc<RefCell<Vec<Entry>>> = Rc::new(RefCell::new(entries(app, target)));
    let selected = move |app: &App| app.get::<ListBox>(list).map_or(-1, |l| l.item_index());
    let show: super::collection::ShowAt = {
        let state = state.clone();
        Rc::new(move |app: &mut App, sel: i32| {
            let s = state.borrow();
            let labels: Vec<String> = s
                .iter()
                .enumerate()
                .map(|(i, (img, n))| {
                    if n.is_empty() {
                        format!("{i}   ({} x {})", img.width, img.height)
                    } else {
                        format!("{i}   {n}")
                    }
                })
                .collect();
            let sel = if s.is_empty() {
                -1
            } else {
                sel.clamp(0, s.len() as i32 - 1)
            };
            if let Some(l) = app.get_mut::<ListBox>(list) {
                if l.items().as_slice() != labels.as_slice() {
                    l.items_mut().set_from_vec(labels);
                }
                l.set_item_index(sel);
            }
            let entry = usize::try_from(sel).ok().and_then(|i| s.get(i)).cloned();
            let big = entry.as_ref().map(|(img, _)| {
                let k = (128 / img.width.max(img.height).max(1)).clamp(1, 8);
                img.scaled(img.width * k, img.height * k)
            });
            if let Some(p) = app.get_mut::<ImageControl>(preview) {
                p.set_picture(big);
            }
            let text = match &entry {
                Some((img, _)) => match ccl::icons::image_icon(img) {
                    Some(icon) => format!(
                        "Image {sel} of {}\nIcon {} ({} x {}, sharp at every DPI)",
                        s.len(),
                        icon.spec(),
                        img.width,
                        img.height
                    ),
                    None => format!(
                        "Image {sel} of {}\n{} x {} pixels",
                        s.len(),
                        img.width,
                        img.height
                    ),
                },
                None => format!(
                    "No images.\nAdd... reads PNG, JPEG, GIF, BMP, ICO, SVG; a strip {} high is cut into images.",
                    size.1
                ),
            };
            if let Some(l) = app.get_mut::<Label>(info) {
                l.set_caption(text);
            }
            if let Some(e) = app.get_mut::<Edit>(name_e) {
                let n = entry.map(|(_, n)| n).unwrap_or_default();
                if e.text() != n {
                    e.set_text(n);
                }
                e.ctl.set_enabled(sel >= 0);
            }
        })
    };
    {
        let show = show.clone();
        app.get_mut::<ListBox>(list)
            .unwrap()
            .on_selection_change
            .set(move |app, sender, _| {
                let sel = sender
                    .downcast_ref::<ListBox>()
                    .map_or(-1, |l| l.item_index());
                let (lid, show) = (sender.base().id(), show.clone());
                app.defer_until_back(lid, move |app| show(app, sel));
            });
    }
    {
        let state = state.clone();
        app.get_mut::<Edit>(name_e)
            .unwrap()
            .on_change
            .set(move |app, sender, _| {
                let text = sender
                    .downcast_ref::<Edit>()
                    .map(|e| e.text().trim().to_string())
                    .unwrap_or_default();
                let sel = selected(app);
                let old = usize::try_from(sel).ok().and_then(|i| {
                    state
                        .borrow_mut()
                        .get_mut(i)
                        .map(|e| std::mem::replace(&mut e.1, text.clone()))
                });
                if let Some(slot) = old
                    && slot != text
                    && let Some(l) = app.get_mut::<ListBox>(list)
                {
                    let mut labels = l.items().to_vec();
                    if let Some(line) = labels.get_mut(sel as usize) {
                        *line = format!("{sel}   {text}");
                    }
                    l.items_mut().set_from_vec(labels);
                    l.set_item_index(sel);
                }
            });
    }
    // The buttons.
    type Act = fn(&mut App, ComponentId, &RefCell<Vec<Entry>>, i32, (i32, i32)) -> Option<i32>;
    let acts: [(&str, &str, Act); 8] = [
        (
            "Add &Icon...",
            "Adds a bundled icon (sharp at every DPI)",
            |app, _, st, _, size| {
                let spec = super::super::icon_picker::icon_picker_dialog(
                    app,
                    "Icon Picker - add to the image list",
                    "",
                )?;
                let mut tmp = ImageList::default();
                tmp.width = size.0;
                tmp.height = size.1;
                let i = tmp.add_icon_name(&spec);
                let img = tmp.get(i)?.clone();
                st.borrow_mut().push((img, tmp.name(i).to_string()));
                if let Some(icon) = ccl::icons::find(&spec) {
                    super::super::icon_picker::note_used(icon.name());
                }
                Some(st.borrow().len() as i32 - 1)
            },
        ),
        (
            "&Add...",
            "Adds images from files",
            |app, fid, st, _, size| {
                let mut errors = Vec::new();
                for f in pick_files(app, fid, "Add Images", true) {
                    match load_file(Path::new(&f), size) {
                        Ok(v) => st.borrow_mut().extend(v),
                        Err(e) => errors.push(e),
                    }
                }
                if !errors.is_empty() {
                    app.show_message(&errors.join("\n"));
                }
                Some(st.borrow().len() as i32 - 1)
            },
        ),
        (
            "&Replace...",
            "Replaces the image from a file",
            |app, fid, st, sel, size| {
                let i = usize::try_from(sel).ok()?;
                let f = pick_files(app, fid, "Replace the Image", false)
                    .into_iter()
                    .next()?;
                match load_file(Path::new(&f), size) {
                    Ok(v) => {
                        if let (Some(slot), Some((img, _))) =
                            (st.borrow_mut().get_mut(i), v.into_iter().next())
                        {
                            slot.0 = img;
                        }
                    }
                    Err(e) => app.show_message(&e),
                }
                Some(sel)
            },
        ),
        (
            "&Delete",
            "Deletes the image (the indexes after it move down)",
            |_, _, st, sel, _| {
                let i = usize::try_from(sel)
                    .ok()
                    .filter(|i| *i < st.borrow().len())?;
                st.borrow_mut().remove(i);
                Some(sel)
            },
        ),
        ("&Clear", "Deletes every image", |app, _, st, _, _| {
            if st.borrow().is_empty()
                || app.message_dlg(
                    "ImageList Editor",
                    "Delete every image?",
                    MsgDlgType::Confirmation,
                    MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                ) != ModalResult::Yes
            {
                return None;
            }
            st.borrow_mut().clear();
            Some(-1)
        }),
        (
            "Move &Up",
            "Gives the image the index before",
            |_, _, st, sel, _| {
                let i = usize::try_from(sel)
                    .ok()
                    .filter(|i| *i > 0 && *i < st.borrow().len())?;
                st.borrow_mut().swap(i, i - 1);
                Some(sel - 1)
            },
        ),
        (
            "Move Do&wn",
            "Gives the image the index after",
            |_, _, st, sel, _| {
                let i = usize::try_from(sel)
                    .ok()
                    .filter(|i| i + 1 < st.borrow().len())?;
                st.borrow_mut().swap(i, i + 1);
                Some(sel + 1)
            },
        ),
        (
            "&Export...",
            "Saves the image to a file (PNG, BMP, ICO)",
            |app, fid, st, sel, _| {
                let (img, name) = usize::try_from(sel)
                    .ok()
                    .and_then(|i| st.borrow().get(i).cloned())?;
                let dlg = app.create::<SaveDialog>(Some(fid));
                app[dlg].dlg.title = "Export the Image".into();
                app[dlg].dlg.filter =
                    "PNG (*.png)|*.png|Bitmap (*.bmp)|*.bmp|Icon (*.ico)|*.ico".into();
                app[dlg].dlg.file_name = if name.is_empty() {
                    format!("image{sel}.png")
                } else {
                    format!("{name}.png")
                };
                let file = app
                    .with_taken_as::<SaveDialog, _>(dlg, |app, d| {
                        d.execute(app).then(|| d.dlg.file_name.clone())
                    })
                    .flatten();
                app.destroy(dlg);
                if let Some(file) = file
                    && let Err(e) = ccl::picture::save_image(&img, &file)
                {
                    app.show_message(&e);
                }
                None
            },
        ),
    ];
    let icons = [
        "image-plus",
        "file-plus",
        "replace",
        "trash",
        "eraser",
        "arrow-up",
        "arrow-down",
        "file-down",
    ];
    let names = [
        "icon", "add", "replace", "delete", "clear", "up", "down", "export",
    ];
    let ibar = {
        use super::super::iconbar::{self, SEP, tool};
        let mut tools = Vec::new();
        for (i, (caption, hint, _)) in acts.iter().enumerate() {
            if matches!(i, 3 | 5 | 7) {
                tools.push(SEP);
            }
            let mut tip = hint.to_string();
            if let Some(c) = tip.get_mut(..1) {
                c.make_ascii_lowercase();
            }
            tools.push(tool(names[i], icons[i], *caption, "", tip));
        }
        iconbar::icon_bar(app, fid, side, "ImgList", tools)
    };
    ibar.place(app, Rect::bounds(6, 206, ibar.width.min(288), 30));
    for (i, (_, _, act)) in acts.into_iter().enumerate() {
        let (state, show) = (state.clone(), show.clone());
        let bid = ibar.bar;
        ibar.on(app, names[i], move |app| {
            let (state, show) = (state.clone(), show.clone());
            app.defer_until_back(bid, move |app| {
                let sel = selected(app);
                if let Some(next) = act(app, fid, &state, sel, size) {
                    show(app, next);
                }
            });
        });
    }
    // OK, Cancel, Apply.
    let commit: Rc<dyn Fn(&mut App) -> bool> = {
        let (state, cur) = (state.clone(), cur.clone());
        Rc::new(move |app: &mut App| {
            let list = state.borrow().clone();
            let t = cur(app);
            match app.with_taken_as::<DesignSurface, _>(surface, |app, s| apply(app, s, t, &list)) {
                Some(Err(e)) => {
                    app.show_message(&e);
                    false
                }
                _ => true,
            }
        })
    };
    for (i, (caption, result)) in [
        ("OK", ModalResult::Ok),
        ("Cancel", ModalResult::Cancel),
        ("&Apply", ModalResult::None),
    ]
    .into_iter()
    .enumerate()
    {
        let b = ui::button(
            app,
            fid,
            bottom,
            caption,
            Rect::bounds(W - 16 - 3 * 90 + i as i32 * 90, 9, 84, 26),
            "",
        );
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
        if result == ModalResult::None {
            let commit = commit.clone();
            btn.ctl.on_click.set(move |app, sender, _| {
                let (bid, commit) = (sender.base().id(), commit.clone());
                app.defer_until_back(bid, move |app| {
                    commit(app);
                });
            });
        }
    }
    ui::label(
        app,
        fid,
        bottom,
        "OK and Apply are one undo step of the form.",
        10,
        14,
        300,
    );
    show(app, 0);
    app.sync();
    app.set_focus(list);
    if app.show_modal(fid) == ModalResult::Ok {
        commit(app);
    }
    app.destroy(fid);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strip_file_adds_named_images() {
        let dir = std::env::temp_dir().join(format!("rs_imglist_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut strip = Image::new(48, 16);
        for x in 0..48 {
            for y in 0..16 {
                strip.set_pixel(
                    x,
                    y,
                    if x < 16 {
                        0xFFFF_0000
                    } else if x < 32 {
                        0xFF00_FF00
                    } else {
                        0xFF00_00FF
                    },
                );
            }
        }
        let f = dir.join("arrows.png");
        ccl::picture::save_image(&strip, &f).unwrap();
        let v = load_file(&f, (16, 16)).unwrap();
        assert_eq!(
            v.iter().map(|e| e.1.as_str()).collect::<Vec<_>>(),
            ["arrows_1", "arrows_2", "arrows_3"]
        );
        assert_eq!(v[1].0.pixel(3, 3), 0xFF00_FF00);
        // Another size: one image, scaled.
        let v = load_file(&f, (24, 24)).unwrap();
        assert_eq!((v.len(), v[0].1.as_str(), v[0].0.width), (1, "arrows", 24));
        let _ = std::fs::remove_dir_all(dir);
    }
}
