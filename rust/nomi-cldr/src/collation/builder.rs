//! Makes the table of a locale from its rules, as ICU's `CollationBuilder`
//! does.
//!
//! The weights that rules are about are nodes of lists, one list for each
//! primary weight of the root, with the secondary and the tertiary weights
//! after it that a rule named. A relation puts a node after the one it is about.
//! Until every rule is read, the last element of a mapping stands for a node.
//! Then each node that rules put in gets a weight between its neighbours'.

use std::collections::BTreeMap;

use nomi_locale::collation::{
    element, type_named, CaseFirst, Element, Settings, Table, CASE_BITS, CORE_HAN, UNASSIGNED,
};
use nomi_text::normalize::{normalize, Form};

use super::fractional::Fractional;
use super::rules::{at, read, Place, Rule};
use super::weights::{Weights, BEFORE, LAST_COMMON_SECONDARY, SECONDARY_END, TERTIARY_END};
use super::{
    encode, made, primary, secondary, set, strength, tertiary, Mappings, Rules, COMMON, IDENTICAL,
    PRIMARY, QUATERNARY, SECONDARY, TERTIARY,
};

/// The most elements that a text may have.
const MOST_ELEMENTS: usize = 31;

#[derive(Clone, Copy, Debug)]
struct Node {
    /// The weight at the node's level, which a rule's node has none of yet.
    weight: u32,
    strength: u32,
    before: usize,
    after: Option<usize>,
    is_tailored: bool,
    /// Whether the node has one below the common weight after it, and with it
    /// one of the common weight, at the secondary level and at the tertiary.
    has_before: [bool; 2],
    /// What a rule's node is an element of, once it has a weight.
    element: Element,
}

impl Node {
    fn of_root(weight: u32, strength: u32) -> Node {
        Node {
            weight,
            strength,
            before: 0,
            after: None,
            is_tailored: false,
            has_before: [false; 2],
            element: 0,
        }
    }
}

/// The element that stands for a node, as one of a strength.
fn standing(node: usize, strength: u32) -> Element {
    1 << 56 | (node as u64) << 32 | u64::from(strength) << 16
}

/// The node that an element stands for. No weight starts with a byte of 1.
fn node_of(element: Element) -> Option<usize> {
    (element >> 56 == 1).then_some((element >> 32) as usize & 0xff_ffff)
}

fn strength_of(element: Element) -> u32 {
    match node_of(element) {
        Some(_) => secondary(element),
        None => strength(element),
    }
}

pub(super) struct Builder<'a> {
    fractional: &'a Fractional,
    rules: &'a Rules,
    /// The mappings that differ from the root's, and a table of them for the
    /// elements of the texts that the next rules name.
    mappings: BTreeMap<char, Mappings>,
    table: Table,
    nodes: Vec<Node>,
    /// The first node of each list, by its primary weight.
    lists: BTreeMap<u32, usize>,
    /// The elements of the last place, the last of which stands for its node.
    place: Vec<Element>,
    settings: Settings,
    order: Vec<String>,
    /// The collations that are being read, each of which imports the next.
    importing: Vec<(String, String)>,
}

type Done = Result<(), String>;

impl Builder<'_> {
    /// The bytes of the table that a locale's rules of a type make.
    pub fn compile(
        fractional: &Fractional,
        rules: &Rules,
        locale: &str,
        kind: &str,
    ) -> Result<Vec<u8>, String> {
        let mut builder = Builder {
            fractional,
            rules,
            mappings: BTreeMap::new(),
            table: Table::default(),
            nodes: Vec::new(),
            lists: BTreeMap::new(),
            place: Vec::new(),
            settings: Settings::default(),
            order: Vec::new(),
            importing: Vec::new(),
        };
        builder.read(locale.to_string(), kind.to_string())?;
        builder.weigh()?;
        builder.finish();
        encode::tailoring(&builder.settings, &builder.order, &builder.mappings)
    }

    fn weights(&self) -> &Weights {
        &self.fractional.weights
    }

    /// Follows the rules of a locale's collation.
    fn read(&mut self, locale: String, kind: String) -> Done {
        let key = (locale, kind);
        let (locale, kind) = &key;
        if self.importing.contains(&key) {
            return Err(format!("{locale} {kind} imports itself"));
        }
        let rules = self.rules.rules.get(&key);
        let rules = read(rules.ok_or_else(|| format!("{locale} has no {kind} collation"))?)?;
        self.importing.push(key);
        for (line, rule) in rules {
            let done = match &rule {
                Rule::Go { before, to } => self.go(*before, to),
                Rule::Relation {
                    strength,
                    after,
                    text,
                    extension,
                } => self.relation(*strength, after, text, extension),
                Rule::Setting { name, args, set } => self.setting(name, args, set),
                Rule::Import(tag) => {
                    let (locale, kind) = tag.split_once("-u-co-").unwrap_or((tag, "standard"));
                    let locale = if locale == "und" { "root" } else { locale };
                    self.read(locale.replace('-', "_"), type_named(kind).to_string())
                }
            };
            done.map_err(|why| at(line, &format!("{rule:?}: {why}")))?;
        }
        self.importing.pop();
        Ok(())
    }

    fn setting(&mut self, name: &str, args: &[String], set_of: &[char]) -> Done {
        let arg = args.first().map_or("", String::as_str);
        match (name, arg) {
            ("strength", "1" | "2" | "3" | "4") => {
                self.settings.strength = u64::from(arg.as_bytes()[0] - b'1');
            }
            ("strength", "I") => self.settings.strength = IDENTICAL.into(),
            ("alternate", "shifted") => self.settings.shifted = true,
            ("alternate", "non-ignorable") => self.settings.shifted = false,
            ("caseFirst", "upper") => self.settings.case_first = CaseFirst::Upper,
            ("caseFirst", "lower") => self.settings.case_first = CaseFirst::Lower,
            ("caseFirst", "off") => self.settings.case_first = CaseFirst::Off,
            ("caseLevel", _) => self.settings.case_level = arg == "on",
            ("backwards", "2") => self.settings.backwards = true,
            ("numericOrdering", _) => self.settings.numeric = arg == "on",
            ("reorder", _) => self.order = args.to_vec(),
            ("suppressContractions", _) => {
                for c in set_of {
                    let alone = (c.to_string(), String::new());
                    let root = self.fractional.mappings.get(c);
                    let elements = root.and_then(|of| of.get(&alone)).cloned();
                    let elements = elements.unwrap_or_else(|| self.implicit(*c));
                    self.set(*c, Mappings::from([(alone, elements)]));
                }
            }
            // Text is compared in NFD always, and the others are ICU's own.
            ("normalization" | "optimize" | "hiraganaQ", _) => {}
            _ => return Err("nothing reads this setting".to_string()),
        }
        Ok(())
    }

    fn implicit(&self, c: char) -> Vec<Element> {
        vec![self.fractional.root.implicit(c)]
    }

    fn set(&mut self, first: char, mappings: Mappings) {
        set(&mut self.table, first, &mappings);
        self.mappings.insert(first, mappings);
    }

    /// The elements of a text by the rules so far.
    fn elements(&self, text: &str) -> Vec<Element> {
        let text: Vec<char> = text.chars().collect();
        self.fractional.root.elements(&self.table, false, &text)
    }

    /// Makes a text the last place, or what is just before it at a level.
    fn go(&mut self, before: u32, to: &Place) -> Done {
        self.place = match to {
            Place::Text(text) => self.elements(&nfd(text)),
            Place::Named(name) => vec![self.named(name)?],
        };
        if self.place.len() > MOST_ELEMENTS {
            return Err("it has too many elements".to_string());
        }
        if before == IDENTICAL {
            return Ok(());
        }
        let mut at = self.node_of_place(before)?;
        while self.nodes[at].strength > before {
            at = self.nodes[at].before;
        }
        let node = self.nodes[at];
        let mut strength = before;
        if node.strength == before && node.is_tailored {
            at = node.before;
        } else if before == PRIMARY {
            let weight = node.weight;
            if weight == 0 {
                return Err("nothing is before what has no primary weight".to_string());
            }
            let trailing = primary(self.fractional.position("first trailing"));
            if weight <= self.weights().first() || weight == trailing {
                return Err("nothing can go before the first of these".to_string());
            }
            at = self.list(self.weights().primary_before(weight));
            while let Some(after) = self.nodes[at].after {
                at = after;
            }
        } else {
            at = self.common(at, SECONDARY);
            if before >= TERTIARY {
                at = self.common(at, TERTIARY);
            }
            let node = self.nodes[at];
            if node.strength == before {
                if node.weight == 0 {
                    return Err("nothing is before what has no weight".to_string());
                }
                let weight = self.weight_before(at, before);
                // The root's weight that is there now.
                let mut root = node.before;
                while self.nodes[root].strength > before
                    || self.nodes[root].strength == before && self.nodes[root].is_tailored
                {
                    root = self.nodes[root].before;
                }
                let is_there = match self.nodes[root].strength {
                    strength if strength == before => self.nodes[root].weight == weight,
                    _ => weight == COMMON,
                };
                at = match is_there {
                    true => node.before,
                    false => self.insert(node.before, Some(at), Node::of_root(weight, before)),
                };
            } else {
                at = self.weak(at, BEFORE, before);
            }
            strength = self
                .place
                .last()
                .map_or(IDENTICAL, |last| strength_of(*last));
        }
        self.stand(at, strength);
        Ok(())
    }

    /// Makes the last element of the place stand for a node.
    fn stand(&mut self, node: usize, strength: u32) {
        if let Some(last) = self.place.last_mut() {
            *last = standing(node, strength);
        }
    }

    /// The element of a place that has a name.
    fn named(&mut self, name: &str) -> Result<Element, String> {
        let root = &self.fractional.root;
        let none = || format!("the root has no [{name}]");
        // Whether the place is where a group starts, which the first of the
        // group is after.
        let mut is_start = false;
        let (of, strength) = match name {
            "first tertiary ignorable" | "last tertiary ignorable" => return Ok(0),
            "first secondary ignorable" => {
                let at = self.node_of_root(0, TERTIARY);
                let after = self.nodes[at].after;
                return Ok(match after.map(|after| (after, self.nodes[after])) {
                    Some((after, node)) if node.is_tailored && node.strength == TERTIARY => {
                        standing(after, TERTIARY)
                    }
                    _ => self.fractional.position(name),
                });
            }
            "last secondary ignorable" => (self.fractional.position(name), TERTIARY),
            "first primary ignorable" => {
                let at = self.node_of_root(0, SECONDARY);
                let mut after = self.nodes[at].after;
                while let Some(at) = after {
                    let node = self.nodes[at];
                    if node.strength == SECONDARY && node.is_tailored {
                        let at = if node.has_before[1] {
                            self.past_before(at)
                        } else {
                            at
                        };
                        return Ok(standing(at, SECONDARY));
                    }
                    if node.strength <= SECONDARY {
                        break;
                    }
                    after = node.after;
                }
                (self.fractional.position(name), SECONDARY)
            }
            "last primary ignorable" => (self.fractional.position(name), SECONDARY),
            "first variable" => {
                is_start = true;
                (element(self.weights().first()), PRIMARY)
            }
            "last variable" => {
                let weight = self.weights().at_most(root.variable_top).ok_or_else(none)?;
                let low = self.weights().last_of(weight);
                (u64::from(weight) << 32 | u64::from(low), PRIMARY)
            }
            "first regular" => {
                is_start = true;
                let weight = self.weights().at_least(root.variable_top + 1);
                (element(weight.ok_or_else(none)?), PRIMARY)
            }
            "last regular" => {
                // What goes after it is with Han when the groups have another
                // order, as ICU has it.
                let mut groups = root.groups.iter();
                let han = groups.find(|group| group.names.iter().any(|name| name == "Hani"));
                let weight = self
                    .weights()
                    .at_least(han.map_or(CORE_HAN, |han| han.start));
                (element(weight.ok_or_else(none)?), PRIMARY)
            }
            "first implicit" => (root.implicit('\u{4e00}'), PRIMARY),
            "first trailing" => {
                is_start = true;
                (element(primary(self.fractional.position(name))), PRIMARY)
            }
            _ => return Err(format!("no rule can go to [{name}]")),
        };
        let mut at = self.node_of_root(of, strength);
        if name.starts_with("first ") {
            let mut of = of;
            if is_start && self.nodes[at].has_before == [false; 2] {
                match self.nodes[at].after {
                    Some(after) => {
                        at = after;
                        of = standing(at, strength);
                    }
                    None => {
                        of = element(self.weights().primary_after(primary(of)));
                        at = self.node_of_root(of, PRIMARY);
                    }
                }
            }
            if self.nodes[at].has_before != [false; 2] {
                for level in 0..2 {
                    if self.nodes[at].has_before[level] {
                        at = self.past_before(at);
                    }
                }
                of = standing(at, strength);
            }
            return Ok(of);
        }
        while let Some(after) = self.nodes[at].after {
            if self.nodes[after].strength < strength {
                break;
            }
            at = after;
        }
        Ok(match self.nodes[at].is_tailored {
            true => standing(at, strength),
            false => of,
        })
    }

    /// The node of the common weight that follows the one below it.
    fn past_before(&self, at: usize) -> usize {
        let after = |at: usize| self.nodes[at].after.unwrap_or(at);
        after(after(at))
    }

    /// Puts a text after the last place, and makes it that.
    fn relation(&mut self, strength: u32, after: &str, text: &str, extension: &str) -> Done {
        let (after, text) = (nfd(after), nfd(text));
        if strength != IDENTICAL {
            let at = self.node_of_place(strength)?;
            let last = self.place.last().copied().unwrap_or(0);
            if strength == PRIMARY && node_of(last).is_none() && primary(last) == 0 {
                return Err("what has no primary weight has none after it".to_string());
            }
            if strength == QUATERNARY && last == 0 {
                return Err("what has no weight has no quaternary one after it".to_string());
            }
            let node = self.insert_tailored(at, strength);
            self.stand(node, strength.min(strength_of(last)));
        }
        self.set_case(&text);
        let mut elements = self.place.clone();
        if !extension.is_empty() {
            elements.extend(self.elements(&nfd(extension)));
        }
        if elements.len() > MOST_ELEMENTS {
            return Err("it has too many elements".to_string());
        }
        self.map(after, text, elements)
    }

    /// Adds a mapping. The mappings of a code point stand for all of the root's,
    /// so the first brings those along.
    fn map(&mut self, after: String, text: String, elements: Vec<Element>) -> Done {
        let first = text.chars().next().ok_or("a mapping of no text")?;
        let own = self.mappings.remove(&first).unwrap_or_else(|| {
            let mut of = self.fractional.mappings.get(&first).cloned();
            let of = of.get_or_insert_default();
            let alone = of.entry((first.to_string(), String::new()));
            alone.or_insert_with(|| self.implicit(first));
            std::mem::take(of)
        });
        let mut mappings = own;
        mappings.insert((text, after), elements);
        self.set(first, mappings);
        Ok(())
    }

    /// Gives the elements of the place the case that the root's elements of a
    /// text have: each with a primary weight that of the root's in the same
    /// order, and the last one that of the rest, which is mixed when they
    /// differ.
    fn set_case(&mut self, text: &str) {
        let is_primary = |of: &&Element| strength_of(**of) == PRIMARY;
        let count = self.place.iter().filter(is_primary).count();
        let text: Vec<char> = text.chars().collect();
        let root = self
            .fractional
            .root
            .elements(&Table::default(), false, &text);
        let of_root = root.iter().filter(|of| primary(**of) != 0);
        let mut cases: Vec<u32> = of_root.map(|of| *of as u32 & CASE_BITS).collect();
        if let Some((last, rest)) = cases
            .get(count.saturating_sub(1)..)
            .and_then(<[u32]>::split_first)
        {
            if rest.iter().any(|case| case != last) {
                cases[count.saturating_sub(1)] = 1 << 14;
            }
        }
        let mut cases = cases.into_iter();
        for of in &mut self.place {
            let case = match strength_of(*of) {
                PRIMARY => cases.next().unwrap_or(0),
                TERTIARY => 0x8000,
                _ => 0,
            };
            *of = *of & !u64::from(CASE_BITS) | u64::from(case);
        }
    }

    /// The node of the last element of the place with a weight at a level, which
    /// becomes its last.
    fn node_of_place(&mut self, strength: u32) -> Result<usize, String> {
        while self
            .place
            .last()
            .is_some_and(|x| strength_of(*x) > strength)
        {
            self.place.pop();
        }
        let last = self.place.last().copied().unwrap_or(0);
        if self.place.is_empty() {
            self.place.push(last);
        }
        if let Some(node) = node_of(last) {
            return Ok(node);
        }
        let trailing = primary(self.fractional.position("first trailing"));
        if (UNASSIGNED..trailing).contains(&primary(last)) {
            return Err("it is of an unassigned code point".to_string());
        }
        Ok(self.node_of_root(last, strength))
    }

    /// The node of an element of the root at a level.
    fn node_of_root(&mut self, of: Element, strength: u32) -> usize {
        let mut at = self.list(primary(of));
        if strength >= SECONDARY {
            at = self.weak(at, secondary(of), SECONDARY);
        }
        if strength >= TERTIARY {
            at = self.weak(at, tertiary(of), TERTIARY);
        }
        at
    }

    /// The first node of the list of a primary weight.
    fn list(&mut self, weight: u32) -> usize {
        let next = self.nodes.len();
        let at = *self.lists.entry(weight).or_insert(next);
        if at == next {
            self.nodes.push(Node::of_root(weight, PRIMARY));
        }
        at
    }

    /// The node of a root's secondary or tertiary weight after another.
    fn weak(&mut self, at: usize, weight: u32, level: u32) -> usize {
        if weight == COMMON {
            return self.common(at, level);
        }
        let own = (level - SECONDARY) as usize;
        let node = self.nodes[at];
        if weight != 0 && weight < COMMON && !node.has_before[own] {
            // The common weight, which the node stood for, gets one of its own
            // after this.
            let mut common = Node::of_root(COMMON, level);
            self.nodes[at].has_before[own] = true;
            if level == SECONDARY {
                common.has_before[1] = std::mem::take(&mut self.nodes[at].has_before[1]);
            }
            let below = self.insert(at, node.after, Node::of_root(weight, level));
            self.insert(below, node.after, common);
            return below;
        }
        // It is before the next node of a stronger level, and before the root's
        // next one of this level with a larger weight.
        let (mut at, mut after) = (at, node.after);
        while let Some(next) = after {
            let node = self.nodes[next];
            if node.strength < level {
                break;
            }
            if node.strength == level && !node.is_tailored {
                if node.weight == weight {
                    return next;
                }
                if node.weight > weight {
                    break;
                }
            }
            (at, after) = (next, node.after);
        }
        self.insert(at, after, Node::of_root(weight, level))
    }

    /// Adds a rule's node after another.
    fn insert_tailored(&mut self, at: usize, strength: u32) -> usize {
        let mut at = at;
        if strength >= SECONDARY {
            at = self.common(at, SECONDARY);
        }
        if strength >= TERTIARY {
            at = self.common(at, TERTIARY);
        }
        let mut after = self.nodes[at].after;
        while let Some(next) = after.filter(|next| self.nodes[*next].strength > strength) {
            (at, after) = (next, self.nodes[next].after);
        }
        let node = Node {
            is_tailored: true,
            ..Node::of_root(0, strength)
        };
        self.insert(at, after, node)
    }

    fn insert(&mut self, before: usize, after: Option<usize>, node: Node) -> usize {
        let at = self.nodes.len();
        let node = Node {
            before,
            after,
            ..node
        };
        self.nodes.push(node);
        self.nodes[before].after = Some(at);
        if let Some(after) = after {
            self.nodes[after].before = at;
        }
        at
    }

    /// The node of the common weight at a level that a node is of: itself, when
    /// it has none below that.
    fn common(&self, at: usize, level: u32) -> usize {
        let node = &self.nodes[at];
        if node.strength >= level || !node.has_before[(level - SECONDARY) as usize] {
            return at;
        }
        let after = |at: usize| self.nodes[at].after;
        let mut next = after(at).and_then(after);
        while let Some(at) = next {
            let node = &self.nodes[at];
            if !node.is_tailored && node.strength <= level && node.weight >= COMMON {
                return at;
            }
            next = node.after;
        }
        at
    }

    /// The weight that the root has before a node's at a level.
    fn weight_before(&self, at: usize, level: u32) -> u32 {
        let up = |mut at: usize, level: u32| {
            while self.nodes[at].strength > level {
                at = self.nodes[at].before;
            }
            at
        };
        let weight = |at: usize, level: u32| match self.nodes[at] {
            node if node.strength == level => node.weight,
            _ => COMMON,
        };
        let second = up(at, SECONDARY);
        let first = up(second, PRIMARY);
        if self.nodes[second].is_tailored || self.nodes[first].is_tailored {
            return BEFORE;
        }
        let (p, s) = (self.nodes[first].weight, weight(second, SECONDARY));
        match level {
            SECONDARY => self.weights().secondary_before(p, s),
            _ => self.weights().tertiary_before(p, s, weight(at, TERTIARY)),
        }
    }

    /// How many of a rule's nodes of a level follow each other from a node on,
    /// up to one of the root's.
    fn run(&self, from: usize, level: u32) -> u32 {
        let mut count = 0;
        let mut next = Some(from);
        while let Some(at) = next {
            let node = self.nodes[at];
            if node.strength < level || node.strength == level && !node.is_tailored {
                break;
            }
            count += u32::from(node.strength == level);
            next = node.after;
        }
        count
    }

    /// Gives each of the rules' nodes its element.
    fn weigh(&mut self) -> Done {
        let gap = |level: &str| format!("too many texts between two of the root's: {level}");
        let position = |name: &str| self.fractional.position(name);
        let first_tertiary = tertiary(position("first secondary ignorable"));
        let first_secondary = secondary(position("first primary ignorable"));
        let lists: Vec<(u32, usize)> = self.lists.iter().map(|(p, at)| (*p, *at)).collect();
        for (mut p, start) in lists {
            let common = if p == 0 { 0 } else { COMMON };
            let (mut s, mut t, mut q) = (common, common, 0);
            // The weights of the run of nodes at each level that this is in.
            let mut firsts: Option<Run> = None;
            let mut seconds: Option<Run> = None;
            let mut thirds: Option<Run> = None;
            let mut next = self.nodes[start].after;
            while let Some(at) = next {
                let node = self.nodes[at];
                next = node.after;
                match node.strength {
                    QUATERNARY => {
                        if q == 3 {
                            return Err(gap("quaternary"));
                        }
                        q += 1;
                    }
                    TERTIARY if node.is_tailored => {
                        if thirds.is_none() {
                            let end = match t {
                                0 => first_tertiary,
                                _ if firsts.is_none() && seconds.is_none() => {
                                    self.weights().tertiary_after(p, s, t)
                                }
                                BEFORE => COMMON,
                                _ => TERTIARY_END,
                            };
                            let from = if t == 0 { TERTIARY_END - 0x100 } else { t };
                            thirds = Run::tertiary(from, end, self.run(at, TERTIARY));
                        }
                        t = thirds.as_mut().ok_or_else(|| gap("tertiary"))?.next();
                        q = 0;
                    }
                    TERTIARY => {
                        t = node.weight;
                        thirds = None;
                        q = 0;
                    }
                    SECONDARY => {
                        if node.is_tailored {
                            if seconds.is_none() {
                                let end = match s {
                                    0 => first_secondary,
                                    _ if firsts.is_none() => self.weights().secondary_after(p, s),
                                    BEFORE => COMMON,
                                    _ => SECONDARY_END,
                                };
                                let from = match s {
                                    0 => SECONDARY_END - 0x100,
                                    COMMON => LAST_COMMON_SECONDARY,
                                    s => s,
                                };
                                seconds = Run::new(from, end, self.run(at, SECONDARY));
                            }
                            s = seconds.as_mut().ok_or_else(|| gap("secondary"))?.next();
                        } else {
                            s = node.weight;
                            seconds = None;
                        }
                        t = if s == 0 { 0 } else { COMMON };
                        thirds = None;
                        q = 0;
                    }
                    _ => {
                        if firsts.is_none() {
                            let end = self.weights().primary_after(p);
                            firsts = Run::new(p, end, self.run(at, PRIMARY));
                        }
                        p = firsts.as_mut().ok_or_else(|| gap("primary"))?.next();
                        (s, t, q) = (COMMON, COMMON, 0);
                        (seconds, thirds) = (None, None);
                    }
                }
                if node.is_tailored {
                    self.nodes[at].element = made(p, s, t | q << 6);
                }
            }
        }
        Ok(())
    }

    /// Puts the element of its node in the place of each that stands for one.
    fn finish(&mut self) {
        let elements = self.mappings.values_mut().flat_map(Mappings::values_mut);
        for of in elements.flatten() {
            if let Some(node) = node_of(*of) {
                *of = self.nodes[node].element | *of & u64::from(CASE_BITS);
            }
        }
    }
}

/// Weights one after another.
struct Run {
    next: u32,
    is_tertiary: bool,
}

impl Run {
    /// `count` weights between two others, or `None` when there are not so many.
    fn new(from: u32, end: u32, count: u32) -> Option<Run> {
        let is_room = end > from && end - from > count;
        is_room.then_some(Run {
            next: from,
            is_tertiary: false,
        })
    }

    /// The same of tertiary weights, whose bytes have six bits each.
    fn tertiary(from: u32, end: u32, count: u32) -> Option<Run> {
        let packed = |weight: u32| weight >> 8 << 6 | weight & 0x3f;
        let run = Run::new(packed(from), packed(end), count)?;
        Some(Run {
            is_tertiary: true,
            ..run
        })
    }

    fn next(&mut self) -> u32 {
        self.next += 1;
        match self.is_tertiary {
            true => self.next >> 6 << 8 | self.next & 0x3f,
            false => self.next,
        }
    }
}

fn nfd(text: &str) -> String {
    normalize(text, Form::Nfd)
}
