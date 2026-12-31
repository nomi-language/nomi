//! Programs that use sockets, run by `nomi-rs`, and what their peers see of
//! them. Everything is on loopback. Where a property is of the octets, the peer
//! is a raw socket of the test ([`support::Wire`]).
//!
//! A test waits for what is to happen, a line that the program prints or octets
//! that arrive, and fails when it has not come in [`support::BOUND`].

mod support;

mod client;
mod datagrams;
mod inherited;
mod scheduling;
mod server;
mod tls;
mod waits;
mod websocket;
