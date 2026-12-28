//! The rules about whole bodies, over a file whose bodies are checked.
//!
//! What such a rule needs of a call, a name or an operator is in the tables
//! the body stage filled, so nothing here works out a type or a callee. Each
//! rule is a module with its own messages, and walks the text it is about.
//!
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
//! - [`endless`]: a call that would go over an iterator that never ends.

pub mod apps;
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

use nomi_syntax::ast::{
    Assertion, Binary, Binding, Block, Call as WrittenCall, Defer, FieldAccess, FuncDef, Head,
    Ident, Node, NodeKind, PatternBinding, PatternDestructure, Syntax, TypeIdent, With,
};
use nomi_syntax::shape::{cast, walk, Field, Shape};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, TypeId};
use crate::declare::{Declaring, Part};
use crate::diagnostic::{Fix, Problem};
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
/// and its functions that cannot return.
pub(crate) fn statements(declared: &mut Declaring<'_>, file: FileId) {
    let mut rules = Rules { declared, file };
    rules.block_statements();
    rules.recursion();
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
    pub(crate) shape: &'a dyn Shape,
}

impl<'a> At<'a> {
    pub(crate) fn node(node: &'a Node) -> At<'a> {
        At {
            head: Some(&node.head),
            shape: node.kind.inner(),
        }
    }

    fn inside(shape: &'a dyn Shape) -> At<'a> {
        At { head: None, shape }
    }

    /// Calls `visit` with each node and record right below this one.
    fn below(self, visit: &mut dyn FnMut(At<'a>)) {
        self.shape.fields(&mut |_, x| {
            walk(x, &mut |head, shape| {
                visit(At { head, shape });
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
        if let Some(x) = cast::<FieldAccess>(self.shape) {
            return Some(x.field.head.pos);
        }
        let named = cast::<Ident>(self.shape).is_some() || cast::<TypeIdent>(self.shape).is_some();
        self.head.filter(|_| named).map(|x| x.pos)
    }

    /// A name with what stands before its dots, as a message writes what is
    /// called.
    pub(crate) fn name_text(self) -> String {
        if let Some(x) = cast::<Ident>(self.shape) {
            return x.name.to_string();
        }
        if let Some(x) = cast::<TypeIdent>(self.shape) {
            return x.name.to_string();
        }
        match cast::<FieldAccess>(self.shape) {
            Some(x) => format!("{}.{}", At::node(&x.object).name_text(), x.field.kind.name),
            None => "?".into(),
        }
    }
}

fn at_block(block: &Syntax<Block>) -> At<'_> {
    At {
        head: Some(&block.head),
        shape: &block.kind,
    }
}

/// Calls `visit` with `at` and each node and record below it, and passes over
/// what one holds when it answers false.
fn walk_at<'a>(at: At<'a>, visit: &mut dyn FnMut(At<'a>) -> bool) {
    if visit(at) {
        at.below(&mut |x| walk_at(x, visit));
    }
}

/// Calls `visit` with every node and record of `tree`, each before what it
/// holds.
pub(crate) fn every<'a>(tree: &'a [Node], visit: &mut dyn FnMut(At<'a>)) {
    for node in tree {
        walk(node.view(), &mut |head, shape| {
            visit(At { head, shape });
            true
        });
    }
}

/// [`every`], into what `visit` answers true for.
pub(crate) fn walk_tree<'a>(tree: &'a [Node], visit: &mut dyn FnMut(At<'a>) -> bool) {
    for node in tree {
        walk_at(At::node(node), visit);
    }
}

/// Whether a block that ends with the statement `at` has its value.
fn is_value(at: At<'_>) -> bool {
    cast::<Binding>(at.shape).is_none()
        && cast::<PatternBinding>(at.shape).is_none()
        && cast::<PatternDestructure>(at.shape).is_none()
        && cast::<Defer>(at.shape).is_none()
        && cast::<With>(at.shape).is_none()
        && cast::<Assertion>(at.shape).is_none()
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
        if let (Some(head), Some(call)) = (at.head, cast::<WrittenCall>(at.shape)) {
            let piped = None;
            return Some(Site { head, call, piped });
        }
        let x = cast::<Binary>(at.shape)?;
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
        self.declared.program
    }

    fn report(&mut self, at: impl Into<Extent>, problem: Problem) {
        let at = at.into();
        self.declared
            .report_to(self.file, at.start, at.end, problem);
    }

    fn report_fix(&mut self, pos: Pos, problem: Problem, fix: Option<Fix>) {
        self.report(pos, problem);
        if let Some(last) = self.declared.program.diagnostics.last_mut() {
            last.fix = fix;
        }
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

    /// The function outside any type that `at` names, wherever its file.
    fn function(&self, at: At<'a>) -> Option<(DeclId, &'a FuncDef)> {
        let Some(Means::Decl(decl)) = self.means(at.name_pos()?) else {
            return None;
        };
        let free = self.program().decls[decl].holder.is_none();
        match self.declared.parts.get(&decl) {
            Some(Part::Node(node)) if free => match &node.kind {
                NodeKind::FuncDef(x) => Some((decl, x)),
                _ => None,
            },
            _ => None,
        }
    }

    fn every(&self, visit: &mut dyn FnMut(At<'a>)) {
        every(self.tree(), visit);
    }
}
