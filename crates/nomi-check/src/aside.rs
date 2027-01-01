//! What is said of a program that is right all the same: text that likely
//! means something else, and a shorter way to write what it does.

use crate::diagnostic::Severity;
use crate::misfit::with_article;
use crate::names::Name;
use crate::program::Program;
use crate::rules::embeds::Unembedded;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aside {
    /// `$name` in a string where a value `name` is in scope.
    DollarText { name: Box<str> },
    /// An `embed` pattern under a path that does not exist.
    NoBase {
        pattern: Box<str>,
        base: Box<str>,
        name: Box<str>,
        /// Whether the other patterns match a file.
        some: bool,
    },
    /// A type parameter that an interface value stands for as well: `param`,
    /// the type of the parameter `value`, bounded by `bound`.
    AsInterface {
        param: Box<str>,
        value: Box<str>,
        bound: Box<str>,
    },
    /// `value as Type` where the value is of that type.
    SameType { ty: Box<str> },
    /// A path to the value that the field being updated holds, which `old`
    /// writes.
    OldByPath { field: Name },
    /// A call that gives an `Option` of a value whose subtype has a function
    /// of the same name that gives a `payload` itself.
    Plainer {
        /// The value as written, when a name spells it.
        value: Option<Box<str>>,
        subtype: Name,
        function: Name,
        payload: Box<str>,
        /// Whether the subtype's name means the subtype where the call is.
        named: bool,
    },
}

impl Aside {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Aside::DollarText { .. } => "dollar-interpolation",
            Aside::NoBase { .. } => "embed-missing",
            Aside::AsInterface { .. } => "interface-value-parameter",
            Aside::SameType { .. } => "redundant-ascription",
            Aside::OldByPath { .. } => "restated-current-value",
            Aside::Plainer { .. } => "plain-counterpart",
        }
    }

    pub(crate) fn severity(&self) -> Severity {
        match self {
            Aside::DollarText { .. } | Aside::NoBase { .. } | Aside::AsInterface { .. } => {
                Severity::Warning
            }
            Aside::SameType { .. } | Aside::OldByPath { .. } | Aside::Plainer { .. } => {
                Severity::Hint
            }
        }
    }

    /// Whether it is of the files around the program, whoever wrote it.
    pub(crate) fn is_of_files(&self) -> bool {
        matches!(self, Aside::NoBase { .. })
    }

    /// Whether a run says it too, and not only a check.
    pub(crate) fn of_a_run(&self) -> bool {
        matches!(self, Aside::DollarText { .. } | Aside::NoBase { .. })
    }

    /// Why a build refuses what it is said of.
    pub(crate) fn of_a_build(&self) -> Option<Unembedded> {
        match self {
            Aside::NoBase { pattern, base, .. } => Some(Unembedded::NoBase {
                text: pattern.clone(),
                base: base.clone(),
            }),
            _ => None,
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        match self {
            Aside::DollarText { name } => format!(
                "`${name}` is text here, not the value of `{name}`: Nomi interpolates with \
                 `${{...}}`, not `$`"
            ),
            Aside::NoBase {
                pattern,
                base,
                name,
                some,
            } => {
                let what = match some {
                    true => "holds nothing under it",
                    false => "is empty",
                };
                format!(
                    "the `embed` pattern `{pattern}` matches no file: `{base}` does not exist, so \
                     `{name}` {what} until it does"
                )
            }
            Aside::AsInterface {
                param,
                value,
                bound,
            } => format!(
                "`{param}` is used only as the type of `{value}`, under one bound: write \
                 `{value}: {bound}`"
            ),
            Aside::SameType { ty } => {
                format!("`as {ty}` is redundant: the value already has type `{ty}`")
            }
            Aside::OldByPath { field } => {
                let field = program.text(*field);
                format!("this reads the value `{field}` already holds here, which `old` writes")
            }
            Aside::Plainer {
                value,
                subtype,
                function,
                payload,
                ..
            } => {
                let subject = match value {
                    Some(value) => format!("`{value}`"),
                    None => "the value".into(),
                };
                let value = value.as_deref().unwrap_or("...");
                let (subtype, function) = (program.text(*subtype), program.text(*function));
                format!(
                    "{subject} is {}: `{subtype}.{function}({value})` is {}, not an Option",
                    with_article(subtype),
                    with_article(payload)
                )
            }
        }
    }

    pub(crate) fn hint(&self) -> Option<String> {
        match self {
            Aside::NoBase { .. } => Some(
                "`nomi run`, `check` and `test` go on with an empty directory there; `nomi build` \
                 refuses the pattern until it matches a file"
                    .into(),
            ),
            Aside::AsInterface { param, bound, .. } => Some(format!(
                "a parameter of type {bound} takes a value of any implementor, as `{param}` does; \
                 keep `{param}` when the caller's type matters past the call"
            )),
            _ => None,
        }
    }
}
