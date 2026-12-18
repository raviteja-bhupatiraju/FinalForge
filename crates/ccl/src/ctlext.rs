//! Extension properties of every control and form, installed on first use
//! (N0 hook pass of the .NET gap packages).
//!
//! WinForms gives every control `CausesValidation`, `Validating`,
//! `Validated`, `AccessibleName`, `AccessibleDescription` and
//! `AccessibleRole`, and every form `AutoValidate`.  Putting them on
//! `ControlBase` would cost every CCL program a few KB (every class's
//! constructor, reflection and drop code grows), so they live in
//! [`ControlExt`], reached through the [`ExtSlot`](crate::reflect::ExtSlot)
//! `ControlBase::ext`:
//!
//! * A program gets them by calling [`install`] (or any setter here, which
//!   installs them), or with feature `validation` / `accessibility`
//!   (`App::lean` and `App::new` install them then).  From then on they are
//!   ordinary published properties: the inspector lists them, `.rfm` files
//!   stream them (`CausesValidation = False`, `OnValidating =
//!   Edit1Validating`, `AccessibleName = 'First name'`), `set_prop` and the
//!   C ABI reach them.
//! * A program that never installs them carries none of their code; an
//!   `.rfm` that sets them still loads (the values are kept as unknown
//!   properties).
//!
//! `AutoValidate` is one of them too (a second slot on `FormBase` alone
//! would cost every program a few hundred bytes more): on a form, frame or
//! panel it rules the controls inside; its default `avInherit` asks the
//! container outside, and the outermost answer is
//! `avEnablePreventFocusChange`, the WinForms default for forms.
//!
//! # Validation (WinForms semantics)
//!
//! When focus moves from control A to control B and B's `CausesValidation`
//! is true (the default), A is validated: its class's own validation
//! ([`set_class_validator`], WinForms' `OnValidating` override), the
//! registered validators ([`add_validator`]: bindings push their values and
//! report conversion errors), then `OnValidating` (`ValidatingArgs.cancel`).
//! Not canceled: `OnValidated`.  Canceled: with the form's `AutoValidate =
//! avEnablePreventFocusChange` (the default) focus stays on A,
//! `avEnableAllowFocusChange` lets it go, `avDisable` validates nothing.
//! [`App::validate_children`] (`ValidateChildren`) and [`App::validate`]
//! (`ContainerControl.Validate`) validate on demand, e.g. in an OK button.
//!
//! Buttons that must work with invalid input (Cancel, Help) set
//! `CausesValidation = False`.

use std::any::TypeId;
use std::cell::RefCell;
use std::rc::Rc;

use crate::access::AccessibleRole;
use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase};
use crate::event::Event;
use crate::reflect::TypedExt;

/// `Validating` arguments (`CancelEventArgs`): set `cancel` to keep the
/// value from being accepted (and, by default, focus in the control).
/// `message` says why (an error indicator or binding shows it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ValidatingArgs {
    pub cancel: bool,
    pub message: String,
}

crate::ccl_enum! {
    /// `TAutoValidate` (WinForms `AutoValidate`): what a failed validation
    /// does to the focus change that caused it (`avInherit`: the
    /// containing control's; at the top, `avEnablePreventFocusChange`).
    #[derive(Default)]
    pub enum AutoValidate {
        /// No validation when focus moves.
        Disable => "avDisable",
        /// Focus stays in the control that failed (the WinForms default).
        EnablePreventFocusChange => "avEnablePreventFocusChange",
        /// Validation runs, focus moves anyway.
        EnableAllowFocusChange => "avEnableAllowFocusChange",
        /// The containing control's setting (the property's default).
        #[default]
        Inherit => "avInherit",
    }
}

crate::ccl_enum! {
    /// `TBiDiMode` (N9, feature `i18n`): the reading order and layout of a
    /// control.  `ccl::i18n::apply_bidi` mirrors a form for it.
    #[derive(Default)]
    pub enum BiDiMode {
        /// Left to right (the default).
        #[default]
        LeftToRight => "bdLeftToRight",
        /// Right to left: reading order, alignment, scroll bars and the
        /// layout (Align, Anchors, positions) mirrored.
        RightToLeft => "bdRightToLeft",
        /// Right-to-left reading order and scroll bars; alignment and
        /// layout stay.
        RightToLeftNoAlign => "bdRightToLeftNoAlign",
        /// Right-to-left reading order only.
        RightToLeftReadingOnly => "bdRightToLeftReadingOnly",
    }
}

/// The extension properties of every control.
#[derive(Debug)]
pub struct ControlExt {
    /// `CausesValidation`: receiving focus validates the control that had
    /// it (false on Cancel and Help buttons).
    pub causes_validation: bool,
    /// `OnValidating`: the control is about to lose focus or is validated
    /// by `ValidateChildren`; cancel to reject its value.
    pub on_validating: Event<ValidatingArgs>,
    /// `OnValidated`: validation passed.
    pub on_validated: Event<()>,
    /// `AccessibleName`: the name screen readers say (default: caption or
    /// the label that names it).
    pub accessible_name: String,
    /// `AccessibleDescription` (default: the hint).
    pub accessible_description: String,
    /// `AccessibleRole` (`arDefault`: by class).
    pub accessible_role: AccessibleRole,
    /// `AutoValidate` of a form, frame or panel: what a failed validation
    /// of a control inside does (`avInherit`: ask the container outside).
    pub auto_validate: AutoValidate,
    /// `BiDiMode` (N9): right-to-left reading and layout.
    pub bidi_mode: BiDiMode,
    /// `ParentBiDiMode`: the parent's (at the top, the application's)
    /// `BiDiMode` applies; setting `BiDiMode` clears it.
    pub parent_bidi_mode: bool,
    /// What `ccl::i18n::apply_bidi` did to the control: its children are
    /// mirrored, its `Alignment` flipped, its native window right to left.
    #[cfg_attr(not(feature = "i18n"), allow(dead_code))]
    pub(crate) bidi_state: u8,
    /// `StyleName` (W2-S): the style this control and the controls inside
    /// it paint with (empty: the application's, `ccl::styles`).
    pub style_name: String,
    /// `StyleElements` (W2-S): the parts the style paints (font, client
    /// area, border); the others keep the platform's colors.
    pub style_elements: crate::styles::StyleElements,
    /// `Layout` (phase 0 of the layout managers): which strategy places the
    /// children.  `lyNone` (the default) is the legacy Align / Anchors /
    /// ChildSizing engine.
    pub layout: crate::layout::protocol::Layout,
    /// The strategy object itself (phase 0: installed by code only; phase 1
    /// derives it from `Layout` and `Layout.*`).
    pub(crate) strategy: Option<Rc<dyn crate::layout::protocol::LayoutStrategy>>,
    /// Signature of the last strategy pass (`ccl::layout::engine`); 0: none.
    pub(crate) layout_sig: u64,
    /// `DesignDensity` of a form: the physical size of its logical pixel.
    pub design_density: crate::layout::protocol::DesignDensity,
    /// `OnConfigurationChanged` of a form: size class, orientation,
    /// density, dark mode or font scale changed.
    pub on_configuration_changed: Event<crate::layout::services::ConfigurationArgs>,
    /// The configuration last reported.
    #[cfg_attr(not(feature = "layout-core"), allow(dead_code))]
    pub(crate) config: Option<crate::layout::services::Configuration>,
}

impl Default for ControlExt {
    fn default() -> Self {
        ControlExt {
            causes_validation: true,
            on_validating: Event::new(),
            on_validated: Event::new(),
            accessible_name: String::new(),
            accessible_description: String::new(),
            accessible_role: AccessibleRole::Default,
            auto_validate: AutoValidate::Inherit,
            bidi_mode: BiDiMode::LeftToRight,
            parent_bidi_mode: true,
            bidi_state: 0,
            style_name: String::new(),
            style_elements: crate::styles::all_elements(),
            layout: crate::layout::protocol::Layout::None,
            strategy: None,
            layout_sig: 0,
            design_density: crate::layout::protocol::DesignDensity::Dd96,
            on_configuration_changed: Event::new(),
            config: None,
        }
    }
}

crate::published! {
    impl ControlExt {
        #[meta(category = "Behavior", description = "Whether receiving focus validates the control that had it")]
        CausesValidation: Bool (causes_validation);
        #[meta(category = "Focus", description = "The value is being validated; set Cancel to reject it")]
        OnValidating: Event (on_validating);
        #[meta(category = "Focus", description = "The value passed validation")]
        OnValidated: Event (on_validated);
        #[meta(category = "Accessibility", description = "The name screen readers say")]
        AccessibleName: Str (accessible_name);
        #[meta(category = "Accessibility", description = "What screen readers say after the name")]
        AccessibleDescription: Str (accessible_description);
        #[meta(category = "Accessibility", description = "The kind of control screen readers announce")]
        AccessibleRole: Ident (accessible_role);
        #[meta(category = "Behavior", description = "Forms and containers: what a failed validation inside does to the focus change")]
        AutoValidate: Ident (auto_validate);
        #[meta(category = "Localizable", description = "Right-to-left reading order and mirrored layout (feature i18n)")]
        BiDiMode: Ident { get(s) s.bidi_mode; set(s, v) { s.bidi_mode = v; s.parent_bidi_mode = false; }; }
        #[meta(category = "Localizable", description = "Use the parent's BiDiMode")]
        ParentBiDiMode: Bool (parent_bidi_mode);
        #[meta(category = "Appearance", description = "The style this control and the controls inside it paint with (empty: the application's)")]
        StyleName: Str { get(s) s.style_name.clone(); set(s, v) { s.style_name = v; crate::styles::StyleManager::per_control_used(); }; }
        #[meta(category = "Appearance", description = "The parts the style paints: font, client area, border")]
        StyleElements: Set { get(s) s.style_elements; set(s, v) { s.style_elements = v; crate::styles::StyleManager::per_control_used(); }; }
        #[meta(category = "Layout", description = "Containers: which layout strategy places the children (lyNone: Align, Anchors, ChildSizing)")]
        Layout: Ident (layout);
        #[meta(category = "Layout", description = "Forms: the physical size of a logical pixel (dd96: 1/96 inch, desktop; dd160: 1/160 inch, touch)")]
        DesignDensity: Ident (design_density);
        #[meta(category = "Layout", description = "Forms: the size class, orientation, density, dark mode or font scale changed")]
        OnConfigurationChanged: Event (on_configuration_changed);
    }
}

static CONTROL_PROPS: TypedExt<ControlExt> = TypedExt::new();

/// Something more that validates a control (a binding pushing its value):
/// runs before `OnValidating`.
pub type Validator = fn(&mut App, ComponentId, &mut ValidatingArgs);

/// A class's own validation, type-erased.
type ClassValidator = Rc<dyn Fn(&mut dyn Component, &mut App, &mut ValidatingArgs)>;

thread_local! {
    static VALIDATORS: RefCell<Vec<Validator>> = const { RefCell::new(Vec::new()) };
    static CLASS_VALIDATORS: RefCell<Vec<(TypeId, ClassValidator)>> = const { RefCell::new(Vec::new()) };
}

/// A class's own validation (WinForms' `OnValidating` override, as a
/// masked or number edit checks its text): `f` runs for every control of
/// class `T` before the validators and `OnValidating`.  Registered per
/// class (a module's `register_classes`, under the feature that needs it),
/// so no control class carries a hook it does not use.
pub fn set_class_validator<T: Control>(f: fn(&mut T, &mut App, &mut ValidatingArgs)) {
    install();
    let erased: ClassValidator = Rc::new(
        move |c: &mut dyn Component, app: &mut App, a: &mut ValidatingArgs| {
            if let Some(t) = c.as_any_mut().downcast_mut::<T>() {
                f(t, app, a);
            }
        },
    );
    CLASS_VALIDATORS.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|(t, _)| *t != TypeId::of::<T>());
        v.push((TypeId::of::<T>(), erased));
    });
}

fn class_validator(c: &dyn Component) -> Option<ClassValidator> {
    let t = c.as_any().type_id();
    CLASS_VALIDATORS.with(|v| {
        v.borrow()
            .iter()
            .find(|(x, _)| *x == t)
            .map(|(_, f)| f.clone())
    })
}

/// Installs the extension properties (`CausesValidation`, `OnValidating`,
/// `OnValidated`, `AccessibleName`/`Description`/`Role`, `AutoValidate`)
/// and focus-change validation.  Idempotent.
pub fn install() {
    crate::controls::CONTROL_EXT.install(&CONTROL_PROPS);
    let _ = crate::controls::FOCUS_VALIDATION.set(validate_focus_change);
    crate::event::register_args_type::<ValidatingArgs>("ccl::ctlext::ValidatingArgs");
    crate::event::register_args_type::<crate::layout::services::ConfigurationArgs>(
        "ccl::layout::services::ConfigurationArgs",
    );
}

/// Whether [`install`] ran.
pub fn installed() -> bool {
    crate::controls::CONTROL_EXT.installed()
}

/// Adds a [`Validator`] (once).
pub fn add_validator(v: Validator) {
    install();
    VALIDATORS.with(|vs| {
        let mut vs = vs.borrow_mut();
        if !vs.iter().any(|x| std::ptr::fn_addr_eq(*x, v)) {
            vs.push(v);
        }
    });
}

impl ControlBase {
    /// The control's extension properties (`None`: all defaults).
    pub fn ext_props(&self) -> Option<&ControlExt> {
        self.ext.get::<ControlExt>()
    }
    /// The control's extension properties, made (and installed) if needed.
    pub fn ext_props_mut(&mut self) -> &mut ControlExt {
        install();
        self.ext
            .get_or_create::<ControlExt>()
            .expect("ctlext is installed")
    }
    /// `CausesValidation` (default `true`).
    pub fn causes_validation(&self) -> bool {
        self.ext_props().is_none_or(|e| e.causes_validation)
    }
    pub fn set_causes_validation(&mut self, v: bool) {
        self.ext_props_mut().causes_validation = v;
    }
    /// `OnValidating`, to add handlers to.
    pub fn on_validating(&mut self) -> &mut Event<ValidatingArgs> {
        &mut self.ext_props_mut().on_validating
    }
    /// `OnValidated`, to add handlers to.
    pub fn on_validated(&mut self) -> &mut Event<()> {
        &mut self.ext_props_mut().on_validated
    }
    /// `AccessibleName` as set (see [`crate::access::accessible_info`] for
    /// the name screen readers get).
    pub fn accessible_name(&self) -> &str {
        self.ext_props().map_or("", |e| e.accessible_name.as_str())
    }
    pub fn set_accessible_name(&mut self, v: impl Into<String>) {
        self.ext_props_mut().accessible_name = v.into();
    }
    pub fn accessible_description(&self) -> &str {
        self.ext_props()
            .map_or("", |e| e.accessible_description.as_str())
    }
    pub fn set_accessible_description(&mut self, v: impl Into<String>) {
        self.ext_props_mut().accessible_description = v.into();
    }
    pub fn accessible_role(&self) -> AccessibleRole {
        self.ext_props()
            .map_or(AccessibleRole::Default, |e| e.accessible_role)
    }
    pub fn set_accessible_role(&mut self, v: AccessibleRole) {
        self.ext_props_mut().accessible_role = v;
    }
}

impl ControlBase {
    /// `StyleName` (W2-S): empty unless set.
    pub fn style_name(&self) -> &str {
        self.ext_props().map_or("", |e| e.style_name.as_str())
    }
    /// Sets `StyleName`; the control repaints with that style.
    pub fn set_style_name(&mut self, v: impl Into<String>) {
        self.ext_props_mut().style_name = v.into();
        crate::styles::StyleManager::per_control_used();
        self.invalidate();
    }
    /// `StyleElements` (W2-S; default: all).
    pub fn style_elements(&self) -> crate::styles::StyleElements {
        self.ext_props()
            .map_or_else(crate::styles::all_elements, |e| e.style_elements)
    }
    pub fn set_style_elements(&mut self, v: crate::styles::StyleElements) {
        self.ext_props_mut().style_elements = v;
        crate::styles::StyleManager::per_control_used();
        self.invalidate();
    }
}

impl ControlBase {
    /// `AutoValidate` as set (`avInherit` by default; see
    /// [`auto_validate_of`] for the one that applies).
    pub fn auto_validate(&self) -> AutoValidate {
        self.ext_props()
            .map_or(AutoValidate::Inherit, |e| e.auto_validate)
    }
    pub fn set_auto_validate(&mut self, v: AutoValidate) {
        self.ext_props_mut().auto_validate = v;
    }
}

/// Fires one of [`ControlExt`]'s events with `sender` as the sender.
pub(crate) fn fire_ext<A: 'static>(
    app: &mut App,
    sender: &mut dyn Component,
    field: fn(&mut ControlExt) -> &mut Event<A>,
    args: &mut A,
) {
    let Some(ext) = sender
        .as_control_mut()
        .and_then(|c| c.ctl_mut().ext.get_mut::<ControlExt>())
    else {
        return;
    };
    let taken = std::mem::take(field(ext));
    if taken.is_assigned() {
        taken.fire(app, sender, args);
    }
    if let Some(ext) = sender
        .as_control_mut()
        .and_then(|c| c.ctl_mut().ext.get_mut::<ControlExt>())
    {
        field(ext).restore(taken);
    }
}

/// Validates control `id`: its class's validation, the validators, then
/// `OnValidating`, and `OnValidated` when nothing canceled.  Whether it
/// passed, and why not.  A control that is busy (its own handler is
/// running) passes.
pub fn validate_control(app: &mut App, id: ComponentId) -> (bool, String) {
    if !app.exists(id) {
        return (true, String::new());
    }
    let mut args = ValidatingArgs::default();
    let r = app.with_taken(id, |app, c| {
        if let Some(f) = class_validator(c) {
            f(c, app, &mut args);
        }
    });
    if r.is_none() {
        return (true, String::new());
    }
    for v in VALIDATORS.with(|vs| vs.borrow().clone()) {
        v(app, id, &mut args);
    }
    app.with_taken(id, |app, c| {
        fire_ext(app, c, |e| &mut e.on_validating, &mut args);
        if !args.cancel {
            fire_ext(app, c, |e| &mut e.on_validated, &mut ());
        }
    });
    for h in RESULT_HOOKS.with(|hs| hs.borrow().clone()) {
        h(app, id, !args.cancel, &args.message);
    }
    (!args.cancel, args.message)
}

/// Told the outcome of every validation ([`add_result_hook`]): the
/// control, whether it passed, and the message (`ErrorIndicator` and
/// `ValidationSummaryList` follow validation through one).
pub type ResultHook = fn(&mut App, ComponentId, bool, &str);

thread_local! {
    static RESULT_HOOKS: RefCell<Vec<ResultHook>> = const { RefCell::new(Vec::new()) };
}

/// Adds a [`ResultHook`] (once).
pub fn add_result_hook(h: ResultHook) {
    install();
    RESULT_HOOKS.with(|hs| {
        let mut hs = hs.borrow_mut();
        if !hs.iter().any(|x| std::ptr::fn_addr_eq(*x, h)) {
            hs.push(h);
        }
    });
}

/// The `AutoValidate` that applies when control `id` loses focus: the
/// first one set on its containers (parents up to the outermost form),
/// else `avEnablePreventFocusChange`.
pub fn auto_validate_of(app: &App, id: ComponentId) -> AutoValidate {
    let mut cur = app.control(id).and_then(|c| c.ctl().parent());
    for _ in 0..crate::app::MAX_PARENT_DEPTH {
        let Some(c) = cur.and_then(|i| app.control(i)) else {
            break;
        };
        match c.ctl().auto_validate() {
            AutoValidate::Inherit => {}
            v => return v,
        }
        cur = c.ctl().parent();
    }
    AutoValidate::EnablePreventFocusChange
}

/// The focus-change hook (`controls::FOCUS_VALIDATION`): whether focus may
/// leave `old` for `new`.
fn validate_focus_change(app: &mut App, old: ComponentId, new: Option<ComponentId>) -> bool {
    if let Some(n) = new
        && app.control(n).is_some_and(|c| !c.ctl().causes_validation())
    {
        return true;
    }
    if !app
        .control(old)
        .is_some_and(|c| c.ctl().visible() && c.ctl().enabled())
    {
        return true;
    }
    let mode = auto_validate_of(app, old);
    if mode == AutoValidate::Disable {
        return true;
    }
    let (ok, _) = validate_control(app, old);
    ok || mode == AutoValidate::EnableAllowFocusChange
}

impl App {
    /// `Validate` (WinForms `ContainerControl.Validate`): validates the
    /// active control of `form`; whether it passed.
    pub fn validate(&mut self, form: impl Into<ComponentId>) -> bool {
        let form = form.into();
        // The focused control only when it is on this form (not another
        // window's, as WinForms validates the container's own).
        let active = self
            .form(form)
            .and_then(|f| f.form().active_control())
            .or_else(|| {
                self.focused()
                    .filter(|&f| self.parent_form(f) == Some(form))
            });
        match active {
            Some(a) => validate_control(self, a).0,
            None => true,
        }
    }

    /// `ValidateChildren`: validates every enabled, visible control inside
    /// `parent` (a form, frame or panel); whether all passed.  Each runs its
    /// `OnValidating` even after one failed, so every error shows.
    pub fn validate_children(&mut self, parent: impl Into<ComponentId>) -> bool {
        let mut ids = Vec::new();
        fn walk(app: &App, p: ComponentId, out: &mut Vec<ComponentId>) {
            let Some(c) = app.control(p) else { return };
            for k in c.ctl().children() {
                if let Some(kc) = app.control(*k)
                    && kc.ctl().visible()
                    && kc.ctl().enabled()
                {
                    out.push(*k);
                    walk(app, *k, out);
                }
            }
        }
        walk(self, parent.into(), &mut ids);
        let mut all = true;
        for id in ids {
            all &= validate_control(self, id).0;
        }
        all
    }

    /// `CausesValidation` of `id` (true when it has none or is unknown).
    pub fn causes_validation(&self, id: impl Into<ComponentId>) -> bool {
        self.control(id).is_none_or(|c| c.ctl().causes_validation())
    }
}

impl ControlBase {
    /// `BiDiMode` as set (`bdLeftToRight` by default; see
    /// `ccl::i18n::bidi_mode_of` for the one that applies).
    pub fn bidi_mode(&self) -> BiDiMode {
        self.ext_props()
            .map_or(BiDiMode::LeftToRight, |e| e.bidi_mode)
    }
    /// Sets `BiDiMode` (and clears `ParentBiDiMode`); `ccl::i18n::apply_bidi`
    /// mirrors the form for it.
    pub fn set_bidi_mode(&mut self, v: BiDiMode) {
        let e = self.ext_props_mut();
        e.bidi_mode = v;
        e.parent_bidi_mode = false;
    }
    /// `ParentBiDiMode` (default `true`).
    pub fn parent_bidi_mode(&self) -> bool {
        self.ext_props().is_none_or(|e| e.parent_bidi_mode)
    }
    pub fn set_parent_bidi_mode(&mut self, v: bool) {
        self.ext_props_mut().parent_bidi_mode = v;
    }
}

impl ControlBase {
    /// `Layout` as set (`lyNone` by default).
    pub fn layout(&self) -> crate::layout::protocol::Layout {
        self.ext_props()
            .map_or(crate::layout::protocol::Layout::None, |e| e.layout)
    }
    /// The container's layout strategy object, if one is installed.
    pub fn layout_strategy(&self) -> Option<Rc<dyn crate::layout::protocol::LayoutStrategy>> {
        self.ext_props().and_then(|e| e.strategy.clone())
    }
    /// Installs (or, with `None`, removes) the container's layout strategy;
    /// its children are arranged again.  Phase 0 has no concrete strategy:
    /// this is how tests and the next phases install one.
    pub fn set_layout_strategy(
        &mut self,
        v: Option<Rc<dyn crate::layout::protocol::LayoutStrategy>>,
    ) {
        if v.is_none() && self.ext_props().is_none_or(|e| e.strategy.is_none()) {
            return;
        }
        let e = self.ext_props_mut();
        e.strategy = v;
        e.layout_sig = 0;
        self.mark_dirty(crate::controls::Dirty::LAYOUT);
    }
    /// `DesignDensity` as set (`dd96` by default).
    pub fn design_density(&self) -> crate::layout::protocol::DesignDensity {
        self.ext_props()
            .map_or(crate::layout::protocol::DesignDensity::Dd96, |e| {
                e.design_density
            })
    }
    pub fn set_design_density(&mut self, v: crate::layout::protocol::DesignDensity) {
        if v != self.design_density() {
            self.ext_props_mut().design_density = v;
        }
    }
}
