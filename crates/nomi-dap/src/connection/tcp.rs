//! A port that only this machine can connect to, and a secret that says which
//! of its processes is the terminal.
//!
//! An address is `127.0.0.1:<port>:<secret>`. The secret is 32 random octets in
//! hexadecimal, and what connects sends those digits before anything else. A
//! connection that sends others is dropped, and one that sends too few holds no
//! other up.
//!
//! The secret is an argument of the process in the terminal. Windows shows a
//! process's arguments to its own user and to administrators. Other systems
//! can show them to every user.

use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};

use super::{Listener, Stream};

/// How many random octets a secret is made of.
const OCTETS: usize = 32;

/// How many digits that is.
const DIGITS: usize = 2 * OCTETS;

pub struct Loopback {
    listener: TcpListener,
    address: String,
    secret: String,
    strangers: Vec<Stranger>,
}

/// What has connected and has not sent the whole secret yet.
struct Stranger {
    stream: TcpStream,
    said: [u8; DIGITS],
    count: usize,
}

impl Listener for Loopback {
    fn new() -> Result<Loopback> {
        let mut octets = [0; OCTETS];
        getrandom::fill(&mut octets)?;
        let secret: String = octets.iter().map(|x| format!("{x:02x}")).collect();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        Ok(Loopback {
            address: format!("{}:{secret}", listener.local_addr()?),
            listener,
            secret,
            strangers: Vec::new(),
        })
    }

    fn address(&self) -> String {
        self.address.clone()
    }

    fn accept(&mut self) -> Result<Option<Box<dyn Stream>>> {
        match self.listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(true)?;
                self.strangers.push(Stranger {
                    stream,
                    said: [0; DIGITS],
                    count: 0,
                });
            }
            Err(why) => match why.kind() {
                // One that left before it was accepted is no failure of this
                // listener.
                ErrorKind::WouldBlock
                | ErrorKind::ConnectionAborted
                | ErrorKind::ConnectionReset => {}
                _ => return Err(why),
            },
        }
        let mut at = 0;
        while let Some(stranger) = self.strangers.get_mut(at) {
            match stranger.has_spoken() {
                Ok(false) => at += 1,
                Ok(true) if is_same(self.secret.as_bytes(), &stranger.said) => {
                    let stream = self.strangers.swap_remove(at).stream;
                    stream.set_nonblocking(false)?;
                    stream.set_nodelay(true)?;
                    return Ok(Some(Box::new(stream)));
                }
                _ => drop(self.strangers.swap_remove(at)),
            }
        }
        Ok(None)
    }

    fn connect(address: &str) -> Result<Box<dyn Stream>> {
        let Some((port, secret)) = address.rsplit_once(':') else {
            let why = "this is not the address of a session";
            return Err(Error::new(ErrorKind::InvalidInput, why));
        };
        let mut stream = TcpStream::connect(port)?;
        // A key's echo does not wait for more to send with it.
        stream.set_nodelay(true)?;
        stream.write_all(secret.as_bytes())?;
        Ok(Box::new(stream))
    }
}

impl Stranger {
    /// Reads what has come, and no more than the secret. What follows that is
    /// the program's input.
    fn has_spoken(&mut self) -> Result<bool> {
        while self.count < DIGITS {
            match self.stream.read(&mut self.said[self.count..]) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(count) => self.count += count,
                Err(why) if why.kind() == ErrorKind::WouldBlock => return Ok(false),
                Err(why) => return Err(why),
            }
        }
        Ok(true)
    }
}

/// Whether two secrets are the same. It reads all of both, so that how long it
/// takes does not say how much of a guess is right.
fn is_same(secret: &[u8], said: &[u8; DIGITS]) -> bool {
    let pairs = secret.iter().zip(said);
    secret.len() == DIGITS && pairs.fold(0, |differs, (a, b)| differs | (a ^ b)) == 0
}

impl Stream for TcpStream {
    fn try_clone(&self) -> Result<Box<dyn Stream>> {
        Ok(Box::new(TcpStream::try_clone(self)?))
    }

    fn finish(&self) -> Result<()> {
        self.shutdown(Shutdown::Write)
    }
}
