//! What the checker reports.
//!
//! A [`Problem`] holds what is wrong as values: names, types, declarations.
//! Its code, its arguments and its text are worked out here and nowhere else,
//! so a stage never formats a message and no code recognizes one by its text.

use nomi_syntax::token::Pos;

use crate::arena::{FileId, TypeId};
use crate::names::Name;
use crate::program::{DeclKind, Program};

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub file: FileId,
    pub pos: Pos,
    /// One past the last byte, or unknown when only the start is.
    pub end: Pos,
    pub problem: Problem,
}

#[derive(Clone, Debug)]
pub enum Problem {
    /// A declaration whose name the scope already holds.
    AlreadyDefined {
        name: Name,
        prior: &'static str,
    },
    /// A type with the name of one every file starts with.
    ReservedName {
        name: Name,
        kind: DeclKind,
    },
    /// An import whose module's name a declaration already took.
    ImportNameTaken {
        name: Name,
        prior: &'static str,
        line: u32,
        path: Box<str>,
    },
    /// Two imports of modules under one name.
    ModuleImportedTwice {
        name: Name,
        line: u32,
        first: Box<str>,
    },
    /// Two imports of declarations under one name.
    NameImportedTwice {
        name: Name,
        line: u32,
    },
    NoSuchModule {
        path: Box<str>,
        missing: Missing,
    },
    NoExportedName {
        module: Box<str>,
        name: Box<str>,
    },
    /// `import file.Variant`, without the enum.
    VariantImportedDirectly {
        module: Box<str>,
        variant: Name,
        owner: Option<Name>,
    },
    /// `Owner.Member` declared twice.
    DuplicateMember {
        owner: Name,
        member: Name,
        line: u32,
    },
    UndefinedInterface {
        name: Box<str>,
    },
    NotAnInterface {
        name: Name,
    },
    UnknownType {
        name: Box<str>,
    },
    TypeArgCount {
        name: Box<str>,
        required: usize,
        most: usize,
        got: usize,
    },
    AliasNeedsArgs {
        name: Name,
        params: Vec<Name>,
    },
    PartialOfNoStruct {
        ty: TypeId,
    },
    SelfOutsideInterface,
    DuplicateRecordField {
        name: Name,
    },
    RecordFieldCase {
        name: Name,
    },
    NotJoinable {
        ty: TypeId,
    },
    /// `A and B` of subtypes of two types.
    IntersectionOfTwoBases {
        ty: TypeId,
        base: TypeId,
        first: TypeId,
        first_base: TypeId,
    },
    ParamNeedsType {
        name: Name,
    },
    WhereNamesUnknown {
        context: Box<str>,
        name: Name,
    },
    WhereSelfOutsideDefault {
        context: Box<str>,
    },
    WhereBoundNotInterface {
        context: Box<str>,
        name: Name,
        ty: TypeId,
    },
    EmbedsInterface {
        name: Name,
    },
    /// `<A, B = A>`
    DefaultNamesParam {
        name: Name,
    },
    /// `fn f<T = Int>`
    FunctionParamDefault {
        name: Name,
    },
    /// A parameter that takes its argument apart, whose pattern names no type.
    PatternNeedsType {
        shape: &'static str,
    },
    /// One whose pattern names a generic type.
    PatternNeedsArgs {
        shape: &'static str,
    },
    /// A default for a parameter of an interface's function without a body.
    DefaultWithoutBody {
        function: Name,
        host: bool,
    },
    /// `where self` on an interface's function without a body.
    WhereSelfWithoutBody {
        function: Name,
        host: bool,
    },
    /// `struct Box<T = Box>`, or two types whose defaults name each other.
    EndlessDefault {
        owner: Name,
        param: Name,
        /// The type whose default leads back to this one.
        through: Option<Name>,
    },
    /// Aliases that name one another, from this one round to it.
    AliasCycle {
        path: Vec<Name>,
    },
    /// Types defined over one another, from this one round to it.
    TypeCycle {
        path: Vec<Name>,
    },
    /// A value of `have` where only a `want` will do.
    Mismatch {
        what: &'static str,
        want: TypeId,
        have: TypeId,
    },
    UndefinedName {
        name: Name,
    },
    TypeAsValue {
        name: Name,
    },
    /// A module or a type has nothing called that.
    NoMember {
        name: Name,
    },
    NoField {
        ty: TypeId,
        name: Name,
    },
    MissingField {
        name: Name,
    },
    VariantWithoutEnum {
        name: Name,
    },
    NoVariant {
        owner: Name,
        name: Name,
    },
    ArgumentCount {
        least: usize,
        most: usize,
        got: usize,
    },
    NotSpreadable {
        ty: TypeId,
    },
    NoLiteralHandler {
        name: Name,
    },
    NothingToUnwrap {
        what: &'static str,
        ty: TypeId,
    },
    TryCannotLeave {
        ty: TypeId,
    },
    NotAStruct {
        ty: TypeId,
    },
    NotNumeric {
        ty: TypeId,
    },
    NoOperator {
        interface: Name,
        ty: TypeId,
    },
    NotAStage,
    NoImplFits {
        name: Name,
        receiver: TypeId,
    },
    /// What is wrong with the markup of an `Html` literal.
    BadTemplate {
        message: Box<str>,
    },
    /// An `Option` of an `Option` where a page shows its value.
    NestedOptionSlot {
        ty: TypeId,
    },
}

/// Which files a module was looked for among.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Std,
    /// The program's own, in the directory the path names.
    Program,
}

impl Problem {
    /// The code a tool recognizes the error by. Most errors have none.
    pub fn code(&self) -> &'static str {
        match self {
            Problem::ReservedName { .. } => "reserved-name",
            Problem::UnknownType { .. } => "unknown-type",
            Problem::TypeArgCount { .. } => "type-argument-count",
            _ => "",
        }
    }

    pub fn args(&self) -> Vec<&str> {
        match self {
            Problem::UnknownType { name } | Problem::TypeArgCount { name, .. } => vec![name],
            _ => Vec::new(),
        }
    }

    pub fn message(&self, program: &Program) -> String {
        let text = |name: &Name| program.text(*name).to_string();
        match self {
            Problem::Mismatch { what, want, have } => format!(
                "{what}: expected {}, got {}",
                program.display(*want),
                program.display(*have)
            ),
            Problem::UndefinedName { name } => format!("undefined name '{}'", text(name)),
            Problem::TypeAsValue { name } => format!("type '{}' is not a value", text(name)),
            Problem::NoMember { name } => format!("no member '{}'", text(name)),
            Problem::NoField { ty, name } => {
                format!("{} has no field '{}'", program.display(*ty), text(name))
            }
            Problem::MissingField { name } => format!("missing field '{}'", text(name)),
            Problem::VariantWithoutEnum { name } => {
                format!("no enum is expected here for '.{}'", text(name))
            }
            Problem::NoVariant { owner, name } => {
                format!("no variant '{}' on enum {}", text(name), text(owner))
            }
            Problem::ArgumentCount { least, most, got } => {
                format!("expected {least} to {most} arguments, got {got}")
            }
            Problem::NotSpreadable { ty } => {
                format!("spread requires a collection, got {}", program.display(*ty))
            }
            Problem::NoLiteralHandler { name } => {
                format!("type '{}' has no typed-literal handler", text(name))
            }
            Problem::NothingToUnwrap { what, ty } => format!(
                "`{what}` requires a Result or Option, got {}",
                program.display(*ty)
            ),
            Problem::TryCannotLeave { ty } => format!(
                "`try` cannot propagate out of a function returning {}",
                program.display(*ty)
            ),
            Problem::NotAStruct { ty } => format!("{} is not a struct", program.display(*ty)),
            Problem::NotNumeric { ty } => format!(
                "unary - operand must be numeric, got {}",
                program.display(*ty)
            ),
            Problem::NoOperator { interface, ty } => format!(
                "no impl of `{}` for `{}`",
                text(interface),
                program.display(*ty)
            ),
            Problem::NoImplFits { name, receiver } => format!(
                "no impl of {} for {} takes these arguments",
                text(name),
                program.display(*receiver)
            ),
            Problem::BadTemplate { message } => message.to_string(),
            Problem::NestedOptionSlot { ty } => {
                format!("this slot does not show an `{}`", program.display(*ty))
            }
            Problem::NotAStage => "right side of `|>` must be a call".to_string(),
            Problem::AlreadyDefined { name, prior } => format!(
                "'{}' is already defined in this scope as a {}",
                text(name),
                prior
            ),
            Problem::ReservedName { name, kind } => {
                let name = text(name);
                let (a, what, renamed) = match kind {
                    DeclKind::Struct => ("a", "struct", format!("struct My{name}")),
                    DeclKind::Enum => ("an", "enum", format!("enum My{name}")),
                    DeclKind::Interface => ("an", "interface", format!("interface My{name}")),
                    DeclKind::Alias => ("a", "typealias", format!("typealias My{name} ...")),
                    _ => ("a", "distinct type", format!("type My{name} ...")),
                };
                format!(
                    "type name '{name}' is reserved by the language and cannot be redeclared as \
                     {a} {what}; pick a different name (e.g. `{renamed}`)"
                )
            }
            Problem::ImportNameTaken {
                name,
                prior,
                line,
                path,
            } => format!(
                "'{}' is already defined in this scope as a {} on line {line}, so `import {path}` cannot bind it",
                text(name),
                prior
            ),
            Problem::ModuleImportedTwice { name, line, first } => format!(
                "'{}' is already imported on line {line} from {first}; two imports cannot bind one name",
                text(name)
            ),
            Problem::NameImportedTwice { name, line } => format!(
                "'{}' is already imported on line {line} from another file; two imports cannot bind one name",
                text(name)
            ),
            Problem::NoSuchModule { path, missing } => match missing {
                Missing::Std => {
                    let file = path.strip_prefix("std::").unwrap_or(path).replace("::", "/");
                    format!("no module `{path}`: the standard library has no {file}.nomi")
                }
                Missing::Program => {
                    let (dir, leaf) = match path.rsplit_once("::") {
                        Some((dir, leaf)) => (dir.replace("::", "/") + "/", leaf),
                        None => ("this file's directory".to_string(), &**path),
                    };
                    format!("no module `{path}`: no file {leaf}.nomi in {dir}")
                }
            },
            Problem::NoExportedName { module, name } => {
                format!("file '{module}' has no exported name '{name}'")
            }
            Problem::VariantImportedDirectly {
                module,
                variant,
                owner,
            } => {
                let variant = text(variant);
                let help = owner.map_or(String::new(), |owner| {
                    let owner = program.text(owner);
                    format!(
                        " — use 'import {module}.{owner}.{{{variant}}}' to lift specific variants, \
                         or 'import {module}.{{{owner}}}' and qualify as '{owner}.{variant}'"
                    )
                });
                format!("cannot import variant '{variant}' directly{help}")
            }
            Problem::DuplicateMember {
                owner,
                member,
                line,
            } => format!(
                "duplicate qualified member '{}.{}' (first declared at line {line})",
                text(owner),
                text(member)
            ),
            Problem::UndefinedInterface { name } => {
                format!("impl block: undefined interface '{name}'")
            }
            Problem::NotAnInterface { name } => {
                format!("impl block: '{}' is not an interface", text(name))
            }
            Problem::UnknownType { name } => format!("unknown type \"{name}\""),
            Problem::TypeArgCount {
                name,
                required,
                most,
                got,
            } => {
                if required == most {
                    let unit = if *most == 1 { "argument" } else { "arguments" };
                    format!("`{name}` expects {most} type {unit}, got {got}")
                } else {
                    format!("`{name}` expects {required} to {most} type arguments, got {got}")
                }
            }
            Problem::AliasNeedsArgs { name, params } => {
                let names: Vec<&str> = params.iter().map(|&p| program.text(p)).collect();
                let s = if params.len() == 1 { "" } else { "s" };
                format!(
                    "typealias {0} takes {1} type argument{s}: write `{0}<{2}>`",
                    text(name),
                    params.len(),
                    names.join(", ")
                )
            }
            Problem::PartialOfNoStruct { ty } => {
                let ty = program.display(*ty);
                format!(
                    "Partial<{ty}> is invalid: `{ty}` is not a struct, so it has no fields to patch"
                )
            }
            Problem::SelfOutsideInterface => {
                "`self` is a type only in an interface's signatures".to_string()
            }
            Problem::DuplicateRecordField { name } => {
                format!("duplicate field '{}' in anon struct type", text(name))
            }
            Problem::RecordFieldCase { name } => format!(
                "anon struct field name \"{}\" must be snake_case",
                text(name)
            ),
            Problem::NotJoinable { ty } => format!(
                "`and` joins interfaces or subtypes, and {} is neither",
                program.display(*ty)
            ),
            Problem::IntersectionOfTwoBases {
                ty,
                base,
                first,
                first_base,
            } => {
                let show = |ty: &TypeId| program.display(*ty);
                let (base, first_base) = (show(base), show(first_base));
                format!(
                    "`and` intersects subtypes of one type, and {} is {} {base} where {} is {} {first_base}",
                    show(ty),
                    article_for(&base),
                    show(first),
                    article_for(&first_base),
                )
            }
            Problem::ParamNeedsType { name } => {
                format!("parameter '{}' needs a type annotation", text(name))
            }
            Problem::WhereNamesUnknown { context, name } => format!(
                "{context}: `where` names unknown type variable `{}`",
                text(name)
            ),
            Problem::WhereSelfOutsideDefault { context } => format!(
                "{context}: `where self` is only allowed on an interface's default function"
            ),
            Problem::WhereBoundNotInterface { context, name, ty } => format!(
                "{context}: `where {}: ...` bound must be an interface, got {}",
                text(name),
                program.display(*ty)
            ),
            Problem::EmbedsInterface { name } => {
                let name = text(name);
                format!(
                    "embeds requires a struct or distinct type, got interface {name}; for an \
                     interface-typed payload use a single-payload variant: `Name {name}`"
                )
            }
            Problem::DefaultNamesParam { name } => format!(
                "a type parameter's default can't name a type parameter (`{}`)",
                text(name)
            ),
            Problem::FunctionParamDefault { name } => format!(
                "a function's type parameter can't have a default; a call infers `{}`",
                text(name)
            ),
            Problem::PatternNeedsType { shape } => {
                format!("{shape} parameter needs a type annotation")
            }
            Problem::PatternNeedsArgs { shape } => format!(
                "generic {shape} parameter needs a type annotation to pin its type arguments"
            ),
            Problem::DefaultWithoutBody { function, host } => {
                let what = if *host {
                    "a host-backed (`extern`) default"
                } else {
                    "a required function"
                };
                format!(
                    "interface function '{}': a default parameter value is only allowed on a \
                     default function with a Nomi body, not on {what}",
                    text(function)
                )
            }
            Problem::WhereSelfWithoutBody { function, host } => {
                let what = if *host {
                    "a host-backed function"
                } else {
                    "a required function"
                };
                format!(
                    "interface function '{0}': `where self` is only allowed on a default \
                     function, and '{0}' is {what}",
                    text(function)
                )
            }
            Problem::EndlessDefault {
                owner,
                param,
                through,
            } => {
                let (owner, param) = (text(owner), text(param));
                match through {
                    None => format!(
                        "`{owner}`'s default for `{param}` names `{owner}` itself, which would \
                         never end; write the argument where `{owner}` is used"
                    ),
                    Some(other) => format!(
                        "`{owner}`'s default for `{param}` names `{0}`, whose default names \
                         `{owner}` again, which would never end; write the argument where `{0}` \
                         is used",
                        text(other)
                    ),
                }
            }
            Problem::AliasCycle { path } => {
                self.cycle(program, "typealias", "refers to itself", path)
            }
            Problem::TypeCycle { path } => {
                self.cycle(program, "type", "is defined in terms of itself", path)
            }
        }
    }

    fn cycle(&self, program: &Program, what: &str, says: &str, path: &[Name]) -> String {
        let names: Vec<&str> = path.iter().map(|&x| program.text(x)).collect();
        let first = names.first().copied().unwrap_or_default();
        let mut out = format!("{what} '{first}' {says}");
        if names.len() > 2 {
            out.push_str(&format!(" ({})", names.join(" → ")));
        }
        out
    }
}

/// `a` or `an`, by the first sound of a type's name.
pub fn article_for(name: &str) -> &'static str {
    let you = ["Uni", "Uu", "Ur", "Us", "Ut", "Eu"];
    if !you.iter().any(|x| name.starts_with(x)) && name.starts_with(['A', 'E', 'I', 'O', 'U']) {
        "an"
    } else {
        "a"
    }
}
