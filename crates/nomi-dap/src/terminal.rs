//! Where a program's input and output go: the debug console, which has no
//! input, or a terminal that the client opens.
//!
//! The client runs `<this binary> dap-terminal <address>` in the terminal
//! ([`carry`]). That connects back to the session (`connection`, which has each
//! system's way to do so) and copies the terminal's input to the program, and
//! the program's output to the terminal. It leaves the terminal in the mode it
//! is in, so a program reads what is typed a line at a time.

use std::io::{ErrorKind, Read, Write};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nomi_vm::{Sink, Standard};
use serde_json::json;

use crate::client::{Client, Requests};
use crate::connection::{Listener, Stream, System};

/// The word that has this binary carry a terminal to a session.
pub const COMMAND: &str = "dap-terminal";

/// How long a launch waits for the terminal to connect.
const CONNECTS: Duration = Duration::from_secs(15);

const NO_INPUT: &str = "The program reads standard input, which the debug console cannot supply, so it reads end of input. To type into it, launch with \"console\": \"integratedTerminal\".\n";

/// A program's streams.
pub enum Streams {
    Console(Arc<Client>),
    Terminal(Box<dyn Stream>),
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
                // What a program that reads no more leaves is read all the
                // same: a connection that closes over unread input can lose
                // the output that the terminal has not read.
                _ = sends.send(chunk[..count].to_vec());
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

    /// Ends the program's output, which ends what runs in the terminal, and so
    /// the input.
    pub fn close(&self) {
        if let Streams::Terminal(terminal) = self {
            _ = terminal.finish();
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
) -> Result<Box<dyn Stream>, String> {
    let said = |why: std::io::Error| why.to_string();
    let mut listener = System::new().map_err(said)?;
    let binary = std::env::current_exe().map_err(said)?;
    let args = [
        binary.display().to_string(),
        COMMAND.to_string(),
        listener.address(),
    ];
    let asked = client.ask(
        "runInTerminal",
        json!({"kind": kind, "title": title, "cwd": cwd, "args": args}),
    );
    requests.answer(asked)?;
    connected(&mut listener, CONNECTS)
}

/// The terminal, which has the time `within` to connect.
fn connected(listener: &mut impl Listener, within: Duration) -> Result<Box<dyn Stream>, String> {
    let by = Instant::now() + within;
    loop {
        if let Some(terminal) = listener.accept().map_err(|why| why.to_string())? {
            return Ok(terminal);
        }
        if Instant::now() > by {
            let within = within.as_secs();
            return Err(format!("the terminal did not connect within {within}s"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Carries this process's input to the session at `address`, and the program's
/// output to this process's, until the program ends.
pub fn carry(address: &str) -> std::io::Result<()> {
    let session = System::connect(address)?;
    carry_between(session, std::io::stdin(), std::io::stdout().lock())
}

fn carry_between(
    mut session: Box<dyn Stream>,
    mut typed: impl Read + Send + 'static,
    mut shown: impl Write,
) -> std::io::Result<()> {
    let mut to = session.try_clone()?;
    // This one is left behind when the program ends first.
    std::thread::Builder::new().spawn(move || {
        _ = copy(&mut typed, &mut to);
        _ = to.finish();
    })?;
    // The session's end can reset the connection.
    _ = copy(&mut session, &mut shown);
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

#[cfg(test)]
mod tests {
    use std::io::{pipe, BufRead, BufReader};
    use std::net::TcpStream;
    use std::thread::{sleep, spawn};

    use super::*;
    use crate::connection::tcp::Loopback;

    /// How long a test waits for what has to happen.
    const WAITS: Duration = Duration::from_secs(20);

    /// A connection to the port of `address` that says `first`.
    fn stranger(address: &str, first: &str) -> TcpStream {
        let (port, _) = address.rsplit_once(':').unwrap();
        let mut stream = TcpStream::connect(port).unwrap();
        stream.set_read_timeout(Some(WAITS)).unwrap();
        stream.write_all(first.as_bytes()).unwrap();
        stream
    }

    /// An address whose secret differs from that of `address` in its last digit.
    fn nearly(address: &str) -> String {
        let (rest, last) = address.split_at(address.len() - 1);
        format!("{rest}{}", if last == "0" { "1" } else { "0" })
    }

    /// What a program reads next, as the engine does.
    fn read(input: &mut dyn Read) -> String {
        let by = Instant::now() + WAITS;
        let mut chunk = [0; 64];
        loop {
            match input.read(&mut chunk) {
                Ok(count) => return String::from_utf8(chunk[..count].to_vec()).unwrap(),
                Err(why) => assert_eq!(why.kind(), ErrorKind::WouldBlock),
            }
            assert!(Instant::now() < by, "the program has nothing to read");
            sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_terminal_is_carried_over_tcp() {
        let mut listener = Loopback::new().unwrap();
        let address = listener.address();
        // These two come first, and hold nothing up.
        let _silent = stranger(&address, "");
        let _short = stranger(&address, "0123");
        let mut wrong = Loopback::connect(&nearly(&address)).unwrap();

        let (typed, mut types) = pipe().unwrap();
        let (shows, shown) = pipe().unwrap();
        let carrier = spawn(move || {
            let session = Loopback::connect(&address).unwrap();
            carry_between(session, typed, shown).unwrap();
        });
        let terminal = connected(&mut listener, WAITS).unwrap();
        drop(listener);
        // The wrong one was not taken for the terminal: nothing comes to it.
        let mut came = Vec::new();
        _ = wrong.read_to_end(&mut came);
        assert_eq!(came, b"");

        let streams = Streams::Terminal(terminal);
        let (mut input, mut output) = (streams.input().unwrap(), streams.output().unwrap());
        let mut shows = BufReader::new(shows);
        let mut line = String::new();
        types.write_all(b"alpha\n").unwrap();
        assert_eq!(read(&mut input), "alpha\n");
        output(Standard::Output, b"got alpha\n");
        shows.read_line(&mut line).unwrap();
        assert_eq!(line, "got alpha\n");

        // The end of the input leaves the output open.
        drop(types);
        assert_eq!(read(&mut input), "");
        output(Standard::Error, b"1 line\n");
        streams.close();
        line.clear();
        shows.read_to_string(&mut line).unwrap();
        assert_eq!(line, "1 line\n");
        carrier.join().unwrap();
    }

    #[test]
    fn a_wrong_secret_is_dropped_and_waited_past() {
        let mut listener = Loopback::new().unwrap();
        let address = listener.address();
        let (_, secret) = address.rsplit_once(':').unwrap();
        assert_eq!(secret.len(), 64);
        let other = Loopback::new().unwrap().address();
        assert!(!other.ends_with(secret), "each session has its own");

        let mut wrong = stranger(&address, &"0".repeat(64));
        let none = connected(&mut listener, Duration::from_millis(200));
        assert_eq!(
            none.err().unwrap(),
            "the terminal did not connect within 0s"
        );
        // It is dropped while the session still listens.
        assert_eq!(wrong.read(&mut [0; 1]).unwrap(), 0);
        let _right = Loopback::connect(&address).unwrap();
        connected(&mut listener, WAITS).unwrap();
    }

    #[test]
    fn typing_that_no_program_reads_loses_no_output() {
        let mut listener = Loopback::new().unwrap();
        let mut carrier = Loopback::connect(&listener.address()).unwrap();
        let streams = Streams::Terminal(connected(&mut listener, WAITS).unwrap());
        drop(streams.input().unwrap());
        for _ in 0..3 {
            carrier.write_all(b"typed\n").unwrap();
            sleep(Duration::from_millis(50));
        }
        let output = [b'x'; 100_000];
        streams.output().unwrap()(Standard::Output, &output);
        streams.close();
        drop(streams);
        sleep(Duration::from_millis(50));
        let mut came = Vec::new();
        carrier.read_to_end(&mut came).unwrap();
        assert_eq!(came.len(), output.len());
    }
}
