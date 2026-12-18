//! Connection Settings: the parts of a definition the connection wizard does not edit: its
//! folder, type and color, the flags the SQL editor honors (read-only, confirm, manual
//! commit), the statements run when it connects, and the SSH tunnel.

use ccl::app::App;
use ccl::stdctrls::{CheckBox, ComboBox, Edit, Memo, ScrollStyle};
use ccl::types::*;

use crate::designer::conndefs::{ConnectionDef, KINDS, parse_color};
use crate::designer::ide::features::dbdesigner::ui;

/// What is wrong with `d`'s settings (none: fine).
pub fn problems(d: &ConnectionDef) -> Vec<String> {
    let mut out = Vec::new();
    if !d.color.trim().is_empty() && parse_color(&d.color).is_none() {
        out.push(format!("The color {} is not #RRGGBB.", d.color.trim()));
    }
    if !d.kind.trim().is_empty()
        && !KINDS
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case(d.kind.trim()))
        && d.color.trim().is_empty()
    {
        out.push(format!(
            "The type {} has no color of its own: give it one.",
            d.kind.trim()
        ));
    }
    if !d.ssh_host.trim().is_empty() && d.engine_kind().is_some_and(|e| e.is_file()) {
        out.push("A file database is not reached through SSH.".into());
    }
    out
}

/// Edits the settings of `def` in a dialog: the changed definition, or `None` when canceled.
pub fn edit(app: &mut App, def: &ConnectionDef) -> Option<ConnectionDef> {
    let f = ui::form(app, &format!("Connection settings: {}", def.name), 640, 560);
    // The button bar first: an aligned panel takes its edge before the client panel takes the rest.
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    ui::dialog_buttons(
        app,
        f,
        bar,
        &[
            ("OK", ModalResult::Ok, 90),
            ("Cancel", ModalResult::Cancel, 90),
        ],
    );
    let top = ui::panel(app, f, f, Align::Client, 0);
    let mut y = 12;
    let row =
        |app: &mut App, caption: &str, y: i32| ui::label(app, f, top, caption, 12, y + 3, 120);
    row(app, "&Folder", y);
    let folder = ui::edit(app, f, top, &def.folder, 140, y, 470);
    y += 32;
    row(app, "&Type", y);
    let kinds: Vec<&str> = std::iter::once("")
        .chain(KINDS.iter().map(|(k, _)| *k))
        .collect();
    let kind = ui::combo(app, f, top, &kinds, &def.kind, 140, y, 200, false);
    ui::label(app, f, top, "Colo&ur", 360, y + 3, 60);
    let color = ui::edit(app, f, top, &def.color, 420, y, 100);
    y += 32;
    let read_only = ui::check(
        app,
        f,
        top,
        "&Read-only: the SQL editor refuses statements that change anything",
        140,
        y,
        470,
    );
    y += 24;
    let confirm = ui::check(
        app,
        f,
        top,
        "Con&firm statements that change anything (always for Production)",
        140,
        y,
        470,
    );
    y += 24;
    let manual = ui::check(
        app,
        f,
        top,
        "&Manual commit: no auto-commit in the SQL editor (always for Production)",
        140,
        y,
        470,
    );
    y += 32;
    row(app, "&Init SQL", y);
    let init = app.create_control::<Memo>(Some(f), top);
    app[init].ctl.set_bounds(140, y, 470, 70);
    app[init].set_scroll_bars(ScrollStyle::Vertical);
    app[init].set_text(&def.init_sql);
    y += 80;
    ui::label(
        app,
        f,
        top,
        "Run when the SQL editor connects, one statement a line.",
        140,
        y,
        470,
    );
    y += 30;
    row(app, "SSH &host", y);
    let ssh_host = ui::edit(app, f, top, &def.ssh_host, 140, y, 300);
    ui::label(app, f, top, "&Port", 456, y + 3, 40);
    let ssh_port = ui::edit(
        app,
        f,
        top,
        &if def.ssh_port > 0 {
            def.ssh_port.to_string()
        } else {
            String::new()
        },
        500,
        y,
        110,
    );
    y += 32;
    row(app, "SSH &user", y);
    let ssh_user = ui::edit(app, f, top, &def.ssh_user, 140, y, 200);
    y += 32;
    row(app, "SSH &key file", y);
    let ssh_key = ui::edit(app, f, top, &def.ssh_key, 140, y, 470);
    y += 28;
    ui::label(
        app,
        f,
        top,
        "The tunnel uses the system's ssh (a key or the agent).",
        140,
        y,
        470,
    );
    for (id, on) in [
        (read_only, def.read_only),
        (confirm, def.confirm),
        (manual, def.manual_commit),
    ] {
        if let Some(c) = app.get_mut::<CheckBox>(id) {
            c.set_checked(on);
        }
    }
    let mut out = None;
    loop {
        if app.show_modal(f) != ModalResult::Ok {
            break;
        }
        let text = |app: &App, id| {
            app.get::<Edit>(id)
                .map(|e| e.text().trim().to_string())
                .unwrap_or_default()
        };
        let checked = |app: &App, id| app.get::<CheckBox>(id).is_some_and(|c| c.checked());
        let mut d = def.clone();
        d.folder = text(app, folder).replace('\\', "/");
        d.kind = app
            .get::<ComboBox>(kind)
            .map(|c| c.text().trim().to_string())
            .unwrap_or_default();
        d.color = text(app, color);
        d.read_only = checked(app, read_only);
        d.confirm = checked(app, confirm);
        d.manual_commit = checked(app, manual);
        d.init_sql = app
            .get::<Memo>(init)
            .map(|m| m.text().trim().to_string())
            .unwrap_or_default();
        d.ssh_host = text(app, ssh_host);
        d.ssh_port = text(app, ssh_port).parse().unwrap_or(0);
        d.ssh_user = text(app, ssh_user);
        d.ssh_key = text(app, ssh_key);
        let bad = problems(&d);
        if bad.is_empty() {
            out = Some(d);
            break;
        }
        app.show_message(&bad.join("\n"));
    }
    app.destroy(f);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_kinds_and_ssh_are_checked() {
        let ok = ConnectionDef {
            name: "A".into(),
            engine: "postgres".into(),
            kind: "Production".into(),
            color: "#C62828".into(),
            ssh_host: "gw".into(),
            ..Default::default()
        };
        assert!(problems(&ok).is_empty());
        assert!(
            problems(&ConnectionDef {
                color: "red".into(),
                ..ok.clone()
            })[0]
                .contains("#RRGGBB")
        );
        assert!(
            problems(&ConnectionDef {
                kind: "Staging".into(),
                color: String::new(),
                ..ok.clone()
            })[0]
                .contains("no color")
        );
        assert!(
            problems(&ConnectionDef {
                kind: "Staging".into(),
                color: "#112233".into(),
                ..ok.clone()
            })
            .is_empty()
        );
        assert!(
            problems(&ConnectionDef {
                engine: "sqlite".into(),
                ..ok
            })[0]
                .contains("file database")
        );
    }
}
