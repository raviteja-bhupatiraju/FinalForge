//! `BindingSource`: a list of objects (or one object) with a current item,
//! what `Binding`s and an `ObjectDataSet` point at (WinForms
//! `BindingSource` / `CurrencyManager`, Delphi LiveBindings'
//! `TAdapterBindSource`).

use std::rc::Rc;

use super::list::{ObjectList, ObservableList, SingleObject};
use super::observable::{Observable, Shared};
use crate::app::App;
use crate::component::{Component, ComponentBase};
use crate::event::Event;
use crate::reflect::{PropError, Reflect, Value};

/// A filter of a `BindingSource`: whether item `index` of the list shows.
pub type FilterFn = Rc<dyn Fn(&dyn ObjectList, usize) -> bool>;

/// `BindingSource`.  Its data comes from code (`set_list`, `set_object`,
/// `set_data_source`); it streams `Sort`, `AllowNew` and its events.
pub struct BindingSource {
    pub(crate) base: ComponentBase,
    list: Option<Rc<dyn ObjectList>>,
    /// The items shown (filtered, sorted), as list indices.
    view: Vec<usize>,
    position: i32,
    sort: String,
    filter: Option<FilterFn>,
    /// `AllowNew`: `add_new` adds items.
    pub allow_new: bool,
    /// The list's version the view was made from.
    seen_list: u64,
    /// The view must be made again (new list, sort or filter).
    stale: bool,
    /// Bumped when the list or the current item changed (bindings watch).
    version: u64,
    current_id: Option<u64>,
    /// Events to fire on the next idle cycle.
    pending: (bool, bool, bool),
    /// `OnCurrentChanged`: another item is current (or the list changed).
    pub on_current_changed: Event<()>,
    /// `OnPositionChanged`.
    pub on_position_changed: Event<()>,
    /// `OnListChanged`: items were added, removed, moved or edited.
    pub on_list_changed: Event<()>,
}

impl Default for BindingSource {
    fn default() -> Self {
        BindingSource {
            base: ComponentBase::default(),
            list: None,
            view: Vec::new(),
            position: -1,
            sort: String::new(),
            filter: None,
            allow_new: true,
            seen_list: 0,
            stale: false,
            version: 1,
            current_id: None,
            pending: (false, false, false),
            on_current_changed: Event::new(),
            on_position_changed: Event::new(),
            on_list_changed: Event::new(),
        }
    }
}

impl std::fmt::Debug for BindingSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BindingSource")
            .field("name", &self.base.name)
            .field("count", &self.view.len())
            .field("position", &self.position)
            .finish()
    }
}

crate::impl_component!(BindingSource, class = "BindingSource", base = base);

impl BindingSource {
    // ---- the data --------------------------------------------------------

    /// `DataSource = list`.
    pub fn set_data_source(&mut self, list: Option<Rc<dyn ObjectList>>) {
        self.list = list;
        self.position = -1;
        self.current_id = None;
        self.stale = true;
        self.check();
    }
    /// `DataSource = list` for an [`ObservableList`].
    pub fn set_list<T: Reflect + Default + 'static>(&mut self, list: &ObservableList<T>) {
        self.set_data_source(Some(list.as_object_list()));
    }
    /// `DataSource = list` for an [`ObservableList`] of [`Observable`]
    /// items whose `validate_property` bindings ask.
    pub fn set_observable_list<T: Observable + Default>(&mut self, list: &ObservableList<T>) {
        self.set_data_source(Some(list.as_checked_list()));
    }
    /// `DataSource = obj`: one object (a list of one).
    pub fn set_object<T: Observable>(&mut self, obj: Shared<T>) {
        self.set_data_source(Some(Rc::new(SingleObject::new(obj))));
    }
    /// The list (`DataSource`).
    pub fn data_source(&self) -> Option<&Rc<dyn ObjectList>> {
        self.list.as_ref()
    }

    /// `Sort`: property names, each with an optional `DESC` (`"Name;
    /// Age DESC"`; `,` separates too).
    pub fn sort(&self) -> &str {
        &self.sort
    }
    pub fn set_sort(&mut self, s: impl Into<String>) {
        self.sort = s.into();
        self.stale = true;
        self.check();
    }
    /// `Filter`, as a function of the list and an item's index.
    pub fn set_filter_fn(&mut self, f: Option<FilterFn>) {
        self.filter = f;
        self.stale = true;
        self.check();
    }

    /// Whether [`BindingSource::check`] has anything to do.
    pub fn needs_check(&self) -> bool {
        self.stale || self.list.as_ref().map_or(0, |l| l.version()) != self.seen_list
    }
    /// Follows the list: remakes the view after a change (keeping the
    /// current item), clamps the position.  Whether anything changed.
    pub fn check(&mut self) -> bool {
        let v = self.list.as_ref().map_or(0, |l| l.version());
        if v == self.seen_list && !self.stale {
            return false;
        }
        self.seen_list = v;
        self.stale = false;
        self.view.clear();
        if let Some(l) = &self.list {
            let l: &dyn ObjectList = l.as_ref();
            self.view = (0..l.count())
                .filter(|&i| self.filter.as_ref().is_none_or(|f| f(l, i)))
                .collect();
            let keys: Vec<(String, bool)> = self
                .sort
                .split([';', ','])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| match s.rsplit_once(' ') {
                    Some((n, d)) if d.eq_ignore_ascii_case("desc") => (n.trim().to_string(), true),
                    Some((n, a)) if a.eq_ignore_ascii_case("asc") => (n.trim().to_string(), false),
                    _ => (s.to_string(), false),
                })
                .collect();
            if !keys.is_empty() {
                self.view.sort_by(|&a, &b| {
                    for (k, desc) in &keys {
                        let (va, vb) = (
                            l.get(a, k).unwrap_or(Value::Nil),
                            l.get(b, k).unwrap_or(Value::Nil),
                        );
                        let o = crate::reflect::value_cmp(&va, &vb);
                        let o = if *desc { o.reverse() } else { o };
                        if o != std::cmp::Ordering::Equal {
                            return o;
                        }
                    }
                    std::cmp::Ordering::Equal
                });
            }
        }
        // The same item stays current where it can.
        let at = self
            .current_id
            .and_then(|id| self.list.as_ref()?.index_of_id(id))
            .and_then(|li| self.view.iter().position(|&i| i == li));
        let old = self.position;
        self.position = match at {
            Some(p) => p as i32,
            None if self.view.is_empty() => -1,
            None => self.position.clamp(0, self.view.len() as i32 - 1),
        };
        self.remember_current();
        self.version += 1;
        self.pending.2 = true;
        self.pending.0 = true;
        if old != self.position {
            self.pending.1 = true;
        }
        true
    }

    fn remember_current(&mut self) {
        self.current_id = self
            .current_index()
            .and_then(|i| self.list.as_ref()?.id_at(i));
    }

    /// Bumped when the list or the current item changes.
    pub fn version(&self) -> u64 {
        self.version
    }

    // ---- currency ----------------------------------------------------------

    /// `Count`: the items shown.
    pub fn count(&self) -> usize {
        self.view.len()
    }
    /// `Position` (`-1`: no current item).
    pub fn position(&self) -> i32 {
        self.position
    }
    pub fn set_position(&mut self, p: i32) {
        let p = if self.view.is_empty() {
            -1
        } else {
            p.clamp(0, self.view.len() as i32 - 1)
        };
        if p != self.position {
            self.position = p;
            self.remember_current();
            self.version += 1;
            self.pending.0 = true;
            self.pending.1 = true;
        }
    }
    pub fn move_first(&mut self) {
        self.set_position(0);
    }
    pub fn move_prior(&mut self) {
        self.set_position((self.position - 1).max(0));
    }
    pub fn move_next(&mut self) {
        self.set_position(self.position + 1);
    }
    pub fn move_last(&mut self) {
        self.set_position(self.view.len() as i32 - 1);
    }
    /// The list index of item `pos` of the view.
    pub fn list_index(&self, pos: usize) -> Option<usize> {
        self.view.get(pos).copied()
    }
    /// The list index of the current item.
    pub fn current_index(&self) -> Option<usize> {
        usize::try_from(self.position)
            .ok()
            .and_then(|p| self.list_index(p))
    }
    /// Property `path` of item `pos` of the view.
    pub fn item_value(&self, pos: usize, path: &str) -> Option<Value> {
        self.list.as_ref()?.get(self.list_index(pos)?, path)
    }
    /// Property `path` of the current item (`Current`).
    pub fn current_value(&self, path: &str) -> Option<Value> {
        self.list.as_ref()?.get(self.current_index()?, path)
    }
    /// Writes property `path` of the current item, after its own check.
    pub fn set_current_value(&mut self, path: &str, value: Value) -> Result<(), PropError> {
        let i = self
            .current_index()
            .ok_or_else(|| PropError::Invalid("there is no current item".into()))?;
        let l = self
            .list
            .as_ref()
            .ok_or_else(|| PropError::Invalid("there is no data source".into()))?;
        l.validate(i, path, &value).map_err(PropError::Invalid)?;
        l.set(i, path, value)
    }
    /// `AddNew`: a new default item, made current; its list index.
    pub fn add_new(&mut self) -> Option<usize> {
        if !self.allow_new {
            return None;
        }
        let i = self.list.as_ref()?.add_new()?;
        self.current_id = self.list.as_ref()?.id_at(i);
        self.check();
        Some(i)
    }
    /// `RemoveCurrent`.
    pub fn remove_current(&mut self) -> bool {
        let Some(i) = self.current_index() else {
            return false;
        };
        let ok = self.list.as_ref().is_some_and(|l| l.remove_at(i));
        if ok {
            self.current_id = None;
            self.check();
        }
        ok
    }
    /// `ResetBindings`: the bound controls read everything again.
    pub fn reset_bindings(&mut self) {
        self.stale = true;
        self.check();
    }
}

impl Component for BindingSource {
    fn wants_idle(&self) -> bool {
        self.list.is_some() || self.pending != (false, false, false)
    }
    fn idle(&mut self, app: &mut App) {
        self.check();
        let (current, position, list) = std::mem::take(&mut self.pending);
        if list {
            crate::fire!(self.on_list_changed, app, self, &mut ());
        }
        if position {
            crate::fire!(self.on_position_changed, app, self, &mut ());
        }
        if current {
            crate::fire!(self.on_current_changed, app, self, &mut ());
        }
    }
}

crate::published! {
    impl BindingSource {
        @base base;
        #[meta(category = "Data", description = "Property names to sort by, each with an optional DESC")]
        Sort: Str { get(s) s.sort.clone(); set(s, v) s.set_sort(v); }
        #[meta(category = "Behavior", description = "Whether AddNew adds items")]
        AllowNew: Bool (allow_new);
        #[nostore] #[meta(category = "Data", description = "The current item (-1: none)")]
        Position: Int { get(s) s.position; set(s, v) s.set_position(v); }
        #[nostore] #[meta(category = "Data", description = "The items shown")]
        Count: Int { get(s) s.count() as i64; set(s, v) { let _: i64 = v; }; }
        OnCurrentChanged: Event (on_current_changed);
        OnPositionChanged: Event (on_position_changed);
        OnListChanged: Event (on_list_changed);
    }
}

#[cfg(test)]
mod sort_tests {
    use super::*;

    /// `Sort` orders by [`crate::reflect::value_cmp`], a total order.
    #[test]
    fn sorting_mixed_values_is_a_total_order() {
        let mut v = [
            Value::Str("1a".into()),
            Value::Float(f64::NAN),
            Value::Int(2),
            Value::Str("10".into()),
            Value::Nil,
            Value::Float(1.5),
            Value::Bool(true),
        ];
        v.sort_by(crate::reflect::value_cmp);
        assert!(matches!(v[0], Value::Nil));
        assert_eq!((&v[1], &v[2]), (&Value::Float(1.5), &Value::Int(2)));
        assert!(matches!(v[3], Value::Float(f) if f.is_nan()));
        assert_eq!(
            (&v[4], &v[5], &v[6]),
            (
                &Value::Bool(true),
                &Value::Str("10".into()),
                &Value::Str("1a".into())
            )
        );
    }
}
