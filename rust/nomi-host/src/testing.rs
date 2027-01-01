//! A program for the unit tests to call host functions from.

use std::net::TcpStream;
use std::task::Waker;
use std::thread::sleep;
use std::time::{Duration, Instant};

use nomi_rt::{Halt, Handle, Shared, Value};

use crate::ask::this_thread;
use crate::io_error::answered;
use crate::{
    find, Context, Display, Embedded, FakeProcesses, FileSystem, Got, LocaleFiles, Locales,
    PhraseTables, Reply, Standard, Wants,
};

#[derive(Default)]
pub(crate) struct Caller {
    pub(crate) printed: Vec<u8>,
    pub(crate) display: Option<Shared<Display>>,
    pub(crate) locales: Option<Locales>,
    pub(crate) locale_files: Option<Shared<LocaleFiles>>,
    pub(crate) phrases: PhraseTables,
    /// How many calls were stopped.
    pub(crate) stopped: usize,
    pub(crate) canceled: bool,
}

/// Whether nobody listens at `address`. A test beside this one that starts a
/// program has a copy of each socket there is until the program runs, so one
/// that is closed may take connections for a moment more.
pub(crate) fn is_shut(address: &str) -> bool {
    (0..1000).any(|_| {
        let is_shut = TcpStream::connect(address).is_err();
        if !is_shut {
            sleep(Duration::from_millis(5));
        }
        is_shut
    })
}

impl Context for Caller {
    fn locales(&self) -> Result<&Locales, Halt> {
        let locales = self.locales.as_ref();
        let locales = locales.ok_or_else(|| Halt::unsupported("locales in a unit test"))?;
        let files = self.locale_files.as_ref();
        Ok(files.map_or(locales, |x| x.with_loaded(locales)))
    }

    fn locale_files(&self) -> Option<Shared<LocaleFiles>> {
        self.locale_files.clone()
    }

    fn now(&self) -> i64 {
        0
    }

    fn files(&self) -> Shared<FileSystem> {
        FileSystem::disk(None)
    }

    fn processes(&self) -> Option<Shared<FakeProcesses>> {
        None
    }

    fn stop(&mut self, _: &Handle) {
        self.stopped += 1;
    }

    fn display(&self) -> Option<Shared<Display>> {
        self.display.clone()
    }

    fn embedded(&self, _: usize) -> Option<Embedded> {
        None
    }

    fn root(&self) -> String {
        "/root".into()
    }

    fn phrases(&self) -> &PhraseTables {
        &self.phrases
    }

    fn is_canceled(&self) -> bool {
        self.canceled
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

    fn write(&mut self, _: Standard, octets: &[u8]) {
        self.printed.extend_from_slice(octets);
    }

    fn read_line(&mut self) -> Result<Got, Halt> {
        Ok(Got::End)
    }

    fn input_is_ready(&mut self, _: std::time::Duration) -> bool {
        true
    }

    fn read_chunk(&mut self, _: usize) -> Result<Got, Halt> {
        Ok(Got::End)
    }
}

impl Caller {
    pub(crate) fn begin(&mut self, name: &str, args: &[Value]) -> Reply {
        let host = find(name).unwrap_or_else(|| panic!("no host function {name}"));
        host.call(self, args)
            .unwrap_or_else(|halt| panic!("{name}: {halt:?}"))
    }

    /// Goes on with a call that waits for no function of the program.
    pub(crate) fn finish(&mut self, mut reply: Reply) -> Value {
        // A test that never ends is one that fails.
        for looks in 0..100_000 {
            let ask = match reply {
                Reply::Value(value) => return value,
                Reply::Ask(ask) => ask,
            };
            match ask.wants() {
                Wants::Time(_) => {}
                // Another may have had the wake that was for this.
                Wants::Outside(_) if looks == 0 => {}
                Wants::Outside(wait) => {
                    let most = Duration::from_secs(20);
                    let left = wait
                        .until
                        .map(|at| at.saturating_duration_since(Instant::now()));
                    let began = Instant::now();
                    std::thread::park_timeout(left.unwrap_or(most).min(most));
                    assert!(began.elapsed() < most, "nothing woke it");
                }
                _ => panic!("it waits for the program"),
            }
            let next = ask.answer(self, &Value::Unit);
            reply = next.unwrap_or_else(|halt| panic!("{halt:?}"));
        }
        panic!("it goes on and on")
    }

    pub(crate) fn call(&mut self, name: &str, args: &[Value]) -> Value {
        let reply = self.begin(name, args);
        self.finish(reply)
    }

    /// What an `Ok` that a call answers holds.
    pub(crate) fn must(&mut self, name: &str, args: &[Value]) -> Value {
        let answer = self.call(name, args);
        match answered(&answer) {
            Ok(Ok(value)) => value.clone(),
            _ => panic!("{name}: {answer:?}"),
        }
    }
}

/// A value with everything it holds, for a test to compare.
pub(crate) fn shown(value: &Value) -> String {
    let all = |values: &mut dyn Iterator<Item = &Value>| {
        let values: Vec<String> = values.map(shown).collect();
        values.join(", ")
    };
    match value {
        Value::List(items) => format!("[{}]", all(&mut items.iter())),
        Value::Bytes(octets) => format!("{:?}", &octets[..]),
        value => match value.as_record() {
            Some(record) => {
                let name = record.variant_desc().map_or("", |variant| &variant.name);
                format!("{name}({})", all(&mut record.fields().iter()))
            }
            None => format!("{value:?}"),
        },
    }
}
