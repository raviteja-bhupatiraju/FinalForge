//! `HelpProvider` (feature `help-provider`; WinForms' `HelpProvider`):
//! F1 help for controls.
//!
//! WinForms gives every control `HelpString`, `HelpKeyword`,
//! `HelpNavigator` and `ShowHelp` "on HelpProvider1".  CCL has a single
//! extension point per control (`ctlext::ControlExt`), so the per-control
//! settings live in the provider's `Items` collection instead, one item
//! per control (by name), and in code: [`HelpProvider::set_help_string`],
//! [`HelpProvider::set_help_keyword`], [`HelpProvider::set_show_help`].
//!
//! F1 on a control (or inside one) that has an item with `ShowHelp`:
//! `OnHelpRequested` fires; unless it is handled, a `HelpKeyword` opens
//! its topic in `HelpNamespace`, else the `HelpString` shows as a hint
//! under the control.  `HelpNamespace` is a URL (`https://x/help/` + the
//! keyword, or a URL with `{keyword}` in it), a folder of topics
//! (`<folder>/<keyword>.md`, or the keyword's own extension) or a single
//! file (opened as it is).

use std::any::Any;
use std::path::Path;

use crate::app::App;
use crate::appevents::{AppEventKind, ShortCutArgs};
use crate::collection::{Collection, CollectionItem};
use crate::component::{ClassRegistry, Component, ComponentBase, ComponentId};
use crate::event::Event;
use crate::types::*;

/// The help of one control (an item of `HelpProvider.Items`).
#[derive(Clone, Debug, PartialEq)]
pub struct HelpItem {
    /// The control, by name.
    pub control: String,
    /// `HelpString`: shown as a popup on F1.
    pub help_string: String,
    /// `HelpKeyword`: the topic in `HelpNamespace`.
    pub help_keyword: String,
    /// `ShowHelp`: whether F1 shows anything for the control.
    pub show_help: bool,
}

impl Default for HelpItem {
    fn default() -> Self {
        HelpItem {
            control: String::new(),
            help_string: String::new(),
            help_keyword: String::new(),
            show_help: true,
        }
    }
}

impl CollectionItem for HelpItem {
    fn display_name(&self) -> String {
        if self.control.is_empty() {
            "(none)".into()
        } else {
            self.control.clone()
        }
    }
}

crate::published! {
    impl HelpItem {
        Control: Str (control);
        HelpString: Str (help_string);
        HelpKeyword: Str (help_keyword);
        ShowHelp: Bool (show_help);
    }
}

/// `OnHelpRequested`: F1 asked for the help of `control` (the control with
/// the item: the focused one or a parent).  `topic` is what will be opened
/// (empty: the help string shows instead); set `handled` to do neither.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HelpRequestedArgs {
    pub control: Option<ComponentId>,
    pub help_string: String,
    pub help_keyword: String,
    pub topic: String,
    pub handled: bool,
}

/// `HelpProvider`.
#[derive(Debug)]
pub struct HelpProvider {
    pub(crate) base: ComponentBase,
    help_namespace: String,
    items: Collection<HelpItem>,
    /// The last help shown (control and help string, or the opened topic).
    last: Option<(ComponentId, String)>,
    /// `OnHelpRequested`.
    pub on_help_requested: Event<HelpRequestedArgs>,
}

impl Default for HelpProvider {
    fn default() -> Self {
        HelpProvider {
            base: ComponentBase::default(),
            help_namespace: String::new(),
            items: Collection::new(),
            last: None,
            on_help_requested: Event::new(),
        }
    }
}

impl HelpProvider {
    crate::property! {
        /// `HelpNamespace`: a URL, a folder of topics or a help file.
        help_namespace, set_help_namespace: String;
    }
    /// `Items`: the help of each control.
    pub fn items(&self) -> &Collection<HelpItem> {
        &self.items
    }
    pub fn items_mut(&mut self) -> &mut Collection<HelpItem> {
        &mut self.items
    }
    /// The last help F1 showed: the control and its help string (or the
    /// topic opened).
    pub fn last_help(&self) -> Option<(ComponentId, &str)> {
        self.last.as_ref().map(|(c, s)| (*c, s.as_str()))
    }
    fn item_named(&self, name: &str) -> Option<&HelpItem> {
        self.items
            .iter()
            .find(|i| i.control.eq_ignore_ascii_case(name))
    }
    fn item_mut(&mut self, app: &App, control: ComponentId) -> Option<&mut HelpItem> {
        let name = app.get_dyn(control)?.base().name().to_string();
        if name.is_empty() {
            return None;
        }
        let i = match self
            .items
            .iter()
            .position(|i| i.control.eq_ignore_ascii_case(&name))
        {
            Some(i) => i,
            None => self.items.push(HelpItem {
                control: name,
                ..HelpItem::default()
            }),
        };
        self.items.get_mut(i)
    }
    /// The item of `control`, if it has one.
    pub fn item_of(&self, app: &App, control: ComponentId) -> Option<&HelpItem> {
        self.item_named(app.get_dyn(control)?.base().name())
    }
    /// `HelpString` of `control` (empty when none).
    pub fn help_string(&self, app: &App, control: ComponentId) -> String {
        self.item_of(app, control)
            .map(|i| i.help_string.clone())
            .unwrap_or_default()
    }
    /// `SetHelpString`: the popup text of `control` (a named control).
    pub fn set_help_string(&mut self, app: &App, control: impl Into<ComponentId>, text: &str) {
        if let Some(i) = self.item_mut(app, control.into()) {
            i.help_string = text.to_string();
        }
    }
    /// `HelpKeyword` of `control`.
    pub fn help_keyword(&self, app: &App, control: ComponentId) -> String {
        self.item_of(app, control)
            .map(|i| i.help_keyword.clone())
            .unwrap_or_default()
    }
    /// `SetHelpKeyword`: the topic of `control` in `HelpNamespace`.
    pub fn set_help_keyword(&mut self, app: &App, control: impl Into<ComponentId>, keyword: &str) {
        if let Some(i) = self.item_mut(app, control.into()) {
            i.help_keyword = keyword.to_string();
        }
    }
    /// `SetShowHelp`: whether F1 shows help for `control`.
    pub fn set_show_help(&mut self, app: &App, control: impl Into<ComponentId>, v: bool) {
        if let Some(i) = self.item_mut(app, control.into()) {
            i.show_help = v;
        }
    }

    /// What `keyword` opens in `HelpNamespace` (empty: nothing).
    pub fn topic_for(&self, keyword: &str) -> String {
        let ns = self.help_namespace.trim();
        if ns.is_empty() {
            return String::new();
        }
        if ns.contains("{keyword}") {
            return ns.replace("{keyword}", keyword);
        }
        if keyword.is_empty() {
            return ns.to_string();
        }
        let lower = ns.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("file://")
        {
            return if ns.ends_with('/') {
                format!("{ns}{keyword}")
            } else {
                format!("{ns}#{keyword}")
            };
        }
        let p = Path::new(ns);
        if p.is_dir() {
            let file = if Path::new(keyword).extension().is_some() {
                keyword.to_string()
            } else {
                format!("{keyword}.md")
            };
            return p.join(file).to_string_lossy().into_owned();
        }
        ns.to_string()
    }

    /// F1 on `control`: shows its help (see the module).  Whether a
    /// control with help was found.
    pub fn show_help_for(&mut self, app: &mut App, control: ComponentId) -> bool {
        let mut cur = Some(control);
        let mut found = None;
        for _ in 0..crate::app::MAX_PARENT_DEPTH {
            let Some(c) = cur else { break };
            if let Some(i) = self.item_of(app, c) {
                if i.show_help && (!i.help_string.is_empty() || !i.help_keyword.is_empty()) {
                    found = Some((c, i.clone()));
                }
                break;
            }
            cur = app.control(c).and_then(|x| x.ctl().parent());
        }
        let Some((c, item)) = found else { return false };
        let topic = if item.help_keyword.is_empty() {
            String::new()
        } else {
            self.topic_for(&item.help_keyword)
        };
        let mut args = HelpRequestedArgs {
            control: Some(c),
            help_string: item.help_string.clone(),
            help_keyword: item.help_keyword.clone(),
            topic,
            handled: false,
        };
        crate::fire!(self.on_help_requested, app, self, &mut args);
        if args.handled {
            self.last = Some((
                c,
                if args.topic.is_empty() {
                    args.help_string
                } else {
                    args.topic
                },
            ));
            return true;
        }
        if !args.topic.is_empty() {
            let lower = args.topic.to_ascii_lowercase();
            if lower.starts_with("http://") || lower.starts_with("https://") {
                crate::utils::open_url(&args.topic);
            } else {
                crate::utils::open_document(&args.topic);
            }
            self.last = Some((c, args.topic));
            return true;
        }
        if args.help_string.is_empty() {
            return false;
        }
        // The popup: a hint just below the control.
        if let Some(form) = app.parent_form(c) {
            let mut pos = Point::new(0, 0);
            let mut cur = Some(c);
            while let Some(id) = cur.filter(|id| *id != form) {
                let Some(x) = app.control(id) else { break };
                let b = x.ctl().bounds();
                pos.x += b.left;
                pos.y += b.top;
                cur = x.ctl().parent();
            }
            let h = app.control(c).map_or(0, |x| x.ctl().height());
            app.hide_hint();
            app.show_hint_for(c, &args.help_string, form, Point::new(pos.x, pos.y + h));
        }
        self.last = Some((c, args.help_string));
        true
    }
}

/// Hands F1 (`Application.OnShortCut`) to a provider.
fn relay(c: &mut dyn Component, app: &mut App, kind: AppEventKind, args: &mut dyn Any) {
    if kind != AppEventKind::ShortCut {
        return;
    }
    let Some(a) = args.downcast_mut::<ShortCutArgs>() else {
        return;
    };
    if a.key != VirtualKey::F1 || !a.shift.is_empty() {
        return;
    }
    let Some(p) = c.downcast_mut::<HelpProvider>() else {
        return;
    };
    let Some(target) = app.screen.focused.or(app.screen.active_form()) else {
        return;
    };
    if p.show_help_for(app, target) {
        a.handled = true;
    }
}

crate::impl_component!(HelpProvider, class = "HelpProvider", base = base);

impl Component for HelpProvider {
    fn after_construction(&mut self, app: &mut App) {
        app.fw.listeners.push((self.base.id(), relay));
    }
}

crate::published! {
    impl HelpProvider {
        @base base;
        HelpNamespace: Str (help_namespace, set_help_namespace);
        Items: Collection { get(s) s.items.to_items(); set(s, v) s.items.set_items(v); }
        OnHelpRequested: Event (on_help_requested);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<HelpProvider>();
    crate::event::register_args_type::<HelpRequestedArgs>("ccl::helpprovider::HelpRequestedArgs");
}
