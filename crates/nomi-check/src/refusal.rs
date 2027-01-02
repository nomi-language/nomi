//! What is said of a call that cannot build what it names.

use crate::misfit::{article, with_article};
use crate::names::Name;
use crate::program::Program;

/// `label` is the constructor as the message names it, `Shape.Circle`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `.None(1)`, where the variant holds nothing.
    NoData { label: Box<str> },
    /// `.None{}`, where the variant holds nothing.
    NoBraces { label: Box<str>, brackets: bool },
    /// A call of a type, or of a variant over one, that has one value.
    OneValue { label: Box<str>, variant: bool },
    /// A variant with fields that is not given one record.
    NoPositionalForm { label: Box<str> },
    /// A type over another that is not given one value.
    TakesOne {
        label: Box<str>,
        /// The type built, when the constructor is not named for it.
        whole: Option<Name>,
        over: Over,
        got: usize,
    },
    /// A type over a tuple that is given another number of elements.
    Elements {
        whole: Name,
        over: Over,
        want: usize,
        got: usize,
    },
    /// A variant shaped like a struct, named where it is not built.
    NotAFunction { label: Box<str> },
    /// Arguments beside the value a pipe passes.
    Piped {
        label: Box<str>,
        more: usize,
        record: bool,
    },
    /// A struct that is not given one record.
    TakesRecord { whole: Name, got: usize },
    /// A type whose values only its own file makes. `by` is the function of
    /// the type that would make one, when that is how.
    Opaque {
        whole: Name,
        home: Box<str>,
        by: Option<Name>,
    },
    /// An update that names a field of a struct whose fields only its own
    /// file sees.
    OpaqueField {
        field: Name,
        whole: Name,
        home: Box<str>,
    },
}

/// What a type is over, as its declaration says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Over {
    pub subtype: bool,
    /// Each parent of a subtype, or the one type that is wrapped.
    pub types: Vec<crate::arena::TypeId>,
}

impl Over {
    /// The first type, and what is said of the whole.
    pub(crate) fn shown(&self, program: &Program) -> (String, String) {
        let types = self.types.iter().map(|&x| program.display(x));
        let types: Vec<String> = types.collect();
        let is = if self.subtype {
            "is a subtype of"
        } else {
            "wraps"
        };
        let first = types.first().cloned().unwrap_or_default();
        (first, format!("{is} {}", types.join(" and ")))
    }
}

impl Refusal {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Refusal::NoData { .. } | Refusal::NoBraces { .. } => "variant-carries-no-data",
            Refusal::Opaque { .. } => "opaque-construction",
            Refusal::Elements { .. } | Refusal::TakesRecord { .. } => "argument-count",
            _ => "",
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let text = |name: &Name| program.text(*name);
        match self {
            Refusal::NoData { label } => {
                format!("variant {label} carries no data; write {label} without parentheses")
            }
            Refusal::NoBraces { label, brackets } => {
                let after = if *brackets { "brackets" } else { "braces" };
                format!("variant {label} carries no data; write {label} without {after}")
            }
            Refusal::OneValue { label, variant } => {
                let what = if *variant { "variant" } else { "type" };
                format!("{label} is a zero-sized {what} and takes no arguments; write {label}")
            }
            Refusal::NoPositionalForm { label } => format!(
                "{label} is a struct-shaped variant and has no positional form; construct it with \
                 {label}{{...}} or {label}({{...}})"
            ),
            Refusal::NotAFunction { label } => format!(
                "{label} is a struct-shaped variant and is not a function value; build it with \
                 {label}{{...}} or {label}({{...}}), inside a lambda where a function is needed"
            ),
            Refusal::TakesOne {
                label,
                whole,
                over,
                got,
            } => {
                let (first, over) = over.shown(program);
                let builds = match whole {
                    Some(whole) => {
                        let whole = text(whole);
                        format!("{label} builds {} {whole}, which {over}", article(whole))
                    }
                    None => format!("{label} {over}"),
                };
                let one = with_article(&first);
                format!("{builds}, so {label}(...) takes one argument, {one}; got {got}")
            }
            Refusal::Elements {
                whole,
                over,
                want,
                got,
            } => format!(
                "{} {}, a tuple of {want} elements; got {got}",
                text(whole),
                over.shown(program).1
            ),
            Refusal::Piped {
                label,
                more,
                record,
            } => {
                let what = if *record { "record" } else { "value" };
                format!("{label} takes the piped {what} as its only argument, got {more} more")
            }
            Refusal::TakesRecord { whole, got } => {
                let whole = text(whole);
                format!(
                    "{whole} takes 1 argument, got {got}; expected {whole}({{...}}) with the \
                     struct's fields"
                )
            }
            Refusal::Opaque {
                whole,
                home,
                by: Some(by),
            } => {
                let (whole, by) = (text(whole), text(by));
                format!(
                    "`{whole}.{by}` constructs the opaque type '{whole}', whose construction is \
                     private to {home} — use an exported constructor function"
                )
            }
            Refusal::OpaqueField { field, whole, home } => format!(
                "cannot update field '{}' of opaque type '{}' outside {home} — use an exported \
                 constructor function",
                text(field),
                text(whole)
            ),
            Refusal::Opaque { whole, home, .. } => format!(
                "constructor of opaque type '{}' is private to {home} — use an exported \
                 constructor function",
                text(whole)
            ),
        }
    }
}
