# Benchmark results

Written by `benchmarks/run`; do not edit by hand. Each time is the median wall time of 5 runs after 1 warm-up run(s), in seconds. `nomi run` includes loading the program, from the artifact cache after the warm-up; the built executable is the program `nomi build` wrote. Go is the Benchmarks Game's Go program at the same size, run with `GOMAXPROCS=1` (the Nomi programs run on one task). The ratios are Nomi's time over Go's. Sizes are fixed so a Nomi run takes seconds; they are far below the Benchmarks Game's published sizes, so the Go times include more of Go's process start than at full size. How each program is written, and where the time goes, are in benchmarks/README.md and benchmarks/FINDINGS.md.

- Commit: `177f97890`
- nomi: `nomi 177f97890b69 (darwin/arm64)`
- Machine: darwin/arm64, Apple M2 Max, 12 CPUs
- Go: `go version go1.27.0 darwin/arm64`
- Load average (1 min): 6.14 at the start, 5.84 at the end
- Date: 2026-12-31

## Benchmarks Game

| Benchmark | Size | `nomi run` | Built | Go | Run / Go | Built / Go |
|---|---|---:|---:|---:|---:|---:|
| binary-trees | 16 | 4.400 | 4.414 | 0.290 | 15× | 15× |
| fannkuch-redux | 9 | 1.590 | 1.580 | 0.011 | 142× | 141× |
| fasta | 250000 | 1.430 | 1.413 | 0.038 | 38× | 37× |
| k-nucleotide | fasta 25000 | 0.739 | 0.734 | 0.029 | 25× | 25× |
| mandelbrot | 1000 | 1.555 | 1.579 | 0.012 | 125× | 127× |
| n-body | 200000 | 1.715 | 1.872 | 0.017 | 99× | 108× |
| pidigits | 10000 | 1.970 | 1.814 | 0.789 | 2× | 2× |
| regex-redux | fasta 500000 | 2.262 | 2.235 | 1.053 | 2× | 2× |
| reverse-complement | fasta 1000000 | 3.028 | 2.876 | 0.034 | 89× | 84× |
| spectral-norm | 400 | 1.286 | 1.234 | 0.025 | 51× | 49× |

## Are We Fast Yet

| Benchmark | Iterations, inner | `nomi run` | Built |
|---|---|---:|---:|
| Bounce | 1, 200 | 0.864 | 0.829 |
| List | 1, 300 | 0.556 | 0.556 |
| Mandelbrot | 1, 750 | 1.210 | 1.225 |
| NBody | 1, 250000 | 2.903 | 2.736 |
| Permute | 1, 200 | 1.124 | 1.098 |
| Queens | 1, 100 | 0.424 | 0.398 |
| Sieve | 1, 10 | 0.032 | 0.026 |
| Storage | 1, 100 | 0.893 | 0.886 |
| Towers | 1, 100 | 0.588 | 0.548 |
| CD | 1, 250 | 5.454 | 5.345 |
| DeltaBlue | 1, 3000 | 0.924 | 0.969 |
| Havlak | 1, 1 | 4.660 | 4.688 |
| Json | 1, 50 | 1.319 | 1.388 |
| Richards | 1, 10 | 1.597 | 1.588 |

