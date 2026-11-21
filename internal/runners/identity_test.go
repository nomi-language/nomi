package runners

import (
	"bytes"
	"crypto/sha256"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

// TestIdentity_VanishedInputIsNotFatal pins the behaviour that the first draft
// of this selector got wrong, caught by `go test ./...`: `stdcompilerrun`'s size
// guard creates a real `main.go` in a scratch directory INSIDE this module and
// removes it, and while it existed `nomi run` failed outright with
// "hashing compiler input ...: no such file or directory".
//
// A live source tree always has something transient in it — editor swap files,
// `go build` scratch dirs, a sibling test's probe. The identity may DIFFER
// because of one (an extra rebuild, the safe direction); it must never refuse to
// produce an identity at all.
func TestIdentity_VanishedInputIsNotFatal(t *testing.T) {
	dir := t.TempDir()
	present := filepath.Join(dir, "present.go")
	if err := os.WriteFile(present, []byte("package p\n"), 0o644); err != nil {
		t.Fatalf("write present.go: %v", err)
	}

	withPresent := sha256.New()
	if err := hashOneFile(withPresent, present, "present.go"); err != nil {
		t.Fatalf("hashing a present file: %v", err)
	}
	withGone := sha256.New()
	if err := hashOneFile(withGone, filepath.Join(dir, "gone.go"), "present.go"); err != nil {
		t.Fatalf("a file that vanished between selection and hashing must be folded "+
			"in as absent, not reported: %v", err)
	}
	if bytes.Equal(withPresent.Sum(nil), withGone.Sum(nil)) {
		t.Error("an absent input folded identically to a present one, so the " +
			"identity cannot tell a deleted compiler file from its contents")
	}

	// A read error that is NOT absence still has to surface: it means a build
	// input exists and cannot be read, which no rebuild will fix.
	unreadable := filepath.Join(dir, "unreadable")
	if err := os.MkdirAll(filepath.Join(unreadable, "child"), 0o755); err != nil {
		t.Fatalf("mkdir: %v", err)
	}
	if err := hashOneFile(sha256.New(), unreadable, "unreadable"); err == nil {
		t.Error("hashing a directory as a file silently succeeded")
	}
}

// stageIdentityTree writes a stand-in for the compiler module's tree: non-test
// Go source, a runtime package, a test file, an embedding package with an
// asset, and a file that is neither. Returns the module root.
func stageIdentityTree(t *testing.T) string {
	t.Helper()
	base := t.TempDir()
	compiler := filepath.Join(base, "compiler")
	writeAt := func(rel, content string) {
		t.Helper()
		path := filepath.Join(base, rel)
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatalf("mkdir for %s: %v", rel, err)
		}
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatalf("write %s: %v", rel, err)
		}
	}
	writeAt("compiler/go.mod", "module nomi\n\ngo 1.27.0\n")
	writeAt("compiler/analysis/check.go", "package analysis\n\nfunc Check() int { return 1 }\n")
	writeAt("compiler/analysis/check_test.go", "package analysis\n\nfunc unused() int { return 1 }\n")
	writeAt("compiler/std/std.go", "package std\n\nimport \"embed\"\n\n//go:embed *.nomi\nvar fs embed.FS\n")
	writeAt("compiler/std/io.nomi", "pub fn print(s: String)\n")
	writeAt("compiler/README.md", "not a build input\n")
	writeAt("compiler/rt/prelude.go", "package rt\n\ntype Maybe[T any] struct{}\n")
	return compiler
}

// TestIdentity_HashTracksLinkInputsOnly exercises the DERIVED function, not the
// seam: the hash must move for every input a wrapper links and stay put for
// everything else. The "stays put" rows are the ones that keep the cache useful;
// the "moves" rows are the ones that keep it honest.
func TestIdentity_HashTracksLinkInputsOnly(t *testing.T) {
	compiler := stageIdentityTree(t)
	roots := []string{compiler}
	base := filepath.Dir(compiler)

	hash := func(label string) string {
		t.Helper()
		h, err := hashCompilerTrees(roots)
		if err != nil {
			t.Fatalf("hashCompilerTrees (%s): %v", label, err)
		}
		if h == "" {
			t.Fatalf("hashCompilerTrees (%s) returned an empty identity", label)
		}
		return h
	}
	edit := func(rel, content string) {
		t.Helper()
		path := filepath.Join(base, rel)
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatalf("mkdir for %s: %v", rel, err)
		}
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatalf("write %s: %v", rel, err)
		}
	}

	start := hash("initial")
	if again := hash("recomputed"); again != start {
		t.Fatalf("identity is not deterministic across two reads of an unchanged "+
			"tree: %s then %s. A key that moves on its own is worse than a manual "+
			"tag, because nobody suspects it.", start, again)
	}

	cases := []struct {
		name   string
		rel    string
		body   string
		moves  bool
		reason string
	}{
		{
			name:   "non-test Go source",
			rel:    "compiler/analysis/check.go",
			body:   "package analysis\n\nfunc Check() int { return 2 }\n",
			moves:  true,
			reason: "the wrapper links this package's source through a local replace",
		},
		{
			name:   "module graph",
			rel:    "compiler/go.mod",
			body:   "module nomi\n\ngo 1.27.0\n\n// edited\n",
			moves:  true,
			reason: "the staged wrapper go.mod inherits the compiler's go directive",
		},
		{
			name:   "embedded asset",
			rel:    "compiler/std/io.nomi",
			body:   "pub fn print(s: String)\npub fn eprint(s: String)\n",
			moves:  true,
			reason: "the stdlib reaches the wrapper as //go:embed bytes, not as Go source",
		},
		{
			name:   "embedded asset in a new subdirectory",
			rel:    "compiler/std/extra/extra.nomi",
			body:   "pub fn get(url: String)\n",
			moves:  true,
			reason: "an `all:*` pattern reaches nested files, so the subtree is the unit",
		},
		{
			name:   "runtime package source",
			rel:    "compiler/rt/prelude.go",
			body:   "package rt\n\ntype Maybe[T any] struct{ Tag int }\n",
			moves:  true,
			reason: "rt is a package of the compiler module, which the wrapper links",
		},
		{
			name:   "Go test file",
			rel:    "compiler/analysis/check_test.go",
			body:   "package analysis\n\nfunc unused() int { return 99 }\n",
			moves:  false,
			reason: "Go never links a _test.go file into a non-test binary",
		},
		{
			name:   "a file that is not a build input",
			rel:    "compiler/README.md",
			body:   "still not a build input\n",
			moves:  false,
			reason: "docs churn on every commit here; invalidating on it would relink 18 MB for nothing",
		},
	}
	prev := start
	for _, tc := range cases {
		edit(tc.rel, tc.body)
		got := hash(tc.name)
		switch {
		case tc.moves && got == prev:
			t.Errorf("editing %s (%s) did NOT change the compiler identity — %s",
				tc.rel, tc.name, tc.reason)
		case !tc.moves && got != prev:
			t.Errorf("editing %s (%s) changed the compiler identity — %s",
				tc.rel, tc.name, tc.reason)
		}
		prev = got
	}
}

// TestIdentity_DefaultRootsSelectRealInputs is the guard against the failure
// mode a derived key has and a manual tag does not: silently selecting nothing.
// A selector that walked the wrong tree, or excluded everything, would produce a
// perfectly stable hash and no test would notice — the cache would be exactly as
// unsound as before, with a `compiler` field in hash.json claiming otherwise.
func TestIdentity_DefaultRootsSelectRealInputs(t *testing.T) {
	roots, err := compilerIdentityRoots()
	if err != nil {
		t.Fatalf("compilerIdentityRoots: %v", err)
	}
	if len(roots) != 1 {
		t.Fatalf("expected the compiler module root alone, got %v", roots)
	}
	if _, err := os.Stat(filepath.Join(roots[0], "go.mod")); err != nil {
		t.Fatalf("root %s has no go.mod: %v", roots[0], err)
	}

	compilerFiles, err := identityFiles(roots[0])
	if err != nil {
		t.Fatalf("identityFiles(%s): %v", roots[0], err)
	}

	// Named witnesses, one per selection rule, all in the real tree.
	for _, want := range []string{
		"go.mod",                       // module graph
		"internal/analysis/checker.go", // the analyzer, statically linked by the wrapper
		"internal/vm/vm.go",            // the VM, ditto
		"vmhost/vmhost.go",             // the embedding API the wrapper calls
		"internal/runners/identity.go", // this file's own package
		"std/std.go",                   // the embedding package
		"std/io.nomi",                  // an embedded asset, reachable no other way
		"rt/rt.go",                     // the runtime library, a package of this module
	} {
		if !containsString(compilerFiles, want) {
			t.Errorf("compiler identity does not cover %s — %d files selected under %s",
				want, len(compilerFiles), roots[0])
		}
	}

	// A _test.go file outside an embedding package must NOT be selected. There
	// are 585 of them in this tree and none can reach a wrapper binary, so
	// selecting them would relink 18 MB on every test edit. The exception is a
	// _test.go inside an embedding package's subtree — `std/std_test.go` really
	// is embedded content, because `//go:embed all:*` matches it.
	for _, rel := range compilerFiles {
		if !strings.HasSuffix(rel, "_test.go") {
			continue
		}
		dir := filepath.Dir(filepath.Join(roots[0], filepath.FromSlash(rel)))
		embeds, err := dirHasEmbeddingGoFile(dir)
		if err != nil {
			t.Fatalf("scanning %s: %v", dir, err)
		}
		if !embeds {
			t.Errorf("compiler identity selected the test file %s, which no wrapper "+
				"can link and whose package embeds nothing", rel)
			break
		}
	}
}

// TestIdentity_EveryEmbedDirectiveIsCovered is the self-maintaining half of the
// selector. `std/**` reaches a wrapper as embedded bytes and is
// invisible to a `*.go` rule, so the selector detects embedding packages instead
// of naming them. This test asserts the detection actually holds across the
// whole tree: add a `//go:embed` anywhere in either module and its assets are
// covered without anyone remembering to extend a list.
func TestIdentity_EveryEmbedDirectiveIsCovered(t *testing.T) {
	roots, err := compilerIdentityRoots()
	if err != nil {
		t.Fatalf("compilerIdentityRoots: %v", err)
	}
	for _, root := range roots {
		selected, err := identityFiles(root)
		if err != nil {
			t.Fatalf("identityFiles(%s): %v", root, err)
		}
		index := make(map[string]bool, len(selected))
		for _, rel := range selected {
			index[rel] = true
		}
		var embedDirs []string
		err = filepath.WalkDir(root, func(path string, d os.DirEntry, err error) error {
			if err != nil {
				return err
			}
			if d.IsDir() {
				if path != root && identitySkipDirs[d.Name()] {
					return filepath.SkipDir
				}
				return nil
			}
			if !strings.HasSuffix(d.Name(), ".go") || strings.HasSuffix(d.Name(), "_test.go") {
				return nil
			}
			has, err := fileHasEmbedDirective(path)
			if err != nil {
				return err
			}
			if has {
				embedDirs = append(embedDirs, filepath.Dir(path))
			}
			return nil
		})
		if err != nil {
			t.Fatalf("scanning %s for embed directives: %v", root, err)
		}
		for _, dir := range embedDirs {
			err := filepath.WalkDir(dir, func(path string, d os.DirEntry, err error) error {
				if err != nil {
					return err
				}
				if d.IsDir() {
					if path != dir && identitySkipDirs[d.Name()] {
						return filepath.SkipDir
					}
					return nil
				}
				if !d.Type().IsRegular() {
					return nil
				}
				rel, err := filepath.Rel(root, path)
				if err != nil {
					return err
				}
				if !index[filepath.ToSlash(rel)] {
					t.Errorf("%s carries a //go:embed directive but %s is not in the "+
						"compiler identity — an edit to it would serve a stale wrapper",
						dir, rel)
				}
				return nil
			})
			if err != nil {
				t.Fatalf("walking embed dir %s: %v", dir, err)
			}
		}
	}
}

func containsString(haystack []string, needle string) bool {
	for _, s := range haystack {
		if s == needle {
			return true
		}
	}
	return false
}

// dirHasEmbeddingGoFile reports whether dir, or any directory above it, holds a
// non-test Go file carrying a //go:embed directive — i.e. whether dir sits
// inside an embedded-asset subtree.
func dirHasEmbeddingGoFile(dir string) (bool, error) {
	for {
		entries, err := os.ReadDir(dir)
		if err != nil {
			return false, err
		}
		for _, e := range entries {
			if e.IsDir() || !strings.HasSuffix(e.Name(), ".go") || strings.HasSuffix(e.Name(), "_test.go") {
				continue
			}
			has, err := fileHasEmbedDirective(filepath.Join(dir, e.Name()))
			if err != nil {
				return false, err
			}
			if has {
				return true, nil
			}
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return false, nil
		}
		if _, err := os.Stat(filepath.Join(dir, "go.mod")); err == nil {
			return false, nil
		}
		dir = parent
	}
}

// TestIdentity_NomiScopeSplit is the discriminating test for the one place
// the two scopes differ. The compiler's `std/**.nomi` is embedded INTO the
// binary — changing `Float.pi` in `std/float.nomi` must not leave a warm
// cache printing the old number — so the
// compiler scope must select it. A project's `.nomi` is read at RUN time and
// must not be selected, or a neighbouring `//go:embed` in the user's Go would
// silently make every source edit cost an 18 MB relink.
//
// Both scopes still select the embedded ASSET, so this is not "the project
// scope ignores embeds".
func TestIdentity_NomiScopeSplit(t *testing.T) {
	root := t.TempDir()
	write := func(rel, content string) {
		t.Helper()
		path := filepath.Join(root, rel)
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatalf("mkdir for %s: %v", rel, err)
		}
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatalf("write %s: %v", rel, err)
		}
	}
	write("go.mod", "module scopesplit\n\ngo 1.26.3\n")
	write("pkg/embedder.go", "package pkg\n\nimport \"embed\"\n\n//go:embed *\nvar fs embed.FS\n")
	write("pkg/asset.txt", "an embedded asset\n")
	write("pkg/program.nomi", "fn main() end\n")

	compilerSel, err := identityFilesScoped(root, compilerTrees)
	if err != nil {
		t.Fatalf("identityFilesScoped(compiler): %v", err)
	}
	projectSel, err := identityFilesScoped(root, ProjectTrees)
	if err != nil {
		t.Fatalf("identityFilesScoped(project): %v", err)
	}

	if !slices.Contains(compilerSel, "pkg/program.nomi") {
		t.Errorf("the compiler scope dropped an embedded `.nomi`: %v\n"+
			"that is `std/**.nomi`, which is linked into the binary and was "+
			"measured changing a warm cache's answer", compilerSel)
	}
	if slices.Contains(projectSel, "pkg/program.nomi") {
		t.Errorf("the project scope swept in a `.nomi`: %v\n"+
			"project sources are excluded from the key on purpose", projectSel)
	}
	for _, scope := range []struct {
		name  string
		files []string
	}{{"compiler", compilerSel}, {"project", projectSel}} {
		if !slices.Contains(scope.files, "pkg/asset.txt") {
			t.Errorf("%s scope dropped the embedded asset: %v", scope.name, scope.files)
		}
		if !slices.Contains(scope.files, "pkg/embedder.go") {
			t.Errorf("%s scope dropped the embedding Go file: %v", scope.name, scope.files)
		}
	}
}

// TestIdentity_AMissingCompilerRootIsAnError: the compiler scope must not
// tolerate a root that is not there, unlike the project scope (internal/ffirun's
// TestLocalIdentity_AbsentReplaceTargetIsNotFatal). A missing compiler root
// would select nothing and produce a stable, meaningless identity.
func TestIdentity_AMissingCompilerRootIsAnError(t *testing.T) {
	if _, err := hashCompilerTrees([]string{filepath.Join(t.TempDir(), "ghost")}); err == nil {
		t.Error("the compiler scope accepted a missing root, which would hash to " +
			"a stable value no matter what the tree later contained")
	}
}
