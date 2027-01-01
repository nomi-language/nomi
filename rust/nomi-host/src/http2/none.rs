//! HTTP/2 in an engine that is built without the network: there is none, and
//! nothing here is ever made but the error that says so.

use std::convert::Infallible;
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;
use std::task::Waker;
use std::time::{Duration, Instant};

use nomi_rt::{Halt, Shared, Value};

use crate::ask::{Outside, Turn, Waiting, Wants};
use crate::connection::{Line, Way};
use crate::flight::Lost;
use crate::http1::{Request, Response};
use crate::inbox::{Arrives, Inbox};
use crate::io_error::Did;
use crate::reply::{Answers, Unfit};
use crate::streams::Chunks;
use crate::trace::Trace;
use crate::url::Url;
use crate::Context;

fn none<T>() -> Result<T, Halt> {
    Err(Halt::unsupported("HTTP/2 in this build of the engine"))
}

/// What a program asks of HTTP/2, which changes nothing here.
pub(crate) struct Limits;

impl Limits {
    pub(crate) fn of(_: &[i64], _: &[bool], _: bool, _: i64) -> Limits {
        Limits
    }
}

/// A connection to a server.
pub(crate) struct Session {
    pub(crate) room: OnceLock<Shared<Waiting>>,
    never: Infallible,
}

impl Session {
    pub(crate) fn new(_: Shared<Line>, _: &Limits) -> Result<Session, Halt> {
        none()
    }

    pub(crate) fn stands(&self) -> bool {
        match self.never {}
    }

    pub(crate) fn has_room(&self) -> bool {
        match self.never {}
    }

    pub(crate) fn idle(&self) -> Option<Duration> {
        match self.never {}
    }

    pub(crate) fn was_used(&self) -> bool {
        match self.never {}
    }

    pub(crate) fn close_after(&self) {
        match self.never {}
    }
}

/// What a request asks for.
pub(crate) struct Asks<'a> {
    pub(crate) method: &'a str,
    pub(crate) url: &'a Url,
    pub(crate) host: &'a str,
    pub(crate) headers: &'a [&'a str],
    pub(crate) trailers: &'a [&'a str],
    pub(crate) length: i64,
    pub(crate) asks_for_gzip: bool,
}

/// One request and its response.
pub(crate) struct Flight {
    pub(crate) sent_at: Option<Instant>,
    never: Infallible,
}

impl Flight {
    pub(crate) fn new(
        session: Shared<Session>,
        _: &Asks<'_>,
        _: Option<Chunks>,
        _: Trace,
    ) -> Result<Result<Flight, String>, Halt> {
        match session.never {}
    }

    pub(crate) fn wait_until(&mut self, _: Option<Instant>) {
        match self.never {}
    }

    pub(crate) fn line(&self) -> &Shared<Line> {
        match self.never {}
    }

    pub(crate) fn send(
        &mut self,
        _: &mut dyn Context,
        _: Option<&Value>,
    ) -> Result<Option<Wants>, Halt> {
        match self.never {}
    }

    pub(crate) fn wait(&mut self) -> Outside {
        match self.never {}
    }

    pub(crate) fn head(&mut self) -> Result<Option<Response>, Lost> {
        match self.never {}
    }

    pub(crate) fn came(
        &mut self,
        _: &mut dyn Context,
        _: Option<&Value>,
    ) -> Result<Turn<std::io::Result<Vec<u8>>>, Halt> {
        match self.never {}
    }

    pub(crate) fn is_over(&self) -> bool {
        match self.never {}
    }

    pub(crate) fn trailers(&self) -> Vec<String> {
        match self.never {}
    }
}

/// A connection of a client.
pub(crate) enum Hosting {}

/// What a look at a connection found.
pub(crate) struct Looked {
    pub(crate) requests: Vec<(Request, Stream)>,
    pub(crate) turns: Vec<bool>,
    pub(crate) is_over: bool,
    pub(crate) log: Option<String>,
}

impl Hosting {
    pub(crate) fn new(
        _: Shared<Line>,
        _: &Limits,
        _: i64,
        _: i64,
        _: bool,
        _: Shared<AtomicBool>,
    ) -> Result<Shared<Hosting>, Halt> {
        none()
    }

    pub(crate) fn list(&self, _: &Waker) -> Outside {
        match *self {}
    }

    pub(crate) fn time(&self) -> Option<Instant> {
        match *self {}
    }

    pub(crate) fn look(&self, _: &Waker, _: &mut Vec<Stream>) -> Looked {
        match *self {}
    }

    pub(crate) fn wind_down(&self) {
        match *self {}
    }

    pub(crate) fn is_new(&self) -> bool {
        match *self {}
    }

    pub(crate) fn serves(&self) -> bool {
        match *self {}
    }
}

/// A request of a client, and what answers it.
pub(crate) enum Stream {}

impl Answers for Stream {
    fn begin(&mut self, _: i64, _: Vec<String>) {
        match *self {}
    }

    fn write(&mut self, _: &[u8]) -> Result<bool, Unfit> {
        match *self {}
    }

    fn room(&self) -> Option<i64> {
        match *self {}
    }

    fn starts(&self, _: usize) -> bool {
        match *self {}
    }

    fn end_with(&mut self, _: Vec<String>) {
        match *self {}
    }

    fn fail(&mut self) {
        match *self {}
    }

    fn send(&mut self, _: &Waker, _: i64, _: bool) -> Turn<Result<(), String>> {
        match *self {}
    }

    fn finish(&mut self, _: &Waker) -> Turn<()> {
        match *self {}
    }

    fn has_head(&self) -> bool {
        match *self {}
    }

    fn until(&mut self, _: Way, _: i64) {
        match *self {}
    }

    fn allow_full_duplex(&mut self) {
        match *self {}
    }

    fn keeps(&self) -> bool {
        match *self {}
    }

    fn lingers(&self) -> bool {
        match *self {}
    }

    fn take_log(&mut self) -> Vec<String> {
        match *self {}
    }
}

impl Arrives for Stream {
    fn chunk(&mut self, _: &str, _: &Waker) -> Turn<Did<Option<Vec<u8>>>> {
        match *self {}
    }

    fn trailers(&self) -> Vec<String> {
        match *self {}
    }

    fn is_left(&mut self) -> bool {
        match *self {}
    }

    fn wait_left(&mut self, _: &Waker) -> Option<Outside> {
        match *self {}
    }

    fn rest(&mut self) -> Inbox {
        match *self {}
    }
}
