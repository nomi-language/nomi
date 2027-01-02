//! Expressions: operators and their parentheses, literals and calls.

use nomi_syntax::ast::{
    Ascription, Binary, Call, Dbg, FieldAccess, GroupedExpr, Head, Is, ListLit, MapLit, NamedArg,
    Node, NodeId, NodeKind, RangeLit, Spread, StructFieldVal, StructLit, TupleLit, Unary,
};
use nomi_syntax::precedence::{operand_needs_parens, Side};

use crate::align::{Block, Item, Kind};
use crate::control::{emit_failing, emit_if, emit_tail_lambda, IfView};
use crate::doc::{
    cat, comment_after, concat, group, indent, line, text, with_column, Doc, Hard, Nil, INDENT,
    UNBOUNDED,
};
use crate::emit::{emit, emit_value_after, with_dangling};
use crate::layout::{fits, render, Tail};
use crate::list::{
    around_nodes, has_line_break, keeps_broken_lines, nodes_have_comments, number_list,
    number_texts, same_line_comment, Around, List,
};
use crate::pattern::emit_pattern;
use crate::pipe::{emit_pipe, with_pipe_dangling, Stacking};
use crate::tree::{
    broken_after_open, comments, end_line, has_comment, has_dangling, has_item_comments,
    items_broken_after_open, outer_trailing, parens_have_comments, pipe, start_line, too_deep,
    without_parens,
};
use crate::types::{type_args, type_open};

/// The token written after an operand, when it can join a bare name before
/// it into something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Next {
    Other,
    /// A `<`, which makes a name a call with type arguments: `(f) < a > (b)`
    /// is two comparisons, and `f<a>(b)` a call.
    Less,
}

/// The operator `n` applies last.
fn outermost_operator(n: &Node) -> Option<&'static str> {
    match &n.kind {
        NodeKind::Dbg(v) => v.expr.as_ref().map(|_| "dbg"),
        NodeKind::Binary(v) => Some(v.op.0),
        NodeKind::Is(_) => Some("is"),
        NodeKind::Ascription(_) => Some("as"),
        NodeKind::RangeLit(v) => Some(if v.inclusive { "..=" } else { ".." }),
        NodeKind::Unary(v) if v.op.0 == "not" => Some("not"),
        _ => None,
    }
}

fn parens(doc: Doc<'_>) -> Doc<'_> {
    cat!["(", doc, ")"]
}

/// `child` as the operand on `side` of the operator `op`, in parentheses
/// when it would be read differently without them.
pub(crate) fn emit_operand<'a>(child: &'a Node, op: &str, side: Side, next: Next) -> Doc<'a> {
    // The last branch of an `if` on one line takes in what follows it.
    if let NodeKind::If(v) = &child.kind {
        return emit_if(IfView::new(v), true);
    }
    if outermost_operator(child).is_some_and(|inner| operand_needs_parens(op, side, inner)) {
        return parens(emit(child));
    }
    if next == Next::Other {
        return emit(child);
    }
    let doc = match &child.kind {
        NodeKind::GroupedExpr(v) if !parens_have_comments(v) => {
            let inner = without_parens(&v.expr);
            match inner.kind {
                NodeKind::Ident(_) | NodeKind::FieldAccess(_) | NodeKind::TypeIdent(_) => {
                    parens(emit(inner))
                }
                _ => return emit(child),
            }
        }
        NodeKind::Binary(v) if v.op.0 != "|>" => emit_binary(&child.head, v, next),
        NodeKind::Binary(v) if matches!(&v.right.kind, NodeKind::TryOp(t) if t.expr.is_none()) => {
            return parens(emit(child));
        }
        NodeKind::Unary(v) => emit_unary(v, next),
        NodeKind::TryOp(v) => match v.expr.as_deref() {
            Some(expr) => emit_failing("try", expr, next),
            None => return emit(child),
        },
        NodeKind::Unwrap(v) => emit_failing("must", &v.expr, next),
        _ => return emit(child),
    };
    with_dangling(&child.head, doc)
}

pub(crate) fn emit_unary(v: &Unary, next: Next) -> Doc<'_> {
    let op = v.op.0;
    let space = if op == "not" { " " } else { "" };
    cat![op, space, emit_operand(&v.right, op, Side::Prefix, next)]
}

/// `dbg` takes in all of an expression but a pipe.
pub(crate) fn emit_dbg(v: &Dbg) -> Doc<'_> {
    let Some(expr) = v.expr.as_deref() else {
        return text("dbg");
    };
    let mut operand = emit(expr);
    if outermost_operator(expr).is_some_and(|op| operand_needs_parens("dbg", Side::Prefix, op)) {
        operand = parens(operand);
    }
    group(cat!["dbg ", operand])
}

pub(crate) fn emit_range(v: &RangeLit) -> Doc<'_> {
    cat![
        v.start.as_deref().map_or(Nil, emit),
        if v.inclusive { "..=" } else { ".." },
        v.end.as_deref().map_or(Nil, emit),
    ]
}

pub(crate) fn emit_grouped(v: &GroupedExpr) -> Doc<'_> {
    if has_item_comments(&v.expr.head) {
        // A comment inside the parentheses keeps them.
        return List::new("(", ")", vec![emit(&v.expr)])
            .last_comma(false)
            .commented(around_nodes([&*v.expr]), &[])
            .doc();
    }
    match &v.expr.kind {
        NodeKind::GroupedExpr(inner) => with_dangling(&v.expr.head, emit_grouped(inner)),
        _ if reads_alike_bare(&v.expr) => emit(&v.expr),
        _ => parens(emit(&v.expr)),
    }
}

/// Whether the formatter drops the parentheses around `n`.
fn reads_alike_bare(n: &Node) -> bool {
    matches!(
        n.kind,
        NodeKind::Ident(_)
            | NodeKind::SelfExpr(_)
            | NodeKind::TypeIdent(_)
            | NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::DecimalLit(_)
            | NodeKind::PercentLit(_)
            | NodeKind::CodepointLit(_)
            | NodeKind::StringLit(_)
            | NodeKind::StringInterp(_)
            | NodeKind::TaggedString(_)
            | NodeKind::DotVariant(_)
            | NodeKind::Call(_)
            | NodeKind::FieldAccess(_)
    )
}

/// An operator after the first operand of a chain, and its right operand.
struct Link<'a> {
    op: &'static str,
    right: Doc<'a>,
    /// The comments after the operand before it, which end that line.
    comments: Vec<&'a str>,
}

impl<'a> Link<'a> {
    fn comments(&self) -> impl Iterator<Item = Doc<'a>> + '_ {
        self.comments.iter().map(|c| same_line_comment(c))
    }

    fn on_line(&self) -> Doc<'a> {
        cat![" ", self.op, " ", self.right.clone()]
    }

    /// The link on the line of what is before it, or after a comment there on
    /// a line of its own.
    fn after(&self, chain: NodeId) -> Doc<'a> {
        if self.comments.is_empty() {
            return self.on_line();
        }
        let below = cat![
            Hard,
            Doc::OperatorAt(chain),
            self.op,
            " ",
            self.right.clone()
        ];
        concat(self.comments().chain([indent(below)]).collect())
    }
}

/// The comments after an operand, before an operator that starts the next
/// line: its own and those of the operands on its right edge.
fn comments_before_operator(n: &Node) -> Vec<&str> {
    let mut out = Vec::new();
    let mut next = Some(n);
    while let Some(n) = next {
        out.extend(comments(outer_trailing(n)));
        next = match &n.kind {
            NodeKind::Binary(v) if v.op.0 != "|>" => Some(&v.right),
            NodeKind::Unary(v) => Some(&v.right),
            _ => None,
        };
    }
    out
}

/// A chain of operators: `a and b and c` is one, and any other operation has
/// one link.
struct Chain<'a> {
    first: Doc<'a>,
    links: Vec<Link<'a>>,
    /// Whether it may break before its operators.
    breaks: bool,
}

fn chain(v: &Binary, next: Next) -> Chain<'_> {
    let op = v.op.0;
    let left_next = if op == "<" { Next::Less } else { Next::Other };
    let mut chain = match &v.left.kind {
        NodeKind::Binary(left)
            if matches!(op, "and" | "or") && left.op == v.op && !has_dangling(&v.left.head) =>
        {
            chain(left, left_next)
        }
        _ => Chain {
            first: emit_operand(&v.left, op, Side::Left, left_next),
            links: Vec::new(),
            breaks: pipe(&v.left).is_none(),
        },
    };
    // A line may start with other operators too, and those stay on the line
    // of the operand before them. A literal in brackets breaks inside them.
    chain.breaks &= matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=" | "and" | "or")
        && !matches!(
            v.right.kind,
            NodeKind::ListLit(_)
                | NodeKind::MapLit(_)
                | NodeKind::TupleLit(_)
                | NodeKind::StructLit(_)
        );
    chain.links.push(Link {
        op,
        right: emit_operand(&v.right, op, Side::Right, next),
        comments: comments_before_operator(&v.left),
    });
    chain
}

/// A binary operation other than a pipe. One too long for its line breaks
/// before its operators, with each right operand one indent in, unless its
/// first operand breaks anyway.
pub(crate) fn emit_binary<'a>(head: &Head, v: &'a Binary, next: Next) -> Doc<'a> {
    let id = head.id;
    let Chain {
        first,
        links,
        breaks,
    } = chain(v, next);
    let on_line = links.iter().map(|link| link.after(id));
    let inline = concat([first.clone()].into_iter().chain(on_line).collect());
    let (true, Some((last, before_last))) = (breaks, links.split_last()) else {
        return inline;
    };
    let mut rest = Vec::with_capacity(links.len() * 6);
    for link in &links {
        rest.extend(link.comments());
        rest.extend([
            if link.comments.is_empty() {
                line()
            } else {
                Hard
            },
            Doc::OperatorAt(id),
            text(link.op),
            text(" "),
            link.right.clone(),
        ]);
    }
    let broken = group(cat![first.clone(), indent(concat(rest))]);
    let comparison = !matches!(v.op.0, "and" | "or");
    // Up to the last operator, when the last operand is a literal that
    // breaks inside its brackets.
    let up_to_literal = (!comparison
        && ends_in_literal(&v.right)
        && links.iter().all(|link| link.comments.is_empty()))
    .then(|| {
        let links = before_last.iter().map(Link::on_line);
        concat([first.clone()].into_iter().chain(links).collect())
    });
    let last = (last.right.clone(), last.op.len() as isize);
    with_column(move |col, indent, width| {
        let room = width - col;
        if !fits(&first, None, room) || has_line_break(&first) {
            return inline.clone();
        }
        let (right, op) = &last;
        if !fits(right, None, width - indent - INDENT - op - 1) {
            let literal_opens = |up_to: &Doc| {
                fits(up_to, None, room)
                    && fits(&Nil, Some(&Tail::new(std::slice::from_ref(&inline))), room)
            };
            if comparison || up_to_literal.as_ref().is_some_and(literal_opens) {
                return inline.clone();
            }
        }
        broken.clone()
    })
}

/// Whether the right edge of `n` is a literal or a pattern in brackets that
/// keeps a line break after them.
fn ends_in_literal(n: &Node) -> bool {
    if has_dangling(&n.head) || has_item_comments(&n.head) {
        return false;
    }
    match &n.kind {
        NodeKind::Unary(v) => ends_in_literal(&v.right),
        NodeKind::Binary(v) => v.op.0 != "|>" && ends_in_literal(&v.right),
        NodeKind::Is(v) => ends_in_literal(&v.pattern),
        NodeKind::StructLit(_)
        | NodeKind::ListLit(_)
        | NodeKind::MapLit(_)
        | NodeKind::StructPattern(_) => true,
        _ => false,
    }
}

/// `value as Type`
pub(crate) fn emit_ascription(v: &Ascription) -> Doc<'_> {
    let value = emit_operand(&v.value, "as", Side::Left, Next::Other);
    cat![value, " as ", crate::types::type_doc(&v.ty)]
}

/// `value is Pattern`. An `or` pattern is in parentheses, since a bare `or`
/// there is the operator.
pub(crate) fn emit_is<'a>(head: &Head, v: &'a Is) -> Doc<'a> {
    fn is_or(n: &Node) -> bool {
        match &n.kind {
            NodeKind::OrPattern(_) => true,
            NodeKind::AsPattern(v) => is_or(&v.pattern),
            _ => false,
        }
    }
    let mut pattern = emit_pattern(&v.pattern);
    if is_or(&v.pattern) {
        pattern = parens(pattern);
    }
    let link = Link {
        op: "is",
        right: pattern,
        comments: comments_before_operator(&v.value),
    };
    cat![
        emit_operand(&v.value, "is", Side::Left, Next::Other),
        link.after(head.id)
    ]
}

/// `n` before a call's `(` or a field's `.`, which would join the operand of
/// a bare `try` or `must`.
fn emit_postfixed(n: &Node) -> Doc<'_> {
    match &n.kind {
        NodeKind::TryOp(v) if v.expr.is_some() => parens(emit(n)),
        NodeKind::Unwrap(_) => parens(emit(n)),
        _ => emit(n),
    }
}

pub(crate) fn emit_field_access(v: &FieldAccess) -> Doc<'_> {
    let object = emit_postfixed(&v.object);
    let field = &*v.field.kind.name;
    let mut parts = vec![object];
    parts.extend(comments(outer_trailing(&v.object)).map(comment_after));
    if parts.len() == 1 {
        parts.extend([text("."), text(field)]);
    } else {
        // The comment ends the line.
        parts.push(indent(cat![Hard, ".", field]));
    }
    concat(parts)
}

/// Whether a field's or an argument's value is the name itself, which is
/// written `name:`.
fn is_pun(name: &str, mut value: &Node) -> bool {
    while let NodeKind::GroupedExpr(v) = &value.kind {
        if parens_have_comments(v) || has_dangling(&value.head) {
            return false;
        }
        value = &v.expr;
    }
    matches!(&value.kind, NodeKind::Ident(v) if *v.name == *name)
}

pub(crate) fn emit_named_arg(v: &NamedArg) -> Doc<'_> {
    if is_pun(&v.name, &v.value) {
        return cat![&*v.name, ":"];
    }
    cat![&*v.name, ": ", emit(&v.value)]
}

/// One element of a row: every one but the first starts a column.
fn row_element<'a>(item: Item, i: usize, doc: Doc<'a>) -> Doc<'a> {
    match i.checked_sub(1) {
        Some(column) => cat![item.column(column), doc],
        None => doc,
    }
}

/// The block of items that are rows: tuples of one length, or calls of one
/// function with as many arguments, of two elements or more, without a
/// comment and with no lambda at the end.
fn rows(items: &[Node]) -> Option<Block> {
    #[derive(PartialEq)]
    enum Row {
        Tuple(usize),
        Call(String, usize),
    }
    let row = |n: &Node| {
        let n = without_dropped_parens(n);
        let (elements, row) = match &n.kind {
            NodeKind::TupleLit(v) => (&v.items, Row::Tuple(v.items.len())),
            NodeKind::Call(v) => {
                if matches!(v.args.last()?.kind, NodeKind::Lambda(_)) {
                    return None;
                }
                let head = render(&call_head(v), UNBOUNDED);
                (&v.args, Row::Call(head, v.args.len()))
            }
            _ => return None,
        };
        let is_row =
            elements.len() >= 2 && !has_dangling(&n.head) && !nodes_have_comments(elements);
        is_row.then_some(row)
    };
    let [first, _, ..] = items else {
        return None;
    };
    let first = row(first)?;
    let same = items[1..].iter().all(|n| row(n).as_ref() == Some(&first));
    same.then(|| Block::new(Kind::Rows))
}

/// `n` without the parentheses the formatter drops around it and that have no
/// comment beside them.
fn without_dropped_parens(mut n: &Node) -> &Node {
    fn dropped(v: &GroupedExpr) -> bool {
        !has_item_comments(&v.expr.head)
            && (matches!(v.expr.kind, NodeKind::GroupedExpr(_)) || reads_alike_bare(&v.expr))
    }
    while let NodeKind::GroupedExpr(v) = &n.kind {
        if has_dangling(&n.head) || !dropped(v) {
            break;
        }
        n = &v.expr;
    }
    n
}

fn emit_row(n: &Node, item: Item) -> Doc<'_> {
    let n = without_dropped_parens(n);
    match &n.kind {
        NodeKind::TupleLit(v) => {
            let items = v.items.iter().enumerate();
            let elements = items.map(|(i, e)| row_element(item, i, emit(e)));
            item.wrap(emit_tuple(&n.head, v, elements.collect()))
        }
        NodeKind::Call(v) => {
            let args = v.args.iter().enumerate();
            let args = args.map(|(i, a)| row_element(item, i, emit_arg(a)));
            item.wrap(cat![call_head(v), emit_args(v, args.collect())])
        }
        _ => emit(n),
    }
}

/// What a call writes before its arguments.
fn call_head(v: &Call) -> Doc<'_> {
    let func = emit_postfixed(&v.func);
    if v.type_args.is_empty() {
        return func;
    }
    cat![func, type_args(&v.type_args)]
}

pub(crate) fn emit_call(v: &Call) -> Doc<'_> {
    let head = call_head(v);
    let Some((last, leading)) = v.args.split_last() else {
        let mut list = List::new("(", ")", Vec::new());
        if has_comment(&v.end_trivia) {
            list = list.commented(Vec::new(), &v.end_trivia);
        }
        return cat![head, list.doc()];
    };
    if nodes_have_comments(&v.args) {
        // One argument has no comma after it.
        let list = List::new("(", ")", emit_arg_items(&v.args))
            .ends(&v.args)
            .last_comma(v.args.len() > 1)
            .commented(around_nodes(&v.args), &[]);
        return cat![head, list.doc()];
    }
    if let NodeKind::Lambda(lambda) = &last.kind {
        let leading = leading.iter().map(emit_arg).collect();
        return cat![head, emit_tail_lambda(leading, last, lambda)];
    }
    cat![head, emit_args(v, emit_arg_items(&v.args))]
}

/// The argument list of `v`, whose arguments are `args`.
fn emit_args<'a>(v: &'a Call, args: Vec<Doc<'a>>) -> Doc<'a> {
    let first = crate::list::first_line(&v.args);
    let broken = keeps_broken_lines(end_line(&v.func.head), first, &args);
    let list = List::new("(", ")", args)
        .ends(&v.args)
        .last_comma(v.args.len() > 1);
    if broken { list.broken() } else { list }.doc()
}

/// One argument. A pipeline is always one stage to a line.
fn emit_arg(n: &Node) -> Doc<'_> {
    match pipe(n) {
        Some(_) => with_pipe_dangling(n, emit_pipe(n, Stacking::Always)),
        None => emit(n),
    }
}

/// Each argument of a call. Named arguments align their values, and rows
/// their columns.
fn emit_arg_items<'a>(args: &'a [Node]) -> Vec<Doc<'a>> {
    let values = Block::new(Kind::Values);
    let rows = rows(args);
    let emit_one = |n: &'a Node| {
        let Node { head, kind } = n;
        match (kind, rows) {
            (NodeKind::NamedArg(v), _) if !is_pun(&v.name, &v.value) => {
                let item = values.item();
                let doc = cat![&*v.name, ": ", item.column(0), emit(&v.value)];
                with_dangling(head, item.wrap(doc))
            }
            (_, Some(rows)) => emit_row(n, rows.item()),
            _ => emit_arg(n),
        }
    };
    args.iter().map(emit_one).collect()
}

/// A tuple whose elements are `elements`.
pub(crate) fn emit_tuple<'a>(head: &Head, v: &'a TupleLit, elements: Vec<Doc<'a>>) -> Doc<'a> {
    let list = List::new("(", ")", elements).ends(&v.items);
    if nodes_have_comments(&v.items) || items_broken_after_open(head.pos.line, &v.items) {
        return list.commented(around_nodes(&v.items), &[]).doc();
    }
    list.doc()
}

/// The items of a literal and its spreads in the order written, each with
/// whether it is a spread.
fn with_spreads<'a, T>(
    items: impl IntoIterator<Item = T>,
    spreads: &'a [Spread],
    spread: impl Fn(&'a Spread) -> T,
) -> Vec<T> {
    let mut spreads = spreads.iter().peekable();
    let mut out = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        while let Some(s) = spreads.next_if(|s| s.at as usize <= i) {
            out.push(spread(s));
        }
        out.push(item);
    }
    out.extend(spreads.map(spread));
    out
}

/// The line the first item or spread of a literal starts on, or 0.
fn first_operand_line(first: Option<&Node>, spreads: &[Spread]) -> u32 {
    match spreads.first() {
        Some(spread) if spread.at == 0 => spread.pos.line,
        _ => first.map_or(0, |n| start_line(&n.head)),
    }
}

fn ends_in_spread(items: usize, spreads: &[Spread]) -> bool {
    spreads.last().is_some_and(|s| s.at as usize == items)
}

pub(crate) fn emit_list<'a>(n: &'a Node, v: &'a ListLit) -> Doc<'a> {
    let open = type_open(v.type_name.as_deref(), "[");
    // The row a spread is in keeps its items as they are.
    let rows = if v.spreads.is_empty() {
        rows(&v.items)
    } else {
        None
    };
    let items = v.items.iter().map(|item| match rows {
        Some(rows) => (item, emit_row(item, rows.item())),
        None => (item, emit(item)),
    });
    let spread = |s: &'a Spread| {
        let head = emit(&s.head);
        // The `..` of the spread and of a range would run together.
        let head = match s.head.kind {
            NodeKind::RangeLit(_) => parens(head),
            _ => head,
        };
        (&*s.head, cat!["..", head])
    };
    let (nodes, elements): (Vec<_>, Vec<_>) =
        with_spreads(items, &v.spreads, spread).into_iter().unzip();
    let written_broken = broken_after_open(
        n.head.pos.line,
        first_operand_line(v.items.first(), &v.spreads),
    );
    let forced = has_comment(&v.end_trivia)
        || nodes_have_comments(nodes.iter().copied())
        || too_deep(n, v.items.len());
    if !forced && v.spreads.is_empty() {
        if let Some(texts) = number_texts(&v.items) {
            return number_list(open, texts, written_broken);
        }
    }
    let list = List::new(open, "]", elements)
        .ends(nodes.iter().copied())
        .last_comma(!ends_in_spread(v.items.len(), &v.spreads));
    if forced || written_broken {
        return list.commented(around_nodes(nodes), &v.end_trivia).doc();
    }
    list.doc()
}

pub(crate) fn emit_map<'a>(n: &'a Node, v: &'a MapLit) -> Doc<'a> {
    struct Entry<'a> {
        /// The node with the entry's comments.
        first: &'a Node,
        last: &'a Node,
        doc: Doc<'a>,
    }
    let block = Block::new(Kind::Entries);
    let entries = v.entries.iter().map(|e| {
        let item = block.item();
        let doc = cat![emit(&e.key), item.column(0), " => ", emit(&e.value)];
        Entry {
            first: &e.key,
            last: &e.value,
            doc: item.wrap(doc),
        }
    });
    let entries = with_spreads(entries, &v.spreads, |s| Entry {
        first: &s.head,
        last: &s.head,
        doc: cat!["..", emit(&s.head)],
    });
    let around = around_nodes(entries.iter().map(|e| e.first));
    let commented = nodes_have_comments(entries.iter().map(|e| e.first));
    let ends: Vec<&Node> = entries.iter().map(|e| e.last).collect();
    let docs = entries.into_iter().map(|e| e.doc).collect();
    let list = List::new(type_open(v.type_name.as_deref(), "{"), "}", docs)
        .ends(ends)
        .last_comma(!ends_in_spread(v.entries.len(), &v.spreads));
    let first = first_operand_line(v.entries.first().map(|e| &*e.key), &v.spreads);
    if has_comment(&v.end_trivia)
        || commented
        || too_deep(n, v.entries.len())
        || broken_after_open(n.head.pos.line, first)
    {
        return list.commented(around, &v.end_trivia).doc();
    }
    list.doc()
}

pub(crate) fn emit_struct<'a>(n: &'a Node, v: &'a StructLit) -> Doc<'a> {
    let spread = v.spread.as_deref();
    let block = Block::new(Kind::Values);
    let field = |f: &'a StructFieldVal| {
        if is_pun(&f.name, &f.value) {
            return cat![&*f.name, ":"];
        }
        let item = block.item();
        item.wrap(emit_value_after(
            cat![&*f.name, ":"],
            item.column(0),
            &f.value,
        ))
    };
    let elements = spread
        .map(|n| cat!["..", emit(n)])
        .into_iter()
        .chain(v.fields.iter().map(field))
        .chain(v.positional.iter().map(|f| emit_positional(&f.value)));
    let values = || v.fields.iter().chain(&v.positional);
    let list = List::new(
        type_open(v.type_name.as_deref(), "{"),
        "}",
        elements.collect(),
    )
    .ends(spread.into_iter().chain(values().map(|f| &*f.value)));
    let first = match spread {
        Some(_) => v.spread_pos.line,
        None => v.fields.first().map_or(0, |f| f.pos.line),
    };
    let commented = spread.is_some_and(|n| has_item_comments(&n.head))
        || values().any(|f| !f.leading_comments.is_empty() || !f.trailing.is_empty());
    if commented
        || broken_after_open(n.head.pos.line, first)
        || has_comment(&v.end_trivia)
        || too_deep(n, v.fields.len())
    {
        let around = around_nodes(spread).into_iter();
        let around = around.chain(values().map(|f| Around {
            before: comments(&f.leading_comments).collect(),
            trailing: f.trailing.iter().map(|t| &*t.text).collect(),
            after: Vec::new(),
        }));
        return list.commented(around.collect(), &v.end_trivia).doc();
    }
    list.doc()
}

/// A value without a field name. A name keeps its parentheses: `{(age)}` is
/// not `{age:}`.
fn emit_positional(n: &Node) -> Doc<'_> {
    let NodeKind::GroupedExpr(v) = &n.kind else {
        return emit(n);
    };
    let mut inner = &*v.expr;
    while let NodeKind::GroupedExpr(v) = &inner.kind {
        if has_dangling(&inner.head) {
            break;
        }
        inner = &v.expr;
    }
    if parens_have_comments(v) || !matches!(inner.kind, NodeKind::Ident(_)) {
        return emit(n);
    }
    with_dangling(&n.head, parens(emit(inner)))
}
