//! A call that would go over an iterator that never ends.
//!
//! The machine stops such a call when it runs. This finds the ones whose
//! whole pipeline is in the text: a function of std that never ends, through
//! others that keep it so, into one that must reach the end. It follows
//! pipes, calls and bindings. A parameter, a field and what a function of
//! the program gives are left to the machine.

use std::collections::HashMap;

use nomi_syntax::ast::{Binding, Break, Continue, FuncDef, Node, NodeKind, TypeExpr};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::diagnostic::{Diagnostic, Edit, Fix, Problem};
use crate::known::Item;
use crate::program::{DeclKind, Means};
use crate::related::Beside;
use crate::source::{starts_at, Extent};

use super::{bare, At, Rules, Site};

/// What a function of std does with an iterator that never ends.
#[derive(Clone, Copy)]
enum Goes {
    /// Goes to its end, so it never finishes.
    Through,
    /// Gives one that never ends either.
    Keeps,
    /// Gives one that never ends, for any items at all.
    Repeats,
    /// Gives one that never ends when either of two does not.
    Either,
    /// Gives one that never ends when neither of two does.
    Both,
    /// Gives one that never ends, whatever it is given.
    Starts,
    /// Gives every so many of a range that has no end.
    Strides,
}

/// Each function that has to do with one, and the parameter whose callback
/// may stop it before the end. Any other function ends what it is given, or
/// takes no more of it than it is asked for.
fn goes(owner: Item, name: &str) -> Option<(Goes, Option<usize>)> {
    use Goes::*;
    Some(match (owner, name) {
        (
            Item::Iter,
            "to_list" | "to_vector" | "to_set" | "to_map" | "count" | "count_by" | "last"
            | "reverse" | "transpose" | "permutations" | "combinations" | "sort" | "sort_by"
            | "sort_with" | "partition" | "group_by" | "frequencies" | "min" | "max" | "min_by"
            | "max_by" | "sum" | "product" | "sum_by" | "product_by" | "mean" | "mean_by" | "run",
        )
        | (Item::String, "join")
        | (Item::Result, "partition")
        | (Item::Task, "map_ok") => (Through, None),
        (Item::Iter, "each") => (Through, Some(1)),
        (Item::Iter, "reduce" | "map_reduce") => (Through, Some(2)),
        (
            Item::Iter,
            "map" | "filter" | "reject" | "filter_map" | "drop_while" | "chunk_by" | "flat_map",
        ) => (Keeps, Some(1)),
        (Item::Iter, "scan") => (Keeps, Some(2)),
        (
            Item::Iter,
            "drop" | "with_index" | "intersperse" | "chunk_equal" | "flatten" | "chunks"
            | "windows",
        )
        | (Item::Option, "values")
        | (Item::Task, "map") => (Keeps, None),
        (Item::Iter, "cycle") => (Repeats, None),
        (Item::Iter, "concat") => (Either, None),
        (Item::Iter, "zip") => (Both, None),
        (Item::Iter, "repeat" | "from") | (Item::Range, "from" | "naturals") => (Starts, None),
        (Item::Iter, "iterate") => (Starts, Some(1)),
        (Item::Range, "step_by") => (Strides, None),
        _ => return None,
    })
}

/// How many bindings a source is followed through.
const MOST_BINDINGS: usize = 64;

/// The value of each binding, by where its name is.
type Values<'a> = HashMap<Pos, &'a Node>;

/// The owner and the function that never ends, as `Iter.repeat`, and where
/// it is called.
type Source = (Box<str>, Pos);

impl<'a> Rules<'_, 'a> {
    pub(super) fn endless(&mut self) {
        let mut values = Values::new();
        let mut sites: Vec<Site<'a>> = Vec::new();
        self.every(&mut |at| {
            if let (Some(head), Some(x)) = (at.head, cast::<Binding>(at.shape)) {
                values.insert(head.pos, &*x.value);
            }
            // A pipe comes before the call it is into, which it is one with.
            let site = Site::of(at);
            let known = |x: &Site<'a>| sites.iter().any(|y| y.head.id == x.head.id);
            if let Some(site) = site.filter(|x| self.goes_at(*x).is_some() && !known(x)) {
                sites.push(site);
            }
        });
        let mut found = Vec::new();
        for site in sites {
            if let Some((name, (source, at))) = self.never_finishes(site, &values) {
                let of = Extent::from(&*site.call.func);
                let beside = Beside::Endless((&*source).into());
                let problem = Problem::EndlessIterator { name, source };
                // Only a pipe has a place for another stage.
                let piped = site.piped.is_some_and(|x| {
                    let over = self.argument(site, 0);
                    over.is_some_and(|y| std::ptr::eq(x, y))
                });
                let take = Edit::new(of.start, of.start, "Iter.take(todo) |> ".into());
                let fix = piped.then(|| Fix::new("Limit with `Iter.take`".into(), vec![take]));
                let of = Diagnostic::new(self.file, of, problem).helped(None, fix);
                found.push(of.beside(self.file, at, beside));
            }
        }
        self.declared.program.diagnostics.append(&mut found);
    }

    /// What `site` calls and does with an iterator, and the callback that may
    /// stop it.
    fn goes_at(&self, site: Site<'a>) -> Option<(String, Goes, Option<&'a Node>)> {
        let (owner, name) = self.std_call(site)?;
        let (goes, callback) = goes(owner, name)?;
        let owner = self.program().known.get(owner)?;
        let owner = self.program().text(self.program().decls[owner].name);
        let callback = callback.and_then(|x| self.argument(site, x));
        Some((format!("{owner}.{name}"), goes, callback))
    }

    fn never_finishes(&self, site: Site<'a>, values: &Values<'a>) -> Option<(Box<str>, Source)> {
        let (name, goes, callback) = self.goes_at(site)?;
        if !matches!(goes, Goes::Through) || callback.is_some_and(|x| self.may_stop(x)) {
            return None;
        }
        let source = self.source(self.argument(site, 0)?, values, 0)?;
        Some((name.into(), source))
    }

    /// Why the iterator that `node` is never ends.
    fn source(&self, node: &'a Node, values: &Values<'a>, depth: usize) -> Option<Source> {
        let node = bare(node);
        if let NodeKind::Ident(_) = &node.kind {
            let Means::Local(local) = self.means(node.head.pos)? else {
                return None;
            };
            let value = values.get(&self.program().locals[local].pos)?;
            return match depth {
                MOST_BINDINGS => None,
                _ => self.source(value, values, depth + 1),
            };
        }
        let site = Site::of(At::node(node))?;
        let (name, goes, callback) = self.goes_at(site)?;
        if callback.is_some_and(|x| self.may_stop(x)) {
            return None;
        }
        let own: Source = (name.into(), starts_at(&site.call.func));
        let of = |slot| self.source(self.argument(site, slot)?, values, depth);
        match goes {
            Goes::Through => None,
            Goes::Keeps => of(0),
            Goes::Repeats => of(0).or_else(|| {
                let has = self.has_items(self.argument(site, 0)?);
                has.then_some(own)
            }),
            Goes::Either => of(0).or_else(|| of(1)),
            Goes::Both => of(0).filter(|_| of(1).is_some()),
            Goes::Starts => Some(own),
            Goes::Strides => {
                let range = of(0)?;
                let moves = is_nonzero(self.argument(site, 1)?);
                (matches!(&*range.0, "Range.from" | "Range.naturals") && moves).then_some(own)
            }
        }
    }

    /// Whether `node` is a literal of a collection of std that says it holds
    /// something.
    fn has_items(&self, node: &Node) -> bool {
        let own = |name: &Option<Box<TypeExpr>>| {
            let Some(name) = name else {
                return true;
            };
            let Some(Means::Decl(decl)) = self.means(name.head.pos) else {
                return false;
            };
            let all = [Item::List, Item::Vector, Item::Set, Item::Map];
            all.into_iter().any(|x| self.program().known.is(decl, x))
        };
        match &bare(node).kind {
            NodeKind::ListLit(x) => {
                own(&x.type_name) && x.spreads.is_empty() && !x.items.is_empty()
            }
            NodeKind::MapLit(x) => {
                own(&x.type_name) && x.spreads.is_empty() && !x.entries.is_empty()
            }
            _ => false,
        }
    }

    /// Whether the callback `node` can stop what calls it. One that is not
    /// written here may.
    fn may_stop(&self, node: &'a Node) -> bool {
        let node = bare(node);
        let NodeKind::Lambda(x) = &node.kind else {
            let decl = At::node(node).name_pos().and_then(|x| self.means(x));
            let decl = decl.and_then(|x| match x {
                Means::Decl(decl) => Some(&self.program().decls[decl]),
                _ => None,
            });
            let told = decl.is_some_and(|x| x.kind == DeclKind::Function);
            return !told || self.signaling(At::node(node)).is_some();
        };
        let mut stops = false;
        walk(x.body.view(), &mut |head, shape| {
            stops |= cast::<Break>(shape).is_some()
                || cast::<Continue>(shape).is_some()
                || self.signaling(At { head, shape }).is_some();
            !stops && cast::<FuncDef>(shape).is_none()
        });
        stops
    }
}

/// Whether `node` is a whole number other than 0.
fn is_nonzero(node: &Node) -> bool {
    match &bare(node).kind {
        NodeKind::IntLit(x) => !x.value.is_zero(),
        NodeKind::Unary(x) if x.op.0 == "-" => {
            matches!(&x.right.kind, NodeKind::IntLit(x) if !x.value.is_zero())
        }
        _ => false,
    }
}
