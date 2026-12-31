//! A program that runs on a page: its display and its output, handed to the
//! page's script, and its run, a step at a time.
//!
//! Two modules of WebAssembly are made over this. `nomi-web` is the compiler
//! too, for the pages of the site. `nomi-engine-web` (`main.rs`) is the engine
//! alone, which `nomi build --web` writes with a program's image in it. The same
//! script loads both (`tour/src/lib/engine`; `nomi-web`'s documentation, "The
//! page's script").

pub mod calls;
pub mod run;
pub mod screen;
pub mod text;
