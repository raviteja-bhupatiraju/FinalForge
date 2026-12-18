//! Preview as: the device the form being designed is shown on (a phone, a tablet, a desktop window) and
//! Light or Dark for its Material style; kept per form in the project's `.forge/preview.txt`.

use std::path::Path;

use super::*;
use crate::designer::device::{self, Device, Prefs};

impl Ide {
    /// The project folder and the form file's name in it (with `/`) of the form being designed.
    pub fn preview_key(&self, app: &mut App) -> Option<(std::path::PathBuf, String)> {
        let file = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()?;
        let (dir, _) = crate::lang::form_project(Path::new(&file))?;
        let rel = Path::new(&file)
            .strip_prefix(&dir)
            .ok()?
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        Some((dir, rel))
    }

    /// After a form was loaded: the preview kept for it (the file already has the size it was saved with).
    pub fn restore_preview(&mut self, app: &mut App) {
        let prefs = self
            .preview_key(app)
            .map(|(dir, rel)| device::load_prefs(&dir, &rel))
            .unwrap_or_default();
        self.with_surface(app, |_, s| {
            s.designer.device = device::find(&prefs.device);
            s.designer.desktop_size = prefs.desktop;
        });
    }

    /// Preview as `device` (`None`: the desktop window); the choice is kept for the form.
    pub fn preview_as(&mut self, app: &mut App, device: Option<&'static Device>) {
        let result = self.with_surface(app, |app, s| s.set_device(app, device));
        match result {
            Some(Ok(())) => {
                let prefs = self
                    .with_surface(app, |_, s| Prefs {
                        device: s
                            .designer
                            .device
                            .map(|d| d.key.to_string())
                            .unwrap_or_default(),
                        desktop: s.designer.desktop_size,
                    })
                    .unwrap_or_default();
                if let Some((dir, rel)) = self.preview_key(app)
                    && let Err(e) = device::save_prefs(&dir, &rel, &prefs)
                {
                    self.set_status(app, format!("Could not keep the preview choice: {e}"));
                    return;
                }
                self.set_status(app, match device {
                    Some(d) => format!("Previewing as {}: the form is {} x {} dp; the dashed lines are the system bars.", d.title, d.width, d.height),
                    None => "Previewing as a desktop window.".to_string(),
                });
                self.refresh(app);
            }
            Some(Err(e)) => self.set_status(app, format!("Preview: {e}")),
            None => {}
        }
    }

    /// Light or Dark for the design surface (the form's Material `StyleName`).
    pub fn preview_dark(&mut self, app: &mut App, dark: bool) {
        match self.with_surface(app, |app, s| s.set_dark_preview(app, dark)) {
            Some(Ok(())) => {
                self.set_status(
                    app,
                    format!("The form is shown in {}.", device::material_style(dark)),
                );
                self.refresh(app);
            }
            Some(Err(e)) => self.set_status(app, format!("Preview: {e}")),
            None => {}
        }
    }

    /// The "Preview as" items of the designer's context menu.
    pub fn preview_menu(&mut self, app: &mut App, popup: ComponentId) {
        let me = self.me();
        let (current, dark) = self
            .with_surface(app, |app, s| (s.designer.device, s.is_dark_preview(app)))
            .unwrap_or((None, false));
        let parent = app.create_menu_item(Some(me), popup, "Pre&view as");
        let mut entries: Vec<(String, Option<&'static Device>)> =
            vec![(device::DESKTOP_TITLE.to_string(), None)];
        entries.extend(
            device::DEVICES
                .iter()
                .map(|d| (d.title.to_string(), Some(d))),
        );
        for (title, d) in entries {
            let item = app.create_menu_item(Some(me), parent.id(), &title);
            if let Some(mi) = app.get_mut::<MenuItem>(item) {
                mi.set_checked(current == d);
                mi.on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.preview_as(app, d));
                });
            }
        }
        let item = app.create_menu_item(Some(me), popup, "&Dark Material style");
        if let Some(mi) = app.get_mut::<MenuItem>(item) {
            mi.set_checked(dark);
            mi.on_click.set(move |app, _, _| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.preview_dark(app, !dark));
            });
        }
    }
}
