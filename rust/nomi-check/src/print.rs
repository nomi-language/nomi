//! Types as text.
//!
//! There are two spellings. [`Program::canonical`] says exactly which type it
//! is, with the module each name comes from; it is what the compiler's
//! exports compare. [`Program::display`] is what a message shows a reader.

use std::fmt::Write;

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
        self.write_display(ty, &mut out);
        out
    }

    fn write_display(&self, ty: TypeId, out: &mut String) {
        let list = |items: &[TypeId], separator: &str, out: &mut String| {
            for (i, &item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(separator);
                }
                self.write_display(item, out);
            }
        };
        match self.types.kind(ty) {
            TypeKind::Unknown => out.push('_'),
            TypeKind::Named(decl, args) => {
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
                    self.write_display(*ty, out);
                }
                out.push('}');
            }
            TypeKind::Func(f) => {
                out.push('(');
                list(&f.params, ", ", out);
                out.push_str(") -> ");
                self.write_display(f.ret, out);
            }
            TypeKind::Param(param) => out.push_str(self.text(self.types.params[*param].name)),
            TypeKind::Var(_) => out.push('_'),
            TypeKind::Partial(inner) => {
                out.push_str("Partial<");
                self.write_display(*inner, out);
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
                let names: Vec<String> = items.iter().map(|&x| program.display(x)).collect();
                self.out.push_str(&names.join(" and "));
            }
        }
    }
}
