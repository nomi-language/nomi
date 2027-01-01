//! Between a call of a call and a pipe.
//!
//! Neither way changes what runs, or in what order: `a |> f(b)` is `f(a, b)`,
//! and both evaluate `a` first.

use nomi_syntax::ast::{
    Assertion, Binary, Binding, Block, Call, Dbg, ExprStmt, FieldAccess, GroupedExpr, If, Lambda,
    ListLit, MapLit, NamedArg, Node, NodeKind, Return, Span, StringInterp, StructLit, Syntax, Tap,
    Then, TryOp, TupleLit, Unary,
};
use nomi_syntax::shape::Shape;

use super::code::{binary, is_dot_call, is_pipe, made, needs_place, Code};
use super::Offer;

/// The calls around the range as a pipe. The first argument of the innermost
/// one leads, and each call is a stage. A call in another argument is a value
/// that its call takes, and stays.
pub fn to_pipe(code: &Code) -> Vec<Offer> {
    let is_call = |x: usize| code.is::<Call>(x).is_some();
    let first = code.innermost(is_call);
    let calls = first
        .into_iter()
        .chain({ first.into_iter() }.flat_map(|x| code.around(x)));
    let piped = calls.filter(|x| is_call(*x)).find_map(|x| {
        let leads = |x: &usize| {
            let parent = code.parts[*x].parent?;
            let call = code.is::<Call>(parent)?;
            let is_first = first_argument(call).is_some_and(|y| code.is_at(y, *x));
            (is_first && !code.is_stage(parent)).then_some(parent)
        };
        let top = std::iter::successors(Some(x), leads).last()?;
        piped(code, top)
    });
    let offer = |text| Offer {
        title: "Convert to pipe".into(),
        text,
    };
    piped.map(offer).into_iter().collect()
}

/// The first argument of a call, when it has no label.
fn first_argument(call: &Call) -> Option<&Node> {
    let first = call.args.first();
    first.filter(|x| !matches!(x.kind, NodeKind::NamedArg(_)))
}

fn piped(code: &Code, top: usize) -> Option<String> {
    // The first argument that the text of a stage has is not its first.
    if code.is_stage(top) {
        return None;
    }
    let mut chain = vec![(code.parts[top].head, code.is::<Call>(top)?)];
    let mut subject = None;
    while let Some(next) = first_argument(chain.last()?.1) {
        let NodeKind::Call(call) = &next.kind else {
            subject = Some(next.clone());
            break;
        };
        chain.push((&next.head, call));
    }
    if chain.len() < 2 || chain.iter().any(|x| is_dot_call(x.1)) {
        return None;
    }
    let subject = match subject {
        Some(x) => x,
        None => {
            let (head, call) = chain.pop()?;
            Syntax {
                head: head.clone(),
                kind: call.clone().into(),
            }
        }
    };
    if needs_place(subject.kind.inner()) {
        return None;
    }
    let place = code.span(top)?;
    let is_grouped =
        !stands_free(code, top) || is_in_stage_lambda(code, top) || is_last_of_inline_if(code, top);
    let is_stacked = chain.len() >= 2 && !is_grouped;
    let first = subject.head.pos;
    let mut out = subject;
    for (i, (head, call)) in chain.into_iter().rev().enumerate() {
        let mut stage = call.clone();
        stage.args.remove(0);
        let mut head = head.clone();
        // The formatter keeps a stage on the line that it is on.
        head.span = Span::default();
        head.pos.line = first.line + if is_stacked { i as u32 + 1 } else { 0 };
        let pos = head.pos;
        let stage = Syntax {
            head,
            kind: stage.into(),
        };
        out = binary(out, "|>", stage, pos);
    }
    if is_grouped {
        let expr = Box::new(out);
        out = made(GroupedExpr { expr }, first);
    }
    Some(
        code.doc
            .with(place.clone(), &code.render(&out, place.start)),
    )
}

/// Whether any expression can be where the node `at` is without parentheses.
pub fn stands_free(code: &Code, at: usize) -> bool {
    if let Some(call) = code.parent::<Call>(at) {
        return !code.is_at(&call.func, at);
    }
    if let Some(of) = code.parent::<Binary>(at) {
        return is_pipe(of) && code.is_at(&of.left, at);
    }
    holds_freely(code, at)
}

/// Whether what holds the node `at` marks where it ends: a statement, a
/// bracket, a comma.
pub fn holds_freely(code: &Code, at: usize) -> bool {
    let Some(parent) = code.parts[at].parent else {
        return false;
    };
    code.is::<NamedArg>(parent).is_some()
        || code.is::<Binding>(parent).is_some()
        || code.is::<ExprStmt>(parent).is_some()
        || code.is::<Return>(parent).is_some()
        || code.is::<ListLit>(parent).is_some()
        || code.is::<TupleLit>(parent).is_some()
        || code.is::<MapLit>(parent).is_some()
        || code.is::<StructLit>(parent).is_some()
        || code.is::<StringInterp>(parent).is_some()
        || code.is::<GroupedExpr>(parent).is_some()
        || code.is::<Block>(parent).is_some()
}

/// Whether the node `at` is all of the last branch of an `if` on one line,
/// where a `|>` would take the whole `if`.
fn is_last_of_inline_if(code: &Code, at: usize) -> bool {
    let mut around = code.around(at);
    let (Some(statement), Some(branch)) = (around.next(), around.next()) else {
        return false;
    };
    let of = code.parent::<If>(branch).filter(|x| x.inline);
    let id = code.parts[branch].head.id;
    code.is::<ExprStmt>(statement).is_some()
        && of.is_some_and(|x| {
            let last = x.otherwise.as_ref().map_or(x.then.head.id, |x| x.head.id);
            last == id
        })
}

/// Whether the node `at` is in the one expression of a `then` or a `tap`,
/// outside any bracket, where a `|>` would end the lambda.
fn is_in_stage_lambda(code: &Code, at: usize) -> bool {
    let mut from = at;
    for parent in code.around(at) {
        if code.is::<Lambda>(parent).is_some() {
            return code.parent::<Then>(parent).is_some() || code.parent::<Tap>(parent).is_some();
        }
        let goes_on = match (code.is::<Block>(parent), code.is::<Call>(parent)) {
            (Some(x), _) => !x.end.is_known(),
            (_, Some(x)) => code.is_at(&x.func, from),
            _ => {
                code.is::<Binary>(parent).is_some()
                    || code.is::<Unary>(parent).is_some()
                    || code.is::<TryOp>(parent).is_some()
                    || code.is::<Dbg>(parent).is_some()
                    || code.is::<ExprStmt>(parent).is_some()
                    || code.is::<FieldAccess>(parent).is_some()
            }
        };
        if !goes_on {
            return false;
        }
        from = parent;
    }
    false
}

/// The pipe around the range as calls of calls. One with a `then` stage stays:
/// it would call a lambda.
pub fn from_pipe(code: &Code) -> Vec<Offer> {
    let is_pipe = |x: usize| code.is::<Binary>(x).filter(|x| is_pipe(x));
    let nested = || {
        let first = code.innermost(|x| is_pipe(x).is_some())?;
        let leads = |x: &usize| {
            let parent = code.parts[*x].parent?;
            let is_left = |y: &Binary| code.is_at(&y.left, *x);
            is_pipe(parent).filter(|x| is_left(x)).map(|_| parent)
        };
        let top = std::iter::successors(Some(first), leads).last()?;
        let mut stages = Vec::new();
        let mut of = is_pipe(top)?;
        let subject = loop {
            stages.push(&*of.right);
            match &of.left.kind {
                NodeKind::Binary(x) if x.op.0 == "|>" => of = x,
                _ => break &*of.left,
            }
        };
        stages.reverse();
        let last = stages.len() - 1;
        let mut value = subject.clone();
        for (i, stage) in stages.into_iter().enumerate() {
            value = applied(stage, value, i == last)?;
        }
        let place = code.span(top)?;
        if !matches!(value.kind, NodeKind::Call(_)) && !stands_free(code, top) {
            let pos = value.head.pos;
            let expr = Box::new(value);
            value = made(GroupedExpr { expr }, pos);
        }
        Some(
            code.doc
                .with(place.clone(), &code.render(&value, place.start)),
        )
    };
    let offer = |text| Offer {
        title: "Convert from pipe".into(),
        text,
    };
    nested().map(offer).into_iter().collect()
}

/// What `stage` gives for `value`, without a pipe.
fn applied(stage: &Node, value: Node, is_last: bool) -> Option<Node> {
    let mut out = stage.clone();
    let value = Box::new(value);
    match &mut out.kind {
        NodeKind::Call(x) if !is_dot_call(x) => x.args.insert(0, *value),
        NodeKind::TryOp(TryOp { expr: x @ None })
        | NodeKind::Dbg(Dbg { expr: x @ None })
        | NodeKind::Case(nomi_syntax::ast::Case {
            value: x @ None, ..
        }) => *x = Some(value),
        NodeKind::Assertion(Assertion { expr: x @ None, .. }) if is_last => *x = Some(value),
        NodeKind::If(x) if x.cond.is_none() && x.cond_pattern.is_none() => x.cond = Some(value),
        _ => return None,
    }
    Some(out)
}
