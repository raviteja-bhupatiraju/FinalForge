//! Form > Check Form Accessibility: what a screen reader or keyboard user
//! would trip over on the form being designed, listed in Messages.
//!
//! * Controls a user can tab to with no accessible name (no caption, no
//!   `AccessibleName`, no `Label` whose `FocusControl` they are).
//! * Text whose color is too close to its background (WCAG 2.1 contrast:
//!   4.5:1, 3:1 for large text), with `clDefault`/system colors resolved to
//!   the classic palette.
//! * Tab order: a container whose tab order does not follow the reading
//!   order (top to bottom, left to right), and controls that take focus but
//!   are not tab stops (keyboard users cannot reach them).
//!
//! The rules are in [`check_form`] (pure: the IDE's `App` and the designed
//! form's root); the command only lists its findings.

use super::*;
use ccl::access::{AccessibleRole, accessible_info};
use ccl::types::{Color, FontStyle, SystemColor};

pub const CHECK: &str = "A11y.CheckForm";

/// One problem [`check_form`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub control: ComponentId,
    /// `Edit1 (Edit)`.
    pub what: String,
    pub kind: FindingKind,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindingKind {
    NoName,
    LowContrast,
    TabOrder,
    NotTabStop,
}

/// WCAG relative luminance of an sRGB color.
fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// The WCAG contrast ratio of two colors (1 to 21).
pub fn contrast_ratio(a: Color, b: Color) -> f64 {
    let (la, lb) = (luminance(a.to_rgb_default()), luminance(b.to_rgb_default()));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// The text color of control `id` (its font's, `clDefault`: the window text).
fn text_color(app: &App, id: ComponentId) -> Color {
    match app.effective_font(id).color {
        Color::System(SystemColor::Default) => Color::WINDOW_TEXT,
        c => c,
    }
}

fn background(app: &App, id: ComponentId, role: AccessibleRole) -> Color {
    match app.effective_color(id) {
        // Edits and lists paint a window-colored field.
        Color::System(SystemColor::BtnFace)
            if matches!(
                role,
                AccessibleRole::Text
                    | AccessibleRole::List
                    | AccessibleRole::ComboBox
                    | AccessibleRole::Outline
                    | AccessibleRole::Table
            ) =>
        {
            Color::WINDOW
        }
        c => c,
    }
}

/// Whether the role shows text a user reads (contrast matters).
fn shows_text(role: AccessibleRole) -> bool {
    use AccessibleRole as R;
    matches!(
        role,
        R::StaticText
            | R::Link
            | R::Text
            | R::PushButton
            | R::CheckButton
            | R::RadioButton
            | R::ComboBox
            | R::List
            | R::Grouping
            | R::Outline
            | R::Table
            | R::PageTabList
            | R::StatusBar
    )
}

/// Whether a control of `role` needs a name when it can take the focus.
fn needs_name(role: AccessibleRole) -> bool {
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
    )
}

/// The accessibility problems of the form (or frame) rooted at `root`.
pub fn check_form(app: &App, root: ComponentId) -> Vec<Finding> {
    // System colors as the program paints them (the project's style, not
    // the IDE's theme).
    let saved = ccl::styles::current_palette();
    ccl::styles::set_current_palette(ccl::styles::StyleManager::palette_for(app, root));
    let out = check_form_colors(app, root);
    ccl::styles::set_current_palette(saved);
    out
}

fn check_form_colors(app: &App, root: ComponentId) -> Vec<Finding> {
    let mut out = Vec::new();
    let what = |id: ComponentId| {
        app.control(id)
            .map(|c| format!("{} ({})", c.ctl().name(), c.class_name()))
            .unwrap_or_default()
    };
    for id in app.descendants(root) {
        let Some(c) = app.control(id) else { continue };
        if !c.ctl().visible() {
            continue;
        }
        let Some(info) = accessible_info(app, id) else {
            continue;
        };
        let focusable = c.can_focus() && c.ctl().enabled();
        if focusable && needs_name(info.role) && info.name.trim().is_empty() {
            out.push(Finding {
                control: id,
                what: what(id),
                kind: FindingKind::NoName,
                message: "has no accessible name: set AccessibleName, or point a Label's FocusControl at it".into(),
            });
        }
        if focusable && !c.ctl().tab_stop() && needs_name(info.role) {
            out.push(Finding { control: id, what: what(id), kind: FindingKind::NotTabStop, message: "takes the focus but is not a tab stop (TabStop = False): keyboard users cannot reach it".into() });
        }
        let has_text = !c.ctl().caption().trim().is_empty()
            || !c.ctl().text().trim().is_empty()
            || info.value.as_deref().is_some_and(|v| !v.is_empty());
        if shows_text(info.role) && has_text {
            let fg = text_color(app, id);
            let bg = background(app, id, info.role);
            let font = app.effective_font(id);
            let large =
                font.size >= 18 || (font.size >= 14 && font.style.contains(FontStyle::Bold));
            let need = if large { 3.0 } else { 4.5 };
            let ratio = contrast_ratio(fg, bg);
            if ratio < need {
                out.push(Finding {
                    control: id,
                    what: what(id),
                    kind: FindingKind::LowContrast,
                    message: format!("low contrast {ratio:.1}:1 between Font.Color and Color (at least {need}:1 needed{})", if large { " for large text" } else { "" }),
                });
            }
        }
    }
    // Tab order against reading order, per container.
    let mut containers = vec![root];
    containers.extend(app.descendants(root));
    for p in containers {
        let Some(pc) = app.control(p) else { continue };
        let mut stops: Vec<(i32, ComponentId, i32, i32)> = pc
            .ctl()
            .children()
            .iter()
            .filter_map(|id| {
                let c = app.control(*id)?;
                (c.ctl().visible() && c.ctl().tab_stop() && c.can_focus()).then(|| {
                    let b = c.ctl().bounds();
                    (c.ctl().tab_order(), *id, b.top, b.left)
                })
            })
            .collect();
        if stops.len() < 2 {
            continue;
        }
        stops.sort_by_key(|s| s.0);
        for w in stops.windows(2) {
            let (a, b) = (w[0], w[1]);
            // `b` comes after `a` in the tab order but is clearly above it,
            // or on the same row and to its left.
            let row_tolerance = 8;
            let above = b.2 + row_tolerance < a.2;
            let same_row_left = (b.2 - a.2).abs() <= row_tolerance && b.3 < a.3;
            if above || same_row_left {
                out.push(Finding {
                    control: b.1,
                    what: what(b.1),
                    kind: FindingKind::TabOrder,
                    message: format!("tab order {} follows {} (TabOrder {}) but comes before it on screen: fix it with Edit > Tab Order", b.0, what(a.1), a.0),
                });
                break;
            }
        }
    }
    out
}

#[derive(Default)]
pub struct A11yFeature {
    /// The findings of the last check (tests read them).
    pub findings: Vec<Finding>,
}

impl IdeFeature for A11yFeature {
    fn id(&self) -> &'static str {
        "a11y"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(CHECK, "Check Form &Accessibility")
                .menu("&Tools")
                .group(30)
                .key("Shift+Ctrl+F11"),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd != CHECK {
            return;
        }
        ide.clear_messages(app);
        let Some(root) = ide.design_root else {
            ide.add_message(
                app,
                "Check Form Accessibility: open a form in the designer first.".into(),
                None,
            );
            ide.show_bottom_page(app, ide.messages_page);
            return;
        };
        self.findings = check_form(app, root);
        let form = app
            .control(root)
            .map(|c| c.ctl().name().to_string())
            .unwrap_or_default();
        if self.findings.is_empty() {
            ide.add_message(
                app,
                format!("Accessibility of {form}: no problems found (names, contrast, tab order)."),
                None,
            );
        } else {
            ide.add_message(
                app,
                format!(
                    "Accessibility of {form}: {} problem(s):",
                    self.findings.len()
                ),
                None,
            );
            for f in self.findings.clone() {
                ide.add_message(app, format!("  {}: {}", f.what, f.message), None);
            }
        }
        ide.show_bottom_page(app, ide.messages_page);
        ide.set_status(
            app,
            format!("Accessibility check: {} problem(s).", self.findings.len()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_ratio_is_21_for_black_on_white_and_1_for_identical_colours() {
        assert!(
            (contrast_ratio(Color::Rgb(0, 0, 0), Color::Rgb(255, 255, 255)) - 21.0).abs() < 0.01
        );
        assert!(
            (contrast_ratio(Color::Rgb(255, 255, 255), Color::Rgb(255, 255, 255)) - 1.0).abs()
                < 0.01
        );
        // #777 on white: 4.48, just under AA.
        assert!(contrast_ratio(Color::Rgb(0x77, 0x77, 0x77), Color::WINDOW) < 4.5);
    }

    #[test]
    fn finds_names_contrast_and_tab_order() {
        let mut app = App::headless();
        let form = app.create_form::<Form>();
        let rfm = "object Form1: Form
  object Label1: Label
    Left = 8
    Top = 8
    Caption = 'Name'
    FocusControl = Edit1
  end
  object Edit1: Edit
    Left = 80
    Top = 8
    TabOrder = 1
  end
  object Edit2: Edit
    Left = 80
    Top = 40
    TabOrder = 0
  end
  object Faint: Label
    Left = 8
    Top = 80
    Caption = 'Faint'
    Font.Color = 15790320
  end
end
";
        ccl::rfm::load_into(&mut app, form, rfm).unwrap();
        app.show_form(form);
        let f = check_form(&app, form.id());
        let kinds: Vec<(String, FindingKind)> =
            f.iter().map(|x| (x.what.clone(), x.kind)).collect();
        assert!(
            kinds.contains(&("Edit2 (Edit)".to_string(), FindingKind::NoName)),
            "{kinds:?}"
        );
        assert!(
            !kinds
                .iter()
                .any(|(w, k)| w == "Edit1 (Edit)" && *k == FindingKind::NoName),
            "named by its label: {kinds:?}"
        );
        assert!(
            kinds.contains(&("Faint (Label)".to_string(), FindingKind::LowContrast)),
            "{kinds:?}"
        );
        assert!(
            kinds.contains(&("Edit1 (Edit)".to_string(), FindingKind::TabOrder)),
            "{kinds:?}"
        );
    }
}
