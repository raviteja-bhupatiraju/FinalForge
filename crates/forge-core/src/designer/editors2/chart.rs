//! The Chart editor (TeeChart's): the series in a list (Add, Add Bar, Add
//! Pie, Delete, Move Up / Down), the selected one's kind, color, marks
//! and stacking in an object inspector grid and its values in a grid
//! (label or x, value, own color), the axes' titles, ranges and formats,
//! the chart's title and legend, and a live preview of the chart.

use std::cell::Cell;
use std::rc::Rc;

use ccl::app::App;
use ccl::comctrls::{PageControl, TabSheet};
use ccl::component::ComponentId;
use ccl::grids::{GridOption, StringGrid};
use ccl::reflect::Value;
use ccl::types::*;

use super::super::DesignSurface;
use super::collection::{self, Item, Spec};
use super::ui;

/// A `Values` line as (label or x, value, color): `label=value;color`.
pub fn parse_point(line: &str) -> (String, String, String) {
    let (rest, color) = match line.rsplit_once(';') {
        Some((v, c)) => (v, c.trim().to_string()),
        None => (line, String::new()),
    };
    match rest.split_once('=') {
        Some((k, v)) => (k.trim().to_string(), v.trim().to_string(), color),
        None => (String::new(), rest.trim().to_string(), color),
    }
}

/// The `Values` line of a point.
pub fn format_point(key: &str, value: &str, color: &str) -> String {
    let (key, value, color) = (key.trim(), value.trim(), color.trim());
    let mut s = if key.is_empty() {
        value.to_string()
    } else {
        format!("{key}={value}")
    };
    if !color.is_empty() {
        s.push(';');
        s.push_str(color);
    }
    s
}

/// The `Values` of series `index` of `chart`.
pub fn values(app: &App, chart: ComponentId, index: usize) -> Vec<String> {
    collection::items(app, chart, "Series")
        .get(index)
        .and_then(|it| collection::prop(it, "Values"))
        .and_then(|v| v.as_list())
        .unwrap_or_default()
}

/// Sets the `Values` of series `index`: one undo step.
pub fn set_values(
    app: &mut App,
    s: &mut DesignSurface,
    chart: ComponentId,
    index: usize,
    lines: Vec<String>,
) -> Result<(), String> {
    s.set_property_value(
        app,
        chart,
        &format!("Series[{index}].Values"),
        Value::List(lines),
    )
}

/// A new series of `kind`, titled after its place, with a few values so
/// it shows at once.
pub fn new_series(kind: &str, n: usize) -> Item {
    // Scientific kinds get x=y pairs (and the columns they use), so they show at once.
    let xy: Vec<String> = (0..12)
        .map(|i| {
            format!(
                "{}={:.2}",
                i,
                3.0 + 2.2 * (i as f64 * 0.55).sin() + i as f64 * 0.25
            )
        })
        .collect();
    let list = |v: Vec<String>| Value::List(v);
    let mut item = vec![
        ("Title".to_string(), Value::Str(format!("Series{}", n + 1))),
        ("Kind".to_string(), Value::Ident(kind.to_string())),
    ];
    match kind {
        "skPie" => item.push((
            "Values".to_string(),
            list(
                ["North=40", "South=25", "East=20", "West=15"]
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            ),
        )),
        "skPoint" | "skErrorBar" => {
            item.push(("Values".to_string(), list(xy)));
            item.push((
                "YError".to_string(),
                list(
                    (0..12)
                        .map(|i| format!("{:.2}", 0.3 + 0.1 * ((i % 4) as f64)))
                        .collect(),
                ),
            ));
        }
        "skBand" => {
            item.push((
                "Values".to_string(),
                list(
                    (0..12)
                        .map(|i| format!("{}={:.2}", i, 4.0 + 2.0 * (i as f64 * 0.5).sin() + 1.0))
                        .collect(),
                ),
            ));
            item.push((
                "Values2".to_string(),
                list(
                    (0..12)
                        .map(|i| format!("{:.2}", 4.0 + 2.0 * (i as f64 * 0.5).sin() - 1.0))
                        .collect(),
                ),
            ));
        }
        "skHistogram" => item.push((
            "Values".to_string(),
            list(
                (0..60)
                    .map(|i| {
                        format!(
                            "{:.2}",
                            50.0 + 12.0
                                * ((i as f64 * 2.399).sin() + (i as f64 * 1.13).cos() * 0.8)
                        )
                    })
                    .collect(),
            ),
        )),
        _ => item.push((
            "Values".to_string(),
            list(
                ["Jan=12", "Feb=19", "Mar=8", "Apr=15", "May=22"]
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            ),
        )),
    }
    item
}

/// The list's line of a series.
pub fn series_label(i: usize, it: &Item) -> String {
    let title = collection::text(it, "Title");
    let title = if title.is_empty() {
        "Series".to_string()
    } else {
        title
    };
    let kind = collection::text(it, "Kind");
    let kind = kind.trim_start_matches("sk");
    let n = collection::prop(it, "Values")
        .and_then(|v| v.as_list())
        .map_or(0, |v| v.len());
    let mut l = format!(
        "{i} - {title}  [{}]  {n} value(s)",
        if kind.is_empty() { "Line" } else { kind }
    );
    if collection::prop(it, "Active").and_then(Value::as_bool) == Some(false) {
        l.push_str("  (inactive)");
    }
    l
}

fn series_spec(app: &App, target: ComponentId) -> Spec {
    let mut spec = collection::spec_for(app, target, "Series");
    spec.list_caption = "Series:".into();
    spec.label = Rc::new(series_label);
    spec.new_item = Rc::new(|_, _, list| new_series("skLine", list.len()));
    for (caption, kind) in [
        ("Add Bar", "skBar"),
        ("Add Area", "skArea"),
        ("Add Pie", "skPie"),
        ("Add Scatter", "skPoint"),
        ("Add Band", "skBand"),
        ("Add Histogram", "skHistogram"),
    ] {
        spec.extras.push(collection::Extra {
            caption: caption.into(),
            hint: format!(
                "A new {} series",
                kind.trim_start_matches("sk").to_lowercase()
            ),
            job: Rc::new(move |app, s, t, _| {
                let n = collection::items(app, t, "Series").len();
                collection::add_item(app, s, t, "Series", new_series(kind, n)).map(|i| i as i32)
            }),
        });
    }
    spec.hint = Rc::new(|_, _, sel| {
        if sel < 0 {
            "No series: Add makes a line series (Add Bar, Add Area, Add Pie, Add Scatter, Add Band, Add Histogram the others).".into()
        } else {
            "Values: a label or x, the value and an optional color per point.  Ctrl+Z undoes a change.".into()
        }
    });
    spec
}

/// The Chart editor of `target`.  Changes go through the designer
/// (`surface`), one undo step each; the preview follows them.
pub fn editor_dialog(app: &mut App, surface: ComponentId, root: ComponentId, target: ComponentId) {
    const W: i32 = 920;
    let name = app
        .get_dyn(target)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let fid = ui::form(app, &format!("Editing Chart - {name}"), W, 760);
    let status = ui::status(app, fid);
    let (preview_area, _) = ui::area(app, fid, fid, Align::Bottom, 220, "Preview:");
    ui::splitter(app, fid, fid, Align::Bottom);
    let preview = collection::clone_preview(app, fid, preview_area, target);
    let pages = app.create_control::<PageControl>(Some(fid), fid).id();
    app.control_mut(pages)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    let sheet = |app: &mut App, caption: &str| {
        let s = app.create_control::<TabSheet>(Some(fid), pages);
        app.get_mut::<TabSheet>(s).unwrap().set_caption(caption);
        s.id()
    };
    let series_sheet = sheet(app, "Series");
    let axes_sheet = sheet(app, "Axes");
    let axes2_sheet = sheet(app, "Secondary axes");
    let panes_sheet = sheet(app, "Panes");
    let notes_sheet = sheet(app, "Annotations");
    let chart_sheet = sheet(app, "Chart");
    let cur = collection::finder(app, root, target);

    // The values of the selected series, below its properties.
    let (values_area, values_head) =
        ui::area(app, fid, series_sheet, Align::Bottom, 170, "Values:");
    let values_bar = ui::panel(app, fid, values_area, Align::Right, 120);
    let grid = app
        .create_control::<StringGrid>(Some(fid), values_area)
        .id();
    {
        let g = app.get_mut::<StringGrid>(grid).unwrap();
        g.ctl.set_align(Align::Client);
        g.set_col_count(4);
        g.set_fixed_cols(1);
        g.set_row_count(2);
        g.set_fixed_rows(1);
        let mut o = g.options();
        o.include(GridOption::Editing);
        o.include(GridOption::Tabs);
        g.set_options(o);
        for (c, (t, w)) in [
            ("#", 36),
            ("Label or X", 160),
            ("Value", 110),
            ("Color", 130),
        ]
        .iter()
        .enumerate()
        {
            g.set_cell(c, 0, *t);
            g.set_col_width(c, *w);
        }
    }
    let selected = Rc::new(Cell::new(-1i32));
    let show_values: collection::Refresh = {
        let (cur, selected) = (cur.clone(), selected.clone());
        Rc::new(move |app: &mut App| {
            let sel = selected.get();
            let lines = usize::try_from(sel)
                .map(|i| values(app, cur(app), i))
                .unwrap_or_default();
            ui::set_caption(
                app,
                values_head,
                &if sel < 0 {
                    "Values: (no series)".to_string()
                } else {
                    format!("Values of Series[{sel}]:")
                },
            );
            if let Some(g) = app.get_mut::<StringGrid>(grid) {
                g.set_row_count(lines.len() + 2);
                for (r, line) in lines.iter().enumerate() {
                    let (k, v, c) = parse_point(line);
                    for (col, t) in [(r + 1).to_string(), k, v, c].into_iter().enumerate() {
                        g.set_cell(col, r + 1, t);
                    }
                }
                // A blank row to type a new point in.
                let last = lines.len() + 1;
                for col in 0..4 {
                    g.set_cell(col, last, if col == 0 { "*" } else { "" });
                }
                g.ctl.invalidate();
            }
        })
    };
    // A cell typed in: the series' values with it.
    {
        let (cur, selected, show_values) = (cur.clone(), selected.clone(), show_values.clone());
        app.get_mut::<StringGrid>(grid)
            .unwrap()
            .on_set_edit_text
            .set(move |app, sender, a| {
                let Ok(index) = usize::try_from(selected.get()) else {
                    return;
                };
                let Some(g) = sender.downcast_ref::<StringGrid>() else {
                    return;
                };
                let rows = g.row_count();
                let mut lines = Vec::new();
                for r in 1..rows {
                    let cell = |c: usize| {
                        if (c, r) == (a.col, a.row) {
                            a.value.clone()
                        } else {
                            g.cell(c, r).to_string()
                        }
                    };
                    let (k, v, col) = (cell(1), cell(2), cell(3));
                    if k.trim().is_empty() && v.trim().is_empty() && col.trim().is_empty() {
                        continue;
                    }
                    lines.push(format_point(
                        &k,
                        if v.trim().is_empty() { "0" } else { &v },
                        &col,
                    ));
                }
                let (gid, cur, show_values) =
                    (sender.base().id(), cur.clone(), show_values.clone());
                app.defer_until_back(gid, move |app| {
                    let t = cur(app);
                    if values(app, t, index) != lines
                        && let Some(Err(e)) = app
                            .with_taken_as::<DesignSurface, _>(surface, |app, s| {
                                set_values(app, s, t, index, lines)
                            })
                    {
                        app.show_message(&e);
                    }
                    show_values(app);
                });
            });
    }
    let refresh_preview: collection::Refresh = {
        let cur = cur.clone();
        Rc::new(move |app: &mut App| {
            if let Some(p) = preview {
                sync_chart_preview(app, p, cur(app));
            }
        })
    };
    let changed: collection::ShowAt = {
        let (cur, selected, show_values, refresh_preview) = (
            cur.clone(),
            selected.clone(),
            show_values.clone(),
            refresh_preview.clone(),
        );
        Rc::new(move |app: &mut App, sel: i32| {
            selected.set(sel);
            show_values(app);
            refresh_preview(app);
            let n = collection::items(app, cur(app), "Series").len();
            ui::set_caption(
                app,
                status,
                &format!("{n} series.  Ctrl+Z undoes a change, Ctrl+Y redoes it."),
            );
        })
    };
    let series_body = ui::panel(app, fid, series_sheet, Align::Client, 0);
    let pane = collection::pane(
        app,
        fid,
        series_body,
        surface,
        root,
        cur.clone(),
        Rc::new(series_spec(app, target)),
        changed,
    );
    ui::close_button(app, fid, pane.bar, W - 8);
    // Add Point / Delete Point.
    let pbar = {
        use super::super::iconbar::{self, tool};
        iconbar::icon_bar(
            app,
            fid,
            values_bar,
            "ChartPts",
            vec![
                tool("add", "plus", "Add Point", "", "a point after the last"),
                tool(
                    "delete",
                    "minus",
                    "Delete Point",
                    "",
                    "delete the point of the selected row",
                ),
            ],
        )
    };
    pbar.place(app, Rect::bounds(6, 4, pbar.width, 30));
    for (i, name) in ["add", "delete"].into_iter().enumerate() {
        let (cur, selected, show_values) = (cur.clone(), selected.clone(), show_values.clone());
        let bar_id = pbar.bar;
        pbar.on(app, name, move |app| {
            let Ok(index) = usize::try_from(selected.get()) else {
                return;
            };
            let row = app.get::<StringGrid>(grid).map_or(0, |g| g.row());
            let (cur, show_values) = (cur.clone(), show_values.clone());
            app.defer_until_back(bar_id, move |app| {
                let t = cur(app);
                let mut lines = values(app, t, index);
                if i == 0 {
                    lines.push(format_point(&format!("P{}", lines.len() + 1), "0", ""));
                } else if row >= 1 && row <= lines.len() {
                    lines.remove(row - 1);
                } else {
                    return;
                }
                if let Some(Err(e)) = app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                    set_values(app, s, t, index, lines)
                }) {
                    app.show_message(&e);
                }
                show_values(app);
            });
        });
    }
    let hint = ui::label(
        app,
        fid,
        values_bar,
        "label=value; a number as the label is the x.",
        10,
        40,
        104,
    );
    if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(hint) {
        l.ctl.set_height(70);
        l.set_word_wrap(true);
    }

    // The axes and the chart.
    let (left_axis, _) = ui::area(
        app,
        fid,
        axes_sheet,
        Align::Left,
        W / 2 - 10,
        "Left axis (values):",
    );
    ui::splitter(app, fid, axes_sheet, Align::Left);
    let (bottom_axis, _) = ui::area(
        app,
        fid,
        axes_sheet,
        Align::Client,
        0,
        "Bottom axis (labels, x):",
    );
    let left = collection::object_grid(
        app,
        fid,
        left_axis,
        surface,
        root,
        cur.clone(),
        "LeftAxis",
        refresh_preview.clone(),
    );
    let bottom = collection::object_grid(
        app,
        fid,
        bottom_axis,
        surface,
        root,
        cur.clone(),
        "BottomAxis",
        refresh_preview.clone(),
    );
    let (right_axis, _) = ui::area(
        app,
        fid,
        axes2_sheet,
        Align::Left,
        W / 2 - 10,
        "Right axis (series with YAxis = yaRight):",
    );
    ui::splitter(app, fid, axes2_sheet, Align::Left);
    let (top_axis, _) = ui::area(
        app,
        fid,
        axes2_sheet,
        Align::Client,
        0,
        "Top axis (series with XAxis = xaTop):",
    );
    let right = collection::object_grid(
        app,
        fid,
        right_axis,
        surface,
        root,
        cur.clone(),
        "RightAxis",
        refresh_preview.clone(),
    );
    let top = collection::object_grid(
        app,
        fid,
        top_axis,
        surface,
        root,
        cur.clone(),
        "TopAxis",
        refresh_preview.clone(),
    );
    // More plot areas (series with Pane = 1, 2...) and the lines, bands and text on the plot.
    let panes_body = ui::panel(app, fid, panes_sheet, Align::Client, 0);
    let panes = collection::pane(
        app,
        fid,
        panes_body,
        surface,
        root,
        cur.clone(),
        Rc::new(collection::spec_for(app, target, "Panes")),
        Rc::new(|_: &mut App, _: i32| {}),
    );
    let notes_body = ui::panel(app, fid, notes_sheet, Align::Client, 0);
    let notes = collection::pane(
        app,
        fid,
        notes_body,
        surface,
        root,
        cur.clone(),
        Rc::new(collection::spec_for(app, target, "Annotations")),
        Rc::new(|_: &mut App, _: i32| {}),
    );
    let whole = collection::object_grid(
        app,
        fid,
        chart_sheet,
        surface,
        root,
        cur.clone(),
        "",
        refresh_preview.clone(),
    );
    let refresh_all: collection::Refresh = {
        let pane = pane.clone();
        let (panes, notes) = (panes.clone(), notes.clone());
        Rc::new(move |app: &mut App| {
            pane.refresh(app);
            panes.refresh(app);
            notes.refresh(app);
            left(app);
            bottom(app);
            right(app);
            top(app);
            whole(app);
        })
    };
    super::super::action_editor::undo_keys(app, fid, surface, refresh_all.clone());
    refresh_all(app);
    (pane.show)(
        app,
        if collection::items(app, target, "Series").is_empty() {
            -1
        } else {
            0
        },
    );
    app.sync();
    app.set_focus(pane.list);
    app.show_modal(fid);
    app.destroy(fid);
}

/// The preview chart shows the designed one.
pub fn sync_chart_preview(app: &mut App, preview: ComponentId, chart: ComponentId) {
    collection::sync_preview(app, preview, chart);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_lines_round_trip() {
        assert_eq!(
            parse_point("Jan=12"),
            ("Jan".into(), "12".into(), String::new())
        );
        assert_eq!(
            parse_point("3.5=7;clRed"),
            ("3.5".into(), "7".into(), "clRed".into())
        );
        assert_eq!(
            parse_point(" 42 "),
            (String::new(), "42".into(), String::new())
        );
        assert_eq!(format_point("Jan", "12", ""), "Jan=12");
        assert_eq!(format_point("", "42", "clBlue"), "42;clBlue");
        assert_eq!(format_point("x", " 1 ", " clRed "), "x=1;clRed");
        for l in ["Jan=12", "3.5=7;clRed", "42"] {
            let (k, v, c) = parse_point(l);
            assert_eq!(format_point(&k, &v, &c), l);
        }
    }

    #[test]
    fn new_series_have_a_kind_a_title_and_values() {
        let s = new_series("skPie", 2);
        assert_eq!(collection::text(&s, "Title"), "Series3");
        assert_eq!(collection::text(&s, "Kind"), "skPie");
        assert_eq!(series_label(2, &s), "2 - Series3  [Pie]  4 value(s)");
    }
}
