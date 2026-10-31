package analysis

import (
	"path/filepath"
	"strings"
)

// GeneratedTourPageForTest reports whether path is a page the tour build
// generates from another source, whose examples are checked there: the
// stdlib reference from std/, the Specification from docs/spec.md and
// Writing Nomi from docs/style.md. A sweep over the tour's own pages skips
// them.
func GeneratedTourPageForTest(path string) bool {
	p := filepath.ToSlash(path)
	for _, dir := range []string{"/content/docs/reference/", "/content/docs/spec/", "/content/docs/writing/"} {
		if strings.Contains(p, dir) {
			return true
		}
	}
	return false
}
