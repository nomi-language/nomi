//! `Byte`'s and `Bytes`'s functions (rt/bytes.go, rt/bytesread.go,
//! rt/bytesbulk.go).

use nomi_num::Int;
use nomi_rt::{Bytes, Halt};

use crate::fault;
use crate::text::{length, MAX_BYTES};
use crate::value::Tried;

/// `Byte.wrapping_shift_left`. A count of 8 or more leaves nothing.
pub(crate) fn shift_left(b: u8, count: &Int) -> Result<u8, Halt> {
    Ok(b.checked_shl(shift_count(count)?).unwrap_or(0))
}

/// `Byte.wrapping_shift_right`, by the same rule.
pub(crate) fn shift_right(b: u8, count: &Int) -> Result<u8, Halt> {
    Ok(b.checked_shr(shift_count(count)?).unwrap_or(0))
}

fn shift_count(count: &Int) -> Result<u32, Halt> {
    let n = count.saturated();
    if n < 0 {
        return Err(fault(format!(
            "a Byte shift's count is a NonNegativeInt, got {n}"
        )));
    }
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

/// `Bytes.get`.
pub(crate) fn get(data: &[u8], at: &Int) -> Option<u8> {
    data.get(position(data, at)?).copied()
}

/// Where `at` is in `data`, or `None` outside it.
fn position(data: &[u8], at: &Int) -> Option<usize> {
    let i = usize::try_from(at.as_i64()?).ok()?;
    (i < data.len()).then_some(i)
}

/// `Bytes.slice`: the bytes from `start` up to `end`, both clamped.
pub(crate) fn slice(data: &[u8], start: &Int, end: &Int) -> Bytes {
    let range = clamp(data, start)..clamp(data, end);
    data.get(range).unwrap_or_default().into()
}

fn clamp(data: &[u8], at: &Int) -> usize {
    usize::try_from(at.saturated().max(0))
        .unwrap_or(usize::MAX)
        .min(data.len())
}

pub(crate) fn concat(a: &[u8], b: &[u8]) -> Bytes {
    concat_all(vec![a, b])
}

pub(crate) fn concat_all(parts: Vec<&[u8]>) -> Bytes {
    Bytes::from(&parts.concat()[..])
}

pub(crate) fn from_list(items: Vec<u8>) -> Bytes {
    Bytes::from(&items[..])
}

/// `Bytes.to_string`, for UTF-8 alone.
pub(crate) fn to_string(data: &[u8]) -> Tried<&str> {
    Tried(std::str::from_utf8(data).map_err(|_| "invalid UTF-8"))
}

/// `Bytes.valid_utf8_length`: how many bytes `data` starts with that are
/// whole UTF-8 sequences.
pub(crate) fn valid_length(data: &[u8]) -> usize {
    std::str::from_utf8(data).map_or_else(|e| e.valid_up_to(), str::len)
}

/// `Bytes.code_point_at`: the code point whose sequence starts at `at`, and
/// how many bytes the sequence has.
pub(crate) fn code_point_at(data: &[u8], at: &Int) -> Option<(char, usize)> {
    let rest = &data[position(data, at)?..];
    let sequence = &rest[..rest.len().min(4)];
    let valid = &sequence[..valid_length(sequence)];
    let c = std::str::from_utf8(valid).ok()?.chars().next()?;
    Some((c, c.len_utf8()))
}

/// What `find` answers for the bytes from `from` up to `stop`, both clamped,
/// as a position in the whole of `data`.
fn find_in(
    data: &[u8],
    from: &Int,
    stop: &Int,
    find: impl FnOnce(&[u8]) -> Option<usize>,
) -> Option<usize> {
    let start = clamp(data, from);
    let end = clamp(data, stop).max(start);
    Some(start + find(&data[start..end])?)
}

pub(crate) fn index_of(data: &[u8], needle: &[u8], from: &Int, stop: &Int) -> Option<usize> {
    find_in(data, from, stop, |w| find(w, needle))
}

pub(crate) fn index_of_byte(data: &[u8], b: u8, from: &Int, stop: &Int) -> Option<usize> {
    find_in(data, from, stop, |w| w.iter().position(|&x| x == b))
}

pub(crate) fn index_of_any(data: &[u8], set: &[u8], from: &Int, stop: &Int) -> Option<usize> {
    let set = Set::of(set);
    find_in(data, from, stop, |w| w.iter().position(|&b| set.has(b)))
}

pub(crate) fn index_of_none(data: &[u8], set: &[u8], from: &Int, stop: &Int) -> Option<usize> {
    let set = Set::of(set);
    find_in(data, from, stop, |w| w.iter().position(|&b| !set.has(b)))
}

pub(crate) fn last_index_of_byte(data: &[u8], b: u8) -> Option<usize> {
    data.iter().rposition(|&x| x == b)
}

pub(crate) fn last_index_of_any(data: &[u8], set: &[u8]) -> Option<usize> {
    let set = Set::of(set);
    data.iter().rposition(|&b| set.has(b))
}

pub(crate) fn last_index_of_none(data: &[u8], set: &[u8]) -> Option<usize> {
    let set = Set::of(set);
    data.iter().rposition(|&b| !set.has(b))
}

struct Set([bool; 256]);

impl Set {
    fn of(bytes: &[u8]) -> Set {
        let mut set = Set([false; 256]);
        for &b in bytes {
            set.0[usize::from(b)] = true;
        }
        set
    }

    fn has(&self, b: u8) -> bool {
        self.0[usize::from(b)]
    }
}

/// `Bytes.contains_bytes?`.
pub(crate) fn contains(data: &[u8], needle: &[u8]) -> bool {
    find(data, needle).is_some()
}

/// Where `needle` first is in `data`, in time linear in both (Knuth, Morris
/// and Pratt's search).
pub(crate) fn find(data: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    let borders = borders(needle);
    let mut matched = 0;
    for (i, &b) in data.iter().enumerate() {
        matched = extend(needle, &borders, matched, b);
        if matched == needle.len() {
            return Some(i + 1 - matched);
        }
    }
    None
}

/// For each prefix of `needle`, the length of the longest shorter prefix
/// that it also ends with.
fn borders(needle: &[u8]) -> Vec<usize> {
    let mut borders = vec![0];
    let mut matched = 0;
    for &b in &needle[1..] {
        matched = extend(needle, &borders, matched, b);
        borders.push(matched);
    }
    borders
}

/// How much of `needle` the text matches once `b` follows a match of
/// `matched` bytes, fewer than all of them.
fn extend(needle: &[u8], borders: &[usize], mut matched: usize, b: u8) -> usize {
    while matched > 0 && needle[matched] != b {
        matched = borders[matched - 1];
    }
    matched + usize::from(needle[matched] == b)
}

/// `Bytes.last_index_of`: the first place of the reversed needle in the
/// reversed data.
pub(crate) fn last_index_of(data: &[u8], needle: &[u8]) -> Option<usize> {
    let back = find(&reversed(data), &reversed(needle))?;
    Some(data.len() - needle.len() - back)
}

fn reversed(data: &[u8]) -> Vec<u8> {
    data.iter().rev().copied().collect()
}

pub(crate) fn reverse(data: &[u8]) -> Bytes {
    Bytes::from(&reversed(data)[..])
}

/// `Bytes.split`. An empty separator splits every byte from the next.
pub(crate) fn split(data: &[u8], separator: &[u8]) -> Vec<Bytes> {
    if data.is_empty() {
        return vec![data.into()];
    }
    if separator.is_empty() {
        return data.chunks(1).map(Bytes::from).collect();
    }
    let mut parts = Vec::new();
    let mut rest = data;
    while let Some(i) = find(rest, separator) {
        parts.push(rest[..i].into());
        rest = &rest[i + separator.len()..];
    }
    parts.push(rest.into());
    parts
}

/// `Bytes.count`: how many times `needle` is in `data` without overlap. An
/// empty one is before each byte and at the end.
pub(crate) fn count(data: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() {
        return data.len() + 1;
    }
    split(data, needle).len() - 1
}

/// `Bytes.uint16_be_at` and its siblings: the number `read` makes of the `N`
/// bytes at `at`, or `None` when they are not all in `data`.
pub(crate) fn read<const N: usize, T, R: From<T>>(
    data: &[u8],
    at: &Int,
    read: fn([u8; N]) -> T,
) -> Option<R> {
    let bytes = data[position(data, at)?..].first_chunk()?;
    Some(read(*bytes).into())
}

/// `Bytes.uvarint_at`: the LEB128 number of any size at `at`, and where the
/// byte after it is.
pub(crate) fn uvarint_at(data: &[u8], at: &Int) -> Result<Option<(Int, usize)>, Halt> {
    let Some(start) = position(data, at) else {
        return Ok(None);
    };
    let Some(length) = data[start..].iter().position(|&b| b < 0x80) else {
        return Ok(None);
    };
    let last = start + length;
    let mut n = Int::ZERO;
    for &b in data[start..=last].iter().rev() {
        n = &n.shl(&Int::from(7i64))? | &Int::from(i64::from(b & 0x7f));
    }
    Ok(Some((n, last + 1)))
}

/// `Bytes.varint_at`: [`uvarint_at`]'s number as a signed one, zigzag.
pub(crate) fn varint_at(data: &[u8], at: &Int) -> Result<Option<(Int, usize)>, Halt> {
    let Some((n, next)) = uvarint_at(data, at)? else {
        return Ok(None);
    };
    let half = n.shr(&Int::ONE)?;
    let odd = n.low64() & 1 == 1;
    Ok(Some((if odd { !&half } else { half }, next)))
}

/// `Bytes.xor`, for two of one length.
pub(crate) fn xor(a: &[u8], b: &[u8]) -> Option<Bytes> {
    (a.len() == b.len()).then(|| xor_repeating(a, b))
}

/// `Bytes.xor_repeating`. An empty key changes nothing.
pub(crate) fn xor_repeating(data: &[u8], key: &[u8]) -> Bytes {
    if key.is_empty() {
        return data.into();
    }
    let keyed = data.iter().zip(key.iter().cycle());
    let mixed: Vec<u8> = keyed.map(|(a, b)| a ^ b).collect();
    Bytes::from(&mixed[..])
}

/// How many bytes a `name` of `count` of them makes, when memory holds them.
pub(crate) fn byte_count(name: &str, count: &Int) -> Result<usize, Halt> {
    let Some(n) = count.as_i64().filter(|&n| n <= MAX_BYTES) else {
        return Err(fault(format!(
            "{name}: {count} bytes are more than memory holds"
        )));
    };
    length(n)
}

/// `Bytes.fill`: `count` copies of `b`.
pub(crate) fn fill(count: &Int, b: u8) -> Result<Bytes, Halt> {
    Ok(Bytes::from(&vec![b; byte_count("Bytes.fill", count)?][..]))
}
