//! `_` written where a value goes, which is an error that says what the place
//! asks for: the type, the names in scope that have it, and the lambda that a
//! call with arguments left out was meant to be.

use nomi_syntax::ast::{self, Node, NodeKind};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::{LocalId, TypeId};
use crate::diagnostic::Problem;
use crate::infer::Mode;
use crate::program::{DeclKind, Meaning};
use crate::source::starts_at;

use super::names::Found;
use super::syntax::argument;
use super::{Checker, Frame, Ty};

/// The most names that a hint lists.
const MOST_NAMES: usize = 8;

fn is_hole(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::Ident(x) if *x.name == *"_")
}

impl<'a> Checker<'_, 'a> {
    /// Reports the `_` that `node` is.
    pub(super) fn hole_in(&mut self, node: &'a Node, want: Ty) -> Ty {
        let pos = node.head.pos;
        let mut help = Vec::new();
        let holder = self.holder_of(pos);
        if let Some((call, stage)) = holder {
            let holes = call.args.iter().map(argument).filter(|x| is_hole(x));
            let holes: Vec<Pos> = holes.map(|x| x.head.pos).collect();
            // One mistake is one error.
            if holes.first() != Some(&pos) {
                return None;
            }
            help.push(self.as_lambda(call, stage, &holes));
        }
        // As in Go, an argument of a function without type parameters is not
        // told what is asked of it.
        let told = holder.is_none_or(|x| self.is_generic(&x.0.func));
        if let Some(want) = want.filter(|_| told) {
            let want = self.resolved(want);
            if !self.open(want) {
                let shown = self.program().display(want);
                help.push(format!(
                    "as a hole, it stands for a value of type `{shown}`"
                ));
                let names = self.names_for(want);
                if !names.is_empty() {
                    let names = names.join(", ");
                    help.push(format!("in scope with that type: {names}"));
                }
            }
        }
        self.problem_helped(pos, Problem::DiscardRead, help, None);
        None
    }

    /// The call that the node at `pos` is an argument of, and whether that is
    /// a stage of a pipe.
    fn holder_of(&self, pos: Pos) -> Option<(&'a ast::Call, bool)> {
        let mut found = None;
        let mut stages = Vec::new();
        let tree = &self.declared.sources[self.file()].tree;
        walk(tree.view(), &mut |head, shape| {
            if let Some(x) = cast::<ast::Binary>(shape).filter(|x| x.op.0 == "|>") {
                stages.push(x.right.head.id);
            }
            if let Some(call) = cast::<ast::Call>(shape) {
                if call.args.iter().any(|x| argument(x).head.pos == pos) {
                    found = Some((call, head.is_some_and(|x| stages.contains(&x.id))));
                }
            }
            found.is_none()
        });
        found
    }

    fn is_generic(&mut self, func: &Node) -> bool {
        match self.named_value(func) {
            Some(Found::Decl(decl)) => match self.program().meaning(decl) {
                Meaning::Function(x) => !x.params.is_empty(),
                _ => true,
            },
            _ => true,
        }
    }

    /// `call` as a lambda of the arguments it leaves out.
    fn as_lambda(&self, call: &'a ast::Call, stage: bool, holes: &[Pos]) -> String {
        // A pipe's stage takes one value, wherever it goes.
        let count = if stage { 1 } else { holes.len() };
        let mut used = Vec::new();
        for part in [call.func.view(), call.args.view()] {
            walk(part, &mut |_, shape| {
                used.extend(cast::<ast::Ident>(shape).map(|x| &*x.name));
                true
            });
        }
        let pool: &[&str] = match count {
            0 | 1 => &["x", "y", "z", "v", "w"],
            _ => &["a", "b", "c", "d", "e", "f", "g", "h"],
        };
        let names = pool.iter().map(|x| x.to_string());
        let names = names.chain((1..).map(|i| format!("x{i}")));
        let names = names.filter(|x| !used.contains(&&**x));
        let names: Vec<String> = names.take(count).collect();
        let source = &self.declared.sources[self.file()];
        let end = call.args.last().map(|x| x.head.span.end);
        let end = end.unwrap_or(call.func.head.span.end);
        let mut at = starts_at(&call.func);
        let mut text = String::new();
        for (i, &hole) in holes.iter().enumerate() {
            text.push_str(&source.between(at, hole));
            text.push_str(names.get(i).or(names.last()).map_or("_", |x| x));
            at = hole.right(1);
        }
        text.push_str(&source.between(at, end));
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let lambda = format!("fn {} -> {text})", names.join(", "));
        match stage {
            true => format!("a pipe fills the first argument; write `|> then {lambda}`"),
            false => {
                format!("for a function of the missing arguments, write a lambda: `{lambda}`")
            }
        }
    }

    /// The names in scope for a value of `want`: the locals, the nearest
    /// first, then the functions and the values of a module, then the
    /// variants that hold nothing.
    fn names_for(&mut self, want: TypeId) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let frames = self.body.frames.iter().rev();
        let locals = frames.filter_map(|x| match x {
            Frame::Local(name, id) => Some((*name, *id)),
            Frame::Block(_) => None,
        });
        let locals: Vec<(_, LocalId)> = locals.collect();
        for (name, id) in locals {
            let name = format!("`{}`", self.text(name));
            let ty = self.program().locals[id].ty;
            if !out.contains(&name) && ty.is_some_and(|x| self.would(Mode::Assign, want, x)) {
                out.push(name);
            }
        }
        for variants in [false, true] {
            let program = &*self.declared.program;
            let is = |x: Option<DeclKind>| match x {
                Some(DeclKind::Variant) => variants,
                Some(DeclKind::Function | DeclKind::HostFunction | DeclKind::Once) => !variants,
                _ => false,
            };
            let names = program.names_seen(self.body.env.scope, is).into_iter();
            let mut names: Vec<String> = names.map(str::to_string).collect();
            names.sort_unstable();
            names.dedup();
            for name in names {
                let ty = match self.find(&name) {
                    Some(Found::Decl(decl)) => match self.program().meaning(decl).clone() {
                        Meaning::Function(x) => Some(x.ty),
                        Meaning::Once(ty) => Some(ty),
                        Meaning::Variant(x) if x.data.is_none() && x.fields.is_empty() => {
                            Some(self.instance(decl, x.ty))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                let name = format!("`{name}`");
                if !out.contains(&name) && ty.is_some_and(|x| self.would(Mode::Assign, want, x)) {
                    out.push(name);
                }
            }
        }
        out.truncate(MOST_NAMES);
        out
    }
}
