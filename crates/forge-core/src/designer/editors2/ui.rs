//! Small builders shared by the editors' dialogs.

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::controls::*;
use ccl::extctrls::{Panel, Splitter};
use ccl::forms::Form;
use ccl::stdctrls::{Button, Label};
use ccl::types::*;

/// A sizeable dialog form, centered on the IDE.
pub fn form(app: &mut App, title: &str, w: i32, h: i32) -> ComponentId {
    let f = app.create_form::<Form>();
    let form = app.get_mut::<Form>(f).unwrap();
    form.form.set_caption(title);
    form.form.ctl.set_size(w, h);
    form.form.set_position(Position::MainFormCenter);
    f.id()
}

/// A borderless panel aligned `align`, `size` wide or high.
pub fn panel(
    app: &mut App,
    owner: ComponentId,
    parent: ComponentId,
    align: Align,
    size: i32,
) -> ComponentId {
    let p = app.create_control::<Panel>(Some(owner), parent);
    let pn = app.get_mut::<Panel>(p).unwrap();
    match align {
        Align::Top | Align::Bottom => pn.ctl.set_height(size),
        Align::Left | Align::Right => pn.ctl.set_width(size),
        _ => {}
    }
    pn.ctl.set_align(align);
    pn.bevel_outer = BevelKind::None;
    p.id()
}

/// A caption strip at the top of `parent`.
pub fn header(app: &mut App, owner: ComponentId, parent: ComponentId, text: &str) -> ComponentId {
    let p = panel(app, owner, parent, Align::Top, 24);
    let panel = app.get_mut::<Panel>(p).unwrap();
    panel.alignment = Alignment::LeftJustify;
    panel.border_width = 4;
    panel.set_caption(text);
    p
}

/// A panel aligned `align` with a 4 pixel border and a caption strip.
pub fn area(
    app: &mut App,
    owner: ComponentId,
    parent: ComponentId,
    align: Align,
    size: i32,
    text: &str,
) -> (ComponentId, ComponentId) {
    let p = panel(app, owner, parent, align, size);
    app.get_mut::<Panel>(p).unwrap().border_width = 4;
    let h = header(app, owner, p, text);
    (p, h)
}

/// A splitter aligned `align`.
pub fn splitter(
    app: &mut App,
    owner: ComponentId,
    parent: ComponentId,
    align: Align,
) -> ComponentId {
    let s = app.create_control::<Splitter>(Some(owner), parent);
    let ctl = app[s].ctl_mut();
    ctl.set_align(align);
    if matches!(align, Align::Top | Align::Bottom) {
        ctl.set_height(5);
        ctl.set_cursor(Cursor::VSplit);
    } else {
        ctl.set_width(5);
    }
    s.id()
}

/// Sets a panel's caption.
pub fn set_caption(app: &mut App, panel: ComponentId, text: &str) {
    if let Some(p) = app.get_mut::<Panel>(panel)
        && p.caption() != text
    {
        p.set_caption(text);
    }
}

/// A button at `r` with a hint.
pub fn button(
    app: &mut App,
    owner: ComponentId,
    parent: ComponentId,
    caption: &str,
    r: Rect,
    hint: &str,
) -> ComponentId {
    let b = app.create_control::<Button>(Some(owner), parent);
    let btn = app.get_mut::<Button>(b).unwrap();
    btn.ctl.set_caption(caption);
    btn.ctl.set_bounds(r.left, r.top, r.width(), r.height());
    btn.ctl.set_hint(hint);
    btn.ctl.set_show_hint(!hint.is_empty());
    b.id()
}

/// A Close button at the right of bar `bar` of a form `w` wide.
pub fn close_button(app: &mut App, owner: ComponentId, bar: ComponentId, w: i32) -> ComponentId {
    let b = button(
        app,
        owner,
        bar,
        "Close",
        Rect::bounds(w - 16 - 80 - 6, 5, 80, 26),
        "",
    );
    let btn = app.get_mut::<Button>(b).unwrap();
    btn.modal_result = ModalResult::Ok;
    btn.cancel = true;
    // A bar inside a page that is not laid out yet is narrow when the button is made, and anchors
    // keep the distances of that moment: the button follows the bar's right edge itself.
    let bid = b;
    if let Some(c) = app.control_mut(bar) {
        c.ctl_mut().on_resize.add(move |app, sender, _| {
            let bw = sender.downcast_ref::<Panel>().map_or(0, |p| p.ctl.width());
            if bw > 0
                && let Some(btn) = app.get_mut::<Button>(bid)
            {
                btn.ctl.set_left(bw - 80 - 6);
            }
        });
    }
    b
}

/// A label at (`x`, `y`).
pub fn label(
    app: &mut App,
    owner: ComponentId,
    parent: ComponentId,
    caption: &str,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let l = app.create_control::<Label>(Some(owner), parent);
    app[l].ctl.set_bounds(x, y, w, 18);
    app[l].set_caption(caption);
    l.id()
}

/// A status line at the bottom of `form`.
pub fn status(app: &mut App, form: ComponentId) -> ComponentId {
    let p = panel(app, form, form, Align::Bottom, 24);
    let pn = app.get_mut::<Panel>(p).unwrap();
    pn.alignment = Alignment::LeftJustify;
    pn.border_width = 6;
    p
}
