//! What the checker knows of a program: one table for each kind of thing,
//! filled a stage at a time.

use std::collections::BTreeMap;

use nomi_syntax::ast::{NodeId, VariantKind, Visibility};
use nomi_syntax::token::Pos;

use crate::arena::{Arena, DeclId, FileId, Id, ImplId, LocalId, ParamId, ScopeId, TypeId};
use crate::aside::Aside;
use crate::body::Kept;
use crate::declare::Rest;
use crate::diagnostic::{Diagnostic, Fix, Problem};
use crate::elaborate::Elaboration;
use crate::known::{Item, Known};
use crate::made::{Given, Made, Tried};
use crate::names::{Name, Names};
use crate::rules::resources::Closing;
use crate::source::Extent;
use crate::source::Sources;
use crate::table::{HashMap, HashSet};
use crate::types::Types;
use crate::variance::Variance;

#[derive(Clone, Default)]
pub struct Program {
    /// How much of the tables below was there before the stages started.
    pub(crate) before: Before,
    /// The files of std that the program does not reach, when it has only those
    /// that it does. The tables have nothing of them.
    pub(crate) absent: HashSet<FileId>,
    /// Those that it does not reach and has all the same, so that a message can
    /// name one. What it reaches has no type and no impl of them.
    pub(crate) beyond: HashSet<FileId>,
    pub names: Names,

    // The scope stage.
    pub decls: Arena<DeclId, Decl>,
    /// The declaration each node is.
    pub(crate) by_node: HashMap<(FileId, NodeId), DeclId>,
    /// A declaration by the member name of what declares it: a variant of an
    /// enum, a member of an interface, a public function in a type's body,
    /// and `Error` of `Json.Error`.
    pub members: HashMap<(DeclId, Name), DeclId>,
    pub scopes: Arena<ScopeId, Scope>,
    pub files: Arena<FileId, FileScope>,
    /// The scope of the blocks that declare or import something.
    pub blocks: HashMap<(FileId, NodeId), ScopeId>,
    pub impls: Arena<ImplId, Impl>,
    /// The impls of an interface for a type, by the type and the interface.
    pub answers: HashMap<(DeclId, DeclId), Vec<ImplId>>,
    /// The names in scope for a session's next input, whether or not its file
    /// imports them.
    pub(crate) in_session: Option<Vec<Name>>,
    /// The names every file outside std starts with.
    pub prelude: Option<ScopeId>,
    pub known: Known,

    /// What each file has in `decls`, `impls` and `locals`, by its [`FileId`].
    /// `add_decl`, `add_impl` and `add_local` are what adds to any of them.
    by_file: Vec<Entries>,

    // The declaration stage.
    pub types: Types,
    /// What each declaration declares, by its [`DeclId`].
    pub meanings: Vec<Meaning>,
    /// The text of the rule of each type that has one.
    pub rules: HashMap<DeclId, Box<str>>,
    /// What each impl answers for, by its [`ImplId`].
    pub heads: Vec<Option<ImplHead>>,

    /// What the functions do that no text writes, by their impl.
    pub made: HashMap<ImplId, Made>,
    /// What each `phrase`, `noun`, `embed` and `host fn` of a program stands
    /// for.
    pub given: HashMap<DeclId, Given>,
    /// The type arguments that the rule of each generic type is tried at
    /// where it is declared, so that what lowers it can find an effect in
    /// a rule that nothing uses. The interfaces of the parameters' bounds
    /// come first, and then a type of std that has them.
    pub tried: HashMap<DeclId, Vec<Tried>>,
    /// The type parameters of each function whose values its body shows by
    /// `Debug`, which every type has and no bound asks.
    pub inspected: HashMap<DeclId, Vec<ParamId>>,

    /// How each generic type's parameters vary.
    pub variances: HashMap<DeclId, Vec<Variance>>,
    /// What takes its type from a value, which the body stage works out.
    pub untyped: Vec<Untyped>,

    /// What each name in the text stands for, by where it is written. The
    /// declaration stage fills in the annotations', the body stage the rest.
    pub uses: HashMap<(FileId, Pos), Use>,

    // The body stage.
    /// The type of each expression.
    pub values: HashMap<(FileId, NodeId), TypeId>,
    pub locals: Arena<LocalId, Local>,
    /// The parts of each file that have names of their own. A name's place in
    /// one is where it is defined, and what comes before does not see it.
    pub frames: HashMap<FileId, BTreeMap<FrameStart, Frame>>,
    /// What a label says that a name written with it does not, by where it is
    /// written: the field of a punned `Point{x:}`, whose `x` in `uses` is the
    /// value's, and the parameter of every argument with a name.
    pub labels: HashMap<(FileId, Pos), Label>,
    pub elaboration: Elaboration,
    /// The locals that a string writes as `$name`, which is text.
    pub(crate) in_text: HashSet<LocalId>,
    /// The locals that an `if name = value` hides, where `==` is meant.
    pub(crate) hidden: HashSet<LocalId>,
    /// The subtypes that a call of the function that is their rule proves a
    /// value of because the file of the call imports them, by that file.
    pub(crate) proves: HashSet<(FileId, DeclId)>,
    /// The structs that the `boot` of an entry gives, whose fields code reads
    /// by the type's name.
    pub apps: HashSet<DeclId>,
    /// The types whose values a body gives back, with what does it.
    pub closing: HashMap<DeclId, Closing>,
    /// What the stages know that a body checked after them needs.
    pub(crate) rest: Rest,
    pub(crate) kept: Kept,
    /// Each type that something asks an interface of.
    pub(crate) demanded: HashSet<(DeclId, DeclId)>,

    pub diagnostics: Vec<Diagnostic>,
    /// What is said beside the errors, by where it is said.
    pub(crate) asides: HashMap<(FileId, Pos), Diagnostic>,
    /// The same in the order a check prints it: what a run says too, by
    /// file, and then the rest, by the files' paths. Only the first is said
    /// of another package's files.
    pub warnings: Vec<Diagnostic>,
}

/// How many files, declarations and impls a program had from the check that it
/// goes on from ([`Sources::keep_checked`]). A stage goes over the others.
#[derive(Clone, Copy, Default)]
pub(crate) struct Before {
    files: usize,
    decls: usize,
    impls: usize,
}

/// The entries of one file in the tables that are over the whole program, in
/// their order there.
#[derive(Clone, Default)]
struct Entries {
    decls: Vec<DeclId>,
    impls: Vec<ImplId>,
    locals: Vec<LocalId>,
}

/// What a name written in the text stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Use {
    pub means: Means,
    /// The type at this place, when it is not the one what it stands for has
    /// everywhere: a field's of a generic struct.
    pub ty: Option<TypeId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Means {
    Decl(DeclId),
    Module(FileId),
    /// A segment of a path that names a directory, `std` in `std::list`.
    Directory(Name),
    Param(ParamId),
    Local(LocalId),
    /// A field of a struct, a variant or a record.
    Field {
        file: FileId,
        name: Name,
        pos: Pos,
    },
    /// `_` in a pattern.
    Wildcard,
    /// `old` in an update.
    Old,
}

/// What the label of a field or of an argument stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    Field(Use),
    /// A parameter of `of`, or of a value that is called.
    Parameter {
        of: Option<DeclId>,
        name: Name,
        ty: TypeId,
    },
}

/// Where a [`Frame`] starts. A frame inside another starts at the same place
/// or after it, and is deeper.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FrameStart {
    pub pos: Pos,
    /// How many scopes of its body are around it, whether they have names or
    /// not. 0 for a declaration's.
    pub depth: u32,
}

/// A part of a file with names of its own, which nothing outside it sees: a
/// function, a block, an arm. Those that define no name have none.
#[derive(Clone, Debug)]
pub struct Frame {
    pub end: Pos,
    /// The locals, in the order they are defined.
    pub names: Vec<LocalId>,
    /// The type parameters of the declaration that this is.
    pub params: Vec<ParamId>,
    /// What a block declares and imports.
    pub block: Option<ScopeId>,
}

/// A name a body defines.
#[derive(Clone, Copy, Debug)]
pub struct Local {
    pub file: FileId,
    pub name: Name,
    pub pos: Pos,
    pub kind: LocalKind,
    /// Absent when its value was refused.
    pub ty: Option<TypeId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKind {
    /// A parameter of a function or a lambda.
    Param,
    /// A binding, or a name in a pattern.
    Binding,
}

impl LocalKind {
    /// What a message calls one.
    pub fn label(self) -> &'static str {
        match self {
            LocalKind::Param => "parameter",
            LocalKind::Binding => "binding",
        }
    }
}

/// A place whose type is that of the value written there: a parameter or a
/// field with a default and no annotation, or a `once`. Its type is
/// [`TypeKind::Unknown`] until the value has one.
///
/// [`TypeKind::Unknown`]: crate::types::TypeKind::Unknown
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Untyped {
    pub decl: DeclId,
    /// Which parameter or field of `decl`. A `once` has one place.
    pub slot: usize,
}

/// One declaration, as far as the text alone says it.
#[derive(Clone, Debug)]
pub struct Decl {
    pub file: FileId,
    /// The names its text sees, before its own parameters.
    pub scope: ScopeId,
    pub name: Name,
    pub pos: Pos,
    pub kind: DeclKind,
    /// For an impl's function that its interface declares, the interface's.
    pub visibility: Visibility,
    pub opaque: bool,
    /// The enum of a variant, or the interface of a member.
    pub parent: Option<DeclId>,
    /// The impl or type body that holds it.
    pub holder: Option<ImplId>,
    /// The syntax that declares it, or none for one the checker made.
    pub node: Option<NodeId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeclKind {
    Struct,
    Enum,
    Variant,
    /// `type` and `subtype`
    Distinct,
    HostType,
    Alias,
    Interface,
    Member,
    Function,
    HostFunction,
    Once,
}

impl DeclKind {
    /// Whether a type annotation can name it.
    pub fn is_type(self) -> bool {
        matches!(
            self,
            DeclKind::Struct
                | DeclKind::Enum
                | DeclKind::Distinct
                | DeclKind::HostType
                | DeclKind::Alias
                | DeclKind::Interface
        )
    }

    /// What a message calls a declaration that already has a name.
    pub fn label(self) -> &'static str {
        match self {
            DeclKind::Function | DeclKind::HostFunction => "function",
            DeclKind::Struct | DeclKind::Enum | DeclKind::Distinct | DeclKind::HostType => "type",
            DeclKind::Alias => "type alias",
            DeclKind::Interface => "interface",
            DeclKind::Variant => "enum variant",
            DeclKind::Once => "once binding",
            DeclKind::Member => "interface function",
        }
    }
}

/// The names one place of the text sees, and the scope around it.
#[derive(Clone, Default)]
pub struct Scope {
    pub parent: Option<ScopeId>,
    pub names: HashMap<Name, Binding>,
}

/// What a name stands for in a scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub target: Target,
    /// Who sees the name through this scope: the declaration's own, or for
    /// an import, public when it is a `pub import`.
    pub visibility: Visibility,
    /// Where the scope's file writes the name.
    pub pos: Pos,
    pub imported: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Decl(DeclId),
    Module(FileId),
    /// A directory, by its path as the import writes it.
    Directory(Name),
    /// What an import names and no file declares.
    Unresolved,
}

impl Target {
    pub fn decl(self) -> Option<DeclId> {
        match self {
            Target::Decl(decl) => Some(decl),
            Target::Module(_) | Target::Directory(_) | Target::Unresolved => None,
        }
    }
}

/// A file's own scope and what it imports.
#[derive(Clone)]
pub struct FileScope {
    /// The module's key, `std/iter`.
    pub module: Box<str>,
    pub scope: ScopeId,
    /// The imports that bind a module's name.
    pub modules: Vec<ModuleImport>,
    /// Every name an import writes, a block's imports among them.
    pub imported: Vec<ImportedName>,
}

#[derive(Clone)]
pub struct ModuleImport {
    /// The path as written, `jobs::testing`.
    pub spelled: Box<str>,
    pub bound: Name,
    pub node: NodeId,
    pub pos: Pos,
}

#[derive(Clone)]
pub struct ImportedName {
    pub name: Name,
    pub pos: Pos,
    /// The name as the import lists it, before its alias. Absent for what
    /// stands for a file or for the type before the list.
    pub listed: Option<Listed>,
    pub target: Target,
    pub visibility: Visibility,
}

#[derive(Clone, Copy, Debug)]
pub struct Listed {
    pub pos: Pos,
    pub name: Name,
    /// Who sees the name through what the import takes it from. A file's own
    /// import of a name is internal, whatever it names.
    pub level: Visibility,
}

/// An `impl` block, or what stands for one: a type's body, a `derive`, and
/// the impls every type of a kind has.
#[derive(Clone, Debug)]
pub struct Impl {
    pub file: FileId,
    pub origin: ImplOrigin,
    /// The block, the `derive`, or the type's declaration.
    pub node: NodeId,
    pub pos: Pos,
    /// The type it is written for. Absent when nothing declares the name.
    pub receiver: Option<DeclId>,
    /// Absent for a type's own functions.
    pub interface: Option<DeclId>,
    pub items: Vec<DeclId>,
}

/// What an impl was made from. Only the first two are text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImplOrigin {
    /// `impl Interface for Type … end`
    Block,
    /// The functions in a type's own declaration.
    TypeBody,
    /// `derive Interface`
    Derive,
    /// The `Debug` of an opaque or a host type that writes none, which
    /// prints the type's name.
    NameOnlyDebug,
    /// `option_from` of a subtype, or of a struct with a rule: a function of
    /// the type's own.
    OwnOptionFrom,
    /// `impl OptionFrom<Base>` of a `type` with a rule.
    OptionFrom,
}

/// An impl's types.
#[derive(Clone, Debug)]
pub struct ImplHead {
    pub params: Vec<ParamId>,
    pub receiver: TypeId,
    /// The interface's arguments: as written, or worked out from the
    /// functions' signatures. One is absent when no signature says it, so
    /// that the impl answers for any.
    pub args: Vec<Option<TypeId>>,
    /// Whether the impl writes the arguments.
    pub written: bool,
}

/// What a declaration declares.
#[derive(Clone, Debug, Default)]
pub enum Meaning {
    /// Not typed: the declaration was refused, or its stage has not run.
    #[default]
    Unknown,
    Type(TypeDecl),
    Variant(Variant),
    Member(Member),
    Function(Function),
    Once(TypeId),
}

#[derive(Clone, Debug)]
pub struct TypeDecl {
    pub params: Vec<ParamId>,
    pub shape: Shape,
}

#[derive(Clone, Debug)]
pub enum Shape {
    /// Not worked out: the declaration was refused, or its stage has not run.
    Unknown,
    Struct {
        fields: Vec<Field>,
        /// The `where` rule's lambda.
        rule: Option<NodeId>,
    },
    Enum {
        variants: Vec<DeclId>,
    },
    /// `type Name = Inner`. Without an inner type it has one value.
    Distinct {
        inner: Option<TypeId>,
        /// Whether the inner type writes several values, `type Size(Int,
        /// Int)`, which `inner` holds as a tuple.
        written_as_parts: bool,
        rule: Option<NodeId>,
    },
    /// `subtype Name = Parent and …`
    Subtype {
        parents: Vec<TypeId>,
        rule: Option<NodeId>,
    },
    Host,
    Alias {
        target: TypeId,
    },
    Interface {
        /// `self` in the members' signatures.
        self_param: ParamId,
        members: Vec<DeclId>,
    },
}

impl Shape {
    /// The `where` rule its values satisfy.
    pub fn rule(&self) -> Option<NodeId> {
        match self {
            Shape::Struct { rule, .. }
            | Shape::Distinct { rule, .. }
            | Shape::Subtype { rule, .. } => *rule,
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: Name,
    pub pos: Pos,
    pub ty: TypeId,
    pub has_default: bool,
}

#[derive(Clone, Debug)]
pub struct Variant {
    pub kind: VariantKind,
    /// What a positional variant holds, or an embedded one's type.
    pub data: Option<TypeId>,
    /// Whether the variant writes several values, `Point(Int, Int)`, which
    /// `data` holds as a tuple.
    pub written_as_parts: bool,
    pub fields: Vec<Field>,
    pub embedded: Option<TypeId>,
    /// The constructor's type, or the enum for a variant that holds nothing.
    pub ty: TypeId,
}

/// A function an interface declares.
#[derive(Clone, Debug)]
pub struct Member {
    /// The function's own type parameters.
    pub type_params: Vec<ParamId>,
    pub params: Vec<TypeId>,
    pub param_names: Vec<Option<Name>>,
    /// Absent when none is written.
    pub ret: Option<TypeId>,
    /// Whether it has a body, which an impl may leave out.
    pub has_default: bool,
    /// Whether its body makes a value of the implementing type, `self(x)`.
    pub builds_self: bool,
    /// Whether it takes one apart, by a pattern `self(x)`.
    pub takes_self_apart: bool,
    pub defaults: u32,
    pub open: bool,
    pub host: bool,
    pub wheres: Vec<(ParamId, Box<[TypeId]>)>,
    /// What a default body's `where` asks of the implementing type.
    pub self_bounds: Vec<TypeId>,
}

#[derive(Clone, Debug)]
pub struct Function {
    /// What a call works out: its impl's type parameters that its type
    /// names, then its own.
    pub params: Vec<ParamId>,
    /// Its impl's other parameters, which its body still sees.
    pub unnamed: Vec<ParamId>,
    pub ty: TypeId,
}

impl Program {
    /// Notes `what`, which is no error, once for a place.
    pub(crate) fn aside(
        &mut self,
        file: FileId,
        at: impl Into<Extent>,
        what: Aside,
        help: Option<String>,
        fix: Option<Fix>,
    ) {
        let found = Diagnostic::new(file, at, Problem::Aside(Box::new(what)));
        let found = found.helped(help, fix);
        self.asides.insert((file, found.pos), found);
    }

    /// The type or the interface of std whose function `decl` is, and what
    /// it is called.
    pub(crate) fn std_function(&self, decl: DeclId) -> Option<(Item, &str)> {
        let of = &self.decls[decl];
        let owner = match of.holder {
            Some(holder) => {
                let block = &self.impls[holder];
                block.receiver.filter(|_| block.interface.is_none())
            }
            None => of.parent,
        };
        Some((self.known.item(owner?)?, self.text(of.name)))
    }

    /// Says that what the tables hold is of an earlier check.
    pub(crate) fn go_on(&mut self) {
        self.before = Before {
            files: self.files.len(),
            decls: self.decls.len(),
            impls: self.impls.len(),
        };
    }

    /// Says that the program has only `std` of the files of std.
    pub(crate) fn leave_out(&mut self, sources: &Sources, std: &[FileId]) {
        let has: HashSet<FileId> = std.iter().copied().collect();
        let absent = sources
            .ids()
            .filter(|x| sources.is_std(*x) && !has.contains(x));
        self.absent = absent.collect();
    }

    /// Whether an impl in `to` is one for the file `from`. One that the program
    /// does not reach is only for the other files that it does not.
    pub(crate) fn reaches(&self, from: FileId, to: FileId) -> bool {
        !self.beyond.contains(&to) || self.beyond.contains(&from)
    }

    /// Whether the tables have what `file` declares.
    pub fn has(&self, file: FileId) -> bool {
        !self.absent.contains(&file)
    }

    /// The files of `sources` that the program has.
    pub(crate) fn files_of(&self, sources: &Sources) -> Vec<FileId> {
        sources.ids().filter(|&x| self.has(x)).collect()
    }

    /// Those that no earlier check has seen.
    pub(crate) fn new_files(&self, sources: &Sources) -> Vec<FileId> {
        let new = sources.ids().skip(self.before.files);
        new.filter(|&x| self.has(x)).collect()
    }

    /// The declarations that no earlier check has made.
    pub(crate) fn new_decls(&self) -> Vec<DeclId> {
        self.decls.ids().skip(self.before.decls).collect()
    }

    /// Whether no earlier check has made `decl`.
    pub(crate) fn is_new(&self, decl: DeclId) -> bool {
        decl.index() >= self.before.decls
    }

    /// The impls that no earlier check has made.
    pub(crate) fn new_impls(&self) -> Vec<ImplId> {
        self.impls.ids().skip(self.before.impls).collect()
    }

    fn entries(&mut self, file: FileId) -> &mut Entries {
        let at = file.index();
        if self.by_file.len() <= at {
            self.by_file.resize_with(at + 1, Entries::default);
        }
        &mut self.by_file[at]
    }

    pub(crate) fn add_decl(&mut self, decl: Decl) -> DeclId {
        let (file, node) = (decl.file, decl.node);
        let id = self.decls.push(decl);
        if let Some(node) = node {
            self.by_node.insert((file, node), id);
        }
        self.entries(file).decls.push(id);
        id
    }

    pub(crate) fn add_impl(&mut self, block: Impl) -> ImplId {
        let file = block.file;
        let id = self.impls.push(block);
        self.entries(file).impls.push(id);
        id
    }

    pub(crate) fn add_local(&mut self, local: Local) -> LocalId {
        let file = local.file;
        let id = self.locals.push(local);
        self.entries(file).locals.push(id);
        id
    }

    /// The declarations of `file`, in the order of the table.
    pub(crate) fn decls_of(&self, file: FileId) -> impl Iterator<Item = (DeclId, &Decl)> {
        let of = self.by_file.get(file.index());
        let ids = of.into_iter().flat_map(|x| &x.decls);
        ids.map(|&x| (x, &self.decls[x]))
    }

    /// The impls of `file`, in the order of the table.
    pub(crate) fn impls_of(&self, file: FileId) -> impl Iterator<Item = (ImplId, &Impl)> {
        let of = self.by_file.get(file.index());
        let ids = of.into_iter().flat_map(|x| &x.impls);
        ids.map(|&x| (x, &self.impls[x]))
    }

    /// The locals of `file`, in the order of the table.
    pub(crate) fn locals_of(&self, file: FileId) -> impl Iterator<Item = (LocalId, &Local)> {
        let of = self.by_file.get(file.index());
        let ids = of.into_iter().flat_map(|x| &x.locals);
        ids.map(|&x| (x, &self.locals[x]))
    }

    pub fn text(&self, name: Name) -> &str {
        self.names.text(name)
    }

    pub fn add_scope(&mut self, parent: Option<ScopeId>) -> ScopeId {
        self.scopes.push(Scope {
            parent,
            names: HashMap::default(),
        })
    }

    /// What `name` stands for in `scope` or a scope around it.
    pub fn lookup(&self, scope: ScopeId, name: Name) -> Option<&Binding> {
        self.bindings(scope, name).next()
    }

    /// [`Program::lookup`] of a name in an expression, where an import that
    /// finds nothing hides no name: it is the answer when there is no other. A
    /// declaration that `is_seen` answers false of is passed over.
    pub fn lookup_value(
        &self,
        scope: ScopeId,
        name: Name,
        is_seen: impl Fn(&Binding) -> bool,
    ) -> Option<&Binding> {
        let mut all = self.bindings(scope, name).filter(|x| is_seen(x));
        let first = all.next()?;
        if first.target != Target::Unresolved {
            return Some(first);
        }
        let other = all.find(|x| x.target != Target::Unresolved);
        Some(other.unwrap_or(first))
    }

    /// The bindings of `name` in `scope` and the scopes around it, the
    /// nearest first.
    fn bindings(&self, scope: ScopeId, name: Name) -> impl Iterator<Item = &Binding> {
        let parent = |x: &ScopeId| self.scopes[*x].parent;
        let scopes = std::iter::successors(Some(scope), parent);
        scopes.filter_map(move |x| self.scopes[x].names.get(&name))
    }

    /// The type `name` stands for in `scope`, or in the module `scope` binds
    /// to `module`.
    pub fn find_type(&self, scope: ScopeId, module: Option<&str>, name: &str) -> Option<DeclId> {
        let name = self.names.find(name)?;
        let Some(module) = module else {
            return self.lookup_decl(scope, name);
        };
        match self.lookup(scope, self.names.find(module)?)?.target {
            Target::Module(file) => self.module_scope(file).names.get(&name)?.target.decl(),
            _ => None,
        }
    }

    /// The declaration `name` stands for.
    pub fn lookup_decl(&self, scope: ScopeId, name: Name) -> Option<DeclId> {
        self.lookup(scope, name)?.target.decl()
    }

    pub fn module_scope(&self, file: FileId) -> &Scope {
        &self.scopes[self.files[file].scope]
    }

    /// Whether `file` may name something with `visibility` that `home`
    /// declares.
    pub fn sees(
        &self,
        sources: &Sources,
        file: FileId,
        visibility: Visibility,
        home: FileId,
    ) -> bool {
        sources.are_one(home, file)
            || match visibility {
                Visibility::Public => true,
                Visibility::Internal => sources[home].package == sources[file].package,
                Visibility::Private => false,
            }
    }

    /// What the node `node` of `file` declares.
    pub fn declared_by(&self, file: FileId, node: NodeId) -> Option<DeclId> {
        self.by_node.get(&(file, node)).copied()
    }

    pub fn meaning(&self, decl: DeclId) -> &Meaning {
        self.meanings.get(decl.index()).unwrap_or(&Meaning::Unknown)
    }

    pub fn set_meaning(&mut self, decl: DeclId, meaning: Meaning) {
        if self.meanings.len() < self.decls.len() {
            self.meanings.resize(self.decls.len(), Meaning::Unknown);
        }
        self.meanings[decl.index()] = meaning;
    }

    pub fn member(&self, decl: DeclId) -> Option<&Member> {
        match self.meaning(decl) {
            Meaning::Member(member) => Some(member),
            _ => None,
        }
    }

    pub fn type_decl(&self, decl: DeclId) -> Option<&TypeDecl> {
        match self.meaning(decl) {
            Meaning::Type(ty) => Some(ty),
            _ => None,
        }
    }

    /// The type `decl` is another name of, or itself.
    pub(crate) fn unaliased(&self, decl: DeclId) -> DeclId {
        match self.type_decl(decl).map(|x| &x.shape) {
            Some(&Shape::Alias { target }) => self.types.as_named(target).map_or(decl, |x| x.0),
            _ => decl,
        }
    }

    pub fn head(&self, id: ImplId) -> Option<&ImplHead> {
        self.heads.get(id.index())?.as_ref()
    }
}
