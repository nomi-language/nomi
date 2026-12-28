package vmhost

// THE COMPILER'S ANSWERS, WRITTEN TO DISK, for a checker and an IR builder
// written in another language to be compared with.
//
// TestCheckExport checks every program this repository holds as `nomi check`
// checks it, lowers the ones the front end accepts, and writes for each what
// the front end reported, what the program declares, what its bodies' names
// and expressions are, what the checker records for the builder, the checked
// syntax tree, and the lowered functions. The README it writes
// (checkexport_readme_test.go) describes the layout; run it with
//
//	NOMI_CHECK_EXPORT=<an empty directory> go test ./vmhost -run '^TestCheckExport$' -count=1 -v -timeout 30m
//
// NOMI_CHECK_EXPORT_ONLY, a regular expression, keeps the programs whose id it
// matches.
//
// Nothing outside this package's tests knows of it. The front end answers its
// diagnostics in the order it prints them, beside the project it checked, and
// everything else is read from the analyses and the images by reflection
// (checkexport_records_test.go, checkexport_image_test.go).
//
// The programs are the groups TestElaborationGate checks (corpusSeeds'
// embedded programs, tourSeeds, specSeeds, goTestStrings), the ones
// testdata/checkexport_programs.txt holds, and every tracked .nomi file, which
// is checked where it is.

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"regexp"
	"runtime"
	"runtime/debug"
	"slices"
	"sort"
	"strconv"
	"strings"
	"sync"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/irbuild"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/tourpackages"
	"github.com/nomi-language/nomi/internal/virtualproject"
	"github.com/nomi-language/nomi/std"
)

// exInput is one program to check: a file of the repository (path), or a text
// (src, in `// FILE:` sections when it is several files).
type exInput struct {
	id, population string
	path, src      string
	// block is the tour block the program is of, when it has several files,
	// and entry the one of them that is run when that is not the block's own.
	// Its data files and the packages the tour links come from there.
	block, entry string
	// own says that the text is one of checkexport_programs.txt, whose files
	// may be of any kind.
	own bool
	// hosts says that the host that loads the program answers its own `host
	// fn`s.
	hosts bool
}

// exHosts is a program whose host answers its `host fn`s. One crosses as
// JSON, one takes a function and does not, one answers nothing, and one is in
// another file.
const exHosts = `// FILE: main.nomi
import std::io
import std::json.{FromJson, ToJson}
import helpers::util

struct Point
    x: Int
    y: Int
end

derive ToJson for Point
derive FromJson for Point

host fn mirror(p: Point, times: Int = 2) -> Point

host fn note(text: String)

host fn apply(n: Int, f: (Int) -> Int) -> Int

export fn flip(x: Int, y: Int) -> Int
    p = mirror(Point{x:, y:})
    note("flipped")
    p.x * 10 + apply(p.y, fn n -> n + 1)
end

fn main()
    all = ["a", "b"] |> Iter.map(util.shout) |> Iter.to_list()
    io.print("${all} ${flip(1, 2)}")
end
// FILE: helpers/util.nomi
pub host fn shout(text: String) -> String
`

// options is how a program is loaded.
func (in exInput) options() []Option {
	if in.hosts {
		return []Option{WithLoaderHosts()}
	}
	return nil
}

// project is the tour block the program is of, as the tour runs it.
func (in exInput) project() (virtualproject.Project, error) {
	src, err := tourpackages.Source(in.block)
	if err != nil {
		return virtualproject.Project{}, err
	}
	if in.entry == "" {
		return virtualproject.FromMarkedSource(src)
	}
	return virtualproject.FromMarkedSourceAt(src, in.entry)
}

// files is the text's files, entry first.
func (in exInput) files() ([]string, map[string]string, error) {
	if in.block == "" {
		names, files, ok := splitFiles(in.src)
		if !ok && in.own {
			names, files = sections(in.src)
		} else if !ok {
			return nil, nil, errors.New("not a program's files")
		}
		return names, files, nil
	}
	project, err := in.project()
	if err != nil {
		return nil, nil, err
	}
	files := project.Files
	entry := project.EntryName
	if files == nil {
		entry = strings.TrimSuffix(entry, ".nomi") + ".nomi"
		files = map[string]string{entry: project.EntrySource}
		for name, text := range project.VirtualFiles {
			if !strings.HasSuffix(name, ".toml") {
				files[name+".nomi"] = text
			}
		}
		if _, written := sections(in.block); written["nomi.toml"] != "" {
			files["nomi.toml"] = written["nomi.toml"]
		}
		for name, text := range project.DataFiles {
			files[name] = text
		}
	}
	names := slices.DeleteFunc(sortedKeys(files), func(name string) bool { return name == entry })
	return append([]string{entry}, names...), files, nil
}

// exManifest is one program's manifest.json.
type exManifest struct {
	ID         string         `json:"id"`
	Population string         `json:"population"`
	Entry      string         `json:"entry"`
	Tests      bool           `json:"tests"`
	Accepted   bool           `json:"accepted"`
	Lowered    bool           `json:"lowered"`
	Files      []exSourceFile `json:"files"`
	Counts     map[string]int `json:"counts"`
}

// exSourceFile is one file of a program.
type exSourceFile struct {
	Name    string `json:"name"`
	Origin  string `json:"origin"`
	Package string `json:"package,omitempty"`
	Sha256  string `json:"sha256"`
}

// exEntry is one program's line of index.json.
type exEntry struct {
	ID       string         `json:"id"`
	Dir      string         `json:"dir"`
	Accepted bool           `json:"accepted"`
	Lowered  bool           `json:"lowered"`
	Counts   map[string]int `json:"counts"`
}

// exTotal is one population's line of index.json.
type exTotal struct {
	Programs int            `json:"programs"`
	Rejected int            `json:"rejected"`
	Counts   map[string]int `json:"counts"`
}

type exIndex struct {
	Totals map[string]*exTotal `json:"totals"`
	All    *exTotal            `json:"all"`
	// Codes counts the diagnostics by code, "" those with none.
	Codes map[string]int `json:"codes"`
	// Unplaced counts the entries no row holds, by table (exKeys.unplaced).
	Unplaced map[string]int `json:"unplaced"`
	Programs []exEntry      `json:"programs"`
}

type checkExporter struct {
	t         *testing.T
	out, root string
	fc        frontend.Config
	schema    *exSchema
	std       *exKeys
	mu        sync.Mutex
	index     exIndex
	// libraries are the std modules an image links, by whether a std
	// program's image.txt holds them.
	libraries map[string]bool
}

// TestCheckExport writes the answers under the directory NOMI_CHECK_EXPORT
// names.
func TestCheckExport(t *testing.T) {
	out := os.Getenv("NOMI_CHECK_EXPORT")
	if out == "" {
		t.Skip("writes the compiler's answers for every program; set NOMI_CHECK_EXPORT to an empty directory outside the repository")
	}
	root, err := filepath.Abs("..")
	if err != nil {
		t.Fatal(err)
	}
	if !filepath.IsAbs(out) {
		t.Fatalf("NOMI_CHECK_EXPORT=%s: name an absolute path", out)
	}
	if strings.HasPrefix(filepath.Clean(out)+"/", root+"/") {
		t.Fatalf("NOMI_CHECK_EXPORT=%s is inside the repository", out)
	}
	if entries, err := os.ReadDir(out); err == nil && len(entries) > 0 {
		t.Fatalf("NOMI_CHECK_EXPORT=%s is not empty", out)
	}
	schema, err := newExSchema(root, "internal/analysis", "internal/ast", "internal/ir", "internal/irbuild", "internal/vm")
	if err != nil {
		t.Fatal(err)
	}
	x := &checkExporter{t: t, out: out, root: root, fc: elabFrontendConfig(t), schema: schema, libraries: map[string]bool{},
		index: exIndex{Totals: map[string]*exTotal{}, All: &exTotal{Counts: map[string]int{}}, Codes: map[string]int{}, Unplaced: map[string]int{}}}
	x.stdlib()
	x.prelude()
	inputs := x.inputs()
	work := t.TempDir()
	var wg sync.WaitGroup
	next := make(chan int)
	for w := 0; w < runtime.NumCPU(); w++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for i := range next {
				x.program(inputs[i], filepath.Join(work, strconv.Itoa(i)))
			}
		}()
	}
	for i := range inputs {
		next <- i
	}
	close(next)
	wg.Wait()
	x.finish()
}

// --- the programs ---------------------------------------------------------------

// inputs is every program but the standard library's modules.
func (x *checkExporter) inputs() []exInput {
	var out []exInput
	list := exec.Command("git", "-C", x.root, "ls-files", "-z", "*.nomi", "*_test.go")
	tracked, err := list.Output()
	if err != nil {
		x.t.Fatalf("list the repository's files: %v", err)
	}
	var goFiles []string
	for _, name := range strings.Split(strings.TrimRight(string(tracked), "\x00"), "\x00") {
		switch {
		case strings.HasSuffix(name, ".nomi") && !strings.HasPrefix(name, "std/"):
			out = append(out, exInput{id: name, population: "files", path: filepath.Join(x.root, name)})
		case strings.HasSuffix(name, "_test.go") && !exNoPrograms[filepath.Dir(name)] && !strings.HasPrefix(name, "vmhost/checkexport_"):
			goFiles = append(goFiles, filepath.Join(x.root, name))
		}
	}
	for _, s := range corpusSeeds(x.t) {
		if strings.Contains(s.name, "#") {
			out = append(out, exInput{id: s.name, population: "embedded", src: s.src})
		}
	}
	for _, s := range tourSeeds(x.t) {
		in := exInput{id: s.name, population: "tour", src: s.src, block: s.block}
		if s.block == "" {
			out = append(out, in)
			continue
		}
		out = append(out, in)
		// The tests of its other files run each from its own file, as
		// `nomi test` runs them.
		project, err := in.project()
		if err != nil {
			x.t.Errorf("%s: %v", in.id, err)
			continue
		}
		for _, name := range project.TestFiles {
			out = append(out, exInput{id: s.name + "/" + name, population: "tour", src: s.src, block: s.block, entry: name})
		}
	}
	for _, s := range specSeeds(x.t) {
		out = append(out, exInput{id: s.name, population: "spec", src: s.src})
	}
	out = append(out, exInput{id: "hosts", population: "embedded", src: exHosts, hosts: true})
	// A text two tests write is checked once.
	seen := map[string]bool{}
	for _, g := range goTestStrings(x.t, goFiles) {
		src, ok := goProgram(g)
		if !ok || seen[src] {
			continue
		}
		seen[src] = true
		rel, _ := filepath.Rel(x.root, g.file)
		id := fmt.Sprintf("%s:%d", filepath.ToSlash(rel), g.line)
		if n := len(out); n > 0 && (out[n-1].id == id || strings.HasPrefix(out[n-1].id, id+"#")) {
			_, last, _ := strings.Cut(out[n-1].id, "#")
			k, _ := strconv.Atoi(last)
			id = fmt.Sprintf("%s#%d", id, max(k, 1)+1)
		}
		out = append(out, exInput{id: id, population: "go", src: src})
	}
	out = append(out, x.ownPrograms()...)
	only, err := regexp.Compile(os.Getenv("NOMI_CHECK_EXPORT_ONLY"))
	if err != nil {
		x.t.Fatalf("NOMI_CHECK_EXPORT_ONLY: %v", err)
	}
	return slices.DeleteFunc(out, func(in exInput) bool { return !only.MatchString(in.id) })
}

// ownPrograms are the programs of testdata/checkexport_programs.txt.
func (x *checkExporter) ownPrograms() []exInput {
	const name = "vmhost/testdata/checkexport_programs.txt"
	text, err := os.ReadFile(filepath.Join(x.root, name))
	if err != nil {
		x.t.Fatal(err)
	}
	var out []exInput
	for _, section := range strings.Split(string(text), "\n=== ")[1:] {
		title, src, _ := strings.Cut(section, "\n")
		out = append(out, exInput{id: name + "#" + strings.ReplaceAll(title, " ", "_"), population: "go", src: src, own: true})
	}
	return out
}

// exNoPrograms are the packages whose tests hold Nomi text that is parsed,
// lexed or formatted and never checked.
var exNoPrograms = map[string]bool{"internal/parser": true, "internal/lexer": true, "internal/format": true,
	"internal/token": true, "internal/highlight": true, "internal/docscheck": true, "internal/doctest": true}

var (
	// exDeclares matches a line that starts a declaration.
	exDeclares = regexp.MustCompile(`(?m)^(pub |private |opaque |export |open )*(fn|host|struct|enum|type|subtype|alias|interface|impl|derive|import|once|embed|test|group|phrase|noun)\b`)
	// exTemplate matches a hole Go's fmt fills.
	exTemplate = regexp.MustCompile(`%[sdvq]`)
)

// goProgram is the program g holds, in `// FILE:` sections when it is several
// files, or false for a text that is not one: it declares nothing, is a
// template, or neither parses nor has a second line.
func goProgram(g goString) (string, bool) {
	is := func(s string) bool {
		if !exDeclares.MatchString(s) || exTemplate.MatchString(s) {
			return false
		}
		if strings.Contains(s, "// FILE:") {
			_, _, ok := splitInput(s)
			return ok
		}
		_, err := parser.Parse(lexer.Lex(s))
		return err == nil || strings.Contains(strings.TrimSpace(s), "\n")
	}
	if g.files == nil {
		return g.src, is(g.src)
	}
	name := func(n string) string {
		if n == "nomi.toml" || strings.HasSuffix(n, "/nomi.toml") || strings.HasSuffix(n, ".nomi") {
			return n
		}
		return n + ".nomi"
	}
	files := map[string]string{}
	programs := 0
	for n, s := range g.files {
		files[name(n)] = s
		if is(s) {
			programs++
		}
	}
	entry := "main.nomi"
	if strings.TrimSpace(g.src) != "" && is(g.src) {
		if _, taken := files[entry]; taken {
			entry = "entry.nomi"
		}
		files[entry] = g.src
	} else if programs == 0 {
		return "", false
	}
	names := sortedKeys(files)
	if _, ok := files[entry]; !ok {
		i := slices.IndexFunc(names, func(n string) bool { return strings.HasSuffix(n, ".nomi") && is(files[n]) })
		if i < 0 {
			return "", false
		}
		entry = names[i]
	}
	var b strings.Builder
	section := func(n string) {
		b.WriteString("// FILE: " + n + "\n" + files[n])
		if !strings.HasSuffix(files[n], "\n") {
			b.WriteString("\n")
		}
	}
	section(entry)
	for _, n := range names {
		if n != entry {
			section(n)
		}
	}
	_, _, ok := splitInput(b.String())
	return b.String(), ok
}

// --- the standard library --------------------------------------------------------

// stdlib exports every module of the standard library as a program of its
// own, checked with its tests. Its nodes' keys are what every other program's
// records name them by, so it goes first.
func (x *checkExporter) stdlib() {
	if err := std.All().AllBodies(); err != nil {
		x.t.Fatal(err)
	}
	lib := std.All()
	x.std = newExKeys(nil, x.schema, x.cleaner(""))
	modules := sortedKeys(lib.Files)
	files := map[string]*exFile{}
	for _, m := range modules {
		src, ok := std.ReadFile(m)
		if !ok {
			x.t.Fatalf("std/%s has no source", m)
		}
		tests, err := lib.TestDecls(m)
		if err != nil {
			x.t.Fatal(err)
		}
		nodes := slices.Clone(lib.Nodes[m])
		for _, n := range tests {
			if !slices.Contains(nodes, n) {
				nodes = append(nodes, n)
			}
		}
		files[m] = newExFile("std/"+m+".nomi", lib.Files[m].FilePath, string(src), nodes, lib.Files[m])
		x.std.addFile(files[m])
	}
	// A record of one module may hold a tree that a record of another
	// names, so every module's records are written before any file is.
	outs := map[string]*exProgram{}
	for _, m := range modules {
		p := x.start(exInput{id: "std/" + m, population: "std"}, x.std)
		p.files = []*exFile{files[m]}
		p.accepted = true
		p.records()
		outs[m] = p
	}
	if err := frontend.StdlibErrors(); err != nil {
		x.t.Fatal(err)
	}
	for _, m := range modules {
		p := outs[m]
		lowered, err := LoadEmbeddedStdlib(m)
		if err != nil {
			x.t.Fatalf("std/%s: %v", m, err)
		}
		p.image(lowered.res, files[m].path)
		p.write()
	}
}

// prelude writes prelude.jsonl: the names every file outside the standard
// library starts with.
func (x *checkExporter) prelude() {
	prog, err := irbuild.AnalyzeVirtual("main", "fn main() end\n", x.fc)
	if err != nil {
		x.t.Fatal(err)
	}
	m := prog.Entry()
	k := newExKeys(x.std, x.schema, x.cleaner(""))
	f := newExFile("main.nomi", m.Path, "fn main() end\n", m.Nodes, m.FA)
	k.addFile(f)
	k.prelude = true
	var rows []string
	for _, row := range k.declarations(f, false) {
		if strings.HasPrefix(row, `{"row":"name"`) {
			rows = append(rows, strings.Replace(row, `"file":"main.nomi",`, "", 1))
		}
	}
	if len(rows) == 0 {
		x.t.Fatal("the prelude binds no name")
	}
	if err := os.WriteFile(filepath.Join(x.out, "prelude.jsonl"), []byte(strings.Join(rows, "\n")+"\n"), 0o644); err != nil {
		x.t.Fatal(err)
	}
}

// --- one program -----------------------------------------------------------------

// exProgram is one program being written.
type exProgram struct {
	x        *checkExporter
	in       exInput
	k        *exKeys
	files    []*exFile
	accepted bool
	lowered  bool
	tests    bool
	parts    map[string][]string
	counts   map[string]int
	codes    map[string]int
	img      string
	// sources are a text input's files, by name.
	sources map[string]string
}

func (x *checkExporter) start(in exInput, k *exKeys) *exProgram {
	return &exProgram{x: x, in: in, k: k, parts: map[string][]string{"diagnostics": nil, "declarations": nil, "bodies": nil},
		counts: map[string]int{}, codes: map[string]int{}}
}

// cleaner spells dir's files by their paths in it, and the repository as
// `<root>`.
func (x *checkExporter) cleaner(dir string) func(string) string {
	var pairs []string
	for _, d := range [][2]string{{dir, ""}, {x.root, "<root>"}} {
		if d[0] == "" {
			continue
		}
		spellings := []string{d[0]}
		if resolved, err := filepath.EvalSymlinks(d[0]); err == nil && resolved != d[0] {
			// The longer spelling holds the shorter one.
			spellings = []string{resolved, d[0]}
		}
		for _, s := range spellings {
			if d[1] == "" {
				pairs = append(pairs, s+"/", "", s, ".")
			} else {
				pairs = append(pairs, s, d[1])
			}
		}
	}
	return strings.NewReplacer(pairs...).Replace
}

// program checks, lowers and writes one program, in dir when it is a text.
func (x *checkExporter) program(in exInput, dir string) {
	entry := in.path
	if entry == "" {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			x.t.Error(err)
			return
		}
		// Diagnostics name the resolved directory.
		if resolved, err := filepath.EvalSymlinks(dir); err == nil {
			dir = resolved
		}
		names, files, err := in.files()
		if err != nil {
			x.t.Errorf("%s: %v", in.id, err)
			return
		}
		if entry, err = writeFiles(dir, names, files); err != nil {
			x.t.Errorf("%s: %v", in.id, err)
			return
		}
		defer os.RemoveAll(dir)
	} else {
		dir = ""
	}
	p := x.start(in, newExKeys(x.std, x.schema, x.cleaner(dir)))
	if in.src != "" {
		_, p.sources, _ = in.files()
	}
	defer func() {
		if r := recover(); r != nil {
			x.t.Errorf("%s: %v\n%s", in.id, r, debug.Stack())
		}
	}()
	p.tests, _ = frontend.FileDeclaresTests(entry)
	prog, err := p.analyze(entry, in)
	fileName := func(path string) string {
		if rel, err := filepath.Rel(x.root, path); in.path != "" && err == nil {
			return filepath.ToSlash(rel)
		}
		return p.k.clean(path)
	}
	addFile := func(path string, nodes []ast.Node, fa *analysis.FileAnalysis) {
		if _, inStd := std.ImageName(path); fa == nil || inStd {
			return
		}
		src, _ := os.ReadFile(path)
		p.files = append(p.files, newExFile(fileName(path), path, string(src), nodes, fa))
	}
	if prog != nil {
		p.accepted = true
		for _, m := range prog.Modules {
			addFile(m.Path, m.Nodes, m.FA)
		}
	} else if err != nil {
		p.diagnose("check", err)
		data, _ := os.ReadFile(entry)
		proj, _ := frontend.New(x.fc).AnalyzeFileSource(entry, string(data), frontend.Mode{Tests: p.tests})
		if proj != nil && proj.FA != nil {
			addFile(entry, proj.Nodes, proj.FA)
			for _, f := range proj.Files {
				addFile(f.Path, f.Nodes, f.FA)
			}
		}
	}
	for _, f := range p.files {
		p.k.addFile(f)
	}
	p.records()
	if len(p.files) == 0 {
		p.broken(entry)
	}
	if p.accepted {
		p.lower(prog, in)
	}
	p.write()
}

// analyze is the program at entry as `nomi check` analyzes it, or the front
// end's error.
func (p *exProgram) analyze(entry string, in exInput) (prog *irbuild.Program, err error) {
	defer func() {
		if r := recover(); r != nil {
			prog, err = nil, fmt.Errorf("the front end panics: %v", r)
		}
	}()
	fc := p.x.fc
	if in.hosts {
		cfg := newConfig(in.options())
		if fc, err = cfg.frontendConfig(); err != nil {
			return nil, err
		}
	}
	return irbuild.AnalyzeFile(entry, fc)
}

// records writes every part the checker answers.
func (p *exProgram) records() {
	// The elaboration's records hold trees the other parts name.
	for _, f := range p.files {
		if p.accepted {
			p.add("elaboration", p.k.elaboration(f))
		} else {
			p.k.elaboration(f)
		}
	}
	for i, f := range p.files {
		p.add("declarations", p.k.declarations(f, i == 0))
		p.add("bodies", p.k.bodies(f))
		p.add("editor", p.k.editor(f))
		if p.accepted {
			p.add("tree", p.k.tree(f))
			p.add("texts", p.k.texts(f))
			p.add("given", p.given(f))
		}
	}
}

// exGiven is one row of given.jsonl.
type exGiven struct {
	File    string        `json:"file"`
	Name    string        `json:"name"`
	Kind    string        `json:"kind"`
	Says    string        `json:"says,omitempty"`
	Table   string        `json:"table,omitempty"`
	Takes   []string      `json:"takes,omitempty"`
	Files   []exGivenFile `json:"files,omitempty"`
	Missing []string      `json:"missing,omitempty"`
	NoJSON  string        `json:"no_json,omitempty"`
}

type exGivenFile struct {
	Path string `json:"path"`
	Size int64  `json:"size"`
}

// given is f's rows of given.jsonl: what each `phrase`, `noun` and `embed`
// expands into, and why each `host fn` cannot be answered in JSON.
func (p *exProgram) given(f *exFile) []string {
	// `phrase$.compiled("a.b", "<table>", [...])` and the others are calls of
	// one form.
	call := func(n ast.Node) *ast.Call {
		if x, ok := n.(*ast.ExprStmt); ok {
			n = x.Expr
		}
		c, _ := n.(*ast.Call)
		return c
	}
	text := func(n ast.Node) string {
		if s, ok := n.(*ast.StringLit); ok {
			return s.Value
		}
		return ""
	}
	var out []string
	for _, n := range f.nodes {
		row := exGiven{File: f.name}
		switch n := n.(type) {
		case *ast.ExternFunc:
			why, recorded := f.fa.HostJSONForms[n]
			if !recorded {
				continue
			}
			row.Name, row.Kind, row.NoJSON = n.Name, "host", p.k.clean(why)
		case *ast.FuncDef:
			if n.Expansion == nil || n.Expansion.Keyword != "phrase" {
				continue
			}
			c := call(n.Body.Stmts[0])
			row.Name, row.Kind, row.Says = n.Name, "phrase", text(c.Args[0])
			row.Table, _ = analysis.PhraseTableText(f.fa, n, c.Args[1].(*ast.StringLit))
			for _, arg := range c.Args[2].(*ast.ListLit).Items {
				row.Takes = append(row.Takes, call(arg).Func.(*ast.FieldAccess).Field.Name)
			}
		case *ast.OnceBinding:
			if n.Expansion == nil {
				continue
			}
			c := call(n.Value)
			row.Name, row.Kind = n.Name, n.Expansion.Keyword
			if files, ok := c.Args[0].(*ast.EmbeddedFiles); ok {
				for _, x := range files.Files {
					row.Files = append(row.Files, exGivenFile{x.Path, x.Size})
				}
				for _, x := range c.Args[1].(*ast.ListLit).Items {
					row.Missing = append(row.Missing, text(x))
				}
			} else {
				row.Says, row.Table = text(c.Args[0]), text(c.Args[1])
			}
		default:
			continue
		}
		var line bytes.Buffer
		enc := json.NewEncoder(&line)
		enc.SetEscapeHTML(false)
		if err := enc.Encode(row); err != nil {
			panic(err)
		}
		out = append(out, strings.TrimSuffix(line.String(), "\n"))
	}
	return out
}

func (p *exProgram) add(part string, rows []string) {
	p.parts[part] = append(p.parts[part], rows...)
	p.counts[part] += len(rows)
}

// lower lowers prog as Check does, writes its image, and reports what a check
// reports of a lowered program.
func (p *exProgram) lower(prog *irbuild.Program, in exInput) {
	program, err := lower(newConfig(in.options()), func() (*irbuild.Program, error) { return prog, nil })
	if err != nil {
		p.diagnose("lower", err)
		return
	}
	p.lowered = true
	p.image(program.res, "")
	if err := program.checkLiterals(); err != nil {
		p.diagnose("literal", err)
		return
	}
	p.diagnose("warning", program.Warnings())
	if err := program.Unsupported(); err != nil {
		p.diagnose("lower", err)
		return
	}
	p.add("effects", p.effects(program))
	if err := program.effectError(program.checkedRoots()...); err != nil {
		p.diagnose("effect", err)
		return
	}
	p.diagnose("advice", program.Advice())
}

// image writes the modules of res that are the program's own: its files' and
// the instances it made of std's generic functions, and for a module of std
// that module.
func (p *exProgram) image(res *irbuild.Result, module string) {
	insts := hidden(reflect.ValueOf(res).Elem(), "instMods").Interface().([]*ir.Module)
	own := func(m *ir.Module) bool {
		return slices.Contains(res.IR, m) || slices.Contains(insts, m) || module != "" && m.Name() == module
	}
	p.lowered = true
	p.img, p.counts["functions"] = imageText(p.k, res, own)
	p.x.mu.Lock()
	defer p.x.mu.Unlock()
	for _, m := range res.IRModules() {
		if own(m) && module != "" {
			p.x.libraries[m.Name()] = true
		} else if !own(m) && !p.x.libraries[m.Name()] {
			p.x.libraries[m.Name()] = false
		}
	}
}

// effects is a row for each call with an effect that a check walks to.
func (p *exProgram) effects(program *Program) []string {
	var out []string
	for _, w := range program.walks(program.checkedRoots()) {
		for _, c := range w.Calls {
			r := p.k.row(nil, "effect")
			r.name("tests")
			r.WriteString(strconv.FormatBool(w.Tests))
			v := reflect.ValueOf(c)
			for _, name := range []string{"Name", "Package", "Import", "Site", "Callee", "Crossing", "Edge", "Chain"} {
				r.name(name)
				r.value(v.FieldByName(name))
			}
			r.WriteByte('}')
			out = append(out, r.String())
		}
	}
	sort.Strings(out)
	return out
}

// exDiagnostic is one row of diagnostics.jsonl.
type exDiagnostic struct {
	Phase    string      `json:"phase"`
	Severity string      `json:"severity"`
	Code     string      `json:"code"`
	File     string      `json:"file"`
	Line     int         `json:"line"`
	Col      int         `json:"col"`
	EndLine  int         `json:"end_line"`
	EndCol   int         `json:"end_col"`
	Message  string      `json:"message"`
	Args     []string    `json:"args,omitempty"`
	Hints    []string    `json:"hints,omitempty"`
	Related  []exRelated `json:"related,omitempty"`
	Fix      *exFix      `json:"fix,omitempty"`
	// Shown is what `nomi check` prints of it, without color.
	Shown string `json:"shown"`
}

type exRelated struct {
	File    string `json:"file"`
	Line    int    `json:"line"`
	Col     int    `json:"col"`
	EndLine int    `json:"end_line"`
	EndCol  int    `json:"end_col"`
	Message string `json:"message"`
}

type exFix struct {
	Title   string     `json:"title,omitempty"`
	File    string     `json:"file,omitempty"`
	Edits   []exEdit   `json:"edits,omitempty"`
	Markers []exMarker `json:"markers,omitempty"`
	Rename  bool       `json:"rename,omitempty"`
}

type exEdit struct {
	Line    int    `json:"line"`
	Col     int    `json:"col"`
	EndLine int    `json:"end_line"`
	EndCol  int    `json:"end_col"`
	Text    string `json:"text"`
}

type exMarker struct {
	Line int `json:"line"`
	Col  int `json:"col"`
}

// diagnose writes err's diagnostics, in order.
func (p *exProgram) diagnose(phase string, err error) {
	if ds, ok := err.(Diagnostics); ok && len(ds) == 0 {
		return
	}
	clean := func(ss []string) []string {
		out := make([]string, len(ss))
		for i, s := range ss {
			out[i] = p.k.clean(s)
		}
		return out
	}
	name := func(path string) string {
		if f := p.k.file(path); f != nil {
			return f.name
		}
		if image, ok := std.ImageName(path); ok {
			return image
		}
		return strings.TrimPrefix(p.k.clean(path), "<root>/")
	}
	var ds Diagnostics
	if !errors.As(err, &ds) {
		ds = Diagnostics{{Message: err.Error()}}
	}
	for _, d := range ds {
		row := exDiagnostic{Phase: phase, Severity: "error", Code: d.Code, File: name(d.Path), Line: d.Line, Col: d.Col,
			EndLine: d.EndLine, EndCol: d.EndCol, Message: p.k.clean(d.Message), Args: clean(d.Args), Hints: clean(d.Hints)}
		switch {
		case d.Hint:
			row.Severity = "hint"
		case d.Warning:
			row.Severity = "warning"
		}
		for _, r := range d.Related {
			row.Related = append(row.Related, exRelated{name(r.Path), r.Line, r.Col, r.EndLine, r.EndCol, p.k.clean(r.Message)})
		}
		if f := d.Fix; f != nil {
			row.Fix = &exFix{Title: p.k.clean(f.Title), Rename: f.Rename}
			if f.Path != "" {
				row.Fix.File = name(f.Path)
			}
			for _, e := range f.Edits {
				row.Fix.Edits = append(row.Fix.Edits, exEdit{e.Start.Line, e.Start.Col, e.End.Line, e.End.Col, e.Text})
			}
			for _, m := range f.Markers {
				row.Fix.Markers = append(row.Fix.Markers, exMarker{m.Line, m.Col})
			}
		}
		row.Shown = shown(d, name, p.k.clean)
		var text bytes.Buffer
		enc := json.NewEncoder(&text)
		enc.SetEscapeHTML(false)
		if err := enc.Encode(row); err != nil {
			panic(err)
		}
		p.codes[d.Code]++
		p.counts["diagnostics_"+row.Severity]++
		p.add("diagnostics", []string{strings.TrimSuffix(text.String(), "\n")})
	}
}

// shown is d as `nomi check` prints it, each file by the name a row gives it.
func shown(d Diagnostic, name, clean func(string) string) string {
	d.Path = name(d.Path)
	d.Related = slices.Clone(d.Related)
	for i := range d.Related {
		d.Related[i].Path = name(d.Related[i].Path)
	}
	var text strings.Builder
	Diagnostics{d}.Render(&text)
	return clean(text.String())
}

// --- writing -------------------------------------------------------------------

func dirName(id string) string {
	return strings.NewReplacer("/", "__", ":", "_", "#", "_").Replace(id)
}

func (p *exProgram) write() {
	x := p.x
	dir := filepath.Join(x.out, p.in.population, dirName(p.in.id))
	m := exManifest{ID: p.in.id, Population: p.in.population, Tests: p.tests, Accepted: p.accepted, Lowered: p.lowered, Counts: p.counts}
	put := func(name, text string) {
		path := filepath.Join(dir, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			x.t.Error(err)
		}
		if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
			x.t.Error(err)
		}
	}
	for part, rows := range p.parts {
		text := ""
		if len(rows) > 0 {
			text = strings.Join(rows, "\n") + "\n"
		}
		put(part+".jsonl", text)
	}
	if p.lowered {
		put("image.txt", p.img)
	}
	for name, src := range p.sources {
		put("src/"+name, src)
	}
	for _, f := range p.files {
		sum := sha256.Sum256([]byte(f.src))
		m.Files = append(m.Files, exSourceFile{Name: f.name, Origin: f.fa.Origin, Package: f.fa.Package, Sha256: hex.EncodeToString(sum[:])})
	}
	switch {
	case p.in.population == "std" || p.in.path != "":
		m.Entry = strings.TrimSuffix(p.in.id, ".nomi") + ".nomi"
	default:
		names, _, _ := p.in.files()
		m.Entry = names[0]
	}
	text, err := json.MarshalIndent(m, "", "  ")
	if err != nil {
		x.t.Error(err)
	}
	put("manifest.json", string(text)+"\n")

	x.mu.Lock()
	defer x.mu.Unlock()
	rel, _ := filepath.Rel(x.out, dir)
	x.index.Programs = append(x.index.Programs, exEntry{ID: p.in.id, Dir: filepath.ToSlash(rel), Accepted: p.accepted, Lowered: p.lowered, Counts: p.counts})
	if x.index.Totals[p.in.population] == nil {
		x.index.Totals[p.in.population] = &exTotal{Counts: map[string]int{}}
	}
	for _, total := range []*exTotal{x.index.Totals[p.in.population], x.index.All} {
		total.Programs++
		if !p.accepted {
			total.Rejected++
		}
		for part, n := range p.counts {
			total.Counts[part] += n
		}
	}
	for code, n := range p.codes {
		x.index.Codes[code] += n
	}
	if p.in.population != "std" {
		for what, n := range p.k.unplaced {
			x.index.Unplaced[what] += n
		}
	}
}

func (x *checkExporter) finish() {
	for what, n := range x.std.unplaced {
		x.index.Unplaced["std "+what] += n
	}
	sort.Slice(x.index.Programs, func(i, j int) bool { return x.index.Programs[i].Dir < x.index.Programs[j].Dir })
	dirs := map[string]string{}
	for _, e := range x.index.Programs {
		if other, taken := dirs[strings.ToLower(e.Dir)]; taken {
			x.t.Errorf("%s and %s are written to one directory", e.ID, other)
		}
		dirs[strings.ToLower(e.Dir)] = e.ID
	}
	for _, name := range sortedKeys(x.libraries) {
		if !x.libraries[name] {
			x.t.Errorf("a program links the module %s, which no std program's image.txt holds", name)
		}
	}
	text, err := json.MarshalIndent(x.index, "", "  ")
	if err != nil {
		x.t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(x.out, "index.json"), append(text, '\n'), 0o644); err != nil {
		x.t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(x.out, "README.md"), []byte(x.readme()), 0o644); err != nil {
		x.t.Fatal(err)
	}
	summary, _ := json.MarshalIndent(map[string]any{"totals": x.index.Totals, "all": x.index.All, "unplaced": x.index.Unplaced}, "", "  ")
	x.t.Logf("%s\n%s", summary, x.out)
}
