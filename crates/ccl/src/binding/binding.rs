//! `Binding`: a control property kept in step with a property of an
//! object (WinForms `Binding` / `Control.DataBindings`, WPF `Binding`,
//! Delphi LiveBindings' `TLinkControlToProperty`).

use std::rc::Rc;

use super::convert::{Converter, coerce, find_converter, format_value};
use super::list::{ObjectList, SingleObject};
use super::observable::{Observable, Shared};
use super::source::BindingSource;
use super::template::{self, Segment};
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Handle};
use crate::ctlext::ValidatingArgs;
use crate::event::Event;
use crate::reflect::{PropError, PropKind, Value};

crate::ccl_enum! {
    /// `TBindingMode` (WPF `BindingMode`): which way values flow.
    #[derive(Default)]
    pub enum BindingMode {
        /// Both ways: the object's changes show, the user's edits are
        /// written back (the default).
        #[default]
        TwoWay => "bmTwoWay",
        /// The object's changes show; edits stay in the control.
        OneWay => "bmOneWay",
        /// Shown once, when the binding starts (or its object changes).
        OneTime => "bmOneTime",
        /// Only the control's value is written to the object.
        OneWayToSource => "bmOneWayToSource",
    }
}

crate::ccl_enum! {
    /// `TUpdateSourceTrigger` (WinForms `DataSourceUpdateMode`, WPF
    /// `UpdateSourceTrigger`): when an edit is written back.
    #[derive(Default)]
    pub enum UpdateSourceTrigger {
        /// When the control is validated (it loses focus, or
        /// `ValidateChildren`); a value that does not convert cancels the
        /// validation, so focus stays (WinForms' default).
        #[default]
        OnValidation => "ustOnValidation",
        /// On every change (each key typed).
        PropertyChanged => "ustPropertyChanged",
        /// When the control loses focus, without validation.
        LostFocus => "ustLostFocus",
        /// Only by [`Binding::update_source`] (`UpdateSource`).
        Explicit => "ustExplicit",
    }
}

/// `ConvertEventArgs` of `OnFormat` (object to control) and `OnParse`
/// (control to object): change `value` to convert it yourself.
#[derive(Clone, Debug, PartialEq)]
pub struct ConvertArgs {
    pub value: Value,
}

impl Default for ConvertArgs {
    fn default() -> Self {
        ConvertArgs { value: Value::Nil }
    }
}

/// `BindingCompleteEventArgs`: a value went to the control
/// (`to_source = false`) or to the object; `error` says why it failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BindingCompleteArgs {
    pub to_source: bool,
    pub error: Option<String>,
}

/// `Binding`: `Target.TargetProperty` follows `Source.SourcePath`.
/// `Target` is any component and `TargetProperty` any of its published
/// value properties (`Text`, `Caption`, `Checked`, `Position`, `Value`,
/// `Selected`, `Picture`, `Enabled`, `Font.Size`...): every control is
/// bindable, no data-aware variant needed.  `Source` is a
/// [`BindingSource`] (its current item), a `DataSource` or a dataset
/// (feature `db`: `SourcePath` is a field of the current record), any
/// component (another control's property), or an object set in code
/// ([`Binding::set_source_object`]).  `SourcePath` may be a template of
/// several values, shown one-way: `{FirstName} {LastName}`, `{Price:N2} x
/// {Qty}` (see [`super::template`]).  Streams in `.rfm` like any
/// component:
///
/// ```text
/// object Binding1: Binding
///   Source = PeopleSource
///   SourcePath = 'Age'
///   Target = AgeEdit
///   TargetProperty = 'Text'
///   FormatString = '{0:N0}'
/// end
/// ```
///
/// Bindings run when what they watch changes (see [`super::notify`]), not
/// on every idle cycle.
pub struct Binding {
    pub(crate) base: ComponentBase,
    source: Option<ComponentId>,
    source_path: String,
    target: Option<ComponentId>,
    target_property: String,
    /// `Mode`.
    pub mode: BindingMode,
    /// `UpdateSourceTrigger`.
    pub update_source_trigger: UpdateSourceTrigger,
    converter_name: String,
    /// `ConverterParameter`: handed to the converter.
    pub converter_parameter: String,
    converter: Option<Rc<dyn Converter>>,
    /// `FormatString`: `{0:N2}`, `#,##0.00`, `Hello %s` (see
    /// [`format_value`]); only when the target property is text.
    pub format_string: String,
    /// `FallbackValue`: shown when the source has no value (no current
    /// item, no such property).
    pub fallback_value: String,
    /// `NullValue` (WPF `TargetNullValue`): shown for an empty source
    /// value; written back as empty.
    pub null_value: String,
    /// `ValidationRules` (feature `validation`): DataAnnotations-style
    /// rules the value must pass before it is written (`required; range(0,
    /// 120)`; see `ccl::validation::rules`).  Ignored without the feature.
    pub validation_rules: String,
    /// `AutoPost` (dataset sources): the record is posted after each value
    /// written to it (else it stays in `Edit` until the dataset moves or
    /// posts).
    pub auto_post: bool,
    object: Option<Rc<dyn ObjectList>>,
    /// `SourcePath` parsed as a template (`None`: a single path).
    template: Option<Result<Vec<Segment>, String>>,
    /// The source's stamp when the binding last ran.
    stamp: u64,
    // ---- state ----
    last_source: Option<Option<Value>>,
    last_target: Option<Value>,
    /// The source the binding last read from (a new one is shown again,
    /// also for `bmOneTime`).
    last_from: Option<(Option<ComponentId>, usize)>,
    error: Option<String>,
    /// `OnFormat`: the value about to be shown.
    pub on_format: Event<ConvertArgs>,
    /// `OnParse`: the control's value about to be written to the object.
    pub on_parse: Event<ConvertArgs>,
    /// `OnBindingComplete`: a transfer finished (or failed).
    pub on_binding_complete: Event<BindingCompleteArgs>,
}

impl Default for Binding {
    fn default() -> Self {
        // Edits are written back during validation of the control.
        crate::ctlext::add_validator(validate_bindings);
        Binding {
            base: ComponentBase::default(),
            source: None,
            source_path: String::new(),
            target: None,
            target_property: String::new(),
            mode: BindingMode::TwoWay,
            update_source_trigger: UpdateSourceTrigger::OnValidation,
            converter_name: String::new(),
            converter_parameter: String::new(),
            converter: None,
            format_string: String::new(),
            fallback_value: String::new(),
            null_value: String::new(),
            validation_rules: String::new(),
            auto_post: false,
            object: None,
            template: None,
            stamp: 0,
            last_source: None,
            last_target: None,
            last_from: None,
            error: None,
            on_format: Event::new(),
            on_parse: Event::new(),
            on_binding_complete: Event::new(),
        }
    }
}

impl std::fmt::Debug for Binding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Binding")
            .field("name", &self.base.name)
            .field("source", &self.source)
            .field("source_path", &self.source_path)
            .field("target", &self.target)
            .field("target_property", &self.target_property)
            .field("mode", &self.mode)
            .finish()
    }
}

crate::impl_component!(Binding, class = "Binding", base = base);

impl Binding {
    pub fn source(&self) -> Option<ComponentId> {
        self.source
    }
    /// `Source`: a `BindingSource`, or any component.
    pub fn set_source(&mut self, s: Option<ComponentId>) {
        self.source = s;
        super::notify::links_changed();
        self.restart();
    }
    pub fn source_path(&self) -> &str {
        &self.source_path
    }
    /// `SourcePath` (WinForms `DataMember`): a property path of the source
    /// object (`Name`, `Address.City`).
    pub fn set_source_path(&mut self, p: impl Into<String>) {
        self.source_path = p.into();
        self.template =
            template::is_template(&self.source_path).then(|| template::parse(&self.source_path));
        self.restart();
    }
    /// Whether `SourcePath` is a template (shown one-way).
    pub fn is_template(&self) -> bool {
        self.template.is_some()
    }
    pub fn target(&self) -> Option<ComponentId> {
        self.target
    }
    /// `Target`: the control (or component) shown.
    pub fn set_target(&mut self, t: Option<ComponentId>) {
        self.target = t;
        super::notify::links_changed();
        self.restart();
    }
    pub fn target_property(&self) -> &str {
        &self.target_property
    }
    /// `TargetProperty` (WinForms `PropertyName`): `Text`, `Checked`,
    /// `Enabled`, `Position`, ...
    pub fn set_target_property(&mut self, p: impl Into<String>) {
        self.target_property = p.into();
        self.restart();
    }
    /// `Converter`, by registered name (see
    /// [`register_converter`](super::register_converter)).
    pub fn converter_name(&self) -> &str {
        &self.converter_name
    }
    pub fn set_converter_name(&mut self, n: impl Into<String>) {
        self.converter_name = n.into();
        self.converter = None;
        self.restart();
    }
    /// A converter of this binding only (in code).
    pub fn set_converter(&mut self, c: Option<Rc<dyn Converter>>) {
        self.converter = c;
        self.restart();
    }
    /// An object as the source, in code (no `BindingSource`).
    pub fn set_source_object<T: Observable>(&mut self, obj: Shared<T>) {
        self.object = Some(Rc::new(SingleObject::new(obj)));
        super::notify::links_changed();
        self.restart();
    }
    /// Any list's first item as the source (in code).
    pub fn set_source_list(&mut self, list: Option<Rc<dyn ObjectList>>) {
        self.object = list;
        super::notify::links_changed();
        self.restart();
    }
    /// Why the last transfer failed (a value that did not convert, or that
    /// the object rejected); `None` after a good one.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    /// `ReadValue`: show the source's value again on the next cycle.
    pub fn restart(&mut self) {
        super::notify::links_changed();
        self.last_source = None;
        self.last_target = None;
        self.last_from = None;
    }

    fn the_converter(&mut self) -> Option<Rc<dyn Converter>> {
        if self.converter.is_none() && !self.converter_name.is_empty() {
            self.converter = find_converter(&self.converter_name);
        }
        self.converter.clone()
    }

    /// Where the source's values come from now.
    fn item(&self, app: &mut App) -> Item {
        if let Some(o) = &self.object {
            return Item::Object(o.clone());
        }
        let Some(src) = self.source else {
            return Item::None;
        };
        // Read without touching (a binding's own reads must not make it
        // run again); a list that changed is followed first.
        if let Some(bs) = app.get::<BindingSource>(src) {
            if bs.needs_check()
                && let Some(bs) = app.get_mut::<BindingSource>(src)
            {
                bs.check();
            }
            let bs = app.get::<BindingSource>(src).expect("checked above");
            return match bs.current_index() {
                Some(i) => Item::Listed(src, i),
                None => Item::Empty(src),
            };
        }
        #[cfg(feature = "db")]
        if super::fields::is_data_source(app, src) {
            return match super::fields::data_set_of(app, src) {
                Some(ds) => Item::Record(src, ds),
                None => Item::Empty(src),
            };
        }
        Item::Component(src)
    }

    /// Property (or field) `path` of the source's current item; `display`:
    /// a dataset field as shown (its `DisplayFormat`).
    #[cfg_attr(not(feature = "db"), allow(unused_variables))]
    fn read_path(app: &mut App, item: &Item, path: &str, display: bool) -> Option<Value> {
        match item {
            Item::None | Item::Empty(_) => None,
            Item::Object(o) => o.get(0, path),
            Item::Listed(src, _) => app.get::<BindingSource>(*src)?.current_value(path),
            #[cfg(feature = "db")]
            Item::Record(_, ds) if display => {
                super::fields::display(app, *ds, path).map(Value::Str)
            }
            #[cfg(feature = "db")]
            Item::Record(_, ds) => super::fields::current(app, *ds, path),
            Item::Component(src) => app.get_dyn(*src)?.get_path(path),
        }
    }

    /// Whether a dataset field shows as text with its `DisplayFormat`: for
    /// a text target without a format string of its own, when nothing is
    /// written back (an edited value is the field's plain text).
    fn shows_display_text(&self, app: &App) -> bool {
        self.format_string.is_empty()
            && matches!(self.mode, BindingMode::OneWay | BindingMode::OneTime)
            && self.target_kind(app) == Some(PropKind::Str)
    }

    /// What the source shows now, and from which object.
    fn read_source(&self, app: &mut App) -> (Option<Value>, (Option<ComponentId>, usize)) {
        let item = self.item(app);
        let from = match &item {
            Item::None | Item::Object(_) => (None, 0),
            Item::Listed(src, i) => (Some(*src), *i),
            Item::Empty(src) | Item::Component(src) => (Some(*src), usize::MAX),
            #[cfg(feature = "db")]
            Item::Record(src, ds) => (
                Some(*src),
                crate::db::data_set(app, *ds)
                    .filter(|c| c.active() && !c.is_empty())
                    .map_or(usize::MAX, |c| c.rec_no()),
            ),
        };
        if let Some(t) = &self.template {
            let Ok(segments) = t else { return (None, from) };
            let has_item = match &item {
                Item::None | Item::Empty(_) => false,
                #[cfg(feature = "db")]
                Item::Record(_, ds) => crate::db::data_set(app, *ds)
                    .is_some_and(|c| c.active() && (c.modified() || !c.is_empty())),
                _ => true,
            };
            if !has_item {
                return (None, from);
            }
            let text = template::render(segments, |p| {
                // A field without a format of its own shows as the dataset shows it.
                let formatted = segments.iter().any(|s| matches!(s, Segment::Value { path, format } if path == p && !format.is_empty()));
                Self::read_path(app, &item, p, !formatted)
            });
            return (Some(Value::Str(text)), from);
        }
        if self.source_path.is_empty() {
            return (None, from);
        }
        let display = item.is_record() && self.shows_display_text(app);
        (
            Self::read_path(app, &item, &self.source_path, display),
            from,
        )
    }

    /// A cheap summary of the source's state: when it moves, the binding
    /// runs (see [`super::notify`]).  Plain components report their changes
    /// by being touched (and their `binding_stamp`).
    fn source_stamp(&self, app: &App) -> u64 {
        if let Some(o) = &self.object {
            return o.version();
        }
        let Some(src) = self.source else { return 0 };
        if let Some(bs) = app.get::<BindingSource>(src) {
            return bs
                .version()
                .wrapping_mul(0x9E37_79B9)
                .wrapping_add(bs.data_source().map_or(0, |l| l.version()));
        }
        #[cfg(feature = "db")]
        if super::fields::is_data_source(app, src) {
            let ds = super::fields::data_set_of(app, src);
            return super::fields::stamp(app, ds) ^ ds.map_or(0, |d| d.to_bits().rotate_left(17));
        }
        app.get_dyn(src).map_or(0, |c| c.binding_stamp())
    }

    /// The dataset of a `DataSource` or dataset source.
    #[cfg(feature = "db")]
    fn source_data_set(&self, app: &App) -> Option<ComponentId> {
        let src = self.source.filter(|_| self.object.is_none())?;
        super::fields::data_set_of(app, src)
    }

    /// The kind of the source property (to convert edits back).
    fn source_kind(&self, app: &App) -> Option<PropKind> {
        let first = self.source_path.split('.').next().unwrap_or("");
        let props = if let Some(o) = &self.object {
            o.item_props()
        } else {
            let src = self.source?;
            #[cfg(feature = "db")]
            if super::fields::is_data_source(app, src) {
                let ds = super::fields::data_set_of(app, src)?;
                return super::fields::field_kind(app, ds, &self.source_path)
                    .map(super::fields::kind_of);
            }
            match app.get::<BindingSource>(src) {
                Some(bs) => bs.data_source()?.item_props(),
                None => {
                    return app
                        .get_dyn(src)?
                        .prop_info(&self.source_path)
                        .map(|p| p.kind);
                }
            }
        };
        if self.source_path.contains('.') {
            return None;
        }
        props
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(first))
            .map(|p| p.kind)
    }

    fn write_source(&self, app: &mut App, value: Value) -> Result<(), String> {
        if self.template.is_some() {
            return Err("a template is shown one-way".into());
        }
        #[cfg(feature = "validation")]
        if !self.validation_rules.trim().is_empty() {
            let rules = crate::validation::parse_rules(&self.validation_rules)?;
            let prop = self.source_path.rsplit('.').next().unwrap_or("");
            crate::validation::check_all(
                &rules,
                if prop.is_empty() { "The value" } else { prop },
                None,
                &value,
            )?;
        }
        if let Some(o) = &self.object {
            o.validate(0, &self.source_path, &value)?;
            return o
                .set(0, &self.source_path, value)
                .map_err(|e| e.to_string());
        }
        let src = self.source.ok_or("the binding has no source")?;
        if let Some(bs) = app.get_mut::<BindingSource>(src) {
            return bs
                .set_current_value(&self.source_path, value)
                .map_err(|e| e.to_string());
        }
        #[cfg(feature = "db")]
        if super::fields::is_data_source(app, src) {
            let ds =
                super::fields::data_set_of(app, src).ok_or("the data source has no dataset")?;
            return super::fields::write(app, src, ds, &self.source_path, &value, self.auto_post);
        }
        if app
            .get_dyn(src)
            .ok_or("the source is not available")?
            .get_path(&self.source_path)
            .as_ref()
            == Some(&value)
        {
            return Ok(());
        }
        let c = app.get_dyn_mut(src).ok_or("the source is not available")?;
        c.set_path(&self.source_path, value)
            .map_err(|e: PropError| e.to_string())
    }

    fn read_target(&self, app: &App) -> Option<Value> {
        app.get_dyn(self.target?)?.get_path(&self.target_property)
    }
    fn target_kind(&self, app: &App) -> Option<PropKind> {
        app.get_dyn(self.target?)?
            .prop_info(&self.target_property)
            .map(|p| p.kind)
    }

    /// The source value as the target shows it: fallback, null value,
    /// converter, `OnFormat`, format string, then the target's kind.
    fn convert_to_target(&mut self, app: &mut App, v: Option<Value>) -> Result<Value, String> {
        let kind = self.target_kind(app).ok_or_else(|| {
            format!(
                "'{}' has no property '{}'",
                self.target.map(|t| app.debug_name(t)).unwrap_or_default(),
                self.target_property
            )
        })?;
        let Some(v) = v else {
            return coerce(&Value::Str(self.fallback_value.clone()), kind);
        };
        if (v.is_nil() || matches!(&v, Value::Str(s) if s.is_empty()))
            && !self.null_value.is_empty()
        {
            return coerce(&Value::Str(self.null_value.clone()), kind);
        }
        let mut v = match self.the_converter() {
            Some(c) => c.convert(&v, &self.converter_parameter)?,
            None => v,
        };
        if self.on_format.is_assigned() {
            let mut a = ConvertArgs { value: v };
            crate::fire!(self.on_format, app, self, &mut a);
            v = a.value;
        }
        if kind == PropKind::Str && !self.format_string.is_empty() {
            v = Value::Str(format_value(&self.format_string, &v));
        }
        coerce(&v, kind)
    }

    /// The target value as the source takes it.
    fn convert_to_source(&mut self, app: &mut App, t: Value) -> Result<Value, String> {
        let mut v = t;
        if !self.null_value.is_empty() && v.to_text() == self.null_value {
            v = Value::Str(String::new());
        }
        if self.on_parse.is_assigned() {
            let mut a = ConvertArgs { value: v };
            crate::fire!(self.on_parse, app, self, &mut a);
            v = a.value;
        }
        if let Some(c) = self.the_converter() {
            v = c.convert_back(&v, &self.converter_parameter)?;
        }
        // A dataset parses text itself (`NULL` for empty, `OnFieldSetText`).
        #[cfg(feature = "db")]
        if matches!(v, Value::Str(_)) && self.source_data_set(app).is_some() {
            return Ok(v);
        }
        match self.source_kind(app) {
            Some(k) => coerce(&v, k),
            None => Ok(v),
        }
    }

    fn complete(&mut self, app: &mut App, to_source: bool, error: Option<String>) {
        self.error = error.clone();
        if self.on_binding_complete.is_assigned() {
            let mut a = BindingCompleteArgs { to_source, error };
            crate::fire!(self.on_binding_complete, app, self, &mut a);
        }
    }

    /// `WriteValue` / `UpdateSource`: writes the control's value to the
    /// object now.  The error, if it did not take it.
    pub fn update_source(&mut self, app: &mut App) -> Result<(), String> {
        if !matches!(self.mode, BindingMode::TwoWay | BindingMode::OneWayToSource)
            || self.template.is_some()
        {
            return Ok(());
        }
        let Some(t) = self.read_target(app) else {
            return Ok(());
        };
        // A read-only dataset or field takes nothing: the record's value is
        // shown again (as a data-aware control does) and focus may move.
        #[cfg(feature = "db")]
        if let Some(ds) = self.source_data_set(app)
            && !super::fields::writable(app, ds, &self.source_path)
        {
            let why = if crate::db::data_set(app, ds).is_some_and(|c| c.active()) {
                format!("{} cannot be changed", self.source_path)
            } else {
                "the dataset is not open".to_string()
            };
            self.update_target(app);
            self.complete(app, true, Some(why));
            return Ok(());
        }
        let r = self
            .convert_to_source(app, t.clone())
            .and_then(|v| self.write_source(app, v));
        self.last_target = Some(t);
        match &r {
            Ok(()) => {
                // Shown again in the source's form (`007` becomes `7`),
                // except while the user types.
                if self.update_source_trigger == UpdateSourceTrigger::PropertyChanged {
                    let (now, _) = self.read_source(app);
                    self.last_source = Some(now);
                } else {
                    self.last_source = None;
                }
                self.complete(app, true, None);
            }
            Err(e) => self.complete(app, true, Some(e.clone())),
        }
        r
    }

    /// `ReadValue`: shows the source's value now.
    pub fn update_target(&mut self, app: &mut App) {
        let (v, from) = self.read_source(app);
        self.last_from = Some(from);
        self.last_source = Some(v.clone());
        let Some(target) = self.target else { return };
        match self.convert_to_target(app, v) {
            Ok(shown) => {
                // Set only when it differs: a write touches the target.
                let r = if self.read_target(app).as_ref() == Some(&shown) {
                    Some(Ok(()))
                } else {
                    app.get_dyn_mut(target)
                        .map(|c| c.set_path(&self.target_property, shown))
                };
                match r {
                    Some(Ok(())) => {
                        self.last_target = self.read_target(app);
                        self.complete(app, false, None);
                    }
                    Some(Err(e)) => {
                        self.last_target = self.read_target(app);
                        self.complete(app, false, Some(e.to_string()));
                    }
                    None => {}
                }
            }
            Err(e) => {
                // What the control shows now is not an edit of the user's:
                // the next cycle must not write it back over the object.
                self.last_target = self.read_target(app);
                self.complete(app, false, Some(e));
            }
        }
    }

    /// One cycle: the source's changes to the target, then the target's to
    /// the source (by `Mode` and `UpdateSourceTrigger`).
    pub fn sync(&mut self, app: &mut App) {
        let Some(target) = self.target else { return };
        if !app.exists(target) || self.target_property.is_empty() {
            return;
        }
        if self.mode != BindingMode::OneWayToSource {
            let (v, from) = self.read_source(app);
            let new_from = self.last_from != Some(from);
            let changed = new_from || self.last_source.as_ref() != Some(&v);
            if changed && (self.mode != BindingMode::OneTime || new_from) {
                // The object changed: it wins over an edit not written yet
                // (as in WPF).
                self.update_target(app);
                return;
            }
        }
        if matches!(self.mode, BindingMode::TwoWay | BindingMode::OneWayToSource)
            && self.template.is_none()
        {
            let t = self.read_target(app);
            if t.is_some() && t != self.last_target {
                let push = match self.update_source_trigger {
                    UpdateSourceTrigger::PropertyChanged => true,
                    UpdateSourceTrigger::OnValidation | UpdateSourceTrigger::LostFocus => {
                        !app.is_focused(target)
                    }
                    UpdateSourceTrigger::Explicit => false,
                };
                // `OneWayToSource` starts by writing the control's value.
                if push || (self.mode == BindingMode::OneWayToSource && self.last_target.is_none())
                {
                    let _ = self.update_source(app);
                }
            }
        }
    }
}

/// Where a binding's values come from at the moment.
enum Item {
    /// No source.
    None,
    /// A source without a current item (an empty list, a data source
    /// without a dataset).
    Empty(ComponentId),
    /// An object or list set in code (its first item).
    Object(Rc<dyn ObjectList>),
    /// A `BindingSource`'s current item (its list index).
    Listed(ComponentId, usize),
    /// A dataset's current record: the source, and the dataset.
    #[cfg(feature = "db")]
    Record(ComponentId, ComponentId),
    /// A property of a component.
    Component(ComponentId),
}

impl Item {
    fn is_record(&self) -> bool {
        #[cfg(feature = "db")]
        if let Item::Record(..) = self {
            return true;
        }
        false
    }
}

impl super::notify::Link for Binding {
    fn watches(&self, app: &App, out: &mut Vec<ComponentId>) {
        out.extend(self.target);
        // A plain component source is watched; the others have stamps.
        if self.object.is_none()
            && let Some(src) = self.source
            && app.get::<BindingSource>(src).is_none()
        {
            #[cfg(feature = "db")]
            if super::fields::is_data_source(app, src) {
                return;
            }
            out.push(src);
        }
    }
    fn due(&self, app: &App) -> bool {
        if self.target.is_none() {
            return false;
        }
        let unseen = if self.mode == BindingMode::OneWayToSource {
            self.last_target.is_none()
        } else {
            self.last_source.is_none()
        };
        unseen || self.source_stamp(app) != self.stamp
    }
    fn polled(&self, app: &App) -> bool {
        let stamped = self.object.is_some()
            || self.source.is_some_and(|s| {
                let fields = {
                    #[cfg(feature = "db")]
                    {
                        super::fields::is_data_source(app, s)
                    }
                    #[cfg(not(feature = "db"))]
                    {
                        false
                    }
                };
                app.get::<BindingSource>(s).is_some()
                    || fields
                    || app.get_dyn(s).is_some_and(|c| c.binding_stamp() != 0)
            });
        stamped || self.last_source.is_none() || self.last_target.is_none()
    }
    fn run(&mut self, app: &mut App) {
        self.sync(app);
        self.stamp = self.source_stamp(app);
    }
    fn target(&self) -> Option<ComponentId> {
        self.target
    }
    fn source(&self) -> Option<ComponentId> {
        self.source
    }
    /// The source's changes to the target only.
    fn show(&mut self, app: &mut App) {
        if self.mode != BindingMode::OneWayToSource
            && self.target.is_some_and(|t| app.exists(t))
            && !self.target_property.is_empty()
        {
            let (v, from) = self.read_source(app);
            if self.last_from != Some(from) || self.last_source.as_ref() != Some(&v) {
                self.update_target(app);
            }
        }
        self.stamp = self.source_stamp(app);
    }
    fn reset(&mut self) {
        self.last_source = None;
        self.last_target = None;
        self.last_from = None;
    }
}

impl Component for Binding {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove
            && (self.source == Some(component) || self.target == Some(component))
        {
            if self.source == Some(component) {
                self.source = None;
            }
            if self.target == Some(component) {
                self.target = None;
            }
            super::notify::links_changed();
        }
    }
}

crate::published! {
    impl Binding {
        @base base;
        #[meta(category = "Data", description = "A BindingSource, a DataSource or dataset, or any component")]
        Source: Ref { get(s) s.source; set(s, v) s.set_source(v); }
        #[meta(category = "Data", description = "The property of the source object or the field (Name, Address.City), or a template ({First} {Last})")]
        SourcePath: Str { get(s) s.source_path.clone(); set(s, v) s.set_source_path(v); }
        #[meta(category = "Data", description = "The control that shows the value")]
        Target: Ref { get(s) s.target; set(s, v) s.set_target(v); }
        #[meta(category = "Data", description = "The control's property (Text, Checked, Enabled)")]
        TargetProperty: Str { get(s) s.target_property.clone(); set(s, v) s.set_target_property(v); }
        #[meta(category = "Behavior", description = "Which way values flow")]
        Mode: Ident (mode);
        #[meta(category = "Behavior", description = "When edits are written to the object")]
        UpdateSourceTrigger: Ident (update_source_trigger);
        #[meta(category = "Behavior", description = "A registered converter (Not, Upper, Trim, or your own)")]
        Converter: Str { get(s) s.converter_name.clone(); set(s, v) s.set_converter_name(v); }
        ConverterParameter: Str (converter_parameter);
        #[meta(category = "Appearance", description = "{0:N2}, #,##0.00 or Hello %s")]
        FormatString: Str (format_string);
        FallbackValue: Str (fallback_value);
        NullValue: Str (null_value);
        #[meta(category = "Behavior", description = "Rules the value must pass: required; range(0, 120); length(1, 40); regex('...'); email; url")]
        ValidationRules: Str (validation_rules);
        #[meta(category = "Behavior", description = "Dataset sources: post the record after each value written")]
        AutoPost: Bool (auto_post);
        OnFormat: Event (on_format);
        OnParse: Event (on_parse);
        OnBindingComplete: Event (on_binding_complete);
    }
}

/// The validator bindings add ([`crate::ctlext::add_validator`]): a
/// control being validated writes its `ustOnValidation` bindings' values;
/// one that does not convert or that the object rejects cancels.
fn validate_bindings(app: &mut App, control: ComponentId, args: &mut ValidatingArgs) {
    for b in bindings_of(app, control) {
        let r = app.with_taken(b, |app, c| {
            let b = c.as_any_mut().downcast_mut::<Binding>()?;
            if b.update_source_trigger != UpdateSourceTrigger::OnValidation
                || !matches!(b.mode, BindingMode::TwoWay | BindingMode::OneWayToSource)
            {
                return None;
            }
            if b.read_target(app) == b.last_target && b.error.is_none() {
                return None;
            }
            b.update_source(app).err()
        });
        if let Some(Some(e)) = r {
            args.cancel = true;
            if args.message.is_empty() {
                args.message = e;
            }
        }
    }
}

/// The bindings whose target is `control`.
pub fn bindings_of(app: &App, control: ComponentId) -> Vec<ComponentId> {
    app.registry
        .iter()
        .filter_map(|(id, c)| {
            c.as_any()
                .downcast_ref::<Binding>()
                .filter(|b| b.target == Some(control))
                .map(|_| id)
        })
        .collect()
}

/// The errors of the bindings of `control` (what an error indicator
/// shows next to it).
pub fn binding_errors(app: &App, control: ComponentId) -> Vec<String> {
    bindings_of(app, control)
        .into_iter()
        .filter_map(|b| app.get::<Binding>(b)?.error().map(str::to_string))
        .collect()
}

impl App {
    /// `Control.DataBindings.Add(property, source, path)`: binds
    /// `target.property` to `path` of `source` (a `BindingSource` or any
    /// component), two-way, written back on validation.  The binding is
    /// owned by the target's owner.
    pub fn bind(
        &mut self,
        target: impl Into<ComponentId>,
        property: &str,
        source: impl Into<ComponentId>,
        path: &str,
    ) -> Handle<Binding> {
        let (target, source) = (target.into(), source.into());
        let h = self.make_binding(target, property, path);
        if let Some(b) = self.get_mut::<Binding>(h) {
            b.set_source(Some(source));
        }
        h
    }

    /// Binds `target.property` to `path` of a view model held in code.
    pub fn bind_object<T: Observable>(
        &mut self,
        target: impl Into<ComponentId>,
        property: &str,
        obj: Shared<T>,
        path: &str,
    ) -> Handle<Binding> {
        let h = self.make_binding(target.into(), property, path);
        if let Some(b) = self.get_mut::<Binding>(h) {
            b.set_source_object(obj);
        }
        h
    }

    fn make_binding(&mut self, target: ComponentId, property: &str, path: &str) -> Handle<Binding> {
        let owner = self.get_dyn(target).and_then(|c| c.owner());
        let h = self.create::<Binding>(owner);
        if let Some(b) = self.get_mut::<Binding>(h) {
            b.set_target(Some(target));
            b.set_target_property(property);
            b.set_source_path(path);
        }
        h
    }
}
