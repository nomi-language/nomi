//! The cases of rt/bigint_test.go.

use std::cmp::Ordering;

use nomi_num::{BigInt, Int, MAX_SHIFT};

fn int(n: i64) -> Int {
    Int::from(n)
}

fn big(text: &str) -> Int {
    Int::parse(text).unwrap_or_else(|| panic!("{text:?} is not an Int"))
}

#[test]
fn every_operation_answers_in_canonical_form() {
    let two64 = big("18446744073709551616");
    let two63 = big("9223372036854775808");
    let (min, max) = (int(i64::MIN), int(i64::MAX));
    for (name, got, want) in [
        ("big - big", &(&two64 + &int(5)) - &two64, "5"),
        ("big + big", &two64 + &-&two64, "0"),
        ("big * 0", &two64 * &int(0), "0"),
        ("big * small", &two63 * &int(-1), "-9223372036854775808"),
        ("big / big", two64.quo(&two63).unwrap(), "2"),
        ("big % big", (&two64 + &int(7)).rem(&two64).unwrap(), "7"),
        ("small / big", int(5).quo(&two64).unwrap(), "0"),
        ("-big", -&two63, "-9223372036854775808"),
        ("-MIN", -&min, "9223372036854775808"),
        ("MAX + 1", &max + &int(1), "9223372036854775808"),
        ("MIN - 1", &min - &int(1), "-9223372036854775809"),
        (
            "MIN / -1",
            min.quo(&int(-1)).unwrap(),
            "9223372036854775808",
        ),
        ("MIN % -1", min.rem(&int(-1)).unwrap(), "0"),
        (
            "MAX * MAX",
            &max * &max,
            "85070591730234615847396907784232501249",
        ),
    ] {
        assert_eq!(got.to_string(), want, "{name}");
        assert_eq!(got.as_i64(), want.parse().ok(), "{name}");
        assert_eq!(
            got.as_big().is_none(),
            want.parse::<i64>().is_ok(),
            "{name}"
        );
    }
}

/// The quotient of two numbers of many digits that differ by a few is told
/// from their first digits, and from the rest where those do not settle it.
#[test]
fn a_division_with_a_short_quotient_is_exact() {
    for length in [64, 65, 100, 128, 129, 640, 20_000] {
        let one = BigInt::from(1);
        let power: BigInt = &one << length;
        for divisor in [power.clone(), &power + 1, &power * 2 - 1, &power * 7 / 5] {
            for q in [1, 2, 9, 10, 1 << 40, i64::MAX] {
                for near in [-1, 0, 1] {
                    let of: BigInt = &divisor * q + near;
                    for (a, b) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                        let (x, y) = (&of * a, &divisor * b);
                        let (quo, rem) = (&x / &y, &x % &y);
                        let (x, y) = (Int::from(x), Int::from(y));
                        assert_eq!(x.quo(&y).unwrap(), Int::from(quo));
                        assert_eq!(x.rem(&y).unwrap(), Int::from(rem));
                    }
                }
            }
        }
    }
}

#[test]
fn a_divisor_of_zero_is_refused() {
    for fault in [
        big("1000000000000000000000").quo(&int(0)).unwrap_err(),
        int(5).rem(&int(0)).unwrap_err(),
    ] {
        assert_eq!(fault.message(), "division by zero");
    }
}

#[test]
fn equal_values_are_equal_however_built() {
    let parsed = big("100000000000000000001");
    let computed = &(&int(100_000_000_000) * &int(1_000_000_000)) + &int(1);
    let from_big = Int::from(BigInt::from(10).pow(20) + 1);
    for v in [&computed, &from_big] {
        assert_eq!(&parsed, v);
        assert_eq!(parsed.cmp(v), Ordering::Equal);
        assert_eq!(parsed.as_big(), v.as_big());
    }
    assert_ne!(parsed, &parsed + &int(1));
    assert_eq!(&(&parsed + &int(5)) - &parsed, int(5));
    assert!(-&parsed < int(i64::MIN));
    assert!(parsed > int(i64::MAX));
}

#[test]
fn the_low_sixty_four_bits_are_twos_complement() {
    for (text, want) in [
        ("18446744073709551621", 5),
        ("9223372036854775808", i64::MIN),
        ("-9223372036854775809", i64::MAX),
        ("-18446744073709551617", -1),
        ("36893488147419103231", -1),
    ] {
        assert_eq!(big(text).low64() as i64, want, "{text}");
    }
    assert_eq!(int(i64::MAX).wrapping_mul(&int(2)), -2);
}

#[test]
fn the_bitwise_operations_read_twos_complement_at_any_size() {
    let two80 = big("1208925819614629174706176");
    assert_eq!(&int(-1) & &two80, two80);
    assert_eq!(&two80 | &int(5), big("1208925819614629174706181"));
    assert_eq!(&two80 ^ &two80, int(0));
    assert_eq!(!&two80, big("-1208925819614629174706177"));
    assert_eq!(!&int(i64::MAX), int(i64::MIN));
    assert_eq!(int(1).shl(&int(80)).unwrap(), two80);
    assert_eq!(int(-1).shl(&int(63)).unwrap(), int(i64::MIN));
    assert_eq!((-&two80).shr(&int(79)).unwrap(), int(-2));
    assert_eq!(int(-1).shr(&int(500)).unwrap(), int(-1));
    assert_eq!(int(7).shr(&two80).unwrap(), int(0));
}

#[test]
fn a_shift_refuses_only_an_unholdable_result() {
    assert_eq!(int(8).shl(&int(-1)).unwrap(), int(4));
    assert_eq!(int(1).shr(&int(-3)).unwrap(), int(8));
    assert_eq!(int(-1).shr(&int(MAX_SHIFT + 1)).unwrap(), int(-1));
    let want = format!(
        "shift count {} is too large: the result would have more than {MAX_SHIFT} bits",
        MAX_SHIFT + 1
    );
    let left = int(1).shl(&int(MAX_SHIFT + 1)).unwrap_err();
    assert_eq!(left.message(), want);
    let right = int(1).shr(&int(-(MAX_SHIFT + 1))).unwrap_err();
    assert_eq!(right.message(), want);
}

#[test]
fn bit_count_and_bit_length() {
    let two80 = big("1208925819614629174706176");
    assert_eq!(two80.bit_count().unwrap(), 1);
    assert_eq!(two80.bit_length(), 81);
    assert_eq!((-&two80).bit_length(), 80);
    assert_eq!(int(-8).bit_length(), 3);
}

#[test]
fn pow_refuses_a_power_too_large_to_hold() {
    assert_eq!(
        int(2).pow(&int(100)).unwrap(),
        big("1267650600228229401496703205376")
    );
    assert_eq!(int(-1).pow(&big("100000000000000000001")).unwrap(), int(-1));
    assert_eq!(
        int(2).pow(&int(1 << 62)).unwrap_err().message(),
        "Int.pow: exponent 4611686018427387904 is too large: the power would have more than 17179869184 bits"
    );
}

#[test]
fn parse_and_text_at_any_size() {
    for text in [
        "0",
        "-1",
        "9223372036854775807",
        "-9223372036854775808",
        "9223372036854775808",
        "-123456789012345678901234567890",
    ] {
        assert_eq!(big(text).to_string(), text);
    }
    for text in ["", "1.5", "0x10", "1_000", " 1", "--1"] {
        assert_eq!(Int::parse(text), None, "{text:?}");
    }
}

#[test]
fn saturated_clamps_past_i64() {
    assert_eq!(big("100000000000000000000").saturated(), i64::MAX);
    assert_eq!(big("-100000000000000000000").saturated(), i64::MIN);
}
