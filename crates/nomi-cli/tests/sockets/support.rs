//! A program that runs, and the ends of a connection that a test holds.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread::{spawn, JoinHandle};
use std::time::Duration;

/// How long anything that a test waits for may take.
pub const BOUND: Duration = Duration::from_secs(60);

/// A certificate for this machine and its key, which nobody trusts. It is in the
/// directory of every program as `own.pem`.
pub const OWN: &str = include_str!("../../../nomi-vm/tests/parking/own.pem");

/// A command that runs a program, which is killed if the test ends before it.
pub struct Program {
    child: Child,
    lines: Receiver<String>,
    errors: Option<JoinHandle<Vec<u8>>>,
}

impl Program {
    /// Runs a program that is written to a file of that name.
    pub fn run(name: &str, program: &str) -> Program {
        Program::start(command("run", name, program))
    }

    pub fn start(mut command: Command) -> Program {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut err = child.stderr.take().unwrap();
        let (told, lines) = channel();
        spawn(move || loop {
            let mut line = Vec::new();
            match out.read_until(b'\n', &mut line) {
                Ok(1..) if told.send(text(&line)).is_ok() => {}
                _ => return,
            }
        });
        let errors = spawn(move || {
            let mut all = Vec::new();
            let _ = err.read_to_end(&mut all);
            all
        });
        Program {
            child,
            lines,
            errors: Some(errors),
        }
    }

    /// The next line that it prints, without its end.
    pub fn line(&mut self) -> String {
        match self.next() {
            Some(line) => line.trim_end_matches('\n').to_owned(),
            None => {
                let errors = self.errors.take().unwrap().join().unwrap();
                panic!("the program ended: {}", text(&errors))
            }
        }
    }

    fn next(&mut self) -> Option<String> {
        match self.lines.recv_timeout(BOUND) {
            Ok(line) => Some(line),
            Err(RecvTimeoutError::Disconnected) => None,
            Err(RecvTimeoutError::Timeout) => panic!("the program says nothing and goes on"),
        }
    }

    /// Sends it a signal, whose name has no `SIG`.
    #[cfg(unix)]
    pub fn signal(&self, name: &str) {
        let id = self.child.id().to_string();
        let sent = Command::new("kill").args(["-s", name, &id]).status();
        assert!(sent.unwrap().success());
    }

    /// What it still prints, once it has ended.
    pub fn end(mut self) -> Output {
        let stdout: String = std::iter::from_fn(|| self.next()).collect();
        Output {
            stdout: stdout.into(),
            stderr: self.errors.take().unwrap().join().unwrap(),
            status: self.child.wait().unwrap(),
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The command of `nomi-rs` that has a program, which is written to a file of
/// that name.
pub fn command(command: &str, name: &str, program: &str) -> Command {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sockets");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    std::fs::write(&file, program).unwrap();
    // Another test may read it meanwhile.
    let own = dir.join("own.pem");
    if std::fs::read(&own).ok().as_deref() != Some(OWN.as_bytes()) {
        let new = dir.join(format!("{name}.pem"));
        std::fs::write(&new, OWN).unwrap();
        std::fs::rename(new, own).unwrap();
    }
    let mut run = Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
    run.arg(command).arg(file).current_dir(dir);
    run.env("NOMI_ARTIFACT_CACHE", "off");
    run
}

/// An empty directory whose path is short enough for that of a Unix socket, with
/// `/` between its names, as a program can have it in a String.
pub fn short_dir(name: &str) -> String {
    let name = format!("nomi-{}-{name}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_str().unwrap().replace('\\', "/")
}

/// Runs a command on a program until it ends.
pub fn nomi(command: &str, name: &str, program: &str) -> Output {
    Program::start(self::command(command, name, program)).end()
}

/// What a program prints, which must succeed.
#[track_caller]
pub fn says(name: &str, program: &str) -> String {
    let ran = nomi("run", name, program);
    assert!(ran.status.success(), "{ran:?}");
    text(&ran.stdout)
}

/// Requires a program to print this and to succeed.
#[track_caller]
pub fn prints(name: &str, program: &str, want: &str) {
    assert_eq!(says(name, program), want);
}

pub fn text(octets: &[u8]) -> String {
    String::from_utf8_lossy(octets).into_owned()
}

/// One end of a connection, which a test reads and writes itself.
pub struct Wire(BufReader<TcpStream>);

/// A message of HTTP as it came.
#[derive(Debug)]
pub struct Message {
    /// Its first line and its headers, with the empty line after them.
    pub head: String,
    /// Its body, the sizes of its chunks included.
    pub body: String,
}

impl Message {
    /// The values of a header, whose name may be written in any case.
    pub fn values(&self, name: &str) -> Vec<&str> {
        let named = |line: &&str| {
            let found = line.split_once(':');
            found.is_some_and(|(is, _)| is.eq_ignore_ascii_case(name))
        };
        let lines = self.head.lines().skip(1).filter(named);
        lines.map(|line| line[name.len() + 1..].trim()).collect()
    }

    /// Its first line.
    pub fn line(&self) -> &str {
        self.head.lines().next().unwrap_or_default()
    }
}

impl Wire {
    pub fn open(at: &str) -> Wire {
        Wire::over(TcpStream::connect(at).unwrap())
    }

    pub fn over(stream: TcpStream) -> Wire {
        stream.set_read_timeout(Some(BOUND)).unwrap();
        stream.set_write_timeout(Some(BOUND)).unwrap();
        Wire(BufReader::new(stream))
    }

    /// Opens a connection and sends this over it.
    pub fn sends(at: &str, octets: impl AsRef<[u8]>) -> Wire {
        let mut wire = Wire::open(at);
        wire.send(octets);
        wire
    }

    pub fn stream(&self) -> &TcpStream {
        self.0.get_ref()
    }

    pub fn send(&mut self, octets: impl AsRef<[u8]>) {
        self.0.get_mut().write_all(octets.as_ref()).unwrap();
    }

    /// Says that nothing more is sent.
    pub fn finish(&self) {
        self.stream().shutdown(Shutdown::Write).unwrap();
    }

    /// The next line with its end. It is empty once the peer has closed, which
    /// Windows does with a reset when a process ends with a connection open.
    pub fn line(&mut self) -> String {
        let mut line = Vec::new();
        if let Err(error) = self.0.read_until(b'\n', &mut line) {
            let reset = error.kind() == std::io::ErrorKind::ConnectionReset;
            assert!(reset && line.is_empty(), "{error} after {:?}", text(&line));
        }
        text(&line)
    }

    pub fn octets(&mut self, count: usize) -> Vec<u8> {
        let mut octets = vec![0; count];
        self.0.read_exact(&mut octets).unwrap();
        octets
    }

    /// Everything until the peer closes, which it may do with a reset.
    pub fn rest(&mut self) -> String {
        let mut rest = Vec::new();
        if let Err(error) = self.0.read_to_end(&mut rest) {
            let reset = error.kind() == std::io::ErrorKind::ConnectionReset;
            assert!(reset, "{error} after {:?}", text(&rest));
        }
        text(&rest)
    }

    /// A head, with the empty line after it.
    pub fn head(&mut self) -> String {
        let mut head = String::new();
        loop {
            let line = self.line();
            head.push_str(&line);
            if line.is_empty() || line == "\r\n" {
                return head;
            }
        }
    }

    /// A whole message, whose body ends as its head says. The answer to a HEAD
    /// is read with [`Wire::head`].
    pub fn message(&mut self) -> Message {
        let mut message = Message {
            head: self.head(),
            body: String::new(),
        };
        let has_none = [" 1", " 204", " 304"]
            .iter()
            .any(|status| message.line().starts_with(&format!("HTTP/1.1{status}")));
        if message.values("transfer-encoding") == ["chunked"] {
            loop {
                let size = self.line();
                let count = usize::from_str_radix(size.trim(), 16).unwrap();
                message.body.push_str(&size);
                if count == 0 {
                    // The trailers end with an empty line, as a head does.
                    message.body.push_str(&self.head());
                    return message;
                }
                message.body.push_str(&text(&self.octets(count + 2)));
            }
        } else if let [length] = message.values("content-length")[..] {
            let length = length.parse().unwrap();
            message.body = text(&self.octets(length));
        } else if message.head.starts_with("HTTP/") && !has_none {
            message.body = self.rest();
        }
        message
    }

    /// Answers a request with a body of text.
    pub fn answer(&mut self, status: &str, headers: &str, body: &str) {
        let length = body.len();
        self.send(format!(
            "HTTP/1.1 {status}\r\nContent-Length: {length}\r\n{headers}\r\n{body}"
        ));
    }
}

/// A listener of the test, which serves each connection on a thread of its own.
/// It ends with the process.
pub struct Peer {
    pub at: String,
    /// How many connections it took.
    taken: Arc<AtomicUsize>,
    /// Whether what serves one failed, which fails the test that has the peer.
    failed: Arc<AtomicBool>,
}

impl Peer {
    /// `serve` is given a connection and how many there were before it.
    pub fn new(serve: impl Fn(&mut Wire, usize) + Send + Sync + 'static) -> Peer {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = door.local_addr().unwrap().to_string();
        let taken = Arc::new(AtomicUsize::new(0));
        let failed = Arc::new(AtomicBool::new(false));
        let (count, fails, serve) = (taken.clone(), failed.clone(), Arc::new(serve));
        spawn(move || {
            for stream in door.incoming() {
                let (number, serve) = (count.fetch_add(1, Ordering::SeqCst), serve.clone());
                let fails = fails.clone();
                spawn(move || {
                    let mut wire = Wire::over(stream.unwrap());
                    let served = AssertUnwindSafe(|| serve(&mut wire, number));
                    if catch_unwind(served).is_err() {
                        fails.store(true, Ordering::SeqCst);
                    }
                });
            }
        });
        Peer { at, taken, failed }
    }

    /// One that answers each request of HTTP, one after another on a connection.
    pub fn answers(answer: impl Fn(&mut Wire, Message) + Send + Sync + 'static) -> Peer {
        Peer::new(move |wire, _| loop {
            let request = wire.message();
            if request.head.is_empty() {
                return;
            }
            answer(wire, request);
        })
    }

    pub fn taken(&self) -> usize {
        self.taken.load(Ordering::SeqCst)
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        let failed = self.failed.load(Ordering::SeqCst);
        assert!(!failed || std::thread::panicking(), "the peer failed");
    }
}

/// What is sent on a channel, or nothing in time.
#[track_caller]
pub fn soon<T>(told: &Receiver<T>) -> T {
    told.recv_timeout(BOUND).expect("nothing was told in time")
}
