//! TLS where `ring` does not build: there is none, and nothing here is ever
//! made but the error that says so.

use std::task::Waker;

use nomi_rt::{Halt, Shared, Value};

use super::{Broke, TlsConfig};
use crate::ask::Turn;
use crate::connection::Line;
use crate::Context;

pub(super) fn suites(_: bool) -> &'static [u16] {
    &[]
}

fn none<T>() -> Result<T, Halt> {
    Err(Halt::unsupported("TLS in WebAssembly"))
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
