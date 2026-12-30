//! Types as text.
//!
//! There are two spellings. [`Program::canonical`] says exactly which type it
//! is, with the module each name comes from; it is what the compiler's
//! exports compare. [`Program::display`] is what a message shows a reader.

use std::fmt::Write;

use nomi_syntax::ast::{TypeExpr, TypeKind as syntax};

use crate::arena::{DeclId, ParamId, TypeId};
use crate::known::Item;
use crate::program::{DeclKind, Program};
use crate::source::Sources;
use crate::types::TypeKind;

/// The types the language has without std, which no module's name is written
/// before.
const PRIMITIVES: &[Item] = &[
    Item::Int,
    Item::Float,
    Item::Decimal,
    Item::String,
    Item::Byte,
    Item::Bytes,
    Item::Unit,
    Item::Infallible,
];

impl Program {
    /// `ty` in the grammar of the export's README: `List<std/option::Option<'T>>`.
    pub fn canonical(&self, sources: &Sources, ty: TypeId) -> String {
        let mut printer = Canonical {
            program: self,
            sources,
            out: String::new(),
            params: Vec::new(),
        };
        printer.ty(ty);
        printer.out
    }

    /// The declaration itself, `std/option::Option`, as its name's type.
    pub fn declared(&self, sources: &Sources, decl: DeclId) -> String {
        let mut printer = Canonical {
            program: self,
            sources,
            out: String::new(),
            params: Vec::new(),
        };
        printer.named(decl, &[]);
        printer.out
    }

    /// Every type parameter in `ty`, in the order its text names them.
    pub fn params_in(&self, sources: &Sources, ty: TypeId) -> Vec<ParamId> {
        let mut printer = Canonical {
            program: self,
            sources,
            out: String::new(),
            params: Vec::new(),
        };
        printer.ty(ty);
        printer.params
    }

    /// `ty` as a message shows it: `Option<T>`.
    pub fn display(&self, ty: TypeId) -> String {
        let mut out = String::new();
        self.write_display(ty, &[], &mut out);
        out
    }

    /// `ty` as a message shows it, with the module before the name of each
    /// declaration of a module that `from` answers for. None for a type with a
    /// part that nothing has settled.
    pub fn display_from(&self, ty: TypeId, from: impl Fn(&str) -> bool) -> Option<String> {
        let (mut decls, mut open) = (Vec::new(), false);
        self.types.walk(ty, &mut |kind| match kind {
            TypeKind::Named(decl, _) => decls.push(*decl),
            TypeKind::Unknown | TypeKind::Var(_) => open = true,
            _ => {}
        });
        let is_primitive = |x| self.known.item(x).is_some_and(|x| PRIMITIVES.contains(&x));
        let is_from = |x| from(&self.files[self.decls[x].file].module) && !is_primitive(x);
        decls.retain(|&x| is_from(x));
        let mut out = String::new();
        self.write_display(ty, &decls, &mut out);
        (!open).then_some(out)
    }

    /// Two types as one message shows them. Where both read the same, each
    /// name that is of two declarations has its module before it. An interface
    /// has it beside a type that implements another of its name.
    pub fn display_both(&self, a: TypeId, b: TypeId) -> (String, String) {
        let beside = |interface: TypeId, ty: TypeId| {
            let (of, _) = self.as_interface(interface)?;
            let (decl, _) = self.types.as_named(ty)?;
            let of_type = self.answers.keys().filter(|x| x.0 == decl).map(|x| x.1);
            let twice = decl != of && self.namesakes(of, of_type);
            twice.then(|| {
                let mut out = String::new();
                self.write_display(interface, &[of], &mut out);
                out.strip_prefix("std/").map_or(out.clone(), str::to_string)
            })
        };
        let shown = (
            beside(a, b).unwrap_or_else(|| self.display(a)),
            beside(b, a).unwrap_or_else(|| self.display(b)),
        );
        if a == b || shown.0 != shown.1 {
            return shown;
        }
        let mut decls: Vec<DeclId> = Vec::new();
        for ty in [a, b] {
            self.types.walk(ty, &mut |kind| {
                if let TypeKind::Named(decl, _) = kind {
                    decls.push(*decl);
                }
            });
        }
        let same_name = |x: DeclId, y: DeclId| x != y && self.decls[x].name == self.decls[y].name;
        let twice = |x: &DeclId| decls.iter().any(|&y| same_name(*x, y));
        let twice: Vec<DeclId> = decls.iter().copied().filter(twice).collect();
        let shown = |ty| {
            let mut out = String::new();
            self.write_display(ty, &twice, &mut out);
            out
        };
        (shown(a), shown(b))
    }

    /// The declarations that share `decl`'s name and that one of `ids` is
    /// for, or of.
    fn namesakes(&self, decl: DeclId, others: impl Iterator<Item = DeclId>) -> bool {
        let same = |x: DeclId| {
            let (x, decl) = (&self.decls[x], &self.decls[decl]);
            x.file != decl.file && x.name == decl.name
        };
        let mut others = others;
        others.any(same)
    }

    /// `ty` and `interface` as a message says that one lacks the other. The
    /// module of one is before its name when another of its name is what has
    /// the impl. An input of a session says one name of one type.
    pub(crate) fn display_lacking(&self, ty: TypeId, interface: DeclId) -> (String, String) {
        let mut qualified = Vec::new();
        if let Some((decl, _)) = self.types.as_named(ty) {
            let of_type = self.answers.keys().filter(|x| x.0 == decl).map(|x| x.1);
            let of_interface = self.answers.keys().filter(|x| x.1 == interface);
            if self.namesakes(interface, of_type) {
                qualified.push(interface);
            } else if self.in_session.is_none() && self.namesakes(decl, of_interface.map(|x| x.0)) {
                qualified.push(decl);
            }
        }
        let mut shown = String::new();
        // A declared type without any impl lacks one whatever its arguments.
        match self.types.as_named(ty) {
            Some((decl, _))
                if self.decls[decl].kind != DeclKind::Interface
                    && !self.answers.contains_key(&(decl, interface)) =>
            {
                self.write_module(decl, &qualified, &mut shown);
                shown.push_str(self.text(self.decls[decl].name));
            }
            _ => self.write_display(ty, &qualified, &mut shown),
        }
        let mut name = String::new();
        self.write_module(interface, &qualified, &mut name);
        name.push_str(self.text(self.decls[interface].name));
        let file = |x: String| match x.strip_prefix("std/") {
            Some(x) => x.to_string(),
            None => x,
        };
        (file(shown), file(name))
    }

    /// `ty` and the interface `bound`, as a message says that one is not the
    /// other.
    pub(crate) fn display_bound(&self, ty: TypeId, bound: TypeId) -> (String, String) {
        let Some((interface, args)) = self.types.as_named(bound) else {
            return self.display_both(ty, bound);
        };
        let (shown, mut name) = self.display_lacking(ty, interface);
        if !args.is_empty() {
            let args: Vec<String> = args.iter().map(|&x| self.display(x)).collect();
            name.push_str(&format!("<{}>", args.join(", ")));
        }
        (shown, name)
    }

    /// `interface` beside `others` in one message: with its file's name when
    /// another of them has its name.
    pub(crate) fn display_beside(&self, interface: DeclId, others: &[DeclId]) -> String {
        let of = &self.decls[interface];
        let name = self.text(of.name);
        match self.namesakes(interface, others.iter().copied()) {
            true => {
                let file = self.files[of.file].module.rsplit('/').next();
                format!("{}.{name}", file.unwrap_or_default())
            }
            false => name.to_string(),
        }
    }

    /// The name `ty` is declared by, without its arguments, or the whole of a
    /// type that has none.
    pub(crate) fn display_decl(&self, ty: TypeId) -> String {
        match self.types.as_named(ty) {
            Some((decl, _)) => self.text(self.decls[decl].name).to_string(),
            None => self.display(ty),
        }
    }

    fn write_module(&self, decl: DeclId, qualified: &[DeclId], out: &mut String) {
        if qualified.contains(&decl) {
            out.push_str(&self.files[self.decls[decl].file].module);
            out.push('.');
        }
    }

    /// Writes `ty`, with the module of each of `qualified` before its name.
    fn write_display(&self, ty: TypeId, qualified: &[DeclId], out: &mut String) {
        let list = |items: &[TypeId], separator: &str, out: &mut String| {
            for (i, &item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(separator);
                }
                self.write_display(item, qualified, out);
            }
        };
        match self.types.kind(ty) {
            TypeKind::Unknown => out.push('_'),
            TypeKind::Named(decl, args) => {
                self.write_module(*decl, qualified, out);
                out.push_str(self.text(self.decls[*decl].name));
                let shown = self.shown_args(*decl, args);
                if !shown.is_empty() {
                    out.push('<');
                    list(shown, ", ", out);
                    out.push('>');
                }
            }
            TypeKind::Tuple(items) => {
                out.push('(');
                list(items, ", ", out);
                out.push(')');
            }
            TypeKind::Record(fields) => {
                out.push('{');
                for (i, (name, ty)) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    let _ = write!(out, "{}: ", self.text(*name));
                    self.write_display(*ty, qualified, out);
                }
                out.push('}');
            }
            TypeKind::Func(f) => {
                out.push('(');
                list(&f.params, ", ", out);
                out.push_str(") -> ");
                self.write_display(f.ret, qualified, out);
            }
            TypeKind::Param(param) => out.push_str(self.text(self.types.params[*param].name)),
            TypeKind::Var(_) => out.push('_'),
            TypeKind::Partial(inner) => {
                out.push_str("Partial<");
                self.write_display(*inner, qualified, out);
                out.push('>');
            }
            TypeKind::Conjunction(items) | TypeKind::Intersection(items) => {
                list(items, " and ", out)
            }
        }
    }

    /// `args` without the last ones that are their parameters' defaults.
    fn shown_args<'a>(&self, decl: DeclId, args: &'a [TypeId]) -> &'a [TypeId] {
        let params = self.type_decl(decl).map_or(&[][..], |d| &d.params);
        let mut shown = args.len();
        while shown > 0 && shown <= params.len() {
            if self.types.params[params[shown - 1]].default != Some(args[shown - 1]) {
                break;
            }
            shown -= 1;
        }
        &args[..shown]
    }
}

struct Canonical<'a> {
    program: &'a Program,
    sources: &'a Sources,
    out: String,
    params: Vec<ParamId>,
}

impl Canonical<'_> {
    fn list(&mut self, items: &[TypeId], separator: &str) {
        for (i, &item) in items.iter().enumerate() {
            if i > 0 {
                self.out.push_str(separator);
            }
            self.ty(item);
        }
    }

    fn args(&mut self, open: char, items: &[TypeId], close: char) {
        self.out.push(open);
        self.list(items, ", ");
        self.out.push(close);
    }

    fn param(&mut self, param: ParamId) {
        if !self.params.contains(&param) {
            self.params.push(param);
        }
        let name = self.program.types.params[param].name;
        self.out.push('\'');
        self.out.push_str(self.program.text(name));
    }

    fn named(&mut self, decl: DeclId, args: &[TypeId]) {
        let known = self.program.known.item(decl);
        let of = &self.program.decls[decl];
        if of.kind == DeclKind::Interface {
            self.out.push_str("dyn ");
        }
        let bare = known.is_some_and(|item| {
            PRIMITIVES.contains(&item) || !args.is_empty() && matches!(item, Item::List | Item::Map)
        });
        if !bare {
            self.out.push_str(&self.sources[of.file].module);
            // A block's own type is told from others of its name by its place.
            if of.scope != self.program.files[of.file].scope {
                let place = format!("#{}:{}", of.pos.line, of.pos.col);
                self.out.push_str(&place);
            }
            self.out.push_str("::");
        }
        self.out.push_str(self.program.text(of.name));
        if !args.is_empty() {
            self.args('<', args, '>');
        }
    }

    fn ty(&mut self, ty: TypeId) {
        let program = self.program;
        match program.types.kind(ty) {
            TypeKind::Unknown => self.out.push('_'),
            TypeKind::Named(decl, args) => self.named(*decl, args),
            TypeKind::Tuple(items) => self.args('(', items, ')'),
            TypeKind::Record(fields) => {
                self.out.push('{');
                for (i, (name, ty)) in fields.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(", ");
                    }
                    self.out.push_str(program.text(*name));
                    self.out.push_str(": ");
                    self.ty(*ty);
                }
                self.out.push('}');
            }
            TypeKind::Func(f) => {
                self.out.push_str("fn");
                if f.defaults > 0 {
                    let _ = write!(self.out, "[{}]", f.defaults);
                }
                self.args('(', &f.params, ')');
                self.out.push_str(" -> ");
                self.ty(f.ret);
                for (i, (param, bounds)) in f.wheres.iter().enumerate() {
                    self.out.push_str(if i == 0 { " where {" } else { ", " });
                    self.param(*param);
                    self.out.push_str(": ");
                    self.list(bounds, " + ");
                }
                if !f.wheres.is_empty() {
                    self.out.push('}');
                }
            }
            TypeKind::Param(param) => self.param(*param),
            TypeKind::Var(_) => self.out.push('?'),
            TypeKind::Partial(inner) => {
                self.out.push_str("partial");
                self.args('<', &[*inner], '>');
            }
            TypeKind::Conjunction(items) => {
                self.out.push('(');
                self.list(items, " + ");
                self.out.push(')');
            }
            TypeKind::Intersection(items) => {
                self.out.push_str("\0intersection::");
                self.out.push_str(&program.display(ty));
                self.args('<', items, '>');
            }
        }
    }
}

/// A type annotation as written, on one line.
pub fn spelled(ty: &TypeExpr) -> String {
    let list = |items: &[TypeExpr], separator: &str| {
        let items: Vec<String> = items.iter().map(spelled).collect();
        items.join(separator)
    };
    match &ty.kind {
        syntax::SimpleType(x) => x.name.to_string(),
        syntax::GenericType(x) => format!("{}<{}>", x.name, list(&x.params, ", ")),
        syntax::QualifiedType(x) => format!("{}.{}", x.module, spelled(&x.member)),
        syntax::FuncType(x) => {
            let ret = x.ret.as_ref();
            let ret = ret.map_or(String::new(), |ret| format!(" -> {}", spelled(ret)));
            format!("({}){ret}", list(&x.params, ", "))
        }
        syntax::ConjunctionType(x) => list(&x.members, " and "),
        syntax::SelfType(_) => "self".to_string(),
        syntax::AnonStructType(x) => {
            let fields = x.fields.iter().map(|field| {
                let ty = field.kind.type_annotation.as_ref();
                let ty = ty.map_or(String::new(), |ty| spelled(ty));
                format!("{}: {ty}", field.kind.name)
            });
            format!("{{{}}}", fields.collect::<Vec<_>>().join(", "))
        }
        syntax::DotVariantType(x) => format!(".{}", x.name),
    }
}
