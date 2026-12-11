package analysis_test

import (
	"fmt"
	"os"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/std"
)

// An import whose path names no file is an error at the path, saying which
// file was looked for and where. The forms below all slipped through the
// front end once, leaving `nomi run` to stop at a BLOCKED line from the
// lowering.
func TestMissingImport_IsAnErrorAtThePath(t *testing.T) {
	utils := "pub fn greet() -> Int\n    1\nend\n"
	cases := []struct {
		name     string
		entry    string
		siblings map[string]string
		want     string // "line:col-endcol: message[; hint]"
	}{
		{
			name:  "file API import",
			entry: "import lib\n\nfn main()\n    lib.greet()\nend\n",
			want:  "1:8-11: no module `lib`: no file lib.nomi in this file's directory",
		},
		{
			name:  "unused file API import",
			entry: "import lib\n\nfn main() end\n",
			want:  "1:8-11: no module `lib`: no file lib.nomi in this file's directory",
		},
		{
			name:  "selected item",
			entry: "import lib.Thing\n\nfn main()\n    _ = Thing.new()\nend\n",
			want:  "1:8-11: no module `lib`: no file lib.nomi in this file's directory",
		},
		{
			name:  "brace selector",
			entry: "import lib.{a, b}\n\nfn main()\n    a()\n    b()\nend\n",
			want:  "1:8-11: no module `lib`: no file lib.nomi in this file's directory",
		},
		{
			name:  "owner selector",
			entry: "import shape.Shape.{Circle}\n\nfn main()\n    _ = Circle(1.0)\nend\n",
			want:  "1:8-13: no module `shape`: no file shape.nomi in this file's directory",
		},
		{
			name:  "nested path",
			entry: "import tools::lib\n\nfn main()\n    lib.greet()\nend\n",
			want:  "1:8-18: no module `tools::lib`: no file lib.nomi in tools/",
		},
		{
			// utils.nomi exists, but the `/` makes `inner` a file, not
			// an owner inside utils.nomi.
			name:     "missing file under an existing one",
			entry:    "import utils::inner.Thing\n\nfn main()\n    _ = Thing.new()\nend\n",
			siblings: map[string]string{"utils": utils},
			want:     "1:8-20: no module `utils::inner`: no file inner.nomi in utils/",
		},
		{
			name:     "misspelled sibling",
			entry:    "import utlis\n\nfn main()\n    utlis.greet()\nend\n",
			siblings: map[string]string{"utils": utils},
			want:     "1:8-13: no module `utlis`: no file utlis.nomi in this file's directory; did you mean 'utils'?",
		},
		{
			name:     "misspelled sibling in a selector",
			entry:    "import utlis.greet\n\nfn main()\n    greet()\nend\n",
			siblings: map[string]string{"utils": utils},
			want:     "1:8-13: no module `utlis`: no file utlis.nomi in this file's directory; did you mean 'utils'?",
		},
		{
			name:     "names selected from a directory",
			entry:    "import sub.greet\n\nfn main()\n    greet()\nend\n",
			siblings: map[string]string{"sub/helper": utils},
			want:     "1:8-11: no module `sub`: no file sub.nomi in this file's directory; `sub` is a directory; import a file in it, such as `sub::helper`",
		},
		{
			name:  "nested import",
			entry: "fn main()\n    import lib.greet\n\n    greet()\nend\n",
			want:  "2:12-15: no module `lib`: no file lib.nomi in this file's directory",
		},
		{
			name:  "standard library module",
			entry: "import std::nosuchmodule\n\nfn main()\n    nosuchmodule.x()\nend\n",
			want:  "1:8-25: no module `std::nosuchmodule`: the standard library has no nosuchmodule.nomi",
		},
		{
			name:  "misspelled standard library module",
			entry: "import std::lsits\n\nfn main()\n    lsits.x()\nend\n",
			want:  "1:8-18: no module `std::lsits`: the standard library has no lsits.nomi; did you mean 'std::lists'?",
		},
		{
			name:  "misspelled nested standard library module",
			entry: "import std::storage_testing\n\nfn main()\n    storage_testing.x()\nend\n",
			want:  "1:8-28: no module `std::storage_testing`: the standard library has no storage_testing.nomi; did you mean 'std::storage::testing'?",
		},
		{
			name:  "an internal standard library module is never suggested",
			entry: "import std::fs_host\n\nfn main()\n    fs_host.x()\nend\n",
			want:  "1:8-20: no module `std::fs_host`: the standard library has no fs_host.nomi",
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			errs := buildProjectExpectingErrors(t, tc.entry, tc.siblings)
			var got []string
			for _, e := range errs {
				if !strings.HasPrefix(e.Message, "no module") {
					continue
				}
				s := fmt.Sprintf("%d:%d-%d: %s", e.Line, e.Col, e.EndCol, e.Message)
				if len(e.Hints) > 0 {
					s += "; " + strings.Join(e.Hints, "; ")
				}
				got = append(got, s)
			}
			if len(got) == 0 {
				t.Fatalf("the front end admits the import; errors: %v", errs)
			}
			if len(got) != 1 || got[0] != tc.want {
				t.Errorf("got\n  %s\nwant\n  %s", strings.Join(got, "\n  "), tc.want)
			}
		})
	}
}

// An import into another module names that module and the file it lacks,
// with the module's file the path misspells.
func TestMissingImport_CrossPackage(t *testing.T) {
	todoMain := "import stringkit::pda.pad_left\n\nfn main()\n  _ = pad_left(\"hi\")\nend\n"
	todoRoot, _, entryPath := writeTwoPackageExample(t, todoMain, "pub fn pad_left(s: String) -> String\n  s\nend\n", nil)
	data, _ := os.ReadFile(entryPath)
	entryNodes, _ := parser.ParseWithRecovery(lexer.Lex(string(data)))
	lib := loadStd()
	fa := analysis.BuildProject(entryNodes, lib.Primitives, lib.Modules, lib.Files, todoRoot, std.MakeLoader())
	want := "1:8-22: no module `stringkit::pda`: package `stringkit` has no file pda.nomi; did you mean 'stringkit::pad'?"
	var got []string
	for _, e := range fa.TypeErrors {
		s := fmt.Sprintf("%d:%d-%d: %s", e.Line, e.Col, e.EndCol, e.Message)
		if len(e.Hints) > 0 {
			s += "; " + strings.Join(e.Hints, "; ")
		}
		got = append(got, s)
	}
	if len(got) == 0 {
		t.Fatal("the front end admits the import")
	}
	if strings.Join(got, "\n") != want {
		t.Errorf("got\n  %s\nwant\n  %s", strings.Join(got, "\n  "), want)
	}
}

// A missing import's error stands alone: the names it would have bound are
// still bound, so their uses report nothing more.
func TestMissingImport_ReportsNothingElse(t *testing.T) {
	errs := buildProjectExpectingErrors(t, "import lib.{a, b}\n\nfn main()\n    a()\n    b()\nend\n", nil)
	if len(errs) != 1 {
		t.Fatalf("want the one missing-module error, got %d: %v", len(errs), errs)
	}
}

// A name missing from a module that exists is an error at the name, and the
// module is spelled as it is imported.
func TestMissingImport_NameInAnExistingModule(t *testing.T) {
	cases := []struct {
		entry, want string
	}{
		{"import std::io.nosuchname\n\nfn main()\n    nosuchname()\nend\n", "1:16: file 'std::io' has no exported name 'nosuchname'"},
		{"import utils.gret\n\nfn main()\n    gret()\nend\n", "1:14: file 'utils' has no exported name 'gret'"},
	}
	for _, tc := range cases {
		errs := buildProjectExpectingErrors(t, tc.entry, map[string]string{"utils": "pub fn greet() end\n"})
		found := false
		for _, e := range errs {
			if strings.HasPrefix(e.Message, "no module") {
				t.Errorf("%q: the module exists, but: %s", tc.entry, e.Message)
			}
			if fmt.Sprintf("%d:%d: %s", e.Line, e.Col, e.Message) == tc.want {
				found = true
			}
		}
		if !found {
			t.Errorf("%q: want %q, got %v", tc.entry, tc.want, errs)
		}
	}
}

// Imports of files that exist stay accepted, in every form, including an
// import cycle and a nested path.
func TestMissingImport_PresentModulesStayAccepted(t *testing.T) {
	siblings := map[string]string{
		"utils":       "import tools::shape\n\npub fn greet() -> Int\n    shape.area()\nend\n",
		"tools/shape": "import utils\n\npub enum Shape\n    Circle(Float)\nend\n\npub fn area() -> Int\n    1\nend\n\npub fn twice() -> Int\n    utils.greet() + 1\nend\n",
	}
	entry := "import\n    std::io\n    tools::shape.Shape.{Circle}\n    utils\n    utils.greet\nend\n\nfn main()\n    _ = Circle(1.0)\n    io.print(Int.to_string(utils.greet() + greet()))\nend\n"
	errs := buildProjectExpectingErrors(t, entry, siblings)
	for _, e := range errs {
		if e.Code == analysis.UnusedBindingCode {
			continue
		}
		t.Errorf("unexpected error: %d:%d: %s", e.Line, e.Col, e.Message)
	}
}

// A module's short name alone is a directory, not a file, so an import whose
// file part is only that name imports nothing. `std.io` selects `io` from a
// file `std`; it once bound `io` (or its alias) to nothing, and every call
// through it reached the IR builder with no type. The hint spells the file
// import when the selected name is a file in the module.
func TestMissingImport_PackageRootIsNotAFile(t *testing.T) {
	const msg = "`std` is a package, not a file; an import names a file in it"
	cases := []struct {
		name, entry, want string
	}{
		{
			name:  "aliased selector",
			entry: "import std.io as console\n\nfn main()\n    console.print(\"hi\")\nend\n",
			want:  "1:8-11: " + msg + "; did you mean try `import std::io as console`",
		},
		{
			name:  "aliased selector in a block",
			entry: "import\n    std.io as console\nend\n\nfn main()\n    console.print(\"hi\")\nend\n",
			want:  "2:5-8: " + msg + "; did you mean try `import std::io as console`",
		},
		{
			name:  "selector",
			entry: "import std.io\n\nfn main()\n    io.print(\"hi\")\nend\n",
			want:  "1:8-11: " + msg + "; did you mean try `import std::io`",
		},
		{
			name:  "brace selector",
			entry: "import std.{io}\n\nfn main()\n    io.print(\"hi\")\nend\n",
			want:  "1:8-11: " + msg + "; did you mean try `import std::io`",
		},
		{
			name:  "selector that is no std file",
			entry: "import std.nosuchfile\n\nfn main()\n    nosuchfile.x()\nend\n",
			want:  "1:8-11: " + msg + "; import a file in it, such as `std::io`",
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			errs := buildProjectExpectingErrors(t, tc.entry, nil)
			var got []string
			for _, e := range errs {
				s := fmt.Sprintf("%d:%d-%d: %s", e.Line, e.Col, e.EndCol, e.Message)
				if len(e.Hints) > 0 {
					s += "; " + strings.Join(e.Hints, "; ")
				}
				got = append(got, s)
			}
			if len(got) == 0 {
				t.Fatal("the front end admits the import")
			}
			if len(got) != 1 || got[0] != tc.want {
				t.Errorf("got\n  %s\nwant\n  %s", strings.Join(got, "\n  "), tc.want)
			}
		})
	}
}

// Another module's short name alone is the same error, naming that module.
func TestMissingImport_CrossPackageRootIsNotAFile(t *testing.T) {
	todoMain := "import stringkit.pad\n\nfn main()\n  _ = pad.pad_left(\"hi\")\nend\n"
	todoRoot, _, entryPath := writeTwoPackageExample(t, todoMain, "pub fn pad_left(s: String) -> String\n  s\nend\n", nil)
	data, _ := os.ReadFile(entryPath)
	entryNodes, _ := parser.ParseWithRecovery(lexer.Lex(string(data)))
	lib := loadStd()
	fa := analysis.BuildProject(entryNodes, lib.Primitives, lib.Modules, lib.Files, todoRoot, std.MakeLoader())
	want := "1:8-17: `stringkit` is a package, not a file; an import names a file in it; did you mean `import stringkit::pad`?"
	var got []string
	for _, e := range fa.TypeErrors {
		s := fmt.Sprintf("%d:%d-%d: %s", e.Line, e.Col, e.EndCol, e.Message)
		if len(e.Hints) > 0 {
			s += "; " + strings.Join(e.Hints, "; ")
		}
		got = append(got, s)
	}
	if len(got) == 0 {
		t.Fatal("the front end admits the import")
	}
	if strings.Join(got, "\n") != want {
		t.Errorf("got\n  %s\nwant\n  %s", strings.Join(got, "\n  "), want)
	}
}

// A lowercase segment after a dot that more segments follow is a path step
// (the formatter writes `std.io.print` as `std/io.print`), so these stay
// accepted.
func TestMissingImport_DottedFilePathStaysAccepted(t *testing.T) {
	for _, entry := range []string{
		"import std.io.print\n\nfn main()\n    print(\"hi\")\nend\n",
		"import std.io.{self}\n\nfn main()\n    io.print(\"hi\")\nend\n",
	} {
		for _, e := range buildProjectExpectingErrors(t, entry, nil) {
			t.Errorf("%q: unexpected error %d:%d: %s", entry, e.Line, e.Col, e.Message)
		}
	}
}
