//! The status bar beyond its panels: the problems counter at the left, and the
//! bar's tint while something is going on (a debug session: the accent; a remote
//! session: teal).  The tint is neutral by default and off with the feature
//! setting `status.tint` = `off`; the text is always there.

use super::*;
use ccl::comctrls::StatusBar;

const TINT_SETTING: &str = "status.tint";

/// The bar color for the state, or `None` for the neutral bar.
pub fn tint_for(debugging: bool, remote: bool, accent: Color) -> Option<Color> {
    if debugging {
        Some(accent)
    } else if remote {
        Some(Color::Rgb(22, 111, 99))
    } else {
        None
    }
}

/// Whether a remote status text means a session (not the idle "Remote: local" or nothing).
pub fn remote_active(text: &str) -> bool {
    !text.is_empty() && text != "Remote: local"
}

impl Ide {
    /// The problems counter at the left of the status bar (errors, warnings).
    pub fn set_problem_counts(&mut self, app: &mut App, errors: usize, warnings: usize) {
        if let Some(s) = self.status.and_then(|s| app.get_mut::<StatusBar>(s)) {
            s.set_problems(Some((errors, warnings)));
        }
    }

    /// The text of a status item changed: the bar's tint follows the debugger and the remote session.
    pub fn status_item_changed(&mut self, app: &mut App, id: &str, text: &str) {
        if self.status.is_none() {
            return;
        }
        let (debug, remote) = match id {
            "debug" => (!text.is_empty(), self.status_tint_remote),
            "remote" => (self.status_tint_debug, remote_active(text)),
            _ => return,
        };
        self.status_tint_debug = debug;
        self.status_tint_remote = remote;
        self.refresh_status_tint(app);
    }

    /// Applies the tint for the current debug/remote state and the `status.tint` setting.
    pub fn refresh_status_tint(&mut self, app: &mut App) {
        let Some(sid) = self.status else { return };
        let tint = if self.feature_setting(TINT_SETTING) == Some("off") {
            None
        } else {
            tint_for(
                self.status_tint_debug,
                self.status_tint_remote,
                ccl::styles::tokens::current().accent,
            )
        };
        if let Some(s) = app.get_mut::<StatusBar>(sid) {
            s.set_tint(tint);
        }
    }

    /// The status bar's overflow chip: a menu of the panels hidden for lack of room (each
    /// does what a click on it would do).
    pub fn status_overflow_menu(&mut self, app: &mut App) {
        let (Some(sid), me) = (self.status, self.me()) else {
            return;
        };
        let items = app[sid].hidden_items();
        let Some(chip) = app[sid].overflow_rect() else {
            return;
        };
        let menu = app.create::<PopupMenu>(Some(me)).id();
        for (index, text) in items {
            let item = app.create_menu_item(Some(me), menu, &text.replace('&', "&&"));
            app[item].on_click.set(move |app, _, _| {
                app.defer_until_back(me, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| {
                        if !ide.feature_status_clicked(app, index) && index >= ide.lsp_panel_base {
                            ide.lsp_panel_clicked(app);
                        }
                    });
                });
            });
        }
        let at = app.client_to_form(sid.id(), Point::new(chip.left, chip.top));
        app.popup(menu, me, at, Some(sid.id()));
    }

    /// A feature setting changed: re-applies what depends on it (the bar's tint).
    pub fn status_setting_changed(&mut self, app: &mut App, key: &str) {
        if key == TINT_SETTING {
            self.refresh_status_tint(app);
        }
        // `.editorconfig` files switched on or off: the open files follow.
        if key == super::editorconfig_ui::SET_ENABLED {
            self.ec_apply_all(app);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::graphics::MonospaceMetrics;
    use ccl::widgetsets::text::TextWidgetset;

    #[test]
    fn the_bar_is_neutral_unless_debugging_or_remote() {
        let accent = Color::Rgb(0, 90, 200);
        assert_eq!(tint_for(false, false, accent), None);
        assert_eq!(tint_for(true, false, accent), Some(accent));
        // Debugging wins over a remote session (it is the more urgent state).
        assert_eq!(tint_for(true, true, accent), Some(accent));
        assert!(tint_for(false, true, accent).is_some_and(|c| c != accent));
        assert!(
            remote_active("Remote: wsl Ubuntu")
                && !remote_active("Remote: local")
                && !remote_active("")
        );
    }

    #[test]
    fn status_feedback_remains_visible_with_real_ide_feature_panels() {
        let dir = crate::designer::ide::test_dirs::TempDir::new("status_layout");
        let path = dir.path().join("source.txt");
        std::fs::write(&path, "alpha\nbeta\n").unwrap();
        let mut app = App::new(Box::new(TextWidgetset::scripted([] as [&str; 0]).silent()));
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.with_taken_as::<Ide, _>(ide, |app, ide| {
            assert!(ide.open_file(app, &path, None));
            ide.update_code_status(app);
            ide.set_status_item(app, "debug", "Paused: main thread");
            ide.set_status_item(app, "git", "main +2 ~1");
            ide.set_status_item(app, "todo", "TODO: 3");
            ide.set_status_item(app, "tasks", "Tasks: 1");
        });
        let status = app[ide].status.unwrap();
        let metrics = MonospaceMetrics {
            cell: Size::new(8, 16),
        };
        for (width, height) in [(1024, 720), (1400, 920)] {
            app[ide].form.ctl.set_size(width, height);
            app.with_taken_as::<Ide, _>(ide, |app, ide| {
                ide.execute(app, IdeCommand::Ext(features::ExtCommand("Clipboard.Show")));
            });
            let empty_feedback = app[ide].last_message.clone();
            assert!(empty_feedback.contains("empty"));
            for message in [
                empty_feedback.as_str(),
                "Could not save the current file because its destination is read-only. Choose another location and try saving the file again.",
            ] {
                app.with_taken_as::<Ide, _>(ide, |app, ide| ide.set_status(app, message));
                app.sync();
                let bar = &app[status];
                bar.measure_panels(&metrics, &Font::default());
                let rects = bar.panel_rects();
                let message_index = bar.panels().iter().position(|p| p.id == "message").unwrap();
                assert!(
                    rects[message_index].width() >= 100,
                    "feedback vanished at {width}: {:?}",
                    rects[message_index]
                );
                assert!(
                    rects[message_index].width() <= 320,
                    "feedback crowded other status items"
                );
                assert_eq!(bar.truncated_text(message_index), Some(message));
                assert_eq!(
                    bar.panel_at(rects[message_index].left + 1),
                    Some(message_index)
                );
                assert!(rects.windows(2).all(|pair| pair[0].right == pair[1].left));
                assert!(
                    rects
                        .iter()
                        .all(|r| r.left >= 0 && r.right <= bar.ctl.width() && r.width() >= 0)
                );
                assert_eq!(rects.last().unwrap().right, bar.ctl.width());
                // Low-value panels are hidden first (listed by the chip); the high-value keep their whole text.
                let hidden = bar.hidden_panels();
                assert_eq!(bar.overflow_rect().is_some(), !hidden.is_empty());
                let least_hidden = hidden
                    .iter()
                    .map(|i| bar.panels().get(*i).unwrap().priority)
                    .min();
                if let Some(least_hidden) = least_hidden {
                    let kept = bar.panels().iter().enumerate().filter(|(i, p)| {
                        !hidden.contains(i) && !p.text.is_empty() && p.priority > 0
                    });
                    assert!(kept.into_iter().all(|(_, p)| p.priority <= least_hidden));
                }
                for id in ["position", "language", "message"] {
                    let index = bar.panels().iter().position(|p| p.id == id).unwrap();
                    assert!(!hidden.contains(&index), "{id} hidden at {width}");
                }
                for id in ["position", "language"] {
                    let index = bar.panels().iter().position(|p| p.id == id).unwrap();
                    assert_eq!(bar.truncated_text(index), None, "{id} clipped at {width}");
                    assert!(!bar.panels().get(index).unwrap().text.is_empty());
                    assert!(rects[index].width() >= 40, "{id} hidden at {width}");
                }
            }
        }
    }
}
