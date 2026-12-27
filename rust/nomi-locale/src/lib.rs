//! Nomi locales: what std's locale functions answer about a tag, and what
//! std's currency functions answer about a code.
//!
//! Each function of `locale` and `currency` here is the host function of its
//! name, over plain data: a tag is a `&str`. Tags follow
//! golang.org/x/text/language, which the Go functions call
//! (internal/stdlocale). [`scan`] and [`tag`] port its parser and its
//! canonical form, [`likely`] its likely subtags and [`matcher`] its language
//! matching. They keep its order of steps and its numbering, since the answer
//! for an unusual tag depends on both. `tables` is generated from its source.
//!
//! What depends on the program comes from the CLDR bundle its image carries
//! ([`Data`]): the locales it lists, the parent locales and the currencies.
//! No table here repeats them.
//!
//! The answers differ from the Go functions' in one case. x/text sorts the
//! attributes of a `-u-` extension by their first three letters, and
//! extensions by their first letter, with a sort that does not keep the order
//! of equals when there are more than 12. Here equals always keep their
//! order.

mod currency;
mod data;
mod likely;
mod locale;
mod matcher;
mod scan;
#[rustfmt::skip]
mod tables;
mod tag;

pub use currency::{currency_check, currency_digits_of};
pub use data::Data;
pub use locale::{
    locale_available, locale_fallbacks, locale_from_posix_raw, locale_language, locale_load_raw,
    locale_loaded_raw, locale_negotiate, locale_parse_raw, locale_region, locale_script,
    LocaleAttempt,
};
