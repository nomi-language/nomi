//! Which candidates fit what was typed, and in what order.

use std::cmp::Reverse;
use std::collections::HashSet;

use crate::request::{Candidate, Request};
use crate::{Item, ItemKind};

impl Request<'_> {
    /// The candidates that match what was typed, the best first: the type
    /// that a parameter's name names, then what has the type that the place
    /// expects, then what matches best, then what is declared nearest.
    pub(crate) fn items(&self, candidates: Vec<Candidate>) -> Vec<Item> {
        let mut seen = HashSet::new();
        let mut kept = Vec::new();
        for mut candidate in candidates {
            let key = (candidate.label.clone(), candidate.import.clone());
            if seen.contains(&key) {
                continue;
            }
            let of_label = quality(self.typed(), &candidate.label);
            let matched = match &candidate.filter {
                None => of_label,
                Some(filter) => {
                    let of_label = of_label.filter(|x| *x <= 2);
                    let of_filter = quality(self.typed(), filter);
                    match (of_label, of_filter) {
                        (Some(x), Some(y)) if y <= x => of_filter,
                        (None, _) => of_filter,
                        // The editor matches what is typed next with the
                        // label too.
                        _ => {
                            candidate.filter = None;
                            of_label
                        }
                    }
                }
            };
            let Some(matched) = matched else {
                continue;
            };
            seen.insert(key);
            let fits = self.expected.is_some_and(|want| {
                candidate.kind != ItemKind::Keyword
                    && self
                        .candidate_type(&candidate)
                        .is_some_and(|x| self.fits(x, want))
            });
            kept.push((fits, matched, candidate));
        }
        kept.sort_by(|a, b| {
            let key = |x: &(bool, u8, Candidate)| {
                let of = &x.2;
                (Reverse(of.first), Reverse(x.0), x.1, of.locality, of.order)
            };
            let path = |x: &(bool, u8, Candidate)| x.2.import.as_ref().map(|x| x.path.join("/"));
            key(a)
                .cmp(&key(b))
                .then_with(|| a.2.label.cmp(&b.2.label))
                .then_with(|| path(a).cmp(&path(b)))
        });
        kept.into_iter().map(|x| self.render(x.2)).collect()
    }
}

/// How well `name` matches `typed`: 0 when it is it, 1 when it starts with
/// it, 2 when it does but for the case, 3 at the starts of its words, and 4
/// when it has its letters in order.
fn quality(typed: &str, name: &str) -> Option<u8> {
    if typed.is_empty() {
        return Some(1);
    }
    if typed == name {
        return Some(0);
    }
    if name.starts_with(typed) {
        return Some(1);
    }
    let (lower_typed, lower) = (typed.to_lowercase(), name.to_lowercase());
    if lower.starts_with(&lower_typed) {
        return Some(2);
    }
    if at_words(lower_typed.as_bytes(), &words(name), true) {
        return Some(3);
    }
    let mut letters = lower.bytes();
    let in_order = lower_typed.bytes().all(|x| letters.any(|y| x == y));
    in_order.then_some(4)
}

/// Whether `typed` is a start of the first word and starts of later ones.
fn at_words(typed: &[u8], words: &[String], is_first: bool) -> bool {
    if typed.is_empty() {
        return true;
    }
    for (i, word) in words.iter().enumerate() {
        let same = word.bytes().zip(typed).take_while(|x| x.0 == *x.1).count();
        let rest = &words[i + 1..];
        if (1..=same).rev().any(|n| at_words(&typed[n..], rest, false)) {
            return true;
        }
        if is_first {
            return false;
        }
    }
    false
}

/// The words of a name, in lower case.
fn words(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = name.as_bytes();
    for i in 1..bytes.len() {
        if bytes[i] == b'_' {
            out.push(&name[start.min(i)..i]);
            start = i + 1;
        } else if bytes[i].is_ascii_uppercase() && bytes[i - 1].is_ascii_lowercase() {
            out.push(&name[start..i]);
            start = i;
        }
    }
    out.push(name.get(start..).unwrap_or("").trim_end_matches('?'));
    let words = out.into_iter().filter(|x| !x.is_empty());
    words.map(str::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_is_better_the_nearer_it_is_to_the_name() {
        for (typed, name, want) in [
            ("", "map", Some(1)),
            ("map", "map", Some(0)),
            ("ma", "map", Some(1)),
            ("MA", "map", Some(2)),
            ("ts", "to_string", Some(3)),
            ("tstr", "to_string", Some(3)),
            ("oA", "orApply", Some(3)),
            ("rng", "to_string", Some(4)),
            ("x", "map", None),
        ] {
            assert_eq!(quality(typed, name), want, "{typed} in {name}");
        }
    }
}
