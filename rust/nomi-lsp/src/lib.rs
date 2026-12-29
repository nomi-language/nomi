//! The language server.
//!
//! `nomi-lsp` speaks the Language Server Protocol on its standard streams. The
//! Go server (`internal/lsp`) is the specification of what a client sees. How
//! this one works is its own.
//!
//! # Threads
//!
//! One thread reads the messages and does what they say in order ([`server`]).
//! It never waits. One writes, so the client gets the messages in the order
//! they were sent. One checks the programs and publishes what is wrong
//! ([`checker`]). One reads the closed files of the folder ([`index`]). Each
//! request has a thread too. The client can take a request back.
//!
//! # What an answer is from
//!
//! A [`document::Document`] is one text of a file, and an edit makes another.
//! A request gets the ones that are open when it comes and keeps them, so
//! nothing it reads changes. An outline, a lens, a link and a formatting need
//! the text alone, and are always of the current one. A check takes a clone of
//! std's parsed files, adds the program's, and starts from nothing else.
//!
//! # Places
//!
//! The syntax and the checker count bytes and the protocol UTF-16 units. Only
//! [`position`] turns one into the other, as an answer is written.
//!
//! # What it does not do yet
//!
//! It answers what [`server`] says when it starts and nothing else. A manifest
//! or a catalog that is open and not saved is read from the disk. The settings
//! of the inlay hints are kept, and no hint is made.

pub mod calls;
pub mod checker;
pub mod definition;
pub mod diagnostics;
pub mod document;
pub mod file_rename;
pub mod implementation;
pub mod index;
pub mod lenses;
pub mod library;
pub mod links;
pub mod position;
pub mod reading;
pub mod recover;
pub mod references;
pub mod rename;
pub mod rpc;
pub mod server;
pub mod settings;
pub mod symbols;
pub mod type_definition;
pub mod uri;
pub mod view;

use std::io::{self, BufReader, BufWriter};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::thread;

use serde_json::Value;

use library::Library;
use rpc::Read;
use server::{Next, Server};

/// Serves the client on the process's standard streams until it leaves, and
/// answers the status to end with.
pub fn serve() -> Result<u8, String> {
    let library = Library::load().map_err(|why| format!("std does not parse: {why}"))?;
    let (out, messages) = channel::<Value>();
    let writer = thread::spawn(move || {
        let mut to = BufWriter::new(io::stdout());
        // When the client reads no more, the reader finds the end of its own.
        for message in messages.into_iter().take_while(|x| !x.is_null()) {
            if rpc::write(&mut to, &message).is_err() {
                return;
            }
        }
    });
    let mut server = Server::new(Arc::new(library), out.clone());
    let mut from = BufReader::new(io::stdin());
    let status = loop {
        match rpc::read(&mut from).map_err(|why| format!("reading a message: {why}"))? {
            Read::Message(message) => match server.handle(message) {
                Next::Read => {}
                Next::Exit(status) => break status,
            },
            Read::Malformed(why) => server.malformed(why),
            Read::End => break 1,
        }
    };
    // What was sent before is written, and a check that still runs is left.
    _ = out.send(Value::Null);
    _ = writer.join();
    Ok(status)
}
