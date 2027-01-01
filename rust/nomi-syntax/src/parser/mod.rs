//! The parser: recursive descent over the lexer's tokens, with the binding
//! levels of [`crate::precedence`] for the operators.
//!
//! There are three ways in. [`parse_file`] reads a whole file and stops at
//! its first error. [`parse_all`] reports every error it can tell apart.
//! [`parse_resilient`] also answers a tree for a text with errors, for the
//! language server.
//!
//! Reading past an error takes a second parse. The strict parse gives up on
//! a declaration at its first error and starts again at the next one, so its
//! errors are the ones to report. The resilient parse gives up on a
//! statement, and puts an [`ErrorNode`] where it was.
//!
//! An error that does not stop the parser is recorded with
//! `Parser::soft_error`: the text is rejected, and what follows is read as
//! usual.

mod attached;
mod body;
mod brace;
mod comments;
mod confusion;
mod dangling;
mod decl;
mod expr;
mod flow;
mod import;
mod literal;
mod message;
mod params;
mod paths;
mod pattern;
mod pipe;
mod recover;
mod stmt;
mod testing;
mod type_decl;
mod types;

pub use expr::ORDINALS;
pub use import::imported;

use std::collections::HashSet;

use crate::ast::*;
use crate::diagnostic::{fail, Edit, Failure, Fix, ParseError, Parsed};
use crate::token::TokenKind as T;
use crate::token::{Pos, Token};

/// How deep expressions, types and patterns nest before the parser gives up.
/// Reading that deep takes up to 1 MB of stack in a release build and 8 MB
/// in a debug one.
pub const MAX_NESTING: u32 = 256;

/// How deep a declaration's tree is before the parser gives up. What reads or
/// walks a tree calls itself as deep. A row of operators, `a + b + c`, is one
/// level of nesting, and its tree is a level deeper for each of them. So is
/// that of a row of `else if`.
pub const MAX_DEPTH: u32 = 1000;

/// How many levels of [`MAX_DEPTH`] a body counts for. A function in a body
/// is no level of nesting, and takes the most stack to check.
const BODY_DEPTH: u32 = 2;

/// How many errors [`parse_all`] reports.
pub const MAX_PARSE_ERRORS: usize = 50;

/// A file the parser accepts.
#[derive(Clone, Debug)]
pub struct File {
    pub nodes: Vec<Node>,
    /// The comments and blank lines after the last declaration.
    pub end: Vec<Trivia>,
}

/// What the resilient parse answers for a text with errors.
#[derive(Clone, Debug)]
pub struct Recovered {
    pub nodes: Vec<Node>,
    /// The strict parse's errors. Empty for a text without errors, whose
    /// tree is the one [`parse_file`] answers but for stray comments.
    pub errors: Vec<ParseError>,
    /// The declarations the parser passed over a part of.
    pub damaged: Vec<Span>,
}

/// Reads a whole file, or answers its first error.
pub fn parse_file(tokens: &[Token]) -> Result<File, Failure> {
    let joined = paths::join(tokens);
    let mut p = Parser::new(&joined, false);
    let nodes = p.declarations(true);
    let (parsed, failure) = match nodes {
        Ok(nodes) => (Some(nodes), None),
        Err(e) => (None, Some(e)),
    };
    let failure = p.first_error(failure);
    let failure = attached::first_with_stray_prompt(tokens, failure);
    if let Some(e) = failure.map(|e| brace::or_brace_body(&joined, e)) {
        return Err(e);
    }
    let mut file = File {
        nodes: parsed.unwrap_or_default(),
        end: p.file_end,
    };
    dangling::attach(&mut file, tokens);
    paths::note_uses(&mut file.nodes);
    Ok(file)
}

/// Reads a whole file, or answers its errors: at most one a line, in source
/// order, and at most [`MAX_PARSE_ERRORS`].
pub fn parse_all(tokens: &[Token]) -> Result<Vec<Node>, Vec<ParseError>> {
    let joined = paths::join(tokens);
    let mut strict = Parser::new(&joined, false);
    let (nodes, errors) = strict.recovering();
    if errors.is_empty() {
        return Ok(nodes);
    }
    let mut p = Parser::new(&joined, true);
    let (_, resilient) = p.recovering();
    let mut all: Vec<ParseError> = Vec::new();
    let mut seen = HashSet::new();
    for e in errors.into_iter().chain(resilient).chain(p.recovered) {
        if seen.insert((e.pos, e.message.clone())) {
            all.push(e);
        }
    }
    sort_errors(&mut all);
    let is_soft = |e: &ParseError| strict.soft.contains(&(e.pos, e.message.clone()));
    let mut out: Vec<ParseError> = Vec::new();
    for e in all {
        let repeats_line = out
            .last()
            .is_some_and(|last| last.pos.line == e.pos.line && !(is_soft(last) && is_soft(&e)));
        if !repeats_line {
            out.push(e);
        }
    }
    let mut out = brace::with_brace_body(&joined, out);
    out.truncate(MAX_PARSE_ERRORS);
    Err(out)
}

/// Reads the declarations of a whole file that have no error.
pub fn parse_sound(tokens: &[Token]) -> Vec<Node> {
    Parser::new(&paths::join(tokens), false).recovering().0
}

/// Reads a whole file past its errors.
pub fn parse_resilient(tokens: &[Token]) -> Recovered {
    let joined = paths::join(tokens);
    let (nodes, errors) = Parser::new(&joined, false).recovering();
    if errors.is_empty() {
        return Recovered {
            nodes,
            errors,
            damaged: Vec::new(),
        };
    }
    let mut p = Parser::new(&joined, true);
    let (nodes, _) = p.recovering();
    Recovered {
        nodes,
        errors,
        damaged: p.damaged,
    }
}

/// Orders `errors` by position, those at one position as they were found.
fn sort_errors(errors: &mut [ParseError]) {
    errors.sort_by_key(|e| e.pos);
}

struct Parser<'t> {
    tokens: &'t [Token<'t>],
    pos: usize,
    errors: Vec<ParseError>,
    /// The comments and blank lines after the last declaration.
    file_end: Vec<Trivia>,
    /// Whether to pass over a statement with an error.
    resilient: bool,
    /// Whether a parenthesized type is followed by a `->` of its own that is
    /// no function type's.
    paren_type_no_arrow: bool,
    /// How many statements were passed over or closed early.
    recoveries: usize,
    /// The errors of the statements passed over.
    recovered: Vec<ParseError>,
    damaged: Vec<Span>,
    nesting: u32,
    /// How many levels of the tree are around what is read next.
    depth: u32,
    /// How deep the tree of what was read at this level is.
    height: u32,
    /// What is said of this declaration once it is too deep, and where. Every
    /// deeper parse then fails at once with that, so that backtracking does
    /// not try it again and the rest of the declaration adds no error.
    too_deep: Option<(Pos, String)>,
    /// Whether `errors` may be out of order.
    soft_errors: bool,
    soft: HashSet<(Pos, String)>,
    /// How many bodies the parser is inside.
    block_depth: u32,
    /// One past the token of the innermost expression statement being read,
    /// or 0.
    stmt_expr: usize,
    next_id: u32,
}

const END_TOKEN: Token<'static> = Token {
    kind: T::Eof,
    text: std::borrow::Cow::Borrowed(""),
    pos: Pos { line: 0, col: 0 },
    end: None,
    extra: None,
};

/// The token read past the last one.
static END: Token<'static> = END_TOKEN;

/// A place to come back to.
struct Mark {
    pos: usize,
    errors: usize,
    recoveries: usize,
    soft_errors: bool,
}

impl<'t> Parser<'t> {
    fn new(tokens: &'t [Token<'t>], resilient: bool) -> Parser<'t> {
        Parser {
            tokens,
            pos: 0,
            errors: Vec::new(),
            file_end: Vec::new(),
            resilient,
            paren_type_no_arrow: false,
            recoveries: 0,
            recovered: Vec::new(),
            damaged: Vec::new(),
            nesting: 0,
            depth: 0,
            height: 0,
            too_deep: None,
            soft_errors: false,
            soft: HashSet::new(),
            block_depth: 0,
            stmt_expr: 0,
            next_id: 0,
        }
    }

    /// Reads declarations to the end of the file. With `strict` the first
    /// error ends it; otherwise each is recorded and the next declaration is
    /// looked for.
    fn declarations(&mut self, strict: bool) -> Parsed<Vec<Node>> {
        let mut nodes = Vec::new();
        while !self.at_end() {
            let leading = self.leading_trivia();
            if self.at_end() {
                self.file_end = leading;
                break;
            }
            let doc_token = self.peek();
            let doc = self.doc_comments();
            let start = self.pos;
            let recoveries = self.recoveries;
            self.too_deep = None;
            let mut stmt = match self.statement() {
                Ok(stmt) => stmt,
                Err(e) if strict => return Err(e),
                Err(e) => {
                    self.record(e);
                    if self.pos == start && !self.at_end() {
                        self.pos += 1;
                    }
                    self.synchronize();
                    continue;
                }
            };
            self.attach_trivia(&mut stmt.node, leading);
            let doc = attached::merge_docs(doc, stmt.doc);
            if !attached::attach_doc(&mut stmt.node, doc) {
                let e = attached::stray_doc_comment(doc_token, &stmt.node);
                if strict {
                    return Err(e.into());
                }
                self.errors.push(e);
            }
            if self.recoveries > recoveries {
                let span = self.token_span(start, self.pos);
                self.damaged.push(span);
            }
            nodes.push(stmt.node);
            if let Err(e) = self.statement_ends() {
                if strict {
                    return Err(e);
                }
                self.record(e);
                self.synchronize();
            }
        }
        Ok(nodes)
    }

    /// Reads declarations past their errors, and answers both.
    fn recovering(&mut self) -> (Vec<Node>, Vec<ParseError>) {
        let mut nodes = self.declarations(false).unwrap_or_default();
        if self.soft_errors {
            sort_errors(&mut self.errors);
        }
        paths::note_uses(&mut nodes);
        let errors = std::mem::take(&mut self.errors);
        let errors = attached::with_stray_prompts(self.tokens, errors);
        (nodes, brace::with_brace_body(self.tokens, errors))
    }

    // Tokens.

    fn peek(&self) -> &'t Token<'t> {
        self.peek_at(0)
    }

    fn peek_at(&self, offset: usize) -> &'t Token<'t> {
        self.tokens.get(self.pos + offset).unwrap_or(&END)
    }

    /// The kind of the next token.
    fn kind(&self) -> T {
        self.peek().kind
    }

    fn at_end(&self) -> bool {
        self.kind() == T::Eof
    }

    fn at(&self, kind: T) -> bool {
        self.kind() == kind
    }

    /// Reads the next token.
    fn next(&mut self) -> &'t Token<'t> {
        let t = self.peek();
        self.pos += 1;
        t
    }

    /// Reads the next token when it is a `kind`.
    fn accept(&mut self, kind: T) -> bool {
        let found = self.at(kind);
        if found {
            self.pos += 1;
        }
        found
    }

    /// The token before the next one.
    fn previous(&self) -> Option<&'t Token<'t>> {
        self.tokens.get(self.pos.checked_sub(1)?)
    }

    /// The line of the token before the next one, or 0.
    fn previous_line(&self) -> u32 {
        self.previous().map_or(0, |t| t.pos.line)
    }

    /// The last token read that is not a line's end.
    fn last_real(&self) -> &'t Token<'t> {
        static START: Token<'static> = Token {
            pos: Pos { line: 1, col: 1 },
            kind: T::Illegal,
            ..END_TOKEN
        };
        self.tokens[..self.pos.min(self.tokens.len())]
            .iter()
            .rfind(|t| !matches!(t.kind, T::Newline | T::BlankLine))
            .unwrap_or(&START)
    }

    fn at_line_end(&self) -> bool {
        let next = self.peek();
        matches!(next.kind, T::Newline | T::BlankLine | T::Comment | T::Eof)
            || next.pos.line > self.last_real().finish().line
    }

    // Nodes.

    fn next_id(&mut self) -> NodeId {
        self.next_id += 1;
        NodeId(self.next_id)
    }

    /// A node of the kind `kind` alone, for a place that holds only those.
    fn one<K>(&mut self, kind: K, pos: Pos) -> Syntax<K> {
        Syntax {
            head: Head::new(self.next_id(), pos),
            kind,
        }
    }

    fn node(&mut self, kind: impl Into<NodeKind>, pos: Pos) -> Node {
        self.one(kind.into(), pos)
    }

    fn type_node(&mut self, kind: impl Into<TypeKind>, pos: Pos) -> TypeExpr {
        self.one(kind.into(), pos)
    }

    // Spans.

    /// What the tokens from `start` to the next one cover, without the
    /// comments and line ends around them.
    fn span_since(&self, start: usize) -> Span {
        let between = self.tokens.get(start..self.pos.min(self.tokens.len()));
        let mut real = between.unwrap_or(&[]).iter().filter(|t| {
            !matches!(
                t.kind,
                T::Newline | T::Comment | T::DocComment | T::BlankLine | T::Eof
            )
        });
        let Some(first) = real.next() else {
            return Span::default();
        };
        let last = real.next_back().unwrap_or(first);
        Span {
            start: first.pos,
            end: last.finish(),
        }
    }

    /// Gives `node` the span of the tokens read since `start`.
    fn record_span<K>(&self, node: &mut Syntax<K>, start: usize) {
        let span = self.span_since(start);
        if span.is_known() {
            node.head.span = span;
        }
    }

    // Errors.

    /// Records an error the parser reads on from. One already recorded is
    /// not repeated.
    fn soft_error(&mut self, e: ParseError) {
        self.soft.insert((e.pos, e.message.clone()));
        if !self.errors.iter().any(|old| old.repeats(&e)) {
            self.errors.push(e);
            self.soft_errors = true;
        }
    }

    fn record(&mut self, failure: Failure) {
        let e = failure.at(self.peek().pos);
        self.errors.push(e);
    }

    /// The first in the source of `failure` and the errors recorded.
    fn first_error(&self, failure: Option<Failure>) -> Option<Failure> {
        let Some(first) = self.errors.iter().min_by_key(|e| e.pos) else {
            return failure;
        };
        match failure {
            Some(Failure::At(e)) if e.pos < first.pos => Some(Failure::At(e)),
            _ => Some(first.clone().into()),
        }
    }

    /// An error on `line`, at its first token.
    fn error_on_line<X>(&self, line: u32, message: impl Into<String>) -> Parsed<X> {
        let upto = (self.pos + 1).min(self.tokens.len());
        let first = self.tokens[..upto]
            .iter()
            .rev()
            .take_while(|t| t.pos.line >= line)
            .filter(|t| t.pos.line == line)
            .last();
        fail(Pos::new(line, first.map_or(1, |t| t.pos.col)), message)
    }

    fn mark(&self) -> Mark {
        Mark {
            pos: self.pos,
            errors: self.errors.len(),
            recoveries: self.recoveries,
            soft_errors: self.soft_errors,
        }
    }

    fn rewind(&mut self, m: Mark) {
        self.pos = m.pos;
        self.errors.truncate(m.errors);
        self.recoveries = m.recoveries;
        self.soft_errors = m.soft_errors;
    }

    /// Runs `parse` one level deeper, or fails past [`MAX_NESTING`].
    fn nested<X>(&mut self, parse: impl FnOnce(&mut Self) -> Parsed<X>) -> Parsed<X> {
        if self.too_deep.is_some() || self.nesting == MAX_NESTING {
            return self.give_up(format!("nesting deeper than {MAX_NESTING} levels; move the inner part into a binding or a function"));
        }
        self.nesting += 1;
        let parsed = self.deeper(1, parse);
        self.nesting -= 1;
        parsed
    }

    /// Runs `parse`, whose tree is `levels` deeper, or fails past
    /// [`MAX_DEPTH`].
    fn deeper<X>(&mut self, levels: u32, parse: impl FnOnce(&mut Self) -> Parsed<X>) -> Parsed<X> {
        self.fits(self.depth + levels)?;
        self.depth += levels;
        let beside = std::mem::take(&mut self.height);
        let parsed = parse(self);
        self.height = beside.max(self.height + levels);
        self.depth -= levels;
        parsed
    }

    /// Counts the node that the operator here puts around what was read at
    /// this level, or fails past [`MAX_DEPTH`].
    fn around(&mut self) -> Parsed<()> {
        self.height += 1;
        self.fits(self.depth + self.height)
    }

    fn fits(&mut self, depth: u32) -> Parsed<()> {
        if self.too_deep.is_none() && depth <= MAX_DEPTH {
            return Ok(());
        }
        self.give_up(format!(
            "code deeper than {MAX_DEPTH} levels; move a part of it into a binding or a function"
        ))
    }

    fn give_up<X>(&mut self, why: String) -> Parsed<X> {
        let pos = self.peek().pos;
        let first = self.too_deep.get_or_insert((pos, why));
        // Backtracking comes to the outermost level, which is the place to say.
        first.0 = first.0.min(pos);
        let (pos, why) = first.clone();
        fail(pos, why)
    }
}
