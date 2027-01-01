//! The type after each stage of a pipe over several lines, where it is new:
//!
//! ```text
//! active = users
//! |> Iter.filter(fn u -> u.is_active)    Iter<User>
//! |> Iter.map(fn u -> u.name)            Iter<String>
//! |> Iter.to_list()
//! ```
//!
//! A pipe has hints when one of its `|>` starts a line. Each is at the end of
//! the code of a line that a stage ends on, when the type is another than that
//! of the line before. The first value has one when it ends before the first
//! `|>`'s line and its own text does not show its type. The last stage has none
//! when its type is shown where the value of the pipe goes ([`Pipes::shown`]).
//! A type that is not worked out is never shown.

use std::cell::OnceCell;
use std::collections::HashMap;

use nomi_check::arena::TypeId;
use nomi_syntax::ast::{Binary, Head, Node, NodeId, NodeKind};
use nomi_syntax::lexer::lex;
use nomi_syntax::token::{Pos, Token, TokenKind};

use crate::hints::Hint;

/// How many characters of a type a hint shows. The rest is in its tooltip.
const MOST: usize = 40;

/// The first value of a pipe and its stages in order, each the node of its
/// `|>`.
pub fn flat<'a>(of: &'a Binary, head: &'a Head) -> (&'a Node, Vec<(&'a Head, &'a Binary)>) {
    let mut stages = vec![(head, of)];
    let mut first = &*of.left;
    while let NodeKind::Binary(x) = &first.kind {
        if x.op.0 != "|>" {
            break;
        }
        stages.push((&first.head, x));
        first = &x.left;
    }
    stages.reverse();
    (first, stages)
}

/// The pipes of one text.
pub struct Pipes<'t> {
    text: &'t str,
    /// The first and the last line that are asked for.
    asked: (u32, u32),
    /// The tokens of the text, once a pipe needs them.
    tokens: OnceCell<Vec<Token<'t>>>,
    /// The type of each value that is shown beside it already.
    pub shown: HashMap<NodeId, TypeId>,
}

/// The end of a line of a pipe.
struct Ending {
    /// Its last token.
    token: usize,
    line: u32,
    ty: Option<TypeId>,
    /// Whether the line's own text says the type.
    is_plain: bool,
    is_first: bool,
}

impl<'t> Pipes<'t> {
    pub fn new(text: &'t str, asked: (u32, u32)) -> Pipes<'t> {
        Pipes {
            text,
            asked,
            tokens: OnceCell::new(),
            shown: HashMap::new(),
        }
    }

    /// The hints of one pipe. `type_of` is the type of a node and `written` its
    /// text.
    pub fn hints(
        &self,
        first: &Node,
        stages: &[(&Head, &Binary)],
        type_of: &dyn Fn(NodeId) -> Option<TypeId>,
        written: &dyn Fn(TypeId) -> String,
    ) -> Vec<Hint> {
        let (from, to) = self.asked;
        if first.head.pos.line > to {
            return Vec::new();
        }
        let tokens = self.tokens.get_or_init(|| lex(self.text.as_bytes()));
        // `|> try f()` is two stages of one `|>`, and the second has the type.
        let mut lines: Vec<(usize, NodeId)> = Vec::new();
        for (head, _) in stages {
            match (pipe_at(tokens, head.pos), lines.last_mut()) {
                (Some(at), _) => lines.push((at, head.id)),
                (None, Some(line)) => line.1 = head.id,
                (None, None) => return Vec::new(),
            }
        }
        let starts = |&(at, _): &(usize, NodeId)| {
            before(tokens, at).is_none_or(|x| tokens[x].finish().line < tokens[at].pos.line)
        };
        let (Some(&(pipe, _)), Some(&(last, _))) = (lines.first(), lines.last()) else {
            return Vec::new();
        };
        let Some(end) = ends(tokens, last).filter(|_| lines.iter().any(starts)) else {
            return Vec::new();
        };
        if tokens[end].finish().line < from {
            return Vec::new();
        }

        let mut endings: Vec<Ending> = Vec::new();
        // Of two that end on one line, the line has the later one's type.
        let mut put = |x: Ending| match endings.last_mut().filter(|y| y.line == x.line) {
            Some(same) => *same = x,
            None => endings.push(x),
        };
        let line_of = |token: usize| tokens[token].finish().line;
        let of_first = type_of(first.head.id);
        if let Some(token) = before(tokens, pipe).filter(|&x| line_of(x) < tokens[pipe].pos.line) {
            put(Ending {
                token,
                line: line_of(token),
                ty: of_first,
                is_plain: is_plain(first),
                is_first: true,
            });
        }
        for (i, &(_, node)) in lines.iter().enumerate() {
            let next = lines.get(i + 1);
            let token = next.map_or(Some(end), |x| before(tokens, x.0));
            let Some(token) = token else { continue };
            put(Ending {
                token,
                line: line_of(token),
                ty: type_of(node),
                is_plain: false,
                is_first: false,
            });
        }

        let text = |ty: Option<TypeId>| ty.map(written).unwrap_or_default();
        let whole = stages.last().and_then(|x| self.shown.get(&x.0.id));
        let whole = whole.map(|&x| written(x));
        let mut before = text(of_first);
        let mut out = Vec::new();
        for ending in &endings {
            let own = text(ending.ty);
            let is_new = ending.is_first || own != before;
            before.clone_from(&own);
            let is_shown = ending.token == end && whole.as_ref() == Some(&own);
            if ending.is_plain || !is_new || is_shown || own.is_empty() || !is_whole(&own) {
                continue;
            }
            let at = self.code_end(tokens, ending.token, ending.line);
            let cut = own.char_indices().nth(MOST - 1).map(|x| x.0);
            let is_long = own.chars().count() > MOST;
            let hint = match cut.filter(|_| is_long) {
                Some(cut) => Hint::after(at, format!("{}…", &own[..cut]), Some(own)),
                None => Hint::after(at, own, None),
            };
            out.push(hint);
        }
        out
    }

    /// Where the code of `line`, which `token` ends on, ends: before a comment
    /// and the blanks.
    fn code_end(&self, tokens: &[Token], token: usize, line: u32) -> Pos {
        let text = self.text.lines().nth(line as usize - 1).unwrap_or_default();
        let mut after = tokens[token + 1..].iter();
        let comment = after
            .by_ref()
            .take_while(|x| x.pos.line == line)
            .find(|x| is_comment(x.kind));
        let code = comment.and_then(|x| text.get(..x.pos.col as usize - 1));
        let code = code.unwrap_or(text).trim_end();
        Pos::new(line, code.len() as u32 + 1)
    }
}

/// Whether nothing in a type's text is left open.
fn is_whole(text: &str) -> bool {
    let mut words = text.split(|x: char| !x.is_alphanumeric() && x != '_');
    !words.any(|x| x == "_")
}

/// Whether the text of a value says its type: a literal, or a name, whose own
/// place shows it.
fn is_plain(of: &Node) -> bool {
    match &of.kind {
        NodeKind::FieldAccess(x) => is_plain(&x.object),
        NodeKind::Ident(_)
        | NodeKind::IntLit(_)
        | NodeKind::FloatLit(_)
        | NodeKind::DecimalLit(_)
        | NodeKind::PercentLit(_)
        | NodeKind::StringLit(_)
        | NodeKind::StringInterp(_)
        | NodeKind::CodepointLit(_)
        | NodeKind::ListLit(_)
        | NodeKind::MapLit(_)
        | NodeKind::TupleLit(_)
        | NodeKind::StructLit(_) => true,
        _ => false,
    }
}

/// The `|>` at `pos`.
fn pipe_at(tokens: &[Token], pos: Pos) -> Option<usize> {
    let at = tokens.binary_search_by_key(&pos, |x| x.pos).ok()?;
    (tokens[at].kind == TokenKind::Pipe).then_some(at)
}

fn is_comment(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Comment | TokenKind::DocComment | TokenKind::TestPrompt
    )
}

/// Whether a token is no part of an expression.
fn is_blank(kind: TokenKind) -> bool {
    let blank = [TokenKind::Newline, TokenKind::BlankLine, TokenKind::Eof];
    is_comment(kind) || blank.contains(&kind)
}

/// The last token of code before the one at `at`.
fn before(tokens: &[Token], at: usize) -> Option<usize> {
    tokens[..at].iter().rposition(|x| !is_blank(x.kind))
}

/// The last token of the stage that the `|>` at `pipe` starts, when no other
/// follows it. A stage goes on to a closing bracket that it did not open, a
/// comma, or a later line outside its brackets, which may start with `else`.
fn ends(tokens: &[Token], pipe: usize) -> Option<usize> {
    let mut depth = 0;
    let mut end: Option<usize> = None;
    for (i, token) in tokens.iter().enumerate().skip(pipe + 1) {
        if token.kind == TokenKind::Eof {
            break;
        }
        if is_blank(token.kind) {
            continue;
        }
        if let Some(end) = end.filter(|_| depth == 0) {
            let is_next = matches!(token.kind, TokenKind::Pipe | TokenKind::Comma);
            let is_below = token.pos.line > tokens[end].finish().line;
            if is_next || is_below && token.kind != TokenKind::Else {
                break;
            }
        }
        match token.kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth += 1,
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket if depth == 0 => break,
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => depth -= 1,
            _ => {}
        }
        end = Some(i);
    }
    end
}
