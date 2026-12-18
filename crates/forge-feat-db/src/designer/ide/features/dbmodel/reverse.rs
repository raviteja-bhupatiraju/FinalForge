//! Reverse engineering: what of a database goes into the model.  The user filters by schema and by
//! name (`orders*, !tmp_*`), may keep only the tables around one table (its foreign-key neighbors
//! up to a depth), and leaves the views out.  Foreign keys to tables left out are dropped from the
//! picture so the model stays whole in itself.

use std::collections::BTreeSet;

use ccl::db::schema::{Schema, TableInfo, TableKind, split_table_name};

use super::file::{ModelFile, ModelFilter, ModelView};
use crate::sqltools::ddl::{self, TableDef};
use crate::sqltools::dialect::Dialect;
use crate::sqltools::objects::{self, Objects};

/// Whether `text` matches the glob `pattern` (`*` any run, `?` one character), without case.
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// `list` (patterns separated by commas, semicolons or spaces; `!pattern` leaves matches out)
/// allows `text`: some pattern matches it (or there are none to match) and no `!` pattern does.
pub fn allows(list: &str, text: &str) -> bool {
    let tokens: Vec<&str> = list
        .split([',', ';', ' '])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    let (neg, pos): (Vec<&str>, Vec<&str>) = tokens.into_iter().partition(|t| t.starts_with('!'));
    (pos.is_empty() || pos.iter().any(|p| glob(p, text)))
        && !neg.iter().any(|n| glob(&n[1..], text))
}

/// A database cut down by a filter.
#[derive(Clone, Debug, Default)]
pub struct Filtered {
    pub schema: Schema,
    pub objects: Objects,
    pub total: usize,
    /// Foreign keys left out because they point to a table that is.
    pub hidden_keys: usize,
}

impl Filtered {
    pub fn summary(&self) -> String {
        let views = self
            .schema
            .tables
            .iter()
            .filter(|t| t.kind == TableKind::View)
            .count();
        let mut s = format!(
            "{} of {} tables and views ({} view(s))",
            self.schema.tables.len(),
            self.total,
            views
        );
        if self.hidden_keys > 0 {
            s.push_str(&format!(
                "; {} foreign key(s) to tables left out are not shown",
                self.hidden_keys
            ));
        }
        s
    }
}

fn is_table(t: &TableInfo, name: &str) -> bool {
    t.name.eq_ignore_ascii_case(name) || t.qualified_name().eq_ignore_ascii_case(name)
}

fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The part of `schema` and `objects` that `f` lets through.
pub fn apply(schema: &Schema, objs: &Objects, f: &ModelFilter) -> Result<Filtered, String> {
    let passes = |t: &TableInfo| {
        (t.schema.is_empty() || allows(&f.schemas, &t.schema))
            && allows(&f.names, &t.name)
            && (f.views || t.kind == TableKind::Table)
    };
    let mut keep: Vec<bool> = schema.tables.iter().map(passes).collect();
    if !f.focus.trim().is_empty() {
        let Some(start) = schema
            .tables
            .iter()
            .position(|t| is_table(t, f.focus.trim()))
        else {
            return Err(format!(
                "There is no table {} in this database.",
                f.focus.trim()
            ));
        };
        let links = |i: usize| -> Vec<usize> {
            let t = &schema.tables[i];
            let mut out: Vec<usize> = schema
                .tables
                .iter()
                .enumerate()
                .filter(|(j, o)| {
                    *j != i
                        && (t
                            .foreign_keys
                            .iter()
                            .any(|k| o.name.eq_ignore_ascii_case(&k.ref_table))
                            || o.foreign_keys
                                .iter()
                                .any(|k| t.name.eq_ignore_ascii_case(&k.ref_table)))
                })
                .map(|(j, _)| j)
                .collect();
            // A view reads the tables its text names.
            let body = |x: &TableInfo| {
                objs.views
                    .iter()
                    .find(|v| v.name.eq_ignore_ascii_case(&x.name))
                    .map(|v| words(&v.body))
                    .unwrap_or_default()
            };
            if t.kind == TableKind::View {
                let w = body(t);
                out.extend(
                    schema
                        .tables
                        .iter()
                        .enumerate()
                        .filter(|(j, o)| *j != i && w.contains(&o.name.to_lowercase()))
                        .map(|(j, _)| j),
                );
            } else {
                out.extend(
                    schema
                        .tables
                        .iter()
                        .enumerate()
                        .filter(|(j, o)| {
                            *j != i
                                && o.kind == TableKind::View
                                && body(o).contains(&t.name.to_lowercase())
                        })
                        .map(|(j, _)| j),
                );
            }
            out
        };
        let mut reach = vec![usize::MAX; schema.tables.len()];
        reach[start] = 0;
        let mut queue = std::collections::VecDeque::from([start]);
        while let Some(i) = queue.pop_front() {
            if reach[i] >= f.depth {
                continue;
            }
            for j in links(i) {
                if reach[j] == usize::MAX {
                    reach[j] = reach[i] + 1;
                    queue.push_back(j);
                }
            }
        }
        for (i, k) in keep.iter_mut().enumerate() {
            *k = *k && reach[i] != usize::MAX || i == start;
        }
    }
    let kept: Vec<&TableInfo> = schema
        .tables
        .iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .map(|(t, _)| t)
        .collect();
    let mut hidden = 0;
    let tables: Vec<TableInfo> = kept
        .iter()
        .map(|t| {
            let mut t = (*t).clone();
            let before = t.foreign_keys.len();
            t.foreign_keys.retain(|k| {
                kept.iter()
                    .any(|o| o.name.eq_ignore_ascii_case(&k.ref_table))
            });
            hidden += before - t.foreign_keys.len();
            t
        })
        .collect();
    let has = |name: &str| {
        tables
            .iter()
            .any(|t| t.name.eq_ignore_ascii_case(&split_table_name(name).1))
    };
    let objects = Objects {
        views: objs
            .views
            .iter()
            .filter(|v| {
                tables
                    .iter()
                    .any(|t| t.kind == TableKind::View && t.name.eq_ignore_ascii_case(&v.name))
            })
            .cloned()
            .collect(),
        triggers: objs
            .triggers
            .iter()
            .filter(|t| has(&t.table))
            .cloned()
            .collect(),
        types: objs.types.clone(),
        indexes: objs
            .indexes
            .iter()
            .filter(|i| has(&i.table))
            .cloned()
            .collect(),
    };
    Ok(Filtered {
        schema: Schema { tables },
        objects,
        total: schema.tables.len(),
        hidden_keys: hidden,
    })
}

/// The views of `schema` with their text and columns, as the model keeps them.
pub fn views_of(schema: &Schema, objs: &Objects) -> Vec<ModelView> {
    schema
        .tables
        .iter()
        .filter(|t| t.kind == TableKind::View)
        .map(|t| {
            let def = objs
                .views
                .iter()
                .find(|v| v.name.eq_ignore_ascii_case(&t.name));
            ModelView {
                schema: t.schema.clone(),
                name: t.name.clone(),
                body: def.map(|v| v.body.clone()).unwrap_or_default(),
                materialized: def.is_some_and(|v| v.materialized),
                columns: t
                    .columns
                    .iter()
                    .map(|c| (c.name.clone(), c.data_type.clone()))
                    .collect(),
            }
        })
        .collect()
}

/// The model of a filtered database read from `source`, a database of dialect `d`.
pub fn model_of(
    name: &str,
    source: &str,
    d: Dialect,
    filtered: &Filtered,
    filter: &ModelFilter,
) -> ModelFile {
    let mut defs: Vec<TableDef> = ddl::defs_of(&filtered.schema);
    objects::apply_index_options(&mut defs, &filtered.objects);
    let mut m = ModelFile::new(name, d).with_tables(&defs);
    m.source = source.to_string();
    m.filter = filter.clone();
    m.views = views_of(&filtered.schema, &filtered.objects);
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::db::FieldKind;
    use ccl::db::schema::{ColumnInfo, ForeignKey};

    fn table(schema: &str, name: &str, refs: &[&str]) -> TableInfo {
        TableInfo {
            schema: schema.into(),
            name: name.into(),
            columns: vec![ColumnInfo {
                name: "id".into(),
                data_type: "integer".into(),
                kind: FieldKind::Integer,
                nullable: false,
                default: None,
                auto_increment: false,
            }],
            primary_key: vec!["id".into()],
            foreign_keys: refs
                .iter()
                .map(|r| ForeignKey {
                    columns: vec!["id".into()],
                    ref_table: r.to_string(),
                    ref_columns: vec!["id".into()],
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    fn shop() -> Schema {
        let mut v = table("public", "v_sales", &[]);
        v.kind = TableKind::View;
        Schema {
            tables: vec![
                table("public", "customers", &[]),
                table("public", "orders", &["customers"]),
                table("public", "order_items", &["orders", "products"]),
                table("public", "products", &[]),
                table("audit", "log", &[]),
                table("public", "tmp_scratch", &[]),
                v,
            ],
        }
    }

    fn names(f: &Filtered) -> Vec<&str> {
        f.schema.tables.iter().map(|t| t.name.as_str()).collect()
    }

    #[test]
    fn globs_and_pattern_lists() {
        assert!(
            glob("ord*", "Orders")
                && glob("o?ders", "orders")
                && glob("*", "")
                && !glob("ord", "orders")
                && glob("*_items", "order_items")
        );
        assert!(
            allows("", "x")
                && allows("a*, b*", "bee")
                && !allows("a*", "bee")
                && !allows("!tmp_*", "tmp_x")
                && allows("!tmp_*", "orders")
        );
        assert!(!allows("o*, !order_items", "order_items") && allows("o*, !order_items", "orders"));
    }

    #[test]
    fn schema_name_and_view_filters() {
        let all = ModelFilter {
            views: true,
            ..Default::default()
        };
        assert_eq!(
            apply(&shop(), &Objects::default(), &all)
                .unwrap()
                .schema
                .tables
                .len(),
            7
        );
        let f = ModelFilter {
            schemas: "public".into(),
            names: "!tmp_*".into(),
            views: false,
            ..Default::default()
        };
        let r = apply(&shop(), &Objects::default(), &f).unwrap();
        assert_eq!(
            names(&r),
            ["customers", "orders", "order_items", "products"]
        );
        assert_eq!(r.total, 7);
        let f = ModelFilter {
            names: "orders, order_*".into(),
            ..Default::default()
        };
        let r = apply(&shop(), &Objects::default(), &f).unwrap();
        assert_eq!(names(&r), ["orders", "order_items"]);
        // order_items -> products and orders -> customers point out of the cut.
        assert_eq!(r.hidden_keys, 2);
        assert!(
            r.schema
                .tables
                .iter()
                .all(|t| t.foreign_keys.iter().all(|k| k.ref_table == "orders"))
        );
        assert!(r.summary().contains("2 foreign key(s)"));
    }

    #[test]
    fn the_neighbours_of_one_table() {
        let f = ModelFilter {
            focus: "orders".into(),
            depth: 1,
            views: true,
            ..Default::default()
        };
        assert_eq!(
            names(&apply(&shop(), &Objects::default(), &f).unwrap()),
            ["customers", "orders", "order_items"]
        );
        let f = ModelFilter {
            focus: "orders".into(),
            depth: 2,
            views: true,
            ..Default::default()
        };
        assert_eq!(
            names(&apply(&shop(), &Objects::default(), &f).unwrap()),
            ["customers", "orders", "order_items", "products"]
        );
        let f = ModelFilter {
            focus: "orders".into(),
            depth: 0,
            ..Default::default()
        };
        assert_eq!(
            names(&apply(&shop(), &Objects::default(), &f).unwrap()),
            ["orders"]
        );
        let f = ModelFilter {
            focus: "nope".into(),
            depth: 1,
            ..Default::default()
        };
        assert!(apply(&shop(), &Objects::default(), &f).is_err());
    }

    #[test]
    fn views_join_the_picture_through_the_tables_they_read() {
        let mut objs = Objects::default();
        objs.views.push(crate::sqltools::ddl::ViewDef {
            schema: "public".into(),
            name: "v_sales".into(),
            body: "SELECT * FROM orders".into(),
            materialized: false,
        });
        let f = ModelFilter {
            focus: "orders".into(),
            depth: 1,
            views: true,
            ..Default::default()
        };
        let r = apply(&shop(), &objs, &f).unwrap();
        assert!(names(&r).contains(&"v_sales"));
        let m = model_of("Shop", "main", Dialect::Postgres, &r, &f);
        assert_eq!(m.views.len(), 1);
        assert_eq!(m.views[0].body, "SELECT * FROM orders");
        assert_eq!(m.tables.len(), 3);
        assert_eq!(m.source, "main");
    }
}
