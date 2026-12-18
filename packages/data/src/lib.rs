//! The data package: the storage engines of CCL's data components
//! (SQLite, Parquet, CSV; the PostgreSQL, MySQL and ODBC servers)
//! as a library Final Forge loads at
//! start-up, so the IDE itself is built without them.  Programs do not
//! use it: they take the engines their forms need from CCL's `db-*`
//! features.

ccl::data_engines_package!();
