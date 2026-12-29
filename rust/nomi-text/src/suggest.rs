//! The name a misspelled one most likely meant (internal/suggest).
//!
//! A name is close enough when its edit distance, with two letters swapped as
//! one edit, is at most a third of the length of what was written, and at
//! least 1. One that differs in case only is the closest. Two that are as
//! close are no suggestion.

/// The one of `among` that `name` is close to.
pub fn closest<'n>(name: &str, among: impl IntoIterator<Item = &'n str>) -> Option<&'n str> {
    let limit = (name.chars().count() / 3).max(1);
    let lower = name.to_lowercase();
    let mut best = None;
    let mut tied = false;
    let mut seen = Vec::new();
    for x in among {
        if name.is_empty() || x == name || !is_suggestable(x) || seen.contains(&x) {
            continue;
        }
        seen.push(x);
        let folded = distance(&lower, &x.to_lowercase());
        let far = if folded == 0 { 0 } else { distance(name, x) };
        if far > limit {
            continue;
        }
        let rank = (far, folded);
        match best {
            Some((least, _)) if rank > least => {}
            Some((least, _)) if rank == least => tied = true,
            _ => (best, tied) = (Some((rank, x)), false),
        }
    }
    best.filter(|_| !tied).map(|x| x.1)
}

/// Whether a person could have meant `name`, which no part of the toolchain
/// made.
fn is_suggestable(name: &str) -> bool {
    let plain = |x: char| matches!(x, '_' | '.' | ':') || x.is_alphanumeric();
    !name.is_empty() && !name.starts_with('_') && name.chars().all(plain)
}

/// How many edits make `b` of `a`: a letter more, less or another, or two next
/// to each other swapped.
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut older = vec![0; b.len() + 1];
    let mut old: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (old[j] + 1).min(row[j - 1] + 1).min(old[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(older[j - 2] + 1);
            }
        }
        (older, old) = (old, row);
    }
    old[b.len()]
}
