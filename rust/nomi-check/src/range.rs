//! Which numbers a value can be.
//!
//! The checker works out a [`Range`] for a number from literals, operators
//! and tests, and gives the value the subtype its range proves: `Int` is
//! `PositiveInt` where every value it can have is above zero. Nothing here
//! looks at a program.

use nomi_num::Int;

use crate::known::Item;
use crate::rational::Rational;

/// The four types whose subtypes a range proves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Int,
    Float,
    Decimal,
    Duration,
}

impl Family {
    pub const ALL: [Family; 4] = [
        Family::Int,
        Family::Float,
        Family::Decimal,
        Family::Duration,
    ];

    pub fn base(self) -> Item {
        match self {
            Family::Int => Item::Int,
            Family::Float => Item::Float,
            Family::Decimal => Item::Decimal,
            Family::Duration => Item::Duration,
        }
    }

    /// The subtype whose values are not zero.
    pub fn non_zero(self) -> Item {
        match self {
            Family::Int => Item::NonZeroInt,
            Family::Float => Item::NonZeroFloat,
            Family::Decimal => Item::NonZeroDecimal,
            Family::Duration => Item::NonZeroDuration,
        }
    }

    /// The subtype whose values are not below zero.
    pub fn non_negative(self) -> Item {
        match self {
            Family::Int => Item::NonNegativeInt,
            Family::Float => Item::NonNegativeFloat,
            Family::Decimal => Item::NonNegativeDecimal,
            Family::Duration => Item::NonNegativeDuration,
        }
    }

    /// The subtype whose values are above zero.
    pub fn positive(self) -> Item {
        match self {
            Family::Int => Item::PositiveInt,
            Family::Float => Item::PositiveFloat,
            Family::Decimal => Item::PositiveDecimal,
            Family::Duration => Item::PositiveDuration,
        }
    }

    /// Its zero as a literal.
    pub fn zero(self) -> &'static str {
        match self {
            Family::Int | Family::Duration => "0",
            Family::Float => "0.0",
            Family::Decimal => "0d",
        }
    }

    /// Whether there is nothing between one value and the next.
    fn is_whole(self) -> bool {
        matches!(self, Family::Int | Family::Duration)
    }

    /// The range of one of the family's own subtypes.
    pub fn subtype_range(self, item: Item) -> Option<Range> {
        let zero = Rational::from(0);
        let mut range = Range::full();
        if item == self.positive() {
            range.low = Some(End::open(zero));
            range.non_zero = true;
        } else if item == self.non_negative() {
            range.low = Some(End::closed(zero));
        } else if item == self.non_zero() {
            range.non_zero = true;
        } else {
            return None;
        }
        Some(range.normal(self))
    }

    /// The subtype that says as much of a range as one can.
    pub fn subtype_of(self, range: &Range) -> Option<Item> {
        if !range.known {
            return None;
        }
        match (range.non_zero, range.not_negative()) {
            (true, true) => Some(self.positive()),
            (false, true) => Some(self.non_negative()),
            (true, false) => Some(self.non_zero()),
            (false, false) => None,
        }
    }
}

/// Where a range starts or ends. An open end is no value of the range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    pub at: Rational,
    pub open: bool,
}

impl End {
    pub fn closed(at: Rational) -> End {
        End { at, open: false }
    }

    pub fn open(at: Rational) -> End {
        End { at, open: true }
    }
}

/// The values a number can be. An end that is absent is infinite.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Range {
    /// Whether anything is known. Nothing else is said when not.
    pub known: bool,
    pub low: Option<End>,
    pub high: Option<End>,
    pub non_zero: bool,
    /// One value it is not, `!= 3`, until it can be said by an end.
    pub except: Option<Rational>,
    /// Whether a type is part of what says so. A range that literals alone
    /// give leaves a number the type it is written with.
    pub typed: bool,
}

impl Range {
    pub fn unknown(typed: bool) -> Range {
        Range {
            typed,
            ..Range::default()
        }
    }

    pub fn full() -> Range {
        Range {
            known: true,
            ..Range::default()
        }
    }

    pub fn between(low: Option<End>, high: Option<End>) -> Range {
        Range {
            low,
            high,
            ..Range::full()
        }
    }

    pub fn at_least(low: i64) -> Range {
        Range::between(Some(End::closed(Rational::from(low))), None)
    }

    pub fn point(at: Rational) -> Range {
        Range {
            non_zero: at.sign() != 0,
            ..Range::between(Some(End::closed(at.clone())), Some(End::closed(at)))
        }
    }

    /// The one value it can be.
    pub fn as_point(&self) -> Option<&Rational> {
        match (&self.low, &self.high) {
            (Some(low), Some(high)) if !low.open && !high.open && low.at == high.at => {
                Some(&low.at)
            }
            _ => None,
        }
    }

    pub fn not_negative(&self) -> bool {
        self.low.as_ref().is_some_and(|x| x.at.sign() >= 0)
    }

    pub fn is_positive(&self) -> bool {
        let low = self.low.as_ref();
        low.is_some_and(|x| x.at.sign() > 0 || x.at.sign() == 0 && x.open)
    }

    fn is_negative(&self) -> bool {
        let high = self.high.as_ref();
        high.is_some_and(|x| x.at.sign() < 0 || x.at.sign() == 0 && x.open)
    }

    pub fn is_empty(&self) -> bool {
        match (&self.low, &self.high) {
            (Some(low), Some(high)) => {
                low.at > high.at || low.at == high.at && (low.open || high.open)
            }
            _ => false,
        }
    }

    /// The same values with ends that say the most: whole ends for whole
    /// numbers, and what is left out moved into an end it is at.
    pub fn normal(mut self, family: Family) -> Range {
        if !self.known {
            return self;
        }
        loop {
            if family.is_whole() {
                if let Some(low) = &mut self.low {
                    let mut at = low.at.ceil();
                    if low.open && low.at.as_int().is_some() {
                        at = &at + &Int::ONE;
                    }
                    *low = End::closed(Rational::from(at));
                }
                if let Some(high) = &mut self.high {
                    let mut at = high.at.floor();
                    if high.open && high.at.as_int().is_some() {
                        at = &at - &Int::ONE;
                    }
                    *high = End::closed(Rational::from(at));
                }
            }
            if let Some(except) = self.except.take() {
                let mut said = opened(&mut self.low, &except);
                said |= opened(&mut self.high, &except);
                if except.sign() == 0 {
                    self.non_zero = true;
                    said = true;
                }
                if said {
                    continue;
                }
                self.except = Some(except);
            }
            let zero = Rational::from(0);
            if self.non_zero && (opened(&mut self.low, &zero) || opened(&mut self.high, &zero)) {
                continue;
            }
            break;
        }
        self.non_zero |= self.is_positive() || self.is_negative();
        self
    }

    /// The values in both. What they do not share proves nothing, and leaves
    /// this one.
    pub fn meet(&self, other: &Range, family: Family) -> Range {
        if !other.known {
            return self.clone();
        }
        if !self.known {
            return other.clone();
        }
        let mut out = Range {
            known: true,
            low: later(&self.low, &other.low),
            high: earlier(&self.high, &other.high),
            non_zero: self.non_zero || other.non_zero,
            except: other.except.clone(),
            typed: self.typed || other.typed,
        };
        if self.except.is_some() {
            out = out.normal(family);
            out.except.clone_from(&self.except);
        }
        out = out.normal(family);
        if out.is_empty() {
            return self.clone();
        }
        out
    }

    /// The values in either, and those between.
    pub fn union(&self, other: &Range) -> Range {
        let typed = self.typed || other.typed;
        if !self.known || !other.known {
            return Range::unknown(typed);
        }
        let end = |a: &Option<End>, b: &Option<End>, first_is_wider: fn(&End, &End) -> bool| {
            let (a, b) = (a.as_ref()?, b.as_ref()?);
            if a.at == b.at {
                let open = a.open && b.open;
                return Some(End {
                    at: a.at.clone(),
                    open,
                });
            }
            Some(if first_is_wider(a, b) { a } else { b }.clone())
        };
        Range {
            non_zero: self.non_zero && other.non_zero,
            typed,
            ..Range::between(
                end(&self.low, &other.low, |a, b| a.at < b.at),
                end(&self.high, &other.high, |a, b| a.at > b.at),
            )
        }
    }

    pub fn negated(&self) -> Range {
        let end = |x: &Option<End>| {
            x.as_ref().map(|x| End {
                at: x.at.negated(),
                open: x.open,
            })
        };
        Range {
            low: end(&self.high),
            high: end(&self.low),
            except: self.except.as_ref().map(Rational::negated),
            ..self.clone()
        }
    }

    pub fn plus(&self, other: &Range, family: Family) -> Range {
        let typed = self.typed || other.typed;
        if !self.known || !other.known {
            return Range::unknown(typed);
        }
        let end = |a: &Option<End>, b: &Option<End>| {
            let (a, b) = (a.as_ref()?, b.as_ref()?);
            Some(End {
                at: a.at.plus(&b.at),
                open: a.open || b.open,
            })
        };
        Range {
            typed,
            ..Range::between(end(&self.low, &other.low), end(&self.high, &other.high))
        }
        .normal(family)
    }

    pub fn minus(&self, other: &Range, family: Family) -> Range {
        self.plus(&other.negated(), family)
    }

    pub fn times(&self, other: &Range, family: Family) -> Range {
        let typed = self.typed || other.typed;
        let non_zero = self.non_zero && other.non_zero;
        if !self.known || !other.known {
            return Range::unknown(typed);
        }
        let mut low: Option<Extent> = None;
        let mut high: Option<Extent> = None;
        for a in [Extent::low(self), Extent::high(self)] {
            for b in [Extent::low(other), Extent::high(other)] {
                let product = a.times(&b);
                let is_better = |have: &Option<Extent>, below: bool| {
                    have.as_ref().is_none_or(|have| match product.order(have) {
                        std::cmp::Ordering::Equal => !product.is_open(),
                        order => order.is_lt() == below,
                    })
                };
                if is_better(&low, true) {
                    low = Some(product.clone());
                }
                if is_better(&high, false) {
                    high = Some(product);
                }
            }
        }
        Range {
            non_zero,
            typed,
            ..Range::between(low.and_then(Extent::end), high.and_then(Extent::end))
        }
        .normal(family)
    }

    pub fn abs(&self, family: Family) -> Range {
        let zero = Some(End::closed(Rational::from(0)));
        if !self.known {
            return Range {
                typed: self.typed,
                ..Range::between(zero, None)
            };
        }
        if self.not_negative() {
            return self.clone();
        }
        if self.high.as_ref().is_some_and(|x| x.at.sign() <= 0) {
            return self.negated();
        }
        let high = match (&self.low, &self.high) {
            (Some(low), Some(high)) => Some(End::closed(low.at.negated().max(high.at.clone()))),
            _ => None,
        };
        Range {
            non_zero: self.non_zero,
            typed: self.typed,
            ..Range::between(zero, high)
        }
        .normal(family)
    }

    /// The sum of two floats, which says only its sign: a sum may round.
    pub fn float_sum(&self, other: &Range) -> Range {
        let typed = self.typed || other.typed;
        if !self.not_negative() || !other.not_negative() {
            return Range::unknown(typed);
        }
        let positive = self.is_positive() || other.is_positive();
        let low = End {
            at: Rational::from(0),
            open: positive,
        };
        Range {
            non_zero: positive,
            typed,
            ..Range::between(Some(low), None)
        }
    }

    /// The larger of two values, whose ranges may be unknown.
    pub fn larger(&self, other: &Range) -> Range {
        let high = match (&self.high, &other.high) {
            (Some(a), Some(b)) => {
                let is_b = b.at > a.at || b.at == a.at && !b.open;
                Some(if is_b { b } else { a }.clone())
            }
            _ => None,
        };
        Range::between(later(&self.low, &other.low), high)
    }

    pub fn smaller(&self, other: &Range) -> Range {
        self.negated().larger(&other.negated()).negated()
    }

    /// `self / other` of whole numbers, toward zero, or down when `floored`.
    pub fn quotient(&self, other: &Range, family: Family, floored: bool) -> Range {
        let typed = self.typed || other.typed;
        if !self.known || !other.known {
            return Range::unknown(typed);
        }
        let below_zero = other.high.as_ref().is_some_and(|x| x.at.sign() < 0);
        let over = if other.is_positive() {
            self.clone()
        } else if below_zero {
            self.negated()
        } else {
            return Range::unknown(typed);
        };
        let zero = End::closed(Rational::from(0));
        let mut out = Range {
            typed,
            ..Range::between(over.low.clone(), over.high.clone())
        };
        if over.low.is_some_and(|x| x.at.sign() > 0) {
            out.low = Some(zero.clone());
        }
        if over.high.is_some_and(|x| x.at.sign() < 0) {
            let nearest = End::closed(Rational::from(-1));
            out.high = Some(if floored { nearest } else { zero });
        }
        out.normal(family)
    }

    /// `Int.modulo(self, other)`, which has the sign of `other`.
    pub fn modulo(&self, other: &Range) -> Range {
        if !other.known {
            return Range::default();
        }
        let zero = || Some(End::closed(Rational::from(0)));
        let mut out = Range::between(zero(), zero());
        match &other.low {
            None => out.low = None,
            Some(low) if low.at.sign() < 0 => out.low = Some(End::open(low.at.clone())),
            Some(_) => {}
        }
        match &other.high {
            None => out.high = None,
            Some(high) if high.at.sign() > 0 => out.high = Some(End::open(high.at.clone())),
            Some(_) => {}
        }
        if out.low.is_none() && out.high.is_none() {
            return Range::default();
        }
        if self.known {
            if other.is_positive() && self.not_negative() {
                out.high = earlier(&out.high, &self.high);
            }
            let below = |x: &Option<End>, most| x.as_ref().is_some_and(|x| x.at.sign() <= most);
            if below(&other.high, -1) && below(&self.high, 0) {
                out.low = later(&out.low, &self.low);
            }
        }
        out.normal(Family::Int)
    }

    /// `Int.remainder(self, other)`, which has the sign of `self`.
    pub fn remainder(&self, other: &Range, family: Family) -> Range {
        let typed = self.typed || other.typed;
        if !self.known {
            return Range::unknown(typed);
        }
        let size = match (&other.low, &other.high) {
            (Some(low), Some(high)) => {
                let most = low.at.abs().max(high.at.abs());
                Some(End::closed(most.plus(&Rational::from(-1))))
            }
            _ => None,
        };
        let zero = Some(End::closed(Rational::from(0)));
        let below = size.as_ref().map(|x| End::closed(x.at.negated()));
        let (low, high) = if self.not_negative() {
            (zero, earlier(&self.high, &size))
        } else if self.high.as_ref().is_some_and(|x| x.at.sign() <= 0) {
            (later(&self.low, &below), zero)
        } else if size.is_some() {
            (below, size)
        } else {
            return Range::unknown(typed);
        };
        Range {
            typed,
            ..Range::between(low, high)
        }
        .normal(family)
    }

    /// `-1`, `0` or `1`.
    pub fn sign(&self) -> Range {
        let low = match self.low.as_ref().map(|x| (x.at.sign(), x.open)) {
            Some((1.., _) | (0, true)) => 1,
            Some((0, false)) => 0,
            _ => -1,
        };
        let high = match self.high.as_ref().map(|x| (x.at.sign(), x.open)) {
            Some((..=-1, _) | (0, true)) => -1,
            Some((0, false)) => 0,
            _ => 1,
        };
        let end = |at: i64| Some(End::closed(Rational::from(at)));
        Range {
            non_zero: self.non_zero,
            ..Range::between(end(low), end(high))
        }
        .normal(Family::Int)
    }

    pub fn power(&self, exponent: &Range, family: Family) -> Range {
        if exponent.as_point().is_some_and(|x| x.sign() == 0) {
            return Range::point(Rational::from(1));
        }
        let (base, by) = (self.as_point(), exponent.as_point());
        if let (Some(base), Some(by)) = (base.and_then(Rational::as_int), by) {
            let by = by.as_int().filter(|x| x.sign() > 0);
            let bits = by.and_then(|x| x.as_i64()?.checked_mul(base.bit_length()));
            if let (Some(by), true) = (by, bits.is_some_and(|x| x <= MOST_POWER_BITS)) {
                if let Ok(power) = base.pow(by) {
                    return Range::point(Rational::from(power));
                }
            }
        }
        if self.is_positive() {
            return Range {
                non_zero: true,
                ..Range::between(Some(End::open(Rational::from(0))), None)
            }
            .normal(family);
        }
        if self.not_negative() {
            return Range::at_least(0);
        }
        if self.non_zero {
            return Range {
                non_zero: true,
                ..Range::full()
            };
        }
        Range::default()
    }

    /// The whole part of a square root.
    pub fn whole_root(&self) -> Range {
        let root = |x: &End| x.at.floor().sqrt().ok().map(|x| End::closed(x.into()));
        match self.low.as_ref().filter(|_| self.not_negative()) {
            Some(low) => {
                Range::between(root(low), self.high.as_ref().and_then(root)).normal(Family::Int)
            }
            None => Range::at_least(0),
        }
    }

    /// Whether each of its values is one of `want`'s.
    pub fn within(&self, want: &Range) -> bool {
        if !self.known {
            return false;
        }
        if !want.known {
            return true;
        }
        let low = want.low.as_ref().is_none_or(|want| {
            let have = self.low.as_ref();
            have.is_some_and(|x| x.at > want.at || x.at == want.at && (x.open || !want.open))
        });
        let high = want.high.as_ref().is_none_or(|want| {
            let have = self.high.as_ref();
            have.is_some_and(|x| x.at < want.at || x.at == want.at && (x.open || !want.open))
        });
        low && high && (!want.non_zero || self.non_zero)
    }

    /// The values not in this range, when they are a range too.
    pub fn outside(&self, family: Family) -> Option<Range> {
        if !self.known || self.except.is_some() {
            return None;
        }
        let turned = |x: &End| End {
            at: x.at.clone(),
            open: !x.open,
        };
        let mut out = match (&self.low, &self.high) {
            (Some(low), None) => {
                if self.non_zero && !self.is_positive() {
                    return None;
                }
                Range::between(None, Some(turned(low)))
            }
            (None, Some(high)) => {
                if self.non_zero && !self.is_negative() {
                    return None;
                }
                Range::between(Some(turned(high)), None)
            }
            (None, None) if self.non_zero => Range::point(Rational::from(0)),
            _ => return None,
        };
        out.typed = true;
        Some(out.normal(family))
    }
}

/// The widest power worked out exactly.
const MOST_POWER_BITS: i64 = 1 << 16;

/// Makes an end that is closed at `at` an open one.
fn opened(end: &mut Option<End>, at: &Rational) -> bool {
    match end {
        Some(end) if !end.open && end.at == *at => {
            end.open = true;
            true
        }
        _ => false,
    }
}

/// The later of two starts.
pub(crate) fn later(a: &Option<End>, b: &Option<End>) -> Option<End> {
    nearer(a, b, |a, b| a.at > b.at)
}

/// The earlier of two ends.
pub(crate) fn earlier(a: &Option<End>, b: &Option<End>) -> Option<End> {
    nearer(a, b, |a, b| a.at < b.at)
}

fn nearer(a: &Option<End>, b: &Option<End>, first: fn(&End, &End) -> bool) -> Option<End> {
    let (Some(x), Some(y)) = (a, b) else {
        return a.clone().or_else(|| b.clone());
    };
    if x.at == y.at {
        return Some(End {
            at: x.at.clone(),
            open: x.open || y.open,
        });
    }
    Some(if first(x, y) { x } else { y }.clone())
}

/// An end with infinity among its values, for a product.
#[derive(Clone)]
enum Extent {
    Infinite(i64),
    At(End),
}

impl Extent {
    fn low(of: &Range) -> Extent {
        of.low.clone().map_or(Extent::Infinite(-1), Extent::At)
    }

    fn high(of: &Range) -> Extent {
        of.high.clone().map_or(Extent::Infinite(1), Extent::At)
    }

    fn end(self) -> Option<End> {
        match self {
            Extent::Infinite(_) => None,
            Extent::At(end) => Some(end),
        }
    }

    fn sign(&self) -> i64 {
        match self {
            Extent::Infinite(sign) => *sign,
            Extent::At(end) => end.at.sign(),
        }
    }

    fn is_open(&self) -> bool {
        matches!(self, Extent::At(x) if x.open)
    }

    fn times(&self, other: &Extent) -> Extent {
        if self.sign() == 0 || other.sign() == 0 {
            let mut zeros = [self, other].into_iter().filter(|x| x.sign() == 0);
            return Extent::At(End {
                at: Rational::from(0),
                open: zeros.all(Extent::is_open),
            });
        }
        match (self, other) {
            (Extent::At(a), Extent::At(b)) => Extent::At(End {
                at: a.at.times(&b.at),
                open: a.open || b.open,
            }),
            _ => Extent::Infinite(self.sign() * other.sign()),
        }
    }

    fn order(&self, other: &Extent) -> std::cmp::Ordering {
        match (self, other) {
            (Extent::At(a), Extent::At(b)) => a.at.cmp(&b.at),
            (Extent::Infinite(a), Extent::Infinite(b)) => a.cmp(b),
            (Extent::Infinite(a), Extent::At(_)) => a.cmp(&0),
            (Extent::At(_), Extent::Infinite(b)) => 0.cmp(b),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(low: Option<i64>, high: Option<i64>) -> Range {
        let end = |x: Option<i64>| x.map(|x| End::closed(Rational::from(x)));
        Range::between(end(low), end(high)).normal(Family::Int)
    }

    #[test]
    fn a_product_covers_each_corner() {
        let all = [
            whole(Some(-3), Some(4)),
            whole(Some(2), Some(5)),
            whole(Some(-6), Some(-1)),
            whole(Some(0), Some(3)),
        ];
        for a in &all {
            for b in &all {
                let product = a.times(b, Family::Int);
                let sum = a.plus(b, Family::Int);
                let less = a.minus(b, Family::Int);
                let rest = a.remainder(b, Family::Int);
                for x in -6..=5i64 {
                    for y in -6..=5i64 {
                        let point = |x: i64| Range::point(Rational::from(x));
                        if !point(x).within(a) || !point(y).within(b) {
                            continue;
                        }
                        assert!(point(x * y).within(&product), "{x} * {y}");
                        assert!(point(x + y).within(&sum), "{x} + {y}");
                        assert!(point(x - y).within(&less), "{x} - {y}");
                        if y != 0 && rest.known {
                            assert!(point(x % y).within(&rest), "{x} rem {y}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_value_left_out_moves_an_end() {
        let mut range = whole(Some(0), None);
        range.except = Some(Rational::from(0));
        assert_eq!(range.normal(Family::Int), whole(Some(1), None));
        let mut range = whole(None, None);
        range.except = Some(Rational::from(3));
        let range = range.normal(Family::Int);
        assert_eq!(range.except, Some(Rational::from(3)));
        assert_eq!(
            range.meet(&whole(Some(3), None), Family::Int).low,
            whole(Some(4), None).low
        );
    }

    #[test]
    fn the_rest_of_a_range() {
        let positive = Family::Int.subtype_range(Item::PositiveInt);
        let rest = positive.and_then(|x| x.outside(Family::Int));
        assert_eq!(
            rest.map(|x| (x.low, x.high)),
            Some((None, whole(None, Some(0)).high))
        );
        assert_eq!(whole(Some(1), Some(4)).outside(Family::Int), None);
    }
}
