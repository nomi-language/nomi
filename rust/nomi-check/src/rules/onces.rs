//! A `once` whose value reads the `once` itself, by way of the other `once`s
//! it reads and the functions it calls.
//!
//! A lambda runs where it is a stage of a pipe or is called where it is
//! written. One written anywhere else runs when whoever holds it calls it,
//! which may be never while the value is worked out. Neither it nor a call
//! that picks its function as the program runs is followed. A read on a
//! branch that is not taken counts.

use std::collections::hash_map::Entry;
use std::collections::VecDeque;
use std::rc::Rc;

use nomi_syntax::ast::{Binary, Call as WrittenCall, FuncDef, Lambda, NodeKind, Tap, Then};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId};
use crate::declare::{Declaring, Part};
use crate::diagnostic::Problem;
use crate::names::Name;
use crate::program::{DeclKind, Meaning, Means, Program};
use crate::table::{HashMap, HashSet};
use crate::types::TypeKind;

use super::apps::{body_of, Placed, Walks};
use super::{at_block, At, Rules};

/// A `once` that depends on itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cyclic {
    /// By a chain of reads and calls.
    Value { name: Box<str>, chain: Vec<Link> },
    /// Its type, which it does not write, by these names, the last the first
    /// again.
    Type { name: Name, through: Vec<Name> },
    /// Not known to: its type follows from that of more others, one from the
    /// next, than the checker goes through.
    Deep { name: Name },
}

/// A read of a `once` or a call of a function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    reads: bool,
    name: Box<str>,
    file: Box<str>,
    line: u32,
}

impl Cyclic {
    pub(crate) fn message(&self, program: &Program) -> String {
        match self {
            Cyclic::Value { name, chain } => {
                let links = chain.iter().map(|x| {
                    let (does, once) = match x.reads {
                        true => ("reads", "once "),
                        false => ("calls", ""),
                    };
                    format!("{does} `{once}{}` ({}:{})", x.name, x.file, x.line)
                });
                let links: Vec<String> = links.collect();
                let chain = links.join(", which ");
                format!("cyclic 'once' binding: `{name}` depends on itself: it {chain}")
            }
            Cyclic::Deep { name } => {
                let name = program.text(*name);
                format!(
                    "once '{name}' has no type annotation and its type follows from a chain of \
                     too many others — annotate it (`{name}: T = …`)"
                )
            }
            Cyclic::Type { name, through } => {
                let name = program.text(*name);
                let through: Vec<&str> = through.iter().map(|x| program.text(*x)).collect();
                let through = through.join(" → ");
                format!(
                    "once '{name}' has no type annotation and its value depends on its own type \
                     ({through}) — annotate it (`{name}: T = …`)"
                )
            }
        }
    }
}

/// What a declaration reads or calls, at a line of its file.
#[derive(Clone, Copy)]
pub(crate) struct Arc {
    to: DeclId,
    line: u32,
}

/// The arcs of each declaration that has been looked at.
pub(crate) type Arcs = HashMap<DeclId, Vec<Arc>>;

/// Reports each `once` of `file` whose value reads it.
pub(crate) fn cycles<'a>(
    declared: &mut Declaring<'a>,
    file: FileId,
    arcs: &mut Arcs,
    walks: &mut Walks<'a>,
) {
    if &*declared.sources[file].package == "std" {
        return;
    }
    let own = declared.program.decls_of(file);
    let own = own.filter(|(_, x)| x.kind == DeclKind::Once);
    let own: Vec<DeclId> = own.map(|x| x.0).collect();
    let mut rules = Rules { declared, file };
    for once in own {
        // One whose type depends on itself is reported already.
        let Meaning::Once(ty) = *rules.program().meaning(once) else {
            continue;
        };
        if *rules.program().types.kind(ty) == TypeKind::Unknown {
            continue;
        }
        if let Some(chain) = rules.chain(once, arcs, walks) {
            let program = rules.program();
            let name = named(program, once).into();
            let pos = program.decls[once].pos;
            let what = Cyclic::Value { name, chain };
            rules.report(pos, Problem::Cyclic(what));
        }
    }
}

/// A declaration's name after that of the type it belongs to.
fn named(program: &Program, decl: DeclId) -> String {
    let of = &program.decls[decl];
    let name = program.text(of.name);
    let holder = of.holder.and_then(|x| program.impls[x].receiver);
    match holder.or(of.parent) {
        Some(owner) => format!("{}.{name}", program.text(program.decls[owner].name)),
        None => name.to_string(),
    }
}

impl<'a> Rules<'_, 'a> {
    /// The shortest way from `once` back to itself.
    fn chain(&self, once: DeclId, known: &mut Arcs, walks: &mut Walks<'a>) -> Option<Vec<Link>> {
        let mut before: HashMap<DeclId, (DeclId, Arc)> = HashMap::default();
        let mut queue = VecDeque::from([once]);
        while let Some(at) = queue.pop_front() {
            let arcs = known.entry(at).or_insert_with(|| self.arcs(at, walks));
            for &arc in arcs.iter() {
                if arc.to == once {
                    let mut chain = vec![(at, arc)];
                    let mut from = at;
                    while let Some(&(source, arc)) = before.get(&from).filter(|_| from != once) {
                        chain.push((source, arc));
                        from = source;
                    }
                    let links = chain.iter().rev().map(|&(from, arc)| self.link(from, arc));
                    return Some(links.collect());
                }
                if let Entry::Vacant(first) = before.entry(arc.to) {
                    first.insert((at, arc));
                    queue.push_back(arc.to);
                }
            }
        }
        None
    }

    fn link(&self, from: DeclId, arc: Arc) -> Link {
        let program = self.program();
        let file = program.decls[from].file;
        Link {
            reads: program.decls[arc.to].kind == DeclKind::Once,
            name: named(program, arc.to).into(),
            file: self.declared.sources[file].file_name().into(),
            line: arc.line,
        }
    }

    fn arcs(&self, decl: DeclId, walks: &mut Walks<'a>) -> Vec<Arc> {
        let file = self.program().decls[decl].file;
        // No body of std reads a `once` of the program.
        if self.declared.sources.is_std(file) {
            return Vec::new();
        }
        let value = match self.declared.parts.get(&decl) {
            Some(Part::Node(node)) => match &node.kind {
                NodeKind::OnceBinding(x) => Some(At::node(&x.value)),
                _ => body_of(self.declared, decl),
            },
            _ => None,
        };
        let mut walk = Walk {
            rules: self,
            file,
            called: HashSet::default(),
            placed: walks.placed(self.declared, file),
            arcs: Vec::new(),
        };
        if let Some(value) = value {
            walk.run(value);
        }
        walk.arcs
    }
}

struct Walk<'r, 'd, 'a> {
    rules: &'r Rules<'d, 'a>,
    file: FileId,
    /// Where each name stands that is what a call calls.
    called: HashSet<Pos>,
    /// The function of an impl that each such name reaches.
    placed: Rc<Placed<'a>>,
    arcs: Vec<Arc>,
}

impl<'a> Walk<'_, '_, 'a> {
    fn run(&mut self, at: At<'a>) {
        if at.cast::<Lambda>().is_some() || at.cast::<FuncDef>().is_some() {
            return;
        }
        let applied = match (at.cast::<Then>(), at.cast::<Tap>()) {
            (Some(x), _) => Some(&x.lambda),
            (_, Some(x)) => {
                if let Some(name) = &x.name {
                    self.called.extend(At::node(name).name_pos());
                }
                x.lambda.as_ref()
            }
            _ => None,
        };
        if let Some(lambda) = applied {
            return self.run(at_block(&lambda.kind.body));
        }
        if let Some(call) = at.cast::<WrittenCall>() {
            if let NodeKind::Lambda(x) = &call.func.kind {
                self.run(at_block(&x.body));
            }
            self.called.extend(At::node(&call.func).name_pos());
        }
        if let Some(x) = at.cast::<Binary>().filter(|x| x.op.0 == "|>") {
            self.called.extend(At::node(&x.right).name_pos());
        }
        if let Some(pos) = at.name_pos() {
            self.name(pos);
        }
        at.below(&mut |x| self.run(x));
    }

    fn name(&mut self, pos: Pos) {
        let program = self.rules.program();
        let means = program.uses.get(&(self.file, pos)).map(|x| x.means);
        let Some(Means::Decl(decl)) = means else {
            return;
        };
        let called = self.called.contains(&pos);
        let answering = self.placed.reached(program, self.file, pos);
        let to = match (program.decls[decl].kind, answering.filter(|_| called)) {
            (DeclKind::Once, _) => decl,
            (_, Some(of)) => of,
            (DeclKind::Function, _) if called => decl,
            _ => return,
        };
        let line = pos.line;
        self.arcs.push(Arc { to, line });
    }
}
