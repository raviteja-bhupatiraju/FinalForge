//! `ButtonGroup` and `CategoryButtons` (VCL): painted buttons made from a
//! list, in a flowing grid or under collapsible category headers (a tool
//! palette).

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::comctrls::{ITEM_ATTRS, split_item_attrs};
use crate::component::{Component, ComponentId};
use crate::containers::{draw_chevron, header_fill, header_hot, text_color};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics, fit_text};
use crate::imglist::ImageList;
use crate::messages::*;
use crate::types::*;

/// `OnButtonClicked` of a [`ButtonGroup`] (`index`) or of
/// [`CategoryButtons`] (`category`, `index` within it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonClickedArgs {
    pub category: i32,
    pub index: i32,
}

/// Draws one painted button: face by state (`hot`: how far the hover
/// color has faded in), image, caption; the focus ring when `focused`.
#[allow(clippy::too_many_arguments)]
fn paint_button(
    c: &mut dyn Canvas,
    r: Rect,
    caption: &str,
    image: Option<(&ImageList, i32)>,
    show_caption: bool,
    selected: bool,
    hot: f64,
    down: bool,
    focused: bool,
    segment: bool,
    info: &PaintInfo,
) {
    let coarse = c.character_cell().is_some();
    let look = crate::visuals::item_colors(
        crate::visuals::ItemState {
            selected,
            down,
            hot,
            enabled: info.enabled,
        },
        info.color,
    );
    if coarse {
        // A segment of its own: a quiet face (the form's color a step toward the text), a cell between neighbors.
        let cell = c.character_cell().map_or(8, |cc| cc.cx);
        if down || selected || hot > 0.0 || segment {
            let face = if down || selected || hot > 0.0 {
                look.fill
            } else {
                crate::visuals::mix(info.color, Color::WINDOW_TEXT, 0.09)
            };
            let seg = if segment {
                Rect::new(r.left, r.top, (r.right - cell).max(r.left + cell), r.bottom)
            } else {
                r
            };
            c.fill_rect(seg, face);
        }
        c.frame_rect(r, Color::BTN_TEXT);
    } else {
        c.fill_rect(r, look.fill);
        if let Some(f) = look.frame {
            c.frame_rect(r, f);
            if crate::visuals::hc() {
                c.frame_rect(r.inflate(-1, -1), f);
            }
        }
    }
    let tc = look.text;
    let pad = c.character_cell().map_or(4, |cc| cc.cx / 2);
    let mut x = r.left + pad;
    if let Some((il, i)) = image.filter(|(_, i)| *i >= 0) {
        let ix = if show_caption && !caption.is_empty() {
            x
        } else {
            r.left + (r.width() - il.width) / 2
        };
        il.draw(
            c,
            Point::new(ix, r.top + (r.height() - il.height) / 2),
            i,
            info.enabled,
        );
        x = ix + il.width + 4;
    }
    if show_caption {
        let tr = Rect::new(x, r.top, r.right - pad, r.bottom);
        c.text_rect(
            tr,
            &fit_text(c, caption, tr.width().max(0), &info.font),
            &info.font,
            tc,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
    }
    if focused && !coarse {
        crate::visuals::draw_focus_ring(c, r, 0);
    }
}

// ---------------------------------------------------------------------------
// ButtonGroup
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `ButtonOptions` of a [`ButtonGroup`].
    pub enum GrpButtonOption {
        AllowReorder => "gboAllowReorder",
        FullSize => "gboFullSize",
        GroupStyle => "gboGroupStyle",
        ShowCaptions => "gboShowCaptions",
    }
}

/// One button of a [`ButtonGroup`] (`TGrpButtonItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct GrpButtonItem {
    pub caption: String,
    pub image_index: i32,
    pub hint: String,
}

impl Default for GrpButtonItem {
    fn default() -> Self {
        GrpButtonItem {
            caption: String::new(),
            image_index: -1,
            hint: String::new(),
        }
    }
}

impl CollectionItem for GrpButtonItem {
    fn display_name(&self) -> String {
        self.caption.clone()
    }
}

crate::published! {
    impl GrpButtonItem {
        Caption: Str (caption);
        ImageIndex: Int (image_index);
        Hint: Str (hint);
    }
}

/// `ButtonGroup`: buttons from `Items`, flowing left to right (or one per
/// row with `gboFullSize`); with `gboGroupStyle` the clicked one stays
/// down (`ItemIndex`), with `gboAllowReorder` they can be dragged.
#[derive(Debug)]
pub struct ButtonGroup {
    pub ctl: ControlBase,
    items: Collection<GrpButtonItem>,
    button_width: i32,
    button_height: i32,
    options: EnumSet<GrpButtonOption>,
    images: Option<ComponentId>,
    item_index: i32,
    hot: Option<usize>,
    down: Option<usize>,
    /// The hot button's color fading in and out.
    fade: crate::visuals::HoverFade,
    pub on_button_clicked: Event<ButtonClickedArgs>,
    pub on_reorder_button: Event<crate::comctrls::TabMovedArgs>,
}

impl Default for ButtonGroup {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(185, 105);
        ctl.border_style = BorderStyle::Single;
        ctl.tab_stop = true;
        ButtonGroup {
            ctl,
            items: Collection::new(),
            button_width: 24,
            button_height: 24,
            options: EnumSet::of(&[GrpButtonOption::ShowCaptions]),
            images: None,
            item_index: -1,
            hot: None,
            down: None,
            fade: crate::visuals::HoverFade::new(),
            on_button_clicked: Event::new(),
            on_reorder_button: Event::new(),
        }
    }
}

impl ButtonGroup {
    crate::property! {
        /// `ButtonWidth` (without `gboFullSize`).
        button_width, set_button_width: i32 => Dirty::PAINT;
        /// `ButtonHeight`.
        button_height, set_button_height: i32 => Dirty::PAINT;
        /// `ButtonOptions`.
        options, set_options: EnumSet<GrpButtonOption> => Dirty::PAINT;
        /// `Images`.
        images, set_images: Option<ComponentId> => Dirty::PAINT;
    }
    pub fn items(&self) -> &Collection<GrpButtonItem> {
        &self.items
    }
    pub fn items_mut(&mut self) -> &mut Collection<GrpButtonItem> {
        self.ctl.invalidate();
        &mut self.items
    }
    /// `ItemIndex`: the button down with `gboGroupStyle`; -1 for none.
    pub fn item_index(&self) -> i32 {
        self.item_index
    }
    /// `ItemIndex` (not checked against `Items`, which may stream after it).
    pub fn set_item_index(&mut self, i: i32) {
        let i = i.max(-1);
        if i != self.item_index {
            self.item_index = i;
            self.ctl.invalidate();
        }
    }
    /// The button rectangles (client coordinates).
    pub fn button_rects(&self) -> Vec<Rect> {
        let w = self.client_width();
        let full = self.options.contains(GrpButtonOption::FullSize);
        let bw = if full { w } else { self.button_width.max(1) };
        let per_row = (w / bw).max(1);
        (0..self.items.len() as i32)
            .map(|i| {
                Rect::bounds(
                    (i % per_row) * bw,
                    (i / per_row) * self.button_height,
                    bw,
                    self.button_height,
                )
            })
            .collect()
    }
    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.button_rects()
            .iter()
            .position(|r| r.contains(Point::new(x, y)))
    }
    /// Clicks button `i`: `ItemIndex` (with `gboGroupStyle`), then
    /// `OnButtonClicked`.
    pub fn click_button(&mut self, app: &mut App, i: usize) {
        if i >= self.items.len() {
            return;
        }
        if self.options.contains(GrpButtonOption::GroupStyle) {
            self.set_item_index(i as i32);
        }
        let mut a = ButtonClickedArgs {
            category: -1,
            index: i as i32,
        };
        crate::fire!(self.on_button_clicked, app, self, &mut a);
    }
}

crate::impl_component!(ButtonGroup, class = "ButtonGroup", control = ctl);
impl Component for ButtonGroup {}

impl Control for ButtonGroup {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT | VirtualKey::RIGHT | VirtualKey::UP | VirtualKey::DOWN
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            self.down = self.hit(args.x, args.y);
            self.ctl.invalidate();
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hot = self.hit(args.x, args.y);
        if let (Some(from), Some(to)) = (self.down, hot)
            && from != to
            && self.options.contains(GrpButtonOption::AllowReorder)
        {
            let item = self.items.delete(from).unwrap();
            self.items.insert(to, item);
            if self.item_index == from as i32 {
                self.item_index = to as i32;
            }
            self.down = Some(to);
            let mut a = crate::comctrls::TabMovedArgs {
                from_index: from as i32,
                to_index: to as i32,
            };
            crate::fire!(self.on_reorder_button, app, self, &mut a);
        }
        if hot != self.hot {
            self.hot = hot;
            crate::visuals::set_hover(&mut self.ctl, &mut self.fade, hot.map(|h| h as i32));
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if let Some(i) = self.down.take() {
            self.ctl.invalidate();
            if self.hit(args.x, args.y) == Some(i) {
                self.click_button(app, i);
            }
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot.take().is_some() {
            crate::visuals::set_hover(&mut self.ctl, &mut self.fade, None);
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let n = self.items.len() as i32;
        if n == 0 {
            return;
        }
        let i = match args.key {
            Some(VirtualKey::LEFT) | Some(VirtualKey::UP) => (self.item_index - 1).max(0),
            Some(VirtualKey::RIGHT) | Some(VirtualKey::DOWN) => (self.item_index + 1).min(n - 1),
            Some(VirtualKey::SPACE) | Some(VirtualKey::RETURN) if self.item_index >= 0 => {
                self.click_button(app, self.item_index as usize);
                args.key = None;
                return;
            }
            _ => return,
        };
        self.set_item_index(i);
        args.key = None;
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let il = self.images.and_then(|i| app.get::<ImageList>(i));
        let o = self.client_origin();
        let captions = self.options.contains(GrpButtonOption::ShowCaptions);
        // The keyboard focus is on `ItemIndex` (the first button before one
        // is chosen).
        let focus = crate::visuals::focus_visible(info).then(|| self.item_index.max(0) as usize);
        for (i, r) in self.button_rects().into_iter().enumerate() {
            let Some(it) = self.items.get(i) else {
                continue;
            };
            let r = r.offset(o.x, o.y);
            let selected =
                self.options.contains(GrpButtonOption::GroupStyle) && i as i32 == self.item_index;
            let hot = if info.enabled {
                self.fade.level(i as i32)
            } else {
                0.0
            };
            paint_button(
                c,
                r,
                &it.caption,
                il.map(|il| (il, it.image_index)),
                captions || il.is_none(),
                selected,
                hot,
                Some(i) == self.down,
                focus == Some(i),
                true,
                info,
            );
        }
        if self.ctl.border_style() == BorderStyle::Single {
            crate::visuals::ml::frame_or(
                c,
                Rect::new(0, 0, w, h),
                crate::visuals::border_color(Color::System(SystemColor::BtnShadow)),
            );
        }
    }
}

crate::published! {
    impl ButtonGroup {
        @base ctl;
        Items: Collection (items);
        ButtonWidth: Int (button_width, set_button_width);
        ButtonHeight: Int (button_height, set_button_height);
        ButtonOptions: Set (options, set_options);
        Images: Ref (images, set_images);
        ItemIndex: Int (item_index, set_item_index);
        BorderStyle: Ident { get(s) s.ctl.border_style(); set(s, v) s.ctl.set_border_style(v); }
        OnButtonClicked: Event (on_button_clicked);
        OnReorderButton: Event (on_reorder_button);
    }
}

// ---------------------------------------------------------------------------
// CategoryButtons
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `ButtonFlow`: buttons one per row, or flowing in tiles.
    #[derive(Default)]
    pub enum ButtonFlow {
        #[default]
        Vertical => "cbfVertical",
        Horizontal => "cbfHorizontal",
    }
}

/// A category of [`CategoryButtons`]: its caption, whether collapsed, and
/// its buttons (caption, image index).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonCategory {
    pub caption: String,
    pub collapsed: bool,
    pub buttons: Vec<(String, i32)>,
}

/// Parses `Categories` lines: a category at the margin, its buttons
/// indented; attributes after `#1` (`ImageIndex=2`, `Collapsed`).
pub fn parse_categories(lines: &[String]) -> Vec<ButtonCategory> {
    let mut out: Vec<ButtonCategory> = Vec::new();
    for line in lines {
        let indented = line.starts_with([' ', '\t']);
        let (text, attrs) = split_item_attrs(line.trim_start());
        let attr = |n: &str| {
            attrs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(n))
                .map(|(_, v)| *v)
        };
        if indented && let Some(cat) = out.last_mut() {
            cat.buttons
                .push((text.to_string(), attr("ImageIndex").unwrap_or(-1)));
        } else {
            out.push(ButtonCategory {
                caption: text.to_string(),
                collapsed: attr("Collapsed").is_some_and(|v| v != 0),
                buttons: Vec::new(),
            });
        }
    }
    out
}

/// The `Categories` lines of `cats` (see [`parse_categories`]).
pub fn category_lines(cats: &[ButtonCategory]) -> Vec<String> {
    let mut out = Vec::new();
    for c in cats {
        out.push(if c.collapsed {
            format!("{}{ITEM_ATTRS}Collapsed", c.caption)
        } else {
            c.caption.clone()
        });
        for (b, img) in &c.buttons {
            out.push(if *img >= 0 {
                format!("  {b}{ITEM_ATTRS}ImageIndex={img}")
            } else {
                format!("  {b}")
            });
        }
    }
    out
}

/// What a point of [`CategoryButtons`] is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CategoryHit {
    Header(usize),
    Button(usize, usize),
}

/// `CategoryButtons`: buttons grouped under category headers that
/// collapse (a tool palette).  `Categories` holds the categories at the
/// margin and their buttons indented under them.
#[derive(Debug)]
pub struct CategoryButtons {
    pub ctl: ControlBase,
    categories: Vec<ButtonCategory>,
    button_width: i32,
    button_height: i32,
    button_flow: ButtonFlow,
    images: Option<ComponentId>,
    /// Pixels scrolled.
    top: i32,
    selected: Option<(usize, usize)>,
    hot: Option<CategoryHit>,
    /// The hot header or button fading in and out (see [`fade_key`]).
    fade: crate::visuals::HoverFade,
    pub on_button_clicked: Event<ButtonClickedArgs>,
    pub on_category_collapse: Event<ButtonClickedArgs>,
}

/// A header or button of [`CategoryButtons`] as a hover fade item.
fn fade_key(h: CategoryHit) -> i32 {
    match h {
        CategoryHit::Header(i) => -1 - i as i32,
        CategoryHit::Button(c, b) => (c as i32) << 16 | b as i32,
    }
}

impl Default for CategoryButtons {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(150, 250);
        ctl.border_style = BorderStyle::Single;
        CategoryButtons {
            ctl,
            categories: Vec::new(),
            button_width: 24,
            button_height: 24,
            button_flow: ButtonFlow::Vertical,
            images: None,
            top: 0,
            selected: None,
            hot: None,
            fade: crate::visuals::HoverFade::new(),
            on_button_clicked: Event::new(),
            on_category_collapse: Event::new(),
        }
    }
}

impl CategoryButtons {
    crate::property! {
        /// `ButtonWidth` (tiles with `cbfHorizontal`).
        button_width, set_button_width: i32 => Dirty::PAINT;
        /// `ButtonHeight`.
        button_height, set_button_height: i32 => Dirty::PAINT;
        /// `ButtonFlow`.
        button_flow, set_button_flow: ButtonFlow => Dirty::PAINT;
        /// `Images`.
        images, set_images: Option<ComponentId> => Dirty::PAINT;
    }
    #[cfg(feature = "tui")]
    pub(crate) fn scroll_top(&self) -> i32 {
        self.top
    }
    pub fn categories(&self) -> &[ButtonCategory] {
        &self.categories
    }
    pub fn set_categories(&mut self, v: Vec<ButtonCategory>) {
        self.categories = v;
        self.selected = None;
        self.ctl.invalidate();
    }
    fn set_category_lines(&mut self, lines: Vec<String>) {
        self.set_categories(parse_categories(&lines));
    }
    /// The selected button (category, index).
    pub fn selected(&self) -> Option<(usize, usize)> {
        self.selected
    }
    /// Every header and button with its rectangle (client coordinates,
    /// before scrolling), and the total height.
    pub fn layout(&self, m: &dyn TextMetrics) -> (Vec<(CategoryHit, Rect)>, i32) {
        let w = self.client_width();
        let header = m
            .character_cell()
            .map_or(if crate::visuals::ml::on() { 48 } else { 22 }, |c| c.cy);
        let mut y = 0;
        let mut out = Vec::new();
        for (ci, cat) in self.categories.iter().enumerate() {
            out.push((CategoryHit::Header(ci), Rect::new(0, y, w, y + header)));
            y += header;
            if cat.collapsed {
                continue;
            }
            let (bw, per_row) = match self.button_flow {
                ButtonFlow::Vertical => (w, 1),
                ButtonFlow::Horizontal => (
                    self.button_width.max(1),
                    (w / self.button_width.max(1)).max(1),
                ),
            };
            for bi in 0..cat.buttons.len() as i32 {
                out.push((
                    CategoryHit::Button(ci, bi as usize),
                    Rect::bounds(
                        (bi % per_row) * bw,
                        y + (bi / per_row) * self.button_height,
                        bw,
                        self.button_height,
                    ),
                ));
            }
            y += ((cat.buttons.len() as i32) + per_row - 1) / per_row * self.button_height;
        }
        (out, y)
    }
    fn hit(&self, app: &App, x: i32, y: i32) -> Option<CategoryHit> {
        let p = Point::new(x, y + self.top);
        self.layout(app.metrics())
            .0
            .into_iter()
            .find(|(_, r)| r.contains(p))
            .map(|(h, _)| h)
    }
    /// Collapses or expands category `i` (`OnCategoryCollapse`).
    pub fn toggle_category(&mut self, app: &mut App, i: usize) {
        let Some(cat) = self.categories.get_mut(i) else {
            return;
        };
        cat.collapsed = !cat.collapsed;
        self.ctl.invalidate();
        let mut a = ButtonClickedArgs {
            category: i as i32,
            index: -1,
        };
        crate::fire!(self.on_category_collapse, app, self, &mut a);
    }
}

crate::impl_component!(CategoryButtons, class = "CategoryButtons", control = ctl);
impl Component for CategoryButtons {}

impl Control for CategoryButtons {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        match self.hit(app, args.x, args.y) {
            Some(CategoryHit::Header(i)) => self.toggle_category(app, i),
            Some(CategoryHit::Button(c, b)) => {
                self.selected = Some((c, b));
                self.ctl.invalidate();
                let mut a = ButtonClickedArgs {
                    category: c as i32,
                    index: b as i32,
                };
                crate::fire!(self.on_button_clicked, app, self, &mut a);
            }
            None => {}
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hot = self.hit(app, args.x, args.y);
        if hot != self.hot {
            self.hot = hot;
            crate::visuals::set_hover(&mut self.ctl, &mut self.fade, hot.map(fade_key));
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot.take().is_some() {
            crate::visuals::set_hover(&mut self.ctl, &mut self.fade, None);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        let total = self.layout(app.metrics()).1;
        let max = (total - self.client_height()).max(0);
        let top = (self.top - args.delta.signum() * self.button_height * 3).clamp(0, max);
        if top != self.top {
            self.top = top;
            self.ctl.invalidate();
        }
        args.handled = max > 0;
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let il = self.images.and_then(|i| app.get::<ImageList>(i));
        let o = self.client_origin();
        let client = Rect::bounds(o.x, o.y, self.client_width(), self.client_height());
        let old = c.set_clip(Some(client));
        let bold = info.font.clone().with_style(FontStyle::Bold);
        let tc = text_color(info.enabled);
        for (hit, r) in self.layout(c).0 {
            let r = r.offset(o.x, o.y - self.top);
            if r.bottom < client.top || r.top > client.bottom {
                continue;
            }
            match hit {
                CategoryHit::Header(i) => {
                    let cat = &self.categories[i];
                    let level = if info.enabled {
                        self.fade.level(fade_key(hit))
                    } else {
                        0.0
                    };
                    let s = r.height();
                    let chev = Rect::new(r.left, r.top, r.left + s, r.bottom);
                    let mut tc = tc;
                    if crate::visuals::ml::on() && c.character_cell().is_none() {
                        tc = crate::visuals::ml::category_header(
                            c,
                            r,
                            chev,
                            !cat.collapsed,
                            level,
                            info.enabled,
                        );
                    } else {
                        c.fill_rect(r, crate::visuals::mix(header_fill(), header_hot(), level));
                        if crate::visuals::hc() && level >= 0.5 && c.character_cell().is_none() {
                            c.frame_rect(r, Color::HIGHLIGHT);
                        }
                        draw_chevron(c, chev, !cat.collapsed, tc);
                    }
                    let tr = Rect::new(r.left + s, r.top, r.right - 2, r.bottom);
                    c.text_rect(
                        tr,
                        &fit_text(c, &cat.caption, tr.width().max(0), &bold),
                        &bold,
                        tc,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                }
                CategoryHit::Button(ci, bi) => {
                    let (caption, img) = &self.categories[ci].buttons[bi];
                    let show_caption = self.button_flow == ButtonFlow::Vertical || il.is_none();
                    let level = if info.enabled {
                        self.fade.level(fade_key(hit))
                    } else {
                        0.0
                    };
                    let focused =
                        self.selected == Some((ci, bi)) && crate::visuals::focus_visible(info);
                    paint_button(
                        c,
                        r,
                        caption,
                        il.map(|il| (il, *img)),
                        show_caption,
                        self.selected == Some((ci, bi)),
                        level,
                        false,
                        focused,
                        false,
                        info,
                    );
                }
            }
        }
        c.set_clip(old);
        if self.ctl.border_style() == BorderStyle::Single {
            crate::visuals::ml::frame_or(
                c,
                Rect::new(0, 0, w, h),
                crate::visuals::border_color(Color::System(SystemColor::BtnShadow)),
            );
        }
    }
}

crate::published! {
    impl CategoryButtons {
        @base ctl;
        Categories: Strings { get(s) category_lines(&s.categories); set(s, v) s.set_category_lines(v); }
        ButtonWidth: Int (button_width, set_button_width);
        ButtonHeight: Int (button_height, set_button_height);
        ButtonFlow: Ident (button_flow, set_button_flow);
        Images: Ref (images, set_images);
        BorderStyle: Ident { get(s) s.ctl.border_style(); set(s, v) s.ctl.set_border_style(v); }
        OnButtonClicked: Event (on_button_clicked);
        OnCategoryCollapse: Event (on_category_collapse);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<ButtonGroup>();
    classes.register::<CategoryButtons>();
    crate::event::register_args_type::<ButtonClickedArgs>("ccl::buttongroup::ButtonClickedArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_read_and_write_back() {
        let lines: Vec<String> = [
            "Files",
            "  Open\u{1}ImageIndex=2",
            "  Save",
            "Edit\u{1}Collapsed",
            "  Copy",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let cats = parse_categories(&lines);
        assert_eq!(cats.len(), 2);
        assert_eq!(
            cats[0].buttons,
            vec![("Open".to_string(), 2), ("Save".to_string(), -1)]
        );
        assert!(cats[1].collapsed);
        assert_eq!(category_lines(&cats), lines);
    }
}
