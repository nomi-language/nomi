//! The lexer.

use std::borrow::Cow;

use nomi_text::literal::decode_escape;

use crate::keyword::{keyword_kind, takes_question_mark};
use crate::parser::MAX_DEPTH;
use crate::strlit::{decode_codepoint, decode_unicode_escape};
use crate::token::{
    DollarRef, Extra, Pos, Token, TokenKind, AMPERSAND_CODE, AMPERSAND_PROBLEM, BANG_PROBLEM,
    QUESTION_PROBLEM, SEMICOLON_PROBLEM,
};

/// The tokens of `source`, ending with an [`TokenKind::Eof`].
///
/// `source` is bytes because a file need not be UTF-8. A string literal that
/// is not is an illegal token; in a comment each bad sequence becomes U+FFFD.
/// Columns count the bytes of `source`.
///
/// A `#!` line yields no token, and what follows it keeps its position.
pub fn lex(source: &[u8]) -> Vec<Token<'_>> {
    let mut lexer = Lexer {
        source,
        tokens: Vec::with_capacity(source.len() / 6 + 16),
        at: 0,
        pos: Pos::new(1, 1),
        in_prompted_line: false,
        interpolations: 0,
    };
    lexer.advance_by(shebang(source).len());
    lexer.scan();
    lexer.tokens
}

/// The `#!` line at the start of `source` without its line end, or nothing.
pub fn shebang(source: &[u8]) -> &[u8] {
    if !source.starts_with(b"#!") {
        return b"";
    }
    let line = source.split(|&b| b == b'\n').next().unwrap_or(b"");
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// The problem of a string literal that holds a byte that is not UTF-8.
const NOT_UTF8: &str =
    "a string literal must be UTF-8 text; this one holds a byte that is not UTF-8";

/// The problems of a string that is still open at the end of the source and
/// may go on over more lines.
pub const UNTERMINATED_RAW: &str = "unterminated raw string; close it with `";
pub const UNTERMINATED_TRIPLE: &str = "unterminated triple-quoted string; close it with \"\"\"";

struct Lexer<'s> {
    source: &'s [u8],
    tokens: Vec<Token<'s>>,
    /// The cursor's byte offset, and its place.
    at: usize,
    pos: Pos,
    /// Whether the cursor's line started with `//!`.
    in_prompted_line: bool,
    /// How many interpolations the cursor is in.
    interpolations: u32,
}

/// A piece of a multi-line string: a text, or the tokens of an interpolation.
enum Piece<'s> {
    Text {
        text: String,
        dollars: Vec<DollarRef>,
    },
    Tokens(Vec<Token<'s>>),
}

/// The text of a string literal as it is read.
#[derive(Default)]
struct Text {
    value: String,
    dollars: Vec<DollarRef>,
    /// The byte of text before the cursor: 0 at the start and after an
    /// escape or a character that is not ASCII.
    prev: u8,
}

impl Text {
    fn take(&mut self) -> Text {
        std::mem::take(self)
    }
}

impl<'s> Lexer<'s> {
    fn scan(&mut self) {
        while !self.at_end() {
            let before = self.tokens.len();
            self.scan_token();
            if self.tokens.len() > before {
                let end = self.pos;
                if let Some(last) = self.tokens.last_mut() {
                    if text_is_value(last.kind) {
                        last.end = Some(end);
                    }
                }
            }
        }
        self.push(TokenKind::Eof, "", self.pos);
    }

    fn scan_token(&mut self) {
        match self.peek() {
            b'\n' => self.scan_newline(),
            b' ' | b'\t' | b'\r' => self.advance(),
            b'/' if self.peek_at(1) == b'/' => self.scan_comment(),
            b'"' => self.scan_string(""),
            b'`' => self.scan_raw(""),
            b'\'' => self.scan_codepoint(),
            b'0'..=b'9' => self.scan_number(),
            c if is_ident_start(c) => self.scan_identifier(),
            c => self.scan_operator(c),
        }
    }

    // --- Line ends and comments ---

    /// Steps over a run of line ends and blanks. It yields a Newline when the
    /// token before it can end a statement and the text after it does not
    /// continue the expression, and a BlankLine after that for two or more.
    /// A `;` is passed over as a comment is, so that its error is the only one
    /// of its line.
    fn scan_newline(&mut self) {
        let pos = self.pos;
        let mut count = 0;
        while !self.at_end() {
            match self.peek() {
                b'\n' => count += 1,
                b' ' | b'\t' | b'\r' => {}
                _ => break,
            }
            self.advance();
        }
        self.in_prompted_line = false;
        let last = self.tokens.iter().rev().find(|t| match t.kind {
            TokenKind::Comment | TokenKind::TestPrompt => false,
            TokenKind::Illegal => t.text != ";",
            _ => true,
        });
        if !last.is_some_and(|t| can_end_statement(t.kind)) {
            return;
        }
        if !self.at_end() && continues_expression(self.rest_after_prompt()) {
            return;
        }
        self.push(TokenKind::Newline, "\n", pos);
        if count >= 2 {
            self.push(TokenKind::BlankLine, "", pos);
        }
    }

    /// The source from the cursor, past a `//!` that stands there.
    fn rest_after_prompt(&self) -> &'s [u8] {
        let rest = &self.source[self.at..];
        match rest.strip_prefix(b"//!") {
            Some(after) if self.line_is_blank_before(self.at) => {
                let blanks = after
                    .iter()
                    .take_while(|&&b| b == b' ' || b == b'\t')
                    .count();
                &after[blanks..]
            }
            _ => rest,
        }
    }

    fn line_is_blank_before(&self, at: usize) -> bool {
        self.source[..at]
            .iter()
            .rev()
            .take_while(|&&b| b != b'\n')
            .all(|&b| matches!(b, b' ' | b'\t' | b'\r'))
    }

    fn scan_comment(&mut self) {
        let (start, pos) = (self.at, self.pos);
        if self.peek_at(2) == b'!' && self.line_is_blank_before(start) {
            self.advance_by(3);
            self.in_prompted_line = true;
            self.push(TokenKind::TestPrompt, "//!", pos);
            return;
        }
        let is_doc = self.peek_at(2) == b'/' && self.peek_at(3) != b'/';
        while !self.at_end() && self.peek() != b'\n' {
            self.advance();
        }
        let (kind, start) = if is_doc {
            (TokenKind::DocComment, start + 3)
        } else {
            (TokenKind::Comment, start)
        };
        let line = &self.source[start..self.at];
        let text = String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line));
        self.push(kind, text, pos);
    }

    // --- Strings ---

    /// Scans a backtick string, which reads no escape and no interpolation.
    /// Over several lines it loses its indentation as a triple-quoted one
    /// does. `tag` is the type's name written right before it.
    fn scan_raw(&mut self, tag: &'s str) {
        let pos = self.pos;
        let strip_prompts = self.in_prompted_line;
        self.advance();
        self.skip_opening_line_end(strip_prompts);

        let mut value = String::with_capacity(32);
        while !self.at_end() {
            let c = self.peek();
            if c == b'`' {
                let last = self.pos;
                self.advance();
                let tagged = !tag.is_empty();
                if last.line == pos.line {
                    let kind = if tagged {
                        TokenKind::RawTaggedStringLit
                    } else {
                        TokenKind::RawStringLit
                    };
                    self.push_string(
                        kind,
                        value,
                        pos,
                        None,
                        Extra {
                            tag,
                            ..Extra::default()
                        },
                    );
                    return;
                }
                let indent = min_indent(&value);
                let body = before_closing(&value);
                let kind = if tagged {
                    TokenKind::RawTaggedTripleStringLit
                } else {
                    TokenKind::RawTripleStringLit
                };
                let extra = Extra {
                    tag,
                    indent: indent.len() as u32,
                    ..Extra::default()
                };
                self.push_string(
                    kind,
                    strip_indent(body, &indent, true),
                    pos,
                    Some(last),
                    extra,
                );
                return;
            }
            if c == b'\r' && self.peek_at(1) == b'\n' {
                self.advance();
                continue;
            }
            if !self.take_char(&mut value) {
                return self.illegal(NOT_UTF8, pos);
            }
        }
        self.push_illegal(value, UNTERMINATED_RAW, pos);
    }

    /// Scans a string that opens with `"`.
    fn scan_string(&mut self, tag: &'s str) {
        if self.peek_at(1) == b'"' && self.peek_at(2) == b'"' {
            return self.scan_triple(tag);
        }
        let (open, open_at) = (self.pos, self.at);
        // Where the text being read starts, which is what its token gets.
        let mut start = open;
        self.advance();

        let mut text = Text::default();
        let mut open_token = None;
        let mut any_dollars = false;
        while !self.at_end() {
            let c = self.peek();
            if c == b'"' {
                self.advance();
                any_dollars |= !text.dollars.is_empty();
                let Text { value, dollars, .. } = text;
                let opening = match open_token {
                    Some(opening) => {
                        let extra = Extra {
                            dollars,
                            ..Extra::default()
                        };
                        self.push_string(TokenKind::StringEnd, value, start, None, extra);
                        opening
                    }
                    None => {
                        let kind = if tag.is_empty() {
                            TokenKind::StringLit
                        } else {
                            TokenKind::TaggedStringLit
                        };
                        let extra = Extra {
                            tag,
                            dollars,
                            ..Extra::default()
                        };
                        self.push_string(kind, value, start, None, extra);
                        self.tokens.len() - 1
                    }
                };
                if any_dollars {
                    let source = String::from_utf8_lossy(&self.source[open_at..self.at]);
                    self.tokens[opening]
                        .extra
                        .get_or_insert_with(Box::default)
                        .source = source;
                }
                return;
            }
            if c == b'\\' {
                self.advance();
                if self.at_end() {
                    break;
                }
                match self.scan_escape() {
                    Ok(c) => text.value.push(c),
                    Err(problem) => return self.illegal(problem, start),
                }
                text.prev = 0;
                continue;
            }
            if c == b'$' && self.peek_at(1) == b'{' {
                any_dollars |= !text.dollars.is_empty();
                let Text { value, dollars, .. } = text.take();
                if open_token.is_none() {
                    let kind = if tag.is_empty() {
                        TokenKind::StringStart
                    } else {
                        TokenKind::TaggedStringStart
                    };
                    open_token = Some(self.tokens.len());
                    let extra = Extra {
                        tag,
                        dollars,
                        ..Extra::default()
                    };
                    self.push_string(kind, value, start, None, extra);
                } else {
                    let extra = Extra {
                        dollars,
                        ..Extra::default()
                    };
                    self.push_string(TokenKind::StringPart, value, start, None, extra);
                }
                self.advance_by(2);
                if !self.scan_interpolation() {
                    return self.illegal("unterminated ${...} in a string; close it with }", open);
                }
                start = self.pos;
                continue;
            }
            if !self.take_text(&mut text, tag.is_empty()) {
                return self.illegal(NOT_UTF8, open);
            }
        }
        self.illegal("unterminated string; close it with \"", open);
    }

    /// Reads an escape after its backslash.
    fn scan_escape(&mut self) -> Result<char, String> {
        let escape = self.peek();
        self.advance();
        if escape == b'u' {
            if self.peek() != b'{' {
                return Err("\\u escape requires braces, e.g. \\u{1F600}".into());
            }
            self.advance();
            let start = self.at;
            while !self.at_end() && self.peek() != b'}' {
                self.advance();
            }
            let hex = String::from_utf8_lossy(&self.source[start..self.at]);
            if self.at_end() {
                return Err("unterminated \\u{...} escape".into());
            }
            self.advance();
            return decode_unicode_escape(&hex);
        }
        if escape == b'$' && self.peek() == b'{' {
            // `\${` writes a literal `${`; only that pair needs escaping.
            return Ok('$');
        }
        decode_escape(escape).ok_or_else(|| format!("invalid escape \\{}", char::from(escape)))
    }

    /// Scans the tokens of a `${...}` past its closing brace. False when the
    /// source ends first.
    fn scan_interpolation(&mut self) -> bool {
        self.interpolations += 1;
        let closed = self.scan_to_closing_brace();
        self.interpolations -= 1;
        closed
    }

    fn scan_to_closing_brace(&mut self) -> bool {
        // The parser refuses what nests this deep, so the rest is passed over.
        if self.interpolations > MAX_DEPTH {
            self.advance_by(self.source.len() - self.at);
        }
        let mut depth = 1;
        while !self.at_end() {
            let pos = self.pos;
            match self.peek() {
                b'{' => {
                    depth += 1;
                    self.push(TokenKind::LBrace, "{", pos);
                    self.advance();
                }
                b'}' => {
                    depth -= 1;
                    self.advance();
                    if depth == 0 {
                        return true;
                    }
                    self.push(TokenKind::RBrace, "}", pos);
                }
                _ => self.scan_token(),
            }
        }
        false
    }

    /// Scans a triple-quoted string. Its only escape is `\${`. The lines lose
    /// the smallest indentation among them, the closing delimiter's line
    /// included.
    fn scan_triple(&mut self, tag: &'s str) {
        let pos = self.pos;
        let strip_prompts = self.in_prompted_line;
        self.advance_by(3);
        self.skip_opening_line_end(strip_prompts);

        let mut pieces: Vec<Piece<'s>> = Vec::new();
        let mut text = Text::default();
        while !self.at_end() {
            let c = self.peek();
            if c == b'"' && self.peek_at(1) == b'"' && self.peek_at(2) == b'"' {
                self.advance_by(3);
                let end = Pos::new(self.pos.line, self.pos.col - 1);
                let Text { value, dollars, .. } = text;
                pieces.push(Piece::Text {
                    text: value,
                    dollars,
                });
                return self.push_triple(pieces, tag, pos, end);
            }
            if c == b'\\' && self.peek_at(1) == b'$' && self.peek_at(2) == b'{' {
                text.value.push_str("${");
                text.prev = 0;
                self.advance_by(3);
                continue;
            }
            if c == b'$' && self.peek_at(1) == b'{' {
                let Text { value, dollars, .. } = text.take();
                pieces.push(Piece::Text {
                    text: value,
                    dollars,
                });
                self.advance_by(2);
                let before = self.tokens.len();
                if !self.scan_interpolation() {
                    self.tokens.truncate(before);
                    return self.illegal(
                        "unterminated ${...} in a triple-quoted string; close it with }",
                        pos,
                    );
                }
                pieces.push(Piece::Tokens(self.tokens.split_off(before)));
                continue;
            }
            if c == b'\r' && self.peek_at(1) == b'\n' {
                self.advance();
                continue;
            }
            if !self.take_text(&mut text, tag.is_empty()) {
                return self.illegal(NOT_UTF8, pos);
            }
            if strip_prompts && c == b'\n' {
                self.skip_prompt();
            }
        }
        self.push_illegal(text.value, UNTERMINATED_TRIPLE, pos);
    }

    /// Yields the tokens of a triple-quoted string, its lines' indentation
    /// removed.
    fn push_triple(&mut self, mut pieces: Vec<Piece<'s>>, tag: &'s str, pos: Pos, end: Pos) {
        let mut whole = String::new();
        for piece in &pieces {
            if let Piece::Text { text, .. } = piece {
                whole.push_str(text);
            }
        }
        let indent = min_indent(&whole);
        if let Some(Piece::Text { text, .. }) = pieces.last_mut() {
            text.truncate(before_closing(text).len());
        }
        let tagged = !tag.is_empty();
        let count = pieces.len();
        // Whether the next text starts a line, so that its indentation goes.
        let mut at_line_start = true;
        for (i, piece) in pieces.into_iter().enumerate() {
            let (text, dollars) = match piece {
                Piece::Text { text, dollars } => (text, dollars),
                Piece::Tokens(tokens) => {
                    self.tokens.extend(tokens);
                    at_line_start = false;
                    continue;
                }
            };
            let kind = match (i, count, tagged) {
                (0, 1, false) => TokenKind::TripleStringLit,
                (0, 1, true) => TokenKind::TaggedTripleStringLit,
                (0, _, false) => TokenKind::TripleStringStart,
                (0, _, true) => TokenKind::TaggedTripleStringStart,
                _ if i + 1 == count => TokenKind::TripleStringEnd,
                _ => TokenKind::TripleStringPart,
            };
            let mut extra = Extra {
                dollars,
                ..Extra::default()
            };
            if i == 0 {
                extra.tag = tag;
                extra.indent = indent.len() as u32;
            }
            let value = strip_indent(&text, &indent, at_line_start);
            self.push_string(kind, value, pos, Some(end), extra);
            at_line_start = text.ends_with('\n');
        }
    }

    /// Steps over the line end right after a string's opening delimiter, and
    /// over the next line's `//!` when the string is in an attached test.
    fn skip_opening_line_end(&mut self, strip_prompts: bool) {
        if self.peek() == b'\r' && self.peek_at(1) == b'\n' {
            self.advance();
        }
        if self.peek() == b'\n' {
            self.advance();
            if strip_prompts {
                self.skip_prompt();
            }
        }
    }

    /// Steps over a `//!` that starts the line and one blank after it.
    fn skip_prompt(&mut self) {
        let rest = &self.source[self.at..];
        let blanks = rest
            .iter()
            .take_while(|&&b| matches!(b, b' ' | b'\t' | b'\r'))
            .count();
        if !rest[blanks..].starts_with(b"//!") {
            return;
        }
        self.advance_by(blanks + 3);
        if matches!(self.peek(), b' ' | b'\t') {
            self.advance();
        }
    }

    /// Moves the character at the cursor into `out`. False when the bytes
    /// there are not UTF-8.
    fn take_char(&mut self, out: &mut String) -> bool {
        let first = self.peek();
        if first.is_ascii() {
            out.push(char::from(first));
            self.advance();
            return true;
        }
        let rest = &self.source[self.at..];
        let size = match first {
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            _ => 4,
        };
        let Some(Ok(c)) = rest.get(..size).map(std::str::from_utf8) else {
            return false;
        };
        out.push_str(c);
        self.advance_by(size);
        true
    }

    /// [`Lexer::take_char`] into a string's text, noting a `$name`.
    fn take_text(&mut self, text: &mut Text, note_dollars: bool) -> bool {
        let c = self.peek();
        if c == b'$' && note_dollars {
            self.note_dollar(text);
        }
        text.prev = if c.is_ascii() { c } else { 0 };
        self.take_char(&mut text.value)
    }

    /// Records the `$name` at the cursor, if one is there. A `$` after a `$`,
    /// a `{` or a backslash is text its writer meant.
    fn note_dollar(&self, text: &mut Text) {
        if matches!(text.prev, b'$' | b'{' | b'\\') || !is_ident_start(self.peek_at(1)) {
            return;
        }
        let name = self.source[self.at + 1..]
            .iter()
            .take_while(|&&b| is_ident_part(b));
        text.dollars.push(DollarRef {
            name: name.map(|&b| char::from(b)).collect(),
            pos: self.pos,
        });
    }

    fn scan_codepoint(&mut self) {
        let pos = self.pos;
        let open = self.at;
        self.advance();
        while !self.at_end() && self.peek() != b'\n' && self.peek() != b'\'' {
            if self.peek() == b'\\' && !matches!(self.source.get(self.at + 1), None | Some(b'\n')) {
                self.advance();
            }
            self.advance();
        }
        if self.at_end() || self.peek() != b'\'' {
            let text = self.text(open, self.at);
            return self.push_illegal(text, "unterminated codepoint literal; close it with '", pos);
        }
        let body = self.text(open + 1, self.at);
        self.advance();
        match decode_codepoint(&body) {
            Ok(_) => self.push(TokenKind::CodepointLit, body, pos),
            Err(problem) => {
                let text = self.text(open, self.at);
                self.push_illegal(text, problem, pos);
            }
        }
    }

    // --- Numbers ---

    fn scan_number(&mut self) {
        let (start, pos) = (self.at, self.pos);
        if self.peek() == b'0' {
            let digit: Option<fn(u8) -> bool> = match self.peek_at(1) {
                b'x' | b'X' => Some(|b| b.is_ascii_hexdigit()),
                b'b' | b'B' => Some(|b| matches!(b, b'0' | b'1')),
                b'o' | b'O' => Some(|b| matches!(b, b'0'..=b'7')),
                _ => None,
            };
            if let Some(digit) = digit {
                self.advance_by(2);
                self.skip_digits(digit);
                let problem = "a percent literal is written in base 10, as in `250%`";
                return self.finish_number(TokenKind::Int, problem, start, pos);
            }
        }
        let decimal: fn(u8) -> bool = |b| b.is_ascii_digit();
        let mut kind = TokenKind::Int;
        let mut percent_problem = "";
        self.skip_digits(decimal);
        if self.peek() == b'.' && self.peek_at(1).is_ascii_digit() {
            kind = TokenKind::Float;
            self.advance();
            self.skip_digits(decimal);
        }
        if matches!(self.peek(), b'e' | b'E') {
            kind = TokenKind::Float;
            percent_problem =
                "a percent literal has no exponent: write the number in full before the `%`";
            self.advance();
            if matches!(self.peek(), b'+' | b'-') {
                self.advance();
            }
            self.skip_digits(decimal);
        } else if matches!(self.peek(), b'd' | b'D') && !is_ident_part(self.peek_at(1)) {
            // `1.50d` is a Decimal; `1.50days` is a number and a name.
            self.advance();
            return self.push_number(TokenKind::Decimal, "", start, pos);
        }
        self.finish_number(kind, percent_problem, start, pos);
    }

    fn skip_digits(&mut self, digit: fn(u8) -> bool) {
        while digit(self.peek()) || self.peek() == b'_' {
            self.advance();
        }
    }

    /// Ends the number that starts at `start`, taking in a `%` right after
    /// it. `percent_problem` says why this number cannot be a percent.
    fn finish_number(
        &mut self,
        kind: TokenKind,
        percent_problem: &'static str,
        start: usize,
        pos: Pos,
    ) {
        if self.peek() == b'%' {
            self.advance();
            self.push_number(TokenKind::Percent, percent_problem, start, pos);
        } else {
            self.push_number(kind, "", start, pos);
        }
    }

    fn push_number(&mut self, kind: TokenKind, problem: &'static str, start: usize, pos: Pos) {
        let text = self.text(start, self.at);
        let problem = if problem.is_empty() {
            leading_zero_problem(kind, &text).map(Cow::Owned)
        } else {
            Some(Cow::Borrowed(problem))
        };
        match problem {
            Some(problem) => self.push_illegal(text, problem, pos),
            None => self.push(kind, text, pos),
        }
    }

    // --- Names ---

    fn scan_identifier(&mut self) {
        let (start, pos) = (self.at, self.pos);
        while is_ident_part(self.peek()) {
            self.advance();
        }
        let source = self.source;
        let word = |end: usize| std::str::from_utf8(&source[start..end]).unwrap_or("");
        let mut name = word(self.at);
        if let Some(kind) = keyword_kind(name) {
            return self.push(kind, name, pos);
        }
        if self.peek() == b'?' && takes_question_mark(name) {
            self.advance();
            name = word(self.at);
        }
        if name == "_" {
            return self.push(TokenKind::Underscore, name, pos);
        }
        if !name.starts_with(|c: char| c.is_ascii_uppercase()) {
            return self.push(TokenKind::Ident, name, pos);
        }
        // A string right after a type's name is a literal of that type.
        match self.peek() {
            b'`' => self.scan_raw(name),
            b'"' => self.scan_string(name),
            _ => self.push(TokenKind::TypeIdent, name, pos),
        }
    }

    // --- Operators ---

    fn scan_operator(&mut self, c: u8) {
        use TokenKind::*;
        let pos = self.pos;
        let (second, third) = (self.peek_at(1), self.peek_at(2));
        let (kind, text) = match (c, second, third) {
            (b'-', b'>', _) => (Arrow, "->"),
            (b'&', b'&', b'&') => (BitAnd, "&&&"),
            (b'!', b'=', _) => (BangEq, "!="),
            (b'=', b'>', _) => (FatArrow, "=>"),
            (b'=', b'=', _) => (EqEq, "=="),
            (b'<', b'<', b'<') => (Shl, "<<<"),
            (b'<', b'=', _) => (LtEq, "<="),
            (b'>', b'=', _) => (GtEq, ">="),
            (b'|', b'|', b'|') => (BitOr, "|||"),
            (b'|', b'>', _) => (Pipe, "|>"),
            (b'.', b'.', b'=') => (DotDotEq, "..="),
            (b'.', b'.', _) => (DotDot, ".."),
            (b':', b':', _) => (ColonColon, "::"),
            (b'^', b'^', b'^') => (BitXor, "^^^"),
            (b'~', b'~', b'~') => (BitNot, "~~~"),
            (b'&', ..) => return self.scan_ampersand(),
            (b'<', b'<', _) => {
                self.advance_by(2);
                let problem = "Nomi spells shift left `<<<`: write `a <<< n`, not `a << n`";
                return self.push_illegal("<<", problem, pos);
            }
            (b'?', ..) => {
                self.advance();
                return self.push_illegal("?", QUESTION_PROBLEM, pos);
            }
            (b'!', ..) => {
                self.advance();
                return self.push_illegal("!", BANG_PROBLEM, pos);
            }
            (b';', ..) => {
                self.advance();
                return self.push_illegal(";", SEMICOLON_PROBLEM, pos);
            }
            (b'~', ..) => {
                self.advance();
                return self.push_illegal("~", "Nomi spells bitwise not `~~~`: write `~~~n`", pos);
            }
            (b'+', ..) => (Plus, "+"),
            (b'-', ..) => (Minus, "-"),
            (b'*', ..) => (Star, "*"),
            (b'/', ..) => (Slash, "/"),
            (b'%', ..) => (PercentSign, "%"),
            (b'=', ..) => (Eq, "="),
            (b'<', ..) => (Lt, "<"),
            (b'>', ..) => (Gt, ">"),
            (b'|', ..) => (Bar, "|"),
            (b'.', ..) => (Dot, "."),
            (b',', ..) => (Comma, ","),
            (b':', ..) => (Colon, ":"),
            (b'(', ..) => (LParen, "("),
            (b')', ..) => (RParen, ")"),
            (b'[', ..) => (LBracket, "["),
            (b']', ..) => (RBracket, "]"),
            (b'{', ..) => (LBrace, "{"),
            (b'}', ..) => (RBrace, "}"),
            (b'@', ..) => (At, "@"),
            (b'#', ..) => (Hash, "#"),
            (b'^', ..) => (Caret, "^"),
            // One token for each byte, as the character of that number.
            _ => {
                self.advance();
                return self.push(Illegal, char::from(c).to_string(), pos);
            }
        };
        self.advance_by(text.len());
        self.push(kind, text, pos);
    }

    /// Scans a `&` that starts no `&&&`: `&&` with an error of its own, or
    /// one `&` with the digits after it.
    fn scan_ampersand(&mut self) {
        let (start, pos) = (self.at, self.pos);
        self.advance();
        if self.peek() == b'&' {
            self.advance();
            let problem = "Nomi spells logical and `and`: write `a and b`, not `a && b`";
            return self.push_illegal("&&", problem, pos);
        }
        while self.peek().is_ascii_digit() {
            self.advance();
        }
        let extra = Extra {
            problem: AMPERSAND_PROBLEM.into(),
            code: AMPERSAND_CODE,
            ..Extra::default()
        };
        let text = self.text(start, self.at);
        self.push_with(TokenKind::Illegal, text, pos, None, extra);
    }

    // --- The cursor and the tokens ---

    fn at_end(&self) -> bool {
        self.at >= self.source.len()
    }

    /// The byte at the cursor, or 0 at the end of the source.
    fn peek(&self) -> u8 {
        self.peek_at(0)
    }

    fn peek_at(&self, offset: usize) -> u8 {
        self.source.get(self.at + offset).copied().unwrap_or(0)
    }

    fn advance(&mut self) {
        match self.source.get(self.at) {
            None => return,
            Some(b'\n') => self.pos = Pos::new(self.pos.line + 1, 1),
            Some(_) => self.pos.col += 1,
        }
        self.at += 1;
    }

    fn advance_by(&mut self, bytes: usize) {
        for _ in 0..bytes {
            self.advance();
        }
    }

    fn text(&self, start: usize, end: usize) -> Cow<'s, str> {
        String::from_utf8_lossy(&self.source[start..end])
    }

    fn push(&mut self, kind: TokenKind, text: impl Into<Cow<'s, str>>, pos: Pos) {
        self.tokens.push(Token::new(kind, text, pos));
    }

    fn push_with(
        &mut self,
        kind: TokenKind,
        text: impl Into<Cow<'s, str>>,
        pos: Pos,
        end: Option<Pos>,
        extra: Extra<'s>,
    ) {
        let extra = (extra != Extra::default()).then(|| Box::new(extra));
        self.tokens.push(Token {
            kind,
            text: text.into(),
            pos,
            end,
            extra,
        });
    }

    fn push_string(
        &mut self,
        kind: TokenKind,
        value: String,
        pos: Pos,
        end: Option<Pos>,
        extra: Extra<'s>,
    ) {
        self.push_with(kind, value, pos, end, extra);
    }

    fn push_illegal(
        &mut self,
        text: impl Into<Cow<'s, str>>,
        problem: impl Into<Cow<'static, str>>,
        pos: Pos,
    ) {
        let extra = Extra {
            problem: problem.into(),
            ..Extra::default()
        };
        self.push_with(TokenKind::Illegal, text, pos, None, extra);
    }

    /// Ends a string at a mistake in it: the token's text is the problem.
    fn illegal(&mut self, problem: impl Into<Cow<'static, str>>, pos: Pos) {
        let problem = problem.into();
        self.push_illegal(problem.clone(), problem, pos);
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_part(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Whether a line that starts with `rest` goes on with the expression above
/// it: with a pipe, a closing delimiter, or a binary operator that starts no
/// expression.
fn continues_expression(rest: &[u8]) -> bool {
    const OPERATORS: [&[u8]; 9] = [b"|>", b")", b"]", b"==", b"!=", b"<", b">", b"&&&", b"|||"];
    if OPERATORS.iter().any(|op| rest.starts_with(op)) || rest.starts_with(b"^^^") {
        return true;
    }
    let word = rest.iter().take_while(|&&b| is_ident_part(b)).count();
    matches!(&rest[..word], b"and" | b"or" | b"is" | b"in" | b"where")
}

/// The problem of a number that starts with a zero and another digit.
fn leading_zero_problem(kind: TokenKind, text: &str) -> Option<String> {
    let rest = text.strip_prefix('0')?;
    let rest = rest.strip_prefix('_').unwrap_or(rest);
    if !rest.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let plain = text.replace('_', "");
    let mut digits = plain.trim_start_matches('0').to_string();
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        digits.insert(0, '0');
    }
    let mut problem = format!("a number has no leading zeros: write `{digits}`");
    if kind == TokenKind::Int && !digits.contains(['8', '9']) {
        problem.push_str(&format!(", or `0o{digits}` for octal"));
    }
    Some(problem)
}

fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// The text of `body`, which ends at a multi-line string's closing delimiter:
/// without its last line when the delimiter is alone on it.
fn before_closing(body: &str) -> &str {
    match body.rsplit_once('\n') {
        Some((text, last)) if indent_of(last) == last => text,
        _ => body,
    }
}

/// The smallest indentation among the lines of a string's body, blank ones
/// left out. The last line is the closing delimiter's and always counts.
fn min_indent(body: &str) -> String {
    let (lines, last) = match body.rfind('\n') {
        Some(at) => (&body[..at], &body[at + 1..]),
        None => ("", body),
    };
    let mut min = None;
    for line in lines.split('\n') {
        let indent = indent_of(line);
        if indent != line && min.is_none_or(|m: &str| indent.len() < m.len()) {
            min = Some(indent);
        }
    }
    let closing = indent_of(last);
    match min {
        Some(min) if min.len() <= closing.len() => min.to_string(),
        _ => closing.to_string(),
    }
}

/// `text` without `indent` at the start of each line, or as much of it as the
/// line has. The first line keeps its own when it does not start a line.
fn strip_indent(text: &str, indent: &str, at_line_start: bool) -> String {
    if indent.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if i == 0 && !at_line_start {
            out.push_str(line);
            continue;
        }
        let shared = line
            .bytes()
            .zip(indent.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        out.push_str(&line[shared..]);
    }
    out
}

/// Whether a line end after a token of this kind can end a statement. After
/// any other the expression goes on.
pub(crate) fn can_end_statement(kind: TokenKind) -> bool {
    use TokenKind::*;
    text_is_value(kind)
        || matches!(
            kind,
            Ident
                | TypeIdent
                | Int
                | Float
                | Decimal
                | Percent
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
                | Underscore
        )
}

/// Whether a token of this kind is a literal, or the end of one, whose text
/// is its value and not its source text.
pub fn text_is_value(kind: TokenKind) -> bool {
    use TokenKind::*;
    matches!(
        kind,
        StringLit
            | TripleStringLit
            | RawStringLit
            | RawTripleStringLit
            | TaggedStringLit
            | TaggedTripleStringLit
            | RawTaggedStringLit
            | RawTaggedTripleStringLit
            | StringEnd
            | TripleStringEnd
            | CodepointLit
    )
}
