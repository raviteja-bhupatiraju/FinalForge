//! Notification windows: `DesktopAlert` (JVCL `TJvDesktopAlert`: a toast in
//! a corner of the screen that stacks, closes itself and may carry
//! buttons) and `PopupNotifier` (LCL `TPopupNotifier`), plus the borderless
//! stay-on-top window they and [`crate::balloonhint::BalloonHint`] show.
//!
//! The windows are ordinary CCL forms (`bsNone`, `fsStayOnTop`) holding
//! one CCL-drawn [`NotifyWindow`], so they work on every widgetset; native
//! widgetsets show them without taking the focus.

use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentBase, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::forms::Form;
use crate::graphics::{Canvas, Image, PenStyle, TextMetrics};
use crate::imglist::ImageList;
use crate::messages::*;
use crate::strings::Strings;
use crate::trayicon::BalloonFlags;
use crate::types::*;

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

/// Which side of a balloon its stem is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stem {
    /// At the top edge, `x` pixels from the left: the balloon is below its anchor.
    Top(i32),
    /// At the bottom edge: the balloon is above its anchor.
    Bottom(i32),
}

/// The height of a balloon's stem.
pub const STEM: i32 = 10;
const PAD: i32 = 10;
const ICON: i32 = 32;
const CLOSE: i32 = 16;
const BUTTON_H: i32 = 24;

/// What a notification window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct NotifyContent {
    pub title: String,
    pub text: String,
    /// A picture; otherwise `icon`'s standard symbol.
    pub image: Option<Image>,
    pub icon: BalloonFlags,
    pub buttons: Vec<String>,
    pub close_button: bool,
    /// The background (`clDefault`: info color for balloons, window
    /// color for alerts).
    pub color: Color,
    pub title_color: Color,
    pub text_color: Color,
    pub stem: Option<Stem>,
}

impl Default for NotifyContent {
    fn default() -> Self {
        NotifyContent {
            title: String::new(),
            text: String::new(),
            image: None,
            icon: BalloonFlags::None,
            buttons: Vec::new(),
            close_button: false,
            color: Color::DEFAULT,
            title_color: Color::DEFAULT,
            text_color: Color::DEFAULT,
            stem: None,
        }
    }
}

/// A part of a notification window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyHit {
    Body,
    Close,
    Button(usize),
}

/// The parts of a notification window laid out for a width.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotifyLayout {
    pub size: Size,
    /// The balloon or card, without the stem.
    pub body: Rect,
    pub icon: Option<Rect>,
    pub close: Option<Rect>,
    pub title: Rect,
    pub lines: Vec<(Rect, String)>,
    pub buttons: Vec<Rect>,
}

fn bold(font: &Font) -> Font {
    font.clone().with_style(FontStyle::Bold)
}

impl NotifyContent {
    fn has_icon(&self) -> bool {
        self.image.is_some() || self.icon != BalloonFlags::None
    }
    /// Lays the content out `width` pixels wide.
    pub fn layout(&self, m: &dyn TextMetrics, font: &Font, width: i32) -> NotifyLayout {
        let top = if matches!(self.stem, Some(Stem::Top(_))) {
            STEM
        } else {
            0
        };
        let isz = self
            .image
            .as_ref()
            .map_or(Size::new(ICON, ICON), |i| i.size());
        let icon = self
            .has_icon()
            .then(|| Rect::bounds(PAD, top + PAD, isz.cx, isz.cy));
        let x0 = icon.map_or(PAD, |r| r.right + PAD);
        let close = self
            .close_button
            .then(|| Rect::bounds(width - PAD / 2 - CLOSE, top + PAD / 2, CLOSE, CLOSE));
        let right = width - PAD;
        let th = if self.title.is_empty() {
            0
        } else {
            m.text_height(&bold(font))
        };
        let title = Rect::new(
            x0,
            top + PAD,
            close.map_or(right, |c| c.left - 4),
            top + PAD + th,
        );
        let lh = m.text_height(font);
        let mut y = title.bottom + if th > 0 { 4 } else { 0 };
        let mut lines = Vec::new();
        if !self.text.is_empty() {
            // Without a title the close box shares the first line.
            let w = if th == 0 { title.width() } else { right - x0 };
            for l in crate::stdctrls::wrap_text(&self.text, w.max(1), m, font) {
                lines.push((Rect::new(x0, y, right, y + lh), l));
                y += lh;
            }
        }
        let mut bottom = y
            .max(icon.map_or(0, |r| r.bottom))
            .max(close.map_or(0, |c| c.bottom));
        let mut buttons = Vec::new();
        if !self.buttons.is_empty() {
            let by = bottom + PAD;
            let mut x = right;
            let mut rects: Vec<Rect> = self
                .buttons
                .iter()
                .rev()
                .map(|b| {
                    let w = (m.text_width(b, font) + 20).max(60);
                    let r = Rect::new(x - w, by, x, by + BUTTON_H);
                    x -= w + 6;
                    r
                })
                .collect();
            rects.reverse();
            buttons = rects;
            bottom = by + BUTTON_H;
        }
        let body_h = bottom + PAD - top;
        let size = Size::new(width, body_h + if self.stem.is_some() { STEM } else { 0 });
        NotifyLayout {
            size,
            body: Rect::bounds(0, top, width, body_h),
            icon,
            close,
            title,
            lines,
            buttons,
        }
    }
    /// The part at `p`.
    pub fn hit(&self, m: &dyn TextMetrics, font: &Font, width: i32, p: Point) -> NotifyHit {
        let l = self.layout(m, font, width);
        if l.close.is_some_and(|c| c.inflate(2, 2).contains(p)) {
            return NotifyHit::Close;
        }
        match l.buttons.iter().position(|b| b.contains(p)) {
            Some(i) => NotifyHit::Button(i),
            None => NotifyHit::Body,
        }
    }
}

/// Draws a standard notification symbol in `r`.
pub fn draw_notify_icon(c: &mut dyn Canvas, r: Rect, icon: BalloonFlags, font: &Font) {
    let (fill, mark) = match icon {
        BalloonFlags::None => return,
        BalloonFlags::Info => (Color::Rgb(0, 103, 192), "i"),
        BalloonFlags::Warning => (Color::Rgb(234, 170, 0), "!"),
        BalloonFlags::Error => (Color::Rgb(209, 52, 56), "x"),
    };
    if c.character_cell().is_some() {
        c.text_rect(
            r,
            &format!("({mark})"),
            font,
            fill,
            Alignment::Center,
            TextLayout::Top,
        );
        return;
    }
    if icon == BalloonFlags::Warning {
        let pts = [
            Point::new(i32::midpoint(r.left, r.right), r.top + 1),
            Point::new(r.right - 1, r.bottom - 2),
            Point::new(r.left + 1, r.bottom - 2),
        ];
        c.fill_polygon(&pts, fill);
    } else {
        c.fill_ellipse(r, fill);
    }
    let mut f = bold(font);
    f.size = (r.height() / 2).max(8);
    c.text_rect(
        r.offset(0, 2),
        mark,
        &f,
        if icon == BalloonFlags::Warning {
            Color::BLACK
        } else {
            Color::WHITE
        },
        Alignment::Center,
        TextLayout::Center,
    );
}

/// The CCL-drawn content of a notification window (its form's only child).
#[derive(Debug)]
pub struct NotifyWindow {
    pub ctl: ControlBase,
    /// The component that showed it (gets the clicks).
    pub(crate) owner_component: Option<ComponentId>,
    pub(crate) content: NotifyContent,
    /// Stacked with the other desktop alerts.
    pub(crate) stacked: bool,
    down: Option<NotifyHit>,
}

impl Default for NotifyWindow {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 80);
        ctl.align = Align::Client;
        NotifyWindow {
            ctl,
            owner_component: None,
            content: NotifyContent::default(),
            stacked: false,
            down: None,
        }
    }
}

impl NotifyWindow {
    pub fn content(&self) -> &NotifyContent {
        &self.content
    }
}

crate::impl_component!(NotifyWindow, class = "NotifyWindow", control = ctl);
crate::published! {
    impl NotifyWindow {
        @base ctl;
    }
}
impl Component for NotifyWindow {}

impl Control for NotifyWindow {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.down = (args.button == MouseButton::Left).then(|| {
            self.content.hit(
                app.metrics(),
                self.ctl.font(),
                self.ctl.width(),
                Point::new(args.x, args.y),
            )
        });
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
    }
    fn mouse_enter(&mut self, app: &mut App) {
        self.ctl.invalidate();
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        self.ctl.invalidate();
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn click(&mut self, app: &mut App) {
        let Some(hit) = self.down.take() else { return };
        let Some(owner) = self.owner_component else {
            return;
        };
        app.with_taken(owner, |app, c| {
            if let Some(a) = c.downcast_mut::<DesktopAlert>() {
                a.window_hit(app, hit);
            } else if let Some(p) = c.downcast_mut::<PopupNotifier>() {
                p.window_hit(app, hit);
            } else if let Some(b) = c.downcast_mut::<crate::balloonhint::BalloonHint>() {
                b.window_hit(app, hit);
            }
        });
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let ct = &self.content;
        let w = self.ctl.width();
        let l = ct.layout(c, &info.font, w);
        let balloon = ct.stem.is_some();
        let back = if ct.color != Color::DEFAULT {
            ct.color
        } else if balloon {
            Color::System(SystemColor::InfoBk)
        } else {
            Color::WINDOW
        };
        let frame = crate::graphics::themed_color(
            Color::Rgb(118, 118, 118),
            Color::WINDOW,
            Color::WINDOW_TEXT,
            0.45,
        );
        let r = Rect::bounds(0, 0, w, self.ctl.height());
        let coarse = c.character_cell().is_some();
        if !coarse {
            c.fill_rect(r, info.color);
        }
        c.fill_rect(l.body, back);
        c.frame_rect(l.body, frame);
        if let Some(stem) = ct.stem
            && !coarse
        {
            let (x, y0, y1) = match stem {
                Stem::Top(x) => (x, l.body.top, 0),
                Stem::Bottom(x) => (x, l.body.bottom - 1, r.bottom - 1),
            };
            let x = x.clamp(STEM + 2, (w - 2 * STEM - 2).max(STEM + 2));
            let pts = [
                Point::new(x, y0),
                Point::new(x, y1),
                Point::new(x + STEM, y0),
            ];
            c.fill_polygon(&pts, back);
            c.line(Point::new(x, y0), Point::new(x, y1), frame, PenStyle::Solid);
            c.line(
                Point::new(x, y1),
                Point::new(x + STEM, y0),
                frame,
                PenStyle::Solid,
            );
        }
        if let Some(ir) = l.icon {
            match &ct.image {
                Some(img) if !coarse => c.draw_image(ir.top_left(), img),
                _ => draw_notify_icon(
                    c,
                    ir,
                    if ct.image.is_some() {
                        BalloonFlags::Info
                    } else {
                        ct.icon
                    },
                    &info.font,
                ),
            }
        }
        let tc = |set: Color| {
            if set == Color::DEFAULT {
                Color::WINDOW_TEXT
            } else {
                set
            }
        };
        if !ct.title.is_empty() {
            c.text_rect(
                l.title,
                &ct.title,
                &bold(&info.font),
                tc(ct.title_color),
                Alignment::LeftJustify,
                TextLayout::Top,
            );
        }
        for (lr, s) in &l.lines {
            c.text_rect(
                *lr,
                s,
                &info.font,
                tc(ct.text_color),
                Alignment::LeftJustify,
                TextLayout::Top,
            );
        }
        if let Some(cr) = l.close {
            let hot = self.ctl.mouse_over;
            if coarse {
                c.text_rect(
                    cr,
                    "x",
                    &info.font,
                    Color::GRAY_TEXT,
                    Alignment::Center,
                    TextLayout::Center,
                );
            } else {
                let col = if hot {
                    crate::graphics::themed_color(
                        Color::Rgb(64, 64, 64),
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.8,
                    )
                } else {
                    crate::graphics::themed_color(
                        Color::Rgb(140, 140, 140),
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.5,
                    )
                };
                let (a, b) = (cr.inflate(-4, -4), cr.inflate(-4, -4));
                c.line(
                    Point::new(a.left, a.top),
                    Point::new(b.right, b.bottom),
                    col,
                    PenStyle::Solid,
                );
                c.line(
                    Point::new(a.left, a.bottom - 1),
                    Point::new(b.right, b.top - 1),
                    col,
                    PenStyle::Solid,
                );
            }
        }
        for (br, s) in l.buttons.iter().zip(&ct.buttons) {
            crate::buttons::draw_button_face(
                c,
                *br,
                crate::buttons::FaceState {
                    enabled: true,
                    ..Default::default()
                },
            );
            c.text_rect(
                *br,
                s,
                &info.font,
                Color::BTN_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Opening and placing windows
// ---------------------------------------------------------------------------

/// `id`'s rectangle in screen coordinates (the top-level form's bounds
/// are its client area on the screen).
pub fn screen_rect_of(app: &App, id: ComponentId) -> Option<Rect> {
    let c = app.control(id)?;
    let mut root = id;
    while let Some(p) = app.control(root).and_then(|c| c.ctl().parent()) {
        root = p;
    }
    let rb = app.control(root)?.ctl().bounds();
    let b = c.ctl().bounds();
    let tl = match c.ctl().parent() {
        Some(p) => app.client_to_form(p, b.top_left()).offset(rb.left, rb.top),
        None => b.top_left(),
    };
    Some(Rect::bounds(tl.x, tl.y, b.width(), b.height()))
}

/// Opens a notification window for `owner` at `bounds` (screen
/// coordinates); returns its form.
pub fn open_window(
    app: &mut App,
    owner: ComponentId,
    content: NotifyContent,
    bounds: Rect,
    stacked: bool,
) -> ComponentId {
    open_window_with(app, owner, content, bounds, stacked, Default::default())
}

/// [`open_window`] with a transition: the window fades in (see
/// [`crate::transition`]).
pub fn open_window_with(
    app: &mut App,
    owner: ComponentId,
    content: NotifyContent,
    bounds: Rect,
    stacked: bool,
    transition: crate::transition::TransitionProps,
) -> ComponentId {
    let f = app.create::<Form>(None);
    {
        let form = &mut app[f];
        form.form.set_border_style(FormBorderStyle::None);
        form.form.set_form_style(FormStyle::StayOnTop);
        form.form.set_position(Position::Designed);
        form.form
            .ctl
            .set_bounds(bounds.left, bounds.top, bounds.width(), bounds.height());
    }
    let w = app.create_control::<NotifyWindow>(Some(f.id()), f.id());
    {
        let win = &mut app[w];
        win.owner_component = Some(owner);
        win.content = content;
        win.stacked = stacked;
        win.ctl.set_bounds(0, 0, bounds.width(), bounds.height());
    }
    crate::transition::show_window(app, f.id(), transition);
    if let Some(form) = app.form_mut(f.id()) {
        form.ctl_mut().set_visible(true);
    }
    app.sync();
    f.id()
}

/// Closes a window opened by [`open_window`] (at the next idle, so that it
/// can close itself from its own click).
pub fn close_window(app: &mut App, form: ComponentId) {
    if let Some(f) = app.form_mut(form) {
        f.ctl_mut().set_visible(false);
    }
    app.release(form);
}

/// [`close_window`] after a fade-out with `transition` (at once with
/// `ttNone`, reduced motion, or a widgetset that does not animate).
pub fn close_window_with(
    app: &mut App,
    form: ComponentId,
    transition: crate::transition::TransitionProps,
) {
    if crate::transition::hide_window(app, form, transition) {
        crate::transition::close_window_after(app, form, close_window);
    } else {
        close_window(app, form);
    }
}

/// The notification window of `form`.
pub fn window_of(app: &App, form: ComponentId) -> Option<&NotifyWindow> {
    let ch = app.control(form)?.ctl().children().first().copied()?;
    app.get::<NotifyWindow>(ch)
}

/// The screen rectangles of the stacked desktop alerts now shown.
pub fn stacked_rects(app: &App) -> Vec<Rect> {
    app.registry
        .iter()
        .filter_map(|(_, c)| {
            let w = c.downcast_ref::<NotifyWindow>()?;
            if !w.stacked {
                return None;
            }
            let form = w.ctl.parent()?;
            let fc = app.control(form)?;
            fc.ctl().visible().then(|| fc.ctl().bounds())
        })
        .collect()
}

crate::ccl_enum! {
    /// `TJvDesktopAlertPosition`: the corner an alert appears in.
    pub enum AlertLocation {
        TopLeft => "dapTopLeft",
        TopRight => "dapTopRight",
        BottomLeft => "dapBottomLeft",
        BottomRight => "dapBottomRight",
        DesktopCenter => "dapDesktopCenter",
    }
}

/// The gap between the screen edge and alerts, and between stacked alerts.
pub const ALERT_GAP: i32 = 8;

/// Where an alert of `size` goes in `work` at `location`, clear of the
/// alerts in `taken` (stacking away from the corner).
pub fn place_alert(work: Rect, size: Size, location: AlertLocation, taken: &[Rect]) -> Rect {
    let left_side = matches!(location, AlertLocation::TopLeft | AlertLocation::BottomLeft);
    let top_side = matches!(location, AlertLocation::TopLeft | AlertLocation::TopRight);
    let x = match location {
        AlertLocation::DesktopCenter => work.left + (work.width() - size.cx) / 2,
        _ if left_side => work.left + ALERT_GAP,
        _ => work.right - ALERT_GAP - size.cx,
    };
    let mut y = match location {
        AlertLocation::DesktopCenter => work.top + (work.height() - size.cy) / 2,
        _ if top_side => work.top + ALERT_GAP,
        _ => work.bottom - ALERT_GAP - size.cy,
    };
    // Move away from the corner past every alert in the way.
    for _ in 0..64 {
        let r = Rect::bounds(x, y, size.cx, size.cy);
        let Some(hit) = taken.iter().find(|t| !t.intersect(&r).is_empty()) else {
            return r;
        };
        y = if top_side {
            hit.bottom + ALERT_GAP
        } else {
            hit.top - ALERT_GAP - size.cy
        };
    }
    Rect::bounds(x, y, size.cx, size.cy)
}

// ---------------------------------------------------------------------------
// DesktopAlert
// ---------------------------------------------------------------------------

/// `OnButtonClick` of a [`DesktopAlert`].
#[derive(Clone, Debug, PartialEq)]
pub struct AlertButtonArgs {
    pub index: usize,
    pub caption: String,
}

/// `DesktopAlert`: `Execute` shows a toast in a corner of the screen.
/// Alerts shown together stack; each closes after `DisplayDuration`
/// milliseconds (not while the mouse is over it), on its close box, or
/// with `Close`.
#[derive(Debug)]
pub struct DesktopAlert {
    pub(crate) base: ComponentBase,
    pub(crate) header_text: String,
    pub(crate) message_text: String,
    pub(crate) image: Option<Image>,
    pub(crate) images: Option<ComponentId>,
    pub(crate) image_index: i32,
    pub(crate) icon: BalloonFlags,
    pub(crate) location: AlertLocation,
    pub(crate) display_duration: i32,
    pub(crate) width: i32,
    pub(crate) buttons: Strings,
    pub(crate) show_close_button: bool,
    pub(crate) color: Color,
    pub(crate) header_color: Color,
    pub(crate) auto_free: bool,
    pub(crate) close_on_click: bool,
    /// `Transition` / `TransitionDuration`: how the alert comes and goes.
    pub(crate) transition: crate::transition::TransitionProps,
    window: Option<ComponentId>,
    deadline: Option<Instant>,
    pub on_show: Event<()>,
    pub on_close: Event<()>,
    pub on_message_click: Event<()>,
    pub on_button_click: Event<AlertButtonArgs>,
}

impl Default for DesktopAlert {
    fn default() -> Self {
        DesktopAlert {
            base: ComponentBase::default(),
            header_text: String::new(),
            message_text: String::new(),
            image: None,
            images: None,
            image_index: -1,
            icon: BalloonFlags::None,
            location: AlertLocation::BottomRight,
            display_duration: 5000,
            width: 329,
            buttons: Strings::new(),
            show_close_button: true,
            color: Color::DEFAULT,
            header_color: Color::DEFAULT,
            auto_free: false,
            close_on_click: true,
            transition: Default::default(),
            window: None,
            deadline: None,
            on_show: Event::new(),
            on_close: Event::new(),
            on_message_click: Event::new(),
            on_button_click: Event::new(),
        }
    }
}

crate::impl_component!(DesktopAlert, class = "DesktopAlert", base = base);

impl DesktopAlert {
    crate::property! {
        /// `HeaderText`: the bold first line.
        header_text, set_header_text: String;
        /// `MessageText`: the message, wrapped.
        message_text, set_message_text: String;
        /// `Images`: the image list `ImageIndex` picks from.
        images, set_images: Option<ComponentId>;
        /// `ImageIndex`: the picture in `Images`; -1 for none.
        image_index, set_image_index: i32;
        /// `Icon`: a standard symbol when there is no picture.
        icon, set_icon: BalloonFlags;
        /// `Location`: the corner the alert appears in.
        location, set_location: AlertLocation;
        /// `DisplayDuration`: milliseconds until it closes; 0 keeps it open.
        display_duration, set_display_duration: i32;
        /// `Width` of the alert window in pixels.
        width, set_width: i32;
        /// `ShowCloseButton`: a close box in the top right corner.
        show_close_button, set_show_close_button: bool;
        /// `Color`: the background (`clDefault`: white).
        color, set_color: Color;
        /// `HeaderColor`: the color of the header text.
        header_color, set_header_color: Color;
        /// `AutoFree`: the component frees itself once the alert closes.
        auto_free, set_auto_free: bool;
        /// `CloseOnClick`: a click on the message closes the alert.
        close_on_click, set_close_on_click: bool;
    }
    /// `Image`: a picture beside the text.
    pub fn image(&self) -> Option<&Image> {
        self.image.as_ref()
    }
    pub fn set_image(&mut self, img: Option<Image>) {
        self.image = img;
    }
    /// `Buttons`: the captions of buttons along the bottom.
    pub fn buttons(&self) -> &Strings {
        &self.buttons
    }
    pub fn buttons_mut(&mut self) -> &mut Strings {
        &mut self.buttons
    }
    /// `Transition`: how the window comes and goes (`ttFade`: fades in and
    /// out; the slides also move it a little; `ttNone`: at once).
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
    /// The alert's window while it is shown.
    pub fn window(&self) -> Option<ComponentId> {
        self.window
    }
    /// `Showing`.
    pub fn showing(&self) -> bool {
        self.window.is_some()
    }
    fn content(&self, app: &App) -> NotifyContent {
        let listed = self
            .images
            .and_then(|i| app.get::<ImageList>(i))
            .and_then(|il| il.get(self.image_index))
            .cloned();
        NotifyContent {
            title: self.header_text.clone(),
            text: self.message_text.clone(),
            image: listed.or_else(|| self.image.clone()),
            icon: self.icon,
            buttons: self.buttons.to_vec(),
            close_button: self.show_close_button,
            color: self.color,
            title_color: self.header_color,
            text_color: Color::DEFAULT,
            stem: None,
        }
    }
    /// `Execute`: shows the alert (again, if it is shown).
    pub fn execute(&mut self, app: &mut App) {
        if let Some(w) = self.window.take() {
            close_window(app, w);
        }
        let content = self.content(app);
        let size = content
            .layout(app.metrics(), &Font::default(), self.width)
            .size;
        let size = Size::new(size.cx, size.cy.max(76));
        let work = app.work_areas().first().copied().unwrap_or_default();
        let at = place_alert(work, size, self.location, &stacked_rects(app));
        let id = self.base.id();
        self.window = Some(open_window_with(
            app,
            id,
            content,
            at,
            true,
            self.transition,
        ));
        self.restart_timer();
        crate::fire!(self.on_show, app, self, &mut ());
    }
    fn restart_timer(&mut self) {
        self.deadline = (self.display_duration > 0)
            .then(|| Instant::now() + Duration::from_millis(self.display_duration as u64));
    }
    /// `Close`: hides the alert (`OnClose`; `AutoFree` frees the component).
    pub fn close(&mut self, app: &mut App) {
        let Some(w) = self.window.take() else { return };
        self.deadline = None;
        close_window_with(app, w, self.transition);
        crate::fire!(self.on_close, app, self, &mut ());
        if self.auto_free {
            app.release(self.base.id());
        }
    }
    pub(crate) fn window_hit(&mut self, app: &mut App, hit: NotifyHit) {
        match hit {
            NotifyHit::Close => self.close(app),
            NotifyHit::Button(i) => {
                let mut args = AlertButtonArgs {
                    index: i,
                    caption: self.buttons.get(i).unwrap_or("").to_string(),
                };
                crate::fire!(self.on_button_click, app, self, &mut args);
                self.close(app);
            }
            NotifyHit::Body => {
                crate::fire!(self.on_message_click, app, self, &mut ());
                if self.close_on_click {
                    self.close(app);
                }
            }
        }
    }
}

impl Component for DesktopAlert {
    fn wants_idle(&self) -> bool {
        self.window.is_some()
    }
    fn idle(&mut self, app: &mut App) {
        let Some(w) = self.window else { return };
        if !app.exists(w) {
            self.window = None;
            return;
        }
        // Not while the user is reading it with the mouse on it.
        if window_of(app, w).is_some_and(|win| win.ctl.mouse_over) {
            self.restart_timer();
            return;
        }
        if self.deadline.is_some_and(|d| Instant::now() >= d) {
            self.close(app);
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
        if let Some(w) = self.window.take() {
            close_window(app, w);
        }
    }
}

crate::published! {
    impl DesktopAlert {
        @base base;
        HeaderText: Str (header_text, set_header_text);
        MessageText: Str (message_text, set_message_text);
        Image: Picture (image, set_image);
        Images: Ref (images, set_images);
        ImageIndex: Int (image_index, set_image_index);
        Icon: Ident (icon, set_icon);
        Location: Ident (location, set_location);
        DisplayDuration: Int (display_duration, set_display_duration);
        Width: Int (width, set_width);
        Buttons: Strings { get(s) s.buttons.to_vec(); set(s, v) s.buttons.set_from_vec(v); }
        ShowCloseButton: Bool (show_close_button, set_show_close_button);
        Color: Color (color, set_color);
        HeaderColor: Color (header_color, set_header_color);
        AutoFree: Bool (auto_free, set_auto_free);
        CloseOnClick: Bool (close_on_click, set_close_on_click);
        Transition: Ident { get(s) s.transition.kind; set(s, v) s.transition.kind = v; }
        TransitionDuration: Int { get(s) s.transition.duration; set(s, v) s.transition.duration = v; }
        OnShow: Event (on_show);
        OnClose: Event (on_close);
        OnMessageClick: Event (on_message_click);
        OnButtonClick: Event (on_button_click);
    }
}

// ---------------------------------------------------------------------------
// PopupNotifier
// ---------------------------------------------------------------------------

/// `PopupNotifier` (LCL): a title, text and icon in a small window with a
/// close box.  `Show` puts it in the bottom right corner, `ShowAtPos`
/// anywhere; it stays until closed (or `HideAfter` milliseconds pass).
#[derive(Debug)]
pub struct PopupNotifier {
    pub(crate) base: ComponentBase,
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) icon: Option<Image>,
    pub(crate) color: Color,
    pub(crate) width: i32,
    pub(crate) hide_after: i32,
    visible: bool,
    /// `Transition` / `TransitionDuration`: how the window comes and goes.
    pub(crate) transition: crate::transition::TransitionProps,
    window: Option<ComponentId>,
    /// `Visible` changed in a setter (no App): applied at the next idle.
    pending: bool,
    deadline: Option<Instant>,
    pub on_close: Event<()>,
}

impl Default for PopupNotifier {
    fn default() -> Self {
        PopupNotifier {
            base: ComponentBase::default(),
            title: String::new(),
            text: String::new(),
            icon: None,
            color: Color::Rgb(255, 255, 225),
            width: 300,
            hide_after: 0,
            visible: false,
            transition: Default::default(),
            window: None,
            pending: false,
            deadline: None,
            on_close: Event::new(),
        }
    }
}

crate::impl_component!(PopupNotifier, class = "PopupNotifier", base = base);

impl PopupNotifier {
    crate::property! {
        /// `Title`: the bold first line.
        title, set_title: String;
        /// `Text`: the message, wrapped.
        text, set_text: String;
        /// `Color`: the background.
        color, set_color: Color;
        /// `Width` of the window in pixels.
        width, set_width: i32;
        /// `HideAfter`: milliseconds until it closes itself; 0 never.
        hide_after, set_hide_after: i32;
    }
    /// `Icon`.
    pub fn icon(&self) -> Option<&Image> {
        self.icon.as_ref()
    }
    pub fn set_icon(&mut self, img: Option<Image>) {
        self.icon = img;
    }
    /// `Visible`: shown (at the next idle when set from a property).
    pub fn visible(&self) -> bool {
        self.visible
    }
    pub fn set_visible(&mut self, v: bool) {
        if v != self.visible {
            self.visible = v;
            self.pending = true;
        }
    }
    /// `Transition`: how the window comes and goes (`ttFade`: fades in and
    /// out; the slides also move it a little; `ttNone`: at once).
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
    /// The window while shown.
    pub fn window(&self) -> Option<ComponentId> {
        self.window
    }
    fn content(&self) -> NotifyContent {
        NotifyContent {
            title: self.title.clone(),
            text: self.text.clone(),
            image: self.icon.clone(),
            close_button: true,
            color: self.color,
            ..Default::default()
        }
    }
    /// `Show`: in the bottom right corner of the screen.
    pub fn show(&mut self, app: &mut App) {
        let size = self
            .content()
            .layout(app.metrics(), &Font::default(), self.width)
            .size;
        let work = app.work_areas().first().copied().unwrap_or_default();
        let at = place_alert(work, size, AlertLocation::BottomRight, &stacked_rects(app));
        self.show_at_pos(app, at.left, at.top);
    }
    /// `ShowAtPos`: with its top left corner at `x, y` on the screen.
    pub fn show_at_pos(&mut self, app: &mut App, x: i32, y: i32) {
        if let Some(w) = self.window.take() {
            close_window(app, w);
        }
        let content = self.content();
        let size = content
            .layout(app.metrics(), &Font::default(), self.width)
            .size;
        let id = self.base.id();
        self.window = Some(open_window_with(
            app,
            id,
            content,
            Rect::bounds(x, y, size.cx, size.cy),
            false,
            self.transition,
        ));
        self.visible = true;
        self.pending = false;
        self.deadline = (self.hide_after > 0)
            .then(|| Instant::now() + Duration::from_millis(self.hide_after as u64));
    }
    /// `Hide` (`OnClose`).
    pub fn hide(&mut self, app: &mut App) {
        self.visible = false;
        self.pending = false;
        self.deadline = None;
        if let Some(w) = self.window.take() {
            close_window_with(app, w, self.transition);
            crate::fire!(self.on_close, app, self, &mut ());
        }
    }
    pub(crate) fn window_hit(&mut self, app: &mut App, hit: NotifyHit) {
        if hit == NotifyHit::Close {
            self.hide(app);
        }
    }
}

impl Component for PopupNotifier {
    fn wants_idle(&self) -> bool {
        self.pending || self.window.is_some()
    }
    fn idle(&mut self, app: &mut App) {
        if self.base.is_designing() {
            self.pending = false;
            return;
        }
        if std::mem::take(&mut self.pending) {
            if self.visible {
                self.show(app)
            } else {
                self.hide(app)
            }
            return;
        }
        if self.window.is_some_and(|w| !app.exists(w)) {
            self.window = None;
            self.visible = false;
        }
        if self.deadline.is_some_and(|d| Instant::now() >= d)
            && !self
                .window
                .and_then(|w| window_of(app, w))
                .is_some_and(|w| w.ctl.mouse_over)
        {
            self.hide(app);
        }
    }
    fn before_destruction(&mut self, app: &mut App) {
        if let Some(w) = self.window.take() {
            close_window(app, w);
        }
    }
}

crate::published! {
    impl PopupNotifier {
        @base base;
        Title: Str (title, set_title);
        Text: Str (text, set_text);
        Icon: Picture (icon, set_icon);
        Color: Color (color, set_color);
        Width: Int (width, set_width);
        HideAfter: Int (hide_after, set_hide_after);
        Visible: Bool (visible, set_visible);
        Transition: Ident { get(s) s.transition.kind; set(s, v) s.transition.kind = v; }
        TransitionDuration: Int { get(s) s.transition.duration; set(s, v) s.transition.duration = v; }
        OnClose: Event (on_close);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<DesktopAlert>();
    classes.register::<PopupNotifier>();
    crate::event::register_args_type::<AlertButtonArgs>("ccl::notifier::AlertButtonArgs");
}
