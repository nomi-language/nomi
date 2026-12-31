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
//! [`pieces`] is the syntax of a message, which an editor colors.
//!
//! [`set_source`] writes the text that a translation was made from into a
//! catalog, [`fit_arms`] the arms that a language needs into a text, and
//! [`block`] writes a text as an entry has it.
//!
//! The compiler asks the rest. [`Catalog`] reads the translations of a file,
//! and [`Declared`] checks a declaration with its translations and makes the
//! table that a program carries for it. A check needs the plural rules, the
//! genders and the cases of the locale a text is in, so a compiler has the
//! [`Data`] of every locale and not a program's cut of it.
//!
//! A build asks what of the locale data the texts of a phrase read ([`reads`]),
//! and those that a program loads ([`reads_of_a_catalog`]).
//!
//! A build for a browser takes the texts of some locales out of the tables, as
//! records of those locales' files ([`split_phrase`], [`split_noun`]). Once
//! `Locale.load` has added a file to the program's [`Data`], its texts are read
//! there as if the tables had them (`PhraseTable::text`, `NounTable::forms`).
//!
//! An editor asks what can stand in a text that is being written:
//! [`selectors`] has the keys of a `.match`, [`Language`] the genders and the
//! cases of a locale, and [`asked_cases`] those that a text asks a noun for.
//!
//! `message` reads and prints a message, `check` holds one to its phrase and
//! its locale, `format` writes one, `catalog` reads the TOML of a catalog,
//! `entry` holds an entry to its declaration, and `load` reads a whole catalog
//! for a program that runs. Numbers, dates, amounts and plural categories
//! are nomi-locale's.
//!
//! An editor asks what a place in a text means ([`Text::help`]). `help` has the
//! table of the functions and their options, which `check` reads too.
//!
//! A check answers every [`Problem`], with where it is and what to do about
//! it, as a compiler reports them. A rejection gives the first one's message.
//! Reading a message stops at the first thing wrong with how it is written.
//!
//! [`Data`]: nomi_locale::Data

mod arms;
mod catalog;
mod check;
mod declared;
mod entry;
mod format;
mod help;
mod json;
mod language;
mod load;
mod message;
mod names;
mod problem;
mod selectors;
mod table;

pub use arms::{edited, fit_arms};
pub use catalog::{block, literal, set_source, Catalog, Entry, Value};
pub use check::Language;
pub use declared::{Declared, Disagreement, Phrase, Translation, Use};
pub use entry::GENDER;
pub use format::{format_raw, noun_raw, reads, reads_of_a_catalog};
pub use help::Text;
pub use language::language_name;
pub use load::{load_raw, Tables};
pub use message::{is_same, pieces, Piece, PieceKind};
pub use problem::{Problem, Span};
pub use selectors::{asked_cases, selectors, By, Selector};
pub use table::{split_noun, split_phrase, Kind, Param};
