//! std's `base64` and `hex`, as Go's `encoding/base64` and `encoding/hex`
//! read and write them (rt/encoding.go).

use nomi_rt::Bytes;
use nomi_text::quote::quote_char;

use crate::value::Tried;

const STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL_SAFE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub(crate) fn base64_encode(data: &[u8], padded: bool) -> String {
    encode_with(STANDARD, data, padded)
}

pub(crate) fn base64_encode_url(data: &[u8], padded: bool) -> String {
    encode_with(URL_SAFE, data, padded)
}

fn encode_with(alphabet: &[u8; 64], data: &[u8], padded: bool) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for group in data.chunks(3) {
        let at = |i: usize| u32::from(group.get(i).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            if i <= group.len() {
                let digit = bits >> (18 - 6 * i) & 0x3f;
                out.push(char::from(alphabet[digit as usize]));
            } else if padded {
                out.push('=');
            }
        }
    }
    out
}

pub(crate) fn base64_decode(text: &[u8]) -> Tried<Bytes, String> {
    decode_with(STANDARD, text)
}

pub(crate) fn base64_decode_url(text: &[u8]) -> Tried<Bytes, String> {
    decode_with(URL_SAFE, text)
}

/// Reads a text that ends in `=` as padded and any other as not.
fn decode_with(alphabet: &[u8; 64], text: &[u8]) -> Tried<Bytes, String> {
    let last = text.iter().rfind(|b| !matches!(b, b'\n' | b'\r'));
    let read = read_groups(alphabet, text, last == Some(&b'='));
    Tried(match read {
        Ok(data) => Ok(Bytes::from(&data[..])),
        Err(at) => Err(format!("invalid base64 at byte {at}")),
    })
}

/// The octets of a text that has to be padded.
pub(crate) fn base64_padded(text: &[u8]) -> Option<Vec<u8>> {
    read_groups(STANDARD, text, true).ok()
}

/// The octets, or the index Go names for the first mistake.
fn read_groups(alphabet: &[u8; 64], text: &[u8], padded: bool) -> Result<Vec<u8>, usize> {
    let mut digits = [None; 256];
    for (value, &b) in (0u32..).zip(alphabet) {
        digits[usize::from(b)] = Some(value);
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0, 0);
    // Line ends are no part of the text.
    let mut chars = text.iter().enumerate();
    let mut chars = std::iter::from_fn(|| chars.find(|(_, b)| !matches!(b, b'\n' | b'\r')));
    while let Some((at, &b)) = chars.next() {
        if let Some(digit) = digits[usize::from(b)] {
            bits = bits << 6 | digit;
            count += 1;
            if count == 4 {
                out.extend(&bits.to_be_bytes()[1..]);
                (bits, count) = (0, 0);
            }
            continue;
        }
        if b != b'=' || !padded || count < 2 {
            return Err(at);
        }
        if count == 2 {
            match chars.next() {
                None => return Err(text.len()),
                Some((_, b'=')) => {}
                // Go names the byte before the one that should be padding.
                Some((next, _)) => return Err(next - 1),
            }
        }
        if let Some((after, _)) = chars.next() {
            return Err(after);
        }
        push_part(&mut out, bits, count);
        return Ok(out);
    }
    if count == 1 || count > 0 && padded {
        return Err(text.len() - count);
    }
    push_part(&mut out, bits, count);
    Ok(out)
}

/// The octets of a last group of `count` digits, which is fewer than four.
fn push_part(out: &mut Vec<u8>, bits: u32, count: usize) {
    let octets = (bits << (6 * (4 - count))).to_be_bytes();
    out.extend(&octets[1..(count).max(1)]);
}

pub(crate) fn hex_encode(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn hex_decode(text: &[u8]) -> Tried<Bytes, String> {
    let digit = |b: u8| char::from(b).to_digit(16);
    if let Some(at) = text.iter().position(|&b| digit(b).is_none()) {
        let at_byte = format!("at byte {at}");
        return Tried(Err(if text[at].is_ascii() {
            let shown = quote_char(char::from(text[at]));
            format!("invalid hex digit {shown} {at_byte}")
        } else {
            // Part of a character of several bytes, which no digit is.
            format!("invalid hex digit {at_byte}")
        }));
    }
    if !text.len().is_multiple_of(2) {
        let count = text.len();
        return Tried(Err(format!(
            "hex text has an odd number of digits ({count})"
        )));
    }
    let digits: Vec<u8> = text.iter().filter_map(|&b| Some(digit(b)? as u8)).collect();
    let octets: Vec<u8> = digits.chunks(2).map(|d| d[0] << 4 | d[1]).collect();
    Tried(Ok(Bytes::from(&octets[..])))
}
