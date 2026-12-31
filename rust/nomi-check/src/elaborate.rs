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

use nomi_syntax::ast::NodeId;

use crate::arena::{DeclId, FileId, ImplId, ParamId, TypeId};
use crate::known::Item;
use crate::names::Name;
use crate::program::Program;
use crate::table::HashMap;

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

        /// What a step decides.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub(crate) enum StepKind {
            $($kind,)*
        }

        impl Step {
            pub fn kind(&self) -> StepKind {
                match self {
                    $(Step::$kind(_) => StepKind::$kind,)*
                }
            }
        }

        /// What the body stage decided, one table for each kind of step.
        #[derive(Clone, Default)]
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
    /// or a `tap` stage calls by the stage. What a `tap` names is in
    /// `references`.
    calls: Call(Call),
    /// Every use of an operator that an interface answers, by the operator,
    /// and of `dbg`, which shows what it is given by `Debug`.
    operators: Operator(Through),
    /// Every function named as a value, by the name.
    references: Reference(Call),
    /// The type that each type expression names where it is written, noted as
    /// it is resolved.
    types: Written(TypeId),
    /// Every expression whose place asks for a type.
    places: Place(Place),
    /// Every pattern.
    patterns: Pattern(Pattern),
    /// How a value in an interpolation is shown, by the value.
    shown: Shown(Display),
    /// Every `must`.
    musts: Must(Must),
    /// Every `try`.
    tries: Try(Try),
    /// Every assertion, `subtests` and call of `testing.check`.
    assertions: Assertion(Assertion),
    /// The rows of a table of tests, by its `subtests`.
    rows: Rows(Rows),
    /// Every value that the text says all of and whose type has a rule, or
    /// is over one that has.
    ruled: Ruled(Ruled),
    /// Every literal with a tag, and every string that is read as one,
    /// except an `Html`.
    tagged: Tagged(Tagged),
    /// What writes the value of each slot of an `Html` literal, by the value.
    slots: Slot(HtmlSlot),
    /// Every value spread in a literal of a list, a vector or a set.
    spreads: Spread(Spread),
    /// Which item of a tuple a name such as `first` reads.
    items: Item(usize),
    /// Every read of a field of the running application, and the field that
    /// each `with` replaces.
    app_reads: AppRead(AppRead),
    /// The struct that a literal without a name builds.
    targets: Target(TypeId),
    /// What the `else` of a binding gives in place of what the pattern
    /// takes out. None where every path of it must leave.
    fallbacks: Fallback(Option<TypeId>),
    /// Every function of an impl whose interface declares it with type
    /// parameters of its own.
    implements: Implements(Implements),
}

impl Types for TypeId {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        *self = change(*self);
    }
}

impl Types for Option<TypeId> {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        if let Some(ty) = self {
            ty.types(change);
        }
    }
}

/// Which type parameter of an impl's function each of the interface's
/// function is.
#[derive(Clone, Debug)]
pub struct Implements {
    pub params: Vec<(ParamId, ParamId)>,
}

impl Types for Implements {
    fn types(&mut self, _: &mut dyn FnMut(TypeId) -> TypeId) {}
}

impl Types for usize {
    fn types(&mut self, _: &mut dyn FnMut(TypeId) -> TypeId) {}
}

/// What a place asks of the expression in it.
#[derive(Clone, Debug)]
pub struct Place {
    /// The type it asks for.
    pub ty: TypeId,
    /// Whether nothing decided a part of `ty`, which the checker then closed:
    /// it is what the program is built with, and nothing the text says.
    pub open: bool,
    /// How the value becomes one of `ty`. The value that an interface's
    /// function is called for stays what it is and says which impl runs.
    pub enters: Enters,
}

/// How a value goes into a place whose type is not its own.
#[derive(Clone, Debug)]
pub enum Enters {
    /// As what it is: its type is the place's, or a subtype of it.
    Same,
    /// As a value of an interface.
    Held(Held),
    /// As an `Iter` over what it holds.
    Walked(Walk),
    /// By parts of it, or by nothing but its type: a struct as a variant of
    /// the enum that embeds it.
    Parts(Vec<Held>),
}

/// A value that goes into a place for an interface, or for several joined by
/// `and`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    /// The interface, or the interfaces joined.
    pub into: TypeId,
    pub value: TypeId,
    /// The impl of each interface. None where no one impl answers: for a
    /// shape, and where the type parameters of a body decide.
    pub by: Vec<Option<ImplId>>,
}

/// A value whose items are gone over where an `Iter` is asked for.
#[derive(Clone, Debug)]
pub struct Walk {
    /// The value's type.
    pub source: TypeId,
    /// What one item is. None for a type parameter, whose instances say.
    pub item: Option<TypeId>,
    pub by: Walks,
}

/// What goes over a value's items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walks {
    /// The language does, for this type of std.
    Std(Item),
    /// The type's own impl of `Iter`.
    Impl(ImplId),
    /// What each instance of the body has for its type parameter.
    Instance,
}

impl Place {
    pub(crate) fn of(ty: TypeId) -> Place {
        Place {
            ty,
            open: false,
            enters: Enters::Same,
        }
    }
}

impl Types for Place {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.ty.types(change);
    }
}

/// A pattern, over the value it is matched with.
#[derive(Clone, Debug)]
pub struct Pattern {
    /// The value's type.
    pub ty: TypeId,
    /// The variant that its head names.
    pub variant: Option<DeclId>,
    /// The subtype that its head names, and whether a value may not be one,
    /// so that its rule is tested.
    pub subtype: Option<(TypeId, bool)>,
    /// Whether it matches every value of the type.
    pub always: bool,
}

impl Types for Pattern {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.ty.types(change);
        if let Some((subtype, _)) = &mut self.subtype {
            subtype.types(change);
        }
    }
}

/// A call, or what is one: the function a stage of a pipe runs.
#[derive(Clone, Debug)]
pub struct Call {
    /// What is called: a function, an interface's, a variant or a type. None
    /// for a value, and for `self(x)`, which is through `Distinct`.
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
    /// Whether it is a loop that nothing ends, so that nothing after it
    /// runs.
    pub never_returns: bool,
    /// Whether it starts a task that nobody need await: one whose body
    /// returns `Unit`, bound to `_`.
    pub unawaited: bool,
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

/// What writes one slot of an `Html` literal.
#[derive(Clone, Debug)]
pub struct HtmlSlot {
    /// The call of the slot's value, or of the name of `attribute` and then
    /// the value.
    pub by: Call,
    /// The attribute that the value writes or leaves out.
    pub attribute: Option<Attribute>,
}

/// An attribute that a slot writes whole, `checked=${on}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute {
    pub name: Box<str>,
    /// Where it starts, with the space before it, in the text before the
    /// slot. The literal's own text ends there.
    pub starts: usize,
}

impl Types for HtmlSlot {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.by.types(change);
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

/// The body that a `try` or an assertion leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Within {
    Function(DeclId),
    Lambda,
    Test(NodeId),
    /// The `setup` of this `group`.
    Setup(NodeId),
    /// A test written above this declaration.
    Attached(NodeId),
    /// The body of a `subtests`, once for each row.
    Row,
}

/// A `try`.
#[derive(Clone, Debug)]
pub struct Try {
    /// The type of the value it is over.
    pub ty: TypeId,
    /// The impl of `From` that makes its error the one that leaves, when
    /// the two differ.
    pub converts: Option<Through>,
    pub within: Within,
}

impl Types for Try {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.ty.types(change);
        if let Some(converts) = &mut self.converts {
            converts.types(change);
        }
    }
}

/// A `must`.
#[derive(Clone, Debug)]
pub struct Must {
    /// The type of the value it is over.
    pub ty: TypeId,
    /// How it shows the error it fails with, for a `Result`.
    pub failure: Option<Display>,
}

impl Types for Must {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.ty.types(change);
        if let Some(failure) = &mut self.failure {
            failure.types(change);
        }
    }
}

/// An assertion about a value.
#[derive(Clone, Debug)]
pub struct Assertion {
    /// The value's type.
    pub ty: TypeId,
    pub within: Within,
}

impl Types for Assertion {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.ty.types(change);
    }
}

/// The rows of a table of tests.
#[derive(Clone, Debug)]
pub struct Rows {
    /// The table's type.
    pub ty: TypeId,
    /// One row's.
    pub row: TypeId,
    pub walk: Option<Walk>,
}

impl Types for Rows {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.ty.types(change);
        self.row.types(change);
    }
}

/// The rules a constant is held to when the program is compiled.
#[derive(Clone, Debug)]
pub struct Ruled {
    pub ty: TypeId,
    /// The type that the literal's head names, where the literal is given to
    /// what makes a `ty` of it: `S3["a"]` in `Shape.Over(S3["a"])`.
    pub named: Option<TypeId>,
    /// The types whose rules they are, each after those it is over. A literal
    /// of a form that is a type with rules, `'a'`, has kept that type's. What
    /// a rule reads the constant as is
    /// [`Program::made_of`](crate::program::Program::made_of) its type.
    pub of: Vec<Rule>,
}

/// A type whose rule a constant is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub ty: TypeId,
    /// The type that is over it: the literal's, or the one its head names.
    pub by: TypeId,
}

impl Rule {
    /// The rules of a literal that names a type, `named`, and is held to
    /// `own` where it is. Those of the first come first. One of both is of the
    /// type its place makes.
    pub fn beside(named: Vec<Rule>, own: Vec<Rule>) -> Vec<Rule> {
        let mut out = named;
        for x in &mut out {
            if let Some(own) = own.iter().find(|y| y.ty == x.ty) {
                *x = *own;
            }
        }
        for x in own {
            if out.iter().all(|y| y.ty != x.ty) {
                out.push(x);
            }
        }
        out
    }
}

impl Types for Ruled {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.ty.types(change);
        self.named.types(change);
    }
}

/// A literal that a type's own functions read.
#[derive(Clone, Debug)]
pub struct Tagged {
    /// The type its tag names, or the one its place asks for.
    pub tag: DeclId,
    /// The type's impl of `CheckedLiteral`, or else of `Literal`.
    pub by: ImplId,
    pub checked: bool,
    /// What each slot takes.
    pub slot: Option<TypeId>,
    /// How the error it is refused with is shown, for one that is read when
    /// the program is compiled.
    pub failure: Option<Display>,
}

impl Types for Tagged {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.slot.types(change);
        if let Some(failure) = &mut self.failure {
            failure.types(change);
        }
    }
}

/// A value whose items a literal takes.
#[derive(Clone, Debug)]
pub struct Spread {
    /// What one item is.
    pub item: TypeId,
    /// Whether it is of the `type` that the literal builds, so that what it
    /// is over is spread.
    pub own: bool,
    pub walk: Option<Walk>,
}

impl Types for Spread {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.item.types(change);
    }
}

/// A field of the running application.
#[derive(Clone, Debug)]
pub struct AppRead {
    pub app: DeclId,
    pub field: Name,
    pub ty: TypeId,
}

impl Types for AppRead {
    fn types(&mut self, change: &mut dyn FnMut(TypeId) -> TypeId) {
        self.ty.types(change);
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
    /// The interface's function that `decl` answers, one that an impl has and
    /// no text writes. A type's own `option_from` is as `OptionFrom`'s.
    pub fn answered_by(&self, decl: DeclId) -> Option<DeclId> {
        let holder = self.decls[decl].holder?;
        self.made.get(&holder)?;
        let own = || self.known.get(Item::OptionFrom);
        let interface = self.impls[holder].interface.or_else(own)?;
        let name = self.decls[decl].name;
        self.members.get(&(interface, name)).copied()
    }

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
