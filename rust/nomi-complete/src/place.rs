//! What the position of the cursor is.
//!
//! The text is parsed again with a word at the cursor that no one writes, so
//! that whatever was typed becomes one name, and the way from the root of
//! that tree to the name says what the position is. Names and types still
//! come from the checked program.

use nomi_syntax::ast::{
    Binary, Block, Call, Case, CaseBranch, DotVariant, DotVariantType, EnumPattern, ErrorNode,
    ExprStmt, FieldAccess, GenericType, Head, Ident, IdentPattern, ImplConformance, ImportStmt,
    Node, NodeId, NodeKind, QualifiedType, SimpleType, StructFieldVal, StructLit, StructPattern,
    StructPatternField, Syntax, TestDecl, TypeIdent, With,
};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_resilient;
use nomi_syntax::shape::{cast, Field, Shape, View};
use nomi_syntax::token::{Token, TokenKind as T};

use crate::bodies::Bodies;
use crate::stubs::Site;
use crate::text;

/// The word at the cursor of the text that is parsed again.
pub(crate) const SENTINEL: &str = "zq9cursor";

/// Stands for an empty word where only the name of a type parses, such as the
/// variant after a lone `.`.
const UPPER: &str = "Zq9cursor";

/// What is written after the sentinel, in turn, until the parser keeps it:
/// each completes a construct that the cursor may stand in.
const SUFFIXES: [&str; 8] = [
    "", "()", ")", " then 0", " -> 0", " = 0", "} -> 0", "}) -> 0",
];

/// One step on the way from a root of the tree to the sentinel.
#[derive(Clone, Copy)]
pub(crate) struct Step<'t> {
    pub head: Option<&'t Head>,
    pub shape: &'t dyn Shape,
    /// The field of the step above that this one was read from.
    pub field: &'static str,
    /// The place in that field, when it is a list.
    pub index: usize,
}

impl<'t> Step<'t> {
    pub fn is<K: Shape>(&self) -> Option<&'t K> {
        cast(self.shape)
    }
}

/// The text of the tree that has the sentinel in it.
#[derive(Clone)]
pub(crate) struct Hit<'t> {
    path: Vec<Step<'t>>,
    /// The field of the last step that is the text.
    field: &'static str,
}

impl<'t> Hit<'t> {
    /// The step `up` above the one that has the text.
    pub fn up(&self, up: usize) -> Option<Step<'t>> {
        self.path.iter().rev().nth(up).copied()
    }

    pub fn above<K: Shape>(&self, up: usize) -> Option<&'t K> {
        self.up(up)?.is()
    }

    /// Whether `is` answers for a step on the way.
    pub fn has(&self, is: impl Fn(&Step<'t>) -> bool) -> bool {
        self.path.iter().any(is)
    }

    /// The field that the step `up` above was read from.
    pub fn field(&self, up: usize) -> &'static str {
        self.up(up).map_or("", |x| x.field)
    }

    fn is_name(&self) -> bool {
        self.field == "name"
    }

    /// The value that is piped into the step `up` above, when that is a stage
    /// or what a stage calls.
    fn piped(&self, up: usize) -> Option<&'t Node> {
        let calls = self.field(up) == "func" && self.above::<Call>(up + 1).is_some();
        let stage = up + usize::from(calls);
        let pipe = self.above::<Binary>(stage + 1)?;
        (pipe.op.0 == "|>" && self.field(stage) == "right").then_some(&*pipe.left)
    }
}

/// The text parsed again.
pub(crate) struct Parsed {
    /// Empty when no try kept the sentinel.
    nodes: Vec<Node>,
    sentinel: &'static str,
    line: u32,
    /// The name before the `.` at the cursor, when only the tokens tell.
    dotted: Option<Node>,
    /// The text with the sentinel alone, when it was tried.
    plain: Option<String>,
}

/// The word at the cursor, in bytes of the text.
#[derive(Clone, Copy)]
pub(crate) struct Word {
    pub start: usize,
    pub at: usize,
    pub end: usize,
}

/// What can stand at the cursor.
#[derive(Clone)]
pub(crate) enum Kind<'t> {
    /// Nothing that has a name yet: text, a comment, a new name.
    Nothing,
    TopLevel,
    Statement,
    Expr,
    /// A type, in the module that it is qualified with.
    Type(Option<&'t str>),
    Pattern,
    Arm(&'t Case, usize),
    /// A variant after a leading `.`. `clock` is set in the clock of a group
    /// that does not parse yet.
    Variant {
        clock: bool,
    },
    /// A name after `object.`.
    Member {
        object: &'t Node,
        piped: Option<&'t Node>,
        /// Whether a `with` changes it.
        with: bool,
    },
    Stage(&'t Node),
    Field(&'t StructLit),
    PatternField(&'t StructPattern),
    ImportPath(&'t ImportStmt, usize),
    ImportName(&'t ImportStmt),
    /// A line of a `group`, with the keywords of its other lines.
    Group(Vec<&'static str>),
    Boot,
    /// The name of a parameter in a signature.
    ParamName,
    /// A segment of a path, after these.
    Path(Vec<String>),
    DeriveInterface(Option<&'t ImplConformance>),
    DeriveType(&'t ImplConformance),
    /// A declaration in the body of an `impl`.
    Impl(Site),
}

pub(crate) struct Place<'t> {
    pub kind: Kind<'t>,
    pub hit: Option<Hit<'t>>,
    /// The parameter whose type is at the cursor, in a signature.
    pub param: Option<String>,
}

/// Parses `text` again with the sentinel at the cursor. With `fields`, a word
/// where a field of a struct starts is first read as one, which is what tells
/// the `{` of a struct from the `{` of a block.
pub(crate) fn parse(text: &str, word: Word, fields: bool) -> Parsed {
    let bytes = text.as_bytes();
    // Before the `?` that ends a name, so that it stays one word.
    let asks = word.at == word.end && word.at > word.start && bytes[word.at - 1] == b'?';
    let at = word.at - usize::from(asks);
    let line = 1 + bytes[..at].iter().filter(|x| **x == b'\n').count() as u32;
    let closers = text::closers(bytes, at);
    let mut suffixes: Vec<String> = SUFFIXES.iter().map(|x| x.to_string()).collect();
    if fields && text::may_start_field(bytes, word.start) {
        let rest = text[word.end..].trim_start_matches([' ', '\t']);
        let mut first = Vec::new();
        if closers.chars().next().is_some_and(|x| !rest.starts_with(x)) {
            first.push(format!(":{closers}"));
        }
        first.extend([":", ":} -> 0", ":}) -> 0"].map(String::from));
        suffixes.splice(0..0, first);
    } else {
        suffixes.push(":".into());
    }
    if !closers.is_empty() {
        suffixes.push(closers.clone());
        suffixes.push(format!(":{closers}"));
    }
    let sentinels: &[&'static str] = match word.at == word.start {
        true => &[SENTINEL, UPPER],
        false => &[SENTINEL],
    };
    let mut parsed = Parsed {
        nodes: Vec::new(),
        sentinel: SENTINEL,
        line,
        dotted: None,
        plain: None,
    };
    for suffix in &suffixes {
        for &sentinel in sentinels {
            let spliced = format!("{}{sentinel}{suffix}{}", &text[..at], &text[at..]);
            let nodes = parse_resilient(&lex(spliced.as_bytes())).nodes;
            if suffix.is_empty() && sentinel == SENTINEL {
                parsed.plain = Some(spliced);
            }
            parsed.sentinel = sentinel;
            parsed.nodes = nodes;
            if hit(&parsed).is_some() {
                return parsed;
            }
        }
    }
    parsed.nodes = Vec::new();
    parsed.dotted = parsed.plain.as_ref().and_then(|x| {
        let tokens = lex(x.as_bytes());
        let dot = before(&tokens, sentinel_token(&tokens)?)?;
        (tokens[dot].kind == T::Dot).then(|| dotted(&tokens, dot))?
    });
    parsed
}

/// Where the parser kept the sentinel, outside what it skipped.
fn hit(parsed: &Parsed) -> Option<Hit<'_>> {
    let mut last = 0;
    for node in &parsed.nodes {
        let span = node.head.span;
        let holds = !span.is_known() || last <= parsed.line && span.end.line >= parsed.line;
        last = last.max(span.end.line);
        if !holds {
            continue;
        }
        let mut path = Vec::new();
        let found = find(node.view(), "", 0, parsed.sentinel, &mut path);
        if let Some(field) = found {
            return Some(Hit { path, field });
        }
    }
    None
}

/// The first field below `view` with the sentinel in its text. `path` is then
/// the way to what has that field.
fn find<'t>(
    view: View<'t>,
    field: &'static str,
    index: usize,
    sentinel: &str,
    path: &mut Vec<Step<'t>>,
) -> Option<&'static str> {
    let (head, shape) = match view {
        View::Node(head, shape) => (Some(head), shape),
        View::Record(shape) => (None, shape),
        View::List(list) => {
            let (mut found, mut index) = (None, 0);
            list.each(&mut |x| {
                // A list of texts has no step of its own.
                if found.is_none() {
                    found = find(x, field, index, sentinel, path);
                }
                index += 1;
            });
            return found;
        }
        _ => return None,
    };
    if cast::<ErrorNode>(shape).is_some() {
        return None;
    }
    path.push(Step {
        head,
        shape,
        field,
        index,
    });
    let mut found = None;
    shape.fields(&mut |name, value| {
        if found.is_none() {
            found = match value {
                View::Text(text) => text.contains(sentinel).then_some(name),
                value => find(value, name, 0, sentinel, path),
            };
        }
    });
    if found.is_none() {
        path.pop();
    }
    found
}

/// What the cursor of `parsed` stands at.
pub(crate) fn place<'t>(parsed: &'t Parsed, text: &str, word: Word) -> Place<'t> {
    let mut place = Place {
        kind: Kind::Nothing,
        hit: hit(parsed),
        param: None,
    };
    let plain = parsed.plain.as_deref().unwrap_or("");
    let tokens = lex(plain.as_bytes());
    if let Some(hit) = &place.hit {
        place.kind = in_tree(hit);
        // No `,` separates the word from the value before it.
        let field = matches!(place.kind, Kind::Field(_));
        if field && !text::starts_field(text.as_bytes(), word.start) {
            place.kind = Kind::Nothing;
        }
    } else if let Some(path) = text::path_before(text, word.start) {
        place.kind = Kind::Path(path);
        return place;
    } else {
        place.kind = in_tokens(parsed, &tokens);
    }
    if let Some(at) = sentinel_token(&tokens) {
        parameter(&mut place, &tokens, at, text, word);
    }
    place
}

fn in_tree<'t>(hit: &Hit<'t>) -> Kind<'t> {
    let Some(leaf) = hit.up(0) else {
        return Kind::Nothing;
    };
    let name = hit.is_name();
    if leaf.is::<StructPatternField>().is_some() && name {
        if let Some(pattern) = hit.above(1) {
            return Kind::PatternField(pattern);
        }
    }
    if leaf.is::<Ident>().is_some() || leaf.is::<TypeIdent>().is_some() {
        return if name { a_name(hit) } else { Kind::Nothing };
    }
    if leaf.is::<SimpleType>().is_some() || leaf.is::<GenericType>().is_some() {
        let derive = hit.above::<ImplConformance>(1).filter(|x| x.derive);
        return match (derive, leaf.field) {
            _ if !name => Kind::Nothing,
            (Some(derive), "interface") => Kind::DeriveInterface(Some(derive)),
            (Some(derive), "receiver") => Kind::DeriveType(derive),
            (_, "variant") if hit.above::<EnumPattern>(1).is_some() => Kind::Pattern,
            (_, "member") => Kind::Type(hit.above::<QualifiedType>(1).map(|x| &*x.module)),
            _ => Kind::Type(None),
        };
    }
    if leaf.is::<QualifiedType>().is_some() && hit.field == "module" {
        return Kind::Type(None);
    }
    if leaf.is::<DotVariant>().is_some() || leaf.is::<DotVariantType>().is_some() {
        return Kind::Variant { clock: false };
    }
    if leaf.is::<IdentPattern>().is_some() {
        let of = hit.above::<Case>(2);
        let arm = hit.above::<CaseBranch>(1).is_some() && leaf.field == "pattern";
        return match (of, hit.up(1)) {
            (Some(case), Some(branch)) if arm => Kind::Arm(case, branch.index),
            _ => Kind::Pattern,
        };
    }
    if leaf.is::<StructFieldVal>().is_some() && name {
        if let Some(literal) = hit.above(1) {
            return Kind::Field(literal);
        }
    }
    Kind::Nothing
}

/// The sentinel is a name, and what it is a part of says where it stands.
fn a_name<'t>(hit: &Hit<'t>) -> Kind<'t> {
    let field = hit.field(0);
    if let Some(access) = hit.above::<FieldAccess>(1) {
        if field == "field" {
            return Kind::Member {
                object: &access.object,
                piped: hit.piped(1),
                with: hit.above::<With>(2).is_some() && hit.field(1) == "target",
            };
        }
    }
    if let Some(import) = hit.above::<ImportStmt>(1) {
        return match field {
            "module_path" => Kind::ImportPath(import, hit.up(0).map_or(0, |x| x.index)),
            "names" => Kind::ImportName(import),
            _ => Kind::Nothing,
        };
    }
    if let Some(piped) = hit.piped(0) {
        return Kind::Stage(piped);
    }
    let called = field == "func" && hit.above::<Call>(1).is_some();
    let up = usize::from(called);
    if hit.field(up) == "boot" && hit.above::<TestDecl>(up + 1).is_some() {
        return Kind::Boot;
    }
    if hit.above::<ExprStmt>(1).is_some() {
        if hit.above::<Block>(2).is_some() {
            return Kind::Statement;
        }
        if hit.up(2).is_none() {
            return Kind::TopLevel;
        }
    }
    Kind::Expr
}

pub(crate) fn sentinel_token(tokens: &[Token]) -> Option<usize> {
    let named = |x: &Token| matches!(x.kind, T::Ident | T::TypeIdent) && x.text.contains(SENTINEL);
    tokens.iter().position(named)
}

/// The token before `at` on its line.
fn before(tokens: &[Token], at: usize) -> Option<usize> {
    let before = at.checked_sub(1)?;
    (tokens[before].pos.line == tokens[at].pos.line).then_some(before)
}

/// The token before `at`, over line breaks and comments.
fn significant(tokens: &[Token], at: usize) -> Option<usize> {
    let skipped = |x: &Token| {
        matches!(
            x.kind,
            T::Newline | T::BlankLine | T::Comment | T::DocComment
        )
    };
    tokens[..at].iter().rposition(|x| !skipped(x))
}

/// What the tokens before the cursor say of a position that no parse kept.
fn in_tokens<'t>(parsed: &'t Parsed, tokens: &[Token]) -> Kind<'t> {
    let Some(at) = sentinel_token(tokens) else {
        return Kind::Nothing;
    };
    let previous = before(tokens, at);
    let word = |x: Option<usize>, word: &str| x.filter(|&x| tokens[x].is_word(word));
    if word(previous, "derive").is_some_and(|x| tokens[x].pos.col == 1) {
        return Kind::DeriveInterface(None);
    }
    if let Some(has) = group_line(tokens, at) {
        return Kind::Group(has);
    }
    // A group does not parse before one of its tests has a body.
    if word(previous, "boot").is_some_and(|x| group_line(tokens, x).is_some()) {
        return Kind::Boot;
    }
    if let Some(dot) = previous.filter(|&x| tokens[x].kind == T::Dot) {
        if let Some(object) = &parsed.dotted {
            return Kind::Member {
                object,
                piped: None,
                with: false,
            };
        }
        let clock = word(before(tokens, dot), "clock");
        return Kind::Variant {
            clock: clock.is_some_and(|x| group_line(tokens, x).is_some()),
        };
    }
    match tokens[at].pos.col {
        1 => Kind::TopLevel,
        _ => Kind::Expr,
    }
}

/// `a.b` from the names that end at the token `dot`.
fn dotted(tokens: &[Token], dot: usize) -> Option<Node> {
    let is_name = |x: &Token| matches!(x.kind, T::Ident | T::TypeIdent);
    let mut names = Vec::new();
    let mut next = dot;
    while let Some(at) = next.checked_sub(1) {
        let name = &tokens[at];
        if !is_name(name) || !name.touches(&tokens[next]) {
            break;
        }
        names.push(name);
        match at.checked_sub(1) {
            Some(before) if tokens[before].kind == T::Dot => next = before,
            _ => break,
        }
    }
    let head = |x: &Token| Head::new(NodeId(u32::MAX), x.pos);
    let ident = |x: &Token| Ident {
        name: (*x.text).into(),
    };
    let first = names.pop()?;
    let start = Syntax {
        head: head(first),
        kind: match first.kind {
            T::Ident => NodeKind::from(ident(first)),
            _ => NodeKind::from(TypeIdent {
                name: (*first.text).into(),
            }),
        },
    };
    Some(names.into_iter().rev().fold(start, |object, name| {
        let field = Syntax {
            head: head(name),
            kind: ident(name),
        };
        let access = FieldAccess {
            object: Box::new(object),
            field: Box::new(field),
        };
        Syntax {
            head: head(name),
            kind: access.into(),
        }
    }))
}

/// The keywords of the other lines of the `group` that the token `at` starts
/// a line of.
fn group_line(tokens: &[Token], at: usize) -> Option<Vec<&'static str>> {
    if before(tokens, at).is_some() {
        return None;
    }
    let bodies = Bodies::new(tokens);
    let open = bodies.around(at)?;
    let named = tokens.get(open + 1).is_some_and(|x| x.kind == T::StringLit);
    if !tokens[open].is_word("group") || !named {
        return None;
    }
    let end = bodies.end(open).unwrap_or(tokens.len());
    let (mut has, mut depth, mut starts) = (Vec::new(), 0, true);
    for (i, token) in tokens.iter().enumerate().take(end).skip(open + 2) {
        match token.kind {
            _ if i == at => {}
            T::Newline | T::Semicolon | T::BlankLine | T::Comment => {
                starts = depth == 0;
                continue;
            }
            T::LBrace | T::LParen | T::LBracket => depth += 1,
            T::RBrace | T::RParen | T::RBracket => depth -= 1,
            _ if depth == 0 && starts && bodies.around(i) == Some(open) => {
                let words = ["clock", "boot", "setup"];
                has.extend(words.into_iter().find(|x| token.is_word(x)));
                has.extend((token.kind == T::Test).then_some("test"));
            }
            _ => {}
        }
        starts = false;
    }
    Some(has)
}

/// Reads a parameter of a signature from the tokens, since a signature that
/// is being typed has no `)` or body yet.
fn parameter(place: &mut Place, tokens: &[Token], at: usize, text: &str, word: Word) {
    let previous = significant(tokens, at);
    if let Some(colon) = previous.filter(|&x| tokens[x].kind == T::Colon) {
        let name = significant(tokens, colon).filter(|&x| tokens[x].kind == T::Ident);
        let Some(name) = name.filter(|&x| in_signature(tokens, significant(tokens, x))) else {
            return;
        };
        place.kind = Kind::Type(None);
        place.param = Some(tokens[name].text.to_string());
        return;
    }
    if tokens[at].kind != T::Ident || !in_signature(tokens, previous) {
        return;
    }
    let typed = tokens.get(at + 1).is_some_and(|x| x.kind == T::Colon);
    place.kind = Kind::Nothing;
    if !typed && word.start < word.at && word.at == word.end {
        place.kind = Kind::ParamName;
        place.param = Some(text[word.start..word.at].to_string());
    }
}

/// Whether the token `at`, the `(` or `,` before a parameter, is in the
/// parameters of a function with a name.
fn in_signature(tokens: &[Token], at: Option<usize>) -> bool {
    let Some(at) = at else {
        return false;
    };
    let open = match tokens[at].kind {
        T::LParen => Some(at),
        T::Comma => {
            let mut depth = 0;
            // Far enough for any signature.
            let mut before = (at.saturating_sub(400)..at).rev();
            loop {
                let Some(i) = before.next() else {
                    break None;
                };
                match tokens[i].kind {
                    T::RParen | T::RBracket | T::RBrace | T::Gt => depth += 1,
                    T::LParen if depth == 0 => break Some(i),
                    // The parameters of a lambda, or no list of them.
                    T::LBracket | T::LBrace | T::Lt | T::Fn if depth == 0 => break None,
                    T::LParen | T::LBracket | T::LBrace | T::Lt => depth -= 1,
                    _ => {}
                }
            }
        }
        _ => None,
    };
    let Some(mut name) = open.and_then(|x| significant(tokens, x)) else {
        return false;
    };
    if tokens[name].kind == T::Gt {
        let mut depth = 0;
        let start = tokens[..=name].iter().rposition(|x| {
            depth += i32::from(x.kind == T::Gt) - i32::from(x.kind == T::Lt);
            depth == 0
        });
        let Some(before) = start.and_then(|x| significant(tokens, x)) else {
            return false;
        };
        name = before;
    }
    let keyword = significant(tokens, name);
    tokens[name].kind == T::Ident && keyword.is_some_and(|x| tokens[x].kind == T::Fn)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the cursor `^` of `source` stands at.
    fn kind(source: &str) -> String {
        let at = source.find('^').expect("a cursor");
        let text = source.replace('^', "");
        let (start, end) = text::word_bounds(&text, at);
        let word = Word { start, at, end };
        let parsed = parse(&text, word, true);
        let place = place(&parsed, &text, word);
        let param = place.param.unwrap_or_default();
        match place.kind {
            Kind::Nothing => "nothing".into(),
            Kind::TopLevel => "top level".into(),
            Kind::Statement => "statement".into(),
            Kind::Expr => "expression".into(),
            Kind::Type(module) => format!("type {}{param}", module.unwrap_or("")),
            Kind::Pattern => "pattern".into(),
            Kind::Arm(_, branch) => format!("arm {branch}"),
            Kind::Variant { clock } => format!("variant {clock}"),
            Kind::Member { piped, with, .. } => format!("member {} {with}", piped.is_some()),
            Kind::Stage(_) => "stage".into(),
            Kind::Field(_) => "field".into(),
            Kind::PatternField(_) => "pattern field".into(),
            Kind::ImportPath(_, at) => format!("import path {at}"),
            Kind::ImportName(_) => "import name".into(),
            Kind::Group(has) => format!("group {}", has.join(" ")),
            Kind::Boot => "boot".into(),
            Kind::ParamName => format!("parameter {param}"),
            Kind::Path(path) => format!("path {}", path.join("/")),
            Kind::DeriveInterface(of) => format!("derive {}", of.is_some()),
            Kind::DeriveType(_) => "derive for".into(),
            Kind::Impl(_) => "impl".into(),
        }
    }

    #[test]
    fn a_position_is_what_the_tree_has_there() {
        let cases = [
            ("st^", "top level"),
            ("fn f() -> Int\n  x^\nend\n", "statement"),
            ("fn f() -> Int\n  1 + x^\nend\n", "expression"),
            ("fn f() -> Int\n  g(^)\nend\n", "expression"),
            ("fn f() -> Int\n  Iter.ma^\nend\n", "member false false"),
            ("fn f() -> Int\n  x.^\nend\n", "member false false"),
            (
                "fn f() -> Int\n  xs |> Iter.ma^\nend\n",
                "member true false",
            ),
            ("fn f() -> Int\n  xs |> ma^\nend\n", "stage"),
            ("fn f() -> Int\n  xs |> ^\nend\n", "stage"),
            ("fn f(x: In^) -> Int\n  x\nend\n", "type x"),
            ("fn f(x: Int) -> io.Re^\n  x\nend\n", "type io"),
            ("fn f(ga^", "parameter ga"),
            ("fn f(a: Int, ga^", "parameter ga"),
            ("import std::io^\n", "import path 1"),
            ("fn f() -> P\n  P{a^}\nend\n", "field"),
            ("fn f() -> P\n  P{a: 1, ^\nend\n", "field"),
            (
                "fn f() -> P\n  admin::reports::da^\nend\n",
                "path admin/reports",
            ),
            ("fn f() -> P\n  .So^\nend\n", "variant false"),
            ("derive Eq^", "derive false"),
            ("derive Eq^ for P\n", "derive true"),
            ("derive Equatable for P^\n", "derive for"),
            ("fn f() -> P\n  \"a^\"\nend\n", "nothing"),
            ("group \"g\"\n  clock .frozen\n  ^\nend\n", "group clock"),
        ];
        for (source, want) in cases {
            assert_eq!(kind(source), want, "{source}");
        }
    }
}
