package ffirun

// An FFI project's runner: the executable `nomi build` appends a program
// with Go bindings to. It is generated like the wrapper (renderMain with
// mainKind.Runner), so it links the project's Go bindings through the same
// generated adapters, and it is cached per project, target and variant
// beside the pure-Nomi runners internal/runners finds and builds, keyed on
// the same compiler identity. Its reactor variant imports
// nomi/vmrunner/reactor for the call ABI, as cmd/nomi-vm-reactor does.

import (
	"bytes"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"

	"github.com/nomi-language/nomi/internal/gotoolchain"
	"github.com/nomi-language/nomi/internal/runners"
	"github.com/nomi-language/nomi/internal/stdlibbindings/families"
)

// errNoSourceForProjectRunner is an FFI project built by a `nomi` with no
// compiler source.
var errNoSourceForProjectRunner = errors.New("this project has Go bindings, and `nomi build` links " +
	"them into the executable, so it cannot use the prebuilt nomi-vm. " + runners.CompilerSourceAdvice)

// ForBuild rewords an error Prepare returned in `nomi build`'s voice: the
// missing compiler source is reported as what an FFI project's runner needs
// it for, not as what `run` needs it for.
func ForBuild(err error) error {
	if errors.Is(err, runners.ErrNoCompilerSource) {
		return errNoSourceForProjectRunner
	}
	return err
}

// NeedsCompilerSource reports whether Prepare failed because the program has
// Go bindings and this `nomi` has no compiler source to build them with.
func NeedsCompilerSource(err error) bool {
	return errors.Is(err, runners.ErrNoCompilerSource)
}

// CheckProjectBuild reports, before anything is lowered, whether this `nomi`
// can build an FFI project's runner: it needs a Go toolchain and the
// compiler's module (a local tree, or a version Go can download), and the
// error says why.
func CheckProjectBuild() error {
	if !runners.VersionedCompiler() {
		if _, err := runners.ResolveCompilerSource(); err != nil {
			return ForBuild(err)
		}
	}
	if _, err := gotoolchain.FindForProjectRunner(); err != nil {
		return err
	}
	if _, err := runners.ResolveCompilerSource(); err != nil {
		return ForBuild(err)
	}
	return nil
}

// projectRunnerRecord is what an FFI project's runner directory's vm.json
// records: a runner's record and the project's hashes.
type projectRunnerRecord struct {
	runners.Record
	Project hashRecord `json:"project"`
}

// ProjectRunner answers the path of the cached runner of variant v for r's
// FFI project: the project's Go bindings and their generated adapters linked
// beside the VM, built for target. The reactor variant is a wasip1 module
// linked -buildmode=c-shared that exports the call ABI
// (nomi/vmrunner/reactor) instead of `_start`.
func ProjectRunner(r *Result, target runners.Target, v runners.Variant) (string, error) {
	if r == nil || r.FastPath {
		return "", fmt.Errorf("ffirun: ProjectRunner called on a FastPath result")
	}
	if v.Reactor && (target.GOOS != "wasip1" || target.GOARCH != "wasm") {
		return "", fmt.Errorf("ffirun: only wasip1/wasm has a reactor nomi-vm, not %s", target)
	}
	want, err := computeHashes(r.projectRoot, r.discovered, r.allRequires)
	if err != nil {
		return "", err
	}
	variant := v.Name()
	dir, err := runners.CacheDirForKey(r.projectRoot+"\x00vm\x00"+variant+"\x00"+target.String(),
		r.projectRoot, runners.CacheKindRunner)
	if err != nil {
		return "", err
	}
	rec := projectRunnerRecord{
		Record:  runners.Record{Compiler: want.Compiler, Target: target.String(), Variant: variant},
		Project: want,
	}
	bin := filepath.Join(dir, v.BinaryName())
	if runners.Cached(dir, bin, target, rec) {
		return bin, nil
	}
	src, err := renderMain(r.projectRoot, r.discovered, mainKind{Runner: true, Compiler: v.Compiler, Reactor: v.Reactor})
	if err != nil {
		return "", err
	}
	mainPath := filepath.Join(dir, "main.go")
	if err := os.WriteFile(mainPath, src, 0o644); err != nil {
		return "", fmt.Errorf("ffirun: writing runner main.go: %w", err)
	}
	if err := writeAbsolutizedGoMod(r.projectRoot, filepath.Join(dir, "go.mod")); err != nil {
		return "", fmt.Errorf("ffirun: staging runner go.mod: %w", err)
	}
	if err := stageGoSum(r.projectRoot, filepath.Join(dir, "go.sum")); err != nil {
		return "", fmt.Errorf("ffirun: staging go.sum: %w", err)
	}
	env := append(os.Environ(), "GOOS="+target.GOOS, "GOARCH="+target.GOARCH)
	clean := &Result{WrapperPath: mainPath, WrapperDir: dir}
	args := []string{"build", "-mod=mod", "-trimpath"}
	if v.Reactor {
		args = append(args, "-buildmode=c-shared")
	}
	if v.NoNetwork {
		// The project's own Go is linked either way; the tags drop std's
		// optional families, as for a runner with no project (buildTags).
		args = append(args, "-tags", strings.Join(families.LeanTags(), ","))
	}
	// A compile error is reported with the generated module's paths
	// rewritten out of it.
	failed := func(err error, out []byte) error {
		return wrapperCommandError(clean, "building nomi-vm", err, out)
	}
	if err := runners.GoBuildInto(gotoolchain.FindForProjectRunner, dir, bin, dir, env, append(args, "-o"), mainPath, failed); err != nil {
		// A bound package that does not build for target is reported at
		// its `gopkg`, not as the compiler's output (target.go).
		if problem := targetBuildProblem(r, dir, env, target, err); problem != nil {
			return "", problem
		}
		return "", err
	}
	// A js/wasm runner is loaded by the wasm_exec.js of the toolchain that
	// built it, as a pure-Nomi one is (internal/runners).
	if target.NeedsWasmExec() {
		if err := runners.CopyGorootWasmExec(gotoolchain.FindForProjectRunner, dir, dir, env); err != nil {
			return "", err
		}
	}
	return bin, runners.WriteRecord(dir, rec)
}

// ImageBuild is the image BuildImageVM builds: one for a build for Target,
// refused as Command (`nomi build --web`) when the program reaches an
// effect class the target lacks and Allowed does not name
// (vmhost.Program.CheckTarget). Web builds the image a browser folder
// carries (vmhost.Program.BuildWebImage), with its exported functions, its
// TypeScript declarations and its locale files.
type ImageBuild struct {
	Command string
	Target  runners.Target
	Web     bool
	Allowed []string
}

// BuiltImage is the image BuildImageVM built and what the wrapper reported
// about it.
type BuiltImage struct {
	Image []byte
	// Sources are where the image's embedded files are read from, as
	// vmhost.Program.EncodedEmbeddedSources wrote them
	// (vmhost.DecodeEmbedSources reads them).
	Sources []byte
	// UsesCompiler is set when the program reaches std/compiler's hosts.
	UsesCompiler bool
	// HasExports is set when the program declares an `export fn`.
	HasExports bool
	// UsesFiles is set, for a web build, when the program reaches the
	// `files` class (vmhost.WebFilesNote).
	UsesFiles bool
	// Families is the optional families the program reaches
	// (vmhost.Program.UsesFamilies): with none, its runner is the
	// NoNetwork variant.
	Families []string
	// Declarations is a web build's nomi.d.ts (vmhost.Program.WebDeclarations).
	Declarations string
	// LocaleFiles are a web build's locale files by their path in the
	// folder, `locales/<tag>.nomil`.
	LocaleFiles map[string][]byte
}

// BuildImageVM lowers the FFI project's entry in its wrapper (the in-process
// compiler cannot bind the project's Go) and answers the image spec asks
// for. When the program cannot be built, ok is false and stderr is what the
// wrapper reported: a front-end error, `nomi run`'s BLOCKED lines, or the
// target's refusal.
func BuildImageVM(r *Result, entryAbsPath string, spec ImageBuild) (built BuiltImage, stderr string, ok bool, err error) {
	dir, err := os.MkdirTemp("", "nomi-image-")
	if err != nil {
		return built, "", false, err
	}
	defer os.RemoveAll(dir)
	kind := "image"
	if spec.Web {
		kind = "web"
	}
	args := append([]string{dir, kind, spec.Command, spec.Target.GOOS, spec.Target.GOARCH}, spec.Allowed...)
	cmd, err := commandMode(r, "vmimage", entryAbsPath, args...)
	if err != nil {
		return built, "", false, err
	}
	var out, errOut bytes.Buffer
	cmd.Stdout, cmd.Stderr = &out, &errOut
	if err := cmd.Run(); err != nil {
		if _, exited := err.(*exec.ExitError); exited {
			return built, cleanWrapperCommandOutput(r, errOut.String()) + "\n", false, nil
		}
		return built, "", false, fmt.Errorf("ffirun: launching wrapper: %w", err)
	}
	built.UsesCompiler = strings.Contains(out.String(), "__NOMI_IMAGE_USES_COMPILER")
	built.HasExports = strings.Contains(out.String(), "__NOMI_IMAGE_HAS_EXPORTS")
	built.UsesFiles = strings.Contains(out.String(), "__NOMI_IMAGE_USES_FILES")
	for _, line := range strings.Split(out.String(), "\n") {
		if family, ok := strings.CutPrefix(line, "__NOMI_IMAGE_FAMILY "); ok {
			built.Families = append(built.Families, family)
		}
	}
	if built.Image, err = os.ReadFile(filepath.Join(dir, "image")); err != nil {
		return built, "", false, fmt.Errorf("ffirun: reading the wrapper's image: %w", err)
	}
	if built.Sources, err = os.ReadFile(filepath.Join(dir, "sources")); err != nil {
		return built, "", false, fmt.Errorf("ffirun: reading the wrapper's embedded file sources: %w", err)
	}
	if !spec.Web {
		return built, "", true, nil
	}
	decls, err := os.ReadFile(filepath.Join(dir, "nomi.d.ts"))
	if err != nil {
		return built, "", false, fmt.Errorf("ffirun: reading the wrapper's nomi.d.ts: %w", err)
	}
	built.Declarations = string(decls)
	locales, _ := os.ReadDir(filepath.Join(dir, "locales"))
	for _, e := range locales {
		data, err := os.ReadFile(filepath.Join(dir, "locales", e.Name()))
		if err != nil {
			return built, "", false, fmt.Errorf("ffirun: reading the wrapper's locale file: %w", err)
		}
		if built.LocaleFiles == nil {
			built.LocaleFiles = map[string][]byte{}
		}
		built.LocaleFiles["locales/"+e.Name()] = data
	}
	return built, "", true, nil
}
