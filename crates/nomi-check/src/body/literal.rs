//! Numbers, tuples, lists, vectors, sets, maps and typed literals.

use nomi_syntax::ast::{ListLit, MapLit, Node, NodeKind, Spread, StringPart, TaggedString};
use nomi_syntax::ast::{TypeExpr, TypeKind as Written, VariantKind};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, ImplId, TypeId};
use crate::diagnostic::{Asked, Diagnostic, Edit, Fix, Problem};
use crate::elaborate::{self, Display, Place, Step, Tagged};
use crate::infer::Mode;
use crate::known::Item;
use crate::lack::{Asks, Lack};
use crate::misfit::{article, Misfit};
use crate::misshapen::{Headed, Misshapen, Nameless};
use crate::names::Name;
use crate::print::spelled;
use crate::program::{DeclKind, Means, Shape, Variant};
use crate::rational::Rational;
use crate::refusal::Refusal;
use crate::source::{tag_at, Extent};
use crate::types::TypeKind;

use super::annotate::Joined;
use super::names::Found;
use super::ranges::Leaves;
use super::syntax::{holds_number, holds_unnamed, is_arithmetic, is_number, Unnamed};
use super::{Checker, Old, Ty};

/// What is said of a part of a literal, and of what is spread in it, that is
/// not of its element type.
fn part_misfits(kind: Item) -> (&'static str, &'static str) {
    match kind {
        Item::Vector => (
            "vector element type mismatch",
            "vector spread element type mismatch",
        ),
        Item::Set => (
            "set element type mismatch",
            "set spread element type mismatch",
        ),
        _ => (
            "list element type mismatch",
            "list spread element type mismatch",
        ),
    }
}

pub(super) fn kind_name(kind: Item) -> &'static str {
    match kind {
        Item::Vector => "vector",
        Item::Set => "set",
        Item::Map => "map",
        _ => "list",
    }
}

/// The type a number literal has where nothing asks for another, or none for
/// whole numbers alone: `1 + 2.5` is a `Float`.
pub(crate) fn literal_form(node: &Node) -> Option<Item> {
    fn rank(node: &Node) -> u8 {
        match &node.kind {
            NodeKind::FloatLit(_) => 1,
            NodeKind::PercentLit(_) => 2,
            NodeKind::DecimalLit(_) => 3,
            NodeKind::GroupedExpr(x) => rank(&x.expr),
            NodeKind::Unary(x) => rank(&x.right),
            NodeKind::Binary(x) if is_arithmetic(x.op.0) => rank(&x.left).max(rank(&x.right)),
            _ => 0,
        }
    }
    match rank(node) {
        0 => None,
        1 => Some(Item::Float),
        _ => Some(Item::Decimal),
    }
}

/// Whether the number literals in `node` can each be an `item`.
pub(super) fn literals_take(node: &Node, item: Item) -> bool {
    match &node.kind {
        NodeKind::IntLit(_) => true,
        NodeKind::FloatLit(_) => matches!(item, Item::Float | Item::Decimal),
        NodeKind::PercentLit(_) => matches!(item, Item::Float | Item::Decimal),
        NodeKind::DecimalLit(_) => item == Item::Decimal,
        NodeKind::GroupedExpr(x) => literals_take(&x.expr, item),
        NodeKind::Unary(x) => literals_take(&x.right, item),
        NodeKind::Binary(x) => literals_take(&x.left, item) && literals_take(&x.right, item),
        _ => false,
    }
}

/// What a map that spreads one other and holds nothing else is called.
pub(super) const NO_ENTRIES: &str = "a map spread with no entries";

/// What a list, a vector or a set is called that spreads one other and holds
/// nothing else.
fn lone_spread(kind: Item) -> &'static str {
    match kind {
        Item::Vector => "a vector spread with no elements",
        Item::Set => "a set spread with no elements",
        _ => "a list spread with no elements",
    }
}

/// The text of a literal outside its slots.
fn statics(parts: &[StringPart]) -> String {
    let texts = parts.iter().filter_map(|part| match part {
        StringPart::Text(text) => Some(&*text.value),
        StringPart::Expr(_) => None,
    });
    texts.collect()
}

const SEQUENCES: [Item; 3] = [Item::List, Item::Vector, Item::Set];

/// What a literal builds: the type under its head, and the type of the whole.
struct Target {
    whole: TypeId,
    under: TypeId,
}

impl<'a> Checker<'_, 'a> {
    // Numbers.

    /// The number type `ty` is, when it is one a literal takes from its
    /// place.
    pub(super) fn number_item(&self, ty: TypeId) -> Option<Item> {
        [Item::Byte, Item::Float, Item::Decimal]
            .into_iter()
            .find(|&x| self.is(Some(ty), x))
    }

    /// Whether `node` is a number literal that is read as a `ty`.
    pub(super) fn takes_number(&self, node: &Node, ty: TypeId) -> bool {
        let literal = |x: &Node| {
            matches!(
                x.kind,
                NodeKind::IntLit(_)
                    | NodeKind::FloatLit(_)
                    | NodeKind::DecimalLit(_)
                    | NodeKind::PercentLit(_)
            )
        };
        let is = match &node.kind {
            NodeKind::Unary(x) => x.op.0 == "-" && literal(&x.right),
            _ => literal(node),
        };
        is && self
            .number_item(ty)
            .is_some_and(|item| literals_take(node, item))
    }

    pub(super) fn number_as(&mut self, node: &'a Node, ty: TypeId) -> Ty {
        let byte = self.is(Some(ty), Item::Byte);
        let (signed, literal) = match &node.kind {
            NodeKind::Unary(x) => {
                self.record(&x.right, Some(ty));
                (true, &*x.right)
            }
            _ => (false, node),
        };
        if let (NodeKind::IntLit(x), true) = (&literal.kind, byte) {
            let value = Rational::from(x.value.clone());
            let zero = value == Rational::from(0);
            if signed && zero {
                self.problem(node.head.pos, Problem::SignedByte);
            } else if signed || value < Rational::from(0) || value > Rational::from(255) {
                let written = self.written(node);
                self.problem(node.head.pos, Problem::ByteRange { written });
            }
        }
        let written = || self.declared.sources[self.file()].written(literal).into();
        let misfit = match &literal.kind {
            NodeKind::IntLit(x) if self.is(Some(ty), Item::Float) => {
                let exact = Rational::from(x.value.clone());
                let nearest = Rational::from_f64(exact.to_f64());
                (nearest != Some(exact)).then(|| Problem::InexactFloat { written: written() })
            }
            NodeKind::FloatLit(x) if self.is(Some(ty), Item::Decimal) => {
                let exponent = x.lexeme.contains(['e', 'E']);
                exponent.then(|| Problem::DecimalExponent { written: written() })
            }
            _ => None,
        };
        if let Some(misfit) = misfit {
            self.problem(literal.head.pos, misfit);
        }
        Some(ty)
    }

    /// The number type arithmetic on literals alone has where a `want` is
    /// asked for.
    pub(super) fn arithmetic_as(&self, node: &Node, want: Ty) -> Ty {
        let want = want.filter(|_| is_number(node))?;
        let item = self.number_item(want)?;
        literals_take(node, item).then_some(want)
    }

    // Tuples.

    pub(super) fn tuple(&mut self, items: &'a [Node], want: Ty) -> Ty {
        let asked = want.and_then(|want| {
            let want = self.base(want);
            match self.kind(want) {
                TypeKind::Tuple(asked) if asked.len() == items.len() => Some(asked.to_vec()),
                _ => None,
            }
        });
        let mut found = Vec::new();
        let mut whole = true;
        for (i, item) in items.iter().enumerate() {
            let ty = self.expr_wanting(item, asked.as_ref().map(|x| x[i]));
            whole &= ty.is_some();
            found.extend(ty);
        }
        if !whole {
            return None;
        }
        let ty = self.program().types.tuple(&found);
        let of_subtype = want.filter(|&x| asked.is_some() && self.program().is_subtype(x));
        if let Some(want) = of_subtype {
            let base = self.base(want);
            if self.fits(base, ty) {
                return Some(self.built(want, base, ty));
            }
        }
        Some(ty)
    }

    // What a literal builds.

    /// The target of a literal under `head`: a variant, or a `type` over
    /// what is written, a map or what is in brackets.
    fn target(&mut self, node: &Node, head: &'a TypeExpr, map: bool, want: Ty) -> Option<Target> {
        let subject = self.head_subject(head);
        if let Some(variant) = self.pattern_variant(head, subject) {
            let owner = self.program().decls[variant].parent?;
            self.pattern_head(head, Some(variant));
            if self.refuse_opaque_variant(node.head.pos, variant) {
                return None;
            }
            if let Written::SimpleType(_) = &head.kind {
                self.needs_enum(head.head.pos, variant, false);
            }
            let whole = self.fresh(owner, want)?;
            let Some(under) = self.payload_of(variant, whole) else {
                let bare = |x: Variant| x.kind == VariantKind::Bare;
                if self.variant(variant).is_some_and(bare) {
                    let (label, brackets) = (spelled(head).into(), !map);
                    let refusal = Refusal::NoBraces { label, brackets };
                    self.problem(node, Problem::Refused(refusal));
                }
                return None;
            };
            return Some(Target { whole, under });
        }
        let Some(decl) = self.head_decl(head) else {
            self.no_head(node.head.pos, head, want);
            return None;
        };
        self.pattern_head(head, None);
        let pos = node.head.pos;
        if self.refuse_opaque(pos, decl) || self.refuse_opaque_base(pos, decl) {
            return None;
        }
        let whole = self.fresh(decl, want)?;
        let under = self.under(whole)?;
        Some(Target { whole, under })
    }

    /// Reports the head of a literal of `target`, which is no list, or no map.
    fn head_of_other(&mut self, pos: Pos, head: &'a TypeExpr, map: bool, target: &Target) {
        let subject = self.head_subject(head);
        let (ty, base) = (self.resolved(target.whole), self.base(target.whole));
        let of = match self.pattern_variant(head, subject) {
            Some(_) => {
                let under = self.resolved(target.under);
                Headed::Variant((!self.open(under)).then_some(under))
            }
            None => match self.shape_of(ty) {
                Some(Shape::Distinct { inner: Some(x), .. }) => Headed::Over(x),
                Some(Shape::Subtype { parents, .. }) => Headed::Subtype(parents),
                _ => Headed::Other,
            },
        };
        let name = spelled(head).into();
        let what = Misshapen::HeadOfOther {
            name,
            map,
            of,
            ty,
            base,
        };
        self.misshapen(pos, what);
    }

    /// Reports the head of a literal or of a pattern that is of a type and
    /// stands before neither.
    pub(super) fn no_literal_name(&mut self, pos: Pos, head: &'a TypeExpr) -> bool {
        let ty = self.head_ty(head);
        let why = match ty.map(|x| self.kind(x)) {
            Some(TypeKind::Param(_)) => Some(Nameless::Param),
            Some(TypeKind::Named(..)) => None,
            _ => {
                let decl = self.head_type(head);
                let program = &self.declared.program;
                let of = decl.and_then(|x| program.type_decl(x));
                of.and_then(|of| match (&of.shape, ty) {
                    (&Shape::Alias { target }, Some(_)) => Some(Nameless::Alias(target)),
                    (&Shape::Alias { target }, None) if !of.params.is_empty() => {
                        let params = of.params.iter().map(|&x| program.types.params[x].name);
                        let params = params.collect();
                        Some(Nameless::Generic { params, target })
                    }
                    _ => None,
                })
            }
        };
        let Some(why) = why else {
            return false;
        };
        let name = spelled(head).into();
        self.misshapen(pos, Misshapen::NoLiteralName { name, why });
        true
    }

    /// Reports a list, a vector or a set that is written in braces, with a
    /// literal in brackets for it where what is in the braces may stand there.
    pub(super) fn in_braces(
        &mut self,
        node: &'a Node,
        head: &TypeExpr,
        kind: Item,
        of_values: bool,
        map: Option<Box<str>>,
    ) {
        let name = match kind {
            Item::List => String::new(),
            _ => spelled(head),
        };
        let (start, end) = (node.head.pos, node.head.span.end);
        let written = self.written(node);
        let inside = written.split_once('{').map(|x| x.1);
        let inside = inside.and_then(|x| x.strip_suffix('}'));
        let inside = inside.filter(|x| of_values && end.line == start.line && x.len() <= 80);
        let bracketed = inside.map(|x| format!("{name}[{x}]"));
        let fix = bracketed.clone().map(|text| {
            let title = format!("Write `{text}`");
            Fix::new(title, vec![Edit::new(start, end, text)])
        });
        let what = Misshapen::InBraces {
            kind: kind_name(kind),
            written: bracketed.unwrap_or_else(|| format!("{name}[...]")).into(),
            map,
        };
        self.problem_helped(start, Problem::Misshapen(what), None, fix);
    }

    /// Reports the head of a literal that says which enum its variant is of,
    /// where that has none of the name.
    pub(super) fn no_variant_head(&mut self, pos: Pos, head: &'a TypeExpr) -> bool {
        let text = super::pattern::last_name(head);
        let Some(of) = self.head_subject(head) else {
            return false;
        };
        let is_enum = matches!(self.shape_of(of), Some(Shape::Enum { .. }));
        let lacks = is_enum && self.variant_named(of, text).is_none();
        if lacks {
            self.lacks_variant(pos, of, text);
        }
        lacks
    }

    /// Reports the head of a literal that no type is called.
    pub(super) fn no_head(&mut self, pos: Pos, head: &'a TypeExpr, want: Ty) {
        if self.no_variant_head(pos, head) || self.no_literal_name(pos, head) {
            return;
        }
        let name: Box<str> = spelled(head).into();
        let problem = match &head.kind {
            Written::DotVariantType(x) => {
                let name = self.intern(&x.name);
                return self.no_enum(pos, name, want);
            }
            Written::SimpleType(_) => self.unqualified(&name, false),
            _ => None,
        };
        self.problem(pos, problem.unwrap_or(Problem::UndefinedType { name }));
    }

    /// A type of `decl`: `want` when that is one and says all of it, and
    /// otherwise one with holes for what the literal says.
    pub(super) fn fresh(&mut self, decl: crate::arena::DeclId, want: Ty) -> Ty {
        if let Some(want) = want.filter(|&x| !self.unsolved(Some(x))) {
            let base = self.base(want);
            for want in [want, base] {
                if self.named(want).is_some_and(|x| x.0 == decl) {
                    return Some(want);
                }
            }
        }
        let count = self.program().type_decl(decl)?.params.len();
        let args: Vec<TypeId> = (0..count).map(|_| self.hole()).collect();
        Some(self.program().types.named(decl, &args))
    }

    /// What a value of `ty` is written as: what its `type` is over, past any
    /// subtype.
    fn under(&mut self, ty: TypeId) -> Ty {
        let base = self.base(ty);
        match self.inner_of(base) {
            Some(inner) => Some(self.base(inner)),
            None => Some(base),
        }
    }

    /// The target of a literal without a head: a `type` or a subtype over
    /// what it is.
    pub(super) fn wanted_target(&mut self, want: Ty) -> (Ty, Ty) {
        let Some(want) = want else {
            return (None, None);
        };
        let want = self.resolved(want);
        let base = self.base(want);
        if let Some((decl, _)) = self.named(base) {
            let of = &self.declared.program.decls[decl];
            if of.kind == DeclKind::Distinct && {
                let sources = self.declared.sources;
                !of.opaque || sources.are_one(of.file, self.file())
            } {
                let under = self.under(base);
                return (Some(want), under);
            }
        }
        if base != want {
            return (Some(want), Some(base));
        }
        (None, Some(want))
    }

    /// A literal of `ty`, written where `whole` over `under` is built.
    pub(super) fn built(&mut self, whole: TypeId, under: TypeId, ty: TypeId) -> TypeId {
        if self.open(under) {
            self.attempt(Mode::Assign, under, ty);
            return self.resolved(whole);
        }
        if self.foreign(under) {
            let mut open = Vec::new();
            let filled = self.opened(under, &mut open);
            if !self.attempt(Mode::Same, filled, ty) {
                return ty;
            }
            let (from, to): (Vec<_>, Vec<_>) = open.into_iter().unzip();
            let whole = self.program().types.substitute(whole, &from, &to);
            return self.resolved(whole);
        }
        whole
    }

    /// The list, the vector, the set or the map of std that `head` names,
    /// itself or through an alias.
    pub(super) fn std_head(&mut self, head: &'a TypeExpr) -> Option<Item> {
        let all = [Item::List, Item::Vector, Item::Set, Item::Map];
        let Some(decl) = self.head_decl(head) else {
            if !super::syntax::is_collection_name(head) {
                return None;
            }
            // They are the language's where nothing imports them, as in std.
            let name = super::pattern::last_name(head);
            let is = |x: &Item| {
                self.known(*x)
                    .is_some_and(|x| self.text(self.name_of(x)) == name)
            };
            return all.into_iter().find(is);
        };
        let found = self.program().known.item(decl);
        let found = found.filter(|x| all.contains(x));
        if found.is_some() {
            self.pattern_head(head, None);
        }
        found
    }

    /// The type of a literal under `head` where that is an alias that says it
    /// whole, as `typealias Path Vector<Int>` does.
    pub(super) fn said_by_alias(&mut self, head: &TypeExpr) -> Ty {
        let ty = self.head_ty(head)?;
        let (_, args) = self.named(ty)?;
        (!args.is_empty()).then_some(ty)
    }

    pub(super) fn sequence_of(&self, ty: TypeId) -> Option<Item> {
        SEQUENCES
            .into_iter()
            .find(|&x| self.args_of(ty, x).is_some())
    }

    // Lists, vectors and sets.

    pub(super) fn list(&mut self, node: &'a Node, x: &'a ListLit, want: Ty) -> Ty {
        let ty = self.list_as(node, x, want);
        if let (Some(ty), [], [spread]) = (ty, &x.items[..], &x.spreads[..]) {
            let ty = self.resolved(ty);
            let given = self.type_at(&spread.head).map(|x| self.resolved(x));
            let base = self.base(ty);
            // One of a subtype is the same value.
            let same = given.is_some_and(|x| {
                x == ty || self.program().is_subtype(x) && self.base(x) == base && self.fits(ty, x)
            });
            if let (true, Some(kind)) = (same, self.sequence_of(base)) {
                self.spread_alone(spread, &spread.head, lone_spread(kind));
            }
        }
        ty
    }

    /// Reports the first of `spreads`, in a literal of `whole` under `head`,
    /// where that names a variant: its call form takes the literal.
    fn spread_in_variant(
        &mut self,
        head: &'a TypeExpr,
        spreads: &'a [Spread],
        whole: TypeId,
        map: bool,
    ) -> Ty {
        let first = spreads.first()?;
        let subject = self.head_subject(head);
        self.pattern_variant(head, subject)?;
        let name: Box<str> = spelled(head).into();
        let form = if map {
            "{..base, key => value}"
        } else {
            "[..base, item]"
        };
        let help = format!("write the spread in the literal its call form takes: `{name}({form})`");
        let problem = Problem::Misshapen(Misshapen::SpreadInVariant { name, map });
        self.problem_helped(first, problem, Some(help), None);
        self.each(spreads.iter().map(|x| &*x.head));
        Some(whole)
    }

    /// Reports the one spread of a literal that changes nothing in it.
    pub(super) fn spread_alone(&mut self, at: impl Into<Extent>, head: &Node, what: &'static str) {
        let what = match head.kind {
            NodeKind::CurrentValue(_) => Misshapen::ChangesNothing,
            _ => Misshapen::SpreadAlone {
                what,
                base: self.ident(head),
            },
        };
        self.misshapen(at, what);
    }

    /// Reports a list or a map with the type's name in front.
    pub(super) fn named_literal(&mut self, node: &'a Node, head: &TypeExpr, kind: &'static str) {
        let pos = head.head.pos;
        let name: Box<str> = spelled(head).into();
        let end = pos.right(name.len());
        let written = self.written(node);
        let bare = written.strip_prefix(&*name);
        let title = format!("Remove `{name}`");
        let one_line = node.head.span.end.line == pos.line;
        // One that nomi fmt would break is not shown.
        let bare = bare.filter(|x| one_line && x.chars().count() <= 100);
        let bare = bare.map(Box::from);
        let what = Misshapen::NamedLiteral { kind, name, bare };
        self.misshapen_fix(pos, what, title, (pos, end, String::new()));
    }

    /// Reports `Map[...]`, whose type is a map: a map's entries are in braces.
    fn map_in_brackets(&mut self, node: &'a Node, x: &'a ListLit, head: &TypeExpr) -> Ty {
        let pos = head.head.pos;
        let empty = x.items.is_empty() && x.spreads.is_empty();
        let bare = if empty { "{}" } else { "{key => value}" };
        let what = Misshapen::NamedLiteral {
            kind: "map",
            name: spelled(head).into(),
            bare: Some(bare.into()),
        };
        if !empty {
            self.misshapen(pos, what);
            self.each(x.spreads.iter().map(|x| &*x.head).chain(&x.items));
            return None;
        }
        let edit = (pos, node.head.span.end, bare.to_string());
        self.misshapen_fix(pos, what, format!("Write `{bare}`"), edit);
        let args = [self.hole(), self.hole()];
        self.std(Item::Map, &args)
    }

    fn list_as(&mut self, node: &'a Node, x: &'a ListLit, want: Ty) -> Ty {
        let std_head = x.type_name.as_deref().and_then(|head| self.std_head(head));
        if let (Some(head), None) = (x.type_name.as_deref(), std_head) {
            let Some(target) = self.target(node, head, false, want) else {
                self.each(&x.items);
                return None;
            };
            let Some(kind) = self.sequence_of(target.under) else {
                self.head_of_other(node.head.pos, head, false, &target);
                self.each(&x.items);
                return None;
            };
            if let Some(whole) = self.spread_in_variant(head, &x.spreads, target.whole, false) {
                self.each(&x.items);
                return Some(whole);
            }
            let owner = self.intern(super::pattern::last_name(head));
            return self.sequence_into(x, kind, &target, owner);
        }
        match (std_head, x.type_name.as_deref()) {
            (Some(Item::List), Some(head)) => self.named_literal(node, head, "list"),
            (Some(Item::Map), Some(head)) => return self.map_in_brackets(node, x, head),
            _ => {}
        }
        let said = x.type_name.as_deref().filter(|_| std_head.is_some());
        let want = match said.and_then(|head| self.said_by_alias(head)) {
            Some(said) => want.filter(|&x| self.base(x) == said).or(Some(said)),
            None => want,
        };
        // `Vector[1]` is a vector, and no `type` over one.
        let (whole, under) = match (std_head, want) {
            (Some(_), Some(want)) => {
                let (whole, base) = (self.resolved(want), self.base(want));
                ((whole != base).then_some(whole), Some(base))
            }
            _ => self.wanted_target(want),
        };
        let mut kind = under.and_then(|x| self.sequence_of(x));
        if let Some(head) = std_head {
            let same = kind == Some(head);
            if !same {
                return self.sequence(x, head, want, None);
            }
            kind = Some(head);
        }
        if let (Some(whole), Some(under), Some(kind)) = (whole, under, kind) {
            let of = self.takes_apart(whole);
            let ty = self.sequence(x, kind, Some(under), of)?;
            return Some(self.built(whole, under, ty));
        }
        let kind = match kind {
            Some(kind) => kind,
            None if !x.spreads.is_empty() && !self.is_iter(want) => self.spread_kind(x),
            None => Item::List,
        };
        self.sequence(x, kind, want, None)
    }

    /// Checks what is in a literal whose head has an error, each by itself.
    fn each(&mut self, items: impl IntoIterator<Item = &'a Node>) {
        for node in items {
            self.expr(node);
        }
    }

    fn is_iter(&self, ty: Ty) -> bool {
        self.is(ty, Item::Iter)
    }

    /// A literal that spreads others is the kind the first is.
    fn spread_kind(&mut self, x: &'a ListLit) -> Item {
        for spread in &x.spreads {
            let ty = self.peek(&spread.head, None);
            let Some(ty) = ty else {
                continue;
            };
            let ty = self.base(ty);
            if let Some(kind) = self.sequence_of(ty) {
                return kind;
            }
        }
        Item::List
    }

    /// The type of `node` where a `want` is asked for. It is checked again
    /// after this, which leaves nothing found.
    pub(super) fn peek(&mut self, node: &'a Node, want: Ty) -> Ty {
        self.quietly(|c| {
            let ty = c.expr_wanting(node, want);
            ty.map(|ty| c.resolved(ty))
        })
    }

    /// Runs `check`, and leaves nothing it found.
    pub(super) fn quietly<T>(&mut self, check: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.point();
        let result = check(self);
        self.back_to(before);
        result
    }

    /// The items of a literal under a head, each for the head's element.
    fn sequence_into(&mut self, x: &'a ListLit, kind: Item, target: &Target, owner: Name) -> Ty {
        if !x.spreads.is_empty() {
            let of = self.takes_apart(target.whole);
            let ty = self.sequence(x, kind, Some(target.under), of)?;
            self.attempt(Mode::Assign, target.under, ty);
            return Some(self.resolved(target.whole));
        }
        let args = self.args_of(target.under, kind).map(<[TypeId]>::to_vec);
        let item = args.and_then(|x| x.first().copied())?;
        for node in &x.items {
            let have = self.expr_as(node, item);
            if let Some(have) = have {
                if !self.unify(Mode::Assign, item, have) {
                    // A subtype's literal is one of what it is a subtype of.
                    let what = match self.program().is_subtype(target.whole) {
                        true => Misfit::At(part_misfits(kind).0),
                        false => Misfit::Entry {
                            owner,
                            part: "element",
                        },
                    };
                    self.mismatch(what, node, item, have);
                }
            }
        }
        Some(self.resolved(target.whole))
    }

    /// The type whose own values a literal of `whole` may spread.
    fn takes_apart(&mut self, whole: TypeId) -> Option<DeclId> {
        let base = self.base(whole);
        self.named(base).map(|x| x.0)
    }

    /// The items and the spreads of a literal that builds an `of`, when that
    /// is a `type` over the `kind`.
    fn sequence(&mut self, x: &'a ListLit, kind: Item, want: Ty, of: Option<DeclId>) -> Ty {
        let args = want.and_then(|ty| {
            let ty = self.resolved(ty);
            let args = self
                .args_of(ty, kind)
                .or_else(|| self.args_of(ty, Item::Iter));
            args.map(<[TypeId]>::to_vec)
        });
        let item = args.and_then(|x| x.first().copied());
        let item = if x.spreads.is_empty() {
            match item {
                Some(item) => self.items_as(&x.items, item, part_misfits(kind).0),
                None => self.joined_items(&x.items, part_misfits(kind).0, Some(x)),
            }
        } else if let Some(item) = item.filter(|&x| !self.unsolved(Some(x))) {
            self.spread_as(x, kind, item, of)
        } else {
            self.spread(x, kind, of)
        }?;
        self.std(kind, &[item])
    }

    /// The one type of `items`, each asked to be an `item`.
    fn items_as(&mut self, items: &'a [Node], item: TypeId, what: &'static str) -> Ty {
        if self.unsolved(Some(item)) {
            let typed = !self.open(item) && !items.is_empty() && self.says_something(item);
            if !typed {
                return self.joined_items(items, what, None);
            }
            let mut joined = None;
            for node in items {
                if let Some(ty) = self.expr_as(node, item) {
                    joined = Some(self.join_item(joined, ty, node, what));
                }
            }
            return joined;
        }
        for node in items {
            if let Some(ty) = self.expr_as(node, item) {
                self.must_fit(what, node, item, ty);
            }
        }
        Some(item)
    }

    /// Whether an item type that is not known whole still says how to read a
    /// lambda, a number or a subtype.
    fn says_something(&mut self, item: TypeId) -> bool {
        self.holds_number_type(item)
            || self.without_subtypes(item) != self.resolved(item)
            || self.any_part(item, |_, kind| matches!(kind, TypeKind::Func(_)))
    }

    /// The one type of `items`, or a hole when there is none. `of` is the
    /// literal that has them, where nothing asks for its type.
    fn joined_items(
        &mut self,
        items: &'a [Node],
        what: &'static str,
        of: Option<&'a ListLit>,
    ) -> Ty {
        let mut joined: Ty = None;
        let mut found = Vec::new();
        let mut peers = self.peers(items.iter());
        let mut unresolved = false;
        for node in items {
            let before = self.program().diagnostics.len();
            let ty = self.next_item(node, joined);
            // Its first `.Variant` says it for all of them, but for one where
            // another type is asked for.
            let bare = |x: &Diagnostic| match x.problem {
                Problem::VariantWithoutEnum { place, .. } => !matches!(place, Asked::Type(_)),
                _ => false,
            };
            let mut found_now = self.program().diagnostics.split_off(before);
            if joined.is_none() && found.is_empty() && !unresolved {
                self.first_says(node, &mut found_now);
            }
            let now = found_now.iter().any(bare);
            let kept = found_now.into_iter().filter(|x| !unresolved || !bare(x));
            self.program().diagnostics.extend(kept);
            unresolved |= now;
            if let Some(ty) = ty {
                found.push((Leaves::of(node), ty));
                let said = self.program().diagnostics.len();
                let item = self.join_item(joined, ty, node, what);
                let list = of.filter(|_| what == part_misfits(Item::List).0);
                if let (Some(list), Some(have)) = (list, joined) {
                    self.help_to_annotate(said, &Joined::Items(list), have, ty);
                }
                self.learn_peers(&mut peers, item);
                joined = Some(item);
            }
        }
        self.drop_peers(peers);
        if items.is_empty() {
            return Some(self.hole());
        }
        joined.map(|x| self.narrow_literals(x, &found))
    }

    /// An item after others of type `have`, which reads a literal that says
    /// less by itself.
    fn next_item(&mut self, node: &'a Node, have: Ty) -> Ty {
        let Some(have) = have else {
            return self.expr(node);
        };
        let is = |kind: DeclKind| {
            move |program: &crate::program::Program, x: &TypeKind| match x {
                TypeKind::Named(decl, _) => program.decls[*decl].kind == kind,
                _ => false,
            }
        };
        let of_seq = |program: &crate::program::Program, x: &TypeKind| match x {
            TypeKind::Named(decl, _) => {
                program.known.is(*decl, Item::Vector)
                    || program.known.is(*decl, Item::Set)
                    || program.decls[*decl].kind == DeclKind::Distinct
            }
            _ => false,
        };
        let asks = self.any_part(have, is(DeclKind::Enum))
            || holds_unnamed(node, Unnamed::Struct) && self.any_part(have, is(DeclKind::Struct))
            || holds_number(node) && self.holds_number_type(have)
            || holds_unnamed(node, Unnamed::Collection) && self.any_part(have, of_seq);
        if asks {
            let have = self.without_subtypes(have);
            return self.expr_as(node, have);
        }
        self.expr(node)
    }

    fn join_item(&mut self, have: Ty, ty: TypeId, node: &'a Node, what: &'static str) -> TypeId {
        let Some(have) = have else {
            return ty;
        };
        let (have, ty) = (self.resolved(have), self.resolved(ty));
        if have == ty {
            return have;
        }
        if (self.open(have) || self.open(ty)) && self.attempt(Mode::Same, have, ty) {
            return self.resolved(have);
        }
        if let Some(joined) = self.subtype_join(have, ty) {
            return joined;
        }
        if self.is_never(have) {
            return ty;
        }
        if self.is_never(ty) {
            return have;
        }
        let joined = self.embeds_join(have, ty);
        if joined == have && !self.assignable(have, ty) {
            self.mismatch(what, node, have, ty);
        }
        joined
    }

    // Spreads.

    /// `[..base, item]` where the element is known: the items first, then
    /// what is spread.
    fn spread_as(&mut self, x: &'a ListLit, kind: Item, item: TypeId, of: Option<DeclId>) -> Ty {
        for node in &x.items {
            if let Some(ty) = self.expr_as(node, item) {
                self.must_fit(part_misfits(kind).0, node, item, ty);
            }
        }
        let want = self.std(kind, &[item])?;
        for spread in &x.spreads {
            let Some(ty) = self.expr_as(&spread.head, want) else {
                continue;
            };
            let Some(given) = self.spread_item(spread, kind, ty, of) else {
                self.not_spreadable(spread, kind, ty);
                return None;
            };
            if !self.attempt(Mode::Assign, item, given) {
                let said = self.program().diagnostics.len();
                self.mismatch(part_misfits(kind).1, spread, item, given);
                let of = Joined::Each {
                    values: vec![(&*spread.head, ty)],
                    spread: Some((kind, &[], Some(item))),
                };
                self.help_to_annotate(said, &of, item, given);
            }
        }
        Some(item)
    }

    /// What a value of `ty` gives that is spread into a `kind`: any `Iter`
    /// gives its elements, and so does an `of`, which the literal builds. The
    /// old value, a bare `..`, must be a `kind`.
    fn spread_item(
        &mut self,
        spread: &'a Spread,
        kind: Item,
        ty: TypeId,
        of: Option<DeclId>,
    ) -> Ty {
        let base = self.base(ty);
        let inner = match of.is_some() && self.takes_apart(ty) == of {
            true => self.inner_of(base).map(|x| self.base(x)),
            false => None,
        };
        let own = inner.filter(|&x| self.sequence_of(x).is_some());
        let bare = matches!(spread.head.kind, NodeKind::CurrentValue(_));
        if bare && self.sequence_of(own.unwrap_or(base)) != Some(kind) {
            return None;
        }
        let item = self.element_of(own.unwrap_or(ty))?;
        let (own, walk) = (own.is_some(), None);
        let step = elaborate::Spread { item, own, walk };
        self.note(spread.head.head.id, Step::Spread(step));
        Some(item)
    }

    fn not_spreadable(&mut self, spread: &'a Spread, kind: Item, ty: TypeId) {
        if self.is_refused(ty) {
            return;
        }
        let ty = self.resolved(ty);
        let into = kind_name(kind);
        let bare = matches!(spread.head.kind, NodeKind::CurrentValue(_));
        let help = self.own_spread(spread, ty);
        self.problem_helped(
            spread,
            Problem::NotSpreadable { into, ty, bare },
            help,
            None,
        );
    }

    /// Where a value of `ty`, a `type` over a collection, can be spread, and
    /// how to take the collection out of it.
    fn own_spread(&mut self, spread: &Spread, ty: TypeId) -> Option<String> {
        let base = self.base(ty);
        let decl = self.takes_apart(base)?;
        let inner = self.inner_of(base)?;
        let inner = self.base(inner);
        if self.opaque_outside(decl).is_some() {
            return None;
        }
        let value = match &spread.head.kind {
            NodeKind::Ident(x) => &*x.name,
            _ => "value",
        };
        let (literal, part) = match self.sequence_of(inner) {
            Some(kind) => (format!("[..{value}, item]"), kind_name(kind)),
            None if self.is(Some(inner), Item::Map) => {
                (format!("{{..{value}, key => value}}"), "map")
            }
            None => return None,
        };
        let name = self.text(self.name_of(decl));
        Some(format!(
            "{} {name} spreads only in a literal of {name}, `{name}{literal}`; to spread its \
             {part} here, take it out first: `{name}({part}) = {value}`",
            article(name)
        ))
    }

    /// `[..base, item]` where nothing says what the element is: what is
    /// spread first, then the items.
    fn spread(&mut self, x: &'a ListLit, kind: Item, of: Option<DeclId>) -> Ty {
        let mut joined: Ty = None;
        for spread in &x.spreads {
            self.spreads_old(&spread.head);
            let ty = match joined.filter(|&x| !self.open(x)) {
                Some(item) => {
                    let want = self.std(kind, &[item])?;
                    self.expr_as(&spread.head, want)
                }
                None => self.expr(&spread.head),
            };
            let given = ty.and_then(|ty| self.spread_item(spread, kind, ty, of));
            let Some(given) = given else {
                if let Some(ty) = ty {
                    self.not_spreadable(spread, kind, ty);
                }
                for node in &x.items {
                    self.expr(node);
                }
                return None;
            };
            joined = match joined {
                None => Some(given),
                Some(have) if self.attempt(Mode::Same, have, given) => Some(have),
                Some(have) => match self.subtype_join(have, given) {
                    Some(joined) => Some(joined),
                    None => {
                        let said = self.program().diagnostics.len();
                        self.mismatch(part_misfits(kind).1, spread, have, given);
                        self.help_to_annotate_spreads(said, x, kind, (have, given));
                        Some(have)
                    }
                },
            };
        }
        let mut item = self.resolved(joined?);
        let mut found = vec![(None, item)];
        for node in &x.items {
            item = self.entry(item, node, part_misfits(kind).0, &mut found);
        }
        if found.len() > 1 {
            item = self.narrow_literals(item, &found);
        }
        Some(self.resolved(item))
    }

    /// A value beside others of `have`, which it may widen.
    fn entry(
        &mut self,
        have: TypeId,
        node: &'a Node,
        what: &'static str,
        found: &mut Vec<(Option<Leaves<'a>>, TypeId)>,
    ) -> TypeId {
        let want = self.without_subtypes(have);
        let ty = match self.kind(want) {
            TypeKind::Var(_) => self.expr(node),
            _ => self.expr_as(node, want),
        };
        let Some(ty) = ty else {
            return have;
        };
        found.push((Leaves::of(node), ty));
        if self.open(have) && self.attempt(Mode::Same, have, ty) || self.fits(have, ty) {
            return have;
        }
        if let Some(joined) = self.subtype_join(have, ty) {
            return joined;
        }
        self.mismatch(what, node, have, ty);
        have
    }

    // Maps.

    pub(super) fn map(&mut self, node: &'a Node, x: &'a MapLit, want: Ty) -> Ty {
        let std_head = x.type_name.as_deref().and_then(|head| self.std_head(head));
        if let (Some(head), None) = (x.type_name.as_deref(), std_head) {
            let entries = x.entries.iter().flat_map(|x| [&*x.key, &*x.value]);
            let Some(target) = self.target(node, head, true, want) else {
                self.each(entries);
                return None;
            };
            if !self.is(Some(target.under), Item::Map) {
                self.head_of_other(node.head.pos, head, true, &target);
                self.each(entries);
                return None;
            }
            if let Some(whole) = self.spread_in_variant(head, &x.spreads, target.whole, true) {
                self.each(entries);
                return Some(whole);
            }
            let owner = Some(self.intern(super::pattern::last_name(head)));
            let of = self.takes_apart(target.whole);
            let ty = self.map_of(x, Some(target.under), owner, of)?;
            self.attempt(Mode::Assign, target.under, ty);
            return Some(self.resolved(target.whole));
        }
        match (std_head, x.type_name.as_deref()) {
            (Some(Item::Map), Some(head)) => self.named_literal(node, head, "map"),
            (Some(kind), Some(head)) => {
                let written = self.written(node);
                let map = written.find('{').map(|x| written[x..].into());
                let one_line = node.head.span.end.line == node.head.pos.line;
                let map = map.filter(|_| one_line);
                self.in_braces(node, head, kind, false, map);
                let entries = x.entries.iter().flat_map(|x| [&*x.key, &*x.value]);
                self.each(x.spreads.iter().map(|x| &*x.head).chain(entries));
                return None;
            }
            _ => {}
        }
        let (whole, under) = self.wanted_target(want);
        if let (Some(whole), Some(under)) = (whole, under) {
            if self.is(Some(under), Item::Map) {
                let of = self.takes_apart(whole);
                let ty = self.map_of(x, Some(under), None, of)?;
                return Some(self.built(whole, under, ty));
            }
        }
        self.map_of(x, want, None, None)
    }

    /// The entries of a map literal, under `owner`'s name when it has one, that
    /// builds an `of` when that is a `type` over a map.
    fn map_of(&mut self, x: &'a MapLit, want: Ty, owner: Option<Name>, of: Option<DeclId>) -> Ty {
        let misfit = |part: &'static str, what: &'static str| match owner {
            Some(owner) => Misfit::Entry { owner, part },
            None => Misfit::At(what),
        };
        let key_misfit = misfit("key", "map key type mismatch");
        let value_misfit = misfit("value", "map value type mismatch");
        let args = want.and_then(|ty| {
            let ty = self.resolved(ty);
            self.args_of(ty, Item::Map).map(<[TypeId]>::to_vec)
        });
        let asked = match args.as_deref() {
            Some(&[key, value]) => Some((key, value)),
            _ => None,
        };
        if !x.spreads.is_empty() {
            return self.map_update(x, asked, of);
        }
        if let Some((key, value)) = asked {
            if !self.unsolved(Some(key)) && !self.unsolved(Some(value)) {
                for entry in &x.entries {
                    if let Some(ty) = self.expr_as(&entry.key, key) {
                        self.must_fit(key_misfit.clone(), &entry.key, key, ty);
                    }
                    if let Some(ty) = self.expr_as(&entry.value, value) {
                        self.must_fit(value_misfit.clone(), &entry.value, value, ty);
                    }
                }
                return self.std(Item::Map, &[key, value]);
            }
        }
        let asked = asked.filter(|&(key, value)| {
            !self.open(key)
                && !self.open(value)
                && (self.says_something(key) || self.says_something(value))
        });
        let mut keys: Ty = None;
        let mut values: Ty = None;
        let mut found = (Vec::new(), Vec::new());
        let before = self.program().diagnostics.len();
        let mut key_peers = self.peers(x.entries.iter().map(|x| &*x.key));
        let mut value_peers = self.peers(x.entries.iter().map(|x| &*x.value));
        for entry in &x.entries {
            let key = match asked {
                Some((key, _)) => self.expr_as(&entry.key, key),
                None => self.next_item(&entry.key, keys),
            };
            let value = match asked {
                Some((_, value)) => self.expr_as(&entry.value, value),
                None => self.next_item(&entry.value, values),
            };
            if let Some(ty) = key {
                found.0.push((Leaves::of(&entry.key), ty));
                keys = Some(self.join_item(keys, ty, &entry.key, "map key type mismatch"));
            }
            if let Some(ty) = value {
                found.1.push((Leaves::of(&entry.value), ty));
                values = Some(self.join_item(values, ty, &entry.value, "map value type mismatch"));
            }
            if let Some(key) = keys {
                self.learn_peers(&mut key_peers, key);
            }
            if let Some(value) = values {
                self.learn_peers(&mut value_peers, value);
            }
        }
        self.drop_peers(key_peers);
        self.drop_peers(value_peers);
        if asked.is_none() {
            keys = keys.map(|x| self.narrow_literals(x, &found.0));
            values = values.map(|x| self.narrow_literals(x, &found.1));
        }
        let empty = x.entries.is_empty();
        // A `.Variant` without its enum leaves the whole without a type.
        let bare = |x: &Diagnostic| matches!(x.problem, Problem::VariantWithoutEnum { .. });
        if self.program().diagnostics[before..].iter().any(bare) {
            return None;
        }
        // An entry with an error says nothing of its side, now or later.
        let mut side = |x: Ty| match x {
            Some(x) => x,
            None if empty => self.hole(),
            None => self.program().types.unknown(),
        };
        let (key, value) = (side(keys), side(values));
        self.std(Item::Map, &[key, value])
    }

    /// `{..base, key => value}`, whose values may read `old`.
    fn map_update(
        &mut self,
        x: &'a MapLit,
        asked: Option<(TypeId, TypeId)>,
        of: Option<DeclId>,
    ) -> Ty {
        let asked = asked.filter(|x| !self.unsolved(Some(x.0)) && !self.unsolved(Some(x.1)));
        let mut have = asked;
        // What stands before every spread has no old value.
        let first = x.spreads.first().map_or(0, |x| x.at as usize);
        for spread in &x.spreads {
            self.spreads_old(&spread.head);
            let want = match have {
                Some((key, value)) if !self.open(key) && !self.open(value) => {
                    self.std(Item::Map, &[key, value])
                }
                _ => None,
            };
            let ty = self.expr_wanting(&spread.head, want);
            let under = ty.and_then(|ty| {
                let base = self.base(ty);
                match of.is_some() && self.takes_apart(ty) == of {
                    true => self.under(ty),
                    false => Some(base),
                }
            });
            let args = under.and_then(|ty| self.args_of(ty, Item::Map).map(<[TypeId]>::to_vec));
            let Some(&[key, value]) = args.as_deref() else {
                if let Some(ty) = ty {
                    self.not_spreadable(spread, Item::Map, ty);
                }
                for (i, entry) in x.entries.iter().enumerate() {
                    self.expr(&entry.key);
                    match i < first {
                        true => self.expr(&entry.value),
                        false => self.new_value(&entry.value),
                    };
                }
                return None;
            };
            let base = ty.map(|ty| self.base(ty));
            if base.is_some_and(|x| self.inner_of(x).is_some()) {
                let item = self
                    .program()
                    .types
                    .intern(TypeKind::Tuple([key, value].into()));
                let (own, walk) = (true, None);
                let step = elaborate::Spread { item, own, walk };
                self.note(spread.head.head.id, Step::Spread(step));
            }
            have = match have {
                None => Some((key, value)),
                Some((k, v)) => {
                    let fits = self.fits(k, key) && self.fits(v, value);
                    let joined = if fits {
                        Some((k, v))
                    } else {
                        let key = self.subtype_join(k, key);
                        let value = self.subtype_join(v, value);
                        key.zip(value)
                    };
                    if joined.is_none() {
                        let want = self.std(Item::Map, &[k, v])?;
                        self.mismatch("map spread type mismatch", spread, want, ty?);
                    }
                    joined.or(Some((k, v)))
                }
            };
        }
        if let ([], [spread]) = (&x.entries[..], &x.spreads[..]) {
            self.spread_alone(spread, &spread.head, NO_ENTRIES);
        }
        let (mut key, mut value) = have?;
        let mut keys = vec![(None, self.resolved(key))];
        let mut values = vec![(None, self.resolved(value))];
        for (i, entry) in x.entries.iter().enumerate() {
            key = match asked {
                Some((key, _)) => self.entry_as(key, &entry.key),
                None => self.entry(key, &entry.key, "map spread key type mismatch", &mut keys),
            };
            let mut enter = |c: &mut Self| match asked {
                Some((_, value)) => c.entry_as(value, &entry.value),
                None => {
                    let what = "map spread value type mismatch";
                    c.entry(value, &entry.value, what, &mut values)
                }
            };
            value = match i < first {
                true => enter(self),
                false => {
                    self.updates_with(&entry.value);
                    let old = Old::of(value, true, &entry.value);
                    self.updating(old, enter)
                }
            };
        }
        if keys.len() > 1 || values.len() > 1 {
            key = self.narrow_literals(key, &keys);
            value = self.narrow_literals(value, &values);
        }
        let (key, value) = (self.resolved(key), self.resolved(value));
        self.std(Item::Map, &[key, value])
    }

    fn entry_as(&mut self, want: TypeId, node: &'a Node) -> TypeId {
        if let Some(ty) = self.expr_as(node, want) {
            self.must_fit("map spread value type mismatch", node, want, ty);
        }
        want
    }

    // Typed literals.

    /// A string literal where a type that reads literals is asked for: it is
    /// checked as that type's own.
    pub(super) fn text_as(&mut self, node: &'a Node, want: TypeId) -> Ty {
        let parts = match &node.kind {
            NodeKind::StringLit(_) => &[][..],
            NodeKind::StringInterp(x) => &x.parts,
            _ => return None,
        };
        let read = self.reads_literals(want)?;
        self.slots(parts);
        let (decl, args) = self.named(want)?;
        self.note_tagged(node, parts, (Item::CheckedLiteral, decl), read, None);
        if args.is_empty() {
            return Some(want);
        }
        let text = match &node.kind {
            NodeKind::StringLit(x) => x.value.to_string(),
            _ => statics(parts),
        };
        let ty = self.fresh(decl, None)?;
        Some(self.checked_literal(node, &text, ty, Some(want)))
    }

    /// The impl by which a string written where a `ty` is asked for is
    /// checked as one, and what its slots take.
    pub(super) fn reads_literals(&mut self, ty: TypeId) -> Option<(ImplId, Ty)> {
        if self.is(Some(ty), Item::String) || self.named(ty).is_none() {
            return None;
        }
        let of = self.known(Item::CheckedLiteral)?;
        let (by, args) = self.impls_for(of, ty).into_iter().next()?;
        Some((by, args.first().copied().flatten()))
    }

    /// Notes that `node`, a string with `parts`, is read by `tag`'s impl `by`
    /// of `interface`, each slot of which takes a `slot`. `error` is what
    /// refuses one read when the program is compiled.
    fn note_tagged(
        &mut self,
        node: &Node,
        parts: &'a [StringPart],
        (interface, tag): (Item, DeclId),
        (by, slot): (ImplId, Ty),
        error: Ty,
    ) {
        let checked = interface == Item::CheckedLiteral;
        let error = match checked {
            true => self.std(Item::LiteralError, &[]),
            false => error,
        };
        let step = Tagged {
            tag,
            by,
            checked,
            slot,
            failure: error.map(Display::of),
        };
        self.note(node.head.id, Step::Tagged(step));
        for part in parts {
            if let (StringPart::Expr(x), Some(slot)) = (part, slot) {
                self.note(x.expr.head.id, Step::Place(Place::of(slot)));
                self.slot_takes(&x.expr, slot, tag);
            }
        }
    }

    /// Reports the `value` of a slot that the literals of `tag` do not take.
    fn slot_takes(&mut self, value: &'a Node, slot: TypeId, tag: DeclId) {
        let Some(ty) = self.type_at(value).filter(|&x| !self.is_refused(x)) else {
            return;
        };
        let ty = self.resolved(ty);
        let pos = value.head.pos;
        let takes = match self.program().as_interface(slot).map(|x| x.0) {
            Some(interface) => {
                let is_value = self.program().interfaces_of(ty).is_some();
                if is_value && self.guaranteed(ty, interface, false) == Some(false) {
                    let at = (None, pos);
                    let (pos, mut lack) = self.unguaranteed((ty, interface), at, None, false);
                    if let Lack::Unguaranteed(of) = &mut lack {
                        // A slot has no type parameter to give it.
                        of.help = match self.program().is_std(ty, Item::Iter) {
                            true => "an `Iter` is a lazy sequence; collect it with \
                                     `Iter.to_list()` first"
                                .into(),
                            false => {
                                let asked = self.text(self.name_of(interface));
                                format!("a slot's value must have a type that implements {asked}")
                                    .into()
                            }
                        };
                    }
                    return self.lack(pos, lack);
                }
                let asks = Asks::Slot(self.text(self.name_of(tag)).into());
                if self.lacks_parts(pos, ty, interface, asks) {
                    return;
                }
                self.lacking(ty, interface, false).is_empty()
            }
            None => self.unify(Mode::Same, slot, ty),
        };
        if !takes {
            let tag = self.name_of(tag);
            self.lack(pos, Lack::Slot { ty, slot, tag });
        }
    }

    fn slots(&mut self, parts: &'a [StringPart]) {
        for part in parts {
            if let StringPart::Expr(x) = part {
                self.expr(&x.expr);
            }
        }
    }

    /// `Tag"…"`
    pub(super) fn tagged(&mut self, node: &'a Node, x: &'a TaggedString, want: Ty) -> Ty {
        let html = self.known(Item::Html);
        if let Some(Found::Decl(tag)) = self.find(&x.tag).filter(|_| html.is_some()) {
            if Some(tag) == html {
                self.used(tag_at(node, x), Means::Decl(tag), None);
                let whole = self.program().types.named(tag, &[]);
                return self.html(node, x, whole);
            }
        }
        self.slots(&x.parts);
        let at = tag_at(node, x);
        let Some(Found::Decl(tag)) = self.find(&x.tag) else {
            let found = self.find(&x.tag);
            if matches!(found, Some(Found::Unresolved)) {
                let tag = self.intern(&x.tag);
                self.problem(at, crate::diagnostic::Problem::TagIsBinding { tag });
            } else if !matches!(found, Some(Found::Module(_))) {
                let tag = self.intern(&x.tag);
                let shape = match (x.raw, x.triple) {
                    (true, _) => format!("``{}`...` ``", x.tag),
                    (_, true) => format!("`{}\"\"\"...\"\"\"`", x.tag),
                    _ => format!("`{}\"...\"`", x.tag),
                };
                let shape = shape.into();
                let help = self.declared.program.type_import(&x.tag);
                let problem = crate::diagnostic::Problem::NoLiteralTag { tag, shape };
                self.problem_helped(at, problem, help, None);
            }
            return None;
        };
        self.used(at, Means::Decl(tag), None);
        if self.program().decls[tag].kind == DeclKind::Interface {
            let name = self.name_of(tag);
            self.problem(at, Problem::TagIsInterface { name });
            return None;
        }
        let mut whole = self.fresh(tag, None)?;
        if let Some(Shape::Alias { target }) = self.shape_of(whole) {
            whole = target;
        }
        let fixed = !x.parts.iter().any(|x| matches!(x, StringPart::Expr(_)));
        for (item, checked) in [(Item::Literal, false), (Item::CheckedLiteral, true)] {
            let Some(interface) = self.known(item) else {
                continue;
            };
            let found = self.impls_for(interface, whole);
            let Some((by, [slot, result])) = found.first().map(|x| (x.0, &x.1[..])) else {
                continue;
            };
            let of = self.named(whole).map_or(tag, |x| x.0);
            if !checked && self.second_handler(at, tag, of, interface) {
                return None;
            }
            let mut ty = (*result)?;
            let error = self.args_of(ty, Item::Result).map(|x| x[1]);
            let error = error.filter(|_| fixed);
            self.note_tagged(node, &x.parts, (item, of), (by, *slot), error);
            if checked {
                return Some(self.checked_literal(node, &statics(&x.parts), ty, want));
            }
            if let Some(typed) = self.regex_literal(x, ty) {
                ty = typed;
            }
            if fixed && self.is(Some(ty), Item::Result) {
                return self.args_of(ty, Item::Result)?.first().copied();
            }
            return Some(ty);
        }
        self.problem(
            at,
            crate::diagnostic::Problem::NoLiteralHandler {
                name: self.declared.program.decls[tag].name,
            },
        );
        None
    }

    /// Reports a literal of the type `of`, whose tag is `tag`, when the type
    /// has a `from_fragments` beside that of its impl of `interface`: its own,
    /// or the first by the name of the interface that declares it.
    fn second_handler(&mut self, at: Pos, tag: DeclId, of: DeclId, interface: DeclId) -> bool {
        let handler = self.intern("from_fragments");
        let program = &self.declared.program;
        let named = |x: DeclId| program.decls[x].name;
        let declares = |x: DeclId| program.members.contains_key(&(x, handler));
        let rivals = self
            .provided(of, handler)
            .filter(|x| x.interface != Some(interface) && x.interface.is_none_or(declares));
        let written = rivals.filter_map(|x| Some((x.interface.map(named), x.item?)));
        let first = written.min_by_key(|x| x.0.map(|x| program.text(x)));
        let Some((interface, item)) = first else {
            return false;
        };
        let line = program.decls[item].pos.line;
        let name = named(tag);
        self.problem(
            at,
            Problem::TwoLiteralHandlers {
                name,
                interface,
                line,
            },
        );
        true
    }

    /// The arguments of a checked literal's type that its place says.
    fn checked_literal(&mut self, node: &Node, text: &str, ty: TypeId, want: Ty) -> TypeId {
        let Some((decl, args)) = self.named(ty) else {
            return ty;
        };
        if args.is_empty() {
            return ty;
        }
        if let Some(want) = want.filter(|&x| !self.has_params(x)) {
            if self.named(want).is_some_and(|x| x.0 == decl) {
                self.unify(Mode::Same, want, ty);
            }
        }
        if self.known(Item::Route) == Some(decl) && self.open(args[0]) {
            let params = self.route_params(text);
            self.unify(Mode::Same, args[0], params);
        }
        if self.known(Item::Route) == Some(decl) {
            let params = self.resolved(args[0]);
            let unread = match self.kind(params).clone() {
                TypeKind::Record(fields) if !self.open(params) && !self.has_params(params) => {
                    self.unread_field(&fields)
                }
                _ => None,
            };
            if let Some(unread) = unread {
                let at = match &node.kind {
                    NodeKind::TaggedString(x) => tag_at(node, x),
                    _ => node.head.pos,
                };
                self.problem(at, Problem::RouteParams(unread.into()));
            }
        }
        self.resolved(ty)
    }

    /// What a route's path takes: a record of the parameters it names, or
    /// `Unit`.
    fn route_params(&mut self, path: &str) -> TypeId {
        let path = path.find('/').map_or("", |start| &path[start..]);
        let names = path.split('/').filter_map(|segment| {
            let name = segment.strip_prefix('{')?.strip_suffix('}')?;
            let name = name.strip_suffix("...").unwrap_or(name);
            (!matches!(name, "" | "$")).then_some(name)
        });
        let mut names: Vec<&str> = names.collect();
        names.sort_unstable();
        let Some(string) = self.std(Item::String, &[]).filter(|_| !names.is_empty()) else {
            return self.unit();
        };
        let fields = names.into_iter().map(|name| (self.intern(name), string));
        let fields = fields.collect();
        self.program().types.intern(TypeKind::Record(fields))
    }

    /// Each impl of `interface` for `ty`, with the interface's arguments.
    pub(super) fn impls_for(
        &mut self,
        interface: crate::arena::DeclId,
        ty: TypeId,
    ) -> Vec<(ImplId, Vec<Ty>)> {
        let ty = self.resolved(ty);
        let infer = &mut self.body.infer;
        let found = infer.answers(&mut self.declared.program, interface, ty);
        let mut out = Vec::new();
        for answer in found {
            let before = self.body.infer.snapshot();
            self.unify(Mode::Same, answer.receiver, ty);
            let args = answer.args.iter();
            let args = args.map(|x| x.map(|x| self.resolved(x))).collect();
            self.body.infer.rollback(before);
            out.push((answer.by, args));
        }
        out
    }
}
