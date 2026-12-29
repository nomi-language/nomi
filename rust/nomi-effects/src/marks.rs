//! What an editor says of the effects at each place of a program: over a
//! call, the effects it has, and over a function's name, those it can have.
//!
//! The lines are those of the Go code (`internal/effects/effects.go`), and so
//! is where each of them is (`reachedCalls` in vmhost/effects_report.go).
//!
//! What acts is more than what a list names: a call that writes through a
//! value it is given has an effect that the list names where the value was
//! made, and here it says so without a name.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use nomi_image::*;

use crate::calls::{crosses, Calls, Place};
use crate::crossings::{crossing, Kind};
use crate::edge::Edge;
use crate::evaluate::app_field;
use crate::lists::{standing, Standing};
use crate::names::is_listed;
use crate::program::{Program, Walked};
use crate::walk::{Walk, Way};

/// What an editor shows at a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub at: Place,
    /// Where it ends, in the same file. A mark that ends where it starts is of
    /// what starts there.
    pub end: (i32, i32),
    /// The paragraph that a hover adds, in Markdown.
    pub text: String,
    /// The compiler cannot show that what is called here is pure, or that the
    /// function with this name is.
    pub acts: bool,
    /// The text names app fields, which are no effect.
    pub is_uses: bool,
    /// No program is known to reach it so. It is for a place where nothing
    /// else is said.
    pub fills: bool,
}

/// What is said of a call or a function that has an effect only through what
/// it is given.
const HELD: &str = "Has effects on what it is passed.";

/// How many effects that a list refuses have a line of their own.
const REFUSED: usize = 4;

/// How many app fields a line names.
const FIELDS: usize = 5;

/// A place, and where it ends.
type Span = (Place, (i32, i32));

/// An effect that something has or can have.
#[derive(Clone)]
struct Has {
    name: String,
    /// The functions on the way to the call that has it.
    through: Vec<String>,
    standing: Standing,
}

impl Has {
    fn line(&self, has_lists: bool) -> String {
        let mut out = format!("Has effects: `{}`", self.name);
        if !self.through.is_empty() {
            out += &format!(" through `{}`", self.through.join("`, `"));
        }
        let of = &self.standing;
        if has_lists && is_listed(&self.name) {
            out += &match (of.is_refused, &of.package, &of.lists[..]) {
                (false, _, []) => ", which no table in `nomi.toml` holds".to_string(),
                (false, _, all) => {
                    format!(", which `nomi.toml` allows in {}", all.join(" and in "))
                }
                (true, Some(x), _) => format!(", which the `nomi.toml` of `{x}` does not allow"),
                (true, None, [x, ..]) => format!(", which `nomi.toml` does not allow in {x}"),
                (true, None, []) => ", which `nomi.toml` does not allow".to_string(),
            };
        }
        out + "."
    }
}

/// What a hover on a function says of `all` that it can have.
fn lines(all: &[Has], has_lists: bool) -> String {
    if let [one] = all {
        return one.line(has_lists);
    }
    let mut all: Vec<&Has> = all.iter().collect();
    all.sort_by_key(|x| &x.name);
    let is_refused = |x: &&Has| has_lists && x.standing.is_refused;
    let (refused, allowed): (Vec<&Has>, Vec<&Has>) = all.into_iter().partition(is_refused);
    let names = |all: &[&Has]| {
        let names: Vec<_> = all.iter().map(|x| format!("`{}`", x.name)).collect();
        names.join(", ")
    };
    let (shown, rest) = refused.split_at(refused.len().min(REFUSED));
    let mut out: Vec<String> = shown.iter().map(|x| x.line(has_lists)).collect();
    if !rest.is_empty() {
        let (n, names) = (rest.len(), names(rest));
        out.push(format!("And {n} more `nomi.toml` does not allow: {names}."));
    }
    if !allowed.is_empty() {
        let lead = match out.is_empty() {
            true => "Has effects",
            false => "Also has effects",
        };
        out.push(format!("{lead}: {}.", names(&allowed)));
    }
    out.join("\n\n")
}

fn uses(fields: &[String]) -> String {
    let (shown, rest) = fields.split_at(fields.len().min(FIELDS));
    let more = match rest.len() {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!("Uses `{}`{more}.", shown.join("`, `"))
}

/// A call that can act.
struct Acting {
    /// Only some of the implementations that it reaches can, and this is the
    /// interface's function.
    some: Option<String>,
    fills: bool,
}

/// What is known of one place.
#[derive(Default)]
struct Said {
    has: Vec<Has>,
    /// It acts, with no effect that has a name.
    is_held: bool,
    /// Only some of the implementations of this act.
    may: Option<String>,
    acts: bool,
    fills: bool,
}

impl Said {
    fn add(&mut self, new: &Has) {
        let Some(old) = self.has.iter_mut().find(|x| x.name == new.name) else {
            self.has.push(new.clone());
            return;
        };
        match (old.standing.is_refused, new.standing.is_refused) {
            (true, _) => {}
            (false, true) => *old = new.clone(),
            (false, false) => {
                for list in &new.standing.lists {
                    if !old.standing.lists.contains(list) {
                        old.standing.lists.push(list.clone());
                    }
                }
            }
        }
    }
}

/// Values by their place, in the order that the places were first found.
struct Ordered<T> {
    all: Vec<(Span, T)>,
    at: HashMap<Span, usize>,
}

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Ordered {
            all: Vec::new(),
            at: HashMap::new(),
        }
    }
}

impl<T> Ordered<T> {
    fn get(&self, at: &Span) -> Option<&T> {
        self.at.get(at).map(|&x| &self.all[x].1)
    }

    /// What is at `at`, and whether it is new.
    fn of(&mut self, at: &Span, new: impl FnOnce() -> T) -> (&mut T, bool) {
        let is_new = !self.at.contains_key(at);
        if is_new {
            self.at.insert(at.clone(), self.all.len());
            self.all.push((at.clone(), new()));
        }
        let n = self.at[at];
        (&mut self.all[n].1, is_new)
    }
}

impl Ordered<Said> {
    /// What a walk adds to at `at`. None when it only fills and another walk
    /// has said something there.
    fn said(&mut self, at: &Span, fills: bool) -> Option<&mut Said> {
        let (said, _) = self.of(at, || Said {
            fills,
            ..Said::default()
        });
        if fills && !said.fills {
            return None;
        }
        said.fills &= fills;
        Some(said)
    }
}

impl Program<'_> {
    /// What an editor says of what `walks` found ([`Program::every_walk`]).
    /// `app_field` writes the name of an app field as code does, `App.limit`.
    pub fn marks(&self, walks: &[Walked], app_field: &dyn Fn(&str) -> String) -> Vec<Mark> {
        let acts: Vec<HashSet<FuncId>> = walks.iter().map(|x| x.from.acting()).collect();
        let acting = self.acting_calls(walks, &acts);
        let standings: Vec<Vec<Standing>> = walks.iter().map(|x| self.standings(x)).collect();
        let has_lists = self.is_held();
        let mut out: Vec<Mark> = Vec::new();
        let mut seen: HashMap<(Place, String), usize> = HashMap::new();
        let mut called = HashSet::new();
        for (walk, standings) in walks.iter().zip(&standings) {
            for (of, standing) in walk.calls.iter().zip(standings) {
                let span = self.shown(&of.call.at);
                let acting = acting.get(&span);
                if acting.is_some_and(|x| x.some.is_some()) {
                    // That some of them act is what is said of the call.
                    continue;
                }
                let has = Has {
                    name: of.name.clone(),
                    through: Vec::new(),
                    standing: standing.clone(),
                };
                let fills = walk.fills || walk.from.walk.from_late(of.call.holder);
                let key = (of.call.at.clone(), of.name.clone());
                if let Some(&at) = seen.get(&key) {
                    if standing.is_refused && !fills {
                        out[at].text = has.line(has_lists);
                    }
                    out[at].fills &= fills;
                    continue;
                }
                seen.insert(key, out.len());
                called.insert(span.clone());
                out.push(Mark {
                    at: span.0,
                    end: span.1,
                    text: has.line(has_lists),
                    acts: acting.is_some(),
                    is_uses: false,
                    fills,
                });
            }
        }
        let (said, fields) = self.functions(walks, &standings, &acts, &acting);
        for ((at, end), of) in said.all {
            let text = if let Some(name) = &of.may {
                format!("May have effects: `{name}` is not pure in every implementation.")
            } else if !of.has.is_empty() {
                lines(&of.has, has_lists)
            } else if of.is_held && !called.contains(&(at.clone(), end)) {
                HELD.to_string()
            } else {
                continue;
            };
            out.push(Mark {
                at,
                end,
                text,
                acts: of.acts,
                is_uses: false,
                fills: of.fills,
            });
        }
        for ((at, end), fields) in fields.all {
            let fields = fields.iter().map(|x| app_field(x));
            let fields: Vec<_> = fields.collect::<BTreeSet<_>>().into_iter().collect();
            out.push(Mark {
                at,
                end,
                text: uses(&fields),
                acts: false,
                is_uses: true,
                fills: false,
            });
        }
        // The code that no text holds is at the top of its file, where no
        // text makes a call.
        out.retain(|x| (x.at.line, x.at.col) != (1, 1));
        out
    }

    fn standings(&self, walk: &Walked) -> Vec<Standing> {
        let one = |x| match self.lists() {
            Some(lists) => standing(x, walk.is_tests, lists, self.declared(&x.home.package)),
            None => Standing::default(),
        };
        walk.calls.iter().map(one).collect()
    }

    /// The calls that can act, by where what each calls is. One that the text
    /// does not write as a call is where it names a function as a value, and a
    /// `dbg` says itself what it does.
    fn acting_calls(&self, walks: &[Walked], acts: &[HashSet<FuncId>]) -> Ordered<Acting> {
        let mut out = Ordered::default();
        for (walk, acts) in walks.iter().zip(acts) {
            for call in walk.from.acting_calls(acts) {
                let span = self.shown(&call.at);
                if (span.0.line, span.0.col) == span.1 || self.syntax.is_dbg(&call.at) {
                    continue;
                }
                let fills = walk.fills || walk.from.walk.from_late(call.holder);
                let some = call.some;
                let (of, _) = out.of(&span, || Acting { some, fills });
                of.fills &= fills;
            }
        }
        out
    }

    /// What is said of each function at its name and where code calls it, uses
    /// it or reads the `once` that it is for, and then of each other call that
    /// acts. The second is the app fields that each reads or replaces.
    fn functions(
        &self,
        walks: &[Walked],
        standings: &[Vec<Standing>],
        acts: &[HashSet<FuncId>],
        acting: &Ordered<Acting>,
    ) -> (Ordered<Said>, Ordered<BTreeSet<String>>) {
        let mut out: Ordered<Said> = Ordered::default();
        let mut fields: Ordered<BTreeSet<String>> = Ordered::default();
        for ((walk, standings), acts) in walks.iter().zip(standings).zip(acts) {
            let from = &walk.from;
            let sites = from.walk.sites();
            // Where the lines of `func` are, and whether each is of what acts.
            let spans = |func: FuncId, acts: bool| -> Vec<(Span, bool)> {
                let Some(own) = self.syntax.declared(&from.walk.declared(func)) else {
                    return Vec::new();
                };
                let name = ((own.at, own.end), acts && !own.is_once);
                let sites = sites.get(&func).into_iter().flatten();
                let sites = sites.filter_map(|&at| {
                    let span = self.shown(&from.walk.place(at));
                    let of = acting.get(&span);
                    let is_some = of.is_some_and(|x| x.some.is_some());
                    (!is_some).then(|| (span, of.is_some()))
                });
                std::iter::once(name).chain(sites).collect()
            };
            let fills = |func: FuncId| walk.fills || from.walk.from_late(func);
            let reaches = walk.reaches();
            for func in from.walk.own() {
                let Some(reached) = reaches.get(&func) else {
                    continue;
                };
                let has = reached.iter().map(|(call, through)| Has {
                    name: walk.calls[*call].name.clone(),
                    through: through.clone(),
                    standing: standings[*call].clone(),
                });
                let has: Vec<Has> = has.collect();
                for (span, is_acting) in spans(func, acts.contains(&func)) {
                    if let Some(said) = out.said(&span, fills(func)) {
                        has.iter().for_each(|x| said.add(x));
                        said.acts |= is_acting;
                    }
                }
            }
            for func in from.walk.own() {
                if !acts.contains(&func) || reaches.contains_key(&func) {
                    continue;
                }
                for (span, is_acting) in spans(func, true) {
                    if let Some(said) = out.said(&span, fills(func)) {
                        said.is_held = true;
                        said.acts |= is_acting;
                    }
                }
            }
            let used = from.uses();
            for func in from.walk.own() {
                let Some(used) = used.get(&func) else {
                    continue;
                };
                for (span, _) in spans(func, false) {
                    let (all, _) = fields.of(&span, BTreeSet::new);
                    all.extend(used.iter().cloned());
                }
            }
        }
        for (span, call) in &acting.all {
            let Some(said) = out.said(span, call.fills) else {
                continue;
            };
            if let Some(some) = &call.some {
                let text = self.syntax.text(&span.0, span.1);
                said.may = Some(text.unwrap_or_else(|| some.clone()));
            }
            said.is_held = true;
            said.acts = true;
        }
        (out, fields)
    }
}

impl Walked<'_> {
    /// For each function outside std that can reach one of the calls, those
    /// that it can: the nearest of each effect and package, with the functions
    /// on the way there.
    fn reaches(&self) -> HashMap<FuncId, Vec<(usize, Vec<String>)>> {
        let mut kinds: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
        for (n, call) in self.calls.iter().enumerate() {
            let key = (&*call.name, &*call.home.package);
            kinds.entry(key).or_default().push(n);
        }
        let mut out: HashMap<FuncId, Vec<(usize, Vec<String>)>> = HashMap::new();
        for calls in kinds.into_values() {
            let mut first: HashMap<FuncId, usize> = HashMap::new();
            let mut starts = Vec::new();
            for n in calls {
                let holder = self.calls[n].call.holder;
                first.entry(holder).or_insert_with(|| {
                    starts.push(holder);
                    n
                });
            }
            let next = self.from.toward(&starts);
            for &func in next.keys() {
                if self.from.walk.is_std(func) {
                    continue;
                }
                let (mut at, mut through) = (func, Vec::new());
                while let Some(&Some(on)) = next.get(&at) {
                    through.push(self.from.walk.name(on).to_string());
                    at = on;
                }
                out.entry(func).or_default().push((first[&at], through));
            }
        }
        for all in out.values_mut() {
            all.sort_by_key(|x| x.0);
        }
        out
    }
}

/// A call outside std that can act.
struct ActingCall {
    at: Place,
    holder: FuncId,
    some: Option<String>,
}

impl Calls<'_> {
    /// The functions whose code, or what it leads to, calls a host function
    /// that is not pure. A `once` that is read is made once, so what makes it
    /// is not what its reader does.
    fn acting(&self) -> HashSet<FuncId> {
        let l = &self.walk.linked;
        let mut callers: HashMap<FuncId, Vec<FuncId>> = HashMap::new();
        let mut out = HashSet::new();
        let mut queue = VecDeque::new();
        for &func in self.walk.functions() {
            for way in self.walk.ways(func).iter().filter(|x| x.kind != Edge::Once) {
                callers.entry(way.to).or_default().push(func);
            }
            if l.instrs(func).any(|x| self.walk.crosses_acting(x)) {
                out.insert(func);
                queue.push_back(func);
            }
        }
        while let Some(func) = queue.pop_front() {
            for &caller in callers.get(&func).into_iter().flatten() {
                if out.insert(caller) {
                    queue.push_back(caller);
                }
            }
        }
        out
    }

    /// The app fields that each function outside std reads or replaces, itself
    /// or through what it can reach.
    fn uses(&self) -> HashMap<FuncId, BTreeSet<String>> {
        let l = &self.walk.linked;
        let mut by: HashMap<String, Vec<FuncId>> = HashMap::new();
        for &func in self.walk.functions() {
            let own: BTreeSet<_> = l.instrs(func).filter_map(|x| app_field(l, x)).collect();
            for field in own {
                by.entry(field).or_default().push(func);
            }
        }
        let mut out: HashMap<FuncId, BTreeSet<String>> = HashMap::new();
        for (field, funcs) in by {
            for func in self.toward(&funcs).into_keys() {
                if !self.walk.is_std(func) {
                    out.entry(func).or_default().insert(field.clone());
                }
            }
        }
        out
    }

    /// The calls outside std that can act, by position: a call of a host
    /// function that is not pure or of a function that acts, one through an
    /// interface that an implementation of acts in, a rendering that such a
    /// body shows a part of, and a call or an iteration that is given a
    /// function value whose body acts.
    fn acting_calls(&self, acts: &HashSet<FuncId>) -> Vec<ActingCall> {
        let mut out = Vec::new();
        for func in self.walk.own().filter(|x| acts.contains(x)) {
            self.acting_in(func, acts, &mut out);
        }
        out.sort_by(|a, b| a.at.cmp(&b.at));
        out
    }

    fn acting_in(&self, func: FuncId, acts: &HashSet<FuncId>, out: &mut Vec<ActingCall>) {
        /// The implementations that a call reaches, and those that act.
        #[derive(Clone, Copy, Default)]
        struct Tally(usize, usize);
        let l = &self.walk.linked;
        let mut direct: HashSet<*const Instr> = HashSet::new();
        let mut values: HashSet<*const Instr> = HashSet::new();
        let mut dispatch: HashMap<*const Instr, Tally> = HashMap::new();
        for way in self.walk.ways(func) {
            let at = std::ptr::from_ref(way.at);
            let is_acting = acts.contains(&way.to);
            match way.kind {
                Edge::Call if is_acting => _ = direct.insert(at),
                Edge::Value if is_acting => _ = values.insert(at),
                Edge::Display if !self.walk.is_named_part(way) => {}
                Edge::Dispatch | Edge::Debug | Edge::Display => {
                    let tally = dispatch.entry(at).or_default();
                    tally.0 += 1;
                    tally.1 += usize::from(is_acting);
                }
                _ => {}
            }
        }
        // What holds a function value whose body acts.
        let mut held: HashSet<Temp> = HashSet::new();
        if !values.is_empty() {
            loop {
                let before = held.len();
                for instr in l.instrs(func) {
                    let (dst, is_made) = match instr {
                        Instr::Copy(x) => (x.dst, true),
                        Instr::Make(x) => (x.dst, true),
                        Instr::FuncValue(x) => (x.dst, true),
                        Instr::Iter(x) => (x.dst, true),
                        Instr::Ref(x) => (x.dst, false),
                        _ => continue,
                    };
                    let is_value = values.contains(&std::ptr::from_ref(instr));
                    if dst != Temp::NONE && (is_value || is_made && is_given(instr, &held)) {
                        held.insert(dst);
                    }
                }
                if held.len() == before {
                    break;
                }
            }
        }
        for instr in l.instrs(func) {
            let at = std::ptr::from_ref(instr);
            let tally = dispatch.get(&at).copied();
            let is_all = tally.is_some_and(|x| x.0 == x.1);
            let is_some = tally.is_some_and(|x| x.1 > 0);
            let mut pos = instr.pos();
            let (acts, some) = match instr {
                Instr::Iter(_) => (is_given(instr, &held), None),
                Instr::Render(x) => {
                    let part = x.impls.first();
                    let part = part.and_then(|x| l.image[x.func].imp.as_ref());
                    let name = |x: &ImplFunc| format!("{}.{}", l.str(x.interface), l.str(x.func));
                    let name = || part.map(name).unwrap_or_default();
                    (is_some, (!is_all).then(name))
                }
                Instr::Call(_) | Instr::Defer(_) => {
                    let is_given = is_given(instr, &held);
                    if let Some(call) = crosses(instr) {
                        // A deferred call is where it is written, and not at
                        // its `defer`.
                        pos = call.pos;
                        (self.walk.crosses_acting(instr) || is_given, None)
                    } else if direct.contains(&at) || is_given || is_all {
                        (true, None)
                    } else {
                        let call = match instr {
                            Instr::Defer(x) => &x.call,
                            Instr::Call(x) => x,
                            _ => continue,
                        };
                        let name = call.callee.map_or("", |x| l.symbol(x));
                        (is_some, Some(name.to_string()))
                    }
                }
                _ => continue,
            };
            if acts {
                out.push(ActingCall {
                    at: self.walk.place(pos),
                    holder: func,
                    some,
                });
            }
        }
    }
}

/// Whether `instr` reads one of `held`.
fn is_given(instr: &Instr, held: &HashSet<Temp>) -> bool {
    let of_call = |x: &Call| {
        let func = (x.form == CalleeForm::Indirect).then_some(&x.func);
        x.args.iter().chain(func).any(|x| held.contains(x))
    };
    match instr {
        Instr::Copy(x) => held.contains(&x.src),
        Instr::Make(x) => x.ops.iter().chain([&x.tail]).any(|x| held.contains(x)),
        Instr::FuncValue(x) => x.captures.iter().any(|x| held.contains(x)),
        Instr::Iter(x) => x.args.iter().any(|x| held.contains(x)),
        Instr::Call(x) => of_call(x),
        Instr::Defer(x) => of_call(&x.call),
        _ => false,
    }
}

impl Walk<'_> {
    /// The functions outside std, by position.
    fn own(&self) -> impl Iterator<Item = FuncId> + '_ {
        let all = self.functions().iter().copied();
        all.filter(|&x| !self.is_std(x))
    }

    /// Whether `instr` calls a host function that is not pure.
    fn crosses_acting(&self, instr: &Instr) -> bool {
        let key = crosses(instr).and_then(|x| x.callee);
        let kind = key.map(|x| crossing(self.linked.symbol(x)).map(|x| x.kind));
        kind.is_some_and(|x| x != Some(Kind::Pure))
    }

    /// Whether `way` is to what shows a part of a value that is displayed, of
    /// a type that the rendering names.
    fn is_named_part(&self, way: &Way) -> bool {
        let Instr::Render(render) = way.at else {
            return false;
        };
        let is_it = |x: &PartImpl| self.linked.function(x.func) == Some(way.to);
        way.kind == Edge::Display && render.impls.iter().any(is_it)
    }

    /// Where the code outside std calls each function outside it, names it as
    /// a value, or reads the `once` that it is for.
    fn sites(&self) -> HashMap<FuncId, Vec<Pos>> {
        let mut out: HashMap<FuncId, Vec<Pos>> = HashMap::new();
        for func in self.own() {
            for way in self.ways(func).iter().filter(|x| !self.is_std(x.to)) {
                let is_site = match way.kind {
                    Edge::Call | Edge::Dispatch | Edge::Value | Edge::Once => true,
                    Edge::Debug => matches!(way.at, Instr::Render(_)),
                    _ => self.is_named_part(way),
                };
                if is_site {
                    out.entry(way.to).or_default().push(way.at.pos());
                }
            }
        }
        out
    }
}
