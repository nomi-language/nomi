package vmhost_test

import (
	"bytes"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"github.com/nomi-language/nomi/internal/doctest"
	"github.com/nomi-language/nomi/internal/nodeenv"
	"github.com/nomi-language/nomi/internal/stdcanvas"
	"github.com/nomi-language/nomi/internal/tourpackages"
	"github.com/nomi-language/nomi/internal/wasmmem"
	"github.com/nomi-language/nomi/vmhost"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"sort"
	"strconv"
	"strings"
	"testing"
	"time"
)

// The tour's browser runtime is a staged bundle, not the source tree. A stale
// bundle shows users analysis errors the current source no longer produces,
// while `TestTourDoctests` in this package stays green, because it runs the
// tour's blocks through the analyzer linked into the test binary rather than
// through the staged wasm. `public/nomi/` is gitignored, so no diff shows a
// stale bundle either.
//
// The two tests below ask the two questions a stale bundle raises:
//
//   - TestTourWasmBundleIsTheCurrentSources asks whether the staged bundle can
//     be what this source tree produces. It answers by rebuilding, not by
//     reading an mtime (mtimes move for reasons unrelated to content, and a
//     `cp` of a stale file forward defeats them entirely).
//   - TestTourWasmAnswersTheTourBlocks asks what the staged wasm actually
//     says, by running it under node the way the browser does and comparing
//     against the same committed `<!-- expect -->` blocks TestTourDoctests
//     holds the in-process VM to. This is the reading that names the
//     user-visible symptom.
//
// Whether a missing bundle skips or fails matters, because `public/nomi/` is
// gitignored and legitimately absent on a fresh clone.
//
// A skip cannot be made loud: `go test` discards a skipped test's output in
// a non-verbose run (t.Log, os.Stdout and os.Stderr alike), so a skip is
// silent whatever you write into it. Only -v shows it. A silent skip is
// therefore acceptable only where the skipped condition cannot be the
// failing one.
//
// So the absent case is split, and only one branch is silent:
//
//   - `public/nomi/` does not exist at all: nobody has ever built the tour
//     in this checkout. Skip. Nothing can be stale, and the state is
//     self-announcing the moment it matters: with no bundle the tour's
//     examples do not load, so the first page served is visibly broken and
//     the browser console names the 404.
//   - `public/nomi/` exists but a file the script stages is missing from it.
//     Fail. That is a partial or damaged bundle, which the script never
//     produces, and it is a state the browser can serve while looking mostly
//     fine.
//
// A stale wasm is a present file in a present directory, so it can never
// reach the silent branch. That is the property the check needs: the hazard
// worth avoiding, a row that skips on the same condition that would make it
// fail, requires the two to overlap, and here they are disjoint by
// construction.
//
// Requiring the whole bundle unconditionally would be worse: it would make
// `go test ./...` red on a fresh clone for an artifact that
// clone has no reason to hold, and a row that is red by default is a row
// people learn to ignore.
//
// NOMI_REQUIRE_TOUR_WASM=1 removes the silent branch for callers that know
// the bundle must exist. `make test-tour` and `make deploy-tour` both set it,
// so the publish path cannot publish a bundle the gate never read.
const requireEnv = "NOMI_REQUIRE_TOUR_WASM"

// stagedDir is the bundle the Starlight site serves statically, and the
// directory scripts/build-tour-wasm.sh stages into.
const stagedDir = "../tour/public/nomi"

const rebuildInstruction = "run ./scripts/build-tour-wasm.sh (about 4 seconds) and re-run this test"

// stagedFileMissing routes an absent staged file through the split argued
// above: silent only when the staging directory itself is absent.
func stagedFileMissing(t *testing.T, name string) bool {
	t.Helper()
	if _, err := os.Stat(filepath.Join(stagedDir, name)); err == nil {
		return false
	}
	if _, err := os.Stat(stagedDir); err == nil {
		t.Fatalf(`STAGED TOUR BUNDLE IS INCOMPLETE.

  %s exists but %s is not in it.

scripts/build-tour-wasm.sh writes every staged file in one pass, so a
directory missing one of them was assembled some other way. Fix: %s`,
			stagedDir, name, rebuildInstruction)
	}
	if os.Getenv(requireEnv) == "1" {
		t.Fatalf("%s does not exist, so there is no staged tour bundle (%s=1 makes this a failure). Fix: %s",
			stagedDir, requireEnv, rebuildInstruction)
	}
	t.Skipf("%s does not exist; the tour has never been built in this checkout. %s", stagedDir, rebuildInstruction)
	return true
}

// TestTourWasmBundleIsTheCurrentSources fails when a staged file cannot be
// what this tree produces.
//
// Every file the build script stages has a source of truth in this repository,
// and each is compared against it rather than against its own timestamp:
//
//	nomi.wasm.gz          a fresh GOOS=js GOARCH=wasm build of ./cmd/nomi-wasm,
//	                      compared after decompressing the staged file
//	nomi-draw.wasm.gz     the same for ./cmd/nomi-draw, the drawing runner
//	wasm_exec.js          $(go env GOROOT)/lib/wasm/wasm_exec.js
//	tree-sitter-nomi.wasm ../tree-sitter-nomi/tree-sitter-nomi.wasm
//	highlights.scm        ../tree-sitter-nomi/queries/highlights.scm
//	highlight.mjs         ../tour/src/lib/highlight.mjs
//	run-worker.js         ../tour/src/lib/run-worker.js
//	go-memfs.js           ../tour/src/lib/go-memfs.js
//	tour-client.mjs       ../tour/src/lib/tour-client.mjs
//	sound.mjs             ../tour/src/lib/sound.mjs
//	sound-player.mjs      ../tour/src/lib/sound-player.mjs
//
// The wasm is staged gzipped because Cloudflare Pages refuses files over
// 25 MiB (scripts/build-tour-wasm.sh). The row decompresses it and compares
// the module's bytes, so a gzip of a stale wasm fails exactly as a stale wasm
// did. An uncompressed nomi.wasm left beside it fails too: nothing serves it,
// and a stale one would sit there unread by every row.
//
// The one input the rebuild takes from the staged wasm is the stdlib's
// base modules' state it embeds (std/state.go), since no two processes
// write it alike: its encoding walks maps in Go's random order. The script
// makes it with the bundle and the interfaces, from the same tree, so a
// rebuild over the staged state that equals the staged wasm is this tree's
// code, and the state is that code's. Its key (the artifact it was built
// from and its codec's digest) is in it, so a state another tree made does
// not equal either.
//
// Rebuilding is what makes the nomi.wasm row exact rather than a heuristic:
// Go's output for a given source tree, toolchain and module directory is
// deterministic, verified here by building twice into different paths and
// requiring byte equality before the staged file is judged at all. So an
// equal hash means the staged binary is what this source builds, and the
// check needs no guess about which strings a current analyzer must emit.
//
// The four npm-vendored files (web-tree-sitter.js/.wasm, marked.esm.js,
// purify.es.mjs) are deliberately not checked: their source of truth is a
// version pinned in the script and fetched from the network, so reading it
// here would make the test need npm. They also carry a different risk —
// a pinned third-party file does not drift when Nomi's source changes.
func TestTourWasmBundleIsTheCurrentSources(t *testing.T) {
	if stagedFileMissing(t, "nomi.wasm.gz") {
		return
	}
	if _, err := os.Stat(filepath.Join(stagedDir, "nomi.wasm")); err == nil {
		t.Errorf("%s/nomi.wasm is staged beside nomi.wasm.gz. The site serves only the .gz, and Cloudflare Pages refuses the raw module (over 25 MiB). Fix: %s",
			stagedDir, rebuildInstruction)
	}

	t.Run("nomi.wasm.gz", func(t *testing.T) {
		staged := gunzipStaged(t, "nomi.wasm.gz")
		fresh := buildTourWasmTwice(t, stagedStdState(t, staged))
		compareStaged(t, staged, fresh,
			"a fresh GOOS=js GOARCH=wasm build of ./cmd/nomi-wasm")
	})
	t.Run("nomi-draw.wasm.gz", func(t *testing.T) {
		if stagedFileMissing(t, "nomi-draw.wasm.gz") {
			return
		}
		staged := gunzipStaged(t, "nomi-draw.wasm.gz")
		fresh := filepath.Join(t.TempDir(), "nomi-draw.wasm")
		buildDrawingRunner(t, fresh)
		compareStaged(t, staged, fresh,
			"a fresh GOOS=js GOARCH=wasm build of ./cmd/nomi-draw")
	})
	for _, c := range []struct{ staged, source, what string }{
		{"wasm_exec.js", gorootWasmExec(t), "the Go toolchain's wasm glue"},
		{"tree-sitter-nomi.wasm", "../tree-sitter-nomi/tree-sitter-nomi.wasm", "the committed grammar wasm"},
		{"highlights.scm", "../tree-sitter-nomi/queries/highlights.scm", "the committed highlight queries"},
		{"highlight.mjs", "../tour/src/lib/highlight.mjs", "the committed client highlighter"},
		{"run-worker.js", "../tour/src/lib/run-worker.js", "the committed run worker"},
		{"go-memfs.js", "../tour/src/lib/go-memfs.js", "the committed file system the worker gives Go"},
		{"tour-client.mjs", "../tour/src/lib/tour-client.mjs", "the committed tour client"},
		{"sound.mjs", "../tour/src/lib/sound.mjs", "the committed tour synthesizer"},
		{"sound-player.mjs", "../tour/src/lib/sound-player.mjs", "the committed sound player"},
	} {
		c := c
		t.Run(c.staged, func(t *testing.T) {
			// Not a skip: the directory is here (nomi.wasm was found
			// above), so a missing row is an incomplete bundle.
			if stagedFileMissing(t, c.staged) {
				return
			}
			if _, err := os.Stat(c.source); err != nil {
				t.Fatalf("source of truth %s is missing: %v", c.source, err)
			}
			compareStaged(t, filepath.Join(stagedDir, c.staged), c.source, c.what)
		})
	}
}

// gunzipStaged decompresses a gzipped staged file into a temporary file named
// after it (nomi.wasm.gz -> nomi.wasm) and returns that file's path.
func gunzipStaged(t *testing.T, name string) string {
	t.Helper()
	f, err := os.Open(filepath.Join(stagedDir, name))
	if err != nil {
		t.Fatalf("open staged %s: %v", name, err)
	}
	defer f.Close()
	zr, err := gzip.NewReader(f)
	if err != nil {
		t.Fatalf("staged %s is not gzip: %v. Fix: %s", name, err, rebuildInstruction)
	}
	var buf bytes.Buffer
	if _, err := buf.ReadFrom(zr); err != nil {
		t.Fatalf("decompress staged %s: %v. Fix: %s", name, err, rebuildInstruction)
	}
	out := filepath.Join(t.TempDir(), strings.TrimSuffix(name, ".gz"))
	if err := os.WriteFile(out, buf.Bytes(), 0o644); err != nil {
		t.Fatalf("write %s: %v", out, err)
	}
	return out
}

// compareStaged reports whether two files have identical contents, naming the
// remedy rather than only the difference.
func compareStaged(t *testing.T, staged, source, what string) {
	t.Helper()
	stagedSum, stagedSize := hashFile(t, staged)
	sourceSum, sourceSize := hashFile(t, source)
	if stagedSum == sourceSum {
		t.Logf("%s matches %s (%s, %d bytes)", filepath.Base(staged), what, stagedSum[:16], stagedSize)
		return
	}
	t.Errorf(`STAGED TOUR FILE IS NOT THIS SOURCE TREE'S.

  staged  %s
          sha256 %s  %d bytes  mtime %s
  source  %s (%s)
          sha256 %s  %d bytes  mtime %s

The browser serves the staged file; every test in this package that runs Nomi
runs the source tree instead. They have diverged, so the tour can show an
answer no current test can reproduce.

Fix: %s`,
		staged, stagedSum, stagedSize, modTime(t, staged),
		source, what, sourceSum, sourceSize, modTime(t, source),
		rebuildInstruction)
}

// buildTourWasmTwice builds ./cmd/nomi-wasm for js/wasm twice, into different
// output paths, and fails unless the two are byte-identical.
//
// The second build is the gate's own control. Comparing a staged binary
// against a rebuild is only meaningful if the rebuild is reproducible; if it
// were not, an unequal hash would be uninformative and this test would be a
// flake generator rather than a gate. Cached, the pair costs well under a
// second.
func buildTourWasmTwice(t *testing.T, state []byte) string {
	t.Helper()
	dir := t.TempDir()
	first := filepath.Join(dir, "first.wasm")
	second := filepath.Join(dir, "second.wasm")
	buildTourWasm(t, first, state)
	buildTourWasm(t, second, state)
	firstSum, _ := hashFile(t, first)
	secondSum, _ := hashFile(t, second)
	if firstSum != secondSum {
		t.Fatalf(`two builds of ./cmd/nomi-wasm from the same tree differ (%s vs %s).

This test compares the staged wasm against a rebuild, which assumes the
rebuild is reproducible. It is not here, so the comparison below would be
meaningless and the gate is reporting that instead of a false verdict.`,
			firstSum[:16], secondSum[:16])
	}
	return first
}

// buildTourWasm builds the tour's wasm as the script does, embedding state
// as the stdlib's base modules' state instead of the one stdbundlegen
// writes (TestTourWasmBundleIsTheCurrentSources says why).
func buildTourWasm(t *testing.T, out string, state []byte) {
	t.Helper()
	// -C first, and an absolute -o, because -C changes the working
	// directory for everything after it.
	//
	// The flag set must match scripts/build-tour-wasm.sh's wasm build.
	//
	// -buildvcs=false is load-bearing on both sides. Without it Go stamps
	// vcs.revision and vcs.modified into the binary, so the bytes move on
	// every commit and on every clean<->dirty transition even when no
	// source the build reads has changed, and this test, which compares
	// the staged file against a rebuild, would go red after every commit.
	//
	// -trimpath is on both sides as well. Without it the bundle embeds the
	// absolute path of every linked Go source file, the build machine's
	// home directory included, and the site publishes them. With it the
	// build is also path-independent: one commit built in two
	// differently-named directories gives identical bytes. Passing either
	// flag on one side only leaves this test permanently red on a freshly
	// built bundle.
	abs, err := filepath.Abs(out)
	if err != nil {
		t.Fatalf("abs(%s): %v", out, err)
	}
	// The std bundle the script embeds, made the script's way
	// (internal/irbuild/stdbundlegen), each build its own.
	bundle := t.TempDir()
	gen := exec.Command("go", "run", "-C", "..", "./internal/irbuild/stdbundlegen", bundle)
	if output, err := gen.CombinedOutput(); err != nil {
		t.Fatalf("go run ./internal/irbuild/stdbundlegen: %v\n%s", err, output)
	}
	if err := os.WriteFile(filepath.Join(bundle, "stdstate.bin"), state, 0o644); err != nil {
		t.Fatal(err)
	}
	cmd := exec.Command("go", "build", "-C", "..", "-trimpath", "-buildvcs=false",
		"-tags", "nomi_stdbundle", "-overlay", filepath.Join(bundle, "overlay.json"), "-o", abs, "./cmd/nomi-wasm")
	cmd.Env = append(os.Environ(), "GOOS=js", "GOARCH=wasm")
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("GOOS=js GOARCH=wasm go build -trimpath -buildvcs=false -tags nomi_stdbundle ./cmd/nomi-wasm: %v\n%s", err, output)
	}
	// The script caps the module's memory after building it (internal/wasmmem),
	// so the rebuild must too or it can never equal the staged file.
	if err := wasmmem.CapFile(abs); err != nil {
		t.Fatalf("cap the rebuilt wasm's memory: %v", err)
	}
}

// buildDrawingRunner builds the tour's drawing runner as the script does:
// with the flags the compiler's module is built with
// (buildTourWasm says why each), and its memory capped. It embeds no std
// bundle, since it links no front end.
func buildDrawingRunner(t *testing.T, out string) {
	t.Helper()
	cmd := exec.Command("go", "build", "-C", "..", "-trimpath", "-buildvcs=false", "-o", out, "./cmd/nomi-draw")
	cmd.Env = append(os.Environ(), "GOOS=js", "GOARCH=wasm")
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("GOOS=js GOARCH=wasm go build -trimpath -buildvcs=false ./cmd/nomi-draw: %v\n%s", err, output)
	}
	if err := wasmmem.CapFile(out); err != nil {
		t.Fatalf("cap the rebuilt runner's memory: %v", err)
	}
}

// stagedStdState is the stdlib's base modules' state the wasm at path
// embeds: in its memory as its data segments lay it out, the bytes from
// std/state.go's magic, followed by their length and the artifact's magic,
// to the end of that length.
func stagedStdState(t *testing.T, path string) []byte {
	t.Helper()
	module, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	mem, err := wasmDataImage(module)
	if err != nil {
		t.Fatalf("the staged wasm's data: %v", err)
	}
	const magic, artifactMagic = "NOMISTDS", "NOMISTDI"
	for from := 0; ; {
		i := bytes.Index(mem[from:], []byte(magic))
		if i < 0 {
			break
		}
		i += from
		from = i + 1
		head := i + len(magic) + 4
		if head+len(artifactMagic) > len(mem) || string(mem[head:head+len(artifactMagic)]) != artifactMagic {
			continue
		}
		n := int(binary.LittleEndian.Uint32(mem[i+len(magic):]))
		if head+n > len(mem) {
			continue
		}
		return mem[i : head+n]
	}
	t.Fatalf("the staged wasm embeds no std state. Fix: %s", rebuildInstruction)
	return nil
}

// wasmDataImage lays a wasm module's active data segments out at their
// offsets in one memory image.
func wasmDataImage(module []byte) ([]byte, error) {
	if len(module) < 8 || string(module[:4]) != "\x00asm" {
		return nil, fmt.Errorf("not a wasm module")
	}
	r := &wasmReader{b: module[8:]}
	for len(r.b) > 0 && r.err == nil {
		id := r.byte()
		section := r.bytes(r.uleb())
		if id != 11 || r.err != nil {
			continue
		}
		return dataSegmentsImage(&wasmReader{b: section})
	}
	if r.err != nil {
		return nil, r.err
	}
	return nil, fmt.Errorf("no data section")
}

func dataSegmentsImage(r *wasmReader) ([]byte, error) {
	var mem []byte
	for count := r.uleb(); count > 0 && r.err == nil; count-- {
		flags := r.uleb()
		if flags == 2 {
			r.uleb() // the memory's index
		}
		var offset int64
		if flags != 1 {
			if r.byte() != 0x41 { // i32.const
				return nil, fmt.Errorf("a data segment's offset is not a constant")
			}
			offset = r.sleb()
			if r.byte() != 0x0b { // end
				return nil, fmt.Errorf("a data segment's offset does not end")
			}
		}
		data := r.bytes(r.uleb())
		if flags == 1 || r.err != nil {
			continue // passive
		}
		if end := int(offset) + len(data); end > len(mem) {
			mem = append(mem, make([]byte, end-len(mem))...)
		}
		copy(mem[offset:], data)
	}
	return mem, r.err
}

// wasmReader reads a wasm module's encoding, failing on the first
// malformed value.
type wasmReader struct {
	b   []byte
	err error
}

func (r *wasmReader) fail() {
	if r.err == nil {
		r.err = fmt.Errorf("malformed wasm")
	}
	r.b = nil
}

func (r *wasmReader) byte() byte {
	if len(r.b) == 0 {
		r.fail()
		return 0
	}
	c := r.b[0]
	r.b = r.b[1:]
	return c
}

func (r *wasmReader) bytes(n uint64) []byte {
	if n > uint64(len(r.b)) {
		r.fail()
		return nil
	}
	v := r.b[:n]
	r.b = r.b[n:]
	return v
}

func (r *wasmReader) uleb() uint64 {
	var v uint64
	for shift := 0; shift < 64 && r.err == nil; shift += 7 {
		c := r.byte()
		v |= uint64(c&0x7f) << shift
		if c&0x80 == 0 {
			return v
		}
	}
	r.fail()
	return 0
}

func (r *wasmReader) sleb() int64 {
	var v int64
	for shift := 0; shift < 64 && r.err == nil; shift += 7 {
		c := r.byte()
		v |= int64(c&0x7f) << shift
		if c&0x80 == 0 {
			if shift+7 < 64 && c&0x40 != 0 {
				v |= -1 << (shift + 7)
			}
			return v
		}
	}
	r.fail()
	return 0
}

func goEnv(t *testing.T, name string) string {
	t.Helper()
	out, err := exec.Command("go", "env", name).Output()
	if err != nil {
		t.Fatalf("go env %s: %v", name, err)
	}
	return strings.TrimSpace(string(out))
}

// gorootWasmExec resolves the glue the build script copies, with the same
// two candidates in the same order — `lib/wasm` on current toolchains,
// `misc/wasm` on older ones. Reading only the first would make this row pass
// vacuously on a toolchain that keeps the file in the second place.
func gorootWasmExec(t *testing.T) string {
	t.Helper()
	goroot := goEnv(t, "GOROOT")
	candidates := []string{
		filepath.Join(goroot, "lib", "wasm", "wasm_exec.js"),
		filepath.Join(goroot, "misc", "wasm", "wasm_exec.js"),
	}
	for _, c := range candidates {
		if _, err := os.Stat(c); err == nil {
			return c
		}
	}
	t.Fatalf("no wasm_exec.js under GOROOT %s (tried %v)", goroot, candidates)
	return ""
}

func hashFile(t *testing.T, path string) (string, int64) {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("read %s: %v", path, err)
	}
	sum := sha256.Sum256(data)
	return hex.EncodeToString(sum[:]), int64(len(data))
}

func modTime(t *testing.T, path string) string {
	t.Helper()
	info, err := os.Stat(path)
	if err != nil {
		return "unknown"
	}
	return info.ModTime().Format(time.RFC3339)
}

// TestTourWasmAnswersTheTourBlocks runs the staged wasm the way the browser
// does — under a JS host, through nomiRun — over every runnable tour block,
// and holds it to the same committed `<!-- expect -->` output that
// TestTourDoctests holds the in-process VM to.
//
// This is the only thing in the repository that executes the staged artifact.
// Its value beyond the byte comparison above is that byte-equality cannot see
// a bundle whose files are each current but do not work together: nomi.wasm
// and wasm_exec.js are produced by the same Go toolchain and a mismatched pair
// loads in neither the browser nor here. It also states the failure in the
// terms the user reported it in — this block, this expected output, this
// actual output — rather than as two hashes.
//
// It also times each block's run, as the page's run budget does, and logs
// the slowest. With NOMI_TOUR_RUN_BUDGET=1, which make check-full sets, it
// fails a block that takes more than half of that budget under node
// (tourRunLimits), since the page stops a slower run with "execution timed
// out". Elsewhere it only reports, since a time measured on a slower
// machine, such as the deploy build's, says nothing about the program.
//
// A block's expect block holds what its page shows before any run, its
// tests' report after its output included, so the staged wasm's output is
// compared with it whole, for a block with tests too. A First Steps lesson
// with tests has no expect block: the staged wasm must print its tests'
// report. A goal lesson's starter runs for its first frame (nomiRun's mode
// "frame", as a page that cannot draw runs it), and the staged wasm must
// answer its recorded first frame, not matching the goal;
// TestTourWasmDrawsAndStops compares a drawing run's first frame as the
// page's Run does.
func TestTourWasmAnswersTheTourBlocks(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; loads a 25MB wasm under node; -short")
	}
	if stagedFileMissing(t, "nomi.wasm.gz") || stagedFileMissing(t, "wasm_exec.js") {
		return
	}
	node, err := exec.LookPath("node")
	if err != nil {
		// The one silent condition this test cannot narrow away. It is
		// tolerable because TestTourWasmBundleIsTheCurrentSources needs
		// no JS host and covers the same staleness by rebuilding: a
		// machine without node still gets the verdict, just not the
		// user-facing wording.
		if os.Getenv(requireEnv) == "1" {
			t.Fatalf("node is not on PATH, so the staged wasm cannot be run the way the browser runs it (%s=1 makes this a failure)", requireEnv)
		}
		t.Skip("node is not on PATH; the staged wasm cannot be executed the way the browser executes it")
	}

	blocks := tourRunBlocks(t)
	if len(blocks) == 0 {
		t.Fatal("no runnable ```nomi-run blocks found under ../tour/src/content/docs")
	}

	type probe struct {
		Name   string `json:"name"`
		Source string `json:"source"`
		// Tools are the block's tool: words, which the page runs before
		// each run (nomiTool), its output first.
		Tools []doctest.Tool `json:"tools,omitempty"`
		// RetryOverMs runs the block again when its first run took longer.
		RetryOverMs float64 `json:"retryOverMs,omitempty"`
		// Mode is nomiRun's mode. A block that draws runs as a page that
		// cannot draw runs one: "tests", its tests alone, since Node has
		// no screen, or for a goal lesson "frame", what it shows
		// compared with Goal and Later.
		Mode  string `json:"mode,omitempty"`
		Goal  string `json:"goal,omitempty"`
		Later string `json:"later,omitempty"`
	}
	runLimit, manualLimit := tourRunLimits(t)
	limitOf := func(b tourBlock) float64 {
		if b.block.HasInfo(doctest.InfoManual) {
			return manualLimit
		}
		return runLimit
	}
	probes := make([]probe, 0, len(blocks))
	for _, b := range blocks {
		_, _, _, _, draws, _ := doctest.SplitFrame(b.block.Expected)
		// A block that plays one sound needs a screen as one that draws
		// does, so it too runs its tests alone here.
		if _, sounds := shownBeforeSound(b.block.Expected); sounds {
			draws = true
		}
		mode := ""
		switch {
		case b.goal != "":
			mode = "frame"
		case draws:
			mode = "tests"
		}
		probes = append(probes, probe{Name: b.name, Source: b.block.Code, Tools: b.block.Tools(), RetryOverMs: limitOf(b), Mode: mode, Goal: b.goal, Later: b.later})
	}
	answers := runUnderNode(t, node, probes)
	if len(answers) != len(probes) {
		t.Fatalf("staged wasm answered %d of %d blocks", len(answers), len(probes))
	}

	enforceRunBudget := os.Getenv("NOMI_TOUR_RUN_BUDGET") == "1"
	withTests, compared, errors, stops := 0, 0, 0, 0
	for i, b := range blocks {
		got := answers[i]
		if got.Name != b.name {
			t.Fatalf("answer %d is for %q, expected %q", i, got.Name, b.name)
		}
		t.Run(b.name, func(t *testing.T) {
			if limit := limitOf(b); enforceRunBudget && got.Ms > limit {
				t.Errorf(`TOUR BLOCK RUNS TOO LONG FOR THE BROWSER.

  block %s
  run   %.0f ms under node, the faster of two runs, each the lesser
        of its wall time and the process's CPU time
  limit %.0f ms, half the page's run budget of %.0f ms

The page stops a run that takes longer than its budget (RUN_BUDGET_MS, or
MANUAL_RUN_BUDGET_MS for a manual block, in tour/src/lib/tour-client.mjs)
and shows "execution timed out", and a browser runs the wasm slower than
node does. Make the program cheaper. A block that cannot be cheap enough
can be a manual block (an example's NOTES.md says so with a "Run: manual"
line under its subject).`,
					b.name, got.Ms, limit, 2*limit)
			}
			shown, _, _, _, draws, _ := doctest.SplitFrame(b.block.Expected)
			if before, sounds := shownBeforeSound(b.block.Expected); sounds {
				shown, draws = before, true
			}
			if draws && !b.block.HasInfo(doctest.InfoLesson) {
				// A block that draws runs on its picture on the page
				// (TestTourWasmDrawsAndStops). Here its tests run alone, and
				// their report must end what its record shows.
				lines := strings.Split(strings.TrimRight(got.Output, "\n"), "\n")
				if got.Error != "" || got.Output != "" && (len(lines) > len(shown) || !slices.Equal(lines, shown[len(shown)-len(lines):])) {
					t.Errorf("block %s draws; the staged wasm runs its tests to output\n%s\nerror %q, which does not end its record:\n%s\nFix: %s", b.name, got.Output, got.Error, strings.Join(shown, "\n"), rebuildInstruction)
				}
				return
			}
			if b.goal != "" {
				// A goal lesson's run of the starter answers its first
				// frame, which must be the one its record holds, and
				// compares it with the goal, which it must not match;
				// TestTourDoctests holds the lesson to that.
				_, frame, _, _, _, _ := doctest.SplitFrame(b.block.Expected)
				if got.Error != "" || strings.TrimSuffix(got.Frame, "\n") != strings.Join(frame, "\n") || got.Matches {
					t.Errorf("goal lesson %s: the staged wasm answers frame\n%s\nmatching the goal %v, error %q; want the recorded frame\n%s\nnot matching, no error. Fix: %s", b.name, got.Frame, got.Matches, got.Error, strings.Join(frame, "\n"), rebuildInstruction)
				}
				return
			}
			if b.block.HasInfo(doctest.InfoLesson) {
				// A First Steps lesson's starter fails a test on purpose,
				// or passes on a lesson whose reader writes the tests;
				// TestTourDoctests holds the starter and its solution to
				// that. Here the staged wasm must compile it and report its
				// tests, which is what the page's Check reads.
				if shown := doctest.Shown(got.Output, got.Error); !strings.Contains(shown, "test result:") {
					t.Errorf("lesson block %s: the staged wasm prints no test report, so Check would say the code doesn't run:\n%s\nFix: %s", b.name, shown, rebuildInstruction)
				}
				return
			}
			if b.block.HasInfo(doctest.InfoError) {
				// An error block fails on purpose: its expect block holds
				// what the page shows, the compile error or the run's output
				// then its failure, which TestTourDoctests holds the
				// in-process front end and VM to.
				if got.Error == "" {
					t.Errorf("block %s is an error block but the staged wasm runs it clean. Fix: %s", b.name, rebuildInstruction)
					return
				}
				shown := doctest.Shown(got.Output, got.Error)
				if err := doctest.CheckOutput(b.block.Expected, shown); err != nil {
					t.Errorf(`STAGED TOUR WASM SHOWS ANOTHER ERROR THAN THE DOCS.

  block %s

%s

Fix: %s`, b.name, err, rebuildInstruction)
					return
				}
				// The page tells the two apart before any run by the
				// record's shape (tour-client.mjs's showRecorded) and after
				// one by the stage the wasm answers; they must agree.
				want := "run"
				if tourCompileErrorLine.MatchString(shown) {
					want = "compile"
				}
				if got.Stage != want {
					t.Errorf("block %s: the page shows its record as a %s failure, but the staged wasm answers stage %q. Fix: %s", b.name, want, got.Stage, rebuildInstruction)
				}
				return
			}
			if got.Error != "" && !b.hasTests && b.block.Expected != nil &&
				doctest.CheckOutput(b.block.Expected, doctest.Shown(got.Output, got.Error)) == nil {
				// A block that stops on purpose: its expect block ends with
				// the failure, as the playground shows it after the output.
				stops++
				return
			}
			if got.Error != "" {
				t.Errorf(`STAGED TOUR WASM REPORTS AN ERROR ON A DOCTESTED BLOCK.

  block   %s
  error   %s

The VM linked into this test binary runs the same block clean (see
TestTourDoctests), so the browser and the source tree disagree. Fix: %s`,
					b.name, got.Error, rebuildInstruction)
				return
			}
			if b.block.Expected == nil {
				if got.Output != "" {
					t.Errorf("block %s has no <!-- expect --> block but the staged wasm printed:\n%s", b.name, got.Output)
				}
				return
			}
			if err := doctest.CheckOutput(b.block.Expected, got.Output); err != nil {
				t.Errorf(`STAGED TOUR WASM DISAGREES WITH THE DOCS.

  block %s

%s

The expected lines are the chapter's own hidden <!-- expect --> block, which
TestTourDoctests holds the in-process VM to. Fix: %s`,
					b.name, err, rebuildInstruction)
			}
		})
		switch {
		case b.block.HasInfo(doctest.InfoLesson):
		case b.block.HasInfo(doctest.InfoError):
			errors++
		case b.hasTests:
			withTests++
			compared++
		default:
			compared++
		}
	}
	slowest := make([]nodeAnswer, len(answers))
	copy(slowest, answers)
	sort.Slice(slowest, func(i, j int) bool { return slowest[i].Ms > slowest[j].Ms })
	var times strings.Builder
	for _, a := range slowest[:min(10, len(slowest))] {
		fmt.Fprintf(&times, "\n  %6.0f ms  %s", a.Ms, a.Name)
	}
	t.Logf("slowest runs under node (limit %.0f ms, %.0f ms for a manual block):%s", runLimit, manualLimit, times.String())
	t.Logf("staged wasm ran %d tour blocks: %d output-compared against their <!-- expect --> block (%d of them stop on purpose, output and failure compared; %d have tests, their report compared too), %d error blocks (error compared against their <!-- expect --> block)",
		len(blocks), compared, stops, withTests, errors)
}

// TestTourWasmReportsAFailedMain runs a block whose `main` returns `Err`
// through the staged wasm, as the playground runs one: the program's output
// stays on the output channel and the failure is the error channel's
// `error: ` line, which the playground shows the way it shows a fault.
func TestTourWasmReportsAFailedMain(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; loads a 25MB wasm under node; -short")
	}
	if stagedFileMissing(t, "nomi.wasm.gz") || stagedFileMissing(t, "wasm_exec.js") {
		return
	}
	node, err := exec.LookPath("node")
	if err != nil {
		if os.Getenv(requireEnv) == "1" {
			t.Fatalf("node is not on PATH (%s=1 makes this a failure)", requireEnv)
		}
		t.Skip("node is not on PATH")
	}
	type probe struct {
		Name   string `json:"name"`
		Source string `json:"source"`
	}
	src := "import std::io\n\nfn main() -> Result<Unit, String>\n    io.print(\"before\")\n    Err(\"boom\")\nend\n"
	answers := runUnderNode(t, node, []probe{{Name: "failed main", Source: src}})
	if len(answers) != 1 {
		t.Fatalf("staged wasm answered %d of 1 blocks", len(answers))
	}
	if got := answers[0]; got.Output != "before\n" || got.Error != "error: boom" || got.Stage != "run" {
		t.Errorf("staged wasm answered output %q, error %q, stage %q; want output %q, error %q, stage %q",
			got.Output, got.Error, got.Stage, "before\n", "error: boom", "run")
	}
}

// TestTourWasmDrawsAndStops runs a game through the staged modules as
// run-worker.js runs a block that draws: the compiler compiles it
// (nomiBuildPicture), the drawing runner's draw returns while the game
// waits for its next tick, each frame it presents tells the page, and stop
// ends the game, after which the compiler runs its tests (nomiPictureEnd)
// and their report comes back with the run's end. It also draws a recorded
// frame (the runner's still), as the page draws a block's picture before
// any run.
func TestTourWasmDrawsAndStops(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; loads a 25MB wasm under node; -short")
	}
	if stagedFileMissing(t, "nomi.wasm.gz") || stagedFileMissing(t, "nomi-draw.wasm.gz") || stagedFileMissing(t, "wasm_exec.js") {
		return
	}
	node, err := exec.LookPath("node")
	if err != nil {
		if os.Getenv(requireEnv) == "1" {
			t.Fatalf("node is not on PATH (%s=1 makes this a failure)", requireEnv)
		}
		t.Skip("node is not on PATH")
	}
	type draw struct {
		StopAfter int `json:"stopAfter"`
		// Goal is a goal lesson's goal, which the run compares its first
		// frame with, as the page's Run does in a goal lesson, and Later the
		// goal's later frame, which the run's frame at the later tick must
		// match too.
		Goal  *string `json:"goal,omitempty"`
		Later string  `json:"later,omitempty"`
		// Beside is the goal's program, run on a second picture on the
		// same clock, as a goal lesson whose goal moves runs it beside the
		// reader's program.
		Beside string `json:"beside,omitempty"`
	}
	type probe struct {
		Name   string  `json:"name"`
		Source string  `json:"source"`
		Draw   *draw   `json:"draw,omitempty"`
		Still  *string `json:"still,omitempty"`
	}
	// A game of two files, its program and the nomi.toml that names play,
	// as a tour block names it.
	game := `// FILE: main.nomi
import
    std::picture.{self, Picture}
    play.{self, Input}
end

fn update(x: Float, input: Input) -> Float
    if input.right then x + 4 else x
end

fn view(x: Float) -> Picture
    picture.circle(10) |> picture.move(x, 0)
end

fn main()
    play.game(0.0, update, view)
end

test "the right arrow moves it"
    assert update(0, {..play.idle, right: True}) == 4
end

// FILE: nomi.toml
[package]
name = "game"
entry_points = ["main"]

[dependencies]
` + tourpackages.Entry("play") + "\n"
	frame := "Stage{width: 400, height: 300}\nSave\nMove{x: 0.0, y: 0.0}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\nRestore\n"
	other := "Stage{width: 400, height: 300}\nCircle{radius: 20.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\n"
	// A circle that moves right two units a tick, and its frame at the tick
	// a goal lesson compares second (stdcanvas.TourTicks).
	moving := "import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) * 2, 0))\nend\n"
	at := func(x int) string {
		return fmt.Sprintf("Stage{width: 400, height: 300}\nSave\nMove{x: %d.0, y: 0.0}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\nRestore\n", x)
	}
	start := at(0)
	goalLater := at(2 * stdcanvas.TourTicks)
	// The same circle moving left, which starts right and then differs,
	// as the sun lesson's starter does; and one that draws its first frame
	// and returns.
	backward := strings.Replace(moving, "Int.to_float(tick) * 2", "0 - Int.to_float(tick) * 2", 1)
	once := "import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.show(picture.circle(10) |> picture.move(0, 0))\nend\n"
	answers := runUnderNode(t, node, []probe{
		{Name: "game", Source: game, Draw: &draw{StopAfter: 5}},
		{Name: "picture", Still: &frame},
		{Name: "no frame", Still: new("Stage{width: 4, height: 3}\nSquare{size: 3}")},
		{Name: "game drawing its goal", Source: game, Draw: &draw{StopAfter: 5, Goal: &frame}},
		{Name: "game drawing another goal", Source: game, Draw: &draw{StopAfter: 5, Goal: &other}},
		{Name: "animation beside its moving goal", Source: moving, Draw: &draw{StopAfter: stdcanvas.TourTicks + 10, Goal: &start, Later: goalLater, Beside: moving}},
		{Name: "animation moving the wrong way beside its goal", Source: backward, Draw: &draw{StopAfter: stdcanvas.TourTicks + 10, Goal: &start, Later: goalLater, Beside: moving}},
		{Name: "one frame beside a moving goal", Source: once, Draw: &draw{StopAfter: stdcanvas.TourTicks + 10, Goal: &start, Later: goalLater, Beside: moving}},
	})
	if len(answers) != 8 {
		t.Fatalf("staged wasm answered %d of 8 probes", len(answers))
	}
	for _, got := range []nodeAnswer{answers[0], answers[3], answers[4]} {
		if got.Error != "" || got.Frames < 5 || !got.Drawn || !strings.Contains(got.Output, "test result: ok. 1 passed, 0 failed") {
			t.Errorf("%s through the drawing runner: %d frames, main returned %v, output %q, error %q; want at least 5 frames, main returned, the tests' report and no error. Fix: %s",
				got.Name, got.Frames, got.Drawn, got.Output, got.Error, rebuildInstruction)
		}
	}
	if got := answers[0]; got.Compares != 0 {
		t.Errorf("a drawing run with no goal compared %d times; want none", got.Compares)
	}
	// A goal lesson's run compares its first frame with the goal once,
	// though the game runs on for more frames.
	if got := answers[3]; got.Compares != 1 || !got.Matches || got.Difference != "" || strings.TrimSuffix(got.Frame, "\n") != strings.TrimSuffix(frame, "\n") {
		t.Errorf("the game drawing its goal compared %d times, matching %v (%q), first frame\n%s\nwant one comparison, matching, of the first frame\n%s\nFix: %s",
			got.Compares, got.Matches, got.Difference, got.Frame, frame, rebuildInstruction)
	}
	if got := answers[4]; got.Compares != 1 || got.Matches || got.Difference == "" {
		t.Errorf("the game drawing another goal compared %d times, matching %v (%q); want one comparison, not matching, naming the difference. Fix: %s",
			got.Compares, got.Matches, got.Difference, rebuildInstruction)
	}
	// A goal that moves always runs beside the reader's program, on one
	// clock, and the run is judged against it tick by tick
	// (stdcanvas.InStep): a match is told once the compared ticks have
	// agreed, and a difference at the tick it shows, the run playing on.
	if got := answers[5]; got.Error != "" || got.Compares != 1 || !got.Matches || got.Difference != "" {
		t.Errorf("the animation beside its moving goal compared %d times, matching %v (%q), error %q; want one comparison, matching. Fix: %s",
			got.Compares, got.Matches, got.Difference, got.Error, rebuildInstruction)
	}
	wrongWay := stdcanvas.StartsRight + "a shape is in a different place."
	if got := answers[6]; got.Error != "" || got.Compares != 1 || got.Matches || got.Difference != wrongWay ||
		got.Tick != 1 || len(got.Held) != 0 {
		t.Errorf("the animation moving the wrong way beside its goal compared %d times, matching %v (%q) at tick %d, held at %v, error %q; want one comparison, not matching, %q at tick 1, the first tick that differs, and neither picture held. Fix: %s",
			got.Compares, got.Matches, got.Difference, got.Tick, got.Held, got.Error, wrongWay, rebuildInstruction)
	}
	if got := answers[7]; got.Error != "" || got.Compares != 1 || got.Matches || got.Difference != stdcanvas.StopsMoving || got.Tick != stdcanvas.TourTicks {
		t.Errorf("one frame beside a moving goal compared %d times, matching %v (%q) at tick %d, error %q; want one comparison, not matching, %q at tick %d. Fix: %s",
			got.Compares, got.Matches, got.Difference, got.Tick, got.Error, stdcanvas.StopsMoving, stdcanvas.TourTicks, rebuildInstruction)
	}
	if got := answers[1]; got.Error != "" || !strings.Contains(got.Output, "arc") || !strings.Contains(got.Output, "fill") {
		t.Errorf("the runner's still drew the calls\n%s\nerror %q; want an arc filled. Fix: %s", got.Output, got.Error, rebuildInstruction)
	}
	if got := answers[2]; got.Error != `line 2: "Square" is no step` {
		t.Errorf("the runner's still answers %q for a text that is no frame", got.Error)
	}
}

// TestTourWasmHoversAcrossTabs asks the staged wasm for hover in a tab of a
// multi-file tour block, as run-worker.js does (nomiHoverIn): the call
// `cart.cart_count(n)` in main.nomi answers the message's signature and
// doc comment from cart.nomi, which only an analysis of the whole program
// can resolve, and the declaration in cart.nomi answers in its own tab. A
// lambda's `fn` answers with its keyword hover.
func TestTourWasmHoversAcrossTabs(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; loads a 25MB wasm under node; -short")
	}
	if stagedFileMissing(t, "nomi.wasm.gz") || stagedFileMissing(t, "wasm_exec.js") {
		return
	}
	node, err := exec.LookPath("node")
	if err != nil {
		if os.Getenv(requireEnv) == "1" {
			t.Fatalf("node is not on PATH (%s=1 makes this a failure)", requireEnv)
		}
		t.Skip("node is not on PATH")
	}
	var source string
	for _, b := range tourRunBlocks(t) {
		if strings.Contains(b.block.Code, "badge = cart.cart_count(n)") {
			source = b.block.Code
			break
		}
	}
	if source == "" {
		t.Fatal("no tour block calls cart.cart_count(n)")
	}
	// The position of sub in the tab file names, in that tab's own lines:
	// the line after its `// FILE:` marker is the tab's line 1.
	at := func(file, sub string) (int, int) {
		line := 0
		for _, text := range strings.Split(source, "\n") {
			if strings.HasPrefix(text, "// FILE: ") {
				if line > 0 {
					break
				}
				if strings.TrimPrefix(text, "// FILE: ") == file {
					line = 1
				}
				continue
			}
			if line == 0 {
				continue
			}
			if i := strings.Index(text, sub); i >= 0 {
				return line, i + 1
			}
			line++
		}
		t.Fatalf("tab %s has no %q", file, sub)
		return 0, 0
	}
	type hover struct {
		File string `json:"file"`
		Line int    `json:"line"`
		Col  int    `json:"col"`
	}
	type probe struct {
		Name   string `json:"name"`
		Source string `json:"source"`
		Hover  hover  `json:"hover"`
	}
	callLine, callCol := at("main.nomi", "cart_count")
	declLine, declCol := at("cart.nomi", "cart_count")
	fnLine, fnCol := at("main.nomi", "fn n ->")
	answers := runUnderNode(t, node, []probe{
		{Name: "call", Source: source, Hover: hover{"main.nomi", callLine, callCol}},
		{Name: "declaration", Source: source, Hover: hover{"cart.nomi", declLine, declCol}},
		{Name: "manifest", Source: source, Hover: hover{"nomi.toml", 1, 2}},
		{Name: "keyword", Source: source, Hover: hover{"main.nomi", fnLine, fnCol}},
	})
	if len(answers) != 4 {
		t.Fatalf("staged wasm answered %d of 4 hovers", len(answers))
	}
	// A keyword answers as in the editor (hoverdoc.KeywordAt): the lambda's
	// type and the keyword's link.
	if got := answers[3]; !strings.Contains(got.Output, "fn n: Int -> Unit") || !strings.Contains(got.Output, "/functions-and-lambdas/#lambdas") {
		t.Errorf("hover on a lambda's fn answered %q (error %q); want its type and the tour's link. Fix: %s",
			got.Output, got.Error, rebuildInstruction)
	}
	for _, a := range answers[:2] {
		if !strings.Contains(a.Output, "cart_count(count: Int)") || !strings.Contains(a.Output, "The cart badge") {
			t.Errorf("hover on cart_count (%s) answered %q (error %q); want the message's signature and doc. Fix: %s",
				a.Name, a.Output, a.Error, rebuildInstruction)
		}
	}
	if got := answers[2]; got.Output != "" || got.Error != "" {
		t.Errorf("hover in nomi.toml answered %q (error %q); want nothing", got.Output, got.Error)
	}
}

// TestTourWasmCompletesInATab asks the staged wasm for completion with the
// arguments run-worker.js passes for an op "complete" message
// (nomiCompleteIn(source, file, line, col), line and col 1-based, col in
// UTF-16 units): in a block of main.nomi and a nomi.toml that names play,
// on text being typed that does not parse, from a cold start; and in a
// single-file editor's one file, stitched as main.nomi with no nomi.toml.
// Each item's from and to are 0-based offsets into the cursor's line.
func TestTourWasmCompletesInATab(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; loads a 25MB wasm under node; -short")
	}
	if stagedFileMissing(t, "nomi.wasm.gz") || stagedFileMissing(t, "wasm_exec.js") {
		return
	}
	node, err := exec.LookPath("node")
	if err != nil {
		if os.Getenv(requireEnv) == "1" {
			t.Fatalf("node is not on PATH (%s=1 makes this a failure)", requireEnv)
		}
		t.Skip("node is not on PATH")
	}
	const toml = "// FILE: nomi.toml\n[package]\nname = \"picture\"\nentry_points = [\"main\"]\n\n[dependencies]\nplay = { dir = \"tour_packages/play\" }\n"
	typing := func(line string) string {
		return "// FILE: main.nomi\nimport\n    std::picture\n    play\nend\n\nfn main()\n    radius = 40\n" + line + "\nend\n\n" + toml
	}
	type complete struct {
		File string `json:"file"`
		Line int    `json:"line"`
		Col  int    `json:"col"`
	}
	type probe struct {
		Name     string   `json:"name"`
		Source   string   `json:"source"`
		Complete complete `json:"complete"`
	}
	// The cursor ends line 8 of main.nomi in each.
	lineOf := func(s string) complete { return complete{"main.nomi", 8, len(s) + 1} }
	probes := []probe{
		{"cold play.", typing("    play."), lineOf("    play.")},
		{"play.ga", typing("    play.ga"), lineOf("    play.ga")},
		{"a fill's color", typing("    picture.circle(radius) |> picture.fill(."), lineOf("    picture.circle(radius) |> picture.fill(.")},
		{"a local", typing("    picture.circle(rad"), lineOf("    picture.circle(rad")},
		{"single file", "// FILE: main.nomi\nfn main()\n    total = 3\n    to\nend\n", complete{"main.nomi", 3, 7}},
	}
	answers := runUnderNode(t, node, probes)
	if len(answers) != len(probes) {
		t.Fatalf("staged wasm answered %d of %d completions", len(answers), len(probes))
	}
	type item struct {
		Label, Kind, Detail, Doc, Insert string
		From, To                         int
	}
	decoded := make([]struct {
		Items []item
		Cut   bool
	}, len(answers))
	for i, a := range answers {
		if err := json.Unmarshal([]byte(a.Output), &decoded[i]); err != nil {
			t.Fatalf("%s: nomiCompleteIn answered %q, not JSON (%v). Fix: %s", a.Name, a.Output, err, rebuildInstruction)
		}
		t.Logf("%s: %d items, cut %v, %.0f ms", a.Name, len(decoded[i].Items), decoded[i].Cut, a.Ms)
	}
	want := []struct {
		label      string
		from, to   int
		kind       string
		notOffered string
	}{
		{"game", 9, 9, "function", "Add"},
		{"game", 9, 11, "function", "near"},
		{"Yellow", len("    picture.circle(radius) |> picture.fill(."), len("    picture.circle(radius) |> picture.fill(."), "variant", "circle"},
		{"radius", len("    picture.circle("), len("    picture.circle(rad"), "local", "main"},
		{"total", 4, 6, "local", "main"},
	}
	for i, w := range want {
		got := decoded[i]
		if len(got.Items) == 0 {
			t.Errorf("%s: no items. Fix: %s", answers[i].Name, rebuildInstruction)
			continue
		}
		for _, it := range got.Items {
			if it.From != w.from || it.To != w.to || it.Kind == "" {
				t.Errorf("%s: %q (%s) replaces %d to %d; want %d to %d", answers[i].Name, it.Label, it.Kind, it.From, it.To, w.from, w.to)
				break
			}
			if w.notOffered != "" && it.Label == w.notOffered {
				t.Errorf("%s: offers %q", answers[i].Name, it.Label)
			}
		}
		if w.label == "" {
			continue
		}
		found := false
		for _, it := range got.Items {
			if it.Label == w.label {
				found = true
				if it.Kind != w.kind {
					t.Errorf("%s: %q is a %q; want a %q", answers[i].Name, it.Label, it.Kind, w.kind)
				}
			}
		}
		if !found {
			t.Errorf("%s: no %q among %d items. Fix: %s", answers[i].Name, w.label, len(got.Items), rebuildInstruction)
		}
	}
}

// TestTourWasmRunsTheSqliteDriversTests runs the sqlite driver module's own
// test file (sqlite_test.nomi: std/sql/testing's conformance suite, every
// value read back, the constraint names) through the staged wasm, as the
// page runs a block whose nomi.toml names sqlite: the driver's SQLite engine, a
// WebAssembly module, run on Node's own engine by the browser build's
// std::wasm, over the page's in-memory files. cmd/nomi's TestLibModules
// runs the same file (lib/sql/sqlite/sqlite_test.nomi) natively, so the two
// builds answer it alike.
func TestTourWasmRunsTheSqliteDriversTests(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; loads a 25MB wasm under node; -short")
	}
	if stagedFileMissing(t, "nomi.wasm.gz") || stagedFileMissing(t, "wasm_exec.js") {
		return
	}
	node, err := exec.LookPath("node")
	if err != nil {
		if os.Getenv(requireEnv) == "1" {
			t.Fatalf("node is not on PATH (%s=1 makes this a failure)", requireEnv)
		}
		t.Skip("node is not on PATH")
	}
	dir := ""
	for _, m := range tourpackages.Packages {
		if m.Name == "sqlite" {
			dir = m.Dir
		}
	}
	if dir == "" {
		t.Fatal("the tour links no sqlite module")
	}
	text, err := os.ReadFile(filepath.Join("..", filepath.FromSlash(dir), "sqlite_test.nomi"))
	if err != nil {
		t.Fatal(err)
	}
	type probe struct {
		Name   string `json:"name"`
		Source string `json:"source"`
	}
	// The test file in a project whose nomi.toml names the driver, as a
	// block does.
	source := "// FILE: sqlite_test.nomi\n" + string(text) + "\n// FILE: nomi.toml\n[package]\nname = \"driver_tests\"\n\n[dependencies]\n" + tourpackages.Entry("sqlite") + "\n"
	answers := runUnderNode(t, node, []probe{{Name: "sqlite_test.nomi", Source: source}})
	if len(answers) != 1 {
		t.Fatalf("staged wasm answered %d of 1 blocks", len(answers))
	}
	got := answers[0]
	// Every test, a group's included, has one `ok` line, a test with a
	// subtests table too, whose rows the total counts each on its own.
	tests := len(regexp.MustCompile(`(?m)^\s*test "`).FindAllIndex(text, -1))
	ok := len(regexp.MustCompile(`(?m)^ok `).FindAllIndex([]byte(got.Output), -1))
	if got.Error != "" || ok != tests || !strings.Contains(got.Output, "test result: ok. ") {
		t.Errorf("the sqlite driver's tests in the staged wasm: output\n%s\nerror\n%s\nwant %d ok lines, got %d. Fix: %s", got.Output, got.Error, tests, ok, rebuildInstruction)
	}
}

// TestTourWasmRunsTestsUnderAVirtualClock runs, through the staged wasm,
// tests in a `clock Clock.Virtual` group whose code crosses into Go that
// calls JavaScript inside the group's bubble: a zone loaded by name, which
// Go looks for in the file system first; a std::wasm import, which the
// instance's code calls during the call, sleeping on the group's clock; and
// the sqlite driver, whose engine is an embedded file read from the page's
// files and a module whose imports its calls reach (rt package doc, "A
// virtual-clock bubble on js/wasm").
func TestTourWasmRunsTestsUnderAVirtualClock(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; loads a 25MB wasm under node; -short")
	}
	if stagedFileMissing(t, "nomi.wasm.gz") || stagedFileMissing(t, "wasm_exec.js") {
		return
	}
	node, err := exec.LookPath("node")
	if err != nil {
		if os.Getenv(requireEnv) == "1" {
			t.Fatalf("node is not on PATH (%s=1 makes this a failure)", requireEnv)
		}
		t.Skip("node is not on PATH")
	}
	twice, err := os.ReadFile(filepath.Join("..", "internal", "stdwasm", "testdata", "twice.wasm"))
	if err != nil {
		t.Fatal(err)
	}
	type probe struct {
		Name   string `json:"name"`
		Source string `json:"source"`
	}
	probes := []probe{
		{Name: "zone", Source: virtualZoneTest},
		{Name: "import", Source: strings.Replace(virtualImportTest, "MODULE", hex.EncodeToString(twice), 1)},
		{Name: "sqlite", Source: "// FILE: sqlite_test.nomi\n" + virtualSqliteTest + "\n// FILE: nomi.toml\n[package]\nname = \"driver_tests\"\n\n[dependencies]\n" + tourpackages.Entry("sqlite") + "\n"},
	}
	answers := runUnderNode(t, node, probes)
	if len(answers) != len(probes) {
		t.Fatalf("staged wasm answered %d of %d blocks", len(answers), len(probes))
	}
	for i, got := range answers {
		if want := "test result: ok. 1 passed, 0 failed"; got.Error != "" || !strings.Contains(got.Output, want) {
			t.Errorf("%s: output\n%s\nerror\n%s\nwant %q. Fix: %s", probes[i].Name, got.Output, got.Error, want, rebuildInstruction)
		}
	}
}

const virtualZoneTest = `import
    std::calendar.DateTime
    std::instant.Instant
    std::testing.Clock
end

group "virtual"
    clock Clock.Virtual

    test "zone"
        assert DateTime.from_instant_in(Instant.from_seconds(0), "Europe/Paris") is Ok(_)
    end
end
`

const virtualImportTest = `import
    std::duration.Duration
    std::hex
    std::testing.Clock
    std::timer
    std::wasm.{self, Import, Instance}
end

group "virtual"
    clock Clock.Virtual

    test "an import runs on the group's clock"
        module = must wasm.compile(must hex.decode("MODULE"))

        twice: Import = Import.plain(
            module:  "env",
            name:    "twice",
            params:  [.I64],
            results: [.I64],
            run: fn _, args ->
                timer.sleep(Duration.seconds(1))

                case args
                    [.I64(n)] -> Ok([.I64(n * 2)])
                    _         -> Err("twice takes one I64")
                end
            end,
        )

        instance = must wasm.instantiate(module, [twice])
        defer Instance.drop(instance)
        assert Instance.call(instance, "twice", [.I64(21)]) == Ok([.I64(42)])
    end
end
`

const virtualSqliteTest = `import
    std::sql.{self, Conn}
    std::testing.Clock
    sqlite
end

group "virtual"
    clock Clock.Virtual

    test "ping"
        concurrent scope
            db = must sqlite.memory(scope)
            defer sql.close_quietly(db)
            assert Conn.ping(db) == Ok(Unit)
        end
    end
end
`

// tourRunLimits are the longest a tour block's run may take under node, for
// a block and for a manual block: half the page's run budgets, RUN_BUDGET_MS
// and MANUAL_RUN_BUDGET_MS in tour-client.mjs, read from that file so the two
// cannot drift apart. The page kills a run that outlasts its budget and shows
// "execution timed out". Half leaves room for a browser, whose wasm engine
// and worker run the same module slower than node, and for a slower machine
// than the one that measured the block.
func tourRunLimits(t *testing.T) (run, manual float64) {
	t.Helper()
	data, err := os.ReadFile("../tour/src/lib/tour-client.mjs")
	if err != nil {
		t.Fatalf("read the tour client: %v", err)
	}
	budget := func(name string) float64 {
		m := regexp.MustCompile(`(?m)^const ` + name + ` = (\d+);`).FindSubmatch(data)
		if m == nil {
			t.Fatalf("tour-client.mjs declares no `const %s = <ms>;`", name)
		}
		ms, err := strconv.ParseFloat(string(m[1]), 64)
		if err != nil {
			t.Fatal(err)
		}
		return ms
	}
	return budget("RUN_BUDGET_MS") / 2, budget("MANUAL_RUN_BUDGET_MS") / 2
}

type tourBlock struct {
	name     string
	block    doctest.Block
	hasTests bool
	// goal is a goal lesson's goal, the first frame its solution's expect
	// block records, as text; "" for any other block. later is the goal's
	// later frame, "" for a goal that stands still.
	goal, later string
}

// tourRunBlocks enumerates the same population TestTourDoctests does, with the
// same extractor: every block but a no-run one, error blocks included, so a
// block cannot be in one instrument and absent from the other.
func tourRunBlocks(t *testing.T) []tourBlock {
	t.Helper()
	root := filepath.Clean("../tour/src/content/docs")
	var chapters []string
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if !d.IsDir() && (strings.HasSuffix(path, ".md") || strings.HasSuffix(path, ".mdx")) {
			chapters = append(chapters, path)
		}
		return nil
	})
	if err != nil {
		t.Fatalf("walk tour content: %v", err)
	}
	var out []tourBlock
	for _, chapter := range chapters {
		data, err := os.ReadFile(chapter)
		if err != nil {
			t.Fatalf("read %s: %v", chapter, err)
		}
		for _, b := range doctest.ExtractBlocks(string(data), "nomi-run") {
			if b.CompilesOnly() {
				continue
			}
			if b.HasInfo(doctest.InfoError) {
				out = append(out, tourBlock{
					name:  fmt.Sprintf("%s:L%d", filepath.Base(chapter), b.Line),
					block: b,
				})
				continue
			}
			entrySrc, _, _, _, splitErr := vmhost.SplitMultiFile(b.Code)
			if splitErr != nil {
				t.Fatalf("SplitMultiFile failed for %s:L%d: %v", chapter, b.Line, splitErr)
			}
			hasTests, err := vmhost.SourceContainsTests(entrySrc)
			if err != nil {
				t.Fatalf("SourceContainsTests failed for %s:L%d: %v", chapter, b.Line, err)
			}
			goal, later := "", ""
			if solution := lessonSolution(string(data), b); b.HasInfo(doctest.InfoLesson) && !hasTests && solution != nil {
				if _, first, moved, _, ok, _ := doctest.SplitFrame(solution.Expected); ok {
					goal, later = strings.Join(first, "\n"), strings.Join(moved, "\n")
				}
			}
			out = append(out, tourBlock{
				name:     fmt.Sprintf("%s:L%d", filepath.Base(chapter), b.Line),
				block:    b,
				hasTests: hasTests,
				goal:     goal,
				later:    later,
			})
		}
	}
	return out
}

type nodeAnswer struct {
	Name   string `json:"name"`
	Output string `json:"output"`
	Error  string `json:"error"`
	// Stage is where the run failed, as cmd/nomi-wasm names it
	// ("compile", "run", "tests"), or "".
	Stage string `json:"stage"`
	// Ms is how long the block's nomiRun took, in milliseconds: the
	// faster of two runs when the first took longer than the probe's
	// retryOverMs.
	Ms float64 `json:"ms"`
	// Frames is how many frames a drawing probe's program presented, Drawn
	// whether its main returned before its end, and Calls how many calls
	// its frames made on the context.
	Frames int  `json:"frames"`
	Drawn  bool `json:"drawn"`
	Calls  int  `json:"calls"`
	// Frame, Matches and Difference are a "frame" run's first frame and
	// how it compares with the probe's goal, or what a drawing run with a
	// goal told its compared, which it called Compares times.
	Compares   int    `json:"compares"`
	Frame      string `json:"frame"`
	Matches    bool   `json:"matches"`
	Difference string `json:"difference"`
	// Tick is the tick whose frames a drawing run's comparison says
	// differ, and Held the tick each of its pictures drew last after the
	// probe sought them there, -1 for one that drew none.
	Tick int   `json:"tick"`
	Held []int `json:"held"`
}

// runUnderNode loads the staged bundle in one node process and calls its
// nomiRun for each probe, returning the answers in order.
//
// One process for the whole population: instantiating a 25MB wasm dominates
// the cost, and the browser reuses one instance across runs too (see
// run-worker.js), so this also matches how the tour actually drives it.
func runUnderNode(t *testing.T, node string, probes any) []nodeAnswer {
	t.Helper()
	dir := t.TempDir()
	driver := filepath.Join(dir, "driver.cjs")
	if err := os.WriteFile(driver, []byte(nodeDriver), 0o644); err != nil {
		t.Fatalf("write driver: %v", err)
	}
	in := filepath.Join(dir, "probes.json")
	encoded, err := json.Marshal(probes)
	if err != nil {
		t.Fatalf("marshal probes: %v", err)
	}
	if err := os.WriteFile(in, encoded, 0o644); err != nil {
		t.Fatalf("write probes: %v", err)
	}
	staged, err := filepath.Abs(stagedDir)
	if err != nil {
		t.Fatalf("abs(%s): %v", stagedDir, err)
	}

	// A tour block is doctested, so it terminates; a stale one might not,
	// and a hung node process must fail loudly rather than take the
	// package's timeout down with it.
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Minute)
	defer cancel()
	cmd := exec.CommandContext(ctx, node, driver, staged, in)
	cmd.Env = nodeenv.Minimal(os.Environ())
	var stdout, stderr bytes.Buffer
	cmd.Stdout = &stdout
	cmd.Stderr = &stderr
	if err := cmd.Run(); err != nil {
		// The driver names each probe as it starts it, so the last line is
		// the one it was on.
		t.Fatalf("node driver over %s failed: %v\nstderr:\n%s", staged, err, stderr.String())
	}
	// The driver's answers are the last line it writes. A line before it is
	// the runtime's own report of a trap nobody waits for (rt.ReportFailure):
	// Go's wasm_exec.js writes the process's standard error through
	// console.log, so under node it arrives on this stream.
	out := bytes.TrimRight(stdout.Bytes(), "\n")
	if i := bytes.LastIndexByte(out, '\n'); i >= 0 {
		out = out[i+1:]
	}
	var answers []nodeAnswer
	if err := json.Unmarshal(out, &answers); err != nil {
		t.Fatalf("decode driver output: %v\nstdout:\n%s\nstderr:\n%s", err, stdout.String(), stderr.String())
	}
	progress := regexp.MustCompile(`(?m)driver: .* \d+ ms\n`)
	if s := strings.TrimSpace(progress.ReplaceAllString(stderr.String(), "")); s != "" {
		t.Logf("node driver stderr:\n%s", s)
	}
	return answers
}

// nodeDriver is the JS host. It is the same three steps run-worker.js performs
// — load wasm_exec.js, decompress and instantiate nomi.wasm.gz, go.run() to
// register the globals, and for probes that draw the same for the drawing
// runner, nomi-draw.wasm.gz; kept here rather than committed as a file so it
// cannot drift from the test that uses it, and so the test needs nothing
// staged but the bundle itself.
const nodeDriver = `
const fs = require("fs");
const path = require("path");
const zlib = require("zlib");
const { webcrypto } = require("node:crypto");
// wasm_exec.js aborts at load without globalThis.crypto, which browsers
// provide natively and older node builds do not. internal/wasmsmoke's
// harness documents the same hazard.
if (!globalThis.crypto) globalThis.crypto = webcrypto;
const dir = process.argv[2];
require(path.join(dir, "wasm_exec.js")); // sets globalThis.Go
require(path.join(dir, "go-memfs.js")); // the worker's file system for Go, as run-worker.js loads it
const go = new Go();
// Stop-the-world collections, as run-worker.js runs the wasm: with
// concurrent marking a run under a busy machine grows its heap past the
// 1 GiB cap (run-worker.js says why).
go.env = { GODEBUG: "gcstoptheworld=1" };
(async () => {
  const wasm = zlib.gunzipSync(fs.readFileSync(path.join(dir, "nomi.wasm.gz")));
  const { instance } = await WebAssembly.instantiate(wasm, go.importObject);
  go.run(instance); // registers nomiRun etc., then parks on select{}
  if (typeof globalThis.nomiRun !== "function") {
    throw new Error("nomi.wasm did not register nomiRun");
  }
  // The page's worker lowers the standard library before its first run's
  // budget starts (nomiWarm); so does this harness, before it times a run.
  globalThis.nomiWarm();
  const probes = JSON.parse(fs.readFileSync(process.argv[3], "utf8"));
  // The drawing runner, a second Go instance, loaded as run-worker.js
  // loads it the first time a page draws: only for probes that draw.
  let runner = null;
  if (probes.some((p) => p.draw || p.still !== undefined)) {
    const rgo = new Go();
    rgo.env = { GODEBUG: "gcstoptheworld=1" };
    const module = zlib.gunzipSync(fs.readFileSync(path.join(dir, "nomi-draw.wasm.gz")));
    const loaded = await WebAssembly.instantiate(module, rgo.importObject);
    rgo.run(loaded.instance);
    runner = globalThis.nomiDrawRunner;
    if (!runner || typeof runner.draw !== "function") {
      throw new Error("nomi-draw.wasm did not register nomiDrawRunner");
    }
  }
  const answers = [];
  // A run's time is the lesser of its wall time and the process's CPU
  // time over it. On a loaded machine the wall time counts the time other
  // processes had the CPU, and the CPU time does not; while V8 still
  // compiles the module on its own threads, the CPU time counts that too,
  // and the wall time does not. The run itself is on one thread, so its
  // own time is no more than either.
  let lastRunMs = 0;
  const run = globalThis.nomiRun;
  globalThis.nomiRun = (source, mode, goal, later) => {
    const wall = performance.now();
    const cpu = process.cpuUsage();
    const r = run(source, mode, goal, later);
    const used = process.cpuUsage(cpu);
    lastRunMs = Math.min(performance.now() - wall, (used.user + used.system) / 1000);
    return r;
  };
  for (const p of probes) {
    const began = performance.now();
    fs.writeSync(2, "driver: " + p.name);
    answers.push(await answer(p));
    fs.writeSync(2, " " + Math.round(performance.now() - began) + " ms\n");
  }
  // A 2D context that records the name of each method called on it, on a
  // canvas 400 by 300 pixels: Node has no canvas.
  function fakeContext(calls) {
    const canvas = { width: 400, height: 300 };
    return new Proxy({}, {
      get: (_, name) => (name === "canvas" ? canvas : () => calls.push(String(name))),
      set: () => true,
    });
  }
  // A block that draws, run as run-worker.js runs one (a "draw" message's
  // pictures: nomiBuildPicture, the runner's draw, then nomiPictureEnd for
  // each run that ends): the probe's program, and with p.draw.beside the
  // goal's program on a second picture on the same clock, as a goal
  // lesson whose goal moves runs them. It stops the pictures after the
  // probe's program draws p.draw.stopAfter frames and answers when every
  // picture's run reports its end. A run with a partner that compares and
  // differs is sought to the comparison's tick, both pictures, as the page
  // does, and stopped once both have drawn that tick, which held reports.
  function drawn(p) {
    return new Promise((resolve) => {
      const calls = [];
      let frames = 0;
      let mainReturned = false;
      let events = [];
      let compares = 0;
      let compared = {};
      let result = null;
      let seekTo = -1;
      const held = [];
      const ends = [];
      let safeguard = null;
      // A picture's functions are released with its end.
      const stop = () => events.forEach((e, i) => e && !ends[i] && e.stop());
      const ended = (i) => {
        ends[i] = true;
        if (result && pictures.every((_, j) => ends[j])) {
          clearTimeout(safeguard);
          resolve(result);
        }
      };
      const shown = (i, tick) => {
        if (seekTo < 0) return;
        held[i] = tick;
        if (pictures.every((_, j) => held[j] === seekTo)) stop();
      };
      // The compiler's image of each program; one that does not compile is
      // the probe's answer.
      const built = [p.source, p.draw.beside].filter(Boolean).map((src) => globalThis.nomiBuildPicture(src));
      const failed = built.find((b) => !b.image);
      if (failed) {
        resolve({ name: p.name, output: failed.output, error: failed.error, stage: failed.stage || "" });
        return;
      }
      const image = (b) => ({ image: b.image, files: b.files, dir: b.dir });
      const pictures = [{
        ...image(built[0]), context: fakeContext(calls), goal: p.draw.goal, later: p.draw.later || "",
        page: {
          presented(tick) {
            frames++;
            shown(0, tick);
            if (seekTo < 0 && frames >= p.draw.stopAfter) stop();
          },
          drawn() {
            mainReturned = true;
          },
          compared(c) {
            compares++;
            compared = { frame: c.frame, matches: c.matches, difference: c.difference, tick: c.tick };
            if (!c.matches && pictures.length > 1) {
              // The worker posts the comparison, and the page's seek comes
              // back in a later message.
              setTimeout(() => {
                seekTo = c.tick;
                events.forEach((e, i) => e && !ends[i] && e.seek(c.tick));
                // A safeguard, so a seek that never draws its tick fails
                // the probe instead of hanging it.
                safeguard = setTimeout(stop, 10000);
              }, 0);
            }
          },
          done(ran) {
            // The runner releases the picture's functions with its end.
            stop();
            ends[0] = true;
            // The compiler runs the tests once the runner's call has
            // returned, as run-worker.js does.
            setTimeout(() => {
              const r = globalThis.nomiPictureEnd(built[0].key, ran.output, ran.error);
              result = {
                name: p.name, output: r.output, error: r.error, stage: r.stage || "", frames, drawn: mainReturned, calls: calls.length,
              compares, frame: compared.frame || "", matches: !!compared.matches, difference: compared.difference || "",
                tick: compared.tick || 0, held: held.map((t) => (t === undefined ? -1 : t)),
              };
              ended(0);
            }, 0);
          },
        },
      }];
      if (p.draw.beside) {
        pictures.push({
          ...image(built[1]), context: fakeContext([]),
          page: {
            presented(tick) { shown(1, tick); }, drawn() {}, compared() {},
            done(ran) { globalThis.nomiPictureEnd(built[1].key, ran.output, ran.error); ended(1); },
          },
        });
      }
      events = runner.draw(pictures) || [];
      if (frames >= p.draw.stopAfter) stop();
    });
  }
  function answer(p) {
    try {
      if (p.draw) return drawn(p);
      if (p.still !== undefined) {
        // A recorded frame, drawn as the page draws a block's picture.
        const calls = [];
        const error = runner.still(fakeContext(calls), p.still);
        return { name: p.name, output: calls.join("\n"), error };
      }
      if (p.hover) {
        // A hover probe, as run-worker.js asks for one in a multi-file tab.
        const md = globalThis.nomiHoverIn(p.source, p.hover.file, p.hover.line, p.hover.col);
        return { name: p.name, output: md, error: "" };
      }
      if (p.complete) {
        // A completion probe, with the arguments run-worker.js passes for
        // an op "complete" message; ms is the call's wall time.
        const start = performance.now();
        const json = globalThis.nomiCompleteIn(p.source, p.complete.file, p.complete.line, p.complete.col);
        return { name: p.name, output: json, error: "", ms: performance.now() - start };
      }
      if (p.module) {
        // A stdlib reference editor, as run-worker.js runs one.
        const r = globalThis.nomiRunStdlibTest(p.module, p.source, p.context || "");
        return { name: p.name, output: r.output, error: r.error, stage: r.stage || "" };
      }
      // A block's tools run first, each on the source the one before
      // left, as run-worker.js runs them; what they print comes first.
      let source = p.source;
      let printed = "";
      for (const t of p.tools || []) {
        const r = globalThis.nomiTool(source, t.Module, t.Name);
        printed += r.output;
        if (r.error) return { name: p.name, output: r.stage === "compile" ? "" : printed, error: r.error, stage: r.stage || "" };
        source = r.source;
      }
      // Only the run is timed: the page starts its run budget when the
      // worker answers the semantic tokens, after any tools have run. A run
      // over retryOverMs runs again and the faster time counts, so one
      // stall does not fail the block.
      const r = globalThis.nomiRun(source, p.mode || "", p.goal || "", p.later || "");
      let ms = lastRunMs;
      if (p.retryOverMs && ms > p.retryOverMs) {
        globalThis.nomiRun(source, p.mode || "", p.goal || "", p.later || "");
        ms = Math.min(ms, lastRunMs);
      }
      return {
        name: p.name, output: r.stage === "compile" ? "" : printed + r.output, error: r.error, stage: r.stage || "", ms,
        frame: r.frame || "", matches: !!r.matches, difference: r.difference || "",
      };
    } catch (err) {
      return { name: p.name, output: "", error: "host threw: " + String(err) };
    }
  }
  // A write to a pipe is asynchronous, so exiting at once drops what has
  // not drained; exit once the whole answer is written.
  process.stdout.write(JSON.stringify(answers), () => process.exit(0));
})().catch((err) => {
  process.stderr.write(String(err && err.stack ? err.stack : err));
  process.exit(1);
});
`

// shownBeforeSound answers the lines of an expect block before its sound
// section (doctest.SoundHeading), and whether it has one: the block's
// program hands its screen one sound and draws nothing.
func shownBeforeSound(expected []string) ([]string, bool) {
	i := slices.Index(expected, doctest.SoundHeading)
	if i < 0 {
		return expected, false
	}
	return expected[:i], true
}
