//! The class pages of the component reference.
//!
//! Layout: what the component is for and when to use it, its key members and the events
//! that matter (hand-written, `docs/src/component-guides`), the members it introduces
//! (described in full), an index of the inherited members (names only, linked to the class
//! that introduces them), and an example.

use std::fmt::Write as _;

use ccl::reflect::PropKind;

use crate::components::{BaseDoc, ClassDoc, EventDoc, Model, PropDoc, kind_name};
use crate::highlight::code_block;
use crate::markdown::{escape, inline, render};
use crate::refpages::{SnippetInfo, first_line, snake};
use crate::site::Page;

fn icon(c: &str, root: &str) -> String {
    format!(
        "<img class=\"cls-icon\" src=\"{root}components/icons/{c}.png\" alt=\"\" width=\"16\" height=\"16\">"
    )
}

/// `Name` in backticks that names a class (or a base) becomes a link to its page.
pub fn link_classes(text: &str, model: &Model, me: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('`') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let Some(j) = after.find('`') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let word = &after[..j];
        let known = word != me
            && (model.classes.contains_key(word) || model.bases.iter().any(|b| b.name == word));
        if known {
            out.push_str(&format!("[`{word}`]({word}.html)"));
        } else {
            out.push_str(&format!("`{word}`"));
        }
        rest = &after[j + 1..];
    }
    out.push_str(rest);
    out
}

fn type_cell(kind: PropKind, values: &[String]) -> String {
    let list = || {
        values
            .iter()
            .map(|v| format!("<code>{}</code>", escape(v)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    match kind {
        PropKind::Ident if !values.is_empty() => {
            format!("Enumeration<div class=\"values\">{}</div>", list())
        }
        PropKind::Set if !values.is_empty() => {
            format!("Set of<div class=\"values\">{}</div>", list())
        }
        k => kind_name(k).to_string(),
    }
}

fn props_table(b: &mut String, props: &[&PropDoc], usual: bool) {
    let _ = write!(
        b,
        "<div class=\"table-wrap\"><table class=\"props\"><thead><tr><th>Property</th><th>Type</th><th>{}</th><th>Description</th></tr></thead><tbody>\n",
        if usual { "Usual default" } else { "Default" }
    );
    for p in props {
        let ty = type_cell(p.kind, &p.values);
        let name = p.path.rsplit('.').next().unwrap_or(&p.path);
        let shown = if p.depth > 0 {
            format!(
                "<span class=\"parent\">{}.</span>{}",
                escape(&p.path[..p.path.len() - name.len() - 1]),
                escape(name)
            )
        } else {
            escape(name)
        };
        let default = if p.default.is_empty() {
            String::new()
        } else {
            format!("<code>{}</code>", escape(&p.default))
        };
        let _ = write!(
            b,
            "<tr id=\"{id}\" class=\"depth{d}\"><td><a class=\"anchor\" href=\"#{id}\"><code>{shown}</code></a></td><td>{ty}</td><td>{default}</td><td>{desc}</td></tr>\n",
            id = escape(&p.path),
            d = p.depth.min(2),
            desc = inline(&p.description)
        );
    }
    b.push_str("</tbody></table></div>\n");
}

fn events_table(b: &mut String, events: &[&EventDoc]) {
    b.push_str("<div class=\"table-wrap\"><table class=\"props events\"><thead><tr><th>Event</th><th>Arguments</th><th>Description</th></tr></thead><tbody>\n");
    for e in events {
        let args = if e.args == "()" {
            "none".to_string()
        } else {
            format!(
                "<code>{}</code>{}",
                escape(&e.args),
                if e.paint {
                    " (paint-time: also a canvas)"
                } else {
                    ""
                }
            )
        };
        let _ = write!(
            b,
            "<tr id=\"{id}\"><td><a class=\"anchor\" href=\"#{id}\"><code>{id}</code></a></td><td>{args}</td><td>{}</td></tr>\n",
            inline(&e.description),
            id = escape(&e.name)
        );
    }
    b.push_str("</tbody></table></div>\n");
}

/// The "Inherited members" index: names only, each linking to where it is described.  A
/// hidden stub with the member's id (also for nested properties) keeps `Class.html#Member`
/// resolvable: the page script follows it to the introducing class.
fn inherited_index(
    b: &mut String,
    props: &[PropDoc],
    events: &[EventDoc],
    chain: &[String],
    model: &Model,
) {
    if !props.iter().any(|p| p.from.is_some()) && !events.iter().any(|e| e.from.is_some()) {
        return;
    }
    b.push_str("<h2 id=\"inherited\">Inherited members</h2>\n<p class=\"hint\">Each member is described once, on the class that introduces it. Follow a name to its description.</p>\n<div class=\"inherited\">\n");
    for from in chain {
        let ps: Vec<&PropDoc> = props
            .iter()
            .filter(|p| p.from.as_deref() == Some(from.as_str()))
            .collect();
        let es: Vec<&EventDoc> = events
            .iter()
            .filter(|e| e.from.as_deref() == Some(from.as_str()))
            .collect();
        if ps.is_empty() && es.is_empty() {
            continue;
        }
        let known = model.classes.contains_key(from) || model.bases.iter().any(|x| &x.name == from);
        let head = if known {
            format!("<a href=\"{from}.html\">{}</a>", escape(from))
        } else {
            escape(from)
        };
        let _ = write!(b, "<h3>From {head}</h3>\n");
        let names = |b: &mut String, label: &str, list: Vec<(String, bool)>| {
            if list.is_empty() {
                return;
            }
            let _ = write!(b, "<p class=\"names\"><b>{label}</b> ");
            let shown: Vec<String> = list
                .iter()
                .filter(|(_, top)| *top)
                .map(|(n, _)| format!("<a class=\"inh\" id=\"{id}\" data-inherited href=\"{from}.html#{id}\">{}</a>", escape(n), id = escape(n)))
                .collect();
            b.push_str(&shown.join(" &middot; "));
            for (n, _) in list.iter().filter(|(_, top)| !*top) {
                let _ = write!(
                    b,
                    "<a class=\"inh-stub\" id=\"{id}\" data-inherited href=\"{from}.html#{id}\" hidden>{id}</a>",
                    id = escape(n)
                );
            }
            b.push_str("</p>\n");
        };
        names(
            b,
            "Properties",
            ps.iter().map(|p| (p.path.clone(), p.depth == 0)).collect(),
        );
        names(
            b,
            "Events",
            es.iter()
                .map(|e| (e.name.clone(), !e.name.contains('.')))
                .collect(),
        );
    }
    b.push_str("</div>\n");
}

/// Where a member is described, as a link from this class's page.
fn member_link(c: &ClassDoc, name: &str) -> Option<(String, String)> {
    let (from, desc) = if let Some(p) = c.props.iter().find(|p| p.depth == 0 && p.path == name) {
        (p.from.clone(), p.description.clone())
    } else if let Some(e) = c.events.iter().find(|e| e.name == name) {
        (e.from.clone(), e.description.clone())
    } else {
        return None;
    };
    let href = match from {
        Some(f) => format!("{f}.html#{name}"),
        None => format!("#{name}"),
    };
    Some((href, first_line(&desc)))
}

fn member_list(b: &mut String, c: &ClassDoc, names: &[String]) {
    b.push_str("<ul class=\"keymembers\">\n");
    for n in names {
        if let Some((href, desc)) = member_link(c, n) {
            let _ = write!(
                b,
                "<li><a href=\"{href}\"><code>{}</code></a> {}</li>\n",
                escape(n),
                inline(&desc)
            );
        } else {
            eprintln!(
                "warning: guide for {}: {n} is not a member of the class",
                c.name
            );
        }
    }
    b.push_str("</ul>\n");
}

pub fn class_page(c: &ClassDoc, model: &Model, info: &SnippetInfo, shot: bool) -> Page {
    let cat_slug = model
        .categories
        .iter()
        .find(|k| k.name == c.category)
        .map(|k| k.slug.clone())
        .unwrap_or_default();
    let mut b = String::new();
    let _ = write!(
        b,
        "<p class=\"crumbs\"><a href=\"../index.html\">CCL</a> &rsaquo; <a href=\"index.html\">Component reference</a> &rsaquo; <a href=\"{cat_slug}.html\">{}</a></p>\n",
        escape(&c.category)
    );
    let _ = write!(b, "<h1>{}{}</h1>\n", icon(&c.name, "../"), escape(&c.name));
    if shot {
        let _ = write!(
            b,
            "<figure class=\"component-shot\"><img src=\"../components/shots/{0}.png\" alt=\"{0} example\"></figure>\n",
            escape(&c.name)
        );
    }
    if !c.purpose.is_empty() {
        let _ = write!(
            b,
            "<p class=\"lead\">{}</p>\n",
            inline(&link_classes(&c.purpose, model, &c.name))
        );
    }
    let chain = crate::inherit::ancestors(&model.classes, c);
    b.push_str("<dl class=\"facts\">");
    let _ = write!(
        b,
        "<dt>Palette page</dt><dd><a href=\"{cat_slug}.html\">{}</a></dd>",
        escape(&c.category)
    );
    let _ = write!(
        b,
        "<dt>Kind</dt><dd>{}</dd>",
        if c.is_control {
            "Visual control"
        } else {
            "Non-visual component (an icon on the form at design time)"
        }
    );
    let links: Vec<String> = chain
        .iter()
        .map(|a| format!("<a href=\"{a}.html\">{a}</a>"))
        .collect();
    let _ = write!(
        b,
        "<dt>Inherits from</dt><dd>{}</dd>",
        links.join(" &rarr; ")
    );
    if !c.type_path.is_empty() {
        let _ = write!(
            b,
            "<dt>Rust type</dt><dd><code>{}</code></dd>",
            escape(&c.type_path)
        );
    }
    if let Some(f) = &c.feature {
        let _ = write!(
            b,
            "<dt>Cargo feature</dt><dd><code>{}</code></dd>",
            escape(f)
        );
    }
    b.push_str("</dl>\n");

    // The guidance: when to use it, what to start with.
    if let Some(g) = c.guide.as_ref().filter(|g| !g.use_when.is_empty()) {
        b.push_str("<h2 id=\"when-to-use\">When to use it</h2>\n");
        let _ = write!(
            b,
            "<p>{}</p>\n",
            inline(&link_classes(&g.use_when, model, &c.name))
        );
        if !g.avoid.is_empty() {
            let _ = write!(
                b,
                "<p class=\"avoid\"><b>Not for:</b> {}</p>\n",
                inline(&link_classes(&g.avoid, model, &c.name))
            );
        }
        if !g.usage.is_empty() {
            let _ = write!(
                b,
                "<p class=\"usage\"><b>Typical use:</b> {}</p>\n",
                inline(&link_classes(&g.usage, model, &c.name))
            );
        }
        if !g.start.is_empty() {
            b.push_str("<h2 id=\"key-members\">Key members</h2>\n<p class=\"hint\">Start with these.</p>\n");
            member_list(&mut b, c, &g.start);
        }
        if !g.events.is_empty() {
            b.push_str("<h2 id=\"events-that-matter\">Events that matter</h2>\n");
            member_list(&mut b, c, &g.events);
        }
    }
    if !c.notes.is_empty() && c.notes.trim() != c.purpose.trim() {
        b.push_str("<h2 id=\"notes\">Notes</h2>\n<div class=\"notes\">");
        b.push_str(&render(&link_classes(&c.notes, model, &c.name)).html);
        b.push_str("</div>\n");
    }

    // Own members, in full.
    let own_props: Vec<&PropDoc> = c.props.iter().filter(|p| p.from.is_none()).collect();
    let own_events: Vec<&EventDoc> = c.events.iter().filter(|e| e.from.is_none()).collect();
    let n_own = own_props.iter().filter(|p| p.depth == 0).count();
    let _ = write!(
        b,
        "<h2 id=\"properties\">{} <span class=\"count\">{n_own}</span></h2>\n",
        if chain.len() > 1 || c.parent.is_some() {
            "Properties introduced here"
        } else {
            "Properties"
        }
    );
    if own_props.is_empty() {
        b.push_str(
            "<p>This class adds no properties of its own; see the inherited members below.</p>\n",
        );
    } else {
        b.push_str("<p class=\"hint\">Set these in the Object Inspector (Properties tab) or in code through the typed accessors (<code>set_caption</code>, ...). Values in <b>bold</b> in the inspector differ from the default shown here.</p>\n");
        props_table(&mut b, &own_props, false);
    }
    let _ = write!(
        b,
        "<h2 id=\"events\">{} <span class=\"count\">{}</span></h2>\n",
        if chain.len() > 1 || c.parent.is_some() {
            "Events introduced here"
        } else {
            "Events"
        },
        own_events.len()
    );
    if own_events.is_empty() {
        b.push_str("<p>This class adds no events of its own.</p>\n");
    } else {
        b.push_str("<p class=\"hint\">Double-click an event in the Object Inspector (Events tab): Final Forge names the handler (<code>Button1Click</code>), adds the method to the form's unit and opens it. The handler receives the form as <code>self</code>, the component that fired the event as <code>sender</code>, and the event's arguments when it has some.</p>\n");
        events_table(&mut b, &own_events);
    }
    inherited_index(&mut b, &c.props, &c.events, &chain, model);
    example(&mut b, c, info, &cat_slug);
    Page {
        rel: format!("components/{}.html", c.name),
        title: c.name.clone(),
        section: c.category.clone(),
        body: b,
    }
}

fn example(b: &mut String, c: &ClassDoc, info: &SnippetInfo, cat_slug: &str) {
    let inst = format!("{}1", c.name);
    b.push_str("<h2 id=\"example\">Example</h2>\n");
    let has = |n: &str| c.props.iter().any(|p| p.depth == 0 && p.path == n);
    let event = info
        .default_events
        .get(&c.name)
        .cloned()
        .filter(|e| c.events.iter().any(|x| &x.name == e))
        .or_else(|| {
            c.events
                .iter()
                .find(|e| e.name == "OnClick")
                .map(|e| e.name.clone())
        })
        .or_else(|| {
            c.events
                .iter()
                .find(|e| !e.name.contains('.'))
                .map(|e| e.name.clone())
        });
    let mut rfm = String::from("object Form1: Form\n  Caption = 'Form1'\n");
    let _ = writeln!(rfm, "  object {inst}: {}", c.name);
    if has("Left") && has("Top") {
        rfm.push_str("    Left = 16\n    Top = 16\n");
    }
    if has("Caption") && c.is_control {
        let _ = writeln!(rfm, "    Caption = '{inst}'");
    }
    let method = event
        .as_ref()
        .map(|e| format!("{inst}{}", e.strip_prefix("On").unwrap_or(e)));
    if let (Some(e), Some(m)) = (&event, &method) {
        let _ = writeln!(rfm, "    {e} = {m}");
    }
    rfm.push_str("  end\nend\n");
    let _ = write!(
        b,
        "<p>The form file (<code>unit1.rfm</code>) as the designer writes it after you drop a {} and double-click it:</p>\n",
        escape(&c.name)
    );
    b.push_str(&code_block("rfm", &rfm));
    let ty = info.type_name(c);
    let mut rs = format!(
        "use ccl::prelude::*;\n\nccl::form! {{\n    pub Form1 in \"unit1.rfm\" {{\n        {inst}: {ty},\n    }}\n}}\n\n#[ccl::handlers]\nimpl Form1 {{\n"
    );
    if let (Some(e), Some(m)) = (&event, &method) {
        let ev = c.events.iter().find(|x| &x.name == e).unwrap();
        let f = snake(m);
        let sig = if ev.paint {
            format!(
                "&self, sender: &{ty}, canvas: &mut dyn Canvas, args: &mut {}",
                ev.args
            )
        } else if ev.args == "()" {
            format!("&mut self, sender: &mut {ty}")
        } else {
            format!("&mut self, sender: &mut {ty}, args: &mut {}", ev.args)
        };
        let _ = write!(
            rs,
            "    /// Handles `{e}` (`{m}` in the form).\n    fn {f}({sig}) {{\n        // Your code here.  `self.{inst}()` reaches the component from\n        // any handler of the form.\n    }}\n"
        );
    }
    rs.push_str("}\n");
    b.push_str("<p>Its unit (<code>unit1.rs</code>): the form's components and the handler Final Forge adds.</p>\n");
    b.push_str(&code_block("rust", &rs));
    let _ = write!(
        b,
        "<p class=\"see-also\">See also: <a href=\"{cat_slug}.html\">{} page</a> &middot; <a href=\"../guides/form-designer.html\">The form designer</a> &middot; <a href=\"../guides/object-inspector.html\">The Object Inspector</a></p>\n",
        escape(&c.category)
    );
}

/// The page of a base (`Component`, `Control`): the members all its heirs have, described once.
pub fn base_page(base: &BaseDoc, model: &Model) -> Page {
    let mut b = String::new();
    let _ = write!(
        b,
        "<p class=\"crumbs\"><a href=\"../index.html\">CCL</a> &rsaquo; <a href=\"index.html\">Component reference</a> &rsaquo; <a href=\"object-model.html\">Object model</a></p>\n<h1>{}</h1>\n",
        escape(&base.name)
    );
    let _ = write!(
        b,
        "<p class=\"lead\">{}</p>\n",
        inline(&link_classes(&base.intro, model, &base.name))
    );
    let _ = write!(
        b,
        "<dl class=\"facts\"><dt>Inherited by</dt><dd>{} classes</dd>",
        base.heirs
    );
    if let Some(p) = &base.parent {
        let _ = write!(
            b,
            "<dt>Inherits from</dt><dd><a href=\"{p}.html\">{p}</a></dd>"
        );
    }
    b.push_str("</dl>\n<p>Every page of the component reference lists these members by name only and links here. A class that describes one of them differently keeps its own description on its own page.</p>\n");
    let props: Vec<&PropDoc> = base.props.iter().collect();
    let _ = write!(
        b,
        "<h2 id=\"properties\">Properties <span class=\"count\">{}</span></h2>\n",
        base.props.iter().filter(|p| p.depth == 0).count()
    );
    props_table(&mut b, &props, true);
    let events: Vec<&EventDoc> = base.events.iter().collect();
    if !events.is_empty() {
        let _ = write!(
            b,
            "<h2 id=\"events\">Events <span class=\"count\">{}</span></h2>\n",
            events.len()
        );
        events_table(&mut b, &events);
    }
    if let Some(p) = &base.parent {
        let _ = write!(
            b,
            "<p class=\"see-also\">Also inherited: everything on <a href=\"{p}.html\">{p}</a>.</p>\n"
        );
    }
    Page {
        rel: format!("components/{}.html", base.name),
        title: format!("{} (base members)", base.name),
        section: "Object model".into(),
        body: b,
    }
}

pub fn object_model_page(model: &Model) -> Page {
    let mut b = String::new();
    b.push_str("<p class=\"crumbs\"><a href=\"../index.html\">CCL</a> &rsaquo; <a href=\"index.html\">Component reference</a></p>\n<h1>Object model</h1>\n");
    b.push_str("<p class=\"lead\">CCL's classes share their base members. Each member is described once, on the class that introduces it; every other page lists it by name and links back, so a component's page can show what is particular to it.</p>\n<ul>\n");
    for base in &model.bases {
        let _ = write!(
            b,
            "<li><a href=\"{n}.html\"><b>{n}</b></a>: {}</li>\n",
            inline(&link_classes(&base.intro, model, &base.name)),
            n = escape(&base.name)
        );
    }
    b.push_str("</ul>\n<h2 id=\"families\">Families</h2>\n<p>Some classes build on another (a query on its table, a standard action on <code>Action</code>). A class lists the members it shares with its family parent under <i>Inherited members</i>, too.</p>\n<ul>\n");
    let mut parents: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    for c in model.classes.values() {
        if let Some(p) = &c.parent {
            parents.entry(p.as_str()).or_default().push(c.name.as_str());
        }
    }
    for (p, kids) in parents {
        let links: Vec<String> = kids
            .iter()
            .map(|k| format!("<a href=\"{k}.html\">{k}</a>"))
            .collect();
        let _ = write!(
            b,
            "<li><a href=\"{p}.html\">{p}</a>: {}</li>\n",
            links.join(", ")
        );
    }
    b.push_str("</ul>\n");
    Page {
        rel: "components/object-model.html".into(),
        title: "Object model".into(),
        section: "Object model".into(),
        body: b,
    }
}
