package main

import (
	"path/filepath"
	"strings"
	"testing"
)

// stdDispatchSource implements std::testing::dispatch's Wraps, whose
// function has a type parameter of its own, and hands its implementor to
// the module's wrap_both, which calls the function on the value held as
// the interface. The module is lowered once for the process, kept in the
// std bundle and linked into the program, so the call is an ask the
// program takes from the kept lowering and serves to Twice.
const stdDispatchSource = `import
    std::io
    std::testing::dispatch.{self, Wraps}
end

struct Twice
    n: Int
end

impl Wraps for Twice
    fn wrap<T>(_twice: Twice, value: T) -> List<T>
        [value, value]
    end
end

fn main()
    w: Wraps = Twice{n: 2}
    io.print(Debug.inspect(dispatch.wrap_both(w)))
    io.print(Debug.inspect(Wraps.wrap(dispatch.single(), 3)))
end

test "a std call on a value held as the interface runs the program's implementor"
    w: Wraps = Twice{n: 2}
    assert dispatch.wrap_both(w) == ([1, 1], ["one", "one"])
end
`

// A std module's call of an interface function with type parameters of its
// own, on the program's implementor, runs every way a program runs: `nomi
// run` in a process that lowers the stdlib and caches its bundle, again
// after a body-only edit (the kept program relinked) in one that decodes
// the bundle, in one with no cache (the program lowers the listed modules
// itself), `nomi test` on a test that reaches the call, and the image
// `nomi build` writes, whose reach walk keeps the program's instance.
func TestStdDispatch_AStdAskRunsTheProgramsImplementorEveryWay(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; lowers the stdlib and builds a runner; -short")
	}
	cacheRoot := t.TempDir()
	env := append(buildEnv(cacheRoot), artifactCacheEnv(cacheRoot)...)
	env = append(env, "NOMI_DEBUG_STD_BUNDLE=1")
	dir := t.TempDir()
	entry := filepath.Join(dir, "main.nomi")
	const want = "([1, 1], [\"one\", \"one\"])\n[3]\n"
	check := func(what string, r observedRun, want string) {
		t.Helper()
		if r.exit != 0 || r.stdout != want {
			t.Fatalf("%s: exit %d, want 0 and\n%s\n%s", what, r.exit, want, r.transcript())
		}
		if strings.Contains(r.stderr, "std bundle:") {
			t.Fatalf("%s: the std bundle was not used:\n%s", what, r.stderr)
		}
	}

	mustWrite(t, entry, stdDispatchSource)
	check("nomi run, lowering the stdlib", runProcess(t, env, dir, "", nomiBin, "run", entry), want)

	edited := strings.Replace(stdDispatchSource, "Wraps.wrap(dispatch.single(), 3)", "Wraps.wrap(dispatch.single(), 4)", 1)
	mustWrite(t, entry, edited)
	check("nomi run after a body-only edit, from the cached bundle", runProcess(t, env, dir, "", nomiBin, "run", entry),
		strings.Replace(want, "[3]", "[4]", 1))
	mustWrite(t, entry, stdDispatchSource)

	off := append(append([]string(nil), env...), "NOMI_ARTIFACT_CACHE=off")
	check("nomi run with no cache", runProcess(t, off, dir, "", nomiBin, "run", entry), want)

	tested := runProcess(t, env, dir, "", nomiBin, "test", entry)
	if tested.exit != 0 || !strings.Contains(tested.stdout, "1 passed, 0 failed") {
		t.Fatalf("nomi test: exit %d\n%s", tested.exit, tested.transcript())
	}

	bin := exe(filepath.Join(t.TempDir(), "app"))
	if b := runProcess(t, env, dir, "", nomiBin, "build", entry, "-o", bin); b.exit != 0 {
		t.Fatalf("nomi build: exit %d\n%s", b.exit, b.transcript())
	}
	check("the built image", runProcess(t, env, dir, "", bin), want)
}
