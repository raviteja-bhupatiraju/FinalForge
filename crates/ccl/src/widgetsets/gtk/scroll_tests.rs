use super::super::*;
use super::run_for;
use crate::controls::ControlAccess;
use crate::extctrls::PaintBox;
use crate::forms::{Form, ScrollBox};
use crate::stdctrls::{Label, Memo};
use std::process::Command;

fn xdo(args: &[&str]) -> String {
    let output = Command::new("xdotool")
        .args(args)
        .output()
        .expect("xdotool for native X11 input");
    assert!(
        output.status.success(),
        "xdotool {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn capture(window: &str, name: &str) {
    if let Some(directory) = std::env::var_os("CCL_GTK_TEST_ARTIFACTS") {
        let path = std::path::PathBuf::from(directory).join(name);
        assert!(
            Command::new("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "x11grab",
                    "-window_id",
                    window,
                    "-draw_mouse",
                    "0",
                    "-i",
                    &std::env::var("DISPLAY").unwrap(),
                    "-frames:v",
                    "1"
                ])
                .arg(path)
                .status()
                .unwrap()
                .success()
        );
    }
}

fn image_thumb_visible(window: &str) -> bool {
    let output = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-f",
            "x11grab",
            "-window_id",
            window,
            "-draw_mouse",
            "0",
            "-i",
            &std::env::var("DISPLAY").unwrap(),
            "-vf",
            "crop=1:81:300:10",
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout.len(), 243);
    output.stdout[30..33] != output.stdout[240..243]
}

pub(super) fn native_scroll_boxes_forward_wheels_once() {
    if !super::tool_present("xdotool", "version") || !super::tool_present("ffmpeg", "-version") {
        eprintln!("xdotool or ffmpeg missing: native scroll test skipped");
        return;
    }
    let mut app = App::new(Box::new(GtkWidgetset::new().expect("display")));
    let form = app.create_form::<Form>();
    app[form].ctl.set_caption("CCL native scroll regression");
    app[form].ctl.set_bounds(50, 50, 1040, 150);
    let image_scroll = app.create_control::<ScrollBox>(Some(form.id()), form.id());
    app[image_scroll].ctl.set_bounds(10, 10, 300, 100);
    let image = app.create_control::<PaintBox>(Some(form.id()), image_scroll.id());
    app[image].ctl_mut().set_bounds(0, 0, 256, 256);
    app[image].on_paint_event.set(|_, _, canvas, _| {
        for y in 0..256 {
            let shade = u8::try_from(y).unwrap();
            canvas.fill_rect(Rect::bounds(0, y, 256, 1), Color::Rgb(shade, shade, shade));
        }
    });
    let label_scroll = app.create_control::<ScrollBox>(Some(form.id()), form.id());
    app[label_scroll].ctl.set_bounds(340, 10, 300, 100);
    let label = app.create_control::<Label>(Some(form.id()), label_scroll.id());
    app[label].ctl.set_auto_size(false);
    app[label].ctl.set_bounds(0, 0, 400, 400);
    app[label].set_caption(
        (0..25)
            .map(|n| format!("Label row {n}: horizontally scrollable content\n"))
            .collect::<String>(),
    );
    let memo_scroll = app.create_control::<ScrollBox>(Some(form.id()), form.id());
    app[memo_scroll].ctl.set_bounds(670, 10, 300, 100);
    let memo = app.create_control::<Memo>(Some(form.id()), memo_scroll.id());
    app[memo].ctl.set_bounds(0, 0, 230, 70);
    app[memo].set_text(
        &(0..50)
            .map(|n| format!("Memo row {n}\n"))
            .collect::<String>(),
    );
    let tail = app.create_control::<Label>(Some(form.id()), memo_scroll.id());
    app[tail].ctl.set_bounds(0, 400, 200, 20);
    app[tail].set_caption("Parent's lower content");
    app.show_form(form);
    run_for(&mut app, Duration::from_millis(500));
    assert_eq!(app[image_scroll].range().cy, 256);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let window = loop {
        let output = Command::new("xdotool")
            .args([
                "search",
                "--all",
                "--onlyvisible",
                "--pid",
                &std::process::id().to_string(),
                "--name",
                "^CCL native scroll regression$",
            ])
            .output()
            .unwrap();
        if output.status.success() {
            break String::from_utf8(output.stdout).unwrap().trim().to_string();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "GTK form did not map: {}",
            xdo(&["search", "--pid", &std::process::id().to_string()])
        );
        run_for(&mut app, Duration::from_millis(100));
    };
    assert_eq!(
        window.lines().count(),
        1,
        "one visible regression window: {window}"
    );
    app.set_focus(memo.id());
    run_for(&mut app, Duration::from_millis(100));
    capture(&window, "gtk-scroll-top.png");
    let image_thumb_visible = image_thumb_visible(&window);
    xdo(&["mousemove", "--window", &window, "40", "40", "click", "5"]);
    run_for(&mut app, Duration::from_millis(150));
    assert_eq!(
        app[image_scroll].position().y,
        24,
        "native wheel over PaintBox must reach CCL exactly once"
    );
    assert_eq!(app.focused(), Some(memo.id()), "wheel must not steal focus");
    xdo(&["mousemove", "--window", &window, "370", "40", "click", "5"]);
    run_for(&mut app, Duration::from_millis(150));
    assert_eq!(
        app[label_scroll].position().y,
        24,
        "wheel over another ScrollBox child must route once"
    );
    xdo(&["mousemove", "--window", &window, "700", "40", "click", "5"]);
    run_for(&mut app, Duration::from_millis(150));
    assert_eq!(
        app[memo_scroll].position().y,
        0,
        "native Memo consumes its own wheel"
    );
    xdo(&[
        "mousemove",
        "--window",
        &window,
        "40",
        "40",
        "click",
        "--repeat",
        "12",
        "--delay",
        "20",
        "5",
    ]);
    run_for(&mut app, Duration::from_millis(250));
    assert_eq!(
        app[image_scroll].position().y + app[image_scroll].viewport().cy,
        256
    );
    capture(&window, "gtk-scroll-bottom.png");
    xdo(&["mousemove", "--window", &window, "300", "20", "click", "1"]);
    run_for(&mut app, Duration::from_millis(150));
    assert_eq!(
        app[image_scroll].position().y,
        60,
        "clicking the upper track pages the image back up"
    );
    xdo(&["mousemove", "--window", &window, "630", "80", "click", "1"]);
    run_for(&mut app, Duration::from_millis(150));
    xdo(&["mousemove", "--window", &window, "600", "100", "click", "1"]);
    run_for(&mut app, Duration::from_millis(150));
    let image_marks = STATE.with(|s| {
        let s = s.borrow();
        s.marks.get(&image_scroll.id()).map(|marks| {
            marks
                .iter()
                .filter_map(|(widget, _)| s.mark_placed.get(widget).copied())
                .collect::<Vec<_>>()
        })
    });
    assert_eq!(
        (
            image_thumb_visible,
            app[label_scroll].position().y,
            app[label_scroll].position().x
        ),
        (true, 105, 119),
        "image cue and both bars must work above oversized child content; image bar {:?}, marks {image_marks:?}",
        app[image_scroll].bar_rects(false)
    );
    capture(&window, "gtk-scroll-bars.png");
    app.destroy(form.id());
    run_for(&mut app, Duration::from_millis(100));
}
