//! `DualListDialog` (`TJvDualListDialog`): moves items between two lists
//! (available / chosen) with `>`, `>>`, `<`, `<<` and double clicks.

use crate::app::App;
use crate::component::{Component, ComponentBase, Handle};
use crate::event::Event;
use crate::forms::Form;
use crate::stdctrls::{Button, Label, ListBox};
use crate::strings::Strings;
use crate::types::*;

/// `DualListDialog`.
#[derive(Debug)]
pub struct DualListDialog {
    pub(crate) base: ComponentBase,
    pub title: String,
    pub label1_caption: String,
    pub label2_caption: String,
    pub ok_btn_caption: String,
    pub cancel_btn_caption: String,
    /// `List1`: the items on the left (available).
    pub list1: Strings,
    /// `List2`: the items on the right (chosen).
    pub list2: Strings,
    /// `Sorted`: keep both lists sorted.
    pub sorted: bool,
    pub on_show: Event<()>,
    pub on_close: Event<()>,
}

impl Default for DualListDialog {
    fn default() -> Self {
        DualListDialog {
            base: ComponentBase::default(),
            title: "Select items".into(),
            label1_caption: "&Source:".into(),
            label2_caption: "&Destination:".into(),
            ok_btn_caption: "OK".into(),
            cancel_btn_caption: "Cancel".into(),
            list1: Strings::new(),
            list2: Strings::new(),
            sorted: false,
            on_show: Event::new(),
            on_close: Event::new(),
        }
    }
}

/// Moves the selected item (or, with `all`, every item) from `from` to
/// `to`.
pub fn move_items(app: &mut App, from: Handle<ListBox>, to: Handle<ListBox>, all: bool) {
    let items: Vec<String> = app[from].items().to_vec();
    let i = app[from].item_index();
    let moving: Vec<usize> = if all {
        (0..items.len()).collect()
    } else if i >= 0 && (i as usize) < items.len() {
        vec![i as usize]
    } else {
        Vec::new()
    };
    if moving.is_empty() {
        return;
    }
    let mut target = app[to].items().to_vec();
    target.extend(moving.iter().map(|k| items[*k].clone()));
    let rest: Vec<String> = items
        .iter()
        .enumerate()
        .filter(|(k, _)| !moving.contains(k))
        .map(|(_, s)| s.clone())
        .collect();
    let left = rest.len();
    app[from].items_mut().set_from_vec(rest);
    app[to].items_mut().set_from_vec(target);
    app[from].set_item_index(if left == 0 {
        -1
    } else {
        (i.max(0) as usize).min(left - 1) as i32
    });
}

impl DualListDialog {
    /// `Execute`: `true` (and the lists changed) on OK.
    pub fn execute(&mut self, app: &mut App) -> bool {
        crate::fire!(self.on_show, app, self, &mut ());
        let f = app.create::<Form>(None);
        let fid = f.id();
        {
            let form = &mut app[f];
            form.form.set_caption(self.title.as_str());
            form.form.set_border_style(FormBorderStyle::Dialog);
            form.form.set_position(Position::MainFormCenter);
            form.form.ctl.set_size(460, 330);
        }
        let label = |app: &mut App, text: &str, x: i32| {
            let l = app.create_control::<Label>(Some(fid), fid);
            app[l].set_caption(text);
            app[l].ctl.set_position(x, 8);
        };
        label(app, &self.label1_caption, 12);
        label(app, &self.label2_caption, 258);
        let list = |app: &mut App, items: &Strings, x: i32, name: &str| {
            let l = app.create_named::<ListBox>(Some(fid), name);
            app.set_parent(l.id(), Some(fid));
            app[l].set_sorted(self.sorted);
            app[l].items_mut().set_from_vec(items.to_vec());
            app[l].ctl.set_bounds(x, 28, 190, 236);
            l
        };
        let left = list(app, &self.list1, 12, "List1");
        let right = list(app, &self.list2, 258, "List2");
        for (i, (caption, name, from, to, all)) in [
            (">", "Include", left, right, false),
            (">>", "IncludeAll", left, right, true),
            ("<", "Exclude", right, left, false),
            ("<<", "ExcludeAll", right, left, true),
        ]
        .into_iter()
        .enumerate()
        {
            let b = app.create_named::<Button>(Some(fid), name);
            app.set_parent(b.id(), Some(fid));
            app[b].set_caption(caption);
            app[b].ctl.set_bounds(210, 60 + i as i32 * 34, 40, 26);
            app[b]
                .ctl
                .on_click
                .set(move |app, _, _| move_items(app, from, to, all));
        }
        for (from, to) in [(left, right), (right, left)] {
            app[from].ctl.on_dbl_click.set(move |app, sender, _| {
                let id = sender.base().id();
                app.defer_until_back(id, move |app| move_items(app, from, to, false));
            });
        }
        for (i, (caption, result)) in [
            (self.ok_btn_caption.as_str(), ModalResult::Ok),
            (self.cancel_btn_caption.as_str(), ModalResult::Cancel),
        ]
        .into_iter()
        .enumerate()
        {
            let b = app.create_control::<Button>(Some(fid), fid);
            app[b].set_caption(caption);
            app[b].modal_result = result;
            app[b].default = result == ModalResult::Ok;
            app[b].cancel = result == ModalResult::Cancel;
            app[b].ctl.set_bounds(290 + i as i32 * 84, 276, 76, 25);
        }
        app.sync();
        let r = app.show_modal(fid);
        if r == ModalResult::Ok {
            self.list1 = app[left].items().clone();
            self.list2 = app[right].items().clone();
        }
        app.destroy(fid);
        crate::fire!(self.on_close, app, self, &mut ());
        r == ModalResult::Ok
    }
}

crate::impl_component!(DualListDialog, class = "DualListDialog", base = base);
impl Component for DualListDialog {}
crate::published! {
    impl DualListDialog {
        @base base;
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
        Label1Caption: Str { get(s) s.label1_caption.clone(); set(s, v) s.label1_caption = v; }
        Label2Caption: Str { get(s) s.label2_caption.clone(); set(s, v) s.label2_caption = v; }
        OkBtnCaption: Str { get(s) s.ok_btn_caption.clone(); set(s, v) s.ok_btn_caption = v; }
        CancelBtnCaption: Str { get(s) s.cancel_btn_caption.clone(); set(s, v) s.cancel_btn_caption = v; }
        List1: Strings { get(s) s.list1.to_vec(); set(s, v) s.list1.set_from_vec(v); }
        List2: Strings { get(s) s.list2.to_vec(); set(s, v) s.list2.set_from_vec(v); }
        Sorted: Bool { get(s) s.sorted; set(s, v) s.sorted = v; }
        OnShow: Event (on_show);
        OnClose: Event (on_close);
    }
}
