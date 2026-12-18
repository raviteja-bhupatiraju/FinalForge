//! $NAME: a to-do list in the terminal, drawn with ratatui.  Run it in a
//! terminal (`cargo run`): Up/Down move, Space marks done, a adds, d
//! deletes, q quits.

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, List, ListItem, ListState, Paragraph};
use ratatui::{DefaultTerminal, Frame};

fn main() -> std::io::Result<()> {
    let terminal = ratatui::init();
    let result = App::new().run(terminal);
    ratatui::restore();
    result
}

struct Item {
    text: String,
    done: bool,
}

/// The program's state: `key` changes it, `draw` shows it.
struct App {
    items: Vec<Item>,
    list: ListState,
    /// The new item's text while it is typed.
    input: Option<String>,
    quit: bool,
}

impl App {
    fn new() -> App {
        let items = ["Read the ratatui docs", "Add a feature", "Write a test"].map(|t| Item { text: t.into(), done: false }).into();
        App { items, list: ListState::default().with_selected(Some(0)), input: None, quit: false }
    }

    fn run(mut self, mut terminal: DefaultTerminal) -> std::io::Result<()> {
        while !self.quit {
            terminal.draw(|frame| self.draw(frame))?;
            if let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                self.key(key.code);
            }
        }
        Ok(())
    }

    fn key(&mut self, code: KeyCode) {
        if let Some(input) = &mut self.input {
            match code {
                KeyCode::Enter => {
                    let text = std::mem::take(input);
                    self.input = None;
                    if !text.trim().is_empty() {
                        self.items.push(Item { text, done: false });
                        self.list.select(Some(self.items.len() - 1));
                    }
                }
                KeyCode::Esc => self.input = None,
                KeyCode::Backspace => {
                    input.pop();
                }
                KeyCode::Char(c) => input.push(c),
                _ => {}
            }
            return;
        }
        match code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            KeyCode::Down | KeyCode::Char('j') => self.step(1),
            KeyCode::Up | KeyCode::Char('k') => self.step(-1),
            KeyCode::Char(' ') | KeyCode::Enter => {
                if let Some(i) = self.list.selected() {
                    self.items[i].done = !self.items[i].done;
                }
            }
            KeyCode::Char('a') => self.input = Some(String::new()),
            KeyCode::Char('d') | KeyCode::Delete => {
                if let Some(i) = self.list.selected() {
                    self.items.remove(i);
                    self.list.select(if self.items.is_empty() { None } else { Some(i.min(self.items.len() - 1)) });
                }
            }
            _ => {}
        }
    }

    /// Moves the selection `by` items, staying in the list.
    fn step(&mut self, by: isize) {
        if self.items.is_empty() {
            return;
        }
        let i = self.list.selected().unwrap_or(0) as isize + by;
        self.list.select(Some(i.clamp(0, self.items.len() as isize - 1) as usize));
    }

    fn draw(&mut self, frame: &mut Frame) {
        let [top, bottom] = Layout::vertical([Constraint::Min(3), Constraint::Length(3)]).areas(frame.area());
        let done = self.items.iter().filter(|i| i.done).count();
        let items: Vec<ListItem> = self
            .items
            .iter()
            .map(|i| if i.done { ListItem::new(Line::from(format!("[x] {}", i.text)).crossed_out().dark_gray()) } else { ListItem::new(format!("[ ] {}", i.text)) })
            .collect();
        let title = format!(" To do: {done} of {} done ", self.items.len());
        let list = List::new(items).block(Block::bordered().title(title)).highlight_style(Style::new().add_modifier(Modifier::REVERSED)).highlight_symbol("> ");
        frame.render_stateful_widget(list, top, &mut self.list);
        let help = match &self.input {
            Some(text) => format!("New item: {text}_   Enter adds, Esc cancels"),
            None => "Up/Down move   Space done   a add   d delete   q quit".into(),
        };
        frame.render_widget(Paragraph::new(help).block(Block::bordered()), bottom);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(app: &mut App, codes: &[KeyCode]) {
        for &c in codes {
            app.key(c);
        }
    }

    #[test]
    fn adds_an_item() {
        let mut app = App::new();
        keys(&mut app, &[KeyCode::Char('a'), KeyCode::Char('h'), KeyCode::Char('i'), KeyCode::Enter]);
        assert_eq!(app.items.last().unwrap().text, "hi");
        assert_eq!(app.list.selected(), Some(3));
    }

    #[test]
    fn marks_done_and_deletes() {
        let mut app = App::new();
        keys(&mut app, &[KeyCode::Down, KeyCode::Char(' ')]);
        assert!(app.items[1].done);
        keys(&mut app, &[KeyCode::Char('d')]);
        assert_eq!(app.items.len(), 2);
        assert!(app.items.iter().all(|i| !i.done));
    }

    #[test]
    fn the_selection_stays_in_the_list() {
        let mut app = App::new();
        keys(&mut app, &[KeyCode::Up, KeyCode::Up]);
        assert_eq!(app.list.selected(), Some(0));
        keys(&mut app, &[KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Down]);
        assert_eq!(app.list.selected(), Some(2));
    }
}
