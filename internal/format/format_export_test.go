package format

import (
	"fmt"
	goast "go/ast"
	goparser "go/parser"
	gotoken "go/token"
	"maps"
	"os"
	"path/filepath"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/doctest"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/token"
)

// TestFormatExport writes what Format answers for every input the Rust crate
// `rust/nomi-format` is compared on, into the directory NOMI_FORMAT_EXPORT
// names. Without the variable it does nothing.
//
// Input n is `n.src` and either `n.out`, its text formatted, or `n.err`, the
// error of a text that does not parse. Where formatting the output changes
// it, `n.again` holds what that gives, or `n.againerr` its error.
// `index.txt` holds one line an input, in order: its population, a tab and
// its name.
//
// The populations are `file` (every tracked .nomi file but those of
// unformattedAllowed), `unformatted` (those), `block` (the spec's and the
// tour's), `test` (every string literal of this package's tests), and one
// for each disturbance of the tracked files. A text that an earlier input
// holds is left out, and so is a disturbed file that does not parse.
func TestFormatExport(t *testing.T) {
	dir := os.Getenv("NOMI_FORMAT_EXPORT")
	if dir == "" {
		t.Skip("NOMI_FORMAT_EXPORT names no directory")
	}
	inputs := formatInputs(t)
	var index strings.Builder
	counts, unstable := map[string]int{}, map[string]int{}
	var mu sync.Mutex
	inParallel(len(inputs), func(n int) {
		base := filepath.Join(dir, strconv.Itoa(n))
		write := func(extension, text string) {
			if err := os.WriteFile(base+extension, []byte(text), 0o644); err != nil {
				t.Error(err)
			}
		}
		write(".src", inputs[n].code)
		out, err := Format(inputs[n].code)
		if err != nil {
			write(".err", err.Error())
			return
		}
		write(".out", out)
		again, err := Format(out)
		if err == nil && again == out {
			return
		}
		mu.Lock()
		unstable[inputs[n].population]++
		mu.Unlock()
		if err != nil {
			write(".againerr", err.Error())
		} else {
			write(".again", again)
		}
	})
	for _, in := range inputs {
		counts[in.population]++
		fmt.Fprintf(&index, "%s\t%s\n", in.population, in.name)
	}
	if err := os.WriteFile(filepath.Join(dir, "index.txt"), []byte(index.String()), 0o644); err != nil {
		t.Fatal(err)
	}

	start, size := time.Now(), 0
	for _, in := range inputs {
		if in.population == "file" {
			size += len(in.code)
			_, _ = Format(in.code)
		}
	}
	t.Logf("%d inputs: %v; of these a second format changes %v; every file (%d bytes) formatted in %v",
		len(inputs), counts, unstable, size, time.Since(start))
}

type formatInput struct{ population, name, code string }

func formatInputs(t *testing.T) []formatInput {
	t.Helper()
	var inputs []formatInput
	seen := map[string]bool{}
	add := func(population, name, code string) {
		if !seen[code] {
			seen[code] = true
			inputs = append(inputs, formatInput{population, name, code})
		}
	}
	root, files := trackedNomiFiles(t)
	read := func(rel string) string {
		data, err := os.ReadFile(filepath.Join(root, rel))
		if err != nil {
			t.Fatal(err)
		}
		return string(data)
	}
	glob := func(pattern string) []string {
		paths, err := filepath.Glob(filepath.Join(root, pattern))
		if err != nil || len(paths) == 0 {
			t.Fatalf("%s: no files, %v", pattern, err)
		}
		for i, path := range paths {
			paths[i], _ = filepath.Rel(root, path)
		}
		return paths
	}

	for _, rel := range files {
		population := "file"
		if _, ok := unformattedAllowed[rel]; ok {
			population = "unformatted"
		}
		add(population, rel, read(rel))
	}
	for _, rel := range append([]string{"docs/spec.md"}, glob("tour/src/content/docs/*.md")...) {
		for _, lang := range []string{"nomi", "nomi-run"} {
			for _, b := range doctest.ExtractBlocks(read(rel), lang) {
				add("block", fmt.Sprintf("%s: line %d", rel, b.Line), b.Code+"\n")
			}
		}
	}
	for _, rel := range glob("internal/format/*_test.go") {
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
	names := slices.Sorted(maps.Keys(disturbances))
	disturbed := make([]string, len(files)*len(names))
	inParallel(len(disturbed), func(i int) {
		code := disturbances[names[i%len(names)]](read(files[i/len(names)]))
		if parses(code) {
			disturbed[i] = code
		}
	})
	for i, code := range disturbed {
		if code != "" {
			add(names[i%len(names)], files[i/len(names)], code)
		}
	}
	return inputs
}

// inParallel calls do with each number below n, on every processor.
func inParallel(n int, do func(int)) {
	next := make(chan int)
	var workers sync.WaitGroup
	for range runtime.GOMAXPROCS(0) {
		workers.Go(func() {
			for i := range next {
				do(i)
			}
		})
	}
	for i := range n {
		next <- i
	}
	close(next)
	workers.Wait()
}

func parses(code string) bool {
	_, _, err := parser.ParseFile(lexer.Lex(code))
	return err == nil
}

// disturbances are the ways a formatted file is made one that is not. Each
// change that is not legal where it is made is left out.
var disturbances = map[string]func(string) string{
	"stripped": func(code string) string {
		lines := strings.Split(code, "\n")
		for i, line := range lines {
			lines[i] = strings.TrimLeft(line, " ")
		}
		return strings.Join(lines, "\n")
	},
	"spaced": func(code string) string { return strings.ReplaceAll(code, "\n", "\n\n\n") },
	// As few lines as the grammar allows.
	"joined": func(code string) string {
		return eachDeclaration(code, func(code string) string {
			for i := 0; i < len(code); i++ {
				if code[i] != '\n' {
					continue
				}
				rest := strings.TrimLeft(code[i:], " \n")
				if joined := code[:i] + " " + rest; rest != "" && parses(joined) {
					code = joined
				}
			}
			return code
		})
	},
	// A line break before every third token.
	"split": func(code string) string {
		return eachDeclaration(code, func(code string) string {
			return atTokens(code, func(n int) string {
				if n%3 == 0 {
					return "\n"
				}
				return ""
			})
		})
	},
	// Comments between tokens, at the end of a line and on their own.
	"commented": func(code string) string {
		return eachDeclaration(code, func(code string) string {
			return atTokens(code, func(n int) string {
				switch n % 11 {
				case 2:
					return fmt.Sprintf(" // c%d\n", n)
				case 7:
					return fmt.Sprintf("\n// d%d\n", n)
				}
				return ""
			})
		})
	},
}

// eachDeclaration changes the parts of code between the blank lines that a
// line without indentation follows. A part that does not parse on its own
// is left as it is.
func eachDeclaration(code string, change func(string) string) string {
	var parts []string
	from := 0
	for i := 0; i+2 < len(code); i++ {
		if code[i] == '\n' && code[i+1] == '\n' && code[i+2] != ' ' && code[i+2] != '\n' {
			parts = append(parts, code[from:i+2])
			from = i + 2
		}
	}
	parts = append(parts, code[from:])
	for i, part := range parts {
		if parses(part) {
			parts[i] = change(part)
		}
	}
	return strings.Join(parts, "")
}

// atTokens puts what text answers for the nth token before it, from the last
// token to the first, wherever the result parses.
func atTokens(code string, text func(int) string) string {
	var starts []int
	offsets := []int{0}
	for i, c := range []byte(code) {
		if c == '\n' {
			offsets = append(offsets, i+1)
		}
	}
	for _, tok := range lexer.Lex(code) {
		if tok.Type != token.NEWLINE && tok.Type != token.BLANK_LINE && tok.Type != token.EOF {
			starts = append(starts, offsets[tok.Line-1]+tok.Col-1)
		}
	}
	for n, at := range slices.Backward(starts) {
		insert := text(n)
		if insert == "" || at > len(code) {
			continue
		}
		if changed := code[:at] + insert + code[at:]; parses(changed) {
			code = changed
		}
	}
	return code
}
