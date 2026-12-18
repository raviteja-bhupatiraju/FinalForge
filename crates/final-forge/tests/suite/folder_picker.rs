//! The folder chooser of the terminal widgetset, driven by keys: a typed path, Tab, Enter; a pick from Recent; a
//! pin; and the IDE's dialogs, which carry their purpose and the workspace's places.  The recents are kept by the
//! shared `SelectDirectoryDialog` result path, not by its callers.

use std::path::{Path, PathBuf};

use ccl::dialogs::SelectDirectoryDialog;
use ccl::folder_picker::store;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use ccl::widgetsets::tui::{HeadlessHandle, TuiWidgetset};

fn tree(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rs_folderpick_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    for n in ["alpha", "alpine", "beta"] {
        std::fs::create_dir_all(d.join(n)).unwrap();
    }
    d
}

fn boot() -> (App, HeadlessHandle) {
    let (ws, term) = TuiWidgetset::headless(120, 40);
    (App::new(Box::new(ws)), term)
}

fn press(term: &HeadlessHandle, key: VirtualKey) {
    term.key(key, ShiftState::empty());
}

/// Opens the dialog for `purpose` at `initial` with the keys already queued; the folder chosen, if any.
fn pick(app: &mut App, purpose: &str, initial: &Path, keys: impl FnOnce()) -> Option<String> {
    let dlg = app.create::<SelectDirectoryDialog>(None);
    app[dlg].set_purpose(purpose);
    app[dlg].set_initial_dir(initial.to_string_lossy().into_owned());
    keys();
    let chosen = app
        .with_taken_as::<SelectDirectoryDialog, _>(dlg, |app, d| {
            d.execute(app).then(|| d.file_name.clone())
        })
        .flatten();
    app.destroy(dlg);
    chosen
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[test]
fn a_typed_path_completes_with_tab_and_enter_accepts_and_is_recorded() {
    let d = tree("type");
    let (mut app, term) = boot();
    let chosen = pick(&mut app, "open", &d, || {
        // "al" is shared by alpha and alpine: Tab completes "alp"; "h" and Tab finish alpha/.
        term.type_text("al");
        press(&term, VirtualKey::TAB);
        term.type_text("h");
        press(&term, VirtualKey::TAB);
        press(&term, VirtualKey::RETURN);
    });
    assert_eq!(chosen, Some(text(&d.join("alpha"))));
    let st = store().load();
    assert_eq!(st.recent, [text(&d.join("alpha"))]);
    assert_eq!(st.by_purpose["open"], st.recent);
    // A pasted full path with `~` or a variable works too; a missing folder is refused (Enter stays), Esc cancels.
    let none = pick(&mut app, "open", &d, || {
        term.type_text("nowhere");
        press(&term, VirtualKey::RETURN);
        press(&term, VirtualKey::ESCAPE);
    });
    assert_eq!(none, None);
    assert_eq!(store().load().recent.len(), 1, "a cancel records nothing");
}

#[test]
fn a_recent_folder_is_picked_with_ctrl_r_and_enter_and_missing_ones_are_refused() {
    let d = tree("recent");
    let (mut app, term) = boot();
    for name in ["beta", "alpha"] {
        let n = pick(&mut app, "export", &d, || {
            term.type_text(name);
            press(&term, VirtualKey::RETURN);
        });
        assert_eq!(n, Some(text(&d.join(name))));
    }
    assert_eq!(
        store().load().recent,
        [text(&d.join("alpha")), text(&d.join("beta"))],
        "newest first"
    );
    // The newest is the first row; Down and Enter take the older one.
    let other = tree("recent_other");
    let chosen = pick(&mut app, "export", &other, || {
        term.ctrl('r');
        press(&term, VirtualKey::DOWN);
        press(&term, VirtualKey::RETURN);
    });
    assert_eq!(chosen, Some(text(&d.join("beta"))));
    assert_eq!(
        store().load().recent[0],
        text(&d.join("beta")),
        "picking moves it to the front"
    );
    // A recent folder that is gone is refused, so Enter does not end the dialog; Esc does.
    std::fs::remove_dir_all(d.join("beta")).unwrap();
    let chosen = pick(&mut app, "export", &other, || {
        term.ctrl('r');
        press(&term, VirtualKey::RETURN);
        press(&term, VirtualKey::ESCAPE);
    });
    assert_eq!(chosen, None);
}

#[test]
fn ctrl_d_pins_the_folder_shown_and_again_unpins_it() {
    let d = tree("pin");
    let (mut app, term) = boot();
    let r = pick(&mut app, "", &d.join("beta"), || {
        term.ctrl('d');
        press(&term, VirtualKey::ESCAPE);
    });
    assert_eq!(r, None);
    assert_eq!(store().load().pins, [text(&d.join("beta"))]);
    pick(&mut app, "", &d.join("beta"), || {
        term.ctrl('d');
        press(&term, VirtualKey::ESCAPE);
    });
    assert!(store().load().pins.is_empty());
}

#[test]
fn the_ides_folder_dialogs_carry_their_purpose_and_the_workspace_places() {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    final_forge::designer::ide::features::set_extra_features(None);
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let root = tree("ide");
    let dlg = app
        .with_taken_as::<final_forge::designer::ide::Ide, _>(ide.id(), |app, i| {
            i.open_folder_dir(app, &root);
            i.folder_dialog(app, "open-project", "Open Project")
        })
        .unwrap();
    assert_eq!(app[dlg].purpose(), "open-project");
    assert!(
        app[dlg].places().contains(&text(&root)),
        "{:?}",
        app[dlg].places()
    );
    app.destroy(dlg);
}
