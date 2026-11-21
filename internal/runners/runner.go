package runners

import (
	"encoding/json"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"

	"github.com/nomi-language/nomi/internal/gotoolchain"
	"github.com/nomi-language/nomi/internal/stdlibbindings/families"
)

// CacheKindRunner is the kind origin.json records for a runner directory.
const CacheKindRunner = "vm"

const runnerBinaryBaseName = "nomi-vm"

// reactorBinaryBaseName is the wasip1 reactor's file name, in a cache
// directory and in the wasip1 release archive.
const reactorBinaryBaseName = "nomi-vm-reactor"

// Variant is which runner a program is appended to.
type Variant struct {
	// Compiler links std/compiler's hosts, and with them the front end.
	Compiler bool
	// Reactor is the wasip1 reactor, cmd/nomi-vm-reactor: a module that
	// exports `_initialize` and the nomi_call ABI instead of `_start`, for a
	// program with an `export fn`. Only wasip1/wasm has one.
	Reactor bool
	// NoNetwork is the lean runner, built with every optional family's tag
	// (families.LeanTags): the crossings of the network and of
	// WebAssembly modules (stdlibadapters.Families) answer an error instead
	// of linking net/http, crypto/tls, net's sockets and wazero, so it is a
	// third smaller. `nomi build` picks it for a program that reaches none
	// of them.
	NoNetwork bool
}

// Name is what a runner directory's vm.json records for the variant.
func (v Variant) Name() string {
	n := "plain"
	if v.Compiler {
		n = "compiler"
	}
	if v.Reactor {
		n = "reactor-" + n
	}
	if v.NoNetwork {
		n += "-nonet"
	}
	return n
}

// BinaryName is the runner's file name before any executable suffix.
func (v Variant) BinaryName() string {
	name := runnerBinaryBaseName
	if v.Reactor {
		name = reactorBinaryBaseName
	}
	if v.NoNetwork {
		name += noNetworkSuffix
	}
	return name
}

// noNetworkSuffix ends a NoNetwork runner's file name, in a cache directory
// and in a release archive: nomi-vm-nonet, nomi-vm-reactor-nonet.
const noNetworkSuffix = "-nonet"

// buildTags is the -tags value the variant is built with, or "".
func (v Variant) buildTags() string {
	var tags []string
	if v.Compiler {
		tags = append(tags, "nomi_compiler")
	}
	if v.NoNetwork {
		tags = append(tags, families.LeanTags()...)
	}
	return strings.Join(tags, ",")
}

// FamiliesOnTarget refuses a program that reaches an optional family
// (vmhost.Program.UsesFamilies) that no runner for target has.
func FamiliesOnTarget(reached []string, target Target) error {
	return families.OnTarget(reached, target.GOOS, target.String())
}

// pkg is the main package the runner is built from, relative to the
// compiler module's root.
func (v Variant) pkg() string {
	if v.Reactor {
		return "./cmd/nomi-vm-reactor"
	}
	return "./cmd/nomi-vm"
}

// mainPath is the main package a prebuilt runner of the variant must name
// in its build info.
func (v Variant) mainPath() string {
	if v.Reactor {
		return reactorMainPath
	}
	return runnerMainPath
}

// Target is the platform a runner is built for.
type Target struct {
	GOOS, GOARCH string
}

// ResolveTarget fills an empty half of a target from GOOS/GOARCH in the
// environment and then from this process's own platform, which is what
// `go build` would build for.
func ResolveTarget(goos, goarch string) Target {
	if goos == "" {
		goos = os.Getenv("GOOS")
	}
	if goos == "" {
		goos = runtime.GOOS
	}
	if goarch == "" {
		goarch = os.Getenv("GOARCH")
	}
	if goarch == "" {
		goarch = runtime.GOARCH
	}
	return Target{GOOS: goos, GOARCH: goarch}
}

func (t Target) String() string { return t.GOOS + "/" + t.GOARCH }

// errNoSourceForCompilerRunner is a program importing std/compiler built by a
// `nomi` with no compiler source: its runner links the front end, and
// releases ship only the plain runner (see prebuilt.go for the sizes).
var errNoSourceForCompilerRunner = fmt.Errorf("ffirun: this program imports std/compiler, whose hosts " +
	"link the whole front end into its nomi-vm. Releases ship only the plain nomi-vm, so this one is " +
	"built with `go build` from the compiler's own Go module, and this `nomi` is a development build " +
	"whose source tree is gone. A release `nomi` builds it with Go installed; a development build needs " +
	"its checkout, or " + compilerSourceEnv + " set to a checkout of the compiler")

// Record is what a runner directory's vm.json records. A runner is reused
// only when every field matches.
type Record struct {
	Compiler string `json:"compiler"`
	Target   string `json:"target"`
	Variant  string `json:"variant"`
}

// Runner answers the path of a pure-Nomi runner of variant v for target: a
// prebuilt runner installed
// beside this `nomi`, one built from the compiler's source and cached, or one
// downloaded from this `nomi`'s release, in that order (prebuilt.go). A
// download is announced on progress.
//
// A versioned `nomi` that is not a release archive (`go install ...@version`)
// has no release to download a runner from, so it builds one from the module
// version it fetches through Go, as it does for std/compiler's variant, which
// no release ships.
func Runner(target Target, v Variant, progress io.Writer) (string, error) {
	if v.Reactor && (target.GOOS != "wasip1" || target.GOARCH != "wasm") {
		return "", fmt.Errorf("ffirun: only wasip1/wasm has a reactor nomi-vm, not %s", target)
	}
	compiler := v.Compiler
	nomiRoot := LocalCompilerRoot()
	versionedBuild := currentPlan().versioned() && (compiler || ReleaseVersion == "")
	if !compiler {
		bin, err := siblingRunner(target, v, nomiRoot != "" || versionedBuild)
		if err != nil || bin != "" {
			return bin, err
		}
	}
	if nomiRoot != "" {
		return sourceRunner(nomiRoot, target, v)
	}
	if versionedBuild {
		// Asked first so a missing toolchain is reported in `nomi build`'s
		// voice rather than the download's.
		if _, err := gotoolchain.FindForBuild(); err != nil {
			return "", err
		}
		src, err := ResolveCompilerSource()
		if err != nil {
			return "", err
		}
		return sourceRunner(src.Dir, target, v)
	}
	if compiler {
		return "", errNoSourceForCompilerRunner
	}
	return releaseRunner(target, v, progress)
}

// sourceRunner builds the runner from the compiler's source at nomiRoot and
// caches it per compiler identity, target and variant. nomiRoot may be a
// version's copy in the module cache, which is read-only: -mod=readonly
// overrides a GOFLAGS=-mod=mod that would try to write its go.mod. The
// reactor is linked with -buildmode=c-shared, which makes a wasip1 module
// export `_initialize` and its //go:wasmexport functions instead of
// `_start`.
func sourceRunner(nomiRoot string, target Target, v Variant) (string, error) {
	id, err := CompilerIdentity()
	if err != nil {
		return "", err
	}
	variant := v.Name()
	dir, err := CacheDirForKey("nomi-vm\x00"+nomiRoot+"\x00"+variant+"\x00"+target.String(),
		nomiRoot, CacheKindRunner)
	if err != nil {
		return "", err
	}
	want := Record{Compiler: id, Target: target.String(), Variant: variant}
	bin := filepath.Join(dir, v.BinaryName())
	if Cached(dir, bin, target, want) {
		return bin, nil
	}
	args := []string{"build", "-trimpath", "-mod=readonly"}
	if tags := v.buildTags(); tags != "" {
		args = append(args, "-tags", tags)
	}
	if v.Reactor {
		args = append(args, "-buildmode=c-shared")
	}
	env := append(os.Environ(), "GOOS="+target.GOOS, "GOARCH="+target.GOARCH, "CGO_ENABLED=0", "GOWORK=off")
	if err := GoBuildInto(gotoolchain.FindForBuild, dir, bin, nomiRoot, env, append(args, "-o"), v.pkg(), nil); err != nil {
		return "", err
	}
	if target.NeedsWasmExec() {
		if err := CopyGorootWasmExec(gotoolchain.FindForBuild, dir, nomiRoot, env); err != nil {
			return "", err
		}
	}
	return bin, WriteRecord(dir, want)
}

// WasmExecName is Go's JS support file for a js/wasm module. A js/wasm
// runner is cached with the copy from the Go toolchain that linked it beside
// it, because the file must match that Go version: sourceRunner copies it
// out of that toolchain's GOROOT, and a release ships it in the js/wasm
// archive (prebuilt.go). `nomi build --web` writes it next to the module.
const WasmExecName = "wasm_exec.js"

// NeedsWasmExec reports whether target's runner needs Go's JS support file.
func (t Target) NeedsWasmExec() bool { return t.GOOS == "js" && t.GOARCH == "wasm" }

// WasmExec answers the wasm_exec.js cached beside the js/wasm runner at
// runner.
func WasmExec(runner string) (string, error) {
	path := filepath.Join(filepath.Dir(runner), WasmExecName)
	if !fileExists(path) {
		return "", fmt.Errorf("ffirun: the js/wasm nomi-vm at %s has no %s beside it, and it must come from the Go "+
			"toolchain that built it. Delete that nomi-vm so `nomi build` fetches or builds it again",
			runner, WasmExecName)
	}
	return path, nil
}

func fileExists(path string) bool {
	info, err := os.Stat(path)
	return err == nil && info.Mode().IsRegular()
}

// CopyGorootWasmExec copies wasm_exec.js into dir out of the GOROOT of the
// toolchain `go` resolves to in workDir under env, which is the one that
// just built the runner (a go.mod toolchain line selects it there too).
func CopyGorootWasmExec(findGo func() (string, error), dir, workDir string, env []string) error {
	goBin, err := findGo()
	if err != nil {
		return err
	}
	cmd := exec.Command(goBin, "env", "GOROOT")
	cmd.Dir = workDir
	cmd.Env = env
	out, err := cmd.Output()
	if err != nil {
		return fmt.Errorf("ffirun: go env GOROOT: %w", err)
	}
	goroot := strings.TrimSpace(string(out))
	var data []byte
	// Go 1.24 moved it from misc/wasm to lib/wasm.
	for _, rel := range []string{"lib/wasm", "misc/wasm"} {
		if data, err = os.ReadFile(filepath.Join(goroot, rel, WasmExecName)); err == nil {
			break
		}
	}
	if err != nil {
		return fmt.Errorf("ffirun: the Go toolchain at %s has no %s in lib/wasm: %w", goroot, WasmExecName, err)
	}
	return writeFileAtomic(filepath.Join(dir, WasmExecName), data, 0o644)
}

// writeFileAtomic writes data to path through a temporary file beside it.
func writeFileAtomic(path string, data []byte, perm os.FileMode) error {
	tmp, err := os.CreateTemp(filepath.Dir(path), filepath.Base(path)+".*.tmp")
	if err != nil {
		return err
	}
	tmpPath := tmp.Name()
	if _, err := tmp.Write(data); err != nil {
		_ = tmp.Close()
		_ = os.Remove(tmpPath)
		return err
	}
	if err := tmp.Chmod(perm); err != nil {
		_ = tmp.Close()
		_ = os.Remove(tmpPath)
		return err
	}
	if err := tmp.Close(); err != nil {
		_ = os.Remove(tmpPath)
		return err
	}
	if err := os.Rename(tmpPath, path); err != nil {
		_ = os.Remove(tmpPath)
		return err
	}
	return nil
}

// Cached reports whether the runner directory dir holds bin, built for
// target, with a vm.json that matches want in every field, and for js/wasm
// the wasm_exec.js beside it. want is a Record, or a record that embeds one
// and adds fields of its own.
func Cached[R comparable](dir, bin string, target Target, want R) bool {
	data, err := os.ReadFile(filepath.Join(dir, "vm.json"))
	if err != nil {
		return false
	}
	var got R
	if json.Unmarshal(data, &got) != nil || got != want {
		return false
	}
	if _, err := os.Stat(bin); err != nil {
		return false
	}
	return !target.NeedsWasmExec() || fileExists(filepath.Join(dir, WasmExecName))
}

// WriteRecord writes rec as dir's vm.json, through a temporary file.
func WriteRecord[R any](dir string, rec R) error {
	data, err := json.MarshalIndent(rec, "", "  ")
	if err != nil {
		return err
	}
	tmp := filepath.Join(dir, "vm.json.tmp")
	if err := os.WriteFile(tmp, data, 0o644); err != nil {
		return err
	}
	return os.Rename(tmp, filepath.Join(dir, "vm.json"))
}

// GoBuildFailure is a failed `go build` and what it printed: of a runner,
// or of the Go FFI wrapper, which holds a program's Go bindings and the
// adapters generated for them (internal/ffirun).
type GoBuildFailure struct {
	Err    error
	Output string
}

func (e *GoBuildFailure) Error() string { return e.Err.Error() }
func (e *GoBuildFailure) Unwrap() error { return e.Err }

// GoBuildInto runs `go <args> <tmp> <pkg>` in workDir and moves the result
// to bin, so a failed or concurrent build never leaves a half-written runner
// where a warm lookup would take it. A failure is a *GoBuildFailure whose
// error is failed's wording of the command's error and output, or, with
// failed nil, the runner build's own.
func GoBuildInto(findGo func() (string, error), dir, bin, workDir string, env, args []string, pkg string,
	failed func(err error, out []byte) error) error {
	goBin, err := findGo()
	if err != nil {
		return err
	}
	_ = os.Remove(filepath.Join(dir, "vm.json"))
	tmp, err := os.CreateTemp(dir, runnerBinaryBaseName+".*.tmp")
	if err != nil {
		return fmt.Errorf("ffirun: creating runner temp file: %w", err)
	}
	tmpPath := tmp.Name()
	_ = tmp.Close()
	cmd := exec.Command(goBin, append(append(args, tmpPath), pkg)...)
	cmd.Dir = workDir
	cmd.Env = env
	out, err := cmd.CombinedOutput()
	if err != nil {
		_ = os.Remove(tmpPath)
		if failed != nil {
			return &GoBuildFailure{Err: failed(err, out), Output: string(out)}
		}
		return &GoBuildFailure{Err: fmt.Errorf("ffirun: building nomi-vm: %w\n%s", err, strings.TrimRight(string(out), "\n")), Output: string(out)}
	}
	if err := os.Rename(tmpPath, bin); err != nil {
		_ = os.Remove(tmpPath)
		return fmt.Errorf("ffirun: caching nomi-vm: %w", err)
	}
	return nil
}
