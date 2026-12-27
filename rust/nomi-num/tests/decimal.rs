//! The cases of rt/decimal_test.go and rt/decimalstd_test.go.

use std::cmp::Ordering;

use nomi_num::RoundingMode::{Ceiling, Down, Floor, HalfDown, HalfEven, HalfUp, Up};
use nomi_num::{Decimal, Fault, Int, RoundingMode};

fn dec(text: &str) -> Decimal {
    Decimal::parse(text).unwrap_or_else(|| panic!("{text:?} is not a Decimal"))
}

fn at(mantissa: i64, scale: i32) -> Decimal {
    Decimal::new(Int::from(mantissa), scale)
}

fn int(n: i64) -> Int {
    Int::from(n)
}

/// A result's text, or "" for None.
fn text(d: Option<Decimal>) -> String {
    d.map_or_else(String::new, |d| d.to_string())
}

#[test]
fn parse_and_text_round_trip() {
    for (given, want) in [
        ("1.50", "1.50"),
        ("1.5", "1.5"),
        ("5", "5"),
        ("-0.001", "-0.001"),
        ("0.5", "0.5"),
        ("0.05", "0.05"),
        ("-0.5", "-0.5"),
        ("0", "0"),
        ("0.00", "0.00"),
        ("-0", "0"),
        ("-0.0", "0.0"),
        ("1_000.00", "1000.00"),
        ("1_000_000", "1000000"),
        (
            "123456789012345678901234567890.5",
            "123456789012345678901234567890.5",
        ),
        ("+5", "5"),
        ("+1.50", "1.50"),
        ("100", "100"),
        ("100.00", "100.00"),
    ] {
        assert_eq!(dec(given).to_string(), want, "{given}");
    }
}

#[test]
fn parse_reads_the_scale() {
    for (given, scale) in [
        ("1.50", 2),
        ("1.5", 1),
        ("5", 0),
        ("-0.001", 3),
        ("1_000.00", 2),
        ("100", 0),
    ] {
        assert_eq!(dec(given).scale(), scale, "{given}");
    }
}

#[test]
fn parse_rejects_garbage() {
    for given in [
        "", "   ", "abc", "1.2.3", "1.", ".5", "1e3", "1.5e3", "--5", "+-5", "5d", "1 000",
        "1,000", "0x10", "_5", "-", "+", ".",
    ] {
        assert!(Decimal::parse(given).is_none(), "{given:?}");
    }
}

#[test]
fn add_and_sub() {
    for (a, b, sum, difference) in [
        ("1.50", "1.5", "3.00", "0.00"),
        ("1.5", "1.50", "3.00", "0.00"),
        ("0.1", "0.2", "0.3", "-0.1"),
        ("5", "3", "8", "2"),
        ("10.00", "0.005", "10.005", "9.995"),
        ("-1.5", "2.5", "1.0", "-4.0"),
    ] {
        assert_eq!(dec(a).add(&dec(b)).unwrap().to_string(), sum, "{a} + {b}");
        assert_eq!(
            dec(a).sub(&dec(b)).unwrap().to_string(),
            difference,
            "{a} - {b}"
        );
    }
}

#[test]
fn mul() {
    for (a, b, want) in [
        ("1.50", "1.5", "2.250"),
        ("5", "3", "15"),
        ("0.1", "0.1", "0.01"),
        ("-2.0", "3.00", "-6.000"),
        ("0", "5.50", "0.00"),
    ] {
        assert_eq!(dec(a).mul(&dec(b)).unwrap().to_string(), want, "{a} * {b}");
    }
}

#[test]
fn a_mantissa_past_i64_is_exact() {
    let sum = dec("9999999999999999999999999999.99").add(&dec("0.01"));
    assert_eq!(sum.unwrap().to_string(), "10000000000000000000000000000.00");
    let product = dec("12345678901234567890").mul(&dec("98765432109876543210"));
    assert_eq!(
        product.unwrap().mantissa().to_string(),
        "1219326311370217952237463801111263526900"
    );
}

#[test]
fn divide_exact() {
    for (a, b, want) in [
        ("10.00", "4", "2.50"),
        ("1", "8", "0.125"),
        ("1", "4", "0.25"),
        ("10", "2", "5"),
        ("7.5", "2.5", "3"),
        ("1", "5", "0.2"),
        ("1", "2", "0.5"),
        ("1", "10", "0.1"),
        ("10", "3", ""),
        ("1", "3", ""),
        ("1", "7", ""),
        ("2", "6", ""),
        ("0", "5", "0"),
        ("6", "8", "0.75"),
    ] {
        let got = dec(a).divide_exact(&dec(b)).unwrap();
        if let Some(q) = &got {
            let back = q.mul(&dec(b)).unwrap();
            assert!(back.equals(&dec(a)).unwrap(), "{a} / {b} * {b}");
        }
        assert_eq!(text(got), want, "{a} / {b}");
    }
    let fault = dec("1").divide_exact(&dec("0")).unwrap_err();
    assert_eq!(fault.message(), "division by zero");
}

#[test]
fn round_to_a_whole_number_in_every_mode() {
    // Java's RoundingMode table.
    for (given, want) in [
        ("5.5", ["6", "5", "6", "5", "6", "5", "6"]),
        ("2.5", ["3", "2", "3", "2", "3", "2", "2"]),
        ("1.6", ["2", "1", "2", "1", "2", "2", "2"]),
        ("1.1", ["2", "1", "2", "1", "1", "1", "1"]),
        ("1.0", ["1", "1", "1", "1", "1", "1", "1"]),
        ("-1.0", ["-1", "-1", "-1", "-1", "-1", "-1", "-1"]),
        ("-1.1", ["-2", "-1", "-1", "-2", "-1", "-1", "-1"]),
        ("-1.6", ["-2", "-1", "-1", "-2", "-2", "-2", "-2"]),
        ("-2.5", ["-3", "-2", "-2", "-3", "-3", "-2", "-2"]),
        ("-5.5", ["-6", "-5", "-5", "-6", "-6", "-5", "-6"]),
    ] {
        for (mode, want) in RoundingMode::ALL.into_iter().zip(want) {
            round(given, 0, mode, want);
        }
    }
}

fn round(given: &str, scale: i32, mode: RoundingMode, want: &str) {
    let got = dec(given).round(&int(scale.into()), mode).unwrap();
    assert_eq!(got.to_string(), want, "round({given}, {scale}, {mode})");
    assert_eq!(got.scale(), scale, "round({given}, {scale}, {mode})");
}

#[test]
fn round_at_a_scale() {
    for (given, scale, mode, want) in [
        ("0.5", 0, HalfEven, "0"),
        ("0.5", 0, HalfUp, "1"),
        ("0.5", 0, HalfDown, "0"),
        ("3.5", 0, HalfEven, "4"),
        ("3.5", 0, HalfDown, "3"),
        ("1.005", 2, HalfUp, "1.01"),
        ("1.005", 2, HalfEven, "1.00"),
        ("1.015", 2, HalfEven, "1.02"),
        ("2.345", 2, HalfEven, "2.34"),
        ("2.355", 2, HalfEven, "2.36"),
        ("1.234", 2, Down, "1.23"),
        ("1.236", 2, Down, "1.23"),
        ("1.234", 2, Up, "1.24"),
        ("-1.234", 2, Up, "-1.24"),
        ("-1.234", 2, Down, "-1.23"),
        ("1.5", 2, HalfEven, "1.50"),
        ("1.2", 2, Up, "1.20"),
        ("1234", -2, HalfUp, "1200"),
        ("1250", -2, HalfUp, "1300"),
        ("1234.56", -2, HalfUp, "1200"),
        ("1234", -1, HalfEven, "1230"),
        ("1250", -2, HalfEven, "1200"),
        ("1350", -2, HalfEven, "1400"),
        ("-1250", -2, HalfUp, "-1300"),
        ("1234", -2, Down, "1200"),
        ("1299", -2, Up, "1300"),
        ("0.4", 0, Up, "1"),
        ("0.4", 0, Down, "0"),
        ("0.4", 0, HalfUp, "0"),
        ("0.6", 0, HalfUp, "1"),
        ("-0.4", 0, Up, "-1"),
        ("-0.4", 0, Down, "0"),
        ("-0.4", 0, Ceiling, "0"),
        ("-0.4", 0, Floor, "-1"),
        ("0.4", 0, Ceiling, "1"),
        ("0.4", 0, Floor, "0"),
        ("-0.5", 0, HalfEven, "0"),
        ("-0.5", 0, HalfUp, "-1"),
        ("-1.5", 0, HalfEven, "-2"),
    ] {
        round(given, scale, mode, want);
    }
}

#[test]
fn a_negative_scale_is_zeros_after_the_mantissa() {
    for (mantissa, scale, want) in [
        (12, -2, "1200"),
        (12, -1, "120"),
        (123, -1, "1230"),
        (-12, -2, "-1200"),
        (5, -3, "5000"),
        (0, -2, "0"),
        (0, -1, "0"),
    ] {
        assert_eq!(at(mantissa, scale).to_string(), want);
    }
}

#[test]
fn exact_forms_answer_none_when_a_digit_is_lost() {
    for (given, scale, want) in [
        ("1.50", 2, "1.50"),
        ("1.500", 1, "1.5"),
        ("1.5", 3, "1.500"),
        ("1.555", 2, ""),
        ("10", 0, "10"),
        ("1200", -2, "1200"),
        ("1250", -2, ""),
        ("1.50", 1, "1.5"),
        ("1.55", 1, ""),
    ] {
        let got = dec(given).round_exact(&int(scale)).unwrap();
        assert_eq!(text(got), want, "round_exact({given}, {scale})");
    }
    for (given, scale, want) in [("6.25", 3, "2.500"), ("2", 4, ""), ("0", 2, "0.00")] {
        let got = dec(given).sqrt_exact(&int(scale)).unwrap();
        assert_eq!(text(got), want, "sqrt_exact({given}, {scale})");
    }
}

#[test]
fn divide_at_a_scale() {
    for (a, b, scale, mode, want) in [
        ("10", "3", 2, HalfEven, "3.33"),
        ("10", "3", 4, HalfEven, "3.3333"),
        ("2", "3", 2, HalfUp, "0.67"),
        ("1", "3", 0, HalfUp, "0"),
        ("1", "3", 0, Up, "1"),
        ("10.00", "4", 2, HalfEven, "2.50"),
        ("-10", "3", 2, HalfEven, "-3.33"),
        ("100", "8", 2, HalfEven, "12.50"),
        ("22", "7", 6, HalfEven, "3.142857"),
        ("-1", "3", 0, HalfUp, "0"),
        ("-1", "3", 0, Up, "-1"),
        ("-2", "3", 0, HalfUp, "-1"),
        ("1", "8", 1, HalfEven, "0.1"),
        ("2500", "2", -2, HalfUp, "1300"),
    ] {
        let got = dec(a).divide(&dec(b), &int(scale), mode).unwrap();
        assert_eq!(got.to_string(), want, "divide({a}, {b}, {scale}, {mode})");
        assert_eq!(i64::from(got.scale()), scale);
    }
}

#[test]
fn normalize() {
    for (given, want, scale) in [
        ("1.50", "1.5", 1),
        ("1.500", "1.5", 1),
        ("100", "100", 0),
        ("100.00", "100", 0),
        ("0", "0", 0),
        ("0.00", "0", 0),
        ("-0.00", "0", 0),
        ("0.0500", "0.05", 2),
        ("5", "5", 0),
        ("-2.50", "-2.5", 1),
        ("10.10", "10.1", 1),
    ] {
        let got = dec(given).normalize();
        assert_eq!(got.to_string(), want, "{given}");
        assert_eq!(got.scale(), scale, "{given}");
    }
}

#[test]
fn compare_reads_the_value() {
    for (a, b, want) in [
        ("1.50", "1.5", Ordering::Equal),
        ("1.5", "1.50", Ordering::Equal),
        ("1.5", "1.6", Ordering::Less),
        ("1.6", "1.5", Ordering::Greater),
        ("-1.5", "1.5", Ordering::Less),
        ("0", "0.00", Ordering::Equal),
        ("100", "100.00", Ordering::Equal),
        ("0.1", "0.10", Ordering::Equal),
        ("-2", "-3", Ordering::Greater),
        (
            "1000000000000000000000",
            "999999999999999999999",
            Ordering::Greater,
        ),
        ("1", "2", Ordering::Less),
    ] {
        assert_eq!(dec(a).compare(&dec(b)), Ok(want), "{a} and {b}");
        assert_eq!(dec(a).equals(&dec(b)), Ok(want.is_eq()), "{a} and {b}");
    }
}

#[test]
fn sign_abs_negate_and_is_zero() {
    for (given, sign, abs, negated) in [
        ("1.50", 1, "1.50", "-1.50"),
        ("-1.50", -1, "1.50", "1.50"),
        ("0", 0, "0", "0"),
        ("0.00", 0, "0.00", "0.00"),
        ("-0.001", -1, "0.001", "0.001"),
    ] {
        let d = dec(given);
        assert_eq!(d.sign(), sign, "{given}");
        assert_eq!(d.abs().to_string(), abs, "{given}");
        assert_eq!(d.negate().to_string(), negated, "{given}");
        assert_eq!(d.is_zero(), sign == 0, "{given}");
    }
}

#[test]
fn quo_keeps_thirty_four_digits() {
    let zeros = |n: usize| "0".repeat(n);
    let threes = |n: usize| "3".repeat(n);
    for (a, b, want) in [
        ("10", "3", format!("3.{}", threes(33))),
        ("10.00", "4", "2.5".into()),
        ("1", "4", "0.25".into()),
        ("6", "3", "2".into()),
        ("6.00", "3", "2".into()),
        ("0.00", "5", "0".into()),
        ("-10", "3", format!("-3.{}", threes(33))),
        ("2", "-3", format!("-0.{}7", "6".repeat(33))),
        ("-1", "-8", "0.125".into()),
        ("1", "7", "0.1428571428571428571428571428571429".into()),
        ("9.99", "0.001", "9990".into()),
        (&format!("1{}", zeros(40)), "3", threes(40)),
        (
            "1",
            &format!("3{}", zeros(39)),
            format!("0.{}{}", zeros(39), threes(34)),
        ),
    ] {
        assert_eq!(dec(a).quo(&dec(b)).unwrap().to_string(), want, "{a} / {b}");
    }
    let fault = dec("1").quo(&dec("0")).unwrap_err();
    assert_eq!(fault.message(), "division by zero");
}

#[test]
fn a_fault_names_its_function() {
    const HUGE: i64 = (1 << 32) + 2;
    const RANGE: &str = "is past a Decimal's, which is -2147483648 to 2147483647";
    let two70 = Int::ONE.shl(&int(70)).unwrap();
    let (min, max) = (int(i32::MIN.into()), int(i32::MAX.into()));
    let decimal = |r: Result<Decimal, Fault>| r.map(Some);
    for (got, want) in [
        (
            decimal(dec("1").divide(&dec("0"), &int(2), HalfEven)),
            "Decimal.divide: decimal: division by zero".to_string(),
        ),
        (
            decimal(dec("1").divide(&dec("0.00"), &int(2), HalfEven)),
            "Decimal.divide: decimal: division by zero".to_string(),
        ),
        (
            dec("-4").sqrt_exact(&int(2)),
            "Decimal.sqrt_exact: negative number -4".to_string(),
        ),
        (
            decimal(dec("1.5").round(&int(HUGE), HalfEven)),
            format!("Decimal.round: scale 4294967298 {RANGE}"),
        ),
        (
            decimal(dec("1.5").round(&int(-HUGE), HalfEven)),
            format!("Decimal.round: scale -4294967298 {RANGE}"),
        ),
        (
            decimal(dec("1").divide(&dec("3"), &int(HUGE), HalfEven)),
            format!("Decimal.divide: scale 4294967298 {RANGE}"),
        ),
        (
            decimal(dec("4").sqrt(&int(HUGE), HalfEven)),
            format!("Decimal.sqrt: scale 4294967298 {RANGE}"),
        ),
        (
            Decimal::from_f64(1.5, &int(HUGE), HalfEven),
            format!("Float.to_decimal: scale 4294967298 {RANGE}"),
        ),
        (
            decimal(dec("1.5").round(&two70, HalfEven)),
            format!("Decimal.round: scale 1180591620717411303424 {RANGE}"),
        ),
        (
            decimal(at(4, i32::MIN).sqrt(&max, HalfEven)),
            "Decimal.sqrt: a root at scale 2147483647 of a number at scale -2147483648 needs 10^6442450942, past a Decimal's scale, which is -2147483648 to 2147483647".to_string(),
        ),
        (
            decimal(at(0, 1 << 30).mul(&at(0, 1 << 30))),
            format!("Decimal *: the product's scale, 1073741824 plus 1073741824, {RANGE}"),
        ),
        (
            decimal(at(1, i32::MIN).divide(&dec("1"), &max, HalfEven)),
            "Decimal.divide: decimal: a quotient at scale 2147483647 of a dividend at scale -2147483648 by a divisor at scale 0 needs 10^4294967295, past a Decimal's scale, which is -2147483648 to 2147483647".to_string(),
        ),
        (
            decimal(at(1, i32::MAX).round(&min, HalfEven)),
            "Decimal.round: decimal: rounding from scale 2147483647 to scale -2147483648 drops 4294967295 digits, past a Decimal's scale, which is -2147483648 to 2147483647".to_string(),
        ),
    ] {
        assert_eq!(got.unwrap_err().message(), want);
    }
    assert_eq!(
        dec("1.55").round(&int(1), HalfEven).unwrap().to_string(),
        "1.6"
    );
}
