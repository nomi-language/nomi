//! What is said of an impl that is not what its interface asks for.

use crate::arena::{DeclId, TypeId};
use crate::names::Name;
use crate::program::Program;
use crate::refusal::Over;

/// What an impl of `interface` for a type written as `ty` does wrong.
#[derive(Clone, Debug)]
pub struct Nonconforming {
    pub interface: DeclId,
    pub ty: Box<str>,
    /// The interface's function, or the impl's.
    pub function: Name,
    pub how: Nonconformity,
}

#[derive(Clone, Debug)]
pub enum Nonconformity {
    /// It writes a function that the interface has not.
    Extra,
    /// It writes one that the interface's default answers for.
    Final,
    Missing,
    /// It lacks one that the type has as its own.
    Owned,
    Count {
        have: usize,
        want: usize,
    },
    Renamed {
        have: Box<str>,
        want: Name,
    },
    /// A parameter, counted from 1, that stands for `self`.
    SelfParam {
        at: usize,
        have: TypeId,
        want: TypeId,
    },
    /// `narrows` is an enum that would have to be a type it embeds, with that
    /// type, where that is all that differs.
    Param {
        at: usize,
        have: TypeId,
        want: TypeId,
        narrows: Option<(TypeId, TypeId)>,
    },
    Return {
        have: TypeId,
        want: TypeId,
        narrows: Option<(TypeId, TypeId)>,
    },
    /// One that asks more of a type parameter than the interface does.
    Asks {
        param: Name,
        bound: DeclId,
        /// Whether the parameter is the impl's own.
        of_impl: bool,
    },
    /// It takes a default whose `where self` the type does not meet.
    Unmet {
        missing: Vec<TypeId>,
        asked: Vec<TypeId>,
        /// What the type is over, when it is a distinct one.
        over: Option<Over>,
    },
    /// It takes a default that makes or reads its `self`, which the type
    /// does not let it.
    Closed {
        builds: bool,
        takes_apart: bool,
        opaque: bool,
    },
}

impl Nonconforming {
    pub(crate) fn code(&self) -> &'static str {
        match self.how {
            Nonconformity::Missing => "missing-impl-function",
            _ => "",
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let ty = &self.ty;
        let function = program.text(self.function);
        let interface = program.text(program.decls[self.interface].name);
        let all = |of: &[TypeId]| {
            let of: Vec<String> = of.iter().map(|&x| program.display(x)).collect();
            of.join(" and ")
        };
        let but_narrows = |narrows: &Option<(TypeId, TypeId)>| match *narrows {
            Some((whole, part)) => format!(
                ", and {} may hold a variant other than {}",
                program.display(whole),
                program.display(part)
            ),
            None => String::new(),
        };
        match &self.how {
            Nonconformity::Extra => format!(
                "impl '{interface}' for '{ty}': function '{function}' is not part of the interface"
            ),
            Nonconformity::Final => format!(
                "impl function '{function}': '{function}' is a final default on interface \
                 '{interface}'; mark it `open` on the interface to allow overriding"
            ),
            Nonconformity::Missing => format!(
                "impl '{interface}' for '{ty}': missing function '{function}' required by \
                 interface '{interface}'"
            ),
            Nonconformity::Owned => {
                let params = program.type_decl(self.interface).map(|x| x.params.clone());
                let params = params.unwrap_or_default();
                let params = params.iter().map(|&x| program.types.params[x].name);
                let params: Vec<&str> = params.map(|x| program.text(x)).collect();
                let params = match params.is_empty() {
                    true => String::new(),
                    false => format!("<{}>", params.join(", ")),
                };
                format!(
                    "`fn {function}` on '{ty}' is a type function, not an implementation \
                     function; move it into an `impl {interface}{params} for {ty}` block to \
                     satisfy the interface"
                )
            }
            Nonconformity::Count { have, want } => format!(
                "impl function '{function}' takes {have} parameters, but interface \
                 '{interface}' declares {want}"
            ),
            Nonconformity::Renamed { have, want } => format!(
                "impl function '{function}': parameter name '{have}' does not match interface \
                 declaration '{}'",
                program.text(*want)
            ),
            Nonconformity::SelfParam { at, have, want } => {
                let (have, want) = program.display_both(*have, *want);
                format!(
                    "impl function '{function}': parameter {at} has type {have}, but it stands \
                     for `self`, which this block implements for {want}"
                )
            }
            Nonconformity::Param {
                at,
                have,
                want,
                narrows,
            } => {
                let but = but_narrows(narrows);
                let (have, want) = program.display_both(*have, *want);
                format!(
                    "impl function '{function}': parameter {at} has type {have}, but interface \
                     '{interface}' declares {want}{but}"
                )
            }
            Nonconformity::Return {
                have,
                want,
                narrows,
            } => {
                let but = but_narrows(narrows);
                let (have, want) = program.display_both(*have, *want);
                format!(
                    "impl function '{function}': return type {have} does not match interface \
                     '{interface}' return type {want}{but}"
                )
            }
            Nonconformity::Asks {
                param,
                bound,
                of_impl,
            } => {
                let param = program.text(*param);
                let bound = program.text(program.decls[*bound].name);
                let there = match of_impl {
                    true => {
                        format!("; put it on the impl block (`impl ... where {param}: {bound}`)")
                    }
                    false => String::new(),
                };
                format!(
                    "impl function '{function}': `where {param}: {bound}` is not required by \
                     interface '{interface}', and a call through the interface does not check \
                     it{there}"
                )
            }
            Nonconformity::Unmet { missing, asked, .. } => format!(
                "`{ty}` does not implement {}, which `{interface}.{function}`'s default \
                 requires (`where self: {}`)",
                all(missing),
                all(asked)
            ),
            Nonconformity::Closed {
                builds,
                takes_apart,
                opaque: true,
            } => {
                let uses = match (builds, takes_apart) {
                    (true, true) => "builds and takes apart",
                    (true, false) => "builds",
                    _ => "takes apart",
                };
                format!(
                    "`{ty}` is opaque here, so it can't use `{interface}.{function}`'s \
                     default, which {uses} `self`; write `fn {function}` in this impl"
                )
            }
            Nonconformity::Closed { .. } => format!(
                "`{ty}` has a rule, so it can't use `{interface}.{function}`'s default, which \
                 builds one with `self(...)` and checks no rule; write `fn {function}` in this \
                 impl"
            ),
        }
    }
}
