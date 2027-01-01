//! The declaration that a request is about, as a list of its nodes.

use std::collections::HashMap;
use std::ops::Range;

use nomi_check::arena::TypeId;
use nomi_syntax::ast::{
    Binary, Block, Call, DotVariant, ErrorNode, Head, ListLit, MapLit, Node, NodeId, NodeKind, Op,
    StructLit, Syntax, TypeExpr, TypeKind,
};
use nomi_syntax::shape::{cast, Field, Shape, View};
use nomi_syntax::token::Pos;

use super::Doc;
use crate::lenses::items;

/// One node of the declaration.
#[derive(Clone, Copy)]
pub struct Part<'r> {
    pub head: &'r Head,
    pub shape: &'r dyn Shape,
    pub parent: Option<usize>,
    /// One past the last node below it.
    end: usize,
}

/// The function, `impl` or test that holds the start of a request's range, or
/// the functions of the type that does.
pub struct Code<'d, 'r> {
    pub doc: &'d Doc<'r>,
    /// The bytes that the user has selected, or the cursor.
    pub range: Range<usize>,
    /// Each node before those below it.
    pub parts: Vec<Part<'r>>,
    /// The place past the `end` of the declaration.
    pub end: Pos,
    ids: HashMap<NodeId, usize>,
}

impl<'d, 'r> Code<'d, 'r> {
    pub fn new(doc: &'d Doc<'r>, start: Pos, end: Pos) -> Option<Code<'d, 'r>> {
        let (start, end) = (start.min(end), start.max(end));
        let mut all = doc.nodes.iter().filter_map(declared);
        let holds = |x: &(_, Pos, Pos)| (x.1.line..=x.2.line).contains(&start.line);
        let (nodes, _, past) = all.find(holds)?;
        let mut out = Code {
            doc,
            range: doc.lines.offset(start)..doc.lines.offset(end),
            parts: Vec::new(),
            end: past,
            ids: HashMap::new(),
        };
        for node in nodes {
            out.add(node.view(), None);
        }
        Some(out)
    }

    fn add(&mut self, view: View<'r>, parent: Option<usize>) {
        match view {
            View::Node(head, shape) if shape.is_node() => {
                let at = self.parts.len();
                self.ids.entry(head.id).or_insert(at);
                self.parts.push(Part {
                    head,
                    shape,
                    parent,
                    end: at,
                });
                shape.fields(&mut |_, x| self.add(x, Some(at)));
                self.parts[at].end = self.parts.len();
            }
            // An arm or a parameter, which is a part of its node.
            View::Node(_, shape) | View::Record(shape) => {
                shape.fields(&mut |_, x| self.add(x, parent));
            }
            View::List(all) => all.each(&mut |x| self.add(x, parent)),
            _ => {}
        }
    }

    /// Whether a part of it does not parse. A change writes parts of it anew,
    /// and nothing says what such a part would be.
    pub fn is_damaged(&self) -> bool {
        (0..self.parts.len()).any(|x| self.is::<ErrorNode>(x).is_some())
    }

    /// The node `at` as a `T`, when it is one.
    pub fn is<T: Shape>(&self, at: usize) -> Option<&'r T> {
        cast(self.parts[at].shape)
    }

    /// Where a node is in the list.
    pub fn index(&self, of: &Node) -> Option<usize> {
        self.ids.get(&of.head.id).copied()
    }

    pub fn is_at(&self, of: &Node, at: usize) -> bool {
        of.head.id == self.parts[at].head.id
    }

    /// The node around `at`, as a `T` when it is one.
    pub fn parent<T: Shape>(&self, at: usize) -> Option<&'r T> {
        self.is(self.parts[at].parent?)
    }

    /// The nodes around `at`, the innermost first.
    pub fn around(&self, at: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.parts[at].parent, |x| self.parts[*x].parent)
    }

    /// `at` and the nodes below it.
    pub fn below(&self, at: usize) -> Range<usize> {
        at..self.parts[at].end
    }

    /// The bytes of the text that a node was read from.
    pub fn span(&self, at: usize) -> Option<Range<usize>> {
        self.span_of(self.parts[at].head)
    }

    pub fn span_of(&self, head: &Head) -> Option<Range<usize>> {
        let span = head.span;
        let lines = self.doc.lines;
        let out = lines.offset(span.start)..lines.offset(span.end);
        (span.is_known() && !out.is_empty()).then_some(out)
    }

    /// Where the text of a node starts.
    pub fn starts_at(&self, at: usize) -> Pos {
        let head = self.parts[at].head;
        match head.span.is_known() {
            true => head.span.start,
            false => head.pos,
        }
    }

    /// The deepest node that `keep` answers for and whose text holds the
    /// range.
    pub fn innermost(&self, keep: impl Fn(usize) -> bool) -> Option<usize> {
        let holds = |x: usize| {
            let span = self.span(x);
            span.is_some_and(|x| x.start <= self.range.start && self.range.end <= x.end)
        };
        (0..self.parts.len()).rev().find(|&x| keep(x) && holds(x))
    }

    /// Whether a node is a stage: it is after a `|>`.
    pub fn is_stage(&self, at: usize) -> bool {
        let pipe = self.parent::<Binary>(at);
        pipe.is_some_and(|x| is_pipe(x) && self.is_at(&x.right, at))
    }

    /// The statement that a node is in, and its block.
    pub fn statement(&self, at: usize) -> Option<(usize, &'r Block)> {
        let mut around = std::iter::once(at).chain(self.around(at));
        around.find_map(|x| Some((x, self.parent::<Block>(x)?)))
    }

    pub fn type_of(&self, head: &Head) -> Option<TypeId> {
        let values = &self.doc.view.program.values;
        values.get(&(self.doc.file, head.id)).copied()
    }

    /// `node` as the formatter writes it, for the place of the byte `at`.
    pub fn render(&self, node: &Node, at: usize) -> String {
        let text = nomi_format::render_node(node);
        let line = format!("\n{}", self.doc.indent(at));
        text.trim_end_matches('\n').replace('\n', &line)
    }
}

/// The nodes of a declaration that have code, where they start, and the place
/// past its `end`. A type has code from its first function on.
fn declared(node: &Node) -> Option<(&[Node], Pos, Pos)> {
    let end = match &node.kind {
        NodeKind::FuncDef(x) => x.body.as_ref()?.kind.end,
        NodeKind::ImplBlock(x) => x.end,
        NodeKind::TestDecl(x) => x.body.as_ref()?.kind.end,
        _ => {
            let items = items(node);
            let start = items.first()?.head.span.start;
            return Some((items, start, node.head.span.end));
        }
    };
    let end = end.right("end".len());
    Some((std::slice::from_ref(node), node.head.pos, end))
}

pub fn is_pipe(of: &Binary) -> bool {
    of.op.0 == "|>"
}

/// A node that a change makes, for the place of another one.
pub fn made(kind: impl Into<NodeKind>, pos: Pos) -> Node {
    Syntax {
        head: Head::new(NodeId::default(), pos),
        kind: kind.into(),
    }
}

pub fn binary(left: Node, op: &'static str, right: Node, pos: Pos) -> Node {
    let of = Binary {
        left: Box::new(left),
        op: Op(op),
        right: Box::new(right),
    };
    made(of, pos)
}

/// Whether a value takes its meaning from the type that its place expects.
pub fn needs_place(value: &dyn Shape) -> bool {
    let is_dot = |x: &Option<Box<TypeExpr>>| {
        let of = x.as_ref();
        of.is_some_and(|x| matches!(x.kind, TypeKind::DotVariantType(_)))
    };
    cast::<DotVariant>(value).is_some()
        || cast::<Call>(value).is_some_and(is_dot_call)
        || cast::<StructLit>(value).is_some_and(|x| x.type_name.is_none() || is_dot(&x.type_name))
        || cast::<ListLit>(value).is_some_and(|x| x.type_name.is_none() || is_dot(&x.type_name))
        || cast::<MapLit>(value).is_some_and(|x| x.entries.is_empty() || is_dot(&x.type_name))
}

/// Whether a call is of a variant that only its place names, `.Some(1)`.
pub fn is_dot_call(call: &Call) -> bool {
    matches!(call.func.kind, NodeKind::DotVariant(_))
}
