//! Design-time pickers of a `Binding` (WinForms' "Formatting and Advanced
//! Binding" dialog, as drop-downs in the Object Inspector):
//!
//! * `SourcePath`: the published properties of the source's items (a
//!   `BindingSource` with a list set), the fields of a dataset or of a
//!   `DataSource`'s dataset, or the properties of the source component,
//!   nested objects as dotted paths (`Font.Size`).
//! * `TargetProperty`: the target control's bindable properties (values,
//!   not events, collections or pictures).
//! * `Converter`: the built-in and registered converters.
//!
//! Design-time only: nothing here reaches a user's program.

use ccl::app::App;
use ccl::binding::{Binding, BindingSource};
use ccl::component::ComponentId;
use ccl::reflect::{PropInfo, PropKind, Reflect};

/// Whether property `leaf` of a component is one of these pickers.
pub fn is_pick(leaf: &str) -> bool {
    ["SourcePath", "TargetProperty", "Converter"]
        .iter()
        .any(|n| leaf.eq_ignore_ascii_case(n))
}

/// Whether a property of `kind` can be bound (a value).
fn bindable(kind: PropKind) -> bool {
    matches!(
        kind,
        PropKind::Bool
            | PropKind::Int
            | PropKind::Float
            | PropKind::Str
            | PropKind::Ident
            | PropKind::Color
            | PropKind::ShortCut
            | PropKind::Ref
            | PropKind::Set
            | PropKind::Strings
    )
}

/// The paths of `obj`'s bindable properties, nested objects as `Font.Size`.
pub fn property_paths(obj: &dyn Reflect) -> Vec<String> {
    fn walk(obj: &dyn Reflect, prefix: &str, depth: usize, out: &mut Vec<String>) {
        let mut props = obj.prop_list();
        props.sort_by_key(|p| p.name.to_ascii_lowercase());
        for p in props {
            let path = if prefix.is_empty() {
                p.name.to_string()
            } else {
                format!("{prefix}.{}", p.name)
            };
            if p.kind == PropKind::Object {
                if depth < 2
                    && let Some(sub) = obj.sub_object(p.name)
                {
                    walk(sub, &path, depth + 1, out);
                }
            } else if bindable(p.kind) && p.name != "Name" {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(obj, "", 0, &mut out);
    out
}

fn names(props: Vec<PropInfo>) -> Vec<String> {
    let mut v: Vec<String> = props
        .into_iter()
        .filter(|p| bindable(p.kind))
        .map(|p| p.name.to_string())
        .collect();
    v.sort_by_key(|s| s.to_ascii_lowercase());
    v
}

/// The drop-down of property `path` of `target` when it is a `Binding`'s
/// `SourcePath`, `TargetProperty` or `Converter`; `None` otherwise.
pub fn candidates(app: &App, target: ComponentId, path: &str) -> Option<Vec<String>> {
    let b = app.get::<Binding>(target)?;
    let leaf = path.rsplit('.').next().unwrap_or(path);
    let mut out = if leaf.eq_ignore_ascii_case("SourcePath") {
        match b.source() {
            Some(s) => match app.get::<BindingSource>(s) {
                // The list's items (a list is set in code, so at design
                // time often none: any path can be typed).
                Some(bs) => bs
                    .data_source()
                    .map(|l| names(l.item_props()))
                    .unwrap_or_default(),
                // A dataset's (or a data source's dataset's) fields, else
                // the component's property paths.
                None => super::super::bindings::path_candidates(app, s),
            },
            None => Vec::new(),
        }
    } else if leaf.eq_ignore_ascii_case("TargetProperty") {
        b.target()
            .and_then(|t| app.get_dyn(t))
            .map(|c| property_paths(c.as_component() as &dyn Reflect))
            .unwrap_or_default()
    } else if leaf.eq_ignore_ascii_case("Converter") {
        ccl::binding::converter_names()
    } else {
        return None;
    };
    out.insert(0, String::new());
    Some(out)
}
