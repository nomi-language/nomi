//! What becomes of the tasks that a region starts, and of what a `concurrent`
//! block owns.
//!
//! A handle is a name bound from a call that gives a `Task<T>`, or a list of
//! them. The region that binds it, a block's body, a function's or a test's,
//! settles it on every path to its end: it awaits it, cancels it, or gives
//! it to its own caller. [`Settling`] walks a region once, and each part of
//! it answers what it settles on every path through it.
//!
//! A `concurrent` block ends its tasks when it ends. So its value, and what
//! it hands to another task, holds neither its scope nor a task of it, and
//! no function that names one ([`Tasks::leaving`]).
//!
//! Both rules look at one region at a time, and follow no call.

use std::collections::BTreeMap;

use nomi_syntax::ast::{
    Binary, Binding, Block, Break, Case, ConcurrentBlock, ExprStmt, FieldAccess, FuncDef,
    GroupSubtests, GroupedExpr, Ident, If, Lambda, ListLit, Node, NodeId, NodeKind, OnceBinding,
    PatternBinding, Return, StructLit, Subtests, TupleLit,
};
use nomi_syntax::shape::{walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ParamId, TypeId};
use crate::declare::Declaring;
use crate::diagnostic::Problem;
use crate::elaborate::Call;
use crate::known::Item;
use crate::names::is_discard;
use crate::program::{DeclKind, Meaning, Means, Program, Shape};
use crate::table::{HashMap, HashSet};
use crate::types::{each_part, TypeKind};

use super::entry::is_entry_boot;
use super::exits::{block_leaves, leaves};
use super::{at_block, bare, passed, walk_at, At, Rules, Site};

/// What is wrong with a task or a scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Astray {
    /// A handle that a path through its region leaves unsettled.
    Unsettled(Box<Unsettled>),
    /// What a block owns, in what leaves it.
    Escapes {
        what: Owned,
        /// The function it was lent by, when no block of the text owns it.
        lender: Option<Box<str>>,
        /// The handle or the scope that a function which leaves names.
        captured: Option<Box<str>>,
    },
    /// A type parameter of a function that lends a scope, which holds a task
    /// here.
    Lent {
        lender: Box<str>,
        param: Box<str>,
        ty: TypeId,
    },
    /// `_ = xs |> Task.map(f, max_running: 2)`, which starts no task.
    Unread,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owned {
    Task,
    Scope,
}

impl Owned {
    fn text(self) -> &'static str {
        match self {
            Owned::Task => "Task<T>",
            Owned::Scope => "ConcurrentScope",
        }
    }
}

/// A name bound from a call that gives a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsettled {
    name: Box<str>,
    /// The call it is bound from.
    from: Box<str>,
    /// Whether that is `Task.spawn`.
    spawned: bool,
    many: bool,
    in_tuple: bool,
    gap: Option<Gap>,
    used: Option<(u32, Use)>,
}

/// A part of a region that settles a handle on some paths only.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Gap {
    /// The branch that does not.
    Path(Path, u32),
    /// Where the settling stands, which may not run.
    Sometimes(u32, &'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Path {
    Then,
    Else,
    NoElse,
    /// An arm at this line.
    Arm(u32),
}

/// What holds a name that settles nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Use {
    #[default]
    Read,
    /// The argument of a call.
    Passed(Box<str>),
    /// The value of a binding.
    Bound(Box<str>),
}

impl Astray {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Astray::Unsettled(_) => "task-not-settled",
            Astray::Unread => "unread-batch",
            _ => "escapes-block",
        }
    }

    pub(crate) fn args(&self) -> Vec<String> {
        match self {
            Astray::Unsettled(x) => vec![x.name.to_string()],
            Astray::Escapes { what, captured, .. } => {
                let captured = captured.iter().map(|x| x.to_string());
                [what.text().to_string()]
                    .into_iter()
                    .chain(captured)
                    .collect()
            }
            Astray::Lent { .. } => vec![Owned::Task.text().into()],
            Astray::Unread => Vec::new(),
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let cannot = |lender: &Option<Box<str>>| match lender {
            Some(by) => format!("cannot leave the function that `{by}` gives its scope to"),
            None => "cannot escape its enclosing concurrent block".into(),
        };
        match self {
            Astray::Unsettled(x) => x.message(),
            Astray::Escapes {
                what,
                lender,
                captured,
            } => {
                let cannot = cannot(lender);
                match (captured, what) {
                    (None, what) => format!("{} {cannot}", what.text()),
                    (Some(name), Owned::Scope) => {
                        format!("this function captures `{name}`, which {cannot}")
                    }
                    (Some(name), Owned::Task) => {
                        format!("this function captures the task `{name}`, which {cannot}")
                    }
                }
            }
            Astray::Lent { lender, param, ty } => format!(
                "Task<T> {}: `{param}` is `{}` here",
                cannot(&Some(lender.clone())),
                program.display(*ty)
            ),
            Astray::Unread => "`Task.map` starts its tasks as its results are read, and `_ =` \
                               reads none; end the pipe with `Iter.run()`"
                .into(),
        }
    }

    pub(crate) fn hints(&self) -> Vec<String> {
        match self {
            Astray::Escapes {
                what,
                captured: Some(name),
                ..
            } => vec![match what {
                Owned::Scope => format!(
                    "a task started on `{name}` after the block has ended is canceled; start the \
                     work inside the block, or take a `ConcurrentScope` that outlives it"
                ),
                Owned::Task => {
                    format!("await `{name}` inside the block and capture its result")
                }
            }],
            Astray::Lent { .. } => {
                vec!["await the task inside that function and return its result".into()]
            }
            _ => Vec::new(),
        }
    }
}

impl Unsettled {
    fn message(&self) -> String {
        let Unsettled { name, many, .. } = self;
        if **name == *"_" {
            return self.discarded();
        }
        let (noun, verb, it) = match many {
            true => ("Tasks", "are", "them"),
            false => ("Task", "is", "it"),
        };
        let fix = match many {
            true => {
                "; pass them to `Iter.map(Task.await)`, or each to `Task.await`, `Task.outcome` \
                 or `Task.cancel`"
            }
            false => "; pass it to `Task.await`, `Task.outcome` or `Task.cancel`",
        };
        match &self.gap {
            Some(Gap::Path(path, line)) => {
                let path = match path {
                    Path::Then => format!("the `then` branch of the `if` at line {line}"),
                    Path::Else => format!("the `else` of the `if` at line {line}"),
                    Path::NoElse => format!("the missing `else` of the `if` at line {line}"),
                    Path::Arm(arm) => {
                        format!("the arm at line {arm} of the `case` at line {line}")
                    }
                };
                format!(
                    "{noun} bound to '{name}' {verb} not awaited or canceled on every path: \
                     {path} leaves {it} neither awaited nor canceled{fix} on that path too"
                )
            }
            Some(Gap::Sometimes(line, inside)) => format!(
                "{noun} bound to '{name}' {verb} never awaited or canceled: line {line} awaits or \
                 cancels {it} only {inside}{fix}"
            ),
            None => {
                let used = self.used.as_ref().map(|(line, used)| {
                    let did = match used {
                        Use::Passed(to) => format!("passes {it} to `{to}`"),
                        Use::Bound(to) if **to == *"_" => format!("discards {it} with `_ =`"),
                        Use::Bound(to) => format!("copies {it} to `{to}`"),
                        Use::Read => format!("reads {it}"),
                    };
                    format!(": line {line} {did}, which neither awaits nor cancels {it}")
                });
                let used = used.unwrap_or_default();
                format!("{noun} bound to '{name}' {verb} never awaited or canceled{used}{fix}")
            }
        }
    }

    /// The message for a handle that `_` takes.
    fn discarded(&self) -> String {
        let from = &self.from;
        if self.spawned && !self.many {
            return "`_ =` discards a task whose body returns a value nobody reads; await the \
                    task, or have its body handle its result and return `Unit`"
                .into();
        }
        let by = match self.in_tuple {
            true => "`_`",
            false => "`_ =`",
        };
        let (what, it) = match self.many {
            true => (
                format!(
                    "tasks from `{from}` are awaited or canceled, and {by} discards their handles"
                ),
                "them",
            ),
            false => (
                format!(
                    "a task from `{from}` is awaited or canceled, and {by} discards its handle"
                ),
                "it",
            ),
        };
        format!(
            "{what}; await {it}, or start a task nobody awaits with `_ = Task.spawn(scope, \
             body)`, whose body returns `Unit`"
        )
    }
}

/// The call that a value is, written plain, in parentheses, as the last stage
/// of a pipe or under a `try`, with the value the pipe starts from.
pub(crate) fn call_of(value: &Node) -> Option<Site<'_>> {
    let mut value = bare(value);
    let mut piped = None;
    loop {
        match &value.kind {
            NodeKind::TryOp(x) => value = bare(x.expr.as_deref()?),
            NodeKind::Binary(x) if x.op.0 == "|>" => match &x.right.kind {
                NodeKind::TryOp(stage) if stage.expr.is_none() => value = bare(&x.left),
                _ => {
                    piped = Some(&*x.left);
                    value = bare(&x.right);
                }
            },
            NodeKind::Call(call) => {
                let head = &value.head;
                return Some(Site { head, call, piped });
            }
            _ => return None,
        }
    }
}

impl Rules<'_, '_> {
    /// Reports each `Task.map` whose results nothing reads.
    pub(super) fn unread_batches(&mut self) {
        let mut found = Vec::new();
        self.every(&mut |at| {
            let binding = at.cast::<Binding>().filter(|x| is_discard(&x.name));
            let Some(site) = binding.and_then(|x| call_of(&x.value)) else {
                return;
            };
            if self.std_call(site) == Some((Item::Task, "map")) {
                found.push(&*site.call.func);
            }
        });
        for func in found {
            self.report(func, Problem::Astray(Astray::Unread));
        }
    }
}

/// Whether `site` spawns a task whose body returns `Unit`, so that no result
/// is lost when nothing awaits it.
pub(crate) fn spawns_unit(program: &Program, file: FileId, site: Site<'_>) -> bool {
    let Some(body) = program.argument(file, site, 1) else {
        return false;
    };
    let spawns = program.std_call(file, site) == Some((Item::Task, "spawn"));
    let of = program.values.get(&(file, body.head.id));
    let returns = of.and_then(|x| program.types.as_func(*x)).map(|x| x.ret);
    spawns && returns.is_some_and(|x| program.is_item(x, Item::Unit))
}

/// The functions that hand what they are given to another task, which may
/// outlive the block that calls them: whose they are, their name, the
/// parameters that leave, and the one that takes the scope of the task, which
/// ends with the block when that is the block's own.
const HAND_OFFS: &[(Item, &str, &[&str], Option<&str>)] = &[
    (
        Item::Actor,
        "new",
        &["initial_state", "on_stop", "on_start"],
        Some("scope"),
    ),
    (Item::Actor, "send", &["change"], None),
    (Item::Actor, "send_or_drop", &["change"], None),
    (Item::Actor, "send_after", &["change"], None),
    (Item::Actor, "get", &["read"], None),
    (Item::Actor, "update", &["change"], None),
    (
        Item::Actor,
        "get_and_update",
        &["change", "on_undelivered"],
        None,
    ),
    (Item::Actor, "wait", &["change", "on_undelivered"], None),
    (Item::Emitter, "emit", &["value"], None),
];

/// What a name of a block carries out of it.
#[derive(Clone, Debug)]
struct Carried {
    what: Owned,
    name: Box<str>,
    /// Whether it is a function that captures it.
    captured: bool,
}

/// A name bound from a call that gives a task, where it is.
struct Handle {
    /// The statement that binds it.
    stmt: NodeId,
    pos: Pos,
    unsettled: Unsettled,
}

/// Reports the tasks and the scopes of the entry `file` that go astray.
pub(crate) fn tasks(declared: &mut Declaring<'_>, file: FileId) {
    let rules = Rules { declared, file };
    let mut owners = HashMap::default();
    let mut values = HashMap::default();
    rules.every(&mut |at| {
        let (Some(head), params) = (
            at.head,
            match (at.cast::<FuncDef>(), at.cast::<Lambda>()) {
                (Some(x), _) => &x.params[..],
                (_, Some(x)) => &x.params[..],
                _ => &[],
            },
        ) else {
            return;
        };
        for param in params {
            let names = param.destructure.as_deref();
            let names = names.map(|x| crate::body::syntax::names_among(x, true));
            let names = names.into_iter().flatten().map(|x| x.pos);
            owners.extend(names.chain([param.pos]).map(|x| (x, head.id)));
        }
        if let Some(x) = at.cast::<Binding>() {
            values.insert(head.pos, &*x.value);
        }
    });
    let mut of = Tasks {
        rules,
        owners,
        values,
        judged: HashSet::default(),
        escaped: HashSet::default(),
        found: Vec::new(),
    };
    of.regions();
    let found = std::mem::take(&mut of.found);
    for (pos, astray) in found {
        of.rules.report(pos, Problem::Astray(astray));
    }
}

struct Tasks<'r, 'a> {
    rules: Rules<'r, 'a>,
    /// The function or the lambda that each parameter is of.
    owners: HashMap<Pos, NodeId>,
    /// The value of each binding.
    values: HashMap<Pos, &'a Node>,
    /// The names that [`Tasks::lent`] has looked at.
    judged: HashSet<Pos>,
    /// What was reported to leave a block, which may leave those around it.
    escaped: HashSet<Pos>,
    found: Vec<(Pos, Astray)>,
}

impl<'a> Tasks<'_, 'a> {
    fn regions(&mut self) {
        for node in self.rules.tree() {
            if !matches!(node.kind, NodeKind::FuncDef(_)) {
                self.region(At::node(node), false);
            }
            let mut all = Vec::new();
            walk(node.view(), &mut |head, shape| {
                all.push(At::new(head, shape));
                true
            });
            for at in all {
                if let Some(x) = at.cast::<FuncDef>() {
                    if let Some(body) = &x.body {
                        self.region(at_block(body), true);
                    }
                } else if let Some(x) = at.cast::<Lambda>() {
                    self.region(at_block(&x.body), true);
                } else if let Some(x) = at.cast::<ConcurrentBlock>() {
                    if !x.body.kind.stmts.is_empty() {
                        let handles = self.region(at_block(&x.body), false);
                        let scope = x.scope.as_ref();
                        let scope = scope.map(|x| (x.head.pos, &*x.kind.name));
                        self.leaving(&x.body.kind, scope, &handles, None);
                    }
                } else if let Some(site) = whole_call(at) {
                    self.lent(At::node(&site.call.func), Some(site));
                } else if at.cast::<FieldAccess>().is_some() || at.cast::<Ident>().is_some() {
                    self.lent(at, None);
                }
            }
        }
    }

    /// Where the name at `pos` is defined, when this file defines it.
    fn defined(&self, pos: Pos) -> Option<Pos> {
        let program = self.rules.program();
        match self.rules.means(pos)? {
            Means::Local(id) => Some(program.locals[id].pos),
            Means::Decl(id) => {
                let of = &program.decls[id];
                (of.file == self.rules.file).then_some(of.pos)
            }
            _ => None,
        }
    }

    fn named(&self, node: &Node) -> Option<Pos> {
        match &node.kind {
            NodeKind::Ident(_) => self.defined(node.head.pos),
            _ => None,
        }
    }

    fn type_of(&self, at: At<'_>) -> Option<TypeId> {
        let id = at.head?.id;
        let program = self.rules.program();
        program.values.get(&(self.rules.file, id)).copied()
    }

    /// Whether `ty` is a task, and whether it is a list of them.
    fn is_handle(&self, ty: TypeId) -> (bool, bool) {
        let program = self.rules.program();
        match program.types.as_named(ty) {
            Some((decl, &[item])) if program.known.is(decl, Item::List) => {
                (program.is_item(item, Item::Task), true)
            }
            _ => (program.is_item(ty, Item::Task), false),
        }
    }

    /// Reports the handles that `region` binds and does not settle, and gives
    /// where each is. `result` is whether the region's value is that of a
    /// function.
    fn region(&mut self, region: At<'a>, result: bool) -> Vec<(Pos, Box<str>)> {
        let handles = self.handles(region);
        if handles.is_empty() {
            return Vec::new();
        }
        let mut walk = Settling {
            of: self,
            declared: HashMap::default(),
            handles: handles.iter().map(|x| x.pos).collect(),
            settled: HashSet::default(),
            results: HashSet::default(),
            settlers: HashSet::default(),
            uses: HashMap::default(),
            gaps: HashMap::default(),
        };
        for x in &handles {
            walk.declared.entry(x.stmt).or_default().push(x.pos);
        }
        if result {
            let mut results = HashSet::default();
            self.each_part(region, false, &mut |at| {
                let name = at.cast::<Ident>().and(at.head);
                results.extend(name.map(|x| x.pos));
                true
            });
            walk.results = results;
        }
        walk.walk(region, false, &Use::Read);
        let Settling {
            settled,
            mut uses,
            mut gaps,
            ..
        } = walk;
        let mut out = Vec::new();
        for of in handles {
            out.push((of.pos, of.unsettled.name.clone()));
            if !settled.contains(&of.pos) {
                let mut unsettled = of.unsettled;
                unsettled.gap = gaps.remove(&of.pos);
                unsettled.used = uses.remove(&of.pos).map(|x| (x.0.line, x.1));
                let unsettled = Astray::Unsettled(unsettled.into());
                self.found.push((of.pos, unsettled));
            }
        }
        out
    }

    /// The handles that `region` binds outside the regions inside it.
    fn handles(&self, region: At<'a>) -> Vec<Handle> {
        let mut out = Vec::new();
        let first = region.head.map(|x| x.id);
        walk_at(region, &mut |at| {
            let inside = at.head.is_some_and(|x| Some(x.id) != first);
            if inside && is_region(at) {
                return false;
            }
            let (Some(head), bound) = (at.head, bound_from(at)) else {
                return true;
            };
            let Some((pattern, value)) = bound else {
                return true;
            };
            let ty = self.type_of(At::node(value));
            if let (Some(site), Some(ty)) = (self.handle_call(value), ty) {
                self.bind(head.id, (head.pos, pattern), ty, site, false, &mut out);
            }
            true
        });
        out
    }

    /// Adds the handles that `pattern` binds from a value of `ty`.
    fn bind(
        &self,
        stmt: NodeId,
        (at, pattern): (Pos, Pattern<'a>),
        ty: TypeId,
        site: Site<'a>,
        in_tuple: bool,
        out: &mut Vec<Handle>,
    ) {
        let program = self.rules.program();
        let (pos, name) = match pattern {
            Pattern::Name(name) => (at, name),
            Pattern::Of(node) => match &node.kind {
                NodeKind::IdentPattern(x) => (node.head.pos, &*x.name),
                NodeKind::WildcardPattern(_) => (node.head.pos, "_"),
                NodeKind::TuplePattern(x) => {
                    if let TypeKind::Tuple(items) = program.types.kind(ty) {
                        if items.len() == x.patterns.len() {
                            for (part, &ty) in x.patterns.iter().zip(items) {
                                let part = (part.head.pos, Pattern::Of(part));
                                self.bind(stmt, part, ty, site, true, out);
                            }
                        }
                    }
                    return;
                }
                _ => return,
            },
        };
        let (true, many) = self.is_handle(ty) else {
            return;
        };
        let call = self.rules.std_call(site);
        out.push(Handle {
            stmt,
            pos,
            unsettled: Unsettled {
                name: name.into(),
                from: At::node(&site.call.func).name_text().into(),
                spawned: call == Some((Item::Task, "spawn")),
                many,
                in_tuple,
                gap: None,
                used: None,
            },
        });
    }

    /// The call that `value` is, when it may give a handle to settle. One
    /// that nobody need await gives none, and neither does a spawn of a body
    /// that returns `Unit` on the scope of the program, which runs the task
    /// to its end.
    fn handle_call(&self, value: &'a Node) -> Option<Site<'a>> {
        let site = call_of(value)?;
        let call = self.rules.call_at(site);
        if call.is_some_and(|x| x.unawaited) {
            return None;
        }
        let program = self.rules.program();
        if spawns_unit(program, self.rules.file, site) {
            let scope = self.rules.argument(site, 0);
            if scope.is_some_and(|x| self.is_programs(bare(x))) {
                return None;
            }
        }
        Some(site)
    }

    /// Whether `scope` is the program's own, by where it is read from: a
    /// field of the application, whose `boot` has no other, or `Startup.scope`
    /// in a `boot`.
    fn is_programs(&self, scope: &'a Node) -> bool {
        let reads = &self.rules.program().elaboration.app_reads;
        if reads.contains_key(&(self.rules.file, scope.head.id)) {
            return true;
        }
        let bound = self.named(scope).and_then(|x| self.values.get(&x));
        let Some(site) = call_of(bound.copied().unwrap_or(scope)) else {
            return false;
        };
        if self.rules.std_call(site) != Some((Item::Startup, "scope")) {
            return false;
        }
        let startup = self.rules.argument(site, 0).map(bare);
        let owner = startup
            .and_then(|x| self.named(x))
            .and_then(|x| self.owners.get(&x));
        let decl = owner.and_then(|x| {
            self.rules
                .declared
                .program
                .by_node
                .get(&(self.rules.file, *x))
        });
        let tree = self.rules.tree();
        decl.is_some_and(|x| is_entry_boot(self.rules.program(), tree, *x))
    }

    /// Reports what `body` lets out of what it owns: its `handles` and its
    /// `scope`. Gives whether something leaves.
    fn leaving(
        &mut self,
        body: &'a Block,
        scope: Option<(Pos, &str)>,
        handles: &[(Pos, Box<str>)],
        lender: Option<&str>,
    ) -> bool {
        let mut owned = HashMap::default();
        for (pos, name) in handles {
            let (what, name) = (Owned::Task, name.clone());
            let captured = false;
            owned.insert(
                *pos,
                Carried {
                    what,
                    name,
                    captured,
                },
            );
        }
        if let Some((pos, name)) = scope {
            let carried = Carried {
                what: Owned::Scope,
                name: name.into(),
                captured: false,
            };
            owned.insert(pos, carried);
        }
        self.carriers(body, &mut owned);
        let mut found = false;
        for at in self.leavers(body, scope.map(|x| x.0)) {
            let carried = self.carried(at, &owned);
            let (what, captured, pos) = match carried {
                Some((x, at)) if x.captured => (x.what, Some(x.name), at),
                Some((x, _)) => (x.what, None, at.pos()),
                None => {
                    let ty = self.type_of(at);
                    if !ty.is_some_and(|x| self.holds_task(x, false)) {
                        continue;
                    }
                    (Owned::Task, None, at.pos())
                }
            };
            found = true;
            if self.escaped.insert(pos) {
                let lender = lender.map(Into::into);
                let astray = Astray::Escapes {
                    what,
                    lender,
                    captured,
                };
                self.found.push((pos, astray));
            }
        }
        found
    }

    /// Adds to `owned` the names that `body` binds to what carries something
    /// of it: a function that names it, or a value written with the scope.
    fn carriers(&self, body: &'a Block, owned: &mut HashMap<Pos, Carried>) {
        for stmt in &body.stmts {
            walk_at(At::node(stmt), &mut |at| {
                if let Some(x) = at.cast::<FuncDef>() {
                    let carried = x.body.as_ref();
                    let carried = carried.and_then(|x| self.captures(at_block(x), owned));
                    let decl = at.head.and_then(|x| {
                        let by_node = &self.rules.declared.program.by_node;
                        by_node.get(&(self.rules.file, x.id))
                    });
                    if let (Some(carried), Some(&decl)) = (carried, decl) {
                        let pos = self.rules.program().decls[decl].pos;
                        owned.insert(pos, carried);
                    }
                }
                if is_region(at) {
                    return false;
                }
                if let (Some(x), Some(head)) = (at.cast::<Binding>(), at.head) {
                    let ty = self.type_of(At::node(&x.value));
                    let types = &self.rules.program().types;
                    let is_func = ty.is_some_and(|x| types.as_func(x).is_some());
                    let carried = self.carried(At::node(&x.value), owned).map(|x| x.0);
                    if let Some(carried) = carried {
                        let kept = match carried.captured {
                            true => is_func,
                            false => carried.what == Owned::Scope,
                        };
                        if kept {
                            owned.insert(head.pos, carried);
                        }
                    }
                }
                true
            });
        }
    }

    /// The first thing of `owned` that the body of a function names.
    fn captures(&self, body: At<'a>, owned: &HashMap<Pos, Carried>) -> Option<Carried> {
        let mut found: Option<Carried> = None;
        walk_at(body, &mut |at| {
            if let (None, Some(_), Some(head)) = (&found, at.cast::<Ident>(), at.head) {
                let of = self.defined(head.pos).and_then(|x| owned.get(&x));
                found = of.map(|x| Carried {
                    captured: true,
                    ..x.clone()
                });
            }
            found.is_none()
        });
        found
    }

    /// What leaves `body`: its value, that of each `return` and `break` that
    /// ends it, and what a call in it hands to another task.
    fn leavers(&self, body: &'a Block, scope: Option<Pos>) -> Vec<At<'a>> {
        let mut out = Vec::new();
        if let Some(last) = body.stmts.last() {
            out.push(match &last.kind {
                NodeKind::ExprStmt(x) => At::node(&x.expr),
                _ => At::node(last),
            });
        }
        for stmt in &body.stmts {
            self.leavers_in(At::node(stmt), scope, true, &mut out);
        }
        out
    }

    /// `own` is whether a `return` here ends the block.
    fn leavers_in(&self, at: At<'a>, scope: Option<Pos>, mut own: bool, out: &mut Vec<At<'a>>) {
        if at.cast::<FuncDef>().is_some() {
            return;
        }
        let ends = match (at.cast::<Return>(), at.cast::<Break>()) {
            (Some(x), _) => x.value.as_deref(),
            (_, Some(x)) => x.value.as_deref(),
            _ => None,
        };
        if own {
            out.extend(ends.map(At::node));
        }
        own &= at.cast::<Lambda>().is_none();
        // A pipe's stage is a call of its own, with the value it passes.
        if let Some(site) = whole_call(at) {
            out.extend(self.handed(site, scope).into_iter().map(At::node));
        }
        at.below(&mut |x| self.leavers_in(x, scope, own, out));
    }

    fn handed(&self, site: Site<'a>, scope: Option<Pos>) -> Vec<&'a Node> {
        let Some((owner, name)) = self.rules.std_call(site) else {
            return Vec::new();
        };
        let of = HAND_OFFS.iter().find(|x| x.0 == owner && x.1 == name);
        let Some((_, _, leaves, scope_param)) = of else {
            return Vec::new();
        };
        let argument = |param: &str| self.argument_named(site, param);
        if let (Some(param), Some(scope)) = (scope_param, scope) {
            let given = argument(param).and_then(|x| self.named(x));
            if given == Some(scope) {
                return Vec::new();
            }
        }
        leaves.iter().filter_map(|x| argument(x)).collect()
    }

    /// The argument written for the parameter `name` of what `site` calls.
    fn argument_named(&self, site: Site<'a>, name: &str) -> Option<&'a Node> {
        let decl = self.rules.call_at(site)?.decl?;
        let params = self.rules.declared.written_params(decl)?;
        let slot = params.iter().position(|x| *x.name == *name)?;
        self.rules.argument(site, slot)
    }

    /// What the value `at` carries of what `owned` holds, and the part of it
    /// that does.
    fn carried(&self, at: At<'a>, owned: &HashMap<Pos, Carried>) -> Option<(Carried, Pos)> {
        let mut found = None;
        self.each_part(at, true, &mut |part| {
            let carried = if let Some(site) = whole_call(part) {
                let call = self.rules.std_call(site);
                let spawns = matches!(call, Some((Item::Task, "spawn" | "spawn_with_timeout")));
                spawns.then(|| Carried {
                    what: Owned::Task,
                    name: "".into(),
                    captured: false,
                })
            } else if part.cast::<Ident>().is_some() {
                let defined = part.head.and_then(|x| self.defined(x.pos));
                defined.and_then(|x| owned.get(&x)).cloned()
            } else if let Some(x) = part.cast::<Lambda>() {
                self.captures(at_block(&x.body), owned)
            } else {
                None
            };
            found = carried.map(|x| (x, part.pos()));
            found.is_none()
        });
        found
    }

    /// Calls `visit` with each part that the value `at` is made of, until it
    /// answers false. `holders` is whether what a struct or a variant holds
    /// is a part.
    fn each_part(&self, at: At<'a>, holders: bool, visit: &mut dyn FnMut(At<'a>) -> bool) -> bool {
        let mut all = |nodes: Vec<&'a Node>| {
            let mut parts = nodes.into_iter().map(|x| At::node(passed(x)));
            parts.all(|x| self.each_part(x, holders, visit))
        };
        if let Some(x) = at.cast::<ExprStmt>() {
            return all(vec![&x.expr]);
        }
        if let Some(x) = at.cast::<GroupedExpr>() {
            return all(vec![&x.expr]);
        }
        if let Some(x) = at.cast::<TupleLit>() {
            return all(x.items.iter().collect());
        }
        if let Some(x) = at.cast::<ListLit>() {
            let spreads = x.spreads.iter().map(|x| &*x.head);
            let mut parts: Vec<&Node> = x.items.iter().chain(spreads).collect();
            parts.sort_by_key(|x| x.head.pos);
            return all(parts);
        }
        if let (Some(x), true) = (at.cast::<StructLit>(), holders) {
            let fields = x.fields.iter().chain(&x.positional).map(|x| &*x.value);
            return all(x.spread.as_deref().into_iter().chain(fields).collect());
        }
        if let (Some(site), true) = (whole_call(at), holders) {
            let program = self.rules.program();
            let decl = self.rules.call_at(site).and_then(|x| x.decl);
            if decl.is_some_and(|x| program.decls[x].kind == DeclKind::Variant) {
                return all(site.call.args.iter().collect());
            }
        }
        if let Some(x) = at.cast::<If>() {
            return self.each_part(at_block(&x.then), holders, visit)
                && x.otherwise
                    .as_deref()
                    .is_none_or(|x| self.each_part(At::node(x), holders, visit));
        }
        if let Some(x) = at.cast::<Block>() {
            return all(x.stmts.last().into_iter().collect());
        }
        if let Some(x) = at.cast::<Case>() {
            return all(x.branches.iter().map(|x| &*x.kind.body).collect());
        }
        visit(at)
    }

    /// Whether a value of `ty` that leaves a block holds a task, in what it
    /// is made of or, when `itself` is set, by being one.
    fn holds_task(&mut self, ty: TypeId, itself: bool) -> bool {
        self.finds_task(ty, itself, &mut HashSet::default())
    }

    fn finds_task(&mut self, ty: TypeId, inside: bool, seen: &mut HashSet<TypeId>) -> bool {
        let program = self.rules.program();
        if program.is_item(ty, Item::Task) {
            return inside;
        }
        if !seen.insert(ty) {
            return false;
        }
        let mut parts = Vec::new();
        match program.types.kind(ty) {
            TypeKind::Tuple(_) | TypeKind::Record(_) => {
                each_part(program.types.kind(ty), &mut |x| parts.push(x));
            }
            TypeKind::Named(decl, args) => {
                let list = program.known.is(*decl, Item::List);
                let shape = program.type_decl(*decl).map(|x| &x.shape);
                let opens = matches!(shape, Some(Shape::Struct { .. } | Shape::Enum { .. }));
                if list || opens {
                    parts.extend(args.iter().copied());
                }
                if opens {
                    let of = self.rules.declared.program.parts_of(ty);
                    parts.extend(of.into_iter().map(|x| x.ty));
                }
            }
            _ => {}
        }
        parts.into_iter().any(|x| self.finds_task(x, true, seen))
    }

    /// Looks at the use `at` of a function that lends a scope: one that takes
    /// a function of a `ConcurrentScope` and gives what that gives, of whose
    /// type only this use can say whether it holds a task.
    fn lent(&mut self, at: At<'a>, site: Option<Site<'a>>) {
        let Some(pos) = at.name_pos().filter(|x| !self.judged.contains(x)) else {
            return;
        };
        let elaboration = &self.rules.program().elaboration;
        let call: Option<&Call> = match site {
            Some(site) => self.rules.call_at(site),
            None => {
                let id = at.head.map(|x| (self.rules.file, x.id));
                id.and_then(|x| elaboration.references.get(&x))
            }
        };
        let Some(call) = call else {
            return;
        };
        self.judged.insert(pos);
        let (Some(decl), instance) = (call.decl, call.instance.clone()) else {
            return;
        };
        let lent = self.rules.declared.program.lent_params(decl);
        if lent.is_empty() {
            return;
        }
        let lender: Box<str> = at.name_text().into();
        let mut found = false;
        for arg in site.iter().flat_map(|x| &x.call.args) {
            let arg = passed(arg);
            if let NodeKind::Lambda(x) = &arg.kind {
                found |= self.lent_lambda(arg, x, &lender);
            }
        }
        if found {
            return;
        }
        for (param, id) in lent {
            let of = instance.iter().find(|x| x.0 == id).map(|x| x.1);
            if let Some(ty) = of.filter(|x| self.holds_task(*x, true)) {
                self.found.push((pos, Astray::Lent { lender, param, ty }));
                return;
            }
        }
    }

    fn lent_lambda(&mut self, node: &'a Node, x: &'a Lambda, lender: &str) -> bool {
        let body = &x.body.kind;
        let program = self.rules.program();
        let ty = self.type_of(At::node(node));
        let Some(of) = ty.and_then(|x| program.types.as_func(x)) else {
            return false;
        };
        let mut params = x.params.iter().zip(&of.params);
        let scope = params.find(|x| program.is_item(*x.1, Item::ConcurrentScope));
        let Some((param, _)) = scope.filter(|_| !body.stmts.is_empty()) else {
            return false;
        };
        let handles = self.handles(at_block(&x.body)).into_iter();
        let handles: Vec<_> = handles.map(|x| (x.pos, x.unsettled.name)).collect();
        let scope = Some((param.pos, &*param.name));
        self.leaving(body, scope, &handles, Some(lender))
    }
}

impl Program {
    /// The type parameters of the function `decl` that are part of what a
    /// function given a `ConcurrentScope` answers, wherever such a function
    /// is in what it takes, by name.
    fn lent_params(&mut self, decl: DeclId) -> BTreeMap<Box<str>, ParamId> {
        let mut out = BTreeMap::new();
        let params = match self.meaning(decl) {
            Meaning::Function(x) => self.types.as_func(x.ty).map(|x| x.params.to_vec()),
            Meaning::Member(x) => Some(x.params.clone()),
            _ => None,
        };
        for ty in params.unwrap_or_default() {
            self.lends(ty, &mut Vec::new(), &mut out);
        }
        out
    }

    fn lends(
        &mut self,
        ty: TypeId,
        opened: &mut Vec<DeclId>,
        out: &mut BTreeMap<Box<str>, ParamId>,
    ) {
        if let Some(f) = self.types.as_func(ty) {
            let ret = f.ret;
            if f.params
                .iter()
                .any(|&x| self.is_item(x, Item::ConcurrentScope))
            {
                self.each_param(ret, out);
            }
        }
        let mut parts = Vec::new();
        each_part(self.types.kind(ty), &mut |x| parts.push(x));
        let named = self.types.as_named(ty).map(|x| x.0);
        let named = named.filter(|x| !opened.contains(x));
        if let Some(decl) = named {
            opened.push(decl);
            parts.extend(self.parts_of(ty).into_iter().map(|x| x.ty));
        }
        for part in parts {
            self.lends(part, opened, out);
        }
        if named.is_some() {
            opened.pop();
        }
    }

    fn each_param(&self, ty: TypeId, out: &mut BTreeMap<Box<str>, ParamId>) {
        let kind = self.types.kind(ty);
        if let TypeKind::Param(id) = kind {
            let name = self.text(self.types.params[*id].name);
            out.insert(name.into(), *id);
        }
        each_part(kind, &mut |x| self.each_param(x, out));
    }
}

/// What a statement binds.
#[derive(Clone, Copy)]
enum Pattern<'a> {
    Name(&'a str),
    Of(&'a Node),
}

fn bound_from(at: At<'_>) -> Option<(Pattern<'_>, &Node)> {
    if let Some(x) = at.cast::<Binding>() {
        return Some((Pattern::Name(&x.name), &x.value));
    }
    let x = at.cast::<PatternBinding>()?;
    Some((Pattern::Of(&x.pattern), &x.value))
}

/// The call that `at` itself is, without what a pipe passes it.
fn whole_call(at: At<'_>) -> Option<Site<'_>> {
    Site::of(at).filter(|x| x.piped.is_none())
}

fn is_region(at: At<'_>) -> bool {
    at.cast::<ConcurrentBlock>().is_some()
        || at.cast::<Lambda>().is_some()
        || at.cast::<FuncDef>().is_some()
}

/// What a part of a region settles on every path through it that reaches its
/// end.
#[derive(Clone, Default)]
struct Settled {
    /// The handles, and every other name that is settled.
    names: HashSet<Pos>,
    /// The lambdas that settle a parameter of their own.
    lambdas: HashSet<NodeId>,
}

impl Settled {
    fn with(mut self, other: Settled) -> Settled {
        self.names.extend(other.names);
        self.lambdas.extend(other.lambdas);
        self
    }
}

/// One walk over a region.
///
/// A name settles what it stands for in an argument of a function that
/// settles, `Task.await(t)`; in an argument beside one,
/// `Iter.each(tasks, Task.cancel)`; and on the left of a pipe into either.
/// In a function's body its result does too, since its caller has the handle
/// then. A path that leaves the region by a jump asks for nothing: what it
/// returns into ends or awaits the tasks.
struct Settling<'t, 'r, 'a> {
    of: &'t Tasks<'r, 'a>,
    /// The handles that each statement binds.
    declared: HashMap<NodeId, Vec<Pos>>,
    handles: HashSet<Pos>,
    settled: HashSet<Pos>,
    /// The names that are a part of the region's result.
    results: HashSet<Pos>,
    /// The lambdas that settle a parameter of their own.
    settlers: HashSet<NodeId>,
    /// The first place each name is written that settles nothing.
    uses: HashMap<Pos, (Pos, Use)>,
    gaps: HashMap<Pos, Gap>,
}

struct Branch {
    settled: Settled,
    path: (Path, u32),
    leaves: bool,
}

impl<'a> Settling<'_, '_, 'a> {
    fn walk(&mut self, at: At<'a>, settling: bool, used: &Use) -> Settled {
        let line = at.pos().line;
        if at.cast::<FuncDef>().is_some() {
            return Settled::default();
        }
        if at.cast::<Ident>().is_some() {
            return self.name(at.pos(), settling, used);
        }
        if let Some(x) = at.cast::<FieldAccess>() {
            return self.walk(At::node(&x.object), settling, used);
        }
        if let Some(x) = at.cast::<Binding>() {
            let used = Use::Bound(x.name.clone());
            return self.walk(At::node(&x.value), settling, &used);
        }
        if let Some(x) = at.cast::<Lambda>() {
            let body = self.walk(at_block(&x.body), settling, &Use::Read);
            let own = at.head.map(|x| x.id);
            self.settlers
                .extend(own.filter(|x| body.lambdas.contains(x)));
            self.sometimes(&body, line, "inside a lambda, which may never run");
            return Settled::default();
        }
        if let Some(site) = whole_call(at) {
            return self.call(site, settling, used).1;
        }
        if let Some(x) = at.cast::<Block>() {
            let mut settled = Settled::default();
            for stmt in &x.stmts {
                settled = settled.with(self.walk(At::node(stmt), settling, used));
            }
            self.close(x, &settled);
            return settled;
        }
        if let Some(x) = at.cast::<If>() {
            let cond = x.cond.as_deref();
            let cond = cond.map(|x| self.walk(At::node(x), settling, used));
            let then = self.walk(at_block(&x.then), settling, used);
            let never = |id| self.never(id);
            let then_leaves = block_leaves(&x.then.kind, &never);
            let other = x.otherwise.as_deref();
            let other_leaves = other.is_some_and(|x| leaves(x, true, &never).any());
            let otherwise = other.map(|x| self.walk(At::node(x), settling, used));
            let missing = otherwise.is_none();
            let branches = [
                Branch {
                    settled: then,
                    path: (Path::Then, line),
                    leaves: then_leaves,
                },
                Branch {
                    settled: otherwise.unwrap_or_default(),
                    path: (if missing { Path::NoElse } else { Path::Else }, line),
                    leaves: other_leaves,
                },
            ];
            return cond.unwrap_or_default().with(self.join(&branches));
        }
        if let Some(x) = at.cast::<Case>() {
            let value = x.value.as_deref();
            let value = value.map(|x| self.walk(At::node(x), settling, used));
            let mut branches = Vec::new();
            for arm in &x.branches {
                let of = arm.head.pos.line;
                let tests = self.walk(At::node(&arm.kind.pattern), settling, used);
                self.sometimes(&tests, of, "in a `case` arm's condition");
                if let Some(guard) = &arm.kind.guard {
                    let guard = self.walk(At::node(guard), settling, used);
                    self.sometimes(&guard, of, "in a `case` arm's guard");
                }
                branches.push(Branch {
                    settled: self.walk(At::node(&arm.kind.body), settling, used),
                    path: (Path::Arm(of), line),
                    leaves: leaves(&arm.kind.body, true, &|id| self.never(id)).any(),
                });
            }
            return value.unwrap_or_default().with(self.join(&branches));
        }
        if let Some(x) = at.cast::<Binary>().filter(|x| x.op.0 == "|>") {
            let stage = At::node(&x.right);
            let (settles, settled, by) = match whole_call(stage) {
                Some(site) => {
                    let (settles, settled) = self.call(site, settling, used);
                    (settles, settled, At::node(&site.call.func))
                }
                None => {
                    let settled = self.walk(stage, settling, used);
                    let lambda = self.settlers.contains(&x.right.head.id);
                    (lambda || self.is_settler(stage), settled, stage)
                }
            };
            let by = Use::Passed(by.name_text().into());
            return settled.with(self.walk(At::node(&x.left), settling || settles, &by));
        }
        let mut settled = Settled::default();
        let mut below = Vec::new();
        at.below(&mut |x| below.push(x));
        for x in below {
            let of = self.walk(x, settling, used);
            match is_later(at, x) {
                true => self.sometimes(&of, x.pos().line, "where it may not run"),
                false => settled = settled.with(of),
            }
        }
        settled
    }

    fn name(&mut self, pos: Pos, settling: bool, used: &Use) -> Settled {
        let mut settled = Settled::default();
        let Some(of) = self.of.defined(pos) else {
            return settled;
        };
        if settling || self.results.contains(&pos) {
            settled.names.insert(of);
            settled.lambdas.extend(self.of.owners.get(&of));
            return settled;
        }
        let first = self.uses.get(&of).is_none_or(|x| pos < x.0);
        if first {
            self.uses.insert(of, (pos, used.clone()));
        }
        settled
    }

    /// What a call settles, and whether it settles its arguments: it is of a
    /// function that does, or one is among them.
    fn call(&mut self, site: Site<'a>, settling: bool, used: &Use) -> (bool, Settled) {
        let func = At::node(&site.call.func);
        let mut settles = self.is_settler(func);
        let args = site.call.args.iter().map(passed);
        let args: Vec<&Node> = args.collect();
        for arg in &args {
            if let NodeKind::Lambda(_) = &arg.kind {
                self.walk(At::node(arg), settling, used);
                settles |= self.settlers.contains(&arg.head.id);
            } else {
                settles |= self.is_settler(At::node(arg));
            }
        }
        let mut settled = self.walk(func, settling, used);
        let by = Use::Passed(func.name_text().into());
        for arg in args {
            if !matches!(arg.kind, NodeKind::Lambda(_)) {
                settled = settled.with(self.walk(At::node(arg), settling || settles, &by));
            }
        }
        (settles, settled)
    }

    /// What each of `branches` that reaches its end settles.
    fn join(&mut self, branches: &[Branch]) -> Settled {
        let live: Vec<&Branch> = branches.iter().filter(|x| !x.leaves).collect();
        let Some((first, rest)) = live.split_first() else {
            return Settled::default();
        };
        let mut all = first.settled.clone();
        for x in rest {
            all.names.retain(|y| x.settled.names.contains(y));
            all.lambdas.retain(|y| x.settled.lambdas.contains(y));
        }
        for x in &live {
            for of in x.settled.names.difference(&all.names) {
                let mut others = live.iter();
                let without = others.find(|x| !x.settled.names.contains(of));
                if let Some(other) = without.filter(|_| self.handles.contains(of)) {
                    let (path, line) = other.path;
                    self.gaps.entry(*of).or_insert(Gap::Path(path, line));
                }
            }
        }
        all
    }

    /// Notes that what `settled` holds is settled where it may not be.
    fn sometimes(&mut self, settled: &Settled, line: u32, inside: &'static str) {
        for of in settled.names.intersection(&self.handles) {
            let gap = Gap::Sometimes(line, inside);
            self.gaps.entry(*of).or_insert(gap);
        }
    }

    /// Decides the handles that `block` binds: those it settles on every path
    /// to its end, and all when no path reaches it.
    fn close(&mut self, block: &'a Block, settled: &Settled) {
        for stmt in &block.stmts {
            for of in self.declared.get(&stmt.head.id).into_iter().flatten() {
                let ends = || block_leaves(block, &|id| self.never(id));
                if settled.names.contains(of) || ends() {
                    self.settled.insert(*of);
                }
            }
        }
    }

    fn never(&self, id: NodeId) -> bool {
        let program = self.of.rules.program();
        let call = program.elaboration.calls.get(&(self.of.rules.file, id));
        call.is_some_and(|x| x.never_returns)
    }

    /// Whether `at` names a function that awaits or cancels what it is given.
    fn is_settler(&self, at: At<'a>) -> bool {
        let means = at.name_pos().and_then(|x| self.of.rules.means(x));
        let Some(Means::Decl(decl)) = means else {
            return false;
        };
        let of = self.of.rules.program().std_function(decl);
        matches!(of, Some((Item::Task, "await" | "outcome" | "cancel")))
    }
}

/// Whether `child`, right below `parent`, is evaluated only sometimes or
/// later.
fn is_later(parent: At<'_>, child: At<'_>) -> bool {
    if let Some(x) = parent.cast::<Binary>() {
        let right = child.head.map(|x| x.id) == Some(x.right.head.id);
        return right && matches!(x.op.0, "and" | "or");
    }
    if let Some(x) = parent.cast::<PatternBinding>() {
        return child.head.map(|x| x.id) != Some(x.value.head.id);
    }
    parent.cast::<nomi_syntax::ast::BindingElse>().is_some()
        || parent.cast::<Subtests>().is_some()
        || parent.cast::<GroupSubtests>().is_some()
        || parent.cast::<OnceBinding>().is_some()
}
