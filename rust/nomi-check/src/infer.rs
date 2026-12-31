//! Inference: variables, what they stand for, and unification.
//!
//! An [`Infer`] lasts for one body or one question. It holds every variable
//! made for it and a log of what was solved, so that a trial is undone by
//! [`Infer::rollback`] and no type has to be copied to be tried.
//!
//! There are two kinds of variable. A hole is one type that is not known
//! yet, as an empty list's element is, and once solved it is that type
//! everywhere. An argument stands for a type parameter of what is being
//! called. A later argument of the call may widen it: `pair(circle, shape)`
//! solves `T` as `Circle` and then as the `Shape` that embeds it.

use crate::arena::{DeclId, Id, ImplId, ParamId, TypeId, VarId};
use crate::known::Item;
use crate::program::{Meaning, Program, Shape};
use crate::types::TypeKind;

/// What unification may do with two types that differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Neither side is the one asked for. An interface meets a type that
    /// implements it on either side.
    Same,
    /// The two are one type.
    Strict,
    /// The second is a value for the first: it may be a subtype of it, a
    /// variant's type it embeds, or implement it.
    Assign,
    /// Inside a function's type.
    AssignIn,
    /// Inside a type that varies with its part.
    AssignPart,
    /// Inside a type that does not.
    AssignExact,
}

impl Mode {
    fn widens(self) -> bool {
        matches!(self, Mode::Assign | Mode::AssignIn | Mode::AssignPart)
    }

    /// Whether an interface asks for itself and not for what implements it.
    fn exact(self) -> bool {
        matches!(self, Mode::Strict | Mode::AssignExact)
    }

    /// For a part the type varies with.
    fn part(self) -> Mode {
        match self {
            Mode::Assign | Mode::AssignPart | Mode::AssignIn => Mode::AssignPart,
            Mode::Same | Mode::Strict | Mode::AssignExact => self,
        }
    }

    /// For an argument the type does not vary with.
    fn argument(self) -> Mode {
        match self {
            Mode::Same => Mode::Same,
            Mode::Strict | Mode::AssignIn => Mode::Strict,
            Mode::Assign | Mode::AssignPart | Mode::AssignExact => Mode::AssignExact,
        }
    }

    /// For an interface's argument. `Iter` gives its elements out, so its
    /// own varies.
    fn interface_argument(self, iter: bool) -> Mode {
        match self {
            Mode::AssignIn if iter => Mode::AssignIn,
            Mode::Assign | Mode::AssignPart if iter => Mode::Assign,
            _ => self.argument(),
        }
    }
}

/// Why two types do not unify.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mismatch {
    Different { want: TypeId, have: TypeId },
    Lacks { ty: TypeId, interface: TypeId },
}

impl Mismatch {
    pub fn message(&self, program: &Program) -> String {
        match *self {
            Mismatch::Different { want, have } => format!(
                "cannot unify {} with {}",
                program.display(want),
                program.display(have)
            ),
            Mismatch::Lacks { ty, interface } => format!(
                "{} does not implement {}",
                program.display(ty),
                program.display(interface)
            ),
        }
    }
}

type Unified = Result<(), Mismatch>;

#[derive(Clone, Debug)]
struct Var {
    /// Whether it stands for a type parameter of what is called.
    argument: bool,
    solved: Option<TypeId>,
    /// The interfaces the type parameter asks for.
    bounds: Vec<TypeId>,
}

#[derive(Default)]
pub struct Infer {
    vars: Vec<Var>,
    /// Each solution's variable and what it was solved as before.
    log: Vec<(VarId, Option<TypeId>)>,
}

/// A point to go back to.
#[derive(Clone, Copy, Debug)]
pub struct Snapshot(usize);

impl Infer {
    fn add(&mut self, program: &mut Program, argument: bool) -> TypeId {
        let id = VarId::new(self.vars.len());
        self.vars.push(Var {
            argument,
            solved: None,
            bounds: Vec::new(),
        });
        program.types.intern(TypeKind::Var(id))
    }

    /// A type that is not known yet.
    pub fn hole(&mut self, program: &mut Program) -> TypeId {
        self.add(program, false)
    }

    /// A variable for a type parameter without bounds.
    pub fn argument(&mut self, program: &mut Program) -> TypeId {
        self.add(program, true)
    }

    /// `ty` with a new variable for each of `params`, which keeps the
    /// parameter's bounds.
    pub fn instantiate(&mut self, program: &mut Program, ty: TypeId, params: &[ParamId]) -> TypeId {
        let vars = self.arguments(program, params);
        program.types.substitute(ty, params, &vars)
    }

    /// A new variable for each of `params`.
    pub fn arguments(&mut self, program: &mut Program, params: &[ParamId]) -> Vec<TypeId> {
        let first = self.vars.len();
        let vars: Vec<TypeId> = params.iter().map(|_| self.argument(program)).collect();
        for (i, &param) in params.iter().enumerate() {
            let bounds = program.types.params[param].bounds.clone();
            let bounds = bounds.into_iter();
            let bounds = bounds.map(|x| program.types.substitute(x, params, &vars));
            self.vars[first + i].bounds = bounds.collect();
        }
        vars
    }

    /// What `var` stands for has to implement `bounds` too.
    pub(crate) fn ask(&mut self, program: &Program, var: TypeId, bounds: Vec<TypeId>) {
        if let TypeKind::Var(id) = program.types.kind(var) {
            self.vars[id.index()].bounds.extend(bounds);
        }
    }

    /// The type parameters among `vars` that a call has left unsolved, as
    /// holes, which what uses the call's result may still solve.
    pub(crate) fn leave_open(&mut self, program: &Program, vars: &[TypeId]) {
        for &var in vars {
            if let TypeKind::Var(id) = program.types.kind(var) {
                let of = &mut self.vars[id.index()];
                of.argument = of.argument && of.solved.is_some();
                // What is left for others to solve is still asked for what
                // the type parameter is.
                let bounds = of.bounds.clone();
                let mut rest = *id;
                while let Some(next) = self.vars[rest.index()].solved {
                    match program.types.kind(next) {
                        TypeKind::Var(next) => rest = *next,
                        _ => break,
                    }
                }
                if rest != *id {
                    self.vars[rest.index()].bounds.extend(bounds);
                }
            }
        }
    }

    /// `ty` with every variable replaced: a solved one by what it stands for,
    /// and one nothing solved by `Int`, or by `Unit` where an `Int` does not
    /// do what is asked of it.
    pub(crate) fn closed(&mut self, program: &mut Program, ty: TypeId) -> TypeId {
        loop {
            let resolved = self.resolved(program, ty);
            let mut first = None;
            program.types.walk(resolved, &mut |kind| {
                if let TypeKind::Var(var) = kind {
                    first = first.or(Some(*var));
                }
            });
            let Some(var) = first else {
                return resolved;
            };
            let known = |program: &mut Program, item| match program.known.get(item) {
                Some(decl) => program.types.named(decl, &[]),
                None => program.types.unknown(),
            };
            let int = known(program, Item::Int);
            let bounds = self.vars[var.index()].bounds.clone();
            let fits = bounds.into_iter().all(|bound| {
                let of = program.as_interface(bound);
                of.is_none_or(|x| self.implements(program, int, x.0, &mut Vec::new()))
            });
            let closed = if fits {
                int
            } else {
                known(program, Item::Unit)
            };
            self.solve(var, closed);
        }
    }

    /// Makes the variable `var` stand for `ty`, whatever it stood for.
    pub(crate) fn settle(&mut self, program: &Program, var: TypeId, ty: TypeId) {
        if let TypeKind::Var(id) = *program.types.kind(var) {
            self.solve(id, ty);
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot(self.log.len())
    }

    /// Undoes every solution since `to`.
    pub fn rollback(&mut self, to: Snapshot) {
        while self.log.len() > to.0 {
            if let Some((var, before)) = self.log.pop() {
                self.vars[var.index()].solved = before;
            }
        }
    }

    fn solve(&mut self, var: VarId, ty: TypeId) {
        let slot = &mut self.vars[var.index()].solved;
        self.log.push((var, slot.replace(ty)));
    }

    /// What a hole stands for, and any other type itself.
    pub(crate) fn head(&self, program: &Program, mut ty: TypeId) -> TypeId {
        while let TypeKind::Var(var) = program.types.kind(ty) {
            let var = &self.vars[var.index()];
            match var.solved {
                Some(solved) if !var.argument => ty = solved,
                _ => break,
            }
        }
        ty
    }

    /// `ty` with every solved variable replaced.
    pub fn resolved(&self, program: &mut Program, ty: TypeId) -> TypeId {
        program.types.map(ty, &mut |types, part| {
            if !types.has_vars(part) {
                return Some(part);
            }
            // A solution never holds its own variable, so this ends.
            let mut at = part;
            while let TypeKind::Var(var) = types.kind(at) {
                match self.vars[var.index()].solved {
                    Some(solved) => at = solved,
                    None => return Some(at),
                }
            }
            (at != part).then(|| self.resolved_in(types, at))
        })
    }

    fn resolved_in(&self, types: &mut crate::types::Types, ty: TypeId) -> TypeId {
        types.map(ty, &mut |types, part| {
            if !types.has_vars(part) {
                return Some(part);
            }
            match types.kind(part) {
                TypeKind::Var(var) => match self.vars[var.index()].solved {
                    Some(solved) => Some(self.resolved_in(types, solved)),
                    None => Some(part),
                },
                _ => None,
            }
        })
    }

    fn as_var(&self, program: &Program, ty: TypeId, argument: bool) -> Option<VarId> {
        match program.types.kind(ty) {
            TypeKind::Var(var) if self.vars[var.index()].argument == argument => Some(*var),
            _ => None,
        }
    }

    fn holds(&self, program: &mut Program, ty: TypeId, var: VarId) -> bool {
        let ty = self.resolved(program, ty);
        let mut found = false;
        program.types.walk(ty, &mut |kind| {
            found |= matches!(kind, TypeKind::Var(x) if *x == var);
        });
        found
    }

    /// Runs `trial`, and undoes what it solved when it fails.
    pub(crate) fn attempt(&mut self, trial: impl FnOnce(&mut Self) -> Unified) -> Unified {
        let before = self.snapshot();
        let result = trial(self);
        if result.is_err() {
            self.rollback(before);
        }
        result
    }

    /// Makes `want` and `have` agree as `mode` allows, solving variables in
    /// both. What a failure solved stays solved, for the errors after it.
    pub fn unify(
        &mut self,
        program: &mut Program,
        mode: Mode,
        want: TypeId,
        have: TypeId,
    ) -> Unified {
        let (a, b) = (self.plain(program, want), self.plain(program, have));
        if a == b || self.either(program, a, b, |kind| matches!(kind, TypeKind::Unknown)) {
            return Ok(());
        }
        let different = Err(Mismatch::Different { want: a, have: b });
        self.learn_from_bounds(program, a, b);
        self.learn_from_bounds(program, b, a);

        if let Some(var) = self.as_var(program, a, true) {
            return self.unify_argument(program, mode, var, b);
        }
        if let Some(var) = self.as_var(program, b, true) {
            return match self.vars[var.index()].solved {
                Some(solved) => {
                    let mode = self.again(program, mode, solved);
                    self.unify(program, mode, a, solved)
                }
                None => {
                    if !self.holds(program, a, var) {
                        self.solve(var, a);
                    }
                    Ok(())
                }
            };
        }

        if program.is_bool_value(a, b) || program.is_bool_value(b, a) {
            return Ok(());
        }
        if program.embeds(a, b) {
            return if mode.exact() { different } else { Ok(()) };
        }
        if program.embeds(b, a) {
            return if mode == Mode::Same {
                Ok(())
            } else {
                different
            };
        }
        if mode.widens() {
            if let Some(result) = self.unify_subtype(program, mode, a, b) {
                return if result { Ok(()) } else { different };
            }
        }

        for (var, other) in [(a, b), (b, a)] {
            if let Some(var) = self.as_var(program, var, false) {
                if self.holds(program, other, var) {
                    return different;
                }
                self.solve(var, other);
                return Ok(());
            }
        }
        let known = |ty| program.types.as_named(ty).map(|x| x.0);
        let nothing = program.known.get(Item::Infallible);
        if nothing.is_some() && (known(a) == nothing || known(b) == nothing) {
            return Ok(());
        }
        self.unify_shapes(program, mode, a, b)
    }

    /// `ty` past its solved holes, with `()` as `Unit`.
    fn plain(&self, program: &mut Program, ty: TypeId) -> TypeId {
        let ty = self.head(program, ty);
        match (program.types.kind(ty), program.known.get(Item::Unit)) {
            (TypeKind::Tuple(items), Some(unit)) if items.is_empty() => {
                program.types.named(unit, &[])
            }
            _ => ty,
        }
    }

    fn either(&self, program: &Program, a: TypeId, b: TypeId, is: fn(&TypeKind) -> bool) -> bool {
        is(program.types.kind(a)) || is(program.types.kind(b))
    }

    /// An interface's arguments also say those of the same interface among a
    /// type parameter's bounds: `Iter<Int>` for a `T: Iter<E>` solves `E`.
    fn learn_from_bounds(&mut self, program: &mut Program, interface: TypeId, param: TypeId) {
        let Some(var) = self.as_var(program, param, true) else {
            return;
        };
        let Some((decl, args)) = program.as_interface(interface) else {
            return;
        };
        for bound in self.vars[var.index()].bounds.clone() {
            let Some((of, held)) = program.as_interface(bound) else {
                continue;
            };
            if of == decl && held.len() == args.len() {
                for (want, have) in args.into_iter().zip(held) {
                    let _ = self.unify(program, Mode::Same, want, have);
                }
                return;
            }
        }
    }

    /// The mode for a type parameter's second argument. Two functions for one
    /// parameter have one type.
    fn again(&self, program: &Program, mode: Mode, solved: TypeId) -> Mode {
        match program.types.kind(self.head(program, solved)) {
            TypeKind::Func(_) => Mode::Strict,
            _ => mode,
        }
    }

    fn unify_argument(
        &mut self,
        program: &mut Program,
        mode: Mode,
        var: VarId,
        have: TypeId,
    ) -> Unified {
        let Some(solved) = self.vars[var.index()].solved else {
            if !self.holds(program, have, var) {
                self.solve(var, have);
            }
            return Ok(());
        };
        let embedded = self.head(program, solved);
        if matches!(mode, Mode::Assign | Mode::AssignPart) && program.embeds(have, embedded) {
            self.solve(var, have);
            return Ok(());
        }
        let again = self.again(program, mode, solved);
        let result = self.unify(program, again, solved, have);
        if result.is_err() && mode != Mode::Same && mode != Mode::Strict {
            if let Some(joined) = self.shared_ancestor(program, mode, solved, have) {
                self.solve(var, joined);
                return Ok(());
            }
            // The later one may be the type that holds the earlier one's.
            if matches!(mode, Mode::Assign | Mode::AssignPart) {
                let wider = self.attempt(|infer| infer.unify(program, mode, have, solved));
                if wider.is_ok() {
                    self.solve(var, have);
                    return Ok(());
                }
            }
        }
        result
    }

    /// The nearest type the values of two types with subtypes in them both
    /// are.
    fn shared_ancestor(
        &mut self,
        program: &mut Program,
        mode: Mode,
        solved: TypeId,
        have: TypeId,
    ) -> Option<TypeId> {
        let (solved, have) = (self.resolved(program, solved), self.resolved(program, have));
        let joined = program.join_subtypes(solved, have)?;
        if program.types.has_vars(joined) {
            return None;
        }
        let before = self.snapshot();
        let fits = if mode == Mode::AssignExact {
            joined == have && self.unify(program, Mode::Assign, joined, solved).is_ok()
        } else {
            self.unify(program, mode, joined, solved).is_ok()
                && self.unify(program, mode, joined, have).is_ok()
        };
        if !fits {
            self.rollback(before);
        }
        fits.then_some(joined)
    }

    /// Whether the subtype on one side makes the two agree. None when neither
    /// side's being a subtype matters.
    fn unify_subtype(
        &mut self,
        program: &mut Program,
        mode: Mode,
        a: TypeId,
        b: TypeId,
    ) -> Option<bool> {
        let open = |infer: &Self, ty| infer.as_var(program, ty, false).is_some();
        let (a_open, b_open) = (open(self, a), open(self, b));
        // A value of all the parents of a subtype without a rule is one of it.
        if !b_open && program.is_subtype(a) {
            if let Some(parents) = program.ruleless_parents(a) {
                let all = self.attempt(|infer| {
                    let mut parents = parents.into_iter();
                    parents.try_for_each(|parent| infer.unify(program, mode, parent, b))
                });
                if all.is_ok() {
                    return Some(true);
                }
            }
        }
        if a_open || !program.is_subtype(b) {
            return None;
        }
        let parents = program.parents(b);
        let decl = |ty| program.types.as_named(ty).map(|x| x.0);
        if parents.is_empty() || decl(a).is_some() && decl(a) == decl(b) {
            return None;
        }
        let mut parents = parents.into_iter();
        Some(parents.any(|parent| {
            self.attempt(|infer| infer.unify(program, mode, a, parent))
                .is_ok()
        }))
    }

    fn unify_shapes(&mut self, program: &mut Program, mode: Mode, a: TypeId, b: TypeId) -> Unified {
        let different = Err(Mismatch::Different { want: a, have: b });
        let (want, have) = (program.types.kind(a).clone(), program.types.kind(b).clone());
        match (&want, &have) {
            (TypeKind::Conjunction(members), _) => {
                return self.unify_conjunction(program, mode, a, members, b);
            }
            (_, TypeKind::Conjunction(members)) => {
                if let (Some((decl, args)), false) = (program.as_interface(a), mode.exact()) {
                    let member = members.iter().copied().find(|&x| {
                        let of = program.as_interface(x);
                        of.is_some_and(|x| x.0 == decl && x.1.len() == args.len())
                    });
                    return match member {
                        Some(member) => self.unify(program, mode, a, member),
                        None => different,
                    };
                }
                if mode == Mode::Same {
                    return self.unify_conjunction(program, mode, b, members, a);
                }
                return different;
            }
            _ => {}
        }
        match (program.as_interface(a), program.as_interface(b)) {
            (Some((x, xs)), Some((y, ys))) => {
                if x != y || xs.len() != ys.len() {
                    return different;
                }
                let mode = mode.interface_argument(program.known.is(x, Item::Iter));
                return self.unify_all(program, mode, &xs, &ys);
            }
            (Some(_), None) if mode.exact() => return different,
            (Some(_), None) => return self.conforms(program, mode, a, b),
            (None, Some(_)) if mode == Mode::Same => return self.conforms(program, mode, b, a),
            (None, Some(_)) => return different,
            (None, None) => {}
        }
        match (&want, &have) {
            (TypeKind::Named(x, xs), TypeKind::Named(y, ys)) if x == y => {
                if xs.len() != ys.len() {
                    // A declaration without its arguments stands for any.
                    let whole = program.type_decl(*x).map(|x| &x.shape);
                    let whole = matches!(whole, Some(Shape::Struct { .. } | Shape::Enum { .. }));
                    return if whole { different } else { Ok(()) };
                }
                for (i, (&want, &have)) in xs.iter().zip(ys.iter()).enumerate() {
                    let varies = program.variance(*x, i);
                    match (varies.out, varies.into) {
                        (_, false) => self.unify(program, mode.part(), want, have)?,
                        (false, true) => self.unify(program, mode.part(), have, want)?,
                        (true, true) => self.unify(program, mode.argument(), want, have)?,
                    }
                }
                Ok(())
            }
            (TypeKind::Tuple(xs), TypeKind::Tuple(ys)) if xs.len() == ys.len() => {
                self.unify_all(program, mode.part(), xs, ys)
            }
            (TypeKind::Record(xs), TypeKind::Record(ys)) if xs.len() == ys.len() => {
                for (name, want) in xs {
                    let Some((_, have)) = ys.iter().find(|x| x.0 == *name) else {
                        return different;
                    };
                    self.unify(program, mode.part(), *want, *have)?;
                }
                Ok(())
            }
            (TypeKind::Func(x), TypeKind::Func(y)) if x.params.len() == y.params.len() => {
                if mode.widens() {
                    // What the caller gives must do for what the function
                    // takes, so the parameters' sides are the other way round.
                    self.unify_all(program, Mode::AssignIn, &y.params, &x.params)?;
                    self.unify(program, Mode::AssignIn, x.ret, y.ret)
                } else {
                    self.unify_all(program, Mode::Strict, &x.params, &y.params)?;
                    self.unify(program, Mode::Strict, x.ret, y.ret)
                }
            }
            _ => different,
        }
    }

    fn unify_all(
        &mut self,
        program: &mut Program,
        mode: Mode,
        want: &[TypeId],
        have: &[TypeId],
    ) -> Unified {
        let mut pairs = want.iter().zip(have);
        pairs.try_for_each(|(&want, &have)| self.unify(program, mode, want, have))
    }

    fn unify_conjunction(
        &mut self,
        program: &mut Program,
        mode: Mode,
        want: TypeId,
        members: &[TypeId],
        have: TypeId,
    ) -> Unified {
        let different = Err(Mismatch::Different { want, have });
        if let TypeKind::Conjunction(held) = program.types.kind(have).clone() {
            if !mode.widens() && held.len() != members.len() {
                return different;
            }
            for &member in members {
                let Some((decl, args)) = program.as_interface(member) else {
                    return different;
                };
                let same = held.iter().copied().find(|&x| {
                    let of = program.as_interface(x);
                    of.is_some_and(|x| x.0 == decl && x.1.len() == args.len())
                });
                match same {
                    Some(same) => self.unify(program, mode, member, same)?,
                    None => return different,
                }
            }
            return Ok(());
        }
        if program.as_interface(have).is_some() || mode.exact() {
            return different;
        }
        let mut members = members.iter();
        members.try_for_each(|&member| self.conforms(program, mode, member, have))
    }

    /// Whether `have`, which is no interface, implements `interface`, whose
    /// arguments the impl then says.
    fn conforms(
        &mut self,
        program: &mut Program,
        mode: Mode,
        interface: TypeId,
        have: TypeId,
    ) -> Unified {
        let lacks = Err(Mismatch::Lacks {
            ty: have,
            interface,
        });
        let Some((decl, args)) = program.as_interface(interface) else {
            return lacks;
        };
        let mode = mode.interface_argument(program.known.is(decl, Item::Iter));
        match program.known.item(decl) {
            Some(Item::Debug) => return Ok(()),
            Some(Item::Struct) => {
                return if program.has_fields(have) {
                    Ok(())
                } else {
                    lacks
                };
            }
            Some(Item::DistinctInterface) => {
                return match (program.inner_of(have), args.first()) {
                    (None, _) => lacks,
                    (Some(_), None) => Ok(()),
                    (Some(inner), Some(&want)) => {
                        let fits = self.attempt(|x| x.unify(program, mode, want, inner));
                        fits.or(lacks)
                    }
                };
            }
            _ => {}
        }
        if let Some(parts) = program.needs_of_parts(have, decl) {
            let all = self.parts_do(program, parts, &mut Vec::new());
            return if all { Ok(()) } else { lacks };
        }
        if let TypeKind::Param(param) = program.types.kind(have) {
            for bound in program.types.params[*param].bounds.clone() {
                let Some((of, held)) = program.as_interface(bound) else {
                    continue;
                };
                if of == decl && held.len() == args.len() {
                    let fits = self.attempt(|x| x.unify_all(program, mode, &args, &held));
                    if fits.is_ok() {
                        return Ok(());
                    }
                }
            }
            return lacks;
        }
        let answers = self.answers(program, decl, have);
        let mut fit = Vec::new();
        for answer in &answers {
            let before = self.snapshot();
            let fits = self.take_answer(program, mode, answer, &args);
            self.rollback(before);
            if fits.is_ok() {
                fit.push(answer);
            }
        }
        match fit[..] {
            [] => lacks,
            [only] => self.take_answer(program, mode, only, &args),
            // More than one answers, and nothing yet says which.
            _ => Ok(()),
        }
    }

    /// The impls of `interface` that are for `have` and whose type parameters
    /// it gives what they ask for, each with new variables for them.
    pub(crate) fn answers(
        &mut self,
        program: &mut Program,
        interface: DeclId,
        have: TypeId,
    ) -> Vec<Answer> {
        let mut found = self.candidates(program, interface, have);
        found.retain(|x| {
            let before = self.snapshot();
            let is_for = self.unify(program, Mode::Same, x.receiver, have).is_ok()
                && x.vars.iter().all(|&var| self.meets_bounds(program, var));
            self.rollback(before);
            is_for
        });
        found
    }

    /// The impls of `interface` that are for a type of `have`'s form, whatever
    /// they ask of their type parameters.
    pub(crate) fn candidates(
        &mut self,
        program: &mut Program,
        interface: DeclId,
        have: TypeId,
    ) -> Vec<Answer> {
        let Some((decl, _)) = program.types.as_named(have) else {
            return Vec::new();
        };
        let ids = program.answers.get(&(decl, interface)).cloned();
        let mut out = Vec::new();
        for id in ids.unwrap_or_default() {
            let Some(head) = program.head(id).cloned() else {
                continue;
            };
            let vars = self.arguments(program, &head.params);
            let fill =
                |program: &mut Program, ty| program.types.substitute(ty, &head.params, &vars);
            let receiver = fill(program, head.receiver);
            let args = head.args.iter().map(|x| x.map(|x| fill(program, x)));
            let args = args.collect();
            let before = self.snapshot();
            let is_for = self.unify(program, Mode::Same, receiver, have).is_ok();
            self.rollback(before);
            if is_for {
                out.push(Answer {
                    by: id,
                    vars,
                    receiver,
                    have,
                    args,
                });
            }
        }
        // One of several is chosen among the impls that a file has imported.
        if out.len() > 1 {
            program.demanded.insert((decl, interface));
        }
        out
    }

    pub(crate) fn take_answer(
        &mut self,
        program: &mut Program,
        mode: Mode,
        answer: &Answer,
        args: &[TypeId],
    ) -> Unified {
        self.unify(program, Mode::Same, answer.receiver, answer.have)?;
        for (&want, have) in args.iter().zip(&answer.args) {
            if let Some(have) = have {
                self.unify(program, mode, want, *have)?;
            }
        }
        Ok(())
    }

    /// Whether what a type parameter was solved as implements what the
    /// parameter asks for.
    pub(crate) fn meets_bounds(&mut self, program: &mut Program, var: TypeId) -> bool {
        let TypeKind::Var(id) = *program.types.kind(var) else {
            return true;
        };
        let ty = self.resolved(program, var);
        let bounds = self.vars[id.index()].bounds.clone();
        bounds.into_iter().all(|bound| {
            let Some((interface, _)) = program.as_interface(bound) else {
                return true;
            };
            self.meets(program, ty, interface, &mut Vec::new())
        })
    }

    /// Whether `ty` is what a bound of `interface` asks for: it implements it,
    /// or has it by its shape, which makes no value of the interface.
    fn meets(
        &mut self,
        program: &mut Program,
        ty: TypeId,
        interface: DeclId,
        trying: &mut Vec<TypeId>,
    ) -> bool {
        let named = !matches!(program.types.kind(ty), TypeKind::Param(_));
        self.implements(program, ty, interface, trying)
            || named && program.has_by_shape(ty, program.known.item(interface))
    }

    fn parts_do(&mut self, program: &mut Program, parts: Needs, trying: &mut Vec<TypeId>) -> bool {
        let Needs::Each(parts) = parts else {
            return false;
        };
        parts.into_iter().all(|(part, need)| {
            let part = self.resolved(program, part);
            self.implements(program, part, need, trying)
        })
    }

    /// Whether `ty` implements `interface` with some arguments.
    pub(crate) fn implements(
        &mut self,
        program: &mut Program,
        ty: TypeId,
        interface: DeclId,
        trying: &mut Vec<TypeId>,
    ) -> bool {
        // A recursive type implements what its parts do, so the question
        // inside itself is no reason to say no.
        if trying.contains(&ty) || program.known.is(interface, Item::Debug) {
            return true;
        }
        let bounds = match program.types.kind(ty) {
            TypeKind::Var(_) | TypeKind::Unknown => return true,
            TypeKind::Param(param) => program.types.params[*param].bounds.clone(),
            TypeKind::Conjunction(members) => members.to_vec(),
            TypeKind::Named(decl, _) if program.as_interface(ty).is_some() => {
                return *decl == interface;
            }
            _ => Vec::new(),
        };
        if !bounds.is_empty() {
            let mut bounds = bounds.into_iter();
            return bounds.any(|x| program.as_interface(x).is_some_and(|x| x.0 == interface));
        }
        if let Some(&parent) = program.parents(ty).first() {
            return !program.lacks_impl(ty, interface)
                && self.implements(program, parent, interface, trying);
        }
        if let Some(parts) = program.needs_of_parts(ty, interface) {
            return self.parts_do(program, parts, trying);
        }
        let Some((decl, _)) = program.types.as_named(ty) else {
            return false;
        };
        program.demanded.insert((decl, interface));
        let Some(ids) = program.answers.get(&(decl, interface)).cloned() else {
            return false;
        };
        trying.push(ty);
        let found = ids.into_iter().any(|id| {
            let Some(head) = program.head(id).cloned() else {
                return true;
            };
            let vars = self.arguments(program, &head.params);
            let types = &mut program.types;
            let receiver = types.substitute(head.receiver, &head.params, &vars);
            let before = self.snapshot();
            let mut is_for = self.unify(program, Mode::Same, receiver, ty).is_ok();
            for (&var, &param) in vars.iter().zip(&head.params) {
                let solved = self.resolved(program, var);
                for bound in program.types.params[param].bounds.clone() {
                    let asked = program.as_interface(bound);
                    is_for =
                        is_for && asked.is_none_or(|x| self.meets(program, solved, x.0, trying));
                }
            }
            self.rollback(before);
            is_for
        });
        trying.pop();
        found
    }
}

/// An impl that is for the type asked about.
pub(crate) struct Answer {
    pub(crate) by: ImplId,
    pub(crate) vars: Vec<TypeId>,
    pub(crate) receiver: TypeId,
    pub(crate) have: TypeId,
    pub(crate) args: Vec<Option<TypeId>>,
}

/// What a type without a name needs to implement an interface.
enum Needs {
    /// That each of these types implements the interface beside it.
    Each(Vec<(TypeId, DeclId)>),
    /// It never does.
    Never,
}

impl Program {
    /// What `ty` needs to implement `interface`, when it has no name and so
    /// no impl of its own.
    fn needs_of_parts(&mut self, ty: TypeId, interface: DeclId) -> Option<Needs> {
        let (parts, record) = match self.types.kind(ty) {
            TypeKind::Func(_) => return Some(Needs::Never),
            TypeKind::Tuple(parts) => (parts.to_vec(), false),
            TypeKind::Record(fields) => (fields.iter().map(|x| x.1).collect(), true),
            _ => return None,
        };
        let needs = match self.known.item(interface) {
            Some(Item::Equatable | Item::Hashable | Item::Display) => vec![interface],
            Some(Item::Comparable) if !record => vec![interface],
            Some(Item::ToJson | Item::FromJson) if record => vec![interface],
            Some(Item::ParseFields) if record => {
                let needs = [Item::Parse, Item::Display].into_iter();
                needs.filter_map(|x| self.known.get(x)).collect()
            }
            _ => return Some(Needs::Never),
        };
        let mut out = Vec::new();
        for part in parts {
            for &need in &needs {
                // A subtype is read as its base and then held to its rule.
                let part = match self.known.is(need, Item::Parse) {
                    true => self.subtype_base(part),
                    false => part,
                };
                out.push((part, need));
            }
        }
        Some(Needs::Each(out))
    }

    /// What the parts of `ty`, a tuple or a record, implement for it to
    /// implement `interface`. None when it never does.
    pub(crate) fn asks_of_parts(
        &mut self,
        ty: TypeId,
        interface: DeclId,
    ) -> Option<Vec<(TypeId, DeclId)>> {
        match self.needs_of_parts(ty, interface)? {
            Needs::Each(parts) => Some(parts),
            Needs::Never => None,
        }
    }

    /// The interface `ty` is, and its arguments.
    pub fn as_interface(&self, ty: TypeId) -> Option<(DeclId, Vec<TypeId>)> {
        let (decl, args) = self.types.as_named(ty)?;
        let is = self.decls[decl].kind == crate::program::DeclKind::Interface;
        is.then(|| (decl, args.to_vec()))
    }

    /// Whether `value` is the type of `True` or `False` and `whole` is
    /// `Bool`.
    pub(crate) fn is_bool_value(&self, value: TypeId, whole: TypeId) -> bool {
        let is = |ty, item| {
            let decl = self.types.as_named(ty).map(|x| x.0);
            decl.is_some_and(|x| self.known.is(x, item))
        };
        is(whole, Item::Bool) && (is(value, Item::True) || is(value, Item::False))
    }

    /// Whether `whole` is an enum that embeds `ty`.
    pub fn embeds(&self, whole: TypeId, ty: TypeId) -> bool {
        let decl = |ty| self.types.as_named(ty).map(|x| x.0);
        let Some(part) = decl(ty) else {
            return false;
        };
        let shape = decl(whole).and_then(|x| self.type_decl(x));
        let Some(Shape::Enum { variants }) = shape.map(|x| &x.shape) else {
            return false;
        };
        variants.iter().any(|&variant| match self.meaning(variant) {
            Meaning::Variant(x) => x.embedded.and_then(decl) == Some(part),
            _ => false,
        })
    }

    /// Whether `ty` is a struct or a record.
    pub(crate) fn has_fields(&self, ty: TypeId) -> bool {
        match self.types.kind(ty) {
            TypeKind::Record(_) => true,
            TypeKind::Named(decl, _) => self
                .type_decl(*decl)
                .is_some_and(|x| matches!(x.shape, Shape::Struct { .. })),
            _ => false,
        }
    }

    /// What a `type` is over, with its arguments in it.
    pub(crate) fn inner_of(&mut self, ty: TypeId) -> Option<TypeId> {
        let (decl, args) = self.types.as_named(ty)?;
        let args = args.to_vec();
        let of = self.type_decl(decl)?;
        let Shape::Distinct { inner, .. } = of.shape else {
            return None;
        };
        let params = of.params.clone();
        Some(self.types.substitute(inner?, &params, &args))
    }
}
