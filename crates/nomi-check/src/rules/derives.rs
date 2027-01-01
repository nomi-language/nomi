//! The derives that nothing can write: of a type another file declares, of an
//! interface that no shape gives, and with options it does not take.
//!
//! A program with one has no other error said of it, since what the derive
//! would write is missing everywhere it is used.

use nomi_syntax::ast::{ImplConformance, Node, NodeKind, StructLit, TypeExpr, VariantKind};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId};
use crate::declare::Declaring;
use crate::diagnostic::Problem;
use crate::known::Item;
use crate::print::spelled;
use crate::program::{Meaning, Means, Program, Shape, Target};
use crate::scope::{derivable, head_name};
use crate::table::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Underivable {
    /// A type that the file does not declare: as written, and its name.
    Elsewhere {
        written: Box<str>,
        name: Box<str>,
    },
    /// A typealias, of `target`, with the interfaces as written.
    Alias {
        name: Box<str>,
        target: Box<str>,
        interfaces: Box<str>,
    },
    Twice {
        interface: Box<str>,
        ty: Box<str>,
    },
    /// An interface that no derive writes, and those that one does.
    NotDerived {
        interface: Box<str>,
        ty: Box<str>,
        derived: Box<str>,
    },
    /// `Variants` of a type that is no enum, and what it is.
    NoEnum {
        ty: Box<str>,
        is: &'static str,
    },
    /// `Variants` of an enum with type parameters.
    Generic {
        ty: Box<str>,
    },
    /// `Variants` of an enum whose `variant` holds something.
    HoldsData {
        ty: Box<str>,
        variant: Box<str>,
    },
    /// `FromJson` of a `type` with a rule.
    Ruled {
        ty: Box<str>,
        rule: Box<str>,
    },
    Options {
        interface: Box<str>,
        bad: BadOptions,
    },
}

/// What is wrong with the options of a derive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadOptions {
    /// The interface takes none.
    None,
    NoLiteral,
    /// A literal of another type.
    OfAnother(Box<str>),
    Twice(Box<str>),
    NoCase,
    Unknown(Box<str>),
}

impl Underivable {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Underivable::Elsewhere { .. } => "derive-outside-types-file",
            _ => "",
        }
    }

    pub(crate) fn args(&self) -> Vec<String> {
        match self {
            Underivable::Elsewhere { name, .. } => vec![name.to_string()],
            _ => Vec::new(),
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Underivable::Elsewhere { written, name } => format!(
                "`derive ... for {written}` must be written in the file that declares `{name}`"
            ),
            Underivable::Alias {
                name,
                target,
                interfaces,
            } => format!(
                "`{name}` is a typealias for `{target}`; write `derive {interfaces} for {target}`"
            ),
            Underivable::Twice { interface, ty } => {
                format!("duplicate `derive {interface} for {ty}` declaration")
            }
            Underivable::NotDerived {
                interface,
                ty,
                derived,
            } => format!(
                "`derive {interface} for {ty}`: `{interface}` is not an interface derive can \
                 write; derive writes {derived}"
            ),
            Underivable::NoEnum { ty, is } => format!(
                "`derive Variants for {ty}`: `Variants` lists an enum's variants, and `{ty}` is \
                 {is}, not an enum; write `impl Variants for {ty}` to list its values by hand"
            ),
            Underivable::Generic { ty } => format!(
                "`derive Variants for {ty}`: `{ty}` has type parameters, and `Variants` lists \
                 the variants of an enum without them"
            ),
            Underivable::HoldsData { ty, variant } => format!(
                "`derive Variants for {ty}`: variant `{ty}.{variant}` carries data, and \
                 `Variants` lists only variants that carry none; remove its data, or write \
                 `impl Variants for {ty}` by hand"
            ),
            Underivable::Ruled { ty, rule } => format!(
                "`derive FromJson for {ty}`: `{ty}` is a validated type, and a value read from \
                 JSON may not satisfy its rule `{rule}`; write `impl FromJson for {ty}` by hand, \
                 and build the value with `{ty}.option_from(...)`"
            ),
            Underivable::Options { interface, bad } => match bad {
                BadOptions::None => format!("`derive {interface}` does not accept options"),
                BadOptions::NoLiteral => {
                    format!("`derive {interface}` options must be `{interface}.Options{{...}}`")
                }
                BadOptions::OfAnother(got) => format!(
                    "`derive {interface}` options must use `{interface}.Options`, got `{got}`"
                ),
                BadOptions::Twice(name) => format!("duplicate derive option `{name}`"),
                BadOptions::NoCase => "`rename_all` must be a `Json.Case` variant such as \
                                       `Json.Case.Camel`"
                    .to_string(),
                BadOptions::Unknown(name) => {
                    format!("unknown derive option `{name}` for `{interface}.Options`")
                }
            },
        }
    }
}

/// The name of the type that `node` declares.
fn type_name(node: &Node) -> Option<&str> {
    Some(match &node.kind {
        NodeKind::StructDef(x) => &x.name,
        NodeKind::EnumDef(x) => &x.name,
        NodeKind::TypeDef(x) => &x.name,
        NodeKind::ExternType(x) => &x.name,
        NodeKind::TypeAlias(x) => &x.name,
        _ => return None,
    })
}

/// Reports the derives of every file that nothing can write.
pub(crate) fn derives(declared: &mut Declaring<'_>) {
    let sources = declared.sources;
    for file in declared.program.new_files(sources) {
        let tree = &sources[file].tree;
        let mut types: HashMap<&str, &Node> = HashMap::default();
        for node in tree {
            types.extend(
                type_name(node)
                    .filter(|x| !types.contains_key(x))
                    .map(|x| (x, node)),
            );
        }
        // An input of a session may derive for a type of an earlier one.
        let program = &declared.program;
        let names = program.module_scope(file).names.values();
        for found in names.filter(|x| x.imported) {
            let of = found.target.decl().map(|x| &program.decls[x]);
            let of = of.filter(|x| x.kind.is_type() && sources.are_one(x.file, file));
            let node = of.and_then(|x| {
                let mut tree = sources[x.file].tree.iter();
                tree.find(|y| Some(y.head.id) == x.node)
            });
            if let Some((name, node)) = node.and_then(|x| Some((type_name(x)?, x))) {
                types.entry(name).or_insert(node);
            }
        }
        let mut seen = HashSet::default();
        for node in tree {
            let NodeKind::ImplConformance(x) = &node.kind else {
                continue;
            };
            let mut found = Vec::new();
            of_one(
                declared,
                file,
                (node.head.pos, x),
                &types,
                &mut seen,
                &mut found,
            );
            for (pos, what) in found {
                declared.report(file, pos, 0, Problem::Underivable(Box::new(what)));
            }
            name_options(declared, file, x);
        }
    }
}

fn of_one(
    declared: &Declaring<'_>,
    file: FileId,
    (at, x): (Pos, &ImplConformance),
    types: &HashMap<&str, &Node>,
    seen: &mut HashSet<(String, String)>,
    out: &mut Vec<(Pos, Underivable)>,
) {
    let Some(receiver) = x.receiver.as_deref() else {
        return;
    };
    let Some((_, ty)) = head_name(receiver) else {
        return;
    };
    let name: Box<str> = ty.as_str().into();
    let node = types.get(&*ty);
    let Some(node) = node else {
        let written = spelled(receiver).into();
        return out.push((at, Underivable::Elsewhere { written, name }));
    };
    if let NodeKind::TypeAlias(of) = &node.kind {
        let list = |items: &[TypeExpr], between: &str| -> Box<str> {
            let items: Vec<String> = items.iter().map(spelled).collect();
            items.join(between).into()
        };
        let target = match of.target_type_expr.as_deref() {
            Some(target) => spelled(target).into(),
            None => list(&of.bounds, " and "),
        };
        let interfaces = list(&x.interfaces, ", ");
        let what = Underivable::Alias {
            name,
            target,
            interfaces,
        };
        return out.push((at, what));
    }
    for written in &x.interfaces {
        let Some((_, interface)) = head_name(written) else {
            continue;
        };
        let pos = written.head.pos;
        if !seen.insert((ty.clone(), interface.clone())) {
            let (interface, ty) = (interface.into(), name.clone());
            out.push((pos, Underivable::Twice { interface, ty }));
            continue;
        }
        let Some(item) = derivable(&interface) else {
            let names: Vec<&str> = crate::scope::derivables().collect();
            let what = Underivable::NotDerived {
                interface: spelled(written).into(),
                ty: name.clone(),
                derived: names.join(", ").into(),
            };
            out.push((pos, what));
            continue;
        };
        let bad = options(&declared.program, written, item, x);
        if !bad.is_empty() {
            let interface: Box<str> = spelled(written).into();
            out.extend(bad.into_iter().map(|(pos, bad)| {
                let interface = interface.clone();
                let pos = pos.unwrap_or(at);
                (pos, Underivable::Options { interface, bad })
            }));
            continue;
        }
        let shape = shape(declared, file, node, item, name.clone());
        out.extend(shape.map(|x| (pos, x)));
    }
}

/// Why the shape of the type `node` declares gives no `item`.
fn shape(
    declared: &Declaring<'_>,
    file: FileId,
    node: &Node,
    item: Item,
    ty: Box<str>,
) -> Option<Underivable> {
    match (item, &node.kind) {
        (Item::FromJson, NodeKind::TypeDef(x)) if !x.subtype && x.inner_type_expr.is_some() => {
            let rule = x.rule.as_deref()?;
            let rule = declared.sources[file].written(rule).into();
            Some(Underivable::Ruled { ty, rule })
        }
        (Item::Variants, NodeKind::EnumDef(x)) => {
            if !x.type_params.is_empty() {
                return Some(Underivable::Generic { ty });
            }
            let mut variants = x.variants.iter();
            let holds = variants.find(|x| x.kind.kind != VariantKind::Bare)?;
            let variant = (&*holds.kind.name).into();
            Some(Underivable::HoldsData { ty, variant })
        }
        (Item::Variants, kind) => {
            let is = match kind {
                NodeKind::StructDef(_) => "a struct",
                NodeKind::TypeDef(x) if x.inner_type_expr.is_none() => "a type with no data",
                NodeKind::TypeDef(_) => "a distinct type",
                _ => "a host type",
            };
            Some(Underivable::NoEnum { ty, is })
        }
        _ => None,
    }
}

/// What is wrong with the options of `x` for the interface `written`, and
/// where when it is a field's.
fn options(
    program: &Program,
    written: &TypeExpr,
    item: Item,
    x: &ImplConformance,
) -> Vec<(Option<Pos>, BadOptions)> {
    let Some(options) = x.options.as_deref() else {
        return Vec::new();
    };
    if !matches!(item, Item::ToJson | Item::FromJson) {
        return vec![(None, BadOptions::None)];
    }
    let literal = match &options.kind {
        NodeKind::StructLit(x) => Some((x, x.type_name.as_deref())),
        _ => None,
    };
    let Some((literal, Some(ty))) = literal else {
        return vec![(None, BadOptions::NoLiteral)];
    };
    if spelled(ty) != format!("{}.Options", spelled(written)) {
        return vec![(None, BadOptions::OfAnother(spelled(ty).into()))];
    }
    let mut seen = HashSet::default();
    let mut out = Vec::new();
    for field in &literal.fields {
        let name: Box<str> = (&*field.name).into();
        let bad = if !seen.insert(name.clone()) {
            BadOptions::Twice(name)
        } else if &*name != "rename_all" {
            BadOptions::Unknown(name)
        } else if case(program, literal).is_none() {
            BadOptions::NoCase
        } else {
            continue;
        };
        out.push((Some(field.pos), bad));
    }
    out
}

/// Notes what the names in the options of `x` stand for:
/// `ToJson.Options{rename_all: Json.Case.Camel}`.
fn name_options(declared: &mut Declaring<'_>, file: FileId, x: &ImplConformance) {
    let options = x.options.as_deref().map(|x| &x.kind);
    let Some(NodeKind::StructLit(literal)) = options else {
        return;
    };
    let program = &declared.program;
    let named = || {
        let ty = literal.type_name.as_deref()?;
        let name = program.names.find(&head_name(ty)?.1)?;
        let interface = program.known.get(Item::ToJson)?;
        let home = program.files[program.decls[interface].file].scope;
        match program.scopes[home].names.get(&name)?.target {
            Target::Decl(of) => Some((ty.head.pos, of)),
            _ => None,
        }
    };
    let Some((pos, of)) = named() else {
        return;
    };
    let mut found = vec![(pos, of)];
    let field = literal.fields.iter().find(|x| &*x.name == "rename_all");
    let label = field.and_then(|field| {
        let Shape::Struct { fields, .. } = &program.type_decl(of)?.shape else {
            return None;
        };
        let name = program.names.find(&field.name)?;
        let to = fields.iter().find(|x| x.name == name)?;
        let file = program.decls[of].file;
        let means = Means::Field {
            file,
            name,
            pos: to.pos,
        };
        Some((field.pos, means, to.ty))
    });
    let variant = case(program, literal);
    if let (Some(field), Some(variant)) = (field, variant) {
        let owners = [Item::Json, Item::JsonCase].map(|x| program.known.get(x));
        let mut places = Vec::new();
        places_of(&field.value, &mut places);
        let all = owners.into_iter().chain([Some(variant)]).rev();
        let pairs = places.into_iter().rev().zip(all);
        found.extend(pairs.filter_map(|(pos, x)| Some((pos, x?))));
    }
    for (pos, of) in found {
        declared.used(file, pos, Means::Decl(of));
    }
    if let Some((pos, means, ty)) = label {
        declared.used_as(file, pos, means, Some(ty));
    }
}

/// Where each name of `Json.Case.Camel` is.
fn places_of(node: &Node, out: &mut Vec<Pos>) {
    if let NodeKind::FieldAccess(x) = &node.kind {
        places_of(&x.object, out);
        out.push(x.field.head.pos);
    } else {
        out.push(node.head.pos);
    }
}

/// The variant of `Json.Case` that a derive's options rename fields by.
pub(crate) fn case(program: &Program, options: &StructLit) -> Option<DeclId> {
    let mut fields = options.fields.iter();
    let value = fields.find(|x| &*x.name == "rename_all")?;
    let mut path = Vec::new();
    path_of(&value.value, &mut path)?;
    let (name, owner) = path.split_last()?;
    let whole = owner.is_empty() || owner.ends_with(&["Json".into(), "Case".into()]);
    let cases = program.known.get(Item::JsonCase).filter(|_| whole)?;
    let Meaning::Type(of) = program.meaning(cases) else {
        return None;
    };
    let Shape::Enum { variants } = &of.shape else {
        return None;
    };
    let named = |x: &&DeclId| program.text(program.decls[**x].name) == name;
    variants.iter().find(named).copied()
}

/// The names of `Json.Case.Camel`.
fn path_of(node: &Node, out: &mut Vec<String>) -> Option<()> {
    match &node.kind {
        NodeKind::TypeIdent(x) => out.extend(x.name.split('.').map(str::to_string)),
        NodeKind::Ident(x) => out.extend(x.name.split('.').map(str::to_string)),
        NodeKind::FieldAccess(x) => {
            path_of(&x.object, out)?;
            out.push(x.field.kind.name.to_string());
        }
        _ => return None,
    }
    Some(())
}
