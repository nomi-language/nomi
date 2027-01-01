//! What Windows says of the machine, the user and the memory of this process.

use std::io::{Error, Result as Io};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use nomi_rt::Halt;
use winapi_util::sysinfo::{get_computer_name, ComputerNameKind};
use winsafe::co::ERROR;
use winsafe::HPROCESS;

use super::{account, variable, words, Place, Told};

/// `CREATE_NO_WINDOW`, for a program of the console that nobody is to see.
const NO_WINDOW: u32 = 0x0800_0000;

/// An error of `winsafe` as the standard library has it.
pub(crate) fn os_error(error: ERROR) -> Error {
    Error::from_raw_os_error(error.raw() as i32)
}

pub(super) fn hostname() -> Place {
    match get_computer_name(ComputerNameKind::PhysicalDnsHostname) {
        Ok(name) => { name.into_string() }
            .map(Ok)
            .map_err(|_| Halt::unsupported("a machine's name that is not UTF-16")),
        Err(error) => Ok(Err(words(&error))),
    }
}

/// The user the process is of. Only `whoami`, which every Windows has, tells of
/// the identifier without a call that needs `unsafe`.
pub(super) fn user() -> Told<Vec<String>> {
    let named = match (variable("USERDOMAIN")?, variable("USERNAME")?) {
        (Some(domain), Some(name)) => Some(format!(r"{domain}\{name}")),
        _ => None,
    };
    let root = variable("SystemRoot")?.unwrap_or_else(|| r"C:\Windows".to_owned());
    match whoami(&root) {
        Ok(said) => account(&said, named),
        Err(error) => Ok(Err(format!("user: whoami: {}", words(&error)))),
    }
}

fn whoami(root: &str) -> Io<Vec<u8>> {
    let ran = Command::new(Path::new(root).join(r"System32\whoami.exe"))
        .args(["/user", "/fo", "csv", "/nh"])
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::null())
        .output()?;
    match ran.status.success() {
        true => Ok(ran.stdout),
        false => Err(Error::other(ran.status.to_string())),
    }
}

/// The working set of this process in octets, or none when Windows does not
/// say.
pub(super) fn resident() -> Option<u64> {
    let counts = HPROCESS::GetCurrentProcess().GetProcessMemoryInfo();
    Some(counts.ok()?.WorkingSetSize as u64)
}
