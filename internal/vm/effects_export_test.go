package vm

import (
	"cmp"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/compilerhosts"
	"github.com/nomi-language/nomi/internal/effects"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/stdlibadapters"
	"github.com/nomi-language/nomi/internal/stdlibbindings"
)

// TestEffectsExport is this package's part of the effects export (the harness
// guide, "Effects"): what each crossing is to the effect walk, in
// crossings.txt, the std modules an effects list may name, in names.txt, and
// what the walk answers over each image TestIRImage_Export wrote, in
// images.txt. NOMI_EFFECTS_EXPORT names the directory, and
// NOMI_IMAGES the images.
func TestEffectsExport(t *testing.T) {
	out, images := os.Getenv("NOMI_EFFECTS_EXPORT"), os.Getenv("NOMI_IMAGES")
	if out == "" {
		t.Skip("writes what the effect walk answers for the Rust walk; set NOMI_EFFECTS_EXPORT to a directory")
	}
	if images == "" {
		t.Fatal("NOMI_IMAGES names no directory that TestIRImage_Export wrote")
	}
	put := func(name string, b *strings.Builder) {
		if err := os.WriteFile(filepath.Join(out, name), []byte(b.String()), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	var table strings.Builder
	exportCrossings(&table)
	put("crossings.txt", &table)
	var names strings.Builder
	for _, name := range effects.StdNames() {
		names.WriteString(name + "\n")
	}
	put("names.txt", &names)

	var manifests []string
	err := filepath.WalkDir(images, func(path string, _ os.DirEntry, err error) error {
		if err == nil && filepath.Base(path) == "manifest.json" {
			manifests = append(manifests, path)
		}
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	slices.Sort(manifests)
	var walks strings.Builder
	count := 0
	for _, path := range manifests {
		data, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		var m struct {
			Images []struct {
				File string `json:"file"`
			} `json:"images"`
		}
		if err := json.Unmarshal(data, &m); err != nil {
			t.Fatalf("%s: %v", path, err)
		}
		for _, img := range m.Images {
			file := filepath.Join(filepath.Dir(path), img.File)
			rel, err := filepath.Rel(images, file)
			if err != nil {
				t.Fatal(err)
			}
			data, err := os.ReadFile(file)
			if err != nil {
				t.Fatal(err)
			}
			im, err := ir.DecodeImage(data)
			if err != nil {
				t.Fatalf("%s: %v", rel, err)
			}
			fmt.Fprintf(&walks, "= %s\n", filepath.ToSlash(rel))
			exportWalk(&walks, im)
			count++
		}
	}
	put("images.txt", &walks)
	t.Logf("%d images", count)
}

// exportCrossings writes a line for each crossing Go binds, sorted: its key,
// what it is (`pure`, `held`, `unlisted` or `effect`), the std module that
// declares it, what an evaluation that acts on nothing cannot call it for, the
// name it is written by when that is not its key, and its class; "-" for none.
func exportCrossings(b *strings.Builder) {
	m := NewProgram(nil, nil, io.Discard)
	keys := append(stdlibadapters.Names(), compilerhosts.Names()...)
	for key := range m.hosts {
		keys = append(keys, key)
	}
	slices.Sort(keys)
	classes := stdlibbindings.Classes()
	for _, key := range slices.Compact(keys) {
		_, std, unlisted := m.listedCrossing(key, nil)
		pure, held := m.pureCrossing(key), stdlibadapters.Held(key)
		if in, ok := m.hosts[key]; ok {
			held = in.held
		} else if effect, known := compilerhosts.Effect(key); known {
			std, pure = "compiler", !effect
		}
		kind, not := "effect", "-"
		switch {
		case pure:
			kind = "pure"
		case held:
			kind = "held"
		case unlisted:
			kind = "unlisted"
		}
		if m.unboundedCrossing(key) {
			not = "unbounded"
		} else if m.seededCrossing(key) {
			not = "seeded"
		}
		written := m.crossingName(key)
		if written == key {
			written = ""
		}
		fmt.Fprintf(b, "%s\t%s\t%s\t%s\t%s\t%s\n", key, kind, cmp.Or(std, "-"), not, cmp.Or(written, "-"), cmp.Or(classes[key], "-"))
	}
}

// exportWalk writes what the walk over im answers from its main, its boot,
// its exported functions and its tests, in rows whose first part says which:
//
//	reached  a function, the edge that first reached it, and what from
//	call     an effect call, with its chain
//	eval     for a function outside std, what an evaluation of it is refused for
//	refusal  the text of that refusal, as a debugger gives it
//
// Two instances of a generic function have one position and one name, so rows
// can be equal, and which comes first says nothing. They are sorted.
func exportWalk(b *strings.Builder, im ir.Image) {
	entry := im.EntryModule()
	roots, boots := TestRoots(entry)
	if boot := entry.Boot(); boot != nil {
		boots = append([]*ir.Symbol{boot}, boots...)
	}
	for _, f := range entry.Funcs() {
		if f.Name() == "main" && len(f.Params()) == 0 {
			roots = append(roots, MainRoots(entry, f)...)
		}
	}
	for _, e := range im.Exports {
		roots = append(roots, e.Func)
	}
	other := func(key string) (bool, string) {
		if effect, known := compilerhosts.Effect(key); known {
			return effect, "compiler"
		}
		return true, ""
	}
	w := ReachedEffects(entry, im.Modules, roots, nil, EdgeRoot, boots, other)
	at := func(p ir.Pos) string { return fmt.Sprintf("%s:%d:%d", p.File(), p.Line(), p.Col()) }
	name := func(f *ir.Func) string {
		if f == nil {
			return "-"
		}
		return at(f.Pos()) + " " + f.Name()
	}
	var rows []string
	row := func(parts ...string) {
		for i, p := range parts {
			parts[i] = strings.NewReplacer("\t", " ", "\n", " ", "\r", " ").Replace(p)
		}
		rows = append(rows, strings.Join(parts, "\t"))
	}
	kinds := map[*ir.Func]EdgeKind{}
	for _, r := range w.roots {
		kinds[r.to] = r.kind
	}
	for _, f := range w.order {
		parent := w.parent[f]
		kind := kinds[f]
		if parent != nil {
			// The first edge into f of the function that first reached it.
			for _, e := range w.edges[parent] {
				if e.to == f {
					kind = e.kind
					break
				}
			}
		}
		row("reached", name(f), kind.String(), name(parent))
		if f.Pos().Stdlib() {
			continue
		}
		found := w.m.Effects(f)
		switch {
		case slices.ContainsFunc(found.Effects, func(call string) bool { return strings.Contains(call, " cannot run here (") }):
			// What an image lacks, each builder says in its own words.
		case len(found.Effects) > 0:
			row("refusal", name(f), (&EffectsError{Effects: found.Effects}).Error())
		case len(found.Unbounded) > 0:
			row("refusal", name(f), (&UnboundedError{Calls: found.Unbounded}).Error())
		}
		for _, x := range []struct {
			why   string
			calls []string
		}{{"effect", found.Effects}, {"unbounded", found.Unbounded}} {
			for _, call := range x.calls {
				if !strings.Contains(call, " cannot run here (") {
					row("eval", name(f), x.why, call)
				}
			}
		}
	}
	for _, c := range w.Calls {
		row("call", at(c.At), c.Std, c.Crossing, c.Callee, c.Edge.String(), fmt.Sprint(c.Unlisted), ReachText(c.Chain, c.Edge, c.Callee))
	}
	slices.Sort(rows)
	for _, r := range rows {
		b.WriteString(r + "\n")
	}
}
