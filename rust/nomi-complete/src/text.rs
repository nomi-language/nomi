//! What the text around the cursor says on its own, before any parse.

use nomi_syntax::keyword::takes_question_mark;
use nomi_syntax::token::Pos;

/// The starts of a text's lines, which turn a place into an offset and back.
pub(crate) struct Offsets(Vec<usize>);

impl Offsets {
    pub fn new(text: &str) -> Offsets {
        let breaks = text.bytes().enumerate().filter(|x| x.1 == b'\n');
        Offsets(std::iter::once(0).chain(breaks.map(|x| x.0 + 1)).collect())
    }

    /// The offset of `pos`, or nothing past the last line.
    pub fn of(&self, pos: Pos) -> Option<usize> {
        let line = self.0.get((pos.line as usize).checked_sub(1)?)?;
        Some(line + (pos.col as usize).saturating_sub(1))
    }

    pub fn pos(&self, offset: usize) -> Pos {
        let line = self.0.partition_point(|&x| x <= offset).max(1);
        Pos::new(line as u32, (offset - self.0[line - 1] + 1) as u32)
    }

    /// Where the line of `offset` starts.
    pub fn line_start(&self, offset: usize) -> usize {
        self.0[self.0.partition_point(|&x| x <= offset).max(1) - 1]
    }

    /// Where the line after the one of `offset` starts.
    pub fn next_line(&self, offset: usize) -> Option<usize> {
        self.0
            .get(self.0.partition_point(|&x| x <= offset).max(1))
            .copied()
    }
}

pub(crate) fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The start of the word that ends at `end`.
pub(crate) fn word_start(text: &[u8], end: usize) -> usize {
    let word = text[..end].iter().rev().take_while(|x| is_word(**x));
    end - word.count()
}

/// The end of a name written from `start` to `end`: past the `?` that ends
/// the name of a predicate.
fn name_end(text: &str, start: usize, end: usize) -> usize {
    let asks = text.as_bytes().get(end) == Some(&b'?');
    let word = text.get(start..end).unwrap_or("");
    end + usize::from(asks && !word.is_empty() && takes_question_mark(word))
}

/// The name around `at`: from its start to the cursor is what was typed, and
/// an accepted item replaces the rest too.
pub(crate) fn word_bounds(text: &str, at: usize) -> (usize, usize) {
    let bytes = text.as_bytes();
    if at > 0 && bytes[at - 1] == b'?' {
        let start = word_start(bytes, at - 1);
        if name_end(text, start, at - 1) == at {
            return (start, at);
        }
    }
    let start = word_start(bytes, at);
    let end = at + bytes[at..].iter().take_while(|x| is_word(**x)).count();
    (start, name_end(text, start, end))
}

fn before_blanks(text: &[u8], mut at: usize) -> usize {
    while at > 0 && matches!(text[at - 1], b' ' | b'\t') {
        at -= 1;
    }
    at
}

/// Whether a trigger character can lead to a completion, from the text alone,
/// so that the `>` of an arm's `->` and the `{` of a block cost nothing.
pub(crate) fn may_open(trigger: &str, text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    let last = |n: usize| at.checked_sub(n).map(|x| bytes[x]);
    match trigger {
        ">" => {
            if last(2) == Some(b'|') && last(1) == Some(b'>') {
                return true;
            }
            // The return type after a signature's `)`.
            if last(2) != Some(b'-') || last(1) != Some(b'>') {
                return false;
            }
            let mut before = at - 2;
            while before > 0 && bytes[before - 1] == b' ' {
                before -= 1;
            }
            before > 0 && bytes[before - 1] == b')' && !ends_lambda_header(bytes, at - 2)
        }
        "{" => at >= 2 && last(1) == Some(b'{') && may_open_literal(bytes, at - 1),
        "," => last(1) == Some(b','),
        // The `}` that an editor typed to close the user's `{`.
        "}" => {
            at >= 2
                && last(1) == Some(b'{')
                && bytes.get(at) == Some(&b'}')
                && may_open_literal(bytes, at - 1)
        }
        "\"" | "`" => at >= 2 && last(1) == Some(trigger.as_bytes()[0]) && is_word(bytes[at - 2]),
        ":" => at >= 2 && last(1) == Some(b':') && is_word(bytes[at - 2]),
        // A message catalog's.
        "$" | "[" => false,
        _ => true,
    }
}

/// Whether the `{` at `brace` can open a struct literal: against the name of
/// a type, or without a name where a value starts.
pub(crate) fn may_open_literal(text: &[u8], brace: usize) -> bool {
    let mut at = brace;
    while at > 0 && (is_word(text[at - 1]) || text[at - 1] == b'.') {
        at -= 1;
    }
    if at < brace {
        if at >= 1 && matches!(text[at - 1], b'#' | b'%') {
            return false;
        }
        let last = text[at..brace].rsplit(|x| *x == b'.').next();
        return last.is_some_and(|x| x.first().is_some_and(u8::is_ascii_uppercase));
    }
    let at = before_blanks(text, at);
    if at == 0 {
        return true;
    }
    match text[at - 1] {
        b'\n' | b'=' | b'(' | b'[' | b',' | b':' | b'{' => return true,
        b'>' if at < 2 => return false,
        b'>' => {
            return match text[at - 2] {
                b'=' => true,
                // The body of an arm or a lambda. After a signature's `)` it
                // is the return type.
                b'-' => {
                    let mut before = at - 2;
                    while before > 0 && text[before - 1] == b' ' {
                        before -= 1;
                    }
                    before == 0 || text[before - 1] != b')' || ends_lambda_header(text, at - 2)
                }
                _ => false,
            };
        }
        _ => {}
    }
    matches!(
        &text[word_start(text, at)..at],
        b"return" | b"break" | b"dbg"
    )
}

/// Whether the `->` at `arrow` ends the parameters of a lambda.
fn ends_lambda_header(text: &[u8], arrow: usize) -> bool {
    let mut at = arrow;
    while at >= 2 && text[at - 1] != b'\n' {
        at -= 1;
        let pair = &text[at - 1..=at];
        if pair == b"->" {
            return false;
        }
        let alone =
            !text.get(at + 1).is_some_and(|x| is_word(*x)) && (at < 2 || !is_word(text[at - 2]));
        if pair == b"fn" && alone {
            return !declares_function(&text[at + 1..arrow]);
        }
    }
    false
}

/// Whether what follows a `fn` starts as a declaration does.
fn declares_function(rest: &[u8]) -> bool {
    let blanks = rest.iter().take_while(|x| matches!(x, b' ' | b'\t'));
    let rest = &rest[blanks.count()..];
    if !rest
        .first()
        .is_some_and(|x| x.is_ascii_lowercase() || *x == b'_')
    {
        return false;
    }
    let name = rest.iter().take_while(|x| is_word(**x)).count();
    matches!(rest.get(name), Some(b'(' | b'<'))
}

/// Whether the word at `start` begins a field of a struct literal or of a
/// struct pattern: it follows a `,` in one, or its `{`.
pub(crate) fn may_start_field(text: &[u8], start: usize) -> bool {
    let blank = |x: &&u8| matches!(x, b' ' | b'\t' | b'\n' | b'\r');
    let at = start - text[..start].iter().rev().take_while(blank).count();
    match at.checked_sub(1).map(|x| text[x]) {
        Some(b'{') => may_open_literal(text, at - 1),
        Some(b',') => {
            let mut depth = 0;
            for i in (0..at - 1).rev() {
                match text[i] {
                    b')' | b']' | b'}' => depth += 1,
                    b'(' | b'[' if depth == 0 => return false,
                    b'{' if depth == 0 => return may_open_literal(text, i),
                    b'(' | b'[' | b'{' => depth -= 1,
                    _ => {}
                }
            }
            false
        }
        _ => false,
    }
}

/// Whether what stands before the word at `start` separates it from the
/// field before it.
pub(crate) fn starts_field(text: &[u8], start: usize) -> bool {
    let at = before_blanks(text, start);
    at == 0 || matches!(text[at - 1], b'{' | b',' | b'\n')
}

/// What closes the brackets that the line of `at` opens before it and leaves
/// open, the innermost first.
pub(crate) fn closers(text: &[u8], at: usize) -> String {
    let start = text[..at].iter().rposition(|x| *x == b'\n');
    let mut open = Vec::new();
    let mut quote = None;
    let mut line = text[start.map_or(0, |x| x + 1)..at].iter();
    while let Some(&byte) = line.next() {
        match byte {
            b'\\' if quote.is_some() => {
                line.next();
            }
            _ if quote == Some(byte) => quote = None,
            _ if quote.is_some() => {}
            b'"' | b'`' => quote = Some(byte),
            b'(' => open.push(')'),
            b'[' => open.push(']'),
            b'{' => open.push('}'),
            b')' | b']' | b'}' => {
                open.pop();
            }
            _ => {}
        }
    }
    open.iter().rev().collect()
}

/// The segments of a path that ends right before the word at `start`:
/// `admin` and `reports` in `admin::reports::da`.
pub(crate) fn path_before(text: &str, start: usize) -> Option<Vec<String>> {
    let bytes = text.as_bytes();
    let mut segments = Vec::new();
    let mut at = start;
    while at >= 2 && &bytes[at - 2..at] == b"::" {
        let word = word_start(bytes, at - 2);
        if word == at - 2 {
            return None;
        }
        segments.insert(0, text[word..at - 2].to_string());
        at = word;
    }
    if segments.is_empty() || at > 0 && (bytes[at - 1] == b'.' || is_word(bytes[at - 1])) {
        return None;
    }
    let line = &text[text[..at].rfind('\n').map_or(0, |x| x + 1)..at];
    (!line.trim().starts_with("import")).then_some(segments)
}

/// The blanks that the line of `at` starts with.
pub(crate) fn indent(text: &str, at: usize) -> &str {
    let line = &text[text[..at].rfind('\n').map_or(0, |x| x + 1)..];
    let blanks = line.bytes().take_while(|x| matches!(x, b' ' | b'\t'));
    &line[..blanks.count()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trigger_opens_only_where_it_can_lead_somewhere() {
        let opens = |trigger: &str, text: &str| {
            let at = text.find('^').expect("a cursor");
            may_open(trigger, &text.replace('^', ""), at)
        };
        for (trigger, text) in [
            (">", "xs |>^"),
            (">", "fn f() ->^"),
            ("{", "Point{^"),
            ("{", "p = {^"),
            ("{", "fn x -> {^"),
            ("}", "Point{^}"),
            (":", "game:^"),
            ("\"", "Date\"^"),
            (".", "x.^"),
        ] {
            assert!(opens(trigger, text), "{trigger} in {text}");
        }
        for (trigger, text) in [
            (">", "None ->^"),
            (">", "a >^"),
            ("{", "if ready {^"),
            ("{", "#{^"),
            ("{", "fn f() -> {^"),
            ("}", "x }^"),
            (":", "a ::^"),
            ("$", "$^"),
        ] {
            assert!(!opens(trigger, text), "{trigger} in {text}");
        }
    }

    #[test]
    fn a_word_holds_the_question_mark_that_ends_it() {
        assert_eq!(word_bounds("x.empty?", 8), (2, 8));
        assert_eq!(word_bounds("x.empty?", 4), (2, 8));
        assert_eq!(word_bounds("then?", 4), (0, 4));
        assert_eq!(word_bounds("a b", 2), (2, 3));
    }

    #[test]
    fn a_line_is_closed_from_the_inside_out() {
        assert_eq!(closers(b"f(\n  P{a: [(\"(\", ", 17), ")]}");
        assert_eq!(closers(b"f(x)", 4), "");
    }

    #[test]
    fn a_path_is_the_words_before_its_last_separator() {
        let path = |x: &str| path_before(x, x.len()).unwrap_or_default().join("/");
        assert_eq!(path("x = admin::reports::"), "admin/reports");
        assert_eq!(path("import admin::"), "");
        assert_eq!(path("a.admin::"), "");
    }
}
