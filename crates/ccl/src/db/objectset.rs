//! `ObjectDataSet`: a list of objects as a dataset (features `binding` and
//! `db`).  Every data-aware control, `DBGrid`, `DBNavigator` and
//! `DBLookupComboBox` works on view models through it, with no control
//! code of its own (Delphi's `TObjectDataSet` / `TListBindSourceAdapter`
//! idea, WinForms' `BindingSource` under a `DataGridView`).
//!
//! The records are the items of an [`ObjectList`] (an `ObservableList<T>`
//! or a `BindingSource`'s list), the fields their published scalar
//! properties (or `FieldNames`).  Edits, inserts and deletes made through
//! the dataset are written to the objects (after their own
//! `validate_property`); changes made to the list in code show on the
//! next idle cycle (`Refresh`, keeping the current record).  With
//! `BindingSource` set, the dataset and the binding source share the list
//! and the current item.

use std::cell::Cell;
use std::rc::Rc;

use super::{Backend, DataOp, DataSetState, Field, FieldKind, FieldValue, Row};
use crate::app::App;
use crate::binding::{BindingSource, ObjectList, ObservableList};
use crate::component::ComponentId;
use crate::reflect::{PropKind, Reflect, Value};

/// The list of an `ObjectDataSet` (a field of the component).
#[derive(Clone, Default)]
pub struct ListRef(pub Option<Rc<dyn ObjectList>>);

impl std::fmt::Debug for ListRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(l) => write!(f, "ListRef({} items)", l.count()),
            None => f.write_str("ListRef(None)"),
        }
    }
}

fn same_list(a: &Option<Rc<dyn ObjectList>>, b: &Option<Rc<dyn ObjectList>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => std::ptr::addr_eq(Rc::as_ptr(a), Rc::as_ptr(b)),
        (None, None) => true,
        _ => false,
    }
}

/// The field kind of a property kind (`None`: not a field).
fn field_kind(k: PropKind) -> Option<FieldKind> {
    Some(match k {
        PropKind::Bool => FieldKind::Boolean,
        PropKind::Int => FieldKind::Integer,
        PropKind::Float => FieldKind::Float,
        PropKind::Str | PropKind::Ident | PropKind::Color | PropKind::ShortCut => FieldKind::Text,
        _ => return None,
    })
}

fn to_field(v: Option<Value>) -> FieldValue {
    match v {
        None | Some(Value::Nil) => FieldValue::Null,
        Some(Value::Bool(b)) => FieldValue::Boolean(b),
        Some(Value::Int(i)) => FieldValue::Integer(i),
        Some(Value::Float(f)) => FieldValue::Float(f),
        Some(other) => FieldValue::Text(other.to_text()),
    }
}

fn to_value(v: &FieldValue, kind: FieldKind) -> Value {
    match (v, kind) {
        (FieldValue::Null, FieldKind::Boolean) => Value::Bool(false),
        (FieldValue::Null, FieldKind::Integer) => Value::Int(0),
        (FieldValue::Null, FieldKind::Float) => Value::Float(0.0),
        (FieldValue::Null, _) => Value::Str(String::new()),
        (FieldValue::Boolean(b), _) => Value::Bool(*b),
        (FieldValue::Integer(i), _) => Value::Int(*i),
        (FieldValue::Float(f), _) => Value::Float(*f),
        (FieldValue::Text(t), _) => Value::Str(t.clone()),
        (FieldValue::Blob(b), _) => Value::Str(String::from_utf8_lossy(b).into_owned()),
        #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
        (other, _) => Value::Str(other.display()),
    }
}

/// The fields of `list`'s items: `names` (`Name;Age`) or every scalar
/// published property.
fn fields_of(list: &dyn ObjectList, names: &str) -> Vec<Field> {
    let props = list.item_props();
    let wanted = super::split_names(names);
    let mut out = Vec::new();
    if wanted.is_empty() {
        for p in props.iter().filter(|p| p.stored) {
            if let Some(k) = field_kind(p.kind) {
                out.push(Field::new(p.name, k));
            }
        }
    } else {
        for w in wanted {
            let k = props
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(&w))
                .and_then(|p| field_kind(p.kind))
                .unwrap_or(FieldKind::Text);
            out.push(Field::new(w, k));
        }
    }
    out
}

/// The storage of an `ObjectDataSet`: the list itself.
pub struct ObjectBackend {
    list: Rc<dyn ObjectList>,
    fields: Vec<Field>,
    /// The list version the dataset has seen (its own writes included).
    seen: Rc<Cell<u64>>,
}

impl ObjectBackend {
    fn index(&self, row: &Row) -> Result<usize, String> {
        row.key
            .and_then(|k| self.list.index_of_id(k as u64))
            .ok_or_else(|| "the object is no longer in the list".to_string())
    }
    fn write(
        &self,
        index: usize,
        fields: &[Field],
        old: Option<&[FieldValue]>,
        new: &[FieldValue],
    ) -> Result<(), String> {
        for (k, f) in fields.iter().enumerate().take(new.len()) {
            if old.is_some_and(|o| o.get(k) == Some(&new[k])) {
                continue;
            }
            let v = to_value(&new[k], f.kind);
            self.list.validate(index, &f.name, &v)?;
            self.list
                .set(index, &f.name, v)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

impl Backend for ObjectBackend {
    fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
        let l = self.list.as_ref();
        let rows = (0..l.count())
            .map(|i| Row {
                key: l.id_at(i).map(|id| id as i64),
                values: self
                    .fields
                    .iter()
                    .map(|f| to_field(l.get(i, &f.name)))
                    .collect(),
            })
            .collect();
        self.seen.set(l.version());
        Ok((self.fields.clone(), rows))
    }
    fn update(&mut self, fields: &[Field], old: &Row, new: &[FieldValue]) -> Result<(), String> {
        let i = self.index(old)?;
        let r = self.write(i, fields, Some(&old.values), new);
        self.seen.set(self.list.version());
        r
    }
    fn insert(&mut self, fields: &[Field], new: &[FieldValue]) -> Result<Option<i64>, String> {
        let i = self.list.add_new().ok_or("the list takes no new objects")?;
        let r = self.write(i, fields, None, new);
        if let Err(e) = r {
            self.list.remove_at(i);
            self.seen.set(self.list.version());
            return Err(e);
        }
        self.seen.set(self.list.version());
        Ok(self.list.id_at(i).map(|id| id as i64))
    }
    fn delete(&mut self, _fields: &[Field], row: &Row) -> Result<(), String> {
        let i = self.index(row)?;
        if !self.list.remove_at(i) {
            return Err("the list keeps its objects".into());
        }
        self.seen.set(self.list.version());
        Ok(())
    }
}

super::data_set_component! {
    /// `ObjectDataSet`: the objects of a list as records.
    ObjectDataSet, "ObjectDataSet" {
        /// `BindingSource`: whose list (and current item) to show.
        binding_source: Option<ComponentId> = None,
        /// `FieldNames`: the properties to show (`Name;Age`); empty: every
        /// scalar published property.
        field_names: String = String::new(),
        /// The list set in code (`set_list`), when there is no
        /// `BindingSource`.
        list: ListRef = ListRef(None),
        /// The list the records were read from.
        open_list: ListRef = ListRef(None),
        /// The list version the records show.
        seen: Rc<Cell<u64>> = Rc::new(Cell::new(0)),
        /// The current item of the binding source / of the dataset last
        /// seen (by item id).
        current_seen: (Option<u64>, Option<u64>) = (None, None),
    }
    published {
        #[meta(category = "Data", description = "The BindingSource whose list and current item it shows")]
        BindingSource: Ref { get(s) s.binding_source; set(s, v) s.binding_source = v; }
        #[meta(category = "Data", description = "The properties shown as fields (Name;Age); empty: all")]
        FieldNames: Str { get(s) s.field_names.clone(); set(s, v) s.field_names = v; }
    }
}

impl ObjectDataSet {
    /// The objects to show (opened on `Active`).
    pub fn set_list<T: Reflect + Default + 'static>(&mut self, list: &ObservableList<T>) {
        self.list = ListRef(Some(list.as_object_list()));
    }
    /// Any [`ObjectList`] (`ObservableList::as_checked_list` for items
    /// with their own validation).
    pub fn set_object_list(&mut self, list: Option<Rc<dyn ObjectList>>) {
        self.list = ListRef(list);
    }

    /// The list: the binding source's, else the one set in code.
    fn source_list(&self, app: &App) -> Option<Rc<dyn ObjectList>> {
        match self.binding_source {
            Some(bs) => app.get::<BindingSource>(bs)?.data_source().cloned(),
            None => self.list.0.clone(),
        }
    }

    /// The id of the current record's object.
    fn current_id(&self) -> Option<u64> {
        let c = &self.core;
        if !c.active() || c.state() == DataSetState::Insert {
            return None;
        }
        c.record(c.rec_no())?.key.map(|k| k as u64)
    }
}

impl super::DataSet for ObjectDataSet {
    fn core(&self) -> &super::DataSetCore {
        &self.core
    }
    fn core_mut(&mut self) -> &mut super::DataSetCore {
        &mut self.core
    }
    fn make_backend(&self, app: &App) -> Result<Box<dyn Backend>, String> {
        let list = self
            .source_list(app)
            .ok_or("the ObjectDataSet has no list (set BindingSource, or call set_list)")?;
        let fields = fields_of(list.as_ref(), &self.field_names);
        if fields.is_empty() {
            return Err("the objects have no published scalar properties".into());
        }
        Ok(Box::new(ObjectBackend {
            list,
            fields,
            seen: self.seen.clone(),
        }))
    }
    fn follows_source(&self) -> bool {
        self.binding_source.is_some() || self.list.0.is_some()
    }
    fn follow_source(&mut self, app: &mut App) {
        let list = self.source_list(app);
        // Another list: open on it again.
        if !same_list(&list, &self.open_list.0) {
            self.open_list = ListRef(list.clone());
            self.current_seen = (None, None);
            if self.core.active() {
                self.core.close();
            }
            return;
        }
        let Some(list) = list else { return };
        if !self.core.active() {
            return;
        }
        // Changes made to the list outside the dataset.
        if self.core.state() == DataSetState::Browse && list.version() != self.seen.get() {
            let _ = super::run(app, self, DataOp::Refresh);
        }
        // The current item, shared with the binding source.
        let Some(bs_id) = self.binding_source else {
            return;
        };
        let bs_cur = app.get_mut::<BindingSource>(bs_id).and_then(|bs| {
            bs.check();
            bs.current_index()
        });
        let bs_cur = bs_cur.and_then(|i| list.id_at(i));
        let ds_cur = self.current_id();
        let (seen_bs, seen_ds) = self.current_seen;
        if bs_cur != seen_bs {
            if let Some(id) = bs_cur
                && bs_cur != ds_cur
                && self.core.state() == DataSetState::Browse
            {
                let n = self.core.records().position(|r| r.key == Some(id as i64));
                if let Some(n) = n {
                    let _ = super::run(app, self, DataOp::MoveTo(n));
                }
            }
        } else if ds_cur != seen_ds
            && let Some(id) = ds_cur
        {
            let li = list.index_of_id(id);
            if let Some(bs) = app.get_mut::<BindingSource>(bs_id)
                && let Some(p) =
                    li.and_then(|li| (0..bs.count()).find(|&p| bs.list_index(p) == Some(li)))
            {
                bs.set_position(p as i32);
            }
        }
        let bs_now = app
            .get::<BindingSource>(bs_id)
            .and_then(|bs| bs.current_index())
            .and_then(|i| list.id_at(i));
        self.current_seen = (bs_now, self.current_id());
    }
}
