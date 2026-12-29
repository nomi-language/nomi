//! A program for the unit tests to call host functions from.

use nomi_rt::{Halt, Handle, Shared, Value};

use crate::io_error::answered;
use crate::{
    find, Context, Display, Embedded, FakeProcesses, FileSystem, Got, Locales, PhraseTables, Reply,
    Standard, Wants,
};

#[derive(Default)]
pub(crate) struct Caller {
    pub(crate) printed: Vec<u8>,
    pub(crate) display: Option<Shared<Display>>,
    phrases: PhraseTables,
    /// How many calls were stopped.
    pub(crate) stopped: usize,
    pub(crate) canceled: bool,
}

impl Context for Caller {
    fn locales(&self) -> Result<&Locales, Halt> {
        Err(Halt::unsupported("locales in a unit test"))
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

    /// Goes on with a call that waits for time alone.
    pub(crate) fn finish(&mut self, mut reply: Reply) -> Value {
        // A test that never ends is one that fails.
        for _ in 0..100_000 {
            let ask = match reply {
                Reply::Value(value) => return value,
                Reply::Ask(ask) => ask,
            };
            assert!(matches!(ask.wants(), Wants::Time(_)), "it waits for time");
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
        Value::Record(record) => {
            let name = record.variant_desc().map_or("", |variant| &variant.name);
            format!("{name}({})", all(&mut record.fields().iter()))
        }
        value => format!("{value:?}"),
    }
}
