//! `KpiCard`: one key figure on a card: a title, the value large, its
//! change (an arrow and a signed figure, colored good or bad), a caption,
//! an icon and a sparkline of its history.

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::graphics::{Canvas, TextMetrics};
use crate::messages::*;
use crate::types::*;

use super::draw;
use super::sparkline::{SparkStyle, SparklineKind, paint_spark};

/// What the designer shows on a card that has neither value nor history.
const SAMPLE_HISTORY: [f64; 12] = [
    42.0, 45.0, 44.0, 49.0, 47.0, 52.0, 50.0, 55.0, 54.0, 58.0, 57.0, 61.0,
];

/// The card's inner margin.
pub const PADDING: i32 = 16;

/// `KpiCard`.  A click (or Space/Enter when focused) fires `OnClick`
/// (drill down).
#[derive(Debug)]
pub struct KpiCard {
    pub ctl: ControlBase,
    pub(crate) title: String,
    pub(crate) value: f64,
    pub(crate) value_format: String,
    /// `ValueText`: shown instead of the formatted value when set.
    pub(crate) value_text: String,
    pub(crate) show_delta: bool,
    pub(crate) delta: f64,
    pub(crate) delta_format: String,
    /// `HigherIsBetter`: a rise is good (green); off for costs, errors.
    pub(crate) higher_is_better: bool,
    pub(crate) delta_caption: String,
    values: Vec<f64>,
    pub(crate) spark_kind: SparklineKind,
    pub(crate) spark_color: Color,
    pub(crate) icon_name: String,
    /// `clDefault`: the accent color.
    pub(crate) icon_color: Color,
    /// `ShowBorder`: the card's outline and face (off: flat on its parent).
    pub(crate) show_border: bool,
    hover: crate::visuals::HoverFade,
    pressed: bool,
}

impl Default for KpiCard {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(240, 140);
        ctl.tab_stop = true;
        KpiCard {
            ctl,
            title: String::new(),
            value: 0.0,
            value_format: "#,##0".into(),
            value_text: String::new(),
            show_delta: true,
            delta: 0.0,
            delta_format: "+0.0%".into(),
            higher_is_better: true,
            delta_caption: String::new(),
            values: Vec::new(),
            spark_kind: SparklineKind::Area,
            spark_color: Color::DEFAULT,
            icon_name: String::new(),
            icon_color: Color::DEFAULT,
            show_border: true,
            hover: crate::visuals::HoverFade::new(),
            pressed: false,
        }
    }
}

/// Whether a change is good, bad or neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trend {
    Up,
    Down,
    Flat,
}

/// The parts of a card (client coordinates).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KpiLayout {
    pub title: Rect,
    pub icon: Rect,
    pub value: Rect,
    pub delta: Rect,
    pub spark: Rect,
}

fn scaled(font: &Font, factor: f64, bold: bool) -> Font {
    let base = if font.size > 0 { font.size } else { 9 };
    let mut f = Font {
        size: ((base as f64) * factor).round().max(6.0) as i32,
        ..font.clone()
    };
    if bold {
        f.style.include(FontStyle::Bold);
    }
    f
}

impl KpiCard {
    crate::property! {
        /// `Title`: what the figure is (`Revenue`).
        title, set_title: String => Dirty::PAINT;
        /// `Value`.
        value, set_value: f64 => Dirty::PAINT;
        /// `ValueFormat`: a `FormatFloat` pattern (`$#,##0`, `0.0%`, `compact`).
        value_format, set_value_format: String => Dirty::PAINT;
        /// `ValueText`: shown instead of the formatted `Value` when set.
        value_text, set_value_text: String => Dirty::PAINT;
        /// `ShowDelta`: the change line.
        show_delta, set_show_delta: bool => Dirty::PAINT;
        /// `Delta`: the change (a fraction for the default `+0.0%`).
        delta, set_delta: f64 => Dirty::PAINT;
        /// `DeltaFormat`: a `FormatFloat` pattern for `Delta`.
        delta_format, set_delta_format: String => Dirty::PAINT;
        /// `HigherIsBetter`: a rise is good; off for costs and errors.
        higher_is_better, set_higher_is_better: bool => Dirty::PAINT;
        /// `DeltaCaption`: after the change (`vs last month`).
        delta_caption, set_delta_caption: String => Dirty::PAINT;
        /// `SparkKind`: how the history is drawn.
        spark_kind, set_spark_kind: SparklineKind => Dirty::PAINT;
        /// `SparkColor` (`clDefault`: the first data color).
        spark_color, set_spark_color: Color => Dirty::PAINT;
        /// `IconName`: a bundled icon (`dollar-sign`, `users`).
        icon_name, set_icon_name: String => Dirty::PAINT;
        /// `IconColor` (`clDefault`: the accent).
        icon_color, set_icon_color: Color => Dirty::PAINT;
        /// `ShowBorder`: the card's face and outline.
        show_border, set_show_border: bool => Dirty::PAINT;
    }
    /// The history the sparkline shows.
    pub fn values(&self) -> &[f64] {
        &self.values
    }
    pub fn set_values(&mut self, v: &[f64]) {
        self.values = v.iter().copied().filter(|x| x.is_finite()).collect();
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    /// `Values` as text (`3, 5, 2`).
    pub fn values_text(&self) -> String {
        super::values_text(&self.values)
    }
    pub fn set_values_text(&mut self, s: &str) {
        self.set_values(&super::parse_values(s));
    }
    fn sample(&self) -> bool {
        self.ctl.is_designing()
            && self.values.is_empty()
            && self.value == 0.0
            && self.value_text.is_empty()
    }
    fn shown_values(&self) -> &[f64] {
        if self.sample() {
            &SAMPLE_HISTORY
        } else {
            &self.values
        }
    }
    /// The value as shown.
    pub fn display_value(&self) -> String {
        if !self.value_text.is_empty() {
            return self.value_text.clone();
        }
        let v = if self.sample() { 61_250.0 } else { self.value };
        super::format_value(v, &self.value_format)
    }
    fn shown_delta(&self) -> f64 {
        if self.sample() { 0.124 } else { self.delta }
    }
    /// The change as shown (`+12.4%`).
    pub fn display_delta(&self) -> String {
        super::format_value(self.shown_delta(), &self.delta_format)
    }
    /// Which way the change goes.
    pub fn trend(&self) -> Trend {
        let d = self.shown_delta();
        if d > 1e-12 {
            Trend::Up
        } else if d < -1e-12 {
            Trend::Down
        } else {
            Trend::Flat
        }
    }
    /// Whether the change is good news (`None`: no change).
    pub fn is_good(&self) -> Option<bool> {
        match self.trend() {
            Trend::Up => Some(self.higher_is_better),
            Trend::Down => Some(!self.higher_is_better),
            Trend::Flat => None,
        }
    }
    /// Where the parts go: title and icon on top, the value, the change,
    /// the sparkline filling the rest.
    pub fn layout(&self, m: &dyn TextMetrics, font: &Font) -> KpiLayout {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let inner = Rect::new(PADDING, PADDING - 2, w - PADDING, h - PADDING + 2);
        let th = m.text_height(font).max(14);
        let icon = if self.icon_name.is_empty() {
            Rect::default()
        } else {
            Rect::bounds(inner.right - 32, inner.top, 32, 32)
        };
        let title = Rect::new(
            inner.left,
            inner.top,
            if icon.is_empty() {
                inner.right
            } else {
                icon.left - 8
            },
            inner.top + th + 2,
        );
        let big = scaled(font, 2.2, true);
        let vh = m.text_height(&big);
        let top = title.bottom + 4;
        // Beside the icon while level with it.
        let right = if !icon.is_empty() && top < icon.bottom {
            icon.left - 8
        } else {
            inner.right
        };
        let value = Rect::new(inner.left, top, right.max(inner.left + 10), top + vh);
        let delta = if self.show_delta {
            Rect::new(
                inner.left,
                value.bottom + 2,
                inner.right,
                value.bottom + 4 + th,
            )
        } else {
            Rect::new(inner.left, value.bottom, inner.right, value.bottom)
        };
        let spark_top = delta.bottom + 10;
        let spark = if self.shown_values().is_empty() || inner.bottom - spark_top < 14 {
            Rect::default()
        } else {
            Rect::new(inner.left, spark_top, inner.right, inner.bottom)
        };
        KpiLayout {
            title,
            icon,
            value,
            delta,
            spark,
        }
    }
    /// What a screen reader is told: title, value, change.
    pub fn accessible_text(&self) -> String {
        let mut s = self.display_value();
        if self.show_delta {
            let way = match self.trend() {
                Trend::Up => "up",
                Trend::Down => "down",
                Trend::Flat => "unchanged",
            };
            s.push_str(&format!(
                ", {way} {}",
                self.display_delta().trim_start_matches(['+', '−', '-'])
            ));
            if !self.delta_caption.is_empty() {
                s.push(' ');
                s.push_str(&self.delta_caption);
            }
        }
        s
    }
}

crate::impl_component!(KpiCard, class = "KpiCard", control = ctl);
impl Component for KpiCard {}

impl Control for KpiCard {
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(240, 140))
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if matches!(args.key, Some(VirtualKey::SPACE | VirtualKey::RETURN)) {
            args.key = None;
            self.click(app);
        }
    }
    fn mouse_enter(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, Some(0));
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        self.pressed = false;
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.pressed = args.button == MouseButton::Left;
        self.ctl.invalidate();
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.pressed = false;
        self.ctl.invalidate();
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let fg = if !info.enabled {
            Color::GRAY_TEXT
        } else if info.font.color == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            info.font.color
        };
        if c.character_cell().is_some() {
            let mut lines = vec![self.title.clone(), self.display_value()];
            if self.show_delta {
                let arrow = match self.trend() {
                    Trend::Up => "^",
                    Trend::Down => "v",
                    Trend::Flat => "=",
                };
                lines.push(
                    format!("{arrow} {} {}", self.display_delta(), self.delta_caption)
                        .trim_end()
                        .to_string(),
                );
            }
            let lh = c.text_height(&info.font);
            for (i, l) in lines.iter().enumerate() {
                c.text_out(Point::new(0, i as i32 * lh), l, &info.font, fg);
            }
            return;
        }
        let hot = if info.enabled {
            self.hover.level(0)
        } else {
            0.0
        };
        let face = if self.show_border {
            super::surface_color()
        } else {
            info.color
        };
        let radius = 8.0;
        let (l, t, rr, b) = (0.0, 0.0, r.right as f64, r.bottom as f64);
        if self.show_border {
            draw::round_rect(c, l, t, rr, b, radius, face);
            let edge = crate::visuals::mix(
                super::outline_color(),
                Color::WINDOW_TEXT,
                0.22 * hot + if self.pressed { 0.2 } else { 0.0 },
            );
            draw::round_frame(c, l, t, rr, b, radius, edge);
        }
        let lay = self.layout(&*c, &info.font);
        // Title.
        let muted = if info.enabled {
            super::muted_text_color()
        } else {
            Color::GRAY_TEXT
        };
        let title = draw::fit_text(c, &self.title, &info.font, lay.title.width());
        c.text_rect(
            lay.title,
            &title,
            &info.font,
            muted,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        // Icon on an accent-tinted tile.
        if !lay.icon.is_empty() {
            let accent = if !info.enabled {
                Color::GRAY_TEXT
            } else if crate::visuals::hc() {
                Color::HIGHLIGHT
            } else if self.icon_color == Color::DEFAULT {
                Color::ACCENT
            } else {
                self.icon_color
            };
            let i = lay.icon;
            let tile = if crate::visuals::hc() {
                face
            } else {
                crate::visuals::mix(
                    face,
                    accent,
                    if crate::styles::is_dark() { 0.22 } else { 0.12 },
                )
            };
            draw::round_rect(
                c,
                i.left as f64,
                i.top as f64,
                i.right as f64,
                i.bottom as f64,
                8.0,
                tile,
            );
            if crate::visuals::hc() {
                draw::round_frame(
                    c,
                    i.left as f64,
                    i.top as f64,
                    i.right as f64,
                    i.bottom as f64,
                    8.0,
                    Color::WINDOW_TEXT,
                );
            }
            #[cfg(feature = "icons")]
            crate::icons::draw_spec(c, i.inflate(-7, -7), &self.icon_name, accent, info.enabled);
        }
        // The value, shrunk until it fits.
        let text = self.display_value();
        let mut big = scaled(&info.font, 2.2, true);
        let room = lay.value.width();
        while c.text_width(&text, &big) > room && big.size > 9 {
            big.size -= 1;
        }
        let text = draw::fit_text(c, &text, &big, room);
        c.text_rect(
            lay.value,
            &text,
            &big,
            fg,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        // The change: arrow, figure, caption.
        if self.show_delta {
            let good = self.is_good();
            let color = if !info.enabled {
                Color::GRAY_TEXT
            } else {
                match good {
                    Some(true) => super::good_color(),
                    Some(false) => super::critical_color(),
                    None => muted,
                }
            };
            let d = lay.delta;
            let bold = scaled(&info.font, 1.0, true);
            let s = self.display_delta();
            let th = c.text_height(&bold);
            let cy = d.top as f64 + th as f64 / 2.0;
            let a = 4.5;
            let x0 = d.left as f64 + 1.0;
            match self.trend() {
                Trend::Up => draw::fill(
                    c,
                    &[vec![
                        (x0 + a, cy - a),
                        (x0 + 2.0 * a, cy + a * 0.6),
                        (x0, cy + a * 0.6),
                    ]],
                    color,
                ),
                Trend::Down => draw::fill(
                    c,
                    &[vec![
                        (x0, cy - a * 0.6),
                        (x0 + 2.0 * a, cy - a * 0.6),
                        (x0 + a, cy + a),
                    ]],
                    color,
                ),
                Trend::Flat => {
                    draw::round_rect(c, x0, cy - 1.0, x0 + 2.0 * a, cy + 1.0, 1.0, color)
                }
            }
            let tx = d.left + (2.0 * a).ceil() as i32 + 5;
            c.text_out(Point::new(tx, d.top), &s, &bold, color);
            if !self.delta_caption.is_empty() {
                let cx = tx + c.text_width(&s, &bold) + 6;
                let cap = draw::fit_text(c, &self.delta_caption, &info.font, (d.right - cx).max(0));
                c.text_out(
                    Point::new(cx, d.top + (th - c.text_height(&info.font)) / 2),
                    &cap,
                    &info.font,
                    muted,
                );
            }
        }
        // History.
        if !lay.spark.is_empty() {
            let st = SparkStyle {
                kind: self.spark_kind,
                line_color: self.spark_color,
                show_last_marker: true,
                ..SparkStyle::default()
            };
            paint_spark(
                c,
                lay.spark,
                self.shown_values(),
                &st,
                face,
                None,
                info.enabled,
            );
        }
        crate::visuals::focus_ring(c, info, r, radius as i32);
    }
}

crate::published! {
    impl KpiCard {
        @base ctl;
        Title: Str (title, set_title);
        Value: Float (value, set_value);
        ValueFormat: Str (value_format, set_value_format);
        ValueText: Str (value_text, set_value_text);
        ShowDelta: Bool (show_delta, set_show_delta);
        Delta: Float (delta, set_delta);
        DeltaFormat: Str (delta_format, set_delta_format);
        HigherIsBetter: Bool (higher_is_better, set_higher_is_better);
        DeltaCaption: Str (delta_caption, set_delta_caption);
        Values: Str { get(s) s.values_text(); set(s, v) s.set_values_text(&v); }
        SparkKind: Ident (spark_kind, set_spark_kind);
        SparkColor: Color (spark_color, set_spark_color);
        IconName: Str (icon_name, set_icon_name);
        IconColor: Color (icon_color, set_icon_color);
        ShowBorder: Bool (show_border, set_show_border);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<KpiCard>();
    #[cfg(feature = "accessibility")]
    crate::access::set_class_accessible_info::<KpiCard>(|k, _app, info| {
        info.role = crate::access::AccessibleRole::PushButton;
        if info.name.is_empty() {
            info.name = k.title.clone();
        }
        info.value = Some(k.accessible_text());
    });
}
