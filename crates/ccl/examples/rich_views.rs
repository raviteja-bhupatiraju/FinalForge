//! `RichView` (RTF) beside `MarkdownView` (Markdown): read-only documents with
//! links, selection and copy.
//!
//!   cargo run --example rich_views --features richtext,code-editor-core -- [light|dark] [rtf FILE] [md FILE]

use ccl::extra::{MarkdownView, RichView};
use ccl::prelude::*;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/");
    let rtf = value("rtf").unwrap_or_else(|| format!("{dir}rich_views.rtf"));
    let md = value("md").unwrap_or_else(|| format!("{dir}rich_views.md"));
    let mut app = App::new(ccl::widgetsets::default_widgetset(Vec::new()));
    if args.iter().any(|a| a == "dark") {
        app.register_style(ccl::styles::builtin_dark());
        app.set_style("System Dark");
    }
    let form = app.create_form::<Form>();
    let f = form.id();
    app[form].set_caption("RichView and MarkdownView");
    app[form].set_bounds(60, 60, 1100, 760);
    let rich = app.create_control::<RichView>(Some(f), f);
    app[rich].ctl_mut().set_bounds(8, 8, 600, 700);
    app[rich]
        .load_from_file(std::path::Path::new(&rtf))
        .expect("the RTF file");
    app[rich].on_link_click.set(|app, _, a| {
        let form = app.main_form().unwrap();
        app.get_mut::<Form>(form)
            .unwrap()
            .set_caption(format!("RichView link: {}", a.url));
    });
    let view = app.create_control::<MarkdownView>(Some(f), f);
    app[view].ctl_mut().set_bounds(620, 8, 470, 700);
    app.with_taken_as::<MarkdownView, _>(view.id(), |app, v| {
        v.load_from_file(app, std::path::Path::new(&md))
            .expect("the Markdown file")
    });
    app[view].on_link.set(|app, _, a| {
        let form = app.main_form().unwrap();
        app.get_mut::<Form>(form).unwrap().set_caption(format!(
            "MarkdownView link: {} ({})",
            a.url,
            a.kind_name()
        ));
    });
    app.run();
}
