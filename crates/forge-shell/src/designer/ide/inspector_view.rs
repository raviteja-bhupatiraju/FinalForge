//! The Object Inspector's view state between runs: the pinned properties per
//! class, the categories the user opened or closed, the "All Properties
//! (A-Z)" and "Modified Only" modes.  Stored as feature settings
//! (`inspector.*`, and `inspector.events.*` for the Events grid) in the
//! settings file, saved when the user changes them and restored when the
//! settings file is attached.

use super::*;
use crate::designer::propgrid::PropertyGrid;

const PINS: &str = "pins";
const CATEGORIES: &str = "categories";
const ALL: &str = "all";
const MODIFIED: &str = "modified";

pub fn key(events: bool, what: &str) -> String {
    if events {
        format!("inspector.events.{what}")
    } else {
        format!("inspector.{what}")
    }
}

/// `button=Caption,Hint;edit=Text` for the pins of every class.
pub fn encode_pins(pins: &[(String, Vec<String>)]) -> String {
    pins.iter()
        .filter(|(_, n)| !n.is_empty())
        .map(|(c, n)| format!("{c}={}", n.join(",")))
        .collect::<Vec<_>>()
        .join(";")
}

/// The inverse of [`encode_pins`]; malformed parts are skipped.
pub fn decode_pins(text: &str) -> Vec<(String, Vec<String>)> {
    text.split(';')
        .filter_map(|part| {
            let (class, names) = part.split_once('=')?;
            let names: Vec<String> = names
                .split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .collect();
            (!class.trim().is_empty() && !names.is_empty())
                .then(|| (class.trim().to_string(), names))
        })
        .collect()
}

pub fn split_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

impl Ide {
    /// The grid's view state into the settings file.
    pub fn save_inspector_view(&mut self, app: &mut App, events: bool) {
        let g = if events { self.events } else { self.inspector };
        let Some(pg) = g.and_then(|g| app.get::<PropertyGrid>(g)) else {
            return;
        };
        let (pins, cats, grouped, modified) = (
            encode_pins(&pg.pins()),
            pg.toggled_categories().join(","),
            pg.is_grouped(),
            pg.is_modified_only(),
        );
        let f = &mut self.settings.features;
        f.set(&key(events, PINS), pins);
        f.set(&key(events, CATEGORIES), cats);
        f.set(&key(events, ALL), if grouped { "" } else { "true" });
        f.set(&key(events, MODIFIED), if modified { "true" } else { "" });
        self.save_settings(app);
    }

    /// The saved view state into both grids and the menu's check marks.
    pub fn restore_inspector_view(&mut self, app: &mut App) {
        for events in [false, true] {
            let g = if events { self.events } else { self.inspector };
            let Some(g) = g else { continue };
            let f = &self.settings.features;
            let pins = f
                .get(&key(events, PINS))
                .map(decode_pins)
                .unwrap_or_default();
            let cats = f
                .get(&key(events, CATEGORIES))
                .map(split_list)
                .unwrap_or_default();
            let (grouped, modified) = (
                !f.get_bool(&key(events, ALL), false),
                f.get_bool(&key(events, MODIFIED), false),
            );
            app.with_taken_as::<PropertyGrid, _>(g, |app, pg| {
                pg.set_pins(pins);
                pg.set_toggled_categories(cats);
                pg.set_view(app, grouped, modified);
            });
            for (ev, mode, id) in self.inspector_menu_items.clone() {
                if ev == events
                    && let Some(m) = app.get_mut::<MenuItem>(id)
                {
                    match mode {
                        0 => m.set_checked(!grouped),
                        1 => m.set_checked(modified),
                        _ => {}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_round_trip_per_class() {
        let pins = vec![
            (
                "button".to_string(),
                vec!["Caption".to_string(), "Hint".to_string()],
            ),
            ("edit".to_string(), vec!["Text".to_string()]),
        ];
        let text = encode_pins(&pins);
        assert_eq!(text, "button=Caption,Hint;edit=Text");
        assert_eq!(decode_pins(&text), pins);
    }

    #[test]
    fn empty_and_malformed_pins_are_dropped() {
        assert_eq!(encode_pins(&[("label".into(), vec![])]), "");
        assert!(decode_pins("").is_empty());
        assert_eq!(
            decode_pins("junk;=x;a=;b=Name"),
            vec![("b".to_string(), vec!["Name".to_string()])]
        );
    }

    #[test]
    fn keys_separate_the_two_grids() {
        assert_eq!(key(false, PINS), "inspector.pins");
        assert_eq!(key(true, CATEGORIES), "inspector.events.categories");
    }
}
