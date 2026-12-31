//! Comparing text as a locale's reader orders it: the Unicode Collation
//! Algorithm (UTS #10) over CLDR's tables (internal/collation, and
//! internal/stdformat's collate.go).

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use nomi_text::normalize::{normalize, Form};

use crate::collation::{
    type_named, CaseFirst, Element, Root, Settings, Tailoring, CASE_BITS, IDENTICAL,
    QUATERNARY_BITS, SEPARATOR, TERTIARY_BITS,
};
use crate::data::{Data, Records};
use crate::locale::{chain, extension, Inheritance};

/// The collators a program has compared with, by their text, each made the
/// first time.
#[derive(Debug, Default)]
pub(crate) struct Collators {
    root: OnceLock<Arc<Root>>,
    made: Mutex<HashMap<String, Arc<Collator>>>,
}

/// Those of data that has more locales, whose text may not order as before.
impl Clone for Collators {
    fn clone(&self) -> Collators {
        Collators {
            root: self.root.clone(),
            made: Mutex::default(),
        }
    }
}

#[derive(Debug)]
struct Collator {
    root: Arc<Root>,
    tailoring: Tailoring,
    settings: Settings,
    levels: Vec<Level>,
    /// Where each of the root's groups moves, by the start of the group, when
    /// the locale has another order. Empty when it has the root's.
    moves: Vec<(u32, u32)>,
}

/// The levels strings are compared at, one after the other.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Level {
    Primary,
    Secondary,
    Case,
    Tertiary,
    Quaternary,
}

/// What a collator's text holds.
struct Spec<'a> {
    locale: &'a str,
    /// The places of `Strength`'s and `CaseFirst`'s variants, from 1.
    strength: i64,
    numeric: bool,
    case_first: i64,
    ignore_punctuation: bool,
}

impl Spec<'_> {
    fn read(text: &str) -> Spec<'_> {
        let mut fields = text.split(';');
        let mut next = || fields.next().unwrap_or("");
        Spec {
            locale: next(),
            strength: next().parse().unwrap_or(0),
            numeric: next() == "true",
            case_first: next().parse().unwrap_or(0),
            ignore_punctuation: next() == "true",
        }
    }

    /// Changes a tailoring's settings by the locale's extensions, and then by
    /// the arguments that are not their defaults.
    fn apply(&self, settings: &mut Settings) {
        match extension(self.locale, "ks").as_str() {
            "level1" => settings.strength = 0,
            "level2" => settings.strength = 1,
            "level3" => settings.strength = 2,
            "level4" => settings.strength = 3,
            "identic" => settings.strength = IDENTICAL,
            _ => {}
        }
        match extension(self.locale, "kn").as_str() {
            "true" | "yes" => settings.numeric = true,
            "false" | "no" => settings.numeric = false,
            _ => {}
        }
        match extension(self.locale, "kf").as_str() {
            "upper" => settings.case_first = CaseFirst::Upper,
            "lower" => settings.case_first = CaseFirst::Lower,
            "false" => settings.case_first = CaseFirst::Off,
            _ => {}
        }
        match extension(self.locale, "ka").as_str() {
            "shifted" => settings.shifted = true,
            "noignore" => settings.shifted = false,
            _ => {}
        }
        match self.strength {
            1 => settings.strength = 0,
            2 => settings.strength = 1,
            4 => settings.strength = 3,
            5 => settings.strength = IDENTICAL,
            _ => {}
        }
        match self.case_first {
            2 => settings.case_first = CaseFirst::Upper,
            3 => settings.case_first = CaseFirst::Lower,
            4 => settings.case_first = CaseFirst::Off,
            _ => {}
        }
        settings.numeric |= self.numeric;
        settings.shifted |= self.ignore_punctuation;
    }
}

/// The changes a locale makes to the root order: those of the type its `-u-co-`
/// extension names, or of its own. A locale may have none.
fn tailoring(data: &Data, locale: &str) -> Option<Tailoring> {
    let chain = chain(data, locale, Inheritance::Collation);
    let records = Records::along(data, &chain);
    let own = records.find("collation-default").unwrap_or("standard");
    let named = extension(locale, "co");
    let named = match named.as_str() {
        "" | "default" => own,
        named => type_named(named),
    };
    let bytes = records.tailoring(named).or_else(|| records.tailoring(own));
    Tailoring::decode(bytes?)
}

/// Where the root's groups go when `order` names some of them: the special
/// groups it does not name come first, and `others` stands for the scripts it
/// does not name, which are last when it has no `others` (UTS #35 Part 5,
/// "Collation Reordering").
fn moves(root: &Root, order: &[String]) -> Vec<(u32, u32)> {
    if order.is_empty() || root.groups.is_empty() {
        return Vec::new();
    }
    let find = |name: &str| {
        root.groups
            .iter()
            .rposition(|g| g.names.iter().any(|n| n.eq_ignore_ascii_case(name)))
    };
    let special = ["space", "punct", "symbol", "currency", "digit"].map(find);
    let is_others = |name: &str| matches!(name, "others" | "zzzz" | "zyyy");
    let order: Vec<String> = order.iter().map(|name| name.to_lowercase()).collect();
    let named = order.iter().filter(|name| !is_others(name));
    let named: Vec<usize> = named.filter_map(|name| find(name)).collect();
    let unnamed = (0..root.groups.len()).filter(|i| !named.contains(i));
    let (mut groups, others): (Vec<usize>, Vec<usize>) =
        unnamed.partition(|i| special.contains(&Some(*i)));
    for name in &order {
        if is_others(name) {
            groups.extend(&others);
        } else if let Some(i) = find(name).filter(|i| !groups.contains(i)) {
            groups.push(i);
        }
    }
    if !order.iter().any(|name| is_others(name)) {
        groups.extend(&others);
    }
    let starts: Vec<u32> = root.groups.iter().map(|group| group.start).collect();
    let mut to = starts[0];
    let mut moves: Vec<(u32, u32)> = starts.iter().map(|start| (*start, *start)).collect();
    for i in groups {
        moves[i].1 = to;
        let end = starts.get(i + 1).unwrap_or(&root.groups_end);
        to = to.wrapping_add(end.wrapping_sub(starts[i]));
    }
    moves
}

impl Collator {
    /// The collator of a text [`collator_new_raw`] wrote.
    fn of(data: &Data, spec: &str) -> Arc<Collator> {
        let made = || {
            data.collators
                .made
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        };
        if let Some(collator) = made().get(spec) {
            return collator.clone();
        }
        // A program with no root collation orders text by its code points.
        let root = || Arc::new(Root::decode(&data.collation_root).unwrap_or_default());
        let root = data.collators.root.get_or_init(root).clone();
        let read = Spec::read(spec);
        let tailoring = tailoring(data, read.locale).unwrap_or_default();
        let mut settings = tailoring.settings;
        read.apply(&mut settings);
        let levels = [
            (Level::Primary, true),
            (Level::Secondary, settings.strength >= 1),
            (Level::Case, settings.case_level),
            (Level::Tertiary, settings.strength >= 2),
            (Level::Quaternary, settings.strength >= 3),
        ];
        let levels = levels.into_iter().filter(|(_, compared)| *compared);
        let collator = Arc::new(Collator {
            moves: moves(&root, &tailoring.order),
            levels: levels.map(|(level, _)| level).collect(),
            root,
            tailoring,
            settings,
        });
        made().insert(spec.to_string(), collator.clone());
        collator
    }

    /// The elements of a text in NFD.
    fn elements(&self, text: &[char]) -> Vec<Element> {
        let numeric = self.settings.numeric;
        self.root.elements(&self.tailoring.table, numeric, text)
    }

    /// The weights of elements at a level, without those the level skips.
    fn weights<'a>(&'a self, level: Level, of: &'a [Element]) -> impl Iterator<Item = u32> + 'a {
        let Settings {
            shifted,
            case_first,
            case_level,
            ..
        } = self.settings;
        // Whether the last element with a primary weight was a space or
        // punctuation that is ignored, and with it the marks on it.
        let mut ignored = false;
        of.iter().filter_map(move |element| {
            let (primary, low) = ((element >> 32) as u32, *element as u32);
            if shifted && primary != 0 {
                ignored = primary > SEPARATOR && primary <= self.root.variable_top;
            }
            let own_primary = (primary != 0).then(|| self.moved(primary));
            if ignored {
                return own_primary.filter(|_| level == Level::Quaternary);
            }
            match level {
                Level::Primary => own_primary,
                Level::Secondary => Some(low >> 16).filter(|weight| *weight != 0),
                Level::Case => own_primary.map(|_| match (case_first, (low & CASE_BITS) >> 14) {
                    (CaseFirst::Upper, case) => 3u32.wrapping_sub(case),
                    (_, case) => case + 1,
                }),
                _ if low & TERTIARY_BITS == 0 => None,
                Level::Quaternary => Some(0xffff_ff3f | (low & QUATERNARY_BITS)),
                Level::Tertiary => Some(match case_first {
                    _ if case_level => low & TERTIARY_BITS,
                    CaseFirst::Off => low & TERTIARY_BITS,
                    CaseFirst::Lower => low & (TERTIARY_BITS | CASE_BITS),
                    CaseFirst::Upper => {
                        let weight = low & (TERTIARY_BITS | CASE_BITS);
                        // A mark on its own has no case to turn over.
                        if low >> 16 != 0 {
                            weight ^ CASE_BITS
                        } else {
                            weight + 0x4000
                        }
                    }
                }),
            }
        })
    }

    /// A primary weight where the locale's order puts it.
    fn moved(&self, primary: u32) -> u32 {
        let at = self.moves.partition_point(|(start, _)| *start <= primary);
        match at.checked_sub(1).map(|i| self.moves[i]) {
            Some((start, to)) if primary < self.root.groups_end => to.wrapping_add(primary - start),
            _ => primary,
        }
    }

    /// A level's weights in the order they are compared in.
    fn compared<'a>(
        &'a self,
        level: Level,
        of: &'a [Element],
    ) -> Box<dyn Iterator<Item = u32> + 'a> {
        if level == Level::Secondary && self.settings.backwards {
            let weights: Vec<u32> = self.weights(level, of).collect();
            return Box::new(weights.into_iter().rev());
        }
        Box::new(self.weights(level, of))
    }

    fn compare(&self, a: &str, b: &str) -> Ordering {
        if a == b {
            return Ordering::Equal;
        }
        let (a, b) = (nfd(a), nfd(b));
        let (left, right) = (self.elements(&a), self.elements(&b));
        let order = self
            .levels
            .iter()
            .map(|level| {
                self.compared(*level, &left)
                    .cmp(self.compared(*level, &right))
            })
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal);
        match self.settings.strength {
            IDENTICAL => order.then_with(|| a.cmp(&b)),
            _ => order,
        }
    }

    /// Bytes that compare as the text does: each level's weights at a set
    /// width, none starting with a 0, which is between the levels.
    fn sort_key(&self, text: &str) -> Vec<u8> {
        let text = nfd(text);
        let elements = self.elements(&text);
        let mut key = Vec::new();
        for (i, level) in self.levels.iter().enumerate() {
            if i > 0 {
                key.push(0);
            }
            let unused = match level {
                Level::Primary | Level::Quaternary => 0,
                Level::Secondary | Level::Tertiary => 2,
                Level::Case => 3,
            };
            for weight in self.compared(*level, &elements) {
                key.extend_from_slice(&weight.to_be_bytes()[unused..]);
            }
        }
        if self.settings.strength == IDENTICAL {
            key.push(0);
            key.extend(text.iter().collect::<String>().bytes());
        }
        key
    }
}

/// The code points of a text's NFD, which is what it is compared by.
fn nfd(text: &str) -> Vec<char> {
    normalize(text, Form::Nfd).chars().collect()
}

/// `Collator.new`: the text a `Collator` is, which the functions below take.
pub fn collator_new_raw(
    locale: &str,
    strength: i64,
    numeric: bool,
    case_first: i64,
    ignore_punctuation: bool,
) -> String {
    format!("{locale};{strength};{numeric};{case_first};{ignore_punctuation}")
}

/// `Debug` for `Collator`: the call that makes it.
pub fn collator_inspect_raw(spec: &str) -> String {
    let spec = Spec::read(spec);
    let mut out = format!("Collator.new(Locale\"{}\"", spec.locale);
    let strength = match spec.strength {
        1 => "Primary",
        2 => "Secondary",
        4 => "Quaternary",
        5 => "Identical",
        _ => "",
    };
    let case_first = match spec.case_first {
        2 => "Upper",
        3 => "Lower",
        4 => "Off",
        _ => "",
    };
    let argument = |name: &str, value: &str| match value {
        "" => Cow::Borrowed(""),
        value => Cow::Owned(format!(", {name}{value}")),
    };
    out += &argument("strength: Strength.", strength);
    out += &argument("numeric: ", if spec.numeric { "True" } else { "" });
    out += &argument("case_first: CaseFirst.", case_first);
    let ignores = if spec.ignore_punctuation { "True" } else { "" };
    out += &argument("ignore_punctuation: ", ignores);
    out + ")"
}

/// `Collator.compare`: -1, 0 or 1.
pub fn collator_compare_raw(data: &Data, spec: &str, a: &str, b: &str) -> i64 {
    Collator::of(data, spec).compare(a, b) as i64
}

/// `Collator.sort_key`.
pub fn collator_sort_key_raw(data: &Data, spec: &str, text: &str) -> Vec<u8> {
    Collator::of(data, spec).sort_key(text)
}
