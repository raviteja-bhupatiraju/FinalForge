//! `SpinEdit` and `FloatSpinEdit` (Lazarus `spin.pp`): a number in an
//! edit with up / down arrows.
//!
//! Each is a small container that owns an edit and an up-down (neither is
//! streamed); the value lives in the spin edit and is shown in the edit.

use crate::app::App;
use crate::comctrls::{UpDown, UpDownButton};
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::stdctrls::Edit;
use crate::types::*;

/// The settings both spin edits pass to their edit and arrows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SpinSettings {
    pub(crate) read_only: bool,
    pub(crate) alignment: Alignment,
    pub(crate) auto_select: bool,
    /// `ValueEmpty`: the edit shows nothing (a null value).
    pub(crate) value_empty: bool,
    /// `ThousandSeparator`: groups the integer digits (empty: none).
    pub(crate) thousand_separator: String,
    /// `UpDownVisible`: the arrows show.
    pub(crate) up_down_visible: bool,
    /// `MinRepeatValue`: the fastest auto-repeat of a held arrow, in ms.
    pub(crate) min_repeat_value: i32,
}

impl Default for SpinSettings {
    fn default() -> Self {
        SpinSettings {
            read_only: false,
            alignment: Alignment::LeftJustify,
            auto_select: true,
            value_empty: false,
            thousand_separator: String::new(),
            up_down_visible: true,
            min_repeat_value: 10,
        }
    }
}

impl SpinSettings {
    /// `text` (a number) with its integer digits grouped.
    fn grouped(&self, text: &str) -> String {
        if self.thousand_separator.is_empty() {
            return text.to_string();
        }
        let (sign, rest) = text.strip_prefix('-').map_or(("", text), |r| ("-", r));
        let (int, frac) = rest
            .split_once('.')
            .map_or((rest, None), |(a, b)| (a, Some(b)));
        let n = int.len();
        let mut out = String::from(sign);
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (n - i) % 3 == 0 {
                out.push_str(&self.thousand_separator);
            }
            out.push(c);
        }
        if let Some(f) = frac {
            out.push('.');
            out.push_str(f);
        }
        out
    }
    /// Typed text without the separators.
    fn plain(&self, text: &str) -> String {
        let t = text.trim();
        if self.thousand_separator.is_empty() {
            t.to_string()
        } else {
            t.replace(self.thousand_separator.as_str(), "")
        }
    }
}

/// Settings accessors and the published names both spin edits share.
macro_rules! spin_settings {
    ($ty:ident) => {
        impl $ty {
            fn set_ss(&mut self, f: impl FnOnce(&mut SpinSettings)) {
                let old = self.ss.clone();
                f(&mut self.ss);
                if self.ss != old {
                    self.pending = true;
                    self.ctl.invalidate();
                }
            }
            /// `ReadOnly`: neither typing nor the arrows change the value.
            pub fn read_only(&self) -> bool {
                self.ss.read_only
            }
            pub fn set_read_only(&mut self, v: bool) {
                self.set_ss(|s| s.read_only = v);
            }
            /// `Alignment`.
            pub fn alignment(&self) -> Alignment {
                self.ss.alignment
            }
            pub fn set_alignment(&mut self, v: Alignment) {
                self.set_ss(|s| s.alignment = v);
            }
            /// `AutoSelect`.
            pub fn auto_select(&self) -> bool {
                self.ss.auto_select
            }
            pub fn set_auto_select(&mut self, v: bool) {
                self.set_ss(|s| s.auto_select = v);
            }
            /// `ValueEmpty`: the value is null (the edit shows nothing).
            pub fn value_empty(&self) -> bool {
                self.ss.value_empty
            }
            pub fn set_value_empty(&mut self, v: bool) {
                self.set_ss(|s| s.value_empty = v);
            }
            /// `ThousandSeparator`.
            pub fn thousand_separator(&self) -> &str {
                &self.ss.thousand_separator
            }
            pub fn set_thousand_separator(&mut self, v: impl Into<String>) {
                let v = v.into();
                self.set_ss(|s| s.thousand_separator = v);
            }
            /// `UpDownVisible`.
            pub fn up_down_visible(&self) -> bool {
                self.ss.up_down_visible
            }
            pub fn set_up_down_visible(&mut self, v: bool) {
                self.set_ss(|s| s.up_down_visible = v);
            }
            /// `MinRepeatValue`.
            pub fn min_repeat_value(&self) -> i32 {
                self.ss.min_repeat_value
            }
            pub fn set_min_repeat_value(&mut self, v: i32) {
                self.set_ss(|s| s.min_repeat_value = v);
            }
            /// The inner edit.
            pub fn edit(&self) -> Option<ComponentId> {
                self.parts.edit
            }
        }
    };
}

/// The shared part: the inner edit and arrows, and keeping them laid out.
#[derive(Debug, Default)]
struct SpinParts {
    edit: Option<ComponentId>,
    arrows: Option<ComponentId>,
}

impl SpinParts {
    /// Creates the parts on first use; `on_text` gets the edited text and
    /// `on_step` the arrow clicks, both with the owner taken out.
    fn ensure<T: Component>(
        &mut self,
        app: &mut App,
        me: ComponentId,
        on_text: fn(&mut T, &mut App, String),
        on_step: fn(&mut T, &mut App, UpDownButton),
    ) {
        if self.edit.is_none_or(|e| !app.exists(e)) {
            let e = app.create_control::<Edit>(Some(me), me).id();
            if let Some(ed) = app.get_mut::<Edit>(e) {
                ed.on_editing_done.set(move |app, sender, _| {
                    let text = sender
                        .downcast_ref::<Edit>()
                        .map(|e| e.text().to_string())
                        .unwrap_or_default();
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<T, _>(me, |app, s| on_text(s, app, text));
                    });
                });
                ed.ctl.on_key_down.set(move |app, sender, args| {
                    let step = match args.key {
                        Some(VirtualKey::UP) => Some(UpDownButton::Next),
                        Some(VirtualKey::DOWN) => Some(UpDownButton::Prev),
                        Some(VirtualKey::RETURN) => {
                            let text = sender
                                .downcast_ref::<Edit>()
                                .map(|e| e.text().to_string())
                                .unwrap_or_default();
                            let sid = sender.base().id();
                            app.defer_until_back(sid, move |app| {
                                app.with_taken_as::<T, _>(me, |app, s| on_text(s, app, text));
                            });
                            None
                        }
                        _ => None,
                    };
                    if let Some(b) = step {
                        args.key = None;
                        let sid = sender.base().id();
                        app.defer_until_back(sid, move |app| {
                            app.with_taken_as::<T, _>(me, |app, s| on_step(s, app, b));
                        });
                    }
                });
            }
            self.edit = Some(e);
        }
        if self.arrows.is_none_or(|a| !app.exists(a)) {
            let a = app.create_control::<UpDown>(Some(me), me).id();
            if let Some(ud) = app.get_mut::<UpDown>(a) {
                ud.on_click.set(move |app, sender, args| {
                    let b = args.button;
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<T, _>(me, |app, s| on_step(s, app, b));
                    });
                });
            }
            self.arrows = Some(a);
        }
    }
    fn layout(&self, app: &mut App, size: Size, text: &str, editable: bool, ss: &SpinSettings) {
        let aw = if ss.up_down_visible {
            17.min(size.cx)
        } else {
            0
        };
        let text = if ss.value_empty {
            String::new()
        } else {
            ss.grouped(text)
        };
        if let Some(ed) = self.edit.and_then(|e| app.get_mut::<Edit>(e)) {
            // The edit (and so its frame) spans the whole control: the arrows sit inside it, at its right end.
            let r = Rect::bounds(0, 0, size.cx.max(0), size.cy);
            if ed.ctl.bounds() != r {
                ed.ctl.set_bounds_rect(r);
            }
            if ed.text() != text {
                ed.set_text(text);
            }
            ed.set_read_only(!editable || ss.read_only);
            ed.set_alignment(ss.alignment);
            ed.set_auto_select(ss.auto_select);
        }
        if let Some(c) = self.arrows.and_then(|a| app.control_mut(a)) {
            let r = Rect::bounds((size.cx - aw - 3).max(0), 2, aw, (size.cy - 4).max(0));
            if c.ctl().bounds() != r {
                c.ctl_mut().set_bounds_rect(r);
            }
            if c.ctl().visible() != ss.up_down_visible {
                c.ctl_mut().set_visible(ss.up_down_visible);
            }
        }
    }
}

/// `SpinEdit`: an integer with `MinValue` / `MaxValue` (no limit when
/// `MinValue >= MaxValue`, as in Lazarus) and `Increment`.
#[derive(Debug)]
pub struct SpinEdit {
    pub ctl: ControlBase,
    value: i64,
    pub(crate) min_value: i64,
    pub(crate) max_value: i64,
    pub(crate) increment: i64,
    pub(crate) editor_enabled: bool,
    pub(crate) ss: SpinSettings,
    parts: SpinParts,
    /// The edit must show a changed value or setting (done when idle).
    pending: bool,
    pub on_change: Event<()>,
}

impl Default for SpinEdit {
    fn default() -> Self {
        SpinEdit {
            ctl: ControlBase::with_size(80, 23),
            value: 0,
            min_value: 0,
            max_value: 100,
            increment: 1,
            editor_enabled: true,
            ss: SpinSettings::default(),
            parts: SpinParts::default(),
            pending: false,
            on_change: Event::new(),
        }
    }
}

spin_settings!(SpinEdit);

impl SpinEdit {
    crate::property! {
        /// `Increment`: how far an arrow click steps.
        increment, set_increment: i64;
    }
    /// `MinValue`: the smallest value (no limit when not below `MaxValue`).
    pub fn min_value(&self) -> i64 {
        self.min_value
    }
    /// `MinValue := v`; the value is clamped to the new range.
    pub fn set_min_value(&mut self, v: i64) {
        if v != self.min_value {
            self.min_value = v;
            self.reclamp();
        }
    }
    /// `MaxValue`: the largest value (no limit when not above `MinValue`).
    pub fn max_value(&self) -> i64 {
        self.max_value
    }
    /// `MaxValue := v`; the value is clamped to the new range.
    pub fn set_max_value(&mut self, v: i64) {
        if v != self.max_value {
            self.max_value = v;
            self.reclamp();
        }
    }
    /// `EditorEnabled`: the value can be typed, not only stepped.
    pub fn editor_enabled(&self) -> bool {
        self.editor_enabled
    }
    /// `EditorEnabled := v`; the edit follows when idle.
    pub fn set_editor_enabled(&mut self, v: bool) {
        if v != self.editor_enabled {
            self.editor_enabled = v;
            self.pending = true;
        }
    }
    /// Clamps the value to a changed range (not while loading: the other
    /// limit may come later).
    fn reclamp(&mut self) {
        if !self.ctl.base.is_loading() {
            self.value = self.clamp(self.value);
        }
        self.pending = true;
    }
    /// `Value`: the number shown.
    pub fn value(&self) -> i64 {
        self.value
    }
    fn clamp(&self, v: i64) -> i64 {
        if self.min_value < self.max_value {
            v.clamp(self.min_value, self.max_value)
        } else {
            v
        }
    }
    /// Sets the value without `OnChange`.  While loading the value is kept
    /// as streamed and clamped in `loaded` (`MaxValue` may come later).
    pub fn set_value(&mut self, v: i64) {
        self.value = if self.ctl.base.is_loading() {
            v
        } else {
            self.clamp(v)
        };
        self.pending = true;
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    fn change_to(&mut self, app: &mut App, v: i64) {
        let v = self.clamp(v);
        let changed = v != self.value || self.ss.value_empty;
        self.ss.value_empty = false;
        self.value = v;
        self.relayout(app);
        if changed {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn text_entered(&mut self, app: &mut App, text: String) {
        if text.trim().is_empty() && !self.ss.value_empty {
            self.ss.value_empty = true;
            self.relayout(app);
            crate::fire!(self.on_change, app, self, &mut ());
            return;
        }
        let v = self.ss.plain(&text).parse::<i64>().unwrap_or(self.value);
        self.change_to(app, v);
    }
    fn stepped(&mut self, app: &mut App, b: UpDownButton) {
        if self.ss.read_only {
            return;
        }
        let v = if b == UpDownButton::Next {
            self.value.saturating_add(self.increment)
        } else {
            self.value.saturating_sub(self.increment)
        };
        self.change_to(app, v);
    }
    fn relayout(&mut self, app: &mut App) {
        self.pending = false;
        let me = self.ctl.base.id();
        self.parts
            .ensure::<SpinEdit>(app, me, SpinEdit::text_entered, SpinEdit::stepped);
        self.parts.layout(
            app,
            self.ctl.size(),
            &self.value.to_string(),
            self.editor_enabled,
            &self.ss,
        );
    }
}

crate::impl_component!(SpinEdit, class = "SpinEdit", control = ctl);

impl Component for SpinEdit {
    fn after_construction(&mut self, app: &mut App) {
        self.relayout(app);
    }
    fn loaded(&mut self, app: &mut App) {
        self.value = self.clamp(self.value);
        self.relayout(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        if self.pending {
            self.relayout(app);
        }
    }
}

impl Control for SpinEdit {
    fn data_value(&self) -> Option<String> {
        Some(self.value().to_string())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_value(value.trim().parse().unwrap_or(0));
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn resize(&mut self, app: &mut App) {
        self.relayout(app);
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn paint(&self, c: &mut dyn crate::graphics::Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
    }
}

crate::published! {
    impl SpinEdit {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Value: Int { get(s) s.value; set(s, v) s.set_value(v); }
        MinValue: Int (min_value, set_min_value);
        MaxValue: Int (max_value, set_max_value);
        Increment: Int (increment, set_increment);
        EditorEnabled: Bool (editor_enabled, set_editor_enabled);
        ReadOnly: Bool { get(s) s.ss.read_only; set(s, v) s.set_read_only(v); }
        Alignment: Ident { get(s) s.ss.alignment; set(s, v) s.set_alignment(v); }
        AutoSelect: Bool { get(s) s.ss.auto_select; set(s, v) s.set_auto_select(v); }
        ValueEmpty: Bool { get(s) s.ss.value_empty; set(s, v) s.set_value_empty(v); }
        ThousandSeparator: Str { get(s) s.ss.thousand_separator.clone(); set(s, v) s.set_thousand_separator(v); }
        UpDownVisible: Bool { get(s) s.ss.up_down_visible; set(s, v) s.set_up_down_visible(v); }
        MinRepeatValue: Int { get(s) s.ss.min_repeat_value; set(s, v) s.set_min_repeat_value(v); }
        OnChange: Event (on_change);
    }
}

/// `FloatSpinEdit`: a number with `DecimalPlaces`.
#[derive(Debug)]
pub struct FloatSpinEdit {
    pub(crate) ctl: ControlBase,
    value: f64,
    pub(crate) min_value: f64,
    pub(crate) max_value: f64,
    pub(crate) increment: f64,
    pub(crate) decimal_places: i32,
    pub(crate) editor_enabled: bool,
    pub(crate) ss: SpinSettings,
    parts: SpinParts,
    /// The edit must show a changed value or setting (done when idle).
    pending: bool,
    pub on_change: Event<()>,
}

spin_settings!(FloatSpinEdit);

impl Default for FloatSpinEdit {
    fn default() -> Self {
        FloatSpinEdit {
            ctl: ControlBase::with_size(80, 23),
            value: 0.0,
            min_value: 0.0,
            max_value: 100.0,
            increment: 1.0,
            decimal_places: 2,
            editor_enabled: true,
            ss: SpinSettings::default(),
            parts: SpinParts::default(),
            pending: false,
            on_change: Event::new(),
        }
    }
}

impl FloatSpinEdit {
    crate::property! {
        /// `Increment`: how far an arrow click steps.
        increment, set_increment: f64;
    }
    /// `MinValue`: the smallest value (no limit when not below `MaxValue`).
    pub fn min_value(&self) -> f64 {
        self.min_value
    }
    /// `MinValue := v`; the value is clamped to the new range.
    pub fn set_min_value(&mut self, v: f64) {
        if v != self.min_value {
            self.min_value = v;
            self.reclamp();
        }
    }
    /// `MaxValue`: the largest value (no limit when not above `MinValue`).
    pub fn max_value(&self) -> f64 {
        self.max_value
    }
    /// `MaxValue := v`; the value is clamped to the new range.
    pub fn set_max_value(&mut self, v: f64) {
        if v != self.max_value {
            self.max_value = v;
            self.reclamp();
        }
    }
    /// `EditorEnabled`: the value can be typed, not only stepped.
    pub fn editor_enabled(&self) -> bool {
        self.editor_enabled
    }
    /// `EditorEnabled := v`; the edit follows when idle.
    pub fn set_editor_enabled(&mut self, v: bool) {
        if v != self.editor_enabled {
            self.editor_enabled = v;
            self.pending = true;
        }
    }
    /// Clamps the value to a changed range (not while loading: the other
    /// limit may come later).
    fn reclamp(&mut self) {
        if !self.ctl.base.is_loading() {
            self.value = self.clamp(self.value);
        }
        self.pending = true;
    }
    /// `DecimalPlaces`: the digits shown after the decimal point.
    pub fn decimal_places(&self) -> i32 {
        self.decimal_places
    }
    /// `DecimalPlaces := n`; the edit follows when idle.
    pub fn set_decimal_places(&mut self, n: i32) {
        if n != self.decimal_places {
            self.decimal_places = n;
            self.pending = true;
        }
    }
    /// `Value`: the number shown.
    pub fn value(&self) -> f64 {
        self.value
    }
    fn clamp(&self, v: f64) -> f64 {
        if self.min_value < self.max_value {
            v.clamp(self.min_value, self.max_value)
        } else {
            v
        }
    }
    /// Sets the value without `OnChange`; while loading as for
    /// [`SpinEdit::set_value`].
    pub fn set_value(&mut self, v: f64) {
        self.value = if self.ctl.base.is_loading() {
            v
        } else {
            self.clamp(v)
        };
        self.pending = true;
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    /// The value as shown, with `DecimalPlaces` digits.
    pub fn text(&self) -> String {
        format!("{:.*}", self.decimal_places.max(0) as usize, self.value)
    }
    fn change_to(&mut self, app: &mut App, v: f64) {
        let v = self.clamp(v);
        let changed = (v - self.value).abs() > f64::EPSILON || self.ss.value_empty;
        self.ss.value_empty = false;
        self.value = v;
        self.relayout(app);
        if changed {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn text_entered(&mut self, app: &mut App, text: String) {
        if text.trim().is_empty() && !self.ss.value_empty {
            self.ss.value_empty = true;
            self.relayout(app);
            crate::fire!(self.on_change, app, self, &mut ());
            return;
        }
        let plain = self.ss.plain(&text);
        let v = (if self.ss.thousand_separator == "," {
            plain
        } else {
            plain.replace(',', ".")
        })
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(self.value);
        self.change_to(app, v);
    }
    fn stepped(&mut self, app: &mut App, b: UpDownButton) {
        if self.ss.read_only {
            return;
        }
        let v = if b == UpDownButton::Next {
            self.value + self.increment
        } else {
            self.value - self.increment
        };
        self.change_to(app, v);
    }
    fn relayout(&mut self, app: &mut App) {
        self.pending = false;
        let me = self.ctl.base.id();
        self.parts.ensure::<FloatSpinEdit>(
            app,
            me,
            FloatSpinEdit::text_entered,
            FloatSpinEdit::stepped,
        );
        let text = self.text();
        self.parts
            .layout(app, self.ctl.size(), &text, self.editor_enabled, &self.ss);
    }
}

crate::impl_component!(FloatSpinEdit, class = "FloatSpinEdit", control = ctl);

impl Component for FloatSpinEdit {
    fn after_construction(&mut self, app: &mut App) {
        self.relayout(app);
    }
    fn loaded(&mut self, app: &mut App) {
        self.value = self.clamp(self.value);
        self.relayout(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        if self.pending {
            self.relayout(app);
        }
    }
}

impl Control for FloatSpinEdit {
    fn data_value(&self) -> Option<String> {
        Some(self.value().to_string())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_value(value.trim().parse().unwrap_or(0.0));
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn resize(&mut self, app: &mut App) {
        self.relayout(app);
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn paint(&self, c: &mut dyn crate::graphics::Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
    }
}

crate::published! {
    impl FloatSpinEdit {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Value: Float { get(s) s.value; set(s, v) s.set_value(v); }
        MinValue: Float (min_value, set_min_value);
        MaxValue: Float (max_value, set_max_value);
        Increment: Float (increment, set_increment);
        DecimalPlaces: Int (decimal_places, set_decimal_places);
        EditorEnabled: Bool (editor_enabled, set_editor_enabled);
        ReadOnly: Bool { get(s) s.ss.read_only; set(s, v) s.set_read_only(v); }
        Alignment: Ident { get(s) s.ss.alignment; set(s, v) s.set_alignment(v); }
        AutoSelect: Bool { get(s) s.ss.auto_select; set(s, v) s.set_auto_select(v); }
        ValueEmpty: Bool { get(s) s.ss.value_empty; set(s, v) s.set_value_empty(v); }
        ThousandSeparator: Str { get(s) s.ss.thousand_separator.clone(); set(s, v) s.set_thousand_separator(v); }
        UpDownVisible: Bool { get(s) s.ss.up_down_visible; set(s, v) s.set_up_down_visible(v); }
        MinRepeatValue: Int { get(s) s.ss.min_repeat_value; set(s, v) s.set_min_repeat_value(v); }
        OnChange: Event (on_change);
    }
}
