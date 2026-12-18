//! View > Tool Windows > Form Preview: the Preview pane beside the designer, the form
//! being designed at 100 %, 150 % and 200 %, in light and dark colors
//! and at several window sizes at once ([`crate::designer::preview`]).
//!
//! * The tiles follow the designer: a change (an edit, the inspector,
//!   undo) is picked up within a quarter of a second and the tiles in view
//!   are made again once the form has stopped changing; the others keep
//!   their older picture (dimmed) until they are scrolled into view.
//! * Each tile's badge counts its problems (clipped text, overlaps,
//!   controls outside their parent or squeezed, low contrast); a click on
//!   a tile enlarges it with its list of problems, a click on a problem
//!   (on the picture or in the list) selects its control in the designer.
//! * The check boxes choose the DPIs and themes, Sizes... the window sizes
//!   (kept in the settings: `feature.preview.presets`, `.scales`,
//!   `.themes`).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::*;
use crate::designer::preview::{
    self as pv, PreviewConfig, PreviewHitArgs, PreviewOptions, PreviewRenderer, PreviewView,
    Rendering, SizePreset, Theme, TileView,
};
use ccl::checklst::CheckListBox;
use ccl::stdctrls::{CheckBox, Label};

pub const TOGGLE: &str = "View.FormPreview";
pub const PAGE: &str = "preview";

/// How often the designer's text is looked at.
const POLL: Duration = Duration::from_millis(250);
/// How long the form must stay unchanged before the tiles are made again.
const SETTLE: Duration = Duration::from_millis(300);
/// The time one idle tick may spend making pictures.
const BUDGET: Duration = Duration::from_millis(90);

// The menu item is the pane's own (View > Tool Windows > Form Preview):
// the command adds the key, the tool bar button and the palette entry.
const COMMANDS: &[CommandSpec] = &[CommandSpec::new(TOGGLE, "View: Form Preview")
    .key("Shift+Alt+P")
    .check()
    .tool(
        "form_preview",
        "Form Preview: the form at 100/150/200 %, light and dark, and at several window sizes",
    )];

/// A choice of the pane's bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Scale(i32),
    Theme(Theme),
}

#[derive(Default)]
pub struct FormPreviewFeature {
    renderer: Option<PreviewRenderer>,
    pub view: Option<Handle<PreviewView>>,
    scroll: Option<Handle<ScrollBox>>,
    status: Option<Handle<Label>>,
    checks: Vec<(Handle<CheckBox>, Choice)>,
    options: PreviewOptions,
    configs: Vec<PreviewConfig>,
    /// The designer's text the tiles are of (or are being made for).
    text: String,
    hash: u64,
    /// When the text was last seen changing.
    changed_at: Option<Instant>,
    last_poll: Option<Instant>,
    /// Pictures by (text hash, project style, configuration).
    cache: HashMap<(u64, String, String), Rendering>,
    project_style: String,
    designed: Size,
    /// Why there are no tiles (no form, a data module).
    blank: Option<String>,
    shown: bool,
}

impl IdeFeature for FormPreviewFeature {
    fn id(&self) -> &'static str {
        "form_preview"
    }
    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }
    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Form Preview",
            place: PagePlace::Right,
        }]
    }
    fn page_mode(&self, _page: &PageSpec) -> PaneMode {
        PaneMode::OnDemand
    }
    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(page) = ide.page(PAGE) else { return };
        self.build(ide, app, page.id());
    }
    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd == TOGGLE {
            let on = !ide.page_visible(app, PAGE);
            self.set_shown(ide, app, on);
        }
    }
    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let visible = ide.page_visible(app, PAGE);
        if visible != self.shown {
            // Its tab was closed (or the layout brought it back).
            self.shown = visible;
            ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(TOGGLE)), visible);
            if visible {
                self.reload_options(ide, app);
            }
        }
        if visible {
            self.tick(ide, app, false);
        }
    }
    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        if matches!(
            ev,
            IdeEvent::SettingsChanged | IdeEvent::ProjectOpened(_) | IdeEvent::ActiveRootChanged(_)
        ) && self.shown
        {
            self.reload_options(ide, app);
        }
    }
}

impl FormPreviewFeature {
    fn build(&mut self, ide: &mut Ide, app: &mut App, page: ComponentId) {
        let me = ide.component_id();
        let bar = app.create_control::<Panel>(Some(me), page);
        {
            let p = &mut app[bar];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(58);
            p.bevel_outer = BevelKind::None;
        }
        let mut x = 8;
        for (caption, choice, w) in [
            ("100%", Choice::Scale(100), 56),
            ("150%", Choice::Scale(150), 56),
            ("200%", Choice::Scale(200), 56),
            ("Light", Choice::Theme(Theme::Light), 58),
            ("Dark", Choice::Theme(Theme::Dark), 54),
        ] {
            let cb = app.create_control::<CheckBox>(Some(me), bar.id());
            app[cb].set_caption(caption);
            app[cb].ctl.set_bounds(x, 6, w, 20);
            app[cb].set_checked(true);
            app[cb].ctl.set_hint(match choice {
                Choice::Scale(s) => format!(
                    "Show the form at {s} % ({} DPI)",
                    ccl::dpi::mul_div(96, s, 100)
                ),
                Choice::Theme(t) => format!(
                    "Show the form in {} colors",
                    t.caption().to_ascii_lowercase()
                ),
            });
            app[cb].ctl.set_show_hint(true);
            app[cb].ctl.on_click.set(move |app, sender, _| {
                app.defer_until_back(sender.base().id(), move |app| {
                    with_feature::<FormPreviewFeature, _>(app, me, |f, ide, app| {
                        f.choices_changed(ide, app)
                    });
                });
            });
            self.checks.push((cb, choice));
            x += w + 2;
            if matches!(choice, Choice::Scale(200)) {
                x += 10;
            }
        }
        let sizes = app.create_control::<Button>(Some(me), bar.id());
        app[sizes].ctl.set_caption("&Sizes...");
        app[sizes].ctl.set_bounds(8, 30, 72, 24);
        app[sizes]
            .ctl
            .set_hint("The window sizes to preview at (kept in the settings)");
        app[sizes].ctl.set_show_hint(true);
        app[sizes].ctl.on_click.set(move |app, sender, _| {
            app.defer_until_back(sender.base().id(), move |app| {
                with_feature::<FormPreviewFeature, _>(app, me, |f, ide, app| {
                    f.edit_sizes(ide, app)
                });
            });
        });
        let status = app.create_control::<Label>(Some(me), bar.id());
        app[status].ctl.set_bounds(88, 35, 400, 20);
        app[status].ctl.font_mut().color = Color::GRAY_TEXT;
        app[status].set_caption("");
        let scroll = app.create_control::<ScrollBox>(Some(me), page);
        {
            let sb = &mut app[scroll];
            sb.ctl.set_align(Align::Client);
            sb.ctl.set_border_style(BorderStyle::None);
            sb.increment = 40;
            sb.ctl.on_resize.set(move |app, sender, _| {
                app.defer_until_back(sender.base().id(), move |app| {
                    with_feature::<FormPreviewFeature, _>(app, me, |f, _ide, app| f.relayout(app));
                });
            });
        }
        let view = app.create_control::<PreviewView>(Some(me), scroll.id());
        {
            let v = &mut app[view];
            v.ctl.set_bounds(0, 0, 300, 200);
            v.message = "Open a form to preview it.".into();
            v.on_problem
                .set(move |app, sender, a: &mut PreviewHitArgs| {
                    let a = a.clone();
                    app.defer_until_back(sender.base().id(), move |app| {
                        with_feature::<FormPreviewFeature, _>(app, me, |f, ide, app| {
                            f.problem_clicked(ide, app, a.tile, a.problem)
                        });
                    });
                });
            v.on_tile.set(move |app, sender, _| {
                app.defer_until_back(sender.base().id(), move |app| {
                    with_feature::<FormPreviewFeature, _>(app, me, |f, ide, app| {
                        f.expanded_changed(ide, app)
                    });
                });
            });
            v.on_back.set(move |app, sender, _| {
                app.defer_until_back(sender.base().id(), move |app| {
                    with_feature::<FormPreviewFeature, _>(app, me, |f, ide, app| {
                        f.expanded_changed(ide, app)
                    });
                });
            });
        }
        self.view = Some(view);
        self.scroll = Some(scroll);
        self.status = Some(status);
    }

    /// Shows or hides the pane.
    pub fn set_shown(&mut self, ide: &mut Ide, app: &mut App, on: bool) {
        if on {
            ide.show_page(app, PAGE);
            self.reload_options(ide, app);
        } else {
            ide.hide_page(app, PAGE);
        }
        self.shown = on;
        ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(TOGGLE)), on);
        if on {
            self.tick(ide, app, true);
        }
    }

    /// The options as the settings have them.
    fn reload_options(&mut self, ide: &mut Ide, app: &mut App) {
        let o = PreviewOptions::from_settings(|k| ide.feature_setting(k).map(str::to_string));
        self.apply_options(ide, app, o, false);
    }

    /// What the pane shows.
    pub fn options(&self) -> &PreviewOptions {
        &self.options
    }

    /// Shows `o` (and saves it with `save`).
    pub fn apply_options(&mut self, ide: &mut Ide, app: &mut App, o: PreviewOptions, save: bool) {
        if save {
            for (k, v) in o.to_settings() {
                ide.set_feature_setting(app, k, v);
            }
        }
        for (cb, choice) in &self.checks {
            let on = match choice {
                Choice::Scale(s) => o.scales.contains(s),
                Choice::Theme(t) => o.themes.contains(t),
            };
            if app[*cb].checked() != on {
                app[*cb].set_checked(on);
            }
        }
        let changed = o != self.options || self.configs.is_empty();
        self.options = o;
        if changed {
            self.rebuild_tiles(app);
        }
    }

    fn choices_changed(&mut self, ide: &mut Ide, app: &mut App) {
        let mut o = self.options.clone();
        o.scales = self
            .checks
            .iter()
            .filter_map(|(cb, c)| match c {
                Choice::Scale(s) if app[*cb].checked() => Some(*s),
                _ => None,
            })
            .collect();
        o.themes = self
            .checks
            .iter()
            .filter_map(|(cb, c)| match c {
                Choice::Theme(t) if app[*cb].checked() => Some(*t),
                _ => None,
            })
            .collect();
        self.apply_options(ide, app, o, true);
        self.tick(ide, app, true);
    }

    /// The configurations of the tiles.
    pub fn configs(&self) -> &[PreviewConfig] {
        &self.configs
    }

    /// The tiles as the view has them.
    pub fn tiles<'a>(&self, app: &'a App) -> &'a [TileView] {
        self.view
            .and_then(|v| app.get::<PreviewView>(v))
            .map_or(&[], |v| v.tiles.as_slice())
    }

    /// The tiles for the current options (pictures from the cache where
    /// there are some).
    fn rebuild_tiles(&mut self, app: &mut App) {
        self.configs = self.options.configs();
        let Some(view) = self.view else { return };
        let old: Vec<TileView> = std::mem::take(&mut app[view].tiles);
        let mut tiles = Vec::with_capacity(self.configs.len());
        for cfg in &self.configs {
            let label = cfg.label(self.designed);
            let key = (self.hash, self.project_style.clone(), cfg.key());
            let mut t = TileView {
                label: label.clone(),
                ..Default::default()
            };
            if let Some(r) = self.cache.get(&key) {
                (t.image, t.size, t.problems) = (Some(r.image.clone()), r.size, r.problems.clone());
            } else if let Some(o) = old.iter().find(|o| o.label == label && o.image.is_some()) {
                // The older picture, dimmed, until the new one is made.
                (t.image, t.size, t.problems, t.stale) =
                    (o.image.clone(), o.size, o.problems.clone(), true);
            } else {
                t.size = cfg.preset.size_for(self.designed);
            }
            tiles.push(t);
        }
        let v = &mut app[view];
        v.tiles = tiles;
        if v.expanded.is_some_and(|e| e >= v.tiles.len()) {
            v.expanded = None;
        }
        v.message = self.blank.clone().unwrap_or_else(|| {
            if self.configs.is_empty() {
                "Choose a DPI and a theme above to preview the form.".into()
            } else {
                "Open a form to preview it.".into()
            }
        });
        if self.blank.is_some() {
            v.tiles.clear();
        }
        v.ctl.invalidate();
        self.relayout(app);
        self.update_status(app);
    }

    /// The view's size for the pane's width.
    fn relayout(&mut self, app: &mut App) {
        let (Some(view), Some(sb)) = (self.view, self.scroll) else {
            return;
        };
        let width = app[sb].viewport().cx.max(120);
        let h = app[view].content_height(width);
        let b = app[view].ctl.bounds();
        if b.width() != width || b.height() != h {
            app[view].ctl.set_bounds(0, b.top, width, h);
            app.with_taken_as::<ScrollBox, _>(sb, |app, s| s.update_range(app));
        }
    }

    fn update_status(&mut self, app: &mut App) {
        let (Some(st), Some(view)) = (self.status, self.view) else {
            return;
        };
        let tiles = &app[view].tiles;
        let text = if tiles.is_empty() {
            String::new()
        } else {
            let problems: usize = tiles.iter().map(|t| t.problems.len()).sum();
            let pending = tiles
                .iter()
                .filter(|t| t.image.is_none() || t.stale)
                .count();
            let mut s = format!(
                "{} preview{}",
                tiles.len(),
                if tiles.len() == 1 { "" } else { "s" }
            );
            s += &match problems {
                0 => " \u{00B7} no problems".to_string(),
                1 => " \u{00B7} 1 problem".to_string(),
                n => format!(" \u{00B7} {n} problems"),
            };
            if pending > 0 {
                s += &format!(" \u{00B7} {pending} to update");
            }
            s
        };
        if app[st].caption() != text {
            app[st].set_caption(text);
        }
    }

    /// The designer's current text, or why there is nothing to preview.
    fn current_text(ide: &Ide, app: &mut App) -> Result<String, String> {
        let root = ide
            .design_root
            .filter(|_| !ide.form_closed)
            .ok_or("Open a form to preview it.")?;
        if crate::designer::is_data_module(app, root) {
            return Err("A data module has no window to preview.".into());
        }
        ide.with_surface(app, |app, s| s.snapshot(app))
            .ok_or_else(|| "Open a form to preview it.".to_string())
    }

    /// Follows the designer: looks at its text now and then, and makes the
    /// pictures of the tiles in view once it settled.  `now`: look and
    /// make them at once.
    fn tick(&mut self, ide: &mut Ide, app: &mut App, now: bool) {
        let t = Instant::now();
        if now || self.last_poll.is_none_or(|p| t.duration_since(p) >= POLL) {
            self.last_poll = Some(t);
            self.poll(ide, app);
        }
        let settled = now
            || self
                .changed_at
                .is_none_or(|c| t.duration_since(c) >= SETTLE);
        if settled && self.blank.is_none() {
            self.render_visible(ide, app, false);
        }
    }

    /// Looks at the designer's text.
    fn poll(&mut self, ide: &mut Ide, app: &mut App) {
        match Self::current_text(ide, app) {
            Err(why) => {
                if self.blank.as_deref() != Some(why.as_str()) {
                    self.blank = Some(why);
                    self.text.clear();
                    self.hash = 0;
                    self.rebuild_tiles(app);
                }
            }
            Ok(text) => {
                let h = pv::text_hash(&text);
                if h == self.hash && self.blank.is_none() {
                    return;
                }
                self.blank = None;
                self.text = text;
                self.hash = h;
                self.changed_at = Some(Instant::now());
                self.project_style = theme::project_style_of(ide);
                if self.renderer.is_none() {
                    self.renderer = Some(PreviewRenderer::new(&app.classes));
                }
                let r = self.renderer.as_mut().unwrap();
                r.project_style = self.project_style.clone();
                match r.designed_size(&self.text) {
                    Ok(s) => self.designed = s,
                    Err(e) => self.blank = Some(format!("The form does not load: {e}")),
                }
                // Pictures of older versions go (the tiles keep theirs).
                let keep = self.hash;
                self.cache.retain(|k, _| k.0 == keep);
                self.rebuild_tiles(app);
            }
        }
    }

    /// Makes the pictures of the tiles in view that are missing or old
    /// (`all`: of every tile), as long as the time budget lasts.
    fn render_visible(&mut self, ide: &mut Ide, app: &mut App, all: bool) {
        let (Some(view), Some(sb)) = (self.view, self.scroll) else {
            return;
        };
        let wanted: Vec<usize> = if all {
            (0..self.configs.len()).collect()
        } else {
            let pos = app[sb].position();
            let vp = app[sb].viewport();
            let area = Rect::bounds(pos.x, pos.y, vp.cx.max(1), vp.cy.max(1));
            match app[view].expanded {
                Some(e) => vec![e],
                None => app[view].tiles_in(area),
            }
        };
        let started = Instant::now();
        let mut changed = false;
        // The enlarged tile: a sharper picture, as wide as the pane.
        if let Some(e) = app[view].expanded.filter(|_| !all)
            && let Some(cfg) = self.configs.get(e).cloned()
        {
            let ppi = app.form_ppi(ide.component_id());
            let width = ccl::dpi::mul_div(app[view].ctl.width(), ppi.max(96), 96);
            let key = (
                self.hash,
                self.project_style.clone(),
                format!("{}@{width}", cfg.key()),
            );
            let have = self.cache.contains_key(&key);
            if !have
                || app[view].tiles.get(e).is_some_and(|t| {
                    t.stale || t.image.as_ref().is_none_or(|i| i.width < width.min(1200))
                })
            {
                let r = match self.cache.get(&key) {
                    Some(r) => Ok(r.clone()),
                    None => {
                        let text = self.text.clone();
                        self.renderer
                            .get_or_insert_with(|| PreviewRenderer::new(&app.classes))
                            .render_zoomed(&text, &cfg, width)
                    }
                };
                if let (Ok(r), Some(t)) = (r, app[view].tiles.get_mut(e)) {
                    (t.image, t.size, t.problems, t.stale, t.error) = (
                        Some(r.image.clone()),
                        r.size,
                        r.problems.clone(),
                        false,
                        None,
                    );
                    self.cache.insert(key, r);
                    changed = true;
                }
            }
        }
        for i in wanted {
            let Some(cfg) = self.configs.get(i).cloned() else {
                continue;
            };
            let key = (self.hash, self.project_style.clone(), cfg.key());
            if app[view].expanded == Some(i) && !all {
                continue;
            }
            let done = app[view]
                .tiles
                .get(i)
                .is_some_and(|t| (t.image.is_some() || t.error.is_some()) && !t.stale);
            if done && self.cache.contains_key(&key) {
                continue;
            }
            if !all && started.elapsed() >= BUDGET {
                break;
            }
            let r = match self.cache.get(&key) {
                Some(r) => Ok(r.clone()),
                None => {
                    if self.renderer.is_none() {
                        self.renderer = Some(PreviewRenderer::new(&app.classes));
                    }
                    let text = self.text.clone();
                    self.renderer.as_mut().unwrap().render(&text, &cfg)
                }
            };
            let Some(t) = app[view].tiles.get_mut(i) else {
                continue;
            };
            match r {
                Ok(r) => {
                    (t.image, t.size, t.problems, t.stale, t.error) = (
                        Some(r.image.clone()),
                        r.size,
                        r.problems.clone(),
                        false,
                        None,
                    );
                    self.cache.insert(key, r);
                }
                Err(e) => {
                    (t.image, t.problems, t.stale, t.error) = (None, Vec::new(), false, Some(e));
                }
            }
            changed = true;
        }
        if changed {
            app[view].ctl.invalidate();
            self.relayout(app);
            self.update_status(app);
        }
    }

    /// Makes every tile's picture now (tests, exports).
    pub fn render_all(&mut self, ide: &mut Ide, app: &mut App) {
        self.last_poll = None;
        self.poll(ide, app);
        self.changed_at = None;
        self.render_visible(ide, app, true);
    }

    fn expanded_changed(&mut self, ide: &mut Ide, app: &mut App) {
        // Back to all tiles: the tile pictures again (not the enlarged one).
        if self.view.is_some_and(|v| app[v].expanded.is_none()) {
            self.rebuild_tiles(app);
        }
        if let Some(sb) = self.scroll {
            app.with_taken_as::<ScrollBox, _>(sb, |app, s| s.scroll_to(app, 0, 0));
        }
        self.relayout(app);
        self.render_visible(ide, app, false);
    }

    /// A problem was clicked: its control selected in the designer.
    pub fn problem_clicked(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        tile: usize,
        problem: Option<usize>,
    ) {
        let Some(view) = self.view else { return };
        let Some(p) = problem.and_then(|p| {
            app[view]
                .tiles
                .get(tile)
                .and_then(|t| t.problems.get(p))
                .cloned()
        }) else {
            return;
        };
        let Some(root) = ide.design_root else { return };
        let id = app.find_component(root, &p.control).or_else(|| {
            app.get_dyn(root)
                .filter(|c| c.name() == p.control)
                .map(|_| root)
        });
        let Some(id) = id else {
            ide.set_status(app, format!("{} is no longer on the form.", p.control));
            return;
        };
        ide.show_design_page(app);
        ide.with_surface(app, |app, s| s.select_one(app, id));
        ide.refresh(app);
        ide.set_status(app, format!("{}: {}", p.kind.caption(), p.message));
    }

    /// Sizes...: the window sizes to preview at.
    fn edit_sizes(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(presets) = sizes_dialog(app, &self.options.presets) {
            let mut o = self.options.clone();
            o.presets = presets;
            self.apply_options(ide, app, o, true);
            self.tick(ide, app, true);
        }
    }
}

/// The Preview Sizes dialog: the list of window sizes (checked: shown),
/// edited with Name, Width and Height.  `None` when canceled.
pub fn sizes_dialog(app: &mut App, presets: &[SizePreset]) -> Option<Vec<SizePreset>> {
    use ccl::spin::SpinEdit;
    use ccl::stdctrls::Edit;
    let f = app.create_form::<Form>();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption("Preview Sizes");
        form.form.ctl.set_size(470, 330);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let me = f.id();
    let list = std::rc::Rc::new(std::cell::RefCell::new(presets.to_vec()));
    let note = app.create_control::<Label>(Some(me), me);
    app[note].set_caption(
        "Checked sizes are previewed. 0 \u{00D7} 0 is the size the form is designed at.",
    );
    app[note].ctl.set_bounds(12, 10, 446, 20);
    let lb = app.create_control::<CheckListBox>(Some(me), me);
    app[lb].ctl.set_bounds(12, 34, 250, 240);
    let label = |app: &mut App, text: &str, y: i32| {
        let l = app.create_control::<Label>(Some(me), me);
        app[l].set_caption(text);
        app[l].ctl.set_bounds(276, y + 3, 60, 20);
    };
    label(app, "&Name:", 34);
    label(app, "&Width:", 64);
    label(app, "&Height:", 94);
    let name = app.create_control::<Edit>(Some(me), me);
    app[name].ctl.set_bounds(340, 34, 118, 23);
    let spin = |app: &mut App, y: i32| {
        let s = app.create_control::<SpinEdit>(Some(me), me);
        app[s].set_min_value(0);
        app[s].set_max_value(10000);
        app[s].set_increment(10);
        app[s].ctl.set_bounds(340, y, 118, 23);
        s
    };
    let (w, h) = (spin(app, 64), spin(app, 94));
    let caption = |p: &SizePreset| {
        if p.is_designed() {
            format!("{} (as designed)", p.name)
        } else {
            format!("{} \u{2014} {} \u{00D7} {}", p.name, p.width, p.height)
        }
    };
    let fill = {
        let list = list.clone();
        move |app: &mut App, select: i32| {
            let l = list.borrow();
            let items: Vec<String> = l.iter().map(caption).collect();
            app[lb].set_items(items);
            for (i, p) in l.iter().enumerate() {
                app[lb].set_checked(i, p.enabled);
            }
            app[lb].set_item_index(select.min(l.len() as i32 - 1));
        }
    };
    fill(app, 0);
    let show = {
        let list = list.clone();
        move |app: &mut App| {
            let i = app[lb].item_index();
            let l = list.borrow();
            if let Some(p) = usize::try_from(i).ok().and_then(|i| l.get(i)) {
                app[name].set_text(p.name.clone());
                app[w].set_value(i64::from(p.width));
                app[h].set_value(i64::from(p.height));
            }
        }
    };
    show(app);
    {
        let show = show.clone();
        app[lb].on_selection_change.set(move |app, sender, _| {
            let show = show.clone();
            app.defer_until_back(sender.base().id(), move |app| show(app));
        });
        let list = list.clone();
        app[lb].on_click_check.set(move |app, sender, a| {
            let (i, on) = (
                a.index,
                sender
                    .downcast_ref::<CheckListBox>()
                    .is_some_and(|c| c.checked(a.index)),
            );
            let _ = app;
            if let Some(p) = list.borrow_mut().get_mut(i) {
                p.enabled = on;
            }
        });
    }
    let read = move |app: &App| SizePreset {
        name: app[name].text().trim().to_string(),
        width: app[w].value() as i32,
        height: app[h].value() as i32,
        enabled: true,
    };
    let pbar = {
        use crate::designer::ide::iconbar::{self, tool};
        iconbar::icon_bar(
            app,
            me,
            me,
            "SizePresets",
            vec![
                tool(
                    "add",
                    "plus",
                    "Add",
                    "",
                    "add a preset with this name and size",
                ),
                tool(
                    "update",
                    "pencil",
                    "Update",
                    "",
                    "change the selected preset to this name and size",
                ),
                tool(
                    "remove",
                    "trash",
                    "Remove",
                    "",
                    "remove the selected preset",
                ),
                tool(
                    "reset",
                    "rotate-ccw",
                    "Reset",
                    "",
                    "restore the default presets",
                ),
            ],
        )
    };
    pbar.place(app, Rect::bounds(336, 130, 124, 30));
    for (name, action) in [("add", 0), ("update", 1), ("remove", 2), ("reset", 3)] {
        let (list, fill) = (list.clone(), fill.clone());
        let bid = pbar.bar;
        pbar.on(app, name, move |app| {
            let (list, fill) = (list.clone(), fill.clone());
            app.defer_until_back(bid, move |app| {
                let i = app[lb].item_index();
                let mut p = read(app);
                if p.name.is_empty() {
                    p.name = format!("{} \u{00D7} {}", p.width, p.height);
                }
                let sel = {
                    let mut l = list.borrow_mut();
                    match action {
                        0 => {
                            l.push(p);
                            l.len() as i32 - 1
                        }
                        1 => {
                            if let Some(old) = usize::try_from(i).ok().and_then(|i| l.get_mut(i)) {
                                p.enabled = old.enabled;
                                *old = p;
                            }
                            i
                        }
                        2 => {
                            if let Ok(k) = usize::try_from(i)
                                && k < l.len()
                                && l.len() > 1
                            {
                                l.remove(k);
                            }
                            i.min(l.len() as i32 - 1)
                        }
                        _ => {
                            *l = pv::default_presets();
                            0
                        }
                    }
                };
                fill(app, sel);
            });
        });
    }
    let cw = app.control(me).map_or(470, |c| c.client_width());
    let ch = app.control(me).map_or(330, |c| c.client_height());
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, cw - 184),
        ("Cancel", ModalResult::Cancel, cw - 92),
    ] {
        let b = app.create_control::<Button>(Some(me), me);
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, ch - 38, 82, 26);
    }
    app.sync();
    let r = app.show_modal(me);
    let out = (r == ModalResult::Ok)
        .then(|| list.borrow().clone())
        .filter(|l| !l.is_empty());
    app.destroy(me);
    out
}
