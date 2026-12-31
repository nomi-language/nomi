//! Holds the crate to results the Go runtime wrote.
//!
//! `TestNumExport` (rt/numexport_test.go) writes one JSON object a line, with
//! an operation, its operands as text, and the result as text or the text of
//! the trap. `cases/numbers.txt` holds a sample of them. This test requires
//! every case of it to agree, or of the file NOMI_NUM_CASES names.

use std::collections::BTreeMap;

use nomi_num::{float, Decimal, Fault, Int, RoundingMode};

// This file reads its lines itself, since their strings have JSON's escapes.
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;

#[test]
fn every_exported_case_agrees() {
    let text = json::cases("NOMI_NUM_CASES", "numbers.txt");
    let mut counts = BTreeMap::new();
    let mut failures = Vec::new();
    let mut written = BTreeMap::new();
    for (number, line) in text.lines().enumerate() {
        let case = Case::read(line).unwrap_or_else(|| panic!("line {}: {line}", number + 1));
        let args: Vec<&str> = case.args.iter().map(String::as_str).collect();
        let got = answer(&case.op, &args).map_err(|fault| fault.message().to_string());
        let want = match case.trap {
            Some(trap) => Err(trap),
            None => Ok(case.want),
        };
        if got != want {
            let (want_text, trap) = match &got {
                Ok(text) => (text.as_str(), None),
                Err(trap) => ("", Some(trap)),
            };
            let quoted = |text: &str| json::in_json(&json::quote(text.as_bytes()));
            let call = line.split_once(r#"],"want":"#).expect("an answer").0;
            let trap = trap.map(|x| format!(r#","trap":{}"#, quoted(x)));
            let trap = trap.unwrap_or_default();
            let line = format!(r#"{call}],"want":{}{trap}}}"#, quoted(want_text));
            written.insert(number, line);
            let shown = |r: &Result<String, String>| -> String {
                format!("{r:?}").chars().take(300).collect()
            };
            failures.push(format!(
                "line {}: {} {}: got {}, want {}",
                number + 1,
                case.op,
                case.args.join(", ").chars().take(300).collect::<String>(),
                shown(&got),
                shown(&want)
            ));
        }
        *counts.entry(case.op).or_insert(0) += 1;
    }
    let total: usize = counts.values().sum();
    println!(
        "{} of {total} cases agree, over {} operations",
        total - failures.len(),
        counts.len()
    );
    for (op, count) in &counts {
        println!("  {op}: {count}");
    }
    assert!(total > 0, "the file holds no cases");
    if json::write("NOMI_NUM_CASES", "numbers.txt", &text, &written) {
        return;
    }
    assert!(
        failures.is_empty(),
        "{} of {total} cases differ:\n{}",
        failures.len(),
        failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// What the crate answers for one case, in the text the Go test writes.
fn answer(op: &str, args: &[&str]) -> Result<String, Fault> {
    let int = |i: usize| Int::parse(args[i]).expect("an Int operand");
    let dec = |i: usize| decimal(args[i]);
    let flt = |i: usize| f64::from_bits(u64::from_str_radix(args[i], 16).expect("a Float operand"));
    let mode = |i: usize| -> RoundingMode {
        let named = |m: &&RoundingMode| m.to_string() == args[i];
        *RoundingMode::ALL.iter().find(named).expect("a mode")
    };
    Ok(match op {
        "int_add" => int_text(&(&int(0) + &int(1))),
        "int_sub" => int_text(&(&int(0) - &int(1))),
        "int_mul" => int_text(&(&int(0) * &int(1))),
        "int_and" => int_text(&(&int(0) & &int(1))),
        "int_or" => int_text(&(&int(0) | &int(1))),
        "int_xor" => int_text(&(&int(0) ^ &int(1))),
        "int_quo" => int_text(&int(0).quo(&int(1))?),
        "int_rem" => int_text(&int(0).rem(&int(1))?),
        "int_compare" => (int(0).cmp(&int(1)) as i32).to_string(),
        "int_equal" => (int(0) == int(1)).to_string(),
        "int_gcd" => int_text(&int(0).gcd(&int(1))),
        "int_lcm" => int_text(&int(0).lcm(&int(1))),
        "int_ratio" => bits(float::int_ratio(&int(0), &int(1))?),
        "int_neg" => int_text(&-&int(0)),
        "int_not" => int_text(&!&int(0)),
        "int_abs" => int_text(&int(0).abs()),
        "int_sign" => int(0).sign().to_string(),
        "int_saturated" => int(0).saturated().to_string(),
        "int_wrap64" => (int(0).low64() as i64).to_string(),
        "int_text" => int(0).to_string(),
        "int_to_float" => bits(int(0).to_f64()),
        "int_sqrt" => int_text(&int(0).sqrt()?),
        "int_bit_count" => int(0).bit_count()?.to_string(),
        "int_bit_length" => int(0).bit_length().to_string(),
        "int_to_decimal" => decimal_text(&Decimal::from(int(0))),
        "int_shl" => int_text(&int(0).shl(&int(1))?),
        "int_shr" => int_text(&int(0).shr(&int(1))?),
        "int_pow" => int_text(&int(0).pow(&int(1))?),
        "int_to_digits" => {
            let digits = int(0).to_digits(&int(1))?;
            digits.iter().map(int_text).collect::<Vec<_>>().join(" ")
        }
        "int_from_digits" => {
            let digits: Vec<Int> = (1..args.len()).map(int).collect();
            option(Int::from_digits(&digits, &int(0))?, int_text)
        }
        "int_parse" => option(Int::parse(args[0]), int_text),
        "string_to_int" => option(Int::parse_trimmed(args[0]), int_text),

        "int_wrapping_add" => int(0).wrapping_add(&int(1)).to_string(),
        "int_wrapping_sub" => int(0).wrapping_sub(&int(1)).to_string(),
        "int_wrapping_mul" => int(0).wrapping_mul(&int(1)).to_string(),
        "int_wrapping_add_32" => int(0).wrapping_add_32(&int(1)).to_string(),
        "int_wrapping_sub_32" => int(0).wrapping_sub_32(&int(1)).to_string(),
        "int_wrapping_mul_32" => int(0).wrapping_mul_32(&int(1)).to_string(),
        "int_rotate_left_32" => int(0).rotate_left_32(&int(1)).to_string(),
        "int_rotate_left_64" => int(0).rotate_left_64(&int(1)).to_string(),
        "int_leading_zeros_32" => int(0).leading_zeros_32().to_string(),
        "int_leading_zeros_64" => int(0).leading_zeros_64().to_string(),
        "int_trailing_zeros_32" => int(0).trailing_zeros_32().to_string(),
        "int_trailing_zeros_64" => int(0).trailing_zeros_64().to_string(),
        "int_swap_bytes_16" => int(0).swap_bytes_16().to_string(),
        "int_swap_bytes_32" => int(0).swap_bytes_32().to_string(),
        "int_swap_bytes_64" => int(0).swap_bytes_64().to_string(),
        "int_wrap_signed" => int_text(&int(0).wrap_signed(&int(1))?),

        "decimal_text" => dec(0).to_string(),
        "decimal_inspect" => dec(0).inspect(),
        "decimal_normalize" => decimal_text(&dec(0).normalize()),
        "decimal_negate" => decimal_text(&dec(0).negate()),
        "decimal_abs" => decimal_text(&dec(0).abs()),
        "decimal_sign" => dec(0).sign().to_string(),
        "decimal_is_zero" => dec(0).is_zero().to_string(),
        "decimal_to_int" => int_text(&dec(0).to_int()?),
        "decimal_to_float" => bits(dec(0).to_f64()),
        "decimal_add" => decimal_text(&dec(0).add(&dec(1))?),
        "decimal_sub" => decimal_text(&dec(0).sub(&dec(1))?),
        "decimal_mul" => decimal_text(&dec(0).mul(&dec(1))?),
        "decimal_quo" => decimal_text(&dec(0).quo(&dec(1))?),
        "decimal_rem" => decimal_text(&dec(0).rem(&dec(1))?),
        // Go answers Ordering's tag: 1 for Less, 2 for Equal, 3 for Greater.
        "decimal_compare" => (dec(0).compare(&dec(1))? as i32 + 2).to_string(),
        "decimal_equal" => dec(0).equals(&dec(1))?.to_string(),
        "decimal_divide_exact" => option(dec(0).divide_exact(&dec(1))?, decimal_text),
        "decimal_round" => decimal_text(&dec(0).round(&int(1), mode(2))?),
        "decimal_round_exact" => option(dec(0).round_exact(&int(1))?, decimal_text),
        "decimal_divide" => decimal_text(&dec(0).divide(&dec(1), &int(2), mode(3))?),
        "decimal_sqrt" => decimal_text(&dec(0).sqrt(&int(1), mode(2))?),
        "decimal_sqrt_exact" => option(dec(0).sqrt_exact(&int(1))?, decimal_text),
        "decimal_pow" => decimal_text(&dec(0).pow(&int(1))?),
        "string_to_decimal" => option(Decimal::parse(args[0]), decimal_text),
        "decimal_parse_lexeme" => option(Decimal::parse_lexeme(args[0]), decimal_text),

        "float_to_decimal" => option(Decimal::from_f64(flt(0), &int(1), mode(2))?, decimal_text),
        "float_text" => float::format_float(flt(0)),
        "float_to_int" => option(float::to_int(flt(0)), int_text),
        "float_hash" => format!("{:016x}", float::hash_bits(flt(0))),
        "float_to_bits_32" => float::to_bits_32(flt(0)).to_string(),
        "float_negate" => bits(-flt(0)),
        "float_remainder" => bits(float::rem(flt(0), flt(1))),
        "float_equal" => float::eq(flt(0), flt(1)).to_string(),
        "float_round" => bits(float::round(flt(0), &int(1), mode(2))?),
        "float_from_bits" => bits(float::from_bits(&int(0))),
        "float_from_bits_32" => bits(float::from_bits_32(&int(0))),
        "string_to_float" => option(float::parse_float(args[0]), |x| bits(*x)),
        _ => panic!("the file names an operation this test does not know: {op}"),
    })
}

/// An Int's text, with an L when it is held as a big integer.
fn int_text(n: &Int) -> String {
    let held = if n.as_big().is_some() { "L" } else { "" };
    format!("{n}{held}")
}

fn decimal(text: &str) -> Decimal {
    let (mantissa, scale) = text.split_once('@').expect("a Decimal operand");
    Decimal::new(
        Int::parse(mantissa).expect("a mantissa"),
        scale.parse().expect("a scale"),
    )
}

fn decimal_text(d: &Decimal) -> String {
    format!("{}@{}", d.mantissa(), d.scale())
}

fn bits(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}

fn option<T>(value: Option<T>, text: impl Fn(&T) -> String) -> String {
    value.map_or_else(|| "none".into(), |v| text(&v))
}

/// One line of the file.
struct Case {
    op: String,
    args: Vec<String>,
    want: String,
    trap: Option<String>,
}

impl Case {
    /// Reads the object the Go test writes: string fields and one array of
    /// strings, without spaces.
    fn read(line: &str) -> Option<Case> {
        let mut rest = line.strip_prefix('{')?;
        let (mut op, mut args, mut want, mut trap) = (None, None, None, None);
        loop {
            let (name, after) = string(rest)?;
            rest = after.strip_prefix(':')?;
            if name == "args" {
                let mut items = Vec::new();
                rest = rest.strip_prefix('[')?;
                while !rest.starts_with(']') {
                    let (item, after) = string(rest.strip_prefix(',').unwrap_or(rest))?;
                    items.push(item);
                    rest = after;
                }
                args = Some(items);
                rest = &rest[1..];
            } else {
                let (value, after) = string(rest)?;
                rest = after;
                match name.as_str() {
                    "op" => op = Some(value),
                    "want" => want = Some(value),
                    "trap" => trap = Some(value),
                    _ => return None,
                }
            }
            if rest == "}" {
                break;
            }
            rest = rest.strip_prefix(',')?;
        }
        Some(Case {
            op: op?,
            args: args?,
            want: want?,
            trap,
        })
    }
}

/// The JSON string that opens `text`, and what follows it.
fn string(text: &str) -> Option<(String, &str)> {
    let body = text.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = body.char_indices();
    loop {
        match chars.next()? {
            (at, '"') => return Some((out, &body[at + 1..])),
            (_, '\\') => out.push(match chars.next()?.1 {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'u' => {
                    let hex: String = chars.by_ref().take(4).map(|(_, c)| c).collect();
                    char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?
                }
                plain => plain,
            }),
            (_, c) => out.push(c),
        }
    }
}
