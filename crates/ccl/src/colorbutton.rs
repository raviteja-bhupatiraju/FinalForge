//! `ColorButton` (LCL `TColorButton`, JVCL `TJvOfficeColorButton`): a
//! button showing a color.  A click opens the color dialog, or with
//! `DropDownPalette` a palette of standard colors with "More colors...".

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::forms::Form;
use crate::graphics::{Canvas, TextMetrics};
use crate::messages::*;
use crate::types::*;

/// The colors of the drop-down palette, eight to a row.
pub const PALETTE_COLORS: [Color; 40] = [
    Color::Rgb(0, 0, 0),
    Color::Rgb(153, 51, 0),
    Color::Rgb(51, 51, 0),
    Color::Rgb(0, 51, 0),
    Color::Rgb(0, 51, 102),
    Color::Rgb(0, 0, 128),
    Color::Rgb(51, 51, 153),
    Color::Rgb(51, 51, 51),
    Color::Rgb(128, 0, 0),
    Color::Rgb(255, 102, 0),
    Color::Rgb(128, 128, 0),
    Color::Rgb(0, 128, 0),
    Color::Rgb(0, 128, 128),
    Color::Rgb(0, 0, 255),
    Color::Rgb(102, 102, 153),
    Color::Rgb(128, 128, 128),
    Color::Rgb(255, 0, 0),
    Color::Rgb(255, 153, 0),
    Color::Rgb(153, 204, 0),
    Color::Rgb(51, 153, 102),
    Color::Rgb(51, 204, 204),
    Color::Rgb(51, 102, 255),
    Color::Rgb(128, 0, 128),
    Color::Rgb(153, 153, 153),
    Color::Rgb(255, 0, 255),
    Color::Rgb(255, 204, 0),
    Color::Rgb(255, 255, 0),
    Color::Rgb(0, 255, 0),
    Color::Rgb(0, 255, 255),
    Color::Rgb(0, 204, 255),
    Color::Rgb(153, 51, 102),
    Color::Rgb(192, 192, 192),
    Color::Rgb(255, 153, 204),
    Color::Rgb(255, 204, 153),
    Color::Rgb(255, 255, 153),
    Color::Rgb(204, 255, 204),
    Color::Rgb(204, 255, 255),
    Color::Rgb(153, 204, 255),
    Color::Rgb(204, 153, 255),
    Color::Rgb(255, 255, 255),
];

const CELL: i32 = 18;
const COLS: i32 = 8;

/// `ColorButton`.
#[derive(Debug)]
pub struct ColorButton {
    pub ctl: ControlBase,
    button_color: Color,
    pub(crate) button_color_size: i32,
    pub(crate) border_width: i32,
    pub(crate) color_dialog: Option<ComponentId>,
    pub(crate) drop_down_palette: bool,
    pub(crate) flat: bool,
    pressed: bool,
    hover: crate::visuals::HoverFade,
    /// The open palette window.
    palette: Option<ComponentId>,
    /// `OnColorChanged`: the user picked a color.
    pub on_color_changed: Event<()>,
}

impl Default for ColorButton {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(75, 25);
        ctl.tab_stop = true;
        ColorButton {
            ctl,
            button_color: Color::BLACK,
            button_color_size: 16,
            border_width: 2,
            color_dialog: None,
            drop_down_palette: false,
            flat: false,
            pressed: false,
            hover: crate::visuals::HoverFade::new(),
            palette: None,
            on_color_changed: Event::new(),
        }
    }
}

impl ColorButton {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `ButtonColorSize`: the swatch's size in pixels.
        button_color_size, set_button_color_size: i32 => Dirty::PAINT;
        /// `BorderWidth`: the swatch's frame width.
        border_width, set_border_width: i32 => Dirty::PAINT;
        /// `ColorDialog`: the dialog a click opens (none: the system's).
        color_dialog, set_color_dialog: Option<ComponentId>;
        /// `DropDownPalette`: a click opens a palette instead of the dialog.
        drop_down_palette, set_drop_down_palette: bool => Dirty::PAINT;
        /// `Flat`: the face shows only while hot or pressed.
        flat, set_flat: bool => Dirty::PAINT;
    }
    /// `ButtonColor`: the color shown.
    pub fn button_color(&self) -> Color {
        self.button_color
    }
    /// `ButtonColor` from code: no `OnColorChanged`.
    pub fn set_button_color(&mut self, c: Color) {
        if c != self.button_color {
            self.button_color = c;
            self.ctl.invalidate();
        }
    }
    /// The palette window while it is open.
    pub fn palette_window(&self) -> Option<ComponentId> {
        self.palette
    }
    /// Sets the color as the user does (`OnColorChanged`).
    pub fn pick(&mut self, app: &mut App, c: Color) {
        self.close_palette(app);
        if c != self.button_color {
            self.button_color = c;
            self.ctl.invalidate();
            crate::fire!(self.on_color_changed, app, self, &mut ());
        }
    }
    /// The color dialog (`ColorDialog`, or the widgetset's).
    pub fn choose_with_dialog(&mut self, app: &mut App) {
        let initial = self.button_color;
        let chosen = match self.color_dialog.filter(|d| app.exists(*d)) {
            Some(d) => app
                .with_taken_as::<crate::dialogs::ColorDialog, _>(d, |app, dlg| {
                    dlg.set_color(initial);
                    dlg.execute(app).then(|| dlg.color())
                })
                .flatten(),
            None => app.with_ws(|app, ws| ws.color_dialog(app, initial)),
        };
        if let Some(c) = chosen {
            self.pick(app, c);
        }
    }
    /// Opens the palette under the button.
    pub fn drop_down(&mut self, app: &mut App) {
        if self.palette.is_some() {
            self.close_palette(app);
            return;
        }
        let me = self.ctl.base.id();
        let Some(parent) = self.ctl.parent() else {
            return;
        };
        // Screen position: the root window's client area plus the offset.
        let mut root = parent;
        while let Some(p) = app.control(root).and_then(|c| c.ctl().parent()) {
            root = p;
        }
        let rb = app
            .control(root)
            .map(|c| c.ctl().bounds())
            .unwrap_or_default();
        let b = self.ctl.bounds();
        let at = app
            .client_to_form(parent, Point::new(b.left, b.bottom))
            .offset(rb.left, rb.top);
        let rows = PALETTE_COLORS.len() as i32 / COLS;
        let (w, h) = (COLS * CELL + 8, rows * CELL + 8 + 24);
        let f = app.create::<Form>(None);
        let fid = f.id();
        {
            let form = &mut app[f];
            form.form.set_border_style(FormBorderStyle::None);
            form.form.set_form_style(FormStyle::StayOnTop);
            form.form.set_position(Position::Designed);
            form.form.ctl.set_bounds(at.x, at.y, w, h);
            form.form.on_deactivate.set(move |app, _, _| {
                // Clicked away: close (the button learns at its next look).
                if let Some(f) = app.form_mut(fid) {
                    f.ctl_mut().set_visible(false);
                }
                app.release(fid);
            });
        }
        let g = app.create_control::<ColorPaletteGrid>(Some(fid), fid);
        app[g].button = Some(me);
        app[g].selected = self.button_color;
        app.show_form(fid);
        self.palette = Some(fid);
    }
    fn close_palette(&mut self, app: &mut App) {
        if let Some(p) = self.palette.take()
            && app.exists(p)
        {
            if let Some(f) = app.form_mut(p) {
                f.ctl_mut().set_visible(false);
            }
            app.release(p);
        }
    }
    /// The swatch's rectangle (client coordinates).
    pub fn swatch_rect(&self) -> Rect {
        let s = self.button_color_size.max(4);
        let h = self.ctl.height();
        let arrow = if self.drop_down_palette { 12 } else { 0 };
        if self.ctl.caption().is_empty() {
            let w = self.ctl.width() - arrow;
            Rect::bounds((w - s) / 2, (h - s) / 2, s, s)
        } else {
            Rect::bounds(6, (h - s) / 2, s, s)
        }
    }
}

crate::impl_component!(ColorButton, class = "ColorButton", control = ctl);

impl Component for ColorButton {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove {
            if self.color_dialog == Some(component) {
                self.color_dialog = None;
            }
            if self.palette == Some(component) {
                self.palette = None;
            }
        }
    }
    fn before_destruction(&mut self, app: &mut App) {
        self.close_palette(app);
    }
}

impl Control for ColorButton {
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        let tw = if self.ctl.caption().is_empty() {
            0
        } else {
            m.text_width(self.ctl.caption(), self.ctl.font()) + 8
        };
        Some(Size::new(
            self.button_color_size + 20 + tw + if self.drop_down_palette { 12 } else { 0 },
            (self.button_color_size + 9).max(m.text_height(self.ctl.font()) + 8),
        ))
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        if args.button == MouseButton::Left {
            self.pressed = true;
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        if std::mem::take(&mut self.pressed) {
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_enter(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, Some(0));
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if args.key == Some(VirtualKey::SPACE) {
            args.key = None;
            self.click(app);
        }
    }
    fn click(&mut self, app: &mut App) {
        // A palette closed by clicking away may have gone already.
        if self
            .palette
            .is_some_and(|p| !app.exists(p) || !app.control(p).is_some_and(|c| c.ctl().visible()))
        {
            self.palette = None;
        }
        crate::fire!(self.ctl.on_click, app, self, &mut ());
        if self.drop_down_palette {
            self.drop_down(app);
        } else {
            self.choose_with_dialog(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let hot = self.ctl.mouse_over && info.enabled;
        crate::buttons::draw_button_face(
            c,
            r,
            crate::buttons::FaceState {
                down: self.pressed && hot,
                enabled: info.enabled,
                flat: self.flat,
                hot_level: crate::buttons::hot_level(self.hover.level(0)),
                ..Default::default()
            },
        );
        let sw = self.swatch_rect();
        let text_color = if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if c.character_cell().is_some() {
            c.text_rect(
                r,
                &format!("[{}] {}", self.button_color.to_rfm(), self.ctl.caption()),
                &info.font,
                text_color,
                Alignment::Center,
                TextLayout::Center,
            );
            return;
        }
        let bw = self.border_width.max(0);
        let hc = crate::visuals::hc();
        let edge = match (hc, info.enabled) {
            (true, true) => Color::WINDOW_TEXT,
            (true, false) => Color::GRAY_TEXT,
            (false, true) => crate::graphics::themed_color(
                Color::Rgb(64, 64, 64),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.6,
            ),
            (false, false) => Color::GRAY,
        };
        c.fill_rect(sw.inflate(bw, bw), edge);
        c.fill_rect(
            sw,
            if info.enabled {
                self.button_color
            } else if hc {
                Color::BTN_FACE
            } else {
                crate::graphics::themed_color(
                    Color::Rgb(204, 204, 204),
                    Color::BTN_FACE,
                    Color::BTN_TEXT,
                    0.1,
                )
            },
        );
        if !self.ctl.caption().is_empty() {
            let tr = Rect::new(
                sw.right + bw + 6,
                0,
                r.right - if self.drop_down_palette { 12 } else { 4 },
                r.bottom,
            );
            c.text_rect(
                tr,
                &self.ctl.caption().replace('&', ""),
                &info.font,
                text_color,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        if self.drop_down_palette {
            let (ax, ay) = (r.right - 8, r.height() / 2 - 1);
            for i in 0..3 {
                c.line(
                    Point::new(ax - 2 + i, ay + i),
                    Point::new(ax + 3 - i, ay + i),
                    text_color,
                    crate::graphics::PenStyle::Solid,
                );
            }
        }
        crate::visuals::focus_ring(c, info, r, 0);
    }
}

crate::published! {
    impl ColorButton {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        ButtonColor: Color { get(s) s.button_color; set(s, v) s.set_button_color(v); }
        ButtonColorSize: Int (button_color_size, set_button_color_size);
        BorderWidth: Int (border_width, set_border_width);
        ColorDialog: Ref (color_dialog, set_color_dialog);
        DropDownPalette: Bool (drop_down_palette, set_drop_down_palette);
        Flat: Bool (flat, set_flat);
        OnColorChanged: Event (on_color_changed);
    }
}

/// The palette a [`ColorButton`] drops down: color cells and a
/// "More colors..." row.
#[derive(Debug)]
pub struct ColorPaletteGrid {
    pub ctl: ControlBase,
    pub(crate) button: Option<ComponentId>,
    pub(crate) selected: Color,
    hot: Option<usize>,
}

impl Default for ColorPaletteGrid {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(COLS * CELL + 8, 5 * CELL + 32);
        ctl.align = Align::Client;
        ColorPaletteGrid {
            ctl,
            button: None,
            selected: Color::BLACK,
            hot: None,
        }
    }
}

/// The "More colors..." row, past the cells.
pub const MORE_COLORS: usize = PALETTE_COLORS.len();

impl ColorPaletteGrid {
    /// The cell (or [`MORE_COLORS`]) at `p`.
    pub fn item_at(&self, p: Point) -> Option<usize> {
        let (x, y) = (p.x - 4, p.y - 4);
        let rows = PALETTE_COLORS.len() as i32 / COLS;
        if x < 0 || y < 0 || x >= COLS * CELL {
            return None;
        }
        if y < rows * CELL {
            return Some(((y / CELL) * COLS + x / CELL) as usize);
        }
        (y < rows * CELL + 24).then_some(MORE_COLORS)
    }
    fn cell_rect(i: usize) -> Rect {
        let i = i as i32;
        Rect::bounds(4 + (i % COLS) * CELL, 4 + (i / COLS) * CELL, CELL, CELL)
    }
}

crate::impl_component!(ColorPaletteGrid, class = "ColorPaletteGrid", control = ctl);
crate::published! {
    impl ColorPaletteGrid {
        @base ctl;
    }
}
impl Component for ColorPaletteGrid {}

impl Control for ColorPaletteGrid {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        let hot = self.item_at(Point::new(args.x, args.y));
        if hot != self.hot {
            self.hot = hot;
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let Some(item) = self.item_at(Point::new(args.x, args.y)) else {
            return;
        };
        let Some(button) = self.button else { return };
        app.with_taken_as::<ColorButton, _>(button, |app, b| {
            if item == MORE_COLORS {
                b.close_palette(app);
                b.choose_with_dialog(app);
            } else {
                b.pick(app, PALETTE_COLORS[item]);
            }
        });
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, Color::WINDOW);
        c.frame_rect(
            r,
            crate::graphics::themed_color(
                Color::Rgb(118, 118, 118),
                Color::WINDOW,
                Color::WINDOW_TEXT,
                0.45,
            ),
        );
        for (i, col) in PALETTE_COLORS.iter().enumerate() {
            let cr = Self::cell_rect(i);
            if self.hot == Some(i) || *col == self.selected {
                c.frame_rect(
                    cr,
                    if self.hot == Some(i) {
                        crate::comctrls::down_frame()
                    } else {
                        Color::BLACK
                    },
                );
            }
            c.fill_rect(cr.inflate(-3, -3), *col);
            c.frame_rect(cr.inflate(-3, -3), Color::Rgb(128, 128, 128));
        }
        let rows = PALETTE_COLORS.len() as i32 / COLS;
        let more = Rect::new(4, 4 + rows * CELL + 2, r.right - 4, 4 + rows * CELL + 22);
        if self.hot == Some(MORE_COLORS) {
            c.fill_rect(more, crate::comctrls::hot_fill());
            c.frame_rect(more, crate::comctrls::hot_frame());
        }
        c.text_rect(
            more,
            "More colors...",
            &info.font,
            Color::WINDOW_TEXT,
            Alignment::Center,
            TextLayout::Center,
        );
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<ColorButton>();
}
