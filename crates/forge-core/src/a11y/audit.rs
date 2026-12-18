//! Accessible names for the IDE's own controls.
//!
//! [`unnamed`] walks every control and lists the ones a keyboard user can
//! reach (tab stops, and lists, trees, grids, tab strips and tool bars a
//! screen reader navigates into) whose `AccessibleInfo` has no name.
//! [`name_controls`] is the fix that needs no call site to change: it gives
//! each such control a name from what it has, in this order:
//!
//! 1. a `ToolButton`'s caption (the label of an icon-only button), else its
//!    tooltip's first part;
//! 2. the control's hint (the part before ` (keys)` or `:`);
//! 3. its caption, for controls that do not show their value in it;
//! 4. its placeholder (`TextHint`);
//! 5. its component name (`messages_list` -> "Messages list"), unless that
//!    is only the class (`Edit1`);
//! 6. the caption of the tab, group or panel it sits in;
//! 7. its class.
//!
//! The last two are *weak* names ([`NameReport::weak`]): they pass the
//! check but a call site should do better (a hint or `AccessibleName`).
//! Names the pass made are tracked, so when the language changes (hints and
//! captions are translated) the next pass renames them; a name the code
//! set itself is never touched.

use std::cell::RefCell;
use std::collections::HashMap;

use ccl::access::{AccessibleRole, accessible_info};
use ccl::app::App;
use ccl::comctrls::{ToolButton, ToolButtonStyle};
use ccl::component::ComponentId;

/// A control the audit found without a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub control: ComponentId,
    /// `messages_list (ListBox)`.
    pub what: String,
}

/// What [`name_controls`] did.
#[derive(Clone, Debug, Default)]
pub struct NameReport {
    /// Controls given a name.
    pub named: usize,
    /// Controls whose name is a guess from the class or the surroundings.
    pub weak: Vec<Finding>,
}

thread_local! {
    /// The names the pass gave (so that it can tell them from the code's).
    static AUTO: RefCell<HashMap<ComponentId, String>> = RefCell::new(HashMap::new());
}

/// Whether a control of `role` needs a name when a user can reach it.
pub fn needs_name(role: AccessibleRole) -> bool {
    use AccessibleRole as R;
    !matches!(
        role,
        R::Window
            | R::Pane
            | R::Client
            | R::Grouping
            | R::PropertyPage
            | R::StaticText
            | R::Separator
            | R::Graphic
            | R::None
            | R::WhiteSpace
            | R::Dialog
            | R::Default
    )
}

/// Roles a screen reader navigates into although they are not tab stops.
fn navigable(role: AccessibleRole) -> bool {
    use AccessibleRole as R;
    matches!(
        role,
        R::List
            | R::Outline
            | R::Table
            | R::PageTabList
            | R::ToolBar
            | R::StatusBar
            | R::Document
            | R::Chart
    )
}

fn controls(app: &App) -> Vec<ComponentId> {
    app.registry
        .iter()
        .filter(|(_, c)| c.as_control().is_some())
        .map(|(id, _)| id)
        .collect()
}

fn what(app: &App, id: ComponentId) -> String {
    app.control(id)
        .map(|c| format!("{} ({})", c.ctl().name(), c.class_name()))
        .unwrap_or_default()
}

fn is_divider(app: &App, id: ComponentId) -> bool {
    app.get::<ToolButton>(id).is_some_and(|b| {
        matches!(
            b.style,
            ToolButtonStyle::Divider | ToolButtonStyle::Separator
        )
    })
}

/// Whether `id` is a control that must have a name (given its role).
fn wants_name(app: &App, id: ComponentId, role: AccessibleRole) -> bool {
    let Some(c) = app.control(id) else {
        return false;
    };
    needs_name(role) && (c.can_focus() || navigable(role)) && !is_divider(app, id)
}

/// The focusable controls (and navigable lists, trees, grids) without an
/// accessible name.
pub fn unnamed(app: &App) -> Vec<Finding> {
    let mut out = Vec::new();
    for id in controls(app) {
        let Some(info) = accessible_info(app, id) else {
            continue;
        };
        if wants_name(app, id, info.role) && info.name.trim().is_empty() {
            out.push(Finding {
                control: id,
                what: what(app, id),
            });
        }
    }
    out
}

/// `messages_list` -> `Messages list`; `Edit1` -> `Edit`.
pub fn humanize(name: &str) -> String {
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let mut out = String::new();
    let mut prev_lower = false;
    for ch in base.chars() {
        if ch == '_' || ch == '-' {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            prev_lower = false;
            continue;
        }
        if ch.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        out.extend(ch.to_lowercase());
    }
    let out = out.trim().to_string();
    let mut chars = out.chars();
    match chars.next() {
        Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The label part of a tooltip: `Run (Ctrl+F5): Run it` -> `Run`.
pub fn label_of_hint(hint: &str) -> String {
    let short = ccl::appevents::get_short_hint(hint);
    let cut = [short.find(" ("), short.find(": ")]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(short.len());
    short[..cut].replace('&', "").trim().to_string()
}

/// Where a name came from.
enum Source {
    Good,
    Weak,
}

fn derive(app: &App, id: ComponentId, role: AccessibleRole) -> Option<(String, Source)> {
    let c = app.control(id)?;
    let ctl = c.ctl();
    let shows_value = matches!(
        role,
        AccessibleRole::Text
            | AccessibleRole::ComboBox
            | AccessibleRole::DropList
            | AccessibleRole::List
            | AccessibleRole::Outline
            | AccessibleRole::Table
            | AccessibleRole::Document
    );
    let hint = label_of_hint(ctl.hint());
    if !hint.is_empty() {
        return Some((hint, Source::Good));
    }
    let caption = ctl.caption().replace('&', "");
    if !shows_value && !caption.trim().is_empty() {
        return Some((caption.trim().to_string(), Source::Good));
    }
    if let Some(p) = c
        .get_prop("TextHint")
        .map(|v| v.to_text())
        .filter(|t| !t.trim().is_empty())
    {
        return Some((p, Source::Good));
    }
    let human = humanize(ctl.name());
    if !human.is_empty() && !human.eq_ignore_ascii_case(c.class_name()) {
        return Some((human, Source::Good));
    }
    // The tab, group or panel it sits in.
    let mut cur = ctl.parent();
    for _ in 0..256 {
        let Some(p) = cur.and_then(|p| app.control(p)) else {
            break;
        };
        let cap = p.ctl().caption().replace('&', "");
        if !cap.trim().is_empty()
            && !matches!(
                p.class_name(),
                "Edit" | "SearchBox" | "Memo" | "ComboBox" | "CodeEdit"
            )
        {
            return Some((
                format!("{} {}", cap.trim(), c.class_name().to_lowercase()),
                Source::Weak,
            ));
        }
        cur = p.ctl().parent();
    }
    Some((humanize(c.class_name()), Source::Weak))
}

/// Gives every control [`unnamed`] would list a name (see the module
/// documentation), renames the ones this pass named before, and keeps tool
/// buttons' names in step with their captions and tooltips.
pub fn name_controls(app: &mut App) -> NameReport {
    let ids = controls(app);
    // Forget names of controls that are gone; take back the pass's own names so they are derived afresh.
    AUTO.with(|a| a.borrow_mut().retain(|id, _| app.exists(*id)));
    let prev: Vec<(ComponentId, String)> =
        AUTO.with(|a| a.borrow().iter().map(|(k, v)| (*k, v.clone())).collect());
    for (id, name) in prev {
        if let Some(c) = app.control_mut(id)
            && c.ctl().accessible_name() == name
        {
            c.ctl_mut().set_accessible_name("");
        }
    }
    AUTO.with(|a| a.borrow_mut().clear());
    // Decide with the tree borrowed, then write.
    let mut set: Vec<(ComponentId, String, Option<String>)> = Vec::new();
    let mut weak = Vec::new();
    for id in ids {
        let Some(info) = accessible_info(app, id) else {
            continue;
        };
        let Some(c) = app.control(id) else { continue };
        if c.class_name() == "ToolButton" {
            if is_divider(app, id) {
                continue;
            }
            // An icon-only button: its label is its name, its tooltip the description.
            let label = {
                let cap = c.ctl().caption().replace('&', "");
                if cap.trim().is_empty() {
                    label_of_hint(c.ctl().hint())
                } else {
                    cap.trim().to_string()
                }
            };
            if !label.is_empty() && c.ctl().accessible_name().is_empty() {
                let tip = c.ctl().hint().to_string();
                set.push((
                    id,
                    label,
                    Some(ccl::appevents::get_short_hint(&tip).to_string())
                        .filter(|t| !t.is_empty() && c.ctl().accessible_description().is_empty()),
                ));
                continue;
            }
        }
        if !wants_name(app, id, info.role) || !info.name.trim().is_empty() {
            continue;
        }
        if let Some((name, src)) = derive(app, id, info.role) {
            if matches!(src, Source::Weak) {
                weak.push(Finding {
                    control: id,
                    what: what(app, id),
                });
            }
            set.push((id, name, None));
        }
    }
    let named = set.len();
    for (id, name, desc) in set {
        if let Some(c) = app.control_mut(id) {
            c.ctl_mut().set_accessible_name(name.clone());
            if let Some(d) = desc {
                c.ctl_mut().set_accessible_description(d);
            }
        }
        AUTO.with(|a| a.borrow_mut().insert(id, name));
    }
    NameReport { named, weak }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn humanize_turns_identifiers_into_sentence_case_labels_and_drops_numeric_names() {
        assert_eq!(humanize("messages_list"), "Messages list");
        assert_eq!(humanize("ProjectTree"), "Project tree");
        assert_eq!(humanize("Edit1"), "Edit");
        assert_eq!(humanize("sql_bar_run"), "Sql bar run");
        assert_eq!(humanize("12"), "");
    }

    #[test]
    fn label_of_hint_takes_the_text_before_the_shortcut_colon_or_pipe() {
        assert_eq!(
            label_of_hint("Run (Ctrl+Alt+Enter): Run the statement"),
            "Run"
        );
        assert_eq!(
            label_of_hint("Auto-commit: Commit after every statement"),
            "Auto-commit"
        );
        assert_eq!(label_of_hint("Save|Saves the file"), "Save");
        assert_eq!(label_of_hint(""), "");
    }
}
