//! The rules about whole bodies, over a file whose bodies are checked.
//!
//! What such a rule needs of a call, a name or an operator is in the tables
//! the body stage filled, so nothing here works out a type or a callee. Each
//! rule is a module with its own messages. One that asks something of every
//! node of a file goes over the file's `Nodes`, which `Declaring::nodes`
//! makes once. Only one that carries something down from a node to what it
//! holds walks the tree.
//!
//! - [`assertions`]: an assertion whose value something else takes.
//! - [`exits`]: what always leaves a block, and what stands after it.
//! - [`instances`]: a generic declaration that needs endless instances.
//! - [`iteration`]: where a `break` and a `continue` have an iteration to
//!   act on.
//! - [`recursion`]: a function that calls itself with what it was given.
//! - [`returns`]: a `return` that changes nothing.
//! - [`visibility`]: who sees what a declaration names.
//! - [`entry`]: a program's `main` and `boot`, and what is only for tests.
//! - [`apps`]: the application that code runs under.
//! - [`repeats`]: names written twice, and what a body may not declare.
//! - [`keys`]: a constant that a map or a set has twice.
//! - [`unused`]: imports and locals that nothing reads.
//! - [`tasks`]: tasks that nothing awaits, and what leaves the block that
//!   owns it.
//! - [`resources`]: what a body acquires and does not give back.
//! - [`decls`]: what a declaration or an impl may not be.
//! - [`derives`]: the derives that nothing can write.
//! - [`tests`]: how tests are named, and their tables.
//! - [`keywords`]: a `phrase`, a `noun` or an `embed` that lacks its text.
//! - [`exports`]: what a host calls.
//! - [`asides`]: what is said of a program that is right.
//! - [`endless`]: a call that would go over an iterator that never ends.

pub mod apps;
pub mod asides;
pub mod assertions;
pub mod decls;
pub mod derives;
pub mod embeds;
pub mod endless;
pub mod entry;
pub mod exits;
pub mod exports;
pub mod instances;
pub mod iteration;
pub mod keys;
pub mod keywords;
pub mod leftovers;
pub mod literals;
pub mod onces;
pub mod recursion;
pub mod repeats;
pub mod resources;
pub mod returns;
pub mod tasks;
pub mod tests;
pub mod unused;
pub mod visibility;

use std::any::{Any, TypeId as ShapeType};

use nomi_syntax::ast::{
    Assertion, Binary, Binding, Block, Call as WrittenCall, Defer, FieldAccess, FuncDef, Head,
    Ident, Node, NodeKind, PatternBinding, PatternDestructure, Syntax, TypeExpr, TypeIdent,
    TypeKind as Written, With,
};
use nomi_syntax::shape::{cast, walk, Shape};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, TypeId};
use crate::declare::{Declaring, Part};
use crate::diagnostic::Problem;
use crate::elaborate::{Call, Fill};
use crate::known::Item;
use crate::program::{Means, Program};
use crate::source::Extent;

/// One file, for the rules that read it.
pub(crate) struct Rules<'r, 'a> {
    declared: &'r mut Declaring<'a>,
    file: FileId,
}

/// Reports what the text of `file` alone shows to do nothing.
pub(crate) fn text(declared: &mut Declaring<'_>, file: FileId) {
    Rules { declared, file }.idle_returns();
}

/// Reports the statements of `file` that nothing reaches or that do nothing,
/// its functions that cannot return, and its assertions that are no statement.
pub(crate) fn statements(declared: &mut Declaring<'_>, file: FileId) {
    let mut rules = Rules { declared, file };
    rules.block_statements();
    rules.recursion();
    rules.assertions();
}

/// Reports what `file` does wrong as the entry of a program.
pub(crate) fn starts(declared: &mut Declaring<'_>, file: FileId) {
    Rules { declared, file }.starts();
}

/// Reports what the bodies of `file` acquire and do not give back.
pub(crate) fn resources(declared: &mut Declaring<'_>, file: FileId) {
    Rules { declared, file }.resources();
}

/// Reports what the names and the tables of `file`'s tests do wrong.
pub(crate) fn tests(declared: &mut Declaring<'_>, file: FileId) {
    Rules { declared, file }.tests();
}

/// Reports the names that `file` writes twice.
pub(crate) fn repeats(declared: &mut Declaring<'_>, file: FileId) {
    let mut rules = Rules { declared, file };
    rules.repeats();
    rules.repeated_keys();
}

/// Reports what `file` names and does not see, and its declarations that
/// name what fewer files see.
pub(crate) fn visibility(declared: &mut Declaring<'_>, file: FileId) {
    let mut rules = Rules { declared, file };
    rules.exposures();
    rules.names_seen();
}

/// Reports the generic declarations of `file` that need endless instances.
pub(crate) fn instances(declared: &mut Declaring<'_>, file: FileId) {
    Rules { declared, file }.instances();
}

/// Reports the literals of `file` whose type's rule nothing can check.
pub(crate) fn literals(declared: &mut Declaring<'_>, file: FileId) {
    Rules { declared, file }.open_literals();
}

/// Reports the walks of tasks in `file` that nothing reads.
pub(crate) fn unread_batches(declared: &mut Declaring<'_>, file: FileId) {
    Rules { declared, file }.unread_batches();
}

/// Reports what `file` does wrong with iterations.
pub(crate) fn iterations(declared: &mut Declaring<'_>, file: FileId) {
    let mut rules = Rules { declared, file };
    rules.placement();
    rules.endless();
}

/// A place in a walk over the text.
#[derive(Clone, Copy)]
pub(crate) struct At<'a> {
    /// Absent for a record, which is a part of its node.
    head: Option<&'a Head>,
    shape: &'a dyn Shape,
    /// The type of `shape`, so that [`At::cast`] reads nothing of the tree.
    ty: ShapeType,
}

impl<'a> At<'a> {
    fn new(head: Option<&'a Head>, shape: &'a dyn Shape) -> At<'a> {
        let ty = Any::type_id(shape);
        At { head, shape, ty }
    }

    pub(crate) fn node(node: &'a Node) -> At<'a> {
        At::new(Some(&node.head), node.kind.inner())
    }

    fn inside(shape: &'a dyn Shape) -> At<'a> {
        At::new(None, shape)
    }

    /// What is here, when it is a `T`.
    pub(crate) fn cast<T: Shape>(self) -> Option<&'a T> {
        match self.ty == ShapeType::of::<T>() {
            true => cast(self.shape),
            false => None,
        }
    }

    /// Calls `visit` with each node and record right below this one.
    fn below(self, visit: &mut dyn FnMut(At<'a>)) {
        self.shape.fields(&mut |_, x| {
            walk(x, &mut |head, shape| {
                visit(At::new(head, shape));
                false
            });
        });
    }

    pub(crate) fn head(self) -> Option<&'a Head> {
        self.head
    }

    /// Where it is, or nowhere for a record.
    fn pos(self) -> Pos {
        self.head.map(|x| x.pos).unwrap_or_default()
    }

    /// Where the name that this is, or the last of a dotted one, is written.
    pub(crate) fn name_pos(self) -> Option<Pos> {
        if let Some(x) = self.cast::<FieldAccess>() {
            return Some(x.field.head.pos);
        }
        let named = self.cast::<Ident>().is_some() || self.cast::<TypeIdent>().is_some();
        self.head.filter(|_| named).map(|x| x.pos)
    }

    /// A name with what stands before its dots, as a message writes what is
    /// called.
    pub(crate) fn name_text(self) -> String {
        if let Some(x) = self.cast::<Ident>() {
            return x.name.to_string();
        }
        if let Some(x) = self.cast::<TypeIdent>() {
            return x.name.to_string();
        }
        match self.cast::<FieldAccess>() {
            Some(x) => format!("{}.{}", At::node(&x.object).name_text(), x.field.kind.name),
            None => "?".into(),
        }
    }
}

fn at_block(block: &Syntax<Block>) -> At<'_> {
    At::new(Some(&block.head), &block.kind)
}

/// Calls `visit` with `at` and each node and record below it, and passes over
/// what one holds when it answers false.
fn walk_at<'a>(at: At<'a>, visit: &mut dyn FnMut(At<'a>) -> bool) {
    if visit(at) {
        at.below(&mut |x| walk_at(x, visit));
    }
}

/// Every node and record of one file, each before what it holds. The rules go
/// over a file many times, and only the first goes over its tree.
pub(crate) struct Nodes<'a> {
    all: Vec<At<'a>>,
    /// Where what each of them holds ends in `all`.
    ends: Vec<usize>,
}

impl<'a> Nodes<'a> {
    pub(crate) fn of(tree: &'a [Node]) -> Nodes<'a> {
        let (all, ends) = (Vec::new(), Vec::new());
        let mut nodes = Nodes { all, ends };
        for node in tree {
            nodes.add(At::node(node));
        }
        nodes
    }

    fn add(&mut self, at: At<'a>) {
        let own = self.all.len();
        self.all.push(at);
        self.ends.push(0);
        at.below(&mut |x| self.add(x));
        self.ends[own] = self.all.len();
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = At<'a>> + '_ {
        self.all.iter().copied()
    }

    /// Calls `visit` with each of them, and passes over what one holds when it
    /// answers false.
    pub(crate) fn walk(&self, visit: &mut dyn FnMut(At<'a>) -> bool) {
        let mut next = 0;
        while let Some(&at) = self.all.get(next) {
            next = match visit(at) {
                true => next + 1,
                false => self.ends[next],
            };
        }
    }

    /// Each node at the top of the file, with all it holds after it.
    pub(crate) fn tops(&self) -> impl Iterator<Item = &[At<'a>]> {
        let mut next = 0;
        std::iter::from_fn(move || {
            let start = next;
            next = *self.ends.get(start)?;
            Some(&self.all[start..next])
        })
    }
}

/// Whether a block that ends with the statement `at` has its value.
fn is_value(at: At<'_>) -> bool {
    at.cast::<Binding>().is_none()
        && at.cast::<PatternBinding>().is_none()
        && at.cast::<PatternDestructure>().is_none()
        && at.cast::<Defer>().is_none()
        && at.cast::<With>().is_none()
        && at.cast::<Assertion>().is_none()
}

/// `node` past the parentheses around it.
fn bare(node: &Node) -> &Node {
    match &node.kind {
        NodeKind::GroupedExpr(x) => bare(&x.expr),
        _ => node,
    }
}

/// What an argument passes.
fn passed(node: &Node) -> &Node {
    match &node.kind {
        NodeKind::NamedArg(x) => &x.value,
        _ => node,
    }
}

/// A call as it is written, a pipe's with the value it passes.
#[derive(Clone, Copy)]
pub(crate) struct Site<'a> {
    pub(crate) head: &'a Head,
    call: &'a WrittenCall,
    piped: Option<&'a Node>,
}

impl<'a> Site<'a> {
    /// The call that `at` is, or that a pipe there passes a value to.
    fn of(at: At<'a>) -> Option<Site<'a>> {
        if let (Some(head), Some(call)) = (at.head, at.cast::<WrittenCall>()) {
            let piped = None;
            return Some(Site { head, call, piped });
        }
        let x = at.cast::<Binary>()?;
        let NodeKind::Call(call) = &x.right.kind else {
            return None;
        };
        (x.op.0 == "|>").then_some(Site {
            head: &x.right.head,
            call,
            piped: Some(&x.left),
        })
    }

    /// The arguments, with what fills a parameter with each.
    fn args(self) -> impl Iterator<Item = (Fill, &'a Node)> {
        let piped = self.piped.map(|x| (Fill::Piped, x));
        let args = self.call.args.iter().enumerate();
        piped
            .into_iter()
            .chain(args.map(|(i, x)| (Fill::Argument(i), x)))
    }
}

impl Program {
    fn call_at(&self, file: FileId, site: Site<'_>) -> Option<&Call> {
        self.elaboration.calls.get(&(file, site.head.id))
    }

    fn std_call(&self, file: FileId, site: Site<'_>) -> Option<(Item, &str)> {
        self.std_function(self.call_at(file, site)?.decl?)
    }

    fn argument<'a>(&self, file: FileId, site: Site<'a>, slot: usize) -> Option<&'a Node> {
        let fill = *self.call_at(file, site)?.slots.get(slot)?;
        let mut args = site.args().filter(|x| x.0 == fill);
        args.next().map(|x| passed(x.1))
    }

    /// Whether `ty` is the type `item` of std.
    pub(crate) fn is_item(&self, ty: TypeId, item: Item) -> bool {
        let decl = self.types.as_named(ty).map(|x| x.0);
        decl.is_some_and(|x| self.known.is(x, item))
    }
}

impl<'a> Rules<'_, 'a> {
    fn program(&self) -> &Program {
        &self.declared.program
    }

    fn report(&mut self, at: impl Into<Extent>, problem: Problem) {
        let at = at.into();
        self.declared
            .report_to(self.file, at.start, at.end, problem);
    }

    fn tree(&self) -> &'a [Node] {
        let sources = self.declared.sources;
        &sources[self.file].tree
    }

    fn call_at(&self, site: Site<'a>) -> Option<&Call> {
        self.program().call_at(self.file, site)
    }

    /// The function of a type of std that `site` calls, by that type.
    fn std_call(&self, site: Site<'a>) -> Option<(Item, &str)> {
        self.program().std_call(self.file, site)
    }

    /// What `site` passes for the parameter `slot`.
    fn argument(&self, site: Site<'a>, slot: usize) -> Option<&'a Node> {
        self.program().argument(self.file, site, slot)
    }

    fn means(&self, pos: Pos) -> Option<Means> {
        let used = self.program().uses.get(&(self.file, pos))?;
        Some(used.means)
    }

    /// The type of std that the name before a literal is, itself or through
    /// an alias.
    fn head_item(&self, head: &TypeExpr) -> Option<Item> {
        let pos = match &head.kind {
            Written::QualifiedType(x) => x.member.head.pos,
            _ => head.head.pos,
        };
        let Means::Decl(decl) = self.means(pos)? else {
            return None;
        };
        let decl = self.program().unaliased(decl);
        self.program().known.item(decl)
    }

    /// The function outside any type that `at` names, wherever its file.
    fn function(&self, at: At<'a>) -> Option<(DeclId, &'a FuncDef)> {
        let Some(Means::Decl(decl)) = self.means(at.name_pos()?) else {
            return None;
        };
        let free = self.program().decls[decl].holder.is_none();
        match self.declared.part(decl) {
            Some(Part::Node(node)) if free => match &node.kind {
                NodeKind::FuncDef(x) => Some((decl, x)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Calls `visit` with every node and record of the file, each before what
    /// it holds.
    fn every(&self, visit: &mut dyn FnMut(At<'a>)) {
        self.declared.nodes(self.file).iter().for_each(visit);
    }
}
