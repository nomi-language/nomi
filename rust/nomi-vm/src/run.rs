//! A program's start and its end (internal/vm/main.go and exit.go).

use nomi_rt::{Halt, Record, Value, RESULT};

use crate::machine::{Machine, Stop};
use crate::output::Output;
use crate::parts::whole_payload;
use crate::program::Program;

/// One finished run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub outcome: Outcome,
    /// What it printed until then.
    pub output: Output,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The program ended with this status.
    Exited(i32),
    /// The engine does not run this yet, and stopped where it met it. The
    /// text names the missing thing in a stable form, such as `instr Iter`.
    Unsupported(String),
    /// The image is not one the compiler makes.
    MachineError(String),
    /// The program took more steps than it was allowed.
    OverBudget,
}

/// Runs a program's `main` for at most `steps` instructions.
pub fn run(program: &Program, steps: u64) -> Run {
    let mut machine = Machine::new(program, steps);
    let outcome = match program_run(program, &mut machine) {
        Ok(status) => Outcome::Exited(status),
        Err(Stop::OverBudget) => Outcome::OverBudget,
        Err(Stop::Halt(Halt::Unsupported(what))) => Outcome::Unsupported(what),
        Err(Stop::Halt(Halt::Malformed(what))) => Outcome::MachineError(what),
        Err(Stop::Halt(Halt::Fault(fault))) => {
            machine.cx.output.stderr.push_str(&format!("{fault}\n"));
            Outcome::Exited(1)
        }
    };
    Run {
        outcome,
        output: machine.cx.output,
    }
}

fn program_run(program: &Program, machine: &mut Machine<'_>) -> Result<i32, Stop> {
    if program.boots() {
        return Err(Stop::Halt(Halt::unsupported("boot")));
    }
    let main = program.main().map_err(Stop::Halt)?;
    let result = machine.call(main, Vec::new())?;
    let record = result.as_variant();
    match record.filter(|r| r.variant_of(RESULT) == Some("Err")) {
        Some(record) => failed(program, machine, record),
        None => Ok(0),
    }
}

/// Reports the `Err` that `main` returned, and answers the program's status.
fn failed(program: &Program, machine: &mut Machine<'_>, record: &Record) -> Result<i32, Stop> {
    let malformed = |what: &str| Stop::Halt(Halt::malformed(what));
    let payload = whole_payload(record).ok_or_else(|| malformed("an Err of nothing"))?;
    let unsupported = |what: &str| Err(Stop::Halt(Halt::unsupported(what)));
    let fields = payload.as_record();
    if fields.is_some_and(|r| *r.desc().name == *"assertions.AssertionFailure") {
        return unsupported("report of an assertion");
    }
    if program.exits() {
        let field = |name| fields.and_then(|r| r.field_named(name));
        return match (field("code"), field("message")) {
            (Some(Value::Int(code)), Some(Value::String(message))) => {
                if !message.is_empty() {
                    machine.cx.output.stderr.push_str(message);
                    machine.cx.output.stderr.push('\n');
                }
                Ok(code.saturated() as i32)
            }
            _ => Err(malformed("an Exit without a code and a message")),
        };
    }
    let Some(render) = program.main_failure() else {
        return unsupported("render Row");
    };
    match machine.call(render, vec![payload])? {
        Value::String(text) => {
            let line = format!("error: {}\n", &*text);
            machine.cx.output.stderr.push_str(&line);
            Ok(1)
        }
        other => Err(malformed(&format!("main's failure rendered {other:?}"))),
    }
}
