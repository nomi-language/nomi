//! The IR image: a compiled program as data. `nomi-build` makes one and
//! `nomi-vm` runs it, and what the two agree on is here.
//!
//! [`decode`] reads an image's code into an [`Image`], and [`encode`] writes
//! one back. A record is declared as one list of fields in wire order, which
//! its reader and its writer are both made from (`wire.rs`). Three records
//! whose reading depends on what was read before them have a codec written by
//! hand: `Func`, `Const` and `Defer`.
//!
//! A symbol, a value type, a type, a table or a function is named by its index
//! in a list the image owns, in the order the file holds it. A cycle in the
//! program is a cycle of indices.
//!
//! [`Image::extend`] adds one image to another that runs, whose ids stay.
//!
//! [`Image::pruned`] is an image without what nothing in it runs, which is what
//! a build writes.
//!
//! [`code_of`] is a function without its positions, for a comparison with the
//! same function of another image.
//!
//! [`decode`] accepts only what [`encode`] writes, so an image it accepts
//! encodes back to the same bytes. It checks every reference to a string,
//! symbol, type, table or function. It does not check that a block or a
//! temporary that a function names exists, which is for whoever made the image.
//!
//! # A function
//!
//! A [`Func`] is blocks of instructions, each block ended by a jump, a branch
//! or a return. A name is a [`Temp`], and an instruction reads some and writes
//! at most one. The two arms of a branch may write one temporary, so a
//! temporary can have more than one writer. Every one has a [`ValType`], which
//! says in Nomi's terms what it holds.
//!
//! What the source settles is settled before there is an image. A call has its
//! callee and a plain list of operands: the names of arguments, the defaults
//! and the order of evaluation are the compiler's. What `and` and `or` leave
//! out is a branch. The text that a failed assertion or a `try` prints is in
//! the instruction.
//!
//! Every instruction has a [`Pos`], from the start of what it is made for to
//! its end. One in std says so, and a fault there is reported at the program's
//! own call into std.
//!
//! # Regions
//!
//! A lambda that is written in the call of an `Iter` function is no body of its
//! own. Its blocks are among those of the function that it is written in, as a
//! [`Region`], and they read and write that one's temporaries. So what it
//! captures it reads where it is.
//!
//! The function of the lambda is still in the image, with no blocks. Its
//! parameters are temporaries that are written for each element, and then those
//! that it captures. Its names are what a debugger shows in it. The value that
//! the `Iter` instruction is given is made as any other function's is, and what
//! calls it runs the region.
//!
//! A region that reads only the parts of its last argument, a tuple of two, is
//! given the parts ([`Region::pair`]). The parameter of the lambda that is the
//! tuple is then written by nothing and read by nothing.
//!
//! The instruction that calls a region is the last of its block. Control goes
//! from there to any of the block's regions or past the block, and it goes to
//! the same places from the end of each region: [`Func::after`]. A `Return` or
//! a failed `Try` in a region ends the region. A region can hold others, and
//! [`Func::blocks_of`] tells the blocks of each apart.
//!
//! [`Image::inline`] makes a region of a function. Which ones it makes them of
//! is the builder's to say (nomi-build crate doc, "Regions").
//!
//! # Names
//!
//! A [`Symbol`] is one declaration, and two of one printed name are two. One
//! that another module can name has a linkage name too (nomi-build crate doc,
//! "Names"). An impl's function has the parts of its name apart, so a reader
//! never takes a name to pieces.
//!
//! # Versions
//!
//! [`FORMAT_VERSION`] changes with any change to what is written, and an engine
//! reads the one it was built for. An image holds no state of a run and no code
//! of a machine: an engine links each function from the graph when it first
//! runs.

mod code;
mod extend;
mod image;
mod model;
mod prune;
mod region;
mod search;
mod wire;

pub use code::code_of;
pub use extend::Instead;
pub use image::*;
pub use model::*;
pub use region::{after, temps, Homes, Taken};
pub use search::{first_writers, written};
pub use wire::{DecodeError, List};
