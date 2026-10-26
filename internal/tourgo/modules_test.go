package tourgo_test

import (
	"bytes"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/tourgo"
	"github.com/nomi-language/nomi/internal/tourgo/tourgogen"
	"golang.org/x/mod/module"
)

const firstQuery = `import {
    std/io
    std/sql.{self, Conn, Error, Row, Sql}
    sqlite
}

fn main() -> Result<Unit, Error> {
    sql.with_connection(sqlite.memory, fn db -> {
        _ = try Conn.exec(db, Sql"CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL)")
        _ = try Conn.exec(db, Sql"INSERT INTO notes (body) VALUES (${"buy milk"})")
        rows = try Conn.query(db, Sql"SELECT id, body FROM notes ORDER BY id")
        lines = try (rows |> Iter.map(note_line) |> Result.collect())
        Iter.each(lines, io.print)
        Ok(Unit)
    })
}

fn note_line(row: Row) -> Result<String, Error> {
    id = try Row.get<Int>(row, "id")
    body = try Row.get<String>(row, "body")
    Ok("${id}: ${body}")
}
`

// A block that imports a tour module gets the module's files attached,
// with nothing in the block that names where they come from, and a block
// that imports none is left as it is. Outside the browser the module's Go
// side is not linked, so Unlinked names it there: the doctests compile such
// a block, and the staged wasm runs it (vmhost's TestTourWasm).
func TestSourceAttachesTheModulesABlockImports(t *testing.T) {
	src := tourgo.Source(firstQuery)
	if !strings.Contains(src, "// FILE: main.nomi\n") || !strings.Contains(src, "// FILE: "+tourgo.ModulesDir+"/sqlite/sqlite.nomi\n") ||
		!strings.Contains(src, "replace github.com/nomi-language/sql/sqlite => ./"+tourgo.ModulesDir+"/sqlite\n") ||
		strings.Contains(src, "sqlite_test.nomi") {
		t.Fatalf("the source with its modules:\n%s", src)
	}
	if got := tourgo.Imported(firstQuery); strings.Join(got, ",") != "sqlite" {
		t.Fatalf("Imported: %q", got)
	}
	if got := tourgo.Unlinked(firstQuery); strings.Join(got, ",") != "sqlite" {
		t.Fatalf("Unlinked outside the browser: %q", got)
	}
	plain := "import std/io\n\nfn main() {\n    io.print(\"sqlite\")\n}\n"
	if got := tourgo.Source(plain); got != plain || len(tourgo.Unlinked(plain)) != 0 {
		t.Fatalf("a block that imports no tour module changed:\n%s", got)
	}
}

// TestTourModulesAreTheirUpstream holds each tour module's copy in this
// tree to the module's files at the version its UPSTREAM names, read from
// the Go module cache (`go mod download <path>@<version>` puts it there).
// A copy edited by hand, or a module synced without its version, fails.
func TestTourModulesAreTheirUpstream(t *testing.T) {
	for _, m := range tourgo.Modules {
		t.Run(m.Name, func(t *testing.T) {
			dir := filepath.Join(root, tourgogen.ModuleDir(m))
			upstream, err := os.ReadFile(filepath.Join(dir, "UPSTREAM"))
			if err != nil {
				t.Fatal(err)
			}
			path, version, ok := strings.Cut(strings.TrimSpace(string(upstream)), " ")
			if !ok || path != m.Path {
				t.Fatalf("%s/UPSTREAM is %q; want %q and a version", dir, upstream, m.Path)
			}
			escPath, err := module.EscapePath(path)
			if err != nil {
				t.Fatal(err)
			}
			escVersion, err := module.EscapeVersion(version)
			if err != nil {
				t.Fatal(err)
			}
			cache, err := exec.Command("go", "env", "GOMODCACHE").Output()
			if err != nil {
				t.Fatal(err)
			}
			src := filepath.Join(strings.TrimSpace(string(cache)), escPath+"@"+escVersion)
			if _, err := os.Stat(src); err != nil {
				t.Skipf("%s@%s is not in the Go module cache; `go mod download %s@%s` puts it there", path, version, path, version)
			}
			want, err := tourgogen.ModuleFiles(src)
			if err != nil {
				t.Fatal(err)
			}
			got, err := tourgogen.CopiedFiles(dir)
			if err != nil {
				t.Fatal(err)
			}
			if strings.Join(got, "\n") != strings.Join(want, "\n") {
				t.Fatalf("the copy holds\n%s\nand %s@%s\n%s\nrun internal/tourgo/modsync",
					strings.Join(got, "\n"), path, version, strings.Join(want, "\n"))
			}
			for _, rel := range want {
				a, _ := os.ReadFile(filepath.Join(dir, filepath.FromSlash(tourgogen.CopyPath(rel))))
				b, _ := os.ReadFile(filepath.Join(src, rel))
				if !bytes.Equal(a, b) {
					t.Errorf("%s differs from %s@%s's; run internal/tourgo/modsync", rel, path, version)
				}
			}
		})
	}
}
