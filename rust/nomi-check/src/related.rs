//! The other places that a problem names.
//!
//! A diagnostic is at one place, and may speak of others: the first of two
//! declarations, the type a value was held to. Each is a [`Related`] of the
//! diagnostic, which holds what is there as values, as a
//! [`Problem`](crate::diagnostic::Problem) does.

use nomi_syntax::token::Pos;

use crate::arena::{FileId, TypeId};
use crate::lack::Asks;
use crate::misfit::with_article;
use crate::names::Name;
use crate::program::Program;

#[derive(Clone, Debug)]
pub struct Related {
    pub file: FileId,
    pub pos: Pos,
    /// One past the last byte, or unknown when only the start is.
    pub end: Pos,
    pub what: Beside,
}

/// What is at another place that a problem names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Beside {
    /// The declaration that keeps a name.
    FirstDefined(Name),
    /// The first of two parts of one declaration.
    First,
    /// The first of two equal keys.
    FirstGiven,
    /// The function of an interface that an impl's is held to.
    Asked(Name),
    /// The one that an impl leaves out.
    LeftOut(Name),
    OtherImpl,
    /// The type a function's body is held to.
    Returns,
    /// The value that a pipe passes.
    Piped(TypeId),
    /// The call that makes an iterator without an end.
    Endless(Box<str>),
    /// The pattern that leaves an arm nothing.
    MatchesAll,
    /// The expression that takes a released value out of its block.
    Leaves(Box<str>),
    Exported(Box<str>),
    /// Another place that asks for the impl a type lacks.
    AlsoRequired(Asks),
}

impl Beside {
    pub fn message(&self, program: &Program) -> String {
        let text = |x: &Name| program.text(*x);
        match self {
            Beside::FirstDefined(name) => format!("'{}' is first defined here", text(name)),
            Beside::First => "the first is here".into(),
            Beside::FirstGiven => "first given here".into(),
            Beside::Asked(name) => format!("interface function '{}' is declared here", text(name)),
            Beside::LeftOut(name) => format!("'{}' is declared here", text(name)),
            Beside::OtherImpl => "the other impl is here".into(),
            Beside::Returns => "the return type is declared here".into(),
            Beside::Piped(ty) => {
                format!("the piped value is {}", with_article(&program.display(*ty)))
            }
            Beside::Endless(name) => format!("`{name}` never ends"),
            Beside::MatchesAll => "this pattern matches them all".into(),
            Beside::Leaves(name) => format!("`{name}` leaves the block here"),
            Beside::Exported(name) => format!("`{name}` is exported here"),
            Beside::AlsoRequired(asks) => {
                format!("also required here {}", asks.how(program))
            }
        }
    }
}
