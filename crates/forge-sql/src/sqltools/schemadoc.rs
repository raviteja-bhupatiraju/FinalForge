//! The schema documented: Markdown with a Mermaid entity relationship diagram, a section for
//! each table (columns, keys, indexes, foreign keys) and a list of the views.  Made from what
//! the database says about itself, so it never has to be written twice.

use ccl::db::schema::{Schema, TableInfo, TableKind};

use super::ddl;

fn mermaid_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("t_{s}")
    } else {
        s
    }
}

fn mermaid_type(decl: &str) -> String {
    let t = ddl::norm_type(decl);
    let t: String = t
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if t.is_empty() { "unknown".into() } else { t }
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// The Mermaid `erDiagram` of the tables.
pub fn mermaid(schema: &Schema) -> String {
    let mut out = String::from("erDiagram\n");
    let tables: Vec<&TableInfo> = schema
        .tables
        .iter()
        .filter(|t| t.kind == TableKind::Table)
        .collect();
    for t in &tables {
        out.push_str(&format!("    {} {{\n", mermaid_name(&t.qualified_name())));
        for c in &t.columns {
            let pk = t
                .primary_key
                .iter()
                .any(|k| k.eq_ignore_ascii_case(&c.name));
            let fk = t
                .foreign_keys
                .iter()
                .any(|f| f.columns.iter().any(|k| k.eq_ignore_ascii_case(&c.name)));
            let key = match (pk, fk) {
                (true, true) => " PK, FK",
                (true, false) => " PK",
                (false, true) => " FK",
                _ => "",
            };
            out.push_str(&format!(
                "        {} {}{key}\n",
                mermaid_type(&c.data_type),
                mermaid_name(&c.name)
            ));
        }
        out.push_str("    }\n");
    }
    for r in schema.relationships() {
        let optional = schema.table(&r.from_table).is_some_and(|t| {
            r.from_columns
                .iter()
                .any(|c| t.column(c).is_some_and(|c| c.nullable))
        });
        let master = if optional { "|o" } else { "||" };
        out.push_str(&format!(
            "    {} {master}--o{{ {} : \"{}\"\n",
            mermaid_name(&r.to_table),
            mermaid_name(&r.from_table),
            r.from_columns.join(", ")
        ));
    }
    out
}

/// The whole document.  `title` heads it.
pub fn markdown(schema: &Schema, title: &str) -> String {
    let mut out = format!("# {title}\n\n");
    let tables: Vec<&TableInfo> = schema
        .tables
        .iter()
        .filter(|t| t.kind == TableKind::Table)
        .collect();
    let views: Vec<&TableInfo> = schema
        .tables
        .iter()
        .filter(|t| t.kind == TableKind::View)
        .collect();
    out.push_str(&format!(
        "{} table(s) and {} view(s).\n\n",
        tables.len(),
        views.len()
    ));
    if !tables.is_empty() {
        out.push_str("## Diagram\n\n```mermaid\n");
        out.push_str(&mermaid(schema));
        out.push_str("```\n\n## Tables\n\n");
        for t in &tables {
            out.push_str(&format!(
                "- [{0}](#{1})\n",
                t.qualified_name(),
                anchor(&t.qualified_name())
            ));
        }
        out.push('\n');
    }
    for t in &tables {
        out.push_str(&format!("### {}\n\n", t.qualified_name()));
        out.push_str("| Column | Type | Null | Default | Key |\n|---|---|---|---|---|\n");
        for c in &t.columns {
            let pk = t
                .primary_key
                .iter()
                .any(|k| k.eq_ignore_ascii_case(&c.name));
            let fk: Vec<String> = t
                .foreign_keys
                .iter()
                .filter(|f| f.columns.iter().any(|k| k.eq_ignore_ascii_case(&c.name)))
                .map(|f| format!("FK to {}", f.ref_table))
                .collect();
            let mut key = Vec::new();
            if pk {
                key.push("PK".to_string());
            }
            key.extend(fk);
            if c.auto_increment {
                key.push("auto".into());
            }
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                cell(&c.name),
                cell(&c.data_type),
                if c.nullable { "yes" } else { "no" },
                cell(c.default.as_deref().unwrap_or("")),
                key.join(", ")
            ));
        }
        out.push('\n');
        let indexes: Vec<_> = t
            .indexes
            .iter()
            .filter(|i| !i.primary && !i.columns.is_empty())
            .collect();
        if !indexes.is_empty() {
            out.push_str("Indexes:\n\n");
            for i in indexes {
                out.push_str(&format!(
                    "- `{}` ({}){}\n",
                    i.name,
                    i.columns.join(", "),
                    if i.unique { ", unique" } else { "" }
                ));
            }
            out.push('\n');
        }
        if !t.foreign_keys.is_empty() {
            out.push_str("Foreign keys:\n\n");
            for f in &t.foreign_keys {
                let mut s = format!(
                    "- ({}) refers to `{}` ({})",
                    f.columns.join(", "),
                    f.ref_table,
                    f.ref_columns.join(", ")
                );
                for (what, a) in [("delete", &f.on_delete), ("update", &f.on_update)] {
                    if !a.is_empty() && !a.eq_ignore_ascii_case("NO ACTION") {
                        s.push_str(&format!(", on {what} {}", a.to_ascii_lowercase()));
                    }
                }
                out.push_str(&s);
                out.push('\n');
            }
            out.push('\n');
        }
    }
    if !views.is_empty() {
        out.push_str("## Views\n\n");
        for v in views {
            out.push_str(&format!(
                "- `{}`: {}\n",
                v.qualified_name(),
                v.columns
                    .iter()
                    .map(|c| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    out
}

fn anchor(name: &str) -> String {
    name.to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c == ' ' {
                '-'
            } else {
                '\0'
            }
        })
        .filter(|c| *c != '\0')
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::db::FieldKind;
    use ccl::db::schema::{ColumnInfo, ForeignKey};

    #[test]
    fn the_document_has_a_diagram_and_a_section_for_each_table() {
        let col = |n: &str, t: &str, null: bool| ColumnInfo {
            name: n.into(),
            data_type: t.into(),
            kind: FieldKind::Text,
            nullable: null,
            default: None,
            auto_increment: false,
        };
        let customers = TableInfo {
            name: "customers".into(),
            columns: vec![col("id", "integer", false), col("name", "text", true)],
            primary_key: vec!["id".into()],
            ..Default::default()
        };
        let orders = TableInfo {
            name: "orders".into(),
            columns: vec![
                col("id", "integer", false),
                col("customer_id", "integer", false),
            ],
            primary_key: vec!["id".into()],
            foreign_keys: vec![ForeignKey {
                columns: vec!["customer_id".into()],
                ref_table: "customers".into(),
                ref_columns: vec!["id".into()],
                on_delete: "CASCADE".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let s = Schema {
            tables: vec![customers, orders],
        };
        let md = markdown(&s, "Shop");
        assert!(
            md.starts_with("# Shop\n\n2 table(s) and 0 view(s)."),
            "{md}"
        );
        assert!(md.contains("```mermaid\nerDiagram\n"));
        assert!(
            md.contains("customers ||--o{ orders : \"customer_id\""),
            "{md}"
        );
        assert!(md.contains("integer customer_id FK"));
        assert!(
            md.contains("### orders")
                && md.contains("| customer_id | integer | no |  | FK to customers |")
        );
        assert!(md.contains("- (customer_id) refers to `customers` (id), on delete cascade"));
    }
}
