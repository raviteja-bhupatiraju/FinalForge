//! Golden tests of the legacy layout (phase 0 of docs/layout-managers-design.md).
//!
//! Each scenario is a form in `.rfm` text.  It is loaded in the headless
//! widgetset, resized through a fixed sequence of sizes and, after each size,
//! every control's arranged rectangle is dumped as plain text.  The dumps are
//! compared with `tests/data/layout_golden/<scenario>.txt`.  They must pass
//! before and after every change to the layout engine; regenerate them only
//! on purpose, with `UPDATE_GOLDEN=1`.

use ccl::prelude::*;

const SIZES: &[(i32, i32)] = &[(0, 0), (640, 480), (320, 240), (1024, 768), (640, 480)];

fn dump_tree(app: &App, id: ComponentId, depth: usize, out: &mut String) {
    let Some(c) = app.control(id) else { return };
    let b = c.ctl().bounds();
    let hidden = if c.ctl().visible() { "" } else { " hidden" };
    out.push_str(&format!(
        "{}{} {} {} {} {}{}\n",
        "  ".repeat(depth),
        c.base().name(),
        b.left,
        b.top,
        b.width(),
        b.height(),
        hidden
    ));
    for k in c.ctl().children().to_vec() {
        dump_tree(app, k, depth + 1, out);
    }
}

/// Loads `rfm`, lays it out at each size of `SIZES` (`(0, 0)`: as designed)
/// and returns the dump of every step.
fn run(rfm: &str) -> String {
    let mut app = App::headless();
    // The extension properties are installed, so the stream shows whether
    // they add anything to a form that does not use them.
    ccl::ctlext::install();
    let f = ccl::rfm::load(&mut app, rfm)
        .expect("scenario loads")
        .root
        .expect("root");
    app.show_form(f);
    app.pump(2);
    let mut out = String::new();
    for &(w, h) in SIZES {
        if w > 0 {
            app.control_mut(f).unwrap().ctl_mut().set_size(w, h);
            app.pump(2);
        }
        let b = app.control(f).unwrap().ctl().bounds();
        let c = app.control(f).unwrap().client_rect();
        out.push_str(&format!(
            "== form {}x{} client {}x{} ==\n",
            b.width(),
            b.height(),
            c.width(),
            c.height()
        ));
        for k in app.control(f).unwrap().ctl().children().to_vec() {
            dump_tree(&app, k, 0, &mut out);
        }
    }
    out.push_str("== stream ==\n");
    out.push_str(&ccl::rfm::write(&app, f));
    out
}

fn check(name: &str, rfm: &str) {
    let got = run(rfm);
    // The same scenario in a second application gives the same rectangles.
    assert_eq!(got, run(rfm), "{name}: layout is not deterministic");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/layout_golden")
        .join(format!("{name}.txt"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "missing golden file {} (run with UPDATE_GOLDEN=1)",
            path.display()
        )
    });
    let want = want.replace("\r\n", "\n");
    if want != got {
        let diff: Vec<String> = want
            .lines()
            .zip(got.lines())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .take(8)
            .map(|(i, (a, b))| format!("  line {}: want `{a}` got `{b}`", i + 1))
            .collect();
        panic!(
            "{name}: layout differs from {}\n{}\n(line counts: want {}, got {})",
            path.display(),
            diff.join("\n"),
            want.lines().count(),
            got.lines().count()
        );
    }
}

/// A top-level leaf panel (no bevel, so no client inset); `extra` holds
/// property lines indented by four spaces.
fn leaf(name: &str, extra: &str) -> String {
    format!("  object {name}: Panel\n    BevelOuter = bvNone\n{extra}  end\n")
}

fn form(body: &str) -> String {
    format!("object F: Form\n  ClientWidth = 400\n  ClientHeight = 300\n{body}end\n")
}

#[test]
fn align_every_value() {
    let mut b = String::new();
    for (name, align, geom) in [
        ("T1", "alTop", "    Height = 30\n"),
        ("T2", "alTop", "    Height = 20\n    Top = 40\n"),
        ("Bo", "alBottom", "    Height = 25\n"),
        ("L1", "alLeft", "    Width = 60\n"),
        ("R1", "alRight", "    Width = 50\n"),
        ("C", "alClient", ""),
    ] {
        b.push_str(&leaf(name, &format!("    Align = {align}\n{geom}")));
    }
    check("align_every_value", &form(&b));
}

#[test]
fn align_none_and_custom_stay_put() {
    let mut b = String::new();
    b.push_str("  object N: Panel\n    BevelOuter = bvNone\n    Left = 10\n    Top = 12\n    Width = 80\n    Height = 40\n    Align = alNone\n  end\n");
    b.push_str("  object Cu: Panel\n    BevelOuter = bvNone\n    Left = 100\n    Top = 60\n    Width = 70\n    Height = 30\n    Align = alCustom\n    Anchors = [akRight, akBottom]\n  end\n");
    check("align_none_and_custom", &form(&b));
}

#[test]
fn align_border_spacing_constraints_and_hidden() {
    let mut b = String::new();
    b.push_str("  object T: Panel\n    BevelOuter = bvNone\n    Align = alTop\n    Height = 30\n    BorderSpacing.Around = 4\n  end\n");
    b.push_str("  object H: Panel\n    BevelOuter = bvNone\n    Align = alTop\n    Height = 99\n    Visible = False\n  end\n");
    b.push_str("  object L: Panel\n    BevelOuter = bvNone\n    Align = alLeft\n    Width = 120\n    Constraints.MaxWidth = 90\n    BorderSpacing.Left = 2\n    BorderSpacing.Right = 6\n  end\n");
    b.push_str("  object Rg: Panel\n    BevelOuter = bvNone\n    Align = alRight\n    Width = 40\n    Constraints.MinWidth = 70\n  end\n");
    b.push_str("  object C: Panel\n    BevelOuter = bvNone\n    Align = alClient\n    BorderSpacing.Top = 3\n    BorderSpacing.Bottom = 5\n    Constraints.MaxHeight = 200\n  end\n");
    check("align_spacing_constraints_hidden", &form(&b));
}

#[test]
fn align_nested_with_bevel_and_border() {
    let b = "  object Outer: Panel\n    Align = alClient\n    BorderStyle = bsSingle\n    object Bar: Panel\n      BevelOuter = bvNone\n      Align = alTop\n      Height = 24\n    end\n    object Side: Panel\n      BevelOuter = bvNone\n      Align = alLeft\n      Width = 70\n    end\n    object Fill: Panel\n      BevelOuter = bvNone\n      Align = alClient\n      object Inner: Button\n        Left = 5\n        Top = 5\n        Width = 75\n        Height = 25\n        Anchors = [akRight, akBottom]\n      end\n    end\n  end\n";
    check("align_nested_bevel_border", &form(b));
}

#[test]
fn anchors_all_combinations() {
    let mut b = String::new();
    let combos: [(&str, &str); 8] = [
        ("A0", "[]"),
        ("Al", "[akLeft]"),
        ("Ar", "[akRight]"),
        ("Alr", "[akLeft, akRight]"),
        ("Atb", "[akTop, akBottom]"),
        ("Arb", "[akRight, akBottom]"),
        ("Aall", "[akLeft, akTop, akRight, akBottom]"),
        ("Ab", "[akBottom]"),
    ];
    for (i, (name, set)) in combos.iter().enumerate() {
        let (x, y) = (10 + (i as i32 % 4) * 90, 10 + (i as i32 / 4) * 120);
        b.push_str(&format!("  object {name}: Panel\n    BevelOuter = bvNone\n    Left = {x}\n    Top = {y}\n    Width = 80\n    Height = 100\n    Anchors = {set}\n  end\n"));
    }
    check("anchors_all_combinations", &form(&b));
}

#[test]
fn anchors_with_constraints_and_anchor_sides() {
    let b = "  object Lbl: Label\n    Left = 8\n    Top = 8\n    AutoSize = False\n    Width = 60\n    Height = 20\n  end\n  object Ed: Edit\n    Left = 80\n    Top = 8\n    Width = 300\n    Height = 23\n    Anchors = [akTop, akLeft, akRight]\n    Constraints.MaxWidth = 350\n    Constraints.MinWidth = 150\n    AnchorSideTop.Control = Lbl\n    AnchorSideTop.Side = asrCenter\n  end\n  object Ed2: Edit\n    Left = 8\n    Top = 60\n    Width = 380\n    Anchors = [akTop, akLeft, akRight]\n    AnchorSideTop.Control = Lbl\n    AnchorSideTop.Side = asrBottom\n    BorderSpacing.Top = 6\n  end\n  object Ok: Button\n    Left = 300\n    Top = 260\n    Width = 75\n    Height = 25\n    Anchors = [akRight, akBottom]\n    AnchorSideRight.Control = F\n    AnchorSideRight.Side = asrBottom\n    AnchorSideBottom.Control = F\n    AnchorSideBottom.Side = asrBottom\n    BorderSpacing.Right = 10\n    BorderSpacing.Bottom = 10\n  end\n  object Cancel: Button\n    Left = 210\n    Top = 260\n    Width = 75\n    Height = 25\n    Anchors = [akRight, akBottom]\n    AnchorSideRight.Control = Ok\n    AnchorSideRight.Side = asrTop\n    AnchorSideBottom.Control = Ok\n    AnchorSideBottom.Side = asrBottom\n    BorderSpacing.Right = 8\n  end\n";
    check("anchors_constraints_sides", &form(b));
}

#[test]
fn child_sizing_modes() {
    let mut b = String::new();
    for (i, (name, extra)) in [
        ("CsAnchor", "ChildSizing.Layout = cclLeftToRightThenTopToBottom\n    ChildSizing.ControlsPerLine = 3\n    ChildSizing.HorizontalSpacing = 6\n    ChildSizing.VerticalSpacing = 4\n    ChildSizing.LeftRightSpacing = 5\n    ChildSizing.TopBottomSpacing = 3\n"),
        ("CsScale", "ChildSizing.Layout = cclLeftToRightThenTopToBottom\n    ChildSizing.ControlsPerLine = 2\n    ChildSizing.EnlargeHorizontal = crsScaleChildsToParent\n    ChildSizing.EnlargeVertical = crsScaleChildsToParent\n    ChildSizing.ShrinkHorizontal = crsScaleChildsToParent\n    ChildSizing.ShrinkVertical = crsScaleChildsToParent\n    ChildSizing.HorizontalSpacing = 4\n"),
        ("CsHomog", "ChildSizing.Layout = cclTopToBottomThenLeftToRight\n    ChildSizing.ControlsPerLine = 2\n    ChildSizing.EnlargeHorizontal = crsHomogenousChildResize\n    ChildSizing.EnlargeVertical = crsHomogenousChildResize\n    ChildSizing.ShrinkHorizontal = crsHomogenousChildResize\n    ChildSizing.ShrinkVertical = crsHomogenousChildResize\n"),
        ("CsSame", "ChildSizing.Layout = cclLeftToRightThenTopToBottom\n    ChildSizing.ControlsPerLine = 3\n    ChildSizing.EnlargeHorizontal = crsSameSize\n    ChildSizing.EnlargeVertical = crsSameSize\n    ChildSizing.ShrinkHorizontal = crsSameSize\n    ChildSizing.ShrinkVertical = crsSameSize\n    ChildSizing.HorizontalSpacing = 2\n    ChildSizing.VerticalSpacing = 2\n"),
    ]
    .iter()
    .enumerate()
    {
        let top = i as i32 * 70;
        b.push_str(&format!("  object {name}: Panel\n    BevelOuter = bvNone\n    Left = 0\n    Top = {top}\n    Width = 380\n    Height = 64\n    Anchors = [akLeft, akTop, akRight]\n    {extra}"));
        for k in 0..5 {
            b.push_str(&format!("    object {name}B{k}: Panel\n      BevelOuter = bvNone\n      Width = {}\n      Height = {}\n    end\n", 30 + k * 10, 14 + (k % 3) * 6));
        }
        b.push_str("  end\n");
    }
    check("child_sizing_modes", &form(&b));
}

#[test]
fn flow_panel_styles() {
    let mut b = String::new();
    for (i, style) in [
        "fsLeftRightTopBottom",
        "fsRightLeftTopBottom",
        "fsLeftRightBottomTop",
        "fsTopBottomLeftRight",
        "fsBottomTopRightLeft",
    ]
    .iter()
    .enumerate()
    {
        let top = i as i32 * 58;
        b.push_str(&format!("  object Fl{i}: FlowPanel\n    BevelOuter = bvNone\n    Left = 0\n    Top = {top}\n    Width = 200\n    Height = 54\n    FlowStyle = {style}\n    ControlCollection = <\n      item\n        Control = Fl{i}C2\n        WrapAfter = True\n      end>\n"));
        for k in 0..5 {
            b.push_str(&format!("    object Fl{i}C{k}: Panel\n      BevelOuter = bvNone\n      Width = {}\n      Height = {}\n      BorderSpacing.Around = {}\n    end\n", 40 + k * 8, 14 + (k % 2) * 8, k % 3));
        }
        b.push_str("  end\n");
    }
    check("flow_panel", &form(&b));
}

#[test]
fn grid_panel_tracks_and_spans() {
    let b = "  object Gp: GridPanel\n    BevelOuter = bvNone\n    Align = alClient\n    ColumnCollection = <\n      item\n        SizeStyle = ssAbsolute\n        Value = 60\n      end\n      item\n        SizeStyle = ssPercent\n        Value = 30\n      end\n      item\n        SizeStyle = ssPercent\n        Value = 70\n      end>\n    RowCollection = <\n      item\n        SizeStyle = ssAuto\n      end\n      item\n        SizeStyle = ssPercent\n        Value = 100\n      end>\n    ControlCollection = <\n      item\n        Control = G1\n        Column = 0\n        Row = 0\n      end\n      item\n        Control = G2\n        Column = 1\n        Row = 0\n        ColumnSpan = 2\n      end\n      item\n        Control = G3\n        Column = 0\n        Row = 1\n        RowSpan = 1\n        ColumnSpan = 2\n      end>\n    object G1: Panel\n      BevelOuter = bvNone\n      Width = 40\n      Height = 22\n    end\n    object G2: Panel\n      BevelOuter = bvNone\n      Width = 50\n      Height = 18\n      Anchors = [akLeft, akRight]\n    end\n    object G3: Panel\n      BevelOuter = bvNone\n      Width = 30\n      Height = 30\n      Anchors = [akLeft, akTop, akRight, akBottom]\n    end\n    object G4: Panel\n      BevelOuter = bvNone\n      Width = 20\n      Height = 20\n    end\n  end\n";
    check("grid_panel", &form(b));
}

#[test]
fn stack_panel_orientations() {
    let mut b = String::new();
    for (i, (orient, pos)) in [
        ("spoVertical", "HorizontalPositioning = sphpLeft"),
        ("spoVertical", "HorizontalPositioning = sphpCenter"),
        ("spoVertical", "HorizontalPositioning = sphpFill"),
        ("spoHorizontal", "VerticalPositioning = spvpBottom"),
        ("spoHorizontal", "VerticalPositioning = spvpFill"),
    ]
    .iter()
    .enumerate()
    {
        let (x, y) = (i as i32 % 3 * 130, i as i32 / 3 * 140);
        b.push_str(&format!("  object Sp{i}: StackPanel\n    BevelOuter = bvNone\n    Left = {x}\n    Top = {y}\n    Width = 124\n    Height = 130\n    Orientation = {orient}\n    Spacing = 3\n    {pos}\n"));
        for k in 0..3 {
            b.push_str(&format!("    object Sp{i}C{k}: Panel\n      BevelOuter = bvNone\n      Width = {}\n      Height = {}\n    end\n", 30 + k * 12, 16 + k * 8));
        }
        b.push_str("  end\n");
    }
    check("stack_panel", &form(&b));
}

#[test]
fn uniform_grid_shapes() {
    let mut b = String::new();
    for (i, extra) in [
        "Columns = 2\n    FirstColumn = 1",
        "Rows = 1",
        "",
        "Columns = 3\n    Rows = 3",
    ]
    .iter()
    .enumerate()
    {
        let (x, y) = (i as i32 % 2 * 195, i as i32 / 2 * 145);
        b.push_str(&format!("  object Ug{i}: UniformGrid\n    BevelOuter = bvNone\n    Left = {x}\n    Top = {y}\n    Width = 190\n    Height = 140\n    {extra}\n"));
        for k in 0..5 {
            b.push_str(&format!(
                "    object Ug{i}C{k}: Panel\n      BevelOuter = bvNone\n    end\n"
            ));
        }
        b.push_str("  end\n");
    }
    check("uniform_grid", &form(&b));
}

#[test]
fn viewbox_scaling() {
    let mut b = String::new();
    for (i, stretch) in ["smUniform", "smFill", "smNone"].iter().enumerate() {
        let y = i as i32 * 95;
        b.push_str(&format!("  object Vb{i}: Viewbox\n    BevelOuter = bvNone\n    Left = 0\n    Top = {y}\n    Width = 200\n    Height = 90\n    Stretch = {stretch}\n    object Vb{i}P: Panel\n      BevelOuter = bvNone\n      Width = 100\n      Height = 40\n      object Vb{i}B: Button\n        Left = 10\n        Top = 10\n        Width = 40\n        Height = 20\n      end\n    end\n  end\n"));
    }
    check("viewbox", &form(&b));
}

#[test]
fn card_panel_pages() {
    let b = "  object Cp: CardPanel\n    Align = alClient\n    ActiveCard = Card2\n    object Card1: Card\n      Caption = 'One'\n      object K1: Button\n        Left = 250\n        Top = 200\n        Width = 75\n        Height = 25\n        Anchors = [akRight, akBottom]\n      end\n    end\n    object Card2: Card\n      Caption = 'Two'\n      object K2: Button\n        Left = 250\n        Top = 200\n        Width = 75\n        Height = 25\n        Anchors = [akRight, akBottom]\n      end\n      object K2b: Panel\n        BevelOuter = bvNone\n        Align = alTop\n        Height = 30\n      end\n    end\n  end\n";
    check("card_panel", &form(b));
}
