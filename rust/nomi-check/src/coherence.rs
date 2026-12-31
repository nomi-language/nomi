//! What the impls of a whole program may be together.
//!
//! A type implements an interface once at each set of its arguments, and a
//! package writes only the impls that no other could write too. A type has
//! one function of each name, its own and its interfaces' together.

use std::collections::BTreeMap;

use nomi_syntax::ast::{Node, NodeKind, TypeExpr};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ImplId, TypeId};
use crate::declare::Declaring;
use crate::diagnostic::{Diagnostic, Problem};
use crate::known::Item;
use crate::names::Name;
use crate::print::spelled;
use crate::program::{DeclKind, Impl, ImplHead, ImplOrigin, Means, Program, Shape};
use crate::related::Beside;
use crate::scope::{dependencies_first, std_reached};
use crate::source::{Package, Sources};
use crate::types::{each_part, TypeKind, Types};

#[derive(Clone, Debug)]
pub enum Incoherence {
    /// Several impls of one interface for one type.
    Duplicate {
        interface: Box<str>,
        ty: Box<str>,
        /// The files that hold them, or none when it is one.
        modules: Vec<Box<str>>,
    },
    /// A `derive` beside an impl that is written out.
    Derived { interface: Box<str>, ty: Box<str> },
    /// An impl whose package declares neither side.
    Orphan {
        interface: Box<str>,
        interface_package: Box<str>,
        ty: Box<str>,
        /// Absent for a type parameter.
        ty_package: Option<Box<str>>,
        package: Box<str>,
        function: Name,
        why: Stray,
    },
    /// Several functions of one name in a type.
    Functions { ty: Name, name: Name, count: usize },
    /// A type's own function that one of its interfaces gives it too.
    Taken {
        ty: Name,
        name: Name,
        interface: Box<str>,
    },
    /// A type's own function that a default of one of its interfaces is.
    Shadows {
        ty: Name,
        name: Name,
        interface: Box<str>,
        /// The type as the impl writes it.
        written: Box<str>,
        default: Shadowed,
    },
    /// `impl T` of a type.
    OfType { ty: Box<str>, written: Box<str> },
    /// `impl I` of what another file declares.
    Elsewhere {
        name: Box<str>,
        written: Box<str>,
        file: Box<str>,
    },
    /// An impl that is one of several of its interface and does not write its
    /// arguments.
    Unwritten {
        interface: DeclId,
        ty: DeclId,
        /// The interface as the header would name it, and the type as it
        /// does.
        header: TypeId,
        written: Box<str>,
    },
    /// An impl for any argument, beside one that it covers.
    Covers {
        impl_of: TypeId,
        ty: DeclId,
        others: Vec<TypeId>,
        /// Whether the others are std's and cover this one.
        covered: bool,
    },
    /// Several `impl I` in one file.
    Blocks {
        written: Box<str>,
        count: usize,
        file: Box<str>,
    },
}

/// Why a type argument of the package's own does not admit an impl.
#[derive(Clone, Debug)]
pub enum Stray {
    /// The package has none.
    NoneLocal,
    /// Only the type chooses a typed literal's impl.
    Literal {
        arg: Name,
    },
    /// The interface's functions take no value of the parameter.
    OnlyResults {
        arg: Name,
        param: Name,
    },
    Generic {
        param: Name,
        arg: TypeId,
    },
    /// The type is a type parameter.
    AnyType {
        ty: TypeId,
    },
    /// An argument before it is a type parameter.
    AnyBefore {
        arg: Name,
        param: Name,
        before: TypeId,
    },
    /// The package's own type is inside the argument.
    Inside {
        arg: TypeId,
        name: Name,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Shadowed {
    Final,
    /// Of an impl that a `derive` makes.
    Derived,
    Open,
}

impl Incoherence {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Incoherence::OfType { .. } => "impl-of-type",
            _ => "",
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let text = |x: &Name| program.text(*x);
        match self {
            Incoherence::Duplicate {
                interface,
                ty,
                modules,
            } => {
                let at = match modules.is_empty() {
                    true => "twice in this module".to_string(),
                    false => format!("by modules {}", modules.join(", ")),
                };
                format!(
                    "duplicate impl: `{interface}` is implemented for `{ty}` {at}; a type \
                     implements an interface once at each set of type arguments"
                )
            }
            Incoherence::Derived { interface, ty } => format!(
                "`derive {interface} for {ty}` conflicts with a hand-written `impl {interface} \
                 for {ty}` block — a derived impl is synthesized whole, so it cannot coexist \
                 with a manual impl; drop one"
            ),
            Incoherence::Orphan {
                interface,
                interface_package,
                ty,
                ty_package,
                package,
                function,
                why,
            } => {
                let of = match ty_package {
                    Some(x) => format!("`{ty}` (declared in package \"{x}\")"),
                    None => format!("the type parameter `{ty}`"),
                };
                format!(
                    "orphan impl: `{interface}` (declared in package \"{interface_package}\") \
                     for {of} cannot be implemented in package \"{package}\" (function `{}`): {}",
                    text(function),
                    why.message(interface, program)
                )
            }
            Incoherence::Functions { ty, name, count } => format!(
                "duplicate type-owned function: `{}.{}` is defined {count} times — a type may \
                 define each function at most once",
                text(ty),
                text(name)
            ),
            Incoherence::Taken {
                ty,
                name,
                interface,
            } => {
                let (ty, name) = (text(ty), text(name));
                format!(
                    "`{ty}.{name}` is already `{interface}`'s `{name}` for `{ty}`, and Nomi does \
                     not overload, so a call `{ty}.{name}(...)` would name both; give this \
                     function another name"
                )
            }
            Incoherence::Shadows {
                ty,
                name,
                interface,
                written,
                default,
            } => {
                let (ty, name) = (text(ty), text(name));
                let instead = match default {
                    Shadowed::Final => format!(
                        "`{interface}`'s `{name}` is final and cannot be overridden, so give \
                         this function another name"
                    ),
                    Shadowed::Derived => format!(
                        "the derived impl cannot override it, so give this function another \
                         name, or replace the derive with `impl {interface} for {written}` and \
                         write `fn {name}` there"
                    ),
                    Shadowed::Open => format!(
                        "to override the default, write `fn {name}` in `impl {interface} for \
                         {written}` instead"
                    ),
                };
                format!(
                    "`{ty}.{name}` shadows the default `{name}` that `{interface}` gives `{ty}`, \
                     and Nomi does not overload, so a call `{ty}.{name}(...)` would name both; \
                     {instead}"
                )
            }
            Incoherence::OfType { ty, written } => format!(
                "`{ty}` is a type, and `impl {written}` takes an interface: write these \
                 functions in the body of `{ty}`'s declaration, before its `end`"
            ),
            Incoherence::Elsewhere {
                name,
                written,
                file,
            } => format!(
                "orphan impl: `impl {written}` in file \"{file}\" names `{name}`, which another \
                 file declares — `impl Name` gives an interface its own functions in the file \
                 that declares it, and a type's functions are written in its declaration"
            ),
            Incoherence::Unwritten { interface, ty, .. } => {
                let name = |x: &DeclId| program.text(program.decls[*x].name);
                format!(
                    "`{}` implements `{}` more than once, so each impl writes its type \
                     arguments in its header",
                    name(ty),
                    name(interface)
                )
            }
            Incoherence::Covers {
                impl_of,
                ty,
                others,
                covered,
            } => {
                let ty = program.text(program.decls[*ty].name);
                let own = program.display(*impl_of);
                let others = others.iter().map(|&x| format!("`{}`", program.display(x)));
                let others = crate::diagnostic::joined(&others.collect::<Vec<_>>());
                match covered {
                    true => format!(
                        "overlapping impls: std's {others} for `{ty}` is generic in its type \
                         arguments, so it covers `{own}`, which this impl implements"
                    ),
                    false => format!(
                        "overlapping impls: `{own}` for `{ty}` is generic in its type arguments, \
                         so it covers {others}, which `{ty}` also implements"
                    ),
                }
            }
            Incoherence::Blocks {
                written,
                count,
                file,
            } => format!(
                "duplicate type-owned impl: `impl {written}` appears {count} times in file \
                 \"{file}\" — merge its functions into one block"
            ),
        }
    }
}

impl Incoherence {
    pub(crate) fn help(&self, program: &Program) -> Option<String> {
        Some(match self {
            Incoherence::Unwritten {
                header, written, ..
            } => format!("write `impl {} for {written}`", program.display(*header)),
            Incoherence::Covers { .. } => "a receiver implements an interface either once, \
                                           generic in its type arguments, or once per distinct \
                                           concrete argument list"
                .into(),
            _ => return None,
        })
    }
}

impl Stray {
    fn message(&self, interface: &str, program: &Program) -> String {
        let text = |x: &Name| program.text(*x);
        match self {
            Stray::NoneLocal => "the interface, the implementing type, or a type heading a type \
                                 argument the interface's functions take must be declared in the \
                                 implementing package"
                .to_string(),
            Stray::Literal { arg } => format!(
                "a typed literal's handler is chosen by its type alone, so a type implements \
                 `{interface}` once and `{}` cannot set a second impl apart from the first",
                text(arg)
            ),
            Stray::OnlyResults { arg, param } => format!(
                "`{}` stands in `{interface}`'s type parameter `{}`, which only results name, so \
                 an impl there would compete for calls that already exist; a local type admits an \
                 impl only where a parameter takes it",
                text(arg),
                text(param)
            ),
            Stray::Generic { param, arg } => format!(
                "the impl is generic in `{interface}`'s type parameter `{}` (`{}`); an impl \
                 admitted by a local type argument names one concrete type there",
                text(param),
                program.display(*arg)
            ),
            Stray::AnyType { ty } => format!(
                "its receiver is the bare type parameter `{}`, which stands for every type, so \
                 the impl would claim std's types too; a type argument the package declares \
                 admits an impl only for a receiver that is a type",
                program.display(*ty)
            ),
            Stray::AnyBefore { arg, param, before } => format!(
                "`{interface}`'s type parameter `{}`, before `{}`, is the bare type parameter \
                 `{}`, which stands for every type, so the impl would claim impls other packages \
                 may write; a type argument the package declares admits an impl only when no \
                 earlier type argument is a bare type parameter",
                text(param),
                text(arg),
                program.display(*before)
            ),
            Stray::Inside { arg, name } => format!(
                "`{}` is declared in this package but does not head the type argument `{}`; only \
                 a type argument the package's own type heads admits the impl",
                text(name),
                program.display(*arg)
            ),
        }
    }
}

/// Reports what the impls of the whole program are not to be together.
pub(crate) fn run(declared: &mut Declaring<'_>) {
    let mut stage = Coherence { declared };
    stage.duplicates();
    stage.functions();
    stage.blocks();
    stage.orphans();
    stage.elsewhere();
}

/// The types that one impl may be for. A host type is known by its name
/// alone, whichever file declares it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Receiver {
    Host(Box<str>),
    Declared(Box<str>, Box<str>),
}

/// Reports the impl `node` of `file` when others of its interface for its
/// type leave open which one a call means.
pub(crate) fn overlaps(declared: &mut Declaring<'_>, file: FileId, node: &Node) {
    Coherence { declared }.overlaps(file, node);
}

/// An interface's arguments in an impl, where the impl has types.
type Arguments = Option<Vec<Option<TypeId>>>;

/// The impls of one interface for one type at the same arguments.
type Instance = (Arguments, Vec<ImplId>);

struct Coherence<'d, 'a> {
    declared: &'d mut Declaring<'a>,
}

impl<'a> Coherence<'_, 'a> {
    fn program(&self) -> &Program {
        &self.declared.program
    }

    fn sources(&self) -> &'a Sources {
        self.declared.sources
    }

    fn block(&self, id: ImplId) -> &Impl {
        &self.program().impls[id]
    }

    /// The impls of the program's own files.
    fn own(&self) -> Vec<ImplId> {
        let own = |id: &ImplId| &*self.sources()[self.block(*id).file].package != "std";
        self.program().impls.ids().filter(own).collect()
    }

    fn report(&mut self, file: FileId, pos: Pos, what: Incoherence) {
        let problem = Problem::Incoherent(Box::new(what));
        self.declared.report(file, pos, 0, problem);
    }

    fn name_of(&self, decl: DeclId) -> &str {
        self.program().text(self.program().decls[decl].name)
    }

    fn module(&self, file: FileId) -> Box<str> {
        match self.sources().entry == Some(file) {
            true => "<project entry>".into(),
            false => self.sources()[file].module.clone(),
        }
    }

    fn package(&self, file: FileId) -> Box<str> {
        let described = self.sources().package(file);
        let of = |x: &'_ Package| match &*x.name {
            "" => x.root.clone(),
            _ => x.name.clone(),
        };
        match (described.map(of), &*self.sources()[file].package) {
            (Some(name), _) if !name.is_empty() => name,
            (_, "") => "<program>".into(),
            (_, package) => package.into(),
        }
    }

    fn node(&self, block: &Impl) -> Option<&'a Node> {
        let tree = &self.sources()[block.file].tree;
        tree.iter().find(|x| x.head.id == block.node)
    }

    /// Whether `block` is an impl of what nothing declares, which gives the
    /// type no functions.
    fn of_unknown(&self, block: &Impl) -> bool {
        block.origin == ImplOrigin::Block
            && self.node(block).is_some_and(|node| match &node.kind {
                NodeKind::ImplBlock(x) => x.interface.is_some(),
                _ => false,
            })
    }

    /// Where an error about an impl is.
    fn pos(&self, block: &Impl) -> Pos {
        let derived = self.node(block).and_then(|node| match &node.kind {
            NodeKind::ImplConformance(x) => {
                let mut all = x.interfaces.iter();
                let of = all.find(|x| {
                    // Its name comes after its module's, if that is written.
                    let name = spelled(x);
                    let at = x.head.pos.right(name.rfind('.').map_or(0, |x| x + 1));
                    let used = self.program().uses.get(&(block.file, at));
                    used.is_some_and(|x| block.interface.map(Means::Decl) == Some(x.means))
                });
                of.map(|x| x.head.pos)
            }
            _ => None,
        });
        let named = block
            .receiver
            .filter(|_| block.origin == ImplOrigin::NameOnlyDebug);
        let named = named.map(|x| self.program().decls[x].pos);
        derived.or(named).unwrap_or(block.pos)
    }

    /// The interface as the impl writes it.
    fn interface_text(&self, block: &Impl) -> Box<str> {
        let written = self.node(block).and_then(|node| match &node.kind {
            NodeKind::ImplBlock(x) => x.interface.as_deref().map(spelled),
            _ => None,
        });
        let name = || block.interface.map_or("", |x| self.name_of(x)).to_string();
        written.unwrap_or_else(name).into()
    }

    fn duplicates(&mut self) {
        let mut groups: BTreeMap<_, Vec<ImplId>> = BTreeMap::new();
        for id in self.program().impls.ids() {
            let block = self.block(id);
            let (Some(interface), Some(receiver)) = (block.interface, block.receiver) else {
                continue;
            };
            let program = self.program();
            let module = |decl: DeclId| self.sources()[program.decls[decl].file].module.clone();
            let name = |decl| Box::<str>::from(self.name_of(decl));
            let receiver = self.stands_for(receiver);
            let of = match program.decls[receiver].kind {
                DeclKind::HostType => Receiver::Host(name(receiver)),
                _ => Receiver::Declared(module(receiver), name(receiver)),
            };
            let key = (name(interface), module(interface), of);
            groups.entry(key).or_default().push(id);
        }
        let mut reached = None;
        for mut group in groups.into_values() {
            // std's impls are checked with std.
            let own = |x: &ImplId| !self.sources().is_std(self.block(*x).file);
            if group.len() < 2 || !group.iter().any(own) {
                continue;
            }
            if self.sources().takes_part_of_std {
                let reached = reached.get_or_insert_with(|| std_reached(self.sources()));
                group.retain(|x| own(x) || reached.contains(&self.block(*x).file));
            }
            let args = |id| self.program().head(id).map(|x| x.args.clone());
            let mut instances: Vec<Instance> = Vec::new();
            for id in group {
                let args = args(id);
                match instances.iter_mut().find(|x| x.0 == args) {
                    Some(x) => x.1.push(id),
                    None => instances.push((args, vec![id])),
                }
            }
            for i in 0..instances.len() {
                self.duplicate(&instances[i].1, &instances);
            }
        }
    }

    fn duplicate(&mut self, group: &[ImplId], all: &[Instance]) {
        let mut group = group.to_vec();
        // The name alone is only for a type that has no other `Debug`.
        let made = |x: &ImplId| self.block(*x).origin == ImplOrigin::NameOnlyDebug;
        if group.iter().any(|x| !made(x)) {
            group.retain(|x| !made(x));
        }
        let place = |id: ImplId| {
            let block = self.block(id);
            let entry = self.sources().entry == Some(block.file);
            let module = self.sources()[block.file].module.clone();
            (!entry, module, self.pos(block))
        };
        group.sort_by_cached_key(|&x| place(x));
        let &[first, _, ..] = &group[..] else {
            return;
        };
        let of = self.block(first);
        let (Some(interface), Some(receiver)) = (of.interface, of.receiver) else {
            return;
        };
        let written_in = |origin| {
            let of = group.iter().map(|&x| self.block(x));
            let of = of.filter(move |x| x.origin == origin).map(|x| x.file);
            of.collect::<Vec<FileId>>()
        };
        let written = written_in(ImplOrigin::Block);
        let mixed = written_in(ImplOrigin::Derive)
            .iter()
            .any(|x| written.contains(x));
        let ty = self.receiver_text(receiver);
        let what = if mixed {
            let interface = self.name_of(interface).into();
            Incoherence::Derived { interface, ty }
        } else {
            let mut modules: Vec<Box<str>> = Vec::new();
            for &id in &group {
                modules.push(self.module(self.block(id).file));
            }
            modules.sort_unstable();
            modules.dedup();
            if modules.len() == 1 {
                modules.clear();
            }
            Incoherence::Duplicate {
                interface: self.instance_text(first, interface, all),
                ty,
                modules,
            }
        };
        // The last that a reader can open, and that is written.
        let score = |id: &ImplId| {
            let block = self.block(*id);
            let own = &*self.sources()[block.file].package != "std";
            2 * u8::from(own) + u8::from(block.origin == ImplOrigin::Block)
        };
        let Some(&at) = group.iter().max_by_key(|x| score(x)) else {
            return;
        };
        let place = |x: ImplId| (self.block(x).file, self.pos(self.block(x)));
        let (file, pos) = place(at);
        let mut found = Diagnostic::new(file, pos, Problem::Incoherent(Box::new(what)));
        let others = group.iter().filter(|&&x| x != at).map(|&x| place(x));
        if let Some((file, pos)) = others.into_iter().find(|x| !self.sources().is_std(x.0)) {
            found = found.beside(file, pos, Beside::OtherImpl);
        }
        self.declared.program.diagnostics.push(found);
    }

    /// A type with the name of its module before it, unless the entry
    /// declares it.
    fn receiver_text(&self, receiver: DeclId) -> Box<str> {
        let receiver = self.stands_for(receiver);
        let of = &self.program().decls[receiver];
        let name = self.name_of(receiver);
        let plain =
            matches!(self.program().known.item(receiver), Some(x) if PRIMITIVES.contains(&x));
        let bare = of.kind == DeclKind::HostType && !plain;
        match bare || self.sources().entry == Some(of.file) {
            true => name.into(),
            false => format!("{}.{name}", self.sources()[of.file].short_name()).into(),
        }
    }

    /// The interface with the arguments that `id` writes, apart from those of
    /// the others of `all`.
    fn instance_text(&mut self, id: ImplId, interface: DeclId, all: &[Instance]) -> Box<str> {
        let written = self.program().head(id).is_some_and(|x| x.written);
        let mut whole = |args: &Arguments| {
            let args: Vec<TypeId> = args.clone()?.into_iter().collect::<Option<_>>()?;
            Some(self.declared.program.types.named(interface, &args))
        };
        let of: Vec<_> = all.iter().map(|x| whole(&x.0)).collect();
        let at = all.iter().position(|x| x.1.contains(&id));
        let Some(own) = at.and_then(|x| of[x]).filter(|_| written) else {
            return self.name_of(interface).into();
        };
        let program = self.program();
        let plain = program.display(own);
        let same = of.iter().flatten().copied();
        let mut same = same.filter(|&x| x != own && program.display(x) == plain);
        match same.next() {
            Some(other) => program.display_both(own, other).0.into(),
            None => plain.into(),
        }
    }

    /// Reports the functions of a type that share a name with another.
    fn functions(&mut self) {
        let program = self.program();
        let mut own: Vec<(DeclId, DeclId)> = Vec::new();
        for id in self.own() {
            let block = self.block(id);
            let types = block.interface.is_none() && !self.of_unknown(block);
            let Some(ty) = block.receiver.filter(|_| types) else {
                continue;
            };
            let functions = block.items.iter().copied();
            let functions = functions.filter(|&x| {
                matches!(
                    program.decls[x].kind,
                    DeclKind::Function | DeclKind::HostFunction
                )
            });
            own.extend(functions.map(|x| (ty, x)));
        }
        let files = dependencies_first(self.sources(), program);
        let mut groups: BTreeMap<_, Vec<DeclId>> = BTreeMap::new();
        for &(ty, function) in &own {
            let key = (self.name_of(ty), self.name_of(function), ty);
            groups.entry(key).or_default().push(function);
        }
        let mut found = Vec::new();
        for ((.., ty), group) in groups {
            // One the checker made has no place of its own.
            let first = group.iter().filter(|&&x| program.decls[x].node.is_some());
            let first = first.min_by_key(|&&x| {
                let of = &program.decls[x];
                (of.pos, files.iter().position(|&y| y == of.file))
            });
            let Some(first) = first.filter(|_| group.len() > 1) else {
                continue;
            };
            let what = Incoherence::Functions {
                ty: program.decls[ty].name,
                name: program.decls[*first].name,
                count: group.len(),
            };
            found.push((*first, what));
        }
        let place = |x: DeclId| {
            let of = &program.decls[x];
            (self.sources()[of.file].module.clone(), of.pos)
        };
        own.retain(|x| program.decls[x.1].node.is_some());
        own.sort_by_cached_key(|x| place(x.1));
        let mut shadows = Vec::new();
        for (ty, function) in own {
            if let Some(interface) = self.taken(ty, function) {
                let what = Incoherence::Taken {
                    ty: program.decls[ty].name,
                    name: program.decls[function].name,
                    interface,
                };
                found.push((function, what));
            }
            shadows.extend(self.shadows(ty, function).map(|x| (function, x)));
        }
        found.append(&mut shadows);
        for (at, what) in found {
            let of = &self.program().decls[at];
            let (file, pos) = (of.file, of.pos);
            self.report(file, pos, what);
        }
    }

    /// The impls that give `ty` an interface, by the interface's name.
    fn given(&self, ty: DeclId) -> Vec<(ImplId, DeclId)> {
        let all = self.program().impls.ids();
        let of = all.filter(|&id| self.block(id).receiver == Some(ty));
        let of = of.filter_map(|id| Some((id, self.block(id).interface?)));
        let mut of: Vec<_> = of.collect();
        of.sort_by_key(|x| self.name_of(x.1));
        of
    }

    /// The interface whose function `function` of `ty`'s own is called.
    fn taken(&self, ty: DeclId, function: DeclId) -> Option<Box<str>> {
        let program = self.program();
        let name = program.decls[function].name;
        for (id, _) in self.given(ty) {
            let mut items = self.block(id).items.iter();
            if items.any(|&x| program.decls[x].name == name) {
                return Some(self.interface_text(self.block(id)));
            }
        }
        // Every type has a `Debug`.
        let debug = program.known.get(Item::Debug)?;
        let has = program.members.contains_key(&(debug, name));
        has.then(|| self.name_of(debug).into())
    }

    fn shadows(&self, ty: DeclId, function: DeclId) -> Option<Incoherence> {
        let program = self.program();
        let name = program.decls[function].name;
        let mut found: Vec<(Box<str>, ImplId, Shadowed)> = Vec::new();
        for (id, interface) in self.given(ty) {
            let block = self.block(id);
            let written = block.items.iter().any(|&x| program.decls[x].name == name);
            let member = program.members.get(&(interface, name));
            let member = member.and_then(|&x| program.member(x));
            let given = member.filter(|x| (x.has_default || x.host) && !written);
            let Some(member) = given else {
                continue;
            };
            let default = match block.origin {
                _ if !member.open => Shadowed::Final,
                ImplOrigin::Block => Shadowed::Open,
                _ => Shadowed::Derived,
            };
            found.push((self.interface_text(block), id, default));
        }
        let (interface, id, default) = found.into_iter().min_by(|a, b| a.0.cmp(&b.0))?;
        let node = self.node(self.block(id));
        let written = node.and_then(|x| receiver_of(x)).map(spelled);
        Some(Incoherence::Shadows {
            ty: program.decls[ty].name,
            name,
            interface,
            written: written
                .unwrap_or_else(|| self.name_of(ty).to_string())
                .into(),
            default,
        })
    }

    /// The `impl Name` blocks, with what each names.
    fn bare(&self) -> Vec<(ImplId, Pos, &'a TypeExpr)> {
        let mut out = Vec::new();
        for id in self.own() {
            let block = self.block(id);
            if block.origin == ImplOrigin::Block && block.interface.is_none() {
                let node = self.node(block).map(|x| &x.kind);
                if let Some(NodeKind::ImplBlock(x)) = node {
                    let of = x.receiver.as_deref().filter(|_| x.interface.is_none());
                    out.extend(of.map(|x| (id, block.pos, x)));
                }
            }
        }
        out
    }

    /// Reports the interfaces that one file gives functions in several
    /// blocks.
    fn blocks(&mut self) {
        let mut groups: BTreeMap<_, Vec<Pos>> = BTreeMap::new();
        for (id, pos, written) in self.bare() {
            let block = self.block(id);
            let kind = block.receiver.map(|x| self.program().decls[x].kind);
            if kind.is_none_or(|x| x == DeclKind::Interface) {
                let key = (block.file, spelled(written));
                groups.entry(key).or_default().push(pos);
            }
        }
        for ((file, written), at) in groups {
            if let (Some(&first), true) = (at.iter().min(), at.len() > 1) {
                let what = Incoherence::Blocks {
                    written: written.into(),
                    count: at.len(),
                    file: self.module(file),
                };
                self.report(file, first, what);
            }
        }
    }

    /// Reports the `impl Name` blocks that are not of an interface their file
    /// declares.
    fn elsewhere(&mut self) {
        let mut types = Vec::new();
        for (id, pos, written) in self.bare() {
            let block = self.block(id);
            let file = block.file;
            let of = block.receiver.map(|x| &self.program().decls[x]);
            let local = of.filter(|x| x.file == file).map(|x| x.kind);
            let name = block.receiver.map(|x| self.name_of(x));
            let name: Box<str> = match (name, crate::scope::head_name(written)) {
                (Some(name), _) => name.into(),
                (None, Some((_, name))) => name.into(),
                (None, None) => continue,
            };
            let written = spelled(written).into();
            match local {
                Some(DeclKind::Interface) => {}
                _ if self.is_alias_of(file, &name) => {
                    types.push((file, pos, Incoherence::OfType { ty: name, written }))
                }
                Some(_) => types.push((file, pos, Incoherence::OfType { ty: name, written })),
                None if of.is_some_and(|x| self.sources().are_one(x.file, file)) => {}
                None => {
                    let file_name = self.module(file);
                    let what = Incoherence::Elsewhere {
                        name,
                        written,
                        file: file_name,
                    };
                    self.report(file, pos, what);
                }
            }
        }
        for (file, pos, what) in types {
            self.report(file, pos, what);
        }
    }

    fn overlaps(&mut self, file: FileId, node: &Node) {
        let program = self.program();
        let own = program.impls_of(file).find(|x| x.1.node == node.head.id);
        let Some((own, block)) = own.map(|(id, x)| (id, x.clone())) else {
            return;
        };
        let (Some(interface), Some(ty)) = (block.interface, block.receiver) else {
            return;
        };
        let Some(head) = self.program().head(own).cloned() else {
            return;
        };
        if head.args.is_empty() || &*self.sources()[file].package == "std" {
            return;
        }
        let whole = |declared: &mut Declaring<'_>, args: &[Option<TypeId>]| {
            let args: Vec<TypeId> = args.iter().copied().collect::<Option<_>>()?;
            Some(declared.program.types.named(interface, &args))
        };
        let Some(impl_of) = whole(self.declared, &head.args) else {
            return;
        };
        let mut others: Vec<(TypeId, bool)> = Vec::new();
        let all = self.program().answers.get(&(ty, interface)).cloned();
        for id in all.unwrap_or_default() {
            let std = &*self.sources()[self.block(id).file].package == "std";
            let Some(other) = self.program().head(id).cloned() else {
                continue;
            };
            let types = &self.program().types;
            if may_overlap(types, head.receiver, other.receiver) && other.args != head.args {
                let other = whole(self.declared, &other.args);
                others.extend(other.map(|x| (x, std)));
            }
        }
        if others.is_empty() {
            return;
        }
        if !head.written {
            let written = receiver_of(node).map(spelled).unwrap_or_default();
            let what = Incoherence::Unwritten {
                interface,
                ty,
                header: impl_of,
                written: written.into(),
            };
            self.report(file, block.pos, what);
            return;
        }
        let types = &self.program().types;
        let covered = !types.has_params(impl_of);
        others.retain(|&(other, std)| {
            let covers = !covered || std && types.has_params(other);
            covers && may_overlap(types, impl_of, other)
        });
        let mut found: Vec<TypeId> = Vec::new();
        for (other, _) in others {
            if !found.contains(&other) {
                found.push(other);
            }
        }
        if !found.is_empty() {
            let what = Incoherence::Covers {
                impl_of,
                ty,
                others: found,
                covered,
            };
            self.report(file, block.pos, what);
        }
    }

    fn orphans(&mut self) {
        let mut found = Vec::new();
        for id in self.own() {
            let block = self.block(id).clone();
            let Some(interface) = block.interface else {
                continue;
            };
            let receiver = block.receiver.or_else(|| self.namesake(&block));
            let receiver = receiver.map(|x| self.stands_for(x));
            let Some((ty_package, why)) = self.stray(id, &block, interface, receiver) else {
                continue;
            };
            let program = self.program();
            let ty: Box<str> = match (receiver, program.head(id)) {
                (Some(decl), _) => self.name_of(decl).into(),
                (None, Some(head)) => program.display(head.receiver).into(),
                (None, None) => continue,
            };
            for &item in &block.items {
                let of = &program.decls[item];
                let pos = match of.node {
                    Some(_) => of.pos,
                    None => self.pos(&block),
                };
                let what = Incoherence::Orphan {
                    interface: self.name_of(interface).into(),
                    interface_package: self.package(program.decls[interface].file),
                    ty: Box::clone(&ty),
                    ty_package: ty_package.clone(),
                    package: self.package(block.file),
                    function: of.name,
                    why: why.clone(),
                };
                let key = (
                    self.name_of(interface).to_string(),
                    program.text(of.name).to_string(),
                );
                found.push((key, block.file, pos, what));
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        for (_, file, pos, what) in found {
            self.report(file, pos, what);
        }
    }

    /// Whether `file` declares a typealias of this name.
    fn is_alias_of(&self, file: FileId, name: &str) -> bool {
        let program = self.program();
        let found = program.names.find(name);
        let found = found.and_then(|x| program.module_scope(file).names.get(&x)?.target.decl());
        found.is_some_and(|x| {
            let of = &program.decls[x];
            of.kind == DeclKind::Alias && of.file == file
        })
    }

    /// The type of std with the name of one that nothing declares where
    /// `block` writes it.
    fn namesake(&self, block: &Impl) -> Option<DeclId> {
        let program = self.program();
        let written = receiver_of(self.node(block)?)?;
        self.std_named(program.names.find(&crate::scope::head_name(written)?.1)?)
    }

    /// The type of std with the name of the host type `decl`, when the prelude
    /// has that name: a declaration of another with it does not count, as in
    /// Go. Or `decl`.
    fn stands_for(&self, decl: DeclId) -> DeclId {
        let program = self.program();
        let of = &program.decls[decl];
        let reserved = program
            .prelude
            .is_some_and(|x| program.scopes[x].names.contains_key(&of.name));
        let taken = of.kind == DeclKind::HostType && reserved;
        let std = taken.then(|| self.std_named(of.name)).flatten();
        std.unwrap_or(decl)
    }

    fn std_named(&self, name: Name) -> Option<DeclId> {
        let program = self.program();
        let mut std = self
            .sources()
            .ids()
            .filter(|&x| &*self.sources()[x].package == "std");
        std.find_map(|file| {
            let found = program.module_scope(file).names.get(&name)?.target.decl()?;
            program.decls[found].kind.is_type().then_some(found)
        })
    }

    /// The package of the type of an impl that its own package does not get
    /// to write, and why.
    fn stray(
        &mut self,
        id: ImplId,
        block: &Impl,
        interface: DeclId,
        receiver: Option<DeclId>,
    ) -> Option<(Option<Box<str>>, Stray)> {
        let sources = self.sources();
        let package = &sources[block.file].package;
        let program = &mut self.declared.program;
        let local =
            |program: &Program, decl: DeclId| sources[program.decls[decl].file].package == *package;
        // An impl for a type that nothing declares has no types.
        let head = program.head(id).cloned().unwrap_or_else(|| ImplHead {
            params: Vec::new(),
            receiver: program.types.unknown(),
            args: Vec::new(),
            written: false,
        });
        let any = matches!(program.types.kind(head.receiver), TypeKind::Param(_));
        if local(program, interface) || receiver.is_some_and(|x| local(program, x)) {
            return None;
        }
        if !any && receiver.is_none() {
            return None;
        }
        let own_head = |program: &Program, ty: TypeId| {
            let decl = program.types.as_named(ty)?.0;
            local(program, decl).then(|| program.decls[decl].name)
        };
        let declared = program.type_decl(interface)?.clone();
        let members = match declared.shape {
            Shape::Interface { members, .. } => members,
            _ => Vec::new(),
        };
        let takes = |program: &mut Program, param| {
            members.iter().any(|&x| {
                let params = program.member(x).map(|x| x.params.clone());
                let mut params = params.unwrap_or_default().into_iter();
                params.any(|x| program.types.mentions(x, param))
            })
        };
        let literal = [Item::Literal, Item::CheckedLiteral];
        let literal = literal.iter().any(|&x| program.known.is(interface, x));
        let mut why = None;
        for (i, (&arg, &param)) in head.args.iter().zip(&declared.params).enumerate() {
            let Some((ty, arg)) = arg.and_then(|x| Some((x, own_head(program, x)?))) else {
                continue;
            };
            let name = |program: &Program, param| program.types.params[param].name;
            let before = head.args[..i].iter().zip(&declared.params);
            let mut before = before.filter_map(|(x, &param)| Some(((*x)?, param)));
            let is_param = |x: &(TypeId, _)| matches!(program.types.kind(x.0), TypeKind::Param(_));
            let refused = if literal {
                Stray::Literal { arg }
            } else if let Some((before, param)) = before.find(is_param) {
                let param = name(program, param);
                match takes(program, declared.params[i]) {
                    true => Stray::AnyBefore { arg, param, before },
                    false => Stray::OnlyResults {
                        arg,
                        param: name(program, declared.params[i]),
                    },
                }
            } else if !takes(program, param) {
                let param = name(program, param);
                Stray::OnlyResults { arg, param }
            } else if program.types.has_params(ty) {
                let param = name(program, param);
                Stray::Generic { param, arg: ty }
            } else if any {
                Stray::AnyType { ty: head.receiver }
            } else {
                return None;
            };
            why = why.or(Some(refused));
        }
        let inside = || {
            head.args.iter().flatten().find_map(|&arg| {
                let mut found = None;
                program.types.walk(arg, &mut |kind| {
                    if let TypeKind::Named(decl, _) = kind {
                        if found.is_none() && local(program, *decl) {
                            found = Some(program.decls[*decl].name);
                        }
                    }
                });
                found.map(|name| Stray::Inside { arg, name })
            })
        };
        let why = why.or_else(inside).unwrap_or(Stray::NoneLocal);
        let of = receiver.map(|x| self.program().decls[x].file);
        Some((of.map(|x| self.package(x)), why))
    }
}

/// The host types that are said with their module's name.
const PRIMITIVES: &[Item] = &[
    Item::Int,
    Item::Float,
    Item::Decimal,
    Item::String,
    Item::Byte,
    Item::Bytes,
    Item::Unit,
    Item::Infallible,
    Item::AssertionFailure,
    Item::Codepoint,
    Item::Range,
];

fn receiver_of(node: &Node) -> Option<&TypeExpr> {
    match &node.kind {
        NodeKind::ImplBlock(x) => x.receiver.as_deref(),
        NodeKind::ImplConformance(x) => x.receiver.as_deref(),
        _ => None,
    }
}

/// Whether some type is both `a` and `b`, where a type parameter is any.
fn may_overlap(types: &Types, a: TypeId, b: TypeId) -> bool {
    fn parts(kind: &TypeKind) -> Vec<TypeId> {
        let mut out = Vec::new();
        each_part(kind, &mut |x| out.push(x));
        out
    }
    let (x, y) = (types.kind(a), types.kind(b));
    let open = |x: &TypeKind| matches!(x, TypeKind::Param(_) | TypeKind::Var(_));
    if a == b || open(x) || open(y) {
        return true;
    }
    let same = match (x, y) {
        (TypeKind::Named(x, _), TypeKind::Named(y, _)) => x == y,
        _ => std::mem::discriminant(x) == std::mem::discriminant(y),
    };
    let (x, y) = (parts(x), parts(y));
    let mut pairs = x.iter().zip(&y);
    same && x.len() == y.len() && pairs.all(|(&x, &y)| may_overlap(types, x, y))
}
