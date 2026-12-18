//! `HeaderControl`: a row of column headings (`Sections`) that can be
//! clicked, dragged wider or narrower, and dragged to another place, as
//! above a list or a grid.

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle};
use crate::imglist::ImageList;
use crate::messages::*;
use crate::ownerdraw::{DrawItemArgs, OwnerDrawState, PaintEvent};
use crate::types::*;

crate::ccl_enum! {
    /// `SortSymbol`: the arrow a section shows for the sort order.
    pub enum HeaderSortSymbol {
        None => "ssNone",
        Up => "ssUp",
        Down => "ssDown",
    }
}

crate::ccl_enum! {
    /// A section's `Style`: text (and picture), or drawn by `OnDrawSection`.
    pub enum HeaderSectionStyle {
        Text => "hsText",
        OwnerDraw => "hsOwnerDraw",
    }
}

crate::ccl_enum! {
    /// The control's `Style`: sections that look like buttons (pressed when
    /// clicked, lit under the mouse) or flat ones.
    pub enum HeaderStyle {
        Buttons => "hsButtons",
        Flat => "hsFlat",
    }
}

/// A heading (`THeaderSection`).
#[derive(Clone, Debug, PartialEq)]
pub struct HeaderSection {
    pub text: String,
    pub width: i32,
    pub min_width: i32,
    pub max_width: i32,
    pub alignment: Alignment,
    /// `AllowClick`: clicking it fires `OnSectionClick` (it looks pressed).
    pub allow_click: bool,
    /// `ImageIndex`: a picture from the control's `Images` (-1: none).
    pub image_index: i32,
    pub sort_symbol: HeaderSortSymbol,
    pub style: HeaderSectionStyle,
}

impl Default for HeaderSection {
    fn default() -> Self {
        HeaderSection {
            text: String::new(),
            width: 50,
            min_width: 0,
            max_width: 10_000,
            alignment: Alignment::LeftJustify,
            allow_click: true,
            image_index: -1,
            sort_symbol: HeaderSortSymbol::None,
            style: HeaderSectionStyle::Text,
        }
    }
}

impl CollectionItem for HeaderSection {
    fn display_name(&self) -> String {
        if self.text.is_empty() {
            "HeaderSection".into()
        } else {
            self.text.clone()
        }
    }
}

crate::published! {
    impl HeaderSection {
        Text: Str (text);
        Width: Int (width);
        MinWidth: Int (min_width);
        MaxWidth: Int (max_width);
        Alignment: Ident (alignment);
        AllowClick: Bool (allow_click);
        ImageIndex: Int (image_index);
        SortSymbol: Ident (sort_symbol);
        Style: Ident (style);
    }
}

/// Which section an event is about (and its width, for resizes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeaderSectionArgs {
    pub section: usize,
    pub width: i32,
}

/// `OnSectionDrag`: section `from` is dropped at `to`; clear `allow` to
/// keep the order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeaderSectionDragArgs {
    pub from: usize,
    pub to: usize,
    pub allow: bool,
}

/// A section drag in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SectionDrag {
    from: usize,
    start_x: i32,
    /// Where it would drop (once the mouse moved far enough).
    to: Option<usize>,
}

/// `HeaderControl`.
#[derive(Debug)]
pub struct HeaderControl {
    pub(crate) ctl: ControlBase,
    sections: Collection<HeaderSection>,
    /// `(section, grab offset)` while a divider is dragged.
    resizing: Option<(usize, i32)>,
    pressed: Option<usize>,
    hot: Option<usize>,
    /// The hot section's color fading in and out.
    fade: crate::visuals::HoverFade,
    drag: Option<SectionDrag>,
    pub(crate) images: Option<ComponentId>,
    pub(crate) drag_reorder: bool,
    pub(crate) style: HeaderStyle,
    /// `OnSectionClick`.
    pub on_section_click: Event<HeaderSectionArgs>,
    /// `OnSectionResize`: a drag ended with a new width.
    pub on_section_resize: Event<HeaderSectionArgs>,
    /// `OnSectionTrack`: the width while a divider is dragged.
    pub on_section_track: Event<HeaderSectionArgs>,
    /// `OnSectionDrag`: a section is dropped at another place (`DragReorder`).
    pub on_section_drag: Event<HeaderSectionDragArgs>,
    /// `OnDrawSection`: draws an `hsOwnerDraw` section (`index`, `rect`).
    pub on_draw_section: PaintEvent<DrawItemArgs>,
}

impl Default for HeaderControl {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(170, 22);
        ctl.align = Align::Top;
        HeaderControl {
            ctl,
            sections: Collection::new(),
            resizing: None,
            pressed: None,
            hot: None,
            fade: crate::visuals::HoverFade::new(),
            drag: None,
            images: None,
            drag_reorder: false,
            style: HeaderStyle::Buttons,
            on_section_click: Event::new(),
            on_section_resize: Event::new(),
            on_section_track: Event::new(),
            on_section_drag: Event::new(),
            on_draw_section: PaintEvent::new(),
        }
    }
}

const GRIP: i32 = 4;
/// How far the mouse moves before a press becomes a section drag.
const DRAG_START: i32 = 5;

impl HeaderControl {
    crate::property! {
        /// `Images`: the image list of the sections' `ImageIndex`.
        images, set_images: Option<ComponentId> => Dirty::PAINT;
        /// `DragReorder`: sections can be dragged to another place.
        drag_reorder, set_drag_reorder: bool;
        /// `Style`: button-like or flat sections.
        style, set_style: HeaderStyle => Dirty::PAINT;
    }
    pub fn sections(&self) -> &Collection<HeaderSection> {
        &self.sections
    }
    pub fn sections_mut(&mut self) -> &mut Collection<HeaderSection> {
        self.ctl.mark_dirty(Dirty::PAINT);
        &mut self.sections
    }
    /// Adds a section; its index.
    pub fn add_section(&mut self, text: &str, width: i32) -> usize {
        let s = self.sections.add();
        s.text = text.to_string();
        s.width = width;
        self.ctl.invalidate();
        self.sections.len() - 1
    }
    /// The left edge of section `i`.
    pub fn section_left(&self, i: usize) -> i32 {
        self.sections.iter().take(i).map(|s| s.width).sum()
    }
    /// Shows `symbol` on section `i` and none on the others (a list sorted
    /// by one column).
    pub fn set_sort_symbol(&mut self, i: usize, symbol: HeaderSortSymbol) {
        for (k, s) in self.sections.iter_mut().enumerate() {
            s.sort_symbol = if k == i {
                symbol
            } else {
                HeaderSortSymbol::None
            };
        }
        self.ctl.invalidate();
    }
    /// The section at `x`, and whether `x` is on its right divider.
    fn hit(&self, x: i32) -> Option<(usize, bool)> {
        let mut left = 0;
        for (i, s) in self.sections.iter().enumerate() {
            let right = left + s.width;
            if (x - right).abs() <= GRIP {
                return Some((i, true));
            }
            if x >= left && x < right {
                return Some((i, false));
            }
            left = right;
        }
        None
    }
    /// The place a section dragged to `x` drops at.
    fn drop_index(&self, x: i32) -> usize {
        let mut left = 0;
        for (i, s) in self.sections.iter().enumerate() {
            if x < left + s.width {
                return i;
            }
            left += s.width;
        }
        self.sections.len().saturating_sub(1)
    }
    fn paint_sections(&self, app: Option<&App>, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let cell = c.character_cell().is_some();
        let buttons = self.style == HeaderStyle::Buttons;
        // The Material look: a tonal strip with a hairline under it, titles in the medium weight.
        let mat = crate::visuals::ml::on() && !cell;
        let face = if mat {
            crate::visuals::ml::container()
        } else {
            Color::BTN_FACE
        };
        let font = if mat {
            info.font.clone().with_style(FontStyle::Bold)
        } else {
            info.font.clone()
        };
        c.fill_rect(Rect::bounds(0, 0, w, h), face);
        let il = app.and_then(|a| self.images.and_then(|i| a.get::<ImageList>(i)));
        let fg = if mat {
            if info.enabled {
                crate::visuals::ml::on_surface()
            } else {
                crate::visuals::ml::disabled(crate::visuals::ml::on_surface(), face)
            }
        } else if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let mut left = 0;
        for (i, s) in self.sections.iter().enumerate() {
            let r = Rect::bounds(left, 0, s.width, h);
            left = r.right;
            let pressed =
                buttons && Some(i) == self.pressed && self.drag.is_none_or(|d| d.to.is_none());
            let hot = buttons && info.enabled && Some(i) == self.hot && !cell;
            let level = if buttons && info.enabled && !cell {
                self.fade.level(i as i32)
            } else {
                0.0
            };
            if s.style == HeaderSectionStyle::OwnerDraw
                && let Some(app) = app
            {
                let mut a = DrawItemArgs {
                    index: i as i32,
                    rect: r,
                    state: OwnerDrawState {
                        selected: pressed,
                        hot,
                        disabled: !info.enabled,
                        ..Default::default()
                    },
                    handled: false,
                };
                if self.on_draw_section.fire(app, self, c, &mut a) && a.handled {
                    continue;
                }
            }
            if pressed {
                c.fill_rect(
                    r,
                    if mat {
                        crate::visuals::mix(face, crate::visuals::ml::on_surface(), 0.12)
                    } else {
                        crate::comctrls::down_fill()
                    },
                );
            } else if level > 0.0 {
                c.fill_rect(
                    r,
                    if mat {
                        crate::visuals::mix(face, crate::visuals::ml::on_surface(), 0.08 * level)
                    } else {
                        crate::visuals::mix(Color::BTN_FACE, crate::comctrls::hot_fill(), level)
                    },
                );
            }
            // High contrast: the state shows in a highlight frame.
            if crate::visuals::hc() && !cell && (pressed || level >= 0.5) {
                c.frame_rect(r, Color::HIGHLIGHT);
                c.frame_rect(r.inflate(-1, -1), Color::HIGHLIGHT);
            }
            let mut text_r = r.inflate(-4, 0);
            if let (Some(il), true) = (il, s.image_index >= 0 && !cell) {
                il.draw(
                    c,
                    Point::new(text_r.left, (h - il.height) / 2),
                    s.image_index,
                    info.enabled,
                );
                text_r.left += il.width + 3;
            }
            // The sort arrow on the right.
            if s.sort_symbol != HeaderSortSymbol::None {
                let up = s.sort_symbol == HeaderSortSymbol::Up;
                if let Some(cc) = c.character_cell() {
                    c.text_out(
                        Point::new(r.right - 2 * cc.cx, 0),
                        if up { "▴" } else { "▾" },
                        &info.font,
                        fg,
                    );
                    text_r.right = r.right - 2 * cc.cx;
                } else {
                    let (cx, cy) = (r.right - 10, h / 2);
                    if mat {
                        crate::visuals::ml::chevron(c, cx - 4, cy, 10, up, 2, fg);
                        text_r.right -= 20;
                    } else {
                        for k in 0..4 {
                            let y = if up { cy - 2 + k } else { cy + 1 - k };
                            c.line(
                                Point::new(cx - k, y),
                                Point::new(cx + k + 1, y),
                                fg,
                                PenStyle::Solid,
                            );
                        }
                        text_r.right -= 14;
                    }
                }
            }
            if mat {
                text_r = text_r.inflate(-12, 0);
            }
            let sym = il
                .filter(|_| cell && s.image_index >= 0)
                .and_then(|il| il.cell_glyph(s.image_index));
            let text = crate::comctrls::cell_icons::captioned(sym, &s.text);
            let text = crate::graphics::fit_text(c, &text, text_r.width().max(0), &font);
            c.text_rect(text_r, &text, &font, fg, s.alignment, TextLayout::Center);
            if mat {
                // (Sections run together on the tonal strip.)
            } else if !cell {
                c.line(
                    Point::new(r.right - 1, 3),
                    Point::new(r.right - 1, h - 4),
                    crate::graphics::themed_color(
                        Color::Rgb(213, 213, 213),
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.2,
                    ),
                    PenStyle::Solid,
                );
            } else {
                c.text_out(
                    Point::new(r.right - 1, 0),
                    "|",
                    &info.font,
                    Color::GRAY_TEXT,
                );
            }
        }
        // Where a dragged section would drop.
        if let Some(SectionDrag {
            from, to: Some(to), ..
        }) = self.drag
        {
            let x = if to > from {
                self.section_left(to + 1)
            } else {
                self.section_left(to)
            };
            let mark = Rect::new(x - 1, 0, x + 1, h);
            c.fill_rect(mark, Color::HIGHLIGHT);
        }
        if mat {
            c.line(
                Point::new(0, h - 1),
                Point::new(w, h - 1),
                crate::visuals::ml::outline_variant(),
                PenStyle::Solid,
            );
        } else if !cell {
            c.line(
                Point::new(0, h - 1),
                Point::new(w, h - 1),
                crate::graphics::themed_color(
                    Color::Rgb(213, 213, 213),
                    Color::WINDOW,
                    Color::WINDOW_TEXT,
                    0.2,
                ),
                PenStyle::Solid,
            );
        }
    }
}

crate::impl_component!(HeaderControl, class = "HeaderControl", control = ctl);
impl Component for HeaderControl {}

impl Control for HeaderControl {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        match self.hit(args.x) {
            Some((i, true)) => {
                self.resizing = Some((
                    i,
                    args.x - self.section_left(i) - self.sections.get(i).map_or(0, |s| s.width),
                ))
            }
            Some((i, false)) => {
                if self.sections.get(i).is_some_and(|s| s.allow_click) {
                    self.pressed = Some(i);
                }
                if self.drag_reorder {
                    self.drag = Some(SectionDrag {
                        from: i,
                        start_x: args.x,
                        to: None,
                    });
                }
            }
            None => {}
        }
        self.ctl.invalidate();
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if let Some((i, grab)) = self.resizing {
            let left = self.section_left(i);
            if let Some(s) = self.sections.get_mut(i) {
                // `clamp` panics when min > max: a `MaxWidth` below the grip.
                let lo = s.min_width.max(GRIP);
                let w = (args.x - grab - left).clamp(lo, s.max_width.max(lo));
                if w != s.width {
                    s.width = w;
                    self.ctl.invalidate();
                    let mut a = HeaderSectionArgs {
                        section: i,
                        width: w,
                    };
                    crate::fire!(self.on_section_track, app, self, &mut a);
                }
            }
            return;
        }
        if let Some(d) = self.drag {
            if d.to.is_some() || (args.x - d.start_x).abs() >= DRAG_START {
                let to = Some(self.drop_index(args.x));
                if to != d.to {
                    self.drag = Some(SectionDrag { to, ..d });
                    self.ctl.invalidate();
                }
            }
            return;
        }
        let hot = self.hit(args.x).map(|(i, _)| i);
        let cursor = if self.hit(args.x).is_some_and(|(_, d)| d) {
            Cursor::SizeWE
        } else {
            Cursor::Default
        };
        self.ctl.set_cursor(cursor);
        if hot != self.hot {
            self.hot = hot;
            self.ctl.invalidate();
            crate::visuals::set_hover(&mut self.ctl, &mut self.fade, hot.map(|h| h as i32));
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        let drag = self.drag.take();
        if let Some((i, _)) = self.resizing.take() {
            let mut a = HeaderSectionArgs {
                section: i,
                width: self.sections.get(i).map_or(0, |s| s.width),
            };
            crate::fire!(self.on_section_resize, app, self, &mut a);
        } else if let Some(SectionDrag {
            from, to: Some(to), ..
        }) = drag
        {
            self.pressed = None;
            if to != from {
                let mut a = HeaderSectionDragArgs {
                    from,
                    to,
                    allow: true,
                };
                crate::fire!(self.on_section_drag, app, self, &mut a);
                if a.allow {
                    self.sections.move_item(from, to);
                }
            }
        } else if let Some(i) = self.pressed.take()
            && self.hit(args.x).is_some_and(|(j, d)| j == i && !d)
        {
            let mut a = HeaderSectionArgs {
                section: i,
                width: self.sections.get(i).map_or(0, |s| s.width),
            };
            crate::fire!(self.on_section_click, app, self, &mut a);
        }
        self.ctl.invalidate();
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        self.hot = None;
        self.ctl.invalidate();
        crate::visuals::set_hover(&mut self.ctl, &mut self.fade, None);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_sections(None, c, info);
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint_sections(Some(app), c, info);
    }
}

crate::published! {
    impl HeaderControl {
        @base ctl;
        Sections: Collection (sections);
        Images: Ref (images, set_images);
        DragReorder: Bool (drag_reorder, set_drag_reorder);
        Style: Ident (style, set_style);
        OnSectionClick: Event (on_section_click);
        OnSectionResize: Event (on_section_resize);
        OnSectionTrack: Event (on_section_track);
        OnSectionDrag: Event (on_section_drag);
        OnDrawSection: Event (on_draw_section);
    }
}

/// Registers this module's event argument types.
pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    let _ = classes;
    crate::event::register_args_type::<HeaderSectionDragArgs>(
        "ccl::headerctrl::HeaderSectionDragArgs",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouse(x: i32) -> MouseArgs {
        MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x,
            y: 5,
        }
    }
    fn mv(x: i32) -> MouseMoveArgs {
        MouseMoveArgs {
            shift: ShiftState::empty(),
            x,
            y: 5,
        }
    }

    #[test]
    fn dividers_drag_and_sections_click() {
        let mut app = App::headless();
        let h = app.create::<HeaderControl>(None);
        app[h].add_section("Name", 100);
        app[h].add_section("Size", 60);
        let clicked = std::rc::Rc::new(std::cell::Cell::new(None));
        let c2 = clicked.clone();
        app[h]
            .on_section_click
            .set(move |_, _, a: &mut HeaderSectionArgs| c2.set(Some(a.section)));
        app.with_taken_as::<HeaderControl, _>(h, |app, c| {
            c.mouse_down(app, &mut mouse(100));
            c.mouse_move(app, &mut mv(130));
            c.mouse_up(app, &mut mouse(130));
            c.mouse_down(app, &mut mouse(150));
            c.mouse_up(app, &mut mouse(150));
        });
        assert_eq!(app[h].sections().get(0).unwrap().width, 130);
        assert_eq!(clicked.get(), Some(1));
    }

    #[test]
    fn sections_drag_to_another_place_unless_vetoed() {
        let mut app = App::headless();
        let h = app.create::<HeaderControl>(None);
        for t in ["A", "B", "C"] {
            app[h].add_section(t, 50);
        }
        app[h].set_drag_reorder(true);
        let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
        let c2 = clicked.clone();
        app[h].on_section_click.set(move |_, _, _| c2.set(true));
        let drag = |app: &mut App, from: i32, to: i32| {
            app.with_taken_as::<HeaderControl, _>(h, |app, c| {
                c.mouse_down(app, &mut mouse(from));
                c.mouse_move(app, &mut mv((from + to) / 2));
                c.mouse_move(app, &mut mv(to));
                c.mouse_up(app, &mut mouse(to));
            });
        };
        let names = |app: &App| {
            app[h]
                .sections()
                .iter()
                .map(|s| s.text.clone())
                .collect::<Vec<_>>()
                .join("")
        };
        drag(&mut app, 20, 130);
        assert_eq!(names(&app), "BCA");
        assert!(!clicked.get(), "a drag is no click");
        app[h]
            .on_section_drag
            .set(|_, _, a: &mut HeaderSectionDragArgs| a.allow = a.to != 0);
        drag(&mut app, 120, 10);
        assert_eq!(names(&app), "BCA", "vetoed");
        drag(&mut app, 20, 70);
        assert_eq!(names(&app), "CBA");
        app[h].set_sort_symbol(1, HeaderSortSymbol::Down);
        assert_eq!(
            app[h]
                .sections()
                .iter()
                .map(|s| s.sort_symbol)
                .collect::<Vec<_>>(),
            [
                HeaderSortSymbol::None,
                HeaderSortSymbol::Down,
                HeaderSortSymbol::None
            ]
        );
    }
}
