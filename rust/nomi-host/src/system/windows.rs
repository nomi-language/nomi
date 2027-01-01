//! What Windows says of the machine, the user and the memory of this process.

use std::io::Error;

use nomi_rt::Halt;
use winapi_util::sysinfo::{get_computer_name, ComputerNameKind};
use winsafe::co::{ERROR, TOKEN, TOKEN_INFORMATION_CLASS};
use winsafe::{ConvertSidToStringSid, LookupAccountSid, SysResult, TokenInfo, HPROCESS};

use super::{words, Place, Told};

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

/// The user the process is of: a name after its domain, and its security
/// identifier.
pub(super) fn user() -> Told<Vec<String>> {
    Ok(account().map_err(|error| format!("user: {}", words(&os_error(error)))))
}

fn account() -> SysResult<Vec<String>> {
    let token = HPROCESS::GetCurrentProcess().OpenProcessToken(TOKEN::QUERY)?;
    let said = token.GetTokenInformation(TOKEN_INFORMATION_CLASS::User)?;
    let TokenInfo::User(said) = said else {
        return Err(ERROR::INVALID_DATA);
    };
    let id = said.User.Sid().ok_or(ERROR::INVALID_SID)?;
    let (name, domain, _) = LookupAccountSid(None, id)?;
    Ok(vec![
        format!(r"{domain}\{name}"),
        ConvertSidToStringSid(id)?,
    ])
}

/// The working set of this process in octets, or none when Windows does not
/// say.
pub(super) fn resident() -> Option<u64> {
    let counts = HPROCESS::GetCurrentProcess().GetProcessMemoryInfo();
    Some(counts.ok()?.WorkingSetSize as u64)
}
