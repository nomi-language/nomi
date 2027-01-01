//! TLS where `ring` does not build, or is left out: there is none, and nothing
//! here is ever made but the error that says so.

use std::task::Waker;

use nomi_rt::{Halt, Shared, Value};

use super::{Broke, TlsConfig};
use crate::ask::{Outside, Turn};
use crate::connection::{Line, Way};
use crate::Context;

pub(super) fn suites(_: bool) -> &'static [u16] {
    &[]
}

fn none<T>() -> Result<T, Halt> {
    Err(Halt::unsupported(match cfg!(target_family = "wasm") {
        true => "TLS in WebAssembly",
        false => "TLS in this build of the engine",
    }))
}

/// What is made of a configuration.
pub(in crate::tls) enum Made {}

/// TLS over a connection.
pub(crate) enum Secure {}

impl Secure {
    pub(crate) fn under(&self) -> &Shared<Line> {
        match *self {}
    }

    pub(crate) fn read(&self, _: &mut [u8], _: bool) -> std::io::Result<usize> {
        match *self {}
    }

    pub(crate) fn write(&self, _: &[u8], _: &mut bool, _: bool) -> std::io::Result<usize> {
        match *self {}
    }

    pub(crate) fn wait(&self, _: Way, _: &Waker) -> Outside {
        match *self {}
    }

    pub(crate) fn shut(&self) {
        match *self {}
    }

    pub(crate) fn export(&self, _: &[u8], _: Option<&[u8]>, _: usize) -> std::io::Result<Vec<u8>> {
        match *self {}
    }
}

/// A handshake in progress.
pub(crate) enum Shaking {}

impl Shaking {
    pub(crate) fn client(
        _: Shared<Line>,
        _: &Shared<TlsConfig>,
        _: &str,
        _: Vec<String>,
    ) -> Result<Shaking, Halt> {
        none()
    }

    pub(crate) fn server(
        _: Shared<Line>,
        _: &Shared<TlsConfig>,
        _: Vec<String>,
    ) -> Result<Shaking, Halt> {
        none()
    }

    pub(crate) fn under(&self) -> &Shared<Line> {
        match *self {}
    }

    pub(crate) fn asks(&self) -> bool {
        match *self {}
    }

    pub(crate) fn go(
        &mut self,
        _: &mut dyn Context,
        _: &Waker,
        _: Option<&Value>,
    ) -> Result<Turn<Result<Shared<Line>, Broke>>, Halt> {
        match *self {}
    }
}
