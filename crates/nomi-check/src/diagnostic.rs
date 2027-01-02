//! What the checker reports.
//!
//! A [`Problem`] holds what is wrong as values: names, types, declarations.
//! Its code, its arguments and its text are worked out here and nowhere else,
//! so a stage never formats a message and no code recognizes one by its text.

use std::fmt::Write as _;

use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, TypeId};
use crate::aside::Aside;
use crate::body::embedded::NotEmbedded;
use crate::body::html::Unshown;
use crate::coherence::Incoherence;
use crate::conformance::Nonconforming;
use crate::coverage::Coverage;
use crate::declare::values::Held;
use crate::exit::BadExit;
use crate::known::Item;
use crate::lack::Lack;
use crate::misfit::{article, with_article, Misfit};
use crate::mispattern::Mispattern;
use crate::misshapen::Misshapen;
use crate::names::Name;
use crate::program::{DeclKind, Program, Shape};
use crate::range::Family;
use crate::refusal::Refusal;
use crate::related::{Beside, Related};
use crate::rules::apps::Unbooted;
use crate::rules::decls::Misdeclared;
use crate::rules::derives::Underivable;
use crate::rules::embeds::Unembedded;
use crate::rules::entry::Misstart;
use crate::rules::exits::Useless;
use crate::rules::exports::Uncallable;
use crate::rules::instances::Growth;
use crate::rules::iteration::Misplaced;
use crate::rules::keys::Repeated;
use crate::rules::keywords::Unworded;
use crate::rules::onces::Cyclic;
use crate::rules::recursion::Endless;
use crate::rules::repeats::Miswritten;
use crate::rules::resources::Unclosed;
use crate::rules::returns::Idle;
use crate::rules::tasks::Astray;
use crate::rules::tests::Mistested;
use crate::rules::unused::Unused;
use crate::rules::visibility::Unseen;
use crate::source::Extent;
use crate::types::TypeKind;
use crate::unchosen::Unchosen;
use crate::unproven::Unproven;
use crate::unreached::Unreached;

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub file: FileId,
    /// The catalog that the place is in, when it is not in the file: its path
    /// from the root of the file's package ([`Sources::catalog_at`]).
    ///
    /// [`Sources::catalog_at`]: crate::source::Sources::catalog_at
    pub catalog: Option<Box<str>>,
    pub pos: Pos,
    /// One past the last byte, or unknown when only the start is.
    pub end: Pos,
    pub problem: Problem,
    /// What to do about it that only the place says, a line each: the names
    /// near one that nothing has. [`Diagnostic::hints`] has the rest too.
    pub help: Vec<String>,
    /// An edit that makes it right.
    pub fix: Option<Fix>,
    /// The other places it names.
    pub related: Vec<Related>,
}

impl Diagnostic {
    pub(crate) fn new(file: FileId, at: impl Into<Extent>, problem: Problem) -> Diagnostic {
        let at = at.into();
        let fix = problem.renamed().map(|(old, new)| {
            let mut fix = Fix::new(
                format!("Rename to `{new}`"),
                vec![Edit::new(at.start, at.start.right(old.len()), new)],
            );
            fix.rename = true;
            fix
        });
        Diagnostic {
            file,
            catalog: None,
            pos: at.start,
            end: at.end,
            problem,
            help: Vec::new(),
            fix,
            related: Vec::new(),
        }
    }

    /// Says that the place is in the catalog at `path`.
    pub(crate) fn in_catalog(mut self, path: &str) -> Diagnostic {
        self.catalog = Some(path.into());
        self
    }

    pub(crate) fn helped(
        mut self,
        help: impl IntoIterator<Item = String>,
        fix: Option<Fix>,
    ) -> Diagnostic {
        self.help.extend(help);
        self.fix = fix.or(self.fix);
        self
    }

    /// Names another place, which is `at` in `file`.
    pub(crate) fn beside(
        mut self,
        file: FileId,
        at: impl Into<Extent>,
        what: Beside,
    ) -> Diagnostic {
        let Extent { start: pos, end } = at.into();
        self.related.push(Related {
            file,
            pos,
            end,
            what,
        });
        self
    }

    /// Whether it is a warning that a run says too, and not only a check.
    pub fn is_of_a_run(&self) -> bool {
        matches!(&self.problem, Problem::Aside(x) if x.of_a_run())
    }

    /// The error that a build has for this warning, when it refuses what a
    /// run only warns of.
    pub fn of_a_build(&self) -> Option<Diagnostic> {
        let Problem::Aside(x) = &self.problem else {
            return None;
        };
        let problem = Problem::Unembedded(Box::new(x.of_a_build()?));
        let (start, end) = (self.pos, self.end);
        Some(Diagnostic::new(self.file, Extent { start, end }, problem))
    }

    /// What to do about it, a line each.
    pub fn hints(&self, program: &Program) -> Vec<String> {
        let mut out = self.problem.hints(program);
        out.extend(self.help.iter().cloned());
        out
    }
}

/// How much a diagnostic matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// The program is refused.
    Error,
    /// The program likely does not do what it is meant to.
    Warning,
    /// There is a shorter way to write it, which an editor shows.
    Hint,
}

/// A change of the text that a tool offers for a problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    pub title: String,
    pub edits: Vec<Edit>,
    /// Whether the one edit is of a name that is written elsewhere too.
    pub rename: bool,
    /// The file that the edits are of, when it is not the diagnostic's.
    pub path: Option<String>,
}

/// The text between two places replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: Pos,
    pub end: Pos,
    pub text: String,
}

impl Fix {
    pub(crate) fn new(title: String, edits: Vec<Edit>) -> Fix {
        let rename = false;
        Fix {
            title,
            edits,
            rename,
            path: None,
        }
    }
}

impl Edit {
    pub(crate) fn new(start: Pos, end: Pos, text: String) -> Edit {
        Edit { start, end, text }
    }
}

/// How a name must be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Snake,
    Pascal,
    /// Of each part between dots.
    PascalParts,
}

/// How a name's type was left open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undecided {
    /// `xs = []`
    Value,
    /// By a pattern, whose name is of no known type at all.
    Alone,
    /// By a pattern before `=`, whose name is of a type with open arguments.
    Destructured,
}

/// Where a pattern must match every value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matched {
    Param,
    Row,
    Context,
}

/// What is written before a name that more than one interface declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Qualifier {
    Type,
    Param,
    Nothing,
}

#[derive(Clone, Debug)]
pub enum Problem {
    /// A declaration whose name the scope already holds.
    AlreadyDefined {
        name: Name,
        prior: &'static str,
    },
    /// A type with the name of one every file starts with.
    ReservedName {
        name: Name,
        kind: DeclKind,
    },
    /// An import whose module's name a declaration already took.
    ImportNameTaken {
        name: Name,
        prior: &'static str,
        line: u32,
        path: Box<str>,
    },
    /// Two imports of modules under one name.
    ModuleImportedTwice {
        name: Name,
        line: u32,
        first: Box<str>,
    },
    /// Two imports of declarations under one name.
    NameImportedTwice {
        name: Name,
        line: u32,
    },
    NoSuchModule {
        path: Box<str>,
        missing: Missing,
        /// What leads there from the file's directory, when that is another.
        way: Option<Box<str>>,
        /// What the project does not have, when that can be why.
        lacks: Option<Box<str>>,
    },
    /// The import's first name is that of a package that is none.
    NoPackage {
        name: Box<str>,
        why: Box<str>,
    },
    NoExportedName {
        module: Box<str>,
        name: Box<str>,
    },
    /// `import file.Variant`, without the enum.
    VariantImportedDirectly {
        module: Box<str>,
        variant: Name,
        owner: Option<Name>,
    },
    /// `Owner.Member` declared twice.
    DuplicateMember {
        owner: Name,
        member: Name,
        line: u32,
    },
    UndefinedInterface {
        name: Box<str>,
    },
    NotAnInterface {
        name: Name,
    },
    UnknownType {
        name: Box<str>,
    },
    TypeArgCount {
        name: Box<str>,
        required: usize,
        most: usize,
        got: usize,
    },
    /// The type arguments of a call.
    CallTypeArgCount {
        least: usize,
        most: usize,
        /// Whether one is enough: the type that an interface's function is
        /// called for.
        or_one: bool,
        got: usize,
    },
    /// An impl whose type is written without its type parameters.
    BareReceiver {
        name: Box<str>,
        params: Vec<Name>,
        interface: Option<Box<str>>,
    },
    /// A type parameter of a function's impl, in a body that no call says it
    /// for.
    UnsaidParam {
        name: Name,
        owner: Name,
        function: Name,
    },
    AliasNeedsArgs {
        name: Name,
        params: Vec<Name>,
    },
    PartialOfNoStruct {
        ty: TypeId,
    },
    SelfOutsideInterface,
    DuplicateRecordField {
        name: Name,
    },
    NotJoinable {
        ty: TypeId,
    },
    /// `A and B` of subtypes of two types.
    IntersectionOfTwoBases {
        ty: TypeId,
        base: TypeId,
        first: TypeId,
        first_base: TypeId,
    },
    ParamNeedsType {
        name: Name,
    },
    /// A lambda's, which nothing around it says the type of.
    UntypedParam {
        name: Name,
        /// Whether it is in an item of a list, whose other items could say.
        in_item: bool,
    },
    /// A value whose member is read.
    UntypedValue {
        value: Box<str>,
    },
    WhereNamesUnknown {
        context: Box<str>,
        name: Name,
    },
    WhereSelfOutsideDefault {
        context: Box<str>,
    },
    WhereBoundNotInterface {
        context: Box<str>,
        name: Name,
        ty: TypeId,
    },
    EmbedsInterface {
        name: Name,
    },
    /// `<A, B = A>`
    DefaultNamesParam {
        name: Name,
    },
    /// `fn f<T = Int>`
    FunctionParamDefault {
        name: Name,
    },
    /// A parameter that takes its argument apart, whose pattern names no type.
    PatternNeedsType {
        shape: &'static str,
    },
    /// One whose pattern names a generic type.
    PatternNeedsArgs {
        shape: &'static str,
    },
    /// A default for a parameter of an interface's function without a body.
    DefaultWithoutBody {
        function: Name,
        host: bool,
    },
    /// `where self` on an interface's function without a body.
    WhereSelfWithoutBody {
        function: Name,
        host: bool,
    },
    /// `struct Box<T = Box>`, or two types whose defaults name each other.
    EndlessDefault {
        owner: Name,
        param: Name,
        /// The type whose default leads back to this one.
        through: Option<Name>,
    },
    /// Aliases that name one another, from this one round to it.
    AliasCycle {
        path: Vec<Name>,
    },
    /// A type that stands for another through more of them than the checker
    /// goes through.
    LongChain {
        name: Name,
    },
    /// Types defined over one another, from this one round to it.
    TypeCycle {
        path: Vec<Name>,
        subtype: bool,
    },
    /// A value of `have` where only a `want` will do.
    Mismatch {
        what: Misfit,
        want: TypeId,
        have: TypeId,
    },
    /// A pipe's value that its stage does not take.
    PipePasses {
        stage: Box<str>,
        want: TypeId,
        have: TypeId,
        /// Whether the stage takes any type with an interface, `want`.
        lacks: bool,
    },
    /// A function whose result would be lost, where one that returns `Unit`
    /// is called.
    LostResult {
        ty: TypeId,
        /// Whether it may hold an error.
        fails: bool,
    },
    UndefinedName {
        name: Name,
        /// Whether it is written as a type's name is.
        upper: bool,
    },
    /// `_` where a value is read.
    DiscardRead,
    /// A type or an interface where a value is read.
    TypeAsValue {
        name: Name,
        interface: bool,
    },
    NoFileMember {
        file: Box<str>,
        name: Name,
    },
    NoTypeMember {
        owner: Box<str>,
        name: Name,
    },
    /// A function that `owner` has from more than one interface.
    AmbiguousMember {
        owner: Box<str>,
        interfaces: Vec<DeclId>,
        name: Name,
        by: Qualifier,
    },
    /// `T.name`, where no bound of `T` declares it.
    NoBoundMember {
        param: Name,
        bounds: Vec<Name>,
        name: Name,
    },
    /// A read of a field that a value has not.
    NoField {
        ty: TypeId,
        name: Name,
        /// Whether the value is one that could have it.
        code: bool,
    },
    /// A literal's field that what it builds has not.
    NoLiteralField {
        owner: Box<str>,
        name: Name,
    },
    NoVariantField {
        owner: Name,
        variant: Name,
        name: Name,
    },
    /// An argument's name that no parameter has.
    NoParameter {
        name: Name,
    },
    /// A call that cannot build what it names.
    Refused(Refusal),
    Pattern(Mispattern),
    Coverage(Coverage),
    Lack(Lack),
    /// A path at a use that names no file.
    Unreached(Unreached),
    /// A constant that a map or a set has twice.
    Repeated(Repeated),
    /// A use that none of a type's impls answers, or several do.
    Unchosen(Unchosen),
    /// An exported function that a host cannot call.
    Uncallable(Uncallable),
    Useless(Useless),
    Unseen(Box<Unseen>),
    Misstart(Misstart),
    Unbooted(Unbooted),
    /// A `once` that depends on itself.
    Cyclic(Cyclic),
    /// `Settings.port`, of a struct that no `boot` gives.
    NoApp {
        app: Box<str>,
        field: Name,
    },
    /// A group's `boot` that is no call of an entry's.
    GroupBoot {
        called: Option<Box<str>>,
    },
    Miswritten(Miswritten),
    Unused(Unused),
    Astray(Astray),
    Unclosed(Unclosed),
    Mistested(Mistested),
    Misshapen(Misshapen),
    Unproven(Unproven),
    Unworded(Box<Unworded>),
    Unembedded(Box<Unembedded>),
    NotEmbedded(Box<NotEmbedded>),
    /// A derive that nothing can write.
    Underivable(Box<Underivable>),
    Misdeclared(Box<Misdeclared>),
    /// `derive` of an interface that the file does not name.
    DerivedOutOfScope {
        written: Box<str>,
        import: Box<str>,
    },
    /// A derive that names another interface of the name of one of std's.
    /// `home` is the module that declares it, unless the file itself does,
    /// and `std` the one that declares std's.
    DerivedOther {
        written: Box<str>,
        ty: Name,
        home: Option<Box<str>>,
        name: Box<str>,
        std: Box<str>,
    },
    /// An import that names a file which `module` imports.
    ImportedFile {
        name: Box<str>,
        module: Box<str>,
    },
    /// A type each value of which would hold another.
    ValueCycle {
        kind: &'static str,
        name: Name,
        path: Vec<Held>,
    },
    Incoherent(Box<Incoherence>),
    Grows(Box<Growth>),
    Nonconforming(Box<Nonconforming>),
    Endless(Endless),
    Idle(Idle),
    Misplaced(Misplaced),
    /// `name` would go to the end of `source`, which has none.
    EndlessIterator {
        name: Box<str>,
        source: Box<str>,
    },
    /// A field that some variants of an enum have.
    NotEveryVariant {
        name: Name,
        owner: Name,
        lacking: Vec<Name>,
    },
    /// A field that two variants have of two types.
    UnlikeFields {
        name: Name,
        owner: Name,
        left: (TypeId, Name),
        right: (TypeId, Name),
    },
    /// `count(1)`, where `count` is an `Int`.
    NotCallable {
        ty: TypeId,
    },
    /// `Shape(1)`, where `Shape` has no constructor.
    TypeNotCallable {
        name: Box<str>,
        interface: bool,
    },
    /// The head of a literal in brackets.
    UndefinedType {
        name: Box<str>,
    },
    /// A variant written without its enum, which `owners` have one of.
    UnqualifiedVariant {
        name: Name,
        owners: Vec<Name>,
        /// Whether its fields are written after it.
        fields: bool,
    },
    /// A statement in the middle of a block whose value nothing takes.
    Ignored {
        ty: TypeId,
    },
    /// The branch of an `if` without an `else` that has a value.
    Elseless {
        ty: TypeId,
        optional: bool,
        /// How to drop the value, where the `if` is a statement.
        dropped: Option<Box<str>>,
    },
    /// `with App.port = 1`, where that is no application's field.
    NotAnAppField {
        written: Box<str>,
    },
    DeferWithoutCall,
    /// `defer f()`, whose value nothing takes.
    DeferredValue {
        ty: TypeId,
    },
    /// `check(5)` of std's `testing`, called with `got` arguments.
    CheckCount {
        got: usize,
        piped: bool,
    },
    CheckNamed,
    /// `check<Int>(5)`.
    CheckTypeArgs {
        name: Box<str>,
    },
    /// `|> .North`
    VariantStage {
        name: Name,
    },
    TagIsInterface {
        name: Name,
    },
    /// `..` where there is nothing to update.
    NothingToUpdate,
    /// `300` for a `Byte`.
    ByteRange {
        written: Box<str>,
    },
    SignedByte,
    /// `1e3` for a `Decimal`.
    DecimalExponent {
        written: Box<str>,
    },
    /// A whole number that no `Float` is.
    InexactFloat {
        written: Box<str>,
    },
    /// `'a'..=122`
    UnlikeEndpoints {
        start: TypeId,
        end: TypeId,
    },
    /// `defer on error` in `function`, whose result has no failure.
    DeferCannotFail {
        function: Name,
        ty: TypeId,
    },
    /// `.A == .B`
    NeitherNamesEnum {
        op: &'static str,
        name: Name,
    },
    /// What a stateless `Iter.loop` cannot carry.
    LoopWithoutState {
        ends: bool,
        ty: TypeId,
    },
    /// `derive Hashable` for a type that says itself what is equal.
    HashOfOwnEquality {
        ty: Name,
    },
    NotAssertable {
        what: &'static str,
        ty: TypeId,
    },
    /// A name that only the body of a stage before this one sees.
    StageParam {
        name: Name,
        stage: &'static str,
        line: u32,
    },
    MissingField {
        name: Name,
        owner: Box<str>,
    },
    VariantWithoutEnum {
        name: Name,
        place: Asked,
    },
    NoVariant {
        owner: Name,
        name: Name,
    },
    ArgumentCount {
        least: usize,
        most: usize,
        got: usize,
        /// The first parameter that has none, when it can be named.
        missing: Option<Box<str>>,
        /// Whether a pipe passes one of them.
        piped: bool,
        code: bool,
    },
    MissingArgument(MissingArgument),
    /// A name for a parameter that has its value.
    FilledTwice {
        name: Name,
    },
    /// The function `subject`, which `by` calls with an enum, `whole`, where
    /// it takes a `part` that the enum embeds.
    TakesAPart {
        label: Misfit,
        subject: Box<str>,
        by: Box<str>,
        takes: TypeId,
        passed: TypeId,
        whole: TypeId,
        part: TypeId,
    },
    /// `[..x]` or `{..x, a: 1}`, where `x` cannot be spread.
    NotSpreadable {
        into: &'static str,
        ty: TypeId,
        /// Whether it is a bare `..`, the value being updated.
        bare: bool,
    },
    /// `Tag"…"`, where an import did not find `Tag`.
    TagIsBinding {
        tag: Name,
    },
    /// `Tag"…"`, where nothing is called `Tag`.
    NoLiteralTag {
        tag: Name,
        shape: Box<str>,
    },
    /// The type of a tag has a second function that reads a literal's text:
    /// its own at `line`, or that of its impl of `interface`.
    TwoLiteralHandlers {
        name: Name,
        interface: Option<Name>,
        line: u32,
    },
    NoLiteralHandler {
        name: Name,
    },
    /// A route whose parameters no text can say, and why.
    RouteParams(Box<str>),
    /// A `try` of a value that is no `Option` and no `Result`.
    TryOfPlain {
        ty: TypeId,
    },
    /// A `must` of one, as it is written.
    MustOfPlain {
        value: Box<str>,
        ty: TypeId,
    },
    BadExit(BadExit),
    /// No error: something to say of a program that is right.
    Aside(Box<Aside>),
    /// A name bound to a value whose type nothing decides.
    Undecided {
        name: Name,
        how: Undecided,
    },
    /// A call whose type arguments `open` nothing decides.
    UndecidedArguments {
        /// The function, as written.
        of: Box<str>,
        open: Vec<Name>,
        /// Every type parameter it has.
        all: Vec<Name>,
    },
    /// The same, where an empty literal is what would.
    UndecidedItems {
        /// The function whose argument it is, and its parameters that nothing
        /// says.
        of: Box<str>,
        open: Vec<Name>,
        literal: Box<str>,
        /// The literal's type, with the type parameters in it.
        ty: TypeId,
        fill: Vec<Name>,
    },
    /// `must None`
    UndecidedPayload {
        op: &'static str,
    },
    NameCase {
        /// Whether it is a type parameter's that a function writes.
        of_function: bool,
        /// `parameter name`
        what: &'static str,
        name: Box<str>,
        case: Case,
    },
    /// A function that returns `Bool` without a `?`.
    MissingQuestionMark {
        name: Box<str>,
    },
    /// A function that returns something else with one.
    StrayFunctionMark {
        name: Box<str>,
        ret: TypeId,
    },
    StrayQuestionMark {
        name: Box<str>,
        /// `parameter name`
        what: &'static str,
        /// The value's type. None for a name of no value.
        ty: Option<TypeId>,
    },
    /// A type parameter that a function's signature does not name.
    UnusedTypeParam {
        name: Name,
        function: Name,
    },
    LateImport {
        path: Box<str>,
        /// Whether it is a file's, and not a block's.
        of_file: bool,
    },
    /// A statement outside any function.
    LooseStatement {
        what: &'static str,
        /// The name that a binding gives its value.
        name: Option<Box<str>>,
    },
    LooseWith,
    /// `x = todo`
    NamesNothing {
        name: Name,
        /// `todo` or `unreachable`.
        what: &'static str,
    },
    /// A generic function as a value whose type nothing decides.
    Uninstantiated {
        name: Box<str>,
        params: Vec<Name>,
    },
    /// A lambda without parameters where a function that takes some goes.
    TakesNothing {
        ty: TypeId,
        count: usize,
    },
    /// A pattern that a value may not match, where every value must.
    Refutable {
        place: Matched,
    },
    /// An `else` with a value, for a pattern no one value can stand in for.
    NoFallback,
    /// `subtests 5, x -> …`
    RowsOfNothing {
        ty: TypeId,
    },
    RowsUndecided {
        ty: TypeId,
    },
    NestedRows,
    /// A `try` over a `from` in a function that returns no `from`.
    TryCannotLeave {
        from: Item,
        ty: TypeId,
    },
    NotAStruct {
        ty: TypeId,
        /// What a subtype is one of in the end.
        base: TypeId,
        /// Whether an opaque type keeps this file from writing one, so that
        /// no form of it is one to name.
        opaque: bool,
    },
    NotNumeric {
        ty: TypeId,
    },
    /// `1 + "x"`
    UnlikeOperands {
        op: &'static str,
        left: TypeId,
        right: TypeId,
    },
    /// An operator of a type that has impls of its interface, for no such
    /// right operand.
    NoOperatorFits {
        interface: Name,
        op: &'static str,
        left: TypeId,
        right: TypeId,
    },
    /// An operator of a type parameter without the bound, or of a function.
    NoOperator {
        interface: Name,
        ty: TypeId,
        /// The operator or the function that is called.
        op: Box<str>,
    },
    /// A divisor or a shift's count that has not been checked.
    UncheckedOperand {
        op: Box<str>,
        shifts: bool,
        want: TypeId,
        operand: Operand,
    },
    /// A pipe stage that is no call, with the name it is.
    NotAStage {
        name: Option<Box<str>>,
    },
    /// What is wrong with the markup of an `Html` literal.
    BadTemplate {
        message: Box<str>,
        /// Where the literal starts.
        literal: Pos,
    },
    /// A value that a page does not show where its slot is.
    Unshown(Box<Unshown>),
}

/// The first parameter of a call that no argument is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingArgument {
    /// Its place counted from 1, when it has no name.
    pub at: Option<usize>,
    /// Its name, or else how it is written.
    pub text: Box<str>,
    /// One before it with a default, which an argument without a name is for.
    pub skipped: Option<Box<str>>,
}

impl MissingArgument {
    pub(crate) fn label(&self) -> Box<str> {
        match self.at {
            Some(at) => format!("argument {at}, `{}`", self.text).into(),
            None => format!("'{}'", self.text).into(),
        }
    }
}

/// What the place of a `.Variant` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Nothing,
    /// Something that nothing has settled yet.
    Open,
    Type(TypeId),
}

/// What is known of an operand that has not been checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operand {
    /// The literal `0`, for a divisor.
    ZeroLiteral(Box<str>),
    Literal(Box<str>),
    /// A divisor that is always 0, with its name.
    Zero(Option<Name>),
    /// A name that is one number here.
    Known(Name, Box<str>),
    Named(Name, TypeId),
    Written(Box<str>, TypeId),
}

impl Operand {
    fn message(&self, program: &Program, op: &str, shifts: bool, want: &str) -> String {
        let verb = if shifts { "shifts by" } else { "divides by" };
        let of = |ty: TypeId| {
            let ty = program.display(ty);
            format!("{} {ty}", article(&ty))
        };
        let text = |name: &Name| program.text(*name);
        match self {
            Operand::ZeroLiteral(x) => {
                return format!("division by zero: the divisor is the literal {x}")
            }
            Operand::Zero(Some(x)) => return format!("division by zero: `{}` is 0 here", text(x)),
            Operand::Zero(None) => return "division by zero: this divisor is always 0".to_string(),
            _ => {}
        }
        let told = match self {
            Operand::Literal(x) => format!(", and {x} is not one"),
            Operand::Known(name, at) => format!("; `{}` is {at} here", text(name)),
            Operand::Named(name, ty) => format!("; `{}` is {}", text(name), of(*ty)),
            Operand::Written(x, ty) => format!(", and {x} is {}", of(*ty)),
            Operand::ZeroLiteral(_) | Operand::Zero(_) => String::new(),
        };
        format!("`{op}` {verb} a {want}{told}")
    }
}

impl Operand {
    pub(crate) fn help(
        &self,
        program: &Program,
        op: &str,
        shifts: bool,
        want: TypeId,
    ) -> Option<String> {
        let verb = if shifts { "shifts by" } else { "divides by" };
        let name = program.display(want);
        let item = program.types.as_named(want);
        let item = item.and_then(|x| program.known.item(x.0));
        // A duration's bounds are no constant that a test could name.
        let mut families = Family::ALL.into_iter().filter(|&x| x != Family::Duration);
        let test = families.find_map(|x| {
            let zero = x.zero();
            let of = [
                (x.non_zero(), "=="),
                (x.non_negative(), "<"),
                (x.positive(), "<="),
            ];
            let of = of.into_iter().find(|x| Some(x.0) == item)?;
            Some((of.1, zero))
        });
        let zero = test.map_or("0", |x| x.1);
        let test = test.map(|x| x.0);
        let test = |x: &str| test.map(|test| format!("{x} {test} {zero}"));
        Some(match self {
            Operand::Literal(_) | Operand::Known(..) => return None,
            Operand::Zero(_) => format!("`{op}` {verb} a {name}"),
            Operand::ZeroLiteral(x) => format!(
                "`{op}` {verb} a {name}, and {x} is zero; a divisor computed while the program \
                 runs is checked first (`if d == {zero} then ...`) or taken as a {name}"
            ),
            Operand::Named(x, _) => {
                let x = program.text(*x);
                match test(x) {
                    Some(test) => {
                        format!("check it first (`if {test} then ...`) or take a {name}")
                    }
                    None => {
                        format!("check it with `{name}.option_from({x})` or take a {name}")
                    }
                }
            }
            Operand::Written(..) => match test("d") {
                Some(test) => format!(
                    "bind it and check it first (`d = ...`, then `if {test} then ...`), or check \
                     it with `{name}.option_from(...)`"
                ),
                None => format!("check it with `{name}.option_from(...)`, an `Option<{name}>`"),
            },
        })
    }
}

/// Whether `decl` is a type that values are written as literals of.
fn built_in(program: &Program, decl: DeclId) -> bool {
    let types = [
        Item::Int,
        Item::Float,
        Item::Decimal,
        Item::Byte,
        Item::String,
        Item::Codepoint,
        Item::List,
        Item::Map,
    ];
    types.into_iter().any(|x| program.known.is(decl, x))
}

/// Which files a module was looked for among, or what is there in its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Std,
    /// The program's own, in the directory the path names.
    Program,
    /// The same, for a path that starts with the package's own name.
    Own,
    /// Those of the package that the path's first name is.
    Dependency,
    /// The path is a package's name, and the package has no file of it.
    Root,
    /// The path names a directory that is another package's root.
    Package,
}

/// `a, b and c`
pub(crate) fn joined(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

impl Problem {
    /// The code a tool recognizes the error by. Most errors have none.
    pub fn code(&self) -> &'static str {
        match self {
            Problem::ReservedName { .. } => "reserved-name",
            Problem::MissingQuestionMark { .. } => "missing-question-mark",
            Problem::StrayFunctionMark { .. } | Problem::StrayQuestionMark { .. } => {
                "stray-question-mark"
            }
            Problem::UnknownType { .. } => "unknown-type",
            Problem::TypeArgCount { .. } => "type-argument-count",
            Problem::Mismatch { what, .. } => what.code(),
            Problem::LostResult { .. } => "dropped-result",
            Problem::UndefinedName { upper: true, .. } => "undefined-type-or-variant",
            Problem::UndefinedName { .. } => "undefined-variable",
            Problem::NoTypeMember { .. } => "no-type-member",
            Problem::Uninstantiated { .. } => "uninstantiated-function-value",
            Problem::Refused(refusal) => refusal.code(),
            Problem::Pattern(x) => x.code(),
            Problem::Coverage(x) => x.code(),
            Problem::Lack(x) => x.code(),
            Problem::Unreached(x) => x.code(),
            Problem::DeferCannotFail { .. } => "defer-on-error-cannot-fail",
            Problem::HashOfOwnEquality { .. } => "derive-hashable-own-equatable",
            Problem::Useless(x) => x.code(),
            Problem::Unseen(x) => x.code(),
            Problem::Aside(x) => x.code(),
            Problem::Unused(x) => x.code(),
            Problem::Astray(x) => x.code(),
            Problem::Misdeclared(x) => x.code(),
            Problem::Unclosed(x) => x.code(),
            Problem::Mistested(x) => x.code(),
            Problem::Misshapen(x) => x.code(),
            Problem::Unproven(x) => x.code(),
            Problem::Unworded(x) => x.code(),
            Problem::Underivable(x) => x.code(),
            Problem::Misstart(x) => x.code(),
            Problem::Incoherent(x) => x.code(),
            Problem::Grows(_) => "polymorphic-recursion",
            Problem::Nonconforming(x) => x.code(),
            Problem::Endless(x) => x.code(),
            Problem::Idle(x) => x.code(),
            Problem::EndlessIterator { .. } => "infinite-iterator",
            Problem::MissingField { .. } => "missing-field",
            Problem::ArgumentCount { code: true, .. } | Problem::CheckCount { .. } => {
                "argument-count"
            }
            Problem::NotEveryVariant { .. } => "enum-field-not-in-every-variant",
            Problem::NotAStage { .. } | Problem::VariantStage { .. } => "bare-pipe-stage",
            Problem::UncheckedOperand {
                operand: Operand::ZeroLiteral(_) | Operand::Zero(_),
                ..
            } => "literal-zero-divisor",
            Problem::UncheckedOperand { .. } => "unchecked-operand",
            Problem::NoField { code: true, .. } => "no-field",
            _ => "",
        }
    }

    pub fn severity(&self) -> Severity {
        match self {
            Problem::Aside(x) => x.severity(),
            _ => Severity::Error,
        }
    }

    pub fn message(&self, program: &Program) -> String {
        let text = |name: &Name| program.text(*name).to_string();
        match self {
            Problem::Mismatch { what, want, have } => what.message(program, *want, *have),
            Problem::TakesAPart {
                label,
                subject,
                by,
                takes,
                passed,
                whole,
                part,
            } => {
                let one = |ty: &TypeId| with_article(&program.display(*ty));
                format!(
                    "{}: {subject} takes {}, but {by} calls it with {}, and {} may hold a variant \
                     other than {}",
                    label.label(program),
                    one(takes),
                    one(passed),
                    one(whole),
                    program.display(*part)
                )
            }
            Problem::PipePasses {
                stage,
                want,
                have,
                lacks,
            } => {
                let have_one = with_article(&program.display(*have));
                // What the interface is of is no part of what is lacking.
                let of = program.types.as_named(*want).filter(|_| *lacks);
                let want = match of {
                    Some((interface, _)) => program.display_lacking(*have, interface).1,
                    None => program.display(*want),
                };
                let one = with_article(&want);
                let text = format!(
                    "{stage} takes {one} as its first argument, but the pipe passes {have_one}"
                );
                match lacks {
                    true => format!("{text}, which does not implement {want}"),
                    false => text,
                }
            }
            Problem::LostResult { ty, fails } => {
                let lost = if *fails { ", so an `Err` would be lost" } else { "" };
                format!(
                    "this function returns {}, but a function returning Unit is expected here{lost}",
                    program.display(*ty)
                )
            }
            Problem::UndefinedName { name, upper: false } => {
                format!("undefined variable '{}'", text(name))
            }
            Problem::UndefinedName { name, .. } => {
                format!("undefined type or variant '{}'", text(name))
            }
            Problem::DiscardRead => "`_` is a discard name, not a value".to_string(),
            Problem::TypeAsValue { name, interface } => {
                let what = if *interface { "an interface" } else { "a type" };
                format!("`{}` is {what}, not a value", text(name))
            }
            Problem::NoFileMember { file, name } => {
                format!("file '{file}' has no member '{}'", text(name))
            }
            Problem::NoTypeMember { owner, name } => {
                format!("type '{owner}' has no member '{}'", text(name))
            }
            Problem::AmbiguousMember {
                owner,
                interfaces,
                name,
                by,
            } => {
                let shown = |x: &DeclId| program.display_beside(*x, interfaces);
                let shown: Vec<String> = interfaces.iter().map(shown).collect();
                let quoted: Vec<String> = shown.iter().map(|x| format!("'{x}'")).collect();
                let all = match &quoted[..] {
                    [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
                    _ => quoted.concat(),
                };
                let (name, first) = (text(name), shown.first().cloned().unwrap_or_default());
                match by {
                    Qualifier::Type => format!(
                        "type '{owner}' impl {all}, which each declare '{name}' — type-qualified \
                         '{owner}.{name}(...)' is ambiguous; qualify by interface, e.g. \
                         '{first}.{name}(...)'"
                    ),
                    Qualifier::Nothing => format!(
                        "bare same-owner call '{name}(...)' is ambiguous: type '{owner}' impl \
                         {all}, which each declare '{name}' — qualify by interface, e.g. \
                         '{first}.{name}(...)'"
                    ),
                    Qualifier::Param => format!(
                        "'{owner}.{name}' is ambiguous: bounds {} all declare '{name}' — qualify \
                         by the interface instead (e.g. `{first}.{name}(...)`)",
                        shown.join(", ")
                    ),
                }
            }
            Problem::NoBoundMember {
                param,
                bounds,
                name,
            } => {
                let (param, name) = (text(param), text(name));
                if bounds.is_empty() {
                    return format!(
                        "type parameter '{param}' has no interface bound, so '{param}.{name}' has \
                         nothing to dispatch through; add a `where {param}: SomeInterface` bound \
                         whose interface declares '{name}'"
                    );
                }
                let bounds: Vec<String> = bounds.iter().map(text).collect();
                format!(
                    "no interface bound of type parameter '{param}' ({}) declares function '{name}'",
                    bounds.join(", ")
                )
            }
            Problem::NoField { ty, name, .. } => {
                let name = text(name);
                match program.types.kind(*ty) {
                    TypeKind::Param(param) => {
                        let of = &program.types.params[*param];
                        format!("type parameter `{}` has no field '{name}'", text(&of.name))
                    }
                    TypeKind::Named(decl, _) => {
                        let of = text(&program.decls[*decl].name);
                        match program.type_decl(*decl).map(|x| &x.shape) {
                            Some(Shape::Struct { .. }) => {
                                format!("struct '{of}' has no field '{name}'")
                            }
                            Some(Shape::Enum { .. }) => format!(
                                "enum '{of}' has no field '{name}' (match on its variants instead)"
                            ),
                            Some(Shape::Interface { .. }) => {
                                format!("interface '{of}' has no field '{name}'")
                            }
                            _ if built_in(program, *decl) => {
                                format!("{} has no field '{name}'", program.display(*ty))
                            }
                            _ => format!("'{of}' has no field '{name}'"),
                        }
                    }
                    _ => format!("{} has no field '{name}'", program.display(*ty)),
                }
            }
            Problem::NoLiteralField { owner, name } => {
                format!("{owner} has no field '{}'", text(name))
            }
            Problem::NoParameter { name } => format!("no parameter named '{}'", text(name)),
            Problem::Refused(refusal) => refusal.message(program),
            Problem::Pattern(x) => x.message(program),
            Problem::Coverage(x) => x.message(program),
            Problem::Lack(x) => x.message(program),
            Problem::Uncallable(x) => x.message(program),
            Problem::Repeated(x) => x.message(),
            Problem::Unreached(x) => x.message(),
            Problem::Unchosen(x) => x.message(program),
            Problem::Useless(x) => x.message(),
            Problem::Unseen(x) => x.message(program),
            Problem::Misstart(x) => x.message().into(),
            Problem::Unbooted(x) => x.message(program),
            Problem::Cyclic(x) => x.message(program),
            Problem::NoApp { app, field } => format!(
                "`{app}.{}` reads an application field only when an entry boot returns `{app}`, \
                 and no `fn boot` in this project does; check the entry file that boots it",
                text(field)
            ),
            Problem::GroupBoot { called: None } => "`boot` in a `group` calls an entry's boot, \
                                                    such as `boot server.boot(Startup.new())`"
                .into(),
            Problem::GroupBoot { called: Some(x) } => format!(
                "`boot` in a `group` calls an entry's boot, the `fn boot` of a file that defines \
                 `fn main`, such as `boot server.boot(Startup.new())`; `{x}` is not one"
            ),
            Problem::Miswritten(x) => x.message(),
            Problem::Unused(x) => x.message(program),
            Problem::Astray(x) => x.message(program),
            Problem::Unclosed(x) => x.message(),
            Problem::Mistested(x) => x.message(program),
            Problem::Misshapen(x) => x.message(program),
            Problem::Unproven(x) => x.message(program),
            Problem::Unworded(x) => x.message(),
            Problem::Unembedded(x) => x.message(),
            Problem::NotEmbedded(x) => x.message(),
            Problem::Underivable(x) => x.message(),
            Problem::Misdeclared(x) => x.message(program),
            Problem::DerivedOutOfScope { written, import } => {
                format!("`{written}` is not in scope — import `{import}`")
            }
            Problem::DerivedOther {
                written,
                ty,
                home,
                name,
                std,
            } => {
                let ty = program.text(*ty);
                let home = match home {
                    Some(home) => format!("`{home}`"),
                    None => "this file".to_string(),
                };
                let alias = std.rsplit("::").next().unwrap_or_default();
                format!(
                    "`derive {written} for {ty}`: `{written}` here is the interface {home} \
                     declares, and derive writes only std's `{name}` (`{std}`); to derive std's, \
                     write `derive {alias}.{name} for {ty}` with `import {std}`"
                )
            }
            Problem::ImportedFile { name, module } => format!(
                "`{name}` is a file that `{module}` imports, not an item it exports; import \
                 `{name}` directly"
            ),
            Problem::ValueCycle { kind, name, path } => {
                let name = program.text(*name);
                let held = path.iter().map(|(of, part)| match part {
                    Some(part) => format!("{}.{}", program.text(*of), program.text(*part)),
                    None => program.text(*of).to_string(),
                });
                let held: Vec<String> = held.collect();
                format!(
                    "{kind} '{name}' is defined in terms of itself ({} → {name})",
                    held.join(" → ")
                )
            }
            Problem::Incoherent(x) => x.message(program),
            Problem::Grows(x) => x.message(program),
            Problem::Nonconforming(x) => x.message(program),
            Problem::Endless(x) => x.message(),
            Problem::Idle(x) => x.message(),
            Problem::Misplaced(x) => x.message(),
            Problem::EndlessIterator { name, source } => format!(
                "`{name}` of an infinite iterator (`{source}`) never finishes; limit it with \
                 `Iter.take` or `Iter.take_while`"
            ),
            Problem::NotEveryVariant {
                name,
                owner,
                lacking,
            } => {
                let mut names: Vec<String> = lacking.iter().take(3).map(text).collect();
                if lacking.len() > 3 {
                    names.push(format!("{} more", lacking.len() - 3));
                }
                let have = if names.len() == 1 { "has" } else { "have" };
                format!(
                    "field '{}' is not in every variant of {}: {} {have} none",
                    text(name),
                    text(owner),
                    joined(&names)
                )
            }
            Problem::UnlikeFields {
                name,
                owner,
                left,
                right,
            } => {
                let owner = text(owner);
                format!(
                    "field '{}' is {} in {owner}.{} and {} in {owner}.{}, so reading it off a \
                     {owner} has no one type",
                    text(name),
                    program.display(left.0),
                    text(&left.1),
                    program.display(right.0),
                    text(&right.1)
                )
            }
            Problem::NotCallable { ty } => {
                format!("`{}` is not a function", program.display(*ty))
            }
            Problem::TypeNotCallable { name, interface } => {
                let what = if *interface { "an interface" } else { "a type" };
                format!("`{name}` is {what}, not a function")
            }
            Problem::UndefinedType { name } => format!("undefined type {name}"),
            Problem::UnqualifiedVariant {
                name,
                owners,
                fields,
            } => {
                let name = text(name);
                let spelled = if *fields { "{...}" } else { "" };
                let uses = owners.iter().map(|x| format!("'{}.{name}{spelled}'", text(x)));
                let uses: Vec<String> = uses.collect();
                let quoted: Vec<String> = owners.iter().map(|x| format!("'{}'", text(x))).collect();
                let both = if owners.len() == 2 { "both " } else { "" };
                let told = match &uses[..] {
                    [only] => format!("use {only}"),
                    [rest @ .., last] => format!(
                        "'{name}' is a variant of {both}{}, so use {} or {last}",
                        joined(&quoted),
                        rest.join(", ")
                    ),
                    [] => return format!("variant '{name}' must be qualified through its enum"),
                };
                format!("variant '{name}' must be qualified through its enum; {told}")
            }
            Problem::Ignored { ty } => format!(
                "non-final expression has type {}, but only Unit results can be ignored — write \
                 `_ = ...` if intentional, use `dbg ...` to inspect it, or move it to the end to \
                 return it",
                program.display(*ty)
            ),
            Problem::Elseless {
                ty,
                optional,
                dropped,
            } => {
                let ty = program.display(*ty);
                let a = match ty.starts_with(['A', 'E', 'I', 'O', 'U']) {
                    true => "an",
                    false => "a",
                };
                let tail = match (dropped, optional) {
                    (Some(write), _) => {
                        format!(", which this statement drops. {write}, or add an `else`")
                    }
                    (None, true) => format!(". Add `else None` to make the `if` {a} `{ty}`"),
                    (None, false) => ". Add an `else` to give the `if` a value".to_string(),
                };
                format!(
                    "an `if` without `else` is a statement, so its branch must be `Unit`; this \
                     branch is {a} `{ty}`{tail}"
                )
            }
            Problem::NotAnAppField { written } => format!(
                "`with` replaces an application field, such as `MyApp.logger`; `{written}` is not \
                 one"
            ),
            Problem::DeferWithoutCall => "`defer` requires a function call".to_string(),
            Problem::DeferredValue { ty } => {
                format!("`defer` call must return Unit, got {}", program.display(*ty))
            }
            Problem::CheckCount { got, piped } => {
                let tail = if *piped { " (counting the piped value)" } else { "" };
                format!("testing.check expects 1 argument, got {got}{tail}")
            }
            Problem::CheckTypeArgs { name } => {
                format!("`{name}` takes no type arguments: write `{name}(subject)`")
            }
            Problem::CheckNamed => "testing.check expects a positional argument".to_string(),
            Problem::VariantStage { name } => format!(
                "a pipe stage is a call: write the variant through its enum, as in `Enum.{}()`",
                text(name)
            ),
            Problem::TagIsInterface { name } => {
                let name = text(name);
                format!(
                    "'{name}' is a interface, not a typed-literal tag — a tag must be a type with \
                     an `impl Literal for {name}` block"
                )
            }
            Problem::NothingToUpdate => "a bare `..` has no value to update here".to_string(),
            Problem::DecimalExponent { written } => {
                format!("`{written}` is not a Decimal: an exponent is not allowed in a Decimal")
            }
            Problem::InexactFloat { written } => format!(
                "`{written}` is not a Float: a Float holds every whole number up to 2^53 and \
                 only some past it, and not this one"
            ),
            Problem::UnlikeEndpoints { start, end } => {
                let (start, end) = program.display_both(*start, *end);
                format!("range endpoints must have the same type, got {start} and {end}")
            }
            Problem::DeferCannotFail { function, ty } => format!(
                "`defer on error` runs only when `{}` fails, and it returns {}, which carries \
                 no failure; write `defer`",
                text(function),
                program.display(*ty)
            ),
            Problem::NeitherNamesEnum { op, name } => {
                let name = text(name);
                format!(
                    "neither operand of `{op}` names its enum; qualify one variant with the \
                     enum's name (write `E.{name}` for `.{name}`)"
                )
            }
            Problem::LoopWithoutState { ends: true, ty } => format!(
                "a stateless `Iter.loop` has state Unit, so its callback cannot end in {}",
                program.display(*ty)
            ),
            Problem::LoopWithoutState { ends: false, ty } => format!(
                "a stateless `Iter.loop` returns Unit, so `break` cannot give it {}",
                program.display(*ty)
            ),
            Problem::HashOfOwnEquality { ty } => format!(
                "`{}` has its own `Equatable`, so it cannot derive `Hashable`",
                text(ty)
            ),
            Problem::ByteRange { written } => {
                format!("`{written}` does not fit in a Byte (0 to 255)")
            }
            Problem::SignedByte => {
                "a Byte literal has no sign: write `0` for `-0`".to_string()
            }
            Problem::NotAssertable { what, ty } => format!(
                "{what} expects Bool, Result, Option, or Assertable, got {}",
                program.display(*ty)
            ),
            Problem::StageParam { name, stage, line } => format!(
                "'{}' is the parameter of the `{stage}` stage on line {line}, whose body ends at \
                 the next `|>`",
                text(name)
            ),
            Problem::NoVariantField {
                owner,
                variant,
                name,
            } => format!(
                "no field '{}' on variant {} of enum {}",
                text(name),
                text(variant),
                text(owner)
            ),
            Problem::MissingField { name, owner } => {
                format!("missing field '{}' of {owner}", text(name))
            }
            Problem::VariantWithoutEnum { name, place } => {
                let name = text(name);
                match place {
                    Asked::Nothing => format!(
                        ".{name} requires a determinable enum type at this position; annotate the \
                         binding or qualify the variant"
                    ),
                    Asked::Open => format!(
                        ".{name} cannot be resolved here: nothing at this position determines its \
                         enum"
                    ),
                    Asked::Type(ty) => format!(
                        ".{name} resolves only to enum variants, but the expected type at this \
                         position is {}",
                        program.display(*ty)
                    ),
                }
            }
            Problem::NoVariant { owner, name } => {
                format!("no variant '{}' on enum {}", text(name), text(owner))
            }
            Problem::ArgumentCount {
                least,
                most,
                got,
                missing,
                piped,
                ..
            } => {
                let s = if *most == 1 { "" } else { "s" };
                let takes = match least == most {
                    true => format!("{most} argument{s}"),
                    false => format!("{least} to {most} arguments"),
                };
                let missing = missing.as_ref().map(|x| format!(": missing {x}"));
                let tail = match piped {
                    true => " (counting the piped value)".to_string(),
                    false => missing.unwrap_or_default(),
                };
                format!("expected {takes}, got {got}{tail}")
            }
            Problem::MissingArgument(x) if x.at.is_some() => format!("missing {}", x.label()),
            Problem::MissingArgument(x) => {
                let name = &x.text;
                let mut out = format!("missing argument for parameter '{name}'");
                if let Some(skipped) = &x.skipped {
                    let _ = write!(
                        out,
                        "; positional arguments fill parameters in order and cannot skip the \
                         defaulted '{skipped}', so pass this one by name ({name}: ...)"
                    );
                }
                out
            }
            Problem::FilledTwice { name } => {
                format!("parameter '{}' already has a value", text(name))
            }
            Problem::NotSpreadable { into, ty, bare } => {
                let ty = program.display(*ty);
                if *bare {
                    return format!("{into} spread `..` requires a {into}, got {ty}");
                }
                let needs = match *into {
                    "struct" => "a struct".to_string(),
                    "map" => "a map".to_string(),
                    _ => format!("an Iter of the {into}'s elements"),
                };
                format!("{into} spread `..` requires {needs}, got {ty}")
            }
            Problem::TagIsBinding { tag } => {
                let tag = text(tag);
                format!(
                    "'{tag}' is a binding, not a typed-literal tag — a tag must be a type with \
                     an `impl Literal for {tag}` block"
                )
            }
            Problem::NoLiteralTag { tag, shape } => {
                let tag = text(tag);
                format!(
                    "tag '{tag}' is not in scope — a typed literal {shape} requires `{tag}` to be \
                     a type with an `impl Literal for {tag}` block"
                )
            }
            Problem::RouteParams(why) => format!(
                "a route's parameters are read from its path and written into links as text: {why}"
            ),
            Problem::TwoLiteralHandlers {
                name,
                interface,
                line,
            } => {
                let name = text(name);
                let (rival, remedy) = match interface {
                    Some(of) => {
                        let of = format!("`impl {} for {name}`", text(of));
                        (
                            format!("{of} also declares `from_fragments`, at line {line}"),
                            format!("rename one of them, or drop {of}"),
                        )
                    }
                    None => (
                        format!(
                            "`{name}.from_fragments` also names the type function declared at \
                             line {line}"
                        ),
                        format!("move one of them out of `impl {name}` or rename it"),
                    ),
                };
                format!(
                    "typed literal '{name}\"...\"' is ambiguous: {rival}, and a typed literal has no \
                     way to say which one it means — {remedy}"
                )
            }
            Problem::NoLiteralHandler { name } => {
                let name = text(name);
                format!(
                    "type '{name}' has no typed-literal handler — write `impl Literal for {name}` \
                     with `fn from_fragments(fragments: List<Fragment<I>>) -> R`"
                )
            }
            Problem::TryOfPlain { ty } => format!(
                "`try` requires a Result or Option, got {}",
                program.display(*ty)
            ),
            Problem::MustOfPlain { value, ty } => format!(
                "`must` unwraps a Result or an Option, and `{value}` is {}",
                program.display(*ty)
            ),
            Problem::BadExit(x) => x.message(program),
            Problem::Aside(x) => x.message(program),
            Problem::Undecided { name, how } => {
                let name = text(name);
                match how {
                    Undecided::Value => format!(
                        "binding '{name}' type is not locally determined: it has unsolved type \
                         parameter(s) — add an annotation (`{name}: T = …`) or a type argument \
                         (`f<T>(…)`)"
                    ),
                    Undecided::Destructured => format!(
                        "binding '{name}' type is not locally determined: it has unsolved type \
                         parameter(s) — give the call a type argument (`f<T>(…)`) or annotate \
                         the matched value (`v: T = …`)"
                    ),
                    Undecided::Alone => format!(
                        "the type of '{name}' is not determined: nothing fixes the type the \
                         pattern binds it to — annotate the matched value (`v: T = …`) or give a \
                         call a type argument (`f<T>(…)`)"
                    ),
                }
            }
            Problem::UndecidedArguments { of, open, all } => {
                let (one, many) = match open.len() {
                    1 => ("", "is"),
                    _ => ("s", "are"),
                };
                let all: Vec<String> = all.iter().map(text).collect();
                format!(
                    "the type argument{one} {} of `{of}` {many} not determined: annotate the \
                     value passed in, or give the call its type arguments, as in `{of}<{}>(…)`",
                    joined(&open.iter().map(text).collect::<Vec<_>>()),
                    all.join(", ")
                )
            }
            Problem::UndecidedItems {
                literal, ty, fill, ..
            } => format!(
                "the element type of `{literal}` is not determined: annotate it, as in \
                 `xs: {} = {literal}` with {} filled in, or pass a typed value",
                program.display(*ty),
                joined(&fill.iter().map(text).collect::<Vec<_>>())
            ),
            Problem::UndecidedPayload { op } => format!(
                "the type this `{op}` unwraps to is not determined: annotate the value it \
                 unwraps (`v: T = …`) or give a call a type argument (`f<T>(…)`)"
            ),
            Problem::NameCase {
                what, name, case, ..
            } => {
                let case = match case {
                    Case::Snake => "must be snake_case",
                    Case::Pascal => "must be PascalCase",
                    Case::PascalParts => "must use PascalCase segments",
                };
                format!("{what} \"{name}\" {case}")
            }
            Problem::MissingQuestionMark { name } => {
                format!("a function that returns Bool is named with a `?`: `{name}` is `{name}?`")
            }
            Problem::StrayFunctionMark { name, ret } => format!(
                "only a function that returns Bool is named with a `?`, and `{name}` is a function \
                 that returns `{}`",
                program.display(*ret)
            ),
            Problem::StrayQuestionMark { name, what, ty } => {
                let what = what.strip_suffix(" name").unwrap_or(what);
                let article = match what.starts_with(['a', 'e', 'i', 'u']) {
                    true => "an",
                    false => "a",
                };
                let of = ty.map(|x| format!(" of type `{}`", program.display(x)));
                format!(
                    "a name ends in `?` only when it holds a Bool or a function that returns \
                     Bool, and `{name}` is {article} {what}{}",
                    of.unwrap_or_default()
                )
            }
            Problem::UnusedTypeParam { name, function } => format!(
                "type parameter `{}` is not used in the signature of `{}`, so no call can \
                 determine it",
                text(name),
                text(function)
            ),
            Problem::LateImport { path, of_file } => {
                let place = match of_file {
                    true => "the file",
                    false => "this block",
                };
                format!(
                    "imports must appear at the top of {place} — '{path}' came after another \
                     statement"
                )
            }
            Problem::LooseStatement { what, .. } => {
                let rule = match what.ends_with("binding") {
                    true => "a file binds a value only with `once`",
                    false => "a file holds declarations, and code runs inside a function",
                };
                format!("{what} cannot be written at file level: {rule}")
            }
            Problem::LooseWith => "a `with` statement belongs in a block, such as a function \
                                   body: it replaces the field until that block ends"
                .into(),
            Problem::NamesNothing { name, what } => {
                let name = text(name);
                let value = match *what {
                    "unreachable" => "unreachable \"...\"",
                    what => what,
                };
                format!(
                    "cannot infer a type for '{name}' from `{what}`: annotate the binding \
                     (`{name}: T = {value}`)"
                )
            }
            Problem::Uninstantiated { name, params } => {
                let params: Vec<String> = params.iter().map(text).collect();
                let (params, last) = (params.join(", "), name.rsplit('.').next());
                let builds = last.is_some_and(|x| x.starts_with(|x: char| x.is_ascii_uppercase()));
                let start = format!("cannot infer type parameter {params} of generic");
                match builds {
                    true => format!(
                        "{start} constructor '{name}' used as a value: nothing here gives it a \
                         function type; annotate the binding its results flow into (`xs: \
                         List<Option<Int>> = Iter.map(ns, Some) |> Iter.to_list()`) or the \
                         function (`f: (Int) -> Option<Int> = Some`)"
                    ),
                    false => format!(
                        "{start} function '{name}' used as a value: nothing here gives it a \
                         function type; annotate one (`f: (Int) -> Int = {name}`) or pass it \
                         where a function type is expected"
                    ),
                }
            }
            Problem::TakesNothing { ty, count } => format!(
                "this lambda takes no parameters, but a {} takes {count} parameter{}",
                program.display(*ty),
                if *count == 1 { "" } else { "s" }
            ),
            Problem::Refutable { place } => match place {
                Matched::Param => "refutable pattern in parameter; bind the parameter and use a \
                                   `case` in the body"
                    .to_string(),
                Matched::Row => "a `subtests` pattern must match every row; bind it with a name \
                                 or an irrefutable pattern and match it in the body"
                    .to_string(),
                Matched::Context => "a test's pattern must match every setup value; bind it with a \
                                     name or an irrefutable pattern and match it in the body"
                    .to_string(),
            },
            Problem::NoFallback => "this pattern has no single payload a fallback could stand in \
                                    for; every path through `else` must return, break or continue"
                .to_string(),
            Problem::RowsOfNothing { ty } => format!(
                "`subtests` runs its body once per element of what it is given, which must be \
                 something `Iter` accepts, such as a List, a Range or an Iter; got {}",
                program.display(*ty)
            ),
            Problem::RowsUndecided { ty } => format!(
                "the type of the rows of `subtests` is not determined: {}",
                program.display(*ty)
            ),
            Problem::NestedRows => "`subtests` cannot be written inside another `subtests` body: \
                                    each row of the outer statement is one case"
                .to_string(),
            Problem::TryCannotLeave { from, ty } => {
                let (from, other) = match from {
                    Item::Option => ("an Option", Item::Result),
                    _ => ("a Result", Item::Option),
                };
                let into = match program.types.kind(*ty) {
                    TypeKind::Named(decl, _) => program.known.is(*decl, other),
                    _ => false,
                };
                let ty = program.display(*ty);
                match into {
                    true => format!(
                        "`try` on {from} cannot propagate out of a function returning {ty}: the \
                         enclosing function must return {from}"
                    ),
                    false => format!(
                        "`try` cannot propagate {from} out of a function returning {ty}: the \
                         enclosing function must return a Result or an Option"
                    ),
                }
            }
            Problem::NotAStruct { ty, base, opaque } => {
                let shape = match program.types.kind(*ty) {
                    TypeKind::Named(decl, _) => program.type_decl(*decl).map(|x| &x.shape),
                    _ => None,
                };
                let what = match shape {
                    Some(Shape::Enum { .. }) => "an enum".to_string(),
                    Some(Shape::Distinct { .. }) => "a distinct type".to_string(),
                    Some(Shape::Interface { .. }) => "an interface".to_string(),
                    Some(Shape::Subtype { .. }) => {
                        format!("a subtype of {}", program.display(*base))
                    }
                    // One with parameters is a type over another.
                    _ if *opaque => "a distinct type".to_string(),
                    _ => "a built-in type".to_string(),
                };
                let shown = match shape {
                    Some(Shape::Host) => program.display_decl(*ty),
                    _ => program.display(*ty),
                };
                format!("`{shown}` is {what}, not a struct, so a struct literal cannot build it")
            }
            Problem::NotNumeric { ty } => format!(
                "unary - operand must be numeric, got {}",
                program.display(*ty)
            ),
            Problem::UnlikeOperands { op, left, right } => {
                let (left, right) = program.display_both(*left, *right);
                format!("`{op}` needs two values of one type, and these are {left} and {right}")
            }
            Problem::NoOperatorFits {
                interface,
                op,
                left,
                right,
            } => format!(
                "no matching {} impl for {} {op} {}",
                text(interface),
                program.display(*left),
                program.display(*right)
            ),
            Problem::NoOperator { interface, ty, op }
                if matches!(program.types.kind(*ty), TypeKind::Param(_)) => {
                let interface = text(interface);
                format!(
                    "type parameter {} cannot use `{op}` without {} {interface} bound",
                    program.display(*ty),
                    article(&interface)
                )
            }
            Problem::NoOperator { interface, ty, op } => format!(
                "binary {op} operands must use a left-hand type that implements {}, got {}",
                text(interface),
                program.display(*ty)
            ),
            Problem::UncheckedOperand {
                op,
                shifts,
                want,
                operand,
            } => operand.message(program, op, *shifts, &program.display(*want)),
            Problem::NotAStage { name } => match name {
                Some(name) => format!("a pipe stage is a call: write `{name}()`"),
                None => "a pipe stage is a call, such as `f()`, or a keyword stage (`dbg`, `if`, \
                         `case`, `then`)"
                    .to_string(),
            },
            Problem::BadTemplate { message, .. } => message.to_string(),
            Problem::Unshown(x) => x.message(program),
            Problem::AlreadyDefined { name, prior } => format!(
                "'{}' is already defined in this scope as a {}",
                text(name),
                prior
            ),
            Problem::ReservedName { name, kind } => {
                let name = text(name);
                let (a, what, renamed) = match kind {
                    DeclKind::Struct => ("a", "struct", format!("struct My{name}")),
                    DeclKind::Enum => ("an", "enum", format!("enum My{name}")),
                    DeclKind::Interface => ("an", "interface", format!("interface My{name}")),
                    DeclKind::Alias => ("a", "typealias", format!("typealias My{name} ...")),
                    _ => ("a", "distinct type", format!("type My{name} ...")),
                };
                format!(
                    "type name '{name}' is reserved by the language and cannot be redeclared as \
                     {a} {what}; pick a different name (e.g. `{renamed}`)"
                )
            }
            Problem::ImportNameTaken {
                name,
                prior,
                line,
                path,
            } => format!(
                "'{}' is already defined in this scope as a {} on line {line}, so `import {path}` cannot bind it",
                text(name),
                prior
            ),
            Problem::ModuleImportedTwice { name, line, first } => format!(
                "'{}' is already imported on line {line} from {first}; two imports cannot bind one name",
                text(name)
            ),
            Problem::NameImportedTwice { name, line } => format!(
                "'{}' is already imported on line {line} from another file; two imports cannot bind one name",
                text(name)
            ),
            Problem::NoPackage { name, why } => format!("no module `{name}`: {why}"),
            Problem::NoSuchModule {
                path,
                missing,
                way,
                lacks,
            } => match missing {
                Missing::Std => {
                    let file = path.strip_prefix("std::").unwrap_or(path).replace("::", "/");
                    format!("no module `{path}`: the standard library has no {file}.nomi")
                }
                Missing::Program | Missing::Own => {
                    let leaf = path.rsplit("::").next().unwrap_or(path);
                    let mut out = format!("no module `{path}`: no file {leaf}.nomi");
                    match way.as_deref() {
                        None => {}
                        Some("") => out += " in this file's directory",
                        Some(way) => out += &format!(" in {way}"),
                    }
                    if let Some(lacks) = lacks {
                        out += ", and ";
                        out += lacks;
                    }
                    out
                }
                Missing::Dependency => {
                    let (package, file) = path.split_once("::").unwrap_or((path, path));
                    let file = file.replace("::", "/");
                    format!("no module `{path}`: package `{package}` has no file {file}.nomi")
                }
                Missing::Root => {
                    format!("`{path}` is a package, not a file; an import names a file in it")
                }
                Missing::Package => {
                    format!("`{path}` is another package's directory: it holds a nomi.toml")
                }
            },
            Problem::NoExportedName { module, name } => {
                format!("file '{module}' has no exported name '{name}'")
            }
            Problem::VariantImportedDirectly {
                module,
                variant,
                owner,
            } => {
                let variant = text(variant);
                let help = owner.map_or(String::new(), |owner| {
                    let owner = program.text(owner);
                    format!(
                        " — use 'import {module}.{owner}.{{{variant}}}' to lift specific variants, \
                         or 'import {module}.{{{owner}}}' and qualify as '{owner}.{variant}'"
                    )
                });
                format!("cannot import variant '{variant}' directly{help}")
            }
            Problem::DuplicateMember {
                owner,
                member,
                line,
            } => format!(
                "duplicate qualified member '{}.{}' (first declared at line {line})",
                text(owner),
                text(member)
            ),
            Problem::UndefinedInterface { name } => {
                format!("impl block: undefined interface '{name}'")
            }
            Problem::NotAnInterface { name } => {
                format!("impl block: '{}' is not an interface", text(name))
            }
            Problem::UnknownType { name } => format!("unknown type \"{name}\""),
            Problem::TypeArgCount {
                name,
                required,
                most,
                got,
            } => {
                if required == most {
                    let unit = if *most == 1 { "argument" } else { "arguments" };
                    format!("`{name}` expects {most} type {unit}, got {got}")
                } else {
                    format!("`{name}` expects {required} to {most} type arguments, got {got}")
                }
            }
            Problem::CallTypeArgCount {
                least,
                most,
                or_one,
                got,
            } => {
                let want = match (or_one, least == most) {
                    (true, _) => format!("1 or {most}"),
                    (_, true) => most.to_string(),
                    _ => format!("{least} to {most}"),
                };
                format!("expected {want} type argument(s), got {got}")
            }
            Problem::BareReceiver { name, params, .. } => {
                let most = params.len();
                let unit = if most == 1 { "argument" } else { "arguments" };
                format!("`{name}` expects {most} type {unit}, got 0")
            }
            Problem::UnsaidParam {
                name,
                owner,
                function,
            } => format!(
                "`{}` is `{}`'s type parameter, and `{}`'s signature does not determine it",
                text(name),
                text(owner),
                text(function)
            ),
            Problem::AliasNeedsArgs { name, params } => {
                let names: Vec<&str> = params.iter().map(|&p| program.text(p)).collect();
                let s = if params.len() == 1 { "" } else { "s" };
                format!(
                    "typealias {0} takes {1} type argument{s}: write `{0}<{2}>`",
                    text(name),
                    params.len(),
                    names.join(", ")
                )
            }
            Problem::PartialOfNoStruct { ty } => {
                let ty = program.display(*ty);
                format!(
                    "Partial<{ty}> is invalid: `{ty}` is not a struct, so it has no fields to patch"
                )
            }
            Problem::SelfOutsideInterface => {
                "`self` is a type only in an interface's signatures".to_string()
            }
            Problem::DuplicateRecordField { name } => {
                format!("duplicate field '{}' in anon struct type", text(name))
            }
            Problem::NotJoinable { ty } => format!(
                "`and` joins interfaces or subtypes, and {} is neither",
                program.display(*ty)
            ),
            Problem::IntersectionOfTwoBases {
                ty,
                base,
                first,
                first_base,
            } => {
                let show = |ty: &TypeId| program.display(*ty);
                let (base, first_base) = (show(base), show(first_base));
                format!(
                    "`and` intersects subtypes of one type, and {} is {} {base} where {} is {} {first_base}",
                    show(ty),
                    article_for(&base),
                    show(first),
                    article_for(&first_base),
                )
            }
            Problem::ParamNeedsType { name } => {
                format!("parameter '{}' needs a type annotation", text(name))
            }
            Problem::UntypedParam { name, .. } => {
                format!("cannot infer type for parameter {}", text(name))
            }
            Problem::UntypedValue { value } => format!("cannot infer type for `{value}`"),
            Problem::WhereNamesUnknown { context, name } => format!(
                "{context}: `where` names unknown type variable `{}`",
                text(name)
            ),
            Problem::WhereSelfOutsideDefault { context } => format!(
                "{context}: `where self` is only allowed on an interface's default function"
            ),
            Problem::WhereBoundNotInterface { context, name, ty } => format!(
                "{context}: `where {}: ...` bound must be an interface, got {}",
                text(name),
                program.display(*ty)
            ),
            Problem::EmbedsInterface { name } => {
                let name = text(name);
                format!(
                    "embeds requires a struct or distinct type, got interface {name}; for an \
                     interface-typed payload use a single-payload variant: `Name {name}`"
                )
            }
            Problem::DefaultNamesParam { name } => format!(
                "a type parameter's default can't name a type parameter (`{}`)",
                text(name)
            ),
            Problem::FunctionParamDefault { name } => format!(
                "a function's type parameter can't have a default; a call infers `{}`",
                text(name)
            ),
            Problem::PatternNeedsType { shape } => {
                format!("{shape} parameter needs a type annotation")
            }
            Problem::PatternNeedsArgs { shape } => format!(
                "generic {shape} parameter needs a type annotation to pin its type arguments"
            ),
            Problem::DefaultWithoutBody { function, host } => {
                let what = if *host {
                    "a host-backed (`extern`) default"
                } else {
                    "a required function"
                };
                format!(
                    "interface function '{}': a default parameter value is only allowed on a \
                     default function with a Nomi body, not on {what}",
                    text(function)
                )
            }
            Problem::WhereSelfWithoutBody { function, host } => {
                let what = if *host {
                    "a host-backed function"
                } else {
                    "a required function"
                };
                format!(
                    "interface function '{0}': `where self` is only allowed on a default \
                     function, and '{0}' is {what}",
                    text(function)
                )
            }
            Problem::EndlessDefault {
                owner,
                param,
                through,
            } => {
                let (owner, param) = (text(owner), text(param));
                match through {
                    None => format!(
                        "`{owner}`'s default for `{param}` names `{owner}` itself, which would \
                         never end; write the argument where `{owner}` is used"
                    ),
                    Some(other) => format!(
                        "`{owner}`'s default for `{param}` names `{0}`, whose default names \
                         `{owner}` again, which would never end; write the argument where `{0}` \
                         is used",
                        text(other)
                    ),
                }
            }
            Problem::LongChain { name } => {
                let name = program.text(*name);
                format!("type '{name}' leads to what it stands for through a chain of too many others")
            }
            Problem::AliasCycle { path } => {
                self.cycle(program, "typealias", "refers to itself", path)
            }
            Problem::TypeCycle { path, .. } => {
                self.cycle(program, "type", "is defined in terms of itself", path)
            }
        }
    }

    fn cycle(&self, program: &Program, what: &str, says: &str, path: &[Name]) -> String {
        let names: Vec<&str> = path.iter().map(|&x| program.text(x)).collect();
        let first = names.first().copied().unwrap_or_default();
        let mut out = format!("{what} '{first}' {says}");
        if names.len() > 2 {
            out.push_str(&format!(" ({})", names.join(" → ")));
        }
        out
    }
}

/// `a` or `an`, by the first sound of a type's name.
pub fn article_for(name: &str) -> &'static str {
    let you = ["Uni", "Uu", "Ur", "Us", "Ut", "Eu"];
    if !you.iter().any(|x| name.starts_with(x)) && name.starts_with(['A', 'E', 'I', 'O', 'U']) {
        "an"
    } else {
        "a"
    }
}
