# Benchmark results

Written by `benchmarks/run`; do not edit by hand. Each time is the median wall time of 5 runs after 1 warm-up run(s), in seconds. `nomi run` includes loading the program, from the artifact cache after the warm-up; the built executable is the program `nomi build` wrote. Go is the Benchmarks Game's Go program at the same size, run with `GOMAXPROCS=1` (the Nomi programs run on one task). The ratios are Nomi's time over Go's. Sizes are fixed so a Nomi run takes seconds; they are far below the Benchmarks Game's published sizes, so the Go times include more of Go's process start than at full size. How each program is written, and where the time goes, are in benchmarks/README.md and benchmarks/FINDINGS.md.

- Commit: `177f97890`
- nomi: `nomi unknown (darwin/arm64)`
- Machine: darwin/arm64, Apple M2 Max, 12 CPUs
- Go: `go version go1.27.0 darwin/arm64`
- Load average (1 min): 5.69 at the start, 4.34 at the end
- Date: 2026-12-31

## Benchmarks Game

| Benchmark | Size | `nomi run` | Built | Go | Run / Go | Built / Go |
|---|---|---:|---:|---:|---:|---:|
| binary-trees | 16 | 4.666 | 4.617 | 0.308 | 15× | 15× |
| fannkuch-redux | 9 | 2.261 | 2.212 | 0.012 | 188× | 184× |
| fasta | 250000 | 1.685 | 1.582 | 0.039 | 43× | 40× |
| k-nucleotide | fasta 25000 | 1.350 | 1.261 | 0.034 | 40× | 37× |
| mandelbrot | 1000 | 1.971 | 1.878 | 0.012 | 165× | 157× |
| n-body | 200000 | 2.854 | 2.775 | 0.017 | 170× | 165× |
| pidigits | 10000 | 4.445 | 4.448 | 0.798 | 6× | 6× |
| regex-redux | fasta 500000 | 0.154 | 0.094 | 1.067 | 0× | 0× |
| reverse-complement | fasta 1000000 | 4.166 | 4.106 | 0.014 | 289× | 285× |
| spectral-norm | 400 | 1.999 | 1.970 | 0.026 | 76× | 75× |

## Are We Fast Yet

| Benchmark | Iterations, inner | `nomi run` | Built |
|---|---|---:|---:|
| Bounce | 1, 200 | 1.157 | 1.093 |
| List | 1, 300 | 0.464 | 0.397 |
| Mandelbrot | 1, 750 | 1.436 | 1.327 |
| NBody | 1, 250000 | 4.103 | 4.099 |
| Permute | 1, 200 | 2.014 | 1.998 |
| Queens | 1, 100 | 0.703 | 0.645 |
| Sieve | 1, 10 | 0.097 | 0.042 |
| Storage | 1, 100 | 1.243 | 1.188 |
| Towers | 1, 100 | 0.829 | 0.778 |
| CD | 1, 250 | 6.132 | 6.002 |
| DeltaBlue | 1, 3000 | 1.061 | 0.990 |
| Havlak | 1, 1 | 4.087 | 4.040 |
| Json | 1, 50 | 1.544 | 1.487 |
| Richards | 1, 10 | 2.196 | 2.179 |

