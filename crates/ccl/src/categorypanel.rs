//! `CategoryPanel` (VCL; JVCL's `RollOut` is the same class) and
//! `CategoryPanelGroup`: panels that collapse to their header, and the
//! accordion that stacks them.

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::containers::{HEADER_FILL, draw_chevron, header_fill, header_hot, text_color};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::Canvas;
use crate::messages::*;
use crate::types::*;

// ---------------------------------------------------------------------------
// CategoryPanel
// ---------------------------------------------------------------------------

/// `CategoryPanel` (`RollOut`): a panel with a header; a click on the
/// header collapses it to the header and back.  In a
/// [`CategoryPanelGroup`] the panels stack; alone it is a roll-out.
#[derive(Debug)]
pub struct CategoryPanel {
    pub ctl: ControlBase,
    pub(crate) collapsed: bool,
    pub(crate) header_height: i32,
    /// The height to go back to when expanded (`ExpandedHeight`).
    pub(crate) expanded_height: i32,
    pub(crate) chevron_alignment: Alignment,
    pub(crate) header_color: Color,
    hot: bool,
    /// The header's hover color fading in and out.
    fade: crate::visuals::HoverFade,
    /// `Transition` / `TransitionDuration`: how expanding and collapsing
    /// show (the picture of the parent changes; the panel is at its new
    /// height at once).
    pub(crate) transition: crate::transition::TransitionProps,
    pub on_expand: Event<()>,
    pub on_collapse: Event<()>,
}

impl Default for CategoryPanel {
    fn default() -> Self {
        CategoryPanel {
            ctl: ControlBase::with_size(185, 200),
            collapsed: false,
            header_height: 24,
            expanded_height: 200,
            chevron_alignment: Alignment::RightJustify,
            header_color: HEADER_FILL,
            hot: false,
            fade: crate::visuals::HoverFade::new(),
            transition: Default::default(),
            on_expand: Event::new(),
            on_collapse: Event::new(),
        }
    }
}

impl CategoryPanel {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `ChevronAlignment`: where the chevron sits in the header.
        chevron_alignment, set_chevron_alignment: Alignment => Dirty::PAINT;
        /// `HeaderColor`: the fill of the header.
        header_color, set_header_color: Color => Dirty::PAINT;
    }
    /// `Transition`: how expanding and collapsing show (`ttNone`: at once).
    pub fn transition(&self) -> crate::transition::Transition {
        self.transition.kind
    }
    pub fn set_transition(&mut self, v: crate::transition::Transition) {
        self.transition.kind = v;
    }
    /// `TransitionDuration`: milliseconds (0: the default, 200).
    pub fn transition_duration(&self) -> i32 {
        self.transition.duration
    }
    pub fn set_transition_duration(&mut self, v: i32) {
        self.transition.duration = v;
    }
    /// `Collapsed`.
    pub fn collapsed(&self) -> bool {
        self.collapsed
    }
    /// `Collapsed`: shrinks the panel to its header (or restores it)
    /// without events; [`CategoryPanel::expand`] / [`CategoryPanel::collapse`]
    /// fire them.
    pub fn set_collapsed(&mut self, v: bool) {
        if v == self.collapsed {
            return;
        }
        // While streaming, `ExpandedHeight` follows.
        if v && !self.ctl.base.is_loading() {
            self.expanded_height = self.ctl.height();
        }
        self.collapsed = v;
        let h = if v {
            self.hh() + 1
        } else {
            self.expanded_height
        };
        self.ctl.set_height(h);
        self.ctl.mark_dirty(Dirty::PAINT | Dirty::LAYOUT);
    }
    /// The header height in effect: at least a 48 dp touch target in the Material look.
    fn hh(&self) -> i32 {
        if crate::visuals::ml::on() {
            self.header_height.max(48)
        } else {
            self.header_height
        }
    }
    /// `HeaderHeight`.
    pub fn header_height(&self) -> i32 {
        self.header_height
    }
    pub fn set_header_height(&mut self, v: i32) {
        if v != self.header_height {
            self.header_height = v.max(0);
            if self.collapsed {
                self.ctl.set_height(self.hh() + 1);
            }
            self.ctl.mark_dirty(Dirty::PAINT | Dirty::LAYOUT);
        }
    }
    /// `ExpandedHeight`: the height when not collapsed.
    pub fn expanded_height(&self) -> i32 {
        if self.collapsed {
            self.expanded_height
        } else {
            self.ctl.height()
        }
    }
    pub fn set_expanded_height(&mut self, v: i32) {
        self.expanded_height = v;
        if !self.collapsed {
            self.ctl.set_height(v);
        }
    }
    /// `Expand`: fires `OnExpand`; in a group with `SingleExpansion` the
    /// other panels collapse.
    pub fn expand(&mut self, app: &mut App) {
        if !self.collapsed {
            return;
        }
        crate::transition::relayout_parent(app, &self.ctl, self.transition);
        self.set_collapsed(false);
        crate::fire!(self.on_expand, app, self, &mut ());
        let me = self.ctl.base.id();
        if let Some(g) = self.ctl.parent()
            && app
                .get::<CategoryPanelGroup>(g)
                .is_some_and(|g| g.single_expansion)
        {
            let others: Vec<ComponentId> = app
                .control(g)
                .map(|g| g.ctl().children().to_vec())
                .unwrap_or_default();
            for o in others.into_iter().filter(|o| *o != me) {
                app.with_taken_as::<CategoryPanel, _>(o, |app, p| p.collapse(app));
            }
        }
    }
    /// `Collapse`: fires `OnCollapse`.
    pub fn collapse(&mut self, app: &mut App) {
        if self.collapsed {
            return;
        }
        crate::transition::relayout_parent(app, &self.ctl, self.transition);
        self.set_collapsed(true);
        crate::fire!(self.on_collapse, app, self, &mut ());
    }
    /// Toggles `Collapsed`, with the events.
    pub fn toggle(&mut self, app: &mut App) {
        if self.collapsed {
            self.expand(app)
        } else {
            self.collapse(app)
        }
    }
    fn chevron_rect(&self) -> Rect {
        let w = self.ctl.width();
        let s = self.hh();
        match self.chevron_alignment {
            Alignment::LeftJustify => Rect::new(2, 0, 2 + s, s),
            Alignment::Center => Rect::new((w - s) / 2, 0, (w + s) / 2, s),
            Alignment::RightJustify => Rect::new(w - s - 2, 0, w - 2, s),
        }
    }
}

crate::impl_component!(CategoryPanel, class = "CategoryPanel", control = ctl);
impl Component for CategoryPanel {}

impl Control for CategoryPanel {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn client_insets(&self) -> Rect {
        Rect::new(1, self.hh() + 1, 1, 1)
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        // The header is above the client area.
        if args.button == MouseButton::Left && args.y < 0 {
            self.toggle(app);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hot = args.y < 0;
        if hot != self.hot {
            self.hot = hot;
            crate::visuals::set_hover(&mut self.ctl, &mut self.fade, hot.then_some(0));
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if std::mem::take(&mut self.hot) {
            crate::visuals::set_hover(&mut self.ctl, &mut self.fade, None);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let header = Rect::new(0, 0, w, self.hh());
        let hc = crate::visuals::hc();
        // High contrast ignores `HeaderColor` (system colors only).
        let base = if self.header_color == HEADER_FILL || hc {
            header_fill()
        } else {
            self.header_color
        };
        let level = if info.enabled {
            self.fade.level(0)
        } else {
            0.0
        };
        let material = crate::visuals::ml::on() && c.character_cell().is_none();
        if !material {
            c.fill_rect(header, crate::visuals::mix(base, header_hot(), level));
        }
        let border = crate::visuals::border_color(Color::System(SystemColor::BtnShadow));
        c.frame_rect(Rect::new(0, 0, w, h), border);
        if hc && c.character_cell().is_none() {
            // The header's edge, and the hover as a highlight frame.
            c.line(
                Point::new(0, header.bottom - 1),
                Point::new(w, header.bottom - 1),
                border,
                crate::graphics::PenStyle::Solid,
            );
            if level >= 0.5 {
                c.frame_rect(header, Color::HIGHLIGHT);
                c.frame_rect(header.inflate(-1, -1), Color::HIGHLIGHT);
            }
        }
        let chev = self.chevron_rect();
        let mut tc = text_color(info.enabled);
        if material {
            tc = crate::visuals::ml::category_header(
                c,
                header,
                chev,
                !self.collapsed,
                level,
                info.enabled,
            );
        } else {
            draw_chevron(c, chev, self.collapsed, tc);
        }
        let pad = c.character_cell().map_or(6, |cc| cc.cx);
        let text_r = match self.chevron_alignment {
            Alignment::LeftJustify => Rect::new(chev.right + 2, 0, w - pad, self.hh()),
            _ => Rect::new(
                pad,
                0,
                if self.chevron_alignment == Alignment::RightJustify {
                    chev.left
                } else {
                    w - pad
                },
                self.hh(),
            ),
        };
        let font = info.font.clone().with_style(FontStyle::Bold);
        c.text_rect(
            text_r,
            self.ctl.text(),
            &font,
            tc,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
    }
}

crate::published! {
    impl CategoryPanel {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        HeaderHeight: Int (header_height, set_header_height);
        Collapsed: Bool (collapsed, set_collapsed);
        ExpandedHeight: Int { get(s) s.expanded_height(); set(s, v) s.set_expanded_height(v); }
        ChevronAlignment: Ident (chevron_alignment, set_chevron_alignment);
        HeaderColor: Color (header_color, set_header_color);
        Transition: Ident { get(s) s.transition.kind; set(s, v) s.transition.kind = v; }
        TransitionDuration: Int { get(s) s.transition.duration; set(s, v) s.transition.duration = v; }
        OnExpand: Event (on_expand);
        OnCollapse: Event (on_collapse);
    }
}

// ---------------------------------------------------------------------------
// CategoryPanelGroup
// ---------------------------------------------------------------------------

/// `CategoryPanelGroup`: stacks its [`CategoryPanel`]s top to bottom, each
/// as wide as the group; with `SingleExpansion` it is an accordion.
#[derive(Debug)]
pub struct CategoryPanelGroup {
    pub ctl: ControlBase,
    pub(crate) single_expansion: bool,
}

impl Default for CategoryPanelGroup {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(200, 400);
        ctl.border_style = BorderStyle::Single;
        CategoryPanelGroup {
            ctl,
            single_expansion: false,
        }
    }
}

impl CategoryPanelGroup {
    crate::property! {
        /// `SingleExpansion`: expanding a panel collapses the others.
        single_expansion, set_single_expansion: bool;
    }
    /// The panels, in order.
    pub fn panels(&self, app: &App) -> Vec<ComponentId> {
        self.ctl
            .children()
            .iter()
            .copied()
            .filter(|c| app.get::<CategoryPanel>(*c).is_some())
            .collect()
    }
    /// `CollapseAll`.
    pub fn collapse_all(&self, app: &mut App) {
        for p in self.panels(app) {
            app.with_taken_as::<CategoryPanel, _>(p, |app, p| p.collapse(app));
        }
    }
    /// `ExpandAll`.
    pub fn expand_all(&self, app: &mut App) {
        for p in self.panels(app) {
            app.with_taken_as::<CategoryPanel, _>(p, |app, p| {
                if p.collapsed {
                    p.set_collapsed(false);
                    crate::fire!(p.on_expand, app, p, &mut ());
                }
            });
        }
    }
}

crate::impl_component!(
    CategoryPanelGroup,
    class = "CategoryPanelGroup",
    control = ctl
);
impl Component for CategoryPanelGroup {}

impl Control for CategoryPanelGroup {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn layout_children(
        &self,
        client: Rect,
        children: &[(ComponentId, Size, Rect)],
    ) -> Option<Vec<Rect>> {
        let mut y = client.top;
        Some(
            children
                .iter()
                .map(|(_, s, m)| {
                    let r = Rect::bounds(
                        client.left + m.left,
                        y + m.top,
                        (client.width() - m.left - m.right).max(0),
                        s.cy,
                    );
                    y = r.bottom + m.bottom;
                    r
                })
                .collect(),
        )
    }
}

crate::published! {
    impl CategoryPanelGroup {
        @base ctl;
        SingleExpansion: Bool (single_expansion, set_single_expansion);
        BorderStyle: Ident { get(s) s.ctl.border_style(); set(s, v) s.ctl.set_border_style(v); }
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<CategoryPanelGroup>();
    classes.register::<CategoryPanel>();
    // JVCL's `RollOut` is a category panel (it streams back as one).
    classes.register_with(
        "RollOut",
        Some(std::any::type_name::<CategoryPanel>()),
        std::rc::Rc::new(|| Box::new(CategoryPanel::default()) as Box<dyn Component>),
    );
}
