//! The collection editor (Delphi's): the items of a collection property in
//! a list with Add, Delete, Move Up and Move Down (and the editor's own
//! buttons), the selected item's properties in an object inspector grid
//! (with "..." editors for string lists, colors, pictures and image
//! indexes), and a live preview: a copy of the control made again after
//! every change.  Specialized for `StringGrid` / `DrawGrid` and
//! `ListView` columns, `ValueListEditor.ItemProps`, `ComboBoxEx.ItemsEx`,
//! a grid panel's `ControlCollection`, columns and rows; any other
//! collection gets the plain editor.

use std::rc::Rc;

use ccl::app::App;
use ccl::component::{Component, ComponentId};
use ccl::controls::*;
use ccl::reflect::{PropKind, Value};
use ccl::stdctrls::ListBox;
use ccl::types::*;

use super::super::DesignSurface;
use super::super::propgrid::{PropPathArgs, PropertyGrid};
use super::ui;

/// A collection item, as streamed.
pub type Item = Vec<(String, Value)>;

/// The items of collection `path` of `id`.
pub fn items(app: &App, id: ComponentId, path: &str) -> Vec<Item> {
    match app.get_dyn(id).and_then(|c| c.get_path(path)) {
        Some(Value::Items(v)) => v,
        _ => Vec::new(),
    }
}

/// Property `name` of an item.
pub fn prop<'a>(item: &'a [(String, Value)], name: &str) -> Option<&'a Value> {
    item.iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
}

/// Property `name` of an item as text.
pub fn text(item: &[(String, Value)], name: &str) -> String {
    prop(item, name).map(Value::to_text).unwrap_or_default()
}

fn int(item: &[(String, Value)], name: &str, default: i64) -> i64 {
    prop(item, name).and_then(Value::as_int).unwrap_or(default)
}

/// Sets collection `path` of `id` to `list`: one undo step.
pub fn store(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    path: &str,
    list: Vec<Item>,
) -> Result<(), String> {
    s.set_property_value(app, id, path, Value::Items(list))
}

/// Appends `item`; its index.
pub fn add_item(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    path: &str,
    item: Item,
) -> Result<usize, String> {
    let mut list = items(app, id, path);
    list.push(item);
    let i = list.len() - 1;
    store(app, s, id, path, list)?;
    Ok(i)
}

/// Deletes item `index`.
pub fn delete_item(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    path: &str,
    index: usize,
) -> Result<(), String> {
    let mut list = items(app, id, path);
    if index >= list.len() {
        return Err("nothing to delete".into());
    }
    list.remove(index);
    store(app, s, id, path, list)
}

/// Moves item `index` by `delta` places; where it went.
pub fn move_item(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    path: &str,
    index: usize,
    delta: i32,
) -> Option<usize> {
    let mut list = items(app, id, path);
    let to = index
        .checked_add_signed(delta as isize)
        .filter(|t| *t < list.len() && index < list.len())?;
    let it = list.remove(index);
    list.insert(to, it);
    store(app, s, id, path, list).ok().map(|()| to)
}

// ---- what each collection shows -------------------------------------------------

/// A designer change an editor button makes on the target: the item to
/// select afterwards.
pub type Job = Rc<dyn Fn(&mut App, &mut DesignSurface, ComponentId, i32) -> Result<i32, String>>;

/// Finds the edited component again (an undo reloads the designed form).
pub type Finder = Rc<dyn Fn(&App) -> ComponentId>;
/// Shows something again.
pub type Refresh = Rc<dyn Fn(&mut App)>;
/// Shows the items, item `sel` selected (or runs after that).
pub type ShowAt = Rc<dyn Fn(&mut App, i32)>;
/// The line of item `i`.
pub type LabelFn = Rc<dyn Fn(usize, &Item) -> String>;
/// A new item, given the items there are.
pub type NewItemFn = Rc<dyn Fn(&App, ComponentId, &[Item]) -> Item>;
/// The component an item stands for.
pub type PickFn = Rc<dyn Fn(&App, ComponentId, &Item) -> Option<ComponentId>>;
/// The status line for the selection.
pub type HintFn = Rc<dyn Fn(&App, ComponentId, i32) -> String>;
/// A designer change run on the target; the item to select.
type ChangeJob = Box<dyn FnOnce(&mut App, &mut DesignSurface, ComponentId) -> Result<i32, String>>;

/// A button of an editor beside Add / Delete / Move Up / Move Down.
pub struct Extra {
    pub caption: String,
    pub hint: String,
    pub job: Job,
}

/// The icon of an editor's extra button, by its caption.
fn extra_icon(caption: &str) -> &'static str {
    match caption {
        "Add Bar" => "chart-column",
        "Add Area" => "chart-area",
        "Add Pie" => "chart-pie",
        "From Cells" => "table",
        "Add For Keys" => "key-round",
        "Add Unlisted" => "layers-plus",
        _ => "wand-sparkles",
    }
}

/// What an editor shows of a collection.
pub struct Spec {
    /// The collection property.
    pub path: String,
    /// The caption over the list.
    pub list_caption: String,
    /// The line of item `i`.
    pub label: LabelFn,
    /// A new item (Add), with the items there are.
    pub new_item: NewItemFn,
    pub extras: Vec<Extra>,
    /// The component an item stands for, selected on the form when the
    /// item is picked (a grid panel's control).
    pub pick: Option<PickFn>,
    /// The status line for the selection (`-1`: none).
    pub hint: HintFn,
}

fn indexed(i: usize, s: String, empty: &str) -> String {
    if s.is_empty() {
        format!("{i} - {empty}")
    } else {
        format!("{i} - {s}")
    }
}

/// The plain line of an item: its caption, title, name...
pub fn plain_label(i: usize, item: &Item) -> String {
    let t = [
        "Caption",
        "Title",
        "Text",
        "KeyName",
        "DisplayName",
        "Name",
        "Directory",
        "Control",
    ]
    .iter()
    .map(|k| text(item, k))
    .find(|t| !t.is_empty())
    .unwrap_or_default();
    indexed(i, t, "Item")
}

/// The editor of collection `path` of `target`.
pub fn spec_for(app: &App, target: ComponentId, path: &str) -> Spec {
    let class = super::class_of(app, target);
    let path_lc = path.to_ascii_lowercase();
    let mut spec = Spec {
        path: path.to_string(),
        list_caption: format!("{path}:"),
        label: Rc::new(plain_label),
        new_item: Rc::new(|_, _, _| Vec::new()),
        extras: Vec::new(),
        pick: None,
        hint: Rc::new(|_, _, sel| {
            if sel < 0 {
                "Add makes an item.  Ctrl+Z undoes a change, Ctrl+Y redoes it.".into()
            } else {
                "Ctrl+Z undoes a change, Ctrl+Y redoes it.".into()
            }
        }),
    };
    match (class, path_lc.as_str()) {
        ("StringGrid" | "DrawGrid", "columns") => {
            spec.list_caption = "Columns:".into();
            spec.label = Rc::new(|i, it| {
                let mut l = indexed(i, text(it, "Title"), "(no title)");
                if prop(it, "Visible").and_then(Value::as_bool) == Some(false) {
                    l.push_str("  (hidden)");
                }
                if !text(it, "ButtonStyle").is_empty() && text(it, "ButtonStyle") != "cbsAuto" {
                    l.push_str(&format!(
                        "  [{}]",
                        text(it, "ButtonStyle").trim_start_matches("cbs")
                    ));
                }
                l
            });
            spec.new_item = Rc::new(|_, _, list| {
                vec![(
                    "Title".into(),
                    Value::Str(format!("Column{}", list.len() + 1)),
                )]
            });
            spec.extras.push(Extra {
                caption: "From Cells".into(),
                hint: "A column for each grid column, titled from the fixed row (replacing the columns)".into(),
                job: Rc::new(|app, s, t, _| {
                    let list = grid_columns_from_cells(app, t);
                    if list.is_empty() {
                        return Err("The grid has no columns to make.".into());
                    }
                    store(app, s, t, "Columns", list)?;
                    Ok(0)
                }),
            });
            spec.hint = Rc::new(|_, _, sel| {
                if sel < 0 {
                    "No columns: the grid shows ColCount plain columns.  Add makes one; From Cells takes the grid's.".into()
                } else {
                    "Each column is a grid column after the fixed ones.  Ctrl+Z undoes a change."
                        .into()
                }
            });
        }
        ("ListView", "columns") => {
            spec.list_caption = "Columns:".into();
            spec.label = Rc::new(|i, it| {
                let mut l = indexed(i, text(it, "Caption"), "(no caption)");
                if prop(it, "AutoSize").and_then(Value::as_bool) == Some(true) {
                    l.push_str("  (auto size)");
                } else {
                    l.push_str(&format!("  ({} px)", int(it, "Width", 50)));
                }
                if int(it, "ImageIndex", -1) >= 0 {
                    l.push_str(&format!("  [image {}]", int(it, "ImageIndex", -1)));
                }
                l
            });
            spec.new_item = Rc::new(|_, _, list| {
                vec![(
                    "Caption".into(),
                    Value::Str(format!("Column{}", list.len() + 1)),
                )]
            });
            spec.hint = Rc::new(|_, _, _| {
                "The preview shows the columns in report style.  ImageIndex picks from SmallImages.  Ctrl+Z undoes a change.".into()
            });
        }
        ("ValueListEditor", "itemprops") => {
            spec.list_caption = "Item properties (by key):".into();
            spec.label = Rc::new(|i, it| {
                let mut l = indexed(i, text(it, "KeyName"), "(no key)");
                let style = text(it, "EditStyle");
                if !style.is_empty() && style != "esSimple" {
                    l.push_str(&format!("  [{}]", style.trim_start_matches("es")));
                }
                if prop(it, "ReadOnly").and_then(Value::as_bool) == Some(true) {
                    l.push_str("  (read only)");
                }
                l
            });
            spec.new_item = Rc::new(|_, _, _| Vec::new());
            spec.extras.push(Extra {
                caption: "Add For Keys".into(),
                hint: "An item for every key of Strings that has none".into(),
                job: Rc::new(|app, s, t, _| {
                    let mut list = items(app, t, "ItemProps");
                    let before = list.len();
                    for key in value_list_keys(app, t) {
                        if !list
                            .iter()
                            .any(|it| text(it, "KeyName").eq_ignore_ascii_case(&key))
                        {
                            list.push(vec![("KeyName".into(), Value::Str(key))]);
                        }
                    }
                    if list.len() == before {
                        return Err("Every key has its item properties.".into());
                    }
                    store(app, s, t, "ItemProps", list)?;
                    Ok(before as i32)
                }),
            });
            spec.hint = Rc::new(|_, _, _| {
                "An item applies to the row of its KeyName: a pick list, an ellipsis button, read only.  Ctrl+Z undoes a change.".into()
            });
        }
        ("ComboBoxEx", "itemsex") | ("ImageListBox", "items") => {
            spec.list_caption = "Items:".into();
            spec.label = Rc::new(|i, it| {
                let indent = "    ".repeat(int(it, "Indent", 0).clamp(0, 8) as usize);
                let mut l = format!(
                    "{indent}{}",
                    indexed(i, text(it, "Caption"), "(no caption)")
                );
                if int(it, "ImageIndex", -1) >= 0 {
                    l.push_str(&format!("  [image {}]", int(it, "ImageIndex", -1)));
                }
                l
            });
            spec.new_item = Rc::new(|_, _, list| {
                vec![(
                    "Caption".into(),
                    Value::Str(format!("Item{}", list.len() + 1)),
                )]
            });
            spec.hint = Rc::new(|app, t, _| {
                if super::super::image_list_for(app, t).is_none() {
                    "Set Images to an image list to give the items pictures.  Ctrl+Z undoes a change.".into()
                } else {
                    "ImageIndex: the \"...\" picks the picture.  Indent moves an item right.  Ctrl+Z undoes a change.".into()
                }
            });
        }
        ("GridPanel" | "FlowPanel", "controlcollection") => {
            let grid = class == "GridPanel";
            spec.list_caption = "Controls:".into();
            spec.label = Rc::new(move |i, it| super::gridpanel::label(i, it, grid));
            spec.extras.push(Extra {
                caption: "Add Unlisted".into(),
                hint: "An item for every control of the panel that has none".into(),
                job: Rc::new(|app, s, t, _| {
                    let before = items(app, t, "ControlCollection").len();
                    match super::gridpanel::add_unlisted(app, s, t)? {
                        0 => Err("Every control of the panel is listed.".into()),
                        _ => Ok(before as i32),
                    }
                }),
            });
            spec.pick = Some(Rc::new(|app, t, it| {
                let name = super::gridpanel::control_name(it);
                app.control(t)?.ctl().children().iter().copied().find(|c| {
                    app.get_dyn(*c)
                        .is_some_and(|x| x.name().eq_ignore_ascii_case(&name))
                })
            }));
            spec.hint = Rc::new(move |_, _, _| {
                if grid {
                    "Each item puts its Control in a cell (Column, Row), spanning ColumnSpan x RowSpan.  Dropping a control on the panel adds one.".into()
                } else {
                    "WrapAfter starts a new line after the item's Control.".into()
                }
            });
        }
        ("GridPanel", "columncollection" | "rowcollection") => {
            spec.label = Rc::new(|i, it| {
                let v = prop(it, "Value")
                    .and_then(|v| {
                        if let Value::Float(f) = v {
                            Some(*f)
                        } else {
                            v.as_int().map(|i| i as f64)
                        }
                    })
                    .unwrap_or(50.0);
                match text(it, "SizeStyle").as_str() {
                    "ssAbsolute" => format!("{i} - {v} px"),
                    "ssAuto" => format!("{i} - Auto"),
                    _ => format!("{i} - {v}%"),
                }
            });
        }
        _ => {}
    }
    spec
}

/// The keys of a value list editor's `Strings`.
pub fn value_list_keys(app: &App, id: ComponentId) -> Vec<String> {
    app.get_dyn(id)
        .and_then(|c| c.get_prop("Strings"))
        .and_then(|v| v.as_list())
        .unwrap_or_default()
        .iter()
        .map(|l| l.split_once('=').map_or(l.as_str(), |(k, _)| k).to_string())
        .filter(|k| !k.is_empty())
        .collect()
}

/// A column per grid column after the fixed ones, titled from the first
/// fixed row (or `ColumnN`).
pub fn grid_columns_from_cells(app: &App, grid: ComponentId) -> Vec<Item> {
    let Some(g) = app.get::<ccl::grids::StringGrid>(grid) else {
        let n = app
            .get_dyn(grid)
            .and_then(|c| c.get_prop("ColCount"))
            .and_then(|v| v.as_int())
            .unwrap_or(0)
            - app
                .get_dyn(grid)
                .and_then(|c| c.get_prop("FixedCols"))
                .and_then(|v| v.as_int())
                .unwrap_or(0);
        return (0..n.max(0))
            .map(|i| vec![("Title".to_string(), Value::Str(format!("Column{}", i + 1)))])
            .collect();
    };
    let get = |name: &str| {
        app.get_dyn(grid)
            .and_then(|c| c.get_prop(name))
            .and_then(|v| v.as_int())
            .unwrap_or(0) as usize
    };
    let (cols, fixed_cols, fixed_rows) = (get("ColCount"), get("FixedCols"), get("FixedRows"));
    (fixed_cols..cols)
        .map(|c| {
            let t = if fixed_rows > 0 {
                g.cell(c, 0).to_string()
            } else {
                String::new()
            };
            let t = if t.is_empty() {
                format!("Column{}", c - fixed_cols + 1)
            } else {
                t
            };
            vec![("Title".to_string(), Value::Str(t))]
        })
        .collect()
}

// ---- the "..." editors -----------------------------------------------------------

/// The image list an image index of `target` picks from.
pub fn images_for(app: &App, target: ComponentId) -> Option<ComponentId> {
    super::super::image_list_for(app, target).or_else(|| {
        ["SmallImages", "LargeImages", "StateImages"]
            .iter()
            .find_map(|p| match app.get_dyn(target)?.get_prop(p) {
                Some(Value::Ref(Some(il))) if app.get::<ccl::imglist::ImageList>(il).is_some() => {
                    Some(il)
                }
                _ => None,
            })
    })
}

/// Whether property `path` is an image index.
fn is_image_index(path: &str) -> bool {
    let last = path.rsplit('.').next().unwrap_or(path).to_ascii_lowercase();
    last.ends_with("imageindex") || last == "selectedindex" || last == "stateindex"
}

/// The "..." of row `path` (of kind `kind`) of `target`: a string list,
/// a color, a picture or an image index edited in its dialog and set
/// through the designer.  Whether it was one of those.
pub fn edit_ellipsis(
    app: &mut App,
    surface: ComponentId,
    owner: ComponentId,
    target: ComponentId,
    path: &str,
    kind: PropKind,
) -> bool {
    let current = app.get_dyn(target).and_then(|c| c.get_path(path));
    let set_value = |app: &mut App, v: Value| {
        let p = path.to_string();
        if let Some(Err(e)) = app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
            s.set_property_value(app, target, &p, v)
        }) {
            app.show_message(&e);
        }
    };
    match kind {
        PropKind::Strings => {
            let lines = current.and_then(|v| v.as_list()).unwrap_or_default();
            if let Some(new) = super::super::shared::edit_lines_dialog(
                app,
                &format!("String List Editor - {path}"),
                lines.clone(),
            ) && new != lines
            {
                set_value(app, Value::List(new));
            }
            true
        }
        PropKind::Color => {
            let d = app.create::<ccl::dialogs::ColorDialog>(Some(owner));
            if let Some(Value::Color(c)) = current {
                app[d].color = c;
            }
            let picked = app
                .with_taken_as::<ccl::dialogs::ColorDialog, _>(d, |app, dlg| {
                    dlg.execute(app).then_some(dlg.color)
                })
                .flatten();
            app.destroy(d);
            if let Some(c) = picked {
                set_value(app, Value::Color(c));
            }
            true
        }
        PropKind::Picture => {
            let picture = match current {
                Some(Value::Picture(p)) => p,
                _ => None,
            };
            if let Some(new) = super::super::picture::picture_editor_dialog(
                app,
                &format!("Picture Editor - {path}"),
                picture,
            ) {
                set_value(app, Value::Picture(new));
            }
            true
        }
        PropKind::Int if is_image_index(path) => {
            let Some(il) = images_for(app, target) else {
                app.show_message("Set the component's image list (Images, SmallImages) first.");
                return true;
            };
            let images: Vec<ccl::graphics::Image> = app
                .get::<ccl::imglist::ImageList>(il)
                .map(|l| {
                    (0..l.count() as i32)
                        .filter_map(|i| l.get(i).cloned())
                        .collect()
                })
                .unwrap_or_default();
            let now = current.and_then(|v| v.as_int()).unwrap_or(-1) as i32;
            if let Some(i) = super::super::picture::image_index_dialog(
                app,
                &format!("{path} - pick a picture"),
                images,
                now,
            ) && i != now
            {
                set_value(app, Value::Int(i as i64));
            }
            true
        }
        _ => false,
    }
}

// ---- the preview ------------------------------------------------------------------

/// What a preview does not copy: where it is, its name, its links.
const NOT_COPIED: [&str; 22] = [
    "Name",
    "Left",
    "Top",
    "Width",
    "Height",
    "Align",
    "Anchors",
    "Visible",
    "Enabled",
    "TabOrder",
    "TabStop",
    "PopupMenu",
    "Action",
    "Constraints",
    "BorderSpacing",
    "Margins",
    "AlignWithMargins",
    "DragMode",
    "DragKind",
    "Hint",
    "ShowHint",
    "Cursor",
];

/// Copies the published properties of `src` to `dst` (not events, not
/// where it is).
pub fn copy_props(src: &dyn Component, dst: &mut dyn Component) {
    for p in src.prop_list() {
        if NOT_COPIED.iter().any(|n| n.eq_ignore_ascii_case(p.name)) {
            continue;
        }
        match p.kind {
            PropKind::Event => {}
            PropKind::Object => {
                if let (Some(d), Some(s)) = (dst.sub_object_mut(p.name), src.sub_object(p.name)) {
                    d.assign_from(s);
                }
            }
            _ => {
                if let Some(v) = src.get_prop(p.name) {
                    let _ = dst.set_prop(p.name, v);
                }
            }
        }
    }
}

/// A copy of control `target` in `parent` (owned by `owner`), live (not
/// designing); `None` for a non-visual component.
pub fn clone_preview(
    app: &mut App,
    owner: ComponentId,
    parent: ComponentId,
    target: ComponentId,
) -> Option<ComponentId> {
    let class = app.get_dyn(target)?.class_name();
    app.get_dyn(target)?.as_control()?;
    let copy = app.classes.construct(class)?;
    let id = app.insert_boxed(copy, Some(owner));
    app.set_parent(id, Some(parent));
    let small = matches!(class, "ComboBoxEx" | "CheckComboBox" | "ComboBox");
    if let Some(c) = app.control_mut(id) {
        if small {
            // Under the area's caption strip.
            let h = c.ctl().height();
            c.ctl_mut().set_bounds(12, 32, 260, h);
        } else {
            c.ctl_mut().set_align(Align::Client);
        }
    }
    sync_preview(app, id, target);
    Some(id)
}

/// Shows the designed `target`'s properties in its copy `preview`.
pub fn sync_preview(app: &mut App, preview: ComponentId, target: ComponentId) {
    app.with_taken(preview, |app, dst| {
        if let Some(src) = app.get_dyn(target) {
            copy_props(src, dst);
        }
        // A list view shows its columns in report style, a combo box its
        // first item.
        if dst.class_name() == "ListView" {
            let _ = dst.set_prop("ViewStyle", Value::Ident("vsReport".into()));
        }
        if matches!(dst.class_name(), "ComboBoxEx" | "ImageListBox")
            && dst
                .get_prop("ItemIndex")
                .and_then(|v| v.as_int())
                .unwrap_or(-1)
                < 0
        {
            let _ = dst.set_prop("ItemIndex", Value::Int(0));
        }
        dst.loaded(app);
        if let Some(c) = dst.as_control_mut() {
            c.ctl_mut().mark_dirty(Dirty::ALL);
        }
    });
    app.sync();
}

// ---- the pane and the dialog ---------------------------------------------------------

/// A collection editor in a panel: its list and how to show the items.
#[derive(Clone)]
pub struct Pane {
    /// The button bar (a dialog adds Close at its right).
    pub bar: ComponentId,
    pub list: ComponentId,
    pub grid: ComponentId,
    /// Shows the items, item `sel` selected.
    pub show: ShowAt,
}

impl Pane {
    /// The selected item (`-1`: none).
    pub fn selected(&self, app: &App) -> i32 {
        app.get::<ListBox>(self.list).map_or(-1, |l| l.item_index())
    }
    /// Shows the items again, keeping the selection.
    pub fn refresh(&self, app: &mut App) {
        let sel = self.selected(app);
        (self.show)(app, sel);
    }
}

/// Builds a collection editor for `spec` in `parent` of form `fid`:
/// buttons on top, the items left, the selected item's properties right.
/// `changed` runs after every change (the preview, the status line).
/// `cur` finds the target again (an undo reloads the designed form).
#[allow(clippy::too_many_arguments)]
pub fn pane(
    app: &mut App,
    fid: ComponentId,
    parent: ComponentId,
    surface: ComponentId,
    root: ComponentId,
    cur: Finder,
    spec: Rc<Spec>,
    changed: ShowAt,
) -> Pane {
    let bar = ui::panel(app, fid, parent, Align::Top, 36);
    let (left, _) = ui::area(app, fid, parent, Align::Left, 300, &spec.list_caption);
    let split = ui::splitter(app, fid, parent, Align::Left);
    if let Some(c) = app.control_mut(split) {
        c.ctl_mut().set_left(300);
    }
    let (right, _) = ui::area(app, fid, parent, Align::Client, 0, "Properties:");
    let list = app.create_control::<ListBox>(Some(fid), left).id();
    app.get_mut::<ListBox>(list)
        .unwrap()
        .ctl
        .set_align(Align::Client);
    let grid = super::super::propgrid::create(app, fid, right).id();
    app.get_mut::<PropertyGrid>(grid)
        .unwrap()
        .ctl
        .set_align(Align::Client);

    let show: ShowAt = {
        let (spec, cur, changed) = (spec.clone(), cur.clone(), changed.clone());
        Rc::new(move |app: &mut App, sel: i32| {
            let t = cur(app);
            let all = items(app, t, &spec.path);
            let labels: Vec<String> = all
                .iter()
                .enumerate()
                .map(|(i, it)| (spec.label)(i, it))
                .collect();
            let sel = sel.clamp(-1, labels.len() as i32 - 1);
            if let Some(l) = app.get_mut::<ListBox>(list) {
                if l.items().as_slice() != labels.as_slice() {
                    l.items_mut().set_from_vec(labels);
                }
                l.set_item_index(sel);
            }
            let prefix = if sel >= 0 {
                format!("{}[{sel}]", spec.path)
            } else {
                "-".to_string()
            };
            app.with_taken_as::<PropertyGrid, _>(grid, |app, g| {
                g.set_item(app, Some(root), t, &prefix)
            });
            changed(app, sel);
        })
    };
    let selected = move |app: &App| app.get::<ListBox>(list).map_or(-1, |l| l.item_index());
    let change = {
        let (show, cur) = (show.clone(), cur.clone());
        Rc::new(move |app: &mut App, job: ChangeJob| {
            let t = cur(app);
            match app.with_taken_as::<DesignSurface, _>(surface, |app, s| job(app, s, t)) {
                Some(Ok(sel)) => show(app, sel),
                Some(Err(e)) => app.show_message(&e),
                None => {}
            }
        })
    };
    // Item property edits and their "..." editors.
    {
        let (show, cur) = (show.clone(), cur.clone());
        let pg = app.get_mut::<PropertyGrid>(grid).unwrap();
        pg.on_edit.set(move |app, sender, a| {
            a.handled = true;
            let (p, t) = (a.path.clone(), a.text.clone());
            let (gid, show, cur) = (sender.base().id(), show.clone(), cur.clone());
            app.defer_until_back(gid, move |app| {
                let target = cur(app);
                if let Some(Err(e)) = app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                    s.set_property(app, target, &p, &t)
                }) {
                    app.show_message(&e);
                }
                show(app, selected(app));
            });
        });
    }
    {
        let (show, cur) = (show.clone(), cur.clone());
        app.get_mut::<PropertyGrid>(grid).unwrap().on_ellipsis.set(
            move |app, sender, a: &mut PropPathArgs| {
                let Some(kind) = a.kind else { return };
                a.handled = true;
                let p = a.path.clone();
                let (gid, show, cur) = (sender.base().id(), show.clone(), cur.clone());
                app.defer_until_back(gid, move |app| {
                    let target = cur(app);
                    if edit_ellipsis(app, surface, fid, target, &p, kind) {
                        show(app, selected(app));
                    }
                });
            },
        );
    }
    {
        let (show, spec, cur) = (show.clone(), spec.clone(), cur.clone());
        app.get_mut::<ListBox>(list)
            .unwrap()
            .on_selection_change
            .set(move |app, sender, _| {
                let sel = sender
                    .downcast_ref::<ListBox>()
                    .map_or(-1, |l| l.item_index());
                let (lid, show, spec, cur) =
                    (sender.base().id(), show.clone(), spec.clone(), cur.clone());
                app.defer_until_back(lid, move |app| {
                    show(app, sel);
                    // The control an item stands for is selected on the form.
                    let t = cur(app);
                    let picked = spec.pick.as_ref().and_then(|pick| {
                        usize::try_from(sel)
                            .ok()
                            .and_then(|i| items(app, t, &spec.path).get(i).cloned())
                            .and_then(|it| pick(app, t, &it))
                    });
                    if picked.is_some() {
                        super::super::action_editor::select_on_form(app, surface, picked);
                    }
                });
            });
    }

    // The button bar: icons with tooltips (the extras after a separator).
    use super::super::iconbar::{self, SEP, tool};
    const EXTRA_NAMES: [&str; 8] = ["x0", "x1", "x2", "x3", "x4", "x5", "x6", "x7"];
    let mut tools = vec![
        tool("add", "plus", "Add", "Ins", "a new item"),
        tool("delete", "trash", "Delete", "Del", "delete the item"),
        tool("up", "arrow-up", "Move Up", "", "move the item up"),
        tool("down", "arrow-down", "Move Down", "", "move the item down"),
    ];
    if !spec.extras.is_empty() {
        tools.push(SEP);
    }
    for (i, extra) in spec.extras.iter().take(EXTRA_NAMES.len()).enumerate() {
        let mut tip = extra.hint.clone();
        if let Some(c) = tip.get_mut(..1) {
            c.make_ascii_lowercase();
        }
        tools.push(tool(
            EXTRA_NAMES[i],
            extra_icon(&extra.caption),
            extra.caption.clone(),
            "",
            tip,
        ));
    }
    let ibar = iconbar::icon_bar(app, fid, bar, "Coll", tools);
    ibar.place(app, Rect::bounds(4, 3, ibar.width, 30));
    for (name, action) in [("add", 0u8), ("delete", 1), ("up", 2), ("down", 3)] {
        let (change, spec, cur) = (change.clone(), spec.clone(), cur.clone());
        ibar.on(app, name, move |app| {
            let sel = selected(app);
            let at = usize::try_from(sel).ok();
            let path = spec.path.clone();
            match action {
                0 => {
                    let t = cur(app);
                    let item = (spec.new_item)(app, t, &items(app, t, &path));
                    change(
                        app,
                        Box::new(move |app, s, t| {
                            add_item(app, s, t, &path, item).map(|i| i as i32)
                        }),
                    );
                }
                1 => {
                    let Some(i) = at else { return };
                    change(
                        app,
                        Box::new(move |app, s, t| {
                            delete_item(app, s, t, &path, i)
                                .map(|()| sel.min(items(app, t, &path).len() as i32 - 1))
                        }),
                    );
                }
                _ => {
                    let Some(i) = at else { return };
                    let delta = if action == 2 { -1 } else { 1 };
                    change(
                        app,
                        Box::new(move |app, s, t| {
                            Ok(move_item(app, s, t, &path, i, delta).map_or(sel, |to| to as i32))
                        }),
                    );
                }
            }
        });
    }
    for (i, extra) in spec.extras.iter().take(EXTRA_NAMES.len()).enumerate() {
        let (change, job) = (change.clone(), extra.job.clone());
        ibar.on(app, EXTRA_NAMES[i], move |app| {
            let sel = selected(app);
            let job = job.clone();
            change(app, Box::new(move |app, s, t| job(app, s, t, sel)));
        });
    }
    // Ins and Del in the list.
    {
        let change = change.clone();
        let (spec, cur) = (spec.clone(), cur.clone());
        app.get_mut::<ListBox>(list).unwrap().ctl.on_key_down.add(
            move |app, _, a: &mut ccl::messages::KeyArgs| {
                let path = spec.path.clone();
                match a.key {
                    Some(VirtualKey::INSERT) => {
                        a.key = None;
                        let t = cur(app);
                        let item = (spec.new_item)(app, t, &items(app, t, &path));
                        change(
                            app,
                            Box::new(move |app, s, t| {
                                add_item(app, s, t, &path, item).map(|i| i as i32)
                            }),
                        );
                    }
                    Some(VirtualKey::DELETE) => {
                        a.key = None;
                        let sel = selected(app);
                        let Ok(i) = usize::try_from(sel) else { return };
                        change(
                            app,
                            Box::new(move |app, s, t| {
                                delete_item(app, s, t, &path, i)
                                    .map(|()| sel.min(items(app, t, &path).len() as i32 - 1))
                            }),
                        );
                    }
                    _ => {}
                }
            },
        );
    }
    Pane {
        bar,
        list,
        grid,
        show,
    }
}

/// An object inspector grid of `prefix` of the target (`""`: itself);
/// `after` runs whenever it shows the values again (after an edit).
#[allow(clippy::too_many_arguments)]
pub fn object_grid(
    app: &mut App,
    fid: ComponentId,
    parent: ComponentId,
    surface: ComponentId,
    root: ComponentId,
    cur: Finder,
    prefix: &str,
    after: Refresh,
) -> Refresh {
    let grid = super::super::propgrid::create(app, fid, parent).id();
    app.get_mut::<PropertyGrid>(grid)
        .unwrap()
        .ctl
        .set_align(Align::Client);
    let prefix = prefix.to_string();
    let show: Refresh = {
        let cur = cur.clone();
        Rc::new(move |app: &mut App| {
            let t = cur(app);
            app.with_taken_as::<PropertyGrid, _>(grid, |app, g| {
                if prefix.is_empty() {
                    g.set_targets(app, Some(root), vec![t]);
                } else {
                    g.set_item(app, Some(root), t, &prefix);
                }
            });
            after(app);
        })
    };
    {
        let (show, cur) = (show.clone(), cur.clone());
        app.get_mut::<PropertyGrid>(grid)
            .unwrap()
            .on_edit
            .set(move |app, sender, a| {
                a.handled = true;
                let (p, text) = (a.path.clone(), a.text.clone());
                let (gid, show, cur) = (sender.base().id(), show.clone(), cur.clone());
                app.defer_until_back(gid, move |app| {
                    let t = cur(app);
                    if let Some(Err(e)) = app
                        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
                            s.set_property(app, t, &p, &text)
                        })
                    {
                        app.show_message(&e);
                    }
                    show(app);
                });
            });
    }
    {
        let (show, cur) = (show.clone(), cur.clone());
        app.get_mut::<PropertyGrid>(grid).unwrap().on_ellipsis.set(
            move |app, sender, a: &mut PropPathArgs| {
                let Some(kind) = a.kind else { return };
                a.handled = true;
                let p = a.path.clone();
                let (gid, show, cur) = (sender.base().id(), show.clone(), cur.clone());
                app.defer_until_back(gid, move |app| {
                    let t = cur(app);
                    if edit_ellipsis(app, surface, fid, t, &p, kind) {
                        show(app);
                    }
                });
            },
        );
    }
    show
}

/// Finds `target` again by name (an undo reloads the designed form).
pub fn finder(app: &App, root: ComponentId, target: ComponentId) -> Finder {
    let name: Rc<str> = app
        .get_dyn(target)
        .map(|c| c.name().into())
        .unwrap_or_else(|| "".into());
    Rc::new(move |app: &App| {
        if name.is_empty() {
            target
        } else {
            app.find_component(root, &name).unwrap_or(target)
        }
    })
}

/// Opens the collection editor of `path` of `target`: Delphi's, with a
/// live preview of a control.
pub fn open(
    app: &mut App,
    surface: ComponentId,
    root: ComponentId,
    target: ComponentId,
    path: &str,
) {
    const W: i32 = 820;
    let spec = Rc::new(spec_for(app, target, path));
    let name = app
        .get_dyn(target)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let has_preview = app
        .get_dyn(target)
        .is_some_and(|c| c.as_control().is_some())
        && !matches!(super::class_of(app, target), "GridPanel" | "FlowPanel");
    let small = matches!(super::class_of(app, target), "ComboBoxEx" | "CheckComboBox");
    let preview_h = if small { 80 } else { 220 };
    let fid = ui::form(
        app,
        &format!("Editing {name}.{path}"),
        W,
        if has_preview { 380 + preview_h } else { 440 },
    );
    let status = ui::status(app, fid);
    let preview = if has_preview {
        let (area, _) = ui::area(app, fid, fid, Align::Bottom, preview_h, "Preview:");
        ui::splitter(app, fid, fid, Align::Bottom);
        clone_preview(app, fid, area, target)
    } else {
        None
    };
    let body = ui::panel(app, fid, fid, Align::Client, 0);
    let cur = finder(app, root, target);
    let changed: ShowAt = {
        let (cur, spec) = (cur.clone(), spec.clone());
        Rc::new(move |app: &mut App, sel: i32| {
            let t = cur(app);
            if let Some(p) = preview {
                sync_preview(app, p, t);
            }
            let h = (spec.hint)(app, t, sel);
            ui::set_caption(app, status, &h);
        })
    };
    let pane = pane(
        app,
        fid,
        body,
        surface,
        root,
        cur.clone(),
        spec.clone(),
        changed,
    );
    ui::close_button(app, fid, pane.bar, W);
    {
        let pane = pane.clone();
        super::super::action_editor::undo_keys(
            app,
            fid,
            surface,
            Rc::new(move |app: &mut App| pane.refresh(app)),
        );
    }
    (pane.show)(
        app,
        if items(app, target, path).is_empty() {
            -1
        } else {
            0
        },
    );
    app.sync();
    app.set_focus(pane.list);
    app.show_modal(fid);
    app.destroy(fid);
}
