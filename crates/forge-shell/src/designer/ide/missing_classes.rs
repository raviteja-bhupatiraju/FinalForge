//! Forms that use classes this IDE does not have (a component package that is not installed:
//! Python4Rust in a plain build, a third-party package): the form still opens.  Each unknown
//! class gets a stand-in, a box that says which class it is; every property the form gives it
//! is kept as it was written (CCL's `unstreamed` list), so saving the form loses nothing.  A banner
//! over the designer names the package and offers Install Package.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::*;
use crate::designer::packages;
use ccl::component::{Component, ComponentAccess, ComponentBase};
use ccl::controls::{Control, ControlAccess, ControlBase, PaintInfo};
use ccl::graphics::Canvas;
use ccl::reflect::{PropError, PropInfo, Reflect, Value};
use ccl::stdctrls::Label;

thread_local! {
    /// The classes the stand-ins stand in for now.
    static STAND_INS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The banner over the designer, and the package it offers.
    static BANNER: Cell<Option<ComponentId>> = const { Cell::new(None) };
    static OFFER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// A class that is not here: a box that remembers what the form said about it.
pub struct MissingComponent {
    ctl: ControlBase,
    class: &'static str,
    control: bool,
}

impl std::fmt::Debug for MissingComponent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MissingComponent")
            .field("class", &self.class)
            .finish()
    }
}

impl MissingComponent {
    fn new(class: &str, control: bool) -> MissingComponent {
        let class: &'static str = Box::leak(class.to_string().into_boxed_str());
        MissingComponent {
            ctl: ControlBase::with_size(
                if control { 120 } else { 28 },
                if control { 40 } else { 28 },
            ),
            class,
            control,
        }
    }
    fn local(&self) -> &dyn Reflect {
        if self.control {
            &self.ctl
        } else {
            &self.ctl.base
        }
    }
    fn local_mut(&mut self) -> &mut dyn Reflect {
        if self.control {
            &mut self.ctl
        } else {
            &mut self.ctl.base
        }
    }
}

impl ComponentAccess for MissingComponent {
    fn base(&self) -> &ComponentBase {
        &self.ctl.base
    }
    fn base_mut(&mut self) -> &mut ComponentBase {
        &mut self.ctl.base
    }
    fn class_name(&self) -> &'static str {
        self.class
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn as_component_mut(&mut self) -> &mut dyn Component {
        self
    }
    fn as_component(&self) -> &dyn Component {
        self
    }
    fn as_control(&self) -> Option<&dyn Control> {
        if self.control { Some(self) } else { None }
    }
    fn as_control_mut(&mut self) -> Option<&mut dyn Control> {
        if self.control { Some(self) } else { None }
    }
}

impl ControlAccess for MissingComponent {
    fn ctl(&self) -> &ControlBase {
        &self.ctl
    }
    fn ctl_mut(&mut self) -> &mut ControlBase {
        &mut self.ctl
    }
}

impl Component for MissingComponent {}

impl Reflect for MissingComponent {
    fn props(&self, out: &mut Vec<PropInfo>) {
        self.local().props(out);
    }
    fn get_prop(&self, name: &str) -> Option<Value> {
        self.local().get_prop(name)
    }
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        self.ctl.mark_dirty(ccl::controls::Dirty::PAINT);
        self.local_mut().set_prop(name, value)
    }
    fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        self.local().enum_values(name)
    }
    fn sub_object(&self, name: &str) -> Option<&dyn Reflect> {
        self.local().sub_object(name)
    }
    fn sub_object_mut(&mut self, name: &str) -> Option<&mut dyn Reflect> {
        self.local_mut().sub_object_mut(name)
    }
}

impl Control for MissingComponent {
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, ccl::styles::adapt(Color::Rgb(250, 244, 226)));
        c.frame_rect(r, ccl::styles::adapt(Color::Rgb(196, 160, 60)));
        let lines = format!("{}\n(package not installed)", self.class);
        c.text_rect(
            r,
            &lines,
            &info.font,
            Color::WINDOW_TEXT,
            Alignment::Center,
            TextLayout::Center,
        );
    }
}

/// The classes of the objects of `.rfm` text: `(class, whether it has a size, so is a control)`.
pub fn classes_of(text: &str) -> Vec<(String, bool)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<(String, bool)> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        let Some(rest) = ["object ", "inherited ", "inline "]
            .iter()
            .find_map(|k| t.strip_prefix(*k))
        else {
            continue;
        };
        let Some((_, class)) = rest.split_once(':') else {
            continue;
        };
        // `inherited Form2: Form1` at the top: Form1 is the ancestor form (another file), not a component class.
        if t.starts_with("inherited ") && t.len() == l.len() {
            continue;
        }
        let class = class
            .trim()
            .split(['[', ' '])
            .next()
            .unwrap_or_default()
            .to_string();
        if class.is_empty() {
            continue;
        }
        // A size among the object's own properties: a control.
        let indent = l.len() - t.len();
        let visual = lines[i + 1..]
            .iter()
            .take_while(|n| n.trim().is_empty() || n.len() - n.trim_start().len() > indent)
            .any(|n| {
                let (ind, n) = (n.len() - n.trim_start().len(), n.trim_start());
                ind == indent + 2 && (n.starts_with("Width =") || n.starts_with("Height ="))
            });
        match out.iter_mut().find(|(c, _)| c.eq_ignore_ascii_case(&class)) {
            Some(e) => e.1 |= visual,
            None => out.push((class, visual)),
        }
    }
    out
}

/// The default package (`packages/<name>` beside CCL) whose sources mention `class`.
pub fn package_of_class(class: &str) -> Option<PathBuf> {
    for name in packages::DEFAULT_PACKAGES {
        let dir = packages::default_package_dir(name);
        let Ok(rd) = std::fs::read_dir(dir.join("src")) else {
            continue;
        };
        for f in rd.flatten() {
            if f.path().extension().is_some_and(|e| e == "rs")
                && std::fs::read_to_string(f.path()).is_ok_and(|t| {
                    t.contains(&format!("struct {class}"))
                        || t.contains(&format!("struct T{class}"))
                })
            {
                return Some(dir);
            }
        }
    }
    None
}

impl Ide {
    /// Before a form is loaded: forgets the stand-ins of the one before and makes stand-ins for the
    /// classes of `path` that nothing registers.  Returns those classes (none: every class is here).
    pub fn missing_classes_before_load(&mut self, app: &mut App, path: &str) -> Vec<String> {
        for class in STAND_INS.with(|s| std::mem::take(&mut *s.borrow_mut())) {
            // (A package installed since has put its own class there.)
            if packages::package_of(&class).is_none() {
                app.classes.unregister(&class);
            }
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        let mut made = Vec::new();
        for (class, control) in classes_of(&text) {
            if app.classes.contains(&class) {
                continue;
            }
            app.classes.register_with(
                &class,
                None,
                Rc::new({
                    let class = class.clone();
                    move || Box::new(MissingComponent::new(&class, control)) as Box<dyn Component>
                }),
            );
            made.push(class);
        }
        STAND_INS.with(|s| *s.borrow_mut() = made.clone());
        made
    }

    /// After a form with stand-ins loaded: the banner (Install Package) and the message.
    pub fn missing_classes_after_load(&mut self, app: &mut App, classes: &[String]) {
        let package = classes.iter().find_map(|c| package_of_class(c));
        OFFER.with(|o| *o.borrow_mut() = package.clone());
        let what = match &package {
            Some(dir) => format!(
                "the package {}",
                dir.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            ),
            None => "a component package".to_string(),
        };
        let list = if classes.len() > 3 {
            format!(
                "{}, and {} more",
                classes[..3].join(", "),
                classes.len() - 3
            )
        } else {
            classes.join(", ")
        };
        let text = format!(
            "Not installed: {list}. They show as boxes and are saved as they were. Install {what} to design them."
        );
        self.set_status(
            app,
            format!("Not installed: {list}. Component > Install Package..."),
        );
        self.add_message(app, format!("[Package] {text}"), None);
        self.show_missing_banner(app, Some((&text, package.is_some())));
    }

    /// Takes the banner away (a form with every class loaded).
    pub fn missing_classes_clear(&mut self, app: &mut App) {
        self.show_missing_banner(app, None);
    }

    pub fn show_missing_banner(&mut self, app: &mut App, text: Option<(&str, bool)>) {
        let Some(page) = self.design_page else { return };
        let me = self.me();
        let mut panel = BANNER.with(Cell::get).filter(|id| app.exists(*id));
        if panel.is_none() && text.is_some() {
            let p = app.create_control::<Panel>(Some(me), page.id());
            app[p].ctl.set_align(Align::Top);
            app[p].ctl.set_bounds(0, 0, 400, 30);
            app[p].bevel_outer = BevelKind::None;
            app[p]
                .ctl
                .set_color(ccl::styles::adapt(Color::Rgb(250, 244, 226)));
            let b = app.create_control::<ccl::stdctrls::Button>(Some(me), p.id());
            app[b].set_caption("Install package");
            app[b].ctl.set_align(Align::Right);
            app[b].ctl.set_bounds(0, 0, 130, 30);
            app[b].on_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.install_offered_package(app));
                });
            });
            let l = app.create_control::<Label>(Some(me), p.id());
            app[l].ctl.set_align(Align::Client);
            app[l].set_caption("");
            panel = Some(p.id());
            BANNER.with(|c| c.set(panel));
        }
        let Some(panel) = panel else { return };
        if let Some((t, offer)) = text {
            let kids: Vec<ComponentId> = app
                .control(panel)
                .map(|c| c.ctl().children().to_vec())
                .unwrap_or_default();
            for k in kids {
                if let Some(l) = app.get_mut::<Label>(k) {
                    l.set_caption(format!("  {t}"));
                    l.ctl.set_hint(t.to_string());
                    l.ctl.set_show_hint(true);
                }
                if let Some(b) = app.get_mut::<ccl::stdctrls::Button>(k) {
                    b.ctl.set_visible(true);
                    b.ctl.set_enabled(offer);
                }
            }
        }
        if let Some(c) = app.control_mut(panel) {
            c.ctl_mut().set_visible(text.is_some());
        }
    }

    /// The banner's button: builds and loads the package that has the missing classes; the form is
    /// loaded again once it is there.
    pub fn install_offered_package(&mut self, app: &mut App) {
        match OFFER.with(|o| o.borrow().clone()) {
            Some(dir) => self.install_package(app, &dir),
            None => self.install_package_dialog(app),
        }
    }

    /// A package was installed: a form that showed stand-ins is loaded again with the real classes.
    pub fn missing_classes_after_install(&mut self, app: &mut App) {
        if STAND_INS.with(|s| s.borrow().is_empty()) {
            return;
        }
        let Some(path) = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
        else {
            return;
        };
        if STAND_INS.with(|s| s.borrow().iter().any(|c| packages::package_of(c).is_some()))
            && Path::new(&path).is_file()
        {
            self.load(app, &path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::classes_of;

    #[test]
    fn the_ancestor_form_of_an_inherited_form_is_not_a_missing_class() {
        let text = "inherited Form2: Form1\n  Caption = 'Child'\n  inherited Button1: Button\n  end\n  object Extra: Gauge\n    Width = 10\n  end\nend\n";
        let classes: Vec<String> = classes_of(text).into_iter().map(|(c, _)| c).collect();
        assert_eq!(classes, ["Button", "Gauge"]);
    }
}
