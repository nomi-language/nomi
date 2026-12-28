//! Nomi's IR builder: a checked program lowered to the image the machine
//! runs.

pub mod body;
pub mod input;
pub mod lower;
pub mod names;
pub mod pool;
pub mod text;
mod valtype;

pub use lower::{Builder, Instance};
