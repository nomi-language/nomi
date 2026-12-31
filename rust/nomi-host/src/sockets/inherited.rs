//! The sockets a service manager starts a program with: systemd's socket
//! activation (`inheritedSockets` in internal/stdhttp/netconn.go). They are
//! taken at the first call that asks for any, once for the process, and a
//! descriptor that is neither a listener for streams nor a socket for datagrams
//! stays open and in no list.
//!
//! `listenfd` makes a socket of a descriptor, which no safe call of the standard
//! library does.

use std::env;
use std::io::Result;
use std::sync::OnceLock;

use listenfd::ListenFd;
use nomi_rt::Shared;

use super::{listener, watched, Address, Conn, Door, Listener, Probes, Socket};
use crate::connection::Wire;
use crate::poller::{TcpListener, UdpSocket, UnixDatagram, UnixListener};
use crate::system::process_id;

/// Those of one call of `http/host`, in the order they were passed.
pub(super) trait Kind: Sized {
    fn of(taken: &Taken) -> Option<Self>;
}

impl Kind for Shared<Listener> {
    fn of(taken: &Taken) -> Option<Self> {
        match taken {
            Taken::Listener(listener) => Some(listener.clone()),
            Taken::Datagrams(_) => None,
        }
    }
}

impl Kind for Shared<Conn> {
    fn of(taken: &Taken) -> Option<Self> {
        match taken {
            Taken::Datagrams(conn) => Some(conn.clone()),
            Taken::Listener(_) => None,
        }
    }
}

pub(super) enum Taken {
    Listener(Shared<Listener>),
    Datagrams(Shared<Conn>),
}

/// The sockets of a kind, those with a name when one is given, or what is wrong
/// with how the environment tells of them.
pub(super) fn all<K: Kind>(name: Option<&str>) -> std::result::Result<Vec<K>, String> {
    static TAKEN: OnceLock<std::result::Result<Vec<(String, Taken)>, String>> = OnceLock::new();
    let every = TAKEN.get_or_init(take).as_ref().map_err(String::clone)?;
    let named = every
        .iter()
        .filter(|one| name.is_none_or(|name| one.0 == name));
    Ok(named.filter_map(|one| K::of(&one.1)).collect())
}

fn take() -> std::result::Result<Vec<(String, Taken)>, String> {
    let names = names(|name| env::var(name).unwrap_or_default(), process_id())?;
    if names.is_empty() {
        return Ok(Vec::new());
    }
    // `listenfd` takes its variables away, and reads one more that Go does not
    // know. The program still finds them all.
    let kept =
        ["LISTEN_PID", "LISTEN_FDS", "LISTEN_FDS_FIRST_FD"].map(|name| (name, env::var_os(name)));
    env::remove_var("LISTEN_FDS_FIRST_FD");
    let mut from = ListenFd::from_env();
    for (name, value) in kept {
        if let Some(value) = value {
            env::set_var(name, value);
        }
    }
    let every = names.into_iter().enumerate();
    Ok(every
        .filter_map(|(at, name)| Some((name, taken(&mut from, at)?)))
        .collect())
}

/// The descriptor at a place, when it is a socket of either kind.
fn taken(from: &mut ListenFd, at: usize) -> Option<Taken> {
    let door = |socket: Result<(Socket, Address)>| {
        let (socket, address) = socket.ok()?;
        let door = Door::over(socket, address, None, Probes::USUAL);
        Some(Taken::Listener(listener(door, None)))
    };
    if let Ok(Some(socket)) = from.take_tcp_listener(at) {
        return door(socket.local_addr().and_then(|at| {
            let socket = Socket::Tcp(watched(socket, TcpListener::from_std)?);
            Ok((socket, Address::Inet(at)))
        }));
    }
    if let Ok(Some(socket)) = from.take_unix_listener(at) {
        return door(socket.local_addr().and_then(|at| {
            let socket = Socket::Unix(watched(socket, UnixListener::from_std)?);
            Ok((socket, Address::unix(at.as_pathname())))
        }));
    }
    let wire = match from.take_udp_socket(at) {
        Ok(Some(socket)) => watched(socket, UdpSocket::from_std).map(Wire::Udp),
        _ => {
            let socket = from.take_unix_datagram(at).ok()??;
            watched(socket, UnixDatagram::from_std).map(Wire::Datagrams)
        }
    };
    Some(Taken::Datagrams(Conn::of(wire.ok()?)))
}

/// The name of each descriptor the environment passes to this process, which is
/// "unknown" when it gives none.
fn names(variable: impl Fn(&str) -> String, id: u32) -> std::result::Result<Vec<String>, String> {
    let whose = variable("LISTEN_PID");
    if whose.is_empty() {
        return Ok(Vec::new());
    }
    match whose.parse::<i64>() {
        Err(_) => return Err(format!("LISTEN_PID is not a process id: {whose}")),
        Ok(whose) if whose != i64::from(id) => return Ok(Vec::new()),
        Ok(_) => {}
    }
    let count = variable("LISTEN_FDS");
    // No system gives a process as many descriptors as this.
    let read = count.parse::<usize>().ok().filter(|&count| count < 1 << 24);
    let read = read.ok_or_else(|| format!("LISTEN_FDS is not a count: {count}"))?;
    let given = variable("LISTEN_FDNAMES");
    if given.is_empty() {
        return Ok(vec!["unknown".to_owned(); read]);
    }
    let names: Vec<String> = given.split(':').map(str::to_owned).collect();
    match names.len() {
        many if many == read => Ok(names),
        many => Err(format!(
            "LISTEN_FDNAMES names {many} descriptors and LISTEN_FDS passes {read}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, TcpStream, UdpSocket};
    use std::os::fd::OwnedFd;
    use std::process::{Command, Stdio};

    use nomi_rt::Value;

    use super::*;
    use crate::testing::{shown, Caller};
    use crate::value::Answer;

    #[test]
    fn the_environment_names_what_it_passes() {
        let read = |given: &[(&str, &str)]| {
            let of = |name: &str| given.iter().find(|one| one.0 == name);
            names(
                |name| of(name).map_or(String::new(), |one| one.1.into()),
                42,
            )
        };
        let (own, two) = (("LISTEN_PID", "42"), ("LISTEN_FDS", "2"));
        assert_eq!(read(&[]), Ok(vec![]));
        assert_eq!(read(&[("LISTEN_PID", "7"), two]), Ok(vec![]));
        assert_eq!(read(&[own, two]), Ok(vec!["unknown".into(); 2]));
        let named = read(&[own, two, ("LISTEN_FDNAMES", "web:stats")]);
        assert_eq!(named, Ok(vec!["web".into(), "stats".into()]));
        let wrong = |given: &[(&str, &str)]| read(given).unwrap_err();
        assert_eq!(wrong(&[own]), "LISTEN_FDS is not a count: ");
        let nobody = wrong(&[("LISTEN_PID", "me"), two]);
        assert_eq!(nobody, "LISTEN_PID is not a process id: me");
        assert_eq!(
            wrong(&[own, two, ("LISTEN_FDNAMES", "web")]),
            "LISTEN_FDNAMES names 1 descriptors and LISTEN_FDS passes 2"
        );
    }

    /// What `a_process_takes_the_sockets_it_is_started_with` runs in a process of
    /// its own, whose descriptors 3 and 4 are sockets and whose 5 is not one.
    #[test]
    #[ignore = "it is run by another test"]
    fn activated() {
        let mut cx = Caller::default();
        let none = None::<&str>.answer();
        let listed = |cx: &mut Caller, what: &str, name: &Value| {
            let name = std::slice::from_ref(name);
            match cx.must(&format!("http/host.inherited_{what}"), name) {
                Value::List(items) => items.iter().cloned().collect::<Vec<Value>>(),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            listed(&mut cx, "listeners", &Some("stats").answer()).len(),
            0
        );
        assert_eq!(listed(&mut cx, "listeners", &Some("web").answer()).len(), 1);
        assert_eq!(listed(&mut cx, "sockets", &Some("stats").answer()).len(), 1);
        assert_eq!(listed(&mut cx, "sockets", &Some("file").answer()).len(), 0);
        assert_eq!(env::var("LISTEN_FDS").as_deref(), Ok("3"));

        let listener = listed(&mut cx, "listeners", &none);
        let accepted = cx.must("http/host.net_accept", &listener);
        let writer = cx.call("http/host.conn_writer", &[accepted]);
        cx.must("io.Writer.write_text", &[writer, "ping".answer()]);
        let socket = listed(&mut cx, "sockets", &none).remove(0);
        let got = cx.call("http/host.udp_receive", &[socket, 64_i64.answer()]);
        println!("received {}", shown(&got));

        cx.call("http/host.net_listener_close", &listener);
        let again = listed(&mut cx, "listeners", &none);
        let closed = cx.call("http/host.net_accept", &again);
        println!("again {}", shown(&closed));
    }

    #[test]
    fn a_process_takes_the_sockets_it_is_started_with() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let datagrams = UdpSocket::bind("127.0.0.1:0").unwrap();
        let (to, at) = (
            listener.local_addr().unwrap(),
            datagrams.local_addr().unwrap(),
        );
        // A shell puts them where they belong and becomes the process, whose
        // number it has.
        let script = r#"exec 3<&0 4<&1 5</dev/null 0</dev/null 1>&2; LISTEN_PID=$$ exec "$0" "$@""#;
        let test = "sockets::inherited::tests::activated";
        let child = Command::new("/bin/sh")
            .args(["-c", script])
            .arg(env::current_exe().unwrap())
            .args(["--ignored", "--exact", "--nocapture", test])
            .envs([("LISTEN_FDS", "3"), ("LISTEN_FDNAMES", "web:stats:file")])
            .stdin(OwnedFd::from(listener))
            .stdout(OwnedFd::from(datagrams))
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut conn = TcpStream::connect(to).unwrap();
        let limit = Some(std::time::Duration::from_secs(30));
        conn.set_read_timeout(limit).unwrap();
        UdpSocket::bind("127.0.0.1:0")
            .and_then(|from| from.send_to(b"datagram", at))
            .unwrap();
        let mut got = [0; 4];
        std::io::Read::read_exact(&mut conn, &mut got).unwrap();
        assert_eq!(&got, b"ping");
        let done = child.wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{said}");
        let datagram = format!("received ({:?}, true", b"datagram");
        assert!(said.contains(&datagram), "{said}");
        assert!(
            said.contains("again Err(") && said.contains("Closed"),
            "{said}"
        );
    }
}
