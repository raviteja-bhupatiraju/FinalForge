//! Reflection: the replacement for Delphi's `published` sections and RTTI.
//!
//! Lazarus relies on compiler-generated RTTI for every `published` property:
//! the form designer, `.rfm` streaming, `AppStorage.WritePersistent`,
//! `FormStorage.StoredProps` and `Validators.PropertyToValidate` all
//! read and write properties *by name*.  Rust has no runtime reflection, so
//! this module provides an explicit, opt-in equivalent:
//!
//! * [`Value`] is the dynamic value a property is read or written as.
//! * [`Reflect`] is implemented by every component and by value sub-objects
//!   such as `Font` or `BorderSpacing`.
//! * [`crate::published!`] generates a `Reflect` implementation from a compact
//!   declaration, chaining to a base struct (the Rust stand-in for
//!   `inherited`).
//!
//! The design is deliberately *data-oriented*: a property list is a static
//! description, getters return owned `Value`s, and there is no `TypeInfo`
//! pointer soup.  What is lost compared to Delphi is automatic discovery of
//! fields; what is gained is that a component can expose computed or
//! versioned properties without any compiler support.

use std::any::Any;
use std::fmt;

use crate::component::ComponentId;
use crate::types::{Color, EnumSet, EnumValue, Font, ShortCut};

/// The kind of a published property.  This is what an object inspector or a
/// streaming system switches on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropKind {
    Bool,
    Int,
    Float,
    Str,
    /// An enumeration, transported as its `.rfm` identifier.
    Ident,
    /// A set of an enumeration, transported as a list of identifiers.
    Set,
    Color,
    ShortCut,
    /// A reference to another component (`Action = Action1`).
    Ref,
    /// A `TStrings`-like list of lines.
    Strings,
    /// A nested persistent object (`Font`, `BorderSpacing`).  Accessed through
    /// [`Reflect::sub_object`].
    Object,
    /// A collection of items, each a flat property list.
    Collection,
    /// An event (`OnClick = Button1Click`).
    Event,
    /// An image (`Picture`, `Icon`, `Glyph`), streamed as binary data
    /// (`Picture.Data = {...}`).
    Picture,
}

/// Static description of one published property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropInfo {
    pub name: &'static str,
    pub kind: PropKind,
    /// Mirrors Delphi's `stored False`: the property is visible but never
    /// streamed.
    pub stored: bool,
}

/// A dynamically typed property value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Ident(String),
    Set(Vec<String>),
    Color(Color),
    /// A component reference.  Inside the running object graph this is an
    /// id; the streaming layer converts to and from names.
    Ref(Option<ComponentId>),
    /// A component reference *by name*, only produced by the `.rfm` reader
    /// before fix-ups are resolved.
    RefName(String),
    List(Vec<String>),
    /// Collection items as flat property lists.
    Items(Vec<Vec<(String, Value)>>),
    /// An event handler, by method name (`None` = unassigned).
    Method(Option<String>),
    /// An image (`None`: no picture).
    Picture(Option<crate::graphics::Image>),
}

impl Value {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Int(i) => Some(*i != 0),
            Value::Ident(s) | Value::Str(s) if s.eq_ignore_ascii_case("true") => Some(true),
            Value::Ident(s) | Value::Str(s) if s.eq_ignore_ascii_case("false") => Some(false),
            _ => None,
        }
    }
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Float(f) => Some(*f as i64),
            Value::Bool(b) => Some(*b as i64),
            Value::Str(s) => {
                let s = s.trim();
                s.strip_prefix('$')
                    .map_or_else(|| s.parse().ok(), |hex| i64::from_str_radix(hex, 16).ok())
            }
            // `.rfm` hex integers (`Tag = $FF`) are read as identifiers.
            Value::Ident(s) => i64::from_str_radix(s.strip_prefix('$')?, 16).ok(),
            _ => None,
        }
    }
    pub fn as_float(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            Value::Int(i) => Some(*i as f64),
            Value::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) | Value::Ident(s) | Value::RefName(s) => Some(s),
            _ => None,
        }
    }
    /// A textual form of any scalar (used by validators and app storage).
    pub fn to_text(&self) -> String {
        match self {
            Value::Nil => String::new(),
            Value::Bool(b) => {
                if *b {
                    "True".into()
                } else {
                    "False".into()
                }
            }
            Value::Int(i) => i.to_string(),
            Value::Float(f) => f.to_string(),
            Value::Str(s) | Value::Ident(s) | Value::RefName(s) => s.clone(),
            Value::Set(v) => format!("[{}]", v.join(", ")),
            Value::Color(c) => c.to_rfm(),
            Value::Ref(Some(id)) => format!("#{}", id.index()),
            Value::Ref(None) => String::new(),
            Value::List(l) => l.join("\n"),
            Value::Items(items) => format!("<{} items>", items.len()),
            Value::Method(m) => m.clone().unwrap_or_default(),
            Value::Picture(Some(img)) => format!("({}x{})", img.width, img.height),
            Value::Picture(None) => "(None)".into(),
        }
    }
    pub fn as_ident<E: EnumValue>(&self) -> Option<E> {
        match self {
            Value::Ident(s) | Value::Str(s) => E::from_ident(s),
            Value::Int(i) => E::from_ord(*i as usize),
            _ => None,
        }
    }
    pub fn as_set<E: EnumValue>(&self) -> Option<EnumSet<E>> {
        match self {
            Value::Set(v) => EnumSet::from_idents(v.iter().map(|s| s.as_str())),
            Value::Str(s) => {
                let s = s.trim().trim_start_matches('[').trim_end_matches(']');
                EnumSet::from_idents(s.split(',').map(|p| p.trim()).filter(|p| !p.is_empty()))
            }
            _ => None,
        }
    }
    pub fn as_color(&self) -> Option<Color> {
        match self {
            Value::Color(c) => Some(*c),
            Value::Ident(s) | Value::Str(s) => Color::from_rfm(s),
            Value::Int(i) => Color::from_rfm(&i.to_string()),
            _ => None,
        }
    }
    pub fn as_ref(&self) -> Option<Option<ComponentId>> {
        match self {
            Value::Ref(r) => Some(*r),
            Value::Nil => Some(None),
            _ => None,
        }
    }
    pub fn as_list(&self) -> Option<Vec<String>> {
        match self {
            Value::List(l) => Some(l.clone()),
            Value::Str(s) => Some(s.lines().map(|l| l.to_string()).collect()),
            _ => None,
        }
    }
    pub fn as_method(&self) -> Option<Option<String>> {
        match self {
            Value::Method(m) => Some(m.clone()),
            Value::Ident(s) | Value::Str(s) => {
                Some(if s.is_empty() { None } else { Some(s.clone()) })
            }
            Value::Nil => Some(None),
            _ => None,
        }
    }
    pub fn as_items(&self) -> Option<&Vec<Vec<(String, Value)>>> {
        match self {
            Value::Items(i) => Some(i),
            _ => None,
        }
    }
    pub fn is_nil(&self) -> bool {
        matches!(self, Value::Nil)
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Int(v as i64)
    }
}
impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Int(v)
    }
}
impl From<u32> for Value {
    fn from(v: u32) -> Self {
        Value::Int(v as i64)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Str(v.to_string())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Str(v)
    }
}
impl From<Color> for Value {
    fn from(v: Color) -> Self {
        Value::Color(v)
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_text())
    }
}

/// The ordering used by validators and sorting (always `Some`; see
/// [`value_cmp`]).
pub fn compare_values(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    Some(value_cmp(a, b))
}

/// A total order on values, as a sort needs (it may panic on one that is
/// not): by kind first (`Nil`, numbers, booleans, the rest), then by value.
/// Numbers compare exactly (an `Int` with a `Float` too), NaN after every
/// other number; the rest compare as text.  Text that reads as a number
/// is not coerced, which would not be transitive (`2 < '10' < '1a' < 2`).
pub fn value_cmp(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    fn rank(v: &Value) -> u8 {
        match v {
            Value::Nil => 0,
            Value::Int(_) | Value::Float(_) => 1,
            Value::Bool(_) => 2,
            _ => 3,
        }
    }
    fn floats(x: f64, y: f64) -> Ordering {
        // `-0.0 == 0.0` (as with an `Int` 0); NaN equal to itself, last.
        x.partial_cmp(&y)
            .unwrap_or_else(|| x.is_nan().cmp(&y.is_nan()))
    }
    fn int_float(i: i64, f: f64) -> Ordering {
        if f.is_nan() {
            return Ordering::Less;
        }
        // 2^63: beyond every `i64` (the cast would saturate).
        if f >= 9_223_372_036_854_775_808.0 {
            return Ordering::Less;
        }
        if f < -9_223_372_036_854_775_808.0 {
            return Ordering::Greater;
        }
        let t = f.trunc();
        i.cmp(&(t as i64)).then_with(|| floats(t, f))
    }
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Float(x), Value::Float(y)) => floats(*x, *y),
        (Value::Int(x), Value::Float(y)) => int_float(*x, *y),
        (Value::Float(x), Value::Int(y)) => int_float(*y, *x).reverse(),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => rank(a).cmp(&rank(b)).then_with(|| {
            if rank(a) == 3 {
                a.to_text().cmp(&b.to_text())
            } else {
                Ordering::Equal
            }
        }),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropError {
    NoSuchProperty(String),
    TypeMismatch {
        property: String,
        expected: PropKind,
    },
    ReadOnly(String),
    Invalid(String),
}

impl fmt::Display for PropError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PropError::NoSuchProperty(p) => write!(f, "property '{p}' does not exist"),
            PropError::TypeMismatch { property, expected } => {
                write!(f, "property '{property}' expects a {expected:?} value")
            }
            PropError::ReadOnly(p) => write!(f, "property '{p}' is read-only"),
            PropError::Invalid(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for PropError {}

/// A type-erased event handler, used to bind handlers by name.  Produced by
/// [`crate::event::MethodTable`] and consumed by [`Reflect::bind_event`].
pub type ErasedHandler = Box<dyn Any>;

/// Runtime property access.  See the module documentation.
pub trait Reflect {
    /// Appends the property descriptions of this object (including those of
    /// its bases) to `out`.
    fn props(&self, out: &mut Vec<PropInfo>);
    fn get_prop(&self, name: &str) -> Option<Value>;
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError>;
    /// The identifiers an enumeration (`Ident`) or set (`Set`) property can
    /// take, in declaration order (for property editors).
    fn enum_values(&self, _name: &str) -> Option<Vec<&'static str>> {
        None
    }
    /// Item `index` of the collection property `name` (`Panels[1]`).
    fn collection_item(&self, _name: &str, _index: usize) -> Option<&dyn Reflect> {
        None
    }
    fn collection_item_mut(&mut self, _name: &str, _index: usize) -> Option<&mut dyn Reflect> {
        None
    }
    /// Nested persistent objects (`Font`, `Constraints`...).
    fn sub_object(&self, _name: &str) -> Option<&dyn Reflect> {
        None
    }
    fn sub_object_mut(&mut self, _name: &str) -> Option<&mut dyn Reflect> {
        None
    }
    /// Binds a handler to an event property.  The handler must have been
    /// produced for the event's argument type.
    fn bind_event(&mut self, name: &str, _handler: ErasedHandler) -> Result<(), PropError> {
        Err(PropError::NoSuchProperty(name.to_string()))
    }
    #[cfg(feature = "reflect-methods")]
    #[doc = "Handlers of event `name`'s own argument type made from one that takes any (see [`crate::methods`]); `None`: no such event, or no reflection of its arguments."]
    fn event_binding(
        &self,
        _name: &str,
        _h: &crate::methods::DynHandler,
    ) -> Option<crate::methods::EventBinding> {
        None
    }
    /// The design-time description of property `name` (`Category`,
    /// `Description`, `Browsable`, `Default`): what a property grid shows.
    /// `None`: the class gave none (see [`prop_meta_of`] for the defaults).
    /// Feature `prop-meta`: without it `#[meta(..)]` rows of
    /// [`crate::published!`] compile to nothing.
    #[cfg(feature = "prop-meta")]
    fn prop_meta(&self, _name: &str) -> Option<PropMeta> {
        None
    }
    // ---- provided helpers ----------------------------------------------

    fn prop_list(&self) -> Vec<PropInfo> {
        let mut v = Vec::new();
        self.props(&mut v);
        v
    }
    fn prop_info(&self, name: &str) -> Option<PropInfo> {
        self.prop_list()
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
    }
    fn has_prop(&self, name: &str) -> bool {
        self.prop_info(name).is_some()
    }
    /// Reads a dotted path such as `Font.Style` or `Panels[1].Text`.
    fn get_path(&self, path: &str) -> Option<Value> {
        match path.split_once('.') {
            None => self.get_prop(path),
            Some((head, rest)) => match split_index(head) {
                (name, Some(i)) => self.collection_item(name, i)?.get_path(rest),
                (name, None) => self.sub_object(name)?.get_path(rest),
            },
        }
    }
    /// Writes a dotted path such as `Font.Style` or `Panels[1].Text`.
    fn set_path(&mut self, path: &str, value: Value) -> Result<(), PropError> {
        match path.split_once('.') {
            None => self.set_prop(path, value),
            Some((head, rest)) => {
                let target = match split_index(head) {
                    (name, Some(i)) => self.collection_item_mut(name, i),
                    (name, None) => self.sub_object_mut(name),
                };
                target
                    .ok_or_else(|| PropError::NoSuchProperty(head.to_string()))?
                    .set_path(rest, value)
            }
        }
    }
    /// Copies every stored property from `source` (`TPersistent.Assign`).
    fn assign_from(&mut self, source: &dyn Reflect) {
        for p in source.prop_list() {
            match p.kind {
                PropKind::Object => {
                    if let (Some(dst), Some(src)) =
                        (self.sub_object_mut(p.name), source.sub_object(p.name))
                    {
                        dst.assign_from(src);
                    }
                }
                PropKind::Event => {}
                _ => {
                    if let Some(v) = source.get_prop(p.name) {
                        let _ = self.set_prop(p.name, v);
                    }
                }
            }
        }
    }
}

/// `Panels[1]` → `("Panels", Some(1))`.
pub fn split_index(seg: &str) -> (&str, Option<usize>) {
    match seg.strip_suffix(']').and_then(|s| s.split_once('[')) {
        Some((name, i)) => match i.trim().parse() {
            Ok(i) => (name, Some(i)),
            Err(_) => (seg, None),
        },
        None => (seg, None),
    }
}

/// The object a path of sub-objects and collection items leads to.
pub fn resolve_path<'a>(obj: &'a dyn Reflect, path: &str) -> Option<&'a dyn Reflect> {
    let mut cur = obj;
    for seg in path.split('.').filter(|s| !s.is_empty()) {
        cur = match split_index(seg) {
            (name, Some(i)) => cur.collection_item(name, i)?,
            (name, None) => cur.sub_object(name)?,
        };
    }
    Some(cur)
}

// ---------------------------------------------------------------------------
// Property metadata (N0): `[Category]`, `[Description]`, `[Browsable]`,
// `[DefaultValue]` of .NET's PropertyGrid
// ---------------------------------------------------------------------------

/// What a property grid knows about a property beyond its kind: .NET's
/// `CategoryAttribute`, `DescriptionAttribute`, `BrowsableAttribute` and
/// `DefaultValueAttribute`.  Given in [`crate::published!`] with
/// `#[meta(category = "Layout", description = "...", browsable = false,
/// default = "0")]` on a row, or `#[ccl(property, category = ..)]` in
/// `#[derive(ccl::Component)]`; read with [`Reflect::prop_meta`] (feature
/// `prop-meta`) or [`prop_meta_of`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropMeta {
    /// `""`: none given (a grid puts it under "Misc").
    pub category: &'static str,
    pub description: &'static str,
    /// `false`: hidden from property grids (still streamed).
    pub browsable: bool,
    /// The value shown as default (bold when different), as `.rfm` text.
    pub default_value: Option<&'static str>,
    /// A key (primary) property: what a binder or a "key properties"
    /// filter wants first (`Text`, `Checked`, `Value`, `Items`...).  Given
    /// with `#[meta(key = true)]`, or `#[ccl(property, key)]` in the derive.
    pub key: bool,
    /// The value editor the inspector offers for a text property: `""`
    /// (by the property's kind, and for a few well known names a file
    /// name), `"file"`, `"folder"`, `"exe"`, `"file_or_folder"` (a "..."
    /// button with a file or folder dialog) or `"none"` (plain text even
    /// when the name looks like a path).  Given with `#[meta(editor =
    /// "file")]`, or `#[ccl(property, editor = "file")]` in the derive; see
    /// [`PathEditor`].
    pub editor: &'static str,
    /// The file dialog's filter for a path editor, in the dialog's own
    /// form (`Libraries (*.dll;*.so)|*.dll;*.so|All files (*.*)|*.*`).
    pub filter: &'static str,
}

/// How the inspector picks a path for a text property ([`PropMeta::editor`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathEditor {
    /// A file (a file dialog).
    File,
    /// A folder (a folder dialog).
    Folder,
    /// A program (a file dialog filtered to executables).
    Exe,
    /// A file, or a folder holding it (asks which).
    FileOrFolder,
}

impl PathEditor {
    /// The editor a `#[meta(editor = ..)]` text names (`None`: no path
    /// editor, including `"none"`).
    pub fn parse(text: &str) -> Option<PathEditor> {
        match text {
            "file" => Some(PathEditor::File),
            "folder" => Some(PathEditor::Folder),
            "exe" => Some(PathEditor::Exe),
            "file_or_folder" => Some(PathEditor::FileOrFolder),
            _ => None,
        }
    }
    /// Whether `text` is a valid `editor` value.
    pub fn is_valid(text: &str) -> bool {
        text.is_empty() || text == "none" || Self::parse(text).is_some()
    }
}

impl PropMeta {
    /// No metadata: browsable, no category, no description.
    pub const EMPTY: PropMeta = PropMeta {
        category: "",
        description: "",
        browsable: true,
        default_value: None,
        key: false,
        editor: "",
        filter: "",
    };
    /// The path editor the metadata asks for.
    pub fn path_editor(&self) -> Option<PathEditor> {
        PathEditor::parse(self.editor)
    }
    pub const fn editor(mut self, v: &'static str) -> Self {
        self.editor = v;
        self
    }
    pub const fn filter(mut self, v: &'static str) -> Self {
        self.filter = v;
        self
    }
    pub const fn category(mut self, v: &'static str) -> Self {
        self.category = v;
        self
    }
    pub const fn description(mut self, v: &'static str) -> Self {
        self.description = v;
        self
    }
    pub const fn browsable(mut self, v: bool) -> Self {
        self.browsable = v;
        self
    }
    pub const fn default(mut self, v: &'static str) -> Self {
        self.default_value = Some(v);
        self
    }
    /// Marks the property as a key (primary) one.
    pub const fn key(mut self, v: bool) -> Self {
        self.key = v;
        self
    }
}

// ---------------------------------------------------------------------------
// Key properties: the few a binder or a filtered inspector wants first
// ---------------------------------------------------------------------------

/// The key properties of the library's own classes (the ones a binder
/// wants first, most important first), by class name.  A class that flags
/// its own properties (`#[meta(key = true)]`, feature `prop-meta`) or that
/// a package registers ([`register_key_props`]) overrides its row.
pub const CORE_KEY_PROPS: &[(&str, &[&str])] = &[
    ("Edit", &["Text", "ReadOnly", "Enabled", "Visible"]),
    ("MaskEdit", &["Text", "EditMask", "Enabled", "Visible"]),
    ("LabeledEdit", &["Text", "Enabled", "Visible"]),
    ("SearchBox", &["Text", "Enabled", "Visible"]),
    ("Memo", &["Lines", "Text", "ReadOnly", "Enabled", "Visible"]),
    (
        "RichEdit",
        &["Lines", "Text", "ReadOnly", "Enabled", "Visible"],
    ),
    ("Label", &["Caption", "Visible", "Enabled"]),
    ("StaticText", &["Caption", "Visible", "Enabled"]),
    ("Button", &["Caption", "Enabled", "Visible"]),
    ("BitBtn", &["Caption", "Enabled", "Visible"]),
    ("SpeedButton", &["Caption", "Enabled", "Visible"]),
    (
        "CheckBox",
        &["Checked", "State", "Caption", "Enabled", "Visible"],
    ),
    ("RadioButton", &["Checked", "Caption", "Enabled", "Visible"]),
    (
        "ToggleSwitch",
        &["Checked", "Caption", "Enabled", "Visible"],
    ),
    ("ToggleBox", &["Checked", "Caption", "Enabled", "Visible"]),
    (
        "ComboBox",
        &["Items", "ItemIndex", "Text", "Enabled", "Visible"],
    ),
    ("ListBox", &["Items", "ItemIndex", "Enabled", "Visible"]),
    (
        "CheckListBox",
        &["Items", "ItemIndex", "Enabled", "Visible"],
    ),
    (
        "RadioGroup",
        &["Items", "ItemIndex", "Caption", "Enabled", "Visible"],
    ),
    (
        "TrackBar",
        &["Position", "Min", "Max", "Enabled", "Visible"],
    ),
    ("ProgressBar", &["Position", "Min", "Max", "Visible"]),
    (
        "ScrollBar",
        &["Position", "Min", "Max", "Enabled", "Visible"],
    ),
    ("SpinEdit", &["Value", "Min", "Max", "Enabled", "Visible"]),
    (
        "FloatSpinEdit",
        &["Value", "Min", "Max", "Enabled", "Visible"],
    ),
    ("DateEdit", &["Date", "Enabled", "Visible"]),
    ("TimeEdit", &["Time", "Enabled", "Visible"]),
    (
        "DateTimePicker",
        &["DateTime", "Date", "Time", "Enabled", "Visible"],
    ),
    ("NumberBox", &["Value", "Min", "Max", "Enabled", "Visible"]),
    ("Image", &["Picture", "Visible", "Hint"]),
    ("Shape", &["Visible", "Hint"]),
    ("Panel", &["Caption", "Visible", "Enabled"]),
    ("GroupBox", &["Caption", "Visible", "Enabled"]),
    (
        "StringGrid",
        &["RowCount", "ColCount", "Enabled", "Visible"],
    ),
    ("DrawGrid", &["RowCount", "ColCount", "Enabled", "Visible"]),
    ("ListView", &["Items", "Enabled", "Visible"]),
    ("TreeView", &["Items", "Enabled", "Visible"]),
    ("DataSource", &["DataSet", "Enabled"]),
    ("DBGrid", &["DataSource", "ReadOnly", "Enabled", "Visible"]),
    ("DBNavigator", &["DataSource", "Enabled", "Visible"]),
    (
        "DBLookupComboBox",
        &[
            "DataSource",
            "DataField",
            "ListSource",
            "KeyField",
            "ListField",
            "Visible",
        ],
    ),
    (
        "DBLookupListBox",
        &[
            "DataSource",
            "DataField",
            "ListSource",
            "KeyField",
            "ListField",
            "Visible",
        ],
    ),
    (
        "DBRadioGroup",
        &["DataSource", "DataField", "Items", "Visible"],
    ),
    ("BindingSource", &["DataSource", "DataMember", "Active"]),
    (
        "Binding",
        &["Source", "SourcePath", "Target", "TargetProperty", "Mode"],
    ),
    ("ListBinding", &["Source", "Target", "Mode"]),
    ("Timer", &["Enabled", "Interval"]),
    ("Sparkline", &["Visible"]),
    ("KpiCard", &["Caption", "Value", "Visible"]),
    ("Rating", &["Value", "Max", "Enabled", "Visible"]),
    ("Badge", &["Caption", "Visible"]),
    ("Chip", &["Caption", "Checked", "Visible"]),
    ("WebView", &["Url", "Visible"]),
    ("MediaPlayer", &["FileName", "Visible"]),
    ("Process", &["Executable", "Parameters", "Active"]),
];

/// Key properties by class, registered at run time.
type KeyProps = std::sync::Mutex<Vec<(String, Vec<String>)>>;

fn registered_key_props() -> &'static KeyProps {
    static R: std::sync::OnceLock<KeyProps> = std::sync::OnceLock::new();
    R.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

/// Declares the key properties of `class` (a package's, or a program's),
/// most important first; replaces an earlier declaration of the class.
/// The class does not need the `prop-meta` feature.
pub fn register_key_props(class: &str, props: &[&str]) {
    let Ok(mut r) = registered_key_props().lock() else {
        return;
    };
    r.retain(|(c, _)| !c.eq_ignore_ascii_case(class));
    r.push((
        class.to_string(),
        props.iter().map(|p| p.to_string()).collect(),
    ));
}

/// The key properties declared for `class` by name: a registration, else
/// the library's table ([`CORE_KEY_PROPS`]); `None`: none declared.
pub fn declared_key_props(class: &str) -> Option<Vec<String>> {
    if let Ok(r) = registered_key_props().lock()
        && let Some((_, p)) = r.iter().find(|(c, _)| c.eq_ignore_ascii_case(class))
    {
        return Some(p.clone());
    }
    CORE_KEY_PROPS
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(class))
        .map(|(_, p)| p.iter().map(|s| s.to_string()).collect())
}

/// The key properties of `obj`, a `class`: the ones its rows flag with
/// `key` (feature `prop-meta`, in declaration order), else those declared
/// for the class ([`declared_key_props`]) that it has; empty when the
/// class has no metadata (callers fall back to their own list).
pub fn key_props_of(obj: &dyn Reflect, class: &str) -> Vec<String> {
    let list = obj.prop_list();
    #[cfg(feature = "prop-meta")]
    {
        let flagged: Vec<String> = list
            .iter()
            .filter(|p| obj.prop_meta(p.name).is_some_and(|m| m.key))
            .map(|p| p.name.to_string())
            .collect();
        if !flagged.is_empty() {
            return flagged;
        }
    }
    declared_key_props(class)
        .map(|d| {
            d.into_iter()
                .filter(|n| list.iter().any(|p| p.name.eq_ignore_ascii_case(n)))
                .collect()
        })
        .unwrap_or_default()
}

/// The metadata of property `name` of `obj`: what the class gave
/// ([`Reflect::prop_meta`]), else a category guessed from the name (the
/// VCL inspector's: `Left`/`Align`/... "Layout", `On*` "Events" by kind,
/// `Caption`/`Color`/`Font`... "Appearance", ...).
#[cfg(feature = "prop-meta")]
pub fn prop_meta_of(obj: &dyn Reflect, name: &str) -> PropMeta {
    if let Some(mut m) = obj.prop_meta(name) {
        if m.category.is_empty() {
            m.category = default_category(name, obj.prop_info(name).map(|p| p.kind));
        }
        return m;
    }
    let kind = obj.prop_info(name).map(|p| p.kind);
    PropMeta::EMPTY.category(default_category(name, kind))
}

/// The category of a property without metadata, from its name and kind.
#[cfg(feature = "prop-meta")]
pub fn default_category(name: &str, kind: Option<PropKind>) -> &'static str {
    const TABLE: &[(&str, &[&str])] = &[
        (
            "Layout",
            &[
                "Left",
                "Top",
                "Width",
                "Height",
                "Align",
                "Anchors",
                "AnchorSideLeft",
                "AnchorSideTop",
                "AnchorSideRight",
                "AnchorSideBottom",
                "AutoSize",
                "BorderSpacing",
                "Constraints",
                "ChildSizing",
                "ClientWidth",
                "ClientHeight",
                "Margins",
                "Padding",
                "Position",
                "WindowState",
            ],
        ),
        (
            "Appearance",
            &[
                "Caption",
                "Text",
                "Color",
                "Font",
                "ParentColor",
                "ParentFont",
                "BorderStyle",
                "Cursor",
                "Icon",
                "Picture",
                "Glyph",
                "Images",
                "ImageIndex",
                "Alignment",
                "Layout",
                "Transparent",
                "Flat",
                "Style",
            ],
        ),
        (
            "Behavior",
            &[
                "Enabled",
                "Visible",
                "TabOrder",
                "TabStop",
                "ReadOnly",
                "PopupMenu",
                "Action",
                "DragMode",
                "DragCursor",
                "DragKind",
                "KeyPreview",
                "ModalResult",
                "Default",
                "Cancel",
                "AutoSelect",
                "MaxLength",
                "CausesValidation",
                "AutoValidate",
            ],
        ),
        (
            "Help and Hints",
            &[
                "Hint",
                "ShowHint",
                "ParentShowHint",
                "HelpType",
                "HelpKeyword",
                "HelpContext",
            ],
        ),
        (
            "Accessibility",
            &["AccessibleName", "AccessibleDescription", "AccessibleRole"],
        ),
        (
            "Data",
            &[
                "DataSource",
                "DataField",
                "DataSet",
                "Source",
                "SourcePath",
                "Target",
                "TargetProperty",
            ],
        ),
        ("Misc", &["Name", "Tag"]),
    ];
    for (cat, names) in TABLE {
        if names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return cat;
        }
    }
    match kind {
        Some(PropKind::Event) => "Events",
        _ => "Misc",
    }
}

// ---------------------------------------------------------------------------
// Extension properties (N0): published properties a class has only in
// programs that install them
// ---------------------------------------------------------------------------

/// The data of a class's extension properties: any [`crate::published!`]
/// struct (`ccl::ctlext::ControlExt` holds `CausesValidation`,
/// `OnValidating`, `AccessibleName`, ... of every control).
pub trait PropExt: Reflect + Any + fmt::Debug {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Reflect + Any + fmt::Debug> PropExt for T {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// What makes the extension properties of an [`ExtPoint`]: their list and
/// a fresh (default) data object.  [`TypedExt`] is the usual one.  The
/// slot operations are provided methods here, so that only a program that
/// installs a provider carries their code.
pub trait ExtProvider: Sync + 'static {
    fn props(&self) -> &[PropInfo];
    fn create(&self) -> Box<dyn PropExt>;

    fn has(&self, name: &str) -> bool {
        self.props()
            .iter()
            .any(|i| i.name.eq_ignore_ascii_case(name))
    }
    /// Appends the properties to a class's list.
    fn extend_props(&self, out: &mut Vec<PropInfo>) {
        out.extend_from_slice(self.props());
    }
    /// `get_prop` of the slot holding `data` (`None`: defaults).
    fn get(&self, data: Option<&dyn PropExt>, name: &str) -> Option<Value> {
        match data {
            Some(d) => d.get_prop(name),
            None if self.has(name) => self.create().get_prop(name),
            None => None,
        }
    }
    /// `set_prop` of one of these properties (`has(name)`).
    fn set(
        &self,
        data: &mut Option<Box<dyn PropExt>>,
        name: &str,
        value: Value,
    ) -> Result<(), PropError> {
        data.get_or_insert_with(|| self.create())
            .set_prop(name, value)
    }
    fn enum_values(&self, data: Option<&dyn PropExt>, name: &str) -> Option<Vec<&'static str>> {
        match data {
            Some(d) => d.enum_values(name),
            None if self.has(name) => self.create().enum_values(name),
            None => None,
        }
    }
    /// `bind_event` of one of these properties (`has(name)`).
    fn bind_event(
        &self,
        data: &mut Option<Box<dyn PropExt>>,
        name: &str,
        h: ErasedHandler,
    ) -> Result<(), PropError> {
        data.get_or_insert_with(|| self.create())
            .bind_event(name, h)
    }
    /// Frees a slot's data.
    fn free(&self, data: &mut Option<Box<dyn PropExt>>) {
        drop(data.take());
    }
    #[cfg(feature = "prop-meta")]
    fn prop_meta(&self, data: Option<&dyn PropExt>, name: &str) -> Option<PropMeta> {
        match data {
            Some(d) => d.prop_meta(name),
            None if self.has(name) => self.create().prop_meta(name),
            None => None,
        }
    }
    #[cfg(feature = "reflect-methods")]
    fn event_binding(
        &self,
        data: Option<&dyn PropExt>,
        name: &str,
        h: &crate::methods::DynHandler,
    ) -> Option<crate::methods::EventBinding> {
        match data {
            Some(d) => d.event_binding(name, h),
            None if self.has(name) => self.create().event_binding(name, h),
            None => None,
        }
    }
}

/// The [`ExtProvider`] of the `published!` struct `T` (its `Default` is the
/// properties' defaults).  Made in a `static`: `static P: TypedExt<ControlExt>
/// = TypedExt::new();`.
pub struct TypedExt<T> {
    props: std::sync::OnceLock<Vec<PropInfo>>,
    _t: std::marker::PhantomData<fn() -> T>,
}

impl<T> TypedExt<T> {
    pub const fn new() -> Self {
        TypedExt {
            props: std::sync::OnceLock::new(),
            _t: std::marker::PhantomData,
        }
    }
}

impl<T> Default for TypedExt<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Reflect + Default + Any + fmt::Debug> ExtProvider for TypedExt<T> {
    fn props(&self) -> &[PropInfo] {
        self.props.get_or_init(|| T::default().prop_list())
    }
    fn create(&self) -> Box<dyn PropExt> {
        Box::new(T::default())
    }
}

/// Where a class takes extension properties from (`controls::CONTROL_EXT`).  Empty until a program installs a provider (the
/// first feature or call that needs the properties does): a program that
/// never does carries none of their code, and `.rfm` files that set them
/// load anyway (the values are kept as unknown properties).
pub struct ExtPoint(std::sync::OnceLock<&'static dyn ExtProvider>);

impl ExtPoint {
    pub const fn new() -> Self {
        ExtPoint(std::sync::OnceLock::new())
    }
    /// Installs `provider`; `false` when one is installed already (the
    /// first stays).
    pub fn install(&self, provider: &'static dyn ExtProvider) -> bool {
        self.0.set(provider).is_ok()
    }
    pub fn provider(&self) -> Option<&'static dyn ExtProvider> {
        self.0.get().copied()
    }
    pub fn installed(&self) -> bool {
        self.0.get().is_some()
    }
}

impl Default for ExtPoint {
    fn default() -> Self {
        ExtPoint::new()
    }
}

/// Names the [`ExtPoint`] of an [`ExtSlot`].
pub trait ExtKind: 'static {
    fn point() -> &'static ExtPoint;
}

/// A class's extension properties: a field (`ctl.ext`) that holds their
/// data once one of them is set, and is named in the class's
/// `published!` block with `@ext ext;`.  Reading a property that was never
/// set gives its default.
pub struct ExtSlot<K: ExtKind> {
    // Dropped by hand (`Drop`): the classes' drop code then holds only a
    // test and a call, not the box's drop.
    data: std::mem::ManuallyDrop<Option<Box<dyn PropExt>>>,
    _k: std::marker::PhantomData<fn() -> K>,
}

impl<K: ExtKind> Default for ExtSlot<K> {
    fn default() -> Self {
        ExtSlot {
            data: std::mem::ManuallyDrop::new(None),
            _k: std::marker::PhantomData,
        }
    }
}

impl<K: ExtKind> Drop for ExtSlot<K> {
    fn drop(&mut self) {
        if self.data.is_some() {
            slot::free(&mut self.data, K::point());
        }
    }
}

impl<K: ExtKind> fmt::Debug for ExtSlot<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &*self.data {
            Some(d) => d.fmt(f),
            None => f.write_str("ExtSlot(None)"),
        }
    }
}

impl<K: ExtKind> ExtSlot<K> {
    /// The data, when a property was set (`None`: all defaults).
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.data.as_deref()?.as_any().downcast_ref::<T>()
    }
    pub fn get_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.data.as_deref_mut()?.as_any_mut().downcast_mut::<T>()
    }
    /// The data, made with its defaults if needed; `None` when the
    /// properties are not installed (or are of another type).
    pub fn get_or_create<T: 'static>(&mut self) -> Option<&mut T> {
        if self.data.is_none() {
            *self.data = Some(K::point().provider()?.create());
        }
        self.get_mut::<T>()
    }
    /// Whether any extension property was set on this object.
    pub fn is_set(&self) -> bool {
        self.data.is_some()
    }

    // ---- what `published!` calls (one shared body for every kind) ----------
    #[doc(hidden)]
    pub fn __props(&self, out: &mut Vec<PropInfo>) {
        slot::props(K::point(), out)
    }
    #[doc(hidden)]
    pub fn __get(&self, name: &str) -> Option<Value> {
        slot::get(&self.data, K::point(), name)
    }
    #[doc(hidden)]
    pub fn __has(&self, name: &str) -> bool {
        slot::has(K::point(), name)
    }
    #[doc(hidden)]
    pub fn __set(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        slot::set(&mut self.data, K::point(), name, value)
    }
    /// (Enumeration values do not depend on the data: no read of `self`,
    /// so that the classes calling their base's `enum_values` do not load
    /// the slot.)
    #[doc(hidden)]
    pub fn __enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        slot::enum_values(K::point(), name)
    }
    #[doc(hidden)]
    pub fn __bind_event(&mut self, name: &str, h: ErasedHandler) -> Result<(), PropError> {
        slot::bind_event(&mut self.data, K::point(), name, h)
    }
    #[cfg(feature = "prop-meta")]
    #[doc(hidden)]
    pub fn __prop_meta(&self, name: &str) -> Option<PropMeta> {
        slot::prop_meta(&self.data, K::point(), name)
    }
    #[cfg(feature = "reflect-methods")]
    #[doc(hidden)]
    pub fn __event_binding(
        &self,
        name: &str,
        h: &crate::methods::DynHandler,
    ) -> Option<crate::methods::EventBinding> {
        slot::event_binding(&self.data, K::point(), name, h)
    }
}

/// The bodies of [`ExtSlot`]'s hooks: not generic, one copy per program,
/// each only "ask the provider, if there is one" (the work is in the
/// provider, linked only when one is installed).
mod slot {
    use super::*;

    #[inline(never)]
    pub fn props(point: &ExtPoint, out: &mut Vec<PropInfo>) {
        if let Some(p) = point.provider() {
            p.extend_props(out);
        }
    }
    #[inline(never)]
    pub fn get(data: &Option<Box<dyn PropExt>>, point: &ExtPoint, name: &str) -> Option<Value> {
        point.provider()?.get(data.as_deref(), name)
    }
    #[inline(never)]
    pub fn has(point: &ExtPoint, name: &str) -> bool {
        point.provider().is_some_and(|p| p.has(name))
    }
    #[inline(never)]
    pub fn set(
        data: &mut Option<Box<dyn PropExt>>,
        point: &ExtPoint,
        name: &str,
        value: Value,
    ) -> Result<(), PropError> {
        match point.provider() {
            Some(p) => p.set(data, name, value),
            // Not reached: called after `has`.
            None => {
                std::mem::forget(value);
                Ok(())
            }
        }
    }
    #[inline(never)]
    pub fn enum_values(point: &ExtPoint, name: &str) -> Option<Vec<&'static str>> {
        point.provider()?.enum_values(None, name)
    }
    #[inline(never)]
    pub fn bind_event(
        data: &mut Option<Box<dyn PropExt>>,
        point: &ExtPoint,
        name: &str,
        h: ErasedHandler,
    ) -> Result<(), PropError> {
        match point.provider() {
            Some(p) => p.bind_event(data, name, h),
            // Not reached: called after `has`.
            None => {
                std::mem::forget(h);
                Ok(())
            }
        }
    }
    /// Frees the data of a slot: out of line and `extern "C"` (cannot
    /// unwind), so every class's drop code only tests for it; the work is
    /// the provider's (there is data only when one is installed).
    #[inline(never)]
    pub extern "C" fn free(data: &mut Option<Box<dyn PropExt>>, point: &ExtPoint) {
        // Without a provider there is no data.
        if let Some(p) = point.provider() {
            p.free(data);
        }
    }
    #[cfg(feature = "prop-meta")]
    pub fn prop_meta(
        data: &Option<Box<dyn PropExt>>,
        point: &ExtPoint,
        name: &str,
    ) -> Option<PropMeta> {
        point.provider()?.prop_meta(data.as_deref(), name)
    }
    #[cfg(feature = "reflect-methods")]
    pub fn event_binding(
        data: &Option<Box<dyn PropExt>>,
        point: &ExtPoint,
        name: &str,
        h: &crate::methods::DynHandler,
    ) -> Option<crate::methods::EventBinding> {
        point.provider()?.event_binding(data.as_deref(), name, h)
    }
}

/// Conversion helpers used by the [`crate::published!`] macro.  Not intended for
/// direct use.
#[doc(hidden)]
pub mod conv {
    use super::*;

    /// The index of `name` in a class's name table (ASCII case-insensitive),
    /// `usize::MAX` when absent.  Out of line: one copy for every class.
    #[inline(never)]
    pub fn find(names: &[&str], name: &str) -> usize {
        names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name))
            .unwrap_or(usize::MAX)
    }
    /// The first index of `name` in `names` (exact), at compile time.
    pub const fn index_of(names: &[&str], name: &str) -> usize {
        let want = name.as_bytes();
        let mut i = 0;
        while i < names.len() {
            let have = names[i].as_bytes();
            if have.len() == want.len() {
                let mut j = 0;
                while j < have.len() && have[j] == want[j] {
                    j += 1;
                }
                if j == have.len() {
                    return i;
                }
            }
            i += 1;
        }
        usize::MAX
    }
    #[cold]
    #[inline(never)]
    pub fn no_such(name: &str) -> PropError {
        PropError::NoSuchProperty(name.to_string())
    }
    #[cold]
    #[inline(never)]
    pub fn not_an_event(name: &str) -> PropError {
        PropError::TypeMismatch {
            property: name.to_string(),
            expected: PropKind::Event,
        }
    }
    // The provided `Reflect` helpers, shared by every `published!` class.
    pub fn prop_list(obj: &dyn Reflect) -> Vec<PropInfo> {
        let mut v = Vec::new();
        obj.props(&mut v);
        v
    }
    pub fn prop_info(obj: &dyn Reflect, name: &str) -> Option<PropInfo> {
        prop_list(obj)
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
    }
    pub fn get_path(obj: &dyn Reflect, path: &str) -> Option<Value> {
        match path.split_once('.') {
            None => obj.get_prop(path),
            Some((head, rest)) => match split_index(head) {
                (name, Some(i)) => obj.collection_item(name, i)?.get_path(rest),
                (name, None) => obj.sub_object(name)?.get_path(rest),
            },
        }
    }
    pub fn set_path(obj: &mut dyn Reflect, path: &str, value: Value) -> Result<(), PropError> {
        match path.split_once('.') {
            None => obj.set_prop(path, value),
            Some((head, rest)) => {
                let target = match split_index(head) {
                    (name, Some(i)) => obj.collection_item_mut(name, i),
                    (name, None) => obj.sub_object_mut(name),
                };
                target
                    .ok_or_else(|| PropError::NoSuchProperty(head.to_string()))?
                    .set_path(rest, value)
            }
        }
    }
    pub fn assign_from(obj: &mut dyn Reflect, source: &dyn Reflect) {
        for p in source.prop_list() {
            match p.kind {
                PropKind::Object => {
                    if let (Some(dst), Some(src)) =
                        (obj.sub_object_mut(p.name), source.sub_object(p.name))
                    {
                        dst.assign_from(src);
                    }
                }
                PropKind::Event => {}
                _ => {
                    if let Some(v) = source.get_prop(p.name) {
                        let _ = obj.set_prop(p.name, v);
                    }
                }
            }
        }
    }

    pub fn err(name: &str, expected: PropKind) -> PropError {
        PropError::TypeMismatch {
            property: name.to_string(),
            expected,
        }
    }
    pub fn from_bool(v: &Value, n: &str) -> Result<bool, PropError> {
        v.as_bool().ok_or_else(|| err(n, PropKind::Bool))
    }
    pub fn from_int<T: TryFrom<i64>>(v: &Value, n: &str) -> Result<T, PropError> {
        v.as_int()
            .and_then(|i| T::try_from(i).ok())
            .ok_or_else(|| err(n, PropKind::Int))
    }
    pub fn from_float(v: &Value, n: &str) -> Result<f64, PropError> {
        v.as_float().ok_or_else(|| err(n, PropKind::Float))
    }
    pub fn from_str(v: &Value, n: &str) -> Result<String, PropError> {
        match v {
            Value::Str(s) | Value::Ident(s) => Ok(s.clone()),
            Value::Int(_) | Value::Float(_) | Value::Bool(_) => Ok(v.to_text()),
            Value::List(l) => Ok(l.join("\n")),
            _ => Err(err(n, PropKind::Str)),
        }
    }
    pub fn from_ident<E: EnumValue>(v: &Value, n: &str) -> Result<E, PropError> {
        v.as_ident().ok_or_else(|| err(n, PropKind::Ident))
    }
    pub fn from_set<E: EnumValue>(v: &Value, n: &str) -> Result<EnumSet<E>, PropError> {
        v.as_set().ok_or_else(|| err(n, PropKind::Set))
    }
    pub fn from_picture(v: &Value, n: &str) -> Result<Option<crate::graphics::Image>, PropError> {
        match v {
            Value::Picture(p) => Ok(p.clone()),
            Value::Nil => Ok(None),
            _ => Err(err(n, PropKind::Picture)),
        }
    }
    pub fn from_color(v: &Value, n: &str) -> Result<Color, PropError> {
        v.as_color().ok_or_else(|| err(n, PropKind::Color))
    }
    pub fn from_shortcut(v: &Value, n: &str) -> Result<ShortCut, PropError> {
        match v {
            Value::Str(s) | Value::Ident(s) => {
                ShortCut::parse(s).ok_or_else(|| err(n, PropKind::ShortCut))
            }
            // Lazarus streams `ShortCut = 16467` (scCtrl + VK_S).
            Value::Int(i) => ShortCut::from_int(*i).ok_or_else(|| err(n, PropKind::ShortCut)),
            _ => Err(err(n, PropKind::ShortCut)),
        }
    }
    pub fn from_ref(v: &Value, n: &str) -> Result<Option<ComponentId>, PropError> {
        v.as_ref().ok_or_else(|| err(n, PropKind::Ref))
    }
    pub fn from_list(v: &Value, n: &str) -> Result<Vec<String>, PropError> {
        v.as_list().ok_or_else(|| err(n, PropKind::Strings))
    }
    pub fn from_items(v: &Value, n: &str) -> Result<Vec<Vec<(String, Value)>>, PropError> {
        v.as_items()
            .cloned()
            .ok_or_else(|| err(n, PropKind::Collection))
    }
    pub fn from_method(v: &Value, n: &str) -> Result<Option<String>, PropError> {
        v.as_method().ok_or_else(|| err(n, PropKind::Event))
    }
    pub fn enum_idents<E: EnumValue>(_: &E) -> Vec<&'static str> {
        E::ALL.iter().map(|v| v.ident()).collect()
    }
    pub fn set_idents<E: EnumValue>(_: &EnumSet<E>) -> Vec<&'static str> {
        E::ALL.iter().map(|v| v.ident()).collect()
    }
    pub fn to_ident<E: EnumValue>(e: E) -> Value {
        Value::Ident(e.ident().to_string())
    }
    pub fn to_set<E: EnumValue>(s: EnumSet<E>) -> Value {
        Value::Set(s.idents())
    }
    pub fn to_int<T: Into<i64>>(i: T) -> Value {
        Value::Int(i.into())
    }
    pub fn to_str<T: Into<String>>(s: T) -> Value {
        Value::Str(s.into())
    }
    pub fn font_sub(f: &Font) -> &dyn Reflect {
        f
    }
}

// Font is a value sub-object visible to reflection.
crate::published! {
    impl Font {
        Name: Str { get(s) s.name.clone(); set(s, v) s.name = v; }
        Size: Int { get(s) s.size; set(s, v) s.size = v; }
        Color: Color { get(s) s.color; set(s, v) s.color = v; }
        Style: Set { get(s) s.style; set(s, v) s.style = v; }
    }
}

/// Generates a [`Reflect`] implementation.
///
/// ```ignore
/// published! {
///     impl Button {
///         @base ctl;                     // delegate unknown names to self.ctl
///         Caption: Str { get(s) s.caption.clone(); set(s, v) s.set_caption(v); }
///         Default: Bool (default);       // plain field
///         ModalResult: Ident (modal_result);
///         Font: Object (font);           // nested Reflect object
///         OnClick: Event (on_click);     // Event<A> field
///         #[nostore] Computed: Int { get(s) s.calc(); set(s, _v) (); }
///         #[meta(category = "Behavior", description = "Moves focus on Enter")]
///         EnterAsTab: Bool (enter_as_tab);
///     }
/// }
/// ```
///
/// Row attributes: `#[nostore]` (Delphi's `stored False`) and
/// `#[meta(category = .., description = .., browsable = .., default = ..)]`
/// ([`PropMeta`], read only with feature `prop-meta`; costs nothing
/// without it).  `@ext field;` after `@base` names an [`ExtSlot`]: the
/// class also has the extension properties installed for it.
///
/// Field shorthands: `(field)` reads and writes the field directly,
/// `(field, setter)` reads the field and writes through `self.setter(v)`.
#[macro_export]
macro_rules! published {
    // Size matters here: every published class of every program expands
    // this.  A name is looked up once per call in a static name table (one
    // shared, out-of-line search) and dispatched on its index; the
    // functions that only some kinds answer (`sub_object`, `enum_values`,
    // `collection_item`, `bind_event`) get arms for those kinds only, and
    // the provided path helpers are thin calls into shared `dyn` code
    // instead of one copy per class.
    (impl $ty:ty { $(@base $($base:ident).+;)? $(@ext $ext:ident;)? $( $(#[$attr:ident $(($($args:tt)*))?])* $name:ident : $kind:ident $body:tt $(;)? )* }) => {
        impl $crate::reflect::Reflect for $ty {
            $( #[cfg_attr(any(), doc = stringify!($ext))] #[inline(never)] )?
            fn props(&self, out: &mut Vec<$crate::reflect::PropInfo>) {
                $( $crate::reflect::Reflect::props(&self.$($base).+, out); )?
                const __P: &[$crate::reflect::PropInfo] = &[$( $crate::reflect::PropInfo {
                    name: stringify!($name),
                    kind: $crate::reflect::PropKind::$kind,
                    stored: $crate::published!(@stored $($attr)*),
                } ),*];
                out.extend_from_slice(__P);
                $( self.$ext.__props(out); )?
            }
            #[allow(unused_variables, unreachable_code)]
            $( #[cfg_attr(any(), doc = stringify!($ext))] #[inline(never)] )?
            fn get_prop(&self, name: &str) -> Option<$crate::reflect::Value> {
                const __N: &[&str] = &[$(stringify!($name)),*];
                let __i = $crate::reflect::conv::find(__N, name);
                $( $crate::published!(@get_arm $kind, self, __i, __N, $name, $body); )*
                $( if let Some(v) = self.$ext.__get(name) { return Some(v); } )?
                $( return $crate::reflect::Reflect::get_prop(&self.$($base).+, name); )?
                None
            }
            #[allow(unused_variables, unreachable_code)]
            $( #[cfg_attr(any(), doc = stringify!($ext))] #[inline(never)] )?
            fn set_prop(&mut self, name: &str, value: $crate::reflect::Value) -> Result<(), $crate::reflect::PropError> {
                const __N: &[&str] = &[$(stringify!($name)),*];
                let __i = $crate::reflect::conv::find(__N, name);
                $( if __i == (const { $crate::reflect::conv::index_of(__N, stringify!($name)) }) {
                    return $crate::published!(@set $kind, self, value, stringify!($name), $body);
                } )*
                $( if self.$ext.__has(name) { return self.$ext.__set(name, value); } )?
                $( return $crate::reflect::Reflect::set_prop(&mut self.$($base).+, name, value); )?
                Err($crate::reflect::conv::no_such(name))
            }
            #[allow(unused_variables, unreachable_code)]
            $( #[cfg_attr(any(), doc = stringify!($ext))] #[inline(never)] )?
            fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
                const __N: &[&str] = &[$(stringify!($name)),*];
                let __i = $crate::reflect::conv::find(__N, name);
                $( $crate::published!(@enum_arm $kind, self, __i, __N, $name, $body); )*
                $( if let Some(v) = self.$ext.__enum_values(name) { return Some(v); } )?
                $( return $crate::reflect::Reflect::enum_values(&self.$($base).+, name); )?
                None
            }
            #[allow(unused_variables, unreachable_code)]
            fn collection_item(&self, name: &str, index: usize) -> Option<&dyn $crate::reflect::Reflect> {
                const __N: &[&str] = &[$(stringify!($name)),*];
                let __i = $crate::reflect::conv::find(__N, name);
                $( $crate::published!(@item_arm $kind, self, __i, __N, $name, index, $body); )*
                $( return $crate::reflect::Reflect::collection_item(&self.$($base).+, name, index); )?
                None
            }
            #[allow(unused_variables, unreachable_code)]
            fn collection_item_mut(&mut self, name: &str, index: usize) -> Option<&mut dyn $crate::reflect::Reflect> {
                const __N: &[&str] = &[$(stringify!($name)),*];
                let __i = $crate::reflect::conv::find(__N, name);
                $( $crate::published!(@item_mut_arm $kind, self, __i, __N, $name, index, $body); )*
                $( return $crate::reflect::Reflect::collection_item_mut(&mut self.$($base).+, name, index); )?
                None
            }
            #[allow(unused_variables, unreachable_code)]
            fn sub_object(&self, name: &str) -> Option<&dyn $crate::reflect::Reflect> {
                const __N: &[&str] = &[$(stringify!($name)),*];
                let __i = $crate::reflect::conv::find(__N, name);
                $( $crate::published!(@sub_arm $kind, self, __i, __N, $name, $body); )*
                $( return $crate::reflect::Reflect::sub_object(&self.$($base).+, name); )?
                None
            }
            #[allow(unused_variables, unreachable_code)]
            fn sub_object_mut(&mut self, name: &str) -> Option<&mut dyn $crate::reflect::Reflect> {
                const __N: &[&str] = &[$(stringify!($name)),*];
                let __i = $crate::reflect::conv::find(__N, name);
                $( $crate::published!(@sub_mut_arm $kind, self, __i, __N, $name, $body); )*
                $( return $crate::reflect::Reflect::sub_object_mut(&mut self.$($base).+, name); )?
                None
            }
            #[allow(unused_variables, unreachable_code)]
            $( #[cfg_attr(any(), doc = stringify!($ext))] #[inline(never)] )?
            fn bind_event(&mut self, name: &str, handler: $crate::reflect::ErasedHandler)
                -> Result<(), $crate::reflect::PropError> {
                const __N: &[&str] = &[$(stringify!($name)),*];
                let __i = $crate::reflect::conv::find(__N, name);
                $( $crate::published!(@bind_arm $kind, self, __i, __N, $name, handler, $body); )*
                if __i != usize::MAX {
                    return Err($crate::reflect::conv::not_an_event(name));
                }
                $( if self.$ext.__has(name) { return self.$ext.__bind_event(name, handler); } )?
                $( return $crate::reflect::Reflect::bind_event(&mut self.$($base).+, name, handler); )?
                Err($crate::reflect::conv::no_such(name))
            }

            fn prop_list(&self) -> Vec<$crate::reflect::PropInfo> {
                $crate::reflect::conv::prop_list(self)
            }
            fn prop_info(&self, name: &str) -> Option<$crate::reflect::PropInfo> {
                $crate::reflect::conv::prop_info(self, name)
            }
            fn has_prop(&self, name: &str) -> bool {
                $crate::reflect::conv::prop_info(self, name).is_some()
            }
            fn get_path(&self, path: &str) -> Option<$crate::reflect::Value> {
                $crate::reflect::conv::get_path(self, path)
            }
            fn set_path(&mut self, path: &str, value: $crate::reflect::Value) -> Result<(), $crate::reflect::PropError> {
                $crate::reflect::conv::set_path(self, path, value)
            }
            fn assign_from(&mut self, source: &dyn $crate::reflect::Reflect) {
                $crate::reflect::conv::assign_from(self, source)
            } $crate::__ccl_event_binding!([$($($base).+)?] [$($ext)?] $( $name : $kind $body ; )*);
            $crate::__ccl_prop_meta!([$($($base).+)?] [$($ext)?] $( $name [$( $attr ( $($($args)*)? ) )*] ; )*);
        }
    };

    // ---- dispatch arms (statement position; kinds that do not answer a
    // function expand to nothing there) --------------------------------------
    (@get_arm Object, $s:ident, $i:ident, $n:ident, $name:ident, $body:tt) => {};
    (@get_arm $kind:ident, $s:ident, $i:ident, $n:ident, $name:ident, $body:tt) => {
        if $i == (const { $crate::reflect::conv::index_of($n, stringify!($name)) }) {
            return $crate::published!(@get $kind, $s, $body);
        }
    };
    (@enum_arm Ident, $s:ident, $i:ident, $n:ident, $name:ident, $body:tt) => {
        if $i == (const { $crate::reflect::conv::index_of($n, stringify!($name)) }) {
            return $crate::published!(@enum Ident, $s, $body);
        }
    };
    (@enum_arm Set, $s:ident, $i:ident, $n:ident, $name:ident, $body:tt) => {
        if $i == (const { $crate::reflect::conv::index_of($n, stringify!($name)) }) {
            return $crate::published!(@enum Set, $s, $body);
        }
    };
    (@enum_arm $kind:ident, $s:ident, $i:ident, $n:ident, $name:ident, $body:tt) => {};
    (@item_arm Collection, $s:ident, $i:ident, $n:ident, $name:ident, $index:ident, $body:tt) => {
        if $i == (const { $crate::reflect::conv::index_of($n, stringify!($name)) }) {
            return $crate::published!(@item Collection, $s, $index, $body);
        }
    };
    (@item_arm $kind:ident, $s:ident, $i:ident, $n:ident, $name:ident, $index:ident, $body:tt) => {};
    (@item_mut_arm Collection, $s:ident, $i:ident, $n:ident, $name:ident, $index:ident, $body:tt) => {
        if $i == (const { $crate::reflect::conv::index_of($n, stringify!($name)) }) {
            return $crate::published!(@item_mut Collection, $s, $index, $body);
        }
    };
    (@item_mut_arm $kind:ident, $s:ident, $i:ident, $n:ident, $name:ident, $index:ident, $body:tt) => {};
    (@sub_arm Object, $s:ident, $i:ident, $n:ident, $name:ident, $body:tt) => {
        if $i == (const { $crate::reflect::conv::index_of($n, stringify!($name)) }) {
            return $crate::published!(@sub Object, $s, $body);
        }
    };
    (@sub_arm $kind:ident, $s:ident, $i:ident, $n:ident, $name:ident, $body:tt) => {};
    (@sub_mut_arm Object, $s:ident, $i:ident, $n:ident, $name:ident, $body:tt) => {
        if $i == (const { $crate::reflect::conv::index_of($n, stringify!($name)) }) {
            return $crate::published!(@sub_mut Object, $s, $body);
        }
    };
    (@sub_mut_arm $kind:ident, $s:ident, $i:ident, $n:ident, $name:ident, $body:tt) => {};
    (@bind_arm Event, $s:ident, $i:ident, $n:ident, $name:ident, $h:ident, $body:tt) => {
        if $i == (const { $crate::reflect::conv::index_of($n, stringify!($name)) }) {
            return $crate::published!(@bind Event, $s, $h, stringify!($name), $body);
        }
    };
    (@bind_arm $kind:ident, $s:ident, $i:ident, $n:ident, $name:ident, $h:ident, $body:tt) => {};

    (@stored) => { true };
    (@stored nostore $($rest:ident)*) => { false };
    (@stored $other:ident $($rest:ident)*) => { $crate::published!(@stored $($rest)*) };

    // ---- getters ----------------------------------------------------------
    (@get Bool, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::Bool($s.$f)) };
    (@get Int, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::Int($s.$f as i64)) };
    (@get Float, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::Float($s.$f as f64)) };
    (@get Str, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::Str($s.$f.clone().into())) };
    (@get Ident, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::conv::to_ident($s.$f)) };
    (@get Set, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::conv::to_set($s.$f)) };
    (@get Color, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::Color($s.$f)) };
    (@get ShortCut, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::Str($s.$f.to_string())) };
    (@get Ref, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::Ref($s.$f)) };
    (@get Strings, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::List($s.$f.to_vec())) };
    (@get Collection, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::Items($s.$f.to_items())) };
    (@get Event, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::Method($s.$f.handler_name())) };
    (@get Object, $s:ident, ($f:ident $(, $set:ident)?)) => { None };
    (@get Picture, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::Value::Picture($s.$f.clone())) };

    (@get Bool, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::Value::Bool($get)) }};
    (@get Int, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::Value::Int(($get) as i64)) }};
    (@get Float, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::Value::Float(($get) as f64)) }};
    (@get Str, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::conv::to_str($get)) }};
    (@get Ident, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::conv::to_ident($get)) }};
    (@get Set, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::conv::to_set($get)) }};
    (@get Color, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::Value::Color($get)) }};
    (@get ShortCut, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::Value::Str(($get).to_string())) }};
    (@get Ref, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::Value::Ref($get)) }};
    (@get Strings, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::Value::List($get)) }};
    (@get Collection, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::Value::Items($get)) }};
    (@get Event, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::Value::Method($get)) }};
    (@get Object, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => { None };
    (@get Picture, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::Value::Picture($get)) }};

    // ---- setters ----------------------------------------------------------
    (@set $kind:ident, $s:ident, $value:ident, $n:expr, ($f:ident)) => {{
        let v = $crate::published!(@conv $kind, $value, $n)?;
        $crate::published!(@assign $kind, $s, $f, v);
        Ok(())
    }};
    (@set Object, $s:ident, $value:ident, $n:expr, ($f:ident, $m:ident)) => {{
        let _ = (&$s, $value);
        Err($crate::reflect::PropError::ReadOnly($n.to_string()))
    }};
    (@set $kind:ident, $s:ident, $value:ident, $n:expr, ($f:ident, $setter:ident)) => {{
        let v = $crate::published!(@conv $kind, $value, $n)?;
        $s.$setter(v);
        Ok(())
    }};
    (@set $kind:ident, $s:ident, $value:ident, $n:expr, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{
        let $v = $crate::published!(@conv $kind, $value, $n)?;
        let $ss = $s;
        let _ = $set;
        Ok(())
    }};

    (@assign Event, $s:ident, $f:ident, $v:ident) => { $s.$f.set_handler_name($v) };
    (@assign Strings, $s:ident, $f:ident, $v:ident) => { $s.$f.set_from_vec($v) };
    (@assign Collection, $s:ident, $f:ident, $v:ident) => { $s.$f.set_items($v) };
    (@assign Object, $s:ident, $f:ident, $v:ident) => { let _ = $v; };
    (@assign $kind:ident, $s:ident, $f:ident, $v:ident) => { $s.$f = $v };

    (@conv Bool, $value:ident, $n:expr) => { $crate::reflect::conv::from_bool(&$value, $n) };
    (@conv Int, $value:ident, $n:expr) => { $crate::reflect::conv::from_int(&$value, $n) };
    (@conv Float, $value:ident, $n:expr) => { $crate::reflect::conv::from_float(&$value, $n) };
    (@conv Str, $value:ident, $n:expr) => { $crate::reflect::conv::from_str(&$value, $n) };
    (@conv Ident, $value:ident, $n:expr) => { $crate::reflect::conv::from_ident(&$value, $n) };
    (@conv Set, $value:ident, $n:expr) => { $crate::reflect::conv::from_set(&$value, $n) };
    (@conv Color, $value:ident, $n:expr) => { $crate::reflect::conv::from_color(&$value, $n) };
    (@conv ShortCut, $value:ident, $n:expr) => { $crate::reflect::conv::from_shortcut(&$value, $n) };
    (@conv Ref, $value:ident, $n:expr) => { $crate::reflect::conv::from_ref(&$value, $n) };
    (@conv Strings, $value:ident, $n:expr) => { $crate::reflect::conv::from_list(&$value, $n) };
    (@conv Collection, $value:ident, $n:expr) => { $crate::reflect::conv::from_items(&$value, $n) };
    (@conv Event, $value:ident, $n:expr) => { $crate::reflect::conv::from_method(&$value, $n) };
    (@conv Picture, $value:ident, $n:expr) => { $crate::reflect::conv::from_picture(&$value, $n) };
    (@conv Object, $value:ident, $n:expr) => { Err::<(), _>($crate::reflect::PropError::ReadOnly($n.to_string())) };

    // ---- enumeration values -----------------------------------------------
    (@enum Ident, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::conv::enum_idents(&$s.$f)) };
    (@enum Set, $s:ident, ($f:ident $(, $set:ident)?)) => { Some($crate::reflect::conv::set_idents(&$s.$f)) };
    (@enum Ident, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::conv::enum_idents(&($get))) }};
    (@enum Set, $s:ident, { get($g:ident) $get:expr; set($ss:ident, $v:ident) $set:expr; }) => {{ let $g = $s; Some($crate::reflect::conv::set_idents(&($get))) }};
    (@enum $kind:ident, $s:ident, $body:tt) => { None };

    // ---- collection items ---------------------------------------------------
    (@item Collection, $s:ident, $i:ident, ($f:ident $(, $set:ident)?)) => { $s.$f.get($i).map(|x| x as &dyn $crate::reflect::Reflect) };
    (@item $kind:ident, $s:ident, $i:ident, $body:tt) => { None };
    (@item_mut Collection, $s:ident, $i:ident, ($f:ident $(, $set:ident)?)) => { $s.$f.get_mut($i).map(|x| x as &mut dyn $crate::reflect::Reflect) };
    (@item_mut $kind:ident, $s:ident, $i:ident, $body:tt) => { None };

    // ---- sub-objects ------------------------------------------------------
    (@sub Object, $s:ident, ($f:ident $(, $set:ident)?)) => { Some(&$s.$f as &dyn $crate::reflect::Reflect) };
    (@sub $kind:ident, $s:ident, $body:tt) => { None };
    // `Object (field, accessor)`: changes go through `accessor()` (the font
    // clears `ParentFont`, as assigning a `TFont` property does).
    (@sub_mut Object, $s:ident, ($f:ident, $m:ident)) => { Some($s.$m() as &mut dyn $crate::reflect::Reflect) };
    (@sub_mut Object, $s:ident, ($f:ident $(, $set:ident)?)) => { Some(&mut $s.$f as &mut dyn $crate::reflect::Reflect) };
    (@sub_mut $kind:ident, $s:ident, $body:tt) => { None };

    // ---- events -----------------------------------------------------------
    (@bind Event, $s:ident, $h:ident, $n:expr, ($f:ident $(, $set:ident)?)) => { $s.$f.bind_erased($h, $n) };
    (@bind $kind:ident, $s:ident, $h:ident, $n:expr, $body:tt) => { Err($crate::reflect::PropError::TypeMismatch { property: $n.to_string(), expected: $crate::reflect::PropKind::Event }) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::FontStyle;

    #[test]
    fn font_reflection() {
        let mut f = Font::default();
        f.set_prop("Name", Value::Str("Sans".into())).unwrap();
        f.set_prop("Size", Value::Int(12)).unwrap();
        f.set_prop("Style", Value::Set(vec!["fsBold".into()]))
            .unwrap();
        assert_eq!(f.name, "Sans");
        assert_eq!(f.size, 12);
        assert!(f.style.contains(FontStyle::Bold));
        assert_eq!(f.get_prop("Style"), Some(Value::Set(vec!["fsBold".into()])));
        assert_eq!(f.prop_list().len(), 4);
        assert!(matches!(
            f.set_prop("Size", Value::Str("x".into())),
            Err(PropError::TypeMismatch { .. })
        ));
        assert!(matches!(
            f.set_prop("Nope", Value::Nil),
            Err(PropError::NoSuchProperty(_))
        ));
    }

    #[test]
    fn key_props_table_and_registry() {
        assert_eq!(declared_key_props("edit").unwrap()[0], "Text");
        assert!(declared_key_props("NoSuchClassAtAll").is_none());
        assert!(CORE_KEY_PROPS.iter().all(|(_, p)| !p.is_empty()));
        for c in [
            "Edit",
            "Memo",
            "Label",
            "Button",
            "CheckBox",
            "RadioButton",
            "ComboBox",
            "ListBox",
            "TrackBar",
            "ProgressBar",
            "DateEdit",
            "NumberBox",
            "Image",
            "Panel",
            "DataSource",
            "DBGrid",
        ] {
            assert!(declared_key_props(c).is_some(), "{c} has key properties");
        }
        register_key_props("KeyTestPkgClass", &["Alpha", "Beta"]);
        assert_eq!(
            declared_key_props("keytestpkgclass").unwrap(),
            vec!["Alpha", "Beta"]
        );
        register_key_props("KeyTestPkgClass", &["Gamma"]);
        assert_eq!(
            declared_key_props("KeyTestPkgClass").unwrap(),
            vec!["Gamma"]
        );
        // Only properties the object has are key properties.
        let f = Font::default();
        register_key_props("FontLike", &["Size", "Missing", "Name"]);
        assert_eq!(key_props_of(&f, "FontLike"), vec!["Size", "Name"]);
        assert!(key_props_of(&f, "NoSuchClassAtAll").is_empty());
    }

    #[cfg(feature = "prop-meta")]
    #[test]
    fn key_flag_in_published_rows() {
        struct K {
            a: i32,
            b: i32,
        }
        crate::published! {
            impl K {
                A: Int (a);
                #[meta(key = true, description = "the one")]
                B: Int (b);
            }
        }
        let k = K { a: 1, b: 2 };
        assert!(k.prop_meta("B").unwrap().key);
        assert!(k.prop_meta("A").is_none());
        // Flagged rows win over any declaration for the class name.
        register_key_props("K", &["A"]);
        assert_eq!(key_props_of(&k, "K"), vec!["B"]);
        assert!(!std::hint::black_box(PropMeta::EMPTY).key);
        assert!(PropMeta::EMPTY.key(true).key);
    }

    #[test]
    fn value_comparisons() {
        use std::cmp::Ordering::*;
        assert_eq!(
            compare_values(&Value::Int(3), &Value::Float(3.5)),
            Some(Less)
        );
        assert_eq!(
            compare_values(&Value::Str("10".into()), &Value::Int(9)),
            Some(Greater)
        );
        assert_eq!(
            compare_values(&Value::Str("b".into()), &Value::Str("a".into())),
            Some(Greater)
        );
    }

    #[test]
    fn sorting_mixed_values_is_a_total_order() {
        use std::cmp::Ordering::*;
        let big = 1i64 << 53;
        let mut v = vec![
            Value::Str("1a".into()),
            Value::Float(f64::NAN),
            Value::Int(2),
            Value::Str("10".into()),
            Value::Nil,
            Value::Float(1.5),
            Value::Bool(true),
            Value::Float(-0.0),
            Value::Int(0),
            Value::Ident("b".into()),
            Value::Float(f64::INFINITY),
            Value::Int(i64::MAX),
        ];
        // Every pair agrees both ways and every triple is transitive.
        let more = [
            Value::Int(big + 1),
            Value::Float(big as f64),
            Value::Int(big),
            Value::Float(0.0),
            Value::Bool(false),
        ];
        let all: Vec<Value> = v.iter().chain(&more).cloned().collect();
        for x in &all {
            for y in &all {
                assert_eq!(value_cmp(x, y), value_cmp(y, x).reverse(), "{x:?} {y:?}");
                for z in &all {
                    if value_cmp(x, y) != Greater && value_cmp(y, z) != Greater {
                        assert_ne!(value_cmp(x, z), Greater, "{x:?} {y:?} {z:?}");
                    }
                }
            }
        }
        v.sort_by(value_cmp);
        assert!(matches!(v[0], Value::Nil));
        assert!(matches!(
            (&v[1], &v[2]),
            (Value::Float(_), Value::Int(0)) | (Value::Int(0), Value::Float(_))
        ));
        assert_eq!(
            (&v[3], &v[4], &v[5], &v[6]),
            (
                &Value::Float(1.5),
                &Value::Int(2),
                &Value::Int(i64::MAX),
                &Value::Float(f64::INFINITY)
            )
        );
        assert!(matches!(v[7], Value::Float(f) if f.is_nan()));
        assert_eq!(
            (&v[8], &v[9], &v[10], &v[11]),
            (
                &Value::Bool(true),
                &Value::Str("10".into()),
                &Value::Str("1a".into()),
                &Value::Ident("b".into())
            )
        );
    }
}
