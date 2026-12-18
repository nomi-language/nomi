package irbuild

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/vm"
)

// stdDispatchProgram declares a driver of std::sql's Conn, whose
// transaction has a type parameter of its own, and hands it to
// std::sql::testing's conformance suite, which calls the function on the
// value held as the interface at the types its rules name. It also calls
// the function on the module's own Fake and on its own driver at a type
// the module never names.
const stdDispatchProgram = `import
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
`

// A std module lowered once for the process asks for every implementor's
// instance of a dispatched function in its bodies, which a program that
// links the module does not lower again. The program takes the asks from
// the kept lowering and serves them to its own implementors, so the
// conformance suite runs the program's Wrapped. Lowered with the program (own) it is served as
// any ask the program makes.
func TestDispatchInst_AStdModulesAskReachesTheProgramsImplementor(t *testing.T) {
	const want = "[]\nOk(0)\nOk(4.5)\n"
	for _, own := range []bool{false, true} {
		p, err := AnalyzeSource("dispatch", stdDispatchProgram)
		if err != nil {
			t.Fatalf("the front end rejects the program: %v", err)
		}
		p.noLinkStd = own
		// The refusal names each block's withheld generic function, which
		// only its instances run.
		res, _, err := GenerateIR(p)
		if err != nil {
			t.Fatal(err)
		}
		linked := false
		for _, m := range res.linkedMods {
			linked = linked || strings.HasSuffix(filepath.ToSlash(m.Name()), "sql/testing.nomi")
		}
		if linked == own {
			t.Fatalf("own %t: the program links the kept lowering of std/sql/testing: %t", own, linked)
		}
		var out bytes.Buffer
		mods := res.IRModules()
		if _, err := vm.NewProgram(mods[0], mods, &out).Run("main"); err != nil {
			t.Fatalf("own %t: run: %v\n%s", own, err, out.String())
		}
		if out.String() != want {
			t.Errorf("own %t: the program printed\n%s\nwant\n%s", own, out.String(), want)
		}
	}
}

// The asks of std::sql::testing's conformance suite reach an implementor
// in another file of the program however the program is lowered and
// linked: whole, through objects encoded apart and linked by name, and
// each file lowered on its own (LowerFile) against the kept objects of the
// others, with no miss, so the file that declares the implementor serves
// the kept lowering's asks itself and the entry finds the instances in its
// object.
func TestDispatchInst_AStdModulesAskReachesAnImplementorInAFileLoweredOnItsOwn(t *testing.T) {
	dir := t.TempDir()
	files := map[string]string{
		"main.nomi": `import
    std::io
    std::sql
    std::sql::testing.{self, Fake}
    std::tasks.ActorOwner
    wrapped.Wrapped
end

fn opened(owner: ActorOwner) -> Result<Wrapped, sql.Error>
    Ok(Wrapped{inner: Fake.new(owner, answer: testing.conformance_answer)})
end

fn main()
    concurrent scope
        io.print(Debug.inspect(testing.conformance(fn -> opened(scope))))
    end
end
`,
		"wrapped.nomi": `import std::sql.{self, Conn, Dialect, Row, Statement}

pub struct Wrapped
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
`,
	}
	for name, src := range files {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	const want = "[]\n"
	entry := filepath.Join(dir, "main.nomi")
	run := func(what string, res *Result) {
		t.Helper()
		var out bytes.Buffer
		mods := res.IRModules()
		if _, err := vm.NewProgram(mods[0], mods, &out).Run("main"); err != nil {
			t.Fatalf("%s: run: %v\n%s", what, err, out.String())
		}
		if out.String() != want {
			t.Errorf("%s: the program printed\n%s\nwant\n%s", what, out.String(), want)
		}
	}
	fe := frontend.New(frontend.Config{})
	proj, err := fe.CheckFile(entry, frontend.Mode{})
	if err != nil {
		t.Fatalf("the front end rejects the program: %v", err)
	}
	res, _, err := GenerateIR(fileProgram(entry, proj, false))
	if err != nil {
		t.Fatal(err)
	}
	run("whole", res)
	func() {
		defer LinkThroughObjects()()
		res, _, err := GenerateIR(fileProgram(entry, proj, false))
		if err != nil {
			t.Fatal(err)
		}
		run("through objects", res)
	}()
	kept, err := res.Keep()
	if err != nil {
		t.Fatal(err)
	}
	if kept, err = DecodeKeptLowering(kept.Encode()); err != nil {
		t.Fatal(err)
	}
	pi := fe.Interfaces()
	for _, key := range pi.Keys() {
		path := filepath.Join(dir, filepath.FromSlash(key)+".nomi")
		res, err := LowerFile(FileProgram(pi.Check(key), key, path, dir, false), kept, false)
		if err != nil {
			t.Fatalf("%s does not lower on its own: %v", key, err)
		}
		run(key+" lowered on its own", res)
	}
}
