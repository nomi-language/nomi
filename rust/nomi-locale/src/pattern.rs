//! CLDR's number patterns (UTS #35 Part 3, "Number Patterns"): `#,##0.###`,
//! `#,##,##0%`, `¤#,##0.00;(¤#,##0.00)`.

/// What a number is written with: its affixes and the sizes of its groups.
#[derive(Clone, Debug)]
pub(crate) struct Pattern {
    pub positive: Affixes,
    pub negative: Affixes,
    /// The size of the group before the decimal point, 0 for no groups, and
    /// of the groups above it.
    pub primary: usize,
    pub secondary: usize,
    /// The fewest digits before the decimal point.
    pub min_integer: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Affixes {
    pub prefix: Vec<Part>,
    pub suffix: Vec<Part>,
}

/// A part of an affix: a symbol the locale or the caller gives, or text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Part {
    Percent,
    Minus,
    Plus,
    Currency,
    Text(String),
}

impl Pattern {
    /// Reads a pattern, or `otherwise` when the text is none. The bundle's
    /// writer reads every pattern it writes, so only a record that is missing
    /// is none.
    pub fn read(text: &str, otherwise: &str) -> Pattern {
        let read = Pattern::parse(text).or_else(|| Pattern::parse(otherwise));
        read.unwrap_or(Pattern {
            positive: Affixes::default(),
            negative: Affixes::default(),
            primary: 0,
            secondary: 0,
            min_integer: 1,
        })
    }

    fn parse(text: &str) -> Option<Pattern> {
        let (positive, digits, rest) = half(text)?;
        let negative = match rest {
            Some(rest) => half(rest)?.0,
            None => Affixes {
                prefix: [&[Part::Minus], &positive.prefix[..]].concat(),
                suffix: positive.suffix.clone(),
            },
        };
        let whole = digits.split('.').next().unwrap_or("");
        let mut groups = whole.rsplit(',').map(str::len);
        let (last, above) = (groups.next().unwrap_or(0), groups.next());
        Some(Pattern {
            positive,
            negative,
            primary: above.map_or(0, |_| last),
            // The first group is written short: `#,##0` is groups of three.
            secondary: match (above, groups.next()) {
                (Some(size), Some(_)) => size,
                (Some(_), None) => last,
                _ => 0,
            },
            min_integer: whole.matches('0').count(),
        })
    }
}

/// Reads one half of a pattern: its affixes, its digits, and the other half
/// when there is one.
fn half(text: &str) -> Option<(Affixes, &str, Option<&str>)> {
    let (prefix, rest) = affix(text)?;
    let end = rest.find(|c| !is_digit(c)).unwrap_or(rest.len());
    let (digits, rest) = rest.split_at(end);
    let (suffix, rest) = affix(rest)?;
    let rest = match rest.chars().next() {
        None => None,
        Some(';') => Some(&rest[1..]),
        Some(_) => return None,
    };
    (!digits.is_empty()).then_some((Affixes { prefix, suffix }, digits, rest))
}

fn is_digit(c: char) -> bool {
    matches!(c, '#' | '0' | ',' | '.')
}

/// Reads an affix up to the digits or the `;` after it. Text in quotes is
/// literal, and two quotes are one.
fn affix(text: &str) -> Option<(Vec<Part>, &str)> {
    let mut parts: Vec<Part> = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let (part, after) = match c {
            _ if is_digit(c) => break,
            ';' => break,
            '\'' => match after.split_once('\'')? {
                ("", after) => (Part::Text("'".to_string()), after),
                (quoted, after) => (Part::Text(quoted.to_string()), after),
            },
            '%' => (Part::Percent, after),
            '-' => (Part::Minus, after),
            '+' => (Part::Plus, after),
            '¤' => (Part::Currency, after.trim_start_matches('¤')),
            '‰' | '@' | 'E' | '*' => return None,
            _ => (Part::Text(c.to_string()), after),
        };
        match (parts.last_mut(), part) {
            (Some(Part::Text(last)), Part::Text(text)) => last.push_str(&text),
            (_, part) => parts.push(part),
        }
        rest = after;
    }
    Some((parts, rest))
}
