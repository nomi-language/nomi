//go:build analysisworkcount

package analysis

import "fmt"

// The counting half of workcount_off.go. The counters are plain package
// variables with no synchronization: the build that holds this file runs one
// cost test alone, and no normal build contains it.

const workCounting = true

// workCounter counts the steps of one piece of work, and panics past the
// budget the test set, so that work that grows without limit fails the test
// at once and never runs to its end.
type workCounter struct {
	what         string
	done, budget int
}

var (
	leavesWork   = workCounter{what: "leaves was asked"}
	coverageWork = workCounter{what: "the coverage matrix looked at a row or a constructor"}
)

func (w *workCounter) add(n int) {
	w.done += n
	if w.budget > 0 && w.done > w.budget {
		panic(fmt.Sprintf("%s more than %d times", w.what, w.budget))
	}
}

func (w *workCounter) reset(budget int) { w.done, w.budget = 0, budget }
func (w *workCounter) read() int        { return w.done }
