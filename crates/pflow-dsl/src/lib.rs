//! S-expression DSL for defining token model schemas.

pub mod ast;
pub mod builder;
pub mod codegen;
pub mod interpret;
pub mod lexer;
pub mod parser;
pub mod sexpr;

pub use builder::Builder;
pub use codegen::{generate_rust, generate_rust_from_dsl};
pub use interpret::parse_schema;
pub use parser::parse;
pub use sexpr::to_sexpr;

/// Compiles and runs README.md's example as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
