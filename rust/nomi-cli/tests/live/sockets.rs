//! Sockets that a program is started with, as a service manager starts one
//! (cmd/nomi/inherited_sockets_test.go).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::os::fd::OwnedFd;
use std::process::{Command, Stdio};

use rustix::process::Signal;

use crate::child::{directory, settled, Child, LONGEST};

const SERVES: &str = r#"import std::io.{self, Reader, Writer}
import std::net.{self, Connection, Listener}
import std::udp.{self, Socket}

fn count<T>(found: Result<List<T>, net.Error>) -> String
    found |> Result.map(List.length) |> Debug.inspect()
end

fn main()
    listeners = must net.inherited_listeners()
    io.print("listeners ${List.length(listeners)} web ${count(net.inherited_listeners(name: Some("web")))} stats ${count(net.inherited_listeners(name: Some("stats")))}")
    io.print("sockets ${count(udp.inherited_sockets())} stats ${count(udp.inherited_sockets(name: Some("stats")))}")

    listener = must List.first(listeners)
    conn = must Listener.accept(listener)
    line = must Reader.read_line(Connection.reader(conn)) |> Option.with_default("")
    _ = Writer.write_text(Connection.writer(conn), "echo ${line}\n")
    Connection.close(conn)

    socket = must List.first(must udp.inherited_sockets())
    (data, from) = must Socket.receive(socket)
    must Socket.send_to(socket, data, from)

    Listener.close(listener)
    again = must List.first(must net.inherited_listeners())
    io.print("again ${Listener.address(again) == Listener.address(listener)} ${Listener.accept(again) |> Result.map(fn _ -> "accepted")}")
end
"#;

const SERVES_HTTP: &str = r#"import std::http.{self, Body, Request, Response, Server}
import std::net

struct App
    web: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{web: Startup.scope(startup)})
end

fn show(request: Request) -> Response
    Response{body: Body.Text("inherited ${request.url.path}")}
end

fn main()
    inherited = must List.first(must net.inherited_listeners(name: Some("web")))
    listener = must http.listen(Server{listener: Some(inherited)})
    http.serve(listener, show, App.web)
end
"#;

/// Starts `run` of a program with `tcp` as its descriptor 3 and `udp` as 4,
/// which the shell makes of its own input and errors. LISTEN_PID is the shell's
/// own, whose place the command takes.
fn activated(name: &str, program: &str, tcp: TcpListener, udp: Option<UdpSocket>) -> Child {
    let dir = directory(name, &[("main.nomi", program)]);
    let (count, names) = match udp {
        Some(_) => ("2", "web:stats"),
        None => ("1", "web"),
    };
    let more = if udp.is_some() { "4<&2" } else { "" };
    let line = format!(r#"LISTEN_PID=$$ exec "$0" run main.nomi 3<&0 {more} 0</dev/null 2>&1"#);
    let mut shell = Command::new("/bin/sh");
    shell.args(["-c", &line, env!("CARGO_BIN_EXE_nomi-rs")]);
    let mut shell = settled(shell, &dir);
    shell.env("LISTEN_FDS", count).env("LISTEN_FDNAMES", names);
    shell.stdin(OwnedFd::from(tcp)).stdout(Stdio::piped());
    if let Some(udp) = udp {
        shell.stderr(OwnedFd::from(udp));
    }
    Child::of(shell)
}

/// It finds each by its kind and by its name. A second call answers the same
/// listener, which is closed when the first is.
#[test]
fn a_program_serves_the_sockets_it_is_started_with() {
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    let (to, to_udp) = (tcp.local_addr().unwrap(), udp.local_addr().unwrap());
    let mut child = activated("sockets", SERVES, tcp, Some(udp));
    child.says("listeners 1 web Ok(1) stats Ok(0)");
    child.says("sockets Ok(1) stats Ok(1)");

    let mut caller = TcpStream::connect(to).unwrap();
    caller.set_read_timeout(Some(LONGEST)).unwrap();
    caller.write_all(b"ping\n").unwrap();
    let mut reply = String::new();
    BufReader::new(caller).read_line(&mut reply).unwrap();
    assert_eq!(reply, "echo ping\n");

    let caller = UdpSocket::bind("127.0.0.1:0").unwrap();
    caller.set_read_timeout(Some(LONGEST)).unwrap();
    caller.send_to(b"datagram", to_udp).unwrap();
    let mut reply = [0; 64];
    let count = caller.recv(&mut reply).unwrap();
    assert_eq!(&reply[..count], b"datagram");

    child.says("again True Err(the connection is closed)");
    child.exits(0);
}

/// A stop shuts the server down, as it does one that bound its own address.
#[test]
fn a_server_serves_a_listener_it_is_started_with() {
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let to = tcp.local_addr().unwrap();
    let child = activated("server", SERVES_HTTP, tcp, None);
    let mut caller = TcpStream::connect(to).unwrap();
    caller.set_read_timeout(Some(LONGEST)).unwrap();
    let request = b"GET /hello HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";
    caller.write_all(request).unwrap();
    let mut answer = String::new();
    caller.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
    assert!(answer.ends_with("inherited /hello"), "{answer}");
    child.send(Signal::TERM);
    child.exits(143);
}
