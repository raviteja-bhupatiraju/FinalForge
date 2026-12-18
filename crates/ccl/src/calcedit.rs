//! `CalcEdit` and `CalculatorDialog` (Lazarus `TCalcEdit` /
//! `TCalculatorDialog`, JVCL `TJvCalcEdit`): a number edit whose button
//! opens a pocket calculator, and the calculator as a dialog.

use std::cell::RefCell;
use std::rc::Rc;

use crate::app::App;
use crate::component::{Component, ComponentBase};
use crate::controls::{Control, ControlBase, EditCommand, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::lineedit::{BoxGlyph, EditBox, LineChange};
use crate::messages::*;
use crate::types::*;

// ---------------------------------------------------------------------------
// Calculator: the engine
// ---------------------------------------------------------------------------

/// A pocket calculator: digits build the display, an operator applies the
/// pending one (left to right, as on a pocket calculator), `=` finishes.
#[derive(Clone, Debug, PartialEq)]
pub struct Calculator {
    display: String,
    acc: f64,
    op: Option<char>,
    /// The next digit starts a new number.
    fresh: bool,
    /// The digits shown at most.
    pub precision: usize,
    pub error: bool,
}

impl Default for Calculator {
    fn default() -> Self {
        Calculator {
            display: "0".into(),
            acc: 0.0,
            op: None,
            fresh: true,
            precision: 15,
            error: false,
        }
    }
}

impl Calculator {
    pub fn new(value: f64) -> Self {
        let mut c = Calculator::default();
        c.set_value(value);
        c
    }
    /// What the display shows.
    pub fn display(&self) -> &str {
        if self.error { "Error" } else { &self.display }
    }
    /// The number on the display.
    pub fn value(&self) -> f64 {
        self.display.parse().unwrap_or(0.0)
    }
    pub fn set_value(&mut self, v: f64) {
        self.display = self.format(v);
        self.fresh = true;
    }
    fn format(&self, v: f64) -> String {
        if !v.is_finite() {
            return "0".into();
        }
        // `Precision` counts the digits shown, not the decimals: past what
        // an f64 holds the decimals were noise (123456789.123456791043282).
        let int_digits = if v.abs() < 1.0 {
            1
        } else {
            v.abs().log10().floor() as usize + 1
        };
        let s = format!(
            "{:.*}",
            self.precision.min(15).saturating_sub(int_digits),
            v
        );
        let s = if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        };
        if s == "-0" { "0".into() } else { s }
    }
    fn apply(&mut self) {
        let x = self.value();
        let r = match self.op.take() {
            Some('+') => self.acc + x,
            Some('-') => self.acc - x,
            Some('*') => self.acc * x,
            Some('/') if x == 0.0 => {
                self.error = true;
                0.0
            }
            Some('/') => self.acc / x,
            _ => x,
        };
        if !r.is_finite() {
            // An overflow is an error, not a silent 0 (CTRLS-30).
            self.error = true;
            self.acc = 0.0;
            self.display = "0".into();
            return;
        }
        self.acc = r;
        self.display = self.format(r);
    }
    /// One key: `0`-`9`, `.`/`,`, `+ - * /`, `=` (or Enter), `%`, `n`
    /// (change sign), `c` (clear), `e` (clear entry), Backspace (`\u{8}`).
    /// `false` if not a calculator key.
    pub fn press(&mut self, key: char) -> bool {
        if self.error && key != 'c' && key != 'C' {
            return true;
        }
        match key {
            '0'..='9' => {
                if self.fresh || self.display == "0" {
                    self.display.clear();
                    self.fresh = false;
                }
                if self.display.chars().filter(char::is_ascii_digit).count() < self.precision {
                    self.display.push(key);
                }
            }
            '.' | ',' => {
                if self.fresh {
                    self.display = "0".into();
                    self.fresh = false;
                }
                if !self.display.contains('.') {
                    self.display.push('.');
                }
            }
            '+' | '-' | '*' | '/' => {
                if !self.fresh || self.op.is_none() {
                    self.apply();
                }
                self.op = Some(key);
                self.fresh = true;
            }
            '=' | '\r' => {
                self.apply();
                self.fresh = true;
            }
            '%' => {
                let x = self.value();
                let v = match self.op {
                    Some('+' | '-') => self.acc * x / 100.0,
                    _ => x / 100.0,
                };
                self.display = self.format(v);
            }
            'n' | 'N' => {
                let v = -self.value();
                self.display = self.format(v);
            }
            'c' | 'C' => {
                *self = Calculator {
                    precision: self.precision,
                    ..Calculator::default()
                }
            }
            'e' | 'E' => {
                self.display = "0".into();
                self.fresh = true;
            }
            '\u{8}' => {
                if !self.fresh {
                    self.display.pop();
                    if self.display.is_empty() || self.display == "-" {
                        self.display = "0".into();
                    }
                }
            }
            _ => return false,
        }
        true
    }
}

/// The keys of the calculator form: (caption, key), row by row.
const KEYS: [[(&str, char); 5]; 5] = [
    [
        ("C", 'c'),
        ("CE", 'e'),
        ("←", '\u{8}'),
        ("/", '/'),
        ("±", 'n'),
    ],
    [("7", '7'), ("8", '8'), ("9", '9'), ("*", '*'), ("%", '%')],
    [("4", '4'), ("5", '5'), ("6", '6'), ("-", '-'), ("", ' ')],
    [("1", '1'), ("2", '2'), ("3", '3'), ("+", '+'), ("", ' ')],
    [("0", '0'), ("00", 'z'), (".", '.'), ("=", '='), ("OK", 'k')],
];

/// Shows the calculator modally on `value`: the result on OK.
pub fn run_calculator(app: &mut App, title: &str, value: f64, precision: usize) -> Option<f64> {
    use crate::forms::Form;
    use crate::stdctrls::{Button, Label};
    let calc = Rc::new(RefCell::new(Calculator {
        precision,
        ..Calculator::new(value)
    }));
    let f = app.create::<Form>(None);
    let fid = f.id();
    {
        let fm = &mut app[f];
        fm.form.set_caption(title);
        fm.form.set_border_style(FormBorderStyle::Dialog);
        fm.form.set_position(Position::ScreenCenter);
        fm.form.ctl.set_size(236, 230);
        fm.form.set_key_preview(true);
    }
    let display = app.create_control::<Label>(Some(fid), fid);
    {
        let l = &mut app[display];
        l.ctl.auto_size = false;
        l.ctl.set_bounds(8, 8, 220, 26);
        l.set_alignment(Alignment::RightJustify);
        l.set_caption(calc.borrow().display());
        l.ctl.set_font(Font {
            size: 14,
            ..Font::default()
        });
        l.ctl.set_color(Color::WINDOW);
    }
    let show = {
        let calc = calc.clone();
        move |app: &mut App| {
            let text = calc.borrow().display().to_string();
            if let Some(l) = app.get_mut::<Label>(display) {
                l.set_caption(text);
            }
        }
    };
    for (row, keys) in KEYS.iter().enumerate() {
        for (col, (caption, key)) in keys.iter().enumerate() {
            if caption.is_empty() {
                continue;
            }
            let b = app.create_control::<Button>(Some(fid), fid);
            let (calc, show, key) = (calc.clone(), show.clone(), *key);
            let btn = &mut app[b];
            btn.set_caption(*caption);
            btn.ctl
                .set_bounds(8 + col as i32 * 44, 42 + row as i32 * 36, 40, 32);
            btn.ctl.tab_stop = false;
            if key == 'k' {
                btn.modal_result = ModalResult::Ok;
                btn.default = true;
            }
            btn.ctl.on_click.set(move |app, _, _| {
                {
                    let mut c = calc.borrow_mut();
                    match key {
                        'k' => {
                            c.press('=');
                        }
                        'z' => {
                            c.press('0');
                            c.press('0');
                        }
                        k => {
                            c.press(k);
                        }
                    }
                }
                show(app);
            });
        }
    }
    {
        let (calc, show) = (calc.clone(), show.clone());
        app[f].form.ctl.on_key_press.set(move |app, _, args| {
            if let Some(ch) = args.ch {
                let k = if ch == '\u{1b}' { 'c' } else { ch };
                if ch != '\r' && calc.borrow_mut().press(k) {
                    args.ch = None;
                    show(app);
                }
            }
        });
    }
    let ok = app.show_modal(fid) == ModalResult::Ok;
    app.destroy(fid);
    let c = calc.borrow();
    (ok && !c.error).then(|| c.value())
}

// ---------------------------------------------------------------------------
// CalculatorDialog
// ---------------------------------------------------------------------------

/// `CalculatorDialog`.
#[derive(Debug)]
pub struct CalculatorDialog {
    pub(crate) base: ComponentBase,
    pub value: f64,
    pub precision: i32,
    pub title: String,
    pub on_show: Event<()>,
    pub on_close: Event<()>,
}

impl Default for CalculatorDialog {
    fn default() -> Self {
        CalculatorDialog {
            base: ComponentBase::default(),
            value: 0.0,
            precision: 15,
            title: "Calculator".into(),
            on_show: Event::new(),
            on_close: Event::new(),
        }
    }
}

impl CalculatorDialog {
    /// Shows the calculator; `true` and `value` the result on OK.
    pub fn execute(&mut self, app: &mut App) -> bool {
        crate::fire!(self.on_show, app, self, &mut ());
        let r = run_calculator(
            app,
            &self.title,
            self.value,
            self.precision.clamp(1, 15) as usize,
        );
        if let Some(v) = r {
            self.value = v;
        }
        crate::fire!(self.on_close, app, self, &mut ());
        r.is_some()
    }
}

crate::impl_component!(CalculatorDialog, class = "CalculatorDialog", base = base);
impl Component for CalculatorDialog {}

crate::published! {
    impl CalculatorDialog {
        @base base;
        Value: Float { get(s) s.value; set(s, v) s.value = v; }
        Precision: Int (precision);
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
        OnShow: Event (on_show);
        OnClose: Event (on_close);
    }
}

// ---------------------------------------------------------------------------
// CalcEdit
// ---------------------------------------------------------------------------

/// `CalcEdit`: a number, typed or worked out on the calculator its button
/// opens.
#[derive(Debug)]
pub struct CalcEdit {
    pub(crate) ctl: ControlBase,
    pub(crate) b: EditBox,
    value: f64,
    pub(crate) decimal_places: i32,
    pub(crate) dialog_title: String,
    pub(crate) direct_input: bool,
    /// `OnAcceptValue`: the calculator's result, before it is taken.
    pub on_accept_value: Event<AcceptValueArgs>,
    pub on_change: Event<()>,
}

/// `OnAcceptValue`: clear `accept` to keep the old value, or change
/// `value`.
#[derive(Clone, Debug, PartialEq)]
pub struct AcceptValueArgs {
    pub value: f64,
    pub accept: bool,
}

impl Default for CalcEdit {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(103, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        let mut c = CalcEdit {
            ctl,
            b: EditBox::new(&[BoxGlyph::Calculator]),
            value: 0.0,
            decimal_places: 2,
            dialog_title: "Calculator".into(),
            direct_input: true,
            on_accept_value: Event::new(),
            on_change: Event::new(),
        };
        c.b.right_aligned = true;
        c.show();
        c
    }
}

impl CalcEdit {
    /// `Value` (`AsFloat`).
    pub fn value(&self) -> f64 {
        self.value
    }
    /// `AsInteger`.
    pub fn as_integer(&self) -> i64 {
        self.value.round() as i64
    }
    /// `Text`: what the edit shows.
    pub fn text(&self) -> String {
        self.b.ed.text()
    }
    pub fn set_value(&mut self, v: f64) {
        self.value = v;
        self.show();
    }
    fn show(&mut self) {
        let s = format!("{:.*}", self.decimal_places.max(0) as usize, self.value);
        self.b.ed.set_text(&s);
        self.ctl.invalidate();
    }
    /// `DecimalPlaces`.
    pub fn decimal_places(&self) -> i32 {
        self.decimal_places
    }
    pub fn set_decimal_places(&mut self, n: i32) {
        self.decimal_places = n.clamp(0, 15);
        self.show();
    }
    crate::property! {
        /// `DialogTitle`.
        dialog_title, set_dialog_title: String;
        /// `DirectInput`.
        direct_input, set_direct_input: bool;
    }
    /// A value from the calculator: `OnAcceptValue`, then the value.
    pub fn accept_value(&mut self, app: &mut App, v: f64) {
        let mut args = AcceptValueArgs {
            value: v,
            accept: true,
        };
        crate::fire!(self.on_accept_value, app, self, &mut args);
        if args.accept {
            self.take(app, args.value);
        }
    }
    fn take(&mut self, app: &mut App, v: f64) {
        let changed = v != self.value;
        self.set_value(v);
        if changed {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    /// Reads the typed text (an expression is worked out).
    pub fn commit(&mut self, app: &mut App) {
        let t = self.b.ed.text();
        let v = crate::lineedit::eval_expression(&t).unwrap_or(self.value);
        self.take(app, v);
    }
    /// Opens the calculator on the value.
    pub fn run_dialog(&mut self, app: &mut App) {
        if self.b.ed.read_only {
            return;
        }
        if let Some(v) = run_calculator(app, &self.dialog_title, self.value, 15) {
            self.accept_value(app, v);
        }
    }
}

crate::impl_component!(CalcEdit, class = "CalcEdit", control = ctl);
impl Component for CalcEdit {
    fn loaded(&mut self, _app: &mut App) {
        self.show();
    }
}

impl Control for CalcEdit {
    fn data_value(&self) -> Option<String> {
        Some(self.value.to_string())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_value(value.trim().parse().unwrap_or(0.0));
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
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        match key {
            VirtualKey::RETURN => self.commit(app),
            VirtualKey(0x73) => self.run_dialog(app),
            VirtualKey::DOWN if args.shift.contains(ShiftKey::Alt) => self.run_dialog(app),
            _ => match self.b.ed.key(app, key, args.shift) {
                LineChange::Ignored => return,
                LineChange::Moved | LineChange::Changed => self.ctl.invalidate(),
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
        if self.direct_input
            && (ch.is_ascii_digit() || "+-*/.,() ".contains(ch))
            && self.b.ed.type_char(ch)
        {
            self.ctl.invalidate();
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        app.set_focus(self.ctl.base.id());
        if self
            .b
            .button_at(self.ctl.width(), self.ctl.height(), args.x, args.y)
            .is_some()
        {
            self.run_dialog(app);
        } else {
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
        let r = self.b.ed.command(app, cmd) != LineChange::Ignored;
        self.ctl.invalidate();
        r
    }
}

crate::published! {
    impl CalcEdit {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Value: Float { get(s) s.value; set(s, v) s.set_value(v); }
        DecimalPlaces: Int { get(s) s.decimal_places; set(s, v) s.set_decimal_places(v); }
        DialogTitle: Str (dialog_title, set_dialog_title);
        DirectInput: Bool (direct_input, set_direct_input);
        ReadOnly: Bool { get(s) s.b.ed.read_only; set(s, v) s.b.ed.read_only = v; }
        OnAcceptValue: Event (on_accept_value);
        OnChange: Event (on_change);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<CalcEdit>();
    classes.register::<CalculatorDialog>();
    crate::event::register_args_type::<AcceptValueArgs>("ccl::calcedit::AcceptValueArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculator_keys() {
        let mut c = Calculator::default();
        for k in "12+3*2=".chars() {
            c.press(k);
        }
        assert_eq!(c.display(), "30");
        c.press('c');
        for k in "7/0=".chars() {
            c.press(k);
        }
        assert_eq!(c.display(), "Error");
        c.press('c');
        c.set_value(1e308);
        for k in "*10=".chars() {
            c.press(k);
        }
        assert_eq!(c.display(), "Error", "CTRLS-30");
        c.press('c');
        for k in "2.5n+1=".chars() {
            c.press(k);
        }
        assert_eq!(c.value(), -1.5);
        c.press('c');
        for k in "200+10%".chars() {
            c.press(k);
        }
        assert_eq!(c.display(), "20");
        c.press('\u{8}');
        assert_eq!(c.display(), "2");
        // Fifteen digits in all, not fifteen decimals.
        #[allow(clippy::excessive_precision)]
        c.set_value(123_456_789.123_456_789);
        assert_eq!(c.display(), "123456789.123457");
    }
}
