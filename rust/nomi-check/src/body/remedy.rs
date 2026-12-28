//! What to write for a type that lacks an impl: the derive or the impl block
//! that gives it one, and who may write it.

use crate::arena::{DeclId, TypeId};
use crate::known::Item;
use crate::lack::{Asks, Lack};
use crate::program::{Member, Program, Shape};
use crate::types::{FuncType, TypeKind};

use super::operator::is_operator;
use super::Checker;

/// The most types that a hint lists as the ones that implement an interface.
const MOST_IMPLEMENTERS: usize = 4;

/// The interfaces that a `derive` writes.
const DERIVED: [Item; 8] = [
    Item::Equatable,
    Item::Hashable,
    Item::Comparable,
    Item::Debug,
    Item::Display,
    Item::ToJson,
    Item::FromJson,
    Item::Variants,
];

/// A std type that lacks a std interface on purpose, with the calls that do
/// what the impl would.
const INSTEAD: [(Item, Item, &str); 4] = [
    (
        Item::Display,
        Item::Phrase,
        "a `Phrase` is formatted for a reader: `Phrase.format(m, locale)`",
    ),
    (
        Item::Display,
        Item::Noun,
        "a `Noun` is formatted for a reader: `Localize.localize(noun, locale)`",
    ),
    (
        Item::Iter,
        Item::String,
        "a String is walked by `String.graphemes(s)`, `String.to_codepoints(s)` or \
         `String.to_bytes(s)`",
    ),
    (
        Item::Iter,
        Item::Option,
        "unwrap the Option first, or write `Option.to_list(x)` for zero or one elements",
    ),
];

impl Checker<'_, '_> {
    /// What to do about `lack`, where that is an impl to write.
    pub(super) fn remedy(&mut self, lack: &Lack) -> Option<String> {
        let (ty, interface, bound) = match lack {
            Lack::Impl {
                ty,
                interface,
                asks,
            } => {
                let known = self.program().known.item(*interface);
                let equality = matches!(known, Some(Item::Equatable | Item::Hashable));
                // A part without equality is what the hint is of.
                if equality || matches!(asks, Asks::Membership) {
                    return None;
                }
                (*ty, *interface, None)
            }
            Lack::Bound { ty, asked, .. } => {
                let (interface, args) = self.program().as_interface(*asked)?;
                let args = args.to_vec();
                (*ty, interface, Some(args))
            }
            Lack::Receiver { ty, interface, .. } | Lack::Collection { ty, interface } => {
                (*ty, *interface, Some(Vec::new()))
            }
            _ => return None,
        };
        let file = self.file();
        let of = match lack {
            Lack::Bound { asked, .. } => self.program().display_bound(ty, *asked),
            _ => self.program().display_lacking(ty, interface),
        };
        let known = self.program().known.item(interface);
        let compares = matches!(
            known,
            Some(Item::Equatable | Item::Hashable | Item::Comparable)
        );
        if compares && bound.is_some() {
            if let Some(part) = self.program().without_equality(ty, true) {
                let program = &*self.declared.program;
                let what = program.unequal(part).0;
                return Some(match part == ty {
                    true => format!("{what} has no equality"),
                    false => format!(
                        "`{}` holds `{}`, and {what} has no equality",
                        of.0,
                        program.display(part)
                    ),
                });
            }
        }
        let program = &*self.declared.program;
        let (shown, name) = (&of.0, &of.1);
        let decl = program.types.as_named(ty).map(|x| x.0)?;
        let sources = self.declared.sources;
        let owner = |x: DeclId| &*sources[program.decls[x].file].package;
        let here = &*sources[file].package;
        if owner(decl) != here && owner(interface) != here {
            let of = program.known.item(decl);
            let mut instead = INSTEAD.iter();
            let instead = instead.find(|x| known == Some(x.0) && of == Some(x.1));
            return Some(match instead {
                Some(x) => x.2.to_string(),
                None => {
                    // A file's name before the type's is for two of one name.
                    let ty = match shown.rsplit_once('.') {
                        Some((_, name)) if bound.is_none() && !shown.contains('<') => name,
                        _ => shown,
                    };
                    let owners = (owner(decl), owner(interface));
                    program.others_only(ty, interface, owners, bound.is_some())
                }
            });
        }
        if program.in_a_body(decl) {
            return Some(format!(
                "`{shown}` is declared inside a body, where it can have no impl or derive; \
                 declare it at module level to give it an impl of `{name}`"
            ));
        }
        if program.in_a_body(interface) {
            return Some(format!(
                "`{name}` is declared inside a body, where no impl can name it; declare it at \
                 module level to write an `impl {name} for {shown}` block"
            ));
        }
        let params = program.type_decl(interface).map(|x| x.params.clone());
        let params = params.unwrap_or_default();
        let params = params.iter().map(|&x| program.types.params[x].name);
        let params: Vec<&str> = params.map(|x| program.text(x)).collect();
        let args = match params.is_empty() || name.contains('<') {
            true => String::new(),
            false => format!("<{}>", params.join(", ")),
        };
        let mut write = format!("write an `impl {name}{args} for {shown}` block");
        if known.is_some_and(is_operator) {
            let member = program.functions_of(interface).next();
            let member = member.map_or("", |x| program.text(program.decls[x].name));
            return Some(format!(
                "{write} with `fn {member}(lhs: {shown}, rhs: Rhs) -> Out`"
            ));
        }
        let derived = known.filter(|x| DERIVED.contains(x) && owner(decl) == here);
        let derived = derived.map(|_| {
            let of = program.decls[decl].file;
            let at = match of == file {
                true => String::new(),
                false => format!(" in `{}`", sources[of].file_name()),
            };
            format!("add `derive {name}` to `{shown}`{at} or ")
        });
        if let Some(args) = bound {
            let asked = self.asked_functions(interface, ty, &args);
            if !asked.is_empty() {
                write.push_str(&format!(" with `{}`", asked.join("` and `")));
            }
        }
        Some(derived.unwrap_or_default() + &write)
    }

    /// The functions that an impl of `interface` for `ty` has to write.
    fn asked_functions(&mut self, interface: DeclId, ty: TypeId, args: &[TypeId]) -> Vec<String> {
        let members: Vec<DeclId> = self.program().functions_of(interface).collect();
        let mut out = Vec::new();
        for decl in members {
            let Some(member) = self.program().member(decl).cloned() else {
                continue;
            };
            if member.has_default || member.host {
                continue;
            }
            let has = self.declared.member_type(interface, &member, ty, args);
            let program = &*self.declared.program;
            if let Some(has) = has.and_then(|x| program.types.as_func(x)) {
                out.push(program.signature(decl, &member, has));
            }
        }
        out
    }
}

impl Program {
    /// Whether a body declares `decl`.
    fn in_a_body(&self, decl: DeclId) -> bool {
        let of = &self.decls[decl];
        of.scope != self.files[of.file].scope
    }

    fn functions_of(&self, interface: DeclId) -> impl Iterator<Item = DeclId> + '_ {
        let members = match self.type_decl(interface).map(|x| &x.shape) {
            Some(Shape::Interface { members, .. }) => &members[..],
            _ => &[],
        };
        members.iter().copied()
    }

    /// What is said of a type and an interface that this package declares
    /// neither of. `list` says to name the types that do implement it, when
    /// they are few.
    fn others_only(
        &self,
        ty: &str,
        interface: DeclId,
        (of_type, of_it): (&str, &str),
        list: bool,
    ) -> String {
        let named = |x: &str| match x {
            "std" => "std".to_string(),
            _ => format!("package `{x}`"),
        };
        let who = match (of_type, of_it) {
            (x, y) if x == y || y == "std" => named(x),
            ("std", y) => named(y),
            (x, y) => format!("{} or {}", named(x), named(y)),
        };
        let name = self.text(self.decls[interface].name);
        let head = format!("only {who} can implement `{name}` for `{ty}`");
        let answers = self.answers.keys().filter(|x| x.1 == interface);
        let mut types: Vec<&str> = answers.map(|x| self.text(self.decls[x.0].name)).collect();
        types.sort_unstable();
        types.dedup();
        let types: Vec<String> = types.iter().map(|x| format!("`{x}`")).collect();
        match types.split_last() {
            Some((one, [])) if list => format!("{head}; only {one} implements it"),
            Some((last, before)) if list && types.len() <= MOST_IMPLEMENTERS => {
                format!("{head}; {} and {last} implement it", before.join(", "))
            }
            _ => format!("{head}; wrap it in a type of your own that implements `{name}`"),
        }
    }

    /// The function `decl` of an interface, of type `ty`, as an impl writes
    /// it: `fn add(lhs: Day, rhs: Days) -> Day`.
    pub(super) fn signature(&self, decl: DeclId, member: &Member, ty: &FuncType) -> String {
        let params = ty.params.iter().zip(&member.param_names);
        let params: Vec<String> = params
            .map(|(&ty, name)| match name {
                Some(name) => format!("{}: {}", self.text(*name), self.display(ty)),
                None => self.display(ty),
            })
            .collect();
        let name = self.text(self.decls[decl].name);
        let mut out = format!("fn {name}({})", params.join(", "));
        let unit = match self.types.kind(ty.ret) {
            TypeKind::Named(x, _) => self.known.is(*x, Item::Unit),
            _ => false,
        };
        if !unit {
            out.push_str(&format!(" -> {}", self.display(ty.ret)));
        }
        out
    }
}
