package vm

import (
	"io"

	"github.com/nomi-language/nomi/internal/ir"
)

// Intrinsics is the name of every crossing a machine answers itself, rather
// than through a host adapter.
func Intrinsics() map[string]bool {
	out := map[string]bool{}
	for name := range NewProgram(nil, nil, io.Discard).hosts {
		out[name] = true
	}
	return out
}

// EntryCounts is how many times m, or any view of it, has entered each
// function it compiled with a counter (WithEntryCounts): every body the
// machine ran, a lambda's and a test case's included, which no module's
// Funcs lists.
func EntryCounts(m *Machine) map[*ir.Func]uint64 {
	out := map[*ir.Func]uint64{}
	m.codes.slots.Range(func(_, v any) bool {
		s := v.(*fnSlot)
		if c := s.code.Load(); c != nil {
			if n := c.entries.Load(); n > 0 {
				out[s.f] = n
			}
		}
		return true
	})
	return out
}
