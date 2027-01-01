//! How a Unix system starts a program, tells of its end and signals it.

use std::io::{ErrorKind, Result as Io};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::thread;
use std::time::Duration;

use nomi_rt::{Halt, Shared};
use rustix::io::Errno;
use rustix::process::{
    kill_process, kill_process_group, waitid, Pid, Signal, WaitId, WaitIdOptions,
};

use super::{Pipes, Sent};
use crate::ask::Waiting;

pub(super) use std::process::Child as Process;

/// The variables that a program has even when it is to have none of this one's.
pub(super) const KEPT: [&str; 0] = [];

/// Whether a program's name is a path to it.
pub(super) fn is_path(program: &str) -> bool {
    program.contains('/')
}

/// The file at a path. The system finds it from the directory that the program
/// is to run in, and says when there is none.
pub(super) fn at(path: &str, _: Option<&str>) -> Option<PathBuf> {
    Some(path.into())
}

/// The names of the files that a command may be.
pub(super) fn files_of(name: &str) -> Vec<String> {
    vec![name.to_owned()]
}

pub(super) fn runs(file: &Path) -> bool {
    let may = |x: std::fs::Metadata| !x.is_dir() && x.permissions().mode() & 0o111 != 0;
    file.metadata().is_ok_and(may)
}

pub(super) fn command(file: PathBuf, program: &str, new_group: bool) -> Command {
    let mut command = Command::new(file);
    command.arg0(program);
    if new_group {
        command.process_group(0);
    }
    command
}

pub(super) fn spawn(mut command: Command) -> Io<Process> {
    command.spawn()
}

pub(super) fn pipes(child: &mut Process) -> Io<Pipes> {
    Ok((child.stdin.take(), child.stdout.take(), child.stderr.take()))
}

/// Waits on a thread for a program to exit, and wakes those who wait for that.
/// It is left to be waited for, since its number is its own until then.
pub(super) fn watch(child: &mut Process, waiting: Shared<Waiting>) -> Io<()> {
    /// How long it is until another look at a program that is stopped, which
    /// macOS answers for one that exits.
    const STOPPED: Duration = Duration::from_millis(10);
    let id = numbered(child.id()).ok_or(ErrorKind::InvalidInput)?;
    thread::Builder::new().spawn(move || {
        let how = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        loop {
            match waitid(WaitId::Pid(id), how) {
                Ok(Some(status)) if status.exited() || status.killed() || status.dumped() => break,
                Ok(_) => thread::sleep(STOPPED),
                Err(Errno::INTR) => {}
                // It has been waited for.
                Err(_) => break,
            }
        }
        waiting.wake_all();
    })?;
    Ok(())
}

fn numbered(id: u32) -> Option<Pid> {
    i32::try_from(id).ok().and_then(Pid::from_raw)
}

/// How a program ended: 0 and the code it exited with, or 1 and the signal that
/// ended it.
pub(super) fn ending(status: ExitStatus) -> [i64; 2] {
    match status.signal() {
        Some(signal) => [1, signal.into()],
        None => [0, status.code().unwrap_or(-1).into()],
    }
}

/// Whether a signal can be sent to a program, or to the group it leads.
pub(super) fn sends(_: &str, _: bool) -> bool {
    true
}

/// Sends a signal to a program, or to the group it leads, which may go on when
/// the program does not.
pub(super) fn send(_: Option<&mut Process>, id: u32, name: &str, group: bool) -> Sent {
    let signal = match name {
        "SIGTERM" => Signal::TERM,
        "SIGINT" => Signal::INT,
        "SIGHUP" => Signal::HUP,
        "SIGKILL" => Signal::KILL,
        "SIGUSR1" => Signal::USR1,
        "SIGUSR2" => Signal::USR2,
        "SIGSTOP" => Signal::STOP,
        "SIGCONT" => Signal::CONT,
        "SIGQUIT" => Signal::QUIT,
        _ => return Err(Halt::malformed(format!("the signal {name}"))),
    };
    // The first process is no child, and its number names every group.
    let id = numbered(id).filter(|id| !id.is_init());
    let id = id.ok_or_else(|| Halt::malformed("the number of a program"))?;
    let sent = match group {
        true => kill_process_group(id, signal),
        false => kill_process(id, signal),
    };
    Ok(sent.map_err(Into::into))
}
