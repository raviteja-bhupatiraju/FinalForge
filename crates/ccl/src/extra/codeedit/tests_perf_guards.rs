//! Guards against work done more than once in the code editor (visible-columns paint, doc pane layout, injection parses) and the frame-time bench.

use super::tests_support::*;
use super::*;

/// `cargo test -p ccl --lib -- --ignored --nocapture perf_100k`: a frame of a 100k line file.
#[test]
#[ignore = "bench"]
fn perf_100k_lines_frame_times() {
    let text: String = (0..100_000)
        .map(|i| {
            format!(
                "{}fn f{i}() {{ let x = ({i}, \"s\"); }}\n",
                "    ".repeat(i % 4)
            )
        })
        .collect();
    let (_app, mut e) = editor(CodeLanguage::Rust, &text, 1200, 800);
    e.set_show_minimap(true);
    e.set_show_indent_guides(true);
    let frame = |e: &CodeEdit| {
        let t = std::time::Instant::now();
        let _ = paint(e);
        t.elapsed().as_secs_f64() * 1000.0
    };
    for (label, lens, ws) in [
        ("default", false, false),
        ("error lens + whitespace", true, true),
    ] {
        e.set_error_lens(lens);
        e.set_show_whitespace(ws);
        let mut v: Vec<f64> = Vec::new();
        for k in 0..30 {
            e.scroll_to_line(50_000 + k * 7);
            e.set_caret(p(50_000 + k * 7 + 3, 6), false);
            v.push(frame(&e));
        }
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "PERF {label}: median {:.2} ms, worst {:.2} ms",
            v[15], v[29]
        );
    }
}

#[test]
fn a_long_line_draws_only_the_visible_columns() {
    for wrap in [false, true] {
        let (_, mut e) = editor(CodeLanguage::None, &"{\"k\":1},".repeat(130_000), 600, 200);
        e.set_word_wrap(wrap);
        let ops = paint(&e);
        let longest = ops
            .iter()
            .filter(|o| o.starts_with("text"))
            .map(|o| o.len())
            .max()
            .unwrap_or(0);
        assert!(longest < 1000, "wrap={wrap}: a text_out of {longest} bytes");
    }
}

#[test]
fn the_completion_doc_pane_is_laid_out_once() {
    let (_, mut e) = editor(CodeLanguage::Rust, "fn f() {}\n", 1400, 300);
    e.set_caret(p(0, 0), false);
    let mut item = CompletionEntry::new("println", CompletionEntryKind::Function);
    item.detail = Some("fn println(a: &str,\n b: i32) -> ()".into());
    item.documentation = Some("Prints.\n\n```rust\nlet x = 1;\n```".into());
    e.show_completions(p(0, 0), vec![item]);
    let first = e.completion_doc().map(|(_, l)| l).expect("a doc pane");
    assert!(first.len() > 1);
    // Stand in a one-line layout for the cached one: a pane that is laid out
    // again on every hit test would bring the real layout back.
    let cache = &e.completion.as_ref().unwrap().cache.doc;
    cache.borrow_mut().as_mut().unwrap().2 = vec![MdLine::default()];
    for i in 0..1000 {
        let _ = e.over_popup(Point::new(i % 300, 40));
    }
    assert_eq!(e.completion_doc().map(|(_, l)| l.len()), Some(1));
}

#[test]
fn an_edit_after_a_script_keeps_its_parse() {
    let script: String = (0..300).map(|i| format!("var v{i} = {i};\n")).collect();
    let text = format!("<p>a</p>\n<script>\n{script}</script>\n<p>b</p>\n");
    let (mut app, mut e) = editor(CodeLanguage::Html, &text, 600, 6000);
    let parses = || super::highlight::INJECTION_PARSES.with(|c| c.get());
    let _ = paint(&e);
    assert!(parses() > 0, "the script was parsed for painting");
    // Type after `</script>`.
    let last = e.line_count() - 2;
    e.set_caret(p(last, 4), false);
    e.type_char(&mut app, 'x');
    let before = parses();
    let _ = paint(&e);
    assert_eq!(parses(), before, "the script is not parsed again");
}
