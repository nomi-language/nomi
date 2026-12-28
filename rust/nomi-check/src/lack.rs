//! What is said of a type that does not implement what is asked of it.

use crate::arena::{DeclId, ImplId, TypeId};
use crate::known::Item;
use crate::misfit::article;
use crate::names::Name;
use crate::program::Program;
use crate::types::TypeKind;
use crate::unguaranteed::{Unguaranteed, Unknowable};

/// What asks for an interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asks {
    /// A call of the interface's function, as it is written.
    Call(Box<str>),
    /// What a type parameter is bounded by.
    Bound,
    Interpolation,
    /// `<`, and what it does, or the operator's function as it is called.
    Operator {
        verb: &'static str,
        op: Box<str>,
    },
    /// `in`
    Membership,
    Derive {
        interface: Name,
        ty: Name,
        part: Box<str>,
    },
}

/// The impl of another interface whose bound asks for the one that is
/// lacking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Within {
    pub by: ImplId,
    /// Its type parameter, and what that is to be.
    pub param: Name,
    pub bound: TypeId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lack {
    /// No impl of `interface` for `ty`, a declared type or one whose parts
    /// have none.
    Impl {
        interface: DeclId,
        ty: TypeId,
        asks: Asks,
        within: Option<Within>,
    },
    /// The type that `param` is, with what a bound asks of it.
    Bound {
        ty: TypeId,
        param: Name,
        /// The interface as the bound writes it, and about `ty`.
        bound: TypeId,
        asked: TypeId,
    },
    /// The type a function of `interface`, written as `by`, is called for.
    Receiver {
        ty: TypeId,
        interface: DeclId,
        by: Box<str>,
    },
    /// What an `in` looks in.
    Collection { ty: TypeId, interface: DeclId },
    /// A function where `Display` is asked for.
    Function { ty: TypeId, asks: Option<Asks> },
    /// A record or a function where `Comparable` is asked for.
    Order { ty: TypeId, asks: Option<Asks> },
    /// A subtype whose base's impl makes a value of the base.
    MakesBase {
        ty: TypeId,
        base: TypeId,
        interface: DeclId,
        /// The function that makes it.
        maker: Name,
        by: Box<str>,
    },
    /// A value whose type says only what it implements, which is not this.
    Unguaranteed(Box<Unguaranteed>),
    /// A function that needs the type an interface's value holds.
    Unknowable(Box<Unknowable>),
    /// Two values that `op` cannot compare, as `part` has no equality.
    Compared {
        op: Box<str>,
        ty: TypeId,
        part: TypeId,
    },
}

impl Asks {
    fn clause(&self, program: &Program) -> String {
        format!("required {}", self.how(program))
    }

    /// How it asks, after "required".
    pub(crate) fn how(&self, program: &Program) -> String {
        match self {
            Asks::Call(by) => format!("by the call `{by}`"),
            Asks::Bound => "by a `where` bound".to_string(),
            Asks::Interpolation => "to interpolate it".to_string(),
            Asks::Operator { verb, op } => format!("via {verb} operator `{op}`"),
            Asks::Membership => "via membership test `in`".to_string(),
            Asks::Derive {
                interface,
                ty,
                part,
            } => format!(
                "via `derive {} for {}`, field `{part}`",
                program.text(*interface),
                program.text(*ty)
            ),
        }
    }
}

impl Lack {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Lack::Bound { .. } => "unmet-bound",
            Lack::MakesBase { .. } => "inherited-impl-makes-base",
            Lack::Unknowable(_) => "interface-value-self",
            _ => "",
        }
    }

    pub(crate) fn hints(&self, program: &Program) -> Vec<String> {
        match self {
            Lack::Impl {
                within: Some(x), ..
            } => {
                let of = &program.impls[x.by];
                let receiver = program.head(x.by).map(|x| program.display(x.receiver));
                let interface = of.interface.map(|x| program.text(program.decls[x].name));
                vec![format!(
                    "`{}`'s `{}` impl requires `{}: {}`",
                    receiver.unwrap_or_default(),
                    interface.unwrap_or_default(),
                    program.text(x.param),
                    program.display(x.bound)
                )]
            }
            Lack::Unguaranteed(x) => vec![x.help.to_string()],
            Lack::Unknowable(x) => vec![x.help.to_string()],
            _ => Vec::new(),
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let name = |x: &DeclId| program.text(program.decls[*x].name);
        let because = |asks: &Option<Asks>| {
            let asks = asks.as_ref();
            asks.map_or(String::new(), |x| format!(" ({})", x.clause(program)))
        };
        match self {
            Lack::Impl {
                interface,
                ty,
                asks,
                ..
            } => {
                let kind = match program.types.kind(*ty) {
                    TypeKind::Record(_) => "anonymous struct",
                    TypeKind::Tuple(_) => "tuple",
                    _ => "",
                };
                let (ty, interface) = program.display_lacking(*ty, *interface);
                let text = format!(
                    "no impl of `{interface}` for `{ty}` ({})",
                    asks.clause(program)
                );
                match asks {
                    Asks::Operator { .. } if !kind.is_empty() => {
                        format!("{text}; {kind} types cannot implement `{interface}`")
                    }
                    _ => text,
                }
            }
            Lack::Bound {
                ty,
                param,
                bound,
                asked,
            } => {
                let shown = |bound| program.display_bound(*ty, bound);
                let ((ty, asked), (_, bound)) = (shown(*asked), shown(*bound));
                let param = program.text(*param);
                format!("{ty} does not implement {asked} (required by `where {param}: {bound}`)")
            }
            Lack::Receiver { ty, interface, by } => format!(
                "{} does not implement {} (required by `{by}`)",
                program.display(*ty),
                name(interface)
            ),
            Lack::Collection { ty, interface } => format!(
                "the collection `in` looks in: {} does not implement {}",
                program.display(*ty),
                name(interface)
            ),
            Lack::Function { ty, asks } => format!(
                "no impl of `Display` for `{}`; a function value has no `Display`{}",
                program.display(*ty),
                because(asks)
            ),
            Lack::Order { ty, asks } => {
                let kind = match program.types.kind(*ty) {
                    TypeKind::Func(_) => "function",
                    _ => "anonymous struct",
                };
                format!(
                    "no impl of `Comparable` for `{}`{}; {kind} types cannot implement \
                     `Comparable`",
                    program.display(*ty),
                    because(asks)
                )
            }
            Lack::MakesBase {
                ty,
                base,
                interface,
                maker,
                by,
            } => {
                let (ty, base) = (program.display(*ty), program.display(*base));
                let (interface, maker) = (name(interface), program.text(*maker));
                format!(
                    "{ty} has no impl of {interface} (required by {by}): {ty} is a subtype of \
                     {base}, and {base}'s `{interface}.{maker}` makes {} {base} that {ty}'s \
                     rule has not checked",
                    article(&base)
                )
            }
            Lack::Unguaranteed(x) => x.message(program),
            Lack::Unknowable(x) => x.message(program),
            Lack::Compared { op, ty, part } => {
                let (what, is_iter) = program.unequal(*part);
                let holds = match part == ty {
                    true => String::new(),
                    false => format!("it holds `{}`, and ", program.display(*part)),
                };
                let fix = match is_iter {
                    true => "; collect it into a list with `Iter.to_list` to compare its elements",
                    false => "",
                };
                format!(
                    "`{op}` cannot compare `{}`: {holds}{what} has no equality{fix}",
                    program.display(*ty)
                )
            }
        }
    }
}

impl Program {
    /// What `part`, which has no equality, is, and whether that is an Iter.
    pub(crate) fn unequal(&self, part: TypeId) -> (&'static str, bool) {
        match self.types.kind(part) {
            TypeKind::Func(_) => ("a function value", false),
            TypeKind::Named(x, _) if self.known.is(*x, Item::Iter) => ("an Iter", true),
            _ => ("a handle to running state", false),
        }
    }
}
