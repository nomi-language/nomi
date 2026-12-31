//! What of the locale data a program reads, which is all of it that a built
//! one carries (`LocaleParts` of internal/stdlibbindings).

use std::ops::{BitOr, BitOrAssign};

/// Some of the parts that the data has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts(u16);

impl Parts {
    /// The parent of every locale that has one of its own.
    pub const PARENTS: Parts = Parts(1);
    /// The parents that lead to a locale that the program lists.
    pub const LISTED_PARENTS: Parts = Parts(1 << 1);
    pub const PLURALS: Parts = Parts(1 << 2);
    /// The digits of each numbering system, and how a locale writes a number.
    pub const NUMBERS: Parts = Parts(1 << 3);
    /// How a locale joins the items of a list.
    pub const LISTS: Parts = Parts(1 << 4);
    /// The names of the locales that the program has.
    pub const AVAILABLE: Parts = Parts(1 << 5);
    /// The genders and the cases of a language.
    pub const GRAMMAR: Parts = Parts(1 << 6);
    /// The codes of the currencies, and how many digits an amount has.
    pub const CURRENCY_CODES: Parts = Parts(1 << 7);
    /// A locale's symbols of the currencies, and how it writes an amount.
    pub const CURRENCIES: Parts = Parts(1 << 8);
    /// A locale's names of the currencies.
    pub const CURRENCY_NAMES: Parts = Parts(1 << 9);
    pub const DATES: Parts = Parts(1 << 10);
    /// The formats that a date's fields are matched with.
    pub const SKELETONS: Parts = Parts(1 << 11);
    /// How a locale says how long ago a time is.
    pub const RELATIVE: Parts = Parts(1 << 12);
    /// How a locale writes a length of time.
    pub const UNITS: Parts = Parts(1 << 13);
    /// How a locale orders text.
    pub const COLLATION: Parts = Parts(1 << 14);
    pub const ALL: Parts = Parts((1 << 15) - 1);
    /// Those that have no record in a locale's section.
    pub(crate) const OF_NO_LOCALE: Parts = Parts::PARENTS
        .and(Parts::LISTED_PARENTS)
        .and(Parts::PLURALS)
        .and(Parts::AVAILABLE)
        .and(Parts::CURRENCY_CODES);
    /// Those that a locale's section has records of.
    pub(crate) const OF_A_LOCALE: Parts = Parts::NUMBERS
        .and(Parts::LISTS)
        .and(Parts::GRAMMAR)
        .and(Parts::CURRENCIES)
        .and(Parts::CURRENCY_NAMES)
        .and(Parts::DATES)
        .and(Parts::SKELETONS)
        .and(Parts::RELATIVE)
        .and(Parts::UNITS)
        .and(Parts::COLLATION);

    /// What the host function `name` may read, which is nothing when it is
    /// given no locale data.
    pub fn read_by(name: &str) -> Parts {
        const NUMBERS: Parts = Parts::NUMBERS.and(Parts::LISTED_PARENTS);
        const PLURALS: Parts = Parts::PLURALS.and(Parts::LISTED_PARENTS);
        const DATES: Parts = NUMBERS.and(Parts::DATES);
        match name {
            "locale.locale_fallbacks" => Parts::PARENTS,
            "locale.locale_available" | "locale.locale_loaded_raw" => Parts::AVAILABLE,
            "locale.locale_load_raw" => Parts::LISTED_PARENTS,
            "plural.plural_cardinal_tag"
            | "plural.plural_cardinal_tags"
            | "plural.plural_ordinal_tag"
            | "plural.plural_ordinal_tags" => PLURALS,
            "int.int_format"
            | "int.int_parse_in"
            | "float.float_format"
            | "float.float_format_percent"
            | "float.float_parse_in"
            | "float.float_parse_percent_in"
            | "decimal.decimal_format"
            | "decimal.decimal_format_percent"
            | "decimal.decimal_parse_in"
            | "decimal.decimal_parse_percent_in" => NUMBERS,
            "strings.join_list_raw" => Parts::LISTS | Parts::LISTED_PARENTS,
            "collation.collator_compare_raw" | "collation.collator_sort_key_raw" => {
                Parts::COLLATION | Parts::LISTED_PARENTS
            }
            "calendar.civil_format_style"
            | "calendar.date_parse_style"
            | "calendar.time_parse_style" => DATES,
            "calendar.civil_format_fields" => DATES | Parts::SKELETONS,
            "calendar.relative_format_raw" => NUMBERS | PLURALS | Parts::RELATIVE,
            "duration.duration_format_raw" => NUMBERS | PLURALS | Parts::UNITS | Parts::LISTS,
            "currency.currency_check" | "currency.currency_digits_of" => Parts::CURRENCY_CODES,
            "money/format.money_format_raw" => {
                NUMBERS | PLURALS | Parts::CURRENCIES | Parts::CURRENCY_NAMES
            }
            "money/format.money_parse_raw" => NUMBERS | Parts::CURRENCIES,
            "phrase/format.format_raw" | "phrase/format.noun_raw" => NUMBERS | PLURALS,
            "phrase/format.load_raw" => PLURALS | Parts::GRAMMAR | Parts::AVAILABLE,
            _ => Parts::default(),
        }
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether a build for a browser writes the records of a locale that it does
    /// not embed to a file. A program that writes no number, no list and no
    /// phrase, which may have numbers, has them all in its image.
    pub fn has_files(self) -> bool {
        self.has(Parts::NUMBERS | Parts::LISTS)
    }

    /// Whether some of `parts` are among these.
    pub fn has(self, parts: Parts) -> bool {
        self.0 & parts.0 != 0
    }

    #[must_use]
    pub fn without(self, parts: Parts) -> Parts {
        Parts(self.0 & !parts.0)
    }

    const fn and(self, parts: Parts) -> Parts {
        Parts(self.0 | parts.0)
    }
}

impl BitOr for Parts {
    type Output = Parts;

    fn bitor(self, parts: Parts) -> Parts {
        self.and(parts)
    }
}

impl BitOrAssign for Parts {
    fn bitor_assign(&mut self, parts: Parts) {
        *self = *self | parts;
    }
}
