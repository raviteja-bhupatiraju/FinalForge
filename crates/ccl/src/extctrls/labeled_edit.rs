//! `LabeledEdit`.

use super::*;
use crate::lineedit::EditCharCase;
use crate::stdctrls::Edit;

// ---------------------------------------------------------------------------
// LabeledEdit
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    pub enum LabelPosition {
        Above => "lpAbove",
        Below => "lpBelow",
        Left => "lpLeft",
        Right => "lpRight",
    }
}

/// `EditLabel` (`TBoundLabel`): the label of a [`LabeledEdit`], streamed as
/// a sub-object (`EditLabel.Caption = 'Name'`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoundLabel {
    pub caption: String,
    /// `Hint` of the label.
    pub hint: String,
    /// `Color`: `clDefault` is the parent's.
    pub color: Color,
}

crate::published! {
    impl BoundLabel {
        Caption: Str (caption);
        Hint: Str (hint);
        Color: Color (color);
    }
}

/// The edit settings a [`LabeledEdit`] forwards to its edit.
#[derive(Clone, Debug, PartialEq)]
struct EditSettings {
    read_only: bool,
    max_length: i32,
    password_char: Option<char>,
    text_hint: String,
    char_case: EditCharCase,
    numbers_only: bool,
    alignment: Alignment,
    auto_select: bool,
}

impl Default for EditSettings {
    fn default() -> Self {
        EditSettings {
            read_only: false,
            max_length: 0,
            password_char: None,
            text_hint: String::new(),
            char_case: EditCharCase::Normal,
            numbers_only: false,
            alignment: Alignment::LeftJustify,
            auto_select: true,
        }
    }
}

/// `LabeledEdit`: an edit with its own label.  Here the label lives
/// inside the control's bounds (the label and the edit are child controls
/// owned by it), so moving the control moves both.  The edit's properties
/// are the control's, forwarded to the edit.
#[derive(Debug)]
pub struct LabeledEdit {
    pub(crate) ctl: ControlBase,
    edit_label: BoundLabel,
    label_position: LabelPosition,
    pub(crate) label_spacing: i32,
    text: String,
    settings: EditSettings,
    label: Option<ComponentId>,
    edit: Option<ComponentId>,
    pending: bool,
    pub on_change: Event<()>,
    pub on_editing_done: Event<()>,
}

impl Default for LabeledEdit {
    fn default() -> Self {
        LabeledEdit {
            ctl: ControlBase::with_size(120, 41),
            edit_label: BoundLabel {
                color: Color::DEFAULT,
                ..BoundLabel::default()
            },
            label_position: LabelPosition::Above,
            label_spacing: 3,
            text: String::new(),
            settings: EditSettings::default(),
            label: None,
            edit: None,
            pending: true,
            on_change: Event::new(),
            on_editing_done: Event::new(),
        }
    }
}

macro_rules! forwarded {
    ($( $(#[$m:meta])* $get:ident, $set:ident: $t:ty; )*) => {
        $(
            $(#[$m])*
            pub fn $get(&self) -> $t {
                self.settings.$get.clone()
            }
            $(#[$m])*
            pub fn $set(&mut self, v: $t) {
                if self.settings.$get != v {
                    self.settings.$get = v;
                    self.pending = true;
                }
            }
        )*
    };
}

impl LabeledEdit {
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn set_text(&mut self, s: impl Into<String>) {
        self.text = s.into();
        self.pending = true;
    }
    /// `EditLabel.Caption`.
    pub fn label_caption(&self) -> &str {
        &self.edit_label.caption
    }
    pub fn set_label_caption(&mut self, s: impl Into<String>) {
        self.edit_label.caption = s.into();
        self.pending = true;
    }
    /// `EditLabel`.
    pub fn edit_label(&self) -> &BoundLabel {
        &self.edit_label
    }
    /// `EditLabel` to change (laid out again when idle).
    pub fn edit_label_mut(&mut self) -> &mut BoundLabel {
        self.pending = true;
        &mut self.edit_label
    }
    /// `LabelPosition`: where the label sits relative to the edit.
    pub fn label_position(&self) -> LabelPosition {
        self.label_position
    }
    /// `LabelPosition`: where the label sits relative to the edit.
    pub fn set_label_position(&mut self, p: LabelPosition) {
        self.label_position = p;
        self.pending = true;
    }
    /// `LabelSpacing`: the gap between the label and the edit.
    pub fn label_spacing(&self) -> i32 {
        self.label_spacing
    }
    /// `LabelSpacing`: the gap between the label and the edit.
    pub fn set_label_spacing(&mut self, v: i32) {
        if v != self.label_spacing {
            self.label_spacing = v;
            self.pending = true;
        }
    }
    forwarded! {
        /// `ReadOnly`.
        read_only, set_read_only: bool;
        /// `MaxLength`.
        max_length, set_max_length: i32;
        /// `PasswordChar`.
        password_char, set_password_char: Option<char>;
        /// `TextHint`.
        text_hint, set_text_hint: String;
        /// `CharCase`.
        char_case, set_char_case: EditCharCase;
        /// `NumbersOnly`.
        numbers_only, set_numbers_only: bool;
        /// `Alignment`.
        alignment, set_alignment: Alignment;
        /// `AutoSelect`.
        auto_select, set_auto_select: bool;
    }
    /// The inner edit (for focus and events).
    pub fn edit(&self) -> Option<ComponentId> {
        self.edit
    }
    fn arrange(&mut self, app: &mut App) {
        self.pending = false;
        let me = self.ctl.base.id();
        if self.label.is_none_or(|l| !app.exists(l)) {
            self.label = Some(
                app.create_control::<crate::stdctrls::Label>(Some(me), me)
                    .id(),
            );
        }
        if self.edit.is_none_or(|e| !app.exists(e)) {
            let e = app.create_control::<Edit>(Some(me), me).id();
            if let Some(ed) = app.get_mut::<Edit>(e) {
                ed.on_change.set(move |app, sender, _| {
                    let t = sender
                        .downcast_ref::<Edit>()
                        .map(|e| e.text().to_string())
                        .unwrap_or_default();
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<LabeledEdit, _>(me, |app, le| {
                            // Not the edit's own setup while the form loads.
                            if le.text != t && !le.ctl.base.is_loading() {
                                le.text = t;
                                crate::fire!(le.on_change, app, le, &mut ());
                            }
                        });
                    });
                });
                ed.on_editing_done.set(move |app, sender, _| {
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<LabeledEdit, _>(me, |app, le| {
                            crate::fire!(le.on_editing_done, app, le, &mut ())
                        });
                    });
                });
            }
            self.edit = Some(e);
        }
        let (l, e) = (self.label.unwrap(), self.edit.unwrap());
        let m = app.metrics();
        let font = app.effective_font(me);
        let lh = m.text_height(&font) + 2;
        let lw = m.text_width(&crate::menus::strip_accel(&self.edit_label.caption), &font) + 2;
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let sp = self.label_spacing;
        let eh = 23.min(h);
        let (lr, er) = match self.label_position {
            LabelPosition::Above => (
                Rect::bounds(0, 0, w, lh),
                Rect::bounds(0, (lh + sp).min(h - eh).max(0), w, eh),
            ),
            LabelPosition::Below => (Rect::bounds(0, eh + sp, w, lh), Rect::bounds(0, 0, w, eh)),
            LabelPosition::Left => (
                Rect::bounds(0, (h - lh) / 2, lw, lh),
                Rect::bounds(lw + sp, (h - eh) / 2, (w - lw - sp).max(10), eh),
            ),
            LabelPosition::Right => (
                Rect::bounds(w - lw, (h - lh) / 2, lw, lh),
                Rect::bounds(0, (h - eh) / 2, (w - lw - sp).max(10), eh),
            ),
        };
        if let Some(lb) = app.get_mut::<crate::stdctrls::Label>(l) {
            lb.ctl.auto_size = false;
            // The caption's accelerator focuses the edit.
            if lb.focus_control() != Some(e) {
                lb.set_focus_control(Some(e));
            }
            if lb.caption() != self.edit_label.caption {
                lb.set_caption(self.edit_label.caption.clone());
            }
            if lb.ctl.hint() != self.edit_label.hint {
                lb.ctl.set_hint(self.edit_label.hint.clone());
            }
            if self.edit_label.color != Color::DEFAULT && lb.ctl.color() != self.edit_label.color {
                lb.ctl.set_color(self.edit_label.color);
            }
            if lb.ctl.bounds() != lr {
                lb.ctl.set_bounds_rect(lr);
            }
        }
        let s = self.settings.clone();
        if let Some(ed) = app.get_mut::<Edit>(e) {
            if ed.text() != self.text {
                ed.set_text(self.text.clone());
            }
            if ed.ctl.bounds() != er {
                ed.ctl.set_bounds_rect(er);
            }
            ed.set_read_only(s.read_only);
            ed.set_max_length(s.max_length);
            if ed.password_char() != s.password_char {
                ed.set_password_char(s.password_char);
            }
            ed.set_text_hint(s.text_hint);
            ed.set_char_case(s.char_case);
            ed.set_numbers_only(s.numbers_only);
            ed.set_alignment(s.alignment);
            ed.set_auto_select(s.auto_select);
        }
    }
}

crate::impl_component!(LabeledEdit, class = "LabeledEdit", control = ctl);

impl Component for LabeledEdit {
    fn after_construction(&mut self, app: &mut App) {
        if self.edit_label.caption.is_empty() {
            self.edit_label.caption = "Label".into();
        }
        self.arrange(app);
    }
    fn loaded(&mut self, app: &mut App) {
        self.arrange(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        if self.pending {
            self.arrange(app);
        }
    }
}

impl Control for LabeledEdit {
    fn data_value(&self) -> Option<String> {
        Some(self.text.clone())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_text(value);
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn resize(&mut self, app: &mut App) {
        self.arrange(app);
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
}

crate::published! {
    impl LabeledEdit {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Text: Str { get(s) s.text.clone(); set(s, v) s.set_text(v); }
        EditLabel: Object (edit_label, edit_label_mut);
        #[nostore] LabelCaption: Str { get(s) s.edit_label.caption.clone(); set(s, v) s.set_label_caption(v); }
        LabelPosition: Ident { get(s) s.label_position; set(s, v) s.set_label_position(v); }
        LabelSpacing: Int (label_spacing, set_label_spacing);
        ReadOnly: Bool { get(s) s.settings.read_only; set(s, v) s.set_read_only(v); }
        MaxLength: Int { get(s) s.settings.max_length; set(s, v) s.set_max_length(v); }
        PasswordChar: Str { get(s) s.settings.password_char.map(|c| c.to_string()).unwrap_or_default(); set(s, v) s.set_password_char(v.chars().next().filter(|c| *c != '\0')); }
        TextHint: Str { get(s) s.settings.text_hint.clone(); set(s, v) s.set_text_hint(v); }
        CharCase: Ident { get(s) s.settings.char_case; set(s, v) s.set_char_case(v); }
        NumbersOnly: Bool { get(s) s.settings.numbers_only; set(s, v) s.set_numbers_only(v); }
        Alignment: Ident { get(s) s.settings.alignment; set(s, v) s.set_alignment(v); }
        AutoSelect: Bool { get(s) s.settings.auto_select; set(s, v) s.set_auto_select(v); }
        OnChange: Event (on_change);
        OnEditingDone: Event (on_editing_done);
    }
}
