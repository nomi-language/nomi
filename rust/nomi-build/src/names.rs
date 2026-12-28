//! Linkage names: `<module>.<path>`, and for one instance of a function its
//! types after it.
//!
//! A declaration's path is the checker's to give ([`crate::input::FnDecl`]):
//! it names what the text holds, and does not move when a line does. The
//! path of a second declaration of one name ends in `#2`. An impl's path is
//! `impl Display for Point`, and its functions' are under it.
//!
//! The types of an instance are written as a key two compilations agree on: a
//! number for each type's kind, and a declared type's own linkage name. An
//! impl's functions have two lists, what the receiver is and what the impl's
//! parameters stand for, before the function's name.

use std::fmt::Write;

use crate::input::{FnDecl, Home, Str, Tables, Ty, Type};

/// The linkage name of `func` where the parameters around it stand for
/// `args`.
pub fn link(t: &Tables, func: &FnDecl, args: &[(Str, Ty)]) -> String {
    let module = &t.file(func.file).module;
    let own: Vec<Ty> = of(&func.type_params, args);
    let mut out = format!("{module}.{}", func.path);
    if let Home::Impl(id) = func.home {
        let imp = t.implementation(id);
        if imp.interface.is_some() && !imp.path.is_empty() {
            let receiver = t.plain(t.substitute(imp.receiver, args));
            let holder = of(&imp.type_params, args);
            let mut at = String::new();
            if matches!(&*t.kind(receiver), Type::Named(..)) {
                keys(t, &[receiver], &mut at);
            }
            if !holder.is_empty() {
                at.push('|');
                keys(t, &holder, &mut at);
            }
            if !at.is_empty() {
                let name = func.path.strip_prefix(&*imp.path).unwrap_or(&func.path);
                out = format!("{module}.{}[{at}]{name}", imp.path);
            }
        }
    }
    if !own.is_empty() {
        out.push('<');
        keys(t, &own, &mut out);
        out.push('>');
    }
    out
}

fn of(params: &[Str], args: &[(Str, Ty)]) -> Vec<Ty> {
    params
        .iter()
        .filter_map(|p| args.iter().find(|(name, _)| name == p))
        .map(|&(_, ty)| ty)
        .collect()
}

pub fn keys(t: &Tables, types: &[Ty], out: &mut String) {
    for (i, &ty) in types.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        key(t, t.plain(ty), out);
    }
}

fn key(t: &Tables, ty: Ty, out: &mut String) {
    let parts = |out: &mut String, tag: u8, types: &[Ty]| {
        let _ = write!(out, "{tag}(:");
        keys(t, types, out);
        out.push(')');
    };
    let std = |out: &mut String, name: &str, types: &[Ty]| {
        let _ = write!(out, "6:{name}");
        if !types.is_empty() {
            out.push('<');
            keys(t, types, out);
            out.push('>');
        }
    };
    match &*t.kind(ty) {
        Type::Unit => out.push('1'),
        Type::Int => out.push('2'),
        Type::Float => out.push('3'),
        Type::String => out.push('4'),
        Type::Bool => out.push('5'),
        Type::Never => out.push_str("15"),
        Type::Byte => std(out, "bytes.Byte", &[]),
        Type::Bytes => std(out, "bytes.Bytes", &[]),
        Type::Decimal => std(out, "decimal.Decimal", &[]),
        Type::Set(e) => std(out, "sets.Set", &[*e]),
        Type::Vector(e) => std(out, "vectors.Vector", &[*e]),
        Type::Range(e) => std(out, "ranges.Range", &[*e]),
        Type::Func(params, result) => {
            let mut all = params.to_vec();
            all.push(*result);
            parts(out, 7, &all);
        }
        Type::List(e) => parts(out, 9, &[*e]),
        Type::Tuple(items) => parts(out, 10, items),
        Type::Map(k, v) => parts(out, 12, &[*k, *v]),
        Type::Seq(e) => parts(out, 13, &[*e]),
        Type::Record(fields) => {
            let names: Vec<&str> = fields.iter().map(|(n, _)| &**n).collect();
            let types: Vec<Ty> = fields.iter().map(|&(_, ty)| ty).collect();
            let _ = write!(out, "11({}:", names.join(","));
            keys(t, &types, out);
            out.push(')');
        }
        Type::Named(decl, args) => {
            let decl = t.decl(*decl);
            let _ = match &*decl.module {
                "std/option" => return std(out, "option.Option", args),
                "std/results" => return std(out, "results.Result", args),
                module => write!(out, "6@{module}.{}", decl.path),
            };
            if !args.is_empty() {
                out.push('<');
                keys(t, args, out);
                out.push('>');
            }
        }
        Type::Dyn(decl, args) => {
            let decl = t.decl(*decl);
            let _ = write!(out, "8@{}.{}", decl.module, decl.path);
            if !args.is_empty() {
                out.push('<');
                keys(t, args, out);
                out.push('>');
            }
        }
        Type::Both(items) => parts(out, 8, items),
        Type::Param(name) => {
            let _ = write!(out, "14@{name}");
        }
        Type::Open => out.push('0'),
    }
}
