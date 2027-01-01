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
    /// The interface's function named as a value, as it is written.
    Function(Box<str>),
    /// What a type parameter is bounded by.
    Bound,
    Interpolation,
    Dbg,
    /// `<`, and what it does, or the operator's function as it is called.
    Operator {
        verb: &'static str,
        op: Box<str>,
    },
    /// `in`
    Membership,
    /// A slot of a literal of the tag.
    Slot(Box<str>),
    /// The parameter `param` of what `by` calls.
    Argument {
        param: Box<str>,
        by: Box<str>,
    },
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
        /// The interface as each of its impls for `ty` has it, where none has
        /// it as this is asked for.
        has: Vec<TypeId>,
    },
    /// As [`Lack::Bound`], of an argument of `alias`.
    Alias {
        ty: TypeId,
        param: Name,
        bound: TypeId,
        alias: DeclId,
    },
    /// As [`Lack::Bound`], of a type with an impl that asks something of an
    /// argument of `ty` which nothing says.
    Open {
        ty: TypeId,
        param: Name,
        bound: TypeId,
        asked: TypeId,
    },
    /// The type a function of `interface`, written as `by`, is called for.
    Receiver {
        ty: TypeId,
        interface: DeclId,
        by: Box<str>,
    },
    /// The type that a function written as `by` is called for, whose impls have
    /// the interface as `has` and not as `asked`.
    Arguments {
        ty: TypeId,
        asked: TypeId,
        has: Vec<TypeId>,
        by: Box<str>,
    },
    /// The type of no struct that a function of `Struct`, written as `by`, is
    /// called for.
    NoStruct { ty: TypeId, by: Box<str> },
    /// What a slot of the literal `tag` holds.
    Slot {
        ty: TypeId,
        /// The interface or the type that the tag's slots take.
        slot: TypeId,
        tag: Name,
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
        interface: TypeId,
        /// The function that makes it.
        maker: Name,
        /// What asks for it, or nothing.
        by: Box<str>,
    },
    /// A value whose type says only what it implements, which is not this.
    Unguaranteed(Box<Unguaranteed>),
    /// A call of `function`, one of `interface` that takes no `self`, which
    /// does not say whose it is.
    Unnamed { interface: DeclId, function: Name },
    /// A call of `function`, one of the impl of `interface` for the generic
    /// `owner`, which does not say what `owner` is of.
    UnnamedInstance {
        owner: DeclId,
        interface: DeclId,
        function: Name,
        takes: bool,
    },
    /// A function that needs the type an interface's value holds.
    Unknowable(Box<Unknowable>),
    /// Two values that `op` cannot compare, as `part` has no equality.
    Compared {
        op: Box<str>,
        ty: TypeId,
        part: TypeId,
    },
    /// The element or the key of `of`, a `Set` or a `Map` that is built, is or
    /// holds `part`, which has no equality, or no hash that agrees with it.
    Key {
        of: TypeId,
        key: TypeId,
        part: TypeId,
        hash: Option<OwnEquality>,
    },
}

/// What a type has that writes an `Equatable` and no `Hashable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnEquality {
    pub derives_hash: bool,
}

impl OwnEquality {
    /// It, after "has".
    pub(crate) fn has(self) -> &'static str {
        match self.derives_hash {
            true => "its own `Equatable` and only a derived `Hashable`",
            false => "its own `Equatable` and no `Hashable`",
        }
    }
}

impl Asks {
    fn clause(&self, program: &Program) -> String {
        format!("required {}", self.how(program))
    }

    /// How it asks, after "required".
    pub(crate) fn how(&self, program: &Program) -> String {
        match self {
            Asks::Call(by) => format!("by the call `{by}`"),
            Asks::Function(by) => format!("by `{by}`"),
            Asks::Bound => "by a `where` bound".to_string(),
            Asks::Interpolation => "to interpolate it".to_string(),
            Asks::Dbg => "via call site".to_string(),
            Asks::Operator { verb, op } => format!("via {verb} operator `{op}`"),
            Asks::Argument { param, by } => format!("by parameter `{param}` of `{by}`"),
            Asks::Membership => "via membership test `in`".to_string(),
            Asks::Slot(tag) => format!("by this `{tag}` slot"),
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
            Lack::Key { hash: Some(_), .. } => "key-needs-hashable",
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
            Lack::Open { .. } => vec![
                "annotate the binding this value comes from with its whole type, as in `r: \
                 Result<Int, String> = Ok(1)`, or a lambda's parameters and result, as in `f: \
                 (Int) -> Result<Int, String> = fn x -> Ok(x)`"
                    .into(),
            ],
            Lack::Unnamed {
                interface,
                function,
            } => {
                let interface = program.text(program.decls[*interface].name);
                let function = program.text(*function);
                vec![format!(
                    "call it on the implementing type (`Type.{function}(...)`), or on a type \
                     parameter bounded by {interface} (`T.{function}(...)` with `where T: \
                     {interface}`)"
                )]
            }
            Lack::UnnamedInstance {
                owner,
                interface,
                function,
                takes,
            } => {
                let count = program.type_decl(*owner).map_or(0, |x| x.params.len());
                vec![format!(
                    "call it through the interface with the instance as its type argument: \
                     `{}.{}<{}<{}>>{}`, with the type for each `_`",
                    program.text(program.decls[*interface].name),
                    program.text(*function),
                    program.text(program.decls[*owner].name),
                    vec!["_"; count].join(", "),
                    if *takes { "(...)" } else { "()" },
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
                ..
            } => {
                let shown = |bound| program.display_bound(*ty, bound);
                let ((ty, mut asked), (_, mut bound)) = (shown(*asked), shown(*bound));
                if let [of_asked, of_bound, ..] = &program.beside_impls(self)[..] {
                    (asked, bound) = (of_asked.clone(), of_bound.clone());
                }
                let param = program.text(*param);
                format!("{ty} does not implement {asked} (required by `where {param}: {bound}`)")
            }
            Lack::Alias {
                ty,
                param,
                bound,
                alias,
            } => {
                let (ty, bound) = program.display_bound(*ty, *bound);
                let (param, alias) = (program.text(*param), program.decls[*alias].name);
                format!(
                    "{ty} does not implement {bound} (required by `where {param}: {bound}` on \
                     typealias {})",
                    program.text(alias)
                )
            }
            Lack::Open {
                ty,
                param,
                bound,
                asked,
            } => format!(
                "{} needs {} (required by `where {}: {}`), and nothing names the type its `_` \
                 stands for",
                program.display(*ty),
                program.display(*asked),
                program.text(*param),
                program.display(*bound)
            ),
            Lack::Receiver { ty, interface, by } => format!(
                "{} does not implement {} (required by `{by}`)",
                program.display(*ty),
                name(interface)
            ),
            Lack::Arguments { ty, by, .. } => format!(
                "{} does not implement {} (required by `{by}`)",
                program.display(*ty),
                program.beside_impls(self)[0]
            ),
            Lack::NoStruct { ty, by } => format!(
                "{} does not implement Struct (required by {by} — only structs, named or \
                 anonymous, satisfy Struct)",
                program.display(*ty)
            ),
            Lack::Slot { ty, slot, tag } => {
                let does_not = match program.as_interface(*slot) {
                    Some(_) => "implement",
                    None => "match required type",
                };
                let (slot, ty) = program.display_both(*slot, *ty);
                format!(
                    "slot expression of type '{ty}' does not {does_not} '{slot}' (required by \
                     tag '{}')",
                    program.text(*tag)
                )
            }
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
                let (asked, maker) = (program.display(*interface), program.text(*maker));
                let of = program.types.as_named(*interface);
                let interface = of.map_or("", |x| name(&x.0));
                let by = match by.is_empty() {
                    true => String::new(),
                    false => format!(" (required by {by})"),
                };
                format!(
                    "{ty} has no impl of {asked}{by}: {ty} is a subtype of {base}, and {base}'s \
                     `{interface}.{maker}` makes {} {base} that {ty}'s rule has not checked",
                    article(&base)
                )
            }
            Lack::Unguaranteed(x) => x.message(program),
            Lack::Unnamed {
                interface,
                function,
            } => format!(
                "`{0}.{1}` has no `self` parameter, so this call does not say which implementor \
                 of {0} runs",
                name(interface),
                program.text(*function)
            ),
            Lack::UnnamedInstance {
                owner, function, ..
            } => {
                let params = program.type_decl(*owner).map(|x| &x.params[..]);
                let params = params.unwrap_or_default().iter();
                let params = params.map(|x| program.text(program.types.params[*x].name));
                let params: Vec<&str> = params.collect();
                format!(
                    "`{0}.{1}` names no instance of `{0}`, and its impl is for every `{0}<{2}>`, \
                     so this call does not say which one it runs for",
                    name(owner),
                    program.text(*function),
                    params.join(", ")
                )
            }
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
            Lack::Key {
                of,
                key,
                part,
                hash,
            } => {
                let is_set = program.is_std(*of, Item::Set);
                let (role, found) = match is_set {
                    true => ("a Set element", "elements"),
                    false => ("a Map key", "keys"),
                };
                let shown = program.display(*key);
                let holds =
                    (part != key).then(|| format!("it holds `{}`, ", program.display(*part)));
                let why = match hash {
                    Some(own) => {
                        let who = holds.map_or("it".to_string(), |x| x + "which");
                        let has = own.has();
                        format!("{who} has {has}, so equal {found} could not be found by hash")
                    }
                    None => {
                        let (what, is_iter) = program.unequal(*part);
                        let who = holds.map_or(what.to_string(), |x| format!("{x}and {what}"));
                        let fix = match is_iter {
                            true => "; collect it into a list with `Iter.to_list` first",
                            false => "",
                        };
                        format!("{who} has no equality or hashing{fix}")
                    }
                };
                format!("`{shown}` cannot be {role}: {why}")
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
