use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, BitAnd, BitOr, BitXor, Mul, Neg, Not, Sub};
use std::sync::Arc;

use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use num_traits::{Pow, ToPrimitive};

use crate::Fault;

/// The most bits a left shift or a power may produce. A request for more
/// faults with a reason rather than running out of memory.
pub const MAX_SHIFT: i64 = 1 << 34;

/// Nomi's `Int`: a whole number of any size.
///
/// An Int is an `i64` when its value fits one and a big integer when it does
/// not, never a big integer that fits `i64`. Every constructor keeps that
/// canonical form, so equal Ints have the same representation, and a hash
/// may read whichever representation it finds.
#[derive(Clone, PartialEq, Eq)]
pub struct Int(Repr);

#[derive(Clone, PartialEq, Eq)]
enum Repr {
    Small(i64),
    /// A value outside `i64`'s range. It is shared, so a clone copies no
    /// digits.
    Big(Arc<BigInt>),
}

use Repr::{Big, Small};

impl From<i64> for Int {
    #[inline(always)]
    fn from(n: i64) -> Int {
        Int(Small(n))
    }
}

impl From<u64> for Int {
    fn from(n: u64) -> Int {
        match i64::try_from(n) {
            Ok(n) => Int(Small(n)),
            Err(_) => Int(Big(Arc::new(BigInt::from(n)))),
        }
    }
}

impl From<BigInt> for Int {
    fn from(z: BigInt) -> Int {
        match z.to_i64() {
            Some(n) => Int(Small(n)),
            None => Int(Big(Arc::new(z))),
        }
    }
}

impl Int {
    /// 0.
    pub const ZERO: Int = Int(Small(0));
    /// 1.
    pub const ONE: Int = Int(Small(1));
    /// 2, the smallest base digits are written in.
    const TWO: Int = Int(Small(2));

    /// Whether the value fits an `i64`, and so is held as one.
    #[inline(always)]
    pub fn is_small(&self) -> bool {
        matches!(self.0, Small(_))
    }

    /// The value as an `i64` when it fits.
    #[inline(always)]
    pub fn as_i64(&self) -> Option<i64> {
        match self.0 {
            Small(n) => Some(n),
            Big(_) => None,
        }
    }

    /// The big integer an Int outside `i64`'s range holds, or `None` for one
    /// that fits. Its 64-bit digits are what the structural hash folds.
    pub fn as_big(&self) -> Option<&BigInt> {
        match &self.0 {
            Small(_) => None,
            Big(z) => Some(z),
        }
    }

    /// The value as a big integer, whatever its size.
    fn view(&self) -> Cow<'_, BigInt> {
        match &self.0 {
            Small(n) => Cow::Owned(BigInt::from(*n)),
            Big(z) => Cow::Borrowed(z),
        }
    }

    /// The value clamped to `i64`'s range, for an index, a count or a size.
    pub fn saturated(&self) -> i64 {
        match self.0 {
            Small(n) => n,
            Big(_) if self.is_negative() => i64::MIN,
            Big(_) => i64::MAX,
        }
    }

    /// -1, 0 or 1.
    pub fn sign(&self) -> i64 {
        match &self.0 {
            Small(n) => n.signum(),
            Big(z) if z.sign() == Sign::Minus => -1,
            Big(_) => 1,
        }
    }

    /// Whether the value is 0.
    pub fn is_zero(&self) -> bool {
        matches!(self.0, Small(0))
    }

    /// Whether the value is below 0.
    pub fn is_negative(&self) -> bool {
        self.sign() < 0
    }

    /// Whether the value is odd.
    pub(crate) fn is_odd(&self) -> bool {
        self.low64() & 1 == 1
    }

    /// The low 64 bits, two's complement.
    pub fn low64(&self) -> u64 {
        match &self.0 {
            Small(n) => *n as u64,
            Big(z) => {
                let low = z.iter_u64_digits().next().unwrap_or(0);
                if z.sign() == Sign::Minus {
                    low.wrapping_neg()
                } else {
                    low
                }
            }
        }
    }

    /// The bits of the magnitude: 0 for 0.
    pub(crate) fn magnitude_bits(&self) -> i64 {
        match &self.0 {
            Small(n) => i64::from(64 - n.unsigned_abs().leading_zeros()),
            Big(z) => z.bits() as i64,
        }
    }

    // --- arithmetic ------------------------------------------------------

    /// `self / b` truncated toward zero, Nomi's `/`.
    pub fn quo(&self, b: &Int) -> Result<Int, Fault> {
        match self.word_quotient(b) {
            Some(q) => Ok(q),
            None => Ok(self.quo_rem(b)?.0),
        }
    }

    /// `Int.remainder`: what [`quo`](Int::quo) leaves, with `self`'s sign.
    pub fn rem(&self, b: &Int) -> Result<Int, Fault> {
        Ok(self.quo_rem(b)?.1)
    }

    /// [`quo`](Int::quo) and [`rem`](Int::rem) from one division.
    pub fn quo_rem(&self, b: &Int) -> Result<(Int, Int), Fault> {
        if b.is_zero() {
            return Err(Fault::division_by_zero());
        }
        if let (Small(x), Small(y)) = (&self.0, &b.0) {
            // None for i64::MIN / -1, whose quotient is past i64.
            if let Some(q) = x.checked_div(*y) {
                return Ok((Int::from(q), Int::from(x % y)));
            }
        }
        if let Some(q) = self.word_quotient(b) {
            let r = self - &(&q * b);
            return Ok((q, r));
        }
        let (q, r) = self.view().div_rem(&b.view());
        // num-integer's div_rem truncates toward zero.
        Ok((Int::from(q), Int::from(r)))
    }

    /// The quotient of two big integers of about the same length, when their
    /// first digits settle it. The rest of the digits are not looked at.
    fn word_quotient(&self, b: &Int) -> Option<Int> {
        let (Big(x), Big(y)) = (&self.0, &b.0) else {
            return None;
        };
        // How many bits of each number come after the first 64 of `y`.
        let below = y.bits().checked_sub(64)?;
        if x.bits().checked_sub(below)? > 127 {
            return None;
        }
        let (x_high, y_high) = (bits_from(x, below), bits_from(y, below));
        // The quotient is at most `x_high / y_high` and at least
        // `x_high / (y_high + 1)`, whatever the bits below are.
        let q = x_high / y_high;
        if q != x_high / (y_high + 1) {
            return None;
        }
        let q = i64::try_from(q).ok()?;
        Some(Int::from(if x.sign() == y.sign() { q } else { -q }))
    }

    /// The absolute value.
    pub fn abs(&self) -> Int {
        if self.is_negative() {
            -self
        } else {
            self.clone()
        }
    }

    /// `Int.pow`: `self` multiplied by itself `exp` times.
    pub fn pow(&self, exp: &Int) -> Result<Int, Fault> {
        if exp.is_negative() {
            return Err(Fault::new(format!(
                "Int.pow: negative exponent {exp}: the power is a fraction, which Float.pow gives"
            )));
        }
        if let Some(power) = self.power_of_unit(exp) {
            return Ok(power);
        }
        match exp.as_i64() {
            Some(e) if e <= MAX_SHIFT / (self.magnitude_bits() - 1) => Ok(self.raise(e as u64)),
            _ => Err(Fault::new(format!(
                "Int.pow: exponent {exp} is too large: the power would have more than {MAX_SHIFT} bits"
            ))),
        }
    }

    /// `self` to a non-negative `exp` of any size when `self` is -1, 0 or 1,
    /// whose powers have one digit; `None` for any other value.
    pub(crate) fn power_of_unit(&self, exp: &Int) -> Option<Int> {
        match self.as_i64()? {
            0 if exp.is_zero() => Some(Int::ONE),
            -1 if !exp.is_odd() => Some(Int::ONE),
            -1..=1 => Some(self.clone()),
            _ => None,
        }
    }

    /// `self` to the `exp`, which the caller has bounded.
    pub(crate) fn raise(&self, exp: u64) -> Int {
        if let (Small(n), Ok(e)) = (&self.0, u32::try_from(exp)) {
            if let Some(p) = n.checked_pow(e) {
                return Int::from(p);
            }
        }
        Int::from(Pow::pow(self.view().as_ref(), exp))
    }

    /// `Int.sqrt`: the greatest r with r * r at most `self`.
    pub fn sqrt(&self) -> Result<Int, Fault> {
        if self.is_negative() {
            return Err(Fault::new(format!("Int.sqrt: negative number {self}")));
        }
        Ok(self.floor_root())
    }

    /// [`sqrt`](Int::sqrt) of a value the caller knows is not negative.
    pub(crate) fn floor_root(&self) -> Int {
        match &self.0 {
            Small(n) => Int::from(n.unsigned_abs().isqrt()),
            Big(z) => Int::from(z.sqrt()),
        }
    }

    /// `Int.gcd`: the greatest common divisor of the magnitudes, and 0 for
    /// two zeros.
    pub fn gcd(&self, b: &Int) -> Int {
        match (&self.0, &b.0) {
            (Small(x), Small(y)) => Int::from(x.unsigned_abs().gcd(&y.unsigned_abs())),
            _ => Int::from(self.view().gcd(&b.view())),
        }
    }

    /// `Int.lcm`: the least common multiple of the magnitudes, and 0 when
    /// either is 0.
    pub fn lcm(&self, b: &Int) -> Int {
        match self.quo(&self.gcd(b)) {
            Ok(part) => (&part * b).abs(),
            Err(_) => Int::ZERO, // both are 0
        }
    }

    // --- shifts ----------------------------------------------------------

    /// `self <<< count`: `self` times 2 to the `count`. A negative count
    /// shifts right by its size.
    pub fn shl(&self, count: &Int) -> Result<Int, Fault> {
        if count.is_negative() {
            return Ok(self.shift_right(&-count));
        }
        self.shift_left(count)
    }

    /// `self >>> count`: `self` divided by 2 to the `count`, rounded toward
    /// negative infinity. A negative count shifts left by its size.
    pub fn shr(&self, count: &Int) -> Result<Int, Fault> {
        if count.is_negative() {
            return self.shift_left(&-count);
        }
        Ok(self.shift_right(count))
    }

    fn shift_left(&self, count: &Int) -> Result<Int, Fault> {
        let by = count.saturated();
        if by > MAX_SHIFT {
            return Err(Fault::new(format!(
                "shift count {count} is too large: the result would have more than {MAX_SHIFT} bits"
            )));
        }
        if self.is_zero() {
            return Ok(Int::ZERO);
        }
        if let Small(n) = self.0 {
            if by < 63 && (n << by) >> by == n {
                return Ok(Int::from(n << by));
            }
        }
        Ok(Int::from(self.view().as_ref() << by))
    }

    fn shift_right(&self, count: &Int) -> Int {
        let by = count.saturated();
        match &self.0 {
            Small(n) => Int::from(n >> by.min(63)),
            Big(z) => Int::from(z.as_ref() >> by),
        }
    }

    // --- bits and digits -------------------------------------------------

    /// `Int.bit_count`: how many 1 bits a non-negative Int has.
    pub fn bit_count(&self) -> Result<i64, Fault> {
        if self.is_negative() {
            return Err(Fault::new(format!(
                "Int.bit_count: {self} is negative, and a negative Int has endless 1 bits"
            )));
        }
        Ok(match &self.0 {
            Small(n) => i64::from(n.count_ones()),
            Big(z) => z.iter_u64_digits().map(|d| i64::from(d.count_ones())).sum(),
        })
    }

    /// `Int.bit_length`: the bits the value needs besides a sign.
    pub fn bit_length(&self) -> i64 {
        if self.is_negative() {
            (!self).magnitude_bits()
        } else {
            self.magnitude_bits()
        }
    }

    /// `Int.to_digits`: the digits in `base`, most significant first, and
    /// `[0]` for 0.
    pub fn to_digits(&self, base: &Int) -> Result<Vec<Int>, Fault> {
        if *base < Int::TWO {
            return Err(Fault::new(format!(
                "Int.to_digits: base {base} is less than 2"
            )));
        }
        if self.is_negative() {
            return Err(Fault::new(format!("Int.to_digits: negative number {self}")));
        }
        let mut digits = Vec::new();
        let mut rest = self.clone();
        while digits.is_empty() || !rest.is_zero() {
            let (q, digit) = rest.quo_rem(base)?;
            digits.push(digit);
            rest = q;
        }
        digits.reverse();
        Ok(digits)
    }

    /// `Int.from_digits`: the Int with these digits in `base`, most
    /// significant first; 0 for none, and `None` when a digit is outside 0
    /// to `base` - 1.
    pub fn from_digits(digits: &[Int], base: &Int) -> Result<Option<Int>, Fault> {
        if *base < Int::TWO {
            return Err(Fault::new(format!(
                "Int.from_digits: base {base} is less than 2"
            )));
        }
        let mut n = Int::ZERO;
        for digit in digits {
            if digit.is_negative() || digit >= base {
                return Ok(None);
            }
            n = &(&n * base) + digit;
        }
        Ok(Some(n))
    }

    // --- text ------------------------------------------------------------

    /// Reads an optional sign and base-10 digits, any number of them, and
    /// nothing else.
    pub fn parse(s: &str) -> Option<Int> {
        let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if let Ok(n) = s.parse::<i64>() {
            return Some(Int::from(n));
        }
        BigInt::parse_bytes(s.as_bytes(), 10).map(Int::from)
    }

    /// `String.to_int`: [`parse`](Int::parse) with the surrounding
    /// whitespace trimmed.
    pub fn parse_trimmed(s: &str) -> Option<Int> {
        Int::parse(s.trim())
    }

    /// `Int.to_float`: the nearest Float, ties to even, and an infinity past
    /// Float's range.
    pub fn to_f64(&self) -> f64 {
        match &self.0 {
            Small(n) => *n as f64,
            Big(_) => crate::float::ratio(self, &Int::ONE),
        }
    }
}

/// The bits of the magnitude from bit `from` on, of which there are at most
/// 128.
fn bits_from(z: &BigInt, from: u64) -> u128 {
    let mut digits = z.iter_u64_digits().skip((from / 64) as usize);
    let mut next = || u128::from(digits.next().unwrap_or(0));
    let (low, middle, high) = (next(), next(), next());
    match from % 64 {
        0 => low | middle << 64,
        by => low >> by | middle << (64 - by) | high << (128 - by),
    }
}

/// The value in base 10.
impl fmt::Display for Int {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Small(n) => fmt::Display::fmt(n, f),
            Big(z) => fmt::Display::fmt(z, f),
        }
    }
}

impl fmt::Debug for Int {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Ord for Int {
    #[inline]
    fn cmp(&self, other: &Int) -> Ordering {
        match (&self.0, &other.0) {
            (Small(a), Small(b)) => a.cmp(b),
            (Big(a), Big(b)) => a.cmp(b),
            // One is past i64's range, so its sign decides.
            (Small(_), Big(_)) => 0.cmp(&other.sign()),
            (Big(_), Small(_)) => self.sign().cmp(&0),
        }
    }
}

impl PartialOrd for Int {
    #[inline]
    fn partial_cmp(&self, other: &Int) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A binary operator on Int that never faults: `$small` answers for two
/// `i64`s, or `None` when the result leaves `i64`, and the big integers'
/// own operator answers the rest.
macro_rules! operator {
    ($trait:ident, $method:ident, $small:expr) => {
        impl $trait for &Int {
            type Output = Int;
            #[inline(always)]
            fn $method(self, b: &Int) -> Int {
                if let (Small(x), Small(y)) = (&self.0, &b.0) {
                    let small: fn(i64, i64) -> Option<i64> = $small;
                    if let Some(n) = small(*x, *y) {
                        return Int::from(n);
                    }
                }
                /// The answer when it, or one of the two, is past `i64`.
                #[cold]
                fn big(a: &Int, b: &Int) -> Int {
                    Int::from($trait::$method(a.view().as_ref(), b.view().as_ref()))
                }
                big(self, b)
            }
        }
    };
}

operator!(Add, add, i64::checked_add);
operator!(Sub, sub, i64::checked_sub);
operator!(Mul, mul, i64::checked_mul);
// The bitwise operators read a value as two's complement with as many bits
// as it needs, so two i64s always answer an i64.
operator!(BitAnd, bitand, |x, y| Some(x & y));
operator!(BitOr, bitor, |x, y| Some(x | y));
operator!(BitXor, bitxor, |x, y| Some(x ^ y));

impl Neg for &Int {
    type Output = Int;
    fn neg(self) -> Int {
        match self.0 {
            Small(n) if n != i64::MIN => Int::from(-n),
            _ => Int::from(-self.view().as_ref()),
        }
    }
}

/// The one's complement: `-self - 1`.
impl Not for &Int {
    type Output = Int;
    fn not(self) -> Int {
        match &self.0 {
            Small(n) => Int::from(!n),
            Big(z) => Int::from(!z.as_ref()),
        }
    }
}
