//! Nomi's syntax: the lexer, the tokens, the tree and the parser.
//!
//! * [`lexer::lex`] turns a source text into [`token::Token`]s, comments and
//!   the line ends that end a statement included.
//! * [`parser`] turns the tokens into the tree, or into the errors.
//! * [`ast`] declares the tree. Each node is a [`ast::Syntax`]: a head every
//!   node has (its id, position, span and comments) and a kind with fields of
//!   its own. A place that holds one kind of node is typed as that kind.
//! * [`shape`] walks a tree without naming its types. The declarations in
//!   [`ast`] generate the walk, so it reaches every field.
//! * [`diagnostic`] is what the parser reports: an error with its code, hints
//!   and fix.
//! * [`complete`] says whether a text typed a line at a time is whole.
//! * [`highlight`] colors source for a terminal.
//! * [`precedence`] is the one table of the operators' binding levels.
//! * [`keyword`] holds the reserved and the contextual words.
//!
//! The Go front end (`internal/lexer`, `internal/parser`) is the
//! specification: `tests/differential.rs` compares the two.

pub mod ast;
pub mod complete;
pub mod diagnostic;
pub mod highlight;
pub mod keyword;
pub mod lexer;
pub mod parser;
pub mod precedence;
pub mod shape;
pub mod strlit;
pub mod token;
