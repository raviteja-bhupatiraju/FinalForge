//! Lists of objects that tell when they change (`ObservableCollection<T>`,
//! `BindingList<T>`), and the object-safe view of any bindable list.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::observable::{Observable, Shared};
use crate::reflect::{PropError, PropInfo, Reflect, Value};

/// `ListChangedType` / `NotifyCollectionChangedAction`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListChange {
    /// Everything may have changed (`Reset`).
    Reset,
    /// An item was added at this index.
    Added(usize),
    /// The item at this index was removed.
    Removed(usize),
    /// An item moved from the first index to the second.
    Moved(usize, usize),
    /// A property of the item at this index changed (empty: any).
    Changed(usize, String),
}

type ListHandler = Rc<dyn Fn(&ListChange)>;

/// What bindings, `BindingSource` and `ObjectDataSet` see of a list: its
/// items' properties by name, through shared references (the list mutates
/// inside).  [`ObservableList`] is the usual one; a single object is a list
/// of one ([`SingleObject`]).
pub trait ObjectList {
    fn count(&self) -> usize;
    /// Bumped by every change (items added, removed, moved, edited).
    fn version(&self) -> u64;
    /// The properties of the items' type (of a default item).
    fn item_props(&self) -> Vec<PropInfo>;
    /// Property `path` of item `index`.
    fn get(&self, index: usize, path: &str) -> Option<Value>;
    /// Writes property `path` of item `index` (after
    /// [`ObjectList::validate`]).
    fn set(&self, index: usize, path: &str, value: Value) -> Result<(), PropError>;
    /// The item's own check of a value for `path` (`IDataErrorInfo`).
    fn validate(&self, _index: usize, _path: &str, _value: &Value) -> Result<(), String> {
        Ok(())
    }
    /// `AddNew`: a default item at the end; its index (`None`: the list
    /// takes none).
    fn add_new(&self) -> Option<usize>;
    /// `RemoveAt`.
    fn remove_at(&self, index: usize) -> bool;
    /// A number that stays with the item while it is in the list (records
    /// of an `ObjectDataSet` are found by it).
    fn id_at(&self, index: usize) -> Option<u64>;
    fn index_of_id(&self, id: u64) -> Option<usize>;
}

struct ListInner<T> {
    items: RefCell<Vec<(u64, T)>>,
    next_id: Cell<u64>,
    version: Cell<u64>,
    next_sub: Cell<u64>,
    handlers: RefCell<Vec<(u64, ListHandler)>>,
}

/// `ObservableCollection<T>` / `BindingList<T>`: a shared list (cloning
/// the handle shares it) that raises [`ListChange`]s, so a `BindingSource`,
/// an `ObjectDataSet` (and through it a `DBGrid`) follow it.  `T` is any
/// [`Reflect`] struct with a `Default` (the new-row template).  Items are
/// changed through [`ObservableList::update`], which notifies.
pub struct ObservableList<T> {
    inner: Rc<ListInner<T>>,
}

impl<T> Clone for ObservableList<T> {
    fn clone(&self) -> Self {
        ObservableList {
            inner: self.inner.clone(),
        }
    }
}

impl<T: Reflect + Default + 'static> Default for ObservableList<T> {
    fn default() -> Self {
        ObservableList::new()
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for ObservableList<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.inner.items.borrow().iter().map(|(_, t)| t))
            .finish()
    }
}

impl<T: Reflect + Default + 'static> ObservableList<T> {
    pub fn new() -> Self {
        Self::from_vec(Vec::new())
    }
    pub fn from_vec(items: Vec<T>) -> Self {
        let n = items.len() as u64;
        ObservableList {
            inner: Rc::new(ListInner {
                items: RefCell::new(
                    items
                        .into_iter()
                        .enumerate()
                        .map(|(i, t)| (i as u64 + 1, t))
                        .collect(),
                ),
                next_id: Cell::new(n + 1),
                version: Cell::new(1),
                next_sub: Cell::new(0),
                handlers: RefCell::new(Vec::new()),
            }),
        }
    }
    /// The list as bindings see it.
    pub fn as_object_list(&self) -> Rc<dyn ObjectList> {
        self.inner.clone()
    }
    pub fn len(&self) -> usize {
        self.inner.items.borrow().len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn version(&self) -> u64 {
        self.inner.version.get()
    }
    /// Reads item `i`.
    pub fn with<R>(&self, i: usize, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.inner.items.borrow().get(i).map(|(_, t)| f(t))
    }
    /// Changes item `i` and raises `Changed(i)`.
    pub fn update<R>(&self, i: usize, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let r = self
            .inner
            .items
            .borrow_mut()
            .get_mut(i)
            .map(|(_, t)| f(t))?;
        self.inner.changed(&ListChange::Changed(i, String::new()));
        Some(r)
    }
    /// A copy of every item.
    pub fn to_vec(&self) -> Vec<T>
    where
        T: Clone,
    {
        self.inner
            .items
            .borrow()
            .iter()
            .map(|(_, t)| t.clone())
            .collect()
    }
    pub fn push(&self, item: T) {
        let i = self.inner.insert_item(None, item);
        self.inner.changed(&ListChange::Added(i));
    }
    pub fn insert(&self, index: usize, item: T) {
        let i = self.inner.insert_item(Some(index), item);
        self.inner.changed(&ListChange::Added(i));
    }
    pub fn remove(&self, index: usize) -> Option<T> {
        let t = {
            let mut items = self.inner.items.borrow_mut();
            (index < items.len()).then(|| items.remove(index).1)?
        };
        self.inner.changed(&ListChange::Removed(index));
        Some(t)
    }
    /// `Move(from, to)`.
    pub fn move_item(&self, from: usize, to: usize) -> bool {
        {
            let mut items = self.inner.items.borrow_mut();
            if from >= items.len() || to >= items.len() {
                return false;
            }
            let it = items.remove(from);
            items.insert(to, it);
        }
        self.inner.changed(&ListChange::Moved(from, to));
        true
    }
    pub fn clear(&self) {
        self.inner.items.borrow_mut().clear();
        self.inner.changed(&ListChange::Reset);
    }
    /// Replaces every item (`Reset`).
    pub fn set_all(&self, items: Vec<T>) {
        {
            let mut v = self.inner.items.borrow_mut();
            v.clear();
            for t in items {
                let id = self.inner.next_id.get();
                self.inner.next_id.set(id + 1);
                v.push((id, t));
            }
        }
        self.inner.changed(&ListChange::Reset);
    }
    /// Sorts the items (`Reset`).
    pub fn sort_by(&self, mut cmp: impl FnMut(&T, &T) -> std::cmp::Ordering) {
        self.inner
            .items
            .borrow_mut()
            .sort_by(|a, b| cmp(&a.1, &b.1));
        self.inner.changed(&ListChange::Reset);
    }
    /// `CollectionChanged += handler` (it must not change the list).
    pub fn subscribe(&self, f: impl Fn(&ListChange) + 'static) -> u64 {
        let id = self.inner.next_sub.get() + 1;
        self.inner.next_sub.set(id);
        self.inner.handlers.borrow_mut().push((id, Rc::new(f)));
        id
    }
    pub fn unsubscribe(&self, id: u64) {
        self.inner.handlers.borrow_mut().retain(|(i, _)| *i != id);
    }
}

impl<T> ListInner<T> {
    fn insert_item(&self, at: Option<usize>, item: T) -> usize {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        let mut items = self.items.borrow_mut();
        let i = at.unwrap_or(items.len()).min(items.len());
        items.insert(i, (id, item));
        i
    }
    fn changed(&self, c: &ListChange) {
        self.version.set(self.version.get() + 1);
        let hs: Vec<ListHandler> = self
            .handlers
            .borrow()
            .iter()
            .map(|(_, h)| h.clone())
            .collect();
        for h in hs {
            h(c);
        }
    }
}

impl<T: Reflect + Default + 'static> ObjectList for ListInner<T> {
    fn count(&self) -> usize {
        self.items.borrow().len()
    }
    fn version(&self) -> u64 {
        self.version.get()
    }
    fn item_props(&self) -> Vec<PropInfo> {
        match self.items.borrow().first() {
            Some((_, t)) => t.prop_list(),
            None => T::default().prop_list(),
        }
    }
    fn get(&self, index: usize, path: &str) -> Option<Value> {
        self.items.borrow().get(index)?.1.get_path(path)
    }
    fn set(&self, index: usize, path: &str, value: Value) -> Result<(), PropError> {
        let r = {
            let mut items = self.items.borrow_mut();
            let (_, t) = items
                .get_mut(index)
                .ok_or_else(|| PropError::Invalid(format!("no item {index}")))?;
            if t.get_path(path).as_ref() == Some(&value) {
                return Ok(());
            }
            t.set_path(path, value)
        };
        if r.is_ok() {
            self.changed(&ListChange::Changed(index, path.to_string()));
        }
        r
    }
    fn add_new(&self) -> Option<usize> {
        let i = self.insert_item(None, T::default());
        self.changed(&ListChange::Added(i));
        Some(i)
    }
    fn remove_at(&self, index: usize) -> bool {
        let ok = {
            let mut items = self.items.borrow_mut();
            (index < items.len()).then(|| items.remove(index)).is_some()
        };
        if ok {
            self.changed(&ListChange::Removed(index));
        }
        ok
    }
    fn id_at(&self, index: usize) -> Option<u64> {
        self.items.borrow().get(index).map(|(id, _)| *id)
    }
    fn index_of_id(&self, id: u64) -> Option<usize> {
        self.items.borrow().iter().position(|(i, _)| *i == id)
    }
}

/// One object as a list of one (`BindingSource.DataSource = person`): its
/// version is its notifier's.
pub struct SingleObject<T: Observable> {
    obj: Shared<T>,
    /// Bumped by writes made through bindings.
    writes: Cell<u64>,
    /// The notifier's version when last read (kept while the object is
    /// borrowed by the code changing it).
    seen: Cell<u64>,
}

impl<T: Observable> SingleObject<T> {
    pub fn new(obj: Shared<T>) -> Self {
        SingleObject {
            obj,
            writes: Cell::new(0),
            seen: Cell::new(0),
        }
    }
    pub fn object(&self) -> &Shared<T> {
        &self.obj
    }
}

impl<T: Observable> ObjectList for SingleObject<T> {
    fn count(&self) -> usize {
        1
    }
    fn version(&self) -> u64 {
        // `try_borrow`: the object may be borrowed by the code changing it.
        let n = match self.obj.try_borrow() {
            Ok(o) => {
                self.seen.set(o.notifier().version());
                self.seen.get()
            }
            Err(_) => self.seen.get(),
        };
        n.wrapping_mul(1 << 20).wrapping_add(self.writes.get())
    }
    fn item_props(&self) -> Vec<PropInfo> {
        self.obj.borrow().prop_list()
    }
    fn get(&self, index: usize, path: &str) -> Option<Value> {
        if index != 0 {
            return None;
        }
        self.obj.try_borrow().ok()?.get_path(path)
    }
    fn set(&self, index: usize, path: &str, value: Value) -> Result<(), PropError> {
        if index != 0 {
            return Err(PropError::Invalid(
                "a single object has no other item".into(),
            ));
        }
        let mut o = self
            .obj
            .try_borrow_mut()
            .map_err(|_| PropError::Invalid("the object is in use".into()))?;
        if o.get_path(path).as_ref() == Some(&value) {
            return Ok(());
        }
        // PropertyChanged handlers run once the object is free again (they
        // may read it).
        o.notifier().hold();
        let r = o.set_path(path, value);
        let deferred = o.notifier().release();
        drop(o);
        self.writes.set(self.writes.get() + 1);
        deferred.fire();
        r
    }
    fn validate(&self, _index: usize, path: &str, value: &Value) -> Result<(), String> {
        match self.obj.try_borrow() {
            Ok(o) => o.validate_property(path, value),
            Err(_) => Ok(()),
        }
    }
    fn add_new(&self) -> Option<usize> {
        None
    }
    fn remove_at(&self, _index: usize) -> bool {
        false
    }
    fn id_at(&self, index: usize) -> Option<u64> {
        (index == 0).then_some(1)
    }
    fn index_of_id(&self, id: u64) -> Option<usize> {
        (id == 1).then_some(0)
    }
}

/// [`ObservableList`] of [`Observable`] items with their
/// `validate_property` (`IDataErrorInfo`) consulted by bindings.
pub struct CheckedList<T>(pub ObservableList<T>);

impl<T: Observable + Default> ObjectList for CheckedList<T> {
    fn count(&self) -> usize {
        self.0.inner.count()
    }
    fn version(&self) -> u64 {
        self.0.inner.version()
    }
    fn item_props(&self) -> Vec<PropInfo> {
        self.0.inner.item_props()
    }
    fn get(&self, index: usize, path: &str) -> Option<Value> {
        self.0.inner.get(index, path)
    }
    fn set(&self, index: usize, path: &str, value: Value) -> Result<(), PropError> {
        self.0.inner.set(index, path, value)
    }
    fn validate(&self, index: usize, path: &str, value: &Value) -> Result<(), String> {
        self.0
            .with(index, |t| t.validate_property(path, value))
            .unwrap_or(Ok(()))
    }
    fn add_new(&self) -> Option<usize> {
        self.0.inner.add_new()
    }
    fn remove_at(&self, index: usize) -> bool {
        self.0.inner.remove_at(index)
    }
    fn id_at(&self, index: usize) -> Option<u64> {
        self.0.inner.id_at(index)
    }
    fn index_of_id(&self, id: u64) -> Option<usize> {
        self.0.inner.index_of_id(id)
    }
}

impl<T: Observable + Default> ObservableList<T> {
    /// The list as bindings see it, with the items' own validation
    /// (`Observable::validate_property`).
    pub fn as_checked_list(&self) -> Rc<dyn ObjectList> {
        Rc::new(CheckedList(self.clone()))
    }
}
