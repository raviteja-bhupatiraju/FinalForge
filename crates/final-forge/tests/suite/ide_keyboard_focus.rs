//! Keyboard navigation between the IDE panes: the view-focus keys and F6.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

#[test]
fn panes_take_the_keyboard_from_view_focus_and_f6() {
    final_forge::register_languages();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let (explorer, structure, palette, output, editors) = {
        let i = &app[ide];
        (
            i.explorer.unwrap().id(),
            i.structure.unwrap().id(),
            i.palette.unwrap().id(),
            i.output.unwrap().id(),
            i.editor_pages.unwrap().id(),
        )
    };
    let ctrl_shift = ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]);
    // Delphi's Project Manager key (the IDE layer's default profile).
    app.key_down(
        VirtualKey(0x7A),
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Alt]),
    );
    assert_eq!(app.focused(), Some(explorer), "Ctrl+Alt+F11: Projects");
    app.key_down(VirtualKey::from_char('U'), ctrl_shift);
    assert_eq!(
        app.focused(),
        Some(output),
        "Shift+Ctrl+U: Output, the bottom pane shown"
    );
    app.key_down(
        VirtualKey::from_char('P'),
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Alt]),
    );
    assert_eq!(app.focused(), Some(palette), "Ctrl+Alt+P: the Tool Palette");
    app.key_down(
        VirtualKey(0x7A),
        ShiftState::of(&[ShiftKey::Shift, ShiftKey::Alt]),
    );
    assert_eq!(app.focused(), Some(structure), "Shift+Alt+F11: Structure");
    app.key_down(
        VirtualKey::from_char('1'),
        ShiftState::of(&[ShiftKey::Ctrl]),
    );
    let in_editor = |app: &App| {
        app.focused()
            .is_some_and(|f| app.is_ancestor_of(editors, f))
    };
    assert!(in_editor(&app), "Ctrl+1: the editor area");
    // F6 visits every pane and comes back; Shift+F6 goes back.
    let mut seen = Vec::new();
    for _ in 0..6 {
        app.key_down(VirtualKey(0x75), ShiftState::empty());
        seen.push(app.focused());
        if in_editor(&app) {
            break;
        }
    }
    for want in [explorer, palette, structure, output] {
        assert!(seen.contains(&Some(want)), "F6 reaches {want:?}: {seen:?}");
    }
    assert!(in_editor(&app), "and comes round to the editor: {seen:?}");
    app.key_down(VirtualKey(0x75), ShiftState::of(&[ShiftKey::Shift]));
    assert_eq!(app.focused(), seen[seen.len() - 2]);
}
