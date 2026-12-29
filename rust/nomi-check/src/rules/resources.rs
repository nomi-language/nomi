//! The values a body acquires and gives back.
//!
//! A call that answers a value of a `Release` type, or a `Result` of one,
//! acquires it for the body that binds it. The body gives it back: a `defer`
//! after the binding calls what releases it, or the body hands it on, by
//! returning it, by putting it into a literal or a variant, or by giving it
//! another name. What it does without a `defer` it does on every path that
//! returns. A `Commit` type's release throws its work away, so a body that
//! defers that release commits on every path that returns normally.
//!
//! A deferred release runs when its block ends, so what it releases does not
//! leave that block.
//!
//! A function, a lambda and a test are a body each, and nothing here looks
//! into what a call does. What a type's `release` and `commit` call is in
//! [`Closer`]s, which the body stage works out before it checks any body.

use nomi_syntax::ast::{
    Binding, Block, Break, Call as WrittenCall, Case, Continue, Defer, FieldAccess, FuncDef,
    GroupedExpr, Head, Ident, If, Lambda, ListLit, MapLit, Node, NodeId, NodeKind, PatternBinding,
    Return, Span, StructLit, Syntax, TestDecl, Todo, TryOp, TupleLit, Unreachable,
};
use nomi_syntax::shape::cast;
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, LocalId, TypeId};
use crate::body::syntax::{names_among, starts_at};
use crate::diagnostic::{Diagnostic, Edit, Fix, Problem};
use crate::known::Item;
use crate::names::is_discard;
use crate::program::{DeclKind, Meaning, Means};
use crate::related::Beside;
use crate::table::{HashMap, HashSet};

use super::{at_block, bare, every, is_value, passed, walk_at, At, Rules, Site};

/// A function that gives a value back: the one an impl of `Release` or
/// `Commit` has.
#[derive(Clone, Debug)]
pub struct Closer {
    pub own: DeclId,
    /// What its body is a call of, which is the usual way to do it.
    pub calls: Option<DeclId>,
    /// That call's name as the impl writes it.
    pub(crate) text: Box<str>,
    /// Whether the name is one of the impl's file, which another file writes
    /// after the module's.
    pub(crate) bare: bool,
}

/// How the values of one type are given back.
#[derive(Clone, Debug, Default)]
pub struct Closing {
    pub release: Option<Closer>,
    pub commit: Option<Closer>,
}

/// What is wrong with how a value is given back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unclosed {
    /// Nothing gives `name` back.
    Never { name: Box<str>, release: Box<str> },
    /// Only a `defer on error` does.
    OnErrorOnly { name: Box<str>, release: Box<str> },
    /// Nothing names what is acquired, and `name` would do.
    Discarded {
        what: Box<str>,
        name: Box<str>,
        release: Box<str>,
    },
    /// An error leaves between the binding and what gives `name` back.
    OnError {
        name: Box<str>,
        by: Leaving,
        release: Box<str>,
        /// The `defer` that comes after it.
        late: Option<Late>,
    },
    /// This path neither hands `name` on nor releases it.
    OnPath { name: Box<str>, release: Box<str> },
    /// This path leaves the work done with `name` uncommitted.
    Uncommitted { name: Box<str>, commit: Box<str> },
    /// A `defer` releases what then leaves its block.
    Escapes {
        released: Box<str>,
        name: Box<str>,
        way: Way,
    },
}

/// What leaves with an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    Try,
    Return,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Late {
    Defer,
    DeferOnError,
}

/// How a released value leaves its block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Way {
    /// In a literal, a variant or a lambda.
    inside: bool,
    /// In a lambda that names it.
    lambda: bool,
    /// By a `return`, and not as the block's value.
    returned: bool,
}

impl Unclosed {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Unclosed::Never { .. } | Unclosed::OnErrorOnly { .. } => "unreleased-resource",
            Unclosed::Discarded { .. } => "discarded-resource",
            Unclosed::OnError { .. } => "leaks-on-error",
            Unclosed::OnPath { .. } => "leaks-on-return",
            Unclosed::Uncommitted { .. } => "uncommitted-resource",
            Unclosed::Escapes { .. } => "released-value-escapes",
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Unclosed::Never { name, release } => format!(
                "`{name}` is never released; write `defer {release}({name})` after it, or return \
                 it"
            ),
            Unclosed::OnErrorOnly { name, release } => format!(
                "`{name}` is released only if the body fails; write `defer {release}({name})` \
                 after it, or return it"
            ),
            Unclosed::Discarded {
                what,
                name,
                release,
            } => format!(
                "the `{what}` this acquires is never released; bind it and write `defer \
                 {release}({name})` after it"
            ),
            Unclosed::OnError {
                name,
                by,
                release,
                late,
            } => {
                let by = match by {
                    Leaving::Try => "this `try` returns an error",
                    Leaving::Return => "this `return` runs",
                };
                match late {
                    Some(Late::Defer) => format!(
                        "`{name}` leaks if {by}: its `defer` comes after it; move the `defer` up \
                         to right after acquiring `{name}`"
                    ),
                    Some(Late::DeferOnError) => format!(
                        "`{name}` leaks if {by}: its `defer on error` comes after it; move it up \
                         to right after acquiring `{name}`"
                    ),
                    None => format!(
                        "`{name}` leaks if {by}: it isn't released on that path; add `defer on \
                         error {release}({name})` after acquiring it"
                    ),
                }
            }
            Unclosed::OnPath { name, release } => format!(
                "`{name}` leaks here: this path returns without handing it on or releasing it; \
                 call `{release}({name})` before the return"
            ),
            Unclosed::Uncommitted { name, commit } => {
                format!("`{name}` is discarded here: this path returns without `{commit}`")
            }
            Unclosed::Escapes {
                released,
                name,
                way,
            } => {
                let subject = match way.lambda {
                    true => format!("a lambda that captures `{name}`"),
                    false => format!("`{name}`"),
                };
                let how = match (way.returned, way.inside) {
                    (true, true) => "inside a `return`'s value",
                    (true, false) => "in a `return`",
                    (false, true) => "inside its value",
                    (false, false) => "as its value",
                };
                format!(
                    "this `defer` releases `{released}` when the block ends, but {subject} \
                     leaves the block {how}; defer the release where `{name}` is finally used, \
                     or hand `{name}` on without deferring it here"
                )
            }
        }
    }
}

impl Rules<'_, '_> {
    /// Reports what the file's bodies acquire and do not give back.
    pub(super) fn resources(&mut self) {
        let program = self.program();
        if program.closing.is_empty() {
            return;
        }
        let locals = program.locals.iter().filter(|x| x.1.file == self.file);
        let locals = locals.map(|(id, x)| (x.pos, id)).collect();
        let tree = self.tree();
        let mut found = Resources {
            rules: self,
            locals,
            out: Vec::new(),
        };
        every(tree, &mut |at| {
            if let (Some(head), Some(x)) = (at.head, cast::<FuncDef>(at.shape)) {
                let ret = found.result_of(head.id);
                let boots = &*x.name == "boot" && tree.iter().any(|x| x.head.id == head.id);
                if let Some(body) = &x.body {
                    found.body(Stmts::of(body), ret, false, boots);
                }
            } else if let Some(x) = cast::<TestDecl>(at.shape).filter(|x| !x.group) {
                if let Some(body) = &x.body {
                    found.body(Stmts::of(body), None, true, false);
                }
            }
        });
        let mut out = found.out;
        self.declared.program.diagnostics.append(&mut out);
    }
}

/// A block, written as one or the body of something.
#[derive(Clone, Copy)]
struct Stmts<'a> {
    head: &'a Head,
    block: &'a Block,
}

impl<'a> Stmts<'a> {
    fn of(block: &'a Syntax<Block>) -> Stmts<'a> {
        Stmts {
            head: &block.head,
            block: &block.kind,
        }
    }

    /// The block that `node` is.
    fn in_node(node: &'a Node) -> Option<Stmts<'a>> {
        match &node.kind {
            NodeKind::Block(block) => Some(Stmts {
                head: &node.head,
                block,
            }),
            _ => None,
        }
    }

    fn at(self) -> At<'a> {
        At {
            head: Some(self.head),
            shape: self.block,
        }
    }

    fn last(self) -> Option<&'a Node> {
        self.block.stmts.last().map(unstated)
    }
}

/// One body, a function's, a lambda's or a test's.
struct Of<'a> {
    /// The blocks whose value is the body's.
    tails: HashSet<NodeId>,
    /// The blocks whose value nothing takes.
    dropped: HashSet<NodeId>,
    /// Whether a `try` can leave the body.
    propagates: bool,
    /// The names it writes, which a new one is none of.
    names: HashSet<&'a str>,
}

/// A name bound to what a call acquires.
#[derive(Clone)]
struct Acquired<'a> {
    /// None for a name that only a fix would write.
    local: Option<LocalId>,
    name: Box<str>,
    pos: Pos,
    /// The type of the value.
    ty: DeclId,
    known: Known<'a>,
}

/// Where a name is known.
#[derive(Clone, Copy)]
enum Known<'a> {
    /// In the statements of a block after the one that binds it.
    After(Stmts<'a>, usize),
    /// In a whole block, which an arm or an `if` has.
    Block(Stmts<'a>),
    /// In the expression of an arm.
    Expr(&'a Node),
}

impl<'a> Known<'a> {
    /// The block, and the first of its statements that knows the name.
    fn block(self) -> Option<(Stmts<'a>, usize)> {
        match self {
            Known::After(block, at) => Some((block, at + 1)),
            Known::Block(block) => Some((block, 0)),
            Known::Expr(_) => None,
        }
    }

    fn nodes(self) -> &'a [Node] {
        match self {
            Known::After(x, at) => &x.block.stmts[at + 1..],
            Known::Block(x) => &x.block.stmts,
            Known::Expr(node) => std::slice::from_ref(node),
        }
    }
}

struct Resources<'s, 'r, 'a> {
    rules: &'s Rules<'r, 'a>,
    /// Each name bound in the file.
    locals: HashMap<Pos, LocalId>,
    out: Vec<Diagnostic>,
}

impl<'a> Resources<'_, '_, 'a> {
    fn problem(&self, pos: Pos, what: Unclosed, fix: Option<Fix>) -> Diagnostic {
        Diagnostic::new(self.rules.file, pos, Problem::Unclosed(what)).helped(None, fix)
    }

    /// What the function at `node` gives.
    fn result_of(&self, node: NodeId) -> Option<TypeId> {
        let decl = *self.rules.declared.by_node.get(&(self.rules.file, node))?;
        let program = self.rules.program();
        match program.meaning(decl) {
            Meaning::Function(of) => program.types.as_func(of.ty).map(|x| x.ret),
            _ => None,
        }
    }

    fn body(&mut self, block: Stmts<'a>, ret: Option<TypeId>, test: bool, boots: bool) {
        let program = self.rules.program();
        let is = |item| ret.is_some_and(|x| program.is_item(x, item));
        let mut of = Of {
            tails: HashSet::default(),
            dropped: HashSet::default(),
            propagates: test || is(Item::Result) || is(Item::Option),
            names: HashSet::default(),
        };
        let nothing = test || ret.is_none() || is(Item::Unit);
        mark_tails(block, &mut of.tails);
        if nothing {
            mark_tails(block, &mut of.dropped);
        }
        within(block.at(), &mut |at| {
            if let Some(x) = cast::<Ident>(at.shape) {
                of.names.insert(&x.name);
            } else if let Some(x) = cast::<Binding>(at.shape) {
                of.names.insert(&x.name);
            } else if let (Some(x), Some(head)) = (cast::<Block>(at.shape), at.head) {
                let drops = of.dropped.contains(&head.id);
                for (i, stmt) in x.stmts.iter().enumerate() {
                    if is_value(At::node(stmt)) && (i + 1 < x.stmts.len() || drops) {
                        mark_value(unstated(stmt), &mut of.dropped);
                    }
                }
            }
            true
        });
        let mut acquired = Vec::new();
        self.collect(block.at(), &of, &mut acquired);
        for x in &acquired {
            self.acquisition(&of, x);
        }
        within(block.at(), &mut |at| {
            let own = boots && at.head.is_some_and(|x| x.id == block.head.id);
            if let (Some(x), Some(head)) = (cast::<Block>(at.shape), at.head) {
                let block = Stmts { head, block: x };
                for i in 0..x.stmts.len() {
                    if !own {
                        self.escape(&of, block, i);
                    }
                }
            }
            true
        });
    }

    // What acquires.

    fn collect(&mut self, at: At<'a>, of: &Of<'a>, out: &mut Vec<Acquired<'a>>) {
        if cast::<FuncDef>(at.shape).is_some() {
            return;
        }
        if let Some(x) = cast::<Lambda>(at.shape) {
            let ty = at.head.and_then(|x| self.type_of(x.id));
            let ty = ty.and_then(|x| self.rules.program().types.as_func(x));
            let ret = ty.map(|x| x.ret);
            self.body(Stmts::of(&x.body), ret, false, false);
            return;
        }
        if let (Some(x), Some(head)) = (cast::<Block>(at.shape), at.head) {
            let block = Stmts { head, block: x };
            for (i, stmt) in x.stmts.iter().enumerate() {
                self.bound(block, i, out);
                self.discarded(of, block, i);
                self.collect(At::node(stmt), of, out);
            }
            return;
        }
        if let Some(x) = cast::<Case>(at.shape) {
            let value = x.value.as_deref();
            if let Some(value) = value {
                self.collect(At::node(value), of, out);
            }
            let acquires = value.is_some_and(|x| self.acquires(x).is_some());
            for arm in &x.branches {
                let body = &*arm.kind.body;
                if acquires {
                    let known = Stmts::in_node(body).map_or(Known::Expr(body), Known::Block);
                    self.bound_by(&arm.kind.pattern, known, out);
                }
                if let Some(guard) = &arm.kind.guard {
                    self.collect(At::node(guard), of, out);
                }
                self.collect(At::node(body), of, out);
            }
            return;
        }
        if let Some(x) = cast::<If>(at.shape) {
            if let (Some(pattern), Some(cond)) = (&x.cond_pattern, &x.cond) {
                if self.acquires(cond).is_some() {
                    self.bound_by(pattern, Known::Block(Stmts::of(&x.then)), out);
                }
            }
        }
        at.below(&mut |x| self.collect(x, of, out));
    }

    /// The names that the statement `i` of `block` binds to what it acquires.
    fn bound(&self, block: Stmts<'a>, i: usize, out: &mut Vec<Acquired<'a>>) {
        let stmt = &block.block.stmts[i];
        let known = Known::After(block, i);
        match &stmt.kind {
            NodeKind::Binding(x) if self.acquires(&x.value).is_some() => {
                out.extend(self.named(&x.name, stmt.head.pos, known));
            }
            NodeKind::PatternBinding(x) if self.acquires(&x.value).is_some() => {
                self.bound_by(&x.pattern, known, out);
            }
            _ => {}
        }
    }

    fn bound_by(&self, pattern: &'a Node, known: Known<'a>, out: &mut Vec<Acquired<'a>>) {
        for x in names_among(pattern, true) {
            out.extend(self.named(x.name, x.pos, known));
        }
    }

    /// The name bound at `pos`, when its value is one to give back.
    fn named(&self, name: &str, pos: Pos, known: Known<'a>) -> Option<Acquired<'a>> {
        let local = *self.locals.get(&pos).filter(|_| !is_discard(name))?;
        let ty = self.rules.program().locals[local].ty?;
        Some(Acquired {
            local: Some(local),
            name: name.into(),
            pos,
            ty: self.closes(ty)?,
            known,
        })
    }

    fn type_of(&self, node: NodeId) -> Option<TypeId> {
        let values = &self.rules.program().values;
        values.get(&(self.rules.file, node)).copied()
    }

    /// The declaration of `ty`, when its values are given back.
    fn closes(&self, ty: TypeId) -> Option<DeclId> {
        let program = self.rules.program();
        let (decl, _) = program.types.as_named(ty)?;
        let closing = program.closing.get(&decl);
        closing.and_then(|x| x.release.as_ref()).map(|_| decl)
    }

    /// The type of the value that `value` acquires. A call that names a value
    /// of such a type gives a part of it, which goes back with that one.
    fn acquires(&self, value: &'a Node) -> Option<DeclId> {
        let value = opened(value);
        match &value.kind {
            NodeKind::Call(x) if !self.makes(value.head.id, x) => {}
            NodeKind::Binary(x) if x.op.0 == "|>" => {}
            _ => return None,
        }
        let program = self.rules.program();
        let ty = self.type_of(value.head.id)?;
        let held = match program.types.as_named(ty)? {
            (decl, args) if program.known.is(decl, Item::Result) => *args.first()?,
            // Std makes these over text and functions too.
            (decl, _) if program.known.is(decl, Item::Reader) => return None,
            (decl, _) if program.known.is(decl, Item::Writer) => return None,
            _ => ty,
        };
        let held = self.closes(held)?;
        let mut borrowed = false;
        within(At::node(value), &mut |at| {
            let names =
                cast::<Ident>(at.shape).is_some() || cast::<FieldAccess>(at.shape).is_some();
            let ty = at.head.filter(|_| names).and_then(|x| self.type_of(x.id));
            borrowed |= ty.is_some_and(|x| self.closes(x).is_some());
            !borrowed
        });
        (!borrowed).then_some(held)
    }

    /// Whether the call `at` makes a value of what it names: a variant or a
    /// type.
    fn makes(&self, at: NodeId, call: &WrittenCall) -> bool {
        if matches!(call.func.kind, NodeKind::DotVariant(_)) {
            return true;
        }
        let program = self.rules.program();
        let of = program.elaboration.calls.get(&(self.rules.file, at));
        let kind = of.and_then(|x| x.decl).map(|x| program.decls[x].kind);
        kind.is_some_and(|x| x == DeclKind::Variant || x.is_type())
    }

    /// Reports the statement `i` of `block` when it acquires a value and
    /// names it nowhere.
    fn discarded(&mut self, of: &Of<'a>, block: Stmts<'a>, i: usize) {
        let stmt = &block.block.stmts[i];
        let (value, pos, bound) = match &stmt.kind {
            NodeKind::Binding(x) if is_discard(&x.name) => {
                (&*x.value, stmt.head.pos, Some(x.name.len()))
            }
            NodeKind::Binding(_) => return,
            _ => {
                let last = i + 1 == block.block.stmts.len();
                if !is_value(At::node(stmt)) || last && !of.dropped.contains(&block.head.id) {
                    return;
                }
                let value = unstated(stmt);
                (value, starts(value), None)
            }
        };
        let Some(ty) = self.acquires(value) else {
            return;
        };
        let program = self.rules.program();
        let what: Box<str> = program.text(program.decls[ty].name).into();
        let mut name = snake(&what);
        if of.names.contains(&*name) {
            let mut more = (2..).map(|n| format!("{name}{n}"));
            name = more.find(|x| !of.names.contains(&**x)).unwrap_or_default();
        }
        let of_fix = Acquired {
            local: None,
            name: name.clone().into(),
            pos,
            ty,
            known: Known::After(block, i),
        };
        let bind = match bound {
            Some(width) => Edit::new(pos, pos.right(width), name.clone()),
            None => Edit::new(pos, pos, format!("{name} = ")),
        };
        let fix = self.released(of, &of_fix).map(|mut edits| {
            edits.insert(0, bind);
            Fix::new(format!("Release the `{what}`"), edits)
        });
        let release = self.release(ty);
        let name = name.into();
        let what = Unclosed::Discarded {
            what,
            name,
            release,
        };
        self.out.push(self.problem(pos, what, fix));
    }

    /// What releases a value of `ty`, as this file writes it.
    fn release(&self, ty: DeclId) -> Box<str> {
        let closing = self.rules.program().closing.get(&ty);
        self.written(closing.and_then(|x| x.release.as_ref()))
    }

    fn written(&self, closer: Option<&Closer>) -> Box<str> {
        let Some(closer) = closer else {
            return Box::default();
        };
        let file = self.rules.program().decls[closer.own].file;
        let sources = self.rules.declared.sources;
        let here = file == self.rules.file || Some(file) == sources.entry;
        match closer.bare && !here {
            true => format!("{}.{}", sources[file].short_name(), closer.text).into(),
            false => closer.text.clone(),
        }
    }

    /// The edits that release `x` after its binding, and commit it on each
    /// path when its release throws work away.
    fn released(&self, of: &Of<'a>, x: &Acquired<'a>) -> Option<Vec<Edit>> {
        let text = format!("defer {}({})", self.release(x.ty), x.name);
        let mut edits = vec![after_binding(x, &text)?];
        if self.commit(x.ty).is_some() {
            if let Some((block, from)) = x.known.block() {
                let mut path = Path::new(self, x, of, false);
                path.block(block, from);
                let commit = self.commit_text(of, x);
                let missed = path.missed.iter();
                edits.extend(missed.filter_map(|x| before_miss(x, &commit)));
            }
        }
        Some(edits)
    }

    fn commit(&self, ty: DeclId) -> Option<&Closer> {
        let closing = self.rules.program().closing.get(&ty)?;
        closing.commit.as_ref()
    }

    fn commit_text(&self, of: &Of<'a>, x: &Acquired<'a>) -> Box<str> {
        let word = if of.propagates { "try" } else { "must" };
        let commit = self.written(self.commit(x.ty));
        format!("{word} {commit}({})", x.name).into()
    }

    // What is done with it.

    fn is(&self, node: &'a Node, x: &Acquired<'a>) -> bool {
        let node = bare(node);
        let named = matches!(node.kind, NodeKind::Ident(_));
        let means = self.rules.means(node.head.pos).filter(|_| named);
        x.local.is_some() && means == x.local.map(Means::Local)
    }

    fn takes(&self, call: &'a WrittenCall, x: &Acquired<'a>) -> bool {
        call.args.iter().any(|arg| self.is(passed(arg), x))
    }

    /// Whether `call` releases or commits a value of the type of `x`.
    fn settles(&self, at: NodeId, x: &Acquired<'a>) -> bool {
        let Some(closing) = self.rules.program().closing.get(&x.ty) else {
            return false;
        };
        let by = |closer: &Option<Closer>, item| {
            let closer = closer.as_ref();
            closer.is_some_and(|x| self.closed_by(at, x, item))
        };
        by(&closing.release, Item::Release) || by(&closing.commit, Item::Commit)
    }

    /// Whether the call `at` is of `closer`, or of the function it is an impl
    /// of, `item`'s own.
    fn closed_by(&self, at: NodeId, closer: &Closer, item: Item) -> bool {
        let program = self.rules.program();
        let of = program.elaboration.calls.get(&(self.rules.file, at));
        let Some(decl) = of.and_then(|x| x.decl) else {
            return false;
        };
        let protocol = program.std_function(decl).is_some_and(|x| x.0 == item);
        protocol || decl == closer.own || Some(decl) == closer.calls
    }

    fn acquisition(&mut self, of: &Of<'a>, x: &Acquired<'a>) {
        let mut deferred = None;
        let mut on_error = None;
        if let Some((block, from)) = x.known.block() {
            for (i, stmt) in block.block.stmts.iter().enumerate().skip(from) {
                let NodeKind::Defer(defer) = &stmt.kind else {
                    continue;
                };
                let call = match &defer.call.kind {
                    NodeKind::Call(call) if self.takes(call, x) => defer.call.head.id,
                    _ => continue,
                };
                if defer.on_error {
                    on_error = on_error.or(Some(i));
                    continue;
                }
                deferred = Some((i, call));
                break;
            }
        }
        let release = self.release(x.ty);
        let name = x.name.clone();
        let Some((at, call)) = deferred else {
            if !self.handed_on(x) {
                let (what, fix) = match on_error {
                    Some(_) => (Unclosed::OnErrorOnly { name, release }, None),
                    None => {
                        let edits = self.released(of, x);
                        let fix = edits.map(|x| Fix::new(format!("Release `{name}`"), x));
                        (Unclosed::Never { name, release }, fix)
                    }
                };
                self.out.push(self.problem(x.pos, what, fix));
                return;
            }
            if let Some((block, from)) = x.known.block() {
                let mut path = Path::new(self, x, of, true);
                path.block(block, from);
                for miss in path.missed {
                    let text = format!("{release}({name})");
                    let fix = before_statement(&miss, &text);
                    let title = format!("Release `{name}` on this path");
                    let fix = fix.map(|x| Fix::new(title, vec![x]));
                    let (name, release) = (name.clone(), release.clone());
                    let what = Unclosed::OnPath { name, release };
                    self.out.push(self.problem(miss.pos, what, fix));
                }
            }
            let late = on_error.map(|x| (x, Late::DeferOnError));
            self.error_exits(of, x, late);
            return;
        };
        self.error_exits(of, x, Some((at, Late::Defer)));
        let closing = self.rules.program().closing.get(&x.ty);
        let releases = closing.and_then(|x| x.release.as_ref());
        let discards = releases.is_some_and(|x| self.closed_by(call, x, Item::Release));
        // Another release than the type's own keeps what was done.
        if self.commit(x.ty).is_none() || !discards {
            return;
        }
        if let Some((block, _)) = x.known.block() {
            let mut path = Path::new(self, x, of, false);
            path.block(block, at + 1);
            let commit = self.commit_text(of, x);
            for miss in path.missed {
                let fix = before_miss(&miss, &commit);
                let fix = fix.map(|x| Fix::new(format!("Commit `{name}`"), vec![x]));
                let (name, commit) = (name.clone(), commit.clone());
                let what = Unclosed::Uncommitted { name, commit };
                self.out.push(self.problem(miss.pos, what, fix));
            }
        }
    }

    /// Reports the first error that leaves between the binding of `x` and
    /// what gives it back: the `defer` at `late`, or what hands it on.
    fn error_exits(&mut self, of: &Of<'a>, x: &Acquired<'a>, late: Option<(usize, Late)>) {
        if !of.propagates {
            return;
        }
        let mut nodes = x.known.nodes();
        if let (Some((at, _)), Some((_, from))) = (late, x.known.block()) {
            nodes = &nodes[..at - from];
        }
        for (i, node) in nodes.iter().enumerate() {
            let last = i + 1 == nodes.len() && late.is_none();
            if self.hands_on(At::node(node), x) || last && self.yields(node, x) {
                return;
            }
            let Some((pos, by)) = self.first_error(node) else {
                continue;
            };
            let (name, release) = (x.name.clone(), self.release(x.ty));
            let late = late.map(|x| x.1);
            let text = format!("defer on error {release}({name})");
            let edit = after_binding(x, &text).filter(|_| late.is_none());
            let fix = edit.map(|x| Fix::new(format!("Release `{name}` on error"), vec![x]));
            let what = Unclosed::OnError {
                name,
                by,
                release,
                late,
            };
            self.out.push(self.problem(pos, what, fix));
            return;
        }
    }

    fn first_error(&self, node: &'a Node) -> Option<(Pos, Leaving)> {
        let mut found = None;
        within(At::node(node), &mut |at| {
            let pos = at.pos();
            if found.is_some() {
                return false;
            }
            if cast::<TryOp>(at.shape).is_some() {
                found = Some((pos, Leaving::Try));
            } else if let Some(x) = cast::<Return>(at.shape) {
                let fails = x.value.as_deref().is_some_and(|x| self.fails(x));
                found = fails.then_some((pos, Leaving::Return));
            }
            found.is_none()
        });
        found
    }

    /// Whether `node` is an `Err` or a `None` of std.
    fn fails(&self, node: &'a Node) -> bool {
        let (func, variant, owner) = match &node.kind {
            NodeKind::ExprStmt(x) => return self.fails(&x.expr),
            NodeKind::GroupedExpr(x) => return self.fails(&x.expr),
            NodeKind::Return(x) => return x.value.as_deref().is_some_and(|x| self.fails(x)),
            NodeKind::Call(x) => (&*x.func, "Err", Item::Result),
            _ => (node, "None", Item::Option),
        };
        let pos = match &func.kind {
            NodeKind::DotVariant(_) => Some(func.head.pos),
            _ => At::node(func).name_pos(),
        };
        let Some(Means::Decl(decl)) = pos.and_then(|x| self.rules.means(x)) else {
            return false;
        };
        let program = self.rules.program();
        let of = &program.decls[decl];
        let is = of.parent.is_some_and(|x| program.known.is(x, owner));
        is && program.text(of.name) == variant
    }

    /// Whether the value leaves the body other than by a release.
    fn handed_on(&self, x: &Acquired<'a>) -> bool {
        let nodes = x.known.nodes();
        nodes.last().is_some_and(|node| self.yields(node, x))
            || nodes.iter().any(|node| self.hands_on(At::node(node), x))
    }

    fn hands_on(&self, at: At<'a>, x: &Acquired<'a>) -> bool {
        let here = match cast::<Return>(at.shape) {
            Some(of) => of.value.as_deref().is_some_and(|node| self.yields(node, x)),
            None => self.keeps(at, x),
        };
        let mut found = here;
        at.below(&mut |at| found = found || self.hands_on(at, x));
        found
    }

    /// Whether `at` itself gives the value another name or puts it into
    /// something.
    fn keeps(&self, at: At<'a>, x: &Acquired<'a>) -> bool {
        if let (Some(call), Some(head)) = (cast::<WrittenCall>(at.shape), at.head) {
            return self.makes(head.id, call) && self.takes(call, x);
        }
        if let Some(of) = cast::<Binding>(at.shape) {
            return self.is(&of.value, x);
        }
        parts_of(at).into_iter().any(|node| self.is(node, x))
    }

    /// Whether the value of `node` is the name's.
    fn yields(&self, node: &'a Node, x: &Acquired<'a>) -> bool {
        let last = |block: Stmts<'a>| block.last().is_some_and(|node| self.yields(node, x));
        match &node.kind {
            NodeKind::ExprStmt(of) => self.yields(&of.expr, x),
            NodeKind::GroupedExpr(of) => self.yields(&of.expr, x),
            NodeKind::Block(_) => Stmts::in_node(node).is_some_and(last),
            NodeKind::If(of) => {
                let other = of.otherwise.as_deref();
                last(Stmts::of(&of.then)) || other.is_some_and(|node| self.yields(node, x))
            }
            NodeKind::Case(of) => {
                let mut arms = of.branches.iter();
                arms.any(|arm| self.yields(&arm.kind.body, x))
            }
            _ => self.is(node, x),
        }
    }

    // What a `defer` releases and what leaves its block.

    fn escape(&mut self, of: &Of<'a>, block: Stmts<'a>, i: usize) {
        let stmts = &block.block.stmts;
        let NodeKind::Defer(defer) = &stmts[i].kind else {
            return;
        };
        let NodeKind::Call(call) = &defer.call.kind else {
            return;
        };
        if defer.on_error {
            return;
        }
        let mut scan = Escape {
            of: self,
            released: Vec::new(),
        };
        let mut released = None;
        for arg in call.args.iter().map(passed) {
            let ty = self.type_of(bare(arg).head.id);
            if ty.is_some_and(|x| self.closes(x).is_some()) {
                if let Some((place, text)) = self.place(At::node(arg)) {
                    scan.released.push(place);
                    released = released.or(Some(text));
                }
            }
        }
        let Some(released) = released else {
            return;
        };
        let mut found = None;
        for (j, stmt) in stmts.iter().enumerate().skip(i + 1) {
            scan.spread(At::node(stmt));
            found = scan.returned(At::node(stmt));
            let last = j + 1 == stmts.len() && is_value(At::node(stmt));
            if found.is_none() && last && !of.dropped.contains(&block.head.id) {
                found = scan.carried(stmt);
            }
            if found.is_some() {
                break;
            }
        }
        if let Some((name, way, at)) = found {
            let (released, leaves) = (released.into(), name.clone());
            let what = Unclosed::Escapes {
                released,
                name,
                way,
            };
            let found = self.problem(stmts[i].head.pos, what, None);
            let beside = Beside::Leaves(leaves);
            self.out.push(found.beside(self.rules.file, at, beside));
        }
    }

    /// `at` as a name and fields after it, `db.conn`, with its text.
    fn place(&self, at: At<'a>) -> Option<(Place<'a>, String)> {
        if let Some(x) = cast::<GroupedExpr>(at.shape) {
            return self.place(At::node(&x.expr));
        }
        if let Some(x) = cast::<FieldAccess>(at.shape) {
            let (mut place, text) = self.place(At::node(&x.object))?;
            let name = &*x.field.kind.name;
            place.fields.push(name);
            return Some((place, format!("{text}.{name}")));
        }
        let name = cast::<Ident>(at.shape)?.name.to_string();
        let root = self.rules.means(at.pos())?;
        let fields = Vec::new();
        Some((Place { root, fields }, name))
    }
}

#[derive(Clone)]
struct Place<'a> {
    root: Means,
    fields: Vec<&'a str>,
}

type Escaped = (Box<str>, Way, Pos);

/// What leaves a block with something that a `defer` in it releases.
struct Escape<'s, 'r, 'a> {
    of: &'s Resources<'s, 'r, 'a>,
    /// What is released, and the names given to what holds some of it.
    released: Vec<Place<'a>>,
}

impl<'a> Escape<'_, '_, 'a> {
    fn named(&self, at: At<'a>) -> Option<Escaped> {
        let (place, text) = self.of.place(at)?;
        let closes = || {
            let ty = at.head.and_then(|x| self.of.type_of(x.id));
            ty.is_some_and(|x| self.of.closes(x).is_some())
        };
        let mut released = self.released.iter().filter(|x| x.root == place.root);
        let holds = released.any(|x| {
            x.fields.starts_with(&place.fields) || place.fields.starts_with(&x.fields) && closes()
        });
        let start = match cast::<FieldAccess>(at.shape) {
            Some(x) => starts_at(&x.object),
            None => at.pos(),
        };
        holds.then(|| (text.into(), Way::default(), start))
    }

    /// How the value of `node` holds something released.
    fn carried(&self, node: &'a Node) -> Option<Escaped> {
        let last = |block: Stmts<'a>| self.carried(block.last()?);
        let any = |parts: Vec<&'a Node>| {
            let mut found = parts.into_iter().filter_map(|x| self.carried(x));
            found.next().map(|(name, way, pos)| {
                let inside = true;
                (name, Way { inside, ..way }, pos)
            })
        };
        match &node.kind {
            NodeKind::ExprStmt(x) => self.carried(&x.expr),
            NodeKind::GroupedExpr(x) => self.carried(&x.expr),
            NodeKind::TryOp(x) => self.carried(x.expr.as_deref()?),
            NodeKind::Unwrap(x) => self.carried(&x.expr),
            NodeKind::Ident(_) | NodeKind::FieldAccess(_) => self.named(At::node(node)),
            NodeKind::Block(_) => Stmts::in_node(node).and_then(last),
            NodeKind::If(x) => {
                let other = || self.carried(x.otherwise.as_deref()?);
                last(Stmts::of(&x.then)).or_else(other)
            }
            NodeKind::Case(x) => {
                let mut arms = x.branches.iter();
                arms.find_map(|x| self.carried(&x.kind.body))
            }
            NodeKind::Call(x) if self.of.makes(node.head.id, x) => {
                any(x.args.iter().map(passed).collect())
            }
            NodeKind::Lambda(x) => {
                let mut found = None;
                walk_at(at_block(&x.body), &mut |at| {
                    let name = cast::<Ident>(at.shape).is_some()
                        || cast::<FieldAccess>(at.shape).is_some();
                    if found.is_none() && name {
                        found = self.named(at);
                    }
                    found.is_none()
                });
                let (inside, lambda, returned) = (true, true, false);
                let way = Way {
                    inside,
                    lambda,
                    returned,
                };
                found.map(|(name, _, pos)| (name, way, pos))
            }
            NodeKind::StructLit(x) => {
                let spread = x.spread.as_deref().into_iter();
                any(spread.chain(parts_of(At::node(node))).collect())
            }
            _ => any(parts_of(At::node(node))),
        }
    }

    /// Adds the names that `at` binds to what holds something released.
    fn spread(&mut self, at: At<'a>) {
        let mut found = Vec::new();
        within(at, &mut |at| {
            if let (Some(x), Some(head)) = (cast::<Binding>(at.shape), at.head) {
                if !is_discard(&x.name) && self.carried(&x.value).is_some() {
                    found.extend(self.of.locals.get(&head.pos));
                }
            }
            true
        });
        let places = found.into_iter().map(|&x| Place {
            root: Means::Local(x),
            fields: Vec::new(),
        });
        self.released.extend(places);
    }

    fn returned(&self, at: At<'a>) -> Option<Escaped> {
        let mut found = None;
        within(at, &mut |at| {
            if let (None, Some(x)) = (&found, cast::<Return>(at.shape)) {
                found = x.value.as_deref().and_then(|x| self.carried(x));
            }
            found.is_none()
        });
        found.map(|(name, way, pos)| {
            let returned = true;
            (name, Way { returned, ..way }, pos)
        })
    }
}

/// A normal return that a path has not settled.
struct Miss<'a> {
    pos: Pos,
    /// The statement that returns. None at a block's end.
    stmt: Option<(NodeId, Span)>,
    /// The block it is in, or the one that ends.
    block: Option<Stmts<'a>>,
}

#[derive(Clone, Copy)]
struct State {
    settled: bool,
    dead: bool,
}

const DEAD: State = State {
    settled: false,
    dead: true,
};

impl State {
    fn or(self, other: State) -> State {
        match (self.dead, other.dead) {
            (true, _) => other,
            (_, true) => self,
            _ => State {
                settled: self.settled && other.settled,
                dead: false,
            },
        }
    }
}

/// The paths from a statement to every normal return of its body.
///
/// After a `defer` that throws work away a path is settled by the commit or
/// by the release. With no `defer` handing the value on settles it too.
struct Path<'p, 'r, 'a> {
    of: &'p Resources<'p, 'r, 'a>,
    x: &'p Acquired<'a>,
    body: &'p Of<'a>,
    hands_on: bool,
    now: State,
    missed: Vec<Miss<'a>>,
    /// The block whose statement the path is at.
    inside: Option<Stmts<'a>>,
}

impl<'p, 'r, 'a> Path<'p, 'r, 'a> {
    fn new(
        of: &'p Resources<'p, 'r, 'a>,
        x: &'p Acquired<'a>,
        body: &'p Of<'a>,
        hands_on: bool,
    ) -> Path<'p, 'r, 'a> {
        Path {
            of,
            x,
            body,
            hands_on,
            now: State {
                settled: false,
                dead: false,
            },
            missed: Vec::new(),
            inside: None,
        }
    }

    /// Follows the statements of `block` from `start`. Its end returns: the
    /// value is known no further.
    fn block(&mut self, block: Stmts<'a>, start: usize) {
        let tail = self.body.tails.contains(&block.head.id);
        self.stmts(block, start, tail);
    }

    fn stmts(&mut self, block: Stmts<'a>, start: usize, tail: bool) {
        let outer = self.inside;
        let stmts = &block.block.stmts;
        for (i, stmt) in stmts.iter().enumerate().skip(start) {
            if self.now.dead {
                break;
            }
            self.inside = Some(block);
            let last = i + 1 == stmts.len();
            if tail && last && is_value(At::node(stmt)) {
                self.tail(stmt);
                self.inside = outer;
                return;
            }
            self.node(At::node(stmt));
            self.value_of(block, last, stmt);
        }
        if !self.now.dead && !self.now.settled {
            let pos = block.block.end;
            let (stmt, block) = (None, Some(block));
            self.miss(Miss { pos, stmt, block });
        }
        self.now.dead = true;
        self.inside = outer;
    }

    /// Follows `stmt`, whose value is the body's.
    fn tail(&mut self, stmt: &'a Node) {
        let node = unstated(stmt);
        match &node.kind {
            NodeKind::GroupedExpr(x) => return self.tail(&x.expr),
            NodeKind::Block(_) => {
                if let Some(block) = Stmts::in_node(node) {
                    self.stmts(block, 0, true);
                }
                return;
            }
            NodeKind::If(x) => {
                self.maybe(x.cond.as_deref());
                let before = self.now;
                self.stmts(Stmts::of(&x.then), 0, true);
                let then = std::mem::replace(&mut self.now, before);
                match x.otherwise.as_deref() {
                    Some(other) => self.tail(other),
                    None => {
                        let pos = starts(node);
                        self.returns(pos, (false, false), None);
                    }
                }
                self.now = then.or(self.now);
                return;
            }
            NodeKind::Case(x) => {
                self.arms(x, &mut |path, body| match Stmts::in_node(body) {
                    Some(block) => path.stmts(block, 0, true),
                    None => path.tail(body),
                });
                return;
            }
            _ => {}
        }
        self.node(At::node(node));
        if !self.now.dead {
            let how = (self.of.yields(node, self.x), self.of.fails(node));
            self.returns(starts(node), how, Some((stmt.head.id, span_of(stmt))));
        }
    }

    fn arms(&mut self, x: &'a Case, body: &mut dyn FnMut(&mut Self, &'a Node)) {
        self.maybe(x.value.as_deref());
        let before = self.now;
        let mut after = DEAD;
        for arm in &x.branches {
            self.now = before;
            self.maybe(arm.kind.guard.as_deref());
            body(self, &arm.kind.body);
            after = after.or(self.now);
        }
        self.now = after;
    }

    fn maybe(&mut self, node: Option<&'a Node>) {
        if let Some(node) = node {
            self.node(At::node(node));
        }
    }

    /// The body returns at `pos`, and the path ends. `how` is whether it
    /// returns the name's value, and whether it returns a failure.
    fn returns(&mut self, pos: Pos, how: (bool, bool), stmt: Option<(NodeId, Span)>) {
        let (carries, fails) = how;
        self.now.settled |= self.hands_on && carries;
        if !self.now.settled && !fails {
            let block = self.inside;
            self.miss(Miss { pos, stmt, block });
        }
        self.now.dead = true;
    }

    fn miss(&mut self, miss: Miss<'a>) {
        let known = miss.pos.is_known();
        if known && !self.missed.iter().any(|x| x.pos == miss.pos) {
            self.missed.push(miss);
        }
    }

    /// A block whose value is the name hands it on, when something takes it.
    fn value_of(&mut self, block: Stmts<'a>, last: bool, stmt: &'a Node) {
        let taken = !self.body.dropped.contains(&block.head.id);
        let value = last && !self.now.dead && is_value(At::node(stmt)) && taken;
        if self.hands_on && value && self.of.is(unstated(stmt), self.x) {
            self.now.settled = true;
        }
    }

    /// Follows `at`, which ends the body only by what leaves in it.
    fn node(&mut self, at: At<'a>) {
        if self.now.dead {
            return;
        }
        if cast::<FuncDef>(at.shape).is_some() || cast::<Defer>(at.shape).is_some() {
            return;
        }
        if let Some(x) = cast::<Lambda>(at.shape) {
            // What is given to may run it.
            let body = at_block(&x.body);
            let hands = self.hands_on && self.of.hands_on(body, self.x);
            self.now.settled |= hands || self.settled_in(body);
            return;
        }
        if self.never(at) {
            self.now.dead = true;
            return;
        }
        if let (Some(x), Some(head)) = (cast::<Block>(at.shape), at.head) {
            let block = Stmts { head, block: x };
            let outer = self.inside;
            for (i, stmt) in x.stmts.iter().enumerate() {
                if self.now.dead {
                    break;
                }
                self.inside = Some(block);
                self.node(At::node(stmt));
                self.value_of(block, i + 1 == x.stmts.len(), stmt);
            }
            self.inside = outer;
            return;
        }
        if let Some(x) = cast::<If>(at.shape) {
            self.maybe(x.cond.as_deref());
            let before = self.now;
            self.node(at_block(&x.then));
            let then = std::mem::replace(&mut self.now, before);
            self.maybe(x.otherwise.as_deref());
            self.now = then.or(self.now);
            return;
        }
        if let Some(x) = cast::<Case>(at.shape) {
            self.arms(x, &mut |path, body| path.node(At::node(body)));
            return;
        }
        if let Some(x) = cast::<PatternBinding>(at.shape) {
            self.node(At::node(&x.value));
            let before = self.now;
            if let Some(other) = &x.otherwise {
                let block = other.kind.block.as_deref();
                block.into_iter().for_each(|x| self.node(at_block(x)));
                for arm in &other.kind.arms {
                    self.maybe(arm.kind.guard.as_deref());
                    self.node(At::node(&arm.kind.body));
                }
            }
            self.now = before;
            return;
        }
        at.below(&mut |x| self.node(x));
        if self.now.dead {
            return;
        }
        if let Some(how) = self.exit(at) {
            let of = at.head.map(|x| (x.id, x.span));
            let pos = of.filter(|x| x.1.is_known()).map(|x| x.1.start);
            self.returns(pos.unwrap_or(at.pos()), how, of);
            return;
        }
        let hands = self.hands_on && self.of.keeps(at, self.x);
        self.now.settled |= hands || self.settles(at);
    }

    /// Whether `at` leaves the body, with the name's value or a failure.
    fn exit(&self, at: At<'a>) -> Option<(bool, bool)> {
        let returned = cast::<Return>(at.shape);
        let broken = cast::<Break>(at.shape);
        let value = match (returned, broken) {
            (Some(x), _) => x.value.as_deref(),
            (_, Some(x)) => x.value.as_deref(),
            _ => {
                cast::<Continue>(at.shape)?;
                None
            }
        };
        let carries = value.is_some_and(|x| self.of.yields(x, self.x));
        let value = value.filter(|_| returned.is_some());
        Some((carries, value.is_some_and(|x| self.of.fails(x))))
    }

    fn never(&self, at: At<'a>) -> bool {
        let todo = cast::<Ident>(at.shape).is_some_and(|x| *x.name == *"todo");
        todo && self.of.rules.means(at.pos()).is_none()
            || cast::<Todo>(at.shape).is_some()
            || cast::<Unreachable>(at.shape).is_some()
    }

    /// Whether `at` is a call that commits or releases the value.
    fn settles(&self, at: At<'a>) -> bool {
        if let (Some(call), Some(head)) = (cast::<WrittenCall>(at.shape), at.head) {
            return self.of.settles(head.id, self.x) && self.of.takes(call, self.x);
        }
        let site = Site::of(at).and_then(|x| Some((x.head.id, x.piped?)));
        site.is_some_and(|(id, piped)| self.of.is(piped, self.x) && self.of.settles(id, self.x))
    }

    fn settled_in(&self, at: At<'a>) -> bool {
        let mut found = self.settles(at);
        at.below(&mut |x| found = found || self.settled_in(x));
        found
    }
}

/// Calls `visit` with `at` and what is in it, but for the lambdas and the
/// functions it holds, which are bodies of their own.
fn within<'a>(at: At<'a>, visit: &mut dyn FnMut(At<'a>) -> bool) {
    walk_at(at, &mut |x| {
        let own = cast::<Lambda>(x.shape).is_some() || cast::<FuncDef>(x.shape).is_some();
        !own && visit(x)
    });
}

/// `node` past its parentheses and what takes a `Result` apart.
fn opened(node: &Node) -> &Node {
    match &node.kind {
        NodeKind::GroupedExpr(x) => opened(&x.expr),
        NodeKind::TryOp(x) => x.expr.as_deref().map_or(node, opened),
        NodeKind::Unwrap(x) => opened(&x.expr),
        NodeKind::Binary(x) if x.op.0 == "|>" => match &x.right.kind {
            NodeKind::TryOp(stage) if stage.expr.is_none() => opened(&x.left),
            _ => node,
        },
        _ => node,
    }
}

/// The expression that a statement is.
fn unstated(node: &Node) -> &Node {
    match &node.kind {
        NodeKind::ExprStmt(x) => &x.expr,
        _ => node,
    }
}

fn mark_tails(block: Stmts<'_>, out: &mut HashSet<NodeId>) {
    out.insert(block.head.id);
    if let Some(last) = block.last() {
        mark_value(last, out);
    }
}

/// Adds the blocks whose value is that of `node`.
fn mark_value(node: &Node, out: &mut HashSet<NodeId>) {
    match &node.kind {
        NodeKind::GroupedExpr(x) => mark_value(&x.expr, out),
        NodeKind::If(x) => {
            mark_tails(Stmts::of(&x.then), out);
            if let Some(other) = &x.otherwise {
                mark_value(other, out);
            }
        }
        NodeKind::Case(x) => {
            let arms = x.branches.iter();
            arms.for_each(|x| mark_value(&x.kind.body, out));
        }
        _ => {
            if let Some(block) = Stmts::in_node(node) {
                mark_tails(block, out);
            }
        }
    }
}

/// The values that a literal puts together, but for a struct it spreads.
fn parts_of(at: At<'_>) -> Vec<&Node> {
    if let Some(x) = cast::<ListLit>(at.shape) {
        let spreads = x.spreads.iter().map(|x| &*x.head);
        let mut parts: Vec<&Node> = x.items.iter().chain(spreads).collect();
        parts.sort_by_key(|x| x.head.pos);
        return parts;
    }
    if let Some(x) = cast::<TupleLit>(at.shape) {
        return x.items.iter().collect();
    }
    if let Some(x) = cast::<MapLit>(at.shape) {
        let entries = x.entries.iter();
        return entries.flat_map(|x| [&*x.key, &*x.value]).collect();
    }
    let fields = cast::<StructLit>(at.shape).map(|x| &x.fields);
    fields.into_iter().flatten().map(|x| &*x.value).collect()
}

/// The text of a statement, by where it is.
fn span_of(stmt: &Node) -> Span {
    unstated(stmt).head.span
}

fn starts(node: &Node) -> Pos {
    match span_of(node) {
        span if span.is_known() => span.start,
        _ => starts_at(unstated(node)),
    }
}

/// `text` on a line of its own above `line`, as far in as `like`.
fn new_line(line: u32, like: Span, text: &str) -> Option<Edit> {
    if !like.is_known() || like.start.col < 1 {
        return None;
    }
    let at = Pos::new(line, 1);
    let indent = " ".repeat(like.start.col as usize - 1);
    Some(Edit::new(at, at, format!("{indent}{text}\n")))
}

/// `text` on the line after what binds `x`.
fn after_binding(x: &Acquired<'_>, text: &str) -> Option<Edit> {
    match x.known {
        Known::After(block, i) => {
            let span = span_of(&block.block.stmts[i]);
            new_line(span.end.line + 1, span, text)
        }
        Known::Block(block) => {
            let first = span_of(block.block.stmts.first()?);
            let inline = first.start.line == block.head.pos.line;
            let ends = block.block.end.is_known();
            new_line(first.start.line, first, text).filter(|_| ends && !inline)
        }
        Known::Expr(_) => None,
    }
}

/// `text` above the statement that returns, or above the end of the block.
fn before_miss(miss: &Miss<'_>, text: &str) -> Option<Edit> {
    if let Some((_, span)) = miss.stmt {
        return new_line(span.start.line, span, text);
    }
    let block = miss.block?.block;
    let last = span_of(block.stmts.last()?);
    let apart = last.end.line < block.end.line;
    new_line(block.end.line, last, text).filter(|_| apart)
}

/// [`before_miss`], when nothing else is on the statement's line.
fn before_statement(miss: &Miss<'_>, text: &str) -> Option<Edit> {
    let ((id, span), block) = miss.stmt.zip(miss.block)?;
    let stmts = &block.block.stmts;
    let at = stmts.iter().position(|x| x.head.id == id)?;
    let above = match at {
        0 => block.head.pos.line,
        _ => span_of(&stmts[at - 1]).end.line,
    };
    let apart = above != 0 && above < span.start.line;
    new_line(span.start.line, span, text).filter(|_| apart)
}

/// The name of a type as one for a value of it.
fn snake(name: &str) -> String {
    let name = name.rsplit('.').next().unwrap_or(name);
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}
