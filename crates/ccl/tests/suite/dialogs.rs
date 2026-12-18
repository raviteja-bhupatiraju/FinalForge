//! Package H: dialogs, web view, chart tools, print preview and services.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ccl::dialogs::{
    FileDialogBase, OpenDialog, active_input_edits, input_query_multi, question_dlg,
};
use ccl::extdlgs::{
    FontDialog, FontDialogOption, TaskDialog, TaskDialogButtonArgs, TaskDialogCommonButton,
    TaskDialogCommonButtons, TaskDialogFlag, TaskDialogTimerArgs,
};
use ccl::extra::FormStorage;
#[cfg(feature = "file-storage")]
use ccl::extra::appstorage::FileLocation;
use ccl::extra::appstorage::{AppStorage, IniFile};
#[cfg(feature = "ext-dialogs")]
use ccl::extra::{DSADialog, DualListDialog, LoginDialog, ProgressDialog};
#[cfg(feature = "app-services")]
use ccl::extra::{IdleTimer, MRUManager, SearchFiles, StrHolder};
#[cfg(feature = "file-storage")]
use ccl::extra::{JsonStorage, XmlStorage};
use ccl::prelude::*;
#[cfg(feature = "print-preview")]
use ccl::printpreview::PrintPreview;
use ccl::webview::{NavigationStartingArgs, WebView};
use ccl::widgetset::NoGui;

type Step = Box<dyn FnOnce(&mut App, ComponentId)>;

/// Runs one step per idle cycle while a dialog (a form other than `main`)
/// is active.
fn script(
    app: &mut App,
    main: Option<ComponentId>,
    steps: Vec<Step>,
) -> Rc<RefCell<VecDeque<Step>>> {
    let q: Rc<RefCell<VecDeque<Step>>> = Rc::new(RefCell::new(steps.into_iter().collect()));
    let q2 = q.clone();
    app.on_idle.set(move |app, _| {
        let Some(f) = app.screen.active_form() else {
            return;
        };
        if Some(f) == main || !app.exists(f) {
            return;
        }
        let step = q2.borrow_mut().pop_front();
        if let Some(step) = step {
            step(app, f);
        }
    });
    q
}

fn click(name: &'static str) -> Step {
    Box::new(move |app, f| {
        let b = app
            .find_component(f, name)
            .unwrap_or_else(|| panic!("no {name} on the dialog"));
        app.click(b);
    })
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ccl-h-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn task_dialog_button_clicked_can_keep_it_open() {
    let mut app = App::headless();
    let td = app.create::<TaskDialog>(None);
    {
        let d = &mut app[td];
        d.title = "Save the changes?".into();
        d.common_buttons =
            TaskDialogCommonButtons::of(&[TaskDialogCommonButton::Yes, TaskDialogCommonButton::No]);
        d.default_button = TaskDialogCommonButton::No;
        d.add_radio_button("Once");
        d.add_radio_button("Always");
        d.verification_text = "Do not ask again".into();
    }
    let clicks = Rc::new(Cell::new(0));
    let c2 = clicks.clone();
    app[td]
        .on_button_clicked
        .set(move |_, sender, a: &mut TaskDialogButtonArgs| {
            assert!(
                sender.downcast_ref::<TaskDialog>().is_some(),
                "the sender is the dialog"
            );
            c2.set(c2.get() + 1);
            // The first press is refused.
            a.can_close = c2.get() > 1;
        });
    let radio = Rc::new(Cell::new(-1));
    let r2 = radio.clone();
    app[td]
        .on_radio_button_clicked
        .set(move |_, sender, _| r2.set(sender.downcast_ref::<TaskDialog>().unwrap().radio_button));
    script(
        &mut app,
        None,
        vec![
            click("Yes"),
            Box::new(|app, f| {
                // Still open after the refused press; choose "Always".
                let always = app
                    .control(f)
                    .unwrap()
                    .ctl()
                    .children()
                    .iter()
                    .copied()
                    .find(|c| {
                        app.get::<RadioButton>(*c)
                            .is_some_and(|r| r.caption() == "Always")
                    })
                    .unwrap();
                app.click(always);
            }),
            click("Yes"),
        ],
    );
    let ok = app
        .with_taken_as::<TaskDialog, _>(td, |app, d| d.execute(app))
        .unwrap();
    assert!(ok);
    assert_eq!(clicks.get(), 2);
    let d = &app[td];
    assert_eq!(d.modal_result, ModalResult::Yes as i32);
    assert_eq!(d.radio_button, 1);
    assert_eq!(radio.get(), 1, "OnRadioButtonClicked saw the choice");
    assert!(d.form().is_none());
}

#[test]
fn task_dialog_timer_and_progress_bar() {
    let mut app = App::headless();
    let td = app.create::<TaskDialog>(None);
    app[td].flags = ccl::extdlgs::TaskDialogFlags::of(&[
        TaskDialogFlag::CallbackTimer,
        TaskDialogFlag::ShowProgressBar,
    ]);
    let ticks = Rc::new(Cell::new(0));
    let t2 = ticks.clone();
    app[td]
        .on_timer
        .set(move |app, sender, a: &mut TaskDialogTimerArgs| {
            t2.set(t2.get() + 1);
            let d = sender.downcast_mut::<TaskDialog>().unwrap();
            d.progress_bar_mut().position += 50;
            if d.progress_bar().position >= 100 {
                let f = d.form().unwrap();
                app.form_mut(f).unwrap().set_modal_result(ModalResult::Ok);
            }
            a.reset = true;
        });
    let started = Instant::now();
    let ok = app
        .with_taken_as::<TaskDialog, _>(td, |app, d| d.execute(app))
        .unwrap();
    assert!(ok);
    assert_eq!(ticks.get(), 2);
    assert_eq!(app[td].progress_bar().position, 100);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn task_dialog_flags_and_progress_bar_stream() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let td = app.create_named::<TaskDialog>(Some(f.id()), "TaskDialog1");
    {
        let d = &mut app[td];
        d.flags = ccl::extdlgs::TaskDialogFlags::of(&[
            TaskDialogFlag::EnableHyperlinks,
            TaskDialogFlag::ShowProgressBar,
        ]);
        d.progress_bar_mut().max = 250;
        d.default_button = TaskDialogCommonButton::Cancel;
        d.footer_icon = ccl::extdlgs::TaskDialogIcon::Warning;
        d.expand_button_caption = "More".into();
    }
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("tfEnableHyperlinks") && text.contains("ProgressBar.Max = 250"),
        "{text}"
    );
    let mut app2 = App::headless();
    let r = ccl::rfm::load(&mut app2, &text).unwrap();
    let td2 = app2
        .find::<TaskDialog>(r.root.unwrap(), "TaskDialog1")
        .unwrap();
    let d = &app2[td2];
    assert!(d.flags.contains(TaskDialogFlag::ShowProgressBar));
    assert_eq!(d.progress_bar().max, 250);
    assert_eq!(d.default_button, TaskDialogCommonButton::Cancel);
    assert_eq!(d.expand_button_caption, "More");
    assert_eq!(ccl::rfm::write(&app2, r.root.unwrap()), text);
    // Hyperlinks come out of the text.
    let (plain, links) =
        ccl::extdlgs::split_hyperlinks("See <a href=\"https://x.org\">the site</a> now");
    assert_eq!(plain, "See the site now");
    assert_eq!(
        links,
        vec![("https://x.org".to_string(), "the site".to_string())]
    );
}

#[test]
fn font_dialog_font_round_trip_and_apply() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let fd = app.create_named::<FontDialog>(Some(f.id()), "FontDialog1");
    {
        let d = &mut app[fd];
        d.set_font(
            Font {
                name: "Consolas".into(),
                size: 14,
                color: Color::RED,
                ..Font::default()
            }
            .with_style(FontStyle::Bold),
        );
        d.options = ccl::extdlgs::FontDialogOptions::of(&[
            FontDialogOption::Effects,
            FontDialogOption::ApplyButton,
        ]);
        d.min_font_size = 8;
        d.max_font_size = 20;
    }
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("Font.Name = 'Consolas'") && !text.contains("FontName"),
        "{text}"
    );
    let mut app2 = App::headless();
    let r = ccl::rfm::load(&mut app2, &text).unwrap();
    let fd2 = app2
        .find::<FontDialog>(r.root.unwrap(), "FontDialog1")
        .unwrap();
    assert_eq!(app2[fd2].font(), app[fd].font());
    assert_eq!(app2[fd2].max_font_size, 20);
    // Older forms' FontName/FontSize still load.
    let mut app3 = App::headless();
    let r3 = ccl::rfm::load(&mut app3, "object F: Form\n  object D: FontDialog\n    FontName = 'Arial'\n    FontSize = 9\n  end\nend\n").unwrap();
    let d3 = app3.find::<FontDialog>(r3.root.unwrap(), "D").unwrap();
    assert_eq!(
        (app3[d3].font().name.as_str(), app3[d3].font().size),
        ("Arial", 9)
    );

    // Apply shows the font to OnApplyClicked; OK returns it.
    let applied = Rc::new(RefCell::new(String::new()));
    let a2 = applied.clone();
    app[fd].on_apply_clicked.set(move |_, sender, _| {
        *a2.borrow_mut() = sender
            .downcast_ref::<FontDialog>()
            .unwrap()
            .font()
            .name
            .clone()
    });
    script(&mut app, None, vec![click("Apply"), click("OK")]);
    assert!(
        app.with_taken_as::<FontDialog, _>(fd, |app, d| d.execute(app))
            .unwrap()
    );
    assert_eq!(*applied.borrow(), "Consolas");
    assert_eq!(app[fd].font().size, 14);
}

#[test]
fn question_dlg_custom_captions_map_to_results() {
    let mut app = App::headless();
    script(&mut app, None, vec![click("Discard")]);
    let r = question_dlg(
        &mut app,
        "Close",
        "Save the file?",
        MsgDlgType::Confirmation,
        &[
            (ModalResult::Yes, "&Save"),
            (ModalResult::No, "&Discard"),
            (ModalResult::Cancel, "Cancel"),
        ],
        Some(ModalResult::Yes),
    );
    assert_eq!(r, ModalResult::No);
    // Enter presses the default.
    script(
        &mut app,
        None,
        vec![Box::new(|app, _| {
            app.key_down(VirtualKey::RETURN, ShiftState::empty());
        })],
    );
    let r = question_dlg(
        &mut app,
        "Close",
        "Save?",
        MsgDlgType::Confirmation,
        &[(ModalResult::Yes, "&Save"), (ModalResult::No, "&Discard")],
        Some(ModalResult::No),
    );
    assert_eq!(r, ModalResult::No);
    assert_eq!(app.screen.form_count(), 0, "the dialogs were freed");
}

#[test]
fn multi_field_input_query_with_a_password() {
    let mut app = App::headless();
    script(
        &mut app,
        None,
        vec![Box::new(|app, _| {
            let edits = active_input_edits(app);
            assert_eq!(edits.len(), 2);
            assert_eq!(
                app[edits[1]].password_char(),
                Some('*'),
                "the second field is masked"
            );
            assert_eq!(app[edits[0]].password_char(), None);
            app[edits[0]].set_text("ann");
            app[edits[1]].set_text("s3cret");
            app.key_down(VirtualKey::RETURN, ShiftState::empty());
        })],
    );
    let mut values = ["".to_string(), "".to_string()];
    assert!(input_query_multi(
        &mut app,
        "Login",
        &["User:", "\u{1}Password:"],
        &mut values
    ));
    assert_eq!(values, ["ann".to_string(), "s3cret".to_string()]);
    // Cancel leaves the values.
    script(
        &mut app,
        None,
        vec![Box::new(|app, _| {
            app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
        })],
    );
    assert!(!input_query_multi(
        &mut app,
        "Login",
        &["User:"],
        &mut values[..1]
    ));
    assert_eq!(values[0], "ann");
}

#[cfg(feature = "ext-dialogs")]
#[test]
fn login_dialog_checks_and_counts_attempts() {
    let mut app = App::headless();
    let st = app.create::<AppStorage>(None);
    let ld = app.create::<LoginDialog>(None);
    app[ld].app_storage_path = "Login".into();
    ccl::reflect::Reflect::set_prop(&mut app[ld], "AppStorage", Value::Ref(Some(st.id()))).unwrap();
    app[ld]
        .on_check
        .set(|_, _, a: &mut ccl::extra::LoginCheckArgs| a.valid = a.password == "secret");
    let typed = |pw: &'static str| -> Step {
        Box::new(move |app, _| {
            let e = active_input_edits(app);
            app[e[0]].set_text("bob");
            app[e[1]].set_text(pw);
            app.key_down(VirtualKey::RETURN, ShiftState::empty());
        })
    };
    script(&mut app, None, vec![typed("wrong"), typed("secret")]);
    assert!(
        app.with_taken_as::<LoginDialog, _>(ld, |app, d| d.execute(app))
            .unwrap()
    );
    assert_eq!(app[ld].attempt_number, 2);
    assert_eq!(app[st].read_string("Login/UserName", ""), "bob");
}

#[cfg(feature = "ext-dialogs")]
#[test]
fn dsa_dialog_suppressed_after_dont_show_again() {
    let mut app = App::headless();
    let st = app.create::<AppStorage>(None);
    let d = app.create_named::<DSADialog>(None, "AskDelete");
    {
        let dl = &mut app[d];
        dl.text = "Delete the file?".into();
        dl.buttons = MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]);
    }
    ccl::reflect::Reflect::set_prop(&mut app[d], "AppStorage", Value::Ref(Some(st.id()))).unwrap();
    script(
        &mut app,
        None,
        vec![Box::new(|app, f| {
            let c = app.find_component(f, "DontShowAgain").unwrap();
            app.get_mut::<CheckBox>(c).unwrap().set_checked(true);
            let no = app.find_component(f, "No").unwrap();
            app.click(no);
        })],
    );
    let r = app
        .with_taken_as::<DSADialog, _>(d, |app, d| d.execute(app))
        .unwrap();
    assert_eq!(r, ModalResult::No);
    assert!(app[st].read_boolean("DSA/AskDelete/Suppressed", false));
    // Not shown again: the remembered answer, no dialog.
    let before = app.screen.form_count();
    let r = app
        .with_taken_as::<DSADialog, _>(d, |app, d| d.execute(app))
        .unwrap();
    assert_eq!(r, ModalResult::No);
    assert!(app[d].suppressed);
    assert_eq!(app.screen.form_count(), before);
    app.with_taken_as::<DSADialog, _>(d, |app, d| d.reset(app));
    assert!(app[d].remembered(&app).is_none());
}

#[cfg(feature = "ext-dialogs")]
#[test]
fn dual_list_dialog_moves_items() {
    let mut app = App::headless();
    let d = app.create::<DualListDialog>(None);
    app[d].list1 = Strings::from_slice(&["a", "b", "c"]);
    script(
        &mut app,
        None,
        vec![Box::new(|app, f| {
            let l1 = app.find::<ListBox>(f, "List1").unwrap();
            app[l1].set_item_index(1);
            let inc = app.find_component(f, "Include").unwrap();
            app.click(inc);
            app.key_down(VirtualKey::RETURN, ShiftState::empty());
        })],
    );
    assert!(
        app.with_taken_as::<DualListDialog, _>(d, |app, d| d.execute(app))
            .unwrap()
    );
    assert_eq!(app[d].list1.to_vec(), vec!["a", "c"]);
    assert_eq!(app[d].list2.to_vec(), vec!["b"]);
}

#[cfg(feature = "ext-dialogs")]
#[test]
fn progress_dialog_execute_and_run() {
    let mut app = App::headless();
    let p = app.create::<ProgressDialog>(None);
    app[p].interval = 10;
    app[p]
        .on_progress
        .set(|_, _, a: &mut ccl::extra::ProgressArgs| {
            a.position += 25;
            a.continue_ = a.position < 100;
        });
    assert!(
        app.with_taken_as::<ProgressDialog, _>(p, |app, d| d.execute(app))
            .unwrap()
    );
    assert_eq!(app[p].position, 100);
    let r = app
        .with_taken_as::<ProgressDialog, _>(p, |app, d| {
            d.run(app, |ctx| {
                for i in 0..=4 {
                    ctx.set_position(i * 25);
                    ctx.set_text(format!("step {i}"));
                    std::thread::sleep(Duration::from_millis(15));
                }
                Ok(())
            })
        })
        .unwrap();
    assert_eq!(r, Ok(true));
    let err = app
        .with_taken_as::<ProgressDialog, _>(p, |app, d| d.run(app, |_| Err("disk full".into())))
        .unwrap();
    assert_eq!(err, Err("disk full".to_string()));
    // Cancel while a worker runs.
    script(&mut app, None, vec![click("Cancel")]);
    let r = app
        .with_taken_as::<ProgressDialog, _>(p, |app, d| {
            d.run(app, |ctx| {
                while !ctx.cancelled() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Ok(())
            })
        })
        .unwrap();
    assert_eq!(r, Ok(false));
    assert!(app[p].cancelled);
}

#[cfg(feature = "ext-dialogs")]
#[test]
fn thread_component_shows_its_progress_dialog() {
    let mut app = App::headless();
    let p = app.create::<ProgressDialog>(None);
    let t = app.create::<ccl::extra::ThreadComponent>(None);
    app[t].set_thread_dialog(Some(p.id()));
    app.with_taken_as::<ccl::extra::ThreadComponent, _>(t, |app, t| {
        t.execute(app, |ctx| {
            ctx.progress(60, Some("working"));
            std::thread::sleep(Duration::from_millis(30));
            Ok(())
        })
    });
    assert!(app[p].visible(), "shown while the worker runs");
    let until = Instant::now() + Duration::from_secs(5);
    while app[t].one_thread_is_running() && Instant::now() < until {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!app[p].visible(), "hidden when it finished");
    assert_eq!(app[p].position, 60);
    assert_eq!(app[p].text, "working");
}

#[cfg(feature = "app-services")]
#[test]
fn mru_manager_adds_trims_persists_and_rebuilds_the_menu() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let menu = app.create::<MainMenu>(Some(f.id()));
    let file = app.create_menu_item(Some(f.id()), menu.id(), "&File");
    let recent = app.create_menu_item(Some(f.id()), file.id(), "&Recent");
    let st = app.create::<AppStorage>(Some(f.id()));
    let mru = app.create::<MRUManager>(Some(f.id()));
    app.with_taken_as::<MRUManager, _>(mru, |app, m| {
        m.set_capacity(3);
        m.set_app_storage(Some(st.id()));
        m.set_recent_menu(app, Some(recent.id()));
        for file in ["a.txt", "b.txt", "c.txt", "d.txt", "b.txt"] {
            m.add(app, file);
        }
    });
    assert_eq!(app[mru].recent().to_vec(), vec!["b.txt", "d.txt", "c.txt"]);
    let items = app.menu_items(recent.id());
    assert_eq!(items.len(), 3);
    assert_eq!(app.get::<MenuItem>(items[0]).unwrap().caption(), "&1 b.txt");
    assert_eq!(app[st].read_integer("RecentFiles/Count", 0), 3);
    let opened = Rc::new(RefCell::new(String::new()));
    let o2 = opened.clone();
    app[mru]
        .on_recent_file
        .set(move |_, _, a: &mut ccl::extra::RecentFileArgs| {
            *o2.borrow_mut() = a.file_name.clone()
        });
    app.menu_click(items[2]);
    assert_eq!(*opened.borrow(), "c.txt");
    // Another manager reads the same list.
    let mru2 = app.create::<MRUManager>(Some(f.id()));
    app.with_taken_as::<MRUManager, _>(mru2, |app, m| {
        m.set_app_storage(Some(st.id()));
        m.load(app);
    });
    assert_eq!(app[mru2].recent().to_vec(), vec!["b.txt", "d.txt", "c.txt"]);
    app.with_taken_as::<MRUManager, _>(mru, |app, m| m.clear(app));
    assert!(app.menu_items(recent.id()).is_empty());
    assert!(
        !app.get::<MenuItem>(recent).unwrap().enabled(),
        "grayed when empty"
    );
}

#[cfg(feature = "file-storage")]
#[test]
fn xml_json_and_ini_storages_round_trip_through_files() {
    let dir = temp_dir("storage");
    let mut app = App::headless();
    let x = app.create::<XmlStorage>(None);
    let j = app.create::<JsonStorage>(None);
    let i = app.create::<ccl::extra::IniFileStorage>(None);
    // Every kind is an app storage for FormStorage & co.
    for id in [x.id(), j.id(), i.id()] {
        let st = ccl::extra::app_storage_mut(&mut app, id).unwrap();
        st.write_boolean("Options/Sound", true);
        assert!(st.read_boolean("Options/Sound", false));
    }
    // Opened on a file, written, read back by a fresh component.
    for (kind, name) in [("xml", "s.xml"), ("json", "s.json"), ("ini", "s.ini")] {
        let path = dir.join(name).to_string_lossy().into_owned();
        let write = |app: &mut App| -> ComponentId {
            let id = match kind {
                "xml" => app.create::<XmlStorage>(None).id(),
                "json" => app.create::<JsonStorage>(None).id(),
                _ => app.create::<ccl::extra::IniFileStorage>(None).id(),
            };
            let p = path.clone();
            app.with_taken(id, |_, c| {
                if let Some(s) = c.as_any_mut().downcast_mut::<XmlStorage>() {
                    s.set_file_name(p);
                    s.set_location(FileLocation::Custom);
                    s.open().unwrap();
                } else if let Some(s) = c.as_any_mut().downcast_mut::<JsonStorage>() {
                    s.set_file_name(p);
                    s.open().unwrap();
                } else if let Some(s) = c.as_any_mut().downcast_mut::<ccl::extra::IniFileStorage>()
                {
                    s.set_file_name(p);
                    s.open().unwrap();
                }
            });
            id
        };
        let a = write(&mut app);
        {
            let st = ccl::extra::app_storage_mut(&mut app, a).unwrap();
            st.write_string("Form1/Edit1/Text", "line 1\nline \"2\" <&>");
            st.write_integer("Form1/Left", 10);
            st.flush().unwrap();
        }
        let b = write(&mut app);
        let st = ccl::extra::app_storage(&app, b).unwrap();
        assert_eq!(
            st.read_string("Form1/Edit1/Text", ""),
            "line 1\nline \"2\" <&>",
            "{kind}"
        );
        assert_eq!(st.read_integer("Form1/Left", 0), 10, "{kind}");
        assert_eq!(st.folders("Form1"), vec!["Edit1"], "{kind}");
    }
    // The components stream FileName and Location.
    let f = app.create_form::<Form>();
    let xs = app.create_named::<XmlStorage>(Some(f.id()), "XMLStorage1");
    app[xs].set_file_name("settings.xml");
    app[xs].set_location(FileLocation::UserFolder);
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("FileName = 'settings.xml'") && text.contains("Location = flUserFolder"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ini_file_direct_api() {
    let dir = temp_dir("ini");
    let path = dir.join("app.ini");
    {
        let mut ini = IniFile::new(&path).unwrap();
        ini.write_string("Main", "Caption", "Hello world");
        ini.write_integer("Main", "Left", 12);
        ini.write_bool("View", "Toolbar", true);
        ini.update_file().unwrap();
    }
    let ini = IniFile::new(&path).unwrap();
    assert_eq!(ini.read_string("Main", "Caption", ""), "Hello world");
    assert_eq!(ini.read_integer("Main", "Left", 0), 12);
    assert!(ini.read_bool("View", "Toolbar", false));
    assert_eq!(ini.read_sections(), vec!["Main", "View"]);
    assert_eq!(ini.read_section("Main"), vec!["Caption", "Left"]);
    assert!(ini.value_exists("View", "Toolbar") && !ini.section_exists("Nope"));
    assert!(
        ccl::extra::appstorage::get_app_config_dir(false)
            .ends_with(ccl::extra::appstorage::application_name())
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn form_storage_keeps_stored_values() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let st = app.create::<AppStorage>(Some(f.id()));
    let fs = app.create::<FormStorage>(Some(f.id()));
    app[fs].set_app_storage(Some(st.id()));
    app[fs].set_stored_value("LastQuery", "select 1");
    let saving = Rc::new(Cell::new(0));
    let s2 = saving.clone();
    app[fs]
        .on_saving_properties
        .set(move |_, _, _| s2.set(s2.get() + 1));
    app.with_taken_as::<FormStorage, _>(fs, |app, s| s.save(app));
    assert_eq!(saving.get(), 1);
    app[fs].set_stored_value("LastQuery", "changed");
    app.with_taken_as::<FormStorage, _>(fs, |app, s| s.restore(app));
    assert_eq!(app[fs].stored_value("LastQuery"), Some("select 1"));
    // Streams as a collection.
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("StoredValues = <") && text.contains("'LastQuery'"),
        "{text}"
    );
}

#[cfg(feature = "app-services")]
#[test]
fn idle_timer_fires_only_when_idle() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let e1 = app.create_control::<Edit>(Some(f.id()), f.id());
    let e2 = app.create_control::<Edit>(Some(f.id()), f.id());
    app.show_form(f);
    let t = app.create::<IdleTimer>(Some(f.id()));
    app[t].auto_enabled = true;
    app[t].set_interval(40);
    let fired = Rc::new(Cell::new(0));
    let f2 = fired.clone();
    app[t].on_timer.set(move |_, _, _| f2.set(f2.get() + 1));
    // Busy: input every 10 ms for 150 ms.
    for i in 0..15 {
        app.set_focus(if i % 2 == 0 { e1.id() } else { e2.id() });
        app.pump(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fired.get(), 0, "no OnTimer while the user works");
    // Idle: it fires.
    let until = Instant::now() + Duration::from_secs(3);
    while fired.get() == 0 && Instant::now() < until {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(fired.get() >= 1);
    assert!(app[t].running());
}

#[cfg(feature = "process")]
#[test]
fn process_captures_the_output() {
    use ccl::extra::process::{Process, ProcessOption, ProcessOptions};
    let mut app = App::headless();
    let p = app.create::<Process>(None);
    {
        let pr = &mut app[p];
        if cfg!(windows) {
            pr.executable = "cmd".into();
            pr.parameters = Strings::from_slice(&["/c", "echo hello"]);
        } else {
            pr.executable = "sh".into();
            pr.parameters = Strings::from_slice(&["-c", "echo hello"]);
        }
        pr.options = ProcessOptions::of(&[ProcessOption::UsePipes, ProcessOption::NoConsole]);
    }
    let data = Rc::new(RefCell::new(String::new()));
    let d2 = data.clone();
    app[p]
        .on_read_data
        .set(move |_, _, a: &mut ccl::extra::ProcessDataArgs| d2.borrow_mut().push_str(&a.data));
    let ended = Rc::new(Cell::new(false));
    let e2 = ended.clone();
    app[p].on_terminate.set(move |_, _, _| e2.set(true));
    app.with_taken_as::<Process, _>(p, |app, p| p.execute(app))
        .unwrap()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while !ended.get() && Instant::now() < until {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ended.get());
    assert_eq!(data.borrow().trim(), "hello");
    assert_eq!(app[p].exit_code(), Some(0));
    // Waiting for the end.
    app[p].options.include(ProcessOption::WaitOnExit);
    app.with_taken_as::<Process, _>(p, |app, p| p.execute(app))
        .unwrap()
        .unwrap();
    assert_eq!(app[p].output.trim(), "hello");
    assert!(!app[p].running());
}

#[cfg(all(feature = "process", unix))]
// CTRLS-24
#[test]
fn process_output_is_capped_and_destroying_the_component_kills_the_child() {
    use ccl::extra::process::{Process, ProcessOption, ProcessOptions};
    let mut app = App::headless();
    let p = app.create::<Process>(None);
    app[p].executable = "sh".into();
    app[p].parameters = Strings::from_slice(&["-c", "head -c 300000 /dev/zero | tr '\\0' x"]);
    app[p].options = ProcessOptions::of(&[ProcessOption::UsePipes]);
    app[p].max_output = 1000;
    let ended = Rc::new(Cell::new(false));
    let e2 = ended.clone();
    app[p].on_terminate.set(move |_, _, _| e2.set(true));
    app.with_taken_as::<Process, _>(p, |app, p| p.execute(app))
        .unwrap()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while !ended.get() && Instant::now() < until {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ended.get());
    assert!(app[p].output.len() <= 1000, "{}", app[p].output.len());
    // Destroying the component ends a program that keeps running.
    let q = app.create::<Process>(None);
    app[q].executable = "sleep".into();
    app[q].parameters = Strings::from_slice(&["30"]);
    app.with_taken_as::<Process, _>(q, |app, p| p.execute(app))
        .unwrap()
        .unwrap();
    let pid = app[q].process_id();
    app.destroy(q);
    let until = Instant::now() + Duration::from_secs(3);
    let alive = |pid: u32| {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    // A killed child is reaped by the watcher or becomes a zombie `kill -0` still sees:
    // look at its state instead.
    let running = |pid: u32| {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .map(|s| !s.contains(") Z"))
            .unwrap_or(false)
            && alive(pid)
    };
    while running(pid) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!running(pid), "the child outlived its component");
}

#[test]
fn web_view_navigation_history_without_a_browser() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let w = app.create_control::<WebView>(Some(f.id()), f.id());
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let l2 = log.clone();
    app[w]
        .on_navigation_starting
        .set(move |_, _, a: &mut NavigationStartingArgs| {
            l2.borrow_mut().push(format!("start {}", a.uri));
            a.cancel = a.uri.contains("blocked");
        });
    let l3 = log.clone();
    app[w].on_navigation_completed.set(
        move |_, _, a: &mut ccl::webview::NavigationCompletedArgs| {
            l3.borrow_mut().push(format!("done {}", a.uri))
        },
    );
    let l4 = log.clone();
    app[w].on_source_changed.set(move |_, sender, _| {
        l4.borrow_mut().push(format!(
            "source {}",
            sender.downcast_ref::<WebView>().unwrap().location_url()
        ))
    });
    app[w].navigate("https://a.example/");
    app.pump(1);
    app[w].navigate("https://b.example/");
    app.pump(1);
    assert!(app[w].can_go_back() && !app[w].can_go_forward());
    assert_eq!(app[w].location_url(), "https://b.example/");
    app[w].go_back();
    app.pump(1);
    assert_eq!(app[w].location_url(), "https://a.example/");
    assert!(app[w].can_go_forward() && !app[w].can_go_back());
    app[w].go_forward();
    app.pump(1);
    assert_eq!(app[w].location_url(), "https://b.example/");
    // A canceled navigation stays where it was.
    app[w].navigate("https://blocked.example/");
    app.pump(1);
    assert_eq!(app[w].location_url(), "https://b.example/");
    assert_eq!(app[w].history().0.len(), 2);
    assert_eq!(
        log.borrow()[..3],
        [
            "start https://a.example/",
            "source https://a.example/",
            "done https://a.example/"
        ]
    );
    // Without a browser a script result is None.
    let got = Rc::new(Cell::new(true));
    let g2 = got.clone();
    app[w].execute_script_with_result("1 + 1", move |_, r| g2.set(r.is_some()));
    app.pump(1);
    assert!(!got.get());
    // Zoom streams.
    app[w].set_zoom_factor(1.5);
    let text = ccl::rfm::write(&app, f);
    assert!(text.contains("ZoomFactor = 1.5"), "{text}");
}

#[cfg(feature = "print-preview")]
#[test]
fn print_preview_pages_and_zoom() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pv = app.create_control::<PrintPreview>(Some(f.id()), f.id());
    app.control_mut(pv)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 500, 400);
    let pages = vec![ccl::printers::Page::default(); 5];
    app[pv].set_pages(pages, 595, 842);
    assert_eq!(app[pv].page_count(), 5);
    app[pv].set_columns(2);
    assert_eq!(app[pv].pages_per_view(), 2);
    app.with_taken_as::<PrintPreview, _>(pv, |app, p| p.next_page(app));
    assert_eq!(app[pv].page_index(), 2);
    app.with_taken_as::<PrintPreview, _>(pv, |app, p| p.last_page(app));
    assert_eq!(app[pv].page_index(), 4);
    // Two pages side by side fit the width.
    let (a, b) = (app[pv].page_rect(0), app[pv].page_rect(1));
    assert!(
        b.left > a.right && b.right <= 500 && a.bottom <= 400,
        "{a:?} {b:?}"
    );
    app[pv].set_zoom(50);
    assert_eq!(app[pv].zoom_percent(), 50);
}

#[cfg(feature = "app-services")]
#[test]
fn search_files_and_string_holders() {
    let dir = temp_dir("search");
    std::fs::write(dir.join("a.txt"), "x").unwrap();
    std::fs::write(dir.join("b.rs"), "x").unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub").join("c.TXT"), "x").unwrap();
    let mut app = App::headless();
    let s = app.create::<SearchFiles>(None);
    app[s].root_directory = dir.to_string_lossy().into_owned();
    app[s].file_mask = "*.txt".into();
    let found = Rc::new(Cell::new(0));
    let f2 = found.clone();
    app[s]
        .on_find_file
        .set(move |_, _, _: &mut ccl::extra::FoundArgs| f2.set(f2.get() + 1));
    assert!(
        app.with_taken_as::<SearchFiles, _>(s, |app, s| s.search(app))
            .unwrap()
    );
    assert_eq!(app[s].files().count(), 2);
    assert_eq!(found.get(), 2);
    // Aborted from a handler.
    app[s]
        .on_find_file
        .set(|_, _, a: &mut ccl::extra::FoundArgs| a.abort = true);
    assert!(
        !app.with_taken_as::<SearchFiles, _>(s, |app, s| s.search(app))
            .unwrap()
    );
    assert_eq!(app[s].files().count(), 1);
    let _ = std::fs::remove_dir_all(dir);

    let f = app.create_form::<Form>();
    let h = app.create_named::<StrHolder>(Some(f.id()), "SQL");
    app[h]
        .strings_mut()
        .set_from_vec(vec!["select *".into(), "from t".into()]);
    let text = ccl::rfm::write(&app, f);
    let mut app2 = App::headless();
    let r = ccl::rfm::load(&mut app2, &text).unwrap();
    let h2 = app2.find::<StrHolder>(r.root.unwrap(), "SQL").unwrap();
    assert_eq!(app2[h2].strings().to_vec(), vec!["select *", "from t"]);
}

#[cfg(feature = "app-services")]
#[test]
fn app_instances_forward_the_command_line() {
    let mut app = App::headless();
    let id = format!("ccl-test-{}", std::process::id());
    let first = app.create::<ccl::extra::AppInstances>(None);
    let second = app.create::<ccl::extra::AppInstances>(None);
    for i in [first, second] {
        app[i].app_id = id.clone();
        app[i].auto_terminate = false;
    }
    let got = Rc::new(Cell::new(false));
    let g2 = got.clone();
    app[first]
        .on_cmd_line_received
        .set(move |_, _, _: &mut ccl::extra::CmdLineArgs| g2.set(true));
    assert!(
        app.with_taken_as::<ccl::extra::AppInstances, _>(first, |app, i| i.check(app))
            .unwrap()
    );
    assert!(
        !app.with_taken_as::<ccl::extra::AppInstances, _>(second, |app, i| i.check(app))
            .unwrap()
    );
    assert!(app[second].rejected());
    let until = Instant::now() + Duration::from_secs(5);
    while !got.get() && Instant::now() < until {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(got.get(), "the first copy heard from the second");
    assert!(!app.terminated());
}

#[cfg(feature = "fswatch")]
#[test]
fn change_notify_sees_a_new_file() {
    use ccl::extra::changenotify::{ChangeAction, ChangeActions, ChangeNotify};
    let dir = temp_dir("watch");
    let mut app = App::headless();
    let c = app.create::<ChangeNotify>(None);
    app[c].interval = 20;
    app[c].add(
        &dir.to_string_lossy(),
        false,
        ChangeActions::of(&[ChangeAction::FileName]),
    );
    let seen = Rc::new(RefCell::new(Vec::new()));
    let s2 = seen.clone();
    app[c]
        .on_change_notify
        .set(move |_, _, a: &mut ccl::extra::ChangeNotifyArgs| {
            s2.borrow_mut().push(a.path.clone())
        });
    app.with_taken_as::<ChangeNotify, _>(c, |app, c| c.set_active(app, true));
    std::thread::sleep(Duration::from_millis(60));
    std::fs::write(dir.join("new.txt"), "x").unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while seen.borrow().is_empty() && Instant::now() < until {
        app.pump(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        seen.borrow().iter().any(|p| p.ends_with("new.txt")),
        "{:?}",
        seen.borrow()
    );
    app.with_taken_as::<ChangeNotify, _>(c, |app, c| c.set_active(app, false));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn file_dialog_events_and_history() {
    let mut app = App::headless();
    let d = app.create::<OpenDialog>(None);
    app[d].set_file_name("C:/old/a.txt");
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let refuse = Rc::new(Cell::new(true));
    {
        let (l, r) = (log.clone(), refuse.clone());
        app[d]
            .dlg
            .on_can_close
            .set(move |_, _, a: &mut ccl::dialogs::CanCloseArgs| {
                l.borrow_mut().push("canclose".into());
                // The first choice is refused: the dialog shows again.
                a.can_close = !r.replace(false);
            });
        let l = log.clone();
        app[d]
            .dlg
            .on_show
            .set(move |_, _, _| l.borrow_mut().push("show".into()));
        let l = log.clone();
        app[d]
            .dlg
            .on_close
            .set(move |_, _, _| l.borrow_mut().push("close".into()));
        let l = log.clone();
        app[d]
            .dlg
            .on_folder_change
            .set(move |_, _, _| l.borrow_mut().push("folder".into()));
    }
    app.widgetset_as::<NoGui>().unwrap().file_answer = Some(vec!["C:/new/b.txt".into()]);
    assert!(
        app.with_taken_as::<OpenDialog, _>(d, |app, d| d.execute(app))
            .unwrap()
    );
    assert_eq!(
        *log.borrow(),
        vec!["show", "canclose", "canclose", "folder", "close"]
    );
    assert_eq!(app[d].history_list().to_vec(), vec!["C:/new/b.txt"]);
    let log2 = app.widgetset_as::<NoGui>().unwrap().take_log();
    assert_eq!(
        log2.iter().filter(|l| l.starts_with("filedialog")).count(),
        2
    );
    // PromptForFileName.
    let mut name = String::new();
    assert!(ccl::dialogs::prompt_for_file_name(
        &mut app,
        &mut name,
        "Text|*.txt",
        "txt",
        "Open",
        "",
        false
    ));
    assert_eq!(name, "C:/new/b.txt");
    let _ = FileDialogBase::default();
}
