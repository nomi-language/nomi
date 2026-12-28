//! What the machine is: std's `system/host`, `terminal/host` and
//! `signals/host`, and the zone it is set to (internal/stdsystem,
//! internal/stdterminal, internal/stdcalendar).
//!
//! The machine's name and its users are those of a Unix system. Nothing here
//! reads the size or the mode of a terminal, so what needs one is unsupported.

use std::io::ErrorKind;

use nomi_num::Int;
use nomi_rt::{Halt, Value};
use nomi_text::quote::quote;
use nomi_zones::civil::Offset;
use nomi_zones::Zone;

use crate::connection::wall_clock;
use crate::io_error::{reply, Did, IoError};
use crate::path;
use crate::value::{Answer, Tried};
use crate::{argument, Acting, Context, Got, Pure, Reply};

/// The operating system, as Go names it.
fn os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        os => os,
    }
}

/// The processor, as Go names it.
fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        "x86" => "386",
        "loongarch64" => "loong64",
        "powerpc64" => "ppc64",
        arch => arch,
    }
}

fn cpu_count() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

/// A variable that is set and not empty.
fn variable(name: &str) -> Result<Option<String>, Halt> {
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

fn home(variable: Variables) -> Place {
    Ok(variable("HOME")?.ok_or_else(|| "$HOME is not defined".to_owned()))
}

/// Where files of one kind go: on a Mac under the home directory, and
/// elsewhere where a variable says, or under the home directory.
struct Kind {
    mac: &'static str,
    xdg: &'static str,
    other: &'static str,
}

const CACHE: Kind = Kind {
    mac: "Library/Caches",
    xdg: "XDG_CACHE_HOME",
    other: ".cache",
};
const CONFIG: Kind = Kind {
    mac: "Library/Application Support",
    xdg: "XDG_CONFIG_HOME",
    other: ".config",
};
const DATA: Kind = Kind {
    mac: "Library/Application Support",
    xdg: "XDG_DATA_HOME",
    other: ".local/share",
};

fn place(of: &Kind, os: &str, variable: Variables) -> Place {
    if os == "darwin" {
        return Ok(home(variable)?.map(|home| format!("{home}/{}", of.mac)));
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
    if !cfg!(unix) {
        let what = format!("{operation} on this operating system");
        return Err(Halt::unsupported(what));
    }
    let found = found?;
    let unavailable = |why: String| vec!["Unavailable".into(), operation.to_owned(), why];
    Ok(Tried(found.map_err(unavailable)).answer())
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
            let error = said(&error.into());
            Err(format!("user: lookup userid {id}: {error}"))
        }
    })
}

#[cfg(not(unix))]
fn user() -> Told<Vec<String>> {
    Err(Halt::unsupported("system.user on this operating system"))
}

/// The name the kernel has for the machine.
#[cfg(unix)]
fn hostname() -> Place {
    let machine = rustix::system::uname();
    let name = machine.nodename().to_str().map(str::to_owned);
    name.map(Ok)
        .map_err(|_| Halt::unsupported("a machine's name that is not UTF-8"))
}

#[cfg(not(unix))]
fn hostname() -> Place {
    Err(Halt::unsupported(
        "system.hostname on this operating system",
    ))
}

fn executable() -> Place {
    let path = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => return Ok(Err(said(&error))),
    };
    let path = path.into_os_string().into_string();
    path.map(Ok)
        .map_err(|_| Halt::unsupported("a path that is not UTF-8"))
}

/// An error of the operating system in Go's words.
fn said(error: &std::io::Error) -> String {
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
/// set to.
fn local_zone() -> Result<Result<String, String>, Halt> {
    if !cfg!(unix) {
        let what = "the zone the machine is set to on this operating system";
        return Err(Halt::unsupported(what));
    }
    match std::env::var("TZ") {
        Ok(tz) => zone_of(&tz, read_link),
        Err(std::env::VarError::NotPresent) => zone_file("/etc/localtime", true, read_link),
        Err(_) => Err(Halt::unsupported("a variable that is not UTF-8")),
    }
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
    /// What readlink says of a file that is no link.
    const EINVAL: i32 = 22;
    let mut at = file.to_owned();
    for _ in 0..16 {
        if let Some(name) = zone_in(&at) {
            return Ok(Ok(name.to_owned()));
        }
        let target = match read_link(&at)? {
            Ok(target) => target,
            Err(error) => {
                return Ok(match error.raw_os_error() {
                    Some(EINVAL) => Err(format!(
                        "{file} is a zone file with no name: it links to no zone in a \
                         zoneinfo directory"
                    )),
                    _ if at == file && missing_is_utc => Ok("UTC".to_owned()),
                    _ if error.kind() == ErrorKind::NotFound => Err(format!("{at} is not there")),
                    _ => Err(format!(
                        "{at} cannot be read: readlink {at}: {}",
                        said(&error)
                    )),
                })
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

/// Whether the environment wants color, unless it does not say (`ColorChosen`
/// in rt/color.go).
fn color() -> Result<Option<bool>, Halt> {
    let lower = |name| Ok::<_, Halt>(variable(name)?.unwrap_or_default().to_lowercase());
    Ok(match &lower("NOMI_COLOR")?[..] {
        "always" | "1" | "true" | "yes" | "force" => Some(true),
        "never" | "0" | "false" | "no" => Some(false),
        _ if variable("NO_COLOR")?.is_some() || lower("TERM")? == "dumb" => Some(false),
        _ if variable("CLICOLOR_FORCE")?.is_some() => Some(true),
        _ => None,
    })
}

/// Refuses what only a terminal can do.
fn needs_terminal(cx: &dyn Context, operation: &'static str) -> Result<Reply, Halt> {
    if cx.terminal(0) == Some(true) {
        return Err(Halt::unsupported("the mode of a terminal"));
    }
    let error = IoError::other(operation, "<stdin>", "ENOTTY");
    reply(Err::<(), _>(error))
}

/// `terminal/host.read_byte`: the next byte of standard input, or -2 at its
/// end. Input that a capture or a test gives has none.
fn read_byte(cx: &mut dyn Context) -> Result<Did<i64>, Halt> {
    if cx.terminal(0).is_none() {
        return Ok(Ok(-2));
    }
    Ok(match cx.read_chunk(1)? {
        Got::Octets(octets) => Ok(octets.first().map_or(-2, |&b| b.into())),
        Got::End => Ok(-2),
        Got::Failed(error) => Err(IoError::Made(error)),
        Got::Ask | Got::Later => return Err(Halt::unsupported("a byte that is yet to come")),
    })
}

/// Why the operating system sends a program none of the signals of
/// `std::signals`, unless it does (rt/signals_other.go).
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
/// the standard library for it traps. Go has 3 there (`os.Getpid`).
pub(crate) fn process_id() -> u32 {
    match cfg!(target_family = "wasm") {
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
        "system/host.executable" => |_| fact("system.executable", executable()),
        "system/host.user" => |_| fact("system.user", user()),
        "system/host.home_dir" => |_| fact("system.home_dir", home(&variable)),
        "system/host.cache_dir" => |_| fact("system.cache_dir", place(&CACHE, os(), &variable)),
        "system/host.config_dir" => |_| fact("system.config_dir", place(&CONFIG, os(), &variable)),
        "system/host.data_dir" => |_| {
            let dir = place(&DATA, os(), &variable)?;
            fact("system.data_dir", Ok(dir.map(|dir| path::clean(&dir))))
        },
        // This engine is in no release.
        "system/host.nomi_release" => |_| Ok(None::<String>.answer()),
        "calendar.local_zone_raw" => |_| Ok(Tried(local_zone()?).answer()),
        "signals/host.unsupported" => |_| Ok(no_signals().answer()),
        // Nothing here puts a terminal in a mode to leave.
        "terminal/host.leave_raw" => |_| Ok(Value::Unit),
        _ => return None,
    };
    Some(host)
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "io.stream_is_terminal?" => |cx, a| {
            let terminal = cx.terminal(argument(a, 0)?) == Some(true);
            Ok(Reply::Value(terminal.answer()))
        },
        // What a value holds goes with the last that names it, so there are no
        // cycles of a collector and no pauses.
        "system/host.runtime" => |cx, _| {
            let (live, started) = cx.tasks();
            let counts = [live, started, 0, 0].map(|n| Int::from(n as i64));
            let [live, started, cycles, pauses] = counts;
            Ok(Reply::Value((live, started, cycles, pauses).answer()))
        },
        "terminal/host.size" => |cx, a| {
            if cx.terminal(argument(a, 0)?) == Some(true) {
                return Err(Halt::unsupported("the size of a terminal"));
            }
            Ok(Reply::Value((Int::ZERO, Int::ZERO).answer()))
        },
        "terminal/host.supports_color?" => |cx, a| {
            let color = match cx.terminal(argument(a, 0)?) {
                None => false,
                Some(terminal) => color()?.unwrap_or(terminal),
            };
            Ok(Reply::Value(color.answer()))
        },
        "terminal/host.read_password" => |cx, _| needs_terminal(cx, "read_password"),
        "terminal/host.enter_raw" => |cx, _| needs_terminal(cx, "raw_mode"),
        "terminal/host.read_byte" => |cx, _| {
            let byte = read_byte(cx)?;
            reply(byte)
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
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

    fn links(at: &str) -> ReadLink {
        let error = |code| Ok(Err(std::io::Error::from_raw_os_error(code)));
        match at {
            "/etc/a" => Ok(Ok("../x/zoneinfo/posix/Europe/Oslo".into())),
            "/etc/plain" => error(22),
            "/etc/shut" => error(13),
            "/etc/round" => Ok(Ok("round".into())),
            _ => error(2),
        }
    }

    /// `TestZoneFromTZ` and `TestZoneFromFile` in internal/stdcalendar.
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
        assert_eq!(
            of("/etc/shut"),
            why("/etc/shut cannot be read: readlink /etc/shut: permission denied")
        );
        assert_eq!(
            of("/etc/round"),
            why("/etc/round is a chain of more than 16 links")
        );
        let missing = zone_file("/etc/none", true, links);
        assert_eq!(missing.ok(), Some(ok("UTC")));
    }

    /// `os.UserCacheDir` and `dataDir` in internal/stdsystem.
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
        let nowhere = "neither $XDG_DATA_HOME nor $HOME are defined";
        assert_eq!(of("linux", &[]), why(nowhere));
    }
}
