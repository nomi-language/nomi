package tourpackages_test

import (
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/pkgcache"
	"github.com/nomi-language/nomi/internal/tourpackages"
)

const root = "../.."

const firstQuery = `import
    std::io
    std::sql.{self, Conn, Error, Row, Sql}
    sqlite
end

fn main() -> Result<Unit, Error>
    concurrent scope
        db = try sqlite.memory(scope)
        defer sql.close_quietly(db)

        _ = try Conn.exec(db, Sql"CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL)")
        _ = try Conn.exec(db, Sql"INSERT INTO notes (body) VALUES (${"buy milk"})")
        rows = try Conn.query(db, Sql"SELECT id, body FROM notes ORDER BY id")
        lines = try (rows |> Iter.map(note_line) |> Result.collect())
        Iter.each(lines, io.print)
        Ok(Unit)
    end
end

fn note_line(row: Row) -> Result<String, Error>
    id = try Row.get<Int>(row, "id")
    body = try Row.get<String>(row, "body")
    Ok("${id}: ${body}")
end
`

// manifest is a block's nomi.toml section for a package named app whose
// [dependencies] are entries.
func manifest(entries ...string) string {
	return "// FILE: nomi.toml\n[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\n" + strings.Join(entries, "\n") + "\n"
}

// attached is the paths of the files src gains under PackagesDir, in order.
func attached(t *testing.T, src, got string) []string {
	t.Helper()
	if !strings.HasPrefix(got, src) {
		t.Fatalf("the block's own text changed:\n%s", got)
	}
	var paths []string
	for _, line := range strings.Split(strings.TrimPrefix(got, src), "\n") {
		if name, ok := strings.CutPrefix(line, "// FILE: "+tourpackages.PackagesDir+"/"); ok {
			if dir, _, _ := strings.Cut(name, "/"); len(paths) == 0 || paths[len(paths)-1] != dir {
				paths = append(paths, dir)
			}
		} else if strings.HasPrefix(line, "// FILE: ") {
			t.Fatalf("Source added %s, which is no tour package's", line)
		}
	}
	return paths
}

// An entry whose dir is a tour package's directory gets that package's
// files there, and the tour packages it names, with the block's own text
// as it was: what the reader's nomi.toml tab says is what the loader reads.
func TestSource_AnEntryOfAPackagesDirectoryAttachesIt(t *testing.T) {
	src := "// FILE: main.nomi\n" + firstQuery + "\n" + manifest(tourpackages.Entry("sqlite"), tourpackages.Entry("sqlkit"))
	got, err := tourpackages.Source(src)
	if err != nil {
		t.Fatal(err)
	}
	if dirs := attached(t, src, got); strings.Join(dirs, " ") != "postgres sqlite migrate sqlkit" {
		t.Errorf("attached %q, want sqlkit, sqlite and the packages sqlkit names", dirs)
	}
	if !strings.Contains(got, "// FILE: "+tourpackages.PackagesDir+"/sqlite/sqlite.nomi\n") || strings.Contains(got, "sqlite_test.nomi") {
		t.Errorf("the driver's files, its tests left out:\n%s", got)
	}
	if tourpackages.Entry("play") != `play = { dir = "tour_packages/play" }` {
		t.Errorf("Entry(play) = %s", tourpackages.Entry("play"))
	}
}

// A tour package that names another by a path through lib/ names it, as
// placed, by the directory beside its own.
func TestSource_APlacedPackageNamesItsNeighbors(t *testing.T) {
	src := "// FILE: main.nomi\nimport sqlitejobs\n\n" + manifest(tourpackages.Entry("sqlitejobs"))
	got, err := tourpackages.Source(src)
	if err != nil {
		t.Fatal(err)
	}
	if dirs := attached(t, src, got); strings.Join(dirs, " ") != "sqlite sqlitejobs" {
		t.Errorf("attached %q, want sqlitejobs and the driver it names", dirs)
	}
	if !strings.Contains(got, "\nsqlite = { dir = \"../sqlite\" }\n") || strings.Contains(got, "../../sql") {
		t.Error("sqlitejobs' nomi.toml does not name the driver beside it")
	}
}

// A dir entry that names anywhere else is a package of the block's own,
// which Source leaves alone, beside an entry of a tour package's directory;
// an entry in a package of the block's own names a tour package from its
// directory; and a block that names no tour package is left as it is.
func TestSource_TheBlocksOwnPackagesAreLeftAlone(t *testing.T) {
	own := "// FILE: app/main.nomi\nimport shared\n\nfn main()\n    shared.hello()\nend\n\n" +
		"// FILE: app/nomi.toml\n[package]\nname = \"app\"\n\n[dependencies]\nshared = { dir = \"../shared\" }\n\n" +
		"// FILE: shared/shared.nomi\npub fn hello()\n    Unit\nend\n\n" +
		"// FILE: shared/nomi.toml\n[package]\nname = \"shared\"\n"
	if got, err := tourpackages.Source(own); err != nil || got != own {
		t.Errorf("a block of sibling projects changed (error %v):\n%s", err, got)
	}
	both := strings.Replace(own, "import shared\n", "import\n    play\n    shared\nend\n", 1)
	both = strings.Replace(both, "shared = { dir = \"../shared\" }\n", "play = { dir = \"../"+tourpackages.PackagesDir+"/play\" }\nshared = { dir = \"../shared\" }\n", 1)
	got, err := tourpackages.Source(both)
	if err != nil {
		t.Fatal(err)
	}
	if dirs := attached(t, both, got); strings.Join(dirs, " ") != "play" {
		t.Errorf("a block with its own package and play attached %q, want play", dirs)
	}
	plain := "import std::io\n\nfn main()\n    io.print(\"sqlite\")\nend\n"
	if got, err := tourpackages.Source(plain); err != nil || got != plain {
		t.Errorf("a block that imports no tour package changed (error %v):\n%s", err, got)
	}
	if got := tourpackages.Imported(firstQuery); strings.Join(got, ",") != "sqlite" {
		t.Errorf("Imported: %q", got)
	}
}

// A block that imports a tour package its nomi.toml names no entry for is
// refused, where it imports it, with the lines that name it: a block of
// the beginners' book that imports play as any other.
func TestSource_AnImportWithNoEntryIsRefused(t *testing.T) {
	_, err := tourpackages.Source(firstQuery)
	want := "main.nomi:4:5: no nomi.toml of this example names the package sqlite in its [dependencies]\n" +
		"main.nomi:4:5: help: add a nomi.toml that names it, a section `// FILE: nomi.toml` holding:\n" +
		"[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\n" + tourpackages.Entry("sqlite")
	if err == nil || err.Error() != want {
		t.Errorf("a single-file block that imports sqlite: %v\nwant:\n%s", err, want)
	}
	// One entry of two: the other is still refused, under the table.
	src := "// FILE: main.nomi\n" + firstQuery + "import sqlkit\n\n" + manifest(tourpackages.Entry("sqlite"))
	_, err = tourpackages.Source(src)
	want = "main.nomi:26:8: no nomi.toml of this example names the package sqlkit in its [dependencies]\n" +
		"main.nomi:26:8: help: add to the [dependencies] of nomi.toml:\n" + tourpackages.Entry("sqlkit")
	if err == nil || err.Error() != want {
		t.Errorf("a block that names sqlite and imports sqlkit: %v\nwant:\n%s", err, want)
	}

	picture := "import play\n\nfn main()\n    play.game(start, update, view)\nend\n"
	_, err = tourpackages.Source(picture)
	want = "main.nomi:1:8: no nomi.toml of this example names the package play in its [dependencies]\n" +
		"main.nomi:1:8: help: add a nomi.toml that names it, a section `// FILE: nomi.toml` holding:\n" +
		"[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[dependencies]\n" + tourpackages.Entry("play")
	if err == nil || err.Error() != want {
		t.Errorf("a single-file block that imports play: %v\nwant:\n%s", err, want)
	}
}

// TestPackagesAreTheirManifests holds each of tourpackages.Packages to the
// nomi.toml in its directory: its name, and the tour packages that file
// names by their directories, which Source attaches with it.
func TestPackagesAreTheirManifests(t *testing.T) {
	for _, m := range tourpackages.Packages {
		dir := filepath.Join(root, m.Dir)
		mf, err := pkgcache.ReadManifest(dir)
		if err != nil || mf == nil {
			t.Fatalf("%s/nomi.toml: %v", m.Dir, err)
		}
		if mf.Name != m.Name {
			t.Errorf("%s/nomi.toml is package %s; tourpackages.Packages says %s", m.Dir, mf.Name, m.Name)
		}
		var requires []string
		for _, r := range mf.Requires {
			for _, other := range tourpackages.Packages {
				if r.Dir != "" && r.LocalDir(dir) == filepath.Join(root, other.Dir) {
					requires = append(requires, other.Name)
				}
			}
		}

		if strings.Join(requires, " ") != strings.Join(m.Requires, " ") {
			t.Errorf("%s/nomi.toml names the tour packages %q; tourpackages.Packages says %q", m.Dir, requires, m.Requires)
		}
	}
}
