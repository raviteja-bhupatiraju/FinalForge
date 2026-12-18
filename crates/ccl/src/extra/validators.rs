//! `Validators`: declarative validation of control properties.
//!
//! A `Validators` component owns a list of validator components, each of
//! which reads one property of one control *by name* (`PropertyToValidate`)
//! and checks it.  JVCL reads the property through RTTI and `Variant`; CCL
//! reads it through [`crate::reflect::Reflect`] and compares [`Value`]s.
//!
//! Because the registry stores `dyn Component`, each validator type registers
//! a *caster* so that `Validators` can reach the [`Validator`] trait; custom
//! validator types call [`Validators::register_type`].

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Operation};
use crate::event::Event;
use crate::reflect::{Value, compare_values};
use crate::strings::Strings;

crate::ccl_enum! {
    pub enum CompareOperator {
        LessThan => "vcoLessThan",
        LessOrEqual => "vcoLessOrEqual",
        Equal => "vcoEqual",
        GreaterOrEqual => "vcoGreaterOrEqual",
        GreaterThan => "vcoGreaterThan",
        NotEqual => "vcoNotEqual",
    }
}

impl CompareOperator {
    /// Compares `a` with `b`.  Text that parses as a number on both sides
    /// (an edit's `Text` against `ValueToCompare = '10'`) compares
    /// numerically, so `'9' < '10'`.
    pub fn test(self, a: &Value, b: &Value) -> bool {
        use std::cmp::Ordering::*;
        fn numeric(v: &Value) -> Option<Value> {
            match v {
                Value::Int(_) | Value::Float(_) => Some(v.clone()),
                Value::Str(s) => {
                    Some(parse_scalar(s)).filter(|n| matches!(n, Value::Int(_) | Value::Float(_)))
                }
                _ => None,
            }
        }
        let ordering = match (numeric(a), numeric(b)) {
            (Some(x), Some(y)) => compare_values(&x, &y),
            _ => compare_values(a, b),
        };
        match ordering {
            Some(o) => match self {
                CompareOperator::LessThan => o == Less,
                CompareOperator::LessOrEqual => o != Greater,
                CompareOperator::Equal => o == Equal,
                CompareOperator::GreaterOrEqual => o != Less,
                CompareOperator::GreaterThan => o == Greater,
                CompareOperator::NotEqual => o != Equal,
            },
            None => self == CompareOperator::NotEqual,
        }
    }
}

/// The fields shared by every validator (`TBaseValidator`).
#[derive(Debug)]
pub struct ValidatorBase {
    pub(crate) base: ComponentBase,
    pub(crate) control_to_validate: Option<ComponentId>,
    pub(crate) property_to_validate: String,
    pub(crate) error_control: Option<ComponentId>,
    pub(crate) error_message: String,
    pub(crate) group_name: String,
    pub(crate) enabled: bool,
    pub(crate) valid: bool,
    pub(crate) owner_list: Option<ComponentId>,
    pub on_validate_failed: Event<()>,
}

impl Default for ValidatorBase {
    fn default() -> Self {
        ValidatorBase {
            base: ComponentBase::default(),
            control_to_validate: None,
            property_to_validate: "Text".into(),
            error_control: None,
            error_message: String::new(),
            group_name: String::new(),
            enabled: true,
            valid: true,
            owner_list: None,
            on_validate_failed: Event::new(),
        }
    }
}

impl ValidatorBase {
    crate::property! {
        /// `ControlToValidate`: the control whose property is checked.
        control_to_validate, set_control_to_validate: Option<ComponentId>;
        /// `PropertyToValidate`: the property of that control (default `Text`).
        property_to_validate, set_property_to_validate: String;
        /// `ErrorControl`: the control marked on failure (default: `ControlToValidate`).
        error_control, set_error_control: Option<ComponentId>;
        /// `ErrorMessage`: the message reported when validation fails.
        error_message, set_error_message: String;
        /// `GroupName`: validators run together by `Validate(group)`.
        group_name, set_group_name: String;
        /// `Enabled`: take part in validation.
        enabled, set_enabled: bool;
        /// `Valid`: the result of the last validation.
        valid, set_valid: bool;
    }

    pub fn notification(&mut self, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            if self.control_to_validate == Some(component) {
                self.control_to_validate = None;
            }
            if self.error_control == Some(component) {
                self.error_control = None;
            }
            if self.owner_list == Some(component) {
                self.owner_list = None;
            }
        }
    }
}

crate::published! {
    impl ValidatorBase {
        @base base;
        ControlToValidate: Ref (control_to_validate, set_control_to_validate);
        PropertyToValidate: Str (property_to_validate, set_property_to_validate);
        ErrorControl: Ref (error_control, set_error_control);
        ErrorMessage: Str (error_message, set_error_message);
        GroupName: Str (group_name, set_group_name);
        Enabled: Bool (enabled, set_enabled);
        #[nostore] Valid: Bool (valid, set_valid);
        OnValidateFailed: Event (on_validate_failed);
    }
}

/// Reads `PropertyToValidate` of `ControlToValidate`.
pub fn read_value(app: &App, control: Option<ComponentId>, property: &str) -> Value {
    control
        .and_then(|c| app.get_dyn(c))
        .and_then(|c| c.get_path(property))
        .unwrap_or(Value::Nil)
}

/// `TBaseValidator`'s virtual interface.
pub trait Validator: Component {
    fn vbase(&self) -> &ValidatorBase;
    fn vbase_mut(&mut self) -> &mut ValidatorBase;
    /// The value under test (`Value`).
    fn value(&self, app: &App) -> Value {
        read_value(
            app,
            self.vbase().control_to_validate,
            &self.vbase().property_to_validate,
        )
    }
    /// `Validate`: computes `valid`.  Override [`Validator::check`] for
    /// value-only rules.
    fn validate(&mut self, app: &mut App) -> bool {
        let v = self.value(app);
        let ok = self.check(app, &v);
        self.vbase_mut().valid = ok;
        if !ok {
            crate::fire!(self.vbase_mut().on_validate_failed, app, self, &mut ());
        }
        ok
    }
    fn check(&mut self, _app: &mut App, _value: &Value) -> bool {
        true
    }
}

impl dyn Validator {
    pub fn id(&self) -> ComponentId {
        self.base().id()
    }
}

/// A function that upcasts a component to a validator, if it is one.
pub type ValidatorCaster = fn(&mut dyn Component) -> Option<&mut dyn Validator>;

fn caster<T: Validator>(c: &mut dyn Component) -> Option<&mut dyn Validator> {
    c.as_any_mut()
        .downcast_mut::<T>()
        .map(|t| t as &mut dyn Validator)
}

/// Forwards the `TBaseValidator` properties of [`ValidatorBase`] to a
/// validator type (`v.set_error_message(..)`).
macro_rules! validator_base_accessors {
    ($ty:ident) => {
        impl $ty {
            /// `ControlToValidate`: the control whose property is checked.
            pub fn control_to_validate(&self) -> Option<ComponentId> {
                self.v.control_to_validate()
            }
            /// `ControlToValidate`: the control whose property is checked.
            pub fn set_control_to_validate(&mut self, v: Option<ComponentId>) {
                self.v.set_control_to_validate(v)
            }
            /// `PropertyToValidate`: the property of that control (default `Text`).
            pub fn property_to_validate(&self) -> &str {
                self.v.property_to_validate()
            }
            /// `PropertyToValidate`: the property of that control (default `Text`).
            pub fn set_property_to_validate(&mut self, v: impl Into<String>) {
                self.v.set_property_to_validate(v)
            }
            /// `ErrorControl`: the control marked on failure (default: `ControlToValidate`).
            pub fn error_control(&self) -> Option<ComponentId> {
                self.v.error_control()
            }
            /// `ErrorControl`: the control marked on failure (default: `ControlToValidate`).
            pub fn set_error_control(&mut self, v: Option<ComponentId>) {
                self.v.set_error_control(v)
            }
            /// `ErrorMessage`: the message reported when validation fails.
            pub fn error_message(&self) -> &str {
                self.v.error_message()
            }
            /// `ErrorMessage`: the message reported when validation fails.
            pub fn set_error_message(&mut self, v: impl Into<String>) {
                self.v.set_error_message(v)
            }
            /// `GroupName`: validators run together by `Validate(group)`.
            pub fn group_name(&self) -> &str {
                self.v.group_name()
            }
            /// `GroupName`: validators run together by `Validate(group)`.
            pub fn set_group_name(&mut self, v: impl Into<String>) {
                self.v.set_group_name(v)
            }
            /// `Enabled`: take part in validation.
            pub fn enabled(&self) -> bool {
                self.v.enabled()
            }
            /// `Enabled`: take part in validation.
            pub fn set_enabled(&mut self, v: bool) {
                self.v.set_enabled(v)
            }
            /// `Valid`: the result of the last validation.
            pub fn valid(&self) -> bool {
                self.v.valid()
            }
            /// `Valid`: the result of the last validation.
            pub fn set_valid(&mut self, v: bool) {
                self.v.set_valid(v)
            }
        }
    };
}

macro_rules! validator_component {
    ($ty:ident, $cls:literal) => {
        validator_base_accessors!($ty);
        crate::impl_component!($ty, class = $cls, base = v.base);
        impl Component for $ty {
            fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
                self.v.notification(component, op);
            }
            fn set_parent_component(&mut self, _app: &mut App, parent: Option<ComponentId>) {
                self.v.owner_list = parent;
            }
            fn parent_component(&self) -> Option<ComponentId> {
                self.v.owner_list
            }
        }
    };
}

/// `RequiredFieldValidator`.
#[derive(Debug, Default)]
pub struct RequiredFieldValidator {
    pub(crate) v: ValidatorBase,
    pub(crate) allow_blank: bool,
}
validator_component!(RequiredFieldValidator, "RequiredFieldValidator");
impl RequiredFieldValidator {
    crate::property! {
        /// `AllowBlank`: whitespace-only text counts as filled in.
        allow_blank, set_allow_blank: bool;
    }
}
impl Validator for RequiredFieldValidator {
    fn vbase(&self) -> &ValidatorBase {
        &self.v
    }
    fn vbase_mut(&mut self) -> &mut ValidatorBase {
        &mut self.v
    }
    fn check(&mut self, _app: &mut App, value: &Value) -> bool {
        let text = value.to_text();
        if self.allow_blank {
            !text.is_empty()
        } else {
            !text.trim().is_empty()
        }
    }
}
crate::published! {
    impl RequiredFieldValidator {
        @base v;
        AllowBlank: Bool (allow_blank, set_allow_blank);
    }
}

/// `CompareValidator`.
#[derive(Debug)]
pub struct CompareValidator {
    pub(crate) v: ValidatorBase,
    pub(crate) value_to_compare: Value,
    pub(crate) operator: CompareOperator,
}
impl Default for CompareValidator {
    fn default() -> Self {
        CompareValidator {
            v: ValidatorBase::default(),
            value_to_compare: Value::Nil,
            operator: CompareOperator::Equal,
        }
    }
}
validator_component!(CompareValidator, "CompareValidator");
impl CompareValidator {
    crate::property! {
        /// `ValueToCompare`: the constant the value is compared with.
        value_to_compare, set_value_to_compare: Value;
        /// `Operator`: the comparison that must hold.
        operator, set_operator: CompareOperator;
    }
}
impl Validator for CompareValidator {
    fn vbase(&self) -> &ValidatorBase {
        &self.v
    }
    fn vbase_mut(&mut self) -> &mut ValidatorBase {
        &mut self.v
    }
    fn check(&mut self, _app: &mut App, value: &Value) -> bool {
        self.operator.test(value, &self.value_to_compare)
    }
}
crate::published! {
    impl CompareValidator {
        @base v;
        ValueToCompare: Str { get(s) s.value_to_compare.to_text(); set(s, v) s.value_to_compare = parse_scalar(&v); }
        Operator: Ident (operator, set_operator);
    }
}

/// `RangeValidator`.
#[derive(Debug)]
pub struct RangeValidator {
    pub(crate) v: ValidatorBase,
    pub(crate) minimum_value: Value,
    pub(crate) maximum_value: Value,
}
impl Default for RangeValidator {
    fn default() -> Self {
        RangeValidator {
            v: ValidatorBase::default(),
            minimum_value: Value::Nil,
            maximum_value: Value::Nil,
        }
    }
}
validator_component!(RangeValidator, "RangeValidator");
impl RangeValidator {
    crate::property! {
        /// `MinimumValue`: the lowest allowed value (`Nil`: no lower bound).
        minimum_value, set_minimum_value: Value;
        /// `MaximumValue`: the highest allowed value (`Nil`: no upper bound).
        maximum_value, set_maximum_value: Value;
    }
}
impl Validator for RangeValidator {
    fn vbase(&self) -> &ValidatorBase {
        &self.v
    }
    fn vbase_mut(&mut self) -> &mut ValidatorBase {
        &mut self.v
    }
    fn check(&mut self, _app: &mut App, value: &Value) -> bool {
        let lo = self.minimum_value.is_nil()
            || CompareOperator::GreaterOrEqual.test(value, &self.minimum_value);
        let hi = self.maximum_value.is_nil()
            || CompareOperator::LessOrEqual.test(value, &self.maximum_value);
        lo && hi
    }
}
crate::published! {
    impl RangeValidator {
        @base v;
        MinimumValue: Str { get(s) s.minimum_value.to_text(); set(s, v) s.minimum_value = parse_scalar(&v); }
        MaximumValue: Str { get(s) s.maximum_value.to_text(); set(s, v) s.maximum_value = parse_scalar(&v); }
    }
}

/// Parses text into the most specific scalar value.
pub fn parse_scalar(s: &str) -> Value {
    if s.is_empty() {
        return Value::Nil;
    }
    if let Ok(i) = s.trim().parse::<i64>() {
        return Value::Int(i);
    }
    if let Ok(f) = s.trim().parse::<f64>() {
        return Value::Float(f);
    }
    Value::Str(s.to_string())
}

/// `ControlsCompareValidator`: compares two controls' properties.
#[derive(Debug)]
pub struct ControlsCompareValidator {
    pub(crate) v: ValidatorBase,
    pub(crate) compare_to_control: Option<ComponentId>,
    pub(crate) compare_to_property: String,
    pub(crate) operator: CompareOperator,
    pub(crate) allow_null: bool,
}
impl Default for ControlsCompareValidator {
    fn default() -> Self {
        ControlsCompareValidator {
            v: ValidatorBase::default(),
            compare_to_control: None,
            compare_to_property: "Text".into(),
            operator: CompareOperator::Equal,
            allow_null: true,
        }
    }
}
validator_base_accessors!(ControlsCompareValidator);
crate::impl_component!(
    ControlsCompareValidator,
    class = "ControlsCompareValidator",
    base = v.base
);
impl ControlsCompareValidator {
    crate::property! {
        /// `CompareToControl`: the control the value is compared with.
        compare_to_control, set_compare_to_control: Option<ComponentId>;
        /// `CompareToProperty`: the property of that control (default `Text`).
        compare_to_property, set_compare_to_property: String;
        /// `Operator`: the comparison that must hold.
        operator, set_operator: CompareOperator;
        /// `AllowNull`: pass when either value is empty.
        allow_null, set_allow_null: bool;
    }
}
impl Component for ControlsCompareValidator {
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        self.v.notification(component, op);
        if op == Operation::Remove && self.compare_to_control == Some(component) {
            self.compare_to_control = None;
        }
    }
    fn set_parent_component(&mut self, _app: &mut App, parent: Option<ComponentId>) {
        self.v.owner_list = parent;
    }
    fn parent_component(&self) -> Option<ComponentId> {
        self.v.owner_list
    }
}
impl Validator for ControlsCompareValidator {
    fn vbase(&self) -> &ValidatorBase {
        &self.v
    }
    fn vbase_mut(&mut self) -> &mut ValidatorBase {
        &mut self.v
    }
    fn check(&mut self, app: &mut App, value: &Value) -> bool {
        let other = read_value(app, self.compare_to_control, &self.compare_to_property);
        let is_null = |v: &Value| v.is_nil() || matches!(v, Value::Str(s) if s.is_empty());
        if is_null(value) || is_null(&other) {
            return self.allow_null;
        }
        self.operator.test(value, &other)
    }
}
crate::published! {
    impl ControlsCompareValidator {
        @base v;
        CompareToControl: Ref (compare_to_control, set_compare_to_control);
        CompareToProperty: Str (compare_to_property, set_compare_to_property);
        Operator: Ident (operator, set_operator);
        AllowNull: Bool (allow_null, set_allow_null);
    }
}

/// `Masks.MatchesMask`: `*` (any run), `?` (any character) and `[set]`
/// (`[a-z]`, `[!0-9]`), case-insensitive, as JVCL's regular expression
/// validator uses it.
pub fn matches_mask(text: &str, mask: &str) -> bool {
    fn lower(c: char) -> char {
        c.to_lowercase().next().unwrap_or(c)
    }
    fn set_match(set: &[char], c: char) -> bool {
        let (negate, set) = match set.first() {
            Some('!') => (true, &set[1..]),
            _ => (false, set),
        };
        let c = lower(c);
        let mut i = 0;
        let mut hit = false;
        while i < set.len() {
            if i + 2 < set.len() && set[i + 1] == '-' {
                if (lower(set[i])..=lower(set[i + 2])).contains(&c) {
                    hit = true;
                }
                i += 3;
            } else {
                if lower(set[i]) == c {
                    hit = true;
                }
                i += 1;
            }
        }
        hit != negate
    }
    enum Tok<'a> {
        Star,
        Any,
        Set(&'a [char]),
        Lit(char),
    }
    let t: Vec<char> = text.chars().collect();
    let m: Vec<char> = mask.chars().collect();
    // Tokenize, collapsing runs of `*`.
    let mut toks = Vec::new();
    let mut i = 0;
    while i < m.len() {
        match m[i] {
            '*' => {
                if !matches!(toks.last(), Some(Tok::Star)) {
                    toks.push(Tok::Star);
                }
                i += 1;
            }
            '?' => {
                toks.push(Tok::Any);
                i += 1;
            }
            '[' => match m[i..].iter().position(|c| *c == ']') {
                Some(end) => {
                    toks.push(Tok::Set(&m[i + 1..i + end]));
                    i += end + 1;
                }
                None => {
                    toks.push(Tok::Lit('['));
                    i += 1;
                }
            },
            c => {
                toks.push(Tok::Lit(lower(c)));
                i += 1;
            }
        }
    }
    let one = |tok: &Tok, c: char| match tok {
        Tok::Any => true,
        Tok::Set(set) => set_match(set, c),
        Tok::Lit(l) => lower(c) == *l,
        Tok::Star => false,
    };
    // Greedy two-pointer match: on a mismatch, let the last `*` swallow one
    // more character and retry from there.  O(text * mask) at worst.
    let (mut ti, mut mi) = (0, 0);
    let mut star: Option<(usize, usize)> = None; // (mask after the star, text position)
    while ti < t.len() {
        if mi < toks.len() && matches!(toks[mi], Tok::Star) {
            mi += 1;
            star = Some((mi, ti));
        } else if mi < toks.len() && one(&toks[mi], t[ti]) {
            mi += 1;
            ti += 1;
        } else if let Some((sm, st)) = star {
            mi = sm;
            ti = st + 1;
            star = Some((sm, st + 1));
        } else {
            return false;
        }
    }
    toks[mi..].iter().all(|tok| matches!(tok, Tok::Star))
}

/// `RegularExpressionValidator`: the value must equal
/// `ValidationExpression` or match it as a mask (`*`, `?`, `[a-z]`) – the
/// same rule as JVCL, which uses `MatchesMask` despite the name.
#[derive(Debug, Default)]
pub struct RegularExpressionValidator {
    pub(crate) v: ValidatorBase,
    pub(crate) validation_expression: String,
}
validator_component!(RegularExpressionValidator, "RegularExpressionValidator");
impl RegularExpressionValidator {
    crate::property! {
        /// `ValidationExpression`: the mask (`*`, `?`, `[a-z]`) the value must match.
        validation_expression, set_validation_expression: String;
    }
}
impl Validator for RegularExpressionValidator {
    fn vbase(&self) -> &ValidatorBase {
        &self.v
    }
    fn vbase_mut(&mut self) -> &mut ValidatorBase {
        &mut self.v
    }
    fn check(&mut self, _app: &mut App, value: &Value) -> bool {
        let text = value.to_text();
        text == self.validation_expression || matches_mask(&text, &self.validation_expression)
    }
}
crate::published! {
    impl RegularExpressionValidator {
        @base v;
        ValidationExpression: Str (validation_expression, set_validation_expression);
    }
}

#[derive(Clone, Debug)]
pub struct CustomValidateArgs {
    pub value: Value,
    pub valid: bool,
}

/// `CustomValidator`: the rule is an event handler.
#[derive(Debug, Default)]
pub struct CustomValidator {
    pub(crate) v: ValidatorBase,
    pub on_validate: Event<CustomValidateArgs>,
}
validator_component!(CustomValidator, "CustomValidator");
impl Validator for CustomValidator {
    fn vbase(&self) -> &ValidatorBase {
        &self.v
    }
    fn vbase_mut(&mut self) -> &mut ValidatorBase {
        &mut self.v
    }
    fn check(&mut self, app: &mut App, value: &Value) -> bool {
        let mut args = CustomValidateArgs {
            value: value.clone(),
            valid: true,
        };
        crate::fire!(self.on_validate, app, self, &mut args);
        args.valid
    }
}
crate::published! {
    impl CustomValidator {
        @base v;
        OnValidate: Event (on_validate);
    }
}

#[derive(Clone, Debug)]
pub struct ValidateFailArgs {
    pub validator: ComponentId,
    /// Set to `false` to stop after this failure.
    pub continue_: bool,
}

/// `Validators`: the list.  Validators nest under it in `.rfm` files.
pub struct Validators {
    pub(crate) base: ComponentBase,
    items: Vec<ComponentId>,
    casters: Vec<ValidatorCaster>,
    pub(crate) validation_summary: Option<ComponentId>,
    /// A `ErrorIndicator` that marks the controls that failed.
    pub(crate) error_indicator: Option<ComponentId>,
    pub on_validate_failed: Event<ValidateFailArgs>,
}

impl std::fmt::Debug for Validators {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Validators({} items)", self.items.len())
    }
}

impl Default for Validators {
    fn default() -> Self {
        Validators {
            base: ComponentBase::default(),
            items: Vec::new(),
            casters: vec![
                caster::<RequiredFieldValidator>,
                caster::<CompareValidator>,
                caster::<RangeValidator>,
                caster::<ControlsCompareValidator>,
                caster::<CustomValidator>,
                caster::<RegularExpressionValidator>,
            ],
            validation_summary: None,
            error_indicator: None,
            on_validate_failed: Event::new(),
        }
    }
}

impl Validators {
    crate::property! {
        /// `ValidationSummary`: collects the messages of failed validators.
        validation_summary, set_validation_summary: Option<ComponentId>;
        /// `ErrorIndicator`: marks the controls that failed.
        error_indicator, set_error_indicator: Option<ComponentId>;
    }
    /// Makes a custom validator type visible to `validate`.
    pub fn register_type<T: Validator>(&mut self) {
        self.casters.push(caster::<T>);
    }
    pub fn items(&self) -> &[ComponentId] {
        &self.items
    }
    pub fn count(&self) -> usize {
        self.items.len()
    }
    /// `Insert`: adds a validator component (created with this list's owner).
    pub fn insert(&mut self, app: &mut App, validator: ComponentId) {
        if !self.items.contains(&validator) {
            self.items.push(validator);
            let me = self.base.id();
            app.with_taken(validator, |app, c| c.set_parent_component(app, Some(me)));
        }
    }
    pub fn remove(&mut self, validator: ComponentId) {
        self.items.retain(|v| *v != validator);
    }
    pub fn exchange(&mut self, a: usize, b: usize) {
        if a < self.items.len() && b < self.items.len() {
            self.items.swap(a, b);
        }
    }

    /// `Validate`: runs every enabled validator (optionally only those in
    /// `group`), collecting messages into the summary.  Returns `true` when
    /// all passed.
    pub fn validate(&mut self, app: &mut App, group: Option<&str>) -> bool {
        let mut all_ok = true;
        // Controls looked at, and the ones that failed (for the indicator).
        let mut checked: Vec<ComponentId> = Vec::new();
        let mut failed: Vec<(ComponentId, String)> = Vec::new();
        if let Some(sum) = self.validation_summary
            && let Some(s) = app.get_mut::<ValidationSummary>(sum)
        {
            s.begin_update();
            s.clear();
        }
        for id in self.items.clone() {
            let outcome: Option<(bool, String, Option<ComponentId>)> = app
                .with_taken(id, |app, c| {
                    let mut found = None;
                    for cast in &self.casters {
                        if let Some(v) = cast(c) {
                            if !v.vbase().enabled
                                || group
                                    .is_some_and(|g| !v.vbase().group_name.eq_ignore_ascii_case(g))
                            {
                                found = Some((true, String::new(), None));
                                break;
                            }
                            let ok = v.validate(app);
                            found = Some((
                                ok,
                                v.vbase().error_message.clone(),
                                v.vbase()
                                    .error_control
                                    .or_else(|| v.vbase().control_to_validate),
                            ));
                            break;
                        }
                    }
                    found
                })
                .flatten();
            let Some((ok, message, control)) = outcome else {
                continue;
            };
            if let Some(c) = control
                && !checked.contains(&c)
            {
                checked.push(c);
            }
            if !ok {
                all_ok = false;
                if let (Some(c), false) = (control, message.is_empty()) {
                    failed.push((c, message.clone()));
                }
                if let Some(sum) = self.validation_summary
                    && let Some(s) = app.get_mut::<ValidationSummary>(sum)
                {
                    s.add_error(&message);
                }
                let mut args = ValidateFailArgs {
                    validator: id,
                    continue_: true,
                };
                crate::fire!(self.on_validate_failed, app, self, &mut args);
                if !args.continue_ {
                    break;
                }
            }
        }
        if let Some(sum) = self.validation_summary {
            app.with_taken_as::<ValidationSummary, _>(sum, |app, s| s.end_update(app));
        }
        // As in JVCL: errors on the failed controls, cleared on the others.
        if let Some(ei) = self.error_indicator {
            app.with_taken_as::<crate::extra::errorindicator::ErrorIndicator, _>(ei, |app, ind| {
                for (c, m) in &failed {
                    ind.set_error(app, *c, m);
                }
                for c in checked
                    .iter()
                    .filter(|c| !failed.iter().any(|(f, _)| f == *c))
                {
                    ind.set_error(app, *c, "");
                }
            });
        }
        all_ok
    }
}

crate::impl_component!(Validators, class = "Validators", base = base);

impl Component for Validators {
    fn loaded(&mut self, app: &mut App) {
        self.adopt_children(app);
    }
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            self.items.retain(|v| *v != component);
            if self.validation_summary == Some(component) {
                self.validation_summary = None;
            }
            if self.error_indicator == Some(component) {
                self.error_indicator = None;
            }
        }
    }
}

// Validators nested in an .rfm call set_parent_component on themselves; the
// list learns about them through this hook.
impl Validators {
    /// Picks up validators that nested under this list in an `.rfm`.
    pub fn adopt_children(&mut self, app: &App) {
        let me = self.base.id();
        for (id, c) in app.registry.iter() {
            if c.parent_component() == Some(me) && !self.items.contains(&id) {
                self.items.push(id);
            }
        }
    }
}

crate::published! {
    impl Validators {
        @base base;
        ValidationSummary: Ref (validation_summary, set_validation_summary);
        ErrorIndicator: Ref (error_indicator, set_error_indicator);
        OnValidateFailed: Event (on_validate_failed);
    }
}

/// `ValidationSummary`: collects error messages.
#[derive(Debug, Default)]
pub struct ValidationSummary {
    pub(crate) base: ComponentBase,
    summaries: Strings,
    update_count: u32,
    pending_change: bool,
    pub on_change: Event<()>,
}

impl ValidationSummary {
    pub fn summaries(&self) -> &Strings {
        &self.summaries
    }
    pub fn add_error(&mut self, message: &str) {
        if self.summaries.index_of(message).is_none() {
            self.summaries.add(message);
            self.pending_change = true;
        }
    }
    pub fn remove_error(&mut self, message: &str) {
        if let Some(i) = self.summaries.index_of(message) {
            self.summaries.delete(i);
            self.pending_change = true;
        }
    }
    pub fn clear(&mut self) {
        if !self.summaries.is_empty() {
            self.summaries.clear();
            self.pending_change = true;
        }
    }
    pub fn begin_update(&mut self) {
        self.update_count += 1;
    }
    pub fn end_update(&mut self, app: &mut App) {
        if self.update_count > 0 {
            self.update_count -= 1;
        }
        if self.update_count == 0 && self.pending_change {
            self.pending_change = false;
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
}

crate::impl_component!(ValidationSummary, class = "ValidationSummary", base = base);

impl Component for ValidationSummary {}

crate::published! {
    impl ValidationSummary {
        @base base;
        OnChange: Event (on_change);
    }
}

#[cfg(test)]
mod mask_tests {
    use super::matches_mask;

    #[test]
    fn validator_masks_match_case_insensitively_with_character_sets() {
        assert!(matches_mask("report.TXT", "*.txt"));
        assert!(matches_mask("A1", "[a-c]?"));
        assert!(!matches_mask("D1", "[a-c]?"));
        assert!(matches_mask("x9", "?[!a-z]"));
        assert!(!matches_mask("abc", "ab"));
        assert!(matches_mask("", "*"));
    }
}
