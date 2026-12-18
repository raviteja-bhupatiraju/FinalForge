//! The small widgets the designer's dialogs are built from.

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::controls::*;
use ccl::extctrls::Panel;
use ccl::forms::Form;
use ccl::grids::{ColumnButtonStyle, GridOption, StringGrid};
use ccl::stdctrls::{Button, CheckBox, ComboBox, ComboBoxStyle, Edit, Label, Memo, ScrollStyle};
use ccl::types::*;

/// A resizable dialog form, centered on the IDE.
pub fn form(app: &mut App, caption: &str, w: i32, h: i32) -> ComponentId {
    let f = app.create_form::<Form>();
    let form = app.get_mut::<Form>(f).unwrap();
    form.form.set_caption(caption);
    form.form.ctl.set_size(w, h);
    form.form.set_position(Position::MainFormCenter);
    form.form.set_border_style(FormBorderStyle::Sizeable);
    f.id()
}

pub fn panel(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    align: Align,
    size: i32,
) -> ComponentId {
    let p = app.create_control::<Panel>(Some(form), parent);
    let pn = &mut app[p];
    pn.bevel_outer = BevelKind::None;
    pn.ctl.set_align(align);
    match align {
        Align::Left | Align::Right => pn.ctl.set_width(size),
        Align::Top | Align::Bottom => pn.ctl.set_height(size),
        _ => {}
    }
    p.id()
}

pub fn label(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let l = app.create_control::<Label>(Some(form), parent);
    app[l].set_caption(text);
    app[l].ctl_mut().set_bounds(x, y, w, 18);
    l.id()
}

pub fn edit(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let e = app.create_control::<Edit>(Some(form), parent);
    app[e].set_text(text);
    app[e].ctl.set_bounds(x, y, w, 24);
    e.id()
}

pub fn button(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    caption: &str,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let b = app.create_control::<Button>(Some(form), parent);
    app[b].ctl.set_caption(caption);
    app[b].ctl.set_bounds(x, y, w, 26);
    b.id()
}

pub fn check(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    caption: &str,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let c = app.create_control::<CheckBox>(Some(form), parent);
    app[c].set_caption(caption);
    app[c].ctl.set_bounds(x, y, w, 20);
    app[c].ctl.set_auto_size(false);
    c.id()
}

#[allow(clippy::too_many_arguments)] // a form-building helper: positional geometry like its siblings
pub fn combo(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    items: &[&str],
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    list_only: bool,
) -> ComponentId {
    let c = app.create_control::<ComboBox>(Some(form), parent);
    app[c].ctl.set_bounds(x, y, w, 24);
    for i in items {
        app[c].items_mut().add(i.to_string());
    }
    if list_only {
        app[c].set_style(ComboBoxStyle::DropDownList);
    }
    app[c].set_text(text);
    c.id()
}

/// A read-only multi-line text.
pub fn memo(
    app: &mut App,
    form: ComponentId,
    parent: ComponentId,
    align: Align,
    text: &str,
) -> ComponentId {
    let m = app.create_control::<Memo>(Some(form), parent);
    app[m].ctl.set_align(align);
    app[m].set_read_only(true);
    app[m].set_scroll_bars(ScrollStyle::Both);
    app[m].set_text(text);
    m.id()
}

/// One column of a grid: its title, width and how its cells edit.
pub struct Col {
    pub title: &'static str,
    pub width: i32,
    pub style: ColumnButtonStyle,
    pub pick: &'static [&'static str],
    pub read_only: bool,
}

impl Col {
    pub const fn text(title: &'static str, width: i32) -> Col {
        Col {
            title,
            width,
            style: ColumnButtonStyle::Auto,
            pick: &[],
            read_only: false,
        }
    }
    pub const fn check(title: &'static str, width: i32) -> Col {
        Col {
            title,
            width,
            style: ColumnButtonStyle::CheckboxColumn,
            pick: &[],
            read_only: false,
        }
    }
    pub const fn pick(title: &'static str, width: i32, pick: &'static [&'static str]) -> Col {
        Col {
            title,
            width,
            style: ColumnButtonStyle::Auto,
            pick,
            read_only: false,
        }
    }
}

/// An editable grid with a title row and `cols`.
pub fn grid(app: &mut App, form: ComponentId, parent: ComponentId, cols: &[Col]) -> ComponentId {
    let g = app.create_control::<StringGrid>(Some(form), parent);
    {
        let g = &mut app[g];
        g.ctl.set_align(Align::Client);
        g.set_fixed_cols(0);
        g.set_fixed_rows(1);
        let mut o = g.options();
        o.include(GridOption::Editing);
        o.include(GridOption::ColSizing);
        g.set_options(o);
        for c in cols {
            let i = g.add_column(c.title, c.width);
            if let Some(col) = g.columns_mut().get_mut(i) {
                col.button_style = c.style;
                col.pick_list = c.pick.iter().map(|s| s.to_string()).collect();
                col.read_only = c.read_only;
                col.value_checked = "1".into();
                col.value_unchecked = "0".into();
            }
        }
        g.update_columns();
        g.set_row_count(2);
        g.set_fixed_rows(1);
    }
    g.id()
}

/// A row of `bottom` buttons at the right: `(caption, modal result)`.
pub fn dialog_buttons(
    app: &mut App,
    form: ComponentId,
    bar: ComponentId,
    buttons: &[(&str, ModalResult, i32)],
) -> Vec<ComponentId> {
    let mut x = app.control(form).map_or(700, |c| c.client_width()) - 8;
    let mut out = Vec::new();
    for (caption, result, w) in buttons.iter().rev() {
        x -= w + 8;
        let b = app.create_control::<Button>(Some(form), bar);
        app[b].ctl.set_caption(*caption);
        app[b].ctl.set_bounds(x, 9, *w, 26);
        app[b]
            .ctl
            .set_anchors(Anchors::of(&[AnchorKind::Right, AnchorKind::Bottom]));
        app[b].modal_result = *result;
        app[b].default = *result == ModalResult::Ok;
        app[b].cancel = *result == ModalResult::Cancel;
        out.push(b.id());
    }
    out.reverse();
    out
}

/// Runs `f` when button `id` is clicked.
pub fn on_click(app: &mut App, id: ComponentId, f: impl Fn(&mut App) + 'static) {
    if let Some(c) = app.control_mut(id) {
        c.ctl_mut().on_click.set(move |app, _, _| f(app));
    }
}
