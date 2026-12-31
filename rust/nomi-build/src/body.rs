//! A checked body: the tree the builder lowers.
//!
//! It keeps the shape of the text, since a debugger and a report show the
//! program as it was written. What the text leaves out is written in it:
//! what each name means, each expression's type, the function a call
//! reaches, the order its arguments are evaluated in, and each conversion.
//! Nothing in it is a name to look up or a rule to apply again. And nothing
//! in it is about the IR: it says that a value is seen as an interface, not
//! how that is held.

use std::rc::Rc;

use crate::input::{FileId, FnId, OnceId, Point, Span, Str, Ty, TypeId};

/// A name the body binds: a parameter, a binding or a pattern's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LocalId(pub u32);

#[derive(Clone, Debug)]
pub struct Local {
    pub name: Str,
    pub ty: Ty,
    /// Where the name is written.
    pub pos: Point,
}

/// A part of the text a name can be seen in.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub span: Span,
    /// Of a function in a body, where its own name is. The text does not say
    /// where another name bound right in it, a parameter, ends.
    pub name: Option<Point>,
    /// It is the whole of a value no function is around: it ends only the
    /// names of the functions in it.
    pub alone: bool,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub file: FileId,
    pub locals: Vec<Local>,
    pub params: Vec<BodyParam>,
    pub block: Block,
    /// What a test runs before its own statements.
    pub before: Vec<Before>,
    /// The parts of the text a name can be seen in: the function, and each
    /// block, function and arm in it. A debugger shows a name to the end of
    /// the smallest that holds it.
    pub scopes: Vec<Seen>,
    /// It is a test in the comment of a declaration.
    pub in_comment: bool,
    /// The checker made it, or it is an expansion's: it has no statements a
    /// debugger stops at.
    pub made: bool,
}

/// What a load checks a subtype with: the value of a literal, or the rules of
/// a type tried on one.
#[derive(Clone, Debug)]
pub struct Site {
    pub name: Str,
    pub pos: Point,
    /// The literal. The declaration of a generic subtype has none, and its
    /// check is given a value.
    pub value: Option<Expr>,
    pub check: Check,
    pub body: Rc<Body>,
}

#[derive(Clone, Copy, Debug)]
pub enum Check {
    /// The value is only worked out, as one of this type.
    Reads(Ty),
    /// The value is held to the rules of this type.
    Rules(Ty),
}

#[derive(Clone, Debug)]
pub struct BodyParam {
    pub local: LocalId,
    pub pattern: Option<Pattern>,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub pos: Point,
    pub stmts: Vec<Stmt>,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub pos: Point,
    /// Where a debugger stops for it. Absent for one no text wrote.
    pub mark: Option<Point>,
    pub kind: StmtKind,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    /// A value, dropped unless it is the block's last.
    Expr(Expr),
    Bind(Bind),
    /// `pattern = value`, with the block or the arms of its `else`.
    Match(Box<MatchBind>),
    /// `defer call`, `defer on Err call`
    Defer {
        call: Expr,
        on_error: bool,
    },
    /// `with App.field = value`
    With {
        field: Str,
        value: Expr,
    },
    /// `assert pattern = value`
    AssertMatch(Box<AssertMatch>),
    Subtests(Box<Subtests>),
    /// `fn name(...)` inside a body.
    Func(LocalId, Rc<Lambda>),
    /// A declaration, which does nothing when it is reached.
    Nothing,
}

#[derive(Clone, Debug)]
pub struct Bind {
    /// Absent for `_ = value` and `_name = value`.
    pub local: Option<LocalId>,
    /// The type of the name, which an annotation may make another than the
    /// value's.
    pub ty: Ty,
    pub annotated: bool,
    pub value: Expr,
    /// The text of each part of the pipe its value is, when an assertion
    /// about the name shows what each answered.
    pub stages: Vec<Str>,
}

#[derive(Clone, Debug)]
pub struct MatchBind {
    pub pattern: Pattern,
    pub value: Expr,
    pub otherwise: Option<(Point, Otherwise)>,
    /// The `else` may answer the value the pattern would have read.
    pub falls_back: bool,
}

#[derive(Clone, Debug)]
pub enum Otherwise {
    Block(Expr),
    Arms(Vec<Arm>),
}

#[derive(Clone, Debug)]
pub struct Expr {
    /// Where a report about it points: an operator, the parenthesis of a
    /// call.
    pub pos: Point,
    /// All of its text, when it has any.
    pub span: Option<Span>,
    pub ty: Ty,
    /// What the place it is in makes of its value, first to last.
    pub steps: Vec<Step>,
    /// How the report of an assertion it is in shows it.
    pub shown: Option<Rc<Shown>>,
    pub kind: ExprKind,
}

#[derive(Clone, Debug)]
pub struct Shown {
    pub text: Str,
    pub form: Form,
    /// The text of the assertion before and after it, for one too long to
    /// show there.
    pub around: Option<(Str, Str)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Value,
    /// Its text says its value.
    Literal,
    /// A function or a block, which a report does not show.
    Silent,
}

/// A conversion the text does not write.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// A collection seen as an `Iter` of its elements.
    View(Ty),
    /// A value seen as one of an interface, or a value whose parts are.
    As(Ty),
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Unit,
    Bool(bool),
    Int(i64),
    /// An Int past `i64`, in base 10.
    BigInt(Str),
    Byte(u8),
    Float(f64),
    /// As it is written.
    Decimal(Str),
    Text(Str),
    /// The files an `embed` names, as a list of what each is.
    Embedded(Vec<Embedded>),
    /// The value of a `type` with no inner type.
    Marker(TypeId),
    /// The name of this type, as a `Type<T>`.
    Witness(Ty),
    Interp(Vec<Part>),
    Local(LocalId),
    /// A generic function of the body's, at these types.
    Instance(LocalId, Vec<(Str, Ty)>),
    /// `old`: the field's value before the update around it.
    Old,
    Once(OnceId),
    /// An app field.
    App(Str),
    /// A module's function used as a value.
    Func(Callee),
    /// What else a name used as a function calls or makes: a type's
    /// function, a variant, a function that has defaults to fill.
    Forward(Rc<Forward>),
    /// A function by its bare name. A lambda is given its value by what is
    /// around it, as it is a local's.
    Outer(Str, Box<Expr>),
    /// `Tag"text"`
    Literal(Rc<Literal>),
    /// Whether a value meets the rule of a subtype.
    Rule(Box<Expr>, Box<Expr>),
    Group(Box<Expr>),
    /// `Html"…"`: the call that makes it.
    Tagged(Box<Expr>),
    Block(Block),
    If(Box<If>),
    Case(Box<Case>),
    Lambda(Rc<Lambda>),
    Not(Box<Expr>),
    Negate(Box<Expr>),
    BitNot(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    /// An operator the machine has.
    Arith(ArithOp, Box<Expr>, Box<Expr>),
    /// `<>` and `+` of two strings.
    Join(Box<Expr>, Box<Expr>),
    /// An operator an impl answers, and what its answer is used for.
    Operator(OperatorUse, Callee, Box<Expr>, Box<Expr>),
    /// By value: structural equality, or the order of numbers and strings. The
    /// type is the one the two are compared as, the wider of theirs.
    Compare(CompareOp, Ty, Box<Expr>, Box<Expr>),
    /// `value is pattern`
    Is(Box<Expr>, Box<Pattern>),
    Call(Box<Call>),
    /// A value of a struct, a variant or a `type`.
    Make(Box<Make>),
    /// `{base .. field: value}`
    Update(Box<Update>),
    Field(Box<Expr>, FieldRead),
    Tuple(Vec<Expr>),
    /// The fields as written.
    Record(Vec<(Str, Expr)>),
    List(Seqs),
    Vector(Seqs),
    Set(Seqs),
    /// The entries, and the maps spread in it, each before the entry of the
    /// index with it.
    /// The entries, the maps spread in it, each before the entry of the index
    /// with it, and the `Option` a lookup in it answers.
    Map(Vec<(Expr, Expr)>, Vec<(usize, Expr)>, Ty),
    Range(Option<Box<Expr>>, Option<Box<Expr>>, bool),
    /// `x in xs`: the value, and the call, which reads it as
    /// [`ExprKind::Looked`].
    In(Box<Expr>, Box<Expr>),
    Looked,
    /// The value a pipe passes to the stage that starts at the point, and
    /// its text.
    Piped(Box<Expr>, Str, Point),
    /// A pipe, as the call or the expression it means: its first argument is
    /// the [`ExprKind::Piped`] value. It keeps the stage's text and its
    /// start, for a debugger, which shows the whole pipe a stage at a time.
    Pipe(Box<Expr>, Str, Point),
    /// `value |> tap(f)`: the value, a name for it, and the call.
    Tap(Box<Expr>, LocalId, Box<Expr>),
    /// The value, the place of the whole expression, its text, and the
    /// `From` function that makes the error the function answers of it.
    Try(Box<Expr>, Point, Str, Option<Box<Callee>>),
    Must(Box<Expr>, Str),
    Dbg(Box<Expr>, Str),
    /// `value: Type`
    Ascribe(Box<Expr>),
    /// `concurrent scope -> …`
    Concurrent(LocalId, Block),
    /// What is made reads the value by a name that holds it.
    Held(LocalId, Box<Expr>, Box<Make>),
    Assert(Box<Assertion>),
    Todo(Str),
    Unreachable(Str),
    /// The second, once the first is worked out: a value piped into a `todo`.
    After(Box<Expr>, Box<Expr>),
    Return(Option<Box<Expr>>),
    Break(Option<Box<Expr>>),
    Continue,
}

#[derive(Clone, Debug)]
pub enum Part {
    Text(Str),
    Hole(Expr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArithOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    /// The exact answer's low 64 bits.
    WrapAdd,
    WrapSub,
    WrapMul,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatorUse {
    /// The answer is the value.
    Value,
    /// `Equatable.equal?`'s, or its opposite.
    Equal(CompareOp),
    /// `Comparable.compare`'s order.
    Rank(CompareOp),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug)]
pub struct If {
    pub cond: Cond,
    pub then: Expr,
    pub otherwise: Option<Expr>,
}

#[derive(Clone, Debug)]
pub enum Cond {
    Holds(Expr),
    /// `if pattern = value`
    Matches(Pattern, Expr),
}

#[derive(Clone, Debug)]
pub struct Case {
    /// Absent for a `case` whose arms are conditions.
    pub subject: Option<Expr>,
    pub arms: Vec<Arm>,
}

#[derive(Clone, Debug)]
pub struct Arm {
    pub test: Test,
    pub guard: Option<Expr>,
    pub body: Expr,
}

#[derive(Clone, Debug)]
pub enum Test {
    Pattern(Pattern),
    Holds(Expr),
    /// `_` where the arms are conditions.
    Always(Point),
}

#[derive(Clone, Debug)]
pub struct Pattern {
    pub pos: Point,
    pub ty: Ty,
    /// It matches every value of its type.
    pub always: bool,
    pub kind: PatternKind,
}

#[derive(Clone, Debug)]
pub enum PatternKind {
    Any,
    Name(Option<LocalId>),
    Literal(Expr),
    Variant {
        decl: TypeId,
        variant: Str,
        /// `Circle(r)`
        payload: Option<Box<Pattern>>,
        /// `Rect{w, h}`
        fields: Option<Vec<(Str, Pattern)>>,
        /// `Rect whole`
        whole: Option<LocalId>,
    },
    Tuple(Vec<Pattern>),
    Struct(TypeId, Vec<(Str, Pattern)>),
    Record(Vec<(Str, Pattern)>),
    /// What a `type` wraps.
    Wrapper(Box<Pattern>),
    /// A value that has the rules of this subtype.
    Rule(Ty, Box<Pattern>),
    List {
        heads: Vec<Pattern>,
        /// The pattern of `..`, `Any` for a bare one.
        rest: Option<Box<Pattern>>,
        tails: Vec<Pattern>,
    },
    /// The elements a set has, and the pattern of the others.
    Set(Vec<Expr>, Option<Box<Pattern>>),
    /// What a map has at each key, and the `Option` a lookup in it answers.
    Map(Ty, Vec<(Expr, Pattern)>),
    /// `"text" <> rest`
    Prefix(Expr, Str, Box<Pattern>),
    Or(Vec<Pattern>),
    As(Box<Pattern>, LocalId),
}

/// `fn a, b -> …`, or a function a body declares.
#[derive(Clone, Debug)]
pub struct Lambda {
    pub pos: Point,
    /// Those of a function a body declares, which is made where it is used,
    /// at the types it is used at.
    pub type_params: Vec<Str>,
    pub params: Vec<BodyParam>,
    pub param_types: Vec<Ty>,
    pub result: Ty,
    pub block: Block,
    /// Where what it captures comes into view, for a debugger.
    pub inside: Point,
    /// The name it is declared with, when its own body reads it.
    pub itself: Option<LocalId>,
    /// What a parameter is when a call leaves it out: a function of the
    /// parameters before it.
    pub defaults: Vec<Option<Rc<Lambda>>>,
}

#[derive(Clone, Debug)]
pub struct Call {
    pub callee: Callee,
    /// One for each parameter.
    pub args: Vec<Arg>,
    /// The parameters whose arguments are written, in the order they are
    /// evaluated.
    pub order: Vec<usize>,
    /// It never answers.
    pub never: bool,
    /// An argument names its parameter.
    pub by_name: bool,
    /// The function is written with its module, `io.capture`.
    pub of_module: bool,
    /// It is what `x in xs` calls, whose report shows the value first.
    pub member: bool,
    pub through: Through,
}

/// What a call names its function by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Through {
    /// Its type, `List.map`.
    Type,
    /// Its interface, `Iter.map`.
    Interface,
    /// Its own name, or that and its module's.
    Name,
    /// Nothing: an operator calls it, or it is what a `then` or a `tap` is
    /// given.
    Unnamed,
}

#[derive(Clone, Debug)]
pub enum Arg {
    /// What the lambda that is called has for it.
    Own,
    Value(Expr),
    /// The call leaves the parameter out, and it stands for nothing: the
    /// state of an `Iter.loop` that has none.
    Nothing,
    /// The default of the function's parameter: the one called, or the
    /// interface's where an impl takes it from there.
    Default(FnId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Callee {
    /// A function, and the types its parameters and its holder's stand for.
    Fn(FnId, Vec<(Str, Ty)>),
    /// An interface's function, for a `ty`. `args` are what the interface's
    /// parameters and the function's own stand for, and `by` is the first
    /// parameter that takes a value of the type itself.
    Method {
        method: FnId,
        args: Vec<(Str, Ty)>,
        ty: Ty,
        by: Option<usize>,
    },
    /// A function value.
    Value(Rc<ExprBox>),
}

/// An expression where equality is by identity: a callee is compared only to
/// tell two functions apart.
#[derive(Clone, Debug)]
pub struct ExprBox(pub Expr);

impl PartialEq for ExprBox {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

/// A file a program holds.
#[derive(Clone, Debug)]
pub struct Embedded {
    /// From the package's root.
    pub path: Str,
    /// Where its contents are read from.
    pub source: Str,
    pub size: i64,
    /// The SHA-256 of its contents, in hex.
    pub sum: Str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyword {
    Assert,
    Refute,
    /// `testing.check`, which answers what an assertion reports.
    Check,
}

#[derive(Clone, Debug)]
pub struct Assertion {
    pub keyword: Keyword,
    pub pos: Point,
    pub value: Expr,
    pub text: Str,
    pub defined: Option<Defined>,
    /// The text of each part of the pipe a `check` is of.
    pub stages: Vec<Str>,
}

/// The name an assertion is about, and the text it was bound to.
#[derive(Clone, Debug)]
pub struct Defined {
    pub name: Str,
    pub text: Str,
    pub local: LocalId,
}

#[derive(Clone, Debug)]
pub struct AssertMatch {
    pub pattern: Pattern,
    pub value: Expr,
    pub text: Str,
    pub defined: Option<Defined>,
}

/// `subtests rows -> pattern … end`
#[derive(Clone, Debug)]
pub struct Subtests {
    pub rows: Expr,
    pub text: Str,
    /// The type of a row.
    pub row: Ty,
    pub pattern: Pattern,
    /// What names a row, and its text.
    pub name: Option<(Expr, Str)>,
    pub body: Block,
}

/// What a test's groups do before it.
#[derive(Clone, Debug)]
pub enum Before {
    /// A row of the group's table, and its type when the table gives one.
    Row(Pattern, Expr, Option<Ty>),
    Setup(Setup),
    /// The pattern the test takes the last setup's value apart by.
    Context(Pattern),
}

#[derive(Clone, Debug)]
pub struct Setup {
    pub block: Block,
    pub ty: Ty,
    /// It answers with a `return`.
    pub returns: bool,
}

/// A function made of a name: it takes the values and gives them on.
#[derive(Clone, Debug)]
pub struct Forward {
    /// As the text has it: `Value.kind`.
    pub name: Str,
    /// The function is named as it is or by one name before it, with no
    /// module's name before a type's.
    pub bare: bool,
    pub params: Vec<LocalId>,
    pub result: Ty,
    pub value: Expr,
}

/// A literal a type's own `from_fragments` makes.
#[derive(Clone, Debug)]
pub struct Literal {
    /// `Regex`[0-9]+` at 8:14`: its text and where it starts.
    pub name: Str,
    /// The type of the tag, and of a value in a hole.
    pub tag: Ty,
    pub slot: Ty,
    pub parts: Vec<Part>,
    /// All of it, from its tag, or from its quote when it has none. The end
    /// is no place when the parser recorded none.
    pub whole: Span,
    /// Where its text starts.
    pub at: Point,
    /// Where its last hole is, or the literal.
    pub last: Point,
    /// `Url literal at 5:25`: its type has a function that checks the text
    /// before the program runs, so where it is it is made as any call is.
    pub checked: Option<Str>,
}

#[derive(Clone, Debug)]
pub enum Make {
    /// The fields as written, then the defaults of the others.
    Struct(TypeId, Vec<(Str, Expr)>, Vec<Str>),
    Bare(TypeId, Str),
    /// A payload of several parts is a tuple.
    Variant(TypeId, Str, Vec<Expr>),
    VariantFields(TypeId, Str, Vec<(Str, Expr)>, Vec<Str>),
    /// A value of a `type`, around one of its inner type. Several are the
    /// parts of a tuple.
    Wrapper(Vec<Expr>),
}

#[derive(Clone, Debug)]
pub struct Update {
    pub base: Expr,
    pub fields: Vec<(Str, Expr)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldRead {
    Struct(TypeId, Str),
    Record(Str),
    /// Every variant has it.
    Enum(TypeId, Str),
    Tuple(usize),
    /// A field of a type of the language that std declares as a struct:
    /// `start`, `stop` or `inclusive` of a Range, or `items` of a Set.
    Language(Str),
    /// `.value` of a `type`.
    Inner,
}

/// The items of a literal, and the collections spread in it, each before the
/// item of the index with it.
#[derive(Clone, Debug)]
pub struct Seqs {
    pub items: Vec<Expr>,
    pub spreads: Vec<(usize, Expr)>,
}
