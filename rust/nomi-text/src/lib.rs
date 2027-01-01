//! Nomi text: grapheme clusters, codepoints, normal forms, string literals as
//! Debug prints them and as Go's `%q` does, the line diff a failed assertion
//! shows, the string hash, the colors of a terminal, the name a misspelled one
//! meant, and a path with one separator.
//!
//! Text is `&[u8]`. A Nomi `String` is UTF-8. Other text may hold any bytes,
//! and each byte that is no part of a UTF-8 sequence is decoded as U+FFFD, one
//! byte at a time.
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
pub mod path;
pub mod quote;
pub mod ranges;
pub mod suggest;
#[rustfmt::skip]
mod tables;
mod utf8;
