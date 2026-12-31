//! The same program in a layout that the formatter does not write: spaced
//! another way, broken across lines inside expressions, with comments between
//! tokens, with parentheses added or removed, and with names long enough that a
//! line does not hold them.
//!
//! The rewrites are over tokens, and not over the tree, so a text of one may
//! not parse, and may mean something else than what it was made from. It is an
//! input of its own either way.

use std::collections::HashMap;
use std::ops::Range;

use nomi_syntax::lexer::lex;
use nomi_syntax::token::TokenKind;

use super::random::Random;
use super::Files;

/// `text` with one to three rewrites of each of its files.
pub fn varied(text: &[u8], seed: u64) -> Vec<u8> {
    let Some(mut files) = Files::of(text) else {
        return text.to_vec();
    };
    let mut layout = Layout {
        random: Random::new(seed),
        comments: 0,
    };
    files.each(|text| {
        let mut text = text.to_string();
        for _ in 0..1 + layout.random.below(3) {
            text = layout.rewritten(&text);
        }
        text
    });
    files.text()
}

/// A token of the source.
pub struct Written {
    kind: TokenKind,
    text: String,
    start: usize,
    line: u32,
    col: u32,
    /// It is inside a string's `${...}`.
    is_inside: bool,
    /// Its line has a `//!` prompt.
    is_prompt: bool,
}

impl Written {
    pub fn range(&self) -> Range<usize> {
        self.start..self.start + self.text.len()
    }
}

/// The tokens of `source` in order, without what the lexer adds, and without
/// the parts of an interpolated string after its first, whose text is not that
/// of the source.
pub fn source_tokens(source: &str) -> Vec<Written> {
    use TokenKind::*;
    let ends = source.match_indices('\n').map(|(at, _)| at + 1);
    let starts: Vec<usize> = std::iter::once(0).chain(ends).collect();
    let mut prompts = Vec::new();
    let mut out: Vec<Written> = Vec::new();
    let mut depth = 0;
    for token in lex(source.as_bytes()) {
        let is_start = matches!(
            token.kind,
            StringStart | TripleStringStart | TaggedStringStart | TaggedTripleStringStart
        );
        let is_inside = depth > 0;
        match token.kind {
            TestPrompt => prompts.push(token.pos.line),
            _ if is_start => depth += 1,
            StringEnd | TripleStringEnd => {
                depth -= 1;
                continue;
            }
            StringPart | TripleStringPart | Newline | BlankLine | Eof => continue,
            _ => {}
        }
        let line = starts.get((token.pos.line as usize).wrapping_sub(1));
        let Some(line) = line else { continue };
        let start = line + token.pos.col as usize - 1;
        if start <= source.len() && source.is_char_boundary(start) {
            out.push(Written {
                kind: token.kind,
                text: token.text.into_owned(),
                start,
                line: token.pos.line,
                col: token.pos.col,
                is_inside,
                is_prompt: false,
            });
        }
    }
    out.sort_by_key(|x| x.start);
    for token in &mut out {
        token.is_prompt = prompts.contains(&token.line);
    }
    out
}

/// Text in the place of what is at a range.
pub struct Edit {
    range: Range<usize>,
    text: String,
}

impl Edit {
    pub fn new(range: Range<usize>, text: &str) -> Edit {
        Edit {
            range,
            text: text.to_string(),
        }
    }
}

/// `source` with `edits`, less each that overlaps a later one.
pub fn applied(source: &str, mut edits: Vec<Edit>) -> String {
    let mut out = source.to_string();
    edits.sort_by_key(|x| std::cmp::Reverse(x.range.start));
    let mut last = source.len();
    for Edit { range, text } in edits {
        let is_whole = source.is_char_boundary(range.start) && source.is_char_boundary(range.end);
        if range.end <= last && is_whole {
            last = range.start;
            out.replace_range(range, &text);
        }
    }
    out
}

/// What is between two tokens, spaces and line breaks.
struct Gap<'t> {
    range: Range<usize>,
    before: &'t Written,
    after: &'t Written,
}

/// The gaps before each token but the first, outside strings.
fn gaps<'t>(source: &str, tokens: &'t [Written]) -> Vec<Gap<'t>> {
    let pairs = tokens.windows(2).map(|x| (&x[0], &x[1]));
    let pairs = pairs.filter(|(x, y)| !x.is_prompt && !y.is_prompt && x.start < y.start);
    let gap = |(before, after): (&'t Written, &'t Written)| {
        let between = &source.as_bytes()[before.start + 1..after.start];
        let is_space = |b: &&u8| b" \t\r\n".contains(b);
        let spaces = between.iter().rev().take_while(is_space).count();
        Gap {
            range: after.start - spaces..after.start,
            before,
            after,
        }
    };
    pairs.map(gap).collect()
}

fn is_comment(kind: TokenKind) -> bool {
    matches!(kind, TokenKind::Comment | TokenKind::DocComment)
}

impl Gap<'_> {
    /// Whether a line break here goes on with the statement.
    fn breaks(&self) -> bool {
        use TokenKind::*;
        let (before, after) = (self.before, self.after);
        if after.is_inside || before.is_inside {
            return false;
        }
        match after.kind {
            Pipe | RParen | RBracket => !is_comment(before.kind),
            _ => !ends_a_statement(before.kind),
        }
    }

    /// Whether this is after a list's opening bracket or a comma.
    fn is_in_list(&self) -> bool {
        use TokenKind::*;
        matches!(self.before.kind, Comma | LParen | LBracket)
    }
}

/// Whether a line break after this token ends a statement, as the lexer has
/// it. A kind that is wrong here makes fewer of the texts parse.
fn ends_a_statement(kind: TokenKind) -> bool {
    use TokenKind::*;
    matches!(
        kind,
        Ident
            | TypeIdent
            | Int
            | Float
            | Decimal
            | Percent
            | CodepointLit
            | StringLit
            | StringStart
            | TripleStringLit
            | TripleStringStart
            | RawStringLit
            | RawTripleStringLit
            | TaggedStringLit
            | TaggedStringStart
            | TaggedTripleStringLit
            | TaggedTripleStringStart
            | RawTaggedStringLit
            | RawTaggedTripleStringLit
            | RParen
            | RBracket
            | RBrace
            | Gt
            | End
            | Return
            | Break
            | Continue
            | Assert
            | Refute
            | Dbg
            | Export
            | Underscore
            | Comment
            | DocComment
            | TestPrompt
    )
}

/// Whether an expression can come after this token. After `/`, `<`, `>` and
/// `:` there may be a part of an import's path or a type.
fn comes_before_a_value(kind: TokenKind) -> bool {
    use TokenKind::*;
    matches!(
        kind,
        Eq | Comma
            | LParen
            | LBracket
            | Plus
            | Minus
            | Star
            | EqEq
            | BangEq
            | LtEq
            | GtEq
            | And
            | Or
            | Return
            | FatArrow
            | Pipe
            | If
            | Case
            | Assert
            | Refute
            | Bar
            | DotDot
            | DotDotEq
    )
}

/// Which token closes the bracket that is the token `at`.
fn closing(tokens: &[Written], at: usize) -> Option<usize> {
    use TokenKind::*;
    let open = tokens[at].kind;
    let close = match open {
        LBracket => RBracket,
        LBrace => RBrace,
        _ => RParen,
    };
    let mut depth = 0;
    (at..tokens.len()).find(|&i| {
        depth += i32::from(tokens[i].kind == open) - i32::from(tokens[i].kind == close);
        depth == 0
    })
}

struct Layout {
    random: Random,
    /// How many comments there are so far, each of which has its number.
    comments: usize,
}

impl Layout {
    fn rewritten(&mut self, source: &str) -> String {
        let tokens = source_tokens(source);
        let gaps = gaps(source, &tokens);
        let rewrite = self.random.below(7);
        let p = 0.05 + 0.45 * self.random.fraction();
        let edits = match rewrite {
            0 => self.spaced(source, &gaps, p),
            1 => self.broken(source, &gaps, p),
            2 => self.commented(source, &gaps, p),
            3 => self.joined(source, &gaps, p),
            4 => self.wrapped(&tokens, p),
            5 => self.unwrapped(&tokens, p),
            _ => self.lengthened(&tokens, p),
        };
        applied(source, edits)
    }

    fn indent(&mut self) -> String {
        match self.random.below(4) {
            0 => "\t".repeat(self.random.below(3)),
            _ => " ".repeat(self.random.below(14)),
        }
    }

    fn note(&mut self, prefix: &str) -> String {
        self.comments += 1;
        format!("// {prefix}{}", self.comments)
    }

    /// Other spaces between the tokens of a line, and some between tokens that
    /// have none.
    fn spaced(&mut self, source: &str, gaps: &[Gap], p: f64) -> Vec<Edit> {
        let mut edits = Vec::new();
        for gap in gaps {
            if source[gap.range.clone()].contains('\n') || !self.random.chance(p) {
                continue;
            }
            if gap.range.is_empty() && self.random.below(3) != 0 {
                continue;
            }
            let space = self.random.pick(&[" ", "  ", "   ", "\t", " \t "]);
            edits.push(Edit::new(gap.range.clone(), space));
        }
        edits
    }

    /// Line breaks inside expressions.
    fn broken(&mut self, source: &str, gaps: &[Gap], p: f64) -> Vec<Edit> {
        let gaps = gaps.iter().filter(|x| x.breaks());
        let gaps = gaps.filter(|x| !source[x.range.clone()].contains('\n'));
        let mut edits = Vec::new();
        for gap in gaps {
            if self.random.chance(p) {
                let line = format!("\n{}", self.indent());
                edits.push(Edit::new(gap.range.clone(), &line));
            }
        }
        edits
    }

    /// Lines that go on with an expression as one.
    fn joined(&mut self, source: &str, gaps: &[Gap], p: f64) -> Vec<Edit> {
        let gaps = gaps.iter().filter(|x| x.breaks());
        let gaps = gaps.filter(|x| source[x.range.clone()].contains('\n'));
        let gaps = gaps.filter(|_| self.random.chance(p));
        gaps.map(|x| Edit::new(x.range.clone(), " ")).collect()
    }

    /// Comments at the end of a line and on lines of their own, in what is
    /// empty and in lists, and once at most at a line break inside an
    /// expression, where few forms take one.
    fn commented(&mut self, source: &str, gaps: &[Gap], p: f64) -> Vec<Edit> {
        use TokenKind::*;
        let mut edits = Vec::new();
        let mut is_placed = self.random.below(4) != 0;
        for gap in gaps {
            let (before, after) = (gap.before, gap.after);
            let is_empty = before.kind == LBrace && after.kind == RBrace && gap.range.is_empty()
                || after.kind == End && before.line == after.line;
            if is_empty {
                if self.random.below(2) == 0 {
                    let text = format!("\n{}{}\n", self.indent(), self.note("e"));
                    edits.push(Edit::new(gap.range.clone(), &(text + &self.indent())));
                }
                continue;
            }
            if !self.random.chance(p) || after.is_inside || before.is_inside {
                continue;
            }
            let line = source[gap.range.clone()].find('\n');
            let line = line.map(|at| gap.range.start + at);
            match line {
                None if gap.is_in_list() && self.random.below(2) == 0 => {
                    let above = match self.random.below(2) {
                        0 => format!(" {}", self.note("a")),
                        _ => format!("\n{}{}", self.indent(), self.note("b")),
                    };
                    let text = format!("{above}\n{}", self.indent());
                    edits.push(Edit::new(gap.range.clone(), &text));
                }
                None if gap.breaks() && !is_placed => {
                    is_placed = true;
                    let text = format!(" {}\n{}", self.note("c"), self.indent());
                    edits.push(Edit::new(gap.range.clone(), &text));
                }
                None => {}
                Some(_) if gap.breaks() && before.kind != LBrace => {}
                Some(_) if self.random.below(2) == 0 && !is_comment(before.kind) => {
                    let start = gap.range.start;
                    let text = format!(" {}", self.note("t"));
                    edits.push(Edit::new(start..start, &text));
                }
                Some(at) => {
                    let text = format!("\n{}{}", self.indent(), self.note("s"));
                    edits.push(Edit::new(at..at, &text));
                }
            }
        }
        edits
    }

    /// Parentheses around a name or a number with the fields, the calls and
    /// the literal that follow it, and around what a variant holds.
    fn wrapped(&mut self, tokens: &[Written], p: f64) -> Vec<Edit> {
        use TokenKind::*;
        let mut edits = Vec::new();
        let kind = |at: usize| tokens.get(at).map(|x: &Written| x.kind);
        let mut around = |from: usize, to: usize| {
            edits.push(Edit::new(from..from, "("));
            edits.push(Edit::new(to..to, ")"));
        };
        let mut at = 1;
        while at < tokens.len() {
            let token = &tokens[at];
            let is_one = matches!(token.kind, Ident | TypeIdent | Int | Float)
                && comes_before_a_value(tokens[at - 1].kind)
                && !token.is_inside
                && !token.is_prompt;
            if !is_one || !self.random.chance(p) {
                at += 1;
                continue;
            }
            let start = token.start;
            loop {
                let next = match (kind(at + 1), kind(at + 2)) {
                    (Some(Dot), Some(Ident | TypeIdent)) => Some(at + 2),
                    (Some(LParen), _) => closing(tokens, at + 1),
                    (Some(LBrace), _) if tokens[at].kind == TypeIdent => closing(tokens, at + 1),
                    _ => None,
                };
                let Some(next) = next else { break };
                at = next;
            }
            around(start, tokens[at].range().end);
            at += 1;
        }
        for held in variants(tokens) {
            if self.random.chance(p) {
                let name = tokens[held.start - 1].range().end;
                let (first, last) = (&tokens[held.start], &tokens[held.end - 1]);
                edits.push(Edit::new(name..first.start, "("));
                edits.push(Edit::new(last.range().end..last.range().end, ")"));
            }
        }
        edits
    }

    /// Without some of the parentheses that group.
    fn unwrapped(&mut self, tokens: &[Written], p: f64) -> Vec<Edit> {
        let mut edits = Vec::new();
        let mut from = 0;
        for at in 1..tokens.len() {
            let token = &tokens[at];
            let is_one = token.kind == TokenKind::LParen
                && comes_before_a_value(tokens[at - 1].kind)
                && !token.is_inside
                && !token.is_prompt;
            if at < from || !is_one || !self.random.chance(p) {
                continue;
            }
            if let Some(close) = closing(tokens, at).filter(|&close| close > at + 1) {
                edits.push(Edit::new(token.range(), ""));
                edits.push(Edit::new(tokens[close].range(), ""));
                from = close + 1;
            }
        }
        edits
    }

    /// Long names for some that the text binds, everywhere but after a dot.
    fn lengthened(&mut self, tokens: &[Written], p: f64) -> Vec<Edit> {
        use TokenKind::*;
        let mut long: HashMap<&str, String> = HashMap::new();
        for pair in tokens.windows(2) {
            let is_bound = pair[0].kind == Ident && matches!(pair[1].kind, Eq | Colon);
            let name = &*pair[0].text;
            if is_bound && !long.contains_key(name) && self.random.chance(p) {
                let more = "_rather_long".repeat(1 + self.random.below(4));
                long.insert(name, format!("{name}{more}"));
            }
        }
        let is_field = |at: usize| at > 0 && tokens[at - 1].kind == Dot;
        let named = tokens.iter().enumerate();
        let named = named.filter(|(at, x)| x.kind == Ident && !is_field(*at));
        named
            .filter_map(|(_, x)| Some(Edit::new(x.range(), long.get(&*x.text)?)))
            .collect()
    }
}

/// The tokens of what each variant of an `enum` holds that is not written with
/// fields: the type after its name, to the end of the line. A variant's name
/// starts its line, in the column of the first of the body, which ends at the
/// `end` in the column of the header.
fn variants(tokens: &[Written]) -> Vec<Range<usize>> {
    use TokenKind::*;
    let mut out = Vec::new();
    let mut at = 0;
    while at < tokens.len() {
        if tokens[at].kind != Enum {
            at += 1;
            continue;
        }
        let line = tokens[at].line;
        let head = (0..=at).rev().take_while(|&i| tokens[i].line == line);
        let column = tokens[head.last().unwrap_or(at)].col;
        let body = at + tokens[at..].iter().take_while(|x| x.line == line).count();
        let is_end = |x: &Written| x.kind == End && x.col == column;
        let Some(count) = tokens[body..].iter().position(is_end) else {
            return out;
        };
        let end = body + count;
        let mut name = body;
        while name + 1 < end {
            let (this, next) = (&tokens[name], &tokens[name + 1]);
            name += 1;
            let is_variant = this.kind == TypeIdent
                && this.col == tokens[body].col
                && tokens[name - 2].line != this.line
                && next.line == this.line
                && matches!(next.kind, TypeIdent | Ident | LParen);
            if !is_variant {
                continue;
            }
            let mut depth = 0;
            let is_last = |&i: &usize| {
                depth += match tokens[i].kind {
                    LParen | Lt | LBracket | LBrace => 1,
                    RParen | Gt | RBracket | RBrace => -1,
                    _ => 0,
                };
                let after = &tokens[i + 1];
                let goes_on = after.line == tokens[i].line
                    && !matches!(after.kind, Comment | Semicolon | Comma);
                depth <= 0 && (i + 1 == end || !goes_on)
            };
            if let Some(last) = (name..end).find(is_last) {
                out.push(name..last + 1);
                name = last + 1;
            }
        }
        at = end;
    }
    out
}

#[test]
fn what_a_variant_holds_is_found() {
    let source = "enum E\n    A\n    Full Int // c\n    Pair (\n        Int,\n        String\n    )\n    Gen Map<String, List<Int>>\n    F (Int) -> Int\n    S {x: Int}\n    embeds G\n    Last T\nend\n";
    let tokens = source_tokens(source);
    let text = |x: Range<usize>| &source[tokens[x.start].start..tokens[x.end - 1].range().end];
    let held: Vec<&str> = variants(&tokens).into_iter().map(text).collect();
    let pair = "(\n        Int,\n        String\n    )";
    let want = ["Int", pair, "Map<String, List<Int>>", "(Int) -> Int", "T"];
    assert_eq!(held, want);
}

/// `text` with one comment more in each of its files, between two tokens: at
/// the end of the line of the one before it, or on a line of its own. One
/// inside an expression has to be where the grammar has a place for it.
pub fn with_a_comment(text: &[u8], seed: u64) -> Vec<u8> {
    let Some(mut files) = Files::of(text) else {
        return text.to_vec();
    };
    let mut random = Random::new(seed);
    files.each(|source| {
        let tokens = source_tokens(source);
        let mut gaps = gaps(source, &tokens);
        gaps.retain(|x| !x.after.is_inside && !x.before.is_inside && !is_comment(x.before.kind));
        if gaps.is_empty() {
            return source.to_string();
        }
        let range = random.pick(&gaps).range.clone();
        let line = source[..range.start].rfind('\n').map_or(0, |x| x + 1);
        let line = &source[line..];
        let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
        let is_own = random.below(2) == 0;
        let edit = match (source[range.clone()].find('\n'), is_own) {
            (Some(at), true) => {
                let at = range.start + at;
                Edit::new(at..at, &format!("\n{indent}// p"))
            }
            (Some(at), false) => {
                let at = range.start + at;
                Edit::new(at..at, " // p")
            }
            (None, true) => Edit::new(range, &format!("\n{indent}    // p\n{indent}    ")),
            (None, false) => Edit::new(range, &format!(" // p\n{indent}    ")),
        };
        applied(source, vec![edit])
    });
    files.text()
}
