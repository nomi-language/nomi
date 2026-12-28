//! The numbers an expression can be, and the subtype that proves.

use nomi_num::{Decimal, Int};
use nomi_syntax::ast::{Binary, Block, Call, Node, NodeId, NodeKind, StringPart, Syntax};

use crate::arena::{DeclId, LocalId, TypeId};
use crate::declare::Part;
use crate::known::Item;
use crate::program::Means;
use crate::range::{earlier, later, End, Family, Range};
use crate::rational::Rational;
use crate::types::TypeKind;

use super::block::{tail, ungrouped};
use super::syntax::{argument, is_literal};
use super::{Checker, Ty};

/// What is known of a value besides its type.
#[derive(Clone, Debug)]
pub(super) enum Proof {
    In(Family, Range),
    /// A string or a collection that is not empty.
    Holds,
}

/// The subtype of each type that holds something, by what it is over.
const NON_EMPTY: [(Item, Item); 5] = [
    (Item::List, Item::NonEmptyList),
    (Item::Vector, Item::NonEmptyVector),
    (Item::Map, Item::NonEmptyMap),
    (Item::Set, Item::NonEmptySet),
    (Item::String, Item::NonEmptyString),
];

/// The functions that count what a value holds.
const COUNTS: [(Item, &str); 6] = [
    (Item::String, "length"),
    (Item::List, "length"),
    (Item::Vector, "length"),
    (Item::Map, "size"),
    (Item::Set, "size"),
    (Item::Iter, "count"),
];

/// The functions between whole numbers and a `Duration`: what makes one, what
/// counts it, and how many nanoseconds the unit is.
const UNITS: [(&str, &str, i64); 6] = [
    ("nanoseconds", "as_nanos", 1),
    ("microseconds", "as_micros", 1_000),
    ("milliseconds", "as_millis", 1_000_000),
    ("seconds", "as_seconds", 1_000_000_000),
    ("minutes", "as_minutes", 60_000_000_000),
    ("hours", "as_hours", 3_600_000_000_000),
];

/// The function of its interface that an operator calls.
fn method_of(op: &str) -> Option<&'static str> {
    Some(match op {
        "+" => "add",
        "-" => "subtract",
        "*" => "multiply",
        "/" => "divide",
        _ => return None,
    })
}

/// A block, or an expression in the place of one.
#[derive(Clone, Copy)]
enum Branch<'a> {
    Block(&'a Syntax<Block>),
    Node(&'a Node),
}

impl<'a> Branch<'a> {
    /// The expression whose value the branch has.
    fn value(self) -> Option<&'a Node> {
        match self {
            Branch::Block(x) => tail(&x.kind),
            Branch::Node(node) => match &node.kind {
                NodeKind::Block(x) => tail(x),
                _ => Some(node),
            },
        }
    }
}

/// The branches whose value an `if` or a `case` has.
fn branches(node: &Node) -> Option<Vec<Branch<'_>>> {
    match &node.kind {
        NodeKind::If(x) if x.cond_pattern.is_none() => {
            let otherwise = x.otherwise.as_deref()?;
            Some(vec![Branch::Block(&x.then), Branch::Node(otherwise)])
        }
        NodeKind::Case(x) => {
            let arms = x.branches.iter();
            Some(arms.map(|x| Branch::Node(&x.kind.body)).collect())
        }
        _ => None,
    }
}

/// The one value a number literal is, as a number of `family`. The inner
/// range is unknown for a float that is no number.
pub(super) fn literal_range(node: &Node, family: Family) -> Option<Range> {
    let node = ungrouped(node);
    if let NodeKind::Unary(x) = &node.kind {
        if x.op.0 != "-" || matches!(ungrouped(&x.right).kind, NodeKind::Unary(_)) {
            return None;
        }
        return literal_range(&x.right, family).map(|x| x.negated());
    }
    let decimal = |text: &str| Rational::from_decimal(&Decimal::parse_lexeme(text)?);
    let value = match (&node.kind, family) {
        (NodeKind::IntLit(_), Family::Duration) => return None,
        (NodeKind::IntLit(x), _) => Rational::from(x.value.clone()),
        (NodeKind::FloatLit(x), Family::Decimal) => decimal(&x.lexeme)?,
        (NodeKind::FloatLit(x), Family::Float) => match Rational::from_f64(x.value) {
            Some(value) => value,
            None => return Some(Range::default()),
        },
        (NodeKind::DecimalLit(x), Family::Decimal) => decimal(&x.lexeme)?,
        (NodeKind::PercentLit(x), Family::Decimal | Family::Float) => {
            let text = x.lexeme.strip_suffix('%').unwrap_or(&x.lexeme);
            let hundredth = Rational::new(&Int::ONE, &Int::from(100i64))?;
            let value = decimal(text)?.times(&hundredth);
            match family {
                // The nearest float, which the literal is.
                Family::Float => Rational::from_f64(value.to_f64())?,
                _ => value,
            }
        }
        _ => return None,
    };
    Some(Range::point(value))
}

/// The ends a rule written as comparisons with literals says, and whether
/// they are all it says.
fn rule_bounds(rule: &Node) -> (Range, bool) {
    let none = (Range::default(), false);
    let NodeKind::Lambda(x) = &rule.kind else {
        return none;
    };
    let ([param], [_]) = (&x.params[..], &x.body.kind.stmts[..]) else {
        return none;
    };
    let Some(body) = tail(&x.body.kind) else {
        return none;
    };
    let mut range = Range::full();
    let mut exact = true;
    bounds_in(body, &param.name, &mut range, &mut exact);
    if range.low.is_none() && range.high.is_none() {
        return none;
    }
    (range, exact)
}

fn bounds_in(node: &Node, param: &str, range: &mut Range, exact: &mut bool) {
    let is_param = |node: &Node| match &ungrouped(node).kind {
        NodeKind::Ident(x) => &*x.name == param,
        _ => false,
    };
    let NodeKind::Binary(x) = &ungrouped(node).kind else {
        *exact = false;
        return;
    };
    if x.op.0 == "and" {
        bounds_in(&x.left, param, range, exact);
        bounds_in(&x.right, param, range, exact);
        return;
    }
    let (literal, op) = if is_param(&x.left) {
        (&x.right, x.op.0)
    } else if is_param(&x.right) {
        (&x.left, mirrored(x.op.0))
    } else {
        *exact = false;
        return;
    };
    let is_int = holds_only_int(literal);
    let value = literal_range(literal, Family::Int).filter(|_| is_int);
    let Some(value) = value.as_ref().and_then(Range::as_point) else {
        *exact = false;
        return;
    };
    match compared_to(op, value) {
        Some(said) if op != "!=" => {
            let (low, high) = (range.low.take(), range.high.take());
            let said = said.normal(Family::Int);
            range.low = later(&low, &said.low);
            range.high = earlier(&high, &said.high);
        }
        _ => *exact = false,
    }
}

fn holds_only_int(node: &Node) -> bool {
    match &node.kind {
        NodeKind::IntLit(_) => true,
        NodeKind::GroupedExpr(x) => holds_only_int(&x.expr),
        NodeKind::Unary(x) => x.op.0 == "-" && holds_only_int(&x.right),
        _ => false,
    }
}

/// `op` with its sides the other way around.
pub(super) fn mirrored(op: &str) -> &str {
    match op {
        "<" => ">",
        "<=" => ">=",
        ">" => "<",
        ">=" => "<=",
        _ => op,
    }
}

/// The values for which `x op at` is true.
pub(super) fn compared_to(op: &str, at: &Rational) -> Option<Range> {
    let at = at.clone();
    Some(match op {
        ">" => Range::between(Some(End::open(at)), None),
        ">=" => Range::between(Some(End::closed(at)), None),
        "<" => Range::between(None, Some(End::open(at))),
        "<=" => Range::between(None, Some(End::closed(at))),
        "==" => Range::point(at),
        "!=" => Range {
            except: Some(at),
            ..Range::full()
        },
        _ => return None,
    })
}

impl<'a> Checker<'_, 'a> {
    /// The family of numbers `ty` is of, or is a subtype of one of.
    pub(super) fn family_of(&mut self, ty: Ty) -> Option<Family> {
        let ty = self.base(ty?);
        let (decl, _) = self.declared.program.types.as_named(ty)?;
        let item = self.declared.program.known.item(decl)?;
        Family::ALL.into_iter().find(|x| x.base() == item)
    }

    /// `ty` and each subtype it is made from, those first.
    pub(super) fn chain(&mut self, ty: TypeId) -> Vec<TypeId> {
        let ty = self.resolved(ty);
        let mut chain = self.program().ancestors(ty);
        chain.reverse();
        chain.push(ty);
        chain.retain(|&x| self.program().is_subtype(x));
        chain
    }

    /// The range a type says, and whether that is all it says.
    pub(super) fn type_range(&mut self, ty: Ty, family: Family) -> (Range, bool) {
        let mut range = Range::unknown(true);
        let Some(ty) = ty.filter(|&x| self.family_of(Some(x)) == Some(family)) else {
            return (range, false);
        };
        let mut exact = true;
        for part in self.chain(ty) {
            let Some((decl, _)) = self.named(part) else {
                continue;
            };
            let item = self.declared.program.known.item(decl);
            let said = match item.and_then(|x| family.subtype_range(x)) {
                Some(said) => said,
                None if family == Family::Int => {
                    let (said, whole) = self.rule_range(decl);
                    exact &= whole;
                    said
                }
                None => {
                    exact = false;
                    continue;
                }
            };
            range = range.meet(&said, family);
            range.typed = true;
        }
        (range, exact)
    }

    /// What the rule of a subtype of `Int` says.
    fn rule_range(&mut self, decl: DeclId) -> (Range, bool) {
        if let Some(known) = self.rules.get(&decl) {
            return known.clone();
        }
        let rule = match self.declared.parts.get(&decl) {
            Some(Part::Node(node)) => match &node.kind {
                NodeKind::TypeDef(x) => x.rule.as_deref(),
                _ => None,
            },
            _ => None,
        };
        let mut found = rule.map_or((Range::default(), false), rule_bounds);
        found.0 = found.0.normal(Family::Int);
        self.rules.insert(decl, found.clone());
        found
    }

    /// Whether being in a range is all a value has to be to be a `want`.
    pub(super) fn is_provable(&mut self, want: TypeId, family: Family) -> bool {
        if !self.program().is_subtype(want) {
            return false;
        }
        for part in self.chain(want) {
            let Some((decl, _)) = self.named(part) else {
                continue;
            };
            let item = self.declared.program.known.item(decl);
            if item.and_then(|x| family.subtype_range(x)).is_some() {
                continue;
            }
            let of_int = {
                let parents = self.program().parents(part);
                parents.len() == 1 && self.is(Some(parents[0]), Item::Int)
            };
            if !of_int || !self.rule_range(decl).1 {
                return false;
            }
        }
        true
    }

    // What a value can be.

    fn set_range(&mut self, node: &Node, family: Family, range: Range) {
        self.body.ranges.insert(node.head.id, (family, range));
    }

    pub(super) fn value_range(&mut self, node: &'a Node, family: Family) -> Range {
        if let Some(range) = literal_range(node, family) {
            return range;
        }
        let inner = ungrouped(node);
        for node in [node, inner] {
            if let Some((of, range)) = self.body.ranges.get(&node.head.id) {
                if *of == family {
                    return range.clone();
                }
            }
        }
        if let NodeKind::Block(x) = &inner.kind {
            return match tail(x) {
                Some(tail) => self.value_range(tail, family),
                None => Range::default(),
            };
        }
        let Some(branches) = branches(inner) else {
            let ty = self.type_at(inner);
            return self.type_range(ty, family).0;
        };
        let mut whole: Option<Range> = None;
        for value in self.finishing(&branches) {
            let range = match value {
                Some(value) => self.value_range(value, family),
                None => Range::default(),
            };
            whole = Some(match whole {
                Some(whole) => whole.union(&range),
                None => range,
            });
        }
        let range = whole.unwrap_or_default();
        self.set_range(inner, family, range.clone());
        range
    }

    /// The values of the branches that have one, rather than leave.
    fn finishing(&self, branches: &[Branch<'a>]) -> Vec<Option<&'a Node>> {
        let values = branches.iter().map(|x| x.value());
        let leaves = |x: &Option<&Node>| x.is_some_and(|x| self.nothing_left(self.type_at(x)));
        values.filter(|x| !leaves(x)).collect()
    }

    /// What is known of a local besides its type.
    pub(super) fn proof_of(&self, local: LocalId) -> Option<&Proof> {
        let mut narrowed = self.body.narrowed.iter().rev();
        narrowed.find_map(|x| x.proof.as_ref().filter(|_| x.local == local))
    }

    pub(super) fn local_range(&mut self, local: LocalId, family: Family) -> Range {
        if let Some(Proof::In(of, range)) = self.proof_of(local) {
            if *of == family {
                return range.clone();
            }
        }
        let ty = self.local_type(local);
        self.type_range(ty, family).0
    }

    /// Notes what the value of a new local says of it.
    pub(super) fn bind_range(&mut self, local: LocalId, ty: Ty, value: &'a Node) {
        let proof = match self.family_of(ty) {
            Some(family) => {
                let range = self.value_range(value, family);
                if !range.known {
                    return;
                }
                Proof::In(family, range)
            }
            None if self.holds_something(value) && self.may_be_empty(ty) => Proof::Holds,
            None => return,
        };
        self.prove(local, proof);
    }

    /// The type of `node`, which was checked as a `ty`, with what its
    /// operands say of it.
    pub(super) fn ranged(&mut self, node: &'a Node, ty: Ty) -> Ty {
        let Some(family) = self.family_of(ty) else {
            return ty;
        };
        let have = ty?;
        let range = match &node.kind {
            NodeKind::Ident(_) => {
                if let Some(local) = self.local_read(node) {
                    if let Some(Proof::In(of, range)) = self.proof_of(local) {
                        if *of == family {
                            let range = range.clone();
                            self.set_range(node, family, range);
                        }
                    }
                }
                return ty;
            }
            NodeKind::Unary(x) if x.op.0 == "-" && family != Family::Duration => {
                Some(self.value_range(&x.right, family).negated())
            }
            NodeKind::Binary(x) => self.binary_range(x, family, have),
            NodeKind::Call(x) => self.call_range(x, None, family, have),
            _ => None,
        };
        let Some(range) = range else {
            return ty;
        };
        self.set_range(node, family, range.clone());
        Some(self.type_in(family, &range, have))
    }

    /// The type of a `ty` whose range is `range`: a subtype, when the range
    /// proves one that says more.
    pub(super) fn type_in(&mut self, family: Family, range: &Range, ty: TypeId) -> TypeId {
        let proved = family.subtype_of(range).filter(|_| range.typed);
        let Some(proved) = proved.and_then(|x| self.std(x, &[])) else {
            return ty;
        };
        if self.program().is_subtype(ty) {
            let family_only = self.chain(ty).into_iter().all(|part| {
                let item = self.named(part).map(|x| self.program().known.item(x.0));
                item.is_none_or(|x| x.and_then(|x| family.subtype_range(x)).is_some())
            });
            if !family_only || proved == ty || !self.program().subtype_widens(proved, ty) {
                return ty;
            }
        }
        proved
    }

    fn binary_range(&mut self, x: &'a Binary, family: Family, ty: TypeId) -> Option<Range> {
        if x.op.0 == "|>" {
            return match &ungrouped(&x.right).kind {
                NodeKind::Call(call) => self.call_range(call, Some(&x.left), family, ty),
                _ => None,
            };
        }
        self.operator_range(method_of(x.op.0)?, &x.left, &x.right, family)
    }

    fn operator_range(
        &mut self,
        method: &str,
        left: &'a Node,
        right: &'a Node,
        family: Family,
    ) -> Option<Range> {
        let of_left = self.value_family(left);
        let of_right = self.value_family(right);
        let same = of_left == Some(family) && of_right == Some(family);
        let fits = match (method, family) {
            ("divide" | "remainder", _) => family == Family::Int && same,
            ("add", _) | ("subtract", Family::Int | Family::Decimal | Family::Duration) => same,
            ("multiply", Family::Duration) => matches!(
                (of_left, of_right),
                (Some(Family::Duration), Some(Family::Int))
                    | (Some(Family::Int), Some(Family::Duration))
            ),
            ("multiply", Family::Int | Family::Decimal) => same,
            _ => false,
        };
        if !fits {
            return None;
        }
        let left = self.value_range(left, of_left?);
        let right = self.value_range(right, of_right?);
        Some(match (method, family) {
            ("add", Family::Float) => left.float_sum(&right),
            ("add", _) => left.plus(&right, family),
            ("subtract", _) => left.minus(&right, family),
            ("divide", _) => left.quotient(&right, family, false),
            ("remainder", _) => left.remainder(&right, family),
            _ => left.times(&right, family),
        })
    }

    /// The declaration a call's name is qualified by, and the name.
    fn qualified(&self, func: &'a Node) -> Option<(DeclId, &'a str)> {
        let NodeKind::FieldAccess(x) = &ungrouped(func).kind else {
            return None;
        };
        let pos = match &x.object.kind {
            NodeKind::FieldAccess(x) => x.field.head.pos,
            NodeKind::TypeIdent(_) | NodeKind::Ident(_) => x.object.head.pos,
            _ => return None,
        };
        match self.meaning_at(pos)? {
            Means::Decl(decl) => Some((decl, &x.field.kind.name)),
            _ => None,
        }
    }

    /// The function of a type or an interface of std that `func` names.
    pub(super) fn std_callee(&self, func: &Node) -> Option<(Item, &str)> {
        let func = ungrouped(func);
        let pos = match &func.kind {
            NodeKind::FieldAccess(x) => x.field.head.pos,
            NodeKind::Ident(_) => func.head.pos,
            _ => return None,
        };
        match self.meaning_at(pos)? {
            Means::Decl(decl) => self.std_function(decl),
            _ => None,
        }
    }

    /// The type or the interface of std whose function `decl` is, and what
    /// it is called.
    pub(super) fn std_function(&self, decl: DeclId) -> Option<(Item, &str)> {
        let program = &*self.declared.program;
        let of = &program.decls[decl];
        let owner = match of.holder {
            Some(holder) => {
                let block = &program.impls[holder];
                block.receiver.filter(|_| block.interface.is_none())
            }
            None => of.parent,
        };
        Some((program.known.item(owner?)?, program.text(of.name)))
    }

    fn call_range(
        &mut self,
        call: &'a Call,
        piped: Option<&'a Node>,
        family: Family,
        ty: TypeId,
    ) -> Option<Range> {
        let (owner, name) = self.qualified(&call.func)?;
        let owner = self.declared.program.known.item(owner)?;
        let args = arguments(call, piped);
        let of_owner = [Family::Int, Family::Decimal, Family::Duration]
            .into_iter()
            .find(|x| x.base() == owner);
        let ours = of_owner == Some(family);
        let unit = UNITS.into_iter().find(|x| x.0 == name).map(|x| x.2);
        let count = UNITS.into_iter().find(|x| x.1 == name).map(|x| x.2);
        let range = match (name, &args[..]) {
            ("abs", &[x]) if ours => self.argument_range(x, family)?.abs(family),
            ("clamp", &[x, within]) if ours => {
                let (low, high) = self.closed_ends(within)?;
                let value = self.argument_range(x, family).unwrap_or_default();
                let mut range = value.larger(&self.argument_range(low, family)?);
                if let Some(high) = high {
                    range = range.smaller(&self.argument_range(high, family)?);
                }
                range.normal(family)
            }
            ("sign", &[x])
                if family == Family::Int
                    && matches!(of_owner, Some(Family::Int | Family::Decimal)) =>
            {
                self.argument_range(x, of_owner?)?.sign()
            }
            ("modulo" | "floor_div", &[a, b]) if ours && family == Family::Int => {
                let a = self.argument_range(a, family).unwrap_or_default();
                let b = self.argument_range(b, family)?;
                match name {
                    "modulo" => a.modulo(&b),
                    _ => a.quotient(&b, family, true),
                }
            }
            ("add" | "subtract" | "multiply" | "divide" | "remainder", &[a, b])
                if of_owner.is_some() && of_owner == self.value_family(a) =>
            {
                self.operator_range(name, a, b, family)?
            }
            ("max" | "min", &[a, b]) if ours => {
                let a = self.argument_range(a, family).unwrap_or_default();
                let b = self.argument_range(b, family).unwrap_or_default();
                if !a.known && !b.known {
                    return None;
                }
                let mut range = match name {
                    "max" => a.larger(&b),
                    _ => a.smaller(&b),
                };
                range.non_zero = a.known && b.known && a.non_zero && b.non_zero;
                range.normal(family)
            }
            ("pow", &[base, exponent]) if ours && family != Family::Duration => {
                let base = self.argument_range(base, family)?;
                let exponent = self.argument_range(exponent, Family::Int);
                base.power(&exponent.unwrap_or_default(), family)
            }
            ("to_decimal", &[x]) if family == Family::Decimal && owner == Item::Int => {
                self.argument_range(x, Family::Int)?
            }
            (_, &[x]) if ours && family == Family::Duration && unit.is_some() => {
                let unit = Range::point(Rational::from(unit?));
                self.argument_range(x, Family::Int)?.times(&unit, family)
            }
            ("sqrt", &[x]) if ours && family == Family::Int => {
                self.argument_range(x, family)?.whole_root()
            }
            (_, &[x]) if owner == Item::Duration && family == Family::Int && count.is_some() => {
                let range = self.argument_range(x, Family::Duration)?;
                match count? {
                    1 => range,
                    unit => {
                        let unit = Range::point(Rational::from(unit));
                        range.quotient(&unit, family, false)
                    }
                }
            }
            (_, &[x]) if family == Family::Int && COUNTS.contains(&(owner, name)) => {
                if !self.holds_something(x) {
                    return None;
                }
                Range::at_least(1).normal(family)
            }
            _ => return None,
        };
        let range = Range {
            typed: true,
            ..range
        };
        let declared = self.type_range(Some(ty), family).0;
        Some(range.meet(&declared, family))
    }

    /// The range of an argument that is of `family`.
    fn argument_range(&mut self, node: &'a Node, family: Family) -> Option<Range> {
        let ty = self.type_at(node);
        let fits = self.family_of(ty) == Some(family) || literal_range(node, family).is_some();
        fits.then(|| self.value_range(node, family))
    }

    /// The first and the last value of a range that holds its last, and
    /// `Range.from`'s first.
    fn closed_ends(&self, node: &'a Node) -> Option<(&'a Node, Option<&'a Node>)> {
        match &ungrouped(node).kind {
            NodeKind::RangeLit(x) if x.inclusive => {
                Some((x.start.as_deref()?, Some(x.end.as_deref()?)))
            }
            NodeKind::Call(x) => match (self.std_callee(&x.func)?, &x.args[..]) {
                ((Item::Range, "from"), [start]) => Some((argument(start), None)),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn value_family(&mut self, node: &Node) -> Option<Family> {
        let ty = self.type_at(node).or_else(|| self.type_at(ungrouped(node)));
        if ty.is_some() {
            return self.family_of(ty);
        }
        let families = [Family::Int, Family::Float, Family::Decimal];
        families
            .into_iter()
            .find(|&x| literal_range(node, x).is_some())
    }

    // What holds something.

    /// The subtype of `ty` that holds something, when there is one.
    pub(super) fn non_empty(&mut self, ty: TypeId) -> Ty {
        let (decl, args) = self.named(ty)?;
        let item = self.declared.program.known.item(decl)?;
        let found = NON_EMPTY.into_iter().find(|x| x.0 == item)?;
        self.std(found.1, &args)
    }

    fn is_non_empty(&mut self, ty: Ty) -> bool {
        let Some(ty) = ty else {
            return false;
        };
        self.chain(ty).into_iter().any(|part| {
            let item = self.named(part).map(|x| self.program().known.item(x.0));
            NON_EMPTY.iter().any(|x| item == Some(Some(x.1)))
        })
    }

    pub(super) fn may_be_empty(&mut self, ty: Ty) -> bool {
        let Some(ty) = ty else {
            return false;
        };
        let base = self.base(ty);
        !self.is_non_empty(Some(ty)) && self.non_empty(base).is_some()
    }

    /// Whether the value of `node` is never empty.
    pub(super) fn holds_something(&mut self, node: &'a Node) -> bool {
        let inner = ungrouped(node);
        let types = [self.type_at(node), self.type_at(inner)];
        if types.into_iter().any(|x| self.is_non_empty(x)) {
            return true;
        }
        match &inner.kind {
            NodeKind::ListLit(_)
            | NodeKind::MapLit(_)
            | NodeKind::StringLit(_)
            | NodeKind::StringInterp(_) => return self.literal_holds(inner),
            NodeKind::Ident(_) => {
                let local = self.local_read(inner);
                return local.is_some_and(|x| matches!(self.proof_of(x), Some(Proof::Holds)));
            }
            NodeKind::Block(x) => return tail(x).is_some_and(|x| self.holds_something(x)),
            _ => {}
        }
        let Some(branches) = branches(inner) else {
            return false;
        };
        let values = self.finishing(&branches);
        !values.is_empty()
            && values
                .into_iter()
                .all(|x| x.is_some_and(|x| self.holds_something(x)))
    }

    /// Whether what a literal writes says that it is not empty.
    pub(super) fn literal_holds(&mut self, node: &'a Node) -> bool {
        let spreads = match &ungrouped(node).kind {
            NodeKind::StringLit(x) => return !x.value.is_empty(),
            NodeKind::StringInterp(x) => {
                let is_text = |x: &StringPart| match x {
                    StringPart::Text(x) => !x.value.is_empty(),
                    StringPart::Expr(_) => false,
                };
                return x.parts.iter().any(is_text);
            }
            NodeKind::ListLit(x) if !x.items.is_empty() => return true,
            NodeKind::MapLit(x) if !x.entries.is_empty() => return true,
            NodeKind::ListLit(x) => &x.spreads,
            NodeKind::MapLit(x) => &x.spreads,
            _ => return false,
        };
        spreads.iter().any(|x| self.holds_something(&x.head))
    }

    // What is proved.

    /// The subtype asked for, when the value of `node` is always one though
    /// its type does not say so.
    pub(super) fn proven(&mut self, node: &'a Node, have: Ty, want: TypeId) -> Ty {
        let (have, want) = (self.resolved(have?), self.resolved(want));
        if have == want
            || !self.program().is_subtype(want)
            || self.program().subtype_widens(have, want)
        {
            return None;
        }
        let item = self.named(want).map(|x| self.program().known.item(x.0));
        if NON_EMPTY.iter().any(|x| item == Some(Some(x.1))) {
            let base = self.base(have);
            let proven = self.non_empty(base)?;
            let same = self.named(proven)?.0 == self.named(want)?.0;
            return (same && self.holds_something(node)).then_some(proven);
        }
        if matches!(self.kind(have), TypeKind::Var(_)) {
            return None;
        }
        if let Some(parents) = self.program().ruleless_parents(want) {
            let all = parents.into_iter().all(|parent| {
                have == parent
                    || self.program().subtype_widens(have, parent)
                    || self.proven(node, Some(have), parent).is_some()
            });
            if all {
                return Some(want);
            }
        }
        let family = self.family_of(Some(want))?;
        if self.family_of(Some(have)) != Some(family) || !self.is_provable(want, family) {
            return None;
        }
        let need = self.type_range(Some(want), family).0;
        let fits = self.value_range(node, family).within(&need);
        fits.then_some(want)
    }

    /// Whether the number `node` writes is a value of the subtype `want`.
    pub(super) fn literal_fits(&mut self, node: &'a Node, want: TypeId) -> bool {
        let Some(family) = self.family_of(Some(want)) else {
            return false;
        };
        let literal = literal_range(ungrouped(node), family);
        self.is_provable(want, family)
            && literal.is_some_and(|x| x.within(&self.type_range(Some(want), family).0))
    }

    /// What a `once` without an annotation is: its value never changes, so
    /// what is known of it is part of its type.
    pub(super) fn once_range_type(&mut self, value: &'a Node, ty: TypeId) -> TypeId {
        let Some(family) = self.family_of(Some(ty)) else {
            if self.holds_something(value) {
                return self.non_empty(ty).unwrap_or(ty);
            }
            return ty;
        };
        let mut range = self.value_range(value, family);
        range.typed = true;
        self.type_in(family, &range, ty)
    }
}

/// Where a value is a literal, or an `if` or a `case` of literals: each
/// literal, and the nodes around it that have its type.
pub(super) struct Leaves<'a> {
    literals: Vec<&'a Node>,
    around: Vec<NodeId>,
}

impl<'a> Leaves<'a> {
    pub fn of(node: &'a Node) -> Option<Leaves<'a>> {
        let mut leaves = Leaves {
            literals: Vec::new(),
            around: Vec::new(),
        };
        leaves.add(node).then_some(leaves)
    }

    pub fn of_block(block: &'a Block, id: NodeId) -> Option<Leaves<'a>> {
        let mut leaves = Leaves::of(tail(block)?)?;
        leaves.around.push(id);
        Some(leaves)
    }

    fn add(&mut self, node: &'a Node) -> bool {
        if is_literal(node) {
            self.literals.push(ungrouped(node));
            self.around.push(node.head.id);
            return true;
        }
        self.around.push(node.head.id);
        match &node.kind {
            NodeKind::Block(x) => tail(x).is_some_and(|x| self.add(x)),
            NodeKind::If(x) => match &x.otherwise {
                Some(otherwise) => {
                    self.around.push(x.then.head.id);
                    tail(&x.then.kind).is_some_and(|x| self.add(x)) && self.add(otherwise)
                }
                None => false,
            },
            NodeKind::Case(x) => {
                !x.branches.is_empty() && x.branches.iter().all(|x| self.add(&x.kind.body))
            }
            _ => false,
        }
    }
}

impl<'a> Checker<'_, 'a> {
    /// The type of values that were joined as a `joined`. A number literal
    /// beside a value of a subtype is one too, when its own value is.
    pub(super) fn narrow_literals(
        &mut self,
        joined: TypeId,
        values: &[(Option<Leaves<'a>>, TypeId)],
    ) -> TypeId {
        let Some(family) = self.family_of(Some(joined)) else {
            return joined;
        };
        let joined = self.resolved(joined);
        let mut typed: Ty = None;
        let mut literals = Vec::new();
        for (leaves, ty) in values {
            if self.is_never(*ty) {
                continue;
            }
            if let Some(leaves) = leaves {
                literals.push(leaves);
                continue;
            }
            let ty = self.resolved(*ty);
            typed = match typed {
                Some(have) if have != ty => self.subtype_join(have, ty),
                _ => Some(ty),
            };
            if typed.is_none() {
                return joined;
            }
        }
        let Some(typed) = typed.filter(|&x| x != joined && !literals.is_empty()) else {
            return joined;
        };
        if !self.program().is_subtype(typed) || !self.program().subtype_widens(typed, joined) {
            return joined;
        }
        let mut range = self.type_range(Some(typed), family).0;
        for literal in literals.iter().flat_map(|x| &x.literals) {
            let Some(one) = literal_range(literal, family) else {
                return joined;
            };
            range = range.union(&one);
        }
        let found = family.subtype_of(&range).and_then(|x| self.std(x, &[]));
        let Some(found) = found.filter(|&x| x != joined) else {
            return joined;
        };
        if !self.program().subtype_widens(found, joined)
            || typed != found && !self.program().subtype_widens(typed, found)
        {
            return joined;
        }
        for leaves in literals {
            for literal in &leaves.literals {
                self.record(literal, Some(found));
            }
            for &node in &leaves.around {
                self.found(node, Some(found));
            }
        }
        found
    }
}

/// A call's arguments, with the value a pipe passes first.
pub(super) fn arguments<'a>(call: &'a Call, piped: Option<&'a Node>) -> Vec<&'a Node> {
    let args = call.args.iter().map(argument);
    piped.into_iter().chain(args).collect()
}
