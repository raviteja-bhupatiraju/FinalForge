//! `ErrorIndicator`: a blinking error icon next to each control that has
//! an error, with the message as its hint.  `Validators` sets and clears
//! the errors when it validates (its `ErrorIndicator` property).

use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Operation};
use crate::controls::*;
use crate::graphics::{Canvas, Image};
use crate::types::*;

crate::ccl_enum! {
    pub enum ErrorBlinkStyle {
        AlwaysBlink => "ebsAlwaysBlink",
        BlinkIfDifferentError => "ebsBlinkIfDifferentError",
        NeverBlink => "ebsNeverBlink",
    }
}

crate::ccl_enum! {
    pub enum ErrorImageAlignment {
        BottomLeft => "eiaBottomLeft",
        BottomRight => "eiaBottomRight",
        MiddleLeft => "eiaMiddleLeft",
        MiddleRight => "eiaMiddleRight",
        TopLeft => "eiaTopLeft",
        TopRight => "eiaTopRight",
    }
}

/// How many times an icon blinks after its error is set (on/off pairs).
const BLINKS: u32 = 3;
/// Size of the error icon.
pub const ERROR_ICON: i32 = 16;

/// The red round "!" icon.
pub fn error_glyph() -> Image {
    let mut img = Image::new(ERROR_ICON, ERROR_ICON);
    let c = (ERROR_ICON as f64 - 1.0) / 2.0;
    for y in 0..ERROR_ICON {
        for x in 0..ERROR_ICON {
            let d = ((x as f64 - c).powi(2) + (y as f64 - c).powi(2)).sqrt();
            if d <= c + 0.3 {
                img.set_pixel(x, y, 0xFFD0_3A2F);
            }
        }
    }
    for y in 3..10 {
        img.set_pixel(7, y, 0xFFFF_FFFF);
        img.set_pixel(8, y, 0xFFFF_FFFF);
    }
    for y in 11..13 {
        img.set_pixel(7, y, 0xFFFF_FFFF);
        img.set_pixel(8, y, 0xFFFF_FFFF);
    }
    img
}

/// `ErrorControl`: the icon shown next to a control.
#[derive(Debug)]
pub struct ErrorMark {
    pub(crate) ctl: ControlBase,
}

impl Default for ErrorMark {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(ERROR_ICON, ERROR_ICON);
        ctl.show_hint = true;
        ctl.visible = false;
        ctl.tab_stop = false;
        ErrorMark { ctl }
    }
}

crate::impl_component!(ErrorMark, class = "ErrorControl", control = ctl);
impl Component for ErrorMark {}
impl Control for ErrorMark {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        if c.character_cell().is_some() {
            c.text_rect(
                Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
                "!",
                &info.font,
                Color::RED,
                Alignment::Center,
                TextLayout::Center,
            );
        } else {
            c.draw_image(Point::new(0, 0), &error_glyph());
        }
    }
}
crate::published! { impl ErrorMark { @base ctl; } }

#[derive(Debug, Clone)]
struct Entry {
    control: ComponentId,
    message: String,
    mark: Option<ComponentId>,
    alignment: ErrorImageAlignment,
    padding: i32,
    /// Remaining visibility toggles of the blink.
    blinks: u32,
}

/// `ErrorIndicator`.
#[derive(Debug)]
pub struct ErrorIndicator {
    pub(crate) base: ComponentBase,
    pub(crate) blink_rate: u32,
    pub(crate) blink_style: ErrorBlinkStyle,
    pub(crate) image_alignment: ErrorImageAlignment,
    pub(crate) image_padding: i32,
    entries: Vec<Entry>,
    /// `ShowValidationErrors` (feature `validation`): show the errors of
    /// every failed validation of the controls of this indicator's form.
    #[cfg(feature = "validation")]
    pub(crate) show_validation_errors: bool,
    next_blink: Option<Instant>,
}

impl Default for ErrorIndicator {
    fn default() -> Self {
        ErrorIndicator {
            base: ComponentBase::default(),
            blink_rate: 250,
            blink_style: ErrorBlinkStyle::BlinkIfDifferentError,
            image_alignment: ErrorImageAlignment::MiddleRight,
            image_padding: 0,
            entries: Vec::new(),
            #[cfg(feature = "validation")]
            show_validation_errors: true,
            next_blink: None,
        }
    }
}

impl ErrorIndicator {
    crate::property! {
        /// `BlinkRate`: milliseconds between blink toggles of a new error icon.
        blink_rate, set_blink_rate: u32;
        /// `BlinkStyle`: when a newly set error icon blinks.
        blink_style, set_blink_style: ErrorBlinkStyle;
        /// `ImageAlignment`: default placement of the icon next to the control.
        image_alignment, set_image_alignment: ErrorImageAlignment;
        /// `ImagePadding`: default gap between the control and the icon, in pixels.
        image_padding, set_image_padding: i32;
    }

    /// `Error[Control]`.
    pub fn error(&self, control: ComponentId) -> &str {
        self.entries
            .iter()
            .find(|e| e.control == control)
            .map_or("", |e| e.message.as_str())
    }
    /// The controls that currently have an error.
    pub fn controls_with_errors(&self) -> Vec<ComponentId> {
        self.entries
            .iter()
            .filter(|e| !e.message.is_empty())
            .map(|e| e.control)
            .collect()
    }
    /// `Error[Control] := message`; an empty message clears the error.
    pub fn set_error(&mut self, app: &mut App, control: ComponentId, message: &str) {
        let (alignment, padding) = (self.image_alignment, self.image_padding);
        let i = match self.entries.iter().position(|e| e.control == control) {
            Some(i) => i,
            None => {
                if message.is_empty() {
                    return;
                }
                self.entries.push(Entry {
                    control,
                    message: String::new(),
                    mark: None,
                    alignment,
                    padding,
                    blinks: 0,
                });
                self.entries.len() - 1
            }
        };
        let changed = self.entries[i].message != message;
        self.entries[i].message = message.to_string();
        let blink = match self.blink_style {
            ErrorBlinkStyle::AlwaysBlink => true,
            ErrorBlinkStyle::BlinkIfDifferentError => changed,
            ErrorBlinkStyle::NeverBlink => false,
        };
        if !message.is_empty() && blink {
            self.entries[i].blinks = BLINKS * 2;
            self.next_blink =
                Some(Instant::now() + Duration::from_millis(self.blink_rate.max(1) as u64));
        }
        self.update_mark(app, i);
    }
    /// `ImageAlignment[Control]` / `ImagePadding[Control]`.
    pub fn set_placement(
        &mut self,
        app: &mut App,
        control: ComponentId,
        alignment: ErrorImageAlignment,
        padding: i32,
    ) {
        if let Some(i) = self.entries.iter().position(|e| e.control == control) {
            self.entries[i].alignment = alignment;
            self.entries[i].padding = padding;
            self.update_mark(app, i);
        }
    }
    /// `ClearErrors`.
    pub fn clear_errors(&mut self, app: &mut App) {
        for i in 0..self.entries.len() {
            self.entries[i].message.clear();
            self.update_mark(app, i);
        }
    }

    /// Creates, places, shows or hides the icon of entry `i`.
    fn update_mark(&mut self, app: &mut App, i: usize) {
        let e = self.entries[i].clone();
        let Some(parent) = app.control(e.control).and_then(|c| c.ctl().parent()) else {
            return;
        };
        let mark = match e.mark.filter(|m| app.exists(*m)) {
            Some(m) => m,
            None => {
                if e.message.is_empty() {
                    return;
                }
                let me = self.base.id();
                let m = app.create_control::<ErrorMark>(Some(me), parent).id();
                self.entries[i].mark = Some(m);
                m
            }
        };
        if app.control(mark).and_then(|c| c.ctl().parent()) != Some(parent) {
            app.set_parent(mark, Some(parent));
        }
        let b = app
            .control(e.control)
            .map(|c| c.ctl().bounds())
            .unwrap_or_default();
        let s = ERROR_ICON;
        let p = e.padding;
        let (x, y) = match e.alignment {
            ErrorImageAlignment::BottomLeft => (b.left - s - p, b.bottom - s),
            ErrorImageAlignment::BottomRight => (b.right + p, b.bottom - s),
            ErrorImageAlignment::MiddleLeft => (b.left - s - p, b.top + (b.height() - s) / 2),
            ErrorImageAlignment::MiddleRight => (b.right + p, b.top + (b.height() - s) / 2),
            ErrorImageAlignment::TopLeft => (b.left - s - p, b.top),
            ErrorImageAlignment::TopRight => (b.right + p, b.top),
        };
        let show = !e.message.is_empty() && e.blinks.is_multiple_of(2);
        if let Some(c) = app.control_mut(mark) {
            let cb = c.ctl_mut();
            if cb.bounds() != Rect::bounds(x, y, s, s) {
                cb.set_bounds(x, y, s, s);
            }
            if cb.hint() != e.message {
                cb.set_hint(e.message.clone());
            }
            if cb.visible() != show {
                cb.set_visible(show);
            }
        }
        // Keep the icon above its neighbors.
        if let Some(pc) = app.control_mut(parent) {
            let kids = &mut pc.ctl_mut().children;
            if kids.last() != Some(&mark) {
                kids.retain(|k| *k != mark);
                kids.push(mark);
                pc.ctl_mut().mark_dirty(Dirty::ZORDER);
            }
        }
    }
}

crate::impl_component!(ErrorIndicator, class = "ErrorIndicator", base = base);

impl Component for ErrorIndicator {
    fn wants_idle(&self) -> bool {
        // Cleared entries stay in the list but need no idle work.
        self.next_blink.is_some() || self.entries.iter().any(|e| !e.message.is_empty())
    }
    fn idle(&mut self, app: &mut App) {
        let now = Instant::now();
        let blink_due = self.next_blink.is_some_and(|t| now >= t);
        if blink_due {
            let mut any = false;
            for e in &mut self.entries {
                if e.blinks > 0 {
                    e.blinks -= 1;
                    any |= e.blinks > 0;
                }
            }
            self.next_blink =
                any.then(|| now + Duration::from_millis(self.blink_rate.max(1) as u64));
        }
        // Follow the controls (they may move or be resized).
        for i in 0..self.entries.len() {
            if !self.entries[i].message.is_empty() || blink_due {
                self.update_mark(app, i);
            }
        }
    }
    fn notification(&mut self, app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            let gone: Vec<Option<ComponentId>> = self
                .entries
                .iter()
                .filter(|e| e.control == component)
                .map(|e| e.mark)
                .collect();
            self.entries.retain(|e| e.control != component);
            for m in gone.into_iter().flatten() {
                if app.exists(m) {
                    app.destroy(m);
                }
            }
            for e in &mut self.entries {
                if e.mark == Some(component) {
                    e.mark = None;
                }
            }
        }
    }
}

#[cfg(not(feature = "validation"))]
crate::published! {
    impl ErrorIndicator {
        @base base;
        BlinkRate: Int (blink_rate, set_blink_rate);
        BlinkStyle: Ident (blink_style, set_blink_style);
        ImageAlignment: Ident (image_alignment, set_image_alignment);
        ImagePadding: Int (image_padding, set_image_padding);
    }
}

#[cfg(feature = "validation")]
impl ErrorIndicator {
    crate::property! {
        /// `ShowValidationErrors`: the errors of failed validations of the
        /// controls of this indicator's form show by themselves (default
        /// true; `ccl::validation`).
        show_validation_errors, set_show_validation_errors: bool;
    }
}

#[cfg(feature = "validation")]
crate::published! {
    impl ErrorIndicator {
        @base base;
        BlinkRate: Int (blink_rate, set_blink_rate);
        BlinkStyle: Ident (blink_style, set_blink_style);
        ImageAlignment: Ident (image_alignment, set_image_alignment);
        ImagePadding: Int (image_padding, set_image_padding);
        #[meta(category = "Behavior", description = "Show the errors of failed validations of the form's controls", default = "True")]
        ShowValidationErrors: Bool (show_validation_errors, set_show_validation_errors);
    }
}
