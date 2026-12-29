//! The Model Context Protocol server, by which a coding agent asks the
//! compiler what an editor asks it.
//!
//! It reads and writes JSON-RPC 2.0, one message to a line. The Go server
//! (`internal/mcp`) is the specification of what a client sees.
//!
//! Nothing here works out an answer that another crate has. [`command`] runs
//! `nomi check` and `nomi test` as processes of the same binary and reads
//! their records. [`language`] holds a language server of `nomi-lsp` in this
//! process, so a type and a definition are the ones that an editor shows.
//! `nomi-format` formats. [`search`] looks through the declarations of std,
//! whose signatures `nomi-hover` writes, by their names or by their types
//! ([`types`]). [`explain`] has what each code of a
//! diagnostic means.
//!
//! [`tools`] is the one table of the tools, and [`server`] has the protocol.
//! Each request has a thread, so a slow tool holds up no other request. The
//! tools that ask the language server take turns.
//!
//! A tool that fails is an answer with `isError` set, since the model is to
//! read it. Only a call that is malformed is an error of the protocol.

pub mod arguments;
pub mod command;
pub mod explain;
pub mod language;
pub mod search;
pub mod server;
pub mod text;
pub mod tools;
pub mod types;

pub use server::{serve, Options};
