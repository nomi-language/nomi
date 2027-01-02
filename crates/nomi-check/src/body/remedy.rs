//! What to write for a type that lacks an impl: the derive or the impl block
//! that gives it one, and who may write it.

use crate::arena::{DeclId, TypeId};
use crate::infer::Mode;
use crate::known::Item;
use crate::lack::{Asks, Lack};
use crate::misfit::article;
use crate::names::Name;
use crate::program::{Member, Program, Shape};
use crate::types::{FuncType, TypeKind};
use crate::unproven::Ruled;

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

/// The interfaces that a tuple has through its elements, which an anonymous
/// struct has too.
const BY_PARTS: [Item; 4] = [
    Item::Equatable,
    Item::Hashable,
    Item::Comparable,
    Item::Display,
];

const NO_JSON_TUPLE: &str =
    "a tuple implements neither `ToJson` nor `FromJson`, since JSON has no \
                             tuple; use an anonymous struct, `{a: Int, b: String}`, or a list";

const JSON_KEYS: &str = "std implements `ToJson` and `FromJson` for `Map<String, V>` alone, since \
                         a JSON object's keys are strings; key the map by String";

impl Checker<'_, '_> {
    /// What to do about `lack`, where that is an impl to write.
    pub(super) fn remedy(&mut self, lack: &Lack) -> Option<String> {
        match lack {
            Lack::Impl {
                ty,
                interface,
                asks,
                ..
            } => self.impl_help(*ty, *interface, asks),
            Lack::Bound { ty, asked, has, .. } | Lack::Arguments { ty, asked, has, .. }
                if !has.is_empty() =>
            {
                let program = &self.declared.program;
                let shown = program.beside_impls(lack);
                let has = &shown[shown.len() - has.len()..];
                let has: Vec<String> = has.iter().map(|x| format!("`{x}`")).collect();
                let has = has.join(" and ");
                let args = program.types.as_named(*asked).map_or(&[][..], |x| x.1);
                let of_number = |x: &TypeId| {
                    let numbers = [Item::Int, Item::Float, Item::Decimal];
                    numbers.into_iter().any(|of| program.is_item(*x, of))
                };
                let never = match args.iter().any(of_number) {
                    true => "; Int, Float and Decimal never convert implicitly",
                    false => "",
                };
                Some(format!(
                    "`{}` implements {has}{never}",
                    program.display(*ty)
                ))
            }
            Lack::Bound { ty, asked, .. }
            | Lack::Alias {
                ty, bound: asked, ..
            } => self.bound_help(*ty, *asked, false),
            Lack::Receiver { ty, interface, .. } | Lack::Collection { ty, interface } => {
                let asked = self.program().types.named(*interface, &[]);
                self.bound_help(*ty, asked, false)
            }
            Lack::Function { asks, .. } => self.by_hand(Item::Display, asks.as_ref()?),
            Lack::Order { asks, .. } => self.by_hand(Item::Comparable, asks.as_ref()?),
            Lack::MakesBase { ty, .. } => Some(self.make_base(*ty)),
            _ => None,
        }
    }

    /// What to write in place of a derive that a part keeps from being one.
    fn by_hand(&self, interface: Item, asks: &Asks) -> Option<String> {
        let Asks::Derive { ty, .. } = asks else {
            return None;
        };
        let interface = self.text(self.name_of(self.known(interface)?));
        let ty = self.text(*ty);
        Some(format!(
            "write an `impl {interface} for {ty}` that leaves the field out"
        ))
    }

    /// How a value of a subtype is made by an interface of its base.
    fn make_base(&mut self, ty: TypeId) -> String {
        let base = self.program().subtype_base(ty);
        let base = self.program().display(base);
        let make = format!("make {} {base}", article(&base));
        let of = Ruled::new(&self.declared.program, ty);
        match self.kind(ty) {
            TypeKind::Intersection(_) => {
                format!(
                    "{make} and test it with a pattern for each of {}",
                    of.over()
                )
            }
            _ => format!(
                "{make} and check it with `{}.option_from(...)`, which is `Some` {}",
                of.name,
                of.some_when()
            ),
        }
    }

    /// Whether no impl can give `ty` the interface `known`, one of equality.
    pub(super) fn cannot_have(&mut self, ty: TypeId, known: Option<Item>) -> bool {
        match known {
            Some(Item::Equatable) => self.program().without_equality(ty, false).is_some(),
            Some(Item::Hashable) => self.program().without_hash(ty, false).is_some(),
            _ => false,
        }
    }

    /// What to do about a `ty` that a use, and not a bound, asks for
    /// `interface`.
    fn impl_help(&mut self, ty: TypeId, interface: DeclId, asks: &Asks) -> Option<String> {
        let known = self.program().known.item(interface);
        let derives = matches!(asks, Asks::Derive { .. });
        if derives && matches!(known, Some(Item::ToJson | Item::FromJson)) {
            match self.kind(ty) {
                TypeKind::Tuple(_) => return Some(NO_JSON_TUPLE.into()),
                _ if self.is(Some(ty), Item::Map) => return Some(JSON_KEYS.into()),
                _ => {}
            }
        }
        if self.cannot_have(ty, known) {
            let asked = self.program().types.named(interface, &[]);
            let help = self.bound_help(ty, asked, false)?;
            let write = self.by_hand(known?, asks);
            return Some(match write {
                Some(write) => format!("{help}; {write}"),
                None => help,
            });
        }
        let of = self.program().display_lacking(ty, interface);
        let equality = matches!(known, Some(Item::Equatable | Item::Hashable));
        if !equality {
            return self.block_help(ty, interface, of, None);
        }
        let program = &mut self.declared.program;
        let decl = program.types.as_named(ty)?.0;
        if program.in_a_body(decl) {
            return self.block_help(ty, interface, of, None);
        }
        let holds = match program.without_equality(ty, true).filter(|_| derives) {
            Some(part) => {
                let what = program.unequal(part).0;
                format!("`{}`, {what}", program.display(part))
            }
            None => "a function, an Iter or a handle to running state".into(),
        };
        let (shown, name) = of;
        Some(format!(
            "`{shown}` holds {holds}, which has no equality; write an `impl {name} for {shown}` \
             block that leaves it out"
        ))
    }

    /// What to do about a `ty` that is not the interface `asked`. `value` is
    /// whether it is to be a value of the interface, which holds only what
    /// has an impl of its own.
    pub(super) fn bound_help(&mut self, ty: TypeId, asked: TypeId, value: bool) -> Option<String> {
        let ty = self.resolved(ty);
        let (interface, args) = self.program().as_interface(asked)?;
        let known = self.program().known.item(interface);
        let base = self.base(ty);
        if self.program().lacks_impl(ty, interface) && self.implements(base, interface) {
            return Some(self.make_base(ty));
        }
        if known == Some(Item::FromJson) {
            if let Some(help) = self.read_as_base(ty, asked) {
                return Some(help);
            }
        }
        if let Some(Item::Struct | Item::DistinctInterface) = known {
            return Some(self.no_impl_of(asked, args.first().copied()));
        }
        if base != ty {
            let help = self.bound_help(base, asked, value)?;
            return Some(format!(
                "`{}` has the impls of {}, and none of its own: {help}",
                self.program().display(ty),
                self.program().display(base)
            ));
        }
        let mut of = self.program().display_bound(ty, asked);
        let name = self.program().display(ty);
        if value {
            of.0.clone_from(&name);
        }
        let is_func = matches!(self.kind(ty), TypeKind::Func(_));
        if is_func && known == Some(Item::Display) {
            return Some("a function value has no `Display`".into());
        }
        let compares = matches!(
            known,
            Some(Item::Equatable | Item::Hashable | Item::Comparable)
        );
        if compares {
            if let Some(part) = self.program().without_equality(ty, true) {
                let program = &self.declared.program;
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
        if known == Some(Item::Hashable) {
            if let Some(part) = self.program().without_hash(ty, true) {
                return Some(self.write_hash(ty, part, &of.0));
            }
        }
        if let Some(help) = self.shape_help(ty, asked, value) {
            return Some(help);
        }
        if let Some(part) = self.part_lacking(ty, asked) {
            let shown = self.program().display(part);
            let help = self.bound_help(part, asked, value).unwrap_or_default();
            let interface = self.text(self.name_of(interface));
            return Some(format!(
                "`{name}` is {interface} when `{shown}` is, and `{shown}` is not: {help}"
            ));
        }
        self.block_help(ty, interface, of, Some(args))
    }

    /// Which types are `asked`, a built-in interface that no impl is written
    /// of: each struct, or each type over `inner`.
    fn no_impl_of(&mut self, asked: TypeId, inner: Option<TypeId>) -> String {
        let which = match inner {
            Some(inner) => {
                let inner = self.program().display(inner);
                format!("each type over {inner}, such as `type Name {inner} end`,")
            }
            None => "each struct, named or anonymous,".to_string(),
        };
        let asked = self.program().display(asked);
        format!("{which} is a {asked}, and no impl makes another type one")
    }

    /// The call that does what an impl of the std interface `known` for `ty`
    /// would.
    fn instead(&self, ty: TypeId, known: Option<Item>) -> Option<&'static str> {
        let program = &self.declared.program;
        let of = program.known.item(program.types.as_named(ty)?.0);
        let mut instead = INSTEAD.iter();
        let found = instead.find(|x| known == Some(x.0) && of == Some(x.1));
        found.map(|x| x.2)
    }

    /// How to read a `ty` that holds a subtype, which an impl for each of its
    /// types would read as its base.
    fn read_as_base(&mut self, ty: TypeId, asked: TypeId) -> Option<String> {
        let mut subtype = None;
        let erased = self.erased(ty, &mut subtype);
        let subtype = subtype?;
        if !self.meets(erased, asked) {
            return None;
        }
        let check = match self.kind(subtype) {
            TypeKind::Intersection(_) => {
                let of = Ruled::new(&self.declared.program, subtype);
                format!("a pattern for each of {}", of.over())
            }
            _ => format!(
                "`{}.option_from(...)`",
                self.program().display_decl(subtype)
            ),
        };
        let program = &self.declared.program;
        let interface = program.display(asked);
        Some(format!(
            "{} is read through an impl of {interface} that one generic type's instances share, \
             which would read {} as its base; read {} and check the value with {check}",
            program.display(ty),
            program.display(subtype),
            program.display(erased)
        ))
    }

    /// `ty` with the base of each subtype in its place, and the first of
    /// them.
    fn erased(&mut self, ty: TypeId, first: &mut Option<TypeId>) -> TypeId {
        let ty = self.resolved(ty);
        if self.program().is_subtype(ty) {
            first.get_or_insert(ty);
            let base = self.base(ty);
            return self.erased(base, first);
        }
        let kind = match self.kind(ty).clone() {
            TypeKind::Named(decl, args) => {
                let args = args.iter().map(|&x| self.erased(x, first)).collect();
                TypeKind::Named(decl, args)
            }
            TypeKind::Tuple(items) => {
                TypeKind::Tuple(items.iter().map(|&x| self.erased(x, first)).collect())
            }
            TypeKind::Record(fields) => {
                let fields = fields.iter().map(|x| (x.0, self.erased(x.1, first)));
                TypeKind::Record(fields.collect())
            }
            _ => return ty,
        };
        self.program().types.intern(kind)
    }

    /// The `Hashable` to write for `part`, which `ty` is or holds and which
    /// writes an `Equatable` of its own.
    fn write_hash(&mut self, ty: TypeId, part: TypeId, shown: &str) -> String {
        let program = &self.declared.program;
        let held = program.display(part);
        let who = match part == ty {
            true => format!("`{shown}` has"),
            false => format!("`{shown}` holds `{held}`, which has"),
        };
        let has = program.own_equality(part).has();
        format!("{who} {has}; {}", self.own_hash(part))
    }

    /// What to write for `ty` to have a hash, or who can: it writes an
    /// `Equatable` of its own.
    pub(super) fn own_hash(&mut self, ty: TypeId) -> String {
        let equatable = self.known(Item::Equatable);
        let written = equatable.and_then(|x| self.impls_for(x, ty).first().map(|x| x.0));
        let program = &self.declared.program;
        let decl = program.types.as_named(ty).map(|x| x.0);
        let receiver = written.and_then(|x| program.head(x)).map(|x| x.receiver);
        let name = program.display(receiver.unwrap_or(ty));
        let sources = self.declared.sources;
        let package = |x: DeclId| &*sources[program.decls[x].file].package;
        let owner = decl.map_or("std", package);
        if owner != &*sources[self.file()].package {
            let hashable = self.known(Item::Hashable);
            let help = hashable.map(|x| program.others_only(&name, x, (owner, "std"), true));
            return help.unwrap_or_default();
        }
        let place = if program.own_equality(ty).derives_hash {
            ", in place of the derive"
        } else {
            ""
        };
        format!(
            "write `impl Hashable for {name}` whose `hash` reads only what `equal?` compares{place}"
        )
    }

    /// What is said of a tuple, an anonymous struct or a function, which no
    /// impl can be written for.
    fn shape_help(&mut self, ty: TypeId, asked: TypeId, value: bool) -> Option<String> {
        let interface = self.program().as_interface(asked)?.0;
        let known = self.program().known.item(interface);
        let name = self.program().display(ty);
        let interface: Box<str> = self.text(self.name_of(interface)).into();
        let (parts, kind, part, has) = match self.kind(ty).clone() {
            TypeKind::Tuple(items) => (
                items.to_vec(),
                "a tuple",
                "element",
                "Equatable, Hashable, Comparable and Display",
            ),
            TypeKind::Record(_) if known == Some(Item::Comparable) => return None,
            TypeKind::Record(fields) => {
                if known == Some(Item::ParseFields) {
                    if let Some(unread) = self.unread_field(&fields) {
                        return Some(format!(
                            "`{name}` is read from text and written as text field by field, so \
                             {unread}"
                        ));
                    }
                }
                (
                    fields.iter().map(|x| x.1).collect(),
                    "an anonymous struct",
                    "field",
                    "Struct, and Equatable, Hashable, Display, ToJson and FromJson",
                )
            }
            TypeKind::Func(_) => {
                return Some(format!(
                    "a function value implements no interface but Debug; pass a value of a type \
                     that implements `{interface}`"
                ))
            }
            _ => return None,
        };
        let json = part == "field" && matches!(known, Some(Item::ToJson | Item::FromJson));
        if !json && !known.is_some_and(|x| BY_PARTS.contains(&x)) {
            return Some(format!(
                "no impl can be written for {kind}, which implements only {has}, each when every \
                 {part} does; declare a struct of your own that implements `{interface}`"
            ));
        }
        for of in parts {
            let meets = match value {
                true => self.would(Mode::Assign, asked, of),
                false => self.meets(of, asked),
            };
            if !meets {
                let shown = self.program().display(of);
                let help = self.bound_help(of, asked, value).unwrap_or_default();
                let when = match known {
                    Some(Item::Display) => format!("each part is, and `{shown}` is not"),
                    _ => format!("each {part} is, and `{shown}` is not"),
                };
                return Some(format!("`{name}` is {interface} when {when}: {help}"));
            }
        }
        None
    }

    /// The first of `fields`, those of a record, that no text can say.
    pub(super) fn unread_field(&mut self, fields: &[(Name, TypeId)]) -> Option<String> {
        let needs = [Item::Parse, Item::Display];
        for &(field, ty) in fields {
            for need in needs {
                let interface = self.known(need)?;
                // A route reads a subtype as its base, and checks its rule.
                let bases = self.program().ancestors(ty);
                let mut read = bases.into_iter().chain([ty]);
                if !read.any(|x| self.implements(x, interface)) {
                    let program = &self.declared.program;
                    return Some(format!(
                        "each field's type implements `Parse` and `Display`, and `{}`, the type \
                         of `{}`, does not implement `{}`",
                        program.display(ty),
                        program.text(field),
                        program.text(program.decls[interface].name)
                    ));
                }
            }
        }
        None
    }

    /// The type argument that keeps `ty` from being `asked` as its impl asks
    /// the same interface of it.
    fn part_lacking(&mut self, ty: TypeId, asked: TypeId) -> Option<TypeId> {
        let interface = self.program().as_interface(asked)?.0;
        self.named(ty)?;
        let infer = &mut self.body.infer;
        let found = infer.candidates(&mut self.declared.program, interface, ty);
        let [only] = &found[..] else {
            return None;
        };
        let before = self.body.infer.snapshot();
        self.unify(Mode::Same, only.receiver, ty);
        let params = self.program().head(only.by).map(|x| x.params.clone());
        let mut asks = Vec::new();
        for (param, &var) in params.unwrap_or_default().into_iter().zip(&only.vars) {
            let part = self.resolved(var);
            for bound in self.program().types.params[param].bounds.clone() {
                let of = self.program().as_interface(bound).map(|x| x.0);
                let name = self.program().types.params[param].name;
                if of == Some(interface) {
                    asks.push((name, part));
                }
            }
        }
        self.body.infer.rollback(before);
        asks.sort_by_key(|x| self.text(x.0).to_string());
        let mut asks = asks.into_iter();
        asks.find(|x| !self.meets(x.1, asked)).map(|x| x.1)
    }

    /// The derive or the impl block that gives `ty` its `interface`, or who
    /// may write that. `shown` is how the two are written, and `bound` the
    /// arguments a bound says for the interface.
    fn block_help(
        &mut self,
        ty: TypeId,
        interface: DeclId,
        shown: (String, String),
        bound: Option<Vec<TypeId>>,
    ) -> Option<String> {
        let file = self.file();
        let known = self.program().known.item(interface);
        let program = &self.declared.program;
        let (shown, name) = (&shown.0, &shown.1);
        let decl = program.types.as_named(ty).map(|x| x.0);
        let sources = self.declared.sources;
        let package = |x: DeclId| &*sources[program.decls[x].file].package;
        let owner = decl.map_or("std", package);
        let here = &*sources[file].package;
        // A list's and a map's missing operator is offered as an impl that only
        // std may write.
        let of = decl.and_then(|x| program.known.item(x));
        let builtin = bound.is_none() && matches!(of, Some(Item::List | Item::Map));
        if owner != here && package(interface) != here && !builtin {
            return Some(match self.instead(ty, known) {
                Some(help) => help.to_string(),
                None => {
                    // A file's name before the type's is for two of one name.
                    let ty = match decl {
                        Some(x) if bound.is_none() && !shown.contains('<') => {
                            program.text(program.decls[x].name)
                        }
                        _ => shown,
                    };
                    let owners = (owner, package(interface));
                    program.others_only(ty, interface, owners, bound.is_some())
                }
            });
        }
        let in_a_body = decl.is_some_and(|x| program.in_a_body(x));
        if in_a_body && !(bound.is_some() && program.in_a_body(interface)) {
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
        if let Some((name, _)) = name
            .split_once('<')
            .filter(|_| known.is_some_and(is_operator))
        {
            let bare = (shown.clone(), name.to_string());
            return self.block_help(ty, interface, bare, None);
        }
        let mut write = format!("write an `impl {name}{args} for {shown}` block");
        if known.is_some_and(is_operator) {
            let member = program.functions_of(interface).next();
            let member = member.map_or("", |x| program.text(program.decls[x].name));
            return Some(format!(
                "{write} with `fn {member}(lhs: {shown}, rhs: Rhs) -> Out`"
            ));
        }
        let derived = known.filter(|x| DERIVED.contains(x) && owner == here);
        let derived = derived.and(decl).map(|decl| {
            let of = program.decls[decl].file;
            let at = match of == file {
                true => String::new(),
                // It is all one text to who typed it.
                false if sources.are_one(of, file) => String::new(),
                false => format!(" in `{}`", sources[of].file_name()),
            };
            format!("add `derive {name}` to `{shown}`{at} or ")
        });
        if let Some(args) = bound {
            let asked = self.asked_functions(interface, (ty, shown), &args);
            if !asked.is_empty() {
                write.push_str(&format!(" with `{}`", asked.join("` and `")));
            }
        }
        Some(derived.unwrap_or_default() + &write)
    }

    /// The functions that an impl of `interface` for `ty` has to write.
    /// `ty` is with how the help shows it.
    fn asked_functions(
        &mut self,
        interface: DeclId,
        (ty, shown): (TypeId, &str),
        args: &[TypeId],
    ) -> Vec<String> {
        let members: Vec<DeclId> = self.program().functions_of(interface).collect();
        let mut out = Vec::new();
        let bound = self.program().types.named(interface, args);
        for decl in members {
            let Some(member) = self.program().member(decl).cloned() else {
                continue;
            };
            if member.has_default || member.host {
                continue;
            }
            let has = self.declared.member_type(interface, &member, ty, args);
            let program = &self.declared.program;
            if let Some(has) = has.and_then(|x| program.types.as_func(x)) {
                let shown = |x| match program.display(ty) == shown {
                    true => program.display(x),
                    false => program.display_in_bound(x, ty, bound),
                };
                out.push(program.signature(decl, &member, has, shown));
            }
        }
        out
    }
}

impl Program {
    /// What a bound asks for, the bound and what the type has in place of it,
    /// as the one message shows them, or what a call does and what the type
    /// has. Nothing for a type that has no impl.
    pub(crate) fn beside_impls(&self, lack: &Lack) -> Vec<String> {
        match lack {
            Lack::Bound {
                asked, bound, has, ..
            } if !has.is_empty() => {
                let all: Vec<TypeId> = [&[*asked, *bound], &has[..]].concat();
                self.display_distinct(&all, &[])
            }
            Lack::Arguments { asked, has, .. } => {
                let all: Vec<TypeId> = [&[*asked], &has[..]].concat();
                self.display_distinct(&all, &[])
            }
            _ => Vec::new(),
        }
    }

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
    pub(super) fn signature(
        &self,
        decl: DeclId,
        member: &Member,
        ty: &FuncType,
        shown: impl Fn(TypeId) -> String,
    ) -> String {
        let params = ty.params.iter().zip(&member.param_names);
        let params: Vec<String> = params
            .map(|(&ty, name)| match name {
                Some(name) => format!("{}: {}", self.text(*name), shown(ty)),
                None => shown(ty),
            })
            .collect();
        let name = self.text(self.decls[decl].name);
        let mut out = format!("fn {name}({})", params.join(", "));
        let unit = match self.types.kind(ty.ret) {
            TypeKind::Named(x, _) => self.known.is(*x, Item::Unit),
            _ => false,
        };
        if !unit {
            out.push_str(&format!(" -> {}", shown(ty.ret)));
        }
        out
    }
}
