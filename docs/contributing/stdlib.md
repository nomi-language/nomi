# Working on the stdlib

This file holds how std gets into the binaries, and how to add a host function
or a module; `AGENTS.md` points here.

## The stdlib in a build

`crates/nomi-compile/build.rs` lists the modules of `std/` with their texts, and
they are in every binary that has the compiler. So `nomi` is rebuilt after
editing `std/` (`AGENTS.md`, "Build").

Std is compiled as a program's own files are. A run parses the modules that its
program reaches, checks them, and lowers the functions that are reached
(nomi-compile crate doc, "Std"). Nothing of std is prebuilt or cached, and what
that costs is in the same doc, "Start-up".

A file of `std/` that `nomi check` or `nomi test` is given stands for the module of
that name in the binary, so what runs is the text that `nomi` was built with. It is
`nomi test` after a rebuild that tests an edit. `NOMI_STD_PATH` names a directory of
std's sources other than the one that `nomi` was built from.

When the language server leads to a definition in std, it opens the file of the
source tree that `nomi` was built from, or of `NOMI_STD_PATH`, when the text there
is the one it runs. Else it writes its own std to
`~/.cache/nomi/std/<version>/`, read-only, one directory for each version of std,
so an old server that still runs never shares files with a new one.
`NOMI_STD_CACHE_ROOT` replaces `~/.cache/nomi`. A version that nothing has used for
two weeks goes (nomi-cache crate doc, "When an entry goes").

## Adding a stdlib host function

What Nomi cannot say is a `host fn`. The steps are in the crate doc of
[`nomi-host`](../../crates/nomi-host/src/lib.rs), "A new host function":

1. Declare it in `std/<module>.nomi`. One that only std is to call goes without
   `pub`, in the module's own `host` module (`std/csv/host.nomi`) when there are
   several.
2. Answer it in the file of `nomi-host` that has the job. A function that computes
   its answer from its arguments goes in `pure`, one over the program's locale data
   in `localized`, and one that acts in `acting`.
3. Give it a line in `crates/nomi-effects/src/crossings.txt`, which says what
   it is to an effect list: `pure`, `held` for one that acts through a value it
   is given, or `effect`. The rules are in the crate doc of
   [`nomi-effects`](../../crates/nomi-effects/src/lib.rs), "What a host
   function is".
   - A `pure` function may be called by a subtype's rule or a typed literal's
     handler, when the program is compiled. One whose cost grows with an
     argument's value is `unbounded` too, and one that answers a hash is
     `seeded`, and those evaluations refuse both.
   - A function that acts outside the machine in a way that some target of
     `nomi build` cannot has a class, which the build checks against the target.
   - A function with no line is one of the program's own, which is an effect.
4. Add its cases to `crates/nomi-host/tests/cases/calls.txt`
   ([harnesses](harnesses.md#committed-cases)).
5. When it has an effect, add each public std function that reaches it to the table
   in `docs/tooling.md`, "Functions with effects". No test holds that table. The
   reference page of the module marks the same functions "Has effects".

A parameter of the type `Int` can hold a number of any size. A function that
takes a machine integer declares it as `Int64`, or as another type that holds
none larger, or says what a large one means.

## A new module

A module written in Nomi alone is its file in `std/`, with its doc comment, its
examples and its tests in it. It also needs:

- its name in `crates/nomi-effects/src/std_names.txt`, the names that an effect
  list may hold, in order;
- its record in `stdlib.expect`, and in `reference.expect` when its page has an
  editor ([harnesses](harnesses.md#golden-files));
- the cheat sheet, the style guide and the guides for other languages, where it
  changes what they say.
