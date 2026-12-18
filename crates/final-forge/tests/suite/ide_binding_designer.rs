//! The Bindings Designer (the form's bindings as a diagram: boxes with
//! their members, lines from row to row, drag to bind) and the Bindings
//! Manager (every binding in a grouped list), and their place in the IDE.

use std::time::{Duration, Instant};

use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::DesignSurface;
use final_forge::designer::binding_designer::{self as bd, BindingsLayout};
use final_forge::designer::bindings::{self, BindSpec};
use final_forge::designer::bindings_manager::{self as bm, GroupBy, ManagerResult};
use final_forge::designer::ide::Ide;
use final_forge::designer::uml::scene::{EdgeKind, NodeKind, Scene};
use final_forge::designer::uml::view::{DiagramLinkArgs, DiagramView};

const FORM: &str = "object Form1: Form
  Caption = 'People'
  object Edit1: Edit
    Left = 16
    Top = 16
  end
  object Label1: Label
    Left = 16
    Top = 60
  end
  object Label2: Label
    Left = 16
    Top = 90
  end
  object Label3: Label
    Left = 16
    Top = 120
  end
  object CheckBox1: CheckBox
    Left = 16
    Top = 150
  end
  object ListBox1: ListBox
    Left = 200
    Top = 16
  end
  object ComboBox1: ComboBox
    Left = 200
    Top = 160
  end
  object People: MemDataSet
    FieldDefs = <
      item
        Name = 'name'
      end
      item
        Name = 'age'
        DataType = ftInteger
      end
      item
        Name = 'member'
        DataType = ftBoolean
      end>
  end
  object PeopleSource: DataSource
    DataSet = People
  end
  object BindEdit1Text: Binding
    Source = PeopleSource
    SourcePath = 'name'
    Target = Edit1
    TargetProperty = 'Text'
  end
  object BindLabel1Caption: Binding
    Source = Edit1
    SourcePath = 'Text'
    Target = Label1
    TargetProperty = 'Caption'
    Mode = bmOneWay
  end
  object BindLabel2Caption: Binding
    Source = PeopleSource
    SourcePath = '{name} ({age})'
    Target = Label2
    TargetProperty = 'Caption'
    Mode = bmOneWay
  end
  object BindLabel3Caption: Binding
    Source = PeopleSource
    SourcePath = 'nope'
    Target = Label3
    TargetProperty = 'Caption'
    Mode = bmOneWay
  end
  object BindListBox1Items: ListBinding
    Source = PeopleSource
    Target = ListBox1
    DisplayPath = 'name'
  end
end
";

/// A host form with the designed form loaded from [`FORM`].
fn setup() -> (App, ComponentId, Handle<DesignSurface>) {
    let mut app = App::headless();
    let host = app.create_form::<Form>();
    app.control_mut(host).unwrap().ctl_mut().set_size(900, 700);
    let root = app.create::<Form>(None);
    app.get_mut::<Form>(root)
        .unwrap()
        .form
        .ctl
        .base
        .set_name("Form1");
    app.get_mut::<Form>(root)
        .unwrap()
        .form
        .ctl
        .set_bounds(20, 30, 500, 400);
    app.embed_form(root.id(), host.id());
    let surface = app.create::<DesignSurface>(Some(host.id()));
    app.set_parent(surface.id(), Some(host.id()));
    DesignSurface::attach(&mut app, surface, root.id());
    app.show_form(host);
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, FORM).unwrap());
    (app, root.id(), surface)
}

fn find(app: &App, root: ComponentId, name: &str) -> ComponentId {
    app.find_component(root, name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn text(app: &App, id: ComponentId, prop: &str) -> String {
    app.get_dyn(id)
        .unwrap()
        .get_prop(prop)
        .map(|v| v.to_text())
        .unwrap_or_default()
}

fn reference(app: &App, id: ComponentId, name: &str) -> String {
    app.get_dyn(id)
        .unwrap()
        .get_prop(name)
        .unwrap_or(Value::Nil)
        .as_ref()
        .flatten()
        .and_then(|r| app.get_dyn(r))
        .map(|c| c.name().to_string())
        .unwrap_or_default()
}

fn scene(app: &App, root: ComponentId, layout: &BindingsLayout) -> Scene {
    bd::bindings_scene(app, root, layout, app.metrics())
}

fn rows(s: &Scene, key: &str) -> Vec<String> {
    let n = &s.nodes[s.index_of(key).unwrap_or_else(|| panic!("no box {key}"))];
    n.compartments
        .iter()
        .flatten()
        .map(|r| r.text.clone())
        .collect()
}

/// The row text an end of edge `key` is anchored at.
fn end_rows(s: &Scene, key: &str) -> (String, String) {
    let e = s
        .edges
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no line {key}"));
    let row = |n: usize, r: Option<(usize, usize)>| {
        r.map(|(c, i)| {
            format!(
                "{}.{}",
                s.nodes[n].key,
                s.nodes[n].compartments[c][i]
                    .port
                    .clone()
                    .unwrap_or_default()
            )
        })
        .unwrap_or_else(|| format!("{}.<box>", s.nodes[n].key))
    };
    (row(e.from, e.from_row), row(e.to, e.to_row))
}

#[test]
fn the_scene_shows_sources_controls_and_lines_between_rows() {
    final_forge::register_languages();
    let (app, root, _surface) = setup();
    let layout = BindingsLayout::new("Form1");
    let s = scene(&app, root, &layout);
    let keys: Vec<&str> = s.nodes.iter().map(|n| n.key.as_str()).collect();
    // Bound components and every data source; not the unbound controls.
    for k in [
        "Edit1",
        "Label1",
        "Label2",
        "Label3",
        "ListBox1",
        "People",
        "PeopleSource",
    ] {
        assert!(keys.contains(&k), "{k} not in {keys:?}");
    }
    assert!(
        !keys.contains(&"CheckBox1")
            && !keys.contains(&"ComboBox1")
            && !keys.contains(&"BindEdit1Text"),
        "{keys:?}"
    );
    let kind = |k: &str| s.nodes[s.index_of(k).unwrap()].kind;
    assert_eq!(
        (kind("People"), kind("PeopleSource"), kind("Edit1")),
        (NodeKind::Data, NodeKind::Data, NodeKind::Component)
    );
    // A data source's rows: its list, then its fields.
    assert_eq!(
        rows(&s, "PeopleSource")[..4],
        ["* (all)", "name", "age", "member"]
    );
    // A control: only what is bound, and the rest behind "... N more"; a
    // list control has its list row.
    let edit = rows(&s, "Edit1");
    assert_eq!(edit[0], "Text");
    assert!(
        edit.last().unwrap().starts_with('\u{2026}') && edit.len() == 2,
        "{edit:?}"
    );
    assert_eq!(rows(&s, "ListBox1")[0], "* (list)");
    // A template is a row of its own (it is no field).
    assert!(rows(&s, "PeopleSource").contains(&"{name} ({age})".to_string()));
    // Lines from row to row, styled by kind.
    assert_eq!(
        end_rows(&s, "BindEdit1Text"),
        ("PeopleSource.name".into(), "Edit1.Text".into())
    );
    assert_eq!(
        end_rows(&s, "BindLabel1Caption"),
        ("Edit1.Text".into(), "Label1.Caption".into())
    );
    assert_eq!(
        end_rows(&s, "BindListBox1Items"),
        ("PeopleSource.*".into(), "ListBox1.*".into())
    );
    let edge = |k: &str| {
        s.edges
            .iter()
            .find(|e| e.key.as_deref() == Some(k))
            .unwrap()
    };
    assert_eq!(edge("BindEdit1Text").kind, EdgeKind::TwoWay);
    assert_eq!(edge("BindLabel1Caption").kind, EdgeKind::OneWay);
    assert_eq!(edge("BindLabel2Caption").kind, EdgeKind::TemplateLink);
    assert_eq!(edge("BindListBox1Items").kind, EdgeKind::ListLink);
    // A binding to a field that is not there is drawn in red.
    assert!(edge("BindLabel3Caption").alert && !edge("BindEdit1Text").alert);
    // Sources at the left, what they set at the right; no overlaps.
    let x = |k: &str| s.nodes[s.index_of(k).unwrap()].pos.x;
    assert!(
        x("PeopleSource") < x("Edit1") && x("Edit1") < x("Label1"),
        "{:?}",
        s.nodes.iter().map(|n| (&n.key, n.pos)).collect::<Vec<_>>()
    );
    for a in 0..s.nodes.len() {
        for b in a + 1..s.nodes.len() {
            assert!(
                s.nodes[a].rect().intersect(&s.nodes[b].rect()).is_empty(),
                "{} and {} overlap",
                s.nodes[a].key,
                s.nodes[b].key
            );
        }
    }
    // A line leaves its source row level and ends at its target row.
    let e = edge("BindEdit1Text");
    let c = s.link_curve(e).unwrap();
    let (src, dst) = (&s.nodes[e.from], &s.nodes[e.to]);
    assert_eq!(
        c[0],
        (
            (src.pos.x + src.size.cx) as f64,
            src.row_y(e.from_row.unwrap().0, e.from_row.unwrap().1) as f64
        )
    );
    assert_eq!(c[3], (dst.pos.x as f64, dst.row_y(0, 0) as f64));
    // The line can be hit near its middle.
    let mid = Point::new(
        ((c[0].0 + c[3].0) / 2.0) as i32,
        ((c[0].1 + c[3].1) / 2.0) as i32,
    );
    let k = s.link_at(mid, 6.0);
    assert!(k.is_some(), "the middle of the line hits it");
    // Same input, same drawing.
    assert_eq!(s, scene(&app, root, &layout));
    // Shown, expanded and hidden components.
    let mut l = BindingsLayout::new("Form1");
    l.show("CheckBox1", true);
    l.hide("People");
    l.toggle_expanded("Edit1");
    // Every member, past the row limit too.
    l.toggle_uncapped("Edit1");
    let s2 = scene(&app, root, &l);
    assert!(s2.index_of("CheckBox1").is_some() && s2.index_of("People").is_none());
    let all = rows(&s2, "Edit1");
    assert!(
        all.len() > 5
            && all.contains(&"Hint".to_string())
            && all.last().unwrap().contains("linked only"),
        "{all:?}"
    );
    // The SVG export draws it with smooth paths.
    let svg = final_forge::designer::uml::export::to_svg(&s, app.metrics());
    assert!(
        svg.contains("<path d=\"M") && svg.contains(">Edit1</text>") && svg.contains(">{ }</text>"),
        "{}",
        &svg[..svg.len().min(400)]
    );
}

/// A diagram view in a host form showing the form's bindings, wired like
/// the IDE: a dragged line binds through the designer.
fn view_of(
    app: &mut App,
    root: ComponentId,
    surface: Handle<DesignSurface>,
) -> Handle<DiagramView> {
    let host = app.create_form::<Form>();
    let v = app.create_control::<DiagramView>(Some(host.id()), host.id());
    let s = scene(app, root, &BindingsLayout::new("Form1"));
    app.with_taken_as::<DiagramView, _>(v, |_, v| {
        v.ctl.set_bounds(0, 0, 1400, 900);
        v.links = true;
        v.link_filter = Some(bd::link_filter);
        v.set_scene(s, &[]);
    });
    app.get_mut::<DiagramView>(v)
        .unwrap()
        .on_link
        .set(move |app, _, a: &mut DiagramLinkArgs| {
            let (from, to) = (find(app, root, &a.from_key), find(app, root, &a.to_key));
            let r = app
                .with_taken_as::<DesignSurface, _>(surface, |app, s| {
                    s.link_members(app, from, &a.from_port, to, &a.to_port)
                })
                .unwrap();
            r.unwrap();
        });
    v
}

fn refresh_view(app: &mut App, root: ComponentId, v: Handle<DiagramView>, layout: &BindingsLayout) {
    let s = scene(app, root, layout);
    app.with_taken_as::<DiagramView, _>(v, |_, v| v.set_scene(s, &[]));
}

/// Drags in view `v` from row `from` of box `a` to row `to` of box `b`.
fn drag(app: &mut App, v: Handle<DiagramView>, a: &str, from: &str, b: &str, to: &str) {
    let p = app[v]
        .row_point(a, from, 30)
        .unwrap_or_else(|| panic!("no row {a}.{from}"));
    let q = app[v]
        .row_point(b, to, 30)
        .unwrap_or_else(|| panic!("no row {b}.{to}"));
    app.with_taken_as::<DiagramView, _>(v, |app, v| {
        v.mouse_down(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: p.x,
                y: p.y,
            },
        );
        v.mouse_move(
            app,
            &mut MouseMoveArgs {
                shift: ShiftState::default(),
                x: (p.x + q.x) / 2,
                y: (p.y + q.y) / 2,
            },
        );
        v.mouse_move(
            app,
            &mut MouseMoveArgs {
                shift: ShiftState::default(),
                x: q.x,
                y: q.y,
            },
        );
        v.mouse_up(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: q.x,
                y: q.y,
            },
        );
    });
}

#[test]
fn dragging_a_row_onto_a_row_binds_them_undoably() {
    final_forge::register_languages();
    let (mut app, root, surface) = setup();
    let mut layout = BindingsLayout::new("Form1");
    layout.show("CheckBox1", true);
    layout.show("ComboBox1", true);
    layout.show("Label2", true);
    // Every member (a drag can end at any), past the row limit.
    for n in ["CheckBox1", "ComboBox1", "Label2"] {
        layout.toggle_uncapped(n);
    }
    let v = view_of(&mut app, root, surface);
    refresh_view(&mut app, root, v, &layout);
    let before = bindings::form_bindings(&app, root).len();
    // A field onto an edited property: two-way.
    drag(
        &mut app,
        v,
        "PeopleSource",
        "member",
        "CheckBox1",
        "Checked",
    );
    let check = find(&app, root, "CheckBox1");
    let b = bindings::binding_for(&app, check, "Checked").expect("CheckBox1.Checked is bound");
    assert_eq!(
        (
            reference(&app, b, "Source"),
            text(&app, b, "SourcePath"),
            text(&app, b, "Mode")
        ),
        ("PeopleSource".into(), "member".into(), "bmTwoWay".into())
    );
    assert!(app[surface].designer.modified);
    // From the control's side onto the field: the field is still the source.
    refresh_view(&mut app, root, v, &layout);
    drag(&mut app, v, "Label2", "Hint", "PeopleSource", "age");
    let l2 = find(&app, root, "Label2");
    let h = bindings::binding_for(&app, l2, "Hint").unwrap();
    assert_eq!(
        (
            reference(&app, h, "Source"),
            text(&app, h, "SourcePath"),
            text(&app, h, "Mode")
        ),
        ("PeopleSource".into(), "age".into(), "bmOneWay".into()),
        "a label's hint is shown, not edited: one-way"
    );
    // The list of a source onto a list control's list: a list binding.
    refresh_view(&mut app, root, v, &layout);
    drag(&mut app, v, "PeopleSource", "*", "ComboBox1", "*");
    let combo = find(&app, root, "ComboBox1");
    let lb = bindings::form_bindings(&app, root)
        .into_iter()
        .find(|b| reference(&app, *b, "Target") == "ComboBox1")
        .unwrap();
    assert_eq!(app.get_dyn(lb).unwrap().class_name(), "ListBinding");
    assert_eq!(
        (reference(&app, lb, "Source"), text(&app, lb, "DisplayPath")),
        ("PeopleSource".into(), "name".into())
    );
    assert_eq!(bindings::form_bindings(&app, root).len(), before + 3);
    // A data source onto a data source is not offered: the line does not
    // snap, nothing is made.
    refresh_view(&mut app, root, v, &layout);
    let s = app[v].scene().clone();
    let r = |k: &str, p: &str| {
        let i = s.index_of(k).unwrap();
        let (c, row) = s.nodes[i].port_row(p).unwrap();
        (i, c, row)
    };
    assert!(!bd::link_filter(
        &s,
        r("PeopleSource", "name"),
        r("People", "age")
    ));
    assert!(
        !bd::link_filter(&s, r("PeopleSource", "*"), r("Edit1", "Text")),
        "a list goes to a list"
    );
    assert!(
        bd::link_filter(&s, r("PeopleSource", "name"), r("ListBox1", "*")),
        "a field onto a list: the shown field"
    );
    drag(&mut app, v, "PeopleSource", "name", "People", "age");
    assert_eq!(bindings::form_bindings(&app, root).len(), before + 3);
    // Each was one undo step.
    for n in [2, 1, 0] {
        assert!(
            app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
                .unwrap()
        );
        assert_eq!(bindings::form_bindings(&app, root).len(), before + n);
    }
    let check = find(&app, root, "CheckBox1");
    assert!(bindings::binding_for(&app, check, "Checked").is_none());
    let _ = combo;
}

#[test]
fn a_line_is_selected_deleted_and_edited_from_the_view() {
    final_forge::register_languages();
    let (mut app, root, surface) = setup();
    let v = view_of(&mut app, root, surface);
    let picked = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(String, bool)>::new()));
    {
        let p = picked.clone();
        app[v].on_edge.set(move |_, _, a| {
            p.borrow_mut().push((
                a.key.clone().unwrap_or_default(),
                a.action == final_forge::designer::uml::view::EdgeAction::Activate,
            ))
        });
        app[v].on_command.set(move |app, _, a| {
            if a.command == "delete-edge" {
                let b = bd::edge_binding(app, root, a.edge.as_deref().unwrap()).unwrap();
                app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.remove_binding(app, b))
                    .unwrap()
                    .unwrap();
            }
        });
    }
    // A click near the middle of a line selects it.
    let s = app[v].scene().clone();
    let e = s
        .edges
        .iter()
        .find(|e| e.key.as_deref() == Some("BindLabel1Caption"))
        .unwrap();
    let c = s.link_curve(e).unwrap();
    let mid = app[v].to_client(Point::new(
        ((c[0].0 + c[3].0) / 2.0) as i32,
        ((c[0].1 + c[3].1) / 2.0) as i32,
    ));
    assert_eq!(
        app[v].hit(mid).edge_key.as_deref(),
        Some("BindLabel1Caption")
    );
    app.with_taken_as::<DiagramView, _>(v, |app, v| {
        v.mouse_down(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: mid.x,
                y: mid.y,
            },
        );
        v.mouse_up(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: mid.x,
                y: mid.y,
            },
        );
    });
    assert_eq!(
        app[v].selected_edge_key().as_deref(),
        Some("BindLabel1Caption")
    );
    assert_eq!(
        picked.borrow().last(),
        Some(&("BindLabel1Caption".to_string(), false))
    );
    // Enter edits it; Delete removes its binding.
    app.with_taken_as::<DiagramView, _>(v, |app, v| {
        v.key_down(
            app,
            &mut KeyArgs {
                key: Some(VirtualKey::RETURN),
                shift: ShiftState::default(),
            },
        )
    });
    assert_eq!(
        picked.borrow().last(),
        Some(&("BindLabel1Caption".to_string(), true))
    );
    app.with_taken_as::<DiagramView, _>(v, |app, v| {
        v.key_down(
            app,
            &mut KeyArgs {
                key: Some(VirtualKey::DELETE),
                shift: ShiftState::default(),
            },
        )
    });
    assert!(app.find_component(root, "BindLabel1Caption").is_none());
    // The view still paints (lines, boxes, a dragged line).
    let mut c = ccl::graphics::RecordingCanvas::new();
    refresh_view(&mut app, root, v, &BindingsLayout::new("Form1"));
    app.get::<DiagramView>(v).unwrap().paint(
        &mut c,
        &ccl::controls::PaintInfo {
            color: Color::Rgb(255, 255, 255),
            font: Font::default(),
            enabled: true,
            focused: true,
            client: Rect::new(0, 0, 1400, 900),
        },
    );
    let texts: Vec<&String> = c.ops.iter().filter(|o| o.starts_with("text")).collect();
    assert!(
        texts.iter().any(|t| t.contains("PeopleSource"))
            && texts.iter().any(|t| t.contains("MemDataSet")),
        "{texts:?}"
    );
}

#[test]
fn the_manager_groups_filters_and_runs_its_commands() {
    final_forge::register_languages();
    let (mut app, root, surface) = setup();
    let all = bm::items(&app, root);
    assert_eq!(all.len(), 5);
    let broken = all.iter().find(|i| i.name == "BindLabel3Caption").unwrap();
    assert_eq!(
        broken.status.as_deref(),
        Some("No field \u{2018}nope\u{2019} in PeopleSource.")
    );
    // By source (sorted), by target, by kind.
    let heads = |rows: &[bm::ManagerRow]| {
        rows.iter()
            .filter_map(|r| {
                if let bm::ManagerRow::Group(t, n) = r {
                    Some(format!("{t} ({n})"))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        heads(&bm::rows(&all, GroupBy::Source, "", &[])),
        ["Edit1 (1)", "PeopleSource (4)"]
    );
    assert_eq!(
        heads(&bm::rows(&all, GroupBy::Target, "", &[])),
        [
            "Edit1 (1)",
            "Label1 (1)",
            "Label2 (1)",
            "Label3 (1)",
            "ListBox1 (1)"
        ]
    );
    assert_eq!(
        heads(&bm::rows(&all, GroupBy::Kind, "", &[])),
        [
            "Property bindings (3)",
            "List bindings (1)",
            "Templates (1)"
        ]
    );
    // Every word of the filter, anywhere; a folded group shows its heading.
    let r = bm::rows(&all, GroupBy::Source, "label oneway", &[]);
    assert_eq!(
        r.iter()
            .filter(|r| matches!(r, bm::ManagerRow::Item(_)))
            .count(),
        3,
        "{r:?}"
    );
    let r = bm::rows(&all, GroupBy::Source, "", &["PeopleSource".to_string()]);
    assert_eq!(r.len(), 3);

    // The dialog: the same list, its commands on the selection.
    let d = bm::manager_dialog(&mut app, surface.id(), root);
    let lines = d.lines(&app);
    assert_eq!(lines[0], "== Edit1 (1)");
    assert_eq!(lines[1], "Edit1.Text -> Label1.Caption | OneWay |  | OK");
    assert!(lines.contains(&"PeopleSource.nope -> Label3.Caption | OneWay |  | No field \u{2018}nope\u{2019} in PeopleSource.".to_string()), "{lines:?}");
    assert!(
        lines.contains(&"PeopleSource[name] -> ListBox1 | List |  | OK".to_string()),
        "{lines:?}"
    );
    d.set_group_by(&mut app, GroupBy::Kind);
    assert_eq!(d.lines(&app)[0], "== Property bindings (3)");
    d.set_filter(&mut app, "Label");
    assert!(
        d.lines(&app)
            .iter()
            .all(|l| l.starts_with("==") || l.contains("Label")),
        "{:?}",
        d.lines(&app)
    );
    d.set_filter(&mut app, "");
    // Keyboard: Down moves, Shift+Down extends, Delete deletes them all
    // (one undo step).
    let l2 = find(&app, root, "BindLabel2Caption");
    let l3 = find(&app, root, "BindLabel3Caption");
    d.select(&mut app, &[l3]);
    app.with_taken_as::<bm::BindingsList, _>(d.list, |app, l| {
        l.key_down(
            app,
            &mut KeyArgs {
                key: Some(VirtualKey::UP),
                shift: ShiftState::of(&[ShiftKey::Shift]),
            },
        )
    });
    let sel = d.selected(&app);
    assert_eq!(sel.len(), 2, "{sel:?}");
    let doomed: Vec<String> = sel
        .iter()
        .map(|b| app.get_dyn(*b).unwrap().name().to_string())
        .collect();
    app.click(d.delete);
    app.process_messages();
    for n in &doomed {
        assert!(app.find_component(root, n).is_none(), "{n} deleted");
    }
    assert_eq!(bm::items(&app, root).len(), 3);
    assert!(
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.undo(app))
            .unwrap()
    );
    assert_eq!(bm::items(&app, root).len(), 5);
    d.refill(&mut app);
    // Duplicate: a copy, named like a new binding, selected.
    let e = find(&app, root, "BindEdit1Text");
    d.select(&mut app, &[e]);
    app.click(d.duplicate);
    app.process_messages();
    let copy = find(&app, root, "BindEdit1Text2");
    assert_eq!(
        (
            reference(&app, copy, "Source"),
            text(&app, copy, "SourcePath"),
            reference(&app, copy, "Target")
        ),
        ("PeopleSource".into(), "name".into(), "Edit1".into())
    );
    assert_eq!(d.selected(&app), [copy]);
    // Go to Target closes for the IDE to select the control.
    let edit1 = find(&app, root, "Edit1");
    let first = find(&app, root, "BindEdit1Text");
    d.select(&mut app, &[first]);
    app.click(d.goto);
    app.process_messages();
    assert_eq!(*d.result.borrow(), Some(ManagerResult::GoToTarget(edit1)));
    assert_eq!(app.modal_result(d.form), Some(ModalResult::Ok));
    app.destroy(d.form);
    let _ = l2;
}

#[test]
fn the_layout_is_kept_beside_the_project_and_moved_boxes_stay() {
    final_forge::register_languages();
    let (app, root, _surface) = setup();
    let dir = std::env::temp_dir().join(format!("ccl_bindings_layout_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let form = dir.join("src").join("main_form.rfm");
    let path = bd::layout_path(Some(&dir), Some(&form)).unwrap();
    assert_eq!(
        path,
        dir.join(".forge").join("bindings").join("main_form.json")
    );
    assert_eq!(
        bd::layout_path(None, Some(&form)).unwrap(),
        dir.join("src")
            .join(".forge")
            .join("bindings")
            .join("main_form.json")
    );
    assert!(
        bd::layout_path(Some(&dir), None).is_none(),
        "a form never saved keeps its layout in memory"
    );
    let mut l = BindingsLayout::new("Form1");
    l.positions.insert("Edit1".into(), (640, 480));
    l.show("CheckBox1", true);
    l.zoom = 1.25;
    l.save(&path).unwrap();
    let back = BindingsLayout::load(&path).unwrap();
    assert_eq!(back, l);
    // The moved box is where it was put; the others are laid out below.
    let s = scene(&app, root, &back);
    let edit = &s.nodes[s.index_of("Edit1").unwrap()];
    assert_eq!(edit.pos, Point::new(640, 480));
    assert!(
        s.nodes
            .iter()
            .filter(|n| n.key != "Edit1")
            .all(|n| n.pos.y > 480 + edit.size.cy),
        "new boxes go below the placed ones"
    );
    // A rename follows.
    let mut r = back.clone();
    r.rename("Edit1", "NameEdit");
    assert_eq!(r.positions.get("NameEdit"), Some(&(640, 480)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_ide_opens_the_designer_and_follows_changes() {
    final_forge::register_languages();
    final_forge::designer::ide::features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let cmd = |app: &mut App, line: &str| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, line))
            .unwrap()
    };
    cmd(&mut app, "new Edit 16 16");
    cmd(&mut app, "new Label 16 60");
    // Bind Visually on the edit: the tab, the edit with all its members.
    let root = app[ide].design_root.unwrap();
    let edit = app.find_component(root, "Edit1").unwrap();
    let surface = app[ide].surface.unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, edit));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, final_forge::designer::ide::IdeCommand::BindVisually)
    });
    let view = app[ide]
        .bindings_tab()
        .map(|t| t.view)
        .expect("the Bindings Designer tab");
    let s = app[view].scene().clone();
    assert!(
        s.index_of("Edit1").is_some(),
        "{:?}",
        s.nodes.iter().map(|n| &n.key).collect::<Vec<_>>()
    );
    assert!(rows(&s, "Edit1").contains(&"Text".to_string()));
    // A binding made elsewhere (a text command) shows as a line.
    cmd(&mut app, "select Label1");
    cmd(&mut app, "bind Caption Edit1 Text bmOneWay");
    let s = app[view].scene().clone();
    assert_eq!(
        end_rows(&s, "BindLabel1Caption"),
        ("Edit1.Text".into(), "Label1.Caption".into())
    );
    // A line clicked selects its binding in the Object Inspector.
    let b = app.find_component(root, "BindLabel1Caption").unwrap();
    let e = s
        .edges
        .iter()
        .find(|e| e.key.as_deref() == Some("BindLabel1Caption"))
        .unwrap();
    let c = s.link_curve(e).unwrap();
    let mid = app[view].to_client(Point::new(
        ((c[0].0 + c[3].0) / 2.0) as i32,
        ((c[0].1 + c[3].1) / 2.0) as i32,
    ));
    app.with_taken_as::<DiagramView, _>(view, |app, v| {
        v.mouse_down(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: mid.x,
                y: mid.y,
            },
        );
        v.mouse_up(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: mid.x,
                y: mid.y,
            },
        );
    });
    app.process_messages();
    let grid = app[ide].inspector.unwrap();
    assert_eq!(app[grid].targets(), [b]);
    // Delete in the view removes it (one undo step; Undo brings it back).
    app.with_taken_as::<DiagramView, _>(view, |app, v| {
        v.key_down(
            app,
            &mut KeyArgs {
                key: Some(VirtualKey::DELETE),
                shift: ShiftState::default(),
            },
        )
    });
    app.process_messages();
    assert!(app.find_component(root, "BindLabel1Caption").is_none());
    assert!(app[view].scene().edges.is_empty());
    cmd(&mut app, "undo");
    let root = app[ide].design_root.unwrap();
    assert!(app.find_component(root, "BindLabel1Caption").is_some());
    assert_eq!(app[view].scene().edges.len(), 1, "undo redraws the line");
    // A box moved stays where it was put across refreshes.
    let p = app[view].scene().nodes[0].pos;
    let key = app[view].scene().nodes[0].key.clone();
    let start = app[view].to_client(Point::new(p.x + 20, p.y + 8));
    app.with_taken_as::<DiagramView, _>(view, |app, v| {
        v.mouse_down(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: start.x,
                y: start.y,
            },
        );
        v.mouse_move(
            app,
            &mut MouseMoveArgs {
                shift: ShiftState::default(),
                x: start.x + 60,
                y: start.y + 40,
            },
        );
        v.mouse_move(
            app,
            &mut MouseMoveArgs {
                shift: ShiftState::default(),
                x: start.x + 120,
                y: start.y + 80,
            },
        );
        v.mouse_up(
            app,
            &mut MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: start.x + 120,
                y: start.y + 80,
            },
        );
    });
    app.process_messages();
    let moved = app[ide]
        .bindings_tab()
        .unwrap()
        .layout
        .positions
        .get(&key)
        .copied()
        .expect("remembered");
    app.with_taken_as::<Ide, _>(ide, |app, i| i.refresh(app));
    let s = app[view].scene().clone();
    assert_eq!(
        s.nodes[s.index_of(&key).unwrap()].pos,
        Point::new(moved.0, moved.1)
    );
    let z = app[view].zoom();
    assert!(
        (moved.0 - p.x - (120.0 / z) as i32).abs() <= 8,
        "{p:?} -> {moved:?} at {z}"
    );
}

#[test]
#[should_panic(expected = "checked in a modal dialog")]
fn a_test_failing_under_the_bind_dialog_ends_instead_of_hanging() {
    final_forge::register_languages();
    // A form with bindings loaded in the designer, the Bind dialog shown
    // modally, and an assertion that fails while it waits: the panic
    // reaches the test (it used to be swallowed by the modal loop, which
    // then waited for ever).
    let (mut app, root, surface) = setup();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let d2 = done.clone();
    std::thread::spawn(move || {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(60) {
            if d2.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("a_test_failing_under_the_bind_dialog: hung");
        std::process::exit(99);
    });
    struct Done(std::sync::Arc<std::sync::atomic::AtomicBool>);
    impl Drop for Done {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::Release);
        }
    }
    let _done = Done(done);
    app.on_idle.add(|_, _| {
        let value = 1;
        assert_eq!(value, 2, "checked in a modal dialog");
    });
    let edit = find(&app, root, "Edit1");
    let _ = bindings::run_bind_dialog(&mut app, surface.id(), root, edit, "Hint");
    let _ = BindSpec::default();
}

/// Pictures of the designer and the manager at 192 DPI (a 200 % screen),
/// drawn by GDI into a bitmap as a window would show them:
/// `BINDINGS_SHOTS=<folder> cargo test -p final-forge --test suite
/// bindings_pictures -- --ignored`.
#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG pictures to BINDINGS_SHOTS"]
fn bindings_pictures() {
    final_forge::register_languages();
    use final_forge::designer::uml::links::LinkPaint;
    use final_forge::designer::uml::view::{colors, paint_scene_ex};
    let dir = std::env::var("BINDINGS_SHOTS").expect("set BINDINGS_SHOTS=<folder>");
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut app, root, surface) = setup();
    let mut layout = BindingsLayout::new("Form1");
    layout.show("CheckBox1", false);
    let check = find(&app, root, "CheckBox1");
    let people = find(&app, root, "PeopleSource");
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.link_members(app, people, "member", check, "Checked")
    })
    .unwrap()
    .unwrap();
    let s = scene(&app, root, &layout);
    let b = s.bounds();
    let (w, h) = (b.width() + 64, b.height() + 64);
    let sel = s
        .edges
        .iter()
        .position(|e| e.key.as_deref() == Some("BindEdit1Text"));
    let hov = s
        .edges
        .iter()
        .position(|e| e.key.as_deref() == Some("BindListBox1Items"));
    let edit = s.index_of("Edit1").unwrap();
    for (name, extra, hover) in [
        (
            "bindings_designer_192.png",
            LinkPaint {
                selected_edge: sel,
                hover_edge: hov,
                ..Default::default()
            },
            Some((edit, Some((0, 0)))),
        ),
        (
            "bindings_designer_plain_192.png",
            LinkPaint::default(),
            None,
        ),
    ] {
        let png = final_forge::designer::uml::export::render_png(w, h, Some(192), |c| {
            c.fill_rect(Rect::new(0, 0, w, h), colors::BACK);
            paint_scene_ex(
                c,
                &s,
                1.0,
                Point::new(b.left - 32, b.top - 32),
                &[],
                hover,
                Rect::new(0, 0, w, h),
                &extra,
            );
        })
        .unwrap();
        std::fs::write(dir.join(name), png).unwrap();
    }
    // A line being dragged from a field, snapped to a row; rows that cannot
    // take it dimmed.
    let from = {
        let i = s.index_of("PeopleSource").unwrap();
        let (c, r) = s.nodes[i].port_row("age").unwrap();
        (i, c, r)
    };
    let to = {
        let i = s.index_of("CheckBox1").unwrap();
        (i, 0, 0)
    };
    let valid = |t: (usize, usize, usize)| bd::link_filter(&s, from, t);
    let cur = Point::new(s.nodes[to.0].pos.x + 20, s.nodes[to.0].row_y(0, 0));
    let extra = LinkPaint {
        drag: Some((from, cur, Some(to))),
        valid: Some(&valid),
        ..Default::default()
    };
    let png = final_forge::designer::uml::export::render_png(w, h, Some(192), |c| {
        c.fill_rect(Rect::new(0, 0, w, h), colors::BACK);
        paint_scene_ex(
            c,
            &s,
            1.0,
            Point::new(b.left - 32, b.top - 32),
            &[],
            Some((to.0, Some((0, 0)))),
            Rect::new(0, 0, w, h),
            &extra,
        );
    })
    .unwrap();
    std::fs::write(dir.join("bindings_drag_192.png"), png).unwrap();
    // The manager's list.
    let host = app.create_form::<Form>();
    let l = app.create_control::<bm::BindingsList>(Some(host.id()), host.id());
    let all = bm::items(&app, root);
    let rows = bm::rows(&all, GroupBy::Source, "", &[]);
    let sel: Vec<ComponentId> = all
        .iter()
        .filter(|i| i.name == "BindLabel2Caption")
        .map(|i| i.binding)
        .collect();
    app.with_taken_as::<bm::BindingsList, _>(l, |_, l| {
        l.ctl.set_bounds(0, 0, 820, 260);
        l.set_rows(rows);
        l.select(&sel);
    });
    let png = final_forge::designer::uml::export::render_png(820, 260, Some(192), |c| {
        app.get::<bm::BindingsList>(l).unwrap().paint(
            c,
            &ccl::controls::PaintInfo {
                color: Color::WINDOW,
                font: Font::default(),
                enabled: true,
                focused: true,
                client: Rect::new(0, 0, 820, 260),
            },
        );
    })
    .unwrap();
    std::fs::write(dir.join("bindings_manager_192.png"), png).unwrap();
}

/// The designer and the manager in real windows, off the screen, captured
/// with PrintWindow (client area only: no title bar, so no other window's
/// text can reach the picture) at the screen's DPI:
/// `BINDINGS_SHOTS=<folder> cargo test -p final-forge --test suite
/// bindings_window_pictures -- --ignored`.
#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG pictures to BINDINGS_SHOTS"]
fn bindings_window_pictures() {
    final_forge::register_languages();
    use ccl::widgetsets::win32::ffi::*;
    #[link(name = "user32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn PrintWindow(hwnd: HWND, hdc: HDC, flags: u32) -> i32;
        fn FindWindowW(class: *const u16, title: *const u16) -> HWND;
    }
    let dir = std::env::var("BINDINGS_SHOTS").expect("set BINDINGS_SHOTS=<folder>");
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The scene and the list come from a form loaded in the designer.
    let (data, root, _surface) = setup();
    let mut layout = BindingsLayout::new("Form1");
    layout.show("CheckBox1", false);
    let s = scene(&data, root, &layout);
    let all = bm::items(&data, root);
    let rows = bm::rows(&all, GroupBy::Source, "", &[]);
    let sel: Vec<ComponentId> = all
        .iter()
        .filter(|i| i.name == "BindEdit1Text")
        .map(|i| i.binding)
        .collect();
    let mut app = App::new(Box::new(ccl::widgetsets::win32::Win32Widgetset::new()));
    let f = app.create_form::<Form>();
    app[f].form.set_caption("Bindings Designer");
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(-30000, -30000, 1100, 640);
    let v = app.create_control::<DiagramView>(Some(f.id()), f.id());
    app.with_taken_as::<DiagramView, _>(v, |_, v| {
        v.ctl.set_align(Align::Client);
        v.links = true;
        v.set_scene(s.clone(), &[]);
    });
    let g = app.create_form::<Form>();
    app[g].form.set_caption("Bindings Manager");
    app.control_mut(g)
        .unwrap()
        .ctl_mut()
        .set_bounds(-30000, -29000, 860, 300);
    let l = app.create_control::<bm::BindingsList>(Some(g.id()), g.id());
    app.with_taken_as::<bm::BindingsList, _>(l, |_, l| {
        l.ctl.set_align(Align::Client);
        l.set_rows(rows);
        l.select(&sel);
    });
    app.show_form(f);
    app.show_form(g);
    app.pump(3);
    app.with_taken_as::<DiagramView, _>(v, |_, v| {
        v.fit_within(0.5);
        v.select_edge_key(Some("BindEdit1Text"));
    });
    app.pump(3);
    for (title, name) in [
        ("Bindings Designer", "window_designer.png"),
        ("Bindings Manager", "window_manager.png"),
    ] {
        let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) } as usize;
        assert!(hwnd != 0, "no window {title}");
        // Printed from another thread while this one answers the window's
        // messages (PrintWindow sends it WM_PRINT).
        let dir2 = dir.clone();
        let worker = std::thread::spawn(move || unsafe {
            let hwnd = hwnd as HWND;
            let dir = dir2;
            // The whole window is printed, then only its client area is
            // kept: the title bar's pixels never reach the file.
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc);
            let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
            let mut wr = RECT::default();
            GetWindowRect(hwnd, &mut wr);
            let mut org = POINT { x: 0, y: 0 };
            ClientToScreen(hwnd, &mut org);
            let (ox, oy) = (org.x - wr.left, org.y - wr.top);
            let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            let info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let old = SelectObject(dc, bmp);
            // PW_RENDERFULLCONTENT.
            PrintWindow(hwnd, dc, 2);
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let mut rgba = Vec::with_capacity((cw * ch * 4) as usize);
            for y in oy..oy + ch {
                for x in ox..ox + cw {
                    let p = px[(y * w + x) as usize];
                    rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
                }
            }
            let (w, h) = (cw, ch);
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            let mut out = Vec::new();
            {
                let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header().unwrap().write_image_data(&rgba).unwrap();
            }
            std::fs::write(dir.join(name), out).unwrap();
        });
        while !worker.is_finished() {
            app.process_messages();
            std::thread::sleep(Duration::from_millis(5));
        }
        worker.join().unwrap();
    }
    app.destroy(f);
    app.destroy(g);
    app.pump(1);
}

#[test]
fn common_properties_filter_focus_and_folding_keep_the_diagram_small() {
    final_forge::register_languages();
    let (app, root, _surface) = setup();
    let rows_of = |l: &BindingsLayout, k: &str| rows(&scene(&app, root, l), k);
    // "Bind Visually": the common properties, not every member.
    let mut l = BindingsLayout::new("Form1");
    l.show_common("CheckBox1");
    let r = rows_of(&l, "CheckBox1");
    assert!(
        r.contains(&"Checked".to_string()) && !r.contains(&"Hint".to_string()),
        "{r:?}"
    );
    assert!(r.last().unwrap().contains("more"), "{r:?}");
    // The "more" row cycles: common, every member, linked only.
    l.cycle_members("CheckBox1");
    assert!(rows_of(&l, "CheckBox1").len() > r.len());
    l.cycle_members("CheckBox1");
    assert!(!l.is_expanded("CheckBox1") && !l.is_common("CheckBox1"));
    // The file keeps working: new fields default, old files load.
    let old: BindingsLayout =
        serde_json::from_str("{\"version\":1,\"form\":\"Form1\",\"shown\":[\"Edit1\"]}").unwrap();
    assert!(old.common.is_empty() && old.collapsed.is_empty());
    // Type-to-filter: components with a matching member show, with just it.
    let mut f = BindingsLayout::new("Form1");
    f.filter = "checked".into();
    let s = scene(&app, root, &f);
    assert!(
        s.index_of("CheckBox1").is_some() && s.index_of("Label1").is_none(),
        "{:?}",
        s.nodes.iter().map(|n| &n.key).collect::<Vec<_>>()
    );
    // Only bound: no unbound component, no unbound field row.
    let mut b = BindingsLayout::new("Form1");
    b.show("CheckBox1", false);
    b.bound_only = true;
    let s = scene(&app, root, &b);
    assert!(s.index_of("CheckBox1").is_none());
    assert!(!rows(&s, "PeopleSource").contains(&"member".to_string()));
    // Focus: the component and what it is bound to.
    let mut fo = BindingsLayout::new("Form1");
    fo.focus = Some("Edit1".into());
    let s = scene(&app, root, &fo);
    let keys: Vec<&str> = s.nodes.iter().map(|n| n.key.as_str()).collect();
    assert!(
        keys.contains(&"Edit1")
            && keys.contains(&"PeopleSource")
            && keys.contains(&"Label1")
            && !keys.contains(&"ListBox1"),
        "{keys:?}"
    );
    // A folded box has a header only; its lines attach to the header.
    let mut c = BindingsLayout::new("Form1");
    c.collapsed.push("Edit1".into());
    let s = scene(&app, root, &c);
    let e = &s.nodes[s.index_of("Edit1").unwrap()];
    assert!(e.compartments.is_empty());
    assert!(
        s.edges
            .iter()
            .any(|x| s.nodes[x.to].key == "Edit1" && x.to_row.is_none())
    );
    c.toggle_collapsed("Edit1", true);
    assert!(!c.is_collapsed("Edit1", true) && !c.is_collapsed("Edit1", false));
}

#[test]
fn the_lists_narrow_to_what_fits_and_folded_boxes_still_have_lines() {
    final_forge::register_languages();
    let (app, root, _surface) = setup();
    // Sources: the data source's fields; a component offers what it holds,
    // not its Enabled / ReadOnly.
    let all = bd::list_members(&app, root, bd::Side::Sources, &bd::ListQuery::default());
    assert!(
        all.iter()
            .any(|m| m.comp == "PeopleSource" && m.port == "age"),
        "{all:?}"
    );
    assert!(all.iter().any(|m| m.comp == "Edit1" && m.port == "Text"));
    assert!(
        !all.iter()
            .any(|m| m.comp == "Edit1" && m.port == "ReadOnly")
    );
    assert!(
        !all.iter().any(|m| m.comp == "People"),
        "the dataset hides behind its data source"
    );
    // A number picked: only targets that take it without a converter.
    let q = bd::ListQuery {
        partner: Some(("PeopleSource".into(), "age".into())),
        compatible: true,
        ..Default::default()
    };
    let t = bd::list_members(&app, root, bd::Side::Targets, &q);
    assert!(
        t.iter().any(|m| m.comp == "Label1" && m.port == "Caption"),
        "text takes anything"
    );
    assert!(
        !t.iter()
            .any(|m| m.comp == "CheckBox1" && m.port == "Checked"),
        "a yes/no does not take a number"
    );
    // Without the type filter it does; a data source is never a target.
    let q = bd::ListQuery {
        compatible: false,
        ..q
    };
    let t = bd::list_members(&app, root, bd::Side::Targets, &q);
    assert!(
        t.iter()
            .any(|m| m.comp == "CheckBox1" && m.port == "Checked")
            && !t.iter().any(|m| m.comp == "PeopleSource")
    );
    // The other way: a picked target narrows the sources.
    let q = bd::ListQuery {
        partner: Some(("CheckBox1".into(), "Checked".into())),
        compatible: true,
        ..Default::default()
    };
    let s = bd::list_members(&app, root, bd::Side::Sources, &q);
    assert!(
        s.iter()
            .any(|m| m.comp == "PeopleSource" && m.port == "member")
            && !s
                .iter()
                .any(|m| m.comp == "PeopleSource" && m.port == "age"),
        "{s:?}"
    );
    // A search reaches every property, and marks the bound ones.
    let q = bd::ListQuery {
        search: "edit1 readonly".into(),
        ..Default::default()
    };
    let t = bd::list_members(&app, root, bd::Side::Targets, &q);
    assert_eq!(t.len(), 1, "{t:?}");
    let q = bd::ListQuery {
        search: "edit1.text".into(),
        ..Default::default()
    };
    assert!(bd::list_members(&app, root, bd::Side::Targets, &q)[0].bound);
    // "Common only" is the layout's flag and keeps components to their common rows.
    let mut l = BindingsLayout::new("Form1");
    l.show("ListBox1", true);
    l.common_only = true;
    let r = rows(&scene(&app, root, &l), "ListBox1");
    assert!(
        r.contains(&"ItemIndex".to_string())
            && !r.contains(&"Hint".to_string())
            && !r.iter().any(|x| x.contains("more")),
        "{r:?}"
    );
    // Folded boxes: the lines still run from header to header.
    let mut c = BindingsLayout::new("Form1");
    c.collapsed = vec!["Edit1".into(), "Label1".into()];
    let s = scene(&app, root, &c);
    let e = s
        .edges
        .iter()
        .find(|e| s.nodes[e.from].key == "Edit1" && s.nodes[e.to].key == "Label1")
        .expect("the line");
    assert!(e.from_row.is_none() && e.to_row.is_none() && s.link_curve(e).is_some());
}

#[test]
fn badges_at_the_border_point_at_boxes_off_screen() {
    final_forge::register_languages();
    use final_forge::designer::uml::links;
    let (app, root, _surface) = setup();
    let s = scene(&app, root, &BindingsLayout::new("Form1"));
    let i = s.index_of("Edit1").unwrap();
    // A view just big enough for Edit1: its neighbors are off to the side.
    let n = &s.nodes[i];
    let view = Rect::new(0, 0, n.size.cx + 4, n.size.cy + 4);
    let scroll = Point::new(n.pos.x - 2, n.pos.y - 2);
    let m = links::markers(&s, 1.0, scroll, view);
    assert!(!m.is_empty());
    for b in &m {
        assert!(
            b.rect.left >= view.left
                && b.rect.right <= view.right + 1
                && b.rect.top >= view.top
                && b.rect.bottom <= view.bottom,
            "{b:?} in {view:?}"
        );
        assert_ne!(b.node, i);
        let at = Point::new(
            (b.rect.left + b.rect.right) / 2,
            (b.rect.top + b.rect.bottom) / 2,
        );
        assert!(links::marker_at(&s, 1.0, scroll, view, at).is_some());
    }
    let keys: Vec<&str> = m.iter().map(|b| s.nodes[b.node].key.as_str()).collect();
    assert!(
        keys.contains(&"PeopleSource") && keys.contains(&"Label1"),
        "{keys:?}"
    );
    // With everything in view there is no badge.
    let b = s.bounds();
    assert!(
        links::markers(
            &s,
            1.0,
            Point::new(b.left - 10, b.top - 10),
            Rect::new(0, 0, b.width() + 40, b.height() + 40)
        )
        .is_empty()
    );
}

#[test]
fn a_box_shows_collapsed_key_or_all_properties_and_the_choice_is_kept() {
    final_forge::register_languages();
    use final_forge::designer::binding_designer::BoxState;
    use final_forge::designer::uml::links;
    let (app, root, _surface) = setup();
    let mut l = BindingsLayout::new("Form1");
    l.show("CheckBox1", false);
    let state_of = |l: &BindingsLayout, k: &str| {
        let s = scene(&app, root, l);
        links::box_state_of(&s.nodes[s.index_of(k).unwrap()])
    };
    // Collapsed: the header only; key: the key properties (the library's
    // for a CheckBox), not the rest; all: much more, but never past the cap.
    l.set_state("CheckBox1", BoxState::Collapsed);
    let s = scene(&app, root, &l);
    assert!(
        s.nodes[s.index_of("CheckBox1").unwrap()]
            .compartments
            .is_empty()
    );
    assert_eq!(state_of(&l, "CheckBox1"), Some(0));
    l.set_state("CheckBox1", BoxState::Key);
    let key = rows(&scene(&app, root, &l), "CheckBox1");
    assert!(
        key.contains(&"Checked".to_string())
            && key.contains(&"Caption".to_string())
            && !key.contains(&"Hint".to_string()),
        "{key:?}"
    );
    assert_eq!(state_of(&l, "CheckBox1"), Some(1));
    l.set_state("CheckBox1", BoxState::All);
    let all = rows(&scene(&app, root, &l), "CheckBox1");
    assert!(
        all.len() > key.len() && all.contains(&"Hint".to_string())
            || all.iter().any(|r| r.contains("more rows")),
        "{all:?}"
    );
    assert!(
        all.len() <= bd::DEFAULT_ROW_CAP + 2,
        "never longer than the cap and its row: {}",
        all.len()
    );
    assert_eq!(state_of(&l, "CheckBox1"), Some(2));
    // "+k more rows" shows the rest in place, and cuts it again.
    let cut = all.iter().any(|r| r.contains("more rows"));
    l.toggle_uncapped("CheckBox1");
    let open = rows(&scene(&app, root, &l), "CheckBox1");
    if cut {
        assert!(
            open.len() > all.len() && open.last().unwrap().contains("show fewer"),
            "{} vs {}",
            open.len(),
            all.len()
        );
    }
    l.toggle_uncapped("CheckBox1");
    assert_eq!(rows(&scene(&app, root, &l), "CheckBox1"), all);
    // A bound row stays whatever the cap: Edit1.Text is bound.
    l.row_cap = 8;
    l.set_state("Edit1", BoxState::All);
    assert!(rows(&scene(&app, root, &l), "Edit1").contains(&"Text".to_string()));
    // Pinning a property makes it a key one for the class; unpinning removes it.
    l.set_state("CheckBox1", BoxState::Key);
    let lib = bd::key_names(&app, find(&app, root, "CheckBox1"), "CheckBox");
    assert!(lib.contains(&"Checked".to_string()), "{lib:?}");
    l.set_key("CheckBox", "Hint", true, &lib);
    assert!(rows(&scene(&app, root, &l), "CheckBox1").contains(&"Hint".to_string()));
    l.set_key("CheckBox", "Caption", false, &lib);
    assert!(!rows(&scene(&app, root, &l), "CheckBox1").contains(&"Caption".to_string()));
    // The states and the pins are in the file.
    let dir = std::env::temp_dir().join(format!("bind3-states-{}", std::process::id()));
    let path = dir.join("Form1.json");
    l.save(&path).unwrap();
    let back = BindingsLayout::load(&path).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(back.explicit_state("CheckBox1"), Some(BoxState::Key));
    assert_eq!(back.explicit_state("Edit1"), Some(BoxState::All));
    assert_eq!(
        rows(&scene(&app, root, &back), "CheckBox1"),
        rows(&scene(&app, root, &l), "CheckBox1")
    );
}

#[test]
fn the_library_declares_key_properties_the_designer_uses() {
    final_forge::register_languages();
    let (app, root, _surface) = setup();
    for (comp, class, first) in [
        ("Edit1", "Edit", "Text"),
        ("Label1", "Label", "Caption"),
        ("CheckBox1", "CheckBox", "Checked"),
        ("ListBox1", "ListBox", "Items"),
        ("PeopleSource", "DataSource", "DataSet"),
    ] {
        let id = find(&app, root, comp);
        let keys = app.get_dyn(id).unwrap().key_properties();
        assert_eq!(
            keys.first().map(String::as_str),
            Some(first),
            "{class}: {keys:?}"
        );
        assert!(bd::has_library_keys(&app, id));
        assert_eq!(bd::key_names(&app, id, class), keys);
    }
    // A class the library knows nothing about falls back to the table.
    assert!(!bd::common_props("NoSuchClass").is_empty());
}

#[test]
fn clicking_a_header_pill_changes_the_state_and_drags_from_structure_add_boxes() {
    final_forge::register_languages();
    use ccl::comctrls::{NodeId, TabDragPhase, TreeItemDragArgs};
    use final_forge::designer::binding_designer::BoxState;
    use final_forge::designer::uml::links;
    final_forge::designer::ide::features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    let cmd = |app: &mut App, line: &str| {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, line))
            .unwrap()
    };
    for line in [
        "new Edit 16 16",
        "new Label 16 60",
        "new Button 16 100",
        "new CheckBox 16 140",
        "new ListBox 200 16",
    ] {
        cmd(&mut app, line);
    }
    let root = app[ide].design_root.unwrap();
    let edit = app.find_component(root, "Edit1").unwrap();
    let surface = app[ide].surface.unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, edit));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, final_forge::designer::ide::IdeCommand::BindVisually)
    });
    let view = app[ide]
        .bindings_tab()
        .map(|t| t.view)
        .expect("the Bindings Designer tab");
    assert!(
        app[view].scene().index_of("Edit1").is_some()
            && app[view].scene().index_of("Label1").is_none()
    );

    // A click on the header's key pill... the box is in the key state; the all pill opens it.
    let click = |app: &mut App, p: Point| {
        app.with_taken_as::<DiagramView, _>(view, |app, v| {
            v.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: p.x,
                    y: p.y,
                },
            );
            v.mouse_up(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: p.x,
                    y: p.y,
                },
            );
        });
        app.process_messages();
    };
    let pill = |app: &App, key: &str, k: usize| {
        let s = app[view].scene();
        let r = links::pill_rects(&s.nodes[s.index_of(key).unwrap()]).unwrap()[k];
        app[view].to_client(Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2))
    };
    let rows_now = |app: &App, key: &str| rows(app[view].scene(), key);
    let before = rows_now(&app, "Edit1");
    let p = pill(&app, "Edit1", 2);
    click(&mut app, p);
    assert_eq!(
        app[ide]
            .bindings_tab()
            .unwrap()
            .layout
            .explicit_state("Edit1"),
        Some(BoxState::All)
    );
    assert!(rows_now(&app, "Edit1").len() > before.len());
    let p = pill(&app, "Edit1", 0);
    click(&mut app, p);
    assert!(
        app[view].scene().nodes[app[view].scene().index_of("Edit1").unwrap()]
            .compartments
            .is_empty(),
        "collapsed: the header only"
    );
    // The current pill again goes on to the next state: collapsed -> key.
    let p = pill(&app, "Edit1", 0);
    click(&mut app, p);
    assert_eq!(
        app[ide]
            .bindings_tab()
            .unwrap()
            .layout
            .explicit_state("Edit1"),
        Some(BoxState::Key)
    );
    // Apply to all boxes.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.bindings_set_state(app, &["Edit1".to_string()], BoxState::All)
    });
    assert_eq!(
        links::box_state_of(&app[view].scene().nodes[app[view].scene().index_of("Edit1").unwrap()]),
        Some(2)
    );

    // Drag Label1 and Button1 (a multiple selection) out of the Structure view onto the diagram.
    let st = app[ide].structure.unwrap();
    let node_of = |app: &App, name: &str| -> NodeId {
        let t = &app[st];
        t.items
            .iter_depth_first()
            .map(|(n, _)| n)
            .find(|n| {
                t.items
                    .get(*n)
                    .is_some_and(|x| x.text.starts_with(&format!("{name}:")))
            })
            .unwrap_or_else(|| panic!("no {name} in Structure"))
    };
    let (n_label, n_button) = (node_of(&app, "Label1"), node_of(&app, "Button1"));
    app[st].select_nodes(&[n_label, n_button]);
    let origin = app.client_to_form(view.id(), Point::new(0, 0));
    let over = Point::new(origin.x + 260, origin.y + 180);
    let drag = |app: &mut App, phase: TabDragPhase, node: NodeId, pos: Point| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.structure_item_drag(
                app,
                &TreeItemDragArgs {
                    phase,
                    node,
                    pos,
                    allow: true,
                },
            )
        });
    };
    drag(&mut app, TabDragPhase::Begin, n_label, over);
    drag(&mut app, TabDragPhase::Move, n_label, over);
    let ghosts = app[view].drop_ghosts().to_vec();
    assert_eq!(ghosts.len(), 2, "one outline per component: {ghosts:?}");
    assert!(ghosts.iter().any(|g| g.1 == "Label1") && ghosts.iter().any(|g| g.1 == "Button1"));
    let at = app[view].to_diagram(Point::new(260, 180));
    assert_eq!(
        (ghosts[0].0.left, ghosts[0].0.top),
        (at.x, at.y),
        "the first outline is under the pointer"
    );
    // Off the diagram (over the Structure view itself) the outlines go and a drop adds nothing.
    drag(&mut app, TabDragPhase::Move, n_label, Point::new(5, 5));
    assert!(app[view].drop_ghosts().is_empty());
    drag(&mut app, TabDragPhase::Drop, n_label, Point::new(5, 5));
    assert!(
        app[view].scene().index_of("Label1").is_none(),
        "a drop elsewhere does nothing"
    );
    // The real drop.
    drag(&mut app, TabDragPhase::Begin, n_label, over);
    drag(&mut app, TabDragPhase::Move, n_label, over);
    drag(&mut app, TabDragPhase::Drop, n_label, over);
    let s = app[view].scene().clone();
    let (l, b) = (
        &s.nodes[s.index_of("Label1").expect("Label1 dropped")],
        &s.nodes[s.index_of("Button1").expect("Button1 dropped")],
    );
    assert_eq!(
        (l.pos.x, l.pos.y),
        (at.x, at.y),
        "the first box lands at the drop point"
    );
    assert!(
        b.pos.x >= l.pos.x + l.size.cx || b.pos.y >= l.pos.y + l.size.cy,
        "laid out beside it: {:?} {:?}",
        l.pos,
        b.pos
    );
    assert_eq!(links::box_state_of(l), Some(1), "added in the key state");
    assert!(app[view].drop_ghosts().is_empty());
    assert_eq!(app[view].selected_keys().len(), 2);
    // A box dropped again is only selected, not added twice.
    let count = app[view].scene().nodes.len();
    app[st].select_nodes(&[n_label]);
    drag(&mut app, TabDragPhase::Begin, n_label, over);
    drag(&mut app, TabDragPhase::Drop, n_label, over);
    assert_eq!(app[view].scene().nodes.len(), count);
    assert_eq!(app[view].selected_keys(), vec!["Label1".to_string()]);
    // The places and states are in the layout, to be saved and reopened.
    let lay = &app[ide].bindings_tab().unwrap().layout;
    assert_eq!(lay.positions.get("Label1"), Some(&(at.x, at.y)));
    assert_eq!(lay.explicit_state("Label1"), Some(BoxState::Key));
    assert_eq!(lay.explicit_state("Edit1"), Some(BoxState::All));
    // A drag that is only the Structure's own (no Bindings tab drag in flight) does nothing harmful.
    drag(&mut app, TabDragPhase::Move, n_label, over);
    drag(&mut app, TabDragPhase::Cancel, n_label, over);
    assert!(app[view].drop_ghosts().is_empty());
}

/// The tip of a header pill shows when the pointer comes to rest on it, also after the pointer rested
/// elsewhere on the same diagram (where no tip is due) and moved on: the answer given for one place
/// in a canvas is not kept for the whole canvas.
#[test]
fn a_header_pill_shows_its_tip_after_the_pointer_rested_elsewhere_on_the_diagram() {
    final_forge::register_languages();
    use final_forge::designer::uml::links;
    final_forge::designer::ide::features::set_extra_features(None);
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, "new Edit 16 16"))
        .unwrap();
    let root = app[ide].design_root.unwrap();
    let edit = app.find_component(root, "Edit1").unwrap();
    let surface = app[ide].surface.unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, edit));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, final_forge::designer::ide::IdeCommand::BindVisually)
    });
    let view = app[ide]
        .bindings_tab()
        .map(|t| t.view)
        .expect("the Bindings Designer tab");
    app.sync();
    app.screen.hint_pause = std::time::Duration::ZERO;
    let form_point = |app: &App, p: Point| app.client_to_form(view.id(), p);
    // Resting on empty canvas: nothing to say.
    app.mouse_move(
        ide.id(),
        ShiftState::empty(),
        form_point(&app, Point::new(600, 400)),
    );
    app.idle();
    assert_eq!(app.current_hint(), None, "nothing under the pointer");
    // On to the pill of the box: its tip.
    let s = app[view].scene().clone();
    let r = links::pill_rects(&s.nodes[s.index_of("Edit1").unwrap()]).unwrap()[0];
    let on_pill = app[view].to_client(Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2));
    app.mouse_move(ide.id(), ShiftState::empty(), form_point(&app, on_pill));
    app.idle();
    let tip = app.current_hint().map(str::to_string);
    assert!(
        tip.as_deref().is_some_and(|t| !t.is_empty()),
        "the pill's tip shows: {tip:?}"
    );
}
