//! The bytes of a table, which `nomi_locale::collation` reads.
//!
//! ```text
//! root:      "NCR" 1  variable top, where the groups end
//!            count of groups; each: its start, its names
//!            count of ranges of Han; each: its first, its length less one
//!            mappings
//! tailoring: "NCT" 1  the settings, the order of the groups, mappings
//! ```
//!
//! A number is 7 bits to a byte with the lowest first, and one that may be
//! negative has its sign in the lowest bit. Mappings are in the order of their
//! first elements, each written as its difference from the one before it, which
//! is mostly small.

use std::collections::BTreeMap;

use nomi_locale::collation::{Element, Root, Settings, COMMON};

use super::{primary, Mappings};

/// The most elements that a mapping's header can count.
const MOST_ELEMENTS: usize = 63;

pub(super) fn root(root: &Root, mappings: &BTreeMap<char, Mappings>) -> Result<Vec<u8>, String> {
    let mut out = Writer(b"NCR\x01".to_vec());
    out.number(root.variable_top.into());
    out.number(root.groups_end.into());
    out.number(root.groups.len() as u64);
    for group in &root.groups {
        out.number(group.start.into());
        out.names(&group.names);
    }
    out.number(root.han.len() as u64);
    for (first, last) in &root.han {
        out.number((*first).into());
        out.number((last - first).into());
    }
    out.mappings(mappings)?;
    Ok(out.0)
}

pub(super) fn tailoring(
    settings: &Settings,
    order: &[String],
    mappings: &BTreeMap<char, Mappings>,
) -> Result<Vec<u8>, String> {
    let mut out = Writer(b"NCT\x01".to_vec());
    out.number(settings.strength);
    out.number(settings.shifted.into());
    out.number(settings.case_first as u64);
    out.number(settings.case_level.into());
    out.number(settings.backwards.into());
    out.number(settings.numeric.into());
    out.names(order);
    out.mappings(mappings)?;
    Ok(out.0)
}

struct Writer(Vec<u8>);

impl Writer {
    fn number(&mut self, mut n: u64) {
        while n >= 0x80 {
            self.0.push(n as u8 | 0x80);
            n >>= 7;
        }
        self.0.push(n as u8);
    }

    fn names(&mut self, names: &[String]) {
        let names = names.join(" ");
        self.number(names.len() as u64);
        self.0.extend(names.bytes());
    }

    /// Writes each mapping as a header, its text, what it is after, and its
    /// elements. The header has the count of elements, which is 0 for one that
    /// is the last one's with the next primary weight; whether it is after a
    /// text; and how many code points follow the first of its own.
    fn mappings(&mut self, mappings: &BTreeMap<char, Mappings>) -> Result<(), String> {
        let mut all: Vec<(&[Element], &str, &str)> = Vec::new();
        for ((text, after), elements) in mappings.values().flatten() {
            all.push((elements, text, after));
        }
        all.sort_by_key(|(elements, text, after)| (elements.first(), *text, *after));
        self.number(all.len() as u64);
        let (mut last_first, mut last_primary, mut last_low) = (0i64, 0u32, COMMON);
        for (elements, text, after) in all {
            if elements.is_empty() || elements.len() > MOST_ELEMENTS {
                return Err(format!("{text:?} is {} elements", elements.len()));
            }
            let is_next = last_primary != 0
                && *elements == [u64::from(last_primary + 1) << 32 | u64::from(last_low)];
            let mut points = text.chars().map(u32::from);
            let first = i64::from(points.next().ok_or("a mapping of no text")?);
            let count = if is_next { 0 } else { elements.len() as u64 };
            let is_after = u64::from(!after.is_empty());
            self.number(count | is_after << 6 | (points.clone().count() as u64) << 7);
            self.number(signed(first - last_first));
            last_first = first;
            for point in points {
                self.number(point.into());
            }
            if !after.is_empty() {
                self.number(after.chars().count() as u64);
                for point in after.chars() {
                    self.number(u32::from(point).into());
                }
            }
            if is_next {
                last_primary += 1;
                continue;
            }
            for element in elements {
                let (primary, low) = (primary(*element), *element as u32);
                let step = signed(i64::from(primary) - i64::from(last_primary));
                let changes = low != last_low;
                self.number(step << 1 | u64::from(changes));
                if changes {
                    self.number(low.into());
                }
                (last_primary, last_low) = (primary, low);
            }
        }
        Ok(())
    }
}

/// The number that has the sign of `n` in its lowest bit.
fn signed(n: i64) -> u64 {
    (n << 1 ^ n >> 63) as u64
}
