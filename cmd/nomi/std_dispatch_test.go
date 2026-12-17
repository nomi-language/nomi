package main

import (
	"path/filepath"
	"strings"
	"testing"
)

// stdDispatchSource declares a driver of std::sql's Conn, whose
// transaction has a type parameter of its own, and hands it to
// std::sql::testing's conformance suite, which calls the function on the
// value held as the interface. The module is lowered once for the process,
// kept in the std bundle and linked into the program, so the calls are
// asks the program takes from the kept lowering and serves to Wrapped.
const stdDispatchSource = `import
    std::io
    std::sql.{self, Conn, Dialect, Row, Sql, Statement}
    std::sql::testing.{self, Fake}
    std::tasks.ActorOwner
end

struct Wrapped
    inner: Conn
end

impl Conn for Wrapped
    fn query(conn: Wrapped, statement: Statement) -> Result<List<Row>, sql.Error>
        Conn.query(conn.inner, statement)
    end

    fn each_row(conn: Wrapped, statement: Statement, f: (Row) -> Bool) -> Result<Unit, sql.Error>
        Conn.each_row(conn.inner, statement, f)
    end

    fn exec(conn: Wrapped, statement: Statement) -> Result<Int, sql.Error>
        Conn.exec(conn.inner, statement)
    end

    fn transaction<T>(conn: Wrapped, body: (Conn) -> Result<T, sql.Error>) -> Result<T, sql.Error>
        Conn.transaction(conn.inner, fn tx -> body(Wrapped{inner: tx}))
    end

    fn ping(conn: Wrapped) -> Result<Unit, sql.Error>
        Conn.ping(conn.inner)
    end

    fn dialect(conn: Wrapped) -> Dialect
        Conn.dialect(conn.inner)
    end

    fn close(conn: Wrapped) -> Result<Unit, sql.Error>
        Conn.close(conn.inner)
    end
end

fn opened(owner: ActorOwner) -> Result<Wrapped, sql.Error>
    Ok(Wrapped{inner: Fake.new(owner, answer: testing.conformance_answer)})
end

fn main()
    concurrent scope
        io.print(Debug.inspect(testing.conformance(fn -> opened(scope))))

        io.print(
            Debug.inspect(
                Conn.transaction(Fake.new(scope), fn tx -> Conn.exec(tx, Sql"DELETE FROM t"))
            )
        )

        w: Conn = Wrapped{inner: Fake.new(scope)}
        io.print(Debug.inspect(Conn.transaction(w, fn _ -> Ok(4.5))))
    end
end

test "a std call on a value held as the interface runs the program's implementor"
    failures =
        concurrent scope
            testing.conformance(fn -> opened(scope))
        end

    assert failures == []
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
	const want = "[]\nOk(0)\nOk(4.5)\n"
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

	edited := strings.Replace(stdDispatchSource, "Ok(4.5)", "Ok(5.5)", 1)
	mustWrite(t, entry, edited)
	check("nomi run after a body-only edit, from the cached bundle", runProcess(t, env, dir, "", nomiBin, "run", entry),
		strings.Replace(want, "Ok(4.5)", "Ok(5.5)", 1))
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
