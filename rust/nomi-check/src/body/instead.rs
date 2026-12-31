//! What to write instead of a name that stands for something else than its
//! place takes: a type's name that is called or passed, a variant whose enum
//! nothing says, and a name in a test that is bound and not compared.

use nomi_syntax::ast::{Node, NodeKind, StringPart};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, TypeId};
use crate::diagnostic::{Asked, Diagnostic, Problem};
use crate::elaborate::{Step, StepKind};
use crate::known::Item;
use crate::names::Name;
use crate::program::{DeclKind, Meaning, Shape};

use super::block::ungrouped;
use super::names::Found;
use super::pattern::last_name;
use super::syntax::{pattern_text, patterns_in, Bound};
use super::{Checker, Ty};

/// What a pattern that may fail to match is compared with.
#[derive(Clone, Copy)]
pub(super) struct Compared<'a> {
    /// The value, where the pattern is beside it.
    pub value: Option<&'a Node>,
    /// Whether a `when` may follow the pattern.
    pub guarded: bool,
}

/// Whether the name at `pos` in `pattern` is written after an `as`.
fn named_by_as(pattern: &Node, pos: Pos) -> bool {
    let here = matches!(&pattern.kind, NodeKind::AsPattern(x) if x.name_pos == pos);
    here || patterns_in(pattern).iter().any(|x| named_by_as(x, pos))
}

/// How to compare with the `once` that `of`, in `pattern`, names.
pub(super) fn compare_with(pattern: &Node, of: &Bound<'_>, with: Compared<'_>) -> String {
    let name = of.name;
    let whole = matches!(pattern.kind, NodeKind::IdentPattern(_));
    let subject = match with.value.map(|x| &x.kind) {
        Some(NodeKind::Ident(x)) if whole => &*x.name,
        _ => "value",
    };
    let other = if subject == name { "v" } else { subject };
    match (with.guarded, whole) {
        (true, true) => {
            format!("to compare with it, write `{other} when {other} == {name}`")
        }
        (true, false) => {
            format!("to compare with it, bind `{other}` here and add `when {other} == {name}`")
        }
        (false, _) => {
            format!("to compare with it, bind `{other}` here and compare `{other} == {name}`")
        }
    }
}

impl<'a> Checker<'_, 'a> {
    /// What to write where `value is pattern` binds `of`.
    pub(super) fn instead_of_is(
        &mut self,
        value: &Node,
        pattern: &Node,
        of: &Bound<'_>,
    ) -> Vec<String> {
        let (name, value) = (of.name, self.written(value));
        if let NodeKind::IdentPattern(_) = &pattern.kind {
            return vec![format!(
                "to compare the value with `{name}`, write `{value} == {name}`"
            )];
        }
        let test = match named_by_as(pattern, of.pos) {
            true => format!("to test only, remove `as {name}`"),
            false => format!("to test only, write `_` where `{name}` is"),
        };
        let pattern = pattern_text(pattern);
        vec![
            format!("to use `{name}`, match with `if {pattern} = {value} then`"),
            test,
        ]
    }

    /// What to write for `if name = value`, which binds a new `name`, where
    /// one of the type `ty` is in scope. It is asked before the pattern is
    /// checked.
    pub(super) fn instead_of_binding(&mut self, pattern: &Node, ty: Ty) -> Option<String> {
        let NodeKind::IdentPattern(x) = &pattern.kind else {
            return None;
        };
        let name = &x.name;
        let had = match self.find(name)? {
            Found::Local(local) => self.program().locals[local].ty,
            Found::Decl(decl) => match *self.program().meaning(decl) {
                Meaning::Once(ty) => Some(ty),
                _ => None,
            },
            Found::Module(_) | Found::Directory(_) | Found::Unresolved => None,
        };
        (self.resolved(had?) == self.resolved(ty?)).then(|| {
            format!(
                "`if {name} = ...` binds a new `{name}`; to compare the existing `{name}` with \
                 the value, write `if {name} == ...`"
            )
        })
    }

    /// What to write where `pattern = value` may not match, for a value of
    /// `ty`.
    pub(super) fn instead_of_failing(
        &mut self,
        pattern: &Node,
        value: &Node,
        ty: TypeId,
    ) -> Option<String> {
        let mut inner = pattern;
        while let NodeKind::AsPattern(x) = &inner.kind {
            inner = &x.pattern;
        }
        match &inner.kind {
            NodeKind::MapPattern(_) => {
                return Some(
                    "a map pattern does not match a map that lacks one of its keys. Handle a \
                     missing key with `else`, or read one key with `Map.get`, which returns an \
                     `Option`"
                        .into(),
                );
            }
            NodeKind::ListPattern(_) if self.is(Some(ty), Item::Set) => {
                return Some(
                    "a set pattern does not match a set that lacks one of its elements. Handle \
                     that with `else`, or test one element with `Set.contains?`"
                        .into(),
                );
            }
            _ => {}
        }
        let NodeKind::EnumPattern(x) = &pattern.kind else {
            return None;
        };
        let (variant, name) = (last_name(&x.variant), &x.binding);
        if name.is_empty() {
            return None;
        }
        let (of, missed, other) = match variant {
            "Ok" if self.is(Some(ty), Item::Result) => ("Result", "an `Err`", "`Err`"),
            "Some" if self.is(Some(ty), Item::Option) => ("Option", "`None`", "`None`"),
            _ => return None,
        };
        let write = match &ungrouped(value).kind {
            NodeKind::Binary(x) if x.op.0 == "|>" => {
                format!("write `{name} = ...` and put `try` in front of the pipe's last stage")
            }
            _ => format!("write `{name} = try ...`"),
        };
        Some(format!(
            "`{variant}({name})` does not match {missed}. To unwrap the `{of}` and return early \
             on {other}, {write}"
        ))
    }

    /// What to write for `Name(args)`, where `decl` is a type that has no
    /// call form and `name` is how it is written.
    pub(super) fn instead_of_call(
        &mut self,
        (decl, ty): (DeclId, TypeId),
        name: &str,
        args: &[&'a Node],
    ) -> Option<String> {
        if let Some(help) = self.opaque_help(ty) {
            return Some(help);
        }
        let mut from = None;
        if let [arg] = args {
            let have = self.type_at(arg).map(|x| self.resolved(x));
            if let Some(help) = have.and_then(|x| self.taken_apart(x, arg)) {
                return Some(help);
            }
            from = have;
        }
        let converts = [
            (
                Item::Int,
                Item::String,
                "to parse a String, call `String.to_int`, which returns an `Option<Int>`",
            ),
            (
                Item::Int,
                Item::Float,
                "to convert a Float, call `Float.to_int`, which returns an `Option<Int>`, or \
                 `Float.round` first",
            ),
            (
                Item::Int,
                Item::Decimal,
                "to convert a Decimal, call `Decimal.to_int`, which returns an `Option<Int>`",
            ),
            (
                Item::Float,
                Item::Int,
                "to convert an Int, call `Int.to_float`",
            ),
            (
                Item::Float,
                Item::Decimal,
                "to convert a Decimal, call `Decimal.to_float`",
            ),
        ];
        let known = self.program().known.item(decl);
        let to = converts
            .iter()
            .find(|x| Some(x.0) == known && self.is(from, x.1));
        if let Some(to) = to {
            return Some(to.2.into());
        }
        if known == Some(Item::String) {
            return Some(
                "to turn a value into a String, interpolate it (`\"${x}\"`) or call \
                 `Display.to_string(x)`"
                    .into(),
            );
        }
        match &self.program().type_decl(decl)?.shape {
            Shape::Interface { .. } => Some(format!(
                "call one of its functions, as in `{name}.function(x)`"
            )),
            Shape::Enum { variants } => {
                let first = *variants.first()?;
                let first = self.name_of(first);
                let first = self.text(first);
                Some(format!(
                    "build a value with one of its variants, as in `{name}.{first}`"
                ))
            }
            _ => None,
        }
    }

    /// What to write for the type `decl` where a value goes.
    pub(super) fn instead_of_type(&mut self, decl: DeclId, name: Name) -> Option<String> {
        let opaque = self.opaque_outside(decl);
        let opaque = opaque.map(|(name, home)| self.opaque_help_of(name, &home));
        let program = self.program();
        let name = program.text(name);
        let shape = &program.type_decl(decl)?.shape;
        if let Shape::Interface { .. } = shape {
            return Some(format!(
                "call one of its functions, as in `{name}.function(x)`"
            ));
        }
        match program.known.item(decl) {
            Some(Item::String) => {
                return Some(
                    "to turn a value into a String, interpolate it (`fn x -> \"${x}\"`) or pass \
                     `Display.to_string`"
                        .into(),
                )
            }
            Some(Item::Int | Item::Float | Item::Bool) => {
                return Some(
                    "a type is not a function; pass a function that converts, such as a lambda"
                        .into(),
                )
            }
            _ => {}
        }
        if opaque.is_some() {
            return opaque;
        }
        match shape {
            Shape::Struct { .. } => Some(format!("build a value with `{name}{{...}}`")),
            Shape::Enum { variants } => {
                let first = program.text(program.decls[*variants.first()?].name);
                Some(format!(
                    "a value of `{name}` is one of its variants, as in `{name}.{first}`"
                ))
            }
            _ => None,
        }
    }

    /// How to reach what `value`, of the type `ty` over another, holds.
    pub(super) fn taken_apart(&mut self, ty: TypeId, value: &Node) -> Option<String> {
        let inner = self.inner_of(ty)?;
        let decl = self.named(ty)?.0;
        let name = self.name_of(decl);
        let name = self.text(name).to_string();
        if self.opaque_outside(decl).is_some() {
            return Some(format!(
                "the value inside {name} is private to the file that declares it; use a function \
                 its module exports"
            ));
        }
        let value = match &value.kind {
            NodeKind::Ident(x) => &*x.name,
            _ => "value",
        };
        let short = [(Item::Int, "n"), (Item::Float, "x"), (Item::String, "s")];
        let short = short.into_iter().find(|x| self.is(Some(inner), x.0));
        let bound = short.map_or("inner", |x| x.1);
        let bound = if bound == value { "inner" } else { bound };
        let inner = self.program().display(inner);
        Some(format!(
            "to get the {inner} inside, destructure the {name}: `{name}({bound}) = {value}`"
        ))
    }

    /// The enums in scope with a variant `name`, those of this file first.
    fn enums_with(&mut self, name: Name) -> Vec<String> {
        let (scope, file) = (self.body.env.scope, self.file());
        let program = &self.declared.program;
        let mut found: Vec<(bool, &str, Pos, &str)> = Vec::new();
        for owner in program.names_seen(scope, |x| x == Some(DeclKind::Enum)) {
            let Some(decl) = program.find_type(scope, None, owner) else {
                continue;
            };
            let member = program.members.get(&(decl, name));
            if member.is_some_and(|&x| program.decls[x].kind == DeclKind::Variant) {
                let of = &program.decls[decl];
                let module = &*program.files[of.file].module;
                found.push((of.file != file, module, of.pos, program.text(of.name)));
            }
        }
        found.sort_unstable();
        found.dedup();
        found.into_iter().map(|x| x.3.to_string()).collect()
    }

    /// How to write the variant `name` where nothing says its enum.
    pub(super) fn with_its_enum(&mut self, name: Name) -> String {
        let mut enums = self.enums_with(name);
        if enums.is_empty() {
            enums.push("Enum".into());
        }
        let name = self.text(name);
        let uses = enums.iter().map(|x| format!("`{x}.{name}`"));
        let uses = uses.collect::<Vec<_>>();
        let uses = match uses.split_last() {
            Some((last, before)) if !before.is_empty() => {
                format!("{} or {last}", before.join(", "))
            }
            _ => uses.concat(),
        };
        format!("qualify the variant with its enum: {uses}")
    }

    /// Says of each variant in `found`, the errors of a literal's first
    /// element, that the elements after it take the enum it is written with.
    pub(super) fn first_says(&mut self, node: &Node, found: &mut [Diagnostic]) {
        for x in found {
            let Problem::VariantWithoutEnum { name, place } = x.problem else {
                continue;
            };
            let whole = matches!(ungrouped(node).kind, NodeKind::DotVariant(_));
            if whole && !matches!(place, Asked::Type(_)) {
                x.help.push(
                    "qualify the first element of the literal, and the bare variants after it \
                     take its enum"
                        .into(),
                );
            } else if place == Asked::Nothing {
                let written = match &self.enums_with(name)[..] {
                    [one] => format!("`{one}.{}`", self.text(name)),
                    _ => "this variant".into(),
                };
                x.help.push(format!(
                    "qualify {written} in the literal's first element, and the bare variants at \
                     its place in the later elements take its enum"
                ));
            }
        }
    }

    /// Why a `try` of `node`, a value of `ty`, has nothing to do.
    pub(super) fn already(&mut self, node: &Node, ty: TypeId) -> Option<String> {
        let NodeKind::TryOp(x) = &node.kind else {
            return None;
        };
        let value = ungrouped(x.expr.as_deref()?);
        let NodeKind::TaggedString(x) = &value.kind else {
            return None;
        };
        if let Some(tag) = self.checked_tag(value) {
            return Some(format!(
                "a `{tag}` literal is checked when the program is checked, so this one is already \
                 a {}: remove the `try`",
                self.program().display(ty)
            ));
        }
        let fixed = x.parts.iter().all(|x| matches!(x, StringPart::Text(..)));
        fixed.then(|| {
            format!(
                "a typed literal without slots is checked at compile time, so this one is already \
                 a {}: remove the `try`",
                self.program().display(ty)
            )
        })
    }

    /// The tag of `node`, when it is a literal of a type that implements
    /// `CheckedLiteral`.
    pub(super) fn checked_tag<'n>(&self, node: &'n Node) -> Option<&'n str> {
        let node = ungrouped(node);
        let NodeKind::TaggedString(x) = &node.kind else {
            return None;
        };
        let read = self.body.steps.get((node.head.id, StepKind::Tagged));
        matches!(read, Some(Step::Tagged(x)) if x.checked).then_some(&*x.tag)
    }
}
