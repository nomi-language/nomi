//! TOML as tokens, as BurntSushi/toml's lexer reads it (its lex.go), with its
//! error text. A mistake is met when the reader asks for the token it is in,
//! so what is wrong with the tokens before it is told of first.

use nomi_rt::Halt;
use nomi_text::quote::{quote, quote_char};

use crate::class;
use crate::text_tables::LETTERS;

/// What `take` answers at the end. A document holds none: it is a control
/// character, which TOML refuses.
const END: char = '\0';

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    End,
    /// A bare key, or a comment.
    Text,
    String,
    /// A string with a backslash in it.
    Escaped,
    /// A string in three double quotes.
    Lines,
    /// A string in three single quotes.
    RawLines,
    Bool,
    Integer,
    Float,
    Datetime,
    Array,
    ArrayEnd,
    /// The `[` of a table's header, and its `]`.
    Table,
    TableEnd,
    /// The `[[` of an array of tables' header, and its `]]`.
    Tables,
    TablesEnd,
    Key,
    /// The `=` after a key.
    KeyEnd,
    Comment,
    Inline,
    InlineEnd,
}

#[derive(Clone, Copy)]
pub(super) struct Token<'a> {
    pub(super) kind: Kind,
    pub(super) text: &'a str,
    /// Where it begins, in octets.
    pub(super) start: usize,
}

/// Why there is no value.
pub(super) enum Wrong {
    /// The document is wrong at an octet.
    At(usize, String),
    Halt(Halt),
}

/// What the lexer reads next.
#[derive(Clone, Copy)]
enum State {
    Top,
    TopEnd,
    TableStart,
    TableEnd,
    TablesEnd,
    TableName,
    TableNameEnd,
    BareName,
    QuotedName,
    KeyStart,
    KeyName,
    KeyEnd,
    Value,
    ArrayValue,
    ArrayValueEnd,
    InlineValue,
    InlineValueEnd,
    String,
    RawString,
    Lines,
    RawLines,
    Number,
    Comment,
}

pub(super) struct Lexer<'a> {
    text: &'a str,
    /// Where the token being read begins.
    start: usize,
    at: usize,
    /// Whether the end was taken, which `back` gives back.
    ended: bool,
    state: State,
    /// What to read after what is being read.
    after: Vec<State>,
}

type Step<'a> = Result<Option<Token<'a>>, Wrong>;

impl<'a> Lexer<'a> {
    pub(super) fn new(text: &'a str) -> Lexer<'a> {
        Lexer {
            text,
            start: 0,
            at: 0,
            ended: false,
            state: State::Top,
            after: Vec::new(),
        }
    }

    pub(super) fn next(&mut self) -> Result<Token<'a>, Wrong> {
        loop {
            if let Some(token) = self.step()? {
                return Ok(token);
            }
        }
    }

    fn step(&mut self) -> Step<'a> {
        match self.state {
            State::Top => self.top(),
            State::TopEnd => self.top_end(),
            State::TableStart => self.table_start(),
            State::TableEnd => self.end(Kind::TableEnd, State::TopEnd),
            State::TablesEnd => match self.take()? {
                ']' => self.end(Kind::TablesEnd, State::TopEnd),
                c => self.but_got("expected end of table array name delimiter ']'", c),
            },
            State::TableName => self.table_name(),
            State::TableNameEnd => {
                self.skip_blank()?;
                match self.take()? {
                    '.' => self.skip_to(State::TableName),
                    ']' => self.leave(),
                    c => self.but_got("expected '.' or ']' to end table name", c),
                }
            }
            State::BareName => {
                self.take_while(is_bare)?;
                self.finish(Kind::Text)
            }
            State::QuotedName => match self.take()? {
                '"' => self.skip_to(State::String),
                _ => self.skip_to(State::RawString),
            },
            State::KeyStart => self.key_start(),
            State::KeyName => self.key_name(),
            State::KeyEnd => self.key_end(),
            State::Value => self.value(),
            State::ArrayValue => match self.take()? {
                ' ' | '\t' | '\n' | '\r' => self.skip_to(State::ArrayValue),
                '#' => self.comment(State::ArrayValue),
                ',' => self.fail("unexpected comma"),
                ']' => self.close(Kind::ArrayEnd),
                _ => self.enter(State::Value, State::ArrayValueEnd),
            },
            State::ArrayValueEnd => match self.take()? {
                ' ' | '\t' | '\n' | '\r' => self.skip_to(State::ArrayValueEnd),
                '#' => self.comment(State::ArrayValueEnd),
                ',' => self.skip_to(State::ArrayValue),
                ']' => self.close(Kind::ArrayEnd),
                c => {
                    let got = char_or_end(c);
                    let why = "expected a comma (',') or array terminator (']')";
                    self.fail(format!("{why}, but got {got}"))
                }
            },
            State::InlineValue => match self.take()? {
                ' ' | '\t' | '\n' | '\r' => self.skip_to(State::InlineValue),
                '#' => self.comment(State::InlineValue),
                ',' => self.fail("unexpected comma"),
                '}' => self.close(Kind::InlineEnd),
                _ => self.enter(State::KeyStart, State::InlineValueEnd),
            },
            State::InlineValueEnd => self.inline_value_end(),
            State::String => self.string(),
            State::RawString => self.raw_string(),
            State::Lines => self.lines(),
            State::RawLines => self.raw_lines(),
            State::Number => self.number(),
            State::Comment => {
                self.take_while(|c| !matches!(c, '\n' | '\r' | END))?;
                self.finish(Kind::Text)
            }
        }
    }

    // What is read.

    /// The next character, or `END`. A control character is refused, and so is
    /// a `\r` that no `\n` follows.
    fn take(&mut self) -> Result<char, Wrong> {
        let mut rest = self.text[self.at..].chars();
        let Some(c) = rest.next() else {
            self.ended = true;
            return Ok(END);
        };
        let refused = match c {
            '\t' | '\n' => false,
            '\r' => rest.next() != Some('\n'),
            _ => c.is_ascii_control(),
        };
        if refused {
            let code = u32::from(c);
            let why = format!("TOML files cannot contain control characters: '0x{code:02x}'");
            return Err(Wrong::At(self.at.saturating_sub(1), why));
        }
        self.at += c.len_utf8();
        Ok(c)
    }

    /// Gives back the last character taken.
    fn back(&mut self) {
        if self.ended {
            self.ended = false;
        } else {
            let last = self.text[..self.at].chars().next_back();
            self.at -= last.map_or(0, char::len_utf8);
        }
    }

    fn peek(&mut self) -> Result<char, Wrong> {
        let c = self.take()?;
        self.back();
        Ok(c)
    }

    fn accept(&mut self, wanted: char) -> Result<bool, Wrong> {
        let found = self.take()? == wanted;
        if !found {
            self.back();
        }
        Ok(found)
    }

    /// Takes the characters `wanted` says yes to. It says no to `END`.
    fn take_while(&mut self, wanted: fn(char) -> bool) -> Result<(), Wrong> {
        while wanted(self.take()?) {}
        self.back();
        Ok(())
    }

    fn skip_blank(&mut self) -> Result<(), Wrong> {
        self.take_while(is_blank)?;
        self.start = self.at;
        Ok(())
    }

    /// What of the token was taken.
    fn current(&self) -> &'a str {
        &self.text[self.start..self.at]
    }

    // What is done with it.

    fn emit(&mut self, kind: Kind) -> Step<'a> {
        let (text, start) = (self.current(), self.start);
        self.start = self.at;
        Ok(Some(Token { kind, text, start }))
    }

    /// Ends a token, with `state` next.
    fn end(&mut self, kind: Kind, state: State) -> Step<'a> {
        self.state = state;
        self.emit(kind)
    }

    /// Ends a token, with what is around it next.
    fn finish(&mut self, kind: Kind) -> Step<'a> {
        self.leave()?;
        self.emit(kind)
    }

    /// Ends an array or an inline table.
    fn close(&mut self, kind: Kind) -> Step<'a> {
        self.start = self.at;
        self.finish(kind)
    }

    /// Ends a string at its closing quotes, `quotes` octets of them, which are
    /// taken and are no part of it.
    fn close_string(&mut self, kind: Kind, quotes: usize) -> Step<'a> {
        let text = &self.text[self.start..self.at - quotes];
        let start = self.start;
        self.start = self.at;
        self.leave()?;
        Ok(Some(Token { kind, text, start }))
    }

    fn go(&mut self, state: State) -> Step<'a> {
        self.state = state;
        Ok(None)
    }

    /// Drops what was taken.
    fn skip_to(&mut self, state: State) -> Step<'a> {
        self.start = self.at;
        self.go(state)
    }

    /// Reads the last character again as the start of `state`, and then what
    /// is `after` it.
    fn enter(&mut self, state: State, after: State) -> Step<'a> {
        self.back();
        self.after.push(after);
        self.go(state)
    }

    fn leave(&mut self) -> Step<'a> {
        match self.after.pop() {
            Some(state) => self.go(state),
            None => Err(Wrong::Halt(Halt::malformed("TOML that ends nothing"))),
        }
    }

    fn comment(&mut self, after: State) -> Step<'a> {
        self.start = self.at;
        self.after.push(after);
        self.end(Kind::Comment, State::Comment)
    }

    /// The token is wrong, or the end is.
    fn fail(&self, why: impl Into<String>) -> Step<'a> {
        let at = match self.ended {
            true => self.at.saturating_sub(1),
            false => self.start,
        };
        Err(Wrong::At(at, why.into()))
    }

    /// The last character taken is wrong, or the end is.
    fn fail_at_last(&self, why: impl Into<String>) -> Step<'a> {
        Err(Wrong::At(self.at.saturating_sub(1), why.into()))
    }

    fn but_got(&self, why: &str, c: char) -> Step<'a> {
        self.fail(format!("{why}, but got {} instead", quote_char(c)))
    }

    // The states.

    fn top(&mut self) -> Step<'a> {
        match self.take()? {
            ' ' | '\t' | '\n' | '\r' => self.skip_to(State::Top),
            '#' => self.comment(State::Top),
            '[' => self.go(State::TableStart),
            END => self.end(Kind::End, State::Top),
            _ => self.enter(State::KeyStart, State::TopEnd),
        }
    }

    fn top_end(&mut self) -> Step<'a> {
        match self.take()? {
            '#' => self.comment(State::Top),
            ' ' | '\t' => Ok(None),
            '\n' | '\r' => self.skip_to(State::Top),
            END => self.end(Kind::End, State::Top),
            c => {
                let why = "expected a top-level item to end with a newline, comment, or EOF";
                self.but_got(why, c)
            }
        }
    }

    fn table_start(&mut self) -> Step<'a> {
        let (kind, after) = match self.accept('[')? {
            true => (Kind::Tables, State::TablesEnd),
            false => (Kind::Table, State::TableEnd),
        };
        self.after.push(after);
        self.end(kind, State::TableName)
    }

    fn table_name(&mut self) -> Step<'a> {
        self.skip_blank()?;
        let name = match self.peek()? {
            ']' | END => {
                return self.fail("unexpected end of table name (table names cannot be empty)");
            }
            '.' => {
                return self.fail("unexpected table separator (table names cannot be empty)");
            }
            '"' | '\'' => State::QuotedName,
            _ => State::BareName,
        };
        self.after.push(State::TableNameEnd);
        self.go(name)
    }

    fn key_start(&mut self) -> Step<'a> {
        self.skip_blank()?;
        match self.peek()? {
            '=' | END => self.fail("unexpected '=': key name appears blank"),
            '.' => self.fail("unexpected '.': keys cannot start with a '.'"),
            _ => self.end(Kind::Key, State::KeyName),
        }
    }

    fn key_name(&mut self) -> Step<'a> {
        self.skip_blank()?;
        let name = match self.peek()? {
            '=' | END => return self.fail("unexpected '='"),
            '.' => return self.fail("unexpected '.'"),
            '"' | '\'' => State::QuotedName,
            _ => State::BareName,
        };
        self.after.push(State::KeyEnd);
        self.go(name)
    }

    fn key_end(&mut self) -> Step<'a> {
        self.skip_blank()?;
        match self.take()? {
            '.' => self.skip_to(State::KeyName),
            '=' => self.end(Kind::KeyEnd, State::Value),
            END => self.fail("unexpected EOF; expected key separator '='"),
            c => {
                let got = quote_char(c);
                let why = format!("expected '.' or '=', but got {got} instead");
                match c {
                    '\n' => self.fail_at_last(why),
                    _ => self.fail(why),
                }
            }
        }
    }

    fn value(&mut self) -> Step<'a> {
        let c = self.take()?;
        match c {
            ' ' | '\t' => return self.skip_to(State::Value),
            '0'..='9' => {
                self.back();
                return self.go(State::Number);
            }
            '[' | '{' => {
                self.start = self.at;
                return match c {
                    '[' => self.end(Kind::Array, State::ArrayValue),
                    _ => self.end(Kind::Inline, State::InlineValue),
                };
            }
            '"' | '\'' => {
                let (one, three) = match c {
                    '"' => (State::String, State::Lines),
                    _ => (State::RawString, State::RawLines),
                };
                if self.accept(c)? {
                    if self.accept(c)? {
                        return self.skip_to(three);
                    }
                    self.back();
                }
                return self.skip_to(one);
            }
            '.' => return self.fail("floats must start with a digit, not '.'"),
            'i' | 'n' => {
                let infinite = self.accept('n')? && self.accept('f')?;
                if infinite || (self.accept('a')? && self.accept('n')?) {
                    return self.finish(Kind::Float);
                }
            }
            '-' | '+' => return self.signed_number(),
            _ => {}
        }
        if is_letter(c) {
            self.back();
            return self.boolean();
        }
        match c {
            END => self.fail("unexpected EOF; expected value"),
            '\n' => self.fail_at_last("expected value but found '\\n' instead"),
            _ => {
                let found = quote_char(c);
                self.fail(format!("expected value but found {found} instead"))
            }
        }
    }

    fn boolean(&mut self) -> Step<'a> {
        let start = self.at;
        self.take_while(is_letter)?;
        match &self.text[start..self.at] {
            "true" | "false" => self.finish(Kind::Bool),
            word => {
                let word = quote(word.as_bytes());
                self.fail(format!("expected value but found {word} instead"))
            }
        }
    }

    fn inline_value_end(&mut self) -> Step<'a> {
        match self.take()? {
            ' ' | '\t' | '\n' | '\r' => self.skip_to(State::InlineValueEnd),
            '#' => self.comment(State::InlineValueEnd),
            ',' => {
                self.start = self.at;
                self.skip_blank()?;
                match self.peek()? {
                    '}' => self.go(State::InlineValueEnd),
                    _ => self.go(State::InlineValue),
                }
            }
            '}' => self.close(Kind::InlineEnd),
            c => {
                let got = char_or_end(c);
                let why = "expected a comma or an inline table terminator '}'";
                self.fail(format!("{why}, but got {got} instead"))
            }
        }
    }

    fn string(&mut self) -> Step<'a> {
        let mut kind = Kind::String;
        loop {
            match self.take()? {
                END => return self.fail("unexpected EOF; expected '\"'"),
                '\n' | '\r' => return self.fail_at_last("strings cannot contain newlines"),
                '\\' => {
                    self.escape()?;
                    kind = Kind::Escaped;
                }
                '"' => return self.close_string(kind, 1),
                _ => {}
            }
        }
    }

    fn raw_string(&mut self) -> Step<'a> {
        loop {
            match self.take()? {
                END => return self.fail("unexpected EOF; expected \"'\""),
                '\n' | '\r' => return self.fail_at_last("strings cannot contain newlines"),
                '\'' => return self.close_string(Kind::String, 1),
                _ => {}
            }
        }
    }

    fn lines(&mut self) -> Step<'a> {
        loop {
            match self.take()? {
                END => return self.fail("unexpected EOF; expected '\"\"\"'"),
                '\\' => {
                    if !matches!(self.take()?, '\n' | '\r') {
                        self.back();
                        self.escape()?;
                    }
                }
                '"' if self.three('"')? => {
                    let text = self.current();
                    if self.peek()? != '"' {
                        return self.close_string(Kind::Lines, 3);
                    }
                    if text.ends_with("\"\"\"\"\"") && !text.ends_with("\\\"\"\"\"\"") {
                        return self.fail("unexpected '\"\"\"\"\"\"'");
                    }
                    self.back();
                    self.back();
                }
                _ => {}
            }
        }
    }

    fn raw_lines(&mut self) -> Step<'a> {
        loop {
            match self.take()? {
                END => return self.fail("unexpected EOF; expected \"'''\""),
                '\'' if self.three('\'')? => {
                    if self.peek()? != '\'' {
                        return self.close_string(Kind::RawLines, 3);
                    }
                    if self.current().ends_with("'''''") {
                        return self.fail("unexpected \"''''''\"");
                    }
                    self.back();
                    self.back();
                }
                _ => {}
            }
        }
    }

    /// Whether two more of a quote that was taken follow it, which are then
    /// taken too.
    fn three(&mut self, quote: char) -> Result<bool, Wrong> {
        if !self.accept(quote)? {
            return Ok(false);
        }
        let found = self.accept(quote)?;
        if !found {
            self.back();
        }
        Ok(found)
    }

    /// Reads what follows a backslash.
    fn escape(&mut self) -> Result<(), Wrong> {
        let (count, name) = match self.take()? {
            'e' | 'b' | 't' | 'n' | 'f' | 'r' | '"' | ' ' | '\t' | '\\' => return Ok(()),
            'x' => (2, "two hexadecimal digits after '\\x'"),
            'u' => (4, "four hexadecimal digits after '\\u'"),
            'U' => (8, "eight hexadecimal digits after '\\U'"),
            c => {
                return self
                    .fail(format!("invalid escape in string '\\{c}'"))
                    .map(drop)
            }
        };
        for _ in 0..count {
            if !self.take()?.is_ascii_hexdigit() {
                let got = quote(self.current().as_bytes());
                let why = format!("expected {name}, but got {got} instead");
                return self.fail(why).map(drop);
            }
        }
        Ok(())
    }

    /// Reads a number with no sign, or a date or a time.
    fn number(&mut self) -> Step<'a> {
        if self.take()? == '0' {
            let (name, digit): (&str, fn(char) -> bool) = match self.take()? {
                'b' => ("a binary", |c| matches!(c, '0' | '1')),
                'o' => ("an octal", |c| matches!(c, '0'..='7')),
                'x' => ("a hexadecimal", |c| c.is_ascii_hexdigit()),
                '-' | ':' => {
                    self.back();
                    return self.finish(Kind::Integer);
                }
                _ => {
                    self.back();
                    return self.number_or_date();
                }
            };
            let first = self.peek()?;
            if !digit(first) {
                let current = self.current();
                return self.fail(format!("not {name} number: '{current}{first}'"));
            }
            loop {
                let c = self.take()?;
                if !digit(c) && c != '_' {
                    self.back();
                    return self.finish(Kind::Integer);
                }
            }
        }
        self.number_or_date()
    }

    fn number_or_date(&mut self) -> Step<'a> {
        self.take_while(|c| c.is_ascii_digit())?;
        match self.take()? {
            '-' | ':' => {
                self.take_while(|c| {
                    let part = matches!(c, '-' | ':' | 'T' | 't' | ' ' | '.' | 'Z' | 'z' | '+');
                    part || c.is_ascii_digit()
                })?;
                let token = self.finish(Kind::Datetime)?;
                Ok(token.map(|token| Token {
                    text: token.text.trim(),
                    ..token
                }))
            }
            _ => {
                self.back();
                self.decimal()
            }
        }
    }

    /// Reads the rest of a number after its first digits.
    fn decimal(&mut self) -> Step<'a> {
        self.take_while(|c| c.is_ascii_digit() || c == '_')?;
        if !matches!(self.take()?, '.' | 'e' | 'E') {
            self.back();
            return self.finish(Kind::Integer);
        }
        self.take_while(|c| c.is_ascii_digit() || matches!(c, '_' | '.' | '-' | '+' | 'e' | 'E'))?;
        self.finish(Kind::Float)
    }

    /// Reads what follows a sign.
    fn signed_number(&mut self) -> Step<'a> {
        let c = self.take()?;
        let word = match c {
            'i' => ['n', 'f'],
            'n' => ['a', 'n'],
            '.' => return self.fail("floats must start with a digit, not '.'"),
            '0'..='9' => {
                let next = if c == '0' { self.peek()? } else { c };
                if matches!(next, 'b' | 'o' | 'x') {
                    let why = "cannot use sign with non-decimal numbers";
                    return self.fail(format!("{why}: '{}{next}'", self.current()));
                }
                return self.decimal();
            }
            _ => return self.fail(format!("expected a digit but got {}", quote_char(c))),
        };
        if !self.accept(word[0])? || !self.accept(word[1])? {
            return self.fail(format!("invalid float: '{}'", self.current()));
        }
        self.finish(Kind::Float)
    }
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

fn is_bare(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

fn is_letter(c: char) -> bool {
    match c.is_ascii() {
        true => c.is_ascii_alphabetic(),
        false => class(LETTERS, c).is_some(),
    }
}

fn char_or_end(c: char) -> String {
    match c {
        END => "end of file".into(),
        _ => format!("'{c}'"),
    }
}
