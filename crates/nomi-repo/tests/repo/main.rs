//! What the repository says of itself, held to what it is. Nothing here runs a
//! program of Nomi's.
//!
//! | Module | What it holds |
//! |---|---|
//! | [`conflicts`] | no file has the marks of a merge that was not finished |
//! | [`citations`] | each reference to a section of `docs/spec.md` names one |
//! | [`names`] | the guides for contributors name tests, paths, variables and crates that there are |
//! | [`links`] | a link of a guide's leads to a file |
//! | [`fences`] | a block of a document is one that the site renders, and nothing else is read as one |
//! | [`examples`] | the blocks of the specification parse |
//! | [`layout`] | the examples are laid out as `nomi fmt` lays them out |
//! | [`scripts`] | the scripts can be run, and refuse what they are to refuse |
//! | [`generated`] | the editors' queries are those that their scripts write |
//! | [`grammar`] | the grammar's module is of its parser, it parses what the compiler does, and the queries name what it has |
//! | [`agreements`] | two files that say one thing say the same |
//!
//! The words and the operators that are written outside the compiler are held to
//! its tables beside those (`crates/nomi-syntax/tests/outside.rs`).

mod agreements;
mod citations;
mod conflicts;
mod examples;
mod fences;
mod files;
mod generated;
mod grammar;
mod layout;
mod links;
mod names;
mod scripts;
