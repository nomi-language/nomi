//! Nomi's IR builder: a checked program lowered to the image the machine
//! runs.
//!
//! The checker decides and the builder lowers. What a name means, which
//! function a call reaches, where a value changes its type and in what order
//! arguments are evaluated all arrive as answers. The builder works none of
//! them out again from names or syntax. What it adds is how the machine does
//! it: blocks, temporaries, copies, linkage names, and the positions and
//! variables a debugger reads.
//!
//! # What it needs of a checker
//!
//! [`input::Checker`] is all of it, in two parts.
//!
//! - [`input::Tables`]: the types, declarations, functions, impls, `once`
//!   values and files of the program, each by an id. A type is interned, so
//!   two equal types have one id. A checker may add to a table while the
//!   build goes on, so it can read a module when something first names it.
//! - Questions. `body` gives the tree of one piece of code: a function, a
//!   default, a `once`, a test. `reached` gives the function an interface's
//!   method is for one type. `shown` gives the same where the language makes
//!   the call: a hole of a string, a sort. `site` gives the checks of subtype
//!   literals. `implements` and `methods` say which functions an impl and an
//!   interface have.
//!
//! The tree ([`body`]) keeps the shape of the text, since a debugger and a
//! failed assertion show it. What the text leaves out is written in it: the
//! callee of each call with its type arguments, the steps that give a value
//! another type, the defaults a call leaves out, and the pattern types. It
//! says nothing about the IR.
//!
//! No text holds the functions a declaration implies: those of a derive, the
//! `option_from` of a type with a rule, what a `phrase`, a `noun` or an
//! `embed` declares, and the call a `host fn` of the program is. A checker gives no tree for one. Its declaration says
//! what it is ([`input::Made`]), and `made.rs` makes the tree from the type's
//! fields, variants, parents and rule. The rule itself is text, so its tree
//! is the checker's ([`input::Code::Rule`]).
//!
//! A type in a body may name the type parameters around it. [`Instance`] says
//! what they stand for, and the builder puts those types in as it reads. A
//! subtype is a rule of the checker's, so [`input::Tables::plain`] takes each
//! one to its base before anything is lowered. One place keeps it: a function
//! that reads a value of its type parameter from JSON or from texts is made
//! for the subtype ([`input::FnDecl::reads`]), and what the base's impl reads
//! is then held to the rules.
//!
//! `nomi-compile` answers from the tables of `nomi-check`. The tests here
//! answer from the Go checker's export (`tests/go/export`).
//!
//! # What a load tries
//!
//! [`program::image`] lowers a program, with what reads each of its literals
//! and what holds a value to a rule. [`program::checks`] lowers those alone,
//! by the same loop, for a compiler that calls them before there is a run.
//! The rule of a generic subtype is lowered at the bounds of its type
//! parameters, for the load to ask. A rule that needs one type there,
//! `Iter.sort` of a `List<T>`, is passed over: nothing calls it so.
//!
//! # A program with more at its end
//!
//! A debugger evaluates an expression in a program that runs, whose closures
//! hold the numbers of its functions. [`program::image_ending_in`] lowers the
//! program with a function that is new, and everything that only that function
//! reaches, after what a run calls. Two builds of one text come out alike, so
//! the functions before it have the numbers they had. A symbol, a type and a String
//! may have others: what runs matches those by their text.
//!
//! # A function, a block, a temporary
//!
//! [`Builder::function`] lowers one [`lower::Item`]. A `Frame` holds the
//! function being built. A lambda pushes a frame of its own, and what it
//! reads of the one around it becomes a capture.
//!
//! - A block has a position, a label, its instructions and its marks. Code is
//!   added to the frame's current block. Ending a block and entering the next
//!   are separate steps, so an arm that leaves needs no block after it.
//! - An expression lowers to a `Val`: a temporary and its Nomi type. The code
//!   of an expression writes no temporary but those it makes, so an operand
//!   holds its value until what it is an operand of reads it.
//! - Two kinds of temporary are written in more than one place. The result of
//!   an `if` or a `case` is written by each arm, before the block that reads
//!   it. The state of a loop is written last in a pass, when nothing of the
//!   pass is still to read it. So the rule for copies is that an operand is
//!   never one: a copy puts a value where ways meet, or gives it another
//!   type.
//! - An `if` or a `case` is a region. Each arm writes the frame's `result`
//!   and goes to the same exit block.
//! - A tuple written as what a pattern is matched against is not made when the
//!   patterns read its parts alone.
//! - `return`, `break`, `continue` and a call that never answers may stand
//!   inside an operand. A block is cut there ([`lower::exits`]).
//!
//! [`pool::Pool`] holds the image being made and puts each string, symbol and
//! type in it once.
//!
//! # Names
//!
//! Every function with a declaration has a linkage name ([`names`]):
//! the module, the declaration's path, and the types of the instance. Two
//! builds of the same text give the same names, so an image can be compared
//! with another function by function, and a function lowered alone can be put
//! in place of the one it was.
//!
//! # Instances, dispatch and std
//!
//! Nothing is lowered until it is named. Lowering a call asks for the
//! callee's symbol, and asking for a symbol the first time puts its
//! [`lower::Item`] on a list. [`Builder::take_reached`] gives that list to
//! whoever drives the build, which lowers those in turn. A generic function
//! is an item for each set of types it is called at, and a function of std is
//! an item like any other.
//!
//! A call on a value held as an interface names the interface's method. The
//! machine finds the function by the value's type in the dispatch rows, and
//! [`Builder::dispatch_row`] gives an item's row. A method with type
//! parameters is reached at the types of the call, so lowering such a call
//! reaches the function of each implementor at those types.
//!
//! [`program::image_with`] also lowers public generic functions with their type
//! parameters held as interfaces, for the walk that says what effects each has
//! at every type. There a call may have no value that chooses the function:
//! `T.make()`, or what shows or orders a value whose type is the parameter. It
//! names the interface's method and no argument (a `key_at` of -1), and the
//! walk takes every row of that method as reached. No machine runs such a call.
//! One with no rows to take is a gap: of an interface at the type parameter
//! (`Holds<V>`), or of a default that std's interface has for every type.
//!
//! Some functions of std are an instruction, or a function of the host's,
//! when they are called. `lower/routes.rs` is the one list of them.
//!
//! # What is not built
//!
//! What the builder cannot lower is an [`input::Gap`] with its reason, for
//! the whole function. An image is still made, and a run that calls the
//! function stops there. An impl that calls another at a larger type than its
//! own, which calls it back at a larger one, asks for functions without end, so
//! a type made of too many types is such a reason. The locales a program lists are for the driver to
//! add, as are the contents of the files it embeds ([`program::Made::files`]).
//!
//! # What holds it
//!
//! `tests/go` makes each program the Go checker's export has. `runs.rs` runs
//! the images of the recorded programs on the machine and compares what they
//! print with the record. This is what says a program is right.
//! `compare.rs` compares each function with the one the Go builder makes, as
//! text ([`text`]) with the copies taken out (`copies.rs`), and says where to
//! look. `tests/runs.txt` and `tests/not_yet.txt` hold what agrees.

pub mod body;
pub mod input;
pub mod lower;
mod made;
pub mod names;
pub mod pool;
pub mod program;
pub mod text;
mod valtype;

pub use lower::{Builder, Instance};
pub use made::renamed;
