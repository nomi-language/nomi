//! What to say of a member that a value, a type or a file does not have: the
//! function that does what was meant, and the edit that calls it.

use nomi_syntax::ast::{self, Node, NodeId};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ParamId, TypeId};
use crate::diagnostic::{Edit, Fix};
use crate::known::Item;
use crate::names::Name;
use crate::program::{DeclKind, Meaning, Shape};
use crate::source::{starts_at, Extent};
use crate::suggest::{did_you_mean, spellings};

use super::block::ungrouped;
use super::member::tried;
use super::pattern::FieldType;
use super::syntax::path_text;
use super::Checker;

type Help = (Vec<String>, Option<Fix>);

/// The collections whose values an `Iter` function takes.
const ITERATED: [Item; 5] = [Item::List, Item::Vector, Item::Set, Item::Map, Item::Range];

/// What other languages call a test for a member.
const MEMBERSHIP: [&str; 12] = [
    "has",
    "has_key",
    "contains_key",
    "has_member",
    "includes",
    "include",
    "member",
    "is_member",
    "key_exists",
    "exists",
    "has_value",
    "contains_value",
];

/// The value a message says for `node`, which is a name or a path.
fn shown_as(node: &Node) -> String {
    path_text(ungrouped(node)).unwrap_or_else(|| "value".into())
}

/// How `owners`' function `name` is called with `value`.
fn calls(owners: &[String], name: &str, value: &Node) -> String {
    let value = shown_as(value);
    let calls = owners.iter().map(|x| format!("`{x}.{name}({value})`"));
    calls.collect::<Vec<_>>().join(" or ")
}

impl<'a> Checker<'_, 'a> {
    /// The call whose callee the node `at` is.
    fn call_of(&self, at: NodeId) -> Option<&'a ast::Call> {
        let mut found = None;
        walk(
            self.declared.sources[self.file()].tree.view(),
            &mut |_, shape| {
                if let Some(call) = cast::<ast::Call>(shape) {
                    if call.func.head.id == at {
                        found = Some(call);
                    }
                }
                found.is_none()
            },
        );
        found
    }

    /// Whether `item` is what `decl` is declared as.
    fn known_as(&self, decl: Option<DeclId>, item: Item) -> bool {
        decl.is_some_and(|x| self.declared.program.known.is(x, item))
    }

    /// The owner that the function `name` of the type `decl` is called
    /// through: the type, or the interface whose default it is.
    fn owner_of(&mut self, decl: DeclId, name: &str) -> Option<DeclId> {
        let name = self.intern(name);
        let provided = self.kept.provided.get(&(decl, name));
        let provided = provided.map_or(&[][..], Vec::as_slice);
        let written = provided.iter().any(|x| x.item.is_some());
        let first = provided.first().and_then(|x| x.interface);
        let several = provided.iter().any(|x| x.interface != first);
        let program = &self.declared.program;
        let member = |x: DeclId| program.members.get(&(x, name)).copied();
        if written {
            return Some(decl);
        }
        if let (Some(interface), false) = (first, several) {
            let of = member(interface).and_then(|x| program.member(x));
            return match of.is_some_and(|x| x.has_default) {
                true => Some(interface),
                false => Some(decl),
            };
        }
        member(decl)
            .filter(|&x| {
                matches!(
                    program.meaning(x),
                    Meaning::Member(_) | Meaning::Function(_)
                )
            })
            .map(|_| decl)
    }

    /// The function that a call `x.name(...)` on a value of `decl` means: its
    /// owner's name and its own.
    fn meant(&mut self, decl: DeclId, name: &str) -> Option<(String, String)> {
        let mut owners = vec![decl];
        if ITERATED.iter().any(|&x| self.known_as(Some(decl), x)) {
            owners.extend(self.known(Item::Iter));
        }
        for name in spellings(name) {
            for &owner in &owners {
                if let Some(owner) = self.owner_of(owner, &name) {
                    return Some((self.text(self.name_of(owner)).to_string(), name));
                }
            }
        }
        None
    }

    /// The names of the functions and variants of `decl`.
    pub(super) fn member_names(&self, decl: DeclId) -> Vec<&str> {
        let program = &self.declared.program;
        let mut names: Vec<Name> = Vec::new();
        if let Some(Shape::Enum { variants }) = program.type_decl(decl).map(|x| &x.shape) {
            names.extend(variants.iter().map(|&x| program.decls[x].name));
        }
        let own = self.kept.provided.iter().filter(|x| x.0 .0 == decl);
        names.extend(own.map(|x| x.0 .1));
        let members = program.members.iter().filter(|x| x.0 .0 == decl);
        names.extend(members.map(|x| x.0 .1));
        names.into_iter().map(|x| program.text(x)).collect()
    }

    /// The help for a field `name` that a value of `ty` does not have, where
    /// `at` reads it from `object`.
    pub(super) fn no_field_help(
        &mut self,
        (at, pos): (NodeId, Pos),
        object: &'a Node,
        ty: TypeId,
        name: &str,
        fields: &[FieldType],
    ) -> Help {
        let names = fields.iter().map(|x| self.text(x.name).to_string());
        let names: Vec<String> = names.collect();
        if let Some(base) = name
            .strip_suffix('?')
            .filter(|x| names.iter().any(|y| y == x))
        {
            let read = format!("{}.{base}", shown_as(object));
            let (help, fix) = tried(&read, starts_at(object), pos.right(name.len()));
            return (vec![help], Some(fix));
        }
        let decl = self.named(ty).map(|x| x.0);
        if self.program().as_interface(ty).is_some() || self.program().interfaces_of(ty).is_some() {
            if let Some(decl) = decl {
                return (vec![self.interface_help(decl, object, name)], None);
            }
        }
        let is_struct = matches!(self.shape_of(ty), Some(Shape::Struct { .. }));
        let is_member = MEMBERSHIP.contains(&name.trim_end_matches('?'));
        let tests = match (decl, is_struct) {
            (Some(decl), false) if is_member => self.membership(decl, name),
            _ => None,
        };
        if let Some(call) = self.call_of(at) {
            if let Some((help, fix)) = self.method_help(pos, object, decl, name, call) {
                return ([help].into_iter().chain(tests).collect(), fix);
            }
        }
        if tests.is_some() {
            return (tests.into_iter().collect(), None);
        }
        let Some(decl) = decl else {
            return (Vec::new(), None);
        };
        if !is_struct {
            let builtin = [Item::List, Item::Map, Item::Int, Item::Float, Item::Decimal];
            let builtin = builtin.into_iter();
            let mut builtin = builtin.chain([Item::String, Item::Bool, Item::Byte, Item::Unit]);
            if !builtin.any(|x| self.known_as(Some(decl), x)) {
                return (Vec::new(), None);
            }
            let Some((owner, function)) = self.meant(decl, name) else {
                return (Vec::new(), None);
            };
            let of = self.text(self.name_of(decl));
            let value = shown_as(object);
            let help = format!("a {of} has no fields: write `{owner}.{function}({value})`");
            return (vec![help], None);
        }
        let key = self.intern(name);
        let providers = self.providers(decl, key);
        if self.type_function(decl, key).is_none() && providers.is_empty() {
            let help = did_you_mean(name, names.iter().map(|x| &**x));
            return (help.into_iter().collect(), None);
        }
        let of = self.text(self.name_of(decl)).to_string();
        let mut owners = Vec::new();
        if providers.len() < 2 {
            owners.push(of.clone());
        }
        let program = &self.declared.program;
        owners.extend(
            providers
                .iter()
                .map(|&x| program.display_beside(x, &providers)),
        );
        let calls = calls(&owners, name, object);
        let help = format!("`{name}` is a function of `{of}`, not a field; call it as {calls}");
        (vec![help], None)
    }

    /// The help for a call `x.name(...)`, which no value has.
    fn method_help(
        &mut self,
        pos: Pos,
        object: &'a Node,
        decl: Option<DeclId>,
        name: &str,
        call: &'a ast::Call,
    ) -> Option<(String, Option<Fix>)> {
        let decl = decl?;
        let Some((owner, function)) = self.meant(decl, name) else {
            let of = self.text(self.name_of(decl));
            let mut help = format!(
                "Nomi has no method calls: a function on a {of} is called through its owner, \
                 `{of}.name(value, ...)`"
            );
            if let Some(x) = did_you_mean(name, self.member_names(decl)) {
                help.push_str(&format!("; {x}"));
            }
            return Some((help, None));
        };
        let value = shown_as(object);
        let (help, before) = match call.args.is_empty() {
            true => (
                format!("Nomi has no method calls: write `{owner}.{function}({value})`"),
                "",
            ),
            false => (
                format!(
                    "Nomi has no method calls: write `{owner}.{function}({value}, ...)`, with the \
                     value first"
                ),
                ", ",
            ),
        };
        let at = Extent::from(object);
        let edits = vec![
            Edit::new(at.start, at.start, format!("{owner}.{function}(")),
            Edit::new(at.end, pos.right(name.len() + 1), before.into()),
        ];
        let fix = Fix::new(format!("Call `{owner}.{function}`"), edits);
        Some((help, Some(fix)))
    }

    fn interface_help(&mut self, decl: DeclId, object: &Node, name: &str) -> String {
        let of = self.text(self.name_of(decl)).to_string();
        let key = self.intern(name);
        match self.program().members.contains_key(&(decl, key)) {
            true => {
                let calls = calls(std::slice::from_ref(&of), name, object);
                format!("`{of}` declares `fn {name}`; call it as {calls}")
            }
            false => format!(
                "an interface declares functions only; declare `fn {name}(value: self) -> ...` in \
                 '{of}' and call `{of}.{name}(value)`"
            ),
        }
    }

    /// The help for a field `name` of a value of the type parameter `param`.
    pub(super) fn param_field_help(&mut self, param: ParamId, object: &Node, name: &str) -> String {
        let key = self.intern(name);
        let bounds = self.program().types.params[param].bounds.clone();
        let mut declare: Vec<DeclId> = Vec::new();
        for bound in bounds {
            let of = self.program().as_interface(bound).map(|x| x.0);
            let has = |x: &DeclId| self.declared.program.members.contains_key(&(*x, key));
            declare.extend(of.filter(|x| has(x) && !declare.contains(x)));
        }
        let program = &self.declared.program;
        let of = program.text(program.types.params[param].name).to_string();
        let shown = declare.iter().map(|&x| program.display_beside(x, &declare));
        let shown: Vec<String> = shown.collect();
        match &shown[..] {
            [] => format!(
                "a type parameter has no fields; declare `fn {name}(value: self) -> ...` in its \
                 bound and call `{of}.{name}(value)`"
            ),
            [one] => format!(
                "`{one}` declares `fn {name}`; call it as {}",
                calls(&[of], name, object)
            ),
            several => {
                let names: Vec<String> = several.iter().map(|x| format!("`{x}`")).collect();
                format!(
                    "bounds {} each declare `fn {name}`; call it as {}",
                    names.join(" and "),
                    calls(several, name, object)
                )
            }
        }
    }

    /// How a collection is asked for a member, when `name` reads as a test
    /// for one.
    fn membership(&self, decl: DeclId, name: &str) -> Option<String> {
        let name = name.trim_end_matches('?');
        if !MEMBERSHIP.contains(&name) {
            return None;
        }
        let is = |item| self.known_as(Some(decl), item);
        let help = if is(Item::Map) && matches!(name, "has_value" | "contains_value") {
            "test a value with `v in Map.values(m)`; `k in m` tests a key"
        } else if is(Item::Map) {
            "test a key with `k in m` (it calls `Map.contains?(m, k)`); `Map.get(m, k)` gives its \
             value as an `Option`"
        } else if is(Item::Set) {
            "test membership with `x in s` (it calls `Set.contains?(s, x)`)"
        } else if is(Item::List) {
            "test membership with `x in list` (it calls `List.contains?(list, x)`)"
        } else {
            return None;
        };
        Some(help.into())
    }

    /// The help for a member `name` that the type `decl`, written as `owner`,
    /// does not have.
    pub(super) fn no_member_help(
        &mut self,
        pos: Pos,
        decl: DeclId,
        owner: &str,
        name: &str,
    ) -> Help {
        let is = |c: &Self, item| c.known_as(Some(decl), item);
        let empty = [
            (Item::Map, "write the empty map as {}"),
            (Item::Set, "write the empty set as Set[]"),
            (Item::Vector, "write the empty vector as Vector[]"),
        ];
        if matches!(name, "empty" | "new") {
            if let Some(x) = empty.iter().find(|x| is(self, x.0)) {
                return (vec![x.1.into()], None);
            }
        }
        if let Some(help) = self.membership(decl, name) {
            return (vec![help], None);
        }
        for other in spellings(name).into_iter().filter(|x| x != name) {
            let key = self.intern(&other);
            if self.type_function(decl, key).is_none() {
                continue;
            }
            let edit = Edit::new(pos, pos.right(name.len()), other.clone());
            let fix = Fix::new(format!("Write `{owner}.{other}`"), vec![edit]);
            let help = format!("did you mean `{owner}.{other}`?");
            return (vec![help], Some(fix));
        }
        let iterated = [Item::List, Item::Set, Item::Vector];
        if iterated.iter().any(|&x| is(self, x)) {
            let iter = self.known(Item::Iter);
            if iter.and_then(|x| self.owner_of(x, name)).is_some() {
                let of = self.text(self.name_of(decl));
                let help = format!(
                    "`{name}` is an `Iter` function, and works on a {of}: write \
                     `Iter.{name}(...)`"
                );
                return (vec![help], None);
            }
        }
        let help = did_you_mean(name, self.member_names(decl));
        (help.into_iter().collect(), None)
    }

    /// The help for a `name` that `file` does not declare.
    pub(super) fn no_file_member_help(&mut self, file: FileId, name: &str) -> Option<String> {
        let key = self.intern(name);
        let program = &self.declared.program;
        let scope = program.module_scope(file);
        let own = scope.names.iter().filter(|x| !x.1.imported);
        let types = own.filter_map(|(&name, x)| {
            let decl = x.target.decl()?;
            let is = program.decls[decl].kind.is_type() && program.decls[decl].file == file;
            is.then(|| (program.text(name), decl))
        });
        let mut types: Vec<(&str, DeclId)> = types.collect();
        types.sort_unstable();
        for (owner, decl) in types {
            let provided = self.kept.provided.get(&(decl, key));
            let provided = provided.map_or(&[][..], Vec::as_slice);
            let own = program.members.get(&(decl, key)).copied();
            let item = provided.iter().find_map(|x| Some((x.item?, x.interface)));
            let (member, interface) = match (item, own) {
                (Some(x), _) => x,
                (None, Some(x)) => (x, None),
                _ => continue,
            };
            if program.decls[member].kind == DeclKind::Once {
                return Some(format!(
                    "it belongs to {owner}, so read it as {owner}.{name}"
                ));
            }
            if program.decls[member].kind == DeclKind::Variant {
                continue;
            }
            return Some(match interface {
                Some(x) => {
                    let of = program.text(program.decls[x].name);
                    format!(
                        "it implements {of} for {owner}, so call it as {owner}.{name}(...) or \
                         {of}.{name}(...)"
                    )
                }
                None => format!("it belongs to {owner}, so call it as {owner}.{name}(...)"),
            });
        }
        let names = program.exported(self.declared.sources, self.file(), file);
        did_you_mean(name, names)
    }

    /// The variant of `decl` that `name`, which it does not have, is close
    /// to.
    pub(super) fn closest_variant(&self, decl: DeclId, name: &str) -> Option<String> {
        let program = &self.declared.program;
        let Shape::Enum { variants } = &program.type_decl(decl)?.shape else {
            return None;
        };
        let names = variants.iter().map(|&x| program.decls[x].name);
        did_you_mean(name, names.map(|x| program.text(x)))
    }
}
