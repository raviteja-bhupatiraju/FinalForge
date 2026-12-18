//! What the data tools share: a database of their own from a connection definition, the
//! progress window of a long operation, and small dialog helpers.

use std::cell::Cell;
use std::rc::Rc;

use ccl::app::App;
use ccl::component::{ComponentId, Handle};
use ccl::forms::Form;
use ccl::types::*;

use crate::dbdata::{Progress, RunnerDb};
use crate::designer::conndefs::ConnectionDef;
use crate::designer::dbmodule::ConnectionSpec;
use crate::designer::ide::features::dbdesigner::ui;
use crate::sqlrun::run;

/// A connection and thread of its own for `spec` (the connection component is only the way to
/// the engine's parameters; it is gone again).
pub fn runner_for(app: &mut App, spec: &ConnectionSpec) -> Result<RunnerDb, String> {
    let conn = run::connect(app, spec, false)?;
    let r = (|| -> Result<RunnerDb, String> {
        let c = ccl::db::transaction::connection(app, conn).ok_or("the connection is gone")?;
        RunnerDb::open(c.engine(), &c.engine_params()?)
    })();
    run::disconnect(app, conn);
    r
}

/// The spec of a definition, or why there is none.
pub fn spec_of(def: &ConnectionDef) -> Result<ConnectionSpec, String> {
    def.spec().ok_or_else(|| {
        format!(
            "{} is not complete: Database Explorer > Edit Connection.",
            def.name
        )
    })
}

/// A small window that shows how far a long operation is and has a Cancel button.  The
/// operation runs on the caller's thread and calls [`ProgressWindow::update`] between its pages;
/// the window keeps the program's messages going.
pub struct ProgressWindow {
    form: Handle<Form>,
    label: ComponentId,
    cancelled: Rc<Cell<bool>>,
    last: std::time::Instant,
}

impl ProgressWindow {
    pub fn open(app: &mut App, title: &str) -> ProgressWindow {
        let f = app.create_form::<Form>();
        {
            let form = app.get_mut::<Form>(f).expect("the progress form");
            form.form.set_caption(title);
            form.form.ctl.set_size(470, 128);
            form.form.set_position(Position::MainFormCenter);
            form.form.set_border_style(FormBorderStyle::Dialog);
        }
        let label = ui::label(app, f.id(), f.id(), "Starting...", 14, 14, 430);
        let cancelled = Rc::new(Cell::new(false));
        let cancel = ui::button(app, f.id(), f.id(), "Cancel", 190, 56, 90);
        let flag = cancelled.clone();
        let lbl = label;
        ui::on_click(app, cancel, move |app| {
            flag.set(true);
            if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(lbl) {
                l.set_caption("Canceling...");
            }
        });
        app.show_form(f);
        app.sync();
        ProgressWindow {
            form: f,
            label,
            cancelled,
            last: std::time::Instant::now(),
        }
    }

    /// Shows `p`; `false` when the user canceled.
    pub fn update(&mut self, app: &mut App, p: &Progress) -> bool {
        if self.last.elapsed() >= std::time::Duration::from_millis(60) || p.total == Some(p.done) {
            let text = match p.total {
                Some(t) if t > 0 => format!("{}  ({}%)", p.note, (p.done.min(t) * 100) / t),
                _ => p.note.clone(),
            };
            if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(self.label) {
                l.set_caption(text);
            }
            self.last = std::time::Instant::now();
        }
        app.process_messages();
        !self.cancelled.get()
    }

    pub fn close(self, app: &mut App) {
        app.destroy(self.form.id());
    }
}

/// `n` with thousands separators.
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The text of a combo box or edit.
pub fn text_of(app: &App, id: ComponentId) -> String {
    if let Some(s) = app.get::<ccl::searchbox::SearchBox>(id) {
        return s.text();
    }
    if let Some(e) = app.get::<ccl::stdctrls::Edit>(id) {
        return e.text().to_string();
    }
    if let Some(c) = app.get::<ccl::stdctrls::ComboBox>(id) {
        return c.text().to_string();
    }
    String::new()
}

pub fn checked(app: &App, id: ComponentId) -> bool {
    app.get::<ccl::stdctrls::CheckBox>(id)
        .is_some_and(|c| c.checked())
}

pub fn set_checked(app: &mut App, id: ComponentId, on: bool) {
    if let Some(c) = app.get_mut::<ccl::stdctrls::CheckBox>(id) {
        c.set_checked(on);
    }
}

/// A file name from the user (`save`: for writing).
pub fn file_name(
    app: &mut App,
    initial: &str,
    filter: &str,
    ext: &str,
    title: &str,
    save: bool,
) -> Option<String> {
    let mut name = initial.to_string();
    ccl::dialogs::prompt_for_file_name(app, &mut name, filter, ext, title, "", save).then_some(name)
}

/// A list of lines in a small read-only window.
pub fn show_text(app: &mut App, title: &str, text: &str, w: i32, h: i32) {
    let f = ui::form(app, title, w, h);
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    // The memo first: a text control made after the buttons would cover them.
    ui::memo(app, f, f, Align::Client, text);
    let ids = ui::dialog_buttons(
        app,
        f,
        bar,
        &[
            ("&Copy", ModalResult::None, 80),
            ("Close", ModalResult::Cancel, 80),
        ],
    );
    let body = text.to_string();
    ui::on_click(app, ids[0], move |app| app.set_clipboard_text(&body));
    app.sync();
    app.show_modal(f);
    app.destroy(f);
}
