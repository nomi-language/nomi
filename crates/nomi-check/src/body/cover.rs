//! Which values a set of patterns covers.
//!
//! Patterns cover a type when no value of it escapes them all, and one of
//! them is dead when no value it matches escapes the ones before it. Both ask
//! whether some value that one pattern matches escapes others, the first of a
//! pattern that matches everything. The answer comes from a matrix with a row
//! for each pattern and a column for each part of the value still to be looked
//! at (Maranget's usefulness check). The first column's type says how its
//! values are built: an enum's by its variants, a tuple's, a struct's or a
//! `type`'s in one way, a list's by its length. Each way that is named is
//! looked into by itself, and what it holds becomes columns.
//!
//! A number, a text and a map are built in no such way, so a pattern of one
//! never covers its type. A pattern that tests the rule of a subtype covers
//! only what passes, which is nothing certain. A pattern that does not fit
//! its column has an error of its own, so it counts as covering everything
//! where the question is what is missing, and as covering nothing where it is
//! what is dead.

use std::borrow::Cow;

use nomi_syntax::ast::TypeKind as Written;
use nomi_syntax::ast::{EnumPattern, ListPattern, Node, NodeId, NodeKind, StructPattern, TypeExpr};

use crate::arena::{DeclId, TypeId};
use crate::coverage::Coverage;
use crate::diagnostic::{Diagnostic, Problem};
use crate::known::Item;
use crate::names::Name;
use crate::program::Shape;
use crate::range::Family;
use crate::table::HashMap;
use crate::types::TypeKind;

use super::flow::Above;
use super::pattern::Binds;
use super::ranges::literal_range;
use super::{Checker, Ty};
use crate::related::Beside;
use crate::source::Extent;

/// A pattern as the matrix reads it, over a value of a known type.
#[derive(Clone, Debug)]
pub(super) enum Cover<'a> {
    /// Every value.
    All,
    Or(Vec<(NodeId, Cover<'a>)>),
    /// What passes the rule of a subtype and matches this.
    Tested(Box<Cover<'a>>),
    /// What is built in the way of this index, from such parts.
    Built(usize, Vec<Cover<'a>>),
    /// A list: its first items, its last ones, and whether more may be
    /// between them.
    Items {
        heads: Vec<Cover<'a>>,
        tails: Vec<Cover<'a>>,
        open: bool,
    },
    Literal(&'a Node),
    /// Some values, which nothing here tells apart: a map's or a set's.
    Some,
    /// A pattern that has an error, or one over a type that is not known.
    Misfit,
}

/// One way a value of a type is built.
struct Build {
    parts: Vec<Ty>,
    how: How,
}

enum How {
    /// A variant or a `type` that is written by its name alone.
    Alone(Box<str>),
    /// A name before its one part. `_` in it is shown for a variant only.
    Around {
        name: Box<str>,
        variant: bool,
    },
    /// A name before the record it holds.
    Record(Box<str>),
    Fields(Box<str>, Vec<Name>),
    Tuple,
    /// Lists of as many items as it has parts, or when `open` of at least as
    /// many, of whose parts the last `tails` are the list's last.
    Items {
        open: bool,
        tails: usize,
    },
}

/// What is found of the alternatives of the `or`s in a pattern asked about:
/// whether some value reaches each.
#[derive(Default)]
struct Reached(Option<HashMap<NodeId, bool>>);

type Row<'c, 'a> = Vec<Cow<'c, Cover<'a>>>;

/// The patterns of one arm and the arms before it, for the next.
pub(super) type Covers<'a> = Vec<Cover<'a>>;

impl<'a> Cover<'a> {
    fn has_or(&self) -> bool {
        match self {
            Cover::Or(_) => true,
            Cover::Tested(x) => x.has_or(),
            Cover::Built(_, parts) => parts.iter().any(Cover::has_or),
            Cover::Items { heads, tails, .. } => heads.iter().chain(tails).any(Cover::has_or),
            _ => false,
        }
    }

    /// Its parts, where it matches values built in this way.
    fn parts(&self, at: usize, build: &Build) -> Option<Vec<Cover<'a>>> {
        let count = build.parts.len();
        match (self, &build.how) {
            (Cover::All, _) => Some(vec![Cover::All; count]),
            (Cover::Built(of, parts), _) if *of == at => {
                let mut parts = parts.clone();
                parts.resize(count, Cover::All);
                Some(parts)
            }
            (
                Cover::Items { heads, tails, open },
                &How::Items {
                    open: more,
                    tails: last,
                    ..
                },
            ) => {
                let named = heads.len() + tails.len();
                let fits = match open {
                    false => named == count && !more,
                    true if more => heads.len() + last <= count && tails.len() <= last,
                    true => named <= count,
                };
                fits.then(|| {
                    let between = vec![Cover::All; count.saturating_sub(named)];
                    [heads.clone(), between, tails.clone()].concat()
                })
            }
            _ => None,
        }
    }
}

impl Build {
    fn show(&self, parts: &[Box<str>], text: impl Fn(Name) -> Box<str>) -> Box<str> {
        let is_any = |x: &str| x == "_";
        match &self.how {
            How::Alone(name) => name.clone(),
            How::Around { name, variant } => match parts {
                [only] if *variant || !is_any(only) => format!("{name}({only})").into(),
                _ => "_".into(),
            },
            How::Record(name) => match parts {
                [only] if !is_any(only) => {
                    format!("{name}{}", only.strip_prefix('.').unwrap_or(only)).into()
                }
                _ => format!("{name}{{..}}").into(),
            },
            _ if parts.iter().all(|x| is_any(x)) && !matches!(self.how, How::Items { .. }) => {
                "_".into()
            }
            How::Tuple => format!("({})", parts.join(", ")).into(),
            How::Fields(name, fields) => {
                let named = fields.iter().zip(parts).filter(|x| !is_any(x.1));
                let mut out: Vec<String> =
                    named.map(|x| format!("{}: {}", text(*x.0), x.1)).collect();
                if out.len() < fields.len() {
                    out.push("..".to_string());
                }
                format!("{name}{{{}}}", out.join(", ")).into()
            }
            &How::Items { open, tails, .. } => {
                let mut parts = parts.to_vec();
                if open {
                    parts.insert(parts.len() - tails, "..".into());
                }
                format!("[{}]", parts.join(", ")).into()
            }
        }
    }
}

/// The text a pattern of a `String` begins with, and whether more may follow.
fn text_test(node: &Node) -> Option<(&str, bool)> {
    match &node.kind {
        NodeKind::StringLit(x) => Some((&x.value, false)),
        NodeKind::Binary(x) => text_test(&x.left).map(|(text, _)| (text, true)),
        _ => None,
    }
}

impl<'a> Checker<'_, 'a> {
    /// `pattern` over a value of `ty`.
    pub(super) fn cover(&mut self, pattern: &'a Node, ty: Ty) -> Cover<'a> {
        let value = ty.map(|x| self.resolved(x));
        let whole = value.map(|x| self.base(x));
        match &pattern.kind {
            NodeKind::WildcardPattern(_) | NodeKind::IdentPattern(_) => Cover::All,
            NodeKind::AsPattern(x) => self.cover(&x.pattern, value),
            NodeKind::OrPattern(x) => {
                let each = x.alternatives.iter();
                Cover::Or(each.map(|x| (x.head.id, self.cover(x, value))).collect())
            }
            NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::DecimalLit(_)
            | NodeKind::PercentLit(_)
            | NodeKind::StringLit(_)
            | NodeKind::CodepointLit(_)
            | NodeKind::Binary(_) => match whole.map(|x| self.ways(x, 0, 0, false).is_empty()) {
                Some(false) => Cover::Misfit,
                _ => Cover::Literal(pattern),
            },
            NodeKind::TuplePattern(x) => {
                let items = whole.map(|x| self.kind(x).clone());
                match items {
                    Some(TypeKind::Tuple(items)) if items.len() == x.patterns.len() => {
                        let parts = x.patterns.iter().zip(&*items);
                        let parts = parts.map(|(x, &ty)| self.cover(x, Some(ty)));
                        Cover::Built(0, parts.collect())
                    }
                    _ => Cover::Misfit,
                }
            }
            NodeKind::EnumPattern(x) => self.cover_named(pattern, x, value, whole),
            NodeKind::StructPattern(x) => {
                let head = x.type_name.as_deref();
                self.cover_headed(pattern, head, value, whole, &|c, ty| c.cover_fields(x, ty))
            }
            NodeKind::ListPattern(x) => {
                let head = x.type_name.as_deref();
                self.cover_headed(pattern, head, value, whole, &|c, ty| c.cover_items(x, ty))
            }
            NodeKind::MapPattern(x) => {
                let head = x.type_name.as_deref();
                self.cover_headed(pattern, head, value, whole, &|c, ty| match ty
                    .is_some_and(|x| c.is(Some(x), Item::Map))
                {
                    true => Cover::Some,
                    false => Cover::Misfit,
                })
            }
            _ => Cover::Misfit,
        }
    }

    /// `Name`, `Name(payload)` and `Name(name)`.
    fn cover_named(
        &mut self,
        node: &'a Node,
        x: &'a EnumPattern,
        value: Ty,
        whole: Ty,
    ) -> Cover<'a> {
        let under = |c: &mut Self, ty: Ty| match &x.payload {
            Some(payload) => c.cover(payload, ty),
            None => Cover::All,
        };
        let Some(ty) = whole else {
            return Cover::Misfit;
        };
        if let Written::SelfType(_) = &x.variant.kind {
            let inner = self.self_inner();
            return Cover::Built(0, vec![under(self, inner)]);
        }
        if self.is_unit(ty) {
            let is_unit = super::pattern::is_unit_pattern(x);
            return if is_unit { Cover::All } else { Cover::Misfit };
        }
        let variant = self.pattern_variant(&x.variant, whole);
        if let (None, Some(value)) = (variant, value) {
            if let Some(tested) = self.subtype_head(node, &x.variant, value) {
                let both = self.program().intersection(&[value, tested.subtype]);
                let inner = under(self, Some(both));
                return match tested.tests {
                    true => Cover::Tested(inner.into()),
                    false => inner,
                };
            }
        }
        match self.shape_of(ty) {
            Some(Shape::Distinct { .. }) if !self.is(Some(ty), Item::Codepoint) => {
                if !self.heads_type(&x.variant, ty) {
                    return Cover::Misfit;
                }
                match self.inner_of(ty) {
                    Some(inner) => Cover::Built(0, vec![under(self, Some(inner))]),
                    None => Cover::Built(0, Vec::new()),
                }
            }
            Some(Shape::Enum { variants }) => {
                let Some(at) = variants.iter().position(|&x| Some(x) == variant) else {
                    return Cover::Misfit;
                };
                match self.payload_of(variants[at], ty) {
                    Some(payload) => Cover::Built(at, vec![under(self, Some(payload))]),
                    None => Cover::Built(at, Vec::new()),
                }
            }
            _ => Cover::Misfit,
        }
    }

    /// Whether a pattern's `head` names the `type` that `ty` is of.
    fn heads_type(&mut self, head: &'a TypeExpr, ty: TypeId) -> bool {
        let Some((decl, _)) = self.named(ty) else {
            return false;
        };
        if let Written::DotVariantType(x) = &head.kind {
            let name = self.name_of(decl);
            return *x.name == *self.text(name);
        }
        let named = self.head_type(head).map(|x| self.program().unaliased(x));
        named.is_some_and(|x| x == decl || self.over_subtype(x, decl))
    }

    /// A pattern with a `head` or none before a shape in brackets or braces,
    /// which `shape` reads for a type.
    fn cover_headed(
        &mut self,
        node: &'a Node,
        head: Option<&'a TypeExpr>,
        value: Ty,
        whole: Ty,
        shape: &dyn Fn(&mut Self, Ty) -> Cover<'a>,
    ) -> Cover<'a> {
        let Some(ty) = whole else {
            return shape(self, None);
        };
        let variant = head.and_then(|x| self.pattern_variant(x, whole));
        if let (Some(head), None, Some(value)) = (head, variant, value) {
            if let Some(tested) = self.subtype_head(node, head, value) {
                let inner = self.cover_shape(ty, shape);
                return match tested.tests {
                    true => Cover::Tested(inner.into()),
                    false => inner,
                };
            }
        }
        if let Some(Shape::Enum { variants }) = self.shape_of(ty) {
            let Some(at) = variants.iter().position(|&x| Some(x) == variant) else {
                return Cover::Misfit;
            };
            return match self.payload_of(variants[at], ty) {
                Some(payload) => {
                    let payload = self.base(payload);
                    Cover::Built(at, vec![self.cover_shape(payload, shape)])
                }
                None => Cover::Built(at, Vec::new()),
            };
        }
        self.cover_shape(ty, shape)
    }

    /// `shape` over `ty`, or over what a `type` is of.
    fn cover_shape(&mut self, ty: TypeId, shape: &dyn Fn(&mut Self, Ty) -> Cover<'a>) -> Cover<'a> {
        let collections = [Item::List, Item::Vector, Item::Set, Item::Map];
        if collections.into_iter().any(|x| self.is(Some(ty), x)) {
            return shape(self, Some(ty));
        }
        match self.inner_of(ty) {
            Some(inner) => {
                let inner = self.base(inner);
                Cover::Built(0, vec![self.cover_shape(inner, shape)])
            }
            None => shape(self, Some(ty)),
        }
    }

    fn cover_fields(&mut self, x: &'a StructPattern, ty: Ty) -> Cover<'a> {
        let Some(fields) = ty.and_then(|x| self.fields_of(x)) else {
            return Cover::Misfit;
        };
        let mut parts = vec![Cover::All; fields.len()];
        for part in &x.fields {
            let name = self.intern(&part.name);
            let at = fields.iter().position(|x| x.name == name);
            if let (Some(at), Some(pattern)) = (at, &part.pattern) {
                parts[at] = self.cover(pattern, Some(fields[at].ty));
            }
        }
        Cover::Built(0, parts)
    }

    fn cover_items(&mut self, x: &'a ListPattern, ty: Ty) -> Cover<'a> {
        if self.is(ty, Item::Set) {
            return Cover::Some;
        }
        let of = |c: &Self, item| {
            let args = ty.and_then(|x| c.args_of(x, item));
            args.and_then(|x| x.first().copied())
        };
        let item = of(self, Item::List).or_else(|| of(self, Item::Vector));
        if item.is_none() && ty.is_some() {
            return Cover::Misfit;
        }
        let each = |c: &mut Self, x: &'a [Node]| x.iter().map(|x| c.cover(x, item)).collect();
        let mut heads: Vec<Cover<'a>> = each(self, &x.heads);
        let tails: Vec<Cover<'a>> = each(self, &x.tails);
        let Some(rest) = x.tail_spread.as_deref() else {
            let open = false;
            return Cover::Items { heads, tails, open };
        };
        // `[a, ..[b, ..]]` is `[a, b, ..]`, and any other test of what is
        // left tells no length.
        match self.cover(rest, ty) {
            Cover::All => {
                let open = true;
                Cover::Items { heads, tails, open }
            }
            Cover::Items {
                heads: more,
                tails: last,
                open,
            } if tails.is_empty() => {
                heads.extend(more);
                let tails = last;
                Cover::Items { heads, tails, open }
            }
            _ => Cover::Some,
        }
    }

    /// The ways a value of `ty`, which is no subtype, is built. None are
    /// known where there is no end of them. A list's are told apart up to
    /// what the patterns over it name: the most items one without a `..` has,
    /// and the most at the ends of one with it.
    fn ways(&mut self, ty: TypeId, longest: usize, tails: usize, listed: bool) -> Vec<Build> {
        if self.is(Some(ty), Item::Codepoint) || self.is(Some(ty), Item::Set) {
            return Vec::new();
        }
        for item in [Item::List, Item::Vector] {
            if let Some(&[item]) = self.args_of(ty, item) {
                if !listed {
                    return Vec::new();
                }
                let ways = (0..=longest).map(|count| Build {
                    parts: vec![Some(item); count],
                    how: How::Items {
                        open: count == longest,
                        tails: if count == longest { tails } else { 0 },
                    },
                });
                return ways.collect();
            }
        }
        match self.kind(ty).clone() {
            TypeKind::Tuple(items) => {
                let parts = items.iter().map(|&x| Some(x)).collect();
                let how = How::Tuple;
                return vec![Build { parts, how }];
            }
            TypeKind::Record(_) => return self.build_of_fields(ty, ".".into()),
            _ => {}
        }
        let Some((decl, _)) = self.named(ty) else {
            return Vec::new();
        };
        let name = self.name_of(decl);
        let name: Box<str> = self.text(name).into();
        match self.shape_of(ty) {
            Some(Shape::Struct { .. }) => self.build_of_fields(ty, name),
            Some(Shape::Distinct { .. }) => vec![match self.inner_of(ty) {
                Some(inner) => Build {
                    parts: vec![Some(inner)],
                    how: How::Around {
                        name,
                        variant: false,
                    },
                },
                None => Build {
                    parts: Vec::new(),
                    how: How::Alone(name),
                },
            }],
            Some(Shape::Enum { variants }) => {
                let each = variants.iter().map(|&x| self.build_of_variant(x, ty));
                each.collect()
            }
            _ => Vec::new(),
        }
    }

    fn build_of_fields(&mut self, ty: TypeId, name: Box<str>) -> Vec<Build> {
        let fields = self.fields_of(ty).unwrap_or_default();
        vec![Build {
            parts: fields.iter().map(|x| Some(x.ty)).collect(),
            how: How::Fields(name, fields.iter().map(|x| x.name).collect()),
        }]
    }

    fn build_of_variant(&mut self, variant: DeclId, whole: TypeId) -> Build {
        let name = self.name_of(variant);
        let name: Box<str> = self.text(name).into();
        let payload = self.payload_of(variant, whole);
        let of = self.variant(variant);
        let alone = of.as_ref().and_then(|x| x.embedded);
        let alone = alone.is_some_and(|x| self.holds_nothing(x));
        let how = match payload {
            None => How::Alone(name),
            Some(_) if alone => How::Alone(name),
            Some(_) if of.is_some_and(|x| x.data.is_none()) => How::Record(name),
            Some(_) => How::Around {
                name,
                variant: true,
            },
        };
        Build {
            parts: payload.into_iter().map(Some).collect(),
            how,
        }
    }

    /// [`Checker::ways`], told apart as far as the patterns of `column` do.
    fn ways_for<'c>(&mut self, ty: Ty, column: impl Iterator<Item = &'c Cover<'a>>) -> Vec<Build>
    where
        'a: 'c,
    {
        let Some(ty) = ty else {
            return Vec::new();
        };
        let (mut listed, mut whole, mut first, mut last, mut takes_self) = (false, 0, 0, 0, false);
        for x in column {
            match x {
                Cover::Items { heads, tails, open } => {
                    listed = true;
                    if *open {
                        first = first.max(heads.len());
                        last = last.max(tails.len());
                    } else {
                        whole = whole.max(heads.len() + 1);
                    }
                }
                Cover::Built(..) => takes_self = true,
                _ => {}
            }
        }
        if let (TypeKind::Param(_), true) = (self.kind(ty), takes_self) {
            let parts = vec![self.self_inner()];
            let how = How::Around {
                name: "self".into(),
                variant: false,
            };
            return vec![Build { parts, how }];
        }
        self.ways(ty, whole.max(first + last), last, listed)
    }

    /// A value of `types`, a part for each, that `asked` matches and no row
    /// does, as a message shows it.
    fn escapes(
        &mut self,
        types: &[Ty],
        rows: Vec<Row<'_, 'a>>,
        asked: Row<'_, 'a>,
        reached: &mut Option<Reached>,
    ) -> Option<Vec<Box<str>>> {
        let (Some((&value, others)), Some((head, left))) =
            (types.split_first(), asked.split_first())
        else {
            return rows.is_empty().then(Vec::new);
        };
        let mut head: &Cover<'a> = head;
        while let Cover::Tested(inner) = head {
            head = inner;
        }
        let rows = alternatives_apart(rows);
        if let Cover::Or(all) = head {
            return self.one_escapes(types, rows, all, left, reached);
        }
        let ty = value.map(|x| self.base(x));
        let column = rows.iter().map(|x| &*x[0]);
        let builds = self.ways_for(ty, column.chain([head]));
        let every = reached.as_ref().is_some_and(|x| x.0.is_some());
        let mut into: Vec<usize> = Vec::new();
        let mut unused = None;
        if !matches!(head, Cover::All) {
            into = (0..builds.len())
                .filter(|&i| head.parts(i, &builds[i]).is_some())
                .collect();
        }
        let all = Cover::All;
        if into.is_empty() && !builds.is_empty() {
            head = &all;
            let named = |i: usize| {
                let mut column = rows.iter().map(|x| &*x[0]);
                column.any(|x| !matches!(x, Cover::All) && x.parts(i, &builds[i]).is_some())
            };
            let not: Vec<usize> = (0..builds.len()).filter(|&i| !named(i)).collect();
            match not.first() {
                None => into = (0..builds.len()).collect(),
                Some(&first) if not.len() < builds.len() => unused = Some(first),
                Some(_) => {}
            }
        }
        if !into.is_empty() {
            let mut first = None;
            for at in into {
                let build = &builds[at];
                let joined = |parts: Vec<Cover<'a>>, rest: &[Cow<'_, Cover<'a>>]| {
                    let rest = rest.iter().map(|x| Cow::Owned(x.clone().into_owned()));
                    parts.into_iter().map(Cow::Owned).chain(rest).collect()
                };
                let inner = rows.iter().filter_map(|row| {
                    let parts = row[0].parts(at, build)?;
                    Some(joined(parts, &row[1..]))
                });
                let inner: Vec<Row<'_, 'a>> = inner.collect();
                let parts = head.parts(at, build).unwrap_or_default();
                let asked = joined(parts, left);
                let types: Vec<Ty> = build.parts.iter().chain(others).copied().collect();
                let found = self.escapes(&types, inner, asked, reached);
                if let (Some(found), true) = (found, first.is_none()) {
                    let (parts, rest) = found.split_at(build.parts.len());
                    let program = &self.declared.program;
                    let shown = build.show(parts, |x| program.text(x).into());
                    first = Some([&[shown], rest].concat());
                    if !every {
                        break;
                    }
                }
            }
            return first;
        }
        let known = reached.is_none();
        let mut rest = Vec::new();
        for row in &rows {
            let covers = match &*row[0] {
                Cover::All => true,
                Cover::Misfit => known,
                Cover::Built(..) | Cover::Items { .. } => {
                    known && !(0..builds.len()).any(|i| row[0].parts(i, &builds[i]).is_some())
                }
                Cover::Literal(x) => match head {
                    Cover::Literal(asked) => self.literal_covers(ty, x, asked),
                    _ => false,
                },
                _ => false,
            };
            if covers {
                rest.push(row[1..].to_vec());
            }
        }
        let mut found = self.escapes(others, rest, left.to_vec(), reached)?;
        let shown = match unused {
            Some(at) => {
                let parts = vec!["_".into(); builds[at].parts.len()];
                let program = &self.declared.program;
                builds[at].show(&parts, |x| program.text(x).into())
            }
            None => "_".into(),
        };
        found.insert(0, shown);
        Some(found)
    }

    /// Whether `ty` is a number's or a text's, which has no end of values and
    /// which only a name or `_` matches all of.
    fn is_open_ended(&mut self, ty: TypeId) -> bool {
        let items = [
            Item::Int,
            Item::Float,
            Item::Decimal,
            Item::String,
            Item::Byte,
        ];
        items.into_iter().any(|x| self.is(Some(ty), x))
    }

    /// [`Checker::escapes`] of the alternatives of an `or`. Each is tried
    /// after the ones before it.
    fn one_escapes(
        &mut self,
        types: &[Ty],
        mut rows: Vec<Row<'_, 'a>>,
        all: &[(NodeId, Cover<'a>)],
        left: &[Cow<'_, Cover<'a>>],
        reached: &mut Option<Reached>,
    ) -> Option<Vec<Box<str>>> {
        let mut first = None;
        for (id, cover) in all {
            let rest = left.iter().map(|x| Cow::Owned(x.clone().into_owned()));
            let row: Row<'_, 'a> = [Cow::Owned(cover.clone())]
                .into_iter()
                .chain(rest)
                .collect();
            let found = self.escapes(types, rows.clone(), row.clone(), reached);
            let every = match reached.as_mut().and_then(|x| x.0.as_mut()) {
                Some(each) => {
                    *each.entry(*id).or_default() |= found.is_some();
                    true
                }
                None => false,
            };
            if found.is_some() {
                first = first.or(found);
                if !every {
                    break;
                }
                rows.push(row);
            }
        }
        first
    }

    /// Whether `covers` matches every value that `asked` does, two literals
    /// of a `ty`.
    fn literal_covers(&mut self, ty: Ty, covers: &Node, asked: &Node) -> bool {
        if let Some((text, open)) = text_test(covers) {
            return text_test(asked).is_some_and(|(of, longer)| match open {
                true => of.starts_with(text),
                false => !longer && of == text,
            });
        }
        if let (NodeKind::CodepointLit(x), NodeKind::CodepointLit(y)) = (&covers.kind, &asked.kind)
        {
            return x.value == y.value;
        }
        let family = match self.is(ty, Item::Byte) {
            true => Some(Family::Int),
            false => self.family_of(ty),
        };
        let value = |node| literal_range(node, family?)?.as_point().cloned();
        let of = value(covers);
        of.is_some() && of == value(asked)
    }

    /// Whether some value of `ty` escapes all of `covers`.
    fn misses(&mut self, covers: &[Cover<'a>], ty: Ty) -> Option<Box<str>> {
        let rows = covers.iter().map(|x| vec![Cow::Borrowed(x)]).collect();
        let asked = vec![Cow::Owned(Cover::All)];
        if ty.is_some_and(|x| self.is_never(x)) {
            return None;
        }
        let found = self.escapes(&[ty], rows, asked, &mut None)?;
        found.into_iter().next()
    }

    /// Whether `pattern`, one of a value of `ty`, matches all of them.
    pub(super) fn always(&mut self, pattern: &'a Node, ty: Ty) -> bool {
        let cover = self.cover(pattern, ty);
        self.misses(&[cover], ty).is_none()
    }

    /// Reports the values of `ty` that none of `covers` is for. `place` is
    /// what asks for one.
    pub(super) fn covered(
        &mut self,
        at: impl Into<Extent>,
        place: &'static str,
        covers: &Covers<'a>,
        ty: Ty,
    ) {
        let Some(ty) = ty.map(|x| self.resolved(x)) else {
            return;
        };
        // A number or a text needs a `_` even beside an arm in error.
        let value = match self.is_open_ended(ty) {
            true => {
                let fit = covers.iter().filter(|x| !matches!(x, Cover::Misfit));
                self.misses(&fit.cloned().collect::<Vec<_>>(), Some(ty))
            }
            false => self.misses(covers, Some(ty)),
        };
        let Some(value) = value else {
            return;
        };
        let what = if let Some(Shape::Enum { variants }) = self.shape_of(ty) {
            let mut values = Vec::new();
            for (at, &variant) in variants.iter().enumerate() {
                let build = self.build_of_variant(variant, ty);
                let mut inner = Vec::new();
                let mut named = false;
                for x in alternatives_apart(covers.iter().map(|x| vec![Cow::Borrowed(x)]).collect())
                {
                    if let Some(parts) = x[0].parts(at, &build) {
                        named = true;
                        inner.extend(parts);
                    }
                }
                let missing = match build.parts[..] {
                    [payload] if named => self.misses(&inner, payload).is_some(),
                    _ => !named,
                };
                if missing {
                    let name = self.name_of(variant);
                    values.push(self.text(name).into());
                }
            }
            let of = self.named(ty).map(|x| self.name_of(x.0));
            let of = of.map_or("".into(), |x| self.text(x).into());
            Coverage::Missing {
                place,
                of,
                values,
                variants: true,
            }
        } else if *value == *"_" {
            Coverage::NeedsRest { place }
        } else {
            let of = self.program().display(ty).into();
            let values = vec![value];
            Coverage::Missing {
                place,
                of,
                values,
                variants: false,
            }
        };
        self.problem(at, Problem::Coverage(what));
    }

    /// Reports `pattern`, whose cover is `cover`, when the ones `above` leave
    /// nothing of `ty` for it, and else each alternative in it that is left
    /// nothing. Says whether something is left.
    pub(super) fn reached_by(
        &mut self,
        pattern: &'a Node,
        cover: &Cover<'a>,
        ty: Ty,
        above: &Above<'a>,
    ) -> bool {
        let each = cover.has_or().then(HashMap::default);
        let mut reached = Some(Reached(each));
        let rows = above.covers.iter();
        let rows = rows.map(|x| vec![Cow::Borrowed(x)]).collect();
        let asked = vec![Cow::Borrowed(cover)];
        if self.escapes(&[ty], rows, asked, &mut reached).is_none() {
            let dead = Problem::Coverage(Coverage::DeadArm);
            let mut found = Diagnostic::new(self.file(), pattern, dead);
            let alone = above.covers.iter().position(|x| {
                let (rows, asked) = (vec![vec![Cow::Borrowed(x)]], vec![Cow::Borrowed(cover)]);
                self.escapes(&[ty], rows, asked, &mut None).is_none()
            });
            if let Some(&first) = alone.and_then(|x| above.patterns.get(x)) {
                found = found.beside(self.file(), first, Beside::MatchesAll);
            }
            self.program().diagnostics.push(found);
            return false;
        }
        let each = reached.and_then(|x| x.0).unwrap_or_default();
        self.dead_alternatives(pattern, &each);
        true
    }

    /// Checks `pattern` against a value of `ty`, and says whether it matches
    /// every one. None when that has no answer to act on.
    pub(super) fn verdict(&mut self, pattern: &'a Node, ty: Ty, binds: Binds<'a>) -> Option<bool> {
        let before = self.program().diagnostics.len();
        if let Binds::Tests(with) | Binds::Either(with) = binds {
            self.shadows_once(pattern, with);
        }
        let defined = self.body.defined.len();
        self.bound_once(pattern);
        self.pattern(pattern, ty);
        if matches!(binds, Binds::Tests(_) | Binds::Always) {
            // The rest of the body may decide their types.
            let locals = self.bound_since(defined);
            self.body.bound.extend(locals);
        }
        let judged = self.is_judged(before, ty);
        judged.then(|| self.always(pattern, ty))
    }

    fn dead_alternatives(&mut self, node: &'a Node, reached: &HashMap<NodeId, bool>) {
        if reached.get(&node.head.id) == Some(&false) {
            let dead = Problem::Coverage(Coverage::DeadAlternative);
            return self.problem(node, dead);
        }
        for part in super::syntax::patterns_in(node) {
            self.dead_alternatives(part, reached);
        }
    }

    /// Whether `pattern` is one with a verdict to act on: it has no error of
    /// its own, among those after `before`, and `ty` is known.
    fn is_judged(&mut self, before: usize, ty: Ty) -> bool {
        ty.is_some() && self.program().diagnostics.len() == before
    }
}

/// `rows` with one for each alternative of an `or` that a row begins with.
fn alternatives_apart<'c, 'a>(rows: Vec<Row<'c, 'a>>) -> Vec<Row<'c, 'a>> {
    let is_or = |x: &Row<'c, 'a>| matches!(&*x[0], Cover::Or(_));
    if !rows.iter().any(is_or) {
        return rows;
    }
    let mut out = Vec::new();
    for row in rows {
        let Cover::Or(all) = &*row[0] else {
            out.push(row);
            continue;
        };
        let each = all.iter().map(|x| {
            let mut one = row.clone();
            one[0] = Cow::Owned(x.1.clone());
            one
        });
        out.extend(alternatives_apart(each.collect()));
    }
    out
}
