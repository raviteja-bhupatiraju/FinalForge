//! `DBNavigator`: a row of buttons that move a dataset's cursor (first,
//! prior, next, last) and change its records (insert, delete, edit, post,
//! cancel, refresh).  Each button is enabled only when it can act.

use super::{DataOp, DataSetCore, apply, data_set, source_data_set};
use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase, PaintInfo};
use crate::graphics::{Canvas, PenStyle};
use crate::messages::MouseArgs;
use crate::types::*;

crate::ccl_enum! {
    /// `TNavigateBtn`.
    pub enum NavigateButton {
        First => "nbFirst",
        Prior => "nbPrior",
        Next => "nbNext",
        Last => "nbLast",
        Insert => "nbInsert",
        Delete => "nbDelete",
        Edit => "nbEdit",
        Post => "nbPost",
        Cancel => "nbCancel",
        Refresh => "nbRefresh",
    }
}
pub type NavigateButtons = EnumSet<NavigateButton>;

crate::ccl_enum! {
    /// `TDBNavButtonDirection`: the buttons in a row or a column.
    pub enum NavigatorDirection {
        Horizontal => "nbdHorizontal",
        Vertical => "nbdVertical",
    }
}

/// `BeforeAction`: the button about to act; set `abort` to stop it.
#[derive(Clone, Debug, PartialEq)]
pub struct NavigateClickArgs {
    pub button: NavigateButton,
    pub abort: bool,
}

const ALL: [NavigateButton; 10] = [
    NavigateButton::First,
    NavigateButton::Prior,
    NavigateButton::Next,
    NavigateButton::Last,
    NavigateButton::Insert,
    NavigateButton::Delete,
    NavigateButton::Edit,
    NavigateButton::Post,
    NavigateButton::Cancel,
    NavigateButton::Refresh,
];

impl NavigateButton {
    pub fn op(self) -> DataOp {
        match self {
            NavigateButton::First => DataOp::First,
            NavigateButton::Prior => DataOp::Prior,
            NavigateButton::Next => DataOp::Next,
            NavigateButton::Last => DataOp::Last,
            NavigateButton::Insert => DataOp::Insert,
            NavigateButton::Delete => DataOp::Delete,
            NavigateButton::Edit => DataOp::Edit,
            NavigateButton::Post => DataOp::Post,
            NavigateButton::Cancel => DataOp::Cancel,
            NavigateButton::Refresh => DataOp::Refresh,
        }
    }
    fn hint(self) -> &'static str {
        crate::bstr!(self.english_hint())
    }
    #[inline]
    fn english_hint(self) -> &'static str {
        match self {
            NavigateButton::First => "First record",
            NavigateButton::Prior => "Prior record",
            NavigateButton::Next => "Next record",
            NavigateButton::Last => "Last record",
            NavigateButton::Insert => "Insert record",
            NavigateButton::Delete => "Delete record",
            NavigateButton::Edit => "Edit record",
            NavigateButton::Post => "Post edit",
            NavigateButton::Cancel => "Cancel edit",
            NavigateButton::Refresh => "Refresh data",
        }
    }
    /// Whether the button can act on `c`.
    fn enabled(self, c: &DataSetCore) -> bool {
        let browsing = c.active() && !c.modified();
        match self {
            NavigateButton::First | NavigateButton::Prior => {
                c.active() && (!c.bof() || c.modified())
            }
            NavigateButton::Next | NavigateButton::Last => c.active() && (!c.eof() || c.modified()),
            NavigateButton::Insert => c.can_modify(),
            NavigateButton::Delete => c.can_modify() && (c.record_count() > 0 || c.modified()),
            NavigateButton::Edit => browsing && c.can_modify() && c.record_count() > 0,
            NavigateButton::Post | NavigateButton::Cancel => c.modified(),
            NavigateButton::Refresh => browsing,
        }
    }
}

#[derive(Debug)]
pub struct DBNavigator {
    pub(crate) ctl: ControlBase,
    data_source: Option<ComponentId>,
    visible: NavigateButtons,
    /// Which buttons can act (worked out on idle, painted from here).
    enabled: NavigateButtons,
    pressed: Option<NavigateButton>,
    /// `ConfirmDelete`: ask before deleting a record.
    pub confirm_delete: bool,
    /// `Flat`: buttons without a frame until pressed.
    pub flat: bool,
    /// `Hints`: the buttons' hints, in button order (empty: the usual).
    pub hints: Vec<String>,
    /// `Direction`: a row (`nbdHorizontal`) or a column of buttons.
    pub direction: NavigatorDirection,
    /// `Images`: an image list whose images 0..9 replace the glyphs (in
    /// button order).
    pub images: Option<ComponentId>,
    /// `BeforeAction`: a button is about to act (it can be stopped).
    pub before_action: crate::event::Event<NavigateClickArgs>,
    /// Delphi's `OnClick(Button)`: the button clicked, after it acted.
    pub on_navigate: crate::event::Event<NavigateButton>,
}

impl Default for DBNavigator {
    fn default() -> Self {
        DBNavigator {
            ctl: ControlBase::with_size(241, 25),
            data_source: None,
            visible: NavigateButtons::of(&ALL),
            enabled: NavigateButtons::empty(),
            pressed: None,
            confirm_delete: true,
            flat: false,
            hints: Vec::new(),
            direction: NavigatorDirection::Horizontal,
            images: None,
            before_action: crate::event::Event::new(),
            on_navigate: crate::event::Event::new(),
        }
    }
}

impl DBNavigator {
    pub fn data_source(&self) -> Option<ComponentId> {
        self.data_source
    }
    pub fn set_data_source(&mut self, s: Option<ComponentId>) {
        self.data_source = s;
    }
    /// `VisibleButtons`.
    pub fn visible_buttons(&self) -> NavigateButtons {
        self.visible
    }
    pub fn set_visible_buttons(&mut self, v: NavigateButtons) {
        self.visible = v;
        self.ctl.invalidate();
    }
    fn shown(&self) -> Vec<NavigateButton> {
        ALL.into_iter()
            .filter(|b| self.visible.contains(*b))
            .collect()
    }
    /// The button at `(x, y)` (client coordinates).
    fn button_at(&self, x: i32, y: i32) -> Option<NavigateButton> {
        let shown = self.shown();
        let (at, size) = if self.direction == NavigatorDirection::Vertical {
            (y, self.ctl.height())
        } else {
            (x, self.ctl.width())
        };
        let i = (at.max(0) as usize * shown.len()) / size.max(1) as usize;
        shown.get(i).copied()
    }
    /// Button `i` of `n`'s rectangle.
    fn button_rect(&self, i: i32, n: i32) -> Rect {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        if self.direction == NavigatorDirection::Vertical {
            Rect::new(0, i * h / n, w, (i + 1) * h / n)
        } else {
            Rect::new(i * w / n, 0, (i + 1) * w / n, h)
        }
    }
    /// The hint of button `b`.
    fn hint_of(&self, b: NavigateButton) -> String {
        let i = ALL.iter().position(|x| *x == b).unwrap_or(0);
        self.hints
            .get(i)
            .filter(|h| !h.is_empty())
            .cloned()
            .unwrap_or_else(|| b.hint().to_string())
    }
    /// Whether button `b` can act now.
    pub fn button_enabled(&self, b: NavigateButton) -> bool {
        self.enabled.contains(b)
    }

    /// Clicks button `b` (as the user would).
    pub fn click_button(&mut self, app: &mut App, b: NavigateButton) {
        let Some(ds) = self.data_source.and_then(|s| source_data_set(app, s)) else {
            return;
        };
        let mut a = NavigateClickArgs {
            button: b,
            abort: false,
        };
        crate::fire!(self.before_action, app, self, &mut a);
        if a.abort {
            return;
        }
        if b == NavigateButton::Delete && self.confirm_delete {
            let r = app.message_dlg(
                "Delete",
                "Delete the record?",
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r != crate::types::ModalResult::Yes {
                return;
            }
        }
        if let Err(e) = apply(app, ds, b.op())
            && e != super::ABORTED
        {
            app.message_dlg(
                "Data",
                &e,
                MsgDlgType::Error,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
        }
        let mut btn = b;
        crate::fire!(self.on_navigate, app, self, &mut btn);
        self.update_enabled(app);
    }

    fn update_enabled(&mut self, app: &App) {
        let core = self
            .data_source
            .and_then(|s| source_data_set(app, s))
            .and_then(|d| data_set(app, d));
        let enabled = core.map_or(NavigateButtons::empty(), |c| {
            NavigateButtons::of(&ALL.into_iter().filter(|b| b.enabled(c)).collect::<Vec<_>>())
        });
        if enabled != self.enabled {
            self.enabled = enabled;
            self.ctl.invalidate();
        }
    }
}

crate::impl_component!(DBNavigator, class = "DBNavigator", control = ctl);

impl Component for DBNavigator {
    fn wants_idle(&self) -> bool {
        true
    }
    fn idle(&mut self, app: &mut App) {
        self.update_enabled(app);
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove {
            if self.data_source == Some(component) {
                self.data_source = None;
            }
            if self.images == Some(component) {
                self.images = None;
            }
        }
    }
}

/// A filled triangle pointing left (`dir < 0`) or right, `h` high, its
/// tip at `x`.
fn triangle(c: &mut dyn Canvas, x: i32, cy: i32, h: i32, dir: i32, color: Color) {
    let half = h / 2;
    for dy in -half..=half {
        // Each row runs from the tip's side, indented by its distance
        // from the middle, to the triangle's base.
        let (a, b) = if dir < 0 {
            (x + dy.abs(), x + half)
        } else {
            (x - half, x - dy.abs())
        };
        c.line(
            Point::new(a, cy + dy),
            Point::new(b + 1, cy + dy),
            color,
            PenStyle::Solid,
        );
    }
}

/// What a navigator button shows on a character grid, where the drawn shapes would be a few stray strokes.
fn cell_glyph(b: NavigateButton) -> &'static str {
    match b {
        NavigateButton::First => "|<",
        NavigateButton::Prior => "<",
        NavigateButton::Next => ">",
        NavigateButton::Last => ">|",
        NavigateButton::Insert => "+",
        NavigateButton::Delete => "-",
        NavigateButton::Edit => "✎",
        NavigateButton::Post => "✓",
        NavigateButton::Cancel => "×",
        NavigateButton::Refresh => "↻",
    }
}

fn glyph(c: &mut dyn Canvas, b: NavigateButton, r: Rect, color: Color, font: &Font) {
    if c.whole_cells() {
        return c.text_rect(
            r,
            cell_glyph(b),
            font,
            color,
            Alignment::Center,
            TextLayout::Center,
        );
    }
    let (cx, cy) = (
        i32::midpoint(r.left, r.right),
        i32::midpoint(r.top, r.bottom),
    );
    let h = (r.height() - 10).clamp(5, 11) | 1;
    let bar = |c: &mut dyn Canvas, x: i32| {
        c.fill_rect(Rect::new(x, cy - h / 2, x + 2, cy + h / 2 + 1), color)
    };
    match b {
        NavigateButton::First => {
            bar(c, cx - h / 2 - 2);
            triangle(c, cx - h / 2 + 1, cy, h, -1, color);
        }
        NavigateButton::Prior => triangle(c, cx - h / 4, cy, h, -1, color),
        NavigateButton::Next => triangle(c, cx + h / 4, cy, h, 1, color),
        NavigateButton::Last => {
            triangle(c, cx + h / 2 - 1, cy, h, 1, color);
            bar(c, cx + h / 2 + 1);
        }
        NavigateButton::Insert => {
            c.fill_rect(Rect::new(cx - h / 2, cy - 1, cx + h / 2 + 1, cy + 1), color);
            c.fill_rect(Rect::new(cx - 1, cy - h / 2, cx + 1, cy + h / 2 + 1), color);
        }
        NavigateButton::Delete => {
            c.fill_rect(Rect::new(cx - h / 2, cy - 1, cx + h / 2 + 1, cy + 1), color)
        }
        NavigateButton::Edit => {
            // A pencil: a slanted stroke.
            for i in 0..h {
                c.fill_rect(
                    Rect::new(
                        cx - h / 2 + i,
                        cy + h / 2 - i - 1,
                        cx - h / 2 + i + 2,
                        cy + h / 2 - i + 1,
                    ),
                    color,
                );
            }
        }
        NavigateButton::Post => {
            // A check mark.
            for i in 0..h / 3 {
                c.fill_rect(
                    Rect::new(cx - h / 2 + i, cy + i - 1, cx - h / 2 + i + 2, cy + i + 1),
                    color,
                );
            }
            for i in 0..(2 * h) / 3 + 1 {
                c.fill_rect(
                    Rect::new(
                        cx - h / 2 + h / 3 + i,
                        cy + h / 3 - i - 1,
                        cx - h / 2 + h / 3 + i + 2,
                        cy + h / 3 - i + 1,
                    ),
                    color,
                );
            }
        }
        NavigateButton::Cancel => {
            for i in 0..h {
                c.fill_rect(
                    Rect::new(
                        cx - h / 2 + i,
                        cy - h / 2 + i,
                        cx - h / 2 + i + 2,
                        cy - h / 2 + i + 2,
                    ),
                    color,
                );
                c.fill_rect(
                    Rect::new(
                        cx + h / 2 - i - 1,
                        cy - h / 2 + i,
                        cx + h / 2 - i + 1,
                        cy - h / 2 + i + 2,
                    ),
                    color,
                );
            }
        }
        NavigateButton::Refresh => {
            c.frame_rect(
                Rect::new(cx - h / 2, cy - h / 2, cx + h / 2 + 1, cy + h / 2 + 1),
                color,
            );
            triangle(c, cx + h / 2 + 2, cy - h / 2, 5, 1, color);
        }
    }
}

impl Control for DBNavigator {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            self.pressed = self
                .button_at(args.x, args.y)
                .filter(|b| self.enabled.contains(*b));
            if let Some(b) = self.pressed {
                let h = self.hint_of(b);
                self.ctl.set_hint(&h);
            }
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        let pressed = self.pressed.take();
        self.ctl.invalidate();
        let inside =
            args.x >= 0 && args.y >= 0 && args.x < self.ctl.width() && args.y < self.ctl.height();
        if let Some(b) = pressed.filter(|b| inside && self.button_at(args.x, args.y) == Some(*b)) {
            self.click_button(app, b);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_buttons(None, c, info);
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let images = self
            .images
            .and_then(|i| app.get::<crate::imglist::ImageList>(i));
        self.paint_buttons(images, c, info);
    }
}

impl DBNavigator {
    fn paint_buttons(
        &self,
        images: Option<&crate::imglist::ImageList>,
        c: &mut dyn Canvas,
        info: &PaintInfo,
    ) {
        let shown = self.shown();
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), Color::BTN_FACE);
        let n = shown.len().max(1) as i32;
        for (i, b) in shown.into_iter().enumerate() {
            let r = self.button_rect(i as i32, n);
            let down = self.pressed == Some(b);
            if !self.flat || down {
                c.frame_3d(r, !down, 1);
            }
            let enabled = self.enabled.contains(b) && info.enabled;
            let color = if enabled {
                Color::BTN_TEXT
            } else {
                Color::GRAY_TEXT
            };
            let r = if down {
                Rect::new(r.left + 1, r.top + 1, r.right + 1, r.bottom + 1)
            } else {
                r
            };
            let index = ALL.iter().position(|x| *x == b).unwrap_or(0) as i32;
            match images.filter(|l| index < l.count() as i32) {
                Some(l) => l.draw(
                    c,
                    Point::new(
                        i32::midpoint(r.left, r.right) - l.width / 2,
                        i32::midpoint(r.top, r.bottom) - l.height / 2,
                    ),
                    index,
                    enabled,
                ),
                None => glyph(c, b, r, color, &info.font),
            }
        }
    }
}

crate::published! {
    impl DBNavigator {
        @base ctl;
        DataSource: Ref { get(s) s.data_source; set(s, v) s.set_data_source(v); }
        VisibleButtons: Set { get(s) s.visible; set(s, v) s.set_visible_buttons(v); }
        ConfirmDelete: Bool { get(s) s.confirm_delete; set(s, v) s.confirm_delete = v; }
        Flat: Bool { get(s) s.flat; set(s, v) { s.flat = v; s.ctl.invalidate(); }; }
        Hints: Strings { get(s) s.hints.clone(); set(s, v) s.hints = v; }
        Direction: Ident { get(s) s.direction; set(s, v) { s.direction = v; s.ctl.invalidate(); }; }
        Images: Ref { get(s) s.images; set(s, v) s.images = v; }
        BeforeAction: Event (before_action);
        OnNavigate: Event (on_navigate);
    }
}
