//! The tables text is ordered by: CLDR's root collation and a locale's
//! changes to it, as the bundle has them, and the elements they map text to.
//! `nomi-cldr` compiles the tables from CLDR's rules, which are about the
//! elements of the tables made so far, and writes them.

use std::collections::{HashMap, HashSet};

use nomi_text::codepoint::is_decimal_digit;
use nomi_text::normalize::class;

/// A collation element, laid out as ICU's: 32 bits of primary weight, 16 of
/// secondary, 2 of case, 6 of tertiary, 2 of quaternary and 6 more of
/// tertiary. A weight of 0 is skipped at its level.
pub type Element = u64;

/// The secondary and tertiary weights most elements have.
pub const COMMON: u32 = 0x0500_0500;

/// The bits of an element's case, which its lowest 16 have.
pub const CASE_BITS: u32 = 0xc000;
/// The bits there of its tertiary weight, and of its quaternary one.
pub const TERTIARY_BITS: u32 = 0x3f3f;
pub const QUATERNARY_BITS: u32 = 0xc0;

/// The primary weight of U+FFFE, which orders before all others and is not
/// punctuation.
pub const SEPARATOR: u32 = 0x0200_0000;

/// Where the primary weights start that the root gives the code points it has
/// no mapping of: a Han ideograph of the main blocks, another one, and an
/// unassigned code point.
pub const CORE_HAN: u32 = 0xe000_0000;
pub const OTHER_HAN: u32 = 0xe100_0000;
pub const UNASSIGNED: u32 = 0xe400_0000;

/// How far such a weight is from the next one of its kind. Han ideographs have
/// room between them, for what a locale puts there.
pub fn implicit_step(primary: u32) -> u32 {
    match primary {
        UNASSIGNED.. => 1,
        OTHER_HAN.. => 1 << 6,
        _ => 1 << 8,
    }
}

/// The element of a primary weight with the others most have.
pub fn element(primary: u32) -> Element {
    u64::from(primary) << 32 | u64::from(COMMON)
}

/// Where the elements of a mapping are in [`Table::elements`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    start: usize,
    length: usize,
}

/// The mappings of text to elements, by its first code point.
#[derive(Debug, Default)]
pub struct Table {
    elements: Vec<Element>,
    entries: HashMap<char, Entry>,
}

/// The mappings of the texts that start with one code point.
#[derive(Debug, Default)]
pub(crate) struct Entry {
    /// The code point's own.
    pub alone: Option<Span>,
    /// Those of longer texts, which few have.
    pub longer: Option<Box<Longer>>,
    /// Those that hold after a text alone, the longest first.
    pub after: Vec<(Vec<char>, Entry)>,
}

#[derive(Debug, Default)]
pub(crate) struct Longer {
    pub spans: HashMap<String, Span>,
    /// The texts that a longer one starts with.
    pub starts: HashSet<String>,
}

/// CLDR's order of every character.
#[derive(Debug, Default)]
pub struct Root {
    pub table: Table,
    /// The last primary weight of the spaces and the punctuation.
    pub variable_top: u32,
    /// The scripts and other groups that can be put in another order, each
    /// from a primary weight on, and where the last ends.
    pub groups: Vec<Group>,
    pub groups_end: u32,
    /// The ranges of Han ideographs, in order.
    pub han: Vec<(u32, u32)>,
}

#[derive(Debug)]
pub struct Group {
    pub start: u32,
    /// The names of the group: `digit`, or the codes of its scripts.
    pub names: Vec<String>,
}

/// A locale's changes to the root order.
#[derive(Debug, Default)]
pub struct Tailoring {
    /// Its mappings, which stand for all of the root's of a code point.
    pub table: Table,
    pub settings: Settings,
    /// The groups of characters in the order the locale has them.
    pub order: Vec<String>,
}

/// How strings are compared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The last level compared: 0 for primary weights to 3 for quaternary
    /// ones, and [`IDENTICAL`] for the code points after those.
    pub strength: u64,
    /// Whether spaces and punctuation count at the quaternary level alone.
    pub shifted: bool,
    pub case_first: CaseFirst,
    /// Whether case is a level of its own, before the tertiary one.
    pub case_level: bool,
    /// Whether secondary weights compare from the end.
    pub backwards: bool,
    /// Whether a run of digits orders by its value.
    pub numeric: bool,
}

pub const IDENTICAL: u64 = 15;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CaseFirst {
    Off,
    Lower,
    Upper,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            strength: 2,
            shifted: false,
            case_first: CaseFirst::Off,
            case_level: false,
            backwards: false,
            numeric: false,
        }
    }
}

impl Table {
    pub(crate) fn get(&self, c: char) -> Option<&Entry> {
        self.entries.get(&c)
    }

    fn elements(&self, span: Span) -> &[Element] {
        let elements = self.elements.get(span.start..span.start + span.length);
        elements.unwrap_or(&[])
    }

    /// Makes `mappings` those of the texts that start with `first`, in place of
    /// the ones it had. Each is of a text, which holds only after another when
    /// that is not empty: `(after, text, elements)`.
    pub fn set<'a>(
        &mut self,
        first: char,
        mappings: impl IntoIterator<Item = (&'a str, &'a str, &'a [Element])>,
    ) {
        self.entries.remove(&first);
        for (after, text, elements) in mappings {
            let span = Span {
                start: self.elements.len(),
                length: elements.len(),
            };
            self.elements.extend_from_slice(elements);
            let rest: Vec<char> = text.chars().skip(1).collect();
            self.add(first, &rest, after.chars().collect(), span);
        }
    }

    /// Adds the mapping of the text `after` a text to elements.
    fn add(&mut self, first: char, rest: &[char], after: Vec<char>, span: Span) {
        let mut entry = self.entries.entry(first).or_default();
        if !after.is_empty() {
            let known = entry.after.iter().position(|(text, _)| *text == after);
            let at = known.unwrap_or_else(|| {
                // After the longer ones and those as long.
                let longer = |(text, _): &(Vec<char>, Entry)| text.len() >= after.len();
                let at = entry.after.iter().take_while(|e| longer(e)).count();
                entry.after.insert(at, (after, Entry::default()));
                at
            });
            entry = &mut entry.after[at].1;
        }
        let Some((_, middle)) = rest.split_last() else {
            entry.alone = Some(span);
            return;
        };
        let longer = entry.longer.get_or_insert_default();
        let mut text = first.to_string();
        for c in middle {
            text.push(*c);
            longer.starts.insert(text.clone());
        }
        text.extend(rest.last());
        longer.spans.insert(text, span);
    }
}

impl Root {
    /// Reads a root collation, or answers `None` for bytes that are none.
    pub fn decode(bytes: &[u8]) -> Option<Root> {
        let mut read = Reader::of(bytes, b"NCR")?;
        let mut root = Root {
            variable_top: read.number()? as u32,
            groups_end: read.number()? as u32,
            ..Root::default()
        };
        for _ in 0..read.number()? {
            root.groups.push(Group {
                start: read.number()? as u32,
                names: read.names()?,
            });
        }
        for _ in 0..read.number()? {
            let first = read.number()? as u32;
            let length = read.number()? as u32;
            root.han.push((first, first.saturating_add(length)));
        }
        root.table = read.table()?;
        Some(root)
    }

    /// The element of a code point the root has no mapping of: a Han
    /// ideograph's, those of the main blocks first, or an unassigned one's,
    /// each in the order of the code points (UTS #10, 10.1.3).
    pub fn implicit(&self, c: char) -> Element {
        let c = u32::from(c);
        let at = self.han.partition_point(|&(_, last)| last < c);
        let han = self.han.get(at).is_some_and(|&(first, _)| first <= c);
        let start = match c {
            0x4e00..=0x9fff | 0xf900..=0xfaff if han => CORE_HAN,
            _ if han => OTHER_HAN,
            _ => UNASSIGNED,
        };
        element(start + c * implicit_step(start))
    }

    /// The elements of a text in NFD, where the mappings that `tailored` has of
    /// a code point stand for all of the root's. A run of digits has those that
    /// order it by its value when `is_numeric`.
    pub fn elements(&self, tailored: &Table, is_numeric: bool, text: &[char]) -> Vec<Element> {
        let mut out = Vec::with_capacity(text.len());
        // The marks that a contraction before them has taken.
        let mut taken = vec![false; text.len()];
        let mut at = 0;
        while let Some(&c) = text.get(at) {
            if taken[at] {
                at += 1;
                continue;
            }
            if is_numeric && digit_value(c).is_some() {
                at = number(&mut out, text, at, &taken);
                continue;
            }
            let own = tailored.get(c).map(|entry| (tailored, entry));
            let entry = own.or_else(|| Some((&self.table, self.table.get(c)?)));
            let Some((table, entry)) = entry else {
                out.push(self.implicit(c));
                at += 1;
                continue;
            };
            let mut after = entry.after.iter();
            let after = after.find(|(before, _)| text[..at].ends_with(before));
            let entry = after.map_or(entry, |(_, entry)| entry);
            let (span, next) = longest(entry, text, at, &mut taken);
            match span {
                Some(span) => out.extend_from_slice(table.elements(span)),
                None => out.push(self.implicit(c)),
            }
            at = next;
        }
        out
    }
}

impl Tailoring {
    /// Reads a tailoring, or answers `None` for bytes that are none.
    pub fn decode(bytes: &[u8]) -> Option<Tailoring> {
        let mut read = Reader::of(bytes, b"NCT")?;
        // Struct fields are read in the order written here, the encoding's.
        let settings = Settings {
            strength: read.number()?,
            shifted: read.number()? != 0,
            case_first: match read.number()? {
                1 => CaseFirst::Lower,
                2 => CaseFirst::Upper,
                _ => CaseFirst::Off,
            },
            case_level: read.number()? != 0,
            backwards: read.number()? != 0,
            numeric: read.number()? != 0,
        };
        Some(Tailoring {
            settings,
            order: read.names()?,
            table: read.table()?,
        })
    }
}

/// The elements of the longest mapping of an entry that the text has at `at`,
/// and the place after it. The marks after it that no other mark keeps apart
/// from it may make it longer, and are then marked as taken (UTS #10, S2.1).
fn longest(entry: &Entry, text: &[char], at: usize, taken: &mut [bool]) -> (Option<Span>, usize) {
    let mut span = entry.alone;
    let mut next = at + 1;
    let Some(longer) = &entry.longer else {
        return (span, next);
    };
    let mut matched: String = text[at..next].iter().collect();
    let mut tried = matched.clone();
    for (i, &c) in text.iter().enumerate().skip(next) {
        if taken[i] {
            continue;
        }
        tried.push(c);
        if let Some(found) = longer.spans.get(&tried) {
            (span, next) = (Some(*found), i + 1);
            matched.clone_from(&tried);
        } else if !longer.starts.contains(&tried) {
            break;
        }
    }
    let mut blocking = 0;
    for (i, &c) in text.iter().enumerate().skip(next) {
        let own = class(c);
        if own == 0 {
            break;
        }
        if taken[i] || blocking >= own {
            continue;
        }
        matched.push(c);
        if let Some(found) = longer.spans.get(&matched) {
            span = Some(*found);
            taken[i] = true;
        } else {
            matched.pop();
            blocking = own;
        }
    }
    (span, next)
}

/// Adds the elements of the run of digits at `at`, which order it by its
/// value: how many digits it has without its leading zeros, and then the
/// digits, two to a byte. Answers the place after it.
fn number(out: &mut Vec<Element>, text: &[char], at: usize, taken: &[bool]) -> usize {
    let run = text[at..].iter().zip(&taken[at..]);
    let run = run.map_while(|(c, taken)| digit_value(*c).filter(|_| !taken));
    let digits: Vec<u8> = run.collect();
    let next = at + digits.len();
    let zeros = digits.iter().take_while(|digit| **digit == 0).count();
    let digits = &digits[zeros.min(digits.len().saturating_sub(1))..];
    for part in digits.chunks(254) {
        let mut bytes = vec![part.len() as u8 + 1];
        let pair = |pair: &[u8]| pair[0] * 10 + pair.get(1).unwrap_or(&0) + 2;
        bytes.extend(part.chunks(2).map(pair));
        for bytes in bytes.chunks(3) {
            let byte = |i| bytes.get(i).copied().unwrap_or(0);
            out.push(element(u32::from_be_bytes([
                0x10,
                byte(0),
                byte(1),
                byte(2),
            ])));
        }
    }
    next
}

/// CLDR's name of the collation type that a `-u-co-` extension names.
pub fn type_named(keyword: &str) -> &str {
    match keyword {
        "phonebk" => "phonebook",
        "trad" => "traditional",
        "dict" => "dictionary",
        "gb2312" => "gb2312han",
        keyword => keyword,
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    /// A reader of what follows a kind's mark and the version of its format.
    fn of(bytes: &'a [u8], kind: &[u8]) -> Option<Reader<'a>> {
        let mut read = Reader(bytes.strip_prefix(kind)?);
        (read.number()? == 1).then_some(read)
    }

    /// Reads a number, 7 bits to a byte with the lowest first.
    fn number(&mut self) -> Option<u64> {
        let mut out = 0;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = self.0.split_first()?;
            self.0 = rest;
            out |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(out);
            }
        }
        None
    }

    fn names(&mut self) -> Option<Vec<String>> {
        let length = usize::try_from(self.number()?).ok()?;
        let (text, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        let text = std::str::from_utf8(text).ok()?;
        Some(text.split_whitespace().map(str::to_string).collect())
    }

    fn char(&mut self) -> Option<char> {
        char::from_u32(self.number()? as u32)
    }

    /// Reads mappings: each a count of elements, whether it is after a text
    /// and the length of its own; its text, the first code point as the
    /// difference from the last mapping's; and its elements, each as the
    /// difference from the last one.
    fn table(&mut self) -> Option<Table> {
        let count = usize::try_from(self.number()?).ok()?;
        let mut table = Table::default();
        table.entries.reserve(count.min(self.0.len()));
        let mut first = 0u32;
        let (mut primary, mut low) = (0u32, COMMON);
        for _ in 0..count {
            let header = self.number()?;
            first = first.wrapping_add(signed(self.number()?) as u32);
            let mut rest = Vec::new();
            for _ in 0..header >> 7 {
                rest.push(self.char()?);
            }
            let mut after = Vec::new();
            if header & 0x40 != 0 {
                for _ in 0..self.number()? {
                    after.push(self.char()?);
                }
            }
            let start = table.elements.len();
            let length = (header & 0x3f) as usize;
            // No elements stands for the last one with the next primary.
            if length == 0 {
                primary = primary.wrapping_add(1);
                let next = u64::from(primary) << 32 | u64::from(low);
                table.elements.push(next);
            }
            for _ in 0..length {
                let step = self.number()?;
                primary = primary.wrapping_add(signed(step >> 1) as u32);
                if step & 1 != 0 {
                    low = self.number()? as u32;
                }
                let next = u64::from(primary) << 32 | u64::from(low);
                table.elements.push(next);
            }
            let span = Span {
                start,
                length: length.max(1),
            };
            table.add(char::from_u32(first)?, &rest, after, span);
        }
        Some(table)
    }
}

/// The number whose sign is its lowest bit.
fn signed(n: u64) -> i64 {
    (n >> 1) as i64 ^ -((n & 1) as i64)
}

/// The value of a decimal digit. Unicode has those of a script in a row.
pub(crate) fn digit_value(c: char) -> Option<u8> {
    if !is_decimal_digit(c) {
        return None;
    }
    let before = (0..u32::from(c)).rev().map_while(char::from_u32);
    let digits = before.take_while(|c| is_decimal_digit(*c)).count();
    Some((digits % 10) as u8)
}
