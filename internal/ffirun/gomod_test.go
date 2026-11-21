package ffirun

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"golang.org/x/mod/modfile"

	"github.com/nomi-language/nomi/internal/runners"
)

// fakeCompilerDir is a directory shaped like the compiler module: a go.mod
// declaring it, with a go line, and a go.sum.
func fakeCompilerDir(t *testing.T) string {
	t.Helper()
	dir := t.TempDir()
	write := func(name, content string) {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("go.mod", "module "+runners.CompilerModulePath+"\n\ngo 1.27.0\n")
	write("go.sum", "golang.org/x/mod v0.36.0 h1:dep=\n")
	return dir
}

const projectGoModNamingNomi = "module example.com/proj\n\ngo 1.22\n\n" +
	"require github.com/nomi-language/nomi v0.0.0\n\n" +
	"replace github.com/nomi-language/nomi => ../somewhere\n" +
	"replace github.com/nomi-language/nomi v0.0.0 => ../elsewhere\n"

func TestPrepareWrapperModule_Versioned(t *testing.T) {
	src := runners.CompilerSource{Dir: fakeCompilerDir(t), Version: "v0.99.0", Sum: "h1:zip=", GoModSum: "h1:mod="}
	f, err := modfile.Parse("go.mod", []byte(projectGoModNamingNomi), nil)
	if err != nil {
		t.Fatal(err)
	}
	if err := prepareWrapperModuleFor(f, src); err != nil {
		t.Fatal(err)
	}
	out, err := f.Format()
	if err != nil {
		t.Fatal(err)
	}
	got := string(out)
	if !strings.Contains(got, "require github.com/nomi-language/nomi v0.99.0\n") {
		t.Errorf("the wrapper does not require the running compiler's version:\n%s", got)
	}
	if strings.Contains(got, "replace") {
		t.Errorf("a versioned wrapper replaces the compiler module; Go must fetch it:\n%s", got)
	}
	if !strings.Contains(got, "go 1.27.0\n") {
		t.Errorf("the go line was not raised to the compiler module's:\n%s", got)
	}
}

func TestPrepareWrapperModule_Local(t *testing.T) {
	src := runners.CompilerSource{Dir: fakeCompilerDir(t)}
	f, err := modfile.Parse("go.mod", []byte(projectGoModNamingNomi), nil)
	if err != nil {
		t.Fatal(err)
	}
	if err := prepareWrapperModuleFor(f, src); err != nil {
		t.Fatal(err)
	}
	out, err := f.Format()
	if err != nil {
		t.Fatal(err)
	}
	got := string(out)
	if !strings.Contains(got, "require github.com/nomi-language/nomi v0.0.0\n") {
		t.Errorf("missing the local require:\n%s", got)
	}
	if want := "replace github.com/nomi-language/nomi => " + src.Dir + "\n"; !strings.Contains(got, want) {
		t.Errorf("missing %q:\n%s", want, got)
	}
	if n := strings.Count(got, "replace"); n != 1 {
		t.Errorf("%d replace lines, want only the compiler's:\n%s", n, got)
	}
}

func TestStageGoSum_VersionedAddsTheModuleSums(t *testing.T) {
	src := runners.CompilerSource{Dir: fakeCompilerDir(t), Version: "v0.99.0", Sum: "h1:zip=", GoModSum: "h1:mod="}
	project := t.TempDir()
	if err := os.WriteFile(filepath.Join(project, "go.sum"), []byte("example.com/dep v1.0.0 h1:p=\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	dst := filepath.Join(t.TempDir(), "go.sum")
	if err := stageGoSumFor(project, dst, src); err != nil {
		t.Fatal(err)
	}
	data, err := os.ReadFile(dst)
	if err != nil {
		t.Fatal(err)
	}
	want := "example.com/dep v1.0.0 h1:p=\n" +
		"github.com/nomi-language/nomi v0.99.0 h1:zip=\n" +
		"github.com/nomi-language/nomi v0.99.0/go.mod h1:mod=\n" +
		"golang.org/x/mod v0.36.0 h1:dep=\n"
	if string(data) != want {
		t.Fatalf("go.sum:\n%s\nwant:\n%s", data, want)
	}
}
