package vmhost

// editor.jsonl: what an editor reads of a file at a place in its text, for
// every program's files, and for a file the parser refuses, which the
// language server's analysis checks as far as it goes.

import (
	"maps"
	"os"
	"reflect"
	"slices"
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/fileuri"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/token"
	"github.com/nomi-language/nomi/std"
)

// exPlaces is the most tokens of one file that have an `at` row.
const exPlaces = 24

// editor is f's rows of editor.jsonl: one for the start of each token of a
// sample, at equal steps through the file, and one for each punned label.
func (k *exKeys) editor(f *exFile) []string {
	var places []token.Token
	for _, t := range lexer.Lex(f.src) {
		if t.Line > 0 && t.Col > 0 && strings.TrimSpace(t.Lexeme) != "" {
			places = append(places, t)
		}
	}
	var out []string
	step := (len(places) + exPlaces - 1) / exPlaces
	for i := 0; i < len(places); i += max(step, 1) {
		pos := analysis.Pos{Line: places[i].Line, Col: places[i].Col}
		start, ok := f.offset(pos.Line, pos.Col)
		if !ok {
			continue
		}
		r := k.row(f, "at row")
		r.put("row", "at")
		r.put("at", f.name+":"+strconv.Itoa(start))
		r.name("names")
		r.WriteByte('[')
		for i, name := range k.visible(f, pos) {
			if i > 0 {
				r.WriteByte(',')
			}
			r.text(name)
		}
		r.WriteByte(']')
		if sym := f.fa.SymbolAt(pos); sym != nil && exEditorKinds[sym.Kind] {
			kind, _ := k.schema.constant(reflect.ValueOf(sym.Kind))
			r.put("shows", kind)
		} else if sym != nil {
			r.name("means")
			r.symbol(sym)
			if sym.Kind == analysis.SymbolBinding || sym.Kind == analysis.SymbolParam {
				if text, ok := f.fa.SpellType(f.nodes, sym.Type); ok {
					r.put("written", text)
				}
			}
		}
		r.WriteByte('}')
		out = append(out, r.String())
	}
	labels := slices.SortedFunc(maps.Keys(f.fa.PunnedFieldLabels), func(a, b analysis.Pos) int {
		return (a.Line-b.Line)*1_000_000 + a.Col - b.Col
	})
	for _, pos := range labels {
		if noText(pos.Line, pos.Col) {
			continue
		}
		r := k.row(f, "pun row")
		r.put("row", "pun")
		r.put("at", k.position(f, "", pos.Line, pos.Col, "pun row"))
		sym := f.fa.PunnedFieldLabels[pos]
		r.name("label")
		r.symbol(sym)
		if sym.Type != nil {
			r.put("type", typeText(sym.Type, nil))
		}
		r.WriteByte('}')
		out = append(out, r.String())
	}
	return out
}

// visible is each name of f at pos that a scope inside the file's own
// defines, with where, the ones a block defines after pos among them.
func (k *exKeys) visible(f *exFile, pos analysis.Pos) []string {
	seen := map[string]string{}
	for s := f.fa.ScopeAt(pos); s != nil && s != f.fa.ModuleScope; s = s.Parent {
		for name, sym := range s.Symbols {
			if _, hidden := seen[name]; hidden {
				continue
			}
			start, _ := f.offset(sym.Pos.Line, sym.Pos.Col)
			seen[name] = name + "@" + strconv.Itoa(start)
		}
	}
	return slices.Sorted(maps.Values(seen))
}

// broken writes the rows of a program that is one file, in dir, when its
// parser refuses it: those of editor.jsonl, and one for each error the
// language server shows beside the parser's own.
func (p *exProgram) broken(entry string) {
	if len(p.sources) != 1 {
		return
	}
	src, err := os.ReadFile(entry)
	if err != nil {
		p.x.t.Error(err)
		return
	}
	dm := analysis.NewDocumentManager()
	lib := std.All()
	dm.SetStdlib(lib.Primitives, lib.Modules, lib.Files)
	root, _ := analysis.StdlibPath()
	dm.SetStdlibSource(root, std.ReadFile)
	doc := dm.Open(fileuri.FromPath(entry), string(src))
	if len(doc.Errors) == 0 || doc.Analysis == nil {
		return
	}
	f := newExFile(p.k.clean(entry), entry, string(src), doc.Nodes, doc.Analysis)
	p.k.addFile(f)
	p.add("editor", p.k.editor(f))
	for _, e := range doc.Analysis.TypeErrors {
		r := p.k.row(f, "error row")
		r.put("row", "error")
		r.name("line")
		r.WriteString(strconv.Itoa(e.Line))
		r.name("col")
		r.WriteString(strconv.Itoa(e.Col))
		r.put("message", p.k.clean(e.Message))
		r.WriteByte('}')
		p.add("editor", []string{r.String()})
	}
}
