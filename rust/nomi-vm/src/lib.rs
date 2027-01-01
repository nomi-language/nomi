//! The interpreter: runs the functions of an IR image over nomi-rt values.
//!
//! [`Program::load`] decodes an image and builds the tables a run reads: type
//! descriptors, the function each symbol names, the impls by type. [`run()`]
//! runs its `main` to an [`Outcome`] and the text it printed. [`run_tests`]
//! runs the tests of one or more images to the report `nomi test` prints.
//!
//! # Running
//!
//! A function is linked when it first runs (`link.rs`). Linked code is the
//! image's graph, blocks of instructions with an end each, and settles for an
//! instruction what does not change between runs of it: the function a call
//! reaches, a constant's value, the shape of the record it builds, and
//! the cell or the constant each operand reads (`fold.rs`). For a field or a
//! variant it settles the place that the static type keeps it (`parts.rs`): a
//! record of that shape is read at once, and any other by its names. When one
//! step reads the field and the record is still needed, the field is that
//! step's operand (`fields.rs`): `a.x * b.x` is one step, which looks at both
//! numbers where they stand. A tuple that is only taken apart where it was
//! made, as `case (x, y)` does, is not made at all. An operand that
//! nothing reads after is marked (`live.rs`), and the step takes its value out
//! of the cell. That is what lets a collection change in place: a `Map.put` of
//! a map that no one else holds copies nothing. A field that an update
//! replaces is taken out of its record the same way, so `{..p, m: Map.put(p.m,
//! k, v)}` copies nothing either. A comparison or a match that only a branch
//! reads is the branch's own question, and no step.
//!
//! The machine (`machine.rs`) owns a stack of frames (`frame.rs`) and steps the
//! function on top of it, one instruction after another. A Nomi call is a
//! frame, never a Rust call: the same loop goes on with whichever function a
//! call or a return leaves on top, and ends when the run waits, is over or has
//! had its turn. The loop resolves a function's code, frame and cells once,
//! when it comes to it, and puts there the answer that the function waited for.
//! A call's arguments go straight onto the stack's cells, where they are its
//! parameters. A frame's other cells hold whatever the calls before it left
//! there that needs no freeing, and `live.rs` says which functions could read
//! one before writing it. A call that returns looks only at the cells that can
//! hold something to free there (`ends.rs`). A call that nothing follows turns
//! its caller's frame into its own (`tail.rs`). When it is the function's own
//! call of itself, which is how Nomi loops, the frame stays and its parameters
//! move (`again.rs`).
//!
//! # Functions as values, and app fields
//!
//! A function value (`function.rs`) is a function, the values it captured, and
//! the app fields it keeps when it keeps them. App fields (`scope.rs`) are the
//! fields of the struct the program's boot answered. A call has its caller's,
//! or the ones the function value it calls kept. Those of the calls in progress
//! stand beside the frames, and a call that has its caller's adds none, as one
//! of a function value that kept the same: it makes its own the first time it
//! replaces a field.
//!
//! The value of a lambda whose body is a region says only which one. The region
//! reads what it captured, and the app fields, where its function has them, so
//! the value holds neither.
//!
//! # Which impl answers for a value
//!
//! A call dispatched on a value finds its function by the type that the value
//! names for itself (`dispatch` rows of the image, `program.rs`). A record's
//! descriptor has two names: the declared type's, and the instance's,
//! `main.Box<Int>`, for a type with parameters. The impl of the instance comes
//! before the one of the type.
//!
//! Some values name no type that has the impl: a List, or a value that an
//! `embeds` variant is. The compiler boxes one where it becomes an interface
//! value ([`nomi_rt::RecordKind::Boxed`]). The box has the name of the static
//! type. A dispatch reads the name and gives the function what is inside.
//! Equality, hashes and renderings look through a box too, once its name has
//! said which impl to use.
//!
//! A rendering follows the static type down through the parts of a value
//! (`render.rs`). A part whose position has a declared type is shown by that
//! type's impl. A part held as an interface is at the type that it, or its
//! box, names, and its own parts follow from there.
//!
//! `==` on two interface values, a Set's element and a Map's key go by that
//! type too: values of two types are not equal, and two of one type are
//! compared by its own `Equatable` and `Hashable` when it has them.
//!
//! # Deferred calls
//!
//! A `defer` adds a call to the frame's own list. A call that returns, fails
//! or is replaced by another stays on the stack until what it deferred has
//! run, each as a frame above it. What a boot deferred runs when the program
//! is over (`run.rs`).
//!
//! A block that ends in the middle of its function runs its own by `RunDefer`.
//! Whether a call is left through an error is asked in one place
//! (`machine.rs`, `fails`), of the value that it returns: the one a call that
//! is leaving ends with, or the one `RunDefer` names when the function returns
//! as the block ends. A call deferred for an error alone is dropped when it is
//! not (`Deferred::runs`).
//!
//! A deferred call that fails does not keep the others from running. Its fault
//! is added to how the call around it ends, but for a cancel, which stays a
//! cancel. A boot that answers leaves its deferred calls to the end of the
//! program. One that faults runs them at once.
//!
//! # Native operations
//!
//! Rendering, comparing and finding a Map's key can reach a program's own
//! `Display`, `Debug`, `Equatable` or `Hashable` impl, `Map.map_values` calls
//! the function it is given, and reading a module-level binding can run its
//! initializer. Such an operation is a frame too (`native.rs`): it asks for a
//! call, the same loop runs it, and the operation goes on with the answer, or
//! with the fault when it can. Everything a run holds between two steps is in
//! the machine's data. An operation is a frame only once it asks for a call.
//! A comparison of two values with no parts never starts one
//! ([`nomi_rt::equal_scalars`]).
//!
//! # Host functions
//!
//! An intrinsic the engine does not answer itself (`intrinsics.rs`) is one of
//! `nomi-host`, by name. A host function that needs more than its arguments
//! reaches the run through `nomi_host::Context`, which `Cx` implements
//! (`native.rs`): the program's locale data, decoded once from its image
//! (`program.rs`), the clock and the file system (`world.rs`) and the standard
//! streams (`capture.rs`). A host function that waits, for some time or for a
//! function of the program, such as an import of a WebAssembly module, is a
//! native operation around the host's (`asking.rs`). One that may run without
//! end does so through `Context::away`, so the program can end meanwhile.
//!
//! A `host fn` that the program declares itself is answered by who holds the
//! program, by its key and with its values as JSON (`answered.rs`). The image
//! has the functions that turn them, as it has an exported function's.
//!
//! `std::fs::host.run_on` runs a function with another file system in the
//! place of the program's (`within.rs`). What is in place is the run's own,
//! and a task starts with what the one that started it had.
//!
//! # Iteration
//!
//! A source or a stage of `instr Iter` answers a sequence
//! ([`nomi_rt::Seq`]), which only says what to walk. `iter.rs` holds the table
//! of the operations and the one of the domains. A terminal is one native
//! operation. It asks what the sequence knows of itself (`known.rs`), then
//! pulls elements through the stages (`pipeline.rs`) one at a time and gives
//! each to what makes its answer (`terminal.rs`, `sort.rs`). It lets the
//! sequence go when it opens it. A List or a Vector that nothing else holds
//! then gives its elements away as it is walked, and a callback that updates
//! the element it is given changes it in place. A callback says that it ended
//! early with a control signal (`control.rs`).
//!
//! The body of a callback can be a region of the function that calls it
//! (nomi-image crate doc, "Regions"). It runs in a frame of its own, as a call
//! of any function does, and that frame's cells are its function's (`region.rs`).
//! So a region's frame stands on the stack with the others, and whatever reads
//! the stack sees the same calls with a region and without one. What shows a
//! frame names the function that was called (`Activation::called`), and what
//! reads its code or its cells uses the function that holds them. When a region
//! ends and the operation calls one of the same function next, as it does for
//! each element, the frame stays and the arguments go to their cells
//! (`Machine::yields`).
//!
//! The memory that one element is done with serves the next. A window is the
//! cells of the one before it, unless something holds that one
//! ([`nomi_rt::List::slide`]). `Cx` has the list that a call's arguments stand
//! in, the nodes of a short run and the text of a short join.
//!
//! A user type's `each_while?` pushes its elements into a `yield`, so it
//! cannot be pulled as it is. Its frames are a segment of the stack of their
//! own (`frame.rs`). A call of `yield` takes the segment off the stack and
//! hands it to the terminal with the element, and asking for the next one
//! puts it back. Any number of walks can wait so, which is how a zip holds
//! both of its sides. A walk that nothing wants more of is told so and runs
//! to its end, and a fault leaves through each walk that waits, so what they
//! deferred runs.
//!
//! # Tasks
//!
//! What runs is a `Run` (`task.rs`): a stack of frames and what its native
//! code holds beside them, all owned and `Send`. What every run of a program
//! shares is the `World` (`world.rs`). A `Task` is what a program's handle is
//! of: its token, and how it ended.
//!
//! A worker (`drive.rs`) takes the run at the head of a queue
//! (`schedule.rs`) and goes on with it for a slice of steps. By the machine's
//! clock there is a worker for each core, each a thread, and they share the
//! queue. By a clock of the program's own there is one, so that the program
//! takes the same turns each time. A native operation waits by asking for it
//! (`Request` in `task.rs`), as it asks for a call. The run then leaves its
//! worker and stands in the scheduler under a number. What it waits for (a
//! `Source`: an event, a queue, a slot), the time and the token that can end
//! the wait each hold the number. The first of them to come queues the run
//! again. When every run waits and no time is left to wait for, the main line
//! fails with a report of what each waits for. A program that something
//! outside it could still end waits on, as one with an actor on its own scope
//! does.
//!
//! A queue (`queue.rs`) is what a stream's values and an actor's messages go
//! through. A put and a take that must wait stand in line in it by their
//! numbers, and the scheduler says whether one of them still waits before it
//! is given a value. A slot (`slot.rs`) holds the answer of one call to an
//! actor. `Stream`, `Actor` and `Task.map` themselves are Nomi code of std.
//!
//! A `concurrent` block and the program each have a `TaskScope` (`served.rs`),
//! which also lists the tasks that it closes as it ends: the producers of
//! streams first, then the actors one at a time, the last started first. The
//! end of a block is a deferred call (`concurrency.rs`), which waits for the
//! tasks whose handles are discarded, closes those, cancels the others and
//! fails with the first failure that nothing read. The program's scope is
//! drained after `main` and before what the boot deferred (`schedule.rs`).
//!
//! A cancel marks a token and those under it, and ends their waits. A task that
//! waits for a binding that another computes leaves so too, and the other goes
//! on. A task looks at its token when it calls a function, jumps back or has
//! walked many elements without a call, and leaves its frames with
//! `Halt::Canceled`, which runs what they deferred. A deferred call is shielded from the cancel
//! and runs whole, whether it came before the call started or while it runs, and
//! however the block ended. The task looks at its token again when the last of a
//! block's deferred calls is over. The end of a `concurrent` block has no
//! shield: a cancel ends its wait for the block's tasks.
//!
//! Two tasks may be at one queue, slot, token or binding at the same moment.
//! Each has a lock of its own, and whoever holds one may take the
//! scheduler's, never the other way around. A step holds no lock when it
//! ends, so a run that waits keeps nobody from anything.
//!
//! # Calls to an actor
//!
//! A caller and an actor share a slot. It is waiting, then answered or
//! withdrawn, and each move is made under its lock, so an answer and a caller
//! that leaves come one after the other. An answer to a slot that its caller
//! left is refused, and a caller that leaves an answered slot is told that it
//! does. Either way std's `actors` can give the answer back to the actor.
//!
//! The function that the actor runs for a call has a token of its own under the
//! actor's. A caller that leaves cancels that token alone: the function stops
//! and runs what it deferred, and the actor goes on with the state it had. A
//! cancel of the actor itself is no answer to the call, and leaves through it.
//! Any other cancel that ends the function is of a task that it awaited. None of
//! its own is there to end, so its caller is told that it trapped. The handler of
//! an HTTP request has such a token too, which its client cancels by going away
//! (`within.rs`), and the same rule.
//!
//! # Deadlock
//!
//! A program in which no task can run again is told so, with what each task
//! waits for and where. The report may miss a deadlock and never names one that
//! is none, since it ends the program. The scheduler makes it only when nothing
//! is queued, no worker holds a run, no timer is set and no run waits for
//! something outside the program. A worker counts as busy while it wakes a run,
//! so a wake in progress is never taken for none. A wait for a flush, for a
//! queue that a signal feeds, or for one that the end of the program closes
//! keeps the report away as well, except in a test.
//!
//! # Driving a program
//!
//! `run` and `run_tests` take a program to its end and sleep when nothing can
//! run. SIGINT and SIGTERM stop a program that its [`Host`] says they do, and
//! `std::signals` has the others from the same thread (`signals.rs`). A [`Session`] never waits: whoever owns it calls [`Session::pump`]
//! with a number of steps, and hears whether the program is over, has more to
//! do, or waits for a time. A page of a browser does that between frames. A
//! session starts from the bytes of an image, gives its output to a function
//! as it is written, and can be stopped. All of them run the same loop
//! (`drive.rs`).
//!
//! # Calling a program
//!
//! An [`Instance`] (`instance.rs`) is a program that has booted and stays
//! loaded, for a host to call the functions that it exports by name, any number
//! of times. Its holder drives it as a session, or has it finish what was asked.
//! Every call goes on in the one world, and one that runs past its limit is
//! stopped as a [`Stopper`] stops a run. A page holds one, and so does a Rust
//! program that embeds Nomi (`nomi-embed`), of which the WASI reactor is one.
//!
//! # Debugging
//!
//! A [`Debugger`] prepares a program to be stopped and looked at, and holds
//! its breakpoints. A [`DebugSession`] runs it, a pump at a time as a
//! `Session` does, and answers a pump that came to a stop with where and why.
//! While the program is stopped the session shows its threads, their stacks
//! and the names of each frame ([`Inspected`]), until it is told how to go on.
//! It can also start a call again, step into one call of a statement, show the
//! values between a pipeline's stages and what a capture holds so far, and go
//! back to an earlier statement.
//! `debug.rs` says how a program stops. Its functions are linked with a step
//! before each statement and before each last read, and without the passes
//! that leave a value out. A program with no debugger is linked as if there
//! were none.
//!
//! # The debugger's protocol
//!
//! `nomi-engine debug <image> [args]` has another process drive the debugger
//! ([`debug_over`], `debug/wire.rs`). The program's standard input, output and error are
//! the process's. The driver sends requests on file descriptor 3 and reads
//! answers and events on 4, a JSON object to a line. The process ends when the
//! program does, or when 3 has no writer left, which is how a driver that ends
//! takes the program with it. To end the program sooner, end the process.
//!
//! A request has an `id`, which its answer repeats, and in `do` what to do:
//! `{"id":7,"do":"stack","thread":1}`. The answer has `ok`, an object, or
//! `error`, a text: `{"id":7,"ok":{"frames":[..]}}`. Requests are done in the
//! order they come, between two statements of the program.
//!
//! | `do` | With | Answers |
//! |---|---|---|
//! | `breakpoints` | `file`, `at`: a list of `line` and `asks` | `lines`: for each the line it stops at, or null |
//! | `functions` | `at`: a list of `name` and `asks` | `functions`: for each its `functions`, `pos` and `similar` names |
//! | `exceptions` | `faults`, `assertions`, `main_errors`, `task_failures` | |
//! | `skip` | `library`: steps pass through the standard library | |
//! | `start` | for tests `tests`, with a `label` and, for some of them, `only`: their names | |
//! | `pause` | | |
//! | `resume` | `how`: `continue`, or `in`, `over` or `out` with a `thread`, or `into` with a `target` | |
//! | `back`, `reverse` | `thread` | |
//! | `restart` | `frame` | `name`: the function's |
//! | `threads` | | `threads`: `id` and `name` |
//! | `stack` | `thread` | `frames`: `id`, `name`, `pos`, `replaced` and `native`, the innermost first |
//! | `variables`, `pipeline` | `frame` | `variables`: `name`, `type`, `value`, and `text` and `bound` or null |
//! | `children` | `ref`, `from`, `count` | `children`: `name` and `value` |
//! | `captured` | `frame` | `captured`: `label`, `site`, `output`, `errors`, `transcript`, and `replay` or null |
//! | `read` | `frame`, `path`, `as` | `type` and `value`, or a null `value` |
//! | `targets` | `frame` | `targets`: `id`, `label`, `pos` |
//! | `decide` | `stops`, `text` | nothing, not even an answer |
//!
//! A `pos` has `file`, `line`, `col`, `end_line` and `end_col`, or is null. A
//! `value` has `type`, `text` and how many `parts` it has, and a `ref` to ask
//! for them by when it has any. A frame's `id`, a `ref` and a target's `id` are
//! good until the program goes on. `read` reads a name or a path of fields,
//! `account.owner.name`, and a null `value` is its answer to anything else. The
//! `text` it answers is the whole value `as` a `row` of a failed test's report,
//! or the `characters` of a String, and without `as` the short text that every
//! other `value` has.
//!
//! An event has its name in `event`:
//!
//! | `event` | With | Says |
//! |---|---|---|
//! | `stopped` | `reason`, `text`, `thread`, `pos`, `at_line`, `functions` | the program stopped, as [`Stop`] describes |
//! | `arrived` | `breakpoint`, `pos`, `run`, `replays` | the program came to a breakpoint that asks |
//! | `wrote` | `to`: `stdout` or `stderr`, `bytes` | so many bytes follow on that stream |
//! | `reads` | | the program waits for its standard input |
//! | `ended` | `status`, `error` or null | the program is over, or the engine says why it could not go on |
//!
//! A breakpoint with a number in `asks` has the driver decide each time the
//! program comes to it: a condition, a count, a line to log. `arrived` names the
//! breakpoint by that number, and the program waits for a `decide`. Until then a
//! `read` with no `frame` reads the names there, and any other request waits. A
//! `wrote` stands among the other events where the program wrote, so a driver
//! that reads the bytes as it is told of them has them in order with the stops.
//!
//! # Profiling
//!
//! A program that [`Program::profiled`] answers has its run sampled, and what
//! took its time printed when `main` is over (`profile.rs`). A thread counts the
//! milliseconds. The machine is given its steps a few at a time, and charges
//! what was counted to the stack it finds between them. A call of the engine
//! itself is wrapped when the program is linked, as a debugged program's is, so
//! a program with no profile does nothing for it.
//!
//! # Tests
//!
//! `suite.rs` runs each test on a main line of its own: its group's boot, its
//! body with the app that the boot answered, the drain of its scope, then what
//! the boot deferred. It gives what came of them to `nomi-report`, which owns
//! the report's text. A test that meets something the engine does not
//! implement is blocked, and one that runs past the time limit it was given
//! fails and says where it was (`limit.rs`): its tasks are given up, what the
//! boot deferred runs, and the next test starts.
//!
//! An assertion (`assertion.rs`) takes the rows that the instructions before
//! it recorded, and reads the function's graph for what a String's diff
//! needs. One that fails leaves a `Verdict` for the machine, which closes the
//! frame that asserted. In a test body the verdict is how the test ended. In
//! any other function it is an `Err` that the function returns
//! (`failure.rs`). A `try` that ends a test body leaves a verdict too. A
//! table of `subtests` (`subtests.rs`) is a terminal of the iteration over
//! its rows, and collects the verdict of each.
//!
//! What a program prints goes to the innermost capture (`capture.rs`): a
//! test's, or one that `io.run_captured` or `io.replay` opened, which also
//! holds the input the program reads. Outside a capture the program reads the
//! input it was started with ([`Host`]), and it draws on the display that was
//! given with it. What it prints there goes to what the host gave to take it, as
//! it is printed, or is held for the end of the run when it gave none.
//!
//! A call may have a sandbox in the place of the program's file system, or a
//! fake in the place of the operating system's programs (`within.rs`), and so
//! have the tasks it starts. `phrases.rs` finds the phrases of a program, for
//! the catalogs it loads.
//!
//! # How a run ends early
//!
//! A program's fault unwinds the frames, and each one it leaves may place it
//! at a line ([`nomi_rt::Fault`]) and runs what it deferred. An instruction,
//! construction, intrinsic or host function that is not implemented stops the
//! run, whichever task reaches it, with [`Outcome::Unsupported`] when it is reached, and never before. An
//! image the compiler does not make stops it with [`Outcome::MachineError`].
//!
//! Whoever started a run can stop it too, with the [`Stopper`] it gave the run
//! (`stopper.rs`). That cancels the main line as the program cancels a task,
//! and then the program shuts down as it does when `main` is over.
//!
//! # The engine's command
//!
//! `nomi-engine` runs the program of an image over the process's own streams,
//! as `nomi run` does (`engine.rs`). An executable that `nomi build` made of it
//! finds its program in itself (`attached.rs`).
//!
//! # Working out values
//!
//! A compiler has some functions of a program answer before there is a run of
//! it: what reads a literal, and the rule of a subtype. An [`Evaluator`]
//! (`evaluate.rs`) calls one function at a time, each in a world of its own
//! with a number of steps. Its caller finds first, with `nomi-effects`, that
//! the function has no effects.
//!
//! A debugger has one call a function where a debugged program stands
//! ([`Evaluator::call_at`]), of an image that has the program's functions and
//! more after them. That world is beside the program's: it starts with what
//! the program has come to, and nothing it does is the program's or is
//! recorded for a step back.
//!
//! # A program that grows
//!
//! A session of inputs is one program, which each input adds to
//! ([`Inputs`]). An input comes as the image of a whole program. What the
//! session's image lacks is added to it, where every function keeps its
//! number, so a value that an input left holds the function it held. Each
//! input's `main` runs in a world that goes on from the one before.
//!
//! An impl that takes the place of another gives the old one's functions its
//! bodies. A rendering for `Debug` in code from before a type's first
//! `impl Debug` names none, so in a session it asks the program's tables too.
//!
//! # A program that runs a program
//!
//! `std::compiler` needs the compiler, which depends on this crate. The binary
//! that has one registers it ([`nomi_host::compile_with`]), and it runs what it
//! made with [`run_for_another`]. `nomi-engine` registers none, and
//! `nomi-engine-compiler`, a binary of `nomi-compile`, is the same command
//! ([`engine`]) with one.

mod again;
mod answered;
mod arith;
mod asking;
mod assertion;
mod attached;
mod capture;
mod collections;
mod compare;
mod compiled;
mod concurrency;
mod control;
mod debug;
mod drive;
mod ends;
mod engine;
mod evaluate;
mod failure;
mod fields;
mod fold;
mod frame;
mod function;
mod inputs;
mod instance;
mod intrinsics;
mod iter;
mod json;
mod known;
mod limit;
mod link;
mod live;
mod machine;
mod make;
mod native;
mod once;
mod output;
mod outside;
mod parts;
mod phrases;
mod pipeline;
mod profile;
mod program;
mod queue;
mod range;
mod region;
mod render;
mod run;
mod schedule;
mod scope;
mod served;
mod signals;
mod slot;
mod sort;
mod stopper;
mod subtests;
mod suite;
mod tail;
mod task;
mod terminal;
#[cfg(test)]
mod testing;
mod threads;
mod types;
mod within;
mod world;

pub use answered::{HostCaller, HostCalls};
pub use attached::{
    attach_to_module, attached_image, attached_to_module, attached_trailer, section_length,
};
pub use capture::{CaptureView, ReplayView};
pub use compiled::{compiled_head, compiled_image, compiled_program, COMPILED};
pub use debug::{
    debug_over, read_path, Arrival, Breakpoint, Captured, Child, DebugSession, DebugThread,
    Debugged, Debuggee, Debugger, Decides, Exceptions, FrameId, FunctionBreakpoint, Hit, Inspected,
    Named, Position, Reason, Resume, StackFrame, StepTarget, Stop, TargetId, Typed, Variable,
    Wires,
};
pub use drive::Pumped;
pub use engine::engine;
pub use evaluate::{held, Evaluator, Standing, Stopped};
pub use inputs::{Input, Inputs};
pub use instance::{Answer, Exported, Instance, Refusal, Unanswered};
pub use intrinsics::is_answered;
pub use json::Json;
pub use nomi_host::{standard_input, Standard};
pub use output::{drop_standard, write_standard, Output, Sink};
pub use phrases::phrase_tables;
pub use program::Program;
pub use run::{run, run_for_another, run_on, Outcome, Ran, Session};
pub use schedule::{Clock, Pace};
pub use signals::hear_command_stops;
pub use stopper::Stopper;
pub use suite::{run_tests, run_unit, text_report, Cases, Reports, TestFile, Tested, Unit};
pub use world::Host;
