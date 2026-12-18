//! Layout, selection, copy, streaming and painting of the markdown view.

use std::cell::RefCell;
use std::rc::Rc;

use super::layout::*;
use super::model::*;
use super::paint::Pal;
use super::*;
use crate::app::App;
use crate::bitmap::BitmapCanvas;
use crate::graphics::{Image, TextMetrics};
use crate::styles::design::contrast_ratio;
use crate::types::*;

struct Px;

impl TextMetrics for Px {
    fn text_extent(&self, text: &str, _f: &Font) -> Size {
        Size::new(text.chars().count() as i32 * 7, 14)
    }
}

fn key(width: i32) -> LayoutKey {
    LayoutKey {
        width,
        font: "default".into(),
        ui_pt: 9,
        mono_pt: 9,
        compact: true,
        wrap_code: true,
        actions: 3,
        radius: 6,
    }
}

fn env(width: i32) -> Env {
    Env::new(&Px, key(width), 1)
}

fn lay(md: &str, width: i32) -> Vec<Laid> {
    let e = env(width);
    parse(md)
        .iter()
        .map(|(b, _)| layout_block(&Px, &e, b, 0))
        .collect()
}

fn leaf_text(l: &Laid, i: usize) -> String {
    let leaf = &l.leaves[i];
    char_slice(&l.plain, leaf.start, leaf.end).to_string()
}

fn texts(l: &Laid) -> Vec<String> {
    (0..l.leaves.len()).map(|i| leaf_text(l, i)).collect()
}

#[test]
fn paragraphs_wrap_and_their_leaves_index_the_plain_text() {
    let l = &lay("aaa bbb ccc ddd eee fff ggg hhh iii", 140)[0];
    let t = texts(l);
    assert!(t.len() >= 2, "{t:?}");
    for (i, leaf) in l.leaves.iter().enumerate() {
        assert!(leaf.w <= 140, "line {i} is {} wide", leaf.w);
        assert_eq!(
            leaf.runs
                .iter()
                .map(|r| r.text.as_str())
                .collect::<String>(),
            t[i]
        );
    }
    assert_eq!(t.join(" "), "aaa bbb ccc ddd eee fff ggg hhh iii");
    assert_eq!(l.plain, "aaa bbb ccc ddd eee fff ggg hhh iii");
}

#[test]
fn a_word_wider_than_the_line_is_cut() {
    let l = &lay(&"x".repeat(100), 100)[0];
    assert!(l.leaves.len() >= 7);
    assert!(l.leaves.iter().all(|x| x.w <= 100));
    assert_eq!(texts(l).concat(), "x".repeat(100));
}

#[test]
fn emphasis_code_links_and_breaks() {
    let l = &lay("a **b** *c* ~~d~~ `e` [f](http://x)  \nnext", 600)[0];
    let runs: Vec<&Run> = l.leaves.iter().flat_map(|x| &x.runs).collect();
    assert!(
        runs.iter()
            .any(|r| r.text.contains('b') && r.style.face == Face::Bold)
    );
    assert!(
        runs.iter()
            .any(|r| r.text.contains('c') && r.style.face == Face::Italic)
    );
    assert!(runs.iter().any(|r| r.text.contains('d') && r.style.strike));
    assert!(
        runs.iter()
            .any(|r| r.text == "e" && r.style.face == Face::Mono && r.style.bg.is_some())
    );
    assert!(runs.iter().any(|r| r.text == "f"
        && r.style.underline
        && r.style.link.as_deref() == Some("http://x")
        && r.style.role == Role::Link));
    assert_eq!(l.leaves.len(), 2, "a hard break starts a line");
}

#[test]
fn headings_have_levels() {
    let l = lay("# One\n\n###### Six", 300);
    assert_eq!(l[0].leaves[0].heading, 1);
    assert_eq!(l[0].leaves[0].base_face, Face::Head(1));
    assert_eq!(l[0].semantic, Semantic::Heading(1));
    assert_eq!(l[1].leaves[0].heading, 6);
    assert_eq!(l[1].leaves[0].runs[0].style.role, Role::Muted);
}

#[test]
fn code_blocks_have_a_header_buttons_and_wrapped_lines() {
    let md = format!(
        "```rust src/main.rs\nfn main() {{ {} }}\n```",
        "x".repeat(60)
    );
    let l = &lay(&md, 260)[0];
    let labels: Vec<&str> = l.buttons.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(labels.len(), 3, "{labels:?}");
    for want in ["Copy", "Insert", "Apply"] {
        assert!(labels.contains(&want), "{labels:?}");
    }
    assert!(l.buttons.iter().any(|b| b.tip == "Apply to src/main.rs"));
    assert!(l.code.as_deref().unwrap().starts_with("fn main()"));
    assert_eq!(l.semantic, Semantic::Code("rust".into()));
    assert!(l.leaves.len() >= 2, "a long line wraps");
    assert_eq!(
        texts(l).concat(),
        format!("fn main() {{ {} }}", "x".repeat(60))
    );
    // The buttons sit in the header strip, inside the box.
    for b in &l.buttons {
        assert!(b.r.left >= 0 && b.r.right <= 260 && b.r.top >= 0 && b.r.bottom <= l.leaves[0].y);
    }
    assert!(
        l.ops
            .iter()
            .any(|o| matches!(o, Op::Text { text, .. } if text.contains("rust")))
    );
    let plain_only = {
        let e = Env::new(
            &Px,
            LayoutKey {
                actions: 0,
                ..key(260)
            },
            2,
        );
        layout_block(&Px, &e, &parse(&md)[0].0, 0)
    };
    assert_eq!(plain_only.buttons.len(), 1);
}

#[cfg(feature = "code-editor-rust")]
#[test]
fn code_is_highlighted_in_its_language() {
    use crate::extra::codeedit::TokenKind;
    let l = &lay("```rust\nfn main() {}\n```", 400)[0];
    let kw = l.leaves[0]
        .runs
        .iter()
        .find(|r| r.text.starts_with("fn"))
        .unwrap();
    assert_eq!(kw.style.role, Role::Token(TokenKind::Keyword));
}

#[test]
fn huge_code_blocks_are_capped_with_show_more() {
    let big = "let a_long_line = 1;\n".repeat(50_000);
    let md = format!("```rust\n{big}```");
    let t = std::time::Instant::now();
    let l = &lay(&md, 400)[0];
    assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
    assert_eq!(l.leaves.len(), CODE_CAP);
    assert!(
        l.buttons
            .iter()
            .any(|b| b.action == Action::ShowMore && b.label.contains("more lines"))
    );
    // One enormous line does not freeze either.
    let one = format!("```\n{}\n```", "y".repeat(1_000_000));
    let t = std::time::Instant::now();
    let l = &lay(&one, 400)[0];
    assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
    assert!(l.leaves.len() > 100);
}

#[test]
fn lists_markers_nesting_and_task_boxes() {
    let l = &lay(
        "- a\n- b\n  - nested\n\n3. x\n4. y\n\n- [x] done\n- [ ] todo",
        400,
    );
    let first = &l[0];
    let t = texts(first);
    assert!(t.contains(&"\u{2022}".to_string()), "{t:?}");
    let a = first
        .leaves
        .iter()
        .find(|x| char_slice(&first.plain, x.start, x.end) == "a")
        .unwrap();
    let nested = first
        .leaves
        .iter()
        .find(|x| char_slice(&first.plain, x.start, x.end) == "nested")
        .unwrap();
    assert!(nested.x > a.x, "nested items are indented");
    assert_eq!(first.semantic, Semantic::List);
    assert_eq!(first.cells.len(), 2, "two items");
    let ordered = &l[1];
    let ot = texts(ordered);
    assert!(
        ot.contains(&"3.".to_string()) && ot.contains(&"4.".to_string()),
        "{ot:?}"
    );
    let tasks = &l[2];
    let checks: Vec<bool> = tasks
        .ops
        .iter()
        .filter_map(|o| {
            if let Op::Check { checked, .. } = o {
                Some(*checked)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(checks, vec![true, false]);
    assert!(tasks.plain.contains("[x] done") && tasks.plain.contains("[ ] todo"));
}

#[test]
fn quotes_and_alerts() {
    let q = &lay("> plain\n> quote", 300)[0];
    assert!(
        q.ops.iter().any(|o| matches!(
            o,
            Op::Fill {
                role: Role::Accent,
                ..
            }
        )),
        "an accent bar"
    );
    let n = &lay("> [!WARNING]\n> careful now", 300)[0];
    assert!(n.ops.iter().any(|o| matches!(
        o,
        Op::Fill {
            role: Role::Tone(Sev::Warning, ToneRole::Bg),
            ..
        }
    )));
    assert!(n.ops.iter().any(|o| matches!(
        o,
        Op::Icon {
            name: "triangle-alert",
            ..
        }
    )));
    assert_eq!(leaf_text(n, 0), "Warning");
    let p = &lay("> Note: with a prefix", 300)[0];
    assert!(p.ops.iter().any(|o| matches!(
        o,
        Op::Fill {
            role: Role::Tone(Sev::Info, ToneRole::Bg),
            ..
        }
    )));
    assert_eq!(
        p.leaves.len(),
        1,
        "no second title when the text says Note: itself"
    );
}

#[test]
fn tables_align_wrap_scroll_and_cap() {
    let md = "| Name | Qty | Note |\n|:-----|----:|:----:|\n| apple | 3 | a fairly long note that wraps in a narrow cell |\n| fig | 12 | ok |\n";
    let l = &lay(md, 420)[0];
    assert_eq!(l.semantic, Semantic::Table { cols: 3 });
    assert_eq!(l.headers, vec!["Name", "Qty", "Note"]);
    assert_eq!(l.cells.len(), 9);
    // Right-aligned numbers end at the same x.
    let ends: Vec<i32> = l
        .cells
        .iter()
        .filter(|c| c.2 == 1)
        .filter_map(|c| l.leaves.get(c.0))
        .map(|x| x.x + x.w)
        .collect();
    assert_eq!(ends.len(), 3);
    assert!(ends.windows(2).all(|w| w[0] == w[1]), "{ends:?}");
    assert!(l.ops.iter().any(|o| matches!(
        o,
        Op::Fill {
            role: Role::TableHead,
            ..
        }
    )));
    assert!(l.ops.iter().any(|o| matches!(
        o,
        Op::Fill {
            role: Role::Zebra,
            ..
        }
    )));
    assert!(
        l.plain.contains("Name\tQty\tNote\napple\t3\t"),
        "{:?}",
        l.plain
    );
    // Narrow: it scrolls sideways.
    let narrow = &lay(md, 120)[0];
    assert!(narrow.scrolls(), "{} vs {}", narrow.content_w, narrow.width);
    // 10k rows: only the first rows are laid out.
    let mut big = String::from("| a | b |\n|--|--|\n");
    for i in 0..10_000 {
        big.push_str(&format!("| r{i} | v |\n"));
    }
    let b = &lay(&big, 400)[0];
    assert_eq!(b.cells.len(), (TABLE_CAP + 1) * 2);
    assert!(
        b.buttons
            .iter()
            .any(|x| x.action == Action::ShowMore && x.label.contains("more rows"))
    );
}

#[test]
fn every_prefix_of_a_rich_reply_lays_out_validly() {
    let rich = "# Title\n\nSome **bold** text with `code` and a [link](src/a.rs:12).\n\n> [!NOTE]\n> a note\n\n- one\n- [x] two\n  1. nested\n\n```rust src/a.rs\nfn a() { 1 }\n```\n\n| a | b |\n|:-|-:|\n| 1 | 2 |\n\n---\n\n![alt](http://i) $x^2$ <b>h</b>[^1]\n\n[^1]: note\n";
    let e = env(220);
    for i in 0..=rich.len() {
        if !rich.is_char_boundary(i) {
            continue;
        }
        for (b, _) in parse(&rich[..i]) {
            let l = layout_block(&Px, &e, &b, 0);
            assert!(l.height >= 0);
            assert_eq!(l.plain.chars().count(), l.nchars);
            for leaf in &l.leaves {
                assert!(
                    leaf.start <= leaf.end && leaf.end <= l.nchars,
                    "prefix {i}: {leaf:?} of {}",
                    l.nchars
                );
                for r in &leaf.runs {
                    assert!(r.c0 <= r.c1 && r.c1 <= leaf.end - leaf.start, "prefix {i}");
                }
            }
        }
    }
}

#[test]
fn garbage_input_lays_out_without_panics() {
    let alphabet: Vec<char> = "#*_`[]()>|-+~!$<>\\\n \t0a1.:x^\u{4e2d}\u{1F600}"
        .chars()
        .collect();
    let mut seed = 99u64;
    let e = env(180);
    for _ in 0..200 {
        let mut s = String::new();
        for _ in 0..300 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            s.push(alphabet[(seed >> 33) as usize % alphabet.len()]);
        }
        for (b, _) in parse(&s) {
            let l = layout_block(&Px, &e, &b, 0);
            assert!(l.height >= 0);
        }
    }
}

// ---- the view ---------------------------------------------------------------------------

fn view_with(app: &mut App, docs: &[&str]) -> MarkdownView {
    let mut v = MarkdownView::default();
    v.ctl.set_width(420);
    v.ctl.set_height(300);
    v.set_items(app, docs.iter().map(|d| MdDoc::new(d)).collect());
    v
}

#[test]
fn selecting_everything_copies_plain_text_or_the_markdown_source() {
    let mut app = App::headless();
    let a = "# Title\n\nA paragraph with **bold**.\n\n- one\n- two";
    let b = "```rust\nlet x = 1;\n```";
    let mut v = view_with(&mut app, &[a, b]);
    v.select_all(&app);
    let plain = v.selected_text(&app);
    assert!(
        plain.starts_with("Title\n\nA paragraph with bold.\n\n\u{2022} one\n\u{2022} two"),
        "{plain:?}"
    );
    assert!(plain.contains("let x = 1;"), "{plain:?}");
    assert!(!plain.contains("**") && !plain.contains("```"));
    let md = v.selected_markdown();
    assert_eq!(
        md,
        "# Title\n\nA paragraph with **bold**.\n\n- one\n- two\n\n```rust\nlet x = 1;\n```"
    );
    assert_eq!(v.item_markdown(0), a);
    assert_eq!(v.markdown_source(), format!("{a}\n{b}"));
    assert_eq!(v.item_plain(&app, 1), "let x = 1;");
    assert!(v.copy(&mut app, true));
    assert_eq!(app.clipboard_text(), md);
    assert!(v.copy(&mut app, false));
    assert_eq!(app.clipboard_text(), plain);
}

#[test]
fn partial_selection_math() {
    let mut app = App::headless();
    let mut v = view_with(&mut app, &["Hello brave new world\n\nSecond paragraph"]);
    v.set_selection(
        Pos {
            item: 0,
            block: 0,
            ch: 6,
        },
        Pos {
            item: 0,
            block: 0,
            ch: 11,
        },
    );
    assert_eq!(v.selected_text(&app), "brave");
    // Backwards works the same.
    v.set_selection(
        Pos {
            item: 0,
            block: 0,
            ch: 11,
        },
        Pos {
            item: 0,
            block: 0,
            ch: 6,
        },
    );
    assert_eq!(v.selected_text(&app), "brave");
    // Across blocks: the rest of the first and the start of the second.
    v.set_selection(
        Pos {
            item: 0,
            block: 0,
            ch: 12,
        },
        Pos {
            item: 0,
            block: 1,
            ch: 6,
        },
    );
    assert_eq!(v.selected_text(&app), "new world\n\nSecond");
    assert_eq!(
        v.selected_markdown(),
        "Hello brave new world\n\nSecond paragraph"
    );
    v.select_unit(
        &app,
        Pos {
            item: 0,
            block: 0,
            ch: 8,
        },
        2,
    );
    assert_eq!(v.selected_text(&app), "brave");
    v.select_unit(
        &app,
        Pos {
            item: 0,
            block: 1,
            ch: 3,
        },
        3,
    );
    assert_eq!(v.selected_text(&app), "Second paragraph");
    assert!(
        Pos {
            item: 0,
            block: 1,
            ch: 0
        } > Pos {
            item: 0,
            block: 0,
            ch: 99
        }
    );
    assert_eq!(char_slice("h\u{e9}llo w\u{f6}rld", 1, 5), "\u{e9}llo");
    assert_eq!(char_slice("abc", 2, usize::MAX), "c");
    assert_eq!(char_slice("abc", 5, 9), "");
}

#[test]
fn hit_testing_finds_text_links_and_buttons() {
    let mut app = App::headless();
    let v = view_with(
        &mut app,
        &["Go to [the docs](https://example.com) now.\n\n```rust\nfn a() {}\n```"],
    );
    let m = app.metrics();
    let mut found_link = false;
    let mut found_button = false;
    for y in 0..200 {
        for x in (0..420).step_by(3) {
            match v.hit(m, x, y, false) {
                super::view::Hit::Text {
                    link: Some((u, ..)),
                    ..
                } => {
                    assert_eq!(&*u, "https://example.com");
                    found_link = true;
                }
                super::view::Hit::Button { idx, .. } => {
                    let _ = idx;
                    found_button = true;
                }
                _ => {}
            }
        }
    }
    assert!(found_link && found_button);
    let info = v.hit_info(&app, 12, 6).expect("text at the top left");
    assert_eq!((info.item, info.block), (0, 0));
    assert!(!info.is_row, "a markdown block is not a row");
    // To the right of the text of a line is still that line's block.
    let far = v.hit_info(&app, 380, 6).expect("the line's block");
    assert!(!far.is_row);
}

#[test]
fn only_what_is_in_view_is_laid_out() {
    let mut app = App::headless();
    let para = (0..40)
        .map(|i| format!("Paragraph {i} with enough words in it to take a line or two on screen."))
        .collect::<Vec<_>>()
        .join("\n\n");
    let docs: Vec<String> = (0..50).map(|_| para.clone()).collect();
    let refs: Vec<&str> = docs.iter().map(String::as_str).collect();
    let mut v = view_with(&mut app, &refs);
    v.scroll_to_top();
    let env = v.env_for(app.metrics());
    let vis = v.layout_view(app.metrics(), &env, 300);
    assert!(!vis.is_empty() && vis.len() < 30, "{}", vis.len());
    let laid: usize = v
        .items
        .iter()
        .map(|d| {
            d.0.borrow()
                .blocks
                .iter()
                .filter(|b| b.laid.is_some())
                .count()
        })
        .sum();
    assert!(laid < 40, "{laid} blocks laid out of {}", 50 * 40);
}

#[test]
fn the_view_follows_the_end_only_while_at_the_end() {
    let mut app = App::headless();
    let many: Vec<String> = (0..60).map(|i| format!("Line {i}")).collect();
    let mut v = view_with(&mut app, &[&many.join("\n\n")]);
    assert!(v.following() && v.at_bottom());
    let t0 = v.total_height_px();
    let mut more = many.clone();
    more.push("Another".into());
    v.set_items(&mut app, vec![MdDoc::new(&more.join("\n\n"))]);
    assert!(v.total_height_px() > t0);
    assert!(v.at_bottom(), "stays at the end when it was there");
    v.scroll_by(-200);
    assert!(!v.following());
    let top = v.top_offset();
    more.push("Yet another".into());
    v.set_items(&mut app, vec![MdDoc::new(&more.join("\n\n"))]);
    assert_eq!(v.top_offset(), top, "the user reads on");
}

// ---- looks ------------------------------------------------------------------------------

#[test]
fn text_and_tints_are_readable_in_every_look() {
    use crate::extra::EditorTheme;
    let mut hc_light = EditorTheme::light();
    hc_light.background = Color::Rgb(255, 255, 255);
    hc_light.foreground = Color::Rgb(0, 0, 0);
    let mut hc_dark = EditorTheme::dark();
    hc_dark.background = Color::Rgb(0, 0, 0);
    hc_dark.foreground = Color::Rgb(255, 255, 255);
    for (name, th, min) in [
        ("light", EditorTheme::light(), 7.0),
        ("dark", EditorTheme::dark(), 7.0),
        ("hc light", hc_light, 15.0),
        ("hc dark", hc_dark, 15.0),
    ] {
        let p = Pal::new(th);
        assert!(
            contrast_ratio(p.fg, p.bg) >= min,
            "{name} text {}",
            contrast_ratio(p.fg, p.bg)
        );
        assert!(
            contrast_ratio(p.muted, p.bg) >= 4.5,
            "{name} muted {}",
            contrast_ratio(p.muted, p.bg)
        );
        assert!(
            contrast_ratio(p.link, p.bg) >= 4.5,
            "{name} link {}",
            contrast_ratio(p.link, p.bg)
        );
        assert!(contrast_ratio(p.fg, p.code_bg) >= 4.5, "{name} code");
        assert!(
            contrast_ratio(p.muted, p.code_head) >= 3.0,
            "{name} header label {}",
            contrast_ratio(p.muted, p.code_head)
        );
        for s in [Sev::Info, Sev::Success, Sev::Warning, Sev::Error, Sev::Hint] {
            let tone = p.tone(s);
            assert!(
                contrast_ratio(tone.text, tone.background) >= 4.5,
                "{name} {s:?} alert text"
            );
        }
    }
}

fn pixel(img: &Image, x: i32, y: i32) -> Color {
    let v = img.pixels[(y * img.width + x) as usize];
    Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[test]
fn a_code_block_header_and_a_table_paint_their_bands() {
    let mut app = App::headless();
    let md = "```rust\nfn a() {}\n```\n\n| a | b |\n|--|--|\n| 1 | 2 |\n| 3 | 4 |\n";
    let mut v = view_with(&mut app, &[md]);
    v.ctl.set_width(300);
    v.ctl.set_height(260);
    v.sync(&app);
    v.scroll_to_top();
    let mut img = Image::filled(300, 260, 0xFF010203);
    {
        let mut c = BitmapCanvas::new(&mut img);
        v.paint_all(&mut c);
    }
    let pal = Pal::new(v.theme());
    // The page.
    assert_eq!(pixel(&img, 290, 250), pal.bg);
    // The header strip of the code block, then its body below.
    let head = pixel(&img, 140, 6);
    assert_eq!(
        head, pal.code_head,
        "header band at the top of the code block"
    );
    // (On a grid of cells, as in this headless widgetset, a line is a row: the body is the row under the header.)
    let body = pixel(&img, 140, 24);
    assert_eq!(body, pal.code_bg);
    // Further down: the table's header band and a zebra row.
    let mut bands = Vec::new();
    for y in 0..260 {
        let c = pixel(&img, 4, y);
        if c == pal.table_head || c == pal.zebra {
            bands.push(c);
        }
    }
    assert!(
        bands.contains(&pal.table_head),
        "the table header is shaded"
    );
}

#[test]
fn the_view_exposes_its_structure_to_assistive_technology() {
    let mut app = App::headless();
    let v = view_with(
        &mut app,
        &[
            "# Title\n\nText with a [link](http://x).\n\n```py\nprint(1)\n```\n\n| h1 | h2 |\n|--|--|\n| a | b |\n",
        ],
    );
    let mut out = Vec::new();
    super::control::access_items_for_test(&v, &app, &mut out);
    let names: Vec<String> = out.iter().map(|i| i.name.clone()).collect();
    assert!(
        names.iter().any(|n| n == "Heading level 1: Title"),
        "{names:?}"
    );
    assert!(names.iter().any(|n| n == "Code block, py"), "{names:?}");
    assert!(
        names.iter().any(|n| n.starts_with("Table, 2 columns")),
        "{names:?}"
    );
    let all: Vec<&crate::access::tree::AccessibleItem> = out
        .iter()
        .flat_map(|i| std::iter::once(i).chain(i.children.iter()))
        .collect();
    assert!(
        all.iter()
            .any(|i| i.role == crate::access::AccessibleRole::Link
                && i.name == "link"
                && i.value.as_deref() == Some("http://x"))
    );
    assert!(
        all.iter()
            .any(|i| i.role == crate::access::AccessibleRole::PushButton && i.name == "Copy code")
    );
    assert!(
        all.iter()
            .any(|i| i.role == crate::access::AccessibleRole::ColumnHeader && i.name == "h1")
    );
    assert!(
        all.iter()
            .any(|i| i.role == crate::access::AccessibleRole::Cell && i.description.contains("h2"))
    );
}

#[test]
#[ignore = "timing: cargo test -p ccl --lib --features ... -- --ignored --nocapture markdownview::tests::perf"]
fn perf_a_long_conversation_scrolls_and_streams() {
    let mut app = App::headless();
    let para = "A paragraph of prose with **bold**, `code` and a [link](http://x) in it, long enough to wrap onto several lines.\n\n";
    let code = "```rust\nfn example(a: u32) -> u32 {\n    a + 1\n}\n```\n\n- item one\n- item two\n\n| a | b |\n|--|--|\n| 1 | 2 |\n\n";
    let mut text = String::new();
    while text.len() < 50_000 {
        text.push_str(para);
        text.push_str(code);
    }
    let mut v = MarkdownView::default();
    v.ctl.set_width(500);
    v.ctl.set_height(700);
    let t = std::time::Instant::now();
    let docs: Vec<MdDoc> = (0..200)
        .map(|i| MdDoc::new(&format!("{text}\n\nmessage {i}")))
        .collect();
    println!("parse 200 x {} KB: {:?}", text.len() / 1000, t.elapsed());
    let t = std::time::Instant::now();
    v.set_items(&mut app, docs.clone());
    println!("set_items + first layout (at the end): {:?}", t.elapsed());
    let env = v.env_for(app.metrics());
    let t = std::time::Instant::now();
    let mut frames = 0;
    for step in 0..200 {
        v.scroll_by(-(step % 7 + 1) * 90);
        let _ = v.layout_view(app.metrics(), &env, 700);
        frames += 1;
    }
    println!(
        "{frames} scroll frames (layout of what comes into view): {:?} ({:?} per frame)",
        t.elapsed(),
        t.elapsed() / frames
    );
    // Streaming: tokens of ~6 chars appended to the last message.
    let last = docs[199].clone();
    v.scroll_to_end();
    let base = last.text();
    let extra = text.clone();
    let t = std::time::Instant::now();
    let mut n = 0;
    let mut worst = std::time::Duration::ZERO;
    let mut pos = 0;
    let (mut t_set, mut t_sync, mut t_lay) = (
        std::time::Duration::ZERO,
        std::time::Duration::ZERO,
        std::time::Duration::ZERO,
    );
    while pos + 6 < extra.len() && n < 3000 {
        let f = std::time::Instant::now();
        while !extra.is_char_boundary(pos + 6) {
            pos += 1;
        }
        pos += 6;
        let a = std::time::Instant::now();
        last.set_text(&format!("{base}\n\n{}", &extra[..pos]));
        t_set += a.elapsed();
        let a = std::time::Instant::now();
        v.sync(&app);
        t_sync += a.elapsed();
        let a = std::time::Instant::now();
        let _ = v.layout_view(app.metrics(), &env, 700);
        t_lay += a.elapsed();
        worst = worst.max(f.elapsed());
        n += 1;
    }
    println!(
        "per token: parse {:?}, sync {:?}, layout {:?}",
        t_set / n,
        t_sync / n,
        t_lay / n
    );
    println!(
        "{n} streamed tokens into the last message: {:?} total, {:?} per token, worst {:?}",
        t.elapsed(),
        t.elapsed() / n,
        worst
    );
}

#[test]
fn keyboard_and_mouse_reach_links_and_buttons() {
    use crate::controls::Control;
    use crate::messages::{KeyArgs, MouseArgs};
    let mut app = App::headless();
    let mut v = view_with(
        &mut app,
        &["See [docs](http://x) now.\n\n```rust\nlet a = 1;\n```"],
    );
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let l = log.clone();
    v.on_link
        .set(move |_, _, a| l.borrow_mut().push(format!("link {}", a.url)));
    let l = log.clone();
    v.on_button
        .set(move |_, _, a| l.borrow_mut().push(format!("button {:?}", a.action)));
    v.scroll_to_top();
    // Tab: the link, then the Copy button, then nothing more.
    assert!(v.focus_step(&app, true));
    let mut enter = KeyArgs {
        key: Some(VirtualKey::RETURN),
        shift: ShiftState::default(),
    };
    v.key_down(&mut app, &mut enter);
    assert!(v.focus_step(&app, true));
    let mut space = KeyArgs {
        key: Some(VirtualKey::SPACE),
        shift: ShiftState::default(),
    };
    v.key_down(&mut app, &mut space);
    assert!(!v.focus_step(&app, true), "no third stop");
    assert_eq!(
        *log.borrow(),
        vec!["link http://x".to_string(), "button Copy".to_string()]
    );
    assert_eq!(app.clipboard_text(), "let a = 1;");
    // Shift+Tab goes back.
    assert!(v.focus_step(&app, false));
    // The mouse: a click on the link opens it, a drag over it does not.
    log.borrow_mut().clear();
    let m = app.metrics();
    let mut at = None;
    for x in 0..200 {
        if let super::view::Hit::Text { link: Some(_), .. } = v.hit(m, x, 6, false) {
            at = Some(x);
            break;
        }
    }
    let x = at.expect("the link is on the first line");
    let mut down = MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::default(),
        x,
        y: 6,
    };
    v.mouse_down(&mut app, &mut down);
    let mut up = down.clone();
    v.mouse_up(&mut app, &mut up);
    assert_eq!(*log.borrow(), vec!["link http://x".to_string()]);
}
