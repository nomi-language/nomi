//! DER, as Go's `encoding/asn1` and `x/crypto/cryptobyte` read it.
//!
//! A key is refused with the text Go's parser gives, so [`Fields`] reads a
//! SEQUENCE's fields by `encoding/asn1`'s rules and in its order. `strict`
//! has cryptobyte's, which Go reads a certificate, the inside of a public key
//! and an ECDSA signature with. The rest writes DER.

use num_bigint::{BigInt, BigUint};

pub(crate) const BOOLEAN: u8 = 1;
pub(crate) const INTEGER: u8 = 2;
pub(crate) const BIT_STRING: u8 = 3;
pub(crate) const OCTET_STRING: u8 = 4;
pub(crate) const NULL: u8 = 5;
pub(crate) const OID: u8 = 6;
pub(crate) const SEQUENCE: u8 = 0x30;

const CONTEXT: u8 = 2;

fn structure(text: &str) -> String {
    format!("asn1: structure error: {text}")
}

fn syntax(text: &str) -> String {
    format!("asn1: syntax error: {text}")
}

/// What a field must be: its tag, whether it is constructed, and the name of
/// the Go type it is read into, which is in the text of a refusal.
#[derive(Clone, Copy)]
pub(crate) struct Want {
    tag: Option<i64>,
    constructed: bool,
    name: &'static str,
}

impl Want {
    const fn plain(tag: u8, name: &'static str) -> Want {
        Want {
            tag: Some(tag as i64),
            constructed: false,
            name,
        }
    }

    const fn sequence(name: &'static str) -> Want {
        Want {
            tag: Some(16),
            constructed: true,
            name,
        }
    }

    const ANY: Want = Want {
        tag: None,
        constructed: false,
        name: "RawValue",
    };

    fn matches(&self, header: &Header) -> bool {
        self.tag.is_none_or(|tag| {
            header.class == 0 && header.tag == tag && header.constructed == self.constructed
        })
    }
}

struct Header {
    class: u8,
    tag: i64,
    length: usize,
    constructed: bool,
}

/// Reads a tag and length, and answers the offset after them.
fn header(bytes: &[u8], mut at: usize) -> Result<(Header, usize), String> {
    let truncated = || syntax("truncated tag or length");
    let first = *bytes.get(at).ok_or_else(truncated)?;
    at += 1;
    let mut header = Header {
        class: first >> 6,
        tag: i64::from(first & 0x1f),
        length: 0,
        constructed: first & 0x20 != 0,
    };
    if header.tag == 0x1f {
        (header.tag, at) = base128(bytes, at)?;
        if header.tag < 0x1f {
            return Err(syntax("non-minimal tag"));
        }
    }
    let length = *bytes.get(at).ok_or_else(truncated)?;
    at += 1;
    if length & 0x80 == 0 {
        header.length = usize::from(length);
        return Ok((header, at));
    }
    if length == 0x80 {
        return Err(syntax("indefinite length found (not DER)"));
    }
    for _ in 0..length & 0x7f {
        let byte = *bytes.get(at).ok_or_else(truncated)?;
        at += 1;
        if header.length >= 1 << 23 {
            return Err(structure("length too large"));
        }
        header.length = header.length << 8 | usize::from(byte);
        if header.length == 0 {
            return Err(structure("superfluous leading zeros in length"));
        }
    }
    if header.length < 0x80 {
        return Err(structure("non-minimal length"));
    }
    Ok((header, at))
}

fn base128(bytes: &[u8], mut at: usize) -> Result<(i64, usize), String> {
    let mut value = 0i64;
    for index in 0.. {
        let Some(&byte) = bytes.get(at) else {
            break;
        };
        if index == 5 {
            return Err(structure("base 128 integer too large"));
        }
        if index == 0 && byte == 0x80 {
            return Err(syntax("integer is not minimally encoded"));
        }
        value = value << 7 | i64::from(byte & 0x7f);
        at += 1;
        if byte & 0x80 == 0 {
            if value > i64::from(i32::MAX) {
                return Err(structure("base 128 integer too large"));
            }
            return Ok((value, at));
        }
    }
    Err(syntax("truncated base 128 integer"))
}

/// A field's content, and the whole of it with its tag and length.
#[derive(Clone, Copy)]
struct Element<'a> {
    content: &'a [u8],
    whole: &'a [u8],
}

/// The fields of a SEQUENCE, read in order. Go ignores what follows the last
/// one it wants.
pub(crate) struct Fields<'a> {
    bytes: &'a [u8],
    at: usize,
}

/// Reads a SEQUENCE of the Go struct `name` from the start of `der`, and
/// answers what follows it too.
pub(crate) fn unmarshal<'a, T>(
    der: &'a [u8],
    name: &'static str,
    read: impl FnOnce(&mut Fields<'a>) -> Result<T, String>,
) -> Result<(T, &'a [u8]), String> {
    let mut outer = Fields { bytes: der, at: 0 };
    let value = outer.sequence(name, read)?;
    Ok((value, &der[outer.at..]))
}

/// An OCTET STRING at the start of `der`.
pub(crate) fn unmarshal_octets(der: &[u8]) -> Result<&[u8], String> {
    Fields { bytes: der, at: 0 }.octets()
}

/// An OBJECT IDENTIFIER's content at the start of `der`.
pub(crate) fn unmarshal_oid(der: &[u8]) -> Result<&[u8], String> {
    Fields { bytes: der, at: 0 }.oid()
}

impl<'a> Fields<'a> {
    /// The next field, or `None` when it is absent. What an optional field's
    /// place holds instead is left for the next.
    fn optional(&mut self, want: Want) -> Result<Option<Element<'a>>, String> {
        if self.at == self.bytes.len() {
            return Ok(None);
        }
        let (header, at) = header(self.bytes, self.at)?;
        self.element(want, &header, at)
    }

    fn element(
        &mut self,
        want: Want,
        header: &Header,
        at: usize,
    ) -> Result<Option<Element<'a>>, String> {
        if !want.matches(header) {
            return Ok(None);
        }
        let content = self
            .bytes
            .get(at..at + header.length)
            .ok_or_else(|| syntax("data truncated"))?;
        let whole = &self.bytes[self.at..at + header.length];
        self.at = at + header.length;
        Ok(Some(Element { content, whole }))
    }

    fn required(&mut self, want: Want) -> Result<Element<'a>, String> {
        if self.at == self.bytes.len() {
            return Err(syntax("sequence truncated"));
        }
        if let Some(element) = self.optional(want)? {
            return Ok(element);
        }
        let (found, at) = header(self.bytes, self.at)?;
        Err(structure(&format!(
            "tags don't match ({} vs {{class:{} tag:{} length:{} isCompound:{}}}) \
             {{optional:false explicit:false application:false private:false \
             defaultValue:<nil> tag:<nil> stringType:0 timeType:0 set:false \
             omitEmpty:false}} {} @{at}",
            want.tag.unwrap_or(-1),
            found.class,
            found.tag,
            found.length,
            found.constructed,
            want.name,
        )))
    }

    /// An optional field inside the explicit context tag `tag`.
    fn explicit(&mut self, tag: i64, want: Want) -> Result<Option<Element<'a>>, String> {
        if self.at == self.bytes.len() {
            return Ok(None);
        }
        let (outer, at) = header(self.bytes, self.at)?;
        if at == self.bytes.len() {
            return Err(structure("explicit tag has no child"));
        }
        if outer.class != CONTEXT || outer.tag != tag || !(outer.length == 0 || outer.constructed) {
            return Ok(None);
        }
        if outer.length == 0 {
            return Err(structure("zero length explicit tag was not an asn1.Flag"));
        }
        let (inner, at) = header(self.bytes, at)?;
        self.element(want, &inner, at)
    }

    pub(crate) fn sequence<T>(
        &mut self,
        name: &'static str,
        read: impl FnOnce(&mut Fields<'a>) -> Result<T, String>,
    ) -> Result<T, String> {
        let bytes = self.required(Want::sequence(name))?.content;
        read(&mut Fields { bytes, at: 0 })
    }

    pub(crate) fn int(&mut self) -> Result<i64, String> {
        let content = self.required(Want::plain(INTEGER, "int"))?.content;
        check_integer(content)?;
        if content.len() > 8 {
            return Err(structure("integer too large"));
        }
        let sign = if content[0] & 0x80 == 0 { 0 } else { -1 };
        Ok(content
            .iter()
            .fold(sign, |value, &byte| value << 8 | i64::from(byte)))
    }

    pub(crate) fn big(&mut self) -> Result<BigInt, String> {
        big(self.required(Want::plain(INTEGER, ""))?.content)
    }

    pub(crate) fn optional_big(&mut self) -> Result<Option<BigInt>, String> {
        self.optional(Want::plain(INTEGER, ""))?
            .map(|element| big(element.content))
            .transpose()
    }

    pub(crate) fn octets(&mut self) -> Result<&'a [u8], String> {
        Ok(self.required(Want::plain(OCTET_STRING, ""))?.content)
    }

    pub(crate) fn oid(&mut self) -> Result<&'a [u8], String> {
        let element = self.required(Want::plain(OID, "ObjectIdentifier"))?;
        arcs(element.content)?;
        Ok(element.content)
    }

    pub(crate) fn explicit_oid(&mut self, tag: i64) -> Result<Option<&'a [u8]>, String> {
        let want = Want::plain(OID, "ObjectIdentifier");
        let Some(element) = self.explicit(tag, want)? else {
            return Ok(None);
        };
        arcs(element.content)?;
        Ok(Some(element.content))
    }

    /// A BIT STRING's bits, shifted down to end on a byte.
    pub(crate) fn bits(&mut self) -> Result<Vec<u8>, String> {
        let want = Want::plain(BIT_STRING, "BitString");
        bits(self.required(want)?.content)
    }

    pub(crate) fn explicit_bits(&mut self, tag: i64) -> Result<Option<Vec<u8>>, String> {
        let want = Want::plain(BIT_STRING, "BitString");
        self.explicit(tag, want)?
            .map(|element| bits(element.content))
            .transpose()
    }

    /// Any value with its tag and length, empty when there is none.
    pub(crate) fn raw(&mut self) -> Result<&'a [u8], String> {
        Ok(self
            .optional(Want::ANY)?
            .map_or(&[][..], |element| element.whole))
    }

    /// An optional SEQUENCE OF the Go struct `name`, empty when absent.
    pub(crate) fn optional_list<T>(
        &mut self,
        name: &'static str,
        read: impl Fn(&mut Fields<'a>) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        let Some(list) = self.optional(Want::sequence(""))? else {
            return Ok(Vec::new());
        };
        let bytes = list.content;
        // Go looks at every element's tag and length before it reads any.
        let mut at = 0;
        while at < bytes.len() {
            let (element, from) = header(bytes, at)?;
            if !Want::sequence("").matches(&element) {
                return Err(structure("sequence tag mismatch"));
            }
            at = from + element.length;
            if at > bytes.len() {
                return Err(syntax("truncated sequence"));
            }
        }
        let mut items = Fields { bytes, at: 0 };
        let mut out = Vec::new();
        while items.at < bytes.len() {
            out.push(items.sequence(name, &read)?);
        }
        Ok(out)
    }
}

fn check_integer(content: &[u8]) -> Result<(), String> {
    if content.is_empty() {
        return Err(structure("empty integer"));
    }
    if !is_minimal(content) {
        return Err(structure("integer not minimally-encoded"));
    }
    Ok(())
}

fn is_minimal(content: &[u8]) -> bool {
    !matches!(content, [0, 0..=0x7f, ..] | [0xff, 0x80..=0xff, ..])
}

fn big(content: &[u8]) -> Result<BigInt, String> {
    check_integer(content)?;
    Ok(BigInt::from_signed_bytes_be(content))
}

pub(crate) fn bits(content: &[u8]) -> Result<Vec<u8>, String> {
    let Some((&unused, bytes)) = content.split_first() else {
        return Err(syntax("zero length BIT STRING"));
    };
    let last = bytes.last().copied();
    if unused > 7 || (unused > 0 && last.is_none_or(|last| last & ((1 << unused) - 1) != 0)) {
        return Err(syntax("invalid padding bits in BIT STRING"));
    }
    if unused == 0 {
        return Ok(bytes.to_vec());
    }
    let mut above = 0;
    Ok(bytes
        .iter()
        .map(|&byte| {
            let shifted = above << (8 - unused) | byte >> unused;
            above = byte;
            shifted
        })
        .collect())
}

/// The numbers of an OBJECT IDENTIFIER.
pub(crate) fn arcs(content: &[u8]) -> Result<Vec<i64>, String> {
    if content.is_empty() {
        return Err(syntax("zero length OBJECT IDENTIFIER"));
    }
    let (first, mut at) = base128(content, 0)?;
    let mut out = match first {
        0..80 => vec![first / 40, first % 40],
        _ => vec![2, first - 80],
    };
    while at < content.len() {
        let (arc, next) = base128(content, at)?;
        out.push(arc);
        at = next;
    }
    Ok(out)
}

/// DER as cryptobyte reads it. `None` is a refusal, which names no reason.
pub(crate) mod strict {
    use super::*;

    /// An element with a tag of one byte.
    #[derive(Clone, Copy)]
    pub(crate) struct Item<'a> {
        pub(crate) tag: u8,
        pub(crate) content: &'a [u8],
        /// The element with its tag and length.
        pub(crate) whole: &'a [u8],
    }

    /// Takes the next element off the front of `bytes`.
    pub(crate) fn any<'a>(bytes: &mut &'a [u8]) -> Option<Item<'a>> {
        let all = *bytes;
        let (&tag, rest) = all.split_first()?;
        // Go refuses a tag of several bytes.
        if tag & 0x1f == 0x1f {
            return None;
        }
        let (&length, mut rest) = rest.split_first()?;
        let mut size = usize::from(length);
        if length & 0x80 != 0 {
            let count = usize::from(length & 0x7f);
            if !(1..=4).contains(&count) {
                return None;
            }
            let digits = rest.get(..count)?;
            rest = &rest[count..];
            size = digits
                .iter()
                .fold(0, |size, &byte| size << 8 | usize::from(byte));
            if size < 128 || digits[0] == 0 {
                return None;
            }
        }
        let content = rest.get(..size)?;
        *bytes = &rest[size..];
        Some(Item {
            tag,
            content,
            whole: &all[..all.len() - bytes.len()],
        })
    }

    /// Takes the element with the one-byte tag `tag` off the front of
    /// `bytes`, and answers its content.
    pub(crate) fn element<'a>(bytes: &mut &'a [u8], tag: u8) -> Option<&'a [u8]> {
        any(bytes)
            .filter(|item| item.tag == tag)
            .map(|item| item.content)
    }

    /// The content of an element that may be left out, or `None` inside when
    /// it is.
    pub(crate) fn optional<'a>(bytes: &mut &'a [u8], tag: u8) -> Option<Option<&'a [u8]>> {
        match bytes.first() {
            Some(&next) if next == tag => element(bytes, tag).map(Some),
            _ => Some(None),
        }
    }

    pub(crate) fn boolean(bytes: &mut &[u8]) -> Option<bool> {
        match element(bytes, BOOLEAN)? {
            [0] => Some(false),
            [0xff] => Some(true),
            _ => None,
        }
    }

    /// A BIT STRING's bits, shifted down to end on a byte.
    pub(crate) fn bits(bytes: &mut &[u8]) -> Option<Vec<u8>> {
        super::bits(element(bytes, BIT_STRING)?).ok()
    }

    pub(crate) fn integer<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
        let content = element(bytes, INTEGER)?;
        (!content.is_empty() && is_minimal(content)).then_some(content)
    }

    /// An INTEGER that is not negative, without its leading zero.
    pub(crate) fn natural<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
        match integer(bytes)? {
            [first, ..] if first & 0x80 != 0 => None,
            [0, rest @ ..] if !rest.is_empty() => Some(rest),
            content => Some(content),
        }
    }

    /// An OBJECT IDENTIFIER's content.
    pub(crate) fn oid<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
        let content = element(bytes, OID)?;
        let mut arc = 0u32;
        let mut length = 0;
        for &byte in content {
            if length == 5 || arc >= 1 << 24 || (length == 0 && byte == 0x80) {
                return None;
            }
            arc = arc << 7 | u32::from(byte & 0x7f);
            length += 1;
            if byte & 0x80 == 0 {
                (arc, length) = (0, 0);
            }
        }
        (length == 0 && !content.is_empty()).then_some(content)
    }
}

/// An element with the tag byte `tag`.
pub(crate) fn write(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let length = content.len();
    if length < 0x80 {
        out.push(length as u8);
    } else {
        let bytes = length.to_be_bytes();
        let bytes = &bytes[length.leading_zeros() as usize / 8..];
        out.push(0x80 | bytes.len() as u8);
        out.extend_from_slice(bytes);
    }
    out.extend_from_slice(content);
    out
}

/// A SEQUENCE of elements already written.
pub(crate) fn write_sequence(parts: &[Vec<u8>]) -> Vec<u8> {
    write(SEQUENCE, &parts.concat())
}

pub(crate) fn write_int(value: i64) -> Vec<u8> {
    write(INTEGER, &BigInt::from(value).to_signed_bytes_be())
}

pub(crate) fn write_natural(value: &BigUint) -> Vec<u8> {
    write(INTEGER, &BigInt::from(value.clone()).to_signed_bytes_be())
}

/// A BIT STRING of whole bytes.
pub(crate) fn write_bits(bytes: &[u8]) -> Vec<u8> {
    write(BIT_STRING, &[&[0], bytes].concat())
}
