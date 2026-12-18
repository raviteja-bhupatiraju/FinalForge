//! A form built in code, rendered by the text widgetset.
//!
//! Interactive:   cargo run --example hello
//! Scripted:      cargo run --example hello -- "type Ada" "click Greet" quit
//!
//! This shows the composition pattern that replaces `TForm1 = class(Form)`:
//! a struct embedding a [`FormBase`], creating its controls in
//! `after_construction` and keeping typed handles to them.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

#[derive(Default)]
struct HelloForm {
    form: FormBase,
    name: Option<Handle<Edit>>,
    greeting: Option<Handle<Label>>,
    counter: u32,
}

impl_component!(HelloForm, class = "HelloForm", form = form);
published! { impl HelloForm { @base form; } }
impl Control for HelloForm {}
impl FormControl for HelloForm {}

impl Component for HelloForm {
    fn after_construction(&mut self, app: &mut App) {
        let me = self.id();
        self.set_caption("Hello from CCL");
        self.set_size(48 * 8, 10 * 16);

        let label = app.create_named::<Label>(Some(me), "Prompt");
        app.set_parent(label.id(), Some(me));
        app[label].set_caption("Name:");
        app[label].set_position(16, 32);

        let edit = app.create_named::<Edit>(Some(me), "Name");
        app.set_parent(edit.id(), Some(me));
        app[edit].set_bounds(72, 32, 200, 16);

        let button = app.create_named::<Button>(Some(me), "Greet");
        app.set_parent(button.id(), Some(me));
        let b = &mut app[button];
        b.set_caption("Greet");
        b.set_default(true);
        b.set_bounds(288, 16, 80, 48);
        // The handler reaches the form by id and downcasts it: the Rust
        // version of a method on TForm1.
        b.on_click.set(move |app, _sender, _| {
            let (name_h, label_h) = {
                let f = app.get::<HelloForm>(me).unwrap();
                (f.name.unwrap(), f.greeting.unwrap())
            };
            let name = app[name_h].text().to_string();
            let form = app.get_mut::<HelloForm>(me).unwrap();
            form.counter += 1;
            let n = form.counter;
            let text = if name.is_empty() {
                format!("Hello, stranger! (#{n})")
            } else {
                format!("Hello, {name}! (#{n})")
            };
            app[label_h].set_caption(text);
        });

        let greeting = app.create_named::<Label>(Some(me), "Greeting");
        app.set_parent(greeting.id(), Some(me));
        app[greeting].set_caption("(press Enter or click Greet)");
        app[greeting].set_position(16, 80);

        let quit = app.create_named::<Button>(Some(me), "Quit");
        app.set_parent(quit.id(), Some(me));
        let b = &mut app[quit];
        b.set_caption("Quit");
        b.set_cancel(true);
        b.set_bounds(288, 96, 80, 48);
        b.on_click.set(|app, _, _| app.terminate());

        self.name = Some(edit);
        self.greeting = Some(greeting);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ws = if args.is_empty() {
        TextWidgetset::new()
    } else {
        TextWidgetset::scripted(args)
    };
    let mut app = App::new(Box::new(ws));
    app.title = "hello".into();
    app.create_form::<HelloForm>();
    println!(
        "commands: type <text> | click <Name> | key Enter|Esc|Tab | at <col> <row> | show | quit"
    );
    app.run();
}
