//! Number edits: `NumberBox` (VCL) and `ValidateEdit` (JVCL
//! `TJvValidateEdit`).  Both are drawn single-line edits ([`EditBox`]):
//! the text is edited freely, and when the edit is left (or Enter is
//! pressed) it is read as a number, clamped and shown in its format.

use crate::app::App;
use crate::component::Component;
use crate::controls::{Control, ControlBase, EditCommand, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::lineedit::{BoxGlyph, EditBox, LineChange};
use crate::messages::*;
use crate::types::*;

// ---------------------------------------------------------------------------
// Number parsing and formatting
// ---------------------------------------------------------------------------

pub use crate::lineedit::eval_expression;

/// Reads a number, ignoring thousands separators, a currency string and
/// spaces (`$ 1,234.50`).
fn parse_number(s: &str, currency: &str) -> Option<f64> {
    // With `i18n`: the locale's separators first (`1.234,5`).
    #[cfg(feature = "i18n")]
    let s = &crate::i18n::delocalize_number(s);
    let t = if currency.is_empty() {
        s.to_string()
    } else {
        s.replace(currency, "")
    };
    let t: String = t
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '%')
        .collect();
    // `1,234.5`: commas group; `1,234` and `1,234,567` too; `1234,5` and
    // `1,23`: a comma is the decimal point.
    #[cfg(feature = "i18n")]
    let dot_decimal = crate::i18n::format_settings().decimal_separator == '.';
    #[cfg(not(feature = "i18n"))]
    let dot_decimal = true;
    let t = if t.contains('.') || (dot_decimal && commas_group(&t)) {
        t.replace(',', "")
    } else {
        t.replace(',', ".")
    };
    // `f64::from_str` also reads `nan`, `inf` and `infinity`.
    if t.chars()
        .any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
    {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Whether the commas of `t` (no `.`) are thousands separators: one to
/// three digits, then groups of exactly three after every comma.
fn commas_group(t: &str) -> bool {
    let digits = t.trim_start_matches(['+', '-']);
    let mut parts = digits.split(',');
    let first = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    !rest.is_empty()
        && (1..=3).contains(&first.len())
        && first.bytes().all(|b| b.is_ascii_digit())
        && rest
            .iter()
            .all(|p| p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Groups the digits of `int` by thousands.
fn group(int: &str) -> String {
    let n = int.len();
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (n - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Delphi's `FormatFloat` for the common patterns: `0` and `#` digits, `.`
/// the decimal point, `,` thousands, `%` a percentage, `;` sections for
/// positive;negative;zero, quoted or other characters as they are.
pub fn format_float(format: &str, v: f64) -> String {
    let sections: Vec<&str> = format.split(';').collect();
    let (fmt, v, sign) = match (sections.len(), v) {
        (n, v) if n >= 3 && v == 0.0 => (sections[2], v, ""),
        (n, v) if n >= 2 && v < 0.0 => (sections[1], -v, ""),
        (_, v) if v < 0.0 => (sections[0], -v, "-"),
        (_, v) => (sections[0], v, ""),
    };
    let first = fmt.find(['0', '#']);
    let last = fmt.rfind(['0', '#', '.', ',']);
    let (Some(first), Some(last)) = (first, last) else {
        return fmt.to_string();
    };
    let (prefix, pattern, suffix) = (&fmt[..first], &fmt[first..=last], &fmt[last + 1..]);
    let v = if fmt.contains('%') { v * 100.0 } else { v };
    let (int_pat, frac_pat) = pattern.split_once('.').unwrap_or((pattern, ""));
    let max_dec = frac_pat.chars().filter(|c| matches!(c, '0' | '#')).count();
    let min_dec = frac_pat.chars().take_while(|c| *c == '0').count();
    let min_int = int_pat.chars().filter(|c| *c == '0').count();
    let s = format!("{v:.max_dec$}");
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut frac = frac.to_string();
    while frac.len() > min_dec && frac.ends_with('0') {
        frac.pop();
    }
    let mut int = int.trim_start_matches('0').to_string();
    while int.len() < min_int {
        int.insert(0, '0');
    }
    if int_pat.contains(',') {
        int = group(&int);
    }
    // A negative value that rounds to zero has no sign (`-0.001` in `0.00`).
    let sign = if int.chars().chain(frac.chars()).all(|c| c == '0') {
        ""
    } else {
        sign
    };
    let strip = |s: &str| s.replace(['\'', '"'], "");
    let mut out = format!("{sign}{}{int}", strip(prefix));
    if !frac.is_empty() {
        out.push('.');
        out.push_str(&frac);
    }
    out.push_str(&strip(suffix));
    out
}

fn clamp_to(v: f64, min: f64, max: f64) -> f64 {
    if min < max { v.clamp(min, max) } else { v }
}

/// The shared key and mouse handling of the two number edits.
fn box_key(b: &mut EditBox, app: &mut App, key: VirtualKey, shift: ShiftState) -> LineChange {
    b.ed.key(app, key, shift)
}

// ---------------------------------------------------------------------------
// NumberBox
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `Mode` (`TNumberBoxMode`).
    pub enum NumberBoxMode {
        Integer => "nbmInteger",
        Float => "nbmFloat",
        Currency => "nbmCurrency",
    }
}

crate::ccl_enum! {
    /// `SpinButtonOptions.Placement`.
    pub enum SpinButtonPlacement {
        None => "nbspNone",
        Inline => "nbspInline",
        Compact => "nbspCompact",
    }
}

/// `SpinButtonOptions` (`TNumberBoxSpinButtonOptions`).
#[derive(Clone, Debug, PartialEq)]
pub struct SpinButtonOptions {
    pub placement: SpinButtonPlacement,
    pub button_width: i32,
}

impl Default for SpinButtonOptions {
    fn default() -> Self {
        SpinButtonOptions {
            placement: SpinButtonPlacement::None,
            button_width: 17,
        }
    }
}

crate::published! {
    impl SpinButtonOptions {
        Placement: Ident (placement);
        ButtonWidth: Int (button_width);
    }
}

/// `NumberBox` (VCL `TNumberBox`): an integer, float or currency value,
/// typed (as an expression with `AcceptExpressions`), stepped with the
/// arrow keys, Page Up/Down, the wheel or the spin buttons, and shown in
/// `DisplayFormat`.
#[derive(Debug)]
pub struct NumberBox {
    pub(crate) ctl: ControlBase,
    pub(crate) b: EditBox,
    pub(crate) mode: NumberBoxMode,
    value: f64,
    pub(crate) min_value: f64,
    pub(crate) max_value: f64,
    pub(crate) decimal: i32,
    pub(crate) currency_string: String,
    pub(crate) display_format: String,
    pub(crate) small_step: f64,
    pub(crate) large_step: f64,
    pub(crate) accept_expressions: bool,
    pub(crate) use_mouse_wheel: bool,
    spin: SpinButtonOptions,
    /// `OnChangeValue`: the value changed.
    pub on_change_value: Event<()>,
    /// `OnChange`: the text changed.
    pub on_change: Event<()>,
}

impl Default for NumberBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(121, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        let mut n = NumberBox {
            ctl,
            b: EditBox::new(&[]),
            mode: NumberBoxMode::Integer,
            value: 0.0,
            min_value: 0.0,
            max_value: 0.0,
            decimal: 2,
            currency_string: "$".into(),
            display_format: String::new(),
            small_step: 1.0,
            large_step: 10.0,
            accept_expressions: false,
            use_mouse_wheel: false,
            spin: SpinButtonOptions::default(),
            on_change_value: Event::new(),
            on_change: Event::new(),
        };
        n.show_value();
        n
    }
}

impl NumberBox {
    /// `Value`.
    pub fn value(&self) -> f64 {
        self.value
    }
    /// `ValueInt`.
    pub fn value_int(&self) -> i64 {
        self.value.round() as i64
    }
    /// `ValueFloat`.
    pub fn value_float(&self) -> f64 {
        self.value
    }
    /// `ValueCurrency`: rounded to cents.
    pub fn value_currency(&self) -> f64 {
        (self.value * 100.0).round() / 100.0
    }
    /// `Value := v` (clamped, rounded in integer mode; no `OnChangeValue`).
    pub fn set_value(&mut self, v: f64) {
        self.value = self.fit(v);
        self.show_value();
    }
    fn fit(&self, v: f64) -> f64 {
        let v = if self.ctl.base.is_loading() {
            v
        } else {
            clamp_to(v, self.min_value, self.max_value)
        };
        match self.mode {
            NumberBoxMode::Integer => v.round(),
            NumberBoxMode::Currency => (v * 100.0).round() / 100.0,
            NumberBoxMode::Float => v,
        }
    }
    /// `Mode`.
    pub fn mode(&self) -> NumberBoxMode {
        self.mode
    }
    pub fn set_mode(&mut self, m: NumberBoxMode) {
        self.mode = m;
        self.set_value(self.value);
    }
    /// `MinValue` (no limit while not below `MaxValue`).
    pub fn min_value(&self) -> f64 {
        self.min_value
    }
    pub fn set_min_value(&mut self, v: f64) {
        self.min_value = v;
        self.set_value(self.value);
    }
    /// `MaxValue`.
    pub fn max_value(&self) -> f64 {
        self.max_value
    }
    pub fn set_max_value(&mut self, v: f64) {
        self.max_value = v;
        self.set_value(self.value);
    }
    crate::property! {
        /// `SmallStep`: the arrow keys, the wheel and the spin buttons.
        small_step, set_small_step: f64;
        /// `LargeStep`: Page Up / Page Down.
        large_step, set_large_step: f64;
        /// `AcceptExpressions`: `2*(3+4)` is read as 14.
        accept_expressions, set_accept_expressions: bool;
        /// `UseMouseWheel`: the wheel steps the value.
        use_mouse_wheel, set_use_mouse_wheel: bool;
    }
    /// `Decimal`: the digits after the point (float mode).
    pub fn decimal(&self) -> i32 {
        self.decimal
    }
    pub fn set_decimal(&mut self, n: i32) {
        self.decimal = n.clamp(0, 15);
        self.show_value();
    }
    /// `CurrencyString`.
    pub fn currency_string(&self) -> &str {
        &self.currency_string
    }
    pub fn set_currency_string(&mut self, s: impl Into<String>) {
        self.currency_string = s.into();
        self.show_value();
    }
    /// `DisplayFormat`: a `FormatFloat` pattern (`#,##0.00`) for the
    /// value while not edited.
    pub fn display_format(&self) -> &str {
        &self.display_format
    }
    pub fn set_display_format(&mut self, s: impl Into<String>) {
        self.display_format = s.into();
        self.show_value();
    }
    /// `TextHint`.
    pub fn text_hint(&self) -> &str {
        &self.b.text_hint
    }
    pub fn set_text_hint(&mut self, s: impl Into<String>) {
        self.b.text_hint = s.into();
        self.ctl.invalidate();
    }
    /// `ReadOnly`.
    pub fn read_only(&self) -> bool {
        self.b.ed.read_only
    }
    pub fn set_read_only(&mut self, v: bool) {
        self.b.ed.read_only = v;
    }
    /// `SpinButtonOptions`.
    pub fn spin_button_options(&self) -> &SpinButtonOptions {
        &self.spin
    }
    pub fn spin_button_options_mut(&mut self) -> &mut SpinButtonOptions {
        self.ctl.invalidate();
        &mut self.spin
    }
    /// `Text`: what the box shows.
    pub fn text(&self) -> String {
        self.b.ed.text()
    }
    /// The value as shown while not edited (with feature `i18n`, in the
    /// locale's separators).
    pub fn display_text(&self) -> String {
        #[cfg(feature = "i18n")]
        {
            crate::i18n::localize_number(self.invariant_display_text())
        }
        #[cfg(not(feature = "i18n"))]
        {
            self.invariant_display_text()
        }
    }
    #[inline]
    fn invariant_display_text(&self) -> String {
        if !self.display_format.is_empty() {
            return format_float(&self.display_format, self.value);
        }
        match self.mode {
            NumberBoxMode::Integer => format!("{}", self.value.round() as i64),
            NumberBoxMode::Float => {
                let s = format!("{:.*}", self.decimal.max(0) as usize, self.value);
                if s.contains('.') {
                    s.trim_end_matches('0').trim_end_matches('.').to_string()
                } else {
                    s
                }
            }
            NumberBoxMode::Currency => {
                let s = format_float(
                    if self.value < 0.0 {
                        "#,##0.00;-#,##0.00"
                    } else {
                        "#,##0.00"
                    },
                    self.value,
                );
                match s.strip_prefix('-') {
                    Some(abs) => format!("-{}{abs}", self.currency_string),
                    None => format!("{}{s}", self.currency_string),
                }
            }
        }
    }
    /// The value as edited (no grouping or currency).
    fn edit_text(&self) -> String {
        #[cfg(feature = "i18n")]
        {
            crate::i18n::localize_number(self.invariant_edit_text())
        }
        #[cfg(not(feature = "i18n"))]
        {
            self.invariant_edit_text()
        }
    }
    #[inline]
    fn invariant_edit_text(&self) -> String {
        match self.mode {
            NumberBoxMode::Integer => format!("{}", self.value.round() as i64),
            _ => {
                let s = format!(
                    "{:.*}",
                    if self.mode == NumberBoxMode::Currency {
                        2
                    } else {
                        self.decimal.max(0) as usize
                    },
                    self.value
                );
                if s.contains('.') {
                    s.trim_end_matches('0').trim_end_matches('.').to_string()
                } else {
                    s
                }
            }
        }
    }
    fn show_value(&mut self) {
        let t = if self.ctl.focused() {
            self.edit_text()
        } else {
            self.display_text()
        };
        if t != self.b.ed.text() {
            self.b.ed.set_text(&t);
        }
        self.sync_buttons();
        self.ctl.invalidate();
    }
    fn sync_buttons(&mut self) {
        let w = self.spin.button_width;
        self.b.buttons = match self.spin.placement {
            SpinButtonPlacement::None => vec![],
            SpinButtonPlacement::Compact => vec![crate::lineedit::BoxButton {
                glyph: BoxGlyph::UpDown,
                width: w,
                visible: true,
            }],
            SpinButtonPlacement::Inline => vec![
                crate::lineedit::BoxButton {
                    glyph: BoxGlyph::Down,
                    width: w,
                    visible: true,
                },
                crate::lineedit::BoxButton {
                    glyph: BoxGlyph::Up,
                    width: w,
                    visible: true,
                },
            ],
        };
    }
    /// Reads the typed text: the value it gives, or `None`.
    pub fn parse_text(&self, text: &str) -> Option<f64> {
        let plain = parse_number(text, &self.currency_string);
        if plain.is_some() || !self.accept_expressions {
            return plain;
        }
        eval_expression(&text.replace(&self.currency_string, ""))
    }
    /// Takes the typed text as the value (Enter, leaving the box).
    pub fn commit(&mut self, app: &mut App) {
        let text = self.b.ed.text();
        let v = self.parse_text(&text).unwrap_or(self.value);
        self.change_to(app, v);
    }
    fn change_to(&mut self, app: &mut App, v: f64) {
        let v = self.fit(v);
        let changed = v != self.value;
        self.value = v;
        self.show_value();
        if changed {
            crate::fire!(self.on_change_value, app, self, &mut ());
        }
    }
    /// Steps the value by `n` (`SmallStep` units when `large` is false).
    pub fn step(&mut self, app: &mut App, up: bool, large: bool) {
        if self.read_only() {
            return;
        }
        let typed = self.parse_text(&self.b.ed.text()).unwrap_or(self.value);
        let d = if large {
            self.large_step
        } else {
            self.small_step
        };
        self.change_to(app, if up { typed + d } else { typed - d });
        if self.ctl.focused() {
            self.b.ed.select_all();
        }
    }
    fn typed(&mut self, app: &mut App) {
        self.ctl.invalidate();
        crate::fire!(self.on_change, app, self, &mut ());
    }
    /// Whether `ch` may be typed.
    fn takes(&self, ch: char) -> bool {
        ch.is_ascii_digit()
            || matches!(ch, '-' | '+')
            || (self.mode != NumberBoxMode::Integer && matches!(ch, '.' | ','))
            || (self.accept_expressions && matches!(ch, '*' | '/' | '(' | ')' | ' ' | '.' | ','))
            || (self.mode == NumberBoxMode::Currency && self.currency_string.contains(ch))
    }
}

crate::impl_component!(NumberBox, class = "NumberBox", control = ctl);

impl Component for NumberBox {
    fn loaded(&mut self, _app: &mut App) {
        self.value = clamp_to(self.value, self.min_value, self.max_value);
        self.show_value();
    }
}

impl Control for NumberBox {
    fn data_value(&self) -> Option<String> {
        Some(self.value.to_string())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_value(parse_number(value, "").unwrap_or(0.0));
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::BACK
                | VirtualKey::DELETE
                | VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
        ) || crate::stdctrls::is_text_editing_key(key, shift)
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(&self.ctl.font) + 8,
        ))
    }
    fn do_enter(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_enter, app, self, &mut ());
        let t = self.edit_text();
        self.b.ed.set_text(&t);
        self.b.ed.select_all();
        self.ctl.invalidate();
    }
    fn do_exit(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        self.commit(app);
        let t = self.display_text();
        self.b.ed.set_text(&t);
        self.ctl.invalidate();
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        match key {
            VirtualKey::UP | VirtualKey::DOWN => self.step(app, key == VirtualKey::UP, false),
            VirtualKey::PRIOR | VirtualKey::NEXT => self.step(app, key == VirtualKey::PRIOR, true),
            VirtualKey::RETURN => {
                self.commit(app);
                self.b.ed.select_all();
            }
            _ => match box_key(&mut self.b, app, key, args.shift) {
                LineChange::Ignored => return,
                LineChange::Moved => self.ctl.invalidate(),
                LineChange::Changed => self.typed(app),
            },
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_control() {
            return;
        }
        args.ch = None;
        if self.takes(ch) && self.b.ed.type_char(ch) {
            self.typed(app);
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        app.set_focus(self.ctl.base.id());
        let (w, h) = (self.ctl.width(), self.ctl.height());
        match self.b.button_at(w, h, args.x, args.y) {
            Some((i, upper)) => {
                let up = match self.b.buttons[i].glyph {
                    BoxGlyph::UpDown => upper,
                    g => g == BoxGlyph::Up,
                };
                self.b.pressed = Some(i);
                self.step(app, up, false);
            }
            None => {
                let font = self.ctl.font.clone();
                self.b.click_text(
                    app.metrics(),
                    &font,
                    args.x,
                    args.shift.contains(ShiftKey::Shift),
                );
                self.ctl.invalidate();
            }
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let font = self.ctl.font.clone();
        if self.b.drag_text(app.metrics(), &font, args.x) {
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        self.b.dragging = false;
        if self.b.pressed.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled && self.use_mouse_wheel {
            self.step(app, args.delta > 0, false);
            args.handled = true;
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.b.paint(c, self.ctl.width(), self.ctl.height(), info);
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        self.b.ed.command_enabled(cmd)
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        match self.b.ed.command(app, cmd) {
            LineChange::Ignored => false,
            LineChange::Moved => {
                self.ctl.invalidate();
                true
            }
            LineChange::Changed => {
                self.typed(app);
                true
            }
        }
    }
}

crate::published! {
    impl NumberBox {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Mode: Ident { get(s) s.mode; set(s, v) s.set_mode(v); }
        Value: Float { get(s) s.value; set(s, v) s.set_value(v); }
        MinValue: Float { get(s) s.min_value; set(s, v) s.set_min_value(v); }
        MaxValue: Float { get(s) s.max_value; set(s, v) s.set_max_value(v); }
        Decimal: Int { get(s) s.decimal; set(s, v) s.set_decimal(v); }
        CurrencyString: Str { get(s) s.currency_string.clone(); set(s, v) s.set_currency_string(v); }
        DisplayFormat: Str { get(s) s.display_format.clone(); set(s, v) s.set_display_format(v); }
        SmallStep: Float (small_step, set_small_step);
        LargeStep: Float (large_step, set_large_step);
        AcceptExpressions: Bool (accept_expressions, set_accept_expressions);
        UseMouseWheel: Bool (use_mouse_wheel, set_use_mouse_wheel);
        ReadOnly: Bool { get(s) s.read_only(); set(s, v) s.set_read_only(v); }
        TextHint: Str { get(s) s.b.text_hint.clone(); set(s, v) s.set_text_hint(v); }
        SpinButtonOptions: Object (spin, spin_button_options_mut);
        OnChange: Event (on_change);
        OnChangeValue: Event (on_change_value);
    }
}

// ---------------------------------------------------------------------------
// ValidateEdit
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `DisplayFormat` (`TJvValidateEditDisplayFormat`): what may be typed
    /// and how the value shows.
    pub enum ValidateFormat {
        None => "dfNone",
        Integer => "dfInteger",
        Float => "dfFloat",
        Currency => "dfCurrency",
        Percent => "dfPercent",
        Hex => "dfHex",
        Octal => "dfOctal",
        Binary => "dfBinary",
        Alphabetic => "dfAlphabetic",
        AlphaNumeric => "dfAlphaNumeric",
        CheckChars => "dfCheckChars",
    }
}

/// `ValidateEdit` (JVCL `TJvValidateEdit`): an edit that takes only the
/// characters of its `DisplayFormat`, keeps numbers within
/// `MinValue`/`MaxValue` (`HasMinValue`/`HasMaxValue`) and shows them
/// formatted when left (`ZeroEmpty`: zero as nothing).
#[derive(Debug)]
pub struct ValidateEdit {
    pub(crate) ctl: ControlBase,
    pub(crate) b: EditBox,
    pub(crate) display_format: ValidateFormat,
    pub(crate) decimal_places: i32,
    pub(crate) min_value: f64,
    pub(crate) max_value: f64,
    pub(crate) has_min_value: bool,
    pub(crate) has_max_value: bool,
    pub(crate) zero_empty: bool,
    pub(crate) check_chars: String,
    pub(crate) currency_string: String,
    pub on_change: Event<()>,
    /// `OnValueChanged`: the number changed (when the edit was left).
    pub on_value_changed: Event<()>,
    last_value: f64,
}

impl Default for ValidateEdit {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(121, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ValidateEdit {
            ctl,
            b: EditBox::new(&[]),
            display_format: ValidateFormat::AlphaNumeric,
            decimal_places: 0,
            min_value: 0.0,
            max_value: 0.0,
            has_min_value: false,
            has_max_value: false,
            zero_empty: false,
            check_chars: String::new(),
            currency_string: "$".into(),
            on_change: Event::new(),
            on_value_changed: Event::new(),
            last_value: 0.0,
        }
    }
}

impl ValidateEdit {
    fn numeric(&self) -> bool {
        matches!(
            self.display_format,
            ValidateFormat::Integer
                | ValidateFormat::Float
                | ValidateFormat::Currency
                | ValidateFormat::Percent
                | ValidateFormat::Hex
                | ValidateFormat::Octal
                | ValidateFormat::Binary
        )
    }
    fn radix(&self) -> Option<u32> {
        match self.display_format {
            ValidateFormat::Hex => Some(16),
            ValidateFormat::Octal => Some(8),
            ValidateFormat::Binary => Some(2),
            _ => None,
        }
    }
    /// Whether `ch` may be typed in this format.
    pub fn is_valid_char(&self, ch: char) -> bool {
        match self.display_format {
            ValidateFormat::None => true,
            ValidateFormat::Integer => ch.is_ascii_digit() || ch == '-',
            ValidateFormat::Float | ValidateFormat::Percent => {
                ch.is_ascii_digit() || matches!(ch, '-' | '.' | ',')
            }
            ValidateFormat::Currency => {
                ch.is_ascii_digit()
                    || matches!(ch, '-' | '.' | ',')
                    || self.currency_string.contains(ch)
            }
            ValidateFormat::Hex => ch.is_ascii_hexdigit(),
            ValidateFormat::Octal => ('0'..='7').contains(&ch),
            ValidateFormat::Binary => ch == '0' || ch == '1',
            ValidateFormat::Alphabetic => ch.is_alphabetic(),
            ValidateFormat::AlphaNumeric => ch.is_alphanumeric(),
            ValidateFormat::CheckChars => self.check_chars.contains(ch),
        }
    }
    /// `Text`.
    pub fn text(&self) -> String {
        self.b.ed.text()
    }
    /// `Text := s` (characters the format does not take are dropped).
    pub fn set_text(&mut self, s: &str) {
        let t: String = s
            .chars()
            .filter(|c| {
                self.is_valid_char(*c)
                    || (self.numeric() && self.radix().is_none() && "%$ ".contains(*c))
            })
            .collect();
        self.b.ed.set_text(&t);
        self.last_value = self.value();
        self.ctl.invalidate();
    }
    /// The number in the text (0 when none).
    pub fn value(&self) -> f64 {
        let t = self.b.ed.text();
        match self.radix() {
            Some(r) => i64::from_str_radix(t.trim(), r).unwrap_or(0) as f64,
            None => parse_number(&t, &self.currency_string).unwrap_or(0.0),
        }
    }
    /// `AsInteger`.
    pub fn as_integer(&self) -> i64 {
        self.value().round() as i64
    }
    /// `AsFloat`.
    pub fn as_float(&self) -> f64 {
        self.value()
    }
    /// `Value := v`: shown in the format.
    pub fn set_value(&mut self, v: f64) {
        let v = self.clamped(v);
        let t = self.format(v);
        self.b.ed.set_text(&t);
        self.last_value = v;
        self.ctl.invalidate();
    }
    fn clamped(&self, mut v: f64) -> f64 {
        if self.has_min_value {
            v = v.max(self.min_value);
        }
        if self.has_max_value {
            v = v.min(self.max_value);
        }
        v
    }
    /// The number as this format shows it (with feature `i18n`, in the
    /// locale's separators).
    pub fn format(&self, v: f64) -> String {
        #[cfg(feature = "i18n")]
        {
            crate::i18n::localize_number(self.invariant_format(v))
        }
        #[cfg(not(feature = "i18n"))]
        {
            self.invariant_format(v)
        }
    }
    #[inline]
    fn invariant_format(&self, v: f64) -> String {
        if self.zero_empty && v == 0.0 && self.numeric() {
            return String::new();
        }
        let dp = self.decimal_places.max(0) as usize;
        match self.display_format {
            ValidateFormat::Integer => format!("{}", v.round() as i64),
            ValidateFormat::Float => format!("{v:.dp$}"),
            ValidateFormat::Currency => {
                let s = format_float(&format!("#,##0.{}", "0".repeat(dp.max(2))), v.abs());
                format!(
                    "{}{}{s}",
                    if v < 0.0 { "-" } else { "" },
                    self.currency_string
                )
            }
            ValidateFormat::Percent => format!("{v:.dp$}%"),
            ValidateFormat::Hex => format!("{:X}", v.round() as i64),
            ValidateFormat::Octal => format!("{:o}", v.round() as i64),
            ValidateFormat::Binary => format!("{:b}", v.round() as i64),
            _ => format!("{v}"),
        }
    }
    crate::property! {
        /// `DecimalPlaces`.
        decimal_places, set_decimal_places: i32;
        /// `MinValue` (with `HasMinValue`).
        min_value, set_min_value: f64;
        /// `MaxValue` (with `HasMaxValue`).
        max_value, set_max_value: f64;
        /// `HasMinValue`.
        has_min_value, set_has_min_value: bool;
        /// `HasMaxValue`.
        has_max_value, set_has_max_value: bool;
        /// `ZeroEmpty`: zero shows as nothing.
        zero_empty, set_zero_empty: bool;
        /// `CheckChars`: what `dfCheckChars` takes.
        check_chars, set_check_chars: String;
        /// `CurrencyString`.
        currency_string, set_currency_string: String;
    }
    /// `DisplayFormat`.
    pub fn display_format(&self) -> ValidateFormat {
        self.display_format
    }
    pub fn set_display_format(&mut self, f: ValidateFormat) {
        self.display_format = f;
        let t = self.b.ed.text();
        self.set_text(&t);
    }
    fn typed(&mut self, app: &mut App) {
        self.ctl.invalidate();
        crate::fire!(self.on_change, app, self, &mut ());
    }
    /// Why the typed text is not acceptable (validation, feature
    /// `validation`): not a number in a numeric format, or outside
    /// `MinValue`..`MaxValue`.  `None` when it is.
    pub fn validation_error(&self) -> Option<String> {
        let t = self.b.ed.text();
        if !self.numeric() || t.trim().is_empty() {
            return None;
        }
        let v = match self.radix() {
            Some(r) => i64::from_str_radix(t.trim(), r).ok().map(|v| v as f64),
            None => parse_number(&t, &self.currency_string),
        };
        let Some(v) = v else {
            return Some(format!("'{}' is not a valid number.", t.trim()));
        };
        let f = |x: f64| {
            if x.fract() == 0.0 {
                format!("{}", x as i64)
            } else {
                format!("{x}")
            }
        };
        if self.has_min_value && v < self.min_value {
            return Some(format!("The value must be at least {}.", f(self.min_value)));
        }
        if self.has_max_value && v > self.max_value {
            return Some(format!("The value must be at most {}.", f(self.max_value)));
        }
        None
    }
    /// Reads, clamps and formats the number (leaving the edit).
    pub fn commit(&mut self, app: &mut App) {
        if !self.numeric() {
            return;
        }
        if self.b.ed.is_empty() && !self.zero_empty {
            return;
        }
        let v = self.clamped(self.value());
        let t = self.format(v);
        if t != self.b.ed.text() {
            self.b.ed.set_text(&t);
            crate::fire!(self.on_change, app, self, &mut ());
        }
        if v != self.last_value {
            self.last_value = v;
            crate::fire!(self.on_value_changed, app, self, &mut ());
        }
    }
}

crate::impl_component!(ValidateEdit, class = "ValidateEdit", control = ctl);
impl Component for ValidateEdit {
    fn loaded(&mut self, _app: &mut App) {
        self.last_value = self.value();
    }
}

impl Control for ValidateEdit {
    fn data_value(&self) -> Option<String> {
        Some(self.text())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_text(value);
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::BACK
                | VirtualKey::DELETE
        ) || crate::stdctrls::is_text_editing_key(key, shift)
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(&self.ctl.font) + 8,
        ))
    }
    fn do_exit(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        self.commit(app);
        self.ctl.invalidate();
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        if key == VirtualKey::RETURN {
            self.commit(app);
            return;
        }
        match box_key(&mut self.b, app, key, args.shift) {
            LineChange::Ignored => return,
            LineChange::Moved => self.ctl.invalidate(),
            LineChange::Changed => {
                // A paste: what the format does not take goes.
                let t = self.b.ed.text();
                let ok: String = t.chars().filter(|c| self.is_valid_char(*c)).collect();
                if ok != t {
                    self.b.ed.replace_text(&ok);
                }
                self.typed(app);
            }
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_control() {
            return;
        }
        args.ch = None;
        let ch = if self.display_format == ValidateFormat::Hex {
            ch.to_ascii_uppercase()
        } else {
            ch
        };
        if self.is_valid_char(ch) && self.b.ed.type_char(ch) {
            self.typed(app);
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            app.set_focus(self.ctl.base.id());
            let font = self.ctl.font.clone();
            self.b.click_text(
                app.metrics(),
                &font,
                args.x,
                args.shift.contains(ShiftKey::Shift),
            );
            self.ctl.invalidate();
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.b.paint(c, self.ctl.width(), self.ctl.height(), info);
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        self.b.ed.command_enabled(cmd)
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        match self.b.ed.command(app, cmd) {
            LineChange::Ignored => false,
            LineChange::Moved => {
                self.ctl.invalidate();
                true
            }
            LineChange::Changed => {
                self.typed(app);
                true
            }
        }
    }
}

crate::published! {
    impl ValidateEdit {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        DisplayFormat: Ident { get(s) s.display_format; set(s, v) s.set_display_format(v); }
        Text: Str { get(s) s.text(); set(s, v) s.set_text(&v); }
        DecimalPlaces: Int (decimal_places, set_decimal_places);
        MinValue: Float (min_value, set_min_value);
        MaxValue: Float (max_value, set_max_value);
        HasMinValue: Bool (has_min_value, set_has_min_value);
        HasMaxValue: Bool (has_max_value, set_has_max_value);
        ZeroEmpty: Bool (zero_empty, set_zero_empty);
        CheckChars: Str (check_chars, set_check_chars);
        CurrencyString: Str (currency_string, set_currency_string);
        ReadOnly: Bool { get(s) s.b.ed.read_only; set(s, v) s.b.ed.read_only = v; }
        TextHint: Str { get(s) s.b.text_hint.clone(); set(s, v) s.b.text_hint = v; }
        OnChange: Event (on_change);
        OnValueChanged: Event (on_value_changed);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<NumberBox>();
    classes.register::<ValidateEdit>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_and_formats() {
        assert_eq!(eval_expression("2+3*(4-1)"), Some(11.0));
        assert_eq!(eval_expression("-2.5*2"), Some(-5.0));
        assert_eq!(eval_expression("1+"), None);
        assert_eq!(format_float("#,##0.00", 1234.5), "1,234.50");
        assert_eq!(format_float("0.##", 3.0), "3");
        assert_eq!(format_float("0%", 0.25), "25%");
        assert_eq!(format_float("000", 7.0), "007");
        assert_eq!(format_float("0.00", -0.001), "0.00");
        assert_eq!(format_float("0.00", -0.5), "-0.50");
        assert_eq!(format_float("#,##0;(#,##0)", -1500.0), "(1,500)");
        assert_eq!(parse_number("$1,234.50", "$"), Some(1234.5));
        // CTRLS-15
        assert_eq!(parse_number("1,234", ""), Some(1234.0));
        assert_eq!(parse_number("12,345,678", ""), Some(12345678.0));
        assert_eq!(parse_number("1234,5", ""), Some(1234.5));
        assert_eq!(parse_number("1,23", ""), Some(1.23));
        assert_eq!(parse_number("nan", ""), None);
        assert_eq!(parse_number("inf", ""), None);
        assert_eq!(parse_number("1e999", ""), None);
    }
}
