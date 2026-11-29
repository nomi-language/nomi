package completion

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

func TestCompletionPositions(t *testing.T) {
	old := "a\nbb Dat\ncc\n"
	cur := "x\ny\na\nbb Date.\ncc\n"
	m := newCompletionPositions(old, cur)
	// The change starts at offset 0, so nothing before it maps by identity;
	// `cc` after it shifts up two lines.
	if p, ok := m.toAnalyzed(analysis.Pos{Line: 5, Col: 1}); !ok || p != (analysis.Pos{Line: 3, Col: 1}) {
		t.Errorf("cc maps to %v %v, want 3:1", p, ok)
	}
	m = newCompletionPositions(old, "a\nbb Date.\ncc\n")
	if p, ok := m.toAnalyzed(analysis.Pos{Line: 1, Col: 1}); !ok || p != (analysis.Pos{Line: 1, Col: 1}) {
		t.Errorf("a maps to %v %v, want 1:1", p, ok)
	}
	// `Date` starts where `Dat` did, on the change's line: no counterpart.
	if _, ok := m.toAnalyzed(analysis.Pos{Line: 2, Col: 4}); ok {
		t.Error("a node on the changed line before the change maps into the older text")
	}
	if p := m.scopePos(analysis.Pos{Line: 2, Col: 9}); p != (analysis.Pos{Line: 2, Col: 7}) {
		t.Errorf("scope position %v, want where the change starts, 2:7", p)
	}
	if p, ok := m.toAnalyzed(analysis.Pos{Line: 3, Col: 2}); !ok || p != (analysis.Pos{Line: 3, Col: 2}) {
		t.Errorf("cc maps to %v %v, want 3:2", p, ok)
	}
}

