//! `CheckBox` and `RadioButton`.

use super::*;

// ---------------------------------------------------------------------------
// CheckBox / RadioButton
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum CheckBoxState {
        Unchecked => "cbUnchecked",
        Checked => "cbChecked",
        Grayed => "cbGrayed",
    }
}

/// The Material 3 check box (`radio` false) or radio button: an 18 dp mark in a 40 dp state layer, caption after it.
/// The caption as drawn by a painted (Skia, text) check box or radio button: its `&` mnemonic markers dropped (`&&` is an `&`).
fn plain_caption(caption: &str) -> String {
    let mut out = String::with_capacity(caption.len());
    let mut chars = caption.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// What a check box or radio button paints besides its mark: its size, caption and layout.
#[derive(Clone, Copy)]
struct CheckFace<'a> {
    w: i32,
    h: i32,
    text: &'a str,
    alignment: Alignment,
    word_wrap: bool,
}

impl<'a> CheckFace<'a> {
    fn of(ctl: &'a ControlBase, alignment: Alignment, word_wrap: bool) -> Self {
        CheckFace {
            w: ctl.width(),
            h: ctl.height(),
            text: ctl.text(),
            alignment,
            word_wrap,
        }
    }
}

fn paint_check_material(
    c: &mut dyn Canvas,
    info: &PaintInfo,
    face: CheckFace,
    radio: bool,
    state: u8,
) {
    use crate::visuals::ml;
    let CheckFace {
        w,
        h,
        text,
        alignment,
        word_wrap,
    } = face;
    let text = plain_caption(text);
    let text = text.as_str();
    let r = Rect::bounds(0, 0, w, h);
    c.fill_rect(r, info.color);
    let layer = 40.min(h);
    let layer_left = if alignment == Alignment::LeftJustify {
        (r.right - layer - 4).max(0)
    } else {
        0
    };
    let layer_r = Rect::bounds(layer_left, (h - layer) / 2, layer, layer);
    if info.focused && info.enabled {
        ml::fill_circle(
            c,
            layer_r,
            crate::visuals::mix(info.color, ml::on_surface(), 0.12),
        );
    }
    let size = if radio { 20 } else { 18 };
    let mark = Rect::bounds(
        layer_r.left + (layer - size) / 2,
        layer_r.top + (layer - size) / 2,
        size,
        size,
    );
    let on = state != 0;
    let accent = if info.enabled {
        ml::primary()
    } else {
        ml::disabled(ml::on_surface(), info.color)
    };
    let off = if info.enabled {
        ml::outline()
    } else {
        ml::disabled(ml::on_surface(), info.color)
    };
    if radio {
        ml::ring_circle(c, mark, 2, if on { accent } else { off });
        if on {
            ml::fill_circle(c, mark.inflate(-5, -5), accent);
        }
    } else if on {
        ml::fill_rr(c, mark, 2, accent);
        let fg = if info.enabled {
            ml::on_primary()
        } else {
            info.color
        };
        if state == 2 {
            ml::stroke(
                c,
                &[
                    (f64::from(mark.left) + 4.0, f64::from(mark.top) + 9.0),
                    (f64::from(mark.right) - 4.0, f64::from(mark.top) + 9.0),
                ],
                2,
                fg,
            );
        } else {
            ml::check_mark(c, mark, 2, fg);
        }
    } else {
        ml::ring_rr(c, mark, 2, 2, off);
    }
    let color = if info.enabled {
        Color::BTN_TEXT
    } else {
        ml::disabled(ml::on_surface(), info.color)
    };
    let tr = if alignment == Alignment::LeftJustify {
        Rect::new(0, 0, layer_r.left - 4, h)
    } else {
        Rect::new(layer_r.right + 4, 0, w, h)
    };
    if word_wrap {
        let lines = wrap_text(text, tr.width().max(1), c, &info.font);
        let lh = c.text_height(&info.font);
        let mut y = (h - lh * lines.len() as i32) / 2;
        for line in lines {
            c.text_rect(
                Rect::new(tr.left, y, tr.right, y + lh),
                &line,
                &info.font,
                color,
                Alignment::LeftJustify,
                TextLayout::Top,
            );
            y += lh;
        }
    } else {
        c.text_rect(
            tr,
            text,
            &info.font,
            color,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
    }
}

/// Paints a check box or radio button: the box (drawn by `mark`) on the
/// left, or on the right with `taLeftJustify`, and the caption beside it.
fn paint_check(
    c: &mut dyn Canvas,
    info: &PaintInfo,
    face: CheckFace,
    mark: impl FnOnce(&mut dyn Canvas, Rect),
) {
    let CheckFace {
        w,
        h,
        text,
        alignment,
        word_wrap,
    } = face;
    let text = plain_caption(text);
    let text = text.as_str();
    let r = Rect::bounds(0, 0, w, h);
    c.fill_rect(r, info.color);
    let box_left = if alignment == Alignment::LeftJustify {
        (r.right - 13).max(0)
    } else {
        0
    };
    let bx = Rect::new(
        box_left,
        (r.height() - 13) / 2,
        box_left + 13,
        (r.height() - 13) / 2 + 13,
    );
    c.fill_rect(
        bx,
        if info.enabled {
            Color::WINDOW
        } else {
            Color::BTN_FACE
        },
    );
    c.frame_rect(bx, Color::BTN_TEXT);
    mark(c, bx);
    let color = if info.enabled {
        Color::BTN_TEXT
    } else {
        Color::GRAY_TEXT
    };
    let tr = if alignment == Alignment::LeftJustify {
        Rect::new(0, 0, bx.left - 4, r.bottom)
    } else {
        Rect::new(bx.right + 4, 0, r.right, r.bottom)
    };
    if word_wrap {
        let lines = wrap_text(text, tr.width().max(1), c, &info.font);
        let lh = c.text_height(&info.font);
        let mut y = (r.height() - lh * lines.len() as i32) / 2;
        for line in lines {
            c.text_rect(
                Rect::new(tr.left, y, tr.right, y + lh),
                &line,
                &info.font,
                color,
                Alignment::LeftJustify,
                TextLayout::Top,
            );
            y += lh;
        }
    } else {
        c.text_rect(
            tr,
            text,
            &info.font,
            color,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
    }
    if info.focused {
        c.frame_rect(r, Color::GRAY);
    }
}

/// The preferred size of a check box or radio button with `text`.
fn check_size(ctl: &ControlBase, word_wrap: bool, m: &dyn TextMetrics) -> Size {
    let font = ctl.font();
    let box_w = 4 * m.text_extent("x", font).cx;
    if word_wrap && ctl.width() > box_w {
        let lines = wrap_text(ctl.text(), ctl.width() - box_w, m, font);
        return Size::new(
            ctl.width(),
            (m.text_height(font) * lines.len().max(1) as i32).max(16),
        );
    }
    let e = m.text_extent(ctl.text(), font);
    Size::new(e.cx + box_w, e.cy.max(16))
}

/// `CheckBox`.
#[derive(Debug)]
pub struct CheckBox {
    pub ctl: ControlBase,
    state: CheckBoxState,
    pub(crate) allow_grayed: bool,
    /// `taRightJustify` (default): the caption right of the box;
    /// `taLeftJustify`: left of it.
    pub(crate) alignment: Alignment,
    pub(crate) word_wrap: bool,
    pub(crate) value_checked: String,
    pub(crate) value_unchecked: String,
    pub(crate) linked_controls: Strings,
    /// The state changed: `LinkedControls` follow on the next idle cycle.
    links_pending: bool,
    pub on_change: Event<()>,
}

impl Default for CheckBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(90, 19);
        ctl.tab_stop = true;
        ctl.auto_size = true;
        CheckBox {
            ctl,
            state: CheckBoxState::Unchecked,
            allow_grayed: false,
            alignment: Alignment::RightJustify,
            word_wrap: false,
            value_checked: "True".into(),
            value_unchecked: "False".into(),
            linked_controls: Strings::new(),
            links_pending: false,
            on_change: Event::new(),
        }
    }
}

impl CheckBox {
    pub fn checked(&self) -> bool {
        self.state == CheckBoxState::Checked
    }
    /// Sets `Checked`; `OnChange` fires during the next sync.
    pub fn set_checked(&mut self, v: bool) {
        self.set_state(if v {
            CheckBoxState::Checked
        } else {
            CheckBoxState::Unchecked
        });
    }
    pub fn state(&self) -> CheckBoxState {
        self.state
    }
    pub fn set_state(&mut self, s: CheckBoxState) {
        if s != self.state {
            self.state = s;
            self.links_pending = !self.linked_controls.is_empty();
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `AllowGrayed`: a click cycles through the grayed state too.
        allow_grayed, set_allow_grayed: bool => Dirty::CONTENT;
        /// `Alignment`: `taLeftJustify` puts the caption left of the box.
        alignment, set_alignment: Alignment => Dirty::PAINT | Dirty::RECREATE;
        /// `WordWrap`: the caption wraps at the control's width.
        word_wrap, set_word_wrap: bool => Dirty::PAINT | Dirty::LAYOUT | Dirty::RECREATE;
        /// `ValueChecked`: the field value of a checked box (data-aware use;
        /// `;` separates alternatives that also read as checked).
        value_checked, set_value_checked: String;
        /// `ValueUnchecked`: the field value of an unchecked box.
        value_unchecked, set_value_unchecked: String;
    }
    /// `LinkedControls` (`TJvCheckBox`): names of controls on the same form
    /// that are enabled while the box is checked and disabled otherwise.
    pub fn linked_controls(&self) -> &Strings {
        &self.linked_controls
    }
    pub fn set_linked_controls(&mut self, names: Vec<String>) {
        self.linked_controls.set_from_vec(names);
        self.links_pending = !self.linked_controls.is_empty();
    }
    /// Enables or disables `LinkedControls` to match the state.
    pub fn update_linked_controls(&mut self, app: &mut App) {
        self.links_pending = false;
        let Some(owner) = self.ctl.base.owner() else {
            return;
        };
        let on = self.checked();
        for name in self.linked_controls.iter() {
            if let Some(id) = app.find_component(owner, name)
                && let Some(c) = app.control_mut(id)
            {
                c.ctl_mut().set_enabled(on);
            }
        }
    }
    fn toggle(&mut self) {
        let next = match self.state {
            CheckBoxState::Unchecked => CheckBoxState::Checked,
            CheckBoxState::Checked if self.allow_grayed => CheckBoxState::Grayed,
            _ => CheckBoxState::Unchecked,
        };
        self.set_state(next);
    }
}

crate::impl_component!(CheckBox, class = "CheckBox", control = ctl);

impl Component for CheckBox {
    fn loaded(&mut self, _app: &mut App) {
        self.links_pending = !self.linked_controls.is_empty();
    }
    fn wants_idle(&self) -> bool {
        self.links_pending
    }
    fn idle(&mut self, app: &mut App) {
        if !self.ctl.base.is_designing() {
            self.update_linked_controls(app);
        }
        self.links_pending = false;
    }
}

/// `value` is one of the `;`-separated alternatives in `list`.
fn value_matches(list: &str, value: &str) -> bool {
    let v = value.trim();
    !list.is_empty() && list.split(';').any(|a| a.trim().eq_ignore_ascii_case(v))
}

impl Control for CheckBox {
    fn data_value(&self) -> Option<String> {
        let first = |l: &str| l.split(';').next().unwrap_or("").trim().to_string();
        Some(if self.checked() {
            first(&self.value_checked)
        } else {
            first(&self.value_unchecked)
        })
    }
    fn set_data_value(&mut self, value: &str) {
        let on = if value_matches(&self.value_checked, value) {
            true
        } else if value_matches(&self.value_unchecked, value) {
            false
        } else {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "y" | "t"
            )
        };
        self.set_checked(on);
    }
    fn native_kind(&self) -> NativeKind {
        NativeKind::CheckBox
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(check_size(&self.ctl, self.word_wrap, m))
    }
    fn click(&mut self, app: &mut App) {
        self.toggle();
        crate::fire!(self.ctl.on_click, app, self, &mut ());
        crate::fire!(self.on_change, app, self, &mut ());
        if let Some(a) = self.ctl.action {
            let checked = self.checked();
            if let Some(act) = app.get_mut::<crate::actnlist::Action>(a) {
                act.set_checked(checked);
            }
        }
    }
    fn native_toggled(&mut self, app: &mut App, checked: bool) {
        if checked != self.checked() {
            self.set_checked(checked);
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if args.key == Some(VirtualKey::SPACE) {
            args.key = None;
            self.click(app);
        }
    }
    fn action_changed(&mut self, _app: &mut App, action: &crate::actnlist::ActionSnapshot) {
        self.ctl.set_caption(action.caption.clone());
        self.ctl.set_enabled(action.enabled);
        self.ctl.set_visible(action.visible);
        self.ctl.set_hint(action.hint.clone());
        self.set_checked(action.checked);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let state = self.state;
        if crate::visuals::ml::on() && c.character_cell().is_none() {
            let s = match state {
                CheckBoxState::Unchecked => 0,
                CheckBoxState::Checked => 1,
                CheckBoxState::Grayed => 2,
            };
            return paint_check_material(
                c,
                info,
                CheckFace::of(&self.ctl, self.alignment, self.word_wrap),
                false,
                s,
            );
        }
        let font = info.font.clone();
        paint_check(
            c,
            info,
            CheckFace::of(&self.ctl, self.alignment, self.word_wrap),
            |c, bx| match state {
                // A drawn tick in pixels; an `x` in character cells.
                CheckBoxState::Checked if c.character_cell().is_none() => {
                    let old = c.set_antialias(true);
                    let (l, t) = (f64::from(bx.left), f64::from(bx.top));
                    for d in [0.0, 1.0] {
                        c.polyline_f(
                            &[
                                (l + 2.5, t + 6.0 + d),
                                (l + 5.0, t + 8.5 + d),
                                (l + 10.5, t + 3.0 + d),
                            ],
                            Color::BTN_TEXT,
                            PenStyle::Solid,
                        );
                    }
                    c.set_antialias(old);
                }
                CheckBoxState::Checked => c.text_rect(
                    bx,
                    "x",
                    &font,
                    Color::BTN_TEXT,
                    Alignment::Center,
                    TextLayout::Center,
                ),
                CheckBoxState::Grayed => c.fill_rect(bx.inflate(-3, -3), Color::GRAY),
                CheckBoxState::Unchecked => {}
            },
        );
    }
}

crate::published! {
    impl CheckBox {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Checked: Bool { get(s) s.checked(); set(s, v) s.set_checked(v); }
        State: Ident { get(s) s.state; set(s, v) s.set_state(v); }
        AllowGrayed: Bool (allow_grayed, set_allow_grayed);
        Alignment: Ident (alignment, set_alignment);
        WordWrap: Bool (word_wrap, set_word_wrap);
        ValueChecked: Str (value_checked, set_value_checked);
        ValueUnchecked: Str (value_unchecked, set_value_unchecked);
        LinkedControls: Strings { get(s) s.linked_controls.to_vec(); set(s, v) s.set_linked_controls(v); }
        OnChange: Event (on_change);
    }
}

/// `RadioButton`: exclusive within its parent.
#[derive(Debug)]
pub struct RadioButton {
    pub(crate) ctl: ControlBase,
    checked: bool,
    /// `taRightJustify` (default): the caption right of the button.
    pub(crate) alignment: Alignment,
    pub(crate) word_wrap: bool,
    pub on_change: Event<()>,
}

impl Default for RadioButton {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(90, 19);
        ctl.tab_stop = true;
        ctl.auto_size = true;
        RadioButton {
            ctl,
            checked: false,
            alignment: Alignment::RightJustify,
            word_wrap: false,
            on_change: Event::new(),
        }
    }
}

impl RadioButton {
    pub fn checked(&self) -> bool {
        self.checked
    }
    /// Sets `Checked`.  Siblings are unchecked during the next sync.
    pub fn set_checked(&mut self, v: bool) {
        if v != self.checked {
            self.checked = v;
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `Alignment`: `taLeftJustify` puts the caption left of the button.
        alignment, set_alignment: Alignment => Dirty::PAINT | Dirty::RECREATE;
        /// `WordWrap`: the caption wraps at the control's width.
        word_wrap, set_word_wrap: bool => Dirty::PAINT | Dirty::LAYOUT | Dirty::RECREATE;
    }
    fn uncheck_siblings(&mut self, app: &mut App) {
        let me = self.ctl.base.id();
        let Some(parent) = self.ctl.parent() else {
            return;
        };
        let siblings: Vec<ComponentId> = app
            .control(parent)
            .map(|p| p.ctl().children().to_vec())
            .unwrap_or_default();
        for s in siblings {
            if s != me
                && let Some(rb) = app.get_mut::<RadioButton>(s)
                && rb.checked
            {
                rb.set_checked(false);
            }
        }
    }
}

crate::impl_component!(RadioButton, class = "RadioButton", control = ctl);

impl Component for RadioButton {}

impl Control for RadioButton {
    fn native_kind(&self) -> NativeKind {
        NativeKind::RadioButton
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(check_size(&self.ctl, self.word_wrap, m))
    }
    fn click(&mut self, app: &mut App) {
        if !self.checked {
            self.set_checked(true);
            self.uncheck_siblings(app);
            crate::fire!(self.on_change, app, self, &mut ());
        }
        crate::fire!(self.ctl.on_click, app, self, &mut ());
    }
    fn native_toggled(&mut self, app: &mut App, checked: bool) {
        if checked && !self.checked {
            self.set_checked(true);
            self.uncheck_siblings(app);
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if args.key == Some(VirtualKey::SPACE) {
            args.key = None;
            self.click(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let checked = self.checked;
        if crate::visuals::ml::on() && c.character_cell().is_none() {
            return paint_check_material(
                c,
                info,
                CheckFace::of(&self.ctl, self.alignment, self.word_wrap),
                true,
                u8::from(checked),
            );
        }
        let font = info.font.clone();
        paint_check(
            c,
            info,
            CheckFace::of(&self.ctl, self.alignment, self.word_wrap),
            |c, bx| {
                if checked {
                    c.text_rect(
                        bx,
                        "o",
                        &font,
                        Color::BTN_TEXT,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                } else if c.character_cell().is_some() {
                    // (a character grid shows an empty radio button as `.`; the terminal widgetset draws a circle)
                    c.text_rect(
                        bx,
                        ".",
                        &font,
                        Color::BTN_TEXT,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                }
            },
        );
    }
}

crate::published! {
    impl RadioButton {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Checked: Bool { get(s) s.checked; set(s, v) s.set_checked(v); }
        Alignment: Ident (alignment, set_alignment);
        WordWrap: Bool (word_wrap, set_word_wrap);
        OnChange: Event (on_change);
    }
}
