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

    /// Two types as one message shows them. Where both read the same, each
    /// name that is of two declarations has its module before it.
    pub fn display_both(&self, a: TypeId, b: TypeId) -> (String, String) {
        let shown = (self.display(a), self.display(b));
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
                if qualified.contains(decl) {
                    out.push_str(&self.files[self.decls[*decl].file].module);
                    out.push('.');
                }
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
