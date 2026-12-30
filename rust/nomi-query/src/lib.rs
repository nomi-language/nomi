//! What an editor asks of a checked program: what is at a place in a file.
//!
//! Each question is a function over [`Program`], and over [`Sources`] when
//! the text answers a part of it. Nothing here decides what a name means or
//! what a type is. That is in the checker's tables, and a question the tables
//! do not answer needs a new one there. Nothing here knows an editor's
//! protocol either: a place is a file and a [`Pos`], whose column counts bytes
//! from 1.
//!
//! - [`place`]: the nodes around a place, and the name at it.
//! - [`meaning`]: what the name at a place stands for, where that is defined,
//!   and every use of it.
//! - [`call`]: which function a call, an operator or a literal's tag runs.
//! - [`scope`]: the names that a place sees.
//! - [`spelled`]: a type as a file writes it.
//! - [`typed`]: the type that a name leads to.
//! - [`mod@tokens`]: what each name of a file is, for its color.
//!
//! A program with syntax errors is asked like any other. What the parser
//! passed over has no node and no name.
//!
//! The answers are Go's (`FileAnalysis.SymbolAt` and `ScopeAt`, `SpellType`,
//! and the language server's references), and the checker's tests compare them
//! for every program of the export (`nomi-check/tests/std/editor.rs`).
//!
//! A question looks through a whole table when no key leads to its answer.
//! The largest has some ten thousand entries, so that takes well under a
//! millisecond.
//!
//! [`Program`]: nomi_check::program::Program
//! [`Sources`]: nomi_check::source::Sources
//! [`Pos`]: nomi_syntax::token::Pos

pub mod call;
pub mod meaning;
pub mod place;
pub mod scope;
pub mod spelled;
pub mod tokens;
pub mod typed;

pub use call::{call_at, is_callee, literal_at, operator_at, runs_for};
pub use meaning::{
    arguments_of, beside, defined_at, definition, impls_of, is_of_record, label_at, meaning_at,
    name_of, parameter, sites, uses_of, written, written_at, Named, Place,
};
pub use place::{name_at, nodes_at, Around};
pub use scope::{frames_at, names_at, target, Visible};
pub use spelled::spell_type;
pub use tokens::{message_tokens, tokens, Token, TokenKind};
pub use typed::{declared, type_declared};
