//! The designer's binding workflow (FireMonkey's LiveBindings on native
//! controls): any property of any control bound to any source.
//!
//! * "Bind..." on a property row of the Object Inspector opens
//!   [`bind_dialog`]: the source (data sources, binding sources, datasets,
//!   any other component of the form), the field or property path (or a
//!   template, `{FirstName} {LastName}`), the mode and the format.  OK makes
//!   a `Binding` owned by the form, named `Bind<Target><Property>`
//!   ([`DesignSurface::add_binding`], one undo step).
//! * Bound rows are marked in the inspector ([`bound_properties`]); their
//!   menu edits or removes the binding.
//! * Bindings are not drawn on the form: the Structure view groups them
//!   under "Bindings" ([`is_binding_class`]).
//! * A dataset field dropped on the form ([`DesignSurface::drop_fields`]):
//!   a label, a plain control by the field's kind and a binding to it
//!   through a `DataSource`.
//! * [`overview`]: every binding of the form, one line each.
//!
//! Classes are reached by name and through reflection, so `ListBinding`
//! needs nothing here but its published properties.  Design-time only.

use ccl::app::App;
use ccl::component::{ComponentId, ComponentStateFlag};
use ccl::forms::Form;
use ccl::reflect::{PropKind, Reflect, Value};
use ccl::stdctrls::{Button, ComboBox, ComboBoxStyle, Edit, Label, ListBox};
use ccl::types::*;

use super::DesignSurface;
use super::fields_editor::{self as fe, Kind};

/// The classes that bind (kept off the form surface, grouped in the
/// Structure view).
pub const BINDING_CLASSES: &[&str] = &["Binding", "ListBinding"];

pub fn is_binding_class(class: &str) -> bool {
    BINDING_CLASSES
        .iter()
        .any(|c| c.eq_ignore_ascii_case(class))
}

pub fn is_binding(app: &App, id: ComponentId) -> bool {
    app.get_dyn(id)
        .is_some_and(|c| is_binding_class(c.class_name()))
}

/// Whether a property of `kind` can be a binding's target.
pub fn bindable_kind(kind: PropKind) -> bool {
    matches!(
        kind,
        PropKind::Bool
            | PropKind::Int
            | PropKind::Float
            | PropKind::Str
            | PropKind::Ident
            | PropKind::Color
            | PropKind::ShortCut
            | PropKind::Set
            | PropKind::Strings
            | PropKind::Picture
            | PropKind::Ref
    )
}

fn ref_prop(app: &App, id: ComponentId, name: &str) -> Option<ComponentId> {
    app.get_dyn(id)?.get_prop(name)?.as_ref().flatten()
}

fn text_prop(app: &App, id: ComponentId, name: &str) -> String {
    app.get_dyn(id)
        .and_then(|c| c.get_prop(name))
        .map(|v| v.to_text())
        .unwrap_or_default()
}

fn name_of(app: &App, id: Option<ComponentId>) -> String {
    id.and_then(|i| app.get_dyn(i))
        .map(|c| c.name().to_string())
        .unwrap_or_default()
}

/// The `Binding`s and `ListBinding`s of form `root`, in creation order.
pub fn form_bindings(app: &App, root: ComponentId) -> Vec<ComponentId> {
    app.registry
        .owned_by(root)
        .into_iter()
        .filter(|id| is_binding(app, *id))
        .collect()
}

/// DESIGN-18: the bindings whose `Target` is one of `ids` or a control
/// inside one (they go with the control).  Inherited ones are left alone.
pub(super) fn bindings_of_targets(
    app: &App,
    root: ComponentId,
    ids: &[ComponentId],
) -> Vec<ComponentId> {
    let mut targets: Vec<ComponentId> = Vec::new();
    for id in ids {
        targets.push(*id);
        targets.extend(app.descendants(*id));
    }
    form_bindings(app, root)
        .into_iter()
        .filter(|b| ref_prop(app, *b, "Target").is_some_and(|t| targets.contains(&t)))
        .filter(|b| super::inherit::refuse_delete(app, &[*b]).is_none())
        .collect()
}

/// The bound properties of `target`: `(property, binding)`; a list a
/// `ListBinding` fills shows as its `Items`.
pub fn bound_properties(app: &App, target: ComponentId) -> Vec<(String, ComponentId)> {
    let Some(owner) = app.get_dyn(target).and_then(|c| c.owner()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for b in form_bindings(app, owner) {
        if ref_prop(app, b, "Target") != Some(target) {
            continue;
        }
        let list = app
            .get_dyn(b)
            .is_some_and(|c| c.class_name() == "ListBinding");
        let prop = if list {
            ["Items", "Cells", "Columns"]
                .into_iter()
                .find(|p| app.get_dyn(target).is_some_and(|c| c.has_prop(p)))
                .unwrap_or("Items")
                .to_string()
        } else {
            text_prop(app, b, "TargetProperty")
        };
        if !prop.is_empty() {
            out.push((prop, b));
        }
    }
    out
}

/// The `Binding` that sets `target.property`.
pub fn binding_for(app: &App, target: ComponentId, property: &str) -> Option<ComponentId> {
    bound_properties(app, target)
        .into_iter()
        .find(|(p, _)| p.eq_ignore_ascii_case(property))
        .map(|(_, b)| b)
}

/// What a binding shows: `Source.SourcePath -> Target.TargetProperty
/// (Mode)`, a list binding `Source[DisplayPath] -> Target (list)`.
pub fn describe(app: &App, b: ComponentId) -> String {
    let Some(c) = app.get_dyn(b) else {
        return String::new();
    };
    let source = name_of(app, ref_prop(app, b, "Source"));
    let source = if source.is_empty() {
        "(no source)".to_string()
    } else {
        source
    };
    let target = name_of(app, ref_prop(app, b, "Target"));
    let target = if target.is_empty() {
        "(no target)".to_string()
    } else {
        target
    };
    if c.class_name() == "ListBinding" {
        return format!(
            "{source}[{}] -> {target} (list)",
            text_prop(app, b, "DisplayPath")
        );
    }
    let path = text_prop(app, b, "SourcePath");
    let mode = text_prop(app, b, "Mode");
    let mode = mode.strip_prefix("bm").unwrap_or(&mode).to_string();
    let from = if path.is_empty() {
        source
    } else {
        format!("{source}.{path}")
    };
    format!(
        "{from} -> {target}.{} ({mode})",
        text_prop(app, b, "TargetProperty")
    )
}

/// The bindings overview: each binding of `root` and its line.
pub fn overview(app: &App, root: ComponentId) -> Vec<(ComponentId, String)> {
    form_bindings(app, root)
        .into_iter()
        .map(|b| (b, describe(app, b)))
        .collect()
}

/// Whether `id` is a data source, a binding source or a dataset (listed
/// first as sources).
fn is_data_source(app: &App, id: ComponentId) -> bool {
    app.get_dyn(id).is_some_and(|c| {
        c.as_data_set().is_some() || matches!(c.class_name(), "DataSource" | "BindingSource")
    })
}

/// The components a binding of `target` can read: data sources, binding
/// sources and datasets first, then the form and its other components
/// (not bindings, not the target).
pub fn source_candidates(app: &App, root: ComponentId, target: ComponentId) -> Vec<String> {
    let mut ids = vec![root];
    ids.extend(app.registry.owned_by(root));
    let ids: Vec<ComponentId> = ids
        .into_iter()
        .filter(|id| {
            *id != target
                && !is_binding(app, *id)
                && app.get_dyn(*id).is_some_and(|c| !c.name().is_empty())
        })
        .collect();
    let (mut data, rest): (Vec<ComponentId>, Vec<ComponentId>) =
        ids.into_iter().partition(|id| is_data_source(app, *id));
    data.extend(rest);
    data.into_iter().map(|id| name_of(app, Some(id))).collect()
}

/// The dataset behind `source`: itself, or a `DataSource`'s `DataSet`.
pub fn data_set_of(app: &App, source: ComponentId) -> Option<ComponentId> {
    let c = app.get_dyn(source)?;
    if c.as_data_set().is_some() {
        return Some(source);
    }
    (c.class_name() == "DataSource")
        .then(|| ref_prop(app, source, "DataSet"))
        .flatten()
}

/// The field names of dataset `ds`: its storage's and its persistent ones.
pub fn data_set_field_names(app: &App, ds: ComponentId) -> Vec<String> {
    let mut out: Vec<String> = ccl::db::data_set_fields(app, ds)
        .map(|f| f.into_iter().map(|f| f.name).collect())
        .unwrap_or_default();
    for kind in [Kind::Fields, Kind::FieldDefs] {
        if app.get_dyn(ds).is_some_and(|c| c.has_prop(kind.property())) {
            for n in fe::field_names(app, ds, kind) {
                if !n.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&n)) {
                    out.push(n);
                }
            }
        }
    }
    out
}

/// What `SourcePath` can name for `source`: a dataset's (or a data
/// source's dataset's) fields, a binding source's item properties, or the
/// component's property paths.  A template can always be typed.
pub fn path_candidates(app: &App, source: ComponentId) -> Vec<String> {
    if let Some(ds) = data_set_of(app, source) {
        let mut out = data_set_field_names(app, ds);
        if app
            .get_dyn(source)
            .is_some_and(|c| c.class_name() == "DataSource")
        {
            for n in ccl::db::schema(app, source) {
                if !out.iter().any(|o| o.eq_ignore_ascii_case(&n)) {
                    out.push(n);
                }
            }
        }
        return out;
    }
    if let Some(bs) = app.get::<ccl::binding::BindingSource>(source) {
        let mut v: Vec<String> = bs
            .data_source()
            .map(|l| {
                l.item_props()
                    .into_iter()
                    .filter(|p| bindable_kind(p.kind))
                    .map(|p| p.name.to_string())
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by_key(|s| s.to_ascii_lowercase());
        return v;
    }
    app.get_dyn(source)
        .map(|c| super::editors2::binding::property_paths(c.as_component() as &dyn Reflect))
        .unwrap_or_default()
}

/// The `Mode`s a binding takes (`bmTwoWay` first).
pub fn modes(app: &App) -> Vec<String> {
    let v: Vec<String> = app
        .classes
        .construct("Binding")
        .and_then(|b| {
            b.enum_values("Mode")
                .map(|v| v.iter().map(|s| s.to_string()).collect())
        })
        .unwrap_or_default();
    if v.is_empty() {
        ["bmTwoWay", "bmOneWay", "bmOneTime", "bmOneWayToSource"]
            .map(String::from)
            .to_vec()
    } else {
        v
    }
}

/// A binding's name: `Bind<Target><Property>` (`BindEdit1Text`), made
/// unique on the form.
pub fn binding_name(app: &App, root: ComponentId, target: ComponentId, property: &str) -> String {
    let prop: String = property
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let base = format!("Bind{}{prop}", name_of(app, Some(target)));
    let taken = |n: &str| {
        app.find_component(root, n).is_some()
            || app
                .get_dyn(root)
                .is_some_and(|c| c.name().eq_ignore_ascii_case(n))
    };
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|i| format!("{base}{i}"))
        .find(|n| !taken(n))
        .unwrap_or(base)
}

/// What the Bind dialog sets on a binding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BindSpec {
    /// The source's name (a component of the form, or the form).
    pub source: String,
    /// `SourcePath`: a field, a property path or a template.
    pub path: String,
    /// `Mode` (`bmTwoWay`; empty: the default).
    pub mode: String,
    pub format: String,
}

impl BindSpec {
    /// The spec of binding `b`.
    pub fn of(app: &App, b: ComponentId) -> BindSpec {
        BindSpec {
            source: name_of(app, ref_prop(app, b, "Source")),
            path: text_prop(app, b, "SourcePath"),
            mode: text_prop(app, b, "Mode"),
            format: text_prop(app, b, "FormatString"),
        }
    }
}

/// A component of `root` (or `root`) by name.
fn resolve(app: &App, root: ComponentId, name: &str) -> Option<ComponentId> {
    super::inspector::resolve_ref(app, root, name)
}

/// The properties of `spec`, as text for [`super::inspector::apply`].
fn spec_props(spec: &BindSpec) -> Vec<(String, String)> {
    let mut v = vec![
        ("Source".to_string(), spec.source.trim().to_string()),
        ("SourcePath".to_string(), spec.path.clone()),
        ("FormatString".to_string(), spec.format.clone()),
    ];
    if !spec.mode.trim().is_empty() {
        v.push(("Mode".to_string(), spec.mode.trim().to_string()));
    }
    v
}

/// The control a dropped field gets: its class and bound property.
pub fn control_for_field(kind: ccl::db::FieldKind, memo: bool) -> (&'static str, &'static str) {
    use ccl::db::FieldKind;
    match kind {
        FieldKind::Boolean => ("CheckBox", "Checked"),
        FieldKind::Integer => ("SpinEdit", "Value"),
        FieldKind::Blob => ("Image", "Picture"),
        FieldKind::Text if memo => ("Memo", "Lines"),
        _ => ("Edit", "Text"),
    }
}

/// What dropping a field made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldDrop {
    /// The caption (`None` for a check box: its own caption says it).
    pub label: Option<ComponentId>,
    pub control: ComponentId,
    pub binding: ComponentId,
}

/// A field of `ds` as a dropped control needs it: its kind, whether it
/// is a memo, and its caption (`DisplayLabel`, else its name).
fn field_info(
    app: &App,
    ds: ComponentId,
    field: &str,
) -> Option<(ccl::db::FieldKind, bool, String)> {
    let same = |n: &str| n.eq_ignore_ascii_case(field);
    let has = |p: &str| app.get_dyn(ds).is_some_and(|c| c.has_prop(p));
    let persistent: Vec<Vec<(String, Value)>> = if has("Fields") {
        fe::items(app, ds, Kind::Fields)
    } else {
        Vec::new()
    };
    let defs: Vec<Vec<(String, Value)>> = if has("FieldDefs") {
        fe::items(app, ds, Kind::FieldDefs)
    } else {
        Vec::new()
    };
    let pf = persistent.iter().find(|i| same(&fe::text(i, "FieldName")));
    let def = defs.iter().find(|i| same(&fe::text(i, "Name")));
    let stored = ccl::db::data_set_fields(app, ds)
        .ok()
        .and_then(|f| f.into_iter().find(|f| same(&f.name)));
    let type_of = |item: Option<&Vec<(String, Value)>>| {
        item.map(|i| fe::text(i, "DataType"))
            .filter(|t| !t.is_empty())
    };
    let data_type = type_of(def).or_else(|| type_of(pf));
    if stored.is_none() && pf.is_none() && def.is_none() {
        return None;
    }
    let kind = match (&stored, &data_type) {
        (Some(f), _) => f.kind,
        (None, Some(t)) => {
            ccl::db::FieldType::from_ident(t).map_or(ccl::db::FieldKind::Text, |t| t.kind())
        }
        _ => ccl::db::FieldKind::Text,
    };
    let memo = data_type
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("ftMemo"));
    let name = stored
        .map(|f| f.name)
        .or_else(|| pf.map(|i| fe::text(i, "FieldName")))
        .or_else(|| def.map(|i| fe::text(i, "Name")))
        .unwrap_or_else(|| field.to_string());
    let caption = pf
        .map(|i| fe::text(i, "DisplayLabel"))
        .filter(|l| !l.is_empty())
        .unwrap_or(name);
    Some((kind, memo, caption))
}

impl DesignSurface {
    /// Makes component `class` named like the palette does, owned by the
    /// form, in `parent` at `p` (root client coordinates) when a control.
    /// No undo step of its own.
    fn insert_designed(
        &mut self,
        app: &mut App,
        class: &str,
        parent: Option<ComponentId>,
        p: Point,
    ) -> Result<ComponentId, String> {
        let root = self.root();
        let mut comp = app
            .classes
            .construct(class)
            .ok_or_else(|| format!("Unknown class {class}."))?;
        comp.base_mut().name = self.unique_name(app, class);
        comp.base_mut().state.include(ComponentStateFlag::Designing);
        let id = app.insert_boxed(comp, Some(root));
        if let Some(parent) = parent.filter(|_| app.control(id).is_some()) {
            let pr = super::client_in_root(app, root, parent);
            app.set_parent(id, Some(parent));
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut()
                    .set_position((p.x - pr.left).max(0), (p.y - pr.top).max(0));
            }
        } else if let Some(c) = app.get_dyn_mut(id) {
            c.base_mut().set_design_position(p);
        }
        Ok(id)
    }

    /// Sets the textual properties `props` of `id` (no undo step).
    fn apply_all(
        &mut self,
        app: &mut App,
        id: ComponentId,
        props: &[(String, String)],
    ) -> Result<(), String> {
        let root = self.root();
        for (p, t) in props {
            super::inspector::apply(app, root, id, p, t).map_err(|e| format!("{p}: {e}"))?;
        }
        Ok(())
    }

    /// Binds `target.property` as `spec` says: a new `Binding` owned by
    /// the form, named `Bind<Target><Property>`; one undo step.
    pub fn add_binding(
        &mut self,
        app: &mut App,
        target: ComponentId,
        property: &str,
        spec: &BindSpec,
    ) -> Result<ComponentId, String> {
        let root = self.root();
        if spec.source.trim().is_empty() || resolve(app, root, &spec.source).is_none() {
            return Err(format!(
                "Pick the source of {property} (no component named '{}').",
                spec.source.trim()
            ));
        }
        if super::inspector::kind_of(app, target, property).is_none() {
            return Err(format!(
                "{} has no property {property}.",
                name_of(app, Some(target))
            ));
        }
        let name = binding_name(app, root, target, property);
        self.checkpoint(app);
        let id = match self.insert_designed(app, "Binding", None, Point::default()) {
            Ok(id) => id,
            Err(e) => {
                self.drop_checkpoint();
                return Err(e);
            }
        };
        if let Some(c) = app.get_dyn_mut(id) {
            c.base_mut().set_name(&name);
        }
        let mut props = vec![
            ("Target".to_string(), name_of(app, Some(target))),
            ("TargetProperty".to_string(), property.to_string()),
        ];
        props.extend(spec_props(spec));
        if let Err(e) = self.apply_all(app, id, &props) {
            app.destroy(id);
            self.drop_checkpoint();
            return Err(e);
        }
        self.after_change(app);
        ccl::fire!(self.on_component_created, app, self, &mut id.clone());
        Ok(id)
    }

    /// Changes binding `b` to `spec`; one undo step.
    pub fn update_binding(
        &mut self,
        app: &mut App,
        b: ComponentId,
        spec: &BindSpec,
    ) -> Result<(), String> {
        if spec.source.trim().is_empty() || resolve(app, self.root(), &spec.source).is_none() {
            return Err(format!(
                "Pick the source (no component named '{}').",
                spec.source.trim()
            ));
        }
        self.set_properties(app, b, &spec_props(spec))
    }

    /// Removes binding `b`; one undo step.
    pub fn remove_binding(&mut self, app: &mut App, b: ComponentId) -> Result<(), String> {
        if !is_binding(app, b) {
            return Err("not a binding".into());
        }
        self.delete_component(app, b);
        match self.designer.last_error.clone() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// The `DataSource` of the form that shows dataset `ds`.
    fn data_source_for(&self, app: &App, ds: ComponentId) -> Option<ComponentId> {
        app.registry.owned_by(self.root()).into_iter().find(|id| {
            app.get_dyn(*id)
                .is_some_and(|c| c.class_name() == "DataSource")
                && ref_prop(app, *id, "DataSet") == Some(ds)
        })
    }

    /// Drops field `field` of `source` (a dataset or a `DataSource`) at
    /// `p` (root client coordinates); see [`drop_fields`](Self::drop_fields).
    pub fn drop_field(
        &mut self,
        app: &mut App,
        source: ComponentId,
        field: &str,
        p: Point,
    ) -> Result<FieldDrop, String> {
        self.drop_fields(app, source, &[field.to_string()], p)
            .map(|mut v| v.remove(0))
    }

    /// Drops the fields `fields` of `source` (a dataset or a `DataSource`)
    /// at `p`, one under the other: each a label with its `DisplayLabel`, a
    /// plain control by its kind (text: `Edit`, memo: `Memo`, integer:
    /// `SpinEdit`, boolean: `CheckBox`, blob: `Image`) and a `Binding` to
    /// the field through the dataset's `DataSource` (made when the form has
    /// none).  One undo step.
    pub fn drop_fields(
        &mut self,
        app: &mut App,
        source: ComponentId,
        fields: &[String],
        p: Point,
    ) -> Result<Vec<FieldDrop>, String> {
        let ds = data_set_of(app, source)
            .ok_or("Drop a field of a dataset, or of a DataSource with a DataSet.")?;
        let infos: Vec<(String, (ccl::db::FieldKind, bool, String))> = fields
            .iter()
            .map(|f| {
                field_info(app, ds, f)
                    .map(|i| (f.clone(), i))
                    .ok_or_else(|| format!("{} has no field {f}.", name_of(app, Some(ds))))
            })
            .collect::<Result<_, _>>()?;
        if infos.is_empty() {
            return Ok(Vec::new());
        }
        let root = self.root();
        let parent = self
            .drop_parent(app, "edit", true, p)
            .ok()
            .flatten()
            .unwrap_or(root);
        self.checkpoint(app);
        let before: Vec<ComponentId> = app.registry.owned_by(root);
        let r = (|| -> Result<Vec<FieldDrop>, String> {
            // A data module's dataset: the module's own data source when it
            // has one (`ShopData.CustomersSource`).
            let module = app
                .get_dyn(ds)
                .and_then(|c| c.base().owner())
                .filter(|o| *o != root);
            let ds_source = match app.get_dyn(source).map(|c| c.class_name()) {
                Some("DataSource") => source,
                _ => match self
                    .data_source_for(app, ds)
                    .or_else(|| module.and_then(|m| super::dbmodule::source_of(app, m, ds)))
                {
                    Some(s) => s,
                    None => {
                        let at = if module.is_some() {
                            Point::new(super::dbmodule::GRID_LEFT, super::dbmodule::GRID_TOP)
                        } else {
                            app.get_dyn(ds)
                                .map(|c| c.base().design_position())
                                .unwrap_or_default()
                        };
                        let s = self.insert_designed(
                            app,
                            "DataSource",
                            None,
                            Point::new(at.x + super::NON_VISUAL_BOX + 24, at.y),
                        )?;
                        let dsn = super::inspector::ref_name(app, root, ds);
                        self.apply_all(app, s, &[("DataSet".to_string(), dsn)])?;
                        s
                    }
                },
            };
            let source_name = super::inspector::ref_name(app, root, ds_source);
            let mut out = Vec::new();
            let mut y = p.y;
            for (field, (kind, memo, caption)) in &infos {
                let (class, prop) = control_for_field(*kind, *memo);
                let label = if class == "CheckBox" {
                    None
                } else {
                    let l =
                        self.insert_designed(app, "Label", Some(parent), Point::new(p.x, y + 4))?;
                    self.apply_all(app, l, &[("Caption".to_string(), format!("{caption}:"))])?;
                    Some(l)
                };
                let cx = if label.is_some() { p.x + 100 } else { p.x };
                let control = self.insert_designed(app, class, Some(parent), Point::new(cx, y))?;
                if class == "CheckBox" {
                    self.apply_all(app, control, &[("Caption".to_string(), caption.clone())])?;
                }
                let h = app.control(control).map_or(25, |c| c.ctl().height());
                let target = name_of(app, Some(control));
                let binding = self.insert_designed(app, "Binding", None, Point::default())?;
                let bname = binding_name(app, root, control, prop);
                if let Some(c) = app.get_dyn_mut(binding) {
                    c.base_mut().set_name(&bname);
                }
                let mode = if class == "Image" {
                    "bmOneWay"
                } else {
                    "bmTwoWay"
                };
                self.apply_all(
                    app,
                    binding,
                    &[
                        ("Source".into(), source_name.clone()),
                        ("SourcePath".into(), field.clone()),
                        ("Target".into(), target),
                        ("TargetProperty".into(), prop.into()),
                        ("Mode".into(), mode.into()),
                    ],
                )?;
                out.push(FieldDrop {
                    label,
                    control,
                    binding,
                });
                y += h.max(23) + 8;
            }
            Ok(out)
        })();
        match r {
            Ok(out) => {
                self.designer.selection = out.iter().map(|d| d.control).collect();
                self.after_change(app);
                ccl::fire!(self.on_selection_change, app, self, &mut ());
                Ok(out)
            }
            Err(e) => {
                for id in app.registry.owned_by(root) {
                    if !before.contains(&id) {
                        app.destroy(id);
                    }
                }
                self.drop_checkpoint();
                Err(e)
            }
        }
    }

    /// Where dropped fields go when no point is given: under the lowest
    /// control of the form, at the left.
    pub fn field_drop_point(&self, app: &App) -> Point {
        let root = self.root();
        let me = self.me();
        let bottom = app
            .control(root)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default()
            .into_iter()
            .filter(|k| *k != me && app.get_dyn(*k).is_some_and(|x| x.owner() == Some(root)))
            .map(|k| super::bounds_in_root(app, root, k).bottom)
            .max()
            .unwrap_or(0);
        self.designer.snap_point(Point::new(16, bottom + 12))
    }
}

// ---- dialogs ------------------------------------------------------------

/// A dialog form `w` x `h` with OK and Cancel at the bottom right; the
/// form and its OK button.
fn dialog_form(
    app: &mut App,
    title: &str,
    w: i32,
    h: i32,
    ok_caption: &str,
) -> (ComponentId, ComponentId) {
    let f = app.create_form::<Form>();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(w, h);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let me = f.id();
    let cw = app.control(me).map_or(w, |c| c.client_width());
    let ch = app.control(me).map_or(h, |c| c.client_height());
    let mut ok = me;
    for (caption, result, x) in [
        (ok_caption, ModalResult::Ok, cw - 184),
        ("Cancel", ModalResult::Cancel, cw - 92),
    ] {
        if caption.is_empty() {
            continue;
        }
        let b = app.create_control::<Button>(Some(me), me);
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, ch - 38, 82, 26);
        if result == ModalResult::Ok {
            ok = b.id();
        }
    }
    (me, ok)
}

fn label(app: &mut App, form: ComponentId, caption: &str, x: i32, y: i32, w: i32) -> ComponentId {
    let l = app.create_control::<Label>(Some(form), form);
    app[l].set_caption(caption);
    app[l].ctl.set_bounds(x, y, w, 20);
    l.id()
}

fn combo(
    app: &mut App,
    form: ComponentId,
    style: ComboBoxStyle,
    x: i32,
    y: i32,
    w: i32,
) -> ComponentId {
    let c = app.create_control::<ComboBox>(Some(form), form);
    let cb = app.get_mut::<ComboBox>(c).unwrap();
    cb.style = style;
    cb.drop_down_count = 16;
    cb.ctl.set_bounds(x, y, w, 23);
    c.id()
}

/// The text of a combo box: its selected item, or what was typed.
fn combo_text(app: &App, id: ComponentId) -> String {
    let Some(c) = app.get::<ComboBox>(id) else {
        return String::new();
    };
    match usize::try_from(c.item_index())
        .ok()
        .and_then(|i| c.items().as_slice().get(i))
    {
        Some(s) if c.style == ComboBoxStyle::DropDownList || c.text().is_empty() => s.clone(),
        _ => c.text().to_string(),
    }
}

fn select_text(app: &mut App, id: ComponentId, text: &str) {
    if let Some(c) = app.get_mut::<ComboBox>(id) {
        let i = c
            .items()
            .as_slice()
            .iter()
            .position(|s| s.eq_ignore_ascii_case(text))
            .map_or(-1, |i| i as i32);
        c.set_item_index(i);
        if c.style != ComboBoxStyle::DropDownList {
            c.set_text(text);
        }
    }
}

/// Fills the path box with what `source` (by name) offers, keeping what
/// was typed.
fn refill_paths(app: &mut App, root: ComponentId, source: &str, path_box: ComponentId) {
    let items = resolve(app, root, source)
        .map(|s| path_candidates(app, s))
        .unwrap_or_default();
    if let Some(c) = app.get_mut::<ComboBox>(path_box) {
        let typed = c.text().to_string();
        if c.items().as_slice() != items.as_slice() {
            c.items_mut().set_from_vec(items);
        }
        c.set_text(typed);
    }
}

/// The Bind dialog's controls (built by [`bind_dialog`], shown by
/// [`run_bind_dialog`]).
#[derive(Clone, Copy, Debug)]
pub struct BindDialog {
    pub form: ComponentId,
    pub root: ComponentId,
    pub target: ComponentId,
    /// The source (a fixed list).
    pub source: ComponentId,
    /// The field, path or template (typed or picked).
    pub path: ComponentId,
    pub mode: ComponentId,
    pub format: ComponentId,
    pub ok: ComponentId,
}

impl BindDialog {
    /// What the dialog says now.
    pub fn spec(&self, app: &App) -> BindSpec {
        BindSpec {
            source: combo_text(app, self.source),
            path: combo_text(app, self.path).trim().to_string(),
            mode: combo_text(app, self.mode),
            format: app
                .get::<Edit>(self.format)
                .map(|e| e.text().to_string())
                .unwrap_or_default(),
        }
    }

    /// Picks source `name` (its fields and paths fill the path box).
    pub fn set_source(&self, app: &mut App, name: &str) {
        select_text(app, self.source, name);
        refill_paths(app, self.root, name, self.path);
    }

    pub fn set_path(&self, app: &mut App, path: &str) {
        select_text(app, self.path, path);
    }

    pub fn set_mode(&self, app: &mut App, mode: &str) {
        select_text(app, self.mode, mode);
    }

    pub fn set_format(&self, app: &mut App, format: &str) {
        if let Some(e) = app.get_mut::<Edit>(self.format) {
            e.set_text(format);
        }
    }

    /// The items of the path box (the source's fields or properties).
    pub fn path_items(&self, app: &App) -> Vec<String> {
        app.get::<ComboBox>(self.path)
            .map(|c| c.items().as_slice().to_vec())
            .unwrap_or_default()
    }

    pub fn source_items(&self, app: &App) -> Vec<String> {
        app.get::<ComboBox>(self.source)
            .map(|c| c.items().as_slice().to_vec())
            .unwrap_or_default()
    }
}

/// Builds (does not show) the Bind dialog of `target.property` on form
/// `root`, filled from binding `existing` when it is edited.
pub fn bind_dialog(
    app: &mut App,
    root: ComponentId,
    target: ComponentId,
    property: &str,
    existing: Option<ComponentId>,
) -> BindDialog {
    let tname = name_of(app, Some(target));
    let title = if existing.is_some() {
        "Edit Binding"
    } else {
        "Bind"
    };
    let (form, ok) = dialog_form(
        app,
        &format!("{title} - {tname}.{property}"),
        440,
        252,
        "OK",
    );
    label(
        app,
        form,
        &format!("{tname}.{property} shows:"),
        12,
        12,
        400,
    );
    label(app, form, "&Source:", 12, 44, 96);
    let source = combo(app, form, ComboBoxStyle::DropDownList, 112, 40, 300);
    label(app, form, "&Field / path:", 12, 76, 96);
    let path = combo(app, form, ComboBoxStyle::DropDown, 112, 72, 300);
    if let Some(c) = app.get_mut::<ComboBox>(path) {
        c.set_text_hint("Field, Address.City or {FirstName} {LastName}");
    }
    label(app, form, "&Mode:", 12, 108, 96);
    let mode = combo(app, form, ComboBoxStyle::DropDownList, 112, 104, 180);
    label(app, form, "F&ormat:", 12, 140, 96);
    let format = app.create_control::<Edit>(Some(form), form);
    app[format].text_hint = "{0:N2}, #,##0.00 or Hello %s".into();
    app[format].ctl.set_bounds(112, 136, 300, 23);
    let format = format.id();
    let d = BindDialog {
        form,
        root,
        target,
        source,
        path,
        mode,
        format,
        ok,
    };
    let sources = source_candidates(app, root, target);
    let modes = modes(app);
    if let Some(c) = app.get_mut::<ComboBox>(source) {
        c.items_mut().set_from_vec(sources.clone());
    }
    if let Some(c) = app.get_mut::<ComboBox>(mode) {
        c.items_mut().set_from_vec(modes.clone());
    }
    let spec = match existing {
        Some(b) => BindSpec::of(app, b),
        // A data source or binding source when the form has one.
        None => BindSpec {
            source: sources
                .iter()
                .find(|s| resolve(app, root, s).is_some_and(|id| is_data_source(app, id)))
                .cloned()
                .unwrap_or_default(),
            ..Default::default()
        },
    };
    d.set_source(app, &spec.source);
    d.set_path(app, &spec.path);
    d.set_mode(
        app,
        if spec.mode.is_empty() {
            modes.first().map_or("bmTwoWay", |m| m.as_str())
        } else {
            &spec.mode
        },
    );
    d.set_format(app, &spec.format);
    // Another source: its fields and paths.
    let refill = move |app: &mut App, sender: &mut dyn ccl::component::Component| {
        let name = sender
            .downcast_ref::<ComboBox>()
            .and_then(|c| {
                usize::try_from(c.item_index())
                    .ok()
                    .and_then(|i| c.items().as_slice().get(i).cloned())
            })
            .unwrap_or_default();
        refill_paths(app, root, &name, path);
    };
    if let Some(c) = app.get_mut::<ComboBox>(source) {
        c.on_select.set(move |app, sender, _| refill(app, sender));
        c.on_change.set(move |app, sender, _| refill(app, sender));
    }
    app.sync();
    d
}

/// Shows the Bind dialog of `target.property` on designer `surface`; OK
/// adds the binding (or changes the one there).  The binding, or the
/// error; `None` when canceled.
pub fn run_bind_dialog(
    app: &mut App,
    surface: ComponentId,
    root: ComponentId,
    target: ComponentId,
    property: &str,
) -> Option<Result<ComponentId, String>> {
    let existing = binding_for(app, target, property);
    let d = bind_dialog(app, root, target, property, existing);
    app.set_focus(d.source);
    let r = app.show_modal(d.form);
    let out = (r == ModalResult::Ok).then(|| finish_bind_dialog(app, &d, surface, property));
    app.destroy(d.form);
    out
}

/// OK of the Bind dialog `d`: adds its binding to the designed form, or
/// changes the one `d`'s property has.
pub fn finish_bind_dialog(
    app: &mut App,
    d: &BindDialog,
    surface: ComponentId,
    property: &str,
) -> Result<ComponentId, String> {
    let spec = d.spec(app);
    let target = d.target;
    let existing = binding_for(app, target, property);
    let p = property.to_string();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| match existing {
        Some(b) => s.update_binding(app, b, &spec).map(|()| b),
        None => s.add_binding(app, target, &p, &spec),
    })
    .unwrap_or_else(|| Err("the designer is busy".into()))
}

/// The bindings overview dialog's controls.
#[derive(Clone, Debug)]
pub struct OverviewDialog {
    pub form: ComponentId,
    pub list: ComponentId,
    /// The binding of each line.
    pub ids: Vec<ComponentId>,
}

/// Builds (does not show) the overview of `root`'s bindings: one line
/// each; a double click picks one.
pub fn overview_dialog(app: &mut App, root: ComponentId) -> OverviewDialog {
    let rows = overview(app, root);
    let name = name_of(app, Some(root));
    let (form, _) = dialog_form(app, &format!("Bindings - {name}"), 560, 360, "");
    if let Some(f) = app.get_mut::<Form>(form) {
        f.form.set_border_style(FormBorderStyle::Sizeable);
    }
    let lb = app.create_control::<ListBox>(Some(form), form);
    let ch = app.control(form).map_or(320, |c| c.client_height());
    let cw = app.control(form).map_or(540, |c| c.client_width());
    app[lb].ctl.set_bounds(8, 8, cw - 16, ch - 56);
    let lines: Vec<String> = if rows.is_empty() {
        vec![
            "(the form has no bindings: Bind... on a property of the Object Inspector)".to_string(),
        ]
    } else {
        rows.iter().map(|(_, l)| l.clone()).collect()
    };
    app[lb].items_mut().set_from_vec(lines);
    let ids: Vec<ComponentId> = rows.iter().map(|(b, _)| *b).collect();
    let fid = form;
    app.get_mut::<ListBox>(lb)
        .unwrap()
        .ctl
        .on_dbl_click
        .set(move |app, sender, _| {
            if sender
                .downcast_ref::<ListBox>()
                .is_some_and(|l| l.item_index() >= 0)
                && let Some(f) = app.get_mut::<Form>(fid)
            {
                f.form.set_modal_result(ModalResult::Ok);
            }
        });
    app.sync();
    OverviewDialog {
        form,
        list: lb.id(),
        ids,
    }
}

/// The lines of an overview dialog's list.
pub fn overview_lines(app: &App, d: &OverviewDialog) -> Vec<String> {
    app.get::<ListBox>(d.list)
        .map(|l| l.items().as_slice().to_vec())
        .unwrap_or_default()
}

/// The binding picked in an overview dialog (its selected line).
pub fn overview_pick(app: &App, d: &OverviewDialog) -> Option<ComponentId> {
    let i = app.get::<ListBox>(d.list).map_or(-1, |l| l.item_index());
    usize::try_from(i).ok().and_then(|i| d.ids.get(i).copied())
}

/// Shows the bindings overview of `root`; the binding double clicked.
pub fn run_overview_dialog(app: &mut App, root: ComponentId) -> Option<ComponentId> {
    let d = overview_dialog(app, root);
    app.set_focus(d.list);
    let r = app.show_modal(d.form);
    let out = if r == ModalResult::Ok {
        overview_pick(app, &d)
    } else {
        None
    };
    app.destroy(d.form);
    out
}

/// Add Fields to Form...: the fields of `source` (a dataset or a data
/// source) to drop, picked in a check list; dropped under the form's
/// controls.  The status line.
pub fn run_add_fields_to_form(
    app: &mut App,
    surface: ComponentId,
    source: ComponentId,
) -> Option<String> {
    let ds = data_set_of(app, source)?;
    let names = data_set_field_names(app, ds);
    if names.is_empty() {
        app.show_message(
            "The dataset has no fields to add (set its FieldDefs, FileName or table first).",
        );
        return None;
    }
    let fields: Vec<ccl::db::Field> = names
        .iter()
        .map(|n| {
            ccl::db::Field::new(
                n.clone(),
                field_info(app, ds, n).map_or(ccl::db::FieldKind::Text, |i| i.0),
            )
        })
        .collect();
    let picked = fe::add_fields_dialog(app, &fields)?;
    let r = app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        let p = s.field_drop_point(app);
        s.drop_fields(app, source, &picked, p)
    })?;
    Some(match r {
        Ok(v) => format!(
            "Added {} field(s) to the form, each with a binding.",
            v.len()
        ),
        Err(e) => {
            app.show_message(&e);
            e
        }
    })
}

// ---- the Bindings Designer's and Manager's edits ------------------------

/// The properties a user edits in a control (a two-way binding fits them;
/// anything else a control shows is set one way).
const EDITED: &[&str] = &[
    "Text",
    "Lines",
    "Checked",
    "State",
    "Value",
    "Position",
    "ItemIndex",
    "Date",
    "Time",
    "DateTime",
    "SelectedValue",
    "Selected",
    "Color",
];

/// Whether the user edits `id.property` (an input control's value), so a
/// binding to it can write back.  A data source's members always can.
pub fn user_edits(app: &App, id: ComponentId, property: &str) -> bool {
    let Some(c) = app.get_dyn(id) else {
        return false;
    };
    if is_data_source(app, id) {
        return true;
    }
    let input = c.as_control().is_some_and(|k| k.ctl().tab_stop) && c.as_form().is_none();
    input && EDITED.iter().any(|p| p.eq_ignore_ascii_case(property))
}

/// Whether `id` is a list a `ListBinding` can fill.
pub fn is_list_target(app: &App, id: ComponentId) -> bool {
    app.get_dyn(id)
        .is_some_and(|c| c.as_list_target().is_some())
}

/// Whether `id` is a list source (a dataset, a data source, a binding
/// source).
pub fn is_list_source(app: &App, id: ComponentId) -> bool {
    is_data_source(app, id)
}

/// Whether `id` is a dataset, a data source or a binding source.
pub fn is_source_component(app: &App, id: ComponentId) -> bool {
    is_data_source(app, id)
}

/// The members of a list control that stand for its whole list.
pub const LIST_PORTS: &[&str] = &["*", "Items", "Cells", "Columns"];

/// What dragging member `a_port` of `a` onto member `b_port` of `b` makes,
/// sources first: `(source, source path, target, target property, list)`.
/// A data source's member is always the source; a list source onto a list
/// control's list makes a list binding.
pub fn link_spec(
    app: &App,
    a: ComponentId,
    a_port: &str,
    b: ComponentId,
    b_port: &str,
) -> Result<(ComponentId, String, ComponentId, String, bool), String> {
    let (mut s, mut sp, mut t, mut tp) = (a, a_port.to_string(), b, b_port.to_string());
    if is_data_source(app, b) && !is_data_source(app, a) {
        std::mem::swap(&mut s, &mut t);
        std::mem::swap(&mut sp, &mut tp);
    }
    if is_data_source(app, t) {
        return Err(
            "Bind a data source to a control's property (not to another data source).".into(),
        );
    }
    let list = is_list_target(app, t)
        && LIST_PORTS.iter().any(|p| p.eq_ignore_ascii_case(&tp))
        && is_list_source(app, s);
    if !list && (tp == "*" || sp == "*") {
        return Err("A list binding goes from a data source's list (*) to a list control.".into());
    }
    if s == t && sp.eq_ignore_ascii_case(&tp) {
        return Err("A property cannot be bound to itself.".into());
    }
    Ok((s, if sp == "*" { String::new() } else { sp }, t, tp, list))
}

/// What is wrong with a binding (no source or target, a property or field
/// that is not there, the error of its last transfer); `None` when it
/// looks right.
pub fn binding_status(app: &App, b: ComponentId) -> Option<String> {
    let c = app.get_dyn(b)?;
    let Some(target) = ref_prop(app, b, "Target") else {
        return Some("No target.".into());
    };
    let Some(source) = ref_prop(app, b, "Source") else {
        return Some("No source (set in code?).".into());
    };
    let tname = name_of(app, Some(target));
    if c.class_name() == "ListBinding" {
        if !is_list_target(app, target) {
            return Some(format!("{tname} is not a list control."));
        }
        return missing_path(app, source, &text_prop(app, b, "DisplayPath"));
    }
    let prop = text_prop(app, b, "TargetProperty");
    if prop.is_empty() {
        return Some("No target property.".into());
    }
    if super::inspector::kind_of(app, target, &prop).is_none() {
        return Some(format!("{tname} has no property {prop}."));
    }
    if let Some(e) = missing_path(app, source, &text_prop(app, b, "SourcePath")) {
        return Some(e);
    }
    app.get::<ccl::binding::Binding>(b)
        .and_then(|x| x.error())
        .map(str::to_string)
}

/// Why `path` (a field, a property path or a template) is not in
/// `source`, when what `source` offers is known.
fn missing_path(app: &App, source: ComponentId, path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    let known = path_candidates(app, source);
    if known.is_empty() {
        return None;
    }
    let has = |p: &str| known.iter().any(|k| k.eq_ignore_ascii_case(p.trim()));
    let what = if data_set_of(app, source).is_some() {
        "field"
    } else {
        "property"
    };
    let sname = name_of(app, Some(source));
    if path.contains('{') {
        let missing: Vec<String> = template_paths(path)
            .into_iter()
            .filter(|n| !has(n))
            .collect();
        return (!missing.is_empty())
            .then(|| format!("No {what} {} in {sname}.", missing.join(", ")));
    }
    (!has(path)).then(|| format!("No {what} \u{2018}{path}\u{2019} in {sname}."))
}

/// The paths a template names: `{First} {Price:N2}` names First and Price
/// (`{{` and `}}` are braces).
pub fn template_paths(t: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        if c == '{' {
            if it.peek() == Some(&'{') {
                it.next();
                continue;
            }
            let mut inner = String::new();
            for d in it.by_ref() {
                if d == '}' {
                    break;
                }
                inner.push(d);
            }
            let name = inner.split(':').next().unwrap_or("").trim().to_string();
            if !name.is_empty() && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

impl DesignSurface {
    /// Binds member `a_port` of `a` and member `b_port` of `b` (dragged one
    /// onto the other in the Bindings Designer): a `Binding`, two-way when
    /// the user edits both ends, else one-way; a `ListBinding` for a list
    /// source onto a list control's list.  A property already bound gets
    /// its binding changed.  One undo step.
    pub fn link_members(
        &mut self,
        app: &mut App,
        a: ComponentId,
        a_port: &str,
        b: ComponentId,
        b_port: &str,
    ) -> Result<ComponentId, String> {
        let (s, sp, t, tp, list) = link_spec(app, a, a_port, b, b_port)?;
        if list {
            return self.add_list_binding(app, s, &sp, t);
        }
        let template = sp.contains('{');
        let two_way = !template && user_edits(app, s, &sp) && user_edits(app, t, &tp);
        let spec = BindSpec {
            source: name_of(app, Some(s)),
            path: sp,
            mode: if two_way { "bmTwoWay" } else { "bmOneWay" }.into(),
            format: String::new(),
        };
        match binding_for(app, t, &tp)
            .filter(|b| app.get_dyn(*b).is_some_and(|c| c.class_name() == "Binding"))
        {
            Some(b) => self.update_binding(app, b, &spec).map(|()| b),
            None => self.add_binding(app, t, &tp, &spec),
        }
    }

    /// A `ListBinding` filling list control `target` from `source`, showing
    /// `display` (a field; empty: the first); the one `target` has is
    /// changed instead.  One undo step.
    pub fn add_list_binding(
        &mut self,
        app: &mut App,
        source: ComponentId,
        display: &str,
        target: ComponentId,
    ) -> Result<ComponentId, String> {
        let root = self.root();
        let display = if display.is_empty() {
            path_candidates(app, source)
                .into_iter()
                .next()
                .unwrap_or_default()
        } else {
            display.to_string()
        };
        let existing = form_bindings(app, root).into_iter().find(|b| {
            app.get_dyn(*b)
                .is_some_and(|c| c.class_name() == "ListBinding")
                && ref_prop(app, *b, "Target") == Some(target)
        });
        let props = vec![
            ("Source".to_string(), name_of(app, Some(source))),
            ("Target".to_string(), name_of(app, Some(target))),
            ("DisplayPath".to_string(), display),
        ];
        if let Some(b) = existing {
            return self.set_properties(app, b, &props).map(|()| b);
        }
        let name = binding_name(app, root, target, "Items");
        self.checkpoint(app);
        let id = match self.insert_designed(app, "ListBinding", None, Point::default()) {
            Ok(id) => id,
            Err(e) => {
                self.drop_checkpoint();
                return Err(e);
            }
        };
        if let Some(c) = app.get_dyn_mut(id) {
            c.base_mut().set_name(&name);
        }
        if let Err(e) = self.apply_all(app, id, &props) {
            app.destroy(id);
            self.drop_checkpoint();
            return Err(e);
        }
        self.after_change(app);
        ccl::fire!(self.on_component_created, app, self, &mut id.clone());
        Ok(id)
    }

    /// A copy of binding `b` (every stored property but its name), named
    /// like a new one; one undo step.
    pub fn duplicate_binding(
        &mut self,
        app: &mut App,
        b: ComponentId,
    ) -> Result<ComponentId, String> {
        if !is_binding(app, b) {
            return Err("not a binding".into());
        }
        let root = self.root();
        let class = app
            .get_dyn(b)
            .map(|c| c.class_name().to_string())
            .unwrap_or_default();
        let values: Vec<(String, Value)> = app
            .get_dyn(b)
            .map(|c| {
                c.prop_list()
                    .into_iter()
                    .filter(|p| {
                        p.stored
                            && p.name != "Name"
                            && !matches!(p.kind, PropKind::Event | PropKind::Object)
                    })
                    .filter_map(|p| c.get_prop(p.name).map(|v| (p.name.to_string(), v)))
                    .collect()
            })
            .unwrap_or_default();
        let props: Vec<(String, String)> = values
            .into_iter()
            .map(|(n, v)| {
                let text = match v.as_ref() {
                    Some(r) => name_of(app, r),
                    None => v.to_text(),
                };
                (n, text)
            })
            .collect();
        let target = ref_prop(app, b, "Target");
        let prop = if class == "ListBinding" {
            "Items".to_string()
        } else {
            text_prop(app, b, "TargetProperty")
        };
        let name = match target {
            Some(t) => binding_name(app, root, t, &prop),
            None => self.unique_name(app, &class),
        };
        self.checkpoint(app);
        let id = match self.insert_designed(app, &class, None, Point::default()) {
            Ok(id) => id,
            Err(e) => {
                self.drop_checkpoint();
                return Err(e);
            }
        };
        if let Some(c) = app.get_dyn_mut(id) {
            c.base_mut().set_name(&name);
        }
        for (p, t) in &props {
            // What does not apply as text is left out.
            let _ = super::inspector::apply(app, root, id, p, t);
        }
        self.after_change(app);
        ccl::fire!(self.on_component_created, app, self, &mut id.clone());
        Ok(id)
    }

    /// Removes the bindings `ids` (anything else in it is left alone); one
    /// undo step.  How many went.
    pub fn remove_bindings(&mut self, app: &mut App, ids: &[ComponentId]) -> Result<usize, String> {
        let ids: Vec<ComponentId> = ids
            .iter()
            .copied()
            .filter(|b| is_binding(app, *b))
            .collect();
        if ids.is_empty() {
            return Err("No binding to remove.".into());
        }
        if let Some(e) = super::inherit::refuse_delete(app, &ids) {
            return Err(e);
        }
        self.checkpoint(app);
        for id in &ids {
            app.destroy(*id);
        }
        self.designer.selection.retain(|s| app.exists(*s));
        if self.designer.selection.is_empty() {
            self.designer.selection = vec![self.root()];
        }
        self.after_change(app);
        Ok(ids.len())
    }
}
