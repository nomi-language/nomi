//! What the builder needs of a checker: the program's types and declarations
//! as tables, and the answers of [`Checker`].
//!
//! Everything has an id. A table is only added to, so an id is good for the
//! whole build. A checker may fill the tables as it is asked.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::body::{Body, Site};

pub type Str = Rc<str>;

macro_rules! ids {
    ($($(#[$meta:meta])* $name:ident;)*) => {$(
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u32);
    )*};
}

ids! {
    /// A type. Equal types have equal ids.
    Ty;
    /// A declared type or interface.
    TypeId;
    /// A declared function: a free one, one in an impl or a type's body, an
    /// interface's, or one a body declares.
    FnId;
    /// An impl: a block, or the functions in a type's body.
    ImplId;
    /// A `once`.
    OnceId;
    FileId;
}

/// Why a function cannot be lowered yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap(pub String);

pub type Result<T> = std::result::Result<T, Gap>;

pub fn gap<T>(what: impl Into<String>) -> Result<T> {
    Err(Gap(what.into()))
}

/// A type, with every alias resolved.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Unit,
    /// `Infallible`, and what an expression that never answers has.
    Never,
    Bool,
    Int,
    Float,
    Byte,
    String,
    Bytes,
    Decimal,
    List(Ty),
    Map(Ty, Ty),
    Set(Ty),
    Vector(Ty),
    Range(Ty),
    /// `Iter<T>` as the type of a value: a sequence.
    Seq(Ty),
    /// Any other struct, enum, `type`, subtype or host type.
    Named(TypeId, Box<[Ty]>),
    /// A value of an interface.
    Dyn(TypeId, Box<[Ty]>),
    /// A value of each interface named.
    Both(Box<[Ty]>),
    Func(Box<[Ty]>, Ty),
    Tuple(Box<[Ty]>),
    /// Its fields sorted by name.
    Record(Box<[(Str, Ty)]>),
    /// A type parameter of the declaration around it.
    Param(Str),
    /// Left open: nothing in the program settles it, so no value has it.
    Open,
}

#[derive(Clone, Debug)]
pub struct TypeDecl {
    pub name: Str,
    /// The declaration's path ([`crate::names`]).
    pub path: Str,
    /// The module's origin, `std/option`.
    pub module: Str,
    pub params: Vec<Str>,
    pub shape: Shape,
}

#[derive(Clone, Debug)]
pub enum Shape {
    Struct(Vec<Field>),
    Enum(Vec<Variant>),
    /// `type Name = Inner`: a type of its own around a value of another. A
    /// marker has no inner type.
    Wrapper(Option<Ty>),
    /// `subtype Name = Base`: a value of `Base` that meets a rule.
    Subtype(Ty),
    /// A value of the host's.
    Host,
    Interface,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: Str,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub struct Variant {
    pub name: Str,
    pub payload: Payload,
}

#[derive(Clone, Debug)]
pub enum Payload {
    None,
    /// `Circle(Float)`, or `Line(Float, Float)`, whose parts are one tuple.
    Value {
        ty: Ty,
        spread: bool,
    },
    Fields(Vec<Field>),
    /// `embeds Circle`: a value of the type itself.
    Embedded(Ty),
}

#[derive(Clone, Debug)]
pub struct FnDecl {
    pub name: Str,
    /// The declaration's path, without its module ([`crate::names`]).
    pub path: Str,
    pub file: FileId,
    pub pos: Point,
    pub params: Vec<Param>,
    pub result: Ty,
    /// Its own type parameters, not those of what holds it.
    pub type_params: Vec<Str>,
    pub home: Home,
    /// The host answers it; the program has no body to lower.
    pub host: bool,
    /// The one that runs first. What it defers waits for the program's end.
    pub boot: bool,
    /// Where the type it answers is written, or its name.
    pub answers: Point,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: Str,
    pub ty: Ty,
    pub pos: Point,
    pub default: bool,
}

/// What a function is declared in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Home {
    Module,
    Impl(ImplId),
    Interface(TypeId),
    /// Another function's body.
    Body,
    Test,
}

#[derive(Clone, Debug)]
pub struct Impl {
    pub path: Str,
    pub file: FileId,
    pub pos: Point,
    /// Absent for the functions in a type's own body.
    pub interface: Option<Str>,
    /// What it is written for, with its type parameters open.
    pub receiver: Ty,
    /// The interface's arguments.
    pub args: Vec<Ty>,
    /// Two impls of the interface for one type are told apart by them: it is
    /// one of the program's, or they are written.
    pub apart: bool,
    pub type_params: Vec<Str>,
}

#[derive(Clone, Debug)]
pub struct Once {
    pub name: Str,
    pub path: Str,
    pub file: FileId,
    pub pos: Point,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub struct File {
    /// As positions name it.
    pub name: Str,
    /// The module's origin, which linkage names start with.
    pub module: Str,
    pub std: bool,
}

/// A line and a column, both from 1. Line 0 is no place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Point {
    pub line: i32,
    pub col: i32,
    /// No text holds it: the checker made the code.
    pub made: bool,
}

/// What the text of a node covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: Point,
    pub end: Point,
}

/// The tables. They grow while a build runs, behind a shared reference: the
/// builder makes types as it puts arguments in place of parameters.
#[derive(Default)]
pub struct Tables {
    types: RefCell<TypeTable>,
    decls: RefCell<Vec<Rc<TypeDecl>>>,
    fns: RefCell<Vec<Rc<FnDecl>>>,
    impls: RefCell<Vec<Rc<Impl>>>,
    onces: RefCell<Vec<Rc<Once>>>,
    files: RefCell<Vec<Rc<File>>>,
}

#[derive(Default)]
struct TypeTable {
    kinds: Vec<Rc<Type>>,
    index: HashMap<Rc<Type>, Ty>,
    /// What [`Tables::plain`] answered.
    plain: HashMap<Ty, Ty>,
}

macro_rules! table {
    ($($id:ident, $add:ident, $get:ident, $set:ident, $list:ident, $entry:ty;)*) => {$(
        pub fn $add(&self, entry: $entry) -> $id {
            let mut list = self.$list.borrow_mut();
            list.push(Rc::new(entry));
            $id(list.len() as u32 - 1)
        }

        /// Every entry there is now.
        pub fn $list(&self) -> Vec<Rc<$entry>> {
            self.$list.borrow().clone()
        }

        pub fn $get(&self, id: $id) -> Rc<$entry> {
            Rc::clone(&self.$list.borrow()[id.0 as usize])
        }

        /// Replaces an entry that was added to give a cycle an id.
        pub fn $set(&self, id: $id, entry: $entry) {
            self.$list.borrow_mut()[id.0 as usize] = Rc::new(entry);
        }
    )*};
}

impl Tables {
    table! {
        TypeId, add_decl, decl, set_decl, decls, TypeDecl;
        FnId, add_fn, func, set_fn, fns, FnDecl;
        ImplId, add_impl, implementation, set_impl, impls, Impl;
        OnceId, add_once, once, set_once, onces, Once;
        FileId, add_file, file, set_file, files, File;
    }

    pub fn ty(&self, kind: Type) -> Ty {
        let mut types = self.types.borrow_mut();
        if let Some(&ty) = types.index.get(&kind) {
            return ty;
        }
        let ty = Ty(types.kinds.len() as u32);
        let kind = Rc::new(kind);
        types.kinds.push(Rc::clone(&kind));
        types.index.insert(kind, ty);
        ty
    }

    pub fn kind(&self, ty: Ty) -> Rc<Type> {
        Rc::clone(&self.types.borrow().kinds[ty.0 as usize])
    }

    /// `ty` with `change` made to each part and then to what they make.
    fn rebuild(&self, ty: Ty, change: &mut dyn FnMut(Type) -> Ty) -> Ty {
        let mut all = |items: &[Ty]| -> Box<[Ty]> {
            items.iter().map(|&t| self.rebuild(t, change)).collect()
        };
        let one = |t: Ty, all: &mut dyn FnMut(&[Ty]) -> Box<[Ty]>| all(&[t])[0];
        let made = match &*self.kind(ty) {
            Type::List(t) => Type::List(one(*t, &mut all)),
            Type::Map(k, v) => {
                let parts = all(&[*k, *v]);
                Type::Map(parts[0], parts[1])
            }
            Type::Set(t) => Type::Set(one(*t, &mut all)),
            Type::Vector(t) => Type::Vector(one(*t, &mut all)),
            Type::Range(t) => Type::Range(one(*t, &mut all)),
            Type::Seq(t) => Type::Seq(one(*t, &mut all)),
            Type::Named(decl, args) => Type::Named(*decl, all(args)),
            Type::Dyn(decl, args) => Type::Dyn(*decl, all(args)),
            Type::Both(items) => Type::Both(all(items)),
            Type::Func(params, result) => {
                let params = all(params);
                Type::Func(params, one(*result, &mut all))
            }
            Type::Tuple(items) => Type::Tuple(all(items)),
            Type::Record(fields) => Type::Record(
                fields
                    .iter()
                    .map(|(name, t)| (Rc::clone(name), one(*t, &mut all)))
                    .collect(),
            ),
            leaf => leaf.clone(),
        };
        change(made)
    }

    /// `ty` with `args` in place of the parameters named.
    pub fn substitute(&self, ty: Ty, args: &[(Str, Ty)]) -> Ty {
        if args.is_empty() {
            return ty;
        }
        self.rebuild(ty, &mut |made| match &made {
            Type::Param(name) => match args.iter().find(|(p, _)| p == name) {
                Some(&(_, arg)) => arg,
                None => self.ty(made),
            },
            _ => self.ty(made),
        })
    }

    /// `ty` without the arguments of the host types in it that no value holds.
    pub fn unsaid(&self, ty: Ty) -> Ty {
        self.rebuild(ty, &mut |made| match made {
            Type::Named(id, args) if !args.is_empty() && crate::names::phantom(&self.decl(id)) => {
                self.ty(Type::Named(id, [].into()))
            }
            made => self.ty(made),
        })
    }

    /// `ty` with each subtype in it replaced by the type its values are of:
    /// a subtype is a rule the checker holds, and its values are its base's.
    pub fn plain(&self, ty: Ty) -> Ty {
        if let Some(&plain) = self.types.borrow().plain.get(&ty) {
            return plain;
        }
        let plain = self.rebuild(ty, &mut |made| {
            if let Type::Named(decl, args) = &made {
                let decl = self.decl(*decl);
                if let Shape::Subtype(base) = decl.shape {
                    let args: Vec<_> = decl
                        .params
                        .iter()
                        .cloned()
                        .zip(args.iter().copied())
                        .collect();
                    return self.plain(self.substitute(base, &args));
                }
            }
            self.ty(made)
        });
        self.types.borrow_mut().plain.insert(ty, plain);
        plain
    }

    /// The fields of a struct type with its arguments in place.
    pub fn args_of(&self, decl: TypeId, args: &[Ty]) -> Vec<(Str, Ty)> {
        let params = &self.decl(decl).params;
        params.iter().cloned().zip(args.iter().copied()).collect()
    }
}

/// Code the checker holds a tree of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Code {
    Function(FnId),
    /// The default of a function's parameter. It may read the ones before
    /// it, and the types it names are the function's.
    Default(FnId, usize),
    /// The default of a field of a struct, or of the variant named.
    FieldDefault(TypeId, Option<Str>, Str),
    Once(OnceId),
    /// A test, by its place among the program's.
    Test(u32),
    /// What a group of tests gives its `boot`, for one row of its table.
    Startup(u32),
}

/// One function to lower: a declaration, and the types its parameters and
/// those of what holds it stand for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Instance {
    pub func: FnId,
    pub args: Vec<(Str, Ty)>,
    /// The impl an interface's own function answers for. It is absent for any
    /// other function.
    pub via: Option<ImplId>,
}

/// The function an interface's reaches for a type.
#[derive(Clone, Debug)]
pub enum Reached {
    Fn(Instance),
    /// The value holds an interface, so its own type says which when it runs.
    Dispatched,
    /// The type has no impl: the language does it by the type's parts.
    Structural,
}

/// What a program holds whether or not anything calls it.
#[derive(Debug, Default)]
pub struct Declared {
    pub onces: Vec<OnceId>,
    /// The functions with no type parameter around them, and what the
    /// program's impls have of their own interfaces' functions.
    pub functions: Vec<Instance>,
    /// The functions of std's interfaces that an impl has none of written:
    /// the interface's function, with the impl's type for `self`, and the
    /// file of the impl.
    pub left_out: Vec<(Instance, FileId)>,
}

/// One case a run of the tests reports.
#[derive(Clone, Debug)]
pub struct TestHead {
    /// With its groups' names.
    pub name: Str,
    pub virtual_clock: bool,
    pub boot: Option<TestBoot>,
}

/// The `boot` a group starts for each of its tests.
#[derive(Clone, Debug)]
pub struct TestBoot {
    pub func: FnId,
    /// What it is given, by its place among the program's startups.
    pub startup: u32,
    pub line: u32,
    /// As the group writes it.
    pub text: Str,
}

/// What answers for a program. The builder asks nothing else about it.
pub trait Checker {
    fn tables(&self) -> &Tables;

    /// The module of the file the program starts in.
    fn entry(&self) -> &str;

    fn declared(&self) -> Result<Declared>;

    /// The tests of the file the program starts in.
    fn tests(&self) -> Result<Vec<TestHead>>;

    /// How many values the groups of the tests give a `boot`.
    fn startups(&self) -> u32;

    /// The checked tree of `code`, with every step the text leaves out
    /// written in it. Its types may name the type parameters around it. The
    /// parameters of a default's body are its function's, and its block is
    /// the default alone.
    fn body(&self, code: &Code) -> Result<Rc<Body>>;

    /// How many functions check the literals and the rules of subtypes, which
    /// a load runs or reads.
    fn sites(&self) -> u32;

    fn site(&self, n: u32) -> Result<Site>;

    /// The function an interface's `method` reaches for a value of `ty`,
    /// where the interface's own parameters stand for `args`.
    fn reached(&self, method: FnId, args: &[(Str, Ty)], ty: Ty) -> Result<Reached>;

    /// The functions made with the instance `ty` of a generic type, whether
    /// or not a call names them: those of its own body and of each impl of an
    /// interface with no parameters, but for one with parameters of its own.
    fn made_with(&self, ty: Ty) -> Result<Vec<Instance>>;

    /// The functions of the impl that holds `of`, which are made with it.
    fn beside(&self, of: &Instance) -> Result<Vec<Instance>>;

    /// The interface's function that one of this name in the impl is for.
    fn implements(&self, id: ImplId, name: &str) -> Result<Option<FnId>>;

    /// The functions of `interface`.
    fn methods(&self, interface: TypeId) -> Result<Vec<FnId>>;

    /// The types of the program with an impl of `interface`, but for an impl
    /// with parameters of its own.
    fn implementors(&self, interface: TypeId) -> Result<Vec<Ty>>;

    /// The same for an interface the language itself calls, where no call is
    /// written: `Display` where a value is shown, `Comparable` in a sort.
    /// `None` when the language does it by the type's parts, and an error
    /// when the type has no impl. `of` holds the interface's arguments, or
    /// its first ones.
    fn shown(&self, interface: &str, of: &[Ty], method: &str, ty: Ty) -> Result<Option<Instance>>;
}
