//! Nomi's checker: what each name means, what each type is, and what a
//! program does wrong.
//!
//! `docs/spec.md` says what the language is. This doc says how the checker is
//! made and what its stages rely on of each other. What one rule does is in the
//! doc of its module.
//!
//! # A program
//!
//! [`source::Sources`] is the parsed files. It is made first and then only
//! read. [`program::Program`] is what the checker knows of them: one table
//! for each kind of thing. A stage reads the sources and the tables before
//! its own, and fills its own.
//!
//! Everything has an id: a file, a scope, a declaration, an impl, a type and
//! a type parameter ([`arena`]). A table refers to another by id and never
//! holds a part of it. Syntax is named by a file and a node's id, since node
//! ids start again in each file.
//!
//! # The stages
//!
//! 1. [`scope`] binds names. It makes a [`program::Decl`] for each
//!    declaration, a [`program::Impl`] for each impl, and a scope for each
//!    file and each block that declares or imports something. It resolves
//!    imports. It reads no type but the name at its head.
//! 2. [`declare`] works out what each declaration says: a
//!    [`program::Meaning`] for each declaration and a [`program::ImplHead`]
//!    for each impl.
//! 3. [`variance`] works out how each generic type varies with its
//!    parameters, which needs every type's parts.
//! 4. [`coherence`] holds the impls of the whole program to each other: which
//!    ones a package may write, and that no two answer for the same type.
//! 5. [`made`] notes what each impl that no text writes does, and
//!    [`rules::derives`] refuses a derive that nothing can write.
//! 6. [`body`] checks what is inside functions, tests, defaults, rules and
//!    `once` values: what each name stands for and the type of each
//!    expression. Its answers are `Program::uses`, `Program::locals` and
//!    `Program::values`, by place and by node. It also types the parameters,
//!    fields and `once`s that `Program::untyped` lists, whose type is that of
//!    their value. A body that reads one has it typed first. Until then its
//!    type is `TypeKind::Unknown`, which unifies with anything. What it
//!    decides on the way it notes as a step of [`elaborate`]. An impl's
//!    functions are held to its interface's here ([`conformance`]).
//! 7. [`rules`] holds each file whose bodies are typed to the rules about
//!    whole bodies. It reads the tables and decides no type or callee.
//!
//! [`check`] runs them. A stage covers every file before the next begins, so
//! files may import each other.
//!
//! # Declarations and what they mean
//!
//! A `Decl` is what the text alone says: a name, a kind, a place, a
//! visibility. A `Meaning` is what that comes to in types. They are two
//! tables because a type may name one whose meaning is not worked out yet.
//! An enum's variants and an interface's functions are declarations of their
//! own, so whatever a name can lead to has a `DeclId`.
//!
//! An alias, a `type`'s inside and a parameter's default are worked out when
//! something first asks for them, and one that asks for itself is a cycle
//! with an error. Everything else goes in the order of the text.
//!
//! # Types
//!
//! A type is interned in [`types::Types`]: one [`arena::TypeId`] is one type,
//! and equal types have equal ids. A type never changes. A declared type is
//! its declaration's id and its arguments. Its fields, variants or parents
//! are the declaration's meaning, looked up and never copied into the type.
//! That is why recursive types need no unfinished form.
//!
//! `Int`, `List` and `Bool` are declared types like any other. The rules that
//! single out a declaration of std ask [`known::Known`] for it.
//!
//! A type parameter is an id too, and its name is only for messages: two
//! functions that write `<T>` have two parameters. The functions in a type's
//! body share the type's own.
//!
//! # Type variables
//!
//! An [`infer::Infer`] holds the variables of one body or one question, what
//! each stands for, and a log of what was solved. A trial takes a snapshot
//! and rolls back to it. Types stay immutable: `Infer::resolved` makes the
//! type with the variables replaced. The module's doc tells its two kinds of
//! variable apart.
//!
//! A rule may meet a value whose type is still a variable: the callback of a
//! fold that starts from `None` reads the state before it says what the state
//! holds. A member of such a value, and an operator with such a left operand,
//! wait (`body::waits`). Each has a variable of its own until the call around
//! it has solved its type parameters or the body ends. Then the code that
//! checks a known type checks it and records what it records there. What
//! stays open is an error (`body::undetermined`).
//!
//! # Impls
//!
//! An impl is one record wherever it comes from: a block, the functions in a
//! type's body, a `derive`, or a conversion the language gives a type with a
//! rule. [`program::ImplOrigin`] says which, so a message can name the text
//! that caused it. A declaration the checker makes has no node, and its place
//! is that text's. No syntax is written for it: what such a function does
//! follows from its `ImplOrigin` and the type's meaning. `Program::made` has
//! the rest that lowers it, by impl, and `Program::given` what a `phrase`, a
//! `noun`, an `embed` and a `host fn` stand for ([`made`]).
//!
//! A call in a generic body names an interface and a type parameter.
//! [`reach`] finds the function that runs for an instance of the body.
//!
//! `Program::answers` finds the impls of an interface for a type by both ids.
//!
//! # Diagnostics
//!
//! A [`diagnostic::Problem`] holds what is wrong as values, in one enum. Its
//! code, its arguments and its text are worked out from it in one place. No
//! stage formats a message and nothing recognizes an error by its text.
//!
//! A family of messages has an enum of its own in it: a value whose type its
//! place does not take ([`misfit`]), a call or a literal that cannot build
//! what it names ([`refusal`]), a pattern no value fits ([`mispattern`]), an
//! expression or a pattern written as it may not be ([`misshapen`]), a value
//! that nothing shows to keep its type's rule ([`unproven`]), a `return`, a
//! `try` or an assertion with nothing to leave ([`exit`]), a type that lacks
//! an impl ([`lack`]), patterns that leave out a value ([`coverage`]), an impl
//! that is not what its interface asks for ([`conformance`]), impls that
//! cannot stand together ([`coherence`]), and one for each module of
//! [`rules`].
//!
//! A diagnostic is a problem at a place, from its start to its end. One that
//! is said at a point ends where the token there does. [`advice`] holds the
//! arguments and the hints that follow from the problem alone. The help that
//! its place decides, such as the name in scope a misspelled one is close to,
//! and the fix, which is a list of edits, are the diagnostic's own. So are the
//! other places it speaks of ([`related`]), such as where an import or a
//! parameter is. [`render`] writes a diagnostic as `nomi check` prints it.
//!
//! What is said of a program that is right, a warning or a hint, is a problem
//! too ([`aside`]). `Program::warnings` has those, and `Program::diagnostics`
//! the errors.
//!
//! What the text of a phrase, a noun or a catalog's entry says is checked by
//! nomi-phrase, which needs what CLDR knows of every locale the package may
//! list: its plural rules, the genders and the cases of its nouns, and what it
//! falls back to. [`source::Sources::set_locale_data`] gives it, and without
//! it no text is checked. A diagnostic in a catalog names the catalog and a Nomi
//! file of its package: the one it is for, or the package's first where the
//! catalog is one that nothing reads ([`source::Unread`]).
//!
//! Errors are in the order they are found, and `check` then sorts them by file
//! and by stage. The order is part of what is printed, so the walk of a body
//! keeps it: what is checked first is said first. A name that a statement binds,
//! by itself or by a pattern, has its whole type settled when the statement
//! ends, and is reported there when a part of it is not known. One that an `if`
//! or an arm binds may have its type from the rest of the body, and is reported
//! at the end of its file.
//!
//! # Diagnostic codes
//!
//! A code names a kind of problem for whatever acts on one, and its arguments
//! are the values that such a reader needs. A problem that nothing acts on has
//! no code. A tool reads the code, the arguments and the fix, and nothing reads
//! the message, so a message can be reworded freely. A code has an explanation
//! in `nomi-mcp`'s `explain`.
//!
//! A fix is a list of edits, made where the problem is, by the code that knows
//! what the text should say. One marked as a rename is of a declaration's name,
//! and an editor applies it to every use.
//!
//! # Warnings and advice
//!
//! A program that checks may still be told something ([`aside`]). A warning is
//! of a program that likely does not do what its writer meant: `$name` in a
//! string where a value `name` is in scope, or an `embed` whose directory does
//! not exist. Every way of running the program says it, and a build refuses
//! the second. Advice is of a program that means the same either way: a type
//! parameter that an interface value stands for, an `as` that changes nothing,
//! an `Option` that a subtype makes needless. Only an editor and
//! `nomi check --hints` give it, and nothing fails for it.
//!
//! # Elaboration
//!
//! `Program::elaboration` holds every step of a body that the text leaves out:
//! what a call reaches, with its type arguments, what fills each parameter
//! and which defaults are filled in, the impl that answers for an operator,
//! how a value is shown, a conversion, and what a subtype's rule is checked
//! for. [`elaborate`] has a table for each kind. A decision is noted in the
//! one place that makes it, by the node it is about, and rolled back with the
//! trial that made it. Whether a type has an impl that a step needs is asked
//! once, when the body ends and the step's types are closed, so an error of a
//! missing impl comes from the record that needs it.
//!
//! What lowers a body reads these tables, the declarations and the types, and
//! none of this crate's rules.
//!
//! # Calls and their type parameters
//!
//! Whatever is called, and however it is written, is one callee with
//! parameters, and the value a pipe passes is its first argument
//! (`body::call`). So a stage of a pipe has the records and the errors of the
//! call it means, and one rule places arguments and one solves type
//! parameters. That value is checked before the other arguments, for what the
//! call's type arguments say of its parameter, or the type that qualifies the
//! call (`Checker::first_param`). So is the left operand of an operator
//! interface's function, piped or not. A parameter that either says stays as it
//! is said: an argument of another type is an error and does not widen it
//! (`Opening::written`).
//!
//! A call's type parameters come from its arguments first. What its place asks
//! of the result is worked out before them, as a seed, and is kept back. An
//! argument is told only the part of it that the argument cannot say by itself:
//! what the parameters of a lambda are, what an empty list holds, which enum
//! `.Circle` is of. A parameter that the result holds where no other type will
//! do is the exception, and takes the seed before any argument, since a value
//! cannot be converted there afterward. What the arguments leave open the seed
//! fills at the end. The call is noted at the instance the arguments gave, and
//! its result meets its place as any other value does.
//!
//! Arguments are checked in an order that lets one help another
//! (`body::order`), and run in the order they are written.
//!
//! A type parameter that nothing decides is an error only where a value of it
//! is made (`body::undetermined`). Anywhere else the body closes it when it
//! ends: with `Int`, or with `Unit` where `Int` does not meet its bounds. A
//! record has the closed type, so what is passed and what takes it are built
//! at one instance. `Place::open` says that the text did not decide it.
//!
//! # Number literals
//!
//! A number literal takes the number type that its place asks for: whole
//! numbers any of them, `2.5` and `25%` a `Float` or a `Decimal`, `1d` a
//! `Decimal` alone. Arithmetic on literals alone passes what is asked of it to
//! each of them, so `7 / 2` is a division of floats where a `Float` is asked
//! for. With nothing asked for, all take the type of the one that gives way
//! least: `1 + 2.5` adds two floats. The type is the literal's in
//! `Program::values`, and what lowers one never reads its spelling to find it.
//! A place for a subtype asks for its base, and the value is then held to the
//! subtype's rule.
//!
//! # What answers for an interface
//!
//! An operator, a call of an interface's function, that function named as a
//! value, a value in an interpolation and a bound ask one question of a type:
//! what answers for it.
//! `Infer::reached` is the one place that says, for a body when it ends and for
//! an instance of a generic one ([`reach`]). So `a == b` and
//! `Equatable.equal?(a, b)` always agree. In this order it is
//! ([`elaborate::Reach`]):
//!
//! - the type's impl: the one the use chose, or the only one, or among several
//!   the one with the interface's arguments. A written impl stands before a
//!   derived one, and either before the `Debug` that an opaque type has of its
//!   own.
//! - the instance's own, for a type parameter, and what the value holds, for
//!   an interface.
//! - the type's shape, for a tuple, a record and a function. A declared type
//!   with no impl has `Equatable`, `Hashable` and `Debug` by its shape too, and
//!   so has one that derives them or `Display`: such a derive is an impl with
//!   no functions, which the runtime answers from the parts.
//!
//! Every type has `Debug`. A type has equality unless it holds a function, an
//! `Iter` or a handle (`parts`), and a type with an `Equatable` that is a
//! body of its own answers for whatever it holds. A hash must agree with
//! equality, so a type with such an `Equatable` has no `Hashable` until it
//! writes one. What may be an element of a set or a key of a map, and what
//! meets a bound of `Hashable`, is one question.
//!
//! An impl that answers by the shape asks the interface of the type's parts,
//! and one with a body asks only its own `where` (`body::demand`). Every
//! missing impl is found from the record that needs it, and is said once for
//! the program. A type is asked by its declaration and never by its name, so a
//! program's `Error` never answers for another file's.
//!
//! # A type's own functions
//!
//! The functions in a type's declaration are an impl with no interface.
//! `Type.name` is the type's own function before any interface's, so a call
//! of one goes through no interface and is never ambiguous. A type may not
//! have a function of its own with the name of one that an interface gives it
//! ([`coherence`]). `impl Name` without a `for` is only for an interface, in
//! the file that declares it.
//!
//! # Names of std
//!
//! A rule about something of std asks for its declaration, by [`known::Known`]
//! or by the declaration that a call's record names. So an import under another
//! name keeps the rule, and a program's own type of the same name does not
//! take it on.
//!
//! # Values of a type with a rule
//!
//! A subtype, a `type` with a rule and a struct with one have values that keep
//! the rule. One comes to be in three ways. A literal is held to the rule when
//! the program is compiled: every part of it is a literal, or its form alone
//! proves the rule, as `[x]` does for a `NonEmptyList`. Any other value goes
//! through the type's `option_from`, which nobody writes ([`made`]). And a
//! function may give back one that was made so. A default that makes one of its
//! implementors with `self(x)` checks nothing, so such a type writes that
//! function itself.
//!
//! Every literal has one record, a [`elaborate::Ruled`], with the rules of each
//! type it is made through, each once and after those it is over. It is noted
//! where the literal is written. The checker does not run a rule: what compiles
//! the program does, from the record. A literal whose type names a type
//! parameter has no arguments to be checked at, and is an error. An opaque
//! type's `option_from` makes a value, so outside the type's file it is refused
//! as every other form that builds one is.
//!
//! A subtype is a static fact. Its value is its base's, and it has its base's
//! impls, but for those of an interface that makes a value of the type
//! ([`program::Program::maker_of`]): the base's would make one that no rule has
//! checked. So `Parse.parse<Port>` is an error, and `Iter.sum` of ports is an
//! `Int`. `FromJson` is read at the base and then held to the subtype's rules.
//! A subtype converts to what it narrows, inside a container too, and nothing
//! converts back but by a proof.
//!
//! # What is proven of a value
//!
//! A number has a [`range::Range`], from its literals, its type, the tests
//! around it, exact arithmetic and a few functions of std. A collection and a
//! text may be known to hold something. Where a range rests on more than
//! literals, the value has the narrowest subtype of std that the range proves,
//! and a value whose range proves the subtype asked for is one. A binding never
//! changes, so what is known of it is true wherever it is read, and nothing is
//! worked out to a fixed point. No fact relates two bindings.
//!
//! A test proves something of a local where it is true, and something else
//! where it is false ([`body`]'s `narrow`): a comparison with a constant, a
//! pattern, `is`, an `assert`, and a call of the function that is a subtype's
//! rule. The same facts serve the branches of an `if`, the right side of `and`
//! and `or`, the arms of a `case` after one that did not match, and what
//! follows a branch that leaves. They change the types that `Program::values`
//! has for the reads, so nothing that lowers a program knows of them.
//!
//! The right side of `/` and of a shift is a subtype that std's impl names,
//! `NonZeroInt` or `NonNegativeInt`, so a checked program does not divide by
//! zero. The machine checks all the same.
//!
//! Where values meet with no type written, the branches of an `if` or the items
//! of a list, two subtypes join as the nearest type that both are.
//!
//! # Patterns
//!
//! Whether a pattern matches every value, whether a `case` has an arm for each,
//! and whether an arm can be reached are one question of one matrix
//! (`body::cover`). A binding without an `else` needs a pattern that always
//! matches, and one with an `else`, an `if` and an `is` need one that may not.
//! Where the matrix cannot tell, as for the rule of a subtype, the pattern
//! counts as covering nothing, so only an arm that is surely dead is refused.
//! What a pattern's verdict is, the value's type and the variant or the subtype
//! its head names are its record ([`elaborate::Pattern`]).
//!
//! # `if` without `else`
//!
//! Such an `if` is a statement and gives `Unit`. A branch with another value is
//! an error, with an edit: `_ = ` before a value that a statement drops, or
//! `else None` where the branch gives an `Option`.
//!
//! # A bare `todo`
//!
//! `todo "reason"` is syntax. A bare `todo` is parsed as a name, since only
//! scope says whether a binding is called so. Where none is, each stage reads
//! the name as the placeholder. The tree is never changed, so checks can share
//! it.
//!
//! # Rules that follow what runs
//!
//! A `once` that reads itself, an iterator without an end and a function that
//! never returns are found by following calls. Each of these rules reports only
//! what it can show. Where the function of a call is chosen as the program
//! runs, by a function value, an interface's value or a type parameter, it says
//! nothing, and the machine still stops a program that goes wrong there. The
//! rule about the application's fields ([`rules::apps`]) is the other way
//! around: it must miss no read, so it follows a call of an interface's
//! function into every impl.
//!
//! What a body does with a resource or a task ([`rules::resources`],
//! [`rules::tasks`]) is a rule about that body alone. It follows every path
//! through it and looks into no function that it calls, so what a call does
//! with a value given to it counts for nothing.
//!
//! # Visibility
//!
//! A declaration is public, internal to its package or private to its file, and
//! [`program::Program::sees`] is the one answer to who may name it: for an
//! import, a name after a file's, a function of a type, a hint and an editor's
//! completion. The help for a name that is not seen says what to write on the
//! declaration only where the reader can edit it. A package that was fetched is
//! not the reader's. A `pub import` never widens what it names, and a signature
//! names no type that fewer files see ([`rules::visibility`]).
//!
//! # What is left out
//!
//! A type that nothing decided is `_` in a message.
//!
//! An error is reported once, where it is. A value of a subtype whose parent is
//! unknown, a lambda whose result is unknown, a name inside a literal without
//! field names, and a tag inside an expression written at file level get no error
//! of their own beside it. The bare `..` of an update by a function that an
//! import did not find does.
//!
//! # A file with syntax errors
//!
//! [`source::Sources::add_broken`] takes a text that the parser refuses, with
//! what the parser recovers of it. The file's errors are in `Source::errors`,
//! and every stage reads the rest as it reads any file. `Source::damaged` has
//! the declarations that lost a part. A problem in one of those says what the
//! parser passed over, so [`check`] drops it, after every stage has run.
//!
//! A stage calls itself for what is inside an expression, so the parser bounds
//! how deep a tree is (`nomi_syntax::parser::MAX_DEPTH`). A stage that goes
//! from a declaration to the one it names, as the type of a `once` leads to
//! another's, counts those levels too and reports a chain that is too long.
//! Checking takes up to 8 MB of stack in a release build. `tests/std/broken.rs`
//! holds that.
//!
//! # A language server
//!
//! `nomi-query` answers what an editor asks about a place, from the tables of
//! a finished `Program`. Two of them are for it alone. `Program::frames` has
//! each part of the text that sees names of its own: a declaration, a block, an
//! arm, a lambda. A frame is noted where the body stage leaves it, with its
//! extent and its names in the order they were bound. `Program::labels` has
//! what a label names where the text writes no value (`Point{x:, y:}`), since
//! `Program::uses` has the value there. It also has the parameter that each
//! argument's label names.
//!
//! Each stage's answer for a file depends on that file and on the earlier
//! stages' answers for the files it reaches, which is what a cache per stage
//! would be keyed by. [`check_bodies_of`] checks the bodies of some files
//! alone. A clone of [`source::Sources`] shares the parsed files, and
//! [`source::Sources::add_kept`] takes one of an earlier read, so replacing one
//! leaves the others parsed. It shares what is known of std too (below). A
//! check that an edit has made outdated ends by [`source::Sources::stop`]. The
//! ids of a program's own files are only good for one `Program`: to keep a
//! stage's tables of them over an edit, the declarations of each file need ids
//! that do not depend on the files before it.
//!
//! # A session
//!
//! The inputs of a REPL are files that read to who types them as one
//! ([`source::Sources::read_as_one`]). One question, `Sources::are_one`,
//! decides it for each rule that asks whose file something is: what is
//! private, the inside of an opaque type, where an impl or a derive may be, and
//! what a hint names. Each input was checked as an entry, so an error or a
//! warning is only of the newest.
//!
//! # What a run checks
//!
//! Std's bodies and rules are four fifths of a check of all of std and a small
//! program, and a run reaches few of them. [`check_to_lower`] leaves the bodies
//! of the files that its caller does not pick, and says nothing of them. The
//! pick comes once the names are known, so it can follow what a file imports, as
//! the tests of a file of std need. [`Bodies`] checks
//! one of them when what lowers the program first asks for it: a function, a
//! `once`, or a type's defaults and rule. The checker asks too, for each
//! function that a program with a `boot` may run, since that one can call the
//! program's own code, which can read the application. `Program` keeps what the
//! declaration and the body stage know beside its tables, so that the stages go
//! on where they were. [`check`] leaves none, and the tests hold std to it.
//!
//! A module of std is parsed when something first asks for its tree
//! ([`source::Tree`]), once for every clone and thread. A program that takes a
//! part of std (`Sources::takes_part_of_std`) has the modules that its imports
//! lead to and those every program has, which `scope::std_reached` finds: it
//! asks for the tree of each module that it comes to, on every core. The other
//! modules keep their ids and are absent from the `Program`. A message can name
//! what a program does not reach, as a hint that says which module to import
//! does, so a program that has an error or a warning is checked again with the
//! whole of std, and what is said of it does not depend on the part.
//!
//! What reads the whole of std has every module: a language server, the
//! reference, `compiler.check` and `compiler.run`, and a check or the tests of
//! std itself. A check that has them all knows which ones the program does not
//! reach (`Program::beyond`), and a type has no function there from an impl in
//! one of them. The files that are not reached have those of each other
//! (`Program::reaches`), so std's own bodies are checked as they are written.
//!
//! What a check finds of the declarations of some modules of std is the same
//! for every program that has just those, so it is found once for a process.
//! [`source::Sources::keep_checked`] has the first check of a program with a set
//! of modules keep the `Program` of a check of those alone, and the check of
//! each program with that set starts from a copy of it. Std's files come first,
//! so what is new in each table comes after what was there, and
//! `Program::new_files`, `new_decls` and `new_impls` are what a stage goes over.
//! Without a kept `Program` everything is new, and the stages are the same.
//!
//! What each part of a run takes is in the nomi-compile crate doc, "Start-up".
//! Checking std's bodies and rules as well takes 300 ms more.

pub mod advice;
pub mod arena;
pub mod aside;
pub mod body;
pub mod coherence;
pub mod conformance;
pub mod coverage;
pub mod declare;
pub mod diagnostic;
pub mod elaborate;
pub mod exit;
pub mod infer;
pub mod known;
pub mod lack;
pub mod made;
pub mod misfit;
pub mod mispattern;
pub mod misshapen;
pub mod names;
mod parts;
pub mod print;
pub mod program;
pub mod range;
pub mod rational;
pub mod reach;
pub mod refusal;
pub mod related;
pub mod render;
pub mod rules;
pub mod scope;
pub mod source;
pub mod subtype;
mod suggest;
mod table;
mod template;
pub mod types;
pub mod unchosen;
pub mod unguaranteed;
pub mod unproven;
pub mod unreached;
pub mod variance;

use nomi_syntax::ast::{Call, Head, Node, NodeKind};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use diagnostic::{Diagnostic, Problem};
use lack::Lack;
use mispattern::Mispattern;
use rules::entry::Misstart;
use rules::repeats::Miswritten;
use rules::visibility::Unseen;
use table::{HashMap, HashSet};
use unreached::Unreached;

/// Runs every stage over `sources`.
pub fn check(sources: &source::Sources) -> program::Program {
    check_bodies_of(sources, |_| true)
}

/// [`check`], with the bodies of only the files `wanted` names. What they
/// need of another file's values is worked out all the same.
pub fn check_bodies_of(
    sources: &source::Sources,
    wanted: impl Fn(arena::FileId) -> bool,
) -> program::Program {
    let files = |_: &program::Program| sources.ids().filter(|&x| wanted(x)).collect();
    of_program(sources, files, false)
}

/// [`check_bodies_of`] the files that `whole` picks, in the order of their ids,
/// from what is known of the names of each file. A body of another file is
/// checked when something asks [`Bodies`] for it, or when it may read a field of
/// the application.
pub fn check_to_lower(
    sources: &source::Sources,
    whole: impl Fn(&program::Program) -> Vec<arena::FileId>,
) -> program::Program {
    of_program(sources, whole, true)
}

/// The bodies that [`check_to_lower`] left, each checked when it is first
/// asked for.
pub struct Bodies<'a>(declare::Declaring<'a>);

impl<'a> Bodies<'a> {
    pub fn of(sources: &'a source::Sources, program: &mut program::Program) -> Bodies<'a> {
        let mut declared = declare::Declaring::over(sources, std::mem::take(program));
        std::mem::swap(&mut declared.program, program);
        Bodies(declared)
    }

    /// Puts into the tables of `program` what is found of `decl`: its body,
    /// the defaults of its parameters or its fields, and its rule.
    pub fn check(&mut self, program: &mut program::Program, decl: arena::DeclId) {
        std::mem::swap(&mut self.0.program, program);
        body::demand(&mut self.0, decl);
        std::mem::swap(&mut self.0.program, program);
    }
}

/// Runs the stages over the files that the program has: its own, with those of
/// std that it reaches or with all of them. What is said of a program can name
/// what it does not reach, such as the module that has a type it lacks, so one
/// that something is said of is checked again with the whole of std.
fn of_program(
    sources: &source::Sources,
    whole: impl Fn(&program::Program) -> Vec<arena::FileId>,
    leaves: bool,
) -> program::Program {
    let std: Vec<_> = sources.ids().filter(|&x| sources.is_std(x)).collect();
    let reached = scope::std_reached(sources);
    let (part, beyond): (Vec<_>, Vec<_>) = std.iter().partition(|x| reached.contains(x));
    if sources.takes_part_of_std {
        let known = sources.checked(&part);
        let program = stages(sources, (&part, HashSet::default()), known, &whole, leaves);
        let is_said = !program.diagnostics.is_empty() || !program.warnings.is_empty();
        if !is_said || sources.is_stopped() {
            return program;
        }
    }
    sources.parse(&std);
    stages(
        sources,
        (&std, beyond.into_iter().collect()),
        sources.checked(&std),
        whole,
        leaves,
    )
}

/// Runs the stages over `sources`, of whose files of std the program has only
/// `std`. They go on from `checked`, what a check of those alone found.
fn stages(
    sources: &source::Sources,
    (std, beyond): (&[arena::FileId], HashSet<arena::FileId>),
    checked: Option<std::sync::Arc<program::Program>>,
    whole: impl FnOnce(&program::Program) -> Vec<arena::FileId>,
    leaves: bool,
) -> program::Program {
    let mut program = checked
        .map(std::sync::Arc::unwrap_or_clone)
        .unwrap_or_default();
    program.leave_out(sources, std);
    program.beyond = beyond;
    program.go_on();
    let inside = scope::run(sources, &mut program);
    let scoped = program.diagnostics.len();
    let mut declared = declare::run(sources, program);
    variance::run(sources, &mut declared.program);
    coherence::run(&mut declared);
    made::run(&mut declared);
    rules::derives::derives(&mut declared);
    let mut files = whole(&declared.program);
    files.retain(|&x| declared.program.has(x));
    let bodies = declared.program.diagnostics.len();
    rules::apps::apps(&mut declared);
    let ran = body::run(&mut declared, &files);
    if sources.is_stopped() {
        return declared.leave();
    }
    if leaves {
        let mut others = declared.program.files_of(sources);
        others.retain(|x| !files.contains(x));
        body::leave(&mut declared, others);
    }
    let mut found = Found {
        whole: declared.program.diagnostics.split_off(bodies),
        types: Vec::new(),
        scopes: Vec::new(),
        files: Vec::new(),
        inside,
        placed: ran.parts,
    };
    // The value of a `once` that says its type is checked before the bodies.
    found.placed.extend(ran.valued.into_iter().map(|x| {
        let at = once_around(&sources[x.file], x.pos);
        (at.unwrap_or(x.pos), x)
    }));
    found.types = declared.program.diagnostics.split_off(scoped);
    found.scopes = std::mem::take(&mut declared.program.diagnostics);
    let mut start = 0;
    for (&file, end) in files.iter().zip(ran.ends) {
        let rest = found.whole.split_off(end - bodies - start);
        found.files.push(OfFile {
            file,
            names: Vec::new(),
            bodies: std::mem::replace(&mut found.whole, rest),
            late: Vec::new(),
        });
        start = end - bodies;
    }
    rules::exports::names(&mut declared, sources);
    let twice = std::mem::take(&mut declared.program.diagnostics);
    let scopes = [&found.scopes[..], &found.inside[..]];
    rules::unused::unused(&mut declared, &mut found.files, scopes);
    let mut walks = rules::apps::Walks::default();
    let mut arcs = rules::onces::Arcs::default();
    for of in &mut found.files {
        rules::apps::roots(&mut declared, of.file, &mut walks);
        rules::onces::cycles(&mut declared, of.file, &mut arcs, &mut walks);
        if Some(of.file) == sources.entry {
            rules::tasks::tasks(&mut declared, of.file);
        }
        of.late.append(&mut declared.program.diagnostics);
        of.late
            .extend(twice.iter().filter(|x| x.file == of.file).cloned());
    }
    let mut disagreeing = rules::keywords::agreement(sources);
    for of in &mut found.files {
        of.late
            .extend(disagreeing.remove(&of.file).into_iter().flatten());
    }
    rules::asides::asides(&mut declared, &files);
    let mut program = declared.leave();
    program.diagnostics = found.in_order(sources);
    whole_tokens(sources, &mut program.diagnostics);
    // A derive that nothing can write leaves out what others use, and a name
    // of the language's that means another type makes what follows wrong
    // wherever it is used. A file with syntax errors says it all, since only an
    // editor asks for one.
    let is_whole = sources.ids().all(|x| sources[x].errors.is_empty());
    let derive = |x: &Diagnostic| matches!(x.problem, Problem::Underivable(_));
    let reserved = |x: &Diagnostic| matches!(x.problem, Problem::ReservedName { .. });
    for alone in [derive, reserved] {
        if is_whole && program.diagnostics.iter().any(alone) {
            program.diagnostics.retain(alone);
        }
    }
    let whole = |x: &Diagnostic| x.catalog.is_some() || !sources[x.file].is_damaged(x.pos);
    program.diagnostics.retain(whole);
    if sources.session.is_some() {
        let is_new = |x: &Diagnostic| Some(x.file) == sources.entry;
        program.diagnostics.retain(is_new);
        program.warnings.retain(is_new);
    }
    program
}

/// Gives each problem that names only a point the token that starts there:
/// most are said at a name or a keyword.
fn whole_tokens(sources: &source::Sources, problems: &mut [Diagnostic]) {
    let mut ends: HashMap<arena::FileId, HashMap<Pos, Pos>> = HashMap::default();
    for x in problems.iter_mut().filter(|x| !x.end.is_known()) {
        let ends = ends
            .entry(x.file)
            .or_insert_with(|| render::token_ends(&sources[x.file].text));
        x.end = ends.get(&x.pos).copied().unwrap_or_default();
    }
}

/// What is wrong with a program, by when it is said.
struct Found {
    /// What its names do wrong.
    scopes: Vec<Diagnostic>,
    /// What its declarations say.
    types: Vec<Diagnostic>,
    files: Vec<OfFile>,
    /// What only all the bodies together show.
    whole: Vec<Diagnostic>,
    /// What the names inside blocks do wrong.
    inside: Vec<Diagnostic>,
    /// What is wrong with a declaration that is not checked in its place
    /// among the bodies, with where it is.
    placed: Vec<(Pos, Diagnostic)>,
}

/// What is wrong with one file.
pub(crate) struct OfFile {
    pub(crate) file: arena::FileId,
    /// What its text alone shows to be there for nothing.
    pub(crate) names: Vec<Diagnostic>,
    pub(crate) bodies: Vec<Diagnostic>,
    /// What the bodies of other files show of it.
    pub(crate) late: Vec<Diagnostic>,
}

impl Found {
    /// The errors in the order they are said. The entry's come first, and those
    /// of the other files follow in the order of their modules' names. In each,
    /// what its names do wrong comes before the types of the program. An impl
    /// that a type lacks is said after them, before those of other files.
    fn in_order(self, sources: &source::Sources) -> Vec<Diagnostic> {
        let entry = sources.entry;
        let (mut out, mut types, mut whole) = (self.scopes, self.types, self.whole);
        let (mut inside, mut placed) = (self.inside, self.placed);
        let (first, mut others): (Vec<_>, Vec<_>) =
            self.files.into_iter().partition(|x| Some(x.file) == entry);
        others.sort_by_key(|x| &sources[x.file].module);
        // A name that is no type is said in its file's turn.
        let no_type = |x: &mut Diagnostic| {
            Some(x.file) != entry
                && matches!(
                    x.problem,
                    Problem::UnknownType { .. } | Problem::SelfOutsideInterface
                )
        };
        let mut unknown: Vec<Diagnostic> = types.extract_if(.., no_type).collect();
        for mut of in first.into_iter().chain(others) {
            let mut later = Vec::new();
            let not_reached = |x: &mut Diagnostic| matches!(x.problem, Problem::Unreached(_));
            let of_file = |x: &mut Diagnostic| x.file == of.file;
            let mut names: Vec<Diagnostic> = inside.extract_if(.., of_file).collect();
            out.extend(types.extract_if(.., |x| of_file(x) && not_reached(x)));
            let mut idle = Vec::new();
            for x in std::mem::take(&mut of.bodies) {
                match x.problem {
                    // A file read as a value is found where it is read.
                    Problem::Unreached(Unreached::File { .. }) => later.push(x),
                    // A tag, a page's markup and a pattern's names are
                    // looked at first.
                    Problem::NoLiteralTag { .. }
                    | Problem::BadTemplate { .. }
                    | Problem::TagIsBinding { .. }
                    | Problem::TagIsInterface { .. }
                    | Problem::Unreached(_)
                    | Problem::Pattern(
                        Mispattern::BoundTwice { .. } | Mispattern::ShadowsOnce { .. },
                    ) => names.push(x),
                    // The text alone shows these, so no body is checked first.
                    Problem::Idle(_)
                    | Problem::Miswritten(Miswritten::Declared { .. } | Miswritten::Given { .. }) => {
                        idle.push(x)
                    }
                    // A name is looked up before what it is used for is
                    // checked.
                    Problem::Unseen(ref of) if matches!(**of, Unseen::Name { .. }) => {
                        placed.push((x.pos, x))
                    }
                    // What a call asks of its type arguments is said after the
                    // call, though all of the body is read to know them.
                    Problem::Lack(Lack::Bound { .. }) => {
                        placed.push((end_of_call(&sources[x.file], x.pos), x))
                    }
                    // And what `main` takes and returns after its body.
                    Problem::Misstart(Misstart::MainTakes | Misstart::MainReturns) => {
                        let end = top_level(&sources[x.file], x.pos).map(|x| x.head.span.end);
                        placed.push((end.unwrap_or(x.pos), x))
                    }
                    _ => later.push(x),
                }
            }
            // A page's markup is read once, for all that is wrong with it.
            names.sort_by_key(|x| match x.problem {
                Problem::BadTemplate { literal, .. } => literal,
                _ => x.pos,
            });
            out.append(&mut names);
            out.append(&mut of.names);
            out.append(&mut idle);
            out.append(&mut types);
            out.extend(unknown.extract_if(.., of_file));
            let own = placed.extract_if(.., |x| x.1.file == of.file).collect();
            out.append(&mut in_place(later, own));
            out.append(&mut of.late);
            if Some(of.file) == entry {
                out.append(&mut whole);
            }
        }
        out.append(&mut types);
        out.append(&mut whole);
        out.append(&mut unknown);
        out.extend(placed.into_iter().map(|x| x.1));
        out
    }
}

/// `found`, the problems of a file's declarations in their order, with each of
/// `placed` before the first that is past its place.
fn in_place(found: Vec<Diagnostic>, mut placed: Vec<(Pos, Diagnostic)>) -> Vec<Diagnostic> {
    placed.sort_by_key(|x| x.0);
    let mut placed = placed.into_iter().peekable();
    let mut out = Vec::with_capacity(found.len());
    for x in found {
        while let Some((_, before)) = placed.next_if(|y| y.0 < x.pos) {
            out.push(before);
        }
        out.push(x);
    }
    out.extend(placed.map(|x| x.1));
    out
}

/// The declaration whose text holds `pos`.
fn top_level(source: &source::Source, pos: Pos) -> Option<&Node> {
    let after = source.tree.partition_point(|x| x.head.pos <= pos);
    source.tree.get(after.checked_sub(1)?)
}

/// Where the call ends that has `pos` in what it calls, or `pos`.
fn end_of_call(source: &source::Source, pos: Pos) -> Pos {
    let mut end = pos;
    if let Some(node) = top_level(source, pos) {
        walk(node.view(), &mut |head, shape| {
            let within = |x: &Head| (x.span.start..x.span.end).contains(&pos);
            let holds = head.is_none_or(|x| !x.span.is_known() || within(x));
            if let (Some(head), Some(_)) = (head.filter(|x| within(x)), cast::<Call>(shape)) {
                end = head.span.end;
            }
            holds
        });
    }
    end
}

/// Where the `once` whose type is its value's and whose text holds `pos` is.
fn once_around(source: &source::Source, pos: Pos) -> Option<Pos> {
    let node = top_level(source, pos)?;
    match &node.kind {
        NodeKind::OnceBinding(x) if x.type_annotation.is_none() => Some(node.head.pos),
        _ => None,
    }
}
