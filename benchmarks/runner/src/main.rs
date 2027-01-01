//! Runs Nomi's benchmark suite and writes benchmarks/RESULTS.md.
//!
//! `benchmarks/run` starts it. It builds `nomi` and its engine from this
//! checkout with cargo and the Go baselines in benchmarks/game/go with Go, then
//! for each benchmark:
//!
//!  1. checks the Nomi program's output at the benchmark's check size: a
//!     Benchmarks Game program against the published output file in
//!     benchmarks/game/expected, an Are We Fast Yet program by its own
//!     verification (it prints "verified" and exits 0);
//!  2. builds it with `nomi build`;
//!  3. times it at its fixed size under `nomi run` and as the built
//!     executable, and a Benchmarks Game program's Go baseline too. Each
//!     timing is the median wall time of -runs runs after -warmup runs. The
//!     first warm-up run's output is checked: a Benchmarks Game program's
//!     against its Go baseline's output at the same size.
//!
//! The Go baselines run with GOMAXPROCS=1, since every Nomi program here runs
//! on one task: the ratio compares the same work on one core. Several of the
//! Go programs spread their work over goroutines and would be faster with
//! every core.
//!
//! The programs that read a FASTA file (k-nucleotide, regex-redux,
//! reverse-complement) read one the Go fasta program writes at the input size
//! the benchmark names.
//!
//! Flags: -runs, -warmup, -only (a regexp over benchmark names), -out (the
//! results file; "-" prints it), -check (output checks only, no timing),
//! -nomi (a nomi binary to time in place of one built from this checkout). A
//! relative path is from the repository's root.
//!
//! It is a package of its own, and not one of the crates of `rust/`: nothing of
//! Nomi needs it.

mod call;
mod flags;
mod report;
mod suite;

use std::collections::BTreeMap;
use std::env::{self, consts};
use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use regex::Regex;

use call::{at, Call};
use flags::{Flags, Stop};
use report::{date, median, report, secs, Conditions, Measured, Times};
use suite::{Benchmark, Input, Suite, BENCHMARKS};

fn main() -> ExitCode {
    let args = env::args_os().skip(1);
    let args = args.map(|x| x.to_string_lossy().into_owned());
    let flags = match Flags::parse(args) {
        Ok(flags) => flags,
        Err(Stop::Help) => {
            eprint!("{}", flags::usage());
            return ExitCode::SUCCESS;
        }
        Err(Stop::Wrong(why)) => {
            eprint!("{why}\n{}", flags::usage());
            return ExitCode::from(2);
        }
    };
    match start(&flags) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("runner: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Runs the suite, and is whether every benchmark passed.
fn start(flags: &Flags) -> io::Result<bool> {
    let root = repo_root()?;
    let only = Regex::new(&flags.only).map_err(io::Error::other)?;
    let load_before = load_average();
    let mut runner = Runner::new(root, flags)?;

    let mut all = Vec::new();
    for bench in BENCHMARKS.iter().filter(|x| only.is_match(x.name)) {
        let times = runner.measure(bench, flags.check);
        let name = bench.name;
        match &times {
            Err(why) => eprintln!("{name:<20} FAILED: {why}"),
            Ok(_) if flags.check => eprintln!("{name:<20} ok"),
            Ok(Times { run, built, go }) => {
                let [run, built, go] = [run, built, go].map(|x| secs(*x));
                eprintln!("{name:<20} run {run}  built {built}  go {go}");
            }
        }
        all.push(Measured { bench, times });
    }

    if !flags.check {
        let of = runner.conditions([load_before, load_average()]);
        let text = report(&of, &all);
        if flags.out == "-" {
            io::stdout().write_all(text.as_bytes())?;
        } else {
            let path = runner.root.join(&flags.out);
            fs::write(&path, text).map_err(|why| at(&path, &why))?;
        }
    }
    Ok(all.iter().all(|x| x.times.is_ok()))
}

/// A directory that is gone when the run ends.
struct Work(PathBuf);

impl Work {
    fn new() -> io::Result<Work> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.unwrap_or_default().as_nanos();
        let dir = env::temp_dir().join(format!("nomi-bench-{}-{now}", process::id()));
        fs::create_dir(&dir).map_err(|why| at(&dir, &why))?;
        Ok(Work(dir))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Runner {
    root: PathBuf,
    work: Work,
    runs: i64,
    warmup: i64,
    nomi: PathBuf,
    go_version: String,
    /// The FASTA files that are written, by their sizes.
    fasta: BTreeMap<u32, PathBuf>,
}

impl Runner {
    /// Builds nomi from this checkout, unless -nomi names one, and the Go
    /// baselines.
    fn new(root: PathBuf, flags: &Flags) -> io::Result<Runner> {
        // It is asked for first, since to build nomi takes minutes. The module
        // can name another Go than the one on PATH, so it is asked for there.
        let baselines = root.join("benchmarks/game/go");
        let version = Call::new(&baselines, "go").args(["version"]).capture();
        let version = version.map_err(|why| match why.kind() {
            ErrorKind::NotFound => {
                io::Error::other("the baselines are Go programs, and `go` is not on PATH")
            }
            _ => why,
        })?;
        let nomi = if flags.nomi.is_empty() {
            eprintln!("building nomi and the Go baselines ...");
            let build = "build --release --manifest-path rust/Cargo.toml \
                         -p nomi-cli -p nomi-vm -p nomi-compile";
            Call::new(&root, "cargo").args(build.split(' ')).show()?;
            // The engine that it runs programs on is beside it.
            root.join("rust/target/release/nomi-rs")
        } else {
            let nomi = root.join(&flags.nomi);
            let shown = nomi.display();
            eprintln!("timing {shown}; building the Go baselines ...");
            nomi
        };
        let runner = Runner {
            root,
            work: Work::new()?,
            runs: flags.runs,
            // The first warm-up run is the output check.
            warmup: flags.warmup.max(1),
            nomi,
            go_version: text(&version),
            fasta: BTreeMap::new(),
        };
        let dir = runner.baseline("");
        fs::create_dir(&dir).map_err(|why| at(&dir, &why))?;
        let build: [OsString; 4] = ["build".into(), "-o".into(), dir.into(), "./...".into()];
        Call::new(&baselines, "go").args(build).show()?;
        Ok(runner)
    }

    /// The Go program of this name. Without one it is the directory of them
    /// all, with the separator at its end that `go build -o` knows one by.
    fn baseline(&self, name: &str) -> PathBuf {
        self.work.0.join("go").join(name)
    }

    /// A FASTA file of this size, which the Go baseline `fasta` writes the first
    /// time it is asked for.
    fn fasta(&mut self, size: u32) -> io::Result<PathBuf> {
        if let Some(path) = self.fasta.get(&size) {
            return Ok(path.clone());
        }
        let call = Call::new(&self.root, self.baseline("fasta"));
        let out = call.args([size.to_string()]).capture()?;
        let path = self.work.0.join(format!("fasta-{size}.txt"));
        fs::write(&path, out).map_err(|why| at(&path, &why))?;
        self.fasta.insert(size, path.clone());
        Ok(path)
    }

    /// The file that is the standard input of a program with this input.
    fn stdin(&mut self, input: Input) -> io::Result<Option<PathBuf>> {
        match input {
            Input::Args(_) => Ok(None),
            Input::Fasta(size) => self.fasta(size).map(Some),
        }
    }

    fn program(&self, bench: &Benchmark) -> PathBuf {
        let dir = self.root.join("benchmarks").join(bench.suite.dir());
        dir.join(format!("{}.nomi", bench.file))
    }

    fn nomi_run(&self, bench: &Benchmark, input: Input, stdin: Option<PathBuf>) -> Call {
        let run: [OsString; 2] = ["run".into(), self.program(bench).into()];
        let call = Call::new(&self.root, &self.nomi).args(run);
        call.args(input.args()).stdin(stdin)
    }

    fn measure(&mut self, bench: &Benchmark, check_only: bool) -> io::Result<Times> {
        self.check(bench)?;
        if check_only {
            return Ok(Times::default());
        }

        let name = format!("{}-{}{}", bench.suite.dir(), bench.file, consts::EXE_SUFFIX);
        let exe = self.work.0.join(name);
        let build: [OsString; 4] = [
            "build".into(),
            self.program(bench).into(),
            "-o".into(),
            exe.clone().into(),
        ];
        let build = Call::new(&self.root, &self.nomi).args(build).show();
        build.map_err(|why| within("nomi build", &why))?;

        let stdin = self.stdin(bench.timed)?;
        let (want, go) = match bench.suite {
            Suite::Game => {
                let args = match bench.timed {
                    Input::Args(args) => args,
                    Input::Fasta(_) => &["0"],
                };
                let call = Call::new(&self.root, self.baseline(bench.file)).args(args);
                let call = call.stdin(stdin.clone()).env("GOMAXPROCS", "1");
                self.time(&call).map_err(|why| within("go", &why))?
            }
            Suite::Awfy => Default::default(),
        };

        let timed = |what: &str, call: Call| {
            let timed = self.time(&call).and_then(|(out, time)| {
                verify(bench.suite, &out, &want)?;
                Ok(time)
            });
            timed.map_err(|why| within(what, &why))
        };
        let run = timed("nomi run", self.nomi_run(bench, bench.timed, stdin.clone()))?;
        let call = Call::new(&self.root, exe).args(bench.timed.args());
        let built = timed("built", call.stdin(stdin))?;
        Ok(Times { run, built, go })
    }

    /// Runs the program at its check size and compares its output with the
    /// published output, or with its own verification.
    fn check(&mut self, bench: &Benchmark) -> io::Result<()> {
        let stdin = self.stdin(bench.check)?;
        let out = self.nomi_run(bench, bench.check, stdin).capture();
        let out = out.map_err(|why| within("check run", &why))?;
        if bench.suite == Suite::Awfy {
            return verify(bench.suite, &out, &[]);
        }
        let name = format!("{}-output.txt", bench.file);
        let path = self.root.join("benchmarks/game/expected").join(&name);
        if out != fs::read(&path).map_err(|why| at(&path, &why))? {
            let why = format!("output at the check size differs from {name}");
            return Err(io::Error::other(why));
        }
        Ok(())
    }

    /// Runs the call warm-up times, then as often as it is to be timed, and is
    /// the output of the first run and the median time.
    fn time(&self, call: &Call) -> io::Result<(Vec<u8>, Duration)> {
        let first = call.capture()?;
        for _ in 1..self.warmup {
            call.capture()?;
        }
        let mut times = Vec::new();
        for _ in 0..self.runs {
            let start = Instant::now();
            call.run_to(&mut io::sink())?;
            times.push(start.elapsed());
        }
        Ok((first, median(times)))
    }

    fn conditions(&self, load: [String; 2]) -> Conditions {
        let commit = Call::new(&self.root, "git").args(["rev-parse", "--short", "HEAD"]);
        let nomi = Call::new(&self.root, &self.nomi).args(["version"]);
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        Conditions {
            runs: self.runs,
            warmup: self.warmup,
            commit: text(&commit.capture().unwrap_or_default()),
            nomi: nomi.capture().ok().map(|x| text(&x)),
            machine: machine(),
            go: self.go_version.clone(),
            load,
            date: date(now.unwrap_or_default().as_secs() / (24 * 60 * 60)),
        }
    }
}

/// Checks a timed run's output: an Are We Fast Yet program reports its own
/// verification, and a Benchmarks Game program's output matches its Go
/// baseline's at the same size.
fn verify(suite: Suite, out: &[u8], want: &[u8]) -> io::Result<()> {
    let why = match suite {
        Suite::Game if out == want => return Ok(()),
        Suite::Game => "output differs from the Go baseline's".to_string(),
        Suite::Awfy => {
            let out = String::from_utf8_lossy(out);
            if out.contains(" verified\n") {
                return Ok(());
            }
            format!("did not verify:\n{out}")
        }
    };
    Err(io::Error::other(why))
}

/// `why` with the step that failed.
fn within(step: &str, why: &io::Error) -> io::Error {
    io::Error::other(format!("{step}: {why}"))
}

/// What a command printed, without the space around it.
fn text(out: &[u8]) -> String {
    String::from_utf8_lossy(out).trim().to_string()
}

/// The system and the processor, by the names that `nomi version` has for them,
/// and how many CPUs there are.
fn machine() -> String {
    let os = match consts::OS {
        "macos" => "darwin",
        os => os,
    };
    let arch = match consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        arch => arch,
    };
    let mut parts = vec![format!("{os}/{arch}")];
    if os == "darwin" {
        let cpu = Call::new(Path::new("/"), "sysctl").args(["-n", "machdep.cpu.brand_string"]);
        parts.extend(cpu.capture().ok().map(|x| text(&x)));
    }
    let count = thread::available_parallelism().map_or(1, usize::from);
    parts.push(format!("{count} CPUs"));
    parts.join(", ")
}

/// The one-minute load average, or nothing where it cannot be read.
fn load_average() -> String {
    let all = match consts::OS {
        "macos" => Call::new(Path::new("/"), "sysctl")
            .args(["-n", "vm.loadavg"])
            .capture(),
        "linux" => fs::read("/proc/loadavg"),
        _ => return String::new(),
    };
    let all = text(&all.unwrap_or_default());
    let first = all.trim_matches(['{', '}']).split_whitespace().next();
    first.unwrap_or_default().to_string()
}

fn repo_root() -> io::Result<PathBuf> {
    let dir = env::current_dir()?;
    let mut dirs = dir.ancestors();
    let root = dirs.find(|x| x.join("rust/nomi-cli/Cargo.toml").is_file());
    let root = root.ok_or_else(|| io::Error::other("not inside the nomi repository"))?;
    Ok(root.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_is_checked_by_its_suite() {
        assert!(verify(Suite::Game, b"3.14\n", b"3.14\n").is_ok());
        let why = verify(Suite::Game, b"3.14\n", b"3.15\n").unwrap_err();
        assert_eq!(why.to_string(), "output differs from the Go baseline's");
        assert!(verify(Suite::Awfy, b"Sieve: verified\n", b"").is_ok());
        let why = verify(Suite::Awfy, b"Sieve: wrong\n", b"").unwrap_err();
        assert_eq!(why.to_string(), "did not verify:\nSieve: wrong\n");
    }

    #[test]
    fn the_runner_finds_this_repository() {
        let own = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(repo_root().unwrap(), own.ancestors().nth(2).unwrap());
    }
}
