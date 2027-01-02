//! Declarations that their kind rules out: what cannot be opaque, a subtype
//! that narrows nothing, and an impl that no type may have.

use nomi_syntax::ast::{
    NodeKind, StructDef, TypeDef, TypeExpr, TypeKind as Written, TypeParam, VariantKind,
};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, TypeId};
use crate::diagnostic::{Diagnostic, Problem};
use crate::known::Item;
use crate::misfit::article;
use crate::print::spelled;
use crate::program::{DeclKind, Program};
use crate::source::Sources;

use super::{walk_at, At};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Misdeclared {
    /// `opaque type Marker`
    OpaqueMarker {
        name: Box<str>,
    },
    OpaqueSubtype {
        name: Box<str>,
    },
    /// A struct with a rule and type parameters.
    GenericRule {
        name: Box<str>,
    },
    /// A type in a body that has to stand at the top of a file.
    InBody {
        what: InBody,
        name: Box<str>,
    },
    /// A function or a `once` of the type `owner`, which a body declares.
    ItemInBody {
        owner: Box<str>,
        name: Box<str>,
    },
    /// A function or a `once` of the application `app`, named as a field is.
    HidesAppField {
        app: Box<str>,
        name: Box<str>,
    },
    EmbedsSubtype {
        name: Box<str>,
    },
    /// `embeds Shape`, of an enum, for the variant `name` of `outer`.
    EmbedsEnum {
        name: Box<str>,
        inner: Box<str>,
        outer: Box<str>,
    },
    /// An impl for the alias `name` of `target`.
    ForAlias {
        name: Box<str>,
        target: Box<str>,
        interface: Option<Box<str>>,
    },
    /// The field or the parameter `name`, whose type its default `text`
    /// does not tell.
    Untold {
        what: &'static str,
        name: Box<str>,
        text: Box<str>,
        /// What it does tell.
        ty: Option<TypeId>,
        /// Whether the default reads the type it is to give.
        depends: bool,
    },
    /// `derive FromJson` for a field with no type written.
    UnwrittenField {
        ty: Box<str>,
        field: Box<str>,
        text: Box<str>,
    },
    /// An impl of an interface that the language answers.
    BuiltIn {
        distinct: bool,
        receiver: Box<str>,
    },
    /// A subtype that takes no value away from `target`.
    Ruleless {
        name: Box<str>,
        target: Box<str>,
        /// Whether what it is over has a rule.
        ruled: bool,
        /// The name with its type parameters, and its `where`.
        head: Box<str>,
        wheres: Box<str>,
    },
    ParentTwice {
        name: Box<str>,
        parent: TypeId,
    },
    /// Parents over two types.
    ParentsApart {
        name: Box<str>,
        first: (TypeId, TypeId),
        other: (TypeId, TypeId),
    },
    /// An impl of `interface` for a subtype of `base`, which `over` is right
    /// below.
    ForSubtype {
        name: Box<str>,
        interface: Box<str>,
        base: TypeId,
        over: TypeId,
    },
    /// `impl Add<Port, Int> for Int`
    TakesSubtype {
        arg: TypeId,
        base: TypeId,
    },
    /// `option_from` where a rule supplies one.
    OwnOptionFrom {
        ty: TypeId,
    },
    /// `impl OptionFrom<Base>` of a type with a rule over it.
    SuppliedOptionFrom {
        name: Box<str>,
        base: TypeId,
    },
    /// An impl of both `Literal` and `CheckedLiteral`.
    TwoHandlers {
        name: Box<str>,
    },
    /// `Named and NonZeroInt`, where no value of the subtype's base is a
    /// `Named`.
    NoneIsBoth {
        ty: TypeId,
        base: TypeId,
        interface: TypeId,
    },
}

/// What stands in a body and may not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InBody {
    Subtype,
    Ruled,
    RuledStruct,
    OverSubtype,
}

impl Misdeclared {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Misdeclared::ItemInBody { .. } => "local-type-functions",
            _ => "",
        }
    }

    pub(crate) fn args(&self) -> Vec<String> {
        match self {
            Misdeclared::ItemInBody { owner, name } => vec![owner.to_string(), name.to_string()],
            _ => Vec::new(),
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        let of = |ty: &TypeId| {
            let ty = program.display(*ty);
            format!("{} {ty}", article(&ty))
        };
        let shown = |ty: &TypeId| program.display(*ty);
        match self {
            Misdeclared::OpaqueMarker { name } => format!(
                "cannot declare '{name}' as opaque — zero-sized distinct types have no \
                 representation to hide"
            ),
            Misdeclared::OpaqueSubtype { name } => format!(
                "a subtype cannot be opaque: `{name}`'s values are values of its parent, which \
                 every file sees; drop `opaque`, or declare a new type, `opaque type {name} \
                 ...`, and check values in its constructor"
            ),
            Misdeclared::GenericRule { name } => format!(
                "a validated struct takes no type parameters: `{name}`'s rule is checked on \
                 values of one struct; a generic subtype narrows a type, `subtype {name}<T> \
                 ...` with a `when` rule"
            ),
            Misdeclared::InBody { what, name } => {
                let what = match what {
                    InBody::Subtype => "a subtype",
                    InBody::Ruled => "a type with a rule",
                    InBody::RuledStruct => "a struct with a rule",
                    InBody::OverSubtype => {
                        return format!(
                            "a type over a subtype is declared at the top of a file: move \
                             `{name}` out of the body, so that it has `{name}.option_from`"
                        )
                    }
                };
                format!("{what} is declared at the top of a file: move `{name}` out of the body")
            }
            Misdeclared::ItemInBody { owner, name } => format!(
                "`{owner}` is declared in a function body, and a type declared in a body has no \
                 functions: declare `{owner}` at file level to give it `{name}`"
            ),
            Misdeclared::HidesAppField { app, name } => format!(
                "`{app}` is an application type, so `{app}.{name}` reads its field `{name}`; \
                 rename this member"
            ),
            Misdeclared::EmbedsSubtype { name } => format!(
                "an enum cannot embed the subtype `{name}`: its values are values of its \
                 parent; embed that type, or declare a variant over it"
            ),
            Misdeclared::EmbedsEnum { name, inner, .. } => match name == inner {
                true => {
                    format!("`{inner}` is an enum, and an enum cannot be embedded in another enum")
                }
                false => format!(
                    "`{name}` names the enum `{inner}`, and an enum cannot be embedded in \
                     another enum"
                ),
            },
            Misdeclared::ForAlias {
                name,
                target,
                interface,
            } => match interface {
                Some(x) => {
                    format!("`{name}` is a typealias for `{target}`; write `impl {x} for {target}`")
                }
                None => format!(
                    "`{name}` is a typealias for `{target}`; write these functions in the body \
                     of `{target}`'s declaration"
                ),
            },
            Misdeclared::Untold {
                what,
                text,
                depends,
                ..
            } => {
                let on = match depends {
                    true => ": it depends on a type that comes from this default",
                    false => "",
                };
                format!("can't tell this {what}'s type from `{text}`{on}")
            }
            Misdeclared::UnwrittenField { ty, field, .. } => {
                format!("`derive FromJson for {ty}` needs field '{field}' to have a written type")
            }
            Misdeclared::BuiltIn {
                distinct: false,
                receiver,
            } => format!(
                "`Struct` is a built-in structural marker and cannot be implemented; every \
                 struct satisfies it automatically — remove this `impl Struct for {receiver}`"
            ),
            Misdeclared::BuiltIn { receiver, .. } => format!(
                "`Distinct` is a built-in marker and cannot be implemented; every distinct type \
                 satisfies `Distinct<T>` for the type it wraps — remove this `impl Distinct for \
                 {receiver}`"
            ),
            Misdeclared::Ruleless {
                name,
                target,
                ruled,
                ..
            } => match ruled {
                true => format!(
                    "a subtype of one parent with no rule of its own has the same values as \
                     {target}: `{name}` adds no `when`"
                ),
                false => format!(
                    "a subtype with no rule has the same values as {target}: `{name}` adds no \
                     `when`, and nothing it narrows has one"
                ),
            },
            Misdeclared::ParentTwice { name, parent } => {
                format!("`{name}` names the parent {} twice", shown(parent))
            }
            Misdeclared::ParentsApart { name, first, other } => format!(
                "the parents of {name} narrow different types: {} is {} and {} is {}",
                shown(&first.0),
                of(&first.1),
                shown(&other.0),
                of(&other.1)
            ),
            Misdeclared::ForSubtype { name, base, .. } => format!(
                "a subtype implements no interface of its own: `{name}` is {} at run time and \
                 has {}'s impls",
                of(base),
                shown(base)
            ),
            Misdeclared::TakesSubtype { arg, base } => {
                let arg = shown(arg);
                format!(
                    "an impl's interface cannot take the subtype `{arg}` as an argument: \
                     `{arg}` is {} at run time, so the impl is {}'s",
                    of(base),
                    shown(base)
                )
            }
            Misdeclared::OwnOptionFrom { ty } => {
                let ty = shown(ty);
                format!("`{ty}.option_from` is generated for `{ty}`; name this function otherwise")
            }
            Misdeclared::SuppliedOptionFrom { name, base } => {
                let base = shown(base);
                format!(
                    "`OptionFrom<{base}>` for {name} is supplied by its rule and cannot be \
                     implemented; every `type` with a rule over {base} satisfies \
                     `OptionFrom<{base}>` automatically — remove this `impl OptionFrom<{base}> \
                     for {name}`"
                )
            }
            Misdeclared::TwoHandlers { name } => format!(
                "type `{name}` implements both `Literal` and `CheckedLiteral`; a typed literal \
                 has one handler"
            ),
            Misdeclared::NoneIsBoth {
                ty,
                base,
                interface,
            } => {
                let (ty, interface) = (shown(ty), shown(interface));
                format!(
                    "no value is both {ty} and {interface}: {ty} is {}, and {} does not \
                     implement {interface}",
                    of(base),
                    shown(base)
                )
            }
        }
    }

    pub(crate) fn hints(&self, program: &Program) -> Vec<String> {
        let shown = |ty: &TypeId| program.display(*ty);
        let hint = match self {
            Misdeclared::Untold {
                name,
                text,
                depends: true,
                ..
            } => format!("write its type: `{name}: T = {text}`"),
            Misdeclared::Untold { name, text, ty, .. } => {
                let shown = ty.map_or("T".into(), |x| program.display(x));
                let which = match ty {
                    None => ", with its type for `T`",
                    Some(_) => ", with the type for each `_`",
                };
                format!("write `{name}: {shown} = {text}`{which}")
            }
            Misdeclared::UnwrittenField { field, text, .. } => {
                let field = field.rsplit('.').next().unwrap_or_default();
                format!("write its type: `{field}: T = {text}`")
            }
            Misdeclared::EmbedsEnum { name, inner, outer } => format!(
                "to hold a `{inner}` in `{outer}`, declare a variant whose payload is the enum: \
                 `{name} {name}`"
            ),
            Misdeclared::Ruleless {
                name: _,
                target,
                head,
                wheres,
                ..
            } => format!(
                "name it with `typealias {head} {target}{wheres}`, declare a new type with \
                 `type {head} {target} end`, or give the subtype a rule with `when`"
            ),
            Misdeclared::ParentsApart { .. } => "a subtype's value is one value at run time, its \
                                                 parents' base, so every parent narrows the \
                                                 same type"
                .to_string(),
            Misdeclared::ForSubtype {
                name,
                interface,
                over,
                ..
            } => format!(
                "to give `{name}` behavior of its own, write functions in the body of its \
                 declaration; for a type with its own `{interface}`, declare a distinct type, \
                 `type {name} {} end`, which takes a `when` rule too",
                shown(over)
            ),
            Misdeclared::TakesSubtype { arg, base } => {
                let base = shown(base);
                format!(
                    "a {} passes wherever {} {base} is expected, so the impl at {base} serves \
                     it already",
                    shown(arg),
                    article(&base)
                )
            }
            Misdeclared::TwoHandlers { .. } => "keep `CheckedLiteral`, whose literal is checked \
                                                when the program is checked, and parse text the \
                                                program reads at run time with the type's own \
                                                function"
                .to_string(),
            _ => return Vec::new(),
        };
        vec![hint]
    }
}

/// `<T, U>`, or nothing.
fn params(written: &[TypeParam]) -> String {
    let names: Vec<&str> = written.iter().map(|x| &*x.name).collect();
    match names.is_empty() {
        true => String::new(),
        false => format!("<{}>", names.join(", ")),
    }
}

impl Misdeclared {
    /// What is said of `x`, a subtype without a rule, when it narrows
    /// nothing. `ruled` is whether something it is over has a rule.
    pub(crate) fn ruleless(x: &TypeDef, ruled: bool) -> Option<Misdeclared> {
        if x.rule.is_some() || ruled && !x.more_parents.is_empty() {
            return None;
        }
        let parents = x.inner_type_expr.iter().map(|x| &**x);
        let parents: Vec<String> = parents.chain(&x.more_parents).map(spelled).collect();
        let wheres = x.where_clauses.iter().map(|x| {
            let bounds: Vec<String> = x.bounds.iter().map(spelled).collect();
            format!("{}: {}", x.name, bounds.join(" and "))
        });
        let wheres: Vec<String> = wheres.collect();
        let wheres = match wheres.is_empty() {
            true => String::new(),
            false => format!(" where {}", wheres.join(", ")),
        };
        Some(Misdeclared::Ruleless {
            name: x.name.clone(),
            target: parents.join(" and ").into(),
            ruled,
            head: format!("{}{}", x.name, params(&x.type_params)).into(),
            wheres: wheres.into(),
        })
    }
}

/// Reports what the text of each declaration of `file` rules out.
pub(crate) fn decls(sources: &Sources, program: &mut Program, file: FileId) {
    let mut out: Vec<(Pos, Misdeclared)> = Vec::new();
    let tree = &sources[file].tree;
    let mut subtypes = Vec::new();
    for node in tree {
        if let NodeKind::TypeDef(x) = &node.kind {
            if x.opaque && x.inner_type_expr.is_none() {
                let name = x.name.clone();
                out.push((node.head.pos, Misdeclared::OpaqueMarker { name }));
            }
        }
    }
    for node in tree {
        match &node.kind {
            NodeKind::TypeDef(x) if x.subtype => {
                subtypes.push(&*x.name);
                if x.opaque {
                    let name = x.name.clone();
                    out.push((node.head.pos, Misdeclared::OpaqueSubtype { name }));
                }
            }
            NodeKind::StructDef(x) if x.rule.is_some() => {
                if let Some(first) = x.type_params.first() {
                    let name = x.name.clone();
                    out.push((first.pos, Misdeclared::GenericRule { name }));
                }
            }
            _ => {}
        }
    }
    for node in tree {
        match &node.kind {
            NodeKind::EnumDef(x) => {
                for variant in &x.variants {
                    let of = variant.kind.embedded_type_expr.as_deref();
                    let of = of.filter(|_| variant.kind.kind == VariantKind::Embedded);
                    let name = of.and_then(base_name);
                    if let Some(name) = name.filter(|x| subtypes.contains(x)) {
                        let name = name.into();
                        out.push((variant.head.pos, Misdeclared::EmbedsSubtype { name }));
                    }
                }
            }
            NodeKind::FuncDef(_) | NodeKind::TestDecl(_) | NodeKind::ImplBlock(_) => {
                walk_at(At::node(node), &mut |at| {
                    out.extend(in_body(at));
                    true
                });
            }
            _ => {}
        }
    }
    let diagnostics = out
        .into_iter()
        .map(|(pos, what)| Diagnostic::new(file, pos, Problem::Misdeclared(Box::new(what))));
    program.diagnostics.extend(diagnostics);
}

/// The name of a type without what qualifies it and its arguments.
pub(crate) fn base_name(ty: &TypeExpr) -> Option<&str> {
    match &ty.kind {
        Written::SimpleType(x) => Some(&x.name),
        Written::GenericType(x) => Some(&x.name),
        Written::QualifiedType(x) => base_name(&x.member),
        _ => None,
    }
}

fn in_body(at: At<'_>) -> Option<(Pos, Misdeclared)> {
    let (pos, what, name) = if let Some(x) = at.cast::<TypeDef>() {
        match (x.subtype, &x.rule) {
            (true, _) => (at.pos(), InBody::Subtype, &x.name),
            (_, Some(_)) => (x.rule_pos, InBody::Ruled, &x.name),
            _ => return None,
        }
    } else {
        let x = at.cast::<StructDef>().filter(|x| x.rule.is_some())?;
        (x.rule_pos, InBody::RuledStruct, &x.name)
    };
    let name = name.clone();
    Some((pos, Misdeclared::InBody { what, name }))
}

/// What is said of an impl of `interface` for `receiver`, where it is for an
/// alias, which no impl is. `resolved` is what the name stands for.
pub(crate) fn for_alias(
    sources: &Sources,
    program: &Program,
    receiver: &TypeExpr,
    interface: Option<&TypeExpr>,
    resolved: DeclId,
) -> Option<Misdeclared> {
    let of = &program.decls[resolved];
    if of.kind != DeclKind::Alias
        || !matches!(
            receiver.kind,
            Written::SimpleType(_) | Written::GenericType(_)
        )
    {
        return None;
    }
    Some(Misdeclared::ForAlias {
        name: base_name(receiver)?.into(),
        target: alias_target(sources, program, resolved)?.into(),
        interface: interface.map(|x| spelled(x).into()),
    })
}

/// What the alias `decl` is written as another name of.
pub(crate) fn alias_target(sources: &Sources, program: &Program, decl: DeclId) -> Option<String> {
    let of = &program.decls[decl];
    let mut nodes = sources[of.file].tree.iter();
    let node = nodes.find(|x| Some(x.head.id) == of.node)?;
    let NodeKind::TypeAlias(x) = &node.kind else {
        return None;
    };
    Some(match &x.target_type_expr {
        Some(target) => spelled(target),
        None => {
            let bounds: Vec<String> = x.bounds.iter().map(spelled).collect();
            bounds.join(" and ")
        }
    })
}

/// What is said of an impl of `interface`, one that no impl is written of.
pub(crate) fn built_in(
    program: &Program,
    receiver: &TypeExpr,
    interface: DeclId,
) -> Option<Misdeclared> {
    let distinct = match program.known.item(interface)? {
        Item::Struct => false,
        Item::DistinctInterface => true,
        _ => return None,
    };
    let receiver = base_name(receiver)?.into();
    Some(Misdeclared::BuiltIn { distinct, receiver })
}
