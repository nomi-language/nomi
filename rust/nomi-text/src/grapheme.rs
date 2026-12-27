//! Grapheme clusters (rt/grapheme.go): what `String.length`, `slice`,
//! `reverse` and `graphemes` count, cut and walk by.
//!
//! The boundary rule is that of github.com/rivo/uniseg, which the Go runtime
//! uses: UAX #29 of Unicode 15.0, ported from its state machine
//! (graphemerules.go) with the properties of its table. Unicode 15.1 added a
//! rule (GB9c) that keeps an Indic conjunct in one cluster. uniseg has no
//! such rule, so `क्ष` is two clusters here.

use std::ops::Range;

use crate::tables;
use crate::utf8;

/// A code point's grapheme cluster property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Prop {
    /// No property, which is also how a rule names any property.
    Any,
    Prepend,
    Cr,
    Lf,
    Control,
    Extend,
    RegionalIndicator,
    SpacingMark,
    L,
    V,
    T,
    Lv,
    Lvt,
    Zwj,
    ExtendedPictographic,
}

/// What the segmenter remembers of the code points it has read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Nothing, which is also how a rule names any state.
    Any,
    Cr,
    ControlLf,
    L,
    LvV,
    LvtT,
    Prepend,
    ExtendedPictographic,
    ExtendedPictographicZwj,
    RiOdd,
    RiEven,
}

fn prop(c: char) -> Prop {
    if (' '..='~').contains(&c) {
        return Prop::Any;
    }
    let c = u32::from(c);
    let at = tables::GRAPHEME.partition_point(|&(_, last, _)| last < c);
    match tables::GRAPHEME.get(at) {
        Some(&(first, _, prop)) if first <= c => prop,
        _ => Prop::Any,
    }
}

/// The rule for exactly this state and property: the state after it, whether
/// a cluster ends before the code point, and the rule's number, by which
/// `transition` ranks two that both apply (`grTransitions`).
fn rule(state: State, prop: Prop) -> Option<(State, bool, u16)> {
    use Prop as P;
    use State as S;
    Some(match (state, prop) {
        // GB5
        (S::Any, P::Cr) => (S::Cr, true, 50),
        (S::Any, P::Lf | P::Control) => (S::ControlLf, true, 50),
        // GB4
        (S::Cr | S::ControlLf, P::Any) => (S::Any, true, 40),
        // GB3
        (S::Cr, P::Lf) => (S::ControlLf, false, 30),
        // GB6
        (S::Any, P::L) => (S::L, true, 9990),
        (S::L, P::L) => (S::L, false, 60),
        (S::L, P::V | P::Lv) => (S::LvV, false, 60),
        (S::L, P::Lvt) => (S::LvtT, false, 60),
        // GB7
        (S::Any, P::Lv | P::V) => (S::LvV, true, 9990),
        (S::LvV, P::V) => (S::LvV, false, 70),
        (S::LvV, P::T) => (S::LvtT, false, 70),
        // GB8
        (S::Any, P::Lvt | P::T) => (S::LvtT, true, 9990),
        (S::LvtT, P::T) => (S::LvtT, false, 80),
        // GB9
        (S::Any, P::Extend | P::Zwj) => (S::Any, false, 90),
        // GB9a
        (S::Any, P::SpacingMark) => (S::Any, false, 91),
        // GB9b
        (S::Any, P::Prepend) => (S::Prepend, true, 9990),
        (S::Prepend, P::Any) => (S::Any, false, 92),
        // GB11
        (S::Any, P::ExtendedPictographic) => (S::ExtendedPictographic, true, 9990),
        (S::ExtendedPictographic, P::Extend) => (S::ExtendedPictographic, false, 110),
        (S::ExtendedPictographic, P::Zwj) => (S::ExtendedPictographicZwj, false, 110),
        (S::ExtendedPictographicZwj, P::ExtendedPictographic) => {
            (S::ExtendedPictographic, false, 110)
        }
        // GB12 and GB13
        (S::Any, P::RegionalIndicator) => (S::RiOdd, true, 9990),
        (S::RiOdd, P::RegionalIndicator) => (S::RiEven, false, 120),
        (S::RiEven, P::RegionalIndicator) => (S::RiOdd, true, 120),
        _ => return None,
    })
}

/// The state after `c`, and whether a cluster ends before it. With no rule
/// for the state and property together, the property's rule gives the state,
/// and of the state's rule and the property's the one with the lower number
/// decides the boundary.
fn transition(state: State, c: char) -> (State, bool) {
    let prop = prop(c);
    if let Some((next, boundary, _)) = rule(state, prop) {
        return (next, boundary);
    }
    match (rule(state, Prop::Any), rule(State::Any, prop)) {
        (Some(by_state), Some(by_prop)) => {
            let first = if by_state.2 < by_prop.2 {
                by_state
            } else {
                by_prop
            };
            (by_prop.0, first.1)
        }
        (Some(only), None) | (None, Some(only)) => (only.0, only.1),
        (None, None) => (State::Any, true),
    }
}

#[cfg(test)]
thread_local! {
    /// The clusters `step` has read on this thread, for the test that counts
    /// them.
    static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The length in bytes of the first cluster of `s`, and the state after the
/// first code point of the next one, or `None` at the end of `s`. `state` is
/// what the step before it returned, and `None` at the start of a string.
/// Every walk over clusters goes through here.
fn step(s: &[u8], state: Option<State>) -> (usize, Option<State>) {
    #[cfg(test)]
    STEPS.set(STEPS.get() + 1);
    let (c, mut len) = utf8::decode(s);
    let mut state = state.unwrap_or_else(|| transition(State::Any, c).0);
    while len < s.len() {
        let (c, width) = utf8::decode(&s[len..]);
        let (next, boundary) = transition(state, c);
        if boundary {
            return (len, Some(next));
        }
        state = next;
        len += width;
    }
    (len, None)
}

/// The grapheme clusters of a string in order (`EachGraphemeCluster`).
#[derive(Clone, Debug)]
pub struct Graphemes<'a> {
    rest: &'a [u8],
    state: Option<State>,
}

impl<'a> Iterator for Graphemes<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        if self.rest.is_empty() {
            return None;
        }
        let (len, state) = step(self.rest, self.state);
        let (cluster, rest) = self.rest.split_at(len);
        *self = Graphemes { rest, state };
        Some(cluster)
    }
}

/// `String.graphemes`.
pub fn graphemes(s: &[u8]) -> Graphemes<'_> {
    Graphemes {
        rest: s,
        state: None,
    }
}

/// `String.length`: the number of clusters in `s`.
pub fn length(s: &[u8]) -> usize {
    if byte_indexed(s) {
        s.len()
    } else {
        graphemes(s).count()
    }
}

/// `String.reverse`: the clusters of `s` in the opposite order.
pub fn reverse(s: &[u8]) -> Vec<u8> {
    let mut out = vec![0; s.len()];
    let mut end = s.len();
    for cluster in graphemes(s) {
        let start = end - cluster.len();
        out[start..end].copy_from_slice(cluster);
        end = start;
    }
    out
}

/// `String.slice`: the clusters of `s` from `start` up to `end`. A bound
/// outside the string is clamped to it, and an empty or inverted range is
/// "". The caller saturates an `Int` bound past `i64`. A string sliced more
/// than once is cheaper through one [`Index`].
pub fn slice(s: &[u8], start: i64, end: i64) -> &[u8] {
    &s[Index::new(s).range(s, start, end)]
}

/// Whether every byte of `s` is a cluster: `s` is ASCII with no "\r", which
/// a "\n" after it would join.
fn byte_indexed(s: &[u8]) -> bool {
    s.iter().all(|&b| b.is_ascii() && b != b'\r')
}

/// How many clusters lie between two marks of an [`Index`].
const MARK_EVERY: usize = 32;

/// Where the clusters of one string are: their count, and the byte offset
/// and segmenter state of each `MARK_EVERY`-th one, so that finding a cluster
/// by its number costs a bounded number of steps whatever the number.
///
/// The Go runtime keeps the indexes of the last strings of 256 bytes or more
/// that were asked for in a table keyed by address. Here the owner of the
/// string keeps its index.
#[derive(Clone, Debug)]
pub struct Index {
    count: usize,
    /// `marks[k]` is cluster `k * MARK_EVERY`. None when every byte of the
    /// string is a cluster.
    marks: Option<Vec<Mark>>,
}

#[derive(Clone, Copy, Debug)]
struct Mark {
    offset: usize,
    state: Option<State>,
}

impl Index {
    pub fn new(s: &[u8]) -> Index {
        if byte_indexed(s) {
            return Index {
                count: s.len(),
                marks: None,
            };
        }
        let mut marks = Vec::new();
        let mut at = Mark {
            offset: 0,
            state: None,
        };
        let mut count = 0;
        while at.offset < s.len() {
            if count % MARK_EVERY == 0 {
                marks.push(at);
            }
            at = walk(s, at, 1);
            count += 1;
        }
        Index {
            count,
            marks: Some(marks),
        }
    }

    /// The number of clusters in the string.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Where in `s` the clusters from `start` up to `end` are, both clamped
    /// as [`slice`] says. `s` is the string the index was made of.
    pub fn range(&self, s: &[u8], start: i64, end: i64) -> Range<usize> {
        let clamp = |bound: i64| usize::try_from(bound.max(0)).unwrap_or(usize::MAX);
        let (start, end) = (clamp(start), clamp(end).min(self.count));
        if start >= end {
            return 0..0;
        }
        let from = self.seek(s, start);
        let to = if end - start <= MARK_EVERY && self.marks.is_some() {
            walk(s, from, end - start)
        } else {
            self.seek(s, end)
        };
        from.offset..to.offset
    }

    /// Where cluster `n` starts, `n` at most the count.
    fn seek(&self, s: &[u8], n: usize) -> Mark {
        let end = |offset| Mark {
            offset,
            state: None,
        };
        match &self.marks {
            None => end(n),
            Some(_) if n >= self.count => end(s.len()),
            Some(marks) => walk(s, marks[n / MARK_EVERY], n % MARK_EVERY),
        }
    }
}

/// Where the cluster `n` after the one at `at` starts, or the end of `s`.
fn walk(s: &[u8], mut at: Mark, n: usize) -> Mark {
    for _ in 0..n {
        if at.offset >= s.len() {
            break;
        }
        let (len, state) = step(&s[at.offset..], at.state);
        at = Mark {
            offset: at.offset + len,
            state,
        };
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The samples of rt/grapheme_test.go: strings whose clusters are not
    /// their bytes or code points, short and long, with boundaries on and
    /// across the index's marks.
    fn samples() -> Vec<(String, Vec<u8>)> {
        // A mark inside an odd run of regional indicators needs the state:
        // their pairing is counted from the start of the run.
        let flags = "\u{1F1EB}".repeat(77) + "x";
        let base = [
            ("ascii", "hello, world"),
            ("crlf", "a\r\nb\r\n\r\nc\rd\n"),
            ("combining", "he\u{301}llo\u{301} n\u{303}"),
            (
                "zwj",
                "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b\u{1F469}\u{200D}\u{1F4BB}",
            ),
            ("flags", &flags),
            (
                "mixed",
                "ab\r\nc\u{301}\u{1F1EF}\u{1F1F5}d\u{1F44D}\u{1F3FD}e",
            ),
        ];
        let mut out = vec![("empty".to_string(), Vec::new())];
        for (name, s) in base {
            out.push((name.to_string(), s.into()));
            let times = 768usize.div_ceil(s.len()).max(2);
            out.push((format!("{name}-long"), s.repeat(times).into()));
        }
        out
    }

    #[test]
    fn slice_matches_the_whole_split() {
        for (name, s) in samples() {
            let clusters: Vec<&[u8]> = graphemes(&s).collect();
            let n = clusters.len() as i64;
            let index = Index::new(&s);
            assert_eq!(length(&s), clusters.len(), "{name}");
            assert_eq!(index.count(), clusters.len(), "{name}");
            assert_eq!(clusters.concat(), s, "{name}");
            for lo in -2..=n + 2 {
                for hi in lo - 1..=n + 2 {
                    let (from, to) = (lo.clamp(0, n), hi.clamp(0, n));
                    let want = if from < to {
                        clusters[from as usize..to as usize].concat()
                    } else {
                        Vec::new()
                    };
                    assert_eq!(s[index.range(&s, lo, hi)], want, "{name} {lo} {hi}");
                }
            }
        }
    }

    #[test]
    fn slice_clamps_the_largest_bounds() {
        for (name, s) in samples() {
            assert_eq!(slice(&s, i64::MIN, i64::MAX), s, "{name}");
            let first = graphemes(&s).next().unwrap_or_default();
            assert_eq!(slice(&s, i64::MIN, 1), first, "{name}");
            assert_eq!(slice(&s, 1, i64::MAX), &s[first.len()..], "{name}");
        }
    }

    #[test]
    fn reverse_keeps_clusters_whole() {
        for (name, s) in samples() {
            let mut clusters: Vec<&[u8]> = graphemes(&s).collect();
            clusters.reverse();
            assert_eq!(reverse(&s), clusters.concat(), "{name}");
        }
    }

    /// Reading a string a cluster at a time through one index takes a number
    /// of steps linear in its clusters.
    #[test]
    fn a_scan_through_one_index_is_linear() {
        const N: usize = 20_000;
        for unit in ["a", "\r\n", "e\u{301}", "\u{1F468}\u{200D}\u{1F469}"] {
            let s = unit.repeat(N).into_bytes();
            STEPS.set(0);
            let index = Index::new(&s);
            assert_eq!(index.count(), N);
            for i in 0..N as i64 {
                assert_eq!(s[index.range(&s, i, i + 1)], *unit.as_bytes());
            }
            let steps = STEPS.get();
            assert!(steps <= N + N * MARK_EVERY, "{unit:?}: {steps} steps");
        }
    }

    /// uniseg's Unicode 15.0 rules end a cluster after a virama.
    #[test]
    fn an_indic_conjunct_is_two_clusters() {
        assert_eq!(length("क्ष".as_bytes()), 2);
        assert_eq!(length("क्\u{200D}ष".as_bytes()), 2);
    }
}
