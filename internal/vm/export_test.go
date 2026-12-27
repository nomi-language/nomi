package vm

import (
	"io"
	"sync"
	"sync/atomic"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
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

// Crossings counts the crossings into Go that the machines it watches make,
// by name.
//
// A crossing lands on an entry of the machine's intrinsic table or on a bound
// adapter (hostcall.go), and Watch wraps both, so every way the machine calls
// one is counted: the bytecode's, bound when the function compiles, and
// invoke's, looked up at the call. The compiled forms that skip the two (a
// register form, an in-place write, a default taken from registers) are not
// used on a watched machine, as on a debug one, and a caller that counts
// removes the last, the reads the dispatch loop runs, with NoFastPaths.
type Crossings struct {
	mu    sync.Mutex
	calls map[string]*atomic.Int64
}

// Watch makes m, which has run nothing yet, count its crossings in c.
func (c *Crossings) Watch(m *Machine) *Machine {
	for name, in := range m.hosts {
		fn, calls := in.fn, c.counter(name)
		in.fn = func(m *Machine, pos ir.Pos, args []any) (any, error) {
			calls.Add(1)
			return fn(m, pos, args)
		}
		in.defaults = false
		m.hosts[name] = in
	}
	for i, table := range m.adapters.tables {
		m.adapters.tables[i] = func(env *hostadapt.Env) (map[string]hostadapt.Func, error) {
			// An Env with no AddRegs, so no adapter has a register form.
			funcs, err := table(&hostadapt.Env{Resolve: env.Resolve, Invoke: env.Invoke})
			counted := make(map[string]hostadapt.Func, len(funcs))
			for name, fn := range funcs {
				calls := c.counter(name)
				counted[name] = func(fr *rt.Frame, args []rt.Value) (rt.Value, error) {
					calls.Add(1)
					return fn(fr, args)
				}
			}
			return counted, err
		}
	}
	return m.WithCopiedUpdates()
}

func (c *Crossings) counter(name string) *atomic.Int64 {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.calls == nil {
		c.calls = map[string]*atomic.Int64{}
	}
	if c.calls[name] == nil {
		c.calls[name] = &atomic.Int64{}
	}
	return c.calls[name]
}

// Calls is how many times each crossing made so far was, by name.
func (c *Crossings) Calls() map[string]int64 {
	c.mu.Lock()
	defer c.mu.Unlock()
	out := map[string]int64{}
	for name, calls := range c.calls {
		if n := calls.Load(); n > 0 {
			out[name] = n
		}
	}
	return out
}

// NoFastPaths makes every function compiled until restore runs reach the
// intrinsics fastPaths names (Vector.get, Vector.set, Map.get) by a call.
func NoFastPaths() (restore func()) {
	saved := fastPaths
	fastPaths = nil
	return func() { fastPaths = saved }
}
