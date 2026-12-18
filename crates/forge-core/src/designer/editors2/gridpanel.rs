//! A grid panel's `ControlCollection` at design time: a control dropped
//! in a grid panel (or moved in one) gets an item for the cell it was
//! dropped in, Add Unlisted lists the controls that have none, and the
//! collection editor shows each item as its control and cell.

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::panels::{CellItem, ControlItem, GridPanel, SizeStyle};
use ccl::reflect::Value;
use ccl::types::*;

use super::super::DesignSurface;
use super::collection::{Item, items, store};

/// The sizes of `items` across `total` pixels, as the designer draws the
/// cells (auto cells take no room).
fn sizes(items: &[CellItem], total: i32) -> Vec<i32> {
    let count = items.len().max(1);
    let item = |i: usize| {
        items.get(i).cloned().unwrap_or(CellItem {
            size_style: SizeStyle::Auto,
            value: 0.0,
        })
    };
    let mut out = vec![0; count];
    let mut used = 0;
    for (i, o) in out.iter_mut().enumerate() {
        if item(i).size_style == SizeStyle::Absolute {
            *o = item(i).value as i32;
            used += *o;
        }
    }
    let rest = (total - used).max(0);
    let pct: f64 = (0..count)
        .map(item)
        .filter(|i| i.size_style == SizeStyle::Percent)
        .map(|i| i.value)
        .sum();
    if pct > 0.0 {
        for (i, o) in out.iter_mut().enumerate() {
            if item(i).size_style == SizeStyle::Percent {
                *o = (rest as f64 * item(i).value / pct).round() as i32;
            }
        }
    }
    out
}

/// The cell (column, row) of grid panel `grid` under `local` (its client
/// coordinates); outside the cells, the nearest one.
pub fn cell_at(app: &App, grid: ComponentId, local: Point) -> Option<(i32, i32)> {
    let g = app.get::<GridPanel>(grid)?;
    let border = app
        .get_dyn(grid)
        .and_then(|c| c.get_prop("BorderWidth"))
        .and_then(|v| v.as_int())
        .unwrap_or(0) as i32;
    let client = app.control(grid)?.client_rect().inflate(-border, -border);
    let cols: Vec<CellItem> = g.columns().iter().cloned().collect();
    let rows: Vec<CellItem> = g.rows().iter().cloned().collect();
    let find = |sizes: Vec<i32>, start: i32, at: i32| -> i32 {
        let mut edge = start;
        for (i, s) in sizes.iter().enumerate() {
            edge += s;
            if at < edge {
                return i as i32;
            }
        }
        sizes.len() as i32 - 1
    };
    Some((
        find(sizes(&cols, client.width()), client.left, local.x),
        find(sizes(&rows, client.height()), client.top, local.y),
    ))
}

/// The cells the items of `list` take, but those of control `except`.
fn taken(list: &[ControlItem], except: &str) -> Vec<(i32, i32)> {
    list.iter()
        .filter(|it| !it.control.eq_ignore_ascii_case(except))
        .flat_map(|it| {
            (it.row..it.row + it.row_span.max(1)).flat_map(move |r| {
                (it.column..it.column + it.column_span.max(1)).map(move |c| (c, r))
            })
        })
        .collect()
}

/// `want` if no other item takes it, else the next free cell (left to
/// right, then down).
pub fn free_cell(app: &App, grid: ComponentId, want: (i32, i32), except: &str) -> (i32, i32) {
    let Some(g) = app.get::<GridPanel>(grid) else {
        return want;
    };
    let list: Vec<ControlItem> = g.control_collection().iter().cloned().collect();
    let used = taken(&list, except);
    if !used.contains(&want) {
        return want;
    }
    let cols = (g.columns().len() as i32).max(1);
    let mut i = want.1 * cols + want.0;
    loop {
        i += 1;
        let cell = (i % cols, i / cols);
        if !used.contains(&cell) {
            return cell;
        }
    }
}

/// A control `id` was just dropped at `local` in `parent`: in a grid
/// panel it takes that cell (the next free one if taken).
pub fn placed(app: &mut App, parent: ComponentId, id: ComponentId, local: Point) {
    if app.get::<GridPanel>(parent).is_none() {
        return;
    }
    let Some(cell) = cell_at(app, parent, local) else {
        return;
    };
    let name = app
        .get_dyn(id)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let (c, r) = free_cell(app, parent, cell, &name);
    app.with_taken_as::<GridPanel, _>(parent, |app, g| g.set_cell(app, id, c, r, 1, 1));
    app.sync();
}

/// Controls were moved (to `after`, in their parents' coordinates): one in
/// a grid panel takes the cell its center is over, keeping its spans.
pub fn moved(app: &mut App, after: &[(ComponentId, Rect)]) {
    for (id, r) in after {
        let Some(parent) = app
            .control(*id)
            .and_then(|c| c.ctl().parent())
            .filter(|p| app.get::<GridPanel>(*p).is_some())
        else {
            continue;
        };
        let centre = Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let Some(cell) = cell_at(app, parent, centre) else {
            continue;
        };
        let name = app
            .get_dyn(*id)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        let now = app.get::<GridPanel>(parent).and_then(|g| {
            g.control_collection()
                .iter()
                .find(|it| it.control.eq_ignore_ascii_case(&name))
                .cloned()
        });
        if now.as_ref().is_some_and(|it| (it.column, it.row) == cell) {
            continue;
        }
        let (c, r) = free_cell(app, parent, cell, &name);
        let (cs, rs) = now.map_or((1, 1), |it| (it.column_span, it.row_span));
        app.with_taken_as::<GridPanel, _>(parent, |app, g| g.set_cell(app, *id, c, r, cs, rs));
    }
}

/// The names of the child controls of `panel` that its `ControlCollection`
/// does not list.
pub fn unlisted(app: &App, panel: ComponentId) -> Vec<String> {
    let list = items(app, panel, "ControlCollection");
    let named: Vec<String> = list.iter().map(control_name).collect();
    app.control(panel)
        .map(|c| c.ctl().children().to_vec())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| app.get_dyn(c).map(|x| x.name().to_string()))
        .filter(|n| !n.is_empty() && !named.iter().any(|m| m.eq_ignore_ascii_case(n)))
        .collect()
}

/// The `Control` of an item.
pub fn control_name(item: &Item) -> String {
    item.iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("Control"))
        .map(|(_, v)| v.to_text())
        .unwrap_or_default()
}

fn int(item: &Item, name: &str, default: i64) -> i64 {
    item.iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .and_then(|(_, v)| v.as_int())
        .unwrap_or(default)
}

/// Add Unlisted: an item for every child control without one, in the next
/// free cells (a flow panel's in their order); one undo step.  How many.
pub fn add_unlisted(
    app: &mut App,
    s: &mut DesignSurface,
    panel: ComponentId,
) -> Result<usize, String> {
    let names = unlisted(app, panel);
    if names.is_empty() {
        return Ok(0);
    }
    let grid = app.get::<GridPanel>(panel).is_some();
    let mut list = items(app, panel, "ControlCollection");
    let cols = app
        .get::<GridPanel>(panel)
        .map_or(1, |g| (g.columns().len() as i32).max(1));
    for name in &names {
        let mut item: Item = vec![("Control".into(), Value::Ident(name.clone()))];
        if grid {
            let typed: Vec<ControlItem> = list
                .iter()
                .map(|it| ControlItem {
                    control: control_name(it),
                    column: int(it, "Column", 0) as i32,
                    row: int(it, "Row", 0) as i32,
                    column_span: int(it, "ColumnSpan", 1) as i32,
                    row_span: int(it, "RowSpan", 1) as i32,
                    wrap_after: false,
                })
                .collect();
            let used = taken(&typed, "");
            let mut i = 0;
            while used.contains(&(i % cols, i / cols)) {
                i += 1;
            }
            item.push(("Column".into(), Value::Int((i % cols) as i64)));
            item.push(("Row".into(), Value::Int((i / cols) as i64)));
        }
        list.push(item);
    }
    store(app, s, panel, "ControlCollection", list)?;
    Ok(names.len())
}

/// The editor's line for an item: its control and cell (spans), or its
/// line break.
pub fn label(i: usize, item: &Item, grid: bool) -> String {
    let name = control_name(item);
    let name = if name.is_empty() {
        "(no control)".to_string()
    } else {
        name
    };
    if !grid {
        let wrap = item
            .iter()
            .any(|(n, v)| n.eq_ignore_ascii_case("WrapAfter") && v.as_bool() == Some(true));
        return format!("{i} - {name}{}", if wrap { "  (wrap after)" } else { "" });
    }
    let (c, r) = (int(item, "Column", 0), int(item, "Row", 0));
    let (cs, rs) = (int(item, "ColumnSpan", 1), int(item, "RowSpan", 1));
    let span = if cs > 1 || rs > 1 {
        format!("  spans {cs} x {rs}")
    } else {
        String::new()
    };
    format!("{i} - {name}  (column {c}, row {r}){span}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::forms::Form;

    #[test]
    fn cells_follow_the_column_and_row_sizes() {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        let rfm = "object F: Form\n  object G: GridPanel\n    Width = 200\n    Height = 100\n    BorderWidth = 0\n    BevelOuter = bvNone\n    ColumnCollection = <\n      item\n        SizeStyle = ssAbsolute\n        Value = 50\n      end\n      item\n        Value = 100\n      end>\n  end\nend\n";
        ccl::rfm::load_into(&mut app, f.id(), rfm).unwrap();
        let g = app.find_component(f.id(), "G").unwrap();
        assert_eq!(cell_at(&app, g, Point::new(10, 10)), Some((0, 0)));
        assert_eq!(cell_at(&app, g, Point::new(60, 10)), Some((1, 0)));
        assert_eq!(cell_at(&app, g, Point::new(60, 80)), Some((1, 1)));
        assert_eq!(
            cell_at(&app, g, Point::new(500, 500)),
            Some((1, 1)),
            "outside: the nearest"
        );
        assert_eq!(free_cell(&app, g, (0, 0), ""), (0, 0));
    }

    #[test]
    fn labels_show_the_cell_and_spans() {
        let it: Item = vec![
            ("Control".into(), Value::Ident("Button1".into())),
            ("Column".into(), Value::Int(1)),
            ("Row".into(), Value::Int(0)),
            ("ColumnSpan".into(), Value::Int(2)),
        ];
        assert_eq!(
            label(0, &it, true),
            "0 - Button1  (column 1, row 0)  spans 2 x 1"
        );
        let it: Item = vec![
            ("Control".into(), Value::Ident("Edit1".into())),
            ("WrapAfter".into(), Value::Bool(true)),
        ];
        assert_eq!(label(3, &it, false), "3 - Edit1  (wrap after)");
        assert_eq!(control_name(&it), "Edit1");
    }
}
