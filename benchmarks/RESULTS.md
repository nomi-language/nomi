# Benchmark results

Written by `benchmarks/run`; do not edit by hand. Each time is the median wall time of 5 runs after 1 warm-up run(s), in seconds. `nomi run` includes loading the program, from the artifact cache after the warm-up; the built executable is the program `nomi build` wrote. Go is the Benchmarks Game's Go program at the same size, run with `GOMAXPROCS=1` (the Nomi programs run on one task). The ratios are Nomi's time over Go's. Sizes are fixed so a Nomi run takes seconds; they are far below the Benchmarks Game's published sizes, so the Go times include more of Go's process start than at full size. How each program is written, and where the time goes, are in benchmarks/README.md and benchmarks/FINDINGS.md.

- Commit: `6561310c1`
- Machine: darwin/arm64, Apple M2 Max, 12 CPUs
- Go: `go version go1.27.0 darwin/arm64`
- Load average (1 min): 9.15 at the start, 9.71 at the end
- Date: 2026-11-13

## Benchmarks Game

| Benchmark | Size | `nomi run` | Built | Go | Run / Go | Built / Go |
|---|---|---:|---:|---:|---:|---:|
| binary-trees | 16 | 4.941 | 4.741 | 0.367 | 13× | 13× |
| fannkuch-redux | 9 | 3.657 | 3.821 | 0.029 | 125× | 131× |
| fasta | 250000 | 2.380 | 2.276 | 0.041 | 58× | 56× |
| k-nucleotide | fasta 25000 | 2.293 | 2.867 | 0.031 | 74× | 93× |
| mandelbrot | 1000 | 2.716 | 2.772 | 0.014 | 201× | 205× |
| n-body | 200000 | 2.358 | 3.170 | 0.018 | 132× | 177× |
| pidigits | 10000 | 2.313 | 2.194 | 1.061 | 2× | 2× |
| regex-redux | fasta 500000 | 2.311 | 2.365 | 1.174 | 2× | 2× |
| reverse-complement | fasta 1000000 | 4.021 | 3.448 | 0.012 | 324× | 278× |
| spectral-norm | 400 | 2.556 | 1.756 | 0.027 | 94× | 64× |

## Are We Fast Yet

| Benchmark | Iterations, inner | `nomi run` | Built |
|---|---|---:|---:|
| Bounce | 1, 200 | 0.943 | 0.886 |
| List | 1, 300 | 1.763 | 2.158 |
| Mandelbrot | 1, 750 | 1.812 | 1.773 |
| NBody | 1, 250000 | 3.919 | 3.552 |
| Permute | 1, 200 | 3.302 | 3.019 |
| Queens | 1, 100 | 0.966 | 0.902 |
| Sieve | 1, 10 | 0.109 | 0.087 |
| Storage | 1, 100 | 2.022 | 1.917 |
| Towers | 1, 100 | 1.083 | 1.020 |
| CD | 1, 250 | 6.549 | 7.879 |
| DeltaBlue | 1, 3000 | 2.195 | 2.039 |
| Havlak | 1, 1 | 7.687 | 7.870 |
| Json | 1, 50 | 2.076 | 2.111 |
| Richards | 1, 10 | 2.473 | 2.447 |

## 2026-11-22: rerun on next at b3c982aab

Added by hand beside the generated tables above, which are the run of
2026-11-13 on the persistent vector (6561310c1, load average about 9).
This run timed the installed `nomi b3c982aabf98`, built from `next`, with
`benchmarks/run -nomi`, on the programs at 559055d16: the same programs
with the changes that `next` requires (`Vector.set` returns an `Option`;
`/`, `%` and `<<<` take an operand the checker knows is off zero or not
negative; `Iter.windows` takes a `PositiveInt`; `Float.format` takes its
digits as a range). Median of 5 runs after a warm-up, in seconds; load
average 3.5 at the start and 8.0 at the end, since other sessions shared
the machine. Every program's output check passed. The first column is the
first run (6c08593a3, before the persistent vector, on a quiet machine).

| Benchmark | Size | Nov 13 `nomi run` | Nov 13, persistent vector | Nov 22 `nomi run` | Nov 22 built | Go | Nov 22 run / Go |
|---|---|---:|---:|---:|---:|---:|---:|
| binary-trees | 16 | 4.257 | 4.941 | 4.705 | 4.448 | 0.296 | 16× |
| fannkuch-redux | 9 | 2.831 | 3.657 | 1.587 | 1.531 | 0.012 | 134× |
| fasta | 250000 | 2.341 | 2.380 | 1.499 | 1.524 | 0.039 | 39× |
| k-nucleotide | fasta 25000 | 2.127 | 2.293 | 0.870 | 0.962 | 0.031 | 28× |
| mandelbrot | 1000 | 2.610 | 2.716 | 1.553 | 1.525 | 0.014 | 109× |
| n-body | 200000 | 2.313 | 2.358 | 1.714 | 1.748 | 0.017 | 100× |
| pidigits | 10000 | 2.119 | 2.313 | 1.959 | 1.761 | 0.829 | 2× |
| regex-redux | fasta 500000 | 2.395 | 2.311 | 2.218 | 2.212 | 1.039 | 2× |
| reverse-complement | fasta 1000000 | 2.692 | 4.021 | 3.989 | 4.005 | 0.032 | 125× |
| spectral-norm | 400 | 1.730 | 2.556 | 1.350 | 1.335 | 0.025 | 53× |
| Bounce | 1, 200 | 0.877 | 0.943 | 0.785 | 0.758 | - | - |
| List | 1, 300 | 2.251 | 1.763 | 0.582 | 0.545 | - | - |
| Mandelbrot | 1, 750 | 1.764 | 1.812 | 1.185 | 1.197 | - | - |
| NBody | 1, 250000 | 3.559 | 3.919 | 2.874 | 2.560 | - | - |
| Permute | 1, 200 | 3.303 | 3.302 | 1.233 | 1.095 | - | - |
| Queens | 1, 100 | 0.901 | 0.966 | 0.434 | 0.410 | - | - |
| Sieve | 1, 10 | 2.444 | 0.109 | 0.031 | 0.026 | - | - |
| Storage | 1, 100 | 2.004 | 2.022 | 0.857 | 0.924 | - | - |
| Towers | 1, 100 | 1.073 | 1.083 | 0.620 | 0.565 | - | - |
| CD | 1, 250 | 6.608 | 6.549 | 5.534 | 5.378 | - | - |
| DeltaBlue | 1, 3000 | 1.728 | 2.195 | 1.692 | 1.354 | - | - |
| Havlak | 1, 1 | 44.065 | 7.687 | 5.754 | 5.464 | - | - |
| Json | 1, 50 | 2.632 | 2.076 | 1.515 | 1.508 | - | - |
| Richards | 1, 10 | 2.576 | 2.473 | 1.751 | 1.589 | - | - |

Not yet read into FINDINGS: reverse-complement is slower than the first
run (2.69 s to 3.99 s; it was already 4.02 s on the persistent vector),
and binary-trees barely moved (4.26 s to 4.71 s). The cost probes on the
same binary (`benchmarks/probes/costs.nomi`, 1,000,000 iterations, the
loop's own cost now 47 ns where it was 106 ns): `Map.get` on 100 entries
48 ns (197 ns), `Vector.get` 38 ns (156 ns), `Ok(i)` matched 88 ns
(105 ns), a tuple returned and taken apart 45 ns (118 ns), a struct
update 74 ns (171 ns), a tuple `case` 85 ns against nested `case`s 58 ns,
and `Iter.map([i, i], f) |> Iter.to_list` 523 ns (932 ns).

### The string_case residual (bisected 2026-11-22)

The reverse-complement slowdown above was constant hoisting at every
function entry (dcbb34d77, merged in 48d37cd41). 6cc821ef7 limits hoisting
to functions with a self tail call, and reverse-complement is back to
2.79 s. A residual stayed on `benchmarks/probes/string_case.nomi`
(`A 10000000`): 94.8 ns a character on 6561310c1 against 108.6 ns on
6cc821ef7, with the same bytecode for the callback (block order aside),
the same 2 allocations and 33 B a character, and no `NOMI_NO_*` switch
closing it.

A time bisect of next's first-parent line from 6561310c1 to c28c8e4c7
measured each build against the 6561310c1 binary, alternating, at the
minimum of 7 runs, with 6cc821ef7's VM diff applied to each build that had
the hoisting and not the fix. The reference held at 89 to 93 ns.

| build | ratio to 6561310c1 |
|---|---|
| a575fc6f1 (before the hoisting merge) | 1.003 |
| 48d37cd41 with the fix applied | 1.063 |
| 6cc821ef7 | 1.054 |
| dad3d1e9e with the fix applied | 1.096 |
| 7136827ff | 1.091 |
| 14f9b35d9 | 1.098 |
| 06e6cf3e9 | 1.205 |
| c28c8e4c7 (next) | 1.121 |

About 5% arrived with the hoisting merge's other VM changes. The rest
is within build-to-build noise of about ±5%, most likely code layout
(unverified): dad3d1e9e is an ancestor of 6cc821ef7 and measures 4 points
slower, and single builds between them range from 1.05 to 1.20. The
1.08 threshold the bisect used sits inside that noise, so the commit it
named (7136827ff, an irbuild-only change) is not a cause. A ratio of 1.05
to 1.15 on this probe is not a regression signal; a step needs to clear
about 1.15 against the same reference, or to be measured by instruction
counts rather than wall time.
