//! Change notification for plain Rust objects (`INotifyPropertyChanged`).

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::reflect::{Reflect, Value};

/// `PropertyChangedEventArgs`: the property that changed (empty: all of
/// them, `Reset`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PropertyChangedArgs {
    pub name: String,
}

type ChangeHandler = Rc<dyn Fn(&str)>;

#[derive(Default)]
struct NotifierInner {
    version: Cell<u64>,
    next_id: Cell<u64>,
    handlers: RefCell<Vec<(u64, ChangeHandler)>>,
    /// While non-zero ([`Notifier::hold`]), notifications are queued.
    held: Cell<u32>,
    queued: RefCell<Vec<String>>,
}

/// Notifications held back while their object was borrowed mutably,
/// raised by [`Deferred::fire`] once that borrow is gone (so handlers may
/// read the object).
pub(crate) struct Deferred {
    names: Vec<String>,
    handlers: Vec<ChangeHandler>,
}

impl Deferred {
    pub(crate) fn fire(self) {
        for n in &self.names {
            for h in &self.handlers {
                h(n);
            }
        }
    }
}

/// The `PropertyChanged` event of a view model: a field of the object
/// (made by [`observable!`](crate::observable)).  Setters call
/// [`Notifier::notify`]; bindings watch [`Notifier::version`];
/// [`Notifier::subscribe`] adds a handler.  Cloning an object gives the
/// clone a notifier of its own (no handlers).
#[derive(Default)]
pub struct Notifier {
    inner: NotifierInner,
}

impl Clone for Notifier {
    fn clone(&self) -> Self {
        Notifier::default()
    }
}

impl std::fmt::Debug for Notifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Notifier(v{})", self.inner.version.get())
    }
}

impl PartialEq for Notifier {
    /// Notifiers never make two objects different.
    fn eq(&self, _: &Notifier) -> bool {
        true
    }
}

/// Identifies a handler added with [`Notifier::subscribe`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Subscription(u64);

impl Notifier {
    /// `OnPropertyChanged(name)`: bumps the version and calls the handlers
    /// (which must not borrow the object mutably: it may be borrowed now).
    pub fn notify(&self, name: &str) {
        self.inner.version.set(self.inner.version.get() + 1);
        if self.inner.held.get() > 0 {
            let mut q = self.inner.queued.borrow_mut();
            if !q.iter().any(|n| n == name) {
                q.push(name.to_string());
            }
            return;
        }
        let handlers: Vec<ChangeHandler> = self
            .inner
            .handlers
            .borrow()
            .iter()
            .map(|(_, h)| h.clone())
            .collect();
        for h in handlers {
            h(name);
        }
    }
    /// Queues notifications until the matching [`Notifier::release`] (a
    /// write made while the object is borrowed mutably).
    pub(crate) fn hold(&self) {
        self.inner.held.set(self.inner.held.get() + 1);
    }
    /// Ends a [`Notifier::hold`]: the queued notifications, to
    /// [`Deferred::fire`] after the object's borrow is dropped.
    pub(crate) fn release(&self) -> Deferred {
        let held = self.inner.held.get().saturating_sub(1);
        self.inner.held.set(held);
        if held > 0 {
            return Deferred {
                names: Vec::new(),
                handlers: Vec::new(),
            };
        }
        let names = std::mem::take(&mut *self.inner.queued.borrow_mut());
        let handlers = if names.is_empty() {
            Vec::new()
        } else {
            self.inner
                .handlers
                .borrow()
                .iter()
                .map(|(_, h)| h.clone())
                .collect()
        };
        Deferred { names, handlers }
    }
    /// Raised once per change: what bindings compare.
    pub fn version(&self) -> u64 {
        self.inner.version.get()
    }
    /// `PropertyChanged += handler`.
    pub fn subscribe(&self, f: impl Fn(&str) + 'static) -> Subscription {
        let id = self.inner.next_id.get() + 1;
        self.inner.next_id.set(id);
        self.inner.handlers.borrow_mut().push((id, Rc::new(f)));
        Subscription(id)
    }
    /// `PropertyChanged -= handler`.
    pub fn unsubscribe(&self, s: Subscription) {
        self.inner
            .handlers
            .borrow_mut()
            .retain(|(id, _)| *id != s.0);
    }
}

/// An object bindings can watch: its properties by name ([`Reflect`],
/// usually through [`crate::published!`]) and a [`Notifier`] its setters
/// raise.  [`observable!`](crate::observable) writes all of it.
pub trait Observable: Reflect + Any {
    fn notifier(&self) -> &Notifier;
    /// `IDataErrorInfo` / `INotifyDataErrorInfo` for a value about to be
    /// written to `name` by a binding: `Err(message)` rejects it (the
    /// binding reports the error, the control keeps the text).
    fn validate_property(&self, _name: &str, _value: &Value) -> Result<(), String> {
        Ok(())
    }
}

/// A shared view model: `Rc<RefCell<T>>`, what a binding source holds.
pub type Shared<T> = Rc<RefCell<T>>;

/// `Rc::new(RefCell::new(v))`.
pub fn shared<T>(v: T) -> Shared<T> {
    Rc::new(RefCell::new(v))
}

/// Declares a view model: a struct whose setters raise `PropertyChanged`,
/// with its properties published (so bindings, `ObjectDataSet`, the
/// property grid and the C ABI reach them by name).
///
/// ```ignore
/// ccl::observable! {
///     #[derive(Debug, Default, Clone)]
///     pub struct Person {
///         name, set_name: String => Name: Str;
///         age, set_age: i64 => Age: Int;
///         member, set_member: bool => Member: Bool;
///     }
/// }
/// // With model-side validation (`IDataErrorInfo`):
/// ccl::observable! {
///     #[derive(Debug, Default)]
///     pub struct Account {
///         @validate Account::check;
///         balance, set_balance: f64 => Balance: Float;
///     }
/// }
/// impl Account {
///     fn check(&self, name: &str, value: &ccl::Value) -> Result<(), String> { .. }
/// }
/// ```
///
/// Each row is `field, setter: Type => Property: Kind;` (kinds as in
/// `published!`; an enum is `Ident`).  The getter returns a clone; the
/// setter stores the value and notifies when it changed.
///
/// With feature `validation`, rows take DataAnnotations-style rules
/// (checked by `validate_property`, so bindings refuse values that break
/// them; see [`crate::validation::rules`] for the list), before or after
/// the row's other attributes, and still alongside `@validate`:
///
/// ```ignore
/// ccl::observable! {
///     #[derive(Debug, Default)]
///     pub struct Signup {
///         #[validate(required, length(2, 40))]
///         name, set_name: String => Name: Str;
///         #[validate(range(18, 120))]
///         age, set_age: i64 => Age: Int;
///         #[validate(required, email)]
///         email, set_email: String => Email: Str;
///     }
/// }
/// ```
#[macro_export]
macro_rules! observable {
    // Rows are read one token run at a time: `#[validate(..)]` attributes
    // become rules, other attributes stay on the field and the getter.
    (@rows $hdr:tt [$($done:tt)*] [$($attrs:tt)*] [$($rules:tt)*] #[validate($($r:tt)*)] $($rest:tt)*) => {
        $crate::observable!(@rows $hdr [$($done)*] [$($attrs)*] [$($rules)* $($r)* ,] $($rest)*);
    };
    (@rows $hdr:tt [$($done:tt)*] [$($attrs:tt)*] [$($rules:tt)*] #[$a:meta] $($rest:tt)*) => {
        $crate::observable!(@rows $hdr [$($done)*] [$($attrs)* #[$a]] [$($rules)*] $($rest)*);
    };
    (@rows $hdr:tt [$($done:tt)*] [$($attrs:tt)*] [$($rules:tt)*] $field:ident, $setter:ident : $ty:ty => $prop:ident : $kind:ident; $($rest:tt)*) => {
        $crate::observable!(@rows $hdr [$($done)* { [$($attrs)*] [$($rules)*] $field $setter [$ty] $prop $kind }] [] [] $($rest)*);
    };
    (@rows [ [$($m:tt)*] [$vis:vis] $name:ident [$($check:path)?] ]
        [$( { [$($fa:tt)*] [$($rule:tt)*] $field:ident $setter:ident [$ty:ty] $prop:ident $kind:ident } )*] [] []) => {
        $($m)*
        $vis struct $name {
            $( $($fa)* $field: $ty, )*
            notifier: $crate::binding::Notifier,
        }

        #[allow(dead_code, clippy::clone_on_copy)]
        impl $name {
            $(
                $($fa)*
                pub fn $field(&self) -> $ty {
                    ::std::clone::Clone::clone(&self.$field)
                }
                pub fn $setter(&mut self, v: $ty) {
                    if self.$field != v {
                        self.$field = v;
                        self.notifier.notify(stringify!($prop));
                    }
                }
            )*
            /// The `PropertyChanged` event.
            pub fn notifier(&self) -> &$crate::binding::Notifier {
                &self.notifier
            }
        }

        $crate::published! {
            impl $name {
                $( $prop: $kind ($field, $setter); )*
            }
        }

        impl $crate::binding::Observable for $name {
            fn notifier(&self) -> &$crate::binding::Notifier {
                &self.notifier
            }
            #[allow(unused_variables, unreachable_code)]
            fn validate_property(&self, name: &str, value: &$crate::reflect::Value) -> ::std::result::Result<(), ::std::string::String> {
                $( $crate::observable!(@rule self, name, value, $prop, [$($rule)*]); )*
                $( return $check(self, name, value); )?
                ::std::result::Result::Ok(())
            }
        }
    };
    (@rule $s:ident, $n:ident, $v:ident, $prop:ident, []) => {};
    (@rule $s:ident, $n:ident, $v:ident, $prop:ident, [$($r:tt)+]) => {
        if $n == stringify!($prop) {
            $crate::validation::rules::check_rules(stringify!($($r)+), stringify!($prop), $s, $v)?;
        }
    };
    (
        $(#[$m:meta])* $vis:vis struct $name:ident {
            @validate $check:path;
            $($rows:tt)*
        }
    ) => {
        $crate::observable!(@rows [ [$(#[$m])*] [$vis] $name [$check] ] [] [] [] $($rows)*);
    };
    (
        $(#[$m:meta])* $vis:vis struct $name:ident {
            $($rows:tt)*
        }
    ) => {
        $crate::observable!(@rows [ [$(#[$m])*] [$vis] $name [] ] [] [] [] $($rows)*);
    };
}
