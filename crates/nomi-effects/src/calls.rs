//! The calls that have an effect, each named by the module of std that the
//! code outside std called.
//!
//! `net.dial(...)` is `net`, though the host function under it is http's. So
//! each function of std takes the effect it reaches without leaving std, and
//! each way into it from code outside std is a call that has the effect.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use nomi_image::*;

use crate::crossings::{crossing, shown, Kind};
use crate::edge::{reach_text, step_text, Edge, Step};
use crate::linked::{base, Linked};
use crate::walk::{holds, Walk, Way};

/// A place in the source.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    /// The path that the image names the file by.
    pub file: String,
    pub line: i32,
    pub col: i32,
}

/// A call outside std that has an effect.
#[derive(Clone, Debug)]
pub struct EffectCall {
    /// The module of std that was called, as an import names it after `std::`,
    /// or "" for a host function of the program's own, or for `dbg`.
    pub std: String,
    /// The host function that it leads to.
    pub crossing: String,
    pub at: Place,
    /// What is called: a function of std, or the host function itself.
    pub callee: String,
    /// How the code at the call reaches it.
    pub edge: Edge,
    /// The functions from a root to the one that holds the call.
    pub chain: Arc<[Step]>,
    /// No list names it.
    pub unlisted: bool,
    /// The function whose body holds it.
    pub holder: FuncId,
}

impl EffectCall {
    /// How the program reaches it.
    pub fn reach(&self) -> String {
        reach_text(&self.chain, self.edge, shown(&self.callee))
    }
}

/// A place where the program's own code steps toward a call that another
/// package holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lead {
    pub at: Place,
    pub text: String,
}

/// The calls that have an effect in what a walk reached, by position.
pub struct Calls<'i> {
    pub walk: Walk<'i>,
    pub calls: Vec<EffectCall>,
    /// For each function, those with a way to it, in the walk's order.
    callers: HashMap<FuncId, Vec<FuncId>>,
}

/// A direct call of a host function.
pub(crate) fn crosses(instr: &Instr) -> Option<&Call> {
    let call = match instr {
        Instr::Call(x) => x,
        Instr::Defer(x) => &x.call,
        _ => return None,
    };
    (call.form == CalleeForm::Direct && call.crosses).then_some(call)
}

/// The host functions that `func` calls and that have an effect: the call,
/// the module that declares it, and whether no list names it.
fn effects<'i>(l: &Linked<'i>, func: FuncId) -> Vec<(&'i Call, &'static str, bool)> {
    let listed = |call: &'i Call| match crossing(l.symbol(call.callee?)) {
        Some(x) => match x.kind {
            Kind::Pure | Kind::Held => None,
            Kind::Unlisted => Some((call, x.std, true)),
            Kind::Effect => Some((call, x.std, false)),
        },
        None => Some((call, "", false)),
    };
    l.instrs(func)
        .filter_map(crosses)
        .filter_map(listed)
        .collect()
}

/// The functions of std that act only through the value they are given.
///
/// A value that only std makes is made by a call into std, and what its
/// functions do is named there. So a dispatch into one names nothing.
#[derive(Default)]
struct Given {
    bodies: HashSet<FuncId>,
    /// The bodies for the values that each function of std makes.
    makes: HashMap<FuncId, Vec<FuncId>>,
}

impl Given {
    fn new(w: &Walk) -> Given {
        let l = &w.linked;
        let mut of: HashMap<FuncId, String> = HashMap::new();
        let mut tables: Vec<_> = l.dispatch.iter().collect();
        tables.sort_by_key(|x| (l.symbol(*x.0), *x.0));
        for (name, &sym) in tables.into_iter().flat_map(|x| x.1) {
            let func = l.function(sym);
            if let Some(func) = func.filter(|&x| w.reached(x) && l.is_std(x)) {
                let name = || base(name).to_string();
                of.entry(func).or_insert_with(name);
            }
        }
        // In the walk's order.
        let mut bodies: BTreeMap<&str, Vec<FuncId>> = BTreeMap::new();
        let mut structs = HashSet::new();
        for &func in &w.order {
            let Some(name) = of.get(&func) else { continue };
            bodies.entry(name).or_default().push(func);
            let first = l.image[func].params.first();
            let first = first.and_then(|x| holds(l.home(func), x.temp));
            if first.is_some_and(|x| l.image[x].kind == ValKind::Struct) {
                structs.insert(name.as_str());
            }
        }
        let mut makers: HashMap<&str, BTreeSet<usize>> = HashMap::new();
        let mut outside = HashSet::new();
        for (at, &func) in w.order.iter().enumerate() {
            for name in l.instrs(func).filter_map(|x| l.makes(x)) {
                if l.is_std(func) {
                    makers.entry(name).or_default().insert(at);
                } else {
                    outside.insert(name);
                }
            }
        }
        let mut out = Given::default();
        for (name, bodies) in bodies {
            let makers = makers.get(name);
            if outside.contains(name) || makers.is_none() && !structs.contains(name) {
                continue;
            }
            out.bodies.extend(&bodies);
            for &at in makers.into_iter().flatten() {
                out.makes.entry(w.order[at]).or_default().extend(&bodies);
            }
        }
        let place: HashMap<_, _> = w.order.iter().enumerate().map(|x| (*x.1, x.0)).collect();
        for made in out.makes.values_mut() {
            made.sort_by_key(|x| place[x]);
        }
        out
    }

    fn holds(&self, way: &Way) -> bool {
        way.kind == Edge::Dispatch && self.bodies.contains(&way.to)
    }
}

/// The host function with an effect that each function of std reaches without
/// leaving std: the first that it calls, or the nearest that it leads to.
fn beneath(w: &Walk, given: &Given) -> HashMap<FuncId, SymbolId> {
    let l = &w.linked;
    let mut callers: HashMap<FuncId, Vec<FuncId>> = HashMap::new();
    let mut out = HashMap::new();
    let mut spread = VecDeque::new();
    for &func in w.order.iter().filter(|&&x| l.is_std(x)) {
        for way in w.ways(func) {
            if l.is_std(way.to) && !given.holds(way) {
                callers.entry(way.to).or_default().push(func);
            }
        }
        for &body in given.makes.get(&func).into_iter().flatten() {
            callers.entry(body).or_default().push(func);
        }
        let own = effects(l, func).into_iter().find(|x| !x.2);
        if let Some(key) = own.and_then(|x| x.0.callee) {
            out.insert(func, key);
            spread.push_back(func);
        }
    }
    while let Some(func) = spread.pop_front() {
        let key = out[&func];
        for &caller in callers.get(&func).into_iter().flatten() {
            if let std::collections::hash_map::Entry::Vacant(x) = out.entry(caller) {
                x.insert(key);
                spread.push_back(caller);
            }
        }
    }
    out
}

impl<'i> Calls<'i> {
    pub fn new(walk: Walk<'i>) -> Calls<'i> {
        let l = &walk.linked;
        let given = Given::new(&walk);
        let beneath = beneath(&walk, &given);
        let mut calls = Vec::new();
        for &func in walk.order.iter().filter(|&&x| !l.is_std(x)) {
            let mut chain: Option<Arc<[Step]>> = None;
            let mut add = |std: &str, crossing: &str, at: Pos, callee: String, edge, unlisted| {
                let chain = chain.get_or_insert_with(|| walk.chain(func).into());
                calls.push(EffectCall {
                    std: std.to_string(),
                    crossing: crossing.to_string(),
                    at: walk.place(at),
                    callee,
                    edge,
                    chain: chain.clone(),
                    unlisted,
                    holder: func,
                });
            };
            for (call, std, unlisted) in effects(l, func) {
                let key = call.callee.map_or("", |x| l.symbol(x));
                add(std, key, call.pos, key.to_string(), Edge::Call, unlisted);
            }
            let mut named = HashSet::new();
            for way in walk.ways(func) {
                let Some(&key) = beneath.get(&way.to).filter(|_| !given.holds(way)) else {
                    continue;
                };
                let std = std_module(l.file(way.to));
                if named.insert((std::ptr::from_ref(way.at), std.clone())) {
                    let callee = called(l, way, &std);
                    add(&std, l.symbol(key), way.at.pos(), callee, way.kind, false);
                }
            }
        }
        calls.sort_by(|a, b| {
            let key = |x: &'_ EffectCall| (x.at.clone(), x.std.clone(), x.crossing.clone());
            key(a).cmp(&key(b))
        });
        let mut callers: HashMap<FuncId, Vec<FuncId>> = HashMap::new();
        for &func in &walk.order {
            for way in walk.ways(func) {
                let of = callers.entry(way.to).or_default();
                if of.last() != Some(&func) {
                    of.push(func);
                }
            }
        }
        Calls {
            walk,
            calls,
            callers,
        }
    }

    /// The functions that can reach one of `starts`, each with the next on a
    /// shortest way there.
    pub(crate) fn toward(&self, starts: &[FuncId]) -> HashMap<FuncId, Option<FuncId>> {
        let mut out: HashMap<_, _> = starts.iter().map(|&x| (x, None)).collect();
        let mut queue = VecDeque::from(starts.to_vec());
        while let Some(func) = queue.pop_front() {
            for &caller in self.callers.get(&func).into_iter().flatten() {
                if let std::collections::hash_map::Entry::Vacant(x) = out.entry(caller) {
                    x.insert(Some(func));
                    queue.push_back(caller);
                }
            }
        }
        out
    }

    /// Where the functions that are `within` last step out toward `call`, by
    /// position. None when one of them holds it.
    pub fn leads(&self, call: &EffectCall, within: impl Fn(FuncId) -> bool) -> Vec<Lead> {
        if within(call.holder) {
            return Vec::new();
        }
        let on = self.toward(&[call.holder]);
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let from = self.walk.order.iter().copied();
        for func in from.filter(|x| on.contains_key(x) && within(*x)) {
            for way in self.walk.ways(func) {
                let at = self.walk.place(way.at.pos());
                if on.contains_key(&way.to) && !within(way.to) && seen.insert(at.clone()) {
                    let name = self.walk.linked.name(func);
                    let text = step_text(name, &self.walk.step(way.to, way.kind));
                    out.push(Lead { at, text });
                }
            }
        }
        out.sort_by(|a, b| a.at.cmp(&b.at));
        out
    }
}

impl Walk<'_> {
    pub(crate) fn place(&self, at: Pos) -> Place {
        Place {
            file: self.linked.str(at.file).to_string(),
            line: at.line,
            col: at.col,
        }
    }

    /// The host function with an effect that each function of std that the walk
    /// reached leads to without leaving std. A call of one from code outside
    /// std has that effect.
    pub fn effects_of_std(&self) -> HashMap<FuncId, &str> {
        let of = beneath(self, &Given::new(self)).into_iter();
        of.map(|(func, key)| (func, self.linked.symbol(key)))
            .collect()
    }

    /// Where `func` is declared.
    pub fn declared(&self, func: FuncId) -> Place {
        self.place(self.linked.image[func].pos)
    }

    pub fn name(&self, func: FuncId) -> &str {
        self.linked.name(func)
    }

    pub fn is_std(&self, func: FuncId) -> bool {
        self.linked.is_std(func)
    }
}

/// The name of what `way` reaches, a function of `std`, as a program writes
/// it.
pub(crate) fn called(l: &Linked, way: &Way, std: &str) -> String {
    let call = match way.at {
        Instr::Call(x) => x.callee,
        Instr::Defer(x) => x.call.callee,
        _ => None,
    };
    let name = call.map_or_else(|| l.name(way.to), |x| l.symbol(x));
    if name.contains('.') {
        name.to_string()
    } else {
        format!("{std}.{name}")
    }
}

/// The module that a file of std declares, as an import names it after
/// `std::`: `fs`, or `fs::host` for one under another.
pub(crate) fn std_module(file: &str) -> String {
    let file = file.strip_suffix(".nomi").unwrap_or(file);
    let parts: Vec<_> = file.split(['/', '\\']).filter(|x| !x.is_empty()).collect();
    let version =
        |x: &str| x.len() == VERSION && x.bytes().all(|x| matches!(x, b'0'..=b'9' | b'a'..=b'f'));
    match parts[..] {
        [.., "std", parent, name]
            if parent != "std" && !version(parent) && !parent.starts_with('_') =>
        {
            format!("{parent}::{name}")
        }
        [.., "std", at, parent, name]
            if version(at) && parent != "std" && !version(parent) && !parent.starts_with('_') =>
        {
            format!("{parent}::{name}")
        }
        [.., name] => name.to_string(),
        [] => String::new(),
    }
}

/// How long the name of a directory that holds one version of std is.
const VERSION: usize = 16;
