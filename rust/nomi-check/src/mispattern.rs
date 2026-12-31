//! What is said of a pattern that no value it is matched against can fit.

use crate::arena::TypeId;
use crate::diagnostic::joined;
use crate::misfit::{article, with_article};
use crate::names::Name;
use crate::program::Program;
use crate::unproven::Ruled;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mispattern {
    /// `what` takes a value of another shape than `ty`.
    Needs {
        what: Box<str>,
        ty: TypeId,
    },
    TupleCount {
        have: usize,
        want: usize,
    },
    NoVariant {
        name: Name,
        owner: Name,
    },
    BoundTwice {
        name: Name,
    },
    /// A name that a `once` has already, where a pattern may fail to match,
    /// so that it reads as a test and is none.
    ShadowsOnce {
        name: Name,
    },
    /// A name that one alternative of an `or` binds and another does not.
    NotInEach {
        name: Name,
        binds: Box<str>,
        lacks: Box<str>,
    },
    /// A name of one type in the first alternative and another in a later one.
    OfTwoTypes {
        name: Name,
        first: (Box<str>, TypeId),
        next: (Box<str>, TypeId),
    },
    UnitPayload,
    /// `Dot(x)`, for a variant that holds nothing.
    NoData {
        name: Name,
    },
    /// A variant that holds something, matched by its name alone.
    NeedsPayload {
        name: Name,
        fields: Vec<Name>,
    },
    /// A variant written without its enum, which nothing imports.
    BareVariant {
        name: Name,
        owner: Name,
    },
    /// It names another type than the value's, `of` when it is a declared one.
    NamesOther {
        named: Box<str>,
        of: Option<TypeId>,
        ty: TypeId,
    },
    /// `Mood.Blue`, for a value of another enum. `of` is what `Mood` is.
    QualifiedByOther {
        written: Box<str>,
        of: Box<str>,
        whole: Name,
    },
    /// `Of.Blue`, where `Of` is `what` and no type.
    QualifiedByNoType {
        qualifier: Box<str>,
        what: Box<str>,
    },
    /// `Port(a, b)`, where `of`, the type `named`, is over no tuple.
    NoTuple {
        named: Box<str>,
        of: TypeId,
    },
    NamesOtherStruct {
        named: Box<str>,
        ty: TypeId,
    },
    NamesRecord {
        named: Box<str>,
        ty: TypeId,
    },
    NoField {
        name: Name,
        owner: Box<str>,
    },
    /// Fields it leaves out without a `..`.
    /// `bare` is whether it is a variant's with no field named.
    LeavesOut {
        head: Box<str>,
        fields: Vec<Name>,
        bare: bool,
    },
    /// A type taken apart where its declaration does not let it be.
    Opaque {
        whole: Name,
        home: Box<str>,
    },
}

/// How many fields a message names.
const MOST_NAMED: usize = 5;

impl Mispattern {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Mispattern::NeedsPayload { .. } => "variant-pattern-needs-payload",
            Mispattern::ShadowsOnce { .. } => "once-shadow",
            Mispattern::LeavesOut { .. } => "partial-struct-pattern",
            _ => "",
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let text = |name: &Name| program.text(*name);
        let shown = |ty: &TypeId| program.display(*ty);
        match self {
            Mispattern::Needs { what, ty } => format!("{what}, got {}", shown(ty)),
            Mispattern::TupleCount { have, want } => {
                format!("tuple pattern has {have} elements but expected {want}")
            }
            Mispattern::NoVariant { name, owner } => {
                format!("variant {} not found in enum {}", text(name), text(owner))
            }
            Mispattern::BoundTwice { name } => format!(
                "`{}` is bound twice in one pattern; give each binding its own name",
                text(name)
            ),
            Mispattern::ShadowsOnce { name } => {
                let name = text(name);
                format!(
                    "this binds a new `{name}`, which matches every value; `{name}` is a `once`"
                )
            }
            Mispattern::NotInEach { name, binds, lacks } => format!(
                "`{}` is bound by `{binds}` but not by `{lacks}`; every alternative of an `or` \
                 pattern must bind the same names",
                text(name)
            ),
            Mispattern::OfTwoTypes { name, first, next } => {
                let (one, other) = program.display_both(first.1, next.1);
                format!(
                    "`{}` is {} {one} in `{}` but {} {other} in `{}`; a name an `or` pattern \
                     binds has one type in every alternative",
                    text(name),
                    article(&one),
                    first.0,
                    article(&other),
                    next.0
                )
            }
            Mispattern::UnitPayload => {
                "the pattern `Unit` takes no payload; write `Unit` or `_`".to_string()
            }
            Mispattern::NoData { name } => {
                let name = text(name);
                format!("variant {name} carries no data; use the bare pattern {name}")
            }
            Mispattern::NeedsPayload { name, fields } => {
                let name = text(name);
                let such_as = match &fields[..] {
                    [] => format!("{name}(_) or {name}(name)"),
                    [first, rest @ ..] => {
                        let more = if rest.is_empty() { "" } else { ", .." };
                        format!("{name}{{..}} or {name}{{{}:{more}}}", text(first))
                    }
                };
                format!(
                    "variant {name} carries data; pattern needs an explicit payload (e.g. {such_as})"
                )
            }
            Mispattern::BareVariant { name, owner } => {
                let (name, owner) = (text(name), text(owner));
                format!("bare variant '{name}' in pattern position; use '.{name}' (or '{owner}.{name}')")
            }
            Mispattern::NamesOther { named, of, ty } => {
                let both = of.map(|of| program.display_both(of, *ty));
                let both = both.filter(|_| of.is_some_and(|x| shown(&x) == shown(ty)));
                let (named, ty) = both.unwrap_or_else(|| (named.to_string(), shown(ty)));
                format!(
                    "pattern names {named}, but the value is {}",
                    with_article(&ty)
                )
            }
            Mispattern::QualifiedByOther { written, of, whole } => {
                let whole = text(whole);
                format!(
                    "pattern `{written}` is qualified by {of}, but the value matched is {} {whole}",
                    article(whole)
                )
            }
            Mispattern::QualifiedByNoType { qualifier, what } => {
                format!("`{qualifier}` is {what}, not a type")
            }
            Mispattern::NoTuple { named, of } => {
                let of = Ruled::new(program, *of);
                let is = if of.is_subtype() {
                    "is a subtype of"
                } else {
                    "wraps"
                };
                format!(
                    "{} {is} {}, which is not a tuple; match it as one value: `{named}(x)`",
                    of.name,
                    of.over()
                )
            }
            Mispattern::NamesOtherStruct { named, ty } => {
                format!(
                    "struct pattern names {named}, but the value is a {}",
                    shown(ty)
                )
            }
            Mispattern::NamesRecord { named, ty } => format!(
                "struct pattern names {named}, but the value is the anonymous struct {}",
                shown(ty)
            ),
            Mispattern::NoField { name, owner } => {
                format!("field {} not found in type {owner}", text(name))
            }
            Mispattern::LeavesOut { head, fields, .. } => {
                let s = if fields.len() > 1 { "s" } else { "" };
                let quoted = fields.iter().map(|x| format!("'{}'", text(x)));
                let quoted: Vec<String> = quoted.take(MOST_NAMED).collect();
                let list = match &quoted[..] {
                    all if fields.len() > MOST_NAMED => {
                        format!("{} and {} more", all.join(", "), fields.len() - MOST_NAMED)
                    }
                    all => joined(all),
                };
                format!("this {head} pattern leaves out the field{s} {list}")
            }
            Mispattern::Opaque { whole, home } => format!(
                "cannot destructure opaque type '{}' outside `{home}`",
                text(whole)
            ),
        }
    }
}
