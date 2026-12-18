//! The TaskDialog editor: its texts and icons in an object inspector grid,
//! `Flags` and `CommonButtons` as check lists, the custom `Buttons` and
//! `RadioButtons` in collection editors, the `ProgressBar` and a Test
//! button that runs a copy of the dialog as the program will show it.

use std::rc::Rc;

use ccl::app::App;
use ccl::checklst::CheckListBox;
use ccl::comctrls::{PageControl, TabSheet};
use ccl::component::ComponentId;
use ccl::extdlgs::{TaskDialog, TaskDialogCommonButton, TaskDialogFlag};
use ccl::reflect::Value;
use ccl::types::*;

use super::super::DesignSurface;
use super::collection::{self, Spec};
use super::ui;

/// The identifiers of an enumeration.
fn idents<E: EnumValue + 'static>() -> Vec<&'static str> {
    E::ALL.iter().map(|e| e.ident()).collect()
}

/// The `Flags` choices.
pub fn flag_names() -> Vec<&'static str> {
    idents::<TaskDialogFlag>()
}

/// The `CommonButtons` choices.
pub fn common_button_names() -> Vec<&'static str> {
    idents::<TaskDialogCommonButton>()
}

/// The members of set property `prop` of `id`.
pub fn set_members(app: &App, id: ComponentId, prop: &str) -> Vec<String> {
    match app.get_dyn(id).and_then(|c| c.get_prop(prop)) {
        Some(Value::Set(v)) => v,
        _ => Vec::new(),
    }
}

/// Includes or excludes `member` of set property `prop` of `id`: one undo
/// step.
pub fn toggle_member(
    app: &mut App,
    s: &mut DesignSurface,
    id: ComponentId,
    prop: &str,
    member: &str,
    on: bool,
) -> Result<(), String> {
    let mut v = set_members(app, id, prop);
    let has = v.iter().any(|m| m.eq_ignore_ascii_case(member));
    if has == on {
        return Ok(());
    }
    if on {
        v.push(member.to_string());
    } else {
        v.retain(|m| !m.eq_ignore_ascii_case(member));
    }
    s.set_property_value(app, id, prop, Value::Set(v))
}

/// What a test run returned, in words.
fn outcome(d: &TaskDialog, ok: bool) -> String {
    let button = match d.modal_result {
        1 => "OK".to_string(),
        2 => "Cancel".to_string(),
        4 => "Retry".to_string(),
        6 => "Yes".to_string(),
        7 => "No".to_string(),
        8 => "Close".to_string(),
        n => format!("ModalResult {n}"),
    };
    let mut s = if ok {
        button
    } else {
        format!("{button} (canceled)")
    };
    if d.radio_button >= 0 {
        s.push_str(&format!(", radio button {}", d.radio_button));
    }
    if d.verification_checked {
        s.push_str(", verification checked");
    }
    s
}

/// Test: runs a copy of the designed dialog (its events are the
/// program's, so none run); what it returned.
pub fn test(app: &mut App, target: ComponentId) -> Option<String> {
    app.get::<TaskDialog>(target)?;
    let copy = app.insert_boxed(Box::new(TaskDialog::default()), None);
    app.with_taken(copy, |app, dst| {
        if let Some(src) = app.get_dyn(target) {
            collection::copy_props(src, dst);
        }
    });
    let r = app.with_taken_as::<TaskDialog, _>(copy, |app, d| {
        let ok = d.execute(app);
        outcome(d, ok)
    });
    app.destroy(copy);
    r
}

/// A check list of the members `names` of set property `prop`.
#[allow(clippy::too_many_arguments)]
fn set_list(
    app: &mut App,
    fid: ComponentId,
    parent: ComponentId,
    surface: ComponentId,
    cur: collection::Finder,
    prop: &'static str,
    names: Vec<&'static str>,
    align: Align,
) -> collection::Refresh {
    let (area, _) = ui::area(app, fid, parent, align, 300, &format!("{prop}:"));
    let list = app.create_control::<CheckListBox>(Some(fid), area).id();
    {
        let l = app.get_mut::<CheckListBox>(list).unwrap();
        l.ctl.set_align(Align::Client);
        l.set_items(names.iter().map(|n| n.to_string()).collect());
    }
    let load: collection::Refresh = {
        let (cur, names) = (cur.clone(), names.clone());
        Rc::new(move |app: &mut App| {
            let have = set_members(app, cur(app), prop);
            if let Some(l) = app.get_mut::<CheckListBox>(list) {
                for (i, n) in names.iter().enumerate() {
                    let on = have.iter().any(|m| m.eq_ignore_ascii_case(n));
                    if l.checked(i) != on {
                        l.set_checked(i, on);
                    }
                }
            }
        })
    };
    {
        let load = load.clone();
        app.get_mut::<CheckListBox>(list)
            .unwrap()
            .on_click_check
            .set(move |app, sender, a| {
                let i = a.index;
                let on = sender
                    .downcast_ref::<CheckListBox>()
                    .is_some_and(|l| l.checked(i));
                let Some(member) = names.get(i).copied() else {
                    return;
                };
                let (lid, cur, load) = (sender.base().id(), cur.clone(), load.clone());
                app.defer_until_back(lid, move |app| {
                    let t = cur(app);
                    if let Some(Err(e)) = app
                        .with_taken_as::<DesignSurface, _>(surface, |app, s| {
                            toggle_member(app, s, t, prop, member, on)
                        })
                    {
                        app.show_message(&e);
                    }
                    load(app);
                });
            });
    }
    load
}

/// The spec of the `Buttons` or `RadioButtons` editor.
fn buttons_spec(app: &App, target: ComponentId, path: &str, radio: bool) -> Spec {
    let mut spec = collection::spec_for(app, target, path);
    spec.list_caption = if radio {
        "Radio buttons (choices):".into()
    } else {
        "Custom buttons:".into()
    };
    spec.label = Rc::new(move |i, it| {
        let caption = collection::text(it, "Caption");
        let mut l = if caption.is_empty() {
            format!("{i} - (no caption)")
        } else {
            format!("{i} - {caption}")
        };
        if !radio {
            l.push_str(&format!(
                "  (ModalResult {})",
                collection::text(it, "ModalResult")
            ));
        }
        if collection::prop(it, "Default").and_then(Value::as_bool) == Some(true) {
            l.push_str("  (default)");
        }
        l
    });
    spec.new_item = Rc::new(move |_, _, list| {
        let n = list.len() as i64;
        let mut it = vec![(
            "Caption".to_string(),
            Value::Str(if radio {
                format!("Choice {}", n + 1)
            } else {
                format!("Button {}", n + 1)
            }),
        )];
        if !radio {
            // Custom buttons return 100, 101, ... (Delphi's numbering).
            it.push(("ModalResult".into(), Value::Int(100 + n)));
        }
        it
    });
    spec.hint = Rc::new(move |_, _, _| {
        if radio {
            "The choice is TaskDialog.RadioButton after Execute.  Ctrl+Z undoes a change.".into()
        } else {
            "With tfUseCommandLinks the buttons are command links (CommandLinkHint under the caption).  Ctrl+Z undoes a change.".into()
        }
    });
    spec
}

/// The TaskDialog editor of `target`.  Changes go through the designer
/// (`surface`), one undo step each.
pub fn editor_dialog(app: &mut App, surface: ComponentId, root: ComponentId, target: ComponentId) {
    const W: i32 = 860;
    let name = app
        .get_dyn(target)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let fid = ui::form(app, &format!("Task Dialog Editor - {name}"), W, 600);
    let bar = ui::panel(app, fid, fid, Align::Top, 36);
    let status = ui::status(app, fid);
    let pages = app.create_control::<PageControl>(Some(fid), fid).id();
    app.control_mut(pages)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    let sheet = |app: &mut App, caption: &str| {
        let s = app.create_control::<TabSheet>(Some(fid), pages);
        app.get_mut::<TabSheet>(s).unwrap().set_caption(caption);
        s.id()
    };
    let cur = collection::finder(app, root, target);
    let text_sheet = sheet(app, "Texts and Icons");
    let flags_sheet = sheet(app, "Flags and Buttons");
    let buttons_sheet = sheet(app, "Custom Buttons");
    let radio_sheet = sheet(app, "Radio Buttons");
    let progress_sheet = sheet(app, "Progress Bar");

    let props = collection::object_grid(
        app,
        fid,
        text_sheet,
        surface,
        root,
        cur.clone(),
        "",
        Rc::new(|_: &mut App| {}),
    );
    let flags = set_list(
        app,
        fid,
        flags_sheet,
        surface,
        cur.clone(),
        "Flags",
        flag_names(),
        Align::Left,
    );
    ui::splitter(app, fid, flags_sheet, Align::Left);
    let common = set_list(
        app,
        fid,
        flags_sheet,
        surface,
        cur.clone(),
        "CommonButtons",
        common_button_names(),
        Align::Client,
    );
    let progress_head = ui::header(
        app,
        fid,
        progress_sheet,
        "Shown with tfShowProgressBar (or tfShowMarqueeProgressBar); OnTimer moves it.",
    );
    let _ = progress_head;
    let progress = collection::object_grid(
        app,
        fid,
        progress_sheet,
        surface,
        root,
        cur.clone(),
        "ProgressBar",
        Rc::new(|_: &mut App| {}),
    );
    let set_status = move |app: &mut App, text: &str| ui::set_caption(app, status, text);
    let quiet: collection::ShowAt = {
        let cur = cur.clone();
        Rc::new(move |app: &mut App, _| {
            let t = cur(app);
            let n = collection::items(app, t, "Buttons").len();
            let r = collection::items(app, t, "RadioButtons").len();
            set_status(
                app,
                &format!(
                    "{n} custom button(s), {r} radio button(s).  Test shows the dialog.  Ctrl+Z undoes a change."
                ),
            );
        })
    };
    let buttons = collection::pane(
        app,
        fid,
        buttons_sheet,
        surface,
        root,
        cur.clone(),
        Rc::new(buttons_spec(app, target, "Buttons", false)),
        quiet.clone(),
    );
    let radios = collection::pane(
        app,
        fid,
        radio_sheet,
        surface,
        root,
        cur.clone(),
        Rc::new(buttons_spec(app, target, "RadioButtons", true)),
        quiet.clone(),
    );
    let refresh_all: collection::Refresh = {
        let (buttons, radios) = (buttons.clone(), radios.clone());
        Rc::new(move |app: &mut App| {
            props(app);
            flags(app);
            common(app);
            progress(app);
            buttons.refresh(app);
            radios.refresh(app);
        })
    };

    // Test and Close.
    let tbar = {
        use super::super::iconbar::{self, tool};
        iconbar::icon_bar(
            app,
            fid,
            bar,
            "TaskTest",
            vec![tool(
                "test",
                "play",
                "Test",
                "F9",
                "show the dialog as the program will",
            )],
        )
    };
    tbar.place(app, Rect::bounds(4, 3, tbar.width, 30));
    {
        let cur = cur.clone();
        let bid = tbar.bar;
        tbar.on(app, "test", move |app| {
            let cur = cur.clone();
            app.defer_until_back(bid, move |app| {
                let r = test(app, cur(app)).unwrap_or_default();
                set_status(app, &format!("The dialog returned {r}."));
            });
        });
    }
    ui::label(
        app,
        fid,
        bar,
        "Every change is one undo step of the form (Ctrl+Z, Ctrl+Y).",
        44,
        10,
        420,
    );
    ui::close_button(app, fid, bar, W);
    super::super::action_editor::undo_keys(app, fid, surface, refresh_all.clone());
    refresh_all(app);
    (buttons.show)(
        app,
        if collection::items(app, target, "Buttons").is_empty() {
            -1
        } else {
            0
        },
    );
    (radios.show)(
        app,
        if collection::items(app, target, "RadioButtons").is_empty() {
            -1
        } else {
            0
        },
    );
    app.sync();
    app.show_modal(fid);
    app.destroy(fid);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_and_button_choices_are_the_enumerations() {
        assert!(
            flag_names().contains(&"tfShowProgressBar")
                && flag_names().contains(&"tfUseCommandLinks")
        );
        assert_eq!(common_button_names().first(), Some(&"tcbOk"));
        let mut d = TaskDialog::default();
        d.modal_result = 101;
        d.radio_button = 1;
        d.verification_checked = true;
        assert_eq!(
            outcome(&d, true),
            "ModalResult 101, radio button 1, verification checked"
        );
        let mut d = TaskDialog::default();
        d.modal_result = 2;
        assert_eq!(outcome(&d, false), "Cancel (canceled)");
    }
}
