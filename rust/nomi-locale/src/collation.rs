//! The tables text is ordered by: CLDR's root collation and a locale's
//! changes to it, as internal/collation writes them into the bundle
//! (encode.go).

use std::collections::{HashMap, HashSet};

use nomi_text::codepoint::is_decimal_digit;

/// A collation element, laid out as ICU's: 32 bits of primary weight, 16 of
/// secondary, 2 of case, 6 of tertiary, 2 of quaternary and 6 more of
/// tertiary. A weight of 0 is skipped at its level.
pub(crate) type Element = u64;

/// The secondary and tertiary weights most elements have.
pub(crate) const COMMON: u32 = 0x0500_0500;

pub(crate) fn element(primary: u32) -> Element {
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
pub(crate) struct Table {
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
pub(crate) struct Root {
    pub table: Table,
    /// The last primary weight of the spaces and the punctuation.
    pub variable_top: u32,
    /// The scripts and other groups that can be put in another order, each
    /// from a primary weight on, and where the last ends.
    pub groups: Vec<Group>,
    pub groups_end: u32,
    /// The ranges of Han ideographs.
    han: Vec<(u32, u32)>,
}

#[derive(Debug)]
pub(crate) struct Group {
    pub start: u32,
    /// The names of the group, in lower case.
    pub names: Vec<String>,
}

/// A locale's changes to the root order.
#[derive(Debug, Default)]
pub(crate) struct Tailoring {
    /// Its mappings, which stand for all of the root's of a code point.
    pub table: Table,
    pub settings: Settings,
    /// The groups of characters in the order the locale has them.
    pub order: Vec<String>,
}

/// How strings are compared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Settings {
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

pub(crate) const IDENTICAL: u64 = 15;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CaseFirst {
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
    pub fn get(&self, c: char) -> Option<&Entry> {
        self.entries.get(&c)
    }

    pub fn elements(&self, span: Span) -> &[Element] {
        let elements = self.elements.get(span.start..span.start + span.length);
        elements.unwrap_or(&[])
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
                names: read.names()?.iter().map(|n| n.to_lowercase()).collect(),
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
        element(match c {
            0x4e00..=0x9fff | 0xf900..=0xfaff if han => 0xe000_0000 + (c << 8),
            _ if han => 0xe100_0000 + (c << 6),
            _ => 0xe400_0000 + c,
        })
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
