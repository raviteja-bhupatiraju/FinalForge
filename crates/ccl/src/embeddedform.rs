//! `EmbeddedFormPanel` (JVCL's `TJvEmbeddedFormPanel`): a panel that hosts
//! a form at run time (a settings page, a document view), filling it.

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::extctrls::Panel;
use crate::graphics::Canvas;
use crate::types::*;

/// `EmbeddedFormPanel`: [`EmbeddedFormPanel::embed`] puts a form inside it
/// (`Align = alClient`, no border), [`EmbeddedFormPanel::release`] takes it
/// out again.  It has all of `Panel`'s properties.
#[derive(Debug)]
pub struct EmbeddedFormPanel {
    pub(crate) panel: Panel,
    form: Option<ComponentId>,
    /// `OnFormEmbedded`: a form was put inside.
    pub on_form_embedded: Event<()>,
}

impl Default for EmbeddedFormPanel {
    fn default() -> Self {
        let mut panel = Panel {
            bevel_outer: BevelKind::None,
            ..Panel::default()
        };
        panel.ctl.set_size(300, 200);
        EmbeddedFormPanel {
            panel,
            form: None,
            on_form_embedded: Event::new(),
        }
    }
}

impl EmbeddedFormPanel {
    /// The form inside, if any.
    pub fn form(&self) -> Option<ComponentId> {
        self.form
    }
    /// Embeds `form` in panel `panel`, releasing the one there (it is
    /// hidden, or destroyed with `destroy_old`).
    pub fn embed(app: &mut App, panel: ComponentId, form: ComponentId, destroy_old: bool) {
        if app.form(form).is_none() {
            return;
        }
        Self::release(app, panel, destroy_old);
        if let Some(f) = app.control_mut(form) {
            f.ctl_mut().set_align(Align::Client);
            f.ctl_mut().set_border_style(BorderStyle::None);
        }
        if let Some(f) = app.form_mut(form) {
            f.form_mut()
                .set_border_style(crate::types::FormBorderStyle::None);
        }
        app.embed_form(form, panel);
        app.with_taken_as::<EmbeddedFormPanel, _>(panel, |app, p| {
            p.form = Some(form);
            crate::fire!(p.on_form_embedded, app, p, &mut ());
        });
    }
    /// Takes the form out of panel `panel`: destroyed with `destroy`, else
    /// hidden and made a top-level form again.
    pub fn release(app: &mut App, panel: ComponentId, destroy: bool) {
        let Some(form) = app
            .get_mut::<EmbeddedFormPanel>(panel)
            .and_then(|p| p.form.take())
        else {
            return;
        };
        if !app.exists(form) {
            return;
        }
        if destroy {
            app.destroy(form);
        } else {
            if let Some(f) = app.control_mut(form) {
                f.ctl_mut().set_visible(false);
                f.ctl_mut().set_align(Align::None);
            }
            app.set_parent(form, None);
        }
    }
}

crate::impl_component!(
    EmbeddedFormPanel,
    class = "EmbeddedFormPanel",
    control = panel.ctl
);

impl Component for EmbeddedFormPanel {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.form == Some(component) {
            self.form = None;
        }
    }
}

impl Control for EmbeddedFormPanel {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.panel.paint_with_app(app, c, info);
    }
    fn client_insets(&self) -> Rect {
        self.panel.client_insets()
    }
}

crate::published! {
    impl EmbeddedFormPanel {
        @base panel;
        OnFormEmbedded: Event (on_form_embedded);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<EmbeddedFormPanel>();
}
