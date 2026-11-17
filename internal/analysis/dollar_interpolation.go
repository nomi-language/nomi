package analysis

import (
	"fmt"
	"slices"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/parser"
)

// DollarInterpolationCode tags the warning that a string writes `$name`
// where a value named `name` is in scope (DollarWarnings).
const DollarInterpolationCode = "dollar-interpolation"

// noteDollarNames records, for the string literal whose opening quote is at
// pos and whose text is texts (a StringLit's value, or the text parts of a
// StringInterp), each name written after a `$` that names a value in scope:
// a parameter, a local or pattern binding, or a `once` (DollarNames). A
// function, a type or a module of that name is no value an interpolation
// would render, so it is not recorded, and neither is a name after `$$` or
// `{$` (DollarWarnings). The text is the decoded one, so this only narrows
// the literals DollarWarnings reads in the source. Each value named is also
// kept in dollarReads, for the help on a binding nothing else reads.
func (fb *FileBodies) noteDollarNames(pos Pos, scope *Scope, texts ...string) {
	if pos.Line <= 0 {
		return
	}
	var names []string
	for _, text := range texts {
		for i := strings.IndexByte(text, '$'); i >= 0 && i < len(text); {
			name := identAt(text, i+1)
			if name != "" && !slices.Contains(names, name) && (i == 0 || text[i-1] != '$' && text[i-1] != '{') {
				if sym := scope.Lookup(name); sym != nil && (sym.Kind == SymbolParam || sym.Kind == SymbolBinding || sym.Kind == SymbolOnce) {
					names = append(names, name)
					if fb.dollarReads == nil {
						fb.dollarReads = map[*Symbol]bool{}
					}
					fb.dollarReads[sym] = true
				}
			}
			next := strings.IndexByte(text[i+1+len(name):], '$')
			if next < 0 {
				break
			}
			i += 1 + len(name) + next
		}
	}
	if len(names) == 0 {
		return
	}
	if fb.DollarNames == nil {
		fb.DollarNames = map[Pos][]string{}
	}
	fb.DollarNames[pos] = names
}

// identAt is the identifier that starts at s[i], or "".
func identAt(s string, i int) string {
	j := i
	for j < len(s) {
		c := s[j]
		if c == '_' || c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || j > i && c >= '0' && c <= '9' {
			j++
			continue
		}
		break
	}
	return s[i:j]
}

// DollarWarnings are the warnings of the file whose analysis is fa and
// whose text is src: one for each quoted or triple-quoted string literal
// that writes `$name` where a value named `name` is in scope
// (FileAnalysis.DollarNames). Nomi interpolates with `${name}` (spec §4
// *String Literals*), so the literal holds the text `$name`, which its
// writer, coming from a language that interpolates with `$`, likely did not
// mean. The program is legal and runs, so this is a warning and never an
// error. Each spans the first such `$name` of its literal, says what a
// one-line literal reads as with every one rewritten, and carries the Fix
// that rewrites them.
//
// A `$name` is read in the source, not the decoded text, and is left alone
// when it follows a `$`, a backslash or a `{`: `$$name`, a triple-quoted
// `\$name`, and MessageFormat's `{$name}`. `\u{24}name` writes the same text
// with no `$` in the source, so it is how a literal keeps the text without
// the warning. A raw or typed literal gets none, and neither does a std
// file.
func DollarWarnings(fa *FileAnalysis, src string) []TypeError {
	if fa == nil || len(fa.DollarNames) == 0 || src == "" {
		return nil
	}
	if _, isStd := stdlibModuleForPath(fa.FilePath); isStd {
		return nil
	}
	starts := make([]Pos, 0, len(fa.DollarNames))
	for pos := range fa.DollarNames {
		starts = append(starts, pos)
	}
	sort.Slice(starts, func(i, j int) bool {
		if starts[i].Line != starts[j].Line {
			return starts[i].Line < starts[j].Line
		}
		return starts[i].Col < starts[j].Col
	})
	lines := lineOffsets(src)
	var out []TypeError
	for _, pos := range starts {
		if pos.Line > len(lines) {
			continue
		}
		off := lines[pos.Line-1] + pos.Col - 1
		if off < 0 || off >= len(src) || src[off] != '"' {
			continue
		}
		all, end, ok := scanStringDollars(src, off)
		if !ok {
			continue
		}
		var refs []dollarRef
		for _, r := range all {
			if slices.Contains(fa.DollarNames[pos], r.name) {
				refs = append(refs, r)
			}
		}
		if len(refs) == 0 {
			continue
		}
		at := func(off int) parser.Pos {
			line := sort.SearchInts(lines, off+1)
			return parser.Pos{Line: line, Col: off - lines[line-1] + 1}
		}
		var edits []parser.Edit
		var names []string
		rewritten := src[off:end]
		for i := len(refs) - 1; i >= 0; i-- {
			r := refs[i]
			rewritten = rewritten[:r.off-off] + "${" + r.name + "}" + rewritten[r.off-off+1+len(r.name):]
		}
		for _, r := range refs {
			edits = append(edits, parser.Edit{Start: at(r.off), End: at(r.off + 1 + len(r.name)), Text: "${" + r.name + "}"})
			if w := "`${" + r.name + "}`"; !slices.Contains(names, w) {
				names = append(names, w)
			}
		}
		first := refs[0]
		start, stop := at(first.off), at(first.off+1+len(first.name))
		help := "to interpolate, write " + strings.Join(names, " and ")
		title := "Write " + names[0]
		if len(names) > 1 {
			title = "Write `${...}`"
		}
		if !strings.Contains(rewritten, "\n") && !strings.Contains(rewritten, "`") {
			help = "to interpolate, write `" + rewritten + "`"
		}
		e := TypeError{
			Line: start.Line, Col: start.Col, EndLine: stop.Line, EndCol: stop.Col,
			Code:    DollarInterpolationCode,
			Message: fmt.Sprintf("`$%s` is text here, not the value of `%s`: Nomi interpolates with `${...}`, not `$`", first.name, first.name),
			Fix:     &parser.Fix{Title: title, Edits: edits},
		}
		out = append(out, e.WithHint(help))
	}
	return out
}

// lineOffsets are the byte offsets at which src's lines start.
func lineOffsets(src string) []int {
	out := []int{0}
	for i := 0; i < len(src); i++ {
		if src[i] == '\n' {
			out = append(out, i+1)
		}
	}
	return out
}

// dollarRef is a `$name` in a string literal's text: the offset of its `$`
// in the source and the name.
type dollarRef struct {
	off  int
	name string
}

// scanStringDollars reads the quoted or triple-quoted literal that opens at
// src[off] and answers each `$name` in its text, not in its `${...}`
// slots, that follows no `$`, backslash or `{`, and the offset past its
// closing quote. ok is false for text that is no whole literal.
func scanStringDollars(src string, off int) (refs []dollarRef, end int, ok bool) {
	triple := strings.HasPrefix(src[off:], `"""`)
	i := off + 1
	if triple {
		i = off + 3
	}
	for i < len(src) {
		c := src[i]
		switch {
		case triple && strings.HasPrefix(src[i:], `"""`):
			return refs, i + 3, true
		case !triple && c == '"':
			return refs, i + 1, true
		case !triple && c == '\n':
			return nil, 0, false
		case c == '\\':
			// An escape in a quoted literal, `\${` in either form, and a
			// backslash before a `$` in a triple-quoted one, which is text
			// its writer put there to keep the `$`.
			if !triple || strings.HasPrefix(src[i+1:], "$") {
				i++
			}
			i++
		case c == '$' && strings.HasPrefix(src[i+1:], "{"):
			i = skipSlot(src, i+2)
			if i < 0 {
				return nil, 0, false
			}
		case c == '$':
			name := identAt(src, i+1)
			if name != "" && src[i-1] != '$' && src[i-1] != '{' {
				refs = append(refs, dollarRef{off: i, name: name})
			}
			i += 1 + len(name)
		default:
			i++
		}
	}
	return nil, 0, false
}

// skipSlot is the offset past the `}` that closes the `${` slot whose
// expression starts at src[i], or -1 when none does. Braces in the
// expression nest, and a string, raw string or codepoint literal in it is
// stepped over whole.
func skipSlot(src string, i int) int {
	depth := 1
	for i < len(src) {
		switch src[i] {
		case '{':
			depth++
			i++
		case '}':
			depth--
			i++
			if depth == 0 {
				return i
			}
		case '"':
			_, end, ok := scanStringDollars(src, i)
			if !ok {
				return -1
			}
			i = end
		case '`':
			j := strings.IndexByte(src[i+1:], '`')
			if j < 0 {
				return -1
			}
			i += j + 2
		case '\'':
			// A codepoint literal: one character, or an escape, and the
			// closing quote.
			from := i + 2
			if strings.HasPrefix(src[i+1:], `\`) {
				from = i + 3
			}
			if from > len(src) {
				return -1
			}
			j := strings.IndexByte(src[from:], '\'')
			if j < 0 {
				return -1
			}
			i = from + j + 1
		default:
			i++
		}
	}
	return -1
}
