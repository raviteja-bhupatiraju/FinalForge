//! The designer's `DataModule`: a data module has no window, so the IDE
//! designs it on this stand-in, a form-like surface the non-visual
//! components sit on, streamed exactly as a data module (its place and
//! size, its events), so programs load it as one.

use ccl::app::App;
use ccl::component::Component;
use ccl::controls::Control;
use ccl::event::Event;
use ccl::forms::{FormBase, FormControl};
use ccl::graphics::Canvas;
use ccl::types::*;

/// `DataModule` in the designer.
#[derive(Debug)]
pub struct DataModuleDesign {
    pub form: FormBase,
    pub on_create: Event<()>,
    pub on_destroy: Event<()>,
}

impl Default for DataModuleDesign {
    fn default() -> Self {
        let mut form = FormBase::default();
        form.ctl.set_size(320, 240);
        form.ctl.set_color(Color::WINDOW);
        DataModuleDesign {
            form,
            on_create: Event::new(),
            on_destroy: Event::new(),
        }
    }
}

ccl::impl_component!(DataModuleDesign, class = "DataModule", form = form);
impl Component for DataModuleDesign {}
impl FormControl for DataModuleDesign {}
impl Control for DataModuleDesign {
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &ccl::controls::PaintInfo) {
        self.paint(c, info);
        let r = Rect::new(0, 0, self.form.ctl.width(), self.form.ctl.height());
        if app.registry.owned_by(self.form.ctl.base.id()).is_empty() {
            // Wrapped to the module's width (a narrow module cut it at both edges).
            let hint = "Drop data sets, data sources, connections and timers here,\nor right-click: Connect to Database... makes them from a database";
            let width = (r.width() - 24).max(48);
            let lines: Vec<String> = hint
                .split('\n')
                .flat_map(|l| ccl::stdctrls::wrap_text(l, width, c, &info.font))
                .collect();
            c.text_rect(
                r,
                &lines.join("\n"),
                &info.font,
                Color::GRAY_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
        }
        if self.form.ctl.base.is_designing() {
            super::paint_form_designing(app, self.form.ctl.base.id(), c, info);
        }
    }
}

ccl::published! {
    impl DataModuleDesign {
        @base form.ctl.base;
        Left: Int { get(s) s.form.ctl.left(); set(s, v) s.form.ctl.set_left(v); }
        Top: Int { get(s) s.form.ctl.top(); set(s, v) s.form.ctl.set_top(v); }
        Width: Int { get(s) s.form.ctl.width(); set(s, v) s.form.ctl.set_width(v); }
        Height: Int { get(s) s.form.ctl.height(); set(s, v) s.form.ctl.set_height(v); }
        Uses: Strings { get(s) s.form.uses.clone(); set(s, v) s.form.uses = v; }
        OnCreate: Event (on_create);
        OnDestroy: Event (on_destroy);
    }
}

/// The IDE designs `DataModule` with the stand-in.
/// The type stays the program's (`ccl::forms::DataModule`): handlers and
/// form fields name it.
pub fn register_design_classes(classes: &mut ccl::component::ClassRegistry) {
    classes.register_with(
        "DataModule",
        Some("ccl::forms::DataModule"),
        std::rc::Rc::new(|| Box::new(DataModuleDesign::default()) as Box<dyn Component>),
    );
}
