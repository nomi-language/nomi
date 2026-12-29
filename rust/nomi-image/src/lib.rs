//! The IR image: its data model and codec, the contract between the Go
//! compiler and the Rust engine (internal/ir/encode.go, decode.go).
//!
//! [`decode`] reads an image's code into an [`Image`], and [`encode`] writes
//! one back. A record is declared as one list of fields in wire order, which
//! its reader and its writer are both made from (`wire.rs`). Three records
//! whose reading depends on what was read before them have a codec written by
//! hand: `Func`, `Const` and `Defer`.
//!
//! What the Go graph refers to by pointer (a symbol, a value type, a type, a
//! table, a function) is an index into a list the image owns, in the order
//! the file holds it. A cycle in the program is a cycle of indices.
//!
//! [`Image::extend`] adds one image to another that runs, whose ids stay.
//!
//! [`code_of`] is a function without its positions, for a comparison with the
//! same function of another image.
//!
//! [`decode`] accepts only what the Go encoder can write, so an image it
//! accepts encodes back to the same bytes. It checks every reference to a
//! string, symbol, type, table or function. As the Go decoder, it does not
//! check that a block or a temporary a function names exists: that is the
//! producer's lint.

mod code;
mod extend;
mod image;
mod model;
mod wire;

pub use code::code_of;
pub use extend::Instead;
pub use image::*;
pub use model::*;
pub use wire::{DecodeError, List};
