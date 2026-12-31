//! What a runnable block of the site is made of and how it runs, for the module
//! that the pages load (`main.rs`) and for the harness that holds each page to
//! what its blocks do (`rust/nomi-cli/tests/expect`).

pub mod block;
pub mod format;
mod input;
pub mod packages;
pub mod reference;
pub mod run;
pub mod screen;
pub mod text;
