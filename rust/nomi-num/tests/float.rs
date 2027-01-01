//! Conversions between Float and Int, and the layouts of a Float's text.

use nomi_num::{float, Int};

#[test]
fn to_int_truncates_toward_zero() {
    let max: f64 = i64::MAX as f64; // 2^63
    for (x, want) in [
        (3.7, "3"),
        (-3.7, "-3"),
        (42.0, "42"),
        (0.0, "0"),
        (-0.0, "0"),
        (0.9999, "0"),
        (-0.9999, "0"),
        (i64::MIN as f64, "-9223372036854775808"),
        ((i64::MIN as f64).next_down(), "-9223372036854777856"),
        (max, "9223372036854775808"),
        (max.next_down(), "9223372036854774784"),
        (f64::MAX, "179769313486231570814527423731704356798070567525844996598917476803157260780028538760589558632766878171540458953514382464234321326889464182768467546703537516986049910576551282076245490090389328944075868508455133942304583236903222948165808559332123348274797826204144723168738177180919299881250404026184124858368"),
    ] {
        assert_eq!(float::to_int(x).map(|n| n.to_string()).as_deref(), Some(want), "{x}");
    }
    for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(float::to_int(x), None, "{x}");
    }
}

#[test]
fn a_string_reads_as_an_int() {
    for (text, want) in [
        ("42", "42"),
        ("-7", "-7"),
        ("+7", "7"),
        ("  3  ", "3"),
        ("\t9\n", "9"),
        ("007", "7"),
        ("-9223372036854775808", "-9223372036854775808"),
        ("9223372036854775807", "9223372036854775807"),
        ("9223372036854775808", "9223372036854775808"),
        ("-9223372036854775809", "-9223372036854775809"),
        (
            "123456789012345678901234567890",
            "123456789012345678901234567890",
        ),
    ] {
        let got = Int::parse_trimmed(text).map(|n| n.to_string());
        assert_eq!(got.as_deref(), Some(want), "{text:?}");
    }
    for text in ["", "   ", "abc", "0x10", "0b11", "1_000", "1 2", "3.5"] {
        assert_eq!(Int::parse_trimmed(text), None, "{text:?}");
    }
}

#[test]
fn a_string_reads_as_a_float() {
    for (text, want) in [
        ("19.99", 19.99),
        ("42", 42.0),
        ("-0.5", -0.5),
        ("+2.5", 2.5),
        ("1e3", 1000.0),
        ("2.5E-2", 0.025),
        ("  3.5\n", 3.5),
        ("007.50", 7.5),
        ("0.1", 0.1),
        ("1e-400", 0.0),
        ("1.7976931348623157e308", f64::MAX),
        ("-0.0", -0.0),
    ] {
        let got = float::parse_float(text).map(f64::to_bits);
        assert_eq!(got, Some(want.to_bits()), "{text:?}");
    }
    for text in [
        "", "  ", "abc", "1e400", "-1e400", ".5", "5.", "1.2.3", "1e", "1e+", "0x1p4", "1_000.5",
        "Inf", "\u{221e}", "NaN", "1,5", "1 .5", "-", "\u{663}",
    ] {
        assert_eq!(float::parse_float(text), None, "{text:?}");
    }
}

#[test]
fn a_float_is_written_with_a_point_or_an_exponent() {
    for (x, want) in [
        (f64::NAN, "NaN"),
        (f64::INFINITY, "+Inf"),
        (f64::NEG_INFINITY, "-Inf"),
        (0.0, "0.0"),
        (-0.0, "-0.0"),
        (3.0, "3.0"),
        (-1234.5, "-1234.5"),
        (0.0001, "0.0001"),
        (0.00001, "1.0e-5"),
        (-0.0000125, "-1.25e-5"),
        (1e20, "100000000000000000000.0"),
        (1e21, "1.0e21"),
        (5e-324, "5.0e-324"),
        (f64::MAX, "1.7976931348623157e308"),
        // Two shortest texts are equally near, and the even one is taken.
        (-1191657247416228.0 - 0.25, "-1191657247416228.2"),
        (2f64.powi(-25), "2.9802322387695312e-8"),
        // The nearest 16 digits do not read back, so a farther text is.
        (
            f64::from_bits(0x3d30_0000_0000_0000),
            "5.684341886080802e-14",
        ),
    ] {
        assert_eq!(float::format_float(x), want);
    }
}
