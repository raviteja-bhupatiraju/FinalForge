//! Shared test helpers: a headless design surface on an embedded form.

use ccl::prelude::*;
use final_forge::designer::DesignSurface;

/// The app, the host form, the design root and the surface.
pub type Design = (App, ComponentId, ComponentId, Handle<DesignSurface>);

/// A host form of `host_size` with an embedded design root at `root` (left, top, width, height)
/// and an attached surface, on `app`.
pub fn design_in(mut app: App, host_size: (i32, i32), root: (i32, i32, i32, i32)) -> Design {
    let host = app.create_form::<Form>();
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_size(host_size.0, host_size.1);
    let design = app.create::<Form>(None);
    {
        let f = app.get_mut::<Form>(design).unwrap();
        f.form.ctl.base.set_name("Form1");
        f.form.ctl.set_bounds(root.0, root.1, root.2, root.3);
    }
    app.embed_form(design.id(), host.id());
    let surface = app.create::<DesignSurface>(Some(host.id()));
    app.set_parent(surface.id(), Some(host.id()));
    DesignSurface::attach(&mut app, surface, design.id());
    app.show_form(host);
    (app, host.id(), design.id(), surface)
}

/// The usual 600x500 host with a 400x300 form at (20, 30).
pub fn setup() -> Design {
    design_in(App::headless(), (600, 500), (20, 30, 400, 300))
}

/// Adds `class` at `(x, y)` of the designed form.
pub fn add(
    app: &mut App,
    surface: Handle<DesignSurface>,
    class: &str,
    x: i32,
    y: i32,
) -> ComponentId {
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.add_component(app, class, Point::new(x, y))
    })
    .flatten()
    .unwrap_or_else(|| panic!("{class}"))
}

/// The names of the components `root` owns.
pub fn names(app: &App, root: ComponentId) -> Vec<String> {
    app.registry
        .owned_by(root)
        .iter()
        .filter_map(|id| app.get_dyn(*id).map(|c| c.name().to_string()))
        .collect()
}

/// A fresh empty scratch folder for `tag`.
pub fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
