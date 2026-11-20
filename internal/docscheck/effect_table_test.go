package docscheck

import (
	"fmt"
	"os"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/compilerhosts"
	"github.com/nomi-language/nomi/internal/vm"
)

// effectTableHeader opens the table in docs/tooling.md's "Capability
// lists" that names, for each std module, its functions a call to which
// has an effect a capability list names.
const effectTableHeader = "| Module | Functions with effects |"

// effectRows is that table as the code has it: each std module that
// declares an effect crossing (vm.EffectCrossings, and std/compiler's
// hosts), with the functions it declares, sorted. A crossing a `host`
// module declares is its parent module's, which a program imports: the
// `std::fs::host` functions are std::fs's.
func effectRows() map[string][]string {
	keys := vm.EffectCrossings()
	for _, name := range compilerhosts.Names() {
		if effect, _ := compilerhosts.Effect(name); effect {
			keys[name] = "compiler"
		}
	}
	rows := map[string][]string{}
	for key, std := range keys {
		module := "std::" + strings.TrimSuffix(std, "::host")
		fn := key[strings.LastIndex(key, ".")+1:]
		if !slices.Contains(rows[module], fn) {
			rows[module] = append(rows[module], fn)
		}
	}
	for _, fns := range rows {
		sort.Strings(fns)
	}
	return rows
}

// renderEffectTable is rows as the table docs/tooling.md holds.
func renderEffectTable(rows map[string][]string) string {
	modules := make([]string, 0, len(rows))
	for m := range rows {
		modules = append(modules, m)
	}
	sort.Strings(modules)
	var b strings.Builder
	b.WriteString(effectTableHeader + "\n|---|---|\n")
	for _, m := range modules {
		fns := make([]string, len(rows[m]))
		for i, f := range rows[m] {
			fns[i] = "`" + f + "`"
		}
		fmt.Fprintf(&b, "| `%s` | %s |\n", m, strings.Join(fns, ", "))
	}
	return b.String()
}

// The tooling reference's table of functions with effects is the one the
// binding rows, the VM's intrinsics and std/compiler's hosts give, so a
// function that starts or stops having an effect shows there.
func TestEffectTableMatchesTheBindings(t *testing.T) {
	data, err := os.ReadFile(filepath.Join("..", "..", "docs", "tooling.md"))
	if err != nil {
		t.Fatal(err)
	}
	text := string(data)
	start := strings.Index(text, effectTableHeader)
	if start < 0 {
		t.Fatalf("docs/tooling.md holds no table headed %q", effectTableHeader)
	}
	end := strings.Index(text[start:], "\n\n")
	if end < 0 {
		end = len(text) - start
	}
	got := text[start:start+end] + "\n"
	want := renderEffectTable(effectRows())
	if got != want {
		t.Errorf("docs/tooling.md's table of functions with effects is not the one the code gives; replace it with:\n\n%s", want)
	}
}
