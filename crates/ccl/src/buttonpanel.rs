//! `ButtonPanel` (LCL; JVCL's `TJvFooter`): the OK / Cancel / Close / Help
//! bar at the bottom of a dialog, in the platform's button order.  The
//! buttons are inner controls (not streamed); `ShowButtons` picks them.

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle};
use crate::stdctrls::Button;
use crate::types::*;

crate::ccl_enum! {
    /// One of a [`ButtonPanel`]'s buttons (`TPanelButton`).
    pub enum PanelButton {
        Ok => "pbOK",
        Cancel => "pbCancel",
        Close => "pbClose",
        Help => "pbHelp",
    }
}

crate::ccl_enum! {
    /// `ButtonOrder`: left to right, OK before Cancel (Windows) or after it
    /// (GTK, macOS); `boDefault` follows the platform.
    #[derive(Default)]
    pub enum ButtonOrder {
        #[default]
        Default => "boDefault",
        CloseCancelOk => "boCloseCancelOK",
        CloseOkCancel => "boCloseOKCancel",
    }
}

/// `OnButtonClick`: `button` of the panel was clicked (before the form
/// closes with the button's `ModalResult`).
#[derive(Clone, Debug, PartialEq)]
pub struct ButtonPanelArgs {
    pub button: PanelButton,
}

/// The width a standard button is made with.
const NOMINAL_BUTTON_WIDTH: i32 = 75;

const ALL: [PanelButton; 4] = [
    PanelButton::Ok,
    PanelButton::Cancel,
    PanelButton::Close,
    PanelButton::Help,
];

/// Places `children` (id, size, margins) in a row: those in `left` from the
/// left edge, the others right-aligned, in the order of `right_order`
/// first and then their own; `spacing` between and around them.
pub(crate) fn button_row(
    client: Rect,
    children: &[(ComponentId, Size, Rect)],
    left: &[ComponentId],
    right_order: &[ComponentId],
    spacing: i32,
) -> Vec<Rect> {
    let mut out = vec![Rect::default(); children.len()];
    // A panel too narrow for its buttons makes them all narrower, in proportion, rather than overlap.
    let wanted: i32 = children.iter().map(|c| c.1.cx).sum();
    let room = client.width() - spacing * (children.len() as i32 + 1);
    let width = |i: usize| {
        if wanted > room && room > 0 {
            (children[i].1.cx * room / wanted).max(1)
        } else {
            children[i].1.cx
        }
    };
    let place = |i: usize, x: i32| {
        let s = children[i].1;
        let h = s.cy.min(client.height() - 2 * spacing).max(0);
        Rect::bounds(x, client.top + (client.height() - h) / 2, width(i), h)
    };
    let mut x = client.left + spacing;
    for (i, c) in children.iter().enumerate() {
        if left.contains(&c.0) {
            out[i] = place(i, x);
            x += width(i) + spacing;
        }
    }
    let mut right: Vec<usize> = right_order
        .iter()
        .filter_map(|id| children.iter().position(|c| c.0 == *id))
        .collect();
    for (i, c) in children.iter().enumerate() {
        if !left.contains(&c.0) && !right.contains(&i) {
            right.push(i);
        }
    }
    let mut x = client.right - spacing;
    for &i in right.iter().rev() {
        x -= width(i);
        out[i] = place(i, x);
        x -= spacing;
    }
    out
}

/// `ButtonPanel`: a bar of standard dialog buttons (`Align = alBottom`).
/// OK is the default button and Cancel the cancel button; each closes a
/// modal form with its `ModalResult`.
#[derive(Debug)]
pub struct ButtonPanel {
    pub ctl: ControlBase,
    show_buttons: EnumSet<PanelButton>,
    button_order: ButtonOrder,
    default_button: PanelButton,
    show_bevel: bool,
    spacing: i32,
    buttons: [Option<ComponentId>; 4],
    /// More controls placed from the left edge, after Help (a wizard's).
    pub(crate) left: Vec<ComponentId>,
    /// More controls placed on the right in this order, after the standard
    /// buttons (left to right).
    pub(crate) right: Vec<ComponentId>,
    pending: bool,
    pub on_button_click: Event<ButtonPanelArgs>,
}

impl Default for ButtonPanel {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(400, 38);
        ctl.align = Align::Bottom;
        ButtonPanel {
            ctl,
            show_buttons: EnumSet::of(&ALL),
            button_order: ButtonOrder::Default,
            default_button: PanelButton::Ok,
            show_bevel: true,
            spacing: 6,
            buttons: [None; 4],
            left: Vec::new(),
            right: Vec::new(),
            pending: true,
            on_button_click: Event::new(),
        }
    }
}

impl ButtonPanel {
    /// A panel without standard buttons, for other controls' buttons.
    #[allow(dead_code)]
    pub(crate) fn bare() -> Self {
        ButtonPanel {
            show_buttons: EnumSet::empty(),
            ..Default::default()
        }
    }
    /// `ShowButtons`.
    pub fn show_buttons(&self) -> EnumSet<PanelButton> {
        self.show_buttons
    }
    /// `ShowButtons`: which buttons there are (applied on the next idle cycle).
    pub fn set_show_buttons(&mut self, v: EnumSet<PanelButton>) {
        if v != self.show_buttons {
            self.show_buttons = v;
            self.pending = true;
        }
    }
    crate::property! {
        /// `ShowBevel`: a line along the top.
        show_bevel, set_show_bevel: bool => Dirty::PAINT;
        /// `Spacing`: the space between and around the buttons.
        spacing, set_spacing: i32 => Dirty::LAYOUT;
    }
    pub fn button_order(&self) -> ButtonOrder {
        self.button_order
    }
    /// `ButtonOrder` (applied on the next idle cycle).
    pub fn set_button_order(&mut self, v: ButtonOrder) {
        self.button_order = v;
        self.pending = true;
    }
    pub fn default_button(&self) -> PanelButton {
        self.default_button
    }
    /// `DefaultButton`: the one Enter clicks.
    pub fn set_default_button(&mut self, v: PanelButton) {
        self.default_button = v;
        self.pending = true;
    }
    /// The inner button for `b` (`OKButton`, `CancelButton`, ...), if shown.
    pub fn button(&self, b: PanelButton) -> Option<ComponentId> {
        self.buttons[b as usize]
    }
    /// The right-hand buttons left to right, for this platform.
    fn order(&self) -> [PanelButton; 3] {
        use PanelButton::*;
        match self.button_order {
            ButtonOrder::CloseCancelOk => [Close, Cancel, Ok],
            ButtonOrder::CloseOkCancel => [Close, Ok, Cancel],
            ButtonOrder::Default if cfg!(windows) => [Ok, Cancel, Close],
            ButtonOrder::Default => [Close, Cancel, Ok],
        }
    }
    /// Makes the buttons `ShowButtons` asks for and drops the others.
    pub fn rebuild(&mut self, app: &mut App) {
        self.pending = false;
        let me = self.ctl.base.id();
        for b in ALL {
            let slot = &mut self.buttons[b as usize];
            if slot.is_some_and(|id| !app.exists(id)) {
                *slot = None;
            }
            let want = self.show_buttons.contains(b);
            match (*slot, want) {
                (Some(id), false) => {
                    app.destroy(id);
                    *slot = None;
                }
                (None, true) => {
                    let id = app.create_control::<Button>(Some(me), me).id();
                    if let Some(btn) = app.get_mut::<Button>(id) {
                        let (caption, result) = match b {
                            PanelButton::Ok => ("&OK", ModalResult::Ok),
                            PanelButton::Cancel => ("Cancel", ModalResult::Cancel),
                            PanelButton::Close => ("&Close", ModalResult::Close),
                            PanelButton::Help => ("&Help", ModalResult::None),
                        };
                        btn.set_caption(caption);
                        btn.set_modal_result(result);
                        btn.ctl.set_size(NOMINAL_BUTTON_WIDTH, 25);
                        btn.on_click.set(move |app, sender, _| {
                            let sid = sender.base().id();
                            app.defer_until_back(sid, move |app| {
                                app.with_taken_as::<ButtonPanel, _>(me, |app, p| {
                                    let mut a = ButtonPanelArgs { button: b };
                                    crate::fire!(p.on_button_click, app, p, &mut a);
                                });
                            });
                        });
                    }
                    *slot = Some(id);
                }
                _ => {}
            }
            if let Some(id) = *slot
                && let Some(btn) = app.get_mut::<Button>(id)
            {
                btn.default = b == self.default_button;
                btn.cancel = b == PanelButton::Cancel;
            }
        }
        self.ctl.mark_dirty(Dirty::LAYOUT);
    }
}

crate::impl_component!(ButtonPanel, class = "ButtonPanel", control = ctl);

impl Component for ButtonPanel {
    fn after_construction(&mut self, app: &mut App) {
        self.rebuild(app);
    }
    fn loaded(&mut self, app: &mut App) {
        self.rebuild(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        self.rebuild(app);
    }
}

impl Control for ButtonPanel {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn layout_children(
        &self,
        client: Rect,
        children: &[(ComponentId, Size, Rect)],
    ) -> Option<Vec<Rect>> {
        let left: Vec<ComponentId> = self.buttons[PanelButton::Help as usize]
            .into_iter()
            .chain(self.left.iter().copied())
            .collect();
        let right: Vec<ComponentId> = self
            .order()
            .iter()
            .filter_map(|b| self.buttons[*b as usize])
            .chain(self.right.iter().copied())
            .collect();
        // The standard buttons want their nominal width: a panel that was narrow once (while a form was being built or a
        // page reparented) squeezed them, and the squeeze would stay after the panel is wide again.
        let wanted: Vec<(ComponentId, Size, Rect)> = children
            .iter()
            .map(|&(id, size, margins)| {
                if self.buttons.contains(&Some(id)) {
                    (
                        id,
                        Size::new(size.cx.max(NOMINAL_BUTTON_WIDTH), size.cy),
                        margins,
                    )
                } else {
                    (id, size, margins)
                }
            })
            .collect();
        Some(button_row(client, &wanted, &left, &right, self.spacing))
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let w = self.ctl.width();
        c.fill_rect(Rect::new(0, 0, w, self.ctl.height()), info.color);
        if self.show_bevel && c.character_cell().is_none() {
            c.line(
                Point::new(0, 0),
                Point::new(w, 0),
                Color::System(SystemColor::BtnShadow),
                PenStyle::Solid,
            );
            c.line(
                Point::new(0, 1),
                Point::new(w, 1),
                Color::System(SystemColor::BtnHighlight),
                PenStyle::Solid,
            );
        }
    }
}

crate::published! {
    impl ButtonPanel {
        @base ctl;
        ShowButtons: Set (show_buttons, set_show_buttons);
        ButtonOrder: Ident (button_order, set_button_order);
        DefaultButton: Ident (default_button, set_default_button);
        ShowBevel: Bool (show_bevel, set_show_bevel);
        Spacing: Int (spacing, set_spacing);
        OnButtonClick: Event (on_button_click);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<ButtonPanel>();
    crate::event::register_args_type::<ButtonPanelArgs>("ccl::buttonpanel::ButtonPanelArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_puts_help_left_and_the_rest_right() {
        let id = |n| ComponentId::from_bits(n);
        let kids = [
            (id(1), Size::new(75, 25), Rect::default()),
            (id(2), Size::new(75, 25), Rect::default()),
            (id(3), Size::new(60, 25), Rect::default()),
        ];
        let r = button_row(
            Rect::new(0, 0, 400, 37),
            &kids,
            &[id(3)],
            &[id(2), id(1)],
            6,
        );
        assert_eq!(r[2], Rect::bounds(6, 6, 60, 25), "help on the left");
        assert_eq!(
            r[0],
            Rect::bounds(400 - 6 - 75, 6, 75, 25),
            "the last of the order at the right edge"
        );
        assert_eq!(r[1], Rect::bounds(400 - 12 - 150, 6, 75, 25));
    }

    #[test]
    fn a_narrow_panel_narrows_the_buttons_instead_of_overlapping_them() {
        let id = |n| ComponentId::from_bits(n);
        let kids: Vec<_> = (1..=4)
            .map(|n| (id(n), Size::new(75, 25), Rect::default()))
            .collect();
        let r = button_row(
            Rect::new(0, 0, 250, 37),
            &kids,
            &[id(4)],
            &[id(1), id(2), id(3)],
            6,
        );
        let mut spans: Vec<(i32, i32)> = r.iter().map(|b| (b.left, b.right)).collect();
        spans.sort();
        assert!(
            spans.windows(2).all(|w| w[0].1 <= w[1].0),
            "no overlap: {spans:?}"
        );
        assert!(
            spans[0].0 >= 0 && spans[3].1 <= 250,
            "inside the panel: {spans:?}"
        );
    }
}
