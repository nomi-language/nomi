//! `Float.exp`, the logarithms, `Float.pow`, `Float.hypot` and
//! `Float.sqrt`, each with the bits Go's `math` package gives.
//!
//! `f64`'s own methods call the platform's C library, whose last bit is its
//! own, so these are Go's algorithms (go1.27.0, `src/math`), ported. Go's
//! compiler fuses `x*y + z` into one rounding on arm64 and not on amd64, and
//! its `Exp` is assembly on both, so Go itself has one answer for each
//! architecture. The answers here are arm64's, on every machine:
//! [`f64::mul_add`] stands where the arm64 build fuses, and nowhere else.
//!
//! The assembly `Exp` answers 0 for a power below about -744.8 whose nearest
//! Float is the smallest one above 0, and so does this one.

// The constants have the digits Go's source gives them.
#![allow(clippy::excessive_precision)]

use std::f64::consts::{FRAC_1_SQRT_2, LOG10_E, LOG2_E};

use crate::float::NAN;

const LN2_HI: f64 = 6.93147180369123816490e-01;
const LN2_LO: f64 = 1.90821492927058770002e-10;

/// The low 52 bits of a Float, its fraction.
const FRACTION: u64 = (1 << 52) - 1;
/// 2^52.
const TWO_52: f64 = (1u64 << 52) as f64;

/// `Float.sqrt`. A negative number's root has arm64's bits for a NaN.
pub fn sqrt(x: f64) -> f64 {
    if x < 0.0 {
        return f64::from_bits(0x7ff8_0000_0000_0000);
    }
    x.sqrt()
}

/// `Float.exp` (exp_arm64.s).
pub fn exp(x: f64) -> f64 {
    const OVERFLOW: f64 = 7.09782712893383973096e+02;
    const UNDERFLOW: f64 = -7.45133219101941108420e+02;
    /// 2^-28.
    const NEAR_ZERO: f64 = f64::from_bits(0x3e30_0000_0000_0000);
    const P1: f64 = 1.66666666666666657415e-01;
    const P2: f64 = -2.77777777770155933842e-03;
    const P3: f64 = 6.61375632143793436117e-05;
    const P4: f64 = -1.65339022054652515390e-06;
    const P5: f64 = 4.13813679705723846039e-08;

    if x.is_nan() {
        return x;
    }
    if x > OVERFLOW {
        return f64::INFINITY;
    }
    if x < UNDERFLOW {
        return 0.0;
    }
    if x.abs() < NEAR_ZERO {
        return 1.0 + x;
    }
    // x = k*ln2 + r, with r = hi - lo and |r| at most half of ln2.
    let half = if x < 0.0 { -0.5 } else { 0.5 };
    let k = LOG2_E.mul_add(x, half).trunc();
    let hi = (-k).mul_add(LN2_HI, x);
    let lo = k * LN2_LO;
    let r = hi - lo;
    let t = r * r;
    let p = P5.mul_add(t, P4);
    let p = p.mul_add(t, P3);
    let p = p.mul_add(t, P2);
    let p = p.mul_add(t, P1);
    let c = (-t).mul_add(p, r);
    let y = 1.0 - ((lo - (r * c) / (2.0 - c)) - hi);
    // y * 2^k. The sums are of bit fields, and k is within 1100 of 0.
    let bits = y.to_bits();
    let mut exponent = (bits >> 52) as i64 + k as i64;
    let mut scale = 1.0;
    if exponent < 1 {
        exponent += 52;
        scale = 1.0 / TWO_52;
    }
    f64::from_bits((exponent as u64) << 52 | bits & FRACTION) * scale
}

/// `Float.log`, the natural logarithm (log.go).
pub fn log(x: f64) -> f64 {
    const L1: f64 = 6.666666666666735130e-01;
    const L2: f64 = 3.999999999940941908e-01;
    const L3: f64 = 2.857142874366239149e-01;
    const L4: f64 = 2.222219843214978396e-01;
    const L5: f64 = 1.818357216161805012e-01;
    const L6: f64 = 1.531383769920937332e-01;
    const L7: f64 = 1.479819860511658591e-01;

    if x.is_nan() || x == f64::INFINITY {
        return x;
    }
    if x < 0.0 {
        return NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    let (mut f1, mut ki) = frexp(x);
    if f1 < FRAC_1_SQRT_2 {
        f1 *= 2.0;
        ki -= 1;
    }
    let f = f1 - 1.0;
    let k = f64::from(ki);
    let s = f / (2.0 + f);
    let s2 = s * s;
    let s4 = s2 * s2;
    let odd = s4.mul_add(s4.mul_add(s4.mul_add(L7, L5), L3), L1);
    let even = s4.mul_add(s4.mul_add(L6, L4), L2);
    let r = s2.mul_add(odd, s4 * even);
    // k*Ln2Hi - ((hfsq - (s*(hfsq+R) + k*Ln2Lo)) - f), with hfsq = 0.5*f*f.
    let half = 0.5 * f;
    let low = s.mul_add(half.mul_add(f, r), k * LN2_LO);
    let rest = half.mul_add(f, -low) - f;
    k.mul_add(LN2_HI, -rest)
}

/// `Float.log2`. A power of two has a whole answer.
pub fn log2(x: f64) -> f64 {
    let (fraction, exponent) = frexp(x);
    if fraction == 0.5 {
        return f64::from(exponent - 1);
    }
    log(fraction).mul_add(LOG2_E, f64::from(exponent))
}

/// `Float.log10`.
pub fn log10(x: f64) -> f64 {
    log(x) * LOG10_E
}

/// `Float.hypot`: `sqrt(x*x + y*y)` with no overflow on the way.
pub fn hypot(x: f64, y: f64) -> f64 {
    let (x, y) = (x.abs(), y.abs());
    if x.is_infinite() || y.is_infinite() {
        return f64::INFINITY;
    }
    if x.is_nan() || y.is_nan() {
        return NAN;
    }
    let (large, small) = if x < y { (y, x) } else { (x, y) };
    if large == 0.0 {
        return 0.0;
    }
    let ratio = small / large;
    large * ratio.mul_add(ratio, 1.0).sqrt()
}

/// `Float.pow`, with IEEE 754's special cases (pow.go).
pub fn pow(x: f64, y: f64) -> f64 {
    if y == 0.0 || x == 1.0 {
        return 1.0;
    }
    if y == 1.0 {
        return x;
    }
    if x.is_nan() || y.is_nan() {
        return NAN;
    }
    if x == 0.0 {
        let signed = x.is_sign_negative() && is_odd(y);
        return match (y < 0.0, signed) {
            (true, true) => f64::NEG_INFINITY,
            (true, false) => f64::INFINITY,
            (false, true) => x,
            (false, false) => 0.0,
        };
    }
    if y.is_infinite() {
        return whole_power_limit(x, y);
    }
    if x == f64::NEG_INFINITY {
        return pow(1.0 / x, -y);
    }
    if x == f64::INFINITY {
        return if y < 0.0 { 0.0 } else { f64::INFINITY };
    }
    if y == 0.5 {
        return sqrt(x);
    }
    if y == -0.5 {
        return 1.0 / sqrt(x);
    }

    let mut whole = y.abs().trunc();
    let mut fraction = y.abs() - whole;
    if fraction != 0.0 && x < 0.0 {
        return NAN;
    }
    if whole >= 9_223_372_036_854_775_808.0 {
        return whole_power_limit(x, y);
    }

    // The answer is mantissa * 2^exponent: x to the fraction, times x to the
    // whole by repeated squaring.
    let mut mantissa = 1.0;
    let mut exponent = 0i64;
    if fraction != 0.0 {
        if fraction > 0.5 {
            fraction -= 1.0;
            whole += 1.0;
        }
        mantissa = exp(fraction * log(x));
    }
    let (mut square, square_exponent) = frexp(x);
    let mut square_exponent = i64::from(square_exponent);
    let mut left = whole as i64;
    while left != 0 {
        // Past here the answer is 0 or an infinity, whatever is left.
        if !(-4096..=4096).contains(&square_exponent) {
            exponent += square_exponent;
            break;
        }
        if left & 1 == 1 {
            mantissa *= square;
            exponent += square_exponent;
        }
        square *= square;
        square_exponent *= 2;
        if square < 0.5 {
            square += square;
            square_exponent -= 1;
        }
        left >>= 1;
    }
    if y < 0.0 {
        mantissa = 1.0 / mantissa;
        exponent = -exponent;
    }
    ldexp(mantissa, exponent)
}

/// `x` to a power so large that only its sign counts, `x` being neither 0
/// nor 1.
fn whole_power_limit(x: f64, y: f64) -> f64 {
    if x == -1.0 {
        1.0
    } else if (x.abs() < 1.0) == (y > 0.0) {
        0.0
    } else {
        f64::INFINITY
    }
}

/// Whether `x` is an odd whole number. From 2^53 up, every Float is even.
fn is_odd(x: f64) -> bool {
    x.abs() < 9_007_199_254_740_992.0 && (x % 2.0).abs() == 1.0
}

/// A subnormal Float scaled up to a normal one, with the power of two that
/// undoes it.
fn normalize(x: f64) -> (f64, i32) {
    if x.abs() < f64::MIN_POSITIVE {
        (x * TWO_52, -52)
    } else {
        (x, 0)
    }
}

/// `x` as `fraction * 2^exponent`, the fraction's size from 0.5 up to 1. A
/// zero, an infinity and a NaN are themselves, with 0.
fn frexp(x: f64) -> (f64, i32) {
    if x == 0.0 || !x.is_finite() {
        return (x, 0);
    }
    let (x, scaled) = normalize(x);
    let bits = x.to_bits();
    let exponent = (bits >> 52 & 0x7ff) as i32 - 1022;
    let fraction = f64::from_bits(bits & !(0x7ff << 52) | 1022 << 52);
    (fraction, exponent + scaled)
}

/// `x * 2^exponent`, rounded once.
fn ldexp(x: f64, exponent: i64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let (fraction, own) = frexp(x);
    // The exponent of the answer's leading bit.
    let mut exponent = exponent + i64::from(own) - 1;
    if exponent < -1075 {
        return 0f64.copysign(x);
    }
    if exponent > 1023 {
        return f64::INFINITY.copysign(x);
    }
    let mut scale = 1.0;
    if exponent < -1022 {
        exponent += 53;
        scale = 0.5 / TWO_52;
    }
    let bits = fraction.to_bits() & !(0x7ff << 52);
    f64::from_bits(bits | ((exponent + 1023) as u64) << 52) * scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_are_gos_on_arm64() {
        assert_eq!(exp(1.0), std::f64::consts::E);
        assert_eq!(exp(-744.7), f64::from_bits(1));
        assert_eq!(exp(-745.0), 0.0);
        assert_eq!(log(1.0), 0.0);
        assert_eq!(log2(8.0), 3.0);
        assert_eq!(log10(100.0), 2.0);
        assert_eq!(hypot(3.0, 4.0), 5.0);
        assert_eq!(pow(2.0, -1074.0), f64::from_bits(1));
        assert_eq!(pow(-2.0, 3.0), -8.0);
        assert_eq!(pow(1.5, 1e300), f64::INFINITY);
    }

    #[test]
    fn the_special_cases_are_ieee_754s() {
        assert_eq!(pow(f64::NAN, 0.0), 1.0);
        assert_eq!(pow(-0.0, -3.0), f64::NEG_INFINITY);
        assert_eq!(pow(f64::NEG_INFINITY, 3.0), f64::NEG_INFINITY);
        assert_eq!(pow(-1.0, f64::INFINITY), 1.0);
        for nan in [pow(-8.0, 1.0 / 3.0), log(-1.0), hypot(f64::NAN, 1.0)] {
            assert_eq!(nan.to_bits(), NAN.to_bits());
        }
        assert_eq!(hypot(f64::NAN, f64::NEG_INFINITY), f64::INFINITY);
        assert_eq!(sqrt(-0.0).to_bits(), (-0.0f64).to_bits());
    }

    #[test]
    fn ldexp_undoes_frexp() {
        for x in [1.0, -3.5, 1e-310, f64::MAX, f64::MIN_POSITIVE, -5e-324] {
            let (fraction, exponent) = frexp(x);
            assert!((0.5..1.0).contains(&fraction.abs()), "{x}");
            assert_eq!(ldexp(fraction, exponent.into()), x);
        }
    }
}
