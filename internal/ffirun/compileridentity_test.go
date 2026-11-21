package ffirun

import (
	"os"
	"testing"
)

// withCompilerIdentity substitutes a fixed compiler identity for the duration
// of the test. Two runs of `nomi` built from different source are two
// processes, which is why the production value is memoized and this seam
// exists: a test cannot rebuild itself mid-run.
func withCompilerIdentity(t *testing.T, id string) {
	t.Helper()
	prev := compilerIdentity
	t.Cleanup(func() { compilerIdentity = prev })
	compilerIdentity = func() (string, error) { return id, nil }
}

// TestCache_CompilerIdentityInvalidates checks the field that names the
// compiler in the cache key: the cached artifact is an ~18 MB wrapper BINARY
// linking `nomi/analysis` and the VM, so without it a warm cache would
// re-execute a binary built by a different compiler and report that
// compiler's answer.
func TestCache_CompilerIdentityInvalidates(t *testing.T) {
	identityInvalidates(t, func(id string) { withCompilerIdentity(t, id) })
}

// withGeneratorIdentity substitutes a fixed build identity for the `nomi`
// that writes the wrapper, as a binary built from other source has.
func withGeneratorIdentity(t *testing.T, id string) {
	t.Helper()
	prev := generatorIdentity
	t.Cleanup(func() { generatorIdentity = prev })
	generatorIdentity = func() string { return id }
}

// TestCache_GeneratorIdentityInvalidates checks the field that names the
// `nomi` that wrote the wrapper: two binaries built from different commits
// generate different adapters for one compiler tree (a register form and
// its row, or a boxed adapter beside it), so a wrapper one wrote must not
// be reused by the other.
func TestCache_GeneratorIdentityInvalidates(t *testing.T) {
	identityInvalidates(t, func(id string) { withGeneratorIdentity(t, id) })
}

// identityInvalidates drives the HIT/MISS mechanism of the cache key under
// the identity set substitutes, rather than inspecting the key. A sentinel
// is written at the cached wrapper binary's path; ensureWrapper removes that
// binary on any invalidation and leaves it untouched on a warm hit, so the
// sentinel's survival IS the hit/miss reading.
//
// Both directions are asserted, and the negative control is the load-bearing
// half: a key that changed on every invocation would pass the positive test
// while destroying the cache.
func identityInvalidates(t *testing.T, set func(id string)) {
	t.Setenv("NOMI_FFIRUN_CACHE_ROOT", t.TempDir())
	projectRoot := stageMinimalProject(t)
	cacheDir, err := cacheDirForProject(projectRoot)
	if err != nil {
		t.Fatalf("cacheDirForProject: %v", err)
	}
	discovered := makeDiscovered()
	requires := []string{"example.com/binding"}

	set("sha256:identity-A")
	if err := ensureWrapper(cacheDir, projectRoot, discovered, requires); err != nil {
		t.Fatalf("first ensureWrapper: %v", err)
	}

	sentinel := cachedWrapperBinaryPathForDir(cacheDir)
	writeSentinel := func() {
		t.Helper()
		if err := os.WriteFile(sentinel, []byte("wrapper built under identity A"), 0o755); err != nil {
			t.Fatalf("write sentinel wrapper binary: %v", err)
		}
	}
	sentinelSurvives := func() bool {
		t.Helper()
		_, err := os.Stat(sentinel)
		if err != nil && !os.IsNotExist(err) {
			t.Fatalf("stat sentinel: %v", err)
		}
		return err == nil
	}

	// Negative control FIRST: the same identity must still hit the cache.
	writeSentinel()
	if err := ensureWrapper(cacheDir, projectRoot, discovered, requires); err != nil {
		t.Fatalf("warm ensureWrapper: %v", err)
	}
	if !sentinelSurvives() {
		t.Fatal("cache MISSED for an unchanged identity: the cached wrapper binary " +
			"was discarded. A key that changes every invocation is worse than no " +
			"key at all, since every `nomi run` would relink an 18 MB binary.")
	}

	// Positive: a different identity must miss.
	set("sha256:identity-B")
	if err := ensureWrapper(cacheDir, projectRoot, discovered, requires); err != nil {
		t.Fatalf("ensureWrapper after the identity changed: %v", err)
	}
	if sentinelSurvives() {
		t.Fatal("cache HIT after the identity changed: the wrapper binary built " +
			"under the previous one survived and would be re-executed, so a fixed " +
			"compiler reports the old answer and a defective one reports the fix")
	}

	// And it settles: the new identity is recorded, so the next run hits again.
	writeSentinel()
	if err := ensureWrapper(cacheDir, projectRoot, discovered, requires); err != nil {
		t.Fatalf("ensureWrapper after re-record: %v", err)
	}
	if !sentinelSurvives() {
		t.Fatal("cache did not settle: the new identity was not recorded, " +
			"so every subsequent run misses")
	}
}
