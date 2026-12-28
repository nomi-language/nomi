//! Nomi's syntax: the lexer, and the tokens it yields.
//!
//! * [`lexer::lex`] turns a source text into [`token::Token`]s, comments and
//!   the line ends that end a statement included.
//! * [`precedence`] is the one table of the operators' binding levels.
//! * [`keyword`] holds the reserved and the contextual words.
//!
//! The Go front end (`internal/lexer`, `internal/parser`) is the
//! specification: `tests/differential.rs` compares the two.

pub mod ast;
pub mod diagnostic;
pub mod keyword;
pub mod lexer;
pub mod parser;
pub mod precedence;
pub mod shape;
pub mod strlit;
pub mod token;
