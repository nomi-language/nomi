//! `FractionalUCA_SHORT.txt`: the root order, with room between its weights for
//! what a locale puts there.

use std::collections::{BTreeMap, HashMap};

use nomi_locale::collation::{Element, Group, Root};

use super::weights::Weights;
use super::{made, primary, secondary, set, tertiary, Mappings};

pub(super) struct Fractional {
    pub root: Root,
    /// The mappings of `root`, by the first code point of their texts.
    pub mappings: BTreeMap<char, Mappings>,
    pub weights: Weights,
    /// The element of each position that the file names (`first regular`).
    positions: HashMap<String, Element>,
}

/// The positions that a table is made with, which must all be there.
const POSITIONS: [&str; 7] = [
    "first secondary ignorable",
    "last secondary ignorable",
    "first primary ignorable",
    "last primary ignorable",
    "first trailing",
    "last implicit",
    "variable top",
];

impl Fractional {
    pub fn read(text: &str) -> Result<Fractional, String> {
        let mut root = Root::default();
        let mut positions = HashMap::new();
        // The names of the groups that primary weights start with a byte of.
        let mut names: HashMap<u8, Vec<String>> = HashMap::new();
        // The first primary weight of each group, in order.
        let mut starts: Vec<(u32, String)> = Vec::new();
        // What a mapping's elements are can depend on the ranges of Han.
        let mut lines: Vec<(String, String, &str)> = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let bad = |why: String| format!("FractionalUCA line {}: {why}", i + 1);
            let (line, comment) = line.split_once('#').unwrap_or((line, ""));
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(line) = line.strip_prefix('[') {
                let line = line.strip_suffix(']').unwrap_or(line).trim();
                if let Some(ranges) = line.strip_prefix("Unified_Ideograph ") {
                    for range in ranges.split_whitespace() {
                        let (first, last) = range.split_once("..").unwrap_or((range, range));
                        let range = (hex(first).map_err(bad)?, hex(last).map_err(bad)?);
                        root.han.push(range);
                    }
                } else if let Some(byte) = line.strip_prefix("top_byte") {
                    let mut fields = byte.split_whitespace();
                    let byte = weight(fields.next().unwrap_or("?"), 1).map_err(bad)?;
                    let of = fields.filter(|name| *name != "COMPRESS");
                    names.insert(byte as u8, of.map(str::to_string).collect());
                } else if let Some(top) = line.strip_prefix("variable top = ") {
                    root.variable_top = weight(top, 4).map_err(bad)?;
                    positions.insert("variable top".to_string(), 0);
                } else if line.starts_with("first ") || line.starts_with("last ") {
                    let (name, of) = line
                        .split_once('[')
                        .ok_or_else(|| bad("a position with no element".to_string()))?;
                    // An `X` is any weight.
                    let of = format!("[{}", of.replace('X', "05"));
                    let of = elements(&of, None).map_err(bad)?;
                    let [element] = of[..] else {
                        return Err(bad(format!("{name}is {} elements", of.len())));
                    };
                    positions.insert(name.trim().to_string(), element);
                }
                continue;
            }
            let Some((text, of)) = line.split_once(';') else {
                return Err(bad("no `;`".to_string()));
            };
            let (after, text) = text.split_once('|').unwrap_or(("", text));
            let text = characters(text).map_err(bad)?;
            let after = characters(after).map_err(bad)?;
            if let Some((name, _)) = comment.split_once(" first primary") {
                if text.starts_with('\u{fdd1}') {
                    match elements(of, None).map_err(bad)?[..] {
                        [element] => starts.push((primary(element), name.trim().to_string())),
                        _ => return Err(bad(format!("the start of {name} is no element"))),
                    }
                }
            }
            lines.push((text, after, of));
        }
        root.han.sort();
        if let Some(name) = POSITIONS.iter().find(|x| !positions.contains_key(**x)) {
            return Err(format!("FractionalUCA has no {name}"));
        }
        root.groups = groups(&names, starts)?;
        root.groups_end = primary(positions["last implicit"]);

        let mut mappings: BTreeMap<char, Mappings> = BTreeMap::new();
        // The texts that only name weights are not the root's, and rules are
        // about their weights too.
        let mut all = Vec::new();
        for (text, after, of) in lines {
            let elements = elements(of, Some(&root));
            let elements = elements.map_err(|why| format!("FractionalUCA {text:?}: {why}"))?;
            all.extend(&elements);
            let mut chars = text.chars();
            let first = chars.next().ok_or("FractionalUCA maps no text")?;
            if matches!(first, '\u{fdd0}' | '\u{fdd1}') && chars.next().is_some() {
                continue;
            }
            let of = mappings.entry(first).or_default();
            of.insert((text, after), elements);
        }
        for (first, mappings) in &mappings {
            set(&mut root.table, *first, mappings);
        }
        Ok(Fractional {
            root,
            mappings,
            weights: Weights::new(all.iter()),
            positions,
        })
    }

    /// The element of one of [`POSITIONS`].
    pub fn position(&self, name: &str) -> Element {
        self.positions.get(name).copied().unwrap_or(0)
    }
}

/// The groups that can be put in another order. `names` has those that the
/// weights that start with a byte are of, and `starts` where each group starts.
fn groups(
    names: &HashMap<u8, Vec<String>>,
    starts: Vec<(u32, String)>,
) -> Result<Vec<Group>, String> {
    // The groups that start with each byte, in the order of the first.
    let mut by_byte: Vec<(u8, Vec<(u32, String)>)> = Vec::new();
    for (start, name) in starts {
        let byte = (start >> 24) as u8;
        match by_byte.iter_mut().find(|(of, _)| *of == byte) {
            Some((_, starts)) => starts.push((start, name)),
            None => by_byte.push((byte, vec![(start, name)])),
        }
    }
    let mut out: Vec<Group> = Vec::new();
    for (byte, mut starts) in by_byte {
        let names = names.get(&byte).map_or(&[][..], Vec::as_slice);
        let is_one = starts.first().map(|x| x.0) == starts.last().map(|x| x.0);
        if starts.len() != names.len() && is_one {
            // Hiragana and Katakana, which start at one weight, are one group.
            starts.truncate(1);
        }
        let count = starts.len();
        for (i, (start, name)) in starts.into_iter().enumerate() {
            let special = match name.as_str() {
                "SPACE" => Some("space"),
                "PUNCTUATION" => Some("punct"),
                "SYMBOL" => Some("symbol"),
                "CURRENCY" => Some("currency"),
                "DIGIT" => Some("digit"),
                _ => None,
            };
            if let Some(name) = special {
                let names = vec![name.to_string()];
                out.push(Group { start, names });
                continue;
            }
            let names = match names {
                _ if names.len() == count => &names[i..=i],
                _ if count == 1 || name == "HAN" => names,
                _ => {
                    return Err(format!(
                        "byte {byte:02X} is of {names:?} and {count} scripts"
                    ))
                }
            };
            // So are the two scripts of Meroitic.
            match out.last_mut().filter(|last| last.start == start) {
                Some(last) => last.names.extend_from_slice(names),
                None => out.push(Group {
                    start,
                    names: names.to_vec(),
                }),
            }
        }
    }
    out.sort_by_key(|group| group.start);
    Ok(out)
}

fn hex(text: &str) -> Result<u32, String> {
    u32::from_str_radix(text, 16).map_err(|_| format!("{text:?} is no hexadecimal number"))
}

fn characters(text: &str) -> Result<String, String> {
    let of = |point| {
        let point = hex(point)?;
        char::from_u32(point).ok_or_else(|| format!("{point:04X} is no character"))
    };
    text.split_whitespace().map(of).collect()
}

/// A weight of at most `size` bytes, written as its bytes from the highest on.
fn weight(text: &str, size: usize) -> Result<u32, String> {
    let bytes: Vec<&str> = text.split_whitespace().collect();
    if bytes.len() > size {
        return Err(format!("the weight {text:?} is longer than {size} bytes"));
    }
    let mut out = 0;
    for i in 0..size {
        let byte = hex(bytes.get(i).unwrap_or(&"0"))?;
        if byte > 0xff {
            return Err(format!("bad weight {text:?}"));
        }
        out = out << 8 | byte;
    }
    Ok(out)
}

/// The elements of `[p, s, t][p, s, t]`. `[U+4E00]` is the one that the root
/// gives a code point it has no mapping of, `[U+4E00, t]` that one with
/// another tertiary weight, and `[U+4E00, s, t]` with another secondary one too.
fn elements(text: &str, root: Option<&Root>) -> Result<Vec<Element>, String> {
    let bad = || format!("bad elements {text:?}");
    let mut out = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let of = rest.strip_prefix('[').and_then(|x| x.split_once(']'));
        let (of, after) = of.ok_or_else(bad)?;
        rest = after.trim();
        let fields: Vec<&str> = of.split(',').map(str::trim).collect();
        out.push(match (fields[0].strip_prefix("U+"), &fields[1..]) {
            (Some(point), others) => {
                let root = root.ok_or_else(bad)?;
                let of = root.implicit(char::from_u32(hex(point)?).ok_or_else(bad)?);
                let (s, t) = match others {
                    [] => (secondary(of), tertiary(of)),
                    [t] => (secondary(of), weight(t, 2)?),
                    [s, t] => (weight(s, 2)?, weight(t, 2)?),
                    _ => return Err(bad()),
                };
                made(primary(of), s, t)
            }
            (None, [s, t]) => made(weight(fields[0], 4)?, weight(s, 2)?, weight(t, 2)?),
            _ => return Err(bad()),
        });
    }
    Ok(out)
}
