//! The tokens of a source text.

use std::borrow::Cow;
use std::fmt;

/// A place in a source text: a line and a byte column, both from 1. The zero
/// value stands for a place that was never recorded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

impl Pos {
    pub const fn new(line: u32, col: u32) -> Pos {
        Pos { line, col }
    }

    /// Whether this place was recorded.
    pub fn is_known(self) -> bool {
        self.line != 0
    }

    /// The place `bytes` columns to the right on the same line.
    pub fn right(self, bytes: usize) -> Pos {
        Pos::new(self.line, self.col + bytes as u32)
    }
}

/// Declares [`TokenKind`] from one list: each kind's name here, the name it
/// is shown by, and what it is.
macro_rules! token_kinds {
    ($($(#[$doc:meta])* $name:ident $shown:literal,)*) => {
        /// What a token is.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum TokenKind {
            $($(#[$doc])* $name,)*
        }

        impl TokenKind {
            /// The name the kind is shown by.
            pub fn name(self) -> &'static str {
                match self {
                    $(TokenKind::$name => $shown,)*
                }
            }
        }
    };
}

token_kinds! {
    /// Text no token starts with, or a malformed literal. Its
    /// [`Token::problem`] says what is wrong when the lexer knows.
    Illegal "ILLEGAL",
    Eof "EOF",
    /// A line end that ends a statement. Line ends inside an expression are
    /// no token.
    Newline "NEWLINE",
    Int "INT",
    Float "FLOAT",
    Decimal "DECIMAL",
    /// `250%`, the `%` included.
    Percent "PERCENT_LITERAL",
    /// A name that does not start with an uppercase letter.
    Ident "IDENT",
    /// A name that starts with an uppercase letter.
    TypeIdent "TYPE_IDENT",
    /// A file's import path as a qualifier, `db::posts`. The parser joins
    /// it from its names and `::`s; the lexer yields none.
    Path "PATH",
    Plus "PLUS",
    Minus "MINUS",
    Star "STAR",
    Slash "SLASH",
    /// A `%` that ends no number. No operator is written with it.
    PercentSign "PERCENT",
    Eq "EQ",
    Dot "DOT",
    Comma "COMMA",
    Colon "COLON",
    ColonColon "COLONCOLON",
    Arrow "ARROW",
    Pipe "PIPE",
    FatArrow "FAT_ARROW",
    Bar "BAR",
    DotDot "DOTDOT",
    DotDotEq "DOTDOTEQ",
    At "AT",
    Hash "HASH",
    Caret "CARET",
    BitAnd "BIT_AND",
    BitOr "BIT_OR",
    BitXor "BIT_XOR",
    BitNot "BIT_NOT",
    /// `<<<`. `>>>` is three adjacent [`TokenKind::Gt`]s, which the parser
    /// joins, since a type's arguments close with `>`.
    Shl "SHL",
    EqEq "EQEQ",
    BangEq "BANGEQ",
    Lt "LT",
    Gt "GT",
    LtEq "LTEQ",
    GtEq "GTEQ",
    And "AND",
    Or "OR",
    Not "NOT",
    Is "IS",
    In "IN",
    If "IF",
    Else "ELSE",
    Fn "FN",
    Return "RETURN",
    Case "CASE",
    When "WHEN",
    Type "TYPE",
    Struct "STRUCT",
    Enum "ENUM",
    TypeAlias "TYPEALIAS",
    Subtype "SUBTYPE",
    Break "BREAK",
    Continue "CONTINUE",
    Underscore "UNDERSCORE",
    Interface "INTERFACE",
    Impl "IMPL",
    As "AS",
    For "FOR",
    Import "IMPORT",
    Extern "EXTERN",
    Export "EXPORT",
    Pub "PUB",
    Once "ONCE",
    Opaque "OPAQUE",
    Where "WHERE",
    With "WITH",
    Defer "DEFER",
    Test "TEST",
    Assert "ASSERT",
    Refute "REFUTE",
    Dbg "DBG",
    Unreachable "UNREACHABLE",
    SelfKw "SELF",
    Then "THEN",
    Tap "TAP",
    End "END",
    Begin "BEGIN",
    Try "TRY",
    Must "MUST",
    /// `/// text`. The token's text is what follows the slashes.
    DocComment "DOC_COMMENT",
    /// `// text`, the slashes included.
    Comment "COMMENT",
    /// The `//!` that starts a line of an attached test.
    TestPrompt "TEST_PROMPT",
    /// One or more blank lines after a statement.
    BlankLine "BLANK_LINE",
    LBrace "LBRACE",
    RBrace "RBRACE",
    LParen "LPAREN",
    RParen "RPAREN",
    LBracket "LBRACKET",
    RBracket "RBRACKET",
    /// The text of an interpolated `"..."` before its first `${`.
    StringStart "STRING_START",
    /// The text between two interpolations.
    StringPart "STRING_PART",
    /// The text after the last interpolation.
    StringEnd "STRING_END",
    /// A `"..."` without interpolation.
    StringLit "STRING_LITERAL",
    TripleStringLit "TRIPLE_STRING_LITERAL",
    TripleStringStart "TRIPLE_STRING_START",
    TripleStringPart "TRIPLE_STRING_PART",
    TripleStringEnd "TRIPLE_STRING_END",
    /// A one-line backtick string.
    RawStringLit "RAW_STRING_LITERAL",
    /// A backtick string over several lines.
    RawTripleStringLit "RAW_TRIPLE_STRING_LITERAL",
    /// `Sql"..."`: a string with a type's name right before it, which
    /// [`Token::tag`] holds. The later parts of an interpolated one are
    /// plain string parts.
    TaggedStringLit "TAGGED_STRING_LITERAL",
    TaggedStringStart "TAGGED_STRING_START",
    TaggedTripleStringLit "TAGGED_TRIPLE_STRING_LITERAL",
    TaggedTripleStringStart "TAGGED_TRIPLE_STRING_START",
    RawTaggedStringLit "RAW_TAGGED_STRING_LITERAL",
    RawTaggedTripleStringLit "RAW_TAGGED_TRIPLE_STRING_LITERAL",
    /// `'a'`. The token's text is the body as written, escapes undecoded.
    CodepointLit "CODEPOINT_LITERAL",
}

/// One token. A string's `text` is its value; every other token's is its
/// source text, but for a doc comment, which leaves out the slashes, and a
/// codepoint literal, which leaves out the quotes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token<'s> {
    pub kind: TokenKind,
    pub text: Cow<'s, str>,
    pub pos: Pos,
    /// One past the token's last byte, for a token whose `text` is not its
    /// source text. `None` inside an interpolation, where the lexer does not
    /// record it (but for a string over several lines).
    pub end: Option<Pos>,
    /// What few tokens carry.
    pub extra: Option<Box<Extra<'s>>>,
}

/// The facts only some tokens carry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extra<'s> {
    /// The type's name before a tagged string.
    pub tag: &'s str,
    /// What is wrong with an [`TokenKind::Illegal`] token, as a complete
    /// message.
    pub problem: Cow<'static, str>,
    /// The diagnostic code of `problem`, when it has one.
    pub code: &'static str,
    /// How many bytes of indentation the lines of a multi-line string lost.
    pub indent: u32,
    /// The `$name`s in the text of a string without a tag.
    pub dollars: Vec<DollarRef>,
    /// A one-line string as written, quotes included, on its opening token,
    /// when a text of it holds a `$name`.
    pub source: Cow<'s, str>,
}

/// A `$name` written in a string's text, where `${name}` interpolates: the
/// name, and where its `$` is. The checker warns when the name is in scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DollarRef {
    pub name: String,
    pub pos: Pos,
}

impl<'s> Token<'s> {
    pub fn new(kind: TokenKind, text: impl Into<Cow<'s, str>>, pos: Pos) -> Token<'s> {
        Token {
            kind,
            text: text.into(),
            pos,
            end: None,
            extra: None,
        }
    }

    /// The type's name before a tagged string, or "".
    pub fn tag(&self) -> &'s str {
        self.extra.as_ref().map_or("", |x| x.tag)
    }

    /// What is wrong with an illegal token, or "" when there is no more to
    /// say than that it is unexpected.
    pub fn problem(&self) -> &str {
        self.extra.as_ref().map_or("", |x| &x.problem)
    }

    /// The diagnostic code of [`Token::problem`], or "".
    pub fn code(&self) -> &'static str {
        self.extra.as_ref().map_or("", |x| x.code)
    }

    pub fn dollars(&self) -> &[DollarRef] {
        self.extra.as_ref().map_or(&[], |x| &x.dollars)
    }

    /// How many bytes of indentation a multi-line string lost.
    pub fn indent(&self) -> u32 {
        self.extra.as_ref().map_or(0, |x| x.indent)
    }

    /// The string as written (see [`Extra::source`]), or "".
    pub fn source(&self) -> &str {
        self.extra.as_ref().map_or("", |x| &x.source)
    }

    /// The place of the token's first byte, or of its [`Token::tag`]'s.
    pub fn start(&self) -> Pos {
        let before = self.tag().len() as u32;
        Pos::new(self.pos.line, self.pos.col.saturating_sub(before))
    }

    /// One past the token's last byte.
    pub fn finish(&self) -> Pos {
        if let Some(end) = self.end {
            return end;
        }
        match self.text.rfind('\n') {
            None => self.pos.right(self.text.len()),
            Some(i) => Pos::new(
                self.pos.line + self.text.matches('\n').count() as u32,
                (self.text.len() - i) as u32,
            ),
        }
    }

    /// Whether `next` starts right where this token's text ends.
    pub fn touches(&self, next: &Token) -> bool {
        next.pos == self.pos.right(self.text.len())
    }

    pub fn is(&self, kind: TokenKind) -> bool {
        self.kind == kind
    }

    /// Whether this is the name `word`, which is how a contextual word is
    /// recognized.
    pub fn is_word(&self, word: &str) -> bool {
        self.kind == TokenKind::Ident && self.text == word
    }
}

impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The error for a `&` that starts no `&&&` and no `&&`.
pub const AMPERSAND_PROBLEM: &str = "Nomi has no `&` operator: to pass a function, write its name or a lambda such as `fn x -> f(x)`";

/// The diagnostic code of [`AMPERSAND_PROBLEM`].
pub const AMPERSAND_CODE: &str = "ampersand";

/// The error for a `;`.
pub const SEMICOLON_PROBLEM: &str = "Nomi has no `;`: a newline ends a statement";

/// The error for a `?` no name took.
pub const QUESTION_PROBLEM: &str = "`?` is not an operator: pass a failure up with `try` in front of the expression, as in `try parse(text)`";

/// The error for a `!` that starts no `!=`.
pub const BANG_PROBLEM: &str = "`!` is not an operator: stop the program on a failure with `must` in front of the expression, as in `must parse(text)`, and write logical not as `not`";
