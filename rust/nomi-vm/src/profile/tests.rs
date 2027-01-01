//! Never checks how long something took: only what the time is charged to.

use std::sync::Mutex;

use nomi_image::Temp;

use super::*;
use crate::concurrency::tests::{say, sleep};
use crate::run::{run_on, Outcome};
use crate::schedule::Clock;
use crate::testing::{utf8, Build};
use crate::world::Host;
use crate::Standard;

/// Has a program profiled as `how` says, and answers what it wrote to standard
/// output and to standard error.
fn profiled(b: Build, how: &str) -> (Outcome, String, String) {
    let program = Arc::try_unwrap(b.program())
        .ok()
        .unwrap()
        .profiled(how, |x| x);
    let printed = Arc::new(Mutex::new([Vec::new(), Vec::new()]));
    let to = printed.clone();
    let host = Host {
        output: Some(Box::new(move |on, octets| {
            let at = usize::from(matches!(on, Standard::Error));
            locked(&to)[at].extend_from_slice(octets);
        })),
        ..Host::default()
    };
    let ran = run_on(&Arc::new(program), u64::MAX, Clock::Real, host);
    let [out, error] = std::mem::take(&mut *locked(&printed)).map(utf8);
    (ran.outcome, out, error)
}

/// `main` calls `naps`, which sleeps and then counts down in `hot`.
fn program() -> Build {
    let mut b = Build::new();
    let [main, naps, hot] = ["main", "naps", "hot"].map(|n| b.symbol(n));
    b.func(hot, 1, false, |f| {
        let zero = f.int(0);
        let done = f.equal(nomi_image::ValShape::Int, Temp(1), zero);
        let more = f.branch(done);
        f.unit();
        f.otherwise(more);
        let one = f.int(1);
        let less = f.arith(nomi_image::ArithOp::Sub, Temp(1), one);
        f.tail(hot, &[less]);
    });
    b.func(naps, 0, false, |f| {
        sleep(f, 100);
        let count = f.int(5_000_000);
        f.call(hot, &[count]);
        f.unit();
    });
    b.func(main, 0, false, |f| {
        say(f, "ready");
        f.call(naps, &[]);
        f.unit();
    });
    b
}

/// The columns of each row of the table of functions, by its function.
fn rows(table: &str) -> HashMap<String, Vec<String>> {
    let functions = table.split("\n\n").nth(1).unwrap_or_default();
    let rows = functions.lines().skip(1).map(|row| {
        let columns: Vec<_> = row.split_whitespace().map(str::to_owned).collect();
        (columns[4].clone(), columns)
    });
    rows.collect()
}

#[test]
fn time_is_charged_to_the_calls_in_progress() {
    let (outcome, out, error) = profiled(program(), "1");
    assert_eq!((outcome, &*out), (Outcome::Exited(0), "ready\n"));
    let table = error.strip_prefix('\n').unwrap();
    assert!(table.starts_with("nomi profile: "), "{table}");
    let rows = rows(table);
    let share = |name: &str, column: usize| -> f64 {
        let row = rows.get(name).unwrap_or_else(|| panic!("{name}: {table}"));
        row[column].trim_end_matches('%').parse().unwrap()
    };
    assert_eq!(rows["timer.sleep"][5], "(host)");
    // Its callers have the time of a wait too, and none of their own.
    // How much of the whole it is depends on how fast the machine counts.
    let slept = share("timer.sleep", 1);
    assert!(slept > 0.0 && slept <= share("naps", 3), "{table}");
    assert!(share("naps", 3) <= share("main", 3), "{table}");
    assert!(share("naps", 1) < slept, "{table}");
    assert!(share("hot", 1) > 0.0, "{table}");
    assert!(table.contains("\n    self          line\n"), "{table}");
}

#[test]
fn a_program_is_profiled_only_when_that_is_asked() {
    for how in ["", "0"] {
        let (outcome, out, error) = profiled(program(), how);
        let printed = (&*out, &*error);
        assert_eq!((outcome, printed), (Outcome::Exited(0), ("ready\n", "")));
    }
}

#[test]
fn a_file_is_written_for_pprof() {
    let name = format!("nomi-profile-{}.pb.gz", std::process::id());
    let path = std::env::temp_dir().join(name);
    let (_, _, error) = profiled(program(), &path.to_string_lossy());
    let said = format!("\nwrote {} in pprof's format", path.display());
    assert!(error.contains(&said), "{error}");
    let written = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let format = nomi_crypto::compress::Format::Gzip;
    let read = nomi_crypto::compress::decode(format, &written, 1 << 20, None).unwrap();
    let has = |text: &str| read.windows(text.len()).any(|x| x == text.as_bytes());
    for text in ["wall", "nanoseconds", "naps", "hot", "timer.sleep"] {
        assert!(has(text), "{text}");
    }

    let missing = path.join("below");
    let (_, _, error) = profiled(program(), &missing.to_string_lossy());
    let said = format!(
        "nomi: the profile was not written: open {}: ",
        missing.display()
    );
    assert!(error.contains(&said), "{error}");
}

/// No loop is always looked at in the same place.
#[test]
fn a_look_comes_after_1_to_16_steps() {
    let profile = Profile::asked("1", |x| x).unwrap();
    let strides: std::collections::HashSet<_> = (0..256).map(|_| profile.stride()).collect();
    assert_eq!(strides.len(), 16);
    assert!(strides.iter().all(|x| (1..=16).contains(x)));
}
