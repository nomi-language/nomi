//! A program for a test to start, which is the same on every system: the test's
//! own binary again, with what it is to do in a variable.
//!
//! The binary has a test `acts` that calls [`act`] and nothing else. Its harness
//! writes [`HEADER`] before that, and nothing after it.

use std::io::{self, BufRead, Write};
use std::process::exit;
use std::time::Duration;

/// The variable that holds what the program does, with `;` between the steps.
pub const ACTS: &str = "NOMI_TEST_ACTS";

/// What the output begins with.
pub const HEADER: &str = "\nrunning 1 test\n";

/// The path of the binary, and the arguments that have it run the test `name`
/// alone.
pub fn program(name: &str) -> (String, [&str; 4]) {
    let path = std::env::current_exe().unwrap();
    let path = path.into_os_string().into_string().unwrap();
    (path, ["--exact", name, "--quiet", "--nocapture"])
}

/// Takes the steps of [`ACTS`] and ends the process. It does nothing in a run of
/// the tests, where that is not set.
pub fn act() {
    let Ok(steps) = std::env::var(ACTS) else {
        return;
    };
    for step in steps.split(';') {
        take(step).unwrap();
    }
    exit(0);
}

fn take(step: &str) -> io::Result<()> {
    let (verb, of) = step.split_once(' ').unwrap_or((step, ""));
    let number = || of.parse().unwrap();
    match verb {
        "sleep" => std::thread::sleep(Duration::from_millis(number())),
        "exit" => exit(number() as i32),
        "write" => write(of.as_bytes())?,
        "say" => write(format!("{of}\n").as_bytes())?,
        "zeros" => write(&vec![0; number() as usize])?,
        "complain" => io::stderr().write_all(format!("{of}\n").as_bytes())?,
        // All of its input.
        "copy" => drop(io::copy(&mut io::stdin().lock(), &mut io::stdout())?),
        // The same, of which it writes nothing.
        "drain" => drop(io::copy(&mut io::stdin().lock(), &mut io::sink())?),
        // A line of it.
        "read" => drop(io::stdin().lock().read_line(&mut String::new())?),
        "variable" => {
            let value = std::env::var(of).unwrap_or_default();
            write(format!("{value}\n").as_bytes())?;
        }
        "where" => {
            let here = std::env::current_dir()?;
            write(format!("{}\n", here.display()).as_bytes())?;
        }
        _ => panic!("no step is {step:?}"),
    }
    io::stdout().flush()
}

fn write(octets: &[u8]) -> io::Result<()> {
    let mut out = io::stdout();
    out.write_all(octets)?;
    out.flush()
}
