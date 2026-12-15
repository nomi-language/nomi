package completion

import "github.com/nomi-language/nomi/internal/ast"

// oldCandidates offers `old` where the cursor is in the value of a field
// or key of an update literal, where the word is the value already there
// (spec §4 *Struct Updates*): the parser's rule, a literal with a spread
// at any depth above the value.
func (r *completionRequest) oldCandidates() []candidate {
	h := r.ctx.hit
	if h == nil || !h.inUpdateValue() {
		return nil
	}
	return []candidate{{label: "old", kind: KindKeyword, detail: "the value this field or key holds", locality: 2}}
}

// inUpdateValue reports whether the hit is in the value of a field of a
// struct literal with a spread, or of a map literal's entry after its
// first spread.
func (h *sentinelHit) inUpdateValue() bool {
	on := make(map[any]bool, len(h.path))
	for _, s := range h.path {
		on[s.iface()] = true
	}
	for _, s := range h.path {
		switch lit := s.iface().(type) {
		case *ast.StructLit:
			if lit.Spread == nil {
				continue
			}
			for _, f := range lit.Fields {
				if on[f.Value] {
					return true
				}
			}
		case *ast.MapLit:
			if len(lit.Spreads) == 0 {
				continue
			}
			for _, e := range lit.Entries[min(lit.Spreads[0].At, len(lit.Entries)):] {
				if on[e.Value] {
					return true
				}
			}
		}
	}
	return false
}
