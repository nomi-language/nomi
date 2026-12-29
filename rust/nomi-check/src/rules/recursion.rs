//! A function that cannot return, as it calls itself with what it was given.
//!
//! Such a call repeats the call that is running. A function that renders,
//! compares or hashes its own arguments through the interface it answers for
//! is wrong wherever it does so, since the value takes the same path again.
//! Any other is wrong only when every path makes the call.
//!
//! A tail call grows no stack, and something done before it may be what a
//! loop is for. So a call in tail position counts only where nothing before
//! it on its path calls anything.

use nomi_syntax::ast::{
    Binary, Binding, Dbg, FieldAccess, FuncDef, InterfaceMethod, Node, NodeId, NodeKind, Param,
    StringInterp, StringPart,
};
use nomi_syntax::parser::MAX_DEPTH;
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::DeclId;
use crate::body::syntax::{operands, starts_at};
use crate::diagnostic::Problem;
use crate::elaborate::Fill;
use crate::known::Item;
use crate::program::{DeclKind, LocalKind, Meaning, Means, Shape};
use crate::source::Extent;
use crate::table::HashMap;
use crate::types::TypeKind;

use super::{bare, At, Rules, Site};

/// How a function calls itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Endless {
    /// Every path of `name` calls it as `call`.
    Itself { name: Box<str>, call: Box<str> },
    /// Each of `names` calls the next, and the last the first.
    Cycle(Vec<Box<str>>),
    /// `what` renders the value a `to_string` or an `inspect` is for, by
    /// `through` when it is not a call of it.
    Render {
        what: Box<str>,
        through: Option<Box<str>>,
        /// The value, where `Debug` may render it instead.
        value: Option<Box<str>>,
    },
    /// `what` compares or hashes what `function` of `ty` is given.
    Protocol {
        what: Box<str>,
        ty: Box<str>,
        function: Box<str>,
        interface: Box<str>,
        /// The same for a field of each.
        by_field: Box<str>,
    },
}

impl Endless {
    pub fn code(&self) -> &'static str {
        match self {
            Endless::Itself { .. } | Endless::Cycle(_) => "unconditional-recursion",
            Endless::Render { .. } => "recursive-render",
            Endless::Protocol { .. } => "recursive-protocol",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Endless::Itself { name, call } => format!(
                "every path through {name} calls {call} with the arguments it was given, so it \
                 never returns"
            ),
            Endless::Cycle(names) => {
                let first = &names[0];
                let rest = names[1..].join(", which calls ");
                let end = match names.len() {
                    2 => "neither returns",
                    _ => "none of them returns",
                };
                format!(
                    "{first} calls {rest}, which calls {first} with the same arguments, so {end}"
                )
            }
            Endless::Render {
                what,
                through: Some(through),
                ..
            } => format!("{what} calls {through}, the function being defined, so it never returns"),
            Endless::Render { what, .. } => format!(
                "{what} calls the function being defined with its own receiver, so it never returns"
            ),
            Endless::Protocol {
                what, ty, function, ..
            } => format!(
                "`{what}` calls {ty}'s `{function}`, the function being defined, with its own \
                 arguments, so it calls itself forever"
            ),
        }
    }

    pub fn help(&self) -> Option<String> {
        Some(match self {
            Endless::Itself { .. } => return None,
            Endless::Cycle(_) => {
                "give one of them a path that returns without the call, or change an argument on \
                 the way"
                    .into()
            }
            Endless::Render { value, .. } => {
                format!("Debug.inspect({}) renders its fields", value.as_ref()?)
            }
            Endless::Protocol {
                ty,
                interface,
                by_field,
                ..
            } => {
                let does = match &**interface {
                    "Hashable" => "hash",
                    _ => "compare",
                };
                format!(
                    "{does} the fields instead (`{by_field}`), or write `derive {interface} for \
                     {ty}`"
                )
            }
        })
    }
}

/// One function of the file.
struct Func<'a> {
    decl: DeclId,
    pos: Pos,
    name: &'a str,
    /// As a call writes it, `Foo.to_string`.
    called: String,
    params: &'a [Param],
    body: Body<'a>,
    /// Whether a call of it runs this body. One of an `open` default may run
    /// an implementor's own.
    certain: bool,
    /// Whether it is reported for calling itself. A default without a `self`
    /// is chosen by what its call must give, which another call may ask
    /// otherwise.
    reported: bool,
}

#[derive(Clone, Copy)]
enum Body<'a> {
    Block(&'a nomi_syntax::ast::Block),
    Value(&'a Node),
}

/// A call that a function makes on every path: of the function `of`, whose
/// parameter `i` is given the caller's parameter `args[i]`.
#[derive(Clone, PartialEq, Eq)]
struct Fact {
    of: usize,
    args: Vec<usize>,
}

/// Where a fact is from: a call in the function's own body, or a fact of a
/// function it calls.
type Via = Option<(usize, Fact)>;

#[derive(Clone, Default)]
struct Facts(Vec<(Fact, Via)>);

impl Facts {
    fn add(&mut self, fact: Fact, via: Via) {
        if self.get(&fact).is_none() {
            self.0.push((fact, via));
        }
    }

    fn get(&self, fact: &Fact) -> Option<&Via> {
        self.0.iter().find(|x| x.0 == *fact).map(|x| &x.1)
    }

    /// Those that `other` has too.
    fn common(mut self, other: &Facts) -> Facts {
        self.0.retain(|x| other.get(&x.0).is_some());
        self
    }
}

/// How far a function's facts are worked out.
#[derive(Clone)]
enum Summary {
    Unasked,
    Asked,
    Known(Facts),
}

struct Walk<'w, 'r, 'a> {
    rules: &'w Rules<'r, 'a>,
    funcs: &'w [Func<'a>],
    summaries: Vec<Summary>,
    /// The value of each binding, by where its name is.
    values: HashMap<Pos, &'a Node>,
    calls: HashMap<NodeId, bool>,
    exits: HashMap<NodeId, bool>,
    /// How many nodes are being followed, each a part of the one before it or
    /// of a function that one calls.
    depth: u32,
}

/// How many nodes are followed into each other. What is deeper is taken to
/// call nothing.
const MOST_FOLLOWED: u32 = 4 * MAX_DEPTH;

/// How many bindings a parameter is followed through.
const MOST_BINDINGS: usize = 16;

impl<'a> Rules<'_, 'a> {
    pub(super) fn recursion(&mut self) {
        let mut funcs: Vec<Func<'a>> = Vec::new();
        let mut values = HashMap::default();
        self.every(&mut |at| {
            let Some(head) = at.head else {
                return;
            };
            if let Some(x) = cast::<Binding>(at.shape) {
                values.insert(head.pos, &*x.value);
            }
            let decl = self.declared.by_node.get(&(self.file, head.id));
            let of = decl.and_then(|&decl| self.func(decl, head.pos, at));
            funcs.extend(of);
        });
        let mut walk = Walk {
            rules: self,
            summaries: vec![Summary::Unasked; funcs.len()],
            funcs: &funcs,
            values,
            calls: HashMap::default(),
            exits: HashMap::default(),
            depth: 0,
        };
        let mut found = Vec::new();
        for i in 0..funcs.len() {
            let own = walk.own_values(i);
            if !own.is_empty() || walk.is_the_machines(i) {
                // It is not followed as a part of others.
                walk.summaries[i] = Summary::Known(Facts::default());
            }
            found.extend(own);
        }
        let own: Vec<bool> = walk
            .summaries
            .iter()
            .map(|x| matches!(x, Summary::Unasked))
            .collect();
        let mut order: Vec<usize> = (0..funcs.len()).filter(|&i| own[i]).collect();
        order.sort_by_key(|&i| (funcs[i].pos.line, funcs[i].pos.col));
        walk.cycles(&order, &mut found);
        for (pos, what) in found {
            self.report(pos, Problem::Endless(what));
        }
    }

    fn func(&self, decl: DeclId, pos: Pos, at: At<'a>) -> Option<Func<'a>> {
        let program = self.program();
        let of = &program.decls[decl];
        let text = |x: DeclId| program.text(program.decls[x].name);
        if let Some(x) = cast::<FuncDef>(at.shape) {
            let owner = of.holder.and_then(|x| program.impls[x].receiver);
            return Some(Func {
                decl,
                pos,
                name: &x.name,
                called: match owner {
                    Some(owner) => format!("{}.{}", text(owner), x.name),
                    None => x.name.to_string(),
                },
                params: &x.params,
                body: Body::Block(&x.body.as_ref()?.kind),
                certain: true,
                reported: true,
            });
        }
        let x = cast::<InterfaceMethod>(at.shape)?;
        let interface = of.parent?;
        let Meaning::Member(member) = program.meaning(decl) else {
            return None;
        };
        let takes_self = match program.type_decl(interface).map(|x| &x.shape) {
            Some(Shape::Interface { self_param, .. }) => {
                let is_self = |x| *program.types.kind(x) == TypeKind::Param(*self_param);
                member.params.iter().any(|&x| is_self(x))
            }
            _ => false,
        };
        (takes_self || !x.open).then_some(Func {
            decl,
            pos,
            name: &x.name,
            called: format!("{}.{}", text(interface), x.name),
            params: &x.params,
            body: Body::Value(x.body.as_deref()?),
            certain: !x.open,
            reported: takes_self,
        })
    }
}

impl<'a> Walk<'_, '_, 'a> {
    /// Reports each function whose every path comes back to it, and a cycle
    /// once, at its first function.
    fn cycles(&mut self, order: &[usize], found: &mut Vec<(Extent, Endless)>) {
        let mut reported = Vec::new();
        for &i in order.iter().filter(|&&i| self.funcs[i].reported) {
            let back = Fact {
                of: i,
                args: (0..self.funcs[i].params.len()).collect(),
            };
            let summary = self.summary(i);
            let Some(mut via) = summary.get(&back).cloned() else {
                continue;
            };
            let mut cycle = vec![i];
            while let Some((through, fact)) = via.take() {
                if cycle.len() > order.len() {
                    break;
                }
                cycle.push(through);
                via = self.summary(through).get(&fact).cloned().flatten();
            }
            // Only the start may be one that a call is not certain to run.
            let place = |i: usize| (self.funcs[i].pos.line, self.funcs[i].pos.col);
            if self.funcs[i].certain {
                let all = 0..cycle.len();
                let first = all.min_by_key(|&x| place(cycle[x])).unwrap_or_default();
                cycle.rotate_left(first);
            }
            if reported.contains(&cycle[0]) {
                continue;
            }
            reported.push(cycle[0]);
            let of = &self.funcs[cycle[0]];
            let what = match cycle.len() {
                1 => {
                    let names: Vec<&str> = of.params.iter().map(|x| &*x.name).collect();
                    Endless::Itself {
                        name: of.name.into(),
                        call: format!("{}({})", of.called, names.join(", ")).into(),
                    }
                }
                _ => {
                    let names = cycle.iter().map(|&x| self.funcs[x].called.as_str().into());
                    Endless::Cycle(names.collect())
                }
            };
            found.push((of.pos.into(), what));
        }
    }

    /// The calls with only its own parameters that a function makes on every
    /// path, with those of the functions it calls so. One that is asked for
    /// again while it is worked out has none.
    fn summary(&mut self, i: usize) -> Facts {
        match &self.summaries[i] {
            Summary::Asked => return Facts::default(),
            Summary::Known(facts) => return facts.clone(),
            Summary::Unasked => {}
        }
        self.summaries[i] = Summary::Asked;
        let mut facts = Facts::default();
        match self.funcs[i].body {
            Body::Block(x) => self.must_in(i, x, true, true, &mut facts),
            Body::Value(x) => self.must(i, x, true, true, &mut facts),
        }
        // What is said of a function that is done is in its own summary.
        let done = |x: usize| matches!(self.summaries[x], Summary::Known(_));
        facts.0.retain(|x| x.0.of == i || !done(x.0.of));
        self.summaries[i] = Summary::Known(facts.clone());
        facts
    }

    fn add_call(&mut self, fact: Fact, facts: &mut Facts) {
        let of = fact.of;
        facts.add(fact.clone(), None);
        if !self.funcs[of].certain {
            return;
        }
        for (next, _) in self.summary(of).0 {
            let args = next.args.iter().map(|&x| fact.args[x]).collect();
            let more = Fact { of: next.of, args };
            facts.add(more, Some((of, next)));
        }
    }

    /// The parameter of `i` that `node` is, by its name or through bindings.
    fn param(&self, i: usize, node: &Node) -> Option<usize> {
        let mut node = node;
        for _ in 0..MOST_BINDINGS {
            node = bare(node);
            let NodeKind::Ident(_) = &node.kind else {
                return None;
            };
            let Means::Local(id) = self.rules.means(node.head.pos)? else {
                return None;
            };
            let local = self.rules.program().locals[id];
            if local.kind == LocalKind::Param {
                let mut params = self.funcs[i].params.iter();
                return params.position(|x| x.pos == local.pos && x.destructure.is_none());
            }
            node = self.values.get(&local.pos)?;
        }
        None
    }

    /// The call that `at` makes of a function of the file with nothing but
    /// parameters of `i`.
    fn own_call(&self, i: usize, at: At<'a>) -> Option<Fact> {
        let site = Site::of(at).filter(|x| x.call.type_args.is_empty())?;
        let of = self.callee(i, site)?;
        let call = self.rules.call_at(site)?;
        let given = |fill: &Fill| {
            let mut args = site.args().filter(|x| x.0 == *fill);
            self.param(i, super::passed(args.next()?.1))
        };
        let args: Option<Vec<usize>> = call.slots.iter().map(given).collect();
        Some(Fact { of, args: args? })
    }

    fn callee(&self, i: usize, site: Site<'a>) -> Option<usize> {
        let at = At::node(bare(&site.call.func));
        if self.is_own(i, at) {
            return Some(i);
        }
        let Means::Decl(decl) = self.rules.means(at.name_pos()?)? else {
            return None;
        };
        self.funcs.iter().position(|x| x.decl == decl)
    }

    /// Whether `at` names the function `i`, or the one of its interface that
    /// it answers for.
    fn is_own(&self, i: usize, at: At<'a>) -> bool {
        let Some(Means::Decl(decl)) = at.name_pos().and_then(|x| self.rules.means(x)) else {
            return false;
        };
        let own = self.funcs[i].decl;
        let program = self.rules.program();
        let name = program.decls[own].name;
        let named = cast::<FieldAccess>(at.shape).and_then(|x| {
            let of = At::node(&x.object);
            match self.rules.means(of.head?.pos)? {
                Means::Decl(decl) => Some(decl),
                _ => None,
            }
        });
        let interface = self.interface(i).filter(|&x| named == Some(x));
        decl == own || interface.is_some_and(|x| program.members.get(&(x, name)) == Some(&decl))
    }

    /// The interface whose impl the function `i` is of.
    fn interface(&self, i: usize) -> Option<DeclId> {
        let program = self.rules.program();
        let holder = program.decls[self.funcs[i].decl].holder?;
        program.impls[holder].interface
    }

    /// The type that the function `i` is for.
    fn receiver(&self, i: usize) -> Option<DeclId> {
        let program = self.rules.program();
        let holder = program.decls[self.funcs[i].decl].holder?;
        program.impls[holder].receiver
    }

    fn of_std(&self) -> bool {
        &*self.rules.declared.sources[self.rules.file].package == "std"
    }

    /// Whether the machine answers for the function, whose body says so by
    /// calling it.
    fn is_the_machines(&self, i: usize) -> bool {
        let program = self.rules.program();
        let host = |x: DeclId| program.decls[x].kind == DeclKind::HostType;
        let debug = |x| program.known.is(x, Item::Debug);
        self.of_std() && self.receiver(i).is_some_and(host) && self.interface(i).is_some_and(debug)
    }

    /// What renders, compares or hashes the arguments of a function that is
    /// what does so for its type.
    fn own_values(&self, i: usize) -> Vec<(Extent, Endless)> {
        let program = self.rules.program();
        let interface = self.interface(i).and_then(|x| program.known.item(x));
        let of = &self.funcs[i];
        let declared = self.receiver(i).is_some_and(|x| {
            use DeclKind::{Distinct, Enum, Struct};
            matches!(program.decls[x].kind, Struct | Enum | Distinct)
        });
        let compares = declared && !self.of_std();
        let ops: &[&str] = match (interface, of.name, of.params.len()) {
            (Some(Item::Display), "to_string", 1) | (Some(Item::Debug), "inspect", 1) => {
                let machines = self.is_the_machines(i);
                return if machines {
                    Vec::new()
                } else {
                    self.renders(i)
                };
            }
            (Some(Item::Equatable), "equal?", 2) if compares => &["==", "!="],
            (Some(Item::Comparable), "compare", 2) if compares => &["<", ">", "<=", ">="],
            (Some(Item::Hashable), "hash", 1) if compares => &[],
            _ => return Vec::new(),
        };
        let field = |i: usize| format!("{}.field", of.params[i].name);
        let (interface, by_field) = match interface {
            Some(Item::Equatable) => ("Equatable", format!("{} == {}", field(0), field(1))),
            Some(Item::Comparable) => {
                let both = format!("Comparable.compare({}, {})", field(0), field(1));
                ("Comparable", both)
            }
            _ => ("Hashable", format!("Hashable.hash({})", field(0))),
        };
        let ty = self
            .receiver(i)
            .map_or("", |x| program.text(program.decls[x].name));
        let mut found = Vec::new();
        self.walk_body(i, &mut |at| {
            let is_own = |x: &Node| self.param(i, x).is_some();
            let compared = cast::<Binary>(at.shape).filter(|x| ops.contains(&x.op.0));
            let compared = compared.filter(|x| is_own(&x.left) && is_own(&x.right));
            let (pos, what) = if let Some(x) = compared {
                let (left, right) = (value_text(&x.left), value_text(&x.right));
                (starts_at(&x.left), format!("{left} {} {right}", x.op.0))
            } else {
                let site = Site::of(at).filter(|x| x.call.type_args.is_empty());
                let Some(site) = site else {
                    return;
                };
                let func = At::node(bare(&site.call.func));
                let args: Vec<&Node> = site.args().map(|x| super::passed(x.1)).collect();
                let whole = args.len() == of.params.len() && args.iter().all(|x| is_own(x));
                if !whole || !self.is_own(i, func) {
                    return;
                }
                let args: Vec<&str> = args.into_iter().map(value_text).collect();
                let pos = site.piped.unwrap_or(&site.call.func);
                (
                    starts_at(pos),
                    format!("{}({})", func.name_text(), args.join(", ")),
                )
            };
            let what = Endless::Protocol {
                what: what.into(),
                ty: ty.into(),
                function: of.name.into(),
                interface: interface.into(),
                by_field: by_field.as_str().into(),
            };
            let (start, end) = (pos, at.head.map_or(Pos::default(), |x| x.span.end));
            found.push((Extent { start, end }, what));
        });
        found
    }

    fn renders(&self, i: usize) -> Vec<(Extent, Endless)> {
        let of = &self.funcs[i];
        let display = of.name == "to_string";
        let interface = if display { "Display" } else { "Debug" };
        let through = format!("{interface}.{}({})", of.name, of.params[0].name);
        let value = display.then(|| Box::<str>::from(&*of.params[0].name));
        let is_own = |x: &Node| self.param(i, x) == Some(0);
        let mut found = Vec::new();
        self.walk_body(i, &mut |at| {
            let mut add = |at: Extent, what: String, itself: bool| {
                let through = (!itself).then(|| through.as_str().into());
                let what = what.into();
                let value = value.clone();
                found.push((
                    at,
                    Endless::Render {
                        what,
                        through,
                        value,
                    },
                ));
            };
            if let Some(x) = cast::<StringInterp>(at.shape).filter(|_| display) {
                for part in &x.parts {
                    if let StringPart::Expr(x) = part {
                        if is_own(&x.expr) {
                            let what = format!("\"${{{}}}\"", value_text(&x.expr));
                            add(Extent::from(&*x.expr), what, false);
                        }
                    }
                }
            }
            let shown = cast::<Dbg>(at.shape).and_then(|x| x.expr.as_deref());
            if let (Some(x), Some(head)) = (shown.filter(|x| !display && is_own(x)), at.head) {
                add(Extent::from(head), format!("dbg {}", value_text(x)), false);
            }
            let site = Site::of(at).filter(|x| x.call.type_args.is_empty());
            let Some(site) = site else {
                return;
            };
            let args: Vec<&Node> = site.args().map(|x| x.1).collect();
            let [arg] = args[..] else {
                return;
            };
            if !is_own(arg) {
                return;
            }
            let func = At::node(bare(&site.call.func));
            let itself = self.is_own(i, func);
            if itself || self.shows(site, display) {
                let start = starts_at(site.piped.unwrap_or(&site.call.func));
                let end = at.head.map_or(Pos::default(), |x| x.span.end);
                let what = format!("{}({})", func.name_text(), value_text(arg));
                add(Extent { start, end }, what, itself);
            }
        });
        found
    }

    /// Whether `site` calls the function of `std::io` that shows a value by
    /// `Display`, or else by `Debug`.
    fn shows(&self, site: Site<'a>, display: bool) -> bool {
        let func = At::node(bare(&site.call.func));
        let program = self.rules.program();
        let Some(Means::Decl(decl)) = func.name_pos().and_then(|x| self.rules.means(x)) else {
            return false;
        };
        let of = &program.decls[decl];
        let module = &self.rules.declared.sources[of.file].module;
        let qualified = matches!(site.call.func.kind, NodeKind::FieldAccess(_));
        qualified
            && &**module == "std/io"
            && match program.text(of.name) {
                "print" | "write" => display,
                "inspect" => !display,
                _ => false,
            }
    }

    fn walk_body(&self, i: usize, visit: &mut dyn FnMut(At<'a>)) {
        let view = match self.funcs[i].body {
            Body::Block(x) => return walk_all(x.stmts.view(), visit),
            Body::Value(x) => x.view(),
        };
        walk_all(view, visit);
    }

    // What a body does on every path.

    fn must_in(
        &mut self,
        i: usize,
        block: &'a nomi_syntax::ast::Block,
        tail: bool,
        mut clean: bool,
        facts: &mut Facts,
    ) {
        for (at, stmt) in block.stmts.iter().enumerate() {
            let last = at + 1 == block.stmts.len();
            self.must(i, stmt, tail && last, clean, facts);
            if self.may_exit(stmt) {
                return;
            }
            clean &= !self.may_call(stmt);
        }
    }

    /// Adds the calls with only parameters of `i` that `node` always makes
    /// before it is done. `tail` is whether its value is the function's, and
    /// `clean` whether nothing before it may have called anything.
    fn must(&mut self, i: usize, node: &'a Node, tail: bool, clean: bool, facts: &mut Facts) {
        if let Some(fact) = self.own_call(i, At::node(node)) {
            if !tail || clean {
                self.add_call(fact, facts);
            }
            return;
        }
        if self.depth == MOST_FOLLOWED {
            return;
        }
        self.depth += 1;
        self.must_inside(i, node, tail, clean, facts);
        self.depth -= 1;
    }

    fn must_inside(
        &mut self,
        i: usize,
        node: &'a Node,
        tail: bool,
        clean: bool,
        facts: &mut Facts,
    ) {
        match &node.kind {
            NodeKind::ExprStmt(x) => self.must(i, &x.expr, tail, clean, facts),
            NodeKind::GroupedExpr(x) => self.must(i, &x.expr, tail, clean, facts),
            NodeKind::Ascription(x) => self.must(i, &x.value, tail, clean, facts),
            NodeKind::Block(x) => self.must_in(i, x, tail, clean, facts),
            NodeKind::Return(x) => {
                if let Some(x) = &x.value {
                    self.must(i, x, true, clean, facts);
                }
            }
            NodeKind::Binding(_)
            | NodeKind::PatternBinding(_)
            | NodeKind::With(_)
            | NodeKind::TryOp(_)
            | NodeKind::Unwrap(_)
            | NodeKind::Dbg(_)
            | NodeKind::Unary(_)
            | NodeKind::Is(_)
            | NodeKind::FieldAccess(_)
            | NodeKind::NamedArg(_)
            | NodeKind::Call(_)
            | NodeKind::Binary(_)
            | NodeKind::StringInterp(_)
            | NodeKind::ListLit(_)
            | NodeKind::TupleLit(_) => {
                self.must_all(i, operands(node), clean, facts);
            }
            NodeKind::If(x) => {
                let (Some(cond), Some(otherwise)) = (&x.cond, &x.otherwise) else {
                    return;
                };
                self.must(i, cond, false, clean, facts);
                if self.may_exit(cond) {
                    return;
                }
                let clean = clean && !self.may_call(cond);
                let mut then = Facts::default();
                self.must_in(i, &x.then.kind, tail, clean, &mut then);
                if then.0.is_empty() {
                    return;
                }
                let mut other = Facts::default();
                self.must(i, otherwise, tail, clean, &mut other);
                for (fact, via) in then.common(&other).0 {
                    facts.add(fact, via);
                }
            }
            NodeKind::Case(x) => self.must_case(i, x, tail, clean, facts),
            _ => {}
        }
    }

    fn must_case(
        &mut self,
        i: usize,
        x: &'a nomi_syntax::ast::Case,
        tail: bool,
        mut clean: bool,
        facts: &mut Facts,
    ) {
        if let Some(value) = &x.value {
            self.must(i, value, false, clean, facts);
            if self.may_exit(value) {
                return;
            }
            clean &= !self.may_call(value);
        }
        for guard in x.branches.iter().filter_map(|x| x.kind.guard.as_ref()) {
            if self.may_exit(guard) {
                return;
            }
            clean &= !self.may_call(guard);
        }
        let mut common: Option<Facts> = None;
        for branch in &x.branches {
            let mut arm = Facts::default();
            self.must(i, &branch.kind.body, tail, clean, &mut arm);
            let all = match common {
                None => arm,
                Some(all) => all.common(&arm),
            };
            if all.0.is_empty() {
                return;
            }
            common = Some(all);
        }
        for (fact, via) in common.unwrap_or_default().0 {
            facts.add(fact, via);
        }
    }

    fn must_all(&mut self, i: usize, nodes: Vec<&'a Node>, mut clean: bool, facts: &mut Facts) {
        for node in nodes {
            self.must(i, node, false, clean, facts);
            if self.may_exit(node) {
                return;
            }
            clean &= !self.may_call(node);
        }
    }

    /// Whether `node` may call something. A form that is not known to do
    /// without is taken to.
    fn may_call(&mut self, node: &Node) -> bool {
        if let Some(&known) = self.calls.get(&node.head.id) {
            return known;
        }
        let found = match &node.kind {
            NodeKind::Binary(x) => {
                let plain = self.is_plain(&x.left) && self.is_plain(&x.right);
                let by_impl = !plain && !matches!(x.op.0, "and" | "or");
                x.op.0 == "|>" || by_impl || self.may_call(&x.left) || self.may_call(&x.right)
            }
            NodeKind::Unary(x) => !self.is_plain(&x.right) || self.may_call(&x.right),
            NodeKind::Block(x) => x.stmts.iter().any(|x| self.may_call(x)),
            NodeKind::If(x) => {
                x.cond_pattern.is_some()
                    || x.cond.as_ref().is_some_and(|x| self.may_call(x))
                    || x.then.kind.stmts.iter().any(|x| self.may_call(x))
                    || x.otherwise.as_ref().is_some_and(|x| self.may_call(x))
            }
            NodeKind::ExprStmt(_)
            | NodeKind::GroupedExpr(_)
            | NodeKind::Binding(_)
            | NodeKind::Return(_)
            | NodeKind::FieldAccess(_)
            | NodeKind::ListLit(_)
            | NodeKind::TupleLit(_) => operands(node).into_iter().any(|x| self.may_call(x)),
            _ => !does_nothing(node),
        };
        self.calls.insert(node.head.id, found);
        found
    }

    /// Whether `node` may leave the function before it is done. A form that
    /// is not known not to is taken to.
    fn may_exit(&mut self, node: &Node) -> bool {
        if let Some(&known) = self.exits.get(&node.head.id) {
            return known;
        }
        let found = match &node.kind {
            NodeKind::PatternBinding(x) => x.otherwise.is_some() || self.may_exit(&x.value),
            NodeKind::Binary(x) => self.may_exit(&x.left) || self.may_exit(&x.right),
            NodeKind::Block(x) => x.stmts.iter().any(|x| self.may_exit(x)),
            NodeKind::If(x) => {
                x.cond.as_ref().is_some_and(|x| self.may_exit(x))
                    || x.then.kind.stmts.iter().any(|x| self.may_exit(x))
                    || x.otherwise.as_ref().is_some_and(|x| self.may_exit(x))
            }
            NodeKind::Case(x) => {
                x.value.as_ref().is_some_and(|x| self.may_exit(x))
                    || x.branches.iter().any(|x| {
                        let guard = x.kind.guard.as_ref();
                        guard.is_some_and(|x| self.may_exit(x)) || self.may_exit(&x.kind.body)
                    })
            }
            NodeKind::Then(_) | NodeKind::Tap(_) => false,
            NodeKind::ExprStmt(_)
            | NodeKind::GroupedExpr(_)
            | NodeKind::Binding(_)
            | NodeKind::Dbg(_)
            | NodeKind::Unwrap(_)
            | NodeKind::FieldAccess(_)
            | NodeKind::Unary(_)
            | NodeKind::Is(_)
            | NodeKind::Ascription(_)
            | NodeKind::NamedArg(_)
            | NodeKind::Call(_)
            | NodeKind::StringInterp(_)
            | NodeKind::ListLit(_)
            | NodeKind::TupleLit(_) => operands(node).into_iter().any(|x| self.may_exit(x)),
            _ => !does_nothing(node),
        };
        self.exits.insert(node.head.id, found);
        found
    }

    /// Whether the operators of `node`'s type call nothing.
    fn is_plain(&self, node: &Node) -> bool {
        const PLAIN: &[Item] = &[
            Item::Int,
            Item::Float,
            Item::Decimal,
            Item::String,
            Item::Byte,
            Item::Bytes,
            Item::Codepoint,
            Item::Bool,
            Item::True,
            Item::False,
            Item::Unit,
            Item::Infallible,
            Item::Range,
            Item::AssertionFailure,
        ];
        let program = self.rules.program();
        let ty = program.values.get(&(self.rules.file, node.head.id));
        let decl = ty.and_then(|&x| program.types.as_named(x)).map(|x| x.0);
        let item = decl.and_then(|x| program.known.item(x));
        item.is_some_and(|x| PLAIN.contains(&x))
    }
}

fn walk_all<'a>(view: nomi_syntax::shape::View<'a>, visit: &mut dyn FnMut(At<'a>)) {
    walk(view, &mut |head, shape| {
        visit(At { head, shape });
        true
    });
}

/// Whether working out `node` calls nothing and leaves nothing.
fn does_nothing(node: &Node) -> bool {
    matches!(
        node.kind,
        NodeKind::Ident(_)
            | NodeKind::TypeIdent(_)
            | NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::DecimalLit(_)
            | NodeKind::PercentLit(_)
            | NodeKind::CodepointLit(_)
            | NodeKind::StringLit(_)
            | NodeKind::Lambda(_)
            | NodeKind::FuncDef(_)
    )
}

/// A name, as a message writes a value.
fn value_text(node: &Node) -> &str {
    match &bare(node).kind {
        NodeKind::Ident(x) => &x.name,
        NodeKind::TypeIdent(x) => &x.name,
        _ => "...",
    }
}
