//! Which expressions a report or a debugger shows as they are written, and
//! how `nomi fmt` writes them.

use std::collections::{HashMap, HashSet};

use nomi_build::input::Str;
use nomi_format::render_node;
use nomi_syntax::ast::*;
use nomi_syntax::shape::{cast, walk, Field, View};

/// What the report of an assertion shows in place of a `"""` literal.
const MARK: &str = "\0left out\0";

/// The expressions of a body whose text it holds.
#[derive(Default)]
pub struct Texts {
    shown: HashSet<NodeId>,
    around: HashMap<NodeId, (Str, Str)>,
}

impl Texts {
    /// Whether a report shows the text of `node`, and what is around it in
    /// the assertion that leaves it out.
    pub fn of(&self, node: &Node) -> Option<Option<(Str, Str)>> {
        let id = node.head.id;
        let shown = self.shown.contains(&id);
        shown.then(|| self.around.get(&id).cloned())
    }

    fn write(&mut self, node: &Node) {
        self.shown.insert(node.head.id);
    }

    /// Adds what is in `view`. `checks` is whether a call is of
    /// `testing.check`.
    pub fn add(&mut self, view: View<'_>, checks: &dyn Fn(NodeId) -> bool) {
        walk(view, &mut |head, shape| {
            let is = |x: &Head| x.id;
            if let Some(x) = cast::<Dbg>(shape) {
                x.expr.iter().for_each(|x| self.write(x));
            } else if cast::<TryOp>(shape).is_some()
                || cast::<TaggedString>(shape).is_some()
                || cast::<PatternDestructure>(shape).is_some()
            {
                self.shown.extend(head.map(is));
            } else if let Some(x) = cast::<Binding>(shape) {
                self.write(&x.value);
            } else if let Some(x) = cast::<Subtests>(shape) {
                x.rows.iter().chain(&x.name).for_each(|x| self.write(x));
            } else if let Some(x) = cast::<Assertion>(shape) {
                x.expr.iter().for_each(|x| self.asserted(x));
            } else if let Some(x) = cast::<Call>(shape) {
                if let ([value], true) = (&x.args[..], head.is_some_and(|x| checks(x.id))) {
                    self.asserted(value);
                }
            } else if let Some(x) = cast::<Binary>(shape) {
                if x.op.0 == "|>" {
                    self.write(&x.left);
                    let right = ungrouped(&x.right);
                    self.write(right);
                    if let NodeKind::TryOp(_) = right.kind {
                        self.shown.extend(head.map(is));
                    }
                }
            }
            true
        });
    }

    /// Adds what the blocks of a test end in, which its report shows when it
    /// is a failure.
    pub fn ends(&mut self, view: View<'_>) {
        walk(view, &mut |_, shape| {
            if let Some(x) = cast::<Block>(shape) {
                if let Some(NodeKind::ExprStmt(x)) = x.stmts.last().map(|x| &x.kind) {
                    self.write(&x.expr);
                }
            } else if let Some(x) = cast::<Return>(shape) {
                x.value.iter().for_each(|x| self.write(x));
            }
            true
        });
    }

    /// Adds `root`, what an assertion is about: the report shows the value
    /// of each operand, and those of a comparison in one of its arms.
    fn asserted(&mut self, root: &Node) {
        self.operands_of(root);
        self.arounds(root);
        walk(root.view(), &mut |_, shape| {
            if let Some(x) = cast::<Binary>(shape) {
                if matches!(x.op.0, "==" | "!=" | "<" | ">" | "<=" | ">=") {
                    self.write(&x.left);
                    self.write(&x.right);
                }
            }
            cast::<Lambda>(shape).is_none()
        });
    }

    fn operands_of(&mut self, node: &Node) {
        self.write(node);
        let parts = match &node.kind {
            NodeKind::Binary(x) => vec![&*x.left, &*x.right],
            _ => operands(node),
        };
        parts.into_iter().for_each(|x| self.operands_of(x));
    }

    /// Adds the text around each `"""` literal that is a side or an argument
    /// of `root`, which the report leaves out.
    fn arounds(&mut self, root: &Node) {
        let triple = |x: &Node| match &x.kind {
            NodeKind::StringLit(x) => x.triple,
            NodeKind::StringInterp(x) => x.triple,
            _ => false,
        };
        let count = match &root.kind {
            NodeKind::Binary(_) => 2,
            NodeKind::Call(x) => x.args.len(),
            _ => 0,
        };
        for i in 0..count {
            let mut hole = root.clone();
            let part = match &mut hole.kind {
                NodeKind::Binary(x) if i == 0 => &mut x.left,
                NodeKind::Binary(x) => &mut x.right,
                NodeKind::Call(x) => match &mut x.args[i] {
                    Syntax {
                        kind: NodeKind::NamedArg(x),
                        ..
                    } => &mut *x.value,
                    x => x,
                },
                _ => continue,
            };
            let id = part.head.id;
            if !triple(part) || self.around.contains_key(&id) {
                continue;
            }
            part.kind = Ident { name: MARK.into() }.into();
            let text = render_node(&hole);
            let (before, after) = text.split_once(MARK).unwrap_or((&text, ""));
            self.around.insert(id, (before.into(), after.into()));
        }
    }
}

pub fn ungrouped(mut node: &Node) -> &Node {
    while let NodeKind::GroupedExpr(x) = &node.kind {
        node = &x.expr;
    }
    node
}

/// Whether `node` is a name, which the report of a call of it shows no value
/// for.
fn is_name(node: &Node) -> bool {
    match &node.kind {
        NodeKind::Ident(_)
        | NodeKind::TypeIdent(_)
        | NodeKind::SelfExpr(_)
        | NodeKind::DotVariant(_)
        | NodeKind::FilePath(_) => true,
        NodeKind::FieldAccess(x) => is_name(&x.object),
        _ => false,
    }
}

/// The expressions right below `node` that are evaluated whenever it is, as
/// they are written.
fn operands(node: &Node) -> Vec<&Node> {
    fn hole(part: &StringPart) -> Option<&Node> {
        match part {
            StringPart::Expr(StringExpr { expr }) => Some(&**expr),
            StringPart::Text(_) => None,
        }
    }
    fn parts(parts: &[StringPart]) -> Vec<&Node> {
        parts.iter().filter_map(hole).collect()
    }
    let mut out: Vec<&Node> = match &node.kind {
        NodeKind::Ascription(x) => vec![&x.value],
        NodeKind::Binary(x) => match x.op.0 {
            "and" | "or" | "|>" => vec![&x.left],
            _ => vec![&x.left, &x.right],
        },
        NodeKind::Call(x) => {
            let func = Some(&*x.func).filter(|x| !is_name(x));
            func.into_iter().chain(&x.args).collect()
        }
        NodeKind::Case(x) => x.value.as_deref().into_iter().collect(),
        NodeKind::Dbg(x) => x.expr.as_deref().into_iter().collect(),
        NodeKind::FieldAccess(x) => vec![&x.object],
        NodeKind::GroupedExpr(x) => vec![&x.expr],
        NodeKind::If(x) => x.cond.as_deref().into_iter().collect(),
        NodeKind::Is(x) => vec![&x.value],
        NodeKind::ListLit(x) => {
            let spreads = x.spreads.iter().map(|x| &*x.head);
            x.items.iter().chain(spreads).collect()
        }
        NodeKind::MapLit(x) => {
            let entries = x.entries.iter().flat_map(|x| [&*x.key, &*x.value]);
            let spreads = x.spreads.iter().map(|x| &*x.head);
            entries.chain(spreads).collect()
        }
        NodeKind::RangeLit(x) => x.start.iter().chain(&x.end).map(|x| &**x).collect(),
        NodeKind::StringInterp(x) => parts(&x.parts),
        NodeKind::TaggedString(x) => parts(&x.parts),
        NodeKind::StructLit(x) => {
            let fields = x.fields.iter().chain(&x.positional).map(|x| &*x.value);
            fields.chain(x.spread.as_deref()).collect()
        }
        NodeKind::TryOp(x) => x.expr.as_deref().into_iter().collect(),
        NodeKind::TupleLit(x) => x.items.iter().collect(),
        NodeKind::Unary(x) => vec![&x.right],
        NodeKind::Unwrap(x) => vec![&x.expr],
        _ => Vec::new(),
    };
    for x in &mut out {
        if let NodeKind::NamedArg(arg) = &x.kind {
            *x = &arg.value;
        }
    }
    out.sort_by_key(|x| (x.head.pos.line, x.head.pos.col));
    if let NodeKind::Binary(x) = &node.kind {
        if let ("|>", NodeKind::Call(_)) = (x.op.0, &x.right.kind) {
            out.extend(operands(&x.right));
        }
    }
    out
}

/// What a failed `must` shows of the value it is before, on one line.
pub fn must(node: &Node) -> Str {
    let text = render_node(node);
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines.join(" ").into()
}

/// A stage of a pipe as a debugger shows it: on one line, and cut after 60
/// characters.
pub fn stage(node: &Node) -> Str {
    let text = render_node(node);
    let text: Vec<&str> = text.split_whitespace().collect();
    let text = text.join(" ");
    match text.chars().count() > 60 {
        true => format!("{}…", text.chars().take(59).collect::<String>()).into(),
        false => text.into(),
    }
}
