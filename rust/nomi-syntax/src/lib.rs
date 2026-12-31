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
//!
//! # What the parser settles
//!
//! A few forms cannot be read a token at a time:
//!
//! - **Shift.** `>>>` is three `>` tokens, and the parser joins them only where
//!   an operator can stand. So `List<Option<Box<Int>>>` closes one `>` at a
//!   time.
//! - **Parentheses.** One item in them is that item. A comma makes a tuple. In
//!   a type, a `->` after them makes their items the parameters of a function.
//! - **A lambda's parameter.** The `->` after `fn f: (Int) -> ...` may be the
//!   type's or the lambda's own. It is read as the type's first, and when what
//!   follows cannot stand after a parameter, again as the lambda's.
//! - **A call.** The `(` of a call is on the line that its callee ends on. One
//!   on the next line starts a statement.
//! - **Paths.** `db::posts` is one token wherever a file's short name can
//!   stand, so every place that takes the one takes the other. Each import then
//!   has the paths that its file writes below its name. The parser does not
//!   know a file from a directory, which is for whoever has the files to say.
//! - **Declarations with a word.** A word that is no keyword opens a
//!   declaration when a name follows it. `phrase`, `noun` and `embed` are the
//!   ones there are, and any other is an error. What one stands for is for
//!   `nomi-check` to say.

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
