//! Exact numbers, for what a range of values starts and ends at.

use std::cmp::Ordering;

use nomi_num::{Decimal, Int};

/// `num / den` in lowest terms, with `den` above zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rational {
    num: Int,
    den: Int,
}

impl From<Int> for Rational {
    fn from(num: Int) -> Rational {
        Rational { num, den: Int::ONE }
    }
}

impl From<i64> for Rational {
    fn from(num: i64) -> Rational {
        Rational::from(Int::from(num))
    }
}

impl Rational {
    /// None when `den` is zero.
    pub fn new(num: &Int, den: &Int) -> Option<Rational> {
        let shared = num.gcd(den);
        let shared = if den.is_negative() { -&shared } else { shared };
        Some(Rational {
            num: num.quo(&shared).ok()?,
            den: den.quo(&shared).ok()?,
        })
        .filter(|x| !x.den.is_zero())
    }

    /// The exact value of `x`, which is none for an infinity or a NaN.
    pub fn from_f64(x: f64) -> Option<Rational> {
        if !x.is_finite() {
            return None;
        }
        let bits = x.to_bits();
        let exponent = i64::from((bits >> 52) as u32 & 0x7ff);
        let fraction = (bits & ((1 << 52) - 1)) as i64;
        let (digits, exponent) = match exponent {
            0 => (fraction, -1074),
            _ => (fraction | 1 << 52, exponent - 1075),
        };
        let digits = Int::from(if x.is_sign_negative() {
            -digits
        } else {
            digits
        });
        let scale = Int::ONE.shl(&Int::from(exponent.abs())).ok()?;
        if exponent < 0 {
            Rational::new(&digits, &scale)
        } else {
            Some(Rational::from(&digits * &scale))
        }
    }

    pub fn from_decimal(x: &Decimal) -> Option<Rational> {
        let scale = Int::from(i64::from(x.scale()).abs());
        let scale = Int::from(10i64).pow(&scale).ok()?;
        if x.scale() >= 0 {
            Rational::new(x.mantissa(), &scale)
        } else {
            Some(Rational::from(x.mantissa() * &scale))
        }
    }

    /// The nearest float.
    pub fn to_f64(&self) -> f64 {
        nomi_num::float::int_ratio(&self.num, &self.den).unwrap_or(f64::NAN)
    }

    /// The value as a whole number, when it is one.
    pub fn as_int(&self) -> Option<&Int> {
        (self.den == Int::ONE).then_some(&self.num)
    }

    pub fn sign(&self) -> i64 {
        self.num.sign()
    }

    pub fn floor(&self) -> Int {
        let Ok((whole, rest)) = self.num.quo_rem(&self.den) else {
            return self.num.clone();
        };
        if rest.is_negative() {
            &whole - &Int::ONE
        } else {
            whole
        }
    }

    pub fn ceil(&self) -> Int {
        -&self.negated().floor()
    }

    pub fn negated(&self) -> Rational {
        Rational {
            num: -&self.num,
            den: self.den.clone(),
        }
    }

    pub fn abs(&self) -> Rational {
        Rational {
            num: self.num.abs(),
            den: self.den.clone(),
        }
    }

    pub fn plus(&self, other: &Rational) -> Rational {
        let num = &(&self.num * &other.den) + &(&other.num * &self.den);
        Rational::reduced(num, &self.den * &other.den)
    }

    pub fn times(&self, other: &Rational) -> Rational {
        Rational::reduced(&self.num * &other.num, &self.den * &other.den)
    }

    fn reduced(num: Int, den: Int) -> Rational {
        Rational::new(&num, &den).unwrap_or(Rational { num, den })
    }
}

/// `3`, or `1/3`.
impl std::fmt::Display for Rational {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.den == Int::ONE {
            return write!(f, "{}", self.num);
        }
        write!(f, "{}/{}", self.num, self.den)
    }
}

impl Ord for Rational {
    fn cmp(&self, other: &Rational) -> Ordering {
        (&self.num * &other.den).cmp(&(&other.num * &self.den))
    }
}

impl PartialOrd for Rational {
    fn partial_cmp(&self, other: &Rational) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ratio(num: i64, den: i64) -> Rational {
        Rational::new(&Int::from(num), &Int::from(den)).expect("a denominator above zero")
    }

    #[test]
    fn rounds_toward_each_side() {
        for (num, den, floor, ceil) in
            [(7, 2, 3, 4), (-7, 2, -4, -3), (6, 3, 2, 2), (7, -2, -4, -3)]
        {
            let x = ratio(num, den);
            assert_eq!(x.floor(), Int::from(i64::from(floor)), "{num}/{den}");
            assert_eq!(x.ceil(), Int::from(i64::from(ceil)), "{num}/{den}");
        }
    }

    #[test]
    fn a_float_is_exact() {
        assert_eq!(Rational::from_f64(-0.75), Some(ratio(-3, 4)));
        assert_eq!(Rational::from_f64(3.0), Some(ratio(3, 1)));
        assert_eq!(Rational::from_f64(f64::INFINITY), None);
        assert!(Rational::from_f64(0.1) > Some(ratio(1, 10)));
    }
}
