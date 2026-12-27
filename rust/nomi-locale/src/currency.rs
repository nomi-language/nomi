//! std's currency functions that read ISO 4217 (internal/stdformat,
//! money.go).

use crate::data::{Data, DEFAULT_CURRENCY_DIGITS};

/// Whether `code` makes a currency: an ISO one when `digits` is negative, and
/// else a custom one with that many minor digits. The answers are
/// std/currency's: 0 it does, 1 it is not a code, 2 a custom one is an ISO
/// one's, 3 it has too many digits, 4 it is no ISO one's.
pub fn currency_check(data: &Data, code: &str, digits: i64) -> i64 {
    const MOST_DIGITS: i64 = 18;
    let shaped = (1..=12).contains(&code.len())
        && code.starts_with(|c: char| c.is_ascii_uppercase())
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    match (data.currencies.contains_key(code), digits) {
        _ if !shaped => 1,
        (true, ..0) => 0,
        (false, ..0) => 4,
        (true, _) => 2,
        (false, _) if digits > MOST_DIGITS => 3,
        _ => 0,
    }
}

/// The minor digits of a currency's text: those after a custom one's `:`, or
/// -1 when they are no whole number, or an ISO code's.
pub fn currency_digits_of(data: &Data, text: &str) -> i64 {
    match text.split_once(':') {
        Some((_, digits)) => digits
            .parse()
            .ok()
            .filter(|n: &i64| *n >= 0 && n.to_string() == digits)
            .unwrap_or(-1),
        None => *data
            .currencies
            .get(text)
            .unwrap_or(&DEFAULT_CURRENCY_DIGITS),
    }
}
