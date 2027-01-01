# Where the Rust engine's time goes

Profiles of the benchmark programs on `nomi-engine`, taken with macOS
`sample` at 1 ms on an Apple Silicon Mac. Each figure is the share of the
run's samples whose innermost function is the one named, so what a function
calls is not in its own share. `run` is `Machine::run`, the step loop, with
what the compiler inlined into it. "malloc" and "free" are the system
allocator's functions together.

To take one: build with `CARGO_PROFILE_RELEASE_DEBUG=1`, start the program,
and run `sample <pid> 3 1 -mayDie -file out.txt`.

To compare two builds, count: `/usr/bin/time -l` prints the instructions and
the cycles of a run. On a machine with other work instructions repeat within
0.5% and cycles within 2 to 4%, so runs of the two builds are interleaved and
the least of each is compared.

## The programs

| Program | run | malloc and free | The rest, largest first |
|---|--:|--:|---|
| Permute | 28% | 15% | dropping a `Value` 5, `Plan::run` 4, native calls 3, `Search::run` 3, `Arc::make_mut` 3, `Temps::all` 3, `Pipeline::close` 2 |
| Queens | 36% | 12% | dropping a `Value` 7, `release::add` 4, `Machine::enter` 3, `Search::run` 3, `parts::matches` 2 |
| Towers | 48% | 12% | `Temps::all` 7, dropping a `Value` 6, `Arc::make_mut` 4, `Plan::run` 4, native calls 3, `Search::run` 3 |
| n-body | 33% | 14% | `parts::project` 14, `Plan::run` 4, freeing the values of a record 4, dropping a `Value` 3, `Machine::enter` 2, `Arc::make_mut` 2, copying a `Value` 2 |
| spectral-norm | 37% | 7% | `Machine::enter` 6, `Pipeline::go` 5, dropping a `Value` 4, `settle` 4, `Drive::go` 3, `follow` 3 |
| k-nucleotide | 10% | 23% | `Pipeline::go` 7, dropping a `Value` 5, copying a `Value` 3, `Find::step` 3, `Machine::enter` 3, `Drive::go` 2, `Drive::resume` 2, freeing the values of a record 2 |
| pidigits | 2% | 5% | `scalar_mul` 36, adding 24, moving memory 19, subtracting 8, shifting 4 |
| fannkuch-redux | 44% | 19% | dropping a `Value` 7, `Plan::run` 5, `owns_more` 5, `release::add` 3, `parts::matches` 3 |
| reverse-complement | 17% | 14% | `Pipeline::go` 9, `parts::matches` 8, comparing texts 7, `Machine::enter` 5, writing 4, `follow` 3 |
| NBody | 31% | 14% | `Plan::run` 6, dropping a `Value` 4, `Temps::field` 4, copying a `Value` 4, `release::add` 3 |
| Richards | 47% | 9% | `parts::project` 12, dropping a `Value` 5, `Plan::run` 4, freeing the values of a record 4, `Search::run` 3, copying a `Value` 3, `parts::matches` 2 |
| Storage | 15% | 18% | `Pipeline::go` 6, `Machine::enter` 4, `Plan::run` 4, dropping a `Value` 4, `release::add` 4 |
| Bounce | 33% | 17% | dropping a `Record` 6, `Plan::run` 5, dropping a `Value` 3, `Temps::field` 3 |
| Json | 43% | 12% | `Plan::run` 7, dropping a `Value` 5, `Temps::field` 3, `parts::matches` 3 |
| CD | 55% | 9% | copying a `Value` 5, `Temps::field` 5, dropping a `Value` 4, `parts::matches` 4 |
| binary-trees | 61% | 14% | `parts::project` 7, `Plan::run` 5, freeing the values of a record 5, `parts::matches` 3, dropping a `Value` 2 |
| mandelbrot | 87% | 2% | `Machine::enter` 2, comparing floats 1 |

"malloc and free" counts the clearing of memory and the clock that the
allocator reads.

What they have in common:

- The system allocator is a tenth to a fifth of the time of most of them. A
  record is one allocation, a String two, and a record of more than 32 fields
  two.
- Reading a field is a step of its own. In n-body a third of the steps are
  field reads (3.8 of 11.6 million), nearly all of them of a Float that the
  next arithmetic step takes. In binary-trees and Richards these steps are a
  fifth of the time, with the freeing of a record at its last read.
- A call and its return are over a quarter of binary-trees, which at size 16
  makes 45 million calls, and near a quarter of Richards. A tenth of
  binary-trees is the step loop's own: the function's block, the steps it may
  still take, the answer it waited for. Finding the innermost frame is 5%, and
  writing the new frame, which is 56 bytes, and moving the arguments to their
  cells are 3% each.
- Each element that a lambda is called with goes through `Drive`, `follow`,
  `enter` and `settle`. In spectral-norm that is 42% of the samples, with
  what they call, and 8% make the tuple `(j, uj)` that the lambda takes
  apart.

## What would make it faster

None of these is built. The gains are read off the profiles above, but for
those that say they were measured.

- **An arithmetic operand that is a field.** Linking could make one step of
  a field read and the arithmetic that takes it. It would take away up to
  a third of n-body's steps. It needs an `Operand` of its own, which the
  liveness pass and the debugger must know.
- **Another allocator.** `mimalloc` takes 11% of the time away, and
  binary-trees then needs 26% more memory or 59%, by the version ("Tried, and
  not kept"). No safe Rust in the engine can do it, since `Arc` owns its memory.
- **From the builder: a lambda's body in the loop that calls it.** A
  `reduce`, `map` or `each` over a Range, List or Vector with a lambda
  written in place could be blocks of the function around it. That takes
  away the call for each element: up to 40% of spectral-norm and 20% of
  Permute.
- **From the builder: a tuple that a lambda takes apart, passed apart.**
  `fn sum, (j, uj) -> ...` could take three arguments. About 15% of
  spectral-norm, which makes and frees one for each element.

## Tried, and not kept

Each was measured on the programs it was meant for.

- A kind of `Value` for each number of fields up to 8, in place of rooms for 2,
  4, 8, 16 and 32: 1 to 2% fewer instructions in n-body and Richards, 5% more
  cycles in binary-trees, and a second allocation above 8 fields.
- Constants kept in cells, so that an arithmetic step reads both operands
  the same way, and comparing two Floats first: 3% fewer instructions on
  Mandelbrot, and no less time.
- `Temps::field` compiled into the step loop: as many instructions, and 4%
  more time over six programs.
- Ending a call's frame with `Vec::truncate` in place of `Vec::pop`: two
  functions are called in place of one, and a return takes more instructions.
- `mimalloc` as the allocator of `nomi-engine`: 11% less time over eight
  programs, and a peak of memory in binary-trees that is over the quarter more
  that was allowed. The table is below.
- A cheaper hash for a Map's keys was not tried: hashing is 0.6% of
  k-nucleotide.

### mimalloc

The crate `mimalloc` 0.1.52 has versions 2.3.2 (its feature `v2`) and 3.3.2 of
the allocator. Each was the `#[global_allocator]` of `nomi-engine`, with the
programs as built executables at the sizes of `benchmarks/RESULTS.md`. Time
is the least of five runs in CPU seconds, on a machine with other work, and memory
is the peak footprint that `/usr/bin/time -l` gives, in MB. The system's
allocator was timed again beside each version, and its time here is from the runs
beside 2.3.2; each ratio is to the runs beside its own.

| Program | System, s | 2.3.2, s | 3.3.2, s | System, MB | 2.3.2, MB | 3.3.2, MB |
|---|--:|--:|--:|--:|--:|--:|
| Permute | 1.49 | 1.29 (0.87) | 1.31 (0.84) | 9.6 | 10.2 | 9.7 |
| Queens | 0.54 | 0.47 (0.87) | 0.49 (0.88) | 9.9 | 10.3 | 9.8 |
| n-body | 2.27 | 1.99 (0.88) | 2.06 (0.89) | 20.0 | 20.1 | 17.5 |
| spectral-norm | 1.71 | 1.67 (0.98) | 1.72 (0.98) | 19.9 | 20.0 | 17.6 |
| k-nucleotide | 1.11 | 0.92 (0.83) | 0.91 (0.83) | 59.6 | 51.4 | 52.4 |
| binary-trees | 4.68 | 4.40 (0.94) | 4.36 (0.89) | 60.1 | 75.8 | 95.7 |
| Havlak | 3.32 | 2.95 (0.89) | 3.10 (0.89) | 28.5 | 28.3 | 24.7 |
| Storage | 1.00 | 0.86 (0.86) | 0.95 (0.92) | 11.6 | 12.0 | 10.2 |
| Geometric mean | | 0.89 | 0.89 | | | |

Instructions fall by 17% with 2.3.2 and by 15% with 3.3.2. A program had to need
no more than a quarter more memory, and binary-trees needs 26% more with 2.3.2 and
59% more with 3.3.2. Its resident memory grows by 24% and 60%. With 2.3.2 the
footprint grows by less in larger trees: 15% at size 17 (111 MB) and nothing at
18 (212 MB). The crate is C code, which adds 3 s of CPU time to a clean build
(3.3.2), and 0.2 MB to the engine.

## Start-up

`nomi-rs run` of a program that prints one line parses 56 of std's modules:
those every program has and what they import. That is 0.76 MB of 2.44. It takes
0.03 s and 0.42 billion instructions. The same program as a built executable
takes under 0.01 s and 0.05 billion.

"Before" is a build that parses all of std in every run. Each number is the least
of five runs on a machine with other work (a load of 17 to 35 on its 12 cores).
A cold run has an empty artifact cache.

| Command | Before: s | G instructions | MB | After: s | G instructions | MB |
|---|--:|--:|--:|--:|--:|--:|
| `run`, one line | 0.07 | 1.22 | 86 | 0.03 | 0.42 | 32 |
| `run`, Sieve | 0.08 | 1.30 | 89 | 0.03 | 0.49 | 32 |
| `check`, one line, cold | 0.09 | 1.23 | 88 | 0.04 | 0.42 | 32 |
| `check`, a file with errors, cold | 0.08 | 1.14 | 79 | 0.08 | 1.22 | 80 |
| `test tests/exercism`, cold | 3.15 | 63.25 | 188 | 2.96 | 53.48 | 158 |
| `test tests/exercism`, kept results | 0.29 | 3.24 | 116 | 0.27 | 2.37 | 62 |
| `test`, one call of `compiler.run`, cold | 0.14 | 1.36 | 93 | 0.16 | 1.38 | 93 |

A program with an error or a warning is checked a second time with all of std,
since a hint can name any module, so it costs what it did and 7% more
instructions. `compiler.run` and `compiler.check` hold a program to all of std,
and so does the language server. The server answers `initialize` in
7 ms, where it took 71. Its first diagnostics take 0.07 s as before.

Two more steps were tried on the one line's 0.47 billion instructions, in a build
without link-time optimization:

- Parsing the modules in waves, each the imports of the one before, waited for
  the longest file of each wave. One set of threads that parses a module and
  adds what it imports takes 0.030 to 0.035 s where the waves took 0.04. It is
  kept.
- Joining the locale data at build time and not copying it into the image made
  no difference that could be measured, and is not kept.

What is left, by `xctrace`'s Time Profiler. The first column is the share of the
samples of all threads, and the second of those of the main thread, which decide
how long the command takes:

| Part | All threads | Main thread |
|---|--:|--:|
| Lexing and parsing std | 57% | 13% |
| Std's scopes, declarations and impls | 16% | 32% |
| The builder's tables and the image | 11% | 23% |
| Loading the binary | 7% | 15% |

The parts of the parser that take the most are allocation (10 to 15% of all
samples) and the attached tests of std (18%), which no run of a program reads.

A prebuilt form of std's parsed and checked state would take away the first two
rows: about 70% of the CPU time, and 0.01 to 0.015 s of the 0.03. It
would need:

- A codec for the syntax tree and for each table of `nomi_check`'s `Program` that
  the scope and declaration stages fill, generated from the types.
- Ids that do not depend on which modules a program has. A declaration's, an
  impl's and a type's id is its place in a table of all of them, so a kept check
  is of one set of modules (`Sources::checked`). The state of one module would
  have to be read alone and its ids moved.
- A build step that checks std and writes the state, and a test that holds it to
  the sources.
- Bodies and attached tests that are decoded only when something asks for them.
  Without that, reading the state is most of the work of parsing.
