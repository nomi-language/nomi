package hoverdoc

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A package's line names its nomi.toml entry as the entry writes it: the
// directory of a dir entry, the repository with its subdirectory and the
// version of a release entry.
func TestHover_PackageLineNamesTheEntry(t *testing.T) {
	cases := []struct {
		name string
		p    analysis.ImportedPackage
		want string
	}{
		{"a dir entry", analysis.ImportedPackage{Name: "play", Entry: analysis.PackageEntry{Dir: "tour_packages/play"}},
			"package `play`, from `tour_packages/play` (nomi.toml)"},
		{"a release entry", analysis.ImportedPackage{Name: "sqlite", Entry: analysis.PackageEntry{Repo: "github.com/nomi-language/nomi", Subdir: "lib/sql/sqlite", Version: "v0.0.1"}},
			"package `sqlite`, from `github.com/nomi-language/nomi/lib/sql/sqlite` at `v0.0.1` (nomi.toml)"},
		{"a repository's root", analysis.ImportedPackage{Name: "util", Entry: analysis.PackageEntry{Repo: "github.com/someone/util", Version: "v1.2.0"}},
			"package `util`, from `github.com/someone/util` at `v1.2.0` (nomi.toml)"},
		{"std", analysis.ImportedPackage{Name: "std", Std: true}, "package `std`, the standard library"},
		{"the file's own", analysis.ImportedPackage{Name: "app", Own: true}, "package `app`, the package this file is in"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := packageLine(&tc.p); got != tc.want {
				t.Errorf("packageLine = %q, want %q", got, tc.want)
			}
		})
	}
}
