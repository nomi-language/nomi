//! What is said of a use that no one impl of its interface answers, where
//! the type has several.

use crate::arena::TypeId;
use crate::diagnostic::joined;
use crate::program::Program;

/// A use of a type with an impl at each of `at`, the interface's arguments
/// there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unchosen {
    /// The function used, `Holds.holds?`, or the interface that a bound
    /// names.
    pub used: Box<str>,
    pub receiver: TypeId,
    pub at: Vec<Vec<TypeId>>,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// No impl takes arguments of these types.
    NoneTakes(Vec<TypeId>),
    /// Several take the arguments, which another type could choose among.
    ByArgument,
    /// Only the results differ.
    ByResult,
    /// A bound leaves the interface's arguments open.
    OfBound,
}

impl Unchosen {
    pub(crate) fn message(&self, program: &Program) -> String {
        let taken = match &self.why {
            Why::NoneTakes(args) => &args[..],
            _ => &[],
        };
        let types: Vec<TypeId> = self.at.iter().flatten().chain(taken).copied().collect();
        let mut shown = program.display_distinct(&types, &[]).into_iter();
        let at = self.at.iter().map(|x| {
            let args: Vec<String> = shown.by_ref().take(x.len()).collect();
            format!("`{}`", args.join(", "))
        });
        let at = joined(&at.collect::<Vec<_>>());
        let (used, receiver) = (&self.used, program.display(self.receiver));
        let head = format!("{used} for `{receiver}` has impls at {at}");
        match &self.why {
            Why::NoneTakes(args) if args.is_empty() => {
                format!("{head}, and none takes these arguments")
            }
            Why::NoneTakes(_) => {
                let args: Vec<String> = shown.map(|x| format!("`{x}`")).collect();
                format!("{head}, and none takes {}", joined(&args))
            }
            Why::ByArgument => {
                format!("{head}; the argument's type does not choose one: annotate it")
            }
            Why::ByResult => format!(
                "{head}; only the result's type tells them apart, and nothing here expects one: \
                 annotate the result"
            ),
            Why::OfBound => format!(
                "`{receiver}` implements `{used}` at {at}, and the call's arguments do not \
                 choose one for this bound: annotate them"
            ),
        }
    }
}
