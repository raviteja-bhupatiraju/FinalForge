//! The navigator's pictures: one bundled (Lucide) icon per kind of node, drawn sharp at any DPI,
//! and for a column a data-type glyph plus a role mark (key, foreign key, unique, indexed, not
//! null, nullable).  Colors are mid-tones that read on light and dark styles; the plain glyphs
//! follow the text color.

use crate::designer::dbmodule::DbEngine;
use ccl::db::schema::{ColumnInfo, TableInfo};

/// The picture of a node (the position in [`SPECS`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Ic {
    Sqlite,
    Postgres,
    MySql,
    Odbc,
    Folder,
    Favorites,
    Error,
    TablesFolder,
    ViewsFolder,
    IndexesFolder,
    SequencesFolder,
    RoutinesFolder,
    TriggersFolder,
    Table,
    View,
    MatView,
    Index,
    Sequence,
    Routine,
    Trigger,
    ForeignKey,
    TInt,
    TText,
    TReal,
    TDateTime,
    TBool,
    TBlob,
    TJson,
    TUuid,
    TOther,
}

/// The icon specs, in [`Ic`] order (`name|color`; no color: the text color).
pub const SPECS: &[(Ic, &str)] = &[
    (Ic::Sqlite, "database|#4A9FD8"),
    (Ic::Postgres, "server|#5B7FBF"),
    (Ic::MySql, "hard-drive|#E48B2D"),
    (Ic::Odbc, "plug"),
    (Ic::Folder, "folder"),
    (Ic::Favorites, "star|#E0B000"),
    (Ic::Error, "ban|#D0503C"),
    (Ic::TablesFolder, "folder|#4A8FE7"),
    (Ic::ViewsFolder, "folder|#9B6BDF"),
    (Ic::IndexesFolder, "folder|#3FA66B"),
    (Ic::SequencesFolder, "folder"),
    (Ic::RoutinesFolder, "folder|#D6609A"),
    (Ic::TriggersFolder, "folder|#E8912D"),
    (Ic::Table, "table|#4A8FE7"),
    (Ic::View, "eye|#9B6BDF"),
    (Ic::MatView, "layers|#9B6BDF"),
    (Ic::Index, "arrow-down-up|#3FA66B"),
    (Ic::Sequence, "list-ordered"),
    (Ic::Routine, "square-function|#D6609A"),
    (Ic::Trigger, "zap|#E8912D"),
    (Ic::ForeignKey, "link-2|#4A8FE7"),
    (Ic::TInt, "hash"),
    (Ic::TText, "type"),
    (Ic::TReal, "percent"),
    (Ic::TDateTime, "calendar-clock"),
    (Ic::TBool, "toggle-left"),
    (Ic::TBlob, "binary"),
    (Ic::TJson, "braces"),
    (Ic::TUuid, "fingerprint-pattern"),
    (Ic::TOther, "circle-small"),
];

impl Ic {
    pub fn index(self) -> i32 {
        self as i32
    }
    pub fn of_engine(e: Option<DbEngine>) -> Ic {
        match e {
            Some(DbEngine::Sqlite) | None => Ic::Sqlite,
            Some(DbEngine::Postgres) => Ic::Postgres,
            Some(DbEngine::MySql) => Ic::MySql,
            Some(DbEngine::Odbc) => Ic::Odbc,
        }
    }
}

/// The role mark of a column, strongest first (the state image).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    PrimaryKey,
    ForeignKey,
    Unique,
    Indexed,
    NotNull,
    Nullable,
}

pub const ROLE_SPECS: &[(Role, &str)] = &[
    (Role::PrimaryKey, "key-round|#D9A21B"),
    (Role::ForeignKey, "link|#4A8FE7"),
    (Role::Unique, "diamond|#9B6BDF"),
    (Role::Indexed, "list-ordered|#3FA66B"),
    (Role::NotNull, "asterisk|#D0503C"),
    (Role::Nullable, "minus"),
];

impl Role {
    pub fn index(self) -> i32 {
        self as i32
    }
    pub fn caption(self) -> &'static str {
        match self {
            Role::PrimaryKey => "primary key",
            Role::ForeignKey => "foreign key",
            Role::Unique => "unique",
            Role::Indexed => "indexed",
            Role::NotNull => "not null",
            Role::Nullable => "nullable",
        }
    }
}

/// The role of column `c` of `t`.
pub fn role_of(t: &TableInfo, c: &ColumnInfo) -> Role {
    let is = |n: &String| n.eq_ignore_ascii_case(&c.name);
    if t.primary_key.iter().any(is) {
        Role::PrimaryKey
    } else if t.foreign_keys.iter().any(|f| f.columns.iter().any(is)) {
        Role::ForeignKey
    } else if t
        .indexes
        .iter()
        .any(|i| i.unique && i.columns.len() == 1 && i.columns.iter().any(is))
    {
        Role::Unique
    } else if t.indexes.iter().any(|i| i.columns.iter().any(is)) {
        Role::Indexed
    } else if !c.nullable {
        Role::NotNull
    } else {
        Role::Nullable
    }
}

/// The glyph of a declared data type.
pub fn type_icon(data_type: &str) -> Ic {
    let t = data_type.trim().to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if has(&["uuid", "guid", "uniqueidentifier"]) {
        Ic::TUuid
    } else if has(&["json"]) {
        Ic::TJson
    } else if has(&["bool"]) || t == "bit" || t.starts_with("bit(") || t == "tinyint(1)" {
        Ic::TBool
    } else if has(&["blob", "bytea", "binary", "image"]) {
        Ic::TBlob
    } else if has(&["date", "time", "interval"]) {
        Ic::TDateTime
    } else if has(&["int", "serial"]) && !has(&["point", "interval"]) {
        Ic::TInt
    } else if has(&[
        "real", "float", "double", "numeric", "decimal", "number", "money",
    ]) {
        Ic::TReal
    } else if has(&["char", "text", "string", "clob", "name", "enum", "xml"]) {
        Ic::TText
    } else {
        Ic::TOther
    }
}

/// The picture of an object kind by the names the navigator's groups use.
pub fn folder_icon(kind: &str) -> Ic {
    match kind {
        "Tables" => Ic::TablesFolder,
        "Views" => Ic::ViewsFolder,
        "Index" => Ic::IndexesFolder,
        "Sequence" => Ic::SequencesFolder,
        "Routine" => Ic::RoutinesFolder,
        "Trigger" => Ic::TriggersFolder,
        _ => Ic::Folder,
    }
}

pub fn object_icon(kind: &str) -> Ic {
    match kind {
        "Index" => Ic::Index,
        "Sequence" => Ic::Sequence,
        "Routine" => Ic::Routine,
        "Trigger" => Ic::Trigger,
        _ => Ic::Folder,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_follow_the_enums_and_every_icon_exists() {
        ccl::icons::register_all();
        for (i, (ic, spec)) in SPECS.iter().enumerate() {
            assert_eq!(ic.index() as usize, i, "{spec}");
            assert!(
                ccl::icons::Icon::parse(spec)
                    .and_then(|x| x.data())
                    .is_some(),
                "icon {spec} exists"
            );
        }
        for (i, (r, spec)) in ROLE_SPECS.iter().enumerate() {
            assert_eq!(r.index() as usize, i, "{spec}");
            assert!(
                ccl::icons::Icon::parse(spec)
                    .and_then(|x| x.data())
                    .is_some(),
                "icon {spec} exists"
            );
        }
    }

    #[test]
    fn data_types_get_their_glyph() {
        let cases = [
            ("INTEGER", Ic::TInt),
            ("bigint", Ic::TInt),
            ("serial", Ic::TInt),
            ("varchar(60)", Ic::TText),
            ("TEXT", Ic::TText),
            ("numeric(10,2)", Ic::TReal),
            ("DOUBLE PRECISION", Ic::TReal),
            ("timestamp with time zone", Ic::TDateTime),
            ("date", Ic::TDateTime),
            ("interval", Ic::TDateTime),
            ("boolean", Ic::TBool),
            ("BLOB", Ic::TBlob),
            ("bytea", Ic::TBlob),
            ("jsonb", Ic::TJson),
            ("uuid", Ic::TUuid),
            ("point", Ic::TOther),
            ("", Ic::TOther),
        ];
        for (t, want) in cases {
            assert_eq!(type_icon(t), want, "{t}");
        }
    }

    #[test]
    fn every_node_and_role_icon_has_a_terminal_symbol() {
        for spec in SPECS
            .iter()
            .map(|(_, s)| s)
            .chain(ROLE_SPECS.iter().map(|(_, s)| s))
        {
            assert!(ccl::comctrls::cell_icons::glyph(spec).is_some(), "{spec}");
        }
    }
}
