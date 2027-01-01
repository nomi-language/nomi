//! A program that runs on a page: its display and its output, handed to the
//! page's script, and its run, a step at a time.
//!
//! Two modules of WebAssembly are made over this. `nomi-web` is the compiler
//! too, for the pages of the site. `nomi-engine-web` (`main.rs`) is the engine
//! alone, which `nomi build --web` writes with a program's image in it. The same
//! script loads both (`tour/src/lib/engine`; `nomi-web`'s documentation, "The
//! page's script").
//!
//! # A picture
//!
//! A program that draws runs a step at a time. A step gives it the input of the
//! tick that it waits for and runs it until it waits again
//! ([`run::Run::step`]). What it showed and wrote since goes to the script as
//! text, in order. A frame is its stage and its steps, each on a line as Nomi
//! writes the value ([`text`]). The site records a block's pictures as the same
//! text, so what a page is held to is what it draws.
//!
//! The script has the rest (`display.mjs`), for the site and for a page of
//! `nomi build --web` alike:
//!
//! - Ticks. There are 60 a second. The pictures of one block share a clock, and
//!   a tick comes to all of them once each waits for it and none is held, so
//!   they always pass the same number of ticks. One that is over leaves the
//!   clock. A tick that a slow program misses is dropped.
//! - Input. A key, the button of the pointer or that of a controller that goes
//!   down is pressed at the next tick, whether or not it is still held then,
//!   and at no tick after it. A repeat of the keyboard presses nothing. The
//!   pointer is in the units of the last stage drawn. A controller counts when
//!   the browser says that its layout is the standard one, and keeps its slot
//!   when another goes away. The script turns its sticks to a center of their
//!   own and to y upward (`pads.mjs`), so a program gets what it can use as it
//!   is.
//! - A pause holds the clock and lets go of every key. The program sees one
//!   tick for all of it.
//! - A seek shows the frame of a tick. A program cannot run backward: for an
//!   earlier tick its input closes, and it runs again from its start, with the
//!   inputs that it had at each tick and without a wait. No frame before the
//!   tick sought is drawn. A program that depends on something else, such as a
//!   seed of the system's, comes to another frame. A live tick after a seek is
//!   another course, so the inputs after it are dropped.
//! - Sound. A program says all that sounds now. A sound with the beginning and
//!   the voices of one that sounded before is that one, and any other starts.
//!   The page is told what started and what stopped as a frame is drawn, and
//!   nothing while the picture is paused. The first frame after a pause tells
//!   it everything that sounds.
//!
//! # A picture and its goal
//!
//! A lesson has a picture that the reader's is compared with (`frame.mjs`). Two
//! frames are the same when their text is, and otherwise the page gets a
//! sentence for the first difference that a reader can see, or none when no
//! sentence fits. A goal that moves runs beside the reader's program, on the
//! same clock and with the reader's input, so a game's goal is steered as the
//! game is. The two are compared at every tick that both draw. Without that,
//! the first frame of a run is compared and the one it shows at tick 30.

pub mod calls;
pub mod run;
pub mod screen;
pub mod text;
