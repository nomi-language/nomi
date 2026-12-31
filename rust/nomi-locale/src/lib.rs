//! Nomi locales: what std's locale functions answer about a tag, what its
//! currency functions answer about a code, and how a locale writes, reads and
//! orders values: numbers, money, plural categories, lists, dates, lengths of
//! time and text.
//!
//! Each public function is the host function of its name, over plain data: a
//! tag is a `&str`. [`pieces`] is not one: it reads a date's pattern, for
//! `nomi-host`'s fixed patterns too. An `Err` that is a `String` is a fault's text. Tags follow
//! golang.org/x/text/language, which the Go functions call
//! (internal/stdlocale). `scan` and `tag` port its parser and its
//! canonical form, `likely` its likely subtags and `matcher` its language
//! matching. They keep its order of steps and its numbering, since the answer
//! for an unusual tag depends on both. `tables` is generated from its source.
//!
//! `nomi-phrase`, which writes messages, calls what is not a host function:
//! [`number_format`], [`PluralRules`], [`grammar`], [`listed`],
//! [`likely_language`] and [`likely_script`].
//!
//! `nomi-cldr`, which writes the locale data, calls [`collation`],
//! [`check_number_pattern`], [`Records`] and [`locale_fallbacks`]. The data of
//! every locale is in `data`, beside the sources of this crate.
//!
//! What depends on the program comes from the CLDR bundle its image carries
//! ([`Data`]): the locales it lists, the parent locales, the currencies, and
//! each locale's records. No table here repeats them. A record is the first
//! one found along a locale's fallback chain (`data::Records`). `pattern` and
//! `skeleton` read the patterns that records hold, and `collation` the tables
//! that `collator` orders text by.
//!
//! The answers differ from the Go functions' in one case. x/text sorts the
//! attributes of a `-u-` extension by their first three letters, and
//! extensions by their first letter, with a sort that does not keep the order
//! of equals when there are more than 12. Here equals always keep their
//! order.
//!
//! # A locale that the program does not carry
//!
//! An image has the records of the locales that its package lists, and root's.
//! A locale none of whose parents is among them is written as the program's own
//! locale is, when the package lists that. Its records come before root's in
//! that case alone (`Data::source_of`).
//!
//! # What a built program carries
//!
//! [`Parts::read_by`] says which parts of the data a host function reads, and
//! [`Data::cut`] writes a bundle of the parts that a program reads. The tests
//! run each function with its parts alone. A function that reads another record
//! gets its part there, or a built program would write something else than
//! `nomi run` does.
//!
//! A build for a browser leaves the records of some of the locales that a
//! program lists out of its image, in files of their own ([`Carried`]). Each has
//! the parts that the image has. Until [`Data::with_file`] adds a locale's, the
//! locale is one that the program does not carry. [`not_loaded`] says which file
//! `Locale.load` needs next.

mod calendar;
pub mod collation;
mod collator;
mod currency;
mod data;
mod dateparse;
mod likely;
mod list;
mod locale;
mod matcher;
mod money;
mod number;
mod parts;
mod pattern;
mod plural;
mod read;
mod scan;
mod select;
mod skeleton;
#[rustfmt::skip]
mod tables;
mod tag;

pub use calendar::{civil_format_fields, civil_format_style, Civil};
pub use collator::{
    collator_compare_raw, collator_inspect_raw, collator_new_raw, collator_sort_key_raw,
};
pub use currency::{currency_check, currency_digits_of, custom_currency_problem};
pub use data::{is_file, Data, Records, FORMAT_VERSION};
pub use dateparse::{date_parse_style, time_parse_style};
pub use list::{duration_format_raw, join_list_raw, relative_format_raw};
pub use locale::{
    grammar, likely_language, likely_script, listed, locale_available, locale_fallbacks,
    locale_from_posix_raw, locale_language, locale_loaded_raw, locale_negotiate, locale_parse_raw,
    locale_region, locale_script, not_loaded, Grammar, LocaleAttempt,
};
pub use money::{money_format_raw, money_parse_raw};
pub use number::{
    decimal_format, decimal_format_percent, float_format, float_format_percent, int_format,
    number_format, Grouping, NumberStyle,
};
pub use parts::Parts;
pub use pattern::check_number_pattern;
pub use plural::{
    plural_cardinal_tag, plural_cardinal_tags, plural_ordinal_tag, plural_ordinal_tags, PluralRules,
};
pub use read::{
    decimal_parse_in, decimal_parse_percent_in, float_parse_in, float_parse_percent_in,
    int_parse_in, NumberParseError,
};
pub use select::{Carried, Selection};
pub use skeleton::{pieces, NoPattern, Part, Piece};
