//! Accessibility and language of the IDE itself: the wiring of
//! `crate::a11y` (names, UI size, motion, announcements, high contrast) and
//! `crate::l10n` (language, translation walk) to the settings, Tools >
//! Options > Accessibility and Language and the command palette.
//!
//! Settings (`feature.<key>=<value>`): `l10n.language` (`en`, `system`, a
//! language code), `a11y.scale` (a percentage; empty follows the OS's text
//! size), `a11y.motion` (`system`, `reduce`, `full`), `a11y.announce`.
//! `FINAL_FORGE_LANG` overrides the language for one run.
//!
//! The language and size apply when Options is accepted (no restart); the
//! walk that translates and names controls runs again when a dialog opens,
//! when the active form changes and on idle, so pages and dialogs made
//! later get the same treatment.

use std::time::{Duration, Instant};

use super::*;
use crate::a11y::{self, Motion, scale};
use crate::l10n;
use ccl::stdctrls::{CheckBox, ComboBox};

pub const LARGER: &str = "A11y.UiLarger";
pub const SMALLER: &str = "A11y.UiSmaller";
pub const RESET: &str = "A11y.UiReset";
pub const AUDIT: &str = "A11y.AuditIde";
pub const UNTRANSLATED: &str = "L10n.Untranslated";
pub const PSEUDO: &str = "L10n.TogglePseudo";

pub const SET_SCALE: &str = "a11y.scale";
pub const SET_MOTION: &str = "a11y.motion";
pub const SET_ANNOUNCE: &str = "a11y.announce";

/// Texts the pseudo-locale check leaves alone: they are names, versions and
/// paths, which no translation touches.
pub const PSEUDO_ALLOW: &[&str] = &[
    ".rs",
    ".toml",
    ".rfm",
    ".md",
    ".sql",
    ".db",
    "rust-analyzer",
    "Cargo",
    "UTF-8",
];

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(LARGER, "Accessibility: Increase UI Size"),
    CommandSpec::new(SMALLER, "Accessibility: Decrease UI Size"),
    CommandSpec::new(
        RESET,
        "Accessibility: Reset UI Size (follow the system text size)",
    ),
    CommandSpec::new(AUDIT, "Accessibility: Check the IDE's Controls Have Names"),
    CommandSpec::new(UNTRANSLATED, "Localization: List Untranslated Strings"),
    CommandSpec::new(PSEUDO, "Localization: Switch Pseudo-locale On or Off"),
];

/// The page ids of every feature (tests open each).
impl Ide {
    pub fn page_ids(&self) -> Vec<&'static str> {
        self.features
            .slots
            .iter()
            .flatten()
            .flat_map(|f| f.pages().into_iter().map(|p| p.id))
            .collect()
    }
}

#[derive(Default)]
pub struct AccessFeature {
    hooked: bool,
    seen: usize,
    last: Option<Instant>,
    catalogs_loaded: bool,
    settings_catalogs_loaded: bool,
    /// FEATB-20: after a command or event captions change: walk at the fast pace until then.
    dirty_until: Option<Instant>,
}

/// Translates, names and sizes whatever exists now.
pub fn refresh(app: &mut App) {
    if l10n::translate_all(app) > 0 {
        scale::relayout_measured_pages(app);
    }
    a11y::audit::name_controls(app);
    scale::refresh(app);
}

impl AccessFeature {
    /// Reads the settings and brings the IDE in line with them.
    fn apply_settings(&mut self, ide: &mut Ide, app: &mut App) {
        if !self.catalogs_loaded {
            self.catalogs_loaded = true;
            for d in l10n::user_dirs(None) {
                l10n::load_dir(&d);
            }
        }
        // FEATB-19: the settings folder's `locale/` once the settings file is attached.
        if !self.settings_catalogs_loaded
            && let Some(dir) = ide
                .settings_file
                .as_ref()
                .and_then(|f| f.parent())
                .map(|p| p.join("locale"))
        {
            self.settings_catalogs_loaded = true;
            l10n::load_dir(&dir);
        }
        let setting = std::env::var("FINAL_FORGE_LANG")
            .ok()
            .or_else(|| ide.feature_setting(l10n::SETTING).map(str::to_string))
            .unwrap_or_default();
        let code = l10n::resolve_setting(&setting, &ccl::i18n::os_ui_culture());
        if code != l10n::current() {
            l10n::set_language(app, &code);
            let name = l10n::languages()
                .into_iter()
                .find(|(c, _)| *c == code)
                .map(|(_, n)| n)
                .unwrap_or(code.clone());
            ide.set_status(app, l10n::tr_args("Language: {name}", &[("name", name)]));
        }
        Motion::parse(ide.feature_setting(SET_MOTION).unwrap_or("")).apply();
        a11y::set_announcing(ide.feature_setting(SET_ANNOUNCE) != Some("false"));
        let pct = scale::effective_percent(ide.feature_setting(SET_SCALE).unwrap_or(""), app);
        if pct != scale::current() {
            scale::set_current(pct);
            scale::apply(app, pct);
        }
        refresh(app);
        // The IDE's own form is taken out while its commands run: size and translate it once it is back.
        // A new style or size changes how everything paints: all controls repaint.
        let me = ide.component_id();
        app.defer_until_back(me, |app| {
            refresh(app);
            scale::repaint_all(app);
        });
    }

    fn step_scale(&mut self, ide: &mut Ide, app: &mut App, dir: i32) {
        let now = scale::current();
        let next = if dir > 0 {
            scale::CHOICES.iter().copied().find(|c| *c > now)
        } else {
            scale::CHOICES.iter().rev().copied().find(|c| *c < now)
        };
        let Some(next) = next else {
            ide.set_status(
                app,
                if dir > 0 {
                    "The UI is at its largest size."
                } else {
                    "The UI is at its smallest size."
                },
            );
            return;
        };
        ide.set_feature_setting(app, SET_SCALE, next.to_string());
        self.apply_settings(ide, app);
        ide.set_status(
            app,
            l10n::tr_args("UI size {n}%.", &[("n", next.to_string())]),
        );
    }

    fn audit(&mut self, ide: &mut Ide, app: &mut App) {
        let report = a11y::audit::name_controls(app);
        let unnamed = a11y::audit::unnamed(app);
        ide.clear_messages(app);
        ide.add_message(app, format!("IDE accessibility: {} control(s) named, {} with a guessed name, {} without a name.", report.named, report.weak.len(), unnamed.len()), None);
        for f in report.weak.iter().take(200) {
            ide.add_message(app, format!("  guessed name: {}", f.what), None);
        }
        for f in &unnamed {
            ide.add_message(app, format!("  no name: {}", f.what), None);
        }
        ide.show_bottom_page(app, ide.messages_page);
        ide.set_status(
            app,
            format!("IDE accessibility check: {} without a name.", unnamed.len()),
        );
    }

    fn untranslated(&mut self, ide: &mut Ide, app: &mut App) {
        let code = l10n::current();
        ide.clear_messages(app);
        if code == "en" {
            ide.add_message(app, "English is the source language: every string is already in it. Choose a language in Tools > Options > Accessibility and Language.".into(), None);
        } else if code.starts_with("pseudo") {
            ide.add_message(app, "The pseudo-locale marks every translated string with [ ] and accents: text still plain English was not routed through the translation. Shown now and still English:".into(), None);
            for m in l10n::untranslated_visible(app, PSEUDO_ALLOW) {
                ide.add_message(app, format!("  {m}"), None);
            }
        } else {
            let known = l10n::live_strings(app);
            let miss = l10n::missing(&code, &known);
            ide.add_message(app, format!("{code}: {} of {} strings on screen have no translation (final-forge --l10n missing {code} lists the sources' too):", miss.len(), known.len()), None);
            for m in miss {
                ide.add_message(app, format!("  {m}"), None);
            }
        }
        ide.show_bottom_page(app, ide.messages_page);
    }
}

impl IdeFeature for AccessFeature {
    fn id(&self) -> &'static str {
        "access"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(AccessOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        if !self.hooked {
            self.hooked = true;
            // A dialog about to open, another form in front: translate and name its controls first.
            app.events.on_modal_begin.add(|app, _| refresh(app));
            app.events.on_active_form_change.add(|app, _| refresh(app));
        }
        self.apply_settings(ide, app);
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let n = app.registry.len();
        let busy = l10n::current() != "en" || scale::current() != 100;
        // Quick while controls come and go or something just happened; a slow tick otherwise.
        let quick = n != self.seen || self.dirty_until.is_some_and(|t| Instant::now() < t);
        let wait = if quick {
            Duration::from_millis(400)
        } else {
            Duration::from_secs(3)
        };
        let due = self.last.is_none_or(|t| t.elapsed() >= wait);
        if (n != self.seen || busy) && due {
            // New controls: a command that made them painted while the IDE's form was out (its font unknown), so all repaint.
            let grew = n != self.seen && scale::current() != 100;
            self.seen = n;
            self.last = Some(Instant::now());
            if l10n::translate_all(app) > 0 {
                scale::relayout_measured_pages(app);
            }
            a11y::audit::name_controls(app);
            // The sizes follow the font down the tree to the IDE's own form, which is taken out while its idle runs.
            let me = ide.component_id();
            app.defer_until_back(me, move |app| {
                scale::refresh(app);
                if grew {
                    scale::repaint_all(app);
                }
            });
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        self.dirty_until = Some(Instant::now() + Duration::from_secs(2));
        if matches!(
            ev,
            IdeEvent::SettingsChanged | IdeEvent::SettingsFileAttached
        ) {
            self.apply_settings(ide, app);
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        self.dirty_until = Some(Instant::now() + Duration::from_secs(2));
        match cmd {
            LARGER => self.step_scale(ide, app, 1),
            SMALLER => self.step_scale(ide, app, -1),
            RESET => {
                ide.set_feature_setting(app, SET_SCALE, "");
                self.apply_settings(ide, app);
                ide.set_status(app, "UI size follows the system text size.");
            }
            AUDIT => self.audit(ide, app),
            UNTRANSLATED => self.untranslated(ide, app),
            PSEUDO => {
                let on = l10n::current().starts_with("pseudo");
                ide.set_feature_setting(app, l10n::SETTING, if on { "en" } else { "pseudo" });
                self.apply_settings(ide, app);
            }
            _ => {}
        }
    }
}

/// Tools > Options > Accessibility and Language.
#[derive(Default)]
struct AccessOptions {
    language: Option<Handle<ComboBox>>,
    codes: Vec<String>,
    scale: Option<Handle<ComboBox>>,
    motion: Option<Handle<ComboBox>>,
    announce: Option<Handle<CheckBox>>,
}

const MOTIONS: [(&str, &str); 3] = [
    ("system", "Follow the system"),
    ("reduce", "Reduce motion"),
    ("full", "Full motion"),
];

impl OptionsPage for AccessOptions {
    fn caption(&self) -> &str {
        "Accessibility and Language"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.group(app, "Language");
        let mut names = vec!["System language".to_string()];
        self.codes = vec!["system".to_string()];
        for (code, name) in l10n::languages() {
            names.push(if code == "en" || name == code {
                name
            } else {
                format!("{name} ({code})")
            });
            self.codes.push(code);
        }
        let cur = values.get(l10n::SETTING).unwrap_or("en");
        let at = self
            .codes
            .iter()
            .position(|c| c == cur)
            .unwrap_or_else(|| self.codes.iter().position(|c| c == "en").unwrap_or(0));
        self.language = Some(page.combo(app, "Language:", names, at as i32, Width::Fixed(300)));
        page.note(app, "Applies as soon as you accept the dialog. The pseudo-locales show accented, longer text (and a mirrored layout) to find clipped or untranslated strings.");
        page.group(app, "Size and motion");
        let sizes: Vec<String> = std::iter::once("Follow the system text size".to_string())
            .chain(scale::CHOICES.iter().map(|p| format!("{p}%")))
            .collect();
        let cur_scale = values.get(SET_SCALE).and_then(|v| v.parse::<i32>().ok());
        let sat = cur_scale
            .and_then(|p| scale::CHOICES.iter().position(|c| *c == p))
            .map_or(0, |i| i + 1);
        self.scale = Some(page.combo(app, "UI size:", sizes, sat as i32, Width::Fixed(300)));
        let motions: Vec<String> = MOTIONS.iter().map(|(_, n)| n.to_string()).collect();
        let mat = MOTIONS
            .iter()
            .position(|(k, _)| Some(*k) == values.get(SET_MOTION))
            .unwrap_or(0);
        self.motion = Some(page.combo(app, "Motion:", motions, mat as i32, Width::Fixed(300)));
        self.announce = Some(page.check(
            app,
            "Announce status messages to screen readers",
            values.get(SET_ANNOUNCE) != Some("false"),
        ));
        page.note(app, "High contrast: View > Theme offers high contrast light and dark themes; the system's own high contrast mode is followed automatically.");
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.language {
            let i = app[c].item_index();
            if let Some(code) = usize::try_from(i).ok().and_then(|i| self.codes.get(i)) {
                values.set(l10n::SETTING, code.clone());
            }
        }
        if let Some(c) = self.scale {
            let i = app[c].item_index();
            let v = usize::try_from(i)
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| scale::CHOICES.get(i))
                .map(|p| p.to_string())
                .unwrap_or_default();
            values.set(SET_SCALE, v);
        }
        if let Some(c) = self.motion {
            let i = usize::try_from(app[c].item_index()).unwrap_or(0);
            values.set(SET_MOTION, MOTIONS.get(i).map_or("system", |m| m.0));
        }
        if let Some(c) = self.announce {
            values.set(
                SET_ANNOUNCE,
                if app[c].checked() { "true" } else { "false" },
            );
        }
    }
}
