//! The weights that the root order has next to a weight, as ICU's
//! `CollationRootElements` answers them. A rule's weights go between them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use nomi_locale::collation::{
    implicit_step, Element, COMMON as COMMON_LOW, CORE_HAN, SEPARATOR, UNASSIGNED,
};

use super::{primary, secondary, tertiary};

/// Where a rule's secondary weights end: below the first of a mark on its own.
pub(super) const SECONDARY_END: u32 = 0x8000;
/// Where a rule's tertiary weights end.
pub(super) const TERTIARY_END: u32 = 0x3c00;
/// The last of the secondary weights that stand for the common one.
pub(super) const LAST_COMMON_SECONDARY: u32 = 0x4500;
/// The weight that a rule puts before the common one of its level.
pub(super) const BEFORE: u32 = 0x0100;

pub(super) struct Weights {
    primaries: BTreeSet<u32>,
    /// The secondary and tertiary weights of the elements with a primary
    /// weight, the common ones with them. Two are one number, the secondary
    /// weight above the tertiary.
    of: BTreeMap<u32, BTreeSet<u32>>,
    /// Those of the elements with no primary weight, and the tertiary weights
    /// of those with no other.
    secondaries: BTreeSet<u32>,
    tertiaries: BTreeSet<u32>,
}

/// What is beside a primary weight that no element of the root has.
static COMMON_ALONE: LazyLock<BTreeSet<u32>> = LazyLock::new(|| BTreeSet::from([COMMON_LOW]));

impl Weights {
    pub fn new<'a>(elements: impl Iterator<Item = &'a Element>) -> Weights {
        let mut out = Weights {
            primaries: BTreeSet::from([CORE_HAN]),
            of: BTreeMap::new(),
            secondaries: BTreeSet::new(),
            tertiaries: BTreeSet::new(),
        };
        for element in elements {
            let (primary, tertiary) = (primary(*element), tertiary(*element));
            let low = secondary(*element) << 16 | tertiary;
            if primary != 0 {
                if primary > SEPARATOR {
                    out.primaries.insert(primary);
                }
                let of = out.of.entry(primary);
                of.or_insert_with(|| BTreeSet::from([COMMON_LOW]))
                    .insert(low);
            } else if low >> 16 != 0 {
                out.secondaries.insert(low);
            } else if tertiary != 0 {
                out.tertiaries.insert(tertiary);
            }
        }
        out
    }

    /// The lowest primary weight that a rule may put something before.
    pub fn first(&self) -> u32 {
        self.primaries.first().copied().unwrap_or(CORE_HAN)
    }

    /// The lowest of at least `primary`.
    pub fn at_least(&self, primary: u32) -> Option<u32> {
        self.primaries.range(primary..).next().copied()
    }

    /// The highest of at most `primary`.
    pub fn at_most(&self, primary: u32) -> Option<u32> {
        self.primaries.range(..=primary).next_back().copied()
    }

    /// The last secondary and tertiary weights that the root has with a
    /// primary one.
    pub fn last_of(&self, primary: u32) -> u32 {
        self.lows(primary).last().copied().unwrap_or(COMMON_LOW)
    }

    fn lows(&self, primary: u32) -> &BTreeSet<u32> {
        match primary {
            0 => &self.secondaries,
            primary => self.of.get(&primary).unwrap_or(&COMMON_ALONE),
        }
    }

    /// The primary weight before another. One that the root gives by the code
    /// point has the slot before it.
    pub fn primary_before(&self, primary: u32) -> u32 {
        let before = self.primaries.range(..primary).next_back();
        let before = before.copied().unwrap_or(0);
        match primary {
            _ if primary > CORE_HAN => before.max(primary - implicit_step(primary)),
            _ => before,
        }
    }

    pub fn primary_after(&self, primary: u32) -> u32 {
        let after = self.at_least(primary + 1);
        match primary {
            CORE_HAN.. => {
                let next = primary + implicit_step(primary);
                after.map_or(next, |after| after.min(next))
            }
            _ => after.unwrap_or(UNASSIGNED),
        }
    }

    /// The secondary weight after another with a primary one, or what those of
    /// rules stay below.
    pub fn secondary_after(&self, primary: u32, secondary: u32) -> u32 {
        let after = self.lows(primary).range((secondary + 1) << 16..).next();
        let end = if primary == 0 { 0x10000 } else { SECONDARY_END };
        after.map_or(end, |low| low >> 16)
    }

    /// The tertiary weight after another with a primary and a secondary one, or
    /// what those of rules stay below.
    pub fn tertiary_after(&self, primary: u32, secondary: u32, tertiary: u32) -> u32 {
        if primary == 0 && secondary == 0 {
            let after = self.tertiaries.range(tertiary + 1..).next();
            return after.copied().unwrap_or(0x4000);
        }
        let low = secondary << 16 | tertiary;
        match self.lows(primary).range(low + 1..).next() {
            Some(after) if after >> 16 == secondary => after & 0xffff,
            _ => TERTIARY_END,
        }
    }

    pub fn secondary_before(&self, primary: u32, secondary: u32) -> u32 {
        let before = self.lows(primary).range(..secondary << 16).next_back();
        let start = if primary == 0 { 0 } else { BEFORE };
        before.map_or(start, |low| low >> 16)
    }

    pub fn tertiary_before(&self, primary: u32, secondary: u32, tertiary: u32) -> u32 {
        if primary == 0 && secondary == 0 {
            let before = self.tertiaries.range(..tertiary).next_back();
            return before.copied().unwrap_or(0);
        }
        let start = secondary << 16;
        let before = self.lows(primary).range(start..start | tertiary);
        before.last().map_or(BEFORE, |low| low & 0xffff)
    }
}
