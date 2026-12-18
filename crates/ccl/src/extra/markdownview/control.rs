//! The control: mouse, keyboard, scrolling, and the accessibility items.

use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::graphics::Canvas;
use crate::messages::*;
use crate::types::*;

use super::layout::*;
use super::link::classify_link;
use super::view::*;

crate::impl_component!(MarkdownView, class = "MarkdownView", control = ctl);

impl Component for MarkdownView {
    fn loaded(&mut self, app: &mut App) {
        self.sync(app);
    }
}

impl MarkdownView {
    fn notify_selection(&mut self, app: &mut App) {
        crate::fire!(self.on_selection_change, app, self, &mut ());
    }

    /// Activates a link (fires `OnLink`).
    fn open_link(&mut self, app: &mut App, url: &str, item: usize) {
        let mut a = LinkArgs {
            url: url.to_string(),
            kind: classify_link(url),
            item,
        };
        crate::fire!(self.on_link, app, self, &mut a);
    }

    /// Runs a button of a code block.
    pub fn press_button(&mut self, app: &mut App, item: usize, block: usize, idx: usize) {
        let m = app.metrics();
        let env = self.env_for(m);
        let Some(doc) = self.items.get(item).cloned() else {
            return;
        };
        if block >= doc.block_count() {
            return;
        }
        let laid = self.ensure_laid(m, &env, &doc, block);
        let Some(b) = laid.buttons.get(idx) else {
            return;
        };
        let action = b.action;
        let (lang, path) = match &*doc.0.borrow().blocks[block].block {
            super::model::Block::Code { lang, path, .. } => (lang.clone(), path.clone()),
            _ => (String::new(), None),
        };
        let code = laid.code.clone().unwrap_or_default();
        match action {
            Action::ShowMore => {
                self.show_more(item, block);
                self.sync(app);
            }
            Action::Copy => {
                app.set_clipboard_text(&code);
                let mut a = ButtonArgs {
                    action,
                    item,
                    block,
                    code,
                    lang,
                    path,
                };
                crate::fire!(self.on_button, app, self, &mut a);
            }
            _ => {
                let mut a = ButtonArgs {
                    action,
                    item,
                    block,
                    code,
                    lang,
                    path,
                };
                crate::fire!(self.on_button, app, self, &mut a);
            }
        }
    }

    fn activate_focus(&mut self, app: &mut App) -> bool {
        match self.focus {
            Some(Focus::Button { item, block, idx }) => {
                self.press_button(app, item, block, idx);
                true
            }
            Some(Focus::Link {
                item,
                block,
                leaf,
                run,
            }) => {
                let m = app.metrics();
                let env = self.env_for(m);
                let Some(doc) = self.items.get(item).cloned() else {
                    return false;
                };
                let laid = self.ensure_laid(m, &env, &doc, block);
                let url = laid
                    .leaves
                    .get(leaf)
                    .and_then(|l| l.runs.get(run))
                    .and_then(|r| r.style.link.clone());
                if let Some(u) = url {
                    self.open_link(app, &u, item);
                    return true;
                }
                false
            }
            None => false,
        }
    }

    /// Moves the keyboard focus to the next (or previous) link or button.
    /// Returns false when there is none that way.
    pub fn focus_step(&mut self, app: &App, forward: bool) -> bool {
        let m = app.metrics();
        let env = self.env_for(m);
        // Everything in view is laid out; so are the blocks seen before.
        let _ = self.layout_view(m, &env, self.view_h());
        let all = self.focusables(&env);
        if all.is_empty() {
            return false;
        }
        let next = match self.focus.and_then(|f| all.iter().position(|x| *x == f)) {
            Some(i) => {
                if forward {
                    all.get(i + 1)
                } else {
                    i.checked_sub(1).and_then(|j| all.get(j))
                }
            }
            None => {
                // From the top of what is in view.
                let top = self.top_offset();
                let pos = |f: &Focus| match *f {
                    Focus::Link { item, block, .. } | Focus::Button { item, block, .. } => {
                        self.block_top(&env, item, block)
                    }
                };
                if forward {
                    all.iter().find(|f| pos(f) + 1 >= top)
                } else {
                    all.iter().rev().find(|f| pos(f) <= top + self.view_h())
                }
            }
        };
        let Some(f) = next.copied() else { return false };
        self.focus = Some(f);
        // Scroll it into view.
        let (item, block) = match f {
            Focus::Link { item, block, .. } | Focus::Button { item, block, .. } => (item, block),
        };
        let y = self.block_top(&env, item, block);
        let h = self.view_h();
        let top = self.top_offset();
        if y < top {
            self.top.set(y.max(0));
            self.follow.set(false);
        } else if y + 24 > top + h {
            self.top.set((y + 24 - h).max(0));
            self.follow.set(false);
        }
        self.ctl.invalidate();
        true
    }

    fn update_hover(&mut self, app: &mut App, x: i32, y: i32) {
        let m = app.metrics();
        let mut h = Hover::default();
        let mut cursor = Cursor::Default;
        match self.hit(m, x, y, false) {
            Hit::Button { item, block, idx } => {
                h.button = Some((item, block, idx));
                cursor = Cursor::HandPoint;
                let env = self.env_for(m);
                if let Some(doc) = self.items.get(item) {
                    let l = self.ensure_laid(m, &env, doc, block);
                    if let Some(b) = l.buttons.get(idx) {
                        h.tip = b.tip.clone();
                    }
                }
            }
            Hit::Text {
                pos,
                link,
                on_text,
                tag,
                tip,
            } => {
                if let Some((u, li, ri)) = link {
                    h.link = Some((pos.item, pos.block, li, ri));
                    h.url = u.to_string();
                    h.tip = u.to_string();
                    cursor = Cursor::HandPoint;
                } else if tag != 0 {
                    cursor = Cursor::HandPoint;
                    h.tip = tip;
                } else if on_text {
                    cursor = Cursor::IBeam;
                    h.tip = tip;
                } else {
                    h.tip = tip;
                }
            }
            Hit::HBar { .. } => {}
            Hit::None => {}
        }
        let changed = *self.hover.borrow() != h;
        if changed {
            let url_changed = self.hover.borrow().url != h.url;
            self.ctl.set_hint(h.tip.clone());
            let url = h.url.clone();
            *self.hover.borrow_mut() = h;
            self.ctl.invalidate();
            if url_changed {
                let mut a = HoverArgs { url };
                crate::fire!(self.on_hover_link, app, self, &mut a);
            }
        }
        self.ctl.set_cursor(cursor);
    }

    fn drag_to(&mut self, app: &mut App, x: i32, y: i32) {
        let m = app.metrics();
        if let Hit::Text { pos, .. } = self.hit(m, x, y, true)
            && self.caret != Some(pos)
        {
            self.caret = Some(pos);
            self.ctl.invalidate();
        }
        // Past the edge: scroll.
        let h = self.view_h();
        if y < 0 {
            self.scroll_by((y).max(-60));
        } else if y > h {
            self.scroll_by((y - h).min(60));
        }
    }

    fn hbar_to(&mut self, app: &App, item: usize, block: usize, x: i32) {
        let m = app.metrics();
        let env = self.env_for(m);
        let Some(doc) = self.items.get(item) else {
            return;
        };
        let laid = self.ensure_laid(m, &env, doc, block);
        let max = (laid.content_w - laid.width).max(0);
        let frac = (x - self.gutter) as i64 * laid.content_w as i64 / laid.width.max(1) as i64
            - laid.width as i64 / 2;
        self.hscroll
            .borrow_mut()
            .insert((item, block), (frac as i32).clamp(0, max));
        self.ctl.invalidate();
    }
}

impl Control for MarkdownView {
    fn native_kind(&self) -> NativeKind {
        NativeKind::ScrollBox
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn client_insets(&self) -> Rect {
        Rect::new(
            0,
            0,
            if self.bar.get() && !self.framed() {
                SCROLL_BAR
            } else {
                0
            },
            0,
        )
    }
    fn scroll_bars(&self) -> (Option<ScrollBarInfo>, Option<ScrollBarInfo>) {
        let h = self.view_h();
        (
            None,
            self.bar.get().then_some(ScrollBarInfo {
                range: self.total.get().max(1),
                page: h,
                position: self.top.get(),
            }),
        )
    }
    fn scroll(&mut self, _app: &mut App, args: ScrollArgs) {
        if args.horizontal {
            return;
        }
        let page = (self.view_h() - 24).max(24);
        let line = 36;
        let max = (self.total.get() - self.view_h()).max(0);
        let top = match args.code {
            ScrollCode::LineUp => self.top.get() - line,
            ScrollCode::LineDown => self.top.get() + line,
            ScrollCode::PageUp => self.top.get() - page,
            ScrollCode::PageDown => self.top.get() + page,
            ScrollCode::Track(p) => p,
            ScrollCode::Top => 0,
            ScrollCode::Bottom => max,
        };
        self.top.set(top.clamp(0, max));
        self.follow.set(self.top.get() >= max - 2);
        self.ctl.invalidate();
    }
    fn resize(&mut self, app: &mut App) {
        if !self.ctl.base.is_loading() {
            self.sync(app);
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::HOME
                | VirtualKey::END
        ) || (key == VirtualKey::TAB && self.focus.is_some())
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        args.x -= self.inset.get().0;
        args.y -= self.inset.get().1;
        if args.button != MouseButton::Left {
            return;
        }
        self.press = None;
        self.dragging = false;
        let m = app.metrics();
        match self.hit(m, args.x, args.y, false) {
            Hit::Button { item, block, idx } => {
                self.press = Some(Press::Button(item, block, idx));
                self.focus = Some(Focus::Button { item, block, idx });
            }
            Hit::HBar { item, block } => {
                self.hs_drag = Some((item, block));
                self.hbar_to(app, item, block, args.x);
            }
            Hit::Text {
                pos,
                link,
                on_text,
                tag,
                ..
            } => {
                let now = Instant::now();
                let near =
                    (args.x - self.clicks.1.x).abs() < 5 && (args.y - self.clicks.1.y).abs() < 5;
                let count = match self.clicks.0 {
                    Some(t) if near && now.duration_since(t) < Duration::from_millis(500) => {
                        (self.clicks.2 % 3) + 1
                    }
                    _ => 1,
                };
                self.clicks = (Some(now), Point::new(args.x, args.y), count);
                if link.is_some() {
                    self.press = Some(Press::Link);
                } else if tag != 0 {
                    self.press = Some(Press::Row(pos.item, tag));
                }
                if let Hit::Text { pos, .. } = self.hit(m, args.x, args.y, true) {
                    if args.shift.contains(ShiftKey::Shift) && self.anchor.is_some() {
                        self.caret = Some(pos);
                    } else if count >= 2 && on_text {
                        self.select_unit(app, pos, count);
                    } else {
                        self.anchor = Some(pos);
                        self.caret = Some(pos);
                    }
                    self.dragging = count == 1 || args.shift.contains(ShiftKey::Shift);
                    if self.press.is_none() {
                        self.press = Some(Press::Text);
                    }
                }
                self.ctl.invalidate();
                self.notify_selection(app);
            }
            Hit::None => {
                if self.has_selection() {
                    self.clear_selection();
                    self.notify_selection(app);
                }
            }
        }
        self.ctl.invalidate();
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        args.x -= self.inset.get().0;
        args.y -= self.inset.get().1;
        if let Some((item, block)) = self.hs_drag {
            self.hbar_to(app, item, block, args.x);
            return;
        }
        if self.dragging && args.shift.contains(ShiftKey::Left) {
            self.drag_to(app, args.x, args.y);
            if self.anchor != self.caret {
                // A drag is not a click on a link or row.
                if matches!(self.press, Some(Press::Link | Press::Row(..))) {
                    self.press = Some(Press::Text);
                }
            }
            return;
        }
        self.update_hover(app, args.x, args.y);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        args.x -= self.inset.get().0;
        args.y -= self.inset.get().1;
        if args.button != MouseButton::Left {
            return;
        }
        self.dragging = false;
        self.hs_drag = None;
        let press = self.press.take();
        let m = app.metrics();
        let hit = self.hit(m, args.x, args.y, false);
        match (press, hit) {
            (Some(Press::Button(i, b, k)), Hit::Button { item, block, idx })
                if (i, b, k) == (item, block, idx) =>
            {
                self.press_button(app, i, b, k)
            }
            (
                Some(Press::Link),
                Hit::Text {
                    pos,
                    link: Some((u, ..)),
                    ..
                },
            ) if !self.has_selection() => {
                self.open_link(app, &u, pos.item);
            }
            (Some(Press::Row(i, tag)), Hit::Text { pos, .. })
                if pos.item == i && !self.has_selection() =>
            {
                let mut a = RowArgs { item: i, tag };
                crate::fire!(self.on_row_click, app, self, &mut a);
            }
            _ => {}
        }
        self.ctl.invalidate();
    }
    fn mouse_leave(&mut self, app: &mut App) {
        let had = !self.hover.borrow().url.is_empty();
        *self.hover.borrow_mut() = Hover::default();
        self.ctl.set_hint(String::new());
        self.ctl.invalidate();
        if had {
            let mut a = HoverArgs::default();
            crate::fire!(self.on_hover_link, app, self, &mut a);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        if args.shift.contains(ShiftKey::Shift) {
            self.mouse_wheel_horz(app, args);
            return;
        }
        // (A notch is 120: three lines.  The thumb of the terminal sends 40 for a line.)
        let step = if self.cell_h.get() > 0 {
            3 * self.cell_h.get()
        } else {
            3 * 18
        };
        let by = (args.delta * step / 120).abs().max(1) * args.delta.signum();
        self.scroll_by(-by);
        args.handled = true;
    }
    fn mouse_wheel_horz(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        let m = app.metrics();
        if let Hit::Text { pos, .. } = self.hit(m, args.pos.x, args.pos.y, true) {
            let env = self.env_for(m);
            if let Some(doc) = self.items.get(pos.item) {
                let laid = self.ensure_laid(m, &env, doc, pos.block);
                if laid.scrolls() {
                    let max = laid.content_w - laid.width;
                    let cur = self.hs_offset(pos.item, pos.block, &laid);
                    self.hscroll.borrow_mut().insert(
                        (pos.item, pos.block),
                        (cur - args.delta.signum() * 48).clamp(0, max),
                    );
                    self.ctl.invalidate();
                    args.handled = true;
                }
            }
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let shift = args.shift.contains(ShiftKey::Shift);
        let h = self.view_h();
        if ctrl && key == VirtualKey::from_char('c') {
            if self.copy(app, shift) {
                args.key = None;
            }
            return;
        }
        if ctrl && key == VirtualKey::from_char('a') {
            self.select_all(app);
            args.key = None;
            self.notify_selection(app);
            return;
        }
        match key {
            VirtualKey::TAB => {
                if self.focus_step(app, !shift) {
                    args.key = None;
                } else {
                    self.focus = None;
                    self.ctl.invalidate();
                }
            }
            VirtualKey::RETURN | VirtualKey::SPACE => {
                if self.activate_focus(app) {
                    args.key = None;
                }
            }
            VirtualKey::ESCAPE => {
                if self.focus.take().is_some() {
                    self.ctl.invalidate();
                    args.key = None;
                }
            }
            VirtualKey::UP => self.scroll_by(-36),
            VirtualKey::DOWN => self.scroll_by(36),
            VirtualKey::PRIOR => self.scroll_by(-(h - 24).max(24)),
            VirtualKey::NEXT => self.scroll_by((h - 24).max(24)),
            VirtualKey::HOME => {
                if ctrl {
                    self.scroll_to_top()
                }
            }
            VirtualKey::END => {
                if ctrl {
                    self.scroll_to_end()
                }
            }
            _ => return,
        }
        if matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::HOME
                | VirtualKey::END
        ) {
            args.key = None;
        }
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        match cmd {
            EditCommand::Copy => self.has_selection(),
            EditCommand::SelectAll => !self.items.is_empty(),
            _ => false,
        }
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        match cmd {
            EditCommand::Copy => self.copy(app, false),
            EditCommand::SelectAll => {
                self.select_all(app);
                true
            }
            _ => false,
        }
    }
    fn paint(&self, c: &mut dyn Canvas, _info: &PaintInfo) {
        self.paint_all(c);
    }
}

#[cfg(all(test, feature = "accessibility"))]
pub(super) fn access_items_for_test(
    v: &MarkdownView,
    app: &App,
    out: &mut Vec<crate::access::tree::AccessibleItem>,
) {
    access_items(v, app, out)
}

#[cfg(feature = "accessibility")]
fn access_items(v: &MarkdownView, app: &App, out: &mut Vec<crate::access::tree::AccessibleItem>) {
    use crate::access::AccessibleRole as R;
    use crate::access::tree::{AccessActions, AccessibleItem};
    let m = app.metrics();
    let env = v.env_for(m);
    let h = v.view_h();
    let vis = v.layout_view(m, &env, h);
    let mut key = 0u32;
    let cap = |s: &str, n: usize| -> String { s.chars().take(n).collect() };
    for vb in &vis {
        let l = &vb.laid;
        let gx = v.gutter();
        let bounds = Rect::new(gx, vb.y, gx + l.width, vb.y + l.height);
        let mut item = match &l.semantic {
            Semantic::Heading(n) => AccessibleItem::new(
                key,
                R::StaticText,
                format!("Heading level {n}: {}", cap(&l.plain, 300)),
            ),
            Semantic::Code(lang) => {
                let mut it = AccessibleItem::new(
                    key,
                    R::Text,
                    if lang.is_empty() {
                        "Code block".to_string()
                    } else {
                        format!("Code block, {lang}")
                    },
                );
                it.value = Some(cap(l.code.as_deref().unwrap_or(""), 4000));
                it
            }
            Semantic::Table { cols } => {
                let mut it = AccessibleItem::new(key, R::Table, format!("Table, {cols} columns"));
                it.description = l.headers.join(", ");
                it
            }
            Semantic::List => {
                AccessibleItem::new(key, R::List, format!("List, {} items", l.cells.len()))
            }
            Semantic::Other => AccessibleItem::new(key, R::StaticText, cap(&l.plain, 500)),
        }
        .with_bounds(bounds);
        key += 1;
        match &l.semantic {
            Semantic::Table { cols } => {
                for (i, (a, b, c)) in l.cells.iter().enumerate() {
                    let text: String = l.leaves[*a..*b]
                        .iter()
                        .map(|x| {
                            l.plain
                                .chars()
                                .skip(x.start)
                                .take(x.end - x.start)
                                .collect::<String>()
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    let header = l
                        .headers
                        .get(*c % cols.max(&1))
                        .cloned()
                        .unwrap_or_default();
                    let row = i / cols.max(&1);
                    let (role, name) = if row == 0 {
                        (R::ColumnHeader, text)
                    } else {
                        (R::Cell, text)
                    };
                    let mut cell = AccessibleItem::new(key, role, name);
                    cell.description = if row == 0 {
                        String::new()
                    } else {
                        format!("Column {header}, row {row}")
                    };
                    if let Some(first) = l.leaves.get(*a) {
                        cell = cell.with_bounds(Rect::new(
                            gx + first.x,
                            vb.y + first.y,
                            gx + first.x + first.w.max(8),
                            vb.y + first.y + first.h,
                        ));
                    }
                    key += 1;
                    item.children.push(cell);
                }
            }
            Semantic::List => {
                for (a, b, _) in &l.cells {
                    let text: String = l.leaves[*a..*b]
                        .iter()
                        .map(|x| {
                            l.plain
                                .chars()
                                .skip(x.start)
                                .take(x.end - x.start)
                                .collect::<String>()
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    item.children
                        .push(AccessibleItem::new(key, R::ListItem, cap(&text, 300)));
                    key += 1;
                }
            }
            _ => {}
        }
        for leaf in &l.leaves {
            for run in &leaf.runs {
                if let Some(u) = &run.style.link {
                    let mut link = AccessibleItem::new(key, R::Link, run.text.clone())
                        .with_actions(AccessActions::CLICK);
                    link.value = Some(u.to_string());
                    link = link.with_bounds(Rect::new(
                        gx + leaf.x + run.x,
                        vb.y + leaf.y,
                        gx + leaf.x + run.x + run.w,
                        vb.y + leaf.y + leaf.h,
                    ));
                    key += 1;
                    item.children.push(link);
                }
            }
        }
        for b in &l.buttons {
            let name = if b.tip.is_empty() {
                b.label.clone()
            } else {
                b.tip.clone()
            };
            let btn = AccessibleItem::new(key, R::PushButton, name)
                .with_actions(AccessActions::CLICK)
                .with_bounds(b.r.offset(gx, vb.y));
            key += 1;
            item.children.push(btn);
        }
        out.push(item);
    }
}

pub fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<MarkdownView>();
    super::widget::register_arg_types();
    #[cfg(feature = "accessibility")]
    {
        crate::access::tree::set_class_accessible_items::<MarkdownView>(access_items);
        crate::access::set_class_accessible_info::<MarkdownView>(|v, _app, info| {
            info.role = crate::access::AccessibleRole::Document;
            if info.name.is_empty() {
                info.name = "Conversation".into();
            }
            let _ = v;
        });
    }
}

crate::published! {
    impl MarkdownView {
        @base ctl;
        // The Markdown source as lines (what the inspector edits).
        Lines: Strings { get(s) s.lines(); set(s, v) s.set_lines(&v); }
        // The Markdown source as one string (for code).
        #[nostore] Markdown: Str { get(s) s.markdown(); set(s, v) s.set_markdown(&v); }
        BasePath: Str { get(s) s.base_path().to_string(); set(s, v) s.set_base_path(&v); }
        WrapCode: Bool (wrap_code, set_wrap_code);
        Gutter: Int (gutter, set_gutter);
        OnLinkClick: Event (on_link);
        OnHoverLink: Event (on_hover_link);
        OnSelectionChange: Event (on_selection_change);
    }
}
