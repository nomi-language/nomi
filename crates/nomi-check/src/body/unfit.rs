//! What to do with a value whose type its place does not take: how to make
//! one that fits, or why none does.

use super::block::ungrouped;
use nomi_syntax::ast::{self, Node, NodeKind, Spread};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, TypeId};
use crate::diagnostic::{Diagnostic, Problem};
use crate::elaborate::{Step, StepKind};
use crate::infer::Mode;
use crate::known::Item;
use crate::misfit::{article, with_article, Misfit};
use crate::misshapen::Misshapen;
use crate::names::Name;
use crate::program::{LocalKind, Means, Shape};
use crate::source::Extent;
use crate::types::{FuncType, TypeKind};
use crate::unproven::Ruled;
use crate::variance::Variance;

use super::names::Found;
use super::syntax::{argument, is_number, is_old, path_text};
use super::Checker;

/// Where a value is that does not fit, and the value when what is said of it
/// reads it.
pub(super) struct Place<'a> {
    pub at: Extent,
    pub node: Option<&'a Node>,
}

impl<'a> From<&'a Node> for Place<'a> {
    fn from(node: &'a Node) -> Place<'a> {
        (Extent::from(node), node).into()
    }
}

impl<'a> From<(Extent, &'a Node)> for Place<'a> {
    fn from((at, node): (Extent, &'a Node)) -> Place<'a> {
        Place {
            at,
            node: Some(node),
        }
    }
}

impl<'a> From<(Pos, &'a Node)> for Place<'a> {
    fn from((at, node): (Pos, &'a Node)) -> Place<'a> {
        (Extent::from(at), node).into()
    }
}

impl From<Extent> for Place<'_> {
    fn from(at: Extent) -> Self {
        Place { at, node: None }
    }
}

impl From<Pos> for Place<'_> {
    fn from(at: Pos) -> Self {
        Extent::from(at).into()
    }
}

impl From<&Spread> for Place<'_> {
    fn from(at: &Spread) -> Self {
        Extent::from(at).into()
    }
}

/// The functions that make a collection of an `Iter`.
const COLLECTS: [(Item, &str); 4] = [
    (Item::List, "Iter.to_list"),
    (Item::Map, "Iter.to_map"),
    (Item::Set, "Iter.to_set"),
    (Item::Vector, "Iter.to_vector"),
];

const RUNTIME_NOUN: &str = "a `Noun` is a `noun` declaration, whose gender and forms the compiler \
                            holds every phrase to; text known only at run time, such as a \
                            product's name from a database, has neither, so pass a declared noun \
                            (`shop.book`), or give the phrase a `String` parameter it writes as \
                            `{$name}`";

const ERROR_AS_TEXT: &str = "write the error as a String that says what failed: `|> try \
                             Result.map_err(fn e -> \"...: ${e}\")`";

/// What the value written at a place can say of why it does not fit there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reads {
    /// A function whose parameters have defaults.
    Defaults,
    /// A name for the whole of what an arm matched.
    Whole,
    /// A name that a pattern bound to an `Option`.
    OneShort,
    /// A typed literal, and a number.
    Literals,
    /// A percent, which is no whole number.
    Percent,
}

/// What is read of the value at the place `what`. It reads more at some places
/// than at others.
fn read_at(what: &Misfit) -> &'static [Reads] {
    use Reads::{Defaults, Literals, OneShort, Percent, Whole};
    match what {
        Misfit::At("return type mismatch" | "case branch type mismatch") => &[Whole, Literals],
        Misfit::At("type mismatch") => &[Defaults, Literals],
        Misfit::At("vector element type mismatch" | "set element type mismatch") => &[],
        Misfit::At("list element type mismatch") | Misfit::Field { .. } => &[Literals],
        Misfit::Pattern { .. } => &[Percent],
        Misfit::Argument(_) | Misfit::NamedArgument(_) => &[Defaults, Whole, OneShort, Literals],
        Misfit::At(_) | Misfit::Entry { .. } => &[OneShort, Literals],
        _ => &[],
    }
}

/// The first percent in `node`, which is written with number literals alone.
fn percent_in(node: &Node) -> Option<&str> {
    match &ungrouped(node).kind {
        NodeKind::PercentLit(x) => Some(&x.lexeme),
        NodeKind::Unary(x) => percent_in(&x.right),
        NodeKind::Binary(x) => percent_in(&x.left).or_else(|| percent_in(&x.right)),
        _ => None,
    }
}

/// A number literal as it is written, with its sign, and whether it is whole.
/// None for one with an exponent.
fn number_text(node: &Node) -> Option<(String, bool)> {
    let mut node = ungrouped(node);
    let mut sign = "";
    if let NodeKind::Unary(x) = &node.kind {
        if x.op.0 == "-" {
            (sign, node) = ("-", ungrouped(&x.right));
        }
    }
    match &node.kind {
        NodeKind::IntLit(x) => Some((format!("{sign}{}", x.lexeme), true)),
        NodeKind::FloatLit(x) if !x.lexeme.contains(['e', 'E']) => {
            Some((format!("{sign}{}", x.lexeme), false))
        }
        _ => None,
    }
}

impl<'a> Checker<'_, 'a> {
    /// Reports a `have` at a place that takes a `want`.
    pub(super) fn mismatch(
        &mut self,
        what: impl Into<Misfit>,
        at: impl Into<Place<'a>>,
        want: TypeId,
        have: TypeId,
    ) {
        let want = self.resolved(want);
        let have = self.resolved(have);
        if self.is_refused(want) || self.is_refused(have) {
            return;
        }
        // Whether it implements an interface may turn on a part that was refused.
        let asks = self.program().as_interface(want).is_some();
        if asks && self.program().holds_unknown(have) {
            return;
        }
        let (what, at) = (what.into(), at.into());
        let help = self.unfit(&what, at.node, want, have);
        let (want, have) = (self.told(want), self.told(have));
        let problem = Problem::Mismatch { what, want, have };
        let mut found = Diagnostic::new(self.file(), at.at, problem);
        found.help = help;
        self.program().diagnostics.push(found);
    }

    /// What to do about the `have` that `node` gives at the place `what`,
    /// where a `want` is asked for.
    pub(super) fn unfit(
        &mut self,
        what: &Misfit,
        node: Option<&'a Node>,
        want: TypeId,
        have: TypeId,
    ) -> Vec<String> {
        let mut out = Vec::new();
        if let Misfit::Branches = what {
            out.extend(self.branches_as_one(want, have));
            return out;
        }
        // A default that does not fit has no help.
        if let Misfit::Default(_) = what {
            return out;
        }
        if let Misfit::Error { .. } = what {
            out.extend(self.wrapped_error(want, have));
            let display = self.known(Item::Display);
            let shows = display.is_some_and(|x| self.implements(have, x));
            if shows && self.is(Some(want), Item::String) {
                out.push(ERROR_AS_TEXT.into());
            }
        }
        if let Misfit::Operands(_, Some(patterns)) = what {
            out.push(format!(
                "`or` here joins two Bool values; to test several patterns, put them in \
                 parentheses: `{patterns}`"
            ));
        }
        if let Some(node) = node.map(argument) {
            for reads in read_at(what) {
                let read = match reads {
                    Reads::Defaults => self.by_lambda(node, want, have),
                    Reads::Whole => self.whole_result(node, want, have),
                    Reads::OneShort => self.one_short(node, want, have),
                    Reads::Percent => self.percent(node, want),
                    Reads::Literals => {
                        out.extend(self.typed_literal(node, want, have));
                        self.number(node, want)
                    }
                };
                out.extend(read);
            }
        }
        out.extend(self.unlike_type(want, have));
        if let Misfit::At("case branch type mismatch") = what {
            out.extend(self.branches_as_one(want, have));
        }
        let shown = self.program().display(want);
        out.extend(node.and_then(|x| self.only_some_fields(x, &shown)));
        out
    }

    /// What says why no value of `have` is a `want`, whatever it is.
    pub(super) fn unlike_type(&mut self, want: TypeId, have: TypeId) -> Option<String> {
        let (want, have) = (self.resolved(want), self.resolved(have));
        if let TypeKind::Conjunction(members) = self.kind(want).clone() {
            return self.unlike_each(want, &members, have);
        }
        if self.program().as_interface(want).is_none() {
            return self.unlike_value(want, have);
        }
        let declared = matches!(
            self.kind(have),
            TypeKind::Named(..) | TypeKind::Intersection(_)
        ) && self.program().interfaces_of(have).is_none();
        match *self.kind(have) {
            // An interface's value holds what implements it, and not what a
            // bound would take by its parts.
            TypeKind::Tuple(_) | TypeKind::Record(_) | TypeKind::Func(_) => {
                let help = self.bound_help(have, want, true);
                help.or_else(|| self.unlike_value(want, have))
            }
            TypeKind::Param(param) => {
                let this = self.body.interface.map(|x| x.1);
                let own = self.body.env.params.iter().any(|x| x.1 == param);
                if !own || this == Some(param) {
                    return None;
                }
                let of = self.bounder(param);
                let asks = self.program().display(want);
                Some(self.with_bound(&of, param, &asks))
            }
            _ if declared => {
                let help = self.unlike_value(want, have);
                help.or_else(|| self.bound_help(have, want, true))
            }
            _ => self.unlike_value(want, have),
        }
    }

    /// The first of `members`, the interfaces of the conjunction `whole`,
    /// that `have` is not.
    fn unlike_each(&mut self, whole: TypeId, members: &[TypeId], have: TypeId) -> Option<String> {
        let held = self.program().interfaces_of(have);
        for &member in members {
            if let Some(held) = &held {
                let of = |c: &mut Self, x| c.program().types.as_named(x).map(|x| x.0);
                let need = of(self, member);
                if !held.iter().any(|&x| of(self, x) == need) {
                    let program = &self.declared.program;
                    let shown = |x| program.display(x);
                    return Some(format!(
                        "a {} value need not implement {}, so it does not convert to {}",
                        shown(have),
                        shown(member),
                        shown(whole)
                    ));
                }
                continue;
            }
            if self.would(Mode::Assign, member, have) {
                continue;
            }
            let (shown, asked) = self.program().display_bound(have, member);
            let why = self.unlike_type(member, have);
            let why = why.map_or(String::new(), |x| format!("; {x}"));
            return Some(format!("{shown} does not implement {asked}{why}"));
        }
        None
    }

    fn unlike_value(&mut self, want: TypeId, have: TypeId) -> Option<String> {
        if let Some((whole, part)) = self.narrower(want, have) {
            return Some(self.only_a_match(whole, part));
        }
        if let Some(help) = self.unlike_rule(want, have) {
            return Some(help);
        }
        if self.is(Some(want), Item::Noun) && self.is(Some(have), Item::String) {
            return Some(RUNTIME_NOUN.into());
        }
        if self.takes_params(want, have).is_some() {
            return None;
        }
        if let Some(help) = self.unlike_args(want, have) {
            return Some(help);
        }
        if !self.is(Some(have), Item::Iter) {
            return None;
        }
        let by = COLLECTS.iter().find(|x| self.is(Some(want), x.0))?.1;
        Some(format!(
            "an Iter is not a collection; collect it into one with `|> {by}()`"
        ))
    }

    // Enums.

    /// The enum in `have`, and the type that it embeds and that stands in its
    /// place in `want`.
    pub(super) fn narrower(&mut self, want: TypeId, have: TypeId) -> Option<(TypeId, TypeId)> {
        let (want, have) = (self.resolved(want), self.resolved(have));
        if self.program().embeds(have, want) {
            return Some((have, want));
        }
        let pairs: Vec<(TypeId, TypeId)> = match (self.kind(want), self.kind(have)) {
            (TypeKind::Named(x, a), TypeKind::Named(y, b)) if x == y && a.len() == b.len() => {
                a.iter().copied().zip(b.iter().copied()).collect()
            }
            (TypeKind::Tuple(a), TypeKind::Tuple(b)) if a.len() == b.len() => {
                a.iter().copied().zip(b.iter().copied()).collect()
            }
            (TypeKind::Record(a), TypeKind::Record(b)) if a.len() == b.len() => {
                let other = |name| b.iter().find(|x| x.0 == name).map(|x| x.1);
                let pairs = a.iter().map(|x| Some((x.1, other(x.0)?)));
                pairs.collect::<Option<_>>()?
            }
            // A function's parameters flow the other way.
            (TypeKind::Func(a), TypeKind::Func(b)) if a.params.len() == b.params.len() => {
                let params = b.params.iter().copied().zip(a.params.iter().copied());
                params.chain([(a.ret, b.ret)]).collect()
            }
            _ => return None,
        };
        pairs.into_iter().find_map(|(x, y)| self.narrower(x, y))
    }

    /// How to pass a function that takes a `part` where one that takes the
    /// enum `whole`, which embeds it, is called: `by` is its name.
    pub(super) fn pass_a_match(&mut self, whole: TypeId, part: TypeId, by: Option<&str>) -> String {
        let pattern = self.pattern_of(part);
        let whole = with_article(&self.shown_name(whole));
        let body = by.map_or("...".to_string(), |x| format!("{x}(value) ..."));
        format!(
            "pass a function that takes {whole} and matches it first, with `case value` and the \
             arm `{pattern} -> {body}`"
        )
    }

    /// The name of the declared type `ty`, without its arguments.
    fn shown_name(&mut self, ty: TypeId) -> String {
        let decl = self.named(ty).map(|x| x.0);
        decl.map_or(String::new(), |x| self.text(self.name_of(x)).to_string())
    }

    pub(super) fn only_a_match(&mut self, whole: TypeId, part: TypeId) -> String {
        let pattern = self.pattern_of(part);
        let (whole, part) = (self.shown_name(whole), self.shown_name(part));
        format!(
            "{whole} may hold a variant other than {part}, and only a match narrows it: `case \
             value` with the arm `{pattern} -> ...`"
        )
    }

    /// The pattern of the variant that `part` is of an enum that embeds it.
    fn pattern_of(&mut self, part: TypeId) -> String {
        let Some((decl, _)) = self.named(part) else {
            return String::new();
        };
        let shape = self.program().type_decl(decl).map(|x| x.shape.clone());
        let holds = match shape {
            Some(Shape::Distinct { .. } | Shape::Subtype { .. }) => "(_)",
            _ => "{..}",
        };
        format!(".{}{holds}", self.text(self.name_of(decl)))
    }

    // Types with a rule.

    /// How a value of `have` becomes a `want`, a subtype or a `type` that is
    /// built through a check.
    pub(super) fn unlike_rule(&mut self, want: TypeId, have: TypeId) -> Option<String> {
        if self.open(have) {
            return None;
        }
        if let TypeKind::Intersection(_) = self.kind(want) {
            return Some(self.each_parent(want, have));
        }
        let (decl, _) = self.named(want)?;
        let shape = self.program().type_decl(decl)?.shape.clone();
        let subtype = match shape {
            Shape::Subtype { .. } => true,
            Shape::Distinct {
                inner: Some(inner), ..
            } => {
                let over = self.program().is_subtype(inner);
                if !over && !self.program().is_ruled(want) {
                    let inner = self.inner_of(want);
                    let direct = inner == Some(have);
                    return direct.then(|| self.opaque_help(want)).flatten();
                }
                false
            }
            _ => return None,
        };
        let under = self.literal_under(want, have);
        let direct = !subtype && {
            let inner = self.inner_of(want);
            self.program().made_of(want) == Some(have) || inner == Some(have)
        };
        if under.is_some() || direct {
            if let Some(help) = self.opaque_help(want) {
                return Some(help);
            }
        }
        let name = self.program().display_decl(want);
        if direct {
            return Some(format!(
                "{name} is a new type, which nothing converts to; build one with `{name}(...)` \
                 from a literal, or check a value with `{name}.option_from(...)`"
            ));
        }
        if let Some(under) = under {
            let of = self.program().display_decl(under);
            let one = format!("{} {of}", article(&of));
            return Some(match subtype {
                true => format!(
                    "{name} is a subtype of {of}, so its literal is {of}'s: write `{of}(...)`, or \
                     check {one} with `{name}.option_from(...)`"
                ),
                false => format!(
                    "{name} is built from {one}, so its call form takes {of}'s literal: write \
                     `{name}({of}(...))`, or check {one} with `{name}.option_from(...)`"
                ),
            });
        }
        if !subtype {
            return None;
        }
        let ancestors = self.program().ancestors(want);
        let mut ancestors = ancestors.into_iter();
        // One of a type parameter's can be of any type.
        let head = self.named(have).map(|x| x.0);
        let is = ancestors.any(|x| {
            let of_param = self.has_params(x) && self.named(x).map(|x| x.0) == head;
            x == have || of_param || self.would(Mode::Same, x, have)
        });
        let parents = self.program().parents(want);
        let parents: Vec<_> = parents.iter().map(|&x| self.program().display(x)).collect();
        let over = (!parents.is_empty()).then(|| parents.join(" and "));
        let of = Ruled::new(&self.declared.program, want);
        is.then(|| {
            format!(
                "{name} is a subtype of {}; check the value with `{name}.option_from(...)`, which \
                 is `Some` {}",
                over.unwrap_or_else(|| of.over()),
                of.some_when()
            )
        })
    }

    /// What a value of `have` is not yet, of the subtypes that `want` is all
    /// of.
    fn each_parent(&mut self, want: TypeId, have: TypeId) -> String {
        let parents = self.program().parents(want);
        let count = parents.len();
        let (mut lacks, mut tests) = (Vec::new(), Vec::new());
        for parent in parents {
            if have != parent && !self.program().subtype_widens(have, parent) {
                let shown = self.program().display(parent);
                lacks.push(format!("{} {shown}", article(&shown)));
                let name = self.program().display_decl(parent);
                tests.push(format!("value is {name}(_)"));
            }
        }
        let shown = self.program().display(have);
        let which = match lacks.is_empty() || lacks.len() == count {
            true => String::new(),
            false => format!(
                ", and {} {shown} need not be {}",
                article(&shown),
                lacks.join(" or ")
            ),
        };
        format!(
            "a value is {} when it is each of them{which}: test it with a pattern for each it is \
             not yet, as in `if {}`, which narrows it, or pass a subtype below all of them",
            self.program().display(want),
            tests.join(" and ")
        )
    }

    /// The `type` whose literal the call form of `ty` takes.
    fn literal_of(&mut self, ty: TypeId) -> Option<TypeId> {
        let base = self.program().made_of(ty)?;
        let decl = self.named(base)?.0;
        let shape = self.program().type_decl(decl).map(|x| &x.shape);
        matches!(shape, Some(Shape::Distinct { inner: Some(_), .. })).then_some(base)
    }

    /// The `type` whose literal builds a `ty`, when `have` is what that is
    /// made of, at any depth.
    fn literal_under(&mut self, ty: TypeId, have: TypeId) -> Option<TypeId> {
        let first = self.literal_of(ty)?;
        let mut seen = vec![first];
        let mut layer = first;
        loop {
            if self.inner_of(layer) == Some(have) || self.program().made_of(layer) == Some(have) {
                return Some(first);
            }
            layer = self.literal_of(layer).filter(|x| !seen.contains(x))?;
            seen.push(layer);
        }
    }

    pub(super) fn opaque_help_of(&self, name: Name, home: &str) -> String {
        format!(
            "{} is opaque outside {home}: build one with a function that file exports",
            self.text(name)
        )
    }

    /// How this file gets a `ty` when an opaque type keeps it from writing
    /// one.
    pub(super) fn opaque_help(&mut self, ty: TypeId) -> Option<String> {
        let decl = self.named(ty)?.0;
        if let Some((name, home)) = self.opaque_outside(decl) {
            return Some(self.opaque_help_of(name, &home));
        }
        let under = self.literal_of(ty)?;
        let decl = self.named(under)?.0;
        let (under, home) = self.opaque_outside(decl)?;
        let subtype = self.program().is_subtype(ty);
        let (name, under) = (self.program().display_decl(ty), self.text(under));
        let one = format!("{} {under}", article(under));
        let is = match subtype {
            true => format!("is a subtype of {under}"),
            false => format!("is built from {one}"),
        };
        Some(format!(
            "{name} {is}, which is opaque outside {home}: get {one} from a function that file \
             exports, and check it with `{name}.option_from(...)`"
        ))
    }

    // Type arguments.

    /// Why the arguments of a generic type do not convert.
    fn unlike_args(&mut self, want: TypeId, have: TypeId) -> Option<String> {
        let (whole, is) = (self.program().display(want), self.program().display(have));
        let head = format!("{is} does not convert to {whole}");
        if let (TypeKind::Func(a), TypeKind::Func(b)) = (self.kind(want), self.kind(have)) {
            if a.params.len() != b.params.len() {
                return None;
            }
            let (a, b) = (a.clone(), b.clone());
            if self.would(Mode::Assign, want, have) {
                return Some(
                    "a type parameter takes a function of exactly its type; pass a lambda of that \
                     type instead"
                        .into(),
                );
            }
            let params = b.params.iter().copied().zip(a.params.iter().copied());
            let mut pairs = [(a.ret, b.ret)].into_iter().chain(params);
            let why = pairs.find_map(|(x, y)| self.unimplemented(x, y))?;
            return Some(format!("{head}: {why}"));
        }
        let (decl, wants, haves) = self.both_args(want, have)?;
        for (i, (want, have)) in wants.into_iter().zip(haves).enumerate() {
            let (want, have) = (self.resolved(want), self.resolved(have));
            if want == have || self.open(want) || self.open(have) {
                continue;
            }
            let program = &self.declared.program;
            let of = program.type_decl(decl);
            let name = program.text(program.decls[decl].name);
            let param = of.and_then(|x| x.params.get(i));
            let param = param.map_or("T", |x| program.text(program.types.params[*x].name));
            let shape = of.map(|x| &x.shape);
            let distinct = matches!(shape, Some(Shape::Distinct { .. } | Shape::Subtype { .. }));
            let varies = program.variance(decl, i);
            if varies == Variance::BOTH {
                let known = program.variances.contains_key(&decl);
                let (holds, take) = match distinct {
                    true => ("inner type both holds", "takes"),
                    false => ("fields both hold", "take"),
                };
                return Some(match known {
                    true => format!(
                        "{head}: {name}'s type parameter {param} is invariant, since {name}'s \
                         {holds} a {param} and {take} one; build a new {whole} from the value's \
                         parts"
                    ),
                    false => format!(
                        "{head}: {name}'s type arguments compare exactly, since its values carry \
                         them; build a new {whole} from the value's parts"
                    ),
                });
            }
            if varies.into {
                let takes = match distinct {
                    true => "inner type only takes",
                    false => "fields only take",
                };
                return Some(format!(
                    "{head}: {name}'s type parameter {param} is contravariant, since {name}'s \
                     {takes} a {param}, so it converts only where {} converts to {}",
                    program.display(want),
                    program.display(have)
                ));
            }
            if let (TypeKind::Func(a), TypeKind::Func(b)) = (self.kind(want), self.kind(have)) {
                let (a, b) = (a.clone(), b.clone());
                if let Some(why) = self.narrow_functions(want, &a, &b) {
                    return Some(format!("{head}: {why}"));
                }
            }
            if let Some(why) = self.unimplemented(want, have) {
                return Some(format!("{head}: {why}"));
            }
        }
        None
    }

    /// The declaration that both types are of, and the arguments of each.
    fn both_args(&self, want: TypeId, have: TypeId) -> Option<(DeclId, Vec<TypeId>, Vec<TypeId>)> {
        let types = &self.declared.program.types;
        let (decl, wants) = types.as_named(want)?;
        let (other, haves) = types.as_named(have)?;
        let same = decl == other && wants.len() == haves.len();
        same.then(|| (decl, wants.to_vec(), haves.to_vec()))
    }

    /// A function of a collection that takes less than those of `want` may be
    /// passed.
    fn narrow_functions(&mut self, want: TypeId, a: &FuncType, b: &FuncType) -> Option<String> {
        if a.params.len() != b.params.len() {
            return None;
        }
        let mut pairs = a.params.iter().zip(&b.params);
        let program = &self.declared.program;
        let is = |x: TypeId| program.as_interface(x).is_some();
        let (wide, narrow) = pairs.find(|x| is(*x.0) && !is(*x.1))?;
        Some(format!(
            "each function takes only {}, and one of type {} may be passed any {}",
            program.display(*narrow),
            program.display(want),
            program.display(*wide)
        ))
    }

    /// The part of `have` that does not implement the interface that `want`
    /// holds in its place.
    fn unimplemented(&mut self, want: TypeId, have: TypeId) -> Option<String> {
        let (want, have) = (self.resolved(want), self.resolved(have));
        if want == have || self.open(want) || self.open(have) {
            return None;
        }
        if self.program().as_interface(want).is_some() && !self.is(Some(want), Item::Iter) {
            if let TypeKind::Param(_) = self.kind(have) {
                return None;
            }
            let (want, have) = (self.program().display(want), self.program().display(have));
            return Some(format!("{have} does not implement {want}"));
        }
        let (decl, wants, haves) = self.both_args(want, have)?;
        let mut pairs = wants.into_iter().zip(haves).enumerate();
        pairs.find_map(|(i, (want, have))| {
            let varies = self.program().variance(decl, i);
            match varies.out && !varies.into {
                true => self.unimplemented(want, have),
                false => None,
            }
        })
    }

    /// What the parameters of the route `have` are, where `want` is one that
    /// has none.
    pub(super) fn takes_params(&mut self, want: TypeId, have: TypeId) -> Option<TypeId> {
        let of = |c: &mut Self, ty| {
            let args = c.args_of(ty, Item::Route)?;
            let first = *args.first()?;
            Some(c.resolved(first))
        };
        let (want, have) = (of(self, want)?, of(self, have)?);
        (self.is_unit(want) && !self.is_unit(have)).then_some(have)
    }

    // The value itself.

    /// A lambda for a function that has defaults, where one that takes less
    /// is asked for.
    fn by_lambda(&mut self, node: &'a Node, want: TypeId, have: TypeId) -> Option<String> {
        let (TypeKind::Func(want), TypeKind::Func(have)) = (self.kind(want), self.kind(have))
        else {
            return None;
        };
        if matches!(ungrouped(node).kind, NodeKind::Lambda(_)) {
            return None;
        }
        let (takes, all) = (want.params.len(), have.params.len());
        let mut defaults = have.defaults as usize;
        if let (0, Some(Found::Decl(of))) = (defaults, self.named_value(ungrouped(node))) {
            let params = self.written_params(of)?;
            defaults = params.iter().filter(|x| x.default.is_some()).count();
        }
        if defaults == 0 || takes >= all || takes < all - defaults {
            return None;
        }
        let name = path_text(ungrouped(node)).unwrap_or_else(|| "f".into());
        let args: Vec<String> = match takes {
            1 => vec!["x".into()],
            _ => (1..=takes).map(|i| format!("x{i}")).collect(),
        };
        let args = args.join(", ");
        let head = match takes {
            0 => "fn".to_string(),
            _ => format!("fn {args}"),
        };
        Some(format!(
            "a function value takes its defaults only where its shorter type is expected, so pass \
             a lambda that calls it: {head} -> {name}({args})"
        ))
    }

    /// A name for a whole `Result` or `Option`, given where one of another
    /// value is asked for.
    fn whole_result(&mut self, node: &Node, want: TypeId, have: TypeId) -> Option<String> {
        let NodeKind::Ident(name) = &node.kind else {
            return None;
        };
        let (_, wants, haves) = self.both_args(want, have)?;
        let result = self.is(Some(have), Item::Result);
        if !result && !self.is(Some(have), Item::Option) {
            return None;
        }
        let same = |c: &mut Self, i: usize| c.resolved(wants[i]) == c.resolved(haves[i]);
        if same(self, 0) || result && !same(self, 1) {
            return None;
        }
        let (whole, of) = (
            self.program().display(have),
            self.program().display(haves[0]),
        );
        let name = &name.name;
        Some(match result {
            true => format!(
                "`{name}` is the whole `{whole}`, so its `Ok` type is still `{of}`; to pass the \
                 error on, write `Err(e) -> Err(e)`, or propagate it with `try`"
            ),
            false => format!(
                "`{name}` is the whole `{whole}`, so its `Some` type is still `{of}`; to pass the \
                 absence on, write `None -> None`, or propagate it with `try`"
            ),
        })
    }

    /// A name that a pattern bound to an `Option` of what is asked for.
    fn one_short(&mut self, node: &Node, want: TypeId, have: TypeId) -> Option<String> {
        let NodeKind::Ident(name) = &node.kind else {
            return None;
        };
        let inner = *self.args_of(have, Item::Option)?.first()?;
        let inner = self.resolved(inner);
        if !self.would(Mode::Assign, want, inner) {
            return None;
        }
        let Some(Means::Local(local)) = self.meaning_at(node.head.pos) else {
            return None;
        };
        let local = self.program().locals[local];
        if local.kind != LocalKind::Binding || !self.by_pattern(local.file, local.pos) {
            return None;
        }
        let name = &name.name;
        let (whole, of) = (self.program().display(have), self.program().display(inner));
        Some(format!(
            "`{name}` is an `{whole}`, bound one level short by the pattern on line {}; write \
             `Some({name})` in its place there to bind the `{of}`",
            local.pos.line
        ))
    }

    /// Whether a pattern binds the name at `pos`, and not a binding of the
    /// name alone.
    fn by_pattern(&self, file: crate::arena::FileId, pos: nomi_syntax::token::Pos) -> bool {
        let mut alone = false;
        walk(
            self.declared.sources[file].tree.view(),
            &mut |head, shape| {
                let is = cast::<ast::Binding>(shape).is_some();
                alone |= is && head.is_some_and(|x| x.pos == pos);
                !alone
            },
        );
        !alone
    }

    /// How to change only the fields that `node` writes, a brace without `..`
    /// where an update takes a `whole`.
    pub(super) fn only_some_fields(&mut self, node: &Node, whole: &str) -> Option<String> {
        let NodeKind::StructLit(x) = &node.kind else {
            return None;
        };
        if !self.body.whole_new.contains(&node.head.id) {
            return None;
        }
        let written = self.written(node);
        let fields = written.strip_prefix('{').unwrap_or_default();
        let one_line = node.head.pos.line == node.head.span.end.line;
        let write = match one_line && written.len() + "..".len() + ", ".len() <= 60 {
            true => format!("{{.., {}", fields.trim_start()),
            false => {
                let names = x.fields.iter().map(|x| format!("{}: …", x.name));
                format!("{{.., {}}}", names.collect::<Vec<_>>().join(", "))
            }
        };
        Some(format!(
            "a brace without `..` is a whole new {whole}; to change only the fields written, write \
             `{write}`"
        ))
    }

    /// Notes that `value` is what an update gives a field or a key.
    pub(super) fn updates_with(&mut self, value: &Node) {
        if is_old(value) {
            self.misshapen(value, Misshapen::KeepsOld);
        }
        if let NodeKind::StructLit(x) = &value.kind {
            let plain = x.type_name.is_none() && x.spread.is_none();
            if plain && !x.fields.is_empty() {
                self.body.whole_new.insert(value.head.id);
            }
        }
    }

    fn typed_literal(&mut self, node: &Node, want: TypeId, have: TypeId) -> Option<String> {
        let NodeKind::TaggedString(x) = &ungrouped(node).kind else {
            return None;
        };
        if want == have || self.is(Some(have), Item::String) || self.open(want) {
            return None;
        }
        let shown = self.program().display(want);
        let text = self.is(Some(want), Item::String);
        let wanted = match text {
            true => "a String".to_string(),
            false => format!("{} `{shown}`", article(&shown)),
        };
        let built = self.program().display(have);
        let tag = &*x.tag;
        let decl = self.named(have).map(|x| x.0);
        let name = decl.map(|x| self.text(self.name_of(x)).to_string());
        if name.as_deref() != Some(tag) {
            let read = self
                .body
                .steps
                .get((ungrouped(node).head.id, StepKind::Tagged));
            let by = match read {
                Some(Step::Tagged(x)) if x.checked => "`CheckedLiteral` impl",
                Some(_) => "`Literal` impl",
                None => "handler",
            };
            return Some(format!(
                "a typed literal is what `{tag}`'s {by} builds (`{built}`), not {wanted}"
            ));
        }
        let hint = format!("a typed literal is its prefix's type (`{built}`), not {wanted}");
        if !text {
            return Some(hint);
        }
        let to_string = self.intern("to_string");
        let own = decl.and_then(|x| self.type_function(x, to_string));
        let own = own.is_some_and(|x| {
            let holder = self.program().decls[x].holder;
            holder.is_some_and(|x| self.program().impls[x].interface.is_none())
        });
        let display = self.known(Item::Display);
        Some(if own {
            format!("{hint}; `{tag}.to_string` gives its text")
        } else if display.is_some_and(|x| self.implements(have, x)) {
            format!("{hint}; `Display.to_string` gives its text")
        } else {
            hint
        })
    }

    /// How a number literal is written for the type that is asked for.
    pub(super) fn number(&mut self, node: &Node, want: TypeId) -> Option<String> {
        if let Some(help) = self.percent(node, want) {
            return Some(help);
        }
        let want = self.resolved(want);
        let float = self.is(Some(want), Item::Float);
        if let (NodeKind::DecimalLit(x), true) = (&ungrouped(node).kind, float) {
            let text = x.lexeme.trim_end_matches(['d', 'D']);
            return Some(format!(
                "a literal with a `d` is always a Decimal: write `{text}` for a Float"
            ));
        }
        let (text, whole) = number_text(node)?;
        if self.is(Some(want), Item::Decimal) {
            return Some(format!("write `{text}d`, a Decimal"));
        }
        (float && whole).then(|| format!("write `{text}.0`, a Float"))
    }

    /// What is said of a percent beside a whole number, or in the place of
    /// one.
    pub(super) fn percent(&mut self, node: &Node, want: TypeId) -> Option<String> {
        if !is_number(node) {
            return None;
        }
        let text = percent_in(node)?;
        let want = self.base(want);
        let (one, convert) = if self.is(Some(want), Item::Int) {
            (
                "an Int",
                "convert the Int value with `Int.to_decimal` or `Int.to_float`",
            )
        } else if self.is(Some(want), Item::Byte) {
            (
                "a Byte",
                "convert the Byte value with `Byte.to_int` and then `Int.to_decimal` or \
                 `Int.to_float`",
            )
        } else {
            return None;
        };
        Some(format!(
            "`{text}` is a percent, which is a Decimal or a Float and never {one}: {convert}"
        ))
    }

    // Branches.

    /// The one type two branches could be written as.
    pub(super) fn branches_as_one(&mut self, have: TypeId, next: TypeId) -> Option<String> {
        let mut both = [have, next].into_iter();
        if both.any(|x| self.program().interfaces_of(x).is_some()) {
            return None;
        }
        let of = self.common_iter(have, next);
        if let Some(of) = of {
            return Some(format!(
                "both are an {of}, and two kinds of Iter join only where the value's type is \
                 written as one: annotate it `: {of}`, or declare the function's result as `{of}`"
            ));
        }
        let of = self.common_interface(have, next)?;
        Some(format!(
            "both implement {of}, and two types join as an interface only where the value's type \
             is written as one: annotate it `: {of}`, or declare the function's result as `{of}`"
        ))
    }

    fn common_iter(&mut self, have: TypeId, next: TypeId) -> Option<String> {
        let iter = self.known(Item::Iter)?;
        let before = self.body.infer.snapshot();
        let item = self.hole();
        let of = self.program().types.named(iter, &[item]);
        let both = self.unify(Mode::Assign, of, have) && self.unify(Mode::Assign, of, next);
        let of = self.resolved(of);
        self.body.infer.rollback(before);
        (both && !self.open(of)).then(|| self.program().display(of))
    }

    /// The only interface outside std that both types implement and that this
    /// file names, when it takes no arguments.
    fn common_interface(&mut self, have: TypeId, next: TypeId) -> Option<String> {
        let (of, _) = self.named(have)?;
        self.named(next)?;
        let keys = self.program().answers.keys().copied();
        let mut found: Vec<DeclId> = keys.filter(|x| x.0 == of).map(|x| x.1).collect();
        found.sort_unstable();
        let file = self.body.env.file;
        let scope = self.program().files[file].scope;
        found.retain(|&x| {
            let program = &self.declared.program;
            let file = program.decls[x].file;
            let std = program.files[file].module.starts_with("std/");
            !std && program.lookup_decl(scope, program.decls[x].name) == Some(x)
                && self.implements(next, x)
        });
        let [only] = found[..] else {
            return None;
        };
        let bare = self.program().type_decl(only)?.params.is_empty();
        bare.then(|| self.text(self.name_of(only)).to_string())
    }
}
