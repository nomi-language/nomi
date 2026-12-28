//! Calls that run with something of the host's in the place of the program's:
//! `std::fs::host.run_on` with a file system, and `std::process::host.run_on`
//! with a fake that programs start against (internal/vm/sandbox.go).

use nomi_host::{FakeProcesses, FileSystem};
use nomi_rt::{Halt, Opaque, Shared, Step, Value};

use crate::function::ask;
use crate::intrinsics::refused;
use crate::native::{Answer, Cx, Native, Next};
use crate::task::Own;

/// What a call may have in the place of the program's, and the tasks it
/// starts with it.
#[derive(Clone, Default)]
pub(crate) struct Replaced {
    pub(crate) files: Option<Shared<FileSystem>>,
    pub(crate) processes: Option<Shared<FakeProcesses>>,
}

/// `run_on(it, body, finish)` in progress: `body` runs with it, and `finish`
/// makes the answer of what that answered, without it.
struct Running {
    body: Value,
    finish: Value,
    phase: Phase,
}

enum Phase {
    /// `body` is to run with this.
    Opening(Replaced),
    /// It runs. This is to be put back.
    Running(Replaced),
    Finishing,
}

/// Runs `body` with what `replace` puts in place: the first argument.
pub(crate) fn run_on<T: Opaque>(
    cx: &mut Cx<'_>,
    args: Vec<Value>,
    replace: impl FnOnce(&mut Replaced, Shared<T>),
) -> Result<Answer, Halt> {
    let args = <[Value; 3]>::try_from(args).map_err(|args| refused(&args));
    let [it, body, finish] = args?;
    let it = match &it {
        Value::Handle(handle) => handle.get(),
        _ => None,
    };
    let it = it.ok_or_else(|| Halt::malformed("a run on something else"))?;
    let mut with = cx.own.replaced.clone();
    replace(&mut with, it);
    let phase = Phase::Opening(with);
    cx.start(Running {
        body,
        finish,
        phase,
    })
}

impl Native for Running {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let answer = answer.unwrap_or_default();
        match std::mem::replace(&mut self.phase, Phase::Finishing) {
            Phase::Opening(with) => {
                self.phase = Phase::Running(put(cx.own, with));
                ask(&self.body, Vec::new())
            }
            Phase::Running(before) => {
                put(cx.own, before);
                ask(&self.finish, vec![answer])
            }
            Phase::Finishing => Ok(Step::Done(answer)),
        }
    }

    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        if let Phase::Running(before) = std::mem::replace(&mut self.phase, Phase::Finishing) {
            put(cx.own, before);
        }
        Err(halt)
    }
}

fn put(own: &mut Own, replaced: Replaced) -> Replaced {
    std::mem::replace(&mut own.replaced, replaced)
}
