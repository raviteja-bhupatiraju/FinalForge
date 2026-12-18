//! A character-grid widgetset: forms are rendered as ASCII boxes.
//!
//! This is the moral equivalent of LCL's `customdrawn` interface: every
//! control is painted through `Control::paint` onto a [`CharCanvas`] whose
//! pixels are character cells (8×16 logical pixels by default).  It is
//! useful for examples, snapshot tests of layout, and terminal demos.
//! Input comes from a scripted command list or from stdin:
//!
//! ```text
//! click Button1        # click a control by name
//! at 12 3              # click the cell at column 12, row 3
//! type hello           # type into the focused control
//! key Tab | Enter | Esc | Up | Down | Space | F1..
//! focus Edit1
//! wait 200             # sleep (lets worker threads progress)
//! show                 # re-render
//! quit
//! ```

use std::any::Any;
use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::time::Duration;

use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{Dirty, NativeHandle};
use crate::graphics::{Canvas, MonospaceMetrics, PenStyle, TextMetrics};
use crate::types::*;
use crate::widgetset::{InputEvent, ScreenInfo, Widgetset};

/// A canvas whose pixels are character cells.
pub struct CharCanvas {
    pub cols: usize,
    pub rows: usize,
    cells: Vec<char>,
    cell: Size,
    origin: Point,
    clip: Option<Rect>,
}

impl CharCanvas {
    pub fn new(cols: usize, rows: usize, cell: Size) -> Self {
        CharCanvas {
            cols,
            rows,
            cells: vec![' '; cols * rows],
            cell,
            origin: Point::default(),
            clip: None,
        }
    }
    fn col(&self, x: i32) -> i32 {
        (x + self.origin.x).div_euclid(self.cell.cx.max(1))
    }
    fn row(&self, y: i32) -> i32 {
        (y + self.origin.y).div_euclid(self.cell.cy.max(1))
    }
    fn put(&mut self, col: i32, row: i32, ch: char) {
        if col < 0 || row < 0 || col as usize >= self.cols || row as usize >= self.rows {
            return;
        }
        if let Some(clip) = self.clip {
            // A cell belongs to the clip when at least a quarter of it (in
            // each direction) lies inside, so a control starting mid-cell
            // still owns its first row and column.
            let (x0, y0) = (col * self.cell.cx, row * self.cell.cy);
            let ox = (x0 + self.cell.cx).min(clip.right) - x0.max(clip.left);
            let oy = (y0 + self.cell.cy).min(clip.bottom) - y0.max(clip.top);
            if ox * 4 < self.cell.cx || oy * 4 < self.cell.cy {
                return;
            }
        }
        self.cells[row as usize * self.cols + col as usize] = ch;
    }
    fn get(&self, col: i32, row: i32) -> char {
        if col < 0 || row < 0 || col as usize >= self.cols || row as usize >= self.rows {
            ' '
        } else {
            self.cells[row as usize * self.cols + col as usize]
        }
    }
    /// Cell rectangle (inclusive-exclusive) covered by a pixel rectangle.
    fn cells_of(&self, r: Rect) -> (i32, i32, i32, i32) {
        let c0 = self.col(r.left);
        let r0 = self.row(r.top);
        let c1 = ((r.right + self.origin.x) as f64 / self.cell.cx.max(1) as f64).ceil() as i32;
        let r1 = ((r.bottom + self.origin.y) as f64 / self.cell.cy.max(1) as f64).ceil() as i32;
        (c0, r0, c1.max(c0 + 1), r1.max(r0 + 1))
    }
    pub fn to_string_lines(&self) -> String {
        let mut s = String::with_capacity((self.cols + 1) * self.rows);
        for r in 0..self.rows {
            let line: String = self.cells[r * self.cols..(r + 1) * self.cols]
                .iter()
                .collect();
            s.push_str(line.trim_end());
            s.push('\n');
        }
        s
    }
}

impl TextMetrics for CharCanvas {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(text.chars().count() as i32 * self.cell.cx, self.cell.cy)
    }
    fn character_cell(&self) -> Option<Size> {
        Some(self.cell)
    }
}

fn fill_char(color: Color) -> char {
    match color {
        Color::System(SystemColor::Highlight) => '#',
        Color::Rgb(r, g, b) if (r as u32 + g as u32 + b as u32) < 200 => '#',
        _ => ' ',
    }
}

impl Canvas for CharCanvas {
    fn frame_thickness(&self) -> Size {
        self.cell
    }
    fn fill_rect(&mut self, r: Rect, color: Color) {
        // Round the far edges so a rectangle a few pixels past a cell boundary
        // does not spill into the next row or column.
        let c0 = self.col(r.left);
        let r0 = self.row(r.top);
        let cols = (r.width() as f64 / self.cell.cx.max(1) as f64)
            .round()
            .max(1.0) as i32;
        let rows = (r.height() as f64 / self.cell.cy.max(1) as f64)
            .round()
            .max(1.0) as i32;
        let (c1, r1) = (c0 + cols, r0 + rows);
        let ch = fill_char(color);
        for row in r0..r1 {
            for col in c0..c1 {
                self.put(col, row, ch);
            }
        }
    }
    fn frame_rect(&mut self, r: Rect, _color: Color) {
        let (c0, r0, c1, r1) = self.cells_of(r);
        if c1 - c0 < 1 || r1 - r0 < 1 {
            return;
        }
        // A frame only one or two cells high cannot hold text between its
        // edges: draw it as `[ ... ]` on its first row instead.
        if r1 - r0 <= 2 {
            self.put(c0, r0, '[');
            self.put(c1 - 1, r0, ']');
            return;
        }
        for col in c0..c1 {
            self.put(col, r0, '-');
            self.put(col, r1 - 1, '-');
        }
        for row in r0..r1 {
            self.put(c0, row, '|');
            self.put(c1 - 1, row, '|');
        }
        for (c, rr) in [(c0, r0), (c1 - 1, r0), (c0, r1 - 1), (c1 - 1, r1 - 1)] {
            self.put(c, rr, '+');
        }
    }
    fn frame_3d(&mut self, r: Rect, _raised: bool, _width: i32) {
        self.frame_rect(r, Color::BLACK);
    }
    fn draw_image(&mut self, _pos: Point, _img: &crate::graphics::Image) {
        // A glyph is smaller than a character cell; controls show text instead.
    }
    fn line(&mut self, from: Point, to: Point, _color: Color, _style: PenStyle) {
        let ceil_col =
            |s: &Self, x: i32| (x + s.origin.x + s.cell.cx - 1).div_euclid(s.cell.cx.max(1));
        let (c0, r0) = (ceil_col(self, from.x), self.row(from.y));
        let (mut c1, mut r1) = (ceil_col(self, to.x), self.row(to.y));
        // A line shorter than a cell stays in one cell (a caret, say).
        if (to.y - from.y).abs() < self.cell.cy {
            r1 = r0;
        }
        if (to.x - from.x).abs() < self.cell.cx {
            c1 = c0;
        }
        if c0 == c1 && r0 == r1 {
            // A slanted stroke inside one cell (a squiggle's zigzag under a
            // diagnostic) has no character: it leaves the text there alone.
            if from.x != to.x && from.y != to.y && self.get(c0, r0) != ' ' {
                return;
            }
            let ch = if from == to {
                '.'
            } else if (to.y - from.y).abs() >= (to.x - from.x).abs() {
                '|'
            } else {
                '-'
            };
            self.put(c0, r0, ch);
            return;
        }
        if r0 == r1 {
            for c in c0.min(c1)..=c0.max(c1) {
                let existing = self.get(c, r0);
                self.put(
                    c,
                    r0,
                    if existing == '|' || existing == '+' {
                        '+'
                    } else {
                        '-'
                    },
                );
            }
        } else if c0 == c1 {
            for r in r0.min(r1)..=r0.max(r1) {
                let existing = self.get(c0, r);
                self.put(
                    c0,
                    r,
                    if existing == '-' || existing == '+' {
                        '+'
                    } else {
                        '|'
                    },
                );
            }
        }
    }
    fn text_out(&mut self, pos: Point, text: &str, _font: &Font, _color: Color) {
        // Text starts on the first cell fully inside its position, so that a
        // 2px inset lands inside a frame drawn on the cell boundary.
        let row = self.row(pos.y);
        let col = (pos.x + self.origin.x + self.cell.cx - 1).div_euclid(self.cell.cx.max(1));
        for (i, ch) in text.chars().enumerate() {
            self.put(col + i as i32, row, if ch.is_control() { ' ' } else { ch });
        }
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        // Clips are given (and returned) in the current origin's space, so
        // that saving and restoring one round-trips.
        let r = r.map(|r| r.offset(self.origin.x, self.origin.y));
        std::mem::replace(&mut self.clip, r).map(|o| o.offset(-self.origin.x, -self.origin.y))
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
}

/// Rows above the client area: the title, plus a menu bar when the form
/// has a main menu.
pub fn header_rows(app: &App, form: ComponentId) -> usize {
    1 + app.form(form).and_then(|f| f.form().menu()).is_some() as usize
}

/// Renders `form` into a string of character rows.
pub fn render_form(app: &App, form: ComponentId, cell: Size) -> String {
    let Some(f) = app.control(form) else {
        return String::new();
    };
    let header = header_rows(app, form);
    let cols = (f.ctl().width() as f64 / cell.cx.max(1) as f64).ceil() as usize;
    let rows = (f.ctl().height() as f64 / cell.cy.max(1) as f64).ceil() as usize + header;
    let mut canvas = CharCanvas::new(cols.max(1), rows.max(1), cell);
    let origin = Point::new(0, header as i32 * cell.cy);
    paint_tree(
        app,
        form,
        &mut canvas,
        origin,
        Rect::bounds(origin.x, origin.y, f.ctl().width(), f.ctl().height()),
    );
    canvas.set_origin(Point::default());
    canvas.set_clip(None);
    // Title bar.
    let caption = format!("[ {} ]", f.ctl().caption());
    for c in 0..cols as i32 {
        canvas.put(c, 0, '=');
    }
    for (i, ch) in caption.chars().enumerate() {
        canvas.put(2 + i as i32, 0, ch);
    }
    // Menu bar.
    if let Some(menu) = app.form(form).and_then(|x| x.form().menu()) {
        let mut col = 1;
        for e in app.menu_entries(menu).into_iter().filter(|e| e.depth == 0) {
            let text = if e.enabled {
                format!(" {} ", e.caption)
            } else {
                format!("({})", e.caption)
            };
            for ch in text.chars() {
                canvas.put(col, 1, ch);
                col += 1;
            }
            col += 1;
        }
    }
    canvas.to_string_lines()
}

/// Prints a menu (used for popups) as indented lines.
pub fn menu_text(app: &App, menu: ComponentId) -> String {
    let mut s = String::new();
    for e in app.menu_entries(menu) {
        let indent = "  ".repeat(e.depth);
        if e.separator {
            s.push_str(&format!("{indent}---\n"));
            continue;
        }
        let mark = if e.checked { "x" } else { " " };
        let sc = if e.shortcut.is_empty() {
            String::new()
        } else {
            format!("  ({})", e.shortcut)
        };
        let dis = if e.enabled { "" } else { " (disabled)" };
        s.push_str(&format!(
            "{indent}[{mark}] {}{sc}{dis}\n",
            e.path.rsplit('/').next().unwrap_or("")
        ));
    }
    s
}

fn paint_tree(app: &App, id: ComponentId, canvas: &mut CharCanvas, origin: Point, clip: Rect) {
    let Some(c) = app.control(id) else { return };
    let Some(info) = app.paint_info(id) else {
        return;
    };
    canvas.set_origin(Point::default());
    canvas.set_clip(Some(clip));
    canvas.set_origin(origin);
    c.paint_with_app(app, canvas, &info);
    let co = c.client_origin();
    let client_origin = origin.offset(co.x, co.y);
    for ch in c.ctl().children() {
        let Some(cc) = app.control(*ch) else { continue };
        if !cc.ctl().visible() {
            continue;
        }
        let b = cc.ctl().bounds();
        let abs = Rect::bounds(
            client_origin.x + b.left,
            client_origin.y + b.top,
            b.width(),
            b.height(),
        );
        let child_clip = abs.intersect(&clip);
        if child_clip.is_empty() {
            continue;
        }
        paint_tree(app, *ch, canvas, abs.top_left(), child_clip);
    }
}

/// A command line read from standard input, trimmed and without the
/// UTF-8 byte order mark some writers (Windows PowerShell's pipes, with its
/// default `$OutputEncoding`) put before the first line.
pub fn input_line(line: &str) -> &str {
    line.strip_prefix('\u{feff}').unwrap_or(line).trim()
}

/// The text widgetset.
pub struct TextWidgetset {
    pub cell: Size,
    /// Print each render to stdout.
    pub echo: bool,
    /// Last render of every form, by id.
    pub renders: Vec<(ComponentId, String)>,
    script: VecDeque<String>,
    interactive: bool,
    pending: Vec<InputEvent>,
    metrics: MonospaceMetrics,
    next_handle: u64,
    focused: Option<ComponentId>,
    active_form: Option<ComponentId>,
    header: usize,
    names: Vec<(String, ComponentId)>,
    menu_paths: Vec<(String, ComponentId)>,
    /// Queued answers for popup menus and file/color dialogs (`answer ...`).
    pub answers: VecDeque<String>,
    pub prompt_answer: Option<ModalResult>,
    /// Every message box asked for (`caption: message`), in order.
    pub prompts: Vec<String>,
    /// Simulated desktop settings (dark mode, high contrast, accent
    /// color, text scale, caret/double-click times, wheel lines).
    pub system: crate::utils::SystemSettings,
    /// The transitions asked for (`<container id> <kind> <ms>ms`), in order:
    /// none animates here, the change shows at once.
    pub transitions: Vec<String>,
    /// The forms' keyboard cue state (see [`crate::visuals`]; `None`:
    /// unknown, cues shown).  Tests set it; keyboard navigation shows them.
    pub keyboard_cues: Option<bool>,
}

impl TextWidgetset {
    /// Interactive: reads commands from stdin.
    pub fn new() -> Self {
        let cell = Size::new(8, 16);
        crate::folder_picker::use_memory_store();
        TextWidgetset {
            cell,
            echo: true,
            renders: Vec::new(),
            script: VecDeque::new(),
            interactive: true,
            pending: Vec::new(),
            metrics: MonospaceMetrics { cell },
            next_handle: 1,
            focused: None,
            active_form: None,
            header: 1,
            names: Vec::new(),
            menu_paths: Vec::new(),
            answers: VecDeque::new(),
            prompt_answer: None,
            prompts: Vec::new(),
            system: crate::utils::SystemSettings::default(),
            transitions: Vec::new(),
            keyboard_cues: None,
        }
    }

    /// Takes the next scripted answer, or asks on stdin when interactive.
    fn next_answer(&mut self, prompt: &str) -> Option<String> {
        if let Some(a) = self.answers.pop_front() {
            return Some(a);
        }
        if !self.interactive {
            return None;
        }
        print!("{prompt}");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        match std::io::stdin().lock().read_line(&mut line) {
            Ok(n) if n > 0 => Some(input_line(&line).to_string()),
            _ => None,
        }
    }
    /// Scripted: runs the given commands, then quits.
    pub fn scripted<I: IntoIterator<Item = S>, S: Into<String>>(commands: I) -> Self {
        let mut ws = Self::new();
        ws.interactive = false;
        ws.script = commands.into_iter().map(|s| s.into()).collect();
        ws
    }
    pub fn silent(mut self) -> Self {
        self.echo = false;
        self
    }
    /// The last render of `form`.
    pub fn render_of(&self, form: ComponentId) -> Option<&str> {
        self.renders
            .iter()
            .find(|(id, _)| *id == form)
            .map(|(_, s)| s.as_str())
    }

    /// The middle of cell `(col, row)` of the screen, in the active form's client coordinates.  Saturating: the
    /// numbers come from a script or the keyboard.
    fn cell_center(&self, col: i32, row: i32) -> Point {
        let (cx, cy) = (self.cell.cx, self.cell.cy);
        let x = col.saturating_mul(cx).saturating_add(cx / 2);
        let y = row
            .saturating_sub(self.header as i32)
            .saturating_mul(cy)
            .saturating_add(cy / 2);
        Point::new(x, y)
    }

    fn find_name(&self, name: &str) -> Option<ComponentId> {
        self.names
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, id)| *id)
    }

    fn command(&mut self, line: &str) {
        let line = input_line(line);
        let (cmd, arg) = line
            .split_once(' ')
            .map_or((line, ""), |(c, a)| (c, a.trim()));
        match cmd.to_ascii_lowercase().as_str() {
            "" | "#" => {}
            "quit" | "exit" => self.pending.push(InputEvent::Quit),
            "wait" => {
                let ms: u64 = arg.parse().unwrap_or(100);
                std::thread::sleep(Duration::from_millis(ms));
            }
            "answer" => self.answers.push_back(arg.to_string()),
            "menu" => match self
                .menu_paths
                .iter()
                .find(|(p, _)| p.eq_ignore_ascii_case(arg))
                .map(|(_, id)| *id)
            {
                Some(id) => self.pending.push(InputEvent::MenuClick(id)),
                None => eprintln!("no menu item '{arg}'"),
            },
            "rclick" => {
                let mut it = arg.split_whitespace().filter_map(|n| n.parse::<i32>().ok());
                if let (Some(col), Some(row), Some(form)) = (it.next(), it.next(), self.active_form)
                {
                    let pos = self.cell_center(col, row);
                    self.pending.push(InputEvent::MouseDown {
                        form,
                        button: MouseButton::Right,
                        shift: ShiftState::empty(),
                        pos,
                    });
                    self.pending.push(InputEvent::MouseUp {
                        form,
                        button: MouseButton::Right,
                        shift: ShiftState::empty(),
                        pos,
                    });
                }
            }
            "click" => match self.find_name(arg) {
                Some(id) => self
                    .pending
                    .push(InputEvent::Message(id, crate::messages::Message::Click)),
                None => eprintln!("no control named '{arg}'"),
            },
            "at" => {
                let mut it = arg.split_whitespace().filter_map(|n| n.parse::<i32>().ok());
                if let (Some(col), Some(row), Some(form)) = (it.next(), it.next(), self.active_form)
                {
                    let pos = self.cell_center(col, row);
                    self.pending.push(InputEvent::MouseDown {
                        form,
                        button: MouseButton::Left,
                        shift: ShiftState::empty(),
                        pos,
                    });
                    self.pending.push(InputEvent::MouseUp {
                        form,
                        button: MouseButton::Left,
                        shift: ShiftState::empty(),
                        pos,
                    });
                }
            }
            "type" => {
                for ch in arg.chars() {
                    self.pending.push(InputEvent::KeyPress(ch));
                }
            }
            "key" => {
                let mut shift = ShiftState::empty();
                let mut key = None;
                for part in arg.split('+') {
                    match part.trim().to_ascii_lowercase().as_str() {
                        "shift" => shift.include(ShiftKey::Shift),
                        "ctrl" => shift.include(ShiftKey::Ctrl),
                        "alt" => shift.include(ShiftKey::Alt),
                        other => key = ShortCut::parse(other).and_then(|s| s.key),
                    }
                }
                if let Some(k) = key {
                    self.pending.push(InputEvent::KeyDown { key: k, shift });
                    self.pending.push(InputEvent::KeyUp { key: k, shift });
                }
            }
            "focus" => {
                if let Some(id) = self.find_name(arg) {
                    self.pending
                        .push(InputEvent::Message(id, crate::messages::Message::SetFocus));
                }
            }
            "close" => {
                if let Some(f) = self.active_form {
                    self.pending.push(InputEvent::CloseRequest(f));
                }
            }
            "show" => {
                for (_, r) in &self.renders {
                    println!("{r}");
                }
            }
            _ => self.pending.push(InputEvent::Command(line.to_string())),
        }
    }
}

impl Default for TextWidgetset {
    fn default() -> Self {
        Self::new()
    }
}

impl Widgetset for TextWidgetset {
    fn name(&self) -> &'static str {
        "text"
    }
    fn unattended(&self) -> bool {
        !self.interactive
    }
    fn init(&mut self) -> ScreenInfo {
        ScreenInfo {
            width: 80 * self.cell.cx,
            height: 25 * self.cell.cy,
            pixels_per_inch: 96,
        }
    }
    fn poll_events(&mut self, _app: &App, out: &mut Vec<InputEvent>) {
        out.append(&mut self.pending);
    }
    fn wait_event(&mut self, _app: &App, _timeout: Option<Duration>) {
        if let Some(cmd) = self.script.pop_front() {
            self.command(&cmd);
            return;
        }
        if !self.interactive {
            self.pending.push(InputEvent::Quit);
            return;
        }
        print!("> ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        match std::io::stdin().lock().read_line(&mut line) {
            Ok(0) | Err(_) => self.pending.push(InputEvent::Quit),
            Ok(_) => self.command(&line),
        }
    }
    fn create_handle(&mut self, app: &App, id: ComponentId) -> NativeHandle {
        let h = NativeHandle(self.next_handle);
        self.next_handle += 1;
        if let Some(c) = app.get_dyn(id)
            && !c.name().is_empty()
        {
            self.names.push((c.name().to_string(), id));
        }
        h
    }
    fn destroy_handle(&mut self, _app: &App, id: ComponentId, _handle: NativeHandle) {
        self.names.retain(|(_, i)| *i != id);
        self.renders.retain(|(i, _)| *i != id);
    }
    fn sync_control(&mut self, app: &App, id: ComponentId, _dirty: Dirty) {
        if let Some(c) = app.get_dyn(id)
            && !c.name().is_empty()
            && !self.names.iter().any(|(_, i)| *i == id)
        {
            self.names.push((c.name().to_string(), id));
        }
    }
    fn paint(&mut self, app: &App) {
        self.focused = app.focused();
        self.active_form = app.screen.active_form();
        if let Some(f) = self.active_form {
            self.header = header_rows(app, f);
            self.menu_paths = app
                .form(f)
                .and_then(|x| x.form().menu())
                .map(|m| {
                    app.menu_entries(m)
                        .into_iter()
                        .map(|e| (e.path, e.id))
                        .collect()
                })
                .unwrap_or_default();
        }
        let pending = app.paint_pending_forms();
        for form in pending {
            if !app.is_showing(form)
                || app
                    .control(form)
                    .is_some_and(|c| c.ctl().parent().is_some())
            {
                continue;
            }
            let text = render_form(app, form, self.cell);
            if self.echo {
                println!("{text}");
            }
            match self.renders.iter_mut().find(|(id, _)| *id == form) {
                Some(entry) => entry.1 = text,
                None => self.renders.push((form, text)),
            }
        }
    }
    fn metrics(&self) -> &dyn TextMetrics {
        &self.metrics
    }
    fn prompt_user(
        &mut self,
        caption: &str,
        message: &str,
        _t: MsgDlgType,
        buttons: MsgDlgButtons,
        default: Option<MsgDlgBtn>,
    ) -> ModalResult {
        self.prompts.push(format!("{caption}: {message}"));
        // Interactive with nobody scripted: ask the user instead of answering for them (XPLAT-03).
        let ask = self.prompt_answer.is_none()
            && self.interactive
            && self.answers.is_empty()
            && self.script.is_empty();
        if self.echo || ask {
            println!(
                "+-- {caption} --\n| {message}\n| [{}]",
                buttons.idents().join(" ")
            );
        }
        if ask {
            let line = self.next_answer("> ").unwrap_or_default();
            return answer_to_result(&line, buttons, default);
        }
        self.prompt_answer
            .or_else(|| {
                default
                    .or_else(|| buttons.iter().next())
                    .map(|b| b.modal_result())
            })
            .unwrap_or(ModalResult::Cancel)
    }
    fn file_dialog(
        &mut self,
        _app: &App,
        params: &crate::widgetset::FileDialogParams,
    ) -> Option<Vec<String>> {
        let kind = if params.save { "Save" } else { "Open" };
        let answer = self.next_answer(&format!(
            "{kind} file [{}] ({}): ",
            params.file_name, params.filter
        ))?;
        if answer.is_empty() {
            return None;
        }
        Some(
            answer
                .split(';')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
        )
    }
    /// The answer is a folder path (`~` and variables expand); empty or a missing folder cancels.
    fn select_folder(
        &mut self,
        _app: &App,
        params: &crate::folder_picker::FolderDialogParams,
    ) -> Option<Vec<String>> {
        let answer = self.next_answer(&format!("Folder [{}]: ", params.initial))?;
        let path = crate::folder_picker::expand(&answer, &crate::folder_picker::system_var);
        std::path::Path::new(&path).is_dir().then(|| vec![path])
    }
    fn color_dialog(&mut self, _app: &App, initial: Color) -> Option<Color> {
        let answer = self.next_answer(&format!("Color [{}]: ", initial.to_rfm()))?;
        Color::from_rfm(&answer)
    }
    fn show_popup_menu(
        &mut self,
        app: &App,
        menu: ComponentId,
        _form: ComponentId,
        _pos: Point,
    ) -> Option<ComponentId> {
        let text = menu_text(app, menu);
        if self.echo {
            println!("+-- popup --\n{text}");
        }
        let answer = self.next_answer("menu item: ")?;
        app.find_menu_item(menu, &answer)
    }
    fn dark_mode(&self) -> Option<bool> {
        self.system.dark_mode
    }
    fn high_contrast(&self) -> Option<bool> {
        self.system.high_contrast
    }
    fn accent_color(&self) -> Option<Color> {
        self.system.accent_color
    }
    fn text_scale_factor(&self) -> Option<f64> {
        self.system.text_scale_factor
    }
    fn system_metric(&self, metric: crate::utils::SystemMetric) -> Option<i32> {
        self.system.metric(metric)
    }
    fn begin_transition(&mut self, _app: &App, req: &crate::transition::TransitionRequest) -> bool {
        self.transitions.push(format!(
            "{:?} {} {}ms",
            req.container,
            crate::types::EnumValue::ident(req.kind),
            req.duration_ms
        ));
        false
    }
    fn keyboard_cues(&self, _form: ComponentId) -> Option<bool> {
        self.keyboard_cues
    }
    fn show_keyboard_cues(&mut self, _form: ComponentId) {
        self.keyboard_cues = Some(true);
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// The result for what was typed at a message box: a button's name or first letter; an empty line is the default
/// button; end of input or an unknown answer is Cancel, else No, else the default or first button (XPLAT-03).
pub fn answer_to_result(
    line: &str,
    buttons: MsgDlgButtons,
    default: Option<MsgDlgBtn>,
) -> ModalResult {
    let line = line.trim();
    if line.is_empty()
        && let Some(d) = default
    {
        return d.modal_result();
    }
    if !line.is_empty() {
        let found = buttons.iter().find(|b| {
            let id = b.ident().trim_start_matches("mb");
            id.eq_ignore_ascii_case(line)
                || (line.chars().count() == 1
                    && id.chars().next().is_some_and(|c| {
                        c.eq_ignore_ascii_case(&line.chars().next().unwrap_or(' '))
                    }))
        });
        if let Some(b) = found {
            return b.modal_result();
        }
    }
    if buttons.contains(MsgDlgBtn::Cancel) {
        ModalResult::Cancel
    } else if buttons.contains(MsgDlgBtn::No) {
        ModalResult::No
    } else {
        default
            .or_else(|| buttons.iter().next())
            .map_or(ModalResult::Cancel, |b| b.modal_result())
    }
}

#[cfg(test)]
mod xplat_tests {
    use super::*;

    fn yes_no_cancel() -> MsgDlgButtons {
        MsgDlgButtons::empty()
            .with(MsgDlgBtn::Yes)
            .with(MsgDlgBtn::No)
            .with(MsgDlgBtn::Cancel)
    }

    #[test]
    fn a_typed_answer_maps_to_a_button_xplat_03() {
        let b = yes_no_cancel();
        assert_eq!(
            answer_to_result("n", b, Some(MsgDlgBtn::Yes)),
            ModalResult::No
        );
        assert_eq!(answer_to_result("YES", b, None), ModalResult::Yes);
        assert_eq!(
            answer_to_result("", b, Some(MsgDlgBtn::No)),
            ModalResult::No
        );
        assert_eq!(
            answer_to_result("zzz", b, Some(MsgDlgBtn::Yes)),
            ModalResult::Cancel
        );
        let yn = MsgDlgButtons::empty()
            .with(MsgDlgBtn::Yes)
            .with(MsgDlgBtn::No);
        assert_eq!(answer_to_result("", yn, None), ModalResult::No);
    }

    #[test]
    fn a_scripted_widgetset_still_answers_the_default_xplat_03() {
        let mut ws = TextWidgetset::scripted(Vec::<String>::new()).silent();
        let b = MsgDlgButtons::empty()
            .with(MsgDlgBtn::Yes)
            .with(MsgDlgBtn::No);
        assert_eq!(
            ws.prompt_user("c", "m", MsgDlgType::Confirmation, b, Some(MsgDlgBtn::No)),
            ModalResult::No
        );
    }
}
