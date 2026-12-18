//! The SQL dialects the tools know: how each quotes names, which words are keywords and
//! which functions it offers.  The lists are for completion and formatting, not a grammar:
//! the parser accepts the common superset.

/// A dialect of SQL.  `Generic` is what an ODBC connection of unknown origin gets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Dialect {
    #[default]
    Generic,
    Sqlite,
    Postgres,
    MySql,
    DuckDb,
}

impl Dialect {
    /// The dialect of a connection's engine (`"sqlite"`, `"postgres"`, `"mysql"`, `"duckdb"`,
    /// `"odbc"`; the component class names `SQLiteConnection`... work too).
    pub fn from_engine(engine: &str) -> Dialect {
        let e = engine.to_ascii_lowercase();
        if e.contains("sqlite") {
            Dialect::Sqlite
        } else if e.contains("postgres") || e == "pg" {
            Dialect::Postgres
        } else if e.contains("mysql") || e.contains("maria") {
            Dialect::MySql
        } else if e.contains("duck") {
            Dialect::DuckDb
        } else {
            Dialect::Generic
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Dialect::Generic => "SQL",
            Dialect::Sqlite => "SQLite",
            Dialect::Postgres => "PostgreSQL",
            Dialect::MySql => "MySQL",
            Dialect::DuckDb => "DuckDB",
        }
    }

    /// `name` quoted the way the dialect quotes identifiers (only when it needs it, unless `always`).
    pub fn quote_ident(self, name: &str, always: bool) -> String {
        let plain = !name.is_empty()
            && name
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !super::reserved::needs_quotes(name, self);
        let lower_ok = match self {
            // PostgreSQL and DuckDB fold unquoted names to lower case.
            Dialect::Postgres | Dialect::DuckDb => name.chars().all(|c| !c.is_ascii_uppercase()),
            _ => true,
        };
        if plain && lower_ok && !always {
            return name.to_string();
        }
        match self {
            Dialect::MySql => format!("`{}`", name.replace('`', "``")),
            _ => format!("\"{}\"", name.replace('"', "\"\"")),
        }
    }

    /// Whether `[name]` quotes an identifier (SQLite and T-SQL through ODBC).
    pub fn brackets_quote(self) -> bool {
        matches!(self, Dialect::Sqlite | Dialect::Generic)
    }

    /// Whether `# ...` starts a comment.
    pub fn hash_comments(self) -> bool {
        self == Dialect::MySql
    }

    /// Whether block comments nest.
    pub fn nested_block_comments(self) -> bool {
        matches!(self, Dialect::Postgres | Dialect::DuckDb)
    }

    /// Whether `\` escapes inside a plain string literal.
    pub fn backslash_escapes(self) -> bool {
        self == Dialect::MySql
    }

    /// Whether `E'...'` is a string where `\` escapes (PostgreSQL's escape strings; DuckDB has
    /// them too, and an ODBC source of unknown origin may be PostgreSQL).
    pub fn escape_strings(self) -> bool {
        matches!(self, Dialect::Postgres | Dialect::DuckDb | Dialect::Generic)
    }

    /// Whether `$tag$ ... $tag$` is a string.
    pub fn dollar_quotes(self) -> bool {
        matches!(self, Dialect::Postgres | Dialect::DuckDb)
    }

    /// The functions this dialect offers: `(name, signature, what it does)`.
    pub fn functions(self) -> Vec<(&'static str, &'static str, &'static str)> {
        let mut out: Vec<_> = COMMON_FUNCTIONS.to_vec();
        let extra: &[(&str, &str, &str)] = match self {
            Dialect::Sqlite => SQLITE_FUNCTIONS,
            Dialect::Postgres => POSTGRES_FUNCTIONS,
            Dialect::MySql => MYSQL_FUNCTIONS,
            Dialect::DuckDb => DUCKDB_FUNCTIONS,
            Dialect::Generic => &[],
        };
        out.extend_from_slice(extra);
        out
    }
}

/// Whether `word` is an SQL keyword (any dialect's), for completion and highlighting; whether a
/// name needs quotes is [`super::reserved::needs_quotes`].
pub fn is_keyword(word: &str) -> bool {
    let w = word.to_ascii_uppercase();
    KEYWORDS.binary_search(&w.as_str()).is_ok()
}

/// Whether `word` cannot be an alias or a bare name without quotes: the words that start or
/// continue a clause.
pub fn is_reserved(word: &str) -> bool {
    let w = word.to_ascii_uppercase();
    RESERVED.binary_search(&w.as_str()).is_ok()
}

/// Whether `word` names a type (for the `::type` and `CAST(x AS type)` forms).
pub fn is_type_word(word: &str) -> bool {
    let w = word.to_ascii_uppercase();
    TYPE_WORDS.binary_search(&w.as_str()).is_ok()
}

/// The keywords completion offers, sorted.
pub fn keywords() -> &'static [&'static str] {
    KEYWORDS
}

/// The type names completion offers.
pub fn type_names(d: Dialect) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = vec![
        "INTEGER",
        "BIGINT",
        "SMALLINT",
        "TEXT",
        "VARCHAR",
        "CHAR",
        "BOOLEAN",
        "DATE",
        "TIME",
        "TIMESTAMP",
        "NUMERIC",
        "DECIMAL",
        "REAL",
        "DOUBLE PRECISION",
        "BLOB",
    ];
    match d {
        Dialect::Postgres => v.extend([
            "SERIAL",
            "BIGSERIAL",
            "UUID",
            "JSONB",
            "JSON",
            "BYTEA",
            "TIMESTAMPTZ",
            "INTERVAL",
            "MONEY",
        ]),
        Dialect::MySql => v.extend([
            "TINYINT",
            "MEDIUMINT",
            "DATETIME",
            "LONGTEXT",
            "MEDIUMTEXT",
            "JSON",
            "ENUM",
            "YEAR",
            "LONGBLOB",
        ]),
        Dialect::DuckDb => v.extend([
            "UUID",
            "JSON",
            "HUGEINT",
            "UBIGINT",
            "TIMESTAMPTZ",
            "INTERVAL",
            "LIST",
            "STRUCT",
            "MAP",
        ]),
        Dialect::Sqlite => v.extend(["NUMERIC", "ANY"]),
        Dialect::Generic => {}
    }
    v
}

// Sorted (binary search).
static KEYWORDS: &[&str] = &[
    "ABORT",
    "ADD",
    "AFTER",
    "ALL",
    "ALTER",
    "ANALYZE",
    "AND",
    "ANY",
    "AS",
    "ASC",
    "ATTACH",
    "AUTOINCREMENT",
    "BEFORE",
    "BEGIN",
    "BETWEEN",
    "BY",
    "CASCADE",
    "CASE",
    "CAST",
    "CHECK",
    "COLLATE",
    "COLUMN",
    "COMMIT",
    "CONFLICT",
    "CONSTRAINT",
    "CREATE",
    "CROSS",
    "CURRENT",
    "CURRENT_DATE",
    "CURRENT_TIME",
    "CURRENT_TIMESTAMP",
    "DATABASE",
    "DEFAULT",
    "DEFERRABLE",
    "DEFERRED",
    "DELETE",
    "DESC",
    "DETACH",
    "DISTINCT",
    "DO",
    "DROP",
    "EACH",
    "ELSE",
    "END",
    "ESCAPE",
    "EXCEPT",
    "EXCLUDE",
    "EXCLUSIVE",
    "EXISTS",
    "EXPLAIN",
    "FAIL",
    "FALSE",
    "FETCH",
    "FILTER",
    "FIRST",
    "FOLLOWING",
    "FOR",
    "FOREIGN",
    "FROM",
    "FULL",
    "GLOB",
    "GROUP",
    "GROUPS",
    "HAVING",
    "IF",
    "IGNORE",
    "ILIKE",
    "IMMEDIATE",
    "IN",
    "INDEX",
    "INDEXED",
    "INITIALLY",
    "INNER",
    "INSERT",
    "INSTEAD",
    "INTERSECT",
    "INTO",
    "IS",
    "ISNULL",
    "JOIN",
    "KEY",
    "LAST",
    "LATERAL",
    "LEFT",
    "LIKE",
    "LIMIT",
    "MATCH",
    "MATERIALIZED",
    "NATURAL",
    "NO",
    "NOT",
    "NOTHING",
    "NOTNULL",
    "NULL",
    "NULLS",
    "OF",
    "OFFSET",
    "ON",
    "OR",
    "ORDER",
    "OTHERS",
    "OUTER",
    "OVER",
    "PARTITION",
    "PLAN",
    "PRAGMA",
    "PRECEDING",
    "PRIMARY",
    "QUALIFY",
    "QUERY",
    "RAISE",
    "RANGE",
    "RECURSIVE",
    "REFERENCES",
    "REGEXP",
    "REINDEX",
    "RELEASE",
    "RENAME",
    "REPLACE",
    "RESTRICT",
    "RETURNING",
    "RIGHT",
    "ROLLBACK",
    "ROW",
    "ROWS",
    "SAVEPOINT",
    "SELECT",
    "SET",
    "SIMILAR",
    "TABLE",
    "TEMP",
    "TEMPORARY",
    "THEN",
    "TIES",
    "TO",
    "TRANSACTION",
    "TRIGGER",
    "TRUE",
    "UNBOUNDED",
    "UNION",
    "UNIQUE",
    "UPDATE",
    "USING",
    "VACUUM",
    "VALUES",
    "VIEW",
    "VIRTUAL",
    "WHEN",
    "WHERE",
    "WINDOW",
    "WITH",
    "WITHOUT",
];

// Words that cannot be an unquoted alias: they start or continue a clause.  Sorted.
static RESERVED: &[&str] = &[
    "ALL",
    "AND",
    "AS",
    "ASC",
    "BETWEEN",
    "BY",
    "CASE",
    "CROSS",
    "DESC",
    "DISTINCT",
    "ELSE",
    "END",
    "EXCEPT",
    "FETCH",
    "FOR",
    "FROM",
    "FULL",
    "GROUP",
    "HAVING",
    "ILIKE",
    "IN",
    "INNER",
    "INTERSECT",
    "INTO",
    "IS",
    "ISNULL",
    "JOIN",
    "LEFT",
    "LIKE",
    "LIMIT",
    "NATURAL",
    "NOT",
    "NOTNULL",
    "OFFSET",
    "ON",
    "OR",
    "ORDER",
    "OUTER",
    "OVER",
    "QUALIFY",
    "RETURNING",
    "RIGHT",
    "SELECT",
    "SET",
    "THEN",
    "UNION",
    "USING",
    "VALUES",
    "WHEN",
    "WHERE",
    "WINDOW",
    "WITH",
];

static TYPE_WORDS: &[&str] = &[
    "BIGINT",
    "BIGSERIAL",
    "BIT",
    "BLOB",
    "BOOL",
    "BOOLEAN",
    "BYTEA",
    "CHAR",
    "CHARACTER",
    "CLOB",
    "DATE",
    "DATETIME",
    "DEC",
    "DECIMAL",
    "DOUBLE",
    "FLOAT",
    "HUGEINT",
    "INT",
    "INT2",
    "INT4",
    "INT8",
    "INTEGER",
    "INTERVAL",
    "JSON",
    "JSONB",
    "MONEY",
    "NCHAR",
    "NUMERIC",
    "NVARCHAR",
    "REAL",
    "SERIAL",
    "SMALLINT",
    "TEXT",
    "TIME",
    "TIMESTAMP",
    "TIMESTAMPTZ",
    "TINYINT",
    "UUID",
    "VARCHAR",
];

static COMMON_FUNCTIONS: &[(&str, &str, &str)] = &[
    ("ABS", "ABS(x)", "Absolute value."),
    ("AVG", "AVG(x)", "Average of the non-null values."),
    ("CAST", "CAST(x AS type)", "Converts a value to a type."),
    (
        "COALESCE",
        "COALESCE(a, b, ...)",
        "The first argument that is not NULL.",
    ),
    (
        "COUNT",
        "COUNT(x)",
        "Number of rows, or of non-null values of x (COUNT(*) counts rows).",
    ),
    ("CURRENT_DATE", "CURRENT_DATE", "Today's date."),
    (
        "CURRENT_TIMESTAMP",
        "CURRENT_TIMESTAMP",
        "The current date and time.",
    ),
    (
        "DENSE_RANK",
        "DENSE_RANK() OVER (...)",
        "Rank without gaps.",
    ),
    (
        "EXISTS",
        "EXISTS (subquery)",
        "True when the subquery returns a row.",
    ),
    (
        "FIRST_VALUE",
        "FIRST_VALUE(x) OVER (...)",
        "The first value of the window.",
    ),
    (
        "LAG",
        "LAG(x [, offset [, default]]) OVER (...)",
        "The value of an earlier row.",
    ),
    (
        "LAST_VALUE",
        "LAST_VALUE(x) OVER (...)",
        "The last value of the window.",
    ),
    (
        "LEAD",
        "LEAD(x [, offset [, default]]) OVER (...)",
        "The value of a later row.",
    ),
    ("LENGTH", "LENGTH(s)", "Length of a string."),
    ("LOWER", "LOWER(s)", "Lower case."),
    ("LTRIM", "LTRIM(s)", "Removes leading spaces."),
    ("MAX", "MAX(x)", "Largest value."),
    ("MIN", "MIN(x)", "Smallest value."),
    ("NULLIF", "NULLIF(a, b)", "NULL when a = b, else a."),
    ("RANK", "RANK() OVER (...)", "Rank with gaps."),
    (
        "REPLACE",
        "REPLACE(s, from, to)",
        "Replaces every occurrence.",
    ),
    ("ROUND", "ROUND(x [, digits])", "Rounds a number."),
    (
        "ROW_NUMBER",
        "ROW_NUMBER() OVER (...)",
        "Number of the row in its window.",
    ),
    ("RTRIM", "RTRIM(s)", "Removes trailing spaces."),
    ("SUBSTR", "SUBSTR(s, start [, length])", "Part of a string."),
    (
        "SUBSTRING",
        "SUBSTRING(s, start [, length])",
        "Part of a string.",
    ),
    ("SUM", "SUM(x)", "Sum of the non-null values."),
    ("TRIM", "TRIM(s)", "Removes leading and trailing spaces."),
    ("UPPER", "UPPER(s)", "Upper case."),
];

static SQLITE_FUNCTIONS: &[(&str, &str, &str)] = &[
    (
        "DATE",
        "DATE(time, modifier, ...)",
        "The date of a time value.",
    ),
    (
        "DATETIME",
        "DATETIME(time, modifier, ...)",
        "Date and time of a time value.",
    ),
    (
        "GROUP_CONCAT",
        "GROUP_CONCAT(x [, separator])",
        "Joins the values into one string.",
    ),
    ("IFNULL", "IFNULL(a, b)", "b when a is NULL."),
    ("IIF", "IIF(cond, a, b)", "a when cond is true, else b."),
    (
        "INSTR",
        "INSTR(s, find)",
        "Position of find in s (0: none).",
    ),
    (
        "JSON_EXTRACT",
        "JSON_EXTRACT(json, path)",
        "A value of a JSON document.",
    ),
    ("JULIANDAY", "JULIANDAY(time)", "Julian day number."),
    (
        "LAST_INSERT_ROWID",
        "LAST_INSERT_ROWID()",
        "Rowid of the last insert.",
    ),
    (
        "PRINTF",
        "PRINTF(format, ...)",
        "Formats values like C's printf.",
    ),
    ("RANDOM", "RANDOM()", "A random integer."),
    (
        "STRFTIME",
        "STRFTIME(format, time, modifier, ...)",
        "Formats a time value.",
    ),
    (
        "TIME",
        "TIME(time, modifier, ...)",
        "The time of a time value.",
    ),
    ("TYPEOF", "TYPEOF(x)", "Storage class of a value."),
];

static POSTGRES_FUNCTIONS: &[(&str, &str, &str)] = &[
    (
        "ARRAY_AGG",
        "ARRAY_AGG(x)",
        "Collects the values in an array.",
    ),
    (
        "DATE_TRUNC",
        "DATE_TRUNC(field, source)",
        "Truncates a timestamp to a precision.",
    ),
    (
        "EXTRACT",
        "EXTRACT(field FROM source)",
        "A part of a date or time.",
    ),
    (
        "GENERATE_SERIES",
        "GENERATE_SERIES(start, stop [, step])",
        "A set of numbers or timestamps.",
    ),
    (
        "JSON_BUILD_OBJECT",
        "JSON_BUILD_OBJECT(key, value, ...)",
        "Builds a JSON object.",
    ),
    ("NOW", "NOW()", "The current date and time."),
    (
        "REGEXP_REPLACE",
        "REGEXP_REPLACE(s, pattern, replacement [, flags])",
        "Replaces by regular expression.",
    ),
    (
        "STRING_AGG",
        "STRING_AGG(x, separator)",
        "Joins the values into one string.",
    ),
    (
        "TO_CHAR",
        "TO_CHAR(value, format)",
        "Formats a value as text.",
    ),
    ("TO_DATE", "TO_DATE(text, format)", "Parses a date."),
    (
        "TO_TIMESTAMP",
        "TO_TIMESTAMP(text, format)",
        "Parses a timestamp.",
    ),
    ("UNNEST", "UNNEST(array)", "Expands an array to rows."),
];

static MYSQL_FUNCTIONS: &[(&str, &str, &str)] = &[
    ("CONCAT", "CONCAT(a, b, ...)", "Joins strings."),
    (
        "CONCAT_WS",
        "CONCAT_WS(separator, a, b, ...)",
        "Joins strings with a separator.",
    ),
    (
        "DATE_ADD",
        "DATE_ADD(date, INTERVAL n unit)",
        "Adds an interval to a date.",
    ),
    (
        "DATE_FORMAT",
        "DATE_FORMAT(date, format)",
        "Formats a date.",
    ),
    (
        "GROUP_CONCAT",
        "GROUP_CONCAT(x [ORDER BY ...] [SEPARATOR s])",
        "Joins the values into one string.",
    ),
    ("IF", "IF(cond, a, b)", "a when cond is true, else b."),
    ("IFNULL", "IFNULL(a, b)", "b when a is NULL."),
    (
        "LAST_INSERT_ID",
        "LAST_INSERT_ID()",
        "Auto-increment value of the last insert.",
    ),
    ("NOW", "NOW()", "The current date and time."),
    ("STR_TO_DATE", "STR_TO_DATE(text, format)", "Parses a date."),
];

static DUCKDB_FUNCTIONS: &[(&str, &str, &str)] = &[
    ("LIST", "LIST(x)", "Collects the values in a list."),
    ("READ_CSV", "READ_CSV(path)", "Reads a CSV file as a table."),
    (
        "READ_PARQUET",
        "READ_PARQUET(path)",
        "Reads a Parquet file as a table.",
    ),
    (
        "STRING_AGG",
        "STRING_AGG(x, separator)",
        "Joins the values into one string.",
    ),
    (
        "STRFTIME",
        "STRFTIME(timestamp, format)",
        "Formats a timestamp.",
    ),
    ("UNNEST", "UNNEST(list)", "Expands a list to rows."),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_tables_are_sorted_for_binary_search() {
        for t in [KEYWORDS, RESERVED, TYPE_WORDS] {
            let mut s = t.to_vec();
            s.sort_unstable();
            s.dedup();
            assert_eq!(s, t);
        }
        assert!(is_keyword("select") && is_reserved("From") && !is_reserved("name"));
    }

    #[test]
    fn dialects_quote_what_needs_it() {
        assert_eq!(Dialect::Postgres.quote_ident("orders", false), "orders");
        assert_eq!(Dialect::Postgres.quote_ident("Orders", false), "\"Orders\"");
        assert_eq!(Dialect::MySql.quote_ident("order", false), "`order`");
        assert_eq!(Dialect::Sqlite.quote_ident("my col", false), "\"my col\"");
        assert_eq!(Dialect::from_engine("SQLiteConnection"), Dialect::Sqlite);
        assert_eq!(Dialect::from_engine("odbc"), Dialect::Generic);
    }
}
