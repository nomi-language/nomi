package harvest

import (
	"bytes"
	"crypto/sha256"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"sync"
	"unicode/utf8"

	"github.com/BurntSushi/toml"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/expectation"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// largest is how many bytes the files of one program may have together.
const largest = 512 << 10

// generators are the Go test files whose programs are made: from a table
// crossed with another, by a generator, or from programs of the repository
// taken apart, edited or laid out again.
var generators = []string{
	"checker_gaps_test.go", "checkexport_test.go", "elaboration_census_test.go", "feature_matrix_test.go",
	"format_layout_test.go", "format_meaning_test.go", "incremental_fuzz_test.go", "incremental_test.go",
	"interface_fuzz_test.go", "load_order_test.go", "lowering_fuzz_test.go", "lowering_gen_test.go",
	"program_demands_test.go", "run_fuzz_test.go", "stdobjects_decode_test.go", "type_ops_test.go",
}

// How the programs of a test binary are given to the Go command, which is the
// extension of the file that says so.
const (
	// Run is for tests that run their programs.
	Run = "run"
	// Check is for tests that only parse and check them. None was ever run.
	Check = "check"
)

type harvest struct {
	mu    sync.Mutex
	dir   string
	verb  string
	stdin string
	// kept is the text of the repository's own programs, read at the first
	// program (elsewhere).
	kept string
}

var current *harvest

// Start has the programs of this test binary written to the directory that
// NOMI_HARVEST names, if it names one, for the command verb.
func Start(verb string) {
	dir := os.Getenv("NOMI_HARVEST")
	if dir == "" {
		return
	}
	current = &harvest{dir: dir, verb: verb}
	frontend.Observe = current.observe
}

// Source is a program in memory that a test gives the parser or the checker by
// itself, and not through the front end: the text of its entry, and that of
// each other module by its path from the entry.
func Source(text string, modules map[string]string) {
	if h := current; h != nil {
		h.observe(frontend.Observed{Config: frontend.Config{VirtualFiles: modules}, Name: "main", Source: text})
	}
}

// File is Source of a program on disk, whose entry is at path.
func File(path, text string) {
	if h := current; h != nil {
		h.observe(frontend.Observed{EntryPath: path, Source: text})
	}
}

// Input is a reader of text, which is the standard input of the next program.
func Input(text string) io.Reader {
	if h := current; h != nil {
		h.mu.Lock()
		h.stdin = text
		h.mu.Unlock()
	}
	return strings.NewReader(text)
}

// program is what is written of one.
type program struct {
	entry string
	files map[string]string
	stdin string
}

func (h *harvest) observe(o frontend.Observed) {
	h.mu.Lock()
	defer h.mu.Unlock()
	pkg, file, test := caller()
	p, err := h.program(o, file)
	p.stdin, h.stdin = h.stdin, ""
	place := filepath.Join(h.dir, pkg, strings.TrimSuffix(file, "_test.go"))
	if err == nil {
		err = p.write(place, test, h.verb)
	}
	if err != nil {
		h.skip(fmt.Sprintf("%s/%s/%s: %v\n", pkg, strings.TrimSuffix(file, "_test.go"), test, err))
	}
}

// skip adds a line to skipped.txt. A line that cannot be written is lost with
// the programs around it, so it stops the test.
func (h *harvest) skip(line string) {
	err := os.MkdirAll(h.dir, 0o755)
	if err == nil {
		var f *os.File
		if f, err = os.OpenFile(filepath.Join(h.dir, "skipped.txt"), os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o644); err == nil {
			_, err = f.WriteString(line)
			err = errors.Join(err, f.Close())
		}
	}
	if err != nil {
		panic(fmt.Sprintf("harvest: %v", err))
	}
}

// caller is the package, the file and the name of the test that is running:
// the outermost function of a test file on the stack, which is a helper's when
// the helper starts the subtest.
func caller() (pkg, file, test string) {
	pcs := make([]uintptr, 256)
	frames := runtime.CallersFrames(pcs[:runtime.Callers(3, pcs)])
	pkg, file, test = "other", "other_test.go", "other"
	for {
		f, more := frames.Next()
		if strings.HasSuffix(f.File, "_test.go") {
			path, name, _ := strings.Cut(f.Function[strings.LastIndex(f.Function, "/")+1:], ".")
			pkg, file = strings.TrimSuffix(path, "_test"), filepath.Base(f.File)
			test, _, _ = strings.Cut(strings.TrimLeft(name, "(*"), ".")
			test = strings.TrimSuffix(test, ")")
		}
		if !more {
			return pkg, file, test
		}
	}
}

var (
	errElsewhere  = errors.New("the repository has it in tests, docs, the tour or std")
	errFragment   = errors.New("it is statements with no file around them")
	errGenerated  = errors.New("a generator makes it")
	errSession    = errors.New("it is an input of a session")
	errHosts      = errors.New("a host table of the test answers it")
	errPath       = errors.New("it names a path of the test's machine")
	errServer     = errors.New("it asks a server that the test runs")
	errNotText    = errors.New("it has a file that is not text")
	errLarge      = errors.New("it has large files")
	errManifest   = errors.New("its nomi.toml in memory has more than this package writes")
	errProject    = errors.New("its entry is in memory and its project is on disk")
	errUnreadable = errors.New("its files cannot be read")
)

var (
	hostFn = regexp.MustCompile(`(?m)^\s*(?:pub )?host fn (\w+)`)
	server = regexp.MustCompile(`(?:127\.0\.0\.1|localhost|\[::1\]):(\d{5})\b`)
)

// program is what the test gave the front end, as files, or why it is not
// written.
func (h *harvest) program(o frontend.Observed, file string) (program, error) {
	switch {
	case slices.Contains(generators, file):
		return program{}, errGenerated
	case o.Config.AllowUnusedImports || o.Config.StandaloneEntry:
		return program{}, errSession
	}
	p, dir, err := h.files(o)
	if err != nil {
		return p, err
	}
	for name, text := range p.files {
		text = strings.ReplaceAll(text, dir, "<dir>")
		if !utf8.ValidString(text) {
			return p, errNotText
		}
		if strings.Contains(text, strings.TrimSuffix(os.TempDir(), "/")+"/") {
			return p, errPath
		}
		for _, port := range server.FindAllStringSubmatch(text, -1) {
			if n, err := strconv.Atoi(port[1]); err == nil && n >= 32768 {
				return p, errServer
			}
		}
		module := strings.TrimSuffix(name, ".nomi")
		for _, fn := range hostFn.FindAllStringSubmatch(text, -1) {
			if given := o.Config.Provided; given != nil && (given(fn[1]) || given(frontend.HostKey(module, fn[1]))) {
				return p, errHosts
			}
		}
		p.files[name] = text
	}
	return p, nil
}

const testdata = "/testdata/"

// files is the program's entry and files, and the directory they are in on
// disk, or a text no file has for a program in memory.
func (h *harvest) files(o frontend.Observed) (program, string, error) {
	entry := o.EntryPath
	repository, err := expectation.Root()
	if err != nil {
		return program{}, "", errUnreadable
	}
	inside, isOurs := under(repository, entry)
	top, _, _ := strings.Cut(inside, "/")
	isTests := top == "internal" || top == "vmhost"
	if entry == "" || isTests && !strings.Contains(inside, testdata) {
		// A text without a path, or one that the test calls a file of its own
		// directory.
		p, err := inMemory(o)
		switch {
		case err != nil:
		case isFragment(o.Source):
			err = errFragment
		case h.elsewhere(o.Source):
			err = errElsewhere
		}
		return p, "\x00", err
	}
	var dir string
	var paths []string
	if isOurs {
		if !isTests {
			return program{}, "", errElsewhere
		}
		dir, paths, err = inRepository(entry)
	} else {
		if h.elsewhere(o.Source) {
			return program{}, "", errElsewhere
		}
		if dir = temporary(entry); dir == "" {
			dir, paths = filepath.Dir(entry), []string{entry}
		} else {
			paths, err = below(dir)
		}
	}
	if err != nil {
		return program{}, "", err
	}
	p := program{files: map[string]string{}}
	size := 0
	for _, path := range append(paths, entry) {
		name, ok := under(dir, path)
		if !ok {
			return p, "", errUnreadable
		}
		data := []byte(o.Source)
		if path == entry {
			p.entry = name
		} else if data, err = os.ReadFile(path); err != nil {
			return p, "", errUnreadable
		}
		if _, had := p.files[name]; !had {
			size += len(data)
		}
		if size > largest {
			return p, "", errLarge
		}
		p.files[name] = string(data)
	}
	return p, dir, nil
}

// isFragment reports whether text is an expression, or statements of a body: it
// parses, and declares nothing.
func isFragment(text string) bool {
	nodes, err := parser.Parse(lexer.Lex(text))
	if err != nil {
		return false
	}
	for _, node := range nodes {
		switch node.(type) {
		case *ast.ExprStmt, *ast.Binding, *ast.PatternBinding, *ast.Assertion, *ast.Defer, *ast.Return:
		default:
			return false
		}
	}
	return len(nodes) > 0
}

// inMemory is a program whose files the test holds.
func inMemory(o frontend.Observed) (program, error) {
	if o.Config.ProjectRoot != "" {
		return program{}, errProject
	}
	named := func(name string) string {
		if filepath.Ext(name) == ".toml" {
			return name
		}
		return strings.TrimSuffix(name, ".nomi") + ".nomi"
	}
	p := program{entry: named(o.Name), files: map[string]string{}}
	for name, text := range o.Config.VirtualFiles {
		p.files[named(name)] = text
	}
	for name, text := range o.Config.VirtualData {
		p.files[name] = text
	}
	p.files[p.entry] = o.Source
	for name := range p.files {
		if !filepath.IsLocal(name) {
			return p, errUnreadable
		}
	}
	if m := o.Config.VirtualManifest; m != nil {
		text, err := manifest(m)
		if err != nil {
			return p, err
		}
		p.files["nomi.toml"] = text
	}
	return p, nil
}

// manifest is the text of a nomi.toml that says what m does.
func manifest(m *analysis.Manifest) (string, error) {
	if len(m.Dependencies) > 0 || m.Effects != nil {
		return "", errManifest
	}
	tables := map[string]map[string]any{"package": {}}
	set := func(table, key string, value any, isSet bool) {
		if !isSet {
			return
		}
		if tables[table] == nil {
			tables[table] = map[string]any{}
		}
		tables[table][key] = value
	}
	set("package", "name", m.Name, true)
	set("package", "entry_points", m.EntryPoints, m.EntryPoints != nil)
	set("i18n", "locales", m.Locales, m.Locales != nil)
	if m.Locales != nil {
		set("i18n", "source_locale", m.SourceLocale, m.SourceLocale != "")
		set("i18n", "partial_locales", m.PartialLocales, m.PartialLocales != nil)
		set("i18n", "catalogs", m.Catalogs, m.Catalogs != "")
		set("i18n", "web_embedded", m.WebEmbedded, m.WebEmbedded != nil)
	}
	set("money", "custom_currencies", m.CustomCurrencies, m.CustomCurrencies != nil)
	var b bytes.Buffer
	err := toml.NewEncoder(&b).Encode(tables)
	return b.String(), err
}

// inRepository is the directory and the files of a fixture: its own directory
// below testdata, or for a file in testdata itself, the entry and the files it
// imports.
func inRepository(entry string) (string, []string, error) {
	dir := entry[:strings.LastIndex(filepath.ToSlash(entry), testdata)+len(testdata)]
	if name, _, isBelow := strings.Cut(filepath.ToSlash(entry[len(dir):]), "/"); isBelow {
		dir = filepath.Join(dir, name)
		paths, err := below(dir)
		return dir, paths, err
	}
	// An import it cannot resolve is an error of the program's own.
	paths, _ := frontend.ImportedFiles(entry)
	return dir, paths, nil
}

// temporary is the directory of a test's own that holds path (t.TempDir's,
// or one made in the system's), or "".
func temporary(path string) string {
	for _, tmp := range []string{os.TempDir(), resolved(os.TempDir())} {
		rel, ok := under(tmp, path)
		if !ok {
			continue
		}
		parts := strings.Split(rel, "/")
		if len(parts) == 1 {
			return ""
		}
		n := 1
		if len(parts) > 2 && len(parts[1]) >= 3 && strings.Trim(parts[1], "0123456789") == "" {
			n = 2
		}
		return filepath.Join(tmp, filepath.Join(parts[:n]...))
	}
	return ""
}

func resolved(path string) string {
	if real, err := filepath.EvalSymlinks(path); err == nil {
		return real
	}
	return path
}

// under is the slash-separated path from dir to path, when dir holds it.
func under(dir, path string) (string, bool) {
	rel, err := filepath.Rel(dir, path)
	if err != nil || !filepath.IsLocal(rel) {
		return "", false
	}
	return filepath.ToSlash(rel), true
}

// below is every file below dir.
func below(dir string) ([]string, error) {
	var out []string
	err := filepath.WalkDir(dir, func(path string, d fs.DirEntry, err error) error {
		switch {
		case err != nil:
			return errUnreadable
		case d.IsDir():
			return nil
		case !d.Type().IsRegular():
			return errNotText
		}
		out = append(out, path)
		return nil
	})
	return out, err
}

// elsewhere reports whether the text is a program of tests/ or std/, or in a
// page of docs/ or the tour.
func (h *harvest) elsewhere(text string) bool {
	if h.kept == "" {
		root, err := expectation.Root()
		if err != nil {
			panic(fmt.Sprintf("harvest: %v", err))
		}
		var b strings.Builder
		for _, dir := range []string{"tests", "std", "docs", "tour/src/content"} {
			paths, err := below(filepath.Join(root, dir))
			if err != nil {
				panic(fmt.Sprintf("harvest: %s: %v", dir, err))
			}
			for _, path := range paths {
				if ext := filepath.Ext(path); ext == ".nomi" || ext == ".md" || ext == ".mdx" {
					data, err := os.ReadFile(path)
					if err != nil {
						panic(fmt.Sprintf("harvest: %v", err))
					}
					b.WriteByte(0)
					b.Write(data)
				}
			}
		}
		h.kept = b.String()
	}
	text = strings.TrimSpace(text)
	// A line or two is in some page by chance.
	return strings.Count(text, "\n") > 4 && strings.Contains(h.kept, text)
}

func (p program) write(place, test, verb string) error {
	names := make([]string, 0, len(p.files))
	for name := range p.files {
		names = append(names, name)
	}
	slices.Sort(names)
	sum := sha256.New()
	fmt.Fprintf(sum, "%q %q\n", p.entry, p.stdin)
	for _, name := range names {
		fmt.Fprintf(sum, "%q %q\n", name, p.files[name])
	}
	place = filepath.Join(place, fmt.Sprintf("%s@%x", test, sum.Sum(nil)[:4]))
	if _, err := os.Stat(place + "." + verb); err == nil {
		return nil
	}
	put := func(path, text string) error {
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			return err
		}
		return os.WriteFile(path, []byte(text), 0o644)
	}
	for _, name := range names {
		if err := put(filepath.Join(place, filepath.FromSlash(name)), p.files[name]); err != nil {
			return err
		}
	}
	if p.stdin != "" {
		if err := put(place+".stdin", p.stdin); err != nil {
			return err
		}
	}
	return put(place+"."+verb, p.entry)
}
