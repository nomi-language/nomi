//! Nomi's `Float`: the rules that are not `f64`'s own. `+`, `-`, `*`, `/`,
//! negation and the ordering operators are IEEE 754's, as Rust's are.

use crate::{Decimal, Fault, Int, RoundingMode};

/// The NaN Nomi's `Float.nan` answers, with Go's bits for one. `f64::NAN`
/// has other bits, which `Float.to_bits` would show.
pub const NAN: f64 = f64::from_bits(0x7ff8_0000_0000_0001);

/// Renders a Float: every digit for everyday magnitudes, an exponent below
/// 1e-4 and from 1e21 up, and always a decimal point, so that a reader can
/// tell a Float from an Int.
///
/// The digits are the shortest that read back as the same Float.
pub fn format_float(x: f64) -> String {
    let (mantissa, exponent) = match digits(x) {
        Ok(digits) => digits,
        Err(name) => return name.into(),
    };
    let (text, power) = if (-4..21).contains(&exponent) {
        (positional(&mantissa, exponent), String::new())
    } else {
        (mantissa, format!("e{exponent}"))
    };
    let point = if text.contains('.') { "" } else { ".0" };
    format!("{text}{point}{power}")
}

/// Go's `strconv.FormatFloat(x, 'g', -1, 64)`, which JSON's numbers are
/// written with: an exponent of at least two digits below 1e-4 and from 1e6
/// up, and no decimal point in a whole number.
pub fn format_general(x: f64) -> String {
    match digits(x) {
        Ok((mantissa, exponent)) if (-4..6).contains(&exponent) => positional(&mantissa, exponent),
        Ok((mantissa, exponent)) => format!("{mantissa}e{exponent:+03}"),
        Err(name) => name.into(),
    }
}

/// [`shortest`]'s digits, as `-d.ddd`, and its exponent, or the name of a
/// Float that has none.
fn digits(x: f64) -> Result<(String, i32), &'static str> {
    if x.is_nan() {
        return Err("NaN");
    }
    if x.is_infinite() {
        return Err(if x > 0.0 { "+Inf" } else { "-Inf" });
    }
    let text = shortest(x);
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    Ok((mantissa.into(), exponent.parse().unwrap_or(0)))
}

/// `-d.ddd` times a power of ten, written out.
fn positional(mantissa: &str, exponent: i32) -> String {
    let sign = if mantissa.starts_with('-') { "-" } else { "" };
    let digits = mantissa.trim_start_matches('-').replace('.', "");
    // How many digits stand before the point.
    let whole = exponent + 1;
    let zeros = |n: i32| "0".repeat(n.max(0) as usize);
    if whole <= 0 {
        return format!("{sign}0.{}{digits}", zeros(-whole));
    }
    match digits.split_at_checked(whole as usize) {
        Some((before, after)) if !after.is_empty() => format!("{sign}{before}.{after}"),
        _ => format!("{sign}{digits}{}", zeros(whole - digits.len() as i32)),
    }
}

/// The fewest digits that read back as `x`, as `-d.ddde-dd`, and of those the
/// nearest to `x`. When two are equally near, the last digit is even, as
/// Go's is: 1191657247416228.25 ends in .2. Rust's shortest form takes the
/// upper one there and its form with a set number of digits takes the even
/// one, so the second is used wherever it reads back as `x`.
fn shortest(x: f64) -> String {
    let text = format!("{x:e}");
    let places = match (text.find('.'), text.find('e')) {
        (Some(point), Some(end)) => end - point - 1,
        _ => 0,
    };
    let even = format!("{x:.places$e}");
    if even.parse() == Ok(x) {
        even
    } else {
        text
    }
}

/// `String.to_float`: the Float nearest a number written
/// `[+-] digits [. digits] [e [+-] digits]`, with surrounding whitespace
/// trimmed. `None` for any other text and for a magnitude past the largest
/// Float. A magnitude too small to hold reads as zero.
pub fn parse_float(s: &str) -> Option<f64> {
    let s = s.trim();
    let (number, exponent) = match s.split_once(['e', 'E']) {
        Some((number, exponent)) => (number, Some(exponent)),
        None => (s, None),
    };
    let unsigned = number.strip_prefix(['+', '-']).unwrap_or(number);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, "0"));
    if !all_digits(whole) || !all_digits(fraction) {
        return None;
    }
    let power = match exponent {
        Some(text) => read_exponent(text)?,
        None => 0,
    };
    let x: f64 = format!("{number}e{power}").parse().ok()?;
    x.is_finite().then_some(x)
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// A decimal exponent as Go's strconv reads one: it takes no digit after the
/// value reaches 10000, so 100000 reads as 10000. Only a number written with
/// thousands of digits can show it.
fn read_exponent(s: &str) -> Option<i32> {
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    if !all_digits(digits) {
        return None;
    }
    let mut power = 0;
    for b in digits.bytes() {
        if power < 10000 {
            power = power * 10 + i32::from(b - b'0');
        }
    }
    Some(if s.starts_with('-') { -power } else { power })
}

/// `Float.remainder`: `a - b * trunc(a / b)` computed exactly, with `a`'s
/// sign. NaN for a zero `b` or an infinite `a`.
pub fn rem(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r.is_nan() {
        NAN
    } else {
        r
    }
}

/// `==` on Float, which holds for two NaNs.
#[inline]
pub fn eq(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

/// The bits a Float hashes by: one value for every NaN and one for both
/// zeros, so that equal Floats hash alike.
pub fn hash_bits(x: f64) -> u64 {
    if x.is_nan() {
        NAN.to_bits()
    } else if x == 0.0 {
        0
    } else {
        x.to_bits()
    }
}

/// `Float.to_int`: `x` truncated toward zero, exactly, or `None` for NaN and
/// the infinities.
pub fn to_int(x: f64) -> Option<Int> {
    if !x.is_finite() {
        return None;
    }
    let (mantissa, exponent) = parts(x.trunc());
    if exponent >= 0 {
        return Int::from(mantissa).shl(&Int::from(exponent)).ok();
    }
    // A whole Float's low bits are zero, so the shift drops nothing.
    Some(Int::from(mantissa >> exponent.unsigned_abs().min(63)))
}

/// `Float.round`: `x`'s exact binary value rounded to `scale` digits after
/// the point, then the Float nearest that. NaN and the infinities pass
/// through, and a zero result keeps `x`'s sign.
pub fn round(x: f64, scale: &Int, mode: RoundingMode) -> Result<f64, Fault> {
    let scale = scale.saturated();
    if scale == 0 && mode == RoundingMode::HalfEven {
        return Ok(x.round_ties_even());
    }
    // A finite Float has at most 1074 digits after the point, so a scale
    // from 1100 up keeps every one.
    if !x.is_finite() || x == 0.0 || scale >= 1100 {
        return Ok(x);
    }
    // 10^400 is past the largest Float, so every lower scale rounds alike.
    let scale = Int::from(scale.max(-400));
    let rounded = Decimal::exact(x).round(&scale, mode)?.to_f64();
    Ok(if rounded == 0.0 {
        0f64.copysign(x)
    } else {
        rounded
    })
}

/// `Float.to_bits_32`: the bits of the nearest 32-bit float, ties to even.
pub fn to_bits_32(x: f64) -> i64 {
    (x as f32).to_bits().into()
}

/// `Float.from_bits_32`: the 32-bit float with `n`'s low 32 bits, widened.
pub fn from_bits_32(n: &Int) -> f64 {
    f32::from_bits(n.low64() as u32).into()
}

/// `Float.from_bits`: the Float with `n`'s low 64 bits.
pub fn from_bits(n: &Int) -> f64 {
    f64::from_bits(n.low64())
}

/// std/averageable's `int_ratio_to_float`: the Float nearest `num / den`,
/// ties to even, and an infinity past Float's range.
pub fn int_ratio(num: &Int, den: &Int) -> Result<f64, Fault> {
    if den.sign() <= 0 {
        return Err(Fault::new(format!(
            "int_ratio_to_float: denominator {den} is not positive"
        )));
    }
    Ok(ratio(num, den))
}

/// A finite `x` as `mantissa * 2^exponent`.
pub(crate) fn parts(x: f64) -> (i64, i64) {
    let bits = x.to_bits();
    let fraction = (bits & ((1 << 52) - 1)) as i64;
    let biased = ((bits >> 52) & 0x7ff) as i64;
    let (magnitude, exponent) = if biased == 0 {
        (fraction, -1074) // zero or a subnormal
    } else {
        (fraction | (1 << 52), biased - 1075)
    };
    (if x < 0.0 { -magnitude } else { magnitude }, exponent)
}

/// The Float nearest `num / den` for a positive `den`, ties to even.
pub(crate) fn ratio(num: &Int, den: &Int) -> f64 {
    if num.is_zero() {
        return 0.0;
    }
    // The quotient is taken in units of 2^unit, small enough to leave at
    // least two bits below the last bit the Float keeps. 2^-1074 is the
    // smallest Float.
    let magnitude = num.magnitude_bits() - den.magnitude_bits();
    let unit = (magnitude - 1 - 52).max(-1074) - 2;
    let scaled = |n: &Int, by: i64| n.shl(&Int::from(by.max(0)));
    let divided = scaled(&num.abs(), -unit)
        .and_then(|n| n.quo_rem(&scaled(den, unit)?))
        .ok()
        .and_then(|(q, r)| Some((q.as_i64()? as u64, !r.is_zero())));
    let x = f64::from_bits(match divided {
        // The lowest bit stands for everything the division left.
        Some((q, inexact)) => nearest_bits(q | u64::from(inexact), unit),
        None => f64::INFINITY.to_bits(), // a shift too large to make
    });
    if num.is_negative() {
        -x
    } else {
        x
    }
}

/// The bits of the Float nearest `q * 2^unit`, ties to even. `q` has at
/// least two bits below the last one the Float keeps.
fn nearest_bits(q: u64, unit: i64) -> u64 {
    let bits = i64::from(64 - q.leading_zeros());
    let drop = (bits - 53).max(-1074 - unit);
    let (mut kept, low) = (q >> drop, q & ((1 << drop) - 1));
    let half = 1 << (drop - 1);
    if low > half || (low == half && kept & 1 == 1) {
        kept += 1;
    }
    // Adding the mantissa to the exponent field carries its top bit into
    // the exponent, for a normal Float, a subnormal one and one that
    // rounded up to the next power of two alike.
    let exponent = (unit + drop + 1074).min(0x7ff) as u64;
    ((exponent << 52) + kept).min(f64::INFINITY.to_bits())
}
