//! Screen readers on CCL-painted controls (feature `accessibility`): a form
//! with native controls (edit, button, check box) beside painted ones (a
//! toggle switch, a tab bar, a grid, a tree view, a track bar, a panel with
//! a button inside).  Run it, start Narrator (Ctrl+Win+Enter) or NVDA and
//! tab through; or dump the UI Automation tree (Accessibility Insights,
//! Inspect.exe, or PowerShell's `System.Windows.Automation`).
//!
//!   cargo run --example a11y_demo

use ccl::comctrls::{TrackBar, TreeView};
use ccl::grids::StringGrid;
use ccl::prelude::*;

fn main() {
    let mut app = App::new(ccl::widgetsets::default_widgetset(Vec::new()));
    let form = app.create_form::<Form>();
    let f = form.id();
    app[form].set_caption("Accessibility demo");
    app[form].set_bounds(200, 150, 560, 470);

    let label = app.create_control::<Label>(Some(f), f);
    app[label].set_caption("&Name:");
    app[label].ctl_mut().set_bounds(12, 14, 60, 18);
    let edit = app.create_control::<Edit>(Some(f), f);
    app[edit].ctl_mut().set_bounds(80, 10, 180, 24);
    app[edit].set_text("Ada");
    app[label].set_focus_control(Some(edit.id()));

    let ok = app.create_control::<Button>(Some(f), f);
    app[ok].set_caption("&OK");
    app[ok].ctl_mut().set_bounds(280, 10, 80, 26);

    let check = app.create_control::<CheckBox>(Some(f), f);
    app[check].set_caption("Subscribe");
    app[check].ctl_mut().set_bounds(380, 12, 120, 22);

    #[cfg(feature = "toggleswitch")]
    {
        let ts = app.create_control::<ccl::toggleswitch::ToggleSwitch>(Some(f), f);
        app[ts].ctl_mut().set_caption("Wi-Fi");
        app[ts].ctl_mut().set_bounds(12, 46, 160, 24);
    }

    #[cfg(feature = "tabbar")]
    {
        let tb = app.create_control::<ccl::tabbar::TabBar>(Some(f), f);
        app[tb].ctl_mut().set_bounds(190, 44, 340, 28);
        for s in ["General", "Advanced", "About"] {
            app[tb].add_tab(s);
        }
        app[tb].set_tab_index(0);
    }

    let grid = app.create_control::<StringGrid>(Some(f), f);
    {
        let g = &mut app[grid];
        g.ctl_mut().set_bounds(12, 84, 260, 120);
        g.set_col_count(3);
        g.set_row_count(4);
        for (c, h) in ["#", "Name", "Age"].iter().enumerate() {
            g.set_cell(c, 0, *h);
        }
        for (r, (n, a)) in [("Ada", "36"), ("Alan", "41"), ("Grace", "85")]
            .iter()
            .enumerate()
        {
            g.set_cell(0, r + 1, (r + 1).to_string());
            g.set_cell(1, r + 1, *n);
            g.set_cell(2, r + 1, *a);
        }
    }

    let tree = app.create_control::<TreeView>(Some(f), f);
    app[tree].ctl_mut().set_bounds(290, 84, 240, 120);
    app.with_taken_as::<TreeView, _>(tree.id(), |app, t| {
        let fruit = t.add_node(app, None, "Fruit");
        t.add_node(app, Some(fruit), "Apple");
        t.add_node(app, Some(fruit), "Pear");
        t.add_node(app, None, "Vegetables");
        t.set_expanded(app, fruit, true);
    });

    let track = app.create_control::<TrackBar>(Some(f), f);
    app[track].ctl_mut().set_bounds(12, 216, 260, 36);
    app[track].set_max(10);
    app[track].set_position(3);

    let panel = app.create_control::<Panel>(Some(f), f);
    app[panel].ctl_mut().set_bounds(290, 216, 240, 80);
    app[panel].ctl_mut().set_caption("");
    let inner = app.create_control::<Button>(Some(f), panel.id());
    app[inner].set_caption("Inside the panel");
    app[inner].ctl_mut().set_bounds(10, 10, 160, 28);

    app.show_form(form);
    app.run();
}
