//! What the machine is: std's `system/host` and `signals/host`, and the zone it
//! is set to.
//!
//! The machine's name, its users and the memory of the process come from a Unix
//! system or from Windows.

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod task;
#[cfg(windows)]
mod windows;

use std::io::ErrorKind;

use nomi_cache::version::release;
use nomi_num::Int;
use nomi_rt::{Halt, Value};
use nomi_text::quote::quote;
use nomi_zones::civil::Offset;
use nomi_zones::Zone;

use crate::connection::wall_clock;
use crate::io_error::code_name;
use crate::path;
use crate::value::{Answer, Tried};
use crate::{Acting, Pure, Reply};

/// The operating system: `darwin`, `linux` or `windows`.
pub fn os() -> &'static str {
    match std::env::consts::OS {
        _ if cfg!(target_family = "wasm") => platform()
            .and_then(|on| on.split_once('/'))
            .map_or("", |(os, _)| os),
        "macos" => "darwin",
        os => os,
    }
}

/// The processor: `arm64` or `amd64`.
pub fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        "x86" => "386",
        "loongarch64" => "loong64",
        "powerpc64" => "ppc64",
        "wasm32" => "wasm",
        arch => arch,
    }
}

/// What a module in WebAssembly runs on, or `None` for a program of an
/// operating system. What only such a system has is `Unsupported` there.
pub(crate) fn platform() -> Option<&'static str> {
    match cfg!(target_family = "wasm") {
        true if nomi_wasm::is_on_page() => Some("js/wasm"),
        true => Some("wasip1/wasm"),
        false => None,
    }
}

fn cpu_count() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

/// The octets of memory that the system counts as this process's own, or none
/// when it does not say.
fn resident() -> Option<u64> {
    #[cfg(target_os = "macos")]
    return task::resident();
    #[cfg(windows)]
    return windows::resident();
    // A count of pages, the second there.
    #[cfg(target_os = "linux")]
    return std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|statm| statm.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map(|pages| pages * rustix::param::page_size() as u64);
    // A module is told of no memory but its own, in pages of 64 KiB.
    #[cfg(target_family = "wasm")]
    return Some(core::arch::wasm32::memory_size::<0>() as u64 * 65536);
    #[cfg(not(any(
        target_os = "macos",
        target_os = "linux",
        target_family = "wasm",
        windows
    )))]
    None
}

/// A variable that is set and not empty.
pub(crate) fn variable(name: &str) -> Result<Option<String>, Halt> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value).filter(|value| !value.is_empty())),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(_) => Err(Halt::unsupported("a variable that is not UTF-8")),
    }
}

/// Something about the machine, or why it cannot be told.
type Told<T> = Result<Result<T, String>, Halt>;

/// A directory of the user's, or why there is none.
type Place = Told<String>;

type Variables<'a> = &'a dyn Fn(&str) -> Result<Option<String>, Halt>;

fn home(os: &str, variable: Variables) -> Place {
    if os == "windows" {
        return of_windows("USERPROFILE", variable);
    }
    Ok(variable("HOME")?.ok_or_else(|| "$HOME is not defined".to_owned()))
}

/// A directory that Windows has a variable for.
fn of_windows(name: &str, variable: Variables) -> Place {
    Ok(variable(name)?.ok_or_else(|| format!("%{name}% is not defined")))
}

/// Where files of one kind go: on a Mac under the home directory, on Windows
/// where a variable says, and elsewhere where another does, or under the home
/// directory.
struct Kind {
    mac: &'static str,
    windows: &'static str,
    xdg: &'static str,
    other: &'static str,
}

const CACHE: Kind = Kind {
    mac: "Library/Caches",
    windows: "LocalAppData",
    xdg: "XDG_CACHE_HOME",
    other: ".cache",
};
const CONFIG: Kind = Kind {
    mac: "Library/Application Support",
    windows: "AppData",
    xdg: "XDG_CONFIG_HOME",
    other: ".config",
};
const DATA: Kind = Kind {
    mac: "Library/Application Support",
    windows: "LocalAppData",
    xdg: "XDG_DATA_HOME",
    other: ".local/share",
};

fn place(of: &Kind, os: &str, variable: Variables) -> Place {
    match os {
        "darwin" => {
            let home = home(os, variable)?;
            return Ok(home.map(|home| format!("{home}/{}", of.mac)));
        }
        "windows" => return of_windows(of.windows, variable),
        _ => {}
    }
    let xdg = of.xdg;
    Ok(match (variable(xdg)?, variable("HOME")?) {
        (Some(dir), _) if dir.starts_with('/') => Ok(dir),
        (Some(_), _) => Err(format!("path in ${xdg} is relative")),
        (None, Some(home)) => Ok(format!("{home}/{}", of.other)),
        (None, None) => Err(format!("neither ${xdg} nor $HOME are defined")),
    })
}

/// A fact, or an error as std's `failure` reads one.
fn fact<T: Answer>(operation: &str, found: Told<T>) -> Result<Value, Halt> {
    if let Some(target) = platform() {
        let parts = ["Unsupported", operation, target].map(str::to_owned);
        return Ok(Tried::<(), _>(Err(parts.to_vec())).answer());
    }
    let found = found?;
    let unavailable = |why: String| vec!["Unavailable".into(), operation.to_owned(), why];
    Ok(Tried(found.map_err(unavailable)).answer())
}

/// The path of a place, with `/` between its names as std::fs answers one.
fn path(operation: &str, found: Place) -> Result<Value, Halt> {
    #[cfg(windows)]
    let found = found.map(|place| place.map(|path| crate::files::slashed(&path)));
    fact(operation, found)
}

/// The user the process is of: a name and a number.
#[cfg(unix)]
fn user() -> Told<Vec<String>> {
    use nix::unistd::{Uid, User};
    let id = Uid::current();
    Ok(match User::from_uid(id) {
        Ok(Some(user)) => Ok(vec![user.name, id.to_string()]),
        Ok(None) => Err(format!("user: unknown userid {id}")),
        Err(error) => {
            let error = words(&error.into());
            Err(format!("user: lookup userid {id}: {error}"))
        }
    })
}

/// The user of Windows that `whoami` says in a line of CSV: a name after its
/// domain, and its security identifier. It has the name in small letters, and
/// one that is not ASCII in the code page of the console. `named` is what the
/// environment calls the user, and is the name when that is no other user's.
#[cfg(any(windows, test))]
fn account(said: &[u8], named: Option<String>) -> Told<Vec<String>> {
    let line = said.trim_ascii();
    let line = line.strip_prefix(b"\"").unwrap_or(line);
    let line = line.strip_suffix(b"\"").unwrap_or(line);
    let at = line.windows(3).rposition(|x| x == b"\",\"");
    let parts = at.map(|at| (&line[..at], String::from_utf8_lossy(&line[at + 3..])));
    let Some((name, id)) = parts.filter(|(_, id)| id.starts_with("S-")) else {
        let said = quote(said);
        return Ok(Err(format!("user: whoami said {said}")));
    };
    let name = match (std::str::from_utf8(name), named) {
        (Ok(name), Some(named)) if name.eq_ignore_ascii_case(&named) => named,
        (Ok(name), _) if name.is_ascii() => name.to_owned(),
        (_, Some(named)) => named,
        _ => return Err(Halt::unsupported("a user's name that is not UTF-8")),
    };
    Ok(Ok(vec![name, id.into_owned()]))
}

#[cfg(windows)]
pub(crate) use windows::os_error;
#[cfg(windows)]
use windows::{hostname, user};

/// [`fact`] says that a module in WebAssembly has neither.
#[cfg(target_family = "wasm")]
fn user() -> Told<Vec<String>> {
    Ok(Err(String::new()))
}

#[cfg(target_family = "wasm")]
fn hostname() -> Place {
    Ok(Err(String::new()))
}

/// The name the kernel has for the machine.
#[cfg(unix)]
fn hostname() -> Place {
    let machine = rustix::system::uname();
    let name = machine.nodename().to_str().map(str::to_owned);
    name.map(Ok)
        .map_err(|_| Halt::unsupported("a machine's name that is not UTF-8"))
}

fn executable() -> Place {
    let path = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => return Ok(Err(words(&error))),
    };
    let path = path.into_os_string().into_string();
    path.map(Ok)
        .map_err(|_| Halt::unsupported("a path that is not UTF-8"))
}

/// An error of the operating system in words: the system's with a small
/// letter first, and no number.
pub fn words(error: &std::io::Error) -> String {
    let text = error.to_string();
    let text = text.split(" (os error").next().unwrap_or_default();
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_ascii_lowercase());
    first.into_iter().chain(chars).collect()
}

/// The time on this machine's clocks, which is that of UTC when its zone is not
/// known.
pub(crate) fn local_time() -> Offset {
    let nanos = wall_clock();
    let name = local_zone().ok().and_then(Result::ok);
    let zone = name.and_then(|name| Zone::load(&name));
    Offset {
        instant: nanos.into(),
        seconds: zone.map_or(0, |zone| zone.at(nanos.div_euclid(1_000_000_000)).offset),
    }
}

/// `calendar.local_zone_raw`: the database's name of the zone the machine is
/// set to. It is the one that `TZ` names, as which a page tells the module its
/// zone, and else the one of the system.
fn local_zone() -> Place {
    match std::env::var("TZ") {
        Ok(tz) => zone_of(&tz, read_link),
        Err(std::env::VarError::NotPresent) => zone_of_system(os()),
        Err(_) => Err(Halt::unsupported("a variable that is not UTF-8")),
    }
}

/// The zone that the system `os` has for the machine. Windows names it in words
/// of its own, which are not read.
fn zone_of_system(os: &str) -> Place {
    if os == "windows" {
        let why =
            "the zone that Windows is set to is not read yet: set TZ to a zone in the database";
        return Ok(Err(why.to_owned()));
    }
    if cfg!(unix) {
        return zone_file("/etc/localtime", true, read_link);
    }
    let what = "the zone the machine is set to on this operating system";
    Err(Halt::unsupported(what))
}

fn read_link(at: &str) -> Result<Result<String, std::io::Error>, Halt> {
    match std::fs::read_link(at) {
        Ok(target) => match target.into_os_string().into_string() {
            Ok(target) => Ok(Ok(target)),
            Err(_) => Err(Halt::unsupported("a path that is not UTF-8")),
        },
        Err(error) => Ok(Err(error)),
    }
}

type ReadLink = Result<Result<String, std::io::Error>, Halt>;

/// The zone a `TZ` names.
fn zone_of(tz: &str, read_link: impl Fn(&str) -> ReadLink) -> Place {
    let name = tz.strip_prefix(':').unwrap_or(tz);
    if name.is_empty() {
        return Ok(Ok("UTC".to_owned()));
    }
    if name.starts_with('/') {
        return zone_file(name, false, read_link);
    }
    if is_zone(name) {
        return Ok(Ok(name.to_owned()));
    }
    let tz = quote(tz.as_bytes());
    Ok(Err(format!("TZ is {tz}, which is no zone in the database")))
}

/// The zone whose file `file` is or links to. One that is not there is UTC
/// when `missing_is_utc`.
fn zone_file(file: &str, missing_is_utc: bool, read_link: impl Fn(&str) -> ReadLink) -> Place {
    let mut at = file.to_owned();
    for _ in 0..16 {
        if let Some(name) = zone_in(&at) {
            return Ok(Ok(name.to_owned()));
        }
        let target = match read_link(&at)? {
            Ok(target) => target,
            Err(error) => {
                return Ok(match &*code_name(&error) {
                    // What a system says of a file that is no link.
                    "EINVAL" => Err(format!(
                        "{file} is a zone file with no name: it links to no zone in a \
                         zoneinfo directory"
                    )),
                    _ if at == file && missing_is_utc => Ok("UTC".to_owned()),
                    _ if error.kind() == ErrorKind::NotFound => Err(format!("{at} is not there")),
                    _ => Err(format!(
                        "{at} cannot be read: readlink {at}: {}",
                        words(&error)
                    )),
                });
            }
        };
        at = match target.starts_with('/') {
            true => target,
            false => path::join(vec![&path::dir(&at), &target]),
        };
    }
    Ok(Err(format!("{file} is a chain of more than 16 links")))
}

/// The zone a file of a zoneinfo directory is for.
fn zone_in(file: &str) -> Option<&str> {
    let (_, name) = file.rsplit_once("/zoneinfo/")?;
    let name = name.strip_prefix("posix/").unwrap_or(name);
    let name = name.strip_prefix("right/").unwrap_or(name);
    is_zone(name).then_some(name)
}

fn is_zone(name: &str) -> bool {
    !matches!(name, "" | "Local") && Zone::load(name).is_some()
}

/// Why the operating system sends a program none of the signals of
/// `std::signals`, unless it does.
fn no_signals() -> Option<String> {
    let why = match std::env::consts::OS {
        _ if cfg!(unix) => return None,
        "wasi" => "WASI sends a program no signals",
        "windows" => "Windows has no SIGHUP, SIGUSR1, SIGUSR2 or SIGWINCH",
        _ => "a browser sends a program no signals",
    };
    Some(why.to_owned())
}

/// The number of this process. A WebAssembly program is given none, and asking
/// the standard library for it traps. It is 3 on a WASI host, and 1 on a
/// page.
pub(crate) fn process_id() -> u32 {
    match cfg!(target_family = "wasm") {
        true if nomi_wasm::is_on_page() => 1,
        true => 3,
        false => std::process::id(),
    }
}

pub(crate) fn pure(name: &str) -> Option<Pure> {
    let host: Pure = match name {
        "system/host.os" => |_| Ok(os().answer()),
        "system/host.arch" => |_| Ok(arch().answer()),
        "system/host.cpu_count" | "tasks.cpu_count" => |_| Ok(cpu_count().answer()),
        "system/host.hostname" => |_| fact("system.hostname", hostname()),
        "system/host.executable" => |_| path("system.executable", executable()),
        "system/host.user" => |_| fact("system.user", user()),
        "system/host.home_dir" => |_| path("system.home_dir", home(os(), &variable)),
        "system/host.cache_dir" => |_| path("system.cache_dir", place(&CACHE, os(), &variable)),
        "system/host.config_dir" => |_| path("system.config_dir", place(&CONFIG, os(), &variable)),
        "system/host.data_dir" => |_| {
            let dir = place(&DATA, os(), &variable)?;
            path("system.data_dir", Ok(dir.map(|dir| path::clean(&dir))))
        },
        "system/host.memory" => |_| {
            let resident = resident().unwrap_or(0);
            Ok(Int::from(i64::try_from(resident).unwrap_or(i64::MAX)).answer())
        },
        "system/host.nomi_release" => |_| Ok(release().map(str::to_string).answer()),
        "calendar.local_zone_raw" => |_| Ok(Tried(local_zone()?).answer()),
        "signals/host.unsupported" => |_| Ok(no_signals().answer()),
        _ => return None,
    };
    Some(host)
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        // What a value holds goes with the last that names it, so there are no
        // cycles of a collector and no pauses.
        "system/host.runtime" => |cx, _| {
            let (live, started) = cx.tasks();
            let counts = [live, started, 0, 0].map(|n| Int::from(n as i64));
            let [live, started, cycles, pauses] = counts;
            Ok(Reply::Value((live, started, cycles, pauses).answer()))
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Arg;

    #[test]
    fn a_process_has_a_number_on_every_machine() {
        let id = crate::testing::Caller::default().call("process/host.id", &[]);
        assert!(matches!(id, Value::Int(n) if n > Int::ZERO));
    }

    #[cfg(unix)]
    #[test]
    fn the_machine_has_the_name_that_uname_prints() {
        let name = crate::testing::Caller::default().must("system/host.hostname", &[]);
        let uname = std::process::Command::new("uname").arg("-n").output();
        let uname = String::from_utf8(uname.unwrap().stdout).unwrap();
        assert_eq!(<&str>::read(&name), Some(uname.trim_end()));
    }

    #[cfg(unix)]
    #[test]
    fn the_user_is_the_one_that_id_prints() {
        let user = crate::testing::Caller::default().must("system/host.user", &[]);
        let user: Vec<&str> = Arg::read(&user).unwrap();
        let id = |of| {
            let id = std::process::Command::new("id").args(of).output();
            String::from_utf8(id.unwrap().stdout).unwrap()
        };
        assert_eq!(user, [id(&["-un"][..]).trim_end(), id(&["-u"]).trim_end()]);
    }

    /// What `whoami /user /fo csv /nh` says, with the name that the environment
    /// has.
    #[test]
    fn the_user_of_windows_is_the_one_that_whoami_prints() {
        const ID: &str = "S-1-5-21-1-2-3-1001";
        let of = |name: &[u8], named: Option<&str>| {
            let said = [b"\"", name, b"\",\"", ID.as_bytes(), b"\"\r\n"].concat();
            let user = account(&said, named.map(str::to_owned));
            user.ok().map(|user| user.unwrap().join(" "))
        };
        let is = |name: &str| Some(format!("{name} {ID}"));
        assert_eq!(of(br"desk\ann", Some(r"DESK\Ann")), is(r"DESK\Ann"));
        assert_eq!(of(br"desk\ann", None), is(r"desk\ann"));
        // The variables of who started it as another user.
        let service = of(br"nt authority\system", Some(r"DESK\Ann"));
        assert_eq!(service, is(r"nt authority\system"));
        assert_eq!(
            of(b"desk\\zo\x89", Some("DESK\\Zo\u{eb}")),
            is("DESK\\Zo\u{eb}")
        );
        assert_eq!(of(b"desk\\zo\x89", None), None);
        let refused = account(b"ERROR: no", None).ok();
        assert_eq!(
            refused,
            Some(Err("user: whoami said \"ERROR: no\"".to_owned()))
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_says_what_the_machine_and_the_user_are() {
        let mut caller = crate::testing::Caller::default();
        let name = caller.must("system/host.hostname", &[]);
        let name = <&str>::read(&name).unwrap().to_owned();
        // The older name, of 15 characters at most.
        let older = std::env::var("COMPUTERNAME").unwrap();
        let same = name.to_uppercase().starts_with(&older.to_uppercase());
        assert!(same, "{name} is not {older}");
        let user = caller.must("system/host.user", &[]);
        let user: Vec<&str> = Arg::read(&user).unwrap();
        assert!(
            user[0].contains('\\') && user[1].starts_with("S-1-"),
            "{user:?}"
        );
        for dir in [
            "home_dir",
            "cache_dir",
            "config_dir",
            "data_dir",
            "executable",
        ] {
            let dir = caller.must(&format!("system/host.{dir}"), &[]);
            let dir = <&str>::read(&dir).unwrap();
            assert!(std::path::Path::new(dir).exists(), "{dir}");
            assert!(!dir.contains('\\'), "{dir}");
        }
    }

    /// Give or take what the process takes and returns between the readings,
    /// which is less than all it has.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn the_memory_is_what_ps_prints() {
        let memory = || {
            let said = crate::testing::Caller::default().call("system/host.memory", &[]);
            i64::read(&said).unwrap()
        };
        let before = memory();
        let ps = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output();
        let after = memory();
        let ps = String::from_utf8(ps.unwrap().stdout).unwrap();
        let ps = ps.trim().parse::<i64>().unwrap() << 10;
        let slack = 4 << 20;
        let near = before.min(after) - slack..=before.max(after) + slack;
        assert!(near.contains(&ps), "ps prints {ps}, not {near:?}");
    }

    /// It has what the process takes and writes to, counted in octets.
    #[cfg(windows)]
    #[test]
    fn the_memory_grows_by_what_is_written() {
        let memory = || {
            let said = crate::testing::Caller::default().call("system/host.memory", &[]);
            i64::read(&said).unwrap()
        };
        let before = memory();
        let taken = std::hint::black_box(vec![1_u8; 256 << 20]);
        let after = memory();
        let grown = after - before;
        // The other tests take and give back less than half of it meanwhile.
        let near = 128 << 20..=384 << 20;
        assert!(before > 0 && near.contains(&grown), "{before} to {after}");
        drop(taken);
    }

    fn links(at: &str) -> ReadLink {
        let error = |code| Ok(Err(std::io::Error::from_raw_os_error(code)));
        let [is_no_link, is_denied] = if cfg!(windows) { [4390, 5] } else { [22, 13] };
        match at {
            "/etc/a" => Ok(Ok("../x/zoneinfo/posix/Europe/Oslo".into())),
            "/etc/plain" => error(is_no_link),
            "/etc/shut" => error(is_denied),
            "/etc/round" => Ok(Ok("round".into())),
            _ => error(2),
        }
    }

    /// The zone that TZ names, and the one that the machine's file does.
    #[test]
    fn the_zone_is_the_one_its_file_links_to() {
        let of = |tz| zone_of(tz, links).unwrap_or_else(|_| Err("halted".into()));
        let ok = |name: &str| Ok(name.to_owned());
        let why = |why: &str| Err(why.to_owned());
        assert_eq!(of(""), ok("UTC"));
        assert_eq!(of(":Asia/Tokyo"), ok("Asia/Tokyo"));
        assert_eq!(of("/etc/a"), ok("Europe/Oslo"));
        assert_eq!(
            of("EST5"),
            why("TZ is \"EST5\", which is no zone in the database")
        );
        assert_eq!(
            of("/etc/plain"),
            why("/etc/plain is a zone file with no name: it links to no zone in a zoneinfo directory")
        );
        assert_eq!(of("/etc/none"), why("/etc/none is not there"));
        let denied = match cfg!(windows) {
            true => "access is denied.",
            false => "permission denied",
        };
        let shut = format!("/etc/shut cannot be read: readlink /etc/shut: {denied}");
        assert_eq!(of("/etc/shut"), Err(shut));
        assert_eq!(
            of("/etc/round"),
            why("/etc/round is a chain of more than 16 links")
        );
        let missing = zone_file("/etc/none", true, links);
        assert_eq!(missing.ok(), Some(ok("UTC")));
    }

    /// A program is told that it is not known, and goes on.
    #[test]
    fn the_zone_of_windows_is_an_error_that_names_tz() {
        let why =
            "the zone that Windows is set to is not read yet: set TZ to a zone in the database";
        let said = zone_of_system("windows");
        assert_eq!(said.ok(), Some(Err(why.to_owned())));
    }

    /// The directories of a user's caches and data.
    #[test]
    fn a_directory_is_where_the_system_puts_it() {
        let of = |os, set: &[(&str, &str)]| {
            let variable = |name: &str| {
                let found = set.iter().find(|(variable, _)| *variable == name);
                Ok(found.map(|&(_, value)| value.to_owned()))
            };
            let dir = place(&DATA, os, &variable);
            dir.unwrap_or_else(|_| Err("halted".into()))
        };
        let home = ("HOME", "/u");
        let ok = |dir: &str| Ok(dir.to_owned());
        let why = |why: &str| Err(why.to_owned());
        let mac = "/u/Library/Application Support";
        assert_eq!(of("darwin", &[home, ("XDG_DATA_HOME", "/d")]), ok(mac));
        assert_eq!(of("darwin", &[]), why("$HOME is not defined"));
        assert_eq!(of("linux", &[home]), ok("/u/.local/share"));
        assert_eq!(of("linux", &[home, ("XDG_DATA_HOME", "/d")]), ok("/d"));
        let relative = of("linux", &[home, ("XDG_DATA_HOME", "d")]);
        assert_eq!(relative, why("path in $XDG_DATA_HOME is relative"));
        let local = ("LocalAppData", r"C:\Users\u\AppData\Local");
        assert_eq!(of("windows", &[home, local]), ok(local.1));
        assert_eq!(of("windows", &[home]), why("%LocalAppData% is not defined"));
        let nowhere = "neither $XDG_DATA_HOME nor $HOME are defined";
        assert_eq!(of("linux", &[]), why(nowhere));
    }
}
