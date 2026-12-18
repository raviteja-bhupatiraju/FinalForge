//! A control's data binding: `DataSource` (a `DataSource`) and
//! `DataField` (a field of its dataset), the published properties of the
//! data-aware controls (`Edit`, `Memo`, `Label`, `CheckBox`, ...).
//! Kept on the control so a program without databases pays nothing for
//! them; the `db` feature's binding pass keeps the control and the
//! current record in step, both ways.

use crate::component::ComponentId;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataLink {
    /// The `DataSource` the control shows a field of.
    pub source: Option<ComponentId>,
    /// The field's name.
    pub field: String,
    /// The value last shown, to tell the user's edits from the record's.
    pub(crate) last: Option<String>,
    /// The dataset's version when it was last shown.
    pub(crate) seen: u64,
    /// The dataset it was last shown from.
    pub(crate) data_set: Option<ComponentId>,
}

impl crate::controls::ControlBase {
    /// `DataSource`: the data source the control is bound to.
    pub fn data_source(&self) -> Option<ComponentId> {
        self.data_link.as_ref().and_then(|l| l.source)
    }
    pub fn set_data_source(&mut self, source: Option<ComponentId>) {
        let link = self.data_link.get_or_insert_default();
        link.source = source;
        link.seen = 0;
    }
    /// `DataField`: the field of the data source's dataset it shows.
    pub fn data_field(&self) -> &str {
        self.data_link.as_ref().map_or("", |l| l.field.as_str())
    }
    pub fn set_data_field(&mut self, field: impl Into<String>) {
        let link = self.data_link.get_or_insert_default();
        link.field = field.into();
        link.seen = 0;
    }
    /// The binding, when the control has one.
    pub fn data_link(&self) -> Option<&DataLink> {
        self.data_link
            .as_deref()
            .filter(|l| l.source.is_some() && !l.field.is_empty())
    }
    #[cfg_attr(not(feature = "db"), allow(dead_code))]
    pub(crate) fn data_link_mut(&mut self) -> Option<&mut DataLink> {
        self.data_link.as_deref_mut()
    }
}
