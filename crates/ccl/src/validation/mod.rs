//! Validation completed (feature `validation`; N3 of the .NET gap
//! packages), on the WinForms hooks of [`crate::ctlext`]:
//!
//! * **Errors shown where they happen.**  Every validation's outcome
//!   ([`crate::ctlext::validate_control`]: focus leaving a control,
//!   `ValidateChildren`, a binding that cannot write its value) reaches the
//!   `ErrorIndicator`s of the control's form whose `ShowValidationErrors`
//!   is on (the default): a failed control gets the blinking icon with the
//!   message as its hint (`ValidatingArgs.message`, a binding's conversion
//!   or model error), a control that passes loses it.
//! * [`ValidationSummaryList`]: a list of the form's current errors
//!   (ASP.NET's `ValidationSummary`, WPF's `Validation.Errors`); a click on
//!   one focuses its control.  [`errors`] is the same list in code.
//! * **Model rules** ([`rules`]): `#[validate(required, range(0, 120))]`
//!   rows of [`observable!`](crate::observable) and `ValidationRules` on a
//!   `Binding` (`System.ComponentModel.DataAnnotations`).
//! * **Class validation** of the masked and number edits: `MaskEdit`
//!   (a started but incomplete mask), `NumberBox` and `ValidateEdit` (text
//!   that is not a number, a number outside `MinValue`..`MaxValue`) refuse
//!   to give up focus, like WinForms' `MaskedTextBox.ValidatingType`.
//! * A press on a button whose focus change was refused does not click it
//!   (WinForms): `App::mouse_down` stops there.
//!
//! [`install`] sets it all up; `App::lean` (so `App::new` too) calls it
//! with the feature on.

pub mod rules;
pub mod summary;

use std::cell::RefCell;

use crate::app::App;
use crate::component::ComponentId;

pub use rules::{Rule, check_all, check_rules, parse_rules, regex_match};
pub use summary::{ErrorClickArgs, ValidationSummaryList};

/// The message shown for a control whose validation was canceled without
/// one.
pub const DEFAULT_MESSAGE: &str = "The value is not valid.";

thread_local! {
    /// The controls whose last validation failed, with the message, in the
    /// order they failed.
    static ERRORS: RefCell<Vec<(u64, ComponentId, String)>> = const { RefCell::new(Vec::new()) };
}

/// Registers `ValidationSummaryList` (and installs validation).
pub fn register_classes(classes: &mut crate::component::ClassRegistry) {
    install();
    classes.register::<ValidationSummaryList>();
    crate::event::register_args_type::<ErrorClickArgs>("ccl::validation::ErrorClickArgs");
}

/// Installs the extension properties ([`crate::ctlext::install`]), the
/// result hook that drives `ErrorIndicator`s and summaries, and the class
/// validators of the masked and number edits.  Idempotent.
pub fn install() {
    crate::ctlext::install();
    crate::ctlext::add_result_hook(on_result);
    crate::ctlext::set_class_validator::<crate::maskedit::MaskEdit>(validate_mask_edit);
    #[cfg(feature = "dateedit")]
    crate::ctlext::set_class_validator::<crate::dateedit::DateEdit>(validate_date_edit);
    #[cfg(feature = "numberbox")]
    {
        crate::ctlext::set_class_validator::<crate::numberbox::NumberBox>(validate_number_box);
        crate::ctlext::set_class_validator::<crate::numberbox::ValidateEdit>(
            validate_validate_edit,
        );
    }
}

/// The controls whose last validation failed, with their messages: those
/// in `form` (any form: `None`), oldest first.
pub fn errors(app: &App, form: Option<ComponentId>) -> Vec<(ComponentId, String)> {
    ERRORS.with(|e| {
        e.borrow()
            .iter()
            .filter(|(u, c, _)| {
                *u == app.uid() && app.exists(*c) && form.is_none_or(|f| in_scope(app, Some(f), *c))
            })
            .map(|(_, c, m)| (*c, m.clone()))
            .collect()
    })
}

/// The message of `control`'s last failed validation (`None`: it passed or
/// was never validated).  With several `App`s on the thread this cannot tell
/// whose control is meant: use [`error_of_in`].
pub fn error_of(control: ComponentId) -> Option<String> {
    ERRORS.with(|e| {
        e.borrow()
            .iter()
            .find(|(_, c, _)| *c == control)
            .map(|(_, _, m)| m.clone())
    })
}

/// [`error_of`] for a control of `app`.
pub fn error_of_in(app: &App, control: ComponentId) -> Option<String> {
    ERRORS.with(|e| {
        e.borrow()
            .iter()
            .find(|(u, c, _)| *u == app.uid() && *c == control)
            .map(|(_, _, m)| m.clone())
    })
}

/// Forgets every error of the controls in `form` (all: `None`) and clears
/// them from the indicators and summaries (a form reset or canceled).
pub fn clear_errors(app: &mut App, form: Option<ComponentId>) {
    let gone: Vec<ComponentId> = errors(app, form).into_iter().map(|(c, _)| c).collect();
    for c in gone {
        on_result(app, c, true, "");
    }
}

/// Whether `control` belongs to the form or data module `owner` (a
/// component without an owner sees every control).
pub(crate) fn in_scope(app: &App, owner: Option<ComponentId>, control: ComponentId) -> bool {
    let Some(owner) = owner else { return true };
    app.parent_form(control) == Some(owner)
        || app.get_dyn(control).and_then(|c| c.base().owner()) == Some(owner)
}

/// The validation result hook: records the error and shows it.
fn on_result(app: &mut App, control: ComponentId, ok: bool, message: &str) {
    let message = if ok {
        String::new()
    } else if message.is_empty() {
        DEFAULT_MESSAGE.to_string()
    } else {
        message.to_string()
    };
    ERRORS.with(|e| {
        let mut e = e.borrow_mut();
        // Only this app's rows: another app's ids are not ours to judge.
        e.retain(|(u, c, _)| *u != app.uid() || app.exists(*c));
        let old = e
            .iter()
            .position(|(u, c, _)| *u == app.uid() && *c == control);
        match (old, ok) {
            (Some(i), true) => {
                e.remove(i);
            }
            (Some(i), false) => e[i].2 = message.clone(),
            (None, false) => e.push((app.uid(), control, message.clone())),
            (None, true) => {}
        }
    });
    // The indicators and summaries that see the control.  Every summary is
    // told (not only on a change of the recorded error): one cleared or
    // created since still gets the row; `set_error` ignores no-ops.
    let mut indicators = Vec::new();
    let mut summaries = Vec::new();
    for (id, c) in app.registry.iter() {
        let owner = c.base().owner();
        if let Some(ind) = c
            .as_any()
            .downcast_ref::<crate::extra::errorindicator::ErrorIndicator>()
        {
            if ind.show_validation_errors && in_scope(app, owner, control) {
                indicators.push(id);
            }
        } else if c.as_any().is::<ValidationSummaryList>()
            && in_scope(app, app.parent_form(id).or(owner), control)
        {
            summaries.push(id);
        }
    }
    for ind in indicators {
        app.with_taken_as::<crate::extra::errorindicator::ErrorIndicator, _>(ind, |app, i| {
            if i.error(control) != message {
                i.set_error(app, control, &message);
            }
        });
    }
    for s in summaries {
        app.with_taken_as::<ValidationSummaryList, _>(s, |app, s| {
            s.set_error(app, control, &message)
        });
    }
    // A taken component (say, the summary whose row click moved the focus
    // and so validated) is not in the registry walk: it is told when it is
    // back, if it is an indicator or summary that sees the control.
    let taken: Vec<ComponentId> = app
        .registry
        .ids()
        .into_iter()
        .filter(|id| app.registry.is_taken(*id))
        .collect();
    for id in taken {
        let message = message.clone();
        app.defer_until_back(id, move |app| {
            if let Some(owner) = app
                .get::<crate::extra::errorindicator::ErrorIndicator>(id)
                .filter(|i| i.show_validation_errors)
                .map(|i| i.base.owner())
            {
                if in_scope(app, owner, control) {
                    app.with_taken_as::<crate::extra::errorindicator::ErrorIndicator, _>(
                        id,
                        |app, i| {
                            if i.error(control) != message {
                                i.set_error(app, control, &message);
                            }
                        },
                    );
                }
            } else if let Some(owner) = app
                .get::<ValidationSummaryList>(id)
                .map(|s| s.ctl.base.owner())
                && in_scope(app, app.parent_form(id).or(owner), control)
            {
                app.with_taken_as::<ValidationSummaryList, _>(id, |app, s| {
                    s.set_error(app, control, &message)
                });
            }
        });
    }
}

// ---- class validators of the edits ------------------------------------------

fn validate_mask_edit(
    e: &mut crate::maskedit::MaskEdit,
    _app: &mut App,
    args: &mut crate::ctlext::ValidatingArgs,
) {
    if !e.edit_mask().is_empty() && e.edit_text() != e.empty_edit_text() && !e.is_complete() {
        args.cancel = true;
        if args.message.is_empty() {
            args.message = "The value is incomplete.".into();
        }
    }
}

#[cfg(feature = "numberbox")]
fn range_message(v: f64, lo: f64, hi: f64) -> Option<String> {
    use rules::fmt_num;
    (v < lo || v > hi).then(|| {
        format!(
            "The value must be between {} and {}.",
            fmt_num(lo),
            fmt_num(hi)
        )
    })
}

/// A `DateEdit` whose text is not a date: either still typed, or just put back
/// to the old date by the commit on leaving (CTRLS-09).
#[cfg(feature = "dateedit")]
fn validate_date_edit(
    d: &mut crate::dateedit::DateEdit,
    _app: &mut App,
    args: &mut crate::ctlext::ValidatingArgs,
) {
    let msg = d.validation_error().or_else(|| {
        d.take_unparsed_text()
            .map(|t| format!("'{t}' is not a valid date."))
    });
    if let Some(m) = msg {
        args.cancel = true;
        if args.message.is_empty() {
            args.message = m;
        }
    }
}

#[cfg(feature = "numberbox")]
fn validate_number_box(
    n: &mut crate::numberbox::NumberBox,
    _app: &mut App,
    args: &mut crate::ctlext::ValidatingArgs,
) {
    let text = n.text();
    if text.trim().is_empty() {
        return;
    }
    let msg = match n.parse_text(&text) {
        None => Some(format!("'{}' is not a valid number.", text.trim())),
        Some(v) if n.max_value() > n.min_value() => range_message(v, n.min_value(), n.max_value()),
        Some(_) => None,
    };
    if let Some(m) = msg {
        args.cancel = true;
        if args.message.is_empty() {
            args.message = m;
        }
    }
}

#[cfg(feature = "numberbox")]
fn validate_validate_edit(
    e: &mut crate::numberbox::ValidateEdit,
    _app: &mut App,
    args: &mut crate::ctlext::ValidatingArgs,
) {
    if let Some(m) = e.validation_error() {
        args.cancel = true;
        if args.message.is_empty() {
            args.message = m;
        }
    }
}
