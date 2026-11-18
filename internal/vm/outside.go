package vm

import (
	"strings"

	"github.com/nomi-language/nomi/internal/stdlibadapters"
)

// OUTSIDE CALLS: which crossings act on, or read from, something outside
// the machine.
//
// An outside call acts on, or reads from, something outside the machine:
// files, the network, processes, output and input streams, the clock,
// entropy, environment variables and arguments, tasks that outlive the call
// that starts them, a nested program, and any Go binding. Each crossing's
// declaration says whether it is one, once: an intrinsic's `world` (vm.go),
// a std row's World (internal/stdlibbindings, read here through
// stdlibadapters.World), and, for a crossing neither answers, the caller's
// table (vmhost asks std/compiler's hosts; anything else, a project's own
// `go` binding or an embedder's host function, is outside).

// world says whether a crossing is an outside call; the zero value is no
// decision.
type world uint8

const (
	inside world = iota + 1
	outside
)

// stdImportName is a std module path (`fs/host`) as an import names it
// after `std::` (`fs::host`).
func stdImportName(path string) string {
	return strings.ReplaceAll(path, "/", "::")
}

// crossingWorld is whether the crossing named key is an outside call, and
// the std module that declares it as an import names it after `std::`, or
// "" when no std module does. other answers a key neither an intrinsic nor
// a std row does; nil, or one it answers with no std module, is a crossing
// into Go a project or an embedder supplied, which is outside.
func (m *Machine) crossingWorld(key string, other func(key string) (isOutside bool, std string)) (bool, string) {
	if in, ok := m.hosts[key]; ok {
		return in.world == outside, in.std
	}
	if isOutside, known := stdlibadapters.World(key); known {
		module, _, _ := strings.Cut(key, ".")
		return isOutside, stdImportName(module)
	}
	if other != nil {
		return other(key)
	}
	return true, ""
}
