//! Ctrl-C for a process that a test runs.
//!
//! A console of Windows sends its events to a process group, whose number is
//! that of the process that it was made with. One that is made for a process
//! hears no Ctrl-C, so that is sent Ctrl-Break, which `nomi_vm` takes as the
//! same signal.

use std::io::Result;
use std::process::{Child, Command};

/// Starts a process that [`interrupt`] can reach, and nothing else with it.
#[cfg(unix)]
pub fn start(command: &mut Command) -> Result<Child> {
    command.spawn()
}

#[cfg(unix)]
pub fn interrupt(child: &Child) -> Result<()> {
    use rustix::process::{kill_process, Pid, Signal};
    Ok(kill_process(Pid::from_child(child), Signal::INT)?)
}

#[cfg(windows)]
pub fn start(command: &mut Command) -> Result<Child> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    command.creation_flags(CREATE_NEW_PROCESS_GROUP).spawn()
}

#[cfg(windows)]
pub fn interrupt(child: &Child) -> Result<()> {
    use send_ctrlc::Interruptible;
    struct Group(u32);
    impl Interruptible for Group {
        fn pid(&mut self) -> Result<Option<u32>> {
            Ok(Some(self.0))
        }
    }
    // Its name for Ctrl-Break.
    Group(child.id()).terminate()
}
