package vm

import (
	"os"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// Updates written in place.
//
// A struct update whose base nothing reads again (ir.InPlaceUpdates) is
// `opUpdateIn`, which writes the new fields into the base's record instead
// of a clone, so a chain of updates of a literal allocates the literal and
// nothing more. The rest of opUpdate is unchanged: the same cache, and the
// same handler when the cache cannot resolve the base, which builds a new
// record.
//
// A debug machine copies. A stopped frame shows its variables from their
// registers after their last use, and a debugger reading `p` after
// `q = {..p, x: 1}` must see p's own fields. A profiling machine reads no
// values, so it writes in place as a plain one does.
//
// NoInPlaceEnv set to anything makes every machine the process opens copy,
// and so does WithCopiedUpdates; a differential run compares the two
// (TestInPlace_RunsAsCopying).

// NoInPlaceEnv names the environment variable that turns in-place updates
// off for every machine the process opens.
const NoInPlaceEnv = "NOMI_NO_INPLACE"

// WithCopiedUpdates makes every struct update the machine runs copy its
// base, as NoInPlaceEnv does for a process.
func (m *Machine) WithCopiedUpdates() *Machine {
	m.copyUpdates = true
	return m
}

// inPlaceUpdates answers the updates of f this machine runs in place.
func (m *Machine) inPlaceUpdates(f *ir.Func) map[*ir.Make]bool {
	if m.dbg != nil || m.copyUpdates || os.Getenv(NoInPlaceEnv) != "" {
		return nil
	}
	return ir.InPlaceUpdates(f)
}

// ownsStorage reports whether rec has slots of its own to write. A record
// with none may be its descriptor's one shared value (a marker), which an
// update must not write into.
func ownsStorage(rec *rt.Record) bool {
	return len(rec.W)+len(rec.S)+len(rec.R) > 0
}
