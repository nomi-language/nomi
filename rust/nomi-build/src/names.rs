//! Linkage names: `<module>.<path>`, and for one instance of a function its
//! types after it.
//!
//! A declaration's path is the checker's to give ([`crate::input::FnDecl`]):
//! it names what the text holds, and does not move when a line does. The
//! path of a second declaration of one name ends in `#2`. An impl's path is
//! `impl Display for Point`, and its functions' are under it.
//!
//! The types of an instance are written as a key two compilations agree on: a
//! number for each type's kind, and a declared type's own linkage name. A
//! type the runtime has one of its own for ([`RUNTIME`]) is named by its
//! module's last part instead.
//!
//! A function in an impl has the receiver and the interface's arguments
//! before its name, `main.Box<T>[6@main.Box<2>].get`. One of a module that
//! is the same for every program ([`shared`]) has every type after it,
//! `std/option.Option<T>.map<2,4>`.

use std::fmt::Write;

use crate::input::{FnDecl, Home, Impl, ImplId, Shape, Str, Tables, Ty, Type, TypeDecl};
use crate::valtype::{named_in, short, spelled};

/// The std modules written in Nomi alone, which are a part of each program
/// that reaches them.
const IN_PROGRAM: &[&str] = &[
    "actors",
    "canvas",
    "cipher",
    "compress",
    "csv",
    "embed",
    "fs",
    "fs/testing",
    "html",
    "http",
    "http/testing",
    "jobs",
    "jobs/testing",
    "jwt",
    "key_exchange",
    "literals/testing",
    "log",
    "log/testing",
    "mail",
    "mail/testing",
    "money",
    "net",
    "parse",
    "passwords",
    "phrase",
    "pitch",
    "presence",
    "process",
    "process/testing",
    "reverse",
    "secret",
    "sessions",
    "signals",
    "sound",
    "sql",
    "sql/testing",
    "storage",
    "storage/testing",
    "streams",
    "system",
    "terminal",
    "tls",
    "toml",
    "udp",
    "url",
    "uuid",
    "wasm",
    "websocket",
    "xml",
];

/// The types of shared modules the runtime has none of its own for.
const NOMI_ONLY: &[&str] = &[
    "std/angle.Angle",
    "std/bytes/cursor.Cursor",
    "std/json.Json.Case",
    "std/picture.Outline",
    "std/picture.Paint",
    "std/picture.Picture",
    "std/picture.Step",
    "std/signatures.KeyKind",
    "std/signatures.PrivateKey",
    "std/signatures.PublicKey",
    "std/signatures.Scheme",
    "std/tasks.Spawned",
    "std/testing.Clock",
];

/// The interfaces an operator calls, whose impls are told apart by their
/// receiver alone.
const OPERATORS: &[&str] = &[
    "Add",
    "BitwiseAnd",
    "BitwiseNot",
    "BitwiseOr",
    "BitwiseXor",
    "Divide",
    "Multiply",
    "Remainder",
    "ShiftLeft",
    "ShiftRight",
    "Steppable",
    "Subtract",
];

/// Whether `module` is a std one that is the same for every program.
pub fn shared(module: &str) -> bool {
    module
        .strip_prefix("std/")
        .is_some_and(|name| !IN_PROGRAM.contains(&name) && !name.starts_with("_fixtures/"))
}

/// Whether the runtime has a type of its own for `decl`.
fn runtime(decl: &TypeDecl) -> bool {
    shared(&decl.module) && !NOMI_ONLY.contains(&&*format!("{}.{}", decl.module, decl.path))
}

/// Whether `decl`'s arguments are the checker's alone: a host type holds no
/// value of them, but for a task.
pub fn phantom(decl: &TypeDecl) -> bool {
    matches!(decl.shape, Shape::Host) && &*decl.name != "Task"
}

/// What an instance of a function is known by.
pub struct Names {
    pub link: String,
    /// What a trace shows.
    pub name: String,
    /// For one in an impl: the receiver, the interface or `""`, and the
    /// function.
    pub imp: Option<[String; 3]>,
}

/// The names of `func` where the parameters around it stand for `args`.
pub fn names(t: &Tables, func: &FnDecl, args: &[(Str, Ty)], via: Option<ImplId>) -> Names {
    let module = &t.file(func.file).module;
    let shared = shared(module);
    let own = of(&func.type_params, args);
    let path = format!("{module}.{}", func.path);
    let after = |base: String, types: &[Ty]| match types.is_empty() {
        true => base,
        false => {
            let one = |&ty| match t.plain(ty) == ty {
                true => keys(t, &[ty]),
                false => format!("{}!{}", keys(t, &[ty]), rules(t, ty)),
            };
            let all: Vec<_> = types.iter().map(one).collect();
            format!("{base}<{}>", all.join(","))
        }
    };
    match func.home {
        Home::Impl(id) => {
            let imp = t.implementation(id);
            let again = |p: &&Str| imp.type_params.contains(*p);
            let receiver = t.substitute(imp.receiver, args);
            let plain = t.plain(receiver);
            let subtype = match &*t.kind(receiver) {
                Type::Named(decl, _) if receiver != plain => Some(t.decl(*decl)),
                _ => None,
            };
            let flat = shared
                && match &*t.kind(plain) {
                    Type::Named(decl, args) => args.is_empty() || runtime(&t.decl(*decl)),
                    _ => true,
                };
            // A function in a type's body that declares the type's parameter
            // again hides it: nothing says what the receiver's stands for.
            // One a `derive` made has the impl's among its own.
            let hidden = !shared
                && imp.interface.is_none()
                && (func.type_params.iter().any(|p| again(&p)) || unsolved(t, args));
            let own = match imp.interface {
                Some(_) => {
                    let rest = func.type_params.iter().filter(|p| !again(p));
                    of(&rest.cloned().collect::<Vec<_>>(), args)
                }
                None => own,
            };
            let link = match flat {
                true => {
                    let mut all = around(t, &imp, func, args);
                    all.extend(&own);
                    after(path, &all)
                }
                false => {
                    let mut at = match subtype {
                        Some(_) => "0".to_string(),
                        None if hidden => "0".to_string(),
                        None => keys(t, &[plain]),
                    };
                    let of = imp.interface.as_deref();
                    if imp.apart && !of.is_some_and(|i| OPERATORS.contains(&i)) {
                        let args: Vec<Ty> =
                            imp.args.iter().map(|&a| t.substitute(a, args)).collect();
                        let _ = write!(at, "|{}", keys(t, &args));
                    }
                    after(format!("{module}.{}[{at}].{}", imp.path, func.name), &own)
                }
            };
            let shown = match subtype {
                Some(decl) if !shared || t.kind(plain).parts().is_empty() => decl.path.to_string(),
                _ if hidden => {
                    let whole = spelled(t, plain, true);
                    whole.split('<').next().unwrap_or("").to_string()
                }
                _ => named_in(t, plain, &t.file(imp.file).module),
            };
            let (name, interface) = match &imp.interface {
                Some(_) => (
                    format!("{}.{} for {shown}", imp.written, func.name),
                    imp.written.to_string(),
                ),
                None => (format!("{shown}.{}", func.name), String::new()),
            };
            Names {
                link,
                name,
                imp: Some([shown, interface, func.name.to_string()]),
            }
        }
        Home::Interface(id) => {
            let decl = t.decl(id);
            let interface = &decl.name;
            let me: Vec<Ty> = of(&["self".into()], args);
            // An impl of the program has the function as its own.
            let beside = via.map(|id| t.implementation(id));
            let beside = beside.filter(|_| !module.starts_with("std/"));
            let link = beside.as_ref().map(|imp| {
                let module = &t.file(imp.file).module;
                let mut at = keys(t, &me);
                if imp.apart {
                    let _ = write!(at, "|{}", keys(t, &of(&decl.params, args)));
                }
                after(format!("{module}.{}[{at}].{}", imp.path, func.name), &own)
            });
            let place = beside.as_ref().map_or(func.file, |imp| imp.file);
            let shown = me.first().map_or(String::new(), |&ty| {
                let ty = t.plain(ty);
                match &*t.kind(ty) {
                    Type::Named(of, _) if shared => named_in(t, ty, &t.decl(*of).module),
                    _ => named_in(t, ty, &t.file(place).module),
                }
            });
            let mut all = me;
            all.extend(&own);
            Names {
                link: link.unwrap_or_else(|| after(path, &all)),
                name: format!("{interface}.{} for {shown}", func.name),
                imp: Some([shown, interface.to_string(), func.name.to_string()]),
            }
        }
        _ => {
            let shown: Vec<_> = own
                .iter()
                .map(|&o| match t.plain(o) == o {
                    true => named_in(t, o, module),
                    false => spelled(t, o, true),
                })
                .collect();
            Names {
                link: after(path, &own),
                name: match shared && !own.is_empty() {
                    true => {
                        let module = module.trim_start_matches("std/");
                        format!("{module}.{}<{}>", func.name, shown.join(", "))
                    }
                    false => func.name.to_string(),
                },
                imp: None,
            }
        }
    }
}

/// The name of `func`, one of a generic type's or of an impl for one, whatever
/// its parameters stand for: `Box<T>.map`.
pub fn declared(t: &Tables, func: &FnDecl) -> Option<String> {
    let Home::Impl(id) = func.home else {
        return None;
    };
    let imp = t.implementation(id);
    let shown = named_in(t, imp.receiver, &t.file(imp.file).module);
    Some(match imp.interface {
        Some(_) => format!("{}.{} for {shown}", imp.written, func.name),
        None => format!("{shown}.{}", func.name),
    })
}

/// Where `ty`, an argument whose parameter is read by the rules of its
/// subtypes, has them: each by its name, and `_` for a part with none.
fn rules(t: &Tables, ty: Ty) -> String {
    let kind = t.kind(ty);
    let parts = kind.parts();
    let mut parts: Vec<String> = parts.iter().map(|&p| rules(t, p)).collect();
    let mut name = String::new();
    match &*kind {
        _ if t.plain(ty) == ty => return "_".into(),
        Type::Meet(_) => return parts.join("&"),
        Type::Named(id, _) if t.base(ty) != ty => {
            let decl = t.decl(*id);
            name = format!("{}.{}", decl.module, decl.path);
            if parts.is_empty() {
                return name;
            }
        }
        Type::Record(fields) => {
            let named = fields.iter().zip(&mut parts);
            named.for_each(|((field, _), part)| part.insert_str(0, &format!("{field}:")));
        }
        _ => {}
    }
    format!("{name}({})", parts.join(","))
}

/// What a trace shows for the default of a parameter of a [`shared`] function.
pub fn default(t: &Tables, func: &FnDecl, args: &[(Str, Ty)], slot: usize) -> String {
    let module = &t.file(func.file).module;
    let mut out = format!("{}.", module.trim_start_matches("std/"));
    let mut deep = 0;
    for c in func.path.chars() {
        match c {
            '<' => deep += 1,
            '>' => deep -= 1,
            _ if deep == 0 => out.push(c),
            _ => {}
        }
    }
    let shown = args.iter().filter(|(name, _)| &**name != "self");
    let shown: Vec<_> = shown
        .map(|&(_, ty)| named_in(t, t.plain(ty), module))
        .collect();
    if !shown.is_empty() {
        let _ = write!(out, "<{}>", shown.join(", "));
    }
    let _ = write!(out, " default {slot}");
    out
}

/// Whether nothing at a call says what a parameter of the function's holder
/// stands for.
pub fn unsolved(t: &Tables, args: &[(Str, Ty)]) -> bool {
    let open = |ty: Ty| matches!(&*t.kind(ty), Type::Param(_));
    args.iter().any(|&(_, ty)| open(ty))
}

/// What the parameters of the impl stand for, but for those the function
/// declares again.
fn around(t: &Tables, imp: &Impl, func: &FnDecl, args: &[(Str, Ty)]) -> Vec<Ty> {
    if let Type::Named(decl, _) = &*t.kind(imp.receiver) {
        if phantom(&t.decl(*decl)) {
            return Vec::new();
        }
    }
    if imp.interface.is_none() && unsolved(t, args) {
        return Vec::new();
    }
    let free = imp
        .type_params
        .iter()
        .filter(|p| !func.type_params.contains(p));
    of(&free.cloned().collect::<Vec<_>>(), args)
}

fn of(params: &[Str], args: &[(Str, Ty)]) -> Vec<Ty> {
    params
        .iter()
        .filter_map(|p| args.iter().find(|(name, _)| name == p))
        .map(|&(_, ty)| ty)
        .collect()
}

/// The keys of `types`, with commas between.
pub fn keys(t: &Tables, types: &[Ty]) -> String {
    let mut out = String::new();
    write_keys(t, types, &mut out);
    out
}

fn write_keys(t: &Tables, types: &[Ty], out: &mut String) {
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
        write_keys(t, types, out);
        out.push(')');
    };
    let std = |out: &mut String, name: &str, types: &[Ty]| {
        let _ = write!(out, "6:{name}");
        if !types.is_empty() {
            out.push('<');
            write_keys(t, types, out);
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
        Type::Byte => std(out, "Byte", &[]),
        Type::Bytes => std(out, "Bytes", &[]),
        Type::Decimal => std(out, "Decimal", &[]),
        Type::Set(e) => std(out, "sets.Set", &[*e]),
        Type::Vector(_) => std(out, &spelled(t, ty, true), &[]),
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
            write_keys(t, &types, out);
            out.push(')');
        }
        Type::Named(decl, args) => {
            let decl = t.decl(*decl);
            if &*decl.name == "Task" && shared(&decl.module) {
                return std(out, &spelled(t, ty, true), &[]);
            }
            if runtime(&decl) {
                let mut name = format!("{}.{}", short(&decl.module), decl.path);
                if decl.path.contains('.') {
                    let _ = write!(name, "|{}", decl.path);
                }
                return std(out, &name, if phantom(&decl) { &[] } else { args });
            }
            let _ = write!(out, "6@{}.{}", decl.module, decl.path);
            if !args.is_empty() {
                out.push('<');
                write_keys(t, args, out);
                out.push('>');
            }
        }
        Type::Dyn(decl, args) => {
            let decl = t.decl(*decl);
            let module = &*decl.module;
            let _ = match module {
                "std/display" | "std/comparable" | "std/debug" => {
                    write!(out, "8:{module}.{}", decl.path)
                }
                _ => write!(out, "8@{module}.{}", decl.path),
            };
            if !args.is_empty() {
                out.push('<');
                write_keys(t, args, out);
                out.push('>');
            }
        }
        Type::Both(items) | Type::Meet(items) => parts(out, 8, items),
        Type::Param(name) => {
            let _ = write!(out, "14@{name}");
        }
        Type::Open => out.push('0'),
    }
}
