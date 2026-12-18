//! What Python's `Component` objects do (Python4Delphi's WrapDelphi):
//! properties by name through CCL's reflection, owned components by name,
//! events bound to Python callables, components made at run time.

use std::rc::Rc;

use ccl::component::{Component, ComponentId};
use ccl::event::Handler;
use ccl::messages::{CloseQueryArgs, KeyArgs, KeyPressArgs, MouseArgs};
use ccl::prelude::App;
use ccl::reflect::{PropKind, Value};

use crate::interp::{Bound, PyValue, interp};

type Sender = Option<(ComponentId, *mut dyn Component)>;

/// Runs `f` on component `id`: the event's sender (taken out of the
/// registry while its event runs), else the registered one.
fn with<R>(
    app: &mut App,
    sender: Sender,
    id: ComponentId,
    f: impl FnOnce(&mut App, &mut dyn Component) -> R,
) -> Result<R, String> {
    if let Some((sid, p)) = sender
        && sid == id
    {
        // SAFETY: the sender lives for the event, which is running.
        return Ok(f(app, unsafe { &mut *p }));
    }
    app.with_taken(id, |app, c| f(app, c))
        .ok_or_else(|| "the component is gone (or busy)".to_string())
}

fn prop_kind(c: &dyn Component, name: &str) -> Option<(String, PropKind)> {
    c.prop_list()
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .map(|p| (p.name.to_string(), p.kind))
}

/// A property value as Python sees it.
fn to_py(v: Value) -> PyValue {
    match v {
        Value::Nil => PyValue::None,
        Value::Bool(b) => PyValue::Bool(b),
        Value::Int(i) => PyValue::Int(i),
        Value::Float(f) => PyValue::Float(f),
        Value::Str(s) | Value::Ident(s) | Value::RefName(s) => PyValue::Str(s),
        Value::Set(s) | Value::List(s) => PyValue::List(s.into_iter().map(PyValue::Str).collect()),
        Value::Color(_) => PyValue::Str(ccl::rfm::value_text(&v)),
        Value::Ref(Some(c)) => PyValue::Component(c),
        Value::Ref(None) | Value::Method(None) | Value::Picture(_) => PyValue::None,
        Value::Method(Some(m)) => PyValue::Str(m),
        Value::Items(_) => PyValue::Other(ccl::rfm::value_text(&v)),
    }
}

/// A Python value for a property of `kind`.
fn from_py(app: &App, near: ComponentId, kind: PropKind, v: PyValue) -> Result<Value, String> {
    let text = |v: &PyValue| match v {
        PyValue::Str(s) => s.clone(),
        v => v.text(),
    };
    Ok(match (kind, v) {
        (PropKind::Bool, PyValue::Bool(b)) => Value::Bool(b),
        (PropKind::Bool, v) => Value::Bool(
            v.as_i64()
                .map(|i| i != 0)
                .unwrap_or(matches!(text(&v).to_lowercase().as_str(), "true" | "yes")),
        ),
        (PropKind::Int, v) => Value::Int(
            v.as_i64()
                .ok_or_else(|| format!("{} is not a whole number", v.text()))?,
        ),
        (PropKind::Float, v) => Value::Float(
            v.as_f64()
                .ok_or_else(|| format!("{} is not a number", v.text()))?,
        ),
        (PropKind::Str, v) => Value::Str(text(&v)),
        (PropKind::Ref, PyValue::Component(c)) => Value::Ref(Some(c)),
        (PropKind::Ref, PyValue::None) => Value::Ref(None),
        (PropKind::Ref, PyValue::Str(name)) => {
            let form = app.owning_form(near).unwrap_or(near);
            Value::Ref(Some(
                app.find_component(form, &name)
                    .ok_or_else(|| format!("no component {name}"))?,
            ))
        }
        (PropKind::Strings, PyValue::List(l)) => Value::List(l.iter().map(text).collect()),
        (PropKind::Strings, v) => Value::List(text(&v).lines().map(str::to_string).collect()),
        (PropKind::Set, PyValue::List(l)) => Value::Set(l.iter().map(text).collect()),
        // Enumerations, colors, sets as `.rfm` text (`clRed`, `[akLeft]`).
        (_, v) => {
            let t = text(&v);
            ccl::rfm::parse_value(&t).unwrap_or(Value::Ident(t))
        }
    })
}

/// `component.name`: a property, else a component of the form by name.
pub(crate) fn get(
    app: &mut App,
    sender: Sender,
    id: ComponentId,
    name: &str,
) -> Result<PyValue, String> {
    let prop = with(app, sender, id, |_, c| {
        prop_kind(c, name).and_then(|(n, _)| c.get_path(&n))
    })?;
    if let Some(v) = prop {
        return Ok(to_py(v));
    }
    if name.eq_ignore_ascii_case("Name") {
        return with(app, sender, id, |_, c| PyValue::Str(c.name().to_string()));
    }
    // Owned first (a form's components), then the form's.
    let found = app.find_component(id, name).or_else(|| {
        app.owning_form(id)
            .and_then(|f| app.find_component(f, name))
    });
    found
        .map(PyValue::Component)
        .ok_or_else(|| format!("{} has no property or component {name}", app.debug_name(id)))
}

/// `component.name = value`.
pub(crate) fn set(
    app: &mut App,
    sender: Sender,
    id: ComponentId,
    name: &str,
    value: PyValue,
) -> Result<(), String> {
    let kind = with(app, sender, id, |_, c| prop_kind(c, name))?;
    let Some((prop, kind)) = kind else {
        return Err(format!("{} has no property {name}", app.debug_name(id)));
    };
    if kind == PropKind::Event {
        return match value {
            PyValue::None => with(app, sender, id, |_, c| {
                c.set_path(&prop, Value::Method(None))
                    .map_err(|e| e.to_string())
            })?,
            _ => Err(format!("{prop} takes a Python function (or None)")),
        };
    }
    let v = from_py(app, id, kind, value)?;
    with(app, sender, id, |_, c| {
        c.set_path(&prop, v).map_err(|e| format!("{prop}: {e}"))
    })?
}

/// `dir(component)`: its published properties.
pub(crate) fn props(app: &mut App, sender: Sender, id: ComponentId) -> PyValue {
    let names = with(app, sender, id, |_, c| {
        c.prop_list()
            .iter()
            .map(|p| PyValue::Str(p.name.to_string()))
            .collect()
    })
    .unwrap_or_default();
    PyValue::List(names)
}

/// `component.Components`.
pub(crate) fn children(app: &mut App, id: ComponentId) -> PyValue {
    let owned = app
        .get_dyn(id)
        .map(|c| c.base().owned().to_vec())
        .unwrap_or_default();
    PyValue::List(
        owned
            .into_iter()
            .filter(|c| app.get_dyn(*c).is_some_and(|c| !c.name().is_empty()))
            .map(PyValue::Component)
            .collect(),
    )
}

pub(crate) fn class_name(app: &mut App, sender: Sender, id: ComponentId) -> PyValue {
    PyValue::Str(with(app, sender, id, |_, c| c.class_name().to_string()).unwrap_or_default())
}

/// The few methods every component has.
pub(crate) fn method(
    app: &mut App,
    sender: Sender,
    id: ComponentId,
    name: &str,
    args: &[PyValue],
) -> Result<PyValue, String> {
    match name {
        "show" | "hide" => {
            let on = name == "show";
            with(app, sender, id, |_, c| {
                c.as_control_mut().map(|c| c.ctl_mut().set_visible(on))
            })?;
            Ok(PyValue::None)
        }
        "set_focus" => {
            app.set_focus(id);
            Ok(PyValue::None)
        }
        "invalidate" => {
            with(app, sender, id, |_, c| {
                c.as_control_mut().map(|c| c.ctl_mut().invalidate())
            })?;
            Ok(PyValue::None)
        }
        "free" => {
            if sender.is_some_and(|(s, _)| s == id) {
                return Err("a component cannot free itself in its own event".into());
            }
            app.destroy(id);
            Ok(PyValue::None)
        }
        "owner" => Ok(with(app, sender, id, |_, c| c.base().owner())?
            .map_or(PyValue::None, PyValue::Component)),
        "parent" => Ok(with(app, sender, id, |_, c| {
            c.as_control().and_then(|c| c.ctl().parent())
        })?
        .map_or(PyValue::None, PyValue::Component)),
        "inherits_from" => {
            let want = args
                .first()
                .map(PyValue::text)
                .unwrap_or_default()
                .to_ascii_lowercase();
            let (class, control) = with(app, sender, id, |_, c| {
                (
                    c.class_name().to_ascii_lowercase(),
                    c.as_control().is_some(),
                )
            })?;
            Ok(PyValue::Bool(
                want == class
                    || want == "tcomponent"
                    || want == "tobject"
                    || (control && want == "tcontrol"),
            ))
        }
        _ => Err(format!("no method {name}")),
    }
}

/// `CreateComponent(class, name, parent)`: owned by the parent's form,
/// inside the parent when it is a control.
pub(crate) fn create(
    app: &mut App,
    class: &str,
    name: &str,
    parent: Option<ComponentId>,
) -> Result<PyValue, String> {
    let mut comp = app
        .classes
        .construct(class)
        .ok_or_else(|| format!("no class {class} (is it registered?)"))?;
    if !name.is_empty() {
        comp.base_mut().set_name(name);
    }
    let control = comp.as_control().is_some();
    let owner = parent.map(|p| app.owning_form(p).unwrap_or(p));
    let id = app.insert_boxed(comp, owner);
    if control && let Some(p) = parent.filter(|p| app.control(*p).is_some()) {
        app.set_parent(id, Some(p));
    }
    Ok(PyValue::Component(id))
}

/// Reports a Python error of an event handler (its traceback to the IO).
fn report(app: &mut App, e: &crate::interp::PyError) {
    crate::host_error(app, e);
}

/// `component.OnX = f`: a handler of the event's argument type that calls
/// `f(Sender, ...)`; var arguments are `VarParameter`s.
pub(crate) fn bind(
    app: &mut App,
    sender: Sender,
    id: ComponentId,
    event: &str,
    f: Rc<Bound>,
) -> Result<(), String> {
    let (prop, kind) = with(app, sender, id, |_, c| prop_kind(c, event))?
        .ok_or_else(|| format!("no event {event}"))?;
    if kind != PropKind::Event {
        return Err(format!("{prop} is not an event"));
    }
    // Each handler made holds `f`: the one bound keeps it (the others are
    // dropped), and the event's previous handler lets its own go.
    let tries: Vec<Box<dyn Fn(Rc<Bound>) -> ccl::reflect::ErasedHandler>> = vec![
        Box::new(|f: Rc<Bound>| {
            let h: Handler<()> = Rc::new(std::cell::RefCell::new(
                move |app: &mut App, s: &mut dyn Component, _: &mut ()| {
                    if let Some(i) = interp()
                        && let Err(e) = i.call_bound(app, s, &f, &[], &[])
                    {
                        report(app, &e);
                    }
                },
            ));
            Box::new(h)
        }),
        Box::new(|f: Rc<Bound>| {
            let h: Handler<KeyPressArgs> = Rc::new(std::cell::RefCell::new(
                move |app: &mut App, s: &mut dyn Component, a: &mut KeyPressArgs| {
                    let Some(i) = interp() else { return };
                    let key = a.ch.map_or(PyValue::None, |c| PyValue::Str(c.to_string()));
                    match i.call_bound(app, s, &f, &[], &[key]) {
                        Ok(v) => {
                            a.ch = v.first().and_then(|k| {
                                if let PyValue::Str(s) = k {
                                    s.chars().next()
                                } else {
                                    None
                                }
                            })
                        }
                        Err(e) => report(app, &e),
                    }
                },
            ));
            Box::new(h)
        }),
        Box::new(|f: Rc<Bound>| {
            let h: Handler<KeyArgs> = Rc::new(std::cell::RefCell::new(
                move |app: &mut App, s: &mut dyn Component, a: &mut KeyArgs| {
                    let Some(i) = interp() else { return };
                    let key = a.key.map_or(PyValue::None, |k| PyValue::Int(k.0 as i64));
                    match i.call_bound(app, s, &f, &[], &[key]) {
                        Ok(v) => {
                            a.key = v
                                .first()
                                .and_then(PyValue::as_i64)
                                .map(|k| ccl::types::VirtualKey(k as u16))
                        }
                        Err(e) => report(app, &e),
                    }
                },
            ));
            Box::new(h)
        }),
        Box::new(|f: Rc<Bound>| {
            let h: Handler<MouseArgs> = Rc::new(std::cell::RefCell::new(
                move |app: &mut App, s: &mut dyn Component, a: &mut MouseArgs| {
                    if let Some(i) = interp()
                        && let Err(e) = i.call_bound(
                            app,
                            s,
                            &f,
                            &[PyValue::Int(a.x as i64), PyValue::Int(a.y as i64)],
                            &[],
                        )
                    {
                        report(app, &e);
                    }
                },
            ));
            Box::new(h)
        }),
        Box::new(|f: Rc<Bound>| {
            let h: Handler<CloseQueryArgs> = Rc::new(std::cell::RefCell::new(
                move |app: &mut App, s: &mut dyn Component, a: &mut CloseQueryArgs| {
                    let Some(i) = interp() else { return };
                    match i.call_bound(app, s, &f, &[], &[PyValue::Bool(a.can_close)]) {
                        Ok(v) => a.can_close = !matches!(v.first(), Some(PyValue::Bool(false))),
                        Err(e) => report(app, &e),
                    }
                },
            ));
            Box::new(h)
        }),
    ];
    let name = format!("<python handler {}>", f.n);
    with(app, sender, id, |_, c| {
        for t in &tries {
            if c.bind_event(&prop, t(f.clone())).is_ok() {
                let _ = c.set_path(&prop, Value::Method(Some(name.clone())));
                return Ok(());
            }
        }
        Err(format!(
            "{prop}: its arguments are not ones Python handlers take yet"
        ))
    })?
}
