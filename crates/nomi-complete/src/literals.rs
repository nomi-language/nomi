//! The text of a typed literal, such as `Date"2026-05-04"`: the examples that
//! the docs of its type give.

use nomi_check::arena::DeclId;
use nomi_check::known::Item;
use nomi_check::program::Means;
use nomi_syntax::lexer::lex;
use nomi_syntax::token::TokenKind as T;

use crate::request::{escaped, Request};
use crate::text::word_start;
use crate::{Indent, Item as Offered, ItemKind};

/// How many examples are offered.
const MOST: usize = 5;

/// The body of a typed literal that the cursor is in.
pub(crate) struct Body<'t> {
    pub tag: &'t str,
    start: usize,
    /// Its closing quote, or the cursor when its line has none.
    end: usize,
}

/// The literal around `at`, read from the start of its line, so that a quote
/// in a string or in a comment opens nothing.
pub(crate) fn body_at(text: &str, at: usize) -> Option<Body<'_>> {
    let start = text[..at].rfind('\n').map_or(0, |x| x + 1);
    let end = text[at..].find('\n').map_or(text.len(), |x| at + x);
    let line = &text[start..end];
    let bytes = line.as_bytes();
    let cursor = at - start;
    let blanks = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut i = match line[blanks..].starts_with("//!") {
        true => blanks + 3,
        false => 0,
    };
    while i < cursor {
        if bytes[i..].starts_with(b"//") {
            return None;
        }
        if !matches!(bytes[i], b'"' | b'`') {
            i += 1;
            continue;
        }
        let delimiter: &[u8] = match bytes[i] {
            b'`' => b"`",
            _ if bytes[i..].starts_with(b"\"\"\"") => b"\"\"\"",
            _ => b"\"",
        };
        let body = i + delimiter.len();
        let close = closing(bytes, body, delimiter);
        if let Some(close) = close.filter(|x| *x < cursor) {
            i = close + delimiter.len();
            continue;
        }
        let name = word_start(bytes, i);
        let tag = &line[name..i];
        let is_type = tag.starts_with(|x: char| x.is_ascii_uppercase());
        let is_member = name > 0 && bytes[name - 1] == b'.';
        if body > cursor || !is_type || is_member {
            return None;
        }
        // The text of a `${}` is code.
        let before = &line[body..cursor];
        let slot = before.rfind("${").filter(|_| delimiter != b"`");
        if slot.is_some_and(|x| !before[x..].contains('}')) {
            return None;
        }
        return Some(Body {
            tag,
            start: start + body,
            end: start + close.unwrap_or(cursor),
        });
    }
    None
}

fn closing(line: &[u8], from: usize, delimiter: &[u8]) -> Option<usize> {
    let mut at = from;
    while at < line.len() {
        if delimiter != b"`" && line[at] == b'\\' {
            at += 2;
            continue;
        }
        if line[at..].starts_with(delimiter) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// `body` with each run of letters and digits as a place of a snippet.
pub(crate) fn snippet(body: &str) -> String {
    let (mut out, mut rest, mut stop) = (String::new(), body, 0);
    while let Some(first) = rest.chars().next() {
        let run = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
        let len = if run > 0 { run } else { first.len_utf8() };
        let (part, after) = rest.split_at(len);
        if run > 0 {
            stop += 1;
            out.push_str(&format!("${{{stop}:{part}}}"));
        } else {
            out.push_str(&escaped(part));
        }
        rest = after;
    }
    out
}

impl Request<'_> {
    /// The examples for the literal that the cursor is in.
    pub fn in_literal(&self, body: &Body) -> Vec<Offered> {
        let Some(Means::Decl(decl)) = self.lookup(body.tag) else {
            return Vec::new();
        };
        let example = |x: String| Offered {
            kind: ItemKind::Value,
            detail: format!("example from {} docs", body.tag),
            doc: String::new(),
            filter: Some(x.clone()),
            text: match self.snippets {
                true => snippet(&x),
                false => x.clone(),
            },
            is_snippet: self.snippets,
            start: body.start,
            end: body.end,
            indent: Indent::Default,
            import: None,
            label: x,
        };
        self.examples(decl).into_iter().map(example).collect()
    }

    /// The bodies of the literals that the docs of the type `of` write, when a
    /// literal makes one: those above its declaration and in it, and those in
    /// its `impl Literal`.
    pub fn examples(&self, of: DeclId) -> Vec<String> {
        let program = self.program;
        let literal = program.known.get(Item::Literal);
        let blocks = literal.and_then(|x| program.answers.get(&(of, x)));
        let Some(blocks) = blocks else {
            return Vec::new();
        };
        let decl = &program.decls[of];
        let nodes = blocks.iter().filter_map(|x| {
            let block = &program.impls[*x];
            (block.file == decl.file).then_some(block.node)
        });
        let nodes: Vec<_> = nodes.chain(decl.node).collect();
        let source = &self.sources[decl.file];
        let lines: Vec<&str> = source.text.lines().map(str::trim).collect();
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        for node in source.tree.iter().filter(|x| nodes.contains(&x.head.id)) {
            let mut first = node.head.span.start.line.max(1) as usize - 1;
            let is_type = Some(node.head.id) == decl.node;
            while is_type && first > 0 && lines[first - 1].starts_with("//") {
                first -= 1;
            }
            ranges.push((first, (node.head.span.end.line as usize).min(lines.len())));
        }
        ranges.sort_unstable();
        let mut out: Vec<String> = Vec::new();
        let tag = self.name_of(of);
        for line in ranges.iter().flat_map(|x| &lines[x.0..x.1.max(x.0)]) {
            let found = if let Some(code) = line.strip_prefix("//!") {
                bodies(code, tag)
            } else if let Some(prose) = line.strip_prefix("///") {
                let spans = code_spans(prose).into_iter();
                spans.flat_map(|x| bodies(x, tag)).collect()
            } else {
                continue;
            };
            for body in found {
                let is_none = matches!(&*body, "" | "..." | "…");
                if !is_none && !out.contains(&body) {
                    out.push(body);
                }
            }
        }
        out.truncate(MOST);
        out
    }
}

/// The bodies of the literals with `tag` in `code` that have no slot.
fn bodies(code: &str, tag: &str) -> Vec<String> {
    let tokens = lex(code.as_bytes());
    let is_it = |x: &&nomi_syntax::token::Token| {
        let is_whole = matches!(
            x.kind,
            T::TaggedStringLit | T::RawTaggedStringLit | T::TaggedTripleStringLit
        );
        is_whole && x.tag() == tag
    };
    let found = tokens.iter().filter(is_it);
    found.map(|x| x.text.to_string()).collect()
}

/// What is between the backquotes in a line of Markdown.
fn code_spans(line: &str) -> Vec<&str> {
    let bytes = line.as_bytes();
    let run = |at: usize| bytes[at..].iter().take_while(|x| **x == b'`').count();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        let open = run(i);
        if open == 0 {
            i += 1;
            continue;
        }
        let start = i + open;
        let mut at = start;
        let end = loop {
            if at >= bytes.len() {
                return out;
            }
            match run(at) {
                0 => at += 1,
                n if n == open => break at,
                n => at += n,
            }
        };
        out.push(&line[start..end]);
        i = end + open;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(source: &str) -> Option<(String, String)> {
        let at = source.find('^').expect("a cursor");
        let text = source.replace('^', "");
        let body = body_at(&text, at)?;
        Some((body.tag.to_string(), text[body.start..body.end].to_string()))
    }

    #[test]
    fn a_cursor_is_in_a_literal_from_its_first_quote_to_its_last() {
        let of = |tag: &str, body: &str| Some((tag.to_string(), body.to_string()));
        assert_eq!(tag("d = Date\"20^26\""), of("Date", "2026"));
        assert_eq!(tag("d = Date\"20^"), of("Date", "20"));
        assert_eq!(tag("d = Regex`a\"^b`"), of("Regex", "a\"b"));
        assert_eq!(tag("d = \"Date\"^"), None);
        assert_eq!(tag("// Date\"^\""), None);
        assert_eq!(tag("d = Html\"${na^}\""), None);
    }

    #[test]
    fn a_snippet_has_a_place_for_each_word() {
        assert_eq!(snippet("2026-05"), "${1:2026}-${2:05}");
        assert_eq!(snippet("$é"), "\\$é");
    }

    #[test]
    fn a_code_span_ends_at_as_many_backquotes() {
        assert_eq!(code_spans("a `b` ``c`d`` `e"), ["b", "c`d"]);
    }
}
