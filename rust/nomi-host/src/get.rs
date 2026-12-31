//! A GET for a caller that is no Nomi program, over the client that programs
//! have (`client`).

use std::task::Waker;
use std::time::Duration;

use nomi_rt::{Halt, Handle, Shared};

use crate::ask::this_thread;
use crate::client;
use crate::{
    Context, Display, Embedded, FakeProcesses, FileSystem, Got, Locales, PhraseTables, Standard,
};

/// A server's answer.
pub struct Page {
    pub code: u16,
    /// The code and its words, `404 Not Found`.
    pub status: String,
    /// Where the last redirect led, which is what was asked for with none.
    pub url: String,
    pub body: Vec<u8>,
}

/// Asks for `url` with GET, as the user agent `nomi`, and answers what the
/// server does after its redirects. An error is why no answer came within the
/// time.
pub fn get(url: &str, within: Duration) -> Result<Page, String> {
    let nobody = &mut Nobody::default();
    match client::get(nobody, url, within) {
        Ok(Ok(page)) => Ok(page),
        Ok(Err(parts)) => {
            let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
            Err(match &parts[..] {
                ["Timeout", ..] => format!("no answer within {} seconds", within.as_secs()),
                ["TooManyRedirects", sent] => format!("{sent} redirects are too many"),
                ["Dns", name, why] => format!("lookup {name}: {why}"),
                [.., why] => why.to_string(),
                [] => String::new(),
            })
        }
        Err(Halt::Unsupported(why) | Halt::Malformed(why)) => Err(why),
        Err(Halt::Fault(why)) => Err(why.to_string()),
        Err(Halt::Canceled) => Err("canceled".into()),
    }
}

/// The caller, which has nothing of a program's. A client that its program
/// set no functions for asks for none of it.
#[derive(Default)]
struct Nobody(PhraseTables);

impl Context for Nobody {
    fn locales(&self) -> Result<&Locales, Halt> {
        Err(Halt::unsupported("locale data with no program"))
    }

    fn now(&self) -> i64 {
        crate::connection::wall_clock()
    }

    fn files(&self) -> Shared<FileSystem> {
        FileSystem::disk(None)
    }

    fn processes(&self) -> Option<Shared<FakeProcesses>> {
        None
    }

    fn stop(&mut self, _: &Handle) {}

    fn display(&self) -> Option<Shared<Display>> {
        None
    }

    fn embedded(&self, _: usize) -> Option<Embedded> {
        None
    }

    fn root(&self) -> String {
        String::new()
    }

    fn phrases(&self) -> &PhraseTables {
        &self.0
    }

    fn is_canceled(&self) -> bool {
        false
    }

    fn waker(&self) -> Waker {
        this_thread()
    }

    fn away(&mut self, work: &mut dyn FnMut()) {
        work()
    }

    fn tasks(&self) -> (u64, u64) {
        (0, 0)
    }

    fn terminal(&self, _: i64) -> Option<bool> {
        None
    }

    fn write(&mut self, _: Standard, _: &[u8]) {}

    fn read_line(&mut self) -> Result<Got, Halt> {
        Ok(Got::End)
    }

    fn input_is_ready(&mut self, _: Duration) -> bool {
        true
    }

    fn read_chunk(&mut self, _: usize) -> Result<Got, Halt> {
        Ok(Got::End)
    }
}
