//! MessageFormat 2 messages (Unicode LDML Part 9): the data model, reading
//! and writing one (internal/mf2, syntax.go and print.go).

use std::fmt::{self, Display, Write};

use nomi_text::codepoint::{is_decimal_digit, is_letter, is_mark, is_other_symbol};

/// A message: its declarations, and then the one pattern it has or, when it
/// has selectors, the variants they choose from.
#[derive(Clone, Debug, Default)]
pub(crate) struct Message {
    pub declarations: Vec<Declaration>,
    /// The variables of `.match`.
    pub selectors: Vec<String>,
    pub variants: Vec<Variant>,
    pub pattern: Pattern,
}

/// `.input {$name ...}`, or `.local $name = {...}`.
#[derive(Clone, Debug)]
pub(crate) struct Declaration {
    pub local: bool,
    pub name: String,
    pub value: Expression,
}

/// One arm of a `.match`. A key that is `None` is `*`.
#[derive(Clone, Debug)]
pub(crate) struct Variant {
    pub keys: Vec<Option<String>>,
    pub pattern: Pattern,
}

pub(crate) type Pattern = Vec<Part>;

#[derive(Clone, Debug)]
pub(crate) enum Part {
    Text(String),
    Expression(Expression),
    /// It is written as nothing.
    Markup(Markup),
}

/// `{operand :function @attributes}`. It has an operand, a function or both.
#[derive(Clone, Debug)]
pub(crate) struct Expression {
    pub operand: Option<Operand>,
    pub function: Option<Function>,
    attributes: Vec<Attribute>,
}

#[derive(Clone, Debug)]
pub(crate) enum Operand {
    Variable(String),
    Literal(String),
}

/// `:name` with its options. The name has its namespace (`nomi:noun`).
#[derive(Clone, Debug)]
pub(crate) struct Function {
    pub name: String,
    pub options: Vec<(String, Operand)>,
}

/// `@name` or `@name=literal`, which Nomi reads nothing from.
type Attribute = (String, Option<String>);

/// `{#name}`, `{#name/}` or `{/name}`.
#[derive(Clone, Debug)]
pub(crate) struct Markup {
    form: MarkupForm,
    name: String,
    pub options: Vec<(String, Operand)>,
    attributes: Vec<Attribute>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum MarkupForm {
    Open,
    Standalone,
    Close,
}

impl Function {
    pub fn option(&self, name: &str) -> Option<&Operand> {
        let mut options = self.options.iter();
        options.find(|(key, _)| key == name).map(|(_, value)| value)
    }

    /// The value of an option that is given a literal.
    pub fn literal(&self, name: &str) -> Option<&str> {
        match self.option(name) {
            Some(Operand::Literal(value)) => Some(value),
            _ => None,
        }
    }
}

impl Message {
    /// Reads a message. The error is the first thing wrong with it.
    pub fn read(text: &str) -> Result<Message, String> {
        let mut reader = Reader { text, at: 0 };
        reader.space();
        if reader.sees(".") || reader.sees("{{") {
            return reader.complex();
        }
        Ok(Message {
            pattern: reader.pattern(false)?,
            ..Message::default()
        })
    }

    /// Whether two texts are one message, but for layout, quoting and the
    /// order of declarations. A text that does not read is only itself.
    pub fn same(a: &str, b: &str) -> bool {
        let sorted = |text| {
            let mut message = Message::read(text).ok()?;
            message.declarations.sort_by(|a, b| a.name.cmp(&b.name));
            Some(message.to_string())
        };
        a == b || sorted(a).is_some_and(|a| Some(a) == sorted(b))
    }

    /// Every expression, in the order of the text.
    pub fn expressions(&self) -> impl Iterator<Item = &Expression> {
        let variants = self.variants.iter().map(|variant| &variant.pattern);
        let parts = [&self.pattern].into_iter().chain(variants).flatten();
        let placeholders = parts.filter_map(|part| match part {
            Part::Expression(expression) => Some(expression),
            _ => None,
        });
        let declared = self.declarations.iter().map(|of| &of.value);
        declared.chain(placeholders)
    }
}

struct Reader<'a> {
    text: &'a str,
    /// Where the reader is, at the start of a character.
    at: usize,
}

type Read<T> = Result<T, String>;

fn wrong<T>(why: impl Into<String>) -> Read<T> {
    Err(why.into())
}

const ESCAPES: &str = "`\\` escapes only `\\`, `{`, `|` and `}`";

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn sees(&self, prefix: &str) -> bool {
        self.rest().starts_with(prefix)
    }

    fn eat(&mut self, prefix: &str) -> bool {
        let found = self.sees(prefix);
        self.at += if found { prefix.len() } else { 0 };
        found
    }

    fn expect(&mut self, prefix: &str, why: &str) -> Read<()> {
        if self.eat(prefix) {
            Ok(())
        } else {
            wrong(why)
        }
    }

    /// Skips white space and bidi marks, and answers whether there were any.
    fn space(&mut self) -> bool {
        let rest = self.rest();
        let after = rest.trim_start_matches(|c| is_space(c) || is_bidi(c));
        self.at += rest.len() - after.len();
        after.len() < rest.len()
    }

    fn complex(&mut self) -> Read<Message> {
        let mut message = Message::default();
        loop {
            self.space();
            if self.eat(".input") {
                message.declarations.push(self.input()?);
            } else if self.eat(".local") {
                message.declarations.push(self.local()?);
            } else if self.eat(".match") {
                self.matcher(&mut message)?;
                return Ok(message);
            } else if self.sees("{{") {
                message.pattern = self.quoted_pattern()?;
                self.space();
                if !self.rest().is_empty() {
                    return wrong("unexpected text after the message's `}}`");
                }
                return Ok(message);
            } else if self.eat(".") {
                let name = self.name()?;
                return wrong(format!(
                    "unknown keyword `.{name}`: a message declares with `.input` and `.local` and selects with `.match`"
                ));
            } else if self.rest().is_empty() {
                return wrong(
                    "a message with declarations ends with a pattern in `{{...}}` or a `.match`",
                );
            } else {
                return wrong("expected `.input`, `.local`, `.match` or `{{`");
            }
        }
    }

    fn input(&mut self) -> Read<Declaration> {
        self.space();
        if !self.sees("{") {
            return wrong(
                "`.input` is followed by an expression of a variable: `.input {$name :function}`",
            );
        }
        let value = self.expression()?;
        let Some(Operand::Variable(name)) = &value.operand else {
            return wrong("`.input` declares a variable: its expression starts with `$name`");
        };
        Ok(Declaration {
            local: false,
            name: name.clone(),
            value,
        })
    }

    fn local(&mut self) -> Read<Declaration> {
        if !self.space() {
            return wrong("expected a space after `.local`");
        }
        self.expect("$", "`.local` declares a variable: `.local $name = {...}`")?;
        let name = self.name()?;
        self.space();
        self.expect("=", &format!("expected `=` after `.local ${name}`"))?;
        self.space();
        if !self.sees("{") {
            return wrong("expected an expression in `{...}` after `=`");
        }
        Ok(Declaration {
            local: true,
            name,
            value: self.expression()?,
        })
    }

    fn matcher(&mut self, message: &mut Message) -> Read<()> {
        loop {
            let apart = self.space();
            if !self.eat("$") {
                break;
            }
            if !apart {
                return wrong("expected a space before the selector");
            }
            message.selectors.push(self.name()?);
        }
        if message.selectors.is_empty() {
            return wrong("`.match` is followed by the variables it selects on: `.match $count`");
        }
        while !self.rest().is_empty() {
            message.variants.push(self.variant()?);
            self.space();
        }
        if message.variants.is_empty() {
            return wrong("a `.match` has at least one variant: `* {{...}}`");
        }
        Ok(())
    }

    fn variant(&mut self) -> Read<Variant> {
        let mut keys = Vec::new();
        while !self.sees("{{") && !self.rest().is_empty() {
            let before = self.text[..self.at].chars().next_back();
            if !keys.is_empty() && !before.is_some_and(is_space) {
                return wrong("expected a space between keys");
            }
            keys.push(if self.eat("*") {
                None
            } else {
                let key = self.literal()?;
                Some(key.ok_or("expected a key: `*`, a name, a number or a `|quoted|` literal")?)
            });
            self.space();
        }
        if keys.is_empty() {
            return wrong("a variant starts with its keys: `one {{...}}`");
        }
        Ok(Variant {
            keys,
            pattern: self.quoted_pattern()?,
        })
    }

    fn quoted_pattern(&mut self) -> Read<Pattern> {
        self.expect("{{", "expected `{{`")?;
        let pattern = self.pattern(true)?;
        self.expect("}}", "expected `}}` to close the pattern")?;
        Ok(pattern)
    }

    /// Reads text and placeholders up to the end, or to `}}` when `quoted`.
    fn pattern(&mut self, quoted: bool) -> Read<Pattern> {
        let mut parts = Vec::new();
        let mut text = String::new();
        while let Some(c) = self.peek() {
            if quoted && self.sees("}}") {
                break;
            }
            match c {
                '\\' => text.push(self.escape()?),
                '{' => {
                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }
                    let inside = &self.rest()[1..];
                    let inside = inside.trim_start_matches(|c| is_space(c) || is_bidi(c));
                    parts.push(if inside.starts_with(['#', '/']) {
                        Part::Markup(self.markup()?)
                    } else {
                        Part::Expression(self.expression()?)
                    });
                }
                '}' => return wrong("unexpected `}`: write `\\}` to mean the character"),
                _ => {
                    text.push(c);
                    self.next();
                }
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        Ok(parts)
    }

    fn escape(&mut self) -> Read<char> {
        self.next();
        let escaped = self.next().filter(|c| matches!(c, '\\' | '{' | '|' | '}'));
        escaped.ok_or_else(|| ESCAPES.to_string())
    }

    fn markup(&mut self) -> Read<Markup> {
        self.next();
        self.space();
        let mut form = match self.next() {
            Some('/') => MarkupForm::Close,
            _ => MarkupForm::Open,
        };
        let name = self.identifier()?;
        let mut options = Vec::new();
        loop {
            let apart = self.space();
            if self.sees("}") || self.sees("/") || self.sees("@") {
                break;
            }
            if !apart {
                return wrong("expected a space before an option");
            }
            options.push(self.option()?);
        }
        let attributes = self.attributes()?;
        self.space();
        if form == MarkupForm::Open && self.eat("/") {
            form = MarkupForm::Standalone;
        }
        self.expect("}", "expected `}` to close the markup")?;
        Ok(Markup {
            form,
            name,
            options,
            attributes,
        })
    }

    fn expression(&mut self) -> Read<Expression> {
        self.next();
        self.space();
        let operand = if self.sees(":") {
            None
        } else {
            let operand = self.operand()?;
            Some(operand.ok_or("expected `$name`, a literal or `:function` in the expression")?)
        };
        let apart = self.space();
        let function = if self.sees(":") {
            if operand.is_some() && !apart {
                return wrong("expected a space before the function");
            }
            Some(self.function()?)
        } else {
            None
        };
        let attributes = self.attributes()?;
        self.space();
        if self.rest().is_empty() {
            return wrong("this `{` is not closed");
        }
        self.expect("}", "expected `}` to close the expression")?;
        Ok(Expression {
            operand,
            function,
            attributes,
        })
    }

    fn attributes(&mut self) -> Read<Vec<Attribute>> {
        let mut out = Vec::new();
        loop {
            let before = self.at;
            self.space();
            if !self.eat("@") {
                self.at = before;
                return Ok(out);
            }
            let name = self.identifier()?;
            let before = self.at;
            self.space();
            let value = if self.eat("=") {
                self.space();
                let value = self.literal()?;
                Some(value.ok_or("an attribute's value is a literal")?)
            } else {
                self.at = before;
                None
            };
            out.push((name, value));
        }
    }

    fn function(&mut self) -> Read<Function> {
        self.next();
        let name = self.identifier()?;
        let mut options = Vec::new();
        loop {
            let before = self.at;
            let apart = self.space();
            if !apart || self.sees("}") || self.sees("@") || self.rest().is_empty() {
                self.at = before;
                return Ok(Function { name, options });
            }
            options.push(self.option()?);
        }
    }

    fn option(&mut self) -> Read<(String, Operand)> {
        let name = self.identifier()?;
        self.space();
        self.expect("=", &format!("expected `=` after the option name `{name}`"))?;
        self.space();
        let value = self.operand()?;
        let value = value.ok_or("an option's value is a literal or a `$variable`")?;
        Ok((name, value))
    }

    /// Reads a variable or a literal, when one starts here.
    fn operand(&mut self) -> Read<Option<Operand>> {
        if self.eat("$") {
            return Ok(Some(Operand::Variable(self.name()?)));
        }
        Ok(self.literal()?.map(Operand::Literal))
    }

    /// `name` or `namespace:name`.
    fn identifier(&mut self) -> Read<String> {
        let mut name = self.name()?;
        if self.eat(":") {
            name = name + ":" + &self.name()?;
        }
        Ok(name)
    }

    fn name(&mut self) -> Read<String> {
        let rest = self.rest();
        if !rest.starts_with(starts_name) {
            return wrong("expected a name");
        }
        let end = rest.find(|c| !is_in_name(c)).unwrap_or(rest.len());
        self.at += end;
        Ok(rest[..end].to_string())
    }

    /// Reads a literal, quoted or not, when one starts here.
    fn literal(&mut self) -> Read<Option<String>> {
        if self.eat("|") {
            let mut text = String::new();
            loop {
                match self.peek() {
                    None => return wrong("this `|` literal is not closed"),
                    Some('\\') => text.push(self.escape()?),
                    Some(c) => {
                        self.next();
                        if c == '|' {
                            return Ok(Some(text));
                        }
                        text.push(c);
                    }
                }
            }
        }
        let rest = self.rest();
        if rest.starts_with(|c: char| c == '-' || c.is_ascii_digit()) {
            let end = number_end(rest).ok_or(
                "a number literal is `-?digits[.digits][e±digits]`; quote other text as `|...|`",
            )?;
            self.at += end;
            return Ok(Some(rest[..end].to_string()));
        }
        if !rest.starts_with(starts_name) {
            return Ok(None);
        }
        self.name().map(Some)
    }
}

/// Where the number literal that `s` starts with ends, when it starts with
/// one.
fn number_end(s: &str) -> Option<usize> {
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let some_digits = |s: &str| Some(digits(s)).filter(|n| *n > 0);
    let mut at = usize::from(s.starts_with('-'));
    let whole = some_digits(&s[at..])?;
    if whole > 1 && s[at..].starts_with('0') {
        return None;
    }
    at += whole;
    if s[at..].starts_with('.') {
        at += 1 + some_digits(&s[at + 1..])?;
    }
    if s[at..].starts_with(['e', 'E']) {
        at += 1;
        at += usize::from(s[at..].starts_with(['+', '-']));
        at += some_digits(&s[at..])?;
    }
    (!s[at..].starts_with(is_in_name)).then_some(at)
}

/// Whether a text is a number literal.
pub(crate) fn is_number(s: &str) -> bool {
    number_end(s) == Some(s.len())
}

fn is_name(s: &str) -> bool {
    s.starts_with(starts_name) && s.chars().all(is_in_name)
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{3000}')
}

fn is_bidi(c: char) -> bool {
    matches!(
        c,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2066}'..='\u{2069}'
    )
}

fn starts_name(c: char) -> bool {
    match c {
        '_' | 'a'..='z' | 'A'..='Z' => true,
        '\0'..='\x7f' | '\u{3000}' | char::REPLACEMENT_CHARACTER => false,
        // The numerals of the Han script, whose other characters are letters
        // or symbols.
        '\u{3007}' | '\u{3021}'..='\u{3029}' | '\u{3038}'..='\u{303a}' => true,
        _ => !is_bidi(c) && (c > '\u{ffff}' || is_letter(c) || is_mark(c) || is_other_symbol(c)),
    }
}

fn is_in_name(c: char) -> bool {
    starts_name(c)
        || matches!(c, '0'..='9' | '-' | '.' | '\u{b7}')
        || (!c.is_ascii() && is_decimal_digit(c))
}

/// A message's canonical text: a declaration and a variant each on a line of
/// its own, one space between the parts of an expression, and a literal
/// quoted only when it has to be. Two messages of one data model have one
/// text.
impl Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for declaration in &self.declarations {
            match declaration.local {
                true => write!(f, ".local ${} = ", declaration.name)?,
                false => f.write_str(".input ")?,
            }
            writeln!(f, "{}", declaration.value)?;
        }
        if self.selectors.is_empty() {
            // Text that starts as a declaration or with a space reads as part
            // of the message only in quotes.
            let quoted = !self.declarations.is_empty()
                || matches!(self.pattern.first(), Some(Part::Text(text))
                    if text.starts_with(|c| c == '.' || is_space(c)));
            return match quoted {
                true => write!(f, "{{{{{}}}}}", Shown(&self.pattern)),
                false => Shown(&self.pattern).fmt(f),
            };
        }
        f.write_str(".match")?;
        for selector in &self.selectors {
            write!(f, " ${selector}")?;
        }
        for variant in &self.variants {
            f.write_char('\n')?;
            for key in &variant.keys {
                match key {
                    None => f.write_str("* ")?,
                    Some(key) => write!(f, "{} ", literal_text(key))?,
                }
            }
            write!(f, "{{{{{}}}}}", Shown(&variant.pattern))?;
        }
        Ok(())
    }
}

struct Shown<'a>(&'a Pattern);

impl Display for Shown<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for part in self.0 {
            match part {
                Part::Text(text) => escape(f, text, &['\\', '{', '}'])?,
                Part::Expression(expression) => expression.fmt(f)?,
                Part::Markup(markup) => markup.fmt(f)?,
            }
        }
        Ok(())
    }
}

impl Display for Expression {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_char('{')?;
        if let Some(operand) = &self.operand {
            operand.fmt(f)?;
        }
        if let Some(function) = &self.function {
            let apart = if self.operand.is_some() { " " } else { "" };
            write!(f, "{apart}:{}", function.name)?;
            show_options(f, &function.options)?;
        }
        show_attributes(f, &self.attributes)?;
        f.write_char('}')
    }
}

impl Display for Markup {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (start, end) = match self.form {
            MarkupForm::Open => ("{#", "}"),
            MarkupForm::Standalone => ("{#", "/}"),
            MarkupForm::Close => ("{/", "}"),
        };
        write!(f, "{start}{}", self.name)?;
        show_options(f, &self.options)?;
        show_attributes(f, &self.attributes)?;
        f.write_str(end)
    }
}

impl Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Operand::Variable(name) => write!(f, "${name}"),
            Operand::Literal(value) => f.write_str(&literal_text(value)),
        }
    }
}

fn show_options(f: &mut fmt::Formatter, options: &[(String, Operand)]) -> fmt::Result {
    for (name, value) in options {
        write!(f, " {name}={value}")?;
    }
    Ok(())
}

fn show_attributes(f: &mut fmt::Formatter, attributes: &[Attribute]) -> fmt::Result {
    for (name, value) in attributes {
        write!(f, " @{name}")?;
        if let Some(value) = value {
            write!(f, "={}", literal_text(value))?;
        }
    }
    Ok(())
}

/// A literal as it is written: in bars unless it is a name or a number.
pub(crate) fn literal_text(value: &str) -> String {
    if is_name(value) || is_number(value) {
        return value.to_string();
    }
    let mut out = String::from("|");
    // Writing to a String does not fail.
    let _ = escape(&mut out, value, &['\\', '|']);
    out + "|"
}

fn escape(out: &mut impl Write, text: &str, special: &[char]) -> fmt::Result {
    for c in text.chars() {
        if special.contains(&c) {
            out.write_char('\\')?;
        }
        out.write_char(c)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_prints_as_its_canonical_text() {
        for (text, printed) in [
            ("Hello, { $name }!", "Hello, {$name}!"),
            ("{{plain}}", "plain"),
            ("{{ kept}}", "{{ kept}}"),
            (r"\{ \| {|a b| :string}{|12|}", r"\{ | {|a b| :string}{12}"),
            (
                ".input{$n   :integer}.match $n |one| {{a}} * {{b}}",
                ".input {$n :integer}\n.match $n\none {{a}}\n* {{b}}",
            ),
            (
                "{#a b=1 @c=|x y| /}{/a}{$n :x:y a=$b}",
                "{#a b=1 @c=|x y|/}{/a}{$n :x:y a=$b}",
            ),
        ] {
            let message = Message::read(text).expect(text);
            assert_eq!(message.to_string(), printed);
            let again = Message::read(printed).expect(printed);
            assert_eq!(again.to_string(), printed);
        }
    }

    #[test]
    fn a_wrong_message_says_the_first_thing_wrong() {
        let brace = "unexpected `}`: write `\\}` to mean the character";
        for (text, why) in [
            ("{$name", "this `{` is not closed"),
            ("a } b", brace),
            (".match $n * {{a}", brace),
            (
                ".match $n",
                "a `.match` has at least one variant: `* {{...}}`",
            ),
        ] {
            let read = Message::read(text).map(|m| m.to_string());
            assert_eq!(read, Err(why.into()));
        }
    }

    #[test]
    fn layout_and_the_order_of_declarations_make_no_other_message() {
        let a = ".input {$a :string}\n.input {$b :string}\n{{x}}";
        let b = ".input {$b :string} .input { $a :string } {{x}}";
        assert!(Message::same(a, b));
        assert!(!Message::same(a, "x"));
        assert!(!Message::same("{", "{ "));
    }
}
