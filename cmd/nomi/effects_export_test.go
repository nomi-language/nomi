package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"maps"
	"os"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"sync"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/vmhost"
)

// TestEffectsReportExport is the command's part of the effects export (the
// harness guide, "Effects"). It writes projects under trees/ in the directory
// NOMI_EFFECTS_EXPORT names, an absolute path, and reports.json, what
// `nomi effects` prints of each with each of its flags, what nomi.toml's
// lists refuse in each of its programs, and what `nomi add` and `nomi update`
// print of its dependencies.
//
// The projects are the ones testdata/effects_projects.txt holds, the packages
// under lib/ as they are and with lists that allow nothing, and the packages
// and files under tests/. Each is in a tree of its own, `$TREE` in every text.
func TestEffectsReportExport(t *testing.T) {
	out := os.Getenv("NOMI_EFFECTS_EXPORT")
	if out == "" {
		t.Skip("writes what `nomi effects` prints for the Rust one; set NOMI_EFFECTS_EXPORT to a directory")
	}
	out, err := filepath.EvalSymlinks(out)
	if err != nil {
		t.Fatal(err)
	}
	t.Setenv("NOMI_COLOR", "never")
	t.Setenv(vmhost.AllCallsEnv, "")
	t.Setenv("NOMI_DIAGNOSTICS", "")
	e := &effectsExport{t: t, trees: filepath.Join(out, "trees")}
	if err := os.RemoveAll(e.trees); err != nil {
		t.Fatal(err)
	}
	e.madeUp()
	e.repository()
	programs := make(chan *effectsProjectExport)
	var workers sync.WaitGroup
	for range runtime.GOMAXPROCS(0) {
		workers.Go(func() {
			for p := range programs {
				p.record()
			}
		})
	}
	for _, p := range e.projects {
		programs <- p
	}
	close(programs)
	workers.Wait()
	e.updates()
	data, err := json.MarshalIndent(map[string]any{"usage": e.arguments(), "projects": e.projects}, "", " ")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(out, "reports.json"), data, 0o644); err != nil {
		t.Fatal(err)
	}
	reports, checked := 0, 0
	for _, p := range e.projects {
		reports += len(p.Reports)
		checked += len(p.Programs)
	}
	t.Logf("%d projects, %d reports, %d programs", len(e.projects), reports, checked)
}

type effectsExport struct {
	t        *testing.T
	trees    string
	projects []*effectsProjectExport
}

// effectsProjectExport is a project, or one file, and what is said of it.
type effectsProjectExport struct {
	Name string `json:"name"`
	// Tree is the project's tree, from the export's directory, and Path the
	// project in it: a directory, a file or ".".
	Tree     string             `json:"tree"`
	Path     string             `json:"path"`
	Reports  []*effectsReported `json:"reports"`
	Programs []*effectsHeld     `json:"programs"`
	// Added is what `nomi add` prints of each key of [dependencies], and
	// Updated what `nomi update` does after the project named From was
	// replaced by this one.
	Added   []*effectsReported `json:"added"`
	Updated *effectsReported   `json:"updated"`
	From    int                `json:"from"`
	// Ways is each call that a report can name one of several ways to.
	Ways []effectsWays `json:"ways"`

	t    *testing.T
	dir  string
	many bool
	// after is what the project reaches, and keys its dependencies.
	after *vmhost.Reach
	keys  []string
}

// effectsWays is the ways to one call of which a report names any, one in
// one run and another in the next: instances of one generic function hold the
// call, and which of them comes first is not fixed (rust/go-defects.md).
type effectsWays struct {
	Site string   `json:"site"`
	Ways []string `json:"ways"`
}

// waysOf is each call that walks reach in ways like that. A report takes the
// first call of a site and an effect, from the first walk that has one. Calls
// are in the order of their position, effect, crossing and holder, whose own
// position is fixed by the call's. So the ones that can come first instead are
// those of that walk with the same crossing and a holder of the same name.
func waysOf(site func(vmhost.EffectCall) string, walks ...[]vmhost.EffectCall) []effectsWays {
	var out []effectsWays
	holder := func(c vmhost.EffectCall) string { return c.Chain[len(c.Chain)-1].Func }
	seen := map[string]bool{}
	for _, calls := range walks {
		first := map[string]vmhost.EffectCall{}
		ways := map[string]map[string]bool{}
		var keys []string
		for _, c := range calls {
			key := c.Site + " " + c.Name
			if seen[key] {
				continue
			}
			f, in := first[key]
			if !in {
				first[key], ways[key], f = c, map[string]bool{}, c
				keys = append(keys, key)
			}
			if c.Crossing == f.Crossing && holder(c) == holder(f) {
				ways[key][c.ReachText()] = true
			}
		}
		for _, key := range keys {
			seen[key] = true
			if len(ways[key]) > 1 {
				out = append(out, effectsWays{Site: site(first[key]), Ways: slices.Sorted(maps.Keys(ways[key]))})
			}
		}
	}
	return out
}

// effectsReported is what one command line printed.
type effectsReported struct {
	Args []string `json:"args"`
	Out  string   `json:"out"`
	// Err is the command's error, which its caller prints.
	Err string `json:"err"`
	// Manifest is nomi.toml after a command that wrote it.
	Manifest string `json:"manifest"`
}

// effectsHeld is what nomi.toml's lists refuse in the program of one file.
type effectsHeld struct {
	File string `json:"file"`
	// Failed is why the program does not check, whatever its lists are.
	Failed string `json:"failed"`
	// Check, Run, Test and Build are the refusals of each command.
	Check *effectsRefused `json:"check"`
	Run   *effectsRefused `json:"run"`
	Test  *effectsRefused `json:"test"`
	Build *effectsRefused `json:"build"`
}

type effectsRefused struct {
	// All is every error, in the short form, and Text what the command
	// prints of them.
	All  []string `json:"all"`
	Text string   `json:"text"`
	// Ways is as a project's, of the walks of this command.
	Ways []effectsWays `json:"ways"`
}

func (e *effectsExport) add(name, tree, path string, many bool) {
	dir := filepath.Join(e.trees, tree)
	e.projects = append(e.projects, &effectsProjectExport{Name: name, Tree: "trees/" + tree, Path: path, From: -1, t: e.t, dir: dir, many: many})
}

// madeUp writes the projects testdata/effects_projects.txt holds: a line
// `=== name` starts one and `--- path` a file of it.
func (e *effectsExport) madeUp() {
	text := mustRead(e.t, filepath.Join(repoRoot(e.t), "cmd", "nomi", "testdata", "effects_projects.txt"))
	for i, one := range strings.Split("\n"+text, "\n=== ")[1:] {
		name, rest, _ := strings.Cut(one, "\n")
		files := map[string]string{}
		for _, file := range strings.Split("\n"+rest, "\n--- ")[1:] {
			path, text, _ := strings.Cut(file, "\n")
			files[path] = strings.TrimSuffix(text, "\n") + "\n"
		}
		tree := fmt.Sprintf("made-%03d", i+1)
		for path, text := range files {
			e.write(filepath.Join(e.trees, tree, path), text)
		}
		path := "."
		if _, in := files["app/main.nomi"]; in && files["nomi-workspace.toml"] == "" {
			path = "app"
		}
		e.add(name, tree, path, true)
	}
}

// repository copies lib/ and tests/.
func (e *effectsExport) repository() {
	root := repoRoot(e.t)
	const none = "\n[effects.self]\neffects = []\n\n[effects.dependencies]\neffects = []\n"
	for _, of := range []string{"lib", "tests"} {
		for _, held := range []bool{false, true} {
			tree := of
			if held {
				tree += "-held"
			}
			dir := filepath.Join(e.trees, tree)
			if err := os.CopyFS(dir, os.DirFS(filepath.Join(root, of))); err != nil {
				e.t.Fatal(err)
			}
			var packages []string
			err := filepath.WalkDir(dir, func(path string, _ os.DirEntry, err error) error {
				if filepath.Base(path) == "nomi.toml" {
					packages = append(packages, path)
				}
				return err
			})
			if err != nil {
				e.t.Fatal(err)
			}
			for _, path := range packages {
				if text := mustRead(e.t, path); held && !strings.Contains(text, "[effects") {
					e.write(path, text+none)
				}
				at, err := filepath.Rel(dir, filepath.Dir(path))
				if err != nil {
					e.t.Fatal(err)
				}
				e.add(tree+" "+at, tree, at, true)
			}
			if of == "tests" && !held {
				files, _, _, err := frontend.CheckedFiles(dir)
				if err != nil {
					e.t.Fatal(err)
				}
				// One in four, since a check of each takes the whole export's
				// time several times over.
				for i := 0; i < len(files); i += 4 {
					file := files[i]
					at, err := filepath.Rel(dir, file)
					if err != nil {
						e.t.Fatal(err)
					}
					e.add(tree+" "+at, tree, at, false)
				}
			}
		}
	}
}

func (e *effectsExport) write(path, text string) {
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		e.t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
		e.t.Fatal(err)
	}
}

func (p *effectsProjectExport) path() string { return filepath.Join(p.dir, p.Path) }

func (p *effectsProjectExport) said(text string) string {
	return strings.ReplaceAll(text, p.dir, "$TREE")
}

// run runs `nomi effects` with args on the project, and puts back the
// nomi.toml that it writes.
func (p *effectsProjectExport) run(args ...string) *effectsReported {
	var b bytes.Buffer
	manifest := filepath.Join(p.path(), "nomi.toml")
	before, _ := os.ReadFile(manifest)
	err := runEffects(&b, append(slices.Clone(args), p.path()))
	r := &effectsReported{Args: args, Out: p.said(b.String())}
	if err != nil {
		r.Err = p.said(err.Error())
	}
	p.put(r, manifest, before)
	return r
}

// put takes what a command wrote to manifest into r, and puts back what it
// held.
func (p *effectsProjectExport) put(r *effectsReported, manifest string, before []byte) {
	after, _ := os.ReadFile(manifest)
	if bytes.Equal(before, after) {
		return
	}
	r.Manifest = string(after)
	if err := os.WriteFile(manifest, before, 0o644); err != nil {
		p.t.Error(err)
	}
}

func (p *effectsProjectExport) record() {
	files, _, _, err := frontend.CheckedFiles(p.path())
	if err != nil {
		p.t.Errorf("%s: %v", p.Name, err)
	}
	forms := [][]string{{"--format", "json"}}
	if p.many {
		forms = append(forms, []string{}, []string{"--check"}, []string{"--check", "--format", "json"})
		for _, file := range files {
			p.Programs = append(p.Programs, p.held(file))
		}
	}
	for _, args := range forms {
		p.Reports = append(p.Reports, p.run(args...))
	}
	if p.many {
		p.writes()
	}
	if r, err := reachOf(p.path(), nil); err == nil {
		p.ofReach(r)
	}
}

// ofReach records what the command prints of r where it needs no more than
// that. The command would check the project again for each.
func (p *effectsProjectExport) ofReach(r *vmhost.Reach) {
	record := func(print func(w io.Writer) error, args ...string) {
		var b bytes.Buffer
		said := &effectsReported{Args: args}
		if err := print(&b); err != nil {
			said.Err = err.Error()
		}
		said.Out = p.said(b.String())
		p.Reports = append(p.Reports, said)
	}
	record(func(w io.Writer) error { writeTree(w, r.Trees(), true); return nil }, "--tree", "--tests")
	record(func(w io.Writer) error { writeMermaid(w, r.Trees(), true); return nil }, "--tree", "--tests", "--format=mermaid")
	if p.many {
		record(func(w io.Writer) error { writeTree(w, r.Trees(), false); return nil }, "--tree")
		record(func(w io.Writer) error { writeMermaid(w, r.Trees(), false); return nil }, "--tree", "--format", "mermaid")
	}
	names := map[string]bool{"std::nothing": true, "nothing": true}
	var walks [][]vmhost.EffectCall
	for _, w := range r.Walks {
		walks = append(walks, w.Calls)
		for _, c := range w.Calls {
			names[c.Name] = true
			if c.Package != "" {
				names[c.Package] = true
			} else {
				names[c.Import], names[r.Project] = true, true
			}
		}
	}
	p.Ways = waysOf(r.SiteOf, walks...)
	for _, name := range slices.Sorted(maps.Keys(names)) {
		record(func(w io.Writer) error { return writeWhy(w, r, name, false) }, "--why", name)
		if p.many {
			record(func(w io.Writer) error { return writeWhy(w, r, name, true) }, "--why", name, "--format", "json")
		}
	}
}

func (p *effectsProjectExport) held(file string) *effectsHeld {
	h := &effectsHeld{File: strings.TrimPrefix(p.said(file), "$TREE/")}
	// What a program does not check for is not its lists' to say.
	if _, err := vmhost.Reached(file); err != nil {
		h.Failed = p.said(err.Error())
		return h
	}
	h.Check = p.refused(vmhost.Check(file))
	program, err := vmhost.Load(file)
	if err != nil {
		p.t.Errorf("%s: %v", file, err)
		return h
	}
	_, err = program.EngineImage()
	h.Run = p.refused(err)
	_, _, err = program.TestImage()
	h.Test = p.refused(err)
	if program.HasMain() {
		_, _, err = program.BuildImage()
		h.Build = p.refused(err)
	}
	// The roots are the ones each command starts from, one walk each. A call
	// that the lists allow in one can be refused in another, so each has its
	// own ways.
	site := func(c vmhost.EffectCall) string { return c.Site }
	ways := func(of *effectsRefused, roots ...vmhost.Roots) {
		if of == nil {
			return
		}
		for _, r := range roots {
			of.Ways = append(of.Ways, waysOf(site, program.EffectCalls(r))...)
		}
	}
	runs := vmhost.Roots{Exports: program.HasExports()}
	tests := vmhost.Roots{Tests: &vmhost.TestOptions{}}
	ways(h.Check, vmhost.Roots{Exports: program.HasExports(), Public: true}, tests)
	ways(h.Run, runs)
	ways(h.Test, tests)
	ways(h.Build, runs)
	return h
}

// refused is err when nomi.toml's lists are what it is about.
func (p *effectsProjectExport) refused(err error) *effectsRefused {
	var all vmhost.Diagnostics
	var calls *vmhost.EffectError
	if errors.As(err, &calls) {
		all = calls.Diagnostics
	} else if !errors.As(err, &all) || !slices.ContainsFunc(all, func(d vmhost.Diagnostic) bool {
		return filepath.Base(d.Path) == "nomi.toml" || strings.HasPrefix(d.Code, "effect")
	}) {
		return nil
	}
	r := &effectsRefused{Text: p.said(vmhost.FormatFailure(err))}
	for _, d := range all {
		r.All = append(r.All, p.said(d.String()))
	}
	return r
}

// writes records what writes nomi.toml: `nomi effects --write`, and what
// `nomi add` prints of each dependency. It works in a copy of the tree, since
// another project of the tree can read the file.
func (p *effectsProjectExport) writes() {
	kept := p.dir
	defer func() { p.dir = kept }()
	copied, err := filepath.EvalSymlinks(p.t.TempDir())
	if err != nil {
		p.t.Error(err)
		return
	}
	p.dir = copied
	if err := os.CopyFS(p.dir, os.DirFS(kept)); err != nil {
		p.t.Error(err)
		return
	}
	for _, args := range [][]string{{"--write"}, {"--write", "--format", "json"}} {
		p.Reports = append(p.Reports, p.run(args...))
	}
	root := p.path()
	d := &dependencyReach{root: root}
	d.reachAfter()
	p.after = d.after
	if m, _ := analysis.LoadManifest(root); m != nil {
		for _, r := range m.Dependencies {
			p.keys = append(p.keys, r.Name)
		}
	}
	slices.Sort(p.keys)
	manifest := filepath.Join(root, "nomi.toml")
	text, _ := os.ReadFile(manifest)
	for _, key := range p.keys {
		var b bytes.Buffer
		d.write(&b, []string{key}, func(r *vmhost.Reach) []string { return addToTable(r, key) })
		said := &effectsReported{Args: []string{key}, Out: p.said(b.String())}
		p.put(said, manifest, text)
		p.Added = append(p.Added, said)
		// What add writes is what it goes on with.
		if said.Manifest != "" {
			d.reachAfter()
			p.after = d.after
		}
	}
}

// updates records what `nomi update` prints when it makes each project of the
// one before it, where the two have the same dependencies.
func (e *effectsExport) updates() {
	for i, p := range e.projects[1:] {
		before := e.projects[i]
		if len(p.keys) == 0 || !slices.Equal(p.keys, before.keys) || p.after == nil || before.after == nil {
			continue
		}
		var b bytes.Buffer
		(&dependencyReach{before: before.after, after: p.after}).write(&b, p.keys, nil)
		p.Updated = &effectsReported{Args: p.keys, Out: b.String()}
		p.From = i
	}
}

// arguments is what `nomi effects` says of command lines that are not its.
func (e *effectsExport) arguments() []*effectsReported {
	var out []*effectsReported
	for _, args := range [][]string{
		{"--nothing"}, {"-x"}, {"a", "b"}, {"--why"}, {"--format"}, {"--format", "xml"}, {"--format="},
		{"--write", "--check"}, {"--tree", "--why", "std::fs", "--write"}, {"--tests"}, {"--format", "mermaid"},
		{"--tree", "--format", "json"}, {"--why=", "--check", "--nothing"}, {"--chekc"}, {"--why", "--check"},
	} {
		_, err := parseEffectsArgs(args)
		r := &effectsReported{Args: args}
		if err != nil {
			r.Err = err.Error()
		}
		out = append(out, r)
	}
	return out
}
