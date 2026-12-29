//! Runs every recorded program and test report, and holds the engine to the
//! ones it passes.
//!
//! `NOMI_IMAGES` names the tree `TestIRImage_Export` wrote. `passing.txt`
//! lists the records that pass, and `NOMI_PASSING_UPDATE=1` rewrites it.
//!
//! The records run by a virtual clock, one task at a time. With
//! `NOMI_RECORDS_CLOCK=real` they run by the machine's, with a worker for each
//! core. `NOMI_RECORDS_SHUFFLE=<seed>` has the next task picked at random.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use nomi_vm::{Clock, Outcome, Pace, Record};

/// More steps than any record takes.
const STEPS: u64 = 500_000_000;

enum Verdict {
    Pass,
    Unsupported(String),
    Wrong(String),
}

#[derive(Default)]
struct Counts {
    pass: usize,
    unsupported: usize,
    wrong: usize,
}

#[test]
fn records() {
    let Some(root) = std::env::var_os("NOMI_IMAGES").map(PathBuf::from) else {
        println!("skipped: NOMI_IMAGES names no tree of recorded images");
        return;
    };
    // The records come from a Go test binary, which fixes this seed.
    if std::env::var_os("NOMI_HASH_SEED").is_none() {
        std::env::set_var("NOMI_HASH_SEED", "nomi-test");
    }
    let records = records_under(&root);
    assert!(!records.is_empty(), "no record under {}", root.display());

    let pace = pace();
    println!("{pace:?}");
    let mut counts: BTreeMap<(&str, &str), Counts> = BTreeMap::new();
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    let mut passing = BTreeSet::new();
    let mut wrong = Vec::new();
    for record in &records {
        let counts = counts.entry((&record.kind, &record.population));
        let counts = counts.or_default();
        match judge(record, pace) {
            Verdict::Pass => {
                counts.pass += 1;
                passing.insert(record.id.clone());
            }
            Verdict::Unsupported(what) => {
                counts.unsupported += 1;
                *reasons.entry(what).or_default() += 1;
            }
            Verdict::Wrong(how) => {
                counts.wrong += 1;
                wrong.push(format!("{}: {how}", record.id));
            }
        }
    }

    for ((kind, population), c) in &counts {
        let (pass, unsupported) = (c.pass, c.unsupported);
        println!(
            "{kind} {population}: {pass} pass, {unsupported} unsupported, {} wrong",
            c.wrong
        );
    }
    let mut reasons: Vec<_> = reasons.into_iter().collect();
    reasons.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    println!("unsupported:");
    for (what, n) in &reasons {
        println!("{n:5} {what}");
    }
    for wrong in &wrong {
        println!("wrong: {wrong}");
    }
    assert!(wrong.is_empty(), "{} records are wrong", wrong.len());

    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("passing.txt");
    if std::env::var_os("NOMI_PASSING_UPDATE").is_some_and(|v| v == "1") {
        let lines: String = passing.iter().map(|id| format!("{id}\n")).collect();
        std::fs::write(&list, lines).unwrap();
        println!("wrote {} ids to {}", passing.len(), list.display());
        return;
    }
    let listed = std::fs::read_to_string(&list).unwrap();
    let listed: BTreeSet<String> = listed.lines().map(str::to_owned).collect();
    for id in passing.difference(&listed) {
        println!("passes and is not listed: {id}");
    }
    let lost: Vec<_> = listed.difference(&passing).collect();
    assert!(lost.is_empty(), "listed and not passing: {lost:#?}");
}

/// Every record under `root`, by id.
fn records_under(root: &Path) -> Vec<Record> {
    let mut records = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        if dir.join("manifest.json").exists() {
            records.push(Record::read(&dir).unwrap());
            continue;
        }
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            }
        }
    }
    records.sort_by(|a, b| a.id.cmp(&b.id));
    records
}

fn pace() -> Pace {
    let clock = match std::env::var("NOMI_RECORDS_CLOCK").as_deref() {
        Ok("real") => Clock::Real,
        Ok(other) => panic!("NOMI_RECORDS_CLOCK is {other}, which is not real"),
        Err(_) => Clock::Virtual,
    };
    let seed = std::env::var("NOMI_RECORDS_SHUFFLE").ok();
    Pace {
        shuffled: seed.map(|seed| seed.parse().unwrap()),
        ..clock.into()
    }
}

fn judge(record: &Record, pace: Pace) -> Verdict {
    let run = record.run(STEPS, pace).unwrap();
    let status = match run.outcome {
        Outcome::Exited(status) => status,
        Outcome::Unsupported(what) => return Verdict::Unsupported(what),
        Outcome::MachineError(what) => return Verdict::Wrong(format!("machine error: {what}")),
        Outcome::OverBudget => return Verdict::Wrong(format!("over {STEPS} steps")),
        Outcome::Stopped => return Verdict::Wrong("nothing stops it".to_owned()),
    };
    let expected = record.expected().unwrap();
    let transcript = run.output.transcript();
    if transcript != expected {
        return Verdict::Wrong(first_difference(&expected, &transcript));
    }
    if status != record.exit {
        return Verdict::Wrong(format!("exits {status}, want {}", record.exit));
    }
    Verdict::Pass
}

fn first_difference(want: &[u8], got: &[u8]) -> String {
    let [want, got] = [want, got].map(String::from_utf8_lossy);
    let mut got_lines = got.split('\n');
    for (i, want) in want.split('\n').enumerate() {
        match got_lines.next() {
            Some(got) if got == want => {}
            Some(got) => return format!("line {}: got {got:?}, want {want:?}", i + 1),
            None => return format!("line {}: nothing, want {want:?}", i + 1),
        }
    }
    format!("more than was wanted: {:?}", got_lines.next())
}
