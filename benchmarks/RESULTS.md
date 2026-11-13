# Benchmark results

Written by `benchmarks/run`; do not edit by hand. Each time is the median wall time of 5 runs after 1 warm-up run(s), in seconds. `nomi run` includes loading the program, from the artifact cache after the warm-up; the built executable is the program `nomi build` wrote. Go is the Benchmarks Game's Go program at the same size, run with `GOMAXPROCS=1` (the Nomi programs run on one task). The ratios are Nomi's time over Go's. Sizes are fixed so a Nomi run takes seconds; they are far below the Benchmarks Game's published sizes, so the Go times include more of Go's process start than at full size. How each program is written, and where the time goes, are in benchmarks/README.md and benchmarks/FINDINGS.md.

- Commit: `6c08593a3`
- Machine: darwin/arm64, Apple M2 Max, 12 CPUs
- Go: `go version go1.27.0 darwin/arm64`
- Date: 2026-11-13

## Benchmarks Game

| Benchmark | Size | `nomi run` | Built | Go | Run / Go | Built / Go |
|---|---|---:|---:|---:|---:|---:|
| binary-trees | 16 | 4.257 | 4.276 | 0.312 | 14× | 14× |
| fannkuch-redux | 9 | 2.831 | 2.795 | 0.011 | 250× | 246× |
| fasta | 250000 | 2.341 | 2.290 | 0.039 | 61× | 59× |
| k-nucleotide | fasta 25000 | 2.127 | 2.639 | 0.027 | 77× | 96× |
| mandelbrot | 1000 | 2.610 | 2.646 | 0.012 | 214× | 217× |
| n-body | 200000 | 2.313 | 2.403 | 0.017 | 134× | 139× |
| pidigits | 10000 | 2.119 | 1.878 | 0.883 | 2× | 2× |
| regex-redux | fasta 500000 | 2.395 | 2.419 | 1.062 | 2× | 2× |
| reverse-complement | fasta 1000000 | 2.692 | 2.617 | 0.032 | 84× | 82× |
| spectral-norm | 400 | 1.730 | 1.654 | 0.025 | 69× | 66× |

## Are We Fast Yet

| Benchmark | Iterations, inner | `nomi run` | Built |
|---|---|---:|---:|
| Bounce | 1, 200 | 0.877 | 0.833 |
| List | 1, 300 | 2.251 | 1.683 |
| Mandelbrot | 1, 750 | 1.764 | 1.763 |
| NBody | 1, 250000 | 3.559 | 3.517 |
| Permute | 1, 200 | 3.303 | 2.782 |
| Queens | 1, 100 | 0.901 | 0.884 |
| Sieve | 1, 10 | 2.444 | 2.018 |
| Storage | 1, 100 | 2.004 | 1.986 |
| Towers | 1, 100 | 1.073 | 1.008 |
| CD | 1, 250 | 6.608 | 6.292 |
| DeltaBlue | 1, 3000 | 1.728 | 1.775 |
| Havlak | 1, 1 | 44.065 | 46.444 |
| Json | 1, 50 | 2.632 | 2.777 |
| Richards | 1, 10 | 2.576 | 2.405 |

