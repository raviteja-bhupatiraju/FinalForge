use super::{MAX_FIELDS, PAGE_SIZE, Table, Variable};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) const MAX_BYTES: usize = 1_048_576;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Context {
    pub source: String,
    pub expression: bool,
    pub start: u64,
    pub count: u64,
    pub thread: Option<i64>,
    pub frame: String,
    pub path: String,
    pub depth: usize,
    pub line: usize,
    pub epoch: u64,
}

pub(super) struct Snapshot {
    pub context: Context,
    rows: BTreeMap<String, BTreeMap<Option<String>, String>>,
}

impl Snapshot {
    pub fn capture(
        context: Context,
        vars: &[Variable],
        fields: &HashMap<usize, Vec<Variable>>,
        columns: &[String],
    ) -> Result<Self, String> {
        if vars.len() > PAGE_SIZE as usize || columns.len() > MAX_FIELDS as usize + 2 {
            return Err(
                "Capture is limited to 128 rows and 32 displayed fields. Load a table page first."
                    .into(),
            );
        }
        let mut bytes = 0usize;
        let mut charge = |value: &str| -> Result<(), String> {
            bytes = bytes.saturating_add(value.len());
            if bytes > MAX_BYTES {
                return Err("Snapshot exceeds the 1 MiB text limit. No values were truncated; the previous snapshot is retained.".into());
            }
            Ok(())
        };
        for text in [&context.source, &context.frame, &context.path] {
            charge(text)?;
        }
        let mut rows = BTreeMap::new();
        for (index, var) in vars.iter().enumerate() {
            if rows.contains_key(&var.name) {
                return Err(format!(
                    "Duplicate row name {:?}; snapshot comparison would be ambiguous.",
                    var.name
                ));
            }
            charge(&var.name)?;
            charge(&var.value)?;
            let mut cells = BTreeMap::from([(None, var.value.clone())]);
            if let Some(fields) = fields.get(&index) {
                if fields.len() > MAX_FIELDS as usize {
                    return Err(format!(
                        "Row {:?} has more than {MAX_FIELDS} fields, so only part of it is displayed. Capture refused; choose a smaller source.",
                        var.name
                    ));
                }
                let mut names = BTreeSet::new();
                for field in fields {
                    if !names.insert(&field.name) {
                        return Err(format!(
                            "Duplicate field {:?} in row {:?}; snapshot comparison would be ambiguous.",
                            field.name, var.name
                        ));
                    }
                    if !columns.iter().skip(2).any(|name| name == &field.name) {
                        return Err("This page has more than 32 distinct fields. Choose a smaller source before capturing.".into());
                    }
                    charge(&field.name)?;
                    charge(&field.value)?;
                    cells.insert(Some(field.name.clone()), field.value.clone());
                }
            }
            rows.insert(var.name.clone(), cells);
        }
        Ok(Self { context, rows })
    }

    pub fn compare(&self, current: &Self) -> Result<Table, String> {
        let (a, b) = (&self.context, &current.context);
        if a.source != b.source || a.expression != b.expression {
            return Err(format!(
                "Snapshot source {:?} differs from {:?}. Reload the captured source or capture a replacement.",
                a.source, b.source
            ));
        }
        if (a.start, a.count) != (b.start, b.count) {
            return Err(format!(
                "Snapshot page starts at {}; current page starts at {}. Load the same page and size before comparing.",
                a.start, b.start
            ));
        }
        if (a.thread, &a.frame, &a.path, a.depth) != (b.thread, &b.frame, &b.path, b.depth) {
            return Err("Thread or frame differs from the snapshot. Select the captured context before comparing.".into());
        }
        if !a.expression && a.epoch != b.epoch {
            return Err("The snapshot was captured at an earlier stop from a selected variable reference. References are only valid while the program stays paused at one stop, so comparing across stops needs an evaluable expression; capture an expression and compare again.".into());
        }
        let mut rows = Vec::new();
        let mut bytes = 0usize;
        let names: BTreeSet<_> = self.rows.keys().chain(current.rows.keys()).collect();
        for name in names {
            let before = self.rows.get(name);
            let now = current.rows.get(name);
            let keys: BTreeSet<_> = before
                .into_iter()
                .flat_map(|r| r.keys())
                .chain(now.into_iter().flat_map(|r| r.keys()))
                .collect();
            for field in keys {
                let old = before.and_then(|r| r.get(field));
                let new = now.and_then(|r| r.get(field));
                let status = match (old, new) {
                    (Some(a), Some(b)) if a == b => "unchanged",
                    (Some(_), Some(_)) => "changed",
                    (None, Some(_)) => "added",
                    (Some(_), None) => "removed",
                    (None, None) => continue,
                };
                bytes = bytes.saturating_add(
                    name.len()
                        + field.as_ref().map_or(5, |f| f.len() + 7)
                        + status.len()
                        + old.map_or(0, String::len)
                        + new.map_or(0, String::len),
                );
                if bytes > 4 * MAX_BYTES {
                    return Err("Comparison exceeds the 4 MiB text limit. Capture a smaller page or values.".into());
                }
                rows.push(vec![
                    name.clone(),
                    field
                        .as_ref()
                        .map_or_else(|| "Value".into(), |name| format!("Field: {name}")),
                    status.into(),
                    old.cloned().unwrap_or_default(),
                    new.cloned().unwrap_or_default(),
                ]);
            }
        }
        Ok(Table {
            columns: ["Name", "Field", "Status", "Before", "Current"]
                .map(String::from)
                .to_vec(),
            rows,
        })
    }
}

#[cfg(test)]
mod tests;
