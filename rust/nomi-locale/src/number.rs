//! Writing numbers as a locale does (internal/stdformat, number.go).

use nomi_num::{float, Int, MAX_SHIFT};

use crate::data::{Data, Records};
use crate::locale::extension;
use crate::pattern::{Affixes, Part, Pattern};

const LATIN_DIGITS: [char; 10] = ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9'];
const LATIN: &str = "latn";

/// What writing and reading a number needs of one locale.
pub(crate) struct Numbers<'a> {
    pub records: Records<'a>,
    /// The numbering system `digits` are of: the locale's own, or the one
    /// its `-u-nu-` extension names (`ar-u-nu-latn`, `-u-nu-native`).
    pub system: String,
    pub digits: [char; 10],
    pub symbols: Symbols<'a>,
    pub decimal: Pattern,
    pub percent: Pattern,
    /// How many digits must stand before the first group separator.
    min_grouping: usize,
}

pub(crate) struct Symbols<'a> {
    pub decimal: &'a str,
    pub group: &'a str,
    pub percent: &'a str,
    pub plus: &'a str,
    pub minus: &'a str,
    pub infinity: &'a str,
    pub nan: &'a str,
}

/// A number's sign and its digits on each side of the decimal point.
pub(crate) struct Digits {
    pub negative: bool,
    pub whole: String,
    pub fraction: String,
}

impl Digits {
    /// Reads a Decimal's text (`-1234.50`).
    pub fn of(text: &str) -> Digits {
        let unsigned = text.strip_prefix('-');
        let (whole, fraction) = unsigned
            .unwrap_or(text)
            .split_once('.')
            .unwrap_or((unsigned.unwrap_or(text), ""));
        Digits {
            negative: unsigned.is_some(),
            whole: whole.trim_start_matches('0').to_string(),
            fraction: fraction.to_string(),
        }
    }

    /// The fewest digits that read back as a finite Float, times ten to the
    /// `shift`.
    fn of_float(value: f64, shift: usize) -> Digits {
        let text = float::format_float(value.abs());
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let power: isize = power.parse().unwrap_or(0);
        // Where the point goes in the digits.
        let point = whole.len() as isize + power + shift as isize;
        let mut digits = "0".repeat(point.min(0).unsigned_abs()) + whole + fraction;
        let point = point.max(0) as usize;
        if digits.len() < point {
            digits += &"0".repeat(point - digits.len());
        }
        let fraction = digits.split_off(point);
        Digits {
            negative: value.is_sign_negative(),
            whole: digits.trim_start_matches('0').to_string(),
            fraction,
        }
    }

    /// Rounds to `places` digits after the point, half to even.
    fn round(&mut self, places: usize) {
        if self.fraction.len() <= places {
            return;
        }
        let rest = self.fraction.split_off(places);
        let mut digits = std::mem::take(&mut self.whole).into_bytes();
        digits.extend(self.fraction.bytes());
        let odd = digits.last().is_some_and(|digit| digit % 2 == 1);
        // The dropped digits against half of the last place's one.
        let up = match rest.trim_end_matches('0').cmp("5") {
            std::cmp::Ordering::Equal => odd,
            order => order.is_gt(),
        };
        if up {
            let nines = digits.iter().rev().take_while(|b| **b == b'9').count();
            let at = digits.len() - nines;
            digits[at..].fill(b'0');
            match digits[..at].last_mut() {
                Some(digit) => *digit += 1,
                None => digits.insert(0, b'1'),
            }
        }
        self.fraction = digits
            .split_off(digits.len() - places)
            .into_iter()
            .map(char::from)
            .collect();
        self.whole = digits.into_iter().map(char::from).collect();
    }

    pub fn is_zero(&self) -> bool {
        let mut digits = self.whole.bytes().chain(self.fraction.bytes());
        digits.all(|b| b == b'0')
    }
}

impl<'a> Numbers<'a> {
    pub fn of(data: &'a Data, locale: &str) -> Numbers<'a> {
        let records = Records::of(data, locale);
        let (own, native) = records
            .get("numbering")
            .split_once('\t')
            .unwrap_or_default();
        let system = match extension(locale, "nu").as_str() {
            "native" if !native.is_empty() => native.to_string(),
            LATIN => LATIN.to_string(),
            named if data.digits.contains_key(named) => named.to_string(),
            _ => own.to_string(),
        };
        let known = data.digits.get(&system).filter(|_| system != LATIN);
        let system = known.map_or(LATIN.to_string(), |_| system);
        let of_system = |kind: &str| match records.get(&format!("{kind}\t{system}")) {
            "" => records.get(&format!("{kind}\t{LATIN}")),
            value => value,
        };
        let symbols: Vec<&str> = of_system("symbols").split('\t').collect();
        let symbols = match symbols[..] {
            [decimal, group, percent, plus, minus, infinity, nan] => Symbols {
                decimal,
                group,
                percent,
                plus,
                minus,
                infinity,
                nan,
            },
            _ => Symbols {
                decimal: ".",
                group: ",",
                percent: "%",
                plus: "+",
                minus: "-",
                infinity: "∞",
                nan: "NaN",
            },
        };
        let or = |text: &'a str, otherwise| if text.is_empty() { otherwise } else { text };
        const PLAIN: &str = "#,##0.###";
        Numbers {
            digits: *known.unwrap_or(&LATIN_DIGITS),
            symbols,
            decimal: Pattern::read(of_system("decimal"), PLAIN),
            percent: Pattern::read(or(of_system("percent"), "#,##0%"), PLAIN),
            min_grouping: records.get("min-grouping").parse().unwrap_or(1).max(1),
            system,
            records,
        }
    }

    /// Writes a number by a pattern, with `currency` where the pattern puts
    /// a currency's sign.
    pub fn write(&self, digits: &Digits, pattern: &Pattern, group: bool, currency: &str) -> String {
        let missing = pattern
            .min_integer
            .max(1)
            .saturating_sub(digits.whole.len());
        let whole = "0".repeat(missing) + &digits.whole;
        let group = group && pattern.primary > 0;
        let group = group && whole.len() >= pattern.primary + self.min_grouping;
        let mut out = String::new();
        for (i, digit) in whole.bytes().enumerate() {
            let after = whole.len() - i;
            let above = after.checked_sub(pattern.primary);
            let starts = above.is_some_and(|n| n % pattern.secondary.max(1) == 0);
            if group && i > 0 && starts {
                out.push_str(self.symbols.group);
            }
            out.push(self.digit(digit));
        }
        if !digits.fraction.is_empty() {
            out.push_str(self.symbols.decimal);
            out += &self.localized(&digits.fraction);
        }
        self.between(digits.negative, &out, pattern, currency)
    }

    /// Writes ASCII digits in the locale's.
    pub fn localized(&self, digits: &str) -> String {
        digits.bytes().map(|b| self.digit(b)).collect()
    }

    /// A byte that is no digit, as those of `NaN` in [`number_format`]'s text
    /// are, is written as it is.
    fn digit(&self, ascii: u8) -> char {
        if !ascii.is_ascii_digit() {
            return char::from(ascii);
        }
        self.digits[usize::from(ascii - b'0')]
    }

    /// Writes a pattern's affixes around a number.
    fn between(&self, negative: bool, number: &str, pattern: &Pattern, currency: &str) -> String {
        let (prefix, suffix) = self.affixes(pattern, negative, currency);
        format!("{prefix}{number}{suffix}")
    }

    /// The text before and after a number of one sign.
    pub fn affixes(&self, pattern: &Pattern, negative: bool, currency: &str) -> (String, String) {
        let Affixes { prefix, suffix } = match negative {
            true => &pattern.negative,
            false => &pattern.positive,
        };
        let text = |parts: &Vec<Part>| {
            let text = parts.iter().map(|part| match part {
                Part::Percent => self.symbols.percent,
                Part::Minus => self.symbols.minus,
                Part::Plus => self.symbols.plus,
                Part::Currency => currency,
                Part::Text(text) => text,
            });
            text.collect()
        };
        (text(prefix), text(suffix))
    }

    /// Writes a count of a thing, which has no sign of its own.
    pub fn count(&self, count: &str, negative: bool) -> String {
        let digits = Digits {
            negative,
            whole: count.to_string(),
            fraction: String::new(),
        };
        self.write(&digits, &self.decimal, true, "")
    }

    /// Writes a Float times ten to the `shift`, with its fewest digits after
    /// the point rounded to `most`, and at least `least`.
    fn float(
        &self,
        value: f64,
        (pattern, shift): (&Pattern, usize),
        (least, most): (usize, usize),
        group: bool,
    ) -> String {
        if value.is_nan() {
            return self.between(false, self.symbols.nan, pattern, "");
        }
        if value.is_infinite() {
            return self.between(value < 0.0, self.symbols.infinity, pattern, "");
        }
        let mut digits = Digits::of_float(value, shift);
        digits.round(most);
        let kept = digits.fraction.trim_end_matches('0').len();
        let kept = kept.max(least.min(digits.fraction.len()));
        digits.fraction.truncate(kept);
        digits.fraction += &"0".repeat(least - kept.min(least));
        self.write(&digits, pattern, group, "")
    }
}

/// Holds the digits after the point to `0 <= min <= max`, each past `i64`
/// taken as the nearest one.
fn fraction_bounds(function: &str, min: &Int, max: &Int) -> Result<(usize, usize), String> {
    let (min, max) = (min.saturated(), max.saturated());
    match (usize::try_from(min), usize::try_from(max)) {
        (Ok(least), Ok(most)) if least <= most => Ok((least, most)),
        _ => Err(format!(
            "{function}: the fraction digits must satisfy 0 <= min_fraction <= max_fraction, got {min} and {max}"
        )),
    }
}

/// Holds a count of digits to one the engine writes: a string has the bytes
/// of the largest Int at most, as `String.repeat`'s does.
fn writable(function: &str, digits: usize) -> Result<usize, String> {
    const MOST: i64 = MAX_SHIFT / 8;
    match i64::try_from(digits) {
        Ok(0..=MOST) => Ok(digits),
        _ => Err(too_many(function, digits)),
    }
}

fn too_many(function: &str, digits: impl std::fmt::Display) -> String {
    format!("{function}: {digits} digits are more than memory holds")
}

/// `Int.format`: at least `min_digits` digits. The error is a fault's text,
/// here and in the functions below.
pub fn int_format(
    data: &Data,
    locale: &str,
    value: &Int,
    grouping: bool,
    min_digits: &Int,
) -> Result<String, String> {
    const NAME: &str = "Int.format";
    let least = min_digits
        .as_i64()
        .ok_or_else(|| too_many(NAME, min_digits))?;
    let least = writable(NAME, least.try_into().unwrap_or(0))?;
    let numbers = Numbers::of(data, locale);
    let mut digits = Digits::of(&value.to_string());
    let missing = least.saturating_sub(digits.whole.len());
    digits.whole = "0".repeat(missing) + &digits.whole;
    Ok(numbers.write(&digits, &numbers.decimal, grouping, ""))
}

/// `Float.format`.
pub fn float_format(
    data: &Data,
    locale: &str,
    value: f64,
    min_fraction: &Int,
    max_fraction: &Int,
    grouping: bool,
) -> Result<String, String> {
    const NAME: &str = "Float.format";
    let (least, most) = fraction_bounds(NAME, min_fraction, max_fraction)?;
    let places = (writable(NAME, least)?, most);
    let numbers = Numbers::of(data, locale);
    Ok(numbers.float(value, (&numbers.decimal, 0), places, grouping))
}

/// `Float.format_percent`.
pub fn float_format_percent(
    data: &Data,
    locale: &str,
    value: f64,
    max_fraction: &Int,
) -> Result<String, String> {
    let places = fraction_bounds("Float.format_percent", &Int::ZERO, max_fraction)?;
    let numbers = Numbers::of(data, locale);
    Ok(numbers.float(value, (&numbers.percent, 2), places, true))
}

/// `Decimal.format`: every digit of `text`, a Decimal's, which std has
/// rounded.
pub fn decimal_format(
    data: &Data,
    locale: &str,
    text: &str,
    min_fraction: &Int,
    max_fraction: &Int,
    grouping: bool,
) -> Result<String, String> {
    fraction_bounds("Decimal.format", min_fraction, max_fraction)?;
    let numbers = Numbers::of(data, locale);
    Ok(numbers.write(&Digits::of(text), &numbers.decimal, grouping, ""))
}

/// `Decimal.format_percent`: `text` is the value times 100.
pub fn decimal_format_percent(
    data: &Data,
    locale: &str,
    text: &str,
    min_fraction: &Int,
    max_fraction: &Int,
) -> Result<String, String> {
    fraction_bounds("Decimal.format_percent", min_fraction, max_fraction)?;
    let numbers = Numbers::of(data, locale);
    Ok(numbers.write(&Digits::of(text), &numbers.percent, true, ""))
}

/// When a number's digits are written in groups.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grouping {
    /// When the locale writes groups in a number this long.
    Auto,
    Never,
    /// Not when the first group would be of one digit.
    Min2,
}

/// How [`number_format`] writes a number.
#[derive(Clone, Debug)]
pub struct NumberStyle {
    /// The number is a percentage, and is written with its sign.
    pub percent: bool,
    pub grouping: Grouping,
    pub min_integer: usize,
    pub min_fraction: usize,
    /// Every digit after the point is written when there is no most.
    pub max_fraction: Option<usize>,
}

/// Writes a decimal text (`-1234.5`) as a message does
/// (internal/stdformat's Number).
pub fn number_format(data: &Data, locale: &str, text: &str, style: &NumberStyle) -> String {
    let numbers = Numbers::of(data, locale);
    let pattern = if style.percent {
        &numbers.percent
    } else {
        &numbers.decimal
    };
    let mut digits = Digits::of(text);
    if let Some(most) = style.max_fraction {
        digits.round(most);
        let kept = digits.fraction.trim_end_matches('0').len();
        let kept = kept.max(style.min_fraction.min(digits.fraction.len()));
        digits.fraction.truncate(kept);
    }
    let zeros = |least: usize, digits: &str| "0".repeat(least.saturating_sub(digits.len()));
    digits.fraction += &zeros(style.min_fraction, &digits.fraction);
    digits.whole = zeros(style.min_integer, &digits.whole) + &digits.whole;
    digits.negative &= !digits.is_zero();
    let group = match style.grouping {
        Grouping::Auto => true,
        Grouping::Never => false,
        Grouping::Min2 => digits.whole.len() >= pattern.primary + 2,
    };
    numbers.write(&digits, pattern, group, "")
}
