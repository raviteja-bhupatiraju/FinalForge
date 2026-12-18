//! Boot time through `final_forge::open_ide` on the text widgetset, one measurement per process
//! (language registration happens once per process, so each run includes it, as an IDE start does).
//! Build with `--profile fastrel`; run it five times for a baseline.

use std::time::Instant;

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let t = Instant::now();
    final_forge::register_languages();
    println!("register_languages {:.2} ms", ms(t));
    let t = Instant::now();
    let ide = final_forge::open_ide(&mut app, None);
    println!("open_ide (languages already registered) {:.2} ms", ms(t));
    let t = Instant::now();
    app.show_form(ide);
    app.sync();
    println!("show_form + first sync {:.2} ms", ms(t));
}
