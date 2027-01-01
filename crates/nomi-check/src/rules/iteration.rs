//! Where a `break` and a `continue` have an iteration to act on.
//!
//! Each leaves only the function it is written in, as a signal to the
//! function of std that runs it for each item. So a lambda may hold one when
//! it is passed as such a callback, and a function outside any type that
//! holds one may only be passed as one.

use nomi_syntax::ast::{
    Break, Continue, FieldAccess, FuncDef, Head, ImportBlock, ImportStmt, Lambda, NodeKind,
    TestDecl, Visibility,
};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::DeclId;
use crate::body::syntax::starts_at;
use crate::diagnostic::{Diagnostic, Problem};
use crate::known::Item;
use crate::print::spelled;
use crate::source::Extent;

use super::{bare, passed, At, Rules, Site};

/// The `break` and the `continue` in a body, but for those of the functions
/// written in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signals {
    pub breaks: Option<Pos>,
    pub continues: Option<Pos>,
}

impl Signals {
    pub(crate) fn of(body: &dyn Field) -> Signals {
        let mut out = Signals::default();
        walk(body.view(), &mut |head, shape| {
            let pos = head.map(|x| x.pos);
            if cast::<Break>(shape).is_some() {
                out.breaks = out.breaks.or(pos);
            } else if cast::<Continue>(shape).is_some() {
                out.continues = out.continues.or(pos);
            }
            cast::<Lambda>(shape).is_none() && cast::<FuncDef>(shape).is_none()
        });
        out
    }

    fn of_function(x: &FuncDef) -> Signals {
        x.body.as_ref().map(|x| Signals::of(x)).unwrap_or_default()
    }

    pub(crate) fn any(self) -> bool {
        self.breaks.or(self.continues).is_some()
    }

    fn first(self) -> Option<Pos> {
        let both = self.breaks.into_iter().chain(self.continues);
        both.min_by_key(|x| (x.line, x.col))
    }

    /// `` `break` and `continue` ``
    fn words(self) -> &'static str {
        match (self.breaks, self.continues) {
            (Some(_), Some(_)) => "`break` and `continue`",
            (Some(_), None) => "`break`",
            _ => "`continue`",
        }
    }
}

/// A function of std that calls another for each item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Iteration {
    owner: Item,
    name: &'static str,
    /// Which parameter takes the callback.
    callback: usize,
    /// How many values the callback takes.
    takes: usize,
}

/// Those that catch a `break` and a `continue`. `Iter.sort_with` does not: a
/// comparison is no step of an iteration.
const ITERATIONS: &[Iteration] = {
    const fn over(owner: Item, name: &'static str) -> Iteration {
        Iteration {
            owner,
            name,
            callback: 1,
            takes: 1,
        }
    }
    const fn fold(name: &'static str) -> Iteration {
        Iteration {
            owner: Item::Iter,
            name,
            callback: 2,
            takes: 2,
        }
    }
    &[
        over(Item::Iter, "loop"),
        fold("reduce"),
        fold("map_reduce"),
        over(Item::Iter, "each"),
        over(Item::Iter, "find"),
        over(Item::Iter, "any_match?"),
        over(Item::Iter, "all_match?"),
        over(Item::Iter, "iterate"),
        over(Item::Iter, "map"),
        fold("scan"),
        over(Item::Iter, "filter"),
        over(Item::Iter, "take_while"),
        over(Item::Iter, "drop_while"),
        over(Item::Iter, "flat_map"),
        over(Item::Map, "map_values"),
        over(Item::Map, "map_keys"),
    ]
};

impl Iteration {
    fn is(self, name: &str) -> bool {
        self.owner == Item::Iter && self.name == name
    }

    /// Whether the callback gives the state that the next one takes.
    fn steps(self) -> bool {
        matches!(self.name, "reduce" | "scan" | "loop")
    }

    fn asks(self) -> bool {
        matches!(
            self.name,
            "filter" | "find" | "any_match?" | "all_match?" | "take_while" | "drop_while"
        )
    }

    /// Whether `x`, by how it is written, can be the callback.
    fn takes(self, x: &FuncDef) -> bool {
        if x.params.len() != self.takes {
            return false;
        }
        let ret = x.return_type_expr.as_deref().map(spelled);
        if self.steps() {
            let state = x.params[0].type_annotation.as_deref().map(spelled);
            return state.is_some() && state == ret;
        }
        !self.asks() || ret.as_deref() == Some("Bool")
    }

    /// A call that passes the function `name`.
    fn call(self, name: &str) -> String {
        let owner = match self.owner {
            Item::Map => "Map",
            _ => "Iter",
        };
        let first = match (self.owner, self.name) {
            (Item::Map, _) => "m",
            (_, "loop") => "<start>",
            (_, "iterate") => "seed",
            _ if self.takes == 2 => "xs, <start>",
            _ => "xs",
        };
        format!("{owner}.{}({first}, {name})", self.name)
    }

    /// The call to write in place of a use of the function `x` as `name`
    /// that is in the callback of `within`.
    fn example(x: &FuncDef, name: &str, within: Option<Iteration>) -> Option<Box<str>> {
        let usual = |name| ITERATIONS.iter().copied().find(move |x| x.is(name));
        let mut all = within
            .into_iter()
            .chain(usual("map"))
            .chain(usual("reduce"));
        all.find(|of| of.takes(x)).map(|of| of.call(name).into())
    }
}

/// What is wrong with a use of `break`, of `continue`, or of a function that
/// holds one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Misplaced {
    /// Nothing catches the keyword.
    Stray(&'static str),
    /// A use of a function other than as a callback. `called` is whether it
    /// is a call.
    Use {
        name: Box<str>,
        signals: Signals,
        called: bool,
        example: Option<Box<str>>,
        /// Whether it is in the callback of an iteration.
        within: bool,
    },
    /// Nothing passes the function as a callback, or the language calls it.
    Uncaught(Box<str>),
    /// A `continue` in the step of an `Iter.iterate`.
    Iterate,
    /// A state for an `Iter.loop` whose callback takes none.
    StateOfNone,
}

impl Misplaced {
    pub fn message(&self) -> String {
        match self {
            Misplaced::Stray(keyword) => format!(
                "'{keyword}' can only be used inside an iter-callback (e.g. a lambda passed to \
                 Iter.map/Iter.filter/Iter.loop/etc.)"
            ),
            Misplaced::Use {
                name,
                signals,
                called,
                example,
                ..
            } => {
                let rule = match called {
                    true => "so it cannot be called: pass it",
                    false => "so it can only be passed",
                };
                let example = example.as_ref().map(|x| format!(", as in `{x}`"));
                let uses = signals.words();
                format!(
                    "`{name}` uses {uses}, {rule} as an iteration callback itself{}",
                    example.unwrap_or_default()
                )
            }
            Misplaced::Uncaught(name) => format!(
                "'{name}' uses break/continue but has no iter-callback call site — break/continue \
                 can only be used where an iter-callback (Iter.map/Iter.filter/Iter.loop/etc.) can \
                 catch them"
            ),
            Misplaced::Iterate => "`continue` in an `Iter.iterate` step has no next state to go \
                                   on to: the step's answer is the next state"
                .into(),
            Misplaced::StateOfNone => "a stateless `Iter.loop` takes no starting state".to_string(),
        }
    }
}

impl Misplaced {
    pub(crate) fn help(&self) -> Option<String> {
        let Misplaced::Use {
            name,
            signals,
            within: true,
            ..
        } = self
        else {
            return None;
        };
        let words = signals.words();
        Some(format!(
            "to decide in this callback instead, return an `Option` or an enum from `{name}` and \
             write {words} here"
        ))
    }
}

/// What the walk over the uses of a file's functions has found.
#[derive(Default)]
struct Uses {
    /// The functions with a `break` or a `continue` that are used.
    used: Vec<DeclId>,
    found: Vec<(Extent, Misplaced)>,
}

impl<'a> Rules<'_, 'a> {
    pub(super) fn placement(&mut self) {
        let mut uses = Uses::default();
        for node in self.tree() {
            self.uses(At::node(node), None, &mut uses);
        }
        let Uses { used, mut found } = uses;
        for node in self.tree() {
            let NodeKind::FuncDef(x) = &node.kind else {
                continue;
            };
            // The language calls these, and is no iteration.
            let run = x.export || matches!(&*x.name, "main" | "boot");
            let unused = || {
                let decl = self
                    .declared
                    .program
                    .by_node
                    .get(&(self.file, node.head.id));
                // Another file may pass one that it can name to an iteration,
                // which gives each callback a value.
                let is_local = x.visibility == Visibility::Private || x.params.is_empty();
                is_local && decl.is_some_and(|x| !used.contains(x))
            };
            if let Some(pos) = Signals::of_function(x).first().filter(|_| run || unused()) {
                found.push((pos.into(), Misplaced::Uncaught(x.name.clone())));
            }
        }
        for node in self.tree() {
            match &node.kind {
                NodeKind::FuncDef(x) => self.strays_of(x, true, &mut found),
                _ => self.strays(At::node(node), false, &mut found),
            }
        }
        for (pos, what) in found {
            let help = what.help();
            let found = Diagnostic::new(self.file, pos, Problem::Misplaced(what));
            let found = found.helped(help, None);
            self.declared.program.diagnostics.push(found);
        }
    }

    fn iteration(&self, site: Site<'a>) -> Option<Iteration> {
        let (owner, name) = self.std_call(site)?;
        let mut all = ITERATIONS.iter().copied();
        all.find(|x| (x.owner, x.name) == (owner, name))
    }

    /// The function with a `break` or a `continue` that `at` names.
    pub(super) fn signaling(&self, at: At<'a>) -> Option<(DeclId, &'a FuncDef)> {
        let found = self.function(at)?;
        Signals::of_function(found.1).any().then_some(found)
    }

    /// Finds each use of a function that signals an iteration and is not
    /// passed to one. `within` is the iteration whose callback this is in.
    fn uses(&self, at: At<'a>, within: Option<Iteration>, out: &mut Uses) {
        if at.cast::<ImportStmt>().is_some() || at.cast::<ImportBlock>().is_some() {
            return;
        }
        if let Some(site) = Site::of(at) {
            return self.uses_in_call(site, within, out);
        }
        if let Some((decl, x)) = self.signaling(at) {
            return self.misused(at, (decl, x), false, within, out);
        }
        let within = within.filter(|_| at.cast::<FuncDef>().is_none());
        if let Some(x) = at.cast::<FieldAccess>() {
            return self.uses(At::node(&x.object), within, out);
        }
        at.below(&mut |x| self.uses(x, within, out));
    }

    fn uses_in_call(&self, site: Site<'a>, within: Option<Iteration>, out: &mut Uses) {
        let iteration = self.iteration(site);
        let callback = iteration.and_then(|x| self.argument(site, x.callback));
        let state = iteration.filter(|x| x.is("loop"));
        let state = state.and_then(|_| self.argument(site, 0));
        if let (Some(NodeKind::Lambda(x)), Some(state)) = (callback.map(|x| &x.kind), state) {
            if x.params.is_empty() {
                out.found
                    .push((starts_at(state).into(), Misplaced::StateOfNone));
            }
        }
        let func = At::node(&site.call.func);
        if let Some(of) = self.signaling(func) {
            self.misused(func, of, true, within, out);
        } else if !matches!(site.call.func.kind, NodeKind::Ident(_)) {
            self.uses(func, within, out);
        }
        for (_, arg) in site.args() {
            let value = passed(arg);
            if !callback.is_some_and(|x| std::ptr::eq(x, value)) {
                self.uses(At::node(arg), within, out);
                continue;
            }
            let callback = bare(value);
            let named = self.signaling(At::node(callback));
            if iteration.is_some_and(|x| x.is("iterate")) {
                let skips = match (&callback.kind, named) {
                    (NodeKind::Lambda(x), _) => Signals::of(&x.body).continues,
                    (_, Some((_, x))) => {
                        let of = Signals::of_function(x).continues;
                        of.map(|_| starts_at(callback))
                    }
                    _ => None,
                };
                out.found
                    .extend(skips.map(|x| (x.into(), Misplaced::Iterate)));
            }
            match named {
                Some((decl, _)) => out.used.push(decl),
                None => self.uses(At::node(arg), iteration, out),
            }
        }
    }

    fn misused(
        &self,
        at: At<'a>,
        (decl, x): (DeclId, &'a FuncDef),
        called: bool,
        within: Option<Iteration>,
        out: &mut Uses,
    ) {
        out.used.push(decl);
        let name = at.name_text();
        let example = Iteration::example(x, &name, within);
        let what = Misplaced::Use {
            name: name.into(),
            signals: Signals::of_function(x),
            called,
            example,
            within: within.is_some(),
        };
        let whole = |x: &Head| Extent {
            start: x.span.start,
            end: x.span.end,
        };
        out.found.extend(at.head.map(|x| (whole(x), what)));
    }

    /// Finds each `break` and `continue` that no iteration catches. One in a
    /// function of the file is what `uses` is about.
    fn strays(&self, at: At<'a>, caught: bool, out: &mut Vec<(Extent, Misplaced)>) {
        if let Some(x) = at.cast::<FuncDef>() {
            return self.strays_of(x, false, out);
        }
        let keyword = match at.cast::<Break>() {
            Some(_) => Some("break"),
            None => at.cast::<Continue>().map(|_| "continue"),
        };
        if let (Some(keyword), Some(head), false) = (keyword, at.head, caught) {
            out.push((head.pos.into(), Misplaced::Stray(keyword)));
        }
        let Some(site) = Site::of(at) else {
            let caught = caught && at.cast::<Lambda>().is_none() && at.cast::<TestDecl>().is_none();
            return at.below(&mut |x| self.strays(x, caught, out));
        };
        self.strays(At::node(&site.call.func), caught, out);
        let iteration = self.iteration(site);
        let callback = iteration.and_then(|x| self.argument(site, x.callback));
        for (_, arg) in site.args() {
            match &passed(arg).kind {
                NodeKind::Lambda(x) if callback.is_some_and(|x| std::ptr::eq(x, passed(arg))) => {
                    At::inside(x).below(&mut |x| self.strays(x, true, out));
                }
                _ => self.strays(At::node(arg), caught, out),
            }
        }
    }

    fn strays_of(&self, x: &'a FuncDef, of_file: bool, out: &mut Vec<(Extent, Misplaced)>) {
        for default in x.params.iter().filter_map(|x| x.default.as_deref()) {
            self.strays(At::node(default), false, out);
        }
        if let Some(body) = &x.body {
            At::inside(&body.kind).below(&mut |x| self.strays(x, of_file, out));
        }
    }
}
