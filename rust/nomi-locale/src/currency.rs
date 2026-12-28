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

/// Why `text` is no custom currency's, `PTS:0`, in the words `nomi` has for a
/// manifest's.
pub fn custom_currency_problem(data: &Data, text: &str) -> Option<String> {
    let (code, digits) = match text.split_once(':') {
        Some((code, digits)) => (code, Some(digits)),
        None => (text, None),
    };
    let iso = || format!("`{code}` is an ISO 4217 currency, which is not a custom one");
    if currency_check(data, code, 0) == 1 {
        return Some(format!(
            "`{code}` is not a currency code: a code is 1 to 12 of A-Z and 0-9, starting with a letter"
        ));
    }
    let Some(digits) = digits else {
        return Some(match data.currencies.contains_key(code) {
            true => iso(),
            false => format!(
                "`{code}` names no minor digits: write the code, a colon and the digits, as {code}:2"
            ),
        });
    };
    let count = currency_digits_of(data, text);
    if count < 0 {
        return Some(format!(
            "`{digits}` is not a count of minor digits: write a whole number from 0 to 18, as {code}:2"
        ));
    }
    match currency_check(data, code, count) {
        2 => Some(iso()),
        3 => Some(format!("a currency has 0 to 18 minor digits, not {count}")),
        _ => None,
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
