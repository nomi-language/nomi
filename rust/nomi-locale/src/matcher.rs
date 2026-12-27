//! Language matching: the supported tag that best serves a reader (x/text's
//! language, match.go).

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::tables::*;
use crate::tag::{Alias, Canon, Tag};

/// How sure a match is. No match at all is the lowest.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
enum Confidence {
    #[default]
    No,
    Low,
    High,
    Exact,
}

/// A supported tag, as the header of one language holds it.
#[derive(Clone)]
struct Have {
    tag: Tag,
    /// Its place among the supported tags.
    index: usize,
    /// The most a match with it can be sure of.
    confidence: Confidence,
    max_region: u16,
    max_script: u16,
    /// A script whose readers can read `max_script`, or 0.
    alt_script: u16,
    /// The next tag of the header with the same maximized tag, or 0.
    next: usize,
}

/// The supported tags a reader of one language may be served.
#[derive(Default)]
struct Header {
    haves: Vec<Have>,
    /// Whether the language is that of a supported tag.
    original: bool,
}

pub(crate) struct Matcher(HashMap<u16, Header>);

/// The supported tag, with its language after canonicalization.
fn have(tag: &Tag, index: usize) -> (Have, u16) {
    let mut max = tag.clone();
    if !tag.same_subtags(&Tag::default()) {
        max.canonicalize(Canon::All);
        (max, _) = max.maximize();
    }
    let have = Have {
        tag: tag.clone(),
        index,
        confidence: Confidence::Exact,
        max_region: max.region,
        max_script: max.script,
        alt_script: alt_script(max.lang, max.script),
        next: 0,
    };
    (have, max.lang)
}

fn alt_script(lang: u16, script: u16) -> u16 {
    MATCH_SCRIPT
        .iter()
        .find(|(want, have, _, had)| (*want == lang || *have == lang) && *had == script)
        .map_or(0, |(_, _, wanted, _)| *wanted)
}

/// Whether two tags are the same but for their languages and extensions.
fn same_rest(a: &Tag, b: &Tag) -> bool {
    a.script == b.script
        && a.region == b.region
        && a.variants_or_private_use() == b.variants_or_private_use()
}

impl Header {
    fn add(&mut self, new: Have, exact: bool) {
        self.original |= exact;
        if self.haves.iter().any(|h| same_rest(&h.tag, &new.tag)) {
            return;
        }
        let same_max = self.haves.iter().position(|h| {
            h.max_script == new.max_script
                && h.max_region == new.max_region
                && h.tag.variants_or_private_use() == new.tag.variants_or_private_use()
        });
        if let Some(mut i) = same_max {
            while self.haves[i].next != 0 {
                i = self.haves[i].next;
            }
            self.haves[i].next = self.haves.len();
        }
        self.haves.push(new);
    }
}

impl Matcher {
    pub fn new(supported: &[Tag]) -> Matcher {
        let mut m = Matcher(HashMap::new());
        for (i, tag) in supported.iter().enumerate() {
            m.header(tag.lang).add(have(tag, i).0, true);
        }
        for (i, tag) in supported.iter().enumerate() {
            let (have, lang) = have(tag, i);
            if lang != tag.lang {
                m.header(lang).add(have, true);
            }
        }
        for &(want, have, distance, one_way) in MATCH_LANG {
            let confidence = match distance {
                0..=10 => Confidence::High,
                11..=29 => Confidence::Low,
                _ => Confidence::No,
            };
            m.serve(want, have, confidence);
            if !one_way {
                m.serve(have, want, confidence);
            }
        }
        for &(from, to, kind) in LANG_ALIAS {
            let mut confidence = Confidence::Exact;
            if kind != Alias::Macro {
                let mut replaced = Tag::of_lang(from);
                replaced.canonicalize(Canon::All);
                if replaced.script != 0 || replaced.region != 0 {
                    confidence = Confidence::High;
                }
                m.serve(to, from, confidence);
            }
            m.serve(from, to, confidence);
        }
        m
    }

    fn header(&mut self, lang: u16) -> &mut Header {
        self.0.entry(lang).or_default()
    }

    /// Serves readers of `want` the supported tags of `have`.
    fn serve(&mut self, want: u16, have: u16, confidence: Confidence) {
        let Some(from) = self.0.get(&have).filter(|h| h.original) else {
            return;
        };
        let haves = from.haves.clone();
        let to = self.header(want);
        for mut have in haves {
            if confidence < have.confidence {
                have.confidence = confidence;
            }
            have.next = 0;
            if have.alt_script != 0 {
                have.alt_script = alt_script(want, have.max_script);
            }
            to.add(have, confidence == Confidence::Exact);
        }
    }

    /// The place among the supported tags of the best one for `wanted`, tags
    /// in order of preference.
    pub fn best(&self, wanted: &[Tag]) -> Option<usize> {
        let mut best = Best::default();
        for (i, tag) in wanted.iter().enumerate() {
            let mut want = tag.clone();
            let mut header = self.0.get(&want.lang);
            let max;
            if want.lang != 0 {
                if header.is_none() {
                    continue;
                }
                let mut canonical = want.clone();
                canonical.canonicalize(Canon::Match);
                // A region the language stood for is as good as a written one.
                want.region = canonical.region;
                (max, _) = canonical.maximize();
            } else {
                let mut haves = header.iter().flat_map(|h| &h.haves);
                if let Some(have) = haves.find(|h| same_rest(&h.tag, &want)) {
                    return Some(have.index);
                }
                if want.script == 0 && want.region == 0 {
                    continue;
                }
                (max, _) = want.maximize();
                header = self.0.get(&max.lang);
            }
            let Some(header) = header else { continue };
            let pin = wanted[i + 1..].iter().all(|later| later.lang != want.lang);
            for have in &header.haves {
                best.update(have, &want, &max, pin);
                if best.confidence == Confidence::Exact {
                    let mut have = have;
                    while have.next != 0 {
                        have = &header.haves[have.next];
                        best.update(have, &want, &max, pin);
                    }
                    return best.index;
                }
            }
        }
        best.index
    }
}

/// The best match so far, with what decides between it and one as sure.
#[derive(Default)]
struct Best {
    index: Option<usize>,
    want: Tag,
    confidence: Confidence,
    pinned_region: u16,
    pin_lang: bool,
    same_region_group: bool,
    same_lang: bool,
    same_region: bool,
    paradigm: bool,
    region_distance: u8,
    same_script: bool,
}

impl Best {
    fn update(&mut self, have: &Have, want: &Tag, max: &Tag, pin: bool) {
        let mut confidence = have.confidence;
        if confidence < self.confidence || self.pin_lang && want.lang != self.want.lang {
            return;
        }
        if want.lang == self.want.lang && self.same_region_group {
            let (_, same) = region_distance(
                self.pinned_region,
                have.max_region,
                have.max_script,
                self.want.lang,
            );
            if !same {
                return;
            }
        }
        if confidence == Confidence::Exact && have.max_script == max.script {
            self.pin_lang = pin;
        }
        if same_rest(&have.tag, want) {
        } else if have.max_script != max.script {
            if Confidence::Low < self.confidence || have.alt_script != max.script {
                return;
            }
            confidence = Confidence::Low;
        } else if have.max_region != max.region && Confidence::High < confidence {
            confidence = Confidence::High;
        }

        let same_lang = have.tag.lang == want.lang && want.lang != 0;
        let same_region = have.tag.region == want.region && want.region != 0;
        let (region_distance, same_region_group) =
            region_distance(have.max_region, max.region, max.script, want.lang);
        let paradigm = is_paradigm(want.lang, have.max_region);
        let same_script = have.tag.script == want.script && want.script != 0;
        // The first of these that differs decides.
        let order = confidence
            .partial_cmp(&self.confidence)
            .unwrap_or(Ordering::Equal)
            .then(same_lang.cmp(&self.same_lang))
            .then(same_region.cmp(&self.same_region))
            .then(self.region_distance.cmp(&region_distance))
            .then(paradigm.cmp(&self.paradigm))
            .then(same_script.cmp(&self.same_script));
        if order == Ordering::Greater {
            *self = Best {
                index: Some(have.index),
                want: want.clone(),
                confidence,
                pinned_region: max.region,
                pin_lang: self.pin_lang,
                same_region_group,
                same_lang,
                same_region,
                paradigm,
                region_distance,
                same_script,
            };
        }
    }
}

fn is_paradigm(lang: u16, region: u16) -> bool {
    PARADIGM.iter().any(|&(of, first, second)| {
        let first = if first == 0 {
            Tag::of_lang(of).maximize().0.region
        } else {
            first
        };
        of == lang && (region == first || region == second)
    })
}

/// How far two regions are apart for readers of a language, and whether that
/// is no farther than any two regions are.
fn region_distance(a: u16, b: u16, script: u16, lang: u16) -> (u8, bool) {
    const DEFAULT: u8 = 4;
    const OUTSIDE: u8 = 0x80;
    let groups = |region: u16| u32::from(MATCH_GROUPS[usize::from(region)]) << 1;
    let (a, b) = (groups(a), groups(b));
    for &(of, in_script, group, distance) in MATCH_REGION {
        if of != lang || in_script != 0 && in_script != script {
            continue;
        }
        let bit = 1 << (group & !OUTSIDE);
        let applies = if group & OUTSIDE == 0 {
            a & b & bit != 0
        } else {
            (a | b) & bit == 0
        };
        if applies {
            return (distance, distance == DEFAULT);
        }
    }
    (DEFAULT, true)
}
