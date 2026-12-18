//! Completion and linting for `.rfm` text: class names after `object
//! Name:`, a class's published properties (and those of its sub-objects,
//! `Font.`), enumeration, set and boolean values, event handler names;
//! and diagnostics for syntax errors, unknown classes and properties,
//! values a property cannot take, duplicate names and unbalanced `end`s.
//!
//! Classes are looked up in the application's class registry, so
//! components registered at run time are known too.

use std::collections::HashMap;

use ccl::App;
use ccl::component::Component;
use ccl::extra::{
    CompletionEntry, CompletionEntryKind, DiagnosticSeverity, EditorDiagnostic, TextPos, TextRange,
};
use ccl::reflect::{PropKind, Reflect};

/// What a line opens or closes.
#[derive(Clone, Debug, PartialEq)]
enum Frame {
    /// `object Name: TClass`, from line `line`.
    Object {
        name: String,
        class: String,
        line: usize,
    },
    /// `Prop = <`: a collection's items.
    Collection,
    /// `item` inside a collection.
    Item,
}

/// The frames open before each line, and the lines inside multi-line
/// values (`(` string lists `)`, `{` binary data `}`, `+` continuations).
struct Outline {
    frames: Vec<Vec<Frame>>,
    in_value: Vec<bool>,
}

/// `object Name: TClass` (or `inherited` / `inline`), with the column
/// the class starts at.
fn object_header(t: &str) -> Option<(String, String, usize)> {
    let lead = t.len() - t.trim_start().len();
    let t = t.trim_start();
    let kw = t.split_whitespace().next()?;
    if !["object", "inherited", "inline"]
        .iter()
        .any(|k| kw.eq_ignore_ascii_case(k))
    {
        return None;
    }
    let rest = &t[kw.len()..];
    let (name, class) = rest
        .split_once(':')
        .map_or_else(|| (rest.trim(), ""), |(n, c)| (n.trim(), c));
    let class_col = lead
        + kw.len()
        + rest.find(':').map_or(rest.len(), |i| {
            i + 1 + (class.len() - class.trim_start().len())
        });
    let class = class.trim().split(['[', ' ']).next().unwrap_or_default();
    Some((name.to_string(), class.to_string(), class_col))
}

/// `Prop.Path = value` split into the path and the value text.
fn assignment(t: &str) -> Option<(&str, &str)> {
    let (path, value) = t.split_once('=')?;
    let path = path.trim();
    path.chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        .then_some((path, value.trim()))
}

fn outline(lines: &[String]) -> Outline {
    let mut frames = Vec::with_capacity(lines.len());
    let mut in_value = Vec::with_capacity(lines.len());
    let mut stack: Vec<Frame> = Vec::new();
    // What closes the multi-line value we are in.
    let mut closer: Option<char> = None;
    for (i, line) in lines.iter().enumerate() {
        frames.push(stack.clone());
        let t = line.trim();
        if let Some(c) = closer {
            in_value.push(true);
            let done = match c {
                '+' => !t.ends_with('+'),
                c => t.ends_with(c),
            };
            if done {
                closer = None;
            }
            continue;
        }
        in_value.push(false);
        let lower = t.to_ascii_lowercase();
        if let Some((name, class, _)) = object_header(t) {
            stack.push(Frame::Object {
                name,
                class,
                line: i,
            });
        } else if lower == "item" {
            stack.push(Frame::Item);
        } else if lower == "end" || lower == "end>" {
            stack.pop();
            if lower == "end>" && stack.last() == Some(&Frame::Collection) {
                stack.pop();
            }
        } else if let Some((_, value)) = assignment(t) {
            if value == "<" {
                stack.push(Frame::Collection);
            } else if value.starts_with('(') && !value.ends_with(')') {
                closer = Some(')');
            } else if value.starts_with('{') && !value.ends_with('}') {
                closer = Some('}');
            } else if value.ends_with('+') {
                closer = Some('+');
            }
        }
    }
    Outline { frames, in_value }
}

/// The class of the object `frames` ends in, unless the line is inside a
/// collection item.
fn current_class(frames: &[Frame]) -> Option<&str> {
    match frames.last()? {
        Frame::Object { class, .. } => Some(class),
        _ => None,
    }
}

/// The published properties of `obj` at `path` (`Font` for `Font.Name`).
fn props_at<'a>(
    obj: &'a dyn Reflect,
    path: &[&str],
) -> Option<(&'a dyn Reflect, Vec<ccl::reflect::PropInfo>)> {
    let target = path.iter().try_fold(obj, |o, seg| o.sub_object(seg))?;
    let mut props = Vec::new();
    target.props(&mut props);
    Some((target, props))
}

/// Default instances of classes, made once per call.
struct Instances<'a> {
    app: &'a App,
    made: HashMap<String, Option<Box<dyn Component>>>,
}

impl<'a> Instances<'a> {
    fn new(app: &'a App) -> Self {
        Instances {
            app,
            made: HashMap::new(),
        }
    }
    fn get(&mut self, class: &str) -> Option<&dyn Reflect> {
        let app = self.app;
        self.made
            .entry(class.to_ascii_lowercase())
            .or_insert_with(|| app.classes.construct(class))
            .as_deref()
            .map(|c| c as &dyn Reflect)
    }
}

/// What to complete at `pos`: the column the replaced word starts at,
/// and the entries.
pub fn completions(
    app: &App,
    lines: &[String],
    pos: TextPos,
) -> Option<(usize, Vec<CompletionEntry>)> {
    completions_for(app, lines, pos, crate::lang::default_units())
}

/// [completions] for a form whose unit is in the language of units`n/// (the new handler's name is spelled its way: utton1_click, utton1Click).
pub fn completions_for(
    app: &App,
    lines: &[String],
    pos: TextPos,
    units: &dyn crate::lang::FormUnits,
) -> Option<(usize, Vec<CompletionEntry>)> {
    let line = lines.get(pos.line)?;
    let before: String = line.chars().take(pos.col).collect();
    let ol = outline(&lines[..=pos.line]);
    if ol.in_value[pos.line] {
        return None;
    }
    let word_start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '_')
        .last()
        .map_or(before.len(), |(i, _)| i);
    let col = before[..word_start].chars().count();
    let entry = |label: &str, kind| CompletionEntry::new(label, kind);
    // The class of a new object.
    if let Some((_, _, class_col)) =
        object_header(&before).filter(|(_, _, c)| *c <= before.len() && before.contains(':'))
    {
        let mut names: Vec<&String> = app.classes.names().iter().collect();
        names.sort_unstable_by_key(|n| n.to_ascii_lowercase());
        let col = before[..class_col.min(before.len())].chars().count();
        return Some((
            col,
            names
                .into_iter()
                .map(|n| entry(n, CompletionEntryKind::Class))
                .collect(),
        ));
    }
    let frames = &ol.frames[pos.line];
    let class = current_class(frames)?;
    let mut instances = Instances::new(app);
    let obj = instances.get(class)?;
    let trimmed = before.trim_start();
    // A property name (or `object` / `end`) at the start of a line.
    if trimmed
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
    {
        let path: Vec<&str> = trimmed.split('.').collect();
        let (_, props) = props_at(obj, &path[..path.len() - 1])?;
        let mut entries: Vec<CompletionEntry> = props
            .iter()
            .filter(|p| p.kind != PropKind::Collection || path.len() == 1)
            .map(|p| {
                let kind = match p.kind {
                    PropKind::Event => CompletionEntryKind::Event,
                    PropKind::Object => CompletionEntryKind::Module,
                    _ => CompletionEntryKind::Property,
                };
                let mut e = entry(p.name, kind);
                e.detail = Some(format!("{:?}", p.kind));
                e.insert_text = match p.kind {
                    PropKind::Object => format!("{}.", p.name),
                    _ => format!("{} = ", p.name),
                };
                e
            })
            .collect();
        if path.len() == 1 {
            entries.extend(["object", "end"].map(|k| entry(k, CompletionEntryKind::Keyword)));
        }
        return Some((col, entries));
    }
    // A value.
    let (path, value) = assignment(trimmed)?;
    let segs: Vec<&str> = path.split('.').collect();
    let (target, props) = props_at(obj, &segs[..segs.len() - 1])?;
    let name = segs[segs.len() - 1];
    let prop = props.iter().find(|p| p.name.eq_ignore_ascii_case(name))?;
    let in_set = value.starts_with('[') && !value.contains(']');
    let values: Vec<CompletionEntry> = match prop.kind {
        PropKind::Ident if !in_set => target
            .enum_values(prop.name)?
            .into_iter()
            .map(|v| entry(v, CompletionEntryKind::EnumMember))
            .collect(),
        PropKind::Set if in_set => target
            .enum_values(prop.name)?
            .into_iter()
            .map(|v| entry(v, CompletionEntryKind::EnumMember))
            .collect(),
        PropKind::Bool => ["True", "False"]
            .map(|v| entry(v, CompletionEntryKind::Constant))
            .into(),
        PropKind::Event => {
            // The handlers the file names already, and the usual new name.
            let owner = frames.iter().rev().find_map(|f| match f {
                Frame::Object { name, .. } => Some(name.as_str()),
                _ => None,
            });
            let suggested = owner.map(|o| {
                units.handler_name(&format!(
                    "{o}{}",
                    prop.name.strip_prefix("On").unwrap_or(prop.name)
                ))
            });
            let mut names: Vec<String> = lines
                .iter()
                .filter_map(|l| assignment(l.trim()))
                .filter(|(p, v)| {
                    p.rsplit('.').next().is_some_and(|n| n.starts_with("On")) && !v.is_empty()
                })
                .map(|(_, v)| v.to_string())
                .collect();
            names.sort_unstable();
            names.dedup();
            suggested
                .into_iter()
                .chain(names)
                .map(|n| entry(&n, CompletionEntryKind::Method))
                .collect()
        }
        PropKind::Ref => lines
            .iter()
            .filter_map(|l| object_header(l))
            .map(|(n, _, _)| entry(&n, CompletionEntryKind::Reference))
            .collect(),
        _ => return None,
    };
    Some((col, values))
}

/// The diagnostics of `.rfm` `text`.
pub fn lint(app: &App, text: &str) -> Vec<EditorDiagnostic> {
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let ol = outline(&lines);
    let mut out = Vec::new();
    let diag = |line: usize, a: usize, b: usize, severity, message: String| EditorDiagnostic {
        range: TextRange::on_line(line, a, b.max(a + 1)),
        severity,
        message,
        source: Some("rfm".into()),
        code: None,
        related: Vec::new(),
    };
    if let Err(ccl::rfm::RfmError::Syntax { line, message }) = ccl::rfm::check_syntax(text) {
        let l = line.saturating_sub(1).min(lines.len().saturating_sub(1));
        let len = lines.get(l).map_or(1, |s| s.chars().count());
        out.push(diag(l, 0, len, DiagnosticSeverity::Error, message));
    }
    let mut instances = Instances::new(app);
    let mut names: HashMap<String, usize> = HashMap::new();
    let indent = |l: &str| l.chars().take_while(|c| c.is_whitespace()).count();
    for (i, line) in lines.iter().enumerate() {
        if ol.in_value[i] {
            continue;
        }
        let t = line.trim();
        let at = indent(line);
        let len = t.chars().count();
        if let Some((name, class, class_col)) = object_header(line) {
            if !name.is_empty()
                && let Some(first) = names.insert(name.to_ascii_lowercase(), i)
            {
                out.push(diag(
                    i,
                    at,
                    at + len,
                    DiagnosticSeverity::Error,
                    format!("duplicate name {name} (also on line {})", first + 1),
                ));
            }
            if !class.is_empty() && !app.classes.contains(&class) {
                out.push(diag(
                    i,
                    class_col,
                    class_col + class.chars().count(),
                    DiagnosticSeverity::Error,
                    format!("unknown class {class}"),
                ));
            }
            continue;
        }
        if t.eq_ignore_ascii_case("end") && ol.frames[i].is_empty() {
            out.push(diag(
                i,
                at,
                at + len,
                DiagnosticSeverity::Error,
                "'end' without an object".into(),
            ));
            continue;
        }
        let Some((path, value)) = assignment(t) else {
            continue;
        };
        let Some(class) = current_class(&ol.frames[i]) else {
            continue;
        };
        let Some(obj) = instances.get(class) else {
            continue;
        };
        let segs: Vec<&str> = path.split('.').collect();
        let path_len = path.chars().count();
        let Some((target, props)) = props_at(obj, &segs[..segs.len() - 1]) else {
            out.push(diag(
                i,
                at,
                at + path_len,
                DiagnosticSeverity::Warning,
                format!("{class} has no property {path}"),
            ));
            continue;
        };
        let name = segs[segs.len() - 1];
        let Some(prop) = props.iter().find(|p| p.name.eq_ignore_ascii_case(name)) else {
            out.push(diag(
                i,
                at,
                at + path_len,
                DiagnosticSeverity::Warning,
                format!("{class} has no property {path}"),
            ));
            continue;
        };
        let value_col = at
            + t.find('=').map_or(0, |e| {
                t[..=e].chars().count() + (t[e + 1..].len() - t[e + 1..].trim_start().len())
            });
        let bad = |v: &str| {
            diag(
                i,
                value_col,
                value_col + value.chars().count(),
                DiagnosticSeverity::Error,
                format!("{path} cannot be {v}"),
            )
        };
        match prop.kind {
            PropKind::Bool
                if !value.eq_ignore_ascii_case("true") && !value.eq_ignore_ascii_case("false") =>
            {
                out.push(bad(value))
            }
            PropKind::Ident | PropKind::Set => {
                let Some(allowed) = target.enum_values(prop.name) else {
                    continue;
                };
                let given: Vec<&str> = if prop.kind == PropKind::Set {
                    value
                        .trim_matches(['[', ']'])
                        .split(',')
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .collect()
                } else {
                    vec![value]
                };
                if let Some(v) = given
                    .into_iter()
                    .find(|v| !allowed.iter().any(|a| a.eq_ignore_ascii_case(v)))
                {
                    let mut d = bad(v);
                    d.message = format!("{d} (one of {})", allowed.join(", "), d = d.message);
                    out.push(d);
                }
            }
            _ => {}
        }
    }
    if let Some(Frame::Object { name, line, .. }) =
        ol.frames.last().zip(lines.last()).and_then(|(f, last)| {
            // Frames still open after the last line.
            let mut f = f.clone();
            let t = last.trim().to_ascii_lowercase();
            if t == "end" || t == "end>" {
                f.pop();
            } else if let Some((n, c, _)) = object_header(last) {
                f.push(Frame::Object {
                    name: n,
                    class: c,
                    line: lines.len() - 1,
                });
            }
            f.into_iter()
                .rev()
                .find(|x| matches!(x, Frame::Object { .. }))
        })
    {
        let len = lines[line].chars().count();
        out.push(diag(
            line,
            0,
            len,
            DiagnosticSeverity::Error,
            format!("{name} has no 'end'"),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(str::to_string).collect()
    }

    fn labels(app: &App, src: &str, line: usize) -> Vec<String> {
        let l = lines(src);
        let col = l[line].chars().count();
        completions(app, &l, TextPos::new(line, col))
            .map(|(_, e)| e.into_iter().map(|e| e.label).collect())
            .unwrap_or_default()
    }

    #[test]
    fn completes_classes_properties_and_values() {
        let app = App::headless();
        assert!(
            labels(&app, "object Form1: Form\n  object Button1: TBut\n", 1)
                .contains(&"Button".to_string())
        );
        let src = "object Form1: Form\n  object Button1: Button\n    Cap\n    Font.\n    Align = al\n    Anchors = [akLeft, ak\n    Default = \n    OnClick = \n  end\nend\n";
        let props = labels(&app, src, 2);
        assert!(
            props.contains(&"Caption".to_string())
                && props.contains(&"OnClick".to_string())
                && props.contains(&"object".to_string()),
            "{props:?}"
        );
        assert!(
            labels(&app, src, 3).contains(&"Style".to_string()),
            "Font's properties"
        );
        assert!(labels(&app, src, 4).contains(&"alClient".to_string()));
        assert!(labels(&app, src, 5).contains(&"akRight".to_string()));
        assert_eq!(labels(&app, src, 6), vec!["True", "False"]);
        assert!(
            !labels(&app, src, 7).is_empty(),
            "a handler name is offered (the language names it: see the Rust crate)"
        );
        let l = lines(src);
        assert_eq!(
            completions(&app, &l, TextPos::new(4, 13)).unwrap().0,
            12,
            "the value's word is replaced"
        );
    }

    #[test]
    fn lints_what_would_not_load() {
        let app = App::headless();
        let src = "object Form1: Form\n  Caption = 'x'\n  Bogus = 1\n  object Button1: TButon\n  end\n  object Edit1: Edit\n    Align = alMiddle\n    Anchors = [akLeft, akNorth]\n    Enabled = Maybe\n    Items.Strings = (\n      'a'\n      'b')\n  end\n  object Edit1: Edit\n  end\nend\n";
        let d = lint(&app, src);
        let msgs: Vec<(usize, &str)> = d
            .iter()
            .map(|d| (d.range.start.line, d.message.as_str()))
            .collect();
        assert!(
            msgs.iter()
                .any(|(l, m)| *l == 2 && m.contains("no property Bogus")),
            "{msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|(l, m)| *l == 3 && m.contains("unknown class TButon")),
            "{msgs:?}"
        );
        assert!(
            msgs.iter().any(|(l, m)| *l == 6 && m.contains("alMiddle")),
            "{msgs:?}"
        );
        assert!(
            msgs.iter().any(|(l, m)| *l == 7 && m.contains("akNorth")),
            "{msgs:?}"
        );
        assert!(
            msgs.iter().any(|(l, m)| *l == 8 && m.contains("Maybe")),
            "{msgs:?}"
        );
        assert!(
            msgs.iter()
                .any(|(l, m)| *l == 13 && m.contains("duplicate name Edit1")),
            "{msgs:?}"
        );
        assert!(
            !msgs.iter().any(|(l, _)| (10..=11).contains(l)),
            "string list lines are values: {msgs:?}"
        );
        assert_eq!(
            d[msgs.iter().position(|(l, _)| *l == 3).unwrap()].range,
            TextRange::on_line(3, 18, 24),
            "the class is marked"
        );
        // Syntax errors and a missing end.
        let d = lint(
            &app,
            "object Form1: Form\n  object B: Button\n    Caption = \nend\n",
        );
        assert!(
            d.iter().any(|d| d.severity == DiagnosticSeverity::Error),
            "{d:?}"
        );
        assert!(lint(&app, "object Form1: Form\n  Caption = 'ok'\nend\n").is_empty());
    }
}
