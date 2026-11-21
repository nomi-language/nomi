package modcache

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func writeFile(t *testing.T, path, text string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
}

// TestWalk_ADependencyRootTakesTheMainModulesGraph: with MainModuleEnv set
// to a project, a walk rooted at a module the project needs is the
// project's graph, and the dir entry in the dependency's own nomi.toml, of
// a directory that does not exist, is not read, as a dir entry applies only
// in the main module. A root the project does not need keeps its own graph.
func TestWalk_ADependencyRootTakesTheMainModulesGraph(t *testing.T) {
	tmp := t.TempDir()
	app := filepath.Join(tmp, "app")
	dep := filepath.Join(tmp, "dep")
	other := filepath.Join(tmp, "other")
	writeFile(t, filepath.Join(app, ManifestName), "[module]\nname = \"app\"\n\n[dependencies]\n"+
		"dep = { module = \"example.com/dep\", version = \"v0.1.0\", dir = \"../dep\" }\n"+
		"sib = { module = \"example.com/sib\", version = \"v0.2.0\", dir = \"../sib\" }\n")
	writeFile(t, filepath.Join(dep, ManifestName), "[module]\nname = \"dep\"\npath = \"example.com/dep\"\n\n[dependencies]\n"+
		"sib = { module = \"example.com/sib\", version = \"v0.1.0\", dir = \"../missing\" }\n")
	writeFile(t, filepath.Join(tmp, "sib", ManifestName), "[module]\nname = \"sib\"\npath = \"example.com/sib\"\n")
	writeFile(t, filepath.Join(other, ManifestName), "[module]\nname = \"other\"\n\n[dependencies]\nsib = { dir = \"../missing\" }\n")

	if _, err := Walk(dep, cacheOnly); err == nil || !strings.Contains(err.Error(), "[dependencies] sib: directory ../missing does not exist") {
		t.Fatalf("with no main module, the dependency's own nomi.toml is the main one; got %v", err)
	}
	t.Setenv(MainModuleEnv, app)
	g, err := Walk(dep, cacheOnly)
	if err != nil {
		t.Fatalf("a walk rooted at a dependency of the main module: %v", err)
	}
	if g.Root != app {
		t.Fatalf("the graph's root is %s, want the main module %s", g.Root, app)
	}
	sib, ok := g.Find("example.com/sib")
	if !ok || !sameDir(sib.Dir, filepath.Join(tmp, "sib")) {
		t.Fatalf("example.com/sib is %+v, want the main module's directory %s", sib, filepath.Join(tmp, "sib"))
	}
	if d, _ := g.Find("example.com/dep"); d.Names["sib"] != "sib" || d.Names["dep"] != "dep" {
		t.Errorf("dep's names are %v, want sib and itself", d.Names)
	}
	if _, err := Walk(other, cacheOnly); err == nil {
		t.Fatalf("a root the main module does not need keeps its own nomi.toml, whose dir names no directory")
	}
}

// Each module the project reaches only through others takes the name the
// first module that reaches it gives it, with a suffix when the project
// gives that name to another module or a file at its root has it.
func TestWalk_NamesInTheProgram(t *testing.T) {
	tmp := t.TempDir()
	app := filepath.Join(tmp, "app")
	writeFile(t, filepath.Join(app, ManifestName), "[module]\nname = \"app\"\n\n[dependencies]\n"+
		"a = { dir = \"../a\" }\nlog = { dir = \"../applog\" }\n")
	writeFile(t, filepath.Join(app, "util.nomi"), "")
	writeFile(t, filepath.Join(tmp, "applog", ManifestName), "[module]\nname = \"log\"\n")
	writeFile(t, filepath.Join(tmp, "a", ManifestName), "[module]\nname = \"a\"\npath = \"example.com/a\"\n\n[dependencies]\n"+
		"log = { module = \"example.com/log\", version = \"v1.0.0\", dir = \"../log\" }\n"+
		"util = { module = \"example.com/util\", version = \"v1.0.0\" }\n")
	cache := t.TempDir()
	t.Setenv("GOMODCACHE", cache)
	for _, m := range []string{"log", "util"} {
		writeFile(t, filepath.Join(cache, "example.com", m+"@v1.0.0", ManifestName), "[module]\nname = \""+m+"\"\n")
		writeFile(t, filepath.Join(cache, "cache", "download", "example.com", m, "@v", "v1.0.0.ziphash"), "h1:x\n")
	}
	g, err := Walk(app, cacheOnly)
	if err != nil {
		t.Fatal(err)
	}
	a, _ := g.Find("example.com/a")
	if a.Names["log"] != "log~2" || a.Names["util"] != "util~2" {
		t.Errorf("a's names are %v, want log~2 and util~2", a.Names)
	}
	if d, _ := g.Named("log"); !sameDir(d.Dir, filepath.Join(tmp, "applog")) || !d.Direct {
		t.Errorf("the project's log is %+v", d)
	}
}

// nomi.lock reads back as written, sorted, and a line that is not a
// module's is an error at its line.
func TestLock_ReadsBackAsWritten(t *testing.T) {
	text := lockHeader +
		"example.com/a v1.0.0 h1:aaa= direct\n" +
		"example.com/b v0.2.0 h1:bbb=\n"
	l, err := ParseLock([]byte(text))
	if err != nil {
		t.Fatal(err)
	}
	if len(l.Modules) != 2 || !l.Modules[0].Direct || l.Modules[1].Direct || l.Modules[1].Hash != "h1:bbb=" {
		t.Fatalf("ParseLock answered %+v", l.Modules)
	}
	l.Modules[0], l.Modules[1] = l.Modules[1], l.Modules[0]
	if got := string(l.Bytes()); got != text {
		t.Errorf("Bytes is\n%s\nwant\n%s", got, text)
	}
	for _, bad := range []struct{ text, want string }{
		{"example.com/a v1.0.0\n", "1: a line is a module path, its version, its h1: hash and `direct` or nothing"},
		{"example.com/a v1.0.0 h1:a= indirect\n", "1: a line is a module path"},
		{"# c\nexample.com/a v1 h1:a=\n", "2: example.com/a v1 is not a module path and version"},
		{"example.com/a v1.0.0 sha:a=\n", "1: example.com/a v1.0.0: \"sha:a=\" is not an h1: hash"},
		{"example.com/a v1.0.0 h1:a=\nexample.com/a v1.1.0 h1:b=\n", "2: example.com/a is listed twice"},
	} {
		_, err := ParseLock([]byte(bad.text))
		if err == nil || !strings.HasPrefix(err.Error(), bad.want) {
			t.Errorf("ParseLock(%q) = %v, want %q", bad.text, err, bad.want)
		}
	}
}
