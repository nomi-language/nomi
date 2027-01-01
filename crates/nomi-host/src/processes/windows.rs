//! How Windows starts a program, tells of its end and kills it.
//!
//! The standard library waits for a program only by holding a thread and the
//! program with it, so that nothing could kill it meanwhile. tokio's has the
//! system call when the program ends, and that wakes those who wait.

use std::future::Future;
use std::io::Result as Io;
use std::os::windows::io::OwnedHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::process::{Command, ExitStatus};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::Duration;

use nomi_rt::Shared;
use tokio::process::{Child, Command as Starts};

use super::windows_rules::{exit_code, with_endings};
use super::{Pipes, Sent};
use crate::ask::Waiting;

pub(super) use super::windows_rules::{is_path, sends};

/// The variables that a program has even when it is to have none of this one's.
/// Without this most programs of Windows find no library of theirs.
pub(super) const KEPT: [&str; 1] = ["SystemRoot"];

/// `CREATE_NEW_PROCESS_GROUP`, whose programs a Ctrl-C at the console does not
/// reach.
const NEW_GROUP: u32 = 0x200;

pub(super) struct Process {
    child: Child,
    id: u32,
}

impl Process {
    pub(super) fn id(&self) -> u32 {
        self.id
    }

    pub(super) fn kill(&mut self) -> Io<()> {
        self.child.start_kill()
    }

    pub(super) fn try_wait(&mut self) -> Io<Option<ExitStatus>> {
        self.child.try_wait()
    }

    /// Waits for the end of one that was killed, which comes at once. It keeps
    /// the waker that `watch` gave.
    pub(super) fn wait(&mut self) -> Io<ExitStatus> {
        loop {
            if let Some(status) = self.try_wait()? {
                return Ok(status);
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
}

/// The file at a path. Windows finds it from the directory of the program that
/// starts it, and this from the one that it is to run in, as Unix does.
pub(super) fn at(path: &str, dir: Option<&str>) -> Option<PathBuf> {
    let path = dir.map_or_else(|| path.into(), |dir| Path::new(dir).join(path));
    let files = files_of(path.to_str()?);
    files.into_iter().map(PathBuf::from).find(|x| runs(x))
}

/// The names of the files that a command may be.
pub(super) fn files_of(name: &str) -> Vec<String> {
    with_endings(name, &std::env::var("PATHEXT").unwrap_or_default())
}

pub(super) fn runs(file: &Path) -> bool {
    file.metadata().is_ok_and(|x| !x.is_dir())
}

pub(super) fn command(file: PathBuf, _: &str, new_group: bool) -> Command {
    let mut command = Command::new(file);
    if new_group {
        command.creation_flags(NEW_GROUP);
    }
    command
}

pub(super) fn spawn(command: Command) -> Io<Process> {
    let child = Starts::from(command).spawn()?;
    let id = child.id().unwrap_or_default();
    Ok(Process { child, id })
}

/// A program's pipes as the standard library has them, for a thread to wait on.
pub(super) fn pipes(process: &mut Process) -> Io<Pipes> {
    fn own<T: From<OwnedHandle>>(handle: Option<Io<OwnedHandle>>) -> Io<Option<T>> {
        Ok(handle.transpose()?.map(T::from))
    }
    let child = &mut process.child;
    Ok((
        own(child.stdin.take().map(|x| x.into_owned_handle()))?,
        own(child.stdout.take().map(|x| x.into_owned_handle()))?,
        own(child.stderr.take().map(|x| x.into_owned_handle()))?,
    ))
}

/// Has the system wake those who wait when a program exits.
pub(super) fn watch(process: &mut Process, waiting: Shared<Waiting>) -> Io<()> {
    let waker = Waker::from(waiting);
    let wait = pin!(process.child.wait());
    // The first look asks for the call, which is kept when this is dropped.
    match wait.poll(&mut Context::from_waker(&waker)) {
        Poll::Ready(Err(error)) => Err(error),
        Poll::Ready(Ok(_)) | Poll::Pending => Ok(()),
    }
}

/// How a program ended, which is always that it exited.
pub(super) fn ending(status: ExitStatus) -> [i64; 2] {
    [0, status.code().map_or(-1, exit_code)]
}

/// Kills a program, for `SIGKILL` alone ([`sends`]).
pub(super) fn send(process: Option<&mut Process>, _: u32, _: &str, _: bool) -> Sent {
    Ok(process.map_or(Ok(()), Process::kill))
}
