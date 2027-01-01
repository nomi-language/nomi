//! What is said of a `return`, a `try` or an assertion that has nothing to
//! leave.

use crate::arena::TypeId;
use crate::names::Name;
use crate::program::Program;

/// A place that nothing leaves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Closed {
    /// The value of a `once`.
    Once(Name),
    /// A parameter's default, with the parameter as a message names it.
    Param(Box<str>),
    /// A field's default, `x` of `Shape.Circle`.
    Field { name: Name, owner: Box<str> },
    /// The name of a table's row.
    RowName,
    /// A table's row, which only `assert` and `refute` end.
    Row,
}

/// `what` is the keyword that leaves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadExit {
    From {
        what: &'static str,
        place: Closed,
    },
    /// `assert` in a lambda, where it is only the lambda's value.
    AssertsInLambda {
        what: &'static str,
    },
    /// `assert` in a function that does not return what it fails with.
    Asserts {
        what: &'static str,
        ty: TypeId,
    },
    /// `assert` in a function that returns a `Result` with the error `ty`.
    AssertsWith {
        what: &'static str,
        ty: TypeId,
    },
    /// A `try` over a `from`, as in `a Result`, in a lambda whose value is
    /// of `ty`, which is one of the two that a `try` leaves when `either`.
    OutOfLambda {
        from: &'static str,
        ty: TypeId,
        either: bool,
    },
    /// The errors of a lambda's `try`s, or the error of its result and theirs,
    /// which are not one type.
    TwoErrors {
        one: TypeId,
        other: TypeId,
    },
}

impl BadExit {
    pub fn message(&self, program: &Program) -> String {
        match self {
            BadExit::From { what, place } => {
                let text = |name: &Name| program.text(*name);
                let (place, why) = match place {
                    Closed::Once(name) => (
                        format!("the initializer of `once {}`", text(name)),
                        "a `once` has no function to return from",
                    ),
                    Closed::Param(label) => (
                        format!("the default of {label}"),
                        "a default has no function to return from",
                    ),
                    Closed::Field { name, owner } => (
                        format!("the default of field '{}' of {owner}", text(name)),
                        "a default has no function to return from",
                    ),
                    Closed::RowName => (
                        "the name of a `subtests` row".to_string(),
                        "the name is evaluated on its own, before the row runs",
                    ),
                    Closed::Row => (
                        "a `subtests` body".to_string(),
                        match *what {
                            "return" => "a row is not a function, and each row runs to its end",
                            "try" => {
                                "a row is not a function, so there is nothing to return the Err \
                                 or None to"
                            }
                            _ => "every row runs, in order",
                        },
                    ),
                };
                format!("`{what}` cannot be used in {place}: {why}")
            }
            BadExit::AssertsInLambda { what } => format!(
                "`{what}` inside a lambda becomes the lambda's return value instead of failing \
                 the test, and the caller discards it — move it out of the lambda, or have the \
                 lambda return what you want to assert about"
            ),
            BadExit::Asserts { what, ty } => format!(
                "`{what}` can return AssertionFailure, but the enclosing function returns {}",
                program.display(*ty)
            ),
            BadExit::AssertsWith { what, ty } => format!(
                "`{what}` can return AssertionFailure, but the enclosing function returns \
                 Result<_, {}>",
                program.display(*ty)
            ),
            BadExit::TwoErrors { one, other } => format!(
                "inconsistent error types in `try` expressions: {} vs {}",
                program.display(*one),
                program.display(*other)
            ),
            BadExit::OutOfLambda { from, ty, either } => {
                let ty = program.display(*ty);
                match either {
                    false => format!(
                        "`try` cannot propagate {from} out of a lambda whose result is {ty}: the \
                         lambda must produce a Result or an Option"
                    ),
                    true => format!(
                        "`try` on {from} cannot propagate out of a lambda whose result is {ty}: \
                         the lambda must produce {from}"
                    ),
                }
            }
        }
    }
}
