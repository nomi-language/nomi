//! A Unix socket in a directory that only this user can enter.

use std::fs::DirBuilder;
use std::io::{ErrorKind, Result};
use std::net::Shutdown;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{Listener, Stream};

/// The longest path of a temporary directory that leaves room for the
/// socket's own name in a socket's address.
const LONGEST: usize = 60;

pub struct Socket {
    listener: UnixListener,
    path: PathBuf,
    _directory: Directory,
}

impl Listener for Socket {
    fn new() -> Result<Socket> {
        let directory = Directory::new()?;
        let path = directory.0.join("terminal.sock");
        let listener = UnixListener::bind(&path)?;
        listener.set_nonblocking(true)?;
        Ok(Socket {
            listener,
            path,
            _directory: directory,
        })
    }

    fn address(&self) -> String {
        self.path.display().to_string()
    }

    fn accept(&mut self) -> Result<Option<Box<dyn Stream>>> {
        match self.listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false)?;
                Ok(Some(Box::new(stream)))
            }
            Err(why) if why.kind() == ErrorKind::WouldBlock => Ok(None),
            Err(why) => Err(why),
        }
    }

    fn connect(address: &str) -> Result<Box<dyn Stream>> {
        Ok(Box::new(UnixStream::connect(address)?))
    }
}

impl Stream for UnixStream {
    fn try_clone(&self) -> Result<Box<dyn Stream>> {
        Ok(Box::new(UnixStream::try_clone(self)?))
    }

    fn finish(&self) -> Result<()> {
        self.shutdown(Shutdown::Write)
    }
}

/// A new directory that only this user reads, until it is dropped.
struct Directory(PathBuf);

impl Directory {
    fn new() -> Result<Directory> {
        let mut within = std::env::temp_dir();
        let short = PathBuf::from("/tmp");
        if within.as_os_str().len() > LONGEST && short.is_dir() {
            within = short;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.unwrap_or_default().as_nanos();
        let path = within.join(format!("nomi-dap-{}-{now}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Directory(path))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}
