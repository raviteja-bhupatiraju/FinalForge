//! N10: `PrintDocument` (events, paging, page settings, header and
//! footer, the preview control, PDF output) and the print helpers (grids,
//! list views, memos, charts), recorded into pages headlessly.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::comctrls::{ListColumn, ListItem, ListView};
use ccl::graphics::Canvas;
use ccl::prelude::*;
use ccl::printdoc::{self, Margins, PrintDocument, PrintLayout, PrintedPage, Table};
use ccl::printers::{Page, PageItem, PrinterOrientation, printer};

fn texts(p: &Page) -> Vec<String> {
    p.items
        .iter()
        .filter_map(|i| {
            if let PageItem::Text(_, t, _, _) = i {
                Some(t.clone())
            } else {
                None
            }
        })
        .collect()
}

fn text_at(p: &Page, text: &str) -> Option<Point> {
    p.items.iter().find_map(|i| {
        if let PageItem::Text(at, t, _, _) = i
            && t == text
        {
            Some(*at)
        } else {
            None
        }
    })
}

fn render(app: &mut App, doc: Handle<PrintDocument>) -> Option<Vec<PrintedPage>> {
    app.with_taken_as::<PrintDocument, _>(doc, |app, d| d.render(app, false))
        .flatten()
}

#[test]
fn print_page_events_make_pages() {
    let mut app = App::headless();
    printer(|p| {
        p.orientation = PrinterOrientation::Portrait;
        p.paper = ccl::printers::PaperSize::A4;
    });
    let f = app.create_form::<Form>();
    let doc = app.create::<PrintDocument>(Some(f.id()));
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    {
        let d = &mut app[doc];
        d.set_document_name("Report");
        let l = log.clone();
        d.on_begin_print
            .set(move |_, _, a: &mut printdoc::PrintEventArgs| {
                l.borrow_mut().push(format!("begin preview={}", a.preview))
            });
        let l = log.clone();
        d.on_end_print
            .set(move |_, _, a: &mut printdoc::PrintEventArgs| {
                l.borrow_mut().push(format!("end {}", a.page_count))
            });
        d.on_query_page_settings
            .set(|_, _, a: &mut printdoc::QueryPageSettingsArgs| {
                if a.page == 2 {
                    a.settings.orientation = PrinterOrientation::Landscape;
                }
            });
        d.on_print_page.set(
            |_, _, c: &mut dyn Canvas, a: &mut printdoc::PrintPageArgs| {
                let r = a.margin_bounds;
                c.text_out(
                    Point::new(r.left, r.top),
                    &format!("Page {}", a.page),
                    &Font::default(),
                    Color::BLACK,
                );
                c.frame_rect(r, Color::BLACK);
                a.has_more_pages = a.page < 3;
            },
        );
    }
    let pages = render(&mut app, doc).expect("printed");
    assert_eq!(pages.len(), 3);
    assert_eq!(
        *log.borrow(),
        vec!["begin preview=false".to_string(), "end 3".to_string()]
    );
    assert_eq!(texts(&pages[0].page), vec!["Page 1".to_string()]);
    assert_eq!(
        text_at(&pages[2].page, "Page 3"),
        Some(Point::new(72, 72)),
        "drawn at the margins"
    );
    assert!(pages[0].width < pages[0].height, "portrait");
    assert!(
        pages[1].width > pages[1].height,
        "OnQueryPageSettings made page 2 landscape"
    );
    assert_eq!(app[doc].pages().len(), 3);
}

#[test]
fn origin_at_margins_cancel_and_runaway_handlers() {
    let mut app = App::headless();
    let doc = app.create::<PrintDocument>(None);
    {
        let d = &mut app[doc];
        d.set_origin_at_margins(true);
        d.set_margins(Margins {
            left: 36,
            top: 50,
            right: 36,
            bottom: 36,
        });
        d.on_print_page.set(
            |_, _, c: &mut dyn Canvas, a: &mut printdoc::PrintPageArgs| {
                assert_eq!(a.margin_bounds.top_left(), Point::new(0, 0));
                c.text_out(Point::new(0, 0), "corner", &Font::default(), Color::BLACK);
            },
        );
    }
    let pages = render(&mut app, doc).unwrap();
    assert_eq!(text_at(&pages[0].page, "corner"), Some(Point::new(36, 50)));
    // A handler that never stops ends at MAX_PAGES.
    app[doc]
        .on_print_page
        .set(|_, _, _: &mut dyn Canvas, a: &mut printdoc::PrintPageArgs| a.has_more_pages = true);
    assert_eq!(render(&mut app, doc).unwrap().len(), printdoc::MAX_PAGES);
    // Canceled in OnBeginPrint: nothing.
    app[doc]
        .on_begin_print
        .set(|_, _, a: &mut printdoc::PrintEventArgs| a.cancel = true);
    assert!(render(&mut app, doc).is_none());
}

#[test]
fn source_grid_pages_with_header_and_footer() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let g = app.create_control::<StringGrid>(Some(f.id()), f.id());
    {
        let grid = &mut app[g];
        grid.set_col_count(3);
        grid.set_row_count(201);
        for c in 0..3 {
            grid.set_cell(c, 0, format!("Head{c}"));
        }
        for r in 1..201 {
            grid.set_cell(0, r, format!("Row {r}"));
            grid.set_cell(1, r, "x".repeat(200));
        }
    }
    let doc = app.create::<PrintDocument>(Some(f.id()));
    {
        let d = &mut app[doc];
        d.set_source(Some(g.id()));
        d.set_document_name("Grid");
        d.set_header_text("[Title]||[Page]/[Pages]");
        d.set_footer_text("|Page [Page] of [Pages]|");
    }
    let pages = render(&mut app, doc).unwrap();
    let n = pages.len();
    assert!(n > 2, "{n} pages");
    for (i, p) in pages.iter().enumerate() {
        let t = texts(&p.page);
        assert!(
            t.contains(&"Head0".to_string()),
            "the header row repeats on page {}",
            i + 1
        );
        assert!(t.contains(&"Grid".to_string()));
        assert!(t.contains(&format!("{}/{n}", i + 1)));
        assert!(t.contains(&format!("Page {} of {n}", i + 1)));
    }
    let all: Vec<String> = pages.iter().flat_map(|p| texts(&p.page)).collect();
    for r in 1..201 {
        assert!(all.contains(&format!("Row {r}")), "row {r} printed");
    }
    assert!(all.iter().any(|t| t.ends_with("...")), "long cells are cut");
}

#[test]
fn helpers_for_lists_text_and_painted_controls() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let lv = app.create_control::<ListView>(Some(f.id()), f.id());
    {
        let l = &mut app[lv];
        l.columns_mut().push(ListColumn {
            caption: "Name".into(),
            width: 120,
            ..Default::default()
        });
        l.columns_mut().push(ListColumn {
            caption: "Size".into(),
            width: 60,
            alignment: Alignment::RightJustify,
            ..Default::default()
        });
        for i in 0..5 {
            l.add_item(ListItem::new(format!("file{i}"), &["10"]));
        }
    }
    let layout = PrintLayout::default();
    let pages = printdoc::control_pages(&app, lv.id(), &layout);
    assert_eq!(pages.len(), 1);
    let t = texts(&pages[0]);
    assert!(
        t.contains(&"Name".to_string())
            && t.contains(&"file4".to_string())
            && t.contains(&"10".to_string()),
        "{t:?}"
    );
    // Text wraps and pages.
    let memo = app.create_control::<Memo>(Some(f.id()), f.id());
    let long = (0..400)
        .map(|i| format!("word{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    app[memo].lines_mut().add(long);
    for i in 0..120 {
        app[memo].lines_mut().add(format!("line {i}"));
    }
    let pages = printdoc::control_pages(&app, memo.id(), &layout);
    assert!(pages.len() >= 2, "{} pages", pages.len());
    let body = layout.settings.margin_bounds();
    for p in &pages {
        for it in &p.items {
            if let PageItem::Text(at, t, font, _) = it {
                assert!(at.y >= body.top && at.y < body.bottom, "{t} at {at:?}");
                assert!(
                    ccl::printers::text_width_pt(t, font) <= body.width() as f64 + 0.5,
                    "{t} fits"
                );
            }
        }
    }
    // A table by hand.
    let table = Table {
        header: vec![vec!["A".into()]],
        rows: (0..3).map(|i| vec![i.to_string()]).collect(),
        widths: vec![100],
        alignments: vec![],
    };
    assert_eq!(
        texts(&printdoc::table_pages(&table, &layout)[0]),
        vec!["A", "0", "1", "2"]
    );
    assert_eq!(
        printdoc::wrap_text("aaa bbb ccc", &PrintLayout::default_font(), 30.0),
        vec!["aaa", "bbb", "ccc"]
    );
}

#[test]
fn wired_to_preview_control_and_dialogs_from_rfm() {
    let mut app = App::headless();
    let rfm = "object Form1: Form
  object Preview1: PrintPreview
    Align = alClient
  end
  object Memo1: Memo
    Lines.Strings = (
      'Hello'
      'World')
  end
  object PageSetupDialog1: PageSetupDialog
  end
  object PrintDialog1: PrintDialog
  end
  object PrintDocument1: PrintDocument
    DocumentName = 'Memo'
    MarginLeft = 36
    Source = Memo1
    PrintPreview = Preview1
    PrintDialog = PrintDialog1
    PageSetupDialog = PageSetupDialog1
    FooterText = '|[Page]|'
  end
end
";
    let r = ccl::rfm::load(&mut app, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let f = r.root.unwrap();
    let doc = app.find_component(f, "PrintDocument1").unwrap();
    let pv = app.find_component(f, "Preview1").unwrap();
    {
        let d = app.get::<PrintDocument>(doc).unwrap();
        assert_eq!(d.source(), app.find_component(f, "Memo1"));
        assert_eq!(d.print_preview(), Some(pv));
        assert_eq!(d.margins().left, 36);
    }
    let choice = printdoc::preview(&mut app, doc).unwrap();
    assert_eq!(choice, ccl::printers::PreviewChoice::Close);
    let preview = app.get::<ccl::printpreview::PrintPreview>(pv).unwrap();
    assert_eq!(preview.page_count(), 1);
    let t = texts(&preview.pages()[0]);
    assert!(
        t.contains(&"Hello".to_string()) && t.contains(&"1".to_string()),
        "{t:?}"
    );
    assert_eq!(text_at(&preview.pages()[0], "Hello").unwrap().x, 36);
    // The document streams back.
    let text = ccl::rfm::write(&app, f);
    assert!(
        text.contains("PrintPreview = Preview1") && text.contains("Source = Memo1"),
        "{text}"
    );
}

#[test]
fn printing_to_a_pdf_file_writes_one_page_object_per_page() {
    let mut app = App::headless();
    let doc = app.create::<PrintDocument>(None);
    app[doc].on_print_page.set(
        |_, _, c: &mut dyn Canvas, a: &mut printdoc::PrintPageArgs| {
            c.text_out(
                a.margin_bounds.top_left(),
                "PDF",
                &Font::default(),
                Color::BLACK,
            );
            a.has_more_pages = a.page < 2;
        },
    );
    let dir = std::env::temp_dir().join(format!("ccl-printdoc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("doc.pdf");
    printer(|p| p.set_output_file(Some(file.clone())));
    assert_eq!(printdoc::print(&mut app, doc), Ok(true));
    let data = std::fs::read(&file).unwrap();
    assert!(data.starts_with(b"%PDF"));
    assert!(
        String::from_utf8_lossy(&data).contains("/Count 2"),
        "two pages"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Ticket CTRLS-17.
#[test]
fn cancel_in_on_print_page_still_fires_on_end_print() {
    let mut app = App::headless();
    let doc = app.create::<PrintDocument>(None);
    let ended = Rc::new(RefCell::new(0));
    let e2 = ended.clone();
    {
        let d = &mut app[doc];
        d.on_print_page
            .set(|_, _, _: &mut dyn Canvas, a: &mut printdoc::PrintPageArgs| a.cancel = true);
        d.on_end_print
            .set(move |_, _, _: &mut printdoc::PrintEventArgs| *e2.borrow_mut() += 1);
    }
    assert!(render(&mut app, doc).is_none());
    assert_eq!(*ended.borrow(), 1);
}
