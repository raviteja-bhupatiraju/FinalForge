//! $NAME: a desktop window made with egui (on eframe).  egui is immediate
//! mode: `ui` describes the whole window every frame, from the state.

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([420.0, 540.0]), ..Default::default() };
    eframe::run_native("$NAME", options, Box::new(|_cc| Ok(Box::new(TodoApp::default()))))
}

#[derive(Debug, Clone, PartialEq)]
struct Item {
    text: String,
    done: bool,
}

/// Which items the list shows.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Filter {
    #[default]
    All,
    Active,
    Done,
}

impl Filter {
    fn shows(self, item: &Item) -> bool {
        match self {
            Filter::All => true,
            Filter::Active => !item.done,
            Filter::Done => item.done,
        }
    }
}

#[derive(Default)]
struct TodoApp {
    items: Vec<Item>,
    new_item: String,
    filter: Filter,
    celsius: f64,
}

impl TodoApp {
    /// Adds the typed item (not a blank one).
    fn add(&mut self) {
        let text = self.new_item.trim();
        if !text.is_empty() {
            self.items.push(Item { text: text.to_string(), done: false });
        }
        self.new_item.clear();
    }
}

fn fahrenheit(celsius: f64) -> f64 {
    celsius * 9.0 / 5.0 + 32.0
}

impl eframe::App for TodoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("To do");
            ui.horizontal(|ui| {
                let edit = ui.text_edit_singleline(&mut self.new_item);
                let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Add").clicked() || entered {
                    self.add();
                    edit.request_focus();
                }
            });
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.filter, Filter::All, "All");
                ui.selectable_value(&mut self.filter, Filter::Active, "Active");
                ui.selectable_value(&mut self.filter, Filter::Done, "Done");
            });
            ui.separator();
            let mut remove = None;
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (i, item) in self.items.iter_mut().enumerate() {
                    if !self.filter.shows(item) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        let Item { text, done } = item;
                        ui.checkbox(done, text.as_str());
                        if ui.small_button("x").on_hover_text("Delete").clicked() {
                            remove = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = remove {
                self.items.remove(i);
            }
            let done = self.items.iter().filter(|i| i.done).count();
            ui.label(format!("{done} of {} done", self.items.len()));

            ui.separator();
            ui.heading("Temperature");
            ui.add(egui::Slider::new(&mut self.celsius, -40.0..=100.0).text("°C"));
            ui.label(format!("= {:.1} °F", fahrenheit(self.celsius)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_trimmed_items_and_skips_blank_ones() {
        let mut app = TodoApp::default();
        app.new_item = "  milk ".into();
        app.add();
        app.new_item = "   ".into();
        app.add();
        assert_eq!(app.items, vec![Item { text: "milk".into(), done: false }]);
        assert!(app.new_item.is_empty());
    }

    #[test]
    fn filters() {
        let done = Item { text: "a".into(), done: true };
        assert!(Filter::All.shows(&done) && Filter::Done.shows(&done) && !Filter::Active.shows(&done));
    }

    #[test]
    fn converts_temperatures() {
        assert_eq!(fahrenheit(100.0), 212.0);
        assert_eq!(fahrenheit(-40.0), -40.0);
    }
}
