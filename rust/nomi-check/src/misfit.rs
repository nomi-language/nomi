//! What is said of a value whose type its place does not take.

use crate::arena::TypeId;
use crate::known::Item;
use crate::names::Name;
use crate::program::Program;
use crate::types::TypeKind;

/// The place, for its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Misfit {
    /// One the message only names: `return type mismatch`.
    At(&'static str),
    /// A call's argument, counted from 1.
    Argument(usize),
    NamedArgument(Name),
    /// One whose type has no impl of the interface that is taken.
    Lacks(Box<Misfit>),
    /// What `in` looks for, or in.
    Membership(&'static str),
    /// The right operand of an operator's function, called by name.
    OfOperator(usize),
    /// `field 'x' of Point`
    Field {
        name: Name,
        owner: Box<str>,
    },
    /// A field of a variant's literal.
    VariantField(Name),
    /// `Pair(1, 2)`
    Element {
        at: usize,
        owner: Name,
    },
    /// `Prices{"a" => 1}`
    Entry {
        owner: Name,
        part: &'static str,
    },
    /// The default of what is named: `parameter 'x'`.
    Default(Box<str>),
    /// What a `with` replaces.
    Replacement(Box<str>),
    /// What an `else` gives in place of what a variant's pattern matches.
    Fallback(Name),
    /// Two values that are compared.
    Compared(&'static str),
    Branches,
    /// What a lambda leaves with, beside what it ends with.
    Leaves,
    Breaks,
    /// An operand of `and` or `or`, with what to write when it is a pattern.
    Operands(&'static str, Option<Box<str>>),
    Not,
    /// The right operand of an operator.
    Operand {
        op: &'static str,
        interface: Name,
    },
    /// What a `try` leaves with, in a function that returns `returned`.
    Error {
        returned: TypeId,
        /// Whether an `impl From` could convert it.
        converts: bool,
    },
    /// An `if`'s.
    /// A condition, which is of an `if`, of an arm or a guard.
    Condition(&'static str),
    /// A literal in a pattern.
    Pattern {
        literal: Box<str>,
    },
    /// What a `type` is made of.
    /// A tuple where a type over another is built, by the first items that
    /// differ.
    Apart,
    Wrapped {
        constructor: Box<str>,
        whole: Name,
        /// Whether a pipe passes the value, which is then a tuple whole.
        piped: bool,
    },
    /// The record a struct or a variant is made of.
    Record {
        constructor: Box<str>,
    },
}

impl From<&'static str> for Misfit {
    fn from(what: &'static str) -> Misfit {
        Misfit::At(what)
    }
}

/// `a` or `an`, before a type or a name.
pub fn article(name: &str) -> &'static str {
    let you = ["Uni", "Uu", "Ur", "Us", "Ut", "Eu"];
    let an = name.starts_with(['A', 'E', 'I', 'O', 'U']);
    match an && !you.iter().any(|x| name.starts_with(x)) {
        true => "an",
        false => "a",
    }
}

/// `name` with an article, when it starts with a letter.
pub(crate) fn with_article(name: &str) -> String {
    match name.chars().next() {
        Some('A' | 'E' | 'I' | 'O' | 'a' | 'e' | 'i' | 'o') => format!("an {name}"),
        Some(x) if x.is_ascii_alphabetic() => format!("a {name}"),
        _ => name.to_string(),
    }
}

impl Misfit {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Misfit::Argument(_) | Misfit::NamedArgument(_) | Misfit::Membership(_) => {
                "argument-type-mismatch"
            }
            _ => "",
        }
    }

    pub(crate) fn label(&self, program: &Program) -> String {
        match self {
            Misfit::Argument(at) | Misfit::OfOperator(at) => format!("argument {at}"),
            Misfit::NamedArgument(name) => format!("argument '{}'", program.text(*name)),
            Misfit::Membership(what) => what.to_string(),
            _ => String::new(),
        }
    }

    pub(crate) fn message(&self, program: &Program, want: TypeId, have: TypeId) -> String {
        let of_tuple = matches!(program.types.kind(want), TypeKind::Tuple(_));
        let mut both = program.display_both(want, have);
        if let Misfit::Error { .. } = self {
            // Beside the errors that the wanted one is made from already.
            let from = program.known.get(Item::From).into_iter();
            let heads = from.flat_map(|x| program.heads_of(x));
            let of = |x| program.types.as_named(x).map(|x| x.0);
            let of_want = heads.filter(|x| of(x.receiver).is_some_and(|x| of(want) == Some(x)));
            let made_from: Vec<_> = of_want.flat_map(|x| x.args.iter().flatten()).collect();
            let made_from: Vec<TypeId> = made_from.into_iter().copied().collect();
            let mut shown = program
                .display_distinct(&[want, have], &made_from)
                .into_iter();
            if let (Some(want), Some(have)) = (shown.next(), shown.next()) {
                both = (want, have);
            }
        }
        let (want, have) = both;
        let expected = |what: &str| format!("{what}: expected {want}, got {have}");
        let text = |name: &Name| program.text(*name);
        match self {
            Misfit::At(what) => expected(what),
            Misfit::Condition(what) => format!("{what} must be {want}, got {have}"),
            Misfit::Argument(_)
            | Misfit::NamedArgument(_)
            | Misfit::OfOperator(_)
            | Misfit::Membership(_) => expected(&self.label(program)),
            Misfit::Lacks(what) => {
                let interface = want.split('<').next().unwrap_or_default();
                format!(
                    "{}: {have} does not implement {interface}",
                    what.label(program)
                )
            }
            Misfit::Field { name, owner } => {
                expected(&format!("field '{}' of {owner}", text(name)))
            }
            Misfit::Fallback(name) => format!(
                "the fallback stands in for {}'s payload of type {want}, got {have}",
                text(name)
            ),
            Misfit::VariantField(name) => {
                expected(&format!("field '{}' type mismatch", text(name)))
            }
            Misfit::Element { at, owner } => expected(&format!("element {at} of {}", text(owner))),
            Misfit::Entry { owner, part } => expected(&format!("{} {part} type", text(owner))),
            Misfit::Default(of) => format!("default value for {of} is {have}, expected {want}"),
            Misfit::Replacement(of) => {
                format!("`{of}` replacement expects {want}, got {have}")
            }
            Misfit::Compared(what) => format!("{what} type mismatch: {want} vs {have}"),
            Misfit::Branches => {
                format!("if/else branch type mismatch: then is {want}, else is {have}")
            }
            Misfit::Leaves => {
                format!("return type mismatch: boundary returns {want}, got {have}")
            }
            Misfit::Breaks => {
                format!("break value type mismatch: the callback's result is {want}, got {have}")
            }
            Misfit::Operands(op, _) => format!("'{op}' operands must be Bool, got {have}"),
            Misfit::Not => format!("`not` takes a Bool, got {have}"),
            Misfit::Operand { op, interface } => format!(
                "binary {op} right operand mismatch: {} expects {want}, got {have}",
                text(interface)
            ),
            Misfit::Error { returned, converts } => {
                let what = "`try` error type mismatch";
                let returned = program.display(*returned);
                let help = match converts {
                    true => format!(
                        "write `impl From<{have}> for {want}` and the `try` converts the error, \
                         or convert it before the `try` with Result.map_err"
                    ),
                    false => "convert the error before the `try`, for example with Result.map_err"
                        .to_string(),
                };
                format!(
                    "{} (the enclosing function returns {returned}); {help}",
                    expected(what)
                )
            }
            Misfit::Pattern { literal } => format!(
                "pattern {literal} is {} {have}, but the value is {} {want}",
                article(&have),
                article(&want)
            ),
            Misfit::Wrapped {
                constructor,
                whole,
                piped: false,
            } if of_tuple && **constructor == *text(whole) => {
                format!("{constructor} wraps {want}, got {have}")
            }
            Misfit::Wrapped {
                constructor, whole, ..
            } => {
                let (whole, a) = (text(whole), article(&want));
                let takes = format!("so {constructor}(...) takes {a} {want}; got {have}");
                if **constructor == *whole {
                    format!("{whole} wraps {want}, {takes}")
                } else {
                    let of = article(whole);
                    format!("{constructor} builds {of} {whole}, which wraps {want}, {takes}")
                }
            }
            Misfit::Apart => format!("cannot unify {want} with {have}"),
            Misfit::Record { constructor } => format!(
                "{constructor} expects an anonymous struct literal {{...}} matching its fields, \
                 got {have}"
            ),
        }
    }
}
