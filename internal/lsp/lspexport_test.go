package lsp

// THE LANGUAGE SERVER'S ANSWERS, WRITTEN TO DISK, for a server written in
// another language to be compared with.
//
// TestLSPExport opens programs in this server, asks the requests an editor
// makes, and writes each question with its answer. The README it writes
// (lspexport_readme_test.go) describes every file and field; run it with
//
//	NOMI_LSP_EXPORT=<an empty directory> go test ./internal/lsp -run '^TestLSPExport$' -count=1 -v -timeout 30m
//
// NOMI_LSP_EXPORT_ONLY, a regular expression, keeps the programs whose id it
// matches; `quick` stands for the subset a change's own check takes
// (exportQuick).
//
// The questions go to the handlers, not over JSON-RPC, after each program's
// lowering (lowerOpen), so no answer depends on timing. Nothing outside this
// package's tests knows of it.

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"runtime/debug"
	"slices"
	"sort"
	"strings"
	"sync"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/artifactcache"
	"github.com/nomi-language/nomi/internal/fileuri"

	protocol "github.com/tliron/glsp/protocol_3_16"
)

// exportQuick matches the programs NOMI_LSP_EXPORT_ONLY=quick keeps.
const exportQuick = `^(snippets/|(files|projects)/(tests/(04|07|08|13|19)-|std/(option|lists|json)\.nomi$))`

// lspExport is one run of TestLSPExport.
type lspExport struct {
	t *testing.T
	// out is the directory written, root the repository's and std its std/.
	out, root, std string
	only           *regexp.Regexp
	// slots bounds the questions asked at once, over every program.
	slots chan struct{}
	mu    sync.Mutex
	index exportIndex
}

// exportIndex is index.json.
type exportIndex struct {
	Sets     map[string]*exportTotal `json:"sets"`
	All      *exportTotal            `json:"all"`
	Programs []exportEntry           `json:"programs"`
}

// exportTotal counts a set's programs and its rows by file.
type exportTotal struct {
	Programs int            `json:"programs"`
	Rows     map[string]int `json:"rows"`
}

// exportEntry is one program's line of index.json.
type exportEntry struct {
	ID   string         `json:"id"`
	Rows map[string]int `json:"rows"`
}

// exportState is a program's program.json: the state of the project and the
// client every row of the program was asked in.
type exportState struct {
	ID string `json:"id"`
	// Base is the directory of the repository the project is in, or "" for
	// one whose files are all in Files.
	Base string `json:"base"`
	// Files are the project's files, by path in it: every one of a project
	// with no Base.
	Files map[string]string `json:"files,omitempty"`
	// Folder is the directory of the project the editor opened, "" for the
	// project's own.
	Folder string `json:"folder,omitempty"`
	// Document is the document places with no file are in, "" for none.
	Document string `json:"document"`
	// All says that every .nomi file under the project is open.
	All bool `json:"all,omitempty"`
	// Open is the text of each open document that is not its file's.
	Open map[string]string `json:"open,omitempty"`
	// Sha256 is the hash of Document's text.
	Sha256 string `json:"sha256,omitempty"`
	// Snippets says that the client accepts completion snippets, NoCreate
	// that it accepts no edit that creates a file, and NoRelated that it
	// reads no related places in diagnostics.
	Snippets  bool `json:"snippets"`
	NoCreate  bool `json:"no_create,omitempty"`
	NoRelated bool `json:"no_related,omitempty"`
}

// exportProgram is one program being asked about.
type exportProgram struct {
	x     *lspExport
	state exportState
	// dir is the project's directory and root the server's folder.
	dir string
	s   *Server
	// strip takes the machine's paths out of a text.
	strip *strings.Replacer
	rows  map[string]*bytes.Buffer
	// written holds the rows written, so that a question asked twice has
	// one.
	written map[string]bool
	count   map[string]int
	// shared numbers the values of texts.jsonl, items.jsonl and
	// signatures.jsonl, by file.
	shared  map[string]map[string]int
	linesMu sync.Mutex
	lines   map[string]*lineIndex
}

// TestLSPExport writes the answers under the directory NOMI_LSP_EXPORT names.
func TestLSPExport(t *testing.T) {
	out := os.Getenv("NOMI_LSP_EXPORT")
	if out == "" {
		t.Skip("writes the language server's answers for every program; set NOMI_LSP_EXPORT to an empty directory outside the repository")
	}
	root, err := filepath.Abs(repoRoot)
	if err != nil {
		t.Fatal(err)
	}
	if !filepath.IsAbs(out) {
		t.Fatalf("NOMI_LSP_EXPORT=%s: name an absolute path", out)
	}
	if strings.HasPrefix(filepath.Clean(out)+"/", root+"/") {
		t.Fatalf("NOMI_LSP_EXPORT=%s is inside the repository", out)
	}
	if entries, err := os.ReadDir(out); err == nil && len(entries) > 0 {
		t.Fatalf("NOMI_LSP_EXPORT=%s is not empty", out)
	}
	keep := os.Getenv("NOMI_LSP_EXPORT_ONLY")
	if keep == "quick" {
		keep = exportQuick
	}
	only, err := regexp.Compile(keep)
	if err != nil {
		t.Fatalf("NOMI_LSP_EXPORT_ONLY: %v", err)
	}
	// A program opened from a record answers as one checked whole; the
	// harness for that is TestOpenFromRecordMatchesAFullCheck.
	t.Setenv(artifactcache.RootEnv, "off")
	x := &lspExport{t: t, out: out, root: root, std: filepath.Join(root, "std"), only: only, slots: make(chan struct{}, runtime.NumCPU()),
		index: exportIndex{Sets: map[string]*exportTotal{}, All: &exportTotal{Rows: map[string]int{}}}}
	x.run(slices.Concat(x.projects(), x.snippets(), x.broken(), x.edits()))
	x.finish()
}

// exportJob asks the programs one server is started for. size orders the
// jobs, the largest first, so that none is left to run alone at the end.
type exportJob struct {
	name string
	size int
	ask  func()
}

// run does jobs, several at once.
func (x *lspExport) run(jobs []exportJob) {
	sort.SliceStable(jobs, func(i, j int) bool { return jobs[i].size > jobs[j].size })
	next := make(chan exportJob)
	var wg sync.WaitGroup
	for range max(1, runtime.NumCPU()/3) {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for job := range next {
				func() {
					defer func() {
						if r := recover(); r != nil {
							x.t.Errorf("%s: %v\n%s", job.name, r, debug.Stack())
						}
					}()
					job.ask()
				}()
			}
		}()
	}
	for _, job := range jobs {
		next <- job
	}
	close(next)
	wg.Wait()
}

// tracked are the repository's files that match a pattern of git's.
func (x *lspExport) tracked(patterns ...string) []string {
	out, err := exec.Command("git", append([]string{"-C", x.root, "ls-files", "-z"}, patterns...)...).Output()
	if err != nil {
		x.t.Fatalf("list the repository's files: %v", err)
	}
	if len(out) == 0 {
		x.t.Fatalf("no tracked file matches %v", patterns)
	}
	return strings.Split(strings.TrimRight(string(out), "\x00"), "\x00")
}

// projects are the tracked .nomi files (the set files) and the projects they
// are in (the set projects), a job for each project. Every file of the
// project is open, as an editor's session may have them: a question about
// references then reads the files' analyses and builds none.
func (x *lspExport) projects() []exportJob {
	names := x.tracked("*.nomi")
	asked := map[string][]string{}
	for _, name := range names {
		dir := analysis.ProjectRoot(filepath.Join(x.root, filepath.FromSlash(name)), x.root)
		files := asked[dir]
		if x.only.MatchString("files/" + name) {
			files = append(files, name)
		}
		asked[dir] = files
	}
	inputs := x.tracked("*.toml")
	var jobs []exportJob
	for _, dir := range sortedNames(asked) {
		base := x.base(dir)
		whole := x.only.MatchString("projects/" + base)
		if len(asked[dir]) == 0 && !whole {
			continue
		}
		inside := func(names []string) (in []string, size int) {
			for _, name := range names {
				if doc, ok := strings.CutPrefix(name, base+"/"); ok {
					in = append(in, doc)
					if info, err := os.Stat(filepath.Join(x.root, name)); err == nil {
						size += int(info.Size())
					}
				}
			}
			return in, size
		}
		docs, _ := inside(names)
		files, size := inside(asked[dir])
		jobs = append(jobs, exportJob{name: "projects/" + base, size: size, ask: func() {
			state := exportState{Base: base, All: true, Snippets: true}
			s := x.serve(dir, state)
			defer s.stopBg()
			for _, doc := range docs {
				x.openFile(s, dir, doc, nil)
			}
			s.docs.IndexEditorFolder(context.Background())
			for _, doc := range files {
				state.ID, state.Document = "files/"+base+"/"+doc, doc
				p := x.program(s, dir, state)
				p.lower(doc)
				p.askFile(doc, 1)
				p.write()
			}
			if whole {
				state.ID, state.Document = "projects/"+base, ""
				p := x.program(s, dir, state)
				tomls, _ := inside(inputs)
				p.askProject(docs, tomls)
				p.write()
			}
		}})
	}
	return jobs
}

// base is dir as a path in the repository, "." for the repository itself.
func (x *lspExport) base(dir string) string {
	rel, err := filepath.Rel(x.root, dir)
	if err != nil {
		x.t.Fatal(err)
	}
	return filepath.ToSlash(rel)
}

// serve starts a server whose editor opened the folder dir, for a client as
// state has it.
func (x *lspExport) serve(dir string, state exportState) *Server {
	s := NewServer()
	s.snippetSupport, s.createFiles, s.relatedInformation = state.Snippets, !state.NoCreate, !state.NoRelated
	s.docs.SetEditorFolder(dir)
	return s
}

// openFile opens the file name of the project at dir with text, or with the
// file's own text when text is nil, and checks it.
func (x *lspExport) openFile(s *Server, dir, name string, text *string) {
	path := filepath.Join(dir, filepath.FromSlash(name))
	if text == nil {
		data, err := os.ReadFile(path)
		if err != nil {
			panic(err)
		}
		disk := string(data)
		text = &disk
	}
	s.docs.Open(fileuri.FromPath(path), *text)
}

// lower lowers the open document name.
func (p *exportProgram) lower(name string) {
	lowerOpen(p.s, storedProject{dir: p.dir}, []string{strings.TrimSuffix(name, ".nomi")})
}

// program is the program asked in s, which has state.
func (x *lspExport) program(s *Server, dir string, state exportState) *exportProgram {
	p := &exportProgram{x: x, state: state, dir: dir, s: s, rows: map[string]*bytes.Buffer{}, written: map[string]bool{}, count: map[string]int{},
		shared: map[string]map[string]int{}, lines: map[string]*lineIndex{}}
	var pairs []string
	for _, d := range [][2]string{{dir, ""}, {x.std, "<std>"}, {x.root, "<root>"}} {
		spellings := []string{d[0]}
		if resolved, err := filepath.EvalSymlinks(d[0]); err == nil && resolved != d[0] {
			// The longer spelling holds the shorter one.
			spellings = []string{resolved, d[0]}
		}
		for _, path := range spellings {
			if d[1] == "" {
				pairs = append(pairs, path+"/", "", path, ".")
			} else {
				pairs = append(pairs, path, d[1])
			}
		}
	}
	p.strip = strings.NewReplacer(pairs...)
	return p
}

// uri is the URI of the project's file name.
func (p *exportProgram) uri(name string) string {
	return fileuri.FromPath(filepath.Join(p.dir, filepath.FromSlash(name)))
}

// row writes a question and its answer to the file kind. at is where it was
// asked, "" for a question about the whole document.
func (p *exportProgram) row(kind, at string, answer any, err error, asked ...exportAsked) {
	fields := make([]string, 0, 4)
	field := func(name string, v any) { fields = append(fields, exportJSON(name)+":"+exportJSON(v)) }
	if at != "" {
		field("at", at)
	}
	for _, a := range asked {
		field(a.name, a.value)
	}
	if err != nil {
		field("error", p.strip.Replace(err.Error()))
	} else {
		field("answer", answer)
	}
	line := "{" + strings.Join(fields, ",") + "}"
	if key := kind + line; !p.written[key] {
		p.written[key] = true
		p.line(kind, line)
	}
}

// exportAsked is a part of a question beside its place.
type exportAsked struct {
	name  string
	value any
}

func (p *exportProgram) line(kind, line string) {
	b := p.rows[kind]
	if b == nil {
		b = &bytes.Buffer{}
		p.rows[kind] = b
	}
	b.WriteString(line)
	b.WriteByte('\n')
	p.count[kind]++
}

// number is the number of value in the shared table file, whose rows give
// each different value once under field.
func (p *exportProgram) number(file, field string, value any) int {
	key := exportJSON(value)
	table := p.shared[file]
	if table == nil {
		table = map[string]int{}
		p.shared[file] = table
	}
	n, ok := table[key]
	if !ok {
		n = len(table)
		table[key] = n
		p.line(file, fmt.Sprintf(`{"n":%d,%q:%s}`, n, field, key))
	}
	return n
}

// text is the number of a hover's, a signature's or a document's text.
func (p *exportProgram) text(s string) int { return p.number("texts", "text", p.strip.Replace(s)) }

// exportJSON is v as JSON, with `<`, `>` and `&` as they are.
func exportJSON(v any) string {
	var b bytes.Buffer
	enc := json.NewEncoder(&b)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(v); err != nil {
		panic(err)
	}
	return strings.TrimSuffix(b.String(), "\n")
}

// --- places ---------------------------------------------------------------------

// file is how rows name the file at uri: its path in the project, `<std>/`
// and its path there, or `<root>/` and its path in the repository.
func (p *exportProgram) file(uri string) string {
	return p.strip.Replace(filepath.ToSlash(uriToPath(uri)))
}

// index is the text of the file at uri by lines, or nil for a folder and a
// file that cannot be read.
func (p *exportProgram) index(uri string) *lineIndex {
	p.linesMu.Lock()
	defer p.linesMu.Unlock()
	li, seen := p.lines[uri]
	if !seen {
		if text, ok := p.s.contentForURI(protocol.DocumentUri(uri)); ok {
			li = newLineIndex(text)
		}
		p.lines[uri] = li
	}
	return li
}

// pos is a position in the file at uri as `line:column`, from 1, the column
// in bytes.
func (p *exportProgram) pos(uri string, at protocol.Position) string {
	col := int(at.Character) + 1
	if li := p.index(uri); li != nil {
		col = li.byteCol(at.Line, at.Character)
	}
	return fmt.Sprintf("%d:%d", at.Line+1, col)
}

func (p *exportProgram) span(uri string, r protocol.Range) string {
	return p.pos(uri, r.Start) + "-" + p.pos(uri, r.End)
}

// in is place in the file at uri, which it names unless the file is the
// program's document.
func (p *exportProgram) in(uri, place string) string {
	file := p.file(uri)
	switch {
	case file == p.state.Document:
		return place
	case place == "":
		return file
	}
	return file + ":" + place
}

// locations are locs as places, in order of file and position.
func (p *exportProgram) locations(locs []protocol.Location) []string {
	locs = slices.Clone(locs)
	sortLocations(locs)
	out := make([]string, len(locs))
	for i, loc := range locs {
		out[i] = p.in(string(loc.URI), p.span(string(loc.URI), loc.Range))
	}
	return out
}

// anyLocations are the locations of an answer that is one, several or none.
func (p *exportProgram) anyLocations(answer any) any {
	switch v := answer.(type) {
	case nil:
		return nil
	case *protocol.Location:
		if v == nil {
			return nil
		}
		return p.locations([]protocol.Location{*v})
	case protocol.Location:
		return p.locations([]protocol.Location{v})
	case []protocol.Location:
		return p.locations(v)
	}
	panic(fmt.Sprintf("an answer of type %T holds no locations this export knows", answer))
}

// --- the files written ------------------------------------------------------------

// write writes the program's files and its line of the index.
func (p *exportProgram) write() {
	if p.state.Document != "" {
		p.state.Sha256 = fmt.Sprintf("%x", sha256.Sum256([]byte(p.index(p.uri(p.state.Document)).content)))
	}
	dir := filepath.Join(p.x.out, filepath.FromSlash(p.state.ID))
	if err := os.MkdirAll(dir, 0o755); err != nil {
		p.x.t.Error(err)
		return
	}
	p.x.writeJSON(filepath.Join(dir, "program.json"), p.state)
	for kind, b := range p.rows {
		if err := os.WriteFile(filepath.Join(dir, kind+".jsonl"), b.Bytes(), 0o644); err != nil {
			p.x.t.Error(err)
		}
	}
	set, _, _ := strings.Cut(p.state.ID, "/")
	x := p.x
	x.mu.Lock()
	defer x.mu.Unlock()
	if x.index.Sets[set] == nil {
		x.index.Sets[set] = &exportTotal{Rows: map[string]int{}}
	}
	for _, total := range []*exportTotal{x.index.Sets[set], x.index.All} {
		total.Programs++
		for kind, n := range p.count {
			total.Rows[kind] += n
		}
	}
	x.index.Programs = append(x.index.Programs, exportEntry{ID: p.state.ID, Rows: p.count})
}

func (x *lspExport) writeJSON(path string, v any) {
	var b bytes.Buffer
	enc := json.NewEncoder(&b)
	enc.SetEscapeHTML(false)
	enc.SetIndent("", " ")
	if err := enc.Encode(v); err != nil {
		x.t.Fatal(err)
	}
	if err := os.WriteFile(path, b.Bytes(), 0o644); err != nil {
		x.t.Fatal(err)
	}
}

// finish writes the README and the index.
func (x *lspExport) finish() {
	if len(x.index.Programs) == 0 {
		x.t.Fatal("no program was asked about")
	}
	sort.Slice(x.index.Programs, func(i, j int) bool { return x.index.Programs[i].ID < x.index.Programs[j].ID })
	x.writeJSON(filepath.Join(x.out, "index.json"), x.index)
	if err := os.WriteFile(filepath.Join(x.out, "README.md"), []byte(strings.ReplaceAll(exportReadme, "''", "`")), 0o644); err != nil {
		x.t.Fatal(err)
	}
	for _, set := range append(sortedNames(x.index.Sets), "all") {
		total := x.index.Sets[set]
		if set == "all" {
			total = x.index.All
		}
		x.t.Logf("%s: %d programs, rows %s", set, total.Programs, exportJSON(total.Rows))
	}
}

func sortedNames[V any](m map[string]V) []string {
	names := make([]string, 0, len(m))
	for name := range m {
		names = append(names, name)
	}
	sort.Strings(names)
	return names
}
