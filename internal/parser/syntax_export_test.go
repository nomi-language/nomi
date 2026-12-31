package parser_test

import (
	"bufio"
	"bytes"
	"errors"
	"fmt"
	goast "go/ast"
	goparser "go/parser"
	gotoken "go/token"
	"math"
	"math/big"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"sort"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/doctest"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/token"
)

// TestSyntaxExport writes what this front end answers for every input the
// Rust crate `rust/nomi-syntax` is compared on, into the directory
// NOMI_SYNTAX_EXPORT names. Without the variable it does nothing.
//
// Input n is three files: `n.src`, its bytes; `n.tokens`, one line a token;
// and `n.syntax`, what the parser's entry points answer (dumpSyntax).
// `index.txt` holds one line an input, in order: its population, a tab and
// its name. `schema.txt` holds one line a struct of internal/ast: its name
// and its fields.
//
// The populations are `file` (every tracked .nomi file), `block` (the spec's
// and the tour's), `fuzz` (every string of every saved fuzz input) and
// `test` (every string literal of the lexer's and the parser's tests, which
// is where the malformed sources are). A text that an earlier input holds is
// left out.
func TestSyntaxExport(t *testing.T) {
	dir := os.Getenv("NOMI_SYNTAX_EXPORT")
	if dir == "" {
		t.Skip("NOMI_SYNTAX_EXPORT names no directory")
	}
	inputs := syntaxInputs(t)
	var index strings.Builder
	counts := map[string]int{}
	for n, in := range inputs {
		counts[in.population]++
		fmt.Fprintf(&index, "%s\t%s\n", in.population, in.name)
		tokens := lexer.Lex(in.code)
		base := filepath.Join(dir, strconv.Itoa(n))
		writeFile(t, base+".src", in.code)
		writeFile(t, base+".tokens", dumpTokens(tokens))
		writeFile(t, base+".syntax", dumpSyntax(tokens))
	}
	writeFile(t, filepath.Join(dir, "index.txt"), index.String())
	writeFile(t, filepath.Join(dir, "schema.txt"), astSchema(t))

	start, size := time.Now(), 0
	for _, in := range inputs {
		if in.population == "file" {
			size += len(in.code)
			_, _, _ = parser.ParseFile(lexer.Lex(in.code))
		}
	}
	t.Logf("%d inputs: %v; every file (%d bytes) lexed and parsed in %v", len(inputs), counts, size, time.Since(start))
}

func writeFile(t *testing.T, path, text string) {
	t.Helper()
	if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
}

type syntaxInput struct{ population, name, code string }

func syntaxInputs(t *testing.T) []syntaxInput {
	t.Helper()
	var inputs []syntaxInput
	seen := map[string]bool{}
	add := func(population, name, code string) {
		if !seen[code] {
			seen[code] = true
			inputs = append(inputs, syntaxInput{population, name, code})
		}
	}
	read := func(rel string) string {
		data, err := os.ReadFile(filepath.Join(repoRoot, rel))
		if err != nil {
			t.Fatal(err)
		}
		return string(data)
	}
	tracked := func(pattern string) []string {
		out, err := exec.Command("git", "-C", repoRoot, "ls-files", "-z", pattern).Output()
		if err != nil || len(out) == 0 {
			t.Fatalf("git ls-files %s: no files, %v", pattern, err)
		}
		return strings.Split(strings.TrimRight(string(out), "\x00"), "\x00")
	}

	for _, rel := range tracked("*.nomi") {
		add("file", rel, read(rel))
	}
	for _, rel := range append([]string{"docs/spec.md"}, tracked("tour/src/content/docs/*.md")...) {
		for _, lang := range []string{"nomi", "nomi-run"} {
			for _, b := range doctest.ExtractBlocks(read(rel), lang) {
				add("block", fmt.Sprintf("%s: line %d", rel, b.Line), withoutDataFiles(b.Code)+"\n")
			}
		}
	}
	for _, rel := range tracked("rust/nomi-syntax/tests/fuzz/saved/*") {
		lines := bufio.NewScanner(strings.NewReader(read(rel)))
		lines.Buffer(nil, 1<<24)
		for n := 1; lines.Scan(); n++ {
			quoted, ok := strings.CutPrefix(lines.Text(), "string(")
			if !ok {
				continue
			}
			code, err := strconv.Unquote(strings.TrimSuffix(quoted, ")"))
			if err != nil {
				t.Fatalf("%s:%d: %v", rel, n, err)
			}
			add("fuzz", fmt.Sprintf("%s: line %d", rel, n), code)
		}
		if err := lines.Err(); err != nil {
			t.Fatal(err)
		}
	}
	for _, pattern := range []string{"internal/lexer/*_test.go", "internal/parser/*_test.go"} {
		for _, rel := range tracked(pattern) {
			fset := gotoken.NewFileSet()
			file, err := goparser.ParseFile(fset, rel, read(rel), 0)
			if err != nil {
				t.Fatal(err)
			}
			goast.Inspect(file, func(n goast.Node) bool {
				lit, ok := n.(*goast.BasicLit)
				if !ok || lit.Kind != gotoken.STRING {
					return true
				}
				code, err := strconv.Unquote(lit.Value)
				if err != nil {
					t.Fatal(err)
				}
				add("test", fmt.Sprintf("%s: line %d", rel, fset.Position(lit.Pos()).Line), code)
				return true
			})
		}
	}
	return inputs
}

// dumpTokens writes one line a token: its kind, position, end when it is
// known, text, and each fact few tokens carry.
func dumpTokens(tokens []token.Token) string {
	var b strings.Builder
	for _, tok := range tokens {
		fmt.Fprintf(&b, "%s %d:%d", tok.Type, tok.Line, tok.Col)
		if tok.EndCol != 0 {
			line := tok.EndLine
			if line == 0 {
				line = tok.Line
			}
			fmt.Fprintf(&b, "-%d:%d", line, tok.EndCol)
		}
		b.WriteString(" " + quoted(tok.Lexeme))
		for _, f := range []struct{ name, value string }{
			{"tag", tok.Tag}, {"problem", tok.Problem}, {"code", tok.Code}, {"source", tok.Source},
		} {
			if f.value != "" {
				b.WriteString(" " + f.name + "=" + quoted(f.value))
			}
		}
		if tok.Indent != 0 {
			fmt.Fprintf(&b, " indent=%d", tok.Indent)
		}
		for _, d := range tok.Dollars {
			fmt.Fprintf(&b, " $%s@%d:%d", d.Name, d.Line, d.Col)
		}
		b.WriteByte('\n')
	}
	return b.String()
}

// quoted is s on one line, in quotes: a backslash, a quote, a line feed and
// a carriage return are escaped, and every other byte stands as it is.
func quoted(s string) string {
	return `"` + strings.NewReplacer(`\`, `\\`, `"`, `\"`, "\n", `\n`, "\r", `\r`).Replace(s) + `"`
}

// dumpSyntax writes what each entry point of the parser answers for tokens:
// ParseFile's tree and end-of-file trivia or its error, ParseAll's errors,
// and for a text with errors ParseResilient's errors, damaged spans and
// tree. A text without errors takes ParseFile's path in all three.
func dumpSyntax(tokens []token.Token) string {
	d := &dumper{}
	nodes, trivia, err := parser.ParseFile(tokens)
	if err != nil {
		d.WriteString("file error\n")
		var parseErr parser.ParseError
		if errors.As(err, &parseErr) {
			d.parseErrors([]parser.ParseError{parseErr})
		} else {
			d.WriteString("  other " + quoted(err.Error()) + "\n")
		}
	} else {
		d.WriteString("file\n")
		d.elements(reflect.ValueOf(nodes), 1)
		d.WriteString("end\n")
		d.elements(reflect.ValueOf(trivia), 1)
	}
	_, all := parser.ParseAll(tokens)
	d.WriteString("all\n")
	d.parseErrors(all)
	recovered, errs, damaged := parser.ParseResilient(tokens)
	if len(errs) > 0 {
		d.WriteString("resilient\n")
		d.parseErrors(errs)
		for _, s := range damaged {
			fmt.Fprintf(d, "  damaged %d:%d-%d:%d\n", s.StartLine, s.StartCol, s.EndLine, s.EndCol)
		}
		d.elements(reflect.ValueOf(recovered), 1)
	}
	return d.String()
}

type dumper struct{ bytes.Buffer }

func (d *dumper) parseErrors(errs []parser.ParseError) {
	for _, e := range errs {
		fmt.Fprintf(d, "  error %d:%d %s %s\n", e.Line, e.Col, quoted(e.Code), quoted(e.Message))
		for _, h := range e.Hints {
			fmt.Fprintf(d, "    hint %s\n", quoted(h))
		}
		if e.Fix == nil {
			continue
		}
		fmt.Fprintf(d, "    fix %s %s %t\n", quoted(e.Fix.Title), quoted(e.Fix.Path), e.Fix.Rename)
		for _, m := range e.Fix.Markers {
			fmt.Fprintf(d, "      marker %d:%d\n", m.Line, m.Col)
		}
		for _, x := range e.Fix.Edits {
			fmt.Fprintf(d, "      edit %d:%d-%d:%d %s\n", x.Start.Line, x.Start.Col, x.End.Line, x.End.Col, quoted(x.Text))
		}
	}
}

// The tree's dump is made by reflection, so no node type and no field can be
// left out of it. A struct is its type's name, its position (Line and Col)
// and its span on one line, and then a line for each other field that is not
// its zero value, in order, indented below it. A pair of fields XLine and
// XCol is one field X. An empty slice counts as a zero value.

func (d *dumper) indent(depth int) {
	for range depth {
		d.WriteString(" ")
	}
}

// elements writes each element of the slice v on lines of its own.
func (d *dumper) elements(v reflect.Value, depth int) {
	for i := range v.Len() {
		d.indent(depth)
		d.value(v.Index(i), depth)
	}
}

// value writes v from the cursor to the end of a line, with what does not
// fit on that line indented below depth.
func (d *dumper) value(v reflect.Value, depth int) {
	switch v.Kind() {
	case reflect.Interface, reflect.Pointer:
		if v.IsNil() {
			d.WriteString("nil\n")
			return
		}
		if n, ok := reflect.TypeAssert[*big.Int](v); v.CanInterface() && ok {
			d.WriteString(n.String() + "\n")
			return
		}
		d.value(v.Elem(), depth)
	case reflect.Struct:
		d.structure(v, depth)
	case reflect.Slice:
		d.WriteString("\n")
		d.elements(v, depth+1)
	case reflect.String:
		d.WriteString(quoted(v.String()) + "\n")
	case reflect.Bool:
		fmt.Fprintf(d, "%t\n", v.Bool())
	case reflect.Int, reflect.Int32, reflect.Int64:
		fmt.Fprintf(d, "%d\n", v.Int())
	case reflect.Uint8:
		fmt.Fprintf(d, "%d\n", v.Uint())
	case reflect.Float64:
		fmt.Fprintf(d, "%016x\n", math.Float64bits(v.Float()))
	default:
		panic("the dump has no form for a " + v.Type().String())
	}
}

func (d *dumper) structure(v reflect.Value, depth int) {
	d.WriteString(v.Type().Name())
	fields := flatFields(v)
	for _, f := range fields {
		if f.name == "" {
			d.WriteString(" @" + f.pos)
		}
		if span, ok := f.value.(ast.Span); ok && !span.IsZero() {
			fmt.Fprintf(d, " %d:%d-%d:%d", span.StartLine, span.StartCol, span.EndLine, span.EndCol)
		}
	}
	d.WriteString("\n")
	for _, f := range fields {
		_, isSpan := f.value.(ast.Span)
		switch {
		case f.name == "" || isSpan:
		case f.pos != "":
			d.indent(depth + 1)
			d.WriteString(f.name + ": " + f.pos + "\n")
		default:
			d.indent(depth + 1)
			d.WriteString(f.name + ": ")
			d.value(f.field, depth+1)
		}
	}
}

// flatField is a field of a struct that is not its zero value: a value, or a
// position made of two fields.
type flatField struct {
	name  string
	pos   string
	field reflect.Value
	value any // the field's value, when it is exported
}

// flatFields is v's fields in order, those of an embedded struct in its
// place.
func flatFields(v reflect.Value) []flatField {
	var out []flatField
	for i := 0; i < v.NumField(); i++ {
		sf, field := v.Type().Field(i), v.Field(i)
		if sf.Anonymous {
			out = append(out, flatFields(field)...)
			continue
		}
		if prefix, ok := strings.CutSuffix(sf.Name, "Line"); ok && i+1 < v.NumField() && v.Type().Field(i+1).Name == prefix+"Col" {
			line, col := field.Int(), v.Field(i+1).Int()
			if line != 0 || col != 0 {
				out = append(out, flatField{name: prefix, pos: fmt.Sprintf("%d:%d", line, col)})
			}
			i++
			continue
		}
		if field.IsZero() || field.Kind() == reflect.Slice && field.Len() == 0 {
			continue
		}
		f := flatField{name: sf.Name, field: field}
		if field.CanInterface() {
			f.value = field.Interface()
		}
		out = append(out, f)
	}
	return out
}

// astSchema is one line for each struct type internal/ast declares, sorted:
// its name and its fields' names.
func astSchema(t *testing.T) string {
	t.Helper()
	files, err := filepath.Glob(filepath.Join(repoRoot, "internal/ast/*.go"))
	if err != nil || len(files) == 0 {
		t.Fatalf("no files of internal/ast: %v", err)
	}
	var lines []string
	for _, path := range files {
		if strings.HasSuffix(path, "_test.go") {
			continue
		}
		file, err := goparser.ParseFile(gotoken.NewFileSet(), path, nil, 0)
		if err != nil {
			t.Fatal(err)
		}
		goast.Inspect(file, func(n goast.Node) bool {
			spec, ok := n.(*goast.TypeSpec)
			if !ok {
				return true
			}
			if st, ok := spec.Type.(*goast.StructType); ok {
				line := spec.Name.Name
				for _, field := range st.Fields.List {
					for _, name := range field.Names {
						line += " " + name.Name
					}
				}
				lines = append(lines, line)
			}
			return false
		})
	}
	sort.Strings(lines)
	return strings.Join(lines, "\n") + "\n"
}
