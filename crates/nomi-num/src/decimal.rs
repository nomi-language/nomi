use std::cmp::Ordering;
use std::fmt;

use crate::{Fault, Int, RoundingMode};

/// Nomi's `Decimal`: an exact base-10 number, `mantissa * 10^-scale`.
///
/// The scale is the number of digits after the point and shows in the text:
/// 1.50 has scale 2 and prints "1.50". Equality and ordering read the value,
/// so 1.50 equals 1.5 ([`equals`](Decimal::equals)); there is no `==` here,
/// because aligning two scales too far apart faults.
///
/// `add`, `sub` and `mul` are exact. Only `/` ([`quo`](Decimal::quo)) and the
/// operations that take a [`RoundingMode`] round.
#[derive(Clone, Debug)]
pub struct Decimal {
    pub(crate) mantissa: Int,
    pub(crate) scale: i32,
}

/// How many significant digits `/` keeps of a quotient that does not end
/// within them: IEEE 754 decimal128's precision.
pub const QUO_DIGITS: i64 = 34;

const TWO: i64 = 2;
const FIVE: i64 = 5;
const TEN: i64 = 10;

/// 10^n, or a fault for an exponent past any scale.
pub(crate) fn pow10(n: i64) -> Result<Int, Fault> {
    if !(0..=i64::from(i32::MAX)).contains(&n) {
        return Err(Fault::new(format!(
            "Decimal: 10^{n} has more digits than a Decimal holds, whose scale runs from {} to {}",
            i32::MIN,
            i32::MAX
        )));
    }
    Ok(Int::from(TEN).raise(n as u64))
}

/// `n` without its factors of `p`, and how many it had. `n` is not 0.
fn strip_factor(n: &Int, p: i64) -> Result<(Int, i32), Fault> {
    let p = Int::from(p);
    let (mut stripped, mut count) = (n.clone(), 0);
    loop {
        let (q, r) = stripped.quo_rem(&p)?;
        if !r.is_zero() {
            return Ok((stripped, count));
        }
        stripped = q;
        count += 1;
    }
}

/// The number of decimal digits of `n`, which is not 0.
fn decimal_digits(n: &Int) -> Result<i64, Fault> {
    // The bit length gives the count or one step from it.
    let magnitude = n.abs();
    let mut digits = ((n.magnitude_bits() - 1) as f64 * std::f64::consts::LOG10_2) as i64 + 1;
    while digits > 1 && magnitude < pow10(digits - 1)? {
        digits -= 1;
    }
    while magnitude >= pow10(digits)? {
        digits += 1;
    }
    Ok(digits)
}

/// Rounds `q`, an inexact quotient truncated toward zero. `r` is what the
/// division left and `d` the positive divisor it left it from; `negative` is
/// the exact quotient's sign, which a `q` of 0 does not carry.
pub(crate) fn round_quotient(q: Int, r: &Int, d: &Int, negative: bool, mode: RoundingMode) -> Int {
    let r = r.abs();
    let half = (&r + &r).cmp(d);
    if !mode.rounds_away(half, negative, q.is_odd()) {
        q
    } else if negative {
        &q - &Int::ONE
    } else {
        &q + &Int::ONE
    }
}

impl Decimal {
    /// `mantissa * 10^-scale`.
    pub fn new(mantissa: Int, scale: i32) -> Decimal {
        Decimal { mantissa, scale }
    }

    /// The digits without the point.
    pub fn mantissa(&self) -> &Int {
        &self.mantissa
    }

    /// `Decimal.scale`: the number of digits after the point. A negative
    /// scale is that many zeros after the mantissa.
    pub fn scale(&self) -> i32 {
        self.scale
    }

    /// `String.to_decimal`: an optional sign, digits, and an optional point
    /// with digits after it, whose count is the scale. A `_` may sit between
    /// two digits. An exponent is not read.
    pub fn parse(s: &str) -> Option<Decimal> {
        let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
        let (whole, fraction) = match unsigned.split_once('.') {
            Some((whole, fraction)) => (whole, separated_digits(fraction)?),
            None => (unsigned, String::new()),
        };
        let digits = separated_digits(whole)? + &fraction;
        let magnitude = Int::parse(&digits)?;
        Some(Decimal {
            mantissa: if s.starts_with('-') {
                -&magnitude
            } else {
                magnitude
            },
            scale: i32::try_from(fraction.len()).ok()?,
        })
    }

    /// A Decimal literal as the source spells it, its `d` suffix included.
    pub fn parse_lexeme(lexeme: &str) -> Option<Decimal> {
        let body = lexeme.strip_suffix('d').unwrap_or(lexeme);
        Decimal::parse(body.strip_suffix('D').unwrap_or(body))
    }

    /// `Decimal.normalize`: the same value without its trailing zeros after
    /// the point. A whole number keeps its zeros, and zero gets scale 0.
    pub fn normalize(&self) -> Decimal {
        let mut out = self.clone();
        if self.is_zero() {
            out.scale = 0;
        }
        let ten = Int::from(TEN);
        while out.scale > 0 {
            match out.mantissa.quo_rem(&ten) {
                Ok((q, r)) if r.is_zero() => out.mantissa = q,
                _ => break,
            }
            out.scale -= 1;
        }
        out
    }

    /// The mantissa without its trailing zeros, and the scale that goes with
    /// it, which may be below any that a Decimal has. Two Decimals have the
    /// same when they are equal, and only then, so a hash reads this.
    pub fn reduced(&self) -> (Int, i64) {
        if self.is_zero() {
            return (Int::ZERO, 0);
        }
        let ten = Int::from(TEN);
        let (mut mantissa, mut scale) = (self.mantissa.clone(), i64::from(self.scale));
        while let Ok((q, r)) = mantissa.quo_rem(&ten) {
            if !r.is_zero() {
                break;
            }
            (mantissa, scale) = (q, scale - 1);
        }
        (mantissa, scale)
    }

    /// The two mantissas at the larger of the two scales, and that scale.
    fn align(&self, b: &Decimal) -> Result<(Int, Int, i32), Fault> {
        let scale = self.scale.max(b.scale);
        Ok((
            self.rescale_up(scale)?.mantissa,
            b.rescale_up(scale)?.mantissa,
            scale,
        ))
    }

    /// The same value at `scale`, which is at least its own.
    pub(crate) fn rescale_up(&self, scale: i32) -> Result<Decimal, Fault> {
        if scale == self.scale {
            return Ok(self.clone());
        }
        let factor = pow10(i64::from(scale) - i64::from(self.scale))?;
        Ok(Decimal::new(&self.mantissa * &factor, scale))
    }

    /// `self + b`, exactly, at the larger scale.
    pub fn add(&self, b: &Decimal) -> Result<Decimal, Fault> {
        let (x, y, scale) = self.align(b)?;
        Ok(Decimal::new(&x + &y, scale))
    }

    /// `self - b`, exactly, at the larger scale.
    pub fn sub(&self, b: &Decimal) -> Result<Decimal, Fault> {
        let (x, y, scale) = self.align(b)?;
        Ok(Decimal::new(&x - &y, scale))
    }

    /// `self * b`, exactly, at the sum of the scales.
    pub fn mul(&self, b: &Decimal) -> Result<Decimal, Fault> {
        let scale = self.scale.checked_add(b.scale).ok_or_else(|| {
            Fault::new(format!(
                "Decimal *: the product's scale, {} plus {}, is past a Decimal's, which is {} to {}",
                self.scale,
                b.scale,
                i32::MIN,
                i32::MAX
            ))
        })?;
        Ok(Decimal::new(&self.mantissa * &b.mantissa, scale))
    }

    /// `Decimal.remainder`: `self - b * trunc(self / b)`, exactly, with
    /// `self`'s sign, at the larger scale.
    pub fn rem(&self, b: &Decimal) -> Result<Decimal, Fault> {
        if b.is_zero() {
            return Err(Fault::division_by_zero());
        }
        let (x, y, scale) = self.align(b)?;
        Ok(Decimal::new(x.rem(&y)?, scale))
    }

    /// Whether the value is 0, at any scale.
    pub fn is_zero(&self) -> bool {
        self.mantissa.is_zero()
    }

    /// -1, 0 or 1.
    pub fn sign(&self) -> i64 {
        self.mantissa.sign()
    }

    /// The absolute value, at the same scale.
    pub fn abs(&self) -> Decimal {
        Decimal::new(self.mantissa.abs(), self.scale)
    }

    /// Unary `-`, at the same scale.
    pub fn negate(&self) -> Decimal {
        Decimal::new(-&self.mantissa, self.scale)
    }

    /// `Decimal.compare`: the order of the two values, whatever their scales.
    pub fn compare(&self, b: &Decimal) -> Result<Ordering, Fault> {
        let (x, y, _) = self.align(b)?;
        Ok(x.cmp(&y))
    }

    /// `==`: whether the two values are equal, whatever their scales.
    pub fn equals(&self, b: &Decimal) -> Result<bool, Fault> {
        Ok(self.compare(b)?.is_eq())
    }

    /// Nomi's `/`: the quotient rounded half-even to [`QUO_DIGITS`]
    /// significant digits, never to the left of the point, without trailing
    /// zeros after it.
    pub fn quo(&self, b: &Decimal) -> Result<Decimal, Fault> {
        if b.is_zero() {
            return Err(Fault::division_by_zero());
        }
        if self.is_zero() {
            return Ok(Decimal::new(Int::ZERO, 0));
        }
        // |self| / |b| as integers n / d.
        let (mut n, mut d) = (self.mantissa.abs(), b.mantissa.abs());
        let shift = i64::from(b.scale) - i64::from(self.scale);
        if shift > 0 {
            n = &n * &pow10(shift)?;
        } else if shift < 0 {
            d = &d * &pow10(-shift)?;
        }
        // The power of ten of the quotient's leading digit is the difference
        // of the digit counts or one less, and one comparison tells which.
        let mut leading = decimal_digits(&n)? - decimal_digits(&d)?;
        if leading >= 0 {
            d = &d * &pow10(leading)?;
        } else {
            n = &n * &pow10(-leading)?;
        }
        if n < d {
            leading -= 1;
        }
        let scale = (QUO_DIGITS - 1 - leading).max(0);
        i32::try_from(scale)
            .ok()
            .and_then(|scale| self.div_round(b, scale, RoundingMode::HalfEven).ok())
            .map(|q| q.normalize())
            .ok_or_else(|| Fault::new("the quotient has more digits than a Decimal holds"))
    }

    /// The quotient at exactly `scale`, rounded by `mode`. A fault's text is
    /// the arithmetic's, which the std function that divides puts its name
    /// before.
    pub(crate) fn div_round(
        &self,
        b: &Decimal,
        scale: i32,
        mode: RoundingMode,
    ) -> Result<Decimal, Fault> {
        if b.is_zero() {
            return Err(Fault::new("decimal: division by zero"));
        }
        let shift = i64::from(scale) - i64::from(self.scale) + i64::from(b.scale);
        if shift.abs() > i64::from(i32::MAX) {
            return Err(Fault::new(format!(
                "decimal: a quotient at scale {scale} of a dividend at scale {} by a divisor at scale {} needs 10^{shift}, past a Decimal's scale, which is {} to {}",
                self.scale,
                b.scale,
                i32::MIN,
                i32::MAX
            )));
        }
        let (mut n, mut d) = (self.mantissa.clone(), b.mantissa.abs());
        if b.sign() < 0 {
            n = -&n;
        }
        if shift > 0 {
            n = &n * &pow10(shift)?;
        } else if shift < 0 {
            d = &d * &pow10(-shift)?;
        }
        divide_rounded(&n, &d, scale, mode)
    }

    /// The exact quotient, or `None` when it does not end in base 10. Its
    /// scale is `self`'s less `b`'s, or the smallest larger one that holds
    /// every digit.
    pub(crate) fn div_exact(&self, b: &Decimal) -> Result<Option<Decimal>, Fault> {
        let preferred = i64::from(self.scale) - i64::from(b.scale);
        let past_scale = || {
            Fault::new(format!(
                "Decimal.divide_exact: the quotient's scale, {} less {}, is past a Decimal's, which is {} to {}",
                self.scale,
                b.scale,
                i32::MIN,
                i32::MAX
            ))
        };
        if self.is_zero() {
            let scale = i32::try_from(preferred.max(0)).map_err(|_| past_scale())?;
            return Ok(Some(Decimal::new(Int::ZERO, scale)));
        }
        let (mut n, mut d) = (self.mantissa.clone(), b.mantissa.abs());
        if b.sign() < 0 {
            n = -&n;
        }
        if preferred < 0 {
            n = &n * &pow10(-preferred)?;
        } else if preferred > 0 {
            d = &d * &pow10(preferred)?;
        }
        // In lowest terms the quotient ends in base 10 exactly when the
        // divisor is 2^twos * 5^fives.
        let common = n.gcd(&d);
        (n, d) = (n.quo(&common)?, d.quo(&common)?);
        let (rest, twos) = strip_factor(&d, TWO)?;
        let (rest, fives) = strip_factor(&rest, FIVE)?;
        if rest != Int::ONE {
            return Ok(None);
        }
        // Multiplying both by the factors the divisor lacks makes it
        // 10^scale.
        let scale = twos.max(fives);
        n = &n * &Int::from(TWO).raise((scale - twos) as u64);
        n = &n * &Int::from(FIVE).raise((scale - fives) as u64);
        let quotient = Decimal::new(n, scale);
        match i32::try_from(preferred) {
            Ok(preferred) if preferred > scale => Ok(Some(quotient.rescale_up(preferred)?)),
            Err(_) if preferred > 0 => Err(past_scale()),
            _ => Ok(Some(quotient)),
        }
    }

    /// How many digits rounding to `scale`, below its own, drops. `who` is
    /// the std function that rounds.
    fn dropped_digits(&self, scale: i32, who: &str) -> Result<i64, Fault> {
        let drop = i64::from(self.scale) - i64::from(scale);
        if drop > i64::from(i32::MAX) {
            return Err(Fault::new(format!(
                "{who}: decimal: rounding from scale {} to scale {scale} drops {drop} digits, past a Decimal's scale, which is {} to {}",
                self.scale,
                i32::MIN,
                i32::MAX
            )));
        }
        Ok(drop)
    }

    /// The value at exactly `scale`, rounded by `mode`, for the std function
    /// `who`.
    pub(crate) fn quantize(
        &self,
        scale: i32,
        mode: RoundingMode,
        who: &str,
    ) -> Result<Decimal, Fault> {
        if scale >= self.scale {
            return self.rescale_up(scale);
        }
        let divisor = pow10(self.dropped_digits(scale, who)?)?;
        divide_rounded(&self.mantissa, &divisor, scale, mode)
    }

    /// [`quantize`](Decimal::quantize) when that drops only zeros, else
    /// `None`.
    pub(crate) fn quantize_exact(&self, scale: i32, who: &str) -> Result<Option<Decimal>, Fault> {
        if scale >= self.scale {
            return self.rescale_up(scale).map(Some);
        }
        let divisor = pow10(self.dropped_digits(scale, who)?)?;
        let (q, r) = self.mantissa.quo_rem(&divisor)?;
        Ok(r.is_zero().then(|| Decimal::new(q, scale)))
    }
}

/// `n / d` for a positive `d` as a mantissa at `scale`, rounded by `mode`.
fn divide_rounded(n: &Int, d: &Int, scale: i32, mode: RoundingMode) -> Result<Decimal, Fault> {
    let (mut q, r) = n.quo_rem(d)?;
    if !r.is_zero() {
        q = round_quotient(q, &r, d, n.is_negative(), mode);
    }
    Ok(Decimal::new(q, scale))
}

/// `part` without its `_` separators, each of which must sit between two
/// digits; `None` for that, for no digits and for any other byte.
fn separated_digits(part: &str) -> Option<String> {
    let mut digits = String::with_capacity(part.len());
    for group in part.split('_') {
        if group.is_empty() || !group.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.push_str(group);
    }
    Some(digits)
}

/// The text with every digit of the scale: 1.50 is "1.50". It reads back as
/// the same Decimal unless the scale is negative.
impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.mantissa.is_negative() {
            f.write_str("-")?;
        }
        let digits = self.mantissa.abs().to_string();
        let places = self.scale.unsigned_abs() as usize;
        if self.scale < 0 && !self.is_zero() {
            f.write_str(&digits)?;
            f.write_str(&"0".repeat(places))
        } else if self.scale <= 0 {
            f.write_str(&digits)
        } else if digits.len() > places {
            let (whole, fraction) = digits.split_at(digits.len() - places);
            write!(f, "{whole}.{fraction}")
        } else {
            write!(f, "0.{}{digits}", "0".repeat(places - digits.len()))
        }
    }
}
