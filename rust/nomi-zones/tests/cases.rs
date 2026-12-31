//! Holds the zones' names and clocks to what Go's `time` package answers.
//!
//! `TestZoneExport` (internal/stdlibadapters/zoneexport_test.go) writes one
//! JSON object a line: `time.names` with every name of the database, and
//! `time.lookup` with a zone's abbreviation, offset and daylight saving flag
//! at a second, each value as `hostText` (hostexport_test.go beside it)
//! writes one. `cases/zones.txt` holds a sample of them. This test requires
//! every case of it to agree, or of the file NOMI_ZONE_CASES names.
//!
//! The host functions over the zones are held to Go's by the cases of
//! `nomi-host`.

use nomi_zones::{names, Zone};

#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;

#[test]
fn every_exported_case_agrees() {
    let file = json::cases("NOMI_ZONE_CASES", "zones.txt");
    let (mut total, mut failures) = (0, 0);
    let mut written = std::collections::BTreeMap::new();
    for line in file.lines() {
        total += 1;
        let shown = || format!("line {total}: {line:.600}");
        let committed = line;
        let line = json::in_hexadecimal(line);
        let (name, args, want) = read(&line).unwrap_or_else(|| panic!("unread {}", shown()));
        let got = answer(name, &args).unwrap_or_else(|| panic!("no such call, {}", shown()));
        if got != want {
            failures += 1;
            let answer = format!("\"{}\"", json::in_quotes(&got));
            written.insert(total - 1, json::with(committed, "want", &answer));
            if failures <= 40 {
                println!("{}\n  got {got:.600}", shown());
            }
        }
    }
    println!("{} of {total} cases agree", total - failures);
    assert!(total > 0, "the file holds no cases");
    if json::write("NOMI_ZONE_CASES", "zones.txt", &file, &written) {
        return;
    }
    assert_eq!(failures, 0, "of {total} cases, this many differ");
}

/// A line's name, arguments and answer. No value in it holds a quote or an
/// escape, since a text is in hexadecimal.
fn read(line: &str) -> Option<(&str, Vec<&str>, &str)> {
    let rest = line.strip_prefix(r#"{"name":""#)?.strip_suffix(r#""}"#)?;
    let (name, rest) = rest.split_once(r#"","args":["#)?;
    let (args, want) = rest.split_once(r#"],"want":""#)?;
    let args = args.split(',').map(|arg| arg.trim_matches('"')).collect();
    Some((name, args, want))
}

/// What the crate answers a call, or `None` for a call it does not know.
fn answer(name: &str, args: &[&str]) -> Option<String> {
    match (name, args) {
        ("time.names", _) => {
            let names: Vec<String> = names().map(text).collect();
            Some(format!("[{}]", names.join(",")))
        }
        ("time.lookup", [zone, second]) => {
            let local = Zone::load(&string(zone)?)?.at(second.strip_prefix('i')?.parse().ok()?);
            let name = text(local.abbreviation);
            Some(format!("[{name},i{},t{}]", local.offset, local.dst))
        }
        _ => None,
    }
}

fn text(value: &str) -> String {
    let digits: String = value.bytes().map(|b| format!("{b:02x}")).collect();
    format!("s{digits}")
}

fn string(word: &str) -> Option<String> {
    let digits = word.strip_prefix('s')?;
    let octet = |at| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    let octets: Option<Vec<u8>> = (0..digits.len()).step_by(2).map(octet).collect();
    String::from_utf8(octets?).ok()
}
