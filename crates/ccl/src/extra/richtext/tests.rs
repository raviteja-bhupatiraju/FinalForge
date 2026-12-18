//! RTF reading and writing against hand-written documents in the shapes
//! WordPad and Word produce, layout on fixed metrics, and the view.

use std::cell::RefCell;
use std::rc::Rc;

use super::layout::*;
use super::model::*;
use super::rtf_read::{parse, parse_bytes};
use super::rtf_write::write;
use super::*;
use crate::app::App;
use crate::bitmap::BitmapCanvas;
use crate::controls::Control;
use crate::graphics::{Image, TextMetrics};
use crate::messages::{MouseArgs, MouseMoveArgs};
use crate::types::*;

const PNG1: &str = "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000d4944415478da636460f85f0f0002870180eb47ba920000000049454e44ae426082";

/// What WordPad (Windows 7/10) writes for a short document.
const WORDPAD: &str = "{\\rtf1\\ansi\\ansicpg1252\\deff0\\nouicompat\\deflang1033{\\fonttbl{\\f0\\fnil\\fcharset0 Calibri;}{\\f1\\fnil\\fcharset0 Courier New;}}\r\n\
{\\colortbl ;\\red255\\green0\\blue0;\\red0\\green0\\blue255;}\r\n\
{\\*\\generator Riched20 10.0.19041}\\viewkind4\\uc1 \r\n\
\\pard\\sa200\\sl276\\slmult1\\qc\\f0\\fs22\\lang9 Title \\b bold\\b0  and \\i italic\\i0\\par\r\n\
\\pard\\sa200\\sl276\\slmult1\\ql\\cf1 Red text with caf\\'e9 and \\ul underline\\ulnone\\cf0\\par\r\n\
\\pard\\li720\\fi-360\\tx720 {\\f1 code}\\tab tabbed\\fs28  big\\par\r\n}\r\n";

/// The shape of Word's output: a style sheet, an info group, a hyperlink
/// field, a bulleted and a numbered list with `\\listtext`, and a table.
const WORD: &str = "{\\rtf1\\adeflang1025\\ansi\\ansicpg1252\\uc1\\adeff0\\deff0\\stshfdbch0\\stshfloch0\\stshfhich0\\stshfbi0\\deflang1033\\deflangfe1033\\themelang1033\
{\\fonttbl{\\f0\\fbidi \\froman\\fcharset0\\fprq2{\\*\\panose 02020603050405020304}Times New Roman;}{\\f3\\fbidi \\froman\\fcharset2\\fprq2{\\*\\panose 05050102010706020507}Symbol;}{\\f34\\fbidi \\fswiss\\fcharset0\\fprq2{\\*\\panose 020f0502020204030204}Calibri;}}\r\n\
{\\colortbl;\\red0\\green0\\blue0;\\red0\\green0\\blue255;\\red0\\green255\\blue255;\\red5\\green99\\blue193;}\r\n\
{\\stylesheet{\\ql \\li0\\ri0\\sa160\\sl259\\slmult1\\widctlpar\\wrapdefault\\aspalpha\\aspnum\\faauto\\adjustright\\rin0\\lin0\\itap0 \\rtlch\\fcs1 \\af31507\\afs22\\alang1025 \\ltrch\\fcs0 \\f31506\\fs22\\lang1033\\langfe1033\\cgrid\\langnp1033\\langfenp1033 \\snext0 \\sqformat \\spriority0 Normal;}{\\*\\cs10 \\additive \\ssemihidden \\sunhideused \\spriority1 Default Paragraph Font;}}\r\n\
{\\*\\generator Microsoft Word 15.0;}{\\info{\\title Hidden Title}{\\author Someone}}\\paperw12240\\paperh15840\\margl1800\\margr1800\\margt1440\\margb1440\r\n\
\\sectd \\pard\\plain \\ltrch\\fcs0 \\s1\\ql \\li0\\ri0\\sb240\\sa0\\sl259\\slmult1\\keepn\\widctlpar\\faauto\\rin0\\lin0\\itap0 \\rtlch\\fcs1 \\af31503\\afs32 \\ltrch\\fcs0 \\b\\f34\\fs32\\cf4 Heading One\\par\r\n\
\\pard\\plain \\ql \\li0\\ri0\\sa160\\sl259\\slmult1\\widctlpar\\faauto\\rin0\\lin0\\itap0 \\f34\\fs22 Plain text with a {\\field{\\*\\fldinst {HYPERLINK \"http://example.com/a?b=1&c=2\"}}{\\fldrslt {\\cs15\\ul\\cf2 link text}}}\\f34\\fs22  and more.\\par\r\n\
\\pard\\plain \\ql \\li720\\ri0\\fi-360\\sa0\\sl259\\slmult1\\widctlpar\\jclisttab\\tx720\\faauto\\ls1\\ilvl0\\rin0\\lin720\\itap0 {\\listtext\\pard\\plain\\f3 \\'b7\\tab}\\f34\\fs22 Item one\\par\r\n\
\\pard\\plain \\ql \\li720\\ri0\\fi-360\\sa0\\sl259\\slmult1\\widctlpar\\jclisttab\\tx720\\faauto\\ls1\\ilvl0\\rin0\\lin720\\itap0 {\\listtext\\pard\\plain\\f3 \\'b7\\tab}\\f34\\fs22 Item two\\par\r\n\
\\pard\\plain \\ql \\li720\\ri0\\fi-360\\sa0\\sl259\\slmult1\\widctlpar\\jclisttab\\tx720\\faauto\\ls2\\ilvl0\\rin0\\lin720\\itap0 {\\listtext\\pard\\plain\\f34 1.\\tab}\\f34\\fs22 First\\par\r\n\
\\pard\\plain \\ql \\li720\\ri0\\fi-360\\sa0\\sl259\\slmult1\\widctlpar\\jclisttab\\tx720\\faauto\\ls2\\ilvl0\\rin0\\lin720\\itap0 {\\listtext\\pard\\plain\\f34 2.\\tab}\\f34\\fs22 Second\\par\r\n\
\\trowd \\irow0\\irowband0\\ts11\\trgaph108\\trleft-108\\trbrdrt\\brdrs\\brdrw10 \\trbrdrl\\brdrs\\brdrw10 \\clbrdrt\\brdrs\\brdrw10 \\clbrdrl\\brdrs\\brdrw10 \\clbrdrb\\brdrs\\brdrw10 \\clbrdrr\\brdrs\\brdrw10 \\cltxlrtb\\clftsWidth3\\clwWidth4680\\cellx4572\\clbrdrt\\brdrs\\brdrw10 \\clbrdrl\\brdrs\\brdrw10 \\clbrdrb\\brdrs\\brdrw10 \\clbrdrr\\brdrs\\brdrw10 \\cltxlrtb\\clftsWidth3\\clwWidth4680\\cellx9144\\pard\\plain \\intbl \\ql \\f34\\fs22 A1\\cell B1\\cell \\row\\trowd \\irow1\\irowband1\\lastrow \\trgaph108\\trleft-108\\clbrdrt\\brdrs\\brdrw10 \\clbrdrl\\brdrs\\brdrw10 \\clbrdrb\\brdrs\\brdrw10 \\clbrdrr\\brdrs\\brdrw10 \\cellx4572\\clbrdrt\\brdrs\\brdrw10 \\clbrdrl\\brdrs\\brdrw10 \\clbrdrb\\brdrs\\brdrw10 \\clbrdrr\\brdrs\\brdrw10 \\cellx9144\\pard\\plain \\intbl \\ql \\f34\\fs22 A2\\cell B2 line one\\par B2 line two\\cell \\lastrow\\row\r\n\
\\pard\\plain \\ql \\f34\\fs22 After the table.\\par\r\n}";

fn pic_rtf() -> String {
    format!(
        "{{\\rtf1\\ansi {{\\*\\shppict{{\\pict\\pngblip\\picw1\\pich1\\picwgoal600\\pichgoal300 {PNG1}}}}}{{\\nonshppict{{\\pict\\wmetafile8\\picw1\\pich1 0100090000036a}}}}\\par {{\\pict\\wmetafile8\\picwgoal100\\pichgoal100 010009000003}}\\par}}"
    )
}

struct Px;
impl TextMetrics for Px {
    fn text_extent(&self, text: &str, _f: &Font) -> Size {
        Size::new(text.chars().count() as i32 * 7, 14)
    }
}

fn key(width: i32) -> LayoutKey {
    LayoutKey {
        width,
        zoom: 100,
        font: "default".into(),
        pt: 9,
        wrap: true,
    }
}

fn lay(doc: &RtfDoc, width: i32) -> Laid {
    Layouter::new(&Px, key(width), &mut |_| None).run(doc)
}

fn paras(d: &RtfDoc) -> Vec<&Para> {
    d.blocks
        .iter()
        .filter_map(|b| {
            if let Block::Para(p) = b {
                Some(p)
            } else {
                None
            }
        })
        .collect()
}

fn run_of<'a>(p: &'a Para, text: &str) -> &'a Run {
    p.runs
        .iter()
        .find(|r| r.text.contains(text))
        .unwrap_or_else(|| panic!("no run with {text:?} in {:?}", p.runs))
}

#[test]
fn wordpad_document_reads_with_its_formats() {
    let d = parse(WORDPAD).unwrap();
    let p = paras(&d);
    assert_eq!(p.len(), 3);
    assert_eq!(p[0].text(), "Title bold and italic");
    assert_eq!(p[0].fmt.align, TextAlign::Center);
    assert_eq!(p[0].fmt.after, 200);
    assert!((p[0].fmt.line - 276.0 / 240.0).abs() < 0.001);
    assert!(run_of(p[0], "bold").style.bold && !run_of(p[0], "Title").style.bold);
    assert!(run_of(p[0], "italic").style.italic);
    assert_eq!(run_of(p[0], "Title").style.font.as_deref(), Some("Calibri"));
    assert_eq!(run_of(p[0], "Title").style.size, 11.0);
    // \'e9 is é in Windows-1252; colors come from the table; \ul .. \ulnone.
    assert_eq!(p[1].text(), "Red text with café and underline");
    assert_eq!(run_of(p[1], "Red").style.color, Some((255, 0, 0)));
    assert!(run_of(p[1], "underline").style.underline && !run_of(p[1], "Red").style.underline);
    assert_eq!(
        run_of(p[1], "underline").style.color,
        Some((255, 0, 0)),
        "\\cf0 comes after the text"
    );
    // Indents, a tab stop, a run in another font, a tab character.
    assert_eq!(
        (p[2].fmt.left, p[2].fmt.first, p[2].fmt.tabs.clone()),
        (720, -360, vec![720])
    );
    assert_eq!(
        run_of(p[2], "code").style.font.as_deref(),
        Some("Courier New")
    );
    assert_eq!(p[2].text(), "code\ttabbed big");
    assert_eq!(run_of(p[2], "big").style.size, 14.0);
}

#[test]
fn word_document_reads_lists_links_tables_and_skips_what_is_not_text() {
    let d = parse(WORD).unwrap();
    let plain = d.plain_text();
    assert!(
        !plain.contains("Hidden Title")
            && !plain.contains("Normal")
            && !plain.contains("Default Paragraph")
            && !plain.contains("panose"),
        "{plain:?}"
    );
    let p = paras(&d);
    // Heading: bold, Calibri, 16 pt, a color from the table.
    let h = run_of(p[0], "Heading");
    assert!(
        h.style.bold
            && h.style.size == 16.0
            && h.style.font.as_deref() == Some("Calibri")
            && h.style.color == Some((5, 99, 193))
    );
    assert_eq!(p[0].fmt.before, 240);
    // The hyperlink field: its result text carries the target.
    assert_eq!(
        d.links(),
        vec![(
            "link text".to_string(),
            "http://example.com/a?b=1&c=2".to_string()
        )]
    );
    assert_eq!(p[1].text(), "Plain text with a link text and more.");
    // Bullets (the Symbol `\'b7` becomes a bullet) and numbers keep their text.
    let list: Vec<(String, String)> = p
        .iter()
        .filter_map(|q| {
            q.fmt
                .list
                .as_ref()
                .map(|l| (l.marker.clone().unwrap_or_default(), q.text()))
        })
        .collect();
    assert_eq!(
        list,
        [
            ("\u{2022}", "Item one"),
            ("\u{2022}", "Item two"),
            ("1.", "First"),
            ("2.", "Second")
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
    );
    assert_eq!(p[2].fmt.list.as_ref().unwrap().kind, ListKind::Bullet);
    assert_eq!(p[4].fmt.list.as_ref().unwrap().kind, ListKind::Decimal);
    assert_eq!((p[2].fmt.left, p[2].fmt.first), (720, -360));
    // The table: 2 rows of 2 cells, borders, a two-paragraph cell.
    let t = d
        .blocks
        .iter()
        .find_map(|b| {
            if let Block::Table(t) = b {
                Some(t)
            } else {
                None
            }
        })
        .expect("a table");
    assert!(t.borders);
    assert_eq!(t.rows.len(), 2);
    assert_eq!(
        t.rows[0]
            .cells
            .iter()
            .map(|c| c.paras[0].text())
            .collect::<Vec<_>>(),
        ["A1", "B1"]
    );
    assert_eq!(
        t.rows[0].cells.iter().map(|c| c.right).collect::<Vec<_>>(),
        [4572, 9144]
    );
    assert_eq!(
        t.rows[1].cells[1]
            .paras
            .iter()
            .map(Para::text)
            .collect::<Vec<_>>(),
        ["B2 line one", "B2 line two"]
    );
    // And the text after it is a paragraph again.
    assert_eq!(p.last().unwrap().text(), "After the table.");
    assert!(matches!(d.blocks.last(), Some(Block::Para(_))));
}

#[test]
fn unicode_escapes_skip_their_fallbacks() {
    let t = |s: &str| {
        parse(&format!("{{\\rtf1\\ansi\\ansicpg1252\\uc1 {s}\\par}}"))
            .unwrap()
            .plain_text()
    };
    assert_eq!(t("\\u8364?uro"), "€uro");
    // A surrogate pair as two negative 16-bit numbers.
    assert_eq!(t("\\u-10179?\\u-8704?"), "😀");
    // \uc2: two fallback characters, which may be \'hh.
    assert_eq!(t("\\uc2\\u1055\\'3f\\'3fX"), "ПX");
    // \uc0: none; the space ends the control word.
    assert_eq!(t("\\uc0\\u960 ok"), "πok");
    // A group restores \uc.
    assert_eq!(t("{\\uc0\\u960 }\\u8364?!"), "π€!");
    assert_eq!(t("caf\\u233\\'e9 \\'93q\\'94 \\'80 \\'99"), "café “q” € ™");
    // UTF-8 documents: \'hh bytes in sequence.
    assert_eq!(
        parse("{\\rtf1\\ansi\\ansicpg65001 \\'c3\\'a9\\'e2\\'82\\'ac}")
            .unwrap()
            .plain_text(),
        "é€"
    );
    // Cyrillic code page letters.
    assert_eq!(
        parse("{\\rtf1\\ansi\\ansicpg1251 \\'cf\\'f0\\'e8}")
            .unwrap()
            .plain_text(),
        "При"
    );
    // Bytes that are not UTF-8: one character per byte.
    assert_eq!(
        parse_bytes(b"{\\rtf1 caf\xe9 \x93x\x94}")
            .unwrap()
            .plain_text(),
        "café “x”"
    );
}

#[test]
fn special_characters_and_escapes() {
    let s = "{\\rtf1 a\\emdash b\\endash c\\lquote d\\rquote \\ldblquote e\\rdblquote \\bullet \\~x\\-y\\_z \\\\ \\{ \\} \\line next\\tab tab\\enspace n\\emspace m}";
    let t = parse(s).unwrap().plain_text();
    assert_eq!(
        t,
        "a—b–c‘d’“e”•\u{a0}xy\u{2011}z \\ { } \nnext\ttab\u{2002}n\u{2003}m"
    );
}

#[test]
fn groups_scope_the_formatting_and_unknown_destinations_are_skipped() {
    let d = parse("{\\rtf1\\ansi plain {\\b bold {\\i both} bold} plain {\\*\\unknown hidden {\\b more}} shown {\\header in header}{\\footnote note}\\par}").unwrap();
    let p = paras(&d);
    assert_eq!(p[0].text(), "plain bold both bold plain  shown ");
    let r = |t: &str| &run_of(p[0], t).style;
    assert!(r("both").bold && r("both").italic);
    assert!(r("bold ").bold && !r("bold ").italic);
    assert!(!r("shown").bold);
    // Truncated file: groups left open still produce the text.
    assert_eq!(parse("{\\rtf1 {\\b open").unwrap().plain_text(), "open");
    assert!(parse("hello").is_err() && parse("").is_err());
}

#[test]
fn pictures_keep_png_and_replace_metafiles() {
    let d = parse(&pic_rtf()).unwrap();
    let pics: Vec<&Rc<Picture>> = d
        .paragraphs()
        .iter()
        .flat_map(|p| p.runs.iter())
        .filter_map(|r| r.picture.as_ref())
        .collect();
    // The \shppict PNG once (its \nonshppict twin is skipped), and the bare WMF.
    assert_eq!(pics.len(), 2);
    assert_eq!(pics[0].format, PicFormat::Png);
    assert_eq!((pics[0].width, pics[0].height), (600, 300));
    assert!(pics[0].data.starts_with(b"\x89PNG"));
    assert_eq!(pics[1].format, PicFormat::Metafile);
}

#[test]
fn old_style_numbering_reads_from_pn() {
    let d = parse("{\\rtf1 \\pard{\\pntext\\f0 1.\\tab}{\\*\\pn\\pnlvlbody\\pndec\\pnstart1}one\\par\\pard{\\pntext\\f0\\'b7\\tab}{\\*\\pn\\pnlvlblt}dot\\par\\pard plain\\par}").unwrap();
    let p = paras(&d);
    assert_eq!(
        p[0].fmt.list.as_ref().map(|l| (l.kind, l.marker.clone())),
        Some((ListKind::Decimal, Some("1.".into())))
    );
    assert_eq!(
        p[1].fmt.list.as_ref().map(|l| (l.kind, l.marker.clone())),
        Some((ListKind::Bullet, Some("\u{2022}".into())))
    );
    assert!(p[2].fmt.list.is_none());
}

#[test]
fn merged_cells_span_columns() {
    let d = parse("{\\rtf1 \\trowd\\clmgf\\cellx1000\\clmrg\\cellx2000\\cellx3000\\pard\\intbl wide\\cell\\cell last\\cell\\row\\pard after\\par}").unwrap();
    let Block::Table(t) = &d.blocks[0] else {
        panic!("{:?}", d.blocks)
    };
    assert_eq!(t.rows[0].cells.len(), 2);
    assert_eq!(
        (t.rows[0].cells[0].span, t.rows[0].cells[0].right),
        (2, 2000)
    );
    assert_eq!(t.rows[0].cells[0].paras[0].text(), "wide");
    assert_eq!(t.rows[0].cells[1].paras[0].text(), "last");
}

fn all_fixtures() -> Vec<(&'static str, String)> {
    vec![
        ("wordpad", WORDPAD.to_string()),
        ("word", WORD.to_string()),
        ("pictures", pic_rtf()),
        ("unicode", "{\\rtf1\\ansi\\uc1 caf\\'e9 \\u8364? \\u-10179?\\u-8704? {\\b\\i bold italic} \\\\ \\{ \\} {\\super up}{\\sub dn} {\\highlight2\\strike hl}\\par\\pard\\qr\\ri360\\li360 right\\par\\pard\\qj justified\\par{\\colortbl;\\red1\\green2\\blue3;}}".to_string()),
    ]
}

#[test]
fn what_the_writer_writes_reads_back_the_same() {
    for (name, rtf) in all_fixtures() {
        let d1 = parse(&rtf).unwrap();
        let out = write(&d1);
        assert!(out.starts_with("{\\rtf1") && out.ends_with('}'), "{name}");
        let d2 = parse(&out).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(d1.plain_text(), d2.plain_text(), "{name}: text");
        assert_eq!(d1, d2, "{name}: document\n{out}");
        // Writing the second again is stable.
        assert_eq!(write(&d2), out, "{name}: stable");
        // The single-line form the .rfm stores reads back too.
        assert_eq!(
            parse(&out.replace('\n', "")).unwrap(),
            d1,
            "{name}: one line"
        );
    }
}

#[test]
fn a_document_made_in_code_writes_lists_links_and_tables() {
    let mut doc = RtfDoc::default();
    let s = CharStyle::default();
    let mut p = Para::default();
    p.push_text("See ", &s);
    p.push_text(
        "the site",
        &CharStyle {
            link: Some(Rc::from("https://example.org/x y")),
            ..CharStyle::default()
        },
    );
    p.push_text(" ünï \u{1F600}", &s);
    doc.blocks.push(Block::Para(p));
    for (n, text) in ["one", "two"].iter().enumerate() {
        let mut p = Para::default();
        p.push_text(text, &s);
        p.fmt.list = Some(ListInfo {
            kind: ListKind::Decimal,
            level: 0,
            marker: Some(format!("{}.", n + 1)),
        });
        doc.blocks.push(Block::Para(p));
    }
    let mut cell = Cell {
        paras: vec![Para::default()],
        right: 3000,
        span: 1,
    };
    cell.paras[0].push_text(
        "c",
        &CharStyle {
            bold: true,
            ..CharStyle::default()
        },
    );
    doc.blocks.push(Block::Table(Table {
        rows: vec![Row {
            cells: vec![
                cell.clone(),
                Cell {
                    right: 6000,
                    ..cell
                },
            ],
        }],
        borders: true,
    }));
    let out = write(&doc);
    assert!(
        out.contains("HYPERLINK \"https://example.org/x y\"")
            && out.contains("\\u252?")
            && out.contains("\\trowd")
            && out.contains("\\cellx6000")
            && out.contains("\\pntext 2."),
        "{out}"
    );
    assert!(out.is_ascii());
    let back = parse(&out).unwrap();
    assert_eq!(back.plain_text(), "See the site ünï 😀\none\ntwo\nc\tc");
    assert_eq!(
        back.links(),
        [(
            "the site".to_string(),
            "https://example.org/x y".to_string()
        )]
    );
    assert_eq!(back, parse(&write(&back)).unwrap());
}

// ---- layout -------------------------------------------------------------------

#[test]
fn layout_wraps_at_the_width_and_spells_the_plain_text() {
    let d = parse(WORD).unwrap();
    let wide = lay(&d, 800);
    let narrow = lay(&d, 140);
    assert!(narrow.lines.len() > wide.lines.len());
    assert_eq!(wide.plain, d.plain_text());
    assert_eq!(narrow.plain, d.plain_text());
    assert!(narrow.height > wide.height);
    for l in &narrow.lines {
        for s in &l.segs {
            assert!(
                s.x + s.w - (s.text.len() as i32 - s.text.trim_end().len() as i32) * 7
                    <= 140 - 6 + 1,
                "{:?} ends past the column in {}..{}",
                s.text,
                s.x,
                s.x + s.w
            );
        }
    }
    // Segments index the plain text.
    for l in &narrow.lines {
        for s in &l.segs {
            let t: String = narrow.plain.chars().skip(s.start).take(s.n).collect();
            assert_eq!(t, s.text);
        }
    }
    // A word wider than the column is cut.
    let long = RtfDoc::from_plain("abcdefghijklmnopqrstuvwxyz0123456789");
    let l = lay(&long, 80);
    assert!(l.lines.len() >= 3 && l.plain == "abcdefghijklmnopqrstuvwxyz0123456789");
}

#[test]
fn layout_aligns_indents_and_numbers() {
    let d = parse("{\\rtf1 \\pard\\qc centered\\par\\pard\\qr right\\par\\pard\\li720 indented\\par\\pard left\\par}").unwrap();
    let l = lay(&d, 400);
    let x = |i: usize| l.lines[i].segs[0].x;
    assert!(
        x(0) > x(3) + 100,
        "centered starts right of left text: {} {}",
        x(0),
        x(3)
    );
    assert!(x(1) > x(0));
    assert_eq!(x(2) - x(3), 48);
    // A list made in code is numbered by layout.
    let mut doc = RtfDoc::default();
    for t in ["a", "b", "c"] {
        let mut p = Para::default();
        p.push_text(t, &CharStyle::default());
        p.fmt.list = Some(ListInfo {
            kind: ListKind::Decimal,
            level: 0,
            marker: None,
        });
        doc.blocks.push(Block::Para(p));
    }
    let l = lay(&doc, 300);
    let m: Vec<String> = l
        .lines
        .iter()
        .map(|l| l.marker.as_ref().unwrap().1.clone())
        .collect();
    assert_eq!(m, ["1.", "2.", "3."]);
}

#[test]
fn layout_places_table_cells_side_by_side_and_rows_below() {
    let d = parse(WORD).unwrap();
    let l = lay(&d, 600);
    let find = |t: &str| {
        l.lines
            .iter()
            .find(|ln| ln.segs.iter().any(|s| s.text.starts_with(t)))
            .unwrap()
    };
    let (a1, b1, a2, b2) = (find("A1"), find("B1"), find("A2"), find("B2"));
    assert!(b1.segs[0].x > a1.segs[0].x + 40 && a1.y == b1.y);
    assert!(a2.y > a1.y && a2.segs[0].x == a1.segs[0].x);
    assert_eq!(b2.y, a2.y);
    assert!(!l.rects.is_empty(), "borders");
    assert!(find("After").y > a2.y);
    // The cell with two paragraphs is taller than its neighbor; the row follows it.
    let two = l
        .lines
        .iter()
        .find(|ln| ln.y >= a2.y && ln.segs.iter().any(|s| s.text.starts_with("two")))
        .unwrap();
    assert!(two.y > b2.y);
}

#[test]
fn tabs_go_to_the_next_stop() {
    let d = parse("{\\rtf1 \\pard\\tx1500 a\\tab b\\tab c\\par}").unwrap();
    let l = lay(&d, 600);
    let tab = |n: usize| {
        l.lines[0]
            .segs
            .iter()
            .filter(|s| s.text == "\t")
            .nth(n)
            .unwrap()
    };
    // 1500 twips = 100 px from the column's left.
    assert_eq!(tab(0).x + tab(0).w - 6, 100);
    assert!(tab(1).x + tab(1).w - 6 > 100);
}

// ---- the view -------------------------------------------------------------------

fn view(rtf: &str) -> RichView {
    let mut v = RichView::default();
    v.ctl.set_width(320);
    v.ctl.set_height(200);
    v.load_rtf(rtf);
    v
}

#[test]
fn select_all_copies_text_and_rtf() {
    let mut app = App::headless();
    let mut v = view(WORD);
    v.select_all(&app);
    let t = v.selected_text(&app);
    assert!(
        t.starts_with("Heading One\nPlain text with a link text and more.\n"),
        "{t:?}"
    );
    assert!(
        t.contains("A1\tB1\nA2\tB2 line one B2 line two\nAfter the table."),
        "{t:?}"
    );
    assert!(v.copy(&mut app));
    assert_eq!(app.clipboard_text(), t);
    let rtf = String::from_utf8(app.clipboard_data("text/rtf").unwrap()).unwrap();
    let back = parse(&rtf).unwrap();
    assert!(
        back.plain_text()
            .starts_with("Heading One\nPlain text with a link text and more.")
    );
    assert!(
        back.links().iter().any(|l| l.1.contains("example.com")),
        "links survive a copy"
    );
    assert!(run_of(paras(&back)[0], "Heading").style.bold);
    // A part of a line.
    v.select(0, 7);
    assert_eq!(v.selected_text(&app), "Heading");
}

#[test]
fn clicking_a_link_fires_the_event_and_dragging_does_not() {
    let mut app = App::headless();
    let id = app.create::<RichView>(None).id();
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let l = log.clone();
    app.with_taken_as::<RichView, _>(id, |app, v| {
        v.ctl.set_width(320);
        v.ctl.set_height(200);
        v.load_rtf("{\\rtf1 Go to {\\field{\\*\\fldinst HYPERLINK \"http://x.org\"}{\\fldrslt link}} now\\par second line\\par}");
        v.on_link_click.set(move |_, _, a| l.borrow_mut().push(a.url.clone()));
        let laid = v.laid(app.metrics());
        let seg = laid.lines[0].segs.iter().find(|s| s.link.is_some()).unwrap();
        let (x, y) = (seg.x + 3, laid.lines[0].y + 3);
        let down = MouseArgs { button: MouseButton::Left, shift: ShiftState::default(), x, y };
        v.mouse_down(app, &mut down.clone());
        v.mouse_up(app, &mut down.clone());
        assert_eq!(*log.borrow(), ["http://x.org"]);
        // The pointer over the link: the target as the hint.
        let mut mv = MouseMoveArgs { shift: ShiftState::default(), x, y };
        v.mouse_move(app, &mut mv);
        assert_eq!(v.ctl.hint(), "http://x.org");
        // A drag that starts on the link selects text instead.
        log.borrow_mut().clear();
        v.mouse_down(app, &mut down.clone());
        let mut drag = MouseMoveArgs { shift: ShiftState::of(&[ShiftKey::Left]), x: x + 30, y: y + 20 };
        v.mouse_move(app, &mut drag);
        v.mouse_up(app, &mut MouseArgs { x: x + 30, y: y + 20, ..down.clone() });
        assert!(log.borrow().is_empty() && v.has_selection());
        assert!(!v.selected_text(app).is_empty());
    });
}

#[test]
fn scrolling_follows_the_content_height() {
    let app = App::headless();
    let mut v = view(&format!("{{\\rtf1 {}}}", "line of text\\par ".repeat(60)));
    assert!(v.content_height(&app) > 200);
    assert_eq!(v.scroll_pos(), 0);
    v.scroll_by(&app, 5000);
    assert_eq!(v.scroll_pos(), v.content_height(&app) - 200);
    v.scroll_to(&app, -4);
    assert_eq!(v.scroll_pos(), 0);
    // A short document does not scroll.
    let mut short = view("{\\rtf1 hi}");
    short.scroll_by(&app, 100);
    assert_eq!(short.scroll_pos(), 0);
}

#[test]
fn paints_text_pictures_and_themes() {
    for _pass in 0..2 {
        let mut v = view(&pic_rtf());
        v.set_zoom(150);
        let mut img = Image::filled(320, 200, 0xFF010203);
        {
            let mut c = BitmapCanvas::new(&mut img);
            let info = crate::controls::PaintInfo {
                enabled: true,
                focused: false,
                color: Color::WINDOW,
                font: Font::default(),
                client: Rect::bounds(0, 0, 320, 200),
            };
            v.paint(&mut c, &info);
        }
        let ink = img
            .pixels
            .iter()
            .filter(|p| **p != img.pixels[5 * 320 + 160])
            .count();
        assert!(ink > 50, "something is drawn");
    }
}

#[test]
fn plain_text_and_non_rtf_show_as_text() {
    let mut v = view("not rtf at all\nsecond");
    assert_eq!(v.text(), "not rtf at all\nsecond");
    v.set_text("a\r\nb");
    assert_eq!(v.document().blocks.len(), 2);
    assert!(v.rtf().starts_with("{\\rtf1"));
    v.load_rtf("{\\rtf1 \\b x\\b0  y\\par}");
    assert_eq!(v.text(), "x y");
}

#[test]
fn files_round_trip() {
    let dir = std::env::temp_dir().join(format!("ccl-richtext-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let v = view(WORDPAD);
    let f = dir.join("a.rtf");
    v.save_to_file(&f).unwrap();
    let mut w = RichView::default();
    w.load_from_file(&f).unwrap();
    assert_eq!(w.document(), v.document());
    let t = dir.join("a.txt");
    v.save_to_file(&t).unwrap();
    w.load_from_file(&t).unwrap();
    assert_eq!(w.text(), v.text());
    // A Word file with Latin-1 bytes.
    std::fs::write(dir.join("b.rtf"), b"{\\rtf1\\ansi caf\xe9\\par}").unwrap();
    w.load_from_file(&dir.join("b.rtf")).unwrap();
    assert_eq!(w.text(), "café");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- the component -----------------------------------------------------------------

#[test]
fn the_component_is_registered_and_loads_from_an_rfm() {
    let mut app = App::headless();
    assert!(app.classes.contains("RichView"));
    let rfm = "object Form1: Form\n  Width = 400\n  Height = 300\n  object RichView1: RichView\n    Left = 8\n    Top = 8\n    Width = 380\n    Height = 200\n    Zoom = 120\n    Rtf = '{\\rtf1\\ansi Hello {\\b bold}\\par}'\n  end\nend\n";
    let r = crate::rfm::load(&mut app, rfm).unwrap();
    let root = r.root.unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let id = app.find_component(root, "RichView1").unwrap();
    let v = app.get::<RichView>(id).unwrap();
    assert_eq!((v.text().as_str(), v.zoom()), ("Hello bold", 120));
    let rtf = crate::reflect::Reflect::get_prop(v, "Rtf").unwrap();
    assert!(
        matches!(&rtf, crate::reflect::Value::Str(s) if s.contains("\\b") && !s.contains('\n')),
        "{rtf:?}"
    );
    // The properties and events are there for the inspector and the bindings.
    let mut c = app.classes.construct("RichView").unwrap();
    assert_eq!(
        crate::event::args_type_of(&mut *c, "OnLinkClick"),
        Some("ccl::extra::richtext::RichLinkArgs")
    );
    let props: Vec<&str> = c.prop_list().iter().map(|p| p.name).collect();
    for n in [
        "Rtf",
        "Text",
        "Zoom",
        "WordWrap",
        "OnLinkClick",
        "OnSelectionChange",
    ] {
        assert!(props.contains(&n), "{n} in {props:?}");
    }
}

#[cfg(feature = "reflect-methods")]
#[test]
fn methods_work_by_name() {
    use crate::methods::{Arg, call};
    let mut app = App::headless();
    let id = app.create::<RichView>(None).id();
    call(
        &mut app,
        id,
        "LoadRtf",
        &[Arg::Str(
            "{\\rtf1 one {\\field{\\*\\fldinst HYPERLINK \"u://a\"}{\\fldrslt two}}\\par}".into(),
        )],
    )
    .unwrap();
    assert_eq!(
        call(&mut app, id, "Text", &[]).unwrap().to_text(),
        "one two"
    );
    assert_eq!(
        call(&mut app, id, "LinkCount", &[]).unwrap().as_int(),
        Some(1)
    );
    assert_eq!(
        call(&mut app, id, "LinkUrl", &[Arg::Int(0)])
            .unwrap()
            .to_text(),
        "u://a"
    );
    assert_eq!(
        call(&mut app, id, "Find", &[Arg::Str("TWO".into())])
            .unwrap()
            .as_int(),
        Some(4)
    );
    call(&mut app, id, "SelectRange", &[Arg::Int(4), Arg::Int(3)]).unwrap();
    assert_eq!(
        call(&mut app, id, "SelectedText", &[]).unwrap().to_text(),
        "two"
    );
}

#[test]
fn the_rfm_keeps_the_document_with_quotes_and_unicode() {
    let mut app = App::headless();
    // `''` is an apostrophe in an .rfm string.
    let rfm = "object Form1: Form\n  object V: RichView\n    Rtf = '{\\rtf1\\ansi caf\\''e9 \\u8364? {\\b bold} it''s {\\field{\\*\\fldinst HYPERLINK \"http://x\"}{\\fldrslt link}}\\par}'\n  end\nend\n";
    let r = crate::rfm::load(&mut app, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let root = r.root.unwrap();
    let v = app.find_component(root, "V").unwrap();
    let before = app.get::<RichView>(v).unwrap().document().clone();
    assert_eq!(before.plain_text(), "café € bold it's link");
    let text = crate::rfm::write(&app, root);
    let mut app2 = App::headless();
    let r2 = crate::rfm::load(&mut app2, &text).unwrap();
    let v2 = app2.find_component(r2.root.unwrap(), "V").unwrap();
    let after = app2.get::<RichView>(v2).unwrap().document().clone();
    // (A link the file left plain comes back dressed in blue and underline.)
    assert_eq!(
        (after.plain_text(), after.links()),
        (before.plain_text(), before.links()),
        "{text}"
    );
    assert_eq!(write(&after), write(&parse(&write(&after)).unwrap()));
}

#[test]
fn rich_edit_reads_word_documents_with_the_fuller_reader() {
    let mut app = App::headless();
    let id = app.create::<crate::richedit::RichEdit>(None).id();
    app.with_taken_as::<crate::richedit::RichEdit, _>(id, |_, e| {
        e.load_rtf(WORD);
        let lines = e.lines();
        assert_eq!(lines[0], "Heading One");
        assert_eq!(lines[1], "Plain text with a link text and more.");
        assert_eq!(&lines[2..6], ["Item one", "Item two", "First", "Second"]);
        assert_eq!(lines[6], "A1\tB1");
        assert_eq!(lines[7], "A2\tB2 line one B2 line two");
        e.select(e.text().find("Item one").unwrap(), 4);
        assert!(e.paragraph().bullet);
        e.select(e.text().find("First").unwrap(), 2);
        assert_eq!(
            e.paragraph().numbering,
            crate::richedit::NumberingStyle::Arabic
        );
        e.select(0, 3);
        assert!(e.sel_attributes().bold && e.sel_attributes().size == 16);
        // The link text is blue and underlined.
        let at = e.text().find("link text").unwrap();
        e.select(at, 4);
        assert!(e.sel_attributes().underline);
    });
}

/// The bindings list the classes and carry a generated type for each
/// (`ccl-bindgen classes ...` writes them from the reflection above).
#[test]
fn the_language_bindings_include_the_new_classes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings");
    let listed: Vec<String> = std::fs::read_to_string(root.join("capi/classes.txt"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_whitespace().next().map(str::to_string))
        .collect();
    let app = App::headless();
    for class in ["RichView", "MarkdownView", "RichEdit"] {
        assert!(
            listed.iter().any(|c| c == class),
            "{class} is not in bindings/capi/classes.txt"
        );
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap_or_default();
        assert!(
            read("capi/include/ccl_classes.h").contains(&format!("ccl_register_{class}(")),
            "{class}: C header"
        );
        assert!(
            read("generated/ccl_classes.nim").contains(&format!("{class}* = ")),
            "{class}: Nim"
        );
        assert!(
            read("generated/ccl_classes.zig").contains(&format!("pub const {class}")),
            "{class}: Zig"
        );
        assert!(
            read("go/ccl/classes.go").contains(&format!("type {class} ")),
            "{class}: Go"
        );
        assert!(
            root.join(format!("ocaml/ccl/{class}.ml")).exists()
                && root.join(format!("ocaml/ccl/{class}_stubs.c")).exists(),
            "{class}: OCaml"
        );
        assert!(
            root.join(format!("haskell/Ccl/{class}.hs")).exists()
                && read("haskell/modules.txt")
                    .lines()
                    .any(|l| l.trim() == format!("Ccl.{class}")),
            "{class}: Haskell"
        );
    }
    // Every listed class is a class CCL registers with these features, so the C ABI can create it.
    for c in &listed {
        if matches!(c.as_str(), "MarkdownView" | "RichView") {
            assert!(app.classes.contains(c), "{c} is listed but not registered");
        }
    }
    // The events of the new classes have argument types the generators write.
    #[cfg(feature = "reflect-methods")]
    {
        let args: Vec<&str> = crate::methods::args_types()
            .iter()
            .map(|(n, _)| *n)
            .collect();
        for n in ["RichViewLinkArgs", "MarkdownLinkArgs", "MarkdownHoverArgs"] {
            assert!(args.contains(&n), "{n}");
        }
    }
    assert!(
        read_to_string_lossy(root.join("generated/ccl_classes.nim"))
            .contains("proc `onLinkClick=`*(c: MarkdownView")
    );
}

fn read_to_string_lossy(p: std::path::PathBuf) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

/// A program that does not enable `richtext` does not have the module: its
/// types are behind the feature, and nothing outside names them.
#[test]
fn the_module_is_behind_its_feature_and_out_of_the_default_build() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let default = manifest
        .lines()
        .find(|l| l.starts_with("default = "))
        .unwrap();
    assert!(
        !default.contains("richtext") && !default.contains("ext-all"),
        "{default}"
    );
    assert!(
        manifest.lines().any(|l| l.starts_with("richtext = []")),
        "the feature has no dependencies"
    );
    let extra = std::fs::read_to_string(root.join("src/extra/mod.rs")).unwrap();
    assert!(extra.contains("#[cfg(feature = \"richtext\")]\npub mod richtext;"));
    assert!(
        extra.contains("#[cfg(feature = \"richtext\")]\n    richtext::register_classes(classes);")
    );
    // Outside the module, only code behind the feature (or the argument table and RichEdit's loader) names it.
    for rel in ["src/lib.rs", "src/richedit.rs", "src/methods/args.rs"] {
        let text = std::fs::read_to_string(root.join(rel)).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            if l.contains("extra::richtext") && !l.trim_start().starts_with("//") {
                let guarded = (1..=6)
                    .filter_map(|k| i.checked_sub(k))
                    .any(|j| lines[j].contains("feature = \"richtext\""));
                assert!(
                    guarded,
                    "{rel}:{} names richtext without its feature: {l}",
                    i + 1
                );
            }
        }
    }
}

// Ticket CTRLS-20.
#[test]
fn deep_rtf_nesting_is_bounded() {
    let src = format!("{{\\rtf1 {}x", "{".repeat(1_000_000));
    let doc = parse(&src).expect("parses");
    assert!(doc.plain_text().contains('x'));
}
