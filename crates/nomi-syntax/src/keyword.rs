//! The reserved and the contextual words, and what a name is.

use crate::token::{Token, TokenKind};

/// What a reserved word is for.
pub struct Keyword {
    pub word: &'static str,
    pub kind: TokenKind,
    /// What the word does, in a few words.
    pub purpose: &'static str,
    /// A name to write instead of it.
    pub instead: &'static str,
}

/// Declares the reserved words from one list: the word, its token, what it is
/// for, and a name to write instead.
macro_rules! keywords {
    ($($word:literal $kind:ident $purpose:literal $instead:literal,)*) => {
        /// The reserved words, sorted.
        pub const KEYWORDS: &[Keyword] = &[
            $(Keyword { word: $word, kind: TokenKind::$kind, purpose: $purpose, instead: $instead },)*
        ];

        /// The token of the reserved word `word`.
        pub fn keyword_kind(word: &str) -> Option<TokenKind> {
            match word {
                $($word => Some(TokenKind::$kind),)*
                _ => None,
            }
        }

        /// Whether `kind` is a reserved word's token.
        pub fn is_keyword(kind: TokenKind) -> bool {
            matches!(kind, $(TokenKind::$kind)|*)
        }
    };
}

keywords! {
    "and" And "logical and" "both",
    "as" As "renames an import or names a whole pattern match" "alias",
    "assert" Assert "a test's assertion" "check",
    "begin" Begin "opens a block expression" "start",
    "break" Break "stops an iteration" "stop",
    "case" Case "matches a value against patterns" "kind",
    "continue" Continue "goes on to the next iteration" "next",
    "dbg" Dbg "prints a value while debugging" "debug",
    "defer" Defer "runs a call when its block ends" "later",
    "else" Else "the other branch of an `if`" "otherwise",
    "end" End "closes a body" "finish",
    "enum" Enum "declares an enum" "variant",
    "export" Export "exports a function to the host" "exported",
    "extern" Extern "reserved, with no construct" "external",
    "fn" Fn "declares a function or a lambda" "f",
    "for" For "names the type an `impl` is for" "target",
    "if" If "a conditional" "condition",
    "impl" Impl "implements an interface or a type's functions" "implementation",
    "import" Import "imports a file" "imported",
    "in" In "tests membership, `x in collection`" "input",
    "interface" Interface "declares an interface" "contract",
    "is" Is "tests a value against a pattern" "matches",
    "must" Must "stops the program on a failure" "required",
    "not" Not "logical not" "negated",
    "once" Once "declares a value computed on first read" "cached",
    "opaque" Opaque "hides a type's representation" "hidden",
    "or" Or "logical or" "either",
    "pub" Pub "makes a declaration public" "public",
    "refute" Refute "a test's negative assertion" "check",
    "return" Return "leaves a function with a value" "result",
    "self" SelfKw "the implementing type in an interface" "value",
    "struct" Struct "declares a struct" "record",
    "subtype" Subtype "declares a subtype, a narrower set of another type's values" "narrowed",
    "tap" Tap "a pipe stage run for its effect" "peek",
    "test" Test "declares a test" "check",
    "try" Try "propagates a failure out of the function" "attempt",
    "then" Then "starts an `if`'s branch, or a pipe stage that applies a function" "next",
    "type" Type "declares a distinct type" "kind",
    "typealias" TypeAlias "declares another name for a type" "alias",
    "unreachable" Unreachable "marks code that cannot run" "never",
    "when" When "an arm's guard, or a type's rule" "condition",
    "where" Where "bounds type parameters" "place",
    "with" With "replaces an application field for a block" "options",
}

/// What the reserved word `word` is for, or `None` when it is not reserved.
pub fn keyword(word: &str) -> Option<&'static Keyword> {
    KEYWORDS.iter().find(|k| k.word == word)
}

/// The words that are keywords only where their construct stands and names
/// elsewhere. The lexer makes each a name; the parser recognizes it by its
/// text.
pub const CONTEXTUAL_WORDS: &[&str] = &[
    "boot",
    "clock",
    "concurrent",
    "derive",
    "embed",
    "embeds",
    "error",
    "group",
    "host",
    "noun",
    "old",
    "on",
    "open",
    "phrase",
    "private",
    "setup",
    "subtests",
    "todo",
];

/// Whether a `?` right after `word` is part of the name: `word` does not
/// start with an uppercase letter, has no `?` yet and is not reserved.
pub fn takes_question_mark(word: &str) -> bool {
    match word.as_bytes().first() {
        None => false,
        Some(first) => {
            !first.is_ascii_uppercase() && !word.ends_with('?') && keyword_kind(word).is_none()
        }
    }
}

/// How a line that starts with `concurrent` opens a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConcurrentHead {
    /// `concurrent` alone on its line.
    Bare,
    /// `concurrent scope`: the name is the next token.
    Named,
}

/// Whether `tokens[i]` opens a `concurrent` block: the word, then at most one
/// name, then the end of the line. Anywhere else `concurrent` is a name.
pub fn concurrent_head(tokens: &[Token], i: usize) -> Option<ConcurrentHead> {
    let head = tokens.get(i).filter(|t| t.is_word("concurrent"))?;
    let line_ends = |j: usize| match tokens.get(j) {
        None => true,
        Some(t) => match t.kind {
            TokenKind::Newline | TokenKind::Eof => true,
            TokenKind::Comment => t.pos.line == head.pos.line,
            _ => false,
        },
    };
    if line_ends(i + 1) {
        return Some(ConcurrentHead::Bare);
    }
    let name = &tokens[i + 1];
    if name.is(TokenKind::Ident) && name.pos.line == head.pos.line && line_ends(i + 2) {
        return Some(ConcurrentHead::Named);
    }
    None
}

/// Whether the function of an interface whose header ends before `rest` has a
/// default body there, rather than the interface's next member or its `end`.
pub fn default_body_follows(rest: &[Token]) -> bool {
    use TokenKind::*;
    let is_said = |t: &Token| !matches!(t.kind, Newline | Comment | BlankLine);
    let Some(at) = rest.iter().position(is_said) else {
        return false;
    };
    let (t, next, after) = (&rest[at], rest.get(at + 1), rest.get(at + 2));
    if next.is_some_and(|next| is_visibility_modifier(t, next)) {
        return false;
    }
    match t.kind {
        End | DocComment | TestPrompt | Eof => false,
        Fn => {
            let is_named = next.is_some_and(|x| matches!(x.kind, Ident | TypeIdent));
            !(is_named && after.is_some_and(|x| matches!(x.kind, LParen | Lt)))
        }
        _ => !["open", "field", "host"].iter().any(|w| t.is_word(w)),
    }
}

/// Whether `t`, followed by `next`, is a visibility modifier: `pub`, or
/// `private` where a declaration's keyword, a name or another modifier
/// follows. `private` anywhere else is a name.
pub fn is_visibility_modifier(t: &Token, next: &Token) -> bool {
    use TokenKind::*;
    t.is(Pub)
        || t.is_word("private")
            && matches!(
                next.kind,
                Fn | Struct
                    | Enum
                    | Type
                    | Subtype
                    | Opaque
                    | Interface
                    | TypeAlias
                    | Once
                    | Import
                    | Export
                    | Extern
                    | Pub
                    | Impl
                    | Test
                    | Ident
            )
}
