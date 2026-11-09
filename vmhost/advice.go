package vmhost

import (
	"path/filepath"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/irbuild"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"
	"github.com/nomi-language/nomi/std"
)

// Advice is what Check suggests about the program's own files, as
// warnings: each function type parameter the style guide writes as an
// interface value (analysis.InterfaceValueHints), with the fix that does.
// The program means the same either way. A file outside the program's
// root (a dependency's) and a std file get none. Check writes them where
// WithWarnings says; Load and a run do not.
func (p *Program) Advice() Diagnostics {
	if p.advice != nil {
		return *p.advice
	}
	var out Diagnostics
	for _, m := range p.prog.Modules {
		if m.FA == nil || std.IsSourcePath(m.Path) || !p.ownsFile(m.Path) {
			continue
		}
		var src string
		hints := analysis.InterfaceValueHints(m.FA, m.Nodes, func() []token.Token {
			src, _ = p.sourceOf(m.Path)
			return lexer.Lex(src)
		}, irbuild.IsProgramStd)
		if len(hints) > 0 {
			out = append(out, frontend.WarningDiagnostics(m.Path, src, hints)...)
		}
	}
	p.advice = &out
	return out
}

// ownsFile reports whether the file at path is the program's own: under
// its root, or anywhere when it has none.
func (p *Program) ownsFile(path string) bool {
	root := p.prog.Root
	if root == "" || !filepath.IsAbs(path) {
		return true
	}
	rel, err := filepath.Rel(root, path)
	return err == nil && rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator))
}
