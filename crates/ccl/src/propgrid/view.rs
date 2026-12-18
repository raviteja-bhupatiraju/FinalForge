//! The look and the input of a [`PropertyGrid`]: geometry, painting, mouse and keys.

use super::text::{describe, hint_of, kind_label, set_chips, typeahead_match, wrap_two};
use super::*;
use crate::comctrls::hot_fill;
use crate::graphics::{Canvas, PenStyle, fit_text};
use crate::messages::*;

impl PropertyGrid {
    // ---- geometry -----------------------------------------------------------

    /// Row height: one character cell on a text device.
    pub fn row_height(&self, m: &dyn TextMetrics) -> i32 {
        match m.character_cell() {
            Some(c) => c.cy,
            None => self
                .item_height
                .min(crate::styles::tokens::current().metrics.row_height)
                .max(m.text_height(&self.ctl.font) + 4),
        }
    }
    fn toolbar_height(&self, m: &dyn TextMetrics) -> i32 {
        if !self.toolbar_visible {
            0
        } else if m.character_cell().is_some() {
            self.row_height(m)
        } else {
            self.row_height(m) + 6
        }
    }
    /// Height of the description pane at the bottom.
    fn help_height(&self, m: &dyn TextMetrics) -> i32 {
        if !self.help_visible {
            return 0;
        }
        // One line in the tight Compact density (name, type and text side by side); a click opens a second.
        let tight = m.character_cell().is_none()
            && crate::styles::tokens::current().density == crate::styles::tokens::Density::Compact
            && !self.desc_two_lines
            && !self.guided;
        if tight {
            self.row_height(m) + 6
        } else {
            2 * self.row_height(m) + m.character_cell().map_or(10, |_| 0)
        }
    }
    fn rows_top(&self, m: &dyn TextMetrics) -> i32 {
        self.toolbar_height(m)
    }
    /// Height of the area that shows rows.
    fn rows_height(&self, m: &dyn TextMetrics) -> i32 {
        (self.client_height() - self.toolbar_height(m) - self.help_height(m)).max(0)
    }
    fn page_rows(&self, m: &dyn TextMetrics) -> usize {
        (self.rows_height(m) / self.row_height(m).max(1)).max(1) as usize
    }
    pub(super) fn scroll_into_view(&mut self, m: &dyn TextMetrics) {
        let Some(i) = self.selected_index() else {
            return;
        };
        let page = self.page_rows(m);
        if i < self.top {
            self.top = i;
        } else if i >= self.top + page {
            self.top = i + 1 - page;
        }
    }
    fn clamp_top(&mut self, m: &dyn TextMetrics) {
        self.top = self
            .top
            .min(self.rows.len().saturating_sub(self.page_rows(m)));
    }
    fn selected_index(&self) -> Option<usize> {
        let k = self.selected.as_ref()?;
        self.rows.iter().position(|r| &r.key() == k)
    }
    /// The scroll bar's track and thumb, when the rows do not fit.
    fn scrollbar(&self, m: &dyn TextMetrics) -> Option<(Rect, Rect)> {
        let total = self.rows.len() as i32;
        let page = self.page_rows(m) as i32;
        if total <= page {
            return None;
        }
        let cr = self.client_rect();
        let w = m.character_cell().map_or(14, |c| c.cx);
        let top = self.rows_top(m);
        let track = Rect::new(cr.right - w, top, cr.right, top + self.rows_height(m));
        let th = (track.height() * page / total).max(w.min(track.height()));
        let ty = top + (track.height() - th) * self.top as i32 / (total - page).max(1);
        Some((track, Rect::new(track.left, ty, track.right, ty + th)))
    }
    fn content_right(&self, m: &dyn TextMetrics) -> i32 {
        self.scrollbar(m)
            .map_or_else(|| self.client_width(), |(t, _)| t.left)
    }
    /// Where the name column ends.
    pub fn split(&self) -> i32 {
        let wanted = if self.user_split {
            self.name_width
        } else {
            self.name_width
                .max(self.auto_name.get().min(self.client_width() * 55 / 100))
        };
        wanted.clamp(40, (self.client_width() - 40).max(40))
    }
    /// Measures what the longest property name needs (the name column follows the font: a UI size
    /// above 100% would otherwise clip the names).
    fn fit_names(&self, m: &dyn TextMetrics, font: &Font) {
        let key = (self.rows.len(), font.size);
        if self.auto_key.get() == key {
            return;
        }
        self.auto_key.set(key);
        if m.character_cell().is_some() {
            self.auto_name.set(0);
            return;
        }
        let w = self
            .rows
            .iter()
            .filter(|r| !r.is_category())
            .map(|r| {
                self.expand_box_x(r.depth)
                    + self.indent
                    + 2
                    + m.text_width(&r.name, font)
                    + 10
                    + if r.bound.is_some() { 16 } else { 0 }
            })
            .max()
            .unwrap_or(0);
        self.auto_name.set(w);
    }
    fn row_index_at(&self, m: &dyn TextMetrics, y: i32) -> Option<usize> {
        let y = y - self.rows_top(m);
        if y < 0 || y >= self.rows_height(m) {
            return None;
        }
        let i = self.top + (y / self.row_height(m).max(1)) as usize;
        (i < self.rows.len()).then_some(i)
    }
    fn row_rect(&self, m: &dyn TextMetrics, i: usize) -> Rect {
        let rh = self.row_height(m);
        let y = self.rows_top(m) + (i as i32 - self.top as i32) * rh;
        Rect::new(0, y, self.content_right(m), y + rh)
    }
    pub(super) fn value_rect(&self, m: &dyn TextMetrics, i: usize) -> Rect {
        let r = self.row_rect(m, i);
        let ell = if self.rows.get(i).is_some_and(GridRow::has_ellipsis) {
            self.ellipsis_width(m)
        } else {
            0
        };
        Rect::new(self.split() + 1, r.top, r.right - ell, r.bottom)
    }
    /// The drop-down button of a list-valued row (inside the value rect).
    fn drop_button(&self, m: &dyn TextMetrics, i: usize) -> Option<Rect> {
        if m.character_cell().is_some() || !self.rows.get(i).is_some_and(GridRow::has_drop_down) {
            return None;
        }
        let vr = self.value_rect(m, i);
        Some(Rect::new(
            (vr.right - 16).max(vr.left),
            vr.top + 1,
            vr.right - 1,
            vr.bottom - 2,
        ))
    }
    fn ellipsis_width(&self, m: &dyn TextMetrics) -> i32 {
        m.character_cell().map_or(18, |c| c.cx * 3)
    }
    fn expand_box_x(&self, depth: usize) -> i32 {
        depth as i32 * self.indent + 2
    }
    /// The toolbar's two buttons: categorized, alphabetical.
    fn toolbar_buttons(&self, m: &dyn TextMetrics) -> [Rect; 2] {
        let th = self.toolbar_height(m);
        match m.character_cell() {
            Some(c) => [
                Rect::new(0, 0, 5 * c.cx, th),
                Rect::new(6 * c.cx, 0, 11 * c.cx, th),
            ],
            None => [
                Rect::new(3, 3, 3 + 26, th - 3),
                Rect::new(32, 3, 32 + 26, th - 3),
            ],
        }
    }
    fn current_editor_text(&self, app: &App) -> String {
        self.editor_text(app).unwrap_or_default()
    }
    /// Whether a click may toggle the pin of `r` (a top-level property of the grouped view).
    fn pinnable(&self, r: &GridRow) -> bool {
        self.grouped_active() && r.top && r.member.is_none() && !r.is_category()
    }
}

impl Control for PropertyGrid {
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::RETURN
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
        ) || key == VirtualKey(0x71)
            || key == VirtualKey::BACK
            || (self.grouped && key == VirtualKey(0x46))
            || key == VirtualKey(0x43)
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        let p = Point::new(args.x, args.y);
        if self.toolbar_visible && p.y < self.toolbar_height(app.metrics()) {
            let [cat, alpha] = self.toolbar_buttons(app.metrics());
            if cat.contains(p) {
                self.set_sort(app, PropertySort::Categorized);
            } else if alpha.contains(p) {
                self.set_sort(app, PropertySort::Alphabetical);
            }
            return;
        }
        let m = app.metrics();
        if let Some((track, thumb)) = self.scrollbar(m)
            && track.contains(p)
        {
            if thumb.contains(p) {
                self.thumb_grab = Some(p.y - thumb.top);
            } else {
                let page = self.page_rows(m);
                self.top = if p.y < thumb.top {
                    self.top.saturating_sub(page)
                } else {
                    self.top + page
                };
                self.clamp_top(app.metrics());
                self.ctl.invalidate();
            }
            return;
        }
        if args.button != MouseButton::Left {
            if let Some(i) = self.row_index_at(app.metrics(), p.y) {
                if self.editing.is_some() {
                    self.cancel(app);
                }
                self.selected = Some(self.rows[i].key());
                self.ctl.invalidate();
            }
            return;
        }
        if (p.x - self.split()).abs() <= 3 && self.row_index_at(app.metrics(), p.y).is_some() {
            self.split_drag = true;
            self.name_width = self.split();
            self.user_split = true;
            return;
        }
        let dh = self.help_height(app.metrics());
        if dh > 0
            && app.metrics().character_cell().is_none()
            && p.y >= self.client_height() - dh
            && p.x < self.client_width() - 1
        {
            // The description pane: one line or two.
            self.desc_two_lines = !self.desc_two_lines;
            self.clamp_top(app.metrics());
            self.ctl.invalidate();
            return;
        }
        let Some(i) = self.row_index_at(app.metrics(), p.y) else {
            return;
        };
        if self.editing.is_some() {
            let text = self.current_editor_text(app);
            self.commit(app, text);
        }
        let Some(r) = self.rows.get(i).cloned() else {
            return;
        };
        self.selected = Some(r.key());
        self.ctl.invalidate();
        let bx = self.expand_box_x(r.depth);
        if r.is_category() {
            self.user_expand(app, &r.key(), !r.expanded);
            return;
        }
        if self.pinnable(&r)
            && p.x >= self.split() - 14
            && p.x < self.split()
            && app.metrics().character_cell().is_none()
        {
            self.toggle_pin(app, &r.name);
            return;
        }
        if r.expandable && p.x >= bx && p.x < bx + self.indent + 2 {
            self.set_expanded(app, &r.key(), !r.expanded);
            return;
        }
        if p.x > self.split() {
            let vr = self.value_rect(app.metrics(), i);
            if r.has_ellipsis() && p.x >= vr.right {
                self.ellipsis(app, &r);
                return;
            }
            if !matches!(
                r.kind,
                Some(PropKind::Object | PropKind::Set | PropKind::Collection)
            ) {
                // A list opens on the first click.  An event's list only from
                // its button, so that a double click on the name can still
                // create the handler.
                let on_button = self
                    .drop_button(app.metrics(), i)
                    .is_some_and(|b| p.x >= b.left - 2);
                self.drop_next =
                    r.has_drop_down() && (r.kind != Some(PropKind::Event) || on_button);
                self.begin_edit(app, i);
                self.drop_next = false;
            }
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        self.last_mouse = Point::new(args.x, args.y);
        if self.split_drag {
            self.name_width = args.x.clamp(40, (self.client_width() - 40).max(40));
            self.ctl.invalidate();
            return;
        }
        if let Some(grab) = self.thumb_grab {
            let m = app.metrics();
            if let Some((track, thumb)) = self.scrollbar(m) {
                let total = self.rows.len() as i32;
                let page = self.page_rows(m) as i32;
                let span = (track.height() - thumb.height()).max(1);
                let y = (args.y - grab - track.top).clamp(0, span);
                self.top = ((y * (total - page).max(0) + span / 2) / span).max(0) as usize;
                self.ctl.invalidate();
            }
            return;
        }
        let want = if (args.x - self.split()).abs() <= 3 {
            Cursor::HSplit
        } else {
            Cursor::Default
        };
        if self.ctl.cursor() != want {
            self.ctl.set_cursor(want);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        self.split_drag = false;
        self.thumb_grab = None;
        if let Some(id) = self.drop_on_up.take().filter(|_| self.editing.is_some()) {
            if app.metrics().character_cell().is_some() {
                // A cell screen has no native list: the combo opens its popup one (once the grid and it are back:
                // the mouse release may be inside either handler).
                app.defer_until_back(self.me(), move |app| {
                    app.defer_until_back(id, move |app| {
                        app.with_taken_as::<ComboBox, _>(id, |app, cb| cb.drop_down(app));
                    });
                });
            } else {
                app.defer_until_back(self.me(), move |app| {
                    if let Some(cb) = app.get_mut::<ComboBox>(id) {
                        cb.set_dropped_down(true);
                    }
                });
            }
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            if self.editing.is_some() {
                self.cancel(app);
            }
            self.top = if args.delta > 0 {
                self.top.saturating_sub(3)
            } else {
                self.top + 3
            };
            self.clamp_top(app.metrics());
            self.ctl.invalidate();
            args.handled = true;
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        let Some(r) = self.selected_row().cloned() else {
            return;
        };
        match r.kind {
            Some(PropKind::Ident) if !r.values.is_empty() && !self.read_only && !r.read_only => {
                // Cycle to the next value, as Delphi does.
                self.cancel(app);
                let cur = self.shown(app, &r);
                let i = r
                    .values
                    .iter()
                    .position(|v| *v == cur)
                    .map_or(0, |i| (i + 1) % r.values.len());
                let next = r.values[i].clone();
                let _ = self.edit_value(app, &r.key(), &next);
            }
            Some(PropKind::Event) => {
                self.cancel(app);
                let mut a = PropertyPathArgs {
                    path: r.path.clone(),
                    kind: r.kind,
                    handled: false,
                };
                crate::fire!(self.on_event_dbl_click, app, self, &mut a);
            }
            Some(PropKind::Object | PropKind::Set) => self.user_expand(app, &r.key(), !r.expanded),
            _ => {}
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        if args.shift.contains(ShiftKey::Ctrl) {
            match key {
                // Ctrl+F: the search box above.
                VirtualKey(0x46) => {
                    crate::fire!(self.on_find, app, self, &mut ());
                    args.key = None;
                }
                // Ctrl+Backspace: back to the default value.
                VirtualKey::BACK => {
                    if self.on_reset.is_assigned() {
                        crate::fire!(self.on_reset, app, self, &mut ());
                    } else if let Some(k) = self.selected.clone() {
                        let _ = self.reset_property(app, &k);
                    }
                    args.key = None;
                }
                // Ctrl+C: the value (Ctrl+Shift+C: the name).
                VirtualKey(0x43)
                    if self.copy_selected(app, !args.shift.contains(ShiftKey::Shift)) =>
                {
                    args.key = None;
                }
                _ => {}
            }
            if args.key.is_none() {
                return;
            }
        }
        if self.rows.is_empty() {
            return;
        }
        let cur = self.selected_index().unwrap_or(0);
        let page = self.page_rows(app.metrics());
        let last = self.rows.len() - 1;
        let target = match key {
            VirtualKey::UP => Some(cur.saturating_sub(1)),
            VirtualKey::DOWN => Some((cur + 1).min(last)),
            VirtualKey::HOME => Some(0),
            VirtualKey::END => Some(last),
            VirtualKey::PRIOR => Some(cur.saturating_sub(page)),
            VirtualKey::NEXT => Some((cur + page).min(last)),
            VirtualKey::RIGHT => {
                let r = self.rows[cur].clone();
                if r.expandable && !r.expanded {
                    self.user_expand(app, &r.key(), true);
                }
                None
            }
            VirtualKey::LEFT => {
                let r = self.rows[cur].clone();
                if r.expandable && r.expanded {
                    self.user_expand(app, &r.key(), false);
                    None
                } else if r.depth > 0 && !r.top {
                    // To the parent row.
                    (0..cur).rev().find(|j| self.rows[*j].depth < r.depth)
                } else if self.rows.iter().any(GridRow::is_category) && !r.is_category() {
                    // To the heading of its group.
                    (0..cur).rev().find(|j| self.rows[*j].is_category())
                } else {
                    None
                }
            }
            VirtualKey::RETURN | VirtualKey(0x71) => {
                self.begin_edit(app, cur);
                None
            }
            VirtualKey(0x46) if self.grouped => {
                let r = self.rows[cur].clone();
                if self.pinnable(&r) {
                    self.toggle_pin(app, &r.name);
                    args.key = None;
                }
                return;
            }
            _ => return,
        };
        if let Some(t) = target {
            self.selected = Some(self.rows[t].key());
            self.scroll_into_view(app.metrics());
            self.ctl.invalidate();
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_control() {
            return;
        }
        let Some(i) = self.selected_index() else {
            return;
        };
        let r = &self.rows[i];
        // Type-ahead: letters on a row that is not edited by typing jump to the property that starts with them.
        let types_into = matches!(
            r.kind,
            Some(
                PropKind::Str
                    | PropKind::Int
                    | PropKind::Float
                    | PropKind::ShortCut
                    | PropKind::Strings
            )
        ) && !r.read_only
            && !self.read_only
            && !r.dialog;
        if !types_into && (ch.is_alphanumeric() || ch == '_') {
            let now = std::time::Instant::now();
            if self
                .typed
                .1
                .is_none_or(|t| now.duration_since(t) > std::time::Duration::from_millis(1000))
            {
                self.typed.0.clear();
            }
            self.typed = (format!("{}{ch}", self.typed.0), Some(now));
            let names: Vec<&str> = self
                .rows
                .iter()
                .map(|r| if r.is_category() { "" } else { r.name.as_str() })
                .collect();
            if let Some(t) = typeahead_match(&names, i, &self.typed.0) {
                self.selected = Some(self.rows[t].key());
                self.scroll_into_view(app.metrics());
                self.ctl.invalidate();
            }
            args.ch = None;
            return;
        }
        if types_into {
            // Typing starts editing with the typed character.
            self.begin_edit(app, i);
            if let Some(e) = self.edit
                && let Some(ed) = app.get_mut::<Edit>(e)
            {
                ed.set_text(ch.to_string());
            }
            args.ch = None;
        } else if ch == ' ' {
            self.begin_edit(app, i);
            args.ch = None;
        }
    }
    fn hint_follows_pointer(&self) -> bool {
        true
    }
    fn hint_show(&mut self, app: &mut App, args: &mut crate::appevents::ShowHintArgs) {
        let p = self.last_mouse;
        let m = app.metrics();
        match self
            .row_index_at(m, p.y)
            .filter(|_| p.x >= 0 && p.x < self.content_right(m))
            .map(|i| &self.rows[i])
        {
            Some(r) if !r.is_category() => {
                args.hint_str = hint_of(r);
                // Asks again when the pointer moves to another row.
                let rh = self.row_height(m);
                let i = (((p.y - self.rows_top(m)) / rh.max(1)) as usize).min(1_000_000);
                let top = self.rows_top(m);
                args.info.cursor_rect = Rect::new(
                    0,
                    top + i as i32 * rh,
                    self.content_right(m),
                    top + (i as i32 + 1) * rh,
                );
            }
            _ => args.can_show = false,
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let bounds = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(bounds, info.color);
        let coarse = c.character_cell().is_some();
        let cell = c.character_cell().map_or(0, |cc| cc.cx);
        let rh = self.row_height(c);
        self.fit_names(c, &info.font);
        let split = self.split();
        let right = self.content_right(c);
        let full = self.client_width();
        let line = if self.line_color == Color::Rgb(228, 228, 228) {
            crate::styles::adapt(Color::Rgb(228, 228, 228))
        } else {
            self.line_color
        };
        let text = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let bold = info.font.clone().with_style(FontStyle::Bold);
        // Toolbar.
        let th = self.toolbar_height(c);
        if th > 0 {
            if !coarse {
                c.fill_rect(Rect::new(0, 0, full, th), Color::BTN_FACE);
            }
            let labels = if coarse {
                [" Cat ", " A-Z "]
            } else {
                ["Cat", "AZ"]
            };
            let modes = [PropertySort::Categorized, PropertySort::Alphabetical];
            for (k, b) in self.toolbar_buttons(c).iter().enumerate() {
                let down = self.property_sort == modes[k];
                if !coarse {
                    if down {
                        c.fill_rect(*b, hot_fill());
                        c.frame_rect(*b, Color::HIGHLIGHT);
                    }
                } else {
                    c.fill_rect(
                        *b,
                        if down {
                            Color::HIGHLIGHT
                        } else {
                            Color::BTN_FACE
                        },
                    );
                }
                let fg = if coarse && down {
                    Color::HIGHLIGHT_TEXT
                } else {
                    Color::BTN_TEXT
                };
                c.text_rect(
                    *b,
                    labels[k],
                    &info.font,
                    fg,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
        }
        let rows_bottom = th + self.rows_height(c);
        for (i, r) in self.rows.iter().enumerate().skip(self.top) {
            let y = th + (i - self.top) as i32 * rh;
            if y + rh > rows_bottom {
                break;
            }
            let key = r.key();
            let selected = self.selected.as_deref() == Some(key.as_str());
            if r.is_category() {
                // A category heading across both columns.
                c.fill_rect(
                    Rect::new(0, y, right, y + rh),
                    if selected && (coarse || info.focused) {
                        Color::HIGHLIGHT
                    } else {
                        self.category_color
                    },
                );
                let fg = if selected && (coarse || info.focused) {
                    Color::HIGHLIGHT_TEXT
                } else {
                    text
                };
                let mut hx = if coarse { cell } else { 4 };
                if r.expandable {
                    // A chevron that says the heading opens and closes, visible without hover.
                    if coarse {
                        c.text_rect(
                            Rect::new(hx, y, hx + cell, y + rh),
                            if r.expanded { "▾" } else { "▸" },
                            &bold,
                            fg,
                            Alignment::LeftJustify,
                            TextLayout::Center,
                        );
                        hx += cell * 2;
                    } else {
                        let (cx, cy) = (hx + 4, y + rh / 2);
                        let pts = if r.expanded {
                            [
                                Point::new(cx - 4, cy - 2),
                                Point::new(cx + 4, cy - 2),
                                Point::new(cx, cy + 2),
                            ]
                        } else {
                            [
                                Point::new(cx - 2, cy - 4),
                                Point::new(cx - 2, cy + 4),
                                Point::new(cx + 2, cy),
                            ]
                        };
                        c.fill_polygon(&pts, fg);
                        hx += 14;
                    }
                }
                let heading = if coarse {
                    crate::comctrls::cell_icons::captioned(category_symbol(&r.name), &r.name)
                } else {
                    r.name.clone()
                };
                let nw = c.text_width(&heading, &bold);
                c.text_rect(
                    Rect::new(hx, y, right, y + rh),
                    &heading,
                    &bold,
                    fg,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                if !r.value.is_empty() {
                    c.text_rect(
                        Rect::new(hx + nw + 6, y, right, y + rh),
                        &r.value,
                        &info.font,
                        if selected && info.focused {
                            fg
                        } else {
                            Color::GRAY_TEXT
                        },
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                }
                continue;
            }
            let value = self.shown(app, r);
            let modified = self.is_modified(app, &key);
            let name_r = Rect::new(0, y, split, y + rh);
            let mut name_fg = if r.stored { text } else { Color::GRAY_TEXT };
            if selected {
                if coarse || info.focused || self.editing.is_some() {
                    c.fill_rect(name_r, Color::HIGHLIGHT);
                    name_fg = Color::HIGHLIGHT_TEXT;
                } else {
                    c.fill_rect(Rect::new(0, y, right, y + rh), hot_fill());
                }
            }
            let bx = self.expand_box_x(r.depth);
            if r.expandable {
                self.draw_expander(c, Point::new(bx, y), rh, r.expanded, name_fg, &info.font);
            }
            let nx = bx + if coarse { cell } else { self.indent + 2 };
            // A bound property: its name in the link color, a chain at
            // the end of the name column.
            let star_w = if self.pinnable(r) && !coarse { 14 } else { 0 };
            let mark_w = star_w
                + if r.bound.is_some() {
                    if coarse { cell } else { 16 }
                } else {
                    0
                };
            if r.bound.is_some() {
                if name_fg == text {
                    name_fg = crate::styles::adapt(Color::Rgb(0, 102, 204));
                }
                if coarse {
                    c.text_rect(
                        Rect::new(split - cell, y, split, y + rh),
                        "~",
                        &info.font,
                        name_fg,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                } else {
                    let my = y + rh / 2 - 2;
                    c.frame_rect(Rect::bounds(split - 15 - star_w, my, 7, 5), name_fg);
                    c.frame_rect(Rect::bounds(split - 10 - star_w, my, 7, 5), name_fg);
                }
            }
            if star_w > 0 {
                // Pinned: a filled star always; the selected row offers a hollow one.
                let pinned = self.is_pinned(&r.name);
                if pinned || selected {
                    let (cx, cy) = (split - 8, y + rh / 2);
                    let col = if pinned {
                        crate::styles::tokens::current().accent
                    } else {
                        Color::GRAY
                    };
                    let pts: Vec<Point> = (0..10)
                        .map(|k| {
                            let a = std::f64::consts::PI * (k as f64) / 5.0
                                - std::f64::consts::FRAC_PI_2;
                            let rad = if k % 2 == 0 { 5.0 } else { 2.2 };
                            Point::new(
                                cx + (rad * a.cos()).round() as i32,
                                cy + (rad * a.sin()).round() as i32,
                            )
                        })
                        .collect();
                    if pinned {
                        c.fill_polygon(&pts, col);
                    } else {
                        for k in 0..10 {
                            c.line(pts[k], pts[(k + 1) % 10], col, PenStyle::Solid);
                        }
                    }
                }
            }
            let name = fit_text(c, &r.name, (split - nx - 2 - mark_w).max(0), &info.font);
            c.text_rect(
                Rect::new(nx, y, split - mark_w, y + rh),
                &name,
                &info.font,
                name_fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            // The value.
            let editing_this = self.editing.as_ref().is_some_and(|(k, _)| *k == key);
            let vr = self.value_rect(c, i);
            let font = if modified && r.member.is_none() {
                &bold
            } else {
                &info.font
            };
            let fg = if r.read_only || self.read_only || !r.stored {
                Color::GRAY_TEXT
            } else if modified
                && r.member.is_none()
                && !selected
                && !coarse
                && self.decorator.is_some()
            {
                crate::styles::tokens::current().accent_text
            } else {
                text
            };
            if !editing_this {
                let mut vx = vr.left + if coarse { cell } else { 3 };
                match r.kind {
                    Some(PropKind::Color) if !coarse => {
                        if let Some(col) = Color::from_rfm(&value) {
                            let sw = Rect::bounds(vx, y + (rh - 12) / 2, 12, 12);
                            c.fill_rect(sw, col);
                            c.frame_rect(sw, Color::GRAY);
                            vx += 16;
                        }
                    }
                    Some(PropKind::Bool) if !coarse => {
                        let b = Rect::bounds(vx, y + (rh - 11) / 2, 11, 11);
                        c.fill_rect(b, crate::styles::adapt(Color::WHITE));
                        c.frame_rect(b, crate::styles::adapt(Color::Rgb(51, 51, 51)));
                        if value == "True" {
                            let (x0, y0) = (b.left + 2, b.top + 5);
                            for d in 0..2 {
                                c.line(
                                    Point::new(x0, y0 + d),
                                    Point::new(x0 + 2, y0 + 2 + d),
                                    crate::styles::adapt(Color::BLACK),
                                    PenStyle::Solid,
                                );
                                c.line(
                                    Point::new(x0 + 2, y0 + 2 + d),
                                    Point::new(x0 + 6, y0 - 2 + d),
                                    crate::styles::adapt(Color::BLACK),
                                    PenStyle::Solid,
                                );
                            }
                        }
                        vx += 15;
                    }
                    Some(PropKind::Color) => {
                        // Two cells of the color before its name.
                        if let Some(col) = Color::from_rfm(&value) {
                            c.fill_rect(Rect::bounds(vx, y, 2 * cell, rh), col);
                            vx += 3 * cell;
                        }
                    }
                    Some(PropKind::Bool) => {
                        let mark = if value == "True" { "[x]" } else { "[ ]" };
                        c.text_rect(
                            Rect::new(vx, y, vx + 4 * cell, y + rh),
                            mark,
                            &info.font,
                            fg,
                            Alignment::LeftJustify,
                            TextLayout::Center,
                        );
                        vx += 4 * cell;
                    }
                    _ => {}
                }
                if let Some(img) = r.picture.as_ref().filter(|_| !coarse) {
                    // The picture, fitted to the row.
                    let side = (rh - 2).max(1);
                    let img = if img.width > side || img.height > side {
                        img.scaled(side, side)
                    } else {
                        img.clone()
                    };
                    c.draw_image(Point::new(vx, y + (rh - img.height) / 2), &img);
                    vx += img.width + 4;
                }
                let button = self.drop_button(c, i);
                let cell_drop = coarse && r.has_drop_down();
                let text_right =
                    button.map_or(vr.right - if cell_drop { cell } else { 0 }, |b| b.left - 1);
                let is_set = r.kind == Some(PropKind::Set) && r.member.is_none();
                if is_set && !coarse && !value.trim().trim_matches(['[', ']']).trim().is_empty() {
                    // A set as chips: its first members, then "+k".
                    let mut x = vx;
                    for chip in set_chips(&value, 3) {
                        let w = c.text_width(&chip, &info.font) + 8;
                        if x + w > text_right - 2 {
                            break;
                        }
                        let cr = Rect::new(x, y + 2, x + w, y + rh - 2);
                        c.fill_rect(cr, Color::BTN_FACE);
                        c.frame_rect(cr, crate::styles::adapt(Color::Rgb(173, 173, 173)));
                        c.text_rect(
                            cr,
                            &chip,
                            &info.font,
                            Color::BTN_TEXT,
                            Alignment::Center,
                            TextLayout::Center,
                        );
                        x += w + 3;
                    }
                } else {
                    let shown = fit_text(c, &value, (text_right - vx - 2).max(0), font);
                    c.text_rect(
                        Rect::new(vx, y, text_right, y + rh),
                        &shown,
                        font,
                        fg,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                }
                if let Some(b) = button {
                    // Every list-valued row shows its drop-down button, as
                    // a combo box would; the selected row's is raised.
                    if selected {
                        c.fill_rect(b, Color::BTN_FACE);
                        c.frame_rect(b, crate::styles::adapt(Color::Rgb(173, 173, 173)));
                    }
                    let (ax, ay) = (
                        i32::midpoint(b.left, b.right),
                        i32::midpoint(b.top, b.bottom) - 1,
                    );
                    let arrow = if selected {
                        text
                    } else {
                        crate::styles::adapt(Color::Rgb(120, 120, 120))
                    };
                    for k in 0..4 {
                        c.line(
                            Point::new(ax - 3 + k, ay + k),
                            Point::new(ax + 4 - k, ay + k),
                            arrow,
                            PenStyle::Solid,
                        );
                    }
                }
            }
            if coarse && r.has_drop_down() && !editing_this {
                let dr = Rect::new(vr.right - cell, y, vr.right, y + rh);
                c.text_rect(
                    dr,
                    "▾",
                    &info.font,
                    fg_drop(selected, text),
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            if r.has_ellipsis() && (selected || coarse) {
                let er = Rect::new(vr.right, y + 1, right - 1, y + rh - 1);
                if !coarse {
                    c.fill_rect(er, Color::BTN_FACE);
                    c.frame_rect(er, crate::styles::adapt(Color::Rgb(173, 173, 173)));
                }
                c.text_rect(
                    er,
                    "...",
                    &info.font,
                    Color::BTN_TEXT,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            if !coarse {
                c.line(
                    Point::new(0, y + rh - 1),
                    Point::new(right - 1, y + rh - 1),
                    line,
                    PenStyle::Solid,
                );
            }
        }
        if !coarse {
            c.line(
                Point::new(split, th),
                Point::new(split, rows_bottom - 1),
                line,
                PenStyle::Solid,
            );
        }
        if let Some((track, thumb)) = self.scrollbar(c) {
            if coarse {
                // (The terminal widgetset draws the thumb itself.)
                let _ = thumb;
            } else {
                c.fill_rect(track, crate::styles::adapt(Color::Rgb(240, 240, 240)));
                c.fill_rect(
                    thumb.inflate(-3, -1),
                    crate::styles::adapt(Color::Rgb(192, 192, 192)),
                );
            }
        }
        self.paint_description(c, info, &bold, text);
        if !coarse && self.ctl.border_style == BorderStyle::Single {
            c.frame_rect(bounds, Color::System(SystemColor::BtnShadow));
        }
    }
}

impl PropertyGrid {
    /// The first row shown, the rows that fit and all the rows (what a scroll thumb shows).
    #[cfg(feature = "tui")]
    pub(crate) fn scroll_state(&self, m: &dyn TextMetrics) -> (usize, usize, usize) {
        let rh = self.row_height(m).max(1);
        (
            self.top,
            (self.rows_height(m) / rh).max(0) as usize,
            self.rows.len(),
        )
    }
    /// Whether the sort toolbar is shown.
    #[cfg(feature = "tui")]
    pub(crate) fn has_toolbar(&self) -> bool {
        self.toolbar_visible
    }
    /// The description pane: the selected row's name, type and help.
    fn paint_description(&self, c: &mut dyn Canvas, info: &PaintInfo, bold: &Font, text: Color) {
        let dh = self.help_height(c);
        if dh == 0 {
            return;
        }
        let coarse = c.character_cell().is_some();
        let cell = c.character_cell().map_or(0, |cc| cc.cx);
        let rh = self.row_height(c);
        let top = self.client_height() - dh;
        let dr = Rect::new(0, top, self.client_width(), self.client_height());
        c.fill_rect(
            dr,
            if coarse {
                info.color
            } else {
                crate::styles::adapt(Color::Rgb(245, 245, 245))
            },
        );
        if !coarse {
            c.line(
                Point::new(0, top),
                Point::new(dr.right - 1, top),
                crate::styles::adapt(Color::Rgb(200, 200, 200)),
                PenStyle::Solid,
            );
        }
        let Some(r) = self.selected_row() else { return };
        let pad = if coarse { cell } else { 6 };
        let (title, mut detail) = describe(r);
        let grey = crate::styles::adapt(Color::Rgb(90, 90, 90));
        let mut detail_fg = grey;
        let failed = !self.last_error.is_empty();
        if failed {
            detail = self.last_error.clone();
            detail_fg = Color::RED;
        }
        let w = (dr.width() - 2 * pad).max(0);
        if !failed
            && dr.height() >= 2 * rh
            && (!r.guide.is_empty() || (r.is_category() && !r.description.is_empty()))
        {
            // A guided row: the name in bold, then its help running on over two lines.
            let tw = c.text_width(&title, bold) + 6;
            let (first, second) = wrap_two(c, &detail, (w - tw).max(0), &info.font);
            c.text_rect(
                Rect::new(pad, top + 4, dr.right - pad, top + 4 + rh),
                &title,
                bold,
                text,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            c.text_rect(
                Rect::new(pad + tw, top + 4, dr.right - pad, top + 4 + rh),
                &first,
                &info.font,
                grey,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            c.text_rect(
                Rect::new(pad, top + 4 + rh, dr.right - pad, top + 4 + 2 * rh),
                &fit_text(c, &second, w, &info.font),
                &info.font,
                grey,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            return;
        }
        if dr.height() < 2 * rh {
            // One line: the name in bold, then the type and the text.
            let tw = c.text_width(&title, bold);
            c.text_rect(
                Rect::new(pad, top, dr.right - pad, dr.bottom),
                &fit_text(c, &title, w, bold),
                bold,
                text,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            let rest = format!("{}  -  {detail}", kind_label(r));
            c.text_rect(
                Rect::new(pad + tw + 8, top, dr.right - pad, dr.bottom),
                &fit_text(c, &rest, (w - tw - 8).max(0), &info.font),
                &info.font,
                detail_fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            return;
        }
        c.text_rect(
            Rect::new(pad, top + 4, dr.right - pad, top + 4 + rh),
            &fit_text(c, &title, w, bold),
            bold,
            text,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        c.text_rect(
            Rect::new(pad, top + 4 + rh, dr.right - pad, top + 4 + 2 * rh),
            &fit_text(c, &detail, w, &info.font),
            &info.font,
            detail_fg,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
    }

    /// The expander of a row of height `rh` whose top left is `at`.
    fn draw_expander(
        &self,
        c: &mut dyn Canvas,
        at: Point,
        rh: i32,
        open: bool,
        fg: Color,
        font: &Font,
    ) {
        let (bx, y) = (at.x, at.y);
        if c.character_cell().is_some() {
            let cell = c.character_cell().map_or(1, |cc| cc.cx);
            c.text_rect(
                Rect::new(bx, y, bx + cell, y + rh),
                if open { "▾" } else { "▸" },
                font,
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        } else {
            let b = Rect::bounds(bx, y + (rh - 9) / 2, 9, 9);
            c.frame_rect(b, Color::GRAY);
            let my = b.top + 4;
            c.line(
                Point::new(b.left + 2, my),
                Point::new(b.right - 3, my),
                fg,
                PenStyle::Solid,
            );
            if !open {
                c.line(
                    Point::new(b.left + 4, b.top + 2),
                    Point::new(b.left + 4, b.bottom - 3),
                    fg,
                    PenStyle::Solid,
                );
            }
        }
    }
}

/// The ink of a drop-down mark.
fn fg_drop(selected: bool, text: Color) -> Color {
    if selected { text } else { Color::GRAY_TEXT }
}

/// The symbol of a category heading on a grid of cells.
fn category_symbol(name: &str) -> Option<char> {
    let icon = match name {
        "Appearance" => "palette",
        "Layout" => "layout-grid",
        "Behavior" => "settings",
        "Data" => "database",
        "Events" => "zap",
        "Misc" => "ellipsis",
        "Input" => "keyboard",
        "Text" => "type",
        _ => return None,
    };
    crate::comctrls::cell_icons::glyph(icon)
}
