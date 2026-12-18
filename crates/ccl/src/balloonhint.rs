//! `BalloonHint` (VCL `TBalloonHint`, JVCL `TJvBalloonHint`): a balloon
//! with a title, a description and an icon, pointing at a control.

use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentBase, ComponentId};
use crate::event::Event;
use crate::graphics::Image;
use crate::imglist::ImageList;
use crate::notifier::{
    NotifyContent, NotifyHit, STEM, Stem, close_window, open_window, screen_rect_of, window_of,
};
use crate::trayicon::BalloonFlags;
use crate::types::*;

crate::ccl_enum! {
    /// `TBalloonHintStyle`: a balloon with a stem, or a plain hint box.
    pub enum BalloonHintStyle {
        Balloon => "bhsBalloon",
        Standard => "bhsStandard",
    }
}

/// `BalloonHint`: `ShowHint(control)` shows `Title` and `Description` in a
/// balloon under the control (above it near the bottom of the screen).
#[derive(Debug)]
pub struct BalloonHint {
    pub(crate) base: ComponentBase,
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) images: Option<ComponentId>,
    pub(crate) image_index: i32,
    pub(crate) icon: BalloonFlags,
    pub(crate) style: BalloonHintStyle,
    pub(crate) hide_after: i32,
    pub(crate) show_close_button: bool,
    pub(crate) max_width: i32,
    pub(crate) color: Color,
    window: Option<ComponentId>,
    deadline: Option<Instant>,
    /// `OnClose`: the balloon was closed by its close box or a click.
    pub on_close: Event<()>,
}

impl Default for BalloonHint {
    fn default() -> Self {
        BalloonHint {
            base: ComponentBase::default(),
            title: String::new(),
            description: String::new(),
            images: None,
            image_index: -1,
            icon: BalloonFlags::None,
            style: BalloonHintStyle::Balloon,
            hide_after: -1,
            show_close_button: false,
            max_width: 300,
            color: Color::DEFAULT,
            window: None,
            deadline: None,
            on_close: Event::new(),
        }
    }
}

crate::impl_component!(BalloonHint, class = "BalloonHint", base = base);

/// The default time a balloon stays, for `HideAfter = -1`.
const DEFAULT_HIDE_AFTER: u64 = 6000;

impl BalloonHint {
    crate::property! {
        /// `Title`: the bold first line.
        title, set_title: String;
        /// `Description`: the text, wrapped.
        description, set_description: String;
        /// `Images`: the image list `ImageIndex` picks from.
        images, set_images: Option<ComponentId>;
        /// `ImageIndex`: the picture in `Images`; -1 uses `Icon`.
        image_index, set_image_index: i32;
        /// `Icon`: a standard symbol (info, warning, error).
        icon, set_icon: BalloonFlags;
        /// `Style`: a balloon with a stem, or a plain box.
        style, set_style: BalloonHintStyle;
        /// `HideAfter`: milliseconds shown; -1 for the default, 0 until hidden.
        hide_after, set_hide_after: i32;
        /// `ShowCloseButton`: a close box in the top right corner.
        show_close_button, set_show_close_button: bool;
        /// `MaxWidth`: the widest the balloon gets before wrapping.
        max_width, set_max_width: i32;
        /// `Color`: the background (`clDefault`: the info color).
        color, set_color: Color;
    }
    /// The balloon's window while it is shown.
    pub fn window(&self) -> Option<ComponentId> {
        self.window
    }
    /// `ShowingHint`.
    pub fn showing(&self) -> bool {
        self.window.is_some()
    }
    fn content(&self, app: &App, stem: Option<Stem>) -> NotifyContent {
        let image: Option<Image> = self
            .images
            .and_then(|i| app.get::<ImageList>(i))
            .and_then(|il| il.get(self.image_index))
            .cloned();
        NotifyContent {
            title: self.title.clone(),
            text: self.description.clone(),
            image,
            icon: self.icon,
            close_button: self.show_close_button,
            color: self.color,
            stem,
            ..Default::default()
        }
    }
    /// The width the balloon needs (up to `MaxWidth`).
    fn width_for(&self, app: &App, content: &NotifyContent) -> i32 {
        let m = app.metrics();
        let font = Font::default();
        let text = content
            .text
            .split('\n')
            .map(|l| m.text_width(l, &font))
            .max()
            .unwrap_or(0);
        let title = m.text_width(&content.title, &font.clone().with_style(FontStyle::Bold));
        let icon = if content.image.is_some() || content.icon != BalloonFlags::None {
            42
        } else {
            0
        };
        let close = if content.close_button { 22 } else { 0 };
        (text.max(title) + icon + close + 24).clamp(80, self.max_width.max(80))
    }
    /// Where the balloon goes for an anchor rectangle (screen
    /// coordinates): its bounds and stem.
    pub fn placement(&self, app: &App, anchor: Rect) -> (Rect, Option<Stem>) {
        let work = app
            .work_areas()
            .into_iter()
            .find(|w| w.contains(anchor.top_left()))
            .or_else(|| app.work_areas().first().copied())
            .unwrap_or_default();
        let balloon = self.style == BalloonHintStyle::Balloon;
        let probe = self.content(app, balloon.then_some(Stem::Top(0)));
        let w = self.width_for(app, &probe);
        let h = probe.layout(app.metrics(), &Font::default(), w).size.cy;
        let cx = i32::midpoint(anchor.left, anchor.right);
        // The stem's tip sits under the anchor's middle, 2 * STEM into the balloon.
        let left = (cx - 2 * STEM).clamp(work.left, (work.right - w).max(work.left));
        let below = anchor.bottom + h <= work.bottom;
        let top = if below { anchor.bottom } else { anchor.top - h };
        let stem = balloon.then(|| {
            if below {
                Stem::Top(cx - left)
            } else {
                Stem::Bottom(cx - left)
            }
        });
        (Rect::bounds(left, top, w, h), stem)
    }
    /// `ShowHint(Control)`: the balloon pointing at `control`.
    pub fn show_hint(&mut self, app: &mut App, control: ComponentId) {
        let Some(anchor) = screen_rect_of(app, control) else {
            return;
        };
        self.show_hint_for_rect(app, anchor);
    }
    /// `ShowHint(Point)`: the balloon pointing at a screen position.
    pub fn show_hint_at(&mut self, app: &mut App, p: Point) {
        self.show_hint_for_rect(app, Rect::bounds(p.x, p.y, 1, 1));
    }
    /// `ShowHint(Rect)`: the balloon pointing at a screen rectangle.
    pub fn show_hint_for_rect(&mut self, app: &mut App, anchor: Rect) {
        self.hide_hint(app);
        let (at, stem) = self.placement(app, anchor);
        let content = self.content(app, stem);
        let id = self.base.id();
        self.window = Some(open_window(app, id, content, at, false));
        self.deadline = match self.hide_after {
            0 => None,
            n if n < 0 => Some(Instant::now() + Duration::from_millis(DEFAULT_HIDE_AFTER)),
            n => Some(Instant::now() + Duration::from_millis(n as u64)),
        };
    }
    /// `HideHint`.
    pub fn hide_hint(&mut self, app: &mut App) {
        self.deadline = None;
        if let Some(w) = self.window.take() {
            close_window(app, w);
        }
    }
    pub(crate) fn window_hit(&mut self, app: &mut App, _hit: NotifyHit) {
        // A click anywhere on a balloon closes it, as on Windows.
        self.hide_hint(app);
        crate::fire!(self.on_close, app, self, &mut ());
    }
}

impl Component for BalloonHint {
    fn wants_idle(&self) -> bool {
        self.window.is_some()
    }
    fn idle(&mut self, app: &mut App) {
        let Some(w) = self.window else { return };
        if !app.exists(w) {
            self.window = None;
            return;
        }
        if window_of(app, w).is_some_and(|win| win.ctl.mouse_over) {
            return;
        }
        if self.deadline.is_some_and(|d| Instant::now() >= d) {
            self.hide_hint(app);
        }
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.images == Some(component) {
            self.images = None;
        }
    }
    fn before_destruction(&mut self, app: &mut App) {
        self.hide_hint(app);
    }
}

crate::published! {
    impl BalloonHint {
        @base base;
        Title: Str (title, set_title);
        Description: Str (description, set_description);
        Images: Ref (images, set_images);
        ImageIndex: Int (image_index, set_image_index);
        Icon: Ident (icon, set_icon);
        Style: Ident (style, set_style);
        HideAfter: Int (hide_after, set_hide_after);
        ShowCloseButton: Bool (show_close_button, set_show_close_button);
        MaxWidth: Int (max_width, set_max_width);
        Color: Color (color, set_color);
        OnClose: Event (on_close);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<BalloonHint>();
}
