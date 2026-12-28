//! A type as a file writes it.

use nomi_check::arena::{DeclId, FileId, TypeId};
use nomi_check::program::{Program, Target};
use nomi_check::source::Sources;
use nomi_check::types::TypeKind;

/// `ty` as an annotation in `file` writes it: each declared type by the name
/// that the file has for it, alone or after a module that the file imports.
///
/// Nothing for a type that no annotation there can write: one the file has no
/// name for, one with a part that is not known, a type parameter, a record,
/// and a function with a default or a `where`.
pub fn spell_type(
    program: &Program,
    sources: &Sources,
    file: FileId,
    ty: TypeId,
) -> Option<String> {
    let all = |types: &[TypeId]| {
        let each = types.iter().map(|&x| spell_type(program, sources, file, x));
        Some(each.collect::<Option<Vec<_>>>()?.join(", "))
    };
    match program.types.kind(ty) {
        TypeKind::Named(decl, args) => {
            let name = name_of(program, sources, file, *decl)?;
            if args.is_empty() {
                return Some(name);
            }
            Some(format!("{name}<{}>", all(args)?))
        }
        TypeKind::Tuple(items) if items.is_empty() => Some("Unit".into()),
        TypeKind::Tuple(items) => Some(format!("({})", all(items)?)),
        TypeKind::Func(f) if f.defaults == 0 && f.wheres.is_empty() => {
            let params = all(&f.params)?;
            let ret = spell_type(program, sources, file, f.ret)?;
            Some(match program.types.as_func(f.ret) {
                Some(_) => format!("({params}) -> ({ret})"),
                None => format!("({params}) -> {ret}"),
            })
        }
        TypeKind::Func(_)
        | TypeKind::Unknown
        | TypeKind::Record(_)
        | TypeKind::Param(_)
        | TypeKind::Var(_)
        | TypeKind::Partial(_)
        | TypeKind::Conjunction(_)
        | TypeKind::Intersection(_) => None,
    }
}

/// The name that `file` has for the type `decl`.
fn name_of(program: &Program, sources: &Sources, file: FileId, decl: DeclId) -> Option<String> {
    let scope = program.files[file].scope;
    let of = &program.decls[decl];
    let name = program.text(of.name);
    if program.lookup_decl(scope, of.name) == Some(decl) {
        return Some(name.into());
    }
    if !program.sees(sources, file, of.visibility, of.file) {
        return None;
    }
    // `fs::testing` is a name of the scope too, of a file below an import.
    let names = program.module_scope(file).names.iter();
    let modules = names.filter(|x| matches!(x.1.target, Target::Module(_)));
    let mut modules: Vec<&str> = modules.map(|x| program.text(*x.0)).collect();
    modules.sort_unstable();
    let has = |module: &&str| program.find_type(scope, Some(module), name) == Some(decl);
    let module = modules.into_iter().find(has)?;
    Some(format!("{module}.{name}"))
}
