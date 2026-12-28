//! std's phrases in the Rust engine: the messages of `phrase` and `noun`
//! declarations, written in MessageFormat 2, and the catalogs of their
//! translations that a program loads while it runs.
//!
//! The functions are the hosts of `std::phrase::format`, each named after the
//! one it is. They take and answer plain data: the encoded tables that the
//! compiler put in the program, and the program's locale [`Data`], which
//! nomi-locale reads. Their output is the Go engine's, held to it by
//! `tests/cases.rs`.
//!
//! - [`format_raw`] writes a phrase in a locale, and [`noun_raw`] a noun.
//! - [`load_raw`] reads a catalog, checks each entry as the compiler checks
//!   one, and answers the right ones encoded, for [`format_raw`] to read, and
//!   the reason each other one is refused.
//!
//! `message` reads and prints a message, `check` holds one to its phrase and
//! its locale, `format` writes one, `catalog` reads the TOML of a catalog, and
//! `load` checks its entries. Numbers, dates, amounts and plural categories
//! are nomi-locale's.
//!
//! A check stops at the first problem of an entry, the only one a rejection
//! gives. The compiler reports them all, with where each is and a hint.
//!
//! [`Data`]: nomi_locale::Data

mod catalog;
mod check;
mod format;
mod json;
mod language;
mod load;
mod message;
mod names;
mod table;

pub use format::{format_raw, noun_raw};
pub use load::{load_raw, Tables};
