//! Nomi text: grapheme clusters, codepoints, normal forms, string literals as Debug prints
//! them and as Go's `%q` does, the line diff a failed assertion shows, the
//! string hash, the colors of a terminal, and the name a misspelled one meant, as the Go runtime (rt)
//! and the toolchain have them.
//!
//! Text is `&[u8]`. A Nomi `String` is UTF-8, but the Go functions take a Go
//! string, which may hold any bytes, and they decode each byte that is no
//! part of a UTF-8 sequence as U+FFFD, one byte at a time. The functions here
//! do the same, so they answer for every input the Go ones do.
//!
//! A normal form is the exception: it is of a `&str`.
//!
//! `tables.rs` is generated: its categories are of Go's Unicode version, its
//! grapheme cluster properties of uniseg's, which is older, and its
//! decompositions of golang.org/x/text's.

pub mod codepoint;
pub mod color;
pub mod diff;
pub mod grapheme;
pub mod hash;
pub mod literal;
pub mod normalize;
pub mod quote;
pub mod ranges;
pub mod suggest;
#[rustfmt::skip]
mod tables;
mod utf8;
