//! Nomi text: grapheme clusters, codepoints, string literals as Debug prints
//! them and as Go's `%q` does, the line diff a failed assertion shows, and the
//! string hash, as the Go runtime (rt) has them.
//!
//! Text is `&[u8]`. A Nomi `String` is UTF-8, but the Go functions take a Go
//! string, which may hold any bytes, and they decode each byte that is no
//! part of a UTF-8 sequence as U+FFFD, one byte at a time. The functions here
//! do the same, so they answer for every input the Go ones do.
//!
//! `tables.rs` is generated: its categories are of Go's Unicode version and
//! its grapheme cluster properties of uniseg's, which is older.

pub mod codepoint;
pub mod diff;
pub mod grapheme;
pub mod hash;
pub mod literal;
pub mod quote;
#[rustfmt::skip]
mod tables;
mod utf8;
