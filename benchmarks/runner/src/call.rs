//! A program that the runner runs, and what it says when that fails.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;

/// It can run more than once, as a [`Command`] whose standard input is a file
/// cannot: the second run would start where the first one left the file.
pub struct Call {
    dir: PathBuf,
    program: PathBuf,
    args: Vec<OsString>,
    env: Option<(&'static str, &'static str)>,
    stdin: Option<PathBuf>,
}

impl Call {
    pub fn new(dir: &Path, program: impl Into<PathBuf>) -> Call {
        Call {
            dir: dir.to_path_buf(),
            program: program.into(),
            args: Vec::new(),
            env: None,
            stdin: None,
        }
    }

    pub fn args<T: Into<OsString>>(mut self, args: impl IntoIterator<Item = T>) -> Call {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn env(mut self, name: &'static str, value: &'static str) -> Call {
        self.env = Some((name, value));
        self
    }

    /// The file that is its standard input, which is empty without one.
    pub fn stdin(mut self, file: Option<PathBuf>) -> Call {
        self.stdin = file;
        self
    }

    /// Runs it with what it prints on the runner's standard error.
    pub fn show(&self) -> io::Result<()> {
        let status = self.command()?.stdout(io::stderr()).status();
        ended(status.map_err(|why| self.unstarted(&why))?).map_err(io::Error::other)
    }

    /// Runs it, and is what it prints on standard output.
    pub fn capture(&self) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        self.run_to(&mut out)?;
        Ok(out)
    }

    /// Runs it with its standard output read into `out`. What it prints on
    /// standard error is in the error when it fails.
    pub fn run_to(&self, out: &mut dyn Write) -> io::Result<()> {
        let mut command = self.command()?;
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|why| self.unstarted(&why))?;
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let mut said = Vec::new();
        let copied = thread::scope(|scope| {
            scope.spawn(|| stderr.map(|mut from| from.read_to_end(&mut said)));
            stdout.map_or(Ok(0), |mut from| io::copy(&mut from, out))
        });
        ended(child.wait()?).map_err(|why| {
            let said = String::from_utf8_lossy(&said);
            io::Error::other(format!("{}: {why}\n{said}", self.line()))
        })?;
        copied?;
        Ok(())
    }

    fn command(&self) -> io::Result<Command> {
        let mut command = Command::new(&self.program);
        command.current_dir(&self.dir).args(&self.args);
        command.envs(self.env).stdin(Stdio::null());
        if let Some(path) = &self.stdin {
            command.stdin(File::open(path).map_err(|why| at(path, &why))?);
        }
        Ok(command)
    }

    fn unstarted(&self, why: &io::Error) -> io::Error {
        let why = at(&self.program, why);
        io::Error::new(why.kind(), format!("{}: {why}", self.line()))
    }

    /// The command as a message names it, its program without the directory.
    fn line(&self) -> String {
        let program = self.program.file_name().unwrap_or_default();
        let words = [program].into_iter().chain(self.args.iter().map(|x| &**x));
        let words: Vec<_> = words.map(|x| x.to_string_lossy()).collect();
        words.join(" ")
    }
}

/// `why` with the file that it is about.
pub fn at(path: &Path, why: &io::Error) -> io::Error {
    let kind: ErrorKind = why.kind();
    io::Error::new(kind, format!("{}: {why}", path.display()))
}

fn ended(status: ExitStatus) -> Result<(), String> {
    match status.code() {
        Some(0) => Ok(()),
        Some(code) => Err(format!("exit status {code}")),
        None => Err(status.to_string()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> Call {
        Call::new(Path::new("/"), "/bin/sh").args(["-c", script])
    }

    #[test]
    fn a_call_is_what_it_prints() {
        assert_eq!(sh("pwd; echo no >&2").capture().unwrap(), b"/\n");
        let call = sh("echo $GOMAXPROCS").env("GOMAXPROCS", "1");
        assert_eq!(call.capture().unwrap(), b"1\n");
    }

    #[test]
    fn a_call_reads_its_input_from_the_start_each_time() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let text = std::fs::read(&file).unwrap();
        let call = sh("cat").stdin(Some(file));
        assert_eq!(call.capture().unwrap(), text);
        assert_eq!(call.capture().unwrap(), text);
        assert_eq!(sh("cat").capture().unwrap(), b"");
    }

    #[test]
    fn a_call_that_fails_says_how() {
        let why = sh("echo out; echo bad >&2; exit 3").capture().unwrap_err();
        let said = "sh -c echo out; echo bad >&2; exit 3: exit status 3\nbad\n";
        assert_eq!(why.to_string(), said);
        let why = Call::new(Path::new("/"), "/gone/nomi")
            .args(["run"])
            .capture()
            .unwrap_err();
        assert_eq!(why.kind(), ErrorKind::NotFound);
        let why = why.to_string();
        assert!(why.starts_with("nomi run: /gone/nomi: "), "{why}");
    }
}
