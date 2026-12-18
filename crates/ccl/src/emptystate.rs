//! `EmptyState`: what a list, a search or a page shows when there is
//! nothing in it: an icon (or a picture), a title, a line or two of text
//! and an optional action button, centered.

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, Image, TextMetrics, round_rect_path};
use crate::messages::*;
use crate::types::*;

/// Words of `text` in lines no wider than `width` (a word wider than that
/// gets a line of its own); explicit line breaks are kept.
pub fn wrap_text(m: &dyn TextMetrics, text: &str, font: &Font, width: i32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && m.text_width(&candidate, font) > width {
                out.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = candidate;
            }
        }
        out.push(line);
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out
}

/// Where the parts of an [`EmptyState`] go (client coordinates).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmptyStateLayout {
    /// The icon or picture (empty when there is no room).
    pub icon: Rect,
    pub title: Vec<(Rect, String)>,
    pub text: Vec<(Rect, String)>,
    pub button: Option<Rect>,
}

/// `EmptyState`.  The button shows when `ActionCaption` (or the caption of
/// the linked `Action`) is not empty; a click on it, or Enter or Space
/// while the control has the focus, fires `OnAction` and executes the
/// `Action`.
#[derive(Debug)]
pub struct EmptyState {
    pub ctl: ControlBase,
    pub(crate) icon_name: String,
    picture: Option<Image>,
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) action_caption: String,
    pub(crate) icon_size: i32,
    /// The linked action's caption and whether it is enabled.
    action_state: Option<(String, bool)>,
    hover: crate::visuals::HoverFade,
    down: bool,
    /// A mouse press and release ended on the button (`Some(true)`) or
    /// elsewhere in the control (`Some(false)`); the click that follows
    /// uses it.
    mouse_click: Option<bool>,
    pub on_action: Event<()>,
}

impl Default for EmptyState {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(320, 240);
        ctl.tab_stop = true;
        EmptyState {
            ctl,
            icon_name: "inbox".into(),
            picture: None,
            title: "Nothing here yet".into(),
            text: "When there is something to show, it appears here.".into(),
            action_caption: String::new(),
            icon_size: 48,
            action_state: None,
            hover: crate::visuals::HoverFade::new(),
            down: false,
            mouse_click: None,
            on_action: Event::new(),
        }
    }
}

const GAP_ICON: i32 = 14;
const GAP_TEXT: i32 = 6;
const GAP_BUTTON: i32 = 18;

impl EmptyState {
    crate::property! {
        /// `IconName`: the icon drawn above the title (`ccl::iconhook`;
        /// `Picture` replaces it).
        icon_name, set_icon_name: String => Dirty::PAINT;
        /// `Title`.
        title, set_title: String => Dirty::PAINT;
        /// `Text`: wrapped and centered under the title.
        text, set_text: String => Dirty::PAINT;
        /// `ActionCaption`: the button's caption; empty hides it.
        action_caption, set_action_caption: String => Dirty::PAINT;
        /// `IconSize`: the icon's size in pixels.
        icon_size, set_icon_size: i32 => Dirty::PAINT;
    }
    /// `Picture`: shown instead of the icon.
    pub fn picture(&self) -> Option<&Image> {
        self.picture.as_ref()
    }
    pub fn set_picture(&mut self, img: Option<Image>) {
        self.picture = img.filter(|i| !i.is_empty());
        self.ctl.invalidate();
    }
    /// The button's caption: `ActionCaption`, else the action's.
    pub fn button_caption(&self) -> String {
        if !self.action_caption.is_empty() {
            return self.action_caption.clone();
        }
        self.action_state
            .as_ref()
            .map(|(c, _)| c.replace('&', ""))
            .unwrap_or_default()
    }
    /// Whether the button shows.
    pub fn has_button(&self) -> bool {
        !self.button_caption().is_empty()
    }
    /// Whether the button works (the control and the action are enabled).
    pub fn button_enabled(&self) -> bool {
        self.ctl.enabled() && self.action_state.as_ref().is_none_or(|(_, e)| *e)
    }
    fn title_font(font: &Font) -> Font {
        let mut f = font.clone().with_style(FontStyle::Bold);
        f.size = font.size.max(9) * 4 / 3;
        f
    }
    /// The layout for `font` measured with `m`.
    pub fn layout(&self, m: &dyn TextMetrics, font: &Font) -> EmptyStateLayout {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let pad = 16;
        let tw = (w - 2 * pad).clamp(1, 460);
        let tf = Self::title_font(font);
        let title = if self.title.is_empty() {
            Vec::new()
        } else {
            wrap_text(m, &self.title, &tf, tw)
        };
        let text = if self.text.is_empty() {
            Vec::new()
        } else {
            wrap_text(m, &self.text, font, tw)
        };
        let (th, lh) = (m.text_height(&tf), m.text_height(font));
        let caption = self.button_caption();
        let button = (!caption.is_empty()).then(|| {
            Size::new(
                (m.text_width(&caption, font) + 40).min(w - 2 * pad).max(40),
                lh + 14,
            )
        });
        let has_pic = self.picture.is_some() || !self.icon_name.is_empty();
        let text_h = title.len() as i32 * th
            + if title.is_empty() || text.is_empty() {
                0
            } else {
                GAP_TEXT
            }
            + text.len() as i32 * lh;
        let rest = text_h + button.map_or(0, |b| b.cy + if text_h > 0 { GAP_BUTTON } else { 0 });
        // The icon shrinks, then goes, when the control is short.
        let mut icon = if has_pic {
            self.picture.as_ref().map_or(self.icon_size, |p| {
                p.height.min(self.icon_size.max(p.height).min(128))
            })
        } else {
            0
        };
        let room = h - 2 * pad - rest - if rest > 0 { GAP_ICON } else { 0 };
        if icon > room {
            icon = if room >= 20 { room } else { 0 };
        }
        let total = rest
            + if icon > 0 {
                icon + if rest > 0 { GAP_ICON } else { 0 }
            } else {
                0
            };
        let mut y = ((h - total) / 2).max(0);
        let mut out = EmptyStateLayout::default();
        if icon > 0 {
            let iw = self.picture.as_ref().map_or(icon, |p| {
                if p.height > 0 {
                    p.width * icon / p.height
                } else {
                    icon
                }
            });
            out.icon = Rect::bounds((w - iw) / 2, y, iw, icon);
            y += icon + if rest > 0 { GAP_ICON } else { 0 };
        }
        for l in title {
            out.title.push((Rect::bounds(pad, y, w - 2 * pad, th), l));
            y += th;
        }
        if !out.title.is_empty() && !text.is_empty() {
            y += GAP_TEXT;
        }
        for l in text {
            out.text.push((Rect::bounds(pad, y, w - 2 * pad, lh), l));
            y += lh;
        }
        if let Some(b) = button {
            if text_h > 0 {
                y += GAP_BUTTON;
            }
            out.button = Some(Rect::bounds((w - b.cx) / 2, y, b.cx, b.cy));
        }
        out
    }
    /// The button's rectangle with `app`'s metrics and the control's font.
    pub fn button_rect(&self, app: &App) -> Option<Rect> {
        self.layout(app.metrics(), &app.effective_font(self.ctl.base.id()))
            .button
    }
    /// The button's work: `OnAction`, then the linked `Action`.  Nothing
    /// when the button is hidden or disabled.
    pub fn activate(&mut self, app: &mut App) -> bool {
        if !self.has_button() || !self.button_enabled() {
            return false;
        }
        crate::fire!(self.on_action, app, self, &mut ());
        if let Some(a) = self.ctl.action {
            app.execute_action(a);
        }
        true
    }
    fn hit_button(&self, app: &App, x: i32, y: i32) -> bool {
        self.button_rect(app)
            .is_some_and(|r| r.contains(Point::new(x, y)))
    }
}

crate::impl_component!(EmptyState, class = "EmptyState", control = ctl);
impl Component for EmptyState {}

/// The colors of an accent button: fill, text.
fn accent_button(
    hot: f64,
    down: bool,
    enabled: bool,
    back: Color,
) -> (Color, Color, Option<Color>) {
    if crate::visuals::hc() {
        return if !enabled {
            (back, Color::GRAY_TEXT, Some(Color::GRAY_TEXT))
        } else if down || hot >= 0.5 {
            (Color::HIGHLIGHT, Color::HIGHLIGHT_TEXT, None)
        } else {
            (Color::BTN_FACE, Color::BTN_TEXT, Some(Color::WINDOW_TEXT))
        };
    }
    if !enabled {
        let t = if crate::styles::is_dark() {
            Color::WHITE
        } else {
            Color::BLACK
        };
        return (crate::visuals::mix(back, t, 0.1), Color::GRAY_TEXT, None);
    }
    let dark = crate::styles::is_dark();
    let accent = if dark {
        crate::graphics::blend_colors(Color::ACCENT, Color::WHITE, 0.3)
    } else {
        Color::ACCENT
    };
    let toward = if dark { Color::WHITE } else { Color::BLACK };
    let fill = crate::visuals::mix(accent, toward, if down { 0.22 } else { 0.12 * hot });
    let (r, g, b) = crate::graphics::color_to_rgb(fill);
    let lum = 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b);
    (
        fill,
        if lum > 150.0 {
            Color::BLACK
        } else {
            Color::WHITE
        },
        None,
    )
}

impl Control for EmptyState {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        self.has_button()
    }
    fn action_changed(&mut self, _app: &mut App, action: &crate::actnlist::ActionSnapshot) {
        self.action_state = Some((action.caption.clone(), action.enabled));
        self.ctl.invalidate();
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        self.mouse_click = None;
        if args.button == MouseButton::Left
            && self.button_enabled()
            && self.hit_button(app, args.x, args.y)
        {
            self.down = true;
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        let on = self.down && self.hit_button(app, args.x, args.y);
        if std::mem::take(&mut self.down) {
            self.ctl.invalidate();
        }
        let inside =
            args.x >= 0 && args.y >= 0 && args.x < self.ctl.width() && args.y < self.ctl.height();
        self.mouse_click = inside.then_some(on);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hot = self.hit_button(app, args.x, args.y).then_some(0);
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, hot);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    /// A click on the button (or `Click` from code) activates it; `OnClick`
    /// fires for any click.
    fn click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_click, app, self, &mut ());
        if self.mouse_click.take().unwrap_or(true) {
            self.activate(app);
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if matches!(args.key, Some(VirtualKey::SPACE) | Some(VirtualKey::RETURN))
            && self.has_button()
        {
            args.key = None;
            self.activate(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let l = self.layout(c, &info.font);
        let hc = crate::visuals::hc();
        let text = if info.font.color == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            info.font.color
        };
        let (title_c, body_c, icon_c) = if hc {
            (Color::WINDOW_TEXT, Color::WINDOW_TEXT, Color::WINDOW_TEXT)
        } else if !info.enabled {
            (Color::GRAY_TEXT, Color::GRAY_TEXT, Color::GRAY_TEXT)
        } else {
            (
                text,
                crate::visuals::mix(text, info.color, 0.32),
                crate::visuals::mix(text, info.color, 0.5),
            )
        };
        if !l.icon.is_empty() {
            match &self.picture {
                Some(p) if c.character_cell().is_none() => {
                    if p.size() == l.icon.size() {
                        c.draw_image(l.icon.top_left(), p);
                    } else {
                        c.draw_image_ex(
                            l.icon,
                            p,
                            Rect::new(0, 0, p.width, p.height),
                            255,
                            crate::graphics::ImageFilter::Bilinear,
                        );
                    }
                }
                _ => {
                    // Its own color (`inbox|clAccent`), except when
                    // disabled or in high contrast.
                    let name = if hc || !info.enabled {
                        self.icon_name.split('|').next().unwrap_or_default()
                    } else {
                        &self.icon_name
                    };
                    crate::iconhook::draw_icon(c, name, l.icon, icon_c);
                }
            }
        }
        let tf = Self::title_font(&info.font);
        for (tr, s) in &l.title {
            c.text_rect(*tr, s, &tf, title_c, Alignment::Center, TextLayout::Center);
        }
        for (tr, s) in &l.text {
            c.text_rect(
                *tr,
                s,
                &info.font,
                body_c,
                Alignment::Center,
                TextLayout::Center,
            );
        }
        if let Some(b) = l.button {
            let enabled = info.enabled && self.button_enabled();
            let hot = if enabled { self.hover.level(0) } else { 0.0 };
            let (fill, tc, frame) = accent_button(hot, self.down, enabled, info.color);
            let caption = self.button_caption();
            if c.character_cell().is_some() {
                c.text_rect(
                    b,
                    &format!("[ {caption} ]"),
                    &info.font,
                    text,
                    Alignment::Center,
                    TextLayout::Center,
                );
                return;
            }
            let rad = if crate::visuals::ml::on() {
                f64::from(b.height()) / 2.0
            } else {
                4.0
            };
            let (bl, bt, br, bb) = (
                f64::from(b.left),
                f64::from(b.top),
                f64::from(b.right),
                f64::from(b.bottom),
            );
            let old = c.set_antialias(true);
            if let Some(f) = frame {
                c.fill_path(
                    &[round_rect_path(bl, bt, br, bb, rad, rad)],
                    f,
                    FillRule::NonZero,
                );
                c.fill_path(
                    &[round_rect_path(
                        bl + 1.0,
                        bt + 1.0,
                        br - 1.0,
                        bb - 1.0,
                        rad - 1.0,
                        rad - 1.0,
                    )],
                    fill,
                    FillRule::NonZero,
                );
            } else {
                c.fill_path(
                    &[round_rect_path(bl, bt, br, bb, rad, rad)],
                    fill,
                    FillRule::NonZero,
                );
            }
            c.set_antialias(old);
            c.text_rect(
                b,
                &caption,
                &info.font,
                tc,
                Alignment::Center,
                TextLayout::Center,
            );
            crate::visuals::focus_ring(c, info, b.inflate(3, 3), 7);
        }
    }
}

crate::published! {
    impl EmptyState {
        @base ctl;
        IconName: Str (icon_name, set_icon_name);
        IconSize: Int (icon_size, set_icon_size);
        Picture: Picture (picture, set_picture);
        Title: Str (title, set_title);
        Text: Str (text, set_text);
        ActionCaption: Str (action_caption, set_action_caption);
        OnAction: Event (on_action);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<EmptyState>();
}

/// Named by its title, described by its text; the button is an item that
/// a screen reader can press.
#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    use crate::access::AccessibleRole as R;
    use crate::access::tree::{
        AccessAction, AccessActions, AccessibleItem, set_class_accessible_action,
        set_class_accessible_items,
    };
    crate::access::set_class_accessible_info::<EmptyState>(|e, _app, info| {
        // A compact empty state is one sentence (no title): that is its name.
        if info.name.is_empty() {
            info.name = if e.title.is_empty() {
                e.text.clone()
            } else {
                e.title.clone()
            };
        }
        if info.description.is_empty() && !e.title.is_empty() {
            info.description = e.text.clone();
        }
    });
    set_class_accessible_items::<EmptyState>(|e, app, out| {
        if let Some(b) = e.button_rect(app) {
            let mut it = AccessibleItem::new(0, R::PushButton, e.button_caption())
                .with_bounds(b)
                .with_actions(AccessActions::CLICK);
            it.states.unavailable = !e.button_enabled();
            it.states.focused = e.ctl.focused;
            out.push(it);
        }
    });
    set_class_accessible_action::<EmptyState>(|e, app, _item, a| {
        Some(*a == AccessAction::Click && e.activate(app))
    });
}
