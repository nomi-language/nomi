//! Tables of ranges of code points. Each row is a range's first and last code
//! point and what the table says of them, and the rows are sorted.

/// The row that holds `c`: its first code point and what the table says of
/// it.
pub fn find_range<T: Copy>(table: &[(u32, u32, T)], c: char) -> Option<(u32, T)> {
    let c = u32::from(c);
    let at = table.partition_point(|&(_, last, _)| last < c);
    let &(first, _, found) = table.get(at)?;
    (first <= c).then_some((first, found))
}

/// What a table says of `c`.
pub fn class<T: Copy>(table: &[(u32, u32, T)], c: char) -> Option<T> {
    find_range(table, c).map(|(_, found)| found)
}
