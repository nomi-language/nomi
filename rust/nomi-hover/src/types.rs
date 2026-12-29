//! A type as a hover shows it.

use nomi_check::arena::{DeclId, ParamId, TypeId};
use nomi_check::program::{DeclKind, Program, Shape};
use nomi_check::types::{TypeKind, Types};
use nomi_syntax::ast::{TypeExpr, TypeKind as Syntax};

/// What a place gives each type parameter.
pub type Instance = [(ParamId, TypeId)];

/// Writes the types of values at one place.
#[derive(Clone, Copy)]
pub struct Values<'a> {
    pub program: &'a Program,
    /// Where the types are: the program's own, or a copy of them that has more.
    pub types: &'a Types,
    /// The type parameters that the place gives a type. Any other is `_`:
    /// its name is of another declaration, and says nothing here.
    pub given: &'a Instance,
    /// What an interface's `self` is called.
    pub receiver: Option<&'a str>,
    /// Whether a subtype is shown as the type it narrows, whose impls it has.
    pub widens: bool,
}

impl<'a> Values<'a> {
    pub fn new(program: &'a Program) -> Values<'a> {
        Values {
            program,
            types: &program.types,
            given: &[],
            receiver: None,
            widens: false,
        }
    }

    pub fn text(&self, ty: TypeId) -> String {
        self.write(ty, true)
    }

    /// [`Values::text`], where a type parameter that the place gives no type
    /// has its own name.
    pub fn named(&self, ty: TypeId) -> String {
        self.write(ty, false)
    }

    fn list(&self, items: &[TypeId], separator: &str, erases: bool) -> String {
        let items: Vec<String> = items.iter().map(|&x| self.write(x, erases)).collect();
        items.join(separator)
    }

    /// `ty`, with a parameter that has no type by its own name when it is not
    /// erased.
    fn write(&self, ty: TypeId, erases: bool) -> String {
        let program = self.program;
        match self.types.kind(ty) {
            TypeKind::Param(param) => {
                if let Some(&(_, given)) = self.given.iter().find(|x| x.0 == *param) {
                    // What is given is of the place, and has none of the
                    // declaration's own parameters.
                    let of_place = Values {
                        given: &[],
                        ..*self
                    };
                    return of_place.write(given, erases);
                }
                let name = program.text(program.types.params[*param].name);
                match self.receiver {
                    Some(receiver) if name == "self" => receiver.to_string(),
                    _ if erases => "_".to_string(),
                    _ => name.to_string(),
                }
            }
            TypeKind::Unknown | TypeKind::Var(_) => "_".to_string(),
            TypeKind::Named(decl, args) if self.widens && base(program, *decl).is_some() => {
                let of = program.type_decl(*decl).map_or(&[][..], |x| &x.params);
                let own = |ty: &TypeId| {
                    let is_it = |x: &&(ParamId, TypeId)| matches!(program.types.kind(*ty), TypeKind::Param(y) if *y == x.0);
                    self.given.iter().find(is_it).map_or(*ty, |x| x.1)
                };
                let given: Vec<_> = of.iter().copied().zip(args.iter().map(own)).collect();
                let of_base = Values {
                    given: &given,
                    ..*self
                };
                let base = base(program, *decl);
                base.map_or(String::new(), |x| of_base.write(x, erases))
            }
            TypeKind::Named(decl, args) => {
                let of = &program.decls[*decl];
                let name = program.text(of.name);
                // A distinct type is shown as its declaration names it.
                let is_distinct = of.kind == DeclKind::Distinct;
                let args = match is_distinct {
                    true => &args[..shown(program, *decl, args)],
                    false => args,
                };
                match args.is_empty() {
                    true => name.to_string(),
                    false => {
                        format!("{name}<{}>", self.list(args, ", ", erases && !is_distinct))
                    }
                }
            }
            TypeKind::Tuple(items) => format!("({})", self.list(items, ", ", erases)),
            TypeKind::Func(f) => {
                let params = self.list(&f.params, ", ", erases);
                format!("({params}) -> {}", self.write(f.ret, erases))
            }
            TypeKind::Record(fields) => {
                let field = |(name, ty): &(_, TypeId)| {
                    format!("{}: {}", program.text(*name), self.write(*ty, erases))
                };
                let fields: Vec<String> = fields.iter().map(field).collect();
                format!("{{{}}}", fields.join(", "))
            }
            TypeKind::Partial(inner) => format!("Partial<{}>", self.write(*inner, erases)),
            TypeKind::Conjunction(items) | TypeKind::Intersection(items) => {
                self.list(items, " and ", erases)
            }
        }
    }
}

/// The type that the subtype `decl` narrows, the first of several.
pub fn base(program: &Program, decl: DeclId) -> Option<TypeId> {
    match &program.type_decl(decl)?.shape {
        Shape::Subtype { parents, .. } => parents.first().copied(),
        _ => None,
    }
}

/// How many of `args` are shown: the last ones that are their parameters'
/// defaults are not.
fn shown(program: &Program, decl: DeclId, args: &[TypeId]) -> usize {
    let params = program.type_decl(decl).map_or(&[][..], |x| &x.params);
    let is_default = |i: usize| {
        let param = params.get(i);
        param.is_some_and(|&x| program.types.params[x].default == Some(args[i]))
    };
    let mut shown = args.len();
    while shown > 0 && is_default(shown - 1) {
        shown -= 1;
    }
    shown
}

/// Whether the annotation `ty` is `self`.
pub fn is_self(ty: &TypeExpr) -> bool {
    match &ty.kind {
        Syntax::SelfType(_) => true,
        Syntax::SimpleType(x) => &*x.name == "self",
        _ => false,
    }
}

/// Whether `ty` names `self`.
pub fn has_self(ty: &TypeExpr) -> bool {
    match &ty.kind {
        Syntax::QualifiedType(x) => has_self(&x.member),
        Syntax::GenericType(x) => x.params.iter().any(has_self),
        Syntax::FuncType(x) => {
            x.params.iter().any(has_self) || x.ret.as_ref().is_some_and(|x| has_self(x))
        }
        _ => is_self(ty),
    }
}

/// The annotation `ty` as it is written, with what `given` has for a name in
/// place of it.
pub fn spelled_with(ty: &TypeExpr, given: &dyn Fn(&str) -> Option<String>) -> String {
    let list = |items: &[TypeExpr]| {
        let items: Vec<String> = items.iter().map(|x| spelled_with(x, given)).collect();
        items.join(", ")
    };
    match &ty.kind {
        Syntax::SelfType(_) => given("self").unwrap_or_else(|| "self".to_string()),
        Syntax::SimpleType(x) => given(&x.name).unwrap_or_else(|| x.name.to_string()),
        Syntax::QualifiedType(x) => format!("{}.{}", x.module, spelled_with(&x.member, given)),
        Syntax::GenericType(x) => format!("{}<{}>", x.name, list(&x.params)),
        Syntax::FuncType(x) => {
            let ret = x.ret.as_ref();
            let ret = ret.map_or(String::new(), |x| format!(" -> {}", spelled_with(x, given)));
            format!("({}){ret}", list(&x.params))
        }
        _ => nomi_check::print::spelled(ty),
    }
}
