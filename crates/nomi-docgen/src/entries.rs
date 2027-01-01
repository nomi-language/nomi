//! What a page about a module of std has an entry for: each public
//! declaration, in the order of the text.

use std::collections::{HashMap, HashSet};

use nomi_check::arena::{DeclId, FileId, ImplId};
use nomi_check::print::spelled;
use nomi_check::program::{Decl, DeclKind, ImplOrigin, Program};
use nomi_check::source::Sources;
use nomi_hover::tree::declaration;
use nomi_hover::{answers_for, with_params};
use nomi_syntax::ast::{NodeKind, Visibility};
use nomi_syntax::shape::Shape;
use nomi_syntax::token::Pos;

/// Std, checked as far as its declarations go.
#[derive(Clone, Copy)]
pub struct Std<'a> {
    pub sources: &'a Sources,
    pub program: &'a Program,
}

/// A module of std.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Module<'a> {
    /// `fs/testing`
    pub name: &'a str,
    pub file: FileId,
}

impl Module<'_> {
    /// How an import writes it after `std::`: `fs::testing`.
    pub fn path(&self) -> String {
        self.name.replace('/', "::")
    }

    /// The name that an import binds.
    pub fn short_name(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or_default()
    }
}

impl<'a> Std<'a> {
    /// The modules that a program can import, by name. The others declare
    /// nothing public.
    pub fn modules(&self) -> Vec<Module<'a>> {
        let all = self.sources.ids().filter_map(|file| {
            let name = self.sources[file].module.strip_prefix("std/")?;
            Some(Module { name, file })
        });
        let mut all: Vec<Module> = all
            .filter(|x| self.program.is_public_in_std(&x.path()))
            .collect();
        all.sort_by_key(|x| x.name);
        all
    }
}

/// The declaration of the module's own that a group of entries is under.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Group<'a> {
    /// `struct`, or `function` for one that is alone in its group.
    pub kind: &'static str,
    pub name: &'a str,
}

/// The impl block that has an entry.
pub struct Block {
    /// The interface as the block writes it, `Subtract<Instant, Duration>`.
    pub interface: String,
    receiver: String,
}

impl Block {
    /// `impl Subtract<Instant, Duration> for Instant`
    pub fn header(&self) -> String {
        format!("impl {} for {}", self.interface, self.receiver)
    }
}

pub struct Entry<'a> {
    pub decl: DeclId,
    pub kind: DeclKind,
    pub name: &'a str,
    pub pos: Pos,
    /// The syntax of it. None for a function that no text writes, one of a
    /// `derive`.
    pub shape: Option<&'a dyn Shape>,
    pub group: Group<'a>,
    /// The interface whose function it is, for an impl's.
    pub interface: Option<&'a str>,
    /// Tells apart the functions of an owner's several impls of one
    /// interface, Instant's two `subtract`s.
    pub block: Option<Block>,
}

impl Group<'_> {
    /// Its heading in `module`, as plain text.
    pub fn label(&self, module: Module) -> String {
        match self.kind {
            "function" | "value" => format!("{}.{}", module.short_name(), self.name),
            kind => format!("{kind} {}", self.name),
        }
    }
}

impl Entry<'_> {
    /// Whether its group's heading is its own.
    pub fn heads_group(&self) -> bool {
        self.name == self.group.name
    }

    /// Its heading in `module`, as plain text: `fs.read_text`, `Seed.from_os`.
    pub fn label(&self, module: Module) -> String {
        match self.heads_group() {
            true => self.group.label(module),
            false => format!("{}.{}", self.group.name, self.name),
        }
    }
}

/// What a group is called whose heading is the declaration.
fn kind(of: DeclKind) -> &'static str {
    match of {
        DeclKind::Struct => "struct",
        DeclKind::Enum => "enum",
        DeclKind::Distinct | DeclKind::HostType | DeclKind::Alias => "type",
        DeclKind::Interface => "interface",
        DeclKind::Once => "value",
        DeclKind::Function | DeclKind::HostFunction => "function",
        DeclKind::Variant | DeclKind::Member => "api",
    }
}

/// The entries of `module`: what it declares for others to import, with each
/// function of those types and interfaces that others can call.
pub fn entries<'a>(std: Std<'a>, module: Module) -> Vec<Entry<'a>> {
    let program = std.program;
    let is_public = |x: &Decl| x.visibility == Visibility::Public;
    let names = program.module_scope(module.file).names.values();
    let own = names.filter(|x| !x.imported && x.visibility == Visibility::Public);
    let roots: HashSet<DeclId> = own.filter_map(|x| x.target.decl()).collect();
    let mut out = Vec::new();
    for (decl, of) in program.decls.iter().filter(|x| x.1.file == module.file) {
        let holder = of.holder.map(|x| &program.impls[x]);
        let owner = match of.kind {
            DeclKind::Variant => continue,
            DeclKind::Member => of.parent,
            _ if holder.is_some() && (is_public(of) || of.node.is_none()) => {
                holder.and_then(|x| x.receiver)
            }
            _ => Some(decl),
        };
        let Some(owner) = owner.filter(|x| roots.contains(x)) else {
            continue;
        };
        let path = declaration(program, std.sources, decl).unwrap_or_default();
        out.push(Entry {
            decl,
            kind: of.kind,
            name: program.text(of.name),
            pos: of.pos,
            shape: path.last().map(|x| x.shape),
            group: Group {
                kind: kind(program.decls[owner].kind),
                name: program.text(program.decls[owner].name),
            },
            interface: answers_for(program, decl).map(|x| program.text(program.decls[x].name)),
            block: of.holder.and_then(|x| block(std, x)),
        });
    }
    // Those that no text writes are after the others: the ones a declaration
    // has by itself, and then those of each `derive`.
    out.sort_by_key(|x| {
        let block = program.decls[x.decl].holder.map(|x| &program.impls[x]);
        let made = block.filter(|_| x.shape.is_none());
        let place = made.map(|x| (x.origin == ImplOrigin::Derive, x.pos));
        (place, x.pos)
    });
    out
}

/// The impl of an interface `id`, when a block of the text is one.
fn block(std: Std, id: ImplId) -> Option<Block> {
    let of = &std.program.impls[id];
    let receiver = || Some(with_params(std.program, of.receiver?));
    let interface = of
        .interface
        .map(|x| std.program.text(std.program.decls[x].name));
    match of.origin {
        ImplOrigin::Block => {}
        ImplOrigin::TypeBody | ImplOrigin::OwnOptionFrom => return None,
        ImplOrigin::Derive | ImplOrigin::NameOnlyDebug => {
            return Some(Block {
                interface: interface?.to_string(),
                receiver: receiver()?,
            })
        }
        ImplOrigin::OptionFrom => {
            let receiver = receiver()?;
            return Some(Block {
                interface: format!("{}<base({receiver})>", interface?),
                receiver,
            });
        }
    }
    let tree = &std.sources[of.file].tree;
    let node = tree.iter().find(|x| x.head.id == of.node)?;
    let NodeKind::ImplBlock(block) = &node.kind else {
        return None;
    };
    Some(Block {
        interface: spelled(block.interface.as_ref()?),
        receiver: spelled(block.receiver.as_ref()?),
    })
}

/// The entries by their groups, each where its first entry is.
pub fn groups<'e, 'a>(entries: &'e [Entry<'a>]) -> Vec<(Group<'a>, Vec<&'e Entry<'a>>)> {
    let mut out: Vec<(Group, Vec<&Entry>)> = Vec::new();
    for entry in entries {
        match out.iter_mut().find(|x| x.0 == entry.group) {
            Some(of) => of.1.push(entry),
            None => out.push((entry.group, vec![entry])),
        }
    }
    out
}

/// The labels that more than one entry of a page has, as `Instant.subtract`
/// for Instant's two impls of `Subtract`.
pub fn shared_labels(module: Module, entries: &[Entry]) -> HashSet<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for entry in entries.iter().filter(|x| !x.heads_group()) {
        *counts.entry(entry.label(module)).or_default() += 1;
    }
    let shared = counts.into_iter().filter(|x| x.1 > 1);
    shared.map(|x| x.0).collect()
}
