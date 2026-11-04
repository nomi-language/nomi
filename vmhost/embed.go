package vmhost

import (
	"path"
	"path/filepath"
	"sort"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// EmbeddedFiles are the files the program's `embed` declarations hold,
// each once, sorted, by its slash-separated path from the program's root:
// the files it read when it was compiled. The tour counts each as a read
// of its data file, since an edit to one changes what the program prints.
func (p *Program) EmbeddedFiles() []string {
	seen := map[string]bool{}
	for _, m := range p.prog.Modules {
		for _, n := range m.Nodes {
			o, ok := n.(*ast.OnceBinding)
			if !ok {
				continue
			}
			info := analysis.EmbedOf(o)
			if info == nil {
				continue
			}
			dir := info.Dir
			if filepath.IsAbs(dir) {
				if rel, err := filepath.Rel(p.prog.Root, dir); err == nil {
					dir = filepath.ToSlash(rel)
				}
			}
			for _, f := range info.Files {
				seen[path.Join(dir, f.Path)] = true
			}
		}
	}
	out := make([]string, 0, len(seen))
	for f := range seen {
		out = append(out, f)
	}
	sort.Strings(out)
	return out
}
