//! Who introduces which member.
//!
//! CCL's reflection lists every published member of an instance, with no
//! record of the class that declared it.  The reference must describe each
//! member once, where it is introduced, and list it by name on the classes
//! that inherit it, so the introducing class is worked out from the data:
//!
//! * `Component`: members (nearly) every class has (`Name`, `Tag`...).
//! * `Control`: members most visual controls have (`Left`, `Anchors`, `Font`,
//!   `OnClick`...).
//! * a *family parent*: a class whose remaining members are all, with the
//!   same kind and description, members of the class too (`SQLiteQuery` has
//!   everything `SQLiteTable` has).
//!
//! A member a class describes differently from the base is its own member.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::components::{BaseDoc, ClassDoc, EventDoc, PropDoc};

/// The share of all classes that must have a member for it to be a `Component` member.
const COMPONENT_SHARE: f32 = 0.9;
/// And of the controls, for a `Control` member.
const CONTROL_SHARE: f32 = 0.6;
/// A family parent needs at least this many members of its own to be worth a link.
const MIN_FAMILY: usize = 3;

/// What makes two classes' member "the same member": kind, and description.
type Sig = (String, String);

fn root(path: &str) -> &str {
    path.split('.').next().unwrap_or(path)
}

/// The key of a member: `P:Left` for a property, `E:OnClick` for an event
/// (a nested object's event follows its object's property).
fn prop_key(p: &PropDoc) -> String {
    format!("P:{}", root(&p.path))
}

fn event_key(e: &EventDoc) -> String {
    if e.name.contains('.') {
        format!("P:{}", root(&e.name))
    } else {
        format!("E:{}", e.name)
    }
}

/// The signature of every top-level member of a class.
fn signatures(c: &ClassDoc) -> BTreeMap<String, Sig> {
    let mut m = BTreeMap::new();
    for p in c.props.iter().filter(|p| p.depth == 0) {
        m.insert(
            prop_key(p),
            (format!("{:?}", p.kind), p.description.clone()),
        );
    }
    for e in c.events.iter().filter(|e| !e.name.contains('.')) {
        m.insert(event_key(e), ("event".to_string(), e.description.clone()));
    }
    m
}

fn mode<T: Clone + Ord>(items: impl Iterator<Item = T>) -> Option<T> {
    let mut counts: BTreeMap<T, usize> = BTreeMap::new();
    for i in items {
        *counts.entry(i).or_default() += 1;
    }
    // The most common; ties: the first in order.
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|(k, _)| k)
}

pub fn analyze(classes: &mut BTreeMap<String, ClassDoc>, order: &[String]) -> Vec<BaseDoc> {
    let sigs: BTreeMap<String, BTreeMap<String, Sig>> = classes
        .iter()
        .map(|(n, c)| (n.clone(), signatures(c)))
        .collect();
    let total = classes.len().max(1);
    let all: Vec<String> = classes.keys().cloned().collect();
    let controls: Vec<String> = classes
        .iter()
        .filter(|(_, c)| c.is_control)
        .map(|(n, _)| n.clone())
        .collect();

    // ---- the two bases ----------------------------------------------------
    let count = |names: &[String]| -> BTreeMap<String, usize> {
        let mut m: BTreeMap<String, usize> = BTreeMap::new();
        for n in names {
            for k in sigs[n].keys() {
                *m.entry(k.clone()).or_default() += 1;
            }
        }
        m
    };
    let component_keys: BTreeSet<String> = count(&all)
        .into_iter()
        .filter(|(_, c)| *c as f32 >= COMPONENT_SHARE * total as f32)
        .map(|(k, _)| k)
        .collect();
    let control_keys: BTreeSet<String> = count(&controls)
        .into_iter()
        .filter(|(k, c)| {
            *c as f32 >= CONTROL_SHARE * controls.len() as f32 && !component_keys.contains(k)
        })
        .map(|(k, _)| k)
        .collect();

    let canonical = |keys: &BTreeSet<String>, among: &[String]| -> BTreeMap<String, Sig> {
        keys.iter()
            .filter_map(|k| {
                mode(among.iter().filter_map(|n| sigs[n].get(k).cloned())).map(|s| (k.clone(), s))
            })
            .collect()
    };
    let component_sig = canonical(&component_keys, &all);
    let control_sig = canonical(&control_keys, &controls);

    // Which base each class inherits each key from.
    let mut from_base: HashMap<(String, String), &'static str> = HashMap::new();
    for (n, c) in classes.iter() {
        for (k, s) in &sigs[n] {
            if component_sig.get(k) == Some(s) {
                from_base.insert((n.clone(), k.clone()), "Component");
            } else if c.is_control && control_sig.get(k) == Some(s) {
                from_base.insert((n.clone(), k.clone()), "Control");
            }
        }
    }

    // ---- families -----------------------------------------------------------
    // What a class has beyond the bases.
    let rem: BTreeMap<&String, BTreeMap<&String, &Sig>> = sigs
        .iter()
        .map(|(n, m)| {
            (
                n,
                m.iter()
                    .filter(|(k, _)| !from_base.contains_key(&(n.clone(), (*k).clone())))
                    .collect(),
            )
        })
        .collect();
    let rank = |n: &str| order.iter().position(|o| o == n).unwrap_or(usize::MAX);
    let mut parent: BTreeMap<String, String> = BTreeMap::new();
    for (b, rb) in &rem {
        let mut best: Option<(&String, usize)> = None;
        for (a, ra) in &rem {
            if a == b || ra.len() < MIN_FAMILY || ra.len() > rb.len() {
                continue;
            }
            if ra.len() == rb.len() && rank(a) >= rank(b) {
                continue;
            }
            if !ra.iter().all(|(k, s)| rb.get(*k) == Some(s)) {
                continue;
            }
            if best.is_none_or(|(ba, bl)| ra.len() > bl || (ra.len() == bl && rank(a) < rank(ba))) {
                best = Some((a, ra.len()));
            }
        }
        if let Some((a, _)) = best {
            parent.insert((*b).clone(), a.clone());
        }
    }

    // ---- who introduces each key of each class -------------------------------
    let mut intro: HashMap<(String, String), String> = HashMap::new();
    for n in classes.keys() {
        for k in rem[n].keys() {
            let mut x = n.clone();
            while let Some(p) = parent.get(&x) {
                if rem[p].contains_key(*k) {
                    x = p.clone();
                } else {
                    break;
                }
            }
            if &x != n {
                intro.insert((n.clone(), (*k).clone()), x);
            }
        }
        for k in sigs[n].keys() {
            if let Some(b) = from_base.get(&(n.clone(), k.clone())) {
                intro.insert((n.clone(), k.clone()), b.to_string());
            }
        }
    }
    for (n, c) in classes.iter_mut() {
        c.parent = parent.get(n).cloned();
        for p in &mut c.props {
            p.from = intro.get(&(n.clone(), prop_key(p))).cloned();
        }
        for e in &mut c.events {
            e.from = intro.get(&(n.clone(), event_key(e))).cloned();
        }
    }

    // ---- the base pages -------------------------------------------------------
    let build = |name: &str,
                 parent: Option<&str>,
                 intro_text: &str,
                 keys: &BTreeSet<String>,
                 sig: &BTreeMap<String, Sig>,
                 among: &[String]|
     -> BaseDoc {
        let heirs = among
            .iter()
            .filter(|n| {
                keys.iter().any(|k| {
                    from_base
                        .get(&((*n).clone(), k.clone()))
                        .is_some_and(|b| *b == name)
                })
            })
            .count();
        // The rows come from the classes that have the key as the base describes it; the order
        // is that of the class with the most of them.
        let rep = among.iter().max_by_key(|n| {
            keys.iter()
                .filter(|k| sigs[*n].get(*k) == sig.get(*k))
                .count()
        });
        let mut props: Vec<PropDoc> = Vec::new();
        let mut events: Vec<EventDoc> = Vec::new();
        let mut order_of: Vec<&String> = rep.into_iter().collect();
        order_of.extend(among.iter());
        for n in order_of {
            let c = &classes[n];
            for p in &c.props {
                let k = prop_key(p);
                if keys.contains(&k)
                    && sigs[n].get(&k) == sig.get(&k)
                    && !props.iter().any(|q| q.path == p.path)
                {
                    let mut q = p.clone();
                    q.from = None;
                    // The usual default.
                    if let Some(d) = mode(among.iter().filter_map(|m| {
                        classes[m]
                            .props
                            .iter()
                            .find(|x| x.path == p.path)
                            .map(|x| x.default.clone())
                    })) {
                        q.default = d;
                    }
                    props.push(q);
                }
            }
            for e in &c.events {
                let k = event_key(e);
                if keys.contains(&k)
                    && sigs[n].get(&k) == sig.get(&k)
                    && !events.iter().any(|x| x.name == e.name)
                {
                    let mut q = e.clone();
                    q.from = None;
                    events.push(q);
                }
            }
        }
        BaseDoc {
            name: name.to_string(),
            parent: parent.map(str::to_string),
            intro: intro_text.to_string(),
            props,
            events,
            heirs,
        }
    };
    let component = build(
        "Component",
        None,
        "The base of every class CCL registers: what a component has whether or not it is visible. Visual controls inherit these through `Control`; non-visual components (timers, data sets, dialogs...) have them directly.",
        &component_keys,
        &component_sig,
        &all,
    );
    let control = build(
        "Control",
        Some("Component"),
        "The base of every visual control: position and size, alignment and anchoring, font and color, focus, visibility, hints, and the events every control raises (click, mouse, keyboard, resize). A control's page lists these by name only; they are described here, once.",
        &control_keys,
        &control_sig,
        &controls,
    );
    vec![component, control]
}

/// The chain of classes a class inherits from, nearest first, ending with the bases.
pub fn ancestors(classes: &BTreeMap<String, ClassDoc>, c: &ClassDoc) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = c.parent.clone();
    while let Some(p) = cur {
        if out.contains(&p) {
            break;
        }
        cur = classes.get(&p).and_then(|x| x.parent.clone());
        out.push(p);
    }
    if c.is_control {
        out.push("Control".into());
    }
    out.push("Component".into());
    out
}
