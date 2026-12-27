//! Likely subtags: the script and region a tag leaves out (x/text's
//! internal/language, match.go).

use crate::tables::*;
use crate::tag::{Canon, Tag};

/// The flags of a likely entry.
const IS_LIST: u8 = 1;
const SCRIPT_IN_FROM: u8 = 2;

/// Whether region `a` is `b` or a group that holds it.
pub(crate) fn region_contains(a: u16, b: u16) -> bool {
    if a == b {
        return true;
    }
    let group = usize::from(REGION_INCLUSION[usize::from(a)]);
    let Some(&contained) = REGION_CONTAINMENT.get(group) else {
        return false;
    };
    let set = REGION_INCLUSION[usize::from(b)];
    let bits = REGION_INCLUSION_BITS[usize::from(set)];
    if u16::from(set) >= REGION_GROUPS {
        bits & contained != 0
    } else {
        bits & !contained == 0
    }
}

/// The likely subtags of a group of regions, when `region` is one.
fn group_entry(region: u16) -> Option<(u16, u16, u16)> {
    let group = REGION_INCLUSION[usize::from(region)];
    LIKELY_REGION_GROUP.get(usize::from(group)).copied()
}

fn list<T>(table: &'static [T], start: u16, count: u16) -> &'static [T] {
    &table[usize::from(start)..usize::from(start + count)]
}

/// The entries of a region: a list, or the one it has.
fn region_entries(region: u16) -> &'static [(u16, u16, u8)] {
    let at = usize::from(region);
    let (start, count, flags) = LIKELY_REGION[at];
    if flags & IS_LIST != 0 {
        list(LIKELY_REGION_LIST, start, count)
    } else {
        &LIKELY_REGION[at..=at]
    }
}

impl Tag {
    fn default_lang(&mut self, lang: u16) {
        if self.lang == 0 {
            self.lang = lang;
        }
    }

    fn default_script(&mut self, script: u16) {
        if self.script == 0 {
            self.script = script;
        }
    }

    fn default_region(&mut self, region: u16) {
        if self.region == 0 || region_contains(self.region, region) {
            self.region = region;
        }
    }

    /// Replaces a group of regions by the likely region in it.
    fn specialize_region(&mut self) {
        if let Some((lang, region, script)) = group_entry(self.region) {
            if (lang, script) == (self.lang, self.script) {
                self.region = region;
            }
        }
    }

    /// The tag with the subtags it leaves out, and whether there is data for
    /// it. Without data the tag may still have gained its script. The text is
    /// as it was.
    pub fn maximize(&self) -> (Tag, bool) {
        let mut t = self.clone();
        if t.is_private_use() {
            return (t, true);
        }
        if t.script != 0 && t.region != 0 {
            if t.lang != 0 {
                t.specialize_region();
                return (t, true);
            }
            let entries = region_entries(t.region);
            if let Some((lang, ..)) = entries.iter().find(|(_, script, _)| *script == t.script) {
                t.lang = *lang;
                return (t, true);
            }
        }
        if t.lang != 0 {
            if t.lang_by_script_or_region() {
                return (t, true);
            }
        } else {
            if t.script != 0 {
                let (lang, region) = LIKELY_SCRIPT[usize::from(t.script)];
                if region != 0 {
                    t.default_region(region);
                    t.default_lang(lang);
                    return (t, true);
                }
            }
            if t.region != 0 {
                if let Some((lang, region, script)) = group_entry(t.region) {
                    if region != 0 {
                        t.default_lang(lang);
                        t.default_script(script);
                        t.region = region;
                    }
                } else {
                    let (lang, script, flags) = region_entries(t.region)[0];
                    if script != 0 && flags != SCRIPT_IN_FROM {
                        t.default_lang(lang);
                        t.default_script(script);
                        return (t, true);
                    }
                }
            }
        }
        let Some(&(mut region, mut script, flags)) = LIKELY_LANG.get(usize::from(t.lang)) else {
            return (t, false);
        };
        if flags & IS_LIST != 0 {
            (region, script, _) = LIKELY_LANG_LIST[usize::from(region)];
        }
        if region != 0 {
            t.default_script(script);
            t.default_region(region);
        }
        t.specialize_region();
        t.default_lang(EN);
        (t, true)
    }

    /// Fills in the tag of a language that has a list of entries by its
    /// script or its region, and answers whether one entry fit.
    fn lang_by_script_or_region(&mut self) -> bool {
        let entries = match LIKELY_LANG.get(usize::from(self.lang)) {
            Some(&(start, count, flags)) if flags & IS_LIST != 0 => {
                list(LIKELY_LANG_LIST, start, count)
            }
            _ => return false,
        };
        if self.script != 0 {
            let of_script = entries
                .iter()
                .find(|(_, script, flags)| *script == self.script && flags & SCRIPT_IN_FROM != 0);
            if let Some(&(region, ..)) = of_script {
                self.default_region(region);
            }
            return of_script.is_some();
        }
        if self.region != 0 {
            let mut full = self.clone();
            let mut count = 0;
            let mut one_script = true;
            for &(region, script, flags) in entries {
                if flags & SCRIPT_IN_FROM == 0 && region_contains(self.region, region) {
                    full.region = region;
                    full.default_script(script);
                    one_script &= full.script == script;
                    count += 1;
                }
            }
            if count == 1 {
                *self = full;
                return true;
            }
            if one_script {
                self.script = full.script;
            }
        }
        false
    }

    /// The script the tag names or, when it names none, its likely one; 0
    /// when neither is known.
    pub fn likely_script(&self) -> u16 {
        if self.script != 0 {
            return self.script;
        }
        let suppressed = self.suppressed_script();
        if suppressed != 0 && self.region == 0 {
            return suppressed;
        }
        let (full, known) = self.maximize();
        if known {
            return full.script;
        }
        let mut other = self.clone();
        other.canonicalize(Canon::DeprecatedAndMacro);
        let (full, known) = other.maximize();
        if known {
            full.script
        } else {
            suppressed
        }
    }
}
