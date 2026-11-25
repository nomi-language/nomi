package main

import (
	"bytes"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/artifactcache"
	"github.com/nomi-language/nomi/internal/hoverdoc"
	"github.com/nomi-language/nomi/internal/pkgcache"
	"github.com/nomi-language/nomi/internal/pkgfetch/pkgfetchtest"
	"github.com/nomi-language/nomi/internal/runners"
	"github.com/nomi-language/nomi/internal/stdcache"
)

// cacheNames is the caches in the order `nomi cache` lists them.
var cacheNames = []string{"packages", "artifacts", "runners", "std"}

// testCaches points every cache's variable at a directory under one
// temporary directory, beside files no cache holds, fills each with
// entries of its own shape, and answers that directory and each cache's.
func testCaches(t *testing.T) (parent string, dirs map[string]string) {
	t.Helper()
	parent = t.TempDir()
	t.Cleanup(func() { _ = artifactcache.RemoveTree(parent) })
	t.Setenv(pkgcache.CacheEnv, filepath.Join(parent, "packages"))
	t.Setenv(artifactcache.RootEnv, filepath.Join(parent, "artifacts"))
	t.Setenv(runners.CacheRootEnv, filepath.Join(parent, "builds"))
	t.Setenv(stdcache.RootEnv, filepath.Join(parent, "home"))
	dirs = map[string]string{
		"packages":  filepath.Join(parent, "packages"),
		"artifacts": filepath.Join(parent, "artifacts"),
		"runners":   filepath.Join(parent, "builds"),
		"std":       filepath.Join(parent, "home", "std"),
	}
	mustWrite(t, filepath.Join(parent, "keep.txt"), "not a cache's")
	mustWrite(t, filepath.Join(parent, "home", "notes.txt"), "beside the std cache, not in it")

	pkgfetchtest.CacheRepo(t, dirs["packages"], "example.com/greet", "v1.0.0", map[string]string{
		"nomi.toml":  "[package]\nname = \"greet\"\n",
		"greet.nomi": "pub fn hello() -> String\n    \"hello\"\nend\n",
	})
	pkgfetchtest.CacheRepo(t, dirs["packages"], "example.com/group/mono", "v0.1.0", map[string]string{
		"lib/a/nomi.toml": "[package]\nname = \"a\"\n",
	})
	art := dirs["artifacts"]
	mustWrite(t, filepath.Join(art, "std", strings.Repeat("0a", 16)+".iface"), strings.Repeat("i", 3000))
	mustWrite(t, filepath.Join(art, "programs", "ab", strings.Repeat("ab", 32)), strings.Repeat("p", 500))
	mustWrite(t, filepath.Join(art, "programs", ".pruned"), "")
	mustWrite(t, filepath.Join(art, "wasm", strings.Repeat("cd", 32), "wazero-1", "module"), strings.Repeat("w", 700))
	run := dirs["runners"]
	mustWrite(t, filepath.Join(run, "0123456789abcdef", "nomi-vm"), strings.Repeat("v", 2000))
	mustWrite(t, filepath.Join(run, "0123456789abcdef", "vm.json"), "{}")
	mustWrite(t, filepath.Join(run, "nomi-vm", "v0.0.1", "darwin_arm64", "nomi-vm"), strings.Repeat("r", 1500))
	mustWrite(t, filepath.Join(run, ".pruned"), "")
	option := filepath.Join(dirs["std"], "0123456789abcdef", "option.nomi")
	mustWrite(t, option, "pub enum Option<T>\n    Some(T)\n    None\nend\n")
	if err := os.Chmod(option, 0o444); err != nil {
		t.Fatal(err)
	}
	return parent, dirs
}

// dirMark is what snapshot holds for a directory.
const dirMark = "\x00dir"

// snapshot is every path under dir with its contents, dirMark for a
// directory, leaving out what is under each of skip.
func snapshot(t *testing.T, dir string, skip ...string) map[string]string {
	t.Helper()
	got := map[string]string{}
	err := filepath.WalkDir(dir, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		for _, s := range skip {
			if strings.HasPrefix(p, s+string(filepath.Separator)) {
				return nil
			}
		}
		if d.IsDir() {
			got[p] = dirMark
			return nil
		}
		data, err := os.ReadFile(p)
		got[p] = string(data)
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	return got
}

// filesSize is the size of the regular files under dir, worked out here.
func filesSize(t *testing.T, dir string) int64 {
	t.Helper()
	var n int64
	for _, text := range snapshot(t, dir) {
		if text != dirMark {
			n += int64(len(text))
		}
	}
	return n
}

// cacheLines is out's lines by their first word, each the words after it.
func cacheLines(t *testing.T, out string) map[string][]string {
	t.Helper()
	lines := map[string][]string{}
	for _, l := range strings.Split(strings.TrimSuffix(out, "\n"), "\n") {
		f := strings.Fields(l)
		if len(f) < 2 {
			t.Fatalf("a line of %q has no directory", out)
		}
		lines[f[0]] = f[1:]
	}
	return lines
}

// `nomi cache` prints each cache's directory, from the variable that moves
// it, and the size of its files, and changes nothing.
func TestCache_ListsEachCachesDirectoryAndSize(t *testing.T) {
	parent, dirs := testCaches(t)
	before := snapshot(t, parent)
	var out bytes.Buffer
	if err := runCache(&out, nil); err != nil {
		t.Fatal(err)
	}
	lines := cacheLines(t, out.String())
	if len(lines) != len(cacheNames) {
		t.Fatalf("nomi cache printed\n%s\nwant a line for each of %v", out.String(), cacheNames)
	}
	for _, name := range cacheNames {
		want := []string{dirs[name]}
		want = append(want, strings.Fields(hoverdoc.ByteSize(filesSize(t, dirs[name])))...)
		if got := lines[name]; !reflect.DeepEqual(got, want) {
			t.Errorf("nomi cache's line for %s is %v, want %v", name, got, want)
		}
	}
	if after := snapshot(t, parent); !reflect.DeepEqual(after, before) {
		t.Error("nomi cache changed what the caches hold")
	}
}

// `nomi cache clean` removes what every cache holds, read-only package
// trees included, keeps each cache's directory, prints the size it
// removed, and touches nothing outside the caches.
func TestCacheClean_RemovesEveryCacheAndNothingElse(t *testing.T) {
	parent, dirs := testCaches(t)
	sizes := map[string]int64{}
	var all []string
	for _, name := range cacheNames {
		sizes[name] = filesSize(t, dirs[name])
		all = append(all, dirs[name])
	}
	outside := snapshot(t, parent, all...)
	var out bytes.Buffer
	if err := runCache(&out, []string{"clean"}); err != nil {
		t.Fatalf("nomi cache clean: %v", err)
	}
	lines := cacheLines(t, out.String())
	for _, name := range cacheNames {
		want := append([]string{dirs[name], "removed"}, strings.Fields(hoverdoc.ByteSize(sizes[name]))...)
		if got := lines[name]; !reflect.DeepEqual(got, want) {
			t.Errorf("nomi cache clean's line for %s is %v, want %v", name, got, want)
		}
		entries, err := os.ReadDir(dirs[name])
		if err != nil || len(entries) != 0 {
			t.Errorf("after nomi cache clean, %s holds %v (%v), want an empty directory", dirs[name], entries, err)
		}
	}
	if after := snapshot(t, parent, all...); !reflect.DeepEqual(after, outside) {
		t.Errorf("nomi cache clean changed what is outside the caches:\n%v\nwant\n%v", after, outside)
	}
	out.Reset()
	if err := runCache(&out, []string{"clean"}); err != nil {
		t.Fatalf("nomi cache clean of empty caches: %v", err)
	}
	for name, words := range cacheLines(t, out.String()) {
		if want := []string{dirs[name], "empty"}; !reflect.DeepEqual(words, want) {
			t.Errorf("nomi cache clean of an empty %s printed %v, want %v", name, words, want)
		}
	}
}

// `nomi cache clean <name>` removes that cache alone.
func TestCacheClean_RemovesTheCacheNamed(t *testing.T) {
	for _, name := range cacheNames {
		t.Run(name, func(t *testing.T) {
			parent, dirs := testCaches(t)
			rest := snapshot(t, parent, dirs[name])
			size := filesSize(t, dirs[name])
			var out bytes.Buffer
			if err := runCache(&out, []string{"clean", name}); err != nil {
				t.Fatalf("nomi cache clean %s: %v", name, err)
			}
			want := name + "  " + dirs[name] + "  removed " + hoverdoc.ByteSize(size) + "\n"
			if out.String() != want {
				t.Errorf("nomi cache clean %s printed %q, want %q", name, out.String(), want)
			}
			if entries, err := os.ReadDir(dirs[name]); err != nil || len(entries) != 0 {
				t.Errorf("after nomi cache clean %s, it holds %v (%v)", name, entries, err)
			}
			if after := snapshot(t, parent, dirs[name]); !reflect.DeepEqual(after, rest) {
				t.Errorf("nomi cache clean %s changed another cache, or what is outside them", name)
			}
		})
	}
}

// A variable that names a directory holding something its cache does not
// write is refused, and nothing in any cache is removed: the directory may
// be someone's files.
func TestCacheClean_RefusesADirectoryThatIsNotTheCache(t *testing.T) {
	for _, tc := range []struct{ name, foreign string }{
		{"packages", "example.com/README.md"},
		{"packages", "example.com/greet@v1.0.0+files/x"},
		{"artifacts", "notes.txt"},
		{"artifacts", "std/notes.txt"},
		{"runners", "project"},
		{"std", "option.nomi"},
	} {
		t.Run(tc.name+" "+tc.foreign, func(t *testing.T) {
			parent, dirs := testCaches(t)
			foreign := filepath.Join(dirs[tc.name], filepath.FromSlash(tc.foreign))
			if tc.foreign == "example.com/greet@v1.0.0+files/x" {
				list := filepath.Dir(foreign)
				if err := os.Remove(list); err != nil {
					t.Fatal(err)
				}
			}
			mustWrite(t, foreign, "someone's")
			before := snapshot(t, parent)
			env := map[string]string{"packages": pkgcache.CacheEnv, "artifacts": artifactcache.RootEnv,
				"runners": runners.CacheRootEnv, "std": stdcache.RootEnv}[tc.name]
			named := foreign
			if tc.foreign == "example.com/greet@v1.0.0+files/x" {
				named = filepath.Dir(foreign)
			}
			want := "nomi cache clean: " + dirs[tc.name] + " holds " + named + ", which the " + tc.name +
				" cache does not write, so " + env + " may name a directory that is not the cache. Nothing was removed"
			for _, args := range [][]string{{"clean"}, {"clean", tc.name}} {
				var out bytes.Buffer
				err := runCache(&out, args)
				if err == nil || err.Error() != want {
					t.Errorf("nomi cache %s: %v\nwant %s", strings.Join(args, " "), err, want)
				}
				if out.Len() != 0 {
					t.Errorf("a refused nomi cache %s printed %q", strings.Join(args, " "), out.String())
				}
				if after := snapshot(t, parent); !reflect.DeepEqual(after, before) {
					t.Fatalf("a refused nomi cache %s removed something", strings.Join(args, " "))
				}
			}
		})
	}
}

// With NOMI_ARTIFACT_CACHE=off there is no artifact cache to list or
// clean; a name no cache has, and other words, are errors.
func TestCache_AnArtifactCacheTurnedOffAndWordsItDoesNotTake(t *testing.T) {
	testCaches(t)
	t.Setenv(artifactcache.RootEnv, "off")
	for _, args := range [][]string{nil, {"clean", "artifacts"}} {
		var out bytes.Buffer
		if err := runCache(&out, args); err != nil {
			t.Fatal(err)
		}
		if got := cacheLines(t, out.String())["artifacts"]; !reflect.DeepEqual(got, []string{"off", "(NOMI_ARTIFACT_CACHE=off)"}) {
			t.Errorf("nomi cache %v with the artifact cache off printed\n%s", args, out.String())
		}
	}
	var out bytes.Buffer
	want := `nomi cache clean: no cache is named "programs"; the caches are packages, artifacts, runners and std`
	if err := runCache(&out, []string{"clean", "programs"}); err == nil || err.Error() != want {
		t.Errorf("nomi cache clean programs: %v\nwant %s", err, want)
	}
	for _, args := range [][]string{{"remove"}, {"clean", "std", "runners"}} {
		if err := runCache(&out, args); err == nil || err.Error() != cacheUsage {
			t.Errorf("nomi cache %s: %v, want the usage", strings.Join(args, " "), err)
		}
	}
}
