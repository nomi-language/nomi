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
//! `nomi-compile` answers from the tables of `nomi-check`.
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
//! - A block runs what it deferred as it ends. When its value is what the
//!   function or a loop's callback returns, the `RunDefer`s name that value:
//!   the machine asks it whether the exit is an error.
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
//! [`program::image_with`] also lowers functions with their type parameters
//! held as interfaces, for the walk that says what effects each has at every
//! type. A caller from outside may have a value of any type, so there a call of
//! an interface's method reaches the function of each impl of the program
//! ([`input::Checker::implementors`]), and not only of those whose values the
//! program holds as the interface. A call may have no value that chooses the
//! function: `T.make()`, or what shows or orders a value whose type is the
//! parameter. It names the interface's method and no argument (a `key_at` of
//! -1), and the walk takes every row of that method as reached. No machine runs
//! such a call. One with no rows to take is a gap: of an interface at the type
//! parameter (`Holds<V>`), or of a default that std's interface has for every
//! type.
//!
//! Some functions of std are an instruction, or a function of the host's,
//! when they are called. `lower/routes.rs` is the one list of them.
//!
//! # Calls
//!
//! The checker says where each argument goes, in what order they are worked out
//! and which parameters are left to their defaults ([`body::Call`]). An
//! argument is made what its parameter takes as it is worked out. A few are
//! converted once all are there: a collection that a call by its type's name
//! views as a sequence, and a function given to std.
//!
//! The defaults come after the written arguments, in the order of the
//! parameters. A default may read any parameter before it. One of the same
//! file is lowered at the call, and so is one that an impl's function has from
//! its interface. One of another file or of std is a function of its own
//! ([`lower::Item::Default`]) that takes the parameters before it. Where a
//! value chooses the function that a call runs, it chooses the default too,
//! since each impl may have its own.
//!
//! A function of an interface that an impl leaves out is a function for each
//! type that takes it from there. In that function `self` is the type, so what
//! it calls on `self` is found as in a function of the type's own.
//!
//! # Values of another type
//!
//! [`body::Step`] says where a value becomes one of another type, and
//! `lower/convert.rs` says what the machine has to do for it. It is one of
//! three things.
//!
//! - Nothing. The machine reads the value as either type, so only the type of
//!   its temporary changes. A struct held as an interface is such a value: it
//!   says itself which type it is. So is a list of those held as a list of the
//!   interface, whatever its length.
//! - A box. Some values do not say which impl answers for them: a list, a type
//!   that wraps another, an enum that embeds one. Such a value is held with the
//!   name of its type.
//! - A value made again of its parts, when a part has to be boxed or embedded.
//!   A `List<Circle>` is made again as a `List<Shape>` when `Shape` is an enum
//!   that embeds `Circle`, and a function is wrapped in one that converts what
//!   it takes and what it answers. A sequence is not walked for it: its
//!   elements are converted as they are asked for.
//!
//! A subtype is none of these. Its value is its base's.
//!
//! # Operators, equality and rendering
//!
//! An operator is a call of the function that its record names, and so is
//! `Equatable.equal?(a, b)` written out. The machine computes some of those
//! functions itself: the arithmetic of numbers, the joining of texts and lists,
//! and equality and order by value. `lower/routes.rs` says which.
//!
//! A type with no impl of its own is compared, hashed and shown by its shape.
//! The machine then goes over the parts, and where a part's type has an impl it
//! must call that one. For a rendering the instruction names it, one for each
//! such type inside the value. For equality and hashes the module's tables name
//! it ([`Builder::answers`]). A part held as an interface can be of any type
//! that the program makes one of, so that list is filled in once all of them
//! are known.
//!
//! # Function values
//!
//! A function that the program writes as a value keeps the app fields of the
//! place that made it. One that the builder writes to stand between two others
//! keeps none: it runs with the fields of whoever calls it, as the function it
//! stands for does.
//!
//! # Regions
//!
//! A lambda written in the call of an `Iter` function is no function of its
//! own in the image. Its body is a region of the function that it is written in
//! (nomi-image crate doc, "Regions"), so the machine runs it in that function's
//! frame, where what it captures already is. Every function is finished in one
//! place, and there `lower/regions.rs` looks at each `Iter` instruction that
//! walks a sequence. It takes in the functions that the instruction is given,
//! and those given to the stages that make its sequence:
//!
//! ```text
//! xs.map(fn x -> x * k).reduce(0, fn sum, x -> sum + x)
//! ```
//!
//! It goes by the instructions. A function value qualifies when one
//! instruction makes it, one reads it, and it has no name. Its body can have
//! regions itself.
//!
//! When its last parameter is a tuple of two and its instructions read only the
//! tuple's parts, as those of `fn (i, x) -> ...` do, it is given the parts in
//! the place of the tuple ([`nomi_image::Region::pair`]). A lambda that names
//! the tuple reads it whole, since a debugger shows the name.
//!
//! These stay functions, and are called:
//!
//! - One that has a name, or is part of a sequence that has one. A debugger can
//!   hand it to an expression, which runs it outside its function.
//! - One that is read twice, returned, stored, or given to any other function,
//!   and one that is an element or the state of an iteration
//!   ([`nomi_image::IterOp::uses`]).
//! - One that calls itself. Its cells are one set, and each call needs its own.
//! - One that a conversion wraps, since what runs is the wrapper.
//! - One inside a type's own walk, which has frames of its own.
//! - A function with a declaration, which others call.
//!
//! `Iter.loop` runs its function in the frame of its caller without a region:
//! its body is a loop of blocks (`lower/loops.rs`).
//!
//! # A type's own `each_while?`
//!
//! A source may go on to call `yield` after it has answered `False`. The
//! machine's own view of a source guards against that: later calls do not reach
//! the consumer. So an `each_while?` of an `impl Iter` starts by asking whether
//! its `yield` is guarded, and walks its source through that view when it is
//! not. However the function is called, it is guarded once.
//!
//! # Patterns
//!
//! One function lowers every pattern (`lower/pattern.rs`): an arm's, a
//! binding's, a parameter's, one of `is` or of an assertion. What it cannot
//! know from the pattern is in it already: the variant that a head names,
//! whether a rule of a subtype has to hold, and whether the pattern matches
//! every value ([`body::Pattern`]). A part is read only once the tests before
//! it have held: what a variant holds after its tag, and an element after the
//! length.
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
//! The recorded programs, which `nomi-cli`'s `tests/expect` compiles, runs and
//! compares with their records. `nomi-compile`'s `tests/lowering.rs` holds what
//! a build does with the functions that a program asks for.

pub mod body;
pub mod input;
pub mod lower;
mod made;
pub mod names;
pub mod pool;
pub mod program;
mod text;
mod valtype;

pub use lower::{Builder, Instance};
pub use made::renamed;
