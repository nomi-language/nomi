//! What effects a program can have, what reaches each, and whether the lists
//! in `nomi.toml` allow them.
//!
//! The crate reads an image and plain data. It parses and checks no Nomi, and
//! `nomi_compile::effects` gives it a program from its sources.
//!
//! [`Walk`] follows an image from where the program starts to every function
//! it can run. [`Calls`] names each call among them that has an effect, by the
//! module of std that the code outside std called. [`Program::walk`] does both
//! and says which package each call is charged to.
//! [`built`] is the walk that says what a build writes.
//!
//! # What an effect is
//!
//! A function has effects when it can reach a call to the host that is not
//! pure. `crossings.txt` has a line for each function that the host answers for
//! std, which says what it is:
//!
//! - Pure. It reads and changes nothing outside its arguments.
//! - An effect. A list names it by the module of std that the program called.
//! - Held. It acts through a value that it is given, such as a reader or a
//!   task. A list names the effect where that value is made.
//! - `dbg`, which no list names.
//!
//! A `host fn` of the program's own is an effect.
//!
//! Reading an app field is none, since the field is an input. [`Evaluation`]
//! says which fields a function reads, for a caller that has no application to
//! give it.
//!
//! What a compiler runs ahead of the program has to end, and has to answer as
//! every run would. So [`Evaluation`] sets two kinds of pure call apart: one
//! whose cost grows with the value it is given, which a limit on steps does not
//! stop, and one that answers a hash, which has another key in another run.
//!
//! # What a host function is
//!
//! A line of `crossings.txt` decides for one function, by these rules:
//!
//! - To get a handle on something outside the program is an effect: to ask for
//!   the file system that a call reaches (`fs/host.here`), for a standard
//!   stream or for a client, to dial, to listen, or to start a program. What
//!   acts through a handle that the program has is held, however long it waits.
//!   So each operation on files but `here` is held, and `std::fs` is named
//!   where `here` is called.
//! - To make state that later calls act through is an effect too, though
//!   nothing outside is touched: a sandbox, a fake of programs, a pipe, a
//!   reader over a text, an instance of a WebAssembly module. A handle does not
//!   say which kind it is of, so what acts through it is held for each.
//! - To read the clock, the machine's zone, its random numbers, the environment
//!   or what the machine is, is an effect. To write or read a time that the
//!   program has is pure, and so is a generator with a seed.
//! - To fail and not to return are no effects, and cost is none.
//! - A file that was built into the program is part of it, so reading one is
//!   held by its handle and named nowhere.
//! - A line has a class when some target of `nomi build` cannot do it
//!   ([`Class`]). What a target can answer with an error of its own, such as a
//!   terminal's size where there is no terminal, has none.
//!
//! # What the walk reaches
//!
//! [`Walk`] must miss nothing that a run can do, so it takes more than a run
//! does. A call through an interface reaches every impl. A function made into a
//! value is reached. What the machine calls by itself is reached too: showing,
//! comparing or hashing a value runs the program's own impls for the types
//! that the value's type is or holds (`held.rs`), and for every type where it
//! does not say what it holds. A failed assertion shows its operands, so it
//! reaches their `Debug`.
//!
//! What starts a walk is `main` and the boot, the tests with their boots, or
//! the functions that a host calls. A function that nothing reaches is not in a
//! list.
//!
//! What a check holds is more than what runs. Each public function of the
//! project starts a walk too, since another package can call it, but after all
//! that the program reaches, so a function that both reach keeps the way that
//! the program has to it. A value that a public function makes can leave
//! through its answer, so the bodies that the machine may run with it count. A
//! public generic function is walked once, with each type parameter held as
//! what it is bound by.
//!
//! The image that a check walks has each implementation that a call may reach,
//! whether or not the program makes a value of its type. One with type
//! parameters, of its impl or of its own, is there for the types of the call,
//! with what the call does not say held as its bounds. A public function that
//! may run a body which the image cannot hold so is an error of its own
//! ([`Undetermined`]), never one with no effects.
//!
//! # Which list holds a call
//!
//! The file that a call is written in decides, by the package that it is of.
//!
//! - A file of the project is held to `[effects.self]`, and to the entry for
//!   its module in `[effects.self.modules]`, which narrows that.
//! - A file of another package is held to `[effects.dependencies]`, and to the
//!   `effects` of the entries of `[dependencies]` through which the project
//!   reaches it, which narrow that. Several entries allow together what each
//!   does, and when one of them has no `effects` only the table holds the
//!   package.
//! - When the project holds its dependencies, a package that has an
//!   `[effects.self]` of its own is held to that too.
//!
//! A table that is not there holds nothing. A call that the tests reach is
//! allowed what `effects_in_tests` adds. One that is over several lists is told
//! of once, over the narrowest ([`lists::refusal`]), which is where it is put
//! right.
//!
//! A call that a dependency makes is told of where it is written, with each
//! place where the project's own code leads to it. `nomi effects --write`
//! writes the smallest lists that every call is within ([`lists::tightest`]),
//! so a check passes what it wrote.
//!
//! # What the callers ask
//!
//! - [`refused`] holds a program to its lists, before it is run, tested,
//!   checked or built.
//! - [`Reach`] is what the programs of a project have together, and
//!   [`Reach::report`] what `nomi effects` prints of it.
//!   [`report::of_members`] is that for each member of a workspace.
//!   For an editor that shows the manifest, [`Reach::unused`] has the names in
//!   its lists that nothing needs, and [`Reach::needed_by`] the calls that need
//!   one.
//! - [`held_by_host`] holds a program to the lists of a host that loads it.
//! - [`dependency`] is what `nomi add` and `nomi update` say of a dependency.
//! - [`Cases`] says of each test alone whether its code decides its result,
//!   what that code is, and whether it reaches a function.
//! - [`Program::marks`] is what an editor says of the effects at each place in
//!   the text, from the walks of [`Program::every_walk`].
//! - [`Evaluation`] says what stops a function from being run where nothing may
//!   happen, such as a debugger's expression.
//!
//! No function here prints, and none writes a file but through the
//! [`report::Host`] it is given.
//!
//! # The order
//!
//! Functions and calls are in the order of the source. The instances of one
//! generic function are at one place with one name, and they are in the order
//! that the walk reached them, so a report is the same each time.

mod calls;
mod case;
mod classes;
mod crossings;
pub mod dependency;
mod diagnostic;
mod edge;
mod evaluate;
mod fix;
mod held;
mod host;
mod json;
mod linked;
pub mod lists;
mod marks;
mod names;
mod problems;
mod program;
mod reach;
mod refusal;
pub mod report;
mod tree;
mod unused;
mod walk;
mod write;

pub use calls::{Calls, EffectCall, Lead, Place};
pub use case::{CaseCode, CaseReach, Cases};
pub use classes::{class_uses, unsupported, Class, ClassUse};
pub use crossings::{crossing, Cost, Crossing, Kind};
pub use diagnostic::{Diagnostic, Related, Spot};
pub use edge::{reach_text, Edge, Step};
pub use evaluate::Evaluation;
pub use fix::Fix;
pub use host::{held_by_host, HostList};
pub use marks::Mark;
pub use names::{allows, is_listed, std_names};
pub use program::{Charged, Declared, From, Home, Program, Syntax, Walked};
pub use reach::{EntryReach, Reach, Why};
pub use refusal::{refused, Refused, Undetermined, ALL_CALLS};
pub use unused::{nothing_has, Unused};
pub use walk::{
    built, host_roots, lacks, lacks_outside, main_roots, test_roots, tested, Roots, Walk,
};
pub use write::written;
