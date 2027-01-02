//! Names as expressions, and what follows a `.`.

use nomi_syntax::ast::{FilePath, Ident, Node, NodeId, NodeKind, Syntax, Visibility};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ParamId, TypeId};
use crate::diagnostic::{Asked, Edit, Fix, Problem, Qualifier};
use crate::elaborate::{AppRead, Call, Fill, Step, Types};
use crate::infer::Mode;
use crate::known::Item;
use crate::misshapen::Misshapen;
use crate::names::Name;
use crate::program::{DeclKind, ImplOrigin, Meaning, Means, Shape, Target};
use crate::rules::visibility::{home_of, is_fetched, Unseen};
use crate::source::{Extent, Reached};
use crate::suggest::did_you_mean;
use crate::types::{FuncType, TypeKind};
use crate::unchosen::Why;
use crate::unreached::{Holder, Unreached};

use super::names::Found;
use super::pattern::FieldType;
use super::solve::Opening;
use super::syntax::{is_old, names_in, starts_at};
use super::waits::{Member, Wait};
use super::{Checker, Frame, Ty};

/// What a name written as an expression turned out to be.
#[derive(Clone, Copy, Default)]
pub(super) struct Reference {
    pub ty: Ty,
    pub decl: Option<DeclId>,
    /// The type or the type parameter it is qualified by.
    pub owner: Option<Owner>,
}

/// What is before a `.`.
#[derive(Clone, Copy)]
pub(super) enum Owner {
    Module(FileId),
    Type(DeclId),
    Param(ParamId),
    Value(Ty),
}

/// Where a type has a function from.
#[derive(Clone, Copy, Debug)]
pub(super) struct Provided {
    /// Absent for the type's own.
    pub interface: Option<DeclId>,
    /// Absent when the impl does not write the function: the interface's
    /// default, or a `derive`.
    pub item: Option<DeclId>,
    /// The file of the impl.
    pub file: FileId,
}

const ORDINALS: &[&str] = &[
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
    "twentieth",
];

/// The type that `A.B` names.
struct Dotted<'a> {
    /// `A`, when that is a type here too.
    whole: Option<(&'a Node, DeclId)>,
    /// Where `B` is.
    pos: Pos,
    decl: DeclId,
}

impl<'a> Checker<'_, 'a> {
    /// Notes the functions each type has.
    pub(super) fn index_provided(&mut self) {
        let program = &self.declared.program;
        let mut found = std::mem::take(&mut self.kept.provided);
        for id in program.new_impls() {
            let block = &program.impls[id];
            let Some(receiver) = block.receiver else {
                continue;
            };
            let mut written = Vec::new();
            for &item in &block.items {
                let name = program.decls[item].name;
                written.push(name);
                let provided = Provided {
                    interface: block.interface,
                    item: Some(item),
                    file: block.file,
                };
                found.entry((receiver, name)).or_default().push(provided);
            }
            let Some(interface) = block.interface else {
                continue;
            };
            if block.origin == ImplOrigin::NameOnlyDebug {
                continue;
            }
            let shape = program.type_decl(interface).map(|x| &x.shape);
            let Some(Shape::Interface { members, .. }) = shape else {
                continue;
            };
            for &member in members {
                let name = program.decls[member].name;
                if !written.contains(&name) {
                    let provided = Provided {
                        interface: Some(interface),
                        item: None,
                        file: block.file,
                    };
                    found.entry((receiver, name)).or_default().push(provided);
                }
            }
        }
        self.kept.provided = found;
    }

    /// Where the type `decl` has its functions `name` from, as the file that is
    /// checked has them.
    pub(super) fn provided(
        &self,
        decl: DeclId,
        name: Name,
    ) -> impl Iterator<Item = &Provided> + Clone {
        let (program, file) = (&self.declared.program, self.file());
        let all = self.kept.provided.get(&(decl, name)).into_iter().flatten();
        all.filter(move |x| program.reaches(file, x.file))
    }

    /// The function `name` of the type `decl`: its own, or the one of the one
    /// interface that gives it one.
    pub(super) fn type_function(&mut self, decl: DeclId, name: Name) -> Option<DeclId> {
        let mut provided = self.provided(decl, name);
        if let Some(own) = provided.clone().find(|x| x.interface.is_none()) {
            return own.item;
        }
        let first = *provided.next()?;
        if provided.any(|x| x.interface != first.interface) {
            return None;
        }
        let interface = first.interface?;
        let member = self.declared.program.members.get(&(interface, name));
        first.item.or(member.copied())
    }

    /// The function of an interface that `decl` is in an impl, when the type
    /// it is named by has that interface from more than one.
    pub(super) fn shared_member(&mut self, decl: DeclId, owner: Option<Owner>) -> Option<DeclId> {
        let Some(Owner::Type(ty)) = owner else {
            return None;
        };
        let name = self.name_of(decl);
        let mut provided = self.provided(ty, name);
        let first = *provided.next()?;
        if provided.next().is_none() || first.item != Some(decl) {
            return None;
        }
        let key = (first.interface?, name);
        self.declared.program.members.get(&key).copied()
    }

    // Names.

    /// The type parameter that `name` is before a `.`.
    fn type_param(&self, name: Name) -> Option<ParamId> {
        let mut others = self.body.qualifiers.iter().rev();
        let other = || others.find(|x| x.0 == name).map(|x| x.1);
        self.body.env.param(name).or_else(other)
    }

    /// What `node`, a name with or without a qualifier, stands for. `callee`
    /// is whether it is about to be called.
    pub(super) fn reference(&mut self, node: &'a Node, callee: bool) -> Reference {
        let pos = node.head.pos;
        match &node.kind {
            NodeKind::Ident(x) => self.name(pos, &x.name, callee),
            NodeKind::TypeIdent(x) => {
                let name = self.intern(&x.name);
                if let Some(param) = self.type_param(name) {
                    self.used(pos, Means::Param(param), None);
                    if let Some(problem) = self.declared.unsaid(&self.body.env, param) {
                        self.problem(pos, problem);
                        return Reference::default();
                    }
                    return Reference {
                        ty: Some(self.program().types.param(param)),
                        ..Reference::default()
                    };
                }
                self.name(pos, &x.name, callee)
            }
            NodeKind::FieldAccess(x) => {
                self.restates(node, x);
                self.field_access(node.head.id, Some(node), (&x.object, &x.field), callee)
            }
            _ => Reference::default(),
        }
    }

    fn name(&mut self, pos: Pos, name: &str, callee: bool) -> Reference {
        let found = self.find(name);
        if name == "old" && self.body.old.is_some() {
            if let Some(found) = found {
                self.two_olds(pos, found);
                match found {
                    Found::Module(_) => self.file_as_value(pos, name),
                    // What is called is the binding.
                    _ if callee => return self.named_by(pos, name, found, callee),
                    _ => {}
                }
                return Reference::default();
            }
            let old = self.body.old.as_ref().map(|x| (x.ty, x.missing));
            let ty = old.and_then(|x| self.if_known(x.0));
            if let (Some(ty), true) = (ty, old.is_some_and(|x| x.1)) {
                let under = self.base(ty);
                if self.sequence_of(under).is_none() && !self.is(Some(under), Item::Map) {
                    let ty = self.resolved(ty);
                    self.misshapen(pos, Misshapen::NoOld { ty });
                }
            }
            self.used(pos, Means::Old, ty);
            return Reference {
                ty,
                ..Reference::default()
            };
        }
        match found {
            Some(found) => self.named_by(pos, name, found, callee),
            None => {
                if let Some(decl) = self.sibling(name) {
                    return self.declaration(pos, decl, callee);
                }
                if callee && self.ambiguous_sibling(pos, name) {
                    return Reference::default();
                }
                if name == "todo" {
                    let ty = self.never();
                    return Reference {
                        ty,
                        ..Reference::default()
                    };
                }
                self.undefined(pos, name);
                Reference::default()
            }
        }
    }

    /// What the name `name` stands for where it is bound to `found`.
    fn named_by(&mut self, pos: Pos, name: &str, found: Found, callee: bool) -> Reference {
        match found {
            Found::Local(id) => {
                self.used(pos, Means::Local(id), None);
                Reference {
                    ty: self.local_type(id),
                    ..Reference::default()
                }
            }
            Found::Decl(decl) => {
                if let Some(interface) = self.interface_of(decl).filter(|_| callee) {
                    if let Some(own) = self.sibling(name) {
                        return self.declaration(pos, own, callee);
                    }
                    if !self.ambiguous_sibling(pos, name) {
                        self.bare_dispatch(pos, name, interface);
                    }
                    return Reference::default();
                }
                self.needs_enum(pos, decl, false);
                self.declaration(pos, decl, callee)
            }
            // The placeholder is read as one in a file of its name too.
            Found::Module(_) | Found::Unresolved if name == "todo" => Reference {
                ty: self.never(),
                ..Reference::default()
            },
            Found::Module(file) => {
                self.used(pos, Means::Module(file), None);
                self.file_as_value(pos, name);
                Reference::default()
            }
            Found::Directory(spelled) => {
                self.directory(pos, (name, spelled), true);
                Reference::default()
            }
            Found::Unresolved => {
                if self.import_of(name).is_some() {
                    self.file_as_value(pos, name);
                }
                Reference::default()
            }
        }
    }

    /// Reports an `old` in the new value of a field or a key, where `found`
    /// has that name too.
    fn two_olds(&mut self, pos: Pos, found: Found) {
        let means = match found {
            Found::Local(id) => Some(Means::Local(id)),
            Found::Decl(id) => Some(Means::Decl(id)),
            Found::Module(id) => Some(Means::Module(id)),
            Found::Directory(_) | Found::Unresolved => None,
        };
        if let Some(means) = means {
            self.used(pos, means, None);
        }
        self.misshapen(pos, Misshapen::TwoOlds);
    }

    fn file_as_value(&mut self, pos: Pos, name: &str) {
        let path = name.into();
        let help = format!("name one of its members, as in `{name}.function(x)`");
        let problem = Problem::Unreached(Unreached::File { path });
        self.problem_helped(pos, problem, [help], None);
    }

    /// The path of the import that binds a file or a directory as `name`
    /// among the declarations of the file.
    fn import_of(&self, name: &str) -> Option<&str> {
        let program = &self.declared.program;
        let name = program.names.find(name)?;
        let mut all = program.files[self.file()].modules.iter();
        all.find(|x| x.bound == name).map(|x| &*x.spelled)
    }

    /// The local or the declaration that `name` stands for here.
    fn holder(&self, name: &str) -> Option<Holder> {
        let program = &self.declared.program;
        let (what, pos) = match self.find(name)? {
            Found::Local(id) => {
                let local = &program.locals[id];
                (local.kind.label(), local.pos)
            }
            Found::Decl(id) => {
                let decl = &program.decls[id];
                (decl.kind.label(), decl.pos)
            }
            Found::Module(_) | Found::Directory(_) | Found::Unresolved => return None,
        };
        Some(Holder {
            what,
            line: pos.line,
        })
    }

    /// How to reach `member` of the file that an import binds as `object`,
    /// whose name a value has here.
    fn shadowed_file_help(&self, object: &Node, member: &str) -> Option<String> {
        let NodeKind::Ident(x) = &object.kind else {
            return None;
        };
        let path = self.import_of(&x.name)?;
        let segments: Vec<&str> = path.split("::").collect();
        if let Reached::Directory(_) = self.declared.sources.reach(self.file(), &segments) {
            return None;
        }
        let by = self.holder(&x.name)?;
        let instead = match segments[..] {
            [.., above, last] => format!(
                "import `{}` in place of `{path}` and write `{above}::{last}.{member}`",
                &path[..path.len() - last.len() - 2]
            ),
            _ => "import the file under another name with `as`".to_string(),
        };
        Some(format!(
            "`{}` here is {by}, not the file {path}; {instead}",
            x.name
        ))
    }

    /// Whether a statement among the declarations of the file binds `text`,
    /// which is the error to report.
    fn bound_by_file(&self, text: &str) -> bool {
        let tree = self.declared.sources[self.file()].tree.iter();
        tree.into_iter().any(|x| match &x.kind {
            NodeKind::Binding(x) => &*x.name == text,
            NodeKind::PatternDestructure(x) => names_in(&x.pattern).iter().any(|x| x.name == text),
            NodeKind::PatternBinding(x) => names_in(&x.pattern).iter().any(|x| x.name == text),
            _ => false,
        })
    }

    /// Whether `text` is the name of an import that found nothing, which has
    /// an error of its own.
    pub(super) fn imported_nothing(&self, text: &str) -> bool {
        let program = &self.declared.program;
        let name = program.names.find(text);
        let found = name.and_then(|x| program.lookup(self.body.env.scope, x));
        found.is_some_and(|x| x.target == Target::Unresolved)
    }

    /// Reports a name that nothing has.
    pub(super) fn undefined(&mut self, pos: Pos, text: &str) {
        if text == "_" {
            return self.problem(pos, Problem::DiscardRead);
        }
        if self.bound_by_file(text) || self.imported_nothing(text) {
            return;
        }
        let upper = text.starts_with(char::is_uppercase);
        let name = self.intern(text);
        let stage = self.body.stage_params.iter().rev().find(|x| x.0 == name);
        if let Some(&(name, stage, line)) = stage {
            return self.problem(pos, Problem::StageParam { name, stage, line });
        }
        if let Some(problem) = self.unqualified(text, false).filter(|_| upper) {
            return self.problem(pos, problem);
        }
        let (help, fix) = match upper {
            true => (self.name_help(text), None),
            false => self.value_help(pos, text),
        };
        self.problem_helped(pos, Problem::UndefinedName { name, upper }, help, fix);
    }

    /// What the type or the variant `text`, which nothing is called, was
    /// meant to be.
    pub(super) fn name_help(&self, text: &str) -> Option<String> {
        let scope = self.body.env.scope;
        let program = &self.declared.program;
        let named = |x: Option<DeclKind>| x.is_some_and(|x| x.is_type() || x == DeclKind::Variant);
        let import = program.type_import(text);
        import.or_else(|| did_you_mean(text, program.names_seen(scope, named)))
    }

    /// The same for a value, with what writes it so.
    fn value_help(&mut self, pos: Pos, text: &str) -> (Option<String>, Option<Fix>) {
        let end = pos.right(text.len());
        let instead = |new: &str| {
            let edit = Edit::new(pos, end, new.to_string());
            Some(Fix::new(format!("Write `{new}`"), vec![edit]))
        };
        match text {
            "true" | "false" => {
                let new = if text == "true" { "True" } else { "False" };
                let help = format!("the Bool literal is '{new}'");
                return (Some(help), instead(new));
            }
            "nil" | "null" | "NULL" | "undefined" | "none" | "Nothing" => {
                let help = "Nomi has no null: a value that may be absent is an `Option<T>`, \
                            `None` or `Some(value)`";
                return (Some(help.into()), instead("None"));
            }
            "old" => {
                let help = "`old` is the value a field already holds only in that field's new \
                            value inside an update, as in `{..user, visits: old + 1}`";
                return (Some(help.into()), None);
            }
            _ => {}
        }
        let program = &self.declared.program;
        if let Some(import) = program.module_import(text) {
            return (Some(import), None);
        }
        let named = |x: Option<DeclKind>| {
            use DeclKind::{Function, HostFunction, Once, Variant};
            x.is_none_or(|x| matches!(x, Function | HostFunction | Once | Variant))
        };
        let mut names = program.names_seen(self.body.env.scope, named);
        names.extend(self.body.frames.iter().filter_map(|x| match x {
            Frame::Local(name, _) => Some(program.text(*name)),
            Frame::Block(_) => None,
        }));
        if let Some(base) = text.strip_suffix('?').filter(|x| names.contains(x)) {
            let (help, fix) = tried(base, pos, end);
            return (Some(help), Some(fix));
        }
        if let Some(help) = did_you_mean(text, names) {
            return (Some(help), None);
        }
        self.dispatch_help(pos, text)
    }

    /// The interfaces in scope that have the function `text`, which a call
    /// names before it.
    fn dispatch_help(&self, pos: Pos, text: &str) -> (Option<String>, Option<Fix>) {
        let program = &self.declared.program;
        let interface = |x: Option<DeclKind>| x == Some(DeclKind::Interface);
        let mut owners = program.names_seen(self.body.env.scope, interface);
        owners.retain(|x| {
            let decl = program.find_type(self.body.env.scope, None, x);
            let Some(Shape::Interface { members, .. }) =
                decl.and_then(|x| program.type_decl(x)).map(|x| &x.shape)
            else {
                return false;
            };
            let mut names = members.iter().map(|&x| program.text(program.decls[x].name));
            names.any(|x| x == text)
        });
        owners.sort_unstable();
        owners.dedup();
        let calls: Vec<String> = owners
            .iter()
            .map(|x| format!("`{x}.{text}(...)`"))
            .collect();
        if calls.is_empty() {
            return (None, None);
        }
        let help = format!(
            "Nomi calls an interface's function through the interface or a type: {}",
            calls.join(" or ")
        );
        let fix = match owners[..] {
            [one] => {
                let edit = Edit::new(pos, pos, format!("{one}."));
                Some(Fix::new(format!("Call `{one}.{text}`"), vec![edit]))
            }
            _ => None,
        };
        (Some(help), fix)
    }

    /// Reports a variant of this file that is written alone.
    pub(super) fn needs_enum(&mut self, pos: Pos, decl: DeclId, fields: bool) {
        if !self.is_bare(decl) {
            return;
        }
        let name = self.name_of(decl);
        let name = self.text(name).to_string();
        if let Some(problem) = self.unqualified(&name, fields) {
            self.problem(pos, problem);
        }
    }

    /// Whether `decl` is a variant of this file, whose name alone does not
    /// say so.
    pub(super) fn is_bare(&mut self, decl: DeclId) -> bool {
        let of = &self.declared.program.decls[decl];
        let anywhere = ["Some", "None", "Ok", "Err"].contains(&self.text(of.name));
        of.kind == DeclKind::Variant && of.file == self.file() && !anywhere
    }

    /// What is said of a variant that is written without its enum.
    pub(super) fn unqualified(&mut self, text: &str, fields: bool) -> Option<Problem> {
        let name = self.program().names.find(text)?;
        let scope = self.declared.program.files[self.file()].scope;
        let program = &self.declared.program;
        let mut owners = Vec::new();
        for binding in program.scopes[scope].names.values() {
            let Some(decl) = binding.target.decl() else {
                continue;
            };
            let of = &program.decls[decl];
            let named = program.members.get(&(decl, name)).copied();
            let is_variant = |x| program.decls[x].kind == DeclKind::Variant;
            let of_enum = of.kind == DeclKind::Enum && named.is_some_and(is_variant);
            let known = owners.iter().any(|x: &(_, _, _, DeclId)| x.3 == decl);
            if of_enum && !known {
                owners.push((binding.imported, of.file, of.pos, decl));
            }
        }
        owners.sort_by_key(|x| (x.0, x.1, x.2));
        let owners: Vec<Name> = owners.iter().map(|x| program.decls[x.3].name).collect();
        (!owners.is_empty()).then_some(Problem::UnqualifiedVariant {
            name,
            owners,
            fields,
        })
    }

    /// The function `name` that the type or the interface around this body
    /// has, which a body beside it calls without its type's name: one that
    /// the file writes for the type before one that the type has elsewhere.
    fn sibling(&mut self, name: &str) -> Option<DeclId> {
        let name = self.program().names.find(name)?;
        if let Some((interface, _)) = self.body.interface {
            return self.program().members.get(&(interface, name)).copied();
        }
        let function = self.body.function?;
        let holder = self.program().decls[function].holder?;
        let receiver = self.program().impls[holder].receiver?;
        if self.providers(receiver, name).len() > 1 {
            return None;
        }
        let file = self.file();
        let program = self.program();
        let mut beside = program.impls_of(file).map(|x| x.1);
        let written = beside.find_map(|x| {
            let here = x.receiver == Some(receiver);
            let mut items = x.items.iter().copied().filter(|_| here);
            items.find(|&x| program.decls[x].name == name)
        });
        drop(beside);
        match written {
            Some(own) => Some(own),
            None => self.type_function(receiver, name),
        }
    }

    /// Reports a call of `name` in an impl whose type has it from two
    /// interfaces.
    fn ambiguous_sibling(&mut self, pos: Pos, name: &str) -> bool {
        let holder = self
            .body
            .function
            .and_then(|x| self.program().decls[x].holder);
        let receiver = holder.and_then(|x| self.program().impls[x].receiver);
        let name = self.intern(name);
        let Some(receiver) = receiver else {
            return false;
        };
        let interfaces = self.providers(receiver, name);
        if interfaces.len() < 2 {
            return false;
        }
        let owner = self.name_of(receiver);
        let problem = Problem::AmbiguousMember {
            owner: self.text(owner).into(),
            interfaces,
            name,
            by: Qualifier::Nothing,
        };
        self.problem(pos, problem);
        true
    }

    /// The interface that the function `decl` is written for in this file, or
    /// is a default of. One that is imported is called by its name.
    fn interface_of(&self, decl: DeclId) -> Option<DeclId> {
        let program = &self.declared.program;
        let of = &program.decls[decl];
        let scope = program.module_scope(self.file());
        let own = scope.names.get(&of.name).filter(|x| !x.imported);
        own.filter(|x| x.target == Target::Decl(decl))?;
        match of.kind {
            DeclKind::Member => of.parent,
            _ => {
                let holder = &program.impls[of.holder?];
                holder
                    .interface
                    .filter(|_| holder.origin == ImplOrigin::Block)
            }
        }
    }

    /// Reports `speak(dog)`, for a function of `interface` that the file has
    /// in an impl.
    fn bare_dispatch(&mut self, pos: Pos, name: &str, interface: DeclId) {
        let (name, interface) = (self.intern(name), self.name_of(interface));
        self.misshapen(pos, Misshapen::BareDispatch { interface, name });
    }

    /// `decl` as a value, or as what is called.
    fn declaration(&mut self, pos: Pos, decl: DeclId, callee: bool) -> Reference {
        self.used(pos, Means::Decl(decl), None);
        let ty = match self.program().meaning(decl).clone() {
            Meaning::Function(x) => Some(x.ty),
            Meaning::Once(_) => self.once_type(decl),
            Meaning::Variant(x) if self.refuse_opaque_variant(pos, decl) => {
                // As a function it builds nothing yet, and its type still
                // says what the call it is given to gives.
                let is_function =
                    !callee && x.fields.is_empty() && self.func_of(Some(x.ty)).is_some();
                is_function.then_some(x.ty)
            }
            Meaning::Variant(x) => {
                let embedded = x.embedded.and_then(|x| self.named(x));
                if let Some((embedded, _)) = embedded.filter(|_| !callee) {
                    self.ruled_function(pos, decl, embedded);
                }
                match callee || self.holds(&x) {
                    true => Some(x.ty),
                    false => Some(self.instance(decl, x.ty)),
                }
            }
            Meaning::Member(x) => {
                let interface = self.program().decls[decl].parent;
                interface.and_then(|interface| self.member_signature(interface, &x))
            }
            Meaning::Type(_) => self.type_value((pos, None), decl, callee),
            Meaning::Unknown => None,
        };
        Reference {
            ty,
            decl: Some(decl),
            owner: None,
        }
    }

    /// An interface's function as it declares it.
    pub(super) fn member_signature(
        &mut self,
        interface: DeclId,
        member: &crate::program::Member,
    ) -> Ty {
        let of = self.program().type_decl(interface)?.clone();
        let Shape::Interface { self_param, .. } = of.shape else {
            return None;
        };
        let args = self.program().types.params_of(&of.params);
        let receiver = self.program().types.param(self_param);
        self.declared
            .member_type(interface, member, receiver, &args)
    }

    /// Whether a value of the variant `of` holds anything.
    fn holds(&mut self, of: &crate::program::Variant) -> bool {
        let nothing = of.embedded.is_some_and(|x| self.holds_nothing(x));
        of.data.is_some() && !nothing || !of.fields.is_empty()
    }

    /// `ty`, which speaks of the parameters of `variant`'s enum, with a hole
    /// for each.
    pub(super) fn instance(&mut self, variant: DeclId, ty: TypeId) -> TypeId {
        let owner = self.program().decls[variant].parent;
        let of = owner.and_then(|x| self.program().type_decl(x));
        let params = of.map(|x| x.params.clone()).unwrap_or_default();
        let holes: Vec<TypeId> = params.iter().map(|_| self.hole()).collect();
        self.program().types.substitute(ty, &params, &holes)
    }

    /// A type's name as an expression: the constructor of a `type`, or the
    /// one value of a type that holds nothing. `dotted` is the whole of a name
    /// written after its file's, whose last part is at `pos`.
    fn type_value(
        &mut self,
        (pos, dotted): (Pos, Option<&Node>),
        decl: DeclId,
        callee: bool,
    ) -> Ty {
        let of = self.program().type_decl(decl)?.clone();
        if self.known(Item::Unit) == Some(decl) {
            return Some(self.unit());
        }
        let named = self.declared.stands_for(decl);
        for item in [Item::True, Item::False] {
            if self.known(item) == Some(named) {
                return self.std(Item::Bool, &[]);
            }
        }
        if callee {
            if let Shape::Alias { target } = of.shape {
                return Some(target);
            }
            return Some(self.program().types.named(decl, &[]));
        }
        let holes: Vec<TypeId> = of.params.iter().map(|_| self.hole()).collect();
        let whole = self.program().types.named(decl, &holes);
        match of.shape {
            Shape::Distinct { inner: None, .. } => Some(whole),
            Shape::Distinct {
                inner: Some(inner), ..
            } => {
                if !self.refuse_opaque(pos, decl) {
                    self.ruled_function(dotted.map_or(pos, starts_at), decl, decl);
                }
                let inner = self.program().types.substitute(inner, &of.params, &holes);
                Some(self.program().types.func(&[inner], whole))
            }
            Shape::Subtype { .. } => {
                self.ruled_function(dotted.map_or(pos, starts_at), decl, decl);
                let base = self.program().subtype_base(whole);
                Some(self.program().types.func(&[base], whole))
            }
            _ => {
                let (at, name) = match dotted {
                    Some(whole) => {
                        let written = self.written(whole);
                        (Extent::from(whole), self.intern(&written))
                    }
                    None => (pos.into(), self.name_of(decl)),
                };
                let interface = matches!(of.shape, Shape::Interface { .. });
                let help = self.instead_of_type(decl, name);
                self.problem_helped(at, Problem::TypeAsValue { name, interface }, help, None);
                None
            }
        }
    }

    // What follows a `.`.

    /// The type `A.B` names. An import may bring `A.B` alone.
    fn dotted_type(&mut self, node: &'a Node) -> Option<Dotted<'a>> {
        let NodeKind::FieldAccess(x) = &node.kind else {
            return None;
        };
        let NodeKind::TypeIdent(base) = &x.object.kind else {
            return None;
        };
        let member = &*x.field.kind.name;
        let whole = match self.find(&base.name) {
            Some(Found::Decl(base)) => Some((&*x.object, base)),
            _ => None,
        };
        let found = match self.find(&format!("{}.{member}", base.name)) {
            Some(Found::Decl(found)) => Some(found),
            _ => {
                let name = self.program().names.find(member)?;
                let members = &self.program().members;
                members.get(&(whole?.1, name)).copied()
            }
        };
        let found = found.filter(|&x| self.is_type(x))?;
        Some(Dotted {
            whole,
            pos: x.field.head.pos,
            decl: found,
        })
    }

    fn owner(&mut self, node: &'a Node) -> Owner {
        if let Some(found) = self.dotted_type(node) {
            if let Some((object, base)) = found.whole {
                self.type_owner(object, object.head.pos, base);
            }
            return self.type_owner(node, found.pos, found.decl);
        }
        let pos = node.head.pos;
        match &node.kind {
            NodeKind::Ident(x) => match self.find(&x.name) {
                Some(found) if self.body.old.is_some() && is_old(node) => {
                    self.two_olds(pos, found);
                    return match found {
                        Found::Module(file) => Owner::Module(file),
                        _ => Owner::Value(None),
                    };
                }
                Some(Found::Module(file)) => {
                    self.used(pos, Means::Module(file), None);
                    return Owner::Module(file);
                }
                Some(Found::Directory(spelled)) => {
                    self.directory(pos, (&x.name, spelled), false);
                    return Owner::Value(None);
                }
                Some(Found::Unresolved) => return Owner::Value(None),
                _ => {}
            },
            NodeKind::TypeIdent(x) => {
                let name = self.intern(&x.name);
                if let Some(param) = self.type_param(name) {
                    let before = self.program().diagnostics.len();
                    let ty = self.reference(node, true).ty;
                    self.record(node, ty);
                    return match self.program().diagnostics.len() == before {
                        true => Owner::Param(param),
                        false => Owner::Value(None),
                    };
                }
                if let Some(Found::Decl(decl)) = self.find(&x.name) {
                    if self.is_type(decl) {
                        // An import that found nothing hides an interface of
                        // the language's, but `Iter`.
                        let program = self.program();
                        let hides = program.decls[decl].kind == DeclKind::Interface
                            && !program.known.is(decl, Item::Iter);
                        if hides && self.imported_nothing(&x.name) {
                            return Owner::Value(None);
                        }
                        return self.type_owner(node, pos, decl);
                    }
                }
                // A constructor has no fields, whatever its type is made with.
                let found = self.reference(node, false);
                let ty = match found.ty.map(|x| self.kind(x)) {
                    Some(TypeKind::Func(_)) => found.ty,
                    _ => self.instantiated(node, found),
                };
                self.record(node, ty);
                return Owner::Value(ty);
            }
            NodeKind::FieldAccess(x) => {
                if let Owner::Module(file) = self.module_owner(&x.object) {
                    let found = self.in_module(file, &x.field.kind.name);
                    if let Some(Target::Decl(decl)) = found {
                        if self.is_type(decl) {
                            self.owner(&x.object);
                            return self.type_owner(node, x.field.head.pos, decl);
                        }
                    }
                }
            }
            NodeKind::FilePath(x) => {
                if let Some(file) = self.path_file(x) {
                    for segment in &x.segments {
                        self.used(segment.pos, Means::Module(file), None);
                    }
                    return Owner::Module(file);
                }
                self.unreached(x, "");
            }
            _ => {}
        }
        Owner::Value(self.expr(node))
    }

    /// The module `node` names, without noting it.
    fn module_owner(&mut self, node: &'a Node) -> Owner {
        match &node.kind {
            NodeKind::Ident(x) => match self.find(&x.name) {
                Some(Found::Module(file)) => Owner::Module(file),
                _ => Owner::Value(None),
            },
            NodeKind::FilePath(x) => match self.path_file(x) {
                Some(file) => Owner::Module(file),
                None => Owner::Value(None),
            },
            _ => Owner::Value(None),
        }
    }

    fn path_of(&self, node: &Node) -> Option<FileId> {
        match &node.kind {
            NodeKind::FilePath(x) => self.path_file(x),
            _ => None,
        }
    }

    /// The file a path written in an expression names.
    fn path_file(&self, x: &FilePath) -> Option<FileId> {
        if self.holder(&x.segments.first()?.name).is_some() {
            return None;
        }
        match self.find(&spelled_path(x)) {
            Some(Found::Module(file)) => Some(file),
            _ => None,
        }
    }

    /// Reports `name`, which an import of the directory `spelled` binds,
    /// where only a value or a file has a meaning.
    fn directory(&mut self, pos: Pos, (name, spelled): (&str, Name), value: bool) {
        let what = Unreached::Directory {
            path: name.into(),
            value,
        };
        let spelled: Vec<&str> = self.text(spelled).split("::").collect();
        let program = &self.declared.program;
        let listing = program.listing(self.declared.sources, self.file(), &spelled);
        let file = listing.files.first().map_or("file", |x| &**x);
        let help = format!("{name}::{file}");
        let help = match value {
            true => format!("name a member of a file in it, as in `{help}.name`"),
            false => format!("reach a file in it with `::`, as in `{help}.name`"),
        };
        self.problem_helped(pos, Problem::Unreached(what), [help], None);
    }

    /// Reports a path that names no file.
    pub(super) fn unreached(&mut self, x: &FilePath, member: &str) {
        if let Some(first) = x.segments.first() {
            let env = self.type_env();
            let path = spelled_path(x);
            let held = self.holder(&first.name);
            self.declared
                .unreached(&env, first.pos, (&path, member), held);
        }
    }

    fn type_owner(&mut self, node: &'a Node, pos: Pos, decl: DeclId) -> Owner {
        self.used(pos, Means::Decl(decl), None);
        let ty = self.type_value((pos, None), decl, true);
        self.record(node, ty);
        match self.program().type_decl(decl).map(|x| x.shape.clone()) {
            Some(Shape::Alias { target }) => match self.named(target) {
                Some((decl, _)) => Owner::Type(decl),
                None => Owner::Type(decl),
            },
            _ => Owner::Type(decl),
        }
    }

    fn in_module(&mut self, file: FileId, name: &str) -> Option<Target> {
        let name = self.program().names.find(name)?;
        let scope = self.program().module_scope(file);
        scope.names.get(&name).map(|x| x.target)
    }

    /// The type of the field of the running application that `object.text`
    /// reads.
    pub(super) fn app_field(&mut self, object: &Node, text: &str) -> Ty {
        let found = match &object.kind {
            NodeKind::TypeIdent(owner) => self.find(&owner.name)?,
            _ => self.named_value(object)?,
        };
        let Found::Decl(decl) = found else {
            return None;
        };
        if !self.program().apps.contains(&decl) {
            return None;
        }
        let whole = self.program().types.named(decl, &[]);
        let fields = self.fields_of(whole).unwrap_or_default();
        let field = fields.iter().find(|x| *self.text(x.name) == *text);
        field.map(|x| x.ty)
    }

    /// The name `field` after `object`, which `at` is.
    pub(super) fn field_access(
        &mut self,
        at: NodeId,
        whole: Option<&'a Node>,
        (object, field): (&'a Node, &'a Syntax<Ident>),
        callee: bool,
    ) -> Reference {
        if let NodeKind::SelfExpr(_) = &object.kind {
            self.misshapen(object.head.pos, Misshapen::SelfAsQualifier);
            return Reference::default();
        }
        if let (NodeKind::FilePath(x), None) = (&object.kind, self.path_of(object)) {
            self.unreached(x, &field.kind.name);
        }
        let owner = self.owner(object);
        let pos = field.head.pos;
        let text = &*field.kind.name;
        let mut found = match owner {
            Owner::Module(home) => match self.in_module(home, text) {
                Some(Target::Decl(decl)) if self.is_type(decl) => {
                    self.used(pos, Means::Decl(decl), None);
                    Reference {
                        ty: self.type_value((pos, whole), decl, callee),
                        decl: Some(decl),
                        owner: None,
                    }
                }
                Some(Target::Decl(decl)) => self.declaration(pos, decl, callee),
                // A file's scope names the files it imports, and itself. They
                // are no members of it.
                _ => {
                    let name = self.intern(text);
                    let file = match &object.kind {
                        NodeKind::Ident(x) => x.name.clone(),
                        _ => self.written(object),
                    };
                    let help = self.no_file_member_help(home, text);
                    self.problem_helped(pos, Problem::NoFileMember { file, name }, help, None);
                    Reference::default()
                }
            },
            Owner::Type(decl) => self.type_member((at, pos), object, decl, text, callee),
            Owner::Param(param) => self.param_member(pos, param, text),
            Owner::Value(ty) => {
                let ty = ty.and_then(|of| match whole.filter(|_| self.is_var(of)) {
                    Some(node) => {
                        let gives = self.hole();
                        let member = Member {
                            node,
                            object,
                            field,
                            of,
                            gives,
                        };
                        self.body.waits.set(at, Wait::Member(member));
                        Some(gives)
                    }
                    None => self.value_member((at, pos), object, of, text),
                });
                Reference {
                    ty,
                    ..Reference::default()
                }
            }
        };
        found.owner = Some(owner);
        found
    }

    fn type_member(
        &mut self,
        (at, pos): (NodeId, Pos),
        object: &'a Node,
        decl: DeclId,
        text: &str,
        callee: bool,
    ) -> Reference {
        let name = self.intern(text);
        let member = self.program().members.get(&(decl, name)).copied();
        if self.through_alias(pos, object, decl, (name, member)) {
            return Reference::default();
        }
        // A type `Day.Hours` stands behind a function of `Day` called so.
        let member = match member.filter(|&x| !self.is_type(x)) {
            Some(member) => Some(member),
            None => self.type_function(decl, name).or(member),
        };
        let hidden = member.filter(|&x| self.is_hidden(x));
        let member = member.filter(|_| hidden.is_none());
        let providers = self.providers(decl, name);
        let debug = self.debug_member(name).filter(|_| providers.len() < 2);
        let member = member.filter(|&x| providers.len() < 2 || self.is_own(x));
        if let Some(member) = member.or(debug) {
            let origin = self.program().decls[member].holder;
            let origin = origin.map(|x| self.program().impls[x].origin);
            let provided = [ImplOrigin::OwnOptionFrom, ImplOrigin::OptionFrom].map(Some);
            if provided.contains(&origin) && self.refuse_opaque_by(pos, decl, Some(name)) {
                return Reference::default();
            }
            let mut found = self.declaration(pos, member, callee);
            if !callee {
                if found.ty.is_some() && self.refuse_variant_value(pos, member) {
                    return Reference::default();
                }
                found.ty = self.for_receiver(member, decl).or(found.ty);
            }
            return found;
        }
        // `App.logger` reads a field of the running app.
        let whole = self.program().types.named(decl, &[]);
        let fields = self.fields_of(whole).unwrap_or_default();
        if let Some(&field) = fields.iter().find(|x| x.name == name) {
            if !self.program().apps.contains(&decl) {
                let app = self.written(object);
                self.problem(pos, Problem::NoApp { app, field: name });
                return Reference::default();
            }
            self.used_field(pos, field);
            let step = AppRead {
                app: decl,
                field: field.name,
                ty: field.ty,
            };
            self.note(at, Step::AppRead(step));
            return Reference {
                ty: Some(field.ty),
                ..Reference::default()
            };
        }
        let owner = self.written(object);
        if providers.len() > 1 {
            let problem = Problem::AmbiguousMember {
                owner,
                interfaces: providers,
                name,
                by: Qualifier::Type,
            };
            self.problem(pos, problem);
        } else if let Some(unseen) = hidden.and_then(|x| self.unseen(x, &owner)) {
            self.problem(pos, Problem::Unseen(Box::new(unseen)));
        } else if !self.imported_nothing(&owner) {
            let (help, fix) = self.no_member_help(pos, decl, &owner, text);
            self.problem_helped(pos, Problem::NoTypeMember { owner, name }, help, fix);
        }
        Reference::default()
    }

    /// Whether `member` is a type's own function that this file does not see.
    fn is_hidden(&self, member: DeclId) -> bool {
        let program = &self.declared.program;
        let of = &program.decls[member];
        let own = of
            .holder
            .is_some_and(|x| program.impls[x].interface.is_none());
        own && !program.sees(self.declared.sources, self.file(), of.visibility, of.file)
    }

    /// The error for `owner.member`, which this file does not see. A type of
    /// std has no such member instead.
    fn unseen(&mut self, member: DeclId, owner: &str) -> Option<Unseen> {
        let sources = self.declared.sources;
        let of = &self.program().decls[member];
        let (file, name) = (of.file, of.name);
        let private = of.visibility == Visibility::Private;
        if &*sources[file].package == "std" {
            return None;
        }
        let whole = format!("{owner}.{}", self.text(name));
        Some(Unseen::Name {
            name: self.intern(&whole),
            private,
            home: home_of(sources, file, private),
            fetched: is_fetched(sources, file),
        })
    }

    /// The interfaces that give the type `decl` a function `name`, in the
    /// order of their names.
    pub(super) fn providers(&mut self, decl: DeclId, name: Name) -> Vec<DeclId> {
        let mut out: Vec<DeclId> = Vec::new();
        for of in self.provided(decl, name).filter_map(|x| x.interface) {
            if !out.contains(&of) {
                out.push(of);
            }
        }
        if !out.is_empty() && self.debug_member(name).is_some() {
            let debug = self.known(Item::Debug).filter(|x| !out.contains(x));
            out.extend(debug);
        }
        let program = &self.declared.program;
        let shown = |x: &DeclId| {
            let of = &program.decls[*x];
            let file = &program.files[of.file].module;
            (program.text(of.name).to_string(), file.to_string())
        };
        out.sort_by_cached_key(shown);
        out
    }

    /// Whether `decl` is a type's own, and no interface's.
    fn is_own(&mut self, decl: DeclId) -> bool {
        let of = &self.program().decls[decl];
        let (kind, holder) = (of.kind, of.holder);
        let holder = holder.and_then(|x| self.program().impls[x].interface);
        kind != DeclKind::Member && holder.is_none()
    }

    /// Reports `P.get`, for an alias `P` of `decl`, whose variants alone are
    /// reached through it.
    fn through_alias(
        &mut self,
        pos: Pos,
        object: &'a Node,
        decl: DeclId,
        (name, member): (Name, Option<DeclId>),
    ) -> bool {
        let variant = member.is_some_and(|x| self.program().decls[x].kind == DeclKind::Variant);
        let alias = match &object.kind {
            NodeKind::TypeIdent(x) => match self.find(&x.name) {
                Some(Found::Decl(alias)) => Some(alias),
                _ => None,
            },
            NodeKind::FieldAccess(x) => match self.module_owner(&x.object) {
                Owner::Module(file) => match self.in_module(file, &x.field.kind.name) {
                    Some(Target::Decl(alias)) => Some(alias),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        let of = alias.and_then(|x| self.program().type_decl(x));
        let Some(&Shape::Alias { target }) = of.map(|x| &x.shape) else {
            return false;
        };
        if variant || self.program().interfaces_of(target).is_some() {
            return false;
        }
        let written = self.written(object);
        let owner = self.name_of(decl);
        let owner = self.text(owner);
        let owner = match written.rsplit_once('.') {
            Some((file, _)) => format!("{file}.{owner}"),
            None => owner.to_string(),
        };
        let what = Misshapen::ThroughAlias {
            written,
            target,
            owner: owner.into(),
            name,
        };
        self.misshapen(pos, what);
        true
    }

    /// The function `name` of `Debug`, which every type has.
    fn debug_member(&mut self, name: Name) -> Option<DeclId> {
        let debug = self.known(Item::Debug)?;
        self.program().members.get(&(debug, name)).copied()
    }

    /// The type of `member`, an interface's function, as the type `decl` has
    /// it.
    fn for_receiver(&mut self, member: DeclId, decl: DeclId) -> Ty {
        let Meaning::Member(of) = self.program().meaning(member).clone() else {
            return None;
        };
        let interface = self.program().decls[member].parent.filter(|&x| x != decl)?;
        let count = |c: &mut Self, x| c.program().type_decl(x).map(|x| x.params.len());
        if count(self, interface)? > 0 {
            return None;
        }
        let args: Vec<TypeId> = (0..count(self, decl)?).map(|_| self.hole()).collect();
        let receiver = self.program().types.named(decl, &args);
        self.declared.member_type(interface, &of, receiver, &[])
    }

    /// `T.parse`, by the interfaces `T` implements.
    fn param_member(&mut self, pos: Pos, param: ParamId, text: &str) -> Reference {
        let name = self.intern(text);
        let bounds = self.program().types.params[param].bounds.clone();
        let mut names = Vec::new();
        let mut declare: Vec<DeclId> = Vec::new();
        for bound in &bounds {
            let interface = self.program().as_interface(*bound).map(|x| x.0);
            let has = |x: &DeclId| self.declared.program.members.contains_key(&(*x, name));
            declare.extend(interface.filter(|x| has(x) && !declare.contains(x)));
        }
        if declare.len() > 1 {
            let name_of = self.program().types.params[param].name;
            let owner = self.text(name_of).into();
            let problem = Problem::AmbiguousMember {
                owner,
                interfaces: declare,
                name,
                by: Qualifier::Param,
            };
            self.problem(pos, problem);
            return Reference::default();
        }
        for bound in bounds {
            let Some((interface, args)) = self.program().as_interface(bound) else {
                continue;
            };
            names.push(self.name_of(interface));
            let member = self.program().members.get(&(interface, name)).copied();
            let Some(member) = member else {
                continue;
            };
            let Meaning::Member(of) = self.program().meaning(member).clone() else {
                continue;
            };
            self.used(pos, Means::Decl(member), None);
            let receiver = self.program().types.param(param);
            return Reference {
                ty: self.declared.member_type(interface, &of, receiver, &args),
                decl: Some(member),
                owner: None,
            };
        }
        let param = self.program().types.params[param].name;
        let problem = Problem::NoBoundMember {
            param,
            bounds: names,
            name,
        };
        self.problem(pos, problem);
        Reference::default()
    }

    /// A field of a value, whose type `ty` is known.
    pub(super) fn value_member(
        &mut self,
        (at, pos): (NodeId, Pos),
        object: &'a Node,
        ty: TypeId,
        text: &str,
    ) -> Ty {
        let name = self.intern(text);
        let base = self.base(ty);
        let mut shape = base;
        if let Some(inner) = self.inner_of(base) {
            shape = self.base(inner);
        }
        if let Some((decl, _)) = self.named(base) {
            let is_struct = matches!(self.shape_of(base), Some(Shape::Struct { .. }));
            let is_item =
                matches!(self.kind(shape), TypeKind::Tuple(_)) && ORDINALS.contains(&text);
            if let Some((whole, home)) = self.opaque_outside(decl).filter(|_| is_struct || is_item)
            {
                let what = Misshapen::OpaqueField {
                    name,
                    item: is_item,
                    whole,
                    home,
                };
                self.misshapen(pos, what);
                return None;
            }
        }
        if let TypeKind::Tuple(items) = self.kind(shape).clone() {
            let index = ORDINALS.iter().position(|&x| x == text);
            if let Some(past) = index.filter(|&x| x >= items.len()) {
                let last = ORDINALS[..past].get(items.len().wrapping_sub(1));
                let what = Misshapen::PastTheLast {
                    name,
                    of: shape,
                    count: items.len(),
                    last: last.copied().unwrap_or_default(),
                };
                self.misshapen(pos, what);
                return None;
            }
            if let Some((index, &item)) = index.and_then(|x| Some((x, items.get(x)?))) {
                self.note(at, Step::Item(index));
                let file = self.file();
                self.used(pos, Means::Field { file, name, pos }, Some(item));
                return Some(item);
            }
        }
        let field = match self.shape_of(base) {
            Some(Shape::Enum { variants }) => match self.shared_field(pos, base, &variants, name) {
                Ok(field) => field,
                Err(()) => return None,
            },
            _ => {
                let fields = self.fields_of(base).unwrap_or_default();
                fields.into_iter().find(|x| x.name == name)
            }
        };
        if let Some(field) = field {
            self.used_field(pos, field);
            return Some(field.ty);
        }
        if !self.is_refused(base) {
            let ty = self.resolved(base);
            let is_record = matches!(self.kind(ty), TypeKind::Record(_));
            let is_struct = matches!(self.shape_of(ty), Some(Shape::Struct { .. }));
            let shadowed = self.shadowed_file_help(object, text);
            let (help, fix) = match *self.kind(ty) {
                _ if shadowed.is_some() => (shadowed.into_iter().collect(), None),
                TypeKind::Param(param) => (vec![self.param_field_help(param, object, text)], None),
                _ => {
                    let fields = match is_record || is_struct {
                        true => self.fields_of(base).unwrap_or_default(),
                        false => Vec::new(),
                    };
                    self.no_field_help((at, pos), object, ty, text, &fields)
                }
            };
            // A record's has one only when a `try` is the fix.
            let code = is_struct || is_record && fix.is_some();
            self.problem_helped(pos, Problem::NoField { ty, name, code }, help, fix);
        }
        None
    }

    /// The field `name` of the variants of an enum, when each has it and of
    /// one type. None when no variant has one, and `Err` when the field was
    /// refused.
    fn shared_field(
        &mut self,
        pos: Pos,
        whole: TypeId,
        variants: &[DeclId],
        name: Name,
    ) -> Result<Option<FieldType>, ()> {
        let mut found: Option<(DeclId, FieldType)> = None;
        let mut lacking = Vec::new();
        for &variant in variants {
            let field = self.variant_field(variant, whole, name);
            let Some(field) = field else {
                lacking.push(self.name_of(variant));
                continue;
            };
            let Some((first, of)) = found else {
                found = Some((variant, field));
                continue;
            };
            let (left, right) = (self.resolved(of.ty), self.resolved(field.ty));
            if left != right {
                let owner = self.named(whole).ok_or(())?.0;
                let problem = Problem::UnlikeFields {
                    name,
                    owner: self.name_of(owner),
                    left: (left, self.name_of(first)),
                    right: (right, self.name_of(variant)),
                };
                self.problem(pos, problem);
                return Err(());
            }
        }
        if let (Some(_), false) = (found, lacking.is_empty()) {
            let owner = self.named(whole).ok_or(())?.0;
            let owner = self.name_of(owner);
            let problem = Problem::NotEveryVariant {
                name,
                owner,
                lacking,
            };
            self.problem(pos, problem);
            return Err(());
        }
        Ok(found.map(|x| x.1))
    }

    /// The field `name` of what `variant` holds.
    fn variant_field(&mut self, variant: DeclId, whole: TypeId, name: Name) -> Option<FieldType> {
        let of = self.variant(variant)?;
        let fields = match of.embedded.or(of.data) {
            Some(held) => {
                let held = self.for_type(held, whole);
                self.fields_of(held)?
            }
            None => self.declared_fields(variant, &of.fields, whole),
        };
        fields.into_iter().find(|x| x.name == name)
    }

    // `.Variant`.

    /// Reports `.Name` in a place that asks for `want`, which is no enum.
    pub(super) fn no_enum(&mut self, pos: Pos, name: Name, want: Ty) {
        let place = match want {
            None => Asked::Nothing,
            Some(ty) => {
                let ty = self.resolved(ty);
                let param = matches!(self.kind(ty), TypeKind::Param(_));
                match (
                    self.is_refused(ty),
                    self.unsolved(Some(ty)) || param && self.foreign(ty),
                ) {
                    (true, _) => Asked::Nothing,
                    (_, true) => Asked::Open,
                    _ => Asked::Type(ty),
                }
            }
        };
        // A function to an enum takes the constructor by its whole name.
        let owner = match place {
            Asked::Type(ty) => self.func_of(Some(ty)).and_then(|x| {
                let ret = self.base(x.ret);
                let (decl, _) = self.named(ret)?;
                let variant = self.program().members.get(&(decl, name)).copied()?;
                self.variant(variant).map(|_| self.name_of(decl))
            }),
            _ => None,
        };
        let help = match (&place, owner) {
            (Asked::Open, _) => Some(self.with_its_enum(name)),
            (_, Some(owner)) => Some(format!(
                "a constructor as a function value is written qualified, `{}.{}`",
                self.text(owner),
                self.text(name)
            )),
            _ => None,
        };
        self.problem_helped(pos, Problem::VariantWithoutEnum { name, place }, help, None);
    }

    /// Reports that the enum `whole` has no variant called `text`.
    pub(super) fn lacks_variant(&mut self, pos: Pos, whole: TypeId, text: &str) {
        if let Some((decl, _)) = self.named(whole) {
            let (owner, name) = (self.name_of(decl), self.intern(text));
            let help = self.closest_variant(decl, text);
            self.problem_helped(pos, Problem::NoVariant { owner, name }, help, None);
        }
    }

    /// `.Name`, whose enum is what its place asks for.
    pub(super) fn dot_variant(&mut self, pos: Pos, text: &str, callee: bool) -> Ty {
        let name = self.intern(text);
        let whole = self.body.expected.map(|x| self.base(x));
        let whole = whole.filter(|&x| matches!(self.shape_of(x), Some(Shape::Enum { .. })));
        let Some(whole) = whole else {
            self.no_enum(pos, name, self.body.expected);
            return None;
        };
        let Some(variant) = self.variant_named(whole, text) else {
            self.lacks_variant(pos, whole, text);
            return None;
        };
        self.used(pos.right(1), Means::Decl(variant), None);
        if self.refuse_opaque_variant(pos, variant)
            || !callee && self.refuse_variant_value(pos, variant)
        {
            return None;
        }
        match self.payload_of(variant, whole) {
            Some(payload) => Some(self.program().types.func(&[payload], whole)),
            None => Some(whole),
        }
    }

    // A function as a value.

    /// The type of `node` as a value, which `found` says. Reports a generic
    /// function, which has none by itself.
    pub(super) fn instantiated(&mut self, node: &'a Node, found: Reference) -> Ty {
        let (ty, decl) = (found.ty?, found.decl);
        let Some(decl) = decl.filter(|_| matches!(self.kind(ty), TypeKind::Func(_))) else {
            return Some(ty);
        };
        self.refers(node, found, None);
        let of = self.type_params_of(decl, found.owner);
        let mut open: Vec<ParamId> = Vec::new();
        let own: Vec<ParamId> = self.body.env.params.iter().map(|x| x.1).collect();
        self.declared.program.types.walk(ty, &mut |kind| {
            if let &TypeKind::Param(x) = kind {
                if of.contains(&x) && !own.contains(&x) && !open.contains(&x) {
                    open.push(x);
                }
            }
        });
        if open.is_empty() {
            return Some(ty);
        }
        self.uninstantiated(node, decl, &open);
        None
    }

    /// Reports the generic function `decl`, named at `node` as a value, whose
    /// parameters `open` nothing says.
    fn uninstantiated(&mut self, node: &'a Node, decl: DeclId, open: &[ParamId]) {
        let member = self.program().decls[decl].kind;
        let of_owner = match &node.kind {
            NodeKind::FieldAccess(x) => match (&x.object.kind, member) {
                (_, DeclKind::Function) => None,
                (NodeKind::TypeIdent(owner), _) => Some(owner.name.clone()),
                (NodeKind::FieldAccess(_), _) => Some(self.written(&x.object)),
                _ => None,
            },
            _ => None,
        };
        let last = self.text(self.name_of(decl));
        let name = match of_owner {
            Some(owner) => format!("{owner}.{last}").into(),
            None => last.into(),
        };
        let params = open.iter().map(|&x| self.program().types.params[x].name);
        let params = params.collect();
        self.problem(node.head.pos, Problem::Uninstantiated { name, params });
    }

    /// Checks a name where a `want` is asked for: a generic function becomes
    /// the instance that is one.
    pub(super) fn reference_as(&mut self, node: &'a Node, want: TypeId) -> Ty {
        let found = self.reference(node, false);
        let ty = found.ty?;
        let TypeKind::Func(have) = self.kind(ty).clone() else {
            return Some(ty);
        };
        let Some(decl) = found.decl else {
            return Some(ty);
        };
        let TypeKind::Func(asked) = self.kind(want).clone() else {
            return self.instantiated(node, found);
        };
        let params = self.type_params_of(decl, found.owner);
        let have = self.shorter(decl, have, asked.params.len());
        let wheres = have.wheres.clone();
        let ty = self.program().types.intern(TypeKind::Func(have));
        if params.is_empty() {
            self.refers(node, found, Some((None, asked.params.len())));
            return Some(ty);
        }
        let mut open = Vec::new();
        let want = self.opened(want, &mut open);
        let mut opening = self.opening(&params);
        let generic = ty;
        let ty = self.open_type(&opening, ty);
        let fits = self.attempt(Mode::Assign, want, ty);
        if let (TypeKind::Func(takes), TypeKind::Func(given)) =
            (self.kind(ty).clone(), self.kind(want).clone())
        {
            // One that does not fit is shown at what its parameters take.
            if !fits && takes.params.len() == given.params.len() {
                for (&takes, &given) in takes.params.iter().zip(&given.params) {
                    self.attempt(Mode::Assign, takes, given);
                }
            }
            let given = given.params.iter().map(|&x| self.resolved(x));
            opening.met = takes.params.iter().copied().zip(given).collect();
        }
        let member = &self.program().decls[decl];
        let interface = member.parent.filter(|_| member.kind == DeclKind::Member);
        let of = interface.and_then(|x| self.program().type_decl(x));
        // The impl that the use reaches says what an interface's are.
        let said = of.map_or(Vec::new(), |x| x.params.clone());
        self.past_makers(&mut opening, interface, &wheres);
        self.solve_bounds(&opening, &wheres);
        self.refers(node, found, Some((Some(&opening), asked.params.len())));
        let vars = opening.params.iter().zip(&opening.vars);
        let vars: Vec<(ParamId, TypeId)> = vars.map(|(&x, &var)| (x, var)).collect();
        let unsolved = vars.into_iter().filter(|x| !said.contains(&x.0));
        let unsolved = unsolved.filter(|&(param, var)| {
            self.program().types.mentions(generic, param) && self.unsolved(Some(var))
        });
        let unsolved: Vec<ParamId> = unsolved.map(|x| x.0).collect();
        if !unsolved.is_empty() {
            if !fits {
                return Some(generic);
            }
            self.uninstantiated(node, decl, &unsolved);
            return None;
        }
        let ty = self.close(&opening, ty);
        if let (true, TypeKind::Func(x)) = (self.is_check(decl), self.kind(ty).clone()) {
            let subject = x.params.first().copied();
            let before = self.program().diagnostics.len();
            self.assertable(node, "testing.check", subject);
            for x in &mut self.program().diagnostics[before..] {
                x.help.push(
                    "pass a function that checks a Bool, as in `fn n -> testing.check(n > 0)`"
                        .into(),
                );
            }
        }
        Some(ty)
    }

    /// Notes the function that `node` names as a value. Its place gives it
    /// what `opening` solved, and calls it with a number of arguments.
    fn refers(&mut self, node: &Node, found: Reference, place: Option<(Option<&Opening>, usize)>) {
        // As a value, a function that a type has from several impls of one
        // interface is the first one's.
        let shared = |c: &mut Self, x| c.shared_member(x, found.owner).is_some();
        let owner = match found.decl {
            Some(decl) if shared(self, decl) => None,
            _ => found.owner,
        };
        let callee = found.decl.and_then(|x| self.callee_of(x, owner));
        let Some(callee) = callee.filter(|x| x.decl.is_some()) else {
            return;
        };
        let all = callee.ty.params.len();
        let given = place.map_or(all, |x| x.1.min(all));
        let written = callee.decl.and_then(|x| self.written_params(x));
        let default = |x: usize| written.and_then(|w| w.get(x)?.default.as_ref()).is_some();
        let given = match (given..all).all(default) {
            true => given,
            false => all,
        };
        let mut through = callee.through;
        let mut instance: Vec<_> = callee
            .params
            .iter()
            .map(|&x| (x, self.program().types.param(x)))
            .collect();
        if let Some(opening) = place.and_then(|x| x.0) {
            for (_, ty) in &mut instance {
                *ty = self.open_type(opening, *ty);
            }
            if let Some(through) = &mut through {
                through.types(&mut |ty| self.open_type(opening, ty));
                if let Some((_, Some(whole))) = callee.interface {
                    self.attempt(Mode::Same, through.receiver, whole);
                }
                let receiver = self.resolved(through.receiver);
                if !self.open(receiver) {
                    // The one impl for the receiver that fits says what the
                    // interface's arguments are, where the place does not.
                    let (interface, args) = (through.interface, &through.args);
                    let asked = self.program().types.named(interface, args);
                    if self.attempt(Mode::Assign, asked, receiver) {
                        if let Some(name) = callee.decl.map(|x| self.name_of(x)) {
                            let used = self.function_name(interface, name);
                            let used = (used, Why::ByResult);
                            self.leaves_open(node.head.id, receiver, interface, args, used);
                        }
                    }
                }
            }
        } else if let Some((interface, Some(whole))) = callee.interface {
            // `Square.describe` is the interface's function for a `Square`.
            let of = self.program().type_decl(interface).map(|x| &x.shape);
            if let Some(&Shape::Interface { self_param, .. }) = of {
                let types = &mut self.program().types;
                let mut its = |ty| types.substitute(ty, &[self_param], &[whole]);
                instance.iter_mut().for_each(|x| x.1 = its(x.1));
                if let Some(through) = &mut through {
                    through.types(&mut its);
                }
            }
        }
        let slots = (0..all).map(|x| match x < given {
            true => Fill::Argument(x),
            false => Fill::Default(callee.decl),
        });
        let call = Call {
            decl: callee.decl,
            copies: None,
            instance,
            through,
            slots: slots.collect(),
            never_returns: false,
            unawaited: false,
        };
        self.note(node.head.id, Step::Reference(call));
    }

    /// `have` without the parameters after `most`, when each has a default.
    fn shorter(&mut self, decl: DeclId, mut have: FuncType, most: usize) -> FuncType {
        let all = have.params.len();
        if most < all && all - most <= have.defaults as usize && self.trailing_defaults(decl, most)
        {
            have.params = have.params[..most].into();
            have.defaults = 0;
        }
        have
    }

    fn trailing_defaults(&self, decl: DeclId, from: usize) -> bool {
        let params = self.written_params(decl);
        params.is_some_and(|x| x[from.min(x.len())..].iter().all(|x| x.default.is_some()))
    }

    /// The parameters of a function as written. A function that no text
    /// writes has the interface's.
    pub(super) fn written_params(&self, decl: DeclId) -> Option<&'a [nomi_syntax::ast::Param]> {
        let written = self.declared.written_params(decl);
        written.or_else(|| {
            self.declared
                .written_params(self.declared.program.answered_by(decl)?)
        })
    }

    /// The type parameters a use of `decl` works out.
    pub(super) fn type_params_of(&mut self, decl: DeclId, owner: Option<Owner>) -> Vec<ParamId> {
        let of = self.program().decls[decl].clone();
        match self.program().meaning(decl).clone() {
            Meaning::Function(x) => x.params,
            Meaning::Member(x) => {
                if let Some(Owner::Param(_)) = owner {
                    return x.type_params;
                }
                let interface = of.parent.and_then(|x| self.program().type_decl(x));
                let Some(interface) = interface.cloned() else {
                    return x.type_params;
                };
                let mut params = interface.params;
                if let Shape::Interface { self_param, .. } = interface.shape {
                    params.push(self_param);
                }
                params.extend(x.type_params);
                params
            }
            Meaning::Variant(_) => {
                let owner = of.parent.and_then(|x| self.program().type_decl(x));
                owner.map(|x| x.params.clone()).unwrap_or_default()
            }
            Meaning::Type(x) => x.params,
            _ => Vec::new(),
        }
    }
}

fn spelled_path(x: &FilePath) -> String {
    let path: Vec<&str> = x.segments.iter().map(|x| &*x.name).collect();
    path.join("::")
}

/// What to write for a read that a `?` was written after, which starts at
/// `start` and ends with the `?` at `end`: a `try` of it.
pub(super) fn tried(read: &str, start: Pos, end: Pos) -> (String, Fix) {
    let help = format!("to pass up `{read}`'s failure, write `try {read}`");
    let mark = Pos {
        col: end.col - 1,
        ..end
    };
    let edits = vec![
        Edit::new(start, start, "try ".into()),
        Edit::new(mark, end, String::new()),
    ];
    (help, Fix::new(format!("Write `try {read}`"), edits))
}
