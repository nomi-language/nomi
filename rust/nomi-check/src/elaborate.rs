//! What a checked body means beyond its text: which impl a call reaches,
//! which argument is for which parameter, how a value is shown.
//!
//! Each record is a [`Step`] that the body stage notes where it decides it,
//! by the node it is about. A step names declarations, impls and types by id,
//! and says nothing of how a machine holds a value. What lowers a body reads
//! these tables and the types beside them, and works none of it out again.
//!
//! A type in a step may still be open when it is noted. The body closes it
//! when it ends, and only then is a decision made that needs the whole type:
//! the impl that answers for a value ([`Reach`]) and how it is shown
//! ([`Form`]).

use std::collections::HashMap;

use nomi_syntax::ast::NodeId;

use crate::arena::{DeclId, FileId, ImplId, ParamId, TypeId};
use crate::program::Program;

/// Records by the file and the node they are about.
pub type Table<T> = HashMap<(FileId, NodeId), T>;

/// Something that holds types, each of which `change` gives a new one for.
pub(crate) trait Types {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId);
}

/// Declares each kind of step with its table.
macro_rules! steps {
    ($($(#[$doc:meta])* $table:ident: $kind:ident($record:ty),)*) => {
        /// One decision about one node.
        #[derive(Clone, Debug)]
        pub(crate) enum Step {
            $($kind($record),)*
        }

        /// What the body stage decided, one table for each kind of step.
        #[derive(Default)]
        pub struct Elaboration {
            $($(#[$doc])* pub $table: Table<$record>,)*
        }

        impl Elaboration {
            pub(crate) fn note(&mut self, at: (FileId, NodeId), step: Step) {
                match step {
                    $(Step::$kind(x) => {
                        self.$table.insert(at, x);
                    })*
                }
            }
        }

        impl Types for Step {
            fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
                match self {
                    $(Step::$kind(x) => x.types(change),)*
                }
            }
        }
    };
}

steps! {
    /// Every call, by the call; `x in xs` by the operator, and what a `then`
    /// or a `tap` stage calls by the stage.
    calls: Call(Call),
    /// Every use of an operator that an interface answers, by the operator,
    /// and of `dbg`, which shows what it is given by `Debug`.
    operators: Operator(Through),
    /// The type the place of an expression asks for.
    places: Place(TypeId),
    /// How a value in an interpolation is shown, by the value.
    shown: Shown(Display),
    /// How a `must` shows the error it fails with.
    failures: Failure(Display),
}

impl Types for TypeId {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        *self = change(*self);
    }
}

/// A call, or what is one: the function a stage of a pipe runs.
#[derive(Clone, Debug)]
pub struct Call {
    /// What is called: a function, an interface's, a variant or a type. None
    /// for a value.
    pub decl: Option<DeclId>,
    /// The function that the value called is another name of.
    pub copies: Option<DeclId>,
    /// What each type parameter of what is called is.
    pub instance: Vec<(ParamId, TypeId)>,
    /// Whose function it is, when it is an interface's or one that an impl
    /// has for an interface.
    pub through: Option<Through>,
    /// What fills each parameter. The arguments are worked out as they are
    /// written, and then the defaults in the order of the parameters.
    pub slots: Vec<Fill>,
}

/// What fills a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// The argument written at this index.
    Argument(usize),
    /// The value a pipe passes.
    Piped,
    /// The default this declaration writes for the parameter, or the called
    /// lambda's own.
    Default(Option<DeclId>),
    /// Nothing: the state of an `Iter.loop` that has none.
    Nothing,
}

impl Types for Call {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        for (_, ty) in &mut self.instance {
            ty.types(change);
        }
        if let Some(through) = &mut self.through {
            through.types(change);
        }
    }
}

/// The use of an interface for a value of one type.
#[derive(Clone, Debug)]
pub struct Through {
    pub interface: DeclId,
    /// The type of the value.
    pub receiver: TypeId,
    /// The interface's arguments.
    pub args: Vec<TypeId>,
    /// What answers. None in a body with an error.
    pub reach: Option<Reach>,
}

/// What answers a use of an interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// An impl's function, or the interface's default where the impl writes
    /// none.
    Impl(ImplId),
    /// The value's shape: a tuple's `==`, or a derived one.
    Structure,
    /// The impl of whatever the interface value holds.
    Held,
    /// What each instance of the body has for its type parameters.
    Instance,
}

impl Types for Through {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.receiver.types(change);
        for arg in &mut self.args {
            arg.types(change);
        }
    }
}

/// How a value of a type is shown by `Display`.
#[derive(Clone, Debug)]
pub struct Display {
    /// The value's type, or its base for a subtype.
    pub ty: TypeId,
    pub form: Form,
}

#[derive(Clone, Debug)]
pub enum Form {
    /// Not worked out: the body has not ended.
    Open,
    /// A `String`, which is its own text.
    Text,
    /// A number or a `Bool`.
    Scalar,
    /// By its shape, as the literal that builds it.
    Structure,
    /// A tuple or a record laid out around how each part is shown, a
    /// record's in the order of the names.
    Parts(Vec<Display>),
    /// By the type's impl of `Display`. None where the type holds a type
    /// parameter, and each instance has its own.
    Impl(Option<ImplId>),
    /// By the impl of whatever the interface value holds.
    Held,
    /// By what each instance of the body has for the type parameter.
    Instance,
}

impl Display {
    pub(crate) fn of(ty: TypeId) -> Display {
        let form = Form::Open;
        Display { ty, form }
    }
}

impl Types for Display {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.ty.types(change);
        if let Form::Parts(parts) = &mut self.form {
            for part in parts {
                part.types(change);
            }
        }
    }
}

impl Program {
    /// The function that runs when `member`, an interface's, is called and
    /// `block` answers: the block's own, or `member` itself, whose default
    /// the block has.
    pub fn runs(&self, block: ImplId, member: DeclId) -> DeclId {
        let name = self.decls[member].name;
        let mut items = self.impls[block].items.iter().copied();
        items
            .find(|&x| self.decls[x].name == name)
            .unwrap_or(member)
    }
}
