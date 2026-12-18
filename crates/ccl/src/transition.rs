//! Page and pane transitions: `Transition` and `TransitionDuration` on the
//! page containers (`PageControl`, `CardPanel`, `Notebook`, `PageList`,
//! `NavigationPane`), on `SplitView` (the pane opening and closing), on
//! `CategoryPanel` (expanding and collapsing) and on the CCL-drawn
//! notifications (`DesktopAlert`, `PopupNotifier`: fading in and out).
//!
//! The properties are always there (a form file with them loads in every
//! program); the animation itself needs the `animation` feature and a
//! widgetset that does it ([`crate::widgetset::Widgetset::begin_transition`]).
//! Win32 captures the old and the new page into bitmaps and animates them
//! in an overlay window above the page area for `TransitionDuration`
//! milliseconds; GTK, the text widgetset and the headless one switch at
//! once (the headless one logs `transition ...`).
//!
//! The switch itself is never delayed: the new page is the active one, has
//! the focus and gets the input at once; only its picture moves in.  With
//! `ttNone` (the default) nothing is captured, made or timed.  With reduced
//! motion ([`crate::utils::reduced_motion`]) no transition runs.

use crate::app::App;
use crate::component::ComponentId;
use crate::controls::ControlBase;

crate::ccl_enum! {
    /// `Transition`: how a container shows a change of page (or a pane, a
    /// panel, a notification window, its coming and going).
    #[derive(Default)]
    pub enum Transition {
        /// At once (no animation).
        #[default]
        None => "ttNone",
        /// The new page fades in over the old one.
        Fade => "ttFade",
        /// The new page comes in from the right, pushing the old one out to
        /// the left.
        SlideLeft => "ttSlideLeft",
        /// The new page comes in from the left.
        SlideRight => "ttSlideRight",
        /// The new page comes in from below.
        SlideUp => "ttSlideUp",
        /// The new page comes in from above.
        SlideDown => "ttSlideDown",
        /// The new page grows from slightly smaller to its size while it
        /// fades in.
        Zoom => "ttZoom",
    }
}

/// The length of a transition when `TransitionDuration` is 0 (or less).
pub const DEFAULT_TRANSITION_MS: i32 = 200;

/// `Transition` and `TransitionDuration` of a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransitionProps {
    /// `Transition` (`ttNone`: none).
    pub kind: Transition,
    /// `TransitionDuration` in milliseconds; 0 means
    /// [`DEFAULT_TRANSITION_MS`].
    pub duration: i32,
}

impl Default for TransitionProps {
    fn default() -> Self {
        TransitionProps {
            kind: Transition::None,
            duration: DEFAULT_TRANSITION_MS,
        }
    }
}

impl TransitionProps {
    /// The duration in milliseconds (0 or less: the default).
    pub fn duration_ms(&self) -> u32 {
        if self.duration > 0 {
            self.duration as u32
        } else {
            DEFAULT_TRANSITION_MS as u32
        }
    }
}

/// What changes under a transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionTarget {
    /// `container` shows `new` instead of `old` (its pages).  The animated
    /// area is the old page's (else the new page's); with neither, the
    /// container's whole client area (a pane opening moves its siblings).
    Pages {
        old: Option<ComponentId>,
        new: Option<ComponentId>,
    },
    /// The top-level window `container` is about to be shown (before its
    /// window exists or shows): it fades in.
    ShowWindow,
    /// The top-level window `container` goes away: it fades out, and the
    /// caller hides it once [`App::transition_active`] says it is done
    /// ([`close_window_after`]).
    HideWindow,
}

/// A transition a widgetset is asked to animate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransitionRequest {
    /// The control whose window the transition happens in.
    pub container: ComponentId,
    pub target: TransitionTarget,
    /// Never `ttNone`.
    pub kind: Transition,
    /// Milliseconds (more than 0).
    pub duration_ms: u32,
}

/// Starts transition `req` (call it before the change reaches the
/// widgetset: before the sync that shows the new page).  Whether an
/// animation runs: `false` with `ttNone`, without the `animation`
/// feature, with reduced motion, and on widgetsets that do not animate.
pub fn begin(app: &mut App, req: TransitionRequest) -> bool {
    if req.kind == Transition::None {
        return false;
    }
    begin_animated(app, req)
}

#[cfg(feature = "animation")]
#[inline(never)]
fn begin_animated(app: &mut App, req: TransitionRequest) -> bool {
    if crate::utils::reduced_motion() || app.ws_ref().is_none() {
        return false;
    }
    app.with_ws(|app, ws| ws.begin_transition(app, &req))
}

#[cfg(not(feature = "animation"))]
fn begin_animated(_app: &mut App, _req: TransitionRequest) -> bool {
    false
}

/// Whether a change of `ctl` may be animated now: it is shown, has a
/// window, and is not being streamed or designed.
fn may_animate(app: &App, ctl: &ControlBase) -> bool {
    !ctl.base.is_loading()
        && !ctl.base.is_designing()
        && ctl.handle().is_some()
        && ctl.visible()
        && ctl.parent().is_none_or(|p| app.is_showing(p))
}

/// A container (`ctl`, taken out of the application: this runs in its own
/// method) is about to show page `new` instead of `old`.
pub(crate) fn switch_pages(
    app: &mut App,
    ctl: &ControlBase,
    props: TransitionProps,
    old: Option<ComponentId>,
    new: Option<ComponentId>,
) -> bool {
    if props.kind == Transition::None || old == new || !may_animate(app, ctl) {
        return false;
    }
    begin(
        app,
        TransitionRequest {
            container: ctl.base.id(),
            target: TransitionTarget::Pages { old, new },
            kind: props.kind,
            duration_ms: props.duration_ms(),
        },
    )
}

/// `ctl` is about to change in a way that moves its siblings (a pane
/// opening, a panel expanding): the parent's whole client area
/// transitions.
#[cfg_attr(
    not(any(feature = "splitview", feature = "categorypanel")),
    allow(dead_code)
)]
pub(crate) fn relayout_parent(app: &mut App, ctl: &ControlBase, props: TransitionProps) -> bool {
    if props.kind == Transition::None || !may_animate(app, ctl) {
        return false;
    }
    let Some(parent) = ctl.parent() else {
        return false;
    };
    if app
        .control(parent)
        .is_none_or(|p| p.ctl().handle().is_none())
    {
        return false;
    }
    begin(
        app,
        TransitionRequest {
            container: parent,
            target: TransitionTarget::Pages {
                old: None,
                new: None,
            },
            kind: props.kind,
            duration_ms: props.duration_ms(),
        },
    )
}

/// The top-level window of form `form` (made, not shown yet) is about to
/// appear with `props`.
#[cfg_attr(not(feature = "notifications"), allow(dead_code))]
pub(crate) fn show_window(app: &mut App, form: ComponentId, props: TransitionProps) -> bool {
    if props.kind == Transition::None {
        return false;
    }
    begin(
        app,
        TransitionRequest {
            container: form,
            target: TransitionTarget::ShowWindow,
            kind: props.kind,
            duration_ms: props.duration_ms(),
        },
    )
}

/// Fades out form `form` with `props`; whether it does (then
/// [`close_window_after`] closes it when the fade ends).
#[cfg_attr(not(feature = "notifications"), allow(dead_code))]
pub(crate) fn hide_window(app: &mut App, form: ComponentId, props: TransitionProps) -> bool {
    if props.kind == Transition::None
        || app
            .control(form)
            .is_none_or(|c| c.ctl().handle().is_none() || !c.ctl().visible())
    {
        return false;
    }
    begin(
        app,
        TransitionRequest {
            container: form,
            target: TransitionTarget::HideWindow,
            kind: props.kind,
            duration_ms: props.duration_ms(),
        },
    )
}

/// Runs `close` on form `form` once its transition has ended (a timer
/// owned by the form polls [`App::transition_active`]), so the form can be
/// closed after a fade-out even when the component that showed it is gone.
#[cfg(feature = "animation")]
#[cfg_attr(not(feature = "notifications"), allow(dead_code))]
pub(crate) fn close_window_after(
    app: &mut App,
    form: ComponentId,
    close: fn(&mut App, ComponentId),
) {
    let t = app.create::<crate::extctrls::Timer>(Some(form)).id();
    if let Some(tm) = app.get_mut::<crate::extctrls::Timer>(t) {
        tm.on_timer.set(move |app, _, _| {
            if !app.transition_active(form) {
                if let Some(tm) = app.get_mut::<crate::extctrls::Timer>(t) {
                    tm.set_enabled(false);
                }
                close(app, form);
            }
        });
        tm.set_interval(30);
        tm.set_enabled(true);
    }
}

#[cfg(not(feature = "animation"))]
#[cfg_attr(not(feature = "notifications"), allow(dead_code))]
pub(crate) fn close_window_after(
    app: &mut App,
    form: ComponentId,
    close: fn(&mut App, ComponentId),
) {
    close(app, form);
}

impl App {
    /// Whether a transition of `container` is running (an overlay of the
    /// Win32 widgetset is on screen, a window is fading).
    pub fn transition_active(&self, container: ComponentId) -> bool {
        self.ws_ref()
            .is_some_and(|ws| ws.transition_active(container))
    }
    /// Ends the transitions running now (of `container`, or all with
    /// `None`) at once: the real windows show.
    pub fn finish_transitions(&mut self, container: Option<ComponentId>) {
        if self.ws_ref().is_some() {
            self.with_ws(|app, ws| ws.finish_transition(app, container));
        }
    }
}
