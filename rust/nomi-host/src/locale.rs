//! The host functions `nomi-locale` answers, between its plain data and std's
//! values. Those of [`localized`] read the program's locale data. A tag is a
//! `Locale` where std's signature names one, and a String in `std::locale`
//! itself.

use nomi_locale::{
    self as locale, currency_check, currency_digits_of, decimal_format, decimal_format_percent,
    decimal_parse_in, decimal_parse_percent_in, duration_format_raw, float_format,
    float_format_percent, float_parse_in, float_parse_percent_in, int_format, int_parse_in,
    join_list_raw, money_format_raw, money_parse_raw, relative_format_raw, Civil, Data,
    LocaleAttempt, NumberParseError,
};
use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Value};

use crate::calendar::Attempt;
use crate::value::{distinct, structure, Answer, Enum, Locale, Tried};
use crate::{fault, five, four, none, one, seven, six, three, two, Pure};

/// A function that also reads the program's locale data.
pub(crate) type Localized = fn(&Data, &[Value]) -> Result<Value, Halt>;

/// Those that read a tag alone.
pub(crate) fn pure(name: &str) -> Option<Pure> {
    Some(match name {
        "locale.locale_parse_raw" => |a| one(a, locale::locale_parse_raw),
        "locale.locale_from_posix_raw" => |a| one(a, locale::locale_from_posix_raw),
        "locale.locale_language" => |a| one(a, locale::locale_language),
        "locale.locale_script" => |a| one(a, locale::locale_script),
        "locale.locale_region" => |a| one(a, locale::locale_region),
        "locale.locale_negotiate" => |a| {
            three(a, |wanted: Vec<&str>, offered: Vec<&str>, otherwise| {
                locale::locale_negotiate(&wanted, &offered, otherwise)
            })
        },
        "collation.collator_new_raw" => |a| {
            five(a, |Locale(tag), strength, numeric, first, ignore| {
                locale::collator_new_raw(tag, strength, numeric, first, ignore)
            })
        },
        "collation.collator_inspect_raw" => |a| one(a, locale::collator_inspect_raw),
        _ => return None,
    })
}

pub(crate) fn localized(name: &str) -> Option<Localized> {
    Some(match name {
        "locale.locale_fallbacks" => |d, a| one(a, |tag: &str| locale::locale_fallbacks(d, tag)),
        "locale.locale_available" => |d, a| none(a, locale::locale_available(d)),
        "locale.locale_loaded_raw" => |d, a| none(a, locale::locale_loaded_raw(d)),
        "locale.locale_load_raw" => |d, a| one(a, |tag: &str| locale::locale_load_raw(d, tag)),

        "phrase/format.format_raw" => |d, a| {
            seven(
                a,
                |table, Locale(l), catalogs: Vec<&str>, kinds: Vec<i64>, numbers, keys, texts| {
                    let (numbers, keys, texts): (Vec<&str>, Vec<&str>, Vec<&str>) =
                        (numbers, keys, texts);
                    let phrase = nomi_phrase::format_raw;
                    phrase(d, table, l, &catalogs, &kinds, &numbers, &keys, &texts)
                },
            )
        },
        "phrase/format.noun_raw" => |d, a| {
            two(a, |table: &str, Locale(l)| {
                nomi_phrase::noun_raw(d, table, l)
            })
        },

        "plural.plural_cardinal_tag" => {
            |d, a| two(a, |Locale(l), n: &str| locale::plural_cardinal_tag(d, l, n))
        }
        "plural.plural_ordinal_tag" => {
            |d, a| two(a, |Locale(l), n: &Int| locale::plural_ordinal_tag(d, l, n))
        }
        "plural.plural_cardinal_tags" => {
            |d, a| one(a, |Locale(l)| locale::plural_cardinal_tags(d, l))
        }
        "plural.plural_ordinal_tags" => {
            |d, a| one(a, |Locale(l)| locale::plural_ordinal_tags(d, l))
        }

        "int.int_format" => |d, a| {
            four(a, |Locale(l), n: &Int, grouping, least: &Int| {
                int_format(d, l, n, grouping, least).map_err(fault)
            })
        },
        "float.float_format" => |d, a| {
            five(a, |Locale(l), x, least: &Int, most: &Int, grouping| {
                float_format(d, l, x, least, most, grouping).map_err(fault)
            })
        },
        "float.float_format_percent" => |d, a| {
            three(a, |Locale(l), x, most: &Int| {
                float_format_percent(d, l, x, most).map_err(fault)
            })
        },
        "decimal.decimal_format" => |d, a| {
            five(
                a,
                |Locale(l), n: &str, least: &Int, most: &Int, grouping| {
                    decimal_format(d, l, n, least, most, grouping).map_err(fault)
                },
            )
        },
        "decimal.decimal_format_percent" => |d, a| {
            four(a, |Locale(l), n: &str, least: &Int, most: &Int| {
                decimal_format_percent(d, l, n, least, most).map_err(fault)
            })
        },
        "int.int_parse_in" => |d, a| {
            three(a, |s: &str, Locale(l), lenient| {
                Tried(int_parse_in(d, s, l, lenient))
            })
        },
        "float.float_parse_in" => |d, a| {
            three(a, |s: &str, Locale(l), lenient| {
                Tried(float_parse_in(d, s, l, lenient))
            })
        },
        "float.float_parse_percent_in" => |d, a| {
            three(a, |s: &str, Locale(l), lenient| {
                Tried(float_parse_percent_in(d, s, l, lenient))
            })
        },
        "decimal.decimal_parse_in" => |d, a| {
            three(a, |s: &str, Locale(l), lenient| {
                Tried(decimal_parse_in(d, s, l, lenient))
            })
        },
        "decimal.decimal_parse_percent_in" => |d, a| {
            three(a, |s: &str, Locale(l), lenient| {
                Tried(decimal_parse_percent_in(d, s, l, lenient))
            })
        },

        "currency.currency_check" => |d, a| {
            // No count of digits past i64 is one a currency has.
            two(a, |code: &str, digits: &Int| {
                currency_check(d, code, digits.saturated())
            })
        },
        "currency.currency_digits_of" => |d, a| one(a, |s: &str| currency_digits_of(d, s)),
        "money/format.money_format_raw" => |d, a| {
            seven(
                a,
                |Locale(l), n: &str, code: &str, digits: &Int, iso, display, accounting| {
                    money_format_raw(d, l, n, code, digits, iso, display, accounting)
                },
            )
        },
        "money/format.money_parse_raw" => |d, a| {
            six(
                a,
                |s: &str, Locale(l), code: &str, digits: &Int, iso, lenient| {
                    Tried(money_parse_raw(d, s, l, code, digits, iso, lenient))
                },
            )
        },

        "strings.join_list_raw" => |d, a| {
            four(a, |Locale(l), items: Vec<&str>, style, width| {
                join_list_raw(d, l, &items, style, width)
            })
        },
        "duration.duration_format_raw" => |d, a| {
            three(a, |Locale(l), nanos: &Int, width| {
                duration_format_raw(d, l, nanos, width)
            })
        },
        "calendar.relative_format_raw" => |d, a| {
            four(a, |Locale(l), n: &Int, unit, numeric| {
                relative_format_raw(d, l, n, unit, numeric)
            })
        },
        "calendar.civil_format_style" => |d, a| {
            four(a, |Locale(l), year, fields, style: &str| {
                let civil = civil(year, fields)?;
                Ok::<_, Halt>(locale::civil_format_style(d, l, &civil, style))
            })
        },
        "calendar.civil_format_fields" => |d, a| {
            four(a, |Locale(l), year, fields, skeleton: &str| {
                let civil = civil(year, fields)?;
                Ok::<_, Halt>(locale::civil_format_fields(d, l, &civil, skeleton))
            })
        },
        "calendar.date_parse_style" => |d, a| {
            four(a, |s: &str, Locale(l), style: &str, lenient| {
                Attempt(locale::date_parse_style(d, s, l, style, lenient))
            })
        },
        "calendar.time_parse_style" => |d, a| {
            four(a, |s: &str, Locale(l), style: &str, lenient| {
                Attempt(locale::time_parse_style(d, s, l, style, lenient))
            })
        },

        "collation.collator_compare_raw" => |d, a| {
            three(a, |spec: &str, s: &str, t: &str| {
                locale::collator_compare_raw(d, spec, s, t)
            })
        },
        "collation.collator_sort_key_raw" => |d, a| {
            two(a, |spec: &str, s: &str| {
                Bytes::from(&*locale::collator_sort_key_raw(d, spec, s))
            })
        },
        _ => return None,
    })
}

/// A moment std has checked.
fn civil(year: &Int, fields: Vec<i64>) -> Result<Civil, Halt> {
    let wrong = |_| Halt::malformed(format!("a moment of the year {year} and {fields:?}"));
    Civil::of(year, &fields).map_err(wrong)
}

impl Answer for LocaleAttempt {
    fn answer(self) -> Value {
        let fields = [
            ("value", self.value.answer()),
            ("kind", self.kind.answer()),
            ("detail", self.detail.answer()),
        ];
        structure("locale.LocaleAttempt", fields)
    }
}

const NUMBER_PARSE_ERROR: Enum = Enum {
    name: "localize.NumberParseError",
    variants: &[
        ("Empty", &[]),
        ("Unexpected", &["at", "text"]),
        ("Grouping", &["at"]),
        ("OutOfRange", &[]),
        ("TooManyFractionDigits", &["max"]),
        ("WrongCurrency", &["expected", "found"]),
    ],
};

impl Answer for NumberParseError {
    fn answer(self) -> Value {
        let (variant, fields) = match self {
            NumberParseError::Empty => ("Empty", vec![]),
            NumberParseError::Unexpected { at, text } => {
                ("Unexpected", vec![at.answer(), text.answer()])
            }
            NumberParseError::Grouping { at } => ("Grouping", vec![at.answer()]),
            NumberParseError::OutOfRange => ("OutOfRange", vec![]),
            NumberParseError::TooManyFractionDigits { max } => {
                ("TooManyFractionDigits", vec![max.answer()])
            }
            NumberParseError::WrongCurrency { expected, found } => {
                let expected = distinct("currency.Currency", expected.answer());
                ("WrongCurrency", vec![expected, found.answer()])
            }
        };
        NUMBER_PARSE_ERROR.make(variant, fields)
    }
}
