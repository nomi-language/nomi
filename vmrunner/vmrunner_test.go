package vmrunner_test

import (
	"bytes"
	"errors"
	"io"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/vmhost"
	"github.com/nomi-language/nomi/vmrunner"
)

// image lowers src as `nomi build` does and answers its image.
func image(t *testing.T, src string) []byte {
	t.Helper()
	path := filepath.Join(t.TempDir(), "main.nomi")
	if err := os.WriteFile(path, []byte(src), 0o644); err != nil {
		t.Fatal(err)
	}
	p, err := vmhost.Load(path)
	if err != nil {
		t.Fatal(err)
	}
	img, _, err := p.BuildImage()
	if err != nil {
		t.Fatal(err)
	}
	return img
}

// executable writes runner bytes, image and trailer as `nomi build` does.
func executable(t *testing.T, runner, img []byte) string {
	t.Helper()
	path := filepath.Join(t.TempDir(), "app")
	data := append(append(append([]byte(nil), runner...), img...), vmrunner.Trailer(int64(len(runner)), int64(len(img)))...)
	if err := os.WriteFile(path, data, 0o755); err != nil {
		t.Fatal(err)
	}
	return path
}

func TestRun_RunsTheImageAsNomiRunDoes(t *testing.T) {
	img := image(t, "import std::io\n\nfn main()\n  io.print(\"hi\")\n  case io.read_line()\n    Ok(Some(l)) -> io.print(l)\n    _ -> io.print(\"none\")\n  end\nend\n")
	var out, errOut bytes.Buffer
	code := vmrunner.Run(img, &out, &errOut, strings.NewReader("typed\n"), nil, false)
	if code != 0 || out.String() != "hi\ntyped\n" || errOut.Len() != 0 {
		t.Fatalf("exit %d, stdout %q, stderr %q", code, out.String(), errOut.String())
	}
}

// promptReader is stdin that records what stdout held when the program first
// read it: an `io.write` prompt must already be there.
type promptReader struct {
	out      *bytes.Buffer
	r        io.Reader
	seen     string
	readOnce bool
}

func (p *promptReader) Read(b []byte) (int, error) {
	if !p.readOnce {
		p.readOnce = true
		p.seen = p.out.String()
	}
	return p.r.Read(b)
}

func TestRun_WriteAddsNoNewlineAndPrecedesTheRead(t *testing.T) {
	img := image(t, `import std::io

fn main()
  io.write("> ")
  case io.read_line()
    Ok(Some(l)) -> io.print("got ${l}")
    _ -> io.print("none")
  end
  io.write(1)
  io.write([2, 3])
  io.print("|")
  "piped" |> io.write()
  w: (Int) -> Unit = io.write
  w(4)
  io.print("")
end
`)
	var out, errOut bytes.Buffer
	in := &promptReader{out: &out, r: strings.NewReader("typed\n")}
	code := vmrunner.Run(img, &out, &errOut, in, nil, false)
	want := "> got typed\n1[2, 3]|\npiped4\n"
	if code != 0 || out.String() != want || errOut.Len() != 0 {
		t.Fatalf("exit %d, stdout %q, stderr %q; want stdout %q", code, out.String(), errOut.String(), want)
	}
	if in.seen != "> " {
		t.Fatalf("stdout held %q when read_line first read stdin; want the prompt %q", in.seen, "> ")
	}
}

func TestRun_WriteBySelectiveImport(t *testing.T) {
	img := image(t, "import std::io.write\nimport std::io.print\n\nfn main()\n  write(\"a\")\n  write(2)\n  print(\"b\")\nend\n")
	var out, errOut bytes.Buffer
	code := vmrunner.Run(img, &out, &errOut, nil, nil, false)
	if code != 0 || out.String() != "a2b\n" || errOut.Len() != 0 {
		t.Fatalf("exit %d, stdout %q, stderr %q", code, out.String(), errOut.String())
	}
}

func TestRun_AFaultExitsOneWithItsText(t *testing.T) {
	img := image(t, "import std::io\n\nfn d(a: Int, b: Int) -> Int\n  a / must NonZeroInt.option_from(b)\nend\n\nfn main()\n  io.print(d(1, 0))\nend\n")
	var out, errOut bytes.Buffer
	if code := vmrunner.Run(img, &out, &errOut, nil, nil, false); code != 1 || !strings.Contains(errOut.String(), "found nothing") {
		t.Fatalf("exit %d, stderr %q", code, errOut.String())
	}
}

func TestRun_ADamagedImageIsAnErrorNotAPanic(t *testing.T) {
	img := image(t, "fn main()\n  Unit\nend\n")
	img[len(img)-1] ^= 0xff
	var errOut bytes.Buffer
	if code := vmrunner.Run(img, &bytes.Buffer{}, &errOut, nil, nil, false); code != 1 ||
		!strings.Contains(errOut.String(), "the compiled program cannot be read") {
		t.Fatalf("exit %d, stderr %q", code, errOut.String())
	}
}

func TestReadImage_ReadsWhatWasAppended(t *testing.T) {
	img := image(t, "fn main()\n  Unit\nend\n")
	path := executable(t, []byte("not really a runner"), img)
	got, err := vmrunner.ReadImage(path)
	if err != nil || !bytes.Equal(got, img) {
		t.Fatalf("read %d bytes of %d, err %v", len(got), len(img), err)
	}
}

func TestReadImage_TheBareRunnerHasNoImage(t *testing.T) {
	path := filepath.Join(t.TempDir(), "runner")
	if err := os.WriteFile(path, bytes.Repeat([]byte("x"), 100), 0o755); err != nil {
		t.Fatal(err)
	}
	if _, err := vmrunner.ReadImage(path); !errors.Is(err, vmrunner.ErrNoImage) {
		t.Fatalf("got %v, want ErrNoImage", err)
	}
}

func TestReadImage_ADamagedTrailerIsAnError(t *testing.T) {
	img := image(t, "fn main()\n  Unit\nend\n")
	// A trailer whose length does not reach the image's start.
	data := append(append([]byte("runner"), img...), vmrunner.Trailer(0, int64(len(img)))...)
	path := filepath.Join(t.TempDir(), "app")
	if err := os.WriteFile(path, data, 0o755); err != nil {
		t.Fatal(err)
	}
	if _, err := vmrunner.ReadImage(path); err == nil || !strings.Contains(err.Error(), "trailer is damaged") {
		t.Fatalf("got %v", err)
	}
}

// A panic in the VM's bytecode compiler, planted through vm.CompileHook, is
// reported by a built executable as an internal compiler error with a request
// to report it, not as a Go crash or a BLOCKED machine limit.
func TestRun_ACompilePanicIsAnInternalCompilerError(t *testing.T) {
	img := image(t, "import std::io\n\nfn planted_compile_panic_target() -> Int\n  1\nend\n\n"+
		"fn main()\n  io.print(\"before\")\n  io.print(planted_compile_panic_target())\nend\n")
	vm.CompileHook = func(f *ir.Func) {
		if f.Name() == "planted_compile_panic_target" {
			panic("planted compile panic")
		}
	}
	t.Cleanup(func() { vm.CompileHook = nil })
	var out, errOut bytes.Buffer
	code := vmrunner.Run(img, &out, &errOut, strings.NewReader(""), nil, false)
	if code != 1 || out.String() != "before\n" {
		t.Fatalf("exit %d, stdout %q, stderr %q", code, out.String(), errOut.String())
	}
	for _, want := range []string{
		"internal compiler error: vm: compiling planted_compile_panic_target to bytecode: planted compile panic",
		"please report it at https://github.com/nomi-language/nomi/issues",
	} {
		if !strings.Contains(errOut.String(), want) {
			t.Errorf("stderr %q does not contain %q", errOut.String(), want)
		}
	}
	if strings.Contains(errOut.String(), "BLOCKED") {
		t.Errorf("stderr %q reports the panic as BLOCKED", errOut.String())
	}
}

// wasmModule is a minimal WebAssembly module: the header, an empty type
// section and an empty custom section named "name", then extra.
func wasmModule(extra []byte) []byte {
	m := []byte{0, 'a', 's', 'm', 1, 0, 0, 0}
	m = append(m, 1, 1, 0)                     // type section: zero types
	m = append(m, 0, 5, 4, 'n', 'a', 'm', 'e') // custom section "name"
	return append(m, extra...)
}

func TestReadImage_ReadsAWasmModulesImageSection(t *testing.T) {
	img := image(t, "fn main()\n  Unit\nend\n")
	path := filepath.Join(t.TempDir(), "app.wasm")
	if err := os.WriteFile(path, wasmModule(vmrunner.WasmImageSection(img)), 0o644); err != nil {
		t.Fatal(err)
	}
	got, err := vmrunner.ReadImage(path)
	if err != nil || !bytes.Equal(got, img) {
		t.Fatalf("read %d bytes of %d, err %v", len(got), len(img), err)
	}
}

func TestReadImage_AWasmRunnerWithoutTheSectionHasNoImage(t *testing.T) {
	path := filepath.Join(t.TempDir(), "runner.wasm")
	if err := os.WriteFile(path, wasmModule(nil), 0o644); err != nil {
		t.Fatal(err)
	}
	if _, err := vmrunner.ReadImage(path); !errors.Is(err, vmrunner.ErrNoImage) {
		t.Fatalf("got %v, want ErrNoImage", err)
	}
}

func TestReadImage_ATruncatedWasmSectionIsAnError(t *testing.T) {
	img := image(t, "fn main()\n  Unit\nend\n")
	section := vmrunner.WasmImageSection(img)
	path := filepath.Join(t.TempDir(), "app.wasm")
	if err := os.WriteFile(path, wasmModule(section[:len(section)-1]), 0o644); err != nil {
		t.Fatal(err)
	}
	if _, err := vmrunner.ReadImage(path); err == nil || !strings.Contains(err.Error(), "overruns the file") {
		t.Fatalf("got %v", err)
	}
}
