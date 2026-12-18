//! `SplitView` (VCL): the collapsible side pane of a "hamburger" menu.
//! Opened it is `OpenedWidth` wide; closed it collapses to nothing or to
//! `CompactWidth` (`CloseStyle`), sliding when `UseAnimation`.  Docked it
//! takes its place among the aligned controls; as an overlay it lies over
//! its siblings at the parent's edge.

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::extctrls::Timer;
use crate::graphics::Canvas;
use crate::types::*;

crate::ccl_enum! {
    /// `DisplayMode`: among the aligned controls, or over them.
    #[derive(Default)]
    pub enum SplitViewDisplayMode {
        #[default]
        Docked => "svmDocked",
        Overlay => "svmOverlay",
    }
}

crate::ccl_enum! {
    /// `Placement`: the parent's side.
    #[derive(Default)]
    pub enum SplitViewPlacement {
        #[default]
        Left => "svpLeft",
        Right => "svpRight",
    }
}

crate::ccl_enum! {
    /// `CloseStyle`: closed, nothing is left, or a `CompactWidth` strip.
    #[derive(Default)]
    pub enum SplitViewCloseStyle {
        #[default]
        Collapse => "svcCollapse",
        Compact => "svcCompact",
    }
}

/// `OnOpening` / `OnClosing`: set `allow` false to stay as it is.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitViewArgs {
    pub allow: bool,
}

/// `SplitView`: a side pane that opens and closes.
#[derive(Debug)]
pub struct SplitView {
    pub ctl: ControlBase,
    opened: bool,
    opened_width: i32,
    compact_width: i32,
    display_mode: SplitViewDisplayMode,
    placement: SplitViewPlacement,
    close_style: SplitViewCloseStyle,
    use_animation: bool,
    animation_delay: i32,
    animation_step: i32,
    /// The width being animated to.
    target: Option<i32>,
    timer: Option<ComponentId>,
    /// Placement or display mode changed: applied with the application.
    pending: bool,
    /// `Transition` / `TransitionDuration`: how opening and closing show
    /// (instead of `UseAnimation`'s steps when not `ttNone`).
    transition: crate::transition::TransitionProps,
    pub on_opening: Event<SplitViewArgs>,
    pub on_opened: Event<()>,
    pub on_closing: Event<SplitViewArgs>,
    pub on_closed: Event<()>,
}

impl Default for SplitView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(200, 300);
        ctl.align = Align::Left;
        SplitView {
            ctl,
            opened: true,
            opened_width: 200,
            compact_width: 50,
            display_mode: SplitViewDisplayMode::Docked,
            placement: SplitViewPlacement::Left,
            close_style: SplitViewCloseStyle::Collapse,
            use_animation: true,
            animation_delay: 15,
            animation_step: 20,
            target: None,
            timer: None,
            pending: true,
            transition: Default::default(),
            on_opening: Event::new(),
            on_opened: Event::new(),
            on_closing: Event::new(),
            on_closed: Event::new(),
        }
    }
}

impl SplitView {
    crate::property! {
        /// `UseAnimation`: slide open and closed.
        use_animation, set_use_animation: bool;
        /// `AnimationDelay`: milliseconds between two steps.
        animation_delay, set_animation_delay: i32;
        /// `AnimationStep`: pixels per step.
        animation_step, set_animation_step: i32;
    }
    /// `Transition`: how opening and closing show; when not `ttNone` it
    /// takes the place of `UseAnimation`'s steps (the pane is at its new
    /// width at once, and the picture of its parent changes).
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
    /// `Opened`.
    pub fn opened(&self) -> bool {
        self.opened
    }
    /// `Opened` without events or animation (streaming, the inspector).
    pub fn set_opened(&mut self, v: bool) {
        self.opened = v;
        self.target = None;
        let w = self.width_for(v);
        self.ctl.set_width(w);
    }
    pub fn opened_width(&self) -> i32 {
        self.opened_width
    }
    /// `OpenedWidth`.
    pub fn set_opened_width(&mut self, v: i32) {
        self.opened_width = v.max(0);
        if self.opened && self.target.is_none() {
            self.ctl.set_width(self.opened_width);
        }
    }
    pub fn compact_width(&self) -> i32 {
        self.compact_width
    }
    /// `CompactWidth`: the width closed with `svcCompact`.
    pub fn set_compact_width(&mut self, v: i32) {
        self.compact_width = v.max(0);
        if !self.opened && self.target.is_none() {
            self.ctl.set_width(self.width_for(false));
        }
    }
    pub fn display_mode(&self) -> SplitViewDisplayMode {
        self.display_mode
    }
    pub fn set_display_mode(&mut self, v: SplitViewDisplayMode) {
        self.display_mode = v;
        self.pending = true;
    }
    pub fn placement(&self) -> SplitViewPlacement {
        self.placement
    }
    pub fn set_placement(&mut self, v: SplitViewPlacement) {
        self.placement = v;
        self.pending = true;
    }
    pub fn close_style(&self) -> SplitViewCloseStyle {
        self.close_style
    }
    pub fn set_close_style(&mut self, v: SplitViewCloseStyle) {
        self.close_style = v;
        if !self.opened && self.target.is_none() {
            self.ctl.set_width(self.width_for(false));
        }
    }
    fn width_for(&self, opened: bool) -> i32 {
        match (opened, self.close_style) {
            (true, _) => self.opened_width,
            (false, SplitViewCloseStyle::Compact) => self.compact_width,
            (false, SplitViewCloseStyle::Collapse) => 0,
        }
    }
    /// Whether it is sliding.
    pub fn animating(&self) -> bool {
        self.target.is_some()
    }
    /// `Open`: `OnOpening` (which may refuse), then opens; `OnOpened`
    /// when fully open.
    pub fn open(&mut self, app: &mut App) -> bool {
        self.change(app, true)
    }
    /// `Close`: `OnClosing`, then closes; `OnClosed` when closed.
    pub fn close(&mut self, app: &mut App) -> bool {
        self.change(app, false)
    }
    /// Opens a closed pane and closes an open one.
    pub fn toggle(&mut self, app: &mut App) -> bool {
        self.change(app, !self.opened)
    }
    fn change(&mut self, app: &mut App, open: bool) -> bool {
        if open == self.opened {
            return false;
        }
        let mut a = SplitViewArgs { allow: true };
        if open {
            crate::fire!(self.on_opening, app, self, &mut a);
        } else {
            crate::fire!(self.on_closing, app, self, &mut a);
        }
        if !a.allow {
            return false;
        }
        self.opened = open;
        let w = self.width_for(open);
        if self.transition.kind != crate::transition::Transition::None
            && !self.ctl.base.is_designing()
        {
            self.target = None;
            crate::transition::relayout_parent(app, &self.ctl, self.transition);
            self.set_width(app, w);
            self.finished(app);
        } else if self.use_animation && self.animation_step > 0 && !self.ctl.base.is_designing() {
            self.target = Some(w);
            self.start_timer(app);
        } else {
            self.set_width(app, w);
            self.finished(app);
        }
        true
    }
    fn start_timer(&mut self, app: &mut App) {
        let me = self.ctl.base.id();
        if !self.timer.is_some_and(|t| app.exists(t)) {
            let t = app.create::<Timer>(Some(me)).id();
            if let Some(tm) = app.get_mut::<Timer>(t) {
                tm.on_timer.set(move |app, _, _| {
                    app.with_taken_as::<SplitView, _>(me, |app, s| s.step(app));
                });
            }
            self.timer = Some(t);
        }
        let delay = self.animation_delay.max(1) as u32;
        if let Some(tm) = self.timer.and_then(|t| app.get_mut::<Timer>(t)) {
            tm.set_interval(delay);
            tm.set_enabled(true);
        }
    }
    /// One animation step towards the target width.
    pub fn step(&mut self, app: &mut App) {
        let Some(target) = self.target else { return };
        let w = self.ctl.width();
        let step = self.animation_step.max(1);
        let next = if w < target {
            (w + step).min(target)
        } else {
            (w - step).max(target)
        };
        self.set_width(app, next);
        if next == target {
            self.target = None;
            if let Some(tm) = self.timer.and_then(|t| app.get_mut::<Timer>(t)) {
                tm.set_enabled(false);
            }
            self.finished(app);
        }
    }
    fn finished(&mut self, app: &mut App) {
        if self.opened {
            crate::fire!(self.on_opened, app, self, &mut ());
        } else {
            crate::fire!(self.on_closed, app, self, &mut ());
        }
    }
    /// Sets the width, keeping an overlay against its side of the parent.
    fn set_width(&mut self, app: &App, w: i32) {
        self.ctl.set_width(w);
        if self.display_mode == SplitViewDisplayMode::Overlay {
            self.place_overlay(app);
        }
    }
    fn place_overlay(&mut self, app: &App) {
        let Some(p) = self.ctl.parent().and_then(|p| app.control(p)) else {
            return;
        };
        let client = p.client_rect();
        let w = self.ctl.width();
        let left = match self.placement {
            SplitViewPlacement::Left => client.left,
            SplitViewPlacement::Right => client.right - w,
        };
        self.ctl.set_bounds(left, client.top, w, client.height());
    }
    /// Applies `Placement` and `DisplayMode`: the alignment, or an overlay
    /// on top of the siblings.
    fn apply_mode(&mut self, app: &mut App) {
        self.pending = false;
        match self.display_mode {
            SplitViewDisplayMode::Docked => {
                let al = if self.placement == SplitViewPlacement::Left {
                    Align::Left
                } else {
                    Align::Right
                };
                self.ctl.set_align(al);
            }
            SplitViewDisplayMode::Overlay => {
                self.ctl.set_align(Align::None);
                let right = self.placement == SplitViewPlacement::Right;
                self.ctl.set_anchors(if right {
                    Anchors::of(&[AnchorKind::Top, AnchorKind::Right, AnchorKind::Bottom])
                } else {
                    Anchors::of(&[AnchorKind::Left, AnchorKind::Top, AnchorKind::Bottom])
                });
                self.place_overlay(app);
                // Above the siblings.
                let me = self.ctl.base.id();
                if let Some(p) = self.ctl.parent()
                    && let Some(pc) = app.control_mut(p)
                {
                    let kids = &mut pc.ctl_mut().children;
                    if let Some(i) = kids.iter().position(|c| *c == me)
                        && i + 1 != kids.len()
                    {
                        kids.remove(i);
                        kids.push(me);
                        pc.ctl_mut().mark_dirty(Dirty::ZORDER | Dirty::LAYOUT);
                    }
                }
            }
        }
    }
}

crate::impl_component!(SplitView, class = "SplitView", control = ctl);

impl Component for SplitView {
    fn loaded(&mut self, app: &mut App) {
        self.apply_mode(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        self.apply_mode(app);
    }
}

impl Control for SplitView {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
    }
}

crate::published! {
    impl SplitView {
        @base ctl;
        Opened: Bool (opened, set_opened);
        OpenedWidth: Int (opened_width, set_opened_width);
        CompactWidth: Int (compact_width, set_compact_width);
        DisplayMode: Ident (display_mode, set_display_mode);
        Placement: Ident (placement, set_placement);
        CloseStyle: Ident (close_style, set_close_style);
        UseAnimation: Bool (use_animation, set_use_animation);
        AnimationDelay: Int (animation_delay, set_animation_delay);
        AnimationStep: Int (animation_step, set_animation_step);
        Transition: Ident { get(s) s.transition.kind; set(s, v) s.transition.kind = v; }
        TransitionDuration: Int { get(s) s.transition.duration; set(s, v) s.transition.duration = v; }
        OnOpening: Event (on_opening);
        OnOpened: Event (on_opened);
        OnClosing: Event (on_closing);
        OnClosed: Event (on_closed);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<SplitView>();
    crate::event::register_args_type::<SplitViewArgs>("ccl::splitview::SplitViewArgs");
}
