package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"maps"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"

	"github.com/nomi-language/nomi/internal/pkgcache"
	"github.com/nomi-language/nomi/internal/pkgfetch/pkgfetchtest"
)

// TestPackagesExport runs the commands that change a project's dependencies
// (`nomi fetch`, `add`, `remove`, `update` and `outdated`) on projects it
// makes, and writes what each did to the empty directory NOMI_PACKAGES_EXPORT
// names, an absolute path, for the Rust commands to do the same
// (rust/nomi-project/tests/packages.rs). Without the variable it is skipped.
//
// packages.json has the cases. A case is steps in one directory, `$CASE` in
// every text: the project is in work/ and its package cache is cache/. A step
// is the files it changes first, a command, what the command printed, the
// files after it, and each request it made with its answer, whose server is
// `$HOST`. git/ holds the repositories that git reads, and the `git` that both
// sides run, which reaches no other machine and logs its arguments to git.log.
func TestPackagesExport(t *testing.T) {
	out := os.Getenv("NOMI_PACKAGES_EXPORT")
	if out == "" {
		t.Skip("writes what the package commands do for the Rust commands; set NOMI_PACKAGES_EXPORT to an empty directory")
	}
	e := &packagesExport{t: t, git: filepath.Join(out, "git")}
	e.gitHost()
	e.addCases()
	e.layoutCases()
	e.fetchCases()
	e.updateCases()
	e.workspaceCases()
	e.directoryCases()
	e.wordCases()
	e.gitCases()
	e.releaseCases()
	data, err := json.MarshalIndent(map[string]any{"cases": e.cases}, "", " ")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(out, "packages.json"), data, 0o644); err != nil {
		t.Fatal(err)
	}
	steps := 0
	for _, c := range e.cases {
		steps += len(c.Steps)
	}
	t.Logf("%d cases, %d steps", len(e.cases), steps)
}

type packagesExport struct {
	t     *testing.T
	git   string
	cases []*packagesCase
}

// packagesCase is one directory and the commands run in it, in order.
type packagesCase struct {
	Name string `json:"name"`
	// Release is the release the `nomi` is, or "" for one built from source.
	Release string `json:"release"`
	// Git is whether `git` is on the command path.
	Git   bool            `json:"git"`
	Steps []*packagesStep `json:"steps"`

	t       *testing.T
	cli     *moduleCLI
	base    string
	gitLog  string
	server  *httptest.Server
	mu      sync.Mutex
	answers map[string]packagesAnswer
	// instead is the answer to a path in place of the server of
	// repositories' own.
	instead map[string]packagesAnswer
}

// packagesStep is a command, or with no Args only the files it changes.
type packagesStep struct {
	// Edits is the text of each file changed before the command, by its path
	// from the case's directory, or null for one that is removed.
	Edits   map[string]*string        `json:"edits"`
	Dir     string                    `json:"dir"`
	Args    []string                  `json:"args"`
	Exit    int                       `json:"exit"`
	Stdout  string                    `json:"stdout"`
	Stderr  string                    `json:"stderr"`
	Answers map[string]packagesAnswer `json:"answers"`
	GitLog  string                    `json:"git_log"`
	// Work is the text of each file of work/, and Cache the mode and the
	// SHA-256 of each file of cache/, or the mode of each directory.
	Work  map[string]string `json:"work"`
	Cache map[string]string `json:"cache"`
}

type packagesAnswer struct {
	Code   int    `json:"code"`
	Status string `json:"status"`
	Body   string `json:"body"`
}

// open starts a case whose project has files.
func (e *packagesExport) open(name string, files map[string]string) *packagesCase {
	e.t.Helper()
	cli := newModuleCLI(e.t)
	base, err := filepath.EvalSymlinks(e.t.TempDir())
	if err != nil {
		e.t.Fatal(err)
	}
	c := &packagesCase{
		Name: name, t: e.t, cli: cli, base: base,
		gitLog:  filepath.Join(e.git, "git.log"),
		instead: map[string]packagesAnswer{},
	}
	c.server = httptest.NewServer(http.HandlerFunc(c.record))
	e.t.Cleanup(c.server.Close)
	cli.cache = filepath.Join(base, "cache")
	e.t.Cleanup(func() { makeWritable(cli.cache) })
	cli.setEnv("NOMI_PACKAGE_CACHE", cli.cache)
	cli.setEnv("NOMI_TEST_PACKAGE_HOSTS", "example.com="+c.server.URL+",github.com="+c.server.URL)
	c.write(files)
	e.cases = append(e.cases, c)
	return c
}

func (c *packagesCase) host() *pkgfetchtest.Server { return c.cli.host }

// record answers a request as the server of repositories does, and keeps it.
func (c *packagesCase) record(w http.ResponseWriter, r *http.Request) {
	url := r.URL.String()
	answer, ok := c.instead[url]
	if !ok {
		got, err := http.Get(c.cli.host.URL + url)
		if err != nil {
			http.Error(w, err.Error(), http.StatusBadGateway)
			return
		}
		defer got.Body.Close()
		body, _ := io.ReadAll(got.Body)
		answer = packagesAnswer{Code: got.StatusCode, Status: got.Status, Body: hex.EncodeToString(body)}
	}
	c.mu.Lock()
	c.answers["$HOST"+url] = answer
	c.mu.Unlock()
	body, _ := hex.DecodeString(answer.Body)
	w.WriteHeader(answer.Code)
	_, _ = w.Write(body)
}

// write starts the next step with the files it changes, in work/ unless the
// path starts with cache/. The text "-" removes the file.
func (c *packagesCase) write(files map[string]string) {
	c.t.Helper()
	s := &packagesStep{Edits: map[string]*string{}}
	for name, text := range files {
		if !strings.HasPrefix(name, "cache/") {
			name = "work/" + name
		}
		path := filepath.Join(c.base, filepath.FromSlash(name))
		// The cache's directories are read-only.
		if dir := filepath.Dir(path); isDir(dir) {
			if err := os.Chmod(dir, 0o755); err != nil {
				c.t.Fatal(err)
			}
		}
		makeWritable(path)
		if err := os.RemoveAll(path); err != nil {
			c.t.Fatal(err)
		}
		if text == "-" {
			s.Edits[name] = nil
			continue
		}
		s.Edits[name] = &text
		writeExport(c.t, path, text, 0o644)
	}
	c.Steps = append(c.Steps, s)
}

func writeExport(t *testing.T, path, text string, mode os.FileMode) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(text), mode); err != nil {
		t.Fatal(err)
	}
}

func isDir(path string) bool {
	info, err := os.Stat(path)
	return err == nil && info.IsDir()
}

func makeWritable(root string) {
	_ = filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err == nil && d.IsDir() {
			return os.Chmod(path, 0o755)
		}
		return nil
	})
}

// run is a command in work/.
func (c *packagesCase) run(args ...string) {
	c.t.Helper()
	c.runIn("work", args...)
}

// runIn is a command in dir, a directory of the case.
func (c *packagesCase) runIn(dir string, args ...string) {
	c.t.Helper()
	if c.Steps[len(c.Steps)-1].Args != nil {
		c.write(nil)
	}
	s := c.Steps[len(c.Steps)-1]
	c.mu.Lock()
	c.answers = map[string]packagesAnswer{}
	c.mu.Unlock()
	_ = os.Remove(c.gitLog)
	path := filepath.Join(c.base, filepath.FromSlash(dir))
	if err := os.MkdirAll(path, 0o755); err != nil {
		c.t.Fatal(err)
	}
	plain := func(text string) string {
		text = strings.ReplaceAll(text, c.server.URL, "$HOST")
		return strings.ReplaceAll(text, c.base, "$CASE")
	}
	full := make([]string, len(args))
	for i, arg := range args {
		full[i] = strings.ReplaceAll(arg, "$CASE", c.base)
	}
	cmd := exec.Command(c.cli.bin, full...)
	cmd.Dir, cmd.Env = path, append(slices.Clone(c.cli.env), "PWD="+path)
	var stdout, stderr bytes.Buffer
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	err := cmd.Run()
	if exit := (*exec.ExitError)(nil); err != nil && !errors.As(err, &exit) {
		c.t.Fatal(err)
	}
	s.Dir, s.Args, s.Exit = dir, args, cmd.ProcessState.ExitCode()
	s.Stdout, s.Stderr = plain(stdout.String()), plain(stderr.String())
	log, _ := os.ReadFile(c.gitLog)
	s.GitLog = plain(string(log))
	c.mu.Lock()
	s.Answers = c.answers
	c.mu.Unlock()
	s.Work, s.Cache = map[string]string{}, map[string]string{}
	c.each("work", func(name string, info fs.FileInfo, data []byte) {
		if !info.IsDir() {
			s.Work[name] = string(data)
		}
	})
	c.each("cache", func(name string, info fs.FileInfo, data []byte) {
		s.Cache[name] = fmt.Sprintf("%o", info.Mode().Perm())
		// The time of the last prune is the time of the run.
		if !info.IsDir() && filepath.Base(name) != ".pruned" {
			s.Cache[name] += fmt.Sprintf(" %x", sha256.Sum256(data))
		}
	})
}

// each gives do every file and directory below dir.
func (c *packagesCase) each(dir string, do func(string, fs.FileInfo, []byte)) {
	c.t.Helper()
	root := filepath.Join(c.base, dir)
	if !isDir(root) {
		return
	}
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		info, err := d.Info()
		if err != nil {
			return err
		}
		var data []byte
		if !d.IsDir() {
			if data, err = os.ReadFile(path); err != nil {
				return err
			}
		}
		rel, err := filepath.Rel(root, path)
		do(filepath.ToSlash(rel), info, data)
		return err
	})
	if err != nil {
		c.t.Fatal(err)
	}
}

// packageText is a manifest of a package called name, with the lines of deps
// as its dependencies.
func packageText(name string, deps ...string) string {
	text := "[package]\nname = \"" + name + "\"\n"
	if len(deps) > 0 {
		text += "\n[dependencies]\n" + strings.Join(deps, "\n") + "\n"
	}
	return text
}

// at is an entry of [dependencies]. A path with more than three names has the
// package's directory after its repository.
func at(name, path, version string) string {
	names := strings.Split(path, "/")
	text := fmt.Sprintf("%s = { repo = %q", name, strings.Join(names[:3], "/"))
	if len(names) > 3 {
		text += fmt.Sprintf(", subdir = %q", strings.Join(names[3:], "/"))
	}
	return text + fmt.Sprintf(", version = %q }", version)
}

// library is the files of a repository that is one package.
func library(name string, deps ...string) map[string]string {
	return map[string]string{
		"nomi.toml":    packageText(name, deps...),
		name + ".nomi": "pub fn hello() -> String\n  \"hello from " + name + "\"\nend\n",
	}
}

const exportApp = "pub fn one() -> Int\n  1\nend\n"

// project is the files of a project with the dependencies deps.
func project(deps ...string) map[string]string {
	return map[string]string{"nomi.toml": packageText("app", deps...), "main.nomi": exportApp}
}

const (
	greet = "example.com/owner/greet"
	words = "example.com/owner/words"
	mono  = "example.com/owner/mono"
)

// publish puts up greet, which needs words at v1.2.0, words, and mono, a
// repository of the packages parse and print and of a directory that is none.
func (c *packagesCase) publish() {
	h := c.host()
	for _, v := range []string{"v1.0.0", "v1.1.0", "v2.0.0", "v2.1.0-beta.1"} {
		h.Tag(greet, v, library("greet"))
	}
	h.Tag(greet, "v1.2.0", library("greet", at("words", words, "v0.2.0")))
	h.Tag(greet, "release-3", library("greet"))
	for _, v := range []string{"v0.1.0", "v0.2.0", "v0.2.5", "v0.3.0"} {
		h.Tag(words, v, library("words"))
	}
	for _, v := range []string{"v0.0.1", "v0.0.2"} {
		h.Tag(mono, v, map[string]string{
			"README.md":              "mono " + v + "\n",
			"lib/parse/nomi.toml":    packageText("parse"),
			"lib/parse/main.nomi":    "pub fn parse() -> Int\n  1\nend\n",
			"lib/print/nomi.toml":    packageText("print", `parse = { dir = "../parse" }`),
			"lib/print/main.nomi":    "pub fn print() -> Int\n  2\nend\n",
			"lib/print/data/a.txt":   "",
			"docs/guide.md":          "no package\n",
			"lib/parse-more/ab.txt":  "sorts between\n",
			"lib/parse/z/deep/c.txt": "deep\n",
		})
	}
	h.Tag("example.com/owner/early", "v1.0.0-rc.1", library("early"))
}

func (e *packagesExport) addCases() {
	adds := map[string][]string{
		"latest":           {greet},
		"version":          {greet + "@v1.0.0"},
		"named_latest":     {greet + "@latest"},
		"named":            {"hello=" + greet + "@v1.1.0"},
		"brings_another":   {greet + "@v1.2.0"},
		"subdirectory":     {mono + "/lib/parse"},
		"subdirectory_dir": {mono + "/lib/print@v0.0.1"},
		"short_version":    {greet + "@v1"},
		"short_commit":     {greet + "@0123abc"},
		"upper_commit":     {greet + "@0123456789ABCDEF0123456789ABCDEF01234567"},
		"no_version":       {greet + "@newest"},
		"no_such_tag":      {greet + "@v9.0.0"},
		"no_such_commit":   {greet + "@0123456789abcdef0123456789abcdef01234567"},
		"no_repository":    {"example.com/owner/nothing"},
		"not_a_repository": {"greet"},
		"scheme":           {"https://" + greet},
		"dots":             {"example.com/owner/../greet"},
		"no_release":       {"example.com/owner/early"},
		"prerelease":       {"example.com/owner/early@v1.0.0-rc.1"},
		"no_package":       {mono + "/docs"},
		"no_directory":     {mono + "/lib/none"},
		"no_root_package":  {mono},
		"short_path":       {"codeberg.org/owner"},
		"offline":          {"--offline", greet},
		"offline_version":  {greet + "@v1.0.0", "--offline"},
		"bad_name":         {"Hello=" + greet},
		"std_name":         {"std=" + greet},
	}
	for _, name := range slices.Sorted(maps.Keys(adds)) {
		c := e.open("add/"+name, project())
		c.publish()
		c.run(append([]string{"add"}, adds[name]...)...)
	}

	c := e.open("add/again", project())
	c.publish()
	c.run("add", greet+"@v1.0.0")
	c.run("add", greet)
	c.run("add", greet+"@v1.1.0")
	c.run("add", "other="+greet)
	c.run("add", greet+"@latest")
	c.run("add", greet+"@v1.0.0")
	c.run("add", "--offline", greet)

	c = e.open("add/one_repository", project())
	c.publish()
	c.run("add", mono+"/lib/parse@v0.0.1")
	c.run("add", mono+"/lib/print")
	c.run("add", mono+"/lib/print@v0.0.2")
	c.run("remove", "parse")

	c = e.open("add/at_a_lock", project(at("greet", greet, "v1.2.0")))
	c.publish()
	c.run("fetch")
	c.run("add", words)
	c.run("add", words+"@v0.1.0")

	c = e.open("add/a_commit", project())
	c.publish()
	commit := c.host().Commit(greet, library("greet"))
	c.run("add", greet+"@"+commit)
	c.run("add", greet)
	c.run("update")
	c.run("update", "greet")
	c.run("outdated")
	c.run("add", greet+"@v1.0.0")

	c = e.open("add/keeps_effects", map[string]string{
		"nomi.toml": "[package]\nname = \"app\"\n\n[dependencies]\ngreet = { repo = \"" + greet + "\", version = \"v1.0.0\", effects = [\"std::io\"], effects_in_tests = [] }\n",
		"main.nomi": exportApp,
	})
	c.publish()
	c.run("add", greet+"@v1.1.0")

	c = e.open("add/a_newer_nomi", project())
	files := library("new")
	files["nomi.toml"] = "[package]\nname = \"new\"\nnomi = \"v99.0.0\"\n"
	c.host().Tag("example.com/owner/new", "v1.0.0", files)
	c.run("add", "example.com/owner/new")

	c = e.open("add/a_broken_manifest", project())
	files = library("bad")
	files["nomi.toml"] = "[package]\nname = \"bad\"\n[dependencies]\nx = { repo = 3 }\n"
	c.host().Tag("example.com/owner/bad", "v1.0.0", files)
	c.run("add", "example.com/owner/bad")

	// The fetch after the edit fails, and the manifest is as it was.
	c = e.open("add/undone", project(at("words", words, "v0.1.0")))
	c.publish()
	c.run("add", greet+"@v1.2.0")

	c = e.open("add/imported", project())
	c.publish()
	c.write(map[string]string{"main.nomi": "import greet\n\npub fn one() -> String\n  greet.hello()\nend\n"})
	c.run("add", greet+"@v1.0.0")
	c.run("remove", "greet")
	c.write(map[string]string{
		"more/deep.nomi":         "import\n  std::io\n  greet\nend\n",
		".hidden/x.nomi":         "import greet\n",
		"node_modules/x.nomi":    "import greet\n",
		"other/nomi.toml":        packageText("other"),
		"other/x.nomi":           "import greet\n",
		"broken.nomi":            "fn (\nimport greet::main\n",
		"zeta.nomi":              "import greeting\n",
		"more/not_nomi.txt":      "import greet\n",
		"more/greet/inside.nomi": "fn main()\n  1\nend\n",
	})
	c.run("remove", greet)
	c.write(map[string]string{"main.nomi": exportApp, "more/deep.nomi": "-", "broken.nomi": "-"})
	c.run("remove", greet)
}

// layoutCases edits manifests that are written in many ways.
func (e *packagesExport) layoutCases() {
	g1 := `{ repo = "` + greet + `", version = "v1.0.0" }`
	w1 := `{ repo = "` + words + `", version = "v0.1.0" }`
	head := "[package]\nname = \"app\"\n"
	table := head + "\n[dependencies]\n"
	effects := "[effects.self]\neffects = []\n"
	layouts := map[string]string{
		"no_table":           head,
		"no_last_line_end":   strings.TrimSuffix(head, "\n"),
		"table_after":        head + "\n[effects.self]\nentries_required = true\neffects = []\n",
		"table_right_after":  head + effects,
		"comment_after":      head + "# about what follows\n" + effects,
		"empty_table":        table,
		"empty_with_comment": table + "# none yet\n\n" + effects,
		"table_first":        "[dependencies]\ngreet = " + g1 + "\n\n" + head,
		"two":                table + "greet = " + g1 + "\nwords = " + w1 + "\n",
		"two_no_line_end":    table + "greet = " + g1 + "\nwords = " + w1,
		"comments": "# the app\n" + head + "\n# what it needs\n[dependencies] # all of it\n# says hello\n# in one word\ngreet = " + g1 +
			" # pinned\n\n# on its own\n\n# the words\nwords = " + w1 + "\n# the last\n",
		"spaced":        table + "\ngreet = " + g1 + "\n\n\nwords = " + w1 + "\n\n\n" + effects,
		"aligned":       table + "  greet   =   " + g1 + "   \n\twords\t=\t" + w1 + "\t# tabs\n",
		"carriage":      strings.ReplaceAll(table+"# hello\ngreet = "+g1+" # end\n\nwords = "+w1+"\n", "\n", "\r\n"),
		"carriage_none": strings.ReplaceAll(head, "\n", "\r\n"),
		"many_lines": table + "greet = { repo = \"" + greet + "\", version = \"v1.0.0\", effects = [\n  \"std::io\", # ]\n  \"std::fs\",\n] } # done\n" +
			"words = " + w1 + "\n",
		"quoted_keys":   table + "\"greet\" = " + g1 + "\n'words' = " + w1 + "\n",
		"literal":       table + "greet = { repo = '" + greet + "', version = 'v1.0.0' } # it's # so\nwords = " + w1 + "\n",
		"dotted":        table + "greet.repo = \"" + greet + "\"\ngreet.version = \"v1.0.0\"\nwords = " + w1 + "\n",
		"own_table":     head + "\n[dependencies.greet]\nrepo = \"" + greet + "\"\nversion = \"v1.0.0\"\n",
		"mixed_tables":  table + "words = " + w1 + "\n\n[dependencies.greet]\nrepo = \"" + greet + "\"\nversion = \"v1.0.0\"\n",
		"spaced_header": head + "\n[ dependencies ]\ngreet = " + g1 + "\nwords = " + w1 + "\n\n# the effects\n[effects.dependencies]\neffects = []\n",
		"order_changed": table + "words = { version = \"v0.1.0\", repo = \"" + words + "\" }\ngreet = { version = \"v1.0.0\",repo=\"" + greet + "\" }\n",
		"no_package":    "[dependencies]\ngreet = " + g1 + "\nwords = " + w1 + "\n",
		"empty":         "",
		"only_comment":  "# nothing here",
		"not_toml":      head + "[dependencies\n",
		"text_value":    head + "dependencies = \"x\"\n",
		"unknown_key":   table + "greet = { repo = \"" + greet + "\", version = \"v1.0.0\", branch = \"x\" }\n",
		"blank_inside":  table + "greet = " + g1 + "\n   \n\t\nwords = " + w1 + "\n   \n",
		"comment_ends":  table + "greet = " + g1 + "\n# a\n\n# b\nwords = " + w1 + "\n\n# c\n\n# d\n" + effects,
	}
	for _, name := range slices.Sorted(maps.Keys(layouts)) {
		c := e.open("layout/"+name, map[string]string{"nomi.toml": layouts[name], "main.nomi": exportApp})
		c.publish()
		// Each has a later release in its line that needs nothing.
		c.host().Tag(greet, "v1.3.0", library("greet"))
		c.host().Tag(words, "v0.1.4", library("words"))
		c.run("add", mono+"/lib/parse")
		c.run("update")
		c.run("add", "print="+mono+"/lib/print@v0.0.1")
		c.run("remove", "greet")
		c.run("add", greet+"@v1.0.0")
		c.run("remove", "words")
		c.run("remove", "parse")
		c.run("remove", "print")
		c.run("remove", "greet")
	}
}

func (e *packagesExport) fetchCases() {
	c := e.open("fetch/nothing", project())
	c.run("fetch")
	c.run("outdated")
	c.run("update")

	c = e.open("fetch/plain", project(at("greet", greet, "v1.0.0")))
	c.publish()
	c.run("fetch", "--offline")
	c.run("outdated")
	c.run("fetch")
	c.run("fetch")
	c.run("fetch", "--offline")
	c.runIn(".", "fetch", "work")
	c.runIn("work/deep/er", "fetch")
	c.runIn(".", "fetch", "work/main.nomi")
	c.runIn(".", "fetch", "$CASE/work")

	// A dependency needs another, whose version follows what asks for it.
	c = e.open("fetch/raised", project(at("greet", greet, "v1.2.0"), at("words", words, "v0.2.5")))
	c.publish()
	c.run("fetch")
	c.write(project(at("greet", greet, "v1.2.0")))
	c.run("fetch")
	c.run("fetch", "--update")
	c.write(project(at("greet", greet, "v1.1.0")))
	c.run("fetch", "--update")
	c.write(project())
	c.run("fetch")

	c = e.open("fetch/held", project(at("greet", greet, "v1.1.0")))
	c.publish()
	c.run("fetch")
	c.write(project(at("greet", greet, "v1.0.0")))
	c.run("fetch")
	c.run("fetch", "--update")
	c.write(project(at("greet", greet, "v2.0.0")))
	c.run("fetch")

	c = e.open("fetch/two_lines", project(at("greet", greet, "v1.2.0"), at("words", words, "v0.3.0")))
	c.publish()
	c.run("fetch")

	c = e.open("fetch/one_repository_twice", project(at("greet", greet, "v1.0.0"), at("again", greet, "v1.1.0")))
	c.publish()
	c.run("fetch")

	c = e.open("fetch/other_files", project(at("greet", greet, "v1.0.0")))
	c.publish()
	c.run("fetch")
	c.host().Retag(greet, "v1.0.0", library("greet", "# changed"))
	c.run("fetch")
	c.write(map[string]string{"cache/example.com": "-"})
	c.run("fetch")

	c = e.open("fetch/moved_tag", project(at("greet", greet, "v1.0.0")))
	c.publish()
	c.run("fetch")
	c.host().Tag(greet, "v1.0.0", library("greet", "# changed"))
	c.write(map[string]string{"cache/example.com": "-"})
	c.run("fetch")

	c = e.open("fetch/bad_lock", project(at("greet", greet, "v1.0.0")))
	c.publish()
	c.run("fetch")
	lock := c.Steps[0].Work["nomi.lock"]
	for _, text := range []string{
		strings.Replace(lock, "sha256:", "sha256:0", 1),
		strings.Replace(lock, "sha256:", "sha256:ffff", 1),
		"nonsense\n", "", "# only a comment\n", lock + "\n\n", strings.ReplaceAll(lock, "\n", "\r\n"),
		strings.Replace(lock, "v1.0.0", "v1.1.0", 1),
	} {
		c.write(map[string]string{"nomi.lock": text})
		c.run("fetch")
	}

	c = e.open("fetch/damaged", project(at("parse", mono+"/lib/parse", "v0.0.1")))
	c.publish()
	c.run("fetch")
	const parsed = "/lib/parse/main.nomi"
	tree, sums := "", ""
	for name := range c.Steps[0].Cache {
		if strings.HasSuffix(name, parsed) {
			tree = "cache/" + strings.TrimSuffix(name, parsed)
		}
		if strings.HasSuffix(name, "+files") {
			sums = "cache/" + name
		}
	}
	if tree == "" || sums == "" {
		c.t.Fatalf("the cache holds no %s or no +files: %v", parsed, c.Steps[0].Cache)
	}
	for _, damage := range []map[string]string{
		{tree + parsed: "-"},
		{tree + "/README.md": "-"},
		{tree + parsed: "changed\n"},
		{tree + "/lib/parse/more.txt": "more\n"},
		{tree: "-"},
		{sums: "-"},
		{sums: ""},
		{sums: "nonsense\n"},
	} {
		c.write(damage)
		c.run("fetch", "--offline")
		c.run("fetch")
	}

	linked := "example.com/owner/linked"
	c = e.open("fetch/links", project(at("linked", linked, "v1.0.0")))
	files := library("linked")
	files["sub/nomi.toml"], files["sub/main.nomi"] = packageText("sub"), "pub fn one() -> Int\n  1\nend\n"
	c.host().TagWithLinks(linked, "v1.0.0", files, map[string]string{"docs/link": "../main.nomi"})
	c.run("fetch")
	c.write(project(at("sub", linked+"/sub", "v1.0.0")))
	c.run("fetch")

	c = e.open("fetch/dir_outside", project(at("out", "example.com/owner/out", "v1.0.0")))
	c.host().Tag("example.com/owner/out", "v1.0.0", library("out", `x = { dir = "../../x" }`))
	c.run("fetch")

	c = e.open("fetch/answers", project(at("greet", greet, "v1.0.0")))
	c.publish()
	tags := "/owner/greet.git/info/refs?service=git-upload-pack"
	answer := func(code int, body string) packagesAnswer {
		status := fmt.Sprintf("%d %s", code, http.StatusText(code))
		return packagesAnswer{Code: code, Status: status, Body: hex.EncodeToString([]byte(body))}
	}
	for _, code := range []int{401, 403, 404, 410, 418, 500, 503} {
		c.instead[tags] = answer(code, "no")
		c.run("fetch")
	}
	for _, body := range []string{"", "0000", "zzzz", "00", "0005", "0009x y\n", "0006ab", "0003", "0004", "ffff", "+004", "0008\x00a b"} {
		c.instead[tags] = answer(200, body)
		c.run("fetch")
	}
	delete(c.instead, tags)
	archive := "/owner/greet/archive/refs/tags/v1.0.0.tar.gz"
	for _, code := range []int{404, 500} {
		c.instead[archive] = answer(code, "no")
		c.run("fetch")
	}
	for i, body := range e.archives() {
		c := e.open(fmt.Sprintf("archive/%02d", i), project(at("greet", greet, "v1.0.0")))
		c.publish()
		c.instead[archive] = answer(200, body)
		c.run("fetch")
	}
}

func (e *packagesExport) updateCases() {
	c := e.open("update/in_line", project(at("greet", greet, "v1.0.0"), at("words", words, "v0.1.0"), at("parse", mono+"/lib/parse", "v0.0.1")))
	c.publish()
	c.run("outdated")
	c.run("fetch")
	c.run("outdated")
	c.runIn(".", "outdated", "work")
	c.run("update", "greet")
	c.run("update", words)
	c.run("update")
	c.run("update", "nothing")
	c.run("outdated")
	c.run("update", "parse")

	c = e.open("update/only_a_dependency", project(at("greet", greet, "v1.2.0")))
	c.publish()
	c.run("fetch")
	c.run("outdated")
	c.run("update", "greet")
	c.run("update")
	c.run("update")
	c.run("fetch", "--update")

	c = e.open("update/one_repository", project(at("parse", mono+"/lib/parse", "v0.0.1"), at("print", mono+"/lib/print", "v0.0.1")))
	c.publish()
	c.run("update")
	c.run("add", mono+"/lib/parse@v0.0.2")
	c.run("outdated")

	c = e.open("update/adds_and_removes", project(at("greet", greet, "v1.1.0")))
	c.publish()
	c.run("fetch")
	c.run("update")
	c.host().Tag(greet, "v1.3.0", library("greet"))
	c.run("update")

	c = e.open("update/no_tags", project(at("gone", "example.com/owner/gone", "v1.0.0")))
	c.publish()
	c.run("update")
	c.run("outdated")

	c = e.open("update/a_directory", project(`near = { dir = "near" }`))
	c.write(map[string]string{"near/nomi.toml": packageText("near"), "near/main.nomi": exportApp})
	c.run("update", "near")
	c.run("update")
	c.run("outdated")

	c = e.open("update/a_prerelease", project(at("greet", greet, "v2.1.0-beta.1")))
	c.publish()
	c.run("update")
	c.run("outdated")
}

func (e *packagesExport) workspaceCases() {
	members := func(shop, billing []string) map[string]string {
		return map[string]string{
			"nomi-workspace.toml":    "members = [\"shop\", \"apps/billing\"]\n",
			"shop/nomi.toml":         packageText("shop", shop...),
			"shop/main.nomi":         exportApp,
			"apps/billing/nomi.toml": packageText("billing", billing...),
			"apps/billing/main.nomi": exportApp,
		}
	}
	c := e.open("workspace/members", members([]string{at("greet", greet, "v1.0.0")}, nil))
	c.publish()
	c.run("fetch")
	c.runIn("work/apps/billing", "add", greet)
	c.runIn("work/apps/billing", "add", greet+"@v1.1.0")
	c.runIn("work/apps/billing", "add", words+"@v0.2.0")
	c.run("add", greet)
	c.run("remove", "greet")
	c.run("update", "greet")
	c.run("outdated")
	c.run("update")
	c.runIn("work/shop", "update", "greet")
	c.runIn("work/shop", "remove", "greet")
	c.runIn("work/apps/billing", "remove", "greet")
	c.runIn("work/apps/billing", "fetch", "--update")

	c = e.open("workspace/two_lines", members([]string{at("greet", greet, "v1.0.0")}, []string{at("hello", greet, "v2.0.0")}))
	c.publish()
	c.run("fetch")
	c.runIn("work/shop", "add", greet+"@v2.0.0")

	files := members([]string{at("greet", greet, "v1.0.0")}, []string{`greet = { dir = "../../near", repo = "` + greet + `", version = "v1.0.0" }`})
	files["near/nomi.toml"], files["near/main.nomi"] = packageText("greet"), exportApp
	c = e.open("workspace/two_places", files)
	c.publish()
	c.run("fetch")

	files = members(nil, nil)
	files["shop/nomi.lock"] = "# x\n"
	c = e.open("workspace/a_members_lock", files)
	c.run("fetch")
	c.runIn("work/shop", "fetch")

	c = e.open("workspace/no_member", map[string]string{"nomi-workspace.toml": "members = [\"shop\"]\n"})
	c.run("fetch")
	c.run("add", greet)

	c = e.open("workspace/each_other", members([]string{`billing = { dir = "../apps/billing" }`, at("greet", greet, "v1.0.0")}, []string{at("greet", greet, "v1.1.0")}))
	c.publish()
	c.run("fetch")
	c.runIn("work/shop", "outdated")
	c.runIn("work/shop", "update")
}

func (e *packagesExport) directoryCases() {
	files := project()
	for _, name := range []string{"near", "../beside", "near/inner"} {
		files[name+"/nomi.toml"], files[name+"/main.nomi"] = packageText(filepath.Base(name)), exportApp
	}
	files["far/nomi.toml"], files["far/main.nomi"] = packageText("far", `inner = { dir = "../near/inner" }`, at("greet", greet, "v1.0.0")), exportApp
	files["empty/a.txt"] = ""
	c := e.open("directory/add", files)
	c.publish()
	for _, arg := range []string{
		"./near", "../beside", "in=./near/inner/", "./far", "$CASE/work/near", "./empty", "./none", ".", "..", "./main.nomi", "near",
	} {
		c.run("add", arg)
	}
	c.runIn("work/far", "add", "../near")
	c.runIn("work/far", "add", "..")
	c.runIn("work/empty", "add", "../near@v1.0.0")
	c.run("remove", "far")
	c.run("remove", "beside")

	files = project(at("greet", greet, "v1.0.0"))
	files["greet/nomi.toml"], files["greet/main.nomi"] = packageText("greet"), exportApp
	c = e.open("directory/in_place", files)
	c.publish()
	c.run("fetch")
	c.run("add", "./greet")
	c.run("add", greet+"@v1.1.0")
	c.run("update", "greet")
	c.run("outdated")
	c.run("remove", "greet")
}

func (e *packagesExport) wordCases() {
	c := e.open("words", project(at("greet", greet, "v1.0.0")))
	c.publish()
	for _, args := range [][]string{
		{"add"}, {"add", "a", "b"}, {"add", "--what", "a"}, {"add", "-x"}, {"add", ""}, {"add", "a="},
		{"fetch", "a", "b"}, {"fetch", "--what"}, {"fetch", "a", "--what"}, {"fetch", "none"}, {"fetch", "--update", "--update", "."},
		{"remove"}, {"remove", "a", "b"}, {"remove", "--what"}, {"remove", "a"}, {"remove", "--offline", "greet"},
		{"update", "a", "b"}, {"update", "--what"}, {"update", "a"}, {"update", "--offline"},
		{"outdated", "a", "b"}, {"outdated", "--what"}, {"outdated", "--offline"}, {"outdated", "none"},
		{"add", "--help"}, {"fetch", "--help"}, {"remove", "--help"}, {"update", "--help"}, {"outdated", "--help"},
		{"add", "-h"}, {"fetch", "x", "y", "--help"},
	} {
		c.run(args...)
	}
	c = e.open("no_project", map[string]string{"a.txt": ""})
	for _, args := range [][]string{{"add", greet}, {"fetch"}, {"remove", "a"}, {"update"}, {"update", "a"}, {"outdated"}, {"fetch", "a.txt"}} {
		c.run(args...)
	}
}

// gitHost makes the repositories that git reads, and the `git` that reads
// them: public.example.org and refuses.example.org over HTTPS, and
// private.example.org over SSH alone. The real git gets an address that a
// config turns into a path on the disk, and no protocol but that is allowed,
// so nothing leaves the machine.
func (e *packagesExport) gitHost() {
	git, err := exec.LookPath("git")
	if err != nil {
		e.t.Fatal("no git to read repositories with")
	}
	repos := filepath.Join(e.git, "repos")
	config := "[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n[core]\n\tsshCommand = ssh -i key\n"
	for _, from := range []string{"https://public.example.org/", "https://refuses.example.org/", "ssh://git@private.example.org/"} {
		config += "[url \"file://" + repos + "/\"]\n\tinsteadOf = " + from + "\n"
	}
	writeExport(e.t, filepath.Join(e.git, "config"), config, 0o644)
	writeExport(e.t, filepath.Join(e.git, "bin", "git"), `#!/bin/sh
echo "$GIT_TERMINAL_PROMPT $LC_ALL [$GIT_SSH_COMMAND] $*" >> '`+e.git+`/git.log'
case "$*" in
*https://private.example.org/*)
  echo "fatal: could not read Username for 'https://private.example.org': terminal prompts disabled" >&2
  exit 128;;
*https://locked.example.org/*|*ssh://git@locked.example.org/*)
  echo "fatal: Authentication failed for 'https://locked.example.org/'" >&2
  exit 128;;
*https://silent.example.org/*) exit 3;;
*fetch*https://refuses.example.org/*0123456789abcdef*)
  echo "fatal: remote error: upload-pack: not our ref 0123456789abcdef" >&2
  exit 128;;
esac
export GIT_CONFIG_GLOBAL='`+e.git+`/config' GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file
exec '`+git+`' "$@"
`, 0o755)
	dir := filepath.Join(repos, "team", "tools")
	for _, v := range []string{"v0.1.0", "v0.1.1"} {
		writeExport(e.t, filepath.Join(dir, "nomi.toml"), packageText("tools"), 0o644)
		writeExport(e.t, filepath.Join(dir, "main.nomi"), "# "+v+"\npub fn two() -> Int\n  2\nend\n", 0o644)
		writeExport(e.t, filepath.Join(dir, "sub", "nomi.toml"), packageText("sub"), 0o644)
		writeExport(e.t, filepath.Join(dir, "sub", "main.nomi"), "pub fn three() -> Int\n  3\nend\n", 0o644)
		if v == "v0.1.0" {
			e.runGit("init", "-q")
		}
		e.runGit("add", "nomi.toml", "main.nomi", "sub")
		e.runGit("commit", "-q", "-m", v)
		if v == "v0.1.0" {
			e.runGit("tag", v)
		} else {
			e.runGit("tag", "-a", "-m", v, v)
		}
	}
	e.runGit("tag", "nightly")
}

// runGit runs git in the repository that gitHost makes.
func (e *packagesExport) runGit(args ...string) string {
	cmd := exec.Command(filepath.Join(e.git, "bin", "git"), args...)
	cmd.Dir = filepath.Join(e.git, "repos", "team", "tools")
	out, err := cmd.CombinedOutput()
	if err != nil {
		e.t.Fatalf("git %s: %v\n%s", strings.Join(args, " "), err, out)
	}
	return strings.TrimSpace(string(out))
}

func (e *packagesExport) gitCases() {
	open := func(name string) *packagesCase {
		c := e.open("git/"+name, project())
		c.Git = true
		path := []string{filepath.Join(e.git, "bin"), "/usr/bin", "/bin"}
		c.cli.setEnv("PATH", strings.Join(path, string(os.PathListSeparator)))
		return c
	}
	const nowhere = "0123456789abcdef0123456789abcdef01234567"
	tools := "public.example.org/team/tools"
	c := open("public")
	c.run("add", tools+"@v0.1.0")
	c.run("outdated")
	c.run("add", tools+"/sub")
	c.run("update")
	c.write(map[string]string{"cache/public.example.org": "-"})
	c.run("fetch")
	c.run("add", tools+"@"+e.runGit("rev-parse", "HEAD"))
	c.run("add", tools+"@"+nowhere)
	c.run("add", "public.example.org/team/none")
	c.run("add", tools+"@v3.0.0")

	c = open("private")
	c.run("add", "private.example.org/team/tools")
	c.run("add", "private.example.org/team/tools/sub")
	c.run("add", "private.example.org/team/none")
	c.write(map[string]string{"cache/private.example.org": "-"})
	c.run("fetch")

	open("locked").run("add", "locked.example.org/team/tools")
	open("silent").run("add", "silent.example.org/team/tools")
	open("refuses").run("add", "refuses.example.org/team/tools@"+nowhere)
	e.open("git/none", project()).run("add", tools)
}

func (e *packagesExport) releaseCases() {
	open := func(name string) *packagesCase {
		c := e.open("release/"+name, project())
		c.Release, c.cli.bin = releaseTestVersion, releaseNomi(e.t)
		return c
	}
	repo := pkgcache.CompilerRepo
	csv := repo + "/lib/csv"
	publish := func(c *packagesCase, versions ...string) {
		for _, v := range versions {
			c.host().Tag(repo, v, map[string]string{
				"lib/csv/nomi.toml": packageText("csv"), "lib/csv/main.nomi": "pub fn four() -> Int\n  4\nend\n",
			})
		}
	}
	c := open("tagged")
	publish(c, "v0.0.1", releaseTestVersion, "v0.1.0")
	c.run("add", csv)
	c.run("add", csv+"@latest")
	c.run("add", csv+"@v0.0.1")
	c.run("outdated")
	c.run("update")
	c.write(project(at("csv", csv, "v0.0.1")))
	c.run("fetch")
	c.run("update")

	c = open("not_tagged")
	publish(c, "v0.0.1")
	c.run("add", csv)
	c.write(project(at("csv", csv, "v0.0.1")))
	c.run("fetch")
	c.run("update")

	c = e.open("release/from_source", project())
	c.host().Tag(repo, "nothing", library("x"))
	c.run("add", csv)
	publish(c, "v0.0.1", "v0.0.2")
	c.run("add", csv)
}
