//! `Label`.

use super::*;

// ---------------------------------------------------------------------------
// Label
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `TEllipsisPosition`: where a caption too long for its line is cut.
    pub enum EllipsisPosition {
        None => "epNone",
        PathEllipsis => "epPathEllipsis",
        EndEllipsis => "epEndEllipsis",
        WordEllipsis => "epWordEllipsis",
    }
}

/// `text` cut to `width` with "..." at `pos` (unchanged when it fits).
pub fn ellipsize(
    m: &dyn TextMetrics,
    text: &str,
    width: i32,
    font: &Font,
    pos: EllipsisPosition,
) -> String {
    const DOTS: &str = "...";
    if pos == EllipsisPosition::None || m.text_width(text, font) <= width {
        return text.to_string();
    }
    let room = width - m.text_width(DOTS, font);
    if room <= 0 {
        return crate::graphics::fit_text_plain(m, DOTS, width, font);
    }
    match pos {
        EllipsisPosition::PathEllipsis => {
            // Keep the last path element, cut the middle.
            let cut = text.rfind(['/', '\\']).unwrap_or(0);
            let tail = &text[cut..];
            let tail_w = m.text_width(tail, font);
            if cut == 0 || tail_w >= room {
                let head = crate::graphics::fit_text_plain(m, text, room, font);
                return format!("{head}{DOTS}");
            }
            let head = crate::graphics::fit_text_plain(m, &text[..cut], room - tail_w, font);
            format!("{head}{DOTS}{tail}")
        }
        EllipsisPosition::WordEllipsis => {
            let head = crate::graphics::fit_text_plain(m, text, room, font);
            // Back to the end of the last whole word.
            let whole = if text[head.len()..].starts_with(' ') {
                head.as_str()
            } else {
                head.rsplit_once(' ').map_or(head.as_str(), |(a, _)| a)
            };
            format!("{}{DOTS}", whole.trim_end())
        }
        _ => format!(
            "{}{DOTS}",
            crate::graphics::fit_text_plain(m, text, room, font)
        ),
    }
}

/// `Label`.
#[derive(Debug)]
pub struct Label {
    pub ctl: ControlBase,
    pub(crate) alignment: Alignment,
    pub(crate) layout: TextLayout,
    pub(crate) word_wrap: bool,
    pub(crate) transparent: bool,
    pub(crate) focus_control: Option<ComponentId>,
    pub(crate) show_accel_char: bool,
    pub(crate) ellipsis_position: EllipsisPosition,
    pub(crate) optimal_fill: bool,
    pub(crate) hot_track: bool,
    pub(crate) hot_track_color: Color,
}

impl Default for Label {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(65, 17);
        ctl.auto_size = true;
        Label {
            ctl,
            alignment: Alignment::LeftJustify,
            layout: TextLayout::Top,
            word_wrap: false,
            transparent: true,
            focus_control: None,
            show_accel_char: true,
            ellipsis_position: EllipsisPosition::None,
            optimal_fill: false,
            hot_track: false,
            hot_track_color: Color::DEFAULT,
        }
    }
}

impl Label {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `Alignment`: horizontal placement of the caption.
        alignment, set_alignment: Alignment => Dirty::PAINT;
        /// `Layout`: vertical placement of the caption.
        layout, set_layout: TextLayout => Dirty::PAINT;
        /// `WordWrap`: wrap the caption at the label's width.
        word_wrap, set_word_wrap: bool => Dirty::PAINT | Dirty::LAYOUT;
        /// `Transparent`: show the parent through the label.
        transparent, set_transparent: bool => Dirty::PAINT;
        /// `FocusControl`: the control that receives focus on the
        /// caption's accelerator.
        focus_control, set_focus_control: Option<ComponentId>;
        /// `ShowAccelChar`: `&` marks an accelerator (underlined; `&&` is
        /// an `&`) instead of showing.
        show_accel_char, set_show_accel_char: bool => Dirty::PAINT | Dirty::LAYOUT;
        /// `EllipsisPosition`: lines too long for the label end in "...".
        ellipsis_position, set_ellipsis_position: EllipsisPosition => Dirty::PAINT;
        /// `OptimalFill`: the font size is chosen to fill the label.
        optimal_fill, set_optimal_fill: bool => Dirty::PAINT;
        /// `HotTrack`: the caption is underlined (and `HotTrackColor`) under the mouse.
        hot_track, set_hot_track: bool => Dirty::PAINT;
        /// `HotTrackColor`: the caption's color under the mouse (`clDefault`: unchanged).
        hot_track_color, set_hot_track_color: Color => Dirty::PAINT;
    }

    /// The font size (points) at which `text` fills `r` best, for
    /// `OptimalFill` (`None`: the font is used as it is).
    pub fn optimal_font_size(
        &self,
        m: &dyn TextMetrics,
        font: &Font,
        text: &str,
        r: Rect,
    ) -> Option<i32> {
        if !self.optimal_fill || m.character_cell().is_some() || r.is_empty() {
            return None;
        }
        let fits = |size: i32| {
            let f = Font {
                size,
                ..font.clone()
            };
            let lines: Vec<String> = if self.word_wrap {
                wrap_text(text, r.width(), m, &f)
            } else {
                text.split('\n').map(str::to_string).collect()
            };
            let w = lines.iter().map(|l| m.text_width(l, &f)).max().unwrap_or(0);
            w <= r.width() && m.text_height(&f) * lines.len() as i32 <= r.height()
        };
        // Binary search over 4..=400 points.
        let (mut lo, mut hi) = (4, 400);
        if !fits(lo) {
            return Some(lo);
        }
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            if fits(mid) { lo = mid } else { hi = mid - 1 }
        }
        Some(lo)
    }

    /// The caption as shown, and the byte offset of its underlined
    /// accelerator.
    fn shown_text(&self) -> (String, Option<usize>) {
        if self.show_accel_char {
            crate::menus::split_accel(self.ctl.text())
        } else {
            (self.ctl.text().to_string(), None)
        }
    }
}

crate::impl_component!(Label, class = "Label", control = ctl);

impl Component for Label {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.focus_control == Some(component) {
            self.focus_control = None;
        }
    }
}

impl Control for Label {
    fn mouse_enter(&mut self, app: &mut App) {
        if self.hot_track {
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        if self.hot_track {
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn data_value(&self) -> Option<String> {
        Some(self.caption().to_string())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_caption(value);
    }
    fn native_kind(&self) -> NativeKind {
        NativeKind::Label
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        let font = self.ctl.font();
        let (text, _) = self.shown_text();
        if self.word_wrap && self.ctl.width() > 0 {
            let lines = wrap_text(&text, self.ctl.width(), m, font);
            let h = m.text_height(font);
            return Some(Size::new(self.ctl.width(), h * lines.len().max(1) as i32));
        }
        let mut w = 0;
        let mut n = 0;
        for line in text.split('\n') {
            w = w.max(m.text_width(line, font));
            n += 1;
        }
        Some(Size::new(w, m.text_height(font) * n.max(1)))
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        if !self.transparent {
            c.fill_rect(r, info.color);
        }
        let color = if info.enabled {
            info.font.color
        } else {
            Color::GRAY_TEXT
        };
        let color = if color == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            color
        };
        let (text, accel) = self.shown_text();
        let mut font = info.font.clone();
        if let Some(size) = self.optimal_font_size(c, &font, &text, r) {
            font.size = size;
        }
        let hot = self.hot_track && self.ctl.mouse_over && info.enabled;
        let color = if hot && self.hot_track_color != Color::DEFAULT {
            self.hot_track_color
        } else {
            color
        };
        if hot {
            font.style.include(FontStyle::Underline);
        }
        let info = &PaintInfo {
            font,
            ..info.clone()
        };
        let lines: Vec<String> = if self.word_wrap {
            wrap_text(&text, self.ctl.width(), c, &info.font)
        } else {
            text.split('\n').map(|s| s.to_string()).collect()
        };
        let cut: Vec<String> = lines
            .iter()
            .map(|l| ellipsize(c, l, r.width(), &info.font, self.ellipsis_position))
            .collect();
        // The accelerator is underlined in unwrapped, uncut text (wrapping
        // drops the blanks it breaks at, so offsets no longer match).
        let mut accel = accel.filter(|_| !self.word_wrap && cut == lines);
        let lines = cut;
        let lh = c.text_height(&info.font);
        let total = lh * lines.len() as i32;
        // (On a character grid a single line sits on the middle row of its box, as a button caption does.)
        let layout = match self.layout {
            TextLayout::Top if c.whole_cells() && lines.len() == 1 => TextLayout::Center,
            l => l,
        };
        let mut y = match layout {
            TextLayout::Top => 0,
            TextLayout::Center => (r.height() - total) / 2,
            TextLayout::Bottom => r.height() - total,
        };
        for line in lines {
            c.text_rect(
                Rect::new(0, y, r.right, y + lh),
                &line,
                &info.font,
                color,
                self.alignment,
                TextLayout::Top,
            );
            match accel {
                Some(at) if at < line.len() => {
                    let end = at + line[at..].chars().next().map_or(0, char::len_utf8);
                    let width = c.text_width(&line, &info.font);
                    let left = match self.alignment {
                        Alignment::LeftJustify => 0,
                        Alignment::Center => (r.width() - width) / 2,
                        Alignment::RightJustify => r.width() - width,
                    };
                    let x = left + c.text_width(&line[..at], &info.font);
                    let w = c.text_width(&line[at..end], &info.font);
                    c.line(
                        Point::new(x, y + lh - 2),
                        Point::new(x + w, y + lh - 2),
                        color,
                        crate::graphics::PenStyle::Solid,
                    );
                    accel = None;
                }
                // On a later line (the line and its break come before it).
                // `None` when it marks the line break itself ("a&\nb").
                Some(at) => accel = at.checked_sub(line.len() + 1),
                None => {}
            }
            y += lh;
        }
    }
}

crate::published! {
    impl Label {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Alignment: Ident (alignment, set_alignment);
        Layout: Ident (layout, set_layout);
        WordWrap: Bool (word_wrap, set_word_wrap);
        Transparent: Bool (transparent, set_transparent);
        FocusControl: Ref (focus_control, set_focus_control);
        ShowAccelChar: Bool (show_accel_char, set_show_accel_char);
        EllipsisPosition: Ident (ellipsis_position, set_ellipsis_position);
        OptimalFill: Bool (optimal_fill, set_optimal_fill);
        HotTrack: Bool (hot_track, set_hot_track);
        HotTrackColor: Color (hot_track_color, set_hot_track_color);
    }
}
