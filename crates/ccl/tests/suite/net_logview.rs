//! N14: `LogView` (filtering, search, ring buffer, sinks from other
//! threads, follow tail, copy, `.rfm`, the `log` crate adapter).

use std::cell::RefCell;
use std::rc::Rc;

use ccl::logview::{LogFilterArgs, LogLevel, LogView};
use ccl::prelude::*;

fn setup() -> (App, Handle<Form>, Handle<LogView>) {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let lv = app.create_control::<LogView>(Some(f.id()), f.id());
    app.control_mut(lv.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 400, 2 + 16 * 10);
    app.show_form(f);
    app.pump(1);
    (app, f, lv)
}

fn add(app: &mut App, lv: Handle<LogView>, level: LogLevel, source: &str, msg: &str) {
    app.with_taken_as::<LogView, _>(lv, |app, v| {
        v.add(app, level, source, msg);
    });
}

fn messages(app: &App, lv: Handle<LogView>) -> Vec<String> {
    let v = &app[lv];
    (0..v.row_count())
        .map(|r| v.row_record(r).unwrap().message.clone())
        .collect()
}

#[test]
fn log_view_filters_by_level_text_and_event() {
    let (mut app, _f, lv) = setup();
    add(&mut app, lv, LogLevel::Debug, "db", "connected");
    add(&mut app, lv, LogLevel::Info, "app", "started");
    add(&mut app, lv, LogLevel::Warning, "net", "slow answer");
    add(&mut app, lv, LogLevel::Error, "net", "timeout");
    assert_eq!(app[lv].row_count(), 4);
    app[lv].set_min_level(LogLevel::Info);
    assert_eq!(messages(&app, lv), ["started", "slow answer", "timeout"]);
    app.with_taken_as::<LogView, _>(lv, |app, v| {
        v.set_level_visible(app, LogLevel::Warning, false)
    });
    assert_eq!(messages(&app, lv), ["started", "timeout"]);
    app.with_taken_as::<LogView, _>(lv, |app, v| {
        v.set_level_visible(app, LogLevel::Warning, true)
    });
    // Text filter: message or source, any case.
    app[lv].set_filter("NET");
    assert_eq!(messages(&app, lv), ["slow answer", "timeout"]);
    app[lv].set_filter("");
    app[lv].set_min_level(LogLevel::Trace);
    // OnFilterRecord decides too, for new records and on refilter.
    app[lv]
        .on_filter_record
        .set(|_, _, a: &mut LogFilterArgs| a.accept = !a.message.contains("secret"));
    add(&mut app, lv, LogLevel::Info, "app", "a secret");
    assert_eq!(app[lv].record_count(), 5);
    assert_eq!(app[lv].row_count(), 4);
    app.with_taken_as::<LogView, _>(lv, |app, v| v.refilter(app));
    assert_eq!(app[lv].row_count(), 4);
}

#[test]
fn log_view_searches_selects_and_copies() {
    let (mut app, _f, lv) = setup();
    for (i, m) in ["alpha", "beta", "gamma one", "delta", "GAMMA two"]
        .iter()
        .enumerate()
    {
        add(&mut app, lv, LogLevel::Info, &format!("s{i}"), m);
    }
    app[lv].set_search_text("gamma");
    assert!(app[lv].row_matches(2) && app[lv].row_matches(4) && !app[lv].row_matches(0));
    let hit = app
        .with_taken_as::<LogView, _>(lv, |app, v| v.find_next(app))
        .unwrap();
    assert_eq!(hit, Some(2));
    assert_eq!(
        app.with_taken_as::<LogView, _>(lv, |app, v| v.find_next(app))
            .unwrap(),
        Some(4)
    );
    assert_eq!(
        app.with_taken_as::<LogView, _>(lv, |app, v| v.find_next(app))
            .unwrap(),
        Some(2),
        "wraps"
    );
    assert_eq!(
        app.with_taken_as::<LogView, _>(lv, |app, v| v.find_prev(app))
            .unwrap(),
        Some(4)
    );
    app[lv].set_match_case(true);
    assert!(!app[lv].row_matches(4));
    // Selection: click, shift-click range, ctrl-click toggle.
    app[lv].set_show_time(false);
    app.with_taken_as::<LogView, _>(lv, |app, v| {
        v.select_row(app, 1, false, false);
        v.select_row(app, 3, true, false);
        v.select_row(app, 2, false, true);
    });
    assert_eq!(app[lv].selected_rows(), [1, 3]);
    assert_eq!(app[lv].selected_text(), "Info\ts1\tbeta\nInfo\ts3\tdelta");
    // Ctrl+C copies the selection.
    app.set_focus(lv.id());
    app.dispatch(
        lv.id(),
        Message::KeyDown(KeyArgs {
            key: Some(VirtualKey::from_char('c')),
            shift: ShiftState::of(&[ShiftKey::Ctrl]),
        }),
    );
    assert_eq!(app.clipboard_text(), "Info\ts1\tbeta\nInfo\ts3\tdelta");
    // Keyboard: Down moves the focus and selects it alone.
    app.dispatch(
        lv.id(),
        Message::KeyDown(KeyArgs {
            key: Some(VirtualKey::DOWN),
            shift: ShiftState::empty(),
        }),
    );
    assert_eq!(app[lv].selected_rows(), [3]);
    assert_eq!(app[lv].item_index(), 3);
}

#[test]
fn log_view_ring_buffer_and_follow_tail() {
    let (mut app, _f, lv) = setup();
    app[lv].set_max_records(50);
    assert_eq!(app[lv].visible_rows(), 10);
    for i in 0..30 {
        add(&mut app, lv, LogLevel::Info, "t", &format!("m{i}"));
    }
    // Following the tail: the last record is in view.
    assert_eq!(app[lv].top_row(), 20);
    assert!(app[lv].at_bottom());
    // Scrolled up: new records do not move the view.
    app[lv].set_top_row(5);
    add(&mut app, lv, LogLevel::Info, "t", "m30");
    assert_eq!(app[lv].top_row(), 5);
    // Back at the bottom, it follows again.
    app.dispatch(
        lv.id(),
        Message::Scroll(ScrollArgs {
            horizontal: false,
            code: ScrollCode::Bottom,
        }),
    );
    add(&mut app, lv, LogLevel::Info, "t", "m31");
    assert_eq!(app[lv].top_row(), 22);
    // The ring buffer keeps the newest 50.
    for i in 32..80 {
        add(&mut app, lv, LogLevel::Info, "t", &format!("m{i}"));
    }
    assert_eq!(app[lv].record_count(), 50);
    assert_eq!(app[lv].row_record(0).unwrap().message, "m30");
    assert_eq!(app[lv].row_record(49).unwrap().message, "m79");
    assert_eq!(app[lv].top_row(), 40);
    // FollowTail off: stays.
    app[lv].set_follow_tail(false);
    app[lv].set_top_row(0);
    add(&mut app, lv, LogLevel::Info, "t", "m80");
    assert_eq!(app[lv].top_row(), 0);
    app[lv].clear();
    assert_eq!(app[lv].row_count(), 0);
}

#[test]
fn log_view_sink_delivers_from_other_threads_on_the_ui_thread() {
    let (mut app, _f, lv) = setup();
    let batches = Rc::new(RefCell::new(0));
    let b = batches.clone();
    app[lv]
        .on_records_added
        .set(move |_, _, _| *b.borrow_mut() += 1);
    let sink = app[lv].sink(&app);
    let workers: Vec<_> = (0..4)
        .map(|w| {
            let s = sink.clone();
            std::thread::spawn(move || {
                for i in 0..25 {
                    s.send(LogLevel::Info, format!("worker{w}"), format!("item {i}"));
                }
            })
        })
        .collect();
    for w in workers {
        w.join().unwrap();
    }
    assert_eq!(
        app[lv].record_count(),
        0,
        "nothing until the UI thread runs"
    );
    app.pump(1);
    assert_eq!(app[lv].record_count(), 100);
    assert!(
        *batches.borrow() >= 1 && *batches.borrow() <= 4,
        "batched: {}",
        batches.borrow()
    );
    // Sequence numbers grow by one per record.
    let seqs: Vec<u64> = app[lv].records().map(|r| r.seq).collect();
    assert!(seqs.windows(2).all(|w| w[1] == w[0] + 1));
}

#[test]
fn log_view_paints_records_on_the_text_widgetset() {
    let (mut app, f, lv) = setup();
    add(&mut app, lv, LogLevel::Warning, "net", "disk almost full");
    app[lv].set_show_time(false);
    app.pump(1);
    let text = ccl::widgetsets::text::render_form(&app, f.id(), Size::new(8, 16));
    assert!(text.contains("disk almost full"), "{text}");
    assert!(text.contains("Warning"), "{text}");
}

#[test]
fn log_view_streams_in_rfm() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = "object Form1: Form
  object LogView1: LogView
    Left = 8
    Top = 8
    Width = 300
    Height = 120
    MaxRecords = 500
    MinLevel = llWarning
    Filter = 'net'
    SearchText = 'timeout'
    MatchCase = True
    FollowTail = False
    ShowTime = False
    ShowSource = False
    TimeFormat = 'hh:nn'
    SourceWidth = 80
    RowHeight = 20
    OnFilterRecord = LogView1FilterRecord
    OnRecordDblClick = LogView1RecordDblClick
  end
end
";
    app.methods
        .register::<LogFilterArgs>("LogView1FilterRecord", |_, _, _| {});
    app.methods
        .register::<ccl::logview::LogRecordArgs>("LogView1RecordDblClick", |_, _, _| {});
    let report = ccl::rfm::load_into(&mut app, f, rfm).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let text = ccl::rfm::write(&app, f.id());
    for line in rfm.lines().filter(|l| {
        l.contains(" = ")
            && !l.contains("Left")
            && !l.contains("Top")
            && !l.contains("Width =")
            && !l.contains("Height =")
    }) {
        assert!(text.contains(&format!("{line}\n")), "{line} in:\n{text}");
    }
    let lv = app.find::<LogView>(f.id(), "LogView1").unwrap();
    assert_eq!(app[lv].min_level(), LogLevel::Warning);
    assert_eq!(app[lv].max_records(), 500);
    assert!(!app[lv].follow_tail());
}

#[cfg(feature = "log-view-log")]
#[test]
fn log_view_is_a_log_crate_logger() {
    use ccl::logview::log;
    let (mut app, _f, lv) = setup();
    ccl::logview::init_logger(&app, lv.id(), log::LevelFilter::Info).unwrap();
    log::info!(target: "suite", "hello from log");
    log::debug!("dropped: below the level");
    std::thread::spawn(|| log::error!(target: "worker", "from a thread"))
        .join()
        .unwrap();
    app.pump(1);
    let recs: Vec<(LogLevel, String, String)> = app[lv]
        .records()
        .map(|r| (r.level, r.source.clone(), r.message.clone()))
        .collect();
    assert!(
        recs.contains(&(LogLevel::Info, "suite".into(), "hello from log".into())),
        "{recs:?}"
    );
    assert!(
        recs.contains(&(LogLevel::Error, "worker".into(), "from a thread".into())),
        "{recs:?}"
    );
    assert!(!recs.iter().any(|r| r.2.contains("dropped")));
}
