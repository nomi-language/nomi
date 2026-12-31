//! A map or a set that has one constant twice, written in a literal or a
//! pattern.
//!
//! A constant is a literal, `True` and `False`, a variant that holds
//! constants or nothing, and a tuple of constants. Two are one key when they
//! are equal: `0xFF` and `255`, `1.0` and `1.00`. A variant of an enum that
//! says itself what is equal is no constant.

use nomi_syntax::ast::{Head, ListLit, ListPattern, MapLit, MapPattern, Node, NodeKind, TypeExpr};

use crate::arena::{DeclId, TypeId};
use crate::body::literal::literal_form;
use crate::body::ranges::literal_range;
use crate::diagnostic::{Diagnostic, Problem};
use crate::known::Item;
use crate::program::{Meaning, Shape};
use crate::range::{Family, Range};
use crate::related::Beside;

use super::{bare, Rules};

/// Where a constant is given twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collection {
    Map,
    MapPattern,
    Set,
    SetPattern,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeated {
    pub collection: Collection,
    /// The constant, as it is written the second time.
    pub key: Box<str>,
}

impl Repeated {
    pub(crate) fn message(&self) -> String {
        let key = &self.key;
        match self.collection {
            Collection::Map => format!(
                "key `{key}` is given twice in this map literal; the later entry would replace \
                 the earlier"
            ),
            Collection::MapPattern => {
                format!("key `{key}` is given twice in this map pattern; match its value once")
            }
            Collection::Set => {
                format!("element `{key}` is given twice in this set literal; a set holds it once")
            }
            Collection::SetPattern => {
                format!("element `{key}` is given twice in this set pattern; test it once")
            }
        }
    }
}

/// The value of a constant.
#[derive(PartialEq)]
enum Constant {
    Number(Range),
    Text(Box<str>),
    Codepoint(char),
    Tuple(Vec<Constant>),
    /// A variant of any enum, since the keys of one collection are of one
    /// type, and what it holds.
    Variant(Box<str>, Vec<Constant>),
}

impl<'a> Rules<'_, 'a> {
    pub(super) fn repeated_keys(&mut self) {
        let mut found = Vec::new();
        let is_set = |head: &Option<Box<TypeExpr>>| {
            let head = head.as_deref();
            head.is_some_and(|x| crate::print::spelled(x) == "Set")
        };
        self.every(&mut |at| {
            let (collection, keys): (_, Vec<&'a Node>) = if let Some(x) = at.cast::<MapLit>() {
                (Collection::Map, x.entries.iter().map(|x| &*x.key).collect())
            } else if let Some(x) = at.cast::<MapPattern>() {
                let keys = x.entries.iter().map(|x| &*x.key);
                (Collection::MapPattern, keys.collect())
            } else if let Some(x) = at.cast::<ListLit>().filter(|x| is_set(&x.type_name)) {
                (Collection::Set, x.items.iter().collect())
            } else if let Some(x) = at
                .cast::<ListPattern>()
                .filter(|_| self.takes_set(at.head()))
            {
                (Collection::SetPattern, x.heads.iter().collect())
            } else {
                return;
            };
            let mut seen: Vec<(Constant, &Node)> = Vec::new();
            for key in keys {
                let Some(constant) = self.constant(key) else {
                    continue;
                };
                let Some(&(_, first)) = seen.iter().find(|x| x.0 == constant) else {
                    seen.push((constant, key));
                    continue;
                };
                let written = match &constant {
                    Constant::Text(x) => super::tests::quoted(x),
                    _ => self.declared.sources[self.file].written(bare(key)).into(),
                };
                found.push((collection, written.into(), key, first));
            }
        });
        for (collection, key, at, first) in found {
            let problem = Problem::Repeated(Repeated { collection, key });
            let found = Diagnostic::new(self.file, at, problem);
            let found = found.beside(self.file, first, Beside::FirstGiven);
            self.declared.program.diagnostics.push(found);
        }
    }

    /// Whether the pattern at `head` takes a set apart.
    fn takes_set(&self, head: Option<&Head>) -> bool {
        let patterns = &self.program().elaboration.patterns;
        let of = head.and_then(|x| patterns.get(&(self.file, x.id)));
        of.is_some_and(|x| self.program().is_item(x.ty, Item::Set))
    }

    fn constant(&self, node: &Node) -> Option<Constant> {
        let node = bare(node);
        let ty = self.value(node);
        let is = |item| ty.is_none_or(|x| self.program().is_item(x, item));
        Some(match &node.kind {
            NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::DecimalLit(_)
            | NodeKind::PercentLit(_)
            | NodeKind::Unary(_) => {
                let families = [
                    (Item::Int, Family::Int),
                    (Item::Float, Family::Float),
                    (Item::Decimal, Family::Decimal),
                ];
                let own = literal_form(node).unwrap_or(Item::Int);
                let of = |x: &(Item, Family)| match ty {
                    Some(_) => is(x.0),
                    None => x.0 == own,
                };
                let family = families.into_iter().find(of)?.1;
                Constant::Number(literal_range(node, family).filter(|x| x.known)?)
            }
            NodeKind::StringLit(x) if is(Item::String) => Constant::Text(x.value.clone()),
            NodeKind::CodepointLit(x) if is(Item::Codepoint) => Constant::Codepoint(x.value),
            NodeKind::TupleLit(x) => {
                let items = x.items.iter().map(|x| self.constant(x));
                Constant::Tuple(items.collect::<Option<_>>()?)
            }
            NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_) | NodeKind::DotVariant(_) => {
                let (name, holds) = self.variant(node)?;
                if holds {
                    return None;
                }
                Constant::Variant(name, Vec::new())
            }
            NodeKind::Call(x) if x.type_args.is_empty() && !x.args.is_empty() => {
                let (name, _) = self.variant(bare(&x.func))?;
                let args = x.args.iter().map(|x| self.constant(x));
                Constant::Variant(name, args.collect::<Option<_>>()?)
            }
            _ => return None,
        })
    }

    /// The variant that `node` names, and whether it holds a value.
    fn variant(&self, node: &Node) -> Option<(Box<str>, bool)> {
        let name = match &node.kind {
            NodeKind::TypeIdent(x) => &x.name,
            NodeKind::FieldAccess(x) => &x.field.kind.name,
            NodeKind::DotVariant(x) => &x.name,
            _ => return None,
        };
        let program = self.program();
        let ty = self.value(node)?;
        let of = program.types.as_func(ty).map_or(ty, |x| x.ret);
        let is = |item| program.is_item(of, item);
        if is(Item::True) || is(Item::False) {
            return Some((name.clone(), false));
        }
        let decl = program.types.as_named(of)?.0;
        let Shape::Enum { variants } = &program.type_decl(decl)?.shape else {
            return None;
        };
        let named = |x: &&DeclId| *program.text(program.decls[**x].name) == **name;
        let variant = *variants.iter().find(named)?;
        let of_std = &*self.declared.sources[program.decls[decl].file].package == "std";
        let equal = program.known.get(Item::Equatable)?;
        if !of_std && program.answers.contains_key(&(decl, equal)) {
            return None;
        }
        let holds = match program.meaning(variant) {
            Meaning::Variant(x) => program.types.as_func(x.ty).is_some(),
            _ => return None,
        };
        Some((name.clone(), holds))
    }

    fn value(&self, node: &Node) -> Option<TypeId> {
        let values = &self.program().values;
        values.get(&(self.file, node.head.id)).copied()
    }
}
