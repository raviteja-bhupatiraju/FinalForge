//! `ValidationSummaryList`: the current validation errors of a form, one
//! row each with the error icon; a click focuses the control in error.

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::messages::*;
use crate::types::*;

/// `OnErrorClick`: the row of `control` was clicked.  Set `handled` to keep
/// focus from moving to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ErrorClickArgs {
    pub control: Option<ComponentId>,
    pub message: String,
    pub handled: bool,
}

/// A list of the validation errors of the controls of its form (ASP.NET's
/// `ValidationSummary`, WPF's `Validation.Errors` shown in a list): every
/// failed validation adds a row (the message, the error icon), a control
/// that passes again loses its row.  A click on a row focuses its control.
///
/// The non-visual `ValidationSummary` of the `Validators` component is a
/// different class (JVCL's).
#[derive(Debug)]
pub struct ValidationSummaryList {
    pub(crate) ctl: ControlBase,
    pub(crate) header_text: String,
    pub(crate) auto_hide: bool,
    pub(crate) show_icons: bool,
    entries: Vec<(ComponentId, String)>,
    /// `OnErrorClick`.
    pub on_error_click: Event<ErrorClickArgs>,
    /// `OnChange`: the list of errors changed.
    pub on_change: Event<()>,
}

impl Default for ValidationSummaryList {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(240, 80);
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ctl.border_style = BorderStyle::Single;
        ctl.tab_stop = false;
        ValidationSummaryList {
            ctl,
            header_text: String::new(),
            auto_hide: false,
            show_icons: true,
            entries: Vec::new(),
            on_error_click: Event::new(),
            on_change: Event::new(),
        }
    }
}

const ICON: i32 = crate::extra::errorindicator::ERROR_ICON;

impl ValidationSummaryList {
    crate::property! {
        /// `HeaderText`: a line above the errors ("Please correct these
        /// fields:"); none when empty.
        header_text, set_header_text: String;
        /// `AutoHide`: hidden while there are no errors.
        auto_hide, set_auto_hide: bool;
        /// `ShowIcons`: the error icon before each message.
        show_icons, set_show_icons: bool;
    }
    /// The errors shown: each control with its message, oldest first.
    pub fn errors(&self) -> &[(ComponentId, String)] {
        &self.entries
    }
    /// `Count`.
    pub fn count(&self) -> usize {
        self.entries.len()
    }
    /// Sets (non-empty `message`) or clears the error of `control`.
    pub fn set_error(&mut self, app: &mut App, control: ComponentId, message: &str) {
        let at = self.entries.iter().position(|(c, _)| *c == control);
        let changed = match (at, message.is_empty()) {
            (Some(i), true) => {
                self.entries.remove(i);
                true
            }
            (Some(i), false) if self.entries[i].1 != message => {
                self.entries[i].1 = message.to_string();
                true
            }
            (None, false) => {
                self.entries.push((control, message.to_string()));
                true
            }
            _ => false,
        };
        if changed {
            self.changed(app);
        }
    }
    /// Removes every row.
    pub fn clear(&mut self, app: &mut App) {
        if !self.entries.is_empty() {
            self.entries.clear();
            self.changed(app);
        }
    }
    fn changed(&mut self, app: &mut App) {
        if self.auto_hide {
            let show = !self.entries.is_empty();
            if self.ctl.visible() != show {
                self.ctl.set_visible(show);
            }
        }
        self.ctl.invalidate();
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn row_height(&self, m: &dyn TextMetrics) -> i32 {
        m.text_height(self.ctl.font())
            .max(if m.character_cell().is_some() {
                1
            } else {
                ICON + 2
            })
    }
    /// The row at `y` (client coordinates), if any.
    pub fn row_at(&self, m: &dyn TextMetrics, y: i32) -> Option<usize> {
        let h = self.row_height(m);
        let top = if self.header_text.is_empty() { 0 } else { h } + 1;
        if y < top {
            return None;
        }
        let i = ((y - top) / h.max(1)) as usize;
        (i < self.entries.len()).then_some(i)
    }
    /// `OnErrorClick` for row `i`, then focus to its control.
    pub fn click_row(&mut self, app: &mut App, i: usize) {
        let Some((control, message)) = self.entries.get(i).cloned() else {
            return;
        };
        let mut args = ErrorClickArgs {
            control: Some(control),
            message,
            handled: false,
        };
        crate::fire!(self.on_error_click, app, self, &mut args);
        if !args.handled && app.exists(control) {
            app.set_focus(control);
        }
    }
}

crate::impl_component!(
    ValidationSummaryList,
    class = "ValidationSummaryList",
    control = ctl
);

impl Component for ValidationSummaryList {
    fn loaded(&mut self, _app: &mut App) {
        if self.auto_hide && self.entries.is_empty() && !self.ctl.base.is_designing() {
            self.ctl.set_visible(false);
        }
    }
}

impl Control for ValidationSummaryList {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            let row = self.row_at(app.metrics(), args.y);
            if let Some(i) = row {
                self.click_row(app, i);
            }
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let cell = c.character_cell().is_some();
        let h = {
            let m: &dyn TextMetrics = &*c;
            self.row_height(m)
        };
        let text = if info.font.color == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            info.font.color
        };
        let mut y = 1;
        if !self.header_text.is_empty() {
            let bold = info.font.clone().with_style(FontStyle::Bold);
            c.text_rect(
                Rect::new(2, y, r.right - 2, y + h),
                &self.header_text,
                &bold,
                text,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            y += h;
        }
        let glyph = (!cell && self.show_icons).then(crate::extra::errorindicator::error_glyph);
        for (_, msg) in &self.entries {
            if y >= r.bottom {
                break;
            }
            let mut x = 2;
            if cell && self.show_icons {
                c.text_out(Point::new(x, y), "!", &info.font, Color::RED);
                x += c.text_width("! ", &info.font);
            } else if let Some(g) = &glyph {
                c.draw_image(Point::new(x, y + (h - ICON) / 2), g);
                x += ICON + 4;
            }
            c.text_rect(
                Rect::new(x, y, r.right - 2, y + h),
                msg,
                &info.font,
                if info.enabled { text } else { Color::GRAY_TEXT },
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            y += h;
        }
        if self.ctl.border_style == BorderStyle::Single {
            crate::visuals::ml::frame_or(c, r, Color::System(SystemColor::BtnShadow));
        }
    }
}

crate::published! {
    impl ValidationSummaryList {
        @base ctl;
        #[meta(category = "Appearance", description = "A line above the errors")]
        HeaderText: Str (header_text, set_header_text);
        #[meta(category = "Behavior", description = "Hidden while there are no errors")]
        AutoHide: Bool (auto_hide, set_auto_hide);
        #[meta(category = "Appearance", description = "The error icon before each message", default = "True")]
        ShowIcons: Bool (show_icons, set_show_icons);
        #[meta(category = "Events", description = "A row was clicked (focus then moves to its control)")]
        OnErrorClick: Event (on_error_click);
        OnChange: Event (on_change);
    }
}
