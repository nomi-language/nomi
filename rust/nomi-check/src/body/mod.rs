//! The body stage: what each name in a body stands for, and the type of
//! every expression.
//!
//! A body is a function's, a test's, a default's, a rule's or a `once`'s
//! value. Each is checked by itself, with a [`Body`] of its own: the names in
//! scope, the variables of its [`Infer`], and what it found. One walk does
//! all of it, in the order of the text, since a name after `.` is resolved by
//! the type before it and a lambda's parameter is typed by the call it is
//! given to. When the walk ends every variable has its type, and the body's
//! answers go into the program's tables.
//!
//! [`Checker::expr`] works out an expression's type, and
//! [`Checker::expr_as`] does with a type its place asks for. An expectation
//! decides how a literal is read and fills in what an expression alone does
//! not say. It is not a promise: whoever asks compares the answer.
//!
//! A type of `None` is an expression with an error, or one that has no value.
//! Nothing more is reported about it.

mod absent;
mod annotate;
mod answers;
mod aside;
mod block;
mod call;
mod conform;
mod construct;
mod convention;
mod cover;
mod decl;
mod declared;
mod demand;
mod elements;
pub(crate) mod embedded;
mod expr;
mod flow;
mod guarantee;
mod hole;
pub(crate) mod html;
mod instead;
mod lambda;
pub(crate) mod literal;
mod member;
mod names;
mod narrow;
mod operator;
mod order;
mod passing;
pub(crate) mod pattern;
mod peers;
pub(crate) mod ranges;
mod reach;
mod record;
mod regex;
mod remedy;
mod ruled;
mod select;
mod solve;
pub(crate) mod syntax;
mod this;
mod undetermined;
mod unfit;
mod unwrap;

use nomi_syntax::ast::{Head, Node, NodeId, NodeKind, Span};
use nomi_syntax::token::Pos;

pub(crate) use block::{asserting, ungrouped};
pub(crate) use ruled::of_parts;

use crate::arena::{DeclId, FileId, LocalId, ParamId, ScopeId, TypeId};
use crate::declare::annotation::Env;
use crate::declare::Declaring;
use crate::diagnostic::{Diagnostic, Problem, Undecided};
use crate::elaborate::{Rule, Ruled, Step, StepKind, Types, Within};
use crate::exit::{BadExit, Closed};
use crate::infer::{Infer, Mismatch, Mode, Snapshot};
use crate::known::Item;
use crate::names::{is_discard, Name};
use crate::program::{self, DeclKind, FrameStart, Label, Means, Program, Use};
use crate::range::{Family, Range};
use crate::rules::onces::Cyclic;
use crate::rules::tasks::spawns_unit;
use crate::rules::Site;
use crate::table::{HashMap, HashSet};
use crate::types::TypeKind;

use self::answers::{Answers, Mark};
use self::aside::{Patch, ReadPath};
use self::syntax::is_literal;

/// The type of an expression, or none after an error.
type Ty = Option<TypeId>;

/// Checks every body of `files`.
pub(crate) fn run(declared: &mut Declaring<'_>, files: &[FileId]) -> Ran {
    let Some(mut checker) = Checker::new(declared) else {
        return Ran::default();
    };
    checker.index_provided();
    checker.index_ruled();
    let from = checker.program().diagnostics.len();
    checker.untyped();
    let valued = checker.program().diagnostics.split_off(from);
    checker.closings();
    let mut parts = embeds(checker.declared, files);
    let ends = checker.files(files);
    parts.extend(checker.derived_parts(files));
    checker.tried_rules(files);
    checker.missing();
    checker.leave();
    Ran {
        ends,
        valued,
        parts,
    }
}

/// Finds the files of every `embed` in `files`, which a body anywhere may read
/// a path of. Gives what is wrong with one, by where it is.
fn embeds(declared: &mut Declaring<'_>, files: &[FileId]) -> Vec<(Pos, Diagnostic)> {
    let before = declared.program.diagnostics.len();
    for &file in files {
        for node in declared.sources[file].tree.iter() {
            if let NodeKind::EmbedDecl(x) = &node.kind {
                crate::rules::embeds::embeds(declared, file, node, x);
            }
        }
    }
    let found = declared.program.diagnostics.drain(before..);
    found.map(|x| (x.pos, x)).collect()
}

/// What [`run`] finds beside the problems it reports.
#[derive(Default)]
pub(crate) struct Ran {
    /// How many problems there are after each file.
    pub(crate) ends: Vec<usize>,
    /// What is wrong with the value of each `once` whose value says its
    /// type.
    pub(crate) valued: Vec<Diagnostic>,
    /// What the parts of a type keep a `derive` from, with where it is, and
    /// what is wrong with an `embed`.
    pub(crate) parts: Vec<(Pos, Diagnostic)>,
}

/// Has each body of `files` checked when [`demand`] first asks for it.
pub(crate) fn leave(declared: &mut Declaring<'_>, files: Vec<FileId>) {
    declared.program.kept.left = files.into_iter().collect();
    let before = declared.program.diagnostics.len();
    if let Some(mut checker) = Checker::new(declared) {
        checker.left_impls();
        checker.leave();
    }
    declared.program.diagnostics.truncate(before);
}

/// Checks the body of `decl`, the defaults of its parameters or its fields,
/// and its rule, if the check left them and nothing has asked for them. What
/// is wrong in one is not said.
pub(crate) fn demand(declared: &mut Declaring<'_>, decl: DeclId) {
    let program = &mut declared.program;
    let of = &program.decls[decl];
    // What a block declares is checked with the body around it.
    let in_block = of.scope != program.files[of.file].scope;
    let kept = &mut program.kept;
    if in_block || !kept.left.contains(&of.file) || !kept.demanded.insert(decl) {
        return;
    }
    let before = declared.program.diagnostics.len();
    if let Some(mut checker) = Checker::new(declared) {
        checker.left_body(decl);
        checker.leave();
    }
    declared.program.diagnostics.truncate(before);
}

/// What the check of one body knows of the others.
#[derive(Clone, Default)]
pub(crate) struct Kept {
    /// For each type parameter one that stands for it in the types a call
    /// passes down before it has solved it. It belongs to no function, so no
    /// body takes it for its own.
    twins: HashMap<ParamId, ParamId>,
    /// The locals made so far. A body checked twice, as an unannotated
    /// default is, has one set.
    locals: HashMap<(FileId, Pos), LocalId>,
    /// The `once`s whose type is not found, with why.
    loops: HashMap<DeclId, Cyclic>,
    /// The `once`s without an annotation that were typed.
    typed: HashSet<DeclId>,
    /// Where each type has each of its functions from.
    provided: HashMap<(DeclId, Name), Vec<member::Provided>>,
    /// The range the rule of each subtype of `Int` says, and whether that
    /// is all it says.
    rules: HashMap<DeclId, (Range, bool)>,
    /// The subtypes that each function is the rule of.
    ruled: HashMap<DeclId, Vec<DeclId>>,
    /// The places whose type their default does not tell.
    untold: Vec<program::Untyped>,
    /// The files whose bodies are checked when something asks for them.
    left: HashSet<FileId>,
    /// The declarations of those files that something has asked for.
    demanded: HashSet<DeclId>,
}

struct Checker<'c, 'a> {
    declared: &'c mut Declaring<'a>,
    body: Body<'a>,
    kept: Kept,
    /// The `once`s being typed, each for the one before it.
    working: Vec<DeclId>,
    /// The locals bound to a function by name, or to a lambda.
    functions: HashMap<LocalId, call::Written<'a>>,
    /// Whether a literal is being checked to see what it is by itself.
    probing: bool,
    /// The functions that a block around what is checked declares further
    /// down, which nothing above them sees.
    later: HashSet<DeclId>,
    /// How many expressions are being checked, each a part of the one before
    /// it or of a `once` that one reads.
    depth: u32,
    /// The errors that are found once every body of a file is checked.
    late: Vec<Diagnostic>,
    /// The unwraps of no known type, which are errors in a file without any
    /// other.
    loose: Vec<Diagnostic>,
    /// The types that lack an impl, each time one is asked for.
    unmet: Vec<Diagnostic>,
    /// The errors of a `Set` or a `Map` that cannot have its key, by their
    /// index, each with the function it is in.
    unkeyed: Vec<(Option<DeclId>, usize)>,
}

/// One entry of what a body has in scope.
#[derive(Clone, Copy)]
enum Frame {
    Local(Name, LocalId),
    /// What a block declares or imports.
    Block(ScopeId),
}

/// The text from the token of `head` to `end`.
fn upto(head: &Head, end: Pos) -> Span {
    let start = head.pos;
    Span { start, end }
}

/// What leaves a body by `return`, or by a `break` with a value.
struct Exit {
    ty: Ty,
    pos: Pos,
    is_break: bool,
}

/// What a `return`, a `try` and an assertion leave.
#[derive(Clone, PartialEq, Eq)]
enum Boundary {
    Function(DeclId),
    Lambda,
    Test(NodeId),
    /// The `setup` of a group.
    Setup(NodeId),
    /// A test above the declaration at a node.
    Attached(NodeId),
    /// A place that nothing leaves.
    Closed(Closed),
    /// A type's rule, which nothing is said of.
    Rule,
}

/// A `try` in a lambda, whose value must be what the `try` leaves with.
struct Unwind {
    pos: Pos,
    from: Item,
    error: Ty,
}

/// What nothing in the body said of a call.
#[derive(Clone, Copy)]
enum OpenCall {
    /// The type whose impl it goes through.
    Receiver,
    /// A type parameter beside that, such as what it gives.
    Beside,
}

/// The names a pattern binds, whose types the rest of the body may decide.
struct Bound {
    locals: Vec<LocalId>,
    /// Whether the pattern stands before `=`.
    destructures: bool,
}

/// What a test, a pattern or a value proves of a local, for the rest of the
/// scope around it.
struct Narrowed {
    local: LocalId,
    ty: Ty,
    proof: Option<ranges::Proof>,
}

/// How much a body had found at some point.
#[derive(Clone, Copy)]
struct Marks {
    values: Mark,
    uses: Mark,
    steps: Mark,
    parts: Mark,
    labels: Mark,
}

/// A point that a trial goes back to.
#[derive(Clone, Copy)]
struct Point {
    marks: Marks,
    infer: Snapshot,
    problems: usize,
}

/// The value a field or a key of an update holds.
struct Old {
    ty: TypeId,
    /// Whether it may hold none, as a key a map may lack.
    missing: bool,
    /// The new value.
    at: NodeId,
    /// What reads the old one, when the update is of a value that a path
    /// reads.
    path: Option<ReadPath>,
}

impl Old {
    fn of(ty: TypeId, missing: bool, value: &Node) -> Old {
        Old {
            ty,
            missing,
            at: value.head.id,
            path: None,
        }
    }

    /// The same for the field `name` of what `whole` reads.
    fn read(mut self, whole: Option<&ReadPath>, name: Name) -> Old {
        self.path = whole.map(|x| x.field(name));
        self
    }
}

/// What is known while one body is checked.
struct Body<'a> {
    infer: Infer,
    env: Env,
    frames: Vec<Frame>,
    /// How many scopes are around what is being checked.
    depth: u32,
    /// The scopes that ended, by where they start.
    parts: Answers<FrameStart, program::Frame>,
    labels: Answers<Pos, Label>,
    /// The type of each expression.
    values: Answers<NodeId, TypeId>,
    uses: Answers<Pos, Use>,
    /// What was decided beside them, one of each kind about a node.
    steps: Answers<(NodeId, StepKind), Step>,
    /// What each number was found to be.
    ranges: HashMap<NodeId, (Family, Range)>,
    /// The values that an interface's function is called for.
    receivers: HashSet<NodeId>,
    /// Every `must` and `try`, with which it is and what it gives.
    unwraps: HashMap<NodeId, (&'static str, TypeId)>,
    /// The callbacks of `Iter`'s functions.
    callbacks: HashMap<NodeId, elements::Callback<'a>>,
    /// What the lambdas in a literal's items take, as far as the other items
    /// say.
    peers: HashMap<NodeId, Vec<Ty>>,
    /// The patterns whose head is a subtype's name.
    tested: HashMap<NodeId, pattern::Tested>,
    defined: Vec<LocalId>,
    /// The calls whose value a `_` takes.
    discarded: Vec<Site<'a>>,
    bound: Vec<Bound>,
    /// What the function returns, when that is known.
    ret: Ty,
    boundary: Boundary,
    /// The error each `try` leaves with, collected for a lambda, whose
    /// result they are part of.
    unwinds: Option<Vec<Unwind>>,
    exits: Option<Vec<Exit>>,
    /// What a `break` in the callback of an `Iter` function gives.
    break_ty: Ty,
    /// The type the place of the expression being checked asks for, which
    /// `.Variant` reads.
    expected: Ty,
    /// The value `old` stands for.
    old: Option<Old>,
    /// The changes that a call of `Struct.update` writes, whose values may
    /// read `old`.
    patch: Option<Patch>,
    /// The braces without a `..` that an update gives a field or a key.
    whole_new: HashSet<NodeId>,
    narrowed: Vec<Narrowed>,
    /// Whether the pattern being checked is one of an `or`'s, whose names
    /// are the same as the others'.
    in_or: bool,
    /// The interface whose default body this is, with its `self`.
    interface: Option<(DeclId, ParamId)>,
    /// The function whose body this is.
    function: Option<DeclId>,
    /// The interface's function whose default body this is.
    member: Option<DeclId>,
    /// The parameters of the type whose field's default this is. They qualify
    /// a function, as in `T.zero()`, and are types of their own to no
    /// annotation in it, since the default stands for every use of the type.
    qualifiers: Vec<(Name, ParamId)>,
    /// The `derive` whose parts are being checked, as written.
    derive: Option<String>,
    /// The type whose rule this is.
    ruled: Option<DeclId>,
    /// The parameters of the `then` and `tap` stages before the one that is
    /// being checked, each with its stage and its line.
    stage_params: Vec<(Name, &'static str, u32)>,
    /// The tag of the checked literal that the `case` being checked takes.
    case_literal: Option<Box<str>>,
    /// `if`s without an `else` that are being checked, each with whether its
    /// value is dropped.
    elseless: Vec<(NodeId, bool)>,
    /// The `if` that is a whole statement.
    statement_if: Option<NodeId>,
    /// Whether `break_ty` is of an `Iter.loop` without a state.
    no_state: bool,
    /// The callback of an `Iter.loop` without a state.
    stateless: Option<NodeId>,
    /// Whether an annotation that no one wrote is being tried.
    is_trial: bool,
}

impl Body<'_> {
    fn new(env: Env) -> Self {
        Body {
            infer: Infer::default(),
            env,
            frames: Vec::new(),
            depth: 0,
            parts: Answers::default(),
            labels: Answers::default(),
            values: Answers::default(),
            uses: Answers::default(),
            steps: Answers::default(),
            ranges: HashMap::default(),
            receivers: HashSet::default(),
            unwraps: HashMap::default(),
            callbacks: HashMap::default(),
            peers: HashMap::default(),
            tested: HashMap::default(),
            defined: Vec::new(),
            discarded: Vec::new(),
            bound: Vec::new(),
            ret: None,
            boundary: Boundary::Rule,
            unwinds: None,
            exits: None,
            break_ty: None,
            expected: None,
            old: None,
            patch: None,
            whole_new: HashSet::default(),
            narrowed: Vec::new(),
            in_or: false,
            interface: None,
            function: None,
            member: None,
            qualifiers: Vec::new(),
            derive: None,
            ruled: None,
            stage_params: Vec::new(),
            case_literal: None,
            elseless: Vec::new(),
            statement_if: None,
            no_state: false,
            stateless: None,
            is_trial: false,
        }
    }
}

impl<'a> Body<'a> {
    /// Takes over what `other` has found and has in scope, which a function
    /// written in a block shares with the body around it.
    fn take(&mut self, other: &mut Body<'a>) {
        self.infer = std::mem::take(&mut other.infer);
        self.frames = std::mem::take(&mut other.frames);
        self.depth = other.depth;
        self.parts = std::mem::take(&mut other.parts);
        self.labels = std::mem::take(&mut other.labels);
        self.values = std::mem::take(&mut other.values);
        self.uses = std::mem::take(&mut other.uses);
        self.steps = std::mem::take(&mut other.steps);
        self.ranges = std::mem::take(&mut other.ranges);
        self.receivers = std::mem::take(&mut other.receivers);
        self.unwraps = std::mem::take(&mut other.unwraps);
        self.callbacks = std::mem::take(&mut other.callbacks);
        self.tested = std::mem::take(&mut other.tested);
        self.defined = std::mem::take(&mut other.defined);
        self.discarded = std::mem::take(&mut other.discarded);
        self.bound = std::mem::take(&mut other.bound);
        self.narrowed = std::mem::take(&mut other.narrowed);
    }
}

impl<'c, 'a> Checker<'c, 'a> {
    /// None for a program of no file.
    fn new(declared: &'c mut Declaring<'a>) -> Option<Checker<'c, 'a>> {
        let env = Env {
            file: declared.sources.ids().next()?,
            scope: declared.program.scopes.ids().next()?,
            params: Vec::new(),
            interface: None,
            function: None,
            in_body: true,
        };
        Some(Checker {
            body: Body::new(env),
            kept: std::mem::take(&mut declared.program.kept),
            declared,
            working: Vec::new(),
            functions: HashMap::default(),
            probing: false,
            later: HashSet::default(),
            depth: 0,
            late: Vec::new(),
            loose: Vec::new(),
            unmet: Vec::new(),
            unkeyed: Vec::new(),
        })
    }

    /// Ends the check, and has the program keep what the next one needs.
    fn leave(self) {
        self.declared.program.kept = self.kept;
    }
}

impl<'a> Checker<'_, 'a> {
    fn program(&mut self) -> &mut Program {
        &mut self.declared.program
    }

    fn file(&self) -> FileId {
        self.body.env.file
    }

    /// Checks a body of its own with `check`, and puts what it found into the
    /// program's tables.
    fn in_body<T>(&mut self, env: Env, check: impl FnOnce(&mut Self) -> T) -> T {
        let env = Env {
            in_body: true,
            ..env
        };
        let outer = std::mem::replace(&mut self.body, Body::new(env));
        let result = check(self);
        self.finish();
        self.body = outer;
        result
    }

    /// `ty` with every variable replaced, one nothing solved by `Int`, or by
    /// `Unit` where `Int` does not do what is asked of it.
    fn closed(&mut self, ty: TypeId) -> TypeId {
        let infer = &mut self.body.infer;
        infer.closed(&mut self.declared.program, ty)
    }

    fn finish(&mut self) {
        let file = self.file();
        for bound in std::mem::take(&mut self.body.bound) {
            for local in bound.locals {
                self.undecided(local, bound.destructures);
            }
        }
        self.undetermined();
        let (open, asked) = self.open_steps();
        for (node, ty) in std::mem::take(&mut self.body.values).into_found() {
            let ty = self.closed(ty);
            self.program().values.insert((file, node), ty);
        }
        for (pos, mut used) in std::mem::take(&mut self.body.uses).into_found() {
            used.ty = used.ty.map(|ty| self.closed(ty));
            self.program().uses.insert((file, pos), used);
        }
        for (start, frame) in std::mem::take(&mut self.body.parts).into_found() {
            let frames = self.program().frames.entry(file).or_default();
            frames.insert(start, frame);
        }
        for (pos, mut label) in std::mem::take(&mut self.body.labels).into_found() {
            if let Label::Field(used) = &mut label {
                used.ty = used.ty.map(|ty| self.closed(ty));
            }
            self.program().labels.insert((file, pos), label);
        }
        for ((node, _), mut step) in std::mem::take(&mut self.body.steps).into_found() {
            if let Step::Place(x) = &mut step {
                x.open = asked.contains(&node);
            }
            step.types(&mut |ty| self.closed(ty));
            if self.decide(node, &mut step) {
                match (open.get(&node), &step) {
                    (None, _) => self.owed(node, &step),
                    (Some(OpenCall::Beside), Step::Call(x)) => self.owed_through(node, x),
                    _ => {}
                }
                self.program().elaboration.note((file, node), step);
            }
        }
        for site in std::mem::take(&mut self.body.discarded) {
            let program = self.program();
            let unawaited = spawns_unit(program, file, site);
            if let Some(call) = program.elaboration.calls.get_mut(&(file, site.head.id)) {
                call.unawaited = unawaited;
            }
        }
        for local in std::mem::take(&mut self.body.defined) {
            if let Some(ty) = self.program().locals[local].ty {
                let ty = self.closed(ty);
                self.program().locals[local].ty = Some(ty);
            }
        }
    }

    /// The calls for a type that nothing said, and the places that ask for
    /// one. An error before one is why, or the type is closed to one its
    /// bounds take.
    fn open_steps(&mut self) -> (HashMap<NodeId, OpenCall>, HashSet<NodeId>) {
        let (mut calls, mut places) = (HashMap::default(), HashSet::default());
        for key in self.body.steps.since(Mark::default()) {
            match self.body.steps.get(key) {
                Some(Step::Call(x)) => {
                    let receiver = x.through.as_ref().map(|x| x.receiver);
                    let instance: Vec<TypeId> = x.instance.iter().map(|x| x.1).collect();
                    if receiver.is_some_and(|x| self.open(x)) {
                        calls.insert(key.0, OpenCall::Receiver);
                    } else if instance.into_iter().any(|x| self.open(x)) {
                        calls.insert(key.0, OpenCall::Beside);
                    }
                }
                Some(Step::Place(x)) => {
                    let ty = x.ty;
                    if self.open(ty) {
                        places.insert(key.0);
                    }
                }
                _ => {}
            }
        }
        (calls, places)
    }

    /// Reports a name a pattern bound whose type nothing in the body decided.
    fn undecided(&mut self, local: LocalId, destructures: bool) {
        let of = &self.program().locals[local];
        let (name, pos) = (of.name, of.pos);
        let Some(ty) = of.ty.filter(|_| !is_discard(self.text(name))) else {
            return;
        };
        let ty = self.resolved(ty);
        let how = match (matches!(self.kind(ty), TypeKind::Var(_)), destructures) {
            (true, _) => Undecided::Alone,
            (false, true) if self.wholly_open(ty) => Undecided::Destructured,
            _ => return,
        };
        let found = Diagnostic::new(self.file(), pos, Problem::Undecided { name, how });
        if !self
            .late
            .iter()
            .any(|x| (x.file, x.pos) == (found.file, pos))
        {
            self.late.push(found);
        }
    }

    /// Whether nothing of `ty` is known but the type at its head.
    fn wholly_open(&mut self, ty: TypeId) -> bool {
        let ty = self.resolved(ty);
        let is_var = |x: &TypeId| matches!(self.kind(*x), TypeKind::Var(_));
        match self.kind(ty) {
            TypeKind::Var(_) => true,
            TypeKind::Tuple(items) => !items.is_empty() && items.iter().all(is_var),
            TypeKind::Named(_, args) => !args.is_empty() && args.iter().all(is_var),
            _ => false,
        }
    }

    /// [`Checker::pattern`], whose names are reported when the body ends
    /// without a type for them.
    fn binding_pattern(&mut self, pattern: &'a Node, ty: Ty, destructures: bool) {
        let before = self.body.defined.len();
        self.bound_once(pattern);
        self.pattern(pattern, ty);
        let mut locals: Vec<LocalId> = Vec::new();
        for &local in &self.body.defined[before..] {
            if !locals.contains(&local) {
                locals.push(local);
            }
        }
        self.body.bound.push(Bound {
            locals,
            destructures,
        });
    }

    /// The body that what is being checked leaves. None where nothing does,
    /// which is an error.
    fn within(&self) -> Option<Within> {
        match self.body.boundary {
            Boundary::Function(decl) => Some(Within::Function(decl)),
            Boundary::Lambda => Some(Within::Lambda),
            Boundary::Test(at) => Some(Within::Test(at)),
            Boundary::Setup(at) => Some(Within::Setup(at)),
            Boundary::Attached(at) => Some(Within::Attached(at)),
            Boundary::Closed(Closed::Row) => Some(Within::Row),
            Boundary::Closed(_) | Boundary::Rule => None,
        }
    }

    /// Reports `what` where nothing leaves, and says whether it did.
    fn cannot_leave(&mut self, pos: Pos, what: &'static str) -> bool {
        let Boundary::Closed(place) = self.body.boundary.clone() else {
            return false;
        };
        if place == Closed::Row && matches!(what, "assert" | "refute" | "subtests") {
            return false;
        }
        self.problem(pos, Problem::BadExit(BadExit::From { what, place }));
        true
    }

    /// Reports an assertion whose failure has nowhere to go.
    fn asserts(&mut self, pos: Pos, what: &'static str) {
        if self.cannot_leave(pos, what) {
            return;
        }
        let bad = match self.body.boundary {
            Boundary::Lambda => BadExit::AssertsInLambda { what },
            Boundary::Function(_) => {
                let ty = match self.body.ret {
                    Some(ret) => self.resolved(ret),
                    None => self.unit(),
                };
                match self.args_of(ty, Item::Result) {
                    Some(&[_, error]) => {
                        let failure = self.std(Item::AssertionFailure, &[]);
                        if failure.is_none_or(|x| self.unify(Mode::Same, error, x)) {
                            return;
                        }
                        let ty = self.resolved(error);
                        BadExit::AssertsWith { what, ty }
                    }
                    _ => BadExit::Asserts { what, ty },
                }
            }
            _ => return,
        };
        self.problem(pos, Problem::BadExit(bad));
    }

    /// Notes what was decided about `node`.
    fn note(&mut self, node: NodeId, step: Step) {
        let key = (node, step.kind());
        self.body.steps.set(key, step);
    }

    fn marks(&self) -> Marks {
        Marks {
            values: self.body.values.mark(),
            uses: self.body.uses.mark(),
            steps: self.body.steps.mark(),
            parts: self.body.parts.mark(),
            labels: self.body.labels.mark(),
        }
    }

    /// Where the check is now, for [`Checker::back_to`].
    fn point(&mut self) -> Point {
        Point {
            marks: self.marks(),
            infer: self.body.infer.snapshot(),
            problems: self.program().diagnostics.len(),
        }
    }

    /// Takes back all that was found after `point`.
    fn back_to(&mut self, point: Point) {
        self.body.infer.rollback(point.infer);
        self.body.values.back_to(point.marks.values);
        self.body.uses.back_to(point.marks.uses);
        self.body.steps.back_to(point.marks.steps);
        self.body.parts.back_to(point.marks.parts);
        self.body.labels.back_to(point.marks.labels);
        self.program().diagnostics.truncate(point.problems);
    }

    fn record(&mut self, node: &'a Node, ty: Ty) {
        self.found(node.head.id, ty);
        let inside = match &node.kind {
            // `(-3)` is the literal of a subtype that `-3` in it is not.
            NodeKind::GroupedExpr(x) => !is_literal(node) || self.type_at(&x.expr) == ty,
            NodeKind::ExprStmt(_) => true,
            _ => false,
        };
        let ty = ty.filter(|_| !inside);
        if let Some(ty) = ty {
            self.keys_built(node, ty);
        }
        // `Held.Span{low: 2, high: 1}` is a literal of the Span in it.
        let ty = ty.map(|x| self.ruled_payload(node, x).unwrap_or(x));
        if let Some(ty) = ty {
            self.hold_to_rule(node, ty);
        }
        if let Some(ty) = ty.filter(|_| self.is_constant(node)) {
            let of = match node.kind {
                NodeKind::CodepointLit(_) => {
                    let own = self.std(Item::Codepoint, &[]);
                    let rules = own.map(|x| (x, self.program().rules_of(x)));
                    let (by, rules) = rules.unwrap_or((ty, Vec::new()));
                    rules.into_iter().map(|ty| Rule { ty, by }).collect()
                }
                _ => Vec::new(),
            };
            let named = None;
            self.note(node.head.id, Step::Ruled(Ruled { ty, named, of }));
            if matches!(node.kind, NodeKind::StructLit(_)) && self.program().is_subtype(ty) {
                let built = self.base(ty);
                self.note(node.head.id, Step::Target(built));
            }
        }
    }

    fn found(&mut self, node: NodeId, ty: Ty) {
        if let Some(ty) = ty {
            self.body.values.set(node, ty);
        }
    }

    fn used(&mut self, pos: Pos, means: Means, ty: Ty) {
        if pos.is_known() {
            self.body.uses.set(pos, Use { means, ty });
        }
    }

    /// The type `node` was found to have.
    fn type_at(&self, node: &Node) -> Ty {
        self.body.values.get(node.head.id).copied()
    }

    /// What the name at `pos` was found to stand for in this body.
    fn meaning_at(&self, pos: Pos) -> Option<Means> {
        self.body.uses.get(pos).map(|x| x.means)
    }

    // Types.

    fn kind(&self, ty: TypeId) -> &TypeKind {
        self.declared.program.types.kind(ty)
    }

    fn resolved(&mut self, ty: TypeId) -> TypeId {
        self.body.infer.resolved(&mut self.declared.program, ty)
    }

    fn hole(&mut self) -> TypeId {
        self.body.infer.hole(&mut self.declared.program)
    }

    fn known(&self, item: Item) -> Option<DeclId> {
        self.declared.program.known.get(item)
    }

    /// The type std's `item` is, with `args`.
    fn std(&mut self, item: Item, args: &[TypeId]) -> Ty {
        let decl = self.known(item)?;
        Some(self.program().types.named(decl, args))
    }

    fn unit(&mut self) -> TypeId {
        self.declared.unit()
    }

    fn never(&mut self) -> Ty {
        self.std(Item::Infallible, &[])
    }

    fn is(&self, ty: Ty, item: Item) -> bool {
        ty.is_some_and(|ty| self.args_of(ty, item).is_some())
    }

    /// The arguments of `ty` when it is std's `item`.
    fn args_of(&self, ty: TypeId, item: Item) -> Option<&[TypeId]> {
        let ty = self.body.infer.head(&self.declared.program, ty);
        let (decl, args) = self.declared.program.types.as_named(ty)?;
        self.declared.program.known.is(decl, item).then_some(args)
    }

    fn is_unit(&self, ty: TypeId) -> bool {
        let ty = self.body.infer.head(&self.declared.program, ty);
        match self.kind(ty) {
            TypeKind::Tuple(items) => items.is_empty(),
            _ => self.is(Some(ty), Item::Unit),
        }
    }

    fn is_never(&self, ty: TypeId) -> bool {
        self.is(Some(ty), Item::Infallible)
    }

    fn nothing_left(&self, ty: Ty) -> bool {
        ty.is_some_and(|ty| self.is_never(ty))
    }

    /// `ty` past its variables, as its base when it is a subtype.
    fn base(&mut self, ty: TypeId) -> TypeId {
        let ty = self.resolved(ty);
        self.program().subtype_base(ty)
    }

    /// Whether `ty` holds a type parameter that is not one of this body's
    /// function: one a call around it has yet to solve.
    fn foreign(&mut self, ty: TypeId) -> bool {
        let ty = self.resolved(ty);
        let own = &self.body.env.params;
        let mut found = false;
        self.declared.program.types.walk(ty, &mut |kind| {
            if let TypeKind::Param(param) = kind {
                found |= !own.iter().any(|x| x.1 == *param);
            }
        });
        found
    }

    /// Whether `ty` holds a type parameter of any function.
    fn has_params(&mut self, ty: TypeId) -> bool {
        let ty = self.resolved(ty);
        self.program().types.has_params(ty)
    }

    /// Whether `ty` holds something that is not worked out yet.
    fn open(&mut self, ty: TypeId) -> bool {
        let ty = self.resolved(ty);
        self.program().types.has_vars(ty)
    }

    /// Whether an expectation says too little to check against by itself.
    fn unsolved(&mut self, ty: Ty) -> bool {
        ty.is_none_or(|ty| self.foreign(ty) || self.open(ty))
    }

    fn unify(&mut self, mode: Mode, want: TypeId, have: TypeId) -> bool {
        let infer = &mut self.body.infer;
        infer
            .unify(&mut self.declared.program, mode, want, have)
            .is_ok()
    }

    /// [`Checker::unify`], which leaves nothing solved when it fails.
    fn attempt(&mut self, mode: Mode, want: TypeId, have: TypeId) -> bool {
        let before = self.body.infer.snapshot();
        let fits = self.unify(mode, want, have);
        if !fits {
            self.body.infer.rollback(before);
        }
        fits
    }

    /// The first parts of two types that keep them from unifying.
    fn apart(&mut self, want: TypeId, have: TypeId) -> Option<(TypeId, TypeId)> {
        let before = self.body.infer.snapshot();
        let infer = &mut self.body.infer;
        let found = infer.unify(&mut self.declared.program, Mode::Same, want, have);
        self.body.infer.rollback(before);
        match found {
            Err(Mismatch::Different { want, have }) => Some((want, have)),
            _ => None,
        }
    }

    /// Whether the two would unify. It solves nothing.
    fn would(&mut self, mode: Mode, want: TypeId, have: TypeId) -> bool {
        let before = self.body.infer.snapshot();
        let fits = self.unify(mode, want, have);
        self.body.infer.rollback(before);
        fits
    }

    /// Whether `have` is a value for `want` without solving anything.
    fn assignable(&mut self, want: TypeId, have: TypeId) -> bool {
        let (want, have) = (self.resolved(want), self.resolved(have));
        if want == have {
            return true;
        }
        let interface = |program: &Program, kind: &TypeKind| match kind {
            TypeKind::Named(decl, _) => program.decls[*decl].kind == DeclKind::Interface,
            _ => matches!(kind, TypeKind::Conjunction(_)),
        };
        let same = !self.any_part(want, interface)
            || self.without_subtypes(want) == self.without_subtypes(have);
        let func = |_: &Program, kind: &TypeKind| matches!(kind, TypeKind::Func(_));
        same && !self.any_part(want, func)
            && !self.open(want)
            && !self.open(have)
            && self.would(Mode::Assign, want, have)
    }

    /// The type a value of `ty` has with each subtype in it as its base.
    fn without_subtypes(&mut self, ty: TypeId) -> TypeId {
        let ty = self.resolved(ty);
        let mut named = Vec::new();
        self.declared.program.types.walk(ty, &mut |kind| {
            if let TypeKind::Named(..) | TypeKind::Intersection(_) = kind {
                named.push(kind.clone());
            }
        });
        let mut ty = ty;
        for kind in named {
            let part = self.program().types.intern(kind);
            if self.program().is_subtype(part) {
                let base = self.program().subtype_base(part);
                let mut swap = |_: &mut _, x| (x == part).then_some(base);
                ty = self.program().types.map(ty, &mut swap);
            }
        }
        ty
    }

    /// Whether `ty` holds a type `test` accepts.
    fn any_part(&mut self, ty: TypeId, test: impl Fn(&Program, &TypeKind) -> bool) -> bool {
        let ty = self.resolved(ty);
        let program = &self.declared.program;
        let mut found = false;
        program
            .types
            .walk(ty, &mut |kind| found |= test(program, kind));
        found
    }

    /// The type both branches of an `if` have, when one's values are also
    /// the other's.
    fn embeds_join(&mut self, have: TypeId, next: TypeId) -> TypeId {
        if self.assignable(have, next) || !self.assignable(next, have) {
            have
        } else {
            next
        }
    }

    /// The type the values of two types with subtypes in them share.
    fn subtype_join(&mut self, have: TypeId, next: TypeId) -> Ty {
        let (have, next) = (self.resolved(have), self.resolved(next));
        let joined = self.program().join_subtypes(have, next)?;
        let fits =
            self.attempt(Mode::Assign, joined, have) && self.attempt(Mode::Assign, joined, next);
        fits.then_some(joined)
    }

    fn intern(&mut self, text: &str) -> Name {
        self.program().names.intern(text)
    }
}
