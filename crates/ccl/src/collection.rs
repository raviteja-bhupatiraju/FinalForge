//! `TCollection` / `TCollectionItem`.
//!
//! Delphi's collection is a runtime-typed list whose items carry an `Index`
//! and a back-pointer to the owning collection, mainly so that the designer
//! can edit them.  The Rust version is a generic `Vec` wrapper: items are
//! statically typed, and the only thing kept from Delphi is the ability of
//! the reflection layer to stream items as flat property lists.

use crate::reflect::{Reflect, Value};

/// An item type that can live in a [`Collection`].
pub trait CollectionItem: Reflect + Default {
    /// Shown by designers; defaults to the class name.
    fn display_name(&self) -> String {
        "Item".to_string()
    }
}

#[derive(Debug)]
pub struct Collection<T> {
    items: Vec<T>,
}

impl<T> Default for Collection<T> {
    fn default() -> Self {
        Collection { items: Vec::new() }
    }
}

impl<T: Clone> Clone for Collection<T> {
    fn clone(&self) -> Self {
        Collection {
            items: self.items.clone(),
        }
    }
}

impl<T: CollectionItem> Collection<T> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn count(&self) -> usize {
        self.items.len()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// Appends a default item and returns it for configuration.
    pub fn add(&mut self) -> &mut T {
        self.items.push(T::default());
        self.items.last_mut().unwrap()
    }
    pub fn push(&mut self, item: T) -> usize {
        self.items.push(item);
        self.items.len() - 1
    }
    pub fn insert(&mut self, index: usize, item: T) {
        self.items.insert(index.min(self.items.len()), item);
    }
    pub fn delete(&mut self, index: usize) -> Option<T> {
        (index < self.items.len()).then(|| self.items.remove(index))
    }
    pub fn clear(&mut self) {
        self.items.clear();
    }
    pub fn get(&self, index: usize) -> Option<&T> {
        self.items.get(index)
    }
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        self.items.get_mut(index)
    }
    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.items.iter()
    }
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.items.iter_mut()
    }
    pub fn exchange(&mut self, a: usize, b: usize) {
        if a < self.items.len() && b < self.items.len() {
            self.items.swap(a, b);
        }
    }
    pub fn move_item(&mut self, from: usize, to: usize) {
        if from < self.items.len() && to < self.items.len() {
            let it = self.items.remove(from);
            self.items.insert(to, it);
        }
    }

    /// Streams every item as a flat property list.
    pub fn to_items(&self) -> Vec<Vec<(String, Value)>> {
        self.items
            .iter()
            .map(|it| {
                it.prop_list()
                    .into_iter()
                    .filter(|p| p.stored)
                    .filter_map(|p| it.get_prop(p.name).map(|v| (p.name.to_string(), v)))
                    .collect()
            })
            .collect()
    }

    /// Replaces the content from streamed items.
    pub fn set_items(&mut self, items: Vec<Vec<(String, Value)>>) {
        self.items.clear();
        for props in items {
            let mut it = T::default();
            for (name, v) in props {
                let _ = it.set_path(&name, v);
            }
            self.items.push(it);
        }
    }
}

impl<'a, T> IntoIterator for &'a Collection<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.iter()
    }
}
