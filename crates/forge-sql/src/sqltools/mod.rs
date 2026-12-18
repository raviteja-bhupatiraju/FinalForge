//! SQL tools: the dialects, the parser and the query builder's model.  (Each lane adds its own
//! `pub mod` line here.)

pub mod ast;
pub mod complete;
#[cfg(test)]
mod completion_extras;
pub mod copyrows;
pub mod ddl;
#[cfg(test)]
mod ddl_dialects;
pub mod dialect;
#[cfg(test)]
mod dialect_corpus;
pub mod format;
pub mod highlight;
pub mod inspect;
#[cfg(test)]
mod inspect_rules;
pub mod lexer;
pub mod migrate;
pub mod objects;
pub mod parser;
pub mod plan;
pub mod plan_parse;
pub mod qbe_cells;
pub mod qbe_model;
pub mod refactor;
pub mod reserved;
pub mod resolve;
#[cfg(test)]
mod robust;
pub mod schemadiff;
pub mod schemadoc;
#[cfg(test)]
pub(crate) mod support_sql;
#[cfg(test)]
mod tests_gaps;
pub mod usages;
