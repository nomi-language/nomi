//! A `Duration`'s text (rt/opaque.go).

use nomi_num::Int;

/// The nanoseconds of an hour.
const HOUR: i64 = 3_600_000_000_000;

/// The units under an hour, in nanoseconds.
const UNITS: [(u64, &str); 5] = [
    (60_000_000_000, "m"),
    (1_000_000_000, "s"),
    (1_000_000, "ms"),
    (1_000, "µs"),
    (1, "ns"),
];

/// `nanos` as each unit it has any of, the largest first: `1h30m`, `-1s500ms`
/// and `0s`. The hours have no bound.
pub(crate) fn render(nanos: &Int) -> String {
    if nanos.is_zero() {
        return "0s".into();
    }
    let hour = Int::from(HOUR);
    let Ok((hours, rest)) = nanos.abs().quo_rem(&hour) else {
        return String::new(); // an hour is not zero
    };
    let mut out = String::from(if nanos.is_negative() { "-" } else { "" });
    if !hours.is_zero() {
        out.push_str(&format!("{hours}h"));
    }
    let mut rest = rest.low64();
    for (unit, name) in UNITS {
        if rest >= unit {
            out.push_str(&format!("{}{name}", rest / unit));
            rest %= unit;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_unit_there_is_any_of() {
        for (nanos, want) in [
            (0, "0s"),
            (5_000_000_000, "5s"),
            (-1_500_000_000, "-1s500ms"),
            (3_661_001_001_001, "1h1m1s1ms1µs1ns"),
            (i64::MIN, "-2562047h47m16s854ms775µs808ns"),
        ] {
            assert_eq!(render(&nanos.into()), want);
        }
        let two_to_100 = (1..=100).fold(Int::ONE, |n, _| &n + &n);
        assert_eq!(
            render(&two_to_100),
            "352125166730063722h38m16s703ms205µs376ns"
        );
    }
}
