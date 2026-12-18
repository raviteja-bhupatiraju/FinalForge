//! Object data binding (feature `binding`; N1 of the .NET gap packages):
//! MVVM-style binding of controls to plain Rust objects.
//!
//! * [`Observable`] / [`Notifier`] (`INotifyPropertyChanged`) and the
//!   [`observable!`](crate::observable) macro: a view model whose setters
//!   raise `PropertyChanged`, its properties published (so `set_prop` and
//!   the C ABI raise it too).
//! * [`ObservableList<T>`] (`ObservableCollection<T>` / `BindingList<T>`)
//!   and the object-safe [`ObjectList`] every bindable list is seen as.
//! * [`BindingSource`]: a list (or one object) with a current item,
//!   `Position`, `Sort`, a filter, `AddNew`, `RemoveCurrent`,
//!   `OnCurrentChanged`.
//! * [`Binding`]: `Target.TargetProperty` <-> `Source.SourcePath`, `Mode`
//!   (`bmTwoWay`, `bmOneWay`, `bmOneTime`, `bmOneWayToSource`),
//!   `UpdateSourceTrigger` (`ustOnValidation`, `ustPropertyChanged`,
//!   `ustLostFocus`, `ustExplicit`), `Converter`, `FormatString`,
//!   `FallbackValue`, `NullValue`, `OnFormat`/`OnParse`/`OnBindingComplete`;
//!   `app.bind(edit, "Text", source, "Name")` is WinForms'
//!   `DataBindings.Add`.  Edits are written back when the control is
//!   validated ([`crate::ctlext`]): a value that does not convert, or that
//!   the object's `validate_property` rejects, cancels the validation (focus
//!   stays) and shows in [`binding_errors`].
//! * With feature `db` too, [`crate::db::ObjectDataSet`]: the list as a
//!   dataset, so `DBGrid`, `DBNavigator` and every data-aware control work
//!   on view models.
//!
//! The components are registered by `register_classes` (from
//! `register_standard_classes` with the feature on); an `App::lean`
//! program whose forms use them calls `ccl::binding::register_classes`.

#[allow(clippy::module_inception)]
pub mod binding;
pub mod convert;
#[cfg(feature = "db")]
pub mod fields;
pub mod list;
pub mod listbind;
pub mod notify;
pub mod observable;
pub mod source;
pub mod template;

pub use binding::{
    Binding, BindingCompleteArgs, BindingMode, ConvertArgs, UpdateSourceTrigger, binding_errors,
    bindings_of,
};
pub use convert::{
    Converter, converter, converter_names, find_converter, format_value, register_converter,
};
pub use list::{ListChange, ObjectList, ObservableList, SingleObject};
pub use listbind::{BoundItems, ListBinding, ListTarget};
pub use notify::{poll_interval, set_poll_interval};
pub use observable::{Notifier, Observable, PropertyChangedArgs, Shared, Subscription, shared};
pub use source::BindingSource;

/// Registers `BindingSource`, `Binding` (and `ObjectDataSet` with `db`)
/// and their event argument types.
pub fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<BindingSource>();
    classes.register::<Binding>();
    classes.register::<ListBinding>();
    #[cfg(feature = "db")]
    classes.register::<crate::db::ObjectDataSet>();
    crate::event::register_args_type::<ConvertArgs>("ccl::binding::ConvertArgs");
    crate::event::register_args_type::<BindingCompleteArgs>("ccl::binding::BindingCompleteArgs");
}
