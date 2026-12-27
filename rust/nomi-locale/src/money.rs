//! Amounts of money as a locale writes them (internal/stdformat, money.go).
//!
//! An ISO currency's symbols and names are the locale's. A custom currency
//! has none, and every display writes its code.

use nomi_num::Int;
use nomi_text::codepoint::{is_letter, is_separator, is_symbol, is_white_space};

use crate::data::Data;
use crate::list::fill;
use crate::number::{Digits, Numbers};
use crate::pattern::{Part, Pattern};
use crate::plural::Count;
use crate::read::{decimal_text, items, join, without_marks, Item, NumberParseError, Parsed};

/// The places of `CurrencyDisplay`'s variants after the first, which writes
/// the symbol.
const NARROW_SYMBOL: i64 = 1;
const CODE: i64 = 2;
const NAME: i64 = 3;

/// A currency as one locale writes it.
struct Currency<'a> {
    code: &'a str,
    symbol: &'a str,
    narrow: &'a str,
    /// The locale's patterns: the standard one, the one for a sign that is
    /// kept apart from the digits, and the two for accounting.
    patterns: [Pattern; 4],
}

impl<'a> Currency<'a> {
    fn of(numbers: &Numbers<'a>, code: &'a str, iso: bool) -> Currency<'a> {
        let records = &numbers.records;
        let own = |kind: &str, otherwise| match records.get(&format!("{kind}\t{code}")) {
            value if iso && !value.is_empty() => value,
            _ => otherwise,
        };
        let symbol = own("currency-symbol", code);
        let of_system = |system| records.get(&format!("currency-pattern\t{system}"));
        let patterns = match of_system(numbers.system.as_str()) {
            "" => of_system("latn"),
            patterns => patterns,
        };
        let mut fields = patterns
            .split('\t')
            .map(|text| Some(text).filter(|t| !t.is_empty()));
        let mut next = || fields.next().flatten();
        let standard = next().unwrap_or("");
        let apart = next().unwrap_or(standard);
        let accounting = next().unwrap_or(standard);
        let accounting_apart = next().unwrap_or(apart);
        Currency {
            code,
            symbol,
            narrow: own("currency-narrow", symbol),
            patterns: [standard, apart, accounting, accounting_apart]
                .map(|text| Pattern::read(text, "¤#,##0.00")),
        }
    }

    /// The pattern a sign is written in. A sign whose character next to the
    /// digits is neither a symbol nor a space is kept apart from them: `BTC`,
    /// and not `$` (UTS #35 Part 3, "Currencies").
    fn pattern(&self, sign: &str, accounting: bool) -> &Pattern {
        let [standard, apart, accounted, accounted_apart] = &self.patterns;
        let (close, apart) = match accounting {
            true => (accounted, accounted_apart),
            false => (standard, apart),
        };
        let wordlike = |c: Option<char>| c.is_some_and(|c| !is_symbol(c) && !is_separator(c));
        let before = close.positive.prefix.last() == Some(&Part::Currency);
        let after = close.positive.suffix.first() == Some(&Part::Currency);
        if (before && wordlike(sign.chars().next_back()))
            || (after && wordlike(sign.chars().next()))
        {
            apart
        } else {
            close
        }
    }

    /// The signs reading takes for the currency.
    fn signs(&self) -> [&'a str; 3] {
        [self.symbol, self.narrow, self.code]
    }

    /// Reads an amount with one of the signs where the pattern puts it. The
    /// error is the symbol's.
    fn read(&self, numbers: &Numbers, text: &str) -> Result<Parsed, NumberParseError> {
        let read = |sign| numbers.read(text, self.pattern(sign, false), sign);
        let [symbol, narrow, code] = self.signs();
        read(symbol).or_else(|why| read(narrow).or_else(|_| read(code)).map_err(|_| why))
    }

    /// Reads an amount with one of the signs before or after it, or none.
    fn read_lenient(&self, numbers: &Numbers, text: &str) -> Result<Parsed, NumberParseError> {
        let all = items(text);
        let Some((before, number, after)) = around(numbers, &all) else {
            return numbers.read_lenient(text, false);
        };
        let [mut before, number, mut after] = [before, number, after].map(join);
        for sign in self.signs() {
            let (left, right) = (go_trim(&before), go_trim(&after));
            if go_trim(&without_marks(&before)) == sign || left.ends_with(sign) {
                before = go_trim(left.strip_suffix(sign).unwrap_or(left)).to_string();
                break;
            }
            if go_trim(&without_marks(&after)) == sign || right.starts_with(sign) {
                after = go_trim(right.strip_prefix(sign).unwrap_or(right)).to_string();
                break;
            }
        }
        numbers.read_lenient(&format!("{before}{number}{after}"), false)
    }

    /// What `text` has beside its number when that names another currency.
    fn foreign(&self, numbers: &Numbers, text: &str) -> Option<String> {
        let all = items(text);
        let (before, _, after) = around(numbers, &all)?;
        let foreign = |side: &[Item]| {
            let side = without_marks(&join(side));
            let found = side.trim_matches(|c| {
                is_white_space(c)
                    || is_separator(c)
                    || matches!(c, '(' | ')' | '-' | '+' | '\u{2212}')
            });
            let named = found.contains(|c| is_letter(c) || is_symbol(c));
            (named && !self.signs().contains(&found)).then(|| found.to_string())
        };
        foreign(before).or_else(|| foreign(after))
    }
}

/// Go's `strings.TrimSpace`.
fn go_trim(text: &str) -> &str {
    text.trim_matches(is_white_space)
}

/// The items before a text's number, those from its first sign to its last
/// digit, and those after it. A text with no digit has none.
fn around<'a, 'b>(
    numbers: &Numbers,
    all: &'b [Item<'a>],
) -> Option<(&'b [Item<'a>], &'b [Item<'a>], &'b [Item<'a>])> {
    let digit = |item: &Item| numbers.digit_of(item.text).is_some();
    let last = all.iter().rposition(digit)?;
    let first = all.iter().position(digit)?;
    let signs = [numbers.symbols.minus, numbers.symbols.plus].map(without_marks);
    let sign = |item: &&Item| {
        matches!(item.text, "-" | "+" | "(") || signs.iter().any(|sign| sign == item.text)
    };
    let first = first - all[..first].iter().rev().take_while(sign).count();
    Some((&all[..first], &all[first..=last], &all[last + 1..]))
}

/// `Money.format`: `amount`, a Decimal's text, with at least the currency's
/// minor `digits`, 0 to 18, and the currency as `CurrencyDisplay`'s variant
/// at `display` shows it.
#[allow(clippy::too_many_arguments)]
pub fn money_format_raw(
    data: &Data,
    locale: &str,
    amount: &str,
    code: &str,
    digits: &Int,
    iso: bool,
    display: i64,
    accounting: bool,
) -> String {
    let numbers = Numbers::of(data, locale);
    let currency = Currency::of(&numbers, code, iso);
    let mut amount = Digits::of(amount);
    let minor = usize::try_from(digits.saturated()).unwrap_or(0);
    let missing = minor.saturating_sub(amount.fraction.len());
    amount.fraction += &"0".repeat(missing);
    amount.negative &= !amount.is_zero();
    let sign = match display {
        NAME if iso => return named(data, locale, &numbers, &amount, code),
        NARROW_SYMBOL => currency.narrow,
        CODE => code,
        _ => currency.symbol,
    };
    numbers.write(&amount, currency.pattern(sign, accounting), true, sign)
}

/// Writes an amount with the currency's name, in the form the amount takes
/// (`12.50 euros`).
fn named(data: &Data, locale: &str, numbers: &Numbers, amount: &Digits, code: &str) -> String {
    let number = numbers.write(amount, &numbers.decimal, true, "");
    let count = decimal_text(
        &Digits {
            negative: false,
            whole: amount.whole.clone(),
            fraction: amount.fraction.clone(),
        },
        0,
    );
    let count = Count::of(data, locale, &count);
    let or = |text, otherwise| if text == "" { otherwise } else { text };
    let name = count.form(&numbers.records, &format!("currency-names\t{code}"));
    let pattern = or(count.form(&numbers.records, "currency-unit"), "{0} {1}");
    fill(pattern, &number, or(name, code))
}

/// `Money.parse_in`: the amount, as a Decimal's text, that `text` writes in a
/// currency.
pub fn money_parse_raw(
    data: &Data,
    text: &str,
    locale: &str,
    code: &str,
    digits: &Int,
    iso: bool,
    lenient: bool,
) -> Result<String, NumberParseError> {
    let numbers = Numbers::of(data, locale);
    let currency = Currency::of(&numbers, code, iso);
    let read = match lenient {
        true => currency.read_lenient(&numbers, text),
        false => currency.read(&numbers, text),
    };
    let max = digits.saturated();
    let amount = read.map_err(|why| match currency.foreign(&numbers, text) {
        Some(found) if iso => NumberParseError::WrongCurrency {
            expected: code.to_string(),
            found,
        },
        Some(found) => NumberParseError::WrongCurrency {
            expected: format!("{code}:{max}"),
            found,
        },
        None => why,
    })?;
    let amount = amount.digits()?;
    match i64::try_from(amount.fraction.len()) {
        Ok(places) if places <= max => Ok(decimal_text(&amount, 0)),
        _ => Err(NumberParseError::TooManyFractionDigits { max }),
    }
}
