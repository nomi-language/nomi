//! Between an `if` and a `case`, and a `case` for the value of an enum.
//!
//! Both forms test the same things in the same order. One that is over
//! literals reads its subject once for each rung of the `if`, so that has to
//! be a name or a field. A comment stays, or there is no offer, and what is
//! written has to read as what was meant.

use nomi_check::arena::TypeId;
use nomi_check::known::Item;
use nomi_check::program::Shape;
use nomi_check::types::TypeKind;
use nomi_complete::{Asked, Fill};
use nomi_format::render_node;
use nomi_syntax::ast::{
    Binding, Block, Call, Case, CaseBranch, ExprStmt, Head, If, IntLit, Node, NodeKind, Syntax,
    Trivia, TriviaKind, TypeIdent, WildcardPattern,
};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_all;
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::{Pos, TokenKind};

use super::code::{binary, is_pipe, made, Code};
use super::{Doc, Offer};

/// What writes the parts that a change adds to the document.
pub fn fill<'r>(doc: &Doc<'r>) -> Fill<'r> {
    Fill::new(&Asked {
        program: &doc.view.program,
        sources: &doc.view.sources,
        file: doc.file,
        text: doc.text,
        pos: Pos::new(1, 1),
        trigger: "",
        snippets: false,
        packages: &[],
        outside: &[],
    })
}

/// A `case` with an arm for each variant: below a binding, when the range is
/// at its name, and around a call.
pub fn matches(code: &Code) -> Vec<Offer> {
    let doc = code.doc;
    // The arms for the type of `of`, for a `case` in the place of `at`, whose
    // text starts at the byte `start`.
    let arms = |of: &Head, at: &Head, start: usize| {
        let patterns = fill(doc).patterns(code.type_of(of)?);
        let is_known = at.span.is_known();
        let pos = if is_known { at.span.start } else { at.pos };
        let indent = doc.indent(start);
        let arm = |x: &(String, String)| {
            let body = doc.placeholder(pos, &x.1);
            format!("{indent}    {} -> {body}\n", x.1)
        };
        let arms: String = patterns.iter().map(arm).collect();
        (!arms.is_empty()).then(|| format!("{arms}{indent}end"))
    };
    let of_binding = || {
        let (at, binding) = binding_at_name(code)?;
        let place = code.span(at)?;
        let arms = arms(&binding.value.head, code.parts[at].head, place.start)?;
        let name = &binding.name;
        let indent = doc.indent(place.start);
        let text = format!("\n{indent}case {name}\n{arms}");
        Some(Offer {
            title: format!("Pattern match on '{name}'"),
            text: doc.with(place.end..place.end, &text),
        })
    };
    let of_call = || {
        let is_whole = |x: usize| {
            let in_pipe = code.parent(x).is_some_and(is_pipe);
            code.is::<Call>(x).is_some() && !in_pipe
        };
        let at = code.innermost(is_whole)?;
        let head = code.parts[at].head;
        let place = code.span(at)?;
        let arms = arms(head, head, place.start)?;
        let text = format!("case {}\n{arms}", &doc.text[place.clone()]);
        let callee = callee(code.is::<Call>(at)?);
        Some(Offer {
            title: format!("Pattern match on the result of {callee}"),
            text: doc.with(place, &text),
        })
    };
    of_binding().into_iter().chain(of_call()).collect()
}

/// The binding, a statement, whose name the range is in.
pub fn binding_at_name<'r>(code: &Code<'_, 'r>) -> Option<(usize, &'r Binding)> {
    let mut all = (0..code.parts.len()).filter_map(|x| Some((x, code.is::<Binding>(x)?)));
    all.find(|(at, x)| {
        let start = code.doc.lines.offset(code.parts[*at].head.pos);
        let holds = start <= code.range.start && code.range.end <= start + x.name.len();
        holds && !x.name.starts_with('_') && code.parent::<Block>(*at).is_some()
    })
}

/// How a call writes what it calls.
fn callee(call: &Call) -> String {
    let own = name_of(&call.func).map(str::to_string);
    own.unwrap_or_else(|| match &call.func.kind {
        NodeKind::FieldAccess(x) => match name_of(&x.object) {
            Some(owner) => format!("{owner}.{}", x.field.kind.name),
            None => x.field.kind.name.to_string(),
        },
        _ => "the call".into(),
    })
}

/// The name that a node is.
pub fn name_of(node: &Node) -> Option<&str> {
    match &node.kind {
        NodeKind::Ident(x) => Some(&x.name),
        NodeKind::TypeIdent(x) => Some(&x.name),
        _ => None,
    }
}

/// The `if` whose head the range is in as a `case`, and the `case` as an `if`.
pub fn turned(code: &Code) -> Vec<Offer> {
    let Some(at) = at_head(code) else {
        return Vec::new();
    };
    if let Some(case) = code.is::<Case>(at) {
        let built = if_of(code, at, case);
        let offer = built.and_then(|x| offer(code, at, "Convert to if/else".into(), &x));
        return offer.into_iter().collect();
    }
    // The first `if` of a chain has the others in it.
    let above = |x: &usize| {
        let parent = code.parts[*x].parent?;
        let next = code.is::<If>(parent)?.otherwise.as_ref()?;
        code.is_at(next, *x).then_some(parent)
    };
    let top = std::iter::successors(Some(at), above).last().unwrap_or(at);
    let Some(of) = code.is::<If>(top) else {
        return Vec::new();
    };
    let head = code.parts[top].head;
    let built = match of.cond_pattern.is_some() {
        true => case_of_pattern(code, head, of),
        false => case_of_conditions(code, head, of),
    };
    let plain = built.and_then(|x| offer(code, top, "Convert to case".into(), &x));
    let literals = case_of_literals(code, head, of).and_then(|(subject, built)| {
        let title = format!("Convert to case on '{subject}'");
        offer(code, top, title, &built)
    });
    plain.into_iter().chain(literals).collect()
}

/// The innermost `if` or `case` whose head holds the range: up to the end of
/// its `then`, or of the line of its `case`. That of an `else if` starts at the
/// `else`.
fn at_head(code: &Code) -> Option<usize> {
    let lines = code.doc.lines;
    let head = |x: usize| {
        let start = lines.offset(code.parts[x].head.pos);
        if let Some(of) = code.is::<If>(x) {
            of.cond.as_ref()?;
            let is_rung = |y: &&If| y.otherwise.as_ref().is_some_and(|y| code.is_at(y, x));
            let above = code.parent::<If>(x).filter(is_rung);
            let above = above.map(|x| x.then.kind.end).filter(|x| x.is_known());
            let keyword = if of.inline { "then".len() } else { 0 };
            let end = lines.offset(of.then.head.pos) + keyword;
            return Some(above.map_or(start, |x| lines.offset(x))..end);
        }
        let of = code.is::<Case>(x).filter(|_| !code.is_stage(x))?;
        let from = match &of.value {
            Some(value) => code.span_of(&value.head)?.end,
            None => start + "case".len(),
        };
        Some(start..from + code.doc.text[from..].find('\n')?)
    };
    let holds = |x: &usize| {
        let head = head(*x);
        head.is_some_and(|x| x.start <= code.range.start && code.range.end <= x.end)
    };
    (0..code.parts.len()).rev().find(holds)
}

/// The change of the node `at` to `built`, when it keeps every comment and
/// the text reads as it.
fn offer(code: &Code, at: usize, title: String, built: &Node) -> Option<Offer> {
    let place = code.span(at)?;
    let text = code.render(built, place.start);
    if comments(&code.doc.text[place.clone()]) != comments(&text) {
        return None;
    }
    let start = code.doc.lines.at(place.start);
    let text = code.doc.with(place, &text);
    let nodes = parse_all(&lex(text.as_bytes())).ok()?;
    let mut found = None;
    walk(nodes.view(), &mut |head, shape| {
        let head = head.filter(|x| found.is_none() && x.pos == start);
        let kind = match (cast::<If>(shape), cast::<Case>(shape)) {
            (Some(x), _) => Some(NodeKind::from(x.clone())),
            (_, Some(x)) => Some(x.clone().into()),
            _ => None,
        };
        if let (Some(head), Some(kind)) = (head, kind) {
            let head = head.clone();
            found = Some(Syntax { head, kind });
        }
        found.is_none()
    });
    (render_node(&found?) == render_node(built)).then_some(Offer { title, text })
}

/// The comments of a text, sorted.
fn comments(text: &str) -> Vec<String> {
    let is_comment = |x: TokenKind| matches!(x, TokenKind::Comment | TokenKind::DocComment);
    let tokens = lex(text.as_bytes());
    let all = tokens.iter().filter(|x| is_comment(x.kind));
    let mut all: Vec<String> = all.map(|x| x.text.to_string()).collect();
    all.sort();
    all
}

type Arm = Syntax<CaseBranch>;

fn arm(pattern: Node, body: Node, pos: Pos) -> Arm {
    let kind = CaseBranch {
        pattern: Box::new(pattern),
        guard: None,
        body: Box::new(body),
        end: Pos::default(),
    };
    let head = Head::new(Default::default(), pos);
    Syntax { head, kind }
}

fn case(value: Option<Node>, branches: Vec<Arm>, pos: Pos) -> Node {
    let of = Case {
        value: value.map(Box::new),
        branches,
        stage_prefix: false,
    };
    made(of, pos)
}

/// One `if … then …` of a chain.
struct Rung<'r> {
    head: &'r Head,
    cond: &'r Node,
    then: &'r Syntax<Block>,
}

/// The rungs of the chain that the `if` of `head` starts, and its last `if`.
/// None when one of them has a pattern.
fn rungs<'r>(head: &'r Head, of: &'r If) -> Option<(Vec<Rung<'r>>, &'r Head, &'r If)> {
    let (mut head, mut of) = (head, of);
    let mut out = Vec::new();
    loop {
        if of.cond_pattern.is_some() {
            return None;
        }
        let cond = of.cond.as_deref()?;
        let then = &of.then;
        out.push(Rung { head, cond, then });
        match of.otherwise.as_deref() {
            Some(Syntax {
                head: next,
                kind: NodeKind::If(x),
            }) => (head, of) = (next, x),
            _ => return Some((out, head, of)),
        }
    }
}

/// The last arm, `_`, for the `else` of `last`. Without one it is `Unit`, which
/// the chain that starts at `top` must give.
fn rest_arm(code: &Code, top: &Head, head: &Head, last: &If) -> Option<Arm> {
    let wildcard = made(WildcardPattern {}, head.pos);
    match last.otherwise.as_deref() {
        Some(x) => {
            let NodeKind::Block(block) = &x.kind else {
                return None;
            };
            Some(arm(wildcard, arm_body(&x.head, block), x.head.pos))
        }
        None => {
            let name = "Unit".into();
            let unit = made(TypeIdent { name }, head.pos);
            is_unit(code, top).then(|| arm(wildcard, unit, head.pos))
        }
    }
}

fn is_unit(code: &Code, head: &Head) -> bool {
    let program = &code.doc.view.program;
    let ty = code.type_of(head).map(|x| program.types.kind(x));
    match ty {
        Some(TypeKind::Tuple(items)) => items.is_empty(),
        Some(TypeKind::Named(decl, _)) => program.known.is(*decl, Item::Unit),
        _ => false,
    }
}

fn case_of_conditions(code: &Code, head: &Head, of: &If) -> Option<Node> {
    let (rungs, last_head, last) = rungs(head, of)?;
    let arms = rungs.into_iter().map(|x| {
        let body = arm_body(&x.then.head, &x.then.kind);
        arm(x.cond.clone(), body, x.head.pos)
    });
    let rest = rest_arm(code, head, last_head, last)?;
    Some(case(None, arms.chain([rest]).collect(), head.pos))
}

/// The `case` for a chain that compares one name or field with literals, and
/// how that is written.
fn case_of_literals(code: &Code, head: &Head, of: &If) -> Option<(String, Node)> {
    let (rungs, last_head, last) = rungs(head, of)?;
    let mut subject: Option<(String, &Node)> = None;
    let mut seen = Vec::new();
    let mut arms = Vec::new();
    for rung in rungs {
        let NodeKind::Binary(test) = &rung.cond.kind else {
            return None;
        };
        if test.op.0 != "==" || !is_plain_read(&test.left) || !has_literals(code, &test.left) {
            return None;
        }
        let text = render_node(&test.left);
        let own = subject.get_or_insert((text.clone(), &test.left));
        let pattern = literal(&test.right)?;
        let written = render_node(&pattern);
        if own.0 != text || seen.contains(&written) {
            return None;
        }
        seen.push(written);
        let body = arm_body(&rung.then.head, &rung.then.kind);
        arms.push(arm(pattern, body, rung.head.pos));
    }
    arms.push(rest_arm(code, head, last_head, last)?);
    let (text, value) = subject?;
    Some((text, case(Some(value.clone()), arms, head.pos)))
}

/// Whether reading `node` twice does what reading it once does.
fn is_plain_read(node: &Node) -> bool {
    match &node.kind {
        NodeKind::Ident(_) => true,
        NodeKind::FieldAccess(x) => {
            matches!(x.object.kind, NodeKind::TypeIdent(_)) || is_plain_read(&x.object)
        }
        _ => false,
    }
}

/// Whether a literal pattern is for just the values that `==` that literal:
/// `node` is an `Int`, a `String`, a `Codepoint` or a subtype of one.
fn has_literals(code: &Code, node: &Node) -> bool {
    let program = &code.doc.view.program;
    let mut at: Option<TypeId> = code.type_of(&node.head);
    while let Some(ty) = at {
        at = match program.types.kind(ty) {
            TypeKind::Intersection(all) => all.first().copied(),
            TypeKind::Named(decl, _) => {
                let item = program.known.item(*decl);
                if matches!(item, Some(Item::Int | Item::String | Item::Codepoint)) {
                    return true;
                }
                match program.type_decl(*decl).map(|x| &x.shape) {
                    Some(Shape::Subtype { parents, .. }) => parents.first().copied(),
                    _ => None,
                }
            }
            _ => None,
        };
    }
    false
}

fn is_literal(node: &Node) -> bool {
    use NodeKind::{CodepointLit, IntLit, StringLit};
    matches!(node.kind, IntLit(_) | StringLit(_) | CodepointLit(_))
}

/// The pattern for the literal `node`.
fn literal(node: &Node) -> Option<Node> {
    if is_literal(node) {
        return Some(node.clone());
    }
    let NodeKind::Unary(negated) = &node.kind else {
        return None;
    };
    match &negated.right.kind {
        NodeKind::IntLit(x) if negated.op.0 == "-" && !x.lexeme.is_empty() => {
            let of = IntLit {
                value: -&x.value,
                lexeme: format!("-{}", x.lexeme).into(),
            };
            Some(made(of, node.head.pos))
        }
        _ => None,
    }
}

/// `case v` with `Pattern` and `_` for `if Pattern = v`.
fn case_of_pattern(code: &Code, head: &Head, of: &If) -> Option<Node> {
    let pattern = of.cond_pattern.as_deref()?.clone();
    let first = arm(pattern, arm_body(&of.then.head, &of.then.kind), head.pos);
    let rest = match of.otherwise.as_deref() {
        Some(x) if matches!(x.kind, NodeKind::If(_)) => {
            let wildcard = made(WildcardPattern {}, x.head.pos);
            arm(wildcard, x.clone(), x.head.pos)
        }
        _ => rest_arm(code, head, head, of)?,
    };
    let value = of.cond.as_deref()?.clone();
    Some(case(Some(value), vec![first, rest], head.pos))
}

/// Whether a statement leaves where it stands, which an arm can do too.
fn leaves(node: &Node) -> bool {
    use NodeKind::{Break, Continue, Return};
    matches!(node.kind, Return(_) | Break(_) | Continue(_))
}

/// A branch as the body of an arm: its one expression, or what leaves there,
/// when it has nothing else and no comment, and the block otherwise.
fn arm_body(head: &Head, block: &Block) -> Node {
    if let ([only], false) = (&block.stmts[..], has_comments(head)) {
        let is_bare = |x: &Node| !matches!(x.kind, NodeKind::Block(_)) && !has_comments(&x.head);
        match &only.kind {
            _ if has_comments(&only.head) => {}
            NodeKind::ExprStmt(x) if is_bare(&x.expr) => return (*x.expr).clone(),
            _ if leaves(only) => return only.clone(),
            _ => {}
        }
    }
    Syntax {
        head: head.clone(),
        kind: block.clone().into(),
    }
}

fn if_of(code: &Code, at: usize, of: &Case) -> Option<Node> {
    let head = code.parts[at].head;
    let (last, arms) = of.branches.split_last()?;
    let is_rest = |x: &Arm| matches!(x.kind.pattern.kind, NodeKind::WildcardPattern(_));
    let has_guard = of.branches.iter().any(|x| x.kind.guard.is_some());
    if arms.is_empty() || !is_rest(last) || has_guard {
        return None;
    }
    let rest = otherwise(code, head, last);
    let chain = |cond: &dyn Fn(&Arm) -> Node| {
        let arms = arms.iter().enumerate().rev();
        arms.fold(rest.clone(), |rest, (i, x)| {
            let pos = if i == 0 { head.pos } else { x.head.pos };
            Some(if_(cond(x), None, branch(x), rest, pos))
        })
    };
    let Some(value) = &of.value else {
        if arms.iter().any(is_rest) {
            return None;
        }
        return chain(&|x| (*x.kind.pattern).clone());
    };
    let all_literals = arms.iter().all(|x| is_literal(&x.kind.pattern));
    if all_literals && is_plain_read(value) && has_literals(code, value) {
        return chain(&|x| {
            let literal = (*x.kind.pattern).clone();
            binary((**value).clone(), "==", literal, x.head.pos)
        });
    }
    let [first] = arms else {
        return None;
    };
    if !is_test(&first.kind.pattern) {
        return None;
    }
    let pattern = Some((*first.kind.pattern).clone());
    let value = (**value).clone();
    Some(if_(value, pattern, branch(first), rest, head.pos))
}

fn if_(
    cond: Node,
    pattern: Option<Node>,
    then: Syntax<Block>,
    otherwise: Option<Node>,
    pos: Pos,
) -> Node {
    let of = If {
        cond: Some(Box::new(cond)),
        cond_pattern: pattern.map(Box::new),
        then: Box::new(then),
        otherwise: otherwise.map(Box::new),
        stage_prefix: false,
        inline: false,
    };
    made(of, pos)
}

/// Whether `if pattern = v` tests something.
fn is_test(pattern: &Node) -> bool {
    match &pattern.kind {
        NodeKind::AsPattern(x) => is_test(&x.pattern),
        NodeKind::IdentPattern(_)
        | NodeKind::WildcardPattern(_)
        | NodeKind::FloatLit(_)
        | NodeKind::DecimalLit(_)
        | NodeKind::PercentLit(_) => false,
        _ => !is_literal(pattern),
    }
}

/// The `else` for the last arm. There is none for `_ -> Unit` where the `case`
/// gives `Unit`, and an `if` goes on as an `else if`.
fn otherwise(code: &Code, head: &Head, last: &Arm) -> Option<Node> {
    let body = &last.kind.body;
    if !has_comments(&last.head) {
        if name_of(body) == Some("Unit") && is_unit(code, head) {
            return None;
        }
        if matches!(&body.kind, NodeKind::If(x) if x.cond.is_some()) {
            return Some((**body).clone());
        }
    }
    Some(branch(last).up())
}

/// The body of an arm as a branch, with the comments of the arm on its
/// statement.
fn branch(of: &Arm) -> Syntax<Block> {
    let body = &of.kind.body;
    if let NodeKind::Block(x) = &body.kind {
        return Syntax {
            head: body.head.clone(),
            kind: x.clone(),
        };
    }
    let pos = body.head.pos;
    let statement = match leaves(body) && !has_comments(&of.head) {
        true => (**body).clone(),
        false => {
            let expr = body.clone();
            let mut out = made(ExprStmt { expr }, pos);
            let own = of.head.comments();
            let comments = out.head.comments_mut();
            comments.leading = only_comments(&own.leading);
            comments.trailing = only_comments(&own.trailing);
            out
        }
    };
    Syntax {
        head: Head::new(Default::default(), pos),
        kind: Block {
            stmts: vec![statement],
            end: pos,
        },
    }
}

fn has_comments(head: &Head) -> bool {
    let own = head.comments();
    let mut all = own.leading.iter().chain(&own.trailing);
    all.any(|x| x.kind == TriviaKind::Comment)
}

fn only_comments(all: &[Trivia]) -> Vec<Trivia> {
    let own = all.iter().filter(|x| x.kind == TriviaKind::Comment);
    own.cloned().collect()
}
