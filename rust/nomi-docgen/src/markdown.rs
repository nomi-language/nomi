//! Markdown as the site's builder and GitHub read it, and the text of the
//! pages around it.

use std::collections::HashMap;

use serde_json::Value;

/// `text` with the marks of HTML written as entities.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\'' => out.push_str("&#39;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&#34;"),
            c => out.push(c),
        }
    }
    out
}

/// A line of a document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// It is in a fenced block of code, or is one of its fences.
    pub is_code: bool,
}

/// The lines of `text`. What follows the fence that opens a block of
/// backticks holds none, so a line that opens and closes a span with three of
/// them is prose.
pub fn lines(text: &str) -> Vec<Line> {
    let mut open = String::new();
    let line = |text: &str| {
        let own = text.trim_start_matches(' ');
        let is_indented = text.len() - own.len() > 3;
        let is_code = if !open.is_empty() {
            let closes = !is_indented
                && own.starts_with(&open)
                && own.trim_matches(|c| open.starts_with(c)).is_empty();
            if closes {
                open.clear();
            }
            true
        } else {
            let fence = ['`', '~'].into_iter().find_map(|c| {
                let info = own.trim_start_matches(c);
                let n = own.len() - info.len();
                (n >= 3 && !(c == '`' && info.contains('`'))).then_some(&own[..n])
            });
            open = fence.filter(|_| !is_indented).unwrap_or_default().into();
            !open.is_empty()
        };
        Line {
            text: text.to_string(),
            is_code,
        }
    };
    text.replace("\r\n", "\n").split('\n').map(line).collect()
}

/// A block between lines of three backticks, as the site's pages and std's doc
/// comments have them. A program that a page runs is one.
pub struct Fence<'t> {
    /// The words after the backticks that open it: its language, and what else
    /// is said of it.
    pub info: Vec<&'t str>,
    pub text: String,
    /// The line that opens it, from 1.
    pub line: usize,
    /// The line that closes it, which is past the last one when none does.
    pub end: usize,
}

/// The words that a program that a page runs can have after its language, which
/// is `nomi-run` (docs/contributing/tour.md). `read-only:<files>` and
/// `tool:<package>/<name>` are two more.
const WORDS: [&str; 8] = [
    "error",
    "no-run",
    "compile-only",
    "manual",
    "lesson",
    "predict",
    "build",
    "frame",
];

fn is_word(word: &str) -> bool {
    let tool = word.strip_prefix("tool:").and_then(|x| x.split_once('/'));
    let files = word.strip_prefix("read-only:");
    WORDS.contains(&word)
        || files.is_some_and(|x| !x.is_empty())
        || tool.is_some_and(|x| !x.0.is_empty() && !x.1.is_empty())
}

impl<'t> Fence<'t> {
    /// Its language, or "" for one that has none.
    pub fn language(&self) -> &'t str {
        self.info.first().copied().unwrap_or_default()
    }

    /// The words after its language that nothing reads.
    pub fn unread(&self) -> Vec<&'t str> {
        let runs = self.language() == "nomi-run";
        let words = self.info.iter().skip(1).copied();
        words.filter(|x| !(runs && is_word(x))).collect()
    }
}

/// The fences of `text`, by the rules of the site's client: indented by any
/// amount, and each up to the next line that is three backticks alone.
pub fn fences(text: &str) -> Vec<Fence<'_>> {
    let mut out = Vec::new();
    let mut lines = text.split('\n').zip(1..);
    while let Some((opening, line)) = lines.next() {
        let Some(info) = opening.trim().strip_prefix("```") else {
            continue;
        };
        let body = lines.by_ref().map(|x| x.0);
        let body: Vec<&str> = body.take_while(|x| x.trim() != "```").collect();
        out.push(Fence {
            info: info.split_whitespace().collect(),
            text: body.join("\n"),
            line,
            end: line + body.len() + 1,
        });
    }
    out
}

/// The level of the heading `line` and its text.
pub fn heading(line: &str) -> Option<(usize, &str)> {
    let text = line.trim_start_matches('#');
    let level = line.len() - text.len();
    let text = text.strip_prefix(' ').filter(|x| !x.is_empty())?;
    (1..=6).contains(&level).then_some((level, text))
}

/// `4. Types` as its number and its title.
pub fn numbered(text: &str) -> Option<(usize, &str)> {
    let (number, title) = text.split_once(". ")?;
    let is_number = !number.is_empty() && number.bytes().all(|x| x.is_ascii_digit());
    let number = number.parse().ok().filter(|_| is_number)?;
    (!title.is_empty()).then_some((number, title))
}

/// `line` without the mark of the list item that it starts.
pub fn list_item(line: &str) -> Option<&str> {
    let number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let rest = match number.len() < line.len() {
        true => number.strip_prefix('.'),
        false => line.strip_prefix(['-', '*', '+']),
    };
    rest?.strip_prefix(' ')
}

/// The span of code that starts `text`, which starts with a backtick: its
/// contents, and how much of `text` it is. One that does not close is its
/// backticks alone.
pub fn code_span(text: &str) -> (Option<&str>, usize) {
    let run = |text: &str| text.len() - text.trim_start_matches('`').len();
    let n = run(text);
    let mut at = n;
    while let Some(next) = text[at..].find('`') {
        let end = at + next;
        let own = run(&text[end..]);
        at = end + own;
        if own == n {
            let code = &text[n..end];
            let inner = code.strip_prefix(' ').and_then(|x| x.strip_suffix(' '));
            let inner = inner.filter(|_| !code.trim_matches(' ').is_empty());
            return (Some(inner.unwrap_or(code)), at);
        }
    }
    (None, n)
}

/// The link that starts `text`: what it shows, and how much of `text` it is.
fn link(text: &str) -> Option<(&str, usize)> {
    let (shown, rest) = text.strip_prefix('[')?.split_once(']')?;
    let end = rest.strip_prefix('(')?.find(')')?;
    // The brackets and the parentheses around the two.
    Some((shown, shown.len() + end + 4))
}

/// `text` with each link as what it shows.
pub fn without_links(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find('[') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let (shown, end) = link(from).unwrap_or(("[", 1));
        out.push_str(shown);
        rest = &from[end..];
    }
    out + rest
}

/// `text` with the target of each link that `to` answers another for.
pub fn with_targets(text: &str, to: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find("](") {
        let (before, from) = rest.split_at(at + 2);
        out.push_str(before);
        rest = from;
        let end = from.find(|c: char| c == ')' || c.is_ascii_whitespace());
        let end = end.filter(|&x| x > 0 && from[x..].starts_with(')'));
        if let Some(end) = end {
            let target = &from[..end];
            out.push_str(&to(target).unwrap_or_else(|| target.to_string()));
            rest = &from[end..];
        }
    }
    out + rest
}

/// What a heading shows: a span of code keeps its contents, and the marks of
/// emphasis, the escapes and the targets of links go.
pub fn heading_text(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(c) = rest.chars().next() {
        let (shown, len) = match c {
            '`' => match code_span(rest) {
                (Some(code), len) => (code.to_string(), len),
                (None, _) => ("`".to_string(), 1),
            },
            '*' => (String::new(), 1),
            '\\' => match rest[1..].chars().next() {
                Some(c) => (c.to_string(), 1 + c.len_utf8()),
                None => ("\\".to_string(), 1),
            },
            '[' => match link(rest) {
                Some((shown, len)) => (heading_text(shown), len),
                None => ("[".to_string(), 1),
            },
            c => (c.to_string(), c.len_utf8()),
        };
        out.push_str(&shown);
        rest = &rest[len..];
    }
    out.trim().to_string()
}

/// `text` as a page's description has it.
pub fn plain_text(text: &str) -> String {
    let text = heading_text(text);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The name of the page that the heading `title` starts: its words in lower
/// case, joined by hyphens.
pub fn page_slug(title: &str) -> String {
    let title = heading_text(title).to_lowercase();
    let words = title.split(|c: char| !c.is_alphanumeric());
    let words: Vec<&str> = words.filter(|x| !x.is_empty()).collect();
    words.join("-")
}

/// The ids that GitHub and the site give the headings of a page: in lower
/// case, with only letters, digits, hyphens and underscores, each space a
/// hyphen, and a number after one that the page has.
#[derive(Default)]
pub struct Slugs {
    /// How often each was asked for again.
    seen: HashMap<String, usize>,
}

impl Slugs {
    pub fn add(&mut self, text: &str) -> String {
        let base = slug(text);
        let mut out = base.clone();
        while self.seen.contains_key(&out) {
            let again = self.seen.entry(base.clone()).or_default();
            *again += 1;
            out = format!("{base}-{again}");
        }
        self.seen.insert(out.clone(), 0);
        out
    }
}

fn slug(text: &str) -> String {
    let own = text.to_lowercase();
    let kept = own.chars().filter_map(|c| match c {
        ' ' => Some('-'),
        '-' | '_' => Some(c),
        c => c.is_alphanumeric().then_some(c),
    });
    kept.collect()
}

/// The id of a heading written as `text`, on a page with no other.
pub fn plain_slug(text: &str) -> String {
    slug(&heading_text(text))
}

/// How long a reference is, and where it links to.
pub type Reference = (usize, String);

/// `line` with each reference after a `§` as a link. `to` is asked with what
/// is written before the reference and what follows its `§`, and answers how
/// much of that it is, and where it links to. One in code or in a link stays.
pub fn with_references(line: &str, to: &mut dyn FnMut(&str, &str) -> Option<Reference>) -> String {
    let (mut out, mut at) = (String::new(), 0);
    while let Some(c) = line[at..].chars().next() {
        let rest = &line[at..];
        let mut len = c.len_utf8();
        if c == '`' {
            len = code_span(rest).1;
        } else if c == '§' && !is_in_link(&line[..at]) {
            let after = &rest[len..];
            if let Some((end, link)) = to(&out, after) {
                out += &format!("[§{}]({link})", &after[..end]);
                at += len + end;
                continue;
            }
        }
        out.push_str(&rest[..len]);
        at += len;
    }
    out
}

/// Whether what follows `before` is in what a link shows.
fn is_in_link(before: &str) -> bool {
    let open = before.rfind('[');
    open.is_some_and(|x| !before[x..].contains(']'))
}

/// `lines` as a page has them: each heading a level up, `prose` for each line
/// that is neither one nor code, and no rule at the end.
pub fn rendered(lines: &[Line], prose: &mut dyn FnMut(usize, &str) -> String) -> String {
    let line = |(at, line): (usize, &Line)| match line.is_code {
        true => line.text.clone(),
        false if line.text.starts_with("##") && heading(&line.text).is_some() => {
            line.text[1..].to_string()
        }
        false => prose(at, &line.text),
    };
    let text: Vec<String> = lines.iter().enumerate().map(line).collect();
    let text = text.join("\n");
    let text = text.trim();
    let text = text.strip_suffix("---").unwrap_or(text).trim();
    format!("{text}\n")
}

/// The lines of the first paragraph or list item of `lines` before their
/// first heading, as one, without the item's mark. Code, a table, a quote and
/// HTML are none.
pub fn first_paragraph(lines: &[Line]) -> String {
    let mut out: Vec<&str> = Vec::new();
    for line in lines {
        let text = line.text.trim();
        if !line.is_code && text.starts_with('#') {
            break;
        }
        let is_gap = line.is_code || text.is_empty();
        if out.is_empty() {
            if !is_gap && text != "---" && !text.starts_with(['|', '>', '<']) {
                out.push(list_item(text).unwrap_or(text));
            }
        } else if is_gap || list_item(text).is_some() {
            break;
        } else {
            out.push(text);
        }
    }
    out.join(" ")
}

/// `text` up to its first period, or up to the colon that ends it.
pub fn first_sentence(text: &str) -> String {
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        if c == '`' {
            at += code_span(&text[at..]).1;
            continue;
        }
        let after = &text[at + c.len_utf8()..];
        if c == '.' && (after.is_empty() || after.starts_with(' ')) {
            let word = text[..at].rsplit([' ', '(']).next();
            if !matches!(word, Some("e.g" | "i.e" | "vs")) {
                return text[..=at].to_string();
            }
        }
        at += c.len_utf8();
    }
    match text.strip_suffix(':') {
        Some(text) => format!("{text}."),
        None => text.to_string(),
    }
}

/// `text` as a string of JSON, which is one of YAML too. As in Go, no `<`,
/// `>` or `&` is written as itself.
pub fn quoted(text: &str) -> String {
    let marks = [('<', "\\u003c"), ('>', "\\u003e"), ('&', "\\u0026")];
    let text = quoted_with_marks(text);
    marks.into_iter().fold(text, |x, (c, to)| x.replace(c, to))
}

/// `text` as a string of JSON.
pub fn quoted_with_marks(text: &str) -> String {
    let text = Value::from(text).to_string();
    let text = text.replace('\u{2028}', "\\u2028");
    text.replace('\u{2029}', "\\u2029")
}

/// A cell of a table.
pub fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fence_ends_at_one_as_long() {
        let text = "a\n````md\n```\n~~~~\n````\nb\n```x``` c\n  ~~~\n# d\n    ~~~\n~~~";
        let is_code: Vec<bool> = lines(text).iter().map(|x| x.is_code).collect();
        let expect = [0, 1, 1, 1, 1, 0, 0, 1, 1, 1, 1].map(|x| x == 1);
        assert_eq!(is_code, expect);
    }

    #[test]
    fn a_fence_has_its_words_and_its_line() {
        let text = "a\n```nomi-run error\nb\n\nc\n```\n  ```\n  d\n  ```\n```x\ne";
        let all = fences(text);
        let all = all
            .iter()
            .map(|x| (&x.info[..], &x.text[..], x.line, x.end));
        let all: Vec<_> = all.collect();
        let expect: [(&[&str], &str, usize, usize); 3] = [
            (&["nomi-run", "error"], "b\n\nc", 2, 6),
            (&[], "  d", 7, 9),
            (&["x"], "e", 10, 12),
        ];
        assert_eq!(all, expect);
    }

    #[test]
    fn a_word_that_nothing_reads_is_found() {
        let unread = |opening: &str| fences(opening)[0].unread().join(" ");
        assert_eq!(unread("```nomi-run error frame tool:a/b read-only:*"), "");
        assert_eq!(
            unread("```nomi-run eror tool:a read-only: tool:/b"),
            "eror tool:a read-only: tool:/b"
        );
        assert_eq!(unread("```nomi error"), "error");
    }

    #[test]
    fn headings_show_their_text() {
        assert_eq!(heading("### `if` and *case*"), Some((3, "`if` and *case*")));
        assert_eq!(heading("####### seven"), None);
        assert_eq!(heading("#no"), None);
        assert_eq!(heading_text("`` a`b `` \\* [x `y`](/z) `"), "a`b * x y `");
        assert_eq!(page_slug("Structs, Enums & `type`"), "structs-enums-type");
        assert_eq!(numbered("12. Pipes. More"), Some((12, "Pipes. More")));
        assert_eq!(numbered("12.3 Pipes"), None);
    }

    #[test]
    fn a_page_has_each_id_once() {
        let mut slugs = Slugs::default();
        let ids = ["A b!", "a-b", "a b-1", "A B"].map(|x| slugs.add(x));
        assert_eq!(ids, ["a-b", "a-b-1", "a-b-1-1", "a-b-2"]);
    }

    #[test]
    fn links_and_references() {
        let mut to = |x: &str| x.strip_prefix('#').map(|x| format!("/{x}"));
        let text = "[a](#b) [c](d) [e](#f g) ](#h)";
        assert_eq!(
            with_targets(text, &mut to),
            "[a](/b) [c](d) [e](#f g) ](/h)"
        );
        assert_eq!(without_links("[a [b](c) d] [e"), "a [b d] [e");
        let mut to = |before: &str, x: &str| {
            (x.starts_with('1') && !before.ends_with("no ")).then(|| (1, "/one".to_string()))
        };
        let text = "§1, no §1, `§1` [§1](x) §2";
        let expect = "[§1](/one), no §1, `§1` [§1](x) §2";
        assert_eq!(with_references(text, &mut to), expect);
    }

    #[test]
    fn the_first_sentence() {
        assert_eq!(
            first_sentence("A `x. y` (e.g. z) is. No"),
            "A `x. y` (e.g. z) is."
        );
        assert_eq!(first_sentence("These:"), "These.");
        let text = lines("> q\n\n1. one\ntwo\n- three");
        assert_eq!(first_paragraph(&text), "one two");
    }

    #[test]
    fn a_string_as_go_writes_it() {
        assert_eq!(
            quoted("a <b> & \"c\"\t"),
            r#""a \u003cb\u003e \u0026 \"c\"\t""#
        );
    }
}
