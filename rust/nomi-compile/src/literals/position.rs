//! Where in a literal its check finds something wrong: a `LiteralError` names
//! one of the texts between the holes, and how many characters are before the
//! place (`checkedLiteralPos` in vmhost/checked_literals.go).

use nomi_build::body::{Literal, Part};
use nomi_build::input::Point;
use nomi_rt::Value;
use nomi_syntax::token::Pos;

/// The characters of a line, and the line.
struct Lines<'t>(Vec<&'t str>);

impl Lines<'_> {
    fn row(&self, line: usize) -> Vec<char> {
        let at = line.checked_sub(1).and_then(|x| self.0.get(x));
        at.map(|x| x.chars().collect()).unwrap_or_default()
    }
}

/// Whether a quote is at `at`, and so no tag.
pub fn starts_quoted(text: &str, at: Point) -> bool {
    let row = Lines(text.split('\n').collect()).row(at.line as usize);
    matches!(row.get(at.col as usize - 1), Some('"' | '`'))
}

/// The place that `error` names in the literal `of` of a file with this text,
/// or the literal's own when it names none.
pub fn of(text: &str, of: &Literal, is_tagged: bool, error: &Value) -> Pos {
    let own = super::pos(of.whole.start);
    let number = |name| {
        let found = error.as_record().and_then(|x| x.field_named(name));
        match found {
            Some(Value::Int(x)) => usize::try_from(x.saturated()).ok(),
            _ => None,
        }
    };
    let (Some(fragment), Some(offset)) = (number("fragment"), number("offset")) else {
        return own;
    };
    let mut texts = Vec::new();
    let mut holes = Vec::new();
    for part in &of.parts {
        match part {
            Part::Text(x) => texts.push(x),
            Part::Hole(x) => holes.push(x.pos),
        }
    }
    let Some(within) = texts.get(fragment) else {
        return own;
    };
    let lines = Lines(text.split('\n').collect());
    if offset >= within.chars().count() {
        if let Some(&hole) = holes.get(fragment) {
            return opening(&lines, hole).unwrap_or(super::pos(hole));
        }
    }
    if (fragment, offset) == (0, 0) {
        return own;
    }
    let tag = if is_tagged { super::tag(of) } else { "" };
    let quote = own.col as usize - 1 + tag.chars().count();
    let found = scan(&lines, (own.line as usize, quote), (fragment, offset));
    found.map_or(own, |(line, col)| Pos::new(line as u32, col as u32))
}

/// The `${` before the hole at `hole`.
fn opening(lines: &Lines<'_>, hole: Point) -> Option<Pos> {
    let row = lines.row(hole.line as usize);
    let last = (hole.col as usize).checked_sub(2)?;
    let last = last.min(row.len().checked_sub(2)?);
    let found = (0..=last)
        .rev()
        .find(|&i| row[i..].starts_with(&['$', '{']))?;
    Some(Pos::new(hole.line as u32, found as u32 + 1))
}

/// The line and column of what is `offset` characters into the text number
/// `fragment` of the string whose quote is at `quote`, a line and an index in
/// it. The text of a string in three quotes starts on the next line, and each
/// line of it after as much space as is before the closing quotes.
fn scan(
    lines: &Lines<'_>,
    quote: (usize, usize),
    (fragment, offset): (usize, usize),
) -> Option<(usize, usize)> {
    let row = lines.row(quote.0);
    let is_raw = *row.get(quote.1)? == '`';
    let triple = ['"'; 3];
    let is_triple = row[quote.1..].starts_with(&triple);
    let (mut line, mut col, mut indent) = (quote.0, quote.1 + 2, 0);
    if is_triple {
        let space = |x: &&str| x.len() - x.trim_start_matches([' ', '\t']).len();
        let mut after = lines.0.iter().skip(quote.0);
        let end = after.find(|x| x[space(x)..].starts_with("\"\"\""));
        indent = end.map_or(0, space);
        (line, col) = (quote.0 + 1, indent + 1);
    }
    let (mut text, mut count) = (0, 0);
    while line <= lines.0.len() {
        if (text, count) == (fragment, offset) {
            return Some((line, col));
        }
        let row = lines.row(line);
        let rest = row.get(col - 1..).unwrap_or_default();
        match rest {
            [] if is_triple => {
                (line, col) = (line + 1, indent + 1);
                count += 1;
            }
            [] => return None,
            ['`', ..] if is_raw => return None,
            ['"', ..] if !is_raw && !is_triple => return None,
            x if is_triple && x.starts_with(&triple) => return None,
            ['\\', 'u', '{', ..] if !is_raw => {
                let end = rest.iter().position(|&x| x == '}');
                col += end.unwrap_or(rest.len()) + 1;
                count += 1;
            }
            ['\\', ..] if !is_raw => {
                col += 2;
                count += 1;
            }
            ['$', '{', ..] if !is_raw => {
                (line, col) = after_hole(lines, (line, col))?;
                (text, count) = (text + 1, 0);
            }
            _ => {
                col += 1;
                count += 1;
            }
        }
    }
    None
}

/// What follows the hole that starts at `at`.
fn after_hole(lines: &Lines<'_>, (mut line, mut col): (usize, usize)) -> Option<(usize, usize)> {
    let mut depth = 0;
    while line <= lines.0.len() {
        for c in lines.row(line).into_iter().skip(col - 1) {
            col += 1;
            match c {
                '{' => depth += 1,
                '}' if depth == 1 => return Some((line, col)),
                '}' => depth -= 1,
                _ => {}
            }
        }
        (line, col) = (line + 1, 1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_in_a_string_is_one_in_its_file() {
        let at = |text: &str, fragment, offset| {
            let lines = Lines(text.split('\n').collect());
            scan(&lines, (1, 1), (fragment, offset))
        };
        assert_eq!(at("T\"abc\"", 0, 2), Some((1, 5)));
        assert_eq!(at("T\"a\\n\\u{41}c\"", 0, 3), Some((1, 12)));
        assert_eq!(at("T\"a${f({x})}bc\"", 1, 1), Some((1, 14)));
        assert_eq!(at("T`a\\b`", 0, 2), Some((1, 5)));
        assert_eq!(at("T\"\"\"\n  ab\n  cd\n  \"\"\"", 0, 4), Some((3, 4)));
        assert_eq!(at("T\"abc\"", 0, 9), None);
    }
}
