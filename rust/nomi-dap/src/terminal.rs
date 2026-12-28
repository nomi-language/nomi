//! Where a program's input and output go: the debug console, which has no
//! input, or a terminal that the client opens (internal/dap/terminal.go).
//!
//! The client runs `<this binary> dap-terminal <socket>` in the terminal
//! ([`carry`]). That connects back over a Unix socket and copies the
//! terminal's input to the program, and the program's output to the terminal.
//! Windows has Unix sockets, but Rust's standard library has none there, so a
//! server on Windows needs another way to connect the two.

use std::fs::DirBuilder;
use std::io::{ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nomi_vm::{Sink, Standard};
use serde_json::json;

use crate::client::{Client, Requests};

/// The word that has this binary carry a terminal to a session.
pub const COMMAND: &str = "dap-terminal";

/// How long a launch waits for the terminal to connect.
const CONNECTS: Duration = Duration::from_secs(15);

/// The longest path of a temporary directory that leaves room for the
/// socket's own name in a socket's address.
const LONGEST: usize = 60;

const NO_INPUT: &str = "The program reads standard input, which the debug console cannot supply, so it reads end of input. To type into it, launch with \"console\": \"integratedTerminal\".\n";

/// A program's streams.
pub enum Streams {
    Console(Arc<Client>),
    Terminal(UnixStream),
}

impl Streams {
    /// The program's input. A read that has nothing yet says so, and the
    /// program waits without holding the session up.
    pub fn input(&self) -> std::io::Result<Box<dyn Read + Send>> {
        let terminal = match self {
            Streams::Console(client) => {
                return Ok(Box::new(NoInput {
                    client: client.clone(),
                    told: false,
                }))
            }
            Streams::Terminal(terminal) => terminal,
        };
        let (sends, came) = channel();
        let mut from = terminal.try_clone()?;
        std::thread::Builder::new().spawn(move || {
            let mut chunk = [0; 4096];
            while let Ok(count @ 1..) = from.read(&mut chunk) {
                if sends.send(chunk[..count].to_vec()).is_err() {
                    return;
                }
            }
        })?;
        Ok(Box::new(Typed {
            came,
            left: Vec::new(),
        }))
    }

    pub fn output(&self) -> std::io::Result<Sink> {
        Ok(match self {
            Streams::Console(client) => {
                let client = client.clone();
                Box::new(move |on, octets| {
                    let category = match on {
                        Standard::Output => "stdout",
                        Standard::Error => "stderr",
                    };
                    client.output(category, &String::from_utf8_lossy(octets));
                })
            }
            Streams::Terminal(terminal) => {
                let mut to = terminal.try_clone()?;
                // Output that a closed terminal does not take is not the
                // program's failure.
                Box::new(move |_, octets| _ = to.write_all(octets))
            }
        })
    }

    /// Ends the terminal's connection, which ends what runs in it.
    pub fn close(&self) {
        if let Streams::Terminal(terminal) = self {
            // macOS refuses to end both at once when one has ended, as the
            // input has once the user ends it.
            _ = terminal.shutdown(Shutdown::Write);
            _ = terminal.shutdown(Shutdown::Read);
        }
    }
}

/// The input of a program whose output is in the debug console, which cannot
/// type: it is over, and the first read says so.
struct NoInput {
    client: Arc<Client>,
    told: bool,
}

impl Read for NoInput {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        if !std::mem::replace(&mut self.told, true) {
            self.client.output("console", NO_INPUT);
        }
        Ok(0)
    }
}

/// What is typed in a terminal, which another thread reads.
struct Typed {
    came: Receiver<Vec<u8>>,
    left: Vec<u8>,
}

impl Read for Typed {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        if self.left.is_empty() {
            match self.came.try_recv() {
                Ok(chunk) => self.left = chunk,
                Err(TryRecvError::Disconnected) => return Ok(0),
                Err(TryRecvError::Empty) => return Err(ErrorKind::WouldBlock.into()),
            }
        }
        let count = self.left.len().min(to.len());
        to[..count].copy_from_slice(&self.left[..count]);
        self.left.drain(..count);
        Ok(count)
    }
}

/// Has the client open a terminal of `kind` ("integrated" or "external") in
/// the directory `cwd`, and waits for it to connect.
pub fn open(
    client: &Client,
    requests: &mut Requests,
    kind: &str,
    title: &str,
    cwd: &str,
) -> Result<UnixStream, String> {
    let said = |why: std::io::Error| why.to_string();
    let dir = own_directory().map_err(said)?;
    let connected = (|| {
        let socket = dir.join("terminal.sock");
        let listener = UnixListener::bind(&socket).map_err(said)?;
        listener.set_nonblocking(true).map_err(said)?;
        let binary = std::env::current_exe().map_err(said)?;
        let args = [
            binary.display().to_string(),
            COMMAND.to_string(),
            socket.display().to_string(),
        ];
        let asked = client.ask(
            "runInTerminal",
            json!({"kind": kind, "title": title, "cwd": cwd, "args": args}),
        );
        requests.answer(asked)?;
        let by = Instant::now() + CONNECTS;
        loop {
            match listener.accept() {
                Ok((terminal, _)) => {
                    terminal.set_nonblocking(false).map_err(said)?;
                    return Ok(terminal);
                }
                Err(why) if why.kind() != ErrorKind::WouldBlock => return Err(said(why)),
                Err(_) if Instant::now() > by => {
                    let within = CONNECTS.as_secs();
                    return Err(format!("the terminal did not connect within {within}s"));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    })();
    _ = std::fs::remove_dir_all(&dir);
    connected
}

/// A new directory that only this user reads.
fn own_directory() -> std::io::Result<PathBuf> {
    let mut within = std::env::temp_dir();
    let short = PathBuf::from("/tmp");
    if within.as_os_str().len() > LONGEST && short.is_dir() {
        within = short;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.unwrap_or_default().as_nanos();
    let dir = within.join(format!("nomi-dap-{}-{now}", std::process::id()));
    DirBuilder::new().mode(0o700).create(&dir)?;
    Ok(dir)
}

/// Carries this process's input to the session at `socket`, and the program's
/// output to this process's, until the program ends.
pub fn carry(socket: &str) -> std::io::Result<()> {
    let mut from = UnixStream::connect(socket)?;
    let mut to = from.try_clone()?;
    // This one is left behind when the program ends first.
    std::thread::Builder::new().spawn(move || {
        let mut typed = std::io::stdin().lock();
        _ = copy(&mut typed, &mut to);
        _ = to.shutdown(Shutdown::Write);
    })?;
    // The session's end can reset the connection.
    _ = copy(&mut from, &mut std::io::stdout().lock());
    Ok(())
}

/// Copies each piece as it comes.
fn copy(from: &mut impl Read, to: &mut impl Write) -> std::io::Result<()> {
    let mut chunk = [0; 4096];
    loop {
        let count = from.read(&mut chunk)?;
        if count == 0 {
            return Ok(());
        }
        to.write_all(&chunk[..count])?;
        to.flush()?;
    }
}
