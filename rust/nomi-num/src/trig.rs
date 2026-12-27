//! `Angle`'s sine, cosine and tangent and their inverses, each with the bits
//! Go's `math` package gives on arm64 (`sin.go`, `tan.go`, `trig_reduce.go`,
//! `asin.go`, `atan.go` and `atan2.go`), ported as [`crate::math`]'s are:
//! [`f64::mul_add`] stands where Go's arm64 build fuses, and nowhere else.
//!
//! A NaN comes back as it is, but from `cos` and `atan2`, which answer Go's
//! own one.

// The constants have the digits Go's source gives them.
#![allow(clippy::excessive_precision)]

use std::f64::consts::{FRAC_2_PI, FRAC_PI_2, FRAC_PI_4, PI};

use crate::float::NAN;

/// `radians`' sine.
pub fn sin(x: f64) -> f64 {
    if x == 0.0 || x.is_nan() {
        return x;
    }
    if x.is_infinite() {
        return NAN;
    }
    let (octant, z) = reduce(x.abs());
    let y = match octant & 3 {
        1 | 2 => cosine_near_zero(z),
        _ => sine_near_zero(z),
    };
    if (octant > 3) != (x < 0.0) {
        -y
    } else {
        y
    }
}

/// `radians`' cosine.
pub fn cos(x: f64) -> f64 {
    if !x.is_finite() {
        return NAN;
    }
    let (octant, z) = reduce(x.abs());
    let y = match octant & 3 {
        1 | 2 => sine_near_zero(z),
        _ => cosine_near_zero(z),
    };
    if (octant > 3) != (octant & 3 > 1) {
        -y
    } else {
        y
    }
}

/// `radians`' tangent.
pub fn tan(x: f64) -> f64 {
    const P: [f64; 3] = [
        -1.30936939181383777646e4,
        1.15351664838587416140e6,
        -1.79565251976484877988e7,
    ];
    const Q: [f64; 4] = [
        1.36812963470692954678e4,
        -1.32089234440210967447e6,
        2.50083801823357915839e7,
        -5.38695755929454629881e7,
    ];
    if x == 0.0 || x.is_nan() {
        return x;
    }
    if x.is_infinite() {
        return NAN;
    }
    let (octant, z) = reduce(x.abs());
    let zz = z * z;
    let mut y = z;
    if zz > 1e-14 {
        let ratio = zz * polynomial(zz, P) / tail(zz, z.mul_add(z, Q[0]), &Q[1..]);
        y = z.mul_add(ratio, z);
    }
    if octant & 2 == 2 {
        y = -1.0 / y;
    }
    if x < 0.0 {
        -y
    } else {
        y
    }
}

/// The angle whose sine is `x`, NaN past 1 either way.
pub fn asin(x: f64) -> f64 {
    if x == 0.0 || x.is_nan() {
        return x;
    }
    let size = x.abs();
    if size > 1.0 {
        return NAN;
    }
    let other = (-size).mul_add(size, 1.0).sqrt();
    let angle = if size > 0.7 {
        FRAC_PI_2 - atan_above_zero(other / size)
    } else {
        atan_above_zero(size / other)
    };
    if x < 0.0 {
        -angle
    } else {
        angle
    }
}

/// The angle whose cosine is `x`, NaN past 1 either way.
pub fn acos(x: f64) -> f64 {
    FRAC_PI_2 - asin(x)
}

/// The angle whose tangent is `x`.
pub fn atan(x: f64) -> f64 {
    if x == 0.0 || x.is_nan() {
        x
    } else if x > 0.0 {
        atan_above_zero(x)
    } else {
        -atan_above_zero(-x)
    }
}

/// The angle of the point `(x, y)`, from -pi to pi, with IEEE 754's special
/// cases.
pub fn atan2(y: f64, x: f64) -> f64 {
    const THREE_QUARTERS: f64 = 2.356194490192344928846982537459627163;
    if x.is_nan() || y.is_nan() {
        return NAN;
    }
    let left = x.is_sign_negative();
    let special = match (y, x) {
        (0.0, _) if left => PI,
        (0.0, _) => 0.0,
        (_, 0.0) => FRAC_PI_2,
        _ => match (y.is_infinite(), x.is_infinite()) {
            (true, true) if left => THREE_QUARTERS,
            (true, true) => FRAC_PI_4,
            (true, false) => FRAC_PI_2,
            (false, true) if left => PI,
            (false, true) => 0.0,
            (false, false) => {
                let angle = atan(y / x);
                return match (left, angle <= 0.0) {
                    (false, _) => angle,
                    (true, true) => angle + PI,
                    (true, false) => angle - PI,
                };
            }
        },
    };
    special.copysign(y)
}

/// The sine of a `z` no further from 0 than a quarter of pi.
fn sine_near_zero(z: f64) -> f64 {
    const SIN: [f64; 6] = [
        1.58962301576546568060e-10,
        -2.50507477628578072866e-8,
        2.75573136213857245213e-6,
        -1.98412698295895385996e-4,
        8.33333333332211858878e-3,
        -1.66666666666666307295e-1,
    ];
    let zz = z * z;
    (z * zz).mul_add(polynomial(zz, SIN), z)
}

/// The cosine of a `z` no further from 0 than a quarter of pi.
fn cosine_near_zero(z: f64) -> f64 {
    const COS: [f64; 6] = [
        -1.13585365213876817300e-11,
        2.08757008419747316778e-9,
        -2.75573141792967388112e-7,
        2.48015872888517045348e-5,
        -1.38888888888730564116e-3,
        4.16666666666665929218e-2,
    ];
    let zz = z * z;
    (zz * zz).mul_add(polynomial(zz, COS), (-0.5f64).mul_add(zz, 1.0))
}

/// The polynomial of these coefficients, the highest power's first.
fn polynomial<const N: usize>(x: f64, coefficients: [f64; N]) -> f64 {
    match coefficients.split_first() {
        Some((&first, rest)) => tail(x, first, rest),
        None => 0.0,
    }
}

/// The rest of a polynomial whose higher powers come to `y`.
fn tail(x: f64, y: f64, coefficients: &[f64]) -> f64 {
    coefficients.iter().fold(y, |y, &c| y.mul_add(x, c))
}

/// `atan` from 0 to 0.66.
fn atan_near_zero(x: f64) -> f64 {
    const P: [f64; 5] = [
        -8.750608600031904122785e-01,
        -1.615753718733365076637e+01,
        -7.500855792314704667340e+01,
        -1.228866684490136173410e+02,
        -6.485021904942025371773e+01,
    ];
    const Q: [f64; 5] = [
        2.485846490142306297962e+01,
        1.650270098316988542046e+02,
        4.328810604912902668951e+02,
        4.853903996359136964868e+02,
        1.945506571482613964425e+02,
    ];
    let z = x * x;
    let ratio = z * polynomial(z, P) / tail(z, x.mul_add(x, Q[0]), &Q[1..]);
    x.mul_add(ratio, x)
}

fn atan_above_zero(x: f64) -> f64 {
    /// What half of pi has past [`FRAC_PI_2`].
    const MORE_BITS: f64 = 6.123233995736765886130e-17;
    /// The tangent of three eighths of pi.
    const TAN_3_PI_8: f64 = 2.41421356237309504880;
    if x <= 0.66 {
        atan_near_zero(x)
    } else if x > TAN_3_PI_8 {
        FRAC_PI_2 - atan_near_zero(1.0 / x) + MORE_BITS
    } else {
        FRAC_PI_4 + atan_near_zero((x - 1.0) / (x + 1.0)) + 0.5 * MORE_BITS
    }
}

/// Which eighth of a turn `x` is in, rounded up to an even one, and what is
/// left of `x`, no further from 0 than a quarter of pi. `x` is finite and not
/// below 0.
fn reduce(x: f64) -> (u64, f64) {
    /// A quarter of pi in three parts, so that a whole number of the first
    /// two is exact.
    const PI_4: [f64; 3] = [
        7.85398125648498535156e-1,
        3.77489470793079817668e-8,
        2.69515142907905952645e-15,
    ];
    if x >= (1 << 29) as f64 {
        return reduce_large(x);
    }
    let octant = (x * (2.0 * FRAC_2_PI)) as u64;
    let octant = octant + (octant & 1);
    let y = octant as f64;
    let z = PI_4.iter().fold(x, |z, &part| (-y).mul_add(part, z));
    (octant & 7, z)
}

/// [`reduce`] for an `x` from 2^29 up (Payne and Hanek): `x`'s mantissa
/// times the bits of 4/pi that its exponent makes count.
fn reduce_large(x: f64) -> (u64, f64) {
    const MANTISSA: u32 = 52;
    const BIAS: i32 = 1023;
    /// The bits of 4/pi, from its whole part on.
    const FOUR_OVER_PI: [u64; 20] = [
        0x0000000000000001,
        0x45f306dc9c882a53,
        0xf84eafa3ea69bb81,
        0xb6c52b3278872083,
        0xfca2c757bd778ac3,
        0x6e48dc74849ba5c0,
        0x0c925dd413a32439,
        0xfc3bd63962534e7d,
        0xd1046bea5d768909,
        0xd338e04d68befc82,
        0x7323ac7306a673e9,
        0x3908bf177bf25076,
        0x3ff12fffbc0b301f,
        0xde5e2316b414da3e,
        0xda6cfd9e4f96136e,
        0x9e8c7ecd3cbfd45a,
        0xea4f758fd7cbe2f6,
        0x7a0e73ef14a525d4,
        0xd7f6bf623f1aba10,
        0xac06608df8f6d757,
    ];
    let bits = x.to_bits();
    let exponent = (bits >> MANTISSA) as i32 - BIAS - MANTISSA as i32;
    let mantissa = u128::from(bits & ((1 << MANTISSA) - 1) | 1 << MANTISSA);
    // A Float's exponent is below 971 here, so the last word read is the
    // nineteenth.
    let (word, shift) = ((exponent + 61) as usize / 64, (exponent + 61) % 64);
    let digits = |at: usize| {
        let pair = u128::from(FOUR_OVER_PI[at]) << 64 | u128::from(FOUR_OVER_PI[at + 1]);
        (pair << shift >> 64) as u64
    };
    let third = (u128::from(digits(word + 2)) * mantissa) >> 64;
    let second = u128::from(digits(word + 1)) * mantissa;
    let first = (u128::from(digits(word)) * mantissa) << 64;
    let product = first.wrapping_add(second).wrapping_add(third);
    let (high, low) = ((product >> 64) as u64, product as u64);

    let octant = high >> 61;
    let fraction = high << 3 | low >> 61;
    let zeros = fraction.leading_zeros() + 1;
    // Go takes the low word's own top bits here, past the three that it has
    // moved up already.
    let mantissa = fraction.checked_shl(zeros).unwrap_or(0)
        | low.checked_shr(64u32.wrapping_sub(zeros)).unwrap_or(0);
    let exponent = (BIAS as u64).wrapping_sub(zeros.into());
    let z = f64::from_bits(mantissa >> (64 - MANTISSA) | exponent << MANTISSA);
    if octant & 1 == 1 {
        ((octant + 1) & 7, (z - 1.0) * FRAC_PI_4)
    } else {
        (octant, z * FRAC_PI_4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_are_gos_on_arm64() {
        assert_eq!(tan(FRAC_PI_4), 0.9999999999999998);
        assert_eq!(tan(2.0), -2.185039863261519);
        assert_eq!(asin(1.0), FRAC_PI_2);
        assert_eq!(acos(-1.0), PI);
        assert_eq!(atan(1.0), FRAC_PI_4);
        assert_eq!(atan2(-1.0, -1.0), -2.356194490192345);
        // Past where the first way of taking whole turns away is exact.
        assert_eq!(sin(1e22), -0.8522008497671889);
        assert_eq!(cos(f64::MAX), -0.9999876894265599);
    }

    #[test]
    fn the_special_cases_are_ieee_754s() {
        let nan = NAN.to_bits();
        for f in [sin, cos, tan] {
            assert_eq!(f(f64::INFINITY).to_bits(), nan);
            assert_eq!(f(NAN).to_bits(), nan);
        }
        assert_eq!(asin(1.5).to_bits(), nan);
        assert_eq!(sin(-0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(atan(f64::NEG_INFINITY), -FRAC_PI_2);
        assert_eq!(atan2(-0.0, -1.0), -PI);
        assert_eq!(atan2(-0.0, 1.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(atan2(f64::INFINITY, f64::NEG_INFINITY), 3.0 * FRAC_PI_4);
        assert_eq!(atan2(f64::NAN, 0.0).to_bits(), nan);
    }
}
