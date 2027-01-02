//! What is said of patterns that match too little or too much.

use crate::arena::TypeId;
use crate::names::Name;
use crate::program::Program;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Coverage {
    /// Values that no arm of `place` is for. `of` is what the message calls
    /// their type.
    Missing {
        place: &'static str,
        of: Box<str>,
        values: Vec<Box<str>>,
        /// Whether each is a variant.
        variants: bool,
    },
    /// Values without an end, which only `_` is for.
    NeedsRest {
        place: &'static str,
    },
    DeadArm,
    DeadAlternative,
    /// `if Pattern = value` with nothing to test.
    NothingToTest {
        ty: TypeId,
    },
    NothingToElse,
    /// `value is pattern`, for any value.
    AlwaysIs {
        pattern: Box<str>,
        ty: TypeId,
    },
    IsBinds {
        name: Name,
    },
    /// `Pattern = value` without an `else`.
    MayFail {
        ty: TypeId,
    },
}

impl Coverage {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Coverage::Missing { place, .. } | Coverage::NeedsRest { place } if *place == "case" => {
                "non-exhaustive-case"
            }
            Coverage::DeadArm | Coverage::DeadAlternative => "unreachable-arm",
            _ => "",
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        match self {
            Coverage::Missing {
                place, of, values, ..
            } => {
                format!(
                    "non-exhaustive {place} on {of}: missing {}",
                    values.join(", ")
                )
            }
            Coverage::NeedsRest { place } => format!("non-exhaustive {place}: add a `_` arm"),
            Coverage::DeadArm => "this arm never runs: the patterns above already match every \
                                  value it matches"
                .to_string(),
            Coverage::DeadAlternative => "this alternative never matches: the patterns before it \
                                          already match every value it matches"
                .to_string(),
            Coverage::NothingToTest { ty } => format!(
                "this pattern always matches a value of type {}, so the `if` has nothing to test; \
                 bind it on its own line with `pattern = value`",
                program.display(*ty)
            ),
            Coverage::NothingToElse => "this pattern always matches; remove the else".to_string(),
            Coverage::AlwaysIs { pattern, ty } => format!(
                "`{pattern}` matches every value of type {}, so this test is always True",
                program.display(*ty)
            ),
            Coverage::IsBinds { name } => format!(
                "an `is` test binds nothing, so its pattern cannot name `{}`",
                program.text(*name)
            ),
            Coverage::MayFail { ty } => format!(
                "this pattern can fail to match a value of type {}; add `else` to handle a value \
                 it does not match, or match it with `case` or `if Pattern = expr`",
                program.display(*ty)
            ),
        }
    }
}
