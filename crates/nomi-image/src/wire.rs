//! The bytes: a reader and a writer for the format's primitives, and the
//! macros that make a record's or an enum's codec from its declaration.

use std::fmt;
use std::ops::Deref;

use crate::code::Named;
use crate::model::{Pos, StrId};

/// Why bytes are not an image, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    /// The offset of the malformed value from the image's start.
    pub offset: usize,
    pub message: String,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "image byte {}: {}", self.offset, self.message)
    }
}

impl std::error::Error for DecodeError {}

pub(crate) type Result<T> = std::result::Result<T, DecodeError>;

/// A list. Nil and empty are two values on the wire, and an image keeps which
/// one it held; a reader of the program treats both as no elements.
#[derive(Clone, Debug, PartialEq)]
pub struct List<T>(Option<Vec<T>>);

impl<T> List<T> {
    pub const NIL: List<T> = List(None);

    pub fn is_nil(&self) -> bool {
        self.0.is_none()
    }
}

impl<T> Default for List<T> {
    fn default() -> Self {
        List::NIL
    }
}

impl<T> Deref for List<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        self.0.as_deref().unwrap_or_default()
    }
}

impl<T> From<Vec<T>> for List<T> {
    fn from(items: Vec<T>) -> Self {
        List(Some(items))
    }
}

impl<'a, T> IntoIterator for &'a List<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// How many entries each list of the image holds: what a reference is
/// checked against.
#[derive(Clone, Copy, Default)]
pub(crate) struct Counts {
    pub strings: usize,
    pub symbols: usize,
    pub tables: usize,
    pub val_types: usize,
    pub types: usize,
    pub funcs: usize,
    /// The current function's, once its blocks are read.
    pub instrs: usize,
}

/// Where what an image's references name is in another image, which this one is
/// read onto. An empty list has each at its own place.
#[derive(Default)]
pub(crate) struct Places {
    pub strings: Vec<u32>,
    pub symbols: Vec<u32>,
    pub tables: Vec<u32>,
    pub val_types: Vec<u32>,
    pub types: Vec<u32>,
    pub funcs: Vec<u32>,
    /// The place of an instruction, a temporary or a block is its function's
    /// own.
    pub instrs: Vec<u32>,
    pub temps: Vec<u32>,
    pub blocks: Vec<u32>,
    /// How many lines each file, by the place of its name, has above what a
    /// position counts from.
    pub above: Vec<(StrId, i32)>,
}

/// `x`, an entry of an image with these counts, as it is at `places`.
pub(crate) fn moved<T: Wire>(x: &T, counts: Counts, places: &Places) -> Result<T> {
    let mut written = Writer::default();
    x.write(&mut written);
    let reader = Reader::new(&written.out, 0, counts);
    T::read(&mut Reader {
        places: Some(places),
        ..reader
    })
}

/// A cursor over one section of an image. Offsets are the whole image's.
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    pub counts: Counts,
    pub places: Option<&'a Places>,
    last: Pos,
    file: Option<StrId>,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], at: usize, counts: Counts) -> Self {
        Reader {
            bytes,
            at,
            counts,
            places: None,
            last: Pos::default(),
            file: None,
        }
    }

    /// A reader of what this one has just read, from `start` on.
    pub fn section(&self, start: usize) -> Reader<'a> {
        Reader {
            places: self.places,
            ..Reader::new(&self.bytes[..self.at], start, self.counts)
        }
    }

    /// Where the entry `at` of a list is, by the places `of` gives.
    pub fn placed(&self, at: u32, of: impl Fn(&Places) -> &Vec<u32>) -> u32 {
        let place = self.places.and_then(|x| of(x).get(at as usize));
        place.copied().unwrap_or(at)
    }

    pub fn at(&self) -> usize {
        self.at
    }

    pub fn left(&self) -> usize {
        self.bytes.len() - self.at
    }

    /// An error about the value that starts at `at`.
    pub fn error<T>(&self, at: usize, message: impl Into<String>) -> Result<T> {
        Err(DecodeError {
            offset: at,
            message: message.into(),
        })
    }

    pub fn bytes(&mut self, n: u64, what: &str) -> Result<&'a [u8]> {
        match usize::try_from(n) {
            Ok(n) if n <= self.left() => {
                let taken = &self.bytes[self.at..self.at + n];
                self.at += n;
                Ok(taken)
            }
            _ => self.error(self.at, format!("truncated {what}")),
        }
    }

    pub fn fixed<const N: usize>(&mut self, what: &str) -> Result<[u8; N]> {
        let mut out = [0; N];
        out.copy_from_slice(self.bytes(N as u64, what)?);
        Ok(out)
    }

    pub fn byte(&mut self) -> Result<u8> {
        Ok(self.fixed::<1>("byte")?[0])
    }

    /// The byte the next read starts at, without reading it.
    pub fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// An unsigned LEB128 varint, in the shortest form.
    pub fn uv(&mut self) -> Result<u64> {
        let start = self.at;
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let Some(byte) = self.peek() else {
                return self.error(start, "truncated varint");
            };
            self.at += 1;
            let bits = u64::from(byte & 0x7f);
            if shift == 63 && byte > 1 {
                break;
            }
            value |= bits << shift;
            if byte < 0x80 {
                if byte == 0 && shift > 0 {
                    return self.error(start, "varint longer than its value needs");
                }
                return Ok(value);
            }
        }
        self.error(start, "varint past 64 bits")
    }

    /// A signed varint: zigzag over `uv`.
    pub fn sv(&mut self) -> Result<i64> {
        let v = self.uv()?;
        Ok((v >> 1) as i64 ^ -((v & 1) as i64))
    }

    /// A varint that fits 32 bits.
    pub fn u32(&mut self, what: &str) -> Result<u32> {
        let at = self.at;
        let v = self.uv()?;
        u32::try_from(v).or_else(|_| self.error(at, format!("{what} {v} is past 32 bits")))
    }

    /// A reference that is `base` plus the index of one of `len` entries.
    pub fn index(&mut self, base: u64, len: usize, what: &str) -> Result<u32> {
        let at = self.at;
        let v = self.uv()?;
        match v.checked_sub(base) {
            None => self.error(at, format!("no {what} where one is required")),
            Some(i) if i < len as u64 && i <= u64::from(u32::MAX) => Ok(i as u32),
            Some(i) => self.error(at, format!("{what} {i} outside {len}")),
        }
    }

    /// `n` elements, `n` having been read at `at`. Every element takes at
    /// least one byte, and memory is taken as elements are read, so a length
    /// that lies costs no more than the bytes behind it.
    fn elements<T: Wire>(&mut self, at: usize, n: u64) -> Result<Vec<T>> {
        if n > self.left() as u64 {
            return self.error(at, format!("length {n} with {} bytes left", self.left()));
        }
        let mut items = Vec::with_capacity(n.min(256) as usize);
        for _ in 0..n {
            items.push(T::read(self)?);
        }
        Ok(items)
    }

    /// Checks that the section ends here.
    pub fn finish(&self, what: &str) -> Result<()> {
        match self.left() {
            0 => Ok(()),
            n => self.error(self.at, format!("{n} trailing bytes in the {what}")),
        }
    }
}

/// The bytes of one section as they are written.
#[derive(Default)]
pub(crate) struct Writer {
    pub out: Vec<u8>,
    last: Pos,
    file: Option<StrId>,
    /// For what is written to be compared or to know what it names. It has no
    /// position, and its references are numbered in the order it makes them.
    pub named: Option<Named>,
}

impl Writer {
    pub fn of_code() -> Writer {
        Writer {
            named: Some(Named::default()),
            ..Writer::default()
        }
    }

    /// For what is written with its positions, to know what it names.
    pub fn of_places() -> Writer {
        let mut out = Writer::of_code();
        out.named.get_or_insert_default().files = true;
        out
    }

    pub fn uv(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.out.push(v as u8 | 0x80);
            v >>= 7;
        }
        self.out.push(v as u8);
    }

    pub fn sv(&mut self, v: i64) {
        self.uv(((v << 1) ^ (v >> 63)) as u64);
    }
}

/// A value of the format: how it is read and how it is written.
pub(crate) trait Wire: Sized {
    fn read(r: &mut Reader) -> Result<Self>;
    fn write(&self, w: &mut Writer);

    /// Whether an absent value is a zero byte in the value's own place, as it
    /// is for a value whose bytes never start with 0. Any other has a Bool
    /// before it that says whether it follows.
    const ZERO_IS_NONE: bool = false;
}

impl<T: Wire> Wire for Option<T> {
    fn read(r: &mut Reader) -> Result<Self> {
        let present = if !T::ZERO_IS_NONE {
            bool::read(r)?
        } else if r.peek() == Some(0) {
            r.byte()?;
            false
        } else {
            true
        };
        present.then(|| T::read(r)).transpose()
    }

    fn write(&self, w: &mut Writer) {
        match self {
            None => w.out.push(0),
            Some(v) => {
                if !T::ZERO_IS_NONE {
                    w.out.push(1);
                }
                v.write(w);
            }
        }
    }
}

/// The length, then the elements.
impl<T: Wire> Wire for Vec<T> {
    fn read(r: &mut Reader) -> Result<Self> {
        let at = r.at;
        let n = r.uv()?;
        r.elements(at, n)
    }

    fn write(&self, w: &mut Writer) {
        w.uv(self.len() as u64);
        for item in self {
            item.write(w);
        }
    }
}

/// 0 for nil, else the length plus one, then the elements.
impl<T: Wire> Wire for List<T> {
    fn read(r: &mut Reader) -> Result<Self> {
        let at = r.at;
        Ok(List(match r.uv()? {
            0 => None,
            n => Some(r.elements(at, n - 1)?),
        }))
    }

    fn write(&self, w: &mut Writer) {
        match &self.0 {
            None => w.uv(0),
            Some(items) => {
                w.uv(items.len() as u64 + 1);
                for item in items {
                    item.write(w);
                }
            }
        }
    }
}

impl Wire for bool {
    fn read(r: &mut Reader) -> Result<Self> {
        let at = r.at;
        match r.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            b => r.error(at, format!("Bool {b}")),
        }
    }

    fn write(&self, w: &mut Writer) {
        w.out.push(u8::from(*self));
    }
}

impl Wire for i64 {
    fn read(r: &mut Reader) -> Result<Self> {
        r.sv()
    }

    fn write(&self, w: &mut Writer) {
        w.sv(*self);
    }
}

impl Wire for u32 {
    fn read(r: &mut Reader) -> Result<Self> {
        r.u32("number")
    }

    fn write(&self, w: &mut Writer) {
        w.uv(u64::from(*self));
    }
}

impl Wire for f64 {
    fn read(r: &mut Reader) -> Result<Self> {
        Ok(f64::from_bits(u64::from_le_bytes(r.fixed("float")?)))
    }

    fn write(&self, w: &mut Writer) {
        w.out.extend(self.to_bits().to_le_bytes());
    }
}

impl Wire for Box<[u8]> {
    fn read(r: &mut Reader) -> Result<Self> {
        let n = r.uv()?;
        Ok(r.bytes(n, "string")?.into())
    }

    fn write(&self, w: &mut Writer) {
        w.uv(self.len() as u64);
        w.out.extend_from_slice(self);
    }
}

const SAME_FILE: u8 = 1;
const SYNTH: u8 = 2;
const STDLIB: u8 = 4;

/// A position is written as its distance from the one before it in the same
/// section, and names its file only when that changes.
impl Wire for Pos {
    fn read(r: &mut Reader) -> Result<Self> {
        let at = r.at;
        let flags = r.byte()?;
        if flags > SAME_FILE | SYNTH | STDLIB {
            return r.error(at, format!("position flags {flags}"));
        }
        let file = if flags & SAME_FILE == 0 {
            let file = StrId::read(r)?;
            if r.file == Some(file) {
                return r.error(at, "a position names the file it is already in");
            }
            file
        } else if let Some(file) = r.file {
            file
        } else {
            return r.error(at, "the first position names no file");
        };
        let line = delta(r, r.last.line)?;
        // The column's 32 bits are written unsigned.
        let col = r.u32("column")? as i32;
        let pos = Pos {
            file,
            line,
            col,
            end_line: delta(r, line)?,
            end_col: delta(r, col)?,
            synth: flags & SYNTH != 0,
            stdlib: flags & STDLIB != 0,
        };
        r.file = Some(file);
        r.last = pos;
        let above = r.places.and_then(|x| x.above.iter().find(|x| x.0 == file));
        Ok(match above {
            None => pos,
            Some((_, n)) => Pos {
                line: line - n,
                end_line: pos.end_line - n,
                ..pos
            },
        })
    }

    fn write(&self, w: &mut Writer) {
        if let Some(named) = &mut w.named {
            if named.files {
                named.strings.of(self.file.0);
            }
            return;
        }
        let same = w.file == Some(self.file);
        let flag = |on: bool, bit: u8| if on { bit } else { 0 };
        w.out
            .push(flag(same, SAME_FILE) | flag(self.synth, SYNTH) | flag(self.stdlib, STDLIB));
        if !same {
            self.file.write(w);
            w.file = Some(self.file);
        }
        w.sv(i64::from(self.line) - i64::from(w.last.line));
        w.uv(u64::from(self.col as u32));
        w.sv(i64::from(self.end_line) - i64::from(self.line));
        w.sv(i64::from(self.end_col) - i64::from(self.col));
        w.last = *self;
    }
}

fn delta(r: &mut Reader, from: i32) -> Result<i32> {
    let at = r.at;
    let d = r.sv()?;
    match i64::from(from).checked_add(d).map(i32::try_from) {
        Some(Ok(v)) => Ok(v),
        _ => r.error(at, "a position past 32 bits"),
    }
}

/// A struct whose fields are declared in wire order, and its codec.
macro_rules! record {
    ($(#[$meta:meta])* $name:ident { $($(#[$fmeta:meta])* $field:ident: $ty:ty,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name { $($(#[$fmeta])* pub $field: $ty,)* }

        impl $crate::wire::Wire for $name {
            fn read(r: &mut $crate::wire::Reader) -> $crate::wire::Result<Self> {
                Ok($name { $($field: $crate::wire::Wire::read(r)?,)* })
            }

            fn write(&self, w: &mut $crate::wire::Writer) {
                $($crate::wire::Wire::write(&self.$field, w);)*
            }
        }
    };
}

/// An enum, written as one byte.
macro_rules! codes {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = $code:literal,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u8)]
        pub enum $name { $($(#[$vmeta])* $variant = $code,)* }

        impl $name {
            /// Every member, in the order of their numbers.
            pub const ALL: &'static [$name] = &[$($name::$variant),*];
        }

        /// The member a wire number names, or the number when none does.
        impl TryFrom<u8> for $name {
            type Error = u8;

            fn try_from(code: u8) -> std::result::Result<Self, u8> {
                match code {
                    $($code => Ok($name::$variant),)*
                    _ => Err(code),
                }
            }
        }

        impl $crate::wire::Wire for $name {
            const ZERO_IS_NONE: bool = $($code != 0)&&*;

            fn read(r: &mut $crate::wire::Reader) -> $crate::wire::Result<Self> {
                let at = r.at();
                let code = r.byte()?;
                $name::try_from(code)
                    .or_else(|c| r.error(at, format!("{} {c}", stringify!($name))))
            }

            fn write(&self, w: &mut $crate::wire::Writer) {
                w.out.push(*self as u8);
            }
        }
    };
}

/// An enum of records, each written after its tag byte. Tag 0 is no record.
macro_rules! tagged {
    ($(#[$meta:meta])* $name:ident { $($tag:literal => $variant:ident,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        pub enum $name { $($variant($variant),)* }

        impl $name {
            /// The name of each kind, in the order of their tags.
            pub const KINDS: &'static [&'static str] = &[$(stringify!($variant)),*];

            pub fn kind(&self) -> &'static str {
                match self { $($name::$variant(_) => stringify!($variant),)* }
            }

            /// Where it is in the source.
            pub fn pos(&self) -> $crate::model::Pos {
                match self { $($name::$variant(x) => x.pos,)* }
            }
        }

        impl $crate::wire::Wire for $name {
            const ZERO_IS_NONE: bool = true;

            fn read(r: &mut $crate::wire::Reader) -> $crate::wire::Result<Self> {
                let at = r.at();
                match r.byte()? {
                    $($tag => Ok($name::$variant($crate::wire::Wire::read(r)?)),)*
                    tag => r.error(at, format!("{} tag {tag}", stringify!($name))),
                }
            }

            fn write(&self, w: &mut $crate::wire::Writer) {
                match self {
                    $($name::$variant(n) => {
                        w.out.push($tag);
                        $crate::wire::Wire::write(n, w);
                    })*
                }
            }
        }
    };
}

pub(crate) use {codes, record, tagged};

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(bytes: &[u8]) -> Reader<'_> {
        Reader::new(bytes, 0, Counts::default())
    }

    #[test]
    fn varints_round_trip() {
        let mut values = vec![0, i64::MIN, i64::MAX];
        for shift in 0..63 {
            values.extend([1 << shift, (1 << shift) - 1, -(1 << shift)]);
        }
        for v in values {
            let mut w = Writer::default();
            w.uv(v as u64);
            w.sv(v);
            let mut r = reader(&w.out);
            assert_eq!(r.uv(), Ok(v as u64));
            assert_eq!(r.sv(), Ok(v));
            assert_eq!(r.left(), 0);
        }
    }

    #[test]
    fn varints_are_written_low_bits_first() {
        // 300 in two bytes, and -3 with its sign in the lowest bit.
        let mut w = Writer::default();
        w.uv(300);
        w.sv(-3);
        assert_eq!(w.out, [0xac, 0x02, 0x05]);
    }

    #[test]
    fn malformed_varints_are_errors() {
        let past = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02];
        let cases: [(&[u8], &str); 6] = [
            (&[], "truncated varint"),
            (&[0x80], "truncated varint"),
            (&[0xff; 9], "truncated varint"),
            (&[0xff; 11], "varint past 64 bits"),
            (&past, "varint past 64 bits"),
            (&[0x81, 0x00], "varint longer than its value needs"),
        ];
        for (bytes, message) in cases {
            let error = reader(bytes).uv().unwrap_err();
            assert_eq!(
                (error.offset, error.message.as_str()),
                (0, message),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn a_length_past_the_bytes_left_is_an_error() {
        let mut w = Writer::default();
        w.uv(u64::MAX);
        assert!(Vec::<bool>::read(&mut reader(&w.out)).is_err());
        assert!(List::<bool>::read(&mut reader(&w.out)).is_err());
        assert!(Box::<[u8]>::read(&mut reader(&w.out)).is_err());
    }

    #[test]
    fn nil_and_empty_lists_stay_apart() {
        for list in [List::NIL, List::from(vec![]), List::from(vec![true])] {
            let mut w = Writer::default();
            list.write(&mut w);
            assert_eq!(List::<bool>::read(&mut reader(&w.out)), Ok(list));
        }
    }
}
