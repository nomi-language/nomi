//! Holds the `x509` module to what Go answers of the same certificates.
//!
//! `certificates/generate.go` writes `certificates/cases.txt`, and says how a
//! case is written. NOMI_CERTIFICATE_CASES names another file of them to read
//! instead.

use std::collections::BTreeMap;
use std::sync::Arc;

use nomi_crypto::x509::{verify, Certificate, Check, KeyPair, Pool, Refusal, Usage};
use nomi_zones::civil::Offset;

fn bytes(hex: &str) -> Vec<u8> {
    let digits = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).unwrap();
    (0..hex.len()).step_by(2).map(digits).collect()
}

fn unescaped(field: &str) -> String {
    let mut chars = field.chars();
    let next = || match chars.next()? {
        '\\' => chars.next().map(|c| match c {
            't' => '\t',
            'n' => '\n',
            'r' => '\r',
            other => other,
        }),
        c => Some(c),
    };
    std::iter::from_fn(next).collect()
}

fn certificate(hex: &str) -> Arc<Certificate> {
    Arc::new(Certificate::parse(&bytes(hex)).unwrap())
}

fn pool(list: &str) -> Pool {
    let mut pool = Pool::default();
    for one in list.split(',').filter(|one| !one.is_empty()) {
        pool.add(certificate(one));
    }
    pool
}

fn said(refusal: Refusal) -> String {
    match refusal {
        Refusal::Invalid { text, .. } => text,
        Refusal::Unsupported(what) => format!("unsupported: {what}"),
    }
}

/// What this answers of a case, as `generate.go` writes it.
fn answer(fields: &[&str]) -> Vec<String> {
    match fields {
        ["parse", der] => match Certificate::parse(&bytes(der)) {
            Ok(read) => vec!["read".into(), read.info().join("|")],
            Err(refusal) => vec!["refused".into(), refusal],
        },
        ["host", der, host] => vec![certificate(der).verify_host(host).err().unwrap_or_default()],
        ["verify", leaf, roots, others, host, usage, seconds, offset] => {
            let seconds: i64 = seconds.parse().unwrap();
            let check = Check {
                roots: &pool(roots),
                intermediates: &pool(others),
                host,
                usage: match *usage {
                    "client" => Usage::Client,
                    _ => Usage::Server,
                },
                now: Offset {
                    instant: (seconds * 1_000_000_000).into(),
                    seconds: offset.parse().unwrap(),
                },
            };
            vec![match verify(&certificate(leaf), &check) {
                Err(refusal) => said(refusal),
                Ok(chains) => {
                    let serials = |chain: &Vec<Arc<Certificate>>| {
                        let serials: Vec<_> =
                            chain.iter().map(|one| one.info().remove(2)).collect();
                        serials.join("-")
                    };
                    let chains: Vec<_> = chains.iter().map(serials).collect();
                    format!("chains {}", chains.join(" "))
                }
            }]
        }
        ["pair", certificates, key] => {
            let pair = KeyPair::from_pem(certificates.as_bytes(), key.as_bytes());
            vec![pair.err().map(said).unwrap_or_default()]
        }
        _ => panic!("no such case: {fields:?}"),
    }
}

#[test]
fn answers_what_go_does() {
    let text = match std::env::var("NOMI_CERTIFICATE_CASES") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => include_str!("certificates/cases.txt").to_owned(),
    };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong = 0;
    for line in text.lines() {
        let fields: Vec<String> = line.split('\t').map(unescaped).collect();
        let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
        let answers = if fields[0] == "parse" { 2 } else { 1 };
        let (asked, want) = fields.split_at(fields.len() - answers);
        let got = answer(asked);
        *counts.entry(asked[0].to_owned()).or_default() += 1;
        if got != want {
            wrong += 1;
            if wrong <= 20 {
                eprintln!("{line}\n  got {got:?}\n want {want:?}");
            }
        }
    }
    println!("{counts:?}, {wrong} wrong");
    assert!(["parse", "host", "verify", "pair"]
        .iter()
        .all(|kind| counts[*kind] > 10));
    assert_eq!(wrong, 0);
}
