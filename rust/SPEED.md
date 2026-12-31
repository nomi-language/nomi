# Where the Rust engine's time goes

Profiles of the benchmark programs on `nomi-engine`, taken with macOS
`sample` at 1 ms on an Apple Silicon Mac. Each figure is the share of the
run's samples whose innermost function is the one named, so what a function
calls is not in its own share. `run` is `Machine::run`, the step loop, with
what the compiler inlined into it. "malloc" and "free" are the system
allocator's functions together.

To take one: build with `CARGO_PROFILE_RELEASE_DEBUG=1`, start the program,
and run `sample <pid> 3 1 -mayDie -file out.txt`.

## The programs

| Program | run | malloc and free | The rest, largest first |
|---|--:|--:|---|
| Permute | 29% | 14% | `Pipeline::go` 4, dropping a `Value` 4, `Temps::all` 4, collecting the operands of a record update 3, native calls 2, `release::add` 2, `Plan::run` 2 |
| Queens | 35% | 9% | dropping a `Value` 4, `parts::matches` 4, `release::add` 3, `Pipeline::go` 3, `Machine::enter` 3, `Arc::make_mut` 3, `Drive::go` 2 |
| Towers | 36% | 20% | collecting the operands of a record update 8, `Plan::run` 4, `Temps::all` 3, dropping a `Value` 3, `parts::matches` 3 |
| n-body | 30% | 11% | collecting the operands of a record update 8, dropping a `Value` 4, `Temps::field` 3, `Pipeline::go` 3, `owns_more` 3, `Plan::run` 3, comparing field names 2 |
| spectral-norm | 36% | 4% | `Pipeline::go` 12, `Drive::go` 6, `Drive::took` 5, `Machine::enter` 5, `Drive::resume` 3, `follow` 2, `settle` 2 |
| k-nucleotide | 9% | 12% | `Pipeline::go` 19, dropping a `Value` 5, `owns_more` 3, `Drive::took` 3, `Drive::go` 3, copying a `Value` 2, `Elements::next` 2 |
| pidigits | 0% | 8% | moving memory 25, `BigDigits::normalize` 19, `scalar_mul` 9, clearing memory 8, adding 5, subtracting 4, shifting 2, the recursive division's own functions 5 |
| fannkuch-redux | 43% | 12% | dropping a `Value` 5, `Plan::run` 4, `parts::matches` 3, `owns_more` 3, `List::copied` 2 |
| reverse-complement | 13% | 11% | `Pipeline::go` 16, `parts::matches` 6, comparing names 5, `Machine::enter` 4, `Drive::go` 4, `settle` 3 |
| NBody | 25% | 11% | collecting the operands of a record update 7, reading the clock (in `free`) 3 |
| Richards | 40% | 11% | dropping a `Value` 5, collecting the operands of a record update 4, `Temps::field` 3, `Plan::run` 3 |
| Storage | 13% | 8% | `Pipeline::go` 12, `Machine::enter` 5 |
| Bounce | 32% | 11% | reading the clock (in `free`) 2 |
| Json | 37% | 7% | collecting the operands of a record update 6 |
| CD | 58% | | `parts::matches` 6, `Temps::field` 6 |
| binary-trees | 64% | 4% | `Plan::run` 4, growing a `Vec` 3 |
| mandelbrot | 85% | | comparing floats 1 |

What they have in common:

- A record update collects its new values into one `Vec`, then the places
  they go into another, and finds each place by comparing field names. That
  is two allocations for each update of one field.
- pidigits divides two numbers of thousands of digits whose quotient is one
  digit. `num-bigint` splits every division of numbers that long
  recursively, whatever the length of the quotient, so most of the time is
  spent copying, clearing and trimming numbers.
- A step of a pipeline goes through `Pipeline::go`, `Drive::took`,
  `Drive::go`, `follow`, `enter` and `settle` for each call of a lambda.
- `must Vector.get(v, i)` makes an `Option` record on the heap for the
  native function's answer, tests its variant and takes the value out again.

## Start-up

`nomi-rs run` of a program that prints one line takes 0.06 s and 1.22
billion instructions. The same program as a built executable takes under
0.01 s and 0.05 billion. Two thirds of the samples of the first
(`xctrace`'s Time Profiler) are under `nomi_check`'s `Sources::add_all`, and
46% are in `nomi_syntax`'s `parse_file`: every run reads and parses the
standard library's sources. Checking takes 20% and lowering 5%. Sieve's loop
takes 0.04 s, so the rest of its 0.10 s is the same start-up. None of it is
the engine's.
