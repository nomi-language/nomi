package tourgo_test

import (
	"bytes"
	"context"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/tourgo"
	"github.com/nomi-language/nomi/internal/tourgo/tourgogen"
	"github.com/nomi-language/nomi/vmhost"
	"golang.org/x/mod/module"
)

// runMarked loads a block as the tour's runner does (tourgo.Source, then
// vmhost.LoadMarked with MarkedHosts) and answers what it printed, its
// tests included, or the error the runner shows, and how many test cases
// passed.
func runMarked(t *testing.T, code string) (string, int, error) {
	t.Helper()
	src := tourgo.Source(code)
	hosts, err := tourgo.MarkedHosts(src)
	if err != nil {
		return "", 0, err
	}
	var out bytes.Buffer
	p, hasTests, err := vmhost.LoadMarked(src, t.TempDir(), vmhost.WithHosts(hosts), vmhost.WithErrorOutput(&out))
	if err != nil {
		return out.String(), 0, err
	}
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		return out.String(), 0, err
	}
	passed := 0
	if hasTests {
		for _, c := range p.Cases(&out, vmhost.TestOptions{}) {
			if c.Err != nil || c.Blocked != nil {
				return out.String(), passed, &caseFailure{name: c.Name, err: c.Err, blocked: c.Blocked, output: c.Output}
			}
			passed++
		}
	}
	return out.String(), passed, nil
}

type caseFailure struct {
	name    string
	err     error
	blocked []string
	output  string
}

func (c *caseFailure) Error() string {
	if c.err != nil {
		return c.name + ": " + vmhost.FormatFailure(c.err) + "\n" + c.output
	}
	return c.name + ": blocked: " + strings.Join(c.blocked, "; ")
}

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

// A block that imports a tour module runs with the module's sources and
// its Go side, with nothing in the block that names where they come from.
func TestSourceAttachesTheModulesABlockImports(t *testing.T) {
	src := tourgo.Source(firstQuery)
	if !strings.Contains(src, "// FILE: main.nomi\n") || !strings.Contains(src, "// FILE: "+tourgo.ModulesDir+"/sqlite/sqlite.nomi\n") ||
		strings.Contains(src, "sqlite_test.nomi") {
		t.Fatalf("the source with its modules:\n%s", src)
	}
	out, _, err := runMarked(t, firstQuery)
	if err != nil || out != "1: buy milk\n" {
		t.Fatalf("got %q, %v", out, err)
	}
	// A block that imports none is left as it is.
	plain := "import std/io\n\nfn main() {\n    io.print(\"sqlite\")\n}\n"
	if got := tourgo.Source(plain); got != plain {
		t.Fatalf("a block that imports no tour module changed:\n%s", got)
	}
}

// The tour module answers what the driver answers natively: its own test
// file, std/sql_testing's conformance suite and all, passes on it.
func TestTheSqliteModulePassesItsOwnTests(t *testing.T) {
	m := tourgo.Modules[0]
	text, err := fsRead(m, "sqlite_test.nomi")
	if err != nil {
		t.Fatal(err)
	}
	out, passed, err := runMarked(t, text)
	if err != nil {
		t.Fatalf("%v\n%s", err, out)
	}
	if want := strings.Count(text, "\ntest \""); passed != want || want == 0 {
		t.Fatalf("%d cases passed; sqlite_test.nomi has %d", passed, want)
	}
}

func fsRead(m tourgo.Module, name string) (string, error) {
	data, err := fs.ReadFile(m.Sources, name)
	return string(data), err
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
