//! What is said of a value given for a type with a rule that nothing shows it
//! keeps: the compiler holds a literal to the rule, and any other value goes
//! through the type's `option_from`.

use crate::arena::TypeId;
use crate::misfit::{article, with_article};
use crate::names::Name;
use crate::program::{Program, Shape};

/// `whole` is the type with the rule, or over one that has a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unproven {
    /// A value of `have` in the call form `label`, `value` as written.
    Computed {
        label: Box<str>,
        /// What stands after the label: `(...)`, or `()` in a pipe.
        call: &'static str,
        whole: TypeId,
        /// What it wraps, where it is no subtype.
        over: Option<TypeId>,
        /// None for a literal with a part that the program computes.
        have: Option<TypeId>,
        value: Box<str>,
    },
    /// A value in its own type's call form.
    Needless {
        label: Box<str>,
        call: &'static str,
        value: Box<str>,
        have: TypeId,
    },
    /// A value of the type that the variant `label` of `owner` embeds, where
    /// one is built: of `inner`, or of a struct's fields.
    Built {
        label: Box<str>,
        owner: Name,
        have: TypeId,
        inner: Option<TypeId>,
    },
    /// A literal of another type than `need`, the one the call form takes.
    LiteralOf {
        label: Box<str>,
        need: TypeId,
        value: Box<str>,
        have: TypeId,
    },
    /// A literal with a `part` that is none.
    Part {
        whole: TypeId,
        parts: &'static str,
        part: Box<str>,
    },
    /// A literal of a type that holds something, whose spreads may not.
    MayBeEmpty {
        whole: TypeId,
        /// The subtype that says so: `whole`, or what it is over.
        holds: TypeId,
        value: Box<str>,
    },
    /// A field of a literal of a struct with a rule that is no literal.
    Field { whole: TypeId, field: Box<str> },
    /// A field that such a literal leaves out.
    Omits { whole: TypeId, field: Box<str> },
    /// An update of such a struct.
    Updates { whole: TypeId },
    /// An update of a value of a `type` over a struct, which is built only
    /// through a check.
    Rebuilds { whole: TypeId },
    /// A record that the program computes, in the call form `label` of such a
    /// struct.
    Record { label: Box<str>, whole: TypeId },
    /// The call form of a type with a rule as a function, `label` as the
    /// program names it. The type is made of a `base`.
    Function {
        label: Box<str>,
        whole: TypeId,
        base: TypeId,
    },
    /// A literal of a type that says a type parameter.
    Open { whole: TypeId, param: TypeId },
}

/// A type with a rule, as a message says it.
pub(crate) struct Ruled<'a> {
    program: &'a Program,
    ty: TypeId,
    pub name: String,
    shape: Option<&'a Shape>,
}

impl<'a> Ruled<'a> {
    pub(crate) fn new(program: &'a Program, ty: TypeId) -> Ruled<'a> {
        let decl = program.types.as_named(ty).map(|x| x.0);
        Ruled {
            program,
            ty,
            name: program.display_decl(ty),
            shape: decl.and_then(|x| program.type_decl(x)).map(|x| &x.shape),
        }
    }

    fn rule(&self) -> Option<&'a str> {
        let decl = self.program.types.as_named(self.ty)?.0;
        self.program.rules.get(&decl).map(|x| &**x)
    }

    pub(crate) fn is_subtype(&self) -> bool {
        self.program.is_subtype(self.ty)
    }

    fn shown(&self) -> String {
        self.program.display(self.ty)
    }

    /// What the type is over.
    pub(crate) fn over(&self) -> String {
        let types = match self.shape {
            Some(Shape::Subtype { parents, .. }) => parents.clone(),
            Some(Shape::Distinct { inner, .. }) => inner.iter().copied().collect(),
            _ => Vec::new(),
        };
        let types: Vec<String> = types.iter().map(|&x| self.program.display(x)).collect();
        types.join(" and ")
    }

    /// When a subtype's `option_from` answers a value.
    pub(crate) fn some_when(&self) -> String {
        match self.rule() {
            Some(rule) => format!("when it satisfies `{rule}` and `None` when not"),
            None => format!("when it is each of {}, and `None` when not", self.over()),
        }
    }

    /// The pattern that tests a value for a subtype.
    fn pattern(&self, what: &str) -> String {
        let name = &self.name;
        format!(
            "or test {what} with the pattern `{name}(name)`: in a `case` arm, as `if \
             {name}(name) = value`, or as `value is {name}(_)`"
        )
    }

    fn build_struct(&self) -> String {
        let (name, rule) = (&self.name, self.rule().unwrap_or_default());
        format!(
            "build a {name} from values known only when the program runs with \
             `{name}.option_from({{...}})`, an `Option<{name}>`, which checks `{rule}`"
        )
    }
}

impl Unproven {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Unproven::Open { .. } => "literal-of-open-type",
            _ => "",
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let ruled = |ty: &TypeId| Ruled::new(program, *ty);
        let shown = |ty: &TypeId| program.display(*ty);
        match self {
            Unproven::Computed {
                label,
                call,
                whole,
                over,
                have,
                ..
            } => {
                let whole = ruled(whole);
                let (name, rule) = (&whole.name, whole.rule());
                let have = have.map(|x| shown(&x));
                let have = have.map_or("a value".into(), |x| format!("{} {x}", article(&x)));
                if whole.is_subtype() {
                    return format!(
                        "{label}{call} takes a literal: {name} is a subtype, and {have} computed \
                         when the program runs may not satisfy its rule"
                    );
                }
                match rule {
                    Some(rule) => format!(
                        "{label}(...) takes a literal: {name} is a validated type, and {have} \
                         computed when the program runs may not satisfy its rule `{rule}`"
                    ),
                    None => {
                        let over = over.map_or_else(|| whole.over(), |x| shown(&x));
                        let one = with_article(&over);
                        format!(
                            "{label}(...) takes a literal or {one}: {name} wraps the subtype \
                             {over}, and {have} computed when the program runs may not be one"
                        )
                    }
                }
            }
            Unproven::Needless {
                label,
                call,
                value,
                have,
            } => {
                let have = with_article(&shown(have));
                format!("{label}{call} is not needed: `{value}` is already {have}")
            }
            Unproven::Built {
                label,
                owner,
                have,
                inner,
            } => {
                let forms = match inner {
                    Some(inner) => format!("{label}(<{}>)", shown(inner)),
                    None => format!("{label}{{...}} or {label}({{...}})"),
                };
                let (one, owner) = (with_article(&shown(have)), program.text(*owner));
                format!(
                    "{label} constructs {one} with {forms}; this argument is already {one} — use \
                     it where {} is expected and it widens",
                    with_article(owner)
                )
            }
            Unproven::LiteralOf {
                label,
                need,
                value,
                have,
            } => {
                let (need, have) = (shown(need), shown(have));
                format!(
                    "{label}(...) takes a literal of {need}, and `{value}` is a literal of {have}"
                )
            }
            Unproven::Part { whole, parts, part } => {
                let whole = ruled(whole);
                let kind = match whole.is_subtype() {
                    true => "a subtype",
                    false => "a validated type",
                };
                format!(
                    "{} is {kind}: a literal of it is checked when the program is compiled, so \
                     each of its {parts} is a literal, and `{part}` is not",
                    whole.name
                )
            }
            Unproven::MayBeEmpty { holds, value, .. } => format!(
                "`{value}` may be empty, and a {} holds something: none of its spreads holds \
                 something, and it writes no element",
                ruled(holds).name
            ),
            Unproven::Field { whole, field } => format!(
                "{} is a validated struct: a literal of it is checked when the program is \
                 compiled, so each field is a literal, and `{field}` is not",
                ruled(whole).name
            ),
            Unproven::Omits { whole, field } => format!(
                "{} is a validated struct: a literal of it writes every field, so its rule can \
                 be checked when the program is compiled; `{field}` is missing",
                ruled(whole).name
            ),
            Unproven::Updates { whole } => {
                let whole = ruled(whole);
                format!(
                    "a patch of the validated struct {} could break its rule `{}`",
                    whole.name,
                    whole.rule().unwrap_or_default()
                )
            }
            Unproven::Rebuilds { whole } => {
                let name = &ruled(whole).name;
                format!(
                    "an update cannot build {} {name}, which is built only through a check of its \
                     rule",
                    article(name)
                )
            }
            Unproven::Record { label, whole } => format!(
                "{label}(...) takes a literal: {} is a validated struct, and a record computed \
                 when the program runs may not satisfy its rule",
                ruled(whole).name
            ),
            Unproven::Function { label, whole, .. } => {
                let whole = ruled(whole);
                let name = &whole.name;
                let kind = match whole.is_subtype() {
                    true => "a subtype",
                    false => "a validated type",
                };
                let subject = match **label == **name {
                    true => format!("`{name}` is {kind} and"),
                    false => format!("`{label}` builds {} {name}, {kind}, and", article(name)),
                };
                format!(
                    "{subject} has no constructor function: its call form `{label}(...)` takes \
                     only a literal"
                )
            }
            Unproven::Open { whole, param } => format!(
                "this {} literal cannot be checked when the program is compiled: `{}` is a type \
                 parameter, which stands for another type at each use, and a rule is checked at \
                 the literal's type arguments",
                shown(whole),
                shown(param)
            ),
        }
    }

    pub(crate) fn hints(&self, program: &Program) -> Vec<String> {
        let ruled = |ty: &TypeId| Ruled::new(program, *ty);
        let shown = |ty: &TypeId| program.display(*ty);
        match self {
            Unproven::Computed { whole, value, .. } => {
                let whole = ruled(whole);
                let (name, shown) = (&whole.name, whole.shown());
                if whole.is_subtype() {
                    let when = whole.some_when();
                    return vec![
                        format!("check the value with `{name}.option_from(...)`, which is `Some` {when}"),
                        whole.pattern("it"),
                    ];
                }
                vec![format!(
                    "check the value with `{name}.option_from({value})`, an `Option<{shown}>`"
                )]
            }
            Unproven::Needless {
                label, call, value, ..
            } => {
                let remove = match *call {
                    "()" => format!("|> {label}()"),
                    _ => format!("{label}{call}"),
                };
                vec![format!("remove `{remove}` and use `{value}` as it is")]
            }
            Unproven::Part { whole, .. } => {
                let whole = ruled(whole);
                let (name, shown) = (&whole.name, whole.shown());
                let checks = match whole.rule() {
                    Some(rule) => format!("which checks `{rule}`"),
                    None if whole.is_subtype() => format!("which is `Some` {}", whole.some_when()),
                    None => format!("which checks the rules of {}", whole.over()),
                };
                let mut hints = vec![format!(
                    "build {} {name} from values known only when the program runs with \
                     `{name}.option_from(...)`, an `Option<{shown}>`, {checks}",
                    article(name)
                )];
                if whole.is_subtype() && whole.shape.is_some() {
                    hints.push(whole.pattern("a value"));
                }
                hints
            }
            Unproven::MayBeEmpty { whole, holds, .. } => {
                let (whole, holds) = (ruled(whole), ruled(holds));
                vec![format!(
                    "write an element beside the spread, spread a {}, or check the value with \
                     `{}.option_from(...)`, an `Option<{}>`",
                    holds.name,
                    whole.name,
                    whole.shown()
                )]
            }
            Unproven::Field { whole, .. }
            | Unproven::Omits { whole, .. }
            | Unproven::Updates { whole } => vec![ruled(whole).build_struct()],
            Unproven::Rebuilds { whole } => vec![format!(
                "check the updated value with `{}.option_from(...)`",
                ruled(whole).name
            )],
            Unproven::Function { whole, base, .. } => {
                let name = &ruled(whole).name;
                vec![format!(
                    "to check values when the program runs, pass `{name}.option_from`, a `({}) -> \
                     Option<{name}>`",
                    shown(base)
                )]
            }
            Unproven::Record { whole, .. } => {
                let whole = ruled(whole);
                vec![format!(
                    "check the record with `{}.option_from(...)`, which is `Some` {}",
                    whole.name,
                    whole.some_when()
                )]
            }
            Unproven::Open { whole, .. } => {
                let whole = ruled(whole);
                vec![format!(
                    "build the value with `{}.option_from(...)`, an `Option<{}>`, which checks \
                     the rule when the program runs",
                    whole.name,
                    whole.shown()
                )]
            }
            Unproven::LiteralOf { .. } | Unproven::Built { .. } => Vec::new(),
        }
    }
}
