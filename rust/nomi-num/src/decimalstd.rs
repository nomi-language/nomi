//! `std/decimal`'s functions, over the arithmetic in decimal.rs. A fault
//! names the std function it came from.

use crate::decimal::{pow10, round_quotient};
use crate::float::parts;
use crate::{Decimal, Fault, Int, RoundingMode};

/// The scale a std function takes as an Int, or a fault naming the function
/// for one past a Decimal's.
fn scale_argument(who: &str, scale: &Int) -> Result<i32, Fault> {
    scale
        .as_i64()
        .and_then(|s| i32::try_from(s).ok())
        .ok_or_else(|| {
            Fault::new(format!(
                "{who}: scale {scale} is past a Decimal's, which is {} to {}",
                i32::MIN,
                i32::MAX
            ))
        })
}

/// `Int.to_decimal`: the value at scale 0.
impl From<Int> for Decimal {
    fn from(n: Int) -> Decimal {
        Decimal::new(n, 0)
    }
}

impl Decimal {
    /// `Decimal.to_int`: the whole part, truncated toward zero.
    pub fn to_int(&self) -> Result<Int, Fault> {
        let whole = self.quantize(0, RoundingMode::Down, "Decimal.to_int")?;
        Ok(whole.mantissa)
    }

    /// `Decimal.to_float`: the Float nearest the value as written, and an
    /// infinity past Float's range.
    pub fn to_f64(&self) -> f64 {
        // The value is below 10^leading and at least a tenth of it. One far
        // past Float's range on either side needs no text, whose length the
        // scale sets.
        let digits = self.mantissa.abs().to_string().len() as i64;
        let leading = digits - i64::from(self.scale);
        let extreme = if self.is_zero() || leading < -330 {
            0.0
        } else if leading > 310 {
            f64::INFINITY
        } else {
            // Every text Display writes is one f64 reads.
            return self.to_string().parse().unwrap_or(crate::float::NAN);
        };
        if self.sign() < 0 {
            -extreme
        } else {
            extreme
        }
    }

    /// `Float.to_decimal`: `x`'s exact binary value at exactly `scale`
    /// digits, rounded by `mode`. `None` for NaN and the infinities.
    pub fn from_f64(x: f64, scale: &Int, mode: RoundingMode) -> Result<Option<Decimal>, Fault> {
        const WHO: &str = "Float.to_decimal";
        if !x.is_finite() {
            return Ok(None);
        }
        let scale = scale_argument(WHO, scale)?;
        Decimal::exact(x).quantize(scale, mode, WHO).map(Some)
    }

    /// A finite `x`'s exact value. A Float is `n / 2^k` in lowest terms, and
    /// its scale here is `k + 1`, one more than its digits need, which the
    /// fault for rounding it too far names.
    pub(crate) fn exact(x: f64) -> Decimal {
        let ten = Int::from(10i64);
        let (mantissa, exponent) = parts(x);
        let zeros = i64::from(mantissa.trailing_zeros()).min((-exponent).max(0));
        let odd = Int::from(mantissa >> zeros.min(63));
        let power = |base: i64, exp: i64| Int::from(base).raise(exp.max(0) as u64);
        if mantissa == 0 || exponent + zeros >= 0 {
            let whole = &odd * &power(2, exponent + zeros);
            return Decimal::new(&whole * &ten, 1);
        }
        // n / 2^k is n * 5^k / 10^k.
        let k = -(exponent + zeros);
        Decimal::new(&(&odd * &power(5, k)) * &ten, k as i32 + 1)
    }

    /// `Decimal.divide`: the quotient at exactly `scale` digits, rounded by
    /// `mode`.
    pub fn divide(&self, b: &Decimal, scale: &Int, mode: RoundingMode) -> Result<Decimal, Fault> {
        const WHO: &str = "Decimal.divide";
        self.div_round(b, scale_argument(WHO, scale)?, mode)
            .map_err(|fault| Fault::new(format!("{WHO}: {fault}")))
    }

    /// `Decimal.divide_exact`: the exact quotient, or `None` when it does
    /// not end in base 10. It keeps the scale `self` has past `b`'s, as
    /// 10.00 / 4 is 2.50.
    pub fn divide_exact(&self, b: &Decimal) -> Result<Option<Decimal>, Fault> {
        if b.is_zero() {
            return Err(Fault::division_by_zero());
        }
        self.div_exact(b)
    }

    /// `Decimal.round`: the value at exactly `scale` digits, rounded by
    /// `mode`. A negative scale rounds to tens, hundreds and so on.
    pub fn round(&self, scale: &Int, mode: RoundingMode) -> Result<Decimal, Fault> {
        const WHO: &str = "Decimal.round";
        self.quantize(scale_argument(WHO, scale)?, mode, WHO)
    }

    /// `Decimal.round_exact`: the value at exactly `scale` digits, or `None`
    /// when that would lose one.
    pub fn round_exact(&self, scale: &Int) -> Result<Option<Decimal>, Fault> {
        const WHO: &str = "Decimal.round_exact";
        self.quantize_exact(scale_argument(WHO, scale)?, WHO)
    }

    /// `Decimal.pow`: `self` multiplied by itself `exp` times, exactly, at
    /// `exp` times its scale.
    pub fn pow(&self, exp: &Int) -> Result<Decimal, Fault> {
        if exp.is_negative() {
            return Err(Fault::new(format!(
                "Decimal.pow: negative exponent {exp}: divide 1d by the power with `/`, or with Decimal.divide to name a scale and a rounding mode"
            )));
        }
        let too_long = || {
            Fault::new(format!(
                "Decimal.pow: the power of {self} to {exp} has more digits than a Decimal holds"
            ))
        };
        let count = exp.saturated();
        if count > i64::from(i32::MAX) {
            // A power this large has a value only when it has one digit.
            return match self.mantissa.power_of_unit(exp) {
                Some(unit) if self.scale == 0 => Ok(Decimal::new(unit, 0)),
                _ => Err(too_long()),
            };
        }
        let scale = i32::try_from(i64::from(self.scale) * count).map_err(|_| too_long())?;
        Ok(Decimal::new(self.mantissa.raise(count as u64), scale))
    }

    /// `Decimal.sqrt`: the square root at exactly `scale` digits, rounded by
    /// `mode`.
    pub fn sqrt(&self, scale: &Int, mode: RoundingMode) -> Result<Decimal, Fault> {
        let root = self.root("Decimal.sqrt", scale)?;
        if root.left.is_zero() {
            return Ok(root.truncated);
        }
        // The root lies between q and q + 1 units, and past the half when
        // `left`, a - q^2 * b, is more than (q + 1/4) * b. In quarters that
        // is 4 * left against (4q + 1) * b, and round_quotient compares
        // twice what is left with its divisor.
        let (q, scale) = (root.truncated.mantissa, root.truncated.scale);
        let four = Int::from(4i64);
        let to_half = &(&(&q * &four) + &Int::ONE) * &root.unit;
        let mantissa = round_quotient(
            q,
            &(&root.left * &four),
            &(&to_half + &to_half),
            false,
            mode,
        );
        Ok(Decimal::new(mantissa, scale))
    }

    /// `Decimal.sqrt_exact`: the square root at `scale` digits when it ends
    /// within them, else `None`.
    pub fn sqrt_exact(&self, scale: &Int) -> Result<Option<Decimal>, Fault> {
        let root = self.root("Decimal.sqrt_exact", scale)?;
        Ok(root.left.is_zero().then_some(root.truncated))
    }

    fn root(&self, who: &str, scale: &Int) -> Result<Root, Fault> {
        if self.sign() < 0 {
            return Err(Fault::new(format!("{who}: negative number {self}")));
        }
        let scale = scale_argument(who, scale)?;
        // The root of m / 10^k at scale s is sqrt(m * 10^(2s - k)) units, and
        // a / b carries that power on the side where it is positive.
        let shift = 2 * i64::from(scale) - i64::from(self.scale);
        if shift.abs() > i64::from(i32::MAX) {
            return Err(Fault::new(format!(
                "Decimal.sqrt: a root at scale {scale} of a number at scale {} needs 10^{shift}, past a Decimal's scale, which is {} to {}",
                self.scale,
                i32::MIN,
                i32::MAX
            )));
        }
        let a = &self.mantissa * &pow10(shift.max(0))?;
        let unit = pow10((-shift).max(0))?;
        let q = a.quo(&unit)?.floor_root();
        Ok(Root {
            left: &a - &(&(&q * &q) * &unit),
            truncated: Decimal::new(q, scale),
            unit,
        })
    }

    /// `impl Debug for Decimal`: the text with the literal's `d` suffix.
    pub fn inspect(&self) -> String {
        format!("{self}d")
    }
}

/// A square root truncated to its scale. `left` is a - q^2 * `unit`, zero
/// when the root is exact, for the radicand a / `unit`.
struct Root {
    truncated: Decimal,
    left: Int,
    unit: Int,
}
