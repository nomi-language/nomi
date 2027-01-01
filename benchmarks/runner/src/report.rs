//! The text of RESULTS.md.

use std::io;
use std::time::Duration;

use crate::suite::{Benchmark, Suite};

/// The median times of a benchmark. One with no Go baseline has a zero there.
#[derive(Clone, Copy, Default)]
pub struct Times {
    pub run: Duration,
    pub built: Duration,
    pub go: Duration,
}

pub struct Measured {
    pub bench: &'static Benchmark,
    pub times: io::Result<Times>,
}

/// What was timed, how and on what.
pub struct Conditions {
    pub runs: i64,
    pub warmup: i64,
    pub commit: String,
    /// What `nomi version` prints, when it can.
    pub nomi: Option<String>,
    pub machine: String,
    pub go: String,
    /// The one-minute load average when the run started and ended, so a reader
    /// can tell a run on a busy machine. It is empty where it cannot be read.
    pub load: [String; 2],
    pub date: String,
}

pub fn report(of: &Conditions, all: &[Measured]) -> String {
    let mut out = format!(
        "# Benchmark results\n\n\
         Written by `benchmarks/run`; do not edit by hand. Each time is the median wall time of \
         {} runs after {} warm-up run(s), in seconds. \
         `nomi run` includes loading the program, from the artifact cache after the warm-up; \
         the built executable is the program `nomi build` wrote. \
         Go is the Benchmarks Game's Go program at the same size, run with `GOMAXPROCS=1` \
         (the Nomi programs run on one task). \
         The ratios are Nomi's time over Go's. \
         Sizes are fixed so a Nomi run takes seconds; they are far below the Benchmarks Game's \
         published sizes, so the Go times include more of Go's process start than at full size. \
         How each program is written, and where the time goes, are in benchmarks/README.md and \
         benchmarks/FINDINGS.md.\n\n\
         - Commit: `{}`\n",
        of.runs, of.warmup, of.commit
    );
    if let Some(nomi) = &of.nomi {
        out += &format!("- nomi: `{nomi}`\n");
    }
    out += &format!("- Machine: {}\n- Go: `{}`\n", of.machine, of.go);
    let [before, after] = &of.load;
    if !before.is_empty() {
        out += &format!("- Load average (1 min): {before} at the start, {after} at the end\n");
    }
    out += &format!("- Date: {}\n\n", of.date);
    for suite in Suite::ALL {
        let rows: Vec<_> = all.iter().filter(|x| x.bench.suite == suite).collect();
        if rows.is_empty() {
            continue;
        }
        out += &format!("## {}\n\n", suite.title());
        out += match suite {
            Suite::Game => {
                "| Benchmark | Size | `nomi run` | Built | Go | Run / Go | Built / Go |\n\
                 |---|---|---:|---:|---:|---:|---:|\n"
            }
            Suite::Awfy => {
                "| Benchmark | Iterations, inner | `nomi run` | Built |\n|---|---|---:|---:|\n"
            }
        };
        rows.iter().for_each(|x| out += &row(x));
        out += "\n";
    }
    out
}

fn row(of: &Measured) -> String {
    let mut out = format!("| {} | {} |", of.bench.name, of.bench.timed);
    let cells = match (&of.times, of.bench.suite) {
        (Err(why), _) => {
            let why = why.to_string();
            vec![format!("failed: {}", why.split('\n').next().unwrap_or(""))]
        }
        (Ok(Times { run, built, go }), Suite::Game) => vec![
            secs(*run),
            secs(*built),
            secs(*go),
            ratio(*run, *go),
            ratio(*built, *go),
        ],
        (Ok(Times { run, built, .. }), Suite::Awfy) => vec![secs(*run), secs(*built)],
    };
    cells.iter().for_each(|x| out += &format!(" {x} |"));
    out + "\n"
}

pub fn median(mut times: Vec<Duration>) -> Duration {
    times.sort_unstable();
    let half = times.len() / 2;
    match times.len() {
        0 => Duration::ZERO,
        n if n % 2 == 1 => times[half],
        _ => (times[half - 1] + times[half]) / 2,
    }
}

pub fn secs(time: Duration) -> String {
    format!("{:.3}", time.as_secs_f64())
}

fn ratio(time: Duration, over: Duration) -> String {
    if over.is_zero() {
        return "-".to_string();
    }
    format!("{:.0}×", time.as_secs_f64() / over.as_secs_f64())
}

/// The day, as `2026-12-31`, that is this many days after 1970-01-01.
pub fn date(days: u64) -> String {
    let is_leap = |y: u64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let (mut year, mut left) = (1970, days);
    loop {
        let length = if is_leap(year) { 366 } else { 365 };
        if left < length {
            break;
        }
        left -= length;
        year += 1;
    }
    let february = if is_leap(year) { 29 } else { 28 };
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if left < length {
            break;
        }
        left -= length;
        month += 1;
    }
    format!("{year}-{month:02}-{:02}", left + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::suite::BENCHMARKS;

    fn ms(x: u64) -> Duration {
        Duration::from_millis(x)
    }

    #[test]
    fn the_median_is_the_middle_time_or_the_mean_of_the_two_there() {
        assert_eq!(median(vec![]), Duration::ZERO);
        assert_eq!(median(vec![ms(7)]), ms(7));
        assert_eq!(median(vec![ms(9), ms(1), ms(5)]), ms(5));
        assert_eq!(median(vec![ms(9), ms(1), ms(4), ms(6)]), ms(5));
        let [three, four] = [3, 4].map(Duration::from_nanos);
        assert_eq!(median(vec![four, three]), three);
    }

    #[test]
    fn a_time_has_three_decimals() {
        for (micros, text) in [
            (0, "0.000"),
            (499, "0.000"),
            (501, "0.001"),
            (12_345_678, "12.346"),
            (4_666_000, "4.666"),
        ] {
            assert_eq!(secs(Duration::from_micros(micros)), text);
        }
    }

    #[test]
    fn a_ratio_is_whole_and_a_half_goes_to_the_even_one() {
        for (time, over, text) in [
            (4666, 308, "15×"),
            (154, 1067, "0×"),
            (1, 2, "0×"),
            (3, 2, "2×"),
            (5, 2, "2×"),
            (100, 0, "-"),
            (0, 100, "0×"),
        ] {
            assert_eq!(ratio(ms(time), ms(over)), text, "{time} over {over}");
        }
    }

    #[test]
    fn a_day_has_its_date() {
        for (days, text) in [
            (0, "1970-01-01"),
            (58, "1970-02-28"),
            (59, "1970-03-01"),
            (789, "1972-02-29"),
            (11_016, "2000-02-29"),
            (11_322, "2000-12-31"),
            (20_818, "2026-12-31"),
            (20_819, "2027-01-01"),
        ] {
            assert_eq!(date(days), text);
        }
    }

    fn measured(name: &str, times: io::Result<Times>) -> Measured {
        let bench = BENCHMARKS.iter().find(|x| x.name == name).unwrap();
        Measured { bench, times }
    }

    fn conditions() -> Conditions {
        Conditions {
            runs: 5,
            warmup: 1,
            commit: "177f97890".to_string(),
            nomi: Some("nomi 177f97890 (darwin/arm64)".to_string()),
            machine: "darwin/arm64, Apple M2 Max, 12 CPUs".to_string(),
            go: "go version go1.27.0 darwin/arm64".to_string(),
            load: ["5.69", "4.34"].map(str::to_string),
            date: "2026-12-31".to_string(),
        }
    }

    #[test]
    fn a_report_has_a_table_for_each_suite() {
        let times = |run, built, go| {
            Ok(Times {
                run: ms(run),
                built: ms(built),
                go: ms(go),
            })
        };
        let failed = io::Error::other("nomi run: output differs\nfrom the baseline's");
        let text = report(
            &conditions(),
            &[
                measured("binary-trees", times(4666, 4617, 308)),
                measured("k-nucleotide", times(1350, 1261, 34)),
                measured("n-body", Err(failed)),
                measured("Bounce", times(1157, 1093, 0)),
            ],
        );
        let (head, tail) = text.split_once("- Commit").unwrap();
        assert!(head.contains(" the median wall time of 5 runs after 1 warm-up run(s), in"));
        assert_eq!(head.lines().count(), 4, "{head}");
        let expected = ": `177f97890`
- nomi: `nomi 177f97890 (darwin/arm64)`
- Machine: darwin/arm64, Apple M2 Max, 12 CPUs
- Go: `go version go1.27.0 darwin/arm64`
- Load average (1 min): 5.69 at the start, 4.34 at the end
- Date: 2026-12-31

## Benchmarks Game

| Benchmark | Size | `nomi run` | Built | Go | Run / Go | Built / Go |
|---|---|---:|---:|---:|---:|---:|
| binary-trees | 16 | 4.666 | 4.617 | 0.308 | 15× | 15× |
| k-nucleotide | fasta 25000 | 1.350 | 1.261 | 0.034 | 40× | 37× |
| n-body | 200000 | failed: nomi run: output differs |

## Are We Fast Yet

| Benchmark | Iterations, inner | `nomi run` | Built |
|---|---|---:|---:|
| Bounce | 1, 200 | 1.157 | 1.093 |

";
        assert_eq!(tail, expected);
    }

    #[test]
    fn a_report_leaves_out_what_it_does_not_know() {
        let of = Conditions {
            nomi: None,
            load: Default::default(),
            ..conditions()
        };
        let text = report(&of, &[]);
        assert!(
            !text.contains("- nomi") && !text.contains("- Load"),
            "{text}"
        );
        assert!(text.ends_with("- Date: 2026-12-31\n\n"), "{text}");
    }
}
