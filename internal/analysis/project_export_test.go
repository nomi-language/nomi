package analysis_test

import (
	"encoding/json"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/pkgcache"
	"github.com/nomi-language/nomi/internal/pkgfetch"
	"github.com/nomi-language/nomi/internal/pkgfetch/pkgfetchtest"
)

// TestProjectExport writes what the loader answers for each package and
// workspace tracked in the repository, and for projects it makes, to the empty
// directory NOMI_PROJECT_EXPORT names, an absolute path, for the Rust
// compiler's loader to answer the same
// (rust/nomi-project/tests/projects.rs). Without the variable it is skipped.
//
// The made projects are under made/, the package cache that some of them need
// is cache/, and projects.json holds the answers. A project is loaded twice:
// strict, as a command loads it, which holds each fetched package to
// nomi.lock, and not, as the language server does.
func TestProjectExport(t *testing.T) {
	out := os.Getenv("NOMI_PROJECT_EXPORT")
	if out == "" {
		t.Skip("writes the loader's answers for the Rust compiler; set NOMI_PROJECT_EXPORT to an empty directory")
	}
	repo, err := filepath.Abs("../..")
	if err != nil {
		t.Fatal(err)
	}
	cache := filepath.Join(out, "cache")
	t.Setenv(pkgcache.CacheEnv, cache)
	t.Setenv(pkgcache.MainPackageEnv, "")
	t.Cleanup(func() { pkgcache.SetFetcher(nil) })
	tracked, err := exec.Command("git", "-C", repo, "ls-files", "--", "*"+pkgcache.ManifestName, "*"+pkgcache.WorkspaceName).Output()
	if err != nil {
		t.Fatal(err)
	}
	var roots []string
	for _, file := range strings.Fields(string(tracked)) {
		if name := filepath.Base(file); name == pkgcache.ManifestName || name == pkgcache.WorkspaceName {
			roots = append(roots, filepath.Join(repo, filepath.Dir(file)))
		}
	}
	if len(roots) < 40 {
		t.Fatalf("the repository tracks %d manifests, and has at least 40", len(roots))
	}
	made := madeProjects(t, cache)
	for _, name := range slices.Sorted(maps.Keys(made)) {
		for file, text := range made[name] {
			path := filepath.Join(out, "made", name, filepath.FromSlash(file))
			if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
				t.Fatal(err)
			}
		}
		// A project's root is app/ in what holds more than one package.
		root := filepath.Join(out, "made", name)
		if _, err := os.Stat(filepath.Join(root, "app")); err == nil {
			root = filepath.Join(root, "app")
		}
		roots = append(roots, root)
	}
	std, err := analysis.StdlibPath()
	if err != nil {
		t.Fatal(err)
	}
	type answers struct {
		Std      string           `json:"std"`
		Cache    string           `json:"cache"`
		Projects []map[string]any `json:"projects"`
	}
	all := answers{Std: std, Cache: cache}
	for _, strict := range []bool{false, true} {
		pkgcache.SetFetcher(nil)
		if strict {
			pkgcache.SetFetcher(func(root string) error {
				_, err := pkgfetch.Fetch(root, pkgfetch.Options{Offline: true})
				return err
			})
		}
		for _, root := range roots {
			p := loadedProject(t, root)
			p["strict"] = strict
			all.Projects = append(all.Projects, p)
		}
		// A dependency's tool runs in the project that has the dependency.
		for main, repo := range map[string]string{"same_name": "wantsutil", "raised": "kit"} {
			main := filepath.Join(out, "made", main)
			t.Setenv(pkgcache.MainPackageEnv, main)
			p := loadedProject(t, pkgcache.RepoDir(cache, "example.com/owner/"+repo, "v1.0.0"))
			t.Setenv(pkgcache.MainPackageEnv, "")
			p["strict"], p["main"] = strict, main
			all.Projects = append(all.Projects, p)
		}
	}
	data, err := json.MarshalIndent(all, "", " ")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(out, "projects.json"), data, 0o644); err != nil {
		t.Fatal(err)
	}
	t.Logf("%d projects, %d of them made", len(roots), len(made))
}

// loadedProject is what the loader answers for the package at root, or its
// error.
func loadedProject(t *testing.T, root string) map[string]any {
	out := map[string]any{"root": root, "error": ""}
	p, err := analysis.DiscoverProjectWithManifest(nil, root, nil, nil)
	if err != nil {
		out["error"] = err.Error()
		if strings.Contains(err.Error(), "--offline forbids") {
			// The Rust compiler never fetches, and says what an import of a
			// package that is not there says.
			pkgcache.SetFetcher(nil)
			out["error"] = pkgcache.MissingHint(root)
			pkgcache.SetFetcher(func(root string) error {
				_, err := pkgfetch.Fetch(root, pkgfetch.Options{Offline: true})
				return err
			})
		}
		return out
	}
	self := ""
	if p.Manifest != nil {
		self = p.Manifest.Name
		out["manifest"] = manifestFields(p.Manifest, root)
	}
	ws, err := pkgcache.WorkspaceOf(root)
	if err != nil {
		t.Fatalf("%s: %v", root, err)
	}
	if ws != nil {
		out["workspace"] = map[string]any{"root": ws.Root, "members": ws.Members}
	}
	g, err := pkgcache.Load(root)
	if err != nil {
		t.Fatalf("%s: %v", root, err)
	}
	missing := []string{}
	packages := []map[string]any{{"key": "", "root": root, "names": p.PackageIndex.Names[""]}}
	if g != nil {
		for _, m := range g.Missing {
			missing = append(missing, m.String())
		}
		for _, d := range g.Deps {
			// An entry can name the project's own directory.
			if d.Dir == "" || d.Dir == root {
				continue
			}
			packages = append(packages, map[string]any{
				"key": d.Name, "root": d.Dir, "names": p.PackageIndex.Names[d.Name], "usable": d.Nomi,
				"local": d.Local, "direct": d.Direct, "via": d.Via, "id": d.ID.String(), "version": d.Version,
			})
		}
	}
	out["missing"], out["packages"] = missing, packages
	var files []map[string]any
	for _, pkg := range packages {
		key := pkg["key"].(string)
		if key != "" && !p.PackageIndex.HasPackage(key) {
			continue
		}
		packageRoot := pkg["root"].(string)
		for _, file := range packageFiles(t, packageRoot) {
			src, err := os.ReadFile(file)
			if err != nil {
				t.Fatal(err)
			}
			nodes, _ := parser.ParseWithRecovery(lexer.Lex(string(src)))
			imports := []map[string]any{}
			for _, path := range analysis.ImportsOfForTest(nodes) {
				if len(path) == 0 || path[0] == "std" {
					continue
				}
				to := p.PackageIndex.TargetForTest(key, self, root, path)
				i := map[string]any{"path": strings.Join(path, "/"), "package": to.Package, "key": to.Key, "named": to.Named, "file": ""}
				if name := filepath.Join(append([]string{to.Root}, to.Path...)...) + ".nomi"; len(to.Path) > 0 {
					if info, err := os.Stat(name); err == nil && !info.IsDir() {
						i["file"] = name
					}
				}
				if d := analysis.DiskDirectory(to.Root, to.Path); d != nil {
					i["directory"] = map[string]any{"files": orNone(d.Files), "directories": orNone(d.Dirs), "package": d.Package}
				}
				imports = append(imports, i)
			}
			files = append(files, map[string]any{"path": file, "root": analysis.ProjectRoot(file, ""), "package": key, "imports": imports})
		}
	}
	out["files"] = files
	return out
}

func orNone(names []string) []string { return append([]string{}, names...) }

// packageFiles is the .nomi files of the package at root, none of a package
// below it.
func packageFiles(t *testing.T, root string) []string {
	var out []string
	err := filepath.WalkDir(root, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() && p != root {
			if _, err := os.Stat(filepath.Join(p, pkgcache.ManifestName)); err == nil || strings.HasPrefix(d.Name(), ".") {
				return filepath.SkipDir
			}
		}
		if !d.IsDir() && strings.HasSuffix(p, ".nomi") {
			out = append(out, p)
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return out
}

// manifestFields is m as the Rust loader names what it holds. A list that is
// not there is null, which is not the same as an empty one.
func manifestFields(m *analysis.Manifest, root string) map[string]any {
	entries := []map[string]any{}
	for _, r := range m.Dependencies {
		entries = append(entries, map[string]any{
			"name": r.Name, "repo": r.Repo, "subdir": r.Subdir, "version": r.Version, "dir": r.Dir,
			"effects": r.Effects, "effects_in_tests": r.EffectsInTests,
		})
	}
	out := map[string]any{
		"name": m.Name, "entry_points": orNone(m.EntryPoints), "entries": orNone(m.Entries(root)), "dependencies": entries,
		"locales": m.Locales, "carried": m.CarriedLocales(), "partial_locales": orNone(m.PartialLocales),
		"source_locale": m.SourceLocale, "catalogs": m.Catalogs, "web_embedded": m.WebEmbedded,
		"custom_currencies": orNone(m.CustomCurrencies),
	}
	if m.Effects == nil {
		return out
	}
	keyed := func(of map[string][]string) []map[string]any {
		out := []map[string]any{}
		for _, key := range slices.Sorted(maps.Keys(of)) {
			out = append(out, map[string]any{"key": key, "effects": orNone(of[key])})
		}
		return out
	}
	lists := map[string]any{}
	if s := m.Effects.Self; s != nil {
		lists["self"] = map[string]any{"required": s.EntriesRequired, "effects": orNone(s.Effects), "in_tests": orNone(s.EffectsInTests), "modules": keyed(s.Modules)}
	}
	if d := m.Effects.Dependencies; d != nil {
		lists["dependencies"] = map[string]any{"required": d.EntriesRequired, "effects": d.Effects, "in_tests": orNone(d.EffectsInTests), "entries": keyed(d.Entries), "entries_in_tests": keyed(d.EntriesInTests)}
	}
	out["effects"] = lists
	return out
}

// madeProjects is the projects the export makes, each its files by path, and
// puts the repositories they need in cache.
func madeProjects(t *testing.T, cache string) map[string]map[string]string {
	const host = "example.com/owner/"
	out := map[string]map[string]string{}
	pkg := func(name, rest string) string { return fmt.Sprintf("[package]\nname = %q\n%s", name, rest) }
	needs := func(entries string) string { return "\n[dependencies]\n" + entries }

	// Each repository at a tag, and its line in a nomi.lock.
	lines := map[string]string{}
	publish := func(repo, version string, files map[string]string, subdirs ...string) {
		commit := pkgfetchtest.CacheRepo(t, cache, host+repo, version, files)
		for _, subdir := range append([]string{""}, subdirs...) {
			written, key := ".", repo+" "+version
			if subdir != "" {
				written, key = subdir, repo+"/"+subdir+" "+version
			}
			lines[key] = strings.Join([]string{host + repo, written, version, commit, pkgfetchtest.Hash(files, subdir)}, " ") + "\n"
		}
	}
	at := func(repo, version string) string {
		return fmt.Sprintf("{ repo = %q, version = %q }", host+repo, version)
	}
	kit := func(extra string) map[string]string {
		return map[string]string{"nomi.toml": pkg("kit", extra), "kit.nomi": "pub fn one() -> Int\n  1\nend\n", "sub/part.nomi": "import kit\nimport kit::sub::other\n", "sub/other.nomi": "import sub::part\n"}
	}
	publish("kit", "v1.0.0", kit(""))
	publish("kit", "v1.2.0", kit(""))
	publish("kit", "v2.0.0", kit(""))
	publish("Kit", "v1.0.0", kit(""))
	publish("early", "v0.1.0", map[string]string{"nomi.toml": pkg("early", "")})
	publish("early", "v0.2.0-rc.1", map[string]string{"nomi.toml": pkg("early", "")})
	publish("wants", "v1.0.0", map[string]string{"nomi.toml": pkg("wants", needs("kit = "+at("kit", "v1.2.0"))), "wants.nomi": "import kit\n"})
	publish("wants2", "v1.0.0", map[string]string{"nomi.toml": pkg("wants2", needs("kit = "+at("kit", "v2.0.0")))})
	publish("util", "v1.0.0", map[string]string{"nomi.toml": pkg("util", ""), "text.nomi": ""})
	publish("wantsutil", "v1.0.0", map[string]string{"nomi.toml": pkg("wantsutil", needs("util = "+at("util", "v1.0.0"))), "main.nomi": "import util::text\nimport wantsutil::main\n"})
	many := map[string]string{
		"a/nomi.toml": pkg("a", needs("b = { dir = \"../b\" }\nself = { dir = \".\" }\n")), "a/a.nomi": "import b\n",
		"b/nomi.toml": pkg("b", ""), "b/other.nomi": "",
		"far/nomi.toml":  pkg("far", needs("out = { dir = \"../../out\" }\n")),
		"odd/nomi.toml":  pkg("odd", needs("x = { dir = \"../o d\" }\n")),
		"bad/nomi.toml":  pkg("bad", "nmae = 1\n"),
		"none/x.nomi":    "",
		"lead/nomi.toml": pkg("lead", needs("bad = { dir = \"../bad\" }\n")),
	}
	publish("many", "v0.3.0", many, "a", "b", "far", "odd", "bad", "none", "lead")
	many2 := func(subdir string) string {
		return fmt.Sprintf("{ repo = %q, subdir = %q, version = \"v0.3.0\" }", host+"many", subdir)
	}
	locked := func(keys ...string) string {
		text := "# A lock.\n\n"
		for _, key := range keys {
			line, ok := lines[key]
			if !ok {
				t.Fatalf("no repository %s", key)
			}
			text += line
		}
		return text
	}

	project := func(name, entries, lock string, files ...string) {
		of := map[string]string{"nomi.toml": pkg("app", "entry_points = [\"main\"]\n"+needs(entries)), "main.nomi": "import app::main\nimport app\n"}
		if lock != "" {
			of["nomi.lock"] = lock
		}
		for i := 0; i < len(files); i += 2 {
			of[files[i]] = files[i+1]
		}
		out[name] = of
	}
	project("fetched", "kit = "+at("kit", "v1.0.0"), locked("kit v1.0.0"), "main.nomi", "import kit\nimport kit::sub::part\nimport kit::sub\nimport kit::none\nimport nothing\nimport std::io\n\nfn main()\n  import kit::sub::other\nend\n")
	project("capital", "kit = "+at("Kit", "v1.0.0"), locked("Kit v1.0.0"))
	project("raised", "kit = "+at("kit", "v1.0.0")+"\nwants = "+at("wants", "v1.0.0"), locked("kit v1.2.0", "wants v1.0.0"))
	project("raised_by_lock", "kit = "+at("kit", "v1.0.0"), locked("kit v1.2.0"))
	project("raised_past_lock", "kit = "+at("kit", "v1.2.0"), locked("kit v1.0.0"))
	project("no_lock", "kit = "+at("kit", "v1.0.0"), "")
	project("lines_clash", "wants = "+at("wants", "v1.0.0")+"\nwants2 = "+at("wants2", "v1.0.0"), "")
	project("early_clash", "early = "+at("early", "v0.1.0")+"\nmore = { repo = \""+host+"early\", subdir = \"x\", version = \"v0.2.0-rc.1\" }", "")
	project("lock_clash", "kit = "+at("kit", "v1.0.0"), locked("kit v2.0.0"))
	commit := strings.Repeat("0123456789", 4)
	project("commit_clash", "kit = { repo = \""+host+"kit\", commit = \""+commit+"\" }\nwants = "+at("wants", "v1.0.0"), "")
	project("commits_clash", "kit = { repo = \""+host+"kit\", commit = \""+commit+"\" }\nmore = { repo = \""+host+"kit\", subdir = \"x\", commit = \""+strings.Repeat("a", 40)+"\" }", "")
	project("commit_missing", "kit = { repo = \""+host+"kit\", commit = \""+commit+"\" }", host+"kit . commit "+commit+" sha256:"+strings.Repeat("0", 64)+" direct\n")
	project("lock_commit_clash", "kit = "+at("kit", "v1.0.0"), host+"kit . commit "+commit+" sha256:"+strings.Repeat("0", 64)+" direct\n")
	project("missing", "gone = "+at("gone", "v1.0.0"), host+"gone . v1.0.0 "+commit+" sha256:"+strings.Repeat("0", 64)+"\n")
	project("missing_two", "gone = "+at("gone", "v1.0.0")+"\nlost = "+at("lost", "v1.0.0"),
		host+"gone . v1.0.0 "+commit+" sha256:"+strings.Repeat("0", 64)+"\n"+host+"lost . v1.0.0 "+commit+" sha256:"+strings.Repeat("0", 64)+"\n")
	project("wrong_hash", "kit = "+at("kit", "v1.0.0"), host+"kit . v1.0.0 "+commit+" sha256:"+strings.Repeat("0", 64)+"\n")
	project("wrong_commit", "kit = "+at("kit", "v1.0.0"), "")
	words := strings.Fields(lines["kit v1.0.0"])
	out["wrong_commit"]["nomi.lock"] = strings.Join([]string{words[0], words[1], words[2], commit, words[4]}, " ") + "\n"
	project("same_name", "wantsutil = "+at("wantsutil", "v1.0.0"), locked("util v1.0.0", "wantsutil v1.0.0"), "util.nomi", "", "main.nomi", "import util\nimport wantsutil::main\n")
	project("neighbor", "a = "+many2("a"), locked("many/a v0.3.0", "many/b v0.3.0"), "main.nomi", "import a\nimport a::none\n")
	project("neighbor_outside", "far = "+many2("far"), locked("many/far v0.3.0"))
	project("neighbor_odd", "odd = "+many2("odd"), locked("many/odd v0.3.0"))
	project("bad_fetched", "bad = "+many2("bad"), locked("many/bad v0.3.0"))
	project("bad_through", "lead = "+many2("lead"), locked("many/lead v0.3.0", "many/bad v0.3.0"))
	project("no_manifest", "none = "+many2("none"), locked("many/none v0.3.0"))
	project("no_directory", "x = "+many2("x"), host+"many x v0.3.0 "+commit+" sha256:"+strings.Repeat("0", 64)+"\n")
	for name, line := range map[string]string{
		"short":     "a b c",
		"seven":     host + "kit . v1.0.0 " + commit + " sha256:" + strings.Repeat("0", 64) + " direct more",
		"sixth":     host + "kit . v1.0.0 " + commit + " sha256:" + strings.Repeat("0", 64) + " more",
		"repo":      "kit . v1.0.0 " + commit + " sha256:" + strings.Repeat("0", 64),
		"subdir":    host + "kit ../x v1.0.0 " + commit + " sha256:" + strings.Repeat("0", 64),
		"version":   host + "kit . 1.0 " + commit + " sha256:" + strings.Repeat("0", 64),
		"commit":    host + "kit . v1.0.0 abc sha256:" + strings.Repeat("0", 64),
		"at_commit": host + "kit x commit abc sha256:" + strings.Repeat("0", 64),
		"hash":      host + "kit . v1.0.0 " + commit + " sha1:0",
		"twice":     strings.TrimSpace(lines["kit v1.0.0"]) + "\n" + strings.TrimSpace(lines["kit v1.0.0"]),
	} {
		project("lock_"+name, "", "# A lock.\r\n"+line+"\n")
	}

	// Packages on the disk.
	nested := func(name, entries string, files ...string) {
		of := map[string]string{"app/nomi.toml": pkg("app", needs(entries)), "app/main.nomi": "import near\nimport near::part\nimport app::main\nimport views\nimport views::admin\nimport views::other\n",
			"app/views/list.nomi": "", "app/views/admin/users.nomi": "", "app/views/.hidden/x.nomi": "", "app/views/other/nomi.toml": pkg("other", "")}
		for i := 0; i < len(files); i += 2 {
			of[files[i]] = files[i+1]
		}
		out[name] = of
	}
	near := "near = { dir = \"../near\" }"
	nested("local", near, "near/nomi.toml", pkg("near", ""), "near/part.nomi", "import near\nimport near::part\n")
	nested("local_named", "other = { dir = \"../near/\" }", "near/nomi.toml", pkg("near", ""), "near/other.nomi", "")
	nested("local_circle", near, "near/nomi.toml", pkg("near", needs("app = { dir = \"../app\" }\nfar = { dir = \"../far\" }")), "far/nomi.toml", pkg("far", needs(near)), "far/far.nomi", "import near::part\nimport app::main\n", "near/part.nomi", "import far\n")
	nested("local_nested_bad", near, "near/nomi.toml", pkg("near", needs("far = { dir = \"../far\" }")), "far/nomi.toml", pkg("far", "entry_point = []\n"))
	nested("local_bad", near, "near/nomi.toml", pkg("", ""))
	nested("local_none", near)
	nested("local_file", near, "near", "")
	nested("local_no_manifest", near, "near/part.nomi", "")
	nested("local_for_repo", "kit = { repo = \""+host+"kit\", version = \"v1.0.0\", dir = \"../near\" }\nwants = "+at("wants", "v1.0.0"), "near/nomi.toml", pkg("kit", ""), "app/nomi.lock", locked("wants v1.0.0"))

	// Workspaces.
	space := func(name, text string, files ...string) {
		of := map[string]string{"nomi-workspace.toml": text, "app/nomi.toml": pkg("app", needs("one = { dir = \"../lib/one\" }")), "app/main.nomi": "import one\n",
			"lib/one/nomi.toml": pkg("one", ""), "lib/two/nomi.toml": pkg("two", ""), "lib/three/x.nomi": ""}
		for i := 0; i < len(files); i += 2 {
			of[files[i]] = files[i+1]
		}
		out["workspace_"+name] = of
	}
	members := "members = [\"app\", \"lib/*\"]\n"
	space("plain", members)
	space("locked", members, "nomi.lock", locked("kit v1.2.0"), "app/nomi.toml", pkg("app", needs("kit = "+at("kit", "v1.0.0"))))
	space("clash", members, "app/nomi.toml", pkg("app", needs("wants = "+at("wants", "v1.0.0")+"\nwants2 = "+at("wants2", "v1.0.0"))))
	space("unlisted", "members = [\"lib/*\"]\n")
	space("excluded", "members = [\"lib/o*\", \"lib/t*\"]\nexclude = [\"a*\"]\n")
	space("exclude_member", members+"exclude = [\"lib\"]\n")
	space("exclude_none", members+"exclude = [\"gone\"]\n")
	space("bad_member", members, "lib/two/nomi.toml", pkg("two", "extra = 1\n"))
	space("lone_lock", members, "lib/two/nomi.lock", "")
	space("package_too", members, "nomi.toml", pkg("root", ""))
	space("inner", members, "lib/two/nomi-workspace.toml", "members = [\"x\"]\n")
	space("no_member", "members = [\"app\", \"gone\"]\n")
	space("none", "exclude = [\"x\"]\n")
	space("empty", "members = []\n")
	space("twice", "members = [\n  \"app\",\n  \"lib/one\",\n  \"app\",\n]\n")
	space("above", "members = [\"app\", \"../x\"]\n")
	space("unclean", "members = [\"app\", \"./lib\"]\n")
	space("pattern", "members = [\"app\", \"lib/[a]\"]\n")
	space("stars", "members = [\"app\", \"lib/**\"]\n")
	space("key", "member = [\"app\"]\n")
	space("far_key", "wholly_other = 1\n")
	space("table", "members = [\"app\"]\n[settings]\nx = 1\n")
	space("type", "members = \"app\"\n")

	// Manifests, each a package of its own.
	for name, text := range map[string]string{
		"empty":                   "",
		"no_name":                 "[package]\nentry_points = []\n",
		"blank_name":              "[package]\nname = \"  \"\n",
		"std":                     "[package]\nname = \"std\"\n",
		"capital_keys":            "[Package]\nName = \"x\"\n",
		"syntax":                  "[package]\nname = \n",
		"string_dependencies":     "dependencies = \"x\"\n[package]\nname = \"x\"\n",
		"number_modules":          pkg("x", "[effects.self]\nmodules = 3\n"),
		"name_type":               "[package]\nname = 1\n",
		"entry_type":              pkg("x", "entry_points = \"main\"\n"),
		"entry_item":              pkg("x", "entry_points = [\"main\", 2]\n"),
		"flag_type":               pkg("x", "[effects.self]\nentries_required = \"yes\"\n"),
		"date_type":               pkg("x", "nomi = 2026-01-01\n"),
		"dependency_type":         pkg("x", needs("sqlite = \"v1.0.0\"\n")),
		"self_type":               pkg("x", "[effects]\nself = []\n"),
		"quoted_type":             pkg("x", needs("\"a b\" = { repo = 1.5 }\n")),
		"entry_empty":             pkg("x", "entry_points = [\n  \"main\",\n  \"\",\n]\n"),
		"entry_twice":             pkg("x", "entry_points = [\n  \"main\",\n  \"main\",\n]\n"),
		"nomi_bad":                pkg("x", "nomi = \"0.2\"\n"),
		"nomi_good":               pkg("x", "nomi = \"v9.0.0\"\n"),
		"key_near":                pkg("x", "entry_point = []\n"),
		"key_far":                 pkg("x", "license = \"MIT\"\n"),
		"key_nested":              pkg("x", "names.first = \"MIT\"\n"),
		"key_header":              pkg("x", "[package.more]\ny = 1\n"),
		"top_key":                 "version = 1\n" + pkg("x", ""),
		"top_dotted":              "tools.version = 1\n" + pkg("x", ""),
		"table_near":              pkg("x", "[dependency]\ny = 1\n"),
		"table_far":               pkg("x", "[wholly_other]\ny = 1\n"),
		"table_far_tools":         pkg("x", "[wholly_other]\ny = 1\n[dependencies]\nzed = { dir = \".\" }\nabc = { dir = \".\" }\n"),
		"table_nested":            pkg("x", "[wholly.other]\ny = 1\n"),
		"tables_array":            pkg("x", "[[wholly]]\ny = 1\n"),
		"tool_table":              pkg("x", "[x]\ny = 1\n[x.more]\nz = 1\n"),
		"dependency_key":          pkg("x", needs("a = { dir = \".\", verson = \"v1.0.0\" }\n")),
		"dependency_key_header":   pkg("x", "[dependencies.a]\ndir = \".\"\nwholly = 1\n"),
		"effects_key":             pkg("x", "[effects.others]\ny = 1\n"),
		"effects_self_key":        pkg("x", "[effects.self]\nallow = []\n"),
		"effects_dependency_key":  pkg("x", "[effects.dependencies]\nallow = []\n"),
		"dependency_name":         pkg("x", needs("Sqlite = { dir = \".\" }\n")),
		"dependency_std":          pkg("x", needs("std = { dir = \".\" }\n")),
		"dependency_own":          pkg("x", needs("x = { dir = \".\" }\n")),
		"dependency_subdir":       pkg("x", needs("a = { subdir = \"b\" }\n")),
		"dependency_version":      pkg("x", needs("a = { version = \"v1.0.0\" }\n")),
		"dependency_commit":       pkg("x", needs("a = { commit = \"v1.0.0\" }\n")),
		"dependency_empty":        pkg("x", needs("a = {}\n")),
		"dependency_both":         pkg("x", needs("a = { repo = \"a.b/c\", version = \"v1.0.0\", commit = \"v1.0.0\" }\n")),
		"dependency_neither":      pkg("x", needs("a = { repo = \"a.b/c\" }\n")),
		"repo_scheme":             pkg("x", needs("a = { repo = \"https://a.b/c\", version = \"v1.0.0\" }\n")),
		"repo_host":               pkg("x", needs("a = { repo = \"ab/c\", version = \"v1.0.0\" }\n")),
		"repo_host_label":         pkg("x", needs("a = { repo = \"a..b/c\", version = \"v1.0.0\" }\n")),
		"repo_element":            pkg("x", needs("a = { repo = \"a.b/c//d\", version = \"v1.0.0\" }\n")),
		"repo_character":          pkg("x", needs("a = { repo = \"a.b/c d\", version = \"v1.0.0\" }\n")),
		"repo_git":                pkg("x", needs("a = { repo = \"a.b/c.git\", version = \"v1.0.0\" }\n")),
		"subdir_unclean":          pkg("x", needs("a = { repo = \"a.b/c\", subdir = \"d/\", version = \"v1.0.0\" }\n")),
		"subdir_up":               pkg("x", needs("a = { repo = \"a.b/c\", subdir = \"../d\", version = \"v1.0.0\" }\n")),
		"version_short":           pkg("x", needs("a = { repo = \"a.b/c\", version = \"v1.0\" }\n")),
		"version_zero":            pkg("x", needs("a = { repo = \"a.b/c\", version = \"v1.0.01\" }\n")),
		"version_build":           pkg("x", needs("a = { repo = \"a.b/c\", version = \"v1.0.0+b\" }\n")),
		"version_prerelease":      pkg("x", needs("a = { repo = \"a.b/c\", version = \"v1.0.0-rc.01\" }\n")),
		"version_good":            pkg("x", needs("a = { repo = \"a.b/c\", version = \"v1.0.0-rc.1-x\" }\n")),
		"commit_short":            pkg("x", needs("a = { repo = \"a.b/c\", commit = \"ABCDEF\" }\n")),
		"commit_capital":          pkg("x", needs("a = { repo = \"a.b/c\", commit = \""+strings.Repeat("A", 40)+"\" }\n")),
		"commit_other":            pkg("x", needs("a = { repo = \"a.b/c\", commit = \"main\" }\n")),
		"same_repo":               pkg("x", needs("a = { repo = \"a.b/c\", version = \"v1.0.0\" }\nb = { repo = \"a.b/c\", version = \"v1.0.0\" }\n")),
		"locales_empty":           pkg("x", "[i18n]\nlocales = []\n"),
		"locales_underscore":      pkg("x", "[i18n]\nlocales = [\"en\", \"pt_br\"]\n"),
		"locales_malformed":       pkg("x", "[i18n]\nlocales = [\"english language\"]\n"),
		"locales_subtag":          pkg("x", "[i18n]\nlocales = [\"zz\"]\n"),
		"locales_blank":           pkg("x", "[i18n]\nlocales = [\"\"]\n"),
		"locales_twice":           pkg("x", "[i18n]\nlocales = [\n  \"pt-BR\",\n  \"pt-br\",\n]\n"),
		"locales_root":            pkg("x", "[i18n]\nlocales = [\"und\"]\n"),
		"locales_unknown":         pkg("x", "[i18n]\nlocales = [\"en\", \"tlh\"]\n"),
		"locales_good":            pkg("x", "[i18n]\nlocales = [\"en-us\", \"sr-latn\", \"zh-tw\", \"es-419\"]\nsource_locale = \"en-GB\"\npartial_locales = [\"nl\"]\ncatalogs = \"./text//here/\"\nweb_embedded = [\"nl\"]\n"),
		"source_unknown":          pkg("x", "[i18n]\nsource_locale = \"tlh\"\n"),
		"source_alone":            pkg("x", "[i18n]\nsource_locale = \"nl\"\n"),
		"partial_alone":           pkg("x", "[i18n]\npartial_locales = [\"nl\"]\n"),
		"partial_both":            pkg("x", "[i18n]\nlocales = [\"en\", \"nl\"]\npartial_locales = [\"nl\"]\n"),
		"partial_none":            pkg("x", "[i18n]\nlocales = [\"en\", \"nl\"]\npartial_locales = []\n"),
		"web_alone":               pkg("x", "[i18n]\nweb_embedded = [\"nl\"]\n"),
		"web_other":               pkg("x", "[i18n]\nlocales = [\"en\"]\nweb_embedded = [\"nl\"]\n"),
		"web_none":                pkg("x", "[i18n]\nlocales = [\"en\"]\nweb_embedded = []\n"),
		"catalogs_up":             pkg("x", "[i18n]\ncatalogs = \"../x\"\n"),
		"catalogs_empty":          pkg("x", "[i18n]\ncatalogs = \"\"\n"),
		"catalogs_drive":          pkg("x", "[i18n]\ncatalogs = \"C:/x\"\n"),
		"catalogs_root":           pkg("x", "[i18n]\ncatalogs = \"/x\"\n"),
		"currencies":              pkg("x", "[money]\ncustom_currencies = [\"PTS:0\", \"XTS1:18\"]\n"),
		"currency_code":           pkg("x", "[money]\ncustom_currencies = [\"pts:0\"]\n"),
		"currency_iso":            pkg("x", "[money]\ncustom_currencies = [\"EUR\"]\n"),
		"currency_iso_digits":     pkg("x", "[money]\ncustom_currencies = [\"EUR:2\"]\n"),
		"currency_no_digits":      pkg("x", "[money]\ncustom_currencies = [\"PTS\"]\n"),
		"currency_digits":         pkg("x", "[money]\ncustom_currencies = [\"PTS:02\"]\n"),
		"currency_digits_missing": pkg("x", "[money]\ncustom_currencies = [\"PTS:\"]\n"),
		"currency_digits_many":    pkg("x", "[money]\ncustom_currencies = [\"PTS:19\"]\n"),
		"currency_twice":          pkg("x", "[money]\ncustom_currencies = [\"PTS:0\", \"PTS:0\"]\n"),
		"effects":                 pkg("x", "[effects.self]\nentries_required = true\neffects = [\"std::fs\"]\neffects_in_tests = [\"std::io\"]\n[effects.self.modules]\npricing = []\n\"reports::daily\" = [\"std::fs\"]\n[effects.dependencies]\neffects = []\n[dependencies]\na = { dir = \".\", effects = [\"std::http\"], effects_in_tests = [] }\n"),
		"effects_empty":           pkg("x", "[effects]\n"),
		"effects_self_empty":      pkg("x", "[effects.self]\n"),
		"effects_module_key":      pkg("x", "[effects.self.modules]\n\" \" = []\n"),
		"effects_module_name":     pkg("x", "[effects.self.modules]\npricing = [\"fs\"]\n"),
		"effects_host":            pkg("x", "[effects.self]\neffects = [\"host:x\"]\n"),
		"effects_path":            pkg("x", "[effects.self]\neffects = [\"std::a/b\"]\n"),
		"effects_twice":           pkg("x", "[effects.self]\neffects_in_tests = [\"std::a\", \"std::a\"]\n"),
		"effects_tests_alone":     pkg("x", "[effects.dependencies]\neffects_in_tests = []\n"),
		"effects_entry_alone":     pkg("x", needs("a = { dir = \".\", effects_in_tests = [] }\n")),
		"effects_entry_name":      pkg("x", "[dependencies.a]\ndir = \".\"\neffects = [\n  \"std::fs\", # one\n  \"io\",\n]\n"),
		"inline":                  "package = { name = \"x\", entry_points = [\"main\"] }\ndependencies = { a = { dir = \".\" } }\n",
		"dotted":                  "package.name = \"x\"\ndependencies.a.dir = \".\"\n",
	} {
		out["manifest_"+name] = map[string]string{"nomi.toml": text, "main.nomi": ""}
	}
	out["tools"] = map[string]string{"nomi.toml": pkg("x", "entry_points = [\"main\", \"tools/listed\"]\n"), "main.nomi": "", "tools/listed.nomi": "", "tools/b.nomi": "", "tools/a/c.nomi": "", "tools/a_test.nomi": "", "tools/internal/d.nomi": "", "tools/.x/e.nomi": ""}
	out["no_package"] = map[string]string{"main.nomi": "import other\n", "other.nomi": ""}
	return out
}
