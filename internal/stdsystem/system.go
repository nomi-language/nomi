package stdsystem

import (
	"runtime"
	"runtime/metrics"

	"github.com/nomi-language/nomi/rt"
)

// OS is std/system/host's `os`: Go's name for the operating system the
// program runs on (`linux`, `darwin`, `windows`, `js`, `wasip1`).
func OS() string { return runtime.GOOS }

// Arch is std/system/host's `arch`: Go's name for the processor
// architecture (`amd64`, `arm64`, `wasm`).
func Arch() string { return runtime.GOARCH }

// CPUCount is std/system/host's `cpu_count`: the logical CPUs the process
// may use, which a CPU affinity mask or a container's limit narrows, as
// Go's runtime counts them. A js/wasm or wasip1 module answers 1.
func CPUCount() int64 { return int64(max(runtime.NumCPU(), 1)) }

// memorySamples are the two runtime/metrics readings `memory` answers. A
// metrics.Read does not stop the world, where runtime.ReadMemStats does.
var memorySamples = [...]string{
	"/memory/classes/heap/objects:bytes",
	"/memory/classes/total:bytes",
}

// Memory is std/system/host's `memory`: the bytes the heap's values
// occupy, live or not yet swept, and the bytes the runtime has obtained
// from the operating system for every purpose.
func Memory() (int64, int64) {
	samples := make([]metrics.Sample, len(memorySamples))
	for i, name := range memorySamples {
		samples[i].Name = name
	}
	metrics.Read(samples)
	read := func(s metrics.Sample) int64 {
		if s.Value.Kind() != metrics.KindUint64 {
			return 0
		}
		return int64(min(s.Value.Uint64(), uint64(1)<<62))
	}
	return read(samples[0]), read(samples[1])
}

// unsupported is the parts of std/system's `Error.Unsupported` for
// operation on this target.
func unsupported(operation string) *rt.List[string] {
	return rt.Cons("Unsupported", rt.Cons(operation, rt.Cons(runtime.GOOS+"/"+runtime.GOARCH, nil)))
}

// unavailable is the parts of std/system's `Error.Unavailable`: the system
// could not answer operation, for the reason err gives.
func unavailable(operation string, err error) *rt.List[string] {
	return rt.Cons("Unavailable", rt.Cons(operation, rt.Cons(err.Error(), nil)))
}

// text answers s, or the parts of the error err is for operation.
func text(operation, s string, err error) rt.Result[string, *rt.List[string]] {
	if err != nil {
		return rt.Err[string](unavailable(operation, err))
	}
	return rt.Ok[string, *rt.List[string]](s)
}
